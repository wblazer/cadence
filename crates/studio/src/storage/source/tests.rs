use super::*;

#[test]
fn lossless_flac_is_identical_to_the_24_bit_wav_down_to_a_one_frame_tail() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = root.join("input.flac");
    fs::write(&source, fixture("flac")).unwrap();
    let base = Project {
        bpm: 60.,
        ..Project::default()
    };
    let sample = Source::Chosen(source)
        .load(root, &base, &Progress::default())
        .unwrap()
        .sample;
    let (mut p, _) = add_sample(&base, sample, None, 0., 1).unwrap();
    p.length = 36865. / 8000. - 4.;
    p.loop_end = p.length;
    p.metronome = true;
    let p = Arc::new(p);
    let mut recovery = Recovery::default();
    for rate in [8000, 44100, 96000] {
        let mut export = |format| {
            let job = Job::Export {
                name: format!("render-{rate}"),
                plan: crate::storage::export::Export {
                    format,
                    max_zip_bytes: None,
                    rate,
                    range: ExportRange::Song,
                    span: ExportSpan::song(&p),
                    tail: ExportTail::Release,
                    clips: 0,
                    variation: None,
                },
                overwrite: false,
            };
            let Done::Exported(path, _) = run(root, &mut recovery, job, &p).unwrap() else {
                panic!()
            };
            Source::Chosen(path)
                .load(root, &p, &Progress::default())
                .unwrap()
                .sample
        };
        let wav = export(Format::Wav);
        let flac = export(Format::Flac);
        assert_eq!(
            flac.frame_count() as u64,
            cadence_audio::export_frames(&p, rate)
        );
        assert!(flac.frames.iter().any(|f| f[0].abs() > 0.1));
        assert_eq!(flac.frames.len(), wav.frames.len());
        assert!(flac.frames == wav.frames);
    }
    assert!(cadence_audio::export_flac(&p, &mut tempfile::tempfile().unwrap(), 192000).is_err());
}

#[test]
fn stack_rejects_excessive_overlap_before_decoding_any_sources() {
    let dir = tempfile::tempdir().unwrap();
    let empty = Project::default();
    let sources = (0..=MAX_CLIPS)
        .map(|_| Source::Managed("missing.flac".into()))
        .collect();
    let err = stack(dir.path(), &empty, sources, 0., 1).err().unwrap();
    assert!(err.to_string().contains("clip limit"));
}

#[test]
fn a_wide_managed_stack_stays_aligned_and_undoable_across_save_and_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("imports")).unwrap();
    fs::write(root.join("imports/Reed.flac"), fixture("flac")).unwrap();
    let mut session = Session::new(Project::default()).unwrap();
    let sources = (0..128)
        .map(|_| Source::Managed("Reed.flac".into()))
        .collect();
    let Done::Imported(song, label, _) = stack(root, session.project(), sources, 2., 1).unwrap()
    else {
        panic!()
    };
    session
        .commit(&label, Author::Agent, Arc::new(song))
        .unwrap();
    let path = root.join("Chorus.cadence");
    save(session.project(), &path, false).unwrap();
    let opened = load(&path).unwrap();
    assert_eq!(opened.tracks.len(), 128);
    assert!(opened.tracks.iter().all(|t| t.clips[0].start == 2.));
    assert_eq!(&opened, session.project().as_ref());
    session.undo().unwrap();
    assert!(session.project().tracks.is_empty());
}

#[test]
fn stack_aligned_stems_or_leave_the_project_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let imports = root.join("imports");
    fs::create_dir(&imports).unwrap();
    let mut recovery = Recovery::default();
    let mut session = Session::new(Project::default()).unwrap();
    let job = || Job::StackSources {
        sources: ["Room.mp3", "Close.aiff", "Bass.flac"]
            .into_iter()
            .map(|s| Source::Managed(s.into()))
            .collect(),
        next_id: 200,
        beat: 3.25,
    };
    fs::write(imports.join("Room.mp3"), fixture("mp3")).unwrap();
    fs::write(imports.join("Close.aiff"), fixture("aiff")).unwrap();
    assert!(run(root, &mut recovery, job(), session.project()).is_err());
    assert!(session.project().tracks.is_empty());
    fs::write(imports.join("Bass.flac"), fixture("flac")).unwrap();
    let Done::Imported(p, label, id) = run(root, &mut recovery, job(), session.project()).unwrap()
    else {
        panic!()
    };
    assert_eq!(id, 200);
    assert_eq!(p.media.len(), 3);
    assert_eq!(p.tracks.len(), 3);
    assert!(
        p.tracks
            .iter()
            .all(|t| t.clips.len() == 1 && t.clips[0].start == 3.25)
    );
    session.commit(&label, Author::Agent, Arc::new(p)).unwrap();
    session.undo().unwrap();
    assert!(session.project().tracks.is_empty());
}

fn fixture(ext: &str) -> Vec<u8> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("chime.{ext}"));
    fs::read(file).unwrap()
}

#[test]
fn all_formats_keep_gapless_bounds_channels_and_source_identity() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Project::default();
    for ext in ["mp3", "ogg", "aiff", "flac"] {
        let path = root.join(format!("Chime.{}", ext.to_uppercase()));
        fs::write(&path, fixture(ext)).unwrap();
        let audio = Source::Chosen(path)
            .load(root, &p, &Progress::default())
            .unwrap();
        assert_eq!(audio.channels, 2);
        let sample = audio.sample;
        assert_eq!(sample.sample_rate, 48000);
        assert_eq!(sample.frame_count(), 6007, "{ext}");
        let error = sample
            .frames
            .iter()
            .enumerate()
            .map(|(i, [left, right])| {
                let t = i as f32 * std::f32::consts::TAU / 48000.;
                (left - 0.3 * (440. * t).sin()).abs() + (right - 0.2 * (660. * t).cos()).abs()
            })
            .sum::<f32>()
            / 6007.;
        assert!(
            error
                < if matches!(ext, "aiff" | "flac") {
                    0.0001
                } else {
                    0.05
                },
            "{ext}: {error}"
        );
        let (p, id) = add_sample(&p, sample.clone(), None, 2., 1).unwrap();
        let (p, _) = add_sample(&p, sample, Some(id), 6., p.next_id()).unwrap();
        assert_eq!(p.media.len(), 1);
        let clips = &p.track(id).unwrap().clips;
        assert_eq!(clips.len(), 2);
        assert_eq!(
            clips[0].audio.unwrap().source,
            clips[1].audio.unwrap().source
        );
        assert_eq!(clips[1].start, 6.);
        assert!((clips[0].length * 60. / p.bpm - 6007. / 48000.).abs() < 1e-10);
    }
}

#[test]
fn rejects_truncated_bad_or_unsupported_sources_without_partial_import() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for ext in ["mp3", "ogg", "aiff", "flac"] {
        let path = root.join(format!("broken.{ext}"));
        let data = fixture(ext);
        for bytes in [
            &data[..data.len() - 150],
            &data[..data.len() / 2],
            b"not audio",
        ] {
            fs::write(&path, bytes).unwrap();
            let result =
                Source::Chosen(path.clone()).load(root, &Project::default(), &Progress::default());
            assert!(result.is_err(), "accepted {ext} with {} bytes", bytes.len());
        }
    }
    let result = Source::Chosen("not audio.wma".into()).load(
        root,
        &Project::default(),
        &Progress::default(),
    );
    assert!(result.err().unwrap().to_string().contains("WAV"));
    let path = root.join("surround.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 6,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..600i16 {
        wav.write_sample(i).unwrap();
    }
    wav.finalize().unwrap();
    let result = Source::Chosen(path).load(root, &Project::default(), &Progress::default());
    assert!(format!("{:#}", result.err().unwrap()).contains("6 channels"));
}

#[test]
fn managed_sampler_import_and_undo_never_reach_outside_imports() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut recovery = Recovery::default();
    let mut session = Session::new(Project::default()).unwrap();
    let imports = root.join("imports");
    fs::create_dir(&imports).unwrap();
    let name = "Pocket.FLAC";
    fs::write(imports.join(name), fixture("flac")).unwrap();
    fs::write(root.join(name), fixture("flac")).unwrap();
    let job = |name: &str| Job::Import {
        source: Source::Managed(name.into()),
        sampler: true,
        track: None,
        beat: 4.,
        next_id: 1,
    };
    let Done::Files(files) = run(root, &mut recovery, Job::Files, session.project()).unwrap()
    else {
        panic!()
    };
    assert_eq!(files.imports, [name]);
    assert!(
        run(
            root,
            &mut recovery,
            job("../Pocket.FLAC"),
            session.project()
        )
        .is_err()
    );
    assert!(
        run(
            root,
            &mut recovery,
            job(root.join(name).to_str().unwrap()),
            session.project()
        )
        .is_err()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join(name), imports.join("link.flac")).unwrap();
        fs::hard_link(root.join(name), imports.join("hard.flac")).unwrap();
        for file in ["link.flac", "hard.flac"] {
            assert!(run(root, &mut recovery, job(file), session.project()).is_err());
        }
    }
    let Done::Imported(song, label, id) =
        run(root, &mut recovery, job(name), session.project()).unwrap()
    else {
        panic!()
    };
    let t = song.track(id).unwrap();
    assert_eq!(song.sampler(t).unwrap().frame_count(), 6007);
    assert!(t.clips[0].audio.is_none() && t.clips[0].notes.is_empty());
    assert_eq!(t.clips[0].start, 4.);
    session
        .commit(&label, Author::Agent, Arc::new(song))
        .unwrap();
    session.undo().unwrap();
    assert!(session.project().tracks.is_empty());
    session.redo().unwrap();
    let target = root.join("sampler.cadence");
    save(session.project(), &target, false).unwrap();
    assert_eq!(load(&target).unwrap(), **session.project());
}
