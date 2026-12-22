use super::{Done, atomic, named_file};
use crate::{midi, studio::Studio};
use anyhow::{Context, Result, ensure};
use cadence_audio::Bounce;
use cadence_core::{ExportRange, ExportSpan, ExportTail, Format, Project, Side};
use serde_json::{Value, json};
use std::{io::Write, path::Path};

pub struct Export {
    pub format: Format,
    pub rate: u32,
    pub range: ExportRange,
    pub span: ExportSpan,
    pub tail: ExportTail,
    pub clips: usize,
    pub variation: Option<(Side, String)>,
}

impl Studio {
    pub(crate) fn export_span(
        &self,
        range: ExportRange,
        start: Option<f64>,
        end: Option<f64>,
    ) -> Result<(ExportSpan, usize)> {
        let p = self.session.project();
        ensure!(
            range == ExportRange::Custom || (start.is_none() && end.is_none()),
            "Use range=custom to set start and end."
        );
        let mut clips = 0;
        let span = match range {
            ExportRange::Song => ExportSpan::song(p),
            ExportRange::Loop => ExportSpan {
                start: p.loop_start,
                end: p.loop_end,
            },
            ExportRange::Selection => {
                let mut ids = self.clip_ids();
                if ids.is_empty() {
                    ids.extend(self.selection.clip);
                }
                clips = ids.len();
                ensure!(
                    clips > 0,
                    "Select a clip on this side or choose another range."
                );
                let mut span = ExportSpan {
                    start: p.length,
                    end: 0.,
                };
                for (_, c) in p
                    .selected_clips(&ids)
                    .context("Select clips available on this side.")?
                {
                    span.start = span.start.min(c.start);
                    span.end = span.end.max(c.start + c.length).min(p.length);
                }
                span
            }
            ExportRange::Custom => ExportSpan {
                start: start.context("Custom range needs a start beat.")?,
                end: end.context("Custom range needs an end beat.")?,
            },
        };
        span.validate(p)?;
        Ok((span, clips))
    }
}

impl Export {
    pub fn audio<'a>(&self, p: &'a Project) -> Result<Bounce<'a>> {
        Bounce::new(p, self.rate, self.span, self.tail)
    }

    pub fn validate(&self, p: &Project) -> Result<()> {
        self.span.validate(p)?;
        ensure!(
            (8000..=192000).contains(&self.rate),
            "Unsupported sample rate"
        );
        match self.format {
            Format::Midi => {
                ensure!(self.tail == ExportTail::Exact, "MIDI has no release tail.");
                ensure!(
                    midi::tick(self.span.end - self.span.start) > 0,
                    "Select at least one MIDI tick (1/960 beat)."
                );
            }
            Format::Flac => {
                ensure!(
                    self.rate <= 96000,
                    "Use 8–96 kHz for FLAC, or WAV for higher rates."
                );
                self.audio(p)?;
            }
            _ => {
                self.audio(p)?;
            }
        }
        Ok(())
    }

    pub fn describe(&self, p: &Project) -> Result<Value> {
        let span = self.span;
        let side = self.variation.as_ref().map_or(Side::A, |v| v.0);
        let mut info = json!({
            "song":p.name, "side":side, "variation":self.variation.as_ref().map(|v| &v.1),
            "range":self.range,"selection_clips":self.clips,"start":span.start,"end":span.end,
            "start_position":p.stamp(span.start),"end_position":p.stamp(span.end),
            "source_beats":p.length,"format":self.format,"tail":self.tail,
            "solo_count":p.tracks.iter().filter(|t| t.solo).count()
        });
        if self.format == Format::Midi {
            info["duration_seconds"] = p.seconds_between(span.start, span.end).into();
            info["ppq"] = midi::tick(1.).into();
            info["ticks"] = midi::tick(span.end - span.start).into();
            info["has_notes"] = midi::has_notes_in(p, span).into();
            info["scope"] =
                "Audible score notes and performance, tempo and meter. No audio, sounds or mix."
                    .into();
        } else {
            let bounce = self.audio(p)?;
            info["start_frame"] = bounce.start_frame().into();
            info["end_frame"] = bounce.end_frame().into();
            info["tail_frames"] = bounce.tail_frames().into();
            info["frames"] = bounce.frames().into();
            info["sample_rate"] = self.rate.into();
            info["duration_seconds"] = (bounce.frames() as f64 / self.rate as f64).into();
            info["scope"] = "Entire audible mix, respecting mute, solo and routing.".into();
            if self.format == Format::Stems {
                info["scope"] = "Final outputs and shared FX before mastering; play the master reference separately.".into();
                let upper = bounce.stem_bytes_upper_bound()?;
                info["zip_upper_bytes"] = upper.into();
                info["fits_zip"] = (upper < u32::MAX as u64).into();
            } else if self.format == Format::Wav {
                info["fits_wav"] = (bounce.frames() * 6 + 128 <= u32::MAX as u64).into();
                info["pcm_bytes"] = (bounce.frames() * 6).into();
            }
        }
        Ok(info)
    }

    pub(super) fn run(self, p: &Project, dir: &Path, name: &str, overwrite: bool) -> Result<Done> {
        self.validate(p)?;
        let path = named_file(dir, name, self.format.extension())?;
        let mut data = json!({"bounce":self.describe(p)?});
        atomic(&path, overwrite, |f| {
            match self.format {
                Format::Wav => self.audio(p)?.wav(f.path())?,
                Format::Flac => self.audio(p)?.flac(f.as_file_mut())?,
                Format::Midi => midi::write_span(p, self.span, f.as_file_mut())?,
                Format::Stems => {
                    let manifest = self.audio(p)?.stems(f.as_file_mut())?;
                    let mut len = Size(0);
                    serde_json::to_writer(&mut len, &manifest)?;
                    if len.0 <= 7 * 1024 * 1024 {
                        data["manifest"] = manifest;
                    } else {
                        data["manifest_in_zip"] = "manifest.json".into();
                    }
                }
            }
            data["bytes"] = f.as_file().metadata()?.len().into();
            Ok(())
        })?;
        Ok(Done::Exported(path, data))
    }
}

struct Size(usize);

impl Write for Size {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
