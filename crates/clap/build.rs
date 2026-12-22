fn main() {
    println!("cargo:rerun-if-changed=vst3");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .include("vst3")
            .file("vst3/bridge.cpp")
            .flag("-fvisibility=hidden")
            .compile("cadence_vst3");
    }
}
