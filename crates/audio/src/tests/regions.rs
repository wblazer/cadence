use super::*;
mod conductor;

fn channel(r: &mut Renderer, n: usize) -> Vec<Frame> {
    (0..n)
        .map(|_| {
            r.frame();
            r.track_frame(0)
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
            disk: None,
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
fn thousands_of_idle_strips_leave_tape_and_live_reorder_sample_aligned() {
    let mut p = tape(false);
    let mut original = renderer(p.clone(), true);
    let voice = p.tracks.pop().unwrap();
    p.tracks.resize(2048, Track::default());
    p.tracks.push(voice);
    p.number_objects();
    p.validate().unwrap();
    let mut sparse = renderer(p.clone(), false);
    for _ in 0..13000 {
        assert_eq!(sparse.frame(), original.frame());
    }
    p.tracks.rotate_left(200);
    sparse.replace(&mut Plan::new(Arc::new(p), SR));
    for _ in 0..256 {
        sparse.frame();
        original.frame();
    }
    for _ in 0..16000 {
        sparse.frame();
        original.frame();
        assert_eq!(sparse.track_frame(1848), original.track_frame(0));
        assert_eq!(sparse.track_frame(2048), SILENCE);
    }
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
fn repeated_splits_through_overlapping_fades_keep_the_original_envelope() {
    for reverse in [false, true] {
        let mut project = tape(reverse);
        let a = project.tracks[0].clips[0].audio.as_mut().unwrap();
        a.fade_in = 0.7;
        a.fade_out = 0.75;
        let split = [0.5, 1., 1.5, 2.]
            .into_iter()
            .enumerate()
            .map(|(i, beat)| Edit::Split {
                clip: if i == 0 { 2 } else { 3 + i as u64 },
                beat,
                id: Some(4 + i as u64),
            })
            .collect::<Vec<_>>();
        let cut = project.apply(&split, 4, &[]).unwrap().project;
        let before = channel(&mut renderer(project, true), 55000);
        let after = channel(&mut renderer((*cut).clone(), true), 55000);
        let max_error = before
            .iter()
            .flatten()
            .zip(after.iter().flatten())
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        assert!(
            max_error < 1e-6,
            "Maximum error {max_error}, reverse = {reverse}"
        );
    }
}

#[test]
fn fractional_splits_at_tape_speed_preserve_source_phase_and_interpolation() {
    for (speed, reverse) in [(1.741, false), (1.741, true), (0.637, false), (0.637, true)] {
        let mut project = tape(reverse);
        project.bpm = 119.31;
        let c = &mut project.tracks[0].clips[0];
        c.start = 0.25207;
        c.length = 0.9123;
        let a = c.audio.as_mut().unwrap();
        a.offset = 0.04155;
        a.speed = speed;
        a.fade_in = 0.31;
        a.fade_out = 0.33;
        let data = &mut Arc::make_mut(&mut project.media[0].sample).frames;
        for (i, f) in data.iter_mut().enumerate() {
            let time = i as f32 * 0.671;
            *f = [time.sin() * 0.7, time.cos() * 0.52];
        }
        let split = [0.35171, 0.45231, 0.80617, 1.11187]
            .into_iter()
            .enumerate()
            .map(|(i, beat)| Edit::Split {
                clip: if i == 0 { 2 } else { 3 + i as u64 },
                beat,
                id: Some(4 + i as u64),
            })
            .collect::<Vec<_>>();
        let cut = project.apply(&split, 4, &[]).unwrap().project;
        for seek in [0., 0.41031] {
            let mut original = renderer(project.clone(), true);
            let mut split = renderer((*cut).clone(), true);
            original.seek(seek);
            split.seek(seek);
            let expected = channel(&mut original, 29000);
            let got = channel(&mut split, 29000);
            let (index, error) = expected
                .iter()
                .zip(&got)
                .enumerate()
                .map(|(i, (x, y))| (i, (x[0] - y[0]).abs().max((x[1] - y[1]).abs())))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert!(
                error < 1e-6,
                "Error {error} at frame {index}. speed={speed}, reverse={reverse}, seek={seek}"
            );
        }
    }
}

#[test]
fn interpolation_never_reaches_across_a_muted_or_separately_trimmed_cut() {
    for reverse in [false, true] {
        let mut base = tape(reverse);
        let c = &mut base.tracks[0].clips[0];
        c.length = 0.94;
        let a = c.audio.as_mut().unwrap();
        a.speed = 2.;
        a.offset = 0.01;
        let split = base
            .apply(
                &[Edit::Split {
                    clip: 2,
                    beat: 0.73,
                    id: Some(4),
                }],
                4,
                &[],
            )
            .unwrap()
            .project;
        for muted in [true, false] {
            let mut p = (*split).clone();
            let clips = &mut p.tracks[0].clips;
            let left = clips[0].audio.unwrap();
            clips[1].muted = muted;
            if !muted {
                let right = clips[1].audio.as_mut().unwrap();
                right.offset += if reverse { -0.003 } else { 0.003 };
            }
            let lo = (left.offset * SR as f64).round() as usize;
            let hi = (left.end(clips[0].length, p.bpm) * SR as f64).round() as usize;
            let data = &mut Arc::make_mut(&mut p.media[0].sample).frames;
            data.fill([0.8; 2]);
            data[lo..hi].fill([0.; 2]);
            p.validate().unwrap();
            let n = if muted { 35000 } else { 17520 };
            let frames = channel(&mut renderer(p, true), n);
            assert_eq!(max(&frames), 0.);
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
