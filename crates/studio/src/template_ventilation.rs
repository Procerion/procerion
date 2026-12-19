//! The ventilation template (`templates/12-ventilation`, Studio 0.999.209): an air handling
//! unit whose program is in FBD, for those who would rather draw than write ST. The project
//! file is built here from the ST sources next to it (the two project blocks and the FBD
//! program's declarations), with the FBD networks, the task, the alarm configuration, traces
//! and the HMI; a test keeps the two in step. Run with `PROCERION_WRITE_TEMPLATES=1` to write
//! the project file again after a change.
use super::*;
use crate::fbd::{Block, BlockKind, Wire};
use crate::fbd_types::SignalType;
use plc_studio::visu_design::{
    ButtonAlignment, Canvas, DataRow, Design, Input, Kind, PanelAction, ParameterKind, Preset,
    RailLayout, Severity, Style, Target, Widget,
};

const FOLDER: &str = "../../templates/12-ventilation";
const PROJECT: &str = "Ventilation.procerion";
/// The FBD program and the instance the task calls, as the HMI names it.
const PROGRAM: &str = "Ahu";
const I: &str = "AhuInstance";

const PI_SOURCE: &str = include_str!("../../../templates/12-ventilation/src/FB_PI.st");
const SIM_SOURCE: &str = include_str!("../../../templates/12-ventilation/src/FB_AhuSim.st");
const DECLARATIONS: &str =
    include_str!("../../../templates/12-ventilation/src/Ahu.declarations.st");
const MAIN: &str = include_str!("../../../templates/12-ventilation/src/Main.st");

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
            name: "AirHandler".into(),
            entry,
        })
        .unwrap();
    let owner = studio.instances[0].id;
    for (name, source) in [("FB_PI", PI_SOURCE), ("FB_AhuSim", SIM_SOURCE)] {
        let mut object = objects::Object::new(
            Some(owner),
            name.into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        object.source = source.replace("\r\n", "\n");
        studio.objects.push(object);
    }
    let mut program = objects::Object::new(
        Some(owner),
        PROGRAM.into(),
        objects::Kind::Program,
        objects::Language::Fbd,
        "BOOL",
    );
    program.declarations = DECLARATIONS.replace("\r\n", "\n");
    program.fbd.document = document();
    studio.objects.push(program);
    studio.select_device(Some(owner));
    studio.source = MAIN.replace("\r\n", "\n");
    studio.local_main.clear();
    let device = &mut studio.instances[0];
    device.runtime.task.name = "AhuTask".into();
    device.runtime.task.interval_ms = 100;
    device.runtime.task.set_calls(vec![task::Call {
        program: PROGRAM.into(),
        instance: I.into(),
    }]);
    device.runtime.alarms = Some(alarms());
    device.runtime.scope.traces = traces();
    let mut info = project_info::Information::new("Air handling unit".into());
    // A fixed id here; a project made from the template gets its own.
    info.id = "prj-00000000000000000000000000000a4e".into();
    info.description = "An air handling unit with a rotary heat exchanger, a heating coil and \
                        two fans, its program drawn in FBD, with a model of the unit so it runs \
                        with Simulate and no hardware."
        .into();
    info.visualizations.push(visualizations::Visualization {
        id: "ahu".into(),
        name: "Air handling unit".into(),
        instances: Vec::new(),
        design: design(),
    });
    studio.project_info = Some(info);
    studio.select_device(Some(owner));
    studio.sync_hmi_alarm_rows();
    studio
}

// ---- The FBD program -----------------------------------------------------------------------

/// As the language service gives it: names in upper case.
fn pi_definition() -> user_fb::Definition {
    let port = |name: &str, kind| user_fb::Port {
        name: name.to_uppercase(),
        kind,
    };
    user_fb::Definition {
        object_name: "FB_PI".into(),
        type_name: "FB_PI".into(),
        inputs: vec![
            port("Enable", SignalType::Bool),
            port("Setpoint", SignalType::Real),
            port("Actual", SignalType::Real),
            port("Gain", SignalType::Real),
            port("IntegralTime", SignalType::Time),
            port("CycleTime", SignalType::Time),
        ],
        output: port("Signal", SignalType::Real),
        additional_outputs: vec![port("Error", SignalType::Real)],
        bound: Vec::new(),
    }
}

/// The model's outputs in pin order, with the variables they go to.
const SIM_OUTPUTS: [(&str, SignalType, &str); 7] = [
    ("OutdoorTemp", SignalType::Real, "SimOutdoorTemp"),
    ("SupplyTemp", SignalType::Real, "SimSupplyTemp"),
    ("ExtractTemp", SignalType::Real, "SimExtractTemp"),
    ("FrostTemp", SignalType::Real, "SimFrostTemp"),
    ("SupplyFanRunning", SignalType::Bool, "SimSupplyFan"),
    ("ExtractFanRunning", SignalType::Bool, "SimExtractFan"),
    ("FilterDirty", SignalType::Bool, "SimFilterDirty"),
];
/// The model's inputs in pin order, with the variables written on the pins.
const SIM_INPUTS: [(&str, SignalType, &str); 9] = [
    ("Damper", SignalType::Bool, "DamperOpen"),
    ("SupplyFan", SignalType::Bool, "FansOn"),
    ("ExtractFan", SignalType::Bool, "FansOn"),
    ("HeatRecovery", SignalType::Real, "HeatRecovery"),
    ("HeatValve", SignalType::Real, "HeatValve"),
    ("Outdoor", SignalType::Real, "SimOutdoor"),
    ("WheelStops", SignalType::Bool, "SimWheelStops"),
    ("SupplyFanFails", SignalType::Bool, "SimSupplyFanFails"),
    ("CycleTime", SignalType::Time, "TaskCycle"),
];

fn sim_definition() -> user_fb::Definition {
    let port = |(name, kind, _): &(&str, SignalType, &str)| user_fb::Port {
        name: name.to_uppercase(),
        kind: *kind,
    };
    user_fb::Definition {
        object_name: "FB_AhuSim".into(),
        type_name: "FB_AHUSIM".into(),
        inputs: SIM_INPUTS.iter().map(port).collect(),
        output: port(&SIM_OUTPUTS[0]),
        additional_outputs: SIM_OUTPUTS[1..].iter().map(port).collect(),
        bound: Vec::new(),
    }
}

/// One network being drawn: blocks on a grid of columns and rows.
struct Net {
    network: networks::Network,
    template: Block,
}

impl Net {
    fn new(id: u64, name: &str, comment: &str) -> Self {
        let mut template = fbd::Graph::default().blocks.remove(0);
        template.binding.clear();
        template.input_values.clear();
        template.output_values.clear();
        Self {
            network: networks::Network {
                enabled: true,
                id,
                name: name.into(),
                comment: comment.into(),
                label: String::new(),
                graph: fbd::Graph {
                    schema_version: 1,
                    blocks: Vec::new(),
                    wires: Vec::new(),
                },
            },
            template,
        }
    }
    fn block(
        &mut self,
        id: u64,
        kind: BlockKind,
        name: &str,
        signal: SignalType,
        column: u32,
        row: u32,
    ) -> &mut Block {
        let mut block = self.template.clone();
        block.id = id;
        block.kind = kind;
        block.name = name.into();
        block.signal_type = signal;
        block.x = 40. + column as f32 * 260.;
        block.y = 24. + row as f32 * 144.;
        self.network.graph.blocks.push(block);
        self.network.graph.blocks.last_mut().unwrap()
    }
    /// An IN block reading a declared variable.
    fn input(&mut self, id: u64, variable: &str, signal: SignalType, column: u32, row: u32) {
        self.block(id, BlockKind::Input, variable, signal, column, row)
            .binding = variable.into();
    }
    /// An OUT block writing a declared variable, wired from `from`'s output `pin`.
    #[allow(clippy::too_many_arguments)]
    fn output(
        &mut self,
        id: u64,
        variable: &str,
        signal: SignalType,
        column: u32,
        row: u32,
        from: u64,
        pin: usize,
    ) {
        self.block(id, BlockKind::Output, variable, signal, column, row)
            .binding = variable.into();
        self.wire(from, pin, id, 0);
    }
    fn wire(&mut self, from: u64, from_pin: usize, to: u64, pin: usize) {
        self.wire_with(from, from_pin, to, pin, false);
    }
    /// A wire with the negation circle at its input.
    fn not_wire(&mut self, from: u64, to: u64, pin: usize) {
        self.wire_with(from, 0, to, pin, true);
    }
    fn wire_with(&mut self, from: u64, from_pin: usize, to: u64, pin: usize, inverted: bool) {
        self.network.graph.wires.push(Wire {
            from,
            from_pin,
            to,
            pin,
            feedback: false,
            inverted,
        });
    }
    /// A variable the output `pin` is copied to, written on the pin.
    fn output_value(&mut self, id: u64, pin: usize, variable: &str) {
        let block = self
            .network
            .graph
            .blocks
            .iter_mut()
            .find(|b| b.id == id)
            .unwrap();
        block.set_pin_value(true, pin, variable);
    }
    fn value(&mut self, id: u64, pin: usize, text: &str) {
        let block = self
            .network
            .graph
            .blocks
            .iter_mut()
            .find(|b| b.id == id)
            .unwrap();
        block.set_pin_value(false, pin, text);
    }
}

pub(crate) fn document() -> networks::Document {
    let mut networks = Vec::new();

    // 1. The model of the unit, while Simulation is TRUE.
    let mut n = Net::new(
        1,
        "Simulation",
        "The model of the unit runs while Simulation is TRUE (EN). Variables are written on \
         its pins: the program's own outputs go in, the Sim variables come out.",
    );
    n.input(1, "Simulation", SignalType::Bool, 0, 2);
    let model = n.block(2, BlockKind::UserFb, "Model", SignalType::Bool, 2, 0);
    model.user_fb = Some(sim_definition());
    model.en_eno = true;
    n.wire(1, 0, 2, SIM_INPUTS.len());
    for (pin, (_, _, variable)) in SIM_INPUTS.iter().enumerate() {
        n.value(2, pin, variable);
    }
    for (pin, (_, _, variable)) in SIM_OUTPUTS.iter().enumerate() {
        n.output_value(2, pin, variable);
    }
    networks.push(n.network);

    // 2. The measurements: the I/O scaled to °C, or the model's values.
    let mut n = Net::new(
        2,
        "Measurements",
        "Pt1000 inputs give 0.1 °C per digit: INT → REAL, divided by 10. SEL takes the \
         model's value instead while Simulation is TRUE.",
    );
    for (row, (input, name, simulated, measured)) in [
        ("AiOutdoor", "Outdoor", "SimOutdoorTemp", "OutdoorTemp"),
        ("AiSupply", "Supply", "SimSupplyTemp", "SupplyTemp"),
        ("AiExtract", "Extract", "SimExtractTemp", "ExtractTemp"),
        ("AiFrost", "Frost", "SimFrostTemp", "FrostTemp"),
    ]
    .iter()
    .enumerate()
    {
        let id = row as u64 * 5 + 1;
        let row = row as u32;
        n.input(id, input, SignalType::Int, 0, row);
        n.block(
            id + 1,
            BlockKind::IntToReal,
            &format!("{name}Real"),
            SignalType::Int,
            1,
            row,
        );
        n.wire(id, 0, id + 1, 0);
        n.block(
            id + 2,
            BlockKind::Div,
            &format!("{name}Scaled"),
            SignalType::Real,
            2,
            row,
        );
        n.wire(id + 1, 0, id + 2, 0);
        n.value(id + 2, 1, "10.0");
        n.block(
            id + 3,
            BlockKind::Sel,
            &format!("{name}Source"),
            SignalType::Real,
            3,
            row,
        );
        n.value(id + 3, 0, "Simulation");
        n.wire(id + 2, 0, id + 3, 1);
        n.value(id + 3, 2, simulated);
        n.output(id + 4, measured, SignalType::Real, 4, row, id + 3, 0);
    }
    for (row, (input, name, simulated, measured)) in [
        (
            "DiSupplyFan",
            "SupplyFan",
            "SimSupplyFan",
            "SupplyFanRunning",
        ),
        (
            "DiExtractFan",
            "ExtractFan",
            "SimExtractFan",
            "ExtractFanRunning",
        ),
        ("DiFilter", "Filter", "SimFilterDirty", "FilterDirty"),
    ]
    .iter()
    .enumerate()
    {
        let id = 21 + row as u64 * 3;
        let row = 4 + row as u32;
        n.input(id, input, SignalType::Bool, 0, row);
        n.block(
            id + 1,
            BlockKind::Sel,
            &format!("{name}Source"),
            SignalType::Bool,
            3,
            row,
        );
        n.value(id + 1, 0, "Simulation");
        n.wire(id, 0, id + 1, 1);
        n.value(id + 1, 2, simulated);
        n.output(id + 2, measured, SignalType::Bool, 4, row, id + 1, 0);
    }
    networks.push(n.network);

    // 3. Start and stop.
    let mut n = Net::new(
        3,
        "Start and stop",
        "The damper opens when the unit is asked to run and has no fault; the fans start \
         StartDelay later.",
    );
    n.input(1, "RunRequest", SignalType::Bool, 0, 0);
    n.input(2, "Fault", SignalType::Bool, 0, 1);
    n.block(3, BlockKind::And, "Enable", SignalType::Bool, 1, 0);
    n.wire(1, 0, 3, 0);
    n.not_wire(2, 3, 1);
    n.output(4, "DamperOpen", SignalType::Bool, 3, 0, 3, 0);
    n.block(5, BlockKind::Ton, "Start", SignalType::Bool, 2, 1);
    n.wire(3, 0, 5, 0);
    n.value(5, 1, "StartDelay");
    n.output(6, "FansOn", SignalType::Bool, 3, 1, 5, 0);
    networks.push(n.network);

    // 4. Alarms and faults.
    let mut n = Net::new(
        4,
        "Alarms and faults",
        "Frost protection below 7 °C opens the heating valve; below 5 °C, or when a fan does \
         not run, the unit stops until ResetFault. A dirty filter only gives an alarm.",
    );
    n.input(1, "FrostTemp", SignalType::Real, 0, 0);
    n.block(2, BlockKind::Lt, "FrostWarning", SignalType::Real, 1, 0);
    n.wire(1, 0, 2, 0);
    n.value(2, 1, "7.0");
    n.output(3, "FrostAlarm", SignalType::Bool, 6, 0, 2, 0);
    n.block(4, BlockKind::Lt, "FrostStop", SignalType::Real, 1, 1);
    n.wire(1, 0, 4, 0);
    n.value(4, 1, "5.0");
    n.input(5, "SupplyFanRunning", SignalType::Bool, 0, 2);
    n.input(6, "ExtractFanRunning", SignalType::Bool, 0, 3);
    n.block(7, BlockKind::And, "BothRun", SignalType::Bool, 1, 2);
    n.wire(5, 0, 7, 0);
    n.wire(6, 0, 7, 1);
    n.input(8, "FansOn", SignalType::Bool, 0, 4);
    n.block(9, BlockKind::And, "FanMissing", SignalType::Bool, 2, 3);
    n.wire(8, 0, 9, 0);
    n.not_wire(7, 9, 1);
    n.block(10, BlockKind::Ton, "FanCheck", SignalType::Bool, 3, 3);
    n.wire(9, 0, 10, 0);
    n.value(10, 1, "FanFaultDelay");
    n.output(11, "FanFault", SignalType::Bool, 6, 3, 10, 0);
    n.block(12, BlockKind::Or, "Trip", SignalType::Bool, 4, 1);
    n.wire(4, 0, 12, 0);
    n.wire(10, 0, 12, 1);
    n.input(13, "ResetFault", SignalType::Bool, 0, 5);
    n.block(14, BlockKind::Sr, "Latch", SignalType::Bool, 5, 1);
    n.wire(12, 0, 14, 0);
    n.wire(13, 0, 14, 1);
    n.output(15, "Fault", SignalType::Bool, 6, 1, 14, 0);
    n.input(16, "FilterDirty", SignalType::Bool, 0, 6);
    n.block(17, BlockKind::Ton, "FilterCheck", SignalType::Bool, 3, 6);
    n.wire(16, 0, 17, 0);
    n.value(17, 1, "FilterDelay");
    n.output(18, "FilterAlarm", SignalType::Bool, 6, 6, 17, 0);
    networks.push(n.network);

    // 5. The supply air temperature.
    let mut n = Net::new(
        5,
        "Supply air temperature",
        "FB_PI keeps the supply air at its setpoint while the fans run; its signal (0..100 %) \
         is the heat demand. Gain and integral time are written on the pins.",
    );
    n.input(1, "FansOn", SignalType::Bool, 0, 0);
    n.input(2, "SupplySetpoint", SignalType::Real, 0, 1);
    n.input(3, "SupplyTemp", SignalType::Real, 0, 2);
    n.block(4, BlockKind::UserFb, "Controller", SignalType::Bool, 2, 0)
        .user_fb = Some(pi_definition());
    n.wire(1, 0, 4, 0);
    n.wire(2, 0, 4, 1);
    n.wire(3, 0, 4, 2);
    n.value(4, 3, "4.0");
    n.value(4, 4, "T#60s");
    n.value(4, 5, "TaskCycle");
    n.output(5, "Demand", SignalType::Real, 3, 0, 4, 0);
    networks.push(n.network);

    // 6. Heat recovery first, then the heating coil.
    let mut n = Net::new(
        6,
        "Sequence",
        "Demand 0..50 % turns the heat recovery wheel from 0 to 100 %, 50..100 % opens the \
         heating valve from 0 to 100 %. Frost protection opens the valve fully.",
    );
    n.input(1, "Demand", SignalType::Real, 0, 0);
    n.block(2, BlockKind::Mul, "WheelShare", SignalType::Real, 1, 0);
    n.wire(1, 0, 2, 0);
    n.value(2, 1, "2.0");
    n.block(3, BlockKind::Limit, "WheelLimit", SignalType::Real, 2, 0);
    n.value(3, 0, "0.0");
    n.wire(2, 0, 3, 1);
    n.value(3, 2, "100.0");
    n.output(4, "HeatRecovery", SignalType::Real, 5, 0, 3, 0);
    n.block(5, BlockKind::Sub, "AboveHalf", SignalType::Real, 1, 1);
    n.wire(1, 0, 5, 0);
    n.value(5, 1, "50.0");
    n.block(6, BlockKind::Mul, "HeatShare", SignalType::Real, 2, 1);
    n.wire(5, 0, 6, 0);
    n.value(6, 1, "2.0");
    n.block(7, BlockKind::Limit, "HeatLimit", SignalType::Real, 3, 1);
    n.value(7, 0, "0.0");
    n.wire(6, 0, 7, 1);
    n.value(7, 2, "100.0");
    n.block(8, BlockKind::Sel, "FrostOpen", SignalType::Real, 4, 1);
    n.value(8, 0, "FrostAlarm");
    n.wire(7, 0, 8, 1);
    n.value(8, 2, "100.0");
    n.output(9, "HeatValve", SignalType::Real, 5, 1, 8, 0);
    networks.push(n.network);

    // 7. The outputs.
    let mut n = Net::new(
        7,
        "Outputs",
        "The physical outputs stay off while Simulation is TRUE. 0..100 % becomes \
         0..32767 for a 0-10 V output.",
    );
    n.input(1, "Simulation", SignalType::Bool, 0, 1);
    n.input(2, "DamperOpen", SignalType::Bool, 0, 0);
    n.block(3, BlockKind::And, "DamperOut", SignalType::Bool, 1, 0);
    n.wire(2, 0, 3, 0);
    n.not_wire(1, 3, 1);
    n.output(4, "DoDamper", SignalType::Bool, 2, 0, 3, 0);
    n.input(5, "FansOn", SignalType::Bool, 0, 2);
    n.block(6, BlockKind::And, "FansOut", SignalType::Bool, 1, 2);
    n.wire(5, 0, 6, 0);
    n.not_wire(1, 6, 1);
    n.output(7, "DoSupplyFan", SignalType::Bool, 2, 2, 6, 0);
    n.output(8, "DoExtractFan", SignalType::Bool, 2, 3, 6, 0);
    for (row, (input, name, output)) in [
        ("HeatValve", "Valve", "AoHeatValve"),
        ("HeatRecovery", "Wheel", "AoHeatRecovery"),
    ]
    .iter()
    .enumerate()
    {
        let id = 9 + row as u64 * 5;
        let row = 4 + row as u32;
        n.input(id, input, SignalType::Real, 0, row);
        n.block(
            id + 1,
            BlockKind::Mul,
            &format!("{name}Raw"),
            SignalType::Real,
            1,
            row,
        );
        n.wire(id, 0, id + 1, 0);
        n.value(id + 1, 1, "327.67");
        n.block(
            id + 2,
            BlockKind::Sel,
            &format!("{name}Off"),
            SignalType::Real,
            2,
            row,
        );
        n.value(id + 2, 0, "Simulation");
        n.wire(id + 1, 0, id + 2, 1);
        n.value(id + 2, 2, "0.0");
        n.block(
            id + 3,
            BlockKind::RealToInt,
            &format!("{name}Int"),
            SignalType::Real,
            3,
            row,
        );
        n.wire(id + 2, 0, id + 3, 0);
        n.output(id + 4, output, SignalType::Int, 4, row, id + 3, 0);
    }
    networks.push(n.network);

    networks::Document {
        schema_version: networks::Document::default().schema_version,
        networks,
    }
}

// ---- Alarms and traces ---------------------------------------------------------------------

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
                "Fault",
                "The unit has stopped on a fault: reset it on the overview",
                "Aggregatet har stoppet på feil: tilbakestill i oversikten",
                Severity::High,
                Condition::On,
                "Fault",
                0,
            ),
            alarm(
                "FrostProtection",
                "Frost protection: the heating coil's return water is below 7 °C",
                "Frostvakt: returvannet fra varmebatteriet er under 7 °C",
                Severity::High,
                Condition::On,
                "FrostAlarm",
                0,
            ),
            alarm(
                "FanFault",
                "A fan does not run",
                "En vifte går ikke",
                Severity::High,
                Condition::On,
                "FanFault",
                0,
            ),
            alarm(
                "SupplyDeviation",
                "Supply air more than 3 °C from its setpoint",
                "Tilluften er mer enn 3 °C fra settpunktet",
                Severity::Medium,
                Condition::Expression,
                "FansOn AND ABS(SupplyTemp - SupplySetpoint) > 3.0",
                300_000,
            ),
            alarm(
                "FilterAlarm",
                "The filter needs changing",
                "Filteret må byttes",
                Severity::Low,
                Condition::On,
                "FilterAlarm",
                0,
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
            "Supply air control",
            vec![
                channel("SupplyTemp", "REAL"),
                channel("SupplySetpoint", "REAL"),
                channel("Demand", "REAL"),
                channel("HeatRecovery", "REAL"),
                channel("HeatValve", "REAL"),
            ],
        ),
        trace(
            "Start and faults",
            vec![
                channel("DamperOpen", "BOOL"),
                channel("FansOn", "BOOL"),
                channel("SupplyFanRunning", "BOOL"),
                channel("Fault", "BOOL"),
                channel("FrostTemp", "REAL"),
            ],
        ),
    ]
}

// ---- The HMI -------------------------------------------------------------------------------

const BLUE: &str = "#3fa9f5";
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

fn label(panel: &str, rect: [u32; 4], title: &str) -> Widget {
    let mut w = text(panel, rect, title);
    w.preset.style = style("", "", "#9fb0c2");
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
    w.preset.decimals = Some(if unit == "%" { 0 } else { 1 });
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

fn switch(label: &str, member: &str, confirm: bool) -> DataRow {
    DataRow {
        label: label.into(),
        binding: path(member),
        kind: ParameterKind::Switch,
        confirm,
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

fn duct(panel: &str, rect: [u32; 4], reverse: bool) -> Widget {
    let mut w = widget(Kind::Pipe, panel, rect);
    w.preset.binding = path("FansOn");
    w.preset.duct = true;
    w.preset.reverse_flow = reverse;
    w
}

fn trend(panel: &str, rect: [u32; 4], title: &str, member: &str) -> Widget {
    let mut w = widget(Kind::Trend, panel, rect);
    w.preset.title = title.into();
    w.preset.binding = path(member);
    w.preset.style = style(CARD, EDGE, "");
    w
}

pub(crate) fn design() -> Design {
    let mut widgets = Vec::new();
    // The frame every page shares: the header and the pages on the left.
    let mut header = widget(Kind::Rectangle, "", [0, 0, 1280, 56]);
    header.preset.style = style("#111821", "", "");
    widgets.push(header);
    widgets.push(text("", [12, 4, 420, 48], "Procerion Air Handling Unit"));
    for (x, label, member, severity) in [
        (1010, "Running", "FansOn", Severity::Info),
        (1140, "Fault", "Fault", Severity::High),
    ] {
        let mut lamp = widget(Kind::StatusList, "", [x, 8, 120, 40]);
        lamp.preset.rows = vec![DataRow {
            label: label.into(),
            binding: path(member),
            severity,
            ..Default::default()
        }];
        lamp.preset.style = style("", "", "#c9d4df");
        widgets.push(lamp);
    }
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
        ("Overview", "wind", "overview"),
        ("Trends", "activity", "trends"),
        ("Settings", "sliders-horizontal", "settings"),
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

    // Overview: the unit as a flow diagram.
    let p = "overview";
    widgets.push(page(p));
    let mut process = card(p, [192, 80, 760, 440]);
    process.preset.style = style("#0b1016", EDGE, "");
    widgets.push(process);
    widgets.push(label(p, [204, 120, 160, 26], "Outdoor air"));
    widgets.push(label(p, [800, 120, 140, 26], "Supply air"));
    widgets.push(label(p, [204, 350, 120, 24], "Exhaust air"));
    widgets.push(label(p, [800, 350, 140, 24], "Extract air"));
    widgets.push(duct(p, [204, 180, 736, 22], false));
    widgets.push(duct(p, [204, 400, 736, 22], true));
    let mut damper = widget(Kind::Damper, p, [232, 160, 60, 60]);
    damper.preset.binding = path("DamperOpen");
    damper.preset.sample = "On".into();
    widgets.push(damper);
    widgets.push(label(p, [212, 230, 100, 24], "Damper"));
    let mut filter = widget(Kind::Rectangle, p, [326, 150, 36, 82]);
    filter.preset.style = style("#d9dee4", "#8796a6", "");
    widgets.push(filter);
    let mut dirty = widget(Kind::Rectangle, p, [322, 146, 44, 90]);
    dirty.preset.style = Some(Style {
        border: "#e5484d".into(),
        border_width: Some(3),
        radius: Some(4),
        ..Default::default()
    });
    dirty.visible_when = path("FilterAlarm");
    widgets.push(dirty);
    widgets.push(label(p, [304, 240, 80, 24], "Filter"));
    let mut wheel = widget(Kind::Ellipse, p, [410, 140, 110, 320]);
    wheel.preset.style = Some(Style {
        border: "#8796a6".into(),
        border_width: Some(2),
        ..Default::default()
    });
    widgets.push(wheel);
    let mut hub = widget(Kind::Ellipse, p, [455, 290, 20, 20]);
    hub.preset.style = Some(Style {
        border: "#8796a6".into(),
        border_width: Some(2),
        ..Default::default()
    });
    widgets.push(hub);
    widgets.push(label(p, [395, 464, 140, 24], "Heat recovery"));
    let mut coil = widget(Kind::Rectangle, p, [588, 150, 30, 82]);
    coil.preset.style = style("#5a2a18", "#f26b3a", "");
    widgets.push(coil);
    let mut water = widget(Kind::Pipe, p, [590, 232, 26, 28]);
    water.preset.points = vec![[13, 0], [13, 26]];
    water.preset.binding = path("HeatValve");
    widgets.push(water);
    let mut valve = widget(Kind::Valve, p, [580, 256, 46, 46]);
    valve.preset.binding = path("HeatValve");
    valve.preset.sample = "35".into();
    widgets.push(valve);
    widgets.push(label(p, [553, 306, 100, 24], "Heating coil"));
    let mut supply_fan = widget(Kind::Fan, p, [716, 156, 70, 70]);
    supply_fan.preset.binding = path("SupplyFanRunning");
    supply_fan.preset.sample = "On".into();
    widgets.push(supply_fan);
    widgets.push(label(p, [696, 230, 110, 24], "Supply fan"));
    let mut extract_fan = widget(Kind::Fan, p, [262, 376, 70, 70]);
    extract_fan.preset.binding = path("ExtractFanRunning");
    extract_fan.preset.sample = "On".into();
    widgets.push(extract_fan);
    widgets.push(label(p, [242, 450, 110, 24], "Extract fan"));
    for (n, (title, member, unit, sample)) in [
        ("Outdoor", "OutdoorTemp", "°C", "-5.0"),
        ("Supply", "SupplyTemp", "°C", "19.0"),
        ("Extract", "ExtractTemp", "°C", "21.5"),
        ("Frost", "FrostTemp", "°C", "11.6"),
        ("Recovery", "HeatRecovery", "%", "100"),
        ("Heating", "HeatValve", "%", "12"),
    ]
    .iter()
    .enumerate()
    {
        widgets.push(numeric(
            p,
            [192 + n as u32 * 128, 532, 118, 88],
            title,
            member,
            unit,
            sample,
        ));
    }
    widgets.push(parameters(
        p,
        [964, 80, 294, 208],
        "Operation",
        vec![
            switch("Unit on", "RunRequest", true),
            number("Supply air", "SupplySetpoint", "°C", "14", "24"),
            DataRow {
                label: "Reset fault".into(),
                binding: path("ResetFault"),
                unit: "Reset".into(),
                kind: ParameterKind::Button,
                ..Default::default()
            },
        ],
    ));
    let mut states = widget(Kind::StatusList, p, [964, 300, 294, 220]);
    states.preset.title = "State".into();
    states.preset.rows = [
        ("Damper open", "DamperOpen", Severity::Info),
        ("Fans on", "FansOn", Severity::Info),
        ("Frost protection", "FrostAlarm", Severity::High),
        ("Fan fault", "FanFault", Severity::High),
        ("Filter", "FilterAlarm", Severity::Medium),
    ]
    .iter()
    .map(|(label, member, severity)| DataRow {
        label: (*label).into(),
        binding: path(member),
        severity: *severity,
        ..Default::default()
    })
    .collect();
    states.preset.style = style(CARD, EDGE, "");
    widgets.push(states);
    let mut demand = widget(Kind::Progress, p, [192, 632, 760, 68]);
    demand.preset.title = "Heat demand".into();
    demand.preset.binding = path("Demand");
    demand.preset.sample = "56%".into();
    demand.preset.style = style(CARD, EDGE, "");
    widgets.push(demand);
    let mut alarms = widget(Kind::AlarmList, p, [964, 532, 294, 168]);
    alarms.preset.title = "Alarms".into();
    alarms.preset.plc_alarms = true;
    alarms.preset.style = style(CARD, EDGE, "");
    widgets.push(alarms);

    // Trends.
    let p = "trends";
    widgets.push(page(p));
    widgets.push(trend(p, [192, 80, 527, 304], "Supply air", "SupplyTemp"));
    widgets.push(trend(p, [731, 80, 527, 304], "Outdoor air", "OutdoorTemp"));
    widgets.push(trend(p, [192, 396, 527, 304], "Heat demand", "Demand"));
    widgets.push(trend(
        p,
        [731, 396, 527, 304],
        "Frost protection",
        "FrostTemp",
    ));

    // Settings.
    let p = "settings";
    widgets.push(page(p));
    widgets.push(parameters(
        p,
        [192, 80, 527, 330],
        "Operation",
        vec![
            switch("Unit on", "RunRequest", true),
            number("Supply air setpoint", "SupplySetpoint", "°C", "14", "24"),
            time("Start delay (damper before fans)", "StartDelay", "5m"),
            time("Fan fault after", "FanFaultDelay", "5m"),
            time("Filter alarm after", "FilterDelay", "1h"),
        ],
    ));
    widgets.push(parameters(
        p,
        [731, 80, 527, 330],
        "Simulation",
        vec![
            switch("Simulated unit", "Simulation", true),
            number("Outdoor temperature", "SimOutdoor", "°C", "-35", "35"),
            switch("The wheel stops", "SimWheelStops", false),
            switch("The supply fan fails", "SimSupplyFanFails", false),
        ],
    ));
    let mut hint = text(
        p,
        [192, 422, 1066, 60],
        "Try it with Simulate: set the outdoor temperature to -25 °C and stop the wheel.",
    );
    hint.preset.style = style("", "", BLUE);
    widgets.push(hint);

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
        start_panel: "overview".into(),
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
        assert!(saved == text, "templates/12-ventilation/{PROJECT} is not in step with its sources: run the test with PROCERION_WRITE_TEMPLATES=1");
    }

    /// The project blocks analyzed by the language service, as Studio does by itself when
    /// the project opens; the definitions written here must be what the service gives.
    fn analyzed(studio: &mut Studio) {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .unwrap();
        studio.update_project_fbs(&egui::Context::default());
        assert!(
            studio.project_fbs.client.busy,
            "the saved project blocks are analyzed without a refresh"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while studio.project_fbs.client.busy && std::time::Instant::now() < deadline {
            studio.project_fbs.client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::env::set_current_dir(previous).unwrap();
        let (definitions, message) = studio.project_fb_definitions();
        assert!(
            definitions.contains(&pi_definition()),
            "{definitions:?} {message}"
        );
        assert!(
            definitions.contains(&sim_definition()),
            "{definitions:?} {message}"
        );
    }

    #[test]
    fn the_fbd_program_compiles_and_the_design_is_valid() {
        let studio = studio();
        let program = studio.objects.iter().find(|o| o.name == PROGRAM).unwrap();
        for network in &program.fbd.document.networks {
            network.graph.validate().unwrap();
        }
        let source =
            fbd_compile::with_declarations(&program.fbd.document, PROGRAM, &program.declarations)
                .unwrap();
        for expected in ["PROGRAM Ahu", "FB_AHUSIM", "FB_PI", "PT := StartDelay"] {
            assert!(source.contains(expected), "{expected}\n{source}");
        }
        let info = studio.project_info.as_ref().unwrap();
        info.validate().unwrap();
        let design = &info.visualizations[0].design;
        design.validate().unwrap();
        assert!(design.missing_panel_targets().next().is_none());
        let alarms = studio.instances[0].runtime.alarms.as_ref().unwrap();
        assert!(alarms.problems().is_empty(), "{:?}", alarms.problems());
        let rows = design
            .widgets
            .iter()
            .filter(|w| w.preset.kind == Kind::AlarmList)
            .map(|w| w.preset.rows.iter().filter(|r| r.plc).count())
            .collect::<Vec<_>>();
        assert_eq!(rows, vec![5, 5]);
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
        let info = studio.project_info.as_ref().unwrap();
        assert_ne!(info.id, "prj-00000000000000000000000000000a4e");
        let program = studio.objects.iter().find(|o| o.name == PROGRAM).unwrap();
        assert_eq!(program.language, objects::Language::Fbd);
        assert_eq!(program.fbd.document.networks.len(), 7);
    }

    /// Built as Studio builds it, after the language service: the alarms go into the FBD
    /// program. `cargo test template_ventilation -- --ignored` (needs the language service).
    #[test]
    #[ignore]
    fn the_project_builds_with_its_alarms_after_the_analysis() {
        let mut studio = studio();
        analyzed(&mut studio);
        let source = studio.configured_build_source().unwrap();
        assert!(source.contains("Alarm_FrostProtection_Active"), "{source}");
    }

    /// The project built and run on the Procerion runtime with its model, a hundred times
    /// faster: every binding of the HMI and the traces is a variable of the program, the unit
    /// starts and holds the supply air near its setpoint with heat recovery and a little heat.
    /// `cargo test template_ventilation -- --ignored` with PROCERION_COMPILER and PROCERION_VCVARS.
    #[test]
    #[ignore]
    fn the_unit_runs_on_the_procerion_runtime() {
        let mut studio = studio();
        let program = studio
            .objects
            .iter_mut()
            .find(|o| o.name == PROGRAM)
            .unwrap();
        program.declarations = program
            .declarations
            .replace("StartDelay : TIME := T#20s;", "StartDelay : TIME := T#1s;")
            .replace("TaskCycle : TIME := T#100ms;", "TaskCycle : TIME := T#1s;");
        analyzed(&mut studio);
        let source = studio.configured_build_source().unwrap();
        let mut paths: Vec<String> = Vec::new();
        let design = studio.project_info.as_ref().unwrap().visualizations[0]
            .design
            .clone();
        paths.extend(plc_studio::hmi_gateway::bound_paths(&design));
        for widget in &design.widgets {
            if !widget.visible_when.is_empty() {
                paths.push(widget.visible_when.clone());
            }
        }
        for trace in &studio.instances[0].runtime.scope.traces {
            paths.extend(trace.channels.iter().map(|c| c.path.clone()));
        }
        for member in [
            "Fault",
            "FansOn",
            "SupplyTemp",
            "Demand",
            "HeatRecovery",
            "HeatValve",
            "DoSupplyFan",
        ] {
            paths.push(path(member));
        }
        paths.sort_by_key(|p| p.to_uppercase());
        paths.dedup_by_key(|p| p.to_uppercase());
        let read = paths
            .iter()
            .map(|p| p.to_uppercase())
            .collect::<Vec<_>>()
            .join(",");
        let values = crate::sfc::tests::run_native(&source, 3000, &read);
        for p in &paths {
            assert!(
                !values[p.to_uppercase()].is_null(),
                "{p} is not a variable of the program: {values}"
            );
        }
        let get = |member: &str| values[path(member).to_uppercase()].clone();
        // The runtime gives a REAL as its four bytes, little-endian.
        let real = |member: &str| {
            let bytes: Vec<u8> = serde_json::from_value(get(member)).unwrap();
            f32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64
        };
        assert_eq!(get("Fault"), false, "{values}");
        assert_eq!(get("FansOn"), true, "{values}");
        // The outputs stay off in simulation.
        assert_eq!(get("DoSupplyFan"), false, "{values}");
        let supply = real("SupplyTemp");
        assert!((supply - 19.0).abs() < 1.5, "{values}");
        let demand = real("Demand");
        assert!((45.0..80.0).contains(&demand), "{values}");
        assert!(real("HeatRecovery") > 99.0, "{values}");
    }

    /// Pictures of the HMI's pages with sample values and of the FBD program, as SVG in
    /// PROCERION_UI_PREVIEW.
    #[test]
    #[ignore]
    fn write_previews_of_the_hmi_and_the_program() {
        let Some(folder) = crate::ui_preview::folder() else {
            return;
        };
        let design = design();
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
        for (member, value) in [
            ("FansOn", "On"),
            ("DamperOpen", "On"),
            ("RunRequest", "On"),
            ("Simulation", "On"),
            ("SupplySetpoint", "19.0"),
            ("SimOutdoor", "-5.0"),
            ("StartDelay", "T#20s"),
            ("FanFaultDelay", "T#15s"),
            ("FilterDelay", "T#1m"),
        ] {
            values.insert(path(member), value.into());
        }
        let signals =
            plc_studio::visu_signals::parse_signals(values.into_iter().collect()).unwrap();
        struct WithHistory<'a>(plc_studio::visu_signals::LiveSignals<'a>, Vec<f64>);
        impl plc_studio::visu_native::SignalSource for WithHistory<'_> {
            fn signal(&self, binding: &str) -> plc_studio::visu_native::WidgetSignal<'_> {
                self.0.signal(binding)
            }
            fn live(&self) -> bool {
                true
            }
            fn history(&self, _binding: &str) -> Option<&[f64]> {
                Some(&self.1[..])
            }
        }
        let history = (0..240)
            .map(|i| 19.0 - 4.0 * (-(i as f64) / 40.0).exp() + 0.1 * ((i as f64) / 5.0).sin())
            .collect();
        let live = WithHistory(plc_studio::visu_signals::LiveSignals(&signals), history);
        for panel in ["overview", "trends", "settings", "alarms"] {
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
            std::fs::write(folder.join(format!("ventilation-{panel}.svg")), svg).unwrap();
        }
        let mut studio = studio();
        let index = studio
            .objects
            .iter()
            .position(|o| o.name == PROGRAM)
            .unwrap();
        let whole = studio.objects[index].fbd.document.clone();
        for network in &whole.networks {
            studio.objects[index].fbd.document.networks = vec![network.clone()];
            let ctx = egui::Context::default();
            let size = egui::vec2(1900., 1250.);
            let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    studio.objects[index].show(ui, &objects::offline_capabilities())
                });
            });
            std::fs::write(
                folder.join(format!("ventilation-fbd-{}.svg", network.id)),
                svg,
            )
            .unwrap();
        }
    }
}
