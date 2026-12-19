//! Scan loop, process image, simulated I/O and the bus with a program written in Rust.
use procerion_bus::{create_all, Layout, Published, Quality, Reader, Value, Writer};
use procerion_runtime::bus_link::{Binding, BusConfig, BusLink, StatusBinding};
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Program, Task, Width};
use procerion_runtime::scan::{Running, Scanner};
use std::time::Duration;

const LAYOUT: &str = r#"{"format":1,"groups":[
  {"name":"Tank","owner":"script.tank","period_ms":100,"stale_ms":300,
   "signals":[{"name":"Level","type":"REAL"}]},
  {"name":"Plant","owner":"runtime","period_ms":1000,"stale_ms":3000,
   "signals":[{"name":"Doubled","type":"REAL"},{"name":"Running","type":"BOOL"}]}]}"#;

fn real(bytes: &[u8]) -> f32 {
    f32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn program() -> FakeProgram {
    FakeProgram::new(
        vec![
            Task {
                name: "Fast".into(),
                interval_ns: 10_000_000,
            },
            Task {
                name: "Slow".into(),
                interval_ns: 30_000_000,
            },
        ],
        vec![
            ("Main.Start", "BOOL", Some((Area::Input, Width::Bit, 0, 0))),
            ("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0))),
            ("Main.Count", "INT", Some((Area::Output, Width::Word, 2, 0))),
            ("Main.Level", "REAL", None),
            ("Main.Doubled", "REAL", None),
            ("Main.Running", "BOOL", None),
            ("Main.TankQuality", "DINT", None),
            ("Main.TankGeneration", "ULINT", None),
            ("Main.FastRuns", "DINT", None),
            ("Main.SlowRuns", "DINT", None),
        ],
        Box::new(|task, cells| {
            let at = |cells: &mut [_], path| FakeProgram::cell(cells, path);
            if task == 1 {
                let i = at(cells, "Main.SlowRuns");
                let n = i32::from_le_bytes(cells[i].bytes[..4].try_into().unwrap()) + 1;
                cells[i].bytes[..4].copy_from_slice(&n.to_le_bytes());
                return;
            }
            let start = cells[at(cells, "Main.Start")].bytes[0];
            let lamp = at(cells, "Main.Lamp");
            cells[lamp].bytes[0] = start;
            if start != 0 {
                let i = at(cells, "Main.Count");
                let n = i16::from_le_bytes([cells[i].bytes[0], cells[i].bytes[1]]) + 1;
                cells[i].bytes[..2].copy_from_slice(&n.to_le_bytes());
            }
            let level = real(&cells[at(cells, "Main.Level")].bytes[..]);
            let doubled = at(cells, "Main.Doubled");
            cells[doubled].bytes[..4].copy_from_slice(&(level * 2.0).to_le_bytes());
            let running = at(cells, "Main.Running");
            cells[running].bytes[0] = 1;
            let i = at(cells, "Main.FastRuns");
            let n = i32::from_le_bytes(cells[i].bytes[..4].try_into().unwrap()) + 1;
            cells[i].bytes[..4].copy_from_slice(&n.to_le_bytes());
        }),
    )
}

fn read(program: &dyn Program, path: &str) -> Vec<u8> {
    program.read(program.variable(path).unwrap())
}

fn i32_of(program: &dyn Program, path: &str) -> i32 {
    i32::from_le_bytes(read(program, path)[..4].try_into().unwrap())
}

fn bus_config() -> BusConfig {
    BusConfig {
        dir: "bus".into(),
        layout: "bus.json".into(),
        bindings: vec![
            Binding {
                group: "Tank".into(),
                signal: "Level".into(),
                variable: "Main.Level".into(),
            },
            Binding {
                group: "Plant".into(),
                signal: "Doubled".into(),
                variable: "Main.Doubled".into(),
            },
            Binding {
                group: "Plant".into(),
                signal: "Running".into(),
                variable: "Main.Running".into(),
            },
        ],
        status: vec![StatusBinding {
            group: "Tank".into(),
            quality: Some("Main.TankQuality".into()),
            age_ms: None,
            generation: Some("Main.TankGeneration".into()),
        }],
    }
}

#[test]
fn tasks_run_at_their_intervals_and_located_io_follows_the_image() {
    let (io, handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    assert_eq!(
        scanner.cycle_ns(),
        10_000_000,
        "base cycle is the fastest task"
    );
    for _ in 0..6 {
        scanner.scan();
    }
    assert_eq!(i32_of(scanner.program(), "Main.FastRuns"), 6);
    assert_eq!(
        i32_of(scanner.program(), "Main.SlowRuns"),
        2,
        "every third scan"
    );
    assert!(!handle.output_bit(0, 0));
    handle.set_input_bit(0, 0, true);
    for _ in 0..3 {
        scanner.scan();
    }
    assert!(handle.output_bit(0, 0), "%QX0.0 follows %IX0.0");
    assert_eq!(
        handle.output_bytes(4, 2),
        3i16.to_le_bytes(),
        "%QW2 (bytes 4–5) counts scans"
    );
}

#[test]
fn bus_groups_reach_the_program_and_its_results_are_published() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    let layout = Layout::parse(LAYOUT).unwrap();
    let bus_dir = dir.path().join("bus");
    create_all(&bus_dir, &layout).unwrap();
    let mut tank = Writer::open(&bus_dir, &layout, "Tank", "script.tank").unwrap();
    let mut plant = Reader::open(&bus_dir, &layout, "Plant").unwrap();
    let fake = program();
    let link = BusLink::open(&bus_config(), &fake, dir.path()).unwrap();
    let (io, _) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(fake), Box::new(io), Some(link), None).unwrap();

    scanner.scan();
    assert_eq!(i32_of(scanner.program(), "Main.TankQuality"), 0, "init");
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(21.5)))
        .unwrap();
    scanner.scan();
    assert_eq!(i32_of(scanner.program(), "Main.TankQuality"), 1, "good");
    assert_eq!(
        u64::from_le_bytes(
            read(scanner.program(), "Main.TankGeneration")[..8]
                .try_into()
                .unwrap()
        ),
        1
    );
    let sample = plant.read().unwrap();
    assert_eq!(sample.quality, Quality::Good);
    let values = sample.values(plant.layout());
    assert_eq!(values.get("Doubled").unwrap(), Value::Real(43.0));
    assert_eq!(values.get("Running").unwrap(), Value::Bool(true));
    let published = sample.generation;
    scanner.scan();
    assert_eq!(
        plant.read().unwrap().generation,
        published,
        "unchanged values are not republished before the period"
    );
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(1.0)))
        .unwrap();
    scanner.scan();
    let sample = plant.read().unwrap();
    assert_eq!(sample.generation, published + 1);
    assert_eq!(
        sample.values(plant.layout()).get("Doubled").unwrap(),
        Value::Real(2.0)
    );
    assert_eq!(scanner.bus_counters().unwrap().errors, 0);
}

#[test]
fn bindings_with_the_wrong_type_or_owner_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    create_all(&dir.path().join("bus"), &Layout::parse(LAYOUT).unwrap()).unwrap();
    let fake = program();
    let mut config = bus_config();
    config.bindings[0].variable = "Main.Count".into();
    let error = BusLink::open(&config, &fake, dir.path()).err().unwrap();
    assert!(error.contains("INT but Tank.Level is REAL"), "{error}");
    let mut config = bus_config();
    config.status[0].group = "Plant".into();
    assert!(BusLink::open(&config, &fake, dir.path()).is_err());
    let mut config = bus_config();
    config.bindings[0].variable = "Main.Missing".into();
    assert!(BusLink::open(&config, &fake, dir.path()).is_err());
}

#[test]
fn the_scan_thread_keeps_its_cycle_and_stops_cleanly() {
    let (io, handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    handle.set_input_bit(0, 0, true);
    let running = Running::start(scanner, None);
    std::thread::sleep(Duration::from_millis(300));
    let status = running.status();
    let scanner = running.stop();
    // 10 ms cycle for 300 ms: about 30 scans; allow for a busy test machine.
    assert!((10..=40).contains(&status.scans), "{status:?}");
    assert_eq!(status.cycle_ns, 10_000_000);
    let tasks: Vec<_> = status
        .tasks
        .iter()
        .map(|t| (t.name.as_str(), t.interval_ns, t.every))
        .collect();
    assert_eq!(tasks, [("Fast", 10_000_000, 1), ("Slow", 30_000_000, 3)]);
    assert!(status.max_ns < 10_000_000, "{status:?}");
    // The histogram counts every scan but the first. The status reads the scan count before
    // the histogram, so a scan may finish in between (then both are equal), or be counted
    // with its lateness not yet recorded.
    assert_eq!(status.jitter_counts.len(), 8);
    let counted: u64 = status.jitter_counts.iter().sum();
    assert!(
        counted <= status.scans && counted + 2 >= status.scans,
        "{status:?}"
    );
    assert!(status.recent_max_ns <= status.max_ns, "{status:?}");
    assert!(
        status.recent_jitter_ns <= status.max_jitter_ns,
        "{status:?}"
    );
    assert!(handle.output_bit(0, 0));
    assert!(i32_of(scanner.program(), "Main.FastRuns") as u64 >= status.scans);
}
