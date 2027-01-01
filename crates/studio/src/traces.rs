//! Trace objects in the project tree and their dialogs (Studio 0.999.192): under a Procerion
//! PLC, each trace opens the scope set up as it was saved. The setup itself is
//! [`crate::scope_trace::Trace`], kept in the PLC's scope.
use crate::icons::Icon;
use crate::scope_trace::{check_name, free_name, Trace, MAX_TRACES};
use crate::{Studio, Tab};
use eframe::egui;

/// Open trace dialogs.
#[derive(Default)]
pub struct Dialogs {
    create: Option<Create>,
    rename: Option<(u64, usize, String)>,
    remove: Option<(u64, usize)>,
}

#[cfg(test)]
impl Dialogs {
    /// Opens the question before a trace is deleted.
    pub(crate) fn ask_to_remove(&mut self, device: u64, trace: usize) {
        self.remove = Some((device, trace));
    }
}

struct Create {
    device: u64,
    name: String,
    /// From the scope's setup now; otherwise an empty trace.
    from_scope: bool,
}

/// An empty trace: no channels, the bus cycle task, every run, 100 000 samples.
fn empty(name: &str) -> Trace {
    Trace {
        name: name.into(),
        task: None,
        every: 1,
        buffer: 100_000,
        mode: "time".into(),
        channels: Vec::new(),
        trigger: None,
        view: None,
    }
}

impl Studio {
    fn device_index(&self, device: u64) -> Option<usize> {
        self.instances.iter().position(|d| d.id == device)
    }

    /// Asks for a new trace's name, for PLC `owner` (the menu's «Trace …»).
    pub(super) fn begin_new_trace(&mut self, owner: Option<u64>) {
        let tr = crate::i18n::tr;
        let Some(index) = owner.and_then(|id| self.device_index(id)) else {
            self.project_message =
                tr("A trace belongs to a PLC: add a device with the Procerion runtime first.")
                    .into();
            return;
        };
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            self.project_message = tr("Traces record with the Procerion runtime's scope; this device has another runtime.").into();
            return;
        }
        let scope = &self.instances[index].runtime.scope;
        if scope.traces.len() >= MAX_TRACES {
            self.project_message =
                crate::i18n::format("At most {} traces.", &[&MAX_TRACES.to_string()]);
            return;
        }
        self.trace_dialogs.create = Some(Create {
            device: self.instances[index].id,
            name: free_name(tr("Trace"), &scope.traces),
            from_scope: !scope.channels.is_empty(),
        });
    }

    /// Opens trace `trace` of device `device` in the scope.
    pub(super) fn open_trace(&mut self, device: u64, trace: usize) {
        let Some(index) = self.device_index(device) else {
            return;
        };
        self.select_device(Some(device));
        self.instances[index].runtime.open_trace(trace);
        self.open(Tab::Scope);
    }

    /// The scope with its black box panel open, for the PLC `device` (Studio 0.999.204).
    pub(super) fn open_black_box(&mut self, device: u64) {
        let Some(index) = self.device_index(device) else {
            return;
        };
        self.select_device(Some(device));
        self.instances[index].runtime.scope.show_black_box();
        self.open(Tab::Scope);
    }

    /// The «Black box» row under a Procerion PLC (Studio 0.999.204): it is set up in the scope,
    /// and this row opens the scope there.
    pub(super) fn black_box_tree_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let device = self.instances[index].id;
        let scope = &self.instances[index].runtime.scope;
        let state = match &scope.black_box {
            Some(config) if config.on_alarm => tr("on · at alarms"),
            Some(_) => tr("on"),
            None => tr("off"),
        };
        let selected = self.active == Tab::Scope
            && self.active_device == Some(device)
            && scope.black_box_shown();
        let response = crate::icon_tree_row(ui, Icon::BlackBox, &format!("{} ({state})", tr("Black box")), selected)
            .on_hover_text(tr("A recording that always runs on the PLC and is saved there at a trigger, when the watchdog stops the program, or when asked"));
        if response.clicked() {
            self.open_black_box(device);
        }
    }

    /// The «Traces» node under a Procerion PLC.
    pub(super) fn trace_tree(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let device = self.instances[index].id;
        let count = self.instances[index].runtime.scope.traces.len();
        let title = format!("{} ({count})", tr("Traces"));
        crate::tree_view::branch(
            ui,
            ("traces", device),
            true,
            true,
            crate::tree_view::Row::new(Icon::Trace, &title),
            |ui| {
                for trace in 0..count {
                    let (name, channels, active) = {
                        let scope = &self.instances[index].runtime.scope;
                        (
                            scope.traces[trace].name.clone(),
                            scope.traces[trace].channels.len(),
                            scope.active_trace == Some(trace),
                        )
                    };
                    let selected =
                        active && self.active == Tab::Scope && self.active_device == Some(device);
                    let response = crate::icon_tree_row(ui, Icon::Trace, &name, selected)
                        .on_hover_text(crate::i18n::format(
                            "{} channels · opens the scope set up as saved",
                            &[&channels.to_string()],
                        ));
                    if response.clicked() {
                        self.open_trace(device, trace);
                    }
                    procerion_ui::menu::context(&response, |ui| {
                        if ui.button(tr("Åpne")).clicked() {
                            self.open_trace(device, trace);
                            procerion_ui::menu::close(ui);
                        }
                        if ui.button(tr("Gi nytt navn …")).clicked() {
                            self.trace_dialogs.rename = Some((device, trace, name.clone()));
                            procerion_ui::menu::close(ui);
                        }
                        if ui
                            .add_enabled(count < MAX_TRACES, egui::Button::new(tr("Dupliser")))
                            .clicked()
                        {
                            let scope = &mut self.instances[index].runtime.scope;
                            let mut copy = scope.traces[trace].clone();
                            copy.name = free_name(&format!("{name} {}", tr("kopi")), &scope.traces);
                            scope.traces.insert(trace + 1, copy);
                            if let Some(active) =
                                scope.active_trace.as_mut().filter(|a| **a > trace)
                            {
                                *active += 1;
                            }
                            procerion_ui::menu::close(ui);
                        }
                        ui.separator();
                        if ui.button(tr("Slett …")).clicked() {
                            self.trace_dialogs.remove = Some((device, trace));
                            procerion_ui::menu::close(ui);
                        }
                    });
                }
                ui.add_enabled_ui(count < MAX_TRACES, |ui| {
                    if crate::tree_view::action(ui, tr("New trace…")).clicked() {
                        self.begin_new_trace(Some(device));
                    }
                });
            },
        );
    }

    pub(super) fn trace_dialog_windows(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        if let Some(mut create) = self.trace_dialogs.create.take() {
            let Some(index) = self.device_index(create.device) else {
                return;
            };
            let (mut keep, mut confirmed, mut cancelled) = (true, false, false);
            let check = check_name(
                &create.name,
                &self.instances[index].runtime.scope.traces,
                None,
            );
            let has_channels = !self.instances[index].runtime.scope.channels.is_empty();
            egui::Window::new(tr("Add Trace")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).collapsible(false).resizable(false).open(&mut keep).show(ctx, |ui| {
                ui.label(tr("Navn"));
                let field = ui.add(crate::theme::field(&mut create.name));
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirmed = check.is_ok();
                }
                ui.add_enabled(has_channels, egui::Checkbox::new(&mut create.from_scope, tr("Start from the scope's setup now")));
                ui.weak(tr("A trace keeps what to record (channels, task, samples), the trigger and the view, with the PLC in the project. Open it from the tree; «Save to trace» in the scope writes changes back."));
                if let Err(error) = check {
                    ui.colored_label(crate::theme::warning(), error);
                }
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, check.is_ok(), tr("Add Trace")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        cancelled = true;
                    }
                });
            });
            if confirmed {
                let scope = &mut self.instances[index].runtime.scope;
                let name = create.name.trim().to_owned();
                let added = if create.from_scope && has_channels {
                    scope.new_trace(&name)
                } else {
                    scope.traces.push(empty(&name));
                    Ok(scope.traces.len() - 1)
                };
                match added {
                    Ok(trace) if create.from_scope && has_channels => {
                        let _ = trace;
                        self.select_device(Some(create.device));
                        self.open(Tab::Scope);
                    }
                    Ok(trace) => self.open_trace(create.device, trace),
                    Err(error) => self.project_message = error,
                }
            } else if keep && !cancelled {
                self.trace_dialogs.create = Some(create);
            }
        }
        if let Some((device, trace, mut name)) = self.trace_dialogs.rename.take() {
            let Some(index) = self.device_index(device) else {
                return;
            };
            let (mut keep, mut confirmed, mut cancelled) = (true, false, false);
            let check = check_name(
                &name,
                &self.instances[index].runtime.scope.traces,
                Some(trace),
            );
            egui::Window::new(tr("Gi nytt navn"))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    let field = ui.add(crate::theme::field(&mut name));
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        confirmed = check.is_ok();
                    }
                    if let Err(error) = check {
                        ui.colored_label(crate::theme::warning(), error);
                    }
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::primary(ui, check.is_ok(), tr("OK")).clicked() {
                            confirmed = true;
                        }
                        if ui.button(tr("Avbryt")).clicked() {
                            cancelled = true;
                        }
                    });
                });
            if confirmed {
                if let Some(saved) = self.instances[index].runtime.scope.traces.get_mut(trace) {
                    saved.name = name.trim().to_owned();
                }
            } else if keep && !cancelled {
                self.trace_dialogs.rename = Some((device, trace, name));
            }
        }
        if let Some((device, trace)) = self.trace_dialogs.remove {
            let Some(index) = self.device_index(device) else {
                self.trace_dialogs.remove = None;
                return;
            };
            let name = self.instances[index]
                .runtime
                .scope
                .traces
                .get(trace)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            let mut keep = true;
            egui::Window::new(tr("Slett trace"))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    ui.label(crate::i18n::format(
                        "Delete the trace {}? The recordings saved as files stay.",
                        &[&name],
                    ));
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::danger(ui, true, tr("Slett")).clicked() {
                            self.instances[index].runtime.scope.remove_trace(trace);
                            self.trace_dialogs.remove = None;
                        }
                        if ui.button(tr("Avbryt")).clicked() {
                            self.trace_dialogs.remove = None;
                        }
                    });
                });
            if !keep {
                self.trace_dialogs.remove = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Procerion PLC in a new project.
    fn studio_with_plc() -> (Studio, u64) {
        let mut studio = Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry,
            })
            .unwrap();
        let id = studio.instances[0].id;
        (studio, id)
    }

    #[test]
    fn a_trace_is_kept_with_its_plc_and_opens_the_scope_as_saved() {
        let (mut studio, id) = studio_with_plc();
        let index = studio.device_index(id).unwrap();
        {
            let scope = &mut studio.instances[index].runtime.scope;
            scope.add("MAININSTANCE.FLOW", "REAL");
            scope.add("MAININSTANCE.RUN", "BOOL");
            scope.task = Some("Fast".into());
            scope.every = 3;
            scope.trigger = crate::scope::TriggerSettings {
                mode: crate::scope::TriggerMode::Single,
                channel: 1,
                ..Default::default()
            };
            // A view of one's own, open when the trace is saved.
            scope.boards.views = vec![crate::scope_views::View {
                name: "Grid".into(),
                seconds: Some(0.2),
                layout: plc_runtime_client::analysis::Layout::tabs(["scope.time", "org.x/y:a"]),
                analyses: vec![crate::scope_views::Use {
                    tool: "org.x/y".into(),
                    inputs: [("u1".to_owned(), "MAININSTANCE.FLOW".to_owned())].into(),
                    ..Default::default()
                }],
            }];
            scope.commissioning.plan = crate::commissioning_ui::tests::plan();
            scope.open_board(Some("Grid"));
            assert_eq!(scope.new_trace("Start").unwrap(), 0);
            assert!(!scope.trace_changed());
            scope.open_board(None);
            // Another setup; the trace stays as saved, and differs.
            scope.every = 1;
            scope.add("MAININSTANCE.LEVEL", "INT");
            assert!(scope.trace_changed());
        }
        // The project file keeps it under the device.
        let text = studio.project_text().unwrap();
        assert!(text.contains("[[devices.traces]]"), "{text}");
        let path =
            std::env::temp_dir().join(format!("procerion-traces-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let (mut opened, _) = studio_with_plc();
        opened.instances.clear();
        assert!(opened.load_project(&path), "{}", opened.project_message);
        let _ = std::fs::remove_file(&path);
        let index = opened.device_index(id).unwrap();
        assert_eq!(
            opened.instances[index].runtime.scope.traces,
            studio.instances[studio.device_index(id).unwrap()]
                .runtime
                .scope
                .traces
        );
        let boards = &opened.instances[index].runtime.scope.boards;
        let saved = &studio.instances[studio.device_index(id).unwrap()].runtime;
        assert_eq!(boards.views, saved.scope.boards.views);
        let plan = &opened.instances[index].runtime.scope.commissioning.plan;
        assert_eq!(*plan, crate::commissioning_ui::tests::plan());
        assert_eq!(boards.active_name(), None);
        // Opening it sets the scope up again: two channels, the task, every third run, the trigger,
        // and the view it was saved in.
        opened.open_trace(id, 0);
        let boards = &opened.instances[index].runtime.scope.boards;
        assert_eq!(boards.active_name().as_deref(), Some("Grid"));
        let scope = &opened.instances[index].runtime.scope;
        assert_eq!(
            scope
                .channels
                .iter()
                .map(|c| c.path.as_str())
                .collect::<Vec<_>>(),
            ["MAININSTANCE.FLOW", "MAININSTANCE.RUN"]
        );
        assert_eq!((scope.task.as_deref(), scope.every), (Some("Fast"), 3));
        assert_eq!(
            (scope.trigger.mode, scope.trigger.channel),
            (crate::scope::TriggerMode::Single, 1)
        );
        assert_eq!(scope.active_trace, Some(0));
        assert!(!scope.trace_changed());
        assert!(opened.active == Tab::Scope);
    }

    #[test]
    fn a_trace_leaves_out_channels_the_build_does_not_have() {
        let mut scope = crate::scope::Scope::default();
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.GONE", "BOOL");
        scope.new_trace("A").unwrap();
        // The test build has SPEED as REAL, not GONE.
        let artifact = crate::scope::tests_artifact();
        assert!(scope.open_trace(0, Some(&artifact)));
        assert_eq!(
            scope
                .channels
                .iter()
                .map(|c| c.path.as_str())
                .collect::<Vec<_>>(),
            ["MAIN.SPEED"]
        );
        // The trace itself keeps both until it is saved again.
        assert_eq!(scope.traces[0].channels.len(), 2);
        assert!(scope.trace_changed());
        scope.remove_trace(0);
        assert!(scope.traces.is_empty());
        assert_eq!(scope.active_trace, None);
    }

    #[test]
    fn the_menu_offers_a_trace_only_for_a_procerion_plc() {
        let mut studio = Studio::new();
        studio.begin_new_trace(None);
        assert!(studio.trace_dialogs.create.is_none());
        assert!(!studio.project_message.is_empty());
        let (mut studio, id) = studio_with_plc();
        studio.begin_new_trace(Some(id));
        let create = studio.trace_dialogs.create.as_ref().unwrap();
        assert_eq!(create.name, crate::i18n::tr("Trace"));
        assert!(!create.from_scope);
    }
}
