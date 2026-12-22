use super::*;
use std::time::{Duration, Instant};

fn studio() -> Studio {
    let mut s = Studio::new();
    s.start_engine();
    s
}

fn until(s: &mut Studio, condition: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !condition(s) {
        s.pump();
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "timeout: {:?} {:?}",
            s.launcher.summary(),
            s.notice
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn fire(clip: u64) -> LaunchAction {
    LaunchAction::Fire {
        clips: vec![clip],
        replace: false,
        once: false,
        grid: None,
    }
}

#[test]
fn launcher_human_ownership_stale_generation_and_return() {
    let mut s = studio();
    s.seek(3.123);
    let before = s.session.project().clone();
    let rev = s.session.revision();
    let clip = s.selection.clip.unwrap();
    assert!(s.launch(0, LaunchAction::Open, Author::Agent).is_ok());
    assert!(s.launch(0, fire(clip), Author::Agent).is_err());
    assert!(!s.status.playing);
    s.launch(1, fire(clip), Author::Agent).unwrap();
    until(&mut s, |s| s.status.playing && s.status.beat > 0.03);
    s.perform(LaunchAction::Grid {
        grid: LaunchGrid::TwoBars,
    });
    let generation = s.launcher.generation;
    assert!(
        s.launch(
            generation,
            LaunchAction::Back { discard: true },
            Author::Agent
        )
        .is_err()
    );
    assert!(
        s.launch(
            generation,
            LaunchAction::Back { discard: false },
            Author::You
        )
        .is_err()
    );
    s.act(Command::Seek { beat: 9. });
    s.act(Command::Undo);
    s.act(Command::Play);
    assert_eq!(s.session.revision(), rev);
    assert!(s.status.beat < 2.);
    s.perform(LaunchAction::Back { discard: true });
    assert!(!s.status.playing && !s.launcher.active());
    assert_eq!(s.status.beat, 3.123);
    assert_eq!(s.session.project(), &before);
    until(&mut s, |s| {
        s.engine.as_ref().unwrap().status().beat == 3.123
    });
    assert_eq!(s.session.revision(), rev);
}

#[test]
fn launcher_routes_the_audible_source_of_a_soloed_bus() {
    let mut p = Project::blank("Bus");
    let mut bus = p.tracks[0].clone();
    bus.id = 4;
    bus.clips.clear();
    bus.solo = true;
    p.tracks.push(bus);
    p.tracks[0].routing.output = Some(4);
    p.validate().unwrap();
    let board = Board::new(&p);
    assert!(!board.muted(&p.tracks[0]));
    p.tracks[1].muted = true;
    assert!(Board::new(&p).muted(&p.tracks[0]));
}

#[test]
fn launcher_blocks_performance_preview_and_commit_before_and_during_play() {
    let mut s = studio();
    let rev = s.session.revision();
    let clip = s.selection.clip.unwrap();
    let edit = Edit::Performance {
        clip,
        points: vec![PerformancePoint {
            beat: 0.,
            state: Expression {
                bend: -1536,
                ..Default::default()
            },
        }],
    };
    s.trial(std::slice::from_ref(&edit));
    assert!(s.preview.is_some());
    s.open_launcher();
    assert!(!s.launcher.active());
    s.cancel_preview();
    s.open_launcher();
    for playing in [false, true] {
        if playing {
            s.perform(fire(clip));
            until(&mut s, |s| s.status.playing);
        }
        s.trial(std::slice::from_ref(&edit));
        s.edit("Bend", vec![edit.clone()]);
        assert!(s.preview.is_none());
        assert_eq!(s.session.revision(), rev);
        assert!(s.launcher.active());
    }
    s.perform(LaunchAction::Back { discard: true });
}

#[test]
fn automation_preview_and_launcher_cannot_steal_each_others_plan() {
    let mut s = studio();
    let rev = s.session.revision();
    let edit = Edit::Automate {
        track: s.selection.track.unwrap(),
        param: Param::Gain,
        points: vec![Point {
            beat: 0.,
            value: 0.34,
        }],
    };
    s.trial(std::slice::from_ref(&edit));
    assert!(s.hand_editing());
    s.open_launcher();
    assert!(!s.launcher.active());
    assert!(s.preview.is_some());
    s.cancel_preview();
    s.open_launcher();
    assert!(s.launcher.active());
    s.trial(std::slice::from_ref(&edit));
    assert!(s.preview.is_none());
    s.perform(fire(s.selection.clip.unwrap()));
    until(&mut s, |s| s.status.playing);
    s.trial(std::slice::from_ref(&edit));
    s.edit("Automate gain", vec![edit]);
    assert!(s.preview.is_none());
    assert_eq!(s.session.revision(), rev);
    s.perform(LaunchAction::Back { discard: true });
    assert!(!s.launcher.active());
}

#[test]
fn scene_then_alternate_queues_cancels_and_captures_only_heard_material() {
    let mut s = studio();
    let before = s.session.project().clone();
    let clip = s.selection.clip.unwrap();
    let track = s.selection.track.unwrap();
    s.open_launcher();
    s.perform(fire(clip));
    until(&mut s, |s| s.status.playing && s.status.beat > 0.125);
    s.perform(LaunchAction::Snapshot);
    s.perform(LaunchAction::Scene {
        scene: 2,
        once: false,
        grid: Some(LaunchGrid::TwoBars),
    });
    s.perform(LaunchAction::Stop {
        track: Some(track),
        grid: None,
    });
    until(&mut s, |s| {
        !s.launcher.jam.as_ref().unwrap().control.pending()
    });
    let (live, queued) = s
        .launcher
        .jam
        .as_ref()
        .unwrap()
        .state(&before, track, s.status.beat);
    assert_eq!(live.unwrap().clip, Some(clip));
    assert_eq!(queued.unwrap().beat, 4.);
    assert!(queued.unwrap().clip.is_none());
    s.perform(LaunchAction::Cancel { track: None });
    s.perform(LaunchAction::Finish {
        grid: Some(LaunchGrid::Pulse),
    });
    until(&mut s, |s| s.launcher.jam.as_ref().unwrap().stopped);
    assert_eq!(s.status.beat, 1.);
    s.perform(LaunchAction::Take { end: None });
    assert_eq!(s.session.original(), &before);
    assert!(s.session.variation().is_some());
    assert_eq!(s.project().clip_count(), 1);
    assert_eq!(s.project().length, 1.);
    assert!(!s.status.playing);
    s.act(Command::Keep);
    let changed = s.session.project().clone();
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &before);
    s.act(Command::Redo);
    assert_eq!(s.session.project(), &changed);
    let json = serde_json::to_string(&changed).unwrap();
    let reopened: Project = serde_json::from_str(&json).unwrap();
    reopened.validate().unwrap();
    assert_eq!(&reopened, changed.as_ref());
}

#[test]
fn launch_source_board_keeps_off_grid_and_stacked_starts() {
    let mut p = Project::blank("Stack");
    let mut c = p.tracks[0].clips[0].clone();
    c.start = 0.27;
    p.tracks[0].clips.extend([c.clone(), c]);
    p.number_objects();
    let board = Board::new(&p);
    assert_eq!(board.scenes.len(), 3);
    assert_eq!(board.scenes[1].start, Some(0.27));
    assert_ne!(board.scenes[1].pad(0), board.scenes[2].pad(0));
}
