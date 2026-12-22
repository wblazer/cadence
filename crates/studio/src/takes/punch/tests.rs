use super::*;

fn sheet() -> Editor {
    let mut p = Project::blank("Cedar");
    p.bpm = 105.;
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 6.,
                bpm: 153.,
                ramp: true,
            },
            TempoPoint {
                beat: 9.,
                bpm: 93.,
                ramp: false,
            },
        ],
        vec![],
    )
    .unwrap();
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            sample_rate: 8000,
            disk: None,
            name: "Lead".into(),
            frames: vec![[0.; 2]; 120000],
        }),
    });
    let c = p.clip_mut(2).unwrap();
    c.audio = Some(AudioRegion {
        source: 3,
        speed: 1.2,
        reverse: true,
        fade_in: 0.04,
        fade_out: 0.07,
        ..Default::default()
    });
    p.validate().unwrap();
    let mut e = Editor::new(Arc::new(p), 2, 12.).unwrap();
    e.range = [4., 10.];
    e.roll = Roll::Backing;
    e
}

#[test]
fn measured_launch_minus_input_stamp_slices_mapped_loop_and_preserves_unfinished_pass() {
    let mut e = sheet();
    let (mut r, backing) = Run::plan(&e).unwrap();
    assert!(!r.count);
    assert!(backing.looping && backing.metronome);
    assert_eq!(backing.clip(2).unwrap().1.length, 4.);
    let input = Instant::now();
    let delay = std::time::Duration::from_millis(73);
    r.align(Some(input), Some(input + delay));
    let at = 0.073 + e.doc.seconds_at(4.);
    assert!((at - r.offset.unwrap()).abs() < 1e-8);
    let seconds = e.doc.seconds_between(4., 10.);
    let sr = 44100.;
    let mut frames = vec![[0.; 2]; ((at + seconds * 3.45) * sr) as usize];
    for pass in 0..4 {
        frames[((at + seconds * pass as f64) * sr).round() as usize] = [0.1 * (pass + 1) as f32; 2];
    }
    let sample = Arc::new(Sample {
        name: "Passes".into(),
        sample_rate: sr as u32,
        disk: None,
        frames,
    });
    assert_eq!(e.collect(&r, sample.clone(), 7).unwrap(), 4);
    assert_eq!(e.doc.media.len(), 2);
    assert!(Arc::ptr_eq(e.doc.sample(7).unwrap(), &sample));
    assert_eq!(e.selected, 3);
    for i in 1..=4 {
        let lane = e.stack().unwrap().lane(i).unwrap();
        let x = (lane.audio.offset * sr).round() as usize;
        assert_eq!(sample.frames[x][0], i as f32 * 0.1);
        let span = e.visible(i).unwrap();
        assert!((span[0] - 4.).abs() < 1e-8);
        if i == 4 {
            assert!(span[1] < 8. && lane.name.contains("partial"));
        } else {
            assert!((span[1] - 10.).abs() < 1e-8);
        }
        e.preview(Listen::Lane(i)).unwrap();
    }
    let a = e.preview(Listen::Lane(0)).unwrap();
    assert_eq!(a.media.len(), 1);
    assert!(e.original.clip(2).unwrap().1.takes.is_none());
}

#[test]
fn punch_once_stops_at_out_and_no_lead_in_does_not_discard_a_prefix() {
    let mut e = sheet();
    e.roll = Roll::Off;
    e.cycle = false;
    let (mut r, p) = Run::plan(&e).unwrap();
    assert!(!p.looping);
    assert_eq!(r.cue, e.range[0]);
    assert!(p.clip(2).unwrap().1.muted);
    let t = Instant::now();
    r.align(Some(t), Some(t));
    let sample = Arc::new(Sample {
        name: "One".into(),
        sample_rate: 8000,
        disk: None,
        frames: vec![[0.2; 2]; 96000],
    });
    assert_eq!(e.collect(&r, sample, 4).unwrap(), 1);
    let lane = e.stack().unwrap().lane(1).unwrap();
    assert_eq!(lane.audio.offset, 0.);
    assert!((lane.seconds - r.seconds).abs() < 1e-10);
    e.roll = Roll::Backing;
    e.range = [0., 2.];
    assert!(Run::plan(&e).unwrap().0.count);
}
