//! Preserve one previous save alongside each project.
use std::path::{Path, PathBuf};
pub fn path(project: &Path) -> PathBuf {
    let mut name = project.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}
pub fn original(backup: &Path) -> Option<PathBuf> {
    let name = backup.file_name()?.to_str()?.strip_suffix(".bak")?;
    Some(backup.with_file_name(name))
}
pub fn write(project: &Path, text: &str) -> Result<(), String> {
    let temp = project.with_extension(format!("procerion-{}.tmp", std::process::id()));
    std::fs::write(&temp, text).map_err(|e| e.to_string())?;
    if project.exists() {
        let backup = path(project);
        let staged = path(&temp);
        std::fs::copy(project, &staged)
            .map_err(|e| format!("Backup failed; project was not replaced: {e}"))?;
        std::fs::rename(staged, backup).map_err(|e| e.to_string())?;
    }
    std::fs::rename(temp, project).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_save_retains_the_previous_version() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-project-backups");
        std::fs::create_dir_all(&directory).unwrap();
        let project = directory.join(format!(
            "procerion-backup-{}-{}.procerion",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        write(&project, "first").unwrap();
        assert!(!path(&project).exists());
        write(&project, "second").unwrap();
        assert_eq!(std::fs::read_to_string(path(&project)).unwrap(), "first");
        write(&project, "third").unwrap();
        assert_eq!(std::fs::read_to_string(&project).unwrap(), "third");
        assert_eq!(std::fs::read_to_string(path(&project)).unwrap(), "second");
        assert_eq!(original(&path(&project)).unwrap(), project);
        std::fs::remove_file(path(&project)).unwrap();
        std::fs::remove_file(project).unwrap();
    }
}
