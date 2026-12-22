use std::{env, path::Path, thread, time::{Instant, Duration}, sync::Arc};
use cadence_audio::{Engine, Recorder};

fn main() {
    assert!(!Path::new("/dev/snd").exists());
    assert!(!Path::new("/run/user").exists());
    assert_eq!(env::var("ALSA_CONFIG_PATH").unwrap(), "/alsa.conf");
    let scenario = env::args().nth(1).unwrap();
    let mut p = cadence_core::library::songs().remove(0);
    if env::var_os("STRESS").is_some() {
        let mut t=cadence_core::Track::default();
        t.patch.instrument=cadence_core::Instrument::Pad;
        t.patch.layer=Some(cadence_core::Instrument::Keys);
        t.gain=0.18;
        t.inserts=vec![cadence_core::Effect::default(),cadence_core::Effect{kind:cadence_core::EffectKind::Chorus,..Default::default()}];
        if env::var_os("MIXBUS").is_some() {
            use cadence_core::EffectKind::*;
            t.inserts=[LowCut,BellEq,Tape,Pump,AutoPan,Phaser].map(cadence_core::Effect::new).into();
        }
        t.clips=vec![cadence_core::Clip{name:"Held".into(),length:64.,notes:vec![cadence_core::Note{id:0,pitch:36,start:0.,length:64.,velocity:0.9}],..Default::default()}];
        p.tracks=vec![t;32];
        for (i,t) in p.tracks.iter_mut().enumerate() {t.clips[0].notes[0].pitch=32+i as u8;}
        p.number_objects();
    }
    p.validate().unwrap();
    let p=Arc::new(p);
    let start = Instant::now();
    let mut engine = Engine::new(p.clone(), false);
    println!("open={:.2}ms, output={:?}, rate={}",start.elapsed().as_secs_f32()*1000.,engine.status().device,engine.status().sample_rate);
    assert_eq!(engine.status().device.is_some(), scenario != "missing");
    engine.play();
    let run = Instant::now();
    let mut peak: f32 = 0.;
    let mut update = vec![];
    let n = if scenario == "pipewire" { 500 } else { 40 };
    let mut recovered=false;
    let mut lost=false;
    for i in 0..n {
        let s = engine.status();
        if s.device.is_none() && scenario=="pipewire" && !lost {
            println!("device lost at beat {:.4}",s.beat);
            lost=true;
        }
        if lost && !recovered && Path::new("/tmp/reconnected").exists() {
            assert!(s.device.is_none());
            engine.reconnect().unwrap();
            let after=engine.status();
            println!("explicit reconnect: {:.4} -> {:.4}, active {}, device {:?}",s.beat,after.beat,after.playing,after.device);
            assert!(after.playing && after.device.is_some() && (s.beat-after.beat).abs()<0.5);
            recovered=true;
        }
        if i==12 && scenario=="missing" {
            assert!(engine.reconnect().is_err());
            assert!(engine.status().playing);
        }
        peak = peak.max(s.master[0]);
        let mut copy = (*p).clone();
        copy.tracks[0].pan = ((i as f32)*0.09).sin();
        let begin = Instant::now();
        engine.update(Arc::new(copy));
        update.push(begin.elapsed().as_secs_f64()*1000.);
        if i % 100 == 0 { engine.note_on(p.tracks[0].id, 64, 0.73); }
        if i % 100 == 40 { engine.note_off(p.tracks[0].id, 64); }
        thread::sleep(Duration::from_millis(10));
    }
    let end = engine.status();
    update.sort_by(f64::total_cmp);
    println!("{} edits, wall={:.3}s, beat={:.3}, peak={:.4}, device={:?}, xruns={}, plan median={:.3}ms, p99={:.3}ms",
        n,run.elapsed().as_secs_f64(),end.beat,peak,end.device,engine.xruns(),update[n/2],update[n*99/100]);
    assert!(end.beat>0.);
    assert!(peak >0.01 && peak <=0.971);
    assert_eq!(recovered,env::var_os("RECONNECT").is_some());
    assert_eq!(end.device.is_some(), scenario != "missing" && (env::var_os("DISCONNECT").is_none() || recovered));
    engine.pause();
    if scenario != "pipewire" {
        match Recorder::start(1) {
            Ok(rec) => {
                assert_eq!(scenario, "null");
                thread::sleep(Duration::from_millis(200));
                println!("null input stats={:?}",rec.status());
                let sample=rec.finish("Null".into()).unwrap();
                assert_eq!(sample.frames.len(),sample.sample_rate as usize);
                assert!(sample.frames.iter().flatten().all(|v| *v==0.));
            },
            Err(e) => {println!("no-input={e}");assert_eq!(scenario,"missing");}
        }
    }
}
