use crate::*;
use anyhow::{Context, Result, ensure};
use std::collections::{HashMap, HashSet};

pub const MAX_ID: u64 = 9_000_000_000_000_000;
pub const MAX_NOTES: usize = 65536;
pub const MAX_CLIPS: usize = 4096;
pub const MAX_POINTS: usize = 4096;
pub const MAX_SAMPLE_FRAMES: usize = 9_600_000;
pub const MAX_AUDIO_VOICES: usize = 96;
pub const MIN_BEAT: f64 = 1. / 3840.;
pub const COLOR_COUNT: u8 = 10;

pub fn check_name(name: &str) -> Result<()> {
    ensure!(!name.trim().is_empty(), "Enter a name");
    ensure!(
        name.chars().count() <= 64 && !name.chars().any(char::is_control),
        "Names must be 1–64 printable characters"
    );
    Ok(())
}

pub fn check_unit(n: f32, label: &str) -> Result<()> {
    ensure!((0. ..=1.).contains(&n), "{label} must be between 0 and 1");
    Ok(())
}

impl Param {
    pub fn range(self) -> (f32, f32) {
        match self {
            Param::Gain => (0., 2.),
            Param::Pan => (-1., 1.),
            _ => (0., 1.),
        }
    }

    fn check(self, value: f32) -> Result<()> {
        let (lo, hi) = self.range();
        ensure!(
            (lo..=hi).contains(&value),
            "{} must be in {lo}..{hi}",
            self.name()
        );
        Ok(())
    }
}

impl Patch {
    pub fn validate(&self) -> Result<()> {
        if let Some(graph) = &self.graph {
            graph.validate()?;
        }
        if let Some(graph) = &self.fx_graph {
            graph.validate_effect()?;
        }
        ensure!(
            self.sample_start >= 0. && self.sample_start < self.sample_end && self.sample_end <= 1.,
            "Sample trim must satisfy 0 ≤ start < end ≤ 1"
        );
        for (v, name) in [
            (self.fx_wet, "Effect graph wet level"),
            (self.layer_mix, "Layer blend"),
            (self.morph, "Morph"),
            (self.fm, "FM"),
            (self.tone, "Tone"),
            (self.resonance, "Resonance"),
            (self.motion, "Motion"),
            (self.width, "Width"),
            (self.sustain, "Sustain"),
        ] {
            check_unit(v, name)?;
        }
        ensure!(
            (-100. ..=100.).contains(&self.detune),
            "Detune must be ±100 cents or less"
        );
        ensure!(
            (-24..=24).contains(&self.interval) && (-24..=24).contains(&self.layer_semitones),
            "Layer and oscillator intervals must fit two octaves"
        );
        ensure!(
            (0. ..=10.).contains(&self.attack),
            "Attack must be 0–10 seconds"
        );
        ensure!(
            (0. ..=12.).contains(&self.decay) && (0. ..=12.).contains(&self.release),
            "Decay and release must be 0–12 seconds"
        );
        ensure!(
            (0.01..=30.).contains(&self.lfo_rate),
            "LFO rate must be 0.01–30 Hz"
        );
        ensure!(
            self.mods.len() <= MAX_MODS,
            "Up to {MAX_MODS} modulations per sound"
        );
        for route in &self.mods {
            ensure!(
                (-1. ..=1.).contains(&route.amount),
                "Modulation amount must be in -1..1"
            );
        }
        if let Some(sample) = &self.sample {
            ensure!(
                (8000..=192000).contains(&sample.sample_rate),
                "Unsupported sample rate"
            );
            sample.validate_storage()?;
        }
        Ok(())
    }
}

fn inserts(effects: &[Effect]) -> Result<()> {
    ensure!(
        effects.len() <= MAX_INSERTS,
        "Up to {MAX_INSERTS} inserts per chain"
    );
    for fx in effects {
        check_unit(fx.mix, "Mix")?;
        check_unit(fx.amount, "Amount")?;
        check_unit(fx.tone, "Tone")?;
        check_unit(fx.time, "Time")?;
    }
    Ok(())
}

impl Project {
    pub fn blank(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            loop_end: 16.,
            tracks: vec![Track {
                id: 1,
                clips: vec![Clip {
                    id: 2,
                    name: "First phrase".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    pub fn next_id(&self) -> u64 {
        self.tracks
            .iter()
            .flat_map(|t| {
                std::iter::once(t.id).chain(
                    t.clips
                        .iter()
                        .flat_map(|c| std::iter::once(c.id).chain(c.notes.iter().map(|n| n.id))),
                )
            })
            .chain(self.media.iter().map(|item| item.id))
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    pub fn note_count(&self) -> usize {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(|c| c.notes.len())
            .sum()
    }

    pub fn clip_count(&self) -> usize {
        self.tracks.iter().map(|t| t.clips.len()).sum()
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == FORMAT_VERSION,
            "Unsupported project version {}",
            self.version
        );
        check_name(&self.name)?;
        ensure!(
            (30. ..=300.).contains(&self.bpm),
            "Tempo must be 30–300 BPM"
        );
        ensure!(
            (0.25..=MAX_BEATS).contains(&self.length),
            "Length must be 0.25–{MAX_BEATS} beats"
        );
        self.conductor.check_length(self.length)?;
        ensure!(
            self.loop_start >= 0.
                && self.loop_end <= self.length
                && self.loop_end - self.loop_start >= 1. / 16.,
            "Loop must fit the song and span at least 1/16 beat"
        );
        check_unit(self.swing, "Swing")?;
        Param::Gain.check(self.master)?;
        inserts(&self.inserts)?;
        self.check_size()?;
        self.midi.validate(self)?;

        let mut object_ids = HashSet::new();
        let mut register = |id| {
            ensure!((1..=MAX_ID).contains(&id), "Invalid object ID {id}");
            ensure!(object_ids.insert(id), "Object ID {id} is already in use");
            Ok(())
        };
        ensure!(self.media.len() <= MAX_CLIPS, "Too many audio sources");
        ensure!(
            self.sample_frames() <= MAX_SAMPLE_FRAMES,
            "Samples exceed {MAX_SAMPLE_FRAMES} frames"
        );
        let mut media = HashMap::new();
        for source in &self.media {
            register(source.id)?;
            let sample = &source.sample;
            check_name(&sample.name)?;
            ensure!(
                (8000..=192000).contains(&sample.sample_rate),
                "Unsupported audio source rate"
            );
            sample.validate_storage()?;
            media.insert(source.id, sample);
        }
        let mut used = HashSet::new();
        let mut edges = Vec::new();
        let mut prints = self.print_sources();
        for t in &self.tracks {
            register(t.id)?;
            ensure!(
                t.print_source != Some(t.id),
                "A print cannot be its own source"
            );
            let parked = (prints.remove(&t.id) || t.print_source.is_some()) && t.muted;
            if let Some(seconds) = t.print_latency {
                ensure!((0. ..=1.).contains(&seconds), "Invalid print latency");
            }
            check_name(&t.name)?;
            ensure!(t.color < COLOR_COUNT, "Choose a color between 0 and 9");
            t.patch.validate().with_context(|| t.name.clone())?;
            if let Some(source) = t.sample_source {
                ensure!(
                    t.plays_samples() && t.patch.sample.is_none(),
                    "Only a sampler without an embedded patch can use track audio"
                );
                ensure!(media.contains_key(&source), "Unknown sampler source");
                used.insert(source);
            }
            for p in Param::ALL {
                p.check(t.base(*p))?;
            }
            inserts(&t.inserts)?;
            validate_plugins(&t.plugins).with_context(|| t.name.clone())?;
            let mut targets = HashSet::new();
            for line in &t.automation {
                ensure!(
                    targets.insert(line.param),
                    "More than one curve for {}",
                    line.param.name()
                );
                ensure!(
                    line.points.len() <= MAX_POINTS,
                    "Too many automation points"
                );
                let mut prev = -1.;
                for p in &line.points {
                    ensure!(
                        (0. ..=self.length).contains(&p.beat) && p.beat > prev,
                        "Automation points must be ordered, unique and within the song"
                    );
                    line.param.check(p.value)?;
                    prev = p.beat;
                }
            }
            for c in &t.clips {
                register(c.id)?;
                c.validate_performance()?;
                check_name(&c.name)?;
                ensure!(
                    c.start >= 0.
                        && c.length >= MIN_BEAT
                        && c.start + c.length <= self.length + 1e-8,
                    "Clip “{}” must fit the song",
                    c.name
                );
                if let Some(a) = c.audio {
                    ensure!(
                        c.notes.is_empty(),
                        "Draw notes in a separate MIDI clip, not an audio region"
                    );
                    let seconds = self.duration(c.start, c.length);
                    let sample = media.get(&a.source).context("Unknown audio source")?;
                    sample.check_print_end(a.print_end)?;
                    if let Some(original) = a.original {
                        let source = media
                            .get(&original.source)
                            .context("Missing pre-stretch source")?;
                        ensure!(
                            original.source != a.source,
                            "Stretch cannot reference itself"
                        );
                        original.validate(source)?;
                        used.insert(original.source);
                    }
                    ensure!((0.25..=4.).contains(&a.speed), "Audio speed must be 0.25–4");
                    ensure!((0. ..=2.).contains(&a.gain), "Audio gain must be 0–2");
                    ensure!(
                        a.offset >= 0. && a.offset + seconds * a.speed <= sample.seconds() + 1e-8,
                        "Trim must stay inside the source recording"
                    );
                    ensure!(
                        seconds * a.speed * sample.sample_rate as f64 >= 1. - 1e-8,
                        "Keep at least one frame of the source recording"
                    );
                    ensure!(
                        (0. ..=seconds + 1e-8).contains(&a.fade_in)
                            && (0. ..=seconds + 1e-8).contains(&a.fade_out),
                        "Fades must fit within the audio clip"
                    );
                    for (time, [lo, hi]) in
                        [(a.fade_in, a.fade_in_range), (a.fade_out, a.fade_out_range)]
                    {
                        ensure!(
                            lo >= 0. && lo <= hi && hi <= 1. && (time > 0. || [lo, hi] == [0., 1.]),
                            "Fade levels must rise from the edge within 0–1 on an active fade"
                        );
                    }
                    used.insert(a.source);
                    if !c.muted && !parked {
                        edges.extend([(c.start, 1i32), (c.start + c.length, -1)]);
                    }
                }
                for n in &c.notes {
                    register(n.id)?;
                    ensure!(n.pitch <= 127, "Pitch must be 0–127");
                    check_unit(n.velocity, "Velocity")?;
                    ensure!(
                        n.start >= 0.
                            && n.length >= MIN_BEAT
                            && n.start + n.length <= c.length + 1e-8,
                        "Note {} must fit clip “{}” ({} beats)",
                        n.id,
                        c.name,
                        c.length
                    );
                }
            }
        }
        ensure!(prints.is_empty(), "Missing print source track");
        ensure!(used.len() == media.len(), "Unreferenced audio source");
        if self.has_routing() {
            let graph = self.mix_graph()?;
            for (i, track) in self.tracks.iter().enumerate() {
                ensure!(
                    track.plugins.is_empty() || !graph.receives(i),
                    "{} receives a bus or send. Put plug-ins on the source tracks, or use internal effects here.",
                    track.name
                );
            }
        }
        if edges.len() > 2 * MAX_AUDIO_VOICES {
            edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut count = 0;
            for (_, d) in edges {
                count += d;
                ensure!(
                    count <= MAX_AUDIO_VOICES as i32,
                    "At most {MAX_AUDIO_VOICES} audio regions can overlap. Mute clips or stagger their starts."
                );
            }
        }
        Ok(())
    }

    pub(crate) fn check_size(&self) -> Result<()> {
        self.resources().check()?;
        ensure!(
            self.clip_count() <= MAX_CLIPS,
            "Up to {MAX_CLIPS} clips per song"
        );
        ensure!(
            self.note_count() <= MAX_NOTES,
            "Up to {MAX_NOTES} notes per song"
        );
        Ok(())
    }
}
