//! Inspect and explicitly install passive device metadata; never execute vendor content.
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("Usage: device_library REPOSITORY PACKAGE_OR_XML".into());
    }
    let preview = plc_catalog::device_library::inspect(std::path::Path::new(&args[1]))?;
    println!(
        "{}: {} documents, {} identities, {} rejected",
        preview.origin,
        preview.documents.len(),
        preview.count(),
        preview.rejected
    );
    for warning in &preview.warnings {
        println!("Warning: {warning}");
    }
    let mut repository =
        plc_catalog::device_library::Repository::open(std::path::PathBuf::from(&args[0]))?;
    let added = repository.install(preview)?;
    println!(
        "Installed {added} new entries; total {}",
        repository.entries.len()
    );
    for entry in repository
        .entries
        .iter()
        .filter(|entry| entry.matches("750-362"))
    {
        println!("362 match: {} {}", entry.device.name, entry.device.id);
    }
    Ok(())
}
