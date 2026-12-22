use std::{env,fs};

fn main(){
    let input=env::args().nth(1).unwrap();
    let bytes=fs::read(input).unwrap();
    let project:cadence_core::Project=serde_json::from_slice(&bytes).unwrap();
    project.validate().unwrap();
    let check=serde_json::to_vec(&project).unwrap();
    let start=std::time::Instant::now();
    let listen=cadence_audio::listen(&project,16.,8.,true).unwrap();
    println!("Readback {:.3}s\n{}",start.elapsed().as_secs_f32(),listen.analysis);
    assert_eq!(check,serde_json::to_vec(&project).unwrap());
    fs::write("paper-lanterns-preview.wav",listen.wav.unwrap()).unwrap();
    fs::write("paper-lanterns-analysis.json",serde_json::to_vec_pretty(&listen.analysis).unwrap()).unwrap();
}
