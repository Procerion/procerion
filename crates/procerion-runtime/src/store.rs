//! Deployed programs on disk. Each deploy is unpacked into its own directory (a loaded library
//! cannot be overwritten on Windows), and `current.json` names the one the runtime loads at
//! start. It is replaced atomically after the new program runs.
use crate::bundle::{self, Header};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const CURRENT: &str = "current.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Current {
    dir: String,
    library: String,
    program: String,
}

/// A deployed program ready to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub dir: PathBuf,
    pub library: PathBuf,
    pub debug_map: PathBuf,
    pub program: String,
}

pub struct ProgramStore {
    dir: PathBuf,
    target: String,
}

impl ProgramStore {
    /// `dir` is created if it does not exist. Packages for another `target` are refused.
    pub fn open(dir: &Path, target: &str) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            target: target.into(),
        })
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    /// Where an upload is written before it is checked.
    pub fn incoming(&self, upload: &str) -> PathBuf {
        self.dir.join(format!("incoming-{upload}.prcpkg"))
    }

    fn installed(&self, name: &str, library: &str, program: &str) -> Installed {
        let dir = self.dir.join(name);
        Installed {
            library: dir.join(library),
            debug_map: dir.join(bundle::DEBUG_MAP),
            dir,
            program: program.into(),
        }
    }

    /// The program to load at start, if one has been deployed.
    /// Where the watchdog writes why it stopped the current program, so it is not started
    /// automatically after a restart (see [`crate::scan::Guard`]).
    /// The folder the programs are kept in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn halt_file(&self) -> PathBuf {
        self.dir.join("halted.txt")
    }

    pub fn current(&self) -> Result<Option<Installed>, String> {
        let path = self.dir.join(CURRENT);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let current: Current =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if [&current.dir, &current.library]
            .iter()
            .any(|name| name.contains(['/', '\\']) || name.starts_with('.'))
        {
            return Err(format!("{}: invalid entry", path.display()));
        }
        Ok(Some(self.installed(
            &current.dir,
            &current.library,
            &current.program,
        )))
    }

    /// Checks and unpacks a package into a new directory.
    pub fn install(&self, package: &Path) -> Result<(Header, Installed), String> {
        let header = bundle::header(package)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let short: String = header
            .program
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(32)
            .collect();
        let name = format!("program-{short}-{stamp}");
        let header = bundle::unpack(package, &self.dir.join(&name), &self.target)?;
        let installed = self.installed(&name, &header.library, &header.program);
        Ok((header, installed))
    }

    /// Makes `installed` the program loaded at start.
    pub fn make_current(&self, installed: &Installed) -> Result<(), String> {
        let name = |path: &Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let current = Current {
            dir: name(&installed.dir),
            library: name(&installed.library),
            program: installed.program.clone(),
        };
        let temporary = self.dir.join("current.json.new");
        std::fs::write(
            &temporary,
            serde_json::to_vec_pretty(&current).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("{}: {e}", temporary.display()))?;
        std::fs::rename(&temporary, self.dir.join(CURRENT))
            .map_err(|e| format!("{}: {e}", self.dir.join(CURRENT).display()))
    }

    /// Removes program directories and uploads other than the current program and `keep`.
    /// Best effort: a directory still in use stays until the next time.
    pub fn clean(&self, keep: &[&Path]) {
        let current = self.current().ok().flatten().map(|c| c.dir);
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if Some(&path) == current.as_ref() || keep.contains(&path.as_path()) {
                continue;
            }
            if name.starts_with("program-") && path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else if name.starts_with("incoming-") && name.ends_with(".prcpkg") {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}
