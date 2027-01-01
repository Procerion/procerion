//! Saved setup comparison with explicit, bounded task-field details.
use eframe::egui;
use std::collections::BTreeMap;
use toml::Value;

#[derive(Debug)]
pub(super) struct Change {
    pub(super) scope: String,
    pub(super) section: String,
    pub(super) status: &'static str,
    pub(super) details: Option<Result<Vec<FieldChange>, String>>,
}
#[derive(Debug)]
pub(super) struct FieldChange {
    pub(super) field: String,
    pub(super) before: Option<String>,
    pub(super) after: Option<String>,
}
fn task_fields(value: Option<&Value>) -> Result<BTreeMap<String, String>, String> {
    let mut fields = BTreeMap::new();
    let Some(value) = value else {
        return Ok(fields);
    };
    let table = value
        .as_table()
        .ok_or("Task details require a saved task table.")?;
    if table
        .keys()
        .any(|key| !["interval_ms", "name", "instance", "program", "calls"].contains(&key.as_str()))
    {
        return Err(
            "This task contains unsupported fields. Open Raw file for the complete change.".into(),
        );
    }
    for key in ["interval_ms", "name", "instance", "program"] {
        if let Some(value) = table.get(key) {
            let text = if key == "interval_ms" {
                format!("{} ms", value.as_integer().ok_or("Invalid task interval.")?)
            } else {
                value.as_str().ok_or("Invalid task text field.")?.to_owned()
            };
            fields.insert(key.into(), text);
        }
    }
    if let Some(value) = table.get("calls") {
        let calls = value.as_array().ok_or("Invalid task call list.")?;
        if calls.len() > 256 {
            return Err("Task details are limited to 256 ordered calls.".into());
        }
        for (index, call) in calls.iter().enumerate() {
            let table = call.as_table().ok_or("Invalid task call.")?;
            if table
                .keys()
                .any(|key| !["program", "instance"].contains(&key.as_str()))
            {
                return Err("Unsupported task call fields. Open Raw file.".into());
            }
            for key in ["program", "instance"] {
                let text = table
                    .get(key)
                    .and_then(Value::as_str)
                    .ok_or("Missing task call field.")?;
                fields.insert(format!("calls[{}].{key}", index + 1), text.to_owned());
            }
        }
    }
    Ok(fields)
}
fn task_details(before: Option<&Value>, after: Option<&Value>) -> Result<Vec<FieldChange>, String> {
    let mut before = task_fields(before)?;
    let mut changes = Vec::new();
    for (field, value) in task_fields(after)? {
        let old = before.remove(&field);
        if old.as_ref() != Some(&value) {
            changes.push(FieldChange {
                field,
                before: old,
                after: Some(value),
            });
        }
    }
    changes.extend(before.into_iter().map(|(field, value)| FieldChange {
        field,
        before: Some(value),
        after: None,
    }));
    changes.sort_by(|a, b| a.field.cmp(&b.field));
    Ok(changes)
}
fn scalar_fields(
    value: Option<&Value>,
    allowed: &[&str],
) -> Result<BTreeMap<String, String>, String> {
    let mut fields = BTreeMap::new();
    let Some(value) = value else {
        return Ok(fields);
    };
    let table = value
        .as_table()
        .ok_or("Field details require a saved table.")?;
    if table.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("Unsupported fields. Open Raw file for the complete change.".into());
    }
    for (key, value) in table {
        fields.insert(
            key.clone(),
            value
                .as_str()
                .ok_or("Unsupported field type. Open Raw file.")?
                .to_owned(),
        );
    }
    Ok(fields)
}
fn remote_io_fields(value: Option<&Value>) -> Result<BTreeMap<String, String>, String> {
    fn flatten(
        fields: &mut BTreeMap<String, String>,
        path: &str,
        value: Value,
    ) -> Result<(), String> {
        match value {
            Value::Table(table) => {
                for (key, value) in table {
                    flatten(fields, &format!("{path}.{key}"), value)?;
                }
            }
            Value::Array(_) => return Err("Unexpected I/O detail array.".into()),
            value => {
                if fields.len() >= 16384 {
                    return Err("Remote I/O details are limited to 16,384 fields per version. Open Raw file for the complete change.".into());
                }
                let text = match value {
                    Value::String(text) => text,
                    other => other.to_string(),
                };
                fields.insert(path.into(), text);
            }
        }
        Ok(())
    }
    let mut fields = BTreeMap::new();
    let Some(value) = value else {
        return Ok(fields);
    };
    let couplers: Vec<crate::io_topology::Coupler> = value
        .clone()
        .try_into()
        .map_err(|_| "Unsupported saved remote-I/O format. Open Raw file.")?;
    crate::io_topology::validate(&couplers)
        .map_err(|_| "Invalid or ambiguous remote-I/O identity/configuration. Open Raw file.")?;
    for coupler in couplers {
        let prefix = format!("coupler[{}]", coupler.id);
        let mut node =
            Value::try_from(&coupler).map_err(|_| "Could not read remote-I/O fields.")?;
        node.as_table_mut().unwrap().remove("modules");
        flatten(&mut fields, &prefix, node)?;
        for module in &coupler.modules {
            let prefix = format!("{prefix}.slot[{}]", module.slot);
            let mut node = Value::try_from(module).map_err(|_| "Could not read module fields.")?;
            node.as_table_mut().unwrap().remove("channels");
            flatten(&mut fields, &prefix, node)?;
            for channel in &module.channels {
                flatten(
                    &mut fields,
                    &format!("{prefix}.channel[{}]", channel.id),
                    Value::try_from(channel).map_err(|_| "Could not read channel fields.")?,
                )?;
            }
        }
    }
    Ok(fields)
}
fn section_details(
    section: &str,
    before: Option<&Value>,
    after: Option<&Value>,
) -> Option<Result<Vec<FieldChange>, String>> {
    let allowed: &[&str] = match section {
        "Tasks" => return Some(task_details(before, after)),
        "Controller settings" => &["name", "package", "model"],
        "Remote I/O topology and mapping" => &[],
        "Library lock" => &[
            "id",
            "version",
            "namespace",
            "license",
            "package_sha256",
            "source_sha256",
        ],
        _ => return None,
    };
    Some((|| {
        let fields = |value| {
            if section == "Remote I/O topology and mapping" {
                remote_io_fields(value)
            } else {
                scalar_fields(value, allowed)
            }
        };
        let mut before = fields(before)?;
        let mut changes = Vec::new();
        for (field, value) in fields(after)? {
            let old = before.remove(&field);
            if old.as_ref() != Some(&value) {
                changes.push(FieldChange {
                    field,
                    before: old,
                    after: Some(value),
                });
            }
        }
        changes.extend(before.into_iter().map(|(field, value)| FieldChange {
            field,
            before: Some(value),
            after: None,
        }));
        changes.sort_by(|a, b| a.field.cmp(&b.field));
        Ok(changes)
    })())
}
type Sections = BTreeMap<(String, String), (String, Value)>;
fn extract(text: Option<&str>) -> Result<Sections, String> {
    let Some(text) = text else {
        return Ok(BTreeMap::new());
    };
    if text.len() > 16 * 1024 * 1024 {
        return Err("Setup comparison is limited to 16 MiB per version.".into());
    }
    let value: Value = toml::from_str(text).map_err(|_| "Could not read saved project setup.")?;
    if !matches!(
        value.get("schema_version").and_then(Value::as_integer),
        Some(v) if (1..=i64::from(plc_studio::visu_project::PROJECT_SCHEMA)).contains(&v)
    ) {
        return Err("Unsupported project schema for setup comparison.".into());
    }
    let mut sections = BTreeMap::new();
    let mut insert =
        |key: String, scope: &str, name: &str, value: Option<&Value>| -> Result<(), String> {
            if scope.chars().count() > 512 {
                return Err("Setup names exceed the display limit.".into());
            }
            if let Some(value) = value {
                if sections
                    .insert((key, name.into()), (scope.into(), value.clone()))
                    .is_some()
                {
                    return Err("Ambiguous duplicate setup identity.".into());
                }
            }
            Ok(())
        };
    for (field, name) in [
        ("information", "Project information"),
        ("dialect", "Language profile"),
        ("task", "Tasks"),
        ("connection", "Connection"),
    ] {
        insert("project".into(), "Project", name, value.get(field))?;
    }
    for field in ["devices", "objects"] {
        if value.get(field).is_some_and(|value| !value.is_array()) {
            return Err("Invalid project setup collection.".into());
        }
    }
    let devices = value.get("devices").and_then(Value::as_array);
    let objects = value.get("objects").and_then(Value::as_array);
    if devices.map_or(0, Vec::len) + objects.map_or(0, Vec::len) > 2048 {
        return Err("Setup comparison supports up to 2048 controllers and objects.".into());
    }
    let mut owners = BTreeMap::new();
    for device in devices.into_iter().flatten() {
        let id = device
            .get("id")
            .and_then(Value::as_integer)
            .filter(|id| *id > 0)
            .ok_or("Invalid controller identity.")?;
        let name = device
            .get("name")
            .and_then(Value::as_str)
            .ok_or("Missing controller name.")?;
        if owners.insert(id, name).is_some() {
            return Err("Duplicate controller identity.".into());
        }
        let key = format!("controller:{id}");
        let identity: toml::map::Map<String, Value> = ["name", "package", "model"]
            .into_iter()
            .filter_map(|field| device.get(field).map(|value| (field.into(), value.clone())))
            .collect();
        insert(
            key.clone(),
            name,
            "Controller settings",
            Some(&Value::Table(identity)),
        )?;
        for (field, label) in [
            ("task", "Tasks"),
            ("connection", "Connection"),
            ("remote_io", "Remote I/O topology and mapping"),
            ("runtime_io", "Runtime I/O"),
            ("price_profile", "Price profile"),
        ] {
            insert(key.clone(), name, label, device.get(field))?;
        }
    }
    let mut identities = std::collections::BTreeSet::new();
    for object in objects.into_iter().flatten() {
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .ok_or("Missing object name.")?;
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .ok_or("Missing object kind.")?;
        let owner = object.get("owner").and_then(Value::as_integer);
        let scope = match owner {
            Some(id) => *owners
                .get(&id)
                .ok_or("Object refers to a missing controller.")?,
            None => "Project",
        };
        let key = format!("object:{owner:?}:{kind}:{}", name.to_ascii_lowercase());
        if !identities.insert(key.clone()) {
            return Err("Duplicate object identity.".into());
        }
        insert(
            key,
            &format!("{scope} · {name}"),
            "Library lock",
            object.get("library"),
        )?;
    }
    Ok(sections)
}
pub(super) fn compare(before: Option<&str>, after: Option<&str>) -> Result<Vec<Change>, String> {
    let mut old = extract(before)?;
    let mut changes = Vec::new();
    for (key, (scope, value)) in extract(after)? {
        let previous = old.remove(&key);
        if previous.as_ref().is_some_and(|(_, old)| old == &value) {
            continue;
        }
        let details = section_details(
            &key.1,
            previous.as_ref().map(|(_, value)| value),
            Some(&value),
        );
        changes.push(Change {
            scope,
            details,
            section: key.1,
            status: if previous.is_some() {
                "Changed"
            } else {
                "Added"
            },
        });
    }
    changes.extend(old.into_iter().map(|(key, (scope, value))| Change {
        scope,
        details: section_details(&key.1, Some(&value), None),
        section: key.1,
        status: "Removed",
    }));
    changes.sort_by(|a, b| (&a.scope, &a.section).cmp(&(&b.scope, &b.section)));
    Ok(changes)
}
pub(super) fn review_entries(changes: &[Change]) -> Vec<String> {
    changes
        .iter()
        .map(|change| {
            format!(
                "{} · {:?} · {:?}",
                change.status, change.scope, change.section
            )
        })
        .collect()
}
pub(super) fn section_summary(change: &Change) -> String {
    let mut text = format!(
        "Project setup comparison\nScope: {:?}\nSection: {:?}\nChange: {}\n",
        change.scope, change.section, change.status
    );
    match &change.details {
        Some(Ok(fields)) => {
            text.push_str(&format!("Changed fields: {}\n", fields.len()));
            for field in fields {
                let value = |value: &Option<String>| {
                    value
                        .as_ref()
                        .map(|value| format!("{value:?}"))
                        .unwrap_or_else(|| "(absent)".into())
                };
                text.push_str(&format!(
                    "\nField: {:?}\nBefore: {}\nAfter: {}\n",
                    field.field,
                    value(&field.before),
                    value(&field.after)
                ));
            }
        }
        Some(Err(error)) => text.push_str(&format!(
            "Field analysis failed: {error}\nOpen Raw file for the complete patch.\n"
        )),
        None => text.push_str("Field details unavailable. Open Raw file for the complete patch.\n"),
    }
    text
}
fn field_row(ui: &mut egui::Ui, field: &FieldChange, row: usize) -> bool {
    let mut inspect = false;
    let width = ui.available_width().min(ui.clip_rect().width()).max(1.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 28.), egui::Sense::hover());
    if row % 2 == 1 {
        ui.painter()
            .rect_filled(rect, 0., ui.visuals().faint_bg_color);
    }
    let mut x = rect.left();
    for (column, (value, fraction, color)) in [
        (Some(field.field.as_str()), 0.42, crate::theme::text()),
        (field.before.as_deref(), 0.29, crate::theme::error()),
        (field.after.as_deref(), 0.29, crate::theme::success()),
    ]
    .into_iter()
    .enumerate()
    {
        let cell = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(x + width * fraction, rect.bottom()),
        );
        let display = value
            .map(|value| super::display_line(value).replace(['\r', '\n'], " ↵ "))
            .unwrap_or_else(|| "— (absent)".into());
        ui.painter()
            .with_clip_rect(cell.shrink2(egui::vec2(8., 0.)).intersect(ui.clip_rect()))
            .text(
                egui::pos2(x + 8., rect.center().y),
                egui::Align2::LEFT_CENTER,
                display,
                egui::FontId::proportional(13.),
                color,
            );
        let response = ui
            .interact(
                cell,
                ui.scope_id().with(("setup-field-value", row, column)),
                egui::Sense::click(),
            )
            .on_hover_text(value.unwrap_or("Absent in this version"));
        inspect |= response.double_clicked();
        procerion_ui::menu::context(&response, |ui| {
            if ui.button(crate::i18n::tr("Inspect field…")).clicked() {
                inspect = true;
                procerion_ui::menu::close(ui);
            }
            if ui
                .add_enabled(value.is_some(), egui::Button::new(crate::i18n::tr("Copy full value")))
                .clicked()
            {
                super::copy_comparison(ui.ctx(), value.unwrap().to_owned(), "Value copied");
                procerion_ui::menu::close(ui);
            }
        });
        x = cell.right();
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0_f32, crate::theme::border()),
    );
    inspect
}
fn field_target(matching: &[usize], selected: usize, step: i8) -> Option<usize> {
    let position = matching
        .iter()
        .position(|index| *index == selected)
        .unwrap_or(0);
    let target = if step < 0 {
        position.saturating_sub(1)
    } else if step > 0 {
        (position + 1).min(matching.len().saturating_sub(1))
    } else {
        position
    };
    matching.get(target).copied()
}
fn inspect_field(
    ctx: &egui::Context,
    fields: &[FieldChange],
    query: &mut String,
    selected: &mut usize,
    scope: &str,
    id: egui::Id,
) -> bool {
    let mut open = true;
    let bounds = crate::page::work_area(ctx).shrink(12.);
    let maximum = (bounds.size() - egui::vec2(20., 45.)).max(egui::vec2(160., 120.));
    let size = egui::vec2(780., 460.).min(maximum);
    egui::Window::new(crate::i18n::tr("Setup field comparison"))
        .id(id)
        .open(&mut open)
        .default_pos(bounds.center() - size * 0.5)
        .default_size(size)
        .min_size(egui::vec2(360., 240.).min(maximum))
        .max_size(maximum)
        .constrain_to(bounds)
        .show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.add(egui::Label::new(scope).truncate())
                .on_hover_text(scope);
            ui.horizontal_wrapped(|ui|{
                ui.add(crate::theme::field(query).hint_text(crate::theme::hint(crate::i18n::tr("Find a field or before/after value…"))).desired_width(ui.available_width().min(460.)).char_limit(256));
                if ui.add_enabled(!query.is_empty(),egui::Button::new(crate::i18n::tr("Clear search"))).clicked(){query.clear();}
            });
            let matching=matching_fields(fields,query);
            if let Some(index)=field_target(&matching,*selected,0){*selected=index;}
            let position=matching.iter().position(|index|*index==*selected);
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(position.is_some_and(|pos|pos>0),egui::Button::new(crate::i18n::tr("Previous field"))).clicked(){if let Some(index)=field_target(&matching,*selected,-1){*selected=index;}}
                if ui.add_enabled(position.is_some_and(|pos|pos+1<matching.len()),egui::Button::new(crate::i18n::tr("Next field"))).clicked(){if let Some(index)=field_target(&matching,*selected,1){*selected=index;}}
                let current=matching.iter().position(|index|*index==*selected).map(|pos|pos+1).unwrap_or(0);
                ui.label(crate::i18n::format("Field {} of {} matching changes", &[&current.to_string(), &(matching.len()).to_string()]));
            });
            let Some(field)=fields.get(*selected).filter(|_|!matching.is_empty())else{
                ui.label(crate::i18n::tr("No fields match the active search. Clear the search above to see every changed field."));return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(super::display_line(&field.field)).truncate())
                    .on_hover_text(&field.field);
                if ui.button(crate::i18n::tr("Copy field name")).clicked() {
                    super::copy_comparison(ctx,field.field.clone(),"Field name copied");
                }
            });
            ui.horizontal_wrapped(|ui|{ui.weak(crate::i18n::tr("Read-only captured values. Select text or copy the complete value."));super::show_copy_feedback(ui);});
            let available = (ui.available_height() - 12.).max(80.);
            ui.columns(2, |columns| {
                for (column, (title, value, color)) in columns.iter_mut().zip([
                    ("Before", &field.before, crate::theme::error()),
                    ("After", &field.after, crate::theme::success()),
                ]) {
                    column.horizontal(|ui| {
                        ui.colored_label(color, title);
                        if ui
                            .add_enabled(value.is_some(), egui::Button::new(crate::i18n::tr("Copy value")))
                            .clicked()
                        {
                            super::copy_comparison(ctx,value.as_ref().unwrap().clone(),"Value copied");
                        }
                    });
                    if let Some(value) = value {
                        if value.is_empty() {
                            column.weak("Empty value");
                        }
                        let mut text = value.as_str();
                        egui::ScrollArea::both()
                            .id_salt(id.with((title,*selected)))
                            .auto_shrink([false, false])
                            .max_height((available - 35.).max(60.))
                            .show(column, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut text)
                                        .id(id.with(("value",title,*selected)))
                                        .code_editor()
                                        .desired_width(ui.available_width())
                                        .desired_rows(10),
                                );
                            });
                    } else {
                        column.weak("Absent in this version");
                    }
                }
            });
        });
    open
}
fn matching_fields(fields: &[FieldChange], query: &str) -> Vec<usize> {
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return (0..fields.len()).collect();
    }
    fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            let text = format!(
                "{} {} {}",
                field.field,
                field.before.as_deref().unwrap_or("(absent)"),
                field.after.as_deref().unwrap_or("(absent)")
            )
            .to_lowercase();
            words
                .iter()
                .all(|word| text.contains(word))
                .then_some(index)
        })
        .collect()
}
fn matching_sections(changes: &[Change], query: &str) -> Vec<usize> {
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return (0..changes.len()).collect();
    }
    changes
        .iter()
        .enumerate()
        .filter_map(|(index, change)| {
            let mut text =
                format!("{} {} {}", change.scope, change.section, change.status).to_lowercase();
            if let Some(Ok(fields)) = &change.details {
                for field in fields {
                    text.push(' ');
                    text.push_str(&field.field.to_lowercase());
                }
            }
            words
                .iter()
                .all(|word| text.contains(word))
                .then_some(index)
        })
        .collect()
}
pub(super) fn show(ui: &mut egui::Ui, changes: &[Change]) {
    ui.weak(crate::i18n::tr("Changed project configuration")).on_hover_text(crate::i18n::tr("Select a section to inspect saved task, controller, remote I/O and library fields. Raw file contains the complete patch; ST and diagrams have separate tabs."));
    if changes.is_empty() {
        ui.label(crate::i18n::tr("No saved project setup changes."));
        return;
    }
    let id = super::comparison_id(ui.ctx(), "git-setup-selected-section");
    let mut selected = ui
        .ctx()
        .data_mut(|data| data.get_temp::<usize>(id).unwrap_or(0))
        .min(changes.len() - 1);
    let search_id = id.with("search");
    let mut query = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(search_id).unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::theme::field(&mut query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Find a section, controller or changed field…")))
                .desired_width(ui.available_width().min(500.))
                .char_limit(256),
        );
        if ui
            .add_enabled(!query.is_empty(), egui::Button::new(crate::i18n::tr("Clear search")))
            .clicked()
        {
            query.clear();
        }
    });
    let matching = matching_sections(changes, &query);
    ui.ctx().data_mut(|data| data.insert_temp(search_id, query));
    ui.label(crate::i18n::format("{} of {} changed setup sections", &[&(matching.len()).to_string(), &(changes.len()).to_string()]));
    if matching.is_empty() {
        ui.label(crate::i18n::tr("No matching setup changes. Clear the search to see all sections."));
        return;
    }
    if !matching.contains(&selected) {
        selected = matching[0];
    }
    crate::theme::table_row(
        ui,
        &["Change", "Controller / object", "Section"],
        &[0.16, 0.44, 0.40],
        0,
        false,
        true,
    );
    egui::ScrollArea::vertical()
        .id_salt(super::comparison_id(ui.ctx(), "git-setup-section-list"))
        .max_height(200.)
        .show_rows(ui, 28., matching.len(), |ui, range| {
            for row in range {
                let index = matching[row];
                let change = &changes[index];
                if crate::theme::table_row(
                    ui,
                    &[change.status, &change.scope, &change.section],
                    &[0.16, 0.44, 0.40],
                    row,
                    selected == index,
                    false,
                )
                .clicked()
                {
                    selected = index;
                }
            }
        });
    ui.ctx().data_mut(|data| data.insert_temp(id, selected));
    let change = &changes[selected];
    ui.separator();
    ui.horizontal_wrapped(|ui|{
        ui.strong(format!("{} · {}",change.scope,change.section));
        if ui.button(crate::i18n::tr("Copy section summary")).on_hover_text(crate::i18n::tr("Copy every captured field and complete before/after values. Strings are quoted; line breaks are escaped. Includes fields outside the visible rows.")).clicked(){super::copy_comparison(ui.ctx(),section_summary(change),"Section summary copied");}
    });
    match &change.details {
        Some(Ok(fields)) if !fields.is_empty() => {
            let inspector_id = id.with(("field-inspector", selected));
            let mut inspected = ui
                .ctx()
                .data_mut(|data| data.get_temp::<usize>(inspector_id));
            #[cfg(debug_assertions)]
            if std::env::args().any(|arg| arg == "--preview-setup-field")
                && !ui.ctx().data(|data| {
                    data.get_temp::<bool>(inspector_id.with("preview-started"))
                        .unwrap_or(false)
                })
            {
                inspected = Some(0);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(inspector_id.with("preview-started"), true));
            }
            let field_search_id = id.with(("field-search", selected));
            let mut field_query = ui
                .ctx()
                .data_mut(|data| data.get_temp::<String>(field_search_id).unwrap_or_default());
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    crate::theme::field(&mut field_query)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Find a field or before/after value…")))
                        .desired_width(ui.available_width().min(500.))
                        .char_limit(256),
                );
                if ui
                    .add_enabled(
                        !field_query.is_empty(),
                        egui::Button::new(crate::i18n::tr("Clear field search")),
                    )
                    .clicked()
                {
                    field_query.clear();
                }
            });
            let matching = matching_fields(fields, &field_query);
            ui.ctx()
                .data_mut(|data| data.insert_temp(field_search_id, field_query.clone()));
            ui.weak(crate::i18n::format("{} of {} changed fields · Double-click to inspect; right-click for more.", &[&(matching.len()).to_string(), &(fields.len()).to_string()])).on_hover_text(crate::i18n::tr("I/O paths use coupler ID, slot and channel ID. Task call positions represent execution order. Copy section summary always includes every captured field, regardless of this search."));
            if matching.is_empty() {
                ui.label(crate::i18n::tr("No matching fields. Clear the field search to see every change in this section."));
            } else {
                crate::theme::table_row(
                    ui,
                    &["Field", "Before", "After"],
                    &[0.42, 0.29, 0.29],
                    0,
                    false,
                    true,
                );
                egui::ScrollArea::vertical()
                    .id_salt(super::comparison_id(
                        ui.ctx(),
                        ("git-setup-fields", selected, field_query.clone()),
                    ))
                    .max_height(280.)
                    .show_rows(ui, 28., matching.len(), |ui, range| {
                        for row in range {
                            let index = matching[row];
                            if field_row(ui, &fields[index], index) {
                                inspected = Some(index);
                            }
                        }
                    });
            }
            let query_before_inspection = field_query.clone();
            if let Some(mut index) = inspected {
                if index < fields.len()
                    && inspect_field(
                        ui.ctx(),
                        fields,
                        &mut field_query,
                        &mut index,
                        &format!("{} · {}", change.scope, change.section),
                        inspector_id.with("window"),
                    )
                {
                    inspected = Some(index);
                } else {
                    inspected = None;
                }
            }
            if field_query != query_before_inspection {
                ui.ctx().request_repaint();
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(field_search_id, field_query));
            ui.ctx().data_mut(|data| {
                if let Some(index) = inspected {
                    data.insert_temp(inspector_id, index);
                } else {
                    data.remove_temp::<usize>(inspector_id);
                }
            });
        }
        Some(Ok(_)) => {
            ui.label(crate::i18n::tr("No field value changes in this section; saved structure or ordering may differ. Open Raw file for details."));
        }
        Some(Err(error)) => {
            ui.label(error);
        }
        None => {
            ui.weak(crate::i18n::tr("Field details for this section are not available yet. Open Raw file to inspect its values."));
        }
    }
}
#[cfg(test)]
mod tests {
    #[test] fn cnc_schema_nine_is_supported_by_git_comparison(){assert!(compare(None,Some("schema_version=9\nmain='PROGRAM Main END_PROGRAM'\n")).is_ok());}

    use super::*;
    const PROJECT: &str = "schema_version=8\nmain='code'\n[[devices]]\nid=1\nname='PLC'\npackage='test'\nmodel='virtual'\n[devices.task]\ninterval_ms=100\n";
    #[test]
    fn inspector_uses_current_search_before_selecting_and_rendering_values() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("field-search-sync-test");
        let fields = vec![
            FieldChange {
                field: "first".into(),
                before: None,
                after: Some("First value".into()),
            },
            FieldChange {
                field: "last".into(),
                before: None,
                after: Some("Last Ægir value".into()),
            },
        ];
        let mut selected = 0;
        for (search, expected) in [("ÆGIR", 1), ("missing", 1), ("first", 0)] {
            let mut query = search.to_owned();
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                assert!(inspect_field(
                    ctx,
                    &fields,
                    &mut query,
                    &mut selected,
                    "Test",
                    id
                ));
            });
            assert_eq!(selected, expected);
            assert_eq!(query, search);
        }
        assert_eq!(fields[1].after.as_deref(), Some("Last Ægir value"));
    }
    #[test]
    fn inspector_navigation_follows_filtered_field_identity_and_stops_at_both_ends() {
        let matching = [1, 4, 7];
        assert_eq!(field_target(&matching, 4, 1), Some(7));
        assert_eq!(field_target(&matching, 4, -1), Some(1));
        assert_eq!(field_target(&matching, 1, -1), Some(1));
        assert_eq!(field_target(&matching, 7, 1), Some(7));
        assert_eq!(field_target(&matching, 5, 0), Some(1));
        assert_eq!(field_target(&[], 4, 1), None);
    }
    #[test]
    fn field_inspector_keeps_long_values_read_only_and_stays_on_short_screens() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("setup-field-inspector-test");
        let original = "Ægir\nLong sensor path ".repeat(500);
        let field = FieldChange {
            field: "coupler/slot/channel".repeat(50),
            before: None,
            after: Some(original.clone()),
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.));
        for _ in 0..4 {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let mut selected = 0;
                    assert!(inspect_field(
                        ctx,
                        std::slice::from_ref(&field),
                        &mut String::new(),
                        &mut selected,
                        "Remote I/O",
                        id
                    ));
                },
            );
        }
        assert_eq!(field.after.as_deref(), Some(original.as_str()));
        let rect = egui::AreaState::load(&ctx, id).unwrap().rect();
        assert!(
            screen.contains_rect(rect),
            "Field inspector outside screen: {rect:?}"
        );
    }
    #[test]
    fn field_search_combines_paths_and_both_values_and_preserves_original_indices() {
        let fields = vec![
            FieldChange {
                field: "slot/8/AI1".into(),
                before: Some("CO₂ old".into()),
                after: Some("CO₂ Ægir new".into()),
            },
            FieldChange {
                field: "slot/9/AI1".into(),
                before: None,
                after: Some("".into()),
            },
            FieldChange {
                field: "slot/10/AI1".into(),
                before: Some("".into()),
                after: Some("".into()),
            },
        ];
        assert_eq!(matching_fields(&fields, "slot/8 OLD ÆGIR"), vec![0]);
        assert_eq!(matching_fields(&fields, "absent"), vec![1]);
        assert!(matching_fields(&fields, "slot/9 Ægir").is_empty());
        assert_eq!(matching_fields(&fields, "  "), vec![0, 1, 2]);
    }
    #[test]
    fn copied_setup_summary_keeps_all_fields_full_values_and_absent_distinct_from_empty() {
        let mut fields: Vec<_> = (0..650)
            .map(|index| FieldChange {
                field: format!("channel/{index}"),
                before: None,
                after: Some(String::new()),
            })
            .collect();
        let value = "Ægir\n\"sensor\"\t".repeat(300);
        fields[649].after = Some(value.clone());
        let change = Change {
            scope: "PLC Ægir".into(),
            section: "Remote I/O".into(),
            status: "Changed",
            details: Some(Ok(fields)),
        };
        let text = section_summary(&change);
        assert!(text.contains("Changed fields: 650"));
        assert!(text.contains("Field: \"channel/649\""));
        assert!(text.contains("Before: (absent)\nAfter: \"\""));
        assert!(text.contains(&format!("After: {value:?}")));
        let unavailable = Change {
            details: None,
            ..change
        };
        assert!(section_summary(&unavailable).contains("Field details unavailable"));
    }
    #[test]
    fn setup_search_finds_changed_fields_without_matching_unchanged_values() {
        let after = PROJECT
            .replace("name='PLC'", "name='PLC Ægir'")
            .replace("interval_ms=100", "interval_ms=200");
        let changes = compare(Some(PROJECT), Some(&after)).unwrap();
        let tasks = matching_sections(&changes, "ÆGIR interval_ms");
        assert_eq!(tasks.len(), 1);
        assert_eq!(changes[tasks[0]].section, "Tasks");
        assert!(matching_sections(&changes, "interval_ms missing").is_empty());
        assert!(matching_sections(&changes, "200").is_empty());
        assert_eq!(matching_sections(&changes, "").len(), changes.len());
    }
    #[test]
    fn remote_io_details_match_ids_and_keep_address_zero_and_mapping_changes() {
        use crate::{
            io_mapping::{Channel, DataType, Direction, Target},
            io_topology::{Coupler, Module},
        };
        let mut coupler = Coupler::wago(4);
        let mut channel = Channel::new(1);
        channel.direction = Direction::Output;
        channel.function = 1;
        channel.target = Some(Target {
            source: "Main".into(),
            scope: "Program".into(),
            instance: "MainInstance".into(),
            path: "Lamp".into(),
            datatype: DataType::Bool,
            writable: true,
        });
        coupler.modules.push(Module { submodule: String::new(), parameters: Vec::new(),
            slot: 2,
            model: "750-504".into(),
            version: "1".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel],
        });
        let old = Value::try_from(vec![coupler.clone()]).unwrap();
        assert_eq!(
            remote_io_fields(Some(&old)).unwrap()["coupler[4].slot[2].channel[1].address"],
            "0"
        );
        coupler.modules[0].channels[0].address = 1;
        coupler.modules[0].channels[0].address_confirmed = true;
        coupler.modules[0].channels[0].target.as_mut().unwrap().path = "Motor".into();
        let new = Value::try_from(vec![coupler.clone()]).unwrap();
        let changes = section_details("Remote I/O topology and mapping", Some(&old), Some(&new))
            .unwrap()
            .unwrap();
        assert_eq!(changes.len(), 3);
        assert!(changes
            .iter()
            .any(|field| field.field.ends_with(".target.path")
                && field.before.as_deref() == Some("Lamp")
                && field.after.as_deref() == Some("Motor")));
        let fields = section_details("Remote I/O topology and mapping", Some(&new), None)
            .unwrap()
            .unwrap();
        assert!(fields.iter().all(|field| field.after.is_none()));
        let other = Coupler::wago(7);
        let left = Value::try_from(vec![coupler.clone(), other.clone()]).unwrap();
        let right = Value::try_from(vec![other, coupler.clone()]).unwrap();
        assert!(
            section_details("Remote I/O topology and mapping", Some(&left), Some(&right))
                .unwrap()
                .unwrap()
                .is_empty()
        );
        let duplicate = Value::try_from(vec![coupler.clone(), coupler]).unwrap();
        assert!(remote_io_fields(Some(&duplicate)).is_err());
    }
    #[test]
    fn controller_and_library_fields_report_version_model_and_hash_changes() {
        let old: Value =
            toml::from_str("version='1.0'\npackage_sha256='old'\nid='energy'").unwrap();
        let new: Value =
            toml::from_str("version='2.0'\npackage_sha256='new'\nid='energy'").unwrap();
        let fields = section_details("Library lock", Some(&old), Some(&new))
            .unwrap()
            .unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(
            fields
                .iter()
                .find(|field| field.field == "version")
                .unwrap()
                .after
                .as_deref(),
            Some("2.0")
        );
        assert!(section_details("Library lock", None, Some(&old))
            .unwrap()
            .unwrap()
            .iter()
            .all(|field| field.before.is_none()));
        let old: Value = toml::from_str("model='750-362'\nname='Rack'").unwrap();
        let new: Value = toml::from_str("model='Virtual'\nname='Rack'").unwrap();
        let fields = section_details("Controller settings", Some(&old), Some(&new))
            .unwrap()
            .unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].field, "model");
        let unsupported: Value = toml::from_str("version='1'\ntoken='hidden'").unwrap();
        assert!(section_details("Library lock", None, Some(&unsupported))
            .unwrap()
            .is_err());
        assert!(section_details("Connection", None, Some(&unsupported)).is_none());
    }
    #[test]
    fn task_field_details_keep_units_order_and_missing_values() {
        let before: Value=toml::from_str("interval_ms=100\nname='Cycle'\n[[calls]]\nprogram='A'\ninstance='First'\n[[calls]]\nprogram='B'\ninstance='Second'\n").unwrap();
        let after: Value=toml::from_str("interval_ms=200\nname='Cycle'\n[[calls]]\nprogram='B'\ninstance='Second'\n[[calls]]\nprogram='A'\ninstance='First'\n").unwrap();
        let fields = task_details(Some(&before), Some(&after)).unwrap();
        assert_eq!(fields.len(), 5);
        let interval = fields
            .iter()
            .find(|field| field.field == "interval_ms")
            .unwrap();
        assert_eq!(interval.before.as_deref(), Some("100 ms"));
        assert_eq!(interval.after.as_deref(), Some("200 ms"));
        assert_eq!(
            fields
                .iter()
                .find(|field| field.field == "calls[1].program")
                .unwrap()
                .after
                .as_deref(),
            Some("B")
        );
        assert!(task_details(None, Some(&before))
            .unwrap()
            .iter()
            .all(|field| field.before.is_none()));
        assert!(task_details(Some(&before), None)
            .unwrap()
            .iter()
            .all(|field| field.after.is_none()));
        let long_name = "a".repeat(2100);
        let left: Value = toml::from_str(&format!("name='{long_name}x'")).unwrap();
        let right: Value = toml::from_str(&format!("name='{long_name}y'")).unwrap();
        assert_eq!(task_details(Some(&left), Some(&right)).unwrap().len(), 1);
        let unknown: Value = toml::from_str("password='never render this'").unwrap();
        assert!(task_details(None, Some(&unknown)).is_err());
    }
    #[test]
    fn task_changes_are_separate_from_source_and_controller_order() {
        let changed = compare(Some(PROJECT), Some(&PROJECT.replace("100", "200"))).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].section, "Tasks");
        assert_eq!(changed[0].status, "Changed");
        assert!(compare(
            Some(PROJECT),
            Some(&PROJECT.replace("main='code'", "main='other code'"))
        )
        .unwrap()
        .is_empty());
        let device2 = "\n[[devices]]\nid=2\nname='Other'\npackage='test'\nmodel='virtual'\n";
        let reordered = format!(
            "schema_version=8\nmain='code'\n{device2}{}",
            PROJECT
                .split_once("[[devices]]")
                .map(|(_, rest)| format!("[[devices]]{rest}"))
                .unwrap()
        );
        assert!(
            compare(Some(&(PROJECT.to_owned() + device2)), Some(&reordered))
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn mapping_library_additions_removals_and_validation() {
        let mapping = PROJECT.to_owned() + "\n[[devices.remote_io]]\nname='Rack'\naddress=0\n";
        let changes = compare(Some(PROJECT), Some(&mapping)).unwrap();
        assert_eq!(changes[0].section, "Remote I/O topology and mapping");
        assert_eq!(changes[0].status, "Added");
        assert_eq!(
            compare(Some(&mapping), Some(PROJECT)).unwrap()[0].status,
            "Removed"
        );
        let library=PROJECT.to_owned()+"\n[[objects]]\nowner=1\nname='Energy'\nkind='Program'\n[objects.library]\nversion='1.0'\n";
        assert_eq!(
            compare(Some(PROJECT), Some(&library)).unwrap()[0].section,
            "Library lock"
        );
        assert!(compare(None, Some(&library.replace("owner=1", "owner=99"))).is_err());
        assert!(compare(None, Some("schema_version=99")).is_err());
        assert!(compare(
            None,
            Some(&(PROJECT.to_owned() + "\n[[devices]]\nid=1\nname='Duplicate'"))
        )
        .is_err());
    }
}
