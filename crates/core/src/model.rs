use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MAX_INSERTS: usize = 6;
pub const MAX_MODS: usize = 8;
pub const MAX_BEATS: f64 = 16384.;
pub const FORMAT_VERSION: u32 = 1;

macro_rules! choices {
    ($name:ident { $first:ident $(, $choice:ident)* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first, $($choice),* }
        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$choice),*];
            pub fn name(self) -> &'static str {
                match self { Self::$first => stringify!($first), $(Self::$choice => stringify!($choice)),* }
            }
        }
    }
}
choices!(Instrument {
    Keys,
    Kit,
    Bass,
    Sub,
    Pluck,
    Pad,
    Lead,
    Bell,
    Synth,
    Sampler
});
choices!(Wave {
    Sine,
    Triangle,
    Saw,
    Pulse,
    Noise
});
choices!(Source {
    Lfo,
    Velocity,
    Envelope,
    Key,
    Random
});
choices!(Target {
    Tone,
    Tune,
    Pan,
    Amplitude,
    Morph
});
choices!(EffectKind {
    Drive,
    Filter,
    Chorus,
    Delay,
    Reverb,
    Compressor,
    BellEq,
    LowCut,
    Tape,
    Pump,
    AutoPan,
    Phaser
});
choices!(Param {
    Gain,
    Pan,
    Tone,
    Resonance,
    Morph,
    Motion,
    Width,
    Reverb,
    Delay
});

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Modulation {
    pub source: Source,
    pub target: Target,
    pub amount: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(from = "EffectInput")]
pub struct Effect {
    pub kind: EffectKind,
    pub bypass: bool,
    pub mix: f32,
    pub amount: f32,
    pub tone: f32,
    pub time: f32,
}

impl Default for Effect {
    fn default() -> Self {
        Self::new(EffectKind::Drive)
    }
}

impl Effect {
    pub fn new(kind: EffectKind) -> Self {
        use EffectKind::*;
        let [mix, amount, tone, time] = match kind {
            BellEq => [1., 0.5666667, 0.6666667, 0.4],
            LowCut => [1., 0.25, 0.2857143, 1.],
            Tape => [1., 0.32, 0.68, 0.12],
            Pump => [1., 0.55, 0.5, 0.5],
            AutoPan => [1., 0.58, 0.15, 0.5],
            Phaser => [0.5, 0.45, 0.55, 0.45],
            _ => [0.35, 0.4, 0.55, 0.5],
        };
        Self {
            kind,
            bypass: false,
            mix,
            amount,
            tone,
            time,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EffectInput {
    kind: EffectKind,
    #[serde(default)]
    bypass: bool,
    mix: Option<f32>,
    amount: Option<f32>,
    tone: Option<f32>,
    time: Option<f32>,
}

impl From<EffectInput> for Effect {
    fn from(raw: EffectInput) -> Self {
        let init = Self::new(raw.kind);
        Self {
            kind: raw.kind,
            bypass: raw.bypass,
            mix: raw.mix.unwrap_or(init.mix),
            amount: raw.amount.unwrap_or(init.amount),
            tone: raw.tone.unwrap_or(init.tone),
            time: raw.time.unwrap_or(init.time),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub name: String,
    pub sample_rate: u32,
    #[serde(
        default,
        with = "pcm",
        rename = "pcm_f32le",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub frames: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<crate::DiskAudio>,
}

impl PartialEq for Sample {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || (self.sample_rate == other.sample_rate
                && self.name == other.name
                && self.disk == other.disk
                && self.frames == other.frames)
    }
}

impl Sample {
    pub fn seconds(&self) -> f64 {
        self.frame_count() as f64 / self.sample_rate as f64
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    pub id: u64,
    pub sample: Arc<Sample>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AudioRegion {
    pub source: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_end: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<crate::StretchSource>,
    pub offset: f64,
    pub speed: f64,
    pub gain: f32,
    pub reverse: bool,
    pub fade_in: f64,
    pub fade_out: f64,
    #[serde(skip_serializing_if = "full_fade")]
    pub fade_in_range: [f64; 2],
    #[serde(skip_serializing_if = "full_fade")]
    pub fade_out_range: [f64; 2],
}

fn full_fade(range: &[f64; 2]) -> bool {
    *range == [0., 1.]
}

impl Default for AudioRegion {
    fn default() -> Self {
        Self {
            source: 0,
            print_end: None,
            original: None,
            offset: 0.,
            speed: 1.,
            gain: 1.,
            reverse: false,
            fade_in: 0.,
            fade_out: 0.,
            fade_in_range: [0., 1.],
            fade_out_range: [0., 1.],
        }
    }
}

impl AudioRegion {
    pub fn end(&self, beats: f64, bpm: f64) -> f64 {
        self.offset + beats * 60. / bpm * self.speed
    }

    #[inline]
    pub fn gain_at(&self, elapsed: f64, remaining: f64) -> f32 {
        let mut gain = self.gain;
        if self.fade_in > 0. {
            gain *= fade_level(self.fade_in, self.fade_in_range, elapsed) as f32;
        }
        if self.fade_out > 0. {
            gain *= fade_level(self.fade_out, self.fade_out_range, remaining) as f32;
        }
        gain
    }

    pub fn slice(mut self, from: f64, to: f64, duration: f64) -> Self {
        let from_end = (duration - to).max(0.);
        self.offset += if self.reverse { from_end } else { from } * self.speed;
        (self.fade_in, self.fade_in_range) = fade_slice(self.fade_in, self.fade_in_range, from, to);
        (self.fade_out, self.fade_out_range) = fade_slice(
            self.fade_out,
            self.fade_out_range,
            from_end,
            duration - from,
        );
        self
    }
}

#[inline]
fn fade_level(seconds: f64, [lo, hi]: [f64; 2], t: f64) -> f64 {
    if t >= seconds {
        hi
    } else {
        lo + (hi - lo) * (t / seconds).max(0.)
    }
}

fn fade_slice(seconds: f64, range: [f64; 2], from: f64, to: f64) -> (f64, [f64; 2]) {
    if seconds == 0. || (from >= seconds && range[1] == 1.) {
        return (0., [0., 1.]);
    }
    let active = if from >= seconds {
        to - from
    } else {
        seconds.min(to) - from
    };
    (
        active,
        [
            fade_level(seconds, range, from),
            fade_level(seconds, range, to),
        ],
    )
}

mod pcm {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(frames: &[[f32; 2]], s: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<_> = frames
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        s.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<Vec<[f32; 2]>, D::Error> {
        let encoded = String::deserialize(d)?;
        if encoded.len() > crate::MAX_SAMPLE_FRAMES * 8 * 4 / 3 + 4 {
            return Err(D::Error::custom("Sample too large"));
        }
        let bytes = STANDARD.decode(encoded).map_err(D::Error::custom)?;
        let (frames, remainder) = bytes.as_chunks::<8>();
        if !remainder.is_empty() {
            return Err(D::Error::custom("Incomplete stereo frame"));
        }
        frames
            .iter()
            .map(|b| {
                let left = f32::from_le_bytes(b[0..4].try_into().unwrap());
                let right = f32::from_le_bytes(b[4..8].try_into().unwrap());
                if left.abs() <= 4. && right.abs() <= 4. {
                    Ok([left, right])
                } else {
                    Err(D::Error::custom("Invalid sample amplitude"))
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub instrument: Instrument,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<Arc<cadence_grid::Graph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fx_graph: Option<Arc<cadence_grid::Graph>>,
    #[serde(skip_serializing_if = "is_unity")]
    pub fx_wet: f32,
    pub layer: Option<Instrument>,
    pub layer_mix: f32,
    pub layer_semitones: i8,
    pub wave_a: Wave,
    pub wave_b: Wave,
    pub detune: f32,
    pub interval: i8,
    pub morph: f32,
    pub fm: f32,
    pub tone: f32,
    pub resonance: f32,
    pub motion: f32,
    pub width: f32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub lfo_rate: f32,
    pub mods: Vec<Modulation>,
    pub sample_start: f32,
    pub sample_end: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub sample: Option<Arc<Sample>>,
}

fn is_unity(value: &f32) -> bool {
    *value == 1.
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            instrument: Instrument::Keys,
            graph: None,
            fx_graph: None,
            fx_wet: 1.,
            layer: None,
            layer_mix: 0.35,
            layer_semitones: 0,
            wave_a: Wave::Saw,
            wave_b: Wave::Triangle,
            detune: 7.,
            interval: 0,
            morph: 0.3,
            fm: 0.08,
            tone: 0.65,
            resonance: 0.12,
            motion: 0.15,
            width: 0.35,
            attack: 0.004,
            decay: 0.35,
            sustain: 0.6,
            release: 0.32,
            lfo_rate: 2.,
            mods: vec![],
            sample_start: 0.,
            sample_end: 1.,
            sample: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub beat: f64,
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Automation {
    pub param: Param,
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub id: u64,
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    pub muted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioRegion>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub performance: Vec<crate::PerformancePoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub takes: Option<Arc<crate::TakeStack>>,
    pub notes: Vec<Note>,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            start: 0.,
            length: 16.,
            muted: false,
            audio: None,
            performance: vec![],
            takes: None,
            notes: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Track {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_source: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_latency: Option<f64>,
    pub name: String,
    pub color: u8,
    pub patch: Patch,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_source: Option<u64>,
    pub gain: f32,
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    #[serde(skip_serializing_if = "crate::Routing::is_empty")]
    pub routing: crate::Routing,
    pub reverb: f32,
    pub delay: f32,
    pub inserts: Vec<Effect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<crate::Plugin>,
    pub automation: Vec<Automation>,
    pub clips: Vec<Clip>,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            id: 0,
            print_source: None,
            print_latency: None,
            name: "Keys".into(),
            color: 0,
            patch: Patch::default(),
            sample_source: None,
            gain: 0.7,
            pan: 0.,
            muted: false,
            solo: false,
            routing: Default::default(),
            reverb: 0.1,
            delay: 0.,
            inserts: vec![],
            plugins: vec![],
            automation: vec![],
            clips: vec![],
        }
    }
}

impl Track {
    pub fn plays_samples(&self) -> bool {
        self.patch.instrument == Instrument::Sampler
            || self.patch.layer == Some(Instrument::Sampler)
    }

    pub fn key_source(&self) -> Option<u64> {
        if self.patch.sample.is_some() {
            return None;
        }
        self.sample_source
            .or_else(|| self.clips.iter().find_map(|c| c.audio.map(|a| a.source)))
    }

    pub fn base(&self, param: Param) -> f32 {
        match param {
            Param::Gain => self.gain,
            Param::Pan => self.pan,
            Param::Tone => self.patch.tone,
            Param::Resonance => self.patch.resonance,
            Param::Morph => self.patch.morph,
            Param::Motion => self.patch.motion,
            Param::Width => self.patch.width,
            Param::Reverb => self.reverb,
            Param::Delay => self.delay,
        }
    }

    pub fn curve(&self, param: Param) -> Option<&Automation> {
        self.automation
            .iter()
            .find(|c| c.param == param && !c.points.is_empty())
    }

    pub fn value_at(&self, param: Param, beat: f64) -> f32 {
        let Some(curve) = self.curve(param) else {
            return self.base(param);
        };
        let i = curve.points.partition_point(|p| p.beat <= beat);
        if i == 0 {
            return curve.points[0].value;
        }
        let a = curve.points[i - 1];
        let Some(b) = curve.points.get(i) else {
            return a.value;
        };
        a.value + (b.value - a.value) * ((beat - a.beat) / (b.beat - a.beat)) as f32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub bpm: f64,
    #[serde(skip_serializing_if = "crate::Conductor::is_empty")]
    pub conductor: crate::Conductor,
    pub length: f64,
    pub loop_start: f64,
    pub loop_end: f64,
    pub looping: bool,
    pub metronome: bool,
    pub swing: f32,
    pub master: f32,
    #[serde(skip_serializing_if = "crate::MidiSetup::is_default")]
    pub midi: crate::MidiSetup,
    pub inserts: Vec<Effect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub media: Vec<Media>,
    #[serde(deserialize_with = "crate::resources::tracks")]
    #[schemars(with = "Vec<Track>")]
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            name: "Untitled".into(),
            bpm: 112.,
            conductor: crate::Conductor::default(),
            length: 64.,
            loop_start: 0.,
            loop_end: 64.,
            looping: true,
            metronome: false,
            swing: 0.,
            master: 0.85,
            midi: Default::default(),
            inserts: vec![],
            media: vec![],
            tracks: vec![],
        }
    }
}

impl Project {
    pub fn sample(&self, id: u64) -> Option<&Arc<Sample>> {
        self.media
            .iter()
            .find(|source| source.id == id)
            .map(|source| &source.sample)
    }

    pub fn sampler<'a>(&'a self, t: &'a Track) -> Option<&'a Arc<Sample>> {
        t.patch
            .sample
            .as_ref()
            .or_else(|| self.sample(t.key_source()?))
    }

    pub fn sample_frames(&self) -> usize {
        self.media
            .iter()
            .map(|s| s.sample.frames.len())
            .sum::<usize>()
            + self
                .tracks
                .iter()
                .filter_map(|t| t.patch.sample.as_ref())
                .map(|s| s.frames.len())
                .sum::<usize>()
    }

    pub fn track(&self, id: u64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn clip(&self, id: u64) -> Option<(&Track, &Clip)> {
        self.tracks
            .iter()
            .find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn number_objects(&mut self) {
        let mut id = 1;
        let mut tracks = std::collections::HashMap::new();
        for t in &mut self.tracks {
            tracks.insert(t.id, id);
            t.id = id;
            id += 1;
            for c in &mut t.clips {
                c.id = id;
                id += 1;
                for n in &mut c.notes {
                    n.id = id;
                    id += 1;
                }
            }
        }
        let mut map = std::collections::HashMap::new();
        for item in &mut self.media {
            map.insert(item.id, id);
            item.id = id;
            id += 1;
        }
        for t in &mut self.tracks {
            t.routing.remap(&tracks);
            t.print_source = t.print_source.and_then(|id| tracks.get(&id).copied());
            if let Some(id) = &mut t.sample_source
                && let Some(new) = map.get(id)
            {
                *id = *new;
            }
            for c in &mut t.clips {
                if let Some(takes) = &mut c.takes {
                    Arc::make_mut(takes).remap(&map);
                }
                if let Some(a) = &mut c.audio
                    && let Some(new_id) = map.get(&a.source)
                {
                    a.source = *new_id;
                    if let Some(o) = &mut a.original
                        && let Some(id) = map.get(&o.source)
                    {
                        o.source = *id;
                    }
                }
            }
        }
    }
}
