use super::{Bus, Frame, Track, add, peak};
use crate::dsp::{finite, mix};
use cadence_core::{Ducker, MixNode, Tap};

struct Compressor {
    settings: Ducker,
    threshold: f32,
    exponent: f32,
    floor: f32,
    attack: f64,
    release: f64,
    gain: f64,
}

fn amplitude(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

impl Compressor {
    fn new(settings: Ducker, sr: f32) -> Self {
        let rate = |ms: f32| -(-1000. / (f64::from(ms) * f64::from(sr))).exp_m1();
        Self {
            threshold: amplitude(settings.threshold_db),
            exponent: settings.ratio.recip() - 1.,
            floor: amplitude(-settings.depth_db),
            attack: rate(settings.attack_ms),
            release: rate(settings.release_ms),
            settings,
            gain: 1.,
        }
    }

    fn apply(&mut self, level: f32, signal: Frame) -> Frame {
        let target = if level > self.threshold {
            (level / self.threshold).powf(self.exponent).max(self.floor)
        } else {
            1.
        };
        let target = f64::from(target);
        let rate = if target < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * rate;
        signal.map(|s| s * self.gain as f32)
    }
}

struct Wire {
    id: u64,
    to: usize,
    key: bool,
    pre: bool,
    level: f32,
    target: f32,
}

pub(super) struct Route {
    pub local: bool,
    pub main: bool,
    pub shared: bool,
    pub heard: bool,
    wires: Vec<Wire>,
    duck: Option<Compressor>,
}

impl Route {
    pub fn new(node: MixNode, tracks: &[Track], i: usize, sr: f32) -> Self {
        let mut wires: Vec<_> = node
            .feeds
            .into_iter()
            .map(|feed| {
                let (pre, key, target) = match feed.tap {
                    Tap::Output => (false, false, 1.),
                    Tap::Send { db, pre } => (pre, false, amplitude(db)),
                    Tap::Key { pre } => (pre, true, 1.),
                };
                Wire {
                    id: tracks[feed.to].id,
                    to: feed.to,
                    key,
                    pre,
                    level: target,
                    target,
                }
            })
            .collect();
        wires.sort_unstable_by_key(|w| (w.id, w.key));
        Self {
            wires,
            local: node.local,
            main: node.main,
            shared: node.shared,
            heard: node.heard,
            duck: tracks[i].routing.duck.map(|d| Compressor::new(d, sr)),
        }
    }

    pub fn inherit(&mut self, prev: &Self) -> bool {
        let mut changed = self.local != prev.local
            || self.shared != prev.shared
            || self.main != prev.main
            || self.wires.len() != prev.wires.len();
        match (&mut self.duck, &prev.duck) {
            (Some(a), Some(b)) if a.settings.source == b.settings.source => a.gain = b.gain,
            (None, None) => (),
            _ => changed = true,
        }
        let mut old = prev.wires.iter().peekable();
        for w in &mut self.wires {
            while old.next_if(|o| (o.id, o.key) < (w.id, w.key)).is_some() {}
            if let Some(o) = old.next_if(|o| (o.id, o.key, o.pre) == (w.id, w.key, w.pre)) {
                w.level = o.level;
            } else {
                changed = true;
            }
        }
        changed
    }

    pub fn feeds(&self) -> bool {
        !self.wires.is_empty()
    }

    pub fn duck_gain(&self) -> Option<f32> {
        self.duck.as_ref().map(|d| d.gain as f32)
    }

    pub fn reset(&mut self) {
        if let Some(duck) = &mut self.duck {
            duck.gain = 1.;
        }
        for wire in &mut self.wires {
            wire.level = wire.target;
        }
    }

    pub fn input(&self, bus: &mut Bus, input: Frame) -> Frame {
        let mut sum = std::mem::take(&mut bus.routed);
        if self.local {
            add(&mut sum, input, 1.);
        }
        sum.map(|s| finite(s).clamp(-64., 64.))
    }

    pub fn duck(&mut self, bus: &mut Bus, signal: Frame) -> Frame {
        match &mut self.duck {
            Some(duck) => duck.apply(std::mem::take(&mut bus.key), signal),
            None => signal,
        }
    }

    pub fn send(&mut self, pre: Frame, post: Frame, buses: &mut [Bus], smooth: f32) {
        for wire in &mut self.wires {
            let frame = if wire.pre { pre } else { post };
            let bus = &mut buses[wire.to];
            if wire.key {
                bus.key = peak(frame);
            } else {
                wire.level = mix(wire.level, wire.target, smooth);
                add(&mut bus.routed, frame, wire.level);
            }
        }
    }
}
