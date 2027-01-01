//! Users and roles on the connected runtime (runtime v0.70.0, plugin API v1.38): who is logged
//! in and with which role, the users the runtime keeps for an administrator, and the own
//! password for a user the runtime keeps. Passwords are held only while a dialog is open and are
//! sent once; they are never stored or logged.
use crate::i18n::{format, tr};
use eframe::egui;
use plc_runtime_client::users::{
    check_name, check_password, ChangePassword, DeleteUser, Level, Login, SetUser, Source,
    UserList, PASSWORD_METHOD, USERS_DELETE_METHOD, USERS_LIST_METHOD, USERS_SET_METHOD,
};
use serde_json::Value;

/// Whether an answer from the runtime belongs here.
pub fn answers(method: &str) -> bool {
    matches!(
        method,
        USERS_LIST_METHOD | USERS_SET_METHOD | USERS_DELETE_METHOD | PASSWORD_METHOD
    )
}

/// The role's name for the user.
pub fn level_text(level: Level) -> &'static str {
    match level {
        Level::Viewer => tr("Observatør"),
        Level::Operator => tr("Operatør"),
        Level::Engineer => tr("Ingeniør"),
        Level::Admin => tr("Administrator"),
    }
}

/// What the role may do, for the hover text.
pub fn level_hint(level: Level) -> &'static str {
    match level {
        Level::Viewer => tr("Status, Watch, skop og historikk: bare lesing."),
        Level::Operator => tr("Som Se, og skrive verdier (ikke force), laste oppskrifter og kvittere alarmer."),
        Level::Engineer => tr("Som Betjene, og laste opp program, starte og stoppe, force, skanne busser og nullstille RETAIN."),
        Level::Admin => tr("Alt, også brukere og oppdatering av runtimen."),
    }
}

fn source_text(source: Source) -> &'static str {
    match source {
        Source::Runtime => tr("bruker i runtimen"),
        Source::Device => tr("enhetens bruker"),
        Source::Environment => tr("bruker fra miljøet"),
    }
}

/// The login line for the connection summary: «ola · Betjene».
pub fn login_text(login: &Login) -> String {
    std::format!("{} · {}", login.name, level_text(login.level))
}

struct Editor {
    name: String,
    new: bool,
    level: Level,
    disabled: bool,
    password: String,
    repeat: String,
    /// A new PIN for the touch panels (runtime v0.76.0); empty keeps the old one.
    pin: String,
    has_pin: bool,
    remove_pin: bool,
}

struct OwnPassword {
    old: String,
    new: String,
    repeat: String,
}

#[derive(Default)]
pub struct UsersView {
    list: Option<Result<UserList, String>>,
    /// Requests waiting for the panel to be free.
    queued: Vec<(&'static str, Value)>,
    asked: bool,
    editor: Option<Editor>,
    delete: Option<String>,
    own: Option<OwnPassword>,
    message: Option<(bool, String)>,
    /// The runtime keeps PINs for the touch panels (runtime v0.76.0, plugin API v1.42).
    pub pins: bool,
}

impl UsersView {
    /// Forgets everything of the last connection.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn take_request(&mut self) -> Option<(&'static str, Value)> {
        if self.queued.is_empty() {
            None
        } else {
            Some(self.queued.remove(0))
        }
    }

    fn ask_list(&mut self) {
        if !self.queued.iter().any(|(m, _)| *m == USERS_LIST_METHOD) {
            self.queued.push((USERS_LIST_METHOD, serde_json::json!({})));
        }
    }

    /// The list as if the runtime had answered, for previews.
    #[cfg(test)]
    pub(crate) fn fill_for_test(&mut self, list: Value) {
        self.receive(USERS_LIST_METHOD, Ok(list));
        self.asked = true;
    }

    pub fn receive(&mut self, method: &str, result: Result<Value, String>) {
        match method {
            USERS_LIST_METHOD => {
                self.list =
                    Some(result.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())));
            }
            _ => {
                self.message = Some(match result {
                    Ok(_) => (
                        true,
                        match method {
                            USERS_SET_METHOD => tr("Brukeren er lagret på PLS-en.").to_owned(),
                            USERS_DELETE_METHOD => tr("Brukeren er fjernet fra PLS-en.").to_owned(),
                            _ => tr("Passordet er endret.").to_owned(),
                        },
                    ),
                    Err(error) => (false, error),
                });
                self.ask_list();
            }
        }
    }

    /// The card's content. `login` is who is logged in on the connection.
    pub fn show(&mut self, ui: &mut egui::Ui, login: Option<&Login>) {
        if !self.asked {
            self.asked = true;
            self.ask_list();
        }
        let Some(login) = login else {
            ui.weak(tr("Runtimen sa ikke hvem som er logget inn."));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Logget inn som"));
            ui.strong(&login.name);
            ui.label(level_text(login.level))
                .on_hover_text(level_hint(login.level));
            ui.weak(std::format!("({})", source_text(login.source)));
            if login.source == Source::Runtime && ui.button(tr("Endre passordet mitt …")).clicked()
            {
                self.own = Some(OwnPassword {
                    old: String::new(),
                    new: String::new(),
                    repeat: String::new(),
                });
            }
        });
        if let Some((ok, text)) = &self.message {
            let color = if *ok {
                crate::theme::success()
            } else {
                crate::theme::error()
            };
            ui.colored_label(color, text);
        }
        let admin = login.level == Level::Admin;
        match &self.list {
            None => {
                ui.weak(tr("Henter brukerne …"));
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
            }
            Some(Ok(list)) if admin => {
                let list = list.clone();
                self.table(ui, &list, &login.name);
            }
            Some(Ok(_)) => {
                ui.weak(tr("Bare en administrator ser og endrer brukerne."));
            }
        }
        self.windows(ui.ctx());
    }

    fn table(&mut self, ui: &mut egui::Ui, list: &UserList, me: &str) {
        ui.add_space(4.);
        // In a narrow pane the buttons are icons, so the table stays inside the card.
        let narrow = ui.available_width() < 480.;
        egui::Grid::new("runtime-users").striped(true).num_columns(4).show(ui, |ui| {
            crate::theme::column(ui, tr("Bruker"));
            crate::theme::column(ui, tr("Rolle"));
            crate::theme::column(ui, tr("Status"));
            ui.label("");
            ui.end_row();
            for user in &list.device {
                ui.label(&user.name);
                ui.label(level_text(user.level));
                ui.weak(tr("enhetens bruker"))
                    .on_hover_text(tr("Logger inn med passordet på enheten (control.system_users i runtime.json) og er alltid administrator."));
                ui.label("");
                ui.end_row();
            }
            for user in &list.users {
                ui.label(&user.name);
                ui.label(level_text(user.level)).on_hover_text(level_hint(user.level));
                ui.horizontal(|ui| {
                    if user.disabled {
                        ui.colored_label(crate::theme::warning(), tr("deaktivert"));
                    } else {
                        ui.label(tr("aktiv"));
                    }
                    if user.has_pin {
                        ui.weak("· PIN").on_hover_text(tr("Har PIN-kode for berøringspanelene."));
                    }
                });
                ui.horizontal(|ui| {
                    let edit = if narrow {
                        crate::icons::tool(ui, true, "edit", tr("Endre …"))
                    } else {
                        ui.button(tr("Endre …"))
                    };
                    if edit.clicked() {
                        self.editor = Some(Editor {
                            name: user.name.clone(),
                            new: false,
                            level: user.level,
                            disabled: user.disabled,
                            password: String::new(),
                            repeat: String::new(),
                            pin: String::new(),
                            has_pin: user.has_pin,
                            remove_pin: false,
                        });
                    }
                    let remove = if narrow {
                        crate::icons::tool(ui, user.name != me, "delete", tr("Fjern …"))
                    } else {
                        ui.add_enabled(user.name != me, egui::Button::new(tr("Fjern …")))
                    };
                    if remove
                        .on_disabled_hover_text(tr("Du kan ikke fjerne deg selv."))
                        .clicked()
                    {
                        self.delete = Some(user.name.clone());
                    }
                });
                ui.end_row();
            }
        });
        if list.users.is_empty() {
            ui.weak(tr("Runtimen har ingen egne brukere ennå. Legg til operatører og ingeniører med hver sin rolle."));
        }
        ui.add_space(4.);
        if ui.button(tr("+ Ny bruker …")).clicked() {
            self.editor = Some(Editor {
                name: String::new(),
                new: true,
                level: Level::Operator,
                disabled: false,
                password: String::new(),
                repeat: String::new(),
                pin: String::new(),
                has_pin: false,
                remove_pin: false,
            });
        }
    }

    fn windows(&mut self, ctx: &egui::Context) {
        self.editor_window(ctx);
        self.delete_window(ctx);
        self.own_window(ctx);
    }

    fn editor_window(&mut self, ctx: &egui::Context) {
        let pins = self.pins;
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let title = if editor.new {
            tr("Ny bruker")
        } else {
            tr("Endre bruker")
        };
        egui::Window::new(title)
            .id(egui::Id::unique("runtime-user-editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("runtime-user-fields")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label(tr("Brukernavn"));
                        if editor.new {
                            ui.add(crate::theme::field(&mut editor.name));
                        } else {
                            ui.strong(&editor.name);
                        }
                        ui.end_row();
                        ui.label(tr("Rolle"));
                        egui::ComboBox::from_id_salt("runtime-user-level")
                            .selected_text(level_text(editor.level))
                            .show_ui(ui, |ui| {
                                for level in Level::ALL {
                                    ui.selectable_value(
                                        &mut editor.level,
                                        level,
                                        level_text(level),
                                    )
                                    .on_hover_text(level_hint(level));
                                }
                            });
                        ui.end_row();
                        ui.label(if editor.new {
                            tr("Passord")
                        } else {
                            tr("Nytt passord")
                        });
                        ui.add(crate::theme::field(&mut editor.password).password(true));
                        ui.end_row();
                        ui.label(tr("Gjenta passordet"));
                        ui.add(crate::theme::field(&mut editor.repeat).password(true));
                        ui.end_row();
                        if pins {
                            ui.label(tr("PIN for berøringspanel"));
                            ui.add(
                                crate::theme::field(&mut editor.pin)
                                    .password(true)
                                    .char_limit(plc_runtime_client::users::MAX_PIN),
                            )
                            .on_hover_text(tr("4 til 8 sifre. To brukere kan ikke ha samme PIN-kode. Bruk minst 6 sifre for ingeniører og administratorer."));
                            editor.pin.retain(|c| c.is_ascii_digit());
                            ui.end_row();
                            if editor.has_pin {
                                ui.label("");
                                ui.checkbox(&mut editor.remove_pin, tr("Fjern PIN-koden"));
                                ui.end_row();
                            }
                        }
                        if !editor.new {
                            ui.label("");
                            ui.checkbox(
                                &mut editor.disabled,
                                tr("Deaktivert (kan ikke logge inn)"),
                            );
                            ui.end_row();
                        }
                    });
                ui.weak(level_hint(editor.level));
                if !editor.new {
                    ui.weak(tr("Tomt passord beholder det gamle."));
                }
                let problem = editor_problem(editor);
                if let Some(problem) = &problem {
                    ui.colored_label(crate::theme::warning(), problem);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(problem.is_none(), egui::Button::new(tr("Lagre på PLS-en")))
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if save {
            let editor = self.editor.take().expect("open");
            let set = SetUser {
                name: editor.name.trim().to_owned(),
                password: (!editor.password.is_empty()).then_some(editor.password),
                level: editor.level,
                disabled: editor.disabled,
                pin: if !editor.pin.is_empty() {
                    Some(editor.pin)
                } else if editor.remove_pin {
                    Some(String::new())
                } else {
                    None
                },
            };
            if let Ok(params) = serde_json::to_value(&set) {
                self.queued.push((USERS_SET_METHOD, params));
            }
            self.message = None;
        } else if !open {
            self.editor = None;
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(name) = self.delete.clone() else {
            return;
        };
        let mut open = true;
        let mut go = false;
        egui::Window::new(tr("Fjerne brukeren?"))
            .id(egui::Id::unique("runtime-user-delete"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format(
                    "{} kan ikke logge inn på PLS-en etterpå. Revisjonsloggen beholder navnet.",
                    &[&name],
                ));
                if ui.button(tr("Fjern brukeren")).clicked() {
                    go = true;
                }
            });
        if go {
            if let Ok(params) = serde_json::to_value(DeleteUser { name }) {
                self.queued.push((USERS_DELETE_METHOD, params));
            }
            self.delete = None;
            self.message = None;
        } else if !open {
            self.delete = None;
        }
    }

    fn own_window(&mut self, ctx: &egui::Context) {
        let Some(own) = self.own.as_mut() else { return };
        let mut open = true;
        let mut save = false;
        egui::Window::new(tr("Endre passordet mitt"))
            .id(egui::Id::unique("runtime-own-password"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("runtime-own-fields")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label(tr("Nåværende passord"));
                        ui.add(crate::theme::field(&mut own.old).password(true));
                        ui.end_row();
                        ui.label(tr("Nytt passord"));
                        ui.add(crate::theme::field(&mut own.new).password(true));
                        ui.end_row();
                        ui.label(tr("Gjenta passordet"));
                        ui.add(crate::theme::field(&mut own.repeat).password(true));
                        ui.end_row();
                    });
                let problem = if own.old.is_empty() {
                    Some(tr("Skriv det nåværende passordet.").to_owned())
                } else {
                    password_problem(&own.new, &own.repeat)
                };
                if let Some(problem) = &problem {
                    ui.colored_label(crate::theme::warning(), problem);
                }
                if ui
                    .add_enabled(problem.is_none(), egui::Button::new(tr("Endre")))
                    .clicked()
                {
                    save = true;
                }
            });
        if save {
            let own = self.own.take().expect("open");
            if let Ok(params) = serde_json::to_value(ChangePassword {
                old: own.old,
                new: own.new,
            }) {
                self.queued.push((PASSWORD_METHOD, params));
            }
            self.message = None;
        } else if !open {
            self.own = None;
        }
    }
}

fn password_problem(password: &str, repeat: &str) -> Option<String> {
    if let Err(error) = check_password(password) {
        return Some(tr_runtime(&error));
    }
    (password != repeat).then(|| tr("Passordene er ikke like.").to_owned())
}

fn editor_problem(editor: &Editor) -> Option<String> {
    if editor.new {
        if let Err(error) = check_name(editor.name.trim()) {
            return Some(tr_runtime(&error));
        }
    }
    if editor.new || !editor.password.is_empty() || !editor.repeat.is_empty() {
        if let Some(problem) = password_problem(&editor.password, &editor.repeat) {
            return Some(problem);
        }
    }
    if !editor.pin.is_empty() {
        if let Err(error) = plc_runtime_client::users::check_pin(&editor.pin) {
            return Some(tr_runtime(&error));
        }
    }
    None
}

/// The client library's messages are English; translated where the catalog has them.
fn tr_runtime(text: &str) -> String {
    crate::i18n::tr(text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_user_needs_a_valid_name_and_matching_passwords() {
        let mut editor = Editor {
            name: "ola".into(),
            new: true,
            level: Level::Operator,
            disabled: false,
            password: "passord-1".into(),
            repeat: "passord-1".into(),
            pin: String::new(),
            has_pin: false,
            remove_pin: false,
        };
        assert_eq!(editor_problem(&editor), None);
        editor.pin = "12".into();
        assert!(editor_problem(&editor).is_some(), "a PIN has 4 to 8 digits");
        editor.pin = "4711".into();
        assert_eq!(editor_problem(&editor), None);
        editor.repeat = "passord-2".into();
        assert!(editor_problem(&editor).is_some());
        editor.repeat = editor.password.clone();
        editor.name = "ola olsen".into();
        assert!(editor_problem(&editor).is_some());
        // An existing user keeps the password when both fields are empty.
        let keep = Editor {
            name: "ola".into(),
            new: false,
            level: Level::Viewer,
            disabled: true,
            password: String::new(),
            repeat: String::new(),
            pin: String::new(),
            has_pin: true,
            remove_pin: true,
        };
        assert_eq!(editor_problem(&keep), None);
    }

    #[test]
    fn a_saved_user_is_queued_once_and_the_list_asked_again() {
        let mut view = UsersView::default();
        view.receive(USERS_SET_METHOD, Ok(serde_json::json!({})));
        assert!(matches!(view.message, Some((true, _))));
        assert_eq!(view.take_request().map(|r| r.0), Some(USERS_LIST_METHOD));
        assert!(view.take_request().is_none());
        view.receive(
            USERS_DELETE_METHOD,
            Err("You cannot remove yourself".into()),
        );
        assert!(matches!(&view.message, Some((false, text)) if text.contains("yourself")));
    }
}
