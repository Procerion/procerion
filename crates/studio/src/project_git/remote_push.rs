//! Reviewed normal push of one captured commit to one explicit server branch.
use super::*;

fn outcome(code: i32, stdout: &[u8]) -> Result<&'static str, String> {
    let output = String::from_utf8_lossy(stdout);
    if output.lines().any(|line| line.starts_with("!\t")) {
        return Err("Push rejected. Fetch and compare the target branch; history may have diverged or a hook/policy may have rejected it. Force-push is not available here.".into());
    }
    if code == 0 {
        for line in output.lines() {
            match line.split('\t').next() {
                Some("=") => return Ok("Target already contains the captured commit."),
                Some("*") => return Ok("Target branch created."),
                Some(" ") => return Ok("Target branch advanced by fast-forward."),
                _ => {}
            }
        }
    }
    Err("Push completion could not be confirmed. Check saved Git credentials, permissions and hooks, then Fetch and inspect the target before retrying; the server may already have accepted the commit.".into())
}

pub(super) fn push(
    path: &Path,
    expected: &Inspection,
    name: &str,
    branch: &str,
    fetch_after: bool,
) -> Result<String, String> {
    push_check::validate_branch(branch)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.remotes != expected.remotes
        || current.head != expected.head
        || current.branch != expected.branch
    {
        return Err(
            "Repository, local HEAD or remote settings changed. Refresh and review Push again."
                .into(),
        );
    }
    let id = current
        .head
        .as_deref()
        .ok_or("Create a commit before pushing.")?;
    let url = current
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Remote no longer exists. Refresh again.")?;
    remote::validate(name, url)?;
    let mut cmd = remote::transport(&current.root);
    push_check::prepare(&mut cmd, url, id, branch, false)?;
    let result = run(cmd, Instant::now()+Duration::from_secs(30)).map_err(|_| "Push stopped or timed out; its final server status is unknown. Fetch and inspect the target before retrying.".to_owned())?;
    let message = outcome(result.code, &result.stdout)?;
    let pushed = format!("Push to {name}/{branch} for {id}: {message} Unsaved and uncommitted changes were not included; no upstream or deployment settings were changed.");
    // A refresh failure must not turn a confirmed push into a failed push.
    let refresh = fetch_after.then(|| remote::fetch(path, &current, name));
    Ok(completion(&pushed, refresh))
}

fn completion(pushed: &str, refresh: Option<Result<String, String>>) -> String {
    match refresh {
        Some(Ok(message)) => format!("{pushed}\nRemote refresh completed: {message}"),
        Some(Err(error)) => format!("{pushed}\nPush was confirmed, but remote refresh failed: {error} Use Fetch to refresh the branch list; do not repeat the push just to refresh it."),
        None => format!("{pushed}\nRemote history was not refreshed. Use Fetch before comparing with cached branches."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_failure_preserves_confirmed_push_and_distinguishes_stale_history() {
        let pushed = "Push to origin/main confirmed at captured commit";
        let failed = completion(pushed, Some(Err("Network timeout".into())));
        assert!(failed.starts_with(pushed));
        assert!(failed.contains("Push was confirmed, but remote refresh failed"));
        assert!(failed.contains("do not repeat the push"));
        assert!(!failed.contains("Remote refresh completed"));
        assert!(completion(pushed, None).contains("not refreshed"));
        assert!(completion(pushed, Some(Ok("1 updated reference".into())))
            .contains("Remote refresh completed: 1 updated reference"));
    }
    #[test]
    fn push_uses_captured_single_destination_and_respects_hooks_without_force() {
        let mut cmd = Command::new("git");
        let id = "a".repeat(40);
        push_check::prepare(
            &mut cmd,
            "https://host/repo.git",
            &id,
            "feature/demo",
            false,
        )
        .unwrap();
        let args: Vec<_> = cmd
            .get_args()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|x| x == "--verify"));
        assert!(args.iter().any(|x| x == "--no-force"));
        assert!(!args.iter().any(|x| [
            "--force",
            "--no-verify",
            "--dry-run",
            "--mirror",
            "--all",
            "--tags",
            "--set-upstream"
        ]
        .contains(&x.as_str())));
        assert_eq!(
            args.last().unwrap(),
            &format!("{id}:refs/heads/feature/demo")
        );
    }
    #[test]
    fn uncertain_push_does_not_claim_failure_or_expose_server_output() {
        assert!(outcome(0, b" \tabc:refs/heads/main\told..new\n")
            .unwrap()
            .contains("fast-forward"));
        assert!(outcome(0, b"*\tabc:refs/heads/main\t[new branch]\n")
            .unwrap()
            .contains("created"));
        assert!(outcome(0, b"=\tabc:refs/heads/main\t[up to date]\n")
            .unwrap()
            .contains("already"));
        let error = outcome(1, b"secret").unwrap_err();
        assert!(error.contains("may already"));
        assert!(!error.contains("secret"));
        assert!(outcome(1, b"!\tabc:refs/heads/main\tsecret\n")
            .unwrap_err()
            .contains("rejected"));
        assert!(outcome(0, b"unknown").is_err());
    }
}
