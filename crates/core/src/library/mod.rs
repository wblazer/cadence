use crate::{Automation, Clip, Effect, EffectKind, Note, Param, Patch, Point, Project, Track};

mod circuits;
mod collection;
mod moth;
mod patches;
mod porch;
mod radio;
mod vox;
mod yard;

pub use patches::presets;

pub fn opening_song() -> Project {
    radio::song()
}

pub fn kite_string() -> Project {
    serde_json::from_slice(include_bytes!("kite-string.cadence"))
        .expect("Embedded Kite String project")
}

pub fn songs() -> Vec<Project> {
    let six = serde_json::from_slice(include_bytes!("six-forty-six.cadence"))
        .expect("Embedded Six Forty-Six project");
    vec![
        opening_song(),
        porch::song(),
        yard::song(),
        moth::song(),
        six,
    ]
}

fn songbook_entry(name: &str, bpm: f64, bars: u8, swing: f32, tracks: Vec<Track>) -> Project {
    let mut project = Project {
        name: name.into(),
        bpm,
        length: f64::from(bars) * 4.,
        looping: false,
        loop_end: 32.,
        swing,
        tracks,
        ..Project::default()
    };
    for track in &mut project.tracks {
        track.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        for clip in &mut track.clips {
            clip.notes
                .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
        }
    }
    project.number_objects();
    project
}

fn track(name: &str, color: u8, patch: Patch, gain: f32, pan: f32, sends: [f32; 2]) -> Track {
    Track {
        name: name.into(),
        color,
        patch,
        gain,
        pan,
        reverb: sends[0],
        delay: sends[1],
        ..Track::default()
    }
}

fn effect(kind: EffectKind, mix: f32, amount: f32, tone: f32, time: f32) -> Effect {
    Effect {
        kind,
        mix,
        amount,
        tone,
        time,
        bypass: false,
    }
}

fn curve(param: Param, bars: &[(f64, f32)]) -> Automation {
    Automation {
        param,
        points: bars
            .iter()
            .map(|&(bar, value)| Point {
                beat: bar * 4.,
                value,
            })
            .collect(),
    }
}

fn part<'a>(track: &'a mut Track, name: &str, bar: u8, bars: u8) -> &'a mut Clip {
    track.clips.push(Clip {
        name: name.into(),
        start: f64::from(bar) * 4.,
        length: f64::from(bars) * 4.,
        ..Clip::default()
    });
    track.clips.last_mut().unwrap()
}

type Step = (u8, u8, u8, u8);

fn note(clip: &mut Clip, step: u8, steps: u8, pitch: u8, velocity: u8) {
    clip.notes.push(Note {
        id: 0,
        start: f64::from(step) * 0.25,
        length: f64::from(steps) * 0.235,
        pitch,
        velocity: f32::from(velocity) / 100.,
    });
}

fn line(clip: &mut Clip, offset: u8, notes: &[Step]) {
    for &(step, length, pitch, velocity) in notes {
        note(clip, offset + step, length, pitch, velocity);
    }
}

fn chord(clip: &mut Clip, step: u8, steps: u8, pitches: &[u8], velocity: u8) {
    for (i, &pitch) in pitches.iter().enumerate() {
        let accent = if i + 1 == pitches.len() { 0 } else { 8 };
        note(clip, step, steps, pitch, velocity - accent);
        let n = clip.notes.last_mut().unwrap();
        let stagger = i as f64 * 0.006;
        n.start += stagger;
        n.length -= stagger;
    }
}

fn hits(clip: &mut Clip, bar: u8, pitch: u8, pattern: &str) {
    let mut step = 0;
    for b in pattern.bytes().filter(|&b| b != b' ') {
        match b {
            b'1'..=b'9' => note(clip, bar * 16 + step, 1, pitch, (b - b'0') * 10 + 6),
            b'.' => (),
            _ => panic!("Invalid rhythm: {pattern}"),
        }
        step += 1;
    }
    assert_eq!(step, 16, "{pattern}");
}

fn lay_back(track: &mut Track, pitch: u8, beats: f64) {
    for clip in &mut track.clips {
        for hit in clip.notes.iter_mut().filter(|hit| hit.pitch == pitch) {
            hit.start += beats;
            hit.length = hit.length.min(clip.length - hit.start);
        }
    }
}
