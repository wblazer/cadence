use super::*;
use cadence_core::{Ducker, MixSend};

#[test]
fn routed_stems_null_with_wet_returns_nested_compression_and_keys_even_in_solo() {
    for solo in [false, true] {
        let mut p = session();
        let key = p.tracks[0].id;
        p.tracks[2].routing.duck = Some(Ducker {
            source: key,
            ..Default::default()
        });
        for id in 2000..=2002 {
            p.tracks.push(Track {
                id,
                name: format!("Bus {id}"),
                reverb: 0.,
                gain: 1.,
                ..Track::default()
            });
        }
        p.tracks[0].routing.output = Some(2000);
        p.tracks[1].routing.output = Some(2000);
        p.tracks[2].routing.output = Some(2001);
        p.tracks[3].routing.output = Some(2001);
        p.tracks[3].inserts = vec![Effect::new(EffectKind::Compressor)];
        p.tracks[4].routing.sends = vec![MixSend {
            target: 2002,
            pre: false,
            db: -12.,
        }];
        p.tracks[5].inserts = vec![Effect {
            mix: 1.,
            ..Effect::new(EffectKind::Delay)
        }];
        p.tracks[4].solo = solo;
        p.tracks.reverse();
        let sr = 16000;
        let (m, zip) = bounce(&p, sr);
        let files = entries(&zip);
        let out = NamedTempFile::new().unwrap();
        export_wav(&p, out.path(), sr).unwrap();
        assert_eq!(fs::read(out.path()).unwrap(), files["Reference.wav"]);
        let tracks = m["tracks"].as_array().unwrap();
        let omitted = m["omitted"].as_array().unwrap();
        let returns = m["returns"].as_array().unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(returns.len(), if solo { 0 } else { 2 });
        assert_eq!(omitted.len(), 4);
        assert!(omitted.iter().all(|v| v["reason"] == "routed_to_bus"));
        let frames = m["frames"].as_u64().unwrap();
        let stems: Vec<_> = tracks
            .iter()
            .chain(returns)
            .map(|v| decoded(files[v["file"].as_str().unwrap()], sr, frames))
            .collect();
        let mut r = Renderer::new(Plan::new(Arc::new(p), sr as f32), sr as f32, true);
        r.play();
        let mut residual = 0f32;
        for i in 0..frames {
            let mut main = SILENCE;
            r.frame_with_mix(|_, m| main = m);
            let fade = wav::fade(frames - i - 1, sr);
            let mut sum = SILENCE;
            for s in &stems {
                add(&mut sum, s[i as usize], 1.);
            }
            for c in 0..2 {
                residual = residual.max((sum[c] - main[c] * fade).abs());
            }
        }
        println!(
            "solo={solo} {frames} frames, {} files at unity, max residual {residual:e}",
            stems.len()
        );
        assert!(residual < 1e-6);
    }
}
