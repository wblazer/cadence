use super::Studio;
use anyhow::{Context, Result, ensure};
use cadence_audio::devices::{Channels, Input, Port, Profile};
use cadence_core::Param;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Take {
    Start,
    Stop,
    Hear,
    Keep,
    Discard,
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Device {
    List,
    Scan,
    Output {
        port: Option<usize>,
        rate: Option<u32>,
        profile: Option<Profile>,
    },
    Input {
        port: Option<usize>,
        channels: Option<Channels>,
    },
    Release,
    Retry,
    MidiInput {
        port: Option<usize>,
    },
    MidiOutput {
        port: Option<usize>,
        track: Option<u64>,
    },
    Learn {
        track: Option<u64>,
        param: Option<Param>,
    },
}

fn pick(ports: &[Port], index: Option<usize>) -> Result<Option<Port>> {
    index
        .map(|i| {
            ports
                .get(i)
                .cloned()
                .context("Scan again and choose a device")
        })
        .transpose()
}

fn names(ports: &[Port]) -> Vec<&str> {
    ports.iter().map(|port| port.name.as_str()).collect()
}

impl Device {
    pub fn run(self, studio: &mut Studio) -> Result<()> {
        let changes_audio = matches!(
            self,
            Self::Output { .. } | Self::Input { .. } | Self::Release | Self::Retry
        );
        ensure!(
            !changes_audio || !studio.silent,
            "Audio devices are off in silent mode"
        );
        let locked = match self {
            Self::Input { .. } => studio.input_locked(),
            _ => studio.setup_locked(),
        };
        ensure!(
            !changes_audio || !locked,
            "Finish the take or wait for the current device first"
        );
        match self {
            Self::List => {}
            Self::Scan if studio.input.editor.is_some() => studio.scan_audio(true),
            Self::Scan => {
                studio.scan_audio(false);
                studio.refresh_midi();
                studio.scan_outputs();
            }
            Self::Output {
                port,
                rate,
                profile,
            } => {
                ensure!(
                    matches!(rate, None | Some(44100 | 48000 | 96000)),
                    "Choose 44.1, 48 or 96 kHz"
                );
                let port = pick(&studio.audio.ports.outputs, port)?;
                studio.audio.draft = studio.audio.active.clone();
                let output = &mut studio.audio.draft.output;
                output.port = port;
                output.rate = rate;
                output.profile = profile.unwrap_or(output.profile);
                studio.apply_audio();
            }
            Self::Input { port, channels } => {
                let port = pick(&studio.audio.ports.inputs, port)?;
                let channels = channels.unwrap_or_default();
                channels.required()?;
                studio.choose_input(Input { port, channels });
            }
            Self::Release => studio.release_output(),
            Self::Retry => studio.retry_audio(),
            Self::MidiInput { port: None } => studio.disconnect_midi(),
            Self::MidiInput { port: Some(index) } => studio.connect_midi(index),
            Self::MidiOutput { port: None, .. } => studio.midi_input.output.disconnect(),
            Self::MidiOutput {
                port: Some(index),
                track,
            } => {
                let track = track
                    .or(studio.selection.track)
                    .context("Choose a track to send")?;
                studio.midi_input.output.disconnect();
                studio.connect_output(index, track);
            }
            Self::Learn { track, param } => {
                studio.midi_input.learn = track.zip(param);
            }
        }
        Ok(())
    }
}

impl Take {
    pub fn run(self, studio: &mut Studio) -> Result<()> {
        if !matches!(self, Self::Start) {
            studio.input.take.as_ref().context("No audio take")?;
        }
        match self {
            Self::Start => {
                studio.input.backing = true;
                studio.begin_capture()?;
            }
            Self::Stop => studio.stop_capture(),
            Self::Hear => super::settle(studio, Studio::audition_capture)?,
            Self::Keep => super::settle(studio, Studio::use_capture)?,
            Self::Discard => studio.discard_capture(),
        }
        Ok(())
    }
}

pub(super) fn state(studio: &Studio) -> Value {
    let audio = &studio.audio;
    let midi = &studio.midi_input;
    let output: Vec<_> = midi.output.ports().collect();
    json!({
        "kind":"devices", "silent":studio.silent,
        "scanning":audio.scanning() || midi.busy() || midi.output.busy(),
        "outputs":names(&audio.ports.outputs), "inputs":names(&audio.ports.inputs),
        "audio":studio.audio_state(),
        "problem":audio.failure.as_ref().or(audio.output_problem.as_ref()),
        "midi_inputs":midi.ports(), "midi_outputs":output,
        "midi":studio.midi_status(),
    })
}
