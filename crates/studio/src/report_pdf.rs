//! Optional headless system-browser PDF export. The GUI never waits for the renderer.
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
#[derive(Default)]
pub(super) struct Exporter {
    receiver: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
    cancel: Arc<AtomicBool>,
    project: String,
    message: String,
}
impl Drop for Exporter {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Exporter {
    #[cfg(test)]
    pub(super) fn message_for_test(&self) -> &str {
        &self.message
    }
    pub(super) fn busy(&self) -> bool {
        self.receiver.is_some()
    }
    pub(super) fn start(
        &mut self,
        html: String,
        destination: PathBuf,
        project: String,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("A PDF export is already running".into());
        }
        let browsers = browsers();
        if browsers.is_empty() {
            return Err("PDF export requires an installed Microsoft Edge or Google Chrome browser. HTML export remains available.".into());
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("pdf-report".into())
            .spawn(move || {
                let result = render_with_any(&browsers, &html, &destination, &cancel);
                let _ = sender.send(result.map(|()| destination));
            })
            .map_err(|error| format!("Could not start PDF worker: {error}"))?;
        self.project = project;
        self.message.clear();
        self.receiver = Some(receiver);
        self.worker = Some(worker);
        Ok(())
    }
    pub(super) fn show_status(&mut self, ui: &mut egui::Ui) {
        if let Some(receiver) = &self.receiver {
            let result = match receiver.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("PDF worker stopped unexpectedly".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.receiver = None;
                if let Some(worker) = self.worker.take() {
                    let _ = worker.join();
                }
                self.message = match result {
                    Ok(path) => crate::i18n::format("PDF exported for {}: {}", &[&self.project, &path.display().to_string()]),
                    Err(error) => crate::i18n::format("PDF export failed for {}: {}", &[&self.project, &error]),
                };
            }
        }
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::format("Exporting PDF for {}…", &[&self.project.to_string()]));
                if ui.button(crate::i18n::tr("Cancel PDF export")).clicked() {
                    self.cancel.store(true, Ordering::Relaxed);
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        } else if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}
/// Every Edge or Chrome found, Edge first.
fn browsers() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for variable in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(variable) {
            let base = PathBuf::from(base);
            paths.push(base.join("Microsoft/Edge/Application/msedge.exe"));
            paths.push(base.join("Google/Chrome/Application/chrome.exe"));
            // Windows also keeps Edge per version, and after an update sometimes only there.
            paths.extend(edge_versions(&base.join("Microsoft/Edge/Application")));
            paths.extend(edge_versions(&base.join("Microsoft/EdgeCore")));
        }
    }
    paths.extend(
        [
            "/usr/bin/microsoft-edge",
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ]
        .map(PathBuf::from),
    );
    let mut found: Vec<PathBuf> = Vec::new();
    for path in paths.into_iter().filter(|path| path.is_file()) {
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}
/// Edge in the version folders below `folder`, the newest first.
fn edge_versions(folder: &Path) -> Vec<PathBuf> {
    let mut versions: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version = name.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?;
            Some((version, entry.path().join("msedge.exe")))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().map(|(_, path)| path).collect()
}
/// Renders with the first browser that gives a PDF; the errors of all when none does. Each
/// browser gets a second try, since Edge now and then exits without writing (an update or a
/// profile it waits for).
fn render_with_any(
    browsers: &[PathBuf],
    html: &str,
    destination: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for browser in browsers {
        for _ in 0..2 {
            match render(browser, html, destination, cancel) {
                Ok(()) => return Ok(()),
                Err(error) if error == "Cancelled" => return Err(error),
                Err(error) => {
                    let name = browser.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let error = format!("{name}: {error}");
                    if !errors.contains(&error) {
                        errors.push(error);
                    }
                }
            }
        }
    }
    Err(errors.join("; "))
}
/// The last lines the browser wrote that say something, for the error message.
fn renderer_log(workspace: &Path) -> String {
    let text = std::fs::read_to_string(workspace.join("renderer.log")).unwrap_or_default();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.contains("DevTools listening"))
        .collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" | ");
    tail.chars().take(400).collect()
}
fn nonce() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}
struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("procerion-report-pdf-{}", nonce()));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("procerion-report-pdf-"))
        {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
fn file_url(path: &Path) -> String {
    let value = path.to_string_lossy().replace('\\', "/");
    let mut url = if value.starts_with('/') {
        "file://".to_owned()
    } else {
        "file:///".to_owned()
    };
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}
fn command(browser: &Path, workspace: &Path) -> Command {
    let mut command = Command::new(browser);
    command
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-first-run",
            "--disable-background-networking",
            "--disable-extensions",
            "--disable-sync",
            "--disable-crash-reporter",
            "--no-pdf-header-footer",
        ])
        .arg(format!(
            "--user-data-dir={}",
            workspace.join("profile").display()
        ))
        .arg(format!(
            "--print-to-pdf={}",
            workspace.join("report.pdf").display()
        ))
        .arg(file_url(&workspace.join("report.html")))
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    match std::fs::File::create(workspace.join("renderer.log")) {
        Ok(log) => command.stderr(log),
        Err(_) => command.stderr(Stdio::null()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}
fn stop(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}
fn render(
    browser: &Path,
    html: &str,
    destination: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let workspace = Workspace::new()?;
    std::fs::write(workspace.0.join("report.html"), html).map_err(|e| e.to_string())?;
    let mut child = command(browser, &workspace.0)
        .spawn()
        .map_err(|e| format!("Could not start PDF renderer: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let log = renderer_log(&workspace.0);
                    return Err(format!("PDF renderer exited with {status} {log}").trim_end().to_owned());
                }
                break;
            }
            Ok(None) => {}
            Err(error) => {
                stop(&mut child);
                return Err(error.to_string());
            }
        }
        if cancel.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(90) {
            stop(&mut child);
            return Err(if cancel.load(Ordering::Relaxed) {
                "Cancelled"
            } else {
                "PDF export timed out after 90 seconds"
            }
            .into());
        }
        std::thread::sleep(Duration::from_millis(75));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    // The file can come a moment after the browser's main process has gone.
    let pdf = workspace.0.join("report.pdf");
    let waited = Instant::now();
    let size = loop {
        match std::fs::metadata(&pdf) {
            Ok(meta) if meta.len() > 0 => break meta.len(),
            _ if waited.elapsed() < Duration::from_secs(5) && !cancel.load(Ordering::Relaxed) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(_) => return Err("PDF renderer produced an empty file".into()),
            Err(_) => {
                let log = renderer_log(&workspace.0);
                return Err(if log.is_empty() {
                    "the browser ended without writing the PDF".to_owned()
                } else {
                    format!("the browser ended without writing the PDF ({log})")
                });
            }
        }
    };
    if size > 64 * 1024 * 1024 {
        return Err("PDF exceeds the 64 MiB export limit".into());
    }
    let bytes = std::fs::read(pdf).map_err(|e| e.to_string())?;
    publish(destination, &bytes)
}
fn publish(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if !bytes.starts_with(b"%PDF-")
        || !bytes[bytes.len().saturating_sub(1024)..]
            .windows(5)
            .any(|part| part == b"%%EOF")
    {
        return Err("Renderer output is not a complete PDF".into());
    }
    let staged = destination.with_file_name(format!(".procerion-report-{}.tmp", nonce()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        std::fs::rename(&staged, destination).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(staged);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_is_found_in_its_version_folders_newest_first() {
        let workspace = Workspace::new().unwrap();
        for name in ["99.0.1.2", "159.0.4402.78", "Installer"] {
            std::fs::create_dir(workspace.0.join(name)).unwrap();
        }
        let found = edge_versions(&workspace.0);
        assert_eq!(found, ["159.0.4402.78", "99.0.1.2"].map(|name| workspace.0.join(name).join("msedge.exe")));
        assert!(edge_versions(&workspace.0.join("missing")).is_empty());
    }
    #[test]
    fn pre_cancelled_jobs_do_not_start_a_browser_or_write_a_destination() {
        let workspace = Workspace::new().unwrap();
        let destination = workspace.0.join("cancelled.pdf");
        assert_eq!(
            render(
                Path::new("missing-browser"),
                "<html></html>",
                &destination,
                &AtomicBool::new(true)
            )
            .unwrap_err(),
            "Cancelled"
        );
        assert!(!destination.exists());
    }
    #[test]
    fn file_urls_encode_unicode_spaces_and_fragment_markers() {
        assert_eq!(
            file_url(Path::new("/tmp/æ report#1.html")),
            "file:///tmp/%C3%A6%20report%231.html"
        );
    }
    #[test]
    fn renderer_uses_an_isolated_profile_and_no_shell() {
        let command = command(Path::new("browser"), Path::new("workspace"));
        let args: Vec<_> = command
            .get_args()
            .map(|value| value.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"--headless=new".into()));
        assert!(args.contains(&"--no-pdf-header-footer".into()));
        assert!(args.iter().any(|arg| arg.starts_with("--user-data-dir=")));
        assert!(!args.iter().any(|arg| arg == "--no-sandbox"));
    }
    #[test]
    fn invalid_pdf_does_not_replace_an_existing_destination() {
        let workspace = Workspace::new().unwrap();
        let path = workspace.0.join("existing.pdf");
        std::fs::write(&path, "existing").unwrap();
        assert!(publish(&path, b"not a PDF").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "existing");
        let bytes = b"%PDF-1.4\nexample\n%%EOF\n";
        publish(&path, bytes).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
    #[test]
    #[ignore = "requires an installed Edge/Chrome renderer and PROCERION_PDF_TEST_HTML/OUTPUT"]
    fn real_browser_exports_the_report_without_a_visible_window() {
        let html =
            std::fs::read_to_string(std::env::var_os("PROCERION_PDF_TEST_HTML").unwrap()).unwrap();
        let destination = PathBuf::from(std::env::var_os("PROCERION_PDF_TEST_OUTPUT").unwrap());
        let mut exporter = Exporter::default();
        exporter
            .start(html, destination.clone(), "PDF frame test".into())
            .unwrap();
        let context = egui::Context::default();
        let started = Instant::now();
        let mut frames = 0;
        while exporter.busy() {
            let _ = procerion_ui::preview::run(&context, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| exporter.show_status(ui));
            });
            frames += 1;
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "PDF UI did not finish"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(frames >= 2, "Expected multiple responsive UI frames");
        assert!(
            exporter.message.starts_with("PDF exported"),
            "{}",
            exporter.message
        );
        assert!(std::fs::metadata(destination).unwrap().len() > 1000);
    }
}
