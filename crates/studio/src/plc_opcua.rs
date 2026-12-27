//! The OPC UA server on the PLC (Procerion runtime v0.73.0): the device setting, and the setup
//! (`opcua.json`) a program package carries for it. The runtime starts `procerion-opcua` beside
//! itself; clients connect at `opc.tcp://<plc>:<port>` and log in as users of the runtime, with
//! the role that user has. The symbol configuration, when the project has one, decides which
//! variables the server offers and which a client may write.
use plc_runtime_client::opcua::{
    OpcuaSetup, DEFAULT_PORT, FILE, FORMAT, MAX_INTERVAL_MS, MIN_INTERVAL_MS,
};
use serde::{Deserialize, Serialize};

/// The server's name in the runtime's status.
pub const SERVICE: &str = "opcua-server";
/// The first runtime that runs the OPC UA server.
pub const RUNTIME: [u64; 3] = [0, 73, 0];

/// The device setting: run the OPC UA server on the PLC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "default_port")]
    pub port: u16,
    /// Clients with the role operator or above may write.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes: bool,
    /// Clients without a user name may read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anonymous: bool,
    /// Also an endpoint without signing and encryption, for anonymous readers only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub security_none: bool,
    /// How often the server samples the program, in ms (the runtime's standard 500 without).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u32>,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            writes: false,
            anonymous: false,
            security_none: false,
            interval_ms: None,
        }
    }
}

/// Whether a runtime version runs the OPC UA server.
pub fn supported(version: &str) -> bool {
    crate::plc_services::version_at_least(version, &RUNTIME)
}

/// The address clients connect to.
pub fn endpoint(settings: &Settings, runtime_endpoint: &str) -> String {
    let host = crate::plc_hmi::endpoint_host(runtime_endpoint).unwrap_or_else(|| "<PLC>".into());
    OpcuaSetup {
        host,
        port: settings.port,
        ..setup_of(settings, String::new())
    }
    .endpoint()
}

fn setup_of(settings: &Settings, host: String) -> OpcuaSetup {
    OpcuaSetup {
        format: FORMAT,
        host,
        port: settings.port,
        writes: settings.writes,
        anonymous: settings.anonymous,
        security_none: settings.security_none,
        interval_ms: settings.interval_ms,
    }
}

/// `opcua.json` for the program package. The server names the host Studio connects to in its
/// endpoints, which the control port's certificate is made for.
pub fn file(settings: &Settings, runtime_endpoint: &str) -> Result<(String, String), String> {
    let host = crate::plc_hmi::endpoint_host(runtime_endpoint).ok_or_else(|| {
        crate::i18n::tr("Set the runtime's address under Runtime connection: the OPC UA server on the PLC names it in its endpoints.").to_string()
    })?;
    let setup = setup_of(settings, host);
    setup.check().map_err(|error| format!("OPC UA: {error}"))?;
    let text = serde_json::to_string_pretty(&setup).map_err(|error| error.to_string())?;
    Ok((FILE.into(), text))
}

/// What the connected runtime says about the server.
pub struct Connected<'a> {
    pub version: &'a str,
    /// The server is installed beside it (capability `opcua`).
    pub installed: bool,
    pub status: Option<&'a plc_runtime_client::ServiceStatus>,
}

/// The settings in the card "OPC UA on the PLC"; `connected` when a runtime is.
pub fn show(
    ui: &mut egui::Ui,
    settings: &mut Option<Settings>,
    runtime_endpoint: &str,
    connected: Option<Connected>,
) {
    let mut enabled = settings.is_some();
    if ui
        .checkbox(&mut enabled, crate::i18n::tr("Run the OPC UA server on the PLC"))
        .on_hover_text(crate::i18n::tr("The next upload sends the setting, and the runtime (v0.73.0 or newer) starts the OPC UA server beside itself. Clients log in as users of the runtime."))
        .changed()
    {
        *settings = enabled.then(Settings::default);
    }
    let Some(settings) = settings else {
        return;
    };
    egui::Grid::new("plc-opcua")
        .num_columns(2)
        .spacing([12., 6.])
        .show(ui, |ui| {
            ui.label(crate::i18n::tr("Port"));
            ui.add(egui::DragValue::new(&mut settings.port).range(1..=65535));
            ui.end_row();
            ui.label(crate::i18n::tr("Sampling"));
            ui.horizontal(|ui| {
                let mut own = settings.interval_ms.is_some();
                if ui
                    .checkbox(&mut own, crate::i18n::tr("Own interval"))
                    .changed()
                {
                    settings.interval_ms = own.then_some(500);
                }
                if let Some(ms) = &mut settings.interval_ms {
                    ui.add(
                        egui::DragValue::new(ms)
                            .range(MIN_INTERVAL_MS..=MAX_INTERVAL_MS)
                            .suffix(" ms"),
                    );
                } else {
                    ui.label(egui::RichText::new("500 ms").color(crate::theme::muted()));
                }
            });
            ui.end_row();
        });
    ui.checkbox(&mut settings.writes, crate::i18n::tr("Clients may write to the program"))
        .on_hover_text(crate::i18n::tr("Only users with the role operator or above, and only variables the symbol configuration lets them write (all without one)."));
    ui.checkbox(
        &mut settings.anonymous,
        crate::i18n::tr("Clients without a user name may read"),
    );
    ui.checkbox(
        &mut settings.security_none,
        crate::i18n::tr("Also an endpoint without encryption (security None)"),
    );
    if settings.security_none {
        ui.colored_label(
            crate::theme::warning(),
            crate::i18n::tr("Only for a closed network: anyone on it can read what passes. The server takes only anonymous readers there, never user names and passwords."),
        );
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Clients connect to"));
        ui.monospace(endpoint(settings, runtime_endpoint));
    });
    crate::theme::note(ui, crate::i18n::tr("A client's certificate must be trusted under Certificates before it can connect; a new client lands among the refused."));
    match &connected {
        Some(runtime) if !supported(runtime.version) => {
            ui.colored_label(crate::theme::warning(), crate::i18n::format("The connected runtime ({}) has no OPC UA server: update it to v0.73.0 or newer.", &[runtime.version]));
        }
        Some(runtime) if !runtime.installed => {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::tr("The runtime lacks the OPC UA server: an update brings it."),
            );
        }
        _ => {}
    }
    if let Some(service) = connected.and_then(|runtime| runtime.status) {
        let state = match service.state {
            plc_runtime_client::ServiceState::Running => crate::i18n::tr("running"),
            _ => crate::i18n::tr("restarting"),
        };
        ui.label(crate::i18n::format(
            "OPC UA server: {} · restarts: {}",
            &[state, &service.restarts.to_string()],
        ));
        if !service.message.is_empty() {
            crate::theme::note(ui, &service.message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runtime_0_73_0_and_newer_runs_the_server() {
        assert!(supported("procerion-runtime 0.73.0"));
        assert!(supported("v0.74.1"));
        assert!(!supported("procerion-runtime 0.72.0"));
        assert!(!supported(""));
    }

    #[test]
    fn the_file_is_what_the_runtime_reads() {
        let settings = Settings {
            port: 4841,
            writes: true,
            anonymous: false,
            security_none: true,
            interval_ms: Some(250),
        };
        let (name, text) = file(&settings, "tls://192.168.10.90:7400").unwrap();
        assert_eq!(name, "opcua.json");
        let setup: OpcuaSetup = serde_json::from_str(&text).unwrap();
        setup.check().unwrap();
        assert_eq!(setup.host, "192.168.10.90");
        assert_eq!(setup.endpoint(), "opc.tcp://192.168.10.90:4841");
        assert!(setup.writes && setup.security_none && !setup.anonymous);
        assert_eq!(setup.interval_ms, Some(250));
        assert!(file(&settings, "").is_err());
        assert!(file(
            &Settings {
                interval_ms: Some(10),
                ..settings.clone()
            },
            "tls://plc:7400"
        )
        .is_err());
        assert_eq!(
            endpoint(&Settings::default(), "tls://[fe80::1]:7400"),
            "opc.tcp://[fe80::1]:4840"
        );
        // The project file keeps only what differs.
        assert_eq!(
            toml::to_string(&Settings::default()).unwrap().trim(),
            "port = 4840"
        );
    }
}
