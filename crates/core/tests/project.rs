use plc_core::Project;
use std::{fs, path::PathBuf};

#[test]
fn supplied_project_loads() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/blink");
    let project = Project::load(&root.join("project.toml")).unwrap();
    assert_eq!(project.schema_version, 2);
    assert!(project.target.is_none());
}

#[test]
fn source_cannot_escape_project_directory() {
    let root = std::env::temp_dir().join(format!("plc-project-test-{}", std::process::id()));
    fs::create_dir_all(root.join("project")).unwrap();
    fs::write(root.join("outside.st"), "PROGRAM Outside END_PROGRAM").unwrap();
    let file = root.join("project/project.toml");
    fs::write(&file, "schema_version=1\nname='escape'\ntarget='simulator'\ncycle_ms=10\nsources=['../outside.st']\n").unwrap();
    let result = Project::load(&file);
    // Remove only the exact files created by this test.
    fs::remove_file(&file).unwrap();
    fs::remove_file(root.join("outside.st")).unwrap();
    fs::remove_dir(root.join("project")).unwrap();
    fs::remove_dir(root).unwrap();
    assert!(result.unwrap_err().contains("innenfor prosjektet"));
}

#[test]
fn editing_does_not_require_installed_targets_and_v1_remains_readable() {
    let root = std::env::temp_dir().join(format!("plc-target-test-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let source = root.join("Main.st");
    let file = root.join("project.toml");
    fs::write(&source, "PROGRAM Main END_PROGRAM").unwrap();
    let base = "name='test'\nsources=['Main.st']\n";
    fs::write(
        &file,
        format!("schema_version=2\n{base}target='thirdparty.runtime'\n"),
    )
    .unwrap();
    assert_eq!(
        Project::load(&file).unwrap().target.as_deref(),
        Some("thirdparty.runtime")
    );
    fs::write(
        &file,
        format!("schema_version=1\n{base}target='simulator'\ncycle_ms=100\n"),
    )
    .unwrap();
    assert_eq!(Project::load(&file).unwrap().cycle_ms, Some(100));
    fs::write(&file, format!("schema_version=1\n{base}")).unwrap();
    assert!(Project::load(&file).is_err());
    fs::write(&file, format!("schema_version=2\n{base}cycle_ms=0\n")).unwrap();
    assert!(Project::load(&file).is_err());
    fs::remove_file(file).unwrap();
    fs::remove_file(source).unwrap();
    fs::remove_dir(root).unwrap();
}
