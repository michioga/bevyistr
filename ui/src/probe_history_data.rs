//! Shared value extraction for the history plot and CSV. No display scaling.
use crate::result_probe_pin::Target;
use fem_core::{ResultField, StepResult};

#[derive(Clone, Debug)]
pub(crate) struct Sample {
    pub step: u32,
    pub frequency_hz: Option<f64>,
    pub time: Option<f32>,
    pub eigenvalue: Option<f64>,
    pub value: Option<f32>,
    pub quantity: &'static str,
}

pub(crate) fn samples(steps: &[StepResult], target: Target, field: &str) -> Vec<Sample> {
    steps
        .iter()
        .map(|step| {
            let field = step.field_by_name(field);
            Sample {
                step: step.step,
                frequency_hz: step.frequency_hz,
                // The reader uses zero for missing time. Preserve that zero,
                // without claiming that it is a measured time in seconds.
                time: (step.frequency_hz.is_none()
                    && step.eigenvalue.is_none()
                    && step.time.is_finite())
                .then_some(step.time),
                eigenvalue: step.eigenvalue,
                value: target.value(field),
                quantity: match field {
                    Some(ResultField::NodeVector { .. }) => "magnitude",
                    Some(_) => "scalar_or_component",
                    None => "unavailable",
                },
            }
        })
        .collect()
}
