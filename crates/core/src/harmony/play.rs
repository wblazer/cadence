use super::{Chord, Feel, Palette};
use crate::NoteInput;
use anyhow::{Result, ensure};

type Hand = [u8; 3];

fn inversions(chord: &Chord) -> Vec<Hand> {
    let notes = chord.pitches;
    let mut shapes = Vec::new();
    for i in 0..3 {
        let shape = [i, i + 1, i + 2].map(|n| notes[n % 3] + (n / 3) as u8 * 12);
        for shift in [-12, 0, 12] {
            let hand = shape.map(|p| (i16::from(p) + shift) as u8);
            if hand[0] >= 48 && hand[2] <= 70 {
                shapes.push(hand);
            }
        }
    }
    shapes
}

fn travel(a: Hand, b: Hand) -> i32 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| i32::from(a.abs_diff(b)).pow(2))
        .sum()
}

fn register(hand: Hand) -> i32 {
    (i32::from(hand[0] + hand[2]) - 120).pow(2) / 16
}

impl Palette {
    pub fn voicings(&self, degrees: &[u8]) -> Result<Vec<Hand>> {
        ensure!(
            (1..=8).contains(&degrees.len()) && degrees.iter().all(|d| (1..=7).contains(d)),
            "Choose 1–8 chords by degree (1–7)"
        );
        ensure!(
            self.beats >= degrees.len() as f64 * 0.25,
            "Choose a longer clip or fewer chords (at least ¼ beat each)"
        );
        let choices: Vec<_> = degrees
            .iter()
            .map(|&d| inversions(&self.chords[d as usize - 1]))
            .collect();
        let mut best = (i32::MAX, Vec::new());
        for &first in &choices[0] {
            let mut paths = vec![(register(first), vec![first])];
            for options in &choices[1..] {
                paths = options
                    .iter()
                    .map(|&hand| {
                        let (cost, path) = paths
                            .iter()
                            .map(|(cost, path)| (cost + travel(*path.last().unwrap(), hand), path))
                            .min_by_key(|(cost, _)| *cost)
                            .unwrap();
                        let mut path = path.clone();
                        path.push(hand);
                        (cost + register(hand), path)
                    })
                    .collect();
            }
            for (cost, path) in paths {
                let loop_cost = cost + travel(*path.last().unwrap(), first);
                if loop_cost < best.0 {
                    best = (loop_cost, path);
                }
            }
        }
        Ok(best.1)
    }

    pub fn notes(&self, degrees: &[u8], feel: Feel) -> Result<Vec<NoteInput>> {
        let hands = self.voicings(degrees)?;
        let step = self.beats / hands.len() as f64;
        let mut notes = Vec::new();
        for (i, hand) in hands.into_iter().enumerate() {
            let start = i as f64 * step;
            let accent = [1., 0.92, 0.97, 0.89][i % 4];
            let mut strike = |finger: usize, at: f64, length: f64, strength: f32| {
                notes.push(NoteInput {
                    id: 0,
                    start: start + at,
                    length: length.min(step - at - 0.15),
                    pitch: hand[finger],
                    velocity: strength * accent,
                });
            };
            match feel {
                Feel::Ripple if step >= 0.75 => {
                    let count = (step * 2.).round().max(3.) as usize;
                    let tick = step / count as f64;
                    for n in 0..count {
                        let finger = [0, 1, 2, 1, 0, 2, 1, 2][n % 8];
                        let strength = [0.76, 0.48, 0.67, 0.53, 0.61, 0.73, 0.49, 0.59][n % 8];
                        strike(finger, n as f64 * tick, tick * 1.47, strength);
                    }
                }
                Feel::Ripple => {
                    let spread = (step - 0.15) * 0.34;
                    for (i, strength) in [0.73, 0.5, 0.64].into_iter().enumerate() {
                        strike(i, spread * i as f64, step, strength);
                    }
                }
                Feel::Pulse => {
                    let groups = (step / 4.).round().max(1.) as usize;
                    let length = step / groups as f64;
                    let hits: &[(f64, f32)] = if length < 1. {
                        &[(0., 0.74)]
                    } else if length < 2. {
                        &[(0., 0.7), (0.5, 0.49)]
                    } else {
                        &[(0., 0.72), (0.375, 0.54), (0.75, 0.62)]
                    };
                    for group in 0..groups {
                        for &(offset, strength) in hits {
                            let at = (group as f64 + offset) * length;
                            for finger in 0..3 {
                                strike(
                                    finger,
                                    at,
                                    length * 0.17,
                                    strength * [0.94, 0.84, 1.][finger],
                                );
                            }
                        }
                    }
                }
                Feel::Hold => {
                    for finger in 0..3 {
                        let offset = (step * 0.05).min(0.018) * finger as f64;
                        strike(
                            finger,
                            offset,
                            step * 0.94 - offset,
                            [0.65, 0.52, 0.71][finger],
                        );
                    }
                }
            }
        }
        Ok(notes)
    }
}
