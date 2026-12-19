//! Explicit, bounded push dry run. Never sends objects or changes server references.
use super::*;

pub(super) fn validate_branch(branch: &str) -> Result<(), String> {
    if branch.is_empty()
        || branch.len() > 256
        || branch.starts_with(['-', '/'])
        || branch.ends_with(['/', '.'])
        || branch.contains("..")
        || branch.contains("@{")
        || branch
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
        || branch
            .split('/')
            .any(|p| p.is_empty() || p.starts_with('.') || p.ends_with(".lock"))
    {
        return Err(
            "Enter a branch name such as main or feature/demo, without refs/heads/.".into(),
        );
    }
    if branch == "@" || branch.starts_with("refs/") {
        return Err("Use a short branch name, without refs/heads/.".into());
    }
    Ok(())
}

pub(super) fn prepare(
    cmd: &mut Command,
    url: &str,
    id: &str,
    branch: &str,
    dry_run: bool,
) -> Result<(), String> {
    validate_branch(branch)?;
    if !valid_id(id) {
        return Err("A captured local commit is required.".into());
    }
    cmd.args(["-c", "push.followTags=false"]);
    if dry_run {
        cmd.args(["-c", "push.gpgSign=false"]);
    }
    cmd.arg("push");
    if dry_run {
        cmd.args(["--dry-run", "--no-verify"]);
    } else {
        cmd.arg("--verify");
    }
    cmd.args([
        "--porcelain",
        "--no-force",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "--",
        url,
        &format!("{id}:refs/heads/{branch}"),
    ]);
    Ok(())
}

fn outcome(code: i32, stdout: &[u8]) -> Result<&'static str, String> {
    let output = String::from_utf8_lossy(stdout);
    if output.lines().any(|line| line.starts_with("!\t")) {
        return Err("Push check rejected. Fetch and compare the target branch; a non-fast-forward update or server policy may block this push. No server branch was updated.".into());
    }
    if code != 0 {
        return Err("Push check failed. Check saved Git credentials, the target address and repository permissions. No commits were uploaded; server hooks and final acceptance were not tested.".into());
    }
    for line in output.lines() {
        match line.split('\t').next() {
            Some("=") => return Ok("The target already contains this commit."),
            Some("*") => return Ok("A new target branch would be created."),
            Some(" ") => return Ok("The target branch would advance by fast-forward."),
            _ => {}
        }
    }
    Err("Git returned no recognized branch result. Refresh and retry the check; no push was performed.".into())
}

pub(super) fn check(
    path: &Path,
    expected: &Inspection,
    name: &str,
    branch: &str,
) -> Result<String, String> {
    validate_branch(branch)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
        || current.head != expected.head
        || current.branch != expected.branch
    {
        return Err(
            "Repository, local HEAD or remote settings changed. Refresh before checking push."
                .into(),
        );
    }
    let id = current
        .head
        .as_deref()
        .ok_or("Commit the project before checking push.")?;
    let url = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    remote::validate(name, url)?;
    let mut cmd = remote::transport(&current.root);
    prepare(&mut cmd, url, id, branch, true)?;
    let result = run(cmd, Instant::now() + Duration::from_secs(30))
        .map_err(|_| "Push check did not complete within its limits. Check the connection and retry. No push was performed.".to_owned())?;
    let message = outcome(result.code, &result.stdout)?;
    Ok(format!("Push check for {name}/{branch} at {id}: {message} No commits were uploaded and no server branch was updated. This dry run does not validate server hooks or guarantee a later push."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_target_rejects_refspec_injection_and_preserves_unicode() {
        for valid in ["main", "feature/æøå", "demo-1"] {
            assert!(validate_branch(valid).is_ok());
        }
        for bad in [
            "",
            "-main",
            "main:other",
            "refs/heads/main",
            "a..b",
            "a//b",
            "a.lock",
            "a/",
            "a@{1}",
            "a b",
            ".hidden",
            "a\\b",
        ] {
            assert!(validate_branch(bad).is_err(), "{bad}");
        }
        let mut cmd = Command::new("git");
        let id = "a".repeat(40);
        prepare(&mut cmd, "https://host/repo.git", &id, "main", true).unwrap();
        let args: Vec<_> = cmd
            .get_args()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|x| x == "--dry-run"));
        assert!(args.iter().any(|x| x == "--no-verify"));
        assert_eq!(args.last().unwrap(), &format!("{id}:refs/heads/main"));
        assert!(!args
            .iter()
            .any(|x| x == "--force" || x == "--mirror" || x == "--all"));
    }
    #[test]
    #[ignore = "requires installed Git; creates isolated local repositories"]
    fn real_push_dry_run_preserves_server_refs_and_detects_divergence() {
        let root = std::env::temp_dir().join(format!(
            "procerion-push-check-{}-{}",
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
        let call = |directory: &Path, args: &[&str]| {
            let mut cmd = git(directory);
            cmd.args(args);
            run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()
        };
        checked(call(&root, &["init", "--initial-branch=main"])).unwrap();
        checked(call(&root, &["init", "--bare", "server.git"])).unwrap();
        let server = root.join("server.git");
        let url = server.to_str().unwrap();
        let tree = text(checked(call(&root, &["mktree"])).unwrap())
            .unwrap()
            .trim()
            .to_owned();
        let commit = |parent: Option<&str>, message: &str| {
            let mut args = vec![
                "-c",
                "user.name=QA",
                "-c",
                "user.email=qa@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "commit-tree",
                &tree,
                "-m",
                message,
            ];
            if let Some(parent) = parent {
                args.extend(["-p", parent]);
            }
            text(checked(call(&root, &args)).unwrap())
                .unwrap()
                .trim()
                .to_owned()
        };
        let first = commit(None, "Initial");
        let dry = |id: &str| {
            let mut cmd = git(&root);
            prepare(&mut cmd, url, id, "main", true).unwrap();
            run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()
        };
        let result = dry(&first);
        assert!(outcome(result.code, &result.stdout)
            .unwrap()
            .contains("created"));
        assert_ne!(
            call(&server, &["rev-parse", "--verify", "refs/heads/main"]).code,
            0
        );
        checked(call(
            &root,
            &[
                "push",
                "--no-verify",
                url,
                &format!("{first}:refs/heads/main"),
            ],
        ))
        .unwrap();
        let next = commit(Some(&first), "Next");
        let result = dry(&next);
        assert!(outcome(result.code, &result.stdout)
            .unwrap()
            .contains("fast-forward"));
        let server_head = || {
            text(checked(call(&server, &["rev-parse", "refs/heads/main"])).unwrap())
                .unwrap()
                .trim()
                .to_owned()
        };
        assert_eq!(server_head(), first);
        let unrelated = commit(None, "Unrelated");
        let result = dry(&unrelated);
        assert!(outcome(result.code, &result.stdout)
            .unwrap_err()
            .contains("rejected"));
        assert_eq!(server_head(), first);
        std::fs::write(root.join("Uncommitted.st"), "staged source").unwrap();
        checked(call(&root, &["add", "Uncommitted.st"])).unwrap();
        let index_before = checked(call(&root, &["ls-files", "--stage"])).unwrap();
        std::fs::write(root.join("Uncommitted.st"), "unsaved source").unwrap();
        let actual = |id: &str| {
            let mut cmd = git(&root);
            prepare(&mut cmd, url, id, "main", false).unwrap();
            run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()
        };
        let result = actual(&next);
        assert_eq!(
            result.code,
            0,
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(server_head(), next);
        let result = actual(&unrelated);
        assert_ne!(result.code, 0);
        assert!(String::from_utf8_lossy(&result.stdout)
            .lines()
            .any(|line| line.starts_with("!\t")));
        assert_eq!(server_head(), next);
        assert_eq!(
            checked(call(&root, &["ls-files", "--stage"])).unwrap(),
            index_before
        );
        assert_eq!(
            std::fs::read_to_string(root.join("Uncommitted.st")).unwrap(),
            "unsaved source"
        );
        assert_ne!(call(&root, &["rev-parse", "--verify", "HEAD"]).code, 0);
    }
    #[test]
    fn porcelain_results_are_explicit_and_never_forward_server_secrets() {
        assert!(outcome(0, b" \tabc:refs/heads/main\told..new\n")
            .unwrap()
            .contains("fast-forward"));
        assert!(outcome(0, b"*\tabc:refs/heads/main\t[new branch]\n")
            .unwrap()
            .contains("created"));
        assert!(outcome(0, b"=\tabc:refs/heads/main\t[up to date]\n")
            .unwrap()
            .contains("already"));
        let error = outcome(1, b"!\tabc:refs/heads/main\tsecret server text\n").unwrap_err();
        assert!(error.contains("rejected"));
        assert!(!error.contains("secret"));
        assert!(outcome(1, b"secret").is_err());
        assert!(outcome(0, b"unknown").is_err());
    }
}
