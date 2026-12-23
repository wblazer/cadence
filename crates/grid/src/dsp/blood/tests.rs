use super::*;
use crate::{Node, effect_presets, presets};
use cadence_grid_blood::{BUS, refused};

struct Dice(u32);

impl Dice {
    fn next(&mut self) -> u32 {
        white(&mut self.0);
        self.0 >> 3
    }

    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        match self.next() % 16 {
            0 => low,
            1 => high,
            _ => low + (high - low) * (self.next() % 65536) as f32 / 65535.,
        }
    }

    fn seconds(&mut self, low: f32, high: f32) -> f32 {
        low.max(0.0001) * (high / low.max(0.0001)).powf(self.range(0., 1.))
    }

    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }

    fn unit(&mut self, kind: usize, i: usize, effect: bool) -> Unit {
        let a = self.below(i.max(1)) as Id + 1;
        let b = self.below(i.max(1)) as Id + 1;
        let cv = (self.next() & 1 == 0).then(|| self.below(i.max(1)) as Id + 1);
        let cv = cv.filter(|_| i > 0);
        let values = std::array::from_fn(|_| self.range(-48., 48.));
        match kind {
            0 if effect => Unit::Input {
                channel: self.pick(Channel::ALL),
            },
            1 if effect => Unit::Beat {
                wave: self.pick(Wave::ALL),
                beats: self.seconds(0.0625, 64.),
                offset: self.range(0., 1.),
            },
            2 => Unit::Osc {
                wave: self.pick(Wave::ALL),
                ratio: self.seconds(0.0625, 32.),
                detune: self.range(-100., 100.),
                pitch: cv,
                phase: (i > 0 && self.next() & 1 == 0).then_some(b),
                index: self.range(-4., 4.),
                width: self.range(0.05, 0.95),
            },
            3 => Unit::Noise {
                color: self.pick(NoiseColor::ALL),
            },
            4 => Unit::Lfo {
                wave: self.pick(Wave::ALL),
                hz: self.seconds(0.01, 200.),
                offset: self.range(0., 1.),
            },
            5 => Unit::Control {
                source: if effect {
                    self.pick(&Source::ALL[4..9])
                } else {
                    self.pick(Source::ALL)
                },
            },
            6 => Unit::Envelope {
                attack: self.seconds(0., 0.05),
                decay: self.seconds(0., 0.2),
                sustain: self.range(0., 1.),
                release: self.seconds(0., 0.2),
                gate: cv,
            },
            7 => Unit::Steps {
                hz: self.seconds(0.01, 200.),
                values,
            },
            8 if !effect => Unit::Phase {
                sync: self.pick(PhaseSync::ALL),
                cycles: self.below(32) as u8 + 1,
                span: self.below(32) as u8 + 1,
                offset: self.range(0., 1.),
            },
            _ if i == 0 => Unit::Constant {
                value: self.range(-64., 64.),
            },
            9 => Unit::Follower {
                input: a,
                attack: self.seconds(0.0001, 2.),
                release: self.seconds(0.0001, 5.),
            },
            10 if !effect => Unit::Lane {
                phase: a,
                shift: cv,
                mode: self.pick(LaneMode::ALL),
                length: self.below(8) as u8 + 1,
                values,
            },
            11 if !effect => {
                let steps = self.below(32) as u8 + 1;
                Unit::Pulse {
                    phase: a,
                    fill: cv,
                    steps,
                    hits: self.below(usize::from(steps) + 1) as u8,
                    rotate: self.below(steps.into()) as u8,
                    width: self.range(0.05, 0.95),
                }
            }
            12 => Unit::Scale {
                input: a,
                gain: self.range(-64., 64.),
                bias: self.range(-64., 64.),
            },
            13 => Unit::Add { a, b },
            14 => Unit::Multiply { a, b },
            15 => Unit::Mix {
                a,
                b,
                balance: self.range(0., 1.),
                modulation: cv,
                depth: self.range(-2., 2.),
            },
            16 => Unit::Filter {
                input: a,
                mode: self.pick(FilterMode::ALL),
                hz: self.seconds(10., 24000.),
                resonance: self.range(0., 1.),
                cutoff: cv,
                octaves: self.range(-10., 10.),
            },
            17 => Unit::Shape {
                input: a,
                mode: self.pick(ShapeMode::ALL),
                drive: self.seconds(0.1, 16.),
            },
            18 => Unit::Resonate {
                input: a,
                ratio: self.seconds(0.0625, 32.),
                decay: self.seconds(0.005, 12.),
            },
            19 => Unit::Hold { input: a, clock: b },
            20 => Unit::Slew {
                input: a,
                seconds: self.seconds(0.00001, 10.),
            },
            _ => Unit::Constant {
                value: self.range(-64., 64.),
            },
        }
    }

    fn program(&mut self, effect: bool) -> Program {
        let n = self.below(MAX_NODES - 2) + 1;
        let mut nodes: Vec<_> = (0..n)
            .map(|i| {
                let kind = self.below(22);
                Node {
                    id: i as Id + 1,
                    unit: self.unit(kind, i, effect),
                }
            })
            .collect();
        let mut add = |unit| {
            let id = nodes.len() as Id + 1;
            nodes.push(Node { id, unit });
            id
        };
        let last = n as Id;
        let other = self.below(n) as Id + 1;
        let (left, right) = if effect {
            let input = add(Unit::Input {
                channel: Channel::Right,
            });
            (add(Unit::Multiply { a: last, b: input }), None)
        } else {
            (last, Some(other))
        };
        let graph = Graph {
            name: "Parity".into(),
            nodes,
            left,
            right,
        };
        let rate = self.pick(&[8000., 44100., 48000., 96000., 192000., 384000.]);
        Program::build(&graph, rate, effect).unwrap()
    }
}

fn bits(v: &VoiceState) -> (Vec<u32>, Vec<[u64; 5]>, Vec<[bool; 2]>) {
    (
        v.bus.map(f32::to_bits).to_vec(),
        v.cells
            .iter()
            .map(|m| {
                [
                    m.phase.to_bits(),
                    m.x.to_bits().into(),
                    m.y.to_bits().into(),
                    m.z.to_bits().into(),
                    m.rng.into(),
                ]
            })
            .collect(),
        v.gates.iter().map(|g| [g.high, g.rising]).collect(),
    )
}

fn compare(program: &Program, dice: &mut Dice, frames: usize, seen: &mut [u64; 22]) {
    let mut rust = VoiceState::new(
        program,
        dice.range(0., 127.),
        dice.range(0., 1.),
        dice.next(),
    );
    let mut blood = rust;
    let mut controls = Controls::default();
    let mut at = Performance::default();
    let mut gate = true;
    let mut bend = 1.;
    let mut slope = 0.;
    for op in &program.ops {
        seen[usize::from(encode(op).kind) - 1] += frames as u64;
    }
    for i in 0..frames {
        if i % 61 == 0 {
            gate = !dice.next().is_multiple_of(5);
            bend = dice.pick(&[0., 0.5, 1., 1.01, 2., 64.]);
            slope = f64::from(dice.range(0., 0.02));
            let wild = dice.pick(&[0.3, 0.8, 1.5, -1., f32::NAN, f32::INFINITY]);
            controls = Controls {
                morph: dice.range(0., 1.),
                motion: wild,
                tone: dice.range(0., 1.),
                resonance: dice.range(0., 1.),
                width: dice.range(0., 1.),
            };
            at.wheel = dice.next() as u8;
            at.pressure = dice.next() as u8;
            at.brightness = dice.next() as u8;
            at.expression = dice.next() as u8;
            at.bend = dice.next() as i16;
            if dice.next().is_multiple_of(7) {
                at.song = f64::from(dice.range(0., 1_000_000.));
                at.bar = f64::from(dice.range(0., 4.));
            }
        }
        at.song += slope;
        at.note += slope;
        at.bar = (at.bar + slope / 4.).fract();
        let input = [dice.range(-2., 2.), dice.range(-2., 2.)];
        let step = rust.step * bend;
        rust.run_rust(program, gate, step, controls, input, &at);
        assert!(blood.run_blood(program, gate, step, controls, input, &at));
        if bits(&rust) != bits(&blood) {
            let bad = (0..program.ops.len())
                .find(|&i| rust.bus[i + 1].to_bits() != blood.bus[i + 1].to_bits());
            panic!(
                "frame {i}, node {bad:?} {:?}: {:?} != {:?}\n{:?}",
                bad.map(|i| &program.ops[i]),
                bad.map(|i| rust.bus[i + 1]),
                bad.map(|i| blood.bus[i + 1]),
                program.ops
            );
        }
    }
}

#[test]
fn random_graphs_match_rust_bit_for_bit() {
    let rounds = std::env::var("CADENCE_PARITY_ROUNDS").map_or(400, |n| n.parse().unwrap());
    let mut dice = Dice(0x51ed270b);
    let mut seen = [0; 22];
    for i in 0..rounds {
        let program = dice.program(i % 3 == 0);
        compare(&program, &mut dice, 1024, &mut seen);
    }
    println!("{rounds} graphs, node-frames per op: {seen:?}");
    assert!(seen.iter().all(|&n| n > 0), "every op must run: {seen:?}");
    assert_eq!(refused(), 0);
}

#[test]
fn factory_devices_match_rust_bit_for_bit() {
    let mut dice = Dice(77);
    let mut seen = [0; 22];
    for (graphs, effect) in [(presets(), false), (effect_presets(), true)] {
        for (_, graph) in graphs {
            for rate in [44100., 48000., 96000.] {
                let program = Program::build(&graph, rate, effect).unwrap();
                compare(&program, &mut dice, 24000, &mut seen);
            }
        }
    }
}

#[test]
fn blocks_match_single_frames() {
    let mut dice = Dice(9);
    for i in 0..40 {
        let program = dice.program(i % 2 == 0);
        let kernel = program.kernel.as_ref().unwrap();
        let one = VoiceState::new(&program, 60., 0.8, i);
        let frames: Vec<_> = (0..256)
            .map(|i| Frame {
                song: i as f64 / 100.,
                step: one.step,
                input: [dice.range(-1., 1.), dice.range(-1., 1.)],
                gate: u8::from(i < 200),
                ..Default::default()
            })
            .collect();
        let (mut a, mut b) = (one, one);
        let mut whole = vec![[0.; BUS]; frames.len()];
        assert!(kernel.run(&mut a.cells, &mut a.gates, &frames, &mut whole));
        for (frame, want) in frames.chunks(1).zip(&whole) {
            let mut bus = [[0.; BUS]];
            assert!(kernel.run(&mut b.cells, &mut b.gates, frame, &mut bus));
            assert_eq!(bus[0].map(f32::to_bits), want.map(f32::to_bits));
        }
        assert_eq!(bits(&a).1, bits(&b).1);
    }
}

#[test]
fn the_environment_can_only_opt_out() {
    let pick = |v: &str, supported| choose(Some(v.as_ref()), supported).0;
    assert!(choose(None, true).0 && pick("", true) && pick("blood", true) && pick("Blood", true));
    assert!(!pick("rust", true) && !pick("RUST", true) && !pick("off", true));
    assert!(!choose(None, false).0 && !pick("blood", false));
}

#[test]
fn a_program_without_a_kernel_plays_through_rust() {
    let mut program = Dice(4).program(false);
    let mut blood = VoiceState::new(&program, 60., 0.8, 3);
    let mut rust = blood;
    let play = |v: &mut VoiceState, p: &Program| -> Vec<_> {
        (0..512)
            .map(|_| v.tick(p, true, 1., Controls::default()).map(f32::to_bits))
            .collect()
    };
    let want = play(&mut blood, &program);
    program.kernel = None;
    assert_eq!(play(&mut rust, &program), want);
}

#[test]
fn kernel_refuses_malformed_programs() {
    let add = Code {
        kind: 15,
        ..Default::default()
    };
    let accepts = |ops: &[Code]| Kernel::new(ops.into()).is_some();
    assert!(accepts(&[add]));
    assert!(accepts(&[add; 32]));
    assert!(!accepts(&[]));
    assert!(!accepts(&[add; 33]));
    for bad in [
        Code { kind: 0, ..add },
        Code { kind: 23, ..add },
        Code { a: 1, ..add },
        Code { c: 200, ..add },
        Code {
            kind: 7,
            mode: 14,
            ..add
        },
        Code {
            kind: 11,
            length: 9,
            ..add
        },
        Code {
            kind: 12,
            length: 4,
            hits: 5,
            ..add
        },
        Code {
            kind: 12,
            length: 4,
            rotate: 4,
            ..add
        },
        Code { kind: 12, ..add },
    ] {
        assert!(!accepts(&[bad]), "{bad:?}");
    }
}

#[test]
#[ignore = "release timing study"]
fn kernel_cost() {
    const N: usize = 256;
    for (graphs, effect) in [(presets(), false), (effect_presets(), true)] {
        for (name, graph) in graphs {
            let program = Program::build(&graph, 48000., effect).unwrap();
            let kernel = program.kernel.as_ref().unwrap();
            let start = VoiceState::new(&program, 60., 0.8, 3);
            let at = Performance::default();
            let step = start.step;
            let mut times = [const { Vec::new() }; 3];
            let mut frames = [Frame::default(); N];
            for frame in &mut frames {
                *frame = Frame {
                    step,
                    gate: 1,
                    velocity: 0.8,
                    ..Default::default()
                };
            }
            let mut buses = [[0.; BUS]; N];
            for _ in 0..400 {
                let [mut a, mut b, mut c] = [start; 3];
                let input = [0.1; 2];
                let clock = std::time::Instant::now();
                for _ in 0..N {
                    a.run_rust(&program, true, step, Controls::default(), input, &at);
                    std::hint::black_box(&a);
                }
                times[0].push(clock.elapsed().as_nanos());
                let clock = std::time::Instant::now();
                for _ in 0..N {
                    b.run_blood(&program, true, step, Controls::default(), input, &at);
                    std::hint::black_box(&b);
                }
                times[1].push(clock.elapsed().as_nanos());
                let clock = std::time::Instant::now();
                kernel.run(&mut c.cells, &mut c.gates, &frames, &mut buses);
                std::hint::black_box(&buses);
                times[2].push(clock.elapsed().as_nanos());
            }
            let [rust, blood, block] = times.map(|mut t| {
                t.sort_unstable();
                t[t.len() / 2] as f64 / N as f64
            });
            println!(
                "{name}: {} modules · ns per frame: Rust {rust:.1} · Blood {blood:.1} · Blood in 256-frame blocks {block:.1}",
                program.ops.len()
            );
        }
    }
}
