use plc_runtime_client::{ConnectOptions, SymbolTable};
use plc_studio::{
    hmi_gateway::{
        all_bound_paths, single_hmi, Config, Gateway, RuntimeSource, SnapshotSource, Source,
    },
    hmi_link::DEFAULT_PORT,
    visu_design::Design,
    visu_project::read_project,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

const USAGE: &str = "\
Procerion HMI gateway

Usage:
  procerion-hmi-gateway (--project <plant.procerion> | --design <visu.json> | --hmis <hmi.json>)
                        --snapshot <signals.json> [options]
  procerion-hmi-gateway (--project <plant.procerion> | --design <visu.json> | --hmis <hmi.json>)
                        --symbols <symbols.json>
                        --endpoint <https://plc:8443 | device address> [--username <name>] [--ca <ca.pem>]
                        [--adapter <plugin executable> | --packages <directory>] [options]

--project serves every visualization of a Logic Studio project, and one HMI per instance
of a template. HMIs connect to ws://host:port/<HMI id>, for example ws://plc:8790/sone-2.
--design serves one exported design as the HMI 'visu'. --hmis serves the HMIs of the HMI setup
(hmi.json) in a program package; the Procerion runtime starts the gateway with it.

A browser opens an HMI at http://host:port/<HMI id>, for example http://plc:8790/sone-2: the
gateway serves its web page on the same port, and the page connects back at once (asking for
the access token if there is one). http://host:port/ lists the HMIs. Panels on the network
need --listen 0.0.0.0:8790 and --token-file. With --tls-certificate and --tls-key the gateway
serves https:// and wss:// instead (the Procerion runtime starts it so, with its control port's
certificate), and takes a renewed certificate for the next connection.

The symbol table is exported from Logic Studio (Watch → Export symbol table). Its
runtime id selects the plugin from <directory>/<runtime id>/package.toml; without
--packages it is 'packages' next to this program, then the user's package folder
(PROCERION_PACKAGES, else Documents/Procerion/Packages).

Options:
  --listen <address:port>   Default 127.0.0.1:8790. Other addresses require --token-file.
  --token-file <path>       HMIs must present this access token (at least 16 characters).
                            Without it, the token is read from PROCERION_HMI_TOKEN, if set.
  --journal <alarms.jsonl>  Append alarm events (raised, cleared, acknowledged, normal).
  --interval-ms <ms>        Sampling interval, 100–60000. Default 500. A runtime that offers
                            subscriptions samples at this interval and pushes changes;
                            other sources are polled at it.
  --tls-certificate <pem>   Serve HTTPS and WSS with this certificate (chain) ...
  --tls-key <pem>           ... and its private key.
  --allow-writes            Run the designs' command buttons (set, reset, toggle, momentary,
                            write value). Needs --token-file. Only the writes a design declares
                            are made, and each is logged in the journal.

The runtime password is read from the PROCERION_RUNTIME_PASSWORD environment variable; with
a password the endpoint must use https://. A device plugin without login needs neither.";

/// The access token when no --token-file is given.
const TOKEN_VARIABLE: &str = "PROCERION_HMI_TOKEN";

fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if text.len() as u64 > limit {
        return Err(format!("{} is too large.", path.display()));
    }
    Ok(text)
}

/// The plugin executable that the package `runtime` declares for this operating system.
fn package_adapter(packages: &Path, runtime: &str) -> Result<PathBuf, String> {
    let directory = packages.join(runtime);
    let mut package =
        plc_catalog::RuntimePackage::parse(&read_text(&directory.join("package.toml"), 1 << 20)?)
            .map_err(|error| format!("Invalid package {runtime}: {error}"))?;
    if package.id != runtime {
        return Err(format!(
            "{} does not contain package {runtime}.",
            directory.display()
        ));
    }
    package.directory = directory;
    package
        .executable()
        .map_err(|error| format!("Package {runtime}: {error}"))
}

fn run() -> Result<(), String> {
    let mut options = std::collections::BTreeMap::new();
    let mut writes = false;
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        if matches!(name.as_str(), "-h" | "--help") {
            println!("{USAGE}");
            return Ok(());
        }
        if name == "--allow-writes" {
            writes = true;
            continue;
        }
        let known = [
            "--project",
            "--design",
            "--hmis",
            "--snapshot",
            "--symbols",
            "--endpoint",
            "--username",
            "--ca",
            "--adapter",
            "--packages",
            "--listen",
            "--token-file",
            "--journal",
            "--interval-ms",
            "--tls-certificate",
            "--tls-key",
        ];
        if !known.contains(&name.as_str()) {
            return Err(format!("Unknown option {name}.\n\n{USAGE}"));
        }
        let value = args.next().ok_or(format!("{name} needs a value."))?;
        if options.insert(name.clone(), value).is_some() {
            return Err(format!("{name} is given twice."));
        }
    }
    let path = |name: &str| options.get(name).map(PathBuf::from);
    let hmis = match (path("--project"), path("--design")) {
        (None, None) if path("--hmis").is_some() => {
            plc_studio::visu_project::read_plc_hmis(&read_text(&path("--hmis").unwrap(), 64 * 1024 * 1024)?)?
        }
        _ if path("--hmis").is_some() => return Err("Choose one of --project, --design and --hmis.".into()),
        (Some(project), None) => {
            let visualizations = read_project(&read_text(&project, 64 * 1024 * 1024)?)?;
            let (hmis, warnings) = plc_studio::visu_project::hmis(&visualizations)?;
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            if hmis.is_empty() {
                return Err(format!(
                    "{} has no visualization to serve.",
                    project.display()
                ));
            }
            hmis
        }
        (None, Some(design)) => single_hmi(Design::read_json(&design)?),
        _ => return Err(format!("Choose either --project or --design.\n\n{USAGE}")),
    };
    let paths = all_bound_paths(&hmis);
    let source: Box<dyn Source> = match (path("--snapshot"), path("--symbols")) {
        (Some(snapshot), None) => Box::new(SnapshotSource(snapshot)),
        (None, Some(table)) => {
            let table: SymbolTable = serde_json::from_str(&read_text(&table, 32 * 1024 * 1024)?)
                .map_err(|error| format!("Invalid symbol table: {error}"))?;
            table.validate()?;
            let (symbols, missing) = table.resolve(paths.iter().map(String::as_str));
            for path in &missing {
                eprintln!("warning: {path} is not a readable symbol in this build");
            }
            if symbols.is_empty() {
                return Err("None of the design's signals exist in the symbol table.".into());
            }
            let endpoint = options.get("--endpoint").ok_or("--endpoint is required.")?;
            // A runtime login travels only over https. A device plugin without login (plugin
            // API v1.12, for example a building controller's point reader) gets no secret,
            // so it may use the device's own address.
            let password = std::env::var("PROCERION_RUNTIME_PASSWORD").unwrap_or_default();
            if !password.is_empty() && !endpoint.starts_with("https://") && !endpoint.starts_with("tls://") {
                return Err("The runtime endpoint must use https:// or tls:// when a password is set.".into());
            }
            let ca_pem = path("--ca").map(|ca| read_text(&ca, 65536)).transpose()?;
            let adapter = match (path("--adapter"), path("--packages")) {
                (Some(adapter), None) => adapter,
                (None, Some(packages)) => package_adapter(&packages, &table.runtime)?,
                // Without --packages: the packages beside the gateway, then the user's own
                // package folder (where Studio installs).
                (None, None) => {
                    let beside = std::env::current_exe()
                        .ok()
                        .and_then(|exe| Some(exe.parent()?.join("packages")));
                    let folders: Vec<_> = beside.into_iter().chain(plc_catalog::user_packages_folder()).collect();
                    let folder = folders
                        .iter()
                        .find(|folder| folder.join(&table.runtime).join("package.toml").is_file())
                        .or(folders.first())
                        .ok_or("Pass --adapter or --packages.")?;
                    package_adapter(folder, &table.runtime)?
                }
                (Some(_), Some(_)) => return Err("Choose either --adapter or --packages.".into()),
            };
            let options = ConnectOptions {
                endpoint: endpoint.clone(),
                username: options.get("--username").cloned().unwrap_or_default(),
                password,
                ca_pem,
                allow_loopback_http: false,
            };
            Box::new(RuntimeSource::new(adapter, options, &table, symbols))
        }
        _ => return Err(format!("Choose either --snapshot or --symbols.\n\n{USAGE}")),
    };
    // The access token from a file, or from the environment when a runtime starts the gateway
    // (never from an argument, which other users of the device can see).
    let token = match path("--token-file") {
        Some(file) => Some(read_text(&file, 4096).map(|text| text.lines().next().unwrap_or_default().trim().to_owned())?),
        None => std::env::var(TOKEN_VARIABLE).ok().map(|token| token.trim().to_owned()).filter(|token| !token.is_empty()),
    };
    let interval = options
        .get("--interval-ms")
        .map_or(Ok(500), |ms| ms.parse::<u64>())
        .ok()
        .filter(|ms| (100..=60_000).contains(ms))
        .ok_or("--interval-ms must be 100–60000.")?;
    let listen = options
        .get("--listen")
        .cloned()
        .unwrap_or_else(|| format!("127.0.0.1:{DEFAULT_PORT}"))
        .parse()
        .map_err(|_| "--listen must be an address:port such as 127.0.0.1:8790.")?;
    let tls = match (path("--tls-certificate"), path("--tls-key")) {
        (Some(certificate), Some(key)) => {
            Some(std::sync::Arc::new(plc_studio::hmi_tls::ServerTls::load(&certificate, &key)?))
        }
        (None, None) => None,
        _ => return Err("--tls-certificate and --tls-key go together.".into()),
    };
    let (web, socket) = if tls.is_some() { ("https", "wss") } else { ("http", "ws") };
    let secure = tls.is_some();
    let source_name = source.name();
    let gateway = Gateway::start(
        Config {
            tls,
            listen,
            token,
            interval: Duration::from_millis(interval),
            journal: path("--journal"),
            hmis: hmis.clone(),
            writes,
        },
        source,
    )?;
    println!(
        "Procerion HMI gateway {} · {socket}://{} · {} · {} signals{}",
        env!("CARGO_PKG_VERSION"),
        gateway.local_addr(),
        source_name,
        paths.len(),
        if writes { " · command buttons write to the PLC" } else { " · read-only" }
    );
    for hmi in &hmis {
        println!(
            "  {web}://{0}/{1:<22} {socket}://{0}/{1:<22} {2}",
            gateway.local_addr(),
            hmi.id,
            hmi.name
        );
    }
    if !secure && !gateway.local_addr().ip().is_loopback() {
        eprintln!(
            "warning: without --tls-certificate the connection is not encrypted. Use it only on a trusted network or through a TLS proxy or SSH tunnel."
        );
    }
    gateway.wait();
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_symbol_tables_runtime_selects_the_package_plugin() {
        let packages =
            std::env::temp_dir().join(format!("procerion-packages-{}", std::process::id()));
        let package = packages.join("org.example.runtime");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        std::fs::write(package.join("bin/plugin"), b"").unwrap();
        let manifest = format!(
            "schema_version = 1\nid = \"org.example.runtime\"\nname = \"Example\"\nversion = \"1.0.0\"\n\
             kind = \"runtime\"\nstatus = \"adapter-ready\"\n[executables]\n{} = \"bin/plugin\"\n",
            std::env::consts::OS
        );
        std::fs::write(package.join("package.toml"), manifest).unwrap();
        let found = package_adapter(&packages, "org.example.runtime").unwrap();
        assert!(found.ends_with("plugin"));
        assert!(package_adapter(&packages, "org.example.missing").is_err());
        std::fs::remove_dir_all(&packages).unwrap();
    }
}
