//! Explicit one-shot read utility for lab commissioning, not a runtime driver.
use procerion_modbus::{Function, Request};
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() == 3 && args[0] == "discover" {
        let endpoint = args[1].parse().map_err(|_| "Expected numeric IP:PORT")?;
        let unit = args[2].parse().map_err(|_| "Invalid unit ID")?;
        println!(
            "{:#?}",
            procerion_modbus::wago::discover(endpoint, unit).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if args.len() != 5 {
        return Err("Usage: procerion-modbus IP:PORT UNIT FUNCTION ADDRESS COUNT\nFUNCTION: 1/2/3/4 only. ADDRESS: zero-based decimal wire address. No default destination.".into());
    }
    let endpoint = args[0].parse().map_err(|_| "Expected numeric IP:PORT")?;
    let unit = args[1].parse().map_err(|_| "Invalid unit ID")?;
    let function = Function::parse(args[2].parse().map_err(|_| "Invalid function")?)?;
    let address = args[3].parse().map_err(|_| "Invalid zero-based address")?;
    let count = args[4].parse().map_err(|_| "Invalid count")?;
    let values = procerion_modbus::read_once(
        endpoint,
        Request {
            transaction: 1,
            unit,
            function,
            address,
            count,
        },
        std::time::Duration::from_secs(3),
    )
    .map_err(|error| error.to_string())?;
    println!("{values:?}");
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
