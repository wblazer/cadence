#![forbid(unsafe_code)]

mod actions;
mod grid_editor;
mod midi;
mod midi_input;
mod storage;
mod studio;
mod transport;
mod ui;

use studio::Studio;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("ctl") => return cadence_bridge::run_ctl(&args[1..]),
        Some("mcp") => return cadence_bridge::run_mcp(),
        Some("--serve") => return Studio::serve(),
        Some("--help" | "-h") => {
            println!(
                "Cadence · native music workstation\n\n  ./cadence                 Open the studio\n  ./cadence --blank         Start with an empty phrase\n  ./cadence --silent        Run without an output device\n  ./cadence ctl status      Inspect the open song\n  ./cadence ctl help        List live commands\n  ./cadence mcp             Start the stdio MCP bridge\n  ./cadence --serve         Serve a silent session without a window\n  ./cadence --snap FILE     Render the studio offscreen"
            );
            return Ok(());
        }
        _ => {}
    }
    ui::run(&args);
    Ok(())
}
