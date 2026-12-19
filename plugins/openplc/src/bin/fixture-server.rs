use procerion_openplc::fixture::Fixture;
use std::{net::TcpListener, thread};
fn main() -> std::io::Result<()> {
    let port: u16 = std::env::args()
        .nth(1)
        .unwrap_or("18080".into())
        .parse()
        .map_err(|_| std::io::Error::other("Invalid port"))?;
    let fixture = Fixture::from_listener(TcpListener::bind(("127.0.0.1", port))?)?;
    println!(
        "Procerion API TESTSERVER — ingen PLC/ST-eksekvering. {} · test/test",
        fixture.endpoint
    );
    loop {
        thread::park();
    }
}
