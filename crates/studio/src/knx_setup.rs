//! KNX setup for a Procerion runtime device: group addresses with datapoint types as signals on
//! the signal bus, through the KNX gateway (`procerion-knx-gateway`, see docs/KNX.md).
//!
//! Inputs (KNX → PLC) go in a group the gateway owns (`edge.knx`), outputs (PLC → KNX) in a
//! group the runtime owns. Studio generates the bus layout, the gateway configuration, the
//! runtime's bus bindings and the variable declarations for Main. Group addresses can be imported
//! from an ETS group address export (CSV or XML).
use eframe::egui;
use procerion_knx::{Dpt, GroupAddress};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const GATEWAY_OWNER: &str = "edge.knx";
/// Main variables are named with this prefix and the signal name.
pub const VARIABLE_PREFIX: &str = "Knx_";
pub const MAX_POINTS: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Tunnel,
    Routing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// KNX → PLC.
    #[default]
    In,
    /// PLC → KNX.
    Out,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    /// Signal name on the bus (IEC identifier).
    pub name: String,
    pub address: String,
    /// Datapoint type, ETS notation (`9.001`, `DPST-9-1`).
    pub dpt: String,
    #[serde(default)]
    pub direction: Direction,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Inputs: read the value when the KNX connection comes up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_at_start: bool,
    /// Outputs: answer KNX reads with the last value written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answer_reads: bool,
    /// Outputs: write again every this many seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_s: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub mode: Mode,
    /// KNX IP interface for tunneling: `IP` or `IP:port`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host: String,
    /// Network interface for routing: its IPv4 address, or `0.0.0.0`.
    #[serde(default = "any_interface")]
    pub interface: String,
    #[serde(default = "default_input_group")]
    pub input_group: String,
    #[serde(default = "default_output_group")]
    pub output_group: String,
    /// How often the gateway refreshes the input group.
    #[serde(default = "default_input_period")]
    pub input_period_ms: u64,
    /// How often the runtime publishes the output group.
    #[serde(default = "default_output_period")]
    pub output_period_ms: u64,
    #[serde(default)]
    pub points: Vec<Point>,
}

fn any_interface() -> String {
    "0.0.0.0".into()
}
fn default_input_group() -> String {
    "KnxIn".into()
}
fn default_output_group() -> String {
    "KnxOut".into()
}
fn default_input_period() -> u64 {
    1000
}
fn default_output_period() -> u64 {
    100
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Tunnel,
            host: String::new(),
            interface: any_interface(),
            input_group: default_input_group(),
            output_group: default_output_group(),
            input_period_ms: default_input_period(),
            output_period_ms: default_output_period(),
            points: Vec::new(),
        }
    }
}

/// IEC identifier, at most 64 characters (as on the signal bus).
pub fn valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The IEC type a datapoint type is carried as on the bus.
pub fn iec_type(dpt: Dpt) -> &'static str {
    match dpt {
        Dpt::Bool => "BOOL",
        Dpt::Control | Dpt::Dimming | Dpt::U8 | Dpt::Scene => "USINT",
        Dpt::Percent | Dpt::Angle | Dpt::Float16 | Dpt::Float32 => "REAL",
        Dpt::I8 => "SINT",
        Dpt::U16 => "UINT",
        Dpt::I16 => "INT",
        Dpt::U32 | Dpt::Raw(_) => "UDINT",
        Dpt::I32 => "DINT",
        Dpt::Text14 => "STRING",
    }
}

fn bus_type(dpt: Dpt) -> serde_json::Value {
    match dpt {
        Dpt::Text14 => serde_json::json!({"type": "STRING", "length": 14}),
        other => serde_json::json!({"type": iec_type(other)}),
    }
}

fn st_type(dpt: Dpt) -> &'static str {
    match dpt {
        Dpt::Text14 => "STRING(14)",
        other => iec_type(other),
    }
}

impl Config {
    pub fn inputs(&self) -> impl Iterator<Item = &Point> {
        self.points.iter().filter(|p| p.direction == Direction::In)
    }

    pub fn outputs(&self) -> impl Iterator<Item = &Point> {
        self.points.iter().filter(|p| p.direction == Direction::Out)
    }

    /// Every problem, one line each. Empty when the setup can be generated.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        match self.mode {
            Mode::Tunnel => {
                if self.host.trim().is_empty() {
                    problems.push(crate::i18n::tr("Oppgi IP-adressen til KNX IP-interfacet.").into());
                } else if !valid_host(self.host.trim()) {
                    problems.push(crate::i18n::format("«{}» er ikke en IPv4-adresse (med valgfri port).", &[self.host.trim()]));
                }
            }
            Mode::Routing => {
                if self.interface.trim().parse::<std::net::Ipv4Addr>().is_err() {
                    problems.push(crate::i18n::format("Nettverksgrensesnittet «{}» er ikke en IPv4-adresse.", &[self.interface.trim()]));
                }
            }
        }
        for (group, period) in [
            (&self.input_group, self.input_period_ms),
            (&self.output_group, self.output_period_ms),
        ] {
            if !valid_identifier(group) {
                problems.push(crate::i18n::format("Gruppenavnet «{}» er ikke en IEC-identifikator.", &[group.as_str()]));
            }
            if !(10..=86_400_000).contains(&period) {
                problems.push(format!("{group}: {}", crate::i18n::tr("oppdateringstiden må være 10 ms – 24 t.")));
            }
        }
        if self.input_group.eq_ignore_ascii_case(&self.output_group) {
            problems.push(crate::i18n::tr("Inn- og utgruppen må ha ulike navn.").into());
        }
        if self.points.len() > MAX_POINTS {
            problems.push(crate::i18n::format("Høyst {} punkter.", &[&MAX_POINTS.to_string()]));
        }
        let mut names = HashSet::new();
        let mut outputs = HashSet::new();
        for point in &self.points {
            let label = if point.name.is_empty() {
                point.address.clone()
            } else {
                point.name.clone()
            };
            if !valid_identifier(&point.name) || point.name.len() + VARIABLE_PREFIX.len() > 64 {
                problems.push(crate::i18n::format("«{}» er ikke et gyldig signalnavn (bokstav eller _, så bokstaver, tall og _, høyst {} tegn).", &[&point.name, &(64 - VARIABLE_PREFIX.len()).to_string()]));
            } else if !names.insert(point.name.to_ascii_uppercase()) {
                problems.push(crate::i18n::format("Signalnavnet «{}» er brukt to ganger.", &[&point.name]));
            }
            match point.address.parse::<GroupAddress>() {
                Ok(ga) => {
                    if point.direction == Direction::Out && !outputs.insert(ga) {
                        problems.push(crate::i18n::format("{}: gruppeadressen {} skrives av to utganger.", &[&label, &ga.to_string()]));
                    }
                }
                Err(_) => problems.push(crate::i18n::format("{}: «{}» er ikke en gruppeadresse (hoved/midt/under).", &[&label, &point.address])),
            }
            if let Err(e) = point.dpt.parse::<Dpt>() {
                problems.push(format!("{label}: {e}"));
            }
            if let Some(repeat) = point.repeat_s {
                if point.direction == Direction::In || !(repeat.is_finite() && repeat >= 0.1) {
                    problems.push(format!("{label}: {}", crate::i18n::tr("gjentak gjelder utganger og må være minst 0,1 s.")));
                }
            }
        }
        problems
    }

    fn checked(&self) -> Result<(), String> {
        let problems = self.problems();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("\n"))
        }
    }

    fn signals<'a>(points: impl Iterator<Item = &'a Point>) -> Vec<serde_json::Value> {
        points
            .map(|p| {
                let mut signal = bus_type(p.dpt.parse().unwrap());
                signal["name"] = p.name.clone().into();
                signal
            })
            .collect()
    }

    /// The KNX groups for the bus layout (`format: 1`). A group without points is left out.
    pub fn bus_groups(&self, cycle_ms: u64) -> Result<Vec<serde_json::Value>, String> {
        self.checked()?;
        let stale = |period: u64| (period * 3).max(cycle_ms * 3).min(86_400_000);
        let mut groups = Vec::new();
        if self.inputs().next().is_some() {
            groups.push(serde_json::json!({
                "name": self.input_group,
                "owner": GATEWAY_OWNER,
                "period_ms": self.input_period_ms,
                "stale_ms": stale(self.input_period_ms),
                "signals": Self::signals(self.inputs()),
            }));
        }
        if self.outputs().next().is_some() {
            groups.push(serde_json::json!({
                "name": self.output_group,
                "owner": "runtime",
                "period_ms": self.output_period_ms,
                "stale_ms": stale(self.output_period_ms),
                "signals": Self::signals(self.outputs()),
            }));
        }
        Ok(groups)
    }

    pub fn bus_layout(&self, cycle_ms: u64) -> Result<String, String> {
        let layout = serde_json::json!({"format": 1, "groups": self.bus_groups(cycle_ms)?});
        Ok(serde_json::to_string_pretty(&layout).unwrap())
    }

    /// `knx-gateway.json` for `procerion-knx-gateway`.
    pub fn gateway_config(&self, bus_dir: &str, layout_file: &str) -> Result<String, String> {
        self.checked()?;
        let knx = match self.mode {
            Mode::Tunnel => serde_json::json!({"tunnel": self.host.trim()}),
            Mode::Routing => serde_json::json!({"routing": self.interface.trim()}),
        };
        let mut config = serde_json::json!({
            "bus": {"dir": bus_dir, "layout": layout_file},
            "owner": GATEWAY_OWNER,
            "knx": knx,
        });
        let inputs: Vec<_> = self
            .inputs()
            .map(|p| {
                serde_json::json!({
                    "signal": p.name, "address": p.address.trim(), "dpt": p.dpt.trim(),
                    "read_at_start": p.read_at_start,
                })
            })
            .collect();
        if !inputs.is_empty() {
            config["input_group"] = self.input_group.clone().into();
            config["inputs"] = inputs.into();
        }
        let outputs: Vec<_> = self
            .outputs()
            .map(|p| {
                let mut o = serde_json::json!({
                    "signal": p.name, "address": p.address.trim(), "dpt": p.dpt.trim(),
                    "answer_reads": p.answer_reads,
                });
                if let Some(repeat) = p.repeat_s {
                    o["repeat_s"] = repeat.into();
                }
                o
            })
            .collect();
        if !outputs.is_empty() {
            config["output_group"] = self.output_group.clone().into();
            config["outputs"] = outputs.into();
        }
        Ok(serde_json::to_string_pretty(&config).unwrap())
    }

    /// The `bus` section of the runtime's configuration: every signal bound to its variable in
    /// the task's program instance (`MainInstance`), and the input group's quality and age.
    pub fn runtime_bus(
        &self,
        bus_dir: &str,
        layout_file: &str,
        instance: &str,
    ) -> Result<String, String> {
        self.checked()?;
        let bindings: Vec<_> = self
            .inputs()
            .map(|p| (&self.input_group, p))
            .chain(self.outputs().map(|p| (&self.output_group, p)))
            .map(|(group, p)| {
                serde_json::json!({
                    "group": group, "signal": p.name,
                    "variable": format!("{instance}.{VARIABLE_PREFIX}{}", p.name),
                })
            })
            .collect();
        let mut bus = serde_json::json!({
            "dir": bus_dir,
            "layout": layout_file,
            "bindings": bindings,
        });
        if self.inputs().next().is_some() {
            bus["status"] = serde_json::json!([{
                "group": self.input_group,
                "quality": format!("{instance}.{VARIABLE_PREFIX}{}Quality", self.input_group),
                "age_ms": format!("{instance}.{VARIABLE_PREFIX}{}AgeMs", self.input_group),
            }]);
        }
        Ok(serde_json::to_string_pretty(&serde_json::json!({"bus": bus})).unwrap())
    }

    /// Declarations to put in Main's VAR block.
    pub fn main_declarations(&self) -> Result<String, String> {
        self.checked()?;
        let mut text = String::from("(* KNX signals, generated by Studio from the KNX setup. *)\n");
        let line = |text: &mut String, p: &Point, arrow: &str| {
            let dpt: Dpt = p.dpt.parse().unwrap();
            text.push_str(&format!(
                "{VARIABLE_PREFIX}{} : {}; (* {arrow} {} {}{} *)\n",
                p.name,
                st_type(dpt),
                p.address.trim(),
                p.dpt.trim(),
                if p.description.is_empty() {
                    String::new()
                } else {
                    format!(", {}", p.description.replace("*)", "* )"))
                }
            ));
        };
        for p in self.inputs() {
            line(&mut text, p, "KNX →");
        }
        if self.inputs().next().is_some() {
            text.push_str(&format!(
                "{VARIABLE_PREFIX}{g}Quality : INT; (* 0 init, 1 good, 2 bad, 3 stale *)\n{VARIABLE_PREFIX}{g}AgeMs : LINT;\n",
                g = self.input_group
            ));
        }
        for p in self.outputs() {
            line(&mut text, p, "→ KNX");
        }
        Ok(text)
    }

    /// The Main variables the bindings need, each with its declaration line.
    fn declaration_lines(&self) -> Result<Vec<(String, String)>, String> {
        let text = self.main_declarations()?;
        Ok(text
            .lines()
            .filter_map(|line| {
                let name = line.split(':').next()?.trim();
                name.starts_with(VARIABLE_PREFIX)
                    .then(|| (name.to_string(), line.to_string()))
            })
            .collect())
    }

    /// Variables the bindings need that `source` does not declare.
    pub fn missing_declarations(&self, source: &str) -> Result<Vec<String>, String> {
        let declared = declared_names(source);
        Ok(self
            .declaration_lines()?
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| !declared.contains(&name.to_ascii_uppercase()))
            .collect())
    }

    /// Main's source with the missing declarations added: in the program's first `VAR` block,
    /// or a new one after the `PROGRAM` line. `None` when nothing is missing.
    pub fn insert_declarations(
        &self,
        main: &str,
    ) -> Result<Option<(String, std::ops::Range<usize>)>, String> {
        insert_into_main(main, &self.declaration_lines()?)
    }
}

/// Main's source with the declarations it lacks added (also used by the I/O address table);
/// in procerion-codegen (MIT), with [`declared_names`].
pub use procerion_codegen::injected::{declared_names, insert_into_main};

impl Config {
    /// The program package's bus files for a build of `source` (plugin API v1.8). Fails when the
    /// program does not declare the variables the bindings need.
    pub fn package_for(
        &self,
        source: &str,
        task: &crate::task::Settings,
    ) -> Result<Vec<(String, String)>, String> {
        let problems = self.problems();
        if !problems.is_empty() {
            return Err(crate::i18n::format("KNX-oppsettet har feil og kan ikke bygges med:\n{}", &[&problems.join("\n")]));
        }
        let missing = self.missing_declarations(source)?;
        if !missing.is_empty() {
            let shown: Vec<_> = missing.iter().take(8).cloned().collect();
            return Err(crate::i18n::format("Programmet mangler variabler som KNX-oppsettet binder: {}{}. Bruk «Sett inn i Main» i KNX-fanen.", &[&shown.join(", "), if missing.len() > 8 { " …" } else { "" }]));
        }
        let bus: serde_json::Value =
            serde_json::from_str(&self.runtime_bus("", "", &task.instance)?).unwrap();
        let mut bindings = bus["bus"].clone();
        if let Some(map) = bindings.as_object_mut() {
            map.remove("dir");
            map.remove("layout");
        }
        Ok(vec![
            (
                "bus.json".into(),
                self.bus_layout(u64::from(task.base_cycle_ms()))?,
            ),
            (
                "bus-bindings.json".into(),
                serde_json::to_string_pretty(&bindings).unwrap(),
            ),
            (
                "knx-gateway.json".into(),
                self.gateway_config("", LAYOUT_FILE)?,
            ),
        ])
    }
}


fn valid_host(host: &str) -> bool {
    let (ip, port) = match host.rsplit_once(':') {
        Some((ip, port)) => (ip, Some(port)),
        None => (host, None),
    };
    ip.parse::<std::net::Ipv4Addr>().is_ok()
        && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|p| p > 0))
}

/// A signal name from an ETS group name: ASCII letters, digits and `_`, Norwegian letters
/// transliterated, a leading digit prefixed.
pub fn signal_name(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("Ae"),
            'ø' | 'ö' => out.push_str("oe"),
            'Ø' | 'Ö' => out.push_str("Oe"),
            'å' => out.push_str("aa"),
            'Å' => out.push_str("Aa"),
            'ä' => out.push_str("ae"),
            'Ä' => out.push_str("Ae"),
            'ü' => out.push_str("ue"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            c if c.is_ascii_alphanumeric() => out.push(c),
            _ => {
                if !out.ends_with('_') {
                    out.push('_');
                }
            }
        }
    }
    let mut name = out.trim_matches('_').to_string();
    if name.is_empty() {
        name = "GA".into();
    }
    if name.as_bytes()[0].is_ascii_digit() {
        name.insert_str(0, "GA_");
    }
    name.truncate(64 - VARIABLE_PREFIX.len());
    name
}

/// What an ETS import found.
#[derive(Debug, Default, PartialEq)]
pub struct Import {
    pub points: Vec<Point>,
    /// Lines or entries that were skipped, and why.
    pub notes: Vec<String>,
}

/// One group address from an export, before it becomes a point.
struct Entry {
    name: String,
    address: String,
    dpt: String,
    description: String,
}

/// ETS writes `DPST-9-1` or `DPT-9`; Procerion uses `9.001` / `9`.
fn ets_dpt(text: &str) -> String {
    // Several types can be listed; the first wins.
    let first = text
        .split([',', ' '])
        .find(|s| !s.trim().is_empty())
        .unwrap_or("");
    let t = first.trim();
    let upper = t.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("DPST-") {
        if let Some((main, sub)) = rest.split_once('-') {
            if let (Ok(main), Ok(sub)) = (main.parse::<u16>(), sub.parse::<u16>()) {
                return format!("{main}.{sub:03}");
            }
        }
    }
    if let Some(rest) = upper.strip_prefix("DPT-") {
        if rest.parse::<u16>().is_ok() {
            return rest.to_string();
        }
    }
    t.to_string()
}

fn to_points(entries: Vec<Entry>, existing: &[Point], notes: &mut Vec<String>) -> Vec<Point> {
    let mut names: HashSet<String> = existing
        .iter()
        .map(|p| p.name.to_ascii_uppercase())
        .collect();
    let known: HashSet<GroupAddress> = existing
        .iter()
        .filter_map(|p| p.address.parse().ok())
        .collect();
    let mut points = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let Ok(ga) = entry.address.trim().parse::<GroupAddress>() else {
            continue;
        };
        if known.contains(&ga) || !seen.insert(ga) {
            notes.push(crate::i18n::format("{} finnes fra før og er hoppet over.", &[&ga.to_string()]));
            continue;
        }
        let dpt = ets_dpt(&entry.dpt);
        if dpt.is_empty() {
            notes.push(crate::i18n::format("{} «{}» har ingen datatype i ETS; sett den før oppsettet kan genereres.", &[&ga.to_string(), &entry.name]));
        } else if let Err(e) = dpt.parse::<Dpt>() {
            notes.push(format!("{ga} «{}»: {e}", entry.name));
        }
        let base = signal_name(&entry.name);
        let mut name = base.clone();
        let mut n = 2;
        while !names.insert(name.to_ascii_uppercase()) {
            let suffix = format!("_{n}");
            let mut b = base.clone();
            b.truncate(64 - VARIABLE_PREFIX.len() - suffix.len());
            name = b + &suffix;
            n += 1;
        }
        points.push(Point {
            name,
            address: ga.to_string(),
            dpt,
            direction: Direction::In,
            description: entry.description.trim().to_string(),
            read_at_start: false,
            answer_reads: false,
            repeat_s: None,
        });
    }
    points
}

/// Splits one CSV line with the given separator; quotes may contain separators and `""`.
fn csv_fields(line: &str, separator: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == separator && !quoted => fields.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    fields.push(field);
    fields.into_iter().map(|f| f.trim().to_string()).collect()
}

/// ETS group address export as CSV (separator `,`, `;` or tab, with a header line). Main and
/// middle group lines (`1/-/-`) are skipped.
pub fn import_csv(text: &str, existing: &[Point]) -> Result<Import, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next().ok_or(crate::i18n::tr("Filen er tom."))?;
    let separator = ['\t', ';', ',']
        .into_iter()
        .max_by_key(|s| header_line.matches(*s).count())
        .unwrap();
    let header: Vec<String> = csv_fields(header_line, separator)
        .into_iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();
    let column = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let address = column(&["address", "adresse", "group address"])
        .ok_or(crate::i18n::tr("Fant ingen kolonne «Address» – er dette en ETS-eksport av gruppeadresser?"))?;
    let name = column(&["group name", "name", "sub", "gruppenname", "navn"]);
    let dpt = column(&["datapointtype", "datapoint type", "dpt", "datenpunkttyp"]);
    let description = column(&["description", "beschreibung", "beskrivelse"]);
    let mut entries = Vec::new();
    for line in lines {
        let fields = csv_fields(line, separator);
        let get = |i: Option<usize>| i.and_then(|i| fields.get(i)).cloned().unwrap_or_default();
        let addr = get(Some(address));
        if addr.contains('-') || addr.is_empty() {
            continue;
        }
        let mut entry_name = get(name);
        if entry_name.is_empty() {
            entry_name = format!("GA_{}", addr.replace('/', "_"));
        }
        entries.push(Entry {
            name: entry_name,
            address: addr,
            dpt: get(dpt),
            description: get(description),
        });
    }
    let mut notes = Vec::new();
    let points = to_points(entries, existing, &mut notes);
    Ok(Import { points, notes })
}

/// ETS group address export as XML (`GroupAddress-Export`, `GroupAddress` elements with
/// `Name`, `Address`, `DPTs`, `Description`).
pub fn import_xml(text: &str, existing: &[Point]) -> Result<Import, String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut entries = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e))
                if e.local_name().as_ref() == b"GroupAddress" =>
            {
                let mut entry = Entry {
                    name: String::new(),
                    address: String::new(),
                    dpt: String::new(),
                    description: String::new(),
                };
                for attribute in e.attributes().flatten() {
                    let value = attribute
                        .decoded_and_normalized_value(
                            quick_xml::XmlVersion::Implicit1_0,
                            reader.decoder(),
                        )
                        .map(|v| v.into_owned())
                        .unwrap_or_default();
                    match attribute.key.local_name().as_ref() {
                        b"Name" => entry.name = value,
                        b"Address" => entry.address = value,
                        b"DPTs" | b"DatapointType" => entry.dpt = value,
                        b"Description" => entry.description = value,
                        _ => {}
                    }
                }
                entries.push(entry);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML: {e}")),
        }
    }
    if entries.is_empty() {
        return Err(
            crate::i18n::tr("Fant ingen GroupAddress-elementer – er dette en ETS-eksport av gruppeadresser?").into(),
        );
    }
    let mut notes = Vec::new();
    let points = to_points(entries, existing, &mut notes);
    Ok(Import { points, notes })
}

/// The KNX page's state that is not saved in the project.
#[derive(Default)]
pub struct View {
    pub message: String,
    pub notes: Vec<String>,
    preview: usize,
    /// When the KNX page last asked the runtime for its status.
    status_asked: Option<std::time::Instant>,
}

/// How often the KNX page asks a connected runtime for the gateway's state.
pub const STATUS_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// What the KNX page says about the gateway on the PLC, from the runtime's status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GatewayState {
    /// No runtime connected.
    Unknown,
    /// Connected, but the runtime runs no gateway (no KNX program deployed, or an older runtime).
    NotRunning,
    Running {
        restarts: u32,
    },
    Restarting {
        restarts: u32,
        message: String,
    },
    Stopped {
        message: String,
    },
}

pub fn gateway_state(
    connected: bool,
    services: &[plc_runtime_client::ServiceStatus],
) -> GatewayState {
    use plc_runtime_client::ServiceState;
    if !connected {
        return GatewayState::Unknown;
    }
    match services.iter().find(|s| s.name == "knx-gateway") {
        None => GatewayState::NotRunning,
        Some(s) => match s.state {
            ServiceState::Running => GatewayState::Running {
                restarts: s.restarts,
            },
            ServiceState::Restarting => GatewayState::Restarting {
                restarts: s.restarts,
                message: s.message.clone(),
            },
            ServiceState::Stopped => GatewayState::Stopped {
                message: s.message.clone(),
            },
        },
    }
}

const DPT_CHOICES: [(&str, &str); 14] = [
    ("1.001", "1.001 Av/på"),
    ("1.008", "1.008 Opp/ned"),
    ("1.019", "1.019 Vindu/dør"),
    ("3.007", "3.007 Dimming"),
    ("5.001", "5.001 Prosent"),
    ("5.010", "5.010 Teller 0–255"),
    ("7.001", "7.001 Pulser 16 bit"),
    ("9.001", "9.001 Temperatur °C"),
    ("9.004", "9.004 Lux"),
    ("9.007", "9.007 Fuktighet %"),
    ("12.001", "12.001 Teller 32 bit"),
    ("13.010", "13.010 Energi Wh"),
    ("14.056", "14.056 Effekt W"),
    ("17.001", "17.001 Scene"),
];

impl crate::Studio {
    fn knx_device(&mut self) -> Option<usize> {
        self.instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
    }

    pub(crate) fn knx_ui(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.knx_device() else {
            ui.label(crate::i18n::tr("Velg en enhet i prosjekttreet."));
            return;
        };
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            ui.label(crate::i18n::tr(
                "KNX via signalbussen krever Procerion-runtimen på enheten.",
            ));
            return;
        }
        let cycle_ms = u64::from(self.instances[index].runtime.task.base_cycle_ms());
        let instance = self.instances[index].runtime.task.instance.clone();
        let device_name = self.instances[index].name.clone();
        let mut view = std::mem::take(&mut self.knx_view);
        let device = &mut self.instances[index];
        let about = crate::i18n::tr(
            "Gruppeadresser blir signaler på signalbussen gjennom KNX-gatewayen (KNXnet/IP). Inn: KNX → PLS. Ut: PLS → KNX.",
        );
        crate::page::header(ui, crate::icons::Icon::Link, "KNX", &device_name, about, |_| ());
        if device.runtime.knx.is_none() {
            if crate::page::empty(
                ui,
                crate::icons::Icon::Link,
                crate::i18n::tr("KNX er ikke i bruk"),
                about,
                Some(crate::i18n::tr("Slå på KNX for denne enheten")),
            ) {
                device.runtime.knx = Some(Config::default());
            }
            self.knx_view = view;
            return;
        }
        // The gateway on the PLC, from the connected runtime's status (asked every 5 s here).
        let connected = device.runtime.snapshot.is_some();
        if connected
            && view
                .status_asked
                .is_none_or(|at| at.elapsed() >= STATUS_INTERVAL)
            && device.runtime.refresh_status()
        {
            view.status_asked = Some(std::time::Instant::now());
        }
        if connected {
            ui.ctx().request_repaint_after(STATUS_INTERVAL);
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("KNX-gateway på PLS-en:"));
            match gateway_state(connected, device.runtime.services()) {
                GatewayState::Unknown => {
                    ui.weak(crate::i18n::tr("ukjent – koble til PLS-en"));
                }
                GatewayState::NotRunning => {
                    ui.weak(crate::i18n::tr(
                        "kjører ikke – last opp et program med KNX-oppsett (runtime v0.4.0 eller nyere)",
                    ));
                }
                GatewayState::Running { restarts } => {
                    ui.colored_label(crate::theme::success(), crate::i18n::tr("kjører"));
                    if restarts > 0 {
                        ui.weak(crate::i18n::format("({} omstarter)", &[&restarts.to_string()]));
                    }
                }
                GatewayState::Restarting { restarts, message } => {
                    ui.colored_label(
                        crate::theme::warning(),
                        crate::i18n::format("startes på nytt ({} omstarter)", &[&restarts.to_string()]),
                    );
                    if !message.is_empty() {
                        ui.weak(message);
                    }
                }
                GatewayState::Stopped { message } => {
                    ui.colored_label(crate::theme::error(), crate::i18n::tr("stoppet"));
                    if !message.is_empty() {
                        ui.weak(message);
                    }
                }
            }
        });
        let mut remove_all = false;
        let mut insert = false;
        let config = device.runtime.knx.as_mut().unwrap();
        ui.separator();
        egui::Grid::new("knx-link").num_columns(2).show(ui, |ui| {
            ui.label(crate::i18n::tr("Forbindelse"));
            ui.horizontal(|ui| {
                ui.radio_value(
                    &mut config.mode,
                    Mode::Tunnel,
                    crate::i18n::tr("Tunnel (KNX IP-interface)"),
                );
                ui.radio_value(
                    &mut config.mode,
                    Mode::Routing,
                    crate::i18n::tr("Routing (multicast)"),
                );
            });
            ui.end_row();
            match config.mode {
                Mode::Tunnel => {
                    ui.label(crate::i18n::tr("IP-interface"));
                    ui.add(
                        crate::theme::field(&mut config.host)
                            .hint_text(crate::theme::hint("192.168.1.50"))
                            .desired_width(192.),
                    );
                }
                Mode::Routing => {
                    ui.label(crate::i18n::tr("Nettverksgrensesnitt"));
                    ui.add(
                        crate::theme::field(&mut config.interface)
                            .hint_text(crate::theme::hint("0.0.0.0"))
                            .desired_width(192.),
                    );
                }
            }
            ui.end_row();
            ui.label(crate::i18n::tr("Inngruppe (gatewayen eier)"));
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut config.input_group).desired_width(132.));
                ui.add(
                    egui::DragValue::new(&mut config.input_period_ms)
                        .range(10..=86_400_000)
                        .suffix(" ms"),
                );
            });
            ui.end_row();
            ui.label(crate::i18n::tr("Utgruppe (runtimen eier)"));
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut config.output_group).desired_width(132.));
                ui.add(
                    egui::DragValue::new(&mut config.output_period_ms)
                        .range(10..=86_400_000)
                        .suffix(" ms"),
                );
            });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Importer fra ETS …"))
                .on_hover_text(crate::i18n::tr("ETS: Gruppeadresser → Eksporter, CSV eller XML. Nye adresser legges til som innganger; sett retning for utgangene."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("ETS-eksport"), &["csv", "xml", "txt"])
                    .pick_file()
                {
                    let result = std::fs::read(&path)
                        .map_err(|e| e.to_string())
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .and_then(|text| {
                            if text.trim_start_matches('\u{feff}').trim_start().starts_with('<') {
                                import_xml(&text, &config.points)
                            } else {
                                import_csv(&text, &config.points)
                            }
                        });
                    match result {
                        Ok(import) => {
                            view.message = crate::i18n::format(
                                "Importerte {} gruppeadresser fra {}.",
                                &[&import.points.len().to_string(), &path.display().to_string()],
                            );
                            view.notes = import.notes;
                            config.points.extend(import.points);
                        }
                        Err(e) => {
                            view.message = format!("{}: {e}", crate::i18n::tr("Import feilet"));
                            view.notes.clear();
                        }
                    }
                }
            }
            if ui.button(crate::i18n::tr("Legg til punkt")).clicked() {
                let mut n = config.points.len() + 1;
                while config.points.iter().any(|p| p.name.eq_ignore_ascii_case(&format!("Point{n}"))) {
                    n += 1;
                }
                config.points.push(Point {
                    name: format!("Point{n}"),
                    address: "0/0/1".into(),
                    dpt: "1.001".into(),
                    direction: Direction::In,
                    description: String::new(),
                    read_at_start: false,
                    answer_reads: false,
                    repeat_s: None,
                });
            }
            if ui.button(crate::i18n::tr("Eksporter oppsett …"))
                .on_hover_text(crate::i18n::tr("Skriver bus.json, knx-gateway.json, runtime-bus.json og Main-deklarasjonene til en mappe."))
                .clicked()
            {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    view.message = match export(config, cycle_ms, &instance, &dir) {
                        Ok(files) => crate::i18n::format("Skrev {} til {}.", &[&files.join(", "), &dir.display().to_string()]),
                        Err(e) => format!("{}: {e}", crate::i18n::tr("Eksport feilet")),
                    };
                }
            }
            if ui
                .button(crate::i18n::tr("Sett inn i Main"))
                .on_hover_text(crate::i18n::tr(
                    "Legger de manglende KNX-variablene inn i Main sin VAR-blokk. Angre i ST-editoren gjenoppretter Main.",
                ))
                .clicked()
            {
                insert = true;
            }
            if ui.button(crate::i18n::tr("Fjern KNX")).clicked() {
                remove_all = true;
            }
        });
        if !view.message.is_empty() {
            ui.label(&view.message);
        }
        for note in &view.notes {
            crate::theme::note(ui, note);
        }
        ui.separator();
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("knx-points")
            .max_height((ui.available_height() - 240.).max(160.))
            .show(ui, |ui| {
                egui::Grid::new("knx-points-grid")
                    .striped(true)
                    .num_columns(8)
                    .show(ui, |ui| {
                        for title in [
                            "Signal",
                            "Gruppeadresse",
                            crate::i18n::tr("Datatype"),
                            crate::i18n::tr("Type"),
                            "Retning",
                            "Valg",
                            "Beskrivelse",
                            "",
                        ] {
                            crate::theme::column(ui, crate::i18n::tr(title));
                        }
                        ui.end_row();
                        for (i, point) in config.points.iter_mut().enumerate() {
                            ui.add(crate::theme::field(&mut point.name).desired_width(162.));
                            ui.add(
                                crate::theme::field(&mut point.address).desired_width(92.),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    crate::theme::field(&mut point.dpt).desired_width(72.),
                                );
                                egui::ComboBox::from_id_salt(("knx-dpt", i))
                                    .selected_text("")
                                    .width(18.)
                                    .show_ui(ui, |ui| {
                                        for (value, label) in DPT_CHOICES {
                                            ui.selectable_value(
                                                &mut point.dpt,
                                                value.to_string(), crate::i18n::tr(label),
                                            );
                                        }
                                    });
                            });
                            ui.label(point.dpt.parse::<Dpt>().map(st_type).unwrap_or("?"));
                            egui::ComboBox::from_id_salt(("knx-dir", i))
                                .selected_text(match point.direction {
                                    Direction::In => crate::i18n::tr("Inn"),
                                    Direction::Out => crate::i18n::tr("Ut"),
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut point.direction,
                                        Direction::In,
                                        crate::i18n::tr("Inn"),
                                    );
                                    ui.selectable_value(
                                        &mut point.direction,
                                        Direction::Out,
                                        crate::i18n::tr("Ut"),
                                    );
                                });
                            ui.horizontal(|ui| match point.direction {
                                Direction::In => {
                                    ui.checkbox(
                                        &mut point.read_at_start,
                                        crate::i18n::tr("Les ved start"),
                                    );
                                    point.answer_reads = false;
                                    point.repeat_s = None;
                                }
                                Direction::Out => {
                                    ui.checkbox(
                                        &mut point.answer_reads,
                                        crate::i18n::tr("Svar på lesing"),
                                    );
                                    let mut repeat = point.repeat_s.is_some();
                                    if ui
                                        .checkbox(&mut repeat, crate::i18n::tr("Gjenta"))
                                        .changed()
                                    {
                                        point.repeat_s = repeat.then_some(600.0);
                                    }
                                    if let Some(seconds) = &mut point.repeat_s {
                                        ui.add(
                                            egui::DragValue::new(seconds)
                                                .range(0.1..=86_400.0)
                                                .suffix(" s"),
                                        );
                                    }
                                    point.read_at_start = false;
                                }
                            });
                            ui.add(
                                crate::theme::field(&mut point.description)
                                    .desired_width(172.),
                            );
                            if ui
                                .small_button("×")
                                .on_hover_text(crate::i18n::tr("Fjern punktet"))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(i) = remove {
            config.points.remove(i);
        }
        let problems = config.problems();
        ui.separator();
        if problems.is_empty() {
            ui.label(crate::i18n::format(
                "{} innganger og {} utganger, klar til generering.",
                &[
                    &config.inputs().count().to_string(),
                    &config.outputs().count().to_string(),
                ],
            ));
        } else {
            for problem in problems.iter().take(12) {
                ui.colored_label(crate::theme::error(), problem);
            }
            if problems.len() > 12 {
                ui.label(crate::i18n::format(
                    "… og {} til.",
                    &[&(problems.len() - 12).to_string()],
                ));
            }
        }
        egui::CollapsingHeader::new(crate::i18n::tr("Generert"))
            .id_salt("knx-generated")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, title) in [
                        "bus.json",
                        "knx-gateway.json",
                        "runtime-bus.json",
                        "Main VAR",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut view.preview, i, *title);
                    }
                });
                let text = match view.preview {
                    0 => config.bus_layout(cycle_ms),
                    1 => config.gateway_config(BUS_DIR, LAYOUT_FILE),
                    2 => config.runtime_bus(BUS_DIR, LAYOUT_FILE, &instance),
                    _ => config.main_declarations(),
                }
                .unwrap_or_else(|e| e);
                egui::ScrollArea::vertical()
                    .id_salt("knx-preview")
                    .max_height(260.)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut text.as_str())
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        );
                    });
            });
        if remove_all {
            device.runtime.knx = None;
        }
        if insert {
            view.message = self.insert_knx_declarations(index);
        }
        self.knx_view = view;
    }

    /// Adds the missing KNX variables to the device's Main, through the ST editor (undo works).
    fn insert_knx_declarations(&mut self, index: usize) -> String {
        let device = &self.instances[index];
        if self.active_device != Some(device.id) {
            return crate::i18n::tr("Velg enheten i prosjekttreet først.").into();
        }
        let Some(config) = device.runtime.knx.clone() else {
            return String::new();
        };
        match config.insert_declarations(&self.source) {
            Ok(Some((after, selection))) => {
                self.editor.apply_source_edit(
                    self.source.clone(),
                    after,
                    selection,
                    crate::i18n::tr(
                        "KNX-variabler lagt inn i Main. Angre i ST-editoren gjenoppretter Main.",
                    )
                    .into(),
                );
                self.open(crate::Tab::Main);
                crate::i18n::tr("KNX-variablene er lagt inn i Main.").into()
            }
            Ok(None) => crate::i18n::tr("Main har allerede alle KNX-variablene.").into(),
            Err(error) => error,
        }
    }
}

/// Where the bus regions live on the PLC, and the layout's file name next to the configs.
pub const BUS_DIR: &str = "/dev/shm/procerion-bus/main";
pub const LAYOUT_FILE: &str = "bus.json";

/// Writes the generated files to `dir`. Returns their names.
pub fn export(
    config: &Config,
    cycle_ms: u64,
    instance: &str,
    dir: &std::path::Path,
) -> Result<Vec<String>, String> {
    let files = [
        (LAYOUT_FILE, config.bus_layout(cycle_ms)?),
        (
            "knx-gateway.json",
            config.gateway_config(BUS_DIR, LAYOUT_FILE)?,
        ),
        (
            "runtime-bus.json",
            config.runtime_bus(BUS_DIR, LAYOUT_FILE, instance)?,
        ),
        ("knx-main-var.st", config.main_declarations()?),
    ];
    for (name, text) in &files {
        std::fs::write(dir.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(files.iter().map(|(name, _)| name.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(name: &str, address: &str, dpt: &str, direction: Direction) -> Point {
        Point {
            name: name.into(),
            address: address.into(),
            dpt: dpt.into(),
            direction,
            description: String::new(),
            read_at_start: false,
            answer_reads: false,
            repeat_s: None,
        }
    }

    fn config() -> Config {
        let mut c = Config {
            host: "192.168.1.50".into(),
            ..Config::default()
        };
        c.points = vec![
            point("RoomTemp", "1/1/1", "9.001", Direction::In),
            point("Window", "1/1/2", "DPST-1-19", Direction::In),
            point("Light", "2/0/1", "1.001", Direction::Out),
            point("Label", "2/0/9", "16.001", Direction::Out),
        ];
        c.points[0].read_at_start = true;
        c.points[2].answer_reads = true;
        c.points[2].repeat_s = Some(600.0);
        c
    }

    #[test]
    fn the_generated_files_describe_the_same_signals() {
        let c = config();
        assert!(c.problems().is_empty(), "{:?}", c.problems());
        let layout: serde_json::Value = serde_json::from_str(&c.bus_layout(10).unwrap()).unwrap();
        assert_eq!(layout["format"], 1);
        let groups = layout["groups"].as_array().unwrap();
        assert_eq!(groups[0]["name"], "KnxIn");
        assert_eq!(groups[0]["owner"], "edge.knx");
        assert_eq!(groups[0]["stale_ms"], 3000);
        assert_eq!(
            groups[0]["signals"][0],
            serde_json::json!({"name": "RoomTemp", "type": "REAL"})
        );
        assert_eq!(groups[0]["signals"][1]["type"], "BOOL");
        assert_eq!(groups[1]["owner"], "runtime");
        assert_eq!(
            groups[1]["signals"][1],
            serde_json::json!({"name": "Label", "type": "STRING", "length": 14})
        );

        let gateway: serde_json::Value =
            serde_json::from_str(&c.gateway_config(BUS_DIR, LAYOUT_FILE).unwrap()).unwrap();
        assert_eq!(
            gateway["knx"],
            serde_json::json!({"tunnel": "192.168.1.50"})
        );
        assert_eq!(gateway["inputs"][0]["read_at_start"], true);
        assert_eq!(gateway["inputs"][1]["dpt"], "DPST-1-19");
        assert_eq!(gateway["outputs"][0]["repeat_s"], 600.0);
        assert_eq!(gateway["output_group"], "KnxOut");

        let bus: serde_json::Value =
            serde_json::from_str(&c.runtime_bus(BUS_DIR, LAYOUT_FILE, "MainInstance").unwrap())
                .unwrap();
        assert_eq!(
            bus["bus"]["bindings"][0]["variable"],
            "MainInstance.Knx_RoomTemp"
        );
        assert_eq!(bus["bus"]["bindings"][2]["group"], "KnxOut");
        assert_eq!(
            bus["bus"]["status"][0]["quality"],
            "MainInstance.Knx_KnxInQuality"
        );

        let declarations = c.main_declarations().unwrap();
        assert!(declarations.contains("Knx_RoomTemp : REAL; (* KNX → 1/1/1 9.001 *)"));
        assert!(declarations.contains("Knx_Label : STRING(14);"));
        assert!(declarations.contains("Knx_KnxInQuality : INT;"));
    }

    #[test]
    fn problems_name_what_is_wrong() {
        let mut c = config();
        c.host = "knx.local".into();
        c.points
            .push(point("RoomTemp", "1/1/9", "9.001", Direction::In));
        c.points
            .push(point("Two", "2/0/1", "1.001", Direction::Out));
        c.points
            .push(point("Bad", "40/0/0", "4.001", Direction::In));
        c.points.push(point("9x", "1/1/10", "1.001", Direction::In));
        c.points[0].repeat_s = Some(5.0);
        let problems = c.problems().join("\n");
        for expected in [
            "knx.local",
            "used twice",
            "written by two outputs",
            "40/0/0",
            "4.001",
            "“9x”",
            "repeat applies",
        ] {
            assert!(problems.contains(expected), "{expected}: {problems}");
        }
        assert!(c.bus_layout(10).is_err());
        let mut routing = config();
        routing.mode = Mode::Routing;
        routing.host.clear();
        assert!(routing.problems().is_empty());
        routing.interface = "eth0".into();
        assert!(!routing.problems().is_empty());
        assert!(valid_host("10.0.0.1:3671") && !valid_host("10.0.0.1:0"));
    }

    #[test]
    fn an_ets_csv_export_becomes_points() {
        let csv = "\u{feff}\"Group name\";\"Address\";\"Central\";\"Unfiltered\";\"Description\";\"DatapointType\";\"Security\"\n\
\"Stue\";\"1/-/-\";\"\";\"\";\"\";\"\";\"Auto\"\n\
\"Lys\";\"1/1/-\";\"\";\"\";\"\";\"\";\"Auto\"\n\
\"Lys stue på/av\";\"1/1/1\";\"\";\"\";\"Taklys\";\"DPST-1-1\";\"Auto\"\n\
\"Temperatur; stue\";\"1/1/2\";\"\";\"\";\"\";\"DPST-9-1\";\"Auto\"\n\
\"Uten type\";\"1/1/3\";\"\";\"\";\"\";\"\";\"Auto\"\n\
\"Lys stue på/av\";\"1/1/4\";\"\";\"\";\"\";\"DPT-1\";\"Auto\"\n\
\"Finnes\";\"0/0/1\";\"\";\"\";\"\";\"DPST-1-1\";\"Auto\"\n";
        let existing = vec![point("Existing", "0/0/1", "1.001", Direction::In)];
        let import = import_csv(csv, &existing).unwrap();
        let names: Vec<_> = import.points.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Lys_stue_paa_av",
                "Temperatur_stue",
                "Uten_type",
                "Lys_stue_paa_av_2"
            ]
        );
        assert_eq!(import.points[0].dpt, "1.001");
        assert_eq!(import.points[0].description, "Taklys");
        assert_eq!(import.points[1].dpt, "9.001");
        assert_eq!(import.points[3].dpt, "1");
        assert_eq!(import.points[1].address, "1/1/2");
        assert!(
            import.notes.iter().any(|n| n.contains("1/1/3")),
            "{:?}",
            import.notes
        );
        assert!(
            import.notes.iter().any(|n| n.contains("0/0/1")),
            "{:?}",
            import.notes
        );
        assert!(import_csv("a,b\n1,2\n", &[]).is_err());
    }

    #[test]
    fn an_ets_xml_export_becomes_points() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<GroupAddress-Export xmlns="http://knx.org/xml/ga-export/01">
  <GroupRange Name="Stue" RangeStart="2048" RangeEnd="4095">
    <GroupRange Name="Lys" RangeStart="2304" RangeEnd="2559">
      <GroupAddress Name="Dimmer stue" Address="1/1/5" DPTs="DPST-5-1" Description="Verdi &amp; status" />
      <GroupAddress Name="2. etasje" Address="1/1/6" DPTs="DPST-14-56" />
    </GroupRange>
  </GroupRange>
</GroupAddress-Export>"#;
        let import = import_xml(xml, &[]).unwrap();
        assert_eq!(import.points.len(), 2);
        assert_eq!(import.points[0].name, "Dimmer_stue");
        assert_eq!(import.points[0].dpt, "5.001");
        assert_eq!(import.points[0].description, "Verdi & status");
        assert_eq!(import.points[1].name, "GA_2_etasje");
        assert_eq!(import.points[1].dpt, "14.056");
        assert!(import_xml("<a/>", &[]).is_err());
    }

    #[test]
    fn export_writes_the_four_files() {
        let dir = std::env::temp_dir().join(format!("procerion-knx-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = export(&config(), 10, "MainInstance", &dir).unwrap();
        assert_eq!(files.len(), 4);
        for file in files {
            assert!(dir.join(file).is_file());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The generated files against the real readers: the bus layout through `procerion-bus`, the
/// gateway configuration through the gateway itself, the runtime section's shape.
#[cfg(test)]
mod contract {
    use super::*;

    #[test]
    fn the_bus_and_the_gateway_accept_what_studio_generates() {
        let mut config = Config {
            host: "192.168.1.50:3671".into(),
            ..Config::default()
        };
        for (i, dpt) in [
            "1.001", "5.001", "9.001", "14.056", "16.001", "13.010", "10.001", "17.001",
        ]
        .iter()
        .enumerate()
        {
            for direction in [Direction::In, Direction::Out] {
                let name = format!("P{i}{direction:?}");
                let address = format!("{}/0/{i}", if direction == Direction::In { 1 } else { 2 });
                let mut point = Point {
                    name,
                    address,
                    dpt: dpt.to_string(),
                    direction,
                    description: String::new(),
                    read_at_start: direction == Direction::In,
                    answer_reads: direction == Direction::Out,
                    repeat_s: None,
                };
                if direction == Direction::Out && i == 0 {
                    point.repeat_s = Some(60.0);
                }
                config.points.push(point);
            }
        }
        let layout = procerion_bus::Layout::parse(&config.bus_layout(10).unwrap()).unwrap();
        assert_eq!(layout.groups.len(), 2);
        let gateway: procerion_knx_gateway::Config =
            serde_json::from_str(&config.gateway_config(BUS_DIR, LAYOUT_FILE).unwrap()).unwrap();
        procerion_knx_gateway::Gateway::new(&gateway, &layout).unwrap();
        let bus: serde_json::Value = serde_json::from_str(
            &config
                .runtime_bus(BUS_DIR, LAYOUT_FILE, "MainInstance")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bus["bus"]["bindings"].as_array().unwrap().len(), 16);
        for binding in bus["bus"]["bindings"].as_array().unwrap() {
            let group = layout.group(binding["group"].as_str().unwrap()).unwrap();
            assert!(group.item(binding["signal"].as_str().unwrap()).is_some());
        }
    }
}

#[cfg(test)]
mod studio {
    use super::*;
    use std::path::Path;

    fn studio_with_runtime_device() -> crate::Studio {
        let mut studio = crate::Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let model = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry: model,
            })
            .unwrap();
        studio
    }

    #[test]
    fn the_knx_setup_roundtrips_in_project_schema_fourteen() {
        let mut studio = studio_with_runtime_device();
        let text = studio.project_text().unwrap();
        assert!(
            !text.contains("schema_version = 14"),
            "no KNX, no new schema"
        );
        let mut config = Config {
            host: "192.168.1.50".into(),
            ..Config::default()
        };
        config.points.push(Point {
            name: "RoomTemp".into(),
            address: "1/1/1".into(),
            dpt: "9.001".into(),
            direction: Direction::In,
            description: "Stue".into(),
            read_at_start: true,
            answer_reads: false,
            repeat_s: None,
        });
        studio.instances[0].runtime.knx = Some(config.clone());
        let text = studio.project_text().unwrap();
        assert!(text.contains("schema_version = 14"));
        let path = std::env::temp_dir().join(format!(
            "procerion-knx-project-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let devices = studio.prepare_project(&path).unwrap().3;
        assert_eq!(devices[0].runtime.knx, Some(config));
        std::fs::write(
            &path,
            text.replace("schema_version = 14", "schema_version = 13"),
        )
        .unwrap();
        let older = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(older.err().unwrap().contains("schema 14"));
    }

    #[test]
    fn the_knx_tab_renders_off_and_on() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.select_device(Some(id));
        studio.open(crate::Tab::Knx);
        let render = |studio: &mut crate::Studio| {
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
            });
        };
        render(&mut studio);
        assert!(studio.instances[0].runtime.knx.is_none());
        let mut config = Config::default();
        config.points.push(Point {
            name: "Light".into(),
            address: "2/0/1".into(),
            dpt: "1.001".into(),
            direction: Direction::Out,
            description: String::new(),
            read_at_start: false,
            answer_reads: true,
            repeat_s: Some(600.0),
        });
        studio.instances[0].runtime.knx = Some(config);
        render(&mut studio);
        render(&mut studio);
        assert_eq!(
            studio.instances[0]
                .runtime
                .knx
                .as_ref()
                .unwrap()
                .points
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod deploy {
    use super::*;

    fn config() -> Config {
        let mut c = Config {
            host: "192.168.1.50".into(),
            ..Config::default()
        };
        c.points = vec![
            Point {
                name: "RoomTemp".into(),
                address: "1/1/1".into(),
                dpt: "9.001".into(),
                direction: Direction::In,
                description: String::new(),
                read_at_start: true,
                answer_reads: false,
                repeat_s: None,
            },
            Point {
                name: "Light".into(),
                address: "2/0/1".into(),
                dpt: "1.001".into(),
                direction: Direction::Out,
                description: String::new(),
                read_at_start: false,
                answer_reads: false,
                repeat_s: None,
            },
        ];
        c
    }

    #[test]
    fn missing_declarations_are_added_to_mains_var_block() {
        let c = config();
        let main = "PROGRAM Main\nVAR\n    Count : INT; (* Knx_Light : BOOL; in a comment *)\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n";
        let missing = c.missing_declarations(main).unwrap();
        assert_eq!(
            missing,
            [
                "Knx_RoomTemp",
                "Knx_KnxInQuality",
                "Knx_KnxInAgeMs",
                "Knx_Light"
            ]
        );
        let (after, selection) = c.insert_declarations(main).unwrap().unwrap();
        assert!(
            after.starts_with("PROGRAM Main\nVAR\n    Knx_RoomTemp : REAL;"),
            "{after}"
        );
        assert!(after[selection].ends_with("*)\n"));
        assert!(after.contains("    Count : INT;"));
        assert!(c.missing_declarations(&after).unwrap().is_empty());
        assert!(c.insert_declarations(&after).unwrap().is_none());
        assert!(
            crate::build_diagnostics::preflight(&after).is_empty(),
            "{after}"
        );

        // No VAR block: a new one after the PROGRAM line; CRLF is kept.
        let bare = "PROGRAM Main\r\n;\r\nEND_PROGRAM\r\n";
        let (after, _) = c.insert_declarations(bare).unwrap().unwrap();
        assert!(
            after.starts_with("PROGRAM Main\r\nVAR\r\n    Knx_RoomTemp : REAL;"),
            "{after:?}"
        );
        assert!(after.contains("END_VAR\r\n;\r\nEND_PROGRAM"), "{after:?}");
        assert!(!after.replace("\r\n", "").contains('\n'));
        assert!(c
            .insert_declarations("FUNCTION F : INT\nEND_FUNCTION")
            .is_err());
    }

    #[test]
    fn the_package_files_need_the_declarations_and_match_the_runtime() {
        let c = config();
        let task = crate::task::Settings::default();
        let error = c
            .package_for("PROGRAM Main\nEND_PROGRAM\n", &task)
            .unwrap_err();
        assert!(
            error.contains("Knx_RoomTemp") && error.contains("Insert into Main"),
            "{error}"
        );
        let (main, _) = c
            .insert_declarations("PROGRAM Main\nEND_PROGRAM\n")
            .unwrap()
            .unwrap();
        let files = c.package_for(&main, &task).unwrap();
        let names: Vec<_> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["bus.json", "bus-bindings.json", "knx-gateway.json"]);
        procerion_bus::Layout::parse(&files[0].1).unwrap();
        let bindings: serde_json::Value = serde_json::from_str(&files[1].1).unwrap();
        assert!(bindings.get("dir").is_none() && bindings.get("layout").is_none());
        assert_eq!(
            bindings["bindings"][0]["variable"],
            "MainInstance.Knx_RoomTemp"
        );
        assert_eq!(
            bindings["status"][0]["quality"],
            "MainInstance.Knx_KnxInQuality"
        );
        let gateway: procerion_knx_gateway::Config = serde_json::from_str(&files[2].1).unwrap();
        assert_eq!(gateway.inputs.len(), 1);

        let mut broken = c.clone();
        broken.host.clear();
        assert!(broken
            .package_for(&main, &task)
            .unwrap_err()
            .contains("IP address"));
    }
}

#[cfg(test)]
mod gateway_status {
    use super::*;
    use plc_runtime_client::{ServiceState, ServiceStatus};

    fn service(state: ServiceState, restarts: u32, message: &str) -> ServiceStatus {
        ServiceStatus {
            name: "knx-gateway".into(),
            state,
            restarts,
            message: message.into(),
        }
    }

    #[test]
    fn the_page_reads_the_gateway_state_from_the_runtime_status() {
        assert_eq!(gateway_state(false, &[]), GatewayState::Unknown);
        assert_eq!(gateway_state(true, &[]), GatewayState::NotRunning);
        assert_eq!(
            gateway_state(true, &[service(ServiceState::Running, 2, "")]),
            GatewayState::Running { restarts: 2 }
        );
        assert_eq!(
            gateway_state(
                true,
                &[service(
                    ServiceState::Restarting,
                    3,
                    "exited with exit status: 1"
                )]
            ),
            GatewayState::Restarting {
                restarts: 3,
                message: "exited with exit status: 1".into()
            }
        );
        let mut other = service(ServiceState::Running, 0, "");
        other.name = "other".into();
        assert_eq!(gateway_state(true, &[other]), GatewayState::NotRunning);
    }

    #[test]
    fn the_status_from_a_runtime_parses_and_renders() {
        // As the runtime sends it (plugin API v1.9).
        let snapshot: plc_runtime_client::Snapshot = serde_json::from_str(
            r#"{"version":"procerion-runtime 0.4.1","state":"RUNNING","capabilities":{"status":true},
                "test_server":false,"target":"linux-arm",
                "services":[{"name":"knx-gateway","state":"restarting","restarts":1,"message":"exited"}]}"#,
        )
        .unwrap();
        let mut studio = crate::Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let model = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry: model,
            })
            .unwrap();
        let id = studio.instances[0].id;
        studio.instances[0].runtime.knx = Some(Config::default());
        studio.instances[0].runtime.snapshot = Some(snapshot);
        assert_eq!(
            gateway_state(true, studio.instances[0].runtime.services()),
            GatewayState::Restarting {
                restarts: 1,
                message: "exited".into()
            }
        );
        studio.select_device(Some(id));
        studio.open(crate::Tab::Knx);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                studio.document(ui);
                studio.instances[0].runtime.status_badge(ui);
            });
        });
        // Not connected: nothing to ask.
        assert!(!crate::runtime::RuntimePanel::default().refresh_status());
    }
}
