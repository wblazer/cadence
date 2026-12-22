use anyhow::{Context, Result};
use cadence_audio::export_wav;
use cadence_core::{
    Automation, Clip, Effect, EffectKind, Instrument, Modulation, Note, Param, Patch, Point,
    Project, Source, Target, Track, Wave,
};
use std::{fs::File, path::PathBuf, sync::Arc, time::Instant};

fn route(source: Source, target: Target, amount: f32) -> Modulation {
    Modulation {
        source,
        target,
        amount,
    }
}

fn sound(instrument: Instrument, tone: f32, morph: f32, env: [f32; 4]) -> Patch {
    let [attack, decay, sustain, release] = env;
    Patch {
        instrument,
        tone,
        morph,
        attack,
        decay,
        sustain,
        release,
        ..Default::default()
    }
}

fn lane(name: &str, color: u8, patch: Patch, mix: [f32; 4]) -> Track {
    let [gain, pan, reverb, delay] = mix;
    Track {
        name: name.into(),
        color,
        patch,
        gain,
        pan,
        reverb,
        delay,
        ..Default::default()
    }
}

fn fx(kind: EffectKind, mix: f32, amount: f32, tone: f32, time: f32) -> Effect {
    Effect {
        kind,
        mix,
        amount,
        tone,
        time,
        bypass: false,
    }
}

fn curve(param: Param, points: &[(f64, f32)]) -> Automation {
    Automation {
        param,
        points: points
            .iter()
            .map(|&(bar, value)| Point {
                beat: bar * 4.,
                value,
            })
            .collect(),
    }
}

fn note(track: &mut Track, bar: usize, step: f64, duration: f64, pitch: u8, velocity: u8) {
    let section = bar / 4;
    let start = (section * 16) as f64;
    if track.clips.last().is_none_or(|c| c.start != start) {
        track.clips.push(Clip {
            start,
            length: 16.,
            name: ["Sparks", "Streetlight", "Reflection", "Embers"][section].into(),
            ..Default::default()
        });
    }
    let start = (bar % 4) as f64 * 4. + step * 0.25;
    track.clips.last_mut().unwrap().notes.push(Note {
        id: 0,
        start,
        length: (duration * 0.25).min(16. - start),
        pitch,
        velocity: f32::from(velocity) / 100.,
    });
}

fn roll(track: &mut Track, bar: usize, pitch: u8, pattern: &str) {
    for (i, ch) in pattern.chars().filter(|ch| *ch != ' ').enumerate() {
        if let Some(level) = ch.to_digit(10) {
            note(track, bar, i as f64, 0.7, pitch, level as u8 * 10 + 5);
        }
    }
}

fn song() -> Project {
    use EffectKind::*;
    use Instrument::*;
    let kit = sound(Kit, 0.67, 0.27, [0., 0.2, 0., 0.1]);
    let mut skin = lane("Carbon kick", 2, kit.clone(), [0.76, 0., 0.012, 0.]);
    let mut snap = lane("Paper & wire", 3, kit.clone(), [0.79, 0.03, 0.17, 0.025]);
    let mut metal = lane("Tinfoil", 1, kit, [0.86, 0.18, 0.2, 0.065]);
    let mut bass = lane(
        "Night train",
        6,
        Patch {
            layer: Some(Sub),
            layer_mix: 0.29,
            fm: 0.036,
            motion: 0.,
            width: 0.,
            mods: vec![route(Source::Envelope, Target::Tone, 0.24)],
            ..sound(Bass, 0.37, 0.23, [0.002, 0.14, 0.69, 0.086])
        },
        [0.67, 0., 0., 0.],
    );
    bass.inserts.push(fx(Drive, 0.16, 0.25, 0.33, 0.5));
    let mut keys = lane(
        "Felt & copper",
        0,
        Patch {
            motion: 0.07,
            fm: 0.1,
            width: 0.77,
            mods: vec![
                route(Source::Velocity, Target::Morph, 0.28),
                route(Source::Random, Target::Pan, 0.32),
            ],
            ..sound(Keys, 0.63, 0.16, [0.005, 0.64, 0.35, 0.39])
        },
        [0.7, -0.13, 0.24, 0.05],
    );
    keys.inserts.push(fx(Chorus, 0.24, 0.37, 0.62, 0.23));
    let mut glass = lane(
        "Glass lattice",
        9,
        Patch {
            graph: Some(Arc::new(cadence_grid::Graph::default())),
            width: 0.93,
            lfo_rate: 0.23,
            motion: 0.36,
            mods: vec![
                route(Source::Lfo, Target::Pan, 0.59),
                route(Source::Velocity, Target::Morph, 0.22),
            ],
            ..sound(Synth, 0.69, 0.36, [0.003, 0.3, 0.16, 0.47])
        },
        [0.72, 0.16, 0.31, 0.39],
    );
    glass.automation.push(curve(
        Param::Morph,
        &[(0., 0.19), (4., 0.58), (9., 0.13), (12., 0.77), (16., 0.24)],
    ));
    let mut lead = lane(
        "Skywriter",
        4,
        Patch {
            layer: Some(Synth),
            layer_mix: 0.29,
            wave_a: Wave::Triangle,
            wave_b: Wave::Sine,
            interval: 12,
            detune: 2.7,
            motion: 0.22,
            lfo_rate: 5.6,
            fm: 0.088,
            width: 0.7,
            mods: vec![
                route(Source::Envelope, Target::Tone, 0.21),
                route(Source::Velocity, Target::Morph, 0.19),
            ],
            ..sound(Lead, 0.52, 0.19, [0.014, 0.18, 0.62, 0.11])
        },
        [0.93, 0.035, 0.17, 0.19],
    );
    lead.inserts.push(fx(Chorus, 0.2, 0.46, 0.35, 0.36));
    lead.automation.push(curve(
        Param::Delay,
        &[
            (0., 0.14),
            (7.3, 0.19),
            (7.8, 0.52),
            (9., 0.17),
            (14., 0.19),
            (15., 0.55),
        ],
    ));
    let mut pluck = lane(
        "Gut strings",
        5,
        Patch {
            layer: Some(Bell),
            layer_mix: 0.13,
            layer_semitones: 12,
            width: 0.73,
            resonance: 0.19,
            mods: vec![route(Source::Random, Target::Pan, 0.34)],
            ..sound(Pluck, 0.54, 0.66, [0.001, 0.34, 0.19, 0.16])
        },
        [0.82, -0.28, 0.21, 0.24],
    );
    let mut haze = lane(
        "Vapor trail",
        8,
        Patch {
            lfo_rate: 0.18,
            motion: 0.57,
            width: 1.,
            mods: vec![
                route(Source::Lfo, Target::Tone, 0.12),
                route(Source::Random, Target::Pan, 0.57),
            ],
            ..sound(Pad, 0.41, 0.48, [0.33, 1.2, 0.68, 1.34])
        },
        [0.48, 0.11, 0.46, 0.08],
    );
    haze.automation.push(curve(
        Param::Tone,
        &[
            (0., 0.21),
            (3.9, 0.67),
            (7.4, 0.45),
            (8., 0.22),
            (11.9, 0.69),
            (16., 0.31),
        ],
    ));
    let chords = [
        [38, 53, 57, 60, 64],
        [34, 53, 57, 60, 62],
        [36, 53, 57, 60, 64],
        [33, 52, 55, 58, 61],
        [31, 53, 57, 58, 62],
        [36, 52, 55, 58, 62],
        [29, 52, 57, 60, 65],
        [38, 53, 57, 60, 62],
    ];
    let progression = [0, 1, 2, 3, 0, 1, 2, 3, 4, 5, 6, 3, 0, 1, 3, 7];
    for (bar, chord) in progression.into_iter().enumerate() {
        let pitches = chords[chord];
        let root = pitches[0];
        let full = matches!(bar, 2..=7 | 10..=14);
        if full {
            roll(
                &mut skin,
                bar,
                36,
                if bar % 2 == 0 {
                    "9... ..7. ..9. .6.."
                } else {
                    "9..6 .... .8.. ..7."
                },
            );
            roll(&mut snap, bar, 38, ".... 8... ...3 8...");
            roll(&mut snap, bar, 39, ".... 5... .... 7...");
            roll(
                &mut metal,
                bar,
                42,
                if bar % 2 == 0 {
                    "4.72 .46. 5..4 ..73"
                } else {
                    "..73 5.6. ..74 .3.4"
                },
            );
            roll(&mut metal, bar, 70, ".3.. ..45 .3.4 ..5.");
            roll(
                &mut metal,
                bar,
                46,
                if bar % 2 == 0 {
                    ".... .... ..6. ...."
                } else {
                    ".... .... .... ..5."
                },
            );
        } else if bar < 15 {
            roll(&mut snap, bar, 37, ".... 5... .... 7..3");
            roll(&mut metal, bar, 70, "...4 ..55 ...4 ..53");
        }
        if matches!(bar, 3 | 7 | 11 | 14) {
            for (step, pitch, v) in [
                (12.54, 47, 53),
                (13., 43, 65),
                (14.5, 41, 76),
                (15.08, 38, 57),
            ] {
                note(&mut snap, bar, step, 0.5, pitch, v);
            }
        }
        if matches!(bar, 4 | 12 | 15) {
            note(&mut metal, bar, 0., 2., 49, 61);
        }
        if bar == 15 {
            note(&mut skin, bar, 0., 2., 36, 93);
        }
        if full {
            for (step, len, interval, v) in [
                (0., 3.2, 0, 94),
                (5., 0.91, 12, 67),
                (6., 2.5, 0, 86),
                (9.5, 1.3, 7, 71),
                (11., 2.2, 0, 83),
                (14., 1.65, 12, 64),
            ] {
                note(&mut bass, bar, step, len, root + interval, v);
            }
        } else if bar != 0 {
            note(&mut bass, bar, 0., 9., root, 83);
        }
        let positions: &[(f64, f64, u8)] = if full {
            &[(0., 4.7, 73), (7., 2., 64), (10., 4.5, 69)]
        } else if bar == 15 {
            &[(0., 11., 82)]
        } else {
            &[(0., 7., 80), (9., 4.8, 73)]
        };
        for &(pos, len, vel) in positions {
            for (j, &pitch) in pitches[1..].iter().enumerate() {
                note(
                    &mut keys,
                    bar,
                    pos + 0.032 * j as f64,
                    len,
                    pitch,
                    vel - j as u8 * 3,
                );
            }
        }
        if !matches!(bar, 0 | 1 | 6 | 7) {
            for &pitch in &pitches[1..4] {
                note(
                    &mut haze,
                    bar,
                    0.,
                    if bar == 15 { 9. } else { 15.1 },
                    pitch + 12,
                    61,
                );
            }
        }
        if matches!(bar, 0..=3 | 8..=11 | 13 | 15) {
            for (step, degree, vel) in [
                (0., 2, 74),
                (3., 4, 68),
                (5., 3, 53),
                (8., 1, 72),
                (11., 3, 66),
                (14., 2, 54),
            ] {
                if bar < 15 || step < 6. {
                    note(&mut glass, bar, step, 2., pitches[degree] + 12, vel);
                }
            }
        }
        if matches!(bar, 5 | 7 | 12 | 14) {
            for (step, degree, velocity) in [(5.5, 2, 49), (7., 1, 64), (12., 3, 51)] {
                note(&mut glass, bar, step, 1.75, pitches[degree] + 12, velocity);
            }
        }
        if matches!(bar, 1..=7 | 10..=14) {
            for (step, degree, vel) in [(2., 1, 67), (6., 3, 75), (9., 2, 68), (13., 4, 74)] {
                note(&mut pluck, bar, step, 1.8, pitches[degree], vel);
            }
        }
    }
    for start in [4, 12] {
        for (i, len, key, v) in [
            (0, 2, 69, 89),
            (3, 1, 72, 77),
            (5, 4, 76, 94),
            (10, 2, 74, 83),
            (13, 2, 72, 77),
            (16, 5, 69, 89),
            (23, 2, 65, 72),
            (26, 1, 67, 74),
            (27, 4, 69, 88),
        ] {
            note(
                &mut lead,
                start + i / 16,
                (i % 16) as f64,
                len as f64 - 0.19,
                key,
                v,
            );
        }
    }
    for (bar, step, len, key, v) in [
        (6, 0., 4., 72, 92),
        (6, 6., 1.8, 69, 79),
        (6, 9., 2., 67, 82),
        (6, 12., 3.4, 65, 89),
        (7, 0., 2.8, 64, 87),
        (7, 5., 2., 67, 78),
        (7, 8., 4., 61, 86),
        (7, 14., 1.4, 64, 62),
        (14, 0., 2.7, 73, 91),
        (14, 4., 1.8, 76, 78),
        (14, 7., 2., 79, 89),
        (14, 10., 1.7, 76, 77),
        (14, 13., 2.3, 73, 82),
        (15, 0., 7.5, 74, 88),
    ] {
        note(&mut lead, bar, step, len, key, v);
    }
    let mut project = Project {
        name: "Paper Lanterns".into(),
        bpm: 106.,
        length: 64.,
        looping: false,
        loop_end: 64.,
        swing: 0.21,
        master: 0.88,
        inserts: vec![fx(Compressor, 0.51, 0.39, 0.58, 0.43)],
        tracks: vec![keys, glass, lead, pluck, haze, bass, skin, snap, metal],
        ..Default::default()
    };
    project.number_objects();
    project
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(
        args.next()
            .context("Pass an output WAV path and optionally a project path")?,
    );
    let project = song();
    project.validate()?;
    if let Some(save) = args.next() {
        serde_json::to_writer(File::create(save)?, &project)?;
    }
    let start = Instant::now();
    export_wav(&project, &path, 48000)?;
    let seconds = start.elapsed().as_secs_f64();
    let frames = hound::WavReader::open(&path)?.duration();
    println!(
        "{} notes · {:.3}s stereo · {:.3}s render · {:.1}x realtime",
        project.note_count(),
        frames as f64 / 48000.,
        seconds,
        frames as f64 / 48000. / seconds
    );
    Ok(())
}
