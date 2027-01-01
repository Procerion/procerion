//! The whole workflow against Procerion Runtime, as a user does it in Studio: create a
//! project from each template with Procerion Runtime as the controller, build it with the
//! installed adapter, deploy it to a real runtime process and read every symbol back.
//!
//! Needs the tools, so it is ignored by default. Run with
//! `cargo test --offline workflow -- --ignored` after setting `PROCERION_COMPILER`
//! (STruC++ 0.8.1) and `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX`, and after
//! `cargo build --release -p procerion-runtime` in the repository root.
use super::*;
use plc_runtime_client::{ConnectOptions, RpcClient, RunState};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// A Procerion Runtime process on a free loopback port with plaintext control, and a
/// one-off password that only lives in this test's memory and the child's environment.
struct Runtime {
    child: Child,
    endpoint: String,
    password: String,
    directory: PathBuf,
}

impl Runtime {
    fn start() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let executable = root.join("target/release/procerion-runtime.exe");
        assert!(
            executable.is_file(),
            "build the runtime: cargo build --release -p procerion-runtime"
        );
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let directory =
            std::env::temp_dir().join(format!("procerion-workflow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("runtime.json"),
            format!(r#"{{"programs_dir":"programs","io":{{"kind":"simulated"}},"control":{{"listen":"127.0.0.1:{port}","plaintext_loopback":true}}}}"#),
        )
        .unwrap();
        let password = format!("workflow-{}-{}", std::process::id(), port);
        let child = Command::new(executable)
            .arg("--config")
            .arg(directory.join("runtime.json"))
            .env("PROCERION_RUNTIME_USER", "lab")
            .env("PROCERION_RUNTIME_PASSWORD", &password)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                std::time::Instant::now() < deadline,
                "the runtime did not open its control port"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Self {
            child,
            endpoint: format!("tcp://127.0.0.1:{port}"),
            password,
            directory,
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn tools() -> bool {
    std::env::var_os("PROCERION_COMPILER").is_some()
        && (std::env::var_os("PROCERION_ZIG").is_some()
            || std::env::var_os("PROCERION_VCVARS").is_some()
            || std::env::var_os("PROCERION_CXX").is_some())
}

/// The template's choices with Procerion Runtime as the only controller, or `None` when the
/// template has no Procerion Runtime entry (offline-only templates).
fn procerion_choices(template: &project_templates::Template) -> Option<project_templates::Choices> {
    let entry = template
        .manifest
        .hardware
        .iter()
        .find(|h| h.package == "org.procerion.runtime" && h.model == "procerion-runtime")?;
    let mut choices = project_templates::Choices::defaults(&template.manifest);
    choices.hardware.clear();
    choices.hardware.insert(entry.id.clone());
    Some(choices)
}

#[test]
#[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
fn every_template_builds_deploys_and_reads_on_the_procerion_runtime() {
    assert!(
        tools(),
        "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let models = catalog.models();
    let package = catalog
        .packages
        .iter()
        .find(|p| p.id == "org.procerion.runtime")
        .unwrap();
    let adapter = package
        .executable()
        .expect("install the adapter: scripts/build-procerion-adapter.ps1");
    let (templates, errors) = project_templates::discover(&root.join("templates"));
    assert!(errors.is_empty(), "{errors:?}");
    let runtime = Runtime::start();
    let mut client = RpcClient::spawn(&adapter).unwrap();
    client
        .connect(ConnectOptions {
            endpoint: runtime.endpoint.clone(),
            username: "lab".into(),
            password: runtime.password.clone(),
            ca_pem: None,
            allow_loopback_http: true,
        })
        .unwrap();
    let mut failures = Vec::new();
    let mut tested = Vec::new();
    let mut skipped = Vec::new();
    for template in &templates {
        let Some(choices) = procerion_choices(template) else {
            skipped.push(template.manifest.name.clone());
            continue;
        };
        let name = template.manifest.name.clone();
        let result = (|| -> Result<usize, String> {
            let prepared = template.prepare(&choices, &models)?;
            let mut studio = Studio::new();
            studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
            studio.apply_project_template(prepared);
            let source = studio.configured_build_source()?;
            let task = studio.current_runtime().task.clone();
            let artifact = crate::build::compile_with_toolchain(
                source,
                task,
                None,
                &adapter,
                package.toolchain().unwrap(),
                None,
                Vec::new(),
                |_| {},
            )?;
            let snapshot = client
                .deploy(
                    &plc_runtime_client::Artifact {
                        path: artifact.zip.clone(),
                        sha256: artifact.sha256.clone(),
                        program: artifact.md5.clone(),
                    },
                    |_| {},
                )
                .map_err(|e| format!("deploy: {e}"))?;
            if snapshot.state != RunState::Running {
                return Err(format!("runtime state after deploy: {:?}", snapshot.state));
            }
            let symbols = plc_studio::watch_data::symbols(&artifact.variables);
            if symbols.is_empty() {
                return Err("the build has no readable symbols for Watch".into());
            }
            let values = client
                .read(&artifact.md5, &symbols)
                .map_err(|e| format!("read: {e}"))?;
            if values.len() != symbols.len() {
                return Err("Watch did not get one value per symbol".into());
            }
            // Force from Watch: the starter's `Lamp := Enable` is held TRUE while Enable is
            // FALSE, then released.
            if template.manifest.id == "org.procerion.runtime-starter" {
                force_and_release(&mut client, &artifact.md5, &symbols)?;
                hmi_command_writes(&mut client, &adapter, &runtime, &artifact.md5, &symbols)?;
                preview_writes(&mut client, &adapter, &runtime, &artifact, &symbols)?;
            }
            if template.manifest.id == "org.procerion.hvac-starter" {
                hmi_input_writes(&mut client, &adapter, &runtime, &artifact.md5, &symbols)?;
            }
            Ok(symbols.len())
        })();
        match result {
            Ok(count) => tested.push(format!("{name}: {count} symbols")),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    // ST, FBD and Ladder programs in one task, as the editors generate them.
    {
        let studio = crate::build_workflow::tests::ladder_fixture();
        let result = (|| -> Result<usize, String> {
            let source = studio.configured_build_source()?;
            let artifact = crate::build::compile_with_toolchain(
                source,
                studio.current_runtime().task.clone(),
                None,
                &adapter,
                package.toolchain().unwrap(),
                None,
                Vec::new(),
                |_| {},
            )?;
            client
                .deploy(
                    &plc_runtime_client::Artifact {
                        path: artifact.zip.clone(),
                        sha256: artifact.sha256.clone(),
                        program: artifact.md5.clone(),
                    },
                    |_| {},
                )
                .map_err(|e| format!("deploy: {e}"))?;
            let symbols = plc_studio::watch_data::symbols(&artifact.variables);
            let paths: Vec<_> = symbols.iter().map(|s| s.path.to_uppercase()).collect();
            for expected in ["FEED", "DIAGRAM", "LADDER"] {
                if !paths.iter().any(|p| p.contains(expected)) {
                    return Err(format!(
                        "no Watch symbol from the {expected} program: {paths:?}"
                    ));
                }
            }
            client
                .read(&artifact.md5, &symbols)
                .map_err(|e| format!("read: {e}"))?;
            Ok(symbols.len())
        })();
        match result {
            Ok(count) => tested.push(format!("ST + FBD + Ladder task: {count} symbols")),
            Err(error) => failures.push(format!("ST + FBD + Ladder task: {error}")),
        }
    }
    // I/O from Device view: a GVL with located K-bus variables that Main uses without
    // declaring them. Watch reads the globals, and a forced input reaches the output.
    if let Some(template) = templates
        .iter()
        .find(|t| t.manifest.id == "org.procerion.runtime-starter")
    {
        let result = (|| -> Result<usize, String> {
            let prepared = template.prepare(&procerion_choices(template).unwrap(), &models)?;
            let mut studio = Studio::new();
            studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
            studio.apply_project_template(prepared);
            studio.source = "PROGRAM Main\nR1_S3_DO1 := R1_S1_DI1;\nEND_PROGRAM\n".into();
            let mut gvl = crate::objects::Object::new(
                studio.main_owner,
                "IO_R1".into(),
                crate::objects::Kind::Gvl,
                crate::objects::Language::St,
                "BOOL",
            );
            gvl.source = "VAR_GLOBAL\n    R1_S1_DI1 AT %IX1032.0 : BOOL; (* slot 1 DI 2 (0x8201) DI1 *)\n    \
                          R1_S3_DO1 AT %QX1024.0 : BOOL; (* slot 3 DO 2 (0x8202) DO1 *)\nEND_VAR\n"
                .into();
            studio.objects.push(gvl);
            let source = studio.configured_build_source()?;
            let artifact = crate::build::compile_with_toolchain(
                source,
                studio.current_runtime().task.clone(),
                None,
                &adapter,
                package.toolchain().unwrap(),
                None,
                Vec::new(),
                |_| {},
            )?;
            client
                .deploy(
                    &plc_runtime_client::Artifact {
                        path: artifact.zip.clone(),
                        sha256: artifact.sha256.clone(),
                        program: artifact.md5.clone(),
                    },
                    |_| {},
                )
                .map_err(|e| format!("deploy: {e}"))?;
            let symbols = plc_studio::watch_data::symbols(&artifact.variables);
            force_follows(&mut client, &artifact.md5, &symbols, "R1_S1_DI1", "R1_S3_DO1")?;
            hmi_follows(
                &mut client,
                &adapter,
                &runtime,
                &artifact.md5,
                &symbols,
                "R1_S1_DI1",
                "R1_S3_DO1",
            )?;
            preview_follows(&mut client, &adapter, &runtime, &artifact, &symbols)?;
            Ok(symbols.len())
        })();
        match result {
            Ok(count) => tested.push(format!("GVL with located I/O: {count} symbols")),
            Err(error) => failures.push(format!("GVL with located I/O: {error}")),
        }
    }
    eprintln!(
        "tested:\n  {}\nwithout Procerion Runtime: {skipped:?}",
        tested.join("\n  ")
    );
    assert!(failures.is_empty(), "failed:\n{}", failures.join("\n\n"));
    assert!(
        tested.len() >= 7,
        "too few templates offer Procerion Runtime: {tested:?}"
    );
}

/// Commands in the designer's live preview: Studio's own runtime connection writes the
/// starter's Enable once (`visu_write`), the answer comes back, and Lamp follows.
fn preview_writes(
    client: &mut RpcClient,
    adapter: &Path,
    runtime: &Runtime,
    artifact: &crate::build::Artifact,
    symbols: &[plc_runtime_client::Symbol],
) -> Result<(), String> {
    use plc_runtime_client::IecValue;
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or(format!("no Watch symbol {name}"))
    };
    let (enable, lamp) = (find(".ENABLE")?, find(".LAMP")?);
    let ctx = egui::Context::default();
    let mut panel = runtime::RuntimePanel::default();
    panel.connect_for_test(
        adapter.to_path_buf(),
        ConnectOptions {
            endpoint: runtime.endpoint.clone(),
            username: "lab".into(),
            password: runtime.password.clone(),
            ca_pem: None,
            allow_loopback_http: true,
        },
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !panel.visu_write_ready() {
        panel.poll(&ctx);
        if std::time::Instant::now() > deadline {
            return Err(format!("Studio did not connect: {}", panel.status_message()));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panel.use_build_for_test(artifact.clone());
    for (value, on) in [("TRUE", true), ("FALSE", false)] {
        panel.visu_write(&enable.path.to_lowercase(), value, false)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let answer = loop {
            panel.poll(&ctx);
            if let Some(answer) = panel.take_visu_write_result() {
                break answer;
            }
            if std::time::Instant::now() > deadline {
                return Err("the preview write got no answer".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        answer.map_err(|error| format!("preview write {value}: {error}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let read = client.read(&artifact.md5, std::slice::from_ref(&lamp)).map_err(|e| format!("read: {e}"))?[0].clone();
            if read == IecValue::Bool(on) {
                break;
            }
            if std::time::Instant::now() > deadline {
                return Err(format!("Lamp stayed {read:?} after the preview wrote Enable := {value}"));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    Ok(())
}

/// Operator input: an HMI sets the HVAC setpoint (REAL) through a writing gateway within the
/// design's limits, and a value outside them is refused.
fn hmi_input_writes(
    client: &mut RpcClient,
    adapter: &Path,
    runtime: &Runtime,
    program: &str,
    symbols: &[plc_runtime_client::Symbol],
) -> Result<(), String> {
    use plc_runtime_client::IecValue;
    use plc_studio::hmi_gateway::{single_hmi, Config, Gateway, RuntimeSource};
    use plc_studio::hmi_link::{CommandAction, GatewayLink, LinkEvent};
    use plc_studio::visu_design::{Design, Input, Kind, Preset, Widget};
    // Main's own Setpoint, not the function block input Demo.Setpoint that Main assigns.
    let setpoint = symbols
        .iter()
        .filter(|s| s.path.to_uppercase().ends_with(".SETPOINT") && s.kind == "REAL")
        .min_by_key(|s| s.path.matches('.').count())
        .cloned()
        .ok_or("no REAL Setpoint symbol")?;
    let mut design = Design::default();
    let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
    numeric.preset.binding = setpoint.path.clone();
    numeric.preset.input = Some(Input { min: "15".into(), max: "28".into(), ..Default::default() });
    design.widgets.push(numeric);
    design.validate()?;
    let table = plc_runtime_client::SymbolTable {
        schema_version: 1,
        runtime: "org.procerion.runtime".into(),
        program: program.into(),
        symbols: symbols.to_vec(),
        retained: None,
    };
    let paths = plc_studio::hmi_gateway::bound_paths(&design);
    let (bound, _) = table.resolve(paths.iter().map(String::as_str));
    let options = ConnectOptions {
        endpoint: runtime.endpoint.clone(),
        username: "lab".into(),
        password: runtime.password.clone(),
        ca_pem: None,
        allow_loopback_http: true,
    };
    let token = "workflow-test-token-0123".to_string();
    let gateway = Gateway::start(
        Config {
            tls: None,
            listen: "127.0.0.1:0".parse().unwrap(),
            token: Some(token.clone()),
            interval: std::time::Duration::from_millis(100),
            journal: None,
            hmis: single_hmi(design),
            writes: true,
        },
        Box::new(RuntimeSource::new(adapter.to_path_buf(), options, &table, bound)),
    )?;
    let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "workflow test", || {});
    let mut events = Vec::new();
    let mut wait = |done: &dyn Fn(&LinkEvent) -> bool| -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            for event in link.poll() {
                let hit = done(&event);
                events.push(format!("{event:?}"));
                if hit {
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(format!("the HMI waited in vain; events: {events:?}"))
    };
    let result = (|| {
        wait(&|event| matches!(event, LinkEvent::Status { online: true, .. }))?;
        link.command(1, &setpoint.path, CommandAction::Input, "22.5");
        wait(&|event| matches!(event, LinkEvent::CommandResult { id: 1, ok: true, .. }))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let value = client.read(program, std::slice::from_ref(&setpoint)).map_err(|e| format!("read: {e}"))?[0].clone();
            if value == IecValue::Real(22.5) {
                break;
            }
            if std::time::Instant::now() > deadline {
                return Err(format!("Setpoint reads {value:?} after the HMI set 22.5"));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        link.command(2, &setpoint.path, CommandAction::Input, "40");
        wait(&|event| matches!(event, LinkEvent::CommandResult { id: 2, ok: false, .. }))?;
        let value = client.read(program, std::slice::from_ref(&setpoint)).map_err(|e| format!("read: {e}"))?[0].clone();
        if value != IecValue::Real(22.5) {
            return Err(format!("a refused value changed Setpoint to {value:?}"));
        }
        Ok(())
    })();
    gateway.stop();
    result
}

/// Command buttons: an HMI sets and resets the starter's Enable through a gateway started
/// with writes allowed, and the program's Lamp follows on the runtime.
fn hmi_command_writes(
    client: &mut RpcClient,
    adapter: &Path,
    runtime: &Runtime,
    program: &str,
    symbols: &[plc_runtime_client::Symbol],
) -> Result<(), String> {
    use plc_runtime_client::IecValue;
    use plc_studio::hmi_gateway::{single_hmi, Config, Gateway, RuntimeSource};
    use plc_studio::hmi_link::{CommandAction, GatewayLink, LinkEvent};
    use plc_studio::visu_design::{Command, CommandKind, Design, Kind, PanelAction, Preset, Widget};
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or(format!("no Watch symbol {name}"))
    };
    let (enable, lamp) = (find(".ENABLE")?, find(".LAMP")?);
    let mut design = Design::default();
    for kind in [CommandKind::Set, CommandKind::Reset] {
        let mut button = Widget::new(Preset::builtin(Kind::Button), 0, design.canvas);
        button.preset.actions = vec![PanelAction {
            label: format!("{kind:?}"),
            command: Some(Command { path: enable.path.clone(), kind, ..Default::default() }),
            ..Default::default()
        }];
        design.widgets.push(button);
    }
    let table = plc_runtime_client::SymbolTable {
        schema_version: 1,
        runtime: "org.procerion.runtime".into(),
        program: program.into(),
        symbols: symbols.to_vec(),
        retained: None,
    };
    let paths = plc_studio::hmi_gateway::bound_paths(&design);
    let (bound, missing) = table.resolve(paths.iter().map(String::as_str));
    if !missing.is_empty() {
        return Err(format!("the symbol table lacks {missing:?}"));
    }
    let options = ConnectOptions {
        endpoint: runtime.endpoint.clone(),
        username: "lab".into(),
        password: runtime.password.clone(),
        ca_pem: None,
        allow_loopback_http: true,
    };
    let token = "workflow-test-token-0123".to_string();
    let gateway = Gateway::start(
        Config {
            tls: None,
            listen: "127.0.0.1:0".parse().unwrap(),
            token: Some(token.clone()),
            interval: std::time::Duration::from_millis(100),
            journal: None,
            hmis: single_hmi(design),
            writes: true,
        },
        Box::new(RuntimeSource::new(adapter.to_path_buf(), options, &table, bound)),
    )?;
    let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "workflow test", || {});
    let mut events = Vec::new();
    let mut wait = |done: &dyn Fn(&LinkEvent) -> bool| -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            for event in link.poll() {
                let hit = done(&event);
                events.push(format!("{event:?}"));
                if hit {
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(format!("the HMI waited in vain; events: {events:?}"))
    };
    wait(&|event| matches!(event, LinkEvent::Status { online: true, .. }))?;
    let lamp_is = |client: &mut RpcClient, on: bool| -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let value = client.read(program, std::slice::from_ref(&lamp)).map_err(|e| format!("read: {e}"))?[0].clone();
            if value == IecValue::Bool(on) {
                return Ok(());
            }
            if std::time::Instant::now() > deadline {
                return Err(format!("Lamp stayed {value:?} after the command"));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    let result = (|| {
        link.command(1, &enable.path, CommandAction::Set, "");
        wait(&|event| matches!(event, LinkEvent::CommandResult { id: 1, ok: true, .. }))?;
        lamp_is(client, true)?;
        link.command(2, &enable.path, CommandAction::Reset, "");
        wait(&|event| matches!(event, LinkEvent::CommandResult { id: 2, ok: true, .. }))?;
        lamp_is(client, false)
    })();
    gateway.stop();
    result
}

/// The designer's live preview: Studio's own runtime connection reads the bound output
/// through Watch (`visu_live`), and the preview value follows a forced input.
fn preview_follows(
    client: &mut RpcClient,
    adapter: &Path,
    runtime: &Runtime,
    artifact: &crate::build::Artifact,
    symbols: &[plc_runtime_client::Symbol],
) -> Result<(), String> {
    use plc_runtime_client::{IecValue, WriteMode, WriteTarget};
    use plc_studio::visu_signals::Signal;
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or(format!("no Watch symbol {name}"))
    };
    let input = find("R1_S1_DI1")?;
    let output = find("R1_S3_DO1")?.path;
    let ctx = egui::Context::default();
    let mut panel = runtime::RuntimePanel::default();
    panel.connect_for_test(
        adapter.to_path_buf(),
        ConnectOptions {
            endpoint: runtime.endpoint.clone(),
            username: "lab".into(),
            password: runtime.password.clone(),
            ca_pem: None,
            allow_loopback_http: true,
        },
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !panel.connected() {
        panel.poll(&ctx);
        if std::time::Instant::now() > deadline {
            return Err(format!("Studio did not connect: {}", panel.status_message()));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panel.use_build_for_test(artifact.clone());
    let binding = "r1_s3_do1 binding".to_string();
    let paths = vec![(binding.clone(), output.to_lowercase())];
    let wait = |panel: &mut runtime::RuntimePanel, value: &str| -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            panel.poll(&ctx);
            let live = panel.visu_live(&paths);
            if live.current && live.values.get(&binding) == Some(&Signal::Text(value.into())) {
                return Ok(());
            }
            if std::time::Instant::now() > deadline {
                return Err(format!(
                    "the preview never showed {value}: {:?} · {}",
                    live.values, live.status
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    wait(&mut panel, "FALSE")?;
    client
        .write(&artifact.md5, WriteMode::Force, vec![WriteTarget::with_value(input.clone(), IecValue::Bool(true))?])
        .map_err(|e| format!("force: {e}"))?;
    let result = wait(&mut panel, "TRUE");
    // Keep following: the input changes every half second while Studio also asks for the
    // runtime's status every 3 s, as it does while a helper service is down (the KNX gateway
    // without a bus). Each change must reach the preview quickly, and keep doing so.
    // Status answers take 1.5 s, as on a remote controller over TLS.
    runtime::STATUS_DELAY_MS.store(1500, std::sync::atomic::Ordering::Relaxed);
    let soak = (|| -> Result<std::time::Duration, String> {
        let mut slowest = std::time::Duration::ZERO;
        let mut asked = std::time::Instant::now();
        for step in 0..16 {
            let on = step % 2 == 0;
            let value = if on { "FALSE" } else { "TRUE" };
            client
                .write(&artifact.md5, WriteMode::Force, vec![WriteTarget::with_value(input.clone(), IecValue::Bool(!on))?])
                .map_err(|e| format!("force: {e}"))?;
            let started = std::time::Instant::now();
            loop {
                if asked.elapsed() >= std::time::Duration::from_secs(3) {
                    panel.refresh_status();
                    asked = std::time::Instant::now();
                }
                panel.poll(&ctx);
                let live = panel.visu_live(&paths);
                if live.values.get(&binding) == Some(&Signal::Text(value.into())) {
                    break;
                }
                if started.elapsed() > std::time::Duration::from_secs(1) {
                    return Err(format!(
                        "step {step}: the preview did not show {value} within 1 s: {:?} · {}",
                        live.values, live.status
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            slowest = slowest.max(started.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        Ok(slowest)
    })();
    runtime::STATUS_DELAY_MS.store(0, std::sync::atomic::Ordering::Relaxed);
    client
        .write(&artifact.md5, WriteMode::Release, vec![WriteTarget::release(input)])
        .map_err(|e| format!("release: {e}"))?;
    result?;
    let slowest = soak?;
    eprintln!("  preview follows the runtime; slowest change {} ms", slowest.as_millis());
    Ok(())
}

/// The HMI path: a gateway reads `output` from the runtime through the adapter, as
/// `procerion-hmi-gateway --symbols` does, and an HMI sees it change when `input` is forced.
fn hmi_follows(
    client: &mut RpcClient,
    adapter: &Path,
    runtime: &Runtime,
    program: &str,
    symbols: &[plc_runtime_client::Symbol],
    input: &str,
    output: &str,
) -> Result<(), String> {
    use plc_runtime_client::{IecValue, WriteMode, WriteTarget};
    use plc_studio::hmi_gateway::{single_hmi, Config, Gateway, RuntimeSource};
    use plc_studio::hmi_link::{GatewayLink, LinkEvent};
    use plc_studio::visu_design::{Design, Kind, Preset, Widget};
    use plc_studio::visu_signals::Signal;
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or(format!("no Watch symbol {name}"))
    };
    let (target, output_path) = (find(input)?, find(output)?.path);
    let mut design = Design::default();
    let mut lamp = Widget::new(Preset::builtin(Kind::Status), 0, design.canvas);
    lamp.preset.binding = output_path.clone();
    design.widgets.push(lamp);
    let table = plc_runtime_client::SymbolTable {
        schema_version: 1,
        runtime: "org.procerion.runtime".into(),
        program: program.into(),
        symbols: symbols.to_vec(),
        retained: None,
    };
    let (bound, missing) = table.resolve([output_path.as_str()]);
    if !missing.is_empty() {
        return Err(format!("the symbol table lacks {missing:?}"));
    }
    let source = RuntimeSource::new(
        adapter.to_path_buf(),
        ConnectOptions {
            endpoint: runtime.endpoint.clone(),
            username: "lab".into(),
            password: runtime.password.clone(),
            ca_pem: None,
            allow_loopback_http: true,
        },
        &table,
        bound,
    );
    let gateway = Gateway::start(
        Config {
            tls: None,
            listen: "127.0.0.1:0".parse().unwrap(),
            token: None,
            interval: std::time::Duration::from_millis(100),
            journal: None,
            writes: false,
            hmis: single_hmi(design),
        },
        Box::new(source),
    )?;
    let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), None, "workflow test", || {});
    let mut seen = Vec::new();
    let mut wait = |value: &str| -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            for event in link.poll() {
                let hit = matches!(&event, LinkEvent::Values { values, .. }
                    if values.iter().any(|(p, v)| p == &output_path && *v == Some(Signal::Text(value.into()))));
                seen.push(format!("{event:?}"));
                if hit {
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(format!("the HMI never saw {output_path} = {value}; events: {seen:?}"))
    };
    wait("FALSE")?;
    client
        .write(program, WriteMode::Force, vec![WriteTarget::with_value(target.clone(), IecValue::Bool(true))?])
        .map_err(|e| format!("force: {e}"))?;
    let result = wait("TRUE");
    client
        .write(program, WriteMode::Release, vec![WriteTarget::release(target)])
        .map_err(|e| format!("release: {e}"))?;
    gateway.stop();
    result
}

/// Forces `input` TRUE as Watch does, waits for `output` to follow, and releases it.
fn force_follows(
    client: &mut RpcClient,
    program: &str,
    symbols: &[plc_runtime_client::Symbol],
    input: &str,
    output: &str,
) -> Result<(), String> {
    use plc_runtime_client::{IecValue, WriteMode, WriteTarget};
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or_else(|| {
                let paths: Vec<_> = symbols.iter().map(|s| s.path.as_str()).collect();
                format!("no Watch symbol {name}: {paths:?}")
            })
    };
    let input = find(input)?;
    let output = find(output)?;
    let target = WriteTarget::with_value(input.clone(), IecValue::Bool(true))?;
    client
        .write(program, WriteMode::Force, vec![target])
        .map_err(|e| format!("force: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let values = client
            .read(program, &[input.clone(), output.clone()])
            .map_err(|e| format!("read: {e}"))?;
        if values[0] == IecValue::Bool(true) && values[1] == IecValue::Bool(true) {
            break;
        }
        if std::time::Instant::now() > deadline {
            return Err(format!("forced {} reads {:?}, {} reads {:?}", input.path, values[0], output.path, values[1]));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    client
        .write(program, WriteMode::Release, vec![WriteTarget::release(input)])
        .map_err(|e| format!("release: {e}"))?;
    Ok(())
}

/// Forces the starter's Lamp through the adapter and the runtime, as Watch does, and
/// releases it again.
fn force_and_release(
    client: &mut RpcClient,
    program: &str,
    symbols: &[plc_runtime_client::Symbol],
) -> Result<(), String> {
    use plc_runtime_client::{IecValue, WriteMode, WriteTarget};
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .ok_or_else(|| format!("no {name} symbol"))
    };
    let lamp = find(".LAMP")?;
    let enable = find(".ENABLE")?;
    let read = |client: &mut RpcClient| -> Result<(IecValue, IecValue), String> {
        let values = client
            .read(program, &[lamp.clone(), enable.clone()])
            .map_err(|e| format!("read: {e}"))?;
        Ok((values[0].clone(), values[1].clone()))
    };
    let target = WriteTarget::with_value(lamp.clone(), IecValue::Bool(true))?;
    client
        .write(program, WriteMode::Force, vec![target])
        .map_err(|e| format!("force: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let (lamp_value, enable_value) = read(client)?;
        if lamp_value == IecValue::Bool(true) && enable_value == IecValue::Bool(false) {
            break;
        }
        if std::time::Instant::now() > deadline {
            return Err(format!("the forced Lamp reads {lamp_value:?}"));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    client
        .write(
            program,
            WriteMode::Release,
            vec![WriteTarget::release(lamp.clone())],
        )
        .map_err(|e| format!("release: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while read(client)?.0 != IecValue::Bool(false) {
        if std::time::Instant::now() > deadline {
            return Err("the released Lamp stayed TRUE".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

/// The assistant's trial build (build_st) runs the real compiler on the project as it is and on
/// a broken candidate, reports both, and leaves the project and the user's build alone.
#[test]
#[ignore = "needs STruC++ and a C++ compiler"]
fn the_assistants_trial_build_uses_the_real_compiler_and_changes_nothing() {
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let models = catalog.models();
    let (templates, _) = project_templates::discover(&root.join("templates"));
    let (template, choices) = templates
        .iter()
        .find_map(|t| procerion_choices(t).map(|c| (t, c)))
        .expect("a template with Procerion Runtime");
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
    studio.apply_project_template(template.prepare(&choices, &models).unwrap());
    let before = studio.source.clone();
    let wait = |receiver: std::sync::mpsc::Receiver<String>| {
        receiver.recv_timeout(std::time::Duration::from_secs(300)).expect("the build finished")
    };
    let report = wait(studio.assistant_start_build(&serde_json::json!({})).unwrap());
    assert!(report.starts_with("Trial build succeeded"), "{report}");
    let broken = format!("{}\nNotDeclared := 1;\n", before.trim_end().trim_end_matches("END_PROGRAM"));
    let broken = format!("{broken}END_PROGRAM\n");
    let report = wait(
        studio
            .assistant_start_build(&serde_json::json!({"name": "Main", "new_source": broken}))
            .unwrap(),
    );
    assert!(report.starts_with("Trial build failed"), "{report}");
    assert!(report.contains("NotDeclared") || report.to_ascii_lowercase().contains("notdeclared"), "{report}");
    assert_eq!(studio.source, before, "the project is unchanged");
    assert!(studio.current_runtime().artifact_for_test().is_none(), "the user's build is unchanged");
}

/// The workflow through Studio's own runtime code, as the buttons drive it: connect, Build (on
/// the panel's worker), Upload build and start, live values, force from Watch with the audit
/// log, and Release all.
#[test]
#[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
fn the_studio_workflow_builds_uploads_watches_and_forces_through_its_runtime_panel() {
    use plc_runtime_client::IecValue;
    use plc_studio::visu_signals::Signal;
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let models = catalog.models();
    let adapter = catalog
        .packages
        .iter()
        .find(|p| p.id == "org.procerion.runtime")
        .unwrap()
        .executable()
        .expect("install the adapter: scripts/build-procerion-adapter.ps1");
    let (templates, _) = project_templates::discover(&root.join("templates"));
    let template = templates
        .iter()
        .find(|t| t.manifest.id == "org.procerion.runtime-starter")
        .expect("the Procerion Runtime starter");
    let runtime = Runtime::start();
    let ctx = egui::Context::default();
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
    studio.apply_project_template(template.prepare(&procerion_choices(template).unwrap(), &models).unwrap());
    let audit = std::env::temp_dir().join(format!("procerion-workflow-audit-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&audit);
    // As in the GUI, Connect is offered once the panel is idle (the template may have queued a
    // check of its own).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while studio.current_runtime().busy() && std::time::Instant::now() < deadline {
        studio.current_runtime_mut().poll(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    studio.current_runtime_mut().connect_for_test(
        adapter,
        ConnectOptions {
            endpoint: runtime.endpoint.clone(),
            username: "lab".into(),
            password: runtime.password.clone(),
            ca_pem: None,
            allow_loopback_http: true,
        },
    );
    let wait = |studio: &mut Studio, what: &str, seconds: u64, done: &dyn Fn(&mut Studio) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        while !done(studio) {
            studio.current_runtime_mut().poll(&ctx);
            assert!(
                std::time::Instant::now() < deadline,
                "{what}: {} (connected {}, can build {})",
                studio.current_runtime().status_message(),
                studio.current_runtime().connected(),
                studio.current_runtime().can_build()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    wait(&mut studio, "connect", 40, &|s| s.current_runtime().connected() && s.current_runtime().can_build());
    // Build, as the toolbar's Build: on the panel's worker thread.
    studio.build_active_program();
    wait(&mut studio, "build", 300, &|s| s.current_runtime().artifact_for_test().is_some() || s.current_runtime().can_build());
    let artifact = studio
        .current_runtime()
        .artifact_for_test()
        .cloned()
        .unwrap_or_else(|| panic!("the build failed: {}", studio.current_runtime().status_message()));
    // Upload build and start.
    studio.current_runtime_mut().deploy_for_test();
    wait(&mut studio, "upload", 30, &|s| {
        s.current_runtime().run_state_for_test() == Some(RunState::Running) && s.current_runtime().can_build()
    });
    let symbols = plc_studio::watch_data::symbols(&artifact.variables);
    let lamp = symbols.iter().find(|s| s.path.to_uppercase().ends_with(".LAMP")).cloned().expect("Lamp");
    let paths = vec![("lamp".to_string(), lamp.path.to_lowercase())];
    let shows = |studio: &mut Studio, value: &str| {
        let live = studio.current_runtime_mut().visu_live(&paths);
        live.current && live.values.get("lamp") == Some(&Signal::Text(value.into()))
    };
    wait(&mut studio, "Lamp reads FALSE", 10, &|s| shows(s, "FALSE"));
    // Force from Watch: logged before it is sent, and listed as forced.
    studio.current_runtime_mut().force_for_test(artifact.md5.clone(), lamp.clone(), IecValue::Bool(true));
    wait(&mut studio, "forced Lamp reads TRUE", 10, &|s| {
        s.current_runtime().is_forced_for_test(&lamp.path) && shows(s, "TRUE")
    });
    studio.current_runtime_mut().release_all_for_test();
    wait(&mut studio, "released Lamp reads FALSE", 10, &|s| {
        !s.current_runtime().is_forced_for_test(&lamp.path) && shows(s, "FALSE")
    });
    let log = std::fs::read_to_string(&audit).expect("the audit log");
    assert!(log.to_lowercase().contains("force") && log.to_lowercase().contains("release"), "{log}");
    assert!(!log.contains(&runtime.password), "the audit log never holds the password");
    let _ = std::fs::remove_file(&audit);

    // KNX: a setup with one input and one output, its declarations put into Main as the KNX
    // tab's "Insert into Main" does, built with the bus files and uploaded while the old
    // program runs. The runtime starts the KNX gateway beside it (no interface answers here).
    let config: crate::knx_setup::Config = toml::from_str(
        "host = \"127.0.0.1:3671\"
         [[points]]
name = \"RoomTemp\"
address = \"1/1/1\"
dpt = \"9.001\"
direction = \"in\"
         [[points]]
name = \"Light\"
address = \"2/0/1\"
dpt = \"1.001\"
direction = \"out\"
",
    )
    .unwrap();
    let (main, _) = config.insert_declarations(&studio.source).unwrap().expect("declarations to add");
    studio.source = main.replacen("END_PROGRAM", "Knx_Light := Knx_RoomTemp > 20.0;
END_PROGRAM", 1);
    studio.current_runtime_mut().knx = Some(config);
    studio.build_active_program();
    wait(&mut studio, "KNX build", 300, &|s| {
        s.current_runtime().can_build()
            && s.current_runtime()
                .artifact_for_test()
                .is_some_and(|a| a.variables.iter().any(|v| v.path.to_uppercase().ends_with("KNX_LIGHT")))
    });
    studio.current_runtime_mut().deploy_for_test();
    wait(&mut studio, "KNX upload", 30, &|s| {
        s.current_runtime().run_state_for_test() == Some(RunState::Running) && s.current_runtime().can_build()
    });
    let knx = studio.current_runtime().artifact_for_test().cloned().unwrap();
    let light = knx.variables.iter().find(|v| v.path.to_uppercase().ends_with("KNX_LIGHT")).unwrap();
    let paths = vec![("light".to_string(), light.path.to_lowercase())];
    wait(&mut studio, "Knx_Light reads FALSE", 10, &|s| {
        let live = s.current_runtime_mut().visu_live(&paths);
        live.current && live.values.get("light") == Some(&Signal::Text("FALSE".into()))
    });
}

/// STRING through the whole chain (plugin API v1.13): the runtime announces it, Watch reads
/// it, a write and a force change it, and the HMI gateway's runtime source reads and writes
/// text with Norwegian letters.
#[test]
#[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
fn strings_are_read_written_and_forced_on_the_procerion_runtime() {
    use plc_runtime_client::{IecValue, WriteMode, WriteTarget};
    use plc_studio::hmi_gateway::{RuntimeSource, Source};
    use plc_studio::visu_signals::Signal;
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let models = catalog.models();
    let package = catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap();
    let adapter = package.executable().expect("install the adapter");
    let (templates, _) = project_templates::discover(&root.join("templates"));
    let template = templates
        .iter()
        .find(|t| t.manifest.id == "org.procerion.runtime-starter")
        .expect("the Procerion Runtime starter");
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
    studio.apply_project_template(template.prepare(&procerion_choices(template).unwrap(), &models).unwrap());
    studio.source = "PROGRAM Main\nVAR\n    Name : STRING := 'Hei';\n    Echo : STRING;\n    Length : INT;\nEND_VAR\nEcho := Name;\nLength := LEN(Name);\nEND_PROGRAM\n".into();
    let source = studio.configured_build_source().unwrap();
    let artifact = crate::build::compile_with_toolchain(
        source,
        studio.current_runtime().task.clone(),
        None,
        &adapter,
        package.toolchain().unwrap(),
        None,
        Vec::new(),
        |_| {},
    )
    .unwrap();
    let symbols = plc_studio::watch_data::symbols(&artifact.variables);
    let find = |name: &str| {
        symbols
            .iter()
            .find(|s| s.path.to_uppercase().ends_with(name))
            .cloned()
            .unwrap_or_else(|| panic!("no symbol {name}: {:?}", symbols.iter().map(|s| (&s.path, &s.kind)).collect::<Vec<_>>()))
    };
    let (name, echo, length) = (find(".NAME"), find(".ECHO"), find(".LENGTH"));
    assert_eq!(name.kind, "STRING");
    let runtime = Runtime::start();
    let options = ConnectOptions {
        endpoint: runtime.endpoint.clone(),
        username: "lab".into(),
        password: runtime.password.clone(),
        ca_pem: None,
        allow_loopback_http: true,
    };
    let mut client = RpcClient::spawn(&adapter).unwrap();
    client.connect(options.clone()).unwrap();
    assert!(client.capabilities().variables.strings, "the runtime announces STRING");
    client
        .deploy(
            &plc_runtime_client::Artifact {
                path: artifact.zip.clone(),
                sha256: artifact.sha256.clone(),
                program: artifact.md5.clone(),
            },
            |_| {},
        )
        .unwrap();
    let program = artifact.md5.clone();
    let read = |client: &mut RpcClient| client.read(&program, &[name.clone(), echo.clone(), length.clone()]).unwrap();
    let until = |client: &mut RpcClient, what: &str, done: &dyn Fn(&[IecValue]) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let values = read(client);
            if done(&values) {
                return values;
            }
            assert!(std::time::Instant::now() < deadline, "{what}: {values:?}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    let text = |s: &str| IecValue::String(s.into());
    until(&mut client, "initial value", &|v| v[0] == text("Hei") && v[1] == text("Hei") && v[2] == IecValue::Int(3));
    // Written once: the program copies it on the next scan.
    let written = "Pumpe ÆØÅ i drift";
    client
        .write(&program, WriteMode::Write, vec![WriteTarget::with_value(name.clone(), text(written)).unwrap()])
        .unwrap();
    until(&mut client, "write", &|v| v[1] == text(written) && v[2] == IecValue::Int(written.len() as i16));
    // Forced: Echo keeps the forced text although the program assigns Name every scan.
    client
        .write(&program, WriteMode::Force, vec![WriteTarget::with_value(echo.clone(), text("Tvunget")).unwrap()])
        .unwrap();
    until(&mut client, "force", &|v| v[1] == text("Tvunget") && v[0] == text(written));
    client.write(&program, WriteMode::Release, vec![WriteTarget::release(echo.clone())]).unwrap();
    until(&mut client, "release", &|v| v[1] == text(written));
    // The HMI gateway's runtime source: reads the text and writes an operator's input.
    let table = plc_runtime_client::SymbolTable {
        schema_version: 1,
        runtime: "org.procerion.runtime".into(),
        program: program.clone(),
        symbols: symbols.clone(),
        retained: None,
    };
    let (bound, missing) = table.resolve([echo.path.as_str(), name.path.as_str()]);
    assert!(missing.is_empty(), "{missing:?}");
    let mut hmi = RuntimeSource::new(adapter.clone(), options, &table, bound);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Ok(signals) = hmi.read() {
            if signals.get(&echo.path) == Some(&Signal::Text(written.into())) {
                break;
            }
        }
        assert!(std::time::Instant::now() < deadline, "the HMI never read the text");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    hmi.write(&name.path, "'Operatør$'s tekst'").unwrap();
    until(&mut client, "HMI write", &|v| v[1] == text("Operatør's tekst"));
}

/// A project's task-bound FBD and Ladder programs: their variables are in the build's symbol
/// table, which the Visu Designer and Watch use. Run with `PROCERION_PROJECT` set to a copy of
/// a `.procerion` file.
#[test]
#[ignore = "needs STruC++, a C++ compiler and PROCERION_PROJECT"]
fn a_projects_ladder_and_fbd_variables_are_in_the_symbol_table() {
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let project = std::env::var_os("PROCERION_PROJECT").expect("PROCERION_PROJECT");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let package = catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap();
    let adapter = package.executable().expect("install the adapter");
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
    assert!(studio.load_project(Path::new(&project)), "{}", studio.project_message);
    studio.active_device = studio.instances.first().map(|d| d.id);
    let source = studio.configured_build_source().unwrap();
    eprintln!("calls: {:?}", studio.current_runtime().task.entries());
    let artifact = crate::build::compile_with_toolchain(
        source,
        studio.current_runtime().task.clone(),
        None,
        &adapter,
        package.toolchain().unwrap(),
        None,
        Vec::new(),
        |_| {},
    )
    .unwrap();
    let paths: Vec<String> = artifact
        .variables
        .iter()
        .map(|v| format!("{} : {}", v.path, v.kind))
        .filter(|p| !p.contains(".S") || p.contains("POU"))
        .collect();
    eprintln!("{} symbols, without I/O: {paths:#?}", artifact.variables.len());
}

/// What the Visu Designer offers from the declarations (before a build) for a project's
/// task-bound programs, FBD and Ladder ones too. Run with `PROCERION_PROJECT`.
#[test]
#[ignore = "needs STruC++ (the language service) and PROCERION_PROJECT"]
fn a_projects_ladder_and_fbd_variables_are_offered_from_their_declarations() {
    use std::io::{BufRead, Write};
    let project = std::env::var_os("PROCERION_PROJECT").expect("PROCERION_PROJECT");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
    assert!(studio.load_project(Path::new(&project)), "{}", studio.project_message);
    studio.active_device = studio.instances.first().map(|d| d.id);
    let source = studio.device_analysis_source().unwrap();
    let mut child = Command::new("node")
        .arg(root.join("scripts/st-language-service.mjs"))
        .arg(root.join(".studio/toolchains/strucpp-0.7.0/node_modules/strucpp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{}", serde_json::json!({"id": 1, "method": "analyze", "source": source})).unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    let report: crate::semantic::Report = serde_json::from_value(reply).unwrap();
    for symbol in report.symbols.iter().filter(|s| s.scope.to_uppercase().starts_with("POU")) {
        eprintln!("{} {} in {} at object {:?} line {}", symbol.kind, symbol.name, symbol.scope, symbol.location.object, symbol.location.line);
    }
    let calls = studio.current_runtime().task.entries();
    let catalog = crate::visu_symbols::Catalog::from_declarations("PLC", &report, &calls, &studio.objects, &studio.source);
    let offered: Vec<&str> = catalog.matches("POU", false).map(|e| e.path.as_str()).collect();
    eprintln!("offered: {offered:?}");
}

/// Simulate (Studio 0.999.124): the panel starts the runtime on this PC, connects, gets the
/// build, uploads it and the program runs; stopping ends the runtime.
#[test]
#[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
fn simulate_starts_connects_builds_uploads_and_stops() {
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let package = catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap().clone();
    let mut panel = runtime::RuntimePanel::default();
    panel.select(package);
    let ctx = egui::Context::default();
    // Selecting a package may check the runtime first.
    for _ in 0..200 {
        panel.poll(&ctx);
        if panel.can_simulate() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(panel.can_simulate());
    let plc = panel.project_settings().endpoint;
    let project = format!("simulation-test-{}", std::process::id());
    panel.start_simulation(&project);
    assert!(panel.simulation.is_some(), "the simulation started");
    let source = "PROGRAM Main\nVAR Count : DINT; END_VAR\nCount := Count + 1;\nEND_PROGRAM\n".to_string();
    let ctx = egui::Context::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    loop {
        panel.poll(&ctx);
        if panel.simulation_wants_build() {
            panel.build_source(source.clone());
            panel.simulation_building();
        }
        match &panel.simulation.as_ref().expect("still simulating").phase {
            crate::simulation::Phase::Running => break,
            crate::simulation::Phase::Failed(error) => panic!("the simulation failed: {error}"),
            _ => {}
        }
        assert!(std::time::Instant::now() < deadline, "the simulation did not reach Running");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(panel.simulation_text().unwrap().contains("127.0.0.1"));
    assert_eq!(panel.project_settings().endpoint, plc, "the PLC's settings are untouched");
    // A simulated instrument beside the PLC's counter in the scope (Studio 0.999.371).
    if catalog.packages.iter().any(|p| p.id == "org.procerion.instruments" && p.directory.join("bin").exists()) {
        record_with_an_instrument(&mut panel, &ctx);
    }
    let port = panel.simulation.as_ref().unwrap().port;
    panel.stop_simulation();
    for _ in 0..40 {
        panel.poll(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(panel.simulation.is_none());
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err(), "the runtime has ended");
    let _ = std::fs::remove_dir_all(crate::simulation::folder(&project));
}

/// Records the running program's counter with the simulated air meter for a few seconds.
fn record_with_an_instrument(panel: &mut runtime::RuntimePanel, ctx: &egui::Context) {
    let count = panel.last_artifact().unwrap().variables.iter().find(|v| v.path.ends_with(".COUNT")).unwrap().clone();
    let frame = |panel: &mut runtime::RuntimePanel| {
        let _ = procerion_ui::preview::run(ctx, egui::RawInput::default(), |ctx| {
            panel.poll(ctx);
            panel.trend_window(ctx);
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    panel.scope.connect_simulated_for_test();
    let since = std::time::Instant::now();
    while panel.scope.channel_count() < 4 {
        frame(panel);
        assert!(since.elapsed().as_secs() < 15, "the instrument did not connect");
    }
    panel.scope_take(&[(count.path.clone(), count.kind.clone())]).unwrap();
    panel.scope.start_for_test();
    let since = std::time::Instant::now();
    while since.elapsed().as_secs() < 5 {
        frame(panel);
    }
    let (rows, filled, apart_ms) = panel.scope.joined_for_test();
    eprintln!("{rows} rows, {filled} with the instrument, apart {apart_ms} ms");
    assert!(rows > 30 && filled as f64 > 0.8 * rows as f64, "{rows} rows, {filled} with the instrument");
    assert!(apart_ms > 0. && apart_ms < 60., "{apart_ms}");
}

/// PLC services from Studio (Studio 0.999.126, runtime v0.24.0, adapter 0.9.6): the build
/// carries plc-services.json, the adapter packages it and the runtime takes it at the upload.
/// No service is turned on, so the test opens no ports beyond the simulation's own.
#[test]
#[ignore = "needs STruC++, a C++ compiler and target/release/procerion-runtime.exe"]
fn plc_services_travel_with_the_upload() {
    assert!(tools(), "set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let catalog = RuntimeCatalog::discover(&root.join("packages"));
    let package = catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap().clone();
    let mut panel = runtime::RuntimePanel::default();
    panel.select(package);
    panel.plc_services = Some(crate::plc_services::Settings::default());
    let ctx = egui::Context::default();
    for _ in 0..200 {
        panel.poll(&ctx);
        if panel.can_simulate() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let project = format!("plc-services-test-{}", std::process::id());
    panel.start_simulation(&project);
    let source = "PROGRAM Main\nVAR Count : DINT; END_VAR\nCount := Count + 1;\nEND_PROGRAM\n".to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    loop {
        panel.poll(&ctx);
        if panel.simulation_wants_build() {
            panel.build_source(source.clone());
            panel.simulation_building();
        }
        match &panel.simulation.as_ref().expect("still simulating").phase {
            crate::simulation::Phase::Running => break,
            crate::simulation::Phase::Failed(error) => panic!("the simulation failed: {error}"),
            _ => {}
        }
        assert!(std::time::Instant::now() < deadline, "the simulation did not reach Running");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let programs = crate::simulation::folder(&project).join("programs");
    let carried = walk(&programs).into_iter().any(|path| path.ends_with(crate::plc_services::FILE));
    panel.stop_simulation();
    for _ in 0..20 {
        panel.poll(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(crate::simulation::folder(&project));
    assert!(carried, "plc-services.json is in the installed program");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(walk(&path));
            } else {
                found.push(path);
            }
        }
    }
    found
}
