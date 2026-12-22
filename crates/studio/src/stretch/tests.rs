use super::*;

fn waiting(author: Author) -> Studio {
    let mut s = Studio::startup(true);
    let sample = Arc::new(Sample {
        name: "Copper".into(),
        sample_rate: 8000,
        disk: None,
        frames: vec![[0.2, 0.]; 8000],
    });
    let (p, track) =
        storage::add_sample(s.project(), sample.clone(), None, 0., s.session.next_id()).unwrap();
    s.session = Session::new(p).unwrap();
    s.select(Some(track), None, None, None).unwrap();
    let snapshot = s.session.project().clone();
    let plan = StretchRequest {
        semitones: 2.,
        ..Default::default()
    }
    .plan(&snapshot, s.selection.clip)
    .unwrap();
    let revision = s.session.revision();
    let (tx, result) = mpsc::sync_channel(1);
    tx.send(Ok((sample, 0))).unwrap();
    s.stretch.active = Some(Active {
        revision,
        snapshot,
        author,
        selected: (s.selection.track, s.selection.clip),
        plan: Arc::new(plan),
        progress: Arc::default(),
        result,
    });
    s.stretch.job = 7;
    s.stretch.status = json!({"revision":revision,"job":7,"semitones":2});
    s.busy = 1;
    s
}

#[test]
fn completion_after_a_selection_round_trip_or_revision_change_never_stages() {
    let mut s = waiting(Author::Agent);
    let target = s.selection.clip;
    s.select(None, Some(2), None, None).unwrap();
    s.select(None, target, None, None).unwrap();
    assert!(s.pump_stretch());
    assert!(s.session.variation().is_none() && s.busy == 0);
    let mut s = waiting(Author::Agent);
    s.edit(
        "Change the song",
        vec![Edit::Rename {
            name: "Brass".into(),
        }],
    );
    assert!(s.pump_stretch());
    assert_eq!(s.stretch.status(s.session.revision())["state"], "cancelled");
    assert_eq!(s.project().name, "Brass");
    assert!(s.session.variation().is_none());
}

#[test]
fn modal_and_job_guards_protect_both_owners_even_if_audio_is_already_done() {
    let mut s = waiting(Author::Agent);
    s.ui.modal = Some(Modal::Clip);
    s.pump_stretch();
    assert!(s.session.variation().is_none());
    let mut s = waiting(Author::You);
    s.ui.modal = Some(Modal::Stretch);
    assert!(s.cancel_stretch(7, Author::Agent).is_err());
    assert!(s.cancel_stretch(6, Author::You).is_err());
    s.dismiss();
    s.pump_stretch();
    assert!(s.session.variation().is_none());
    let mut s = waiting(Author::Agent);
    s.cancel_stretch(7, Author::Agent).unwrap();
    s.pump_stretch();
    assert_eq!(s.stretch.status["state"], "cancelled");
    assert!(s.session.variation().is_none());
}

#[test]
fn agent_stage_is_silent_and_preserves_the_view() {
    let mut s = waiting(Author::Agent);
    let selection = s.selection.clip;
    s.pump_stretch();
    assert_eq!(s.stretch.status["state"], "ready");
    assert_eq!(s.session.variation().unwrap().side, Side::B);
    assert_eq!(s.selection.clip, selection);
    assert!(!s.status.playing);
    assert!(!s.cue.as_ref().unwrap().active());
}

#[test]
fn disk_to_disk_reverse_window_keeps_the_source_and_cleans_up_on_cancel() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut writer = MediaWriter::new(root.path(), 8000)?;
    let second = (0..8000)
        .map(|i| {
            let x = (std::f32::consts::TAU * 220. * i as f32 / 8000.).sin() * 0.3;
            [x, -x]
        })
        .collect::<Vec<_>>();
    writer.write(&vec![[0.; 2]; 8000])?;
    for _ in 0..32 {
        writer.write(&second)?;
    }
    let source = writer.finish("Arc".into(), 0)?;
    assert!(source.disk.is_some());
    let (mut p, track) = storage::add_sample(&Project::blank("Wind"), source.clone(), None, 0., 3)?;
    let old = p.track(track).unwrap().clips[0].id;
    let length = p.beat_span(0., 32.);
    let c = p.clip_mut(old)?;
    c.length = length;
    let a = c.audio.as_mut().unwrap();
    a.reverse = true;
    a.offset = 1.;
    p.validate()?;
    let plan = StretchRequest {
        seconds: Some(36.),
        semitones: 3.,
        ..Default::default()
    }
    .plan(&p, Some(old))?;
    let progress = Progress::default();
    progress.stopped.store(true, Ordering::Relaxed);
    assert!(render(&p, &plan, &progress, root.path()).is_err());
    progress.stopped.store(false, Ordering::Relaxed);
    let (sample, _) = render(&p, &plan, &progress, root.path())?;
    assert!(sample.disk.is_some() && sample.frames.is_empty());
    assert_eq!(sample.frame_count(), 288000);
    for start in [1600, 140000, 285000] {
        let mut block = [[0.; 2]; 512];
        sample.read_frames(start, &mut block)?;
        assert!(block.iter().any(|f| f[0] > 0.13));
        assert!(block.iter().all(|f| f[0] == -f[1]));
    }
    let mut session = Session::new(p)?;
    plan.stage(&mut session, Author::You, Some(sample), "Stretch disk")?;
    session.keep()?;
    session.undo()?;
    assert!(Arc::ptr_eq(&source, &session.project().media[0].sample));
    assert!(root.path().read_dir()?.next().is_none());
    Ok(())
}
