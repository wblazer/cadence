use super::*;
use crate::{
    AudioUpdate, Edit, MAX_CLIPS, MAX_EDITS, MAX_ID, MAX_NOTES, MAX_POINTS, MIN_BEAT, NoteInput,
    Point, ideas::Idea,
};

pub fn plan(project: &Project, next_id: u64, order: &[Block]) -> Result<Idea> {
    ensure!(
        (1..=MAX_BLOCKS).contains(&order.len()),
        "Choose 1–{MAX_BLOCKS} sections."
    );
    let mut length = 0.;
    let mut first = None;
    let mut music = false;
    for (index, block) in order.iter().enumerate() {
        let n = index + 1;
        ensure!(
            block.start >= 0. && block.beats >= 0.0625 && block.end() <= project.length + EPS,
            "Section {n} must fit the original and span at least 1/16 beat."
        );
        ensure!(
            block.mute.len() <= project.tracks.len(),
            "Too many mutes in section {n}."
        );
        for (i, &id) in block.mute.iter().enumerate() {
            ensure!(
                project.track(id).is_some() && !block.mute[..i].contains(&id),
                "Unknown or duplicate track {id} in section {n}."
            );
        }
        let section = block.section(project);
        if !section.layers.is_empty() {
            ensure!(
                section.layers.iter().any(|id| !block.mute.contains(id)),
                "Leave a layer playing in section {n}."
            );
            music = true;
        }
        if (block.start - length).abs() > EPS || !block.mute.is_empty() {
            first.get_or_insert(length);
        }
        length += block.beats;
    }
    ensure!(
        (0.25..=MAX_BEATS).contains(&length),
        "Keep the song within 0.25–{MAX_BEATS} beats."
    );
    ensure!(
        music,
        "Nothing would play. Check the sections, mute, solo and gain."
    );
    let mut score = Score {
        p: project,
        next: next_id.max(project.next_id()),
        removals: vec![],
        edits: vec![],
        clips: 0,
        notes: 0,
        fresh: 0,
    };
    let timeline = runs(order, None);
    for track in &project.tracks {
        score.track(track, &runs(order, Some(track.id)), &timeline)?;
        if timeline.len() != 1 || timeline[0].from != 0. || (length - project.length).abs() > EPS {
            for curve in &track.automation {
                if !curve.points.is_empty() {
                    let points = automation(track, curve.param, &curve.points, &timeline)?;
                    if points != curve.points {
                        score.edits.push(Edit::Automate {
                            track: track.id,
                            param: curve.param,
                            points,
                        });
                    }
                }
            }
        }
    }
    ensure!(
        !score.edits.is_empty()
            || !score.removals.is_empty()
            || (length - project.length).abs() > EPS,
        "That’s the original. Repeat, move or change a section first."
    );
    score.removals.extend(score.edits);
    let mut edits = score.removals;
    edits.push(Edit::Length { beats: length });
    edits.push(Edit::Loop {
        start: Some(0.),
        end: Some(length),
        enabled: Some(project.looping),
    });
    ensure!(
        edits.len() <= MAX_EDITS,
        "Too many cuts for one take. Use fewer or longer sections."
    );
    ensure!(
        score.next.saturating_add(score.fresh as u64) <= MAX_ID + 1,
        "The song has run out of object IDs."
    );
    let count = order.len();
    let bars = (length / 4.).round() as usize;
    let units = if (length - 4. * bars as f64).abs() < EPS {
        format!("{bars} bar{}", if bars == 1 { "" } else { "s" })
    } else {
        format!("{length:.2} beats")
    };
    let start = (first.unwrap_or(length) - 4.).max(0.);
    Ok(Idea {
        label: format!(
            "Form · {units} · {count} section{}",
            if count == 1 { "" } else { "s" }
        ),
        summary: format!(
            "{units} · {} clips · whole song loop {}",
            score.clips,
            if project.looping { "on" } else { "off" }
        ),
        start,
        beats: length.max(project.length) - start,
        edits,
    })
}

#[derive(Clone, Copy)]
struct Run {
    from: f64,
    to: f64,
    start: f64,
    end: f64,
    mute: bool,
}

fn runs(order: &[Block], track: Option<u64>) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    let mut start = 0.;
    for block in order {
        let mute = track.is_some_and(|id| block.mute.contains(&id));
        let end = start + block.beats;
        if let Some(prev) = out.last_mut()
            && (prev.to - block.start).abs() < EPS
            && prev.mute == mute
        {
            prev.end = end;
            prev.to = block.end();
        } else {
            out.push(Run {
                from: block.start,
                to: block.end(),
                start,
                end,
                mute,
            });
        }
        start = end;
    }
    out
}

fn automation(t: &Track, param: Param, points: &[Point], runs: &[Run]) -> Result<Vec<Point>> {
    let mut line: Vec<Point> = vec![];
    for r in runs {
        let value = t.value_at(param, r.from);
        if let Some(last) = line.last_mut() {
            if last.value == value {
                line.pop();
            } else {
                last.beat = r.start.next_down();
            }
        }
        line.push(Point {
            beat: r.start,
            value,
        });
        for p in &points[points.partition_point(|p| p.beat <= r.from)..] {
            if p.beat >= r.to {
                break;
            }
            line.push(Point {
                beat: r.start + (p.beat - r.from),
                value: p.value,
            });
        }
        line.push(Point {
            beat: r.end,
            value: t.value_at(param, r.to),
        });
        ensure!(
            line.len() <= MAX_POINTS,
            "Too much {} automation on {}. Try fewer sections.",
            param.name(),
            t.name
        );
    }
    ensure!(
        line.windows(2).all(|w| w[0].beat < w[1].beat),
        "A cut collides with automation on {}. Move the boundary.",
        t.name
    );
    Ok(line)
}

struct Score<'a> {
    p: &'a Project,
    next: u64,
    removals: Vec<Edit>,
    edits: Vec<Edit>,
    clips: usize,
    notes: usize,
    fresh: usize,
}

impl Score<'_> {
    fn track(&mut self, t: &Track, runs: &[Run], timeline: &[Run]) -> Result<()> {
        for clip in &t.clips {
            let runs = if clip.muted { timeline } else { runs };
            let end = clip.start + clip.length;
            let reuse = runs
                .iter()
                .position(|r| r.from <= clip.start + EPS && end <= r.to + EPS);
            if reuse.is_none() {
                self.removals.push(Edit::RemoveClip { clip: clip.id });
            }
            for (i, r) in runs.iter().enumerate() {
                let from = r.from.max(clip.start);
                let to = r.to.min(end);
                if from + EPS >= to {
                    continue;
                }
                self.clips += 1;
                ensure!(
                    self.clips <= MAX_CLIPS,
                    "This order needs too many clips (limit {MAX_CLIPS})."
                );
                let start = r.start + (from - r.from);
                let muted = r.mute || clip.muted;
                let keep = Some(i) == reuse;
                let id = if keep { clip.id } else { self.next };
                let whole = from <= clip.start + EPS && to >= end - EPS;
                let length = if whole { clip.length } else { to - from };
                ensure!(
                    length >= MIN_BEAT,
                    "A cut leaves too little of “{}”. Move the boundary.",
                    clip.name
                );
                let notes = self.notes(clip, from - clip.start, start, length, keep)?;
                if !keep {
                    self.next = self.next.saturating_add(1);
                    self.edits.push(Edit::AddClip {
                        track: t.id,
                        id: Some(id),
                        name: Some(clip.name.clone()),
                        start,
                        length,
                        notes,
                    });
                    let points = clip.performance_slice(from - clip.start, length);
                    if !points.is_empty() {
                        self.edits.push(Edit::Performance { clip: id, points });
                    }
                }
                let audio = if !keep && let Some(mut a) = clip.audio {
                    if !whole {
                        let sec = 60. / self.p.bpm;
                        a = a.slice(
                            (from - clip.start) * sec,
                            (to - clip.start) * sec,
                            clip.length * sec,
                        );
                        let rate = self.p.sample(a.source).unwrap().sample_rate;
                        ensure!(
                            length * sec * a.speed * f64::from(rate) >= 1. - 1e-8,
                            "A cut leaves less than one frame in “{}”.",
                            clip.name
                        );
                    }
                    Some(AudioUpdate::from_region(a))
                } else {
                    None
                };
                let moved = keep && (start - clip.start).abs() > EPS;
                if moved || muted != (keep && clip.muted) || audio.is_some() {
                    self.edits.push(Edit::Clip {
                        clip: id,
                        track: None,
                        name: None,
                        start: moved.then_some(start),
                        length: audio.map(|_| length),
                        muted: Some(muted),
                        audio,
                    });
                }
                ensure!(
                    self.edits.len() + self.removals.len() <= MAX_EDITS,
                    "Too many cuts for one take. Use fewer or longer sections."
                );
            }
        }
        Ok(())
    }

    fn notes(
        &mut self,
        clip: &Clip,
        from: f64,
        start: f64,
        length: f64,
        keep: bool,
    ) -> Result<Vec<NoteInput>> {
        let mut notes = Vec::new();
        for n in &clip.notes {
            let lo = n.start.max(from);
            let hi = (n.start + n.length).min(from + length);
            if hi <= lo + EPS {
                continue;
            }
            let at = lo - from;
            let held = if lo == n.start && hi >= n.start + n.length - EPS {
                n.length
            } else {
                hi - lo
            };
            ensure!(
                held >= MIN_BEAT,
                "A cut leaves too little of a note in “{}”. Move the boundary.",
                clip.name
            );
            ensure!(
                onset(start + at, self.p.swing) < start + length
                    || onset(clip.start + n.start, self.p.swing) >= clip.start + clip.length,
                "Swing would push a note out of “{}”. Move the cut or reduce swing.",
                clip.name
            );
            self.notes += 1;
            ensure!(
                self.notes <= MAX_NOTES,
                "This order needs more than {MAX_NOTES} notes."
            );
            if !keep {
                self.fresh += 1;
                notes.push(NoteInput {
                    id: 0,
                    start: at,
                    length: held,
                    pitch: n.pitch,
                    velocity: n.velocity,
                });
            }
        }
        Ok(notes)
    }
}
