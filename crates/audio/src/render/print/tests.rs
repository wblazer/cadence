use super::*;
use cadence_core::{AudioRegion, Clip, Media};

fn freeze(p: &Project) -> Project {
    let dir = tempfile::tempdir().unwrap();
    let print = print_track(p, 1, 48000, dir.path(), PrintSpan::Track, |_| Ok(())).unwrap();
    let mut song = p.clone();
    let next = song.next_id();
    song.tracks[0].muted = true;
    song.media.push(Media {
        id: next,
        sample: print.sample,
    });
    song.tracks.push(Track {
        id: next + 1,
        print_source: Some(1),
        print_latency: print.latency,
        reverb: 0.,
        clips: vec![Clip {
            id: next + 2,
            name: "Printed".to_owned(),
            length: p.length,
            audio: Some(AudioRegion {
                source: next,
                print_end: Some(p.sample_at(p.length, 48000) as u32),
                ..Default::default()
            }),
            ..Default::default()
        }],
        ..Default::default()
    });
    song.validate().unwrap();
    song
}

fn live(p: Project) -> Renderer {
    let mut r = Renderer::new(Plan::new(Arc::new(p), 48000.), 48000., false);
    r.play();
    r
}

#[test]
fn program_release_click_and_live_swap_do_not_retrigger_parked_voices() {
    let mut p = crate::tests::project();
    p.tracks[0].clips[0].notes[0].length = p.length;
    p.tracks[0].patch.release = 0.75;
    p.metronome = true;
    let printed = freeze(&p);
    let mut a = live(p);
    let mut b = live(printed.clone());
    assert!(b.plan.score.events.is_empty());
    let mut next = Plan::new(Arc::new(printed), 48000.);
    let stats = allocation_counter::measure(|| {
        for _ in 0..100_000 {
            assert_eq!(a.frame(), b.frame());
        }
        a.seek(0.);
        a.play();
        for _ in 0..8192 {
            a.frame();
        }
        assert_eq!(a.voices.len(), 1);
        a.replace(&mut next);
        a.note_on(1, 60, 1.);
        for _ in 0..2048 {
            a.frame();
        }
        assert!(a.voices.is_empty());
        a.seek(1.);
        for _ in 0..2048 {
            a.frame();
        }
        assert!(a.voices.is_empty());
        assert_eq!(a.track_frame(0), SILENCE);
        assert!(a.plan.mix.active.contains(&1));
    });
    assert_eq!(stats.count_total, 0);
}

#[test]
fn a_release_cut_does_not_play_later_music_from_a_print() {
    let mut p = crate::tests::project();
    p.tracks[0].clips[0].notes[0].length = p.length;
    let printed = freeze(&p);
    let mut r = Renderer::new(Plan::new(Arc::new(printed), 48000.), 48000., true);
    r.release_at(24000, 1.);
    r.play();
    let mut audible = false;
    for _ in 0..24000 {
        audible |= r.frame() != SILENCE;
    }
    assert!(audible);
    r.frame();
    assert!(!r.playing && !r.plan.regions.ringing());
}

#[test]
fn print_clock_retains_native_alignment_and_a_half_sample_boundary() {
    let mut p = crate::tests::project();
    p.length += 1. / 48000.;
    let track = &mut p.tracks[0];
    track.clips[0].length = p.length;
    track.clips[0].notes[0].length = p.length;
    track.print_latency = Some(0.2);
    let printed = freeze(&p);
    let mut a = live(p);
    let mut b = live(printed);
    for i in 0..120000 {
        assert_eq!(a.frame(), b.frame(), "Frame {i}");
    }
    assert!(b.voices.is_empty());
}

#[test]
#[ignore = "timing study of in-memory 256-frame playback"]
fn grid_print_cost() {
    use std::time::Instant;
    let mut p = crate::tests::project();
    p.tracks[0].patch.graph = Some(Arc::new(cadence_grid::presets().remove(0).1));
    let mut note = p.tracks[0].clips[0].notes[0];
    note.velocity = 0.26;
    note.length = 4.;
    p.tracks[0].clips[0].notes = (0..32)
        .map(|i| cadence_core::Note {
            id: i + 3,
            pitch: i as u8 + 44,
            ..note
        })
        .collect();
    let printed = freeze(&p);
    let mut reference = None;
    for (name, song) in [("Grid", p), ("Printed", printed)] {
        let mut r = live(song);
        let mut blocks = [0f64; 320];
        let mut audio = vec![SILENCE; blocks.len() * 256];
        let stats = allocation_counter::measure(|| {
            for (dst, t) in audio.chunks_mut(256).zip(&mut blocks) {
                let at = Instant::now();
                for frame in dst {
                    *frame = r.frame();
                }
                *t = at.elapsed().as_secs_f64() * 1e3;
            }
        });
        assert_eq!(stats.count_total, 0);
        blocks.sort_by(f64::total_cmp);
        println!(
            "{name} · {} running voices · 48 kHz × 256 frames · p50 {:.3} ms · p99 {:.3} ms · max {:.3} ms · {} callback allocations",
            r.voices.len(),
            blocks[160],
            blocks[316],
            blocks[319],
            stats.count_total
        );
        if let Some(a) = reference.as_ref() {
            assert!(&audio == a);
        } else {
            reference = Some(audio);
        }
    }
}
