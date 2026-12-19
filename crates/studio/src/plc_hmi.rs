//! The HMI gateway on the PLC (Procerion runtime v0.17.0): the device setting, and the HMI
//! setup (`hmi.json`) a program package carries for it. The runtime starts the gateway with
//! the setup; browsers open the HMIs at `http://<plc>:<port>/<hmi id>`, with the access token
//! the runtime keeps (shown in Runtime connection to logged-in users).
use plc_studio::visu_project::Hmi;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "hmi.json";
/// Shows (or renews) the panels' access token: a control-port method of the runtime.
pub const TOKEN_METHOD: &str = "procerion.hmi.token";
/// The gateway's name in the runtime's status.
pub const SERVICE: &str = "hmi-gateway";
pub const DEFAULT_PORT: u16 = 8790;

/// The device setting: run the HMI gateway on the PLC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The port browsers open the HMIs at.
    #[serde(default = "default_port")]
    pub port: u16,
    /// The HMIs' buttons and inputs may write to the program.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for Settings {
    fn default() -> Self {
        Self { port: DEFAULT_PORT, writes: false }
    }
}

/// The host of a runtime endpoint such as `tls://192.168.10.90:7400`, `pfc200.local:7400` or
/// `tls://[fe80::1]:7400`.
pub fn endpoint_host(endpoint: &str) -> Option<String> {
    let rest = endpoint.trim();
    let rest = rest.split_once("://").map_or(rest, |(_, rest)| rest);
    let rest = rest.split(['/', '?']).next().unwrap_or_default();
    let host = if let Some(inner) = rest.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => host,
            _ => rest,
        }
    };
    let host = host.trim();
    (!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))).then(|| host.to_owned())
}

/// Whether a runtime version (for example `0.17.0` or `v0.17.0`) runs the HMI gateway.
pub fn supported(version: &str) -> bool {
    // The runtime reports itself as "procerion-runtime 0.17.0": the version is the first word
    // that starts with a digit (a leading v is allowed), up to any -dev or +build part.
    let Some(word) = version
        .split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
    else {
        return false;
    };
    let numbers: Vec<u64> = word
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    numbers >= vec![0, 17, 0]
}

/// The HMI setup for the program package: the gateway settings and the project's HMIs. The
/// gateway reaches the runtime at the host Studio connects to, which its certificate names.
pub fn setup(settings: &Settings, endpoint: &str, hmis: &[Hmi]) -> Result<String, String> {
    let host = endpoint_host(endpoint).ok_or_else(|| {
        crate::i18n::tr("Set the runtime's address under Runtime connection: the HMI gateway on the PLC reaches the runtime there.").to_string()
    })?;
    if hmis.is_empty() {
        return Err(crate::i18n::tr("The project has no visualization for the HMI gateway on the PLC.").into());
    }
    if settings.port == 0 {
        return Err(crate::i18n::tr("Choose a port for the HMI gateway on the PLC.").into());
    }
    serde_json::to_string(&serde_json::json!({
        "gateway": {"host": host, "port": settings.port, "writes": settings.writes},
        "hmis": hmis,
    }))
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_studio::visu_design::Design;

    #[test]
    fn the_host_comes_from_the_runtime_endpoint() {
        assert_eq!(endpoint_host("tls://192.168.10.90:7400").as_deref(), Some("192.168.10.90"));
        assert_eq!(endpoint_host("pfc200.local:7400").as_deref(), Some("pfc200.local"));
        assert_eq!(endpoint_host("tls://[fe80::1]:7400").as_deref(), Some("fe80::1"));
        assert_eq!(endpoint_host("https://plc/api").as_deref(), Some("plc"));
        assert_eq!(endpoint_host("").as_deref(), None);
        assert_eq!(endpoint_host("tls://pfc;rm:7400").as_deref(), None);
    }

    #[test]
    fn only_runtime_0_17_0_and_newer_runs_the_gateway() {
        for version in ["0.17.0", "v0.17.1", "0.18.0-dev", "1.0.0", "procerion-runtime 0.17.0"] {
            assert!(supported(version), "{version}");
        }
        for version in ["0.16.1", "v0.9.2", "", "unknown", "procerion-runtime 0.16.1"] {
            assert!(!supported(version), "{version}");
        }
    }

    #[test]
    fn the_setup_carries_the_settings_and_the_hmis_the_gateway_reads() {
        let hmi = Hmi { id: "visu".into(), name: "Visu".into(), design: Design::default() };
        let settings = Settings { port: 8080, writes: true };
        let text = setup(&settings, "tls://192.168.10.90:7400", std::slice::from_ref(&hmi)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["gateway"], serde_json::json!({"host": "192.168.10.90", "port": 8080, "writes": true}));
        assert_eq!(plc_studio::visu_project::read_plc_hmis(&text).unwrap(), vec![hmi.clone()]);
        assert!(setup(&settings, "", std::slice::from_ref(&hmi)).is_err());
        assert!(setup(&settings, "tls://pfc:7400", &[]).is_err());
        // The project file keeps the setting; the default writes nothing extra.
        assert_eq!(toml::to_string(&Settings::default()).unwrap().trim(), "port = 8790");
    }
}
