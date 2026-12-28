//! Writes `extensions.json`, the catalog Studio's extension page shows, from packages as zips:
//!
//!   cargo run -p plc-catalog --example extension_index -- OUT.json FILE.zip=https://… …
//!
//! Each package is read as Studio installs it. Sign the folder with the catalog and the packages
//! afterwards (`procerion-runtime sign-sums`); `scripts/sign-extensions.ps1` does all of it.
use plc_catalog::local_package::Candidate;
use plc_catalog::store::{Index, Offer, FORMAT};
use std::path::Path;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = args.next().ok_or("usage: extension_index OUT.json FILE.zip=URL …")?;
    let mut packages = Vec::new();
    for argument in args {
        let (file, url) = argument
            .split_once('=')
            .ok_or_else(|| format!("{argument}: FILE.zip=URL"))?;
        let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        let candidate =
            Candidate::from_zip(&bytes, Path::new(file)).map_err(|e| format!("{file}: {e}"))?;
        if candidate.info.summary.is_empty() {
            return Err(format!("{file}: no summary in store.toml"));
        }
        packages.push(Offer::new(&candidate.package, &candidate.info, url, &bytes));
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));
    let index = Index { format: FORMAT, packages };
    index.check()?;
    let text = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
    std::fs::write(&out, text + "\n").map_err(|e| format!("{out}: {e}"))?;
    for offer in &index.packages {
        println!("{} {} ({} bytes)", offer.id, offer.version, offer.size);
    }
    Ok(())
}
