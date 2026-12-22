use super::*;
use std::io::{Seek, SeekFrom};

fn wave(root: &Path, seconds: usize, amp: i16) -> PathBuf {
    let path = root.join("Ferry.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..seconds * 8000 {
        writer
            .write_sample(if i % 32 < 16 { amp } else { -amp })
            .unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn dropped(root: &Path, path: &Path, p: &Project) -> Result<Done> {
    let job = Job::Drop {
        path: path.into(),
        beat: 0.,
        next_id: p.next_id(),
    };
    run(root, &mut Recovery::default(), job, &Arc::new(p.clone()))
}

fn song(root: &Path) -> Project {
    let path = wave(root, 33, 7000);
    let Done::Imported(p, ..) = dropped(root, &path, &Project::default()).unwrap() else {
        panic!()
    };
    p
}

#[test]
fn portable_songs_preserve_trim_edits_and_recovery_when_originals_move() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = song(root);
    let old = root.join("Ferry.wav");
    let moved = root.join("Renamed input.wav");
    fs::rename(old, &moved).unwrap();
    assert_eq!(p.sample_frames(), 0);
    let mut session = Session::new(p.clone()).unwrap();
    let id = p.tracks[0].clips[0].id;
    let split = session
        .stage(
            &[Edit::Split {
                clip: id,
                beat: 7.,
                id: None,
            }],
            &[],
        )
        .unwrap();
    session.commit("Split", Author::You, split.project).unwrap();
    assert_eq!(session.project().media.len(), 1);
    session.undo().unwrap();
    assert_eq!(**session.project(), p);
    session.redo().unwrap();
    let p = session.project();
    let path = root.join("Journey.cadence");
    save(p, &path, false).unwrap();
    let json = fs::read(&path).unwrap();
    assert!(json.len() < 5000);
    assert!(!String::from_utf8_lossy(&json).contains("pcm_f32le"));
    save(p, &path, true).unwrap();
    assert_eq!(fs::read(&path).unwrap(), json);
    let dir2 = tempfile::tempdir().unwrap();
    let renamed = dir2.path().join("Relocated.cadence");
    fs::rename(&path, &renamed).unwrap();
    fs::rename(media::folder(&path), media::folder(&renamed)).unwrap();
    let loaded = Arc::new(load(&renamed).unwrap());
    assert_eq!(p, &loaded);
    assert!(loaded.require_audio().is_ok());
    let backup = run(root, &mut Recovery::default(), Job::Backup, &loaded).unwrap();
    assert!(matches!(backup, Done::BackedUp(_)));
    fs::rename(media::folder(&renamed), dir2.path().join("Moved again")).unwrap();
    let copy = root.join("Pinned.cadence");
    save(&loaded, &copy, false).unwrap();
    assert_eq!(load(&copy).unwrap(), **p);
    let recovered = recovery::load_slot(root, 1).unwrap();
    assert_eq!(recovered, **p);
    let heard = cadence_audio::listen(&recovered, 39., 2., true).unwrap();
    assert_eq!(heard.analysis["silent"], false);
    assert!(heard.wav.unwrap().len() > 44);
    let dest = root.join("Mix.wav");
    cadence_audio::export_wav(&recovered, &dest, 8000).unwrap();
    assert!(dest.metadata().unwrap().len() > 33 * 8000 * 6);
    let mut stems = tempfile::tempfile().unwrap();
    let manifest = cadence_audio::export_stems(&recovered, &mut stems, 8000).unwrap();
    assert_eq!(manifest["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(hound::WavReader::open(moved).unwrap().duration(), 33 * 8000);
}

#[test]
fn missing_or_corrupt_audio_never_saves_over_good_work_and_relinks_by_pcm() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = song(root);
    let path = root.join("Unbroken.cadence");
    save(&p, &path, false).unwrap();
    let doc = fs::read(&path).unwrap();
    let sidecar = media::folder(&path).join(p.media[0].sample.disk.as_ref().unwrap().filename());
    let mut file = File::options().write(true).open(&sidecar).unwrap();
    file.seek(SeekFrom::Start(200)).unwrap();
    file.write_all(&[0x80, 0x7f, 0x12, 0x40]).unwrap();
    file.sync_all().unwrap();
    drop(file);
    let offline = load(&path).unwrap();
    assert!(offline.media[0].sample.missing());
    assert!(cadence_audio::listen(&offline, 0., 1., true).is_err());
    let old = root.join("Prior.wav");
    fs::write(&old, b"keep earlier mix").unwrap();
    assert!(cadence_audio::export_wav(&offline, &old, 8000).is_err());
    assert_eq!(fs::read(old).unwrap(), b"keep earlier mix");
    assert!(save(&offline, &path, true).is_err());
    assert!(save(&p, &path, true).is_err());
    assert_eq!(fs::read(&path).unwrap(), doc);
    let wrong = wave(root, 33, 6000);
    assert!(dropped(root, &wrong, &offline).is_err());
    let good = wave(root, 33, 7000);
    let Done::Relinked(restored, 1) = dropped(root, &good, &offline).unwrap() else {
        panic!()
    };
    let mut session = Session::new(offline.clone()).unwrap();
    assert!(
        session
            .commit("Relink", Author::You, Arc::new(restored))
            .unwrap()
    );
    assert_eq!(**session.project(), p);
    session.undo().unwrap();
    assert!(session.project().require_audio().is_err());
    session.redo().unwrap();
    assert!(session.project().require_audio().is_ok());
    let fresh = root.join("Repaired.cadence");
    save(session.project(), &fresh, false).unwrap();
    assert_eq!(load(&fresh).unwrap(), p);
}

#[test]
fn invalid_ids_and_hybrid_pcm_rejected_before_any_media_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = song(root);
    let mut value = serde_json::to_value(&p).unwrap();
    let path = root.join("Unsafe.cadence");
    for bad in [
        "../../outside",
        "0000000000000000000000000000000G",
        "/tmp/file",
        "file://bad",
        "",
    ] {
        value["media"][0]["sample"]["disk"]["id"] = bad.into();
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(load(&path).is_err());
    }
    let mut hybrid = p.clone();
    Arc::make_mut(&mut hybrid.media[0].sample).frames = vec![[0.; 2]; 4];
    assert!(hybrid.validate().is_err());
}

#[cfg(unix)]
#[test]
fn media_never_follows_links_or_clobbers_an_unrelated_asset() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = song(root);
    let path = root.join("Before.cadence");
    save(&p, &path, false).unwrap();
    let media = media::folder(&path);
    let name = p.media[0].sample.disk.as_ref().unwrap().filename();
    let elsewhere = root.join("Not media");
    fs::rename(&media, &elsewhere).unwrap();
    symlink(&elsewhere, &media).unwrap();
    assert!(load(&path).unwrap().require_audio().is_err());
    assert!(save(&p, &path, true).is_err());
    fs::remove_file(&media).unwrap();
    directory(&media).unwrap();
    let original = elsewhere.join(&name);
    symlink(&original, media.join(&name)).unwrap();
    assert!(load(&path).unwrap().require_audio().is_err());
    assert!(save(&p, &path, true).is_err());
    fs::remove_file(media.join(&name)).unwrap();
    fs::hard_link(&original, media.join(&name)).unwrap();
    assert!(load(&path).unwrap().require_audio().is_err());
    assert!(save(&p, &path, true).is_err());
    assert_eq!(
        hound::WavReader::open(original).unwrap().duration(),
        33 * 8000
    );
}

#[test]
fn small_songs_still_travel_as_one_file_and_nonfinite_wav_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let input = wave(root, 2, 7000);
    let Done::Imported(p, ..) = dropped(root, &input, &Project::default()).unwrap() else {
        panic!()
    };
    let path = root.join("Sampler.cadence");
    save(&p, &path, false).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("pcm_f32le"));
    assert!(!media::folder(&path).exists());
    assert_eq!(p, load(&path).unwrap());
    let bad = root.join("NaN.wav");
    let mut writer = hound::WavWriter::create(
        &bad,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    writer.write_sample(f32::NAN).unwrap();
    writer.write_sample(0.1f32).unwrap();
    writer.finalize().unwrap();
    assert!(dropped(root, &bad, &p).is_err());
}

#[test]
fn sampler_patch_save_and_recall_collect_the_streamed_audio() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Arc::new(song(root));
    let track = p.tracks[0].id;
    let mut recovery = Recovery::default();
    let name = "Tape".to_string();
    let Done::PatchSaved(_, Some(folder)) = run(
        root,
        &mut recovery,
        Job::SavePatch {
            name: name.clone(),
            track,
            overwrite: false,
        },
        &p,
    )
    .unwrap() else {
        panic!()
    };
    assert!(folder.exists());
    let Done::PatchLoaded(sound, ..) = run(
        root,
        &mut recovery,
        Job::RecallPatch {
            name,
            track,
            propose: false,
        },
        &p,
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(sound.patch.sample.as_ref(), p.sampler(&p.tracks[0]));
}

#[test]
#[ignore = "large synthetic import: ~330 MiB temporary files"]
fn wav_over_160_mib_imports_without_embedding_pcm() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let path = root.join("Extended.wav");
    let n = 22_000_000;
    let mut file = File::create(&path).unwrap();
    file.write_all(&media_header(48000, n)).unwrap();
    file.set_len(44 + n as u64 * 8).unwrap();
    file.seek(SeekFrom::End(-8)).unwrap();
    file.write_all(&0.12f32.to_le_bytes()).unwrap();
    file.write_all(&(-0.18f32).to_le_bytes()).unwrap();
    drop(file);
    let start = std::time::Instant::now();
    let Done::Imported(p, ..) = dropped(root, &path, &Project::default()).unwrap() else {
        panic!()
    };
    let sample = &p.media[0].sample;
    assert_eq!(sample.frame_count(), n);
    assert!(sample.frames.is_empty());
    let mut tail = [[0.; 2]; 1];
    sample.read_frames(n - 1, &mut tail).unwrap();
    assert_eq!(tail, [[0.12, -0.18]]);
    println!(
        "Imported {} bytes in {:.2}s, {} JSON bytes; last frame {:?}",
        path.metadata().unwrap().len(),
        start.elapsed().as_secs_f64(),
        serde_json::to_vec(&p).unwrap().len(),
        tail
    );
}
