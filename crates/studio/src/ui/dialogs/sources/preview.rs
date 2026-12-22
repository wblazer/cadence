use super::*;
use cadence_audio::Status;

impl Studio {
    pub(crate) fn auditioning_source(&self) -> bool {
        self.sources().listening
    }

    pub(crate) fn source_active(&self) -> bool {
        self.auditioning_source() || self.sources().pending.is_some()
    }

    pub(crate) fn pump_sources(&mut self, status: &mut Status) -> bool {
        let playing = status.playing;
        let offset = status.beat;
        if self.auditioning_source() {
            status.beat = self.status.beat;
            status.playing = false;
            status.tracks = std::mem::take(&mut self.status.tracks);
            status.tracks.fill([0.; 2]);
        }
        if self.ui.modal == Some(Modal::Import)
            && self.sources().query != self.ui.dialog.input.text.as_str()
        {
            self.close_sources();
            self.ui.dialog.sources.query = self.ui.dialog.input.text.to_string();
            self.ui.dialog.sources.first = 0;
            return true;
        }
        let b = &mut self.ui.dialog.sources;
        if let Some(ticket) = &b.pending {
            let percent = ticket.percent();
            return std::mem::replace(&mut b.percent, percent) != percent;
        }
        if !b.listening {
            return false;
        }
        let tick = (b.offset * 10.) as u64;
        b.offset = offset;
        if !playing {
            self.stop_source();
            self.ui.dialog.sources.offset = 0.;
            return true;
        }
        self.position_source_cursor();
        tick != (self.sources().offset * 10.) as u64
    }

    pub(super) fn position_source_cursor(&self) {
        let Some(audio) = &self.sources().audio else {
            return;
        };
        let ratio = (self.sources().offset / audio.sample.seconds()).clamp(0., 1.);
        let live = &self.ui.live;
        live.audition
            .set([(live.audition_width.get() * ratio as f32).round(), 0.]);
    }

    pub(super) fn stop_source(&mut self) {
        if !std::mem::take(&mut self.ui.dialog.sources.listening) {
            return;
        }
        let beat = self.status.beat;
        self.stop(false);
        self.update_engine();
        self.seek(beat);
    }

    pub(super) fn seek_source(&mut self, ratio: f64) {
        let Some(audio) = &self.sources().audio else {
            return;
        };
        let seconds = audio.sample.seconds();
        let offset = (ratio * seconds).clamp(0., (seconds - MIN_BEAT).max(0.));
        self.ui.dialog.sources.offset = offset;
        self.position_source_cursor();
        if self.sources().listening
            && let Some(engine) = self.engine.as_mut()
        {
            engine.seek(offset);
        }
    }

    pub(super) fn toggle_source(&mut self) {
        if self.sources().listening {
            self.stop_source();
            return;
        }
        if let Err(problem) = self.ensure_audio_ready() {
            self.error(problem.to_string());
            return;
        }
        if self.recording.is_some()
            || self.input.take.is_some()
            || self.session.variation().is_some()
            || self.hand_editing()
        {
            self.error("Finish the current edit, recording or A/B comparison before listening");
            return;
        }
        let Some(audio) = &self.sources().audio else {
            return;
        };
        let sample = audio.sample.clone();
        let duration = sample.seconds();
        let empty = Project {
            bpm: 60.,
            looping: false,
            ..Project::default()
        };
        let (mut preview, _) = match storage::add_sample(&empty, sample, None, 0., 1) {
            Ok(p) => p,
            Err(e) => {
                self.error(format!("Cannot audition · {e:#}"));
                return;
            }
        };
        preview.length = duration.max(0.25);
        preview.loop_end = preview.length;
        self.stop(false);
        let offset = self.sources().offset;
        if let Some(engine) = &mut self.engine {
            engine.update(Arc::new(preview));
            engine.seek(offset);
            engine.play();
            self.ui.dialog.sources.listening = true;
        }
    }
}
