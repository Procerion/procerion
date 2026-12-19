//! Compare two immutable project snapshots in local -> incoming direction.
use super::*;

pub(super) fn project_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("procerion"))
}
fn valid_path(path: &Path) -> bool {
    // A colon is a drive (C:/…) on Windows and is not in a file name there, so it is refused on
    // every system: the repository is shared between them.
    !path.as_os_str().is_empty()
        && !path.to_string_lossy().contains(':')
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}
#[cfg(test)]
pub(super) fn compare(path: &Path, info: &Inspection, target: &str) -> Result<Diff, String> {
    compare_file(path, info, target, &info.relative)
}

pub(super) fn compare_file(
    path: &Path,
    info: &Inspection,
    target: &str,
    relative: &Path,
) -> Result<Diff, String> {
    if !valid_path(relative) {
        return Err("Select a repository-relative file path.".into());
    }
    let local = info
        .head
        .as_deref()
        .ok_or("A captured local commit is required.")?;
    if !valid_id(local) || !valid_id(target) {
        return Err("Invalid captured comparison identity.".into());
    }
    let (remote, reference) = info
        .upstream
        .as_ref()
        .ok_or("A captured tracking branch is required.")?;
    let branch = reference
        .strip_prefix("refs/heads/")
        .ok_or("Tracking must point to a remote branch.")?;
    let name = format!("{remote}/{branch}");
    if !info
        .remote_branches
        .as_ref()
        .is_ok_and(|branches| branches.iter().any(|b| b.name == name && b.id == target))
    {
        return Err(
            "The incoming commit was not part of the reviewed tracking snapshot. Review again."
                .into(),
        );
    }
    compare_snapshot_file(path, info, target, relative, &name, true)
}

pub(super) fn compare_snapshot_file(
    path: &Path,
    info: &Inspection,
    target: &str,
    relative: &Path,
    name: &str,
    incoming: bool,
) -> Result<Diff, String> {
    if !valid_path(relative) {
        return Err("Select a repository-relative file path.".into());
    }
    let local = info
        .head
        .as_deref()
        .ok_or("A captured local commit is required.")?;
    if !valid_id(local) || !valid_id(target) {
        return Err("Invalid captured comparison identity.".into());
    }
    let mut snapshot = info.clone();
    snapshot.relative = relative.to_owned();
    let title = if incoming { "Incoming" } else { "Local branch" };
    let target_kind = if incoming {
        "incoming"
    } else {
        "selected branch"
    };
    let verify = || -> Result<(), String> {
        let current = inspect(path)?.ok_or("Repository disappeared. Review again.")?;
        if current.root != info.root
            || current.relative != info.relative
            || current.head != info.head
            || current.branch != info.branch
            || current.upstream != info.upstream
        {
            return Err("Local branch or tracking changed. Review incoming changes again.".into());
        }
        Ok(())
    };
    verify()?;
    let mut cmd = git(&info.root);
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--unified=3",
        local,
        target,
        "--",
    ])
    .arg(relative.to_string_lossy().replace('\\', "/"));
    let patch = text(checked(run_limited(
        cmd,
        Instant::now() + Duration::from_secs(10),
        4 * 1024 * 1024,
    )?)?)?;
    let mut diff=Diff {
        diagrams:None,sources:None,setup:None,new_file:false,
        versions:(format!("Local {} · {}",info.branch,&local[..12]),format!("{} · {}",name,&target[..12])),
        baseline_label:Some(format!("{title} file {}: local {} @ {} → {name} @ {}",relative.display(),info.branch,&local[..12],&target[..12])),
        branch_status:Some(branch_status::read(&info.root,local,target)),
        description:format!("{title} file {} comparison. Before = local commit {local}; After = {target_kind} commit {target} from {name}. Both sides are committed Git snapshots. Saved uncommitted changes and unsaved editor changes are excluded. No files or branches are updated.",relative.display()),
        base:local.to_owned(),lines:diff_lines(&patch),patch,
    };
    if !project_file(relative) {
        verify()?;
        return Ok(diff);
    }
    let sources = (|| {
        let before = revision_source(&snapshot, local)?;
        let after = revision_source(&snapshot, target)?;
        diff.diagrams = Some(diagram_compare::compare(
            before.as_deref(),
            after.as_deref(),
        ));
        diff.setup = Some(setup_compare::compare(before.as_deref(), after.as_deref()));
        source_compare::compare(before.as_deref(), after.as_deref())
    })();
    diff.sources = Some(sources);
    verify()?;
    Ok(diff)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_file_paths_stay_relative_and_project_extensions_ignore_case() {
        for good in ["Other.procerion", "folder/Added.st"] {
            assert!(valid_path(Path::new(good)));
        }
        for bad in ["", "../Other.procerion", "/outside.st", "C:/outside.st"] {
            assert!(!valid_path(Path::new(bad)));
        }
        assert!(project_file(Path::new("Other.PROCERION")));
        assert!(!project_file(Path::new("Added.st")));
    }
}
