pub use crate::visu_image::{ImageData, ImageFit};
/// A role of the runtime's users (viewer, operator, engineer, administrator).
pub use plc_runtime_client::users::Level as Role;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Operator login on the HMI panels (Studio 0.999.273): who may write and acknowledge. The
/// gateway checks each name and password against the runtime's users and their roles.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LoginPolicy {
    /// The role a write needs when the command or input names none.
    #[serde(default = "LoginPolicy::default_level")]
    pub level: Role,
    /// Logs the operator out after this many seconds without a write or an acknowledgement;
    /// 0 keeps the login until the operator logs out or the panel disconnects.
    #[serde(default = "LoginPolicy::default_logout")]
    pub logout_after_s: u32,
    /// Acknowledging alarms needs a login with the policy's role too.
    #[serde(default = "LoginPolicy::yes", skip_serializing_if = "LoginPolicy::is_true")]
    pub acknowledge: bool,
    /// Operators may log in with a PIN alone on a keypad (Studio 0.999.274).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pin: bool,
    /// Pages (panel IDs) that only a login with this role or more sees: the gateway sends their
    /// values to no one else (Studio 0.999.274). Last, as a table in the project file.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pages: std::collections::BTreeMap<String, Role>,
}

impl Default for LoginPolicy {
    fn default() -> Self {
        Self {
            level: Self::default_level(),
            logout_after_s: Self::default_logout(),
            acknowledge: true,
            pin: false,
            pages: std::collections::BTreeMap::new(),
        }
    }
}

impl LoginPolicy {
    /// The shortest and longest time before an automatic logout (besides 0).
    pub const LOGOUT_RANGE: std::ops::RangeInclusive<u32> = 30..=86_400;

    fn default_level() -> Role {
        Role::Operator
    }

    fn default_logout() -> u32 {
        300
    }

    fn yes() -> bool {
        true
    }

    fn is_true(value: &bool) -> bool {
        *value
    }

    pub fn valid(&self) -> bool {
        self.logout_after_s == 0 || Self::LOGOUT_RANGE.contains(&self.logout_after_s)
    }
}

/// The name of a role as an operator sees it.
pub fn role_label(level: Role) -> &'static str {
    match level {
        Role::Viewer => "Viewer",
        Role::Operator => "Operator",
        Role::Engineer => "Engineer",
        Role::Admin => "Administrator",
    }
}

pub const MAX_WIDGETS: usize = 128;
pub const MAX_PRESETS: usize = 64;
pub const MAX_SAMPLE_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Canvas {
    #[default]
    Standard,
    Wide,
    Portrait,
}

impl Canvas {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Wide, Self::Portrait];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard (1000 × 600)",
            Self::Wide => "Wide (1280 × 720)",
            Self::Portrait => "Portrait (600 × 1000)",
        }
    }

    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Standard => (1000, 600),
            Self::Wide => (1280, 720),
            Self::Portrait => (600, 1000),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    #[default]
    Web,
    NativeRust,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Panel,
    Button,
    ButtonRail,
    Numeric,
    Status,
    Toolpath,
    VirtualControls,
    Trend,
    Gauge,
    Climate,
    Lighting,
    Rectangle,
    Ellipse,
    Line,
    Pipe,
    Tank,
    Pump,
    Valve,
    Motor,
    Fan,
    Damper,
    Bar,
    Progress,
    Battery,
    Kpi,
    PvArray,
    Inverter,
    Grid,
    PowerMeter,
    Irradiance,
    Weather,
    EnergyFlow,
    HvacZone,
    Setpoint,
    AirQuality,
    Dro,
    Jog,
    Knob,
    AlarmList,
    Table,
    BarChart,
    DonutChart,
    Image,
    StatusList,
    Parameters,
}

impl Kind {
    pub const ALL: [Self; 46] = [
        Self::Text,
        Self::Panel,
        Self::Button,
        Self::ButtonRail,
        Self::Numeric,
        Self::Status,
        Self::Toolpath,
        Self::VirtualControls,
        Self::Trend,
        Self::Gauge,
        Self::Climate,
        Self::Lighting,
        Self::Rectangle,
        Self::Ellipse,
        Self::Line,
        Self::Pipe,
        Self::Tank,
        Self::Pump,
        Self::Valve,
        Self::Motor,
        Self::Fan,
        Self::Damper,
        Self::Bar,
        Self::Progress,
        Self::Battery,
        Self::Kpi,
        Self::PvArray,
        Self::Inverter,
        Self::Grid,
        Self::PowerMeter,
        Self::Irradiance,
        Self::Weather,
        Self::EnergyFlow,
        Self::HvacZone,
        Self::Setpoint,
        Self::AirQuality,
        Self::Dro,
        Self::Jog,
        Self::Knob,
        Self::AlarmList,
        Self::Table,
        Self::BarChart,
        Self::DonutChart,
        Self::Image,
        Self::StatusList,
        Self::Parameters,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Panel => "Panel",
            Self::Button => "Button",
            Self::ButtonRail => "Button Rail",
            Self::Numeric => "Numeric value",
            Self::Status => "Status indicator",
            Self::Toolpath => "Toolpath",
            Self::VirtualControls => "Virtual controls",
            Self::Trend => "Trend",
            Self::Gauge => "Gauge",
            Self::Climate => "Climate",
            Self::Lighting => "Lighting",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Line => "Line",
            Self::Pipe => "Pipe",
            Self::Tank => "Tank",
            Self::Pump => "Pump",
            Self::Valve => "Valve",
            Self::Motor => "Motor",
            Self::Fan => "Fan",
            Self::Damper => "Damper",
            Self::Bar => "Role bar",
            Self::Progress => "Progress bar",
            Self::Battery => "Battery",
            Self::Kpi => "KPI",
            Self::PvArray => "PV array",
            Self::Inverter => "Inverter",
            Self::Grid => "Grid connection",
            Self::PowerMeter => "Power meter",
            Self::Irradiance => "Irradiance",
            Self::Weather => "Weather",
            Self::EnergyFlow => "Energy flow",
            Self::HvacZone => "HVAC zone",
            Self::Setpoint => "Setpoint",
            Self::AirQuality => "Air quality",
            Self::Dro => "Axis position (DRO)",
            Self::Jog => "Jog pad",
            Self::Knob => "Override knob",
            Self::AlarmList => "Alarm list",
            Self::Table => "Table",
            Self::BarChart => "Bar chart",
            Self::DonutChart => "Donut chart",
            Self::Image => "Image",
            Self::StatusList => "Status list",
            Self::Parameters => "Parameter list",
        }
    }

    /// Kinds that display one signal value; the others show static or sample content.
    /// Kinds whose value can be coloured against warning and alarm limits.
    pub fn takes_limits(self) -> bool {
        matches!(self, Self::Numeric | Self::Gauge | Self::Bar | Self::Progress | Self::Tank)
    }

    pub fn bindable(self) -> bool {
        !matches!(
            self,
            Self::Text
                | Self::Panel
                | Self::Button
                | Self::ButtonRail
                | Self::Toolpath
                | Self::VirtualControls
                | Self::Rectangle
                | Self::Ellipse
                | Self::Line
                | Self::Jog
                | Self::AlarmList
                | Self::Table
                | Self::EnergyFlow
                | Self::Image
                | Self::StatusList
                | Self::Parameters
        )
    }

    /// Shapes and process symbols are drawn without a card.
    pub fn frameless(self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::Rectangle
                | Self::Ellipse
                | Self::Line
                | Self::Pipe
                | Self::Tank
                | Self::Pump
                | Self::Valve
                | Self::Motor
                | Self::Fan
                | Self::Damper
                | Self::Image
        )
    }

    pub fn starts_untitled(self) -> bool {
        self == Self::Button || (self.frameless() && !matches!(self, Self::Text | Self::Tank))
    }

    pub fn default_size(self) -> (u32, u32) {
        match self {
            Self::Rectangle => (200, 120),
            Self::Ellipse => (120, 120),
            Self::Line => (200, 20),
            Self::Pipe => (240, 24),
            Self::Tank => (140, 220),
            Self::Pump | Self::Valve | Self::Motor | Self::Fan | Self::Damper => (90, 90),
            Self::Bar => (90, 220),
            Self::Progress => (260, 100),
            Self::Battery | Self::Kpi | Self::PvArray | Self::Inverter | Self::Grid => (220, 110),
            Self::PowerMeter | Self::Irradiance | Self::Weather | Self::AirQuality => (220, 110),
            Self::Setpoint => (220, 110),
            Self::HvacZone => (220, 130),
            Self::EnergyFlow => (360, 280),
            Self::Dro => (260, 190),
            Self::Jog => (200, 200),
            Self::Knob => (160, 170),
            Self::AlarmList | Self::Table => (480, 180),
            Self::BarChart | Self::DonutChart => (300, 200),
            Self::Image => (320, 200),
            Self::StatusList => (220, 130),
            Self::Parameters => (380, 300),
            _ => (300, 165),
        }
    }

    pub fn minimum_size(self) -> (u32, u32) {
        match self {
            Self::Button => (32, 32),
            Self::Line | Self::Pipe => (16, 8),
            Self::Rectangle | Self::Ellipse | Self::Image => (16, 16),
            Self::Pump | Self::Valve | Self::Motor | Self::Fan | Self::Damper => (32, 32),
            Self::Tank | Self::Bar => (48, 80),
            Self::Progress => (100, 48),
            // A line of text, a status pill and a value fit a slim row (Studio 0.999.207).
            Self::Text => (24, 20),
            Self::Status => (80, 28),
            Self::Numeric => (100, 56),
            Self::StatusList => (100, 40),
            Self::Panel | Self::ButtonRail => (120, 90),
            Self::Toolpath | Self::VirtualControls | Self::Trend | Self::Gauge => (120, 90),
            Self::Climate | Self::Lighting => (120, 90),
            _ => (100, 70),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonMargins {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

impl ButtonMargins {
    pub fn uniform(value: u32) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonAlignment {
    #[default]
    Center,
    Top,
    Bottom,
    Left,
    Right,
    None,
}

impl ButtonAlignment {
    pub fn is_center(&self) -> bool {
        *self == Self::Center
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonPosition {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PanelAction {
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
    #[serde(default)]
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "ButtonAlignment::is_center")]
    pub alignment: ButtonAlignment,
    // Tables last: the project file is TOML, which cannot have a value after a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margins: Option<ButtonMargins>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ButtonPosition>,
    /// What the button writes to the PLC through the HMI gateway, besides any panel it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Command>,
}

/// How a button writes its variable.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    /// Writes TRUE.
    #[default]
    Set,
    /// Writes FALSE.
    Reset,
    /// Writes the opposite of the current value.
    Toggle,
    /// TRUE while the button is held, FALSE when it is released.
    Momentary,
    /// Writes the command's value.
    Value,
}

impl CommandKind {
    pub const ALL: [Self; 5] = [Self::Set, Self::Reset, Self::Toggle, Self::Momentary, Self::Value];

    pub fn label(self) -> &'static str {
        match self {
            Self::Set => "Set (TRUE)",
            Self::Reset => "Reset (FALSE)",
            Self::Toggle => "Toggle",
            Self::Momentary => "Momentary (TRUE while held)",
            Self::Value => "Write value",
        }
    }
}

/// A write a button makes. The gateway writes only what a design declares this way.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub path: String,
    pub kind: CommandKind,
    /// The value of a `Value` command, as typed (for example 21.5 or TRUE).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The HMI asks the operator to confirm before writing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    /// The role the write needs when the design has operator login; none: the design's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Role>,
}

impl Command {
    /// A command still being set up (no variable yet) is valid but writes nothing.
    pub fn valid(&self) -> bool {
        valid_text(&self.path, 160) && valid_text(&self.value, 64)
    }

    /// Whether the command names a variable (and a value, for `Value`).
    pub fn complete(&self) -> bool {
        !self.path.trim().is_empty()
            && (self.kind != CommandKind::Value || !self.value.trim().is_empty())
    }
}

impl PanelAction {
    pub fn help_text(&self) -> Option<&str> {
        let tooltip = self.tooltip.trim();
        let target = self.target.trim();
        if !tooltip.is_empty() {
            Some(tooltip)
        } else if self.label.trim().is_empty() && !target.is_empty() {
            Some(target)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RailLayout {
    #[default]
    Auto,
    Top,
    Bottom,
    Left,
    Right,
    Free,
}

impl RailLayout {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Top,
        Self::Bottom,
        Self::Left,
        Self::Right,
        Self::Free,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic slots",
            Self::Top => "Vertical · from top",
            Self::Bottom => "Vertical · from bottom",
            Self::Left => "Horizontal · from left",
            Self::Right => "Horizontal · from right",
            Self::Free => "Free placement",
        }
    }

    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    pub fn button_is_free(self, alignment: ButtonAlignment) -> bool {
        self == Self::Free || (self == Self::Auto && alignment == ButtonAlignment::None)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub kind: Kind,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub binding: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sample: String,
    /// Shown after the value, for example °C (Numeric only). Plain values stay before the
    /// tables below: the project file is TOML, which cannot have a value after a table.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// Digits after the decimal point when the value is a number (Studio 0.999.207); none
    /// shows the value as the PLC gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// The alarm list also shows the PLC's alarm configuration (Alarm list only, Studio
    /// 0.999.196): Studio keeps its rows marked `plc` in step with the configuration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plc_alarms: bool,
    /// The parameter list also loads and saves the recipes of this definition on the PLC
    /// (Parameter list only, Studio 0.999.242): Studio keeps its rows marked `plc` in step with
    /// the Recipe Manager (load, save, the recipe loaded and the status).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plc_recipes: String,
    /// The value at which a pipe's flow moves at full speed, for example 100 (m³/h); empty
    /// moves at a steady speed (Pipe only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub flow_scale: String,
    /// A pipe with bends: its course through these points, in pixels from the widget's top
    /// left corner. Fewer than two draws a straight pipe (Pipe only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[u32; 2]>,
    /// The pipe is drawn as a ventilation duct: wider, with square ends (Pipe only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub duct: bool,
    /// The flow runs from the last point to the first for a positive value (Pipe only). Also
    /// set on a pipe that takes its flow from the equipment it is attached to.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse_flow: bool,
    /// Where this pipe crosses over another without a joint, from the widget's corner: drawn
    /// with a gap in the pipe below. Worked out when the design is shown, never edited.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bridges: Vec<[u32; 2]>,
    #[serde(default = "default_button_margin")]
    pub button_margin: u32,
    #[serde(default, skip_serializing_if = "RailLayout::is_auto")]
    pub rail_layout: RailLayout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<PanelAction>,
    #[serde(default, skip_serializing_if = "ImageData::is_empty")]
    pub image: ImageData,
    #[serde(default, skip_serializing_if = "ImageFit::is_contain")]
    pub image_fit: ImageFit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<DataRow>,
    /// The operator may type a new value for the bound variable (Numeric only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    /// Warning and alarm limits that colour the value (Numeric only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    /// Colours, border and corners instead of the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
}

/// A widget's own look; every empty field keeps the theme. Colours are hex, #rrggbb.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub border: String,
    /// Border width in pixels; 0 draws no border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u32>,
    /// Title and value text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub button_background: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub button_text: String,
}

impl Style {
    pub fn colors(&self) -> [&String; 5] {
        [&self.background, &self.border, &self.text, &self.button_background, &self.button_text]
    }

    /// Every colour is empty or #rgb/#rrggbb, and the sizes are sensible.
    pub fn valid(&self) -> bool {
        self.colors().iter().all(|c| c.is_empty() || parse_color(c).is_some())
            && self.border_width.is_none_or(|w| w <= 12)
            && self.radius.is_none_or(|r| r <= 60)
    }
}

/// A hex colour, #rgb, #rrggbb or #rrggbbaa, as red, green, blue and alpha.
pub fn parse_color(text: &str) -> Option<[u8; 4]> {
    let hex = text.trim().strip_prefix('#')?;
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    match digits.len() {
        3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17, 255]),
        6 | 8 => {
            let byte = |i: usize| digits[i] * 16 + digits[i + 1];
            Some([byte(0), byte(2), byte(4), if digits.len() == 8 { byte(6) } else { 255 }])
        }
        _ => None,
    }
}

/// Warning and alarm limits for a value, as text; empty means none. Beyond a warning limit
/// the value shows yellow, beyond an alarm limit red.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alarm_low: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warn_low: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warn_high: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alarm_high: String,
}

/// Where a value stands against its limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Normal,
    Warning,
    Alarm,
}

impl Limits {
    pub fn fields(&mut self) -> [(&'static str, &mut String); 4] {
        [
            ("Alarm low", &mut self.alarm_low),
            ("Warning low", &mut self.warn_low),
            ("Warning high", &mut self.warn_high),
            ("Alarm high", &mut self.alarm_high),
        ]
    }

    /// Every limit is a number or empty.
    pub fn valid(&self) -> bool {
        [&self.alarm_low, &self.warn_low, &self.warn_high, &self.alarm_high]
            .iter()
            .all(|text| text.trim().is_empty() || parse_number(text).is_some())
    }

    /// The level of `value`; text that is not a number, and limits that are not, are normal.
    pub fn level(&self, value: &str) -> Level {
        let Some(number) = parse_number(value) else {
            return Level::Normal;
        };
        let limit = parse_number;
        let below = |text: &str| limit(text).is_some_and(|l| number < l);
        let above = |text: &str| limit(text).is_some_and(|l| number > l);
        if below(&self.alarm_low) || above(&self.alarm_high) {
            Level::Alarm
        } else if below(&self.warn_low) || above(&self.warn_high) {
            Level::Warning
        } else {
            Level::Normal
        }
    }
}

/// Limits for a value an operator types. Empty means no limit. Kept as text so a design
/// compares exactly; the gateway parses them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub min: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub max: String,
    /// The HMI shows a numeric keypad, for touch panels.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keypad: bool,
    /// The HMI shows a slider between the minimum and maximum (both needed).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slider: bool,
    /// The step of the slider, for example 0.5; empty slides freely.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub step: String,
    /// A secret such as a PIN: typed as ●●●●, never shown, published or logged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub password: bool,
    /// The characters the operator may type, for example 0123456789; empty allows a number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub allowed: String,
    /// The value is a TIME: typed as 30s, 2m, T#1m30s or seconds, limits likewise, and
    /// written as T#<ms>ms.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time: bool,
    /// The role a value needs when the design has operator login; none: the design's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Role>,
    /// Named values the operator picks from instead of typing, such as Auto = 0, Manual = 1.
    /// A table array, so it stays last (TOML).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<InputOption>,
}

/// One choice of an operator input: what the operator sees and the value written.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InputOption {
    pub label: String,
    pub value: String,
}

/// The most points (bends plus ends) one pipe has.
pub const MAX_PIPE_POINTS: usize = 32;

/// The most choices one operator input offers.
pub const MAX_INPUT_OPTIONS: usize = 16;

/// A time in milliseconds from what an operator types or a PLC shows: T#1m30s, TIME#500ms,
/// 2m, 1.5s, 1h, 5000.000 ms, or a plain number of seconds. Units d, h, m, s and ms may be
/// combined; the result must be a whole, non-negative number of milliseconds.
pub fn parse_time_ms(text: &str) -> Option<i64> {
    let lower: String = text
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .collect();
    let body = lower.strip_prefix("time#").or_else(|| lower.strip_prefix("t#")).unwrap_or(&lower);
    if body.is_empty() || body.len() > 32 {
        return None;
    }
    let total = if let Ok(seconds) = body.replace(',', ".").parse::<f64>() {
        seconds * 1000.0
    } else {
        let mut total = 0.0;
        let mut rest = body;
        while !rest.is_empty() {
            let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
            if digits == 0 {
                return None;
            }
            let number: f64 = rest[..digits].replace(',', ".").parse().ok()?;
            rest = &rest[digits..];
            let (scale, length) = if rest.starts_with("ms") {
                (1.0, 2)
            } else {
                match rest.chars().next()? {
                    'd' => (86_400_000.0, 1),
                    'h' => (3_600_000.0, 1),
                    'm' => (60_000.0, 1),
                    's' => (1000.0, 1),
                    _ => return None,
                }
            };
            total += number * scale;
            rest = &rest[length..];
        }
        total
    };
    let ms = total.round();
    (total.is_finite() && total >= 0.0 && (total - ms).abs() < 1e-6 && ms <= 1e15).then_some(ms as i64)
}

/// A time as the HMI shows it: T#1h30m, T#1m30s, T#500ms, T#0s.
pub fn time_text(ms: i64) -> String {
    if ms == 0 {
        return "T#0s".into();
    }
    let mut text = String::from("T#");
    if ms < 0 {
        text.push('-');
    }
    let mut rest = ms.unsigned_abs();
    for (unit, size) in [("d", 86_400_000), ("h", 3_600_000), ("m", 60_000), ("s", 1000), ("ms", 1)] {
        if rest >= size {
            text.push_str(&format!("{}{unit}", rest / size));
            rest %= size;
        }
    }
    text
}

/// A number as an operator or a PLC writes it, with a decimal point or a decimal comma.
pub fn parse_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// How a secret is shown instead of its value in logs and messages (plain ASCII, so every
/// font has it).
pub const MASK: &str = "****";

impl Input {
    fn limit(&self, text: &str) -> Result<Option<f64>, ()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        if self.time {
            return parse_time_ms(text).map(|ms| Some(ms as f64)).ok_or(());
        }
        parse_number(text).map(Some).ok_or(())
    }

    /// Both limits are numbers (or times) or empty, and the minimum is not above the maximum.
    pub fn valid(&self) -> bool {
        valid_text(&self.min, 32)
            && valid_text(&self.max, 32)
            && (!self.time || (self.options.is_empty() && !self.password && !self.slider))
            && match (self.limit(&self.min), self.limit(&self.max)) {
                (Ok(Some(min)), Ok(Some(max))) => min <= max,
                (Ok(_), Ok(_)) => true,
                _ => false,
            }
    }

    /// The typed value, trimmed, when it is a number within the limits.
    pub fn check(&self, value: &str) -> Result<String, String> {
        let value = value.trim();
        // With choices, only their values are written.
        if !self.options.is_empty() {
            return self
                .options
                .iter()
                .find(|option| option.value.trim() == value.replace(',', ".") || option.value.trim() == value)
                .map(|option| option.value.trim().replace(',', "."))
                .ok_or_else(|| procerion_i18n::tr("The value is not one of the choices.").to_owned());
        }
        if self.time {
            return self.check_time(value);
        }
        // A secret is never repeated in a message.
        let shown = if self.password { procerion_i18n::tr("The value") } else { value };
        if !self.allowed.is_empty() && value.chars().any(|c| !self.allows(c)) {
            return Err(procerion_i18n::format("{} has characters that are not allowed ({}).", &[shown, &self.allowed]));
        }
        // A decimal comma is a decimal point: the PLC gets 17.9 for 17,9.
        let value = value.replace(',', ".");
        let value = value.as_str();
        let number = parse_number(value).ok_or_else(|| procerion_i18n::format("{} is not a number.", &[shown]))?;
        // Limits that are not numbers refuse every value rather than allow any.
        let invalid = || procerion_i18n::tr("The HMI's limits for this value are invalid.").to_owned();
        let (min, max) = (self.limit(&self.min).map_err(|()| invalid())?, self.limit(&self.max).map_err(|()| invalid())?);
        if min.zip(max).is_some_and(|(min, max)| min > max) {
            return Err(invalid());
        }
        if min.is_some_and(|min| number < min) {
            return Err(procerion_i18n::format("{} is below the minimum {}.", &[shown, self.min.trim()]));
        }
        if max.is_some_and(|max| number > max) {
            return Err(procerion_i18n::format("{} is above the maximum {}.", &[shown, self.max.trim()]));
        }
        Ok(value.to_owned())
    }

    /// A TIME the operator typed, within the limits, as T#<ms>ms.
    fn check_time(&self, value: &str) -> Result<String, String> {
        let ms = parse_time_ms(value)
            .ok_or_else(|| procerion_i18n::format("{} is not a time (for example 30s, 2m or T#1m30s).", &[value]))?;
        let invalid = || procerion_i18n::tr("The HMI's limits for this value are invalid.").to_owned();
        let (min, max) = (self.limit(&self.min).map_err(|()| invalid())?, self.limit(&self.max).map_err(|()| invalid())?);
        if min.zip(max).is_some_and(|(min, max)| min > max) {
            return Err(invalid());
        }
        if min.is_some_and(|min| (ms as f64) < min) {
            return Err(procerion_i18n::format("{} is below the minimum {}.", &[value, self.min.trim()]));
        }
        if max.is_some_and(|max| (ms as f64) > max) {
            return Err(procerion_i18n::format("{} is above the maximum {}.", &[value, self.max.trim()]));
        }
        Ok(format!("T#{ms}ms"))
    }

    /// The label of the choice whose value is `value` (compared as numbers when both are).
    pub fn option_label(&self, value: &str) -> Option<&str> {
        let number = parse_number(value);
        self.options
            .iter()
            .find(|option| {
                option.value.trim() == value.trim()
                    || number.is_some() && parse_number(&option.value) == number
            })
            .map(|option| option.label.as_str())
    }

    /// The slider's range and step, when the input has a slider and both limits.
    pub fn slider_range(&self) -> Option<(f64, f64, Option<f64>)> {
        if !self.slider || !self.options.is_empty() || self.password {
            return None;
        }
        let (min, max) = (parse_number(&self.min)?, parse_number(&self.max)?);
        (min < max).then(|| (min, max, parse_number(&self.step).filter(|step| *step > 0.)))
    }

    /// The keys of the numeric keypad: digits, and the sign and decimal point unless the
    /// allowed characters leave them out.
    pub fn keys(&self) -> Vec<char> {
        "789456123-0.".chars().filter(|c| self.allowed.is_empty() || self.allows(*c)).collect()
    }

    /// Whether the allowed characters include `c`; a decimal point and comma count as one.
    fn allows(&self, c: char) -> bool {
        self.allowed.contains(c)
            || (c == ',' && self.allowed.contains('.'))
            || (c == '.' && self.allowed.contains(','))
    }

    /// The range for the operator, for example `10 – 30`, `≥ 10` or empty.
    pub fn range_text(&self) -> String {
        match (self.min.trim(), self.max.trim()) {
            ("", "") => String::new(),
            (min, "") => format!("≥ {min}"),
            ("", max) => format!("≤ {max}"),
            (min, max) => format!("{min} – {max}"),
        }
    }
}

pub const MAX_DATA_ROWS: usize = 16;
/// The PLC alarms an alarm list shows at most (Studio 0.999.196).
pub const MAX_PLC_ALARMS: usize = 512;
/// The branches of an Energy flow widget, in the order of its rows and of its `|` text.
pub const ENERGY_BRANCHES: [&str; 4] = ["Solar / PV", "Battery", "Grid", "Load"];

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    #[default]
    High,
    Medium,
    Low,
    Info,
}

impl Severity {
    pub const ALL: [Self; 4] = [Self::High, Self::Medium, Self::Low, Self::Info];

    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Medium => "Medium",
            Self::Low => "Low",
            Self::Info => "Info",
        }
    }

    fn is_high(&self) -> bool {
        *self == Self::High
    }
}

/// One line of a table or one alarm definition. An alarm is active while its signal is on.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataRow {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub binding: String,
    /// The unit after the value; the text on the button of a Button row.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "Severity::is_high")]
    pub severity: Severity,
    /// What a row of a parameter list does (Parameter list only).
    #[serde(default, skip_serializing_if = "ParameterKind::is_value")]
    pub kind: ParameterKind,
    /// The HMI asks before switching (Switch rows only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    /// Rounds the shown value of a table, Value or Number row (Studio 0.999.379); none: as the
    /// PLC gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// An alarm of the PLC's alarm configuration (Alarm list only): bound to
    /// `<instance>.Alarm_<Name>_Active`; its state is the PLC's (`_Unacked`), and acknowledging
    /// writes `_Ack`. Studio adds and removes these rows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plc: bool,
    /// The role a Switch or Button row's write needs when the design has operator login
    /// (a Number or Time row keeps it in its input); none: the design's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Role>,
    /// Limits and choices of a Number or Time row. A table, so it stays last (TOML).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    /// The label in other languages, by language code (`de`, `fr`, …), for example the
    /// translated messages of PLC alarms (Studio 0.999.197). A table, so it stays last.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
}

/// Languages a row's label is given in at most, besides its own.
pub const MAX_LABEL_LANGUAGES: usize = 16;

/// A language code: two or three lowercase letters, optionally with a region (`pt-BR`).
pub fn valid_language(code: &str) -> bool {
    let (language, region) = match code.split_once('-') {
        Some((language, region)) => (language, Some(region)),
        None => (code, None),
    };
    (2..=3).contains(&language.len())
        && language.bytes().all(|b| b.is_ascii_lowercase())
        && region.is_none_or(|region| {
            (2..=8).contains(&region.len()) && region.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// The text of `labels` for `language` (`nb-NO`, `de`, …): the exact code, else the language
/// without its region; `no`/`nn` count as `nb`. None when there is none.
pub fn label_for<'a>(labels: &'a BTreeMap<String, String>, language: &str) -> Option<&'a str> {
    let language = language.trim().replace('_', "-");
    if language.is_empty() || labels.is_empty() {
        return None;
    }
    let base = language.split('-').next().unwrap_or_default().to_ascii_lowercase();
    let base = if base == "no" || base == "nn" { "nb".to_owned() } else { base };
    let found = |code: &str| {
        labels
            .iter()
            .find(|(key, text)| key.eq_ignore_ascii_case(code) && !text.trim().is_empty())
            .map(|(_, text)| text.as_str())
    };
    found(&language).or_else(|| found(&base))
}

/// A row of a parameter list.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterKind {
    /// Shows the value, read only.
    #[default]
    Value,
    /// A number the operator sets (with limits, or choices such as Auto = 0).
    Number,
    /// A TIME the operator sets, typed as 30s, 2m or T#1m30s.
    Time,
    /// On/off: a tap switches the BOOL.
    Switch,
    /// TRUE while held, FALSE when released, for example Learn or Reset.
    Button,
    /// A group heading; no variable.
    Heading,
}

impl ParameterKind {
    pub const ALL: [Self; 6] = [Self::Heading, Self::Value, Self::Number, Self::Time, Self::Switch, Self::Button];

    pub fn label(self) -> &'static str {
        match self {
            Self::Value => "Value (read only)",
            Self::Number => "Number",
            Self::Time => "Time",
            Self::Switch => "On/off",
            Self::Button => "Button (while held)",
            Self::Heading => "Heading",
        }
    }

    fn is_value(&self) -> bool {
        *self == Self::Value
    }
}

/// The most rows of a parameter list.
pub const MAX_PARAMETER_ROWS: usize = 32;

impl DataRow {
    /// The label as shown in `language`: its translation, else the label itself.
    pub fn label_in(&self, language: &str) -> &str {
        label_for(&self.labels, language).unwrap_or(&self.label)
    }

    /// The variable an operator may type a value for, with its limits (Number and Time rows).
    pub fn parameter_input(&self) -> Option<(&str, &Input)> {
        let path = self.binding.trim();
        if !matches!(self.kind, ParameterKind::Number | ParameterKind::Time) || path.is_empty() {
            return None;
        }
        self.input.as_ref().map(|input| (path, input))
    }

    /// The write a Switch or Button row makes.
    pub fn parameter_command(&self) -> Option<Command> {
        let path = self.binding.trim();
        let kind = match self.kind {
            ParameterKind::Switch => CommandKind::Toggle,
            ParameterKind::Button => CommandKind::Momentary,
            _ => return None,
        };
        (!path.is_empty()).then(|| Command {
            path: path.to_owned(),
            kind,
            value: String::new(),
            confirm: self.confirm && self.kind == ParameterKind::Switch,
            level: self.level,
        })
    }

    fn valid_parameter(&self, list: bool) -> bool {
        if !list {
            return self.kind == ParameterKind::Value && !self.confirm && self.input.is_none() && self.level.is_none();
        }
        if self.level.is_some() && !matches!(self.kind, ParameterKind::Switch | ParameterKind::Button) {
            return false;
        }
        (!self.confirm || self.kind == ParameterKind::Switch)
            && match (&self.input, self.kind) {
                (None, _) => true,
                (Some(input), ParameterKind::Number) => input.valid() && !input.time && !input.password,
                (Some(input), ParameterKind::Time) => input.valid() && input.time,
                // Names for the values a read-only row shows, such as a recipe's number.
                (Some(input), ParameterKind::Value) => input.valid() && !input.options.is_empty() && !input.time && !input.password,
                _ => false,
            }
    }
}

fn default_button_margin() -> u32 {
    2
}

impl Preset {
    pub fn builtin(kind: Kind) -> Self {
        Self {
            kind,
            title: if kind.starts_untitled() {
                String::new()
            } else {
                kind.label().into()
            },
            binding: String::new(),
            sample: String::new(),
            plc_alarms: false,
            plc_recipes: String::new(),
            button_margin: default_button_margin(),
            rail_layout: RailLayout::Auto,
            actions: if kind == Kind::Button {
                vec![PanelAction {
                    label: "Button".into(),
                    ..Default::default()
                }]
            } else {
                Vec::new()
            },
            image: ImageData::default(),
            image_fit: ImageFit::default(),
            rows: Vec::new(),
            input: None,
            unit: String::new(),
            decimals: None,
            flow_scale: String::new(),
            points: Vec::new(),
            duct: false,
            reverse_flow: false,
            bridges: Vec::new(),
            limits: None,
            style: None,
        }
    }

    pub fn default_sample(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Numeric => Some("42.8"),
            Kind::Gauge => Some("72%"),
            Kind::Status => Some("Ready"),
            Kind::Climate => Some("22.5 °C  ·  650 ppm CO₂"),
            Kind::Lighting => Some("On  ·  75%"),
            Kind::Pipe | Kind::Pump | Kind::Valve | Kind::Motor | Kind::Fan | Kind::Damper => {
                Some("On")
            }
            Kind::Tank => Some("63%"),
            Kind::Bar => Some("42%"),
            Kind::Progress => Some("68%"),
            Kind::Battery => Some("72%"),
            Kind::Knob => Some("80%"),
            Kind::DonutChart => Some("72%"),
            Kind::Kpi => Some("96.4 kW | −12 % vs. last week"),
            Kind::PvArray => Some("42.8 kW | Today 318.6 kWh"),
            Kind::Inverter => Some("143.2 kW | Efficiency 98.4 %"),
            Kind::Grid => Some("−77.4 kW | Exporting"),
            Kind::PowerMeter => Some("351.2 kW | 79 % of capacity"),
            Kind::Irradiance => Some("812 W/m²"),
            Kind::Weather => Some("14.2 °C | Wind 3.4 m/s"),
            Kind::HvacZone => Some("21.6 °C | Setpoint 21.0 °C"),
            Kind::Setpoint => Some("21.0 °C"),
            Kind::AirQuality => Some("650 ppm CO₂ | Good"),
            Kind::Dro => Some("X +320.000 | Y −120.500 | Z +85.250"),
            Kind::EnergyFlow => Some("428.6 kW | 308.0 kW | −77.4 kW | 351.2 kW"),
            Kind::StatusList => Some("Running=on | Automatic=off | No active alarms=on"),
            _ => None,
        }
    }

    pub fn sample_value(&self) -> Option<&str> {
        self.default_sample().map(|default| {
            if self.sample.trim().is_empty() {
                default
            } else {
                self.sample.as_str()
            }
        })
    }

    fn valid(&self) -> bool {
        self.title.chars().count() <= 80
            && self.binding.chars().count() <= 160
            && !self.title.chars().any(char::is_control)
            && !self.binding.chars().any(char::is_control)
            && self.sample.chars().count() <= MAX_SAMPLE_CHARS
            && !self.sample.chars().any(char::is_control)
            && self
                .input
                .as_ref()
                .is_none_or(|input| {
                    self.kind == Kind::Numeric
                        && valid_text(&input.min, 32)
                        && valid_text(&input.max, 32)
                        && valid_text(&input.allowed, 32)
                        && valid_text(&input.step, 32)
                        && input.options.len() <= MAX_INPUT_OPTIONS
                        && input
                            .options
                            .iter()
                            .all(|option| valid_text(&option.label, 32) && valid_text(&option.value, 32))
                })
            && valid_text(&self.unit, 16)
            && (self.unit.is_empty() || self.kind == Kind::Numeric)
            && valid_text(&self.flow_scale, 32)
            && self.style.as_ref().is_none_or(Style::valid)
            && (self.flow_scale.is_empty() || self.kind == Kind::Pipe)
            && self.points.len() <= MAX_PIPE_POINTS
            && (self.points.is_empty() || self.kind == Kind::Pipe)
            && (!self.duct || self.kind == Kind::Pipe)
            && (!self.reverse_flow || self.kind == Kind::Pipe)
            && (self.bridges.is_empty() || self.kind == Kind::Pipe)
            && self.bridges.len() <= MAX_PIPE_POINTS * 2
            && self.limits.as_ref().is_none_or(|limits| {
                self.kind.takes_limits()
                    && [&limits.alarm_low, &limits.warn_low, &limits.warn_high, &limits.alarm_high]
                        .iter()
                        .all(|text| valid_text(text, 32))
            })
            && self.image.valid()
            && (self.image.is_empty() || self.kind == Kind::Image)
            && (!self.plc_alarms || self.kind == Kind::AlarmList)
            && self.rows.iter().filter(|row| row.plc).count() <= MAX_PLC_ALARMS
            && (self.plc_recipes.is_empty() || self.kind == Kind::Parameters)
            && valid_text(&self.plc_recipes, 64)
            && self.rows.iter().all(|row| !row.plc || matches!(self.kind, Kind::AlarmList | Kind::Parameters))
            && self.rows.iter().filter(|row| !row.plc).count()
                <= match self.kind {
                    Kind::Table | Kind::AlarmList | Kind::StatusList => MAX_DATA_ROWS,
                    Kind::Parameters => MAX_PARAMETER_ROWS,
                    Kind::EnergyFlow => ENERGY_BRANCHES.len(),
                    _ => 0,
                }
            && self.rows.iter().all(|row| {
                valid_text(&row.label, if row.plc { 200 } else { 64 })
                    && row.labels.len() <= MAX_LABEL_LANGUAGES
                    && row.labels.iter().all(|(code, text)| {
                        valid_language(code) && valid_text(text, if row.plc { 200 } else { 64 })
                    })
                    && valid_text(&row.binding, 160)
                    && valid_text(&row.unit, 16)
                    && row.valid_parameter(self.kind == Kind::Parameters)
            })
            && self.button_margin <= 24
            && self.actions.len()
                <= match self.kind {
                    Kind::Button => 1,
                    Kind::ButtonRail => 8,
                    _ => 0,
                }
            && self.actions.iter().all(|action| {
                valid_text(&action.label, 64)
                    && valid_text(&action.tooltip, 160)
                    && valid_text(&action.target, 64)
                    && action
                        .icon
                        .as_deref()
                        .is_none_or(crate::visu_lucide::contains)
                    && action
                        .width
                        .is_none_or(|value| (16..=1920).contains(&value))
                    && action
                        .height
                        .is_none_or(|value| (16..=1080).contains(&value))
                    && action.margins.is_none_or(|m| {
                        [m.left, m.right, m.top, m.bottom]
                            .into_iter()
                            .all(|value| value <= 24)
                    })
                    && action.command.as_ref().is_none_or(Command::valid)
            })
    }
}

fn valid_text(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_aspect: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layout_locked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub panel: String,
    /// With live values the widget is shown only while this signal is on (a BOOL).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub visible_when: String,
    pub preset: Preset,
}

impl Widget {
    pub fn new(preset: Preset, index: usize, canvas: Canvas) -> Self {
        let (width, height) = canvas.dimensions();
        let columns = (width / 325) as usize;
        let rows = (height / 190) as usize;
        let (widget_width, widget_height) = preset.kind.default_size();
        let x = 20 + (index % columns) as u32 * 325;
        let y = 20 + (index / columns % rows) as u32 * 190;
        Self {
            preset,
            panel: String::new(),
            x: x.min(width.saturating_sub(widget_width)),
            y: y.min(height.saturating_sub(widget_height)),
            width: widget_width,
            height: widget_height,
            locked_aspect: None,
            layout_locked: false,
            hidden: false,
            visible_when: String::new(),
        }
    }

    pub fn minimum_size(&self) -> (u32, u32) {
        self.preset.kind.minimum_size()
    }

    pub fn resize(&mut self, width: i32, height: i32, canvas: Canvas) {
        let (canvas_width, canvas_height) = canvas.dimensions();
        let (min_width, min_height) = self.minimum_size();
        let (max_width, max_height) = (canvas_width - self.x, canvas_height - self.y);
        let (mut width, mut height) = (f64::from(width), f64::from(height));
        if let Some([base_width, base_height]) = self.locked_aspect {
            let (base_width, base_height) = (f64::from(base_width), f64::from(base_height));
            let min_scale =
                (f64::from(min_width) / base_width).max(f64::from(min_height) / base_height);
            let max_scale =
                (f64::from(max_width) / base_width).min(f64::from(max_height) / base_height);
            if min_scale <= max_scale {
                let dx = (width - f64::from(self.width)).abs() / base_width;
                let dy = (height - f64::from(self.height)).abs() / base_height;
                let scale = if dx >= dy {
                    width / base_width
                } else {
                    height / base_height
                };
                let scale = scale.clamp(min_scale, max_scale);
                width = base_width * scale;
                height = base_height * scale;
            }
        }
        self.width = (width.round() as u32).clamp(min_width, max_width);
        self.height = (height.round() as u32).clamp(min_height, max_height);
    }

    pub fn visible_in(&self, active_panel: &str) -> bool {
        !self.hidden && (self.panel.trim().is_empty() || self.panel.trim() == active_panel)
    }

    /// Whether the widget is shown for these values: always without a visibility signal or
    /// with sample data, otherwise only while the signal is on.
    pub fn shown_with(&self, signals: &dyn crate::visu_native::SignalSource) -> bool {
        let path = self.visible_when.trim();
        if path.is_empty() || !signals.live() {
            return true;
        }
        match signals.signal(path) {
            crate::visu_native::WidgetSignal::Text(text) => crate::visu_widgets::state_on(text) == Some(true),
            _ => false,
        }
    }

    /// Turns a straight pipe into an L-shaped one: in at the left, a bend at the top right,
    /// out at the bottom; the widget grows to fit.
    pub fn bend_pipe(&mut self, canvas: Canvas) {
        let (width, height) = canvas.dimensions();
        self.width = self.width.max(160).min(width.saturating_sub(self.x));
        self.height = self.height.max(160).min(height.saturating_sub(self.y));
        let inset = 10;
        self.preset.points = vec![
            [inset, inset],
            [self.width - inset, inset],
            [self.width - inset, self.height - inset],
        ];
    }

    /// Where pipes attach, on the canvas: the middle of each side of a pump, valve, tank,
    /// fan, damper or motor, and the points (or ends) of a pipe.
    pub fn connection_points(&self) -> Vec<[i32; 2]> {
        let (x, y, w, h) = (self.x as i32, self.y as i32, self.width as i32, self.height as i32);
        match self.preset.kind {
            Kind::Pump | Kind::Valve | Kind::Fan | Kind::Damper | Kind::Motor | Kind::Tank => {
                vec![[x, y + h / 2], [x + w, y + h / 2], [x + w / 2, y], [x + w / 2, y + h]]
            }
            Kind::Pipe if self.preset.points.len() >= 2 => self
                .preset
                .points
                .iter()
                .map(|[px, py]| [x + *px as i32, y + *py as i32])
                .collect(),
            Kind::Pipe if w >= h => vec![[x, y + h / 2], [x + w, y + h / 2]],
            Kind::Pipe => vec![[x + w / 2, y], [x + w / 2, y + h]],
            _ => Vec::new(),
        }
    }

    /// Moves point `index` of a pipe to `absolute` (canvas pixels); the widget then moves
    /// and resizes to fit its whole course with a margin, so a point may leave the old frame.
    pub fn set_pipe_point(&mut self, index: usize, absolute: [i32; 2], canvas: Canvas) {
        let (x, y) = (self.x as i32, self.y as i32);
        let mut course: Vec<[i32; 2]> = self
            .preset
            .points
            .iter()
            .map(|[px, py]| [x + *px as i32, y + *py as i32])
            .collect();
        if let Some(point) = course.get_mut(index) {
            *point = absolute;
        }
        self.fit_pipe(&course, canvas);
    }

    /// The pipe's course in canvas pixels (its points from the widget's corner, moved by its place).
    pub fn pipe_course(&self) -> Vec<[i32; 2]> {
        let (x, y) = (self.x as i32, self.y as i32);
        self.preset.points.iter().map(|[px, py]| [x + *px as i32, y + *py as i32]).collect()
    }

    /// Places the pipe around `course` (canvas pixels) with a margin of 10.
    fn fit_pipe(&mut self, course: &[[i32; 2]], canvas: Canvas) {
        let (width, height) = canvas.dimensions();
        let (width, height) = (width as i32, height as i32);
        let margin = 10;
        let clamp = |[px, py]: [i32; 2]| [px.clamp(0, width), py.clamp(0, height)];
        let course: Vec<[i32; 2]> = course.iter().map(|p| clamp(*p)).collect();
        let (min_x, max_x) = course.iter().fold((i32::MAX, i32::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (min_y, max_y) = course.iter().fold((i32::MAX, i32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let left = (min_x - margin).max(0);
        let top = (min_y - margin).max(0);
        let (minimum_width, minimum_height) = self.minimum_size();
        let right = (max_x + margin).min(width).max(left + minimum_width as i32);
        let bottom = (max_y + margin).min(height).max(top + minimum_height as i32);
        self.x = left as u32;
        self.y = top as u32;
        self.width = (right - left) as u32;
        self.height = (bottom - top) as u32;
        self.preset.points = course.iter().map(|[px, py]| [(px - left) as u32, (py - top) as u32]).collect();
    }

    /// Keeps a pipe's points inside the widget after it was resized.
    pub fn clamp_points(&mut self) {
        let (width, height) = (self.width, self.height);
        for point in &mut self.preset.points {
            point[0] = point[0].min(width);
            point[1] = point[1].min(height);
        }
    }

    pub fn move_by(&mut self, x: i32, y: i32, canvas: Canvas) {
        let (width, height) = canvas.dimensions();
        self.x = (self.x as i32 + x).clamp(0, (width - self.width) as i32) as u32;
        self.y = (self.y as i32 + y).clamp(0, (height - self.height) as i32) as u32;
    }
}

/// Where each pipe without a binding of its own takes its flow from: a pump or fan one of its
/// ends is attached to (its binding, the flow running away from it), or a pipe it is T-joined to
/// that has a flow (the flow running away from the joint). `None` for every other widget.
/// Worked out when the design is shown, exported or served; the project keeps no such link.
pub fn attached_flows(design: &Design) -> Vec<Option<(String, bool)>> {
    let mut flows: Vec<Option<(String, bool)>> = vec![None; design.widgets.len()];
    let ends = |widget: &Widget| -> Option<([i32; 2], [i32; 2])> {
        let points = widget.connection_points();
        Some((*points.first()?, *points.last()?))
    };
    let open: Vec<usize> = design
        .widgets
        .iter()
        .enumerate()
        .filter(|(_, w)| w.preset.kind == Kind::Pipe && w.preset.binding.trim().is_empty())
        .map(|(index, _)| index)
        .collect();
    // From the equipment that drives the flow.
    for &index in &open {
        let Some((first, last)) = ends(&design.widgets[index]) else { continue };
        for driver in &design.widgets {
            if !matches!(driver.preset.kind, Kind::Pump | Kind::Fan) || driver.preset.binding.trim().is_empty() {
                continue;
            }
            let points = driver.connection_points();
            if points.contains(&first) {
                flows[index] = Some((driver.preset.binding.clone(), false));
                break;
            }
            if points.contains(&last) {
                flows[index] = Some((driver.preset.binding.clone(), true));
                break;
            }
        }
    }
    // Onward through the joints, a few steps at most.
    for _ in 0..design.widgets.len().min(32) {
        let mut changed = false;
        for &index in &open {
            if flows[index].is_some() {
                continue;
            }
            let Some((first, last)) = ends(&design.widgets[index]) else { continue };
            let found = design.widgets.iter().enumerate().find_map(|(other, widget)| {
                if other == index || widget.preset.kind != Kind::Pipe {
                    return None;
                }
                let binding = match &flows[other] {
                    Some((binding, _)) => binding.clone(),
                    None if !widget.preset.binding.trim().is_empty() => widget.preset.binding.clone(),
                    None => return None,
                };
                let points = widget.connection_points();
                if points.contains(&first) {
                    Some((binding, false))
                } else if points.contains(&last) {
                    Some((binding, true))
                } else {
                    None
                }
            });
            if found.is_some() {
                flows[index] = found;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    flows
}

impl Widget {
    /// The widget as shown, with a flow taken from attached equipment (see `attached_flows`).
    pub fn with_flow(&self, flow: &Option<(String, bool)>) -> std::borrow::Cow<'_, Widget> {
        match flow {
            Some((binding, reverse)) => {
                let mut widget = self.clone();
                widget.preset.binding = binding.clone();
                widget.preset.reverse_flow ^= *reverse;
                std::borrow::Cow::Owned(widget)
            }
            None => std::borrow::Cow::Borrowed(self),
        }
    }
}

impl Design {
    /// The design as shown, exported and served: pipes take their flow from the equipment they
    /// are attached to, and a pipe that crosses over another gets its bridges.
    pub fn with_attached_flows(&self) -> Design {
        let flows = attached_flows(self);
        let bridges = pipe_bridges(self);
        let mut design = self.clone();
        for ((widget, flow), bridges) in design.widgets.iter_mut().zip(&flows).zip(bridges) {
            *widget = widget.with_flow(flow).into_owned();
            widget.preset.bridges = bridges;
        }
        design
    }
}

/// A pipe's course on the canvas: its points, or the two ends of a straight pipe.
fn pipe_line(widget: &Widget) -> Vec<[f32; 2]> {
    widget.connection_points().into_iter().map(|[x, y]| [x as f32, y as f32]).collect()
}

/// Where two segments cross inside both (not at or near an end, which is a joint).
fn crossing(a: [[f32; 2]; 2], b: [[f32; 2]; 2]) -> Option<[f32; 2]> {
    let d = |p: [f32; 2], q: [f32; 2]| [q[0] - p[0], q[1] - p[1]];
    let (r, s) = (d(a[0], a[1]), d(b[0], b[1]));
    let denominator = r[0] * s[1] - r[1] * s[0];
    if denominator.abs() < 1e-6 {
        return None;
    }
    let w = d(a[0], b[0]);
    let t = (w[0] * s[1] - w[1] * s[0]) / denominator;
    let u = (w[0] * r[1] - w[1] * r[0]) / denominator;
    let length = |v: [f32; 2]| (v[0] * v[0] + v[1] * v[1]).sqrt();
    // Keep clear of the ends by 12 px, so joints and attached ends are no crossings.
    let (margin_a, margin_b) = (12. / length(r).max(1.), 12. / length(s).max(1.));
    ((margin_a..=1. - margin_a).contains(&t) && (margin_b..=1. - margin_b).contains(&u))
        .then(|| [a[0][0] + t * r[0], a[0][1] + t * r[1]])
}

/// For every widget, where it crosses over an earlier pipe (drawn before it), from its corner.
pub fn pipe_bridges(design: &Design) -> Vec<Vec<[u32; 2]>> {
    let lines: Vec<Option<Vec<[f32; 2]>>> = design
        .widgets
        .iter()
        .map(|w| (w.preset.kind == Kind::Pipe && !w.hidden).then(|| pipe_line(w)).filter(|l| l.len() >= 2))
        .collect();
    design
        .widgets
        .iter()
        .enumerate()
        .map(|(upper, widget)| {
            let Some(top) = &lines[upper] else { return Vec::new() };
            let mut bridges = Vec::new();
            for below in lines[..upper].iter().flatten() {
                for a in top.windows(2) {
                    for b in below.windows(2) {
                        if let Some([x, y]) = crossing([a[0], a[1]], [b[0], b[1]]) {
                            let local = [(x - widget.x as f32).round().max(0.) as u32, (y - widget.y as f32).round().max(0.) as u32];
                            if bridges.len() < MAX_PIPE_POINTS * 2 {
                                bridges.push(local);
                            }
                        }
                    }
                }
            }
            bridges
        })
        .collect()
}

/// Keeps pipes attached after an edit: a pipe point that sat exactly on a connection point of a
/// widget that moved or was resized (a pump, valve, tank, fan, damper or motor, or a whole pipe
/// moved for a T-join) moves with that connection point. `before` is the design before the edit;
/// widgets added, removed or reordered break no attachment, they are simply not followed. A pipe
/// whose own points were edited does not drag others, so an end can be pulled off. Returns
/// whether a pipe followed.
pub fn follow_connections(before: &Design, after: &mut Design) -> bool {
    if before.widgets.len() != after.widgets.len() {
        return false;
    }
    let canvas = after.canvas;
    // (widget, its connection points before, after)
    type Move = (usize, Vec<[i32; 2]>, Vec<[i32; 2]>);
    let mut moves: Vec<Move> = Vec::new();
    for (index, (old, new)) in before.widgets.iter().zip(&after.widgets).enumerate() {
        if old.preset.kind != new.preset.kind {
            return false;
        }
        let (from, to) = (old.connection_points(), new.connection_points());
        if from == to || from.len() != to.len() {
            continue;
        }
        if new.preset.kind == Kind::Pipe {
            // Only a pipe moved as a whole carries what is attached to its points.
            let delta = [to[0][0] - from[0][0], to[0][1] - from[0][1]];
            if from.iter().zip(&to).any(|(a, b)| [b[0] - a[0], b[1] - a[1]] != delta) {
                continue;
            }
        }
        moves.push((index, from, to));
    }
    let mut followed = false;
    for (moved, from, to) in moves {
        for (index, widget) in after.widgets.iter_mut().enumerate() {
            if index == moved || widget.preset.kind != Kind::Pipe || widget.preset.points.len() < 2 {
                continue;
            }
            // Compare with where this pipe was before the edit, so a pipe moved together with
            // the equipment is left alone.
            if before.widgets[index].pipe_course() != widget.pipe_course() {
                continue;
            }
            let mut course = widget.pipe_course();
            let mut changed = false;
            for point in course.iter_mut() {
                if let Some(slot) = from.iter().position(|p| p == point) {
                    *point = to[slot];
                    changed = true;
                }
            }
            if changed {
                widget.fit_pipe(&course, canvas);
                followed = true;
            }
        }
    }
    followed
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    #[serde(default)]
    pub target: Target,
    #[serde(default)]
    pub canvas: Canvas,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start_panel: String,
    /// Numbers are shown with a decimal comma (17,9) instead of a point (17.9).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decimal_comma: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<Widget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<Preset>,
    /// Operator login on the panels; none: writes need no login (Studio 0.999.273).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<LoginPolicy>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PaletteFile {
    version: u32,
    presets: Vec<Preset>,
}

impl Design {
    pub fn panel_keys(&self) -> Vec<&str> {
        let mut keys = Vec::new();
        for widget in &self.widgets {
            let key = widget.panel.trim();
            if widget.preset.kind == Kind::Panel && !key.is_empty() && !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    pub fn missing_panel_targets(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let panels = self.panel_keys();
        self.widgets
            .iter()
            .enumerate()
            .flat_map(|(widget, item)| {
                item.preset
                    .actions
                    .iter()
                    .enumerate()
                    .map(move |(button, action)| (widget, button, action))
            })
            .filter_map(move |(widget, button, action)| {
                let target = action.target.trim();
                (!target.is_empty() && !panels.contains(&target)).then_some((widget, button))
            })
    }

    pub fn initial_panel(&self) -> &str {
        let panels = self.panel_keys();
        let configured = self.start_panel.trim();
        if panels.contains(&configured) {
            configured
        } else {
            panels.first().copied().unwrap_or_default()
        }
    }

    fn unused_panel_id(&self, base: &str) -> String {
        let base: String = base.chars().take(54).collect();
        let keys = self.panel_keys();
        if !keys.contains(&base.as_str()) {
            return base;
        }
        (2..)
            .map(|number| format!("{base} {number}"))
            .find(|candidate| !keys.contains(&candidate.as_str()))
            .unwrap()
    }

    pub fn create_panel(&mut self) -> Result<String, String> {
        if self.widgets.len() >= MAX_WIDGETS {
            return Err("Canvas is full.".into());
        }
        let id = self.unused_panel_id("Panel");
        let mut panel = Widget::new(Preset::builtin(Kind::Panel), 0, self.canvas);
        let (width, height) = self.canvas.dimensions();
        panel.panel = id.clone();
        panel.preset.title = id.clone();
        panel.x = 185;
        panel.width = width - 205;
        panel.height = height - 40;
        self.widgets.push(panel);
        Ok(id)
    }

    pub fn duplicate_panel(&mut self, index: usize) -> Result<(usize, String), String> {
        let panel = self
            .widgets
            .get(index)
            .filter(|widget| widget.preset.kind == Kind::Panel)
            .ok_or("Select a Panel first.")?;
        let old = panel.panel.trim();
        if old.is_empty() {
            return Err("Set a Panel ID before duplicating the panel.".into());
        }
        let id = self.unused_panel_id(old);
        let start = self.widgets.len();
        let mut copies = Vec::new();
        let mut selected = start;
        for (i, widget) in self
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, widget)| widget.panel.trim() == old)
        {
            let mut copy = widget.clone();
            copy.panel = id.clone();
            if i == index {
                selected = start + copies.len();
            }
            for action in &mut copy.preset.actions {
                if action.target.trim() == old {
                    action.target = id.clone();
                }
            }
            copies.push(copy);
        }
        if start + copies.len() > MAX_WIDGETS {
            return Err("Canvas is full.".into());
        }
        self.widgets.extend(copies);
        Ok((selected, id))
    }

    pub fn move_button_to_rail(&mut self, button: usize, rail: usize) -> Result<usize, String> {
        let source = self
            .widgets
            .get(button)
            .filter(|widget| widget.preset.kind == Kind::Button)
            .ok_or("Select a Button first.")?;
        let destination = self
            .widgets
            .get(rail)
            .filter(|widget| widget.preset.kind == Kind::ButtonRail)
            .ok_or("Select a Button Rail.")?;
        if destination.preset.actions.len() >= 8 {
            return Err("Button Rail can contain up to eight buttons.".into());
        }
        let mut action = source.preset.actions.first().cloned().unwrap_or_default();
        if action.label.trim().is_empty() {
            action.label = source.preset.title.chars().take(64).collect();
        }
        self.widgets[rail].preset.actions.push(action);
        self.widgets.remove(button);
        Ok(rail - usize::from(button < rail))
    }

    pub fn detach_rail_button(&mut self, rail: usize, button: usize) -> Result<usize, String> {
        use egui::{pos2, vec2, Rect};

        if self.widgets.len() >= MAX_WIDGETS {
            return Err("Canvas is full.".into());
        }
        let source = self
            .widgets
            .get(rail)
            .filter(|widget| widget.preset.kind == Kind::ButtonRail)
            .ok_or("Select a Button Rail.")?;
        let mut action = source
            .preset
            .actions
            .get(button)
            .cloned()
            .ok_or("Select a button in the rail.")?;
        let rect = Rect::from_min_size(
            pos2(0., 0.),
            vec2(source.width as f32, source.height as f32),
        );
        let bounds = crate::visu_native::action_rect(source, rect, button, 1.);
        let margins = action
            .margins
            .unwrap_or_else(|| ButtonMargins::uniform(source.preset.button_margin));
        action.alignment = ButtonAlignment::Center;
        action.position = None;
        action.width = None;
        action.height = None;
        let mut preset = Preset::builtin(Kind::Button);
        preset.button_margin = source.preset.button_margin;
        preset.actions[0] = action;
        let mut widget = Widget::new(preset, self.widgets.len(), self.canvas);
        widget.panel = source.panel.clone();
        let (canvas_width, canvas_height) = self.canvas.dimensions();
        let (min_width, min_height) = widget.minimum_size();
        widget.width = (bounds.width().round() as u32 + 16 + margins.left + margins.right)
            .clamp(min_width, canvas_width);
        widget.height = (bounds.height().round() as u32 + 12 + margins.top + margins.bottom)
            .clamp(min_height, canvas_height);
        let right = source.x + source.width + 12;
        widget.x = if right + widget.width <= canvas_width {
            right
        } else {
            source.x.saturating_sub(widget.width + 12)
        };
        widget.y = (source.y + bounds.top().round() as u32).min(canvas_height - widget.height);
        self.widgets[rail].preset.actions.remove(button);
        let index = self.widgets.len();
        self.widgets.push(widget);
        Ok(index)
    }

    pub fn remove_widget(&mut self, index: usize) {
        let removed = self.widgets.remove(index);
        let panel = removed.panel.trim();
        if removed.preset.kind != Kind::Panel
            || panel.is_empty()
            || self.panel_keys().contains(&panel)
        {
            return;
        }
        self.widgets.retain(|widget| widget.panel.trim() != panel);
        for preset in self
            .widgets
            .iter_mut()
            .map(|widget| &mut widget.preset)
            .chain(&mut self.palette)
        {
            for action in &mut preset.actions {
                if action.target.trim() == panel {
                    action.target.clear();
                }
            }
        }
        if self.start_panel.trim() == panel {
            self.start_panel.clear();
        }
    }

    pub fn rename_panel(&mut self, index: usize, new_id: &str) -> Result<bool, String> {
        let panel = self
            .widgets
            .get(index)
            .filter(|widget| widget.preset.kind == Kind::Panel)
            .ok_or("Select a Panel first.")?;
        let old_id = panel.panel.trim().to_owned();
        let new_id = new_id.trim();
        if !valid_text(new_id, 64) {
            return Err("Panel ID must be at most 64 characters.".into());
        }
        if old_id == new_id {
            return Ok(false);
        }
        if !new_id.is_empty() && self.panel_keys().contains(&new_id) {
            return Err(format!("Panel ID {new_id} already exists."));
        }
        if new_id.is_empty()
            && (self
                .widgets
                .iter()
                .enumerate()
                .any(|(i, widget)| i != index && widget.panel.trim() == old_id)
                || self
                    .widgets
                    .iter()
                    .map(|widget| &widget.preset)
                    .chain(&self.palette)
                    .flat_map(|preset| &preset.actions)
                    .any(|action| action.target.trim() == old_id))
        {
            return Err(
                "Remove the panel's widget assignments and button actions before clearing its ID."
                    .into(),
            );
        }
        if !old_id.is_empty() && self.start_panel.trim() == old_id {
            self.start_panel = new_id.to_owned();
        }
        if old_id.is_empty() {
            self.widgets[index].panel = new_id.to_owned();
        } else {
            for widget in &mut self.widgets {
                if widget.panel.trim() == old_id {
                    widget.panel = new_id.to_owned();
                }
            }
            for action in self
                .widgets
                .iter_mut()
                .map(|widget| &mut widget.preset)
                .chain(&mut self.palette)
                .flat_map(|preset| &mut preset.actions)
            {
                if action.target.trim() == old_id {
                    action.target = new_id.to_owned();
                }
            }
        }
        Ok(true)
    }

    pub fn read_json(path: &std::path::Path) -> Result<Self, String> {
        use std::io::Read;
        const MAX_DESIGN_BYTES: u64 = 8 * 1024 * 1024;
        let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        if !file
            .metadata()
            .map_err(|error| error.to_string())?
            .is_file()
        {
            return Err("Choose a regular Visu design file.".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_DESIGN_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_DESIGN_BYTES {
            return Err("Visu design exceeds 8 MiB.".into());
        }
        let design: Design = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        design.validate()?;
        Ok(design)
    }

    pub fn set_canvas(&mut self, canvas: Canvas) {
        if self.canvas == canvas {
            return;
        }
        let (old_width, old_height) = self.canvas.dimensions();
        let (width, height) = canvas.dimensions();
        let scale = |value, old, new| (value * new + old / 2) / old;
        for widget in &mut self.widgets {
            let (min_width, min_height) = widget.minimum_size();
            widget.width = scale(widget.width, old_width, width).clamp(min_width, width);
            widget.height = scale(widget.height, old_height, height).clamp(min_height, height);
            widget.x = scale(widget.x, old_width, width).min(width - widget.width);
            widget.y = scale(widget.y, old_height, height).min(height - widget.height);
        }
        self.canvas = canvas;
    }

    /// The first widget that keeps the design from being valid, and why.
    pub fn problem(&self) -> Option<String> {
        let (width, height) = self.canvas.dimensions();
        for (at, widget) in self.widgets.iter().enumerate() {
            let kind = widget.preset.kind.label();
            let place = format!("widget {at} ({kind} «{}»)", widget.preset.title);
            let (least_width, least_height) = widget.minimum_size();
            if widget.width < least_width || widget.height < least_height {
                return Some(format!(
                    "{place} is {} × {}; the least is {least_width} × {least_height}",
                    widget.width, widget.height
                ));
            }
            if widget.x + widget.width > width || widget.y + widget.height > height {
                return Some(format!("{place} goes outside the canvas of {width} × {height}"));
            }
            if !widget.preset.valid() {
                return Some(format!("{place} has a value that does not belong to {kind}, too many rows or actions, or a text that is too long"));
            }
        }
        if let Some((widget, button)) = self.missing_panel_targets().next() {
            let target = &self.widgets[widget].preset.actions[button].target;
            return Some(format!("widget {widget}: there is no page «{target}» to open"));
        }
        self.validate().err()
    }

    pub fn validate(&self) -> Result<(), String> {
        let (width, height) = self.canvas.dimensions();
        if !valid_text(&self.start_panel, 64)
            || self.widgets.len() > MAX_WIDGETS
            || self.palette.len() > MAX_PRESETS
            || self.palette.iter().any(|preset| !preset.valid())
            || self.widgets.iter().any(|widget| {
                !widget.preset.valid()
                    || !valid_text(&widget.panel, 64)
                    || widget
                        .locked_aspect
                        .is_some_and(|[w, h]| w == 0 || h == 0 || w > 1920 || h > 1080)
                    || !(widget.minimum_size().0..=width).contains(&widget.width)
                    || !(widget.minimum_size().1..=height).contains(&widget.height)
                    || widget.x > width - widget.width
                    || widget.y > height - widget.height
            })
        {
            return Err("Invalid Visu layout or palette.".into());
        }
        if self.image_chars() > crate::visu_image::MAX_DESIGN_IMAGE_CHARS {
            return Err("Pictures in this design exceed 6 MiB in total.".into());
        }
        if self.login.as_ref().is_some_and(|login| !login.valid()) {
            return Err("The automatic logout of the operator login is 0 or 30 s to 24 h.".into());
        }
        if let Some(login) = &self.login {
            if login.pages.len() > MAX_WIDGETS || login.pages.keys().any(|page| page.trim().is_empty() || page.chars().count() > 64) {
                return Err("A page with its own role has a panel ID of 1 to 64 characters.".into());
            }
        }
        Ok(())
    }

    /// The role a write with `level` needs: none without operator login.
    pub fn required(&self, level: Option<Role>) -> Option<Role> {
        self.login.as_ref().map(|login| level.unwrap_or(login.level))
    }

    /// The role acknowledging alarms needs: none without operator login or when the policy
    /// lets anyone acknowledge.
    pub fn acknowledge_level(&self) -> Option<Role> {
        self.login.as_ref().filter(|login| login.acknowledge).map(|login| login.level)
    }

    /// The role page `panel` needs to be seen: none without operator login or for an open page.
    pub fn page_role(&self, panel: &str) -> Option<Role> {
        self.login.as_ref()?.pages.get(panel.trim()).copied()
    }

    /// The role a widget needs to be seen: its page's, none for a widget on every page.
    pub fn widget_role(&self, widget: &Widget) -> Option<Role> {
        let panel = widget.panel.trim();
        if panel.is_empty() {
            None
        } else {
            self.page_role(panel)
        }
    }

    /// Whether a login with `role` (none: logged out) sees page `panel`.
    pub fn sees_page(&self, panel: &str, role: Option<Role>) -> bool {
        self.page_role(panel).is_none_or(|needed| role.is_some_and(|role| role >= needed))
    }

    /// The variables bound to a secret input (a PIN): never published to an HMI.
    pub fn secrets(&self) -> std::collections::BTreeSet<String> {
        self.inputs()
            .filter(|(_, input)| input.password)
            .map(|(path, _)| path.to_owned())
            .collect()
    }

    /// The variables an operator may type a value for, with their limits: Numeric widgets
    /// with operator input and the Number and Time rows of parameter lists.
    pub fn inputs(&self) -> impl Iterator<Item = (&str, &Input)> {
        self.widgets.iter().flat_map(|widget| {
            let path = widget.preset.binding.trim();
            let own = widget.preset.input.as_ref().filter(|_| !path.is_empty()).map(|input| (path, input));
            let rows = widget
                .preset
                .rows
                .iter()
                .filter(move |_| widget.preset.kind == Kind::Parameters)
                .filter_map(DataRow::parameter_input);
            own.into_iter().chain(rows)
        })
    }

    /// The writes the design's buttons and the Switch and Button rows of parameter lists make.
    pub fn commands(&self) -> Vec<Command> {
        let buttons = self
            .widgets
            .iter()
            .flat_map(|widget| &widget.preset.actions)
            .filter_map(|action| action.command.clone());
        let rows = self
            .widgets
            .iter()
            .filter(|widget| widget.preset.kind == Kind::Parameters)
            .flat_map(|widget| &widget.preset.rows)
            .filter_map(DataRow::parameter_command);
        buttons.chain(rows).collect()
    }

    pub fn image_chars(&self) -> usize {
        self.widgets
            .iter()
            .map(|widget| &widget.preset)
            .chain(&self.palette)
            .map(|preset| preset.image.len())
            .sum()
    }

    pub fn export_palette(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(&PaletteFile {
            version: 1,
            presets: self.palette.clone(),
        })
        .map_err(|error| error.to_string())
    }

    pub fn import_palette(&mut self, input: impl std::io::Read) -> Result<usize, String> {
        use std::io::Read;
        const MAX_BYTES: u64 = 128 * 1024;
        let mut bytes = Vec::new();
        input
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("Palette file exceeds 128 KiB.".into());
        }
        let file: PaletteFile =
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if file.version != 1
            || file.presets.len() > MAX_PRESETS
            || file
                .presets
                .iter()
                .any(|preset| !preset.valid() || preset.title.trim().is_empty())
        {
            return Err("Unsupported or invalid Visu palette.".into());
        }
        let mut added = Vec::new();
        for preset in file.presets {
            if !self.palette.contains(&preset) && !added.contains(&preset) {
                added.push(preset);
            }
        }
        if self.palette.len() + added.len() > MAX_PRESETS {
            return Err(format!(
                "Project palette can contain at most {MAX_PRESETS} presets."
            ));
        }
        let count = added.len();
        self.palette.extend(added);
        Ok(count)
    }

    pub fn export_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(&self.with_attached_flows()).map_err(|error| error.to_string())
    }

    pub fn export(&self) -> Result<String, String> {
        self.export_with(None)
    }

    /// The web page of this design as an HMI gateway serves it at /<hmi>: it connects to the
    /// gateway it came from at once (asking for the access token when `token` is set) and
    /// reconnects after a lost connection. Native designs are served as web pages too.
    pub fn export_served(&self, hmi: &str, name: &str, token: bool) -> Result<String, String> {
        let served = serde_json::json!({"hmi": hmi, "name": name, "token": token});
        Self { target: Target::Web, ..self.clone() }.export_with(Some(served))
    }

    fn export_with(&self, served: Option<serde_json::Value>) -> Result<String, String> {
        self.validate()?;
        match self.target {
            Target::NativeRust => self.export_json(),
            Target::Web => {
                let payload = serde_json::to_string(&self.with_attached_flows())
                    .map_err(|error| error.to_string())?
                    .replace('<', r"\u003c");
                let (width, height) = self.canvas.dimensions();
                let kinds: serde_json::Map<_, _> = Kind::ALL
                    .into_iter()
                    .map(|kind| {
                        let name = serde_json::to_value(kind)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_owned))
                            .unwrap_or_default();
                        let info = serde_json::json!({
                            "sample": Preset::builtin(kind).default_sample(),
                            "frameless": kind.frameless(),
                            "icons": crate::visu_widgets::icons(kind),
                        });
                        (name, info)
                    })
                    .collect();
                Ok(include_str!("visu_preview.html")
                    .replace(
                        "__VISU_KINDS__",
                        &serde_json::Value::Object(kinds).to_string(),
                    )
                    .replace("__VISU_WIDTH__", &width.to_string())
                    .replace("__VISU_HEIGHT__", &height.to_string())
                    .replace("__VISU_LUCIDE_LICENSE__", crate::visu_lucide::license())
                    .replace(
                        "__VISU_LUCIDE__",
                        &crate::visu_lucide::web_paths(
                            self.widgets
                                .iter()
                                .flat_map(|widget| &widget.preset.actions)
                                .filter_map(|action| action.icon.as_deref())
                                .chain(self.widgets.iter().flat_map(|widget| {
                                    crate::visu_widgets::icons(widget.preset.kind)
                                        .iter()
                                        .copied()
                                })),
                        ),
                    )
                    .replace(
                        "__VISU_BUTTON_RECTS__",
                        &crate::visu_native::web_button_rects(&self.widgets),
                    )
                    .replace(
                        "__VISU_SERVED__",
                        &served.map_or("null".into(), |served| served.to_string().replace('<', r"\u003c")),
                    )
                    .replace("__VISU_DESIGN__", &payload))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numeric_with_input_unit_and_limits_survives_the_project_file() {
        // The project is saved as TOML, where plain values must come before tables.
        let mut design = Design::default();
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.binding = "MAIN_1.TEMP_REAL".into();
        numeric.preset.input = Some(Input { min: "15".into(), max: "30".into(), ..Default::default() });
        numeric.preset.unit = "°C".into();
        numeric.preset.limits = Some(Limits { warn_high: "25".into(), ..Default::default() });
        design.widgets.push(numeric);
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 0, design.canvas);
        rail.preset.actions = vec![PanelAction {
            label: "Start".into(),
            margins: Some(ButtonMargins { left: 2, right: 2, top: 2, bottom: 2 }),
            width: Some(80),
            height: Some(30),
            alignment: ButtonAlignment::None,
            position: Some(ButtonPosition { x: 4, y: 4 }),
            command: Some(Command { path: "Main.Start".into(), confirm: true, ..Default::default() }),
            ..Default::default()
        }];
        design.widgets.push(rail);
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
    }

    /// Operator login (Studio 0.999.273) survives the project file with a role on a command, an
    /// input and a row, and decides the role each write needs.
    #[test]
    fn operator_login_and_roles_survive_the_project_file_and_decide_what_a_write_needs() {
        let mut design = Design::default();
        assert_eq!(design.required(Some(Role::Admin)), None, "no login, no role");
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.binding = "Main.Setpoint".into();
        numeric.preset.input = Some(Input { level: Some(Role::Engineer), options: vec![InputOption { label: "Auto".into(), value: "0".into() }], ..Default::default() });
        design.widgets.push(numeric);
        let mut list = Widget::new(Preset::builtin(Kind::Parameters), 0, design.canvas);
        list.preset.rows = vec![DataRow {
            label: "Pump".into(),
            binding: "Main.Pump".into(),
            kind: ParameterKind::Switch,
            level: Some(Role::Admin),
            ..Default::default()
        }];
        design.widgets.push(list);
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 0, design.canvas);
        rail.preset.actions = vec![PanelAction {
            label: "Start".into(),
            command: Some(Command { path: "Main.Start".into(), confirm: true, level: Some(Role::Viewer), ..Default::default() }),
            ..Default::default()
        }];
        design.widgets.push(rail);
        let mut pages = std::collections::BTreeMap::new();
        pages.insert("Service".to_owned(), Role::Engineer);
        design.login = Some(LoginPolicy { level: Role::Operator, logout_after_s: 600, acknowledge: false, pin: true, pages });
        design.validate().unwrap();
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
        assert_eq!(design.required(None), Some(Role::Operator));
        assert_eq!(design.required(Some(Role::Engineer)), Some(Role::Engineer));
        assert_eq!(design.acknowledge_level(), None);
        assert!(design.sees_page("Overview", None));
        assert!(!design.sees_page("Service", None) && !design.sees_page("Service", Some(Role::Operator)));
        assert!(design.sees_page("Service", Some(Role::Engineer)) && design.sees_page("Service", Some(Role::Admin)));
        assert_eq!(design.commands().iter().map(|c| c.level).collect::<Vec<_>>(), [Some(Role::Viewer), Some(Role::Admin)]);
        // The defaults stay out of the file, and the logout time is checked.
        let policy: LoginPolicy = serde_json::from_str("{}").unwrap();
        assert_eq!(policy, LoginPolicy::default());
        assert_eq!(serde_json::to_string(&policy).unwrap(), r#"{"level":"operator","logout_after_s":300}"#);
        design.login = Some(LoginPolicy { logout_after_s: 10, ..LoginPolicy::default() });
        assert!(design.validate().is_err());
        // A row that writes nothing has no role.
        let mut value_row = DataRow { kind: ParameterKind::Value, level: Some(Role::Operator), ..Default::default() };
        assert!(!value_row.valid_parameter(true));
        value_row.level = None;
        assert!(value_row.valid_parameter(true));
    }

    #[test]
    fn a_row_shows_its_label_in_the_language_asked_for_and_the_labels_are_checked() {
        let mut row = DataRow { label: "Tank høy".into(), binding: "Main.Alarm_Tank_Active".into(), plc: true, ..Default::default() };
        row.labels.insert("en".into(), "Tank high".into());
        row.labels.insert("de".into(), "Tank hoch".into());
        row.labels.insert("pt-BR".into(), "Tanque alto".into());
        assert_eq!(row.label_in("en"), "Tank high");
        assert_eq!(row.label_in("de-AT"), "Tank hoch");
        assert_eq!(row.label_in("DE"), "Tank hoch");
        assert_eq!(row.label_in("pt_BR"), "Tanque alto");
        assert_eq!(row.label_in("fr"), "Tank høy");
        assert_eq!(row.label_in(""), "Tank høy");
        row.labels.insert("nb".into(), "Høyt nivå".into());
        assert_eq!(row.label_in("no"), "Høyt nivå");
        assert_eq!(row.label_in("nn-NO"), "Høyt nivå");
        assert!(valid_language("de") && valid_language("pt-BR") && valid_language("fil"));
        assert!(!valid_language("DE") && !valid_language("d") && !valid_language("de-") && !valid_language("de_AT"));

        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![row.clone()];
        design.widgets.push(list);
        design.validate().unwrap();
        // The labels are a table: after every plain value in the project file.
        let text = toml::to_string(&design).unwrap();
        assert_eq!(toml::from_str::<Design>(&text).unwrap(), design, "{text}");
        let json = serde_json::to_string(&design).unwrap();
        assert!(json.contains(r#""labels":{"de":"Tank hoch""#), "{json}");
        // A design without translations is written as before.
        let mut plain = design.clone();
        plain.widgets[0].preset.rows[0].labels.clear();
        assert!(!serde_json::to_string(&plain).unwrap().contains("labels"));

        let mut wrong = design.clone();
        wrong.widgets[0].preset.rows[0].labels.insert("Deutsch".into(), "x".into());
        assert!(wrong.validate().is_err());
        let mut wrong = design.clone();
        wrong.widgets[0].preset.rows[0].labels.insert("sv".into(), "a\nb".into());
        assert!(wrong.validate().is_err());
        let mut wrong = design;
        wrong.widgets[0].preset.rows[0].labels = (0..=MAX_LABEL_LANGUAGES).map(|i| (format!("a{}", (b'a' + i as u8) as char), "x".into())).collect();
        assert!(wrong.validate().is_err());
    }

    #[test]
    fn limits_colour_values_and_only_numeric_takes_a_unit() {
        let limits = Limits {
            alarm_low: "5".into(),
            warn_low: "15".into(),
            warn_high: "26".into(),
            alarm_high: "".into(),
        };
        assert!(limits.valid());
        for (value, level) in [
            ("21.5", Level::Normal),
            ("15", Level::Normal),
            ("14.9", Level::Warning),
            ("4", Level::Alarm),
            ("27", Level::Warning),
            ("900", Level::Warning),
            ("—", Level::Normal),
            ("TRUE", Level::Normal),
        ] {
            assert_eq!(limits.level(value), level, "{value}");
        }
        assert!(!Limits { warn_high: "hot".into(), ..Default::default() }.valid());
        assert_eq!(crate::visu_widgets::with_unit("21.5", " °C "), "21.5 °C");
        assert_eq!(crate::visu_widgets::with_unit("—", "°C"), "—");
        let mut design = Design::default();
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.unit = "°C".into();
        numeric.preset.limits = Some(limits);
        design.widgets.push(numeric);
        assert!(design.validate().is_ok());
        design.widgets[0].preset.kind = Kind::Gauge;
        assert!(design.validate().is_err(), "unit and limits are for Numeric");
    }

    #[test]
    fn a_pipe_bends_through_points_that_stay_inside_it() {
        let mut design = Design::default();
        let mut pipe = Widget::new(Preset::builtin(Kind::Pipe), 0, design.canvas);
        assert!(pipe.preset.points.is_empty(), "straight by default");
        pipe.bend_pipe(design.canvas);
        assert!(pipe.width >= 160 && pipe.height >= 160);
        assert_eq!(pipe.preset.points.len(), 3);
        assert_eq!(pipe.preset.points[2], [pipe.width - 10, pipe.height - 10]);
        pipe.width = 100;
        pipe.clamp_points();
        assert!(pipe.preset.points.iter().all(|[x, _]| *x <= 100));
        pipe.preset.flow_scale = "50".into();
        design.widgets.push(pipe);
        assert!(design.validate().is_ok());
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
        // Drawn with and without the clock, in both directions.
        let ctx = egui::Context::default();
        let colors = crate::visu_native::Colors::from(&egui::Visuals::dark());
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let rect = egui::Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(100., 160.));
            for value in ["30", "-30", "0", "—"] {
                for clock in [None, Some(3.2)] {
                    crate::visu_widgets::paint(&painter, rect, rect, &design.widgets[0].preset, 1., colors, value, None, clock);
                }
            }
        });
        design.widgets[0].preset.points = vec![[1, 1]; MAX_PIPE_POINTS + 1];
        assert!(design.validate().is_err());
        design.widgets[0].preset.points = vec![[1, 1], [5, 5]];
        design.widgets[0].preset.kind = Kind::Tank;
        design.widgets[0].preset.flow_scale.clear();
        assert!(design.validate().is_err(), "points are for pipes");
    }

    #[test]
    fn pipe_ends_attach_to_equipment_and_the_pipe_fits_its_course() {
        let canvas = Canvas::Standard;
        let mut pump = Widget::new(Preset::builtin(Kind::Pump), 0, canvas);
        (pump.x, pump.y, pump.width, pump.height) = (400, 300, 80, 60);
        let points = pump.connection_points();
        assert!(points.contains(&[400, 330]) && points.contains(&[480, 330]));
        assert!(points.contains(&[440, 300]) && points.contains(&[440, 360]));
        let mut label = Widget::new(Preset::builtin(Kind::Text), 0, canvas);
        label.x = 10;
        assert!(label.connection_points().is_empty(), "only equipment and pipes attach");
        let mut pipe = Widget::new(Preset::builtin(Kind::Pipe), 0, canvas);
        (pipe.x, pipe.y, pipe.width, pipe.height) = (100, 100, 160, 20);
        assert_eq!(pipe.connection_points(), vec![[100, 110], [260, 110]], "a straight pipe's ends");
        pipe.bend_pipe(canvas);
        let ends = pipe.connection_points();
        assert_eq!(ends.len(), 3);
        // Drag the last point onto the pump's left side, outside the old frame: the pipe grows.
        pipe.set_pipe_point(2, [400, 330], canvas);
        assert_eq!(pipe.connection_points()[2], [400, 330]);
        assert_eq!(pipe.connection_points()[0], ends[0], "the other points stay where they were");
        assert!(pipe.x + pipe.width >= 410 && pipe.y + pipe.height >= 340);
        // And back up to the left: the pipe moves and shrinks.
        pipe.set_pipe_point(2, [ends[0][0] + 40, ends[0][1] + 40], canvas);
        assert!(pipe.width < 200, "{}", pipe.width);
        assert!(pipe.connection_points().iter().zip([ends[0], ends[1]]).all(|(a, b)| *a == b));
        // Points past the canvas stop at its edge.
        let (width, height) = canvas.dimensions();
        pipe.set_pipe_point(1, [width as i32 + 500, -40], canvas);
        assert_eq!(pipe.connection_points()[1], [width as i32, 0]);
        assert!(pipe.x + pipe.width <= width && pipe.y + pipe.height <= height);
    }

    #[test]
    fn attached_pipes_follow_moved_equipment_and_pipes() {
        let canvas = Canvas::Standard;
        let mut design = Design::default();
        let mut pump = Widget::new(Preset::builtin(Kind::Pump), 0, canvas);
        (pump.x, pump.y, pump.width, pump.height) = (400, 300, 80, 60);
        let mut pipe = Widget::new(Preset::builtin(Kind::Pipe), 1, canvas);
        (pipe.x, pipe.y, pipe.width, pipe.height) = (100, 100, 160, 20);
        pipe.bend_pipe(canvas);
        pipe.set_pipe_point(2, [400, 330], canvas); // onto the pump's left side
        let mut branch = Widget::new(Preset::builtin(Kind::Pipe), 2, canvas);
        (branch.x, branch.y, branch.width, branch.height) = (100, 400, 160, 20);
        branch.bend_pipe(canvas);
        let joint = pipe.pipe_course()[1];
        branch.set_pipe_point(0, joint, canvas); // a T-join on the pipe's middle point
        design.widgets = vec![pump, pipe, branch];
        // Move the pump: the pipe's end follows, the other points stay.
        let before = design.clone();
        design.widgets[0].move_by(40, 20, canvas);
        assert!(follow_connections(&before, &mut design));
        let course = design.widgets[1].pipe_course();
        assert_eq!(course[2], [440, 350]);
        assert_eq!(course[0], before.widgets[1].pipe_course()[0]);
        // Resize the pump: still attached to the middle of its left side.
        let before = design.clone();
        design.widgets[0].height = 100;
        assert!(follow_connections(&before, &mut design));
        assert_eq!(design.widgets[1].pipe_course()[2], [440, 370]);
        // Move the whole pipe: the T-joined branch follows it, the pump does not move.
        let before = design.clone();
        design.widgets[1].move_by(0, -10, canvas);
        assert!(follow_connections(&before, &mut design));
        assert_eq!(design.widgets[2].pipe_course()[0], design.widgets[1].pipe_course()[1]);
        // Pull the pipe's end off the pump: nothing else moves.
        let before = design.clone();
        design.widgets[1].set_pipe_point(2, [600, 500], canvas);
        assert!(!follow_connections(&before, &mut design));
        assert_eq!(design.widgets[2], before.widgets[2]);
        // Pump and pipe moved together (a selection): the pipe is not moved twice.
        let before = design.clone();
        design.widgets[0].move_by(10, 0, canvas);
        design.widgets[2].move_by(10, 0, canvas);
        follow_connections(&before, &mut design);
        assert_eq!(design.widgets[2].pipe_course()[0][0], before.widgets[2].pipe_course()[0][0] + 10);
        // A widget added or removed follows nothing.
        let before = design.clone();
        design.widgets.pop();
        assert!(!follow_connections(&before, &mut design));
    }

    #[test]
    fn pipes_take_their_flow_from_the_pump_they_hang_on() {
        let canvas = Canvas::Standard;
        let mut design = Design::default();
        let mut pump = Widget::new(Preset::builtin(Kind::Pump), 0, canvas);
        (pump.x, pump.y, pump.width, pump.height) = (400, 300, 80, 60);
        pump.preset.binding = "Main.Pump".into();
        // Out of the pump's right side: the flow runs from its first point.
        let mut out = Widget::new(Preset::builtin(Kind::Pipe), 1, canvas);
        out.preset.binding.clear();
        out.bend_pipe(canvas);
        out.set_pipe_point(0, [480, 330], canvas);
        // Into the pump's left side with its last point: reversed, still away from the pump.
        let mut back = Widget::new(Preset::builtin(Kind::Pipe), 2, canvas);
        back.preset.binding.clear();
        back.bend_pipe(canvas);
        back.set_pipe_point(2, [400, 330], canvas);
        // T-joined to the outlet pipe's middle point.
        let mut branch = Widget::new(Preset::builtin(Kind::Pipe), 3, canvas);
        branch.preset.binding.clear();
        branch.bend_pipe(canvas);
        let joint = out.pipe_course()[1];
        branch.set_pipe_point(0, joint, canvas);
        // Loose, and one with its own binding.
        let mut loose = Widget::new(Preset::builtin(Kind::Pipe), 4, canvas);
        loose.preset.binding.clear();
        let mut own = out.clone();
        own.preset.binding = "Main.Flow".into();
        design.widgets = vec![pump, out, back, branch, loose, own];
        let flows = attached_flows(&design);
        assert_eq!(flows[1], Some(("Main.Pump".into(), false)));
        assert_eq!(flows[2], Some(("Main.Pump".into(), true)));
        assert_eq!(flows[3], Some(("Main.Pump".into(), false)), "through the T-join");
        assert_eq!(flows[4], None);
        assert_eq!(flows[5], None, "its own binding wins");
        assert_eq!(flows[0], None);
        let shown = design.with_attached_flows();
        assert_eq!(shown.widgets[2].preset.binding, "Main.Pump");
        assert!(shown.widgets[2].preset.reverse_flow);
        assert!(design.widgets[2].preset.binding.is_empty(), "the project keeps no link");
        // Exported with the flows, and the reverse switch survives a file.
        assert!(design.export_json().unwrap().contains("\"reverse_flow\": true"));
        design.widgets[4].preset.reverse_flow = true;
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert_eq!(back, design);
        design.widgets[0].preset.reverse_flow = true;
        assert!(design.validate().is_err(), "only pipes have a flow direction");
    }

    #[test]
    fn a_pipe_crossing_another_gets_a_bridge_but_joints_do_not() {
        let canvas = Canvas::Standard;
        let mut design = Design::default();
        // A horizontal pipe, then a vertical one across its middle: the second bridges the first.
        let mut lower = Widget::new(Preset::builtin(Kind::Pipe), 0, canvas);
        (lower.x, lower.y, lower.width, lower.height) = (100, 200, 300, 20);
        let mut upper = Widget::new(Preset::builtin(Kind::Pipe), 1, canvas);
        (upper.x, upper.y, upper.width, upper.height) = (240, 100, 20, 220);
        // A pipe T-joined to the lower pipe's end: a joint, no bridge.
        let mut joined = Widget::new(Preset::builtin(Kind::Pipe), 2, canvas);
        joined.bend_pipe(canvas);
        joined.set_pipe_point(0, [400, 210], canvas);
        design.widgets = vec![lower, upper, joined];
        let bridges = pipe_bridges(&design);
        assert!(bridges[0].is_empty(), "the lower pipe is drawn first");
        assert_eq!(bridges[1], vec![[10, 110]], "at (250, 210), from the upper pipe's corner");
        assert!(bridges[2].is_empty(), "a joint is no crossing");
        let shown = design.with_attached_flows();
        assert_eq!(shown.widgets[1].preset.bridges, vec![[10, 110]]);
        assert!(design.widgets[1].preset.bridges.is_empty(), "the project keeps none");
        assert!(shown.validate().is_ok());
        // Drawn, with and without flow.
        let ctx = egui::Context::default();
        let colors = crate::visu_native::Colors::from(&egui::Visuals::dark());
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            for widget in &shown.widgets {
                let rect = egui::Rect::from_min_size(egui::pos2(0., 0.), egui::vec2(widget.width as f32, widget.height as f32));
                for value in ["1", "0"] {
                    crate::visu_widgets::paint(&painter, rect, rect, &widget.preset, 1., colors, value, None, Some(1.));
                }
            }
        });
        let mut tank = Widget::new(Preset::builtin(Kind::Tank), 3, canvas);
        tank.preset.bridges = vec![[1, 1]];
        design.widgets.push(tank);
        assert!(design.validate().is_err(), "only pipes have bridges");
    }

    #[test]
    fn only_a_pipe_is_a_duct_and_it_survives_the_file() {
        let mut design = Design::default();
        let mut duct = Widget::new(Preset::builtin(Kind::Pipe), 0, design.canvas);
        duct.preset.duct = true;
        duct.preset.flow_scale = "2,5".into();
        design.widgets.push(duct.clone());
        duct.bend_pipe(design.canvas);
        design.widgets.push(duct);
        assert!(design.validate().is_ok());
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
        let ctx = egui::Context::default();
        let colors = crate::visu_native::Colors::from(&egui::Visuals::dark());
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            for widget in &design.widgets {
                let rect = egui::Rect::from_min_size(egui::pos2(0., 0.), egui::vec2(widget.width as f32, widget.height as f32));
                for value in ["2", "-1", "0"] {
                    for clock in [None, Some(1.5)] {
                        crate::visu_widgets::paint(&painter, rect, rect, &widget.preset, 1., colors, value, None, clock);
                    }
                }
            }
        });
        design.widgets[0].preset.kind = Kind::Tank;
        design.widgets[0].preset.flow_scale.clear();
        assert!(design.validate().is_err(), "a duct is a pipe");
    }

    #[test]
    fn a_style_takes_hex_colours_and_sensible_sizes() {
        assert_eq!(parse_color("#1e90ff"), Some([30, 144, 255, 255]));
        assert_eq!(parse_color("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(parse_color("#11223380"), Some([17, 34, 51, 128]));
        for invalid in ["1e90ff", "#12", "#gg0000", "red", ""] {
            assert_eq!(parse_color(invalid), None, "{invalid}");
        }
        let style = Style {
            background: "#203040".into(),
            border: "#f7ab38".into(),
            border_width: Some(2),
            radius: Some(12),
            button_text: "#fff".into(),
            ..Default::default()
        };
        assert!(style.valid());
        assert!(!Style { background: "blue".into(), ..Default::default() }.valid());
        assert!(!Style { radius: Some(500), ..Default::default() }.valid());
        let mut design = Design::default();
        let mut button = Widget::new(Preset::builtin(Kind::Button), 0, design.canvas);
        button.preset.style = Some(style);
        design.widgets.push(button);
        assert!(design.validate().is_ok());
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert_eq!(back, design);
    }

    #[test]
    fn a_slider_needs_both_limits_and_no_choices_or_secret() {
        let mut input = Input { min: "15".into(), max: "28".into(), slider: true, step: "0,5".into(), ..Default::default() };
        assert_eq!(input.slider_range(), Some((15., 28., Some(0.5))));
        input.step.clear();
        assert_eq!(input.slider_range(), Some((15., 28., None)));
        input.max.clear();
        assert_eq!(input.slider_range(), None, "no maximum");
        input.max = "10".into();
        assert_eq!(input.slider_range(), None, "max below min");
        input.max = "28".into();
        input.password = true;
        assert_eq!(input.slider_range(), None, "a secret is typed");
        input.password = false;
        input.slider = false;
        assert_eq!(input.slider_range(), None);
    }

    #[test]
    fn only_a_pipe_takes_a_full_flow_value() {
        let mut design = Design::default();
        let mut pipe = Widget::new(Preset::builtin(Kind::Pipe), 0, design.canvas);
        pipe.preset.flow_scale = "100".into();
        design.widgets.push(pipe);
        assert!(design.validate().is_ok());
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert_eq!(back, design);
        design.widgets[0].preset.kind = Kind::Valve;
        assert!(design.validate().is_err());
    }

    #[test]
    fn a_widget_shows_while_its_signal_is_on_and_tanks_take_limits() {
        use crate::visu_native::SampleSignals;
        use crate::visu_signals::{LiveSignals, Signal, Signals};
        let mut alarm = Widget::new(Preset::builtin(Kind::Status), 0, Canvas::Standard);
        assert!(alarm.shown_with(&SampleSignals), "no visibility signal");
        alarm.visible_when = "Main.Fault".into();
        assert!(alarm.shown_with(&SampleSignals), "sample data shows everything");
        let mut values = Signals::new();
        assert!(!alarm.shown_with(&LiveSignals(&values)), "no value yet");
        values.insert("Main.Fault".into(), Signal::Text("FALSE".into()));
        assert!(!alarm.shown_with(&LiveSignals(&values)));
        values.insert("Main.Fault".into(), Signal::Text("TRUE".into()));
        assert!(alarm.shown_with(&LiveSignals(&values)));
        let mut design = Design::default();
        design.widgets.push(alarm);
        assert!(crate::hmi_gateway::bound_paths(&design).contains("Main.Fault"), "the gateway reads it");
        let mut tank = Widget::new(Preset::builtin(Kind::Tank), 0, design.canvas);
        tank.preset.limits = Some(Limits { warn_high: "80".into(), ..Default::default() });
        design.widgets.push(tank);
        assert!(design.validate().is_ok());
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert_eq!(back, design);
        design.widgets[1].preset.kind = Kind::Text;
        assert!(design.validate().is_err(), "a text has no limits");
        assert_eq!(crate::visu_widgets::fill_level_color(Level::Normal), None);
    }

    #[test]
    fn choices_accept_only_their_values_and_name_the_current_one() {
        let option = |label: &str, value: &str| InputOption { label: label.into(), value: value.into() };
        let mode = Input {
            options: vec![option("Auto", "0"), option("Manual", "1"), option("Off", "2")],
            min: "0".into(),
            max: "1".into(),
            ..Default::default()
        };
        assert_eq!(mode.check("2"), Ok("2".into()), "choices win over the limits");
        assert!(mode.check("3").is_err());
        assert!(mode.check("Auto").is_err(), "the value, not the name, is sent");
        assert_eq!(mode.option_label("1"), Some("Manual"));
        assert_eq!(mode.option_label("1.0"), Some("Manual"), "compared as numbers");
        assert_eq!(mode.option_label("7"), None);
        let mut design = Design::default();
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.binding = "Main.Mode".into();
        numeric.preset.unit = "".into();
        numeric.preset.input = Some(mode);
        design.widgets.push(numeric);
        assert!(design.validate().is_ok());
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
        design.widgets[0].preset.input.as_mut().unwrap().options = vec![option("x", "1"); MAX_INPUT_OPTIONS + 1];
        assert!(design.validate().is_err());
    }

    #[test]
    fn a_decimal_comma_is_read_as_a_point_and_shown_when_the_design_asks() {
        use crate::visu_native::{set_decimal_comma, shown_number};
        assert_eq!(parse_number(" 17,9 "), Some(17.9));
        assert_eq!(parse_number("17.9"), Some(17.9));
        assert_eq!(parse_number("17,9,1"), None);
        let input = Input { min: "15".into(), max: "28".into(), allowed: "0123456789.".into(), ..Default::default() };
        assert_eq!(input.check("21,5"), Ok("21.5".into()), "the PLC gets a point");
        assert_eq!(Limits { warn_high: "25".into(), ..Default::default() }.level("25,5"), Level::Warning);
        assert_eq!(crate::visu_widgets::flow_rate("-2,5 kW"), Some(-2.5));
        set_decimal_comma(false);
        assert_eq!(shown_number("17.9 °C"), "17.9 °C");
        set_decimal_comma(true);
        assert_eq!(shown_number("17.9 °C"), "17,9 °C");
        assert_eq!(shown_number("428.6 kW | -77.4 kW"), "428,6 kW | -77,4 kW");
        assert_eq!(shown_number("MAIN_1.TEMP_REAL"), "MAIN_1.TEMP_REAL", "names keep their points");
        assert_eq!(shown_number("Last 17  ·  Min 1.5"), "Last 17  ·  Min 1,5");
        set_decimal_comma(false);
        let mut design = Design { decimal_comma: true, ..Default::default() };
        design.widgets.push(Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas));
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert!(back.decimal_comma);
    }

    #[test]
    fn a_pin_input_allows_only_its_characters_and_never_repeats_the_value() {
        let pin = Input {
            allowed: "0123456789".into(),
            password: true,
            keypad: true,
            ..Default::default()
        };
        assert_eq!(pin.check("4711"), Ok("4711".into()));
        for refused in ["47.1", "-12", "12a"] {
            let error = pin.check(refused).unwrap_err();
            assert!(!error.contains(refused), "a secret is not repeated: {error}");
        }
        assert_eq!(pin.keys(), "7894561230".chars().collect::<Vec<_>>(), "no sign or point");
        assert_eq!(Input::default().keys().len(), 12);
        let open = Input { allowed: "0123456789".into(), ..Default::default() };
        assert!(open.check("12a").unwrap_err().contains("12a"), "an ordinary value is named");
        let mut design = Design::default();
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.binding = "Main.Pin".into();
        numeric.preset.input = Some(pin);
        design.widgets.push(numeric);
        assert_eq!(design.secrets(), ["Main.Pin".to_owned()].into());
        let back: Design = toml::from_str(&toml::to_string(&design).unwrap()).unwrap();
        assert_eq!(back, design);
    }

    #[test]
    fn operator_input_checks_numbers_against_the_limits() {
        let input = Input { min: "15".into(), max: "28".into(), ..Default::default() };
        assert!(input.valid());
        assert_eq!(input.check(" 22.5 "), Ok("22.5".into()));
        assert_eq!(input.check("15"), Ok("15".into()));
        for refused in ["14.9", "28.01", "warm", "", "NaN", "inf"] {
            assert!(input.check(refused).is_err(), "{refused}");
        }
        assert_eq!(input.range_text(), "15 – 28");
        assert_eq!(Input { min: "-5".into(), ..Default::default() }.range_text(), "≥ -5");
        assert!(Input::default().check("1e6").is_ok(), "no limits");
        // Limits that are not numbers, or the wrong way round, refuse every value.
        for broken in [Input { min: "-".into(), max: String::new(), ..Default::default() }, Input { min: "30".into(), max: "10".into(), ..Default::default() }] {
            assert!(!broken.valid());
            assert!(broken.check("20").is_err());
        }
        // Only a Numeric widget takes operator input, and the design lists it with its path.
        let mut design = Design::default();
        let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
        numeric.preset.binding = " Main.Setpoint ".into();
        numeric.preset.input = Some(input.clone());
        design.widgets.push(numeric);
        assert!(design.validate().is_ok());
        assert_eq!(design.inputs().collect::<Vec<_>>(), [("Main.Setpoint", &input)]);
        design.widgets[0].preset.kind = Kind::Gauge;
        assert!(design.validate().is_err());
    }

    #[test]
    fn hidden_widgets_stay_in_design_and_are_excluded_from_panel_visibility() {
        let mut design = Design::default();
        let panel = design.create_panel().unwrap();
        let mut widget = Widget::new(Preset::builtin(Kind::Button), 1, design.canvas);
        widget.panel = panel.clone();
        assert!(widget.visible_in(&panel));
        widget.hidden = true;
        assert!(!widget.visible_in(&panel));
        widget.panel.clear();
        assert!(!widget.visible_in(&panel));
        design.widgets.push(widget);
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert!(restored.widgets[1].hidden);
        assert!(!restored.widgets[1].visible_in(&panel));
    }

    #[test]
    fn locked_resize_preserves_ratio_from_either_field_and_at_canvas_edge() {
        let canvas = Canvas::Standard;
        let mut widget = Widget::new(Preset::builtin(Kind::Button), 0, canvas);
        widget.width = 160;
        widget.height = 80;
        widget.locked_aspect = Some([160, 80]);
        widget.resize(240, 80, canvas);
        assert_eq!((widget.width, widget.height), (240, 120));
        widget.resize(240, 90, canvas);
        assert_eq!((widget.width, widget.height), (180, 90));
        widget.x = canvas.dimensions().0 - 180;
        widget.resize(300, 90, canvas);
        assert_eq!((widget.width, widget.height), (180, 90));
        widget.layout_locked = true;
        let design = Design {
            widgets: vec![widget],
            ..Default::default()
        };
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored.widgets[0].locked_aspect, Some([160, 80]));
        assert!(restored.widgets[0].layout_locked);
    }

    #[test]
    fn button_tooltip_is_optional_and_icon_only_buttons_can_use_the_destination() {
        let mut action: PanelAction =
            serde_json::from_str(r#"{"label":"","target":" Overview "}"#).unwrap();
        assert_eq!(action.help_text(), Some("Overview"));
        action.label = "Home".into();
        assert_eq!(action.help_text(), None);
        action.tooltip = " Open the overview ".into();
        let saved = serde_json::to_string(&action).unwrap();
        let restored: PanelAction = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.help_text(), Some("Open the overview"));
    }

    #[test]
    fn missing_panel_targets_include_rail_children_and_ignore_unassigned_buttons() {
        let mut design = Design::default();
        let panel = design.create_panel().unwrap();
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 1, design.canvas);
        rail.preset.actions = ["", "  ", panel.as_str(), "Missing"]
            .into_iter()
            .map(|target| PanelAction {
                target: target.into(),
                ..Default::default()
            })
            .collect();
        let mut button = Widget::new(Preset::builtin(Kind::Button), 2, design.canvas);
        button.preset.actions[0].target = "Another missing panel".into();
        design.widgets.extend([rail, button]);
        assert_eq!(
            design.missing_panel_targets().collect::<Vec<_>>(),
            vec![(1, 3), (2, 0)]
        );
    }

    #[test]
    fn removing_panel_cleans_up_members_and_navigation() {
        let mut design = Design::default();
        let first = design.create_panel().unwrap();
        let removed = design.create_panel().unwrap();
        design.start_panel = removed.clone();
        let mut member = Widget::new(Preset::builtin(Kind::Text), 2, design.canvas);
        member.panel = removed.clone();
        let mut button = Preset::builtin(Kind::Button);
        button.actions[0].target = removed;
        button.actions[0].icon = Some("house".into());
        design.palette.push(button.clone());
        design
            .widgets
            .extend([member, Widget::new(button, 3, design.canvas)]);

        design.remove_widget(1);
        assert_eq!(design.panel_keys(), vec![first.as_str()]);
        assert_eq!(design.initial_panel(), first);
        assert!(design.start_panel.is_empty());
        assert_eq!(design.widgets.len(), 2);
        let action = &design.widgets[1].preset.actions[0];
        assert!(action.target.is_empty());
        assert_eq!(action.icon.as_deref(), Some("house"));
        assert!(design.palette[0].actions[0].target.is_empty());
        assert!(design.validate().is_ok());
    }

    #[test]
    fn start_panel_is_persisted_and_follows_panel_rename() {
        let mut design = Design::default();
        let first = design.create_panel().unwrap();
        let second = design.create_panel().unwrap();
        assert_eq!(design.initial_panel(), first);
        design.start_panel = second;
        let mut restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored.initial_panel(), design.start_panel);
        let index = restored.widgets.len() - 1;
        restored.rename_panel(index, "Overview").unwrap();
        assert_eq!(restored.initial_panel(), "Overview");
        restored.widgets.remove(index);
        assert_eq!(restored.initial_panel(), first);
    }

    #[test]
    fn detached_button_preserves_navigation_appearance_and_panel() {
        let mut design = Design::default();
        let panel = design.create_panel().unwrap();
        let rail = design.widgets.len();
        let mut widget = Widget::new(Preset::builtin(Kind::ButtonRail), rail, design.canvas);
        widget.panel = panel.clone();
        widget.preset.button_margin = 3;
        widget.preset.actions.push(PanelAction {
            label: "Overview".into(),
            target: panel.clone(),
            icon: Some("house".into()),
            width: Some(68),
            height: Some(32),
            alignment: ButtonAlignment::None,
            position: Some(ButtonPosition { x: 24, y: 65 }),
            ..Default::default()
        });
        design.widgets.push(widget);
        assert!(design.detach_rail_button(rail, 1).is_err());
        let detached = design.detach_rail_button(rail, 0).unwrap();
        assert!(design.widgets[rail].preset.actions.is_empty());
        let button = &design.widgets[detached];
        assert_eq!(button.preset.kind, Kind::Button);
        assert_eq!(button.panel, panel);
        assert_eq!(button.preset.actions[0].target, panel);
        assert_eq!(button.preset.actions[0].icon.as_deref(), Some("house"));
        assert_eq!((button.width, button.height), (90, 50));
        assert!(button.preset.title.is_empty());
        assert!(design.validate().is_ok());
    }

    #[test]
    fn dropping_button_preserves_its_action_and_duplicates_panel_contents() {
        let mut design = Design::default();
        let panel = design.create_panel().unwrap();
        let mut button = Widget::new(Preset::builtin(Kind::Button), 1, design.canvas);
        button.preset.title = "Overview".into();
        button.preset.actions[0].label.clear();
        button.preset.actions[0].target = panel.clone();
        let margins = ButtonMargins {
            left: 1,
            right: 2,
            top: 3,
            bottom: 4,
        };
        button.preset.actions[0].margins = Some(margins);
        button.preset.actions[0].icon = Some("home".into());
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 2, design.canvas);
        rail.preset.button_margin = 6;
        let mut member = Widget::new(Preset::builtin(Kind::Button), 3, design.canvas);
        member.panel = panel.clone();
        member.preset.actions[0].target = panel.clone();
        design.widgets.extend([button, rail, member]);
        assert_eq!(design.move_button_to_rail(1, 2).unwrap(), 1);
        assert_eq!(design.widgets[1].preset.actions[0].label, "Overview");
        assert_eq!(design.widgets[1].preset.actions[0].target, panel);
        assert_eq!(design.widgets[1].preset.button_margin, 6);
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored.widgets[1].preset.actions[0].margins, Some(margins));
        assert_eq!(
            restored.widgets[1].preset.actions[0].icon,
            Some("home".into())
        );
        let (selection, copy) = design.duplicate_panel(0).unwrap();
        assert_ne!(copy, panel);
        assert_eq!(design.widgets[selection].panel, copy);
        assert_eq!(design.widgets[selection + 1].preset.actions[0].target, copy);
        assert_eq!(design.widgets[1].preset.actions[0].target, panel);
        assert_eq!(design.widgets.len(), 5);
        design.validate().unwrap();
    }

    #[test]
    fn renaming_panel_retargets_members_and_buttons_atomically() {
        let mut design = Design::default();
        let mut panel = Widget::new(Preset::builtin(Kind::Panel), 0, design.canvas);
        panel.panel = "Overview".into();
        let mut member = Widget::new(Preset::builtin(Kind::Trend), 1, design.canvas);
        member.panel = "Overview".into();
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 2, design.canvas);
        rail.preset.actions.push(PanelAction {
            label: "View".into(),
            target: "Overview".into(),
            ..Default::default()
        });
        let mut other = Widget::new(Preset::builtin(Kind::Panel), 3, design.canvas);
        other.panel = "Other".into();
        design.palette.push(rail.preset.clone());
        design.widgets.extend([panel, member, rail, other]);
        let original = design.clone();
        assert!(design.rename_panel(0, "Other").is_err());
        assert!(design.rename_panel(0, "").is_err());
        assert_eq!(design, original);
        assert!(design.rename_panel(0, " Process ").unwrap());
        assert_eq!(design.widgets[0].panel, "Process");
        assert_eq!(design.widgets[1].panel, "Process");
        assert_eq!(design.widgets[2].preset.actions[0].target, "Process");
        assert_eq!(design.palette[0].actions[0].target, "Process");
        assert!(design.widgets[2].panel.is_empty());
        assert_eq!(design.widgets[3].panel, "Other");
    }

    #[test]
    fn panels_and_button_actions_survive_project_serialization() {
        let mut design = Design::default();
        let mut panel = Widget::new(Preset::builtin(Kind::Panel), 0, design.canvas);
        panel.panel = "Trends".into();
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 1, design.canvas);
        rail.preset.actions.push(PanelAction {
            label: "Trends".into(),
            target: "Trends".into(),
            ..Default::default()
        });
        design.widgets.extend([panel, rail]);
        assert_eq!(design.panel_keys(), vec!["Trends"]);
        assert!(!design.widgets[0].visible_in("Overview"));
        assert!(design.widgets[1].visible_in("Overview"));
        design.validate().unwrap();
        assert_eq!(
            toml::from_str::<Design>(&toml::to_string(&design).unwrap()).unwrap(),
            design
        );
    }

    #[test]
    fn exports_icon_only_compact_buttons_with_legacy_names() {
        let mut design = Design {
            target: Target::Web,
            ..Default::default()
        };
        let mut button = Widget::new(Preset::builtin(Kind::Button), 0, design.canvas);
        button.width = 36;
        button.height = 36;
        button.preset.actions[0].label.clear();
        button.preset.actions[0].icon = Some("home".into());
        design.widgets.push(button);
        let html = design.export().unwrap();
        assert!(html.contains("id=\"lucide\">{\"house\":["));
        assert!(!html.contains("__VISU_LUCIDE"));
        assert!(crate::visu_lucide::search("building").any(|name| name == "house"));
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored, design);
    }

    #[test]
    fn web_export_describes_every_component_kind_and_bundles_its_icons() {
        let mut design = Design {
            target: Target::Web,
            ..Default::default()
        };
        for (index, kind) in Kind::ALL.into_iter().enumerate() {
            design
                .widgets
                .push(Widget::new(Preset::builtin(kind), index, design.canvas));
        }
        let html = design.export().unwrap();
        assert!(!html.contains("__VISU_"));
        assert!(html.contains(r#""energy_flow":{"frameless":false,"icons":["zap","#));
        assert!(html.contains(r#""tank":{"frameless":true,"icons":[],"sample":"63%"}"#));
        assert!(html.contains("\"utility-pole\":[["));
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored, design);
    }

    #[test]
    fn table_and_alarm_rows_roundtrip_and_are_limited_to_their_kinds() {
        let mut design = Design {
            target: Target::Web,
            ..Default::default()
        };
        let mut alarms = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        alarms.preset.rows = vec![
            DataRow {
                label: "Tank high".into(),
                binding: "T101.High".into(),
                ..Default::default()
            },
            DataRow {
                label: "Pump warm".into(),
                binding: "P101.Warm".into(),
                severity: Severity::Medium,
                ..Default::default()
            },
        ];
        let mut table = Widget::new(Preset::builtin(Kind::Table), 1, design.canvas);
        table.preset.rows = vec![DataRow {
            label: "Level".into(),
            binding: "T101.Level".into(),
            unit: "%".into(),
            ..Default::default()
        }];
        design.widgets.extend([alarms, table]);
        let html = design.export().unwrap();
        assert!(html.contains(r#""rows":[{"label":"Tank high","binding":"T101.High"},"#));
        assert!(html.contains(r#""severity":"medium""#));
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored, design);
        assert_eq!(
            toml::from_str::<Design>(&toml::to_string(&design).unwrap()).unwrap(),
            design
        );

        let mut misplaced = design.clone();
        misplaced.widgets[1].preset.kind = Kind::Numeric;
        assert!(misplaced.validate().is_err());
        let mut crowded = design.clone();
        crowded.widgets[1].preset.rows = vec![DataRow::default(); MAX_DATA_ROWS + 1];
        assert!(crowded.validate().is_err());
        crowded.widgets[1].preset.rows.pop();
        assert!(crowded.validate().is_ok());
    }

    #[test]
    fn embedded_pictures_roundtrip_export_and_respect_limits() {
        let picture = ImageData::from_image(image::DynamicImage::ImageRgb8(
            image::RgbImage::from_pixel(40, 20, image::Rgb([200, 120, 30])),
        ))
        .unwrap();
        let mut design = Design {
            target: Target::Web,
            ..Default::default()
        };
        let mut widget = Widget::new(Preset::builtin(Kind::Image), 0, design.canvas);
        widget.preset.image = picture.clone();
        widget.preset.image_fit = ImageFit::Cover;
        design.widgets.push(widget);
        let html = design.export().unwrap();
        assert!(html.contains(&format!(r#""image":"{}""#, picture.as_str())));
        assert!(html.contains(r#""image_fit":"cover""#));
        let restored: Design = serde_json::from_str(&design.export_json().unwrap()).unwrap();
        assert_eq!(restored, design);
        assert_eq!(
            toml::from_str::<Design>(&toml::to_string(&design).unwrap()).unwrap(),
            design
        );

        let mut misplaced = design.clone();
        misplaced.widgets[0].preset.kind = Kind::Numeric;
        assert!(misplaced.validate().is_err());
        let mut heavy = design.clone();
        let large = ImageData::deserialize(serde_json::Value::String(format!(
            "data:image/png;base64,{}",
            "A".repeat(crate::visu_image::MAX_IMAGE_CHARS - 40)
        )))
        .unwrap();
        assert!(large.valid());
        for index in 0..9 {
            let mut copy = Widget::new(Preset::builtin(Kind::Image), index, heavy.canvas);
            copy.preset.image = large.clone();
            heavy.widgets.push(copy);
        }
        assert!(heavy.validate().is_err());
        heavy.widgets.truncate(8);
        assert!(heavy.validate().is_ok());
    }

    #[test]
    fn web_design_can_be_saved_as_editable_json() {
        let mut design = Design::default();
        design.set_canvas(Canvas::Portrait);
        design.widgets.push(Widget::new(
            Preset::builtin(Kind::Numeric),
            0,
            design.canvas,
        ));
        let path =
            std::env::temp_dir().join(format!("procerion-visu-web-{}.json", std::process::id()));
        std::fs::write(&path, design.export_json().unwrap()).unwrap();
        let loaded = Design::read_json(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(loaded.unwrap(), design);
    }

    #[test]
    fn changing_canvas_preserves_relative_geometry_and_exports_dimensions() {
        let mut design = Design::default();
        design.widgets.push(Widget::new(
            Preset::builtin(Kind::Numeric),
            0,
            design.canvas,
        ));
        design.set_canvas(Canvas::Portrait);
        assert_eq!((design.widgets[0].x, design.widgets[0].width), (12, 180));
        assert!(design.validate().is_ok());
        assert!(design
            .export()
            .unwrap()
            .contains("width:600px;height:1000px"));
        let older: Design = serde_json::from_str(r#"{"target":"native_rust"}"#).unwrap();
        assert_eq!(older.canvas, Canvas::Standard);
    }

    #[test]
    fn palette_transfer_preserves_canvas_and_skips_duplicate_presets() {
        let mut source = Design::default();
        let mut climate = Preset::builtin(Kind::Climate);
        assert_eq!(climate.sample_value(), climate.default_sample());
        climate.sample = "20 °C  ·  720 ppm CO₂".into();
        source.palette.push(climate);
        let json = source.export_palette().unwrap();
        let mut destination = Design::default();
        let widget = Widget::new(Preset::builtin(Kind::Lighting), 0, Canvas::Standard);
        destination.widgets.push(widget.clone());
        assert_eq!(destination.import_palette(json.as_bytes()).unwrap(), 1);
        assert_eq!(destination.import_palette(json.as_bytes()).unwrap(), 0);
        assert_eq!(destination.widgets, vec![widget]);
        assert_eq!(destination.palette, source.palette);
        let invalid = json.replace(r#""version": 1"#, r#""version": 2"#);
        assert!(destination.import_palette(invalid.as_bytes()).is_err());
        assert_eq!(destination.palette, source.palette);
    }

    #[test]
    fn exports_web_as_inert_data_and_native_as_roundtrippable_layout() {
        let mut design = Design::default();
        let mut preset = Preset::builtin(Kind::VirtualControls);
        preset.title = "</script><script>alert(1)</script>".into();
        design
            .widgets
            .push(Widget::new(preset.clone(), 0, Canvas::Standard));
        design.palette.push(preset);
        let web = design.export().unwrap();
        assert!(!web.contains("</script><script>alert(1)"));
        assert!(web.contains(r"\u003c/script>"));
        design.target = Target::NativeRust;
        assert_eq!(
            serde_json::from_str::<Design>(&design.export().unwrap()).unwrap(),
            design
        );
    }

    #[test]
    fn rejects_out_of_bounds_geometry_and_keeps_dragging_inside_canvas() {
        let mut design = Design::default();
        let mut widget = Widget::new(Preset::builtin(Kind::Toolpath), 0, Canvas::Standard);
        let (width, _) = Canvas::Standard.dimensions();
        widget.move_by(2000, -500, Canvas::Standard);
        assert_eq!((widget.x, widget.y), (width - widget.width, 0));
        design.widgets.push(widget);
        assert!(design.validate().is_ok());
        design.widgets[0].width = width + 1;
        assert!(design.validate().is_err());
    }
}

#[cfg(test)]
mod parameter_tests {
    use super::*;
    use crate::hmi_gateway::resolve_command;
    use crate::hmi_link::CommandAction;
    use crate::visu_signals::Signal;

    fn row(kind: ParameterKind, label: &str, binding: &str) -> DataRow {
        DataRow {
            label: label.into(),
            binding: binding.into(),
            kind,
            input: match kind {
                ParameterKind::Number => Some(Input { min: "1".into(), max: "8".into(), ..Default::default() }),
                ParameterKind::Time => {
                    Some(Input { min: "1s".into(), max: "T#10m".into(), time: true, ..Default::default() })
                }
                _ => None,
            },
            ..Default::default()
        }
    }

    fn mpbus_page() -> Design {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::Parameters), 0, design.canvas);
        list.preset.rows = vec![
            row(ParameterKind::Heading, "MP-Bus", ""),
            row(ParameterKind::Number, "Address", "POU.Address"),
            row(ParameterKind::Time, "Learn time", "POU.LearnTime"),
            row(ParameterKind::Button, "Learn", "POU.Learn"),
            DataRow { confirm: true, ..row(ParameterKind::Switch, "Enable", "POU.Enable") },
            row(ParameterKind::Value, "Error", "POU.ErrorId"),
        ];
        list.preset.rows[3].unit = "Learn".into();
        design.widgets.push(list);
        design
    }

    #[test]
    fn times_are_read_and_shown_as_iec_literals() {
        for (text, ms) in [
            ("T#1m30s", Some(90_000)),
            ("2m", Some(120_000)),
            ("1.5s", Some(1500)),
            ("5000.000 ms", Some(5000)),
            ("30", Some(30_000)),
            ("TIME#1h", Some(3_600_000)),
            ("1d2h", Some(93_600_000)),
            ("0,5s", Some(500)),
            ("T#0s", Some(0)),
            ("x", None),
            ("-1", None),
            ("0.0001", None),
            ("5 parsecs", None),
        ] {
            assert_eq!(parse_time_ms(text), ms, "{text}");
        }
        assert_eq!(time_text(90_000), "T#1m30s");
        assert_eq!(time_text(1500), "T#1s500ms");
        assert_eq!(time_text(93_600_000), "T#1d2h");
        assert_eq!(time_text(0), "T#0s");
    }

    #[test]
    fn a_time_input_checks_its_limits_and_writes_milliseconds() {
        let input = Input { min: "1s".into(), max: "T#10m".into(), time: true, ..Default::default() };
        assert!(input.valid());
        assert_eq!(input.check("2m").unwrap(), "T#120000ms");
        assert_eq!(input.check("T#1m30s").unwrap(), "T#90000ms");
        assert!(input.check("500ms").unwrap_err().contains("below the minimum"));
        assert!(input.check("11m").unwrap_err().contains("above the maximum"));
        assert!(input.check("soon").unwrap_err().contains("not a time"));
        assert!(!Input { min: "2m".into(), max: "1m".into(), time: true, ..Default::default() }.valid());
        assert!(!Input { min: "five".into(), time: true, ..Default::default() }.valid());
        assert!(!Input { time: true, slider: true, ..Default::default() }.valid());
    }

    #[test]
    fn parameter_rows_are_inputs_and_commands_the_gateway_accepts() {
        let design = mpbus_page();
        design.validate().unwrap();
        let inputs: Vec<(String, Input)> =
            design.inputs().map(|(path, input)| (path.to_owned(), input.clone())).collect();
        assert_eq!(
            inputs.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(),
            ["POU.Address", "POU.LearnTime"]
        );
        let commands = design.commands();
        assert_eq!(commands.len(), 2);
        assert_eq!((commands[0].path.as_str(), commands[0].kind), ("POU.Learn", CommandKind::Momentary));
        assert_eq!(
            (commands[1].path.as_str(), commands[1].kind, commands[1].confirm),
            ("POU.Enable", CommandKind::Toggle, true)
        );
        let served = (&commands[..], &inputs[..]);
        // Number and time within the limits; the time is written as milliseconds.
        assert_eq!(resolve_command(served, "POU.Address", CommandAction::Input, "3", None).unwrap().1, "3");
        assert!(resolve_command(served, "POU.Address", CommandAction::Input, "9", None).is_err());
        assert_eq!(
            resolve_command(served, "POU.LearnTime", CommandAction::Input, "2m", None).unwrap(),
            ("POU.LearnTime".to_owned(), "T#120000ms".to_owned())
        );
        // The button writes TRUE while held, FALSE when released; the switch toggles.
        assert_eq!(resolve_command(served, "POU.Learn", CommandAction::Press, "", None).unwrap().1, "TRUE");
        assert_eq!(resolve_command(served, "POU.Learn", CommandAction::Release, "", None).unwrap().1, "FALSE");
        let off = Signal::Text("FALSE".into());
        assert_eq!(resolve_command(served, "POU.Enable", CommandAction::Toggle, "", Some(&off)).unwrap().1, "TRUE");
        // A read-only row writes nothing.
        assert!(resolve_command(served, "POU.ErrorId", CommandAction::Input, "0", None).is_err());
        assert!(resolve_command(served, "POU.ErrorId", CommandAction::Toggle, "", Some(&off)).is_err());
        // The gateway publishes every row's variable.
        let paths = crate::hmi_gateway::bound_paths(&design);
        for path in ["POU.Address", "POU.LearnTime", "POU.Learn", "POU.Enable", "POU.ErrorId"] {
            assert!(paths.contains(path), "{path}");
        }
    }

    #[test]
    fn parameter_rows_are_checked_and_only_lists_take_them() {
        let mut design = mpbus_page();
        design.widgets[0].preset.rows[2].input.as_mut().unwrap().time = false;
        assert!(design.validate().is_err(), "a Time row needs a time input");
        let mut design = mpbus_page();
        design.widgets[0].preset.rows[3].confirm = true;
        assert!(design.validate().is_err(), "only a switch asks first");
        let mut design = mpbus_page();
        design.widgets[0].preset.rows[1].input.as_mut().unwrap().password = true;
        assert!(design.validate().is_err(), "no secrets in a list");
        let mut design = mpbus_page();
        design.widgets[0].preset.rows = vec![DataRow::default(); MAX_PARAMETER_ROWS + 1];
        assert!(design.validate().is_err());
        // A table keeps plain rows: no parameter kinds, inputs or commands.
        let mut table = Design::default();
        let mut widget = Widget::new(Preset::builtin(Kind::Table), 0, table.canvas);
        widget.preset.rows = vec![row(ParameterKind::Switch, "Pump", "Main.Pump")];
        table.widgets.push(widget);
        assert!(table.validate().is_err());
        table.widgets[0].preset.rows[0].kind = ParameterKind::Value;
        table.validate().unwrap();
        assert!(table.commands().is_empty() && table.inputs().next().is_none());
    }

    #[test]
    fn a_parameter_list_survives_the_project_file_and_old_rows_still_read() {
        let design = mpbus_page();
        let text = toml::to_string(&design).unwrap();
        let back: Design = toml::from_str(&text).unwrap();
        assert_eq!(back, design, "{text}");
        let json = serde_json::to_string(&design).unwrap();
        assert_eq!(serde_json::from_str::<Design>(&json).unwrap(), design);
        // A row saved before parameter lists existed reads as a read-only value.
        let old: DataRow =
            serde_json::from_str("{\"label\":\"Level\",\"binding\":\"Main.Level\",\"unit\":\"%\"}").unwrap();
        assert_eq!(old.kind, ParameterKind::Value);
        assert!(old.input.is_none() && !old.confirm);
    }
}

#[cfg(test)]
mod served_tests {
    use super::*;

    #[test]
    fn an_exported_page_is_not_served_and_a_served_page_knows_its_hmi() {
        let design = Design::default();
        assert!(design.export().unwrap().contains(r#"id="served">null</script>"#));
        let native = Design { target: Target::NativeRust, ..Design::default() };
        let page = native.export_served("sone-2", "Sone </script> 2", true).unwrap();
        assert!(page.starts_with("<!doctype html>"), "native designs are served as web pages");
        // A name cannot close the script element it is embedded in.
        assert!(page.contains(r#"{"hmi":"sone-2","name":"Sone \u003c/script> 2","token":true}"#));
        assert!(!page.contains("Sone </script>"));
    }
}
