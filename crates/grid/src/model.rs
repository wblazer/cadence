use anyhow::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_NODES: usize = 32;
pub type Id = u16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Acyclic instrument (graph) or stereo track effect (fx_graph). Scalar audio-rate cables reference positive local node IDs, not array indices. Right follows left when omitted. Each effect output must carry track input. Use multiply for modulation, not add."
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
choices!(Channel { Left, Right });
choices!(PhaseSync { Song, Note, Bar });
choices!(LaneMode { Hold, Slide });
choices!(Source {
    Velocity,
    Gate,
    Key,
    Random,
    Morph,
    Motion,
    Tone,
    Resonance,
    Width,
    Wheel,
    Pressure,
    Brightness,
    Expression,
    Bend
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
fn single() -> u8 {
    1
}
fn eight() -> u8 {
    8
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Unit {
    #[schemars(
        description = "FX only. A channel of the summed track audio, before inserts and fader."
    )]
    Input {
        channel: Channel,
    },
    #[schemars(
        description = "FX only. Bipolar oscillator locked to the transport. beats is the cycle length in quarter notes, offset is in cycles."
    )]
    Beat {
        #[serde(default)]
        wave: Wave,
        #[serde(default = "one")]
        #[schemars(range(min = 0.0625, max = 64.0))]
        beats: f32,
        #[serde(default)]
        #[schemars(range(min = 0.0, max = 1.0))]
        offset: f32,
    },
    #[schemars(
        description = "Positive level follower. Times in seconds. Wire its output to a filter cutoff, mix modulation or gain multiplier."
    )]
    Follower {
        input: Id,
        #[serde(default = "attack")]
        #[schemars(range(min = 0.0001, max = 2.0))]
        attack: f32,
        #[serde(default = "quarter")]
        #[schemars(range(min = 0.0001, max = 5.0))]
        release: f32,
    },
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
        description = "FX: morph, motion, tone, resonance and width only. Instruments also have gate, velocity, key (octaves from MIDI 60), random (held ±1) and raw performance: wheel CC1, pressure, brightness CC74, expression CC11 (0..1) and bend (-1..+1). Normal pitch, tone and gain response still applies. Try wheel → pulse.fill."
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
    #[schemars(
        description = "Instrument only. Repeating 0..<1 ramp: cycles per span of song quarters (song), quarters since each key (note), or actual measures (bar). Offset in cycles. Follows ramps. Wire one phase to both lane.phase and pulse.phase. cycles:1 span:2 gives eight sixteenths with a length-8 lane."
    )]
    Phase {
        #[serde(default)]
        sync: PhaseSync,
        #[serde(default = "single")]
        #[schemars(range(min = 1, max = 32))]
        cycles: u8,
        #[serde(default = "single")]
        #[schemars(range(min = 1, max = 32))]
        span: u8,
        #[serde(default)]
        #[schemars(range(min = 0.0, max = 1.0))]
        offset: f32,
    },
    #[schemars(
        description = "Instrument only. Read the first length entries from eight values (-48..48) per cycle of wrapped phase. Hold or slide into the next step, including wrap. Optional shift cable adds rounded steps before lookup. Use semitones for osc.pitch, 0..1 for accents or timbre."
    )]
    Lane {
        #[schemars(range(min = 1))]
        phase: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 1))]
        shift: Option<Id>,
        #[serde(default)]
        mode: LaneMode,
        #[serde(default = "eight")]
        #[schemars(range(min = 1, max = 8))]
        length: u8,
        #[schemars(inner(range(min = -48.0, max = 48.0)))]
        values: [f32; 8],
    },
    #[schemars(
        description = "Instrument only. Evenly space hits (0..steps) over steps per wrapped phase cycle. Rotate right by 0..steps-1. Output 1 for width of a hit, else 0; stops on key-up. At each step entry, sample fill (-1..1) to move from base hits toward silence or all steps. Feed envelope.gate or hold.clock."
    )]
    Pulse {
        #[schemars(range(min = 1))]
        phase: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 1))]
        fill: Option<Id>,
        #[serde(default = "eight")]
        #[schemars(range(min = 1, max = 32))]
        steps: u8,
        #[serde(default = "single")]
        #[schemars(range(min = 0, max = 32))]
        hits: u8,
        #[serde(default)]
        #[schemars(range(min = 0, max = 31))]
        rotate: u8,
        #[serde(default = "half")]
        #[schemars(range(min = 0.05, max = 0.95))]
        width: f32,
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
            Self::Pulse { phase, fill, .. } => vec![cable("phase", phase), cv("fill", fill)],
            Self::Lane { phase, shift, .. } => vec![cable("phase", phase), cv("shift", shift)],
            Self::Envelope { gate, .. } => vec![cv("gate", gate)],
            Self::Scale { input, .. }
            | Self::Follower { input, .. }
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
            | Self::Phase { .. }
            | Self::Input { .. }
            | Self::Beat { .. }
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
            Self::Beat { beats, offset, .. } => {
                check("beats", beats, 0.0625, 64.)?;
                check("offset", offset, 0., 1.)?;
            }
            Self::Follower {
                attack, release, ..
            } => {
                check("attack", attack, 0.0001, 2.)?;
                check("release", release, 0.0001, 5.)?;
            }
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
            Self::Phase {
                cycles,
                span,
                offset,
                ..
            } => {
                check("cycles", cycles.into(), 1., 32.)?;
                check("span", span.into(), 1., 32.)?;
                check("offset", offset, 0., 1.)?;
            }
            Self::Pulse {
                steps,
                hits,
                rotate,
                width,
                ..
            } => {
                check("steps", steps.into(), 1., 32.)?;
                check("hits", hits.into(), 0., steps.into())?;
                check("rotate", rotate.into(), 0., (steps - 1).into())?;
                check("width", width, 0.05, 0.95)?;
            }
            Self::Steps { values, .. } | Self::Lane { values, .. } => {
                if let Self::Steps { hz, .. } = self {
                    check("hz", hz, 0.01, 200.)?;
                }
                if let Self::Lane { length, .. } = self {
                    check("length", length.into(), 1., 8.)?;
                }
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
            | Self::Input { .. }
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
        self.schedule(false).map(|_| ())
    }

    pub fn validate_effect(&self) -> Result<()> {
        self.schedule(true).map(|_| ())
    }

    pub fn has_inputs(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| matches!(n.unit, Unit::Input { .. }))
    }

    pub fn node(&self, id: Id) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub(crate) fn schedule(&self, effect: bool) -> Result<Vec<Node>> {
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
            if !effect && matches!(n.unit, Unit::Input { .. } | Unit::Beat { .. }) {
                bail!(
                    "Grid node {}: track inputs and Beat require fx_graph, not the instrument graph",
                    n.id
                );
            }
            if effect
                && matches!(
                    n.unit,
                    Unit::Phase { .. }
                        | Unit::Lane { .. }
                        | Unit::Pulse { .. }
                        | Unit::Control {
                            source: Source::Key
                                | Source::Gate
                                | Source::Velocity
                                | Source::Random
                                | Source::Wheel
                                | Source::Pressure
                                | Source::Brightness
                                | Source::Expression
                                | Source::Bend
                        }
                )
            {
                bail!(
                    "Grid FX node {}: note controls and rhythm modules are per voice. Use Beat, a track macro or Follower instead",
                    n.id
                );
            }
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
        if effect {
            self.check_audio_paths(&order)?;
        }
        Ok(order)
    }

    fn check_audio_paths(&self, order: &[Node]) -> Result<()> {
        use Unit::*;
        let mut audio = Vec::with_capacity(order.len());
        for node in order {
            let carries = match node.unit {
                Input { .. } => true,
                Filter { input, .. }
                | Shape { input, .. }
                | Resonate { input, .. }
                | Slew { input, .. }
                | Scale {
                    input, bias: 0., ..
                } => audio.contains(&input),
                Multiply { a, b } => audio.contains(&a) || audio.contains(&b),
                Mix { a, b, .. } | Add { a, b } => audio.contains(&a) && audio.contains(&b),
                _ => false,
            };
            if carries {
                audio.push(node.id);
            }
        }
        for (side, id) in [("left", Some(self.left)), ("right", self.right)] {
            if let Some(id) = id {
                ensure!(
                    audio.contains(&id),
                    "Grid FX {side} output {id}: route track Input through the audio path. Both Add/Mix signals need input; keep Scale bias at zero or use Multiply for modulation"
                );
            }
        }
        Ok(())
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
