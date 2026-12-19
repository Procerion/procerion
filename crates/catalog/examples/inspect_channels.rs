//! Read-only inspection of process channels in an existing description.
fn main() -> Result<(), String> {
    let path = std::env::args().nth(1).ok_or("Expected XML path")?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    for channel in plc_catalog::device_library::process_channels(&bytes)? {
        println!(
            "{} {} {}",
            channel.name,
            channel.datatype,
            if channel.input { "input" } else { "output" }
        );
    }
    Ok(())
}
