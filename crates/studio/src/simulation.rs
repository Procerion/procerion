//! Simulate: the Procerion runtime on this PC, started, connected, built for and uploaded to
//! with one click (Studio 0.999.124).
//!
//! The runtime runs with simulated I/O and a plaintext control port on 127.0.0.1 (a free port),
//! in a folder of its own under the system's temporary folder, one per project, so its
//! programs and RETAIN values stay between simulations. Its login is made up per simulation
//! and goes to it in its environment only (`PROCERION_RUNTIME_USER`/`_PASSWORD`), never in an
//! argument or a file, and is not logged.
//!
//! The panel's connection settings (the PLC's address, user and CA) are not touched, so saving
//! the project during a simulation keeps the PLC's settings.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The runtime's executable, as the release and the preview folder name it.
const RUNTIME: &str = if cfg!(windows) { "procerion-runtime.exe" } else { "procerion-runtime" };
/// The simulation's login name.
pub const USER: &str = "simulation";
/// How long the runtime may take to open its port.
const START_TIMEOUT: Duration = Duration::from_secs(15);

/// Where the simulation is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Waiting for the connection to the PLC to end first.
    Disconnecting,
    /// The runtime was started; waiting for its port.
    Starting(Instant),
    /// Connecting to it.
    Connecting,
    /// Studio is asked to build (see [`crate::runtime::RuntimePanel::simulation_wants_build`]).
    Build,
    Building,
    Uploading,
    /// The program runs in the simulation.
    Running,
    Failed(String),
}

/// A runtime on this PC.
pub struct Simulation {
    child: Child,
    pub port: u16,
    pub dir: PathBuf,
    password: String,
    pub phase: Phase,
}

impl std::fmt::Debug for Simulation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The password is never shown.
        f.debug_struct("Simulation").field("port", &self.port).field("dir", &self.dir).field("phase", &self.phase).finish()
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Simulation {
    /// Starts `runtime` in `dir` with a configuration of its own.
    pub fn start(runtime: &Path, dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let port = free_port()?;
        let config = serde_json::json!({
            "programs_dir": "programs",
            "io": { "kind": "simulated" },
            "control": { "listen": format!("127.0.0.1:{port}"), "plaintext_loopback": true },
            "run_switch": "none",
            "status_log_s": 0,
        });
        let config_path = dir.join("runtime.json");
        std::fs::write(&config_path, serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", config_path.display()))?;
        let log = std::fs::File::create(dir.join("runtime.log")).map_err(|e| e.to_string())?;
        let password = made_up_password();
        let mut command = Command::new(runtime);
        command
            .arg("--config")
            .arg(&config_path)
            .current_dir(dir)
            .env("PROCERION_RUNTIME_USER", USER)
            .env("PROCERION_RUNTIME_PASSWORD", &password)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window beside Studio.
            command.creation_flags(0x0800_0000);
        }
        let child = command.spawn().map_err(|e| format!("{}: {e}", runtime.display()))?;
        Ok(Self { child, port, dir: dir.to_owned(), password, phase: Phase::Starting(Instant::now()) })
    }

    pub fn endpoint(&self) -> String {
        format!("tcp://127.0.0.1:{}", self.port)
    }

    /// The made-up login, for the connection only.
    pub fn password(&self) -> &str {
        &self.password
    }

    /// Whether the runtime has opened its port; an error when it ended or took too long.
    pub fn ready(&mut self) -> Result<bool, String> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Err(format!("{} {status}. {}", crate::i18n::tr("The simulation runtime ended:"), self.last_log_lines()));
        }
        if std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(100)).is_ok() {
            return Ok(true);
        }
        match self.phase {
            Phase::Starting(since) if since.elapsed() > START_TIMEOUT => {
                Err(format!("{} {}", crate::i18n::tr("The simulation runtime did not open its port."), self.last_log_lines()))
            }
            _ => Ok(false),
        }
    }

    /// The end of the runtime's log, for a message.
    pub fn last_log_lines(&self) -> String {
        let text = std::fs::read_to_string(self.dir.join("runtime.log")).unwrap_or_default();
        let lines: Vec<&str> = text.lines().rev().take(3).collect();
        lines.into_iter().rev().collect::<Vec<_>>().join(" · ")
    }
}

fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    listener.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

/// A login for one simulation: SHA-256 over the clock, the process, an address and the
/// standard library's random hash keys. The port only listens on 127.0.0.1.
fn made_up_password() -> String {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(0x5eed);
    let mut digest = Sha256::new();
    digest.update(hasher.finish().to_le_bytes());
    digest.update(std::process::id().to_le_bytes());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    digest.update(now.as_nanos().to_le_bytes());
    let place = &digest as *const _ as usize;
    digest.update(place.to_le_bytes());
    digest.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The runtime to simulate with: `PROCERION_SIMULATION_RUNTIME`; the package's runtime for this
/// PC; one beside Studio (`procerion-runtime.exe`, or the newest `procerion-runtime-vX.Y.Z.exe`
/// as in the preview folder); a build in the source tree (`target/release`, `target/debug`).
pub fn find_runtime(package: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PROCERION_SIMULATION_RUNTIME").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    if let Some(path) = package.map(|p| p.join("bin").join("runtime").join(&target).join(RUNTIME)).filter(|p| p.is_file()) {
        return Some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?;
    if let Some(path) = newest_beside(beside) {
        return Some(path);
    }
    for dir in exe.ancestors().skip(1) {
        for profile in ["release", "debug"] {
            let path = dir.join("target").join(profile).join(RUNTIME);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// `procerion-runtime(.exe)` in `dir`, or the newest `procerion-runtime-vX.Y.Z(.exe)`.
fn newest_beside(dir: &Path) -> Option<PathBuf> {
    let plain = dir.join(RUNTIME);
    if plain.is_file() {
        return Some(plain);
    }
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let version = name.strip_prefix("procerion-runtime-v")?.strip_suffix(suffix)?;
            let numbers: Vec<u64> = version.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
            Some((numbers, dir.join(&name)))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

/// The simulation's folder for a project: under the temporary folder, by the project's name.
pub fn folder(project: &str) -> PathBuf {
    let name: String = project
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(60)
        .collect();
    let name = if name.is_empty() { "unsaved".into() } else { name };
    std::env::temp_dir().join("procerion-simulation").join(name)
}

/// The folder's name for a project: its file's name and place, so two projects with one name do
/// not take over each other's program and RETAIN values. An unsaved project has one for as long
/// as Studio runs.
pub fn project_key(file: Option<&Path>) -> String {
    use sha2::{Digest, Sha256};
    match file {
        Some(file) => {
            let place = file.to_string_lossy().to_lowercase();
            let digest = Sha256::digest(place.as_bytes());
            let hash: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
            let name: String = file.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect();
            format!("{name}-{hash}")
        }
        None => format!("unsaved-{}", std::process::id()),
    }
}

/// Removes the folder of this Studio's unsaved project.
pub fn forget_unsaved() {
    let _ = std::fs::remove_dir_all(folder(&project_key(None)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_with_one_name_have_folders_of_their_own() {
        let a = project_key(Some(Path::new("C:/a/Line.procerion")));
        assert!(a.starts_with("Line-"), "{a}");
        assert_ne!(a, project_key(Some(Path::new("C:/b/Line.procerion"))));
        assert_eq!(a, project_key(Some(Path::new("c:/A/line.procerion"))).replace("line", "Line"));
        assert!(project_key(None).starts_with("unsaved-"));
    }

    #[test]
    fn the_newest_runtime_beside_studio_is_found() {
        let base = std::env::temp_dir().join(format!("procerion-simulation-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        struct Dir(PathBuf);
        impl Dir { fn path(&self) -> &Path { &self.0 } }
        impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let dir = Dir(base);
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        for version in ["0.9.0", "0.21.0", "0.3.10", "0.22.0"] {
            std::fs::write(dir.path().join(format!("procerion-runtime-v{version}{suffix}")), b"").unwrap();
        }
        std::fs::write(dir.path().join(format!("procerion-runtime-v0.18.0-linux-arm{suffix}")), b"").unwrap();
        let found = newest_beside(dir.path()).unwrap();
        assert!(found.ends_with(format!("procerion-runtime-v0.22.0{suffix}")), "{found:?}");
        std::fs::write(dir.path().join(RUNTIME), b"").unwrap();
        assert!(newest_beside(dir.path()).unwrap().ends_with(RUNTIME));
    }

    #[test]
    fn folders_and_logins_are_safe() {
        let folder = folder("PFC200 test/../x");
        assert!(folder.ends_with("PFC200_test____x"), "{folder:?}");
        assert!(super::folder("").ends_with("unsaved"));
        let (a, b) = (made_up_password(), made_up_password());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
