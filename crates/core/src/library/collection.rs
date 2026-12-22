use crate::{Instrument, Instrument::*, Modulation, Patch, Source, Target};
use cadence_grid::{
    Channel, FilterMode, FilterMode::*, Graph, Id, Node, NoiseColor::*, ShapeMode, ShapeMode::*,
    Source as Control, Unit, Wave, Wave::*,
};
use std::sync::Arc;

mod electric;
mod objects;
mod stage;

pub(super) fn presets() -> impl Iterator<Item = (String, Patch)> {
    [
        ("Thumb Harp", stage::harp as fn(Board) -> Patch),
        ("Fret Spark", stage::fret),
        ("Koto Bend", stage::koto),
        ("Pin Clav", stage::clav),
        ("Reel House", stage::reel),
        ("Calliope", stage::pipes),
        ("Cor Anglais", stage::reed),
        ("Clay Pipe", stage::clay),
        ("Tin Mute", stage::mute),
        ("Kickback", electric::slap),
        ("Turbine", electric::acid),
        ("Ripsaw", electric::rip),
        ("Black Ice", electric::ice),
        ("Bullwhip", electric::whip),
        ("Bit Skater", electric::skate),
        ("Arc Light", electric::arc),
        ("Brocade", electric::brocade),
        ("Flare Stack", electric::flare),
        ("Starboard", objects::stars),
        ("Cinder Bow", objects::bow),
        ("Rewind", objects::rewind),
        ("Vapor Hall", objects::hall),
        ("Tea Bowl", objects::bowl),
        ("Gourd", objects::gourd),
        ("Seed Rain", objects::seeds),
        ("Rock Pool", objects::pool),
        ("Key Relay", objects::relay),
    ]
    .into_iter()
    .map(|(name, make)| (name.into(), make(Board::new(name))))
}

fn route(source: Source, target: Target, amount: f32) -> Modulation {
    Modulation {
        source,
        target,
        amount,
    }
}

struct Board(Graph);

impl Board {
    fn new(name: &str) -> Self {
        Self(Graph {
            name: name.into(),
            nodes: vec![],
            left: 0,
            right: None,
        })
    }

    fn add(&mut self, unit: Unit) -> Id {
        let id = self.0.nodes.len() as Id + 1;
        self.0.nodes.push(Node { id, unit });
        id
    }

    fn control(&mut self, source: Control) -> Id {
        self.add(Unit::Control { source })
    }

    fn env(&mut self, attack: f32, decay: f32, sustain: f32) -> Id {
        self.add(Unit::Envelope {
            attack,
            decay,
            sustain,
            release: decay,
            gate: None,
        })
    }

    fn lfo(&mut self, hz: f32, offset: f32) -> Id {
        self.add(Unit::Lfo {
            wave: Sine,
            hz,
            offset,
        })
    }

    fn scale(&mut self, input: Id, gain: f32, bias: f32) -> Id {
        self.add(Unit::Scale { input, gain, bias })
    }

    fn sum(&mut self, a: Id, b: Id) -> Id {
        self.add(Unit::Add { a, b })
    }

    fn mul(&mut self, a: Id, b: Id) -> Id {
        self.add(Unit::Multiply { a, b })
    }

    fn mix(&mut self, a: Id, b: Id, balance: f32) -> Id {
        self.add(Unit::Mix {
            a,
            b,
            balance,
            modulation: None,
            depth: 0.,
        })
    }

    fn fade(&mut self, a: Id, b: Id, balance: f32, modulation: Id, depth: f32) -> Id {
        self.add(Unit::Mix {
            a,
            b,
            balance,
            modulation: Some(modulation),
            depth,
        })
    }

    fn osc(&mut self, wave: Wave, ratio: f32) -> Id {
        self.add(Unit::Osc {
            wave,
            ratio,
            detune: 0.,
            pitch: None,
            phase: None,
            index: 0.,
            width: 0.5,
        })
    }

    fn bend(&mut self, wave: Wave, ratio: f32, pitch: Id) -> Id {
        self.add(Unit::Osc {
            wave,
            ratio,
            detune: 0.,
            pitch: Some(pitch),
            phase: None,
            index: 0.,
            width: 0.5,
        })
    }

    fn pm(&mut self, ratio: f32, pitch: Option<Id>, phase: Id, index: f32) -> Id {
        self.add(Unit::Osc {
            wave: Sine,
            ratio,
            detune: 0.,
            pitch,
            phase: Some(phase),
            index,
            width: 0.5,
        })
    }

    fn shape(&mut self, input: Id, mode: ShapeMode, drive: f32) -> Id {
        self.add(Unit::Shape { input, mode, drive })
    }

    fn filter(
        &mut self,
        input: Id,
        mode: FilterMode,
        hz: f32,
        resonance: f32,
        cutoff: Option<Id>,
        octaves: f32,
    ) -> Id {
        self.add(Unit::Filter {
            input,
            mode,
            hz,
            resonance,
            cutoff,
            octaves,
        })
    }

    fn vibrato(&mut self, hz: f32, delay: f32, depth: f32) -> Id {
        let lfo = self.lfo(hz, 0.);
        let rise = self.env(delay, 0.26, 0.92);
        let motion = self.control(Control::Motion);
        let range = self.mul(rise, motion);
        let wobble = self.mul(lfo, range);
        self.scale(wobble, depth, 0.)
    }

    fn voice(mut self, out: Id, instrument: Instrument, color: [f32; 3], env: [f32; 4]) -> Patch {
        self.0.left = out;
        let [tone, morph, motion] = color;
        let [attack, decay, sustain, release] = env;
        Patch {
            instrument,
            graph: Some(Arc::new(self.0)),
            tone,
            morph,
            motion,
            attack,
            decay,
            sustain,
            release,
            ..Patch::default()
        }
    }
}

fn effect(name: &str, build: impl FnOnce(&mut Board, [Id; 2]) -> [Id; 2]) -> Option<Arc<Graph>> {
    let mut b = Board::new(name);
    let inputs = [Channel::Left, Channel::Right].map(|channel| b.add(Unit::Input { channel }));
    let [left, right] = build(&mut b, inputs);
    b.0.left = left;
    b.0.right = Some(right);
    Some(Arc::new(b.0))
}

#[test]
fn collection_loads_by_name_with_live_editable_graphs() {
    let library = crate::library::presets();
    let project = crate::Project::blank("Audition");
    for (name, patch) in presets() {
        let edit = crate::Edit::Preset {
            track: project.tracks[0].id,
            name: name.to_lowercase(),
        };
        let take = project.apply(&[edit], project.next_id(), &library).unwrap();
        let loaded = &take.project.tracks[0].patch;
        assert_eq!(loaded, &patch, "{name}");
        let graph = loaded.graph.as_ref().unwrap();
        let program = cadence_grid::Program::compile(graph, 48000.).unwrap();
        assert_eq!(program.active_nodes(), graph.nodes.len(), "{name}");
        if let Some(fx) = &loaded.fx_graph {
            cadence_grid::Effect::compile(fx, 48000.).unwrap();
        }
        let bytes = serde_json::to_vec(loaded).unwrap();
        assert_eq!(
            serde_json::from_slice::<Patch>(&bytes).unwrap(),
            patch,
            "{name}"
        );
    }
}
