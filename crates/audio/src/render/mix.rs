use super::{Frame, SILENCE, Strip, Track, add, peak};
use cadence_core::Project;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

mod routes;
use routes::Route;

#[derive(Clone)]
pub(crate) struct Peaks(Arc<[AtomicU64]>, Arc<[AtomicU32]>);

impl Peaks {
    pub fn duck_gain(&self, i: usize) -> f32 {
        self.1
            .get(i)
            .map_or(1., |v| f32::from_bits(v.load(Ordering::Relaxed)))
    }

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
    parked: bool,
    input: Frame,
    routed: Frame,
    key: f32,
    rank: usize,
    running: bool,
    continuous: bool,
    fed: bool,
}

pub(super) struct Mix {
    buses: Vec<Bus>,
    routes: Vec<Route>,
    pub invalid: bool,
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
    pub fn new(project: &Project, sr: f32) -> Self {
        let tracks = &project.tracks;
        let sources = project.print_sources();
        let graph = project
            .has_routing()
            .then(|| project.mix_graph())
            .transpose();
        let invalid = graph.is_err();
        let graph = graph.ok().flatten();
        let mut active = Vec::with_capacity(tracks.len());
        let buses: Vec<_> = tracks
            .iter()
            .enumerate()
            .map(|(i, track)| {
                let parked = track.parked(&sources);
                let continuous = !parked
                    && (continuous(track)
                        || track.routing.duck.is_some()
                        || graph.as_ref().is_some_and(|g| g.receives(i)));
                if continuous {
                    active.push(i);
                }
                Bus {
                    parked,
                    rank: graph.as_ref().map_or(i, |g| g.nodes[i].rank),
                    running: continuous,
                    continuous,
                    ..Bus::default()
                }
            })
            .collect();
        let routes = graph.map_or_else(Vec::new, |graph| {
            active.sort_unstable_by_key(|&i| buses[i].rank);
            graph
                .nodes
                .into_iter()
                .enumerate()
                .map(|(i, node)| Route::new(node, tracks, i, sr))
                .collect()
        });
        let detectors = if tracks.iter().any(|t| t.routing.duck.is_some()) {
            tracks.len()
        } else {
            0
        };
        let peaks = Peaks(
            (0..tracks.len()).map(|_| AtomicU64::new(0)).collect(),
            (0..detectors)
                .map(|_| AtomicU32::new(1f32.to_bits()))
                .collect(),
        );
        Self {
            buses,
            routes,
            invalid,
            active,
            peaks,
        }
    }

    pub fn parked(&self, i: usize) -> bool {
        self.buses[i].parked
    }

    pub fn take_print(&mut self) -> Frame {
        std::mem::take(&mut self.buses[0].input)
    }

    pub fn enabled(&self, i: usize, track: &Track, solo: bool) -> bool {
        !self.invalid
            && self
                .routes
                .get(i)
                .map_or(!track.muted && (!solo || track.solo), |r| {
                    r.heard || r.local || r.feeds()
                })
    }

    pub fn local(&self, i: usize, track: &Track, solo: bool) -> bool {
        self.routes
            .get(i)
            .map_or(!track.muted && (!solo || track.solo), |r| r.local)
    }

    pub fn inherit(&mut self, j: usize, prev: &Self, i: usize) -> bool {
        match (self.routes.get_mut(j), prev.routes.get(i)) {
            (Some(a), Some(b)) => a.inherit(b),
            (None, None) => false,
            _ => true,
        }
    }

    pub fn reset(&mut self) {
        for &i in &self.active {
            if let Some(route) = self.routes.get_mut(i) {
                route.reset();
            }
        }
    }

    #[inline]
    pub fn activate(&mut self, i: usize) {
        if !self.buses[i].running && !self.buses[i].parked {
            self.buses[i].running = true;
            self.insert_active(i);
        }
    }

    fn insert_active(&mut self, i: usize) {
        let rank = self.buses[i].rank;
        let pos = self
            .active
            .partition_point(|&index| self.buses[index].rank < rank);
        self.active.insert(pos, i);
    }

    #[inline]
    pub fn add(&mut self, i: usize, frame: Frame) {
        self.activate(i);
        let bus = &mut self.buses[i];
        bus.fed = true;
        add(&mut bus.input, frame, 1.);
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
            let mut route = self.routes.get_mut(i);
            let input = route.as_ref().map_or(input, |r| r.input(bus, input));
            let pre = strip.process(input, beat, smooth);
            let pre = route.as_deref_mut().map_or(pre, |r| r.duck(bus, pre));
            let out = strip.post(pre, decay);
            if route.as_ref().is_none_or(|r| r.main) {
                add(&mut main, out, 1.);
            }
            if route.as_ref().is_none_or(|r| r.shared) {
                add(&mut delay, out, strip.params.delay);
                add(&mut reverb, out, strip.params.reverb);
            }
            if let Some(route) = route {
                route.send(pre, out, &mut self.buses, smooth);
                if !route.heard {
                    strip.meter = SILENCE;
                    strip.last = SILENCE;
                }
            }
            let bus = &mut self.buses[i];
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

    pub fn duck_gain(&self, i: usize) -> Option<f32> {
        self.routes.get(i).and_then(Route::duck_gain)
    }

    pub fn publish(&self, strips: &[Strip]) {
        for &i in &self.active {
            self.peaks.store(i, strips[i].meter);
            if let Some(gain) = self.duck_gain(i) {
                self.peaks.1[i].store(gain.to_bits(), Ordering::Relaxed);
            }
        }
    }
}
