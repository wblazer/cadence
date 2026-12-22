mod live;

use super::*;
use anyhow::{Context, Result, ensure};
use cadence_clap::{BLOCK, Block, EVENTS, Frames, Note, Worker};
use cadence_core::{Plugin, PluginKind};
pub use live::Health;
use live::Link;
pub(crate) use live::Pool;

const DELAY: usize = BLOCK * 3;
const POLYPHONY: usize = 128;
const ALIGNMENT_BUDGET: usize = 64 << 20;
const EXCESS_LATENCY: &str = "Plug-in latency exceeds one second or the 64 MiB alignment budget. Print or bypass the high-latency device.";

struct Held {
    hit: Trigger,
    token: i32,
}

struct Route {
    instrument: bool,
    latency: Option<usize>,
    held: Vec<Held>,
    next: i32,
    block: Block,
    live: Option<Arc<Link>>,
    endpoint: Option<live::Endpoint>,
    offline: Option<Worker>,
    overflow: bool,
}

impl Route {
    fn new(track: &Track, rate: u32, limit: usize) -> Self {
        let frames: usize = track
            .plugins
            .iter()
            .filter(|p| !p.bypass)
            .filter_map(|p| cadence_clap::lookup(&p.id))
            .map(|p| p.descriptor.latency(rate))
            .sum();
        Self {
            latency: (frames <= limit).then_some(frames),
            instrument: track
                .plugins
                .first()
                .is_some_and(|s| !s.bypass && s.kind == PluginKind::Instrument),
            held: Vec::with_capacity(POLYPHONY),
            next: 0,
            block: Block {
                reset: true,
                ..Block::default()
            },
            live: None,
            endpoint: None,
            offline: None,
            overflow: false,
        }
    }

    fn event(&mut self, token: i32, pitch: u8, velocity: f32, time: usize) {
        if self.block.count == EVENTS {
            self.overflow = true;
            return;
        }
        self.block.notes[self.block.count] = Note {
            time: time as u16,
            pitch,
            velocity,
            id: token,
        };
        self.block.count += 1;
    }

    fn off(&mut self, index: usize, time: usize) {
        let held = self.held.swap_remove(index);
        self.event(held.token, held.hit.pitch, 0., time);
    }

    fn release(&mut self, time: usize, mut predicate: impl FnMut(&mut Trigger) -> bool) {
        for i in (0..self.held.len()).rev() {
            if predicate(&mut self.held[i].hit) {
                self.off(i, time);
            }
        }
    }

    fn reset(&mut self) {
        self.held.clear();
        self.resend();
    }

    fn resend(&mut self) {
        self.block.count = 0;
        self.block.reset = true;
        self.overflow = false;
        for j in 0..self.held.len() {
            let h = &self.held[j];
            self.event(h.token, h.hit.pitch, h.hit.velocity, 0);
        }
    }
}

struct Lane {
    delay: Vec<Frame>,
    filled: usize,
    pending: usize,
    route: Option<Box<Route>>,
}

struct Clock {
    frames: u64,
    phase: usize,
    seq: u64,
    beats: Vec<f64>,
    clicks: Vec<f32>,
}

fn store_wet(ring: &mut [Frame], start: usize, back: usize, wet: &Frames) {
    let at = (start + ring.len() - back) % ring.len();
    let first = BLOCK.min(ring.len() - at);
    ring[at..at + first].copy_from_slice(&wet[..first]);
    ring[..BLOCK - first].copy_from_slice(&wet[first..]);
}

pub(super) struct Board {
    clock: Box<Clock>,
    lanes: Vec<Lane>,
    active: Vec<usize>,
    error: Option<anyhow::Error>,
    first: Frame,
    armed: bool,
    tail: usize,
    max_tail: usize,
}

impl Board {
    pub(super) fn new(project: &Project, rate: f32) -> Option<Box<Self>> {
        let enabled = |t: &Track| !t.muted && t.plugins.iter().any(|s| !s.bypass);
        if !project.tracks.iter().any(enabled) {
            return None;
        }
        let active: Vec<_> = project
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| enabled(t).then_some(i))
            .collect();
        let cap = ALIGNMENT_BUDGET / (size_of::<Frame>() * project.tracks.len() + 12);
        let limit = (rate as usize).min(cap / BLOCK * BLOCK);
        let mut lanes: Vec<_> = project
            .tracks
            .iter()
            .map(|track| Lane {
                delay: Vec::new(),
                filled: 0,
                pending: 0,
                route: enabled(track).then(|| Box::new(Route::new(track, rate as u32, limit))),
            })
            .collect();
        let max_latency = active
            .iter()
            .filter_map(|&i| lanes[i].route.as_ref()?.latency)
            .max()
            .unwrap_or(0);
        let delay = DELAY + max_latency.next_multiple_of(BLOCK);
        for lane in &mut lanes {
            lane.delay = vec![SILENCE; delay];
        }
        Some(Box::new(Self {
            lanes,
            active,
            clock: Box::new(Clock {
                frames: 0,
                phase: 0,
                seq: 0,
                beats: vec![0.; delay],
                clicks: vec![0.; delay],
            }),
            error: None,
            first: SILENCE,
            armed: false,
            tail: 0,
            max_tail: rate as usize * 16,
        }))
    }

    pub(super) fn reset(&mut self) {
        self.armed = false;
        self.tail = 0;
        self.clock.frames = 0;
        self.clock.phase = 0;
        self.clock.seq = self.clock.seq.wrapping_add(4);
        for lane in &mut self.lanes {
            lane.pending = 0;
            lane.filled = 0;
            if let Some(route) = &mut lane.route {
                route.reset();
            }
        }
    }

    pub(super) fn inherit(&mut self, old: &mut Self) {
        if self.clock.beats.len() == old.clock.beats.len() {
            std::mem::swap(&mut self.clock, &mut old.clock);
        } else {
            self.clock.seq = old.clock.seq.wrapping_add(4);
        }
        self.armed = old.armed;
        self.tail = old.tail;
    }

    pub(super) fn inherit_track(
        &mut self,
        old: &mut Self,
        i: usize,
        j: usize,
        score: &Score,
        beat: f64,
    ) -> bool {
        let (a, b) = (&mut old.lanes[i], &mut self.lanes[j]);
        let realign = a.delay.len() != b.delay.len();
        if !realign {
            std::mem::swap(&mut a.delay, &mut b.delay);
            std::mem::swap(&mut a.filled, &mut b.filled);
            std::mem::swap(&mut a.pending, &mut b.pending);
        }
        let (Some(prev), Some(next)) = (&mut a.route, &mut b.route) else {
            return realign || a.route.is_some() || b.route.is_some();
        };
        if let (Some(left), Some(right)) = (&prev.live, &next.live)
            && Arc::ptr_eq(left, right)
        {
            std::mem::swap(prev, next);
            next.release(self.clock.phase % BLOCK, |hit| {
                hit.track = j;
                let Some(id) = hit.note else { return false };
                let Some(e) = score.find(id) else { return true };
                hit.off = e.hit.off;
                e.hit.track != j || e.hit.pitch != hit.pitch || e.start >= beat || hit.off <= beat
            });
            if realign {
                next.resend();
            }
            return realign;
        }
        true
    }

    pub(super) fn held(&self) -> bool {
        self.active.iter().any(|&i| {
            self.lanes[i]
                .route
                .as_ref()
                .is_some_and(|r| !r.held.is_empty())
        })
    }

    pub(super) fn instrument(&self, i: usize) -> bool {
        self.lanes[i].route.as_ref().is_some_and(|r| r.instrument)
    }

    pub(super) fn strike(&mut self, hit: Trigger) -> bool {
        self.armed = true;
        self.tail = 0;
        let Some(route) = &mut self.lanes[hit.track].route else {
            return false;
        };
        let time = self.clock.phase % BLOCK;
        if hit.note.is_some() && route.held.iter().any(|n| n.hit.note == hit.note) {
            return route.instrument;
        }
        if route.held.len() == POLYPHONY {
            route.off(0, time);
        }
        let token = route.next;
        route.next = route.next.wrapping_add(1) & i32::MAX;
        route.event(token, hit.pitch, hit.velocity, time);
        route.held.push(Held { hit, token });
        route.instrument
    }

    pub(super) fn note_off(&mut self, i: usize, pitch: u8) {
        if let Some(route) = &mut self.lanes[i].route {
            route.release(self.clock.phase % BLOCK, |h| {
                h.note.is_none() && h.pitch == pitch
            });
        }
    }

    pub(super) fn release_track(&mut self, i: usize) {
        if let Some(route) = &mut self.lanes[i].route {
            route.release(self.clock.phase % BLOCK, |h| h.note.is_some());
        }
    }

    pub(super) fn release_score(&mut self) {
        for lane in &mut self.lanes {
            if let Some(route) = &mut lane.route {
                route.release(self.clock.phase % BLOCK, |h| h.note.is_some());
            }
        }
    }

    pub(super) fn delayed(&self, beat: f64) -> f64 {
        if self.clock.frames == 0 {
            beat
        } else if self.clock.frames < self.clock.beats.len() as u64 {
            self.clock.beats[0]
        } else {
            self.clock.beats[self.clock.phase]
        }
    }

    pub(super) fn process(
        &mut self,
        buses: &mut Mix,
        project: &Project,
        beat: f64,
        playing: bool,
        click: f32,
    ) -> (f64, f32) {
        if playing {
            self.armed = true;
            self.tail = 0;
        } else if !self.armed {
            return (beat, click);
        } else if !self.held() {
            self.tail += 1;
            if self.tail >= self.max_tail {
                self.reset();
                return (beat, click);
            }
        }
        let delayed = self.delayed(beat);
        let Clock {
            phase,
            seq,
            frames,
            beats,
            clicks,
        } = self.clock.as_mut();
        let delay = beats.len();
        let ready = *frames >= delay as u64;
        let offset = *phase % BLOCK;
        let start = *phase - offset;
        let delayed_click = if ready { clicks[*phase] } else { 0. };
        beats[*phase] = beat;
        clicks[*phase] = click;
        buses.process_inputs(|i, bus| {
            let lane = &mut self.lanes[i];
            let input = *bus;
            if offset == 0
                && *frames >= DELAY as u64
                && let Some(route) = &mut lane.route
                && let Some(link) = &route.live
                && let Some(port) = &mut route.endpoint
                && let Some(latency) = route.latency
                && let Some(wet) = link.read(port, seq.wrapping_sub(3))
            {
                store_wet(&mut lane.delay, start, DELAY + latency, &wet);
            }
            *bus = if ready && lane.filled == delay {
                lane.delay[*phase]
            } else {
                SILENCE
            };
            if self.tail + BLOCK > self.max_tail {
                let fade = (self.max_tail - self.tail) as f32 / BLOCK as f32;
                *bus = bus.map(|x| x * fade);
            }
            if i == 0 {
                self.first = *bus;
            }
            lane.delay[*phase] = input;
            lane.filled = (lane.filled + 1).min(delay);
            let Some(route) = &mut lane.route else {
                lane.pending = if input == SILENCE {
                    lane.pending.saturating_sub(1)
                } else {
                    delay
                };
                if lane.pending == 0 {
                    lane.filled = 0;
                }
                return lane.pending > 0;
            };
            if offset == 0 {
                route.block.beat = beat;
                route.block.playing = playing;
                route.block.bpm = project.bpm_at(beat);
                route.block.seconds = project.seconds_at(beat);
                route.block.motion = project.tracks[i].value_at(Param::Motion, beat);
            }
            route.block.frames[offset] = input;
            if offset + 1 == BLOCK {
                let mut reset = route.overflow;
                if let Some(link) = &route.live {
                    if route.endpoint.is_none() {
                        route.endpoint = link.take_endpoint();
                    }
                    reset |= route
                        .endpoint
                        .as_mut()
                        .is_none_or(|port| !port.submit(*seq, &route.block));
                } else if let Some(worker) = &mut route.offline
                    && self.error.is_none()
                {
                    if reset {
                        self.error = Some(anyhow::anyhow!("Too many plug-in events at once"));
                    } else {
                        match worker.process(&route.block) {
                            Ok(wet) => {
                                store_wet(&mut lane.delay, start, route.latency.unwrap_or(0), &wet)
                            }
                            Err(err) => {
                                self.error = Some(err.context(project.tracks[i].name.clone()))
                            }
                        }
                    }
                }
                route.block.count = 0;
                route.block.reset = reset;
                if reset {
                    route.resend();
                }
            }
            false
        });
        if offset + 1 == BLOCK {
            *seq = seq.wrapping_add(1);
        }
        *phase = (*phase + 1) % delay;
        *frames = frames.saturating_add(1);
        (delayed, delayed_click)
    }

    pub(super) fn release_due(&mut self, now: f64) {
        for &i in &self.active {
            if let Some(route) = &mut self.lanes[i].route {
                route.release(self.clock.phase % BLOCK, |h| h.off <= now);
            }
        }
    }
}

pub fn print_plugins(project: &Project, track: u64, rate: u32) -> Result<cadence_core::Sample> {
    project.validate()?;
    ensure!((8000..=192000).contains(&rate), "Unsupported print rate");
    let mut copy = project.clone();
    copy.tracks.retain(|t| t.id == track);
    copy.midi = Default::default();
    copy.reconcile_sources(project);
    copy.require_audio()?;
    let source = copy.tracks.first_mut().context("Select a track to print")?;
    ensure!(
        source.plugins.iter().any(|s| !s.bypass),
        "Turn on at least one plug-in to print"
    );
    source.muted = false;
    source.routing = Default::default();
    let name = format!(
        "{} · Print",
        source.name.chars().take(54).collect::<String>()
    );
    let count = (project.seconds_at(project.length) * rate as f64).ceil() as usize;
    ensure!(
        project.sample_frames().saturating_add(count) <= cadence_core::MAX_SAMPLE_FRAMES,
        "Not enough embedded audio space. Export aligned stems instead."
    );
    let mut result = cadence_core::Sample {
        disk: None,
        name,
        sample_rate: rate,
        frames: Vec::with_capacity(count),
    };
    let mut render = Renderer::new(Plan::new(Arc::new(copy), rate as f32), rate as f32, true);
    render.plan.check_bounce()?;
    render.play();
    render.prime_plugins()?;
    let mut high = 0f32;
    for i in 0..count {
        if i.is_multiple_of(8192) {
            render.check_media()?;
            render.check_plugins()?;
        }
        render.frame();
        let tap = render
            .plan
            .plugins
            .as_ref()
            .context("No active plug-in")?
            .first;
        high = high.max(peak(tap));
        ensure!(high <= 4., "Lower plug-in output before printing");
        result.frames.push(tap);
    }
    render.check_media()?;
    render.check_plugins()?;
    ensure!(high > 1e-6, "No sound to print. Add notes or audio first.");
    Ok(result)
}

impl Plan {
    pub(crate) fn live(project: Arc<Project>, rate: u32, pool: &mut Pool) -> Self {
        let mut plan = Self::new(project, rate as f32);
        pool.prepare(&plan.project, rate, plan.plugins.as_deref_mut());
        plan
    }
}

impl Renderer {
    pub(crate) fn prime_plugins(&mut self) -> Result<()> {
        let Some(board) = &mut self.plan.plugins else {
            return Ok(());
        };
        ensure!(
            self.offline,
            "Plug-in pre-roll is for offline rendering only"
        );
        for (lane, track) in board.lanes.iter_mut().zip(&self.plan.project.tracks) {
            if let Some(route) = &mut lane.route {
                let latency = route.latency.context(EXCESS_LATENCY)?;
                route.offline = Some(
                    Worker::open(&track.plugins, self.sr as u32, latency).with_context(|| {
                        format!("{} · plug-in unavailable; restore or bypass it", track.name)
                    })?,
                );
            }
        }
        for _ in 0..board.clock.beats.len() {
            self.frame();
        }
        self.check_plugins()
    }

    pub(crate) fn check_plugins(&mut self) -> Result<()> {
        if let Some(e) = self.plan.plugins.as_mut().and_then(|b| b.error.take()) {
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unavailable(kind: PluginKind) -> Project {
        let mut song = Project::blank("Missing");
        song.tracks[0].plugins.push(Plugin {
            id: "2".repeat(64),
            name: "Unregistered".into(),
            kind,
            bypass: false,
            wet: 1.,
            params: vec![],
        });
        song
    }

    #[test]
    fn non_block_latencies_align_live_offline_and_dry_fallback() {
        for latency in [0, 1, 111, 256, 257, 8820, 9600] {
            let delay = DELAY + 9600_usize.next_multiple_of(BLOCK);
            let mut live = vec![SILENCE; delay];
            let mut offline = live.clone();
            let raw = |t: usize| [t as f32 + 1., -(t as f32)];
            let process = |time: usize| {
                std::array::from_fn(|j| {
                    (time + j)
                        .checked_sub(latency)
                        .map_or(SILENCE, |t| raw(t).map(|x| x * 0.5))
                })
            };
            let usage = allocation_counter::measure(|| {
                for t in 0..delay * 4 {
                    let phase = t % delay;
                    if t.is_multiple_of(BLOCK) && t >= DELAY && t - DELAY != delay {
                        store_wet(&mut live, phase, DELAY + latency, &process(t - DELAY));
                    }
                    if let Some(dry) = t.checked_sub(delay) {
                        let wet = raw(dry).map(|x| x * 0.5);
                        let late = (dry + latency) / BLOCK == delay / BLOCK;
                        assert_eq!(live[phase], if late { raw(dry) } else { wet });
                        assert_eq!(offline[phase], wet);
                    }
                    live[phase] = raw(t);
                    offline[phase] = raw(t);
                    if (t + 1).is_multiple_of(BLOCK) {
                        store_wet(
                            &mut offline,
                            phase + 1 - BLOCK,
                            latency,
                            &process(t + 1 - BLOCK),
                        );
                    }
                }
            });
            assert_eq!(usage.count_total, 0);
        }
    }

    #[test]
    fn absent_instrument_never_executes_or_substitutes_a_builtin() {
        let song = unavailable(PluginKind::Instrument);
        let mut pool = Pool::default();
        let mut render = Renderer::new(
            Plan::live(Arc::new(song.clone()), 48000, &mut pool),
            48000.,
            false,
        );
        assert!(pool.status(1).unwrap().error.is_some());
        render.note_on(1, 60, 0.8);
        assert!((0..5000).all(|_| render.frame() == SILENCE));
        assert!(crate::listen(&song, 0., 1., false).is_err());
        assert!(print_plugins(&song, 1, 48000).is_err());
    }

    #[test]
    fn failed_live_insert_is_aligned_dry_without_allocations_or_stalls() {
        let mut song = unavailable(PluginKind::Effect);
        let mut pool = Pool::default();
        let mut live = Renderer::new(
            Plan::live(Arc::new(song.clone()), 48000, &mut pool),
            48000.,
            false,
        );
        let mut replacement = Plan::live(Arc::new(song.clone()), 48000, &mut pool);
        song.tracks[0].plugins.clear();
        let mut dry = Renderer::new(Plan::new(Arc::new(song), 48000.), 48000., false);
        let usage = allocation_counter::measure(|| {
            live.note_on(1, 60, 0.8);
            dry.note_on(1, 60, 0.8);
            for _ in 0..DELAY {
                assert_eq!(live.frame(), SILENCE);
            }
            for _ in 0..5120 {
                assert_eq!(live.frame(), dry.frame());
            }
            live.replace(&mut replacement);
            live.note_off(1, 60);
            live.panic();
            for _ in 0..1024 {
                live.frame();
            }
        });
        assert_eq!(usage.count_total, 0);
    }
}
