use super::*;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

fn song() -> Project {
    let mut p = Project::blank("Relay");
    p.length = 8.;
    p.loop_end = 3.;
    p.loop_start = 1.;
    p.swing = 0.4;
    p.metronome = true;
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 4.,
                bpm: 142.,
                ramp: true,
            },
            TempoPoint {
                beat: 6.,
                bpm: 93.,
                ramp: false,
            },
        ],
        vec![MeterPoint {
            beat: 4.,
            numerator: 7,
            denominator: 8,
        }],
    )
    .unwrap();
    let t = &mut p.tracks[0];
    t.patch.graph = Some(Arc::new(cadence_grid::presets().remove(0).1));
    t.patch.fx_graph = Some(Arc::new(cadence_grid::effect_presets().remove(0).1));
    t.patch.release = 1.25;
    t.clips[0].length = 8.;
    t.clips[0].notes = [(0., 60), (0.25, 67), (5., 70), (7., 65)]
        .into_iter()
        .enumerate()
        .map(|(i, (start, pitch))| Note {
            id: i as u64 + 11,
            start,
            length: 1.,
            pitch,
            velocity: 0.76,
        })
        .collect();
    t.clips[0].performance = vec![PerformancePoint {
        beat: 0.4,
        state: Expression {
            bend: -1500,
            expression: 90,
            ..Default::default()
        },
    }];
    t.inserts.push(Effect::new(EffectKind::Drive));
    t.automation = [
        Param::Gain,
        Param::Pan,
        Param::Motion,
        Param::Delay,
        Param::Reverb,
    ]
    .into_iter()
    .map(|param| Automation {
        param,
        points: vec![
            Point {
                beat: 0.,
                value: 0.1,
            },
            Point {
                beat: 7.3,
                value: 0.7,
            },
        ],
    })
    .collect();
    t.routing.output = Some(3);
    t.routing.sends = vec![
        MixSend {
            target: 4,
            db: -9.,
            pre: true,
        },
        MixSend {
            target: 5,
            db: -12.,
            pre: false,
        },
    ];
    for id in 3..=6 {
        p.tracks.push(Track {
            id,
            ..Default::default()
        });
    }
    p.tracks[2].inserts.push(Effect::new(EffectKind::Reverb));
    p.tracks[3].inserts.push(Effect::new(EffectKind::Tape));
    p.tracks[4].clips = vec![Clip {
        id: 7,
        name: "Bass".into(),
        length: 8.,
        notes: vec![Note {
            id: 8,
            start: 0.,
            length: 8.,
            pitch: 42,
            velocity: 0.75,
        }],
        ..Default::default()
    }];
    p.tracks[4].routing.duck = Some(Ducker {
        source: 1,
        ..Default::default()
    });
    p.inserts.push(Effect::new(EffectKind::Tape));
    p.validate().unwrap();
    p
}

fn print(p: &Project, root: &Path, rate: u32) -> Project {
    let sample =
        cadence_audio::print_track(p, 1, rate, root, PrintSpan::Track, |_| Ok(())).unwrap();
    install(p, 1, p.next_id(), sample, PrintSpan::Track).unwrap()
}

fn mix(p: &Project, dir: &Path, rate: u32) -> Vec<u8> {
    let path = dir.join("mix.wav");
    cadence_audio::export_wav(p, &path, rate).unwrap();
    fs::read(path).unwrap()
}

#[track_caller]
fn parity(a: &[u8], b: &[u8]) {
    assert_eq!(a.len(), b.len());
    assert_eq!(
        a.iter().zip(b).position(|(l, r)| l != r),
        None,
        "First different WAV byte"
    );
}

#[test]
fn printed_grid_keeps_mapped_release_mix_and_keys_through_save_and_return() {
    let dir = tempfile::tempdir().unwrap();
    let p = song();
    let root = dir.path();
    let printed = print(&p, root, 44100);
    assert_eq!(printed.length, p.length);
    let t = &printed.tracks[1];
    assert_eq!(t.routing, p.tracks[0].routing);
    assert_eq!(t.automation, p.tracks[0].automation);
    assert!(t.patch.graph.is_none() && t.patch.fx_graph.is_some());
    assert_eq!(printed.tracks[5].routing.duck.unwrap().source, t.id);
    let sample = &printed.media[0].sample;
    let mark = t.clips[0].audio.unwrap().print_end.unwrap() as usize;
    assert!(sample.frames[mark..].iter().any(|f| f[0].abs() > 1e-5));
    let reference = mix(&p, root, 44100);
    parity(&reference, &mix(&printed, root, 44100));
    let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&printed).unwrap()).unwrap();
    parity(&reference, &mix(&reopened, root, 44100));
    let mut studio = Studio::startup(true);
    studio.session = Session::new(p.clone()).unwrap();
    studio.finish_print(reopened, t.id, Author::Agent).unwrap();
    studio.session.undo().unwrap();
    assert_eq!(**studio.session.project(), p);
    studio.session.redo().unwrap();
    assert!(studio.return_to_source(t.id, 6, Author::Agent).is_err());
    studio.return_to_source(t.id, 1, Author::Agent).unwrap();
    settle(&mut studio);
    let restored = studio.session.project();
    assert!(restored.tracks[1].muted);
    assert_eq!(restored.tracks[0], p.tracks[0]);
    assert_eq!(restored.tracks[5], p.tracks[4]);
    parity(&reference, &mix(restored, root, 44100));
    studio.session.undo().unwrap();
    assert_eq!(**studio.session.project(), printed);
}

#[test]
fn long_audio_print_streams_stereo_and_cancels_without_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = Project::blank("Long audio");
    p.bpm = 120.;
    p.length = 72.;
    let mut writer = cadence_audio::MediaWriter::new(root, 8000).unwrap();
    for i in 0..36 {
        writer.write(&vec![[i as f32 / 40., -0.7]; 8000]).unwrap();
    }
    p.media.push(Media {
        id: 3,
        sample: writer.finish("Room".into(), 0).unwrap(),
    });
    let c = &mut p.tracks[0].clips[0];
    c.length = 72.;
    c.audio = Some(AudioRegion {
        source: 3,
        reverse: true,
        fade_in: 0.2,
        fade_out: 0.1,
        ..Default::default()
    });
    let printed = print(&p, root, 8000);
    assert!(printed.media[1].sample.disk.is_some());
    assert_eq!(printed.sample_frames(), 0);
    parity(&mix(&p, root, 8000), &mix(&printed, root, 8000));
    let result = cadence_audio::print_track(&p, 1, 8000, root, PrintSpan::Track, |n| {
        ensure!(n < 260000, "Cancelled");
        Ok(())
    });
    assert_eq!(result.unwrap_err().to_string(), "Cancelled");
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn refuse_receivers_silent_sources_bad_links_and_missing_racks() {
    let dir = tempfile::tempdir().unwrap();
    let p = song();
    let mut s = Studio::startup(true);
    s.session = Session::new(p.clone()).unwrap();
    for track in [3, 4, 5] {
        assert!(
            s.start_print(track, PrintSpan::Track, Author::Agent)
                .unwrap_err()
                .to_string()
                .contains("receives")
        );
    }
    let silent = Project::blank("No clips");
    assert!(
        cadence_audio::print_track(&silent, 1, 8000, dir.path(), PrintSpan::Track, |_| Ok(()))
            .is_err()
    );
    let mut printed = print(&p, dir.path(), 8000);
    let id = printed.tracks[1].id;
    let removed = printed
        .apply(&[Edit::RemoveTrack { track: 1 }], printed.next_id(), &[])
        .unwrap();
    assert_eq!(removed.project.track(id).unwrap().print_source, None);
    printed.tracks[0].plugins.push(Plugin {
        id: "d".repeat(64),
        kind: PluginKind::Effect,
        name: "Unavailable".into(),
        wet: 1.,
        bypass: false,
        params: vec![],
    });
    s.session = Session::new(printed.clone()).unwrap();
    assert!(s.return_to_source(id, 1, Author::Agent).is_err());
    assert_eq!(**s.session.project(), printed);
    assert!(s.session.undoable().is_none());
    let _ = mix(&printed, dir.path(), 8000);
}

fn settle(s: &mut Studio) {
    let until = Instant::now() + Duration::from_secs(15);
    while s.printing.active() {
        assert!(Instant::now() < until);
        s.pump_print();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(s.busy, 0);
}

#[test]
fn only_current_authorized_render_can_commit() {
    let mut s = Studio::startup(true);
    let mut p = song();
    p.length = 91.;
    s.status.sample_rate = 8000;
    s.session = Session::new(p.clone()).unwrap();
    let rev = s.session.revision();
    s.open_print();
    let job = s.start_print(1, PrintSpan::Track, Author::You).unwrap()["job"]
        .as_u64()
        .unwrap();
    assert!(s.cancel_print(job, Author::Agent).is_err());
    assert!(s.cancel_print(job + 1, Author::You).is_err());
    s.dismiss();
    settle(&mut s);
    assert_eq!(s.session.revision(), rev);
    assert_eq!(s.printing.status["state"], "cancelled");
    s.start_print(1, PrintSpan::Track, Author::Agent).unwrap();
    s.select(Some(6), None, None, None).unwrap();
    s.select(Some(1), Some(2), None, None).unwrap();
    settle(&mut s);
    assert_eq!(s.printing.status["state"], "cancelled");
    assert_eq!(s.session.revision(), rev);
    s.start_print(1, PrintSpan::Track, Author::Agent).unwrap();
    assert!(s.start_print(1, PrintSpan::Track, Author::Agent).is_err());
    p.name = "Changed".into();
    s.session
        .commit("Rename", Author::You, Arc::new(p.clone()))
        .unwrap();
    settle(&mut s);
    assert_eq!(s.printing.status["state"], "cancelled");
    assert_eq!(**s.session.project(), p);
    assert_eq!(s.session.revision(), rev + 1);
}

#[test]
fn printing_transfers_solo_preserves_independent_edits_and_validates_markers() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = song();
    p.tracks[0].solo = true;
    let root = dir.path();
    let mut pair = print(&p, root, 8000);
    let id = pair.tracks[1].id;
    assert!(!pair.tracks[0].solo && pair.tracks[1].solo);
    parity(&mix(&p, root, 8000), &mix(&pair, root, 8000));
    let mut invalid = pair.clone();
    invalid.tracks[1].clips[0].audio.as_mut().unwrap().print_end = Some(u32::MAX);
    assert!(invalid.validate().is_err());
    invalid = pair.clone();
    invalid.tracks[1].print_source = Some(id);
    assert!(invalid.validate().is_err());
    invalid.tracks[1].print_source = Some(10000);
    assert!(invalid.validate().is_err());
    pair.tracks[0].name = "Reworked".into();
    pair.tracks[0].clips[0].notes[0].pitch = 73;
    pair.tracks[1].name = "Reversed".into();
    let c = &mut pair.tracks[1].clips[0];
    let a = c.audio.as_mut().unwrap();
    a.reverse = true;
    a.fade_in = 0.2;
    let mut studio = Studio::startup(true);
    studio.session = Session::new(pair.clone()).unwrap();
    studio.return_to_source(id, 1, Author::Agent).unwrap();
    settle(&mut studio);
    let after = studio.session.project();
    assert!(after.tracks[0].solo && !after.tracks[1].solo);
    for (t, prior) in after.tracks.iter().zip(&pair.tracks).take(2) {
        assert_eq!(t.name, prior.name);
        assert_eq!(t.clips, prior.clips);
    }
    studio.session.undo().unwrap();
    assert_eq!(**studio.session.project(), pair);
}
