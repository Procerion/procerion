//! Inspect linked worktrees without switching, pruning or unlocking them.
use super::*;
fn branches(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    if !bytes.is_empty() && !bytes.ends_with(&[0, 0]) {
        return Err("Incomplete worktree list. Refresh and review again.".into());
    }
    let mut result = Vec::new();
    let mut path = None;
    let mut branch = None;
    let mut count = 0;
    for field in bytes.split(|byte| *byte == 0) {
        if field.is_empty() {
            if let Some(path) = path.take() {
                count += 1;
                if count > 4096 {
                    return Err("Too many worktrees for managed branch switching.".into());
                }
                if let Some(branch) = branch.take() {
                    result.push((branch, path));
                }
            } else if branch.is_some() {
                return Err("Worktree branch has no location.".into());
            }
            continue;
        }
        if let Some(value) = field.strip_prefix(b"worktree ") {
            if path.is_some() || value.is_empty() {
                return Err("Invalid worktree location.".into());
            }
            path = Some(text(value.to_vec())?);
        } else if let Some(value) = field.strip_prefix(b"branch ") {
            if branch.is_some()
                || path.is_none()
                || !value.starts_with(b"refs/heads/")
                || value.len() == 11
            {
                return Err("Invalid worktree branch.".into());
            }
            branch = Some(text(value.to_vec())?);
        }
    }
    Ok(result)
}
pub(super) fn read(root: &Path, deadline: Instant) -> Result<Vec<(String, String)>, String> {
    let mut cmd = git(root);
    cmd.args(["worktree", "list", "--porcelain", "-z"]);
    branches(&checked(run(cmd, deadline)?)?)
}
pub(super) fn location<'a>(listed: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let reference = format!("refs/heads/{name}");
    listed
        .iter()
        .find(|(branch, _)| branch == &reference)
        .map(|(_, path)| path.as_str())
}
pub(super) fn check(root: &Path, name: &str, deadline: Instant) -> Result<(), String> {
    let listed = read(root, deadline)?;
    if let Some(path) = location(&listed, name) {
        return Err(format!("Branch '{name}' is already in use in another worktree: {path}. Switch that worktree to another branch before retrying here."));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worktree_paths_keep_spaces_unicode_newlines_and_locked_records() {
        let bytes=b"worktree C:/Main\0HEAD a\0branch refs/heads/main\0\0worktree C:/Another path/\xc3\x98st\nLab\0HEAD b\0branch refs/heads/feature/test\0locked reason with spaces\0\0worktree C:/Detached\0HEAD c\0detached\0\0worktree C:/Bare\0bare\0\0";
        let result = branches(bytes).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(
            location(&result, "feature/test"),
            Some("C:/Another path/Øst\nLab")
        );
        assert!(location(&result, "feature").is_none());
        assert!(location(&result, "feature/test/more").is_none());

        assert_eq!(
            result[1],
            (
                "refs/heads/feature/test".into(),
                "C:/Another path/Øst\nLab".into()
            )
        );
    }
    #[test]
    fn malformed_worktree_identity_is_rejected() {
        for bytes in [
            b"worktree path\0branch refs/heads/main\0".as_slice(),
            b"branch refs/heads/main\0\0",
            b"worktree \0\0",
            b"worktree path\0branch refs/heads/\0\0",
            b"worktree path\0branch refs/heads/main\0branch refs/heads/other\0\0",
        ] {
            assert!(branches(bytes).is_err(), "accepted {bytes:?}");
        }
    }
}
