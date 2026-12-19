//! Embeds the project templates (`templates/*`: template.toml, README.md and the ST sources) and
//! the example programs (`examples/st/*.st`, `examples/blink/src/Main.st`), so the assistant can
//! read them without files next to the program.
use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    let templates = repo.join("templates");
    println!("cargo:rerun-if-changed={}", templates.display());
    if let Ok(entries) = std::fs::read_dir(&templates) {
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            println!("cargo:rerun-if-changed={}", dir.display());
            let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
            for file in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = file.path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let text = matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("toml" | "md" | "st")
                );
                if text {
                    files.push((format!("templates/{folder}/{name}"), path));
                }
            }
        }
    }
    let examples = repo.join("examples/st");
    println!("cargo:rerun-if-changed={}", examples.display());
    for file in std::fs::read_dir(&examples).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().and_then(|e| e.to_str()) == Some("st") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            files.push((format!("examples/{name}"), path));
        }
    }
    let blink = repo.join("examples/blink/src/Main.st");
    if blink.is_file() {
        files.push(("examples/Blink.st".into(), blink));
    }
    files.sort();
    let mut out = String::from("pub(crate) const LEARNING: &[(&str, &str)] = &[\n");
    for (name, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let path = path.canonicalize().unwrap();
        writeln!(out, "    ({name:?}, include_str!({:?})),", path.to_string_lossy()).unwrap();
    }
    out.push_str("];\n");
    let target = Path::new(&std::env::var("OUT_DIR").unwrap()).join("learning.rs");
    std::fs::write(target, out).unwrap();
}
