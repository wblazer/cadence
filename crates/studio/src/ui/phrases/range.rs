use super::*;

fn in_loop(p: &Project) -> Vec<u64> {
    p.tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|c| c.start < p.loop_end - 1e-9 && c.start + c.length > p.loop_start + 1e-9)
        .map(|c| c.id)
        .collect()
}

impl Studio {
    pub(crate) fn select_loop_clips(&mut self) {
        self.select_matching(in_loop(self.project()));
    }

    pub(super) fn isolate_loop(&mut self) {
        if let Err(e) = self.check_phrase_edit() {
            self.error(format!("{e:#}"));
            return;
        }
        let p = self.project();
        let action = ClipAction::Isolate {
            start: p.loop_start,
            end: p.loop_end,
        };
        let edit = Edit::Arrange {
            clips: in_loop(p),
            action,
        };
        let before = self.clip_ids();
        let result = self.session.stage(&[edit], &[]).and_then(|change| {
            self.session
                .commit("Isolate loop", Author::You, change.project)
        });
        match result {
            Ok(changed) => {
                if changed {
                    self.changed();
                }
                self.select_loop_clips();
                if changed {
                    self.remember_phrase(before);
                }
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    pub(super) fn ripple_loop(&mut self, repeat: bool) {
        let p = self.project();
        if !p.conductor.is_empty() {
            self.error("Use Isolate loop to keep the tempo and meter map in place");
            return;
        }
        let mut order = Vec::new();
        let mut push = |start, end| {
            if end > start {
                order.push(form::Block {
                    start,
                    beats: end - start,
                    mute: vec![],
                });
            }
        };
        if repeat {
            push(0., p.loop_end);
            push(p.loop_start, p.length);
        } else {
            push(0., p.loop_start);
            push(p.loop_end, p.length);
        }
        self.act(Command::Form { order });
    }
}
