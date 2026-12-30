//! Local MRU list. Only successfully opened or saved projects are remembered.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[derive(Default, Serialize, Deserialize)]
struct History {
    projects: Vec<PathBuf>,
}
fn file() -> PathBuf {
    plc_studio::state::path("recent-projects.toml")
}
pub fn load() -> Vec<PathBuf> {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|s| toml::from_str::<History>(&s).ok())
        .unwrap_or_default()
        .projects
        .into_iter()
        .take(12)
        .collect()
}
fn save(projects: Vec<PathBuf>) -> Result<(), String> {
    plc_studio::state::create().map_err(|e| e.to_string())?;
    let text = toml::to_string(&History { projects }).map_err(|e| e.to_string())?;
    std::fs::write(file(), text).map_err(|e| e.to_string())
}
pub fn remember(path: &Path) -> Result<(), String> {
    // Screenshot QA and the command line open projects without changing the user's list.
    if std::env::args().any(|arg| arg == "--preview-capture" || arg == crate::cli::FLAG) {
        return Ok(());
    }
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let mut projects = load();
    projects.retain(|p| p != &path);
    projects.insert(0, path);
    projects.truncate(12);
    save(projects)
}
/// Takes projects out of the list; their files are not touched.
pub fn forget(gone: &[PathBuf]) -> Result<(), String> {
    save(without(load(), gone))
}
fn without(mut projects: Vec<PathBuf>, gone: &[PathBuf]) -> Vec<PathBuf> {
    projects.retain(|path| !gone.contains(path));
    projects
}
pub fn clear() -> Result<(), String> {
    save(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_missing_projects_leave_the_list() {
        let list: Vec<PathBuf> = ["a", "b", "c"].iter().map(PathBuf::from).collect();
        assert_eq!(
            without(list, &[PathBuf::from("b")]),
            [PathBuf::from("a"), PathBuf::from("c")]
        );
    }
}
