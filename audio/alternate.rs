use cadence_core::{Project, Effect, EffectKind};
use std::fs;
use EffectKind::*;

fn bell(hz:f32, db:f32, q:f32)->Effect {
    Effect{amount:0.5+db/30.,tone:(hz/30.).log2()/9.,time:(4.*q).log2()/5.,..Effect::new(BellEq)}
}
fn cut(hz:f32)->Effect {
    Effect{tone:(hz/20.).log2()/7.,..Effect::new(LowCut)}
}
fn pump(db:f32)->Effect {
    Effect{amount:db/24.,tone:0.21,..Effect::new(Pump)}
}
fn pan(depth:f32,cycle:f32)->Effect {
    Effect{amount:depth,time:(cycle.log2()+2.)/6.,..Effect::new(AutoPan)}
}
fn phase(mix:f32)->Effect {
    Effect{mix,amount:0.58,..Effect::new(Phaser)}
}
fn tape(drive:f32,depth:f32)->Effect {
    Effect{amount:drive/18.,time:depth,..Effect::new(Tape)}
}
fn main(){
    let mut p:Project=serde_json::from_slice(&fs::read("paper-lanterns.cadence").unwrap()).unwrap();
    p.name="Paper Lanterns — Neon Mix".to_string();
    p.tracks[0].inserts.extend([cut(143.),bell(340.,-3.5,1.4),phase(0.38),pump(12.)]);
    p.tracks[1].inserts.extend([cut(220.),bell(3600.,3.2,0.8),pan(0.8,2.)]);
    p.tracks[2].inserts.extend([tape(9.,0.18),bell(1510.,3.2,0.84),pan(0.3,4.)]);
    p.tracks[3].inserts.extend([cut(135.),phase(0.39),pan(0.78,1.)]);
    p.tracks[4].inserts.extend([cut(184.),phase(0.34),pump(20.),pan(0.73,8.)]);
    p.tracks[5].inserts.extend([tape(7.,0.03),pump(14.)]);
    p.tracks[6].inserts.push(bell(60.,1.3,0.74));
    p.tracks[7].inserts.extend([cut(110.),tape(6.,0.),bell(2700.,2.,1.)]);
    p.tracks[8].inserts.extend([cut(1200.),pan(0.71,2.)]);
    p.validate().unwrap();
    fs::write("neon-mix.cadence",serde_json::to_vec(&p).unwrap()).unwrap();
    cadence_audio::export_wav(&p,"neon-mix.wav".as_ref(),48000).unwrap();
    let report=cadence_audio::listen(&p,16.,8.,false).unwrap();
    println!("{}",report.analysis);
}
