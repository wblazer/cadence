use crate::dsp::*;

#[derive(Clone, Copy, PartialEq)]
enum Drum {
    Kick,
    Snare,
    Clap,
    Rim,
    Tom,
    Closed,
    Open,
    Crash,
    Ride,
    Shaker,
    Wood,
    Cowbell,
}

#[derive(Clone, Copy)]
pub struct Kit {
    drum: Drum,
    phase: [f32; 6],
    amp: [f32; 3],
    decay: [f32; 3],
    body: f32,
    hp: Filter,
    band: Filter,
    high: Coeffs,
    middle: Coeffs,
    age: u32,
    dt: f32,
    velocity: f32,
}

impl Kit {
    pub fn new(pitch: u8, velocity: f32, tone: f32, morph: f32, motion: f32, sr: f32) -> Self {
        use Drum::*;
        let drum = match pitch {
            35 | 36 => Kick,
            37 => Rim,
            38 | 40 => Snare,
            39 => Clap,
            41 | 43 | 45 | 47 | 48 | 50 => Tom,
            42 | 44 => Closed,
            46 => Open,
            49 | 52 | 55 | 57 => Crash,
            51 | 53 | 59 => Ride,
            54 | 69 | 70 | 82 => Shaker,
            56 => Cowbell,
            _ => Wood,
        };
        let (freq, d, low, band) = match drum {
            Kick => (
                if pitch == 35 { 43.0 } else { 50.0 },
                [0.124, 0.018, 0.0032],
                1600.,
                3800.,
            ),
            Snare => (
                if pitch == 40 { 215. } else { 176. },
                [0.062, 0.084, 0.005],
                1100.,
                3700.,
            ),
            Rim => (478., [0.019, 0.012, 0.0025], 900., 5200.),
            Clap => (0., [0.086, 0.016, 0.003], 700., 1230.),
            Tom => (
                note_hz(pitch as f32 + 1.),
                [0.135, 0.038, 0.005],
                1800.,
                2600.,
            ),
            Closed => (1., [0.029, 0.012, 0.004], 6100., 9400.),
            Open => (1., [0.156, 0.051, 0.009], 5100., 8000.),
            Crash => (0.72, [0.465, 0.14, 0.004], 3500., 6900.),
            Ride => (0.58, [0.39, 0.123, 0.011], 2800., 6900.),
            Shaker => (0., [0.036, 0.009, 0.002], 5400., 8300.),
            Cowbell => (542., [0.09, 0.023, 0.009], 520., 1700.),
            Wood => (note_hz(pitch as f32), [0.041, 0.028, 0.003], 1200., 2800.),
        };
        let bright = (0.45 + 0.78 * tone) * (0.8 + 0.25 * velocity);
        let length = (0.68 + 0.92 * morph) * (0.86 + 0.19 * velocity);
        Self {
            drum,
            phase: [0.; 6],
            amp: [1.; 3],
            decay: d.map(|t| (-1.0 / (sr * t * length)).exp()),
            body: freq * (0.964 + 0.12 * morph) * (1.0 + motion * (velocity - 0.7) * 0.05),
            hp: Filter::default(),
            band: Filter::default(),
            high: Coeffs::new(low * bright, 1.15, sr),
            middle: Coeffs::new(band * bright, 0.65, sr),
            age: 0,
            dt: sr.recip(),
            velocity,
        }
    }

    pub fn done(&self) -> bool {
        self.amp[0].max(self.amp[1]) < 0.00015
    }

    pub fn tick(&mut self, noise: f32, tone: f32, morph: f32, bend: f32) -> Frame {
        use Drum::*;
        if self.done() {
            return SILENCE;
        }
        let [body, wire, strike] = self.amp;
        let t = self.age as f32 * self.dt;
        let f = self.body * bend;
        let v = self.velocity;
        let bright = self.hp.process(noise, self.high)[2];
        let band = self.band.process(noise, self.middle)[1];
        let p = &mut self.phase;
        let mut side = 0.0;
        let mono = match self.drum {
            Kick => {
                let hz = f + (68.0 + 82.0 * v) * wire * wire + 135.0 * strike;
                p[0] = wrap(p[0] + hz * self.dt);
                let thud = sine(p[0]) + 0.18 * wire * sine(2.0 * p[0]);
                let click = (band + 0.45 * bright) * strike * (0.1 + 0.3 * tone);
                0.64 * saturate((thud * body + click) * (1.65 + 0.95 * morph))
            }
            Snare => {
                p[0] = wrap(p[0] + f * (1.0 + 0.64 * strike) * self.dt);
                p[1] = wrap(p[1] + f * 1.84 * self.dt);
                let skin = sine(p[0]) + 0.52 * sine(p[1]) * body;
                let sizzle = (0.55 * bright + 0.6 * band) * (0.82 + 0.48 * tone);
                side = band * wire * 0.08;
                0.47 * saturate(body * skin + sizzle * (1.15 * wire + strike))
            }
            Clap => {
                let burst = if t < 0.032 {
                    let phase = wrap(t * 94.0);
                    (1.0 - phase).powi(3) * (phase * 17.0).min(1.0)
                } else {
                    body * 0.76
                };
                side = bright * burst * 0.09;
                0.4 * saturate((1.85 * band + 0.55 * bright) * burst)
            }
            Rim | Tom | Wood => {
                let tom = self.drum == Tom;
                let ratio = if tom { 1.52 } else { 2.87 };
                p[0] = wrap(p[0] + f * (1.0 + 0.21 * wire) * self.dt);
                p[1] = wrap(p[1] + f * ratio * self.dt);
                let skin = sine(p[0]) * body + (0.22 + tone * 0.48) * wire * sine(p[1]);
                0.38 * saturate(1.35 * skin + band * strike)
            }
            Cowbell => {
                let step = f * self.dt;
                p[0] = wrap(p[0] + step);
                p[1] = wrap(p[1] + 1.48 * step);
                0.155 * body * (pulse(p[0], step, 0.5) + pulse(p[1], 1.48 * step, 0.5))
            }
            Shaker => {
                let sweep = (body - wire) * (1.0 + 0.21 * sine(t * 83.0));
                side = sweep * band * 0.046;
                0.31 * sweep * (bright + band)
            }
            Closed | Open | Ride | Crash => {
                let mut metal = 0.0;
                for (phase, hz) in p
                    .iter_mut()
                    .zip([3258., 4387., 5431., 6994., 8118., 10613.])
                {
                    let step = (hz * f * self.dt).min(0.465);
                    *phase = wrap(*phase + step);
                    metal += pulse(*phase, step, 0.46);
                }
                let ride = self.drum == Ride;
                let cymbal = ride || self.drum == Crash;
                let tip = if ride {
                    sine(p[1] + 0.25 * sine(p[2])) * wire
                } else {
                    0.
                };
                let air = bright * (0.68 + 0.28 * tone) + band * 0.54;
                let hiss = air * (body + 0.48 * strike);
                let ring = metal * (0.11 + 0.19 * morph) * (body + wire);
                side = (bright - band) * body * if cymbal { 0.05 } else { 0.022 };
                let level = if cymbal { 0.19 } else { 0.155 };
                level * saturate(hiss + ring + tip)
            }
        };
        for (amp, decay) in self.amp.iter_mut().zip(self.decay) {
            *amp = clean(*amp * decay);
        }
        self.age += 1;
        let attack = (t * 2200.0).min(1.0);
        [(mono - side) * attack, (mono + side) * attack]
    }
}
