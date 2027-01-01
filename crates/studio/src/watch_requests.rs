//! «Add to Watch» and «Add to scope» from the editors (0.999.370): the right-click menus ask here,
//! and Studio finds the variable in the build, in the instance the editor shows.
use crate::{Studio, Tab};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    Watch,
    Scope,
}

#[derive(Clone, Debug)]
struct Request {
    names: Vec<String>,
    /// The program, block or list the names belong to; `@main` and `@globals` as in online values.
    owner: String,
    to: To,
}

/// How many members of a structure or a block one click adds.
const MEMBERS: usize = 64;

fn owner_id() -> egui::Id {
    egui::Id::unique("watch-request-owner")
}
fn queue_id() -> egui::Id {
    egui::Id::unique("watch-requests")
}

/// The document drawn from now on: its names belong to it.
pub fn document(ctx: &egui::Context, owner: &str) {
    ctx.data_mut(|d| d.insert_temp(owner_id(), owner.to_owned()));
}

fn ask(ctx: &egui::Context, names: Vec<String>, owner: Option<String>, to: To) {
    let owner = owner.or_else(|| ctx.data(|d| d.get_temp(owner_id()))).unwrap_or_default();
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Request>>(queue_id()).push(Request { names, owner, to }));
    ctx.request_repaint();
}

/// The menu's two commands for the names something shows; nothing without a name. `owner`: another
/// object than the document drawn. With several names each command opens a list of them.
pub fn menu(ui: &mut egui::Ui, names: &[String], owner: Option<&str>) {
    if names.is_empty() {
        return;
    }
    for (label, to) in [("Add to Watch", To::Watch), ("Add to scope", To::Scope)] {
        let label = crate::i18n::tr(label);
        let mut chosen = None;
        if let [name] = names {
            if ui.button(label).on_hover_text(name).clicked() {
                chosen = Some(vec![name.clone()]);
            }
        } else {
            procerion_ui::menu::button(ui, label, |ui| {
                for name in names {
                    if ui.button(name).clicked() {
                        chosen = Some(vec![name.clone()]);
                    }
                }
                ui.separator();
                if ui.button(crate::i18n::tr("All of them")).clicked() {
                    chosen = Some(names.to_vec());
                }
            });
        }
        if let Some(names) = chosen {
            ask(ui.ctx(), names, owner.map(str::to_owned), to);
            procerion_ui::menu::close(ui);
        }
    }
}

/// The name at byte `at`, with what stands before it: `Motor.Speed` on Speed, `Motor` on Motor.
/// An array element with a number as index counts as a part of the name.
pub fn name_at(source: &str, at: usize, dialect: st_language::Dialect) -> Option<String> {
    use st_language::Kind;
    let tokens: Vec<_> = st_language::lex(source, dialect)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |i: usize| &source[tokens[i].bytes.clone()];
    let mut first = tokens.iter().position(|t| t.kind == Kind::Identifier && t.bytes.start <= at && at <= t.bytes.end)?;
    // `[3]` or `[1, 2]` from token `open`: the token after it.
    let index = |open: usize| -> Option<usize> {
        if tokens.len() <= open || text(open) != "[" {
            return None;
        }
        let close = (open + 1..tokens.len()).take(8).find(|&i| text(i) == "]")?;
        (open + 1..close).all(|i| text(i) == "," || text(i).bytes().all(|b| b.is_ascii_digit())).then_some(close + 1)
    };
    let mut end = first + 1;
    if let Some(after) = index(end) {
        end = after;
    }
    while first >= 2 && text(first - 1) == "." {
        let mut before = first - 2;
        if text(before) == "]" {
            let open = (0..before).rev().take(8).find(|&i| text(i) == "[")?;
            index(open)?;
            before = open.checked_sub(1)?;
        }
        if tokens[before].kind != Kind::Identifier {
            break;
        }
        first = before;
    }
    let name: String = (first..end).map(text).collect();
    (name.len() <= 256).then_some(name)
}

/// The variables an ST expression names, each once: conditions and actions in SFC.
pub fn names_in(code: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let tokens = st_language::lex(code, st_language::Dialect::Codesys);
    for (index, token) in tokens.iter().enumerate() {
        let followed = tokens.get(index + 1).is_some_and(|next| matches!(&code[next.bytes.clone()], "." | "("));
        if token.kind != st_language::Kind::Identifier || followed {
            continue;
        }
        if let Some(name) = name_at(code, token.bytes.end, st_language::Dialect::Codesys) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
    }
    names.truncate(20);
    names
}

/// The build's variables a name stands for: itself, in one of the `instances` or as a global,
/// or the members of a structure, an array or a block.
fn find(variables: &[crate::build::Variable], instances: &[String], name: &str) -> Vec<(String, String)> {
    let mut wanted: Vec<String> = instances.iter().map(|i| format!("{i}.{name}").to_ascii_uppercase()).collect();
    wanted.push(name.to_ascii_uppercase());
    // `GVL_IO.Lamp`: the build knows a global by its own name.
    if let Some((_, rest)) = name.split_once('.') {
        wanted.push(rest.to_ascii_uppercase());
    }
    for path in &wanted {
        if let Some(v) = variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)) {
            return vec![(v.path.clone(), v.kind.clone())];
        }
        let members: Vec<_> = variables
            .iter()
            .filter(|v| {
                let upper = v.path.to_ascii_uppercase();
                upper.strip_prefix(path.as_str()).is_some_and(|rest| {
                    (rest.starts_with('.') && !rest[1..].contains('.')) || (rest.starts_with('[') && !rest.contains('.'))
                })
            })
            .take(MEMBERS)
            .map(|v| (v.path.clone(), v.kind.clone()))
            .collect();
        if !members.is_empty() {
            return members;
        }
    }
    Vec::new()
}

impl Studio {
    /// Takes what the menus asked for this frame.
    pub(crate) fn watch_requests(&mut self, ctx: &egui::Context) {
        let requests: Vec<Request> = ctx.data_mut(|d| d.remove_temp(queue_id())).unwrap_or_default();
        for request in requests {
            let message = self.add_variables(&request.names, &request.owner, request.to);
            self.project_message = message.unwrap_or_else(|error| error);
        }
        if std::mem::take(&mut self.current_runtime_mut().watch_open_program) {
            let message = self.add_open_program();
            self.project_message = message.unwrap_or_else(|error| error);
        }
    }

    /// The instances of an object, the one the editor shows first.
    fn shown_instances(&self, owner: &str) -> Vec<String> {
        let main = crate::task::program_name(&self.source);
        let target = if main.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(owner)) { "@main" } else { owner };
        let mut instances = self.online_scopes(target);
        let shown = &self.current_runtime().online_instance;
        instances.sort_by_key(|i| !i.eq_ignore_ascii_case(shown));
        instances
    }

    fn add_variables(&mut self, names: &[String], owner: &str, to: To) -> Result<String, String> {
        let instances = self.shown_instances(owner);
        let runtime = self.current_runtime_mut();
        let mut found = Vec::new();
        for name in names {
            let hits = runtime.last_artifact().map(|a| find(&a.variables, &instances, name)).unwrap_or_default();
            if hits.is_empty() && names.len() == 1 {
                return Err(crate::i18n::format("{} is not in the latest build. Build the program first.", &[name]));
            }
            found.extend(hits);
        }
        if found.is_empty() {
            return Err(crate::i18n::tr("None of these are in the latest build. Build the program first.").into());
        }
        let what = if let [(path, _)] = found.as_slice() { path.clone() } else { crate::i18n::format("{} variabler", &[&found.len().to_string()]) };
        match to {
            To::Watch => {
                runtime.watch_add(found)?;
                self.show_watch = true;
                Ok(crate::i18n::format("{} is in Watch.", &[&what]))
            }
            To::Scope => {
                if names.len() == 1 && found.len() > 1 {
                    return Err(crate::i18n::format("{} has members. Choose one of them for the scope.", &[&names[0]]));
                }
                let channels = runtime.scope_take(&found)?;
                Ok(crate::i18n::format("{} is a channel in the scope ({} channels). Open it with Debug → Scope.", &[&what, &channels.to_string()]))
            }
        }
    }

    /// Watch's button: the open program's own variables.
    fn add_open_program(&mut self) -> Result<String, String> {
        let owner = match self.active {
            Tab::Main => "@main".to_owned(),
            Tab::Object(index) if self.objects[index].kind == crate::objects::Kind::Gvl => crate::online_values::GLOBALS.to_owned(),
            Tab::Object(index) => self.objects[index].name.clone(),
            _ => return Err(crate::i18n::tr("Open a program first, then add its variables.").into()),
        };
        let prefix = if owner == crate::online_values::GLOBALS {
            None
        } else {
            let first = self.shown_instances(&owner).into_iter().next();
            Some(first.ok_or_else(|| crate::i18n::format("No task runs {}, so it has no values.", &[owner.trim_start_matches('@')]))?)
        };
        let runtime = self.current_runtime_mut();
        let artifact = runtime.last_artifact();
        let found: Vec<_> = artifact
            .map(|a| a.variables.as_slice())
            .unwrap_or_default()
            .iter()
            .filter(|v| match &prefix {
                // A structure's members too, but not all of an instance's insides.
                None => v.path.matches('.').count() < 2 && artifact.is_some_and(|a| a.is_global(&v.path)),
                Some(instance) => v
                    .path
                    .to_ascii_uppercase()
                    .strip_prefix(&format!("{}.", instance.to_ascii_uppercase()))
                    .is_some_and(|rest| !rest.contains('.')),
            })
            .map(|v| (v.path.clone(), v.kind.clone()))
            .collect();
        if found.is_empty() {
            return Err(crate::i18n::tr("The latest build has no variables from this program. Build it first.").into());
        }
        let count = found.len();
        runtime.watch_add(found)?;
        Ok(crate::i18n::format("{} is in Watch.", &[&crate::i18n::format("{} variabler", &[&count.to_string()])]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use st_language::Dialect::Codesys;

    #[test]
    fn a_name_is_taken_up_to_the_part_that_was_clicked() {
        let source = "Lamp := Motor.Drive[3].Speed > Limits[i].High; (* Motor.X *)";
        let at = |text: &str| name_at(source, source.find(text).unwrap() + 1, Codesys);
        assert_eq!(at("Lamp").unwrap(), "Lamp");
        assert_eq!(at("Motor").unwrap(), "Motor");
        assert_eq!(at("Drive").unwrap(), "Motor.Drive[3]");
        assert_eq!(at("Speed").unwrap(), "Motor.Drive[3].Speed");
        assert_eq!(at("Limits").unwrap(), "Limits", "a calculated index is not a name");
        assert_eq!(at("High"), None);
        assert_eq!(name_at(source, source.find(":=").unwrap() + 2, Codesys), None);
        assert_eq!(names_in("Run AND Motor.Ready OR ABS(Level) > 5 OR run"), ["Run", "Motor.Ready", "Level"]);
    }

    #[test]
    fn names_are_found_in_the_shown_instance_then_among_the_globals() {
        let variables: Vec<crate::build::Variable> = [
            ("MAIN_1.LAMP", "BOOL"), ("MAIN_2.LAMP", "BOOL"), ("LAMP", "BOOL"), ("TOTAL", "INT"),
            ("MAIN_1.PUMP.SPEED", "REAL"), ("MAIN_1.PUMP.ON", "BOOL"), ("MAIN_1.PUMP.TON1.ET", "TIME"), ("MAIN_1.LIST[1]", "INT"), ("MAIN_1.LIST[2]", "INT"),
        ]
        .iter()
        .map(|(path, kind)| serde_json::from_value(serde_json::json!({"arrayIdx":0,"elemIdx":0,"path":path,"type":kind,"size":1})).unwrap())
        .collect();
        let get = |instances: &[&str], name: &str| {
            let instances: Vec<String> = instances.iter().map(|i| i.to_string()).collect();
            find(&variables, &instances, name).into_iter().map(|(p, _)| p).collect::<Vec<_>>()
        };
        assert_eq!(get(&["Main_2", "Main_1"], "Lamp"), ["MAIN_2.LAMP"]);
        assert_eq!(get(&["Main_1"], "Total"), ["TOTAL"]);
        assert_eq!(get(&[], "GVL_IO.Total"), ["TOTAL"]);
        assert_eq!(get(&["Main_1"], "Pump"), ["MAIN_1.PUMP.SPEED", "MAIN_1.PUMP.ON"], "its members, not theirs");
        assert_eq!(get(&["Main_1"], "List"), ["MAIN_1.LIST[1]", "MAIN_1.LIST[2]"]);
        assert!(get(&["Main_1"], "Gone").is_empty());
    }
}
