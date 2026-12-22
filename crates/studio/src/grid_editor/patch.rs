use anyhow::{Context, Result, bail, ensure};
use cadence_grid::{Graph, Id, MAX_NODES, Node, Source, Unit, Wave};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Jack {
    Send(Id),
    Input(Id, &'static str),
    Left,
    Right,
}

impl Jack {
    pub fn key(self) -> String {
        match self {
            Self::Send(id) => format!("out.{id}"),
            Self::Input(id, name) => format!("in.{id}.{name}"),
            Self::Left => "left".into(),
            Self::Right => "right".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Send(id) => format!("{id} out"),
            Self::Input(id, name) => format!("{id} · {name}"),
            Self::Left => "Left out".into(),
            Self::Right => "Right out".into(),
        }
    }

    pub fn source(self, graph: &Graph) -> Option<Id> {
        match self {
            Self::Send(id) => Some(id),
            Self::Input(id, name) => {
                graph
                    .node(id)?
                    .unit
                    .ports()
                    .into_iter()
                    .find(|p| p.name == name)?
                    .source
            }
            Self::Left => Some(graph.left),
            Self::Right => graph.right,
        }
    }

    fn assign(self, g: &mut Graph, source: Option<Id>) -> Result<()> {
        use Unit::*;
        let required = || source.context("Choose a replacement for this connected input");
        match self {
            Self::Send(_) => bail!("Connect an output to an input"),
            Self::Left => g.left = required()?,
            Self::Right => g.right = source,
            Self::Input(id, port) => {
                let node = g
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == id)
                    .context("Select a module")?;
                match (&mut node.unit, port) {
                    (Osc { pitch, .. }, "pitch") => *pitch = source,
                    (Osc { phase, .. }, "phase") => *phase = source,
                    (Lane { phase, .. } | Pulse { phase, .. }, "phase") => *phase = required()?,
                    (Lane { shift, .. }, "shift") => *shift = source,
                    (Pulse { fill, .. }, "fill") => *fill = source,
                    (Envelope { gate, .. }, "gate") => *gate = source,
                    (Mix { modulation, .. }, "modulation") => *modulation = source,
                    (Filter { cutoff, .. }, "cutoff") => *cutoff = source,
                    (Add { a, .. } | Multiply { a, .. } | Mix { a, .. }, "a") => *a = required()?,
                    (Add { b, .. } | Multiply { b, .. } | Mix { b, .. }, "b") => *b = required()?,
                    (Hold { clock, .. }, "clock") => *clock = required()?,
                    (
                        Scale { input, .. }
                        | Follower { input, .. }
                        | Filter { input, .. }
                        | Shape { input, .. }
                        | Resonate { input, .. }
                        | Hold { input, .. }
                        | Slew { input, .. },
                        "input",
                    ) => *input = required()?,
                    _ => bail!("Module {id} has no {port} input"),
                }
            }
        }
        Ok(())
    }
}

pub(super) fn connect(graph: &Graph, target: Jack, source: Option<Id>) -> Result<Graph> {
    let mut copy = graph.clone();
    target.assign(&mut copy, source)?;
    validate_as(graph, &copy)?;
    Ok(copy)
}

fn validate_as(original: &Graph, candidate: &Graph) -> Result<()> {
    if original.has_inputs() {
        candidate.validate_effect()
    } else {
        candidate.validate()
    }
}

pub(super) fn splice(unit: Unit, effect: bool) -> bool {
    !matches!(
        unit,
        Unit::Follower { .. } | Unit::Lane { .. } | Unit::Pulse { .. }
    ) && !(effect && matches!(unit, Unit::Hold { .. }))
        && unit.ports().iter().any(|p| !p.optional)
}

pub(super) fn consumers(g: &Graph, id: Id) -> Vec<Jack> {
    let mut targets = vec![];
    for n in &g.nodes {
        for p in n.unit.ports() {
            if p.source == Some(id) {
                targets.push(Jack::Input(n.id, p.name));
            }
        }
    }
    if g.left == id {
        targets.push(Jack::Left);
    }
    if g.right == Some(id) {
        targets.push(Jack::Right);
    }
    targets
}

pub(super) fn add(g: &Graph, after: Id, unit: Unit) -> Result<(Graph, Id)> {
    let mut copy = g.clone();
    let id = append(&mut copy, unit)?;
    if splice(unit, g.has_inputs()) {
        for jack in consumers(g, after) {
            jack.assign(&mut copy, Some(id))?;
        }
    }
    validate_as(g, &copy)?;
    Ok((copy, id))
}

fn append(g: &mut Graph, unit: Unit) -> Result<Id> {
    ensure!(
        g.nodes.len() < MAX_NODES,
        "At most {MAX_NODES} modules per Grid"
    );
    let id = (1..=Id::MAX)
        .find(|&id| g.node(id).is_none())
        .context("No available module ID")?;
    g.nodes.push(Node { id, unit });
    Ok(id)
}

#[derive(Clone, Copy)]
pub(super) enum Twist {
    Tide,
    Chime,
    Skip,
}

impl Twist {
    pub fn apply(self, graph: &Graph, bpm: f32) -> Result<Graph> {
        use Unit::*;
        let mut g = graph.clone();
        let source = match self {
            Self::Tide => append(
                &mut g,
                Lfo {
                    wave: Wave::Sine,
                    hz: 0.37,
                    offset: 0.125,
                },
            )?,
            Self::Chime => append(
                &mut g,
                Osc {
                    wave: Wave::Sine,
                    ratio: 1.502,
                    detune: 0.,
                    pitch: None,
                    phase: None,
                    index: 0.25,
                    width: 0.5,
                },
            )?,
            Self::Skip => {
                let input = append(
                    &mut g,
                    Steps {
                        hz: bpm / 15.,
                        values: [1., 0.25, 0.66, 0.25, 0.46, 0.93, 0.26, 0.63],
                    },
                )?;
                append(
                    &mut g,
                    Slew {
                        input,
                        seconds: 0.004,
                    },
                )?
            }
        };
        let process = |g: &mut Graph, input, side: f32| match self {
            Self::Tide => append(
                g,
                Filter {
                    input,
                    mode: Default::default(),
                    hz: 1250.,
                    resonance: 0.51,
                    cutoff: Some(source),
                    octaves: side * 1.82,
                },
            ),
            Self::Chime => {
                let b = append(
                    g,
                    Multiply {
                        a: input,
                        b: source,
                    },
                )?;
                append(
                    g,
                    Mix {
                        a: input,
                        b,
                        balance: 0.33,
                        modulation: None,
                        depth: 1.,
                    },
                )
            }
            Self::Skip => append(
                g,
                Multiply {
                    a: input,
                    b: source,
                },
            ),
        };
        g.left = process(&mut g, graph.left, 1.)?;
        let right = graph
            .right
            .or_else(|| matches!(self, Self::Tide).then_some(graph.left));
        g.right = right.map(|input| process(&mut g, input, -1.)).transpose()?;
        validate_as(graph, &g)?;
        Ok(g)
    }
}

pub(super) fn remove(g: &Graph, id: Id) -> Result<Graph> {
    let mut copy = g.clone();
    let node = g.node(id).context("Select a module")?;
    let fallback = node
        .unit
        .ports()
        .into_iter()
        .find(|p| !p.optional)
        .and_then(|p| p.source);
    for jack in consumers(g, id) {
        jack.assign(&mut copy, fallback)
            .context("Rewire the module's outputs before removing it")?;
    }
    copy.nodes.retain(|n| n.id != id);
    validate_as(g, &copy)?;
    Ok(copy)
}

pub(super) fn palette(input: Id) -> Vec<Unit> {
    use Unit::*;
    vec![
        Filter {
            input,
            mode: Default::default(),
            hz: 1600.,
            resonance: 0.25,
            cutoff: None,
            octaves: 2.,
        },
        Shape {
            input,
            mode: Default::default(),
            drive: 2.,
        },
        Resonate {
            input,
            ratio: 1.,
            decay: 0.5,
        },
        Scale {
            input,
            gain: 0.5,
            bias: 0.,
        },
        Mix {
            a: input,
            b: input,
            balance: 0.5,
            modulation: None,
            depth: 1.,
        },
        Add { a: input, b: input },
        Multiply { a: input, b: input },
        Slew {
            input,
            seconds: 0.002,
        },
        Hold {
            input,
            clock: input,
        },
        Follower {
            input,
            attack: 0.003,
            release: 0.25,
        },
        Osc {
            wave: Wave::Sine,
            ratio: 1.,
            detune: 0.,
            pitch: None,
            phase: None,
            index: 0.25,
            width: 0.5,
        },
        Noise {
            color: Default::default(),
        },
        Control {
            source: Source::Morph,
        },
        Envelope {
            attack: 0.005,
            decay: 0.4,
            sustain: 0.3,
            release: 0.25,
            gate: None,
        },
        Lfo {
            wave: Wave::Sine,
            hz: 1.,
            offset: 0.,
        },
        Steps {
            hz: 5.,
            values: [0., 7., 12., 7., 14., 12., 19., 7.],
        },
        Constant { value: 1. },
    ]
}

pub(super) fn rhythm(input: Id) -> [Unit; 3] {
    [
        Unit::Phase {
            sync: Default::default(),
            cycles: 1,
            span: 2,
            offset: 0.,
        },
        Unit::Lane {
            phase: input,
            shift: None,
            mode: Default::default(),
            length: 8,
            values: [0., 12., 7., 15., 19., 7., 14., 10.],
        },
        Unit::Pulse {
            phase: input,
            fill: None,
            steps: 8,
            hits: 5,
            rotate: 0,
            width: 0.5,
        },
    ]
}

pub(super) fn sync_steps(graph: &Graph, id: Id) -> Result<Graph> {
    let mut g = graph.clone();
    let phase = append(&mut g, rhythm(id)[0])?;
    let node = g
        .nodes
        .iter_mut()
        .find(|n| n.id == id)
        .context("Select a step bank")?;
    let Unit::Steps { values, .. } = node.unit else {
        bail!("Select a step bank")
    };
    node.unit = Unit::Lane {
        phase,
        shift: None,
        mode: Default::default(),
        length: 8,
        values,
    };
    g.validate()?;
    Ok(g)
}

pub(super) fn title(unit: Unit) -> &'static str {
    use Unit::*;
    match unit {
        Input {
            channel: cadence_grid::Channel::Left,
        } => "Input L",
        Input {
            channel: cadence_grid::Channel::Right,
        } => "Input R",
        Beat { .. } => "Beat",
        Phase { .. } => "Phase",
        Lane { .. } => "Lane",
        Pulse { .. } => "Pulse",
        Follower { .. } => "Follower",
        Osc { .. } => "Oscillator",
        Lfo { .. } => "LFO",
        Noise { .. } => "Noise",
        Envelope { .. } => "Envelope",
        Control { .. } => "Control",
        Steps { .. } => "Steps",
        Constant { .. } => "Constant",
        Scale { .. } => "Scale",
        Add { .. } => "Add",
        Multiply { .. } => "Multiply",
        Mix { .. } => "Mix",
        Filter { .. } => "Filter",
        Shape { .. } => "Shape",
        Resonate { .. } => "Resonate",
        Hold { .. } => "Hold",
        Slew { .. } => "Slew",
    }
}

pub(super) fn hint(unit: Unit, effect: bool) -> &'static str {
    use Unit::*;
    match unit {
        Osc { .. } if effect => {
            "A free-running C4 modulator. Multiply by track audio for a metallic ringing sound."
        }
        Lfo { .. } if effect => "A wave in Hz. Use Beat for a wave that follows the tempo.",
        Noise { .. } if effect => "Continuous seeded texture. Try sending it to a filter’s cutoff.",
        Envelope { .. } if effect => {
            "Trigger with a gate cable, for example a Beat pulse. Otherwise the gate stays open."
        }
        Control { .. } if effect => {
            "Use a track macro, including its automation, to move this effect."
        }
        Steps { .. } if effect => {
            "Loop eight values in Hz. Send to a multiplier for a rhythmic gate."
        }
        Resonate { .. } if effect => "Let the input ring at a multiple of middle C.",
        Slew { .. } if effect => "Smooth jumps in a modulator, or roll off the highs in audio.",
        Input { .. } => "One channel of track audio, after the instrument and before inserts.",
        Beat { .. } => "A wave locked to the song. Set how many beats make one cycle.",
        Phase { .. } => {
            "Send this ramp to Lane and Pulse. Song counts beats; Note restarts on each key. Bar fits the meter."
        }
        Lane { .. } => {
            "One row per Phase cycle. Send to pitch or use as accents. Shift adds whole steps."
        }
        Pulse { .. } => {
            "Space hits evenly. Send to Envelope gate. Fill samples each step: +1 adds every hit, −1 mutes."
        }
        Control {
            source: Source::Wheel,
        } => "Mod wheel · CC1 · 0–1. Patch to Pulse fill to bring the missing hits back.",
        Control {
            source: Source::Pressure,
        } => {
            "Channel pressure · 0–1. Try Pulse fill or filter cutoff. Use Slew for a softer touch."
        }
        Control {
            source: Source::Brightness,
        } => "Brightness · CC74 · 0–1. Starts at 64/127. Try controlling a mix.",
        Control {
            source: Source::Expression,
        } => "Expression · CC11 · 0–1. Starts at full. Also sets the voice volume.",
        Control {
            source: Source::Bend,
        } => "Pitch wheel · −1 to +1. Scale by 7 into Lane shift. Normal pitch bend still applies.",
        Follower { .. } => "Turn loudness into movement. Try the output on a filter’s cutoff.",
        Osc { .. } => "Follow the note. Pitch adds semitones; phase bends the wave.",
        Lfo { .. } => "A repeating wave that starts with each note.",
        Noise { .. } => "Seeded texture, from white hiss to brown rumble.",
        Envelope { .. } => "Shape a note over time. Patch a gate to retrigger.",
        Control { .. } => "Tap note expression or a moving patch control.",
        Steps { .. } => "Loop eight values. Send to pitch for a melody.",
        Constant { .. } => "Send one steady value to other modules.",
        Scale { .. } => "Multiply the signal by gain, then add bias.",
        Add { .. } => "Sum two signals without changing their level.",
        Multiply { .. } => "Multiply two waves, or control volume with an envelope.",
        Mix { .. } => "Fade from A to B. Modulation moves the blend.",
        Filter { .. } => "Carve out a frequency range. Modulate in octaves.",
        Shape { .. } => "Push the signal into saturation, folding or digital grit.",
        Resonate { .. } => "Strike a tuned resonator with noise or a short envelope.",
        Hold { .. } => "Catch the input each time the clock goes positive.",
        Slew { .. } => "Smooth abrupt changes. Try between Steps and pitch.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splicing_preserves_branches_and_bypass_restores_them() {
        let g = Graph::default();
        let (expanded, id) = add(&g, 6, palette(6)[0]).unwrap();
        assert_eq!(
            consumers(&expanded, id),
            [Jack::Input(7, "phase"), Jack::Input(8, "phase")]
        );
        assert_eq!(remove(&expanded, id).unwrap(), g);
        let (expanded, id) = add(&g, 7, palette(7)[1]).unwrap();
        assert_eq!(expanded.left, id);
        assert_eq!(expanded.right, Some(8));
        assert_eq!(remove(&expanded, id).unwrap(), g);
    }

    #[test]
    fn no_dangling_outputs_or_feedback() {
        let g = Graph::default();
        assert!(remove(&g, 7).is_err());
        assert!(connect(&g, Jack::Input(1, "phase"), Some(8)).is_err());
        let changed = connect(&g, Jack::Input(7, "phase"), None).unwrap();
        assert_eq!(consumers(&changed, 6), [Jack::Input(8, "phase")]);
        for unit in palette(7) {
            let (expanded, id) = add(&g, 7, unit).unwrap();
            assert_eq!(remove(&expanded, id).unwrap(), g);
        }
    }
}
