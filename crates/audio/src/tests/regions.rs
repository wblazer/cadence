use super::*;

fn channel(r: &mut Renderer, n: usize) -> Vec<Frame> {
    (0..n)
        .map(|_| {
            r.frame();
            r.track_frames().next().unwrap()
        })
        .collect()
}

fn tape(reverse: bool) -> Project {
    let mut p = project();
    p.swing = 1.;
    p.tracks[0].patch.instrument = Instrument::Kit;
    p.tracks[0].patch.attack = 1.;
    p.tracks[0].clips[0] = Clip {
        id: 2,
        name: "Tape".into(),
        start: 0.25,
        length: 2.,
        audio: Some(AudioRegion {
            source: 3,
            reverse,
            ..Default::default()
        }),
        ..Default::default()
    };
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            name: "Lake".into(),
            sample_rate: SR as u32,
            frames: (0..48000)
                .map(|i| {
                    let t = i as f32 / SR;
                    [0.12 + 0.12 * t, -0.22 + 0.16 * t]
                })
                .collect(),
        }),
    });
    p.validate().unwrap();
    p
}

#[test]
fn raw_audio_on_a_kit_bypasses_swing_and_plays_the_trimmed_stereo_window() {
    let mut p = tape(false);
    let c = &mut p.tracks[0].clips[0];
    c.length = 0.5;
    c.audio.as_mut().unwrap().offset = 0.5;
    p.validate().unwrap();
    let mut r = renderer(p.clone(), true);
    let frames = channel(&mut r, 18200);
    assert_eq!(max(&frames[..6000]), 0.);
    assert!(frames[6000][0] > 0.03 && frames[6000][1] < -0.03);
    assert!(frames[6000][0] > -frames[6000][1]);
    assert!(frames[17500][0] > frames[6500][0]);
    assert_eq!(max(&frames[18000..]), 0.);
    p.tracks[0].clips[0].audio.as_mut().unwrap().reverse = true;
    let rev = channel(&mut renderer(p, true), 18000);
    assert!((rev[6000][0] - frames[17999][0]).abs() < 1e-5);
    assert!((rev[17999][1] - frames[6000][1]).abs() < 1e-5);
}

#[test]
fn forward_and_backward_splits_match_unbroken_playback_even_after_seek() {
    for reverse in [false, true] {
        let p = tape(reverse);
        let b = p
            .apply(
                &[Edit::Split {
                    clip: 2,
                    beat: 1.,
                    id: None,
                }],
                4,
                &[],
            )
            .unwrap()
            .project;
        let expected = signal(&mut renderer(p.clone(), true), 55000);
        let mut r = renderer((*b).clone(), true);
        let got = signal(&mut r, 55000);
        for (x, y) in expected.iter().flatten().zip(got.iter().flatten()) {
            assert!((x - y).abs() < 1e-6);
        }
        r.seek(1.75);
        let expected = channel(&mut renderer(p, true), 47000);
        let got = channel(&mut r, 5000);
        for (x, y) in expected[42200..47000]
            .iter()
            .flatten()
            .zip(got[200..].iter().flatten())
        {
            assert!((x - y).abs() < 1e-6);
        }
    }
}

#[test]
fn on_the_fly_edits_chase_current_position_and_respect_gain_speed_fades_and_mute() {
    let mut p = tape(false);
    let mut r = renderer(p.clone(), false);
    let reference = channel(&mut r, 12000);
    let c = &mut p.tracks[0].clips[0];
    c.length = 1.;
    let a = c.audio.as_mut().unwrap();
    a.speed = 2.;
    a.gain = 0.5;
    a.fade_in = 0.25;
    a.fade_out = 0.10;
    p.validate().unwrap();
    r.replace(&mut Plan::new(Arc::new(p.clone()), SR));
    let edited = channel(&mut r, 18000);
    assert!(edited[200][0] < reference[11999][0] * 0.4);
    assert!(edited[6010][0] > edited[200][0] * 2.);
    assert!(edited[17999][0] < 0.0001);
    r.seek(0.75);
    let replay = channel(&mut r, 2400);
    assert!(replay[2000][0] > 0.02);
    p.tracks[0].clips[0].muted = true;
    r.replace(&mut Plan::new(Arc::new(p), SR));
    assert_eq!(max(&channel(&mut r, 1200)), 0.);
}

#[test]
fn looping_and_live_sample_keys_share_audio_without_stale_region_indices() {
    let mut p = tape(false);
    p.tracks[0].patch.instrument = Instrument::Sampler;
    p.tracks[0].patch.attack = 0.;
    p.tracks[0].clips[0].muted = true;
    let mut r = renderer(p.clone(), false);
    r.note_on(1, 60, 1.);
    assert!(max(&signal(&mut r, 3200)) > 0.01);
    assert!(p.tracks[0].patch.sample.is_none());
    p.tracks[0].clips[0].muted = false;
    p.looping = true;
    p.loop_start = 1.;
    p.loop_end = 1.5;
    let mut r = renderer(p, false);
    r.seek(1.);
    let twice = channel(&mut r, 24000);
    assert!(twice[12000][0] > 0.05);
    for (x, y) in twice[200..12000]
        .iter()
        .flatten()
        .zip(twice[12200..].iter().flatten())
    {
        assert!((x - y).abs() < 1e-5);
    }
}
