use super::*;
use crate::{export_frames, export_stems, listen};
use serde_json::json;

#[test]
fn no_heap_activity_for_map_seek_wrap_or_replacement() {
    let mut p = mapped(&project());
    p.loop_start = 0.4;
    p.loop_end = 0.9;
    p.looping = true;
    p.metronome = true;
    let mut r = at_rate(&p, 48000, false);
    let mut next = Plan::new(Arc::new(project()), 48000.);
    let stats = allocation_counter::measure(|| {
        r.seek(0.55);
        for i in 0..50000 {
            if i == 20000 || i == 25000 {
                r.replace(&mut next);
            }
            std::hint::black_box(r.frame());
        }
    });
    assert_eq!(stats.count_total, 0);
    assert_eq!(stats.count_current, 0);
}

#[test]
#[ignore = "in-memory conductor timing study"]
fn conductor_cost() {
    let mut p = project();
    p.length = 512.;
    for name in ["constant", "steps", "ramps"] {
        if name != "constant" {
            p.conductor = Conductor::new(
                (1..=32768)
                    .map(|i| TempoPoint {
                        beat: i as f64 / 64.,
                        bpm: if i % 2 == 0 { 61.23 } else { 217.89 },
                        ramp: name == "ramps",
                    })
                    .collect(),
                vec![],
            )
            .unwrap();
        }
        let mut r = at_rate(&p, 48000, true);
        let mut costs = Vec::with_capacity(2048);
        let mut error = 0f64;
        for i in 1..=2048 {
            let start = Instant::now();
            for _ in 0..256 {
                std::hint::black_box(r.frame());
            }
            costs.push(start.elapsed().as_secs_f64() * 1e6);
            error = error.max((p.seconds_at(r.beat) * 48000. - (i * 256) as f64).abs());
        }
        costs.sort_by(f64::total_cmp);
        println!(
            "{name}: 256 frames @ 48000 Hz p50 {:.3} us, p99 {:.3} us, max error {error:.10} frames",
            costs[1024], costs[2027]
        );
        assert!(error < 0.000001);
    }
}

fn mapped(p: &Project) -> Project {
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"op":"tempo_point","beat":0.625,"bpm":60,"ramp":true},
        {"op":"tempo_point","beat":1.5,"bpm":172},
        {"op":"tempo_point","beat":2.25,"bpm":93.25,"ramp":true},
        {"op":"meter","beat":0,"numerator":3,"denominator":8},
        {"op":"meter","beat":1.5,"numerator":5,"denominator":16}
    ]))
    .unwrap();
    (*p.apply(&edits, p.next_id(), &[]).unwrap().project).clone()
}

fn at_rate(p: &Project, sr: u32, offline: bool) -> Renderer {
    let plan = Plan::new(Arc::new(p.clone()), sr as f32);
    let mut r = Renderer::new(plan, sr as f32, offline);
    r.play();
    r
}

#[test]
fn signal_at_a_step_after_a_ramp_matches_frame_conversion_and_offline_files() {
    let mut p = mapped(&project());
    let note = &mut p.tracks[0].clips[0].notes[0];
    note.start = 1.5;
    note.length = 0.65;
    p.tracks[0].automation.push(Automation {
        param: Param::Pan,
        points: vec![
            Point {
                beat: 1.5,
                value: -1.,
            },
            Point {
                beat: 2.,
                value: 1.,
            },
        ],
    });
    for sr in [8000, 44100, 48000, 96000] {
        let mut r = at_rate(&p, sr, true);
        let attack = p.sample_at(1.5, sr);
        for _ in 0..attack {
            assert_eq!(r.frame(), SILENCE);
        }
        assert!((p.seconds_at(r.beat) - attack as f64 / sr as f64).abs() < 1e-10);
        let left = signal(&mut r, (sr / 60) as usize);
        let energy =
            |samples: &[Frame], ch: usize| samples.iter().map(|x| x[ch].abs()).sum::<f32>();
        assert!(energy(&left, 0) > 3. * energy(&left, 1));
        for _ in attack + left.len() as u64..p.sample_at(2., sr) {
            r.frame();
        }
        let right = signal(&mut r, (sr / 60) as usize);
        assert!(energy(&right, 1) > 3. * energy(&right, 0));
        let path = tempfile::NamedTempFile::new().unwrap();
        export_wav(&p, path.path(), sr).unwrap();
        let mut wav = hound::WavReader::open(path.path()).unwrap();
        assert_eq!(
            wav.duration() as u64,
            p.sample_at(p.length, sr) + 4 * sr as u64
        );
        let first = wav.samples::<i32>().position(|x| x.unwrap() != 0).unwrap() as u64 / 2;
        assert!((attack..attack + 8).contains(&first));
    }
    let listen = listen(&p, 1., 1.5, true).unwrap();
    assert_eq!(listen.analysis["start_frame"], p.sample_at(1., 48000));
    assert_eq!(listen.analysis["end_frame"], p.sample_at(2.5, 48000));
    assert_eq!(listen.analysis["silent"], false);
    let mut zip = tempfile::NamedTempFile::new().unwrap();
    let manifest = export_stems(&p, zip.as_file_mut(), 44100).unwrap();
    assert_eq!(manifest["time_signature"], "3/8");
    assert_eq!(manifest["conductor"], json!(p.conductor));
    assert_eq!(manifest["frames"], export_frames(&p, 44100));
    assert_eq!(manifest["tail_frames"], 4 * 44100);
}

#[test]
fn seek_live_swap_and_fractional_wrap_preserve_clock_phase() {
    let mut p = mapped(&project());
    p.looping = true;
    p.loop_start = 0.56666667;
    p.loop_end = 1.575;
    let sr = 44100;
    let mut r = at_rate(&p, sr, false);
    r.seek(p.loop_start);
    let span = p.seconds_between(p.loop_start, p.loop_end);
    for frame in 1..=252000 {
        r.frame();
        if frame % 61 == 0 {
            let delta = p.seconds_between(p.loop_start, r.beat)
                - (frame as f64 / sr as f64).rem_euclid(span);
            assert!(delta.abs() < 1e-9 || (delta.abs() - span).abs() < 1e-9);
        }
    }
    let at = r.beat;
    p.bpm = 87.;
    let mut replacement = Plan::new(Arc::new(p.clone()), sr as f32);
    r.replace(&mut replacement);
    assert_eq!(r.beat, at);
    r.frame();
    assert!((p.seconds_between(at, r.beat) - 1. / sr as f64).abs() < 1e-9);
    r.seek(2.25);
    for _ in 0..4410 {
        r.frame();
    }
    assert!((p.seconds_between(2.25, r.beat) - 0.1).abs() < 1e-9);
}

#[test]
fn click_obeys_denominator_and_accents_the_new_downbeat() {
    let mut p = mapped(&project());
    p.tracks.clear();
    p.metronome = true;
    let mut r = at_rate(&p, 48000, false);
    let samples = signal(&mut r, p.sample_at(2.875, 48000) as usize);
    for beat in [0., 0.5, 1., 1.5, 1.75, 2., 2.25, 2.5, 2.75] {
        let at = p.sample_at(beat, 48000) as usize;
        let click = &samples[at..at + 960];
        assert!(max(click) > 0.01);
        let crossings = click
            .windows(2)
            .filter(|pair| pair[0][0] * pair[1][0] < 0.)
            .count();
        assert_eq!(crossings > 55, matches!(beat, 0. | 1.5 | 2.75));
    }
}

#[test]
fn tape_keeps_source_seconds_through_tempo_edits_splits_moves_and_seek() {
    for reverse in [false, true] {
        let p = mapped(&tape(reverse));
        let c = p.clip(2).unwrap().1;
        assert!((p.duration(c.start, c.length) - 1.).abs() < 1e-10);
        let split = p
            .apply(
                &[Edit::Split {
                    clip: 2,
                    beat: 0.875,
                    id: Some(4),
                }],
                4,
                &[],
            )
            .unwrap()
            .project;
        let whole = channel(&mut renderer(p.clone(), true), 61000);
        let cut = channel(&mut renderer((*split).clone(), true), 61000);
        let at = p.sample_at(c.start, 48000) as usize;
        assert_eq!(max(&whole[..at]), 0.);
        assert!(max(&whole[at..at + 48000]) > 0.03);
        assert_eq!(max(&whole[at + 48000..]), 0.);
        assert_eq!(whole, cut);
        let mut seek = renderer((*split).clone(), true);
        seek.seek(p.beat_at_sample(39000, 48000));
        let chased = channel(&mut seek, 2000);
        for (x, y) in whole[39000..41000]
            .iter()
            .flatten()
            .zip(chased.iter().flatten())
        {
            assert!((x - y).abs() < 1e-6);
        }
        let edits: Vec<Edit> = serde_json::from_value(json!([
            {"op":"clip","clip":2,"start":2.15},
            {"op":"duplicate_clip","clip":2,"start":0.5,"id":4}
        ]))
        .unwrap();
        let moved = p.apply(&edits, 4, &[]).unwrap().project;
        for id in [2, 4] {
            let copy = moved.clip(id).unwrap().1;
            assert!((moved.duration(copy.start, copy.length) - 1.).abs() < 1e-10);
            assert_eq!(copy.audio, c.audio);
        }
    }
}
