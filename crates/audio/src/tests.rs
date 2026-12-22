use crate::{Engine, dsp::*, export_wav, render::*};
use cadence_core::*;
mod performance;
mod regions;
mod routing;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const SR: f32 = 48_000.;

pub fn project() -> Project {
    let mut p = Project {
        bpm: 120.,
        length: 4.,
        loop_end: 4.,
        looping: false,
        tracks: vec![Track {
            patch: Patch {
                instrument: Instrument::Synth,
                wave_a: Wave::Sine,
                fm: 0.,
                morph: 0.,
                motion: 0.,
                tone: 1.,
                sustain: 1.,
                release: 0.03,
                ..Default::default()
            },
            reverb: 0.,
            clips: vec![Clip {
                name: "Tone".into(),
                length: 4.,
                notes: vec![Note {
                    id: 0,
                    start: 0.,
                    length: 2.,
                    pitch: 69,
                    velocity: 1.,
                }],
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    p.number_objects();
    p
}

fn renderer(p: Project, offline: bool) -> Renderer {
    let mut r = Renderer::new(Plan::new(Arc::new(p), SR), SR, offline);
    r.play();
    r
}

fn signal(r: &mut Renderer, frames: usize) -> Vec<Frame> {
    (0..frames).map(|_| r.frame()).collect()
}

fn max(audio: &[Frame]) -> f32 {
    audio.iter().copied().map(peak).fold(0., f32::max)
}

fn rms(audio: &[Frame]) -> f32 {
    (audio.iter().map(|x| x[0] * x[0]).sum::<f32>() / audio.len() as f32).sqrt()
}

#[test]
fn grid_effect_preserves_dry_and_processes_the_summed_track_without_replacing_voices() {
    let effects = cadence_grid::effect_presets();
    for source in [None, Some(Arc::new(cadence_grid::Graph::default()))] {
        let mut p = project();
        p.tracks[0].patch.graph = source.clone();
        let mut extra = p.tracks[0].clips[0].notes[0];
        extra.pitch = 60;
        p.tracks[0].clips[0].notes.push(extra);
        p.number_objects();
        let dry = signal(&mut renderer(p.clone(), true), 24000);
        p.tracks[0].patch.fx_graph = Some(Arc::new(effects[3].1.clone()));
        assert_eq!(signal(&mut renderer(p.clone(), true), 24000), dry);
        for (_, g) in effects.iter().take(3) {
            p.tracks[0].patch.fx_graph = Some(Arc::new(g.clone()));
            p.tracks[0].patch.fx_wet = 0.;
            assert_eq!(signal(&mut renderer(p.clone(), true), 24000), dry);
            p.tracks[0].patch.fx_wet = 1.;
            let wet = signal(&mut renderer(p.clone(), true), 24000);
            assert!(
                wet.iter()
                    .flatten()
                    .all(|v| v.is_finite() && v.abs() <= 0.971)
            );
            let diff: f32 = wet.iter().zip(&dry).map(|(a, b)| (a[0] - b[0]).abs()).sum();
            assert!(diff > 12., "{}: {diff}", g.name);
            assert_eq!(p.tracks[0].patch.graph, source);
        }
    }
}

#[test]
fn grid_effect_plan_swap_preserves_filter_state_and_panic_clears_it() {
    let mut p = project();
    p.tracks[0].patch.fx_graph = Some(Arc::new(cadence_grid::effect_presets().remove(1).1));
    let mut a = renderer(p.clone(), false);
    let mut b = renderer(p.clone(), false);
    signal(&mut a, 4429);
    signal(&mut b, 4429);
    p.name = "Same circuit".into();
    a.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    assert_eq!(signal(&mut a, 5000), signal(&mut b, 5000));
    p.tracks[0].patch.fx_wet = 0.;
    a.replace(&mut Plan::new(Arc::new(p), SR));
    let fade = signal(&mut a, 4096);
    assert!(fade.windows(2).all(|v| (v[0][0] - v[1][0]).abs() < 0.05));
    a.panic();
    assert_eq!(max(&signal(&mut a, 1800)[500..]), 0.);
}

fn hz(audio: &[Frame]) -> f32 {
    let up = audio
        .windows(2)
        .filter(|pair| pair[0][0] <= 0. && pair[1][0] > 0.)
        .count();
    up as f32 * SR / audio.len() as f32
}

#[test]
fn pitch_dynamics_release_and_modulation() {
    let mut p = project();
    let loud = signal(&mut renderer(p.clone(), true), 60_000);
    assert!((hz(&loud[4800..43200]) - 440.).abs() < 1.4);
    assert!(rms(&loud[..48000]) > 0.08);
    assert!(max(&loud[57_000..]) < 0.00001);
    p.tracks[0].patch.mods.push(Modulation {
        source: Source::Velocity,
        target: Target::Tune,
        amount: 1.,
    });
    let high = signal(&mut renderer(p.clone(), true), 25_000);
    assert!((hz(&high[1000..25000]) - 880.).abs() < 2.1);
    p.tracks[0].clips[0].notes[0].velocity = 0.33;
    let quiet = signal(&mut renderer(p, true), 24_000);
    assert!(rms(&quiet) < rms(&loud[..24000]) * 0.35);
}

#[test]
fn scheduled_onset_and_swing_are_sample_accurate() {
    let mut p = project();
    p.tracks[0].clips[0].notes[0].start = 0.25;
    for (swing, start) in [(0., 6000), (0.5, 7800), (1., 9600)] {
        p.swing = swing;
        let mut r = renderer(p.clone(), true);
        assert_eq!(max(&signal(&mut r, start)), 0.);
        assert!(peak(r.frame()) > 0.);
    }
}

#[test]
fn loop_end_exclusive_and_transport_chases_held_notes() {
    let mut p = project();
    p.looping = true;
    p.loop_start = 0.25;
    p.loop_end = 0.75;
    let mut r = renderer(p.clone(), false);
    r.seek(0.5);
    let x = signal(&mut r, 18001);
    assert!(rms(&x) > 0.06);
    assert!((r.beat - (0.25 + 1. / 24000.)).abs() < 1e-9, "{}", r.beat);
    r.pause();
    let paused = r.beat;
    assert_eq!(max(&signal(&mut r, 500)[160..]), 0.);
    assert_eq!(paused, r.beat);
    p.tracks[0].clips[0].notes[0].start = 0.75;
    let mut r = renderer(p, false);
    assert_eq!(max(&signal(&mut r, 48000)), 0.);
}

#[test]
fn explicit_seek_after_a_loop_plays_the_later_phrase_and_can_rearm() {
    let mut p = project();
    p.looping = true;
    p.loop_start = 0.25;
    p.loop_end = 0.75;
    p.tracks[0].clips[0].notes[0].start = 2.;
    let mut r = renderer(p, false);
    r.seek(0.75);
    assert_eq!(max(&signal(&mut r, 12000)), 0.);
    assert!((r.beat - 1.25).abs() < 1e-9);
    r.pause();
    r.seek(2.);
    r.play();
    assert!(rms(&signal(&mut r, 4000)) > 0.01);
    r.seek(0.5);
    signal(&mut r, 12000);
    assert!((r.beat - 0.5).abs() < 1e-9);
}

#[test]
fn fractional_loops_carry_subsample_time_through_every_wrap() {
    let mut p = project();
    p.bpm = 143.7;
    p.looping = true;
    p.loop_start = 0.;
    p.loop_end = 0.0625;
    p.tracks.clear();
    let count = 271_339;
    let expected = (count as f64 * p.bpm / (60. * SR as f64)).rem_euclid(p.loop_end);
    let mut r = renderer(p, false);
    for _ in 0..count {
        r.frame();
    }
    assert!(
        (r.beat - expected).abs() < 1e-11,
        "{} vs {expected}",
        r.beat
    );
}

#[test]
fn edits_preserve_phase_and_smooth_mute_seek_and_panic() {
    let mut p = project();
    let mut a = renderer(p.clone(), false);
    let mut b = renderer(p.clone(), false);
    signal(&mut a, 1234);
    signal(&mut b, 1234);
    p.name = "Live".into();
    a.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    assert_eq!(signal(&mut a, 2304), signal(&mut b, 2304));
    let before = a.beat;
    p.tracks[0].muted = true;
    a.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    assert_eq!(a.beat, before);
    let fade = signal(&mut a, 5120);
    assert!(max(&fade[..100]) > 0.07);
    assert!(max(&fade[4800..]) < 0.0001);
    p.tracks[0].muted = false;
    a.replace(&mut Plan::new(Arc::new(p), SR));
    let mut samples = signal(&mut a, 3200);
    a.seek(0.25);
    samples.extend(signal(&mut a, 670));
    a.panic();
    samples.extend(signal(&mut a, 480));
    assert_eq!(max(&samples[samples.len() - 200..]), 0.);
    assert!(samples.windows(2).all(|v| (v[0][0] - v[1][0]).abs() < 0.04));
}

#[test]
fn automation_pan_solo_and_meters_route_to_the_right_bus() {
    let mut p = project();
    let mut other = p.tracks[0].clone();
    other.solo = true;
    other.automation.push(Automation {
        param: Param::Pan,
        points: vec![
            Point {
                beat: 0.,
                value: -1.,
            },
            Point {
                beat: 0.5,
                value: -1.,
            },
            Point {
                beat: 1.,
                value: 1.,
            },
        ],
    });
    p.tracks.push(other);
    p.number_objects();
    let mut r = renderer(p, true);
    let audio = signal(&mut r, 40_000);
    assert!(audio[..12000].iter().all(|x| x[1] == 0.));
    assert!(audio[30000..].iter().all(|x| x[0].abs() < 0.001));
    let meters = r.meters();
    let tracks = r.peaks().read();
    assert_eq!(tracks[0], SILENCE);
    assert!(tracks[1][1] > 0.1);
    assert!(meters.master[1] > 0.1);
}

#[test]
fn sampler_native_rate_transposition_and_stereo() {
    let mut p = project();
    let patch = &mut p.tracks[0].patch;
    patch.instrument = Instrument::Sampler;
    patch.width = 1.;
    patch.sample = Some(Arc::new(Sample {
        disk: None,
        name: "test signal".into(),
        sample_rate: 24000,
        frames: (0..24_000)
            .map(|i| [sine(i as f32 * 220. / 24000.), 0.])
            .collect(),
    }));
    for (note, expected) in [(60, 220.), (72, 440.)] {
        p.tracks[0].clips[0].notes[0].pitch = note;
        let audio = signal(&mut renderer(p.clone(), true), 23500);
        assert!((hz(&audio[1000..]) - expected).abs() < 2.5);
        assert!(audio.iter().all(|x| x[1].abs() < 0.00001));
    }
}

#[test]
fn sampler_trim_uses_only_the_selected_native_frames() {
    let mut p = project();
    let patch = &mut p.tracks[0].patch;
    patch.instrument = Instrument::Sampler;
    patch.sample_start = 0.25;
    patch.sample_end = 0.5;
    patch.width = 1.;
    patch.sample = Some(Arc::new(Sample {
        disk: None,
        name: "cropped".into(),
        sample_rate: 24000,
        frames: (0..24_000)
            .map(|i| {
                let tone = sine(i as f32 * 220. / 24000.);
                if (6000..12_000).contains(&i) {
                    [0., tone]
                } else {
                    [tone, 0.]
                }
            })
            .collect(),
    }));
    p.tracks[0].clips[0].notes[0].pitch = 60;
    let audio = signal(&mut renderer(p, true), 20_000);
    assert!(audio.iter().all(|x| x[0].abs() < 0.00001));
    assert!(max(&audio[..12_000]) > 0.2);
    assert!(max(&audio[18_000..]) < 0.0001);
}

#[test]
fn sampler_rejects_above_nyquist_content_when_transposed_up() {
    let mut p = project();
    let t = &mut p.tracks[0];
    t.clips[0].notes[0].pitch = 72;
    t.patch.instrument = Instrument::Sampler;
    t.patch.sample = Some(Arc::new(Sample {
        disk: None,
        name: "ultrasonic".into(),
        sample_rate: 48000,
        frames: (0..48_000)
            .map(|i| [sine((i % 8) as f32 * 0.375); 2])
            .collect(),
    }));
    let audio = signal(&mut renderer(p, true), 12000);
    assert!(rms(&audio[2000..]) < 0.002);
}

#[test]
fn idle_edits_set_the_mix_before_the_next_attack() {
    let original = project();
    for setting in ["mute", "solo", "gain", "master"] {
        let mut quiet = original.clone();
        match setting {
            "mute" => quiet.tracks[0].muted = true,
            "solo" => quiet.tracks.push(Track {
                id: 4,
                solo: true,
                ..Default::default()
            }),
            "gain" => quiet.tracks[0].gain = 0.,
            _ => quiet.master = 0.,
        }
        let mut live = Renderer::new(Plan::new(Arc::new(original.clone()), SR), SR, false);
        live.replace(&mut Plan::new(Arc::new(quiet.clone()), SR));
        assert_eq!(max(&signal(&mut live, 512)), 0.);
        live.note_on(1, 69, 1.);
        assert_eq!(max(&signal(&mut live, 4096)), 0., "{setting}");

        let mut restored = Renderer::new(Plan::new(Arc::new(quiet), SR), SR, false);
        restored.replace(&mut Plan::new(Arc::new(original.clone()), SR));
        let mut fresh = Renderer::new(Plan::new(Arc::new(original.clone()), SR), SR, false);
        restored.note_on(1, 69, 1.);
        fresh.note_on(1, 69, 1.);
        assert_eq!(
            signal(&mut restored, 512),
            signal(&mut fresh, 512),
            "{setting}"
        );
    }
}

#[test]
fn changed_graph_keeps_audition_gate_and_delete_releases_it() {
    let mut p = project();
    let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), SR), SR, false);
    r.note_on(1, 64, 0.85);
    let a = signal(&mut r, 5000);
    p.tracks[0].patch.graph = Some(Arc::new(cadence_grid::Graph::default()));
    r.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    let b = signal(&mut r, 5000);
    assert!(rms(&b[1000..]) > 0.02);
    assert!((a.last().unwrap()[0] - b[0][0]).abs() < 0.01);
    p.tracks.clear();
    r.replace(&mut Plan::new(Arc::new(p), SR));
    let silence = signal(&mut r, 12_000);
    assert!(max(&silence[10000..]) < 0.0001);
}

#[test]
fn edits_chase_repitched_notes_and_choke_muted_clips() {
    let mut p = project();
    let mut r = renderer(p.clone(), false);
    signal(&mut r, 2500);
    p.tracks[0].clips[0].notes[0].pitch = 57;
    r.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    let audio = signal(&mut r, 27000);
    assert!((hz(&audio[3000..]) - 220.).abs() < 2.1);
    p.tracks[0].clips[0].muted = true;
    r.replace(&mut Plan::new(Arc::new(p), SR));
    let audio = signal(&mut r, 13000);
    assert!(max(&audio[10000..]) < 0.00001);
}

#[test]
fn metronome_and_preview_are_independent_of_arrangement() {
    let mut p = project();
    p.tracks[0].clips.clear();
    p.metronome = true;
    assert_eq!(max(&signal(&mut renderer(p.clone(), true), 6000)), 0.);
    let mut r = renderer(p, false);
    let clicks = signal(&mut r, 27000);
    assert!(max(&clicks[..3000]) > 0.05);
    assert!(max(&clicks[12000..23500]) < 0.0001);
    assert!(max(&clicks[24000..]) > 0.05);
    r.pause();
    r.note_on(1, 57, 0.9);
    assert!(rms(&signal(&mut r, 12000)) > 0.05);
    r.note_off(1, 57);
    assert!(max(&signal(&mut r, 12000)[9000..]) < 0.00001);
}

#[test]
fn graph_programs_replace_the_source_and_follow_note_off() {
    let mut p = project();
    p.tracks[0].clips[0].notes[0].pitch = 60;
    p.tracks[0].patch.instrument = Instrument::Sampler;
    p.tracks[0].patch.morph = 0.4;
    assert_eq!(max(&signal(&mut renderer(p.clone(), true), 3000)), 0.);
    for (name, graph) in cadence_grid::presets() {
        p.tracks[0].patch.graph = Some(Arc::new(graph));
        let mut r = renderer(p.clone(), true);
        let audio = signal(&mut r, 60_000);
        assert!(
            audio
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 0.971),
            "{name}"
        );
        assert!(max(&audio[..24000]) > 0.005, "{name}");
        assert!(max(&audio[57_000..]) < 0.001, "{name}");
    }
}

#[test]
fn palette_and_drums_are_audible_finite_and_safe() {
    let mut p = project();
    for &kind in Instrument::ALL {
        if kind == Instrument::Sampler {
            continue;
        }
        p.tracks[0].patch = Patch {
            instrument: kind,
            ..Default::default()
        };
        let pitches: &[u8] = if kind == Instrument::Kit {
            &[36, 37, 38, 39, 41, 42, 46, 49, 51, 56, 70, 75]
        } else {
            &[48, 69]
        };
        for &pitch in pitches {
            p.tracks[0].clips[0].notes[0].pitch = pitch;
            let audio = signal(&mut renderer(p.clone(), true), 12_000);
            assert!(
                audio
                    .iter()
                    .flatten()
                    .all(|x| x.is_finite() && x.abs() < 0.971),
                "{kind:?} {pitch}"
            );
            assert!(rms(&audio) > 0.005, "{kind:?} {pitch}: {}", rms(&audio));
        }
    }
}

#[test]
fn insert_order_bypass_and_extreme_levels() {
    let mut p = project();
    let dry = signal(&mut renderer(p.clone(), true), 36000);
    for &kind in EffectKind::ALL {
        p.inserts = vec![Effect {
            kind,
            bypass: true,
            mix: 0.8,
            ..Default::default()
        }];
        assert_eq!(signal(&mut renderer(p.clone(), true), 36000), dry);
        p.inserts[0].bypass = false;
        let wet = signal(&mut renderer(p.clone(), true), 36000);
        assert!(
            wet.iter()
                .zip(&dry)
                .any(|(a, b)| (a[0] - b[0]).abs() > 0.005),
            "{kind:?}"
        );
    }
    p.inserts = EffectKind::ALL
        .iter()
        .map(|&kind| Effect {
            kind,
            mix: 0.85,
            time: 1.,
            amount: 1.,
            tone: 1.,
            bypass: false,
        })
        .collect();
    p.master = 2.;
    p.tracks[0].gain = 2.;
    p.tracks = vec![p.tracks[0].clone(); 16];
    p.number_objects();
    let audio = signal(&mut renderer(p.clone(), true), 48000);
    assert!(
        audio
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= 0.971)
    );
    p.inserts.reverse();
    assert_ne!(audio, signal(&mut renderer(p, true), 48000));
}

#[test]
fn wav_is_deterministic_and_excludes_loop_and_click() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    let mut p = project();
    export_wav(&p, &a, 24000).unwrap();
    p.looping = true;
    p.loop_end = 0.75;
    p.metronome = true;
    export_wav(&p, &b, 24000).unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    let mut reader = hound::WavReader::open(a).unwrap();
    assert_eq!(reader.duration(), 24000 * 6);
    assert_eq!(reader.spec().bits_per_sample, 24);
    assert_eq!(reader.spec().channels, 2);
    let samples: Vec<_> = reader.samples::<i32>().map(Result::unwrap).collect();
    assert!(samples[..48000].iter().any(|v| v.abs() > 100_000));
    assert!(samples[96000..].iter().all(|v| *v == 0));
    assert!(export_wav(&p, &b, 0).is_err());
}

#[test]
fn silent_driver_audition_updates_and_advances_without_a_device() {
    let mut p = project();
    let mut engine = Engine::new(Arc::new(p.clone()), true);
    assert!(engine.status().device.is_none());
    assert!(engine.reconnect().is_err());
    assert!(engine.status().device.is_none());
    engine.note_on(1, 69, 1.);
    let wait = |engine: &Engine, f: fn(crate::Status) -> bool| {
        let start = Instant::now();
        while !f(engine.status()) {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&engine, |s| !s.playing && s.master[0] > 0.05);
    engine.note_off(1, 69);
    engine.play();
    wait(&engine, |s| s.beat > 0.02 && s.playing);
    p.tracks.clear();
    engine.update(Arc::new(p));
    wait(&engine, |s| s.tracks.is_empty());
    engine.pause();
    engine.seek(1.5);
    assert_eq!(engine.status().beat, 1.5);
    assert!(!engine.status().playing);
}
