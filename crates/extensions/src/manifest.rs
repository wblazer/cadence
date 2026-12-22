use crate::{API, Params};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Notes,
    Midi,
    Clip,
}

#[derive(Debug, Serialize)]
pub struct Manifest {
    pub api: u32,
    pub id: String,
    pub version: String,
    pub name: String,
    pub about: String,
    pub target: Target,
    pub controls: Vec<Control>,
}

#[derive(Debug, Serialize)]
pub struct Control {
    pub key: String,
    pub label: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default: f64,
    pub unit: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

impl Control {
    pub fn snap(&self, value: f64) -> f64 {
        let step = ((value - self.min) / self.step).round();
        (self.min + step * self.step).clamp(self.min, self.max)
    }

    fn check(&self, value: f64) -> Result<()> {
        ensure!(
            (self.min..=self.max).contains(&value)
                && (value - self.snap(value)).abs() < self.step * 1e-6,
            "{} must be {}..{} in steps of {}",
            self.key,
            self.min,
            self.max,
            self.step
        );
        Ok(())
    }
}

impl Manifest {
    pub(super) fn values(&self, args: &Params) -> Result<Vec<f64>> {
        for key in args.keys() {
            ensure!(
                self.controls.iter().any(|c| c.key == *key),
                "Unknown parameter {key:?} for {}",
                self.name
            );
        }
        self.controls
            .iter()
            .map(|c| {
                let value = args.get(&c.key).copied().unwrap_or(c.default);
                c.check(value)?;
                Ok(value)
            })
            .collect()
    }
}

fn text(value: &str, limit: usize) -> Result<String> {
    ensure!(
        !value.is_empty()
            && value.chars().count() <= limit
            && !value.chars().any(|c| c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
        "Use 1–{limit} printable characters"
    );
    Ok(value.into())
}

fn control(spec: &str, knob: bool) -> Result<Control> {
    let parts: Vec<_> = spec.split('|').map(str::trim).collect();
    let fields: Vec<_> = parts[0].split_whitespace().collect();
    let (min, max, step, unit, choices) = if knob {
        ensure!(
            fields.len() == 5 && (2..=3).contains(&parts.len()),
            "Use @knob key min max step default | Label | unit"
        );
        let min = fields[1].parse::<f64>()?;
        let max = fields[2].parse::<f64>()?;
        let step = fields[3].parse::<f64>()?;
        let n = (max - min) / step;
        ensure!(
            min >= -1e6
                && max <= 1e6
                && min < max
                && step >= 1e-6
                && (1.0..=1e6).contains(&n.round())
                && (n.round() - n).abs() < 1e-6,
            "Use increasing bounds within ±1000000 and a step ≥0.000001 that divides the range into 1–1000000 steps"
        );
        let unit = parts
            .get(2)
            .map(|v| text(v, 10))
            .transpose()?
            .unwrap_or_default();
        (min, max, step, unit, vec![])
    } else {
        ensure!(
            fields.len() == 2 && (4..=130).contains(&parts.len()),
            "Use @choice key defaultIndex | Label | First | Second ..."
        );
        let choices = parts[2..]
            .iter()
            .map(|v| text(v, 32))
            .collect::<Result<Vec<_>>>()?;
        (0., (choices.len() - 1) as f64, 1., String::new(), choices)
    };
    let control = Control {
        key: text(fields[0], 32)?,
        label: text(parts[1], 28)?,
        min,
        max,
        step,
        default: fields.last().unwrap().parse()?,
        unit,
        choices,
    };
    control.check(control.default)?;
    Ok(control)
}

pub(super) fn parse(source: &str) -> Result<(Manifest, usize)> {
    let mut controls = Vec::new();
    let mut tags = BTreeMap::new();
    let mut header = 0;
    for (i, line) in source.lines().enumerate() {
        let line = line.trim();
        if !line.starts_with('@') && !line.is_empty() && !line.starts_with("//") {
            break;
        }
        header += 1;
        if !line.starts_with('@') {
            continue;
        }
        let (tag, value) = line
            .split_once(char::is_whitespace)
            .with_context(|| format!("Line {header}: missing field value"))?;
        let value = value.trim();
        match tag {
            "@knob" | "@choice" => {
                ensure!(controls.len() < 32, "Line {header}: use up to 32 controls");
                controls.push(
                    control(value, tag == "@knob").with_context(|| format!("Line {}", i + 1))?,
                );
            }
            "@api" | "@id" | "@name" | "@version" | "@about" | "@target" => {
                ensure!(
                    tags.insert(tag, (value, header)).is_none(),
                    "Line {header}: duplicate {tag}"
                );
            }
            _ => bail!("Line {header}: unknown header field"),
        }
    }
    let get = |tag| {
        tags.get(tag)
            .copied()
            .with_context(|| format!("Missing {tag} header"))
    };
    let (api, line) = get("@api")?;
    ensure!(
        api == API.to_string(),
        "Line {line}: unsupported extension API; expected @api {API}"
    );
    let (id, line) = get("@id")?;
    ensure!(
        id.len() <= 64
            && id.contains('.')
            && id.split('.').all(|part| {
                part.starts_with(|c: char| c.is_ascii_lowercase())
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            }),
        "Line {line}: use a lowercase publisher.tool ID, e.g. jams.bounce"
    );
    let (version, line) = get("@version")?;
    ensure!(
        version.len() <= 17
            && version.split('.').count() == 3
            && version
                .split('.')
                .all(|v| (v.len() == 1 || !v.starts_with('0'))
                    && v.bytes().all(|b| b.is_ascii_digit())
                    && v.parse::<u16>().is_ok()),
        "Line {line}: use @version major.minor.patch"
    );
    let (target, line) = get("@target")?;
    let target = match target {
        "notes" => Target::Notes,
        "midi" => Target::Midi,
        "clip" => Target::Clip,
        _ => bail!("Line {line}: use @target notes, midi or clip"),
    };
    let label = |tag, max| {
        let (value, line) = get(tag)?;
        text(value, max).with_context(|| format!("Line {line}: {tag}"))
    };
    Ok((
        Manifest {
            api: API,
            id: id.into(),
            version: version.into(),
            name: label("@name", 48)?,
            about: label("@about", 220)?,
            target,
            controls,
        },
        header,
    ))
}
