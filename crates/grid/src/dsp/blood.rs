use super::*;
use cadence_grid_blood::{Frame, Kernel, Op as Code, supported};
use std::{ffi::OsStr, io::Write, sync::OnceLock};

#[cfg(test)]
mod tests;

fn encode(op: &Op) -> Code {
    let code = |kind, mode, inputs: [usize; 3]| Code {
        kind,
        mode,
        a: inputs[0] as u8,
        b: inputs[1] as u8,
        c: inputs[2] as u8,
        ..Default::default()
    };
    let with = |code: Code, params: &[f32]| {
        let mut p = [0.; 8];
        p[..params.len()].copy_from_slice(params);
        Code { p, ..code }
    };
    match *op {
        Op::Input(side) => code(1, side as u8, [0; 3]),
        Op::Beat(wave, rate, offset) => Code {
            rate,
            ..with(code(2, wave as u8, [0; 3]), &[offset])
        },
        Op::Follower(a, attack, release) => with(code(3, 0, [a, 0, 0]), &[attack, release]),
        Op::Osc(wave, ratio, pitch, phase, index, width) => with(
            code(4, wave as u8, [pitch, phase, 0]),
            &[ratio, index, width],
        ),
        Op::Noise(color, _) => code(5, color as u8, [0; 3]),
        Op::Lfo(wave, rate, offset) => Code {
            rate,
            ..with(code(6, wave as u8, [0; 3]), &[offset])
        },
        Op::Control(source) => code(7, source as u8, [0; 3]),
        Op::Envelope(attack, decay, sustain, release, gate) => {
            with(code(8, 0, [gate, 0, 0]), &[attack, decay, sustain, release])
        }
        Op::Steps(rate, p) => Code {
            rate,
            p,
            ..code(9, 0, [0; 3])
        },
        Op::Phase(sync, rate, offset) => Code {
            rate,
            ..with(code(10, sync as u8, [0; 3]), &[offset])
        },
        Op::Lane(phase, shift, mode, length, p) => Code {
            length,
            p,
            ..code(11, mode as u8, [phase, shift, 0])
        },
        Op::Pulse(phase, fill, length, hits, rotate, width) => Code {
            length,
            hits,
            rotate,
            ..with(code(12, 0, [phase, fill, 0]), &[width])
        },
        Op::Constant(value) => with(code(13, 0, [0; 3]), &[value]),
        Op::Scale(a, gain, bias) => with(code(14, 0, [a, 0, 0]), &[gain, bias]),
        Op::Add(a, b) => code(15, 0, [a, b, 0]),
        Op::Multiply(a, b) => code(16, 0, [a, b, 0]),
        Op::Mix(a, b, balance, modulation, depth) => {
            with(code(17, 0, [a, b, modulation]), &[balance, depth])
        }
        Op::Filter(a, mode, frequency, damping, cutoff, octaves, c) => with(
            code(18, mode as u8, [a, cutoff, 0]),
            &[frequency, damping, octaves, c.a, c.b, c.c],
        ),
        Op::Shape(a, mode, amount) => with(code(19, mode as u8, [a, 0, 0]), &[amount]),
        Op::Resonate(a, ratio, radius, injection) => {
            with(code(20, 0, [a, 0, 0]), &[ratio, radius, injection])
        }
        Op::Hold(a, clock) => code(21, 0, [a, clock, 0]),
        Op::Slew(a, amount) => with(code(22, 0, [a, 0, 0]), &[amount]),
    }
}

fn choose(request: Option<&OsStr>, supported: bool) -> (bool, &'static str) {
    let request = request.unwrap_or_default();
    if request.eq_ignore_ascii_case("rust") {
        (false, "Rust (CADENCE_GRID_DSP)")
    } else if !request.is_empty() && !request.eq_ignore_ascii_case("blood") {
        (false, "Rust (CADENCE_GRID_DSP must be blood or rust)")
    } else if !supported {
        (false, "Rust (Blood needs an x86-64-v3 CPU)")
    } else {
        (true, "Blood")
    }
}

/// Decided once, while the first program is compiled off the audio thread. Playback only looks
/// at whether its program has a kernel.
pub(super) fn selected() -> bool {
    static BLOOD: OnceLock<bool> = OnceLock::new();
    *BLOOD.get_or_init(|| {
        let request = std::env::var_os("CADENCE_GRID_DSP");
        let (blood, name) = choose(request.as_deref(), supported());
        let _ = writeln!(std::io::stderr(), "Cadence Grid DSP: {name}");
        blood
    })
}

pub(super) fn kernel(ops: &[Op]) -> Option<Kernel> {
    if !selected() {
        return None;
    }
    Kernel::new(ops.iter().map(encode).collect())
}

impl VoiceState {
    pub(super) fn run_blood(
        &mut self,
        program: &Program,
        gate: bool,
        step: f32,
        controls: Controls,
        input: [f32; 2],
        at: &Performance,
    ) -> bool {
        let Some(kernel) = &program.kernel else {
            return false;
        };
        let frame = Frame {
            song: at.song,
            note: at.note,
            bar: at.bar,
            step,
            velocity: self.velocity,
            key: self.key,
            random: self.random,
            input,
            morph: controls.morph,
            motion: controls.motion,
            tone: controls.tone,
            resonance: controls.resonance,
            width: controls.width,
            bend: at.bend,
            wheel: at.wheel,
            pressure: at.pressure,
            brightness: at.brightness,
            expression: at.expression,
            gate: gate.into(),
        };
        kernel.tick(&mut self.cells, &mut self.gates, &frame, &mut self.bus)
    }
}
