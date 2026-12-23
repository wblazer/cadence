use super::Studio;
use crate::ui::Modal;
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
    AudioScan,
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
    MidiPanel {
        open: bool,
    },
    MidiScan {
        output: bool,
    },
    MidiChannel {
        channel: u8,
    },
    MidiThru {
        enabled: bool,
    },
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
    pub fn run(self, studio: &mut Studio, generation: Option<u64>) -> Result<()> {
        if matches!(
            self,
            Self::MidiInput { port: Some(_) }
                | Self::MidiOutput { port: Some(_), .. }
                | Self::MidiThru { enabled: true }
                | Self::Learn { track: Some(_), .. }
        ) {
            super::Link::check(studio, generation)?;
            ensure!(!studio.silent, "MIDI devices are off in silent mode");
        }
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
            Self::AudioScan => studio.scan_audio(false),
            Self::Scan if studio.input.editor.is_some() => studio.scan_audio(true),
            Self::Scan => {
                studio.scan_audio(false);
                if !studio.silent {
                    studio.refresh_midi();
                    studio.scan_outputs();
                }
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
            Self::MidiPanel { open } => {
                studio.midi_input.learn = None;
                if open {
                    studio.ui.modal = Some(Modal::Midi);
                } else if studio.ui.modal == Some(Modal::Midi) {
                    studio.ui.modal = None;
                }
            }
            Self::MidiScan { output } => {
                ensure!(!studio.silent, "MIDI devices are off in silent mode");
                if output {
                    studio.scan_outputs();
                } else {
                    studio.refresh_midi();
                }
            }
            Self::MidiChannel { channel } => {
                ensure!((1..=16).contains(&channel), "Use MIDI channels 1–16");
                let output = &mut studio.midi_input.output;
                ensure!(output.track().is_none(), "Disconnect MIDI output first");
                output.channel = channel - 1;
            }
            Self::MidiThru { enabled } => {
                let output = &mut studio.midi_input.output;
                if output.thru && !enabled {
                    output.panic();
                }
                output.thru = enabled;
            }
            Self::MidiInput { port: None } => studio.disconnect_midi(),
            Self::MidiInput { port: Some(index) } => {
                ensure!(!studio.midi_input.busy(), "Wait for the MIDI input");
                studio.connect_midi(index);
            }
            Self::MidiOutput { port: None, .. } => studio.midi_input.output.disconnect(),
            Self::MidiOutput {
                port: Some(index),
                track,
            } => {
                let track = track
                    .or(studio.selection.track)
                    .context("Choose a track to send")?;
                studio
                    .session
                    .project()
                    .track(track)
                    .context("Choose a track to send")?;
                let output = &studio.midi_input.output;
                ensure!(output.track().is_none(), "Disconnect MIDI output first");
                ensure!(
                    !output.busy() && output.ports().nth(index).is_some(),
                    "Refresh and choose a MIDI output"
                );
                studio.connect_output(index, track);
            }
            Self::Learn { track, param } => {
                ensure!(
                    track.is_some() == param.is_some(),
                    "Choose a track and control"
                );
                if let Some(id) = track {
                    ensure!(
                        studio.ui.modal == Some(Modal::Midi),
                        "Open MIDI & Learn first"
                    );
                    ensure!(
                        studio.midi_input.connected().is_some(),
                        "Connect a MIDI input first"
                    );
                    ensure!(
                        studio.recording.is_none() && studio.session.variation().is_none(),
                        "Finish the take or comparison first"
                    );
                    studio
                        .session
                        .project()
                        .track(id)
                        .context("Choose a track")?;
                }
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
        "midi_panel":studio.ui.modal == Some(Modal::Midi),
        "inputs_scanned":midi.scanned(), "outputs_scanned":midi.output.scanned,
        "learning":midi.learn.map(|(_, param)|param),
        "expression_points":studio.midi_record_target().map_or(0, |(_, clip)|clip.performance.len()),
        "midi":studio.midi_status(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::{Author, Command};

    #[test]
    fn panel_locks_agent_writes_without_scanning_and_dismissal_cancels_learn() {
        let mut studio = Studio::new();
        let mut link = super::super::Link::default();
        let show = |link: &mut super::super::Link, studio: &mut Studio, open| {
            link.request(
                studio,
                Ok(json!({"action":"device","do":"midi_panel","open":open})),
            );
        };
        show(&mut link, &mut studio, true);
        assert_eq!(studio.ui.modal, Some(Modal::Midi));
        assert!(studio.ui.editing_dialog());
        assert!(studio.run_command(Command::Status, Author::Agent).is_ok());
        assert!(studio.run_command(Command::Play, Author::Agent).is_err());
        assert!(!studio.midi_input.scanned() && !studio.midi_input.output.scanned);
        studio.midi_input.learn = Some((1, Param::Tone));
        assert_eq!(state(&studio)["learning"], "tone");
        show(&mut link, &mut studio, false);
        assert!(!studio.ui.editing_dialog());
        assert!(studio.midi_input.learn.is_none());
    }

    #[test]
    fn silent_mode_and_stale_actions_cannot_authorize_gear() {
        let mut studio = Studio::new();
        let generation = studio.session.revision();
        Device::Scan.run(&mut studio, None).unwrap();
        assert!(studio.midi_input.error().is_none());
        for output in [false, true] {
            assert!(Device::MidiScan { output }.run(&mut studio, None).is_err());
        }
        for command in [
            json!({"do":"midi_input","port":0}),
            json!({"do":"midi_output","port":0,"track":1}),
            json!({"do":"midi_thru","enabled":true}),
            json!({"do":"learn","track":1,"param":"tone"}),
        ] {
            for silent in [true, false] {
                studio.silent = silent;
                let device: Device = serde_json::from_value(command.clone()).unwrap();
                let revision = generation + u64::from(!silent);
                let error = device.run(&mut studio, Some(revision)).unwrap_err();
                let reason = if silent {
                    "silent mode"
                } else {
                    "song changed"
                };
                assert!(error.to_string().contains(reason));
            }
        }
        assert!(!studio.midi_input.output.thru);
        assert!(studio.midi_input.learn.is_none());
    }

    #[test]
    fn one_based_output_channel_is_validated_and_disconnect_clears_thru() {
        let mut studio = Studio::new();
        studio.silent = false;
        let revision = Some(studio.session.revision());
        for channel in [16, 0, 17] {
            let result = Device::MidiChannel { channel }.run(&mut studio, revision);
            assert_eq!(result.is_ok(), channel == 16);
            assert_eq!(state(&studio)["midi"]["output"]["channel"], 16);
        }
        Device::MidiThru { enabled: true }
            .run(&mut studio, revision)
            .unwrap();
        assert_eq!(state(&studio)["midi"]["output"]["live"], true);
        Device::MidiOutput {
            port: None,
            track: None,
        }
        .run(&mut studio, None)
        .unwrap();
        assert!(!studio.midi_input.output.thru);
    }
}
