use crate::{
    render::{Plan, Renderer},
    wav,
};
use anyhow::{Result, ensure};
use cadence_core::{ExportSpan, ExportTail, Project};
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct Bounce<'a> {
    pub(crate) project: &'a Project,
    pub(crate) rate: u32,
    pub(crate) span: ExportSpan,
    start: u64,
    end: u64,
    tail: u64,
}

impl<'a> Bounce<'a> {
    pub fn new(
        project: &'a Project,
        rate: u32,
        span: ExportSpan,
        tail: ExportTail,
    ) -> Result<Self> {
        ensure!(
            (8000..=192000).contains(&rate),
            "Choose a sample rate from 8 to 192 kHz"
        );
        span.validate(project)?;
        let start = project.sample_at(span.start, rate);
        let end = project.sample_at(span.end, rate);
        ensure!(
            end > start,
            "Select at least one audio frame at this sample rate."
        );
        let tail = match tail {
            ExportTail::Exact => 0,
            ExportTail::Release => wav::through_release(project, span.end, rate) - end,
        };
        Ok(Self {
            project,
            rate,
            span,
            start,
            end,
            tail,
        })
    }

    pub(crate) fn song(p: &'a Project, rate: u32) -> Result<Self> {
        Self::new(p, rate, ExportSpan::song(p), ExportTail::Release)
    }

    pub fn start_frame(self) -> u64 {
        self.start
    }

    pub fn end_frame(self) -> u64 {
        self.end
    }

    pub fn frames(self) -> u64 {
        self.end - self.start + self.tail
    }

    pub fn tail_frames(self) -> u64 {
        self.tail
    }

    pub(crate) fn gain(self, index: u64) -> f32 {
        if self.tail == 0 {
            1.
        } else {
            wav::fade(self.frames() - index - 1, self.rate)
        }
    }

    pub(crate) fn renderer(self) -> Result<Renderer> {
        let plan = Plan::new(Arc::new(self.project.clone()), self.rate as f32);
        plan.check_bounce()?;
        let mut renderer = Renderer::new(plan, self.rate as f32, true);
        if self.tail > 0 && self.span.end < self.project.length {
            renderer.release_at(self.end, self.span.end);
        }
        renderer.play();
        renderer.prime_plugins()?;
        for i in 0..self.start {
            if i.is_multiple_of(8192) {
                renderer.check_media()?;
                renderer.check_plugins()?;
            }
            renderer.frame();
        }
        renderer.check_media()?;
        renderer.check_plugins()?;
        Ok(renderer)
    }
}
