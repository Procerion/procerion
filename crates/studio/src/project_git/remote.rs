//! Explicit local remote configuration; no transport is started here.
use super::*;
type CheckKey = (PathBuf, String, String);
struct CheckResult {
    result: Result<String, String>,
    checked: Instant,
}
#[derive(Default)]
pub(super) struct Checks {
    pending: Option<CheckKey>,
    results: std::collections::BTreeMap<CheckKey, CheckResult>,
}
impl Checks {
    pub(super) fn begin(&mut self, root: &Path, name: &str, url: &str) {
        self.pending = Some((root.to_owned(), name.to_owned(), url.to_owned()));
    }
    pub(super) fn cancel_pending(&mut self) {
        self.pending = None;
    }
    pub(super) fn finish(&mut self, result: &Result<String, String>) {
        if let Some(key) = self.pending.take() {
            self.results.insert(
                key,
                CheckResult {
                    result: result.clone(),
                    checked: Instant::now(),
                },
            );
        }
    }
    pub(super) fn sync(&mut self, root: &Path, remotes: &[(String, String)]) {
        self.results.retain(|(r, name, url), _| {
            r == root && remotes.iter().any(|(n, u)| n == name && u == url)
        });
    }
    pub(super) fn show(&self, ui: &mut egui::Ui, root: &Path, name: &str, url: &str) {
        let key = (root.to_owned(), name.to_owned(), url.to_owned());
        if self.pending.as_ref() == Some(&key) {
            ui.spinner();
            ui.label(crate::i18n::tr("Testing connection…"));
        } else if let Some(check) = self.results.get(&key) {
            let seconds = check.checked.elapsed().as_secs();
            let age = if seconds < 60 {
                format!("{seconds}s ago")
            } else {
                format!("{}m ago", seconds / 60)
            };
            let (label, color, details) = match &check.result {
                Ok(message) => ("Last test: readable", crate::theme::success(), message),
                Err(message) => ("Last test: failed", crate::theme::error(), message),
            };
            ui.colored_label(color, format!("{label} · {age}"))
                .on_hover_text(crate::i18n::format("{}\nThis is a previous test result, not continuous monitoring.", &[&details.to_string()]));
        } else {
            ui.weak(crate::i18n::tr("Not tested"));
        }
    }
}
pub(super) fn validate(name: &str, url: &str) -> Result<(), String> {
    let name = name.trim();
    let url = url.trim();
    if name.is_empty()
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err("Use a remote name containing letters, numbers, - or _.".into());
    }
    if url.is_empty()
        || url.len() > 2048
        || url.chars().any(char::is_whitespace)
        || url.chars().any(char::is_control)
        || url.contains(['?', '#', '\\'])
    {
        return Err(
            "Enter a repository URL without whitespace, query parameters or credentials.".into(),
        );
    }
    if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    {
        let (host, path) = rest
            .split_once('/')
            .ok_or("Include the repository path in the URL.")?;
        if host.is_empty() || host.contains('@') || path.is_empty() {
            return Err("Use a host and repository path without embedded credentials.".into());
        }
    } else if let Some(rest) = url.strip_prefix("ssh://") {
        let (authority, path) = rest
            .split_once('/')
            .ok_or("Include the SSH repository path.")?;
        if authority.is_empty()
            || path.is_empty()
            || authority.split('@').count() > 2
            || authority.split('@').next().is_some_and(|s| s.contains(':'))
                && authority.contains('@')
        {
            return Err("Invalid SSH address; use an SSH username without a password.".into());
        }
    } else {
        let (host, path) = url
            .split_once(':')
            .ok_or("Use HTTPS, HTTP, ssh:// or user@host:path.")?;
        let (user, server) = host
            .split_once('@')
            .ok_or("Use user@host:path for an SSH address.")?;
        if user.is_empty()
            || server.is_empty()
            || server.contains('@')
            || path.is_empty()
            || host.contains('/')
        {
            return Err("Invalid SSH repository address.".into());
        }
    }
    Ok(())
}
pub(super) fn display(url: &str) -> String {
    // Existing repositories may already contain secrets. Never display those verbatim.
    let clean = url.split(['?', '#']).next().unwrap_or("");
    if let Some((scheme, rest)) = clean.split_once("://") {
        if let Some((authority, path)) = rest.split_once('/') {
            if let Some((_, host)) = authority.rsplit_once('@') {
                return format!("{scheme}://[user]@{host}/{path}");
            }
        }
    }
    clean.to_owned()
}
pub(super) fn read(root: &Path, deadline: Instant) -> Result<Vec<(String, String)>, String> {
    let mut cmd = git(root);
    cmd.args(["remote"]);
    let names = text(checked(run(cmd, deadline)?)?)?;
    if names.lines().count() > 64 {
        return Err("Remote overview supports up to 64 remotes.".into());
    }
    names
        .lines()
        .map(|name| {
            let url = config_value(root, &format!("remote.{name}.url"), deadline)?;
            Ok((name.to_owned(), url))
        })
        .collect()
}
pub(super) fn add(
    path: &Path,
    expected: &Inspection,
    name: &str,
    url: &str,
) -> Result<String, String> {
    validate(name, url)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
    {
        return Err(
            "Repository or remote settings changed. Refresh before adding a remote.".into(),
        );
    }
    if current.remotes.iter().any(|(n, _)| n == name.trim()) {
        return Err("This remote name already exists; existing remotes were preserved.".into());
    }
    let mut cmd = git(&current.root);
    cmd.args(["remote", "add", name.trim(), url.trim()]);
    // Git's failure output can include URLs; do not forward it to the UI.
    let result = run(cmd, Instant::now() + Duration::from_secs(10))?;
    if result.code != 0 {
        return Err(
            "Could not add remote. Refresh and check repository configuration and write access."
                .into(),
        );
    }
    Ok(format!(
        "Remote '{}' added locally. No network operation was performed.",
        name.trim()
    ))
}
pub(super) fn replace_url(
    path: &Path,
    expected: &Inspection,
    name: &str,
    url: &str,
) -> Result<String, String> {
    validate(name, url)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
    {
        return Err(
            "Repository or remote settings changed. Refresh before changing the URL.".into(),
        );
    }
    let old = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    if old == url.trim() {
        return Err("Enter a different repository URL.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let values = |key: &str, local: bool| -> Result<Vec<String>, String> {
        let mut cmd = git(&current.root);
        cmd.arg("config");
        if local {
            cmd.arg("--local");
        }
        cmd.args(["--null", "--get-all", key]);
        let result = run(cmd, deadline)?;
        if result.code == 1 {
            return Ok(Vec::new());
        }
        let bytes = checked(result)?;
        bytes
            .split(|b| *b == 0)
            .filter(|v| !v.is_empty())
            .map(|v| text(v.to_vec()))
            .collect()
    };
    let key = format!("remote.{name}.url");
    if values(&key, true)? != vec![old.clone()] || values(&key, false)? != vec![old.clone()] {
        return Err("This remote uses multiple or inherited URLs. Edit that configuration using external Git.".into());
    }
    if !values(&format!("remote.{name}.pushurl"), false)?.is_empty() {
        return Err(
            "This remote has a separate push URL. Edit that configuration using external Git."
                .into(),
        );
    }
    let mut cmd = git(&current.root);
    cmd.args([
        "config",
        "--local",
        "--fixed-value",
        "--replace-all",
        &key,
        url.trim(),
        old,
    ]);
    let result = run(cmd, deadline)?;
    if result.code != 0 {
        return Err("Could not change remote URL. Refresh and check repository configuration and write access.".into());
    }
    Ok(format!(
        "Remote '{name}' URL changed locally. No network operation was performed."
    ))
}
pub(super) fn remove_connection(
    path: &Path,
    expected: &Inspection,
    name: &str,
) -> Result<String, String> {
    // Validate the section name before using it in a Git config key.
    validate(name, "https://placeholder.invalid/repository.git")?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
    {
        return Err(
            "Repository or remote settings changed. Refresh before removing the connection.".into(),
        );
    }
    let url = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let key = format!("remote.{name}.url");
    for local in [true, false] {
        let mut cmd = git(&current.root);
        cmd.arg("config");
        if local {
            cmd.arg("--local");
        }
        cmd.args(["--null", "--get-all", &key]);
        let result = run(cmd, deadline)?;
        if result.code != 0 || result.stdout != format!("{url}\0").as_bytes() {
            return Err("This connection uses inherited or multiple URLs. Remove that configuration using external Git.".into());
        }
    }
    let mut cmd = git(&current.root);
    cmd.args([
        "config",
        "--local",
        "--remove-section",
        &format!("remote.{name}"),
    ]);
    if run(cmd, deadline)?.code != 0 {
        return Err("Could not remove local connection settings. Refresh and check configuration write access.".into());
    }
    Ok(format!("Remote '{name}' connection removed locally. History, local branches and cached remote references were retained. No server operation was performed."))
}
fn connection_error(stderr: &[u8]) -> &'static str {
    let error = String::from_utf8_lossy(stderr).to_lowercase();
    if [
        "authentication",
        "credentials",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "interactivity",
        "cannot prompt",
        "permission denied",
        "401",
        "403",
        "access denied",
    ]
    .iter()
    .any(|s| error.contains(s))
    {
        "Authentication or read access failed. Check your saved Git credentials and repository permissions."
    } else if error.contains("host key verification") {
        "SSH host identity is not trusted. Verify the server host key using your Git/SSH tools first."
    } else if error.contains("resolve host") || error.contains("resolve hostname") {
        "Could not find the Git server. Check the hostname, network and DNS."
    } else if error.contains("timed out") || error.contains("timeout") {
        "The Git server did not respond in time. Check the network and retry."
    } else if error.contains("not found") || error.contains("404") {
        "Repository was not found or is not visible to the current account. Check the URL and read access."
    } else {
        "Could not read the remote repository. Check its address, network and saved Git credentials."
    }
}
pub(super) fn transport(root: &Path) -> Command {
    let mut cmd = git(root);
    cmd.env("GCM_INTERACTIVE", "never").env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=5 -o ConnectionAttempts=1 -o StrictHostKeyChecking=yes")
        .args(["-c", "credential.interactive=false", "-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=8", "-c", "protocol.allow=never", "-c", "protocol.http.allow=always", "-c", "protocol.https.allow=always", "-c", "protocol.ssh.allow=always"]);
    cmd
}
fn remote_refs(
    root: &Path,
    name: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut cmd = git(root);
    cmd.args([
        "for-each-ref",
        "--format=%(refname)%09%(objectname)",
        &format!("refs/remotes/{name}/"),
    ]);
    let output = text(checked(run(
        cmd,
        Instant::now() + Duration::from_secs(10),
    )?)?)?;
    if output.lines().count() > 4096 {
        return Err("Remote overview supports up to 4096 references.".into());
    }
    output
        .lines()
        .map(|line| {
            let (reference, id) = line
                .split_once('\t')
                .ok_or("Unexpected remote reference output")?;
            if !valid_id(id) {
                return Err("Invalid remote reference identity".into());
            }
            Ok((reference.to_owned(), id.to_owned()))
        })
        .collect()
}
pub(super) fn fetch(path: &Path, expected: &Inspection, name: &str) -> Result<String, String> {
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
    {
        return Err("Repository or remote settings changed. Refresh before fetching.".into());
    }
    let url = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    validate(name, url)?;
    let before = remote_refs(&current.root, name)?;
    let mut cmd = transport(&current.root);
    let refspec = format!("+refs/heads/*:refs/remotes/{name}/*");
    cmd.args([
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "-c",
        "fetch.writeCommitGraph=false",
        "fetch",
        "--atomic",
        "--quiet",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-prune",
        "--no-write-fetch-head",
        "--no-auto-maintenance",
        "--",
        url,
        &refspec,
    ]);
    let result = run(cmd, Instant::now() + Duration::from_secs(30)).map_err(|error| {
        if error.contains("timed out") {
            "Fetch timed out. Refresh status before retrying.".to_owned()
        } else {
            "Fetch did not complete. Refresh status and check that Git is available.".to_owned()
        }
    })?;
    if result.code != 0 {
        return Err(format!(
            "Fetch did not complete. {} Refresh status before retrying.",
            connection_error(&result.stderr)
        ));
    }
    let after = remote_refs(&current.root, name)?;
    let added = after
        .keys()
        .filter(|key| !before.contains_key(*key))
        .count();
    let updated = after
        .iter()
        .filter(|(key, id)| before.get(*key).is_some_and(|old| old != *id))
        .count();
    let latest = inspect(path)?;
    let concurrent = latest.as_ref().is_none_or(|latest| {
        latest.head != current.head
            || latest.index_entry != current.index_entry
            || latest.file_sha256 != current.file_sha256
            || latest.remotes != current.remotes
    });
    Ok(format!("Fetch from '{name}' completed: {added} added, {updated} updated remote references. No merge, checkout or push was performed.{}", if concurrent { " Local project or configuration changed during fetch; review refreshed status before continuing." } else { " Local project file, HEAD and staging are unchanged." }))
}
pub(super) fn probe(path: &Path, expected: &Inspection, name: &str) -> Result<String, String> {
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
    {
        return Err(
            "Repository or remote settings changed. Refresh before testing the connection.".into(),
        );
    }
    let url = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    validate(name, url)?;
    let mut cmd = transport(&current.root);
    cmd.args(["ls-remote", "--symref", "--exit-code", "--", url, "HEAD"]);
    let result = run(cmd, Instant::now() + Duration::from_secs(10)).map_err(|error| {
        if error.contains("timed out") {
            "Connection test timed out. Check the network and retry.".to_owned()
        } else {
            "Could not complete the connection test. Check that Git is installed and retry."
                .to_owned()
        }
    })?;
    if result.code != 0 && result.code != 2 {
        return Err(connection_error(&result.stderr).into());
    }
    let advertised = result.code == 0;
    Ok(format!("Remote '{name}': connection OK; repository is readable. {} Write access was not tested. No fetch or push was performed.", if advertised { "Default HEAD is advertised." } else { "No default HEAD is advertised; the repository may be empty." }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_records_are_scoped_to_repository_and_url_and_clear_on_configuration_changes() {
        let root = Path::new("repo-a");
        let other = Path::new("repo-b");
        let mut checks = Checks::default();
        checks.begin(root, "origin", "https://host/old.git");
        checks.finish(&Ok("Readable".into()));
        assert_eq!(checks.results.len(), 1);
        assert!(!checks.results.contains_key(&(
            other.to_owned(),
            "origin".into(),
            "https://host/old.git".into()
        )));
        checks.sync(root, &[("origin".into(), "https://host/new.git".into())]);
        assert!(checks.results.is_empty());
        checks.begin(root, "origin", "https://host/new.git");
        checks.finish(&Err("Authentication failed".into()));
        assert!(checks.results.values().next().unwrap().result.is_err());
        checks.begin(root, "origin", "https://host/new.git");
        checks.finish(&Ok("Readable".into()));
        assert_eq!(checks.results.len(), 1);
        assert!(checks.results.values().next().unwrap().result.is_ok());
        checks.sync(other, &[("origin".into(), "https://host/new.git".into())]);
        assert!(checks.results.is_empty());
        checks.begin(root, "origin", "https://host/new.git");
        checks.cancel_pending();
        checks.finish(&Err("Unrelated action failed".into()));
        assert!(checks.results.is_empty());
    }
    #[test]
    fn connection_errors_are_actionable_and_do_not_expose_server_output_or_secrets() {
        for (error, expected) in [
            (
                "fatal Authentication failed for https://user:secret@host/repo",
                "Authentication",
            ),
            ("Could not resolve host: secret.example", "hostname"),
            ("Connection timed out secret", "time"),
            ("repository secret not found", "not found"),
            ("Host key verification failed secret", "host identity"),
        ] {
            let message = connection_error(error.as_bytes());
            assert!(message.contains(expected));
            assert!(!message.contains("secret"));
        }
    }
    #[test]
    fn addresses_are_validated_without_accepting_embedded_secrets_or_options() {
        for url in [
            "https://git.example/team/repo.git",
            "http://git.example.invalid:3000/Procerion/test.git",
            "git@host:team/repo.git",
            "ssh://git@host:22/team/repo.git",
        ] {
            assert!(validate("origin", url).is_ok(), "{url}");
        }
        for url in [
            "https://user:password@host/repo",
            "https://host/repo?token=secret",
            "file:///tmp/repo",
            "ext::command",
            "-x",
            "ssh://user:secret@host/repo",
            "https://host/\nrepo",
        ] {
            assert!(validate("origin", url).is_err(), "{url}");
        }
        assert!(validate("--upload-pack", "https://host/repo").is_err());
        assert_eq!(
            display("https://user:secret@host/repo?token=secret"),
            "https://[user]@host/repo"
        );
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    fn read_http_headers(stream: &mut impl std::io::Read) -> Option<String> {
        let mut request = Vec::new();
        while request.len() < 8192 {
            let mut chunk = [0_u8; 1024];
            let remaining = (8192 - request.len()).min(chunk.len());
            let count = match stream.read(&mut chunk[..remaining]) {
                Ok(0) | Err(_) => return None,
                Ok(count) => count,
            };
            request.extend_from_slice(&chunk[..count]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                return Some(String::from_utf8_lossy(&request).into_owned());
            }
        }
        None
    }
    #[test]
    fn http_mock_reads_fragmented_headers_and_rejects_truncated_requests() {
        struct Fragmented(std::io::Cursor<Vec<u8>>);
        impl std::io::Read for Fragmented {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let length = buffer.len().min(3);
                std::io::Read::read(&mut self.0, &mut buffer[..length])
            }
        }
        let request = b"GET /repo.git/HEAD HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let mut stream = Fragmented(std::io::Cursor::new(request.to_vec()));
        assert_eq!(read_http_headers(&mut stream).unwrap().as_bytes(), request);
        assert!(read_http_headers(&mut std::io::Cursor::new(b"GET /partial")).is_none());
        assert!(read_http_headers(&mut std::io::Cursor::new(vec![b'x'; 8193])).is_none());
    }

    #[test]
    #[ignore = "requires installed Git; writes an isolated temporary repository"]
    fn add_remote_preserves_sources_index_and_existing_remotes() {
        let root = std::env::temp_dir().join(format!(
            "procerion-remote-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let path = root.join("Test.procerion");
        std::fs::write(&path, "schema_version=8\nmain=''\n").unwrap();
        checked(
            run(
                {
                    let mut c = git(&root);
                    c.args(["init", "--initial-branch=main"]);
                    c
                },
                Instant::now() + Duration::from_secs(10),
            )
            .unwrap(),
        )
        .unwrap();
        let initial = inspect(&path).unwrap().unwrap();
        add(
            &path,
            &initial,
            "origin",
            "https://git.example/team/project.git",
        )
        .unwrap();
        let current = inspect(&path).unwrap().unwrap();
        assert_eq!(current.file_sha256, initial.file_sha256);
        assert_eq!(current.index_entry, initial.index_entry);
        assert_eq!(current.head, initial.head);
        assert_eq!(current.remotes.len(), 1);
        assert!(
            add(&path, &initial, "backup", "https://git.example/other.git")
                .unwrap_err()
                .contains("changed")
        );
        assert!(add(&path, &current, "origin", "https://git.example/other.git").is_err());
        add(&path, &current, "backup", "git@host:team/project.git").unwrap();
        let final_info = inspect(&path).unwrap().unwrap();
        assert_eq!(final_info.remotes.len(), 2);
        assert!(final_info.remotes.contains(&(
            "origin".into(),
            "https://git.example/team/project.git".into()
        )));
        assert_eq!(final_info.file_sha256, initial.file_sha256);
        replace_url(
            &path,
            &final_info,
            "origin",
            "https://git.example/new/repository.git",
        )
        .unwrap();
        let edited = inspect(&path).unwrap().unwrap();
        assert_eq!(edited.head, initial.head);
        assert_eq!(edited.index_entry, initial.index_entry);
        assert_eq!(edited.file_sha256, initial.file_sha256);
        assert!(edited
            .remotes
            .contains(&("backup".into(), "git@host:team/project.git".into())));
        assert!(edited.remotes.contains(&(
            "origin".into(),
            "https://git.example/new/repository.git".into()
        )));
        assert!(replace_url(
            &path,
            &final_info,
            "origin",
            "https://git.example/stale.git"
        )
        .unwrap_err()
        .contains("changed"));
        let mut cmd = git(&root);
        cmd.args([
            "config",
            "--local",
            "remote.origin.pushurl",
            "https://git.example/push.git",
        ]);
        checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap();
        assert!(
            replace_url(&path, &edited, "origin", "https://git.example/other.git")
                .unwrap_err()
                .contains("separate push URL")
        );
        assert_eq!(inspect(&path).unwrap().unwrap().remotes, edited.remotes);
        use std::io::Write;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let auth_error = Arc::new(AtomicBool::new(false));
        let served_files = Arc::new(std::sync::Mutex::new(None::<PathBuf>));
        let worker_files = served_files.clone();
        let (worker_stop, worker_auth) = (stop.clone(), auth_error.clone());
        let worker = std::thread::spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        stream
                            .set_write_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let Some(request) = read_http_headers(&mut stream) else {
                            continue;
                        };
                        let (status, body) = if worker_auth.load(Ordering::Relaxed) {
                            ("401 Unauthorized", b"Authentication required".to_vec())
                        } else if let Some(root) = worker_files.lock().unwrap().clone() {
                            let relative = request
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("")
                                .split('?')
                                .next()
                                .unwrap_or("")
                                .strip_prefix("/repo.git/")
                                .unwrap_or("");
                            if !relative.is_empty()
                                && relative.split('/').all(|p| p != ".." && p != ".")
                                && relative
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
                            {
                                match std::fs::read(root.join(relative)) {
                                    Ok(bytes) => ("200 OK", bytes),
                                    Err(_) => ("404 Not Found", Vec::new()),
                                }
                            } else {
                                ("404 Not Found", Vec::new())
                            }
                        } else if request.starts_with("GET /repo.git/HEAD ") {
                            ("200 OK", b"ref: refs/heads/main\n".to_vec())
                        } else {
                            ("200 OK", Vec::new())
                        };
                        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = stream.write_all(&body);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => break,
                }
            }
        });
        struct StopServer(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
        impl Drop for StopServer {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
                if let Some(worker) = self.1.take() {
                    let _ = worker.join();
                }
            }
        }
        let _server = StopServer(stop, Some(worker));
        let url = format!("http://{address}/repo.git");
        let mut cmd = git(&root);
        cmd.args(["config", "--local", "remote.origin.url", &url]);
        checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap();
        let expected = inspect(&path).unwrap().unwrap();
        let result = probe(&path, &expected, "origin").unwrap();
        assert!(result.contains("connection OK"));
        assert!(result.contains("No default HEAD"));
        auth_error.store(true, Ordering::Relaxed);
        let error = probe(&path, &expected, "origin").unwrap_err();
        assert!(
            error.contains("Authentication"),
            "Sanitized connection result: {error}"
        );
        assert!(!error.contains(&url));
        let result = inspect(&path).unwrap().unwrap();
        assert_eq!(result.file_sha256, expected.file_sha256);
        assert_eq!(result.index_entry, expected.index_entry);
        assert_eq!(result.head, expected.head);
        assert_eq!(result.remotes, expected.remotes);
        assert!(!root.join(".git/FETCH_HEAD").exists());
        let command_text = |args: &[&str]| {
            let mut cmd = git(&root);
            cmd.args(args);
            text(checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap())
                .unwrap()
                .trim()
                .to_owned()
        };
        let tree = command_text(&["mktree"]);
        let commit = command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-m",
            "Test snapshot",
        ]);
        command_text(&["update-ref", "refs/heads/main", &commit]);
        command_text(&["update-ref", "refs/remotes/origin/main", &commit]);
        command_text(&["config", "--local", "branch.main.remote", "origin"]);
        command_text(&["config", "--local", "branch.main.merge", "refs/heads/main"]);
        let before_remove = inspect(&path).unwrap().unwrap();
        assert!(remove_connection(&path, &edited, "origin")
            .unwrap_err()
            .contains("changed"));
        remove_connection(&path, &before_remove, "origin").unwrap();
        let removed = inspect(&path).unwrap().unwrap();
        assert_eq!(removed.head, Some(commit.clone()));
        assert_eq!(removed.index_entry, before_remove.index_entry);
        assert_eq!(removed.file_sha256, before_remove.file_sha256);
        assert_eq!(
            removed.remotes,
            vec![("backup".into(), "git@host:team/project.git".into())]
        );
        assert_eq!(
            command_text(&["rev-parse", "refs/remotes/origin/main"]),
            commit
        );
        assert_eq!(
            command_text(&["config", "--local", "branch.main.remote"]),
            "origin"
        );
        assert!(!root.join(".git/FETCH_HEAD").exists());
        command_text(&["init", "--bare", "--initial-branch=main", "server.git"]);
        let remote_tree = command_text(&["--git-dir=server.git", "mktree"]);
        let remote_commit = command_text(&[
            "--git-dir=server.git",
            "-c",
            "user.name=Server QA",
            "-c",
            "user.email=server@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &remote_tree,
            "-m",
            "Remote snapshot",
        ]);
        command_text(&[
            "--git-dir=server.git",
            "update-ref",
            "refs/heads/main",
            &remote_commit,
        ]);
        command_text(&[
            "--git-dir=server.git",
            "update-ref",
            "refs/heads/feature",
            &remote_commit,
        ]);
        command_text(&[
            "--git-dir=server.git",
            "update-ref",
            "refs/tags/server-release",
            &remote_commit,
        ]);
        command_text(&["--git-dir=server.git", "update-server-info"]);
        *served_files.lock().unwrap() = Some(root.join("server.git"));
        auth_error.store(false, Ordering::Relaxed);
        add(&path, &removed, "origin", &url).unwrap();
        // Explicit Studio refspec must override a dangerous configured branch destination.
        command_text(&[
            "config",
            "--local",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ]);
        command_text(&["update-ref", "refs/remotes/origin/stale", &commit]);
        let before_fetch = inspect(&path).unwrap().unwrap();
        let mut cmd = git(&root);
        cmd.args(["cat-file", "-e", &remote_commit]);
        assert_ne!(
            run(cmd, Instant::now() + Duration::from_secs(10))
                .unwrap()
                .code,
            0
        );
        assert!(fetch(&path, &removed, "origin")
            .unwrap_err()
            .contains("changed"));
        let result = fetch(&path, &before_fetch, "origin").unwrap();
        assert!(result.contains("1 added, 1 updated"), "{result}");
        assert_eq!(
            command_text(&["rev-parse", "refs/remotes/origin/main"]),
            remote_commit
        );
        assert_eq!(
            command_text(&["rev-parse", "refs/remotes/origin/feature"]),
            remote_commit
        );
        assert_eq!(
            command_text(&["rev-parse", "refs/remotes/origin/stale"]),
            commit
        );
        let mut cmd = git(&root);
        cmd.args([
            "show-ref",
            "--verify",
            "--quiet",
            "refs/tags/server-release",
        ]);
        assert_ne!(
            run(cmd, Instant::now() + Duration::from_secs(10))
                .unwrap()
                .code,
            0
        );
        let after_fetch = inspect(&path).unwrap().unwrap();
        assert_eq!(after_fetch.head, before_fetch.head);
        assert_eq!(after_fetch.index_entry, before_fetch.index_entry);
        assert_eq!(after_fetch.file_sha256, before_fetch.file_sha256);
        assert_eq!(after_fetch.remotes, before_fetch.remotes);
        assert!(!root.join(".git/FETCH_HEAD").exists());
        assert_eq!(
            update_review::test_fetch_and_review(&path, &after_fetch).unwrap(),
            remote_commit
        );
        command_text(&[
            "--git-dir=server.git",
            "symbolic-ref",
            "HEAD",
            "refs/heads/feature",
        ]);
        command_text(&[
            "--git-dir=server.git",
            "update-ref",
            "-d",
            "refs/heads/main",
        ]);
        command_text(&["--git-dir=server.git", "update-server-info"]);
        let deleted = update_review::test_fetch_and_review(&path, &after_fetch).unwrap_err();
        assert!(deleted.contains("no longer advertised"), "{deleted}");
        assert_eq!(
            command_text(&["rev-parse", "refs/remotes/origin/main"]),
            remote_commit
        );
        assert_eq!(command_text(&["rev-parse", "HEAD"]), commit);
        command_text(&[
            "--git-dir=server.git",
            "update-ref",
            "refs/heads/main",
            &remote_commit,
        ]);
        command_text(&["--git-dir=server.git", "update-server-info"]);
        auth_error.store(true, Ordering::Relaxed);
        assert!(fetch(&path, &after_fetch, "origin")
            .unwrap_err()
            .contains("Authentication"));
        assert_eq!(command_text(&["rev-parse", "HEAD"]), commit);
        #[derive(serde::Serialize)]
        struct ComparisonObject {
            owner: Option<u64>,
            name: String,
            kind: crate::objects::Kind,
            language: crate::objects::Language,
            source: String,
            declarations: String,
            fbd: Option<crate::networks::Document>,
            ladder: Option<crate::ladder::Document>,
        }
        #[derive(serde::Serialize)]
        struct ComparisonProject {
            schema_version: u32,
            main: String,
            objects: Vec<ComparisonObject>,
        }
        let mut project = ComparisonProject {
            schema_version: 8,
            main: "PROGRAM Main\nEND_PROGRAM".into(),
            objects: vec![
                ComparisonObject {
                    owner: None,
                    name: "ControlFBD".into(),
                    kind: crate::objects::Kind::Program,
                    language: crate::objects::Language::Fbd,
                    source: String::new(),
                    declarations: String::new(),
                    fbd: Some(crate::networks::Document::demo()),
                    ladder: None,
                },
                ComparisonObject {
                    owner: None,
                    name: "ControlLD".into(),
                    kind: crate::objects::Kind::Program,
                    language: crate::objects::Language::Ld,
                    source: String::new(),
                    declarations: String::new(),
                    fbd: None,
                    ladder: Some(crate::ladder::Document::default()),
                },
            ],
        };
        std::fs::write(&path, toml::to_string(&project).unwrap()).unwrap();
        command_text(&["add", "--", "Test.procerion"]);
        command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "-c",
            &format!("core.hooksPath={}", root.join("no-hooks").display()),
            "commit",
            "-m",
            "Tracked project",
        ]);
        let tree = command_text(&["write-tree"]);
        let local_head = command_text(&["rev-parse", "HEAD"]);
        let baseline = command_text(&[
            "-c",
            "user.name=Remote QA",
            "-c",
            "user.email=remote@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-p",
            &local_head,
            "-m",
            "Cached project snapshot",
        ]);
        command_text(&["update-ref", "refs/remotes/origin/review", &baseline]);
        command_text(&["update-ref", "refs/remotes/origin/alias", &baseline]);
        project.main = "PROGRAM Main\nVAR Enabled:BOOL; END_VAR\nEND_PROGRAM".into();
        project.objects[0].fbd.as_mut().unwrap().networks[0]
            .graph
            .blocks[0]
            .binding = "ChangedBinding".into();
        project.objects[1].ladder.as_mut().unwrap().rungs[0].branches[0].contacts[0]
            .normally_closed = true;
        std::fs::write(&path, toml::to_string(&project).unwrap()).unwrap();
        let captured = inspect(&path).unwrap().unwrap();
        assert!(!captured.history.iter().any(|c| c.id == baseline));
        let branch = captured
            .remote_branches
            .as_ref()
            .unwrap()
            .iter()
            .find(|b| b.name == "origin/review")
            .unwrap()
            .clone();
        command_text(&["update-ref", "refs/remotes/origin/review", &local_head]);
        let mut diff = compare_cached_branch(&path, &captured, &branch).unwrap();
        enrich_sources(&path, &captured, None, &mut diff).unwrap();
        assert_eq!(diff.base, baseline);
        let relation = diff.branch_status.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(
            (relation.ahead, relation.behind, relation.common_ancestor),
            (0, 1, true)
        );
        assert!(diff.description.contains("'origin/review'"));
        assert!(diff
            .description
            .contains("Before = remote snapshot; After = local file"));
        assert!(!diff.sources.as_ref().unwrap().as_ref().unwrap().is_empty());
        assert_eq!(diff.diagrams.as_ref().unwrap().as_ref().unwrap().len(), 2);
        let (local_commits, remote_commits) = relation.commits.as_ref().unwrap();
        assert!(local_commits.is_empty());
        assert_eq!(remote_commits.len(), 1);
        assert_eq!(remote_commits[0].id, baseline);
        assert_eq!(remote_commits[0].subject, "Cached project snapshot");
        let after_compare = inspect(&path).unwrap().unwrap();
        assert_eq!(after_compare.head, captured.head);
        assert_eq!(after_compare.index_entry, captured.index_entry);
        assert_eq!(after_compare.file_sha256, captured.file_sha256);
        // Commit the changed ST/FBD/LD snapshot without moving local HEAD.
        command_text(&["add", "--", "Test.procerion"]);
        std::fs::write(
            root.join("AddedLogic.st"),
            "FUNCTION AddedLogic : BOOL\nAddedLogic := TRUE;\nEND_FUNCTION",
        )
        .unwrap();
        std::fs::write(
            root.join("Other.procerion"),
            toml::to_string(&project).unwrap(),
        )
        .unwrap();
        command_text(&["add", "--", "AddedLogic.st", "Other.procerion"]);
        let incoming_tree = command_text(&["write-tree"]);
        command_text(&["read-tree", &local_head]);
        let incoming = command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &incoming_tree,
            "-p",
            &local_head,
            "-m",
            "Incoming ST FBD LD",
        ]);
        command_text(&["update-ref", "refs/remotes/origin/incoming", &incoming]);
        command_text(&[
            "config",
            "--local",
            "branch.main.merge",
            "refs/heads/incoming",
        ]);
        std::fs::remove_file(root.join("AddedLogic.st")).unwrap();
        std::fs::remove_file(root.join("Other.procerion")).unwrap();
        let reviewed = inspect(&path).unwrap().unwrap();
        // Working-tree edits and later ref movement must not contaminate either side.
        let mut saved = std::fs::read_to_string(&path).unwrap();
        saved.push_str("\n# Working tree only\n");
        std::fs::write(&path, &saved).unwrap();
        let working_hash = hash(&path).unwrap();
        command_text(&["update-ref", "refs/remotes/origin/incoming", &local_head]);
        let incoming_diff = incoming_compare::compare(&path, &reviewed, &incoming).unwrap();
        assert_eq!(incoming_diff.base, local_head);
        assert!(incoming_diff.description.contains("Before = local commit"));
        assert!(incoming_diff
            .description
            .contains("After = incoming commit"));
        assert!(!incoming_diff.patch.contains("Working tree only"));
        assert!(incoming_diff.patch.contains("+main ="));
        let incoming_sources = incoming_diff.sources.as_ref().unwrap().as_ref().unwrap();
        assert!(incoming_sources.iter().any(|change| {
            let (before, after) = change.texts();
            !before.contains("Enabled") && after.contains("Enabled")
        }));
        assert_eq!(
            incoming_diff
                .diagrams
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .len(),
            2
        );
        let added =
            incoming_compare::compare_file(&path, &reviewed, &incoming, Path::new("AddedLogic.st"))
                .unwrap();
        assert!(added.patch.contains("+FUNCTION AddedLogic"));
        assert!(added.sources.is_none());
        assert!(added
            .baseline_label
            .as_ref()
            .unwrap()
            .contains("AddedLogic.st"));
        let other = incoming_compare::compare_file(
            &path,
            &reviewed,
            &incoming,
            Path::new("Other.procerion"),
        )
        .unwrap();
        assert!(!other.sources.as_ref().unwrap().as_ref().unwrap().is_empty());
        // A wholly added project includes both demo FBD networks and its LD rung.
        assert_eq!(other.diagrams.as_ref().unwrap().as_ref().unwrap().len(), 3);
        assert!(!root.join("AddedLogic.st").exists());
        assert!(!root.join("Other.procerion").exists());
        let after_incoming = inspect(&path).unwrap().unwrap();
        assert_eq!(after_incoming.head, reviewed.head);
        assert_eq!(after_incoming.index_entry, reviewed.index_entry);
        assert_eq!(after_incoming.file_sha256, working_hash);
        command_text(&["config", "--local", "branch.main.merge", "refs/heads/main"]);
        assert!(incoming_compare::compare(&path, &reviewed, &incoming)
            .unwrap_err()
            .contains("tracking changed"));
        let ahead_commit = command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-p",
            &baseline,
            "-m",
            "Ahead test",
        ]);
        let relation = branch_status::read(&root, &ahead_commit, &baseline).unwrap();
        assert_eq!(
            (relation.ahead, relation.behind, relation.common_ancestor),
            (1, 0, true)
        );
        let relation = branch_status::read(&root, &local_head, &local_head).unwrap();
        assert_eq!((relation.ahead, relation.behind), (0, 0));
        let divergent = command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-p",
            &local_head,
            "-m",
            "Divergent test",
        ]);
        let relation = branch_status::read(&root, &divergent, &baseline).unwrap();
        assert_eq!(
            (relation.ahead, relation.behind, relation.common_ancestor),
            (1, 1, true)
        );
        let (local_commits, remote_commits) = relation.commits.as_ref().unwrap();
        assert_eq!(local_commits.len(), 1);
        assert_eq!(local_commits[0].id, divergent);
        assert_eq!(remote_commits.len(), 1);
        assert_eq!(remote_commits[0].id, baseline);
        let unrelated = command_text(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-m",
            "Unrelated test",
        ]);
        assert!(
            !branch_status::read(&root, &unrelated, &baseline)
                .unwrap()
                .common_ancestor
        );
        let before_tracking = inspect(&path).unwrap().unwrap();
        assert!(tracking::set(&path, &before_tracking, "origin/review")
            .unwrap_err()
            .contains("custom fetch mapping"));
        command_text(&[
            "config",
            "--local",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ]);
        tracking::set(&path, &before_tracking, "origin/review").unwrap();
        let after_tracking = inspect(&path).unwrap().unwrap();
        assert_eq!(
            after_tracking.upstream,
            Some(("origin".into(), "refs/heads/review".into()))
        );
        assert_eq!(
            tracking::default_target(&after_tracking, "origin"),
            "review"
        );
        assert_eq!(tracking::default_target(&after_tracking, "backup"), "main");
        assert_eq!(after_tracking.head, before_tracking.head);
        assert_eq!(after_tracking.index_entry, before_tracking.index_entry);
        assert_eq!(after_tracking.file_sha256, before_tracking.file_sha256);
        assert!(tracking::set(&path, &before_tracking, "origin/review")
            .unwrap_err()
            .contains("changed"));
        assert!(tracking::set(&path, &after_tracking, "origin/missing")
            .unwrap_err()
            .contains("missing"));
        assert_eq!(command_text(&["rev-parse", "HEAD"]), local_head);
    }
}
