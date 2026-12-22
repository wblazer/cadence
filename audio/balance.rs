fn main() {
    let mut projects=cadence_core::library::songs();
    projects.push(serde_json::from_slice(&std::fs::read("paper-lanterns.cadence").unwrap()).unwrap());
    for p in projects {
        for start in [0.,16.,32.] {
            if start>=p.length {continue}
            let m=cadence_audio::listen(&p,start,12.,false).unwrap().analysis;
            print!("{} @{}: {} dBFS, peak {} {} hot frames, {}/{}/{}%, correlation {}, ",
                p.name,start,m["rms_dbfs"],m["peak_dbfs"],m["overload_frames"],m["balance"]["low_pct"],m["balance"]["mid_pct"],m["balance"]["high_pct"],m["stereo"]["correlation"]);
            for t in m["tracks"].as_array().unwrap(){print!("{}={} ",t["name"].as_str().unwrap(),t["rms_dbfs"]);}
            println!();
        }
    }
}
