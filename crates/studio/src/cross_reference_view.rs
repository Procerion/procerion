//! The cross reference window (Studio 0.999.332): every use of one variable in the project, with
//! a filter on access and a click that opens the place. The search itself is in
//! [`crate::cross_reference`].
use super::*;
use crate::cross_reference::{self as xref, Access, Place, Target, Use};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct View {
    pub open: bool,
    pub name: String,
    /// The POU that owns the variable; None: global.
    pub owner: Option<String>,
    /// The owners the name has in the project (None: a global variable).
    pub owners: Vec<Option<String>>,
    pub hidden: BTreeSet<Access>,
    pub filter: String,
    pub uses: Vec<Use>,
}

/// One ST text of the project, with the POU it belongs to.
pub(crate) struct Text<'a> {
    pub source: &'a str,
    /// The POU (a method: its parent); None: a global variable list.
    pub pou: Option<String>,
    pub place: Box<dyn Fn(std::ops::Range<usize>) -> Place + 'a>,
    pub label: String,
    /// The PLC the text belongs to (None: the local project).
    pub device: Option<u64>,
}

impl Studio {
    pub(crate) fn device_label(&self, owner: Option<u64>) -> String {
        owner
            .and_then(|id| self.instances.iter().find(|d| d.id == id))
            .map_or_else(
                || crate::i18n::tr("Lokalt prosjekt").to_owned(),
                |d| d.name.clone(),
            )
    }

    pub(crate) fn cross_reference_texts(&self) -> Vec<Text<'_>> {
        let mut texts = Vec::new();
        for owner in std::iter::once(None).chain(self.instances.iter().map(|d| Some(d.id))) {
            let source = self.main_source(owner);
            if source.is_empty() {
                continue;
            }
            texts.push(Text {
                source,
                pou: Some(crate::task::program_name(source).unwrap_or_else(|| "Main".into())),
                place: Box::new(move |range| Place::Main { owner, range }),
                label: format!("{} / Main", self.device_label(owner)),
                device: owner,
            });
        }
        for (index, object) in self.objects.iter().enumerate() {
            let pou = if object.kind == objects::Kind::Gvl {
                None
            } else if object.kind.is_member() {
                object.parent.clone()
            } else {
                Some(object.name.clone())
            };
            let name = match (&object.parent, object.kind.is_member()) {
                (Some(parent), true) => format!("{parent}.{}", object.name),
                _ => object.name.clone(),
            };
            let label = format!("{} / {name}", self.device_label(object.owner));
            let graphical = matches!(
                object.language,
                objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
            );
            if graphical {
                texts.push(Text {
                    source: &object.declarations,
                    pou: pou.clone(),
                    place: Box::new(move |range| Place::Object {
                        index,
                        declarations: true,
                        range,
                    }),
                    label: label.clone(),
                    device: object.owner,
                });
            } else if object.language == objects::Language::St {
                texts.push(Text {
                    source: &object.source,
                    pou: pou.clone(),
                    place: Box::new(move |range| Place::Object {
                        index,
                        declarations: false,
                        range,
                    }),
                    label: label.clone(),
                    device: object.owner,
                });
            }
            if object.language == objects::Language::Fbd {
                for network in &object.fbd.document.networks {
                    for block in network
                        .graph
                        .blocks
                        .iter()
                        .filter(|b| b.kind == crate::fbd::BlockKind::Execute)
                    {
                        let (network_id, block_id) = (network.id, block.id);
                        texts.push(Text {
                            source: &block.execute_code,
                            pou: pou.clone(),
                            place: Box::new(move |range| Place::Execute {
                                index,
                                network: network_id,
                                block: block_id,
                                range,
                            }),
                            label: format!("{label} · {} · {}", network.name, block.name),
                            device: object.owner,
                        });
                    }
                }
            }
        }
        texts
    }

    /// The owners `name` has: the POUs that declare it as their own, and global (None) when a
    /// global variable list or VAR_GLOBAL declares it.
    pub(crate) fn cross_reference_owners(&self, name: &str) -> Vec<Option<String>> {
        let mut owners = Vec::new();
        for text in self.cross_reference_texts() {
            let owner = if text.pou.is_none() {
                xref::declares(text.source, name).then_some(None)
            } else if xref::declares_own(text.source, name) {
                Some(text.pou.clone())
            } else if xref::declares(text.source, name) {
                // VAR_GLOBAL in a program text, or VAR_EXTERNAL of a global.
                Some(None)
            } else {
                None
            };
            if let Some(owner) = owner {
                if !owners.iter().any(|o: &Option<String>| match (o, &owner) {
                    (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                    (None, None) => true,
                    _ => false,
                }) {
                    owners.push(owner);
                }
            }
        }
        owners
    }

    /// The instances the tasks of every PLC call `program` as.
    pub(crate) fn instances_of(&self, program: &str) -> Vec<String> {
        let mut instances: Vec<String> = Vec::new();
        for panel in std::iter::once(&self.runtime).chain(self.instances.iter().map(|d| &d.runtime))
        {
            for call in panel.task.entries() {
                if call.program.eq_ignore_ascii_case(program)
                    && !instances
                        .iter()
                        .any(|i| i.eq_ignore_ascii_case(&call.instance))
                {
                    instances.push(call.instance.clone());
                }
            }
        }
        instances
    }

    /// Every use of the variable in the project.
    pub(crate) fn cross_reference_uses(&self, target: &Target) -> Vec<Use> {
        let tr = crate::i18n::tr;
        let mut uses = Vec::new();
        for text in self.cross_reference_texts() {
            let take = match (&target.owner, &text.pou) {
                (None, None) => true,
                // A POU's own variable of the same name hides the global one.
                (None, Some(_)) => !xref::declares_own(text.source, &target.name),
                (Some(owner), Some(pou)) => owner.eq_ignore_ascii_case(pou),
                (Some(_), None) => false,
            };
            if !take {
                continue;
            }
            for found in xref::st_uses(text.source, &target.name, false) {
                uses.push(Use {
                    access: found.access,
                    location: crate::i18n::format(
                        "{} · linje {}",
                        &[&text.label, &found.line.to_string()],
                    ),
                    place: (text.place)(found.range),
                    text: found.text,
                });
            }
        }
        for (index, object) in self.objects.iter().enumerate() {
            let pou = object.name.as_str();
            let hidden =
                target.owner.is_none() && xref::declares_own(&object.declarations, &target.name);
            if hidden || !target.bare_in(Some(pou)) {
                continue;
            }
            let label = format!("{} / {}", self.device_label(object.owner), object.name);
            match object.language {
                objects::Language::Fbd => {
                    for network in &object.fbd.document.networks {
                        for (access, block, text) in xref::fbd_uses(target, pou, &network.graph) {
                            uses.push(Use {
                                access,
                                place: Place::Fbd {
                                    index,
                                    network: network.id,
                                    block,
                                },
                                location: format!("{label} · {}", network.name),
                                text,
                            });
                        }
                    }
                }
                objects::Language::Ld => {
                    for (network, rung) in object.ladder.rungs.iter().enumerate() {
                        for (access, text) in xref::ld_uses(target, pou, rung) {
                            uses.push(Use {
                                access,
                                place: Place::Ld { index, network },
                                location: crate::i18n::format(
                                    "{} · nettverk {}",
                                    &[&label, &(network + 1).to_string()],
                                ),
                                text,
                            });
                        }
                    }
                }
                objects::Language::Sfc => {
                    for (access, text) in xref::sfc_uses(target, pou, &object.sfc) {
                        uses.push(Use {
                            access,
                            place: Place::Sfc { index },
                            location: label.clone(),
                            text,
                        });
                    }
                }
                _ => {}
            }
        }
        for (index, visualization) in self.visualization_list().iter().enumerate() {
            let design = &visualization.design;
            let location = format!("HMI · {}", visualization.name);
            let mut written = BTreeSet::new();
            for command in design.commands() {
                if target.path(&command.path) && written.insert(command.path.clone()) {
                    uses.push(Use {
                        access: Access::Write,
                        place: Place::Visualization { index },
                        location: location.clone(),
                        text: format!("{} {}", tr("Kommando"), command.path),
                    });
                }
            }
            for (path, _) in design.inputs() {
                if target.path(path) && written.insert(path.to_owned()) {
                    uses.push(Use {
                        access: Access::Write,
                        place: Place::Visualization { index },
                        location: location.clone(),
                        text: format!("{} {path}", tr("Inndata")),
                    });
                }
            }
            for path in plc_studio::hmi_gateway::bound_paths(design) {
                if target.path(&path) && !written.contains(&path) {
                    uses.push(Use {
                        access: Access::Read,
                        place: Place::Visualization { index },
                        location: location.clone(),
                        text: path,
                    });
                }
            }
        }
        for device in &self.instances {
            let id = device.id;
            let panel = &device.runtime;
            let calls = panel.task.entries();
            if let Some(symbols) = &panel.symbols {
                for entry in &symbols.symbols {
                    if target.path(&entry.path) {
                        uses.push(Use {
                            access: match entry.access {
                                crate::symbol_config::Access::Read => Access::Read,
                                crate::symbol_config::Access::ReadWrite => Access::ReadWrite,
                            },
                            place: Place::Symbols { device: id },
                            location: format!("{} · {}", device.name, tr("Symbolkonfigurasjon")),
                            text: entry.path.clone(),
                        });
                    }
                }
            }
            for (trace_index, trace) in panel.scope.traces.iter().enumerate() {
                for channel in &trace.channels {
                    if target.path(&channel.path) {
                        uses.push(Use {
                            access: Access::Read,
                            place: Place::Trace {
                                device: id,
                                index: trace_index,
                            },
                            location: format!("{} · Trace {}", device.name, trace.name),
                            text: channel.path.clone(),
                        });
                    }
                }
            }
            for (recipe_index, definition) in panel.recipes.iter().enumerate() {
                for variable in &definition.variables {
                    if target.path(&variable.path) {
                        uses.push(Use {
                            access: Access::ReadWrite,
                            place: Place::Recipes {
                                device: id,
                                index: recipe_index,
                            },
                            location: format!(
                                "{} · {} {}",
                                device.name,
                                tr("Oppskrifter"),
                                definition.name
                            ),
                            text: variable.path.clone(),
                        });
                    }
                }
            }
            if let Some(alarms) = &panel.alarms {
                if let Some(program) = alarms.program_among(&calls) {
                    let program = if program == "@main" { "Main" } else { program };
                    for alarm in &alarms.alarms {
                        let expression =
                            alarm.condition == crate::alarm_config::Condition::Expression;
                        let mut named = alarm_names(target, program, &alarm.variable, expression);
                        named |= !expression && target.named_in(&alarm.limit, Some(program));
                        if named {
                            uses.push(Use {
                                access: Access::Read,
                                place: Place::Alarms { device: id },
                                location: format!("{} · {}", device.name, tr("Alarmer")),
                                text: format!("{} · {}", alarm.name, alarm.variable),
                            });
                        }
                    }
                }
            }
            {
                let built = panel.built_services.borrow();
                for extension in &panel.extensions {
                    let Some(service) = extension
                        .service
                        .as_ref()
                        .or_else(|| built.get(&extension.id))
                    else {
                        continue;
                    };
                    let written: Vec<&String> =
                        service.writes.iter().filter(|p| target.path(p)).collect();
                    let mut found: Vec<(Access, &String)> = service
                        .reads
                        .iter()
                        .filter(|p| target.path(p))
                        .map(|p| {
                            let both = written.iter().any(|w| w.eq_ignore_ascii_case(p));
                            (
                                if both {
                                    Access::ReadWrite
                                } else {
                                    Access::Read
                                },
                                p,
                            )
                        })
                        .collect();
                    for path in &written {
                        if !found.iter().any(|(_, p)| p.eq_ignore_ascii_case(path)) {
                            found.push((Access::Write, path));
                        }
                    }
                    let name = extension.id.rsplit('.').next().unwrap_or(&extension.id);
                    for (access, path) in found {
                        uses.push(Use {
                            access,
                            place: Place::Extension {
                                device: id,
                                id: extension.id.clone(),
                            },
                            location: format!("{} · {name}", device.name),
                            text: path.clone(),
                        });
                    }
                }
            }
            if let Some(sources) = &panel.data_sources {
                if let Some(instance) = sources.instance(&calls) {
                    let setup = sources.draft(&instance);
                    let location = format!("{} · {}", device.name, tr("Datakilder"));
                    let mut add = |access: Access, path: &str, text: String| {
                        if target.path(path) {
                            uses.push(Use {
                                access,
                                place: Place::DataSources { device: id },
                                location: location.clone(),
                                text,
                            });
                        }
                    };
                    for source in &setup.http {
                        // Variables in the address are read at each fetch.
                        if let Ok(template) = plc_runtime_client::url_template::parse(&source.url) {
                            for path in template.variables() {
                                add(Access::Read, path, format!("{} ← {{{path}}}", source.name));
                            }
                        }
                        for value in &source.values {
                            add(
                                Access::Write,
                                &value.path,
                                format!("{} → {}", source.name, value.path),
                            );
                        }
                    }
                    for broker in &setup.mqtt {
                        for topic in &broker.topics {
                            for value in &topic.values {
                                add(
                                    Access::Write,
                                    &value.path,
                                    format!("{} → {}", topic.filter, value.path),
                                );
                            }
                        }
                        for publish in &broker.publish {
                            add(
                                Access::Read,
                                &publish.path,
                                format!("{} → {}", publish.path, publish.topic),
                            );
                        }
                    }
                }
            }
        }
        uses
    }

    /// Opens the cross reference for `name` as seen from `pou` (None: no POU, for example the menu).
    pub(crate) fn begin_cross_reference(&mut self, name: &str, pou: Option<&str>) {
        let name = name.trim().to_owned();
        let owners = self.cross_reference_owners(&name);
        let from_pou = pou.and_then(|pou| {
            owners
                .iter()
                .find(|o| o.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(pou)))
                .cloned()
        });
        let owner = from_pou
            .or_else(|| owners.iter().find(|o| o.is_none()).cloned())
            .or_else(|| owners.first().cloned())
            .flatten()
            .or_else(|| pou.map(str::to_owned).filter(|_| owners.is_empty()));
        let view = &mut self.cross_reference;
        view.open = true;
        view.name = name;
        view.owners = owners;
        view.owner = owner;
        self.refresh_cross_reference();
    }

    pub(crate) fn refresh_cross_reference(&mut self) {
        let owner = self.cross_reference.owner.clone();
        let instances = owner
            .as_deref()
            .map(|o| self.instances_of(o))
            .unwrap_or_default();
        let target = Target {
            name: self.cross_reference.name.clone(),
            owner,
            instances,
        };
        self.cross_reference.uses = if target.name.is_empty() {
            Vec::new()
        } else {
            self.cross_reference_uses(&target)
        };
    }

    /// The requests from the ST editors' context menus.
    pub(crate) fn cross_reference_requests(&mut self) {
        let main_pou = crate::task::program_name(&self.source);
        if let Some(name) = self.editor.cross_reference_request.take() {
            self.begin_cross_reference(&name, main_pou.as_deref());
            return;
        }
        let mut chosen = None;
        for object in &mut self.objects {
            if let Some(name) = object.editor.cross_reference_request.take() {
                let pou = if object.kind.is_member() {
                    object.parent.clone()
                } else {
                    Some(object.name.clone())
                };
                chosen = Some((name, pou));
            }
        }
        if let Some((name, pou)) = chosen {
            self.begin_cross_reference(&name, pou.as_deref());
        }
    }

    pub(crate) fn reveal_cross_reference(&mut self, ctx: &egui::Context, place: &Place) {
        match place.clone() {
            Place::Main { owner, range } => {
                self.select_device(owner);
                self.editor.reveal(range);
                self.open(Tab::Main);
            }
            Place::Object {
                index,
                declarations,
                range,
            } => {
                let Some(object) = self.objects.get_mut(index) else {
                    return;
                };
                let owner = object.owner;
                object.editor.reveal(range);
                if declarations {
                    object.open_declarations();
                }
                self.select_device(owner);
                self.open(Tab::Object(index));
            }
            Place::Execute {
                index,
                network,
                block,
                range,
            } => {
                let Some(object) = self.objects.get_mut(index) else {
                    return;
                };
                let owner = object.owner;
                if object.fbd.reveal_execute(network, block, range) {
                    self.select_device(owner);
                    self.open(Tab::Object(index));
                }
            }
            Place::Fbd {
                index,
                network,
                block,
            } => {
                let Some(object) = self.objects.get_mut(index) else {
                    return;
                };
                let owner = object.owner;
                object.fbd.reveal_block(network, block);
                self.select_device(owner);
                self.open(Tab::Object(index));
            }
            Place::Ld { index, network } => {
                let Some(object) = self.objects.get(index) else {
                    return;
                };
                let owner = object.owner;
                let editor = object.ladder_editor_id();
                ctx.data_mut(|data| {
                    data.insert_temp(
                        editor.with("ladder-selection"),
                        (network, 0usize, None::<usize>),
                    );
                    data.insert_temp(editor.with("ladder-scroll"), network);
                });
                self.select_device(owner);
                self.open(Tab::Object(index));
            }
            Place::Sfc { index } => {
                let Some(object) = self.objects.get(index) else {
                    return;
                };
                let owner = object.owner;
                self.select_device(owner);
                self.open(Tab::Object(index));
            }
            Place::Visualization { index } => self.open(Tab::Visu(index)),
            Place::Alarms { device } => {
                self.select_device(Some(device));
                self.open(Tab::Alarms);
            }
            Place::Recipes { device, index } => {
                self.select_device(Some(device));
                self.open(Tab::Recipes(index));
            }
            Place::DataSources { device } => {
                self.select_device(Some(device));
                self.open(Tab::DataSources);
            }
            Place::Symbols { device } => {
                self.select_device(Some(device));
                self.open(Tab::Symbols);
            }
            Place::Trace { device, index } => self.open_trace(device, index),
            Place::Extension { device, id } => {
                self.select_device(Some(device));
                self.open_extension(device, &id);
            }
        }
    }

    pub(crate) fn cross_reference_window(&mut self, ctx: &egui::Context) {
        if !self.cross_reference.open {
            return;
        }
        let tr = crate::i18n::tr;
        let mut open = true;
        let mut refresh = false;
        let mut chosen = None;
        egui::Window::new(tr("Kryssreferanse"))
            .id(egui::Id::unique("cross-reference"))
            .open(&mut open)
            .default_size([760.0, 460.0])
            .resizable(true)
            .show(ctx, |ui| {
                let view = &mut self.cross_reference;
                ui.horizontal(|ui| {
                    ui.label(tr("Variabel"));
                    let response = ui.add(crate::theme::field(&mut view.name).desired_width(232.0));
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        refresh = true;
                    }
                    if ui.button(tr("Søk")).clicked() {
                        refresh = true;
                    }
                    if view.owners.len() > 1 {
                        let shown = |owner: &Option<String>| match owner {
                            Some(pou) => pou.clone(),
                            None => tr("Global").to_owned(),
                        };
                        egui::ComboBox::from_id_salt("cross-reference-owner")
                            .selected_text(shown(&view.owner))
                            .show_ui(ui, |ui| {
                                for owner in view.owners.clone() {
                                    let text = shown(&owner);
                                    if ui.selectable_value(&mut view.owner, owner, text).changed() {
                                        refresh = true;
                                    }
                                }
                            });
                    } else if let Some(owner) = &view.owner {
                        ui.weak(crate::i18n::format("i {}", &[owner]));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for access in Access::ALL {
                        let count = view.uses.iter().filter(|u| u.access == access).count();
                        let mut shown = !view.hidden.contains(&access);
                        if ui
                            .checkbox(&mut shown, format!("{} ({count})", access.label()))
                            .changed()
                        {
                            if shown {
                                view.hidden.remove(&access);
                            } else {
                                view.hidden.insert(access);
                            }
                        }
                    }
                    ui.add(
                        crate::theme::field(&mut view.filter)
                            .hint_text(crate::theme::hint(tr("Filtrer …")))
                            .desired_width(172.0),
                    );
                });
                ui.separator();
                let filter = view.filter.to_lowercase();
                let rows: Vec<&Use> = view
                    .uses
                    .iter()
                    .filter(|u| {
                        Access::ALL
                            .iter()
                            .any(|a| !view.hidden.contains(a) && a.shows(u.access))
                    })
                    .filter(|u| {
                        filter.is_empty()
                            || u.text.to_lowercase().contains(&filter)
                            || u.location.to_lowercase().contains(&filter)
                    })
                    .collect();
                if view.uses.is_empty() {
                    ui.weak(if view.name.trim().is_empty() {
                        tr("Skriv navnet på en variabel.")
                    } else {
                        tr("Ingen bruk funnet i prosjektet.")
                    });
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("cross-reference-rows")
                            .striped(true)
                            .num_columns(3)
                            .show(ui, |ui| {
                                for found in rows {
                                    ui.label(found.access.label());
                                    if ui
                                        .link(&found.location)
                                        .on_hover_text(tr("Åpne stedet"))
                                        .clicked()
                                    {
                                        chosen = Some(found.place.clone());
                                    }
                                    ui.monospace(&found.text);
                                    ui.end_row();
                                }
                            });
                    });
            });
        if refresh {
            let name = self.cross_reference.name.clone();
            let owners = self.cross_reference_owners(&name);
            if !owners.contains(&self.cross_reference.owner) {
                self.cross_reference.owner = owners
                    .iter()
                    .find(|o| o.is_none())
                    .or(owners.first())
                    .cloned()
                    .flatten();
            }
            self.cross_reference.owners = owners;
            self.refresh_cross_reference();
        }
        if let Some(place) = chosen {
            self.reveal_cross_reference(ctx, &place);
        }
        self.cross_reference.open = open;
    }
}

/// Whether an alarm's variable or expression names the variable from inside `program`.
fn alarm_names(target: &Target, program: &str, variable: &str, expression: bool) -> bool {
    if expression {
        target.bare_in(Some(program)) && !xref::st_uses(variable, &target.name, true).is_empty()
    } else {
        target.named_in(variable, Some(program))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A global variable is found in every POU that does not have one of its own by the same
    /// name; a program's own variable only in that program; a click opens the line.
    #[test]
    fn the_whole_project_is_searched_and_a_click_opens_the_place() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    Count : INT;\nEND_VAR\nCount := Count + 1;\nIF Speed > 2.0 THEN Count := 0; END_IF\nEND_PROGRAM\n".into();
        let mut gvl = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "",
        );
        gvl.source = "VAR_GLOBAL\n    Speed : REAL;\nEND_VAR\n".into();
        studio.objects.push(gvl);
        let mut motor = objects::Object::new(
            None,
            "Motor".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        );
        motor.source = "FUNCTION_BLOCK Motor\nVAR\n    Speed : REAL;\nEND_VAR\nSpeed := 1.0;\nEND_FUNCTION_BLOCK\n".into();
        studio.objects.push(motor);
        let mut user = objects::Object::new(
            None,
            "Pump".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        );
        user.source = "FUNCTION_BLOCK Pump\nVAR_EXTERNAL\n    Speed : REAL;\nEND_VAR\nSpeed := 3.0;\nEND_FUNCTION_BLOCK\n".into();
        studio.objects.push(user);

        assert_eq!(
            studio.cross_reference_owners("speed"),
            vec![None, Some("Motor".into())]
        );
        studio.begin_cross_reference("Speed", Some("Main"));
        let view = &studio.cross_reference;
        assert_eq!(view.owner, None);
        let seen: Vec<(Access, String)> = view
            .uses
            .iter()
            .map(|u| (u.access, u.location.clone()))
            .collect();
        assert_eq!(
            seen,
            vec![
                (Access::Read, "Local project / Main · line 6".to_owned()),
                (
                    Access::Declaration,
                    "Local project / Globals · line 2".to_owned()
                ),
                // VAR_EXTERNAL declares the global in the function block.
                (
                    Access::Declaration,
                    "Local project / Pump · line 3".to_owned()
                ),
                (Access::Write, "Local project / Pump · line 5".to_owned()),
            ]
        );
        // The function block's own Speed is another variable.
        studio.cross_reference.owner = Some("Motor".into());
        studio.refresh_cross_reference();
        let accesses: Vec<Access> = studio
            .cross_reference
            .uses
            .iter()
            .map(|u| u.access)
            .collect();
        assert_eq!(accesses, vec![Access::Declaration, Access::Write]);

        // From Main, a program variable.
        studio.begin_cross_reference("count", Some("Main"));
        let accesses: Vec<Access> = studio
            .cross_reference
            .uses
            .iter()
            .map(|u| u.access)
            .collect();
        assert_eq!(
            accesses,
            vec![
                Access::Declaration,
                Access::Write,
                Access::Read,
                Access::Write
            ]
        );
        let ctx = egui::Context::default();
        let place = studio.cross_reference.uses[1].place.clone();
        studio.reveal_cross_reference(&ctx, &place);
        assert_eq!(studio.active, Tab::Main);
        let pump = studio.cross_reference_uses(&Target {
            name: "Speed".into(),
            owner: None,
            instances: Vec::new(),
        })[3]
            .place
            .clone();
        studio.reveal_cross_reference(&ctx, &pump);
        assert_eq!(studio.active, Tab::Object(2));
    }
}
