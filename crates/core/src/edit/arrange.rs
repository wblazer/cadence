use super::*;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClipAction {
    Move {
        #[serde(default)]
        beats: f64,
        #[serde(default)]
        rows: isize,
    },
    Duplicate {
        beats: f64,
        #[serde(default)]
        rows: isize,
    },
    Paste {
        beat: f64,
        track: u64,
    },
    Resize {
        beats: f64,
    },
    Mute {
        muted: bool,
    },
    Delete,
    Split {
        beat: f64,
    },
    Isolate {
        start: f64,
        end: f64,
    },
}

struct Item {
    row: usize,
    clip: Clip,
    seconds: f64,
}

pub struct ClipBundle {
    items: Vec<Item>,
    sources: Vec<Media>,
}

impl ClipBundle {
    pub fn capture(project: &Project, clips: &[u64]) -> Result<Self> {
        let selected = project.selected_clips(clips)?;
        let mut sources = HashSet::new();
        let items = selected
            .into_iter()
            .map(|(row, c)| {
                if let Some(a) = c.audio {
                    sources.insert(a.source);
                    sources.extend(a.original.map(|o| o.source));
                }
                if let Some(takes) = &c.takes {
                    sources.extend(takes.sources());
                }
                Item {
                    row,
                    clip: c.clone(),
                    seconds: project.duration(c.start, c.length),
                }
            })
            .collect();
        let sources = project
            .media
            .iter()
            .filter(|m| sources.contains(&m.id))
            .cloned()
            .collect();
        Ok(Self { items, sources })
    }

    pub fn paste(&self, session: &Session, beat: f64, track: u64) -> Result<Change> {
        ensure!(
            session.variation().is_none(),
            "Keep or discard the take before pasting"
        );
        let source = session.project();
        let mut next = (**source).clone();
        let mut ids = Allocator::new(session.next_id().max(source.next_id()), &[]);
        self.place(&mut next, &mut ids, beat, track)?;
        next.check_size()?;
        source.finish_change(next, ids)
    }

    fn place(
        &self,
        project: &mut Project,
        ids: &mut Allocator,
        beat: f64,
        track: u64,
    ) -> Result<()> {
        let row = project
            .tracks
            .iter()
            .position(|t| t.id == track)
            .context("Choose a destination track")?;
        let first = self
            .items
            .iter()
            .map(|i| i.row)
            .min()
            .context("No clips to paste")?;
        let start = self
            .items
            .iter()
            .map(|i| i.clip.start)
            .reduce(f64::min)
            .unwrap();
        let mut remap = HashMap::new();
        for source in &self.sources {
            let id = if let Some(item) = project
                .media
                .iter()
                .find(|m| Arc::ptr_eq(&m.sample, &source.sample))
            {
                item.id
            } else {
                let id = ids.id(None)?;
                project.media.push(Media {
                    id,
                    sample: source.sample.clone(),
                });
                id
            };
            remap.insert(source.id, id);
        }
        for item in &self.items {
            let mut c = item.clip.clone();
            ids.copy_clip(&mut c, None)?;
            if let Some(takes) = &mut c.takes {
                Arc::make_mut(takes).remap(&remap);
            }
            if let Some(a) = &mut c.audio {
                a.source = *remap
                    .get(&a.source)
                    .context("The source audio is unavailable")?;
                a.original = a.original.and_then(|mut o| {
                    o.source = *remap.get(&o.source)?;
                    (o.source != a.source).then_some(o)
                });
            }
            project.place_clip(
                row + (item.row - first),
                c,
                beat + (item.clip.start - start),
                item.seconds,
            )?;
        }
        Ok(())
    }
}

impl Project {
    pub fn selected_clips(&self, clips: &[u64]) -> Result<Vec<(usize, &Clip)>> {
        ensure!(!clips.is_empty(), "Select clips first");
        let mut live = HashMap::new();
        for (row, t) in self.tracks.iter().enumerate() {
            for c in &t.clips {
                live.insert(c.id, (row, c));
            }
        }
        clips
            .iter()
            .map(|id| {
                live.remove(id)
                    .with_context(|| format!("Missing or repeated clip {id}"))
            })
            .collect()
    }

    fn place_clip(&mut self, row: usize, mut c: Clip, start: f64, seconds: f64) -> Result<()> {
        ensure!(
            (0. ..MAX_BEATS).contains(&start),
            "Move the selection inside the song"
        );
        c.start = start;
        if c.audio.is_some() && self.duration(c.start, c.length) != seconds {
            c.length = self.beat_span(start, seconds);
        }
        self.extend_to(start + c.length);
        self.tracks
            .get_mut(row)
            .context("Not enough tracks for this selection")?
            .clips
            .push(c);
        Ok(())
    }

    pub(super) fn arrange(
        &mut self,
        clips: &[u64],
        action: ClipAction,
        ids: &mut Allocator,
    ) -> Result<()> {
        use ClipAction::*;
        let selected = self.selected_clips(clips)?;
        match action {
            Paste { beat, track } => {
                ClipBundle::capture(self, clips)?.place(self, ids, beat, track)?
            }
            Move { beats, rows } | Duplicate { beats, rows } => {
                let copy = matches!(action, Duplicate { .. });
                let mut items = Vec::with_capacity(clips.len());
                for (row, c) in selected {
                    let row = row
                        .checked_add_signed(rows)
                        .context("Not enough tracks above the selection")?;
                    let mut clip = c.clone();
                    if copy {
                        ids.copy_clip(&mut clip, None)?;
                    }
                    items.push(Item {
                        row,
                        clip,
                        seconds: self.duration(c.start, c.length),
                    });
                }
                if !copy {
                    self.detach_clips(clips, rows != 0);
                }
                for item in items {
                    let start = item.clip.start + beats;
                    self.place_clip(item.row, item.clip, start, item.seconds)?;
                }
            }
            Mute { muted } => {
                let selected: HashSet<_> = clips.iter().copied().collect();
                for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
                    if selected.contains(&c.id) {
                        c.muted = muted;
                    }
                }
            }
            Delete => self.detach_clips(clips, true),
            Resize { beats } => {
                let lengths: Vec<_> = selected
                    .iter()
                    .map(|(_, c)| (c.id, c.length + beats))
                    .collect();
                for (clip, length) in lengths {
                    self.apply_one(
                        &Edit::Clip {
                            clip,
                            length: Some(length),
                            track: None,
                            start: None,
                            name: None,
                            muted: None,
                            audio: None,
                        },
                        ids,
                        &[],
                    )?;
                }
            }
            Split { beat } | Isolate { start: beat, .. } => {
                let end = if let Isolate { end, .. } = action {
                    ensure!(
                        end > beat && end <= self.length,
                        "Choose a range inside the song"
                    );
                    Some(end)
                } else {
                    None
                };
                ensure!(
                    (0. ..self.length).contains(&beat),
                    "Choose a cut inside the song"
                );
                let mut cuts = Vec::new();
                for (_, c) in selected {
                    for cut in end.into_iter().chain([beat]) {
                        if cut > c.start + 1e-9 && cut < c.start + c.length - 1e-9 {
                            cuts.push(Edit::Split {
                                clip: c.id,
                                beat: cut,
                                id: None,
                            });
                        }
                    }
                }
                ensure!(
                    end.is_some() || !cuts.is_empty(),
                    "Place the playhead inside a selected clip"
                );
                for cut in cuts {
                    self.apply_one(&cut, ids, &[])?;
                }
            }
        }
        Ok(())
    }

    fn detach_clips(&mut self, clips: &[u64], unpin: bool) {
        let remove: HashSet<_> = clips.iter().copied().collect();
        if unpin && self.midi.clip.is_some_and(|id| remove.contains(&id)) {
            self.midi.clip = None;
        }
        for t in &mut self.tracks {
            t.clips.retain(|c| !remove.contains(&c.id));
        }
    }
}
