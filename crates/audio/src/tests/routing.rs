use super::*;

fn track(id: u64) -> Track {
    Track {
        id,
        gain: 1.,
        reverb: 0.,
        ..Track::default()
    }
}

fn fixture() -> Project {
    let mut p = Project {
        bpm: 120.,
        length: 2.,
        loop_end: 2.,
        looping: false,
        tracks: (1..=5).map(track).collect(),
        ..Project::default()
    };
    for (i, frame) in [[0., 0.4], [0.2, -0.1]].into_iter().enumerate() {
        let source = i as u64 + 10;
        let mut frames = vec![frame; 48000];
        if i == 0 {
            frames[4800..].fill(SILENCE);
        }
        p.media.push(Media {
            id: source,
            sample: Arc::new(Sample {
                disk: None,
                name: format!("Test {i}"),
                sample_rate: 48000,
                frames,
            }),
        });
        p.tracks[i].clips.push(Clip {
            id: source + 10,
            name: format!("Reel {i}"),
            length: 2.,
            audio: Some(AudioRegion {
                source,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    p.validate().unwrap();
    p
}

fn bus(r: &mut Renderer) -> Frame {
    let mut frame = SILENCE;
    r.frame_with_mix(|_, main| frame = main);
    frame
}

fn close(a: Frame, b: Frame) {
    assert!(
        (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5,
        "{a:?} != {b:?}"
    );
}

#[test]
fn nested_buses_sum_once_and_solo_keeps_only_connected_inputs() {
    let mut p = fixture();
    p.tracks[0].routing.output = Some(3);
    p.tracks[1].routing.output = Some(3);
    p.tracks[2].gain = 0.5;
    p.tracks[2].routing.output = Some(4);
    p.tracks[3].gain = 0.5;
    p.tracks[0].routing.sends.push(MixSend {
        target: 5,
        db: 0.,
        pre: false,
    });
    let mut r = renderer(p.clone(), true);
    close(bus(&mut r), [0.05, 0.475]);
    r.meters();
    let peaks = r.peaks().read();
    close(peaks[2], [0.1, 0.15]);
    close(peaks[3], [0.05, 0.075]);
    p.tracks[2].solo = true;
    let mut r = renderer(p.clone(), true);
    close(bus(&mut r), [0.05, 0.075]);
    close(r.track_frame(4), SILENCE);
    p.tracks[2].solo = false;
    p.tracks[1].solo = true;
    close(bus(&mut renderer(p.clone(), true)), [0.05, -0.025]);
    p.tracks[2].muted = true;
    close(bus(&mut renderer(p.clone(), true)), SILENCE);
    p.tracks[1].solo = false;
    p.tracks[4].solo = true;
    p.tracks.reverse();
    close(bus(&mut renderer(p.clone(), true)), [0., 0.4]);
    p.track_mut(1).unwrap().muted = true;
    close(bus(&mut renderer(p, true)), SILENCE);
}

#[test]
fn pre_is_after_inserts_before_automated_volume_and_pan_and_post_follows_both() {
    let mut p = fixture();
    p.tracks[0].muted = true;
    let t = &mut p.tracks[1];
    t.pan = -1.;
    t.automation = vec![Automation {
        param: Param::Gain,
        points: vec![Point {
            beat: 0.,
            value: 0.25,
        }],
    }];
    t.routing.sends = vec![
        MixSend {
            target: 3,
            pre: true,
            db: -6.0206,
        },
        MixSend {
            target: 4,
            pre: false,
            db: -6.0206,
        },
    ];
    let mut r = renderer(p.clone(), true);
    let post = 0.2 * 0.25 * 2f32.sqrt();
    close(bus(&mut r), [post * 1.5 + 0.1, -0.05]);
    close(r.track_frame(2), [0.1, -0.05]);
    close(r.track_frame(3), [post * 0.5, 0.]);
    p.tracks[1].inserts.push(Effect::new(EffectKind::Drive));
    let mut fx = renderer(p.clone(), true);
    bus(&mut fx);
    assert_ne!(fx.track_frame(2), r.track_frame(2));
    close(
        fx.track_frame(3),
        [fx.track_frame(2)[0] * 0.25 * 2f32.sqrt(), 0.],
    );
    p.tracks[1].muted = true;
    close(bus(&mut renderer(p, true)), SILENCE);
}

fn keyed() -> Project {
    let mut p = fixture();
    p.tracks[1].routing.duck = Some(Ducker {
        source: 1,
        depth_db: 12.,
        attack_ms: 1.,
        release_ms: 100.,
        ..Default::default()
    });
    p.tracks[1].solo = true;
    p
}

#[test]
fn linked_peak_key_ducks_at_sample_zero_and_recovers_without_leaking_into_solo() {
    let mut p = keyed();
    let mut r = renderer(p.clone(), true);
    let first = bus(&mut r);
    assert!(first[0] < 0.2 && first[0] > 0.19);
    close(first, r.track_frame(1));
    close(r.track_frame(0), SILENCE);
    for _ in 1..4800 {
        r.frame();
    }
    let low = r.duck_gain(1);
    let floor = 10f32.powf(-12. / 20.);
    close(r.track_frame(1), [0.2 * floor, -0.1 * floor]);
    r.meters();
    assert_eq!(r.peaks().duck_gain(1), low);
    for _ in 0..4800 {
        r.frame();
    }
    let released = r.duck_gain(1);
    assert!((released - (1. - (1. - floor) / std::f32::consts::E)).abs() < 0.0001);
    println!("48 kHz: sample 0 {first:?}, 100 ms gain {low:.6}, recovery at +100 ms {released:.6}");
    let analysis = crate::listen(&p, 0., 1., true).unwrap().analysis;
    assert_eq!(analysis["tracks"][1]["max_reduction_db"], 12.);
    assert_eq!(analysis["tracks"][0]["peak_dbfs"], -120.);
    p.tracks[0].gain = 0.;
    let mut pre = renderer(p.clone(), true);
    assert!(bus(&mut pre)[0] < 0.2);
    p.tracks[1].routing.duck.as_mut().unwrap().pre = false;
    let mut post = renderer(p.clone(), true);
    for _ in 0..250 {
        close(bus(&mut post), [0.2, -0.1]);
    }
    p.tracks[1].routing.duck.as_mut().unwrap().pre = true;
    p.tracks[0].muted = true;
    let mut muted = renderer(p, true);
    for _ in 0..250 {
        close(bus(&mut muted), [0.2, -0.1]);
    }
}

#[test]
fn return_solo_does_not_bleed_dry_or_other_sends_and_nested_bus_preserves_local_solo() {
    let mut p = fixture();
    p.tracks[1].routing.sends.push(MixSend {
        target: 1,
        pre: true,
        db: 0.,
    });
    p.tracks[1].solo = true;
    close(bus(&mut renderer(p.clone(), true)), [0.4, -0.2]);
    p.tracks[1].solo = false;
    p.tracks[0].solo = true;
    close(bus(&mut renderer(p, true)), [0.2, 0.3]);
}

#[test]
fn retain_envelope_by_sender_and_listener_id_across_rewire_then_reset_on_panic() {
    let mut p = keyed();
    let mut a = renderer(p.clone(), false);
    let mut b = renderer(p.clone(), false);
    for _ in 0..5600 {
        assert_eq!(a.frame(), b.frame());
    }
    p.tracks.rotate_left(1);
    p.tracks[0].routing.output = Some(3);
    let mut next = Plan::new(Arc::new(p.clone()), SR);
    let stats = allocation_counter::measure(|| {
        b.replace(&mut next);
        for _ in 0..500 {
            a.frame();
            b.frame();
            assert_eq!(a.duck_gain(1), b.duck_gain(0));
            close(a.track_frame(1), b.track_frame(1));
        }
    });
    assert_eq!((stats.count_total, stats.count_current), (0, 0));
    assert!(b.duck_gain(0) < 0.5);
    b.panic();
    assert_eq!(b.duck_gain(0), 1.);
    p.tracks[0].routing.output = Some(99);
    let invalid = Plan::new(Arc::new(p.clone()), SR);
    assert!(invalid.check_bounce().is_err());
    close(bus(&mut renderer(p, false)), SILENCE);
}

#[test]
fn dry_path_and_unity_submix_match_sample_for_sample() {
    let flat = project();
    let mut routed = flat.clone();
    routed.tracks.push(track(4));
    routed.tracks[0].routing.output = Some(4);
    let mut a = renderer(flat.clone(), true);
    let mut b = renderer(routed.clone(), false);
    for _ in 0..48000 {
        assert_eq!(a.frame(), b.frame());
    }
    assert_eq!(
        crate::listen(&flat, 0., 2., true).unwrap().wav,
        crate::listen(&routed, 0., 2., true).unwrap().wav
    );
}
