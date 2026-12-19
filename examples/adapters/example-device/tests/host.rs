// SPDX-License-Identifier: MIT
//! Starts the built adapter as Studio does (`RpcClient`, the host side of the plugin API) and
//! checks the whole exchange: handshake, connect, point list, reads with quality and the
//! identity check. Copy this test with the adapter; it fails when the adapter breaks the
//! contract in a way Studio would notice.
use plc_runtime_client::{ConnectOptions, ErrorKind, IecValue, Quality, RpcClient};
use std::path::Path;

fn options() -> ConnectOptions {
    ConnectOptions {
        endpoint: "demo".into(),
        username: String::new(),
        password: String::new(),
        ca_pem: None,
        allow_loopback_http: false,
    }
}

#[test]
fn studio_reads_the_simulated_device_through_the_adapter() {
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_example-device-adapter"))).unwrap();
    assert_eq!(client.plugin().roles, ["device"]);
    let status = client.connect(options()).unwrap();
    assert!(status.version.contains("simulated"));
    let points = client.points().unwrap();
    assert_eq!(points.symbols.len(), 9);
    let readings = client.read_readings(&points.program, &points.symbols).unwrap();
    let by_path = |path: &str| readings.iter().find(|r| r.path == path).unwrap();
    assert_eq!(by_path("Ahu1.FanRunning").value, IecValue::Bool(true));
    assert_eq!(by_path("Room1.Humidity").quality, Some(Quality::Bad));
    assert_eq!(by_path("Info.Name").value, IecValue::String("demo".into()));
    let error = client.read("example:other", &points.symbols[..1]).unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::IdentityMismatch));
    assert!(!error.ends_session(), "the host keeps the session and lists the points again");
}

#[test]
fn the_tool_prints_the_points_through_the_adapter_beside_it() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_example-tool"))
        .args(["--endpoint", "demo", "--device", "Example", "--no-wait"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Ahu1.SupplyTemp"), "{text}\n{}", String::from_utf8_lossy(&output.stderr));
    assert!(text.contains("bad"), "{text}");
}
