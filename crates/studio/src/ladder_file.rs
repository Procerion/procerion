use crate::ladder::Document;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::io::Read;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const EXAMPLES: &[(&str, &str)] = &[
    (
        "Comparison, counter and timer",
        include_str!("../../../examples/ld/comparison-chain.ld.toml"),
    ),
    (
        "INT limit comparisons",
        include_str!("../../../examples/ld/int-limits.ld.toml"),
    ),
    (
        "Start / stop with seal-in",
        include_str!("../../../examples/ld/start-stop.ld.toml"),
    ),
    (
        "Timer and counter",
        include_str!("../../../examples/ld/timer-counter.ld.toml"),
    ),
];
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramFile {
    pub format_version: u32,
    pub name: String,
    pub declarations: String,
    pub diagram: Document,
}
impl ProgramFile {
    pub fn validate(&self) -> Result<(), String> {
        if self.format_version != 1 {
            return Err(crate::i18n::tr("Unsupported Ladder program file version.").into());
        }
        crate::add_device::valid_name(&self.name, &[]).map_err(str::to_owned)?;
        if self.declarations.len() > 256 * 1024 {
            return Err(crate::i18n::tr("Declarations exceed 256 KiB.").into());
        }
        self.diagram.validate()
    }
    fn encode(&self) -> Result<String, String> {
        self.validate()?;
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        if text.len() > MAX_BYTES {
            return Err(crate::i18n::tr("Ladder program file exceeds 2 MiB.").into());
        }
        Ok(text)
    }
    fn read(reader: impl Read) -> Result<Self, String> {
        let mut text = String::new();
        reader
            .take(MAX_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        if text.len() > MAX_BYTES {
            return Err(crate::i18n::tr("Ladder program file exceeds 2 MiB.").into());
        }
        let program: Self = toml::from_str(&text).map_err(|e| e.to_string())?;
        program.validate()?;
        Ok(program)
    }
}
#[derive(Clone)]
struct Preview {
    program: ProgramFile,
    error: Option<String>,
}
#[derive(Clone)]
pub(crate) struct ImportRequest {
    pub owner: Option<u64>,
    pub program: ProgramFile,
    pub editor: egui::Id,
}
fn request_id() -> egui::Id {
    egui::Id::unique("ladder-file-import-request")
}
pub(crate) fn take_request(ctx: &egui::Context) -> Option<ImportRequest> {
    ctx.data_mut(|data| {
        let request = data.get_temp::<ImportRequest>(request_id());
        data.remove::<ImportRequest>(request_id());
        request
    })
}
pub(crate) fn finish(ctx: &egui::Context, editor: egui::Id, result: Result<String, String>) {
    ctx.data_mut(|data| match result {
        Ok(name) => {
            data.remove::<Preview>(editor.with("ladder-import-preview"));
            data.insert_temp(
                editor.with("ladder-file-status"),
                crate::i18n::format("Imported Ladder program: {}", &[&name.to_string()]),
            );
        }
        Err(error) => {
            if let Some(mut preview) =
                data.get_temp::<Preview>(editor.with("ladder-import-preview"))
            {
                preview.error = Some(error);
                data.insert_temp(editor.with("ladder-import-preview"), preview);
            }
        }
    });
}
/// What the ribbon's File / examples menu holds.
pub(crate) fn menu(
    ui: &mut egui::Ui,
    editor: egui::Id,
    name: &str,
    declarations: &str,
    diagram: &Document,
    editable: bool,
) {
    let preview_id = editor.with("ladder-import-preview");
    let status_id = editor.with("ladder-file-status");
    let mut status = ui.ctx().data_mut(|data| data.get_temp::<String>(status_id));
    {
        if ui
            .small_button(crate::i18n::tr("Export Ladder…"))
            .on_hover_text(crate::i18n::tr(
                "Export diagram and declarations; no devices, task calls or runtime state.",
            ))
            .clicked()
        {
            let program = ProgramFile {
                format_version: 1,
                name: name.into(),
                declarations: declarations.into(),
                diagram: diagram.clone(),
            };
            match program.encode() {
                Err(error) => status = Some(error),
                Ok(text) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Procerion Ladder program", &["toml"])
                        .set_file_name(format!("{name}.ld.toml"))
                        .save_file()
                    {
                        status = Some(
                            std::fs::write(&path, text)
                                .map(|_| {
                                    crate::i18n::format(
                                        "Exported: {}",
                                        &[&path.display().to_string()],
                                    )
                                })
                                .unwrap_or_else(|e| {
                                    crate::i18n::format("Export failed: {}", &[&e.to_string()])
                                }),
                        );
                    }
                }
            }
        }
        if ui
            .add_enabled(
                editable,
                egui::Button::new(crate::i18n::tr("Import Ladder…")).small(),
            )
            .on_hover_text(crate::i18n::tr(
                "Import as a new Ladder program on the same device or offline application.",
            ))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Procerion Ladder program", &["toml"])
                .pick_file()
            {
                match std::fs::File::open(path)
                    .map_err(|e| e.to_string())
                    .and_then(ProgramFile::read)
                {
                    Ok(program) => {
                        let preview = Preview {
                            program,
                            error: None,
                        };
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(preview_id, preview));
                    }
                    Err(error) => {
                        status = Some(crate::i18n::format(
                            "Import failed: {}",
                            &[&error.to_string()],
                        ))
                    }
                }
            }
        }
        ui.add_enabled_ui(editable,|ui| {
            procerion_ui::menu::button(ui, crate::i18n::tr("Ladder examples"),|ui| {
                for (label,text) in EXAMPLES {
                    if ui.button(*label).clicked() {
                        match ProgramFile::read(text.as_bytes()) {
                            Ok(program)=>{ui.ctx().data_mut(|data|data.insert_temp(preview_id,Preview {program,error:None}));}
                            Err(error)=>status=Some(error),
                        }
                        procerion_ui::menu::close(ui);
                    }
                }
            }).response.on_hover_text(crate::i18n::tr("Preview a local example and import it as a new program. No runtime connection is made."));
        });
        if let Some(message) = &status {
            crate::theme::note(ui, message);
        }
    }
    if let Some(status) = status {
        ui.ctx()
            .data_mut(|data| data.insert_temp(status_id, status));
    }
}
/// The window that shows a chosen file or example before it becomes a new program.
pub(crate) fn show(ui: &mut egui::Ui, editor: egui::Id, owner: Option<u64>, editable: bool) {
    let preview_id = editor.with("ladder-import-preview");
    let Some(mut preview) = ui
        .ctx()
        .data_mut(|data| data.get_temp::<Preview>(preview_id))
    else {
        return;
    };
    let mut open = true;
    let mut cancel = false;
    egui::Window::new(crate::i18n::tr("Import Ladder program")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).id(preview_id).open(&mut open).default_width(520.).show(ui.ctx(),|ui| {
        ui.label(crate::i18n::tr("Creates a new Ladder program. Existing objects are kept."));
        ui.label(crate::i18n::tr("New program name"));if ui.add(crate::theme::field(&mut preview.program.name)).changed() {preview.error=None;}
        ui.label(crate::i18n::format("{} network(s); {} declaration bytes", &[&(preview.program.diagram.rungs.len()).to_string(), &(preview.program.declarations.len()).to_string()]));
        ui.collapsing(crate::i18n::tr("Declarations"),|ui| {egui::ScrollArea::vertical().max_height(180.).show(ui,|ui| {ui.monospace(&preview.program.declarations);});});
        crate::theme::note(ui, crate::i18n::tr("Task calls, devices and external libraries are not imported. Check bindings and configure a task call before running."));
        let valid=preview.program.validate();
        if let Err(error)=&valid {ui.colored_label(crate::theme::error(),error);}
        if let Some(error)=&preview.error {ui.colored_label(crate::theme::error(),error);}
        crate::page::dialog_buttons(ui,|ui| {
            if crate::page::primary(ui,editable&&valid.is_ok(),crate::i18n::tr("Import as new program")).clicked() {
                ui.ctx().data_mut(|data|data.insert_temp(request_id(),ImportRequest {owner,program:preview.program.clone(),editor}));
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {cancel=true;}
        });
    });
    open &= !cancel;
    ui.ctx().data_mut(|data| {
        if open {
            data.insert_temp(preview_id, preview);
        } else {
            data.remove::<Preview>(preview_id);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> ProgramFile {
        ProgramFile {
            format_version: 1,
            name: "Reusable".into(),
            declarations: "VAR Enable,Lamp : BOOL; END_VAR".into(),
            diagram: Document::default(),
        }
    }
    #[test]
    fn bundled_examples_roundtrip_and_generate_typed_structured_text() {
        for (_, text) in EXAMPLES {
            let program = ProgramFile::read(text.as_bytes()).unwrap();
            let generated = program
                .diagram
                .compile(&program.name, &program.declarations)
                .unwrap();
            assert_eq!(
                ProgramFile::read(program.encode().unwrap().as_bytes()).unwrap(),
                program
            );
            if program.name == "StartStop" {
                assert_eq!(program.diagram.rungs[0].branches.len(), 2);
                assert!(
                    program.diagram.rungs[0]
                        .branches
                        .iter()
                        .all(|branch| branch[1].variable == "StopRequest"
                            && branch[1].normally_closed)
                );
                assert_eq!(program.diagram.rungs[0].branches[1][0].variable, "Motor");
                assert!(generated.contains("Motor :="));
                assert!(generated.contains(" OR "));
            } else if program.name == "TimerCounter" {
                assert!(generated.contains("TON"));
                assert!(generated.contains("CTU"));
                assert!(generated.contains("Elapsed :="));
                assert!(generated.contains("CountValue :="));
                assert!(generated.contains("T#1000ms"));
            } else if program.name == "IntLimits" {
                assert!(generated.contains("Measured >= Limit"));
                assert!(generated.contains("Measured < -10"));
            } else {
                assert!(generated.contains("Measured >= Threshold"));
                assert!(generated.contains("CTU"));
                assert!(generated.contains("TON"));
            }
            assert!(!program.declarations.contains('%'));
        }
    }
    #[test]
    fn example_menu_opens_preview_without_creating_an_import_request() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let editor = egui::Id::unique("example-menu-test");
        let program = sample();
        let render = |input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    procerion_ui::menu::button(ui, "File / examples", |ui| {
                        menu(
                            ui,
                            editor,
                            "Existing",
                            &program.declarations,
                            &program.diagram,
                            true,
                        );
                    });
                    show(ui, editor, None, true);
                });
            })
        };
        fn position(shape: &egui::epaint::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, label)),
                _ => None,
            }
        }
        let mut output = render(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1200., 800.),
            )),
            ..Default::default()
        });
        for label in [
            "File / examples",
            "Ladder examples",
            "Start / stop with seal-in",
        ] {
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape, label))
                .expect(label);
            for pressed in [true, false] {
                let _ = render(egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                });
            }
            output = render(Default::default());
        }
        let preview = ctx
            .data_mut(|data| data.get_temp::<Preview>(editor.with("ladder-import-preview")))
            .unwrap();
        assert_eq!(preview.program.name, "StartStop");
        assert!(take_request(&ctx).is_none());
    }
    #[test]
    fn import_preview_waits_for_confirmation_and_honors_read_only() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let editor = egui::Id::unique("file-preview-test");
            let program = sample();
            ctx.data_mut(|data| {
                data.insert_temp(
                    editor.with("ladder-import-preview"),
                    Preview {
                        program: program.clone(),
                        error: None,
                    },
                )
            });
            let render = |input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        show(ui, editor, Some(42), editable);
                    });
                })
            };
            let _ = render(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1200., 800.),
                )),
                ..Default::default()
            });
            let output = render(Default::default());
            assert!(take_request(&ctx).is_none());
            fn position(shape: &egui::epaint::Shape) -> Option<egui::Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text)
                        if text.galley.text() == "Import as new program" =>
                    {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(position),
                    _ => None,
                }
            }
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape))
                .expect("import confirmation");
            for pressed in [true, false] {
                let _ = render(egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                });
            }
            let request = take_request(&ctx);
            if editable {
                let request = request.unwrap();
                assert_eq!(request.program, program);
                assert_eq!(request.owner, Some(42));
                assert!(take_request(&ctx).is_none());
                finish(&ctx, editor, Err("Name already exists".into()));
                assert!(ctx
                    .data_mut(|data| data.get_temp::<Preview>(editor.with("ladder-import-preview")))
                    .unwrap()
                    .error
                    .is_some());
                finish(&ctx, editor, Ok("Reusable".into()));
                assert!(ctx
                    .data_mut(|data| data.get_temp::<Preview>(editor.with("ladder-import-preview")))
                    .is_none());
            } else {
                assert!(request.is_none());
            }
        }
    }
    #[test]
    fn file_roundtrip_keeps_declarations_and_diagram_without_runtime_data() {
        let mut program = sample();
        program.diagram.rungs[0].comment = "Reusable network".into();
        let encoded = program.encode().unwrap();
        assert_eq!(ProgramFile::read(encoded.as_bytes()).unwrap(), program);
        assert!(!encoded.contains("owner"));
        assert!(!encoded.contains("password"));
        // Incomplete source is useful to transfer; compiler checks are a separate step.
        program.declarations = "VAR Motor : END_VAR".into();
        assert!(program.encode().is_ok());
    }
    #[test]
    fn file_rejects_unknown_formats_fields_and_excessive_content() {
        let encoded = sample().encode().unwrap();
        assert!(ProgramFile::read(
            encoded
                .replace("format_version = 1", "format_version = 99")
                .as_bytes()
        )
        .is_err());
        assert!(ProgramFile::read(format!("unexpected = true\n{encoded}").as_bytes()).is_err());
        assert!(ProgramFile::read(vec![b' '; MAX_BYTES + 1].as_slice()).is_err());
        let mut program = sample();
        program.declarations = "x".repeat(256 * 1024 + 1);
        assert!(program.encode().is_err());
        let mut program = sample();
        program.diagram.schema_version = 99;
        assert!(program.encode().is_err());
        let mut program = sample();
        program.name = "Bad name".into();
        assert!(program.encode().is_err());
    }
}
