use crate::ladder::LadderEditor;
use crate::{editor::StEditor, fbd::FbdEditor};
use eframe::egui;
use plc_catalog::EditorCapabilities;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Program,
    FunctionBlock,
    Function,
    Gvl,
    Dut,
    /// An INTERFACE: method prototypes a function block promises with IMPLEMENTS (0.999.168).
    Interface,
    /// A CLASS: variables, methods and properties, no body (IEC 61131-3 6.6.5; 0.999.181). Built for
    /// the Procerion runtime only: scripts/st-rewrite.mjs makes it a FUNCTION_BLOCK for STruC++.
    Class,
    /// A METHOD of the function block or interface named in `Object::parent`.
    Method,
    /// A PROPERTY (GET and SET) of the function block named in `Object::parent`.
    Property,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Program => crate::i18n::tr("Program"),
            Self::FunctionBlock => "Function block",
            Self::Function => "Function",
            Self::Gvl => "Global Variable List",
            Self::Dut => "Data Unit Type",
            Self::Interface => "Interface",
            Self::Class => "Class",
            Self::Method => "Method",
            Self::Property => "Property",
        }
    }
    /// A method or property: it belongs to the object named in `Object::parent` and builds
    /// inside it.
    pub fn is_member(self) -> bool {
        matches!(self, Self::Method | Self::Property)
    }
    /// Can have methods (and, a function block, properties).
    pub fn has_members(self) -> bool {
        matches!(self, Self::FunctionBlock | Self::Class | Self::Interface)
    }
    pub(crate) fn keyword(self) -> &'static str {
        match self {
            Self::Program => "PROGRAM",
            Self::FunctionBlock => "FUNCTION_BLOCK",
            Self::Function => "FUNCTION",
            Self::Gvl => "VAR_GLOBAL",
            Self::Dut => "TYPE",
            Self::Interface => "INTERFACE",
            Self::Class => "CLASS",
            Self::Method => "METHOD",
            Self::Property => "PROPERTY",
        }
    }
    /// The short type in the project tree, as in other IEC 61131-3 tools: `Main (PRG)`.
    pub fn short(self) -> &'static str {
        match self {
            Self::Program => "PRG",
            Self::FunctionBlock => "FB",
            Self::Function => "FUN",
            Self::Gvl => "GVL",
            Self::Dut => "DUT",
            Self::Interface => "ITF",
            Self::Class => "CLASS",
            Self::Method => "METH",
            Self::Property => "PROP",
        }
    }
    pub fn capability(self) -> &'static str {
        match self {
            Self::Gvl => "gvl",
            Self::Dut => "dut",
            _ => "pou",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Language {
    St,
    Fbd,
    Ld,
    Sfc,
    Cfc,
}
impl Language {
    pub fn id(self) -> &'static str {
        match self {
            Self::St => "st",
            Self::Fbd => "fbd",
            Self::Ld => "ld",
            Self::Sfc => "sfc",
            Self::Cfc => "cfc",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::St => "Structured Text (ST)",
            Self::Fbd => "Function Block Diagram (FBD)",
            Self::Ld => "Ladder Diagram (LD)",
            Self::Sfc => "Sequential Function Chart (SFC)",
            Self::Cfc => "Continuous Function Chart (CFC)",
        }
    }
    fn implemented(self) -> bool {
        matches!(self, Self::St | Self::Fbd | Self::Ld | Self::Sfc)
    }
}
pub fn offline_capabilities() -> EditorCapabilities {
    EditorCapabilities {
        languages: vec!["st".into(), "fbd".into(), "ld".into()],
        objects: vec!["pou".into(), "gvl".into(), "dut".into()],
        fbd_blocks: [
            "input",
            "and",
            "or",
            "not",
            "output",
            "xor",
            "nand",
            "nor",
            "sr",
            "rs",
            "r_trig",
            "f_trig",
            "ton",
            "tof",
            "tp",
            "ctu",
            "ctd",
            "ctud",
            "add",
            "sub",
            "mul",
            "div",
            "mod",
            "abs",
            "sqrt",
            "min",
            "max",
            "limit",
            "sel",
            "mux",
            "eq",
            "ne",
            "lt",
            "le",
            "gt",
            "ge",
            "bool_to_int",
            "int_to_bool",
            "int_to_real",
            "real_to_int",
            "int_to_dint",
            "dint_to_int",
            "dint_to_real",
            "real_to_dint",
            "user_fb",
            "execute",
        ]
        .iter()
        .map(|s| (*s).into())
        .collect(),
        ld_blocks: Some(["ton","tof","tp","ctu","ctd","ctud"].iter().map(|s|(*s).into()).collect()),
        fbd_dynamic_timer_pt: ["ton","tof","tp"].iter().map(|s|(*s).into()).collect(),
        development_only: true,
    }
}
// LD is an offline editor preview for ST-capable profiles; build gating remains separate.
pub fn permitted(caps: &EditorCapabilities, kind: Kind, language: Language) -> bool {
    caps.object(kind.capability())
        && language.implemented()
        && (caps.language(language.id()) || (matches!(language, Language::Ld | Language::Sfc) && caps.language("st")))
        && (language == Language::St || kind == Kind::Program || (language == Language::Sfc && kind == Kind::FunctionBlock))
}
/// The source a new method or property starts with.
fn member_source(kind: Kind, name: &str, return_type: &str, in_interface: bool) -> String {
    let return_type = if return_type.trim().is_empty() { "BOOL" } else { return_type.trim() };
    match (kind, in_interface) {
        (Kind::Property, true) => format!("PROPERTY {name} : {return_type}\nGET\nEND_GET\nSET\nEND_SET\nEND_PROPERTY\n"),
        (Kind::Property, false) => format!("PROPERTY PUBLIC {name} : {return_type}\nGET\nEND_GET\nSET\nEND_SET\nEND_PROPERTY\n"),
        (_, true) => format!("METHOD {name} : {return_type}\nVAR_INPUT\nEND_VAR\nEND_METHOD\n"),
        _ => format!("METHOD PUBLIC {name} : {return_type}\nVAR_INPUT\nEND_VAR\nVAR\nEND_VAR\n\nEND_METHOD\n"),
    }
}
fn declaration_message(message: &str) -> &str {
    crate::i18n::tr(message)
}
pub struct Object {
    pub owner: Option<u64>,
    pub name: String,
    pub kind: Kind,
    pub language: Language,
    pub source: String,
    pub library: Option<crate::library_repository::Lock>,
    /// The function block or interface a method or property belongs to (0.999.168).
    pub parent: Option<String>,
    pub declarations: String,
    pub fbd: FbdEditor,
    pub ladder: crate::ladder::Document,
    /// The chart of an SFC program (Studio 0.999.125).
    pub sfc: crate::sfc::Chart,
    ladder_history: crate::ladder::History,
    pub(crate) editor: StEditor,
    reveal_declarations: bool,
    pub(crate) ladder_reveal: Option<usize>,
}
impl Object {
    pub fn new(
        owner: Option<u64>,
        name: String,
        kind: Kind,
        language: Language,
        return_type: &str,
    ) -> Self {
        let source = match kind {
            Kind::Gvl => "VAR_GLOBAL\n    Enable : BOOL := FALSE;\nEND_VAR\n".into(),
            Kind::Dut => {
                format!("TYPE {name} :\nSTRUCT\n    Enabled : BOOL;\nEND_STRUCT\nEND_TYPE\n")
            }
            Kind::Interface => format!("INTERFACE {name}\nEND_INTERFACE\n"),
            Kind::Method | Kind::Property => member_source(kind, &name, return_type, false),
            _ => format!(
                "{} {name}{}\n{}VAR\nEND_VAR\n\nEND_{}\n",
                kind.keyword(),
                if kind == Kind::Function {
                    format!(" : {return_type}")
                } else {
                    String::new()
                },
                // What goes in and out is what makes a block or a function worth having.
                match kind {
                    Kind::FunctionBlock if language == Language::St => "VAR_INPUT\nEND_VAR\nVAR_OUTPUT\nEND_VAR\n",
                    Kind::Function => "VAR_INPUT\nEND_VAR\n",
                    _ => "",
                },
                kind.keyword()
            ),
        };
        Self {
            owner,
            name,
            kind,
            language,
            source,
            library: None,
            parent: None,
            declarations: "VAR\n    Enable : BOOL;\n    Lamp : BOOL;\nEND_VAR\n".into(),
            fbd: FbdEditor::default(),
            ladder: crate::ladder::Document::default(),
            sfc: crate::sfc::Chart::default(),
            ladder_history: Default::default(),
            editor: StEditor::default(),
            reveal_declarations: false,
            ladder_reveal: None,
        }
    }
    /// A method or property of `parent`; in an interface a method is a prototype without a body.
    pub fn member(owner: Option<u64>, parent: &str, in_interface: bool, name: String, kind: Kind, return_type: &str) -> Self {
        let mut object = Self::new(owner, name, kind, Language::St, return_type);
        object.source = member_source(kind, &object.name, return_type, in_interface);
        object.parent = Some(parent.into());
        object
    }
    /// The ST an SFC object builds to, as a PROGRAM or a FUNCTION_BLOCK.
    pub fn sfc_source(&self) -> Result<String, String> {
        let kind = crate::sfc::pou_kind(self.kind).map_err(|e| format!("SFC {}: {e}", self.name))?;
        self.sfc.compile_as(kind, &self.name, &self.declarations)
    }
    pub fn reveal_fbd_diagnostic(&mut self, issue: &crate::build_diagnostics::Diagnostic) -> bool {
        if self.language == Language::Ld {
            if let Some(range) = crate::fbd_compile::declaration_range(&self.declarations, issue) {
                self.editor.reveal(range);
                self.reveal_declarations = true;
                return true;
            }
            if let Some(network) =
                self.ladder
                    .diagnostic_network(&self.name, &self.declarations, issue)
            {
                self.ladder_reveal = Some(network);
                return true;
            }
            return false;
        }

        if self.language != Language::Fbd {
            return false;
        }
        if let Some(range) = crate::fbd_compile::declaration_range(&self.declarations, issue) {
            self.editor.reveal(range);
            self.reveal_declarations = true;
            return true;
        }
        if let Some((network, block, range)) = crate::fbd_compile::execute_range(
            &self.fbd.document,
            &self.name,
            &self.declarations,
            issue,
        ) {
            return self.fbd.reveal_execute(network, block, range);
        }
        if let Some((network, block)) = crate::fbd_compile::diagnostic_target(
            &self.fbd.document,
            &self.name,
            &self.declarations,
            issue,
        ) {
            return self.fbd.reveal_block(network, block);
        }
        false
    }
    pub(crate) fn open_declarations(&mut self) {
        self.reveal_declarations = true;
    }
    pub fn reveal_declaration_issue(
        &mut self,
        issue: &crate::build_diagnostics::Diagnostic,
    ) -> bool {
        if self.language != Language::Fbd {
            return false;
        }
        if let Some(range) = crate::build_diagnostics::range(&self.declarations, issue) {
            self.editor.reveal(range);
            self.reveal_declarations = true;
            return true;
        }
        false
    }
    pub fn fbd_declaration_problems_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let issues = crate::build_diagnostics::local_structure(
            &self.declarations,
            st_language::Dialect::Portable,
        );
        let mut chosen = false;
        if !issues.is_empty() {
            egui::CollapsingHeader::new(format!(
                "{}: {} ({})",
                self.name,
                crate::i18n::tr("Deklarasjonskontroll"),
                issues.len()
            ))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("fbd-declaration-preflight")
                    .max_height(140.)
                    .show(ui, |ui| {
                        for issue in &issues {
                            if ui
                                .link(
                                    egui::RichText::new(crate::i18n::format(
                                        "Linje {}: {}",
                                        &[
                                            &issue.line.to_string(),
                                            declaration_message(&issue.message),
                                        ],
                                    ))
                                    .color(crate::theme::error()),
                                )
                                .clicked()
                            {
                                chosen |= self.reveal_declaration_issue(issue);
                            }
                        }
                    });
            });
        }
        chosen
    }
    pub(crate) fn ladder_editor_id(&self) -> egui::Id {
        egui::Id::unique(("ladder-object", &self.name, self.owner))
    }
    pub(crate) fn take_ladder_inspector_request(&self, ctx: &egui::Context) -> bool {
        self.language == Language::Ld
            && ctx
                .data_mut(|data| {
                    data.remove_temp::<bool>(self.ladder_editor_id().with("ladder-open-properties"))
                })
                .unwrap_or(false)
    }
    pub(crate) fn show_ladder_properties(&mut self, ui: &mut egui::Ui, caps: &EditorCapabilities) {
        let id = self.ladder_editor_id();
        let editable = permitted(caps, self.kind, self.language);
        ui.push_id(id, |ui| {
            self.ladder.show_properties(
                ui,
                editable,
                &self.declarations,
                &mut self.ladder_history,
                id,
            )
        });
    }
    pub(crate) fn show_ladder_palette(&mut self, ui: &mut egui::Ui, caps: &EditorCapabilities) {
        crate::ladder::show_palette(
            ui,
            self.ladder_editor_id(),
            permitted(caps, self.kind, self.language),
        );
    }
    /// The File / examples menu of a Ladder program, in the ribbon.
    pub(crate) fn ladder_file_menu(&self, ui: &mut egui::Ui, caps: &EditorCapabilities) {
        crate::ladder_file::menu(
            ui,
            self.ladder_editor_id(),
            &self.name,
            &self.declarations,
            &self.ladder,
            permitted(caps, self.kind, self.language) && self.library.is_none(),
        );
    }
    pub fn show(&mut self, ui: &mut egui::Ui, caps: &EditorCapabilities) {
        self.show_with_header(ui, caps, Some(|_: &mut egui::Ui| {}));
    }
    pub(crate) fn show_with_header(
        &mut self,
        ui: &mut egui::Ui,
        caps: &EditorCapabilities,
        header: Option<impl FnOnce(&mut egui::Ui)>,
    ) {
        let editable = permitted(caps, self.kind, self.language) && self.library.is_none();
        if let Some(lock) = &self.library {
            ui.label(crate::i18n::format("Library snapshot · {} {} · read-only", &[&lock.id.to_string(), &lock.version.to_string()]));
        }
        let declaration_id = self.ladder_editor_id().with("ladder-declaration-dialog");
        let mut declarations_open = ui
            .ctx()
            .data_mut(|data| data.get_temp::<bool>(declaration_id))
            .unwrap_or(false);
        if self.language == Language::Ld {
            declarations_open |= std::mem::take(&mut self.reveal_declarations);
        }
        // A diagram has its name on its tab and its tools in the ribbon.
        let diagram = matches!(self.language, Language::Ld | Language::Fbd | Language::Sfc);
        if (!diagram && header.is_some()) || caps.development_only {
        ui.horizontal_wrapped(|ui| {
            crate::theme::flat(ui);
            ui.label(egui::RichText::new(format!("{} · {}",crate::i18n::tr(self.kind.label()),crate::i18n::tr(self.language.label()))).small().color(crate::theme::muted()));
            if let Some(header) = header { header(ui); }
            if caps.development_only {
                ui.label("i").on_hover_text(crate::i18n::tr("Utviklingsprofil · redigering er tilgjengelig uten at runtime-støtte er bekreftet."));
            }
        });
        }
        if !editable && self.library.is_none() {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::tr("Målprofilen støtter ikke dette objektet/språket. Visningen er skrivebeskyttet."),
            );
        }
        ui.push_id((self.name.clone(), self.owner), |ui| {
            if self.language == Language::Ld {
                if declarations_open {
                    egui::Window::new(crate::i18n::format("Declarations · {}", &[&self.name.to_string()])).id(declaration_id).open(&mut declarations_open).default_width(650.).show(ui.ctx(),|ui| {
                        egui::ScrollArea::both().max_height(ui.ctx().content_rect().height()*0.6).show(ui,|ui| {
                            ui.add_enabled_ui(editable,|ui| {self.editor.show(ui,&mut self.declarations,st_language::Dialect::Portable);});
                        });
                    });
                }
                ui.ctx().data_mut(|data|data.insert_temp(declaration_id,declarations_open));
                let id=self.ladder_editor_id();
                if let Some(network)=self.ladder_reveal.take() {
                    ui.ctx().data_mut(|data| { data.insert_temp(id.with("ladder-selection"),(network,0usize,None::<usize>)); data.insert_temp(id.with("ladder-scroll"),network); });
                }
                self.ladder.show_with_id(ui, editable, &self.declarations, &self.name, &mut self.ladder_history,id);
                self.ladder.show_network_variables(ui,editable,&mut self.declarations,&mut self.ladder_history,id);
                crate::ladder_file::show(ui,id,self.owner,editable);
            } else if self.language == Language::Sfc {
                egui::CollapsingHeader::new(crate::i18n::tr("Variable declarations"))
                    .id_salt(("sfc-declarations", &self.name))
                    .open(std::mem::take(&mut self.reveal_declarations).then_some(true))
                    .show(ui, |ui| {
                        crate::theme::note(ui, crate::i18n::tr(if self.kind == Kind::FunctionBlock { "VAR_INPUT and VAR_OUTPUT for the block's interface, VAR for local variables. Each instance runs its own chart; the chart declares Step_X, Step_Xp and Step_T for each step itself." } else { "VAR for local variables, VAR_EXTERNAL for global ones. The chart declares Step_X, Step_Xp and Step_T for each step itself." }));
                        egui::ScrollArea::vertical().id_salt(("sfc-declarations-scroll", &self.name)).max_height(220.).show(ui, |ui| {
                            ui.add_enabled_ui(editable, |ui| self.editor.show(ui, &mut self.declarations, st_language::Dialect::Portable));
                        });
                    });
                let id = self.ladder_editor_id().with("sfc");
                crate::sfc_ui::show(ui, &mut self.sfc, &self.declarations, editable, id);
            } else if self.language == Language::Fbd {
                let declarations_maximum=(ui.available_height()*0.55).max(80.);
                egui::CollapsingHeader::new(crate::i18n::tr(
                    "Variable declarations · BOOL / INT bindings",
                ))
                .open(std::mem::take(&mut self.reveal_declarations).then_some(true))
                .show(ui, |ui| {
                    crate::theme::note(ui, crate::i18n::tr("VAR brukes for lokale variabler. VAR_EXTERNAL binder globale BOOL-variabler fra samme enhet."));
                    let panel_id=self.ladder_editor_id().with("fbd-declarations-height");
                    let maximum=declarations_maximum;
                    let mut height=ui.ctx().data_mut(|data|data.get_temp::<f32>(panel_id)).unwrap_or(180.).clamp(80.,maximum);
                    let (rect,_)=ui.allocate_exact_size(egui::vec2(ui.available_width(),height),egui::Sense::hover());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect),|ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(rect));
                        ui.add_enabled_ui(editable,|ui|self.editor.show(ui,&mut self.declarations,st_language::Dialect::Portable));
                    });
                    let (splitter,response)=ui.allocate_exact_size(egui::vec2(ui.available_width(),10.),egui::Sense::drag());
                    let response=response.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(crate::i18n::tr("Drag to resize variable declarations"));
                    if response.dragged() {height=(height+ui.input(|input|input.pointer.delta().y)).clamp(80.,maximum);}
                    ui.ctx().data_mut(|data|data.insert_temp(panel_id,height));
                    ui.painter().line_segment([splitter.left_center(),splitter.right_center()],egui::Stroke::new(1_f32,if response.hovered() || response.dragged() {crate::theme::accent()}else{crate::theme::muted()}));
                    ui.painter().line_segment([splitter.center()-egui::vec2(18.,2.),splitter.center()+egui::vec2(18.,-2.)],egui::Stroke::new(2_f32,crate::theme::muted()));
                    #[cfg(test)]
                    ui.ctx().data_mut(|data|{data.insert_temp(panel_id.with("rect"),rect);data.insert_temp(panel_id.with("splitter"),splitter);});
                });
                self.fbd.binding_types = crate::bindings::with_members(crate::bindings::variables(&self.declarations).unwrap_or_default());
                self.fbd.binding_variables = self.fbd.binding_types.iter().filter(|(_, kind)| matches!(kind.as_str(), "BOOL" | "INT" | "DINT" | "REAL")).map(|(name, _)| name.clone()).collect();
                let clip=ui.clip_rect();
                ui.set_clip_rect(clip.intersect(ui.available_rect_before_wrap()));
                self.fbd.tools_id = Some(self.ladder_editor_id());
                self.fbd.show(ui, editable, &caps.fbd_blocks, &caps.fbd_dynamic_timer_pt);
                ui.set_clip_rect(clip);
            } else {
                ui.add_enabled_ui(editable, |ui| {
                    self.editor
                        .show(ui, &mut self.source, st_language::Dialect::Portable);
                });
            }
        });
    }
}
pub struct Request {
    pub owner: Option<u64>,
    pub name: String,
    pub kind: Kind,
    pub language: Language,
    pub return_type: String,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DutTemplate {
    #[default]
    Structure,
    Alias,
    Enumeration,
    Array,
    BoundedString,
    Union,
}
impl DutTemplate {
    fn label(self) -> &'static str {
        match self {
            Self::Structure => "STRUCT",
            Self::Alias => "Type alias",
            Self::Enumeration => "ENUM",
            Self::Array => "ARRAY",
            Self::BoundedString => "STRING / WSTRING",
            Self::Union => "UNION",
        }
    }
    fn source(self, name: &str, base: &str) -> String {
        match self {
            Self::Structure => format!("TYPE {name} :\nSTRUCT\n    Enabled : BOOL;\n    Value : REAL;\nEND_STRUCT\nEND_TYPE\n"),
            Self::Alias => format!("TYPE {name} : {base};\nEND_TYPE\n"),
            Self::Enumeration => enum_source(name, &default_enum_values(), true),
            Self::Array => array_source(name, "0", "9", base),
            Self::BoundedString => string_source(name, "80", false),
            // Members share their bytes from 0; only the Procerion runtime takes it (0.999.246).
            Self::Union => format!("TYPE {name} :
UNION
    Raw : DWORD;
    Value : REAL;
    Words : ARRAY [0..1] OF WORD;
END_UNION
END_TYPE
"),
        }
    }
}
fn string_source(name: &str, length: &str, wide: bool) -> String {
    let base = if wide { "WSTRING" } else { "STRING" };
    format!("TYPE {name} : {base}({});\nEND_TYPE\n", length.trim())
}
fn valid_string_length(length: &str) -> Result<(), String> {
    let length = length.trim();
    if length.is_empty()
        || !length.chars().all(|c| c.is_ascii_digit())
        || length.parse::<u16>().is_err()
        || length.parse::<u16>().ok() == Some(0)
    {
        return Err(
            "Enter a maximum length from 1 to 65535. Check ST verifies target limits.".into(),
        );
    }
    Ok(())
}
fn array_source(name: &str, lower: &str, upper: &str, element: &str) -> String {
    format!(
        "TYPE {name} : ARRAY[{}..{}] OF {};\nEND_TYPE\n",
        lower.trim(),
        upper.trim(),
        element.trim()
    )
}
fn valid_array(type_name: &str, lower: &str, upper: &str, element: &str) -> Result<(), String> {
    let lower = lower
        .trim()
        .parse::<i32>()
        .map_err(|_| "Enter a decimal integer lower bound.".to_owned())?;
    let upper = upper
        .trim()
        .parse::<i32>()
        .map_err(|_| "Enter a decimal integer upper bound.".to_owned())?;
    if lower > upper {
        return Err("The upper bound must be greater than or equal to the lower bound.".into());
    }
    if !valid_scalar_datatype(element) {
        return Err("Enter an element type, for example BOOL, TState or STRING(80).".into());
    }
    if element.trim().eq_ignore_ascii_case(type_name.trim()) {
        return Err("An ARRAY cannot contain itself directly. Choose another element type.".into());
    }
    Ok(())
}
struct DutEnumValue {
    name: String,
    value: String,
}
fn default_enum_values() -> Vec<DutEnumValue> {
    ["Idle", "Running", "Fault"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| DutEnumValue {
            name: name.into(),
            value: i.to_string(),
        })
        .collect()
}
fn enum_member_name(type_name: &str, name: &str, prefix: bool) -> String {
    if prefix {
        format!("{}_{}", type_name.trim(), name.trim())
    } else {
        name.trim().into()
    }
}
fn enum_source(name: &str, values: &[DutEnumValue], prefix: bool) -> String {
    let body = values
        .iter()
        .map(|value| {
            let member = enum_member_name(name, &value.name, prefix);
            if value.value.trim().is_empty() {
                format!("    {member}")
            } else {
                format!("    {member} := {}", value.value.trim())
            }
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!("TYPE {name} :\n(\n{body}\n);\nEND_TYPE\n")
}
fn move_dut_item<T>(values: &mut [T], index: usize, up: bool) {
    let target = if up {
        index.checked_sub(1)
    } else {
        index.checked_add(1)
    };
    if let Some(target) = target.filter(|target| *target < values.len() && index < values.len()) {
        values.swap(index, target);
    }
}
fn valid_enum_values(type_name: &str, values: &[DutEnumValue], prefix: bool) -> Result<(), String> {
    if values.is_empty() {
        return Err("Add at least one ENUM member.".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for (index, value) in values.iter().enumerate() {
        let raw = value.name.trim();
        let name = enum_member_name(type_name, raw, prefix);
        let tokens = st_language::lex(&name, st_language::Dialect::Portable);
        if raw.is_empty()
            || !raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || !matches!(tokens.as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err(format!("Member {} needs a valid ST identifier.", index + 1));
        }
        if name.eq_ignore_ascii_case(type_name.trim()) || !names.insert(name.to_ascii_uppercase()) {
            return Err(format!("Duplicate or conflicting member name: {name}."));
        }
        let number = value.value.trim();
        if !number.is_empty()
            && (number.parse::<i32>().is_err()
                || !number
                    .trim_start_matches(['+', '-'])
                    .chars()
                    .all(|c| c.is_ascii_digit()))
        {
            return Err(format!("Member {} needs a decimal integer value or an empty value for automatic numbering.",index+1));
        }
    }
    Ok(())
}
struct DutField {
    name: String,
    datatype: String,
}
fn default_dut_fields() -> Vec<DutField> {
    vec![
        DutField {
            name: "Enabled".into(),
            datatype: "BOOL".into(),
        },
        DutField {
            name: "Value".into(),
            datatype: "REAL".into(),
        },
    ]
}
fn struct_source(name: &str, fields: &[DutField]) -> String {
    let body: String = fields
        .iter()
        .map(|field| format!("    {} : {};\n", field.name.trim(), field.datatype.trim()))
        .collect();
    format!("TYPE {name} :\nSTRUCT\n{body}END_STRUCT\nEND_TYPE\n")
}
fn valid_dut_fields(type_name: &str, fields: &[DutField]) -> Result<(), String> {
    if fields.is_empty() {
        return Err("Add at least one field.".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for (index, field) in fields.iter().enumerate() {
        let tokens = st_language::lex(field.name.trim(), st_language::Dialect::Portable);
        if !matches!(tokens.as_slice(), [token] if token.kind == st_language::Kind::Identifier) {
            return Err(format!("Field {} needs a valid ST identifier.", index + 1));
        }
        if !names.insert(field.name.trim().to_ascii_uppercase()) {
            return Err(format!("Duplicate field name: {}.", field.name.trim()));
        }
        if !valid_dut_datatype(&field.datatype) {
            return Err(format!(
                "Field {} needs a datatype such as BOOL, STRING(80) or ARRAY[0..7] OF TCounters.",
                index + 1
            ));
        }
        if refers_to_type(&field.datatype, type_name) {
            return Err(
                "A STRUCT cannot contain itself directly. Choose another field type.".into(),
            );
        }
    }
    Ok(())
}
fn valid_scalar_datatype(base: &str) -> bool {
    let base = base.trim();
    if let Some((name, rest)) = base.split_once('(') {
        if !name.trim().eq_ignore_ascii_case("STRING")
            && !name.trim().eq_ignore_ascii_case("WSTRING")
        {
            return false;
        }
        return rest
            .strip_suffix(')')
            .is_some_and(|length| valid_string_length(length).is_ok());
    }
    let tokens = st_language::lex(base, st_language::Dialect::Portable);
    matches!(tokens.as_slice(), [token] if matches!(token.kind, st_language::Kind::Type | st_language::Kind::Identifier))
}
// Deliberately limited to one dimension and fixed decimal bounds.
fn dut_datatype_element(base: &str) -> Option<&str> {
    let base = base.trim();
    if valid_scalar_datatype(base) {
        return Some(base);
    }
    static ARRAY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = ARRAY.get_or_init(|| {
        regex::Regex::new(
            r"(?is)^ARRAY\s*\[\s*([+-]?[0-9]+)\s*\.\.\s*([+-]?[0-9]+)\s*\]\s*OF\s+(.+)$",
        )
        .unwrap()
    });
    let captures = pattern.captures(base)?;
    let lower = captures.get(1)?.as_str().parse::<i32>().ok()?;
    let upper = captures.get(2)?.as_str().parse::<i32>().ok()?;
    let element = captures.get(3)?.as_str().trim();
    (lower <= upper && valid_scalar_datatype(element)).then_some(element)
}
fn valid_dut_datatype(base: &str) -> bool {
    dut_datatype_element(base).is_some()
}
fn refers_to_type(datatype: &str, type_name: &str) -> bool {
    dut_datatype_element(datatype)
        .is_some_and(|element| element.eq_ignore_ascii_case(type_name.trim()))
}
struct TypeChoice {
    name: String,
    description: String,
}
fn type_choices(source: &str, dialect: st_language::Dialect) -> Vec<TypeChoice> {
    let mut choices: Vec<_> = st_language::TYPES
        .iter()
        .map(|name| TypeChoice {
            name: (*name).into(),
            description: "IEC type".into(),
        })
        .collect();
    if source.len() <= 1_000_000 {
        let named = crate::st_outline::named_type_choices(source, dialect);
        let mut counts = std::collections::BTreeMap::new();
        for (name, _) in &named {
            *counts.entry(name.to_ascii_uppercase()).or_insert(0) += 1;
        }
        choices.extend(
            named
                .into_iter()
                .filter(|(name, _)| counts[&name.to_ascii_uppercase()] == 1)
                .map(|(name, datatype)| TypeChoice {
                    name,
                    description: format!("Project type · {datatype}"),
                }),
        );
    }
    choices.sort_by_cached_key(|choice| choice.name.to_ascii_uppercase());
    choices
}
fn datatype_input(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    value: &mut String,
    choices: &[TypeChoice],
    query: &mut String,
    own_type: &str,
) {
    ui.horizontal(|ui| {
        ui.add(
            crate::theme::field(value)
                .id(ui.make_persistent_id((&id, "text")))
                .desired_width(122.)
                .hint_text(crate::theme::hint(crate::i18n::tr("Datatype"))),
        );
        egui::ComboBox::from_id_salt((&id, "choices"))
            .selected_text(crate::i18n::tr("Choose…"))
            .width(70.)
            .show_ui(ui, |ui| {
                ui.add(
                    crate::theme::field(query)
                        .desired_width(282.)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Search datatype…"))),
                );
                let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
                let mut found = false;
                for choice in choices {
                    if choice.name.eq_ignore_ascii_case(own_type.trim()) {
                        continue;
                    }
                    let label = format!("{} · {}", choice.name, choice.description);
                    let normalized = label.to_lowercase();
                    if !words.iter().all(|word| normalized.contains(word)) {
                        continue;
                    }
                    found = true;
                    if ui
                        .selectable_label(value.eq_ignore_ascii_case(&choice.name), label)
                        .clicked()
                    {
                        *value = choice.name.clone();
                        procerion_ui::menu::close(ui);
                    }
                }
                if !found {
                    ui.weak(crate::i18n::tr("No matching types. You can enter a type name manually."));
                }
            });
    });
}
pub struct Picker {
    pub open: bool,
    owner: Option<u64>,
    kind: Kind,
    language: Language,
    name: String,
    /// The name Studio suggested; it follows the type and is made free until the user writes one.
    suggested: String,
    /// The dialog has just opened: the name is marked, so typing replaces it.
    fresh: bool,
    return_type: String,
    dut_template: DutTemplate,
    alias_type: String,
    array_lower: String,
    array_upper: String,
    array_element: String,
    string_length: String,
    string_wide: bool,
    dut_fields: Vec<DutField>,
    enum_values: Vec<DutEnumValue>,
    prefix_enum_values: bool,
    type_choices: Vec<TypeChoice>,
    type_query: String,
    type_context: Option<(String, st_language::Dialect)>,
    /// For a method or property: the function block or interface, and whether it is an
    /// interface (0.999.168).
    parent: Option<(String, Kind)>,
    /// A global variable list that keeps its values: `VAR_GLOBAL PERSISTENT RETAIN` (0.999.191).
    persistent: bool,
    /// The tasks a new program can run in; empty when the program has its own CONFIGURATION.
    tasks: Vec<String>,
    /// The task a new program runs in, or none: it is called later.
    task: Option<usize>,
}
impl Default for Picker {
    fn default() -> Self {
        Self {
            open: false,
            owner: None,
            kind: Kind::Program,
            language: Language::St,
            name: "Program1".into(),
            suggested: "Program1".into(),
            fresh: false,
            return_type: "BOOL".into(),
            dut_template: DutTemplate::default(),
            alias_type: "INT".into(),
            array_lower: "0".into(),
            array_upper: "9".into(),
            array_element: "BOOL".into(),
            string_length: "80".into(),
            string_wide: false,
            dut_fields: default_dut_fields(),
            enum_values: default_enum_values(),
            prefix_enum_values: true,
            type_choices: type_choices("", st_language::Dialect::Portable),
            type_query: String::new(),
            type_context: None,
            parent: None,
            persistent: false,
            tasks: Vec::new(),
            task: Some(0),
        }
    }
}
impl Picker {
    fn base_name(kind: Kind) -> &'static str {
        match kind {
            Kind::Program => "Program1",
            Kind::FunctionBlock => "FB_Block1",
            Kind::Function => "FC_Function1",
            Kind::Gvl => "GVL",
            Kind::Dut => "MyType",
            Kind::Interface => "I_Interface",
            Kind::Class => "Shape",
            Kind::Method => "Method",
            Kind::Property => "Property",
        }
    }
    /// While the name is Studio's own suggestion, it fits the type and is not taken.
    fn suggest_name(&mut self, names: &[String]) {
        if self.name == self.suggested {
            let base = if self.persistent { "PersistentVars" } else { Self::base_name(self.kind) };
            self.suggested = free_name(base, names);
            self.name.clone_from(&self.suggested);
        }
    }
    pub fn begin(&mut self, owner: Option<u64>, kind: Kind) {
        self.open = true;
        self.owner = owner;
        self.kind = kind;
        self.name = Self::base_name(kind).into();
        self.suggested = self.name.clone();
        self.fresh = true;
        self.parent = None;
        self.persistent = false;
        self.task = Some(0);
        self.language = Language::St;
        self.dut_template = DutTemplate::default();
        self.alias_type = "INT".into();
        self.array_lower = "0".into();
        self.array_upper = "9".into();
        self.array_element = "BOOL".into();
        self.string_length = "80".into();
        self.string_wide = false;
        self.dut_fields = default_dut_fields();
        self.enum_values = default_enum_values();
        self.prefix_enum_values = true;
        self.type_query.clear();
    }
    /// A global variable list whose values survive a restart, a download and an update of the
    /// runtime, as CODESYS's Persistent Variables.
    pub fn begin_persistent(&mut self, owner: Option<u64>) {
        self.begin(owner, Kind::Gvl);
        self.name = "PersistentVars".into();
        self.suggested = self.name.clone();
        self.persistent = true;
    }
    /// A method or property of `parent`, a function block, class or interface (`parent_kind`).
    pub fn begin_member(&mut self, owner: Option<u64>, kind: Kind, parent: &str, parent_kind: Kind) {
        self.begin(owner, kind);
        self.parent = Some((parent.into(), parent_kind));
    }
    /// The function block or interface the dialog adds a member to.
    pub fn parent(&self) -> Option<(&str, bool)> {
        self.parent.as_ref().map(|(name, kind)| (name.as_str(), *kind == Kind::Interface))
    }
    pub fn set_type_context(&mut self, source: &str, dialect: st_language::Dialect) {
        if self
            .type_context
            .as_ref()
            .is_none_or(|(previous, profile)| previous != source || *profile != dialect)
        {
            self.type_choices = type_choices(source, dialect);
            self.type_context = Some((source.into(), dialect));
        }
    }
    fn dut_preview(&self, name: &str) -> String {
        if self.dut_template == DutTemplate::Structure {
            struct_source(name, &self.dut_fields)
        } else if self.dut_template == DutTemplate::Enumeration {
            enum_source(name, &self.enum_values, self.prefix_enum_values)
        } else if self.dut_template == DutTemplate::Array {
            array_source(
                name,
                &self.array_lower,
                &self.array_upper,
                &self.array_element,
            )
        } else if self.dut_template == DutTemplate::BoundedString {
            string_source(name, &self.string_length, self.string_wide)
        } else {
            self.dut_template.source(name, self.alias_type.trim())
        }
    }
    fn validate_dut(&self) -> Result<(), String> {
        if self.kind != Kind::Dut {
            return Ok(());
        }
        let name_tokens = st_language::lex(self.name.trim(), st_language::Dialect::Portable);
        if !matches!(name_tokens.as_slice(), [token] if token.kind == st_language::Kind::Identifier)
        {
            return Err("Enter a non-reserved ST type name, for example TState.".into());
        }
        match self.dut_template {
            DutTemplate::Structure => valid_dut_fields(&self.name, &self.dut_fields),
            DutTemplate::Alias if !valid_dut_datatype(&self.alias_type) => {
                Err("Enter a datatype such as REAL, STRING(80) or ARRAY[0..7] OF TCounters.".into())
            }
            DutTemplate::Alias if refers_to_type(&self.alias_type, &self.name) => {
                Err("A type alias cannot refer to itself.".into())
            }
            DutTemplate::Enumeration => {
                valid_enum_values(&self.name, &self.enum_values, self.prefix_enum_values)
            }
            DutTemplate::Array => valid_array(
                &self.name,
                &self.array_lower,
                &self.array_upper,
                &self.array_element,
            ),
            DutTemplate::BoundedString => valid_string_length(&self.string_length),
            _ => Ok(()),
        }
    }
    fn fields_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::i18n::tr("STRUCT fields"));
        let mut remove = None;
        let mut movement = None;
        let count = self.dut_fields.len();
        egui::ScrollArea::vertical()
            .id_salt("dut-fields")
            .max_height(170.)
            .show(ui, |ui| {
                egui::Grid::new("dut-field-grid")
                    .striped(true)
                    .show(ui, |ui| {
                        crate::theme::column(ui, crate::i18n::tr("Name"));
                        crate::theme::column(ui, crate::i18n::tr("Datatype"));
                        ui.label("");
                        ui.end_row();
                        for (index, field) in self.dut_fields.iter_mut().enumerate() {
                            ui.add(
                                crate::theme::field(&mut field.name)
                                    .id(ui.make_persistent_id(("dut-field-name", index)))
                                    .desired_width(182.)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("Field name"))),
                            );
                            datatype_input(
                                ui,
                                ("dut-field-type", index),
                                &mut field.datatype,
                                &self.type_choices,
                                &mut self.type_query,
                                &self.name,
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(index > 0, egui::Button::new("↑"))
                                    .on_hover_text(crate::i18n::tr("Move field up"))
                                    .clicked()
                                {
                                    movement = Some((index, true));
                                }
                                if ui
                                    .add_enabled(index + 1 < count, egui::Button::new("↓"))
                                    .on_hover_text(crate::i18n::tr("Move field down"))
                                    .clicked()
                                {
                                    movement = Some((index, false));
                                }
                                if ui.small_button(crate::i18n::tr("Remove")).clicked() {
                                    remove = Some(index);
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        if let Some((index, up)) = movement {
            move_dut_item(&mut self.dut_fields, index, up);
        }
        if let Some(index) = remove {
            self.dut_fields.remove(index);
        }
        if ui.button(crate::i18n::tr("+ Add field")).clicked() {
            let mut index = self.dut_fields.len() + 1;
            while self
                .dut_fields
                .iter()
                .any(|field| field.name.eq_ignore_ascii_case(&format!("Field{index}")))
            {
                index += 1;
            }
            self.dut_fields.push(DutField {
                name: format!("Field{index}"),
                datatype: "BOOL".into(),
            });
        }
        ui.weak(crate::i18n::tr("Use an IEC or named type, bounded text, or ARRAY[lower..upper] OF type. Check ST verifies type availability."));
    }
    fn enum_ui(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.prefix_enum_values,
            crate::i18n::tr("Prefix member names with type name"),
        );
        let mut remove = None;
        let mut movement = None;
        let count = self.enum_values.len();
        egui::ScrollArea::vertical()
            .id_salt("dut-enum-members")
            .max_height(170.)
            .show(ui, |ui| {
                egui::Grid::new("dut-enum-grid")
                    .striped(true)
                    .show(ui, |ui| {
                        crate::theme::column(ui, crate::i18n::tr("Member name"));
                        crate::theme::column(ui, crate::i18n::tr("Value (optional)"));
                        ui.label("");
                        ui.end_row();
                        for (index, value) in self.enum_values.iter_mut().enumerate() {
                            ui.add(
                                crate::theme::field(&mut value.name)
                                    .id(ui.make_persistent_id(("enum-name", index)))
                                    .desired_width(212.),
                            );
                            ui.add(
                                crate::theme::field(&mut value.value)
                                    .id(ui.make_persistent_id(("enum-value", index)))
                                    .desired_width(132.)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("Automatic"))),
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(index > 0, egui::Button::new("↑"))
                                    .on_hover_text(crate::i18n::tr("Move member up"))
                                    .clicked()
                                {
                                    movement = Some((index, true));
                                }
                                if ui
                                    .add_enabled(index + 1 < count, egui::Button::new("↓"))
                                    .on_hover_text(crate::i18n::tr("Move member down"))
                                    .clicked()
                                {
                                    movement = Some((index, false));
                                }
                                if ui.small_button(crate::i18n::tr("Remove")).clicked() {
                                    remove = Some(index);
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        if let Some((index, up)) = movement {
            move_dut_item(&mut self.enum_values, index, up);
        }
        if let Some(index) = remove {
            self.enum_values.remove(index);
        }
        if ui.button(crate::i18n::tr("+ Add member")).clicked() {
            let mut index = self.enum_values.len() + 1;
            while self
                .enum_values
                .iter()
                .any(|v| v.name.eq_ignore_ascii_case(&format!("Value{index}")))
            {
                index += 1;
            }
            self.enum_values.push(DutEnumValue {
                name: format!("Value{index}"),
                value: String::new(),
            });
        }
        ui.weak(crate::i18n::tr("Leave values empty for compiler-assigned numbering. Member order affects automatic values. Check ST verifies the completed type."));
    }
    /// The source the dialog chose, when it is not the kind's own template.
    pub fn template_source(&self, request: &Request) -> Option<String> {
        match request.kind {
            Kind::Dut => Some(self.dut_preview(&request.name)),
            Kind::Gvl if self.persistent => Some(persistent_source()),
            _ => None,
        }
    }
    pub fn owner(&self) -> Option<u64> {
        self.owner
    }
    pub fn set_tasks(&mut self, tasks: Vec<String>) {
        self.tasks = tasks;
    }
    /// The task the new object is called from: a program's, when one was chosen.
    pub fn task(&self) -> Option<usize> {
        self.task.filter(|task| self.kind == Kind::Program && *task < self.tasks.len())
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        caps: &EditorCapabilities,
        names: &[String],
    ) -> Option<Request> {
        if !self.open {
            return None;
        }
        self.suggest_name(names);
        let mut open = true;
        let mut result = None;
        let mut close = false;
        let title = match self.kind {
            Kind::Dut => crate::i18n::tr("Add Data Type (DUT)"),
            Kind::Interface => crate::i18n::tr("Add Interface"),
            Kind::Class => crate::i18n::tr("Add Class"),
            Kind::Method => crate::i18n::tr("Add Method"),
            Kind::Property => crate::i18n::tr("Add Property"),
            Kind::Gvl if self.persistent => crate::i18n::tr("Add Persistent Variables"),
            Kind::Program => crate::i18n::tr("New program"),
            Kind::FunctionBlock => crate::i18n::tr("New function block"),
            Kind::Function => crate::i18n::tr("New function"),
            Kind::Gvl => crate::i18n::tr("New global variables"),
        };
        egui::Window::new(title).id(egui::Id::unique("add-object")).open(&mut open).collapsible(false).resizable(self.kind == Kind::Dut).vscroll(self.kind == Kind::Dut).default_width(460.)
            .default_height(if self.kind == Kind::Dut { 520. } else { 210. })
            .pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
            let mut entered = false;
            ui.horizontal(|ui| {
                field(ui, crate::i18n::tr("Navn"));
                let id = egui::Id::unique("new-object-name");
                let name = ui.add(crate::theme::field(&mut self.name).id(id).desired_width(f32::INFINITY));
                // A mark holds only in a field that has the focus, so the focus comes first.
                if self.fresh && name.has_focus() {
                    self.fresh = false;
                    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(self.name.chars().count()),
                    )));
                    state.store(ui.ctx(), id);
                } else if self.fresh {
                    name.request_focus();
                }
                entered = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            ui.add_space(4.);
            if self.kind.is_member() {
                if let Some((parent, parent_kind)) = &self.parent {
                    ui.label(crate::i18n::format(match parent_kind { Kind::Interface => "In the interface {}", Kind::Class => "In the class {}", _ => "In the function block {}" }, &[parent]));
                }
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr(if self.kind == Kind::Property { "Type" } else { "Return type" }));
                    ui.add(crate::theme::field(&mut self.return_type).id_salt("member-return-type").desired_width(172.));
                    egui::ComboBox::from_id_salt("member-type-choice").selected_text("…").width(40.).show_ui(ui, |ui| {
                        for ty in ["BOOL", "INT", "DINT", "REAL", "LREAL", "TIME", "STRING"] { ui.selectable_value(&mut self.return_type, ty.into(), ty); }
                    });
                });
                ui.weak(crate::i18n::tr(if self.kind == Kind::Property { "GET gives the value, SET takes it; either may be left empty." } else { "Inputs go in VAR_INPUT; the method returns its value under its own name." }));
            } else if self.kind == Kind::Gvl && self.persistent {
                ui.weak(crate::i18n::tr("The variables keep their values when the PLC restarts, when a new program is downloaded and when the runtime is updated, as long as the name and type stay the same (Procerion runtime). Declare each variable once, here or in a POU, not both."));
            } else if self.kind == Kind::Class {
                ui.weak(crate::i18n::tr("A class has variables, methods and properties but no body of its own. Add methods and properties from its menu in the tree; another class can EXTENDS it, and it can IMPLEMENTS interfaces. Classes build for the Procerion runtime."));
            } else if self.kind == Kind::Interface {
                ui.weak(crate::i18n::tr("Add methods to the interface from its menu in the tree. A function block promises them with IMPLEMENTS; a variable of the interface type can hold any such block (Procerion runtime)."));
            } else if self.kind.capability() == "pou" {
                ui.horizontal(|ui| {
                    field(ui, crate::i18n::tr("Type"));
                    for kind in [Kind::Program, Kind::FunctionBlock, Kind::Function] {
                        let label = egui::RichText::new(crate::i18n::tr(kind.label()));
                        if ui.add(egui::Button::new(label).selected(self.kind == kind)).on_hover_text(purpose(kind)).clicked() { self.kind = kind; }
                    }
                });
                ui.add_space(4.);
                crate::theme::note(ui, purpose(self.kind));
                ui.add_space(4.);
                if self.kind == Kind::Function {
                    ui.horizontal(|ui| {
                    field(ui, crate::i18n::tr("Return type"));
                    egui::ComboBox::from_id_salt("return-type").selected_text(&self.return_type).show_ui(ui, |ui| { for ty in ["BOOL", "INT", "DINT", "REAL", "STRING"] { ui.selectable_value(&mut self.return_type, ty.into(), ty); } });
                    });
                }
                ui.horizontal(|ui| {
                field(ui, crate::i18n::tr("Språk"));
                egui::ComboBox::from_id_salt("pou-language").selected_text(self.language.label()).width(330.).show_ui(ui, |ui| {
                    for lang in [Language::St, Language::Fbd, Language::Ld, Language::Sfc, Language::Cfc] {
                        let enabled = permitted(caps, self.kind, lang);
                        if ui.add_enabled(enabled, egui::Button::selectable(self.language == lang, lang.label())).on_hover_text(if !lang.implemented() { crate::i18n::tr("Editor er planlagt, men ikke implementert") } else if !enabled { crate::i18n::tr("Ikke støttet av målprofilen eller POU-typen. Første FBD-versjon støtter Program.") } else { crate::i18n::tr("Tilgjengelig for redigering") }).clicked() { self.language = lang; procerion_ui::menu::close(ui); }
                    }
                });
                });
                if self.kind == Kind::Program && !self.tasks.is_empty() {
                    ui.horizontal(|ui| {
                        field(ui, crate::i18n::tr("Runs in"));
                        let text = |task: Option<usize>| task.and_then(|task| self.tasks.get(task)).map_or(crate::i18n::tr("No task yet"), String::as_str);
                        let mut task = self.task;
                        egui::ComboBox::from_id_salt("pou-task").selected_text(text(task)).width(330.).show_ui(ui, |ui| {
                            for choice in (0..self.tasks.len()).map(Some).chain([None]) {
                                ui.selectable_value(&mut task, choice, text(choice));
                            }
                        });
                        self.task = task;
                    });
                }
            } else { crate::theme::note(ui, purpose(self.kind)); }
            if self.kind == Kind::Dut {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Data type kind"));
                    egui::ComboBox::from_id_salt("dut-template").selected_text(self.dut_template.label()).show_ui(ui, |ui| {
                        for template in [DutTemplate::Structure, DutTemplate::Alias, DutTemplate::Enumeration, DutTemplate::Array, DutTemplate::BoundedString, DutTemplate::Union] {
                            ui.selectable_value(&mut self.dut_template, template, template.label());
                        }
                    });
                });
                if self.dut_template == DutTemplate::Structure { self.fields_ui(ui); }
                if self.dut_template == DutTemplate::Alias {
                    ui.horizontal(|ui| { ui.label(crate::i18n::tr("Base type")); datatype_input(ui, "dut-alias-type", &mut self.alias_type, &self.type_choices, &mut self.type_query, &self.name); });
                    ui.weak(crate::i18n::tr("Enter an IEC or named type, bounded text, or a one-dimensional ARRAY. Check ST verifies availability."));
                }
                if self.dut_template == DutTemplate::Enumeration { self.enum_ui(ui); }
                if self.dut_template == DutTemplate::Array {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Lower bound"));
                        ui.add(crate::theme::field(&mut self.array_lower).id_salt("dut-array-lower").desired_width(102.));
                        ui.label(crate::i18n::tr("Upper bound"));
                        ui.add(crate::theme::field(&mut self.array_upper).id_salt("dut-array-upper").desired_width(102.));
                    });
                    ui.horizontal(|ui| { ui.label(crate::i18n::tr("Element type")); datatype_input(ui, "dut-array-element", &mut self.array_element, &self.type_choices, &mut self.type_query, &self.name); });
                    if let (Ok(lower), Ok(upper)) = (self.array_lower.trim().parse::<i32>(), self.array_upper.trim().parse::<i32>()) {
                        if lower <= upper { ui.weak(crate::i18n::format("{} elements · one dimension", &[&(i64::from(upper) - i64::from(lower) + 1).to_string()])); }
                    }
                    ui.weak(crate::i18n::tr("Fixed decimal index bounds. Check ST verifies element type availability and target limits."));
                }
                if self.dut_template == DutTemplate::BoundedString {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Text type"));
                        ui.selectable_value(&mut self.string_wide, false, "STRING");
                        ui.selectable_value(&mut self.string_wide, true, "WSTRING");
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Maximum length"));
                        ui.add(crate::theme::field(&mut self.string_length).id_salt("dut-string-length").desired_width(122.));
                    });
                    ui.weak(crate::i18n::tr("Generates STRING(length) or WSTRING(length). Check ST verifies compiler and target limits."));
                }
                ui.label(crate::i18n::tr("Source preview"));
                egui::ScrollArea::vertical().id_salt("dut-source-preview").max_height(170.).show(ui, |ui| { ui.group(|ui| { ui.monospace(self.dut_preview(self.name.trim())); }); });
                ui.weak(crate::i18n::tr("Use the named type in VAR declarations. Members can use other named types for nesting."));
            }
            let dut_validation = self.validate_dut();
            if let Err(error) = &dut_validation { ui.colored_label(crate::theme::error(), error); }
            let valid_dut = dut_validation.is_ok();
            if self.language == Language::Ld { ui.colored_label(crate::theme::warning(), crate::i18n::tr("Ladder is generated as Structured Text. Verify the program before runtime upload.")); }
            if caps.development_only { crate::theme::note(ui, crate::i18n::tr("Utviklingsprofil. Språkvalg gir ikke compiler- eller runtime-støtte.")); }
            let valid = crate::add_device::valid_name(&self.name, names);
            if let Err(e) = &valid { ui.colored_label(crate::theme::error(), *e); }
            let allowed = permitted(caps, self.kind, self.language);
            if !allowed { ui.colored_label(crate::theme::warning(), crate::i18n::tr("Valgt kombinasjon støttes ikke. Velg et tilgjengelig språk.")); }
            let ready = valid.is_ok() && allowed && valid_dut;
            crate::page::dialog_buttons(ui, |ui| {
                if crate::page::primary(ui, ready, crate::i18n::tr("Legg til objekt")).clicked() || (entered && ready) {
                    result = Some(Request { owner: self.owner, name: self.name.trim().into(), kind: self.kind, language: self.language, return_type: self.return_type.clone() }); close = true;
                }
                if ui.button(crate::i18n::tr("Avbryt")).clicked() { close = true; }
            });
        });
        self.open = open && !close;
        result
    }
}

/// The name of a field in the dialog, as wide as the others.
fn field(ui: &mut egui::Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(96., 24.), egui::Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        crate::theme::muted(),
    );
}

/// The source of a new list of persistent variables.
pub fn persistent_source() -> String {
    "VAR_GLOBAL PERSISTENT RETAIN\n    (* Kept over restart, download and update. *)\n    Counter : DINT;\nEND_VAR\n"
        .into()
}

/// What the Add object menu chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuChoice {
    Object(Kind),
    PersistentVariables,
    Visualization,
    Trace,
    SymbolConfiguration,
    RecipeManager,
    AlarmConfiguration,
    DataSources,
    /// An extension that runs on the PLC, set up in its own tool (Studio 0.999.294).
    PlcExtension,
}

pub fn menu(ui: &mut egui::Ui, caps: &EditorCapabilities) -> Option<MenuChoice> {
    procerion_ui::menu::button(ui, crate::i18n::tr("Legg til objekt"), |ui| menu_items(ui, caps)).inner.flatten()
}

/// The same menu from the dimmed row at the end of a program's objects in the tree.
pub fn tree_menu(ui: &mut egui::Ui, caps: &EditorCapabilities) -> Option<MenuChoice> {
    crate::tree_view::action_menu(ui, crate::i18n::tr("Legg til objekt"), |ui| menu_items(ui, caps)).flatten()
}

fn menu_items(ui: &mut egui::Ui, caps: &EditorCapabilities) -> Option<MenuChoice> {
    use crate::i18n::tr;
    let mut chosen = None;
    let mut entry = |ui: &mut egui::Ui, choice: MenuChoice, label: &str, hint: &str| {
        let enabled = match choice {
            MenuChoice::Object(kind) => caps.object(kind.capability()) && caps.language("st"),
            MenuChoice::PersistentVariables => caps.object(Kind::Gvl.capability()) && caps.language("st"),
            _ => true,
        };
        let hint = if enabled { hint } else { tr("Ikke erklært støttet av målprofilen") };
        if ui.add_enabled(enabled, egui::Button::new(label)).on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
            chosen = Some(choice);
            procerion_ui::menu::close(ui);
        }
    };
    let group = |ui: &mut egui::Ui, title: &str| {
        ui.add_space(2.);
        crate::theme::note(ui, title);
    };
    group(ui, tr("Code"));
    for (kind, label) in [
        (Kind::Program, tr("Program…")),
        (Kind::FunctionBlock, tr("Function block…")),
        (Kind::Function, tr("Function…")),
    ] {
        entry(ui, MenuChoice::Object(kind), label, purpose(kind));
    }
    ui.separator();
    group(ui, tr("Variables and types"));
    entry(ui, MenuChoice::Object(Kind::Gvl), tr("Global variables…"), purpose(Kind::Gvl));
    entry(ui, MenuChoice::PersistentVariables, tr("Persistent variables…"), tr("Global variables that keep their values over restart, download and update"));
    entry(ui, MenuChoice::Object(Kind::Dut), tr("Data type (DUT)…"), purpose(Kind::Dut));
    ui.separator();
    group(ui, tr("Object orientation"));
    entry(ui, MenuChoice::Object(Kind::Interface), tr("Interface…"), purpose(Kind::Interface));
    entry(ui, MenuChoice::Object(Kind::Class), tr("Class…"), purpose(Kind::Class));
    ui.separator();
    group(ui, tr("Screens, alarms and recipes"));
    entry(ui, MenuChoice::Visualization, tr("Ny visualisering …"), tr("A screen for the HMI, shown in the Visu Designer"));
    entry(ui, MenuChoice::AlarmConfiguration, tr("Alarm configuration…"), tr("Alarms evaluated in the PLC program, with acknowledgement"));
    entry(ui, MenuChoice::RecipeManager, tr("Recipes…"), tr("Sets of values for the PLC's variables, written or read at once"));
    entry(ui, MenuChoice::Trace, tr("New trace…"), tr("A scope setup kept with the PLC: channels, task, trigger and view (Procerion runtime)"));
    ui.separator();
    group(ui, tr("Exchange with others"));
    entry(ui, MenuChoice::DataSources, tr("Data sources…"), tr("Values the PLC fetches from web services (JSON over HTTP) into its variables (Procerion runtime)"));
    entry(ui, MenuChoice::SymbolConfiguration, tr("Symbol configuration…"), tr("What the HMI gateway on the PLC may read and write (Procerion runtime)"));
    entry(ui, MenuChoice::PlcExtension, tr("Extension on the PLC…"), tr("A program of an extension that runs on the PLC beside the runtime, such as Home Assistant, set up in the extension's own window (Procerion runtime)"));
    chosen
}

/// What an object is for, in the menu and in the dialog that adds it.
fn purpose(kind: Kind) -> &'static str {
    use crate::i18n::tr;
    match kind {
        Kind::Program => tr("Runs by itself, as often as its task says."),
        Kind::FunctionBlock => tr("A part you use several times, such as a pump or a valve. Each one declared keeps its own values, and a program calls it."),
        Kind::Function => tr("Works out one answer from its inputs and remembers nothing, such as a conversion."),
        Kind::Gvl => tr("Variables every program can read and write."),
        Kind::Dut => tr("A type of your own, such as a structure with everything about a motor, or a list of states."),
        Kind::Interface => tr("The methods several function blocks promise to have, so a program can use any of them."),
        Kind::Class => tr("Variables with methods and properties, without a body of its own."),
        Kind::Method | Kind::Property => "",
    }
}

/// `base` itself when it is free, otherwise the first number after it that is.
pub fn free_name(base: &str, names: &[String]) -> String {
    let taken = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    if !taken(base) {
        return base.to_owned();
    }
    let stem = base.trim_end_matches(|c: char| c.is_ascii_digit());
    (2..).map(|n| format!("{stem}{n}")).find(|name| !taken(name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suggested_name_follows_the_type_until_the_user_writes_one() {
        let mut picker = Picker::default();
        picker.begin(None, Kind::FunctionBlock);
        picker.suggest_name(&["fb_block1".into(), "FB_Block2".into()]);
        assert_eq!(picker.name, "FB_Block3");
        picker.kind = Kind::Function;
        picker.suggest_name(&[]);
        assert_eq!(picker.name, "FC_Function1");
        picker.name = "FC_Scale".into();
        picker.kind = Kind::Program;
        picker.suggest_name(&[]);
        assert_eq!(picker.name, "FC_Scale");
        picker.begin(None, Kind::Gvl);
        picker.suggest_name(&["GVL".into()]);
        assert_eq!(picker.name, "GVL2");
    }
    #[test]
    fn inline_array_fields_validate_bounds_elements_and_recursive_types() {
        for datatype in [
            "ARRAY[0..7] OF BOOL",
            " array [ -2 .. 2 ] of TCounters ",
            "ARRAY[1..3] OF STRING(80)",
            "ARRAY[0..0] OF WSTRING(40)",
        ] {
            assert!(valid_dut_datatype(datatype), "{datatype}");
            assert!(valid_dut_fields(
                "TRecord",
                &[DutField {
                    name: "Items".into(),
                    datatype: datatype.into()
                }]
            )
            .is_ok());
        }
        for datatype in [
            "ARRAY[7..0] OF BOOL",
            "ARRAY[0..1,0..1] OF BOOL",
            "ARRAY[0..2] OF ARRAY[0..2] OF BOOL",
            "ARRAY[0..2] OF BOOL; END_STRUCT",
            "ARRAY[0..2] OF STRING(0)",
            "ARRAY[0..2147483648] OF BOOL",
        ] {
            assert!(!valid_dut_datatype(datatype), "{datatype}");
        }
        assert!(valid_dut_fields(
            "TRecord",
            &[DutField {
                name: "Items".into(),
                datatype: "ARRAY[0..2] OF trecord".into()
            }]
        )
        .is_err());
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.name = "TLabels".into();
        picker.dut_template = DutTemplate::Alias;
        picker.alias_type = "ARRAY[0..2] OF STRING(80)".into();
        assert!(picker.validate_dut().is_ok());
        picker.alias_type = "ARRAY[0..2] OF TLabels".into();
        assert!(picker.validate_dut().is_err());
        assert!(valid_array("TLabels", "0", "2", "ARRAY[0..2] OF BOOL").is_err());
        assert!(struct_source(
            "TRecord",
            &[DutField {
                name: "Items".into(),
                datatype: "ARRAY[0..7] OF BOOL".into()
            }]
        )
        .contains("Items : ARRAY[0..7] OF BOOL;"));
    }
    #[test]
    fn bounded_text_types_work_in_struct_fields_arrays_and_aliases() {
        for datatype in ["STRING(80)", "WSTRING(40)", " string ( 12 ) "] {
            assert!(valid_dut_datatype(datatype));
            assert!(valid_array("TLabels", "0", "2", datatype).is_ok());
            assert!(valid_dut_fields(
                "TRecord",
                &[DutField {
                    name: "Label".into(),
                    datatype: datatype.into()
                }]
            )
            .is_ok());
        }
        for datatype in [
            "STRING[80]",
            "STRING()",
            "STRING(0)",
            "STRING(-1)",
            "STRING(65536)",
            "STRING(80); END_TYPE",
            "STRING(80)(40)",
            "REAL(80)",
            "STRING(80 + 1)",
        ] {
            assert!(!valid_dut_datatype(datatype), "{datatype}");
        }
        assert_eq!(
            struct_source(
                "TRecord",
                &[DutField {
                    name: "Label".into(),
                    datatype: "STRING(80)".into()
                }]
            ),
            "TYPE TRecord :\nSTRUCT\n    Label : STRING(80);\nEND_STRUCT\nEND_TYPE\n"
        );
        assert_eq!(
            array_source("TLabels", "0", "2", "WSTRING(40)"),
            "TYPE TLabels : ARRAY[0..2] OF WSTRING(40);\nEND_TYPE\n"
        );
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.name = "TLabel".into();
        picker.dut_template = DutTemplate::Alias;
        picker.alias_type = "STRING(80)".into();
        assert!(picker.validate_dut().is_ok());
    }
    #[test]
    fn bounded_string_template_validates_and_resets() {
        assert_eq!(
            string_source("TLabel", " 80 ", false),
            "TYPE TLabel : STRING(80);\nEND_TYPE\n"
        );
        assert_eq!(
            string_source("TWideLabel", "40", true),
            "TYPE TWideLabel : WSTRING(40);\nEND_TYPE\n"
        );
        for length in ["1", "80", "65535", " 20 "] {
            assert!(valid_string_length(length).is_ok());
        }
        for length in ["", "0", "-1", "+80", "80.0", "65536", "80); END_TYPE"] {
            assert!(valid_string_length(length).is_err());
        }
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.name = "TWideLabel".into();
        picker.dut_template = DutTemplate::BoundedString;
        picker.string_length = "40".into();
        picker.string_wide = true;
        assert!(picker.validate_dut().is_ok());
        assert!(picker.dut_preview("TWideLabel").contains("WSTRING(40)"));
        picker.string_length = "0".into();
        assert!(picker.validate_dut().is_err());
        picker.begin(None, Kind::Dut);
        assert_eq!(picker.string_length, "80");
        assert!(!picker.string_wide);
    }
    #[test]
    fn array_template_validates_bounds_types_and_resets() {
        assert_eq!(
            array_source("TStates", " -2 ", " 2 ", " TState "),
            "TYPE TStates : ARRAY[-2..2] OF TState;\nEND_TYPE\n"
        );
        for (lo, hi) in [("-2", "2"), ("0", "0"), ("1", "10")] {
            assert!(valid_array("TStates", lo, hi, "TState").is_ok());
        }
        for (lo, hi, element) in [
            ("2", "1", "BOOL"),
            ("", "9", "BOOL"),
            ("0", "3.5", "BOOL"),
            ("0", "10", "TStates"),
            ("0", "10", "BOOL; END_TYPE"),
            ("2147483648", "2147483649", "BOOL"),
        ] {
            assert!(valid_array("TStates", lo, hi, element).is_err());
        }
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.name = "TStates".into();
        picker.dut_template = DutTemplate::Array;
        picker.array_lower = "-2".into();
        picker.array_upper = "2".into();
        picker.array_element = "TState".into();
        assert!(picker.validate_dut().is_ok());
        assert!(picker
            .dut_preview("TStates")
            .contains("ARRAY[-2..2] OF TState"));
        picker.begin(None, Kind::Dut);
        assert_eq!(picker.array_lower, "0");
        assert_eq!(picker.array_upper, "9");
        assert_eq!(picker.array_element, "BOOL");
    }
    #[test]
    fn moving_struct_fields_preserves_types_and_generated_order() {
        let mut fields = vec![
            DutField {
                name: "Ready".into(),
                datatype: "BOOL".into(),
            },
            DutField {
                name: "Counters".into(),
                datatype: "TCounters".into(),
            },
            DutField {
                name: "Level".into(),
                datatype: "REAL".into(),
            },
        ];
        move_dut_item(&mut fields, 2, true);
        assert_eq!(fields[1].name, "Level");
        assert_eq!(fields[1].datatype, "REAL");
        assert_eq!(fields[2].name, "Counters");
        assert_eq!(fields[2].datatype, "TCounters");
        assert_eq!(struct_source("TState",&fields),"TYPE TState :\nSTRUCT\n    Ready : BOOL;\n    Level : REAL;\n    Counters : TCounters;\nEND_STRUCT\nEND_TYPE\n");
        move_dut_item(&mut fields, 1, false);
        assert_eq!(fields[1].name, "Counters");
        move_dut_item(&mut fields, 0, true);
        move_dut_item(&mut fields, 2, false);
        assert_eq!(fields[0].name, "Ready");
        assert_eq!(fields[2].name, "Level");
        assert!(valid_dut_fields("TState", &fields).is_ok());
    }
    #[test]
    fn moving_enum_members_preserves_explicit_values_and_preview_order() {
        let mut values = default_enum_values();
        values[1].value.clear();
        move_dut_item(&mut values, 2, true);
        assert_eq!(
            values.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            ["Idle", "Fault", "Running"]
        );
        assert_eq!(values[1].value, "2");
        assert!(values[2].value.is_empty());
        let source = enum_source("TMode", &values, true);
        assert!(source.contains("TMode_Fault := 2,\n    TMode_Running\n"));
        move_dut_item(&mut values, 1, false);
        assert_eq!(values[1].name, "Running");
        move_dut_item(&mut values, 0, true);
        move_dut_item(&mut values, 2, false);
        move_dut_item(&mut values, usize::MAX, false);
        assert_eq!(values[0].name, "Idle");
        assert_eq!(values[2].name, "Fault");
        move_dut_item::<DutEnumValue>(&mut [], 0, true);
        assert!(valid_enum_values("TMode", &values, true).is_ok());
    }
    #[test]
    fn editable_enum_members_generate_and_validate_source() {
        let values = vec![
            DutEnumValue {
                name: "Idle".into(),
                value: "-5".into(),
            },
            DutEnumValue {
                name: "Running".into(),
                value: String::new(),
            },
            DutEnumValue {
                name: "Fault".into(),
                value: "12".into(),
            },
        ];
        assert!(valid_enum_values("TMode", &values, true).is_ok());
        assert_eq!(enum_source("TMode",&values,true),"TYPE TMode :\n(\n    TMode_Idle := -5,\n    TMode_Running,\n    TMode_Fault := 12\n);\nEND_TYPE\n");
        assert!(enum_source("TMode", &values, false).contains("    Running,"));
        assert!(valid_enum_values("TMode", &[], true).is_err());
        for (name, value) in [
            ("", "0"),
            ("Idle;END_TYPE", "0"),
            ("Idle", "1.5"),
            ("Idle", "1;"),
            ("Idle", "2147483648"),
        ] {
            assert!(valid_enum_values(
                "TMode",
                &[DutEnumValue {
                    name: name.into(),
                    value: value.into()
                }],
                true
            )
            .is_err());
        }
        let duplicates = vec![
            DutEnumValue {
                name: "Idle".into(),
                value: "0".into(),
            },
            DutEnumValue {
                name: "idle".into(),
                value: "1".into(),
            },
        ];
        assert!(valid_enum_values("TMode", &duplicates, true).is_err());
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.dut_template = DutTemplate::Enumeration;
        picker.enum_values = values;
        assert!(picker.dut_preview("TMode").contains("TMode_Idle := -5"));
        picker.begin(None, Kind::Dut);
        assert_eq!(picker.enum_values.len(), 3);
        assert!(picker.prefix_enum_values);
    }
    #[test]
    fn datatype_choices_include_only_named_types_and_refresh_with_context() {
        let context = "TYPE TCounters:STRUCT Count:INT; Ready:BOOL; END_STRUCT TLevel:REAL; \
            Duplicate:INT; duplicate:BOOL; END_TYPE PROGRAM FakeType VAR OtherName:INT; END_VAR END_PROGRAM";
        let choices = type_choices(context, st_language::Dialect::Portable);
        assert!(choices.iter().any(|c| c.name == "BOOL"));
        assert!(choices
            .iter()
            .any(|c| c.name == "TCounters" && c.description.contains("STRUCT")));
        assert!(choices
            .iter()
            .any(|c| c.name == "TLevel" && c.description.contains("REAL")));
        assert!(!choices.iter().any(|c| [
            "Count",
            "FakeType",
            "OtherName",
            "Duplicate",
            "duplicate"
        ]
        .contains(&c.name.as_str())));
        let mut picker = Picker::default();
        picker.set_type_context(context, st_language::Dialect::Portable);
        picker.set_type_context("TYPE TOther:BOOL; END_TYPE", st_language::Dialect::Portable);
        assert!(picker.type_choices.iter().any(|c| c.name == "TOther"));
        assert!(!picker.type_choices.iter().any(|c| c.name == "TCounters"));
    }
    #[test]
    fn custom_struct_fields_validate_and_match_the_compiler_checked_example() {
        let counters = vec![
            DutField {
                name: "Count".into(),
                datatype: "INT".into(),
            },
            DutField {
                name: "Ready".into(),
                datatype: "BOOL".into(),
            },
        ];
        let example = include_str!("../../../examples/st/StructState.st").replace("\r\n", "\n");
        assert!(valid_dut_fields("TCounters", &counters).is_ok());
        assert!(example.starts_with(&struct_source("TCounters", &counters)));
        let state = vec![
            DutField {
                name: "Enabled".into(),
                datatype: "BOOL".into(),
            },
            DutField {
                name: "Name".into(),
                datatype: "STRING".into(),
            },
            DutField {
                name: "Counters".into(),
                datatype: "TCounters".into(),
            },
        ];
        assert!(example.contains(&struct_source("TState", &state)));
        assert!(valid_dut_fields("TState", &state).is_ok());
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.name = "BOOL".into();
        assert!(picker.validate_dut().is_err());
        picker.name = "TState".into();
        assert!(picker.validate_dut().is_ok());

        assert!(valid_dut_fields("TState", &[]).is_err());
        for (name, datatype) in [
            ("BOOL", "INT"),
            ("", "INT"),
            ("A;B", "INT"),
            ("Good", ""),
            ("Good", "STRUCT"),
            ("Good", "TState"),
        ] {
            assert!(valid_dut_fields(
                "TState",
                &[DutField {
                    name: name.into(),
                    datatype: datatype.into()
                }]
            )
            .is_err());
        }
        assert!(valid_dut_fields(
            "TState",
            &[
                DutField {
                    name: "Ready".into(),
                    datatype: "BOOL".into()
                },
                DutField {
                    name: "ready".into(),
                    datatype: "BOOL".into()
                }
            ]
        )
        .is_err());
    }
    #[test]
    fn dut_templates_create_named_types_and_validate_alias_input() {
        assert_eq!(
            DutTemplate::Alias.source("TLevel", "REAL"),
            "TYPE TLevel : REAL;\nEND_TYPE\n"
        );
        assert!(DutTemplate::Union.source("URaw", "").starts_with("TYPE URaw :
UNION
"));
        assert!(DutTemplate::Structure
            .source("TStatus", "INT")
            .contains("TYPE TStatus :\nSTRUCT\n"));
        let enumeration = DutTemplate::Enumeration.source("TMode", "INT");
        assert!(enumeration.contains("TMode_Idle := 0"));
        assert!(enumeration.contains("TMode_Fault := 2"));
        for valid in ["INT", " BOOL ", "TCounters"] {
            assert!(valid_dut_datatype(valid));
        }
        for invalid in [
            "",
            "STRUCT",
            "INT; END_TYPE",
            "ARRAY[2..0] OF INT",
            "INT Other",
        ] {
            assert!(!valid_dut_datatype(invalid));
        }
        let mut picker = Picker::default();
        picker.begin(None, Kind::Dut);
        picker.dut_template = DutTemplate::Alias;
        picker.alias_type = "REAL".into();
        let request = Request {
            owner: None,
            name: "TLevel".into(),
            kind: Kind::Dut,
            language: Language::St,
            return_type: "BOOL".into(),
        };
        assert_eq!(
            picker.template_source(&request).unwrap(),
            "TYPE TLevel : REAL;\nEND_TYPE\n"
        );
        picker.begin(None, Kind::Dut);
        assert!(picker.dut_template == DutTemplate::Structure);
    }
    #[test]
    fn persistent_variables_are_a_global_list_that_keeps_its_values() {
        let mut picker = Picker::default();
        picker.begin_persistent(Some(7));
        assert!(picker.open);
        assert_eq!(picker.owner(), Some(7));
        assert_eq!(picker.name, "PersistentVars");
        let request = Request {
            owner: Some(7),
            name: "PersistentVars".into(),
            kind: Kind::Gvl,
            language: Language::St,
            return_type: String::new(),
        };
        let source = picker.template_source(&request).unwrap();
        assert!(source.starts_with("VAR_GLOBAL PERSISTENT RETAIN\n"));
        assert!(crate::build_diagnostics::preflight(&source).is_empty());
        assert!(st_language::structure::check(&source, st_language::Dialect::Portable).is_empty());
        // An ordinary global variable list keeps its own template.
        picker.begin(Some(7), Kind::Gvl);
        assert_eq!(picker.template_source(&request), None);
    }
    #[test]
    fn incomplete_fbd_declarations_navigate_before_generation_and_reject_old_lines() {
        let mut object = Object::new(None, "Diagram".into(), Kind::Program, Language::Fbd, "BOOL");
        object.declarations = "VAR_EXTERNAL\r\n    Motor :\r\nEND_VAR\r\n".into();
        let issues = crate::build_diagnostics::preflight(&object.declarations);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, 2);
        assert!(issues[0].message.contains("Missing datatype"));
        assert!(crate::bindings::variables(&object.declarations).is_err());
        assert!(object.reveal_declaration_issue(&issues[0]));
        assert!(object.reveal_declarations);
        object.declarations = "VAR_EXTERNAL\r\n    Motor : BOOL;\r\nEND_VAR\r\n".into();
        assert!(crate::build_diagnostics::preflight(&object.declarations).is_empty());
        assert!(!object.reveal_declaration_issue(&issues[0]));
    }

    #[test]
    fn fbd_declaration_navigation_opens_collapsed_editor_without_editing() {
        let mut object = Object::new(None, "Diagram".into(), Kind::Program, Language::Fbd, "BOOL");
        let before = object.declarations.clone();
        let issue = crate::build_diagnostics::Diagnostic {
            source: "Diagram".into(),
            object: Some(0),
            line: 3,
            column: 5,
            message: "test".into(),
            code_line: "    Enable : BOOL;".into(),
        };
        assert!(object.reveal_fbd_diagnostic(&issue));
        assert!(object.reveal_declarations);
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| object.show(ui, &offline_capabilities()));
        });
        assert!(!object.reveal_declarations);
        assert_eq!(object.declarations, before);
    }

    #[test]
    fn unknown_profile_denies_all_and_development_profile_only_allows_implemented_editors() {
        assert!(!permitted(
            &EditorCapabilities::default(),
            Kind::Program,
            Language::St
        ));
        let dev = offline_capabilities();
        assert!(permitted(&dev, Kind::Program, Language::Fbd));
        assert!(!permitted(&dev, Kind::FunctionBlock, Language::Fbd));
        assert!(permitted(&dev, Kind::FunctionBlock, Language::Sfc));
        assert!(!permitted(&dev, Kind::Function, Language::Sfc));
        assert!(permitted(&dev, Kind::Program, Language::Ld));
    }
    #[test]
    fn fbd_declarations_have_a_draggable_bounded_height() {
        let ctx = egui::Context::default();
        let mut object = Object::new(None, "Diagram".into(), Kind::Program, Language::Fbd, "BOOL");
        object.open_declarations();
        let id = object.ladder_editor_id().with("fbd-declarations-height");
        let mut time = 0.;
        let mut render = |object: &mut Object, events, height| {
            time += 0.2;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., height),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| object.show(ui, &offline_capabilities()));
                },
            );
        };
        render(&mut object, vec![], 800.);
        render(&mut object, vec![], 800.);
        let before = ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with("rect")))
            .unwrap();
        assert!(before.height() <= 181.);
        let splitter = ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with("splitter")))
            .unwrap()
            .center();
        render(
            &mut object,
            vec![
                egui::Event::PointerMoved(splitter),
                egui::Event::PointerButton {
                    pos: splitter,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
            800.,
        );
        let moved = splitter + egui::vec2(0., 50.);
        render(&mut object, vec![egui::Event::PointerMoved(moved)], 800.);
        render(
            &mut object,
            vec![egui::Event::PointerButton {
                pos: moved,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
            800.,
        );
        let after = ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with("rect")))
            .unwrap();
        assert!(
            after.height() > before.height() + 30.,
            "{before:?} -> {after:?}"
        );
        assert!(after.bottom() < 550.);
        render(&mut object, vec![], 400.);
        let small = ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with("rect")))
            .unwrap();
        assert!(
            small.height() < after.height(),
            "small={small:?}, after={after:?}"
        );
        assert!(small.bottom() < 300.);
    }
}
