use super::*;
use crate::tests::project;
use cadence_core::{Conductor, Expression, LaunchGrid, MeterPoint, PerformancePoint, TempoPoint};
use cadence_grid::{Graph, Unit};
use serde_json::json;

const SR: f32 = 48000.;

fn setup() -> Project {
    let mut p = project();
    p.length = 12.;
    p.bpm = 76.;
    p.conductor = Conductor::new(
        vec![TempoPoint {
            beat: 8.,
            bpm: 166.,
            ramp: true,
        }],
        vec![MeterPoint {
            beat: 4.,
            numerator: 7,
            denominator: 8,
        }],
    )
    .unwrap();
    let clip = &mut p.tracks[0].clips[0];
    clip.length = 12.;
    clip.notes[0].start = 0.375;
    clip.notes[0].length = 11.;
    clip.performance = vec![PerformancePoint {
        beat: 1.25,
        state: Expression {
            modulation: 127,
            ..Default::default()
        },
    }];
    p.tracks[0].patch.graph = Some(Arc::new(
        serde_json::from_value(json!({
            "name":"Probe","nodes":[
                {"id":1,"unit":{"kind":"phase","sync":"song"}},
                {"id":2,"unit":{"kind":"phase","sync":"note"}},
                {"id":3,"unit":{"kind":"phase","sync":"bar"}},
                {"id":4,"unit":{"kind":"control","source":"wheel"}},
                {"id":5,"unit":{"kind":"control","source":"pressure"}},
                {"id":6,"unit":{"kind":"lane","phase":1,"length":4,"values":[0,7,12,19,0,0,0,0]}},
                {"id":7,"unit":{"kind":"pulse","phase":1,"steps":4,"hits":1,"fill":4}},
                {"id":8,"unit":{"kind":"envelope","gate":7,"attack":0,"sustain":1,"release":0}},
                {"id":9,"unit":{"kind":"add","a":2,"b":3}},
                {"id":10,"unit":{"kind":"add","a":9,"b":5}},
                {"id":11,"unit":{"kind":"osc","pitch":6,"phase":10}},
                {"id":12,"unit":{"kind":"multiply","a":11,"b":8}}
            ],"left":12
        }))
        .unwrap(),
    ));
    p.validate().unwrap();
    p
}

fn signal(r: &Renderer, pitch: u8, id: u16) -> f32 {
    let v = r
        .voices
        .iter()
        .find(|v| !v.released() && v.hit.pitch == pitch)
        .unwrap();
    v.grid_signal(r.plan.strips[v.hit.track].program.as_ref().unwrap(), id)
}

fn close(actual: f32, expected: f64) {
    assert!(
        (f64::from(actual) - expected).abs() < 0.0001,
        "{actual} != {expected}"
    );
}

fn run(r: &mut Renderer, n: usize) {
    for _ in 0..n {
        r.frame();
    }
}

#[test]
fn held_key_tracks_conductor_at_the_nearest_frame_including_fill() {
    let p = setup();
    for rate in [8000, 44100, 96000] {
        let mut r = Renderer::new(
            Plan::new(Arc::new(p.clone()), rate as f32),
            rate as f32,
            true,
        );
        r.play();
        let mut frame = 0;
        for i in 2..=36 {
            let beat = i as f64 * 0.25;
            let f = p.sample_at(beat, rate);
            run(&mut r, (f - frame) as usize);
            assert_eq!(signal(&r, 69, 7), 0.);
            let last = signal(&r, 69, 6);
            r.frame();
            frame = f + 1;
            let pitch = signal(&r, 69, 6);
            assert_eq!(pitch, [0., 7., 12., 19.][i % 4]);
            assert_ne!(pitch, last);
            let hit = f32::from(i % 4 == 0 || i >= 5);
            assert_eq!(signal(&r, 69, 7), hit);
            assert_eq!(signal(&r, 69, 8), hit);
            let m = p.measure(beat);
            close(signal(&r, 69, 3), (beat - m.start) / (m.end - m.start));
        }
    }
}

#[test]
fn chase_wrap_rebuild_pause_and_held_keys_have_distinct_origins() {
    let mut p = setup();
    p.looping = true;
    p.loop_start = 4.3125;
    p.loop_end = 4.8125;
    let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), SR), SR, false);
    r.seek(4.51);
    r.play();
    r.frame();
    close(signal(&r, 69, 1), 0.51);
    close(signal(&r, 69, 2), 0.135);
    close(signal(&r, 69, 3), 0.51 / 3.5);
    assert_eq!(signal(&r, 69, 4), 1.);
    r.note_on(1, 60, 0.85);
    r.note_on(1, 64, 0.85);
    r.express(
        1,
        1 << 64,
        Expression {
            pressure: 100,
            ..Default::default()
        },
    );
    while r.beat > 4.5 {
        r.frame();
    }
    close(signal(&r, 69, 2), 0.9375);
    close(signal(&r, 60, 2), 0.3025);
    close(signal(&r, 64, 5), 100. / 127.);
    assert_eq!(signal(&r, 60, 5), 0.);
    assert_eq!(signal(&r, 69, 5), 0.);
    let graph = Arc::make_mut(p.tracks[0].patch.graph.as_mut().unwrap());
    if let Unit::Pulse { hits, .. } = &mut graph.nodes[6].unit {
        *hits = 2;
    }
    p.bpm = 130.;
    p.conductor = Conductor::new(
        vec![],
        vec![MeterPoint {
            beat: 4.,
            numerator: 3,
            denominator: 4,
        }],
    )
    .unwrap();
    let mut incoming = Plan::new(Arc::new(p), SR);
    let position = r.beat;
    r.replace(&mut incoming);
    r.frame();
    close(signal(&r, 69, 2), position - 4.375 + 1.);
    close(signal(&r, 69, 3), (position - 4.) / 3.);
    close(signal(&r, 64, 5), 100. / 127.);
    r.pause();
    assert!(r.voices.is_empty());
    let stopped = r.beat;
    r.note_on(1, 60, 1.);
    run(&mut r, 4800);
    assert_eq!(r.beat, stopped);
    close(signal(&r, 60, 2), 130. / 600.);
    close(signal(&r, 60, 1), (stopped + 130. / 600.).fract());
    r.play();
    r.frame();
    close(signal(&r, 60, 2), 130. / 600.);
    close(signal(&r, 60, 1), stopped.fract());
    r.seek(0.);
    assert!(r.voices.is_empty());
}

#[test]
fn launcher_reads_local_gestures_without_moving_transport_phase() {
    let mut p = setup();
    let c = &mut p.tracks[0].clips[0];
    c.start = 5.4375;
    c.length = 2.;
    c.notes[0].length = 1.5;
    p.validate().unwrap();
    let mut plan = Plan::new(Plan::launcher_backing(&p), SR);
    let mut ctl = plan.enable_launcher(&p, SR);
    let mut r = Renderer::new(plan, SR, false);
    ctl.queue(
        &[launcher::LaunchMove::Fire {
            clip: 2,
            once: false,
        }],
        LaunchGrid::Now,
    )
    .unwrap();
    r.launch_block(256);
    for (beat, wheel) in [(0.55, 0.), (1.6, 1.), (2.55, 0.)] {
        while r.beat < beat {
            r.frame();
        }
        close(signal(&r, 69, 1), beat.fract());
        close(signal(&r, 69, 2), (beat - 0.375).fract());
        close(signal(&r, 69, 3), beat / 4.);
        assert_eq!(signal(&r, 69, 4), wheel);
    }
}

#[test]
fn pressure_is_a_polyphonic_audio_source_not_just_a_tone_change() {
    let mut p = setup();
    p.tracks[0].clips.clear();
    p.tracks[0].patch.graph = Some(Arc::new(
        serde_json::from_value(json!({
            "nodes":[
                {"id":1,"unit":{"kind":"control","source":"pressure"}},
                {"id":2,"unit":{"kind":"osc"}},
                {"id":3,"unit":{"kind":"multiply","a":1,"b":2}}
            ],"left":3
        }))
        .unwrap(),
    ));
    let mut r = Renderer::new(Plan::new(Arc::new(p), SR), SR, false);
    r.note_on(1, 69, 1.);
    r.note_on(1, 81, 1.);
    assert!((0..2048).all(|_| r.frame() == SILENCE));
    for (pitch, expected) in [(69, 220), (81, 440)] {
        r.express(1, u128::MAX, Expression::default());
        r.express(
            1,
            1 << pitch,
            Expression {
                pressure: 127,
                ..Default::default()
            },
        );
        run(&mut r, 1024);
        let wave: Vec<_> = (0..24000).map(|_| r.frame()[0]).collect();
        assert!(wave.iter().copied().fold(0., f32::max) > 0.04);
        let crossings = wave.windows(2).filter(|x| x[0] <= 0. && x[1] > 0.).count();
        assert!(crossings.abs_diff(expected) <= 1);
    }
}

#[test]
fn no_allocations_during_performance_rebuild_wrap_and_chase() {
    let mut p = setup();
    p.looping = true;
    p.loop_start = 0.6;
    p.loop_end = 1.;
    let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), SR), SR, false);
    p.tracks[0].patch.graph = Some(Arc::new(cadence_grid::presets().remove(5).1));
    let mut incoming = Plan::new(Arc::new(p), SR);
    let stats = allocation_counter::measure(|| {
        r.play();
        r.seek(0.93);
        run(&mut r, 5000);
        r.replace(&mut incoming);
        r.note_on(1, 65, 1.);
        r.express(
            1,
            1 << 65,
            Expression {
                modulation: 117,
                ..Default::default()
            },
        );
        run(&mut r, 24000);
        r.note_off(1, 65);
        r.pause();
    });
    assert_eq!((stats.count_total, stats.count_current), (0, 0));
}

#[test]
#[ignore = "release voice cost study"]
fn block_cost() {
    const N: usize = 32;
    let mut devices = vec![
        ("Synth".to_string(), None),
        ("Sea Glass".to_string(), Some(Graph::default())),
    ];
    devices.extend(
        cadence_grid::presets()
            .into_iter()
            .skip(5)
            .map(|(name, g)| (name, Some(g))),
    );
    println!("voice {} bytes; limit {VOICE_LIMIT}", size_of::<Voice>());
    for (name, g) in devices {
        let mut p = setup();
        let t = &mut p.tracks[0];
        t.patch.graph = g.map(Arc::new);
        let mut tracks = vec![t.clone(); N];
        for t in &mut tracks {
            t.clips[0].performance = (0..1024)
                .map(|i| PerformancePoint {
                    beat: i as f64 / 100.,
                    state: Expression {
                        modulation: (i % 128) as u8,
                        pressure: (i % 128) as u8,
                        ..Default::default()
                    },
                })
                .collect();
        }
        p.tracks = tracks;
        p.number_objects();
        p.validate().unwrap();
        let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), SR), SR, false);
        let mut incoming = Plan::new(Arc::new(p), SR);
        r.play();
        r.seek(1.);
        run(&mut r, 1024);
        assert_eq!(r.voices.len(), N);
        let mut samples = [0; 256];
        let stats = allocation_counter::measure(|| {
            for (i, t) in samples.iter_mut().enumerate() {
                let time = std::time::Instant::now();
                if i % 32 == 0 {
                    r.replace(&mut incoming);
                }
                for _ in 0..256 {
                    std::hint::black_box(r.frame());
                }
                *t = time.elapsed().as_micros();
            }
        });
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
        samples.sort_unstable();
        println!(
            "{name}: 32x256 frames p50 {} p95 {} p99 {} max {} µs; alloc/free 0",
            samples[127], samples[243], samples[253], samples[255]
        );
    }
}
