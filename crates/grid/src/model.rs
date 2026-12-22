use anyhow::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_NODES: usize = 32;
pub type Id = u16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Acyclic instrument. All cables carry one scalar per audio sample. Reference any node by its positive local id, not by array index. Output right follows left when omitted."
)]
pub struct Graph {
    #[serde(default = "default_name")]
    #[schemars(length(min = 1, max = 64))]
    pub name: String,
    #[schemars(length(min = 1, max = 32))]
    pub nodes: Vec<Node>,
    pub left: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Id>,
}

fn default_name() -> String {
    "New circuit".into()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    #[schemars(range(min = 1))]
    pub id: Id,
    pub unit: Unit,
}

macro_rules! choices {
    ($name:ident { $first:ident $(, $variant:ident)* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first, $($variant),* }
        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$variant),*];
            pub fn name(self) -> &'static str {
                match self { Self::$first => stringify!($first), $(Self::$variant => stringify!($variant)),* }
            }
        }
    }
}

choices!(Wave {
    Sine,
    Triangle,
    Saw,
    Pulse
});
choices!(NoiseColor { White, Pink, Brown });
choices!(Source {
    Velocity,
    Gate,
    Key,
    Random,
    Morph,
    Motion,
    Tone,
    Resonance,
    Width
});
choices!(FilterMode {
    Lowpass,
    Highpass,
    Bandpass,
    Notch
});
choices!(ShapeMode {
    Soft,
    Fold,
    Clip,
    Crush
});

fn one() -> f32 {
    1.0
}
fn half() -> f32 {
    0.5
}
fn quarter() -> f32 {
    0.25
}
fn two() -> f32 {
    2.0
}
fn filter_hz() -> f32 {
    1600.0
}
fn attack() -> f32 {
    0.003
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Unit {
    #[schemars(
        description = "Key-tracked oscillator. pitch cable adds semitones; phase cable adds cycles scaled by index; detune in cents; width sets pulse duty."
    )]
    Osc {
        #[serde(default)]
        wave: Wave,
        #[serde(default = "one")]
        #[schemars(range(min = 0.0625, max = 32.0))]
        ratio: f32,
        #[serde(default)]
        #[schemars(range(min = -100.0, max = 100.0))]
        detune: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pitch: Option<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<Id>,
        #[serde(default = "quarter")]
        #[schemars(range(min = -4.0, max = 4.0))]
        index: f32,
        #[serde(default = "half")]
        #[schemars(range(min = 0.05, max = 0.95))]
        width: f32,
    },
    #[schemars(description = "Seeded noise, independent per node and note.")]
    Noise {
        #[serde(default)]
        color: NoiseColor,
    },
    #[schemars(description = "Bipolar note-reset low frequency oscillator. Offset in cycles.")]
    Lfo {
        #[serde(default)]
        wave: Wave,
        #[serde(default = "one")]
        #[schemars(range(min = 0.01, max = 200.0))]
        hz: f32,
        #[serde(default)]
        #[schemars(range(min = 0.0, max = 1.0))]
        offset: f32,
    },
    #[schemars(
        description = "Gate, velocity and macros 0..1. Key is octaves from MIDI 60. Random is held per note in -1..1."
    )]
    Control {
        source: Source,
    },
    #[schemars(
        description = "Independent ADSR in seconds. Trigger from the note gate, or from positive samples on a gate cable."
    )]
    Envelope {
        #[serde(default = "attack")]
        #[schemars(range(min = 0.0, max = 20.0))]
        attack: f32,
        #[serde(default = "quarter")]
        #[schemars(range(min = 0.0, max = 20.0))]
        decay: f32,
        #[serde(default)]
        #[schemars(range(min = 0.0, max = 1.0))]
        sustain: f32,
        #[serde(default = "quarter")]
        #[schemars(range(min = 0.0, max = 20.0))]
        release: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gate: Option<Id>,
    },
    #[schemars(
        description = "Eight values (-48..48) looping from note-on; hz is steps/second. Wire to pitch for semitones."
    )]
    Steps {
        #[schemars(range(min = 0.01, max = 200.0))]
        hz: f32,
        values: [f32; 8],
    },
    Constant {
        #[schemars(range(min = -64.0, max = 64.0))]
        value: f32,
    },
    #[schemars(
        description = "input × gain + bias. Use to set a modulation depth or invert a signal."
    )]
    Scale {
        input: Id,
        #[serde(default = "one")]
        #[schemars(range(min = -64.0, max = 64.0))]
        gain: f32,
        #[serde(default)]
        #[schemars(range(min = -64.0, max = 64.0))]
        bias: f32,
    },
    Add {
        a: Id,
        b: Id,
    },
    #[schemars(
        description = "Signal product: use as an amplitude envelope, ring modulator or modulation VCA."
    )]
    Multiply {
        a: Id,
        b: Id,
    },
    #[schemars(description = "Crossfade A to B by balance + depth × modulation, clamped to 0..1.")]
    Mix {
        a: Id,
        b: Id,
        #[serde(default = "half")]
        #[schemars(range(min = 0.0, max = 1.0))]
        balance: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modulation: Option<Id>,
        #[serde(default = "one")]
        #[schemars(range(min = -2.0, max = 2.0))]
        depth: f32,
    },
    #[schemars(
        description = "Resonant multimode filter. Frequency = hz × 2^(octaves × cutoff cable)."
    )]
    Filter {
        input: Id,
        #[serde(default)]
        mode: FilterMode,
        #[serde(default = "filter_hz")]
        #[schemars(range(min = 10.0, max = 24000.0))]
        hz: f32,
        #[serde(default = "quarter")]
        #[schemars(range(min = 0.0, max = 1.0))]
        resonance: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cutoff: Option<Id>,
        #[serde(default = "two")]
        #[schemars(range(min = -10.0, max = 10.0))]
        octaves: f32,
    },
    #[schemars(
        description = "Nonlinear processor; drive is input gain, or amount of bit reduction for crush."
    )]
    Shape {
        input: Id,
        #[serde(default)]
        mode: ShapeMode,
        #[serde(default = "two")]
        #[schemars(range(min = 0.1, max = 16.0))]
        drive: f32,
    },
    #[schemars(
        description = "Tuned resonator. Strike with a short envelope or noise. Ratio relative to note pitch, decay in seconds to -60 dB."
    )]
    Resonate {
        input: Id,
        #[serde(default = "one")]
        #[schemars(range(min = 0.0625, max = 32.0))]
        ratio: f32,
        #[serde(default = "half")]
        #[schemars(range(min = 0.005, max = 12.0))]
        decay: f32,
    },
    #[schemars(
        description = "Sample input on each rising clock crossing (non-positive to positive), hold until next crossing."
    )]
    Hold {
        input: Id,
        clock: Id,
    },
    #[schemars(
        description = "One-pole smoothing for signals or pitch glides. Seconds is the time constant."
    )]
    Slew {
        input: Id,
        #[schemars(range(min = 0.00001, max = 10.0))]
        seconds: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Port {
    pub name: &'static str,
    pub source: Option<Id>,
    pub optional: bool,
}

impl Unit {
    pub fn ports(self) -> Vec<Port> {
        let cable = |name, source| Port {
            name,
            source: Some(source),
            optional: false,
        };
        let cv = |name, source| Port {
            name,
            source,
            optional: true,
        };
        match self {
            Self::Osc { pitch, phase, .. } => vec![cv("pitch", pitch), cv("phase", phase)],
            Self::Envelope { gate, .. } => vec![cv("gate", gate)],
            Self::Scale { input, .. }
            | Self::Shape { input, .. }
            | Self::Resonate { input, .. }
            | Self::Slew { input, .. } => vec![cable("input", input)],
            Self::Add { a, b } | Self::Multiply { a, b } => vec![cable("a", a), cable("b", b)],
            Self::Mix {
                a, b, modulation, ..
            } => vec![cable("a", a), cable("b", b), cv("modulation", modulation)],
            Self::Filter { input, cutoff, .. } => vec![cable("input", input), cv("cutoff", cutoff)],
            Self::Hold { input, clock } => vec![cable("input", input), cable("clock", clock)],
            Self::Noise { .. }
            | Self::Lfo { .. }
            | Self::Control { .. }
            | Self::Steps { .. }
            | Self::Constant { .. } => vec![],
        }
    }

    fn validate(self, id: Id) -> Result<()> {
        let check = |field: &str, value: f32, lo: f32, hi: f32| -> Result<()> {
            ensure!(
                (lo..=hi).contains(&value),
                "Grid node {id}.{field}: expected {lo}..{hi}, got {value}"
            );
            Ok(())
        };
        match self {
            Self::Osc {
                ratio,
                detune,
                index,
                width,
                ..
            } => {
                check("ratio", ratio, 0.0625, 32.)?;
                check("detune", detune, -100., 100.)?;
                check("index", index, -4., 4.)?;
                check("width", width, 0.05, 0.95)?;
            }
            Self::Lfo { hz, offset, .. } => {
                check("hz", hz, 0.01, 200.)?;
                check("offset", offset, 0., 1.)?;
            }
            Self::Envelope {
                attack,
                decay,
                sustain,
                release,
                ..
            } => {
                check("attack", attack, 0., 20.)?;
                check("decay", decay, 0., 20.)?;
                check("sustain", sustain, 0., 1.)?;
                check("release", release, 0., 20.)?;
            }
            Self::Steps { hz, values } => {
                check("hz", hz, 0.01, 200.)?;
                for (i, v) in values.into_iter().enumerate() {
                    ensure!(
                        (-48.0..=48.0).contains(&v),
                        "Grid node {id}.values[{i}]: expected -48..48, got {v}"
                    );
                }
            }
            Self::Constant { value } => check("value", value, -64., 64.)?,
            Self::Scale { gain, bias, .. } => {
                check("gain", gain, -64., 64.)?;
                check("bias", bias, -64., 64.)?;
            }
            Self::Mix { balance, depth, .. } => {
                check("balance", balance, 0., 1.)?;
                check("depth", depth, -2., 2.)?;
            }
            Self::Filter {
                hz,
                resonance,
                octaves,
                ..
            } => {
                check("hz", hz, 10., 24000.)?;
                check("resonance", resonance, 0., 1.)?;
                check("octaves", octaves, -10., 10.)?;
            }
            Self::Shape { drive, .. } => check("drive", drive, 0.1, 16.)?,
            Self::Resonate { ratio, decay, .. } => {
                check("ratio", ratio, 0.0625, 32.)?;
                check("decay", decay, 0.005, 12.)?;
            }
            Self::Slew { seconds, .. } => check("seconds", seconds, 0.00001, 10.)?,
            Self::Hold { .. }
            | Self::Add { .. }
            | Self::Multiply { .. }
            | Self::Control { .. }
            | Self::Noise { .. } => {}
        }
        Ok(())
    }
}

impl Graph {
    pub fn validate(&self) -> Result<()> {
        self.schedule().map(|_| ())
    }

    pub fn node(&self, id: Id) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub(crate) fn schedule(&self) -> Result<Vec<Node>> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 64
                && !self.name.chars().any(char::is_control),
            "Grid name must be 1–64 printable characters"
        );
        ensure!(
            (1..=MAX_NODES).contains(&self.nodes.len()),
            "A grid needs 1–{MAX_NODES} nodes, got {}",
            self.nodes.len()
        );
        for (i, n) in self.nodes.iter().enumerate() {
            ensure!(n.id != 0, "Grid node at index {i}: id must be positive");
            ensure!(
                !self.nodes[..i].iter().any(|m| m.id == n.id),
                "Grid node {}: duplicate id; assign a unique id",
                n.id
            );
            n.unit.validate(n.id)?;
        }
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut path = Vec::with_capacity(self.nodes.len());
        for (name, id) in [("left", Some(self.left)), ("right", self.right)] {
            if let Some(id) = id {
                let Some(node) = self.node(id) else {
                    bail!("Grid {name} output: node {id} does not exist");
                };
                self.visit(*node, &mut order, &mut path)?;
            }
        }
        let live = order.len();
        for node in &self.nodes {
            self.visit(*node, &mut order, &mut path)?;
        }
        order.truncate(live);
        Ok(order)
    }

    fn visit(&self, node: Node, order: &mut Vec<Node>, path: &mut Vec<Id>) -> Result<()> {
        if order.iter().any(|n| n.id == node.id) {
            return Ok(());
        }
        path.push(node.id);
        for port in node.unit.ports() {
            let Some(source) = port.source else { continue };
            let Some(input) = self.node(source) else {
                bail!(
                    "Grid node {}.{}: source {source} does not exist",
                    node.id,
                    port.name
                );
            };
            if let Some(start) = path.iter().position(|x| *x == source) {
                path.push(source);
                let cycle = path[start..]
                    .iter()
                    .map(Id::to_string)
                    .collect::<Vec<_>>()
                    .join(" → ");
                bail!(
                    "Grid node {}.{}: cycle {cycle}; reroute this input to remove feedback",
                    node.id,
                    port.name
                );
            }
            self.visit(*input, order, path)?;
        }
        path.pop();
        order.push(node);
        Ok(())
    }
}
