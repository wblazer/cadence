use super::{Studio, capturing, settle};
use crate::takes::{Editor, Listen, Roll};
use anyhow::{Context, Result, ensure};
use cadence_core::{CompAction, Project};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const PAGE: usize = 128;
const BINS: usize = 256;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Lead {
    Count,
    Backing,
    Off,
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Comp {
    Open {
        clip: Option<u64>,
    },
    Set {
        range: Option<[f64; 2]>,
        solo: Option<bool>,
        context: Option<bool>,
        click: Option<bool>,
        cycle: Option<bool>,
        lead_in: Option<Lead>,
        lane: Option<usize>,
    },
    Hear {
        lane: Option<usize>,
    },
    Quiet,
    Revise {
        edit: CompAction,
    },
    Undo,
    Punch,
    Stop,
    Aside,
    Keep,
    Print,
    Close {
        #[serde(default)]
        discard: bool,
    },
}

fn editor(studio: &mut Studio) -> Result<&mut Editor> {
    studio
        .input
        .editor
        .as_mut()
        .context("Open a clip's takes first")
}

fn replay(studio: &mut Studio, mode: Listen) -> Result<()> {
    studio.stop_review();
    settle(studio, |s| s.hear(mode))
}

impl Comp {
    pub fn run(self, studio: &mut Studio) -> Result<()> {
        if let Self::Open { clip } = self {
            ensure!(
                studio.input.editor.is_none(),
                "Keep or close the open takes first"
            );
            if let Some(id) = clip {
                let track = studio
                    .session
                    .project()
                    .clip(id)
                    .context("No such clip")?
                    .0
                    .id;
                studio.select(Some(track), Some(id), None, None)?;
            }
            settle(studio, Studio::open_takes)?;
            ensure!(studio.input.editor.is_some(), "Finish the take first");
            return Ok(());
        }
        editor(studio)?;
        let recording = capturing(studio);
        match self {
            Self::Stop => {
                ensure!(recording, "No punch is running");
                studio.stop_capture();
                return Ok(());
            }
            Self::Aside => {
                ensure!(recording, "No punch is running");
                studio.discard_capture();
                return Ok(());
            }
            _ => ensure!(!recording, "Stop the punch first"),
        }
        match self {
            Self::Set {
                range,
                solo,
                context,
                click,
                cycle,
                lead_in,
                lane,
            } => {
                let e = editor(studio)?;
                if let Some([a, b]) = range {
                    let axis = e.axis();
                    ensure!(
                        a >= axis.start - 1e-6 && b <= axis.end + 1e-6 && b - a >= 1. / 16.,
                        "Choose at least 1/16 beat inside the lead"
                    );
                    e.range = [a.max(axis.start), b.min(axis.end)];
                    e.note.clear();
                }
                if let Some(lane) = lane {
                    ensure!(lane <= e.count(), "Choose a valid take number");
                    e.selected = lane;
                    e.scroll = lane.saturating_sub(1);
                }
                e.solo = solo.unwrap_or(e.solo);
                e.context = context.unwrap_or(e.context);
                e.click = click.unwrap_or(e.click);
                e.cycle = cycle.unwrap_or(e.cycle);
                e.roll = match lead_in {
                    Some(Lead::Count) => Roll::Count,
                    Some(Lead::Backing) => Roll::Backing,
                    Some(Lead::Off) => Roll::Off,
                    None => e.roll,
                };
                if range.is_some() {
                    studio.stop_review();
                } else if (solo.is_some() || context.is_some() || click.is_some())
                    && let Some(mode) = editor(studio)?.listening
                {
                    return replay(studio, mode);
                }
                Ok(())
            }
            Self::Hear { lane } => replay(studio, lane.map_or(Listen::Comp, Listen::Lane)),
            Self::Quiet => {
                studio.stop_review();
                Ok(())
            }
            Self::Revise { edit } => {
                let edit = match edit {
                    CompAction::Pick { lane, start, end } => {
                        editor(studio)?.phrase(lane, [start.min(end), start.max(end)])?
                    }
                    edit => edit,
                };
                settle(studio, |s| s.revise_takes(Some(edit)))
            }
            Self::Undo => {
                ensure!(editor(studio)?.can_undo(), "Nothing to undo in these takes");
                settle(studio, |s| s.revise_takes(None))
            }
            Self::Punch => settle(studio, Studio::start_punch),
            Self::Keep => settle(studio, Studio::keep_takes),
            Self::Print => settle(studio, Studio::print_takes),
            Self::Close { discard } => {
                let e = editor(studio)?;
                ensure!(discard || !e.changed(), "Keep or discard these takes first");
                e.confirm = true;
                studio.cancel_takes();
                Ok(())
            }
            Self::Open { .. } | Self::Stop | Self::Aside => Ok(()),
        }
    }
}

pub(super) struct Sheet {
    doc: Arc<Project>,
    clip: u64,
    page: usize,
    state: Value,
}

impl PartialEq for Sheet {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.doc, &other.doc)
            && self.clip == other.clip
            && self.page == other.page
            && self.state == other.state
    }
}

impl Sheet {
    pub fn new(e: &Editor) -> Self {
        let listening = e.listening.map(|mode| match mode {
            Listen::Comp => json!("comp"),
            Listen::Lane(lane) => json!(lane),
        });
        Self {
            doc: e.doc.clone(),
            clip: e.clip,
            page: e.scroll / PAGE * PAGE,
            state: json!({
                "kind":"comp","open":true,"clip":e.clip,"range":e.range,"selected":e.selected,
                "listening":listening,"solo":e.solo,"context":e.context,"click":e.click,"cycle":e.cycle,
                "lead_in":match e.roll {
                    Roll::Count => "count",
                    Roll::Backing => "backing",
                    Roll::Off => "off",
                },
                "changed":e.changed(),"can_undo":e.can_undo(),"note":e.note,"lane_count":e.count(),
            }),
        }
    }

    pub fn encode(&self) -> Value {
        let p = &self.doc;
        let mut state = self.state.clone();
        let Some((_, clip)) = p.clip(self.clip) else {
            return state;
        };
        let Ok(axis) = cadence_core::TakeAxis::new(p, clip) else {
            return state;
        };
        let stack = clip.takes.as_deref();
        let row = |lane: usize| {
            let take = stack.and_then(|s| s.lane(lane).ok());
            let span = match take {
                Some(take) => axis.visible(p, take.bounds()),
                None => Some([axis.start, axis.end]),
            };
            let source = take.map_or(clip.audio, |t| Some(t.audio)).map(|a| a.source);
            let online = source
                .and_then(|id| p.sample(id))
                .is_some_and(|s| !s.missing());
            json!({
                "lane":lane,"name":take.map_or(clip.name.as_str(), |t| &t.name),
                "start":span.map(|s| s[0]),"end":span.map(|s| s[1]),"online":online,
                "peaks":span.filter(|_| online)
                    .map(|span| crate::ui::audio::take_strip(p, clip, lane, span, BINS)),
            })
        };
        let count = stack.map_or(0, |s| s.lanes.len());
        let last = count.min(self.page + PAGE);
        state["name"] = clip.name.as_str().into();
        state["bounds"] = json!([axis.start, axis.end]);
        state["lead"] = row(0);
        state["offset"] = self.page.into();
        state["lanes"] = (self.page + 1..=last).map(row).collect();
        state["blend_ms"] = json!(stack.map_or(0., |s| 1000. * s.blend / axis.scale.abs()));
        state["regions"] = crate::takes::regions(p, clip)
            .into_iter()
            .map(|(lane, [start, end])| json!({"lane":lane,"start":start,"end":end}))
            .collect();
        state
    }
}

pub(super) fn pulse(studio: &Studio) -> Value {
    let Some(e) = &studio.input.editor else {
        return Value::Null;
    };
    let take = studio.input.take.as_ref().filter(|_| capturing(studio));
    let seconds = take.and_then(|t| t.levels).map_or(0., |l| l.seconds);
    let progress = e.progress(seconds).filter(|_| take.is_some());
    json!({
        "clip":e.clip,"phase":take.map(|t| t.phase),"seconds":seconds,
        "level":take.and_then(|t| t.levels).map_or([0.; 2], |l| l.peak),
        "count_left":e.count_left(),
        "pass":progress.map_or(0, |v| if v < 0. { 0 } else if e.cycle { v as u64 + 1 } else { 1 }),
        "progress":progress.map_or(0., |v| if e.cycle { v.max(0.).fract() } else { v.clamp(0., 1.) }),
    })
}
