use super::{Basis, Chord};
use crate::{Instrument, Param, Project};
use anyhow::{Context, Result, bail, ensure};

const LETTERS: &[u8] = b"CDEFGAB";
const MAJOR: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [u8; 7] = [0, 2, 3, 5, 7, 8, 10];

#[derive(Clone, Copy)]
pub(super) struct Key {
    pub root: u8,
    pub minor: bool,
    letter: usize,
}

impl Key {
    pub fn new(root: u8, minor: bool) -> Self {
        let letter = if minor {
            [0, 0, 1, 2, 2, 3, 3, 4, 4, 5, 6, 6]
        } else {
            [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6]
        }[root as usize];
        Self {
            root,
            minor,
            letter,
        }
    }

    pub fn parse(name: &str) -> Result<Self> {
        let invalid = "Use a key such as C, Bb, F#m or D minor";
        ensure!(name.len() <= 32, "{invalid}");
        let mut chars = name.trim().chars();
        let first = chars.next().context(invalid)?.to_ascii_uppercase();
        let letter = LETTERS
            .iter()
            .position(|&l| char::from(l) == first)
            .context(invalid)?;
        let delta = match chars.clone().next() {
            Some('#' | '♯') => 1,
            Some('b' | '♭') => 11,
            _ => 0,
        };
        if delta != 0 {
            chars.next();
        }
        let minor = match chars.as_str().trim() {
            "" | "M" => false,
            v if v.eq_ignore_ascii_case("major") || v.eq_ignore_ascii_case("maj") => false,
            v if v.eq_ignore_ascii_case("minor") || v.eq_ignore_ascii_case("min") || v == "m" => {
                true
            }
            _ => bail!(invalid),
        };
        let root = (MAJOR[letter] + delta) % 12;
        let key = Self {
            root,
            minor,
            letter,
        };
        if (0..7).any(|i| key.accidental(i).is_none()) {
            return Ok(Self::new(root, minor));
        }
        Ok(key)
    }

    fn pitch(self, degree: usize) -> u8 {
        let scale = if self.minor { MINOR } else { MAJOR };
        self.root + scale[degree % 7] + (degree / 7) as u8 * 12
    }

    fn accidental(self, degree: usize) -> Option<&'static str> {
        match (self.pitch(degree) + 12 - MAJOR[(self.letter + degree) % 7]) % 12 {
            0 => Some(""),
            1 => Some("#"),
            11 => Some("b"),
            _ => None,
        }
    }

    fn note(self, degree: usize) -> String {
        let letter = char::from(LETTERS[(self.letter + degree) % 7]);
        format!("{letter}{}", self.accidental(degree).unwrap())
    }

    pub fn name(self) -> String {
        format!("{}{}", self.note(0), if self.minor { "m" } else { "" })
    }

    pub fn chords(self) -> [Chord; 7] {
        let moods = if self.minor {
            ["Home", "Tense", "Glow", "Tender", "Longing", "Warm", "Lift"]
        } else {
            [
                "Home", "Tender", "Dreamy", "Open", "Lift", "Wistful", "Tense",
            ]
        };
        std::array::from_fn(|i| {
            let root = self.pitch(i);
            let third = self.pitch(i + 2) - root;
            let fifth = self.pitch(i + 4) - root;
            let suffix = match (third, fifth) {
                (_, 6) => "dim",
                (3, _) => "m",
                _ => "",
            };
            Chord {
                degree: i as u8 + 1,
                name: format!("{}{suffix}", self.note(i)),
                mood: moods[i],
                notes: [i, i + 2, i + 4].map(|d| self.note(d)),
                pitches: [0, third, fifth].map(|d| 48 + root % 12 + d),
            }
        })
    }
}

type Profile = [f64; 12];

pub(super) struct Phrase {
    pub start: f64,
    pub beats: f64,
    pub basis: Basis,
    slots: Vec<Profile>,
}

impl Phrase {
    pub fn read(project: &Project, clip: Option<u64>) -> Result<Self> {
        let (start, beats) = if let Some(id) = clip {
            let (_, c) = project.clip(id).with_context(|| format!("No clip {id}"))?;
            let beats = c.length.min(32.);
            let first = c
                .notes
                .iter()
                .filter(|n| n.velocity > 0.)
                .map(|n| n.start)
                .reduce(f64::min)
                .unwrap_or(0.);
            let offset = ((first / 4.).floor() * 4.).min(c.length - beats);
            (c.start + offset, beats)
        } else {
            (
                project.loop_start,
                (project.loop_end - project.loop_start).min(16.),
            )
        };
        ensure!(
            beats >= 0.25,
            "Choose a phrase at least a sixteenth note long"
        );
        let count = beats.floor().clamp(1., 4.) as usize;
        let step = beats / count as f64;
        let mut melody = vec![[0.; 12]; count];
        let mut band = vec![[0.; 12]; count];
        let solo = project.tracks.iter().any(|t| t.solo);
        for t in &project.tracks {
            if t.patch.graph.is_none()
                && matches!(t.patch.instrument, Instrument::Kit | Instrument::Sampler)
            {
                continue;
            }
            let bass = matches!(t.patch.instrument, Instrument::Sub | Instrument::Bass);
            for c in &t.clips {
                let selected = clip == Some(c.id);
                if c.start >= start + beats
                    || c.start + c.length <= start
                    || (!selected && (c.muted || t.muted || solo && !t.solo))
                {
                    continue;
                }
                let profile = if selected { &mut melody } else { &mut band };
                for n in &c.notes {
                    let at = c.start + n.start;
                    if n.velocity == 0.
                        || at + n.length <= start
                        || at >= start + beats
                        || (!selected && t.value_at(Param::Gain, at) == 0.)
                    {
                        continue;
                    }
                    let strength = f64::from(n.velocity) * if bass { 2. } else { 1. };
                    for (i, slot) in profile.iter_mut().enumerate() {
                        let from = start + i as f64 * step;
                        let overlap = (at + n.length).min(from + step) - at.max(from);
                        if overlap > 0. {
                            let accent = if (at - from).abs() < 0.08 { 1.45 } else { 1. };
                            slot[n.pitch as usize % 12] += strength * accent * overlap;
                        }
                    }
                }
            }
        }
        let mut basis = Basis::Blank;
        for (slot, backing) in melody.iter_mut().zip(band) {
            let m: f64 = slot.iter().sum();
            let b: f64 = backing.iter().sum();
            if m > 0. {
                basis = Basis::Clip;
            } else if b > 0. && basis == Basis::Blank {
                basis = Basis::Song;
            }
            if m + b > 0. {
                let focus = if m == 0. {
                    0.
                } else if b == 0. {
                    1.
                } else {
                    (m / (m + 0.35 * b)).clamp(0.42, 0.8)
                };
                for (v, other) in slot.iter_mut().zip(backing) {
                    *v = *v * focus / m.max(1e-8) + other * (1. - focus) / b.max(1e-8);
                }
            }
        }
        Ok(Self {
            start,
            beats,
            basis,
            slots: melody,
        })
    }

    pub fn guess(&self) -> Option<Key> {
        if self.basis == Basis::Blank {
            return None;
        }
        let score = |key: Key| {
            let weights = if key.minor {
                [1.5, -1., 0.65, 1.1, -1., 0.8, -1., 1.2, 0.8, -1., 0.8, -1.]
            } else {
                [1.5, -1., 0.8, -1., 1.1, 0.8, -1., 1.2, -1., 0.8, -1., 0.65]
            };
            self.slots
                .iter()
                .map(|slot| {
                    weights
                        .iter()
                        .enumerate()
                        .map(|(i, w)| slot[(i + key.root as usize) % 12] * w)
                        .sum::<f64>()
                })
                .sum::<f64>()
        };
        [true, false]
            .into_iter()
            .flat_map(|minor| (0..12).map(move |root| Key::new(root, minor)))
            .map(|key| (key, score(key)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(key, _)| key)
    }

    pub fn suggest(&self, chords: &[Chord; 7], minor: bool) -> Vec<u8> {
        let path = if minor { [1, 6, 3, 7] } else { [1, 6, 4, 5] };
        let mut result = Vec::new();
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.iter().all(|&v| v == 0.) {
                result.push(path[i]);
                continue;
            }
            let score = |c: &Chord| {
                let [r, t, f] = c.pitches.map(|p| slot[p as usize % 12]);
                let mut fit = r * 1.12 + t + f * 0.96;
                if c.degree == path[i] {
                    fit += 0.05;
                }
                if result.last() == Some(&c.degree) {
                    fit -= 0.12;
                }
                if c.pitches[2] - c.pitches[0] == 6 {
                    fit -= 0.24;
                }
                fit
            };
            let best = chords
                .iter()
                .max_by(|a, b| score(a).total_cmp(&score(b)))
                .unwrap();
            result.push(best.degree);
        }
        result
    }
}
