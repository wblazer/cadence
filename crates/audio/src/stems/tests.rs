use super::*;
use crate::{dsp::add, export_wav, tests::project};
use cadence_core::{
    AudioRegion, Automation, Clip, Effect, EffectKind, Instrument, Media, Param, Point, Sample,
};
use hound::WavReader;
use std::{collections::BTreeMap, fs, io::Write};
use tempfile::NamedTempFile;

mod routing;
mod windows;
mod zip64;

fn bounce(p: &Project, sr: u32) -> (Value, Vec<u8>) {
    let mut file = NamedTempFile::new().unwrap();
    let manifest = export_stems(p, file.as_file_mut(), sr).unwrap();
    let data = fs::read(file.path()).unwrap();
    assert!((data.len() as u64) < stem_bytes_upper_bound(p, sr));
    (manifest, data)
}

fn entries(mut zip: &[u8]) -> BTreeMap<&str, &[u8]> {
    let mut files = BTreeMap::new();
    while zip.starts_with(b"PK\x03\x04") {
        assert_eq!(&zip[6..10], &[0, 8, 0, 0]);
        let size = u32::from_le_bytes(zip[18..22].try_into().unwrap()) as usize;
        let start = 30 + u16::from_le_bytes(zip[26..28].try_into().unwrap()) as usize;
        let path = std::str::from_utf8(&zip[30..start]).unwrap();
        assert!(files.insert(path, &zip[start..start + size]).is_none());
        zip = &zip[start + size..];
    }
    assert!(zip.starts_with(b"PK\x01\x02"));
    assert_eq!(zip[5], 3);
    assert_eq!(&zip[8..10], &[0, 8]);
    assert_eq!(&zip[zip.len() - 22..zip.len() - 18], b"PK\x05\x06");
    files
}

fn decoded(data: &[u8], sr: u32, frames: u64) -> Vec<Frame> {
    let mut reader = WavReader::new(data).unwrap();
    let spec = reader.spec();
    assert_eq!((spec.channels, spec.sample_rate), (2, sr));
    assert_eq!(
        (spec.bits_per_sample, spec.sample_format),
        (32, SampleFormat::Float)
    );
    assert_eq!(reader.duration() as u64, frames);
    let mut samples = reader.samples::<f32>();
    let mut out = Vec::new();
    while let Some(l) = samples.next() {
        out.push([l.unwrap(), samples.next().unwrap().unwrap()]);
    }
    assert_eq!(out.last(), Some(&SILENCE));
    out
}

fn session() -> Project {
    let mut p = project();
    p.looping = true;
    p.loop_end = 0.5;
    p.metronome = true;
    p.master = 0.65;
    p.inserts = vec![
        Effect::new(EffectKind::Tape),
        Effect::new(EffectKind::Compressor),
    ];
    let t = &mut p.tracks[0];
    t.patch.graph = Some(Arc::new(cadence_grid::presets().remove(0).1));
    t.patch.fx_graph = Some(Arc::new(cadence_grid::effect_presets().remove(0).1));
    t.patch.release = 3.125;
    t.inserts = vec![
        Effect::new(EffectKind::BellEq),
        Effect::new(EffectKind::AutoPan),
    ];
    t.reverb = 0.57;
    t.automation = [
        (Param::Gain, 0.3, 1.),
        (Param::Pan, -1., 0.8),
        (Param::Delay, 0., 0.8),
    ]
    .into_iter()
    .map(|(param, from, to)| Automation {
        param,
        points: vec![
            Point {
                beat: 0.,
                value: from,
            },
            Point {
                beat: 2.,
                value: to,
            },
        ],
    })
    .collect();
    let sample = Arc::new(Sample {
        disk: None,
        name: "Stereo take".into(),
        sample_rate: 16_000,
        frames: (0..16000)
            .map(|i| [0.6 + i as f32 / 80000., -0.2])
            .collect(),
    });
    p.tracks.push(Track {
        name: "Reverse".into(),
        gain: 2.,
        pan: -0.25,
        delay: 0.42,
        clips: vec![Clip {
            name: "Reel".into(),
            start: 1.,
            length: 0.5,
            audio: Some(AudioRegion {
                source: 1000,
                offset: 0.1,
                speed: 2.,
                reverse: true,
                fade_out: 0.05,
                ..Default::default()
            }),
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut sampler = project().tracks.remove(0);
    sampler.name = "Pitched".into();
    sampler.patch.instrument = Instrument::Sampler;
    sampler.patch.sample = Some(sample.clone());
    sampler.clips[0].notes[0].start = 2.;
    p.tracks.push(sampler);
    p.number_objects();
    p.media.push(Media { id: 1000, sample });
    p
}

#[test]
fn stereo_stems_null_against_the_live_mix_tap_and_reference_matches_export_wav() {
    let sr = 24_000;
    let p = session();
    let before = p.clone();
    let (manifest, zip) = bounce(&p, sr);
    let files = entries(&zip);
    assert_eq!(files.len(), 8);
    assert_eq!(
        serde_json::from_slice::<Value>(files["manifest.json"]).unwrap(),
        manifest
    );
    let out = NamedTempFile::new().unwrap();
    export_wav(&p, out.path(), sr).unwrap();
    assert_eq!(
        fs::read(out.path()).unwrap().as_slice(),
        files["Reference.wav"]
    );
    assert_eq!(p, before);
    let frames = 171000;
    assert_eq!(manifest["frames"], frames);
    assert_eq!(manifest["tail_frames"], 123000);
    let tracks = manifest["tracks"].as_array().unwrap();
    let returns = manifest["returns"].as_array().unwrap();
    assert_eq!((tracks.len(), returns.len()), (3, 2));
    let stems: Vec<_> = tracks
        .iter()
        .chain(returns)
        .map(|info| decoded(files[info["file"].as_str().unwrap()], sr, frames))
        .collect();
    assert!(stems[1][..12000].iter().all(|x| *x == SILENCE));
    assert!(stems[1][12010][0] > 1. && stems[1][12010][1] < -0.1);
    assert!(stems[1][17999][0].abs() < 0.01);
    assert!(stems[2][..24000].iter().all(|x| *x == SILENCE));
    assert!(stems[2][24000..].iter().any(|v| v[0].abs() > 0.01));
    assert!(
        stems[3..]
            .iter()
            .all(|s| s[48000..].iter().any(|x| x[0].abs() > 1e-5))
    );
    let mut engine = Renderer::new(Plan::new(Arc::new(p), sr as f32), sr as f32, true);
    engine.play();
    let mut residual = 0f32;
    let mut squared = 0.;
    for i in 0..frames {
        let mut bus = SILENCE;
        engine.frame_with_mix(|_, main| bus = main);
        let mut sum = SILENCE;
        for stem in &stems {
            add(&mut sum, stem[i as usize], 1.);
        }
        let fade = wav::fade(frames - i - 1, sr);
        if fade == 1. {
            assert_eq!(bus, sum);
        }
        for c in 0..2 {
            let error = sum[c] - bus[c] * fade;
            residual = residual.max(error.abs());
            squared += (error as f64).powi(2);
        }
    }
    println!(
        "frames={frames}, pre-master peak residual={residual:e}, RMS={:e}",
        (squared / (frames * 2) as f64).sqrt()
    );
    assert!(residual < 1e-6);
}

#[test]
fn solo_mute_and_silence_are_distinct_and_names_are_portable() {
    let mut p = project();
    p.master = 0.;
    p.tracks[0].name = "../夜空:🎤\\..".into();
    p.tracks = vec![p.tracks[0].clone(); 5];
    p.tracks[0].muted = true;
    p.tracks[0].solo = true;
    p.tracks[1].solo = true;
    p.tracks[2].solo = true;
    p.tracks[4].solo = true;
    p.tracks[4].clips[0].muted = true;
    p.number_objects();
    let (m, bytes) = bounce(&p, 8000);
    let files = entries(&bytes);
    assert_eq!(files.len(), 5);
    for (i, path) in ["Stems/02 夜空.wav", "Stems/03 夜空.wav"]
        .iter()
        .enumerate()
    {
        assert!(files.contains_key(path));
        assert_eq!(m["tracks"][i]["file"], *path);
        assert_eq!(m["tracks"][i]["name"], p.tracks[1].name);
        assert_eq!(m["tracks"][i]["id"], p.tracks[i + 1].id);
    }
    assert_eq!(m["omitted"][0]["reason"], "muted");
    assert_eq!(m["omitted"][1]["reason"], "not_soloed");
    assert_eq!(m["omitted"][2]["reason"], "silent");
    assert_eq!(m["returns"], json!([]));
    assert_eq!(m["reference"]["silent"], true);
    assert_eq!(m["reference"]["rms_dbfs"], -120.);
    assert_eq!(track_path(0, ".../\u{202e}//", 2), "Stems/01 Track.wav");
    assert!(track_path(31, &"海".repeat(64), 2).len() < 128);
    assert_eq!(bounce(&p, 8000).1, bytes);
}

#[test]
fn delay_feeds_the_room_once_and_sleeping_tail_never_replays_the_last_frame() {
    let mut p = project();
    p.master = 0.;
    p.length = 8.;
    p.tracks[0].clips[0].start = 4.;
    p.tracks[0].clips[0].notes[0].length = 1.5;
    p.tracks[0].delay = 1.;
    p.tracks[0].inserts = vec![Effect::new(EffectKind::Delay)];
    let (m, bytes) = bounce(&p, 8000);
    let files = entries(&bytes);
    assert_eq!(m["returns"].as_array().unwrap().len(), 2);
    let mut engine = Renderer::new(Plan::new(Arc::new(p), 8000.), 8000., true);
    engine.play();
    let asleep = (0..64000)
        .find(|_| {
            let mut active = false;
            engine.frame_with_mix(|_, _| active = true);
            !active
        })
        .unwrap();
    assert!(asleep > 32000);
    assert_ne!(engine.track_frame(0), SILENCE);
    for info in m["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .chain(m["returns"].as_array().unwrap())
    {
        let frames = decoded(files[info["file"].as_str().unwrap()], 8000, 64000);
        assert!(frames[16000..32000].iter().any(|x| x[0].abs() > 0.0001));
        assert!(frames[asleep..].iter().all(|x| *x == SILENCE));
    }
}

#[test]
fn sparse_export_numbers_the_high_track_and_does_not_reserve_empty_waves() {
    let mut p = project();
    let mut last = p.tracks.pop().unwrap();
    last.name = "Late arrival".into();
    p.tracks.resize(4096, Track::default());
    p.tracks.push(last);
    p.number_objects();
    assert!(stem_bytes_upper_bound(&p, 48000) < 20 * 1024 * 1024);
    let (manifest, zip) = bounce(&p, 8000);
    let lead = &manifest["tracks"][0];
    assert_eq!(lead["number"], 4097);
    assert_eq!(lead["file"], "Stems/4097 Late arrival.wav");
    assert_eq!(manifest["omitted"].as_array().unwrap().len(), 4096);
    let files = entries(&zip);
    let audio = decoded(
        files[lead["file"].as_str().unwrap()],
        8000,
        wav::frames(&p, 8000),
    );
    assert!(audio.iter().any(|x| x[0] > 0.01));
}

#[test]
fn invalid_rate_no_audio_and_oversize_do_not_publish_or_replace_any_file() {
    let mut file = tempfile::tempfile().unwrap();
    let mut p = project();
    assert!(export_stems(&p, &mut file, 7999).is_err());
    assert!(export_stems(&Project::default(), &mut file, 48000).is_err());
    p.tracks[0].muted = true;
    assert!(export_stems(&p, &mut file, 48000).is_err());
    p.tracks[0].muted = false;
    p.length = 1200.;
    p.tracks = vec![p.tracks[0].clone(); 128];
    p.number_objects();
    let err = export_stems(&p, &mut file, 48000).unwrap_err();
    println!(
        "{} bytes preflight: {err}",
        stem_bytes_upper_bound(&p, 48000)
    );
    assert!(err.to_string().contains("4 GiB"));
    assert_eq!(file.metadata().unwrap().len(), 0);
    file.write_all(b"existing").unwrap();
    assert!(export_stems(&project(), &mut file, 8000).is_err());
    assert_eq!(file.metadata().unwrap().len(), 8);
    let root = tempfile::tempdir().unwrap();
    {
        let mut tmp = NamedTempFile::new_in(root.path()).unwrap();
        let mut silent = project();
        silent.tracks[0].clips.clear();
        let err = export_stems(&silent, tmp.as_file_mut(), 8000).unwrap_err();
        assert!(err.to_string().contains("No audio"));
    }
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}
