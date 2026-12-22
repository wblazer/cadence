use super::*;
use cadence_core::ExportTail;

#[test]
fn multitrack_print_is_limited_by_wave_disk_and_consent_not_combined_size() {
    let mut p = project();
    p.length = 600.;
    p.tracks.resize(64, p.tracks[0].clone());
    p.number_objects();
    let dir = tempfile::tempdir().unwrap();
    let song = Bounce::song(&p, 48000).unwrap();
    let mut plan = song.stem_plan(&dir.path().join("future/exports")).unwrap();
    assert_eq!(plan.upper_bytes, 7_792_390_144);
    assert_eq!(plan.outputs, 64);
    assert_eq!(plan.render_seconds, 304.);
    assert_eq!(plan.write_seconds(), 75);
    assert!(!plan.fits_zip32());
    assert!(plan.needs_budget());
    assert!(plan.fits_wav());
    assert!(!dir.path().join("future").exists());
    let cap = Some(plan.upper_bytes);
    plan.available_bytes = None;
    assert!(plan.check_budget(cap).is_err());
    plan.available_bytes = Some(plan.upper_bytes - 1);
    assert!(plan.check_budget(cap).is_err());
    plan.available_bytes = cap;
    plan.file_limit_bytes = Some(plan.upper_bytes - 1);
    assert!(plan.check_budget(cap).is_err());
    plan.file_limit_bytes = cap;
    assert!(plan.check_budget(None).is_err());
    assert!(plan.check_budget(Some(plan.upper_bytes - 1)).is_err());
    plan.check_budget(cap).unwrap();
    plan.wave_bytes = u32::MAX as u64;
    assert!(plan.check_budget(cap).is_err());
}

#[test]
fn per_wave_limit_stops_before_render_even_with_unlimited_budget() {
    let mut p = project();
    p.length = 16384.;
    let dir = tempfile::tempdir().unwrap();
    let bounce = Bounce::song(&p, 192000).unwrap();
    let plan = bounce.stem_plan(dir.path()).unwrap();
    assert!(!plan.fits_wav());
    let mut file = tempfile::tempfile_in(dir.path()).unwrap();
    let err = bounce
        .stems_with_budget(&mut file, Some(u64::MAX))
        .unwrap_err();
    assert!(err.to_string().contains("float WAV"));
    assert_eq!(file.metadata().unwrap().len(), 0);
}

fn tiny_print(p: &Project, file: &mut File, wide: bool) -> (Value, bool) {
    let span = ExportSpan {
        start: 0.75,
        end: 1.25,
    };
    let cut = Bounce::new(p, 16000, span, ExportTail::Exact).unwrap();
    let mut zip = Archive::new(file, cut.stem_bytes_upper_bound().unwrap()).unwrap();
    if wide {
        zip.offset_limit = 1;
    }
    render(cut, &p.mix_graph().unwrap(), zip).unwrap()
}

#[test]
fn forced_zip64_print_preserves_every_wave_and_manifest() {
    let p = session();
    let mut old = NamedTempFile::new().unwrap();
    let mut new = NamedTempFile::new().unwrap();
    let (expected, small) = tiny_print(&p, old.as_file_mut(), false);
    let (actual, large) = tiny_print(&p, new.as_file_mut(), true);
    assert!(!small && large);
    assert_eq!(actual, expected);
    let small = fs::read(old.path()).unwrap();
    let large = fs::read(new.path()).unwrap();
    assert_eq!(&large[large.len() - 98..large.len() - 94], b"PK\x06\x06");
    assert!(entries(&small) == entries(&large));
    assert_eq!(actual["frames"], 4000);
    assert_eq!(actual["start_frame"], 6000);
}

#[test]
#[ignore = "requires python3 and unzip"]
fn zip64_external_audio_readers() {
    use std::process::Command;
    let p = session();
    let mut old = NamedTempFile::new().unwrap();
    let mut new = NamedTempFile::new().unwrap();
    let reference = NamedTempFile::new().unwrap();
    tiny_print(&p, old.as_file_mut(), false);
    tiny_print(&p, new.as_file_mut(), true);
    let span = ExportSpan {
        start: 0.75,
        end: 1.25,
    };
    Bounce::new(&p, 16000, span, ExportTail::Exact)
        .unwrap()
        .wav(reference.path())
        .unwrap();
    assert!(
        Command::new("unzip")
            .arg("-t")
            .arg(new.path())
            .status()
            .unwrap()
            .success()
    );
    let script = r#"
import json, pathlib, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as narrow, zipfile.ZipFile(sys.argv[2]) as wide:
    assert wide.testzip() is None and narrow.namelist() == wide.namelist()
    assert any(i.extract_version == 45 for i in wide.infolist())
    for i in wide.infolist():
        assert wide.read(i) == narrow.read(i.filename)
        assert i.file_size == i.compress_size == narrow.getinfo(i.filename).file_size
    assert wide.read('Reference.wav') == pathlib.Path(sys.argv[3]).read_bytes()
    m = json.loads(wide.read('manifest.json'))
    assert m['frames'] == 4000 and m['start_frame'] == 6000
    print('ZIP64:', len(wide.infolist()), 'entries; all payloads match ZIP32 and reference matches WAV')
"#;
    assert!(
        Command::new("python3")
            .args(["-I", "-c", script])
            .args([old.path(), new.path(), reference.path()])
            .status()
            .unwrap()
            .success()
    );
}
