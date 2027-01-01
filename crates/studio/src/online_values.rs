//! Read-only, source/build-matched Watch annotations. Never invents missing values.
use crate::{objects, Studio, Tab};
use eframe::egui;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
#[derive(Clone)]
pub struct Value {
    pub path: String,
    pub kind: String,
    pub raw: String,
}
#[derive(Clone)]
pub struct Data {
    pub source: String,
    pub instance: String,
    pub unit: String,
    pub values: BTreeMap<String, Value>,
    pub read: Instant,
    pub max_age: Duration,
}
fn id() -> egui::Id {
    egui::Id::unique("current-online-values")
}
/// Online values for a test: (name relative to the instance, type, value).
#[cfg(test)]
pub fn set_for_test(ctx: &egui::Context, values: &[(&str, &str, &str)]) {
    let values = values
        .iter()
        .map(|(name, kind, raw)| (name.to_ascii_uppercase(), Value { path: format!("MAIN_1.{name}"), kind: kind.to_string(), raw: raw.to_string() }))
        .collect();
    let data = Data { source: String::new(), instance: "Main_1".into(), unit: String::new(), values, read: Instant::now(), max_age: Duration::from_secs(60) };
    ctx.data_mut(|d| d.insert_temp(id(), std::sync::Arc::new(data)));
}
pub fn active(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<std::sync::Arc<Data>>(id()))
        .is_some_and(|data| data.read.elapsed() <= data.max_age)
}
pub fn value(ctx: &egui::Context, name: &str) -> Option<Value> {
    let data = ctx.data(|data| data.get_temp::<std::sync::Arc<Data>>(id()))?;
    if data.read.elapsed() > data.max_age {
        return None;
    }
    data.values.get(&name.to_ascii_uppercase()).cloned()
}
/// The width `badge` draws for `value`, to place a badge that ends at a given x.
pub fn badge_width(ui: &egui::Ui, value: &Value) -> f32 {
    let raw: String = value.raw.chars().take(32).collect();
    ui.painter()
        .layout_no_wrap(format!("● {raw}"), egui::FontId::monospace(11.), crate::theme::success())
        .size()
        .x
        + 8.
}
pub fn badge(ui: &egui::Ui, position: egui::Pos2, key: &str, value: &Value) {
    if !ui.clip_rect().expand(24.).contains(position) {
        return;
    }
    let raw: String = value.raw.chars().take(32).collect();
    let text = format!("● {raw}");
    let galley =
        ui.painter()
            .layout_no_wrap(text, egui::FontId::monospace(11.), crate::theme::success());
    let rect = egui::Rect::from_min_size(position, galley.size() + egui::vec2(8., 4.));
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    painter.rect_filled(rect, 2., crate::theme::editor());
    painter.rect_stroke(
        rect,
        2.,
        egui::Stroke::new(1_f32, crate::theme::border()),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        rect.min + egui::vec2(4., 2.),
        galley,
        crate::theme::success(),
    );
    ui.interact(
        rect,
        ui.scope_id().with(("online-value", key)),
        egui::Sense::hover(),
    )
    .on_hover_text(crate::i18n::format("{} : {}\n{}\nRead-only Watch sample", &[&value.path.to_string(), &value.kind.to_string(), &value.raw.to_string()]));
}
fn annotated_lines(
    source: &str,
    unit: &str,
    values: &BTreeMap<String, Value>,
) -> Vec<(usize, String)> {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|token| {
            !matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    let mut active = unit.is_empty();
    let mut in_var = false;
    let mut parentheses = 0_usize;
    let mut result = BTreeMap::new();
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        let upper = text.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "PROGRAM" | "FUNCTION_BLOCK" | "FUNCTION" | "TYPE"
        ) {
            active = tokens
                .get(index + 1)
                .is_some_and(|token| source[token.bytes.clone()].eq_ignore_ascii_case(unit));
            in_var = false;
            parentheses = 0;
        }
        if matches!(
            upper.as_str(),
            "END_PROGRAM" | "END_FUNCTION_BLOCK" | "END_FUNCTION" | "END_TYPE"
        ) {
            active = false;
        }
        if !active {
            continue;
        }

        if matches!(
            upper.as_str(),
            "VAR"
                | "VAR_INPUT"
                | "VAR_OUTPUT"
                | "VAR_IN_OUT"
                | "VAR_EXTERNAL"
                | "VAR_GLOBAL"
                | "VAR_TEMP"
        ) {
            in_var = true;
        }
        if upper == "END_VAR" {
            in_var = false;
        }
        if text == "(" {
            parentheses += 1;
        } else if text == ")" {
            parentheses = parentheses.saturating_sub(1);
        }
        if token.kind != st_language::Kind::Identifier || parentheses > 0 {
            continue;
        }
        let line_start = source[..token.bytes.start]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let before = source[line_start..token.bytes.start].trim();
        let mut end = token.bytes.end;
        let mut next = index + 1;
        while tokens
            .get(next)
            .is_some_and(|token| &source[token.bytes.clone()] == ".")
            && tokens
                .get(next + 1)
                .is_some_and(|token| token.kind == st_language::Kind::Identifier)
        {
            end = tokens[next + 1].bytes.end;
            next += 2;
        }
        let following = tokens
            .get(next)
            .map(|token| &source[token.bytes.clone()])
            .unwrap_or("");
        let declaration = in_var && before.is_empty() && matches!(following, ":" | "AT");
        let assignment =
            !in_var && before.is_empty() && source[end..].trim_start().starts_with(":=");
        if !declaration && !assignment {
            continue;
        }
        let name = source[token.bytes.start..end]
            .replace(' ', "")
            .to_ascii_uppercase();
        if values.contains_key(&name) {
            let line_end = source[end..].find('\n').map_or(source.len(), |at| end + at);
            result.insert(line_end, name);
        }
    }
    result.into_iter().collect()
}
pub fn paint_st(ui: &egui::Ui, output: &egui::text_edit::TextEditOutput, source: &str) {
    let Some(data) = ui
        .ctx()
        .data(|data| data.get_temp::<std::sync::Arc<Data>>(id()))
    else {
        return;
    };
    if data.source != source || data.read.elapsed() > data.max_age {
        return;
    }
    for (end, name) in annotated_lines(source, &data.unit, &data.values) {
        let cursor = egui::text::CCursor::new(source[..end].chars().count());
        let rect = output
            .galley
            .pos_from_cursor(cursor)
            .translate(output.galley_pos.to_vec2());
        badge(
            ui,
            rect.right_top() + egui::vec2(18., 0.),
            &format!("st-{end}"),
            &data.values[&name],
        );
    }
}
impl Studio {
    pub(super) fn online_values_ui(&mut self, ui: &mut egui::Ui) {
        ui.ctx().data_mut(|data| {
            data.remove::<std::sync::Arc<Data>>(id());
        });
        // «Add to Watch» in the document drawn now belongs to this object.
        let owner = match self.active {
            Tab::Main => "@main",
            Tab::Object(index) if self.objects[index].kind == objects::Kind::Gvl => GLOBALS,
            Tab::Object(index) => self.objects[index].name.as_str(),
            _ => "",
        };
        crate::watch_requests::document(ui.ctx(), owner);
        let (program, source) = match self.active {
            Tab::Main => ("@main".to_owned(), self.source.clone()),
            // A global variable list: its variables are the build's globals (Studio 0.999.323).
            Tab::Object(index) if self.objects[index].kind == objects::Kind::Gvl => {
                (GLOBALS.to_owned(), self.objects[index].source.clone())
            }
            Tab::Object(index) => {
                let Some(object) = self.objects.get(index).filter(|object| {
                    matches!(
                        object.kind,
                        objects::Kind::Program | objects::Kind::FunctionBlock
                    )
                }) else {
                    return;
                };
                (
                    object.name.clone(),
                    if object.language == objects::Language::St {
                        object.source.clone()
                    } else {
                        object.declarations.clone()
                    },
                )
            }
            _ => return,
        };
        let Ok(build_source) = self.configured_build_source() else {
            return;
        };
        let scopes = if program == GLOBALS {
            vec![GLOBALS.to_owned()]
        } else {
            self.online_scopes(&program)
        };
        // Members of FB instances the editor shows: the outputs of Ladder's function block boxes.
        let extra = match self.active {
            Tab::Object(index) if self.objects[index].language == objects::Language::Ld => self.objects[index].ladder.online_paths(),
            _ => Vec::new(),
        };
        // A program no task calls is not built: no symbols, no values. Say so, instead of
        // showing nothing.
        let program_tab = matches!(self.active, Tab::Object(index) if self.objects[index].kind == objects::Kind::Program)
            || matches!(self.active, Tab::Main);
        if scopes.is_empty() && program_tab && self.current_runtime().task.has_calls() {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::format(
                    "{} kalles ikke fra tasken, så programmet bygges ikke og har ingen verdier. Legg det til under Task-konfigurasjon.",
                    &[if program == "@main" { "Main" } else { program.as_str() }],
                ),
            );
            return;
        }
        if let Some(mut data) =
            self.current_runtime_mut()
                .online_controls(ui, &build_source, &scopes, &extra)
        {
            data.unit = if program == GLOBALS {
                String::new()
            } else if program == "@main" {
                unit_header(&source).unwrap_or_default()
            } else if matches!(self.active,Tab::Object(index) if self.objects[index].language!=objects::Language::St)
            {
                String::new()
            } else {
                program
            };
            data.source = source;
            ui.ctx()
                .data_mut(|ctx| ctx.insert_temp(id(), std::sync::Arc::new(data)));
        }
    }
}

/// The scope of a global variable list's values: the build's globals, not an instance.
pub const GLOBALS: &str = "@globals";

fn unit_header(source: &str) -> Option<String> {
    let tokens: Vec<_> = st_language::lex(source, st_language::Dialect::Codesys)
        .into_iter()
        .filter(|token| {
            !matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    tokens
        .windows(2)
        .find(|pair| source[pair[0].bytes.clone()].eq_ignore_ascii_case("PROGRAM"))
        .map(|pair| source[pair[1].bytes.clone()].to_owned())
}
impl Studio {
    pub(crate) fn online_scopes(&self, target: &str) -> Vec<String> {
        let calls = self.current_runtime().task.entries();
        let mut stack: Vec<_> = calls
            .iter()
            .map(|call| (call.program.clone(), call.instance.clone(), 0_usize))
            .collect();
        if stack.is_empty() {
            let program = match self.active {
                Tab::Main => Some("@main".into()),
                Tab::Object(index) if self.objects[index].kind == objects::Kind::Program => {
                    Some(self.objects[index].name.clone())
                }
                _ => None,
            };
            if let Some(program) = program {
                stack.push((program, self.current_runtime().task.instance.clone(), 0));
            }
        }
        let mut scopes = Vec::new();
        let mut visited = 0;
        while let Some((kind, prefix, depth)) = stack.pop() {
            visited += 1;
            if visited > 128 {
                break;
            }
            if depth > 8 {
                continue;
            }
            if kind.eq_ignore_ascii_case(target) {
                scopes.push(prefix.clone());
            }
            let source = if kind == "@main" {
                self.main_source(self.active_device).to_owned()
            } else {
                let Some(object) = self.objects.iter().find(|object| {
                    object.owner == self.active_device && object.name.eq_ignore_ascii_case(&kind)
                }) else {
                    continue;
                };
                match object.language {
                    objects::Language::St => object.source.clone(),
                    objects::Language::Fbd => crate::fbd_compile::with_declarations(
                        &object.fbd.document,
                        &object.name,
                        &object.declarations,
                    )
                    .unwrap_or_default(),
                    objects::Language::Ld => object
                        .ladder
                        .compile(&object.name, &object.declarations)
                        .unwrap_or_default(),
                    objects::Language::Sfc => object.sfc_source()
                        .unwrap_or_default(),
                    _ => continue,
                }
            };
            let header = if kind == "@main" {
                unit_header(&source).unwrap_or_default()
            } else {
                kind
            };
            let tokens = st_language::lex(&source, self.dialect);
            let cursor = tokens
                .iter()
                .find(|token| {
                    token.kind == st_language::Kind::Identifier
                        && source[token.bytes.clone()].eq_ignore_ascii_case(&header)
                })
                .map_or(0, |token| source[..token.bytes.end].chars().count());
            for variable in st_language::local_variable_info(&source, cursor, self.dialect) {
                if stack.len() + visited < 128
                    && self.objects.iter().any(|object| {
                        object.owner == self.active_device
                            && object.kind == objects::Kind::FunctionBlock
                            && object.name.eq_ignore_ascii_case(&variable.declared_type)
                    })
                {
                    stack.push((
                        variable.declared_type,
                        format!("{prefix}.{}", variable.name),
                        depth + 1,
                    ));
                }
            }
        }
        scopes.sort();
        scopes.dedup();
        scopes
    }
}
#[cfg(test)]
mod tests {
    /// A global variable list's declarations get the globals' values (Studio 0.999.323).
    #[test]
    fn a_global_variable_list_is_annotated_with_the_globals() {
        let source = "VAR_GLOBAL
    Speed : REAL; (* m/s *)
    S1_DI1 AT %IX168.0 : BOOL;
    Other : INT;
END_VAR
";
        let value = |name: &str| super::Value { path: name.into(), kind: "REAL".into(), raw: "1".into() };
        let values = std::collections::BTreeMap::from([("SPEED".to_string(), value("Speed")), ("S1_DI1".to_string(), value("S1_DI1"))]);
        let names: Vec<String> = super::annotated_lines(source, "", &values).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["SPEED", "S1_DI1"]);
    }
    use super::*;
    #[test]
    fn annotation_targets_skip_comments_strings_named_arguments_and_other_scopes() {
        let source="PROGRAM Main\nVAR\n    Enabled : BOOL;\nEND_VAR\nEnabled := TRUE;\nBlock(\n Enabled := FALSE);\n// Enabled := TRUE;\nText := 'Enabled';\nEND_PROGRAM";
        let values = BTreeMap::from([(
            "ENABLED".into(),
            Value {
                path: "MAININSTANCE.ENABLED".into(),
                kind: "BOOL".into(),
                raw: "TRUE".into(),
            },
        )]);
        let lines = annotated_lines(source, "Main", &values);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|(_, name)| name == "ENABLED"));
        let ctx = egui::Context::default();
        ctx.data_mut(|data| {
            data.insert_temp(
                id(),
                std::sync::Arc::new(Data {
                    source: source.into(),
                    instance: "MainInstance".into(),
                    unit: "Main".into(),
                    values,
                    read: Instant::now() - Duration::from_secs(10),
                    max_age: Duration::from_secs(2),
                }),
            )
        });
        assert!(value(&ctx, "Enabled").is_none());
    }
    #[test]
    fn program_and_direct_fb_scopes_come_from_task_and_declarations() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main VAR Motor:FB_Motor; END_VAR END_PROGRAM".into();
        let mut motor = objects::Object::new(
            None,
            "FB_Motor".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "BOOL",
        );
        motor.source =
            "FUNCTION_BLOCK FB_Motor VAR_OUTPUT Running:BOOL; END_VAR END_FUNCTION_BLOCK".into();
        studio.objects.push(motor);
        assert_eq!(studio.online_scopes("@main"), vec!["MainInstance"]);
        assert_eq!(studio.online_scopes("FB_Motor"), vec!["MainInstance.Motor"]);
        studio.runtime.task.calls = vec![
            crate::task::Call {
                program: "@main".into(),
                instance: "First".into(),
            },
            crate::task::Call {
                program: "@main".into(),
                instance: "Second".into(),
            },
        ];
        assert_eq!(
            studio.online_scopes("FB_Motor"),
            vec!["First.Motor", "Second.Motor"]
        );
        assert!(studio.online_scopes("FB_Unknown").is_empty());
    }
}
