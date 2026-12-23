use super::{regions::Span, *};
use anyhow::{Context, Result, ensure};
use cadence_core::{Clip, LaunchGrid, MAX_BEATS, MAX_CLIPS, STREAM_PAGE_BYTES};
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::{HashMap, HashSet};

mod buffer;
#[cfg(test)]
mod tests;

const CAPACITY: usize = MAX_CLIPS * 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LaunchMove {
    Fire { clip: u64, once: bool },
    Stop { track: u64 },
    Cancel { track: u64 },
    Finish,
}

#[derive(Clone, Copy, Debug)]
pub struct LaunchReceipt {
    pub action: LaunchMove,
    pub beat: f64,
    pub superseded: bool,
    pub decline: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct Packet {
    action: LaunchMove,
    track: usize,
    source: Option<usize>,
    grid: LaunchGrid,
    count: usize,
}

pub struct LaunchControl {
    pub audio_cache_bytes: usize,
    clips: HashMap<u64, (usize, usize)>,
    tracks: HashMap<u64, usize>,
    commands: Producer<Packet>,
    receipts: Consumer<LaunchReceipt>,
    outstanding: usize,
}

impl LaunchControl {
    pub fn queue(&mut self, moves: &[LaunchMove], grid: LaunchGrid) -> Result<()> {
        ensure!(!self.lost(), "Output changed. Restart the launcher.");
        ensure!(
            !moves.is_empty() && moves.len() <= CAPACITY - self.outstanding,
            "Launcher queue busy. Wait for the next audio block."
        );
        let mut seen = HashSet::new();
        let mut batch = Vec::with_capacity(moves.len());
        for &action in moves {
            let (track, source) = match action {
                LaunchMove::Fire { clip, .. } => {
                    let &(track, index) = self
                        .clips
                        .get(&clip)
                        .context("Unmute or relink this clip first")?;
                    (track, Some(index))
                }
                LaunchMove::Stop { track } | LaunchMove::Cancel { track } => (
                    *self.tracks.get(&track).context("No clips on this track")?,
                    None,
                ),
                LaunchMove::Finish => {
                    ensure!(moves.len() == 1, "Finish the take separately");
                    (0, None)
                }
            };
            ensure!(seen.insert(track), "Choose one clip per track");
            batch.push(Packet {
                track,
                source,
                action,
                grid,
                count: moves.len(),
            });
        }
        self.commands
            .push_entire_slice(&batch)
            .map_err(|_| anyhow::anyhow!("Launcher queue busy"))?;
        self.outstanding += batch.len();
        Ok(())
    }

    pub fn receipt(&mut self) -> Option<LaunchReceipt> {
        let receipt = self.receipts.pop().ok()?;
        self.outstanding -= 1;
        Some(receipt)
    }

    pub fn pending(&self) -> bool {
        self.outstanding > 0
    }

    pub fn lost(&self) -> bool {
        self.commands.is_abandoned()
    }
}

#[derive(Clone, Copy)]
struct Cue {
    beat: f64,
    source: Option<usize>,
    once: bool,
}

struct Run {
    source: usize,
    once: bool,
    origin: f64,
    start: f64,
    cycle: usize,
    end: f64,
    cursor: [usize; 2],
}

impl Run {
    fn new(project: &Project, clip: &Clip, source: usize, start: f64, once: bool) -> Self {
        Self {
            source,
            once,
            origin: start,
            start,
            cycle: 1,
            end: clip.cycle_at(project, start, 1),
            cursor: [0; 2],
        }
    }

    fn wrap(&mut self, p: &Project, source: &Clip, now: f64) {
        self.start = self.end;
        self.cycle += 1;
        self.end = source.cycle_at(p, self.origin, self.cycle);
        if self.end <= now {
            let elapsed = if source.audio.is_some() {
                p.seconds_between(self.origin, now) / p.duration(source.start, source.length)
            } else {
                (now - self.origin) / source.length
            };
            self.cycle = (elapsed.floor() as usize + 1).max(self.cycle + 1);
            self.start = source.cycle_at(p, self.origin, self.cycle - 1);
            self.end = source.cycle_at(p, self.origin, self.cycle);
        }
        self.cursor = [0; 2];
    }

    fn tick(&mut self, p: &Project, track: usize, now: f64, hits: &mut Vec<Trigger>) -> f64 {
        let clip = &p.tracks[track].clips[self.source];
        let mut due = self.end;
        for stream in 0..=usize::from(p.swing > 0.) {
            let shift = stream as f64 * f64::from(p.swing) * 0.15;
            let cursor = &mut self.cursor[stream];
            while let Some(note) = clip.notes.get(*cursor) {
                let raw = self.start + note.start;
                let start = raw + shift;
                if start > now {
                    due = due.min(start);
                    break;
                }
                *cursor += 1;
                let grid = (raw * 4.).round();
                let delayed =
                    p.swing > 0. && grid as i64 & 1 == 1 && (grid - 4. * raw).abs() < 0.25;
                if delayed != (stream == 1) || note.velocity <= 0. || hits.len() == hits.capacity()
                {
                    continue;
                }
                hits.push(Trigger {
                    track,
                    clip: (!clip.performance.is_empty()).then_some(self.source),
                    note: Some(note.id),
                    pitch: note.pitch,
                    velocity: note.velocity,
                    off: (start + note.length).min(self.end),
                    seed: (note.id.wrapping_mul(0x9e3779b97f4a7c15) >> 32) as u32,
                    elapsed: 0.,
                });
            }
        }
        due
    }
}

#[derive(Default)]
struct Lane {
    spans: Vec<Option<Span>>,
    live: Option<Run>,
    queued: Option<Cue>,
    scheduled: bool,
    cut: bool,
}

impl Lane {
    fn current(&self) -> Option<Span> {
        self.spans[self.live.as_ref()?.source]
    }
}

pub(super) struct Deck {
    commands: Consumer<Packet>,
    receipts: Producer<LaunchReceipt>,
    lanes: Vec<Lane>,
    scheduled: Vec<usize>,
    cuts: Vec<usize>,
    hits: Vec<Trigger>,
    audio: Vec<(Span, f64)>,
    buffer: buffer::Buffer,
    started: bool,
    due: f64,
    end: f64,
}

impl Plan {
    pub(crate) fn launcher_backing(project: &Project) -> Arc<Project> {
        let mut backing = project.clone();
        backing.length = MAX_BEATS;
        backing.looping = false;
        for clip in backing.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            clip.muted = true;
            clip.notes
                .sort_unstable_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        }
        Arc::new(backing)
    }

    pub(crate) fn enable_launcher(&mut self, project: &Project, sr: f32) -> LaunchControl {
        let (commands, incoming) = RingBuffer::new(CAPACITY);
        let (outgoing, receipts) = RingBuffer::new(CAPACITY);
        let mut clips = HashMap::new();
        let mut tracks = HashMap::new();
        let mut lanes = Vec::with_capacity(project.tracks.len());
        let by_id = project
            .media
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();
        let mut audio_lanes = 0;
        for (i, t) in project.tracks.iter().enumerate() {
            let mut lane = Lane::default();
            if !t.clips.is_empty() {
                tracks.insert(t.id, i);
            }
            for (index, c) in t.clips.iter().enumerate() {
                if self.mix.parked(i) || c.takes.is_some() || c.muted {
                    lane.spans.push(None);
                    continue;
                }
                let span = Span::launch(project, i, c, &by_id, sr);
                if c.audio.is_none() || span.is_some() {
                    clips.insert(c.id, (i, index));
                }
                lane.spans.push(span);
            }
            audio_lanes += usize::from(lane.spans.iter().any(Option::is_some));
            lanes.push(lane);
        }
        let buffer = buffer::Buffer::new(project, &lanes);
        let audio_cache_bytes = buffer.limit * STREAM_PAGE_BYTES;
        self.cache = Cache::prepare(buffer.limit, disk_keys(&self.project, &self.mix));
        self.voice_pool = Vec::with_capacity((project.note_count() + BASE_VOICES).min(VOICE_LIMIT));
        self.deck = Some(Box::new(Deck {
            commands: incoming,
            receipts: outgoing,
            lanes,
            scheduled: Vec::with_capacity(tracks.len()),
            cuts: Vec::with_capacity(tracks.len()),
            hits: Vec::with_capacity(VOICE_LIMIT),
            audio: Vec::with_capacity(audio_lanes),
            buffer,
            started: false,
            due: 0.,
            end: MAX_BEATS,
        }));
        LaunchControl {
            audio_cache_bytes,
            clips,
            tracks,
            commands,
            receipts,
            outstanding: 0,
        }
    }
}

impl Deck {
    pub(super) fn expression_beat(&self, track: usize, beat: f64, clip: &Clip) -> f64 {
        self.lanes[track]
            .live
            .as_ref()
            .map_or(beat, |live| clip.start + (beat - live.start).max(0.))
    }

    fn accept(
        &mut self,
        project: &Project,
        beat: f64,
        reader: &mut Reader,
        frames: usize,
        sr: f32,
    ) -> bool {
        let mut remaining = self.commands.slots();
        if remaining > 0 {
            reader.pump();
        }
        let was_started = self.started;
        while remaining > 0 {
            let Ok(&first) = self.commands.peek() else {
                break;
            };
            let at = first.grid.boundary(project, beat).min(MAX_BEATS);
            let Ok(batch) = self.commands.read_chunk(first.count) else {
                break;
            };
            let (a, b) = batch.as_slices();
            let Some(result) = self.buffer.prepare(
                project,
                reader,
                &self.lanes,
                (a, b),
                frames,
                sr as usize / 2,
            ) else {
                break;
            };
            for &packet in a.iter().chain(b) {
                let action = packet.action;
                let mut superseded = false;
                if result.is_ok() {
                    if action == LaunchMove::Finish {
                        self.end = at;
                    } else {
                        let lane = &mut self.lanes[packet.track];
                        if let Some(cue) = lane.queued.take() {
                            superseded = true;
                            self.buffer
                                .release(cue.source.and_then(|i| lane.spans[i]), cue.once);
                        }
                        if !matches!(action, LaunchMove::Cancel { .. }) {
                            lane.queued = Some(Cue {
                                beat: at,
                                source: packet.source,
                                once: matches!(action, LaunchMove::Fire { once: true, .. }),
                            });
                            if !lane.scheduled {
                                lane.scheduled = true;
                                self.scheduled.push(packet.track);
                            }
                            self.started |= packet.source.is_some();
                        }
                    }
                }
                let _ = self.receipts.push(LaunchReceipt {
                    action,
                    beat: at,
                    superseded,
                    decline: result.err(),
                });
            }
            batch.commit_all();
            remaining -= first.count;
            self.due = self.due.min(at);
        }
        self.started && !was_started
    }

    pub(super) fn prime(&self, project: &Project, beat: f64, reader: &mut Reader) -> Primed {
        let mut ready = Primed::READY;
        for &track in &self.scheduled {
            let lane = &self.lanes[track];
            if let Some(cue) = lane.queued
                && let Some(span) = cue.source.and_then(|i| lane.spans[i])
            {
                let primed = span.prime(project, 0., reader, &[]);
                if cue.beat <= beat {
                    ready &= primed;
                }
            }
            if let (Some(span), Some(live)) = (lane.current(), &lane.live) {
                ready &= span.prime(
                    project,
                    project.seconds_between(live.start, beat),
                    reader,
                    &[],
                );
                if !live.once && project.seconds_between(beat, live.end) < 0.12 {
                    span.prime(project, 0., reader, &[]);
                }
            }
        }
        ready
    }

    fn advance(&mut self, p: &Project, now: f64) {
        self.due = self.end;
        self.hits.clear();
        self.audio.clear();
        self.scheduled.retain(|&track| {
            let lane = &mut self.lanes[track];
            let t = &p.tracks[track];
            if let Some(cue) = lane.queued {
                if cue.beat <= now {
                    if let Some(live) = &lane.live {
                        self.buffer.release(lane.current(), live.once);
                        lane.cut = true;
                        self.cuts.push(track);
                    }
                    lane.live = cue
                        .source
                        .map(|index| Run::new(p, &t.clips[index], index, cue.beat, cue.once));
                    lane.queued = None;
                } else {
                    self.due = self.due.min(cue.beat);
                }
            }
            if let Some(live) = &mut lane.live
                && live.end <= now
            {
                if live.once {
                    self.buffer.release(lane.spans[live.source], true);
                    lane.live = None;
                } else {
                    live.wrap(p, &t.clips[live.source], now);
                }
            }
            if let Some(live) = &mut lane.live {
                self.due = self.due.min(live.tick(p, track, now, &mut self.hits));
                if let Some(span) = lane.spans[live.source] {
                    self.audio.push((span, p.seconds_at(live.start)));
                }
            }
            lane.scheduled = lane.live.is_some() || lane.queued.is_some();
            lane.scheduled
        });
    }
}

impl Renderer {
    pub(crate) fn launch_block(&mut self, frames: usize) {
        if let Some(deck) = &mut self.plan.deck
            && deck.accept(
                &self.plan.project,
                self.beat,
                &mut self.reader,
                frames,
                self.sr,
            )
        {
            self.play();
        }
    }

    pub(super) fn launch_frame(&mut self) {
        let now = self.beat + self.step * 0.5;
        let Some(mut deck) = self.plan.deck.take() else {
            return;
        };
        if now >= deck.end {
            self.beat = deck.end;
            self.playing = false;
            if let Some(board) = &mut self.plan.plugins {
                board.release_score();
            }
            for voice in &mut self.voices {
                voice.release();
            }
        } else {
            if let Some(board) = &mut self.plan.plugins {
                board.release_due(now);
            }
            if now >= deck.due {
                deck.advance(&self.plan.project, now);
                if !deck.cuts.is_empty() {
                    for voice in &mut self.voices {
                        if deck.lanes[voice.hit.track].cut && voice.hit.note.is_some() {
                            voice.release();
                        }
                    }
                    for track in deck.cuts.drain(..) {
                        if let Some(board) = &mut self.plan.plugins {
                            board.release_track(track);
                        }
                        deck.lanes[track].cut = false;
                    }
                }
                for hit in deck.hits.iter().take(self.voices.capacity()) {
                    self.strike(*hit);
                }
            }
            if !deck.audio.is_empty() {
                let p = &self.plan.project;
                let seconds = self
                    .time
                    .as_ref()
                    .map_or_else(|| p.seconds_at(self.beat), |t| t.seconds);
                for &(span, start) in &deck.audio {
                    span.sound(
                        p,
                        seconds - start,
                        &mut self.reader,
                        &mut self.plan.mix,
                        &[],
                    );
                }
            }
        }
        self.plan.deck = Some(deck);
    }
}
