//! PLC services from the program package (runtime v0.24.0): the configuration's Modbus server
//! runs until a package with `plc-services.json` replaces it, here with the status page only.
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::modbus_server::{ModbusServerConfig, SlaveImage};
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::Task;
use procerion_runtime::scan::Scanner;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn answers(port: u16, request: &[u8]) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else { return false };
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let _ = stream.write_all(request);
    let mut buffer = [0u8; 64];
    matches!(stream.read(&mut buffer), Ok(n) if n > 0)
}

#[test]
fn a_package_replaces_the_configured_services_without_a_restart() {
    let program = FakeProgram::new(
        vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
        vec![("Main.Count", "DINT", None)],
        Box::new(|_, _| {}),
    );
    let (io, _) = SimulatedIo::new(16);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let slave = Arc::new(SlaveImage::default());
    scanner.set_slave(Some(slave.clone()));
    let modbus_port = free_port();
    let modbus = ModbusServerConfig {
        listen: format!("127.0.0.1:{modbus_port}"),
        writable: false,
        unit: None,
        allow: Vec::new(),
        max_connections: 2,
        idle_s: 5,
    };
    let controller = Arc::new(Controller::new(scanner, None, true).with_plc_services(slave, Some(modbus), None));
    controller.set_self();
    controller.apply_plc_services(None).unwrap();
    let read = [0, 1, 0, 0, 0, 6, 1, 3, 0, 0, 0, 1];
    assert!(answers(modbus_port, &read), "the configuration's Modbus server");

    let page_port = free_port();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(procerion_runtime::plc_services::FILE),
        format!(r#"{{"format": 1, "status_page": {{"listen": "127.0.0.1:{page_port}"}}}}"#),
    )
    .unwrap();
    controller.apply_plc_services(Some(dir.path())).unwrap();
    assert!(!answers(modbus_port, &read), "left out of the package: off");
    assert!(answers(page_port, b"GET / HTTP/1.1\r\n\r\n"), "the package's status page");

    // The same settings again keep the page; a package without the file brings back the
    // configuration's Modbus server.
    controller.apply_plc_services(Some(dir.path())).unwrap();
    assert!(answers(page_port, b"GET / HTTP/1.1\r\n\r\n"));
    let plain = tempfile::tempdir().unwrap();
    controller.apply_plc_services(Some(plain.path())).unwrap();
    assert!(answers(modbus_port, &read));
    assert!(!answers(page_port, b"GET / HTTP/1.1\r\n\r\n"));
    controller.stop().unwrap();
}
