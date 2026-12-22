use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Instrument,
    Effect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginParam {
    pub id: u32,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<f64>,
}

fn full() -> f32 {
    1.
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub id: String,
    pub kind: PluginKind,
    pub name: String,
    #[serde(default)]
    pub bypass: bool,
    #[serde(default = "full")]
    pub wet: f32,
    #[serde(default)]
    pub params: Vec<PluginParam>,
}

impl crate::Track {
    pub(crate) fn use_builtin_voice(&mut self) {
        if let Some(slot) = self.plugins.first_mut()
            && slot.kind == PluginKind::Instrument
        {
            slot.bypass = true;
        }
    }
}

pub fn validate_plugins(rack: &[Plugin]) -> Result<()> {
    ensure!(rack.len() <= 64, "Use up to 64 plug-ins per track");
    for (slot, device) in rack.iter().enumerate() {
        ensure!(
            device.id.len() == 64
                && device
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Use a plug-in identity from the approved shelf, not a path"
        );
        ensure!(
            slot == 0 || device.kind == PluginKind::Effect,
            "Only the first plug-in can be an instrument"
        );
        crate::check_name(&device.name)?;
        crate::check_unit(device.wet, "Plug-in mix")?;
        ensure!(device.params.len() <= 16384, "Too many plug-in parameters");
        let mut ids = HashSet::new();
        for p in &device.params {
            ensure!(
                p.id != u32::MAX && ids.insert(p.id),
                "Invalid or repeated plug-in parameter ID"
            );
            ensure!(
                p.value.is_finite() && p.motion.is_none_or(f64::is_finite),
                "plug-in parameter values must be finite"
            );
        }
    }
    Ok(())
}
