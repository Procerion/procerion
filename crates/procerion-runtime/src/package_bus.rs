//! The signal bus setup a deployed program brings in its package ([`crate::bundle::EXTRAS`]):
//! the layout, the runtime's bindings and the KNX gateway's configuration.
//!
//! The regions of a layout live in `<bus root>/layout-<hash>`, one directory per layout. A deploy
//! with the same layout keeps the regions and their values; a new layout gets new regions, and
//! the old ones stay untouched until the new program runs, so a failed deploy can go back.
use crate::bundle::{BUS_BINDINGS, BUS_LAYOUT, KNX_GATEWAY};
use crate::bus_link::{Binding, BusConfig, StatusBinding};
use procerion_bus::{create_all, Layout};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Where bus regions live when the configuration does not say: `/dev/shm/procerion-bus/main`
/// on Linux (memory), `bus` next to the configuration elsewhere.
pub fn default_root(base: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let _ = base;
        procerion_bus::default_dir("main")
    }
    #[cfg(not(target_os = "linux"))]
    {
        base.join("bus")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bindings {
    #[serde(default)]
    bindings: Vec<Binding>,
    #[serde(default)]
    status: Vec<StatusBinding>,
}

/// A deployed program's bus files, checked.
#[derive(Clone, Debug)]
pub struct PackageBus {
    /// The installed program's directory.
    pub dir: PathBuf,
    pub layout: Layout,
    /// Short SHA-256 of the layout file, names the regions' directory.
    pub layout_id: String,
    pub bindings: Vec<Binding>,
    pub status: Vec<StatusBinding>,
    /// The KNX gateway's configuration as deployed, if any.
    pub knx: Option<serde_json::Value>,
}

/// The bus set up for a program: the runtime's bus configuration and, with KNX, the gateway's
/// configuration file to start it with.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub config: BusConfig,
    pub knx_config: Option<PathBuf>,
}

impl PackageBus {
    /// Reads the bus files of an installed program. `None` when the package had none.
    pub fn load(dir: &Path) -> Result<Option<Self>, String> {
        let layout_path = dir.join(BUS_LAYOUT);
        if !layout_path.exists() {
            return Ok(None);
        }
        let read = |name: &str| -> Result<Option<String>, String> {
            match std::fs::read_to_string(dir.join(name)) {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(format!("{name}: {e}")),
            }
        };
        let layout_text = read(BUS_LAYOUT)?.unwrap_or_default();
        let layout = Layout::parse(&layout_text).map_err(|e| format!("{BUS_LAYOUT}: {e}"))?;
        let layout_id: String = format!("{:x}", Sha256::digest(layout_text.as_bytes()))
            .chars()
            .take(16)
            .collect();
        let bindings: Bindings = match read(BUS_BINDINGS)? {
            Some(text) => {
                serde_json::from_str(&text).map_err(|e| format!("{BUS_BINDINGS}: {e}"))?
            }
            None => Bindings {
                bindings: Vec::new(),
                status: Vec::new(),
            },
        };
        let knx = match read(KNX_GATEWAY)? {
            Some(text) => Some(
                serde_json::from_str::<serde_json::Value>(&text)
                    .map_err(|e| format!("{KNX_GATEWAY}: {e}"))?,
            ),
            None => None,
        };
        if knx.as_ref().is_some_and(|k| !k.is_object()) {
            return Err(format!("{KNX_GATEWAY} must be a JSON object"));
        }
        Ok(Some(Self {
            dir: dir.to_path_buf(),
            layout,
            layout_id,
            bindings: bindings.bindings,
            status: bindings.status,
            knx,
        }))
    }

    /// The regions' directory under `root`.
    pub fn regions(&self, root: &Path) -> PathBuf {
        root.join(format!("layout-{}", self.layout_id))
    }

    /// Creates (or keeps) the regions under `root` and writes the KNX gateway's configuration
    /// with the bus's place filled in. Nothing that runs is touched.
    pub fn prepare(&self, root: &Path) -> Result<Prepared, String> {
        // The gateway reads paths relative to its own configuration file, so the regions get an
        // absolute path and the layout its plain name (it lies next to that file).
        let root = if root.is_absolute() {
            root.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| format!("bus root: {e}"))?
                .join(root)
        };
        let regions = self.regions(&root);
        create_all(&regions, &self.layout).map_err(|e| format!("bus regions: {e}"))?;
        let layout = self.dir.join(BUS_LAYOUT);
        let knx_config = match &self.knx {
            Some(knx) => {
                let mut knx = knx.clone();
                knx["bus"] = serde_json::json!({"dir": regions, "layout": BUS_LAYOUT});
                let path = self.dir.join("knx-gateway.run.json");
                std::fs::write(&path, serde_json::to_vec_pretty(&knx).unwrap())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                Some(path)
            }
            None => None,
        };
        Ok(Prepared {
            config: BusConfig {
                dir: regions,
                layout,
                bindings: self.bindings.clone(),
                status: self.status.clone(),
            },
            knx_config,
        })
    }
}

/// Removes region directories under `root` other than `keep` (best effort; a reader that still
/// has a region mapped keeps its memory until it lets go).
pub fn clean(root: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path != keep
            && path.is_dir()
            && entry.file_name().to_string_lossy().starts_with("layout-")
        {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = r#"{"format":1,"groups":[
        {"name":"KnxIn","owner":"edge.knx","period_ms":1000,"stale_ms":3000,
         "signals":[{"name":"RoomTemp","type":"REAL"}]}]}"#;

    #[test]
    fn the_bus_files_become_regions_and_configurations() {
        let program = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        assert!(PackageBus::load(program.path()).unwrap().is_none());
        std::fs::write(program.path().join(BUS_LAYOUT), LAYOUT).unwrap();
        std::fs::write(
            program.path().join(BUS_BINDINGS),
            r#"{"bindings":[{"group":"KnxIn","signal":"RoomTemp","variable":"MainInstance.Knx_RoomTemp"}]}"#,
        )
        .unwrap();
        std::fs::write(
            program.path().join(KNX_GATEWAY),
            r#"{"bus":{"dir":"x","layout":"y"},"knx":{"tunnel":"10.0.0.5"}}"#,
        )
        .unwrap();
        let bus = PackageBus::load(program.path()).unwrap().unwrap();
        assert_eq!(bus.bindings.len(), 1);
        let prepared = bus.prepare(root.path()).unwrap();
        assert!(prepared.config.dir.join("KnxIn.bus").is_file());
        assert_eq!(prepared.config.layout, program.path().join(BUS_LAYOUT));
        let knx: serde_json::Value =
            serde_json::from_slice(&std::fs::read(prepared.knx_config.as_ref().unwrap()).unwrap())
                .unwrap();
        assert_eq!(knx["knx"]["tunnel"], "10.0.0.5");
        // Paths the gateway resolves next to its configuration file.
        assert_eq!(knx["bus"]["layout"], BUS_LAYOUT);
        assert!(Path::new(knx["bus"]["dir"].as_str().unwrap()).is_absolute());
        assert_eq!(
            prepared.knx_config.as_ref().unwrap().parent().unwrap(),
            program.path()
        );
        assert_eq!(
            knx["bus"]["dir"].as_str().unwrap(),
            prepared.config.dir.to_str().unwrap()
        );
        // The same layout keeps its directory; a stale one is cleaned.
        assert_eq!(
            bus.prepare(root.path()).unwrap().config.dir,
            prepared.config.dir
        );
        std::fs::create_dir(root.path().join("layout-old")).unwrap();
        clean(root.path(), &prepared.config.dir);
        assert!(!root.path().join("layout-old").exists());
        assert!(prepared.config.dir.exists());

        std::fs::write(program.path().join(BUS_BINDINGS), "{\"bindingz\":[]}").unwrap();
        assert!(PackageBus::load(program.path()).is_err());
    }
}
