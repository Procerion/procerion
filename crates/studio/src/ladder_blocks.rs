//! Function blocks of the project in Ladder: the box model and its ST are in
//! procerion-codegen; here are the registry update from the project's objects and the
//! box's properties.
pub use procerion_codegen::ladder_blocks::*;
use procerion_codegen::user_fb::Direction;

/// Called every frame with the project's objects: the function blocks of `device` and the
/// project's shared ones, in ST or SFC, are parsed again only when one has changed.
pub fn update(objects: &[crate::objects::Object], device: Option<u64>) {
    let blocks: Vec<(&str, &str)> = objects
        .iter()
        .filter(|o| {
            matches!(
                o.kind,
                crate::objects::Kind::FunctionBlock | crate::objects::Kind::Function
            ) && o.parent.is_none()
                && (o.owner == device || o.owner.is_none())
        })
        .filter_map(|o| match o.language {
            crate::objects::Language::St => Some((o.name.as_str(), o.source.as_str())),
            crate::objects::Language::Sfc if o.kind == crate::objects::Kind::FunctionBlock => {
                Some((o.name.as_str(), o.declarations.as_str()))
            }
            _ => None,
        })
        .collect();
    update_from(&blocks);
}

/// The properties of a network's box. Returns the id of a field being edited.
pub(crate) fn properties(
    ui: &mut egui::Ui,
    block: &mut LdBlock,
    declarations: &str,
) -> Option<egui::Id> {
    let mut editing = None;
    let interface = find(&block.type_name);
    let variables = crate::bindings::variables(declarations)
        .map(crate::bindings::with_members)
        .unwrap_or_default();
    let Some(interface) = interface else {
        ui.colored_label(
            crate::theme::warning(),
            crate::i18n::format(
                "The function block {} is not in the project.",
                &[&block.type_name],
            ),
        );
        return None;
    };
    egui::Grid::new("ladder-block-power").num_columns(2).spacing([10., 6.]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Power in"));
        egui::ComboBox::from_id_salt("ladder-block-in")
            .selected_text(if block.power_in.is_empty() { "EN".to_owned() } else { block.power_in.clone() })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut block.power_in, String::new(), "EN").on_hover_text(crate::i18n::tr("The block runs only while power flows"));
                for pin in interface.bool_inputs() {
                    ui.selectable_value(&mut block.power_in, pin.name.clone(), &pin.name);
                }
            });
        ui.end_row();
        ui.label(crate::i18n::tr("Power out"));
        egui::ComboBox::from_id_salt("ladder-block-out")
            .selected_text(if block.power_out.is_empty() { "ENO".to_owned() } else { block.power_out.clone() })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut block.power_out, String::new(), "ENO").on_hover_text(crate::i18n::tr("The coils get the power the block was called with"));
                for pin in interface.bool_outputs() {
                    ui.selectable_value(&mut block.power_out, pin.name.clone(), &pin.name);
                }
            });
        ui.end_row();
        if interface.is_function() {
            block.instance.clear();
            return;
        }
        ui.label(crate::i18n::tr("Instance"));
        let instances: Vec<String> = variables.iter().filter(|(_, kind)| kind.trim().eq_ignore_ascii_case(&interface.name)).map(|(name, _)| name.clone()).collect();
        egui::ComboBox::from_id_salt("ladder-block-instance")
            .selected_text(if block.instance.is_empty() { crate::i18n::tr("Its own (generated)").to_owned() } else { block.instance.clone() })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut block.instance, String::new(), crate::i18n::tr("Its own (generated)"));
                for name in instances {
                    ui.selectable_value(&mut block.instance, name.clone(), name);
                }
            })
            .response
            .on_hover_text(crate::i18n::tr("A declared instance of the block can also be read elsewhere (in the HMI, in Watch)."));
        ui.end_row();
    });
    let power_in = block.power_in.clone();
    block
        .inputs
        .retain(|pin, _| !pin.eq_ignore_ascii_case(&power_in));
    ui.add_space(4.);
    egui::Grid::new("ladder-block-pins")
        .num_columns(2)
        .spacing([10., 4.])
        .show(ui, |ui| {
            for pin in interface
                .pins
                .iter()
                .filter(|pin| !pin.name.eq_ignore_ascii_case(&block.power_in))
            {
                let output = pin.direction == Direction::Output;
                let map = if output {
                    &mut block.outputs
                } else {
                    &mut block.inputs
                };
                let key = map
                    .keys()
                    .find(|k| k.eq_ignore_ascii_case(&pin.name))
                    .cloned()
                    .unwrap_or_else(|| pin.name.clone());
                let mut value = map.get(&key).cloned().unwrap_or_default();
                let label = if output {
                    format!("{} →", pin.name)
                } else {
                    pin.name.clone()
                };
                ui.label(label).on_hover_text(format!(
                    "{} : {}",
                    pin.direction.keyword(),
                    pin.datatype
                ));
                let hint = if output {
                    crate::i18n::format("variable ({})", &[&pin.datatype])
                } else {
                    pin.datatype.clone()
                };
                let response = ui.add(
                    crate::theme::field(&mut value)
                        .hint_text(crate::theme::hint(hint))
                        .desired_width(182.)
                        .id(ui.scope_id().with(("ladder-block-pin", &pin.name))),
                );
                if response.has_focus() {
                    editing = Some(response.id);
                }
                if response.changed() {
                    if value.trim().is_empty() {
                        map.remove(&key);
                    } else {
                        map.insert(key, value);
                    }
                }
                ui.end_row();
            }
        });
    let stale = stale_pins(block, &interface);
    if !stale.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::format("The block has no pin {}.", &[&stale.join(", ")]),
            );
            if ui.button(crate::i18n::tr("Remove")).clicked() {
                block.forget_pins(&interface);
            }
        });
    }
    if let Err(problem) = block.check(&variables) {
        ui.colored_label(crate::theme::warning(), format!("⚠ {problem}"));
    }
    if interface.inputs().any(|pin| {
        pin.direction == Direction::InOut
            && !block
                .inputs
                .keys()
                .any(|k| k.eq_ignore_ascii_case(&pin.name))
    }) {
        ui.colored_label(
            crate::theme::warning(),
            crate::i18n::tr("VAR_IN_OUT pins need a variable."),
        );
    }
    if interface.is_function() {
        ui.weak(crate::i18n::tr(
            "A function needs a value on every input. OUT is its result, copied after each call.",
        ));
    } else {
        ui.weak(crate::i18n::tr(
            "An empty input keeps the block's own value. Outputs are copied after each call.",
        ));
    }
    editing
}
