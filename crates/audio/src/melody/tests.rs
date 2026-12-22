use super::*;
use crate::dsp::{Noise, note_hz};
use cadence_core::{AudioRegion, Author, Media, Sample, Session, Side, library};
use std::{f32::consts::TAU, sync::Arc};

fn project(sr: u32, length: f64, mut sound: impl FnMut(f32) -> [f32; 2]) -> Project {
    let frames = (0..(length * sr as f64).round() as usize)
        .map(|i| sound(i as f32 / sr as f32))
        .collect();
    let mut p = Project::blank("Field notes");
    p.bpm = 120.;
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            disk: None,
            name: "Test".into(),
            sample_rate: sr,
            frames,
        }),
    });
    let clip = &mut p.tracks[0].clips[0];
    clip.name = "Sparrow".into();
    clip.start = 2.5;
    clip.length = length * 2.;
    clip.audio = Some(AudioRegion {
        source: 3,
        ..Default::default()
    });
    p
}

fn notes(m: &Melody) -> &[NoteInput] {
    let Edit::AddClip { notes, .. } = m.idea.edits.last().unwrap() else {
        panic!()
    };
    notes
}

fn hum() -> Project {
    let mut noise = Noise(444);
    let mut phase = 0f32;
    let mut prev = 0f32;
    project(44_100, 2.6, |t| {
        let mut y = 0.001 * noise.sample();
        for (at, key, length, level) in [
            (0.14, 48., 0.4, 0.22),
            (0.62, 51., 0.35, 0.1),
            (1.08, 51., 0.29, 0.3),
            (1.40, 55., 0.5, 0.23),
            (1.90, 56., 0.52, 0.18),
        ] {
            let time = t - at;
            if time >= 0. && time < length {
                let env = (time * 55.).min(1.) * ((length - time) * 32.).min(1.);
                let vibrato = 0.58 * (TAU * 5. * t).sin() * (time * 4.).min(1.);
                phase = (phase + note_hz(key + vibrato) * (t - prev)).fract();
                let x = TAU * phase;
                y += env * level * (0.4 * x.sin() + (2. * x).sin() + 0.31 * (3. * x).sin());
            }
        }
        prev = t;
        [y, -y]
    })
}

#[test]
fn breath_vibrato_harmonics_repeats_and_dynamics() {
    let p = hum();
    let m = plan(&p, 4, 2, false).unwrap();
    assert_eq!(m.analysis["pitches"], json!([48, 51, 51, 55, 56]), "{m:#?}");
    assert_eq!(m.analysis["sample_rate"], 44_100);
    let n = notes(&m);
    for ((at, dur), note) in [
        (0.14, 0.40),
        (0.62, 0.35),
        (1.08, 0.29),
        (1.40, 0.5),
        (1.90, 0.52),
    ]
    .iter()
    .zip(n)
    {
        assert!((note.start * 0.5 - at).abs() < 0.025, "{n:?}");
        assert!((note.length * 0.5 - dur).abs() < 0.045, "{n:?}");
    }
    assert!(n[2].velocity > n[1].velocity + 0.12);
    assert!(m.analysis["confidence"].as_f64().unwrap() > 0.75);
}

#[test]
fn plays_the_trimmed_reversed_sped_up_phrase_not_the_file() {
    for sr in [8000, 22050, 44100, 48000, 96000, 192000] {
        let mut p = project(sr, 2., |t| {
            let hz = match t {
                ..0.5 => 220.,
                ..1.0 => 440.,
                ..1.5 => note_hz(74.),
                _ => 330.,
            };
            [0., 0.2 * (TAU * hz * t).sin()]
        });
        let c = &mut p.tracks[0].clips[0];
        c.length = 1.;
        let a = c.audio.as_mut().unwrap();
        a.offset = 0.5;
        a.reverse = true;
        a.speed = 2.;
        a.fade_in = 0.05;
        a.fade_out = 0.08;
        p.validate().unwrap();
        let m = plan(&p, 4, 2, false).unwrap();
        assert_eq!(m.analysis["pitches"], json!([86, 81]), "{sr}: {m:#?}");
        assert_eq!((m.idea.start, m.idea.beats), (2.5, 1.));
        assert!((notes(&m)[1].start - 0.5).abs() < 0.05);
        assert!(notes(&m)[1].start + notes(&m)[1].length <= 1.);
    }
}

#[test]
fn whistle_glides_do_not_turn_into_a_scale_and_snap_is_light() {
    let mut phase = 0.;
    let p = project(48_000, 0.96, |t| {
        let x = ((t - 0.45) / 0.08).clamp(0., 1.);
        let freq = note_hz(86. + x * 7.);
        phase = (phase + freq / 48000.).fract();
        [if t < 0.16 {
            0.
        } else {
            0.25 * (TAU * phase).sin()
        }; 2]
    });
    let m = plan(&p, 4, 2, false).unwrap();
    assert_eq!(m.analysis["pitches"], json!([86, 93]), "{m:#?}");
    let snapped = plan(&p, 4, 2, true).unwrap();
    let start = notes(&m)[0].start;
    let moved = notes(&snapped)[0].start;
    assert!(0.25 < moved && moved < start && start - moved <= 0.05);
    assert_eq!(snapped.analysis["pitches"], m.analysis["pitches"]);
}

#[test]
fn short_scooped_syllables_remain_notes() {
    let mut phase = 0.;
    let p = project(24_000, 0.55, |t| {
        let u = t % 0.2;
        let pitch = 60. + 2. * (t / 0.2).floor() - 1.45 * (1. - u / 0.05).max(0.);
        phase = (phase + note_hz(pitch) / 24_000.).fract();
        let env = (u / 0.02).min(1.) * ((0.14 - u) / 0.025).clamp(0., 1.);
        [0.18 * env * (TAU * phase).sin(); 2]
    });
    let m = plan(&p, 4, 2, false).unwrap();
    assert_eq!(m.analysis["pitches"], json!([60, 62, 64]));
}

#[test]
fn missing_fundamental_is_a_tentative_note_not_an_octave_jump() {
    let p = project(32000, 0.4, |t| {
        let x = TAU * 220. * t;
        [0.2 * ((2. * x).sin() + 0.45 * (3. * x).sin() + 0.3 * (4. * x).sin()); 2]
    });
    let m = plan(&p, 4, 2, false).unwrap();
    assert_eq!(m.analysis["pitches"], json!([57]));
    assert_eq!(m.analysis["uncertain"], json!([0]));
}

#[test]
fn very_high_sounds_do_not_alias_into_whistles_at_extreme_varispeed() {
    let mut p = project(192000, 1.2, |t| [0.3 * (TAU * 3027.5 * t).sin(); 2]);
    let c = &mut p.tracks[0].clips[0];
    c.audio.as_mut().unwrap().speed = 4.;
    c.length = 0.6;
    p.validate().unwrap();
    assert!(plan(&p, 4, 2, false).is_err());
}

#[test]
fn short_swing_delayed_notes_must_still_be_playable() {
    let mut p = project(8000, 0.13, |t| [0.1 * (TAU * 220. * t).sin(); 2]);
    p.bpm = 60.;
    let c = &mut p.tracks[0].clips[0];
    c.length = 0.13;
    c.start = 0.25;
    p.swing = 1.;
    assert!(
        plan(&p, 4, 2, false)
            .unwrap_err()
            .to_string()
            .contains("Swing")
    );
    p.swing = 0.5;
    let m = plan(&p, 4, 2, false).unwrap();
    let n = notes(&m)[0];
    assert!(n.length >= 0.05 && n.start + 0.075 + n.length <= 0.13);
}

#[test]
fn proposal_compares_keeps_and_undoes_without_touching_media_or_siblings() {
    let mut p = hum();
    let mut sibling = p.tracks[0].clips[0].clone();
    sibling.id = 4;
    sibling.start = 9.;
    p.tracks[0].clips.push(sibling.clone());
    p.tracks[0].solo = true;
    let mut session = Session::new(p).unwrap();
    let original = session.original().clone();
    let plan = plan(&original, 40, 2, false).unwrap();
    let idea = plan.idea;
    let presets = library::presets();
    let propose = |session: &mut Session| {
        session
            .propose(&idea.label, Author::Agent, idea.edits.clone(), &presets)
            .unwrap()
    };
    propose(&mut session);
    assert!(session.project().clip(2).unwrap().1.muted);
    assert_eq!(*session.project().clip(4).unwrap().1, sibling);
    let track = session.project().track(40).unwrap();
    assert!(track.solo && !track.muted && track.gain > 0.);
    assert_eq!(track.clips[0].notes.len(), 5);
    assert_eq!(track.clips[0].start, 2.5);
    assert!(Arc::ptr_eq(
        session.project().sample(3).unwrap(),
        original.sample(3).unwrap()
    ));
    session.compare(Side::A).unwrap();
    assert!(Arc::ptr_eq(session.project(), &original));
    session.discard().unwrap();
    assert!(Arc::ptr_eq(session.project(), &original));
    propose(&mut session);
    session.keep().unwrap();
    session.undo().unwrap();
    assert!(Arc::ptr_eq(session.project(), &original));
    session.redo().unwrap();
    assert!(session.project().clip(2).unwrap().1.muted);
}

#[test]
fn no_take_for_silence_noise_clicks_or_a_chord() {
    let mut noise = Noise(1023);
    let mut phase = 0.;
    for p in [
        project(8000, 1., |_| [0.; 2]),
        project(8000, 1., |_| [0.2; 2]),
        project(8000, 1., |_| [f32::NAN, f32::INFINITY]),
        project(48000, 1., |_| [0.4 * noise.sample(); 2]),
        project(24000, 1., |t| [if t % 0.2 < 0.002 { 0.5 } else { 0. }; 2]),
        project(48000, 1., |t| {
            let time = t % 0.25;
            phase += (55. + 165. * (-time * 33.).exp()) / 48000.;
            [0.5 * (TAU * phase).sin() * (-time * 21.).exp(); 2]
        }),
        project(32000, 1., |t| {
            [0.2 * (TAU * 220. * t).sin(), 0.2 * (TAU * 330. * t).sin()]
        }),
        project(44100, 1., |t| {
            [[60., 64., 67.]
                .iter()
                .map(|n| 0.15 * (TAU * t * note_hz(*n)).sin())
                .sum(); 2]
        }),
    ] {
        assert!(plan(&p, 4, 2, false).is_err());
    }
}

#[test]
fn actionable_limits_gain_and_marginal_pitch() {
    let mut p = project(8_000, 0.4, |t| [0.2 * (TAU * note_hz(55.45) * t).sin(); 2]);
    let m = plan(&p, 4, 2, false).unwrap();
    assert_eq!(m.analysis["uncertain"], json!([0]));
    assert!(m.analysis["warning"].is_string());
    assert!(plan(&p, u64::MAX, 2, false).is_err());
    p.tracks[0].clips[0].audio.as_mut().unwrap().gain = 0.;
    assert!(
        plan(&p, 4, 2, false)
            .unwrap_err()
            .to_string()
            .contains("gain")
    );
    p.tracks[0].clips[0].length = 61.;
    assert!(
        plan(&p, 4, 2, false)
            .unwrap_err()
            .to_string()
            .contains("trim")
    );
    assert!(plan(&Project::blank("Blank"), 4, 2, false).is_err());
}
