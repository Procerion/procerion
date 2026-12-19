//! The bus drivers are found before the deployed program is loaded at start, so a program
//! whose fieldbus needs one (EtherCAT) loads after a restart as it does at deploy (v0.16.1).
use procerion_runtime::config::RuntimeConfig;

#[test]
fn start_finds_the_drivers_before_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let driver = dir.path().join("drivers").join("ethercat");
    std::fs::create_dir_all(&driver).unwrap();
    std::fs::write(
        driver.join("driver.toml"),
        "name = \"ethercat\"\nversion = \"0.1.0\"\ncontract = 1\nexecutable = \"procerion-ethercat\"\nprotocols = [\"ethercat\"]\n",
    )
    .unwrap();
    std::fs::write(
        driver.join(format!("procerion-ethercat{}", std::env::consts::EXE_SUFFIX)),
        "",
    )
    .unwrap();
    let config_path = dir.path().join("runtime.json");
    std::fs::write(&config_path, r#"{ "io": { "kind": "simulated" } }"#).unwrap();
    let config = RuntimeConfig::load(&config_path).unwrap();

    assert!(!procerion_runtime::drivers::installed_for("ethercat"));
    let startup = config.start(dir.path()).unwrap();
    assert!(startup.scanner.is_empty());
    assert!(procerion_runtime::drivers::installed_for("ethercat"));
    assert_eq!(procerion_runtime::drivers::installed().len(), 1);
}
