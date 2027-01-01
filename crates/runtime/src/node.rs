//! Node.js for the STruC++ toolchain and the ST language service: the one on this PC, or the one
//! Studio fetched into its tool cache because the PC had none (adapter 0.11.16).
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// The release `scripts/install-node.ps1` fetches.
pub const VERSION: &str = "v24.24.0";
/// The oldest major version STruC++ 0.8.1 runs on.
pub const OLDEST: u32 = 22;

/// The major version in what `node --version` prints (`v24.24.0`).
fn major(text: &str) -> Option<u32> {
    text.trim()
        .strip_prefix('v')?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Node.js on the PATH, when it is new enough. Asked once: the PATH stays as it was at the start.
fn on_path() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let mut command = Command::new("node");
        command
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command
            .output()
            .ok()
            .and_then(|output| major(&String::from_utf8_lossy(&output.stdout)))
            .is_some_and(|major| major >= OLDEST)
    })
}

/// Where the fetched Node.js is in the tool cache `cache`.
pub fn cached(cache: &Path) -> PathBuf {
    cache.join(format!("node-{VERSION}/node-{VERSION}-win-x64/node.exe"))
}

/// The Node.js to run: `PROCERION_NODE`, the one on the PATH, or the one in the tool cache.
pub fn find(cache: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PROCERION_NODE").filter(|p| !p.is_empty()) {
        return Some(path.into());
    }
    if on_path() {
        return Some("node".into());
    }
    Some(cached(cache)).filter(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_major_version_is_read_from_what_node_prints() {
        assert_eq!(major("v24.24.0\r\n"), Some(24));
        assert_eq!(major("v8.1.0"), Some(8));
        assert_eq!(major("node: not found"), None);
        assert_eq!(major(""), None);
    }
}
