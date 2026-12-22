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

struct Held {
    hit: Trigger,
    token: i32,
}

struct Route {
    instrument: bool,
    held: Vec<Held>,
    next: i32,
    block: Block,
    live: Option<Arc<Link>>,
    endpoint: Option<live::Endpoint>,
    offline: Option<Worker>,
    overflow: bool,
}

impl Route {
    fn new(track: &Track) -> Self {
        Self {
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
        self.block.count = 0;
        self.block.reset = true;
        self.overflow = false;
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
    beats: [f64; DELAY],
    clicks: [f32; DELAY],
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
        let active = project
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| enabled(t).then_some(i))
            .collect();
        let lanes = project
            .tracks
            .iter()
            .map(|track| Lane {
                delay: vec![SILENCE; DELAY],
                filled: 0,
                pending: 0,
                route: enabled(track).then(|| Box::new(Route::new(track))),
            })
            .collect();
        Some(Box::new(Self {
            lanes,
            active,
            clock: Box::new(Clock {
                frames: 0,
                phase: 0,
                seq: 0,
                beats: [0.; DELAY],
                clicks: [0.; DELAY],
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
        std::mem::swap(&mut self.clock, &mut old.clock);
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
        std::mem::swap(&mut a.delay, &mut b.delay);
        std::mem::swap(&mut a.filled, &mut b.filled);
        std::mem::swap(&mut a.pending, &mut b.pending);
        let (Some(prev), Some(next)) = (&mut a.route, &mut b.route) else {
            return a.route.is_some() || b.route.is_some();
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
            return false;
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

    pub(super) fn release_score(&mut self) {
        for lane in &mut self.lanes {
            if let Some(route) = &mut lane.route {
                route.release(self.clock.phase % BLOCK, |h| h.note.is_some());
            }
        }
    }

    pub(super) fn delayed(&self, beat: f64) -> f64 {
        if self.clock.frames < DELAY as u64 {
            beat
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
        let ready = *frames >= DELAY as u64;
        let offset = *phase % BLOCK;
        let start = *phase - offset;
        let delayed_click = if ready { clicks[*phase] } else { 0. };
        beats[*phase] = beat;
        clicks[*phase] = click;
        buses.process_inputs(|i, bus| {
            let lane = &mut self.lanes[i];
            let input = *bus;
            if offset == 0
                && ready
                && let Some(route) = &mut lane.route
                && let Some(link) = &route.live
                && let Some(port) = &mut route.endpoint
            {
                link.read(
                    port,
                    seq.wrapping_sub(3),
                    &mut lane.delay[start..start + BLOCK],
                );
            }
            *bus = if ready && lane.filled == DELAY {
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
            lane.filled = (lane.filled + 1).min(DELAY);
            let Some(route) = &mut lane.route else {
                lane.pending = if input == SILENCE {
                    lane.pending.saturating_sub(1)
                } else {
                    DELAY
                };
                if lane.pending == 0 {
                    lane.filled = 0;
                }
                return lane.pending > 0;
            };
            if offset == 0 {
                route.block.beat = beat;
                route.block.playing = playing;
                route.block.bpm = project.bpm;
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
                        self.error = Some(anyhow::anyhow!("Too many CLAP events at once"));
                    } else {
                        match worker.process(&route.block) {
                            Ok(wet) => lane.delay[start..start + BLOCK].copy_from_slice(&wet),
                            Err(err) => {
                                self.error = Some(err.context(project.tracks[i].name.clone()))
                            }
                        }
                    }
                }
                route.block.count = 0;
                route.block.reset = reset;
                if reset {
                    route.overflow = false;
                    for j in 0..route.held.len() {
                        let h = &route.held[j];
                        route.event(h.token, h.hit.pitch, h.hit.velocity, 0);
                    }
                }
            }
            false
        });
        if offset + 1 == BLOCK {
            *seq = seq.wrapping_add(1);
        }
        *phase = (*phase + 1) % DELAY;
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
    let source = copy.tracks.first_mut().context("Select a track to print")?;
    ensure!(
        source.plugins.iter().any(|s| !s.bypass),
        "Turn on at least one plug-in to print"
    );
    source.muted = false;
    let name = format!(
        "{} · Print",
        source.name.chars().take(54).collect::<String>()
    );
    let count = (project.length * 60. / project.bpm * rate as f64).ceil() as usize;
    ensure!(
        project.sample_frames().saturating_add(count) <= cadence_core::MAX_SAMPLE_FRAMES,
        "Not enough embedded audio space. Export aligned stems instead."
    );
    let mut result = cadence_core::Sample {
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
            render.check_plugins()?;
        }
        render.frame();
        let tap = render
            .plan
            .plugins
            .as_ref()
            .context("No active CLAP device")?
            .first;
        high = high.max(peak(tap));
        ensure!(high <= 4., "Lower CLAP output before printing");
        result.frames.push(tap);
    }
    render.check_plugins()?;
    ensure!(high > 1e-6, "No sound to print. Add notes or audio first.");
    Ok(result)
}

impl Plan {
    pub(crate) fn live(project: Arc<Project>, rate: u32, pool: &mut Pool) -> Self {
        let mut plan = Self::new(project, rate as f32);
        pool.prepare(&plan.project, rate);
        if let Some(board) = &mut plan.plugins {
            for (lane, track) in board.lanes.iter_mut().zip(&plan.project.tracks) {
                if let Some(route) = &mut lane.route {
                    route.live = pool.get(track.id);
                }
            }
        }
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
                route.offline = Some(Worker::open(&track.plugins, self.sr as u32).with_context(
                    || format!("{} · CLAP unavailable; restore or bypass it", track.name),
                )?);
            }
        }
        for _ in 0..DELAY {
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
