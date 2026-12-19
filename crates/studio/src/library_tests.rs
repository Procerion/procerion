use super::*;
use crate::{objects, Studio, Tab};
use eframe::egui;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        // A counter too: tests in parallel could read the same clock.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "procerion-library-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn example() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/library.toml"),
    )
    .unwrap()
}

fn scaling_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.2.0/library.toml"),
    )
    .unwrap()
}

#[test]
fn scaling_release_coexists_with_old_version_and_does_not_replace_its_reference() {
    let temp = Temp::new();
    let old = example();
    let new = scaling_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(old.sources[0], new.sources[0]);
    assert_eq!(new.sources.len(), 2);
    let mut old_project = fresh();
    old_project.add_library(&old).unwrap();
    let before = old_project.project_text().unwrap();
    assert!(old_project.add_library(&new).is_err());
    assert_eq!(old_project.project_text().unwrap(), before);
    let mut new_project = fresh();
    new_project.add_library(&new).unwrap();
    assert_eq!(new_project.objects.len(), 2);
    assert!(new_project
        .objects
        .iter()
        .all(|object| object.library.as_ref().unwrap().version == "0.2.0"));
    let path = temp.0.join("Scaling.procerion");
    fs::write(&path, new_project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = new_project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[1].library, new_project.objects[1].library);
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_scaling_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = scaling_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/0.2.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 2, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_ANALOG_SCALE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 6);
        assert_eq!(definition.outputs().count(), 5);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-analog-scale-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Analog scale passed"));
        let mut program = objects::Object::new(
            None,
            "AnalogScaleDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Scale".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Raw:REAL:=12.0; RawMin:REAL:=4.0; RawMax:REAL:=20.0; OutMin:REAL:=0.0; OutMax:REAL:=100.0; Clamp:BOOL:=TRUE; Scaled:REAL; Valid,UnderRange,OverRange,Clamped:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(2);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_ANALOG_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn ramping_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.3.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn ramp_release_preserves_both_previous_exports_and_project_version() {
    let temp = Temp::new();
    let old = scaling_package();
    let new = ramping_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(new.sources.len(), 3);
    assert_eq!(&new.sources[..2], &old.sources[..]);
    let mut project = fresh();
    project.add_library(&old).unwrap();
    let before = project.project_text().unwrap();
    assert!(project.add_library(&new).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let mut latest = fresh();
    latest.add_library(&new).unwrap();
    let path = temp.0.join("Ramp.procerion");
    fs::write(&path, latest.project_text().unwrap()).unwrap();
    let (_, _, _, _, objects, _, _) = latest.prepare_project(&path).unwrap();
    assert_eq!(objects.len(), 3);
    assert!(objects
        .iter()
        .all(|o| o.library.as_ref().unwrap().version == "0.3.0"));
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_ramp_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = ramping_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/0.3.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 3, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_RAMP")
            .unwrap();
        assert_eq!(definition.inputs.len(), 7);
        assert_eq!(definition.outputs().count(), 3);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-ramp-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Ramp passed"));
        let mut program = objects::Object::new(
            None,
            "RampDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Ramp".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Target:REAL:=100.0; InitialValue:REAL:=0.0; Span:REAL:=100.0; UpTimeS:REAL:=10.0; DownTimeS:REAL:=5.0; CycleTimeS:REAL:=0.1; Reset:BOOL:=FALSE; Value:REAL; Valid,Busy:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(3);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_RAMP_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn foundation_package() -> Package {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/foundation/library.toml"))
        .unwrap()
}
#[test]
fn foundation_and_signal_libraries_coexist_and_preserve_independent_locks() {
    let temp = Temp::new();
    let foundation = foundation_package();
    let signal = ramping_package();
    foundation.install(&temp.0).unwrap();
    signal.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    let mut project = fresh();
    project.add_library(&signal).unwrap();
    project.add_library(&foundation).unwrap();
    assert_eq!(project.objects.len(), 4);
    let path = temp.0.join("Combined.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 4);
    for (original, restored) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(original.library, restored.library);
        assert_eq!(original.source, restored.source);
    }
    assert_eq!(
        restored[3].library.as_ref().unwrap().id,
        foundation.manifest.id
    );
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_debounce_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = foundation_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_DEBOUNCE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 5);
        assert_eq!(definition.outputs().count(), 5);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-debounce-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Debounce passed"));
        let mut program = objects::Object::new(
            None,
            "DebounceDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Filter".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Input:BOOL; OnDelayS:REAL:=0.05; OffDelayS:REAL:=0.02; CycleTimeS:REAL:=0.01; Reset:BOOL; Q,Valid,Busy,Rising,Falling:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(1);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_DEBOUNCE_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn watchdog_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/foundation/0.2.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn watchdog_release_preserves_debounce_and_existing_project_lock() {
    let temp = Temp::new();
    let old = foundation_package();
    let new = watchdog_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(old.sources[0], new.sources[0]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Watchdog.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 2);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.2.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_watchdog_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = watchdog_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/0.2.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 2, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_WATCHDOG")
            .unwrap();
        assert_eq!(definition.inputs.len(), 5);
        assert_eq!(definition.outputs().count(), 4);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-watchdog-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Watchdog passed"));
        let mut program = objects::Object::new(
            None,
            "WatchdogDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Monitor".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; Heartbeat:BOOL; TimeoutS:REAL:=0.05; CycleTimeS:REAL:=0.01; Reset:BOOL; Healthy,TimedOut,Valid,Pulse:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(2);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_WATCHDOG_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn runtime_counter_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/foundation/0.3.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn runtime_counter_release_preserves_previous_blocks_and_old_version_lock() {
    let temp = Temp::new();
    let old = watchdog_package();
    let new = runtime_counter_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..2]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("RuntimeCounter.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 3);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.3.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_runtime_counter_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = runtime_counter_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/0.3.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 3, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_RUNTIME_COUNTER")
            .unwrap();
        assert_eq!(definition.inputs.len(), 6);
        assert_eq!(definition.outputs().count(), 6);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-runtime-counter-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Runtime counter passed"));
        let mut program = objects::Object::new(
            None,
            "RuntimeCounterDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Meter".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL; CycleTimeS:REAL:=0.01; Reset,Restore:BOOL; SavedSeconds:DINT; SavedFractionS:REAL; TotalSeconds:DINT; FractionS,Hours:REAL; Valid,Overflow,Running:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(3);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_COUNTER_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn alarm_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/foundation/0.4.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn alarm_release_preserves_previous_blocks_and_old_version_lock() {
    let temp = Temp::new();
    let old = runtime_counter_package();
    let new = alarm_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..3]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Alarm.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 4);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.4.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_alarm_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = alarm_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/0.4.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 4, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_ALARM")
            .unwrap();
        assert_eq!(definition.inputs.len(), 6);
        assert_eq!(definition.outputs().count(), 5);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-alarm-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Alarm passed"));
        let mut program = objects::Object::new(
            None,
            "AlarmDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Alarm".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; Condition:BOOL; DelayS:REAL:=0.03; CycleTimeS:REAL:=0.01; Acknowledge,Reset:BOOL; Active,Latched,Unacknowledged,Pending,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(4);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_ALARM_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn energy_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/energy-solar-pv/library.toml"),
    )
    .unwrap()
}
#[test]
fn energy_foundation_and_signal_packages_coexist_and_roundtrip_independent_locks() {
    let temp = Temp::new();
    let packages = [alarm_package(), ramping_package(), energy_package()];
    let mut project = fresh();
    for package in &packages {
        package.install(&temp.0).unwrap();
        project.add_library(package).unwrap();
    }
    assert_eq!(installed(&temp.0).unwrap().len(), 3);
    assert_eq!(project.objects.len(), 8);
    let before = project.project_text().unwrap();
    assert!(project.add_library(&packages[2]).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let path = temp.0.join("Energy.procerion");
    fs::write(&path, &before).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 8);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(a.source, b.source);
    }
    assert_eq!(
        restored[7].library.as_ref().unwrap().id,
        "org.procerion.library.energy.solar-pv"
    );
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_grid_power_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = energy_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/energy-solar-pv/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_GRID_POWER_LIMIT")
            .unwrap();
        assert_eq!(definition.inputs.len(), 4);
        assert_eq!(definition.outputs().count(), 7);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-grid-power-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Grid power limit passed"));
        let mut program = objects::Object::new(
            None,
            "GridPowerDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "GridLimit".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; GridPowerKW:REAL:=120.0; ImportLimitKW:REAL:=100.0; AvailableReductionKW:REAL:=15.0; RequiredReductionKW,ReductionRequestKW,UnservedReductionKW,PredictedGridPowerKW:REAL; OverLimit,CapacityLimited,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(1);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_ENERGY_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn demand_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/energy-solar-pv/0.2.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn demand_release_preserves_grid_block_and_existing_energy_version_lock() {
    let temp = Temp::new();
    let old = energy_package();
    let new = demand_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(old.sources[0], new.sources[0]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Demand.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 2);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.2.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_demand_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = demand_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/energy-solar-pv/0.2.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 2, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_DEMAND_TRACKER")
            .unwrap();
        assert_eq!(definition.inputs.len(), 6);
        assert_eq!(definition.outputs().count(), 6);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-demand-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Demand tracker passed"));
        let mut program = objects::Object::new(
            None,
            "DemandDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Demand".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; GridPowerKW:REAL:=120.0; ForecastPowerKW:REAL:=80.0; PeriodS:REAL:=3600.0; CycleTimeS:REAL:=900.0; Reset:BOOL; ImportEnergyKWh,ElapsedS,AverageDemandKW,ProjectedDemandKW:REAL; PeriodComplete,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(2);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_DEMAND_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn battery_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/energy-solar-pv/0.3.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn battery_release_preserves_energy_exports_and_existing_version_lock() {
    let temp = Temp::new();
    let old = demand_package();
    let new = battery_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..2]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Battery.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 3);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.3.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_battery_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = battery_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/energy-solar-pv/0.3.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 3, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_BATTERY_DISPATCH")
            .unwrap();
        assert_eq!(definition.inputs.len(), 7);
        assert_eq!(definition.outputs().count(), 7);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-battery-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Battery dispatch passed"));
        let mut program = objects::Object::new(
            None,
            "BatteryDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Battery".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; RequestKW:REAL:=20.0; SOCPercent:REAL:=50.0; MinSOCPercent:REAL:=20.0; MaxSOCPercent:REAL:=90.0; MaxChargeKW:REAL:=10.0; MaxDischargeKW:REAL:=15.0; SetpointKW,UnservedKW,AvailableChargeKW,AvailableDischargeKW:REAL; Limited,SOCBlocked,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(3);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_BATTERY_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn peak_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/energy-solar-pv/0.4.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn peak_release_preserves_energy_exports_and_existing_version_lock() {
    let temp = Temp::new();
    let old = battery_package();
    let new = peak_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..3]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Peak.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 4);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.4.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_peak_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = peak_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/energy-solar-pv/0.4.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 4, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_PEAK_SHAVING")
            .unwrap();
        assert_eq!(definition.inputs.len(), 10);
        assert_eq!(definition.outputs().count(), 10);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-peak-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Peak shaving passed"));
        let mut program = objects::Object::new(
            None,
            "PeakShavingDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Peak".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; BaseGridPowerKW:REAL:=120.0; ImportLimitKW:REAL:=110.0; TargetDemandKW:REAL:=100.0; ImportEnergyKWh:REAL:=60.0; ElapsedS:REAL:=1800.0; PeriodS:REAL:=3600.0; SOCPercent:REAL:=50.0; MinSOCPercent:REAL:=20.0; MaxDischargeKW:REAL:=30.0; SetpointKW,AllowedImportKW,RequiredDischargeKW,PredictedGridPowerKW,RemainingInstantOverloadKW,ProjectedDemandKW:REAL; Limited,DemandUnreachable,PeriodComplete,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(4);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_PEAK_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn tariff_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/energy-solar-pv/0.5.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn tariff_release_preserves_energy_exports_and_existing_version_lock() {
    let temp = Temp::new();
    let old = peak_package();
    let new = tariff_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..4]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Tariff.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 5);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.5.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_tariff_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = tariff_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/energy-solar-pv/0.5.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 5, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_TARIFF_ENGINE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 8);
        assert_eq!(definition.outputs().count(), 7);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-tariff-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Tariff engine passed"));
        let mut program = objects::Object::new(
            None,
            "TariffDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Tariff".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; ImportEnergyKWh:REAL:=60.0; ExportEnergyKWh:REAL:=10.0; ImportPricePerKWh:REAL:=1.2; ExportPricePerKWh:REAL:=0.5; DemandKW:REAL:=110.0; DemandPricePerKW:REAL:=2.0; FixedCharge:REAL:=10.0; ImportCost,ExportCredit,NetEnergyCost,DemandCost,AppliedFixedCharge,TotalCost:REAL; Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(5);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_TARIFF_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
fn fresh() -> Studio {
    let mut studio = Studio::new();
    studio.active_device = None;
    studio.instances.clear();
    studio.objects.clear();
    studio.source = "PROGRAM Main END_PROGRAM".into();
    studio
}

#[test]
fn install_is_passive_content_addressed_and_tampering_is_rejected() {
    let temp = Temp::new();
    let root = temp.0.join("repository");
    let package = example();
    let path = package.install(&root).unwrap();
    assert_eq!(package.install(&root).unwrap(), path);
    let loaded = installed(&root).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].sha256, package.sha256);
    assert_eq!(loaded[0].sources, package.sources);
    let mut changed = package.clone();
    changed.sources[0].push(' ');
    changed.manifest.exports[0].sha256 = hash(changed.sources[0].as_bytes());
    changed.sha256 = hash(&serde_json::to_vec(&(&changed.manifest, &changed.sources)).unwrap());
    assert!(changed.install(&root).is_err());

    fs::write(
        path.join("FB_HYSTERESIS.st"),
        "FUNCTION_BLOCK Fake END_FUNCTION_BLOCK",
    )
    .unwrap();
    assert!(package.install(&root).is_err());
    assert!(installed(&root).is_err());
}
#[test]
fn unsafe_paths_unsupported_manifests_and_source_hash_changes_are_rejected() {
    let temp = Temp::new();
    let package = example();
    let manifest = temp.0.join("library.toml");
    fs::write(temp.0.join("FB_HYSTERESIS.st"), &package.sources[0]).unwrap();
    for path in ["../outside.st", "/outside.st", "C:/outside.st", "a\\b.st"] {
        let mut invalid = package.manifest.clone();
        invalid.exports[0].file = path.into();
        fs::write(&manifest, toml::to_string(&invalid).unwrap()).unwrap();
        assert!(read(&manifest).is_err());
    }
    for (id, version) in [
        ("../escape", "0.1.0"),
        ("org..test", "0.1.0"),
        ("org.test", "0.1"),
        ("org.test", "01.0.0"),
    ] {
        assert!(identity(id, version).is_err());
    }
    fs::write(
        &manifest,
        format!(
            "{}\ndependencies = []\n",
            toml::to_string(&package.manifest).unwrap()
        ),
    )
    .unwrap();
    assert!(read(&manifest).is_err());
    fs::write(&manifest, toml::to_string(&package.manifest).unwrap()).unwrap();
    fs::write(
        temp.0.join("FB_HYSTERESIS.st"),
        package.sources[0].replace("Q := TRUE", "Q := FALSE"),
    )
    .unwrap();
    assert!(read(&manifest).is_err());
}
#[test]
fn references_are_atomic_scoped_and_do_not_modify_main_or_runtime_io() {
    let package = example();
    let mut studio = fresh();
    let before = studio.source.clone();
    studio.add_library(&package).unwrap();
    assert_eq!(studio.source, before);
    assert!(studio.current_runtime().runtime_io.is_none());
    assert!(studio.add_library(&package).is_err());
    assert_eq!(studio.objects.len(), 1);
    let entry = plc_catalog::RuntimeCatalog::discover(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
    )
    .models()
    .into_iter()
    .find(|entry| entry.model.editor.language("st"))
    .unwrap();
    studio.instances.push(crate::add_device::ProjectDevice::new(
        99,
        crate::add_device::DeviceSelection {
            name: "Library target".into(),
            entry,
        },
    ));
    studio.active_device = Some(99);
    studio.add_library(&package).unwrap();
    assert_eq!(studio.objects.len(), 2);
    studio.objects[0].source.push_str("\n(* changed *)");
    assert!(studio.validate_library_sources().is_ok());
    studio.active_device = None;
    assert!(studio.validate_library_sources().is_err());
    assert!(studio.active_build_source().is_err());
    let mut conflict = fresh();
    conflict.objects.push(objects::Object::new(
        None,
        "FB_HYSTERESIS".into(),
        objects::Kind::FunctionBlock,
        objects::Language::St,
        "BOOL",
    ));
    assert!(conflict.add_library(&package).is_err());
    assert_eq!(conflict.objects.len(), 1);
}
#[test]
fn source_and_lock_roundtrip_without_repository_and_older_schema_cannot_drop_them() {
    let temp = Temp::new();
    let mut studio = fresh();
    studio.add_library(&example()).unwrap();
    let text = studio.project_text().unwrap();
    assert!(text.contains("schema_version = 6"));
    let path = temp.0.join("Library.procerion");
    fs::write(&path, &text).unwrap();
    let (_, _, _, _, objects, _, _) = studio.prepare_project(&path).unwrap();
    assert_eq!(objects[0].source, studio.objects[0].source);
    assert_eq!(objects[0].library, studio.objects[0].library);
    fs::write(
        &path,
        text.replace("schema_version = 6", "schema_version = 5"),
    )
    .unwrap();
    assert!(studio.prepare_project(&path).is_err());
    fs::write(
        &path,
        text.replace("Upper : REAL := 30.0", "Upper : REAL := 31.0"),
    )
    .unwrap();
    assert!(studio.prepare_project(&path).is_err());
    studio.objects[0].source.push(' ');
    assert!(studio.project_text().is_err());
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_library_analyzes_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = example();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        let definition = &definitions[0];
        assert_eq!(definition.inputs.len(), 4);
        assert_eq!(definition.outputs().count(), 2);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(
                fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
                    .unwrap()
                    .filter_map(Result::ok)
                    .map(|entry| entry.path().join("generated"))
                    .find(|path| path.is_dir())
                    .unwrap(),
            )
            .arg("scripts/library-hysteresis-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Hysteresis passed"));
        let mut program = objects::Object::new(
            None,
            "HysteresisDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Controller".into();
        fb.user_fb = Some(definition.clone());
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (id, binding, from_pin) in [(2, "Active", 0), (3, "Valid", 1)] {
            let mut output = template.clone();
            output.id = id;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = binding.into();
            output.binding = binding.into();
            output.x = 700.;
            output.y = 80. + from_pin as f32 * 180.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin,
                    to: id,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations =
            "VAR Value, Lower, Upper:REAL; Reset, Active, Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(1);
        let fbd = studio.active_build_source().unwrap();
        assert!(fbd.contains("FB_HYSTERESIS"));
        crate::build::compile(fbd).unwrap();
        if let Ok(path) = std::env::var("PROCERION_LIBRARY_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn pulse_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/foundation/0.5.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn pulse_release_preserves_previous_blocks_and_old_version_lock() {
    let temp = Temp::new();
    let old = alarm_package();
    let new = pulse_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..4]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Alarm.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 5);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.5.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_pulse_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = pulse_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/0.5.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 5, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_PULSE_GENERATOR")
            .unwrap();
        assert_eq!(definition.inputs.len(), 5);
        assert_eq!(definition.outputs().count(), 5);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-pulse-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Pulse passed"));
        let mut program = objects::Object::new(
            None,
            "PulseDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Pulse".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Enable:BOOL:=TRUE; OnTimeS:REAL:=0.03; OffTimeS:REAL:=0.02; CycleTimeS:REAL:=0.01; Reset:BOOL; Q,Running,Rising,Falling,Valid:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(5);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_PULSE_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn average_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.4.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn average_release_preserves_both_previous_exports_and_project_version() {
    let temp = Temp::new();
    let old = ramping_package();
    let new = average_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(new.sources.len(), 4);
    assert_eq!(&new.sources[..3], &old.sources[..]);
    let mut project = fresh();
    project.add_library(&old).unwrap();
    let before = project.project_text().unwrap();
    assert!(project.add_library(&new).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let mut latest = fresh();
    latest.add_library(&new).unwrap();
    let path = temp.0.join("Ramp.procerion");
    fs::write(&path, latest.project_text().unwrap()).unwrap();
    let (_, _, _, _, objects, _, _) = latest.prepare_project(&path).unwrap();
    assert_eq!(objects.len(), 4);
    assert!(objects
        .iter()
        .all(|o| o.library.as_ref().unwrap().version == "0.4.0"));
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_average_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = average_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/0.4.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 4, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_MOVING_AVERAGE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 4);
        assert_eq!(definition.outputs().count(), 4);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-average-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Average passed"));
        let mut program = objects::Object::new(
            None,
            "AverageDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Average".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Input:REAL:=10.0; WindowSize:INT:=4; Enable:BOOL:=TRUE; Reset:BOOL; Value:REAL; Valid,Full:BOOL; Samples:INT; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(4);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_AVERAGE_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn rate_limit_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.5.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn rate_limit_release_preserves_both_previous_exports_and_project_version() {
    let temp = Temp::new();
    let old = average_package();
    let new = rate_limit_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(new.sources.len(), 5);
    assert_eq!(&new.sources[..4], &old.sources[..]);
    let mut project = fresh();
    project.add_library(&old).unwrap();
    let before = project.project_text().unwrap();
    assert!(project.add_library(&new).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let mut latest = fresh();
    latest.add_library(&new).unwrap();
    let path = temp.0.join("Ramp.procerion");
    fs::write(&path, latest.project_text().unwrap()).unwrap();
    let (_, _, _, _, objects, _, _) = latest.prepare_project(&path).unwrap();
    assert_eq!(objects.len(), 5);
    assert!(objects
        .iter()
        .all(|o| o.library.as_ref().unwrap().version == "0.5.0"));
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_rate_limit_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = rate_limit_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/0.5.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 5, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_RATE_LIMITER")
            .unwrap();
        assert_eq!(definition.inputs.len(), 7);
        assert_eq!(definition.outputs().count(), 3);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-rate-limit-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Rate limit passed"));
        let mut program = objects::Object::new(
            None,
            "RateLimitDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "RateLimit".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Target:REAL:=100.0; RisePerS:REAL:=2.0; FallPerS:REAL:=4.0; CycleTimeS:REAL:=0.1; InitialValue:REAL:=10.0; Enable:BOOL:=TRUE; Reset:BOOL; Value:REAL; Valid,Busy:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(5);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_RATE_LIMIT_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn sensor_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.6.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn sensor_release_preserves_both_previous_exports_and_project_version() {
    let temp = Temp::new();
    let old = rate_limit_package();
    let new = sensor_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(new.sources.len(), 6);
    assert_eq!(&new.sources[..5], &old.sources[..]);
    let mut project = fresh();
    project.add_library(&old).unwrap();
    let before = project.project_text().unwrap();
    assert!(project.add_library(&new).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let mut latest = fresh();
    latest.add_library(&new).unwrap();
    let path = temp.0.join("Ramp.procerion");
    fs::write(&path, latest.project_text().unwrap()).unwrap();
    let (_, _, _, _, objects, _, _) = latest.prepare_project(&path).unwrap();
    assert_eq!(objects.len(), 6);
    assert!(objects
        .iter()
        .all(|o| o.library.as_ref().unwrap().version == "0.6.0"));
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_sensor_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = sensor_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/signal-processing/0.6.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 6, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_SENSOR_VALIDATION")
            .unwrap();
        assert_eq!(definition.inputs.len(), 5);
        assert_eq!(definition.outputs().count(), 8);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-sensor-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Sensor validation passed"));
        let mut program = objects::Object::new(
            None,
            "SensorValidationDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "SensorCheck".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Input:REAL:=12.0; MinValid:REAL:=4.0; MaxValid:REAL:=20.0; Enable:BOOL:=TRUE; SensorFault:BOOL; Value:REAL; Valid,Fault,BelowMin,AboveMax,NonFinite,ExternalFault,ConfigurationError:BOOL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(6);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_SENSOR_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn control_package() -> Package {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.1.0/library.toml")).unwrap()
}
#[test]
fn control_package_coexists_and_roundtrips_independent_locks() {
    let temp = Temp::new();
    let packages = [control_package(), sensor_package(), pulse_package(), energy_package()];
    let mut project = fresh();
    for package in &packages {
        package.install(&temp.0).unwrap();
        project.add_library(package).unwrap();
    }
    assert_eq!(installed(&temp.0).unwrap().len(), 4);
    assert_eq!(project.objects.len(), 13);
    let before = project.project_text().unwrap();
    assert!(project.add_library(&packages[0]).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let path = temp.0.join("Control.procerion");
    fs::write(&path, &before).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), project.objects.len());
    for (old, new) in project.objects.iter().zip(&restored) {
        assert_eq!(old.library, new.library);
        assert_eq!(old.source, new.source);
    }
    assert_eq!(restored[0].library.as_ref().unwrap().id, "org.procerion.library.control");
}
#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_lead_lag_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = control_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/control/0.1.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 1, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_LEAD_LAG")
            .unwrap();
        assert_eq!(definition.inputs.len(), 8);
        assert_eq!(definition.outputs().count(), 7);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-lead-lag-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Lead lag passed"));
        let mut program = objects::Object::new(
            None,
            "LeadLagDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "PumpGroup".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Demand:INT:=1; AvailableA,AvailableB,AutoAlternate,InitialLeadA,Enable:BOOL:=TRUE; Rotate,Reset:BOOL; RunA,RunB,LeadA,Valid,UnmetDemand,RotationPending:BOOL; CommandedCount:INT; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(1);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_LEAD_LAG_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn schedule_package() -> Package {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/control/0.2.0/library.toml")).unwrap()
}
#[test]
fn schedule_release_preserves_lead_lag_and_previous_project_lock() {
    let temp = Temp::new();
    let old = control_package();
    let new = schedule_package();
    old.install(&temp.0).unwrap(); new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(new.sources.len(), 2);
    assert_eq!(&new.sources[..1], &old.sources[..]);
    let mut project = fresh();project.add_library(&old).unwrap();
    let before = project.project_text().unwrap();
    assert!(project.add_library(&new).is_err());
    assert_eq!(before, project.project_text().unwrap());
    let mut latest = fresh();latest.add_library(&new).unwrap();
    let path = temp.0.join("Schedule.procerion");
    fs::write(&path, latest.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = latest.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 2);
    for (old, new) in latest.objects.iter().zip(&restored) { assert_eq!(old.library, new.library);assert_eq!(old.source, new.source); }
}
#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_schedule_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = schedule_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/control/0.2.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 2, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_SCHEDULE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 7);
        assert_eq!(definition.outputs().count(), 5);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-schedule-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("Schedule passed"));
        let mut program = objects::Object::new(
            None,
            "ScheduleDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "WeekProgram".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR Weekday:INT:=1; MinuteOfDay:INT:=510; DaysMask:INT:=31; StartMinute:INT:=480; EndMinute:INT:=1020; TimeValid,Enable:BOOL:=TRUE; Active,Valid,TimeFault,ConfigurationError:BOOL; MinutesToChange:INT; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(2);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_SCHEDULE_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn state_machine_package() -> Package {
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/foundation/0.6.0/library.toml"),
    )
    .unwrap()
}
#[test]
fn state_machine_release_preserves_previous_blocks_and_old_version_lock() {
    let temp = Temp::new();
    let old = pulse_package();
    let new = state_machine_package();
    old.install(&temp.0).unwrap();
    new.install(&temp.0).unwrap();
    assert_eq!(installed(&temp.0).unwrap().len(), 2);
    assert_eq!(&old.sources[..], &new.sources[..5]);
    let mut original = fresh();
    original.add_library(&old).unwrap();
    let before = original.project_text().unwrap();
    assert!(original.add_library(&new).is_err());
    assert_eq!(before, original.project_text().unwrap());
    let mut project = fresh();
    project.add_library(&new).unwrap();
    let path = temp.0.join("Alarm.procerion");
    fs::write(&path, project.project_text().unwrap()).unwrap();
    let (_, _, _, _, restored, _, _) = project.prepare_project(&path).unwrap();
    assert_eq!(restored.len(), 6);
    for (a, b) in project.objects.iter().zip(restored.iter()) {
        assert_eq!(a.library, b.library);
        assert_eq!(b.library.as_ref().unwrap().version, "0.6.0");
    }
}

#[test]
#[ignore = "requires installed compiler, C++ toolchain and PROCERION_TEST_ROOT; run in isolation"]
fn real_state_machine_library_builds_in_st_and_fbd_and_executes_offline() {
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
    let result = std::panic::catch_unwind(|| {
        let package = state_machine_package();
        if let Ok(root) = std::env::var("PROCERION_LIBRARY_INSTALL_ROOT") {
            package.install(Path::new(&root)).unwrap();
        }
        let mut studio = fresh();
        studio.add_library(&package).unwrap();
        studio.source = include_str!("../../../libraries/foundation/0.6.0/Main.st").into();
        studio.update_project_fbs(&egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (definitions, message) = studio.project_fb_definitions();
        assert_eq!(definitions.len(), 6, "{message}");
        let definition = definitions
            .iter()
            .find(|d| d.type_name == "FB_STATE_MACHINE")
            .unwrap();
        assert_eq!(definition.inputs.len(), 9);
        assert_eq!(definition.outputs().count(), 6);
        studio.active = Tab::Main;
        let artifact = crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        let generated = fs::read_dir(Path::new(&artifact.zip).parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("generated"))
            .find(|path| path.is_dir())
            .unwrap();
        let run = std::process::Command::new("node")
            .arg("scripts/run-native-check.mjs")
            .arg(generated)
            .arg("scripts/library-state-machine-native-harness.cpp")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(String::from_utf8_lossy(&run.stdout).contains("State machine passed"));
        let mut program = objects::Object::new(
            None,
            "StateMachineDiagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        let graph = &mut program.fbd.document.networks[0].graph;
        let template = crate::fbd::Graph::default().blocks.remove(0);
        graph.blocks.clear();
        graph.wires.clear();
        let mut fb = template.clone();
        fb.id = 1;
        fb.kind = crate::fbd::BlockKind::UserFb;
        fb.name = "Sequence".into();
        fb.user_fb = Some(definition.clone());
        fb.signal_type = definition.output.kind;
        fb.x = 350.;
        fb.y = 100.;
        graph.blocks.push(fb);
        for (pin, port) in definition.inputs.iter().enumerate() {
            let mut input = template.clone();
            input.id = 10 + pin as u64;
            input.kind = crate::fbd::BlockKind::Input;
            input.name = port.name.clone();
            input.binding = port.name.clone();
            input.signal_type = port.kind;
            input.x = 40.;
            input.y = pin as f32 * 100.;
            graph.blocks.push(input);
            graph
                .connect(crate::fbd::Wire {
                    from: 10 + pin as u64,
                    from_pin: 0,
                    to: 1,
                    pin,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        for (pin, port) in definition.outputs().enumerate() {
            let mut output = template.clone();
            output.id = 30 + pin as u64;
            output.kind = crate::fbd::BlockKind::Output;
            output.name = port.name.clone();
            output.binding = port.name.clone();
            output.signal_type = port.kind;
            output.x = 700.;
            output.y = pin as f32 * 110.;
            graph.blocks.push(output);
            graph
                .connect(crate::fbd::Wire {
                    from: 1,
                    from_pin: pin,
                    to: 30 + pin as u64,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                })
                .unwrap();
        }
        program.declarations="VAR RequestedState:INT:=1; InitialState:INT:=0; MaxState:INT:=7; Request,Reset:BOOL; Allowed,Enable:BOOL:=TRUE; TimeoutS:REAL:=0.3; CycleTimeS:REAL:=0.1; State:INT; Entered,TimedOut,Rejected,Valid:BOOL; ElapsedS:REAL; END_VAR".into();
        studio.objects.push(program);
        studio.active = Tab::Object(6);
        crate::build::compile(studio.active_build_source().unwrap()).unwrap();
        if let Ok(path) = std::env::var("PROCERION_STATE_MACHINE_DEMO_TARGET") {
            let path = Path::new(&path);
            assert!(!path.exists(), "Demo target already exists");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, studio.project_text().unwrap()).unwrap();
        }
    });
    std::env::set_current_dir(previous).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}
