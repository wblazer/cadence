use super::{IdeaStyle::*, *};

#[derive(Clone, Copy)]
struct Chord {
    root: i8,
    quality: &'static str,
    keys: [i8; 4],
}

const DM: Chord = Chord {
    root: 2,
    quality: "m9",
    keys: [-7, -3, 0, 4],
};
const G: Chord = Chord {
    root: 7,
    quality: "13",
    keys: [-7, -3, -1, 4],
};
const F: Chord = Chord {
    root: 5,
    quality: "maj9",
    keys: [-3, 0, 4, 7],
};
const C: Chord = Chord {
    root: 0,
    quality: "6/9",
    keys: [-5, -3, 2, 4],
};
const AM: Chord = Chord {
    root: 9,
    quality: "m7",
    keys: [-5, 0, 4, 9],
};
const EM: Chord = Chord {
    root: 4,
    quality: "m7",
    keys: [-5, -1, 2, 4],
};
const CM: Chord = Chord {
    root: 0,
    quality: "maj9",
    keys: [-5, -1, 2, 4],
};

type Step = (u8, u8, i8, u8);

#[rustfmt::skip]
fn hook(style: IdeaStyle, alternate: bool) -> &'static [Step] {
    match (style, alternate) {
        (Pocket, false) => &[
            (0,3,9,91), (3,1,12,73), (5,1,16,64), (6,4,14,89), (12,2,9,68),
            (15,2,7,74), (18,1,9,78), (19,4,11,88),
            (32,3,9,86), (35,1,12,74), (37,1,16,65), (38,4,19,91),
            (44,1,16,74), (45,2,12,79), (48,3,9,89), (51,1,7,69), (53,4,4,78),
        ],
        (Pocket, true) => &[
            (0,2,16,87), (2,1,14,65), (3,4,9,89), (9,1,7,65), (10,3,9,72),
            (16,1,14,86), (18,1,11,70), (19,5,7,80), (30,2,4,60),
            (32,2,7,87), (34,1,9,68), (35,5,12,84), (42,1,16,74), (43,3,19,85),
            (48,2,16,83), (50,1,14,72), (51,4,12,88),
        ],
        (Drive, false) => &[
            (0,5,12,87), (6,1,9,75), (7,2,12,79), (10,4,16,89),
            (16,3,12,88), (19,1,9,68), (22,2,7,79), (26,2,4,71), (30,1,7,66),
            (32,5,12,91), (38,1,9,68), (39,2,12,82), (42,4,19,89),
            (46,1,16,67), (48,2,14,88), (51,2,11,75), (54,4,7,80),
        ],
        (Drive, true) => &[
            (0,3,9,86), (3,1,9,63), (6,3,16,87), (10,2,14,83), (13,2,12,79),
            (16,5,9,90), (22,2,7,82), (24,3,9,77),
            (32,3,7,91), (35,1,7,65), (38,3,16,89), (42,2,14,77), (45,2,12,80),
            (48,4,11,83), (54,2,9,76), (56,2,7,80), (59,1,4,72),
        ],
        (Drift, false) => &[
            (0,5,16,83), (6,4,14,62), (12,4,7,74), (16,7,11,78), (24,4,7,61),
            (32,5,16,81), (38,4,12,66), (44,4,9,76), (48,6,4,79), (54,4,2,68),
        ],
        (Drift, true) => &[
            (0,6,7,84), (6,4,12,64), (12,3,16,76), (16,8,19,84), (26,2,14,58),
            (32,6,12,81), (38,4,9,68), (44,3,7,71), (48,6,9,79), (54,4,4,64),
        ],
    }
}

fn sound(preset: &'static str, color: u8, mix: [f32; 4]) -> Sound {
    let [gain, pan, reverb, delay] = mix;
    Sound {
        preset,
        color,
        gain,
        pan,
        reverb,
        delay,
    }
}

fn palette(style: IdeaStyle) -> [Sound; 4] {
    match style {
        Pocket => [
            sound("Bamboo Flute", 4, [0.87, 0.14, 0.30, 0.16]),
            sound("Linen Tines", 1, [0.85, -0.31, 0.23, 0.08]),
            sound("Flatwound", 3, [0.81, 0., 0.02, 0.]),
            sound("Pocket Kit", 2, [0.69, 0., 0.07, 0.]),
        ],
        Drive => [
            sound("Sugar Reed", 0, [1.06, -0.16, 0.18, 0.25]),
            sound("Glass Mallets", 4, [0.74, 0.30, 0.25, 0.20]),
            sound("Wax Bass", 3, [0.80, 0., 0., 0.]),
            sound("Alley Kit", 2, [0.69, 0., 0.08, 0.]),
        ],
        Drift => [
            sound("Music Box", 4, [1.39, -0.19, 0.48, 0.19]),
            sound("Half Light", 6, [0.83, 0.22, 0.35, 0.]),
            sound("Cellar Sub", 3, [0.48, 0., 0., 0.]),
            sound("Velvet Kit", 7, [0.61, 0., 0.24, 0.]),
        ],
    }
}

fn put(notes: &mut Vec<NoteInput>, step: u8, late: f64, length: f64, pitch: i8, accent: u8) {
    notes.push(NoteInput {
        id: 0,
        start: f64::from(step) * 0.25 + late,
        length,
        pitch: pitch as u8,
        velocity: f32::from(accent) * 0.01,
    });
}

fn comp(style: IdeaStyle, bar: u8, flip: bool) -> &'static [(u8, u8, u8)] {
    match (style, flip) {
        (Pocket, false) => &[(0, 5, 67), (7, 2, 54), (10, 4, 62)],
        (Pocket, true) => &[(0, 3, 64), (6, 6, 61)],
        (Drive, false) => &[(2, 2, 69), (6, 1, 52), (10, 3, 65)],
        (Drive, true) => &[(2, 3, 66), (9, 1, 56), (11, 2, 62)],
        (Drift, _) if bar == 3 => &[(0, 11, 60)],
        (Drift, _) => &[(0, 15, 65)],
    }
}

fn low(style: IdeaStyle, flip: bool) -> &'static [Step] {
    match (style, flip) {
        (Pocket, false) => &[(0, 5, 0, 87), (6, 1, 12, 62), (7, 3, 7, 78), (11, 3, 0, 84)],
        (Pocket, true) => &[(0, 2, 0, 88), (3, 2, 7, 66), (6, 4, 0, 78), (10, 2, 12, 69)],
        (Drive, false) => &[
            (1, 3, 0, 87),
            (6, 2, 0, 79),
            (9, 1, 12, 63),
            (10, 2, 0, 86),
            (14, 2, 7, 74),
        ],
        (Drive, true) => &[
            (2, 2, 0, 89),
            (5, 3, 0, 82),
            (10, 2, 7, 74),
            (13, 1, 12, 68),
            (14, 2, 0, 81),
        ],
        (Drift, false) => &[(0, 9, 0, 81), (12, 3, 7, 59)],
        (Drift, true) => &[(0, 5, 0, 79), (6, 6, 0, 65)],
    }
}

fn groove(notes: &mut Vec<NoteInput>, style: IdeaStyle, bar: u8, flip: bool) {
    let kicks: &[u8] = match (style, flip) {
        (Pocket, false) => &[0, 7, 11],
        (Pocket, true) => &[0, 3, 10],
        (Drive, _) => &[0, 4, 8, 12],
        (Drift, false) => &[0, 6],
        (Drift, true) => &[0, 12],
    };
    let hats: &[(u8, u8)] = match style {
        Pocket => &[
            (0, 50),
            (2, 62),
            (4, 38),
            (6, 59),
            (7, 31),
            (9, 38),
            (10, 62),
            (12, 38),
            (14, 63),
        ],
        Drive => &[
            (1, 31),
            (2, 68),
            (5, 33),
            (6, 64),
            (9, 34),
            (10, 69),
            (14, 67),
        ],
        Drift => &[(0, 43), (3, 28), (6, 54), (10, 29), (12, 49), (14, 35)],
    };
    let turn = bar == 3;
    let base = bar * 16;
    for &step in kicks {
        if !turn || step < 12 {
            put(
                notes,
                base + step,
                0.,
                0.21,
                36,
                if step == 0 { 93 } else { 79 },
            );
        }
    }
    let (snare, late, backbeat): (_, _, &[u8]) = match style {
        Pocket => (38, 0.029, &[4, 12]),
        Drive => (39, 0.012, &[4, 12]),
        Drift => (37, 0.041, &[8]),
    };
    for &step in backbeat {
        put(
            notes,
            base + step,
            late,
            0.22,
            snare,
            if step == 4 { 77 } else { 82 },
        );
    }
    for &(step, accent) in hats {
        if turn && step >= 12 {
            continue;
        }
        let pitch = match style {
            Drift => 70,
            Drive if step % 4 == 2 => 46,
            Pocket if flip && step == 14 => 46,
            _ => 42,
        };
        put(
            notes,
            base + step,
            if step % 4 == 2 { 0.008 } else { 0.017 },
            0.13,
            pitch,
            accent,
        );
    }
    if style != Drift {
        let ghost = if flip { 9 } else { 3 };
        put(notes, base + ghost, 0.016, 0.10, 38, 24);
        if turn {
            put(notes, base + 13, 0.021, 0.12, 45, 54);
            put(notes, base + 14, 0.009, 0.18, 41, 73);
        }
    }
}

impl Take<'_> {
    pub(super) fn start(&mut self) -> Result<(Span, String)> {
        ensure!(
            self.project.note_count() == 0 && self.project.media.is_empty(),
            "Start needs an empty song. Try Answer or Next instead."
        );
        let span = Span {
            start: 0.,
            end: 16.,
        };
        let blank = self.project.tracks == Project::blank("Untitled").tracks;
        let fresh = (blank || self.project.tracks.is_empty()) && self.project.conductor.is_empty();
        let (tempo, swing, changes) = match self.style {
            Pocket => (98., 0.32, [[DM, G, F, C], [DM, EM, AM, F], [AM, G, F, DM]]),
            Drive => (126., 0., [[AM, F, C, G], [C, F, AM, G], [AM, DM, EM, G]]),
            Drift => (84., 0.14, [[CM, EM, F, DM], [AM, EM, C, F], [F, G, CM, AM]]),
        };
        let cycle = self.seed / 12;
        let chords = changes[((self.seed % 3 + cycle) % 3) as usize];
        let bpm = if fresh && self.project.bpm == Project::default().bpm {
            self.edits.push(Edit::Tempo { bpm: tempo });
            tempo
        } else {
            self.project.bpm
        };
        if fresh && self.project.swing == 0. && swing != 0. {
            self.edits.push(Edit::Swing { amount: swing });
        }
        if fresh && self.project.length == Project::default().length {
            self.edits.push(Edit::Length {
                beats: span.beats(),
            });
        }
        let transpose = [0, 3, -2, 5, -4, 1, -5, 2, -3, 4, -1, 6][(self.seed % 12) as usize];
        let tonic = 60 + transpose;
        let mut lead = Vec::new();
        let alternate = (self.seed % 2 == 1) ^ (cycle % 2 == 1);
        let first = hook(self.style, alternate).iter().take_while(|n| n.0 < 32);
        let second = hook(self.style, alternate ^ (self.seed & 32 != 0))
            .iter()
            .skip_while(|n| n.0 < 32);
        for &(step, held, pitch, accent) in first.chain(second) {
            let late = if step % 4 == 0 { 0. } else { 0.011 };
            put(
                &mut lead,
                step,
                late,
                f64::from(held) * 0.25 * f64::from(self.accent()),
                tonic + pitch,
                accent,
            );
        }
        let (mut keys, mut bass, mut drums) = (Vec::new(), Vec::new(), Vec::new());
        let mut symbols = Vec::new();
        for (bar, chord) in chords.iter().enumerate() {
            let root = tonic + chord.root;
            let name = [
                "C", "D♭", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
            ][(root % 12) as usize];
            symbols.push(format!("{name}{}", chord.quality));
            let bar = bar as u8;
            let flip = ((self.seed / 2) as u8 ^ 0b1010) & (1 << bar) != 0;
            for &(step, held, accent) in comp(self.style, bar, flip) {
                for (finger, interval) in chord.keys.iter().enumerate() {
                    let order = if self.seed & 64 == 0 {
                        finger
                    } else {
                        3 - finger
                    };
                    let late =
                        0.013 + order as f64 * if self.style == Drift { 0.036 } else { 0.009 };
                    put(
                        &mut keys,
                        bar * 16 + step,
                        late,
                        f64::from(held) * 0.22,
                        tonic + interval,
                        accent - finger as u8 * 3,
                    );
                }
            }
            let low_root = 31 + (root - 31) % 12;
            for &(step, held, interval, accent) in low(self.style, flip) {
                if bar != 3 || step < 12 {
                    put(
                        &mut bass,
                        bar * 16 + step,
                        0.006,
                        f64::from(held) * 0.226,
                        low_root + interval,
                        accent,
                    );
                }
            }
            groove(&mut drums, self.style, bar, flip);
        }

        let parts = [
            ("Hook", lead),
            ("Changes", keys),
            ("Bass", bass),
            ("Kit", drums),
        ];
        for (i, ((part, notes), voice)) in parts.into_iter().zip(palette(self.style)).enumerate() {
            let reuse = (blank && i == 1).then(|| &self.project.tracks[0]);
            let name = format!("{part} · {}", voice.preset);
            let track = self.add_voice(reuse.map(|t| t.id), &name, voice)?;
            if let Some(t) = reuse {
                self.edits.push(Edit::Clip {
                    clip: t.clips[0].id,
                    name: Some(part.into()),
                    track: None,
                    start: None,
                    length: None,
                    muted: None,
                    audio: None,
                });
                self.edits.push(Edit::AddNotes {
                    clip: t.clips[0].id,
                    notes,
                });
            } else {
                self.add_clip(track, span, part, notes);
            }
        }
        self.set_loop(span);
        Ok((
            span,
            format!(
                "{} · {bpm} BPM · {} · 4 parts",
                span.label(self.project),
                symbols.join(" → ")
            ),
        ))
    }
}
