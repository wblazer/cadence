use super::*;
use crate::{
    export_wav,
    render::{Plan, Renderer},
    wav,
};
use cadence_core::*;

fn fixture() -> Project {
    let mut p = Project::blank("Cutline");
    p.length = 5.;
    p.looping = false;
    p.loop_end = 5.;
    p.bpm = 120.;
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 2.,
                bpm: 168.,
                ramp: true,
            },
            TempoPoint {
                beat: 3.,
                bpm: 112.,
                ramp: false,
            },
        ],
        vec![],
    )
    .unwrap();
    let c = &mut p.tracks[0].clips[0];
    c.length = 5.;
    c.audio = Some(AudioRegion {
        source: 3,
        fade_in: 0.4,
        fade_out: 0.5,
        ..Default::default()
    });
    p.tracks[0].reverb = 0.;
    p.tracks[0].gain = 0.65;
    p.tracks[0].automation.push(Automation {
        param: Param::Pan,
        points: vec![
            Point {
                beat: 0.,
                value: -0.3,
            },
            Point {
                beat: 4.,
                value: 0.3,
            },
        ],
    });
    for (i, x) in [0.3, -0.42, 0.1].into_iter().enumerate() {
        let name = format!("Take {i}");
        let sr = if i == 1 { 44100 } else { 48000 };
        let source = 3 + i as u64;
        p.media.push(Media {
            id: source,
            sample: Arc::new(Sample {
                name: name.clone(),
                disk: None,
                sample_rate: sr,
                frames: vec![[x, x * 0.6]; sr as usize * 3],
            }),
        });
        if i > 0 {
            let axis = TakeAxis::new(&p, p.clip(2).unwrap().1).unwrap();
            p.push_take(
                2,
                axis.lane(
                    &p,
                    0.,
                    3.,
                    name,
                    AudioRegion {
                        source,
                        reverse: i == 1,
                        ..Default::default()
                    },
                ),
            )
            .unwrap();
        }
    }
    for (lane, start, end) in [(1, 1., 2.5), (2, 2.5, 4.)] {
        p.comp(2, CompAction::Pick { lane, start, end }).unwrap();
    }
    p.validate().unwrap();
    p
}

fn render(p: &Project, live: bool, rate: u32) -> Vec<Frame> {
    let mut r = Renderer::new(
        Plan::new(Arc::new(p.clone()), rate as f32),
        rate as f32,
        !live,
    );
    r.play();
    let frames = (0..p.sample_at(p.length, rate))
        .map(|_| r.frame())
        .collect();
    r.check_media().unwrap();
    frames
}

#[test]
fn ramps_click_free_seams_live_print_master_and_split_agree() {
    let p = fixture();
    let mut plain = p.clone();
    plain.clip_mut(2).unwrap().takes = None;
    plain.reconcile_sources(&p);
    let temp = tempfile::tempdir().unwrap();
    let print = print_comp(temp.path(), &p, 2, "Print".into()).unwrap();
    for (beat, expected) in [
        (0.95, 0.3),
        (1.2, -0.42),
        (2.2, -0.42),
        (3.8, 0.1),
        (4.03, 0.3),
    ] {
        let frame = print.frames[p.sample_at(beat, 48000) as usize];
        assert!((frame[0] - expected).abs() < 0.001, "{beat} {frame:?}");
    }
    for at in [1., 2.5, 4.] {
        let i = p.sample_at(at, 48000) as usize;
        let jump = print.frames[i - 720..i + 720]
            .windows(2)
            .map(|x| (x[1][0] - x[0][0]).abs())
            .fold(0_f32, f32::max);
        assert!(jump < 0.003, "jump {jump}");
    }
    let split = p
        .apply(
            &[Edit::Split {
                clip: 2,
                beat: 2.5,
                id: None,
            }],
            10,
            &[],
        )
        .unwrap()
        .project;
    for sr in [44100, 48000, 96000] {
        let live = render(&p, true, sr);
        let offline = render(&p, false, sr);
        assert_eq!(live, offline);
        let separate = render(&split, false, sr);
        let error = offline
            .iter()
            .zip(separate)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0_f32, f32::max);
        assert!(error < 2e-6, "split error {error}");
        let original = render(&plain, false, sr);
        let in_frame = p.sample_at(1., sr) as usize;
        assert_eq!(live[..in_frame], original[..in_frame]);
        let path = temp.path().join(format!("Comp-{sr}.wav"));
        export_wav(&p, &path, sr).unwrap();
        let mut reader = hound::WavReader::open(path).unwrap();
        let mut pcm = reader.samples::<i32>();
        for x in live.iter().flatten() {
            assert_eq!(pcm.next().unwrap().unwrap(), wav::pcm24(*x));
        }
    }
    let mut bounced = plain;
    bounced.media[0].sample = print;
    bounced.clip_mut(2).unwrap().audio = Some(AudioRegion {
        source: 3,
        ..Default::default()
    });
    let dry = render(&p, true, 48000);
    let wet = render(&bounced, true, 48000);
    let delta = dry
        .iter()
        .flatten()
        .zip(wet.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0_f32, f32::max);
    assert!(delta < 1e-5, "dry print vs live {delta}");
}

#[test]
fn a_disk_take_on_a_resident_lead_is_buffered_and_not_a_launchable_pad() {
    let mut p = fixture();
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(p.stream_demand().pages, 0);
    let expected = render(&p, false, 48000);
    let take = &mut p.media[1];
    let mut out = MediaWriter::new(temp.path(), take.sample.sample_rate).unwrap();
    out.write(&take.sample.frames).unwrap();
    take.sample = out.finish("Disk pass".into(), 0).unwrap();
    p.validate().unwrap();
    assert_eq!(p.stream_demand().pages, STREAM_ROLLING);
    assert_eq!(render(&p, false, 48000), expected);
    let mut plan = Plan::new(Plan::launcher_backing(&p), 48000.);
    let mut ctl = plan.enable_launcher(&p, 48000.);
    assert!(
        ctl.queue(
            &[crate::LaunchMove::Fire {
                clip: 2,
                once: false
            }],
            LaunchGrid::Now
        )
        .is_err()
    );
}

#[test]
fn disk_pass_matches_inline_and_live_seek_wrap_and_replace_do_not_allocate() {
    let mut p = fixture();
    let sr = 48000;
    let original = render(&p, false, sr);
    let temp = tempfile::tempdir().unwrap();
    for m in &mut p.media {
        let mut out = MediaWriter::new(temp.path(), m.sample.sample_rate).unwrap();
        out.write(&m.sample.frames).unwrap();
        m.sample = out.finish(m.sample.name.clone(), 0).unwrap();
    }
    let streamed = render(&p, false, sr);
    assert_eq!(streamed, original);
    p.loop_start = 2.4;
    p.loop_end = 2.6;
    p.looping = true;
    let project = Arc::new(p);
    let mut live = Renderer::new(Plan::new(project.clone(), sr as f32), sr as f32, false);
    let mut next = Plan::new(project, sr as f32);
    let stats = allocation_counter::measure(|| {
        live.seek(2.49);
        live.play();
        for i in 0..23000 {
            if i == 9000 {
                live.replace(&mut next);
            }
            let _ = live.frame();
        }
    });
    assert_eq!(stats.count_total, 0);
    assert_eq!(stats.count_current, 0);
}
