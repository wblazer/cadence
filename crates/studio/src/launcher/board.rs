use super::*;

#[derive(Default)]
pub struct Scene {
    pub start: Option<f64>,
    pub clips: Vec<(usize, u64)>,
}

impl Scene {
    pub fn pad(&self, row: usize) -> Option<u64> {
        let i = self
            .clips
            .binary_search_by_key(&row, |&(index, _)| index)
            .ok()?;
        Some(self.clips[i].1)
    }

    pub fn playable(&self, board: &Board, p: &Project) -> Vec<u64> {
        self.clips
            .iter()
            .filter_map(|&(_, id)| {
                let (t, c) = board.clip(p, id)?;
                board.playable(t, c).then_some(id)
            })
            .collect()
    }
}

pub struct Board {
    pub scenes: Vec<Scene>,
    pub rows: Vec<usize>,
    pub columns: usize,
    clips: HashMap<u64, (usize, usize)>,
    unavailable: HashSet<u64>,
    muted: HashSet<u64>,
}

impl Board {
    pub fn new(p: &Project) -> Self {
        let mut rows = vec![];
        let mut clips = HashMap::new();
        let mut unavailable = HashSet::new();
        let mut order = vec![];
        for (i, t) in p
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.clips.is_empty())
        {
            rows.push(i);
            for (k, c) in t.clips.iter().enumerate() {
                clips.insert(c.id, (i, k));
                order.push((c.start, i, c.id));
                if c.takes.is_some()
                    || c.audio
                        .is_some_and(|a| p.sample(a.source).is_none_or(|s| s.missing()))
                    || c.audio.is_none() && c.notes.iter().all(|n| n.velocity <= 0.)
                {
                    unavailable.insert(c.id);
                }
            }
        }
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut scenes: Vec<Scene> = vec![];
        let mut column = 0;
        let mut index = 0;
        let mut previous = None;
        for (start, row, clip) in order {
            if previous.is_none_or(|(at, _)| at != start) {
                column = scenes.len();
            }
            index = if previous == Some((start, row)) {
                index + 1
            } else {
                column
            };
            if index == scenes.len() {
                scenes.push(Scene {
                    start: Some(start),
                    clips: vec![],
                });
            }
            scenes[index].clips.push((row, clip));
            previous = Some((start, row));
        }
        let muted = p
            .tracks
            .iter()
            .zip(p.audible_tracks())
            .filter_map(|(t, on)| (!on).then_some(t.id))
            .collect();
        Self {
            rows,
            columns: scenes.len(),
            scenes,
            clips,
            unavailable,
            muted,
        }
    }

    pub fn clip<'a>(&self, p: &'a Project, id: u64) -> Option<(&'a Track, &'a Clip)> {
        let &(row, index) = self.clips.get(&id)?;
        let track = p.tracks.get(row)?;
        let clip = track.clips.get(index)?;
        (clip.id == id).then_some((track, clip))
    }

    pub fn muted(&self, t: &Track) -> bool {
        self.muted.contains(&t.id)
    }

    pub fn playable(&self, t: &Track, c: &Clip) -> bool {
        !self.muted(t) && !c.muted && !self.unavailable.contains(&c.id)
    }

    pub fn snapshot(&mut self, clips: Vec<(usize, u64)>) -> Result<()> {
        ensure!(!clips.is_empty(), "Play a combination before saving a mix");
        ensure!(
            clips.len()
                + self.scenes[self.columns..]
                    .iter()
                    .map(|s| s.clips.len())
                    .sum::<usize>()
                <= MAX_CLIPS,
            "No more room for snapshots in this jam"
        );
        self.scenes.push(Scene { start: None, clips });
        Ok(())
    }
}

impl Studio {
    pub(crate) fn launcher_info(&self, offset: usize, limit: usize) -> Result<Value> {
        ensure!((1..=256).contains(&limit), "limit must be 1–256");
        let p = self.session.project();
        let built;
        let j = self.launcher.jam.as_ref();
        let board = match j {
            Some(j) => &j.board,
            None => {
                built = Board::new(p);
                &built
            }
        };
        let mut data = self.launcher.summary();
        let beat = self.status.beat;
        let scenes:Vec<_> = board.scenes.iter().enumerate().skip(offset).take(limit)
            .map(|(i,s)| json!({"scene":i+1,"start":s.start,"clips":s.clips.iter().map(|x|x.1).collect::<Vec<_>>() })).collect();
        let tracks:Vec<_> = board.rows.iter().skip(offset).take(limit).map(|&i|{
            let t = &p.tracks[i];
            let (live,queued) = j.map_or((None,None),|j| j.state(p,t.id,beat));
            json!({"track":t.id,"name":t.name,"silent":board.muted(t),"playing":live.map(Step::info),"queued":queued.map(Step::info)})
        }).collect();
        let clips:Vec<_> = board.rows.iter().flat_map(|&i|{
            let t = &p.tracks[i];
            t.clips.iter().map(move |c| (t,c))
        }).skip(offset).take(limit).map(|(t,c)| {
            json!({"clip":c.id,"track":t.id,"name":c.name,"playable":board.playable(t,c),
                "start":c.start,"length":c.length,"audio_seconds":c.audio.map(|_| p.duration(c.start,c.length))})
        }).collect();
        let count = board
            .clips
            .len()
            .max(board.scenes.len())
            .max(board.rows.len());
        let next = offset.saturating_add(limit);
        data["beat"] = beat.into();
        data["position"] = p.stamp(beat).into();
        data["playing"] = self.status.playing.into();
        data["scene_list"] = scenes.into();
        data["track_list"] = tracks.into();
        data["pads"] = clips.into();
        data["next_offset"] = json!((next < count).then_some(next));
        Ok(data)
    }
}
