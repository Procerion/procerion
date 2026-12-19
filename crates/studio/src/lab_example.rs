//! Reproducible saved-project fixture; never connects or uploads.
use super::*;
fn fixture() -> Studio {
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
    );
    let entry = studio
        .runtimes
        .models()
        .into_iter()
        .find(|entry| entry.model.id == "openplc-v4")
        .unwrap();
    studio
        .add_instance(add_device::DeviceSelection {
            name: "OpenPLC_Ladder_Lab".into(),
            entry,
        })
        .unwrap();
    for (name, kind, language) in [
        ("Signals", objects::Kind::Gvl, objects::Language::St),
        ("Stimulus", objects::Kind::Program, objects::Language::St),
        (
            "CompareChain",
            objects::Kind::Program,
            objects::Language::Ld,
        ),
        ("Observe", objects::Kind::Program, objects::Language::St),
    ] {
        studio
            .add_object(objects::Request {
                owner: Some(1),
                name: name.into(),
                kind,
                language,
                return_type: String::new(),
            })
            .unwrap();
    }
    studio.objects[0].source =
        include_str!("../../../examples/openplc/ladder-pipeline/Signals.st").into();
    studio.objects[3].source =
        include_str!("../../../examples/openplc/ladder-pipeline/Observe.st").into();
    studio.objects[1].source =
        include_str!("../../../examples/openplc/ladder-pipeline/Stimulus.st").into();
    let program: ladder_file::ProgramFile = toml::from_str(include_str!(
        "../../../examples/ld/comparison-chain.ld.toml"
    ))
    .unwrap();
    program.validate().unwrap();
    studio.objects[2].ladder = program.diagram;
    studio.objects[2].declarations="VAR_EXTERNAL Enable,ResetCount,Lamp : BOOL; Measured,Threshold,CountValue : INT; Elapsed : TIME; END_VAR".into();
    studio.instances[0].runtime.task.name = "LabTask".into();
    studio.instances[0].runtime.task.interval_ms = 100;
    studio.instances[0].runtime.task.set_calls(vec![
        task::Call {
            program: "Stimulus".into(),
            instance: "StimulusInstance".into(),
        },
        task::Call {
            program: "CompareChain".into(),
            instance: "LogicInstance".into(),
        },
        task::Call {
            program: "Observe".into(),
            instance: "ObserveInstance".into(),
        },
    ]);
    studio
}
#[test]
fn saved_pipeline_example_roundtrips_sources_and_ordered_calls_without_connection() {
    let studio = fixture();
    let text = studio.project_text().unwrap();
    let path = std::env::temp_dir().join(format!(
        "procerion-pipeline-example-{}.procerion",
        std::process::id()
    ));
    std::fs::write(&path, &text).unwrap();
    let mut restored = Studio::new();
    restored.runtimes = studio.runtimes;
    restored.load_project(&path);
    assert_eq!(restored.objects.len(), 4);
    assert_eq!(
        restored.objects[1].source,
        include_str!("../../../examples/openplc/ladder-pipeline/Stimulus.st")
    );
    assert_eq!(
        restored.instances[0].runtime.task.entries()[0].program,
        "Stimulus"
    );
    assert_eq!(
        restored.instances[0].runtime.task.entries()[1].program,
        "CompareChain"
    );
    assert_eq!(
        restored.instances[0].runtime.task.entries()[2].program,
        "Observe"
    );
    assert_eq!(restored.instances[0].runtime.task.interval_ms, 100);
    assert!(restored.instances[0].runtime.snapshot.is_none());
    let built = restored.configured_build_source().unwrap();
    assert!(built.contains("Measured >= Threshold"));
    assert!(built.contains("PROGRAM Stimulus"));
    assert_eq!(restored.project_text().unwrap(), text);
    std::fs::remove_file(path).unwrap();
    let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/openplc/ladder-pipeline/LadderPipeline.procerion");
    let mut loaded = Studio::new();
    loaded.runtimes = fixture().runtimes;
    loaded.load_project(&bundled);
    assert_eq!(loaded.project_path.as_deref(), Some(bundled.as_path()));
    assert_eq!(
        loaded.instances[0].runtime.task.entries(),
        restored.instances[0].runtime.task.entries()
    );
    assert_eq!(loaded.objects[2].ladder, restored.objects[2].ladder);
    assert_eq!(
        loaded.objects[3].source.replace("\r\n", "\n"),
        restored.objects[3].source.replace("\r\n", "\n")
    );
}
#[test]
#[ignore = "exports a new example and uses cached compiler; requires PROCERION_TEST_ROOT/PROCERION_LADDER_OUTPUT; no runtime traffic"]
fn export_and_compile_saved_pipeline_example() {
    let studio = fixture();
    let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
    let output = std::path::PathBuf::from(std::env::var("PROCERION_LADDER_OUTPUT").unwrap());
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(
        output.join("LadderPipeline.procerion"),
        studio.project_text().unwrap(),
    )
    .unwrap();
    let input = output.join("pipeline-task.st");
    std::fs::write(&input, studio.configured_build_source().unwrap()).unwrap();
    let result = std::process::Command::new("node")
        .arg(root.join("scripts/compile-openplc.mjs"))
        .arg(root.join(".studio/toolchains/strucpp-0.7.0/node_modules/strucpp"))
        .arg(input)
        .arg(output.join("cpp"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.join("cpp/pou_COMPARECHAIN.cpp").exists());
    assert!(output.join("cpp/pou_STIMULUS.cpp").exists());
    let debug: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(output.join("cpp/debug-map.json")).unwrap())
            .unwrap();
    for name in ["WATCHPHASE", "WATCHCOUNT", "WATCHELAPSED", "WATCHLAMP"] {
        assert!(debug["leaves"]
            .as_array()
            .unwrap()
            .iter()
            .any(|leaf| leaf["path"] == format!("OBSERVEINSTANCE.{name}")));
    }
}
