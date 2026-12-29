//! The EV charging template (`templates/15-ev-charging`, Studio 0.999.339): spot prices for today
//! and tomorrow from a data source with the date in its address, the Energy Prices library's
//! FB_PRICE_SERIES and FB_PRICE_OPTIMIZER, and the OCPP central system on the PLC giving the
//! charger its current limit. The project file is built here from `src/Main.st`, and a test keeps
//! the two in step: run with `PROCERION_WRITE_TEMPLATES=1` to write it again after a change.
use super::*;
use plc_studio::visu_design::{
    ButtonAlignment, Canvas, DataRow, Design, Input, InputOption, Kind, PanelAction, ParameterKind,
    Preset, RailLayout, Severity, Style, Target, Widget,
};

const FOLDER: &str = "../../templates/15-ev-charging";
const PROJECT: &str = "EvCharging.procerion";
/// The instance the task calls.
const I: &str = "MainInstance";
const MAIN: &str = include_str!("../../../templates/15-ev-charging/src/Main.st");
/// The address of the prices: today's and tomorrow's (Days 2), per price area.
pub(crate) const PRICES_URL: &str =
    "https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json";
/// Norway's time zone (Central European time with summer time).
const ZONE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";
/// The charger's id: the last part of the address it connects to.
pub(crate) const CHARGE_POINT: &str = "CP1";

fn path(member: &str) -> String {
    format!("{I}.{member}")
}

pub(crate) fn studio() -> Studio {
    let mut studio = Studio::new();
    studio.runtimes = RuntimeCatalog::discover(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
    );
    let entry = studio
        .runtimes
        .models()
        .into_iter()
        .find(|entry| {
            entry.package.id == "org.procerion.runtime" && entry.model.id == "procerion-runtime"
        })
        .unwrap();
    studio
        .add_instance(add_device::DeviceSelection {
            name: "Charging".into(),
            entry,
        })
        .unwrap();
    let owner = studio.instances[0].id;
    studio.select_device(Some(owner));
    studio.source = MAIN.replace("\r\n", "\n");
    studio.local_main.clear();
    // The Energy Prices library from the library catalogue, kept in the project file.
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let package = crate::library_view::catalogue_package(
        &base,
        "org.procerion.library.energy.prices",
        "0.1.0",
    )
    .unwrap();
    studio.active_device = Some(owner);
    studio
        .add_library_with_requirements(&package, &base)
        .unwrap();
    let device = &mut studio.instances[0];
    device.runtime.task.name = "ChargeTask".into();
    device.runtime.task.interval_ms = 100;
    device.runtime.task.set_calls(vec![task::Call {
        program: "@main".into(),
        instance: I.into(),
    }]);
    device.runtime.data_sources = Some(data_sources());
    device.runtime.extensions = vec![ocpp()];
    device.runtime.alarms = Some(alarms());
    device.runtime.scope.traces = traces();
    let mut info = project_info::Information::new("EV charging".into());
    // A fixed id here; a project made from the template gets its own.
    info.id = "prj-00000000000000000000000000e7c4a6".into();
    info.description = "Charges an electric car in the cheapest hours before it must be ready: spot prices \
                        for today and tomorrow from the internet, a plan for the energy still missing, and \
                        the charger's current limit over OCPP."
        .into();
    info.visualizations.push(visualizations::Visualization {
        id: "charging".into(),
        name: "Charging".into(),
        instances: Vec::new(),
        design: design(),
    });
    studio.project_info = Some(info);
    studio.select_device(Some(owner));
    studio.sync_hmi_alarm_rows();
    studio
}

/// The prices: today and tomorrow, once an hour, into the series `Prices`.
pub(crate) fn data_sources() -> crate::data_sources::Settings {
    let mut source = crate::data_sources::Source::new("Prices");
    source.url = PRICES_URL.into();
    source.interval_s = 3600;
    source.days = 2;
    source.time_zone = ZONE.into();
    source.values = crate::data_sources::price_series_values(
        &path("Prices"),
        "",
        "/time_start",
        "/time_end",
        "/NOK_per_kWh",
    );
    crate::data_sources::Settings {
        program: String::new(),
        sources: vec![source],
        brokers: Vec::new(),
    }
}

/// The OCPP central system with one charger, `CP1`, on the program's `Ev1_…` variables (the
/// standard names of the OCPP setup tool).
pub(crate) fn ocpp() -> crate::extension_setup::Use {
    let roles = [
        ("limit", "LimitA", "REAL"),
        ("start", "Start", "BOOL"),
        ("stop", "Stop", "BOOL"),
        ("online", "Online", "BOOL"),
        ("status", "Status", "INT"),
        ("plugged", "CarConnected", "BOOL"),
        ("charging", "Charging", "BOOL"),
        ("power", "PowerKW", "REAL"),
        ("energy", "MeterKWh", "LREAL"),
        ("session", "SessionKWh", "REAL"),
        ("current", "CurrentA", "REAL"),
        ("voltage", "VoltageV", "REAL"),
        ("transaction", "Transaction", "DINT"),
        ("tag", "IdTag", "STRING"),
        ("error", "Error", "STRING"),
        ("accepted", "LimitAccepted", "BOOL"),
    ];
    let points: serde_json::Map<String, serde_json::Value> = roles
        .iter()
        .map(|(role, name, kind)| {
            (
                (*role).to_owned(),
                serde_json::json!({"path": format!("Ev1_{name}"), "type": kind}),
            )
        })
        .collect();
    let setup = serde_json::json!({
        "format": 1,
        "port": 8887,
        "heartbeat_s": 300,
        "meter_interval_s": 10,
        "aligned_s": 60,
        "interval_ms": 500,
        "charge_points": [{
            "id": CHARGE_POINT,
            "name": "Charger 1",
            "connector": 1,
            "points": points,
        }],
    });
    crate::extension_setup::Use {
        id: "org.procerion.ocpp".into(),
        program: String::new(),
        summary: format!("1 charger: {CHARGE_POINT}"),
        setup: serde_json::to_string(&setup).unwrap(),
        service: None,
    }
}

fn alarms() -> alarm_config::Settings {
    use alarm_config::{Alarm, Condition};
    let alarm =
        |name: &str, message: &str, nb: &str, severity, condition, variable: &str, delay_ms| {
            Alarm {
                name: name.into(),
                message: message.into(),
                severity,
                condition,
                variable: variable.into(),
                limit: String::new(),
                hysteresis: String::new(),
                delay_ms,
                acknowledge: true,
                messages: [("nb".to_owned(), nb.to_owned())].into(),
            }
        };
    alarm_config::Settings {
        program: String::new(),
        languages: vec!["nb".into()],
        alarms: vec![
            alarm(
                "NoPrices",
                "No electricity prices for this hour",
                "Ingen strømpriser for denne timen",
                Severity::Medium,
                Condition::On,
                "PricesMissing",
                600_000,
            ),
            alarm(
                "ChargerOffline",
                "The charger is not connected to the PLC",
                "Laderen er ikke koblet til PLS-en",
                Severity::Medium,
                Condition::Off,
                "Ev1_Online",
                120_000,
            ),
            alarm(
                "PlanShort",
                "The cheap hours do not give the energy before the car must be ready",
                "De billige timene gir ikke nok energi før bilen skal være klar",
                Severity::Low,
                Condition::On,
                "PlanShort",
                60_000,
            ),
        ],
    }
}

fn traces() -> Vec<scope_trace::Trace> {
    use scope_trace::{Trace, TraceChannel};
    let channel = |member: &str, kind: &str| TraceChannel {
        path: path(member).to_uppercase(),
        kind: kind.into(),
        visible: true,
        math: None,
        limits: Default::default(),
        scale: None,
        smoothing: None,
        instrument: None,
        unit: String::new(),
    };
    vec![Trace {
        name: "Charging".into(),
        task: None,
        every: 10,
        buffer: 100_000,
        mode: "time".into(),
        channels: vec![
            channel("Ev1_PowerKW", "REAL"),
            channel("Ev1_LimitA", "REAL"),
            channel("PriceNow", "REAL"),
            channel("Charge", "BOOL"),
        ],
        trigger: None,
        view: None,
    }]
}

// ---- The HMI -------------------------------------------------------------------------------

const GREEN: &str = "#3ecf8e";
const CARD: &str = "#161f2a";
const EDGE: &str = "#2a3747";
const DEEP: &str = "#0e141b";

fn widget(kind: Kind, panel: &str, rect: [u32; 4]) -> Widget {
    let mut preset = Preset::builtin(kind);
    preset.title.clear();
    Widget {
        x: rect[0],
        y: rect[1],
        width: rect[2],
        height: rect[3],
        locked_aspect: None,
        layout_locked: false,
        hidden: false,
        panel: panel.into(),
        visible_when: String::new(),
        preset,
    }
}

fn style(background: &str, border: &str, text: &str) -> Option<Style> {
    Some(Style {
        background: background.into(),
        border: border.into(),
        border_width: Some(if border.is_empty() { 0 } else { 1 }),
        radius: Some(6),
        text: text.into(),
        ..Default::default()
    })
}

fn text(panel: &str, rect: [u32; 4], title: &str) -> Widget {
    let mut w = widget(Kind::Text, panel, rect);
    w.preset.title = title.into();
    w
}

fn numeric(
    panel: &str,
    rect: [u32; 4],
    title: &str,
    member: &str,
    unit: &str,
    decimals: Option<u8>,
    sample: &str,
) -> Widget {
    let mut w = widget(Kind::Numeric, panel, rect);
    w.preset.title = title.into();
    w.preset.binding = path(member);
    w.preset.unit = unit.into();
    w.preset.decimals = decimals;
    w.preset.sample = sample.into();
    w.preset.style = style(CARD, EDGE, "");
    w
}

fn status(panel: &str, rect: [u32; 4], member: &str, sample: &str) -> Widget {
    let mut w = widget(Kind::Status, panel, rect);
    w.preset.binding = path(member);
    w.preset.sample = sample.into();
    w.preset.style = style(CARD, EDGE, "");
    w
}

fn number(label: &str, member: &str, unit: &str, min: &str, max: &str) -> DataRow {
    DataRow {
        label: label.into(),
        binding: path(member),
        unit: unit.into(),
        kind: ParameterKind::Number,
        input: Some(Input {
            min: min.into(),
            max: max.into(),
            keypad: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn choice(label: &str, member: &str, options: &[(&str, &str)]) -> DataRow {
    DataRow {
        label: label.into(),
        binding: path(member),
        kind: ParameterKind::Number,
        input: Some(Input {
            options: options
                .iter()
                .map(|(value, label)| InputOption {
                    label: (*label).into(),
                    value: (*value).into(),
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn switch(label: &str, member: &str) -> DataRow {
    DataRow {
        label: label.into(),
        binding: path(member),
        kind: ParameterKind::Switch,
        ..Default::default()
    }
}

fn heading(label: &str) -> DataRow {
    DataRow {
        label: label.into(),
        kind: ParameterKind::Heading,
        ..Default::default()
    }
}

fn parameters(panel: &str, rect: [u32; 4], title: &str, rows: Vec<DataRow>) -> Widget {
    let mut w = widget(Kind::Parameters, panel, rect);
    w.preset.title = title.into();
    w.preset.rows = rows;
    w.preset.style = style(CARD, EDGE, "");
    w
}

fn page(key: &str) -> Widget {
    let mut w = widget(Kind::Panel, key, [180, 64, 1092, 648]);
    w.preset.style = style(DEEP, "", "");
    w
}

const MODES: [(&str, &str); 3] = [("0", "Off"), ("1", "Cheapest hours"), ("2", "Charge now")];

pub(crate) fn design() -> Design {
    let mut widgets = Vec::new();
    let mut header = widget(Kind::Rectangle, "", [0, 0, 1280, 56]);
    header.preset.style = style("#111821", "", "");
    widgets.push(header);
    widgets.push(text("", [12, 4, 330, 48], "Procerion EV charging"));
    let mut state = widget(Kind::Status, "", [356, 8, 420, 40]);
    state.preset.binding = path("StateText");
    state.preset.sample = "Waiting for a cheap hour".into();
    state.preset.style = style("#0d1d16", GREEN, GREEN);
    widgets.push(state);
    let mut pages = widget(Kind::ButtonRail, "", [0, 56, 170, 664]);
    pages.preset.rail_layout = RailLayout::Top;
    pages.preset.style = Some(Style {
        background: "#111821".into(),
        border_width: Some(0),
        radius: Some(0),
        button_background: "#111821".into(),
        ..Default::default()
    });
    pages.preset.actions = [
        ("Charging", "zap", "charging"),
        ("Settings", "settings", "settings"),
        ("Alarms", "bell", "alarms"),
    ]
    .iter()
    .map(|(label, icon, target)| PanelAction {
        label: (*label).into(),
        icon: Some((*icon).into()),
        target: (*target).into(),
        height: Some(52),
        alignment: ButtonAlignment::Top,
        ..Default::default()
    })
    .collect();
    widgets.push(pages);

    // Charging.
    let p = "charging";
    widgets.push(page(p));
    widgets.push(numeric(
        p,
        [192, 80, 260, 110],
        "Price now",
        "PriceNow",
        "NOK/kWh",
        Some(2),
        "1.42",
    ));
    widgets.push(numeric(
        p,
        [464, 80, 260, 110],
        "Power",
        "Ev1_PowerKW",
        "kW",
        Some(1),
        "7.3",
    ));
    widgets.push(numeric(
        p,
        [736, 80, 260, 110],
        "This session",
        "Ev1_SessionKWh",
        "kWh",
        Some(1),
        "8.4",
    ));
    widgets.push(numeric(
        p,
        [1008, 80, 250, 110],
        "Still missing",
        "Remaining",
        "kWh",
        Some(1),
        "11.6",
    ));
    widgets.push(numeric(
        p,
        [192, 202, 260, 110],
        "Next cheap hour",
        "NextStartText",
        "",
        None,
        "02:00",
    ));
    widgets.push(numeric(
        p,
        [464, 202, 260, 110],
        "Ready at",
        "ReadyText",
        "",
        None,
        "07:00",
    ));
    widgets.push(numeric(
        p,
        [736, 202, 260, 110],
        "Planned hours",
        "PlannedHours",
        "h",
        Some(0),
        "3",
    ));
    widgets.push(numeric(
        p,
        [1008, 202, 250, 110],
        "Planned cost",
        "PlannedCost",
        "NOK",
        Some(2),
        "12.35",
    ));
    widgets.push(status(p, [192, 324, 532, 54], "Ev1_Error", "NoError"));
    let mut lamps = widget(Kind::StatusList, p, [736, 324, 522, 54]);
    lamps.preset.rows = vec![
        DataRow {
            label: "Charger connected".into(),
            binding: path("Ev1_Online"),
            severity: Severity::Info,
            ..Default::default()
        },
        DataRow {
            label: "Car plugged in".into(),
            binding: path("Ev1_CarConnected"),
            severity: Severity::Info,
            ..Default::default()
        },
    ];
    lamps.preset.style = style(CARD, EDGE, "");
    widgets.push(lamps);
    widgets.push(parameters(
        p,
        [192, 390, 532, 310],
        "Charging",
        vec![
            choice("Mode", "Mode", &MODES),
            number("Energy to add", "EnergyNeeded", "kWh", "0", "200"),
            number("Ready at (hour)", "ReadyHour", "h", "0", "23"),
        ],
    ));
    let mut list = widget(Kind::AlarmList, p, [736, 390, 522, 310]);
    list.preset.title = "Alarms".into();
    list.preset.plc_alarms = true;
    list.preset.style = style(CARD, EDGE, "");
    widgets.push(list);

    // Settings.
    let p = "settings";
    widgets.push(page(p));
    widgets.push(parameters(
        p,
        [192, 80, 532, 620],
        "Charger",
        vec![
            heading("Charger"),
            number("Current when charging", "MaxCurrentA", "A", "6", "32"),
            choice("Phases", "Phases", &[("1", "1"), ("3", "3")]),
            heading("Prices"),
            number("Never above", "MaxPrice", "NOK/kWh", "-10", "100"),
            number("Always at or below", "ChargeBelow", "NOK/kWh", "-10", "100"),
            switch("Charge when there are no prices", "ChargeWithoutPrices"),
        ],
    ));
    widgets.push(text(
        p,
        [736, 80, 522, 40],
        "Price area (NO1 … NO5): PriceArea in Main.",
    ));
    widgets.push(text(
        p,
        [736, 124, 522, 40],
        "The charger connects to ws://<PLC>:8887/CP1.",
    ));

    // Alarms.
    let p = "alarms";
    widgets.push(page(p));
    let mut list = widget(Kind::AlarmList, p, [192, 80, 1066, 620]);
    list.preset.title = "Alarms".into();
    list.preset.plc_alarms = true;
    list.preset.style = style(CARD, EDGE, "");
    widgets.push(list);

    Design {
        target: Target::Web,
        canvas: Canvas::Wide,
        start_panel: "charging".into(),
        decimal_comma: false,
        widgets,
        palette: Vec::new(),
        login: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER)
    }

    /// The template's project file is what its sources make; with
    /// `PROCERION_WRITE_TEMPLATES=1` it is written again.
    #[test]
    fn the_template_project_is_in_step_with_its_sources() {
        let studio = studio();
        let text = studio.project_text().unwrap();
        let file = folder().join(PROJECT);
        if std::env::var_os("PROCERION_WRITE_TEMPLATES").is_some() {
            std::fs::write(&file, &text).unwrap();
        }
        let saved = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(saved == text, "templates/15-ev-charging/{PROJECT} is not in step with its sources: run the test with PROCERION_WRITE_TEMPLATES=1");
    }

    #[test]
    fn the_design_the_alarms_and_the_data_source_are_valid() {
        let studio = studio();
        let info = studio.project_info.as_ref().unwrap();
        info.validate().unwrap();
        let design = &info.visualizations[0].design;
        design.validate().unwrap();
        assert!(design.missing_panel_targets().next().is_none());
        let runtime = &studio.instances[0].runtime;
        let alarms = runtime.alarms.as_ref().unwrap();
        assert!(alarms.problems().is_empty(), "{:?}", alarms.problems());
        let sources = runtime.data_sources.as_ref().unwrap();
        assert!(sources.problems().is_empty(), "{:?}", sources.problems());
        let setup = sources.draft(I);
        setup.check().unwrap();
        assert_eq!(
            setup.http[0].url,
            "https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{MainInstance.PriceArea}.json"
        );
        assert_eq!(
            setup.http[0].values[0].path,
            "MainInstance.Prices.StartTime"
        );
        // The OCPP setup is the tool's own format.
        let ocpp = &runtime.extensions[0];
        let value = ocpp.setup_value();
        assert_eq!(
            value["charge_points"][0]["points"]["limit"]["path"],
            "Ev1_LimitA"
        );
        assert_eq!(
            value["charge_points"][0]["points"]
                .as_object()
                .unwrap()
                .len(),
            16
        );
    }

    /// Opened from the template: a new project with the library, the data source, the OCPP
    /// setup, and Main that builds with the alarms in it.
    #[test]
    fn a_project_made_from_the_template_is_new_and_unsaved() {
        let template = project_templates::Template::load(&folder().join("template.toml")).unwrap();
        let mut studio = studio();
        let prepared = template
            .prepare(
                &project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.pending_new = true;
        studio.pending_template = Some(prepared);
        studio.finish_project_change();
        assert!(studio.project_path.is_none(), "{}", studio.project_message);
        assert!(studio.has_unsaved_changes());
        let info = studio.project_info.as_ref().unwrap();
        assert_ne!(info.id, "prj-00000000000000000000000000e7c4a6");
        let names: Vec<_> = studio.objects.iter().map(|o| o.name.as_str()).collect();
        assert!(
            names.contains(&"FB_PRICE_SERIES") && names.contains(&"FB_PRICE_OPTIMIZER"),
            "{names:?}"
        );
        let runtime = &studio.instances[0].runtime;
        assert_eq!(runtime.data_sources.as_ref().unwrap().sources[0].days, 2);
        assert_eq!(runtime.extensions[0].id, "org.procerion.ocpp");
        let built = studio.configured_build_source().unwrap();
        assert!(
            built.contains("Alarm_NoPrices_Active"),
            "the alarms are built into Main"
        );
        assert!(
            built.contains("Data_Prices_Status"),
            "the data source's variables too"
        );
    }

    /// Main on the Procerion runtime with a price series of two days put in by the test: the
    /// three cheapest night hours before 07:00 are planned, the limit is 0 A outside them and
    /// MaxCurrentA in them, and without a car the charger is left alone.
    /// `cargo test template_ev_charging -- --ignored` with PROCERION_COMPILER and PROCERION_ZIG.
    #[test]
    #[ignore]
    fn the_cheapest_hours_are_charged_on_the_procerion_runtime() {
        let mut studio = studio();
        // 2026-12-22 00:00 in Norway = 2026-12-21 23:00 UTC; prices high, but 02–05 cheap.
        let midnight: i64 = 1_797_894_000;
        let mut fill = String::from("IF NOT TestFilled THEN\n");
        for hour in 0..48 {
            let price = match hour % 24 {
                2..=4 => 0.5,
                h if h >= 17 => 2.0,
                _ => 1.5,
            };
            let i = hour + 1;
            let start = midnight + hour * 3600;
            fill.push_str(&format!(
                "Prices.StartTime[{i}] := {start}; Prices.EndTime[{i}] := {}; Prices.Price[{i}] := {price:.1};\n",
                start + 3600
            ));
        }
        fill.push_str("Prices.Count := 48; TestFilled := TRUE;\nEND_IF;\n");
        // 01:30 and 02:30 Norwegian time on the first day, 7.4 kW and 15 kWh: 02–05.
        let source = |now: i64| {
            MAIN.replace("\r\n", "\n")
                .replace(
                    "EnergyNeeded : REAL := 20.0;",
                    "EnergyNeeded : REAL := 15.0;",
                )
                .replace(
                    "    StartAsked : BOOL;",
                    "    StartAsked : BOOL;\n    TestFilled : BOOL;",
                )
                .replace(
                    "Now := UTC_SECONDS();",
                    &format!(
                        "Now := {now};\nEv1_Online := TRUE;\nEv1_CarConnected := TRUE;\n{fill}"
                    ),
                )
        };
        for (now, charging) in [(midnight + 5400, false), (midnight + 9000, true)] {
            studio.source = source(now);
            let built = studio.configured_build_source().unwrap();
            let read = [
                "Ev1_LimitA",
                "Plan.PlannedPeriods",
                "Deadline",
                "LocalOffset",
                "StateText",
                "Charge",
                "NextStartText",
            ]
            .iter()
            .map(|m| path(m).to_uppercase())
            .collect::<Vec<_>>()
            .join(",");
            let values = crate::sfc::tests::run_native(&built, 20, &read);
            let get = |m: &str| values[path(m).to_uppercase()].clone();
            let bytes = |m: &str| -> Vec<u8> {
                get(m)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| b.as_u64().unwrap() as u8)
                    .collect()
            };
            let text = |m: &str| {
                let b = bytes(m);
                String::from_utf8(b[1..=b[0] as usize].to_vec()).unwrap()
            };
            let real = |m: &str| f32::from_le_bytes(bytes(m)[..4].try_into().unwrap());
            assert_eq!(get("LocalOffset"), 3600, "{values}");
            assert_eq!(get("Deadline"), midnight + 7 * 3600, "{values}");
            assert_eq!(get("Plan.PlannedPeriods"), 3, "{values}");
            // The plan starts at 02:00; while it charges, the next start is now.
            assert_eq!(
                text("NextStartText"),
                if charging { "02:30" } else { "02:00" },
                "{values}"
            );
            assert_eq!(get("Charge"), charging, "{values}");
            let state = if charging {
                "Charging in a cheap hour"
            } else {
                "Waiting for a cheap hour"
            };
            assert_eq!(text("StateText"), state, "{values}");
            assert_eq!(
                real("Ev1_LimitA"),
                if charging { 32.0 } else { 0.0 },
                "{values}"
            );
        }
    }
}
