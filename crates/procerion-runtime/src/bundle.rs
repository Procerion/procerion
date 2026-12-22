//! A built program as one file (`.prcpkg`): what Studio's adapter sends to the runtime at
//! deploy. Layout: the magic `PRCPKG1\n`, a little-endian u32 with the header length, the JSON
//! [`Header`], then the files' bytes in the header's order. Each file has a SHA-256, and the
//! variable table must belong to the build named in the header.
//!
//! After the library and `debug-map.json` a package may carry the program's signal bus setup
//! (runtime v0.4.0): [`BUS_LAYOUT`], [`BUS_BINDINGS`] and [`KNX_GATEWAY`]. Older runtimes refuse
//! such a package.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"PRCPKG1\n";
pub const FORMAT: u32 = 1;
/// Largest package the runtime accepts.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HEADER: u32 = 64 * 1024;
pub const DEBUG_MAP: &str = "debug-map.json";
/// The bus layout (`format: 1`, docs/SIGNALBUSS.md).
pub const BUS_LAYOUT: &str = "bus.json";
/// The runtime's bindings: `{"bindings": [...], "status": [...]}` as in the `bus` section of
/// the runtime configuration, without `dir` and `layout`.
pub const BUS_BINDINGS: &str = "bus-bindings.json";
/// The KNX gateway's configuration; the runtime fills in where the bus is.
pub const KNX_GATEWAY: &str = "knx-gateway.json";
/// The couplers beside the runtime's own I/O (runtime v0.6.0, [`crate::remote_io`]).
pub const IO_SOURCES: &str = crate::remote_io::FILE;
/// The buses and devices with their descriptions (runtime v0.10.0, [`crate::fieldbus`]); a
/// package carries this or [`IO_SOURCES`].
pub const FIELDBUS: &str = crate::fieldbus::FILE;
/// The HMI setup for the gateway on the PLC (runtime v0.17.0, [`crate::hmi`]).
pub const HMI_SETUP: &str = crate::hmi::SETUP;
/// The PLC services: Modbus TCP server, status page, Modbus RTU lines (runtime v0.24.0,
/// [`crate::plc_services`]).
pub const PLC_SERVICES: &str = crate::plc_services::FILE;
/// Files a package may carry besides the library and the variable table, in this order.
/// The black box (runtime v0.27.0, [`crate::blackbox`]).
pub const BLACK_BOX: &str = plc_runtime_client::blackbox::FILE;
/// The symbol configuration: what the HMI gateway may see and change (runtime v0.42.0,
/// [`crate::symbols`]).
pub const SYMBOLS: &str = crate::symbols::FILE;
/// Files a package may carry besides the library and the variable table, in this order.
/// The alarms whose history the runtime keeps (runtime v0.43.0, [`crate::alarm_history`]).
pub const ALARMS: &str = plc_runtime_client::alarms::FILE;
/// The recipes the program loads and saves on the PLC (runtime v0.60.0).
pub const RECIPES: &str = plc_runtime_client::recipes::FILE;
pub const DATA_SOURCES: &str = plc_runtime_client::datasources::FILE;
/// The OPC UA server on the PLC (runtime v0.73.0, [`crate::opcua`]).
pub const OPCUA_SETUP: &str = plc_runtime_client::opcua::FILE;
/// The services of extensions the program uses (runtime v0.79.0, [`crate::extensions`]).
pub const SERVICES: &str = plc_runtime_client::extensions::SETUP_FILE;
/// A gzip copy of the project the program was built from (runtime v0.88.0), given back by
/// `runtime.project.get` so Studio can compare it with its own.
pub const PROJECT_COPY: &str = plc_runtime_client::project_copy::FILE;
pub const EXTRAS: [&str; 15] = [BUS_LAYOUT, BUS_BINDINGS, KNX_GATEWAY, IO_SOURCES, FIELDBUS, HMI_SETUP, PLC_SERVICES, BLACK_BOX, SYMBOLS, ALARMS, RECIPES, DATA_SOURCES, OPCUA_SETUP, SERVICES, PROJECT_COPY];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub format: u32,
    /// The build's identity, as in the variable table and the symbol table.
    pub program: String,
    /// Operating system and processor the library is built for, see [`current_target`].
    pub target: String,
    /// The library's file name; the other file is `debug-map.json`.
    pub library: String,
    pub files: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// This runtime's platform, for example `windows-x86_64` or `linux-arm`.
pub fn current_target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Writes a package with `library` and `debug_map` for `target`.
pub fn write(
    path: &Path,
    target: &str,
    library: &Path,
    debug_map: &Path,
) -> Result<Header, String> {
    write_with(path, target, library, debug_map, &[])
}

/// Checks the extra files' names: each of [`EXTRAS`] at most once and in that order, and the
/// bindings and the KNX gateway only with a bus layout. The couplers need no bus.
pub fn check_extras<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let names: Vec<&str> = names.into_iter().collect();
    let mut last = None;
    for name in &names {
        let position = EXTRAS
            .iter()
            .position(|e| e == name)
            .ok_or_else(|| format!("a package cannot carry {name}"))?;
        if last.is_some_and(|l| position <= l) {
            return Err(format!("{name} is out of order or twice in the package"));
        }
        last = Some(position);
    }
    if names.contains(&IO_SOURCES) && names.contains(&FIELDBUS) {
        return Err(format!("a package carries {IO_SOURCES} or {FIELDBUS}, not both"));
    }
    if let Some(name) = names
        .iter()
        .find(|n| [BUS_BINDINGS, KNX_GATEWAY].contains(n))
        .filter(|_| !names.contains(&BUS_LAYOUT))
    {
        return Err(format!("{name} needs {BUS_LAYOUT}"));
    }
    Ok(())
}

/// Writes a package with `library`, `debug_map` and extra files (name, source) from
/// [`EXTRAS`].
pub fn write_with(
    path: &Path,
    target: &str,
    library: &Path,
    debug_map: &Path,
    extras: &[(&str, &Path)],
) -> Result<Header, String> {
    check_extras(extras.iter().map(|(name, _)| *name))?;
    let (program, _) = crate::native::read_debug_map(debug_map)?;
    let library_name = library
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| plain_name(n) && n != DEBUG_MAP)
        .ok_or("the library needs a plain file name")?;
    let mut contents = Vec::new();
    let mut files = Vec::new();
    let sources = [
        (library_name.clone(), library),
        (DEBUG_MAP.into(), debug_map),
    ]
    .into_iter()
    .chain(
        extras
            .iter()
            .map(|(name, source)| (name.to_string(), *source)),
    );
    for (name, source) in sources {
        let bytes = std::fs::read(source).map_err(|e| format!("{}: {e}", source.display()))?;
        files.push(Entry {
            name,
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        });
        contents.push(bytes);
    }
    let header = Header {
        format: FORMAT,
        program,
        target: target.into(),
        library: library_name,
        files,
    };
    let json = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut put = |bytes: &[u8]| {
        file.write_all(bytes)
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    put(MAGIC)?;
    put(&(json.len() as u32).to_le_bytes())?;
    put(&json)?;
    for bytes in &contents {
        put(bytes)?;
    }
    Ok(header)
}

fn read_header(reader: &mut impl Read) -> Result<Header, String> {
    let mut magic = [0; 8];
    reader
        .read_exact(&mut magic)
        .map_err(|_| "not a program package")?;
    if &magic != MAGIC {
        return Err("not a program package".into());
    }
    let mut length = [0; 4];
    reader
        .read_exact(&mut length)
        .map_err(|_| "the package is cut short")?;
    let length = u32::from_le_bytes(length);
    if length > MAX_HEADER {
        return Err("the package header is too large".into());
    }
    let mut json = vec![0; length as usize];
    reader
        .read_exact(&mut json)
        .map_err(|_| "the package is cut short")?;
    let header: Header =
        serde_json::from_slice(&json).map_err(|e| format!("invalid package header: {e}"))?;
    if header.format != FORMAT {
        return Err(format!("package format {} is not supported", header.format));
    }
    let names: Vec<_> = header.files.iter().map(|f| f.name.as_str()).collect();
    if names.len() < 2
        || names[..2] != [header.library.as_str(), DEBUG_MAP]
        || !plain_name(&header.library)
        || header.library == DEBUG_MAP
        || EXTRAS.contains(&header.library.as_str())
    {
        return Err("the package must hold the library and debug-map.json".into());
    }
    check_extras(names[2..].iter().copied())?;
    if header.files.iter().map(|f| f.size).sum::<u64>() > MAX_BYTES {
        return Err("the package is too large".into());
    }
    Ok(header)
}

/// Reads the header of a package file.
pub fn header(path: &Path) -> Result<Header, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_header(&mut file)
}

/// Checks a package and unpacks it into `dir`, which must not exist yet. Checks sizes, hashes,
/// the target and that the variable table belongs to the build. Leaves nothing behind on error.
pub fn unpack(path: &Path, dir: &Path, target: &str) -> Result<Header, String> {
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    let result = (|| {
        let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let header = read_header(&mut file)?;
        if header.target != target {
            return Err(format!(
                "the program is built for {}, this runtime is {target}",
                header.target
            ));
        }
        std::fs::create_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in &header.files {
            let mut bytes = Vec::new();
            (&mut file)
                .take(entry.size)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 != entry.size {
                return Err("the package is cut short".into());
            }
            if format!("{:x}", Sha256::digest(&bytes)) != entry.sha256 {
                return Err(format!("{} does not match its checksum", entry.name));
            }
            std::fs::write(dir.join(&entry.name), &bytes).map_err(|e| e.to_string())?;
        }
        if file.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
            return Err("the package has trailing data".into());
        }
        let (program, _) = crate::native::read_debug_map(&dir.join(DEBUG_MAP))?;
        if program != header.program {
            return Err("the variable table belongs to another build".into());
        }
        Ok(header)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

/// Reads the header of a package held in memory.
pub fn header_of(bytes: &[u8]) -> Result<Header, String> {
    read_header(&mut &bytes[..])
}
