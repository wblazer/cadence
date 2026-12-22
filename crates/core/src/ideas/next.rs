use super::{IdeaStyle::*, *};

fn landing(project: &Project, from: Span) -> Result<Span> {
    let mut occupied: Vec<_> = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(Span::clip))
        .filter(|c| c.end > from.end)
        .collect();
    occupied.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut clear = from.end;
    let aligned = |at: f64| from.end + ((at - from.end) / 4.).ceil() * 4.;
    for clip in occupied {
        if clear + from.beats() <= clip.start {
            if aligned(clear) + from.beats() <= clip.start {
                clear = aligned(clear);
            }
            return Ok(Span {
                start: clear,
                end: clear + from.beats(),
            });
        }
        clear = clear.max(clip.end);
        if clear >= MAX_BEATS {
            break;
        }
    }
    let start = if aligned(clear) + from.beats() <= MAX_BEATS {
        aligned(clear)
    } else {
        clear
    };
    let end = start + from.beats();
    ensure!(
        end <= MAX_BEATS,
        "No clear {:.2}-beat section before the song limit. Try an earlier or shorter loop.",
        from.beats()
    );
    Ok(Span { start, end })
}

fn rotate(notes: &mut Vec<NoteInput>, beats: f64, seed: u64) {
    if beats < 8. || beats % 4. != 0. {
        return;
    }
    let bars = beats as u64 / 4;
    let cut = 4. * (1 + (seed % (bars - 1) + bars / 2 - 1) % (bars - 1)) as f64;
    for i in 0..notes.len() {
        let n = notes[i];
        if n.start < cut {
            notes[i].start += beats - cut;
            if n.start + n.length > cut {
                notes[i].length = cut - n.start;
                notes.push(NoteInput {
                    start: 0.,
                    length: n.start + n.length - cut,
                    ..n
                });
            }
        } else {
            notes[i].start -= cut;
        }
    }
    notes.retain(|n| n.length >= MIN_BEAT);
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.pitch.cmp(&a.pitch)));
}

fn play(out: &mut Vec<NoteInput>, end: f64, n: NoteInput, factor: f32) {
    let length = n.length.min(end - n.start);
    if length >= MIN_BEAT {
        out.push(NoteInput {
            velocity: (n.velocity * factor).min(0.98),
            length,
            ..n
        });
    }
}

impl Take<'_> {
    pub(super) fn next(&mut self, clip: Option<u64>) -> Result<(Span, String)> {
        let from = self.source(clip, false)?;
        let to = landing(self.project, from)?;
        let title = match self.style {
            Pocket => "Skip break",
            Drive => "Lift",
            Drift => "Half-time",
        };
        let mut parts = 0;
        for track in &self.project.tracks {
            if !from.audible(self.project, track) || !to.audible(self.project, track) {
                continue;
            }
            let mut notes = from.events(track, None);
            if notes.is_empty() {
                continue;
            }
            let beats = from.beats();
            rotate(&mut notes, beats, self.seed);
            if notes.is_empty() {
                continue;
            }
            let mut section = if track.patch.instrument == Instrument::Kit {
                self.drums(&notes, beats)
            } else {
                self.phrase(track, &notes, beats)
            };
            if section.is_empty() {
                let n = notes[0];
                play(&mut section, beats, n, self.accent() * 0.85);
            }
            if !section.is_empty() {
                self.add_clip(track.id, to, title, section);
                parts += 1;
            }
        }
        ensure!(
            parts > 0,
            "No audible parts to develop. Check the selection, mute, solo and gain."
        );
        if self.project.looping {
            let start = if to.start == from.end {
                from.start
            } else {
                to.start
            };
            self.set_loop(Span { start, end: to.end });
        }
        Ok((
            to,
            format!(
                "{} → {} · {title} · {parts} part{}",
                from.label(self.project),
                to.label(self.project),
                if parts == 1 { "" } else { "s" }
            ),
        ))
    }

    fn drums(&self, source: &[NoteInput], beats: f64) -> Vec<NoteInput> {
        let mut out = Vec::new();
        for bar in 0..(beats / 4.).ceil() as usize {
            let start = bar as f64 * 4.;
            let first = source.partition_point(|n| n.start < start);
            let hits = &source[first..source.partition_point(|n| n.start < start + 4.)];
            let flip = (bar + (self.seed % 2) as usize) % 2 == 1;
            let turnaround =
                start + 4. == beats && hits.iter().any(|n| (37..=40).contains(&n.pitch));
            let end = if beats >= 4. && start + 4. >= beats {
                beats - 0.25
            } else {
                beats
            };
            for backbeat in [false, true] {
                let main = hits
                    .iter()
                    .filter(|n| match n.pitch {
                        35 | 36 => !backbeat,
                        37..=40 => backbeat,
                        _ => false,
                    })
                    .max_by(|a, b| a.velocity.total_cmp(&b.velocity));
                let Some(&n) = main else { continue };
                let pattern: &[f64] = match (backbeat, self.style) {
                    (false, Drive) if flip && start + 4. >= beats => &[0., 1., 2., 2.75],
                    (false, Drive) => &[0., 1., 2., 3.],
                    (false, Pocket) if flip => &[0., 0.75, 2.5],
                    (false, Pocket) => &[0., 1.5, 2.75],
                    (false, Drift) if flip => &[0., 3.],
                    (false, Drift) => &[0.],
                    (true, Pocket) => &[1.03, 3.03],
                    (true, Drive) => &[1.01, 3.01],
                    (true, Drift) => &[2.03],
                };
                for (i, &offset) in pattern.iter().enumerate() {
                    let strength = if i == 0 || self.style == Drive {
                        1.
                    } else {
                        0.87
                    };
                    let pitch = if backbeat && self.style == Drift {
                        37
                    } else {
                        n.pitch
                    };
                    play(
                        &mut out,
                        end,
                        NoteInput {
                            start: start + offset,
                            pitch,
                            ..n
                        },
                        strength * self.accent(),
                    );
                }
                if backbeat && turnaround {
                    let fill: &[(f64, u8, f32)] = match (self.style, (self.seed / 3) % 4) {
                        (Drift, 0 | 2) | (_, 3) => &[],
                        (Drift, _) => &[(3., 70, 0.43)],
                        (Pocket, 0) => &[(3.26, 37, 0.44), (3.50, 41, 0.80)],
                        (Drive, 0) => &[(2.76, 38, 0.44), (3.26, 45, 0.65), (3.50, 41, 0.81)],
                        (_, 1) => &[(2.77, 37, 0.46), (3.52, 38, 0.72)],
                        _ => &[(3.25, 38, 0.53), (3.5, 38, 0.76)],
                    };
                    for &(offset, pitch, accent) in fill {
                        play(
                            &mut out,
                            end,
                            NoteInput {
                                start: start + offset,
                                pitch,
                                ..n
                            },
                            accent,
                        );
                    }
                }
            }
            let mut last = -1.;
            for (i, &n) in hits
                .iter()
                .filter(|n| !(35..=40).contains(&n.pitch))
                .enumerate()
            {
                let spacing = match self.style {
                    Pocket => 0.34,
                    Drive => 0.18,
                    Drift => 0.69,
                };
                if n.start - last < spacing || (turnaround && n.start >= start + 3.25) {
                    continue;
                }
                last = n.start;
                let pitch = match (self.style, n.pitch) {
                    (Drift, 42 | 44 | 46) => 70,
                    (Drive, 42 | 44) if (n.start.fract() - 0.5).abs() < 0.09 => 46,
                    _ => n.pitch,
                };
                let late = if self.style == Pocket { 0.025 } else { 0. };
                let accent = if (i + bar).is_multiple_of(3) {
                    1.07
                } else {
                    0.81
                };
                play(
                    &mut out,
                    end,
                    NoteInput {
                        pitch,
                        start: n.start + late,
                        ..n
                    },
                    self.accent() * accent,
                );
            }
        }
        out
    }

    fn phrase(&self, track: &Track, notes: &[NoteInput], beats: f64) -> Vec<NoteInput> {
        let patch = &track.patch;
        let sampler = patch.instrument == Instrument::Sampler;
        let sustained = patch.instrument == Instrument::Pad || patch.attack >= 0.12;
        let bass = matches!(patch.instrument, Instrument::Bass | Instrument::Sub)
            || notes.iter().filter(|n| n.pitch < 50).count() > notes.len() / 2;
        let high = notes.iter().filter(|n| n.pitch >= 67).count() > notes.len() / 2;
        let mut out = Vec::new();
        let mut last = -2.;
        let mut i = 0;
        let shift: f64 = [0.25, 0.5, 0.75, 0., 0.25][(self.seed % 5) as usize];
        let echo = [0.5, 0.75, 0.25][((self.seed / 5) % 3) as usize];
        let end = if beats >= 4. {
            beats - if self.style == Drift { 0.75 } else { 0.25 }
        } else {
            beats
        };
        while i < notes.len() {
            let start = notes[i].start;
            let first = i;
            let roll = if sustained { 0.16 } else { 0.068 };
            while i < notes.len() && notes[i].start - start < roll {
                i += 1;
            }
            let chord = &notes[first..i];
            let lead = !bass && !sustained && chord.len() == 1;
            let opening = (start < beats * 0.5) ^ ((self.seed / 15) % 2 == 1);
            let spacing = match self.style {
                Drift if bass => 1.75,
                Drift => 0.88,
                Pocket if lead && opening => 0.94,
                Pocket => 0.37,
                Drive => 0.18,
            };
            if start - last < spacing {
                continue;
            }
            last = start;
            let next = notes[i..].iter().find(|n| n.start - start >= spacing);
            let gap = next.map_or(end, |n| n.start.min(end)) - start;
            let delay = match self.style {
                Pocket if lead => shift + 0.025,
                Drive if bass => {
                    if shift >= 0.5 {
                        0.5
                    } else {
                        0.25
                    }
                }
                Drive if !lead => 0.25,
                Drift if !bass => shift,
                _ => 0.,
            }
            .min(((gap - 0.14).max(0.) * 4.).floor() * 0.25);
            let room = (gap - delay).max(0.);
            let repeat = match self.style {
                Pocket if bass => Some(0.25 + echo),
                Pocket if lead && (!opening || notes.len() <= 2) => Some(echo + shift),
                Drive if bass || start.rem_euclid(2.) < 1. => Some(echo),
                _ => None,
            }
            .filter(|&at| !sustained && room >= at + 0.22);
            let top = chord.iter().map(|n| n.pitch).max().unwrap();
            for &n in chord.iter().take(8) {
                let held = match self.style {
                    Drift => (n.length * 1.55).max(room.min(2.75) * 0.83),
                    Pocket if !sustained => n.length.min(if bass { 0.77 } else { 0.51 }),
                    Drive if !sustained => n.length.min(0.39),
                    _ => n.length,
                };
                let pitch = match self.style {
                    Drift if !sampler && lead && high && n.pitch >= 60 => n.pitch - 12,
                    Drive if !sampler && !bass && chord.len() > 1 && n.pitch == top && top < 71 => {
                        top + 12
                    }
                    _ => n.pitch,
                };
                let length = held.min(repeat.unwrap_or(room) * 0.93);
                let accent = if opening && lead && self.style != Drive {
                    0.79
                } else {
                    1.
                };
                let at = n.start + delay;
                play(
                    &mut out,
                    end,
                    NoteInput {
                        pitch,
                        start: at,
                        length,
                        ..n
                    },
                    self.accent() * accent,
                );
                if let Some(offset) = repeat {
                    let pitch = match pitch {
                        _ if sampler || !bass => pitch,
                        0..=44 => pitch + 12,
                        _ => pitch - 12,
                    };
                    let length = (room - offset).min(0.42) * 0.81;
                    play(
                        &mut out,
                        end,
                        NoteInput {
                            pitch,
                            start: at + offset,
                            length,
                            ..n
                        },
                        0.69 * self.accent(),
                    );
                }
            }
        }
        out
    }
}
