#![forbid(unsafe_code)]

mod actions;
mod audio_setup;
mod capture;
mod cue;
mod grid_editor;
mod launcher;
mod midi;
mod midi_input;
mod plugins;
mod printing;
#[path = "../../../blood/score/mod.rs"]
mod score;
mod storage;
mod stretch;
mod studio;
mod takes;
mod transport;
mod ui;

use studio::Studio;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--clap-worker") => return cadence_clap::worker_main(),
        Some("--blood") => return actions::blood::serve(&args[1..]),
        Some("ctl") => return cadence_bridge::run_ctl(&args[1..]),
        Some("mcp") => return cadence_bridge::run_mcp(),
        Some("score") => return score::run(&args[1..]),
        Some("--version" | "-V") => {
            println!("Cadence Studio {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "Cadence · native music workstation\n\n  ./cadence                 Open the studio\n  ./cadence --blank         Start with an empty phrase\n  ./cadence --silent        Run without an output device\n  ./cadence --version       Show the installed studio version\n  ./cadence ctl status      Inspect the open song\n  ./cadence ctl help        List live commands\n  ./cadence mcp             Start the stdio MCP bridge\n  ./cadence score help      Turn songs into editable text and back\n  ./cadence --serve         Serve a silent session without a window\n  ./cadence --snap FILE     Render the studio offscreen"
            );
            return Ok(());
        }
        _ => {}
    }
    if args.iter().any(|s| s == "--serve") {
        return Studio::serve(args.iter().any(|s| s == "--blank"));
    }
    if let Some(index) = args.iter().position(|v| v == "--input-fixture") {
        anyhow::ensure!(
            args.iter().any(|v| v == "--silent")
                && args.get(index + 1).is_some_and(|s| !s.starts_with('-')),
            "Use --silent --input-fixture NAME.wav to feed a file from imports instead of a device"
        );
    }
    ui::run(&args);
    Ok(())
}
