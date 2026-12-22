use super::*;

impl Project {
    pub(super) fn launch_take(
        &mut self,
        runs: &[LaunchRun],
        end: f64,
        ids: &mut Allocator,
    ) -> Result<()> {
        ensure!(
            (MIN_BEAT..=MAX_BEATS).contains(&end) && (1..=MAX_CLIPS).contains(&runs.len()),
            "Choose a shorter take with 1–{MAX_CLIPS} launches"
        );
        let sources: HashMap<_, _> = self
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(i, t)| t.clips.iter().map(move |c| (c.id, (i, c))))
            .collect();
        let mut parts: HashMap<usize, Vec<Clip>> = HashMap::new();
        let mut clips = 0;
        let mut notes = 0;
        let mut expression = crate::resources::Resources::default();
        let mut pin = None;
        let mut last = HashMap::new();
        for run in runs {
            let &(track, source) = sources.get(&run.clip).context("Clip no longer exists")?;
            ensure!(source.takes.is_none(), "Print the comp before launching it");
            ensure!(!source.muted, "Unmute the source clip first");
            ensure!(
                run.start >= *last.get(&track).unwrap_or(&0.)
                    && run.end > run.start
                    && run.end <= end,
                "Launch runs must be ordered per track and fit the take"
            );
            let mut start = run.start;
            let mut cycle = 1;
            while start < run.end {
                let next = source.cycle_at(self, run.start, cycle);
                let cut = next.min(run.end);
                let length = cut - start;
                if length < MIN_BEAT && run.end < next {
                    break;
                }
                ensure!(
                    length + 1e-10 >= MIN_BEAT,
                    "Audio loop too short at this tempo"
                );
                clips += 1;
                notes += source.notes.len();
                ensure!(
                    clips <= MAX_CLIPS && notes <= MAX_NOTES,
                    "Take exceeds {MAX_CLIPS} clips or {MAX_NOTES} notes. Use a shorter end beat."
                );
                expression.score += std::mem::size_of_val(source.performance.as_slice());
                expression.check()?;
                let mut piece = source.clone();
                piece.start = start;
                piece.length = length.max(MIN_BEAT);
                if let Some(audio) = piece.audio {
                    if cut < next {
                        let seconds = self.seconds_between(start, cut);
                        let rate = self
                            .sample(audio.source)
                            .context("Missing audio")?
                            .sample_rate;
                        if seconds * audio.speed * (rate as f64) < 1. - 1e-8 {
                            break;
                        }
                        piece.audio = Some(audio.slice(
                            0.,
                            seconds,
                            self.duration(source.start, source.length),
                        ));
                    }
                } else {
                    piece.performance.retain(|point| point.beat < piece.length);
                    piece.notes.retain_mut(|note| {
                        note.length = note.length.min(piece.length - note.start);
                        note.length >= MIN_BEAT
                    });
                }
                ids.copy_clip(&mut piece, None)?;
                if self.midi.clip == Some(source.id) && pin.is_none() {
                    pin = Some(piece.id);
                }
                parts.entry(track).or_default().push(piece);
                start = cut;
                if run.once {
                    break;
                }
                cycle += 1;
            }
            last.insert(track, run.end);
        }
        ensure!(
            !parts.is_empty(),
            "Play a longer phrase before making a take"
        );
        let length = end.max(0.25);
        self.midi.clip = pin;
        self.cut_conductor(length)?;
        for (i, track) in self.tracks.iter_mut().enumerate() {
            track.clips = parts.remove(&i).unwrap_or_default();
            for lane in &mut track.automation {
                let pos = lane.points.partition_point(|pt| pt.beat <= length);
                if let Some(&next) = lane.points.get(pos) {
                    lane.points.truncate(pos);
                    let value = if let Some(&prev) = lane.points.last() {
                        if prev.beat == length {
                            continue;
                        }
                        prev.value
                            + (next.value - prev.value)
                                * ((length - prev.beat) / (next.beat - prev.beat)) as f32
                    } else {
                        next.value
                    };
                    lane.points.push(Point {
                        beat: length,
                        value,
                    });
                }
            }
        }
        self.length = length;
        self.loop_start = 0.;
        self.loop_end = end.max(1. / 16.);
        self.looping = false;
        Ok(())
    }

    fn cut_conductor(&mut self, end: f64) -> Result<()> {
        if end >= self.length {
            return Ok(());
        }
        let tempos = self.conductor.tempos();
        let pos = tempos.partition_point(|t| t.beat <= end);
        let mut kept = tempos[..pos].to_vec();
        if tempos.get(pos).is_some_and(|t| t.ramp) && kept.last().is_none_or(|t| t.beat < end) {
            kept.push(TempoPoint {
                beat: end,
                bpm: self.bpm_at(end),
                ramp: true,
            });
        }
        let meters = self
            .conductor
            .meters()
            .iter()
            .copied()
            .take_while(|m| m.beat <= end)
            .collect();
        self.conductor = Conductor::new(kept, meters)?;
        Ok(())
    }
}
