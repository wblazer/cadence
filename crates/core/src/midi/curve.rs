use super::*;
use crate::Point;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Controller {
    Bend,
    Modulation,
    Expression,
    Brightness,
    Pressure,
}

impl Controller {
    pub fn get(self, state: Expression) -> i16 {
        match self {
            Self::Bend => state.bend,
            Self::Modulation => state.modulation.into(),
            Self::Expression => state.expression.into(),
            Self::Brightness => state.brightness.into(),
            Self::Pressure => state.pressure.into(),
        }
    }

    fn set(self, state: &mut Expression, value: i16) {
        match self {
            Self::Bend => state.bend = value,
            Self::Modulation => state.modulation = value as u8,
            Self::Expression => state.expression = value as u8,
            Self::Brightness => state.brightness = value as u8,
            Self::Pressure => state.pressure = value as u8,
        }
    }
}

impl Clip {
    pub(crate) fn write_controller(
        &mut self,
        lane: Controller,
        start: f64,
        end: f64,
        steps: &[Point],
    ) -> Result<()> {
        ensure!(self.audio.is_none(), "Expression needs a MIDI clip");
        self.validate_performance()?;
        ensure!(
            0. <= start && start < end && end <= self.length,
            "Use a nonempty range inside the MIDI clip"
        );
        let range = if lane == Controller::Bend {
            -8192. ..=8191.
        } else {
            0. ..=127.
        };
        let mut last = None;
        for step in steps {
            ensure!(
                last.map_or(step.beat == start, |t| step.beat > t) && step.beat < end,
                "Begin at start and order controller steps strictly before end"
            );
            ensure!(
                range.contains(&step.value) && step.value.fract() == 0.,
                "Use signed 14-bit bend or unsigned 7-bit controller integers"
            );
            last = Some(step.beat);
        }
        let lo = self.performance.partition_point(|p| p.beat < start);
        let hi = self.performance.partition_point(|p| p.beat < end);
        let mut input = self.performance[..lo]
            .last()
            .map_or_else(Expression::default, |p| p.state);
        let mut previous = input;
        let mut value = lane.get(Expression::default());
        let mut output = Vec::with_capacity(hi - lo + steps.len() + 2);
        let mut source = self.performance[lo..hi].iter().peekable();
        let mut brush = steps.iter().peekable();
        let mut at = start;
        while at < end {
            if let Some(p) = source.next_if(|p| p.beat == at) {
                input = p.state;
            }
            if let Some(p) = brush.next_if(|p| p.beat == at) {
                value = p.value as i16;
            }
            let mut state = input;
            lane.set(&mut state, value);
            if state != previous {
                output.push(PerformancePoint { beat: at, state });
                previous = state;
            }
            at = source
                .peek()
                .map_or(end, |p| p.beat)
                .min(brush.peek().map_or(end, |p| p.beat));
        }
        if previous != input
            && end < self.length
            && self.performance.get(hi).is_none_or(|p| p.beat > end)
        {
            output.push(PerformancePoint {
                beat: end,
                state: input,
            });
        }
        self.performance.splice(lo..hi, output);
        Ok(())
    }
}
