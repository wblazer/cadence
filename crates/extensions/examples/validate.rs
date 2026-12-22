use anyhow::{Context, Result, ensure};
use cadence_core::{Author, Session, library};
use cadence_extensions::{Params, Script};
use std::io::Read;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .context("Usage: validate TOOL.cadenza [key=value ...]")?;
    let mut source = String::new();
    std::fs::File::open(&path)?
        .take(cadence_extensions::MAX_BYTES as u64 + 1)
        .read_to_string(&mut source)?;
    let script = Script::parse(source)?;
    let mut params = Params::new();
    for arg in args {
        let (k, v) = arg.split_once('=').context("Expected key=value")?;
        ensure!(
            params.insert(k.into(), v.parse()?).is_none(),
            "Repeated parameter {k}"
        );
    }
    let mut session = Session::new(library::songs().remove(0))?;
    let clip = &session.original().tracks[0].clips[0];
    let plan = script.plan(session.original(), clip.id, &[], &params, 0)?;
    println!(
        "{} v{} · {} / {} · {:?}",
        script.manifest.name,
        script.manifest.version,
        session.original().name,
        clip.name,
        plan.summary
    );
    session.propose(&script.manifest.name, Author::You, plan.edits, &[])?;
    println!("Take B passes project validation. Nothing written.");
    Ok(())
}
