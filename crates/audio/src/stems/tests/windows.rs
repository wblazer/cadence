use super::*;
use cadence_core::{ExportSpan, ExportTail};

#[test]
fn compact_routed_windows_recombine_and_reference_matches_master() {
    let mut p = session();
    let bus = 2222;
    p.tracks[0].routing.output = Some(bus);
    p.tracks[1].routing.output = Some(bus);
    p.tracks.push(Track {
        id: bus,
        name: "Group".into(),
        solo: true,
        ..Track::default()
    });
    let span = ExportSpan {
        start: 1.1524,
        end: 1.37285,
    };
    for tail in [ExportTail::Exact, ExportTail::Release] {
        let rate = 16000;
        let cut = Bounce::new(&p, rate, span, tail).unwrap();
        let mut file = NamedTempFile::new().unwrap();
        let m = cut.stems(file.as_file_mut()).unwrap();
        let archive = fs::read(file.path()).unwrap();
        let files = entries(&archive);
        assert!((archive.len() as u64) < cut.stem_bytes_upper_bound().unwrap());
        assert_eq!(m["tracks"].as_array().unwrap().len(), 1);
        assert_eq!(m["tracks"][0]["id"], bus);
        assert_eq!(m["start_frame"], p.sample_at(span.start, rate));
        assert_eq!(m["end_frame"], p.sample_at(span.end, rate));
        assert_eq!(m["frames"], cut.frames());
        assert_eq!(m["tail_frames"], cut.tail_frames());
        let out = NamedTempFile::new().unwrap();
        cut.wav(out.path()).unwrap();
        assert!(fs::read(out.path()).unwrap() == files["Reference.wav"]);
        let mut summed = vec![SILENCE; cut.frames() as usize];
        for (path, bytes) in files {
            if path.starts_with("Stems/") {
                let mut wav = WavReader::new(bytes).unwrap();
                assert_eq!(wav.duration() as u64, cut.frames());
                for (dst, x) in summed.iter_mut().flatten().zip(wav.samples::<f32>()) {
                    *dst += x.unwrap();
                }
            }
        }
        let mut r = cut.renderer().unwrap();
        let mut residual = 0_f32;
        for (index, sum) in summed.iter().enumerate() {
            let mut tap = SILENCE;
            r.frame_with_mix(|_, signal| tap = signal);
            for ch in 0..2 {
                residual = residual.max((tap[ch] * cut.gain(index as u64) - sum[ch]).abs());
            }
        }
        assert!(residual < 1e-6);
    }
}

#[test]
fn short_window_can_fit_when_large_whole_song_zip_cannot() {
    let mut p = project();
    p.length = 600.;
    p.tracks.resize(64, p.tracks[0].clone());
    p.number_objects();
    let rate = 48000;
    let whole = stem_bytes_upper_bound(&p, rate);
    assert!(whole > u32::MAX as u64);
    let span = ExportSpan {
        start: 0.25,
        end: 1.25,
    };
    let cut = Bounce::new(&p, rate, span, ExportTail::Exact).unwrap();
    assert!(cut.stem_bytes_upper_bound().unwrap() < 14 << 20);
}
