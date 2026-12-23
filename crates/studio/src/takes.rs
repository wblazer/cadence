use crate::{Studio, capture::Phase, storage::Job, ui::Modal};
use anyhow::{Context, Result, ensure};
use cadence_core::*;
use serde_json::{Value, json};
use std::{collections::VecDeque, path::Path, sync::Arc};

mod punch;

#[cfg(test)]
pub(crate) mod tests;

pub fn describe(p: &Project, id: u64, offset: usize, limit: usize) -> Result<Value> {
    ensure!((1..=256).contains(&limit), "Request 1–256 takes per page");
    let c = p.clip(id).context("No such clip")?.1;
    let axis = TakeAxis::new(p, c)?;
    let lead = c.audio.unwrap();
    let mut lanes = vec![];
    let mut picks = vec![];
    let (mut n, mut m) = (0, 0);
    if let Some(t) = &c.takes {
        n = t.lanes.len();
        m = t.picks.len();
        for (i, l) in t.lanes.iter().enumerate().skip(offset).take(limit) {
            lanes.push(json!({"lane":i+1,"name":l.name,"audio":l.audio,"seconds":l.seconds,
                "visible":axis.visible(p,l.bounds()),"online":p.sample(l.audio.source).is_some_and(|s|!s.missing())}));
        }
        for pick in t.picks.iter().skip(offset).take(limit) {
            picks.push(json!({"lane":pick.lane,"visible":axis.visible(p,[pick.from,pick.to])}));
        }
    }
    let next = offset.saturating_add(limit);
    Ok(
        json!({"clip":id,"lead":lead,"range":[axis.start,axis.end],"lane_count":n,
        "phrase_count":m,"lanes":lanes,"phrases":picks,"next_offset":(next<n.max(m)).then_some(next),
        "blend_ms":c.takes.as_ref().map(|t|1000.*t.blend/axis.scale.abs())}),
    )
}

pub fn print(root: &Path, p: &Project, id: u64, next: u64) -> Result<(Project, u64)> {
    let (t, c) = p.clip(id).context("Select an audio clip")?;
    ensure!(!c.muted, "Unmute the comp before printing it");
    ensure!(
        next < MAX_ID && p.clip_count() < MAX_CLIPS,
        "No room for a print"
    );
    let name = format!("{} · Print", c.name.chars().take(54).collect::<String>());
    let sample = cadence_audio::print_comp(root, p, id, name.clone())?;
    let mut doc = p.clone();
    doc.clip_mut(id)?.muted = true;
    doc.media.push(Media { id: next, sample });
    let track = doc.track_mut(t.id)?;
    track.clips.push(Clip {
        id: next + 1,
        name,
        start: c.start,
        length: c.length,
        audio: Some(AudioRegion {
            source: next,
            ..Default::default()
        }),
        ..Default::default()
    });
    track
        .clips
        .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    doc.validate()?;
    Ok((doc, next + 1))
}

pub fn regions(p: &Project, clip: &Clip) -> Vec<(usize, [f64; 2])> {
    let Ok(axis) = TakeAxis::new(p, clip) else {
        return vec![];
    };
    let mut parts = vec![];
    if let Some(stack) = &clip.takes {
        for pick in &stack.picks {
            if let Some(span) = axis.visible(p, [pick.from, pick.to]) {
                parts.push((pick.lane, span));
            }
        }
    }
    if axis.scale < 0. {
        parts.reverse();
    }
    let mut cursor = axis.start;
    let mut regions = Vec::with_capacity(2 * parts.len() + 1);
    for (i, [a, b]) in parts {
        if a - cursor > 1e-8 {
            regions.push((0, [cursor, a]));
        }
        regions.push((i, [a, b]));
        cursor = b;
    }
    if axis.end - cursor > 1e-8 {
        regions.push((0, [cursor, axis.end]));
    }
    regions
}

struct Revision {
    stack: Option<Arc<TakeStack>>,
    mute: Option<(u64, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Listen {
    Comp,
    Lane(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Roll {
    Count,
    Backing,
    Off,
}

#[derive(Clone, Copy, Debug)]
pub enum Brush {
    Range,
    Lane(usize),
    Seam {
        left: usize,
        right: usize,
        lo: f64,
        hi: f64,
    },
}

pub struct Editor {
    pub clip: u64,
    pub doc: Arc<Project>,
    original: Arc<Project>,
    playhead: f64,
    pub range: [f64; 2],
    pub view: [f64; 2],
    pub selected: usize,
    pub scroll: usize,
    pub browse: Option<usize>,
    pub align: bool,
    pub mute_source: bool,
    pub listening: Option<Listen>,
    pub solo: bool,
    pub context: bool,
    pub roll: Roll,
    pub cycle: bool,
    pub click: bool,
    pub snap: bool,
    pub paint: Option<(Brush, f64, f64)>,
    pub setup: bool,
    pub confirm: bool,
    pub note: String,
    history: VecDeque<Revision>,
    run: Option<punch::Run>,
}

impl Editor {
    fn new(original: Arc<Project>, clip: u64, playhead: f64) -> Result<Self> {
        let (_, c) = original.clip(clip).context("Choose a lead first")?;
        let axis = TakeAxis::new(&original, c)?;
        ensure!(
            axis.end - axis.start >= 1. / 16.,
            "Choose at least 1/16 beat"
        );
        let view = [axis.start, axis.end];
        let mut range = view;
        let a = axis.start.max(original.loop_start);
        let b = axis.end.min(original.loop_end);
        if original.looping && b - a >= 1. / 16. {
            range = [a, b];
        }
        Ok(Self {
            clip,
            doc: original.clone(),
            original,
            playhead,
            range,
            view,
            selected: 0,
            scroll: 0,
            browse: None,
            align: true,
            mute_source: true,
            listening: None,
            solo: false,
            context: false,
            roll: Roll::Count,
            cycle: true,
            click: false,
            snap: true,
            paint: None,
            setup: false,
            confirm: false,
            note: String::new(),
            history: VecDeque::new(),
            run: None,
        })
    }
    pub fn lead(&self) -> &Clip {
        self.doc.clip(self.clip).unwrap().1
    }
    pub fn axis(&self) -> TakeAxis {
        TakeAxis::new(&self.doc, self.lead()).unwrap()
    }
    pub fn stack(&self) -> Option<&TakeStack> {
        self.lead().takes.as_deref()
    }
    pub fn count(&self) -> usize {
        self.stack().map_or(0, |s| s.lanes.len())
    }
    pub fn changed(&self) -> bool {
        !Arc::ptr_eq(&self.doc, &self.original)
            && self.lead().takes != self.original.clip(self.clip).unwrap().1.takes
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn visible(&self, lane: usize) -> Option<[f64; 2]> {
        if lane == 0 {
            let a = self.axis();
            return Some([a.start, a.end]);
        }
        self.axis()
            .visible(&self.doc, self.stack()?.lane(lane).ok()?.bounds())
    }
    pub fn phrase(&self, lane: usize, range: [f64; 2]) -> Result<CompAction> {
        let [lo, hi] = self.visible(lane).context("Outside this trim")?;
        let start = lo.max(range[0]);
        let end = hi.min(range[1]);
        ensure!(end - start >= MIN_BEAT, "Select a longer recorded phrase");
        Ok(CompAction::Pick { lane, start, end })
    }

    fn revise(&mut self, action: CompAction) -> Result<()> {
        let mute = if let CompAction::Add {
            take, mute: true, ..
        } = action
        {
            Some((take, self.doc.clip(take).context("No such clip")?.1.muted))
        } else {
            None
        };
        let previous = Revision {
            stack: self.lead().takes.clone(),
            mute,
        };
        let doc = Arc::make_mut(&mut self.doc);
        doc.comp(self.clip, action)?;
        if let Err(e) = doc.validate() {
            doc.clip_mut(self.clip)?.takes = previous.stack;
            if let Some((id, muted)) = mute {
                doc.clip_mut(id)?.muted = muted;
            }
            return Err(e);
        }
        self.history.push_back(previous);
        while self.history.len() > 64
            || self
                .history
                .iter()
                .map(|rev| {
                    rev.stack.as_ref().map_or(0, |s| {
                        s.picks.len() * size_of::<TakePick>()
                            + s.lanes.len() * (size_of::<TakeLane>() + 256)
                    })
                })
                .sum::<usize>()
                > 16 * 1024 * 1024
        {
            self.history.pop_front();
        }
        self.note.clear();
        match action {
            CompAction::Add { mute, .. } => {
                self.selected = self.count();
                self.scroll = self.selected.saturating_sub(1);
                self.browse = None;
                self.note = if mute {
                    "Source clip muted · Click its lane to audition"
                } else {
                    "Source left in place · Click its lane to audition"
                }
                .into();
            }
            CompAction::Pick { lane, .. } => self.selected = lane,
            CompAction::Nudge { lane, ms } => {
                self.note = format!("Moved take {lane} by {ms:+} ms");
            }
            CompAction::Blend { .. } => (),
        }
        Ok(())
    }

    fn undo(&mut self) {
        if let Some(r) = self.history.pop_back() {
            let p = Arc::make_mut(&mut self.doc);
            p.clip_mut(self.clip).unwrap().takes = r.stack;
            if let Some((id, mute)) = r.mute {
                p.clip_mut(id).unwrap().muted = mute;
            }
            self.selected = self.selected.min(self.count());
            self.scroll = self.scroll.min(self.count().saturating_sub(1));
            self.note.clear();
        }
    }

    fn preview(&self, mode: Listen) -> Result<Project> {
        let mut p = (*self.doc).clone();
        let (track, _) = p.clip(self.clip).unwrap();
        let id = track.id;
        match mode {
            Listen::Lane(0) => {
                p.clip_mut(self.clip)?.takes = None;
                p.reconcile_sources(&self.doc);
            }
            Listen::Lane(lane) => {
                let action = self.phrase(lane, self.range)?;
                p.comp(self.clip, action)?;
            }
            Listen::Comp => (),
        }
        if self.solo {
            for t in &mut p.tracks {
                t.solo = t.id == id;
            }
        }
        let lead = p.track_mut(id)?;
        if self.solo {
            lead.muted = false;
        }
        lead.clips
            .iter_mut()
            .find(|c| c.id == self.clip)
            .unwrap()
            .muted = false;
        let pad = if self.context { 1. } else { 0. };
        p.loop_start = (self.range[0] - pad).max(0.);
        p.loop_end = (self.range[1] + pad).min(p.length);
        p.looping = true;
        p.metronome = self.click;
        p.validate()?;
        Ok(p)
    }
}

impl Studio {
    pub fn open_takes(&mut self) {
        if self.input.take.is_some() || self.input.editor.is_some() {
            return;
        }
        if let Err(error) = self.ensure_audio_ready() {
            self.error(error.to_string());
            return;
        }
        if self.hand_editing()
            || self.recording.is_some()
            || self.session.variation().is_some()
            || self.busy != 0
        {
            self.error("Finish the edit, comparison or file operation first");
            return;
        }
        let Some(id) = self.selection.clip.filter(|_| self.audio_clip()) else {
            self.error("Select an audio lead to punch or comp");
            return;
        };
        let editor = match Editor::new(self.session.project().clone(), id, self.status.beat) {
            Ok(e) => e,
            Err(e) => {
                self.error(e.to_string());
                return;
            }
        };
        self.open(Modal::Takes);
        if self.ui.modal == Some(Modal::Takes) {
            self.stop(false);
            self.input.editor = Some(editor);
        }
    }

    fn close_takes(&mut self) {
        if let Some(e) = self.input.editor.take() {
            self.stop(false);
            self.input.take = None;
            self.ui.modal = None;
            self.update_engine();
            self.seek(e.playhead);
        }
    }

    pub fn cancel_takes(&mut self) {
        if self
            .input
            .take
            .as_ref()
            .is_some_and(|t| t.phase != Phase::Review)
        {
            self.stop_capture();
            return;
        }
        if let Some(e) = &mut self.input.editor
            && e.changed()
            && !e.confirm
        {
            e.confirm = true;
            self.stop_review();
            return;
        }
        let recorded = self.input.take.is_some();
        self.close_takes();
        if recorded {
            self.message("Takes set aside · WAV in Imports");
        }
    }

    pub fn keep_takes(&mut self) {
        let Some(e) = &self.input.editor else {
            return;
        };
        if !Arc::ptr_eq(&e.original, self.session.project())
            || self.session.variation().is_some()
            || e.run.is_some()
        {
            self.error("Finish recording or restore the original song before keeping");
            return;
        }
        let doc = e.doc.clone();
        let count = e.count();
        match self.session.commit("Comp takes", Author::You, doc) {
            Ok(_) => {
                self.close_takes();
                self.changed();
                self.message(format!("Kept {count} takes · Undo restores the song"));
            }
            Err(e) => self.error(e.to_string()),
        }
    }

    pub fn print_takes(&mut self) {
        let Some(e) = &self.input.editor else { return };
        let clip = e.clip;
        if e.changed() {
            self.error("Keep the comp before printing it");
            return;
        }
        self.close_takes();
        self.schedule(
            Job::PrintComp {
                clip,
                next_id: self.session.next_id(),
            },
            Author::You,
            None,
        );
        self.message("Printing the dry comp…");
    }

    pub fn stop_review(&mut self) {
        if let Some(e) = &mut self.input.editor {
            e.listening = None;
            self.stop(false);
        }
    }

    pub fn hear(&mut self, mode: Listen) {
        let Some(e) = self.input.editor.as_mut() else {
            return;
        };
        if e.listening == Some(mode) && self.status.playing {
            self.stop_review();
            return;
        }
        if let Listen::Lane(i) = mode {
            e.selected = i;
        }
        match e.preview(mode) {
            Ok(p) => {
                e.listening = Some(mode);
                let start = p.loop_start;
                if let Some(engine) = &mut self.engine {
                    engine.update(Arc::new(p));
                    if !self.status.playing {
                        engine.seek(start);
                        engine.play();
                    }
                }
                self.status.playing = true;
                self.notice = None;
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    pub fn revise_takes(&mut self, action: Option<CompAction>) {
        let Some(e) = self.input.editor.as_mut() else {
            return;
        };
        if let Some(action) = action {
            if let Err(err) = e.revise(action) {
                self.error(err.to_string());
                return;
            }
        } else {
            e.undo();
        }
        self.notice = None;
        if self.status.playing {
            e.listening = None;
            self.hear(Listen::Comp);
        }
    }
}
