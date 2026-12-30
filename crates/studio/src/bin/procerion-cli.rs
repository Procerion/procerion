//! `procerion-cli`: starts the Studio beside it with `--cli` and the same arguments, and ends with
//! its exit code. The work is Studio's own (`cli.rs`), so this program has nothing of its own.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Studio in `folder`: as installed, as built, or as the versioned copy of this version.
fn studio(folder: &Path) -> Option<PathBuf> {
    [
        "procerion".to_owned(),
        "plc-studio".to_owned(),
        format!("procerion-v{}", env!("CARGO_PKG_VERSION")),
    ]
    .iter()
    .map(|name| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
    .find(|path| path.is_file())
}

fn main() {
    let found = std::env::var_os("PROCERION_STUDIO")
        .map(PathBuf::from)
        .or_else(|| studio(std::env::current_exe().ok()?.parent()?));
    let Some(program) = found else {
        eprintln!("procerion-cli: Studio (procerion{}) is not in this folder. PROCERION_STUDIO can name it.", std::env::consts::EXE_SUFFIX);
        std::process::exit(2);
    };
    let status = Command::new(&program)
        .arg("--cli")
        .args(std::env::args_os().skip(1))
        .status();
    match status {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("procerion-cli: {}: {error}", program.display());
            std::process::exit(2);
        }
    }
}
