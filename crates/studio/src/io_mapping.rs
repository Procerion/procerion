//! Explicit draft channel bindings. These do not install a runtime I/O driver.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DataType {
    Bool,
    Int,
    Word,
}
impl DataType {
    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_uppercase().as_str() {
            "BOOL" => Some(Self::Bool),
            "INT" => Some(Self::Int),
            "WORD" => Some(Self::Word),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Input,
    Output,
}
impl Direction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Input => crate::i18n::tr("Input channel"),
            Self::Output => crate::i18n::tr("Output channel"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub source: String,
    pub scope: String,
    pub instance: String,
    pub path: String,
    pub datatype: DataType,
    pub writable: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub id: u16,
    pub name: String,
    pub direction: Direction,
    pub datatype: DataType,
    pub function: u8,
    pub address: u16,
    pub bit: Option<u8>,
    pub address_confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
}
impl Channel {
    pub fn new(id: u16) -> Self {
        Self {
            id,
            name: format!("Channel_{id}"),
            direction: Direction::Input,
            datatype: DataType::Bool,
            function: 2,
            address: 0,
            bit: None,
            address_confirmed: false,
            target: None,
        }
    }
    pub fn from_description(
        id: u16,
        definition: &plc_catalog::device_library::ProcessChannel,
    ) -> Self {
        let mut channel = Self::new(id);
        channel.name = definition.name.clone();
        channel.direction = if definition.input {
            Direction::Input
        } else {
            Direction::Output
        };
        if definition.datatype == "WORD" {
            channel.datatype = DataType::Word;
            channel.function = if definition.input { 4 } else { 3 };
        } else if !definition.input {
            channel.function = 1;
        }
        channel
    }
    pub fn accepts(&self, target: &Target) -> bool {
        self.datatype == target.datatype && (self.direction == Direction::Output || target.writable)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.id == 0 || self.name.trim().is_empty() || self.name.len() > 128 {
            return Err("Invalid channel identity".into());
        }
        if !(1..=4).contains(&self.function)
            || (self.function <= 2 && (self.datatype != DataType::Bool || self.bit.is_some()))
            || (self.function >= 3
                && ((self.datatype == DataType::Bool && self.bit.is_none())
                    || (self.datatype != DataType::Bool && self.bit.is_some())))
            || self.bit.is_some_and(|bit| bit > 15)
        {
            return Err("Channel type, read function and bit index disagree".into());
        }
        if self.direction == Direction::Output && !matches!(self.function, 1 | 3) {
            return Err("Output channels require coil or holding-register area".into());
        }
        if let Some(target) = &self.target {
            if !self.accepts(target) || target.path.trim().is_empty() || target.path.len() > 256 {
                return Err("Incompatible mapping target".into());
            }
        }
        Ok(())
    }
}
pub(crate) fn persistent_variable(
    symbol: &crate::semantic::Symbol,
    objects: &[crate::objects::Object],
    main: &str,
) -> bool {
    let source = match symbol.location.object {
        Some(index) => match objects.get(index) {
            Some(object)
                if matches!(
                    object.language,
                    crate::objects::Language::Fbd | crate::objects::Language::Ld
                ) =>
            {
                format!("PROGRAM P\n{}", object.declarations)
            }
            Some(object) => object.source.clone(),
            None => return false,
        },
        None => main.to_owned(),
    };
    let offset = source
        .split_inclusive('\n')
        .take(symbol.location.line.saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    let column = source
        .get(offset..)
        .unwrap_or("")
        .chars()
        .take(symbol.location.column.saturating_sub(1))
        .map(char::len_utf8)
        .sum::<usize>();
    let position = offset + column;
    let mut section = String::new();
    for token in st_language::lex(&source, st_language::Dialect::Portable)
        .into_iter()
        .take_while(|token| token.bytes.start < position)
    {
        if token.kind == st_language::Kind::Keyword {
            let word = source[token.bytes].to_ascii_uppercase();
            if word == "END_VAR" {
                section.clear();
            } else if word == "VAR" || word.starts_with("VAR_") {
                section = word;
            }
        }
    }
    matches!(
        section.as_str(),
        "VAR" | "VAR_GLOBAL" | "VAR_INPUT" | "VAR_OUTPUT"
    )
}

/// Only task-bound program instances and globals are candidates. FB types are never instances.
pub fn candidates(
    report: &crate::semantic::Report,
    calls: &[crate::task::Call],
    objects: &[crate::objects::Object],
    main: &str,
) -> Vec<Target> {
    let mut result = Vec::new();
    for symbol in report
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == "variable" && !symbol.external)
    {
        if !persistent_variable(symbol, objects, main) {
            continue;
        }
        if symbol.scope == "GLOBAL" {
            if let Some(datatype) = DataType::parse(&symbol.datatype) {
                result.push(Target {
                    source: symbol.location.source.clone(),
                    scope: "GLOBAL".into(),
                    instance: String::new(),
                    path: symbol.name.clone(),
                    datatype,
                    writable: true,
                });
            }
            continue;
        }
        let Some(program) = report.symbols.iter().find(|item| {
            item.kind == "program"
                && item.name.eq_ignore_ascii_case(&symbol.scope)
                && item.location.object == symbol.location.object
        }) else {
            continue;
        };
        let reference = program
            .location
            .object
            .and_then(|index| objects.get(index))
            .map_or("@main", |object| object.name.as_str());
        for call in calls
            .iter()
            .filter(|call| call.program.eq_ignore_ascii_case(reference))
        {
            if let Some(datatype) = DataType::parse(&symbol.datatype) {
                result.push(Target {
                    source: symbol.location.source.clone(),
                    scope: symbol.scope.clone(),
                    instance: call.instance.clone(),
                    path: format!("{}.{}", call.instance, symbol.name),
                    datatype,
                    writable: true,
                });
            } else if let Some(block) = report.symbols.iter().find(|item| {
                item.kind == "functionBlock"
                    && item.name.eq_ignore_ascii_case(&symbol.datatype)
                    && !item.external
            }) {
                for parameter in &block.parameters {
                    if !matches!(parameter.direction.as_str(), "VAR_INPUT" | "VAR_OUTPUT") {
                        continue;
                    }
                    if let Some(datatype) = DataType::parse(&parameter.datatype) {
                        result.push(Target {
                            source: symbol.location.source.clone(),
                            scope: symbol.scope.clone(),
                            instance: call.instance.clone(),
                            path: format!("{}.{}.{}", call.instance, symbol.name, parameter.name),
                            datatype,
                            writable: parameter.direction == "VAR_INPUT",
                        });
                    }
                }
            }
        }
    }
    result.sort_by(|left, right| left.path.cmp(&right.path));
    result.dedup();
    result
}
fn target_picker(
    ui: &mut eframe::egui::Ui,
    channel: &mut Channel,
    candidates: &[Target],
    current: bool,
    search: &mut String,
) {
    use eframe::egui;
    let label = channel.target.as_ref().map_or_else(
        || crate::i18n::tr("Velg variabel …").to_owned(),
        |target| format!("{} · {}", target.path, target.source),
    );
    let mut matches = 0;
    egui::ComboBox::from_id_salt(("io-target", channel.id))
        .selected_text(label)
        .width(ui.available_width().clamp(120., 360.))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.add(crate::theme::field(search));
            if ui
                .selectable_label(channel.target.is_none(), "—")
                .on_hover_text(crate::i18n::tr("Ingen kobling"))
                .clicked()
            {
                channel.target = None;
                procerion_ui::menu::close(ui);
            }
            for target in candidates.iter().filter(|target| {
                channel.accepts(target)
                    && format!("{} {}", target.path, target.source)
                        .to_lowercase()
                        .contains(&search.to_lowercase())
            }) {
                matches += 1;
                if ui
                    .add_enabled(
                        current,
                        egui::Button::new(format!("{} · {}", target.path, target.source)),
                    )
                    .clicked()
                {
                    channel.target = Some(target.clone());
                    procerion_ui::menu::close(ui);
                    break;
                }
            }
            if !current {
                ui.weak(crate::i18n::tr("Analyze mapping variables to select a current symbol."));
            } else if matches == 0 {
                ui.weak(crate::i18n::tr("No compatible variables match this search."));
            }
        });
}
pub enum ChannelAction {
    Read(Channel),
    Runtime(Channel),
}
pub struct ChannelDisplay {
    pub read: Option<crate::modbus_view::ChannelStatus>,
    pub runtime: Option<String>,
}
pub fn show(
    ui: &mut eframe::egui::Ui,
    channels: &mut Vec<Channel>,
    candidates: &[Target],
    current: bool,
    search: &mut String,
    can_read: bool,
    channel_display: impl Fn(&Channel) -> ChannelDisplay,
) -> Option<ChannelAction> {
    use eframe::egui;
    let mut read = None;
    let mut remove = None;
    for channel in channels.iter_mut() {
        // Lines between the channels, not a box in a box.
        ui.separator();
        ui.scope(|ui| {
            let details_id=ui.scope_id().with(("io-channel-details",channel.id));
            let mut details_open=ui.ctx().data_mut(|data|data.get_persisted::<bool>(details_id).unwrap_or(false));
            ui.push_id(("quick-mapping", channel.id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!(
                        "{} · {} · {}",
                        channel.name, channel.direction.label(), match channel.datatype {DataType::Bool=>"BOOL",DataType::Int=>"INT",DataType::Word=>"WORD"}
                    ));
                    target_picker(ui, channel, candidates, current, search);
                });
            });
            ui.horizontal_wrapped(|ui| {
                crate::theme::note(ui, crate::i18n::format("FC{} · address {} · {}", &[&format!("{:02}", channel.function), &channel.address.to_string(), (if channel.address_confirmed {crate::i18n::tr("address checked")} else {crate::i18n::tr("address not checked")})]));
                let mut definition=channel.clone();definition.target=None;
                if ui.add_enabled(can_read && definition.validate().is_ok(),egui::Button::new(crate::i18n::tr("Les")))
                    .on_hover_text(crate::i18n::tr("One read at the configured address. Registers are shown as whole raw words. Does not confirm addresses or change mapping.")).clicked() {read=Some(ChannelAction::Read(channel.clone()));}
                let supports_runtime=channel.datatype==DataType::Bool && channel.bit.is_none() && matches!(channel.function,1|2);
                if ui.add_enabled(supports_runtime,egui::Button::new(crate::i18n::tr("Runtime…"))).on_hover_text(crate::i18n::tr("Open runtime connections for this channel. An unconnected channel starts a new connection with its address preselected; you choose the ST variable.")).on_disabled_hover_text(crate::i18n::tr("Direct runtime connection currently supports BOOL coils and digital inputs.")).clicked() {read=Some(ChannelAction::Runtime(channel.clone()));}
                if ui.button(crate::i18n::tr("Details…")).clicked() {details_open=true;}
                if let Some(status) = channel_display(channel).read {
                    if status.pending {ui.spinner(); ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));}
                    let color=if status.failed {crate::theme::error()} else if status.changed {crate::theme::accent()} else {crate::theme::muted()};
                    ui.colored_label(color,status.text).on_hover_text(status.tooltip);
                }
            });
            if let Some(binding)=channel_display(channel).runtime {
                crate::theme::note(ui, binding).on_hover_text(crate::i18n::tr("Project runtime connections for the next build/upload. This does not confirm the running PLC configuration or physical terminal identity. Change connections with Edit connections… above. The variable picker on this card is a separate draft mapping."));
            }
            if let Some(target) = &channel.target {
                if !current || !candidates.contains(target) {
                    ui.colored_label(
                        crate::theme::warning(),
                        crate::i18n::tr("Mapping krever fersk analyse og kontroll av målsymbolet."),
                    );
                }
            }
            if let Err(error) = channel.validate() {
                ui.colored_label(crate::theme::warning(), error);
            }
            if details_open {
                egui::Window::new(crate::i18n::format("Channel details · {}", &[&channel.name.to_string()])).id(details_id).open(&mut details_open).default_width(600.).resizable(true).vscroll(true).show(ui.ctx(),|ui| {

                    ui.add(crate::theme::field(&mut channel.name));
                    ui.horizontal(|ui| {
                        for direction in [Direction::Input, Direction::Output] {
                            if ui
                                .selectable_value(
                                    &mut channel.direction,
                                    direction,
                                    direction.label(),
                                )
                                .changed()
                            {
                                channel.target = None;
                                channel.address_confirmed = false;
                            }
                        }
                        for datatype in [DataType::Bool, DataType::Int, DataType::Word] {
                            if ui
                                .selectable_value(
                                    &mut channel.datatype,
                                    datatype,
                                    format!("{datatype:?}").to_uppercase(),
                                )
                                .changed()
                            {
                                channel.target = None;
                                channel.bit = if datatype == DataType::Bool && channel.function >= 3
                                {
                                    Some(0)
                                } else {
                                    None
                                };
                                channel.address_confirmed = false;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Read FC"));
                        if ui
                            .add(egui::DragValue::new(&mut channel.function).range(1..=4))
                            .changed()
                        {
                            channel.address_confirmed = false;
                        }
                        ui.label(crate::i18n::tr("Startadresse · nullbasert"));
                        if ui
                            .add(egui::DragValue::new(&mut channel.address).range(0..=65535))
                            .changed()
                        {
                            channel.address_confirmed = false;
                        }
                        if channel.function >= 3 && channel.datatype == DataType::Bool {
                            let bit = channel.bit.get_or_insert(0);
                            ui.label("Bit");
                            if ui.add(egui::DragValue::new(bit).range(0..=15)).changed() {
                                channel.address_confirmed = false;
                            }
                        } else {
                            channel.bit = None;
                        }
                    });
                    ui.checkbox(
                        &mut channel.address_confirmed,
                        crate::i18n::tr("Adresse kontrollert mot prosessbildet"),
                    );
                    if ui.button(crate::i18n::tr("Fjern kanal")).clicked() {
                        remove = Some(channel.id);
                    }

                });
            }
            ui.ctx().data_mut(|data|data.insert_persisted(details_id,details_open));
        });
    }
    if let Some(id) = remove {
        channels.retain(|channel| channel.id != id);
    }
    // In a row of its own: a column would stretch the button over the whole width.
    let add = ui
        .horizontal(|ui| {
            ui.add_enabled(
                channels.len() < 128,
                egui::Button::new(crate::i18n::tr("Legg til kanalutkast")),
            )
            .clicked()
        })
        .inner;
    if add {
        let id = channels
            .iter()
            .map(|channel| channel.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        channels.push(Channel::new(id));
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_word_channel_is_raw_and_unconfirmed() {
        let definition = plc_catalog::device_library::ProcessChannel {
            name: "IW1".into(),
            input: true,
            datatype: "WORD".into(),
        };
        let channel = Channel::from_description(1, &definition);
        assert_eq!(channel.datatype, DataType::Word);
        assert_eq!(channel.function, 4);
        assert!(!channel.address_confirmed);
        assert!(channel.target.is_none());
        assert!(channel.validate().is_ok());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; offline analysis only"]
    fn actual_analysis_maps_gvl_program_and_explicit_fb_instances() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut gvl = crate::objects::Object::new(
            None,
            "GVL".into(),
            crate::objects::Kind::Gvl,
            crate::objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL GlobalEnable : BOOL; END_VAR".into();
        let mut fb = crate::objects::Object::new(
            None,
            "Gate".into(),
            crate::objects::Kind::FunctionBlock,
            crate::objects::Language::St,
            "BOOL",
        );
        fb.source = "FUNCTION_BLOCK Gate\nVAR_INPUT Inp : BOOL; END_VAR\nVAR_OUTPUT Out : BOOL; END_VAR\nOut := Inp;\nEND_FUNCTION_BLOCK".into();
        let objects = vec![gvl, fb];
        let main = "PROGRAM Main\nVAR Lamp : BOOL; Motor : Gate; END_VAR\nVAR_TEMP Scratch : BOOL; END_VAR\nMotor(Inp := GlobalEnable); Lamp := Motor.Out;\nEND_PROGRAM";
        let source = crate::source_bundle::assemble_entries(
            &[("Main".into(), None, main.into())],
            None,
            &objects,
        );
        let mut client = crate::semantic::Client::default();
        client.request(source, &eframe::egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while client.busy && std::time::Instant::now() < deadline {
            client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::env::set_current_dir(previous).unwrap();
        assert!(!client.busy);
        let report = client.result.as_ref().unwrap().as_ref().unwrap();
        assert!(!report
            .diagnostics
            .iter()
            .any(|finding| finding.severity == "error"));
        let calls = vec![crate::task::Call {
            program: "@main".into(),
            instance: "MainInstance".into(),
        }];
        let targets = candidates(report, &calls, &objects, main);
        assert!(targets
            .iter()
            .any(|target| target.path.eq_ignore_ascii_case("GlobalEnable")));
        assert!(targets
            .iter()
            .any(|target| target.path.eq_ignore_ascii_case("MainInstance.Lamp")));
        assert!(targets.iter().any(|target| target
            .path
            .eq_ignore_ascii_case("MainInstance.Motor.Inp")
            && target.writable));
        assert!(targets.iter().any(|target| target
            .path
            .eq_ignore_ascii_case("MainInstance.Motor.Out")
            && !target.writable));
        assert!(!targets
            .iter()
            .any(|target| target.path.to_uppercase().contains("SCRATCH")));
        assert!(!candidates(report, &[], &objects, main)
            .iter()
            .any(|target| target.path.contains('.')));
    }
    #[test]
    fn direction_type_and_register_bits_are_checked_before_binding() {
        let mut channel = Channel::new(1);
        let target = Target {
            source: "GVL".into(),
            scope: "GLOBAL".into(),
            instance: String::new(),
            path: "Enable".into(),
            datatype: DataType::Bool,
            writable: true,
        };
        assert!(channel.accepts(&target));
        channel.target = Some(target.clone());
        assert!(channel.validate().is_ok());
        channel.target.as_mut().unwrap().writable = false;
        assert!(channel.validate().is_err());
        channel.direction = Direction::Output;
        channel.function = 1;
        assert!(channel.validate().is_ok());
        channel.function = 4;
        assert!(channel.validate().is_err());
        channel.direction = Direction::Input;
        channel.target = None;
        assert!(channel.validate().is_err());
        channel.bit = Some(15);
        assert!(channel.validate().is_ok());
        channel.bit = Some(16);
        assert!(channel.validate().is_err());
        channel.bit = None;
        channel.datatype = DataType::Int;
        assert!(channel.validate().is_ok());
        assert!(!channel.accepts(&target));
        let encoded = toml::to_string(&channel).unwrap();
        assert_eq!(toml::from_str::<Channel>(&encoded).unwrap(), channel);
    }
}
