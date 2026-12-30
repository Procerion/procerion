//! `procerion-runtime --config runtime.json [--scans N]`
//!
//! Runs a compiled program. With `--scans N` it runs N scans as fast as the cycle allows and
//! prints the status as JSON. Otherwise it runs until stopped, with the control port open if
//! the configuration has one, and prints the status every five seconds on stderr.
//!
//! The control port's user and password come from `PROCERION_RUNTIME_USER` and
//! `PROCERION_RUNTIME_PASSWORD`, never from arguments or files, and are never logged.
//!
//! `procerion-runtime build Main.st OUT [--interval-ms N]` builds a program until Studio can
//! (step 3c): `OUT/generated/` gets the library and `debug-map.json`, and `OUT/symbols.json`
//! a symbol table for the HMI gateway. The tools come from `PROCERION_COMPILER` (STruC++),
//! `PROCERION_VCVARS` or `PROCERION_CXX`, and `PROCERION_SCRIPTS` (default `scripts`).
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{status_json, ControlServer, Controller, Credentials};
use procerion_runtime::native::NativeProgram;

use procerion_runtime::bundle;
use procerion_runtime::scan::{Guard, Running};
use procerion_runtime::toolchain::{symbol_table, Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const USAGE: &str = "usage: procerion-runtime --config runtime.json [--scans N [--read PATH,PATH...]]\n       procerion-runtime build Main.st OUT [--interval-ms N] [--target linux-arm]
       procerion-runtime test PACKAGE --cycle-ms N --scans N [--trace PATH,PATH...]
       procerion-runtime simulate PACKAGE SETUP.json
       procerion-runtime certificate DIR --host NAME_OR_ADDRESS [--host ...]
       procerion-runtime update-key new SECRET_FILE [COMMENT] | update-key public SECRET_FILE
       procerion-runtime sign-update DIR [--key SECRET_FILE] | sign-sums DIR [--key SECRET_FILE]
       procerion-runtime verify-sums DIR [--keys PUBLIC_KEYS]
       procerion-runtime --version";

fn fail(error: impl std::fmt::Display) -> ! {
    eprintln!("procerion-runtime: {error}");
    std::process::exit(1);
}

fn build(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(source), Some(out)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    let mut task = TaskSettings::default();
    let mut target = bundle::current_target();
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--interval-ms", Some(ms)) => match ms.parse() {
                Ok(ms) if ms > 0 => task.interval_ms = ms,
                _ => return Err(USAGE.into()),
            },
            ("--target", Some(platform)) => target = platform,
            _ => return Err(USAGE.into()),
        }
    }
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let native = target == bundle::current_target();
    let cxx = if !native {
        // Cross builds (for example a PFC200 from Windows) use zig c++.
        procerion_runtime::toolchain::zig_target(&target)
            .ok_or_else(|| format!("unknown target {target}"))?;
        Cxx::Zig {
            zig: variable("PROCERION_ZIG").ok_or("set PROCERION_ZIG (zig) for --target")?,
            platform: target.clone(),
        }
    } else {
        Cxx::from_environment().ok_or(
            "set PROCERION_ZIG (zig), PROCERION_VCVARS (Visual C++) or PROCERION_CXX (g++)",
        )?
    };
    let toolchain = Toolchain {
        node: "node".into(),
        strucpp: variable("PROCERION_COMPILER").ok_or("set PROCERION_COMPILER (STruC++)")?,
        scripts: variable("PROCERION_SCRIPTS").unwrap_or_else(|| "scripts".into()),
        cxx,
    };
    let out = Path::new(&out);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let built = toolchain.build(Path::new(&source), out, &task)?;
    // Loading checks that the library and its variable table belong together; a cross-built
    // library cannot be loaded here.
    if native {
        NativeProgram::load(&built.library, &built.debug_map)?;
    }
    let table = symbol_table(&built.debug_map)?;
    let path = out.join("symbols.json");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&table).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    let package = out.join("program.prcpkg");
    bundle::write(&package, &target, &built.library, &built.debug_map)?;
    println!(
        "{}",
        serde_json::json!({"library": built.library, "debug_map": built.debug_map,
                           "symbols": path, "package": package, "program": table.program})
    );
    Ok(())
}

/// A variable's value for `--read`: a number for integer, bit-string and BOOL types, the
/// bytes otherwise.
fn scalar(kind: &str, bytes: &[u8]) -> serde_json::Value {
    let mut le = [0u8; 8];
    let n = bytes.len().min(8);
    le[..n].copy_from_slice(&bytes[..n]);
    let unsigned = u64::from_le_bytes(le);
    let signed = |bits: u32| ((unsigned << (64 - bits)) as i64) >> (64 - bits);
    match kind {
        "BOOL" => serde_json::json!(bytes.first().is_some_and(|b| *b != 0)),
        "SINT" => serde_json::json!(signed(8)),
        "INT" => serde_json::json!(signed(16)),
        "DINT" => serde_json::json!(signed(32)),
        "LINT" => serde_json::json!(signed(64)),
        "USINT" | "BYTE" | "UINT" | "WORD" | "UDINT" | "DWORD" | "ULINT" | "LWORD" => {
            serde_json::json!(unsigned)
        }
        _ => serde_json::json!(bytes),
    }
}

/// `test PACKAGE --cycle-ms N --scans N [--trace PATHS]`: see `test_run`.
fn test(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let package = args.next().ok_or(USAGE)?;
    let (mut cycle, mut scans, mut trace) = (None, None, Vec::new());
    while let Some(arg) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match arg.as_str() {
            "--cycle-ms" => cycle = value.parse::<u64>().ok(),
            "--scans" => scans = value.parse::<u64>().ok(),
            "--trace" => trace.extend(value.split(',').filter(|p| !p.trim().is_empty()).map(str::to_owned)),
            _ => return Err(USAGE.into()),
        }
    }
    let (Some(cycle), Some(scans)) = (cycle, scans) else {
        return Err(USAGE.into());
    };
    let result = procerion_runtime::test_run::run(Path::new(&package), cycle, scans, &trace)?;
    println!("{result}");
    Ok(())
}

/// `simulate PACKAGE SETUP.json` (`-`: standard input): see `simulate`.
fn simulate(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(package), Some(setup), None) = (args.next(), args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    let text = if setup == "-" {
        std::io::read_to_string(std::io::stdin())
    } else {
        std::fs::read_to_string(&setup)
    };
    let text = text.map_err(|e| format!("{setup}: {e}"))?;
    let setup = serde_json::from_str(&text).map_err(|e| format!("the setup: {e}"))?;
    println!("{}", procerion_runtime::simulate::run(Path::new(&package), &setup)?);
    Ok(())
}

/// `certificate DIR --host H...`: TLS files for the control port, see `certificate::issue`.
fn certificate(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let dir = args.next().ok_or(USAGE)?;
    let mut hosts = Vec::new();
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--host", Some(host)) => hosts.push(host),
            _ => return Err(USAGE.into()),
        }
    }
    procerion_runtime::certificate::issue(Path::new(&dir), &hosts)?;
    println!(
        "Wrote ca.pem, server.pem and server.key to {dir} for {}. Choose ca.pem as the CA in Studio.",
        hosts.join(", ")
    );
    Ok(())
}

/// The secret key for signing: `--key FILE`, else the file in `PROCERION_UPDATE_KEY_FILE`.
fn secret_key(key: Option<String>) -> Result<String, String> {
    let path = key
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("PROCERION_UPDATE_KEY_FILE").map(PathBuf::from))
        .ok_or("name the secret key with --key FILE or PROCERION_UPDATE_KEY_FILE")?;
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// `update-key new FILE [COMMENT]`, `update-key public FILE`, `sign-update DIR [--key FILE]`,
/// `sign-sums DIR [--key FILE]`, `verify-sums DIR [--keys FILE]` (runtime v0.74.0).
fn signing(command: &str, mut args: impl Iterator<Item = String>) -> Result<(), String> {
    use procerion_runtime::update_trust as trust;
    let first = args.next().ok_or(USAGE)?;
    if command == "update-key" {
        let file = args.next().ok_or(USAGE)?;
        match first.as_str() {
            "new" => {
                let path = Path::new(&file);
                if path.exists() {
                    return Err(format!("{file} exists already"));
                }
                let comment = args.collect::<Vec<_>>().join(" ");
                let (secret, public) = trust::new_secret(&comment)?;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                use std::io::Write;
                options.open(path).and_then(|mut f| f.write_all(secret.as_bytes())).map_err(|e| format!("{file}: {e}"))?;
                eprintln!("Wrote the secret key to {file}. Keep it outside the repository and make a copy somewhere safe.");
                println!("{}", public.line());
            }
            "public" => {
                let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
                let comment = args.collect::<Vec<_>>().join(" ");
                println!("{}", trust::read_secret(&text, &comment)?.1.line());
            }
            _ => return Err(USAGE.into()),
        }
        return Ok(());
    }
    let mut key = None;
    let mut keys = None;
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--key", Some(file)) => key = Some(file),
            ("--keys", Some(file)) => keys = Some(file),
            _ => return Err(USAGE.into()),
        }
    }
    let dir = Path::new(&first);
    match command {
        "sign-update" => {
            let (manifest, signer) = trust::sign_folder(dir, &secret_key(key)?)?;
            println!(
                "Signed v{} for {} ({} files) with the key {} in {}",
                manifest.version,
                manifest.target,
                manifest.files.len(),
                signer.id,
                dir.join(trust::SIGNATURE_FILE).display()
            );
        }
        "sign-sums" => {
            let (count, signer) = trust::sign_sums(dir, &secret_key(key)?)?;
            println!("Wrote {} and {} for {count} files with the key {}", trust::SUMS_FILE, trust::SUMS_SIGNATURE, signer.id);
        }
        "verify-sums" => {
            let mut known = trust::parse_keys(trust::BUILT_IN)?;
            if let Some(file) = keys {
                known.extend(trust::parse_keys(&std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?)?);
            }
            let (id, count) = trust::verify_sums(dir, &known)?;
            println!("{count} files match {}, signed with the key {id}", trust::SUMS_FILE);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

static ENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_ending_signal(_: libc::c_int) {
    // Only an atomic store: safe in a signal handler.
    ENDING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Set when SIGTERM or SIGINT arrives (Linux); the main loop then ends the runtime in order.
fn ending_signal() -> &'static std::sync::atomic::AtomicBool {
    #[cfg(unix)]
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        let handler = on_ending_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
    &ENDING
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let version = format!(
        "{} ({})",
        procerion_runtime::control::runtime_version(),
        bundle::current_target()
    );
    if args.peek().map(String::as_str) == Some("--version") {
        println!("{version}");
        return;
    }
    if args.peek().map(String::as_str) == Some("certificate") {
        args.next();
        certificate(args).unwrap_or_else(|e| fail(e));
        return;
    }
    if let Some(command) = args.peek().cloned().filter(|c| ["update-key", "sign-update", "sign-sums", "verify-sums"].contains(&c.as_str())) {
        args.next();
        signing(&command, args).unwrap_or_else(|e| fail(e));
        return;
    }
    if args.peek().map(String::as_str) == Some("build") {
        args.next();
        build(args).unwrap_or_else(|e| fail(e));
        return;
    }
    if args.peek().map(String::as_str) == Some("test") {
        args.next();
        test(args).unwrap_or_else(|e| fail(e));
        return;
    }
    if args.peek().map(String::as_str) == Some("simulate") {
        args.next();
        simulate(args).unwrap_or_else(|e| fail(e));
        return;
    }
    // Before anything is opened: an older runtime that replaced itself in an update may have
    // left the K-bus open in this process.
    procerion_runtime::update::close_inherited_files();
    let mut config = None;
    let mut scans = None;
    let mut reads: Vec<String> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => config = args.next().map(PathBuf::from),
            "--scans" => scans = args.next().and_then(|n| n.parse::<u64>().ok()),
            "--read" => {
                reads.extend(
                    args.next()
                        .unwrap_or_default()
                        .split(',')
                        .filter(|p| !p.is_empty())
                        .map(|p| p.trim().to_ascii_uppercase()),
                );
            }
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
    }
    let Some(config_path) = config else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    eprintln!("procerion-runtime: {version}");
    // "." rather than "" for a bare file name: a library path without a slash would make the
    // dynamic loader search the system library paths instead of this directory.
    let base = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let config = RuntimeConfig::load(&config_path).unwrap_or_else(|e| fail(e));
    // A deployed program that cannot be loaded (a missing bus driver, a broken package) does not
    // keep the runtime down: it starts empty, so Studio can connect and deploy another.
    let startup = match config.start(&base) {
        Ok(startup) => startup,
        Err(error) if error.starts_with("deployed program:") && scans.is_none() => {
            eprintln!("procerion-runtime: {error}");
            eprintln!("procerion-runtime: starting without it; deploy a program from Studio");
            config.start_empty(&base).unwrap_or_else(|e| fail(e))
        }
        Err(error) => fail(error),
    };
    let scanner = startup.scanner;
    if let Some(target) = scans {
        if scanner.is_empty() {
            fail("no program: set program in the configuration or deploy one");
        }
        let running = Running::start_guarded(
            scanner,
            Guard {
                priority: config.realtime_priority,
                watchdog_ns: config.watchdog_ms.map(|ms| ms * 1_000_000),
                halt_file: None,
            },
        );
        while running.status().scans < target {
            std::thread::sleep(Duration::from_millis(1));
        }
        let status = running.status();
        let scanner = running.stop();
        let mut json = status_json(&status);
        if !reads.is_empty() {
            // Variable values after the last scan, as raw little-endian bytes and, for the
            // common scalar types, as numbers.
            let mut values = serde_json::Map::new();
            for path in &reads {
                let value = match scanner.program().variable(path).cloned() {
                    Some(variable) => {
                        let bytes = scanner.read(std::slice::from_ref(&variable)).remove(0);
                        scalar(&variable.kind, &bytes)
                    }
                    None => serde_json::Value::String("unknown variable".into()),
                };
                values.insert(path.clone(), value);
            }
            json["values"] = serde_json::Value::Object(values);
        }
        println!("{json}");
        return;
    }
    let store = config.store(&base).unwrap_or_else(|e| fail(e));
    if scanner.is_empty() {
        eprintln!("procerion-runtime: no program yet; waiting for a deploy from Studio");
    }
    let guard = Guard {
        priority: config.realtime_priority,
        watchdog_ns: config.watchdog_ms.map(|ms| ms * 1_000_000),
        halt_file: Some(store.halt_file()),
    };
    let services = procerion_runtime::services::Services::default();
    let switch = procerion_runtime::run_switch::open(
        config.run_switch,
        Path::new(procerion_runtime::run_switch::WAGO_TOOL),
    )
    .unwrap_or_else(|e| fail(e));
    let mut switch = switch.map(|mut switch| {
        let position = switch.read();
        (switch, position)
    });
    let at_stop = matches!(
        &switch,
        Some((_, Ok(procerion_runtime::run_switch::Position::Stop)))
    );
    if at_stop && !scanner.is_empty() {
        eprintln!("procerion-runtime: the RUN/STOP switch is at STOP; the program waits for RUN");
    }
    // The HMI gateway (runtime v0.17.0) needs the control port: it logs in there.
    // The certificate store (runtime v0.71.0): the control port, the HMI gateway and the status
    // page serve with its certificate, and outgoing connections trust its CAs (v0.72.0).
    let certificates = config.control.as_ref().map(|control| {
        let files = control.tls.as_ref().map(|tls| (tls.certificate.as_path(), tls.key.as_path()));
        let store = procerion_runtime::certificate::Store::open(&base, files).unwrap_or_else(|e| fail(e));
        Arc::new(store)
    });
    if let Some(store) = &certificates {
        procerion_runtime::certificate::use_for_outgoing(store.clone());
    }
    let hmi_host = config.control.as_ref().and_then(|control| {
        match procerion_runtime::hmi::Host::new(&control.listen, certificates.as_deref(), &base) {
            Ok(host) => Some(Arc::new(host)),
            Err(error) => {
                eprintln!("procerion-runtime: no HMI gateway: {error}");
                None
            }
        }
    });
    // The OPC UA server on the PLC (runtime v0.73.0).
    let opcua_host = config.control.as_ref().and_then(|control| {
        match procerion_runtime::opcua::Host::new(&control.listen, certificates.as_deref(), &base) {
            Ok(host) => Some(Arc::new(host)),
            Err(error) => {
                eprintln!("procerion-runtime: no OPC UA server: {error}");
                None
            }
        }
    });
    // Services of extensions (runtime v0.79.0).
    let extension_host = config.control.as_ref().and_then(|control| {
        match procerion_runtime::extensions::Host::new(&control.listen, certificates.as_deref(), &base) {
            Ok(host) => Some(Arc::new(host)),
            Err(error) => {
                eprintln!("procerion-runtime: no services of extensions: {error}");
                None
            }
        }
    });
    let extension_store = procerion_runtime::extensions::Store::beside_executable().map(Arc::new);
    let current_program = store.current().ok().flatten().map(|installed| installed.dir);
    // RETAIN/PERSISTENT values back into the program before it first runs (runtime v0.21.0).
    let retain = config.retain.store(&base, store.dir());
    let mut scanner = scanner;
    match &retain {
        Some(retain) => match retain.load() {
            Ok(saved) if !scanner.is_empty() => {
                let (restored, skipped) = procerion_runtime::retain::restore(scanner.program_mut(), &saved);
                procerion_runtime::retain::report("start", restored, &skipped);
                if !scanner.program().retained().is_empty() {
                    eprintln!("procerion-runtime: retain in {}", retain.file().display());
                }
            }
            Ok(_) => {}
            Err(error) => eprintln!("procerion-runtime: retain: {error}; the program starts with its initial values"),
        },
        None => eprintln!("procerion-runtime: retain is off (retain.enabled false)"),
    }
    // The Modbus TCP server's image (runtime v0.24.0: always, so a deploy can start the server).
    let slave = Arc::new(procerion_runtime::modbus_server::SlaveImage::default());
    scanner.set_slave(Some(slave.clone()));
    let controller = Arc::new(
        Controller::guarded(scanner, guard, config.autostart && !at_stop)
            .with_retain(retain)
            .with_plc_services(slave, config.modbus_server.clone(), config.status_page.clone())
            .with_black_box_dir(base.join("blackbox"))
            .with_alarm_dir(base.join("alarms"))
            .with_recipe_dir(base.join("recipes"))
            .with_secrets_dir(&base)
            .with_configured_remotes(config.remote_io.clone())
            .with_store(store)
            .with_certificates(certificates)
            .with_installed_drivers()
            .with_updates(procerion_runtime::update_trust::Trust::load(&base, &config.updates))
            .with_bus_setup(
                procerion_runtime::control::BusSetup {
                    services: services.clone(),
                    root: config.bus_root(&base),
                },
                startup.package_bus,
            ),
    );
    let controller = match &hmi_host {
        Some(host) => Arc::new(
            Arc::into_inner(controller)
                .expect("the controller is not shared yet")
                .with_hmi(procerion_runtime::control::HmiSetup { host: host.clone(), services: services.clone() }),
        ),
        None => controller,
    };
    let controller = match &opcua_host {
        Some(host) => Arc::new(
            Arc::into_inner(controller)
                .expect("the controller is not shared yet")
                .with_opcua(procerion_runtime::control::OpcuaHost { host: host.clone(), services: services.clone() }),
        ),
        None => controller,
    };
    let controller = match (&extension_host, &extension_store) {
        (Some(host), Some(extensions)) => Arc::new(
            Arc::into_inner(controller)
                .expect("the controller is not shared yet")
                .with_extensions(procerion_runtime::control::ExtensionHost {
                    host: host.clone(),
                    store: extensions.clone(),
                    services: services.clone(),
                }),
        ),
        _ => controller,
    };
    controller.keep_retained();
    // The Modbus TCP server and the status page: the deployed package's, else the configuration's.
    controller.set_self();
    // What the HMI gateway may see and change (runtime v0.42.0), before the gateway starts.
    controller.apply_symbols(current_program.as_deref());
    if let Err(error) = controller.apply_plc_services(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    // The black box the program brought (runtime v0.27.0), and its writer.
    if let Err(error) = controller.apply_black_box(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    controller.keep_black_box();
    // The alarms whose history is kept on the PLC (runtime v0.43.0), and their watcher.
    if let Err(error) = controller.apply_alarms(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    controller.keep_alarm_history();
    // The recipes the program loads and saves on the PLC (runtime v0.60.0).
    if let Err(error) = controller.apply_recipes(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    controller.keep_recipes();
    // The web data the program fetches (runtime v0.65.0).
    if let Err(error) = controller.apply_data_sources(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    if let Err(error) = controller.apply_hmi(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    if let Err(error) = controller.apply_opcua(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    if let Err(error) = controller.apply_extensions(current_program.as_deref()) {
        eprintln!("procerion-runtime: {error}");
    }
    let _switch = switch.take().map(|(switch, position)| {
        match position {
            Ok(position) => controller.set_switch(position),
            Err(error) => eprintln!("procerion-runtime: cannot read the RUN/STOP switch: {error}"),
        }
        procerion_runtime::run_switch::watch(
            controller.clone(),
            switch,
            procerion_runtime::run_switch::INTERVAL,
        )
    });
    if let Some(knx) = &startup.knx_config {
        if let Err(error) = services.set_knx(Some(knx)) {
            eprintln!("procerion-runtime: {error}");
        }
    }
    if let Some(fault) = controller.fault() {
        eprintln!(
            "procerion-runtime: not started, the watchdog stopped this program before: {fault}"
        );
        eprintln!("procerion-runtime: start it or deploy a new one from Studio");
    }
    let _server = config.control.as_ref().map(|control| {
        let mut credentials = Credentials::for_control(control).unwrap_or_else(|e| fail(e));
        if let Some(host) = &hmi_host {
            credentials = credentials.with_service(host.secret());
        }
        if let Some(host) = &opcua_host {
            credentials = credentials.with_opcua(host.secret());
        }
        if let Some(host) = &extension_host {
            credentials = credentials.with_extensions(host.clone());
        }
        // The users the runtime keeps itself (runtime v0.70.0).
        match procerion_runtime::users::UserStore::open(&base) {
            Ok(store) => {
                let count = store.list().len();
                credentials = credentials.with_store(std::sync::Arc::new(store));
                eprintln!("procerion-runtime: {count} user(s) of its own");
            }
            Err(error) => eprintln!("procerion-runtime: no users of its own: {error}"),
        }
        eprintln!("procerion-runtime: login for {}", credentials.describe());
        let server = ControlServer::start(control, &base, controller.clone(), credentials)
            .unwrap_or_else(|e| fail(e));
        eprintln!(
            "procerion-runtime: control port on {} ({})",
            server.address(),
            if control.tls.is_some() {
                "TLS"
            } else {
                "plaintext, loopback only"
            }
        );
        server
    });
    // A status line every `status_log_s` (runtime v0.21.0: default 300 s, 0 = none; it was
    // every 5 s, about 10 MB a day into the log on the controller's flash).
    if config.status_log_s == 0 {
        eprintln!("procerion-runtime: no status lines in the log (status_log_s 0)");
    }
    let mut last = std::time::Instant::now();
    let ending = ending_signal();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if ending.load(std::sync::atomic::Ordering::SeqCst) {
            // SIGTERM (stop.sh, the init script) or Ctrl+C: outputs off, the retained values
            // saved, the helpers ended (runtime v0.21.0).
            eprintln!("procerion-runtime: ending; the program stops and the retained values are saved");
            controller.shutdown();
            std::process::exit(0);
        }
        if config.status_log_s == 0 || last.elapsed() < Duration::from_secs(config.status_log_s) {
            continue;
        }
        last = std::time::Instant::now();
        match controller.scan_status() {
            Some(status) => eprintln!("{}", status_json(&status)),
            None => eprintln!(
                "{}",
                serde_json::json!({"state": controller.run_state(), "fault": controller.fault()})
            ),
        }
    }
}
