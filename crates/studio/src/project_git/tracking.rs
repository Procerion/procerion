//! Explicit local branch tracking; never fetches or changes checked-out code.
use super::*;

pub(super) fn read(
    root: &Path,
    branch: &str,
    deadline: Instant,
) -> Result<Option<(String, String)>, String> {
    if branch == "Detached HEAD" {
        return Ok(None);
    }
    let remote = config_value(root, &format!("branch.{branch}.remote"), deadline)?;
    let reference = config_value(root, &format!("branch.{branch}.merge"), deadline)?;
    Ok((!remote.is_empty() || !reference.is_empty()).then_some((remote, reference)))
}

pub(super) fn default_target(info: &Inspection, remote: &str) -> String {
    if let Some((name, reference)) = &info.upstream {
        if name == remote {
            if let Some(branch) = reference.strip_prefix("refs/heads/") {
                if push_check::validate_branch(branch).is_ok() {
                    return branch.to_owned();
                }
            }
        }
    }
    if info.branch == "Detached HEAD" {
        String::new()
    } else {
        info.branch.clone()
    }
}

pub(super) fn set(path: &Path, expected: &Inspection, target: &str) -> Result<String, String> {
    let (name, branch) = target
        .split_once('/')
        .ok_or("Select a fetched remote branch.")?;
    remote::validate(name, "https://placeholder.invalid/repo.git")?;
    push_check::validate_branch(branch)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.branch != expected.branch
        || current.head != expected.head
        || current.remotes != expected.remotes
        || current.upstream != expected.upstream
    {
        return Err(
            "Repository, branch or tracking settings changed. Refresh and review tracking again."
                .into(),
        );
    }
    push_check::validate_branch(&current.branch)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    if current_branch(&current.root, deadline)? != format!("refs/heads/{}", current.branch) {
        return Err("A normal local branch is required. Refresh and review tracking again.".into());
    }
    let expected_id = expected
        .remote_branches
        .as_ref()
        .ok()
        .and_then(|bs| bs.iter().find(|b| b.name == target))
        .map(|b| &b.id);
    let current_id = current
        .remote_branches
        .as_ref()
        .ok()
        .and_then(|bs| bs.iter().find(|b| b.name == target))
        .map(|b| &b.id);
    if expected_id.is_none()
        || expected_id != current_id
        || !current.remotes.iter().any(|(n, _)| n == name)
    {
        return Err(
            "Selected remote branch is missing or changed. Refresh and select it again.".into(),
        );
    }
    // Git resolves upstream ownership from fetch refspecs. Restrict this UI to
    // its standard mapping instead of guessing with custom or multiple mappings.
    let mut cmd = git(&current.root);
    cmd.args([
        "config",
        "--null",
        "--get-all",
        &format!("remote.{name}.fetch"),
    ]);
    let output = run(cmd, deadline)?;
    if output.code != 0
        || output.stdout != format!("+refs/heads/*:refs/remotes/{name}/*\0").as_bytes()
    {
        return Err(
            "This remote uses a custom fetch mapping. Configure its upstream using external Git."
                .into(),
        );
    }
    let mut cmd = git(&current.root);
    cmd.args([
        "branch",
        &format!("--set-upstream-to=refs/remotes/{target}"),
        "--",
        &current.branch,
    ]);
    if run(cmd, deadline)?.code != 0 {
        return Err(
            "Could not set tracking. Refresh and check local Git configuration permissions.".into(),
        );
    }
    let actual = read(&current.root, &current.branch, deadline)?;
    if actual != Some((name.to_owned(), format!("refs/heads/{branch}"))) {
        return Err(
            "Tracking configuration could not be confirmed. Refresh before continuing.".into(),
        );
    }
    Ok(format!("Local branch '{}' now tracks '{target}'. No checkout, merge, network operation or deployment was performed.",current.branch))
}
