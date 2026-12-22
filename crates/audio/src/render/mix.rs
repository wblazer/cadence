use super::{Frame, SILENCE, Strip, Track, add, peak};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone)]
pub(crate) struct Peaks(Arc<[AtomicU64]>);

impl Peaks {
    fn store(&self, i: usize, [l, r]: Frame) {
        self.0[i].store(
            u64::from(l.to_bits()) | (u64::from(r.to_bits()) << 32),
            Ordering::Relaxed,
        );
    }

    pub fn read(&self) -> Vec<Frame> {
        self.0
            .iter()
            .map(|v| {
                let pair = v.load(Ordering::Relaxed);
                [
                    f32::from_bits(pair as u32),
                    f32::from_bits((pair >> 32) as u32),
                ]
            })
            .collect()
    }
}

#[derive(Default)]
struct Bus {
    input: Frame,
    running: bool,
    continuous: bool,
    fed: bool,
}

pub(super) struct Mix {
    buses: Vec<Bus>,
    pub active: Vec<usize>,
    pub peaks: Peaks,
}

fn continuous(track: &Track) -> bool {
    !track.inserts.is_empty()
        || track.patch.fx_graph.is_some()
        || !track.automation.is_empty()
        || (!track.muted && track.plugins.iter().any(|s| !s.bypass))
}

impl Mix {
    pub fn new(tracks: &[Track]) -> Self {
        let mut active = Vec::with_capacity(tracks.len());
        let buses = tracks
            .iter()
            .enumerate()
            .map(|(i, track)| {
                let continuous = continuous(track);
                if continuous {
                    active.push(i);
                }
                Bus {
                    running: continuous,
                    continuous,
                    ..Bus::default()
                }
            })
            .collect();
        let peaks = Peaks((0..tracks.len()).map(|_| AtomicU64::new(0)).collect());
        Self {
            buses,
            active,
            peaks,
        }
    }

    pub fn activate(&mut self, i: usize) {
        if !self.buses[i].running {
            self.buses[i].running = true;
            let pos = self.active.partition_point(|&index| index < i);
            self.active.insert(pos, i);
        }
    }

    pub fn add(&mut self, i: usize, frame: Frame) {
        self.activate(i);
        self.buses[i].fed = true;
        add(&mut self.buses[i].input, frame, 1.);
    }

    pub fn process_inputs(&mut self, mut process: impl FnMut(usize, &mut Frame) -> bool) {
        for &i in &self.active {
            let bus = &mut self.buses[i];
            bus.fed |= process(i, &mut bus.input);
        }
    }

    pub fn process(
        &mut self,
        strips: &mut [Strip],
        beat: f64,
        smooth: f32,
        decay: f32,
    ) -> (Frame, Frame, Frame) {
        let (mut main, mut delay, mut reverb) = (SILENCE, SILENCE, SILENCE);
        self.active.retain(|&i| {
            let bus = &mut self.buses[i];
            let strip = &mut strips[i];
            let input = std::mem::take(&mut bus.input);
            let out = strip.process(input, beat, smooth, decay);
            add(&mut main, out, 1.);
            add(&mut delay, out, strip.params.delay);
            add(&mut reverb, out, strip.params.reverb);
            bus.running = bus.continuous || bus.fed || peak(strip.meter) > 0.0001;
            bus.fed = false;
            if !bus.running {
                strip.params = strip.target;
                strip.meter = SILENCE;
                self.peaks.store(i, SILENCE);
            }
            bus.running
        });
        (main, delay, reverb)
    }

    pub fn publish(&self, strips: &[Strip]) {
        for &i in &self.active {
            self.peaks.store(i, strips[i].meter);
        }
    }
}
