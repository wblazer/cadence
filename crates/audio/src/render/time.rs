use cadence_core::Project;

#[derive(Clone, Copy)]
pub(super) struct Time {
    pub seconds: f64,
    pub half_sample: f64,
    error: f64,
    origin: f64,
    beat: f64,
    rate: f64,
    slope: f64,
    step_scale: f64,
    end: f64,
}

impl Time {
    pub fn new(p: &Project, beat: f64, sr: f32) -> Option<Self> {
        if p.conductor.tempos().is_empty() {
            return None;
        }
        let mut clock = Self {
            seconds: p.seconds_at(beat),
            half_sample: 0.5 / sr as f64,
            error: 0.,
            origin: 0.,
            beat: 0.,
            rate: 0.,
            slope: 0.,
            step_scale: 0.,
            end: 0.,
        };
        clock.locate(p, beat);
        Some(clock)
    }

    fn locate(&mut self, p: &Project, beat: f64) {
        let points = p.conductor.tempos();
        let i = points.partition_point(|v| v.beat <= beat);
        let (start, bpm) = if i == 0 {
            (0., p.bpm)
        } else {
            (points[i - 1].beat, points[i - 1].bpm)
        };
        self.origin = p.seconds_at(start);
        self.beat = start;
        self.rate = bpm / 60.;
        self.slope = 0.;
        self.end = f64::INFINITY;
        if let Some(v) = points.get(i) {
            self.end = p.seconds_at(v.beat);
            if v.ramp {
                self.slope = (v.bpm - bpm) / (60. * (v.beat - start));
            }
        }
        self.step_scale = if self.slope == 0. {
            2. * self.half_sample
        } else {
            2. * (self.half_sample * self.slope).exp_m1() / self.slope
        };
    }

    fn at(&self, seconds: f64) -> f64 {
        let dt = seconds - self.origin;
        let distance = if self.slope == 0. {
            dt
        } else {
            (dt * self.slope).exp_m1() / self.slope
        };
        self.beat + self.rate * distance
    }

    pub fn step(&self, p: &Project, beat: f64) -> f64 {
        let half = self.seconds + self.half_sample;
        if half >= self.end {
            (p.beat_at(half) - beat) * 2.
        } else {
            (self.rate + self.slope * (beat - self.beat)) * self.step_scale
        }
    }

    pub fn advance(&mut self, p: &Project) -> f64 {
        let delta = self.half_sample * 2. - self.error;
        let next = self.seconds + delta;
        self.error = (next - self.seconds) - delta;
        self.seconds = next;
        if next >= self.end {
            let beat = p.beat_at(next);
            self.locate(p, beat);
            beat
        } else {
            self.at(next)
        }
    }

    pub fn wrap(&mut self, p: &Project) -> f64 {
        let carry = self.seconds - p.seconds_at(p.loop_end);
        self.seconds = p.seconds_at(p.loop_start);
        if carry.abs() <= self.half_sample * 2. {
            self.seconds += carry;
        }
        let beat = p.beat_at(self.seconds);
        self.locate(p, beat);
        beat
    }
}
