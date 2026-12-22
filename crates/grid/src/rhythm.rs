use crate::{LaneMode, PhaseSync};

#[derive(Clone, Copy, Debug)]
pub struct Performance {
    pub song: f64,
    pub note: f64,
    pub bar: f64,
    pub wheel: u8,
    pub pressure: u8,
    pub brightness: u8,
    pub expression: u8,
    pub bend: i16,
}

impl Default for Performance {
    fn default() -> Self {
        Self {
            song: 0.,
            note: 0.,
            bar: 0.,
            wheel: 0,
            pressure: 0,
            brightness: 64,
            expression: 127,
            bend: 0,
        }
    }
}

impl Performance {
    pub(crate) fn phase(&self, sync: PhaseSync, rate: f64, offset: f32) -> f32 {
        let position = match sync {
            PhaseSync::Song => self.song,
            PhaseSync::Note => self.note,
            PhaseSync::Bar => self.bar,
        };
        let cycles = position * rate + f64::from(offset);
        ((cycles - cycles.floor()) as f32).min(1.0_f32.next_down())
    }
}

pub(crate) fn lane(phase: f32, shift: f32, values: &[f32], mode: LaneMode) -> f32 {
    let n = values.len();
    let position = (phase - phase.floor()) * n as f32;
    let i = (position as i32 + shift.round() as i32).rem_euclid(n as i32) as usize;
    match mode {
        LaneMode::Hold => values[i],
        LaneMode::Slide => values[i] + position.fract() * (values[(i + 1) % n] - values[i]),
    }
}

pub fn pulse_hit(index: u8, steps: u8, hits: u8, rotate: u8) -> bool {
    if steps == 0 {
        return false;
    }
    let steps = u16::from(steps);
    let i = u16::from(index) + steps - u16::from(rotate) % steps;
    let hits = u16::from(hits);
    (i % steps) * hits % steps < hits
}
