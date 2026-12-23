use super::*;
use cadence_audio::devices::{Channels, Port};
use cadence_core::Command;
use std::fs;

#[test]
fn audio_settings_roundtrip_separately_from_the_score() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = Settings::load(dir.path()).unwrap();
    assert_eq!(options, Settings::default());
    assert!(!dir.path().join(FILE).exists());
    options.input.channels = Channels::Stereo(5);
    options.input.port = Some(Port {
        id: "alsa:studio".into(),
        name: "Interface".into(),
    });
    options.output.profile = Profile::Mix;
    options.output.rate = Some(44100);
    options.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).unwrap(), options);
    options.input.channels = Channels::Mono(0);
    options.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).is_err());
    fs::write(dir.path().join(FILE), "{bad data").unwrap();
    assert!(Settings::load(dir.path()).is_err());
    #[cfg(unix)]
    {
        let other = tempfile::tempdir().unwrap();
        Settings::default().save(other.path()).unwrap();
        fs::remove_file(dir.path().join(FILE)).unwrap();
        std::os::unix::fs::symlink(other.path().join(FILE), dir.path().join(FILE)).unwrap();
        assert!(Settings::load(dir.path()).is_err());
    }
}

#[test]
fn silent_mode_and_status_never_request_devices() {
    let mut studio = Studio::startup(true);
    studio.start_engine();
    studio.ui.modal = Some(Modal::AudioSetup);
    studio.init_audio_panel();
    studio.scan_audio(false);
    studio.scan_audio(true);
    studio.check_input();
    studio.retry_audio();
    studio.default_output();
    studio.apply_audio();
    let io = studio.transport_state()["audio_io"].clone();
    assert_eq!(io["output"]["state"], "silent");
    assert!(io["output"]["actual"].is_null());
    assert_eq!(io["input"]["state"], "closed");
    assert_eq!(io["input"]["monitoring"], false);
    assert!(!studio.audio.checking() && !studio.audio.scanning() && !studio.audio.opening());
    assert!(studio.input.take.is_none());
    assert!(serde_json::from_value::<Command>(json!({"op":"audio_setup"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"op":"check_input"})).is_err());
}

#[test]
fn failed_device_change_preserves_the_previous_choice_and_transport() {
    let mut studio = Studio::startup(true);
    studio.start_engine();
    studio.silent = false;
    studio.seek(5.);
    studio.play();
    let revision = studio.session.revision();
    let old = studio.audio.active.clone();
    let mut requested = old.clone();
    requested.output.profile = Profile::Live;
    let (tx, rx) = mpsc::channel();
    studio.audio.opening = Some(Opening {
        settings: requested,
        save: true,
        task: Task {
            rx,
            started: Instant::now(),
        },
    });
    assert!(studio.ensure_audio_ready().is_err());
    assert!(studio.setup_locked());
    tx.send(Err(anyhow::anyhow!("missing device"))).unwrap();
    assert!(studio.pump_audio());
    assert!(studio.status.playing && studio.status.beat >= 5.);
    assert_eq!(studio.session.revision(), revision);
    assert_eq!(studio.audio.active, old);
    assert!(studio.ensure_audio_ready().is_ok());
    assert_eq!(
        studio.audio.output_problem.as_deref(),
        Some("missing device")
    );
}

#[test]
fn leaving_a_check_cancels_it_and_blocks_take_until_closed() {
    let mut studio = Studio::startup(false);
    studio.start_engine();
    let (stop, cancelled) = mpsc::sync_channel(1);
    let (send, readings) = mpsc::channel();
    studio.audio.check = Some(Check { stop, readings });
    assert!(studio.ensure_audio_ready().is_err());
    assert_eq!(studio.audio_state()["input"]["state"], "checking");
    studio.pump_audio();
    assert_eq!(cancelled.try_recv(), Ok(()));
    send.send(Reading::Finished(Ok(()))).unwrap();
    studio.pump_audio();
    assert!(studio.ensure_audio_ready().is_ok());
    assert_eq!(studio.audio_state()["input"]["state"], "closed");
}

#[test]
fn launcher_and_input_check_cannot_take_over_each_others_audio() {
    let mut studio = Studio::new();
    studio.start_engine();
    studio.silent = false;
    let (stop, _cancelled) = mpsc::sync_channel(1);
    let (send, readings) = mpsc::channel();
    studio.audio.check = Some(Check { stop, readings });
    studio.open_launcher();
    assert!(!studio.launcher.active());
    send.send(Reading::Finished(Ok(()))).unwrap();
    studio.pump_audio();
    assert!(!studio.setup_locked());
    studio.open_launcher();
    assert!(studio.launcher.active());
    assert!(studio.setup_locked());
    assert!(studio.ensure_audio_ready().is_err());
    studio.apply_audio();
    assert!(!studio.audio.opening());
    studio.perform(cadence_core::LaunchAction::Back { discard: false });
    assert!(!studio.setup_locked());
}

#[test]
fn comp_and_audio_setup_cannot_take_over_each_others_session() {
    let mut studio = crate::takes::tests::editor();
    studio.start_engine();
    studio.silent = false;
    assert!(studio.setup_locked());
    studio.apply_audio();
    assert!(!studio.audio.opening());
    studio.open_launcher();
    assert!(!studio.launcher.active());
    assert!(studio.input.editor.is_some());
    studio.cancel_takes();
    assert!(!studio.setup_locked());
    let (tx, rx) = mpsc::channel();
    studio.audio.opening = Some(Opening {
        settings: studio.audio.active.clone(),
        save: false,
        task: Task {
            rx,
            started: Instant::now(),
        },
    });
    studio.open_takes();
    assert!(studio.input.editor.is_none() && studio.input.take.is_none());
    tx.send(Err(anyhow::anyhow!("missing device"))).unwrap();
    studio.pump_audio();
    studio.open_takes();
    assert!(studio.input.editor.is_some() && studio.input.take.is_none());
}

#[test]
fn note_take_locks_output_and_source() {
    let mut studio = Studio::startup(false);
    studio.start_engine();
    studio.silent = false;
    studio.act(Command::Record { enabled: true });
    assert!(studio.recording.is_some());
    assert!(studio.setup_locked());
    studio.audio.draft.input.channels = Channels::Mono(2);
    studio.apply_audio();
    assert!(!studio.audio.opening());
    assert_eq!(studio.capture_source().input.channels, Channels::Auto);
    assert!(studio.recording.is_some());
}

#[test]
fn a_take_draft_frees_only_the_input_choice() {
    let mut studio = crate::takes::tests::editor();
    studio.start_engine();
    assert!(studio.input_locked());
    studio.silent = false;
    assert!(studio.setup_locked() && !studio.input_locked());
    let (stop, _cancelled) = mpsc::sync_channel(1);
    let (_send, readings) = mpsc::channel();
    studio.audio.check = Some(Check { stop, readings });
    assert!(studio.input_locked());
    studio.audio.check = None;
    studio.cancel_takes();
    assert!(studio.input.editor.is_none() && !studio.setup_locked());
}
