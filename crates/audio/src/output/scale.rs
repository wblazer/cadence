use super::*;
use crate::tests::project;
use cadence_core::{Automation, Effect, EffectKind, Param, Point, Track};

mod routing;

fn arrangement(count: usize, active: usize) -> Project {
    let mut p = project();
    let mut voice = p.tracks.pop().unwrap();
    voice.gain = 0.7 / (active as f32).sqrt();
    voice.clips[0].notes[0].length = 4.;
    p.tracks.resize(count - active, Track::default());
    for i in 0..active {
        voice.clips[0].notes[0].pitch = 40 + (i % 48) as u8;
        p.tracks.push(voice.clone());
    }
    p.number_objects();
    p.validate().unwrap();
    p
}

fn render(callback: &mut Callback, blocks: usize) -> f32 {
    let mut out = [0f32; 512];
    let stats = allocation_counter::measure(|| {
        for _ in 0..blocks {
            callback.render(&mut out, 2);
        }
    });
    assert_eq!((stats.count_total, stats.count_current), (0, 0));
    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.971));
    out.iter().map(|x| x.abs()).fold(0., f32::max)
}

fn start(ui: &mut Remote) {
    ui.requests.write(Request {
        play_id: 1,
        playing: true,
        ..Request::default()
    });
}

#[test]
fn hot_changes_resolve_voices_automation_and_meters_by_track_id() {
    let mut p = arrangement(4096, 2);
    let mut lead = p.tracks.pop().unwrap();
    let id = lead.id;
    lead.automation.push(Automation {
        param: Param::Pan,
        points: vec![Point {
            beat: 0.,
            value: 1.,
        }],
    });
    lead.inserts.push(Effect::new(EffectKind::LowCut));
    lead.solo = true;
    p.tracks.push(lead);
    let (mut ui, mut callback) = Callback::pair(Arc::new(p.clone()), SILENT_RATE);
    start(&mut ui);
    assert!(render(&mut callback, 8) > 0.01);
    let peaks = ui.peaks.read();
    assert_eq!(peaks.len(), 4096);
    assert_eq!(peaks[4095][0], 0.);
    assert!(peaks[4095][1] > 0.01);
    assert!(peaks[..4095].iter().flatten().all(|v| *v == 0.));

    let mut added = Track {
        id: p.next_id(),
        reverb: 0.,
        ..Track::default()
    };
    p.tracks.insert(0, added.clone());
    let voice = p.tracks.pop().unwrap();
    p.tracks.insert(3297, voice);
    p.tracks.remove(117);
    p.validate().unwrap();
    ui.update(Plan::new(Arc::new(p.clone()), SILENT_RATE as f32));
    assert!(render(&mut callback, 2) > 0.01);
    let peaks = ui.peaks.read();
    assert!(peaks[3296][1] > 0.01);
    assert_eq!(peaks[4095], [0.; 2]);
    assert_eq!(p.tracks[3296].id, id);
    p.tracks[3296].muted = true;
    ui.update(Plan::new(Arc::new(p.clone()), SILENT_RATE as f32));
    assert_eq!(render(&mut callback, 125), 0.);
    assert_eq!(callback.renderer.track_frame(3296), [0.; 2]);
    p.tracks[3296].muted = false;
    ui.update(Plan::new(Arc::new(p.clone()), SILENT_RATE as f32));
    assert!(render(&mut callback, 8) > 0.01);

    p.tracks.remove(3296);
    p.tracks.pop();
    added.id = id;
    p.tracks.push(added);
    ui.update(Plan::new(Arc::new(p), SILENT_RATE as f32));
    assert!(render(&mut callback, 25) < 0.00001);
    for (velocity, blocks) in [(0.8, 8), (0., 160)] {
        assert!(
            ui.keys
                .push(Key {
                    track: id,
                    pitch: 62,
                    velocity,
                    epoch: 0
                })
                .is_ok()
        );
        let peak = render(&mut callback, blocks);
        assert_eq!(peak > 0.0001, velocity > 0., "velocity {velocity}: {peak}");
    }
}

#[test]
fn growing_the_voice_pool_live_does_not_silence_the_back_row() {
    let (mut ui, mut callback) = Callback::pair(Arc::new(arrangement(4, 1)), SILENT_RATE);
    start(&mut ui);
    render(&mut callback, 2);
    let mut p = arrangement(320, 256);
    p.tracks[3].id = p.next_id();
    p.validate().unwrap();
    ui.update(Plan::new(Arc::new(p.clone()), SILENT_RATE as f32));
    assert!(render(&mut callback, 8) > 0.01);
    let peaks = ui.peaks.read();
    assert!(peaks[..64].iter().flatten().all(|&v| v == 0.));
    assert!(peaks[64..].iter().all(|m| m[0] > 0.0001));
    p.tracks.last_mut().unwrap().solo = true;
    ui.update(Plan::new(Arc::new(p), SILENT_RATE as f32));
    render(&mut callback, 36);
    assert!(callback.renderer.track_frame(319)[0] != 0.);
    assert_eq!(callback.renderer.track_frame(318), [0.; 2]);
}

#[test]
fn overfull_chords_warn_before_bouncing_and_live_solo_can_rescue_any_row() {
    let mut p = arrangement(2048, 2048);
    let plan = Plan::new(Arc::new(p.clone()), SILENT_RATE as f32);
    let warning = plan.check_bounce().unwrap_err().to_string();
    assert!(warning.contains("solo fewer parts"));
    let (mut ui, mut callback) = Callback::pair(Arc::new(p.clone()), SILENT_RATE);
    assert!(ui.voice_warning.is_some());
    start(&mut ui);
    render(&mut callback, 1);
    p.tracks.last_mut().unwrap().solo = true;
    let plan = Plan::new(Arc::new(p), SILENT_RATE as f32);
    plan.check_bounce().unwrap();
    ui.update(plan);
    assert!(ui.voice_warning.is_none());
    assert!(render(&mut callback, 12) > 0.0001);
    assert!(ui.peaks.read().last().unwrap()[0] > 0.0001);
}

#[test]
#[ignore = "release study of silent in-memory output; prints times rather than asserting host speed"]
fn track_scale_timing() {
    for (count, active) in [
        (32, 1),
        (32, 32),
        (512, 1),
        (4096, 1),
        (8192, 0),
        (512, 64),
        (256, 128),
        (256, 256),
    ] {
        let p = Arc::new(arrangement(count, active));
        let mut pair = None;
        let allocations = allocation_counter::measure(|| {
            pair = Some(Callback::pair(p.clone(), SILENT_RATE));
        });
        let (mut ui, mut callback) = pair.unwrap();
        start(&mut ui);
        let mut times = [0.; 320];
        let mut swaps = [0.; 10];
        let mut prepare = [0.; 10];
        let mut out = [0f32; 512];
        for (i, elapsed) in times.iter_mut().enumerate() {
            if i % 32 == 0 {
                let mut next = (*p).clone();
                next.tracks.rotate_left(i % count);
                let start = Instant::now();
                ui.update(Plan::new(Arc::new(next), SILENT_RATE as f32));
                prepare[i / 32] = start.elapsed().as_secs_f64() * 1e3;
            }
            let stats = allocation_counter::measure(|| {
                let start = Instant::now();
                callback.render(&mut out, 2);
                *elapsed = start.elapsed().as_secs_f64() * 1e3;
            });
            assert_eq!((stats.count_total, stats.count_current), (0, 0));
            if i % 32 == 0 {
                swaps[i / 32] = *elapsed;
            }
        }
        times.sort_by(f64::total_cmp);
        swaps.sort_by(f64::total_cmp);
        prepare.sort_by(f64::total_cmp);
        println!(
            "{count} rows / {active} voices: renderer+queues {} KiB; 48k×256 ms p50 {:.3}, p99 {:.3}, max {:.3}, {}/320 late; swap p50 {:.3}, max {:.3}; off-thread prepare p50 {:.3}, max {:.3}",
            allocations.bytes_current / 1024,
            times[160],
            times[316],
            times[319],
            times.iter().filter(|t| **t > 256. / 48.).count(),
            swaps[5],
            swaps[9],
            prepare[5],
            prepare[9]
        );
    }
}
