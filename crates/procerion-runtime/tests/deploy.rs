//! Program packages, the program store and swapping programs in the controller, with programs
//! written in Rust (no C++ toolchain needed).
use plc_runtime_client::{ErrorKind, IecValue, ReadRequest, RunState, Symbol};
use procerion_bus::{create_all, Layout, Published, Value, Writer};
use procerion_runtime::bundle;
use procerion_runtime::bus_link::{Binding, BusConfig};
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{EmptyProgram, Task};
use procerion_runtime::scan::Scanner;
use procerion_runtime::store::ProgramStore;
use serde_json::json;
use std::time::{Duration, Instant};

const LAYOUT: &str = r#"{"format":1,"groups":[
  {"name":"Tank","owner":"script.tank","period_ms":100,"stale_ms":300,
   "signals":[{"name":"Level","type":"REAL"}]}]}"#;

/// COUNT counts scans; with `level`, LEVEL is bound to the bus.
fn program(identity: &str, step: i32, level: bool) -> FakeProgram {
    let mut cells = vec![("Main.Count", "DINT", None)];
    if level {
        cells.push(("Main.Level", "REAL", None));
    }
    let mut program = FakeProgram::new(
        vec![Task {
            name: "Main".into(),
            interval_ns: 10_000_000,
        }],
        cells,
        Box::new(move |_, cells| {
            let i = FakeProgram::cell(cells, "Main.Count");
            let n = i32::from_le_bytes(cells[i].bytes[..4].try_into().unwrap()) + step;
            cells[i].bytes[..4].copy_from_slice(&n.to_le_bytes());
        }),
    );
    program.identity = identity.into();
    program
}

fn count(controller: &Controller, identity: &str) -> Result<i32, plc_runtime_client::RpcError> {
    let request = ReadRequest {
        program: identity.into(),
        symbols: vec![Symbol {
            path: "MAIN.COUNT".into(),
            kind: "DINT".into(),
            address: json!({"array": 0, "element": 0}),
        }],
    };
    let reply = controller.read_symbols(&request)?;
    match reply.values[0].value {
        IecValue::Dint(n) => Ok(n),
        ref other => panic!("{other:?}"),
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_empty_runtime_takes_a_program_and_swaps_it_keeping_the_old_one_on_errors() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    let layout = Layout::parse(LAYOUT).unwrap();
    create_all(&dir.path().join("bus"), &layout).unwrap();
    let mut tank = Writer::open(&dir.path().join("bus"), &layout, "Tank", "script.tank").unwrap();
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(7.5)))
        .unwrap();
    let bus = BusConfig {
        dir: "bus".into(),
        layout: "bus.json".into(),
        bindings: vec![Binding {
            group: "Tank".into(),
            signal: "Level".into(),
            variable: "Main.Level".into(),
        }],
        status: vec![],
    };
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(EmptyProgram), Box::new(io), None, None)
        .unwrap()
        .with_pending_bus(bus, dir.path().to_path_buf());
    let controller = Controller::new(scanner, None, true);
    assert_eq!(controller.run_state(), RunState::Empty);
    assert_eq!(
        controller.start().unwrap_err().kind,
        Some(ErrorKind::InvalidState)
    );
    assert_eq!(
        count(&controller, &"a".repeat(32)).unwrap_err().kind,
        Some(ErrorKind::InvalidState)
    );

    // A program without the bound variable does not fit; the runtime stays empty.
    let first = "a".repeat(32);
    let error = controller
        .replace(Box::new(program(&first, 1, false)))
        .unwrap_err();
    assert!(
        error.message.contains("MAIN.LEVEL") || error.message.contains("Main.Level"),
        "{error}"
    );
    assert_eq!(controller.run_state(), RunState::Empty);

    controller
        .replace(Box::new(program(&first, 1, true)))
        .unwrap();
    assert_eq!(controller.run_state(), RunState::Running);
    assert_eq!(controller.identity(), first);
    wait_until("the first program counts", || {
        count(&controller, &first).is_ok_and(|n| n > 3)
    });
    // The read answer carries the scan count (plugin API v1.34), which grows while it runs.
    let scans = |controller: &Controller| {
        let request = ReadRequest {
            program: first.clone(),
            symbols: vec![Symbol {
                path: "MAIN.COUNT".into(),
                kind: "DINT".into(),
                address: json!({"array": 0, "element": 0}),
            }],
        };
        controller.read_symbols(&request).unwrap().scans.unwrap()
    };
    let before = scans(&controller);
    assert!(before > 0);
    wait_until("the scan count grows", || scans(&controller) > before);

    // The second program replaces it while running; the old identity is now refused.
    let second = "b".repeat(32);
    controller
        .replace(Box::new(program(&second, 100, true)))
        .unwrap();
    assert_eq!(
        count(&controller, &first).unwrap_err().kind,
        Some(ErrorKind::IdentityMismatch)
    );
    wait_until("the second program counts in hundreds", || {
        count(&controller, &second).is_ok_and(|n| n >= 300)
    });
    assert_eq!(
        count(&controller, &second).unwrap() % 100,
        0,
        "a fresh program"
    );

    // A misfit while running: the second program goes on.
    controller
        .replace(Box::new(program(&"c".repeat(32), 1, false)))
        .unwrap_err();
    assert_eq!(controller.run_state(), RunState::Running);
    assert_eq!(controller.identity(), second);
    let before = count(&controller, &second).unwrap();
    wait_until("it still runs", || {
        count(&controller, &second).is_ok_and(|n| n > before)
    });
    controller.into_scanner();
}

fn files(dir: &std::path::Path, program: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let library = dir.join("program.dll");
    std::fs::write(&library, b"not really a library").unwrap();
    let map = dir.join("debug-map.json");
    std::fs::write(
        &map,
        json!({"md5": program, "leaves": [
            {"arrayIdx": 0, "elemIdx": 0, "path": "MainInstance.Count", "type": "DINT", "size": 4},
            {"arrayIdx": 0, "elemIdx": 1, "path": "MainInstance.Text", "type": "STRING", "size": 81}
        ]})
        .to_string(),
    )
    .unwrap();
    (library, map)
}

#[test]
fn packages_are_checked_before_they_are_installed() {
    let dir = tempfile::tempdir().unwrap();
    let program = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";
    let (library, map) = files(dir.path(), program);
    let package = dir.path().join("program.prcpkg");
    let header = bundle::write(&package, "test-target", &library, &map).unwrap();
    assert_eq!(header.program, program);
    assert_eq!(header.library, "program.dll");
    assert_eq!(bundle::header(&package).unwrap(), header);

    let table = procerion_runtime::toolchain::symbol_table(&map).unwrap();
    assert_eq!(table.runtime, "org.procerion.runtime");
    assert_eq!(table.symbols.len(), 2, "STRING is readable (plugin API v1.13)");
    assert!(table.symbols.iter().any(|s| s.kind == "STRING"));

    let store = ProgramStore::open(&dir.path().join("programs"), "test-target").unwrap();
    assert_eq!(store.current().unwrap(), None);
    let (_, installed) = store.install(&package).unwrap();
    assert_eq!(
        std::fs::read(&installed.library).unwrap(),
        b"not really a library"
    );
    store.make_current(&installed).unwrap();
    assert_eq!(store.current().unwrap(), Some(installed.clone()));

    // Another platform, a changed byte and a cut package are refused and leave nothing.
    let other = ProgramStore::open(&dir.path().join("programs"), "other-target").unwrap();
    assert!(other
        .install(&package)
        .unwrap_err()
        .contains("built for test-target"));
    let mut bytes = std::fs::read(&package).unwrap();
    let last = bytes.len() - 3;
    bytes[last] ^= 1;
    std::fs::write(dir.path().join("bad.prcpkg"), &bytes).unwrap();
    assert!(store
        .install(&dir.path().join("bad.prcpkg"))
        .unwrap_err()
        .contains("checksum"));
    bytes.truncate(bytes.len() - 10);
    std::fs::write(dir.path().join("cut.prcpkg"), &bytes).unwrap();
    assert!(store.install(&dir.path().join("cut.prcpkg")).is_err());
    std::fs::write(dir.path().join("junk.prcpkg"), b"PRCPKG1\nxx").unwrap();
    assert!(store.install(&dir.path().join("junk.prcpkg")).is_err());

    // A second install, then cleaning keeps only the current program.
    let (_, second) = store.install(&package).unwrap();
    std::fs::write(store.incoming("u9"), b"left over").unwrap();
    let programs = || {
        std::fs::read_dir(dir.path().join("programs"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("program-") || n.starts_with("incoming-"))
            .count()
    };
    assert_eq!(programs(), 3);
    store.clean(&[]);
    assert_eq!(programs(), 1);
    assert!(installed.dir.exists() && !second.dir.exists());
}

fn level(controller: &Controller, identity: &str) -> Result<f32, plc_runtime_client::RpcError> {
    let request = ReadRequest {
        program: identity.into(),
        symbols: vec![Symbol {
            path: "MAIN.LEVEL".into(),
            kind: "REAL".into(),
            address: json!({"array": 0, "element": 1}),
        }],
    };
    let reply = controller.read_symbols(&request)?;
    match reply.values[0].value {
        IecValue::Real(v) => Ok(v),
        ref other => panic!("{other:?}"),
    }
}

/// A deploy that brings its own bus: the program and the bus change together, a misfit keeps
/// the old program with its bus, and a program without a bus closes it.
#[test]
fn the_program_and_its_own_bus_are_swapped_together() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    let layout = Layout::parse(LAYOUT).unwrap();
    let regions = dir.path().join("layout-a");
    create_all(&regions, &layout).unwrap();
    let mut tank = Writer::open(&regions, &layout, "Tank", "script.tank").unwrap();
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(7.5)))
        .unwrap();
    let bus = BusConfig {
        dir: regions.clone(),
        layout: dir.path().join("bus.json"),
        bindings: vec![Binding {
            group: "Tank".into(),
            signal: "Level".into(),
            variable: "Main.Level".into(),
        }],
        status: vec![],
    };
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(EmptyProgram), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);

    let first = "a".repeat(32);
    controller
        .replace_with_bus(
            Box::new(program(&first, 1, true)),
            Some((bus.clone(), std::path::PathBuf::new())),
        )
        .unwrap();
    wait_until("the bus value arrives", || {
        level(&controller, &first).is_ok_and(|v| v == 7.5)
    });

    // Does not fit (no Main.Level): the first program and its bus go on.
    let error = controller
        .replace_with_bus(
            Box::new(program(&"b".repeat(32), 1, false)),
            Some((bus.clone(), std::path::PathBuf::new())),
        )
        .unwrap_err();
    assert!(error.message.contains("bus binding"), "{error}");
    assert_eq!(controller.identity(), first);
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(9.0)))
        .unwrap();
    wait_until("the old program still reads the bus", || {
        level(&controller, &first).is_ok_and(|v| v == 9.0)
    });

    // The same bus again (same regions, the old link closed first), then none.
    let second = "c".repeat(32);
    controller
        .replace_with_bus(
            Box::new(program(&second, 1, true)),
            Some((bus, std::path::PathBuf::new())),
        )
        .unwrap();
    wait_until("the second program reads the bus", || {
        level(&controller, &second).is_ok_and(|v| v == 9.0)
    });
    let third = "d".repeat(32);
    controller
        .replace_with_bus(Box::new(program(&third, 1, true)), None)
        .unwrap();
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(3.0)))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(level(&controller, &third).unwrap(), 0.0, "no bus any more");
}

#[test]
fn the_couplers_travel_in_the_package_and_swap_with_the_program() {
    use procerion_runtime::remote_io::{self, Remote};
    let dir = tempfile::tempdir().unwrap();
    let identity = "1f1e2d3c4b5a69788796a5b4c3d2e1f0";
    let (library, map) = files(dir.path(), identity);
    // A port nothing listens on: the coupler's thread keeps trying, the scan goes on.
    let io = dir.path().join("io.json");
    std::fs::write(
        &io,
        r#"{"format":1,"remote":[{"kind":"modbus","address":"127.0.0.1:9","input_offset":1000,"output_offset":1000,"watchdog_ms":0}]}"#,
    )
    .unwrap();
    // io.json needs no bus layout, unlike the bindings.
    bundle::check_extras(["io.json"]).unwrap();
    assert!(bundle::check_extras(["bus-bindings.json"]).is_err());
    let package = dir.path().join("program.prcpkg");
    bundle::write_with(&package, "test-target", &library, &map, &[("io.json", &io)]).unwrap();
    let store = ProgramStore::open(&dir.path().join("programs"), "test-target").unwrap();
    let (_, installed) = store.install(&package).unwrap();
    let sources = remote_io::load(&installed.dir).unwrap().unwrap();
    assert_eq!(sources[0].input_offset, 1000);

    let (sim, _) = SimulatedIo::new(64);
    let scanner =
        Scanner::new(Box::new(program("a", 1, false)), Box::new(sim), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    assert!(controller.remote_sources().is_empty());
    controller
        .replace_with_io(
            Box::new(program("b", 1, false)),
            None,
            Some(Remote::open(&sources).unwrap()),
            procerion_runtime::retain::Carry::Retained,
        )
        .unwrap();
    assert_eq!(controller.remote_sources(), sources);
    wait_until("the new program runs", || {
        count(&controller, "b").is_ok_and(|n| n > 3)
    });
    // A deploy without couplers changes nothing; an empty list closes them.
    controller
        .replace_with_io(Box::new(program("c", 1, false)), None, None, procerion_runtime::retain::Carry::Retained)
        .unwrap();
    assert_eq!(controller.remote_sources(), sources);
    controller
        .replace_with_io(Box::new(program("d", 1, false)), None, Some(Vec::new()), procerion_runtime::retain::Carry::Retained)
        .unwrap();
    assert!(controller.remote_sources().is_empty());
}
