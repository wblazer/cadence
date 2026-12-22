use super::*;
use crate::dsp::sine;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
struct Count {
    play: u64,
    frames: u64,
    interval: f64,
    gain: f32,
}

#[derive(Clone, Copy, Default)]
struct Anchor {
    play: u64,
    start: Option<Instant>,
    remaining: u32,
}

pub(super) struct Monitor {
    count: Input<Count>,
    result: Output<Anchor>,
    play: u64,
}

pub(super) struct Clock {
    next: Output<Count>,
    report: Input<Anchor>,
    current: Count,
    frames: u64,
    rate: f64,
    pub latency: Duration,
}

pub(super) fn pair(rate: u32) -> (Monitor, Clock) {
    let (count, next) = triple_buffer(&Count::default());
    let (report, result) = triple_buffer(&Anchor::default());
    (
        Monitor {
            count,
            result,
            play: 0,
        },
        Clock {
            next,
            report,
            current: Count::default(),
            frames: 0,
            rate: rate as f64,
            latency: Duration::ZERO,
        },
    )
}

impl Engine {
    pub fn play_punch(&mut self, beat: f64, count_in: bool) {
        let s = self.session.get_mut();
        let play = s.remote.desired.play_id + 1;
        let bar = self.project.measure(beat);
        let interval = s.rate as f64 * 60. * bar.pulse() / self.project.bpm_at(beat);
        let frames = if count_in {
            (interval * bar.numerator as f64).round() as u64
        } else {
            0
        };
        s.remote.punch.play = play;
        s.remote.punch.count.write(Count {
            play,
            frames,
            interval,
            gain: self.project.master * 0.145,
        });
        self.request(|req| {
            req.playing = true;
            req.play_id = play;
            req.seek_id += 1;
            req.reset_id += 1;
            req.beat = beat;
        });
    }

    pub fn punch_clock(&self) -> (Option<Instant>, u32) {
        let mut session = self.session.borrow_mut();
        let m = &mut session.remote.punch;
        let a = m.result.read();
        if m.play == a.play {
            (a.start, a.remaining)
        } else {
            (None, 0)
        }
    }
}

impl Clock {
    pub fn start(&mut self, play: u64) {
        let count = *self.next.read();
        self.current = if count.play == play {
            count
        } else {
            Count::default()
        };
        self.frames = 0;
    }

    pub fn pending(&self) -> bool {
        self.current.play != 0
    }

    pub fn count(&mut self) -> Option<[f32; 2]> {
        if self.frames >= self.current.frames {
            return None;
        }
        let beat = (self.frames as f64 / self.current.interval).floor();
        let t = ((self.frames as f64 - beat * self.current.interval) / self.rate) as f32;
        let hz = if beat == 0. { 1720. } else { 1150. };
        let level = if t >= 0.056 {
            0.
        } else {
            self.current.gain * sine(t * hz) * (-98. * t).exp() * (1400. * t).min(1.)
        };
        self.frames += 1;
        Some([level; 2])
    }

    pub fn block(&mut self) -> Option<Instant> {
        if !self.pending() {
            return None;
        }
        if self.frames < self.current.frames {
            self.report.write(Anchor {
                play: self.current.play,
                start: None,
                remaining: ((self.current.frames - self.frames) as f64 / self.current.interval)
                    .ceil() as u32,
            });
        }
        Some(Instant::now() + self.latency)
    }

    pub fn mark(&mut self, base: Instant, index: usize) {
        self.report.write(Anchor {
            play: self.current.play,
            start: Some(base + Duration::from_secs_f64(index as f64 / self.rate)),
            remaining: 0,
        });
        self.current = Count::default();
    }
}
