use super::Part;
use cadence_core::{Expression, PerformancePoint, Track};
use midly::{MidiMessage, PitchBend};

pub(crate) fn changes(old: Expression, new: Expression, mut emit: impl FnMut(MidiMessage)) {
    if old.bend != new.bend {
        emit(MidiMessage::PitchBend {
            bend: PitchBend::from_int(new.bend),
        });
    }
    for (cc, from, to) in [
        (1, old.modulation, new.modulation),
        (11, old.expression, new.expression),
        (74, old.brightness, new.brightness),
    ] {
        if from != to {
            emit(MidiMessage::Controller {
                controller: cc.into(),
                value: to.into(),
            });
        }
    }
    if old.pressure != new.pressure {
        emit(MidiMessage::ChannelAftertouch {
            vel: new.pressure.into(),
        });
    }
}

pub(crate) fn performance(track: &Track) -> Vec<(f64, Expression)> {
    let mut points = Vec::new();
    for c in track
        .clips
        .iter()
        .filter(|c| !c.muted && !c.performance.is_empty())
    {
        points.extend(
            c.performance
                .iter()
                .map(|p| (c.start + p.beat, true, p.state)),
        );
        points.push((c.start + c.length, false, Expression::default()));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    points
        .into_iter()
        .map(|(beat, _, state)| (beat, state))
        .collect()
}

impl Part {
    pub(super) fn lift(&mut self, tick: u64, tpq: f64) {
        self.pedal = false;
        for i in self.sustained.drain(..) {
            let n = &mut self.notes[i];
            n.length = n.length.max(tick as f64 / tpq - n.start);
        }
    }

    pub(super) fn control(&mut self, message: MidiMessage, tick: u64, tpq: f64) {
        let mut state = self
            .performance
            .last()
            .map_or_else(Expression::default, |p| p.state);
        let old = state;
        match message {
            MidiMessage::PitchBend { bend } => state.bend = bend.as_int(),
            MidiMessage::ChannelAftertouch { vel } => state.pressure = vel.as_int(),
            MidiMessage::Controller { controller, value } => {
                let cc = controller.as_int();
                let raw = value.as_int();
                match cc {
                    64 if raw >= 64 => self.pedal = true,
                    64 | 121 => self.lift(tick, tpq),
                    120 | 123..=127 => {
                        self.lift(tick, tpq);
                        for key in self.held.keys().copied().collect::<Vec<_>>() {
                            while !self.held[&key].is_empty() {
                                self.release(key, tick, tpq);
                            }
                        }
                    }
                    _ => {}
                }
                state.controller(cc, raw);
            }
            _ => return,
        }
        if state == old {
            return;
        }
        let beat = tick as f64 / tpq;
        if let Some(last) = self.performance.last_mut()
            && last.beat == beat
        {
            last.state = state;
        } else {
            self.performance.push(PerformancePoint { beat, state });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::{Note, Project};

    #[test]
    fn recorded_midi_survives_a_real_metrical_file_in_both_directions() {
        let mut p = Project::blank("Wheel");
        let clip = &mut p.tracks[0].clips[0];
        clip.notes.push(Note {
            id: 3,
            pitch: 61,
            velocity: 0.82,
            start: 0.25,
            length: 3.,
        });
        let state = Expression {
            bend: -7350,
            modulation: 75,
            expression: 96,
            brightness: 71,
            pressure: 64,
        };
        clip.performance
            .push(PerformancePoint { beat: 0.25, state });
        clip.performance.push(PerformancePoint {
            beat: 2.75,
            state: Expression::default(),
        });
        let mut bytes = vec![];
        crate::midi::write(&p, &mut bytes).unwrap();
        let blank = Project::blank("Destination");
        let (reopened, id) = crate::midi::read(&blank, &bytes, 0., blank.next_id()).unwrap();
        let clip = &reopened.track(id).unwrap().clips[0];
        assert_eq!(clip.expression_at(0.2), Expression::default());
        assert_eq!(clip.expression_at(0.25), state);
        assert_eq!(clip.expression_at(2.75), Expression::default());
        assert_eq!(clip.notes[0].pitch, 61);
    }

    #[test]
    fn smf_sustain_extends_until_lift_or_channel_reset() {
        let mut part = Part::default();
        let cc = |num: u8, v: u8| MidiMessage::Controller {
            controller: num.into(),
            value: v.into(),
        };
        part.held.entry(64).or_default().push_back((0, 99));
        part.control(cc(64, 127), 10, 100.);
        part.release(64, 60, 100.);
        part.control(cc(121, 0), 222, 100.);
        assert_eq!(part.notes[0].length, 2.22);
    }
}
