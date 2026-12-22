use anyhow::{Context, Result, ensure};
use cpal::{
    BufferSize, Device, DeviceDirection, ErrorKind, StreamConfig, SupportedBufferSize,
    SupportedStreamConfig, SupportedStreamConfigRange,
    traits::{DeviceTrait, HostTrait},
};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
pub struct Ports {
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
}

pub fn explain(error: &anyhow::Error) -> String {
    let Some(driver) = error.downcast_ref::<cpal::Error>() else {
        return format!("{error:#}");
    };
    match driver.kind() {
        ErrorKind::DeviceBusy => "Port busy. Close other streams on this device and retry.",
        ErrorKind::PermissionDenied => "Access denied. Check audio permissions before retrying.",
        ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => {
            "Device unavailable. Reconnect it or choose another port."
        }
        ErrorKind::HostUnavailable => "Audio service unavailable. Retry when it’s running.",
        ErrorKind::UnsupportedConfig => "Format not supported. Try Auto or another port.",
        _ => "The driver couldn’t open this port. Check its connection or choose another.",
    }
    .into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Live,
    #[default]
    Normal,
    Mix,
}

impl Profile {
    pub fn frames(self) -> u32 {
        match self {
            Self::Live => 128,
            Self::Normal => 256,
            Self::Mix => 512,
        }
    }

    pub fn environment() -> Self {
        if cfg!(target_os = "linux") && std::env::var("CADENCE_LOW_LATENCY").as_deref() == Ok("1") {
            Self::Live
        } else {
            Self::Normal
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Output {
    pub port: Option<Port>,
    pub rate: Option<u32>,
    pub profile: Profile,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channels {
    #[default]
    Auto,
    Mono(u16),
    Stereo(u16),
}

impl Channels {
    pub fn label(self) -> String {
        match self {
            Self::Auto => "Auto · 1 or 1 + 2".into(),
            Self::Mono(n) => format!("Mono {n}"),
            Self::Stereo(n) => format!("Stereo {n} + {}", u32::from(n) + 1),
        }
    }

    pub fn required(self) -> Result<u16> {
        let channels = match self {
            Self::Auto => 1,
            Self::Mono(n) => n,
            Self::Stereo(n) if n > 0 => n.checked_add(1).unwrap_or_default(),
            _ => 0,
        };
        ensure!(channels > 0, "Choose a valid input channel");
        Ok(channels)
    }

    pub(crate) fn indices(self, available: u16) -> Result<[usize; 2]> {
        ensure!(
            self.required()? <= available,
            "{} needs more than the {available} available input channels",
            self.label()
        );
        Ok(match self {
            Self::Auto => [0, usize::from(available > 1)],
            Self::Mono(n) => [usize::from(n - 1); 2],
            Self::Stereo(n) => [usize::from(n - 1), usize::from(n)],
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub port: Option<Port>,
    pub channels: Channels,
}

fn describe(device: &Device) -> Option<(Port, DeviceDirection)> {
    let desc = device.description().ok()?;
    let id = device.id().ok()?;
    #[cfg(target_os = "linux")]
    if matches!(
        id.id().split(':').next()?,
        "default" | "null" | "file" | "tee"
    ) {
        return None;
    }
    let name = desc.name().split_whitespace().collect::<Vec<_>>().join(" ");
    let port = Port {
        id: id.to_string(),
        name: if name.is_empty() {
            id.to_string()
        } else {
            name
        },
    };
    Some((port, desc.direction()))
}

#[cfg(target_os = "linux")]
fn host() -> Result<cpal::Host> {
    cpal::host_from_id(cpal::HostId::Alsa).context("Cannot start ALSA")
}

#[cfg(not(target_os = "linux"))]
fn host() -> Result<cpal::Host> {
    Ok(cpal::default_host())
}

pub fn scan() -> Result<Ports> {
    let mut ports = Ports::default();
    for (port, direction) in host()?.devices()?.filter_map(|d| describe(&d)) {
        if direction != DeviceDirection::Output && !ports.inputs.contains(&port) {
            ports.inputs.push(port.clone());
        }
        if direction != DeviceDirection::Input && !ports.outputs.contains(&port) {
            ports.outputs.push(port);
        }
    }
    Ok(ports)
}

pub(crate) fn resolve(port: Option<&Port>, input: bool) -> Result<Device> {
    let host = host()?;
    let Some(port) = port else {
        return if input {
            host.default_input_device()
                .context("No default audio input")
        } else {
            host.default_output_device()
                .context("No default audio output")
        };
    };
    let wrong = if input {
        DeviceDirection::Output
    } else {
        DeviceDirection::Input
    };
    host.devices()?
        .find(|d| describe(d).is_some_and(|(p, dir)| &p == port && dir != wrong))
        .with_context(|| {
            format!(
                "{} is missing or changed. Reconnect it or choose another port.",
                port.name
            )
        })
}

pub(crate) fn choose_format(
    formats: impl Iterator<Item = SupportedStreamConfigRange>,
    required: u16,
    rate: Option<u32>,
) -> Option<SupportedStreamConfig> {
    formats
        .filter(|f| f.channels() >= required)
        .filter_map(|f| {
            let selected = match rate {
                Some(rate) => f.try_with_sample_rate(rate)?,
                None => f
                    .try_with_standard_sample_rate()
                    .unwrap_or_else(|| f.with_max_sample_rate()),
            };
            (8000..=192000)
                .contains(&selected.sample_rate())
                .then_some((f, selected))
        })
        .max_by(|(a, _), (b, _)| {
            let order = if required > 2 {
                b.channels().cmp(&a.channels())
            } else {
                std::cmp::Ordering::Equal
            };
            order.then_with(|| a.cmp_default_heuristics(b))
        })
        .map(|(_, selected)| selected)
}

pub(crate) fn open<T>(
    supported: &SupportedStreamConfig,
    profile: Profile,
    mut build: impl FnMut(StreamConfig) -> Result<T, cpal::Error>,
) -> Result<T, cpal::Error> {
    let mut config = supported.config();
    let live = matches!(config.sample_rate, 44_100 | 48_000)
        && config.channels <= 2
        && matches!(*supported.buffer_size(), SupportedBufferSize::Range { min, max } if (min..=max).contains(&128));
    if profile == Profile::Mix || (profile == Profile::Live && live) {
        config.buffer_size = BufferSize::Fixed(profile.frames());
        match build(config) {
            Err(e) if e.kind() == ErrorKind::UnsupportedConfig => (),
            result => return result,
        }
    }
    config.buffer_size = BufferSize::Fixed(Profile::Normal.frames());
    match build(config) {
        Err(e) if e.kind() == ErrorKind::UnsupportedConfig => {
            config.buffer_size = BufferSize::Default;
            build(config)
        }
        result => result,
    }
}
