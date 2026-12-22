use crate::studio::{Selection, Studio};
use anyhow::{Context, Result, ensure};
use cadence_audio::{LaunchControl, LaunchMove, LaunchReceipt};
use cadence_core::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

mod board;
pub use board::Board;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct State {
    pub generation: u64,
    pub jam: Option<Jam>,
}

#[derive(Clone, Copy, Default)]
pub struct Step {
    pub clip: Option<u64>,
    pub beat: f64,
    pub once: bool,
}

impl Step {
    pub fn phase(self, p: &Project, c: &Clip, beat: f64) -> f32 {
        let cycles = if c.audio.is_some() {
            p.seconds_between(self.beat, beat) / p.duration(c.start, c.length)
        } else {
            (beat - self.beat) / c.length
        };
        cycles.max(0.).fract() as f32
    }

    fn info(self) -> Value {
        json!({"clip":self.clip,"beat":self.beat,"once":self.once})
    }
}

pub struct Jam {
    pub board: Board,
    pub grid: LaunchGrid,
    pub author: Author,
    pub finishing: bool,
    pub end: Option<f64>,
    pub stopped: bool,
    pub started: bool,
    pub back: f64,
    revision: u64,
    control: LaunchControl,
    log: HashMap<u64, Vec<Step>>,
    entries: usize,
    declined: usize,
    last_decline: Option<&'static str>,
}

impl State {
    pub fn claim(&mut self) {
        if let Some(j) = self.jam.as_mut()
            && j.author == Author::Agent
        {
            j.author = Author::You;
            self.generation += 1;
        }
    }

    pub fn active(&self) -> bool {
        self.jam.is_some()
    }

    pub fn waiting(&self) -> bool {
        self.jam
            .as_ref()
            .is_some_and(|j| !j.stopped && (j.control.pending() || j.started))
    }

    pub fn summary(&self) -> Value {
        let Some(j) = &self.jam else {
            return json!({"active":false,"generation":self.generation});
        };
        json!({
            "active":true,"generation":self.generation,"owner":j.author,"grid":j.grid,
            "phase":j.phase(),"finish_beat":j.end,"return_beat":j.back,
            "awaiting_audio":!j.stopped && j.control.pending(),"events":j.entries,
            "declined_moves":j.declined,"last_decline":j.last_decline,
            "audio_track_limit":null,"audio_cache_bytes":j.control.audio_cache_bytes,
            "scenes":j.board.scenes.len(),"tracks":j.board.rows.len()
        })
    }
}

impl Jam {
    fn phase(&self) -> &'static str {
        if self.stopped {
            "review"
        } else if self.finishing {
            "finishing"
        } else if self.started {
            "performing"
        } else {
            "ready"
        }
    }

    pub fn state(&self, p: &Project, track: u64, beat: f64) -> (Option<Step>, Option<Step>) {
        let Some(events) = self.log.get(&track) else {
            return (None, None);
        };
        let heard = events.partition_point(|e| e.beat < beat);
        let current = events[..heard].last().copied().filter(|e| {
            e.clip
                .and_then(|id| self.board.clip(p, id))
                .is_some_and(|(_, c)| !e.once || c.cycle_at(p, e.beat, 1) > beat)
        });
        if self.stopped {
            (None, None)
        } else {
            (current, events.get(heard).copied())
        }
    }

    pub fn events(&self, track: u64) -> &[Step] {
        self.log.get(&track).map_or(&[], Vec::as_slice)
    }

    fn receipt(&mut self, p: &Project, receipt: LaunchReceipt) {
        let mut step = Step {
            beat: receipt.beat,
            ..Default::default()
        };
        let track = match receipt.action {
            LaunchMove::Finish => {
                self.end = Some(receipt.beat);
                return;
            }
            LaunchMove::Stop { track } | LaunchMove::Cancel { track } => track,
            LaunchMove::Fire { clip, once } => {
                let Some((t, _)) = self.board.clip(p, clip) else {
                    return;
                };
                self.started = true;
                step.clip = Some(clip);
                step.once = once;
                t.id
            }
        };
        let events = self.log.entry(track).or_default();
        if receipt.superseded && events.pop().is_some() {
            self.entries -= 1;
        }
        if !matches!(receipt.action, LaunchMove::Cancel { .. }) {
            self.entries += 1;
            events.push(step);
        }
    }

    fn runs(&self, p: &Project, end: f64) -> Vec<LaunchRun> {
        let mut runs = Vec::new();
        for &i in &self.board.rows {
            let events = self.events(p.tracks[i].id);
            for (n, e) in events.iter().enumerate() {
                let Some(clip) = e.clip else { continue };
                let cut = events.get(n + 1).map_or(end, |next| next.beat.min(end));
                if cut > e.beat {
                    runs.push(LaunchRun {
                        clip,
                        start: e.beat,
                        end: cut,
                        once: e.once,
                    });
                }
            }
        }
        runs
    }

    fn queue(&mut self, moves: &[LaunchMove], grid: Option<LaunchGrid>) -> Result<()> {
        ensure!(
            !self.finishing && !self.stopped,
            "Review the finished jam or start again"
        );
        ensure!(
            self.entries < MAX_NOTES || matches!(moves, [LaunchMove::Finish]),
            "Cue history full. Finish the jam first."
        );
        self.control.queue(moves, grid.unwrap_or(self.grid))
    }

    fn trigger(
        &mut self,
        p: &Project,
        clips: &[u64],
        replace: bool,
        once: bool,
        grid: Option<LaunchGrid>,
    ) -> Result<()> {
        ensure!(
            (1..=self.board.rows.len()).contains(&clips.len()),
            "Choose at least one playable clip, one per track"
        );
        let mut used = HashSet::new();
        let mut moves = vec![];
        for &clip in clips {
            let (track, c) = self.board.clip(p, clip).context("Clip no longer exists")?;
            ensure!(
                self.board.playable(track, c),
                "“{}” is silent. Check mute, solo and media before launching.",
                c.name
            );
            ensure!(used.insert(track.id), "Choose one clip per track");
            moves.push(LaunchMove::Fire { clip, once });
        }
        if replace {
            for &i in &self.board.rows {
                let track = p.tracks[i].id;
                if !used.contains(&track)
                    && (self.log.contains_key(&track) || self.control.pending())
                {
                    moves.push(LaunchMove::Stop { track });
                }
            }
        }
        self.queue(&moves, grid)
    }

    fn stop_rows(
        &mut self,
        p: &Project,
        track: Option<u64>,
        cancel: bool,
        grid: Option<LaunchGrid>,
    ) -> Result<()> {
        ensure!(
            self.started || self.control.pending(),
            "Launch a clip or scene first"
        );
        let moves: Vec<_> = self
            .board
            .rows
            .iter()
            .map(|&i| p.tracks[i].id)
            .filter(|&id| track.is_none_or(|t| t == id))
            .filter(|id| self.log.contains_key(id) || self.control.pending())
            .map(|track| {
                if cancel {
                    LaunchMove::Cancel { track }
                } else {
                    LaunchMove::Stop { track }
                }
            })
            .collect();
        ensure!(!moves.is_empty(), "This track has no cues");
        self.queue(&moves, grid)
    }
}

impl Studio {
    pub fn open_launcher(&mut self) {
        self.perform(LaunchAction::Open);
    }

    pub fn perform(&mut self, action: LaunchAction) {
        self.launcher.claim();
        self.act(Command::Launch {
            generation: self.launcher.generation,
            action,
        });
    }

    fn begin_jam(&mut self, author: Author) -> Result<()> {
        self.ensure_audio_ready()?;
        ensure!(!self.source_active(), "Finish browsing audio first");
        ensure!(
            !self.printing.active(),
            "Wait for the track print to finish first"
        );
        ensure!(
            !self.stretch.active(),
            "Wait for the stretch job to finish first"
        );
        ensure!(
            self.session.variation().is_none()
                && self.input.take.is_none()
                && self.recording.is_none(),
            "Finish recording and keep or discard the pending take first."
        );
        ensure!(
            self.ui.modal.is_none() && !self.hand_editing(),
            "Finish the current edit first"
        );
        ensure!(self.engine.is_some(), "The audio engine is not ready");
        ensure!(
            author == Author::You || !self.status.playing && self.held.is_empty(),
            "Playback is already in use. Wait for the musician to stop."
        );
        let board = Board::new(self.session.project());
        ensure!(
            !board.rows.is_empty(),
            "Add some clips to the timeline first"
        );
        let back = self.status.beat;
        self.stop(true);
        let control = self
            .engine
            .as_mut()
            .unwrap()
            .start_launcher(self.session.project());
        self.launcher.jam = Some(Jam {
            board,
            grid: LaunchGrid::Bar,
            author,
            finishing: false,
            end: None,
            stopped: false,
            started: false,
            back,
            revision: self.session.revision(),
            control,
            log: HashMap::new(),
            entries: 0,
            declined: 0,
            last_decline: None,
        });
        self.ui.launch = Default::default();
        self.ui.meter_active = false;
        Ok(())
    }

    pub(crate) fn launch(
        &mut self,
        generation: u64,
        action: LaunchAction,
        author: Author,
    ) -> Result<Value> {
        ensure!(
            generation == self.launcher.generation,
            "Stale launcher generation. Read launcher again before performing."
        );
        if let Some(j) = &self.launcher.jam {
            ensure!(
                author == Author::You || j.author == Author::Agent,
                "A musician owns the clip launcher. Wait until they return to the timeline."
            );
            ensure!(
                j.revision == self.session.revision(),
                "Source clips changed. Return to the timeline first."
            );
        }
        if matches!(action, LaunchAction::Open) {
            ensure!(!self.launcher.active(), "The clip launcher is already open");
            self.begin_jam(author)?;
        } else {
            let j = self
                .launcher
                .jam
                .as_mut()
                .context("Open the clip launcher first")?;
            let p = self.session.project();
            match action {
                LaunchAction::Open => unreachable!(),
                LaunchAction::Grid { grid } => j.grid = grid,
                LaunchAction::Fire {
                    clips,
                    replace,
                    once,
                    grid,
                } => j.trigger(p, &clips, replace, once, grid)?,
                LaunchAction::Scene { scene, once, grid } => {
                    let index = scene.checked_sub(1).context("Scenes start at one")?;
                    let scene = j.board.scenes.get(index).context("Unknown scene")?;
                    let clips = scene.playable(&j.board, p);
                    j.trigger(p, &clips, true, once, grid)?;
                }
                LaunchAction::Snapshot => {
                    let mut clips = vec![];
                    for &row in &j.board.rows {
                        if let (Some(step), _) = j.state(p, p.tracks[row].id, self.status.beat)
                            && let Some(id) = step.clip
                        {
                            clips.push((row, id));
                        }
                    }
                    j.board.snapshot(clips)?;
                }
                LaunchAction::Stop { track, grid } => j.stop_rows(p, track, false, grid)?,
                LaunchAction::Cancel { track } => j.stop_rows(p, track, true, None)?,
                LaunchAction::Finish { grid } => {
                    ensure!(j.started, "Launch a clip or scene first");
                    ensure!(
                        !j.stopped && (!j.finishing || grid == Some(LaunchGrid::Now)),
                        "Already finishing the jam"
                    );
                    j.control
                        .queue(&[LaunchMove::Finish], grid.unwrap_or(j.grid))?;
                    j.finishing = true;
                }
                LaunchAction::Restart => {
                    ensure!(j.stopped, "Finish this performance before restarting");
                    self.stop(true);
                    let j = self.launcher.jam.as_mut().unwrap();
                    j.control = self
                        .engine
                        .as_mut()
                        .context("No engine")?
                        .start_launcher(self.session.project());
                    j.log.clear();
                    j.started = false;
                    j.finishing = false;
                    j.stopped = false;
                    j.end = None;
                    j.entries = 0;
                    j.declined = 0;
                    j.last_decline = None;
                }
                LaunchAction::Take { end } => {
                    ensure!(j.stopped, "Finish the performance before making take B");
                    let length = j.end.context("Waiting for the audio clock")?;
                    let end = end.unwrap_or(length);
                    ensure!(
                        (MIN_BEAT..=length).contains(&end),
                        "Choose an end beat within the performance"
                    );
                    let edit = Edit::LaunchTake {
                        runs: j.runs(p, end),
                        end,
                    };
                    self.session
                        .propose("Clip launcher", author, vec![edit], &[])?;
                    self.launcher.jam = None;
                    self.stop(false);
                    self.prepare_comparison(Some((0., end)));
                    self.selection = Selection::first(self.session.project());
                    if let Some(c) = self
                        .session
                        .project()
                        .tracks
                        .iter()
                        .find_map(|t| t.clips.first())
                    {
                        self.select(None, Some(c.id), None, Some(Panel::Notes))?;
                    }
                    self.normalize_selection();
                    self.ui.start = 0.;
                    self.ui.beats = end.max(0.25);
                    self.update_engine();
                    self.seek(0.);
                    self.message(
                        "Performance in B · Keep for editable clips or discard to restore A",
                    );
                }
                LaunchAction::Back { discard } => {
                    ensure!(
                        discard || !j.started && (j.stopped || !j.control.pending()),
                        "Finish the jam or confirm discarding it first."
                    );
                    self.return_to_timeline();
                }
            }
        }
        if let Some(j) = &mut self.launcher.jam {
            j.author = author;
        }
        self.launcher.generation += 1;
        Ok(self.launcher.summary())
    }

    fn return_to_timeline(&mut self) {
        let Some(j) = self.launcher.jam.take() else {
            return;
        };
        self.stop(false);
        self.update_engine();
        self.seek(j.back);
        self.message("Timeline restored · Press Space to play");
    }

    pub(crate) fn pump_launcher(&mut self) -> bool {
        let Some(j) = self.launcher.jam.as_mut() else {
            return false;
        };
        if j.revision != self.session.revision() {
            self.return_to_timeline();
            self.launcher.generation += 1;
            self.error("The song changed. Launcher closed without replacing any clips.");
            return true;
        }
        let mut changed = false;
        let mut refused = None;
        while let Some(receipt) = j.control.receipt() {
            changed = true;
            if let Some(reason) = receipt.decline {
                j.declined += 1;
                refused = Some(reason);
                j.last_decline = refused;
            } else {
                j.receipt(self.session.project(), receipt);
            }
        }
        if !j.stopped && j.control.lost() {
            j.stopped = true;
            j.end = Some(self.status.beat);
            self.stop(false);
            self.error("Output changed. Review the captured cues or start again.");
            return true;
        }
        if j.started
            && !self.status.playing
            && !j.stopped
            && !j.control.pending()
            && (j.end.is_some_and(|end| self.status.beat >= end) || self.status.beat >= MAX_BEATS)
        {
            j.end = Some(self.status.beat);
            j.stopped = true;
            changed = true;
        }
        if let Some(reason) = refused {
            self.error(reason);
        }
        changed
    }
}
