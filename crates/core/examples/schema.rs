fn main() -> anyhow::Result<()> {
    let schema = schemars::schema_for!(cadence_core::Request);
    serde_json::to_writer_pretty(std::io::stdout().lock(), &schema)?;
    Ok(())
}
