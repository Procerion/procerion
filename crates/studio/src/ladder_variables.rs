//! Contextual Ladder binding setup and explicit, validated local declarations.
use crate::ladder::{CounterKind, Document, Rung};
use eframe::egui;

#[derive(Clone)]
struct DeclarationUndo {
    before: String,
    after: String,
}

fn create_local(source: &str, name: &str, datatype: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::tr("Enter a variable name.").into());
    }
    crate::add_device::valid_name(name, &[]).map_err(|_| {
        crate::i18n::tr("Use letters, digits and underscores; start with a letter or underscore.").to_owned()
    })?;
    let tokens = st_language::lex(name, st_language::Dialect::Portable);
    if tokens.len() != 1 || tokens[0].kind != st_language::Kind::Identifier {
        return Err(crate::i18n::tr("Choose a variable name, not a reserved keyword or datatype.").into());
    }
    if name.to_ascii_lowercase().starts_with("procerionldstate_") {
        return Err(crate::i18n::tr("This prefix is reserved for generated Ladder state.").into());
    }
    if !declarable(datatype) {
        return Err(crate::i18n::format("{} cannot be declared here: an elementary type or a function block of the project.", &[datatype]));
    }
    let vars = crate::bindings::variables(source)?;
    if vars.keys().any(|old| old.eq_ignore_ascii_case(name)) {
        return Err(crate::i18n::format("'{}' is already declared. Choose its existing binding instead.", &[name]));
    }
    if !crate::build_diagnostics::preflight(source).is_empty() {
        return Err(crate::i18n::tr("Fix the existing declaration syntax before adding a variable.").into());
    }
    // Append a separate local section so external declarations/comments stay untouched.
    let result = format!("{source}\nVAR\n    {name} : {datatype};\nEND_VAR\n");
    crate::bindings::variables(&result)?;
    Ok(result)
}

/// The types a variable can be declared with here: the elementary types, and the function
/// blocks Ladder can call (for a box's instance).
fn declarable(datatype: &str) -> bool {
    const ELEMENTARY: [&str; 21] = ["BOOL", "BYTE", "WORD", "DWORD", "LWORD", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "REAL", "LREAL", "TIME", "DATE", "TIME_OF_DAY", "DATE_AND_TIME", "STRING", "WSTRING"];
    ELEMENTARY.iter().any(|kind| kind.eq_ignore_ascii_case(datatype)) || crate::ladder_blocks::find(datatype).is_some_and(|i| !i.is_function())
}

/// A constant where a field takes one: TRUE/FALSE for BOOL, a 16-bit number for INT, and any
/// literal (T#5s, 2.5, 16#FF, 'text') for the other types of a box's pins.
fn constant(name: &str, datatype: &str) -> bool {
    match datatype {
        "BOOL" => matches!(name.to_ascii_uppercase().as_str(), "TRUE" | "FALSE"),
        "INT" => name.parse::<i16>().is_ok(),
        _ => crate::ladder_blocks::literal(name),
    }
}

/// A path into a declared variable (`Recipe.Temp`, `Values[2]`), which a box's pin can take.
fn declared_path(name: &str, source: &str) -> bool {
    let Some(end) = name.find(['.', '[']) else { return false };
    crate::bindings::variables(source).is_ok_and(|vars| vars.keys().any(|old| old.eq_ignore_ascii_case(&name[..end])))
}

fn variable_choices(source: &str, datatype: &str, query: &str) -> Vec<String> {
    let query = query.trim().to_ascii_lowercase();
    crate::bindings::variables(source)
        .map(crate::bindings::with_members)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, kind)| kind.eq_ignore_ascii_case(datatype) && name.to_ascii_lowercase().contains(&query))
        .map(|(name, _)| name)
        .collect()
}

/// Plan the entire declaration change before exposing an Apply action.
fn missing_declarations(rung: &Rung, source: &str) -> Result<(Vec<String>, String), String> {
    let mut copy = rung.clone();
    let fields: Vec<(String, String, bool)> = setup_fields(&mut copy).into_iter().map(|field| (field.value.clone(), field.datatype, field.literals)).collect();
    let mut after = source.to_owned();
    let mut names = Vec::new();
    for (name, datatype, literals) in &fields {
        let (name, datatype) = (name.trim(), datatype.as_str());
        if name.is_empty() || (*literals && constant(name, datatype)) || declared_path(name, &after) {
            continue;
        }
        let vars = crate::bindings::variables(&after)?;
        if let Some((_, kind)) = vars.iter().find(|(old, _)| old.eq_ignore_ascii_case(name)) {
            if !kind.eq_ignore_ascii_case(datatype) {
                return Err(crate::i18n::format("'{}' is used as {}, but is declared or also used as {}. Fix the binding first.", &[name, datatype, kind]));
            }
        } else {
            after = create_local(&after, name, datatype)?;
            names.push(format!("{name} : {datatype}"));
        }
    }
    Ok((names, after))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetupStatus {
    Ready,
    Optional,
    MissingName,
    Undeclared,
    Conflict,
}
impl SetupStatus {
    fn needs_setup(self) -> bool {
        matches!(self, Self::MissingName | Self::Undeclared | Self::Conflict)
    }
}
fn setup_status(
    name: &str,
    datatype: &str,
    source: &str,
    literals: bool,
    required: bool,
) -> SetupStatus {
    let name = name.trim();
    if name.is_empty() {
        return if required {
            SetupStatus::MissingName
        } else {
            SetupStatus::Optional
        };
    }
    if (literals && constant(name, datatype)) || declared_path(name, source) {
        return SetupStatus::Ready;
    }
    let Ok(vars) = crate::bindings::variables(source) else {
        return SetupStatus::Conflict;
    };
    if let Some((_, kind)) = vars.iter().find(|(old, _)| old.eq_ignore_ascii_case(name)) {
        return if kind.eq_ignore_ascii_case(datatype) {
            SetupStatus::Ready
        } else {
            SetupStatus::Conflict
        };
    }
    if create_local(source, name, datatype).is_ok() {
        SetupStatus::Undeclared
    } else {
        SetupStatus::Conflict
    }
}
struct SetupField<'a> {
    group: &'static str,
    label: String,
    value: &'a mut String,
    datatype: String,
    literals: bool,
    required: bool,
}
/// The bindings of a counter; `place` tells where it stands in a branch.
fn counter_fields<'a>(counter: &'a mut crate::ladder::Counter, place: &str, fields: &mut Vec<SetupField<'a>>) {
    fields.push(SetupField {
        group: "Counter · optional bindings",
        label: format!("{place}Reset / load"),
        value: &mut counter.control,
        datatype: "BOOL".into(),
        literals: true,
        required: false,
    });
    fields.push(SetupField {
        group: "Counter · optional bindings",
        label: format!("{place}CV"),
        value: &mut counter.value,
        datatype: "INT".into(),
        literals: false,
        required: false,
    });
    if counter.kind == CounterKind::Ctud {
        fields.push(SetupField {
            group: "Counter · optional bindings",
            label: format!("{place}CD"),
            value: &mut counter.down,
            datatype: "BOOL".into(),
            literals: true,
            required: false,
        });
        fields.push(SetupField {
            group: "Counter · optional bindings",
            label: format!("{place}LD"),
            value: &mut counter.load,
            datatype: "BOOL".into(),
            literals: true,
            required: false,
        });
    }
}
/// The instance and the pins with a value of a function block box called `name` in the list.
fn block_fields<'a>(block: &'a mut crate::ladder_blocks::LdBlock, name: &str, fields: &mut Vec<SetupField<'a>>) {
    let Some(interface) = crate::ladder_blocks::find(&block.type_name) else { return };
    if !block.instance.trim().is_empty() {
        fields.push(SetupField {
            group: "Function blocks",
            label: crate::i18n::format("{} · instance", &[name]),
            value: &mut block.instance,
            datatype: interface.name.clone(),
            literals: false,
            required: false,
        });
    }
    for (pin, value) in block.inputs.iter_mut().filter(|(_, value)| !value.trim().is_empty()) {
        let Some(found) = interface.pin(pin) else { continue };
        fields.push(SetupField {
            group: "Function blocks",
            label: format!("{name} · {pin}"),
            value,
            datatype: found.datatype.to_ascii_uppercase(),
            literals: found.direction != crate::user_fb::Direction::InOut,
            required: false,
        });
    }
    for (pin, value) in block.outputs.iter_mut().filter(|(_, value)| !value.trim().is_empty()) {
        let Some(found) = interface.pin(pin) else { continue };
        fields.push(SetupField {
            group: "Function blocks",
            label: format!("{name} · {pin} →"),
            value,
            datatype: found.datatype.to_ascii_uppercase(),
            literals: false,
            required: false,
        });
    }
}
fn setup_fields(rung: &mut Rung) -> Vec<SetupField<'_>> {
    let mut fields = Vec::new();
    for (branch, contacts) in rung.branches.iter_mut().enumerate() {
        for (contact, item) in contacts.iter_mut().enumerate() {
            if item.is_box() {
                let place = crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(contact + 1).to_string()]);
                if let Some(counter) = &mut item.counter {
                    counter_fields(counter, &format!("{place} · "), &mut fields);
                } else if let Some(block) = &mut item.block {
                    let name = format!("{place} · {}", block.type_name.trim());
                    block_fields(block, &name, &mut fields);
                }
                continue;
            }
            for (place, value) in item.variables_mut() {
                let label = crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(contact + 1).to_string()]);
                fields.push(SetupField {
                    group: "Contacts",
                    label: if place.is_empty() { label } else { format!("{label} · {place}") },
                    value,
                    datatype: "BOOL".into(),
                    literals: false,
                    required: true,
                });
            }
        }
    }
    if rung.coil.writes() {
        fields.push(SetupField {
            group: "Output coil",
            label: crate::i18n::tr("Coil variable").to_owned(),
            value: &mut rung.output,
            datatype: "BOOL".into(),
            literals: false,
            required: true,
        });
    }
    for (number, coil) in rung.coils.iter_mut().enumerate() {
        fields.push(SetupField {
            group: "Output coil",
            label: crate::i18n::format("Coil {} variable", &[&(number + 2).to_string()]),
            value: &mut coil.output,
            datatype: "BOOL".into(),
            literals: false,
            required: true,
        });
    }
    if let Some(comparison) = &mut rung.comparison {
        fields.push(SetupField {
            group: "INT comparison",
            label: crate::i18n::tr("Comparison IN1").to_owned(),
            value: &mut comparison.left,
            datatype: "INT".into(),
            literals: true,
            required: true,
        });
        fields.push(SetupField {
            group: "INT comparison",
            label: crate::i18n::tr("Comparison IN2").to_owned(),
            value: &mut comparison.right,
            datatype: "INT".into(),
            literals: true,
            required: true,
        });
    }
    if let Some(counter) = &mut rung.counter {
        counter_fields(counter, "", &mut fields);
    }
    for (position, block) in rung.block.iter_mut().chain(rung.more_blocks.iter_mut()).enumerate() {
        let name = format!("{} · {}", position + 1, block.type_name.trim());
        block_fields(block, &name, &mut fields);
    }
    if let Some(timer) = &mut rung.timer {
        fields.push(SetupField {
            group: "Timer · optional binding",
            label: "ET".into(),
            value: &mut timer.elapsed,
            datatype: "TIME".into(),
            literals: false,
            required: false,
        });
    }
    fields
}

fn existing_picker(
    ui: &mut egui::Ui,
    value: &mut String,
    declarations: &str,
    datatype: &str,
    editable: bool,
    literals: bool,
) {
    let picker_id = ui.scope_id().with("variable-search");
    let query_id = picker_id.with("query");
    let nav_id = picker_id.with("navigation");
    let mut query = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(picker_id))
        .unwrap_or_default();
    let mut navigation = ui
        .ctx()
        .data_mut(|data| data.get_temp::<crate::ladder::PickerNavigation>(nav_id))
        .unwrap_or_default();
    let mut open = false;
    egui::ComboBox::from_id_salt("existing")
        .selected_text(crate::i18n::format("{} variables", &[datatype]))
        .show_ui(ui, |ui| {
            open = true;
            let (direction, enter, escape) = if ui.memory(|memory| memory.has_focus(query_id)) {
                ui.input_mut(|input| {
                    let direction =
                        if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            1
                        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            -1
                        } else {
                            0
                        };
                    (
                        direction,
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                })
            } else {
                (0, false, false)
            };
            let input = ui.add(
                crate::theme::field(&mut query)
                    .id(query_id)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Search variables…")))
                    .desired_width(242.),
            );
            if !navigation.was_open {
                input.request_focus();
            }
            let mut choices = variable_choices(declarations, datatype, &query);
            if literals && datatype == "BOOL" {
                choices.extend(
                    ["TRUE", "FALSE"]
                        .into_iter()
                        .filter(|literal| {
                            literal
                                .to_ascii_lowercase()
                                .contains(&query.trim().to_ascii_lowercase())
                        })
                        .map(str::to_owned),
                );
            }
            navigation.sync(&query, &choices);
            navigation.step(direction);
            if choices.is_empty() {
                ui.weak(crate::i18n::tr("No matching variables"));
            }
            let mut chosen = None;
            egui::ScrollArea::vertical()
                .max_height(200.)
                .show(ui, |ui| {
                    ui.add_enabled_ui(editable, |ui| {
                        for (index, name) in choices.iter().enumerate() {
                            let row = ui.selectable_label(navigation.selected == index, name);
                            if direction != 0 && navigation.selected == index {
                                ui.scroll_to_rect(row.rect, Some(egui::Align::Center));
                            }
                            if row.clicked() {
                                chosen = Some(name.clone());
                            }
                        }
                    });
                });
            crate::theme::note(ui, crate::i18n::tr("Up/Down: select · Enter: use · Esc: cancel"));
            if enter && editable && !escape {
                chosen = choices.get(navigation.selected).cloned();
            }
            if let Some(chosen) = chosen.filter(|_| editable && !escape) {
                *value = chosen;
                open = false;
            }
            if escape {
                open = false;
            }
            if !open {
                ui.memory_mut(|memory| memory.surrender_focus(query_id));
                egui::Popup::close_all(ui.ctx());
            }
        });
    navigation.was_open = open;
    ui.ctx().data_mut(|data| {
        data.insert_temp(picker_id, query);
        data.insert_temp(nav_id, navigation);
    });
}

struct RowOptions {
    literals: bool,
    focus: bool,
}
impl From<bool> for RowOptions {
    fn from(literals: bool) -> Self {
        Self {
            literals,
            focus: false,
        }
    }
}

pub(crate) fn request_field(ctx: &egui::Context, editor: egui::Id, network: usize, label: String) {
    let id = editor.with("ladder-network-variables");
    ctx.data_mut(|data| {
        data.insert_temp(id, network);
        data.insert_temp(id.with("focus-field"), label);
    });
}

fn binding_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    datatype: &str,
    declarations: &mut String,
    editable: bool,
    options: impl Into<RowOptions>,
) {
    let RowOptions { literals, focus } = options.into();
    let row=ui.push_id(label,|ui| {
        ui.label(label);
        let undo_id=ui.scope_id().with("last-declaration");
        let variables=crate::bindings::variables(declarations);
        ui.horizontal(|ui| {
            let input=ui.add_enabled(editable,crate::theme::field(value).desired_width(232.).hint_text(crate::theme::hint(crate::i18n::tr("Choose or enter a variable…"))));
            if focus && editable {input.request_focus();}
            existing_picker(ui,value,declarations,datatype,editable,literals);
            let literal=literals && constant(value.trim(),datatype);
            let path=declared_path(value.trim(),declarations);
            let existing=variables.as_ref().ok().and_then(|vars|vars.iter().find(|(name,_)|name.eq_ignore_ascii_case(value.trim())).map(|(_,kind)|kind));
            if value.trim().is_empty() {ui.weak(crate::i18n::tr("Not assigned"));}
            else if literal {ui.weak(crate::i18n::tr("Constant"));}
            else if path {ui.colored_label(crate::theme::success(),crate::i18n::tr("Declared"));}
            else if let Some(kind)=existing {
                if kind.eq_ignore_ascii_case(datatype) {ui.colored_label(crate::theme::success(),crate::i18n::tr("Declared"));}
                else {ui.colored_label(crate::theme::error(),crate::i18n::format("Declared {}; expected {}", &[&kind.to_string(), datatype]));}
            } else {
                let candidate=create_local(declarations,value,datatype);
                let response=ui.add_enabled(editable&&candidate.is_ok(),egui::Button::new(crate::i18n::format("+ Declare {}", &[datatype])));
                let response=if let Err(error)=&candidate {response.on_hover_text(error)} else {response.on_hover_text(crate::i18n::tr("Create a local variable in this program. No global or external variable is created."))};
                if response.clicked() {
                    if let Ok(after)=candidate {
                        let before=std::mem::replace(declarations,after.clone());
                        ui.ctx().data_mut(|data|data.insert_temp(undo_id,DeclarationUndo {before,after}));
                    }
                }
            }
        });
        let undo_id=ui.scope_id().with("last-declaration");
        if let Some(undo)=ui.ctx().data_mut(|data|data.get_temp::<DeclarationUndo>(undo_id)) {
            if ui.add_enabled(editable&&*declarations==undo.after,egui::Button::new(crate::i18n::tr("Undo declaration")).small()).on_hover_text(crate::i18n::tr("Remove the last declaration created by this row, if the declaration text is unchanged.")).clicked() {
                *declarations=undo.before;ui.ctx().data_mut(|data|data.remove::<DeclarationUndo>(undo_id));
            }
        }
    });
    if focus {
        ui.scroll_to_rect(row.response.rect, Some(egui::Align::Center));
    }
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    editor: egui::Id,
    document: &mut Document,
    declarations: &mut String,
    editable: bool,
) {
    let id = editor.with("ladder-network-variables");
    let Some(index) = ui.ctx().data_mut(|data| data.get_temp::<usize>(id)) else {
        return;
    };
    let Some(rung) = document.rungs.get_mut(index) else {
        ui.ctx().data_mut(|data| data.remove::<usize>(id));
        return;
    };
    let mut close = false;
    let response=egui::Modal::new(id).show(ui.ctx(),|ui| {
        ui.set_width(710_f32.min((ui.ctx().content_rect().width()-60.).max(200.)));
        ui.heading(crate::i18n::format("Variables · Network {} · {}", &[&(index+1).to_string(), &rung.name.to_string()]));
        ui.weak(crate::i18n::tr("Choose an existing variable, or enter a name and click Declare. Local variables belong to the whole program."));
        if !editable {ui.colored_label(crate::theme::warning(),crate::i18n::tr("Read-only target profile"));}
        if let Err(error)=crate::bindings::variables(declarations) {ui.colored_label(crate::theme::error(),error);}
        let focus_label=ui.ctx().data_mut(|data|data.get_temp::<String>(id.with("focus-field")));
        ui.ctx().data_mut(|data|data.remove::<String>(id.with("focus-field")));
        let filter_id=id.with(("needs-setup",index));
        let mut only_pending=ui.ctx().data_mut(|data|data.get_temp::<bool>(filter_id)).unwrap_or(false);
        if focus_label.is_some() {only_pending=false;}
        let fields=setup_fields(rung);
        let statuses=fields.iter().map(|field|setup_status(field.value,&field.datatype,declarations,field.literals,field.required)).collect::<Vec<_>>();
        let pending=statuses.iter().filter(|status|status.needs_setup()).count();
        ui.horizontal(|ui| {
            ui.colored_label(if pending==0 {crate::theme::success()}else{crate::theme::accent()},crate::i18n::format("Needs setup: {} fields", &[&pending.to_string()]));
            ui.weak(crate::i18n::tr("Local binding check · compiler check still required"));
        });
        let mut refresh=false;
        ui.horizontal(|ui| {
            refresh=ui.checkbox(&mut only_pending,crate::i18n::tr("Only fields needing setup")).changed();
            if only_pending && ui.button(crate::i18n::tr("Refresh list")).on_hover_text(crate::i18n::tr("Hide fields that are now resolved. Fields stay visible while you edit them.")).clicked() {refresh=true;}
        });
        let visible_id=filter_id.with("visible");
        let mut visible=ui.ctx().data_mut(|data|data.get_temp::<Vec<String>>(visible_id));
        if refresh || visible.is_none() {
            visible=Some(fields.iter().zip(&statuses).filter(|(_,status)|status.needs_setup()).map(|(field,_)|field.label.clone()).collect());
        }
        let visible=visible.unwrap_or_default();
        ui.ctx().data_mut(|data| {data.insert_temp(filter_id,only_pending);data.insert_temp(visible_id,visible.clone());});
        egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height()*0.53).show(ui,|ui| {
            let mut group="";let mut count=0;
            for field in fields {
                if only_pending && !visible.contains(&field.label) {continue;}
                if group!=field.group {if count>0 {ui.separator();}ui.strong(field.group);group=field.group;}
                let status=setup_status(field.value,&field.datatype,declarations,field.literals,field.required);
                binding_row(ui,&field.label,field.value,&field.datatype,declarations,editable,RowOptions {literals:field.literals,focus:focus_label.as_ref()==Some(&field.label)});
                match status {
                    SetupStatus::MissingName=> {ui.colored_label(crate::theme::accent(),crate::i18n::tr("A variable name is required."));}
                    SetupStatus::Undeclared=> {ui.colored_label(crate::theme::accent(),crate::i18n::tr("Not declared yet · choose an existing variable or use Declare."));}
                    SetupStatus::Conflict=> {ui.colored_label(crate::theme::error(),crate::i18n::tr("Invalid name, declaration syntax or incompatible datatype."));}
                    _=>{}
                }
                count+=1;
            }
            if count==0 {ui.weak(crate::i18n::tr("No fields in this view. Turn off the filter or refresh the list after changing bindings."));}
        });
        ui.separator();
        let batch_id=id.with("batch-undo");
        match missing_declarations(rung,declarations) {
            Ok((names,after)) if !names.is_empty()=> {
                ui.horizontal(|ui| {
                    if ui.add_enabled(editable,egui::Button::new(crate::i18n::format("Declare all missing ({})", &[&(names.len()).to_string()]))).on_hover_text(names.join("\n")).clicked() {
                        let before=std::mem::replace(declarations,after.clone());
                        ui.ctx().data_mut(|data|data.insert_temp(batch_id,DeclarationUndo {before,after}));
                    }
                    ui.weak(crate::i18n::tr("Uses the names already entered above."));
                });
            }
            Ok(_)=> {ui.weak(crate::i18n::tr("All named bindings are declared or are constants. Empty fields still need a name."));}
            Err(error)=> {ui.colored_label(crate::theme::error(),error);}
        }
        if let Some(undo)=ui.ctx().data_mut(|data|data.get_temp::<DeclarationUndo>(batch_id)) {
            if ui.add_enabled(editable&&*declarations==undo.after,egui::Button::new(crate::i18n::tr("Undo batch declaration"))).clicked() {
                *declarations=undo.before;ui.ctx().data_mut(|data|data.remove::<DeclarationUndo>(batch_id));
            }
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Edit declarations as ST…")).clicked() {ui.ctx().data_mut(|data|data.insert_temp(editor.with("ladder-declaration-dialog"),true));close=true;}
            if ui.button(crate::i18n::tr("Done")).clicked() {close=true;}
        });
    });
    if close || response.should_close() {
        ui.ctx().data_mut(|data| {
            data.remove::<usize>(id);
            data.remove::<Vec<String>>(id.with(("needs-setup", index)).with("visible"));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn position(shape: &egui::epaint::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() / 2.)
            }
            egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, label)),
            _ => None,
        }
    }
    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }
    }
    fn click_event(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }
    #[test]
    fn requested_field_reveals_correct_network_and_focuses_only_in_editable_mode() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let editor = egui::Id::unique("focus-route");
            let mut doc = Document::default();
            doc.rungs.push(Rung::default());
            let original = doc.clone();
            let mut declarations = "VAR Enable,Lamp:BOOL; END_VAR".to_owned();
            let source = declarations.clone();
            let filter_id = editor
                .with("ladder-network-variables")
                .with(("needs-setup", 1usize));
            ctx.data_mut(|data| {
                data.insert_temp(filter_id, true);
                data.insert_temp(filter_id.with("visible"), Vec::<String>::new());
            });
            request_field(&ctx, editor, 1, "Coil variable".into());
            let render = |doc: &mut Document, declarations: &mut String, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1300., 1000.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| show(ui, editor, doc, declarations, editable));
                    },
                )
            };
            let _ = render(&mut doc, &mut declarations, vec![]);
            let output = render(&mut doc, &mut declarations, vec![]);
            assert!(output
                .shapes
                .iter()
                .any(|s| position(&s.shape, "Coil variable").is_some()));
            assert_eq!(
                ctx.data_mut(|data| data.get_temp::<bool>(filter_id)),
                Some(false)
            );
            assert_eq!(doc, original);
            let _ = render(
                &mut doc,
                &mut declarations,
                vec![egui::Event::Text("X".into())],
            );
            if editable {
                assert!(doc.rungs[1].output.contains('X'));
            } else {
                assert_eq!(doc, original);
            }
            assert_eq!(doc.rungs[0], original.rungs[0]);
            assert_eq!(declarations, source);
        }
    }
    #[test]
    fn setup_status_distinguishes_required_optional_constant_and_type_errors() {
        let source =
            "VAR Enable:BOOL; Count:INT; Elapsed:TIME; END_VAR VAR_EXTERNAL Shared:BOOL; END_VAR";
        assert_eq!(
            setup_status("", "BOOL", source, false, true),
            SetupStatus::MissingName
        );
        assert_eq!(
            setup_status("", "TIME", source, false, false),
            SetupStatus::Optional
        );
        assert_eq!(
            setup_status("Shared", "BOOL", source, false, true),
            SetupStatus::Ready
        );
        assert_eq!(
            setup_status("TRUE", "BOOL", source, true, false),
            SetupStatus::Ready
        );
        assert_eq!(
            setup_status("-32768", "INT", source, true, true),
            SetupStatus::Ready
        );
        assert_eq!(
            setup_status("NewSignal", "BOOL", source, false, true),
            SetupStatus::Undeclared
        );
        assert_eq!(
            setup_status("Enable", "INT", source, true, true),
            SetupStatus::Conflict
        );
        assert_eq!(
            setup_status("40000", "INT", source, true, true),
            SetupStatus::Conflict
        );
        assert_eq!(
            setup_status("END_VAR", "BOOL", source, false, true),
            SetupStatus::Conflict
        );
        assert_eq!(
            setup_status("Signal", "BOOL", "VAR Bad : END_VAR", false, true),
            SetupStatus::Conflict
        );
    }
    #[test]
    fn optional_empty_timer_and_counter_fields_do_not_count_as_pending() {
        let mut rung = Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            counter: Some(crate::ladder::Counter {
                kind: CounterKind::Ctud,
                preset: 3,
                control: String::new(),
                value: String::new(),
                down: String::new(),
                load: String::new(),
                lower_output: false,
            }),
            timer: Some(crate::ladder::Timer {
                kind: crate::ladder::TimerKind::Ton,
                preset_ms: 1000,
                elapsed: String::new(),
            }),
            ..Default::default()
        };
        let source = "VAR Enable,Lamp:BOOL; END_VAR";
        let fields = setup_fields(&mut rung);
        assert_eq!(fields.len(), 7);
        assert!(fields.iter().all(|field| !setup_status(
            field.value,
            &field.datatype,
            source,
            field.literals,
            field.required
        )
        .needs_setup()));
    }
    #[test]
    fn pending_filter_keeps_resolved_rows_until_explicit_refresh_without_editing() {
        let ctx = egui::Context::default();
        let editor = egui::Id::unique("pending-filter-ui");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut declarations = "VAR Enable:BOOL; END_VAR".to_owned();
        ctx.data_mut(|data| data.insert_temp(editor.with("ladder-network-variables"), 0usize));
        let render = |doc: &mut Document, declarations: &mut String, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1300., 1000.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| show(ui, editor, doc, declarations, false));
                },
            )
        };
        let _ = render(&mut doc, &mut declarations, vec![]);
        let output = render(&mut doc, &mut declarations, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, "Only fields needing setup"))
            .unwrap();
        for pressed in [true, false] {
            let _ = render(&mut doc, &mut declarations, click_event(pos, pressed));
        }
        let output = render(&mut doc, &mut declarations, vec![]);
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Coil variable").is_some()));
        assert!(!output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Branch 1 · Contact 1").is_some()));
        assert_eq!(declarations, "VAR Enable:BOOL; END_VAR");
        declarations = "VAR Enable,Lamp:BOOL; END_VAR".to_owned();
        let output = render(&mut doc, &mut declarations, vec![]);
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Coil variable").is_some()));
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Needs setup: 0 fields").is_some()));
        let pos = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, "Refresh list"))
            .unwrap();
        for pressed in [true, false] {
            let _ = render(&mut doc, &mut declarations, click_event(pos, pressed));
        }
        let output = render(&mut doc, &mut declarations, vec![]);
        assert!(!output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Coil variable").is_some()));
        assert_eq!(doc, original);
        assert_eq!(declarations, "VAR Enable,Lamp:BOOL; END_VAR");
    }
    #[test]
    fn picker_keyboard_selects_filters_and_never_applies_in_readonly() {
        for datatype in ["BOOL", "INT", "TIME"] {
            for editable in [true, false] {
                let ctx = egui::Context::default();
                let mut value = "Original".to_owned();
                let declarations = format!("VAR Alpha,Beta,Gamma:{datatype}; END_VAR");
                let render = |value: &mut String, events| {
                    procerion_ui::preview::run(&ctx, 
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(1200., 900.),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                existing_picker(ui, value, &declarations, datatype, editable, false)
                            });
                        },
                    )
                };
                let _ = render(&mut value, vec![]);
                let output = render(&mut value, vec![]);
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| position(&s.shape, &format!("{datatype} variables")))
                    .unwrap();
                for pressed in [true, false] {
                    let _ = render(&mut value, click_event(pos, pressed));
                }
                let _ = render(&mut value, vec![]);
                let _ = render(&mut value, vec![key_event(egui::Key::ArrowDown)]);
                assert_eq!(value, "Original");
                let _ = render(&mut value, vec![key_event(egui::Key::Enter)]);
                assert_eq!(value, if editable { "Beta" } else { "Original" });
                if !editable {
                    let _ = render(&mut value, vec![key_event(egui::Key::Escape)]);
                }
                for pressed in [true, false] {
                    let _ = render(&mut value, click_event(pos, pressed));
                }
                let _ = render(&mut value, vec![]);
                let _ = render(&mut value, vec![egui::Event::Text("Al".into())]);
                let _ = render(&mut value, vec![key_event(egui::Key::Enter)]);
                assert_eq!(value, if editable { "Alpha" } else { "Original" });
            }
        }
    }
    #[test]
    fn escape_closes_picker_before_variables_dialog_and_preserves_source() {
        let ctx = egui::Context::default();
        let editor = egui::Id::unique("escape-levels");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut declarations = "VAR Enable,Lamp:BOOL; END_VAR".to_owned();
        let source = declarations.clone();
        ctx.data_mut(|data| data.insert_temp(editor.with("ladder-network-variables"), 0usize));
        let render = |doc: &mut Document, declarations: &mut String, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1300., 950.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| show(ui, editor, doc, declarations, true));
                },
            )
        };
        let _ = render(&mut doc, &mut declarations, vec![]);
        let output = render(&mut doc, &mut declarations, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, "BOOL variables"))
            .unwrap();
        for pressed in [true, false] {
            let _ = render(&mut doc, &mut declarations, click_event(pos, pressed));
        }
        let _ = render(&mut doc, &mut declarations, vec![]);
        let _ = render(
            &mut doc,
            &mut declarations,
            vec![egui::Event::Text("NoMatch".into())],
        );
        let _ = render(
            &mut doc,
            &mut declarations,
            vec![key_event(egui::Key::Enter)],
        );
        assert_eq!(doc, original);
        let _ = render(
            &mut doc,
            &mut declarations,
            vec![key_event(egui::Key::Escape)],
        );
        assert!(ctx
            .data_mut(|data| data.get_temp::<usize>(editor.with("ladder-network-variables")))
            .is_some());
        assert!(!egui::Popup::is_any_open(&ctx));
        let _ = render(&mut doc, &mut declarations, vec![]);
        let _ = render(
            &mut doc,
            &mut declarations,
            vec![key_event(egui::Key::Escape)],
        );
        assert!(ctx
            .data_mut(|data| data.get_temp::<usize>(editor.with("ladder-network-variables")))
            .is_none());
        assert_eq!(doc, original);
        assert_eq!(declarations, source);
    }
    #[test]
    fn batch_button_and_undo_use_real_dialog_and_respect_readonly() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let editor = egui::Id::unique("batch-ui");
            let mut document = Document::default();
            document.rungs[0].branches[0][0].variable = "NewInput".into();
            document.rungs[0].output = "NewOutput".into();
            let original = document.clone();
            let mut declarations = String::new();
            ctx.data_mut(|data| data.insert_temp(editor.with("ladder-network-variables"), 0usize));
            let render = |document: &mut Document, declarations: &mut String, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1200., 1000.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| show(ui, editor, document, declarations, editable));
                    },
                )
            };
            let _ = render(&mut document, &mut declarations, vec![]);
            let output = render(&mut document, &mut declarations, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape, "Declare all missing (2)"))
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    &mut document,
                    &mut declarations,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            if editable {
                assert_eq!(crate::bindings::variables(&declarations).unwrap().len(), 2);
                let _ = render(&mut document, &mut declarations, vec![]);
                let output = render(&mut document, &mut declarations, vec![]);
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| position(&s.shape, "Undo batch declaration"))
                    .unwrap();
                for pressed in [true, false] {
                    let _ = render(
                        &mut document,
                        &mut declarations,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
            }
            assert!(declarations.is_empty());
            assert_eq!(document, original);
        }
    }
    #[test]
    fn search_is_case_insensitive_and_keeps_types_separate() {
        let source="VAR StartMotor,StopMotor:BOOL; MotorSpeed:INT; Delay:TIME; END_VAR VAR_EXTERNAL MotorReady:BOOL; END_VAR";
        assert_eq!(
            variable_choices(source, "BOOL", "motor"),
            vec!["MotorReady", "StartMotor", "StopMotor"]
        );
        assert_eq!(variable_choices(source, "INT", "MOTOR"), vec!["MotorSpeed"]);
        assert!(variable_choices(source, "TIME", "motor").is_empty());
    }
    #[test]
    fn batch_declaration_deduplicates_names_and_preserves_external_source() {
        let mut rung = Rung::default();
        rung.branches[0][0].variable = "Motor".into();
        rung.output = "motor".into();
        let source = "(* preserved *)\r\nVAR_EXTERNAL Shared:BOOL; END_VAR\r\n";
        let (names, after) = missing_declarations(&rung, source).unwrap();
        assert_eq!(names, vec!["Motor : BOOL"]);
        assert!(after.starts_with(source));
        assert_eq!(crate::bindings::variables(&after).unwrap().len(), 2);
        assert!(missing_declarations(&rung, &after).unwrap().0.is_empty());
    }
    #[test]
    fn batch_rejects_conflicting_types_without_changing_source() {
        let rung = Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            output: "Motor".into(),
            comparison: Some(crate::ladder::Comparison {
                left: "Motor".into(),
                right: "10".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let source = "VAR Existing:BOOL; END_VAR".to_owned();
        let original = source.clone();
        assert!(missing_declarations(&rung, &source).is_err());
        assert_eq!(source, original);
    }
    #[test]
    fn declare_button_adds_only_the_named_variable_and_undo_restores_exact_source() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let source = "(* keep *)\r\nVAR_EXTERNAL Shared : BOOL; END_VAR\r\n";
            let mut declarations = source.to_owned();
            let mut value = "Fresh".to_owned();
            let render = |declarations: &mut String, value: &mut String, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1200., 900.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            binding_row(ui, "Coil", value, "BOOL", declarations, editable, false)
                        });
                    },
                )
            };
            let _ = render(&mut declarations, &mut value, vec![]);
            let output = render(&mut declarations, &mut value, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape, "+ Declare BOOL"))
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    &mut declarations,
                    &mut value,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            if editable {
                assert!(declarations.starts_with(source));
                assert_eq!(
                    crate::bindings::variables(&declarations).unwrap()["Fresh"],
                    "BOOL"
                );
                let output = render(&mut declarations, &mut value, vec![]);
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| position(&s.shape, "Undo declaration"))
                    .unwrap();
                for pressed in [true, false] {
                    let _ = render(
                        &mut declarations,
                        &mut value,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
            }
            assert_eq!(declarations, source);
            assert_eq!(value, "Fresh");
        }
    }
    #[test]
    fn create_preserves_external_sections_comments_and_case_insensitive_uniqueness() {
        let source = "(* lab *)\r\nVAR_EXTERNAL Shared : BOOL; END_VAR\r\n";
        for datatype in ["BOOL", "INT", "TIME"] {
            let after = create_local(source, "MotorValue", datatype).unwrap();
            assert!(after.starts_with(source));
            assert_eq!(
                crate::bindings::variables(&after).unwrap()["MotorValue"],
                datatype
            );
        }
        assert!(create_local(source, "shared", "BOOL").is_err());
    }
    #[test]
    fn creation_rejects_keywords_injection_generated_names_and_broken_source() {
        for name in [
            "",
            "Motor : BOOL;",
            "END_VAR",
            "BOOL",
            "1Motor",
            "ProcerionLdState_CounterN1",
        ] {
            assert!(create_local("", name, "BOOL").is_err(), "{name}");
        }
        assert!(create_local("VAR Motor : END_VAR", "New", "BOOL").is_err());
        assert!(create_local("", "New", "MotorType").is_err(), "only elementary types and the project's function blocks");
        assert!(create_local("", "New", "REAL").is_ok());
    }
    /// The function block boxes of a network: their instance, the pins with a variable and the
    /// copied outputs, typed from the block; constants and paths need no declaration.
    #[test]
    fn the_boxes_pins_are_set_up_with_their_types() {
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", "FUNCTION_BLOCK FB_Add
VAR_INPUT
    Step : DINT;
    Factor : REAL;
END_VAR
VAR_OUTPUT
    Total : DINT;
END_VAR
END_FUNCTION_BLOCK
")]);
        let add = |instance: &str, step: &str, total: &str| crate::ladder_blocks::LdBlock {
            type_name: "FB_Add".into(),
            instance: instance.into(),
            inputs: [("Step".to_owned(), step.to_owned()), ("Factor".to_owned(), "Recipe.Factor".to_owned())].into(),
            outputs: [("Total".to_owned(), total.to_owned())].into(),
            ..Default::default()
        };
        let mut rung = Rung { block: Some(add("Adder", "2", "Sum")), more_blocks: vec![add("Other", "StepSize", "Sum2")], ..Default::default() };
        let source = "VAR Enable, Lamp : BOOL; Adder : FB_Add; Recipe : RecipeType; END_VAR";
        let (names, after) = missing_declarations(&rung, source).unwrap();
        assert_eq!(names, ["Sum : DINT", "Other : FB_Add", "StepSize : DINT", "Sum2 : DINT"]);
        let fields = setup_fields(&mut rung);
        let labels: Vec<_> = fields.iter().map(|field| field.label.as_str()).collect();
        assert!(labels.contains(&"1 · FB_Add · instance") && labels.contains(&"2 · FB_Add · Total →"), "{labels:?}");
        for field in &fields {
            assert!(!setup_status(field.value, &field.datatype, &after, field.literals, field.required).needs_setup(), "{} after Declare all", field.label);
        }
        // A variable of another type is a conflict.
        let wrong = "VAR Enable, Lamp : BOOL; Adder : FB_Add; Recipe : RecipeType; Sum : BOOL; END_VAR";
        assert!(missing_declarations(&rung, wrong).unwrap_err().contains("Sum"));
    }
}
