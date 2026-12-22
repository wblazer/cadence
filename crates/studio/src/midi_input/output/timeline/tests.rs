use super::*;
use cadence_core::{Note, PerformancePoint};

fn song() -> Project {
    let mut project = Project::blank("Output");
    project.bpm = 120.;
    project.loop_end = 2.;
    let clip = &mut project.tracks[0].clips[0];
    clip.notes.push(Note {
        id: 3,
        start: 0.,
        length: 1.,
        pitch: 60,
        velocity: 0.8,
    });
    clip.performance.push(PerformancePoint {
        beat: 0.5,
        state: Expression {
            bend: 4096,
            ..Default::default()
        },
    });
    project
}

fn clock() -> Clock {
    Clock {
        project: Arc::new(song()),
        beat: 0.,
        playing: true,
        at: Instant::now(),
    }
}

fn sent(p: &mut Player) -> Vec<Vec<u8>> {
    let mut packets = vec![];
    p.flush(|bytes| {
        packets.push(bytes.to_vec());
        Ok(())
    })
    .unwrap();
    packets
}

#[test]
fn routed_solo_follows_the_bus_but_not_its_detector() {
    let mut clock = clock();
    let project = Arc::make_mut(&mut clock.project);
    project.tracks.push(cadence_core::Track {
        id: 4,
        solo: true,
        ..Default::default()
    });
    project.tracks[0].routing.output = Some(4);
    let mut player = Player::new(1, 3, clock.clone());
    assert_eq!(sent(&mut player), [[0x92, 60, 102]]);
    let project = Arc::make_mut(&mut clock.project);
    project.tracks[0].routing.output = None;
    project.tracks[1].routing.duck = Some(cadence_core::Ducker {
        source: 1,
        ..Default::default()
    });
    player.accept(Command::Sync(clock.clone()));
    assert_eq!(sent(&mut player), [[0x82, 60, 0]]);
    Arc::make_mut(&mut clock.project).tracks[0].routing.output = Some(4);
    player.accept(Command::Sync(clock));
    assert_eq!(sent(&mut player), [[0x92, 60, 102]]);
}

#[test]
fn actual_output_bytes_follow_loop_swing_expression_chase_solo_and_stop() {
    let mut clock = clock();
    let mut player = Player::new(1, 16, clock.clone());
    assert_eq!(sent(&mut player), [[0x9f, 60, 102]]);
    assert_eq!(
        player.advance(clock.at + Duration::from_millis(240)),
        Duration::from_millis(10)
    );
    assert!(sent(&mut player).is_empty());
    player.advance(clock.at + Duration::from_millis(251));
    assert_eq!(sent(&mut player), [[0xef, 0, 96]]);
    let mut step = |p: &mut Player, millis: u64| {
        clock.beat += millis as f64 / 500.;
        clock.at += Duration::from_millis(millis);
        p.advance(clock.at);
        clock.beat = clock.beat.rem_euclid(2.);
        p.accept(Command::Sync(clock.clone()));
        sent(p)
    };
    assert!(step(&mut player, 300).is_empty());
    assert_eq!(step(&mut player, 200), [[0x8f, 60, 0]]);
    assert!(step(&mut player, 300).is_empty());
    assert_eq!(step(&mut player, 200), [[0xef, 0, 64], [0x9f, 60, 102]]);
    player.accept(Command::Stop);
    assert_eq!(sent(&mut player), [[0x8f, 60, 0]]);
    clock.beat = 0.8;
    player.accept(Command::Sync(clock.clone()));
    assert_eq!(sent(&mut player), [[0xef, 0, 96], [0x9f, 60, 102]]);
    Arc::make_mut(&mut clock.project).tracks[0].muted = true;
    player.accept(Command::Sync(clock.clone()));
    assert_eq!(sent(&mut player), [[0x8f, 60, 0], [0xef, 0, 64]]);
    let project = Arc::make_mut(&mut clock.project);
    project.tracks[0].muted = false;
    project.swing = 1.;
    project.tracks[0].clips[0].notes[0].start = 0.25;
    clock.beat = 0.3;
    player.accept(Command::Sync(clock.clone()));
    assert!(sent(&mut player).is_empty());
    player.advance(clock.at + Duration::from_millis(51));
    assert_eq!(sent(&mut player), [[0x9f, 60, 102]]);
}

#[test]
fn panic_no_hanging_unisons_and_heartbeat_stall_cleanup() {
    let mut clock = clock();
    let mut player = Player::new(1, 2, clock.clone());
    player.accept(Command::Key(60, 93));
    assert_eq!(
        sent(&mut player),
        [[0x91, 60, 102], [0x81, 60, 0], [0x91, 60, 93]]
    );
    player.accept(Command::Key(60, 0));
    assert!(sent(&mut player).is_empty());
    player.accept(Command::Panic);
    assert_eq!(
        sent(&mut player),
        [[0x81, 60, 0], [0xb1, 64, 0], [0xb1, 123, 0], [0xb1, 120, 0]]
    );
    player.accept(Command::Sync(clock.clone()));
    assert!(sent(&mut player).is_empty());
    clock.playing = false;
    player.accept(Command::Sync(clock.clone()));
    player.accept(Command::Key(66, 127));
    player.accept(Command::Wheel(Expression {
        pressure: 60,
        ..Default::default()
    }));
    assert_eq!(sent(&mut player), [vec![0x91, 66, 127], vec![0xd1, 60]]);
    player.advance(clock.at + Duration::from_secs(2));
    assert_eq!(sent(&mut player), [vec![0x81, 66, 0], vec![0xd1, 0]]);
    player.accept(Command::Close);
    assert!(sent(&mut player).is_empty());
}

#[test]
fn a_late_pre_wrap_heartbeat_cannot_strike_the_downbeat_twice() {
    let mut clock = clock();
    clock.beat = 1.99;
    let mut p = Player::new(1, 1, clock.clone());
    assert_eq!(sent(&mut p), [[0xe0, 0, 96]]);
    clock.at += Duration::from_millis(6);
    p.advance(clock.at);
    assert_eq!(sent(&mut p), [[0xe0, 0, 64], [0x90, 60, 102]]);
    p.accept(Command::Sync(clock.clone()));
    p.advance(clock.at + Duration::from_millis(10));
    assert!(sent(&mut p).is_empty());
}

#[test]
fn a_rescore_keeps_unchanged_controller_values_steady() {
    let mut clock = clock();
    clock.beat = 1.5;
    let mut p = Player::new(1, 1, clock.clone());
    assert_eq!(sent(&mut p), [[0xe0, 0, 96]]);
    Arc::make_mut(&mut clock.project).tracks[0].clips[0].notes[0].velocity = 0.1;
    p.accept(Command::Sync(clock));
    assert!(sent(&mut p).is_empty());
}
