use std::{env, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-env-changed=CADENCE_BLOOD_SOUND");
    if env::var_os("CARGO_FEATURE_LINK").is_none() {
        return;
    }
    let dir = env::var_os("CADENCE_BLOOD_SOUND").map(PathBuf::from).expect(
        "blood-sound needs CADENCE_BLOOD_SOUND=/absolute/dir, prepared by `blood/sound/build /absolute/dir`",
    );
    let lib = dir.join("libcadence_sound.a");
    assert!(
        dir.is_absolute() && lib.is_file(),
        "{} is missing; run `blood/sound/build {}`",
        lib.display(),
        dir.display()
    );
    println!("cargo::rerun-if-changed={}", lib.display());
    println!("cargo::rustc-link-search=native={}", dir.display());
    println!("cargo::rustc-link-lib=static=cadence_sound");
    println!("cargo::rustc-link-lib=m");
}
