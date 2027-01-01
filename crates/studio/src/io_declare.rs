//! Explicit creation of located BOOL declarations in Main or device GVLs.
use crate::{objects, Studio, Tab};
use eframe::egui;
use std::{ops::Range, sync::Arc};
#[derive(Clone)]
struct Target {
    object: Option<usize>,
    name: String,
    source: Arc<str>,
}
#[derive(Clone)]
struct Draft {
    owner: Option<u64>,
    context: Arc<str>,
    targets: Vec<Target>,
    selected: usize,
    name: String,
    output: bool,
    byte: u16,
    bit: u8,
}
pub struct Plan {
    owner: Option<u64>,
    context: Arc<str>,
    target: Target,
    after: String,
    selection: Range<usize>,
}
fn declared(source: &str, name: &str, global_only: bool) -> bool {
    let mut active = false;
    let mut names = false;
    let mut structures = 0usize;
    for token in st_language::lex(source, st_language::Dialect::Portable) {
        let word = &source[token.bytes];
        if token.kind == st_language::Kind::Keyword {
            let upper = word.to_ascii_uppercase();
            if upper == "END_VAR" {
                active = false;
                continue;
            }
            if upper == "VAR" || upper.starts_with("VAR_") {
                active = !global_only || upper == "VAR_GLOBAL";
                names = true;
                structures = 0;
                continue;
            }
            if active && upper == "STRUCT" {
                structures += 1;
                continue;
            }
            if active && upper == "END_STRUCT" {
                structures = structures.saturating_sub(1);
                continue;
            }
            if active && upper == "AT" {
                names = false;
            }
        }
        if !active || structures > 0 {
            continue;
        }
        if word == ";" {
            names = true;
        } else if word == ":" {
            names = false;
        } else if names
            && token.kind == st_language::Kind::Identifier
            && word.eq_ignore_ascii_case(name)
        {
            return true;
        }
    }
    false
}
fn propose(
    target: &Target,
    context: &str,
    name: &str,
    output: bool,
    byte: u16,
    bit: u8,
) -> Result<(String, Range<usize>), String> {
    if byte > 1023 || bit > 7 {
        return Err("PLC address must be within byte 0..1023 and bit 0..7".into());
    }
    propose_at(
        target,
        context,
        name,
        &format!("%{}X{byte}.{bit}", if output { 'Q' } else { 'I' }),
        "BOOL",
    )
}
fn propose_at(
    target: &Target,
    context: &str,
    name: &str,
    address: &str,
    datatype: &str,
) -> Result<(String, Range<usize>), String> {
    let (_, kind, _) = crate::runtime_io::point_location(address)?;
    if (kind == 'D' && datatype != "DINT") || (kind == 'X' && datatype != "BOOL") {
        return Err("Address and datatype do not match".into());
    }
    let name = name.trim();
    crate::add_device::valid_name(name, &[])
        .map_err(|_| "Enter a variable name using letters, digits and underscores")?;
    let name_tokens = st_language::lex(name, st_language::Dialect::Portable);
    if name_tokens.len() != 1 || name_tokens[0].kind != st_language::Kind::Identifier {
        return Err("Choose a variable name, not a reserved keyword or datatype".into());
    }
    if crate::runtime_io_source::parse(context).contains(address) {
        return Err(format!("{address} is already declared in this device"));
    }
    if !crate::build_diagnostics::preflight(&target.source).is_empty() {
        return Err("Fix existing ST syntax before adding a declaration".into());
    }
    let source = target.source.as_ref();
    let tokens = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect::<Vec<_>>();
    let (insert, scope, section) = if target.object.is_none() {
        let programs = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.kind == st_language::Kind::Keyword
                    && source[t.bytes.clone()].eq_ignore_ascii_case("PROGRAM")
            })
            .collect::<Vec<_>>();
        let ends = tokens
            .iter()
            .filter(|t| {
                t.kind == st_language::Kind::Keyword
                    && source[t.bytes.clone()].eq_ignore_ascii_case("END_PROGRAM")
            })
            .collect::<Vec<_>>();
        if programs.len() != 1 || ends.len() != 1 {
            return Err("Main must contain exactly one PROGRAM for this action".into());
        }
        let (index, start) = programs[0];
        let identifier = tokens
            .get(index + 1)
            .filter(|t| t.kind == st_language::Kind::Identifier)
            .ok_or("PROGRAM name is missing")?;
        if ends[0].bytes.start < identifier.bytes.end {
            return Err("Invalid PROGRAM boundaries".into());
        }
        (
            identifier.bytes.end,
            start.bytes.start..ends[0].bytes.end,
            "VAR",
        )
    } else {
        if tokens.iter().any(|t| {
            t.kind == st_language::Kind::Keyword
                && matches!(
                    source[t.bytes.clone()].to_ascii_uppercase().as_str(),
                    "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK" | "TYPE"
                )
        }) {
            return Err("The selected GVL contains non-global program units".into());
        }
        (source.len(), 0..source.len(), "VAR_GLOBAL")
    };
    let conflict = if target.object.is_some() {
        declared(context, name, true)
    } else {
        declared(&source[scope.clone()], name, false)
    };
    if conflict {
        return Err(format!(
            "'{name}' is already declared in this scope. Choose another name."
        ));
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let prefix = format!("{newline}{section}{newline}    ");
    let initial = if datatype == "DINT" { "0" } else { "FALSE" };
    let addition =
        format!("{prefix}{name} AT {address} : {datatype} := {initial};{newline}END_VAR{newline}");
    let start = source[..insert].chars().count() + prefix.chars().count();
    let mut after = source.to_owned();
    after.insert_str(insert, &addition);
    if after.len() > 1_000_000 {
        return Err("Source exceeds the 1 MB limit".into());
    }
    if !crate::build_diagnostics::preflight(&after).is_empty() {
        return Err("The proposed declaration did not pass the local syntax check".into());
    }
    Ok((after, start..start + name.chars().count()))
}
#[derive(Clone)]
struct DintDraft {
    owner: Option<u64>,
    runtime: Option<crate::runtime_io::Config>,
    context: Arc<str>,
    targets: Vec<Target>,
    selected: usize,
    first: u32,
    count: u16,
    prefix: String,
}
impl DintDraft {
    fn matches(&self, studio: &Studio) -> bool {
        studio.active_device == self.owner
            && studio.io_declaration_context() == self.context.as_ref()
            && studio.current_runtime().runtime_io == self.runtime
    }
}
fn propose_dints(
    target: &Target,
    context: &str,
    first: u32,
    count: u16,
    prefix: &str,
) -> Result<(String, Range<usize>), String> {
    if count == 0 || count > 62 || first >= 1024 || first + u32::from(count) > 1024 {
        return Err("Choose 1..62 DINT inputs within %ID0..%ID1023".into());
    }
    let declarations = crate::runtime_io_source::parse(context);
    let mut first_plan = None;
    let mut lines = Vec::new();
    for index in first..first + u32::from(count) {
        let address = format!("%ID{index}");
        if declarations.contains(&address) {
            if declarations.get(&address).is_none() {
                return Err(format!("{address} has duplicate declarations or a datatype other than DINT. Resolve it first."));
            }
            continue;
        }
        let name = format!("{}{index}", prefix.trim());
        let proposed = propose_at(target, context, &name, &address, "DINT")?;
        if first_plan.is_none() {
            first_plan = Some(proposed);
        }
        lines.push(format!("{name} AT {address} : DINT := 0;"));
    }
    let (mut after, selection) =
        first_plan.ok_or("All addresses in this range already have unique DINT declarations")?;
    let byte = after
        .char_indices()
        .nth(selection.start)
        .map(|(byte, _)| byte)
        .ok_or("Invalid insertion position")?;
    let end = byte
        + after[byte..]
            .find(';')
            .ok_or("Invalid declaration boundary")?
        + 1;
    let newline = if target.source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    after.replace_range(byte..end, &lines.join(&format!("{newline}    ")));
    if after.len() > 1_000_000 || !crate::build_diagnostics::preflight(&after).is_empty() {
        return Err("The proposed declarations did not pass the local syntax/size check".into());
    }
    Ok((after, selection))
}
impl Studio {
    fn io_declaration_context(&self) -> String {
        let mut text = self.source.clone();
        for object in self
            .objects
            .iter()
            .filter(|o| o.owner == self.active_device)
        {
            text.push('\n');
            text.push_str(if object.language == objects::Language::St {
                &object.source
            } else {
                &object.declarations
            });
        }
        text
    }
    fn io_declaration_targets(&self) -> Vec<Target> {
        let mut targets = vec![Target {
            object: None,
            name: "Main (entry program)".into(),
            source: Arc::from(self.source.as_str()),
        }];
        targets.extend(
            self.objects
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.owner == self.active_device
                        && o.language == objects::Language::St
                        && o.kind == objects::Kind::Gvl
                        && o.library.is_none()
                })
                .map(|(index, o)| Target {
                    object: Some(index),
                    name: o.name.clone(),
                    source: Arc::from(o.source.as_str()),
                }),
        );
        targets
    }
    pub(super) fn apply_io_declaration(&mut self, plan: Plan) -> bool {
        if self.active_device != plan.owner
            || self.io_declaration_context() != plan.context.as_ref()
        {
            return false;
        }
        let message="Located declaration(s) added. Undo in the ST editor restores the previous source. Review runtime connections and rebuild before upload.".to_owned();
        if let Some(index) = plan.target.object {
            let Some(object) = self.objects.get_mut(index).filter(|o| {
                o.owner == plan.owner
                    && o.kind == objects::Kind::Gvl
                    && o.language == objects::Language::St
                    && o.name == plan.target.name
                    && o.source == plan.target.source.as_ref()
                    && o.library.is_none()
            }) else {
                return false;
            };
            object.editor.apply_source_edit(
                object.source.clone(),
                plan.after,
                plan.selection,
                message,
            );
            self.open(Tab::Object(index));
        } else {
            if self.source != plan.target.source.as_ref() {
                return false;
            }
            self.editor
                .apply_source_edit(self.source.clone(), plan.after, plan.selection, message);
            self.open(Tab::Main);
        }
        true
    }
    pub(super) fn io_dint_declaration_dialog(
        &mut self,
        ui: &mut egui::Ui,
        open: bool,
        request: Option<crate::runtime_io::DintDeclarationRequest>,
    ) -> Option<Plan> {
        let id = egui::Id::unique(("io-located-dints", self.active_device));
        if let Some(request) = request.as_ref() {
            if self.current_runtime().runtime_io.as_ref() != Some(&request.config)
                || !self
                    .device_analysis_source()
                    .is_ok_and(|source| source == request.source.as_ref())
            {
                self.project_message =
                    "Runtime configuration or source changed. Select the connection again.".into();
                return None;
            }
        }
        if open || request.is_some() {
            let (first, count) = request
                .as_ref()
                .map(|request| (request.first, request.count))
                .or_else(|| {
                    self.active_device
                        .and_then(|owner| self.instances.iter().find(|device| device.id == owner))
                        .and_then(|device| device.runtime.runtime_io.as_ref())
                        .and_then(crate::runtime_io::Config::first_dint_range)
                })
                .unwrap_or((100, 1));
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    id,
                    DintDraft {
                        owner: self.active_device,
                        runtime: self.current_runtime().runtime_io.clone(),
                        context: Arc::from(self.io_declaration_context()),
                        targets: self.io_declaration_targets(),
                        selected: 0,
                        first,
                        count,
                        prefix: "Input_ID".into(),
                    },
                )
            });
        }
        let mut draft = ui.ctx().data_mut(|data| data.get_temp::<DintDraft>(id))?;
        let mut result = None;
        let mut close = false;
        let response=egui::Modal::new(id.with("modal")).show(ui.ctx(),|ui| {
            ui.set_width(650.);ui.heading(crate::i18n::tr("Declare DINT inputs"));
            ui.weak(crate::i18n::tr("Adds missing declarations only. Existing unique DINT addresses are preserved; duplicates and type conflicts block the entire edit. Runtime configuration is unchanged."));
            egui::ComboBox::from_id_salt(id.with("target")).width(400.).selected_text(&draft.targets[draft.selected].name).show_ui(ui,|ui| {for (index,target) in draft.targets.iter().enumerate() {ui.selectable_value(&mut draft.selected,index,&target.name);}});
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("First %ID"));ui.add(egui::DragValue::new(&mut draft.first).range(0..=1023));
                ui.label(crate::i18n::tr("Count"));ui.add(egui::DragValue::new(&mut draft.count).range(1..=62));
            });
            ui.horizontal(|ui| {ui.label(crate::i18n::tr("Name prefix"));ui.add(crate::theme::field(&mut draft.prefix));ui.weak(crate::i18n::tr("Index is appended, e.g. Input_ID100"));});
            let planned=propose_dints(&draft.targets[draft.selected],&draft.context,draft.first,draft.count,&draft.prefix);
            let current=draft.matches(self);
            if !current {ui.colored_label(crate::theme::error(),crate::i18n::tr("Device source or runtime configuration changed. Close and reopen the dialog."));}
            match &planned {
                Ok((after,_))=>{ui.label(crate::i18n::tr("Proposed source"));egui::ScrollArea::both().max_height(220.).show(ui,|ui| {ui.monospace(after);});}
                Err(error)=>{ui.colored_label(crate::theme::warning(),error);}
            }
            crate::page::dialog_buttons(ui, |ui| {
                if crate::page::primary(ui, current && planned.is_ok(), crate::i18n::tr("Add missing declarations and open ST")).clicked() {if let Ok((after,selection))=planned {result=Some(Plan {owner:draft.owner,context:draft.context.clone(),target:draft.targets[draft.selected].clone(),after,selection});close=true;}}
                if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
            });
        });
        // should_close reads/consumes input through Context; evaluate it before
        // taking the Context data lock to avoid a recursive lock on later frames.
        let should_close = close || response.should_close();
        ui.ctx().data_mut(|data| {
            if should_close {
                data.remove::<DintDraft>(id);
            } else {
                data.insert_temp(id, draft);
            }
        });
        result
    }
    pub(super) fn io_declaration_dialog(&self, ui: &mut egui::Ui, open: bool) -> Option<Plan> {
        let id = ui.make_persistent_id(("io-located-bool", self.active_device));
        if open {
            let context = self.io_declaration_context();
            let declarations = crate::runtime_io_source::parse(&context);
            let next = (0..8192u16)
                .find(|bit| !declarations.contains(&format!("%IX{}.{}", bit / 8, bit % 8)))
                .unwrap_or(0);
            ui.data_mut(|data| {
                data.insert_temp(
                    id,
                    Draft {
                        owner: self.active_device,
                        context: Arc::from(context),
                        targets: self.io_declaration_targets(),
                        selected: 0,
                        name: String::new(),
                        output: false,
                        byte: next / 8,
                        bit: (next % 8) as u8,
                    },
                )
            });
        }
        let mut draft = ui.data_mut(|data| data.get_temp::<Draft>(id))?;
        let mut result = None;
        let mut close = false;
        let response=egui::Modal::new(id.with("modal")).show(ui.ctx(),|ui| {
            ui.set_width(650.);ui.heading(crate::i18n::tr("Declare located BOOL"));
            ui.weak(crate::i18n::tr("Adds an ST declaration only. Review Runtime… or Edit connections… afterward. The running PLC is unchanged."));
            egui::ComboBox::from_id_salt(id.with("target")).width(400.).selected_text(&draft.targets[draft.selected].name).show_ui(ui,|ui| {for (index,target) in draft.targets.iter().enumerate() {ui.selectable_value(&mut draft.selected,index,&target.name);}});
            ui.horizontal(|ui| {ui.label(crate::i18n::tr("Variable name"));ui.add(crate::theme::field(&mut draft.name));});
            ui.horizontal(|ui| {ui.selectable_value(&mut draft.output,false,crate::i18n::tr("Input / feedback · %IX"));ui.selectable_value(&mut draft.output,true,crate::i18n::tr("Output · %QX"));});
            ui.horizontal(|ui| {ui.label("Byte");ui.add(egui::DragValue::new(&mut draft.byte).range(0..=1023));ui.label("Bit");ui.add(egui::DragValue::new(&mut draft.bit).range(0..=7));});
            if ui.button(crate::i18n::tr("Use first free address")).clicked() {let declarations=crate::runtime_io_source::parse(&draft.context);if let Some(bit)=(0..8192u16).find(|bit|!declarations.contains(&format!("%{}X{}.{}",if draft.output {'Q'} else {'I'},bit/8,bit%8))) {draft.byte=bit/8;draft.bit=(bit%8) as u8;}}
            ui.monospace(format!("{} AT %{}X{}.{} : BOOL := FALSE;",if draft.name.trim().is_empty() {"<name>"} else {draft.name.trim()},if draft.output {'Q'} else {'I'},draft.byte,draft.bit));
            let planned=propose(&draft.targets[draft.selected],&draft.context,&draft.name,draft.output,draft.byte,draft.bit);
            let current=self.active_device==draft.owner && self.io_declaration_context()==draft.context.as_ref();
            if !current {ui.colored_label(crate::theme::error(),crate::i18n::tr("Device source changed. Close and reopen the dialog."));}
            if let Err(error)=&planned {ui.label(error);}
            crate::page::dialog_buttons(ui, |ui| {
                if crate::page::primary(ui, current && planned.is_ok(), crate::i18n::tr("Add declaration and open ST")).clicked() {if let Ok((after,selection))=planned {result=Some(Plan {owner:draft.owner,context:draft.context.clone(),target:draft.targets[draft.selected].clone(),after,selection});close=true;}}
                if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
            });
        });
        if close || response.should_close() {
            ui.data_mut(|data| data.remove::<Draft>(id));
        } else {
            ui.data_mut(|data| data.insert_temp(id, draft));
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn main_target(source: &str) -> Target {
        Target {
            object: None,
            name: "Main".into(),
            source: Arc::from(source),
        }
    }
    #[test]
    fn dint_modal_remains_responsive_on_following_frames() {
        // Isolate the regression so a future deadlock fails with a bounded timeout.
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "io_declare::tests::dint_modal_frames_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                let output = child.wait_with_output().unwrap();
                assert!(
                    status.success(),
                    "Dialog frame regression failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                break;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                let _ = child.wait();
                panic!("DINT declaration dialog blocked on a later frame (8 s timeout)");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    #[test]
    #[ignore = "subprocess helper for bounded multi-frame modal regression"]
    fn dint_modal_frames_child() {
        for mode in 0..3 {
            let toolbar = mode == 2;
            let mut studio = Studio::new();
            studio.objects.clear();
            studio.instances.clear();
            studio.active_device = None;
            studio.source = "PROGRAM Main END_PROGRAM".into();
            let before = studio.source.clone();
            let config = crate::runtime_io::Config::import(
                include_str!("../tests/fixtures/modbus-source/modbus_master.json")
                    .into(),
            )
            .unwrap();
            studio.runtime.runtime_io = Some(config.clone());
            let mut request = (!toolbar).then(|| crate::runtime_io::DintDeclarationRequest {
                config: config.clone(),
                source: Arc::from(studio.device_analysis_source().unwrap()),
                first: if mode == 0 { 104 } else { 100 },
                count: if mode == 0 { 1 } else { 11 },
            });
            let ctx = egui::Context::default();
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 900.),
                    )),
                    ..Default::default()
                };
                if frame == 4 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(studio
                            .io_dint_declaration_dialog(ui, toolbar && frame == 0, request.take())
                            .is_none());
                    });
                });
                let id = egui::Id::unique(("io-located-dints", None::<u64>));
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<DintDraft>(id))
                        .is_some(),
                    frame < 4
                );
                assert_eq!(studio.source, before);
                assert_eq!(studio.runtime.runtime_io, Some(config.clone()));
            }
        }
    }
    #[test]
    fn selected_range_opens_the_correct_preview_and_runtime_changes_invalidate_it() {
        let mut studio = Studio::new();
        studio.objects.clear();
        studio.instances.clear();
        studio.active_device = None;
        studio.source = "PROGRAM Main END_PROGRAM".into();
        let config = crate::runtime_io::Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        studio.runtime.runtime_io = Some(config.clone());
        let request = crate::runtime_io::DintDeclarationRequest {
            config: config.clone(),
            source: Arc::from(studio.device_analysis_source().unwrap()),
            first: 104,
            count: 1,
        };
        let ctx = egui::Context::default();
        let mut request = Some(request);
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(studio
                    .io_dint_declaration_dialog(ui, false, request.take())
                    .is_none());
            });
        });
        let id = egui::Id::unique(("io-located-dints", None::<u64>));
        let draft = ctx.data_mut(|data| data.get_temp::<DintDraft>(id)).unwrap();
        assert_eq!((draft.first, draft.count), (104, 1));
        assert!(draft.matches(&studio));
        assert_eq!(studio.source, "PROGRAM Main END_PROGRAM");
        studio.runtime.runtime_io.as_mut().unwrap().enabled = true;
        assert!(!draft.matches(&studio));
        studio.runtime.runtime_io = Some(config.clone());
        assert!(draft.matches(&studio));
        studio.source.push(' ');
        assert!(!draft.matches(&studio));
        let mut request = Some(crate::runtime_io::DintDeclarationRequest {
            config,
            source: Arc::from("stale"),
            first: 104,
            count: 1,
        });
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(studio
                    .io_dint_declaration_dialog(ui, false, request.take())
                    .is_none());
            });
        });
        assert!(studio
            .project_message
            .contains("Select the connection again"));
    }
    #[test]
    fn dint_batch_preserves_existing_bindings_and_inserts_one_section() {
        let source="(* blå *)\r\nFUNCTION_BLOCK Helper VAR Flag:BOOL; END_VAR END_FUNCTION_BLOCK\r\nPROGRAM Main\r\nVAR Existing AT %ID100:DINT; END_VAR\r\nExisting:=Existing+1;\r\nEND_PROGRAM";
        let (after, selection) =
            propose_dints(&main_target(source), source, 100, 3, "Input_ID").unwrap();
        assert_eq!(
            after.matches("Input_ID101 AT %ID101 : DINT := 0;").count(),
            1
        );
        assert_eq!(
            after.matches("Input_ID102 AT %ID102 : DINT := 0;").count(),
            1
        );
        assert!(!after.contains("Input_ID100"));
        assert!(after.contains("VAR\r\n    Input_ID101 AT %ID101 : DINT := 0;\r\n    Input_ID102 AT %ID102 : DINT := 0;\r\nEND_VAR"));
        assert!(after.ends_with("Existing:=Existing+1;\r\nEND_PROGRAM"));
        assert_eq!(
            after
                .chars()
                .skip(selection.start)
                .take(selection.len())
                .collect::<String>(),
            "Input_ID101"
        );
        assert!(propose_dints(&main_target(&after), &after, 100, 3, "Input_ID").is_err());
    }
    #[test]
    fn dint_batch_conflicts_reject_the_entire_proposal() {
        let source = "PROGRAM Main VAR Input_ID101:REAL; END_VAR END_PROGRAM";
        assert!(propose_dints(&main_target(source), source, 100, 3, "Input_ID").is_err());
        for binding in [
            "Wrong AT %ID101:REAL;",
            "A AT %ID101:DINT; B AT %ID101:DINT;",
        ] {
            let source = format!("PROGRAM Main VAR {binding} END_VAR END_PROGRAM");
            assert!(propose_dints(&main_target(&source), &source, 100, 3, "Input_ID").is_err());
        }
        for (first, count) in [(1023, 2), (1024, 1), (100, 0), (100, 63)] {
            assert!(propose_dints(
                &main_target("PROGRAM Main END_PROGRAM"),
                "",
                first,
                count,
                "Input_ID"
            )
            .is_err());
        }
    }
    #[test]
    fn dint_batch_gvl_preserves_globals_and_rejects_cross_gvl_names() {
        let source = "VAR_GLOBAL Existing:BOOL; END_VAR";
        let target = Target {
            object: Some(0),
            name: "GVL".into(),
            source: Arc::from(source),
        };
        let (after, _) = propose_dints(&target, source, 100, 2, "Input_ID").unwrap();
        assert!(after.starts_with(source));
        assert!(after.contains("VAR_GLOBAL\n    Input_ID100 AT %ID100 : DINT := 0;\n    Input_ID101 AT %ID101 : DINT := 0;\nEND_VAR"));
        let context = format!("{source} VAR_GLOBAL Input_ID101:INT; END_VAR");
        assert!(propose_dints(&target, &context, 100, 2, "Input_ID").is_err());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run alone, no runtime traffic"]
    fn real_compiler_accepts_batched_dint_main_and_gvl_bindings() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let original = "PROGRAM Main END_PROGRAM";
        let (main, _) =
            propose_dints(&main_target(original), original, 100, 11, "Input_ID").unwrap();
        let built_main = crate::build::compile(main);
        let source = "VAR_GLOBAL Existing:BOOL; END_VAR";
        let target = Target {
            object: Some(0),
            name: "GVL".into(),
            source: Arc::from(source),
        };
        let (gvl, _) = propose_dints(&target, source, 100, 11, "Input_ID").unwrap();
        let built_gvl = crate::build::compile(format!(
            "{gvl}\nPROGRAM Main VAR Seen:DINT; END_VAR Seen:=Input_ID104; END_PROGRAM"
        ));
        std::env::set_current_dir(previous).unwrap();
        let main = built_main.unwrap();
        let global = built_gvl.unwrap();
        assert!(main
            .variables
            .iter()
            .any(|variable| variable.path.ends_with("INPUT_ID110") && variable.kind == "DINT"));
        assert!(global
            .variables
            .iter()
            .any(|variable| variable.path == "INPUT_ID110" && variable.kind == "DINT"));
        println!(
            "DINT Main artifact: {}\nDINT GVL artifact: {}",
            main.zip, global.zip
        );
    }
    #[test]
    fn insertion_targets_program_after_fb_and_preserves_body_and_crlf() {
        let source="FUNCTION_BLOCK Helper\r\nVAR Flag:BOOL; END_VAR\r\nEND_FUNCTION_BLOCK\r\nPROGRAM Main\r\nVAR Count:INT; END_VAR\r\nCount:=Count+1;\r\nEND_PROGRAM";
        let (after, selection) =
            propose(&main_target(source), source, "RemoteReady", false, 1, 2).unwrap();
        assert!(after.starts_with(
            "FUNCTION_BLOCK Helper\r\nVAR Flag:BOOL; END_VAR\r\nEND_FUNCTION_BLOCK\r\nPROGRAM Main"
        ));
        assert!(after.contains(
            "PROGRAM Main\r\nVAR\r\n    RemoteReady AT %IX1.2 : BOOL := FALSE;\r\nEND_VAR\r\n"
        ));
        assert!(after.ends_with("Count:=Count+1;\r\nEND_PROGRAM"));
        assert_eq!(
            after
                .chars()
                .skip(selection.start)
                .take(selection.len())
                .collect::<String>(),
            "RemoteReady"
        );
        assert_eq!(after.matches("FUNCTION_BLOCK Helper").count(), 1);
    }
    #[test]
    fn gvl_appends_a_global_section_without_touching_existing_declarations() {
        let source = "VAR_GLOBAL\n    Existing:BOOL;\nEND_VAR\n";
        let target = Target {
            object: Some(0),
            name: "GVL".into(),
            source: Arc::from(source),
        };
        let (after, _) = propose(&target, source, "NewOutput", true, 0, 3).unwrap();
        assert!(after.starts_with(source));
        assert!(after.contains("VAR_GLOBAL\n    NewOutput AT %QX0.3 : BOOL := FALSE;\nEND_VAR"));
    }
    #[test]
    fn invalid_names_duplicate_locations_and_ambiguous_programs_are_rejected() {
        let source = "PROGRAM Main VAR Existing:BOOL; END_VAR END_PROGRAM";
        let target = main_target(source);
        for name in ["", "BOOL", "bad name", "Existing"] {
            assert!(propose(&target, source, name, false, 0, 0).is_err());
        }
        let context = format!("{source}\nVAR_GLOBAL Other AT %IX0.0:BOOL; END_VAR");
        assert!(propose(&target, &context, "Fresh", false, 0, 0).is_err());
        let duplicate = format!("{context}\nVAR_GLOBAL Duplicate AT %IX00.0:BOOL; END_VAR");
        assert!(propose(&target, &duplicate, "Fresh", false, 0, 0).is_err());
        let reference = "PROGRAM Main VAR Existing:BOOL; END_VAR Missing:=TRUE; END_PROGRAM";
        assert!(propose(&main_target(reference), reference, "Missing", false, 0, 1).is_ok());
        let global = Target {
            object: Some(0),
            name: "GVL".into(),
            source: Arc::from("VAR_GLOBAL Local:BOOL; END_VAR"),
        };
        assert!(propose(
            &global,
            "VAR_GLOBAL Elsewhere:BOOL; END_VAR",
            "Elsewhere",
            false,
            0,
            1
        )
        .is_err());

        assert!(propose(
            &main_target("PROGRAM A END_PROGRAM PROGRAM B END_PROGRAM"),
            "",
            "Fresh",
            true,
            0,
            0
        )
        .is_err());
    }
    #[test]
    fn dint_batch_apply_is_one_undoable_edit_and_rejects_stale_reapply() {
        let mut studio = Studio::new();
        studio.active_device = Some(42);
        studio.objects.clear();
        studio.source = "PROGRAM Main VAR Existing:BOOL; END_VAR END_PROGRAM".into();
        let target = main_target(&studio.source);
        let context = Arc::<str>::from(studio.io_declaration_context());
        let (after, selection) = propose_dints(&target, &context, 100, 11, "Input_ID").unwrap();
        let before = studio.source.clone();
        assert!(studio.apply_io_declaration(Plan {
            owner: Some(42),
            context: context.clone(),
            target: target.clone(),
            after: after.clone(),
            selection: selection.clone()
        }));
        assert_eq!(studio.active, Tab::Main);
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                studio
                    .editor
                    .show(ui, &mut studio.source, st_language::Dialect::Portable)
            });
        });
        assert_eq!(studio.source, after);
        assert_ne!(studio.source, before);
        assert!(!studio.apply_io_declaration(Plan {
            owner: Some(42),
            context,
            target,
            after,
            selection
        }));
        let _ = procerion_ui::preview::run(&ctx, 
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.make_persistent_id("st-source");
                    ui.memory_mut(|m| m.request_focus(id));
                    studio
                        .editor
                        .show(ui, &mut studio.source, st_language::Dialect::Portable);
                });
            },
        );
        assert_eq!(studio.source, before);
    }
    #[test]
    fn scoped_apply_rejects_stale_source_and_queues_an_undoable_editor_change() {
        let mut studio = Studio::new();
        studio.active_device = Some(42);
        studio.objects.clear();
        studio.source = "PROGRAM Main VAR Existing:BOOL; END_VAR END_PROGRAM".into();
        let target = main_target(&studio.source);
        let context = Arc::<str>::from(studio.io_declaration_context());
        let (after, selection) = propose(&target, &context, "Remote", false, 0, 0).unwrap();
        let before = studio.source.clone();
        assert!(studio.apply_io_declaration(Plan {
            owner: Some(42),
            context: context.clone(),
            target: target.clone(),
            after: after.clone(),
            selection: selection.clone()
        }));
        assert_eq!(studio.active, Tab::Main);
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                studio
                    .editor
                    .show(ui, &mut studio.source, st_language::Dialect::Portable)
            });
        });
        assert_eq!(studio.source, after);
        assert_ne!(studio.source, before);
        assert!(!studio.apply_io_declaration(Plan {
            owner: Some(42),
            context,
            target,
            after,
            selection
        }));
        let _ = procerion_ui::preview::run(&ctx, 
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.make_persistent_id("st-source");
                    ui.memory_mut(|m| m.request_focus(id));
                    studio
                        .editor
                        .show(ui, &mut studio.source, st_language::Dialect::Portable);
                });
            },
        );
        assert_eq!(studio.source, before);
    }
    #[test]
    fn gvl_apply_updates_only_selected_source_and_keeps_runtime_configuration_unchanged() {
        let mut studio = Studio::new();
        studio.active_device = Some(42);
        studio.objects.clear();
        studio.source = "PROGRAM Main END_PROGRAM".into();
        let mut object = objects::Object::new(
            Some(42),
            "Signals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        object.source = "VAR_GLOBAL Existing:BOOL; END_VAR".into();
        studio.objects.push(object);
        let target = studio
            .io_declaration_targets()
            .into_iter()
            .find(|target| target.object == Some(0))
            .unwrap();
        let context = Arc::<str>::from(studio.io_declaration_context());
        let before = studio.source.clone();
        let (after, selection) = propose(&target, &context, "RemoteInput", false, 0, 0).unwrap();
        assert!(studio.apply_io_declaration(Plan {
            owner: Some(42),
            context,
            target,
            after: after.clone(),
            selection
        }));
        assert_eq!(studio.active, Tab::Object(0));
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let object = &mut studio.objects[0];
                object
                    .editor
                    .show(ui, &mut object.source, st_language::Dialect::Portable);
            });
        });
        assert_eq!(studio.objects[0].source, after);
        assert_eq!(studio.source, before);
        assert!(studio.current_runtime().runtime_io.is_none());
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_compiler_accepts_main_and_gvl_declaration_insertions() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let source="FUNCTION_BLOCK Helper VAR Ready:BOOL; END_VAR END_FUNCTION_BLOCK\nPROGRAM Main VAR Existing:BOOL; END_VAR Existing:=NOT Existing; END_PROGRAM";
        let main = propose(&main_target(source), source, "Remote", true, 3, 1)
            .unwrap()
            .0;
        let built_main = crate::build::compile(main);
        let gvl = "VAR_GLOBAL ExistingGlobal:BOOL; END_VAR";
        let target = Target {
            object: Some(0),
            name: "GVL".into(),
            source: Arc::from(gvl),
        };
        let global = propose(&target, gvl, "Feedback", false, 2, 0).unwrap().0;
        let built_global = crate::build::compile(format!(
            "{global}\nPROGRAM Main VAR Flag:BOOL; END_VAR Flag:=Feedback; END_PROGRAM"
        ));
        std::env::set_current_dir(previous).unwrap();
        assert!(
            built_main.is_ok(),
            "{}",
            built_main.err().unwrap_or_default()
        );
        assert!(
            built_global.is_ok(),
            "{}",
            built_global.err().unwrap_or_default()
        );
        assert!(built_global
            .unwrap()
            .variables
            .iter()
            .any(|variable| variable.path == "FEEDBACK"));
    }
}
