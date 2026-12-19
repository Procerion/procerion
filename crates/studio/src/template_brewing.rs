//! The brewing template (`templates/11-brewing`, Studio 0.999.207): its project file is built
//! here from the ST sources next to it, with the task, the alarm configuration, recipes,
//! traces and the HMI, and a test keeps the two in step. Run with
//! `PROCERION_WRITE_TEMPLATES=1` to write the project file again after a change.
use super::*;
use plc_studio::visu_design::{
    ButtonAlignment, Canvas, Command, CommandKind, DataRow, Design, Input, Kind, PanelAction,
    ParameterKind, Preset, RailLayout, Severity, Style, Target, Widget,
};

const FOLDER: &str = "../../templates/11-brewing";
const PROJECT: &str = "Brewing.procerion";
/// The instance the task calls, as the HMI and the recipes name it.
const I: &str = "MainInstance";

/// (name, kind, return type, source) in the order of the project tree.
const SOURCES: [(&str, objects::Kind, &str, &str); 6] = [
    (
        "FB_Brewday",
        objects::Kind::FunctionBlock,
        "",
        include_str!("../../../templates/11-brewing/src/FB_Brewday.st"),
    ),
    (
        "FB_Fermentation",
        objects::Kind::FunctionBlock,
        "",
        include_str!("../../../templates/11-brewing/src/FB_Fermentation.st"),
    ),
    (
        "FB_TempControl",
        objects::Kind::FunctionBlock,
        "",
        include_str!("../../../templates/11-brewing/src/FB_TempControl.st"),
    ),
    (
        "FB_BrewPlantSim",
        objects::Kind::FunctionBlock,
        "",
        include_str!("../../../templates/11-brewing/src/FB_BrewPlantSim.st"),
    ),
    (
        "FC_Clock",
        objects::Kind::Function,
        "STRING[12]",
        include_str!("../../../templates/11-brewing/src/FC_Clock.st"),
    ),
    (
        "FC_Temp",
        objects::Kind::Function,
        "STRING[16]",
        include_str!("../../../templates/11-brewing/src/FC_Temp.st"),
    ),
];
const MAIN: &str = include_str!("../../../templates/11-brewing/src/Main.st");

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
            name: "Brewery".into(),
            entry,
        })
        .unwrap();
    let owner = studio.instances[0].id;
    for (name, kind, returns, source) in SOURCES {
        let mut object = objects::Object::new(
            Some(owner),
            name.into(),
            kind,
            objects::Language::St,
            if returns.is_empty() { "BOOL" } else { returns },
        );
        object.source = source.replace("\r\n", "\n");
        studio.objects.push(object);
    }
    // The device's Main is the one in the editor.
    studio.select_device(Some(owner));
    studio.source = MAIN.replace("\r\n", "\n");
    studio.local_main.clear();
    let device = &mut studio.instances[0];
    device.runtime.task.name = "BrewTask".into();
    device.runtime.task.interval_ms = 100;
    device.runtime.task.set_calls(vec![task::Call {
        program: "@main".into(),
        instance: I.into(),
    }]);
    device.runtime.alarms = Some(alarms());
    device.runtime.recipes = recipes();
    device.runtime.scope.traces = traces();
    let mut info = project_info::Information::new("Home brewery".into());
    // A fixed id here; a project made from the template gets its own.
    info.id = "prj-0000000000000000000000000000b4e7".into();
    info.description = "Brew day and fermentation for a home brewery: mash tun, boil kettle, pump, chiller and \
                        fermenter, with a model of the brewery so it runs with Simulate and no hardware."
        .into();
    info.visualizations.push(visualizations::Visualization {
        id: "brewery".into(),
        name: "Brewery".into(),
        instances: Vec::new(),
        design: design(),
    });
    studio.project_info = Some(info);
    studio.select_device(Some(owner));
    studio.sync_hmi_alarm_rows();
    studio
}

fn alarms() -> alarm_config::Settings {
    use alarm_config::{Alarm, Condition};
    let alarm = |name: &str,
                 message: &str,
                 nb: &str,
                 severity,
                 condition,
                 variable: &str,
                 limit: &str,
                 delay_ms,
                 acknowledge| Alarm {
        name: name.into(),
        message: message.into(),
        severity,
        condition,
        variable: variable.into(),
        limit: limit.into(),
        hysteresis: if limit.is_empty() {
            String::new()
        } else {
            "2".into()
        },
        delay_ms,
        acknowledge,
        messages: [("nb".to_owned(), nb.to_owned())].into(),
    };
    alarm_config::Settings {
        program: String::new(),
        languages: vec!["nb".into()],
        alarms: vec![
            alarm("MashOverTemp", "Mash tun above 82 °C", "Mesketank over 82 °C", Severity::High, Condition::Above, "MashTemp", "82", 0, true),
            alarm(
                "KettleDry",
                "Kettle heater on with less than 5 litres",
                "Kokekjelen varmer med under 5 liter",
                Severity::High,
                Condition::Expression,
                "Brewday.KettleHeater AND Simulation AND KettleVolume < 5.0",
                "",
                2000,
                true,
            ),
            alarm(
                "SensorFault",
                "Temperature sensor out of range",
                "Temperaturføler utenfor område",
                Severity::High,
                Condition::Expression,
                "MashTemp < -20.0 OR MashTemp > 130.0 OR KettleTemp < -20.0 OR KettleTemp > 130.0 OR FermenterTemp < -20.0 OR FermenterTemp > 60.0",
                "",
                5000,
                true,
            ),
            alarm(
                "FermenterDeviation",
                "Fermenter more than 1.5 °C from its setpoint",
                "Gjæringstanken over 1,5 °C fra settpunktet",
                Severity::Medium,
                Condition::Expression,
                "Fermentation.Phase >= 2 AND ABS(FermenterTemp - Fermentation.Setpoint) > 1.5",
                "",
                60000,
                true,
            ),
            alarm("HopAddition", "Add the hop addition", "Tilsett humle", Severity::Low, Condition::On, "Brewday.HopAlert", "", 0, false),
            alarm("OperatorWait", "The brew day waits for the operator", "Bryggedagen venter på operatøren", Severity::Info, Condition::On, "Brewday.Waiting", "", 0, false),
        ],
    }
}

fn recipes() -> Vec<recipes::Definition> {
    // (member, type, comment, dry stout, porter, pale ale, pilsner)
    let rows: [(&str, &str, &str, [&str; 4]); 18] = [
        (
            "Brewday.StrikeTemp",
            "REAL",
            "°C",
            ["71.0", "72.0", "73.0", "57.0"],
        ),
        (
            "Brewday.Rest1Temp",
            "REAL",
            "°C",
            ["66.0", "67.0", "65.0", "52.0"],
        ),
        (
            "Brewday.Rest1Time",
            "TIME",
            "",
            ["T#60m", "T#60m", "T#60m", "T#15m"],
        ),
        (
            "Brewday.Rest2Temp",
            "REAL",
            "°C",
            ["0.0", "0.0", "72.0", "63.0"],
        ),
        (
            "Brewday.Rest2Time",
            "TIME",
            "",
            ["T#0s", "T#0s", "T#10m", "T#40m"],
        ),
        (
            "Brewday.Rest3Temp",
            "REAL",
            "°C",
            ["0.0", "0.0", "0.0", "72.0"],
        ),
        (
            "Brewday.Rest3Time",
            "TIME",
            "",
            ["T#0s", "T#0s", "T#0s", "T#20m"],
        ),
        (
            "Brewday.MashOutTemp",
            "REAL",
            "°C",
            ["76.0", "76.0", "77.0", "78.0"],
        ),
        (
            "Brewday.BoilTime",
            "TIME",
            "",
            ["T#60m", "T#60m", "T#60m", "T#90m"],
        ),
        (
            "Brewday.Hop1At",
            "TIME",
            "before the end",
            ["T#60m", "T#60m", "T#60m", "T#60m"],
        ),
        (
            "Brewday.Hop2At",
            "TIME",
            "before the end",
            ["T#0s", "T#15m", "T#15m", "T#30m"],
        ),
        (
            "Brewday.Hop3At",
            "TIME",
            "before the end",
            ["T#0s", "T#0s", "T#5m", "T#10m"],
        ),
        (
            "Brewday.ChillTemp",
            "REAL",
            "°C",
            ["20.0", "19.0", "19.0", "10.0"],
        ),
        (
            "Fermentation.ActiveTemp",
            "REAL",
            "°C",
            ["18.0", "18.0", "19.0", "10.0"],
        ),
        (
            "Fermentation.ActiveDays",
            "REAL",
            "days",
            ["7.0", "7.0", "6.0", "10.0"],
        ),
        (
            "Fermentation.RestTemp",
            "REAL",
            "°C",
            ["21.0", "20.0", "21.0", "16.0"],
        ),
        (
            "Fermentation.CrashTemp",
            "REAL",
            "°C",
            ["2.0", "2.0", "3.0", "1.0"],
        ),
        (
            "BatchName",
            "STRING",
            "",
            ["'Dry Stout'", "'Porter'", "'Pale Ale'", "'Pilsner'"],
        ),
    ];
    let names = ["Dry Stout", "Porter", "Pale Ale", "Pilsner"];
    vec![recipes::Definition {
        name: "Beer recipes".into(),
        on_plc: false,
        program: String::new(),
        variables: rows
            .iter()
            .map(|(member, kind, comment, _)| recipes::Variable {
                path: path(member),
                kind: (*kind).into(),
                comment: (*comment).into(),
            })
            .collect(),
        recipes: names
            .iter()
            .enumerate()
            .map(|(n, name)| recipes::Recipe {
                name: (*name).into(),
                values: rows.iter().map(|row| row.3[n].to_owned()).collect(),
            })
            .collect(),
    }]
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
    };
    let trace = |name: &str, channels| Trace {
        name: name.into(),
        task: None,
        every: 1,
        buffer: 100_000,
        mode: "time".into(),
        channels,
        trigger: None,
        view: None,
    };
    vec![
        trace(
            "Mash temperature",
            vec![
                channel("MashTemp", "REAL"),
                channel("Brewday.MashSetpoint", "REAL"),
                channel("Brewday.MashPower", "REAL"),
                channel("Brewday.MashHeater", "BOOL"),
            ],
        ),
        trace(
            "Fermenter",
            vec![
                channel("FermenterTemp", "REAL"),
                channel("Fermentation.Setpoint", "REAL"),
                channel("Fermentation.Cooling", "BOOL"),
                channel("Fermentation.Heating", "BOOL"),
            ],
        ),
    ]
}

// ---- The HMI -------------------------------------------------------------------------------

const ORANGE: &str = "#f7941d";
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

fn card(panel: &str, rect: [u32; 4]) -> Widget {
    let mut w = widget(Kind::Rectangle, panel, rect);
    w.preset.style = style(CARD, EDGE, "");
    w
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
    sample: &str,
) -> Widget {
    let mut w = widget(Kind::Numeric, panel, rect);
    w.preset.title = title.into();
    w.preset.binding = path(member);
    w.preset.unit = unit.into();
    // Temperatures with one decimal, the gravity with three.
    w.preset.decimals = match unit {
        "°C" => Some(1),
        "SG" => Some(3),
        _ => None,
    };
    w.preset.sample = sample.into();
    w.preset.style = style(CARD, EDGE, "");
    w
}

fn button(
    panel: &str,
    rect: [u32; 4],
    label: &str,
    icon: &str,
    member: &str,
    confirm: bool,
) -> Widget {
    let mut w = widget(Kind::Button, panel, rect);
    w.preset.actions = vec![PanelAction {
        label: label.into(),
        icon: (!icon.is_empty()).then(|| icon.into()),
        command: Some(Command {
            path: path(member),
            kind: CommandKind::Set,
            value: String::new(),
            confirm,
            level: None,
        }),
        ..Default::default()
    }];
    w.preset.style = Some(Style {
        button_background: "#223041".into(),
        radius: Some(6),
        ..Default::default()
    });
    w
}

/// A box that turns orange while `when` is on, with its label: a step of the brew day or a
/// phase of the fermentation.
fn phase(panel: &str, rect: [u32; 4], label: &str, when: &str, done: Option<&str>) -> Vec<Widget> {
    let mut base = card(panel, rect);
    base.preset.style = style(CARD, EDGE, "");
    let mut lit = widget(Kind::Rectangle, panel, rect);
    lit.preset.style = style(ORANGE, ORANGE, "");
    lit.visible_when = path(when);
    let mut title = text(panel, rect, label);
    title.preset.style = style("", "", "#ffffff");
    let mut parts = vec![base, lit, title];
    if let Some(done) = done {
        let mut tick = text(
            panel,
            [rect[0] + rect[2] - 70, rect[1] + rect[3] - 40, 64, 36],
            "Done",
        );
        tick.preset.style = style("", "", "#5fd38d");
        tick.visible_when = path(done);
        parts.push(tick);
    }
    parts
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

fn time(label: &str, member: &str, max: &str) -> DataRow {
    DataRow {
        label: label.into(),
        binding: path(member),
        kind: ParameterKind::Time,
        input: Some(Input {
            min: "0s".into(),
            max: max.into(),
            time: true,
            ..Default::default()
        }),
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

pub(crate) fn design() -> Design {
    let mut widgets = Vec::new();
    // The frame every page shares: the header and the pages on the left.
    let mut header = widget(Kind::Rectangle, "", [0, 0, 1280, 56]);
    header.preset.style = style("#111821", "", "");
    widgets.push(header);
    widgets.push(text("", [12, 4, 330, 48], "Procerion Brewery"));
    let mut state = widget(Kind::Status, "", [356, 8, 300, 40]);
    state.preset.binding = path("Brewday.StepName");
    state.preset.sample = "Mash rest 1".into();
    state.preset.style = style("#1d1408", ORANGE, ORANGE);
    widgets.push(state);
    let mut batch = widget(Kind::Status, "", [980, 8, 290, 40]);
    batch.preset.binding = path("BatchName");
    batch.preset.sample = "Dry Stout".into();
    batch.preset.style = style("", "", "#c9d4df");
    widgets.push(batch);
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
        ("Brew day", "flame", "brewday"),
        ("Fermentation", "thermometer", "fermentation"),
        ("Recipe", "book-open", "recipe"),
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

    // Brew day.
    let p = "brewday";
    widgets.push(page(p));
    for (n, (label, when)) in [
        ("Mash", "Brewday.PhaseMash"),
        ("Lauter", "Brewday.PhaseLauter"),
        ("Boil", "Brewday.PhaseBoil"),
        ("Chill", "Brewday.PhaseChill"),
    ]
    .iter()
    .enumerate()
    {
        widgets.extend(phase(
            p,
            [192, 80 + n as u32 * 68, 160, 56],
            label,
            when,
            None,
        ));
    }
    let mut process = card(p, [364, 80, 540, 440]);
    process.preset.style = style("#0b1016", EDGE, "");
    widgets.push(process);
    let mut mash = widget(Kind::Tank, p, [402, 112, 150, 230]);
    mash.preset.title = "Mash tun".into();
    mash.preset.binding = path("MashLevel");
    mash.preset.sample = "80%".into();
    widgets.push(mash);
    let mut kettle = widget(Kind::Tank, p, [714, 112, 150, 230]);
    kettle.preset.title = "Boil kettle".into();
    kettle.preset.binding = path("KettleLevel");
    kettle.preset.sample = "10%".into();
    widgets.push(kettle);
    let mut pump = widget(Kind::Pump, p, [603, 362, 60, 60]);
    pump.preset.binding = path("Brewday.Pump");
    pump.preset.sample = "On".into();
    widgets.push(pump);
    let mut run_off = widget(Kind::Pipe, p, [466, 330, 330, 72]);
    run_off.preset.binding = path("Brewday.Pump");
    run_off.preset.points = vec![[11, 0], [11, 62], [148, 62]];
    widgets.push(run_off);
    let mut to_kettle = widget(Kind::Pipe, p, [652, 330, 140, 72]);
    to_kettle.preset.binding = path("Brewday.Pump");
    to_kettle.preset.points = vec![[0, 62], [128, 62], [128, 0]];
    widgets.push(to_kettle);
    let mut chiller = widget(Kind::Valve, p, [826, 350, 46, 46]);
    chiller.preset.title = String::new();
    chiller.preset.binding = path("Brewday.ChillValve");
    chiller.preset.sample = "Off".into();
    widgets.push(chiller);
    widgets.push(text(p, [812, 394, 80, 26], "Chiller"));
    widgets.push(numeric(
        p,
        [384, 420, 186, 88],
        "Mash",
        "MashTemp",
        "°C",
        "66.4",
    ));
    widgets.push(numeric(
        p,
        [696, 420, 186, 88],
        "Kettle",
        "KettleTemp",
        "°C",
        "18.2",
    ));
    let mut message = widget(Kind::Status, p, [364, 530, 540, 54]);
    message.preset.binding = path("Brewday.Message");
    message.preset.sample = "Mash rest".into();
    message.preset.style = style(CARD, EDGE, "");
    widgets.push(message);
    widgets.push(numeric(
        p,
        [916, 80, 342, 100],
        "Temperature",
        "ActiveTemp",
        "°C",
        "66.4",
    ));
    widgets.push(numeric(
        p,
        [916, 188, 342, 100],
        "Step time",
        "Brewday.StepClock",
        "",
        "00:42:18",
    ));
    widgets.push(numeric(
        p,
        [916, 296, 342, 100],
        "Remaining",
        "Brewday.RemainingClock",
        "",
        "00:17:42",
    ));
    widgets.push(button(
        p,
        [916, 408, 108, 60],
        "Start",
        "play",
        "Brewday.Start",
        false,
    ));
    widgets.push(button(
        p,
        [1033, 408, 108, 60],
        "Hold",
        "pause",
        "Brewday.Hold",
        false,
    ));
    widgets.push(button(
        p,
        [1150, 408, 108, 60],
        "Abort",
        "square",
        "Brewday.Abort",
        true,
    ));
    let mut confirm = button(
        p,
        [916, 476, 342, 54],
        "Confirm",
        "check",
        "Brewday.Confirm",
        false,
    );
    confirm.preset.style = Some(Style {
        button_background: ORANGE.into(),
        button_text: "#1a1206".into(),
        radius: Some(6),
        ..Default::default()
    });
    confirm.visible_when = path("Brewday.Waiting");
    widgets.push(confirm);
    widgets.push(button(
        p,
        [916, 538, 342, 46],
        "Skip to the next step",
        "skip-forward",
        "Brewday.Next",
        true,
    ));
    let mut progress = widget(Kind::Progress, p, [192, 596, 700, 104]);
    progress.preset.title = "Step progress".into();
    progress.preset.binding = path("Brewday.Progress");
    progress.preset.sample = "56%".into();
    progress.preset.style = style(CARD, EDGE, "");
    widgets.push(progress);
    widgets.push(numeric(
        p,
        [904, 596, 354, 104],
        "Next",
        "Brewday.NextTarget",
        "",
        "Mash out 76.0 °C",
    ));

    // Fermentation.
    let p = "fermentation";
    widgets.push(page(p));
    let mut trend = widget(Kind::Trend, p, [192, 80, 700, 330]);
    trend.preset.title = "Fermenter temperature".into();
    trend.preset.binding = path("FermenterTemp");
    trend.preset.style = style(CARD, EDGE, "");
    widgets.push(trend);
    widgets.push(numeric(
        p,
        [904, 80, 172, 100],
        "Temperature",
        "FermenterTemp",
        "°C",
        "18.4",
    ));
    widgets.push(numeric(
        p,
        [1086, 80, 172, 100],
        "Setpoint",
        "Fermentation.Setpoint",
        "°C",
        "18.0",
    ));
    widgets.push(numeric(
        p,
        [904, 188, 172, 100],
        "Progress",
        "Fermentation.DayText",
        "",
        "Day 6 / 14",
    ));
    widgets.push(numeric(
        p,
        [1086, 188, 172, 100],
        "Gravity",
        "Gravity",
        "SG",
        "1.018",
    ));
    let mut phase_now = widget(Kind::Status, p, [904, 296, 354, 46]);
    phase_now.preset.binding = path("Fermentation.PhaseName");
    phase_now.preset.sample = "Active fermentation".into();
    phase_now.preset.style = style("#1d1408", ORANGE, ORANGE);
    widgets.push(phase_now);
    let mut outputs = widget(Kind::StatusList, p, [904, 350, 354, 60]);
    outputs.preset.rows = vec![
        DataRow {
            label: "Cooling".into(),
            binding: path("Fermentation.Cooling"),
            severity: Severity::Info,
            ..Default::default()
        },
        DataRow {
            label: "Heating".into(),
            binding: path("Fermentation.Heating"),
            severity: Severity::Medium,
            ..Default::default()
        },
    ];
    outputs.preset.style = style(CARD, EDGE, "");
    widgets.push(outputs);
    for (n, (label, when, done)) in [
        (
            "Pitch yeast",
            "Fermentation.PhasePitch",
            "Fermentation.PitchDone",
        ),
        (
            "Active fermentation",
            "Fermentation.PhaseActive",
            "Fermentation.ActiveDone",
        ),
        (
            "Diacetyl rest",
            "Fermentation.PhaseRest",
            "Fermentation.RestDone",
        ),
        (
            "Cold crash",
            "Fermentation.PhaseCrash",
            "Fermentation.CrashDone",
        ),
    ]
    .iter()
    .enumerate()
    {
        widgets.extend(phase(
            p,
            [192 + n as u32 * 268, 422, 260, 100],
            label,
            when,
            Some(done),
        ));
    }
    widgets.push(parameters(
        p,
        [192, 534, 520, 166],
        "Control",
        vec![
            DataRow {
                label: "Manual setpoint".into(),
                binding: path("Fermentation.Manual"),
                kind: ParameterKind::Switch,
                ..Default::default()
            },
            number(
                "Override setpoint",
                "Fermentation.ManualSetpoint",
                "°C",
                "0",
                "30",
            ),
            DataRow {
                label: "Start fermentation".into(),
                binding: path("Fermentation.Start"),
                unit: "Start".into(),
                kind: ParameterKind::Button,
                ..Default::default()
            },
            DataRow {
                label: "Stop fermentation".into(),
                binding: path("Fermentation.Stop"),
                unit: "Stop".into(),
                kind: ParameterKind::Button,
                ..Default::default()
            },
        ],
    ));
    let mut alarms = widget(Kind::AlarmList, p, [724, 534, 534, 166]);
    alarms.preset.title = "Alarms".into();
    alarms.preset.plc_alarms = true;
    alarms.preset.style = style(CARD, EDGE, "");
    widgets.push(alarms);

    // Recipe.
    let p = "recipe";
    widgets.push(page(p));
    widgets.push(parameters(
        p,
        [192, 80, 520, 620],
        "Brew day",
        vec![
            heading("Mash"),
            number("Strike water", "Brewday.StrikeTemp", "°C", "30", "90"),
            number("Rest 1", "Brewday.Rest1Temp", "°C", "0", "80"),
            time("Rest 1 time", "Brewday.Rest1Time", "3h"),
            number("Rest 2 (0 = none)", "Brewday.Rest2Temp", "°C", "0", "80"),
            time("Rest 2 time", "Brewday.Rest2Time", "3h"),
            number("Rest 3 (0 = none)", "Brewday.Rest3Temp", "°C", "0", "80"),
            time("Rest 3 time", "Brewday.Rest3Time", "3h"),
            number("Mash out", "Brewday.MashOutTemp", "°C", "60", "80"),
            heading("Boil"),
            time("Boil time", "Brewday.BoilTime", "3h"),
            time("Hop 1, before the end", "Brewday.Hop1At", "3h"),
            time("Hop 2, before the end", "Brewday.Hop2At", "3h"),
            time("Hop 3, before the end", "Brewday.Hop3At", "3h"),
            number("Chill to", "Brewday.ChillTemp", "°C", "0", "40"),
        ],
    ));
    widgets.push(parameters(
        p,
        [724, 80, 534, 380],
        "Fermentation",
        vec![
            number("Pitch at", "Fermentation.PitchTemp", "°C", "0", "30"),
            number("Active", "Fermentation.ActiveTemp", "°C", "0", "30"),
            number("Active days", "Fermentation.ActiveDays", "days", "0", "60"),
            number("Diacetyl rest", "Fermentation.RestTemp", "°C", "0", "30"),
            number("Rest days", "Fermentation.RestDays", "days", "0", "30"),
            number("Cold crash", "Fermentation.CrashTemp", "°C", "-2", "20"),
            number("Crash days", "Fermentation.CrashDays", "days", "0", "30"),
        ],
    ));
    widgets.push(parameters(
        p,
        [724, 472, 534, 228],
        "Simulation",
        vec![
            DataRow {
                label: "Simulated brewery".into(),
                binding: path("Simulation"),
                kind: ParameterKind::Switch,
                confirm: true,
                ..Default::default()
            },
            number("Brew day speed", "SimulationSpeed", "×", "1", "600"),
            number("Fermenter speed", "FermenterSpeed", "×", "1", "86400"),
        ],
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
        start_panel: "brewday".into(),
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
        assert!(saved == text, "templates/11-brewing/{PROJECT} is not in step with its sources: run the test with PROCERION_WRITE_TEMPLATES=1");
    }

    #[test]
    fn the_design_and_the_alarms_are_valid() {
        let studio = studio();
        let info = studio.project_info.as_ref().unwrap();
        info.validate().unwrap();
        let design = &info.visualizations[0].design;
        design.validate().unwrap();
        assert!(design.missing_panel_targets().next().is_none());
        let alarms = studio.instances[0].runtime.alarms.as_ref().unwrap();
        assert!(alarms.problems().is_empty(), "{:?}", alarms.problems());
        // The alarm lists show the alarm configuration.
        let rows = design
            .widgets
            .iter()
            .filter(|w| w.preset.kind == Kind::AlarmList)
            .map(|w| w.preset.rows.iter().filter(|r| r.plc).count())
            .collect::<Vec<_>>();
        assert_eq!(rows, vec![6, 6]);
        for definition in &studio.instances[0].runtime.recipes {
            for recipe in &definition.recipes {
                for (variable, value) in definition.variables.iter().zip(&recipe.values) {
                    assert!(
                        plc_studio::iec_text::parse(&variable.kind, value).is_ok(),
                        "{}: {value}",
                        variable.path
                    );
                }
            }
        }
    }

    /// Opened from the template: a new project with no path and an id of its own.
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
        assert_ne!(info.id, "prj-0000000000000000000000000000b4e7");
        assert_eq!(info.visualizations.len(), 1);
        assert_eq!(studio.objects.len(), SOURCES.len());
        assert_eq!(studio.instances[0].runtime.recipes.len(), 1);
        assert_eq!(studio.instances[0].runtime.scope.traces.len(), 2);
        let built = studio.configured_build_source().unwrap();
        assert!(
            built.contains("Alarm_MashOverTemp_Active"),
            "the alarms are built into Main"
        );
    }

    /// The project built and run on the Procerion runtime with its own simulation, a test
    /// operator confirming each step: every binding of the HMI, recipe and trace is a variable
    /// of the program, and the brew day goes through to the fermentation.
    /// `cargo test template_brewing -- --ignored` with PROCERION_COMPILER and PROCERION_VCVARS.
    #[test]
    #[ignore]
    fn the_brew_day_runs_on_the_procerion_runtime() {
        let mut studio = studio();
        studio.source = studio
            .source
            .replace("SimulationSpeed : REAL := 30.0;", "SimulationSpeed : REAL := 600.0;\n    TestStarted : BOOL;")
            .replace(
                "END_PROGRAM",
                "IF NOT TestStarted THEN Brewday.Start := TRUE; TestStarted := TRUE; END_IF;\nIF Brewday.Waiting THEN Brewday.Confirm := TRUE; END_IF;\nEND_PROGRAM",
            );
        let source = studio.configured_build_source().unwrap();
        let mut paths: Vec<String> = Vec::new();
        let design = studio.project_info.as_ref().unwrap().visualizations[0]
            .design
            .clone();
        paths.extend(plc_studio::hmi_gateway::bound_paths(&design));
        for widget in &design.widgets {
            paths.extend(
                widget
                    .preset
                    .actions
                    .iter()
                    .filter_map(|a| a.command.as_ref())
                    .map(|c| c.path.clone()),
            );
            if !widget.visible_when.is_empty() {
                paths.push(widget.visible_when.clone());
            }
        }
        for definition in &studio.instances[0].runtime.recipes {
            paths.extend(definition.variables.iter().map(|v| v.path.clone()));
        }
        for trace in &studio.instances[0].runtime.scope.traces {
            paths.extend(trace.channels.iter().map(|c| c.path.clone()));
        }
        paths.push(path("Brewday.Step"));
        paths.push(path("Fermentation.Phase"));
        paths.sort_by_key(|p| p.to_uppercase());
        paths.dedup_by_key(|p| p.to_uppercase());
        let read = paths
            .iter()
            .map(|p| p.to_uppercase())
            .collect::<Vec<_>>()
            .join(",");
        let values = crate::sfc::tests::run_native(&source, 1500, &read);
        for p in &paths {
            assert!(
                !values[p.to_uppercase()].is_null(),
                "{p} is not a variable of the program: {values}"
            );
        }
        assert_eq!(values[path("Brewday.Step").to_uppercase()], 12, "{values}");
        assert_eq!(
            values[path("Fermentation.Phase").to_uppercase()],
            2,
            "{values}"
        );
    }

    /// Pictures of the HMI's pages with sample values, as SVG in PROCERION_UI_PREVIEW.
    #[test]
    #[ignore]
    fn write_previews_of_the_hmi() {
        let Some(folder) = crate::ui_preview::folder() else {
            return;
        };
        let design = design();
        // Each widget's sample, then a brew in its first mash rest and a fermentation on day 6.
        let mut values = serde_json::Map::new();
        for widget in &design.widgets {
            if !widget.preset.binding.is_empty() && !widget.preset.sample.is_empty() {
                values.insert(
                    widget.preset.binding.clone(),
                    widget.preset.sample.clone().into(),
                );
            }
            for row in widget
                .preset
                .rows
                .iter()
                .filter(|r| !r.plc && !r.binding.is_empty())
            {
                values.insert(row.binding.clone(), serde_json::Value::from("Off"));
            }
        }
        let on = [
            "Brewday.PhaseMash",
            "Brewday.Pump",
            "Brewday.MashHeater",
            "Fermentation.PhaseActive",
            "Fermentation.PitchDone",
            "Fermentation.Cooling",
        ];
        let more = [
            ("Brewday.Waiting", "Off"),
            ("Brewday.StrikeTemp", "71.0"),
            ("Brewday.Rest1Temp", "66.0"),
            ("Brewday.Rest1Time", "T#1h"),
            ("Brewday.Rest2Temp", "0.0"),
            ("Brewday.Rest2Time", "T#0s"),
            ("Brewday.Rest3Temp", "0.0"),
            ("Brewday.Rest3Time", "T#0s"),
            ("Brewday.MashOutTemp", "76.0"),
            ("Brewday.BoilTime", "T#1h"),
            ("Brewday.Hop1At", "T#1h"),
            ("Brewday.Hop2At", "T#15m"),
            ("Brewday.Hop3At", "T#0s"),
            ("Brewday.ChillTemp", "20.0"),
            ("Fermentation.PitchTemp", "18.0"),
            ("Fermentation.ActiveTemp", "18.0"),
            ("Fermentation.ActiveDays", "7.0"),
            ("Fermentation.RestTemp", "21.0"),
            ("Fermentation.RestDays", "3.0"),
            ("Fermentation.CrashTemp", "2.0"),
            ("Fermentation.CrashDays", "4.0"),
            ("Fermentation.ManualSetpoint", "18.0"),
            ("Simulation", "On"),
            ("SimulationSpeed", "30.0"),
            ("FermenterSpeed", "1440.0"),
        ];
        for member in on {
            values.insert(path(member), "On".into());
        }
        for (member, value) in more {
            values.insert(path(member), value.into());
        }
        let history: Vec<f64> = (0..240)
            .map(|i| 18.0 + 4.0 * (-(i as f64) / 30.0).exp() + 0.08 * ((i as f64) / 3.0).sin())
            .collect();
        values.insert(path("FermenterTemp"), "18.1".into());
        let signals =
            plc_studio::visu_signals::parse_signals(values.into_iter().collect()).unwrap();
        // The fermenter's value and its curve, as the HMI keeps it.
        struct WithHistory<'a>(plc_studio::visu_signals::LiveSignals<'a>, Vec<f64>);
        impl plc_studio::visu_native::SignalSource for WithHistory<'_> {
            fn signal(&self, binding: &str) -> plc_studio::visu_native::WidgetSignal<'_> {
                self.0.signal(binding)
            }
            fn live(&self) -> bool {
                true
            }
            fn history(&self, binding: &str) -> Option<&[f64]> {
                (binding == path("FermenterTemp")).then_some(&self.1[..])
            }
        }
        let live = WithHistory(plc_studio::visu_signals::LiveSignals(&signals), history);
        for panel in ["brewday", "fermentation", "recipe", "alarms"] {
            let ctx = egui::Context::default();
            let size = egui::vec2(1280., 720.);
            let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        let painter = ui.painter();
                        let colors = plc_studio::visu_native::Colors {
                            toolbar: crate::theme::toolbar(),
                            accent: crate::theme::accent(),
                            border: crate::theme::border(),
                            text: crate::theme::text(),
                            editor: crate::theme::editor(),
                            muted: crate::theme::muted(),
                        };
                        painter.rect_filled(
                            egui::Rect::from_min_size(egui::Pos2::ZERO, size),
                            0.,
                            colors.editor,
                        );
                        for widget in design
                            .widgets
                            .iter()
                            .filter(|w| w.visible_in(panel) && w.shown_with(&live))
                        {
                            let rect = egui::Rect::from_min_size(
                                egui::pos2(widget.x as f32, widget.y as f32),
                                egui::vec2(widget.width as f32, widget.height as f32),
                            );
                            plc_studio::visu_native::paint_widget(
                                painter, rect, widget, false, 1., colors, &live, panel,
                            );
                        }
                    });
            });
            std::fs::write(folder.join(format!("brewing-{panel}.svg")), svg).unwrap();
        }
    }
}
