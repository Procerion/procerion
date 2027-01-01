//! Swap the active Main document without sharing source or editor history.
use super::*;
/// The smallest program.
const SKELETON: &str = "PROGRAM Main\nVAR\n\nEND_VAR\n\nEND_PROGRAM\n";
/// Something that moves, so the values are seen to change.
const EXAMPLE: &str = "PROGRAM Main
VAR
    Lamp : BOOL;      (* on and off every half second *)
    Blinks : DINT;    (* how many times it has been on *)
    Timer : TON;
END_VAR

Timer(IN := NOT Timer.Q, PT := T#500ms);
IF Timer.Q THEN
    Lamp := NOT Lamp;
    IF Lamp THEN
        Blinks := Blinks + 1;
    END_IF;
END_IF;
END_PROGRAM
";

impl Studio {
    pub(super) fn main_editor_ui(&mut self, ui: &mut egui::Ui) {
        ui.push_id(("main-document", self.main_epoch, self.main_owner), |ui| {
            self.editor.show(ui, &mut self.source, self.dialect);
        });
    }
    /// What an empty Main says: two ways to begin, and what comes next. It stands over the empty
    /// editor, which can be written in all the same.
    pub(super) fn first_program_ui(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        use crate::i18n::tr;
        let width = (area.width() - 40.).min(480.);
        if width < 260. || area.height() < 260. {
            return;
        }
        let place = egui::Rect::from_min_size(
            egui::pos2(
                area.center().x - width / 2.,
                area.top() + (area.height() * 0.2).clamp(56., 110.),
            ),
            egui::vec2(width, area.height() * 0.7),
        );
        let mut text = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
            // A click on the text goes to the editor below it.
            ui.style_mut().interaction.selectable_labels = false;
            crate::runtime::card(ui, tr("Write the first program"), |ui| {
                crate::theme::note(ui, tr("Main runs again and again, as often as its task says. Write in the editor, or begin with one of these:"));
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    if crate::page::primary(ui, true, tr("Example: a blinking lamp")).clicked() {
                        text = Some(EXAMPLE);
                    }
                    if ui.button(tr("Empty program")).clicked() {
                        text = Some(SKELETON);
                    }
                });
                ui.add_space(6.);
                for (number, step) in [
                    "Press Simulate: the program runs on this PC, without a PLC.",
                    "See the values beside the variables, and drag them to Watch or the scope.",
                    "With a PLC: set its address under Connection, and press Build and upload.",
                ]
                .into_iter()
                .enumerate()
                {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{}", number + 1)).strong().color(crate::theme::accent()));
                        ui.add(egui::Label::new(tr(step)).wrap());
                    });
                }
            });
        });
        if let Some(text) = text {
            self.source = text.to_owned();
        }
    }
    pub(super) fn main_source(&self, owner: Option<u64>) -> &str {
        if owner == self.main_owner {
            return &self.source;
        }
        match owner {
            None => &self.local_main,
            Some(id) => self
                .instances
                .iter()
                .find(|device| device.id == id)
                .map_or("", |device| device.main.as_str()),
        }
    }
    pub(super) fn select_device(&mut self, owner: Option<u64>) {
        if owner.is_some_and(|id| !self.instances.iter().any(|device| device.id == id)) {
            return;
        }
        if self.main_owner != owner {
            let old_source = std::mem::take(&mut self.source);
            let old_editor = std::mem::take(&mut self.editor);
            if let Some(id) = self.main_owner {
                if let Some(device) = self.instances.iter_mut().find(|device| device.id == id) {
                    device.main = old_source;
                    device.main_editor = old_editor;
                }
            } else {
                self.local_main = old_source;
                self.local_main_editor = old_editor;
            }
            if let Some(id) = owner {
                let device = self
                    .instances
                    .iter_mut()
                    .find(|device| device.id == id)
                    .unwrap();
                self.source = std::mem::take(&mut device.main);
                self.editor = std::mem::take(&mut device.main_editor);
            } else {
                self.source = std::mem::take(&mut self.local_main);
                self.editor = std::mem::take(&mut self.local_main_editor);
            }
            self.main_owner = owner;
            self.semantic_entry = None;
            self.semantic_info = None;
        }
        self.active_device = owner;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_first_plc_takes_over_the_program_that_was_written_before_it() {
        let mut studio = Studio::new();
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.runtime/package.toml"
        ))
        .unwrap();
        let entry = RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio.runtime.task.interval_ms = 20;
        studio.objects.push(objects::Object::new(
            None,
            "FB_A".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        ));
        let mut add = |name: &str| {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: name.into(),
                    entry: entry.clone(),
                })
                .unwrap()
        };
        add("PLC_A");
        add("PLC_B");
        let (a, b) = (studio.instances[0].id, studio.instances[1].id);
        assert_eq!(studio.main_source(Some(a)), "PROGRAM Main\nEND_PROGRAM\n");
        assert_eq!(studio.instances[0].runtime.task.interval_ms, 20);
        assert_eq!(studio.objects[0].owner, Some(a));
        assert!(
            studio.main_source(None).is_empty(),
            "nothing is left where it is never built"
        );
        assert!(
            studio.main_source(Some(b)).is_empty(),
            "the next PLC has its own program"
        );
    }
    fn fixture() -> Studio {
        let mut studio = Studio::new();
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        let entry = RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        for name in ["PLC_A", "PLC_B"] {
            studio
                .add_instance(add_device::DeviceSelection {
                    name: name.into(),
                    entry: entry.clone(),
                })
                .unwrap();
            studio.source = format!("PROGRAM {name} END_PROGRAM");
        }
        studio
    }
    fn frame(studio: &mut Studio, ctx: &egui::Context, key: Option<egui::Modifiers>) {
        let events = key
            .map(|modifiers| egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            })
            .into_iter()
            .collect();
        let _ = procerion_ui::preview::run(
            ctx,
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.push_id(
                        ("main-document", studio.main_epoch, studio.main_owner),
                        |ui| {
                            ui.memory_mut(|memory| {
                                memory.request_focus(ui.make_persistent_id("st-source"))
                            });
                        },
                    );
                    studio.main_editor_ui(ui);
                });
            },
        );
    }
    #[test]
    fn real_editor_undo_and_redo_remain_with_each_device_document() {
        let mut studio = fixture();
        let ctx = egui::Context::default();
        for (id, name) in [(1, "PLC_A"), (2, "PLC_B")] {
            studio.select_device(Some(id));
            frame(&mut studio, &ctx, None);
            let old = studio.source.clone();
            studio
                .editor
                .apply_rename(old, format!("PROGRAM {name}_Edited END_PROGRAM"), 0..0);
            frame(&mut studio, &ctx, None);
            assert!(studio.source.contains("_Edited"));
        }
        studio.select_device(Some(1));
        frame(&mut studio, &ctx, Some(egui::Modifiers::COMMAND));
        assert_eq!(studio.source, "PROGRAM PLC_A END_PROGRAM");
        assert_eq!(
            studio.main_source(Some(2)),
            "PROGRAM PLC_B_Edited END_PROGRAM"
        );
        frame(
            &mut studio,
            &ctx,
            Some(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT),
        );
        assert_eq!(studio.source, "PROGRAM PLC_A_Edited END_PROGRAM");
        studio.select_device(Some(2));
        frame(&mut studio, &ctx, Some(egui::Modifiers::COMMAND));
        assert_eq!(studio.source, "PROGRAM PLC_B END_PROGRAM");
        assert_eq!(
            studio.main_source(Some(1)),
            "PROGRAM PLC_A_Edited END_PROGRAM"
        );
    }
    #[test]
    fn new_project_has_no_undo_history_from_previous_main() {
        let mut studio = fixture();
        let ctx = egui::Context::default();
        studio.select_device(None);
        frame(&mut studio, &ctx, None);
        let old = studio.source.clone();
        studio
            .editor
            .apply_rename(old, "PROGRAM PreviousEdited END_PROGRAM".into(), 0..0);
        frame(&mut studio, &ctx, None);
        let epoch = studio.main_epoch;
        studio.pending_new = true;
        studio.finish_project_change();
        assert_ne!(studio.main_epoch, epoch);
        studio.source = "PROGRAM NewProject END_PROGRAM".into();
        frame(&mut studio, &ctx, None);
        frame(&mut studio, &ctx, Some(egui::Modifiers::COMMAND));
        assert_eq!(studio.source, "PROGRAM NewProject END_PROGRAM");
        assert!(studio.instances.is_empty());
    }

    #[test]
    fn opening_and_closing_owned_tabs_switches_main_document_with_owner() {
        let mut studio = fixture();
        studio.objects.push(objects::Object::new(
            Some(1),
            "ProgramA".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        ));
        studio.open(Tab::Object(0));
        assert_eq!(studio.active_device, Some(1));
        assert_eq!(studio.source, "PROGRAM PLC_A END_PROGRAM");
        studio.select_device(Some(2));
        studio.open(Tab::Main);
        studio.close(Tab::Main);
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.active_device, Some(1));
        assert_eq!(studio.source, "PROGRAM PLC_A END_PROGRAM");
    }
}
