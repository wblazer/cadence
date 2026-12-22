use super::pitch::{Frame, STEP, Signal};
use anyhow::{Result, ensure};
use cadence_core::NoteInput;

const LOW: u8 = 36;
const KEYS: usize = 61;
const CHANGE: f32 = 5.2;
const MIN_FRAMES: usize = 7;
const SLIDE_LIMIT: usize = 24;

#[derive(Default)]
pub(super) struct Phrase {
    pub notes: Vec<NoteInput>,
    pub uncertain: Vec<usize>,
    pub confidence: f32,
    pub voiced_seconds: f64,
    pub coverage: f32,
}

pub(super) fn trace(signal: Signal) -> Result<Phrase> {
    let Signal { frames, reference } = signal;
    let mut phrase = Phrase::default();
    let mut start = 0;
    let mut end = 0;
    for (i, frame) in frames.iter().enumerate() {
        if frame.clarity == 0. {
            continue;
        }
        if end == 0 || i >= end + 3 || reattack(&frames, end, i) {
            phrase.segment(&frames[start..end], start, reference);
            start = i;
        }
        end = i + 1;
    }
    phrase.segment(&frames[start..end], start, reference);
    let active = frames
        .iter()
        .filter(|f| f.level >= reference * 0.10)
        .count();
    phrase.coverage = (phrase.voiced_seconds / (active.max(1) as f64 * STEP)).min(1.) as f32;
    phrase.confidence /= phrase.voiced_seconds.max(STEP) as f32;
    phrase.confidence = (phrase.confidence * (0.5 + 0.5 * phrase.coverage)).min(1.);
    ensure!(
        phrase.voiced_seconds >= 0.08 && phrase.coverage >= 0.35 && phrase.confidence >= 0.52,
        "No clear melody. Try a single voice or whistle, one note at a time, without backing or drums"
    );
    Ok(phrase)
}

fn reattack(frames: &[Frame], end: usize, i: usize) -> bool {
    let dip = frames[end - 1..i]
        .iter()
        .map(|f| f.level)
        .fold(f32::INFINITY, f32::min);
    if frames[i].level <= dip {
        return false;
    }
    (end < i || (i >= 2 && frames[i - 2].level >= dip))
        && frames[i.saturating_sub(6)..i]
            .iter()
            .any(|f| f.level > 2.8 * dip)
        && frames[i..(i + 6).min(frames.len())]
            .iter()
            .any(|f| f.level > 2.8 * dip)
}

impl Phrase {
    fn segment(&mut self, frames: &[Frame], offset: usize, reference: f32) {
        if frames.len() < MIN_FRAMES {
            return;
        }
        let mut keys = best_path(frames);
        if !absorb_slides(frames, &mut keys) {
            return;
        }
        let mut first = 0;
        for end in 1..=frames.len() {
            if end < frames.len() && keys[end] == keys[first] {
                continue;
            }
            let span = &frames[first..end];
            let key = keys[first];
            let start = (offset + first) as f64 * STEP;
            first = end;
            let mut support = 0;
            let mut energy = 0.;
            let mut clarity = 0.;
            let mut detune = 0.;
            for f in span {
                let error = f.pitch - f32::from(key);
                if error.abs() < 0.8 && f.clarity > 0. {
                    support += 1;
                    energy += f.level * f.level;
                    clarity += f.clarity;
                    detune += error;
                }
            }
            if support < 6 || span.len() < MIN_FRAMES || support * 2 < span.len() {
                continue;
            }
            let level = (energy / support as f32).sqrt() / reference;
            let seconds = support as f64 * STEP;
            let offset = (detune / support as f32).abs().min(0.5);
            let score = clarity / span.len() as f32 * (1. - offset * 0.55);
            if score < 0.8 || support < 11 {
                self.uncertain.push(self.notes.len());
            }
            self.confidence += seconds as f32 * score;
            self.voiced_seconds += seconds;
            self.notes.push(NoteInput {
                id: 0,
                start,
                length: span.len() as f64 * STEP,
                pitch: key,
                velocity: 0.3 + 0.58 * level.min(1.).sqrt(),
            });
        }
    }
}

fn absorb_slides(frames: &[Frame], keys: &mut [u8]) -> bool {
    let mut first = 0;
    let mut held = 0;
    for end in 1..=keys.len() {
        if end < keys.len() && keys[end] == keys[first] {
            continue;
        }
        let mut pitches = frames[first..end]
            .iter()
            .filter(|f| f.clarity > 0.)
            .map(|f| f.pitch);
        let initial = pitches.next().unwrap_or_default();
        let mut last = initial;
        let mut travel = 0.;
        for p in pitches {
            travel += (p - last).abs();
            last = p;
        }
        let delta = (last - initial).abs();
        let sliding = end - first < SLIDE_LIMIT && delta > 0.65 && delta > 0.8 * travel;
        if end - first >= MIN_FRAMES && !sliding {
            let middle = if held == 0 { 0 } else { (held + first) / 2 };
            if middle > held {
                let previous = keys[held - 1];
                keys[held..middle].fill(previous);
            }
            let key = keys[first];
            keys[middle..first].fill(key);
            held = end;
        }
        first = end;
    }
    if held == 0 {
        return keys.len() < SLIDE_LIMIT;
    }
    let last = keys[held - 1];
    keys[held..].fill(last);
    true
}

fn best_path(frames: &[Frame]) -> Vec<u8> {
    let mut scores = [0.; KEYS];
    let mut best = 0;
    let mut path = Vec::with_capacity(frames.len());
    for f in frames {
        let mut from = [0u8; KEYS];
        let change = scores[best] + CHANGE;
        let mut next = 0;
        for k in 0..KEYS {
            let mut cost = scores[k];
            from[k] = k as u8;
            if cost > change {
                cost = change;
                from[k] = best as u8;
            }
            if f.clarity > 0. {
                let distance = f.pitch - f32::from(LOW + k as u8);
                cost += (distance * distance).min(1.5);
            }
            scores[k] = cost;
            if cost < scores[next] {
                next = k;
            }
        }
        path.push(from);
        best = next;
    }
    let mut keys = vec![0; frames.len()];
    for i in (0..frames.len()).rev() {
        keys[i] = best as u8 + LOW;
        best = path[i][best] as usize;
    }
    keys
}
