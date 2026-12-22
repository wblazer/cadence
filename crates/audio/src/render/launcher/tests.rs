use super::*;
use crate::tests::project;
use LaunchGrid::*;
use LaunchMove::*;
use cadence_core::{
    AudioRegion, Conductor, Edit, LaunchRun, Media, MeterPoint, Sample, TempoPoint,
};

fn mapped() -> Project {
    let mut p = project();
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 1.25,
                bpm: 87.,
                ramp: true,
            },
            TempoPoint {
                beat: 2.31,
                bpm: 155.,
                ramp: false,
            },
            TempoPoint {
                beat: 4.,
                bpm: 101.,
                ramp: true,
            },
        ],
        vec![
            MeterPoint {
                beat: 0.,
                numerator: 5,
                denominator: 8,
            },
            MeterPoint {
                beat: 2.125,
                numerator: 7,
                denominator: 16,
            },
        ],
    )
    .unwrap();
    p.looping = true;
    p.loop_start = 0.12;
    p.loop_end = 0.43;
    p.length = 8.;
    p.swing = 0.71;
    let mut t = p.tracks[0].clone();
    t.id = 4;
    t.clips = vec![Clip {
        id: 5,
        name: "Rust".into(),
        start: 1.17,
        length: 0.82,
        audio: Some(AudioRegion {
            source: 6,
            reverse: true,
            offset: 0.01,
            ..Default::default()
        }),
        ..Default::default()
    }];
    p.tracks.push(t);
    p.media = vec![Media {
        id: 6,
        sample: Arc::new(Sample {
            disk: None,
            name: "Tick".into(),
            sample_rate: 48000,
            frames: vec![[0.23, -0.21]; 48000],
        }),
    }];
    p.validate().unwrap();
    p
}

fn setup(p: &Project, sr: f32) -> (Renderer, LaunchControl) {
    let mut plan = Plan::new(Plan::launcher_backing(p), sr);
    let control = plan.enable_launcher(p, sr);
    (Renderer::new(plan, sr, false), control)
}

fn cue(
    r: &mut Renderer,
    ctl: &mut LaunchControl,
    action: LaunchMove,
    grid: LaunchGrid,
) -> LaunchReceipt {
    ctl.queue(&[action], grid).unwrap();
    r.launch_block(256);
    ctl.receipt().unwrap()
}

fn fire(clip: u64) -> LaunchMove {
    Fire { clip, once: false }
}

#[test]
fn short_loops_track_the_clock_even_when_several_cycles_fit_in_a_sample() {
    let mut p = project();
    p.bpm = 240.;
    let c = &mut p.tracks[0].clips[0];
    c.length = cadence_core::MIN_BEAT;
    c.notes.clear();
    let length = c.length;
    p.validate().unwrap();
    let (mut r, mut ctl) = setup(&p, 8000.);
    cue(&mut r, &mut ctl, fire(2), Now);
    for _ in 0..800 {
        let now = r.beat + 0.5 * r.step;
        r.frame();
        let live = r.plan.deck.as_ref().unwrap().lanes[0]
            .live
            .as_ref()
            .unwrap();
        assert!(live.start <= now + 1e-12 && live.end >= now - 1e-12);
        assert!((live.end - live.start - length).abs() < 1e-12);
    }
}

#[test]
fn off_grid_pcm_starts_and_cuts_on_exact_conductor_frames_not_ui_ticks() {
    let p = mapped();
    for sr in [8000, 44100, 48000, 96000] {
        let (mut r, mut ctl) = setup(&p, sr as f32);
        r.frame();
        assert!(!r.playing);
        assert_eq!(cue(&mut r, &mut ctl, fire(2), TwoBars).beat, 0.);
        for _ in 0..777 {
            r.frame();
        }
        let receipt = cue(&mut r, &mut ctl, fire(5), Bar);
        assert_eq!(receipt.beat, 2.125);
        let start = p.sample_at(2.125, sr);
        let stop = p.sample_at(2.375, sr);
        for i in 777..stop + 10 {
            if i == start + 71 {
                assert_eq!(cue(&mut r, &mut ctl, Stop { track: 4 }, Pulse).beat, 2.375);
            }
            r.frame();
            let sound = r.track_frame(1)[0].abs() > 0.001;
            assert_eq!(sound, (start..stop).contains(&i), "rate {sr}, frame {i}");
        }
        println!("launcher PCM @ {sr} Hz: [{start}, {stop})");
    }
}

#[test]
fn supersede_then_cancel_never_plays_an_old_cue_or_bounces_the_song_loop() {
    let p = mapped();
    let (mut r, mut ctl) = setup(&p, 48000.);
    cue(&mut r, &mut ctl, fire(2), Now);
    for _ in 0..300 {
        r.frame();
    }
    assert_eq!(cue(&mut r, &mut ctl, fire(5), TwoBars).beat, 3.875);
    assert!(cue(&mut r, &mut ctl, fire(5), Bar).superseded);
    assert!(cue(&mut r, &mut ctl, Cancel { track: 4 }, Pulse).superseded);
    assert!(!cue(&mut r, &mut ctl, Cancel { track: 4 }, Pulse).superseded);
    assert!(ctl.queue(&[fire(2), Stop { track: 1 }], Now).is_err());
    assert!(ctl.queue(&[fire(9999)], Bar).is_err());
    for _ in 0..120000 {
        r.frame();
        assert_eq!(r.track_frame(1), SILENCE);
    }
    assert!(r.beat > 3.875);
    let finish = cue(&mut r, &mut ctl, Finish, HalfPulse);
    for _ in 0..9000 {
        r.frame();
    }
    assert!(!r.playing);
    assert_eq!(r.beat, finish.beat);
}

#[test]
fn expression_follows_the_pad_cycle_not_the_timeline_start() {
    use cadence_core::{Expression, PerformancePoint};
    let mut p = mapped();
    let midi = &mut p.tracks[0].clips[0];
    midi.start = 4.23;
    midi.length = 0.7;
    midi.notes[0].start = 0.;
    midi.notes[0].length = 0.68;
    midi.performance = vec![
        PerformancePoint {
            beat: 0.,
            state: Expression {
                bend: 1414,
                ..Default::default()
            },
        },
        PerformancePoint {
            beat: 0.25,
            state: Expression {
                bend: -2222,
                ..Default::default()
            },
        },
    ];
    p.validate().unwrap();
    let (mut r, mut ctl) = setup(&p, 44100.);
    cue(&mut r, &mut ctl, fire(2), Bar);
    let swung = 0.7 + f64::from(p.swing) * 0.15;
    for (beat, bend) in [
        (0.1, Some(1414)),
        (0.4, Some(-2222)),
        (swung - 0.001, None),
        (swung + 0.001, Some(1414)),
        (1.1, Some(-2222)),
    ] {
        while r.beat < beat {
            r.frame();
        }
        let v = r.voices.iter().find(|v| !v.released());
        assert_eq!(v.map(|v| v.expression.bend), bend, "beat {beat}");
    }
}

#[test]
fn one_shot_pcm_and_swing_keep_their_own_length_on_a_shared_clock() {
    let mut p = mapped();
    let midi = &mut p.tracks[0].clips[0];
    midi.start = 0.127;
    midi.length = 0.87;
    midi.notes[0].start = 0.25;
    midi.notes[0].length = 0.125;
    let (mut r, mut ctl) = setup(&p, 44100.);
    ctl.queue(
        &[
            fire(2),
            Fire {
                clip: 5,
                once: true,
            },
        ],
        Bar,
    )
    .unwrap();
    let edge = (p.duration(1.17, 0.82) * 44100.).round() as usize;
    let hit = p.sample_at(0.25 + p.swing as f64 * 0.15, 44100) as usize;
    let mut first = None;
    let stats = allocation_counter::measure(|| {
        r.launch_block(256);
        for i in 0..edge * 3 {
            r.frame();
            assert_eq!(r.track_frame(1)[0] != 0., i < edge, "frame {i}");
            if !r.voices.is_empty() && first.is_none() {
                first = Some(i);
            }
        }
    });
    assert_eq!(stats.count_total, 0);
    assert_eq!(stats.count_current, 0);
    assert_eq!(first, Some(hit));
    assert!(r.voices.iter().any(|v| v.hit.off > 1.));
}

#[test]
fn repeated_reversed_region_matches_capture_after_partial_last_cycle() {
    let mut p = mapped();
    for (i, f) in Arc::make_mut(&mut p.media[0].sample)
        .frames
        .iter_mut()
        .enumerate()
    {
        *f = [(i as f32 / 5000.).cos() * 0.1, -0.2];
    }
    p.tracks[1].clips[0].audio.as_mut().unwrap().fade_in = 0.05;
    let rendered = p
        .apply(
            &[Edit::LaunchTake {
                runs: vec![LaunchRun {
                    clip: 5,
                    start: 0.,
                    end: 3.5,
                    once: false,
                }],
                end: 3.5,
            }],
            7,
            &[],
        )
        .unwrap()
        .project;
    let (mut r, mut ctl) = setup(&p, 48000.);
    cue(&mut r, &mut ctl, fire(5), Bar);
    let mut offline = Renderer::new(Plan::new(rendered, 48000.), 48000., true);
    offline.play();
    for i in 0..p.sample_at(3.5, 48000) {
        let a = r.frame();
        let b = offline.frame();
        assert!((a[0] - b[0]).abs() < 0.0001, "frame {i}: {a:?} vs {b:?}");
    }
}

#[test]
fn long_disk_audio_primes_near_a_reverse_tail_without_pcm_copies() {
    let mut p = mapped();
    let dir = tempfile::tempdir().unwrap();
    let mut w = crate::MediaWriter::new(dir.path(), 48000).unwrap();
    let second = vec![[0.19, -0.17]; 48000];
    for _ in 0..38 {
        w.write(&second).unwrap();
    }
    p.media[0].sample = w.finish("Tape".into(), 0).unwrap();
    p.tracks[1].clips[0].audio.as_mut().unwrap().offset = 37.;
    p.validate().unwrap();
    let (mut r, mut ctl) = setup(&p, 48000.);
    assert!(Arc::ptr_eq(
        &r.plan.project.media[0].sample,
        &p.media[0].sample
    ));
    ctl.queue(&[fire(5)], Now).unwrap();
    let receipt = ready(&mut r, &mut ctl);
    assert_eq!(receipt.beat, 0.);
    assert!(receipt.decline.is_none());
    let mut sounded = false;
    for _ in 0..100 {
        r.frame();
        if r.track_frame(1)[0] > 0.01 {
            sounded = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    assert!(sounded);
    assert_eq!(r.media_status(), (0, 0));
}

#[test]
fn prepare_and_return_keep_transport_silent_and_move_heap_ownership_off_the_callback() {
    let p = mapped();
    let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), 48000.), 48000., false);
    r.play();
    for _ in 0..125 {
        r.frame();
    }
    let mut next = Plan::new(Plan::launcher_backing(&p), 48000.);
    let mut ctl = next.enable_launcher(&p, 48000.);
    ctl.queue(&[fire(2), fire(5)], Bar).unwrap();
    let stats = allocation_counter::measure(|| {
        r.replace(&mut next);
        assert!(!r.playing);
        r.launch_block(256);
        for _ in 0..512 {
            r.frame();
        }
        assert!(r.playing);
        assert!(r.track_frame(1)[0] > 0.01);
        r.replace(&mut next);
        r.seek(2.339);
        assert!(!r.playing);
        assert_eq!(r.beat, 2.339);
        for _ in 0..2048 {
            r.frame();
        }
        assert_eq!(r.frame(), SILENCE);
    });
    assert_eq!(stats.count_total, 0);
    assert_eq!(stats.count_current, 0);
}

#[test]
fn audio_reservations_decline_an_oversize_scene_atomically_and_recover() {
    let mut p = mapped();
    p.length = 400.;
    let t = p.tracks[1].clone();
    let mut scene = vec![fire(5)];
    for i in 0..128 {
        let mut row = t.clone();
        row.id = 7 + 2 * i as u64;
        row.clips[0].id = row.id + 1;
        row.clips[0].start = 4. + i as f64;
        scene.push(fire(row.clips[0].id));
        p.tracks.push(row);
    }
    let dir = tempfile::tempdir().unwrap();
    for i in 0..2 {
        let mut writer = crate::MediaWriter::new(dir.path(), 48000).unwrap();
        writer.write(&vec![[0.12, -0.11]; 48000]).unwrap();
        let id = 1001 + i;
        p.media.push(Media {
            id,
            sample: writer.finish("Stem".into(), 0).unwrap(),
        });
        p.tracks[128 + i as usize].clips[0]
            .audio
            .as_mut()
            .unwrap()
            .source = id;
    }
    p.validate().unwrap();
    let (mut r, mut ctl) = setup(&p, 48000.);
    r.plan.deck.as_mut().unwrap().buffer.limit =
        cadence_core::STREAM_ROLLING + cadence_core::STREAM_ATTACK;
    ctl.queue(&scene, Bar).unwrap();
    r.launch_block(256);
    assert!(!r.playing);
    for _ in &scene {
        assert!(
            ctl.receipt()
                .unwrap()
                .decline
                .unwrap()
                .contains("disk buffers")
        );
    }
    assert!(!ctl.pending());
    ctl.queue(&scene[..128], Now).unwrap();
    assert!(ready(&mut r, &mut ctl).decline.is_none());
    for _ in 1..128 {
        assert!(ctl.receipt().unwrap().decline.is_none());
    }
    let stats = allocation_counter::measure(|| {
        r.frame();
    });
    assert_eq!(stats.count_total, 0);
    assert_eq!(stats.count_current, 0);
    assert!(r.playing);
    assert_eq!(r.plan.deck.as_ref().unwrap().audio.len(), 128);
    for i in 1..=128 {
        assert!(r.track_frame(i)[0] > 0.01);
    }
}

fn ready(r: &mut Renderer, ctl: &mut LaunchControl) -> LaunchReceipt {
    for _ in 0..100 {
        let stats = allocation_counter::measure(|| r.launch_block(256));
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
        if let Some(receipt) = ctl.receipt() {
            return receipt;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    panic!("No launch receipt");
}

#[test]
fn cold_switch_keeps_the_live_lane_until_the_whole_batch_is_ready() {
    for damage in [false, true] {
        let mut p = mapped();
        let dir = tempfile::tempdir().unwrap();
        let mut writer = crate::MediaWriter::recording(dir.path(), 48000, "Cue").unwrap();
        writer.write(&vec![[0.16, -0.12]; 48000]).unwrap();
        p.media[0].sample = writer.finish("Pass".into(), 0).unwrap();
        let (mut r, mut ctl) = setup(&p, 48000.);
        cue(&mut r, &mut ctl, fire(2), Now);
        for _ in 0..128 {
            r.frame();
        }
        if damage {
            let path = dir
                .path()
                .read_dir()
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_len(100)
                .unwrap();
        }
        ctl.queue(&[Stop { track: 1 }, fire(5)], Now).unwrap();
        r.launch_block(256);
        assert!(ctl.pending() && ctl.receipt().is_none());
        let before = r.beat;
        for _ in 0..256 {
            r.frame();
        }
        assert!(r.beat > before);
        assert!(r.plan.deck.as_ref().unwrap().lanes[0].live.is_some());
        assert_eq!(r.track_frame(1), SILENCE);
        let receipt = ready(&mut r, &mut ctl);
        assert_eq!(receipt.beat, r.beat);
        assert_eq!(receipt.decline.is_some(), damage);
        assert_eq!(receipt.decline, ctl.receipt().unwrap().decline);
        r.frame();
        assert_eq!(
            r.plan.deck.as_ref().unwrap().lanes[0].live.is_some(),
            damage
        );
        assert_eq!(r.track_frame(1) == SILENCE, damage);
        assert_eq!(r.media_status().0, 0);
        assert_eq!(r.media_status().1 > 0, damage);
    }
}
