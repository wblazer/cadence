use super::*;

#[test]
fn native_drops_route_single_files_and_sets_without_playing_or_disclosing_chosen_paths() {
    use crate::studio::{Completion, Services, Work};
    use std::sync::mpsc;
    let root = tempfile::tempdir().unwrap();
    let mut recovery = storage::Recovery::default();
    let mut s = Studio::startup(true);
    s.start_engine();
    s.seek(5.);
    let (submit, work) = mpsc::sync_channel::<Work>(8);
    let (_return, complete) = mpsc::channel();
    s.services = Some(Services {
        server: None,
        submit,
        complete,
        wake: Arc::new(|| {}),
    });
    let mut drain = |s: &mut Studio| {
        while let Ok(w) = work.try_recv() {
            let done = storage::run(root.path(), &mut recovery, w.job, &w.snapshot);
            s.finish(Completion {
                done,
                revision: w.revision,
                snapshot: w.snapshot,
                author: w.author,
                call: None,
            });
        }
    };
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut rt = rune::Runtime::new(s, crate::ui::view, (720., 540.), rune::Env::new(true, 1.));
    rt.frame(0.);
    rt.drop_files(vec![folder.join("chime.flac")], Some((320., 100.)));
    rt.frame(0.01);
    rt.update(|s, _| drain(s));
    rt.frame(0.02);
    assert_eq!(rt.state.project().tracks.last().unwrap().clips[0].start, 5.);
    assert_eq!(rt.state.project().media.len(), 1);
    let revision = rt.state.session.revision();
    rt.drop_files(
        vec![folder.join("chime.mp3"), folder.join("chime.ogg")],
        Some((320., 100.)),
    );
    rt.frame(0.03);
    rt.update(|s, _| drain(s));
    rt.frame(0.04);
    assert!(rt.find("source-stack").is_some());
    assert!(rt.find("source-wave").is_some());
    assert!(!rt.state.source_active() && !rt.state.status.playing);
    assert!(
        !serde_json::to_string(&rt.state.catalog)
            .unwrap()
            .contains("chime")
    );
    assert_eq!(rt.state.session.revision(), revision);
    rt.drop_files(vec![folder.join("chime.aiff")], rt.find("source-0"));
    rt.frame(0.05);
    rt.update(|s, _| drain(s));
    rt.frame(0.06);
    assert_eq!(rt.state.sources().files.len(), 3);
    assert_eq!(rt.state.sources().audio.as_ref().unwrap().format, "AIFF");
    rt.click("source-stack");
    rt.update(|s, _| drain(s));
    assert_eq!(rt.state.project().media.len(), 4);
    rt.update(|s, _| s.act(Command::Undo));
    assert_eq!(rt.state.project().media.len(), 1);
}

fn fixture() -> Studio {
    let mut s = Studio::startup(true);
    let sample = Arc::new(Sample {
        name: "Copper".into(),
        sample_rate: 24000,
        frames: (0..72000)
            .map(|i| [(i as f32 * 0.08).sin() * 0.35; 2])
            .collect(),
        disk: None,
    });
    let (song, _) =
        storage::add_sample(s.project(), sample, None, 0., s.session.next_id()).unwrap();
    s.session
        .commit("First clip", Author::You, Arc::new(song))
        .unwrap();
    s.start_engine();
    s.seek(6.);
    s.open(Modal::Import);
    s.source_tab(Tab::Song);
    s.select_source(0);
    s
}

#[test]
fn explicit_audition_and_wave_seek_leave_song_transport_and_history_alone() {
    let mut s = fixture();
    let before = s.session.project().clone();
    let rev = s.session.revision();
    assert!(!s.source_active());
    s.seek_source(0.5);
    assert!(!s.source_active());
    assert_eq!(s.status.beat, 6.);
    s.toggle_source();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        s.pump();
        assert_eq!(s.status.beat, 6.);
        assert!(!s.status.playing);
        if s.status.master[0] > 0.01 && s.sources().offset > 1.51 {
            break;
        }
        assert!(
            std::time::Instant::now() < end,
            "Silent audition did not play"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    s.seek_source(0.25);
    s.pump();
    assert!((s.sources().offset - 0.75).abs() < 0.15);
    s.select_source(0);
    s.pump();
    assert!(!s.source_active());
    assert_eq!(s.status.beat, 6.);
    s.toggle_source();
    s.dismiss();
    s.pump();
    assert!(!s.source_active() && !s.status.playing);
    assert_eq!(s.status.beat, 6.);
    assert!(Arc::ptr_eq(&before, s.session.project()));
    assert_eq!(s.session.revision(), rev);
}

#[test]
fn audition_updates_master_but_not_the_first_song_track() {
    let mut s = fixture();
    let tracks = s.project().tracks.len();
    assert!(tracks > 1);
    s.toggle_source();
    let mut status = s.engine.as_ref().unwrap().status();
    status.tracks = vec![[0.6, 0.7]];
    status.master = [0.6, 0.7];
    s.pump_sources(&mut status);
    assert_eq!(status.tracks, vec![[0.; 2]; tracks]);
    assert_eq!(status.master, [0.6, 0.7]);
    assert!(!status.playing);
    assert_eq!(status.beat, 6.);
}

#[test]
fn filtering_large_sets_and_ignoring_stale_decodes() {
    let mut s = fixture();
    let ticket = Arc::new(Progress::default());
    s.ui.dialog.sources.pending = Some(ticket.clone());
    s.source_tab(Tab::Imports);
    s.source_ready(ticket, Err(anyhow::anyhow!("Late")));
    assert!(s.sources().problem.is_none());
    s.catalog.imports = (0..5000).map(|i| format!("Kit {i}.FLAC")).collect();
    s.ui.dialog.input = TextEdit::new("flac KIT 4999");
    assert_eq!(s.matching_sources(), [4999]);
    s.ui.dialog.input = TextEdit::new("");
    let mut rt = rune::Runtime::new(s, crate::ui::view, (540., 420.), rune::Env::new(true, 1.));
    rt.frame(0.);
    assert!(rt.find("source-0").is_some());
    assert!(rt.find("source-4999").is_none());
    rt.update(|s, _| {
        s.source_tab(Tab::Song);
        s.select_source(0);
    });
    rt.frame(0.02);
    for key in [
        "choose-files",
        "source-search",
        "source-wave",
        "source-play",
        "source-place",
        "source-sampler",
    ] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            (0. ..540.).contains(&x) && (0. ..420.).contains(&y),
            "{key}: {x}, {y}"
        );
    }
}
