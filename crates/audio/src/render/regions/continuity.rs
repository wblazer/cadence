use super::super::{Plan, Renderer};
use crate::{
    MediaWriter,
    stream::{Reader, SlowDisk},
};
use cadence_core::*;
use std::sync::Arc;

const SR: f32 = 48000.;
const BLOCK: usize = 256;
const MS: u64 = 48;

struct Rig {
    disk: Project,
    embedded: Project,
    live: Renderer,
    resident: Renderer,
    tape: SlowDisk,
}

fn songs(stems: usize) -> (Project, Project) {
    let mut p = crate::tests::project();
    let frames: Vec<_> = (0..48000 * 12)
        .map(|i| {
            let t = i as f32 / SR;
            [(t * 1321.).sin() * 0.41, (t * 2301.).cos() * 0.28]
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::new(dir.path(), SR as u32).unwrap();
    writer.write(&frames).unwrap();
    let sample = writer.finish("Guide".into(), 0).unwrap();
    p.length = 24.;
    p.looping = true;
    p.loop_start = 9.;
    p.loop_end = 11.;
    let mut track = p.tracks.pop().unwrap();
    track.gain = 1. / stems as f32;
    track.clips[0].notes.clear();
    track.clips[0].length = 12.;
    for i in 0..stems {
        track.id = 10 + 2 * i as u64;
        track.clips[0].id = track.id + 1;
        track.clips[0].audio = Some(AudioRegion {
            source: 3,
            offset: 0.043 * i as f64,
            reverse: i % 2 == 1,
            ..Default::default()
        });
        p.tracks.push(track.clone());
    }
    let mut embedded = p.clone();
    p.media.push(Media { id: 3, sample });
    embedded.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            name: "Guide".into(),
            sample_rate: SR as u32,
            frames,
            disk: None,
        }),
    });
    p.validate().unwrap();
    embedded.validate().unwrap();
    (p, embedded)
}

fn plan(p: &Project) -> Plan {
    Plan::new(Arc::new(p.clone()), SR)
}

impl Rig {
    fn new((disk, embedded): (Project, Project), latency: u64) -> Self {
        let mut live = Renderer::new(plan(&disk), SR, false);
        let (reader, tape) = Reader::simulated(plan(&disk).cache, latency);
        live.reader = reader;
        let resident = Renderer::new(plan(&embedded), SR, false);
        Self {
            live,
            resident,
            tape,
            disk,
            embedded,
        }
    }

    fn cue(&mut self, beat: f64) {
        for r in [&mut self.live, &mut self.resident] {
            r.seek(beat);
            r.play();
        }
    }

    fn edit(&mut self, change: impl Fn(&mut Project)) {
        for (p, r) in [
            (&mut self.disk, &mut self.live),
            (&mut self.embedded, &mut self.resident),
        ] {
            change(p);
            let mut next = plan(p);
            let stats = allocation_counter::measure(|| r.replace(&mut next));
            assert_eq!((stats.count_total, stats.count_current), (0, 0));
        }
    }

    fn block(&mut self) -> usize {
        let mut out = [([0.; 2], 0., false); BLOCK];
        let stats = allocation_counter::measure(|| {
            for (frame, beat, held) in &mut out {
                *frame = self.live.frame();
                *beat = self.live.beat;
                *held = self.live.priming();
            }
        });
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
        let mut waited = 0;
        for (i, (frame, beat, held)) in out.into_iter().enumerate() {
            if held {
                assert_eq!(frame, [0.; 2]);
                waited += 1;
            } else {
                assert_eq!(frame, self.resident.frame(), "frame {i} before beat {beat}");
                assert_eq!(beat, self.resident.beat);
            }
        }
        self.tape.advance(BLOCK as u64);
        waited
    }

    fn started(&mut self) -> usize {
        let mut held = 0;
        loop {
            let n = self.block();
            held += n;
            if n < BLOCK {
                return held;
            }
            assert!(held < SR as usize / 2);
        }
    }
}

#[test]
fn edits_while_pages_load_never_hold_the_song() {
    for stems in [1, 9] {
        let mut rig = Rig::new(songs(stems), 2 * MS);
        rig.cue(1.);
        rig.started();
        for i in 0..1100 {
            if i % 3 == 0 {
                rig.edit(|p| p.tracks[0].gain = (0.5 + 0.1 * (i % 4) as f32) / stems as f32);
            }
            assert_eq!(rig.block(), 0, "block {i}, beat {}", rig.live.beat);
        }
        assert_eq!(rig.live.media_status(), (0, 0));
    }
}

#[test]
fn edits_while_the_loop_entry_loads_keep_the_wrap_seamless() {
    let mut rig = Rig::new(songs(2), 8 * MS);
    rig.cue(10.7);
    rig.started();
    let mut wraps = 0;
    for i in 0..500 {
        let before = rig.live.beat;
        rig.edit(|p| p.tracks[1].pan = 0.1 * (i % 3) as f32);
        assert_eq!(rig.block(), 0, "block {i}, beat {before}");
        wraps += usize::from(rig.live.beat < before);
    }
    assert_eq!(wraps, 3);
    assert_eq!(rig.live.media_status(), (0, 0));
}

#[test]
fn a_cue_just_before_the_loop_end_waits_for_the_loop_entry_too() {
    let mut rig = Rig::new(songs(1), 6 * MS);
    rig.cue(10.95);
    rig.started();
    rig.edit(|p| p.loop_start = 5.);
    rig.cue(10.99);
    assert!(rig.started() > 0);
    for i in 0..40 {
        assert_eq!(rig.block(), 0, "block {i}, beat {}", rig.live.beat);
    }
    assert!(rig.live.beat < 6.);
    assert_eq!(rig.live.media_status(), (0, 0));
}

#[test]
fn a_disk_slower_than_the_lookahead_holds_the_wrap_in_sync_and_reports_it() {
    for start in [0., 9.] {
        let mut rig = Rig::new(songs(1), 90 * MS);
        rig.edit(|p| {
            let clip = &mut p.tracks[0].clips[0];
            clip.start = start;
            clip.length = 11. - start;
        });
        rig.cue(10.7);
        rig.started();
        let held = (0..160).map(|_| rig.block()).sum::<usize>();
        assert!(held > 0 && held < 60 * MS as usize, "{held} from {start}");
        assert!(rig.live.beat > 9. && rig.live.beat < 10.7);
        assert_eq!(rig.live.media_status(), (held as u64, 0));
    }
}

#[test]
fn an_edit_that_needs_an_unread_page_waits_for_it_and_reports_the_gap() {
    for left in [4000., 200.] {
        let mut rig = Rig::new(songs(2), 6 * MS);
        rig.cue(1.);
        rig.started();
        for _ in 0..20 {
            assert_eq!(rig.block(), 0);
        }
        let edge = 20. * STREAM_PAGE as f64 - left;
        let offset = edge / SR as f64 - rig.live.beat * 0.5;
        rig.edit(|p| p.tracks[0].clips[0].audio.as_mut().unwrap().offset = offset);
        let held = (0..30).map(|_| rig.block()).sum::<usize>();
        assert!(held > 0 && held < 20 * MS as usize, "{held}");
        assert_eq!(rig.live.media_status(), (held as u64, 0));
    }
}
