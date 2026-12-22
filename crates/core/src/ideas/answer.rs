use super::{IdeaStyle::*, *};

struct Harmony {
    notes: Vec<NoteInput>,
    tonic: usize,
    center: i16,
}

const SCALE: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];

impl Harmony {
    fn hear(project: &Project, span: Span, call: &[NoteInput]) -> Self {
        let mut notes = Vec::new();
        for track in &project.tracks {
            if track.patch.instrument != Instrument::Kit && span.audible(project, track) {
                notes.extend(span.events(track, None));
            }
        }
        let mut weight = [0.; 12];
        for n in notes.iter().chain(call) {
            weight[n.pitch as usize % 12] += n.length.clamp(0.125, 2.) * f64::from(n.velocity);
        }
        let fit = |root: usize| {
            SCALE.iter().map(|d| weight[(root + d) % 12]).sum::<f64>()
                + 0.1 * weight[root]
                + 0.05 * weight[(root + 7) % 12]
        };
        let tonic = (0..12).max_by(|&a, &b| fit(a).total_cmp(&fit(b))).unwrap();
        let mut pitches: Vec<_> = call.iter().map(|n| n.pitch).collect();
        let mid = *pitches.select_nth_unstable(call.len() / 2).1;
        let center = if mid >= 67 { 61 } else { 73 };
        Self {
            notes,
            tonic,
            center,
        }
    }

    fn pitch(&self, beat: f64, target: i16, previous: Option<u8>) -> u8 {
        let mut chord = [0f32; 12];
        let mut held = [false; 12];
        for n in &self.notes {
            let pc = n.pitch as usize % 12;
            let sounds = n.start <= beat + 0.08 && n.start + n.length > beat;
            if sounds {
                held[pc] = true;
            }
            if sounds || (n.start / 4.).floor() == (beat / 4.).floor() {
                let strength = if sounds { 1. } else { 0.62 };
                chord[pc] = chord[pc].max(n.velocity * strength);
            }
        }
        let cost = |&pitch: &i16| {
            let pc = pitch as usize % 12;
            let clashes = held[(pc + 1) % 12] || held[(pc + 11) % 12];
            let jump = previous.map_or(0, |p| (i16::from(p) - pitch).abs());
            let movement = if previous.is_some() && jump == 0 {
                3
            } else {
                (jump - 5).max(0)
            };
            let distance = (pitch - target).abs() + movement + if clashes { 8 } else { 0 };
            f32::from(distance) - 5.5 * chord[pc]
        };
        (self.center - 8..=self.center + 8)
            .filter(|&p| SCALE.contains(&((p as usize + 12 - self.tonic) % 12)))
            .min_by(|a, b| cost(a).total_cmp(&cost(b)))
            .unwrap() as u8
    }
}

fn accents(notes: &[NoteInput], kit: bool) -> Vec<NoteInput> {
    let mut pulses: Vec<NoteInput> = Vec::new();
    for &note in notes {
        if let Some(last) = pulses.last_mut()
            && note.start - last.start < 0.06
        {
            let stronger = if kit {
                note.velocity > last.velocity
            } else {
                note.pitch > last.pitch
            };
            if stronger {
                *last = NoteInput {
                    start: last.start,
                    ..note
                };
            }
        } else {
            pulses.push(note);
        }
    }
    pulses
}

fn spaces(notes: &[NoteInput], beats: f64, kit: bool, attacks_only: bool) -> Vec<Span> {
    let mut gaps: Vec<Span> = Vec::new();
    let interval = if kit { 2. } else { 4. };
    let mut rest: f64 = 0.;
    for (i, n) in notes.iter().enumerate() {
        let length = if attacks_only {
            0.08
        } else if kit {
            n.length.min(0.14)
        } else {
            n.length
        };
        rest = rest.max(n.start + length);
        let until = notes.get(i + 1).map_or(beats, |next| next.start);
        let gap = Span {
            start: rest,
            end: until.min(rest + interval),
        };
        if gap.beats()
            < if attacks_only {
                0.13
            } else if kit {
                0.32
            } else {
                0.66
            }
        {
            continue;
        }
        if let Some(last) = gaps.last_mut()
            && (gap.start / interval).floor() == (last.start / interval).floor()
        {
            if gap.beats() >= last.beats() {
                *last = gap;
            }
        } else {
            gaps.push(gap);
        }
    }
    gaps
}

fn voice(style: IdeaStyle, kit: bool, seed: u64) -> Sound {
    let (colors, reverb, delay) = match (style, kit) {
        (_, true) => ([("Tack Box", 0.64), ("Velvet Kit", 0.68)], 0.16, 0.),
        (Pocket, _) => ([("Nylon Study", 1.01), ("Cork Marimba", 1.51)], 0.23, 0.09),
        (Drive, _) => ([("Silk Wire", 1.02), ("Glass Mallets", 1.0)], 0.21, 0.19),
        (Drift, _) => ([("Music Box", 1.18), ("Bamboo Flute", 0.96)], 0.39, 0.18),
    };
    let (preset, gain) = colors[(seed % 2) as usize];
    Sound {
        preset,
        color: 8,
        gain,
        pan: 0.27,
        reverb,
        delay,
    }
}

impl Take<'_> {
    pub(super) fn answer(&mut self, clip: u64) -> Result<(Span, String)> {
        let span = self.source(Some(clip), true)?;
        let (track, selected) = self.project.clip(clip).unwrap();
        let call = span.events(track, Some(clip));
        ensure!(
            !call.is_empty(),
            "No notes to answer. Choose a sounding clip or try Start."
        );
        let kit = track.patch.instrument == Instrument::Kit
            || (track.patch.instrument == Instrument::Sampler
                && call.iter().all(|n| n.pitch == call[0].pitch));
        let pulses = accents(&call, kit);
        let harmony = (!kit).then(|| Harmony::hear(self.project, span, &call));
        let mut spaces_to_fill = spaces(&call, span.beats(), kit, false);
        let interlock = spaces_to_fill.is_empty()
            || (!kit
                && span.beats() >= 8.
                && spaces_to_fill.len() == 1
                && spaces_to_fill[0].beats() < 1.35);
        if interlock {
            spaces_to_fill = spaces(&pulses, span.beats(), kit, true);
            if spaces_to_fill.is_empty() {
                spaces_to_fill.push(Span {
                    start: span.beats() * 0.5,
                    end: span.beats(),
                });
            }
        }
        let mut reply = Vec::new();
        for (i, gap) in spaces_to_fill.iter().enumerate() {
            let end = pulses.partition_point(|n| n.start <= gap.start).max(1);
            let motif = &pulses[end.saturating_sub(4)..end];
            self.reply(&mut reply, *gap, motif, harmony.as_ref(), i, interlock);
        }
        let sound = voice(self.style, kit, self.seed);
        let preset = sound.preset;
        let id = self.add_voice(None, &format!("Answer · {preset}"), sound)?;
        self.add_clip(id, span, if kit { "Cross-rhythm" } else { "Reply" }, reply);
        if self.project.looping
            && (span.start < self.project.loop_start || span.end > self.project.loop_end)
        {
            self.set_loop(span);
        }
        let placement = if interlock {
            "between attacks"
        } else {
            "in the rests"
        };
        Ok((
            span,
            format!(
                "{} · {preset} answers “{}” {placement}",
                span.label(self.project),
                selected.name
            ),
        ))
    }

    fn reply(
        &self,
        out: &mut Vec<NoteInput>,
        gap: Span,
        motif: &[NoteInput],
        harmony: Option<&Harmony>,
        phrase: usize,
        interlock: bool,
    ) {
        let (pace, gate, max_notes) = match self.style {
            Pocket => (1., 0.76, 4),
            Drive => (0.75, 0.59, 5),
            Drift => (1.5, 0.90, 3),
        };
        let offset = [0., 0.25, 0.5][(self.seed % 3) as usize];
        let grid = (gap.start * 4.).ceil() * 0.25;
        let mut at = (grid + offset).min(gap.start + gap.beats() * 0.36);
        let mut previous = None;
        let shape = (self.seed % 5) as usize;
        let mut target = harmony.map_or(0, |h| h.center + [3, -4, 0, 5, -2][shape]);
        let count = if interlock { 2 } else { max_notes };
        let reverse = (self.seed / 5) % 2 == 1;
        let rotation = ((self.seed / 10) % motif.len() as u64) as usize;
        let index = |k: usize| {
            let pos = (rotation + k) % motif.len();
            if reverse { motif.len() - 1 - pos } else { pos }
        };
        for j in 0..count {
            let left = gap.end - at;
            if left < 0.06 {
                break;
            }
            let (ix, next) = (index(j), index(j + 1));
            let delta = (motif[next].start - motif[ix].start) * if reverse { -1. } else { 1. };
            let beat = if delta > 0. {
                delta.clamp(0.25, 1.)
            } else {
                0.5
            };
            let step = match self.style {
                Pocket => beat,
                Drive | Drift => (beat * pace * 4.).round().max(1.) * 0.25,
            };
            let last = j + 1 == count || left < step + 0.19;
            let pitch = if let Some(scale) = harmony {
                let pitch = scale.pitch(at, target, previous);
                let contour = i16::from(motif[next].pitch) - i16::from(motif[ix].pitch);
                let motion = if contour == 0 {
                    [3, -2, -3, 2][(j + phrase) % 4]
                } else {
                    contour.clamp(-5, 5)
                };
                target = i16::from(pitch)
                    + if shape.is_multiple_of(2) {
                        -motion
                    } else {
                        motion
                    };
                previous = Some(pitch);
                pitch
            } else {
                let palette = [37, 70, 75, 45, 39];
                palette[(shape + phrase * 2 + j) % palette.len()]
            };
            let sustain = if harmony.is_none() {
                0.17
            } else if last {
                1.25 * pace
            } else {
                step
            };
            let accent = [0.79, 0.61, 0.74, 0.68, 0.55][j];
            let strength = 0.35 + 0.61 * motif[ix].velocity;
            out.push(NoteInput {
                id: 0,
                pitch,
                velocity: strength * accent * (self.accent() + 0.15),
                start: at,
                length: sustain.min(left) * gate,
            });
            if last {
                break;
            }
            at += step;
        }
    }
}
