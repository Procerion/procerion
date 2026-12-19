//! The bus across real processes. The parent test starts this test binary again as a child
//! (the ignored test `child`) to act as the writer.
use procerion_bus::{create_all, BusError, Layout, Published, Quality, Reader, Value, Writer};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

const FIELDS: usize = 32;
const PUBLISHES: i64 = 20_000;

fn layout() -> Layout {
    let signals: Vec<String> = (0..FIELDS)
        .map(|i| format!(r#"{{"name":"A{i}","type":"DINT"}}"#))
        .chain([r#"{"name":"Label","type":"STRING","length":24}"#.to_owned()])
        .collect();
    Layout::parse(&format!(
        r#"{{"format":1,"groups":[{{"name":"Axis","owner":"motion","period_ms":1,"stale_ms":1000,"signals":[{}]}}]}}"#,
        signals.join(",")
    ))
    .unwrap()
}

fn fill(writer: &mut Writer, value: i64, fields: usize) -> Result<(), String> {
    writer.publish(Published::Good, |p| {
        for i in 0..fields {
            p.set(&format!("A{i}"), Value::Int(value))?;
        }
        p.set("Label", Value::Text(format!("generation {value}")))
    })
}

fn spawn(role: &str, dir: &Path) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "child",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("PROCERION_BUS_CHILD", role)
        .env("PROCERION_BUS_DIR", dir)
        .spawn()
        .unwrap()
}

fn code(status: ExitStatus) -> Option<i32> {
    status.code()
}

/// Every field in a sample must come from the same publish.
fn consistent(reader: &Reader, sample: &procerion_bus::Sample) -> i64 {
    let values = sample.values(reader.layout());
    let first = match values.get("A0").unwrap() {
        Value::Int(v) => v,
        other => panic!("{other:?}"),
    };
    for i in 1..FIELDS {
        assert_eq!(
            values.get(&format!("A{i}")).unwrap(),
            Value::Int(first),
            "torn read at generation {}",
            sample.generation
        );
    }
    let label = if sample.generation == 0 {
        Value::Text(String::new())
    } else {
        Value::Text(format!("generation {first}"))
    };
    assert_eq!(values.get("Label").unwrap(), label);
    first
}

/// Entry point for the child processes. Ignored unless started by a parent test.
#[test]
#[ignore = "started by the other tests as a separate process"]
fn child() {
    let Ok(role) = std::env::var("PROCERION_BUS_CHILD") else {
        return;
    };
    let dir = std::path::PathBuf::from(std::env::var("PROCERION_BUS_DIR").unwrap());
    match role.as_str() {
        "stream" => {
            let mut writer = Writer::open(&dir, &layout(), "Axis", "motion").unwrap();
            for value in 1..=PUBLISHES {
                fill(&mut writer, value, FIELDS).unwrap();
            }
        }
        "crash" => {
            let mut writer = Writer::open(&dir, &layout(), "Axis", "motion").unwrap();
            fill(&mut writer, 1, FIELDS).unwrap();
            let _: Result<(), String> = writer.publish(Published::Good, |p| {
                for i in 0..FIELDS / 2 {
                    p.set(&format!("A{i}"), Value::Int(2))?;
                }
                // Die without unwinding or cleanup, half-way through a publish.
                std::process::exit(3)
            });
        }
        "second-writer" => match Writer::open(&dir, &layout(), "Axis", "motion") {
            Err(BusError::Busy(_)) => std::process::exit(10),
            Err(other) => panic!("{other}"),
            Ok(_) => std::process::exit(11),
        },
        other => panic!("unknown role {other}"),
    }
}

#[test]
fn a_reader_in_another_process_never_sees_a_torn_publish() {
    let dir = tempfile::tempdir().unwrap();
    create_all(dir.path(), &layout()).unwrap();
    let mut reader = Reader::open(dir.path(), &layout(), "Axis").unwrap();
    let mut child = spawn("stream", dir.path());
    let deadline = Instant::now() + Duration::from_secs(60);
    let (mut reads, mut distinct, mut last) = (0u64, 0u64, 0u64);
    loop {
        let sample = reader.read().unwrap();
        let value = consistent(&reader, &sample);
        assert_eq!(
            value as u64, sample.generation,
            "values match their generation"
        );
        assert!(sample.generation >= last, "generations never go backwards");
        if sample.generation != last {
            distinct += 1;
            last = sample.generation;
        }
        reads += 1;
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "writer process failed: {status}");
            break;
        }
        assert!(Instant::now() < deadline, "writer did not finish");
    }
    let sample = reader.read().unwrap();
    consistent(&reader, &sample);
    assert_eq!(sample.generation, PUBLISHES as u64);
    assert_eq!(sample.quality, Quality::Good);
    assert!(
        distinct > 1,
        "the reader saw {distinct} versions in {reads} reads"
    );
}

#[test]
fn a_writer_that_dies_mid_publish_leaves_the_last_complete_version() {
    let dir = tempfile::tempdir().unwrap();
    create_all(dir.path(), &layout()).unwrap();
    let mut reader = Reader::open(dir.path(), &layout(), "Axis").unwrap();
    let status = spawn("crash", dir.path()).wait().unwrap();
    assert_eq!(code(status), Some(3));
    let sample = reader.read().unwrap();
    assert!(sample.fresh);
    assert_eq!(sample.generation, 1);
    assert_eq!(consistent(&reader, &sample), 1);
    // The lock died with the process, so a new writer can take over and continue.
    let mut writer = Writer::open(dir.path(), &layout(), "Axis", "motion").unwrap();
    for value in 2..=7 {
        fill(&mut writer, value, FIELDS).unwrap();
        let sample = reader.read().unwrap();
        assert!(sample.fresh);
        assert_eq!(sample.generation, value as u64);
        assert_eq!(consistent(&reader, &sample), value);
    }
}

#[test]
fn a_second_writer_process_is_refused_while_the_first_is_alive() {
    let dir = tempfile::tempdir().unwrap();
    create_all(dir.path(), &layout()).unwrap();
    let writer = Writer::open(dir.path(), &layout(), "Axis", "motion").unwrap();
    let status = spawn("second-writer", dir.path()).wait().unwrap();
    assert_eq!(code(status), Some(10));
    drop(writer);
    let status = spawn("second-writer", dir.path()).wait().unwrap();
    assert_eq!(code(status), Some(11));
}
