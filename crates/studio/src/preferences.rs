//! The settings of Studio on this computer, in one window (Studio 0.999.364): Ctrl+, , the
//! button at the top right and the File menu. What each part keeps stays in its own file in the
//! state folder (language, theme, zoom, assistant); what had none is in `preferences.toml`.
//! The project's own settings are not here but in the project.
use crate::i18n::{format, tr};
use crate::{theme, Studio};
use eframe::egui::{self, vec2, RichText, Sense, Stroke, StrokeKind};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

const FILE: &str = "preferences.toml";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Start {
    #[default]
    Window,
    LastProject,
}

/// `preferences.toml`. A field this Studio does not know belongs to a newer one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub start: Start,
    pub ribbon_folded: bool,
    pub live_st: bool,
    /// Fetch the catalog of extensions when their page is opened.
    pub fetch_extensions: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { start: Start::Window, ribbon_folded: false, live_st: true, fetch_extensions: true }
    }
}

thread_local! {
    /// The preferences, and whether a change is written: tests and screenshots have the
    /// defaults and write nothing.
    static CURRENT: RefCell<(Preferences, bool)> = RefCell::default();
}

pub fn get() -> Preferences {
    CURRENT.with_borrow(|c| c.0.clone())
}

/// Reads the user's preferences; only at native startup.
pub fn load() {
    let text = std::fs::read_to_string(plc_studio::state::path(FILE)).unwrap_or_default();
    CURRENT.set((toml::from_str(&text).unwrap_or_default(), true));
}

/// Changes the preferences and keeps them.
pub fn change(change: impl FnOnce(&mut Preferences)) -> Result<(), String> {
    CURRENT.with_borrow_mut(|(preferences, kept)| {
        let before = preferences.clone();
        change(preferences);
        if *preferences == before || !*kept {
            return Ok(());
        }
        let text = toml::to_string(preferences).map_err(|e| e.to_string())?;
        plc_studio::state::create()
            .and_then(|()| std::fs::write(plc_studio::state::path(FILE), text))
            .map_err(|e| e.to_string())
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Appearance,
    Editor,
    Assistant,
    Extensions,
    Devices,
    Folders,
}

impl Page {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Editor,
        Self::Assistant,
        Self::Extensions,
        Self::Devices,
        Self::Folders,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::General => tr("General"),
            Self::Appearance => tr("Appearance"),
            Self::Editor => tr("Editor"),
            Self::Assistant => tr("Assistent"),
            Self::Extensions => tr("Utvidelser"),
            Self::Devices => tr("Modulkatalog"),
            Self::Folders => tr("Folders and build tools"),
        }
    }
}

/// The window's state.
#[derive(Default)]
pub struct Window {
    page: Option<Page>,
    error: Option<String>,
}

impl Window {
    pub fn open(&mut self, page: Page) {
        self.page = Some(page);
        self.error = None;
    }
}

/// A setting: its name, what it means under it, and its control.
fn setting<R>(ui: &mut egui::Ui, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(RichText::new(name).strong());
    if !help.is_empty() {
        theme::note(ui, help);
    }
    let shown = ui.horizontal_wrapped(control).inner;
    ui.add_space(12.);
    shown
}

/// A folder of Studio's, with the button that shows it.
fn folder(ui: &mut egui::Ui, name: &str, folder: &Path, error: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 90.).max(120.));
            ui.label(RichText::new(name).strong());
            let shown = std::path::absolute(folder).unwrap_or_else(|_| folder.into());
            ui.add(egui::Label::new(RichText::new(shown.display().to_string()).small().color(theme::muted())).truncate());
        });
        if ui.button(tr("Open")).clicked() {
            *error = crate::user_templates::reveal(folder).err();
        }
    });
    ui.add_space(6.);
}

/// A small picture of Studio in a theme.
fn theme_card(ui: &mut egui::Ui, name: &str, colors: theme::Sample, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(148., 104.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    let picture = egui::Rect::from_min_size(rect.min, vec2(rect.width(), 78.));
    painter.rect_filled(picture, 6., colors.editor);
    let part = |x: f32, y: f32, w: f32, h: f32| egui::Rect::from_min_size(picture.min + vec2(x, y), vec2(w, h));
    painter.rect_filled(part(0., 0., 148., 16.), egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, colors.bar);
    painter.rect_filled(part(8., 5., 26., 6.), 2., colors.accent);
    painter.rect_filled(part(0., 16., 40., 62.), egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 0 }, colors.panel);
    for (row, width) in [24., 18., 22.].into_iter().enumerate() {
        painter.rect_filled(part(8., 24. + 12. * row as f32, width, 4.), 2., colors.text.gamma_multiply(0.5));
    }
    for (row, width) in [70., 52., 84., 40.].into_iter().enumerate() {
        painter.rect_filled(part(50., 26. + 12. * row as f32, width, 4.), 2., colors.text.gamma_multiply(0.75));
    }
    let edge = if selected || response.has_focus() || response.hovered() { theme::accent() } else { theme::border() };
    painter.rect_stroke(picture, 6., Stroke::new(if selected { 2_f32 } else { 1. }, edge), StrokeKind::Outside);
    let color = if selected { theme::accent() } else { theme::text() };
    painter.text(egui::pos2(rect.left() + 2., rect.bottom() - 10.), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.), color);
    response.clicked()
}

impl Studio {
    /// Keeps what is changed outside the window too: Live ST in the ribbon and in the editor.
    pub(crate) fn preferences_tick(&mut self, ctx: &egui::Context) {
        let live = self.auto_check.enabled;
        if get().live_st != live {
            let _ = change(|p| p.live_st = live);
        }
        // The start window is a dialog of its own, in front of everything.
        if !self.start.visible && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.preferences.open(Page::General);
        }
    }

    pub(crate) fn preferences_window(&mut self, ctx: &egui::Context) {
        let Some(mut page) = self.preferences.page else { return };
        let screen = ctx.content_rect().size();
        let size = vec2((screen.x - 60.).min(900.), (screen.y - 60.).min(640.));
        let mut close = false;
        let mut leave = None;
        let frame = egui::Frame::new()
            .fill(theme::editor())
            .stroke(Stroke::new(1_f32, theme::border()))
            .corner_radius(10)
            .inner_margin(16);
        let shown = egui::Modal::new(egui::Id::unique("preferences")).frame(frame).show(ctx, |ui| {
            ui.set_width(size.x - 32.);
            ui.set_height(size.y - 32.);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Innstillinger")).size(20.).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = procerion_ui::cross(ui, tr("Close")).clicked();
                });
            });
            ui.add_space(8.);
            if let Some(error) = &self.preferences.error {
                if procerion_ui::message(ui, theme::error(), error, Some(tr("Close"))) {
                    self.preferences.error = None;
                }
                ui.add_space(4.);
            }
            let scope = ui.scope_id();
            if ui.available_width() >= 560. {
                egui::Panel::left(scope.with("preference-pages"))
                    .exact_size(190.)
                    .resizable(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 10, top: 2, bottom: 0 }))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        for one in Page::ALL {
                            if crate::page::navigation(ui, one.name(), None, page == one).clicked() {
                                page = one;
                            }
                        }
                    });
            } else {
                egui::ComboBox::from_id_salt("preference-page").selected_text(page.name()).show_ui(ui, |ui| {
                    for one in Page::ALL {
                        ui.selectable_value(&mut page, one, one.name());
                    }
                });
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 2, bottom: 0 }))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(("preferences", page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 14.);
                        ui.label(RichText::new(page.name()).size(16.).strong());
                        ui.add_space(8.);
                        match page {
                            Page::General => self.general_page(ui),
                            Page::Appearance => self.appearance_page(ui),
                            Page::Editor => self.editor_page(ui),
                            Page::Assistant => {
                                ui.label(tr("The assistant answers questions about the project and proposes changes. Its key is kept in the system's keyring."));
                                ui.add_space(8.);
                                self.assistant_settings_ui(ui);
                            }
                            Page::Extensions => {
                                if self.extensions_page(ui) {
                                    leave = Some(crate::Tab::Runtimes);
                                }
                            }
                            Page::Devices => self.device_catalog_page(ui),
                            Page::Folders => self.folders_page(ui),
                        }
                    });
                });
        });
        // Esc in a field or a list belongs to it first.
        close |= shown.should_close() || leave.is_some();
        self.preferences.page = (!close).then_some(page);
        if let Some(tab) = leave {
            self.open(tab);
        }
    }

    fn keep(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.preferences.error = Some(format("The setting could not be saved: {}", &[&error]));
        }
    }

    fn general_page(&mut self, ui: &mut egui::Ui) {
        let mut language = crate::i18n::index();
        setting(ui, tr("Language"), "", |ui| {
            egui::ComboBox::from_id_salt("preference-language").selected_text(crate::i18n::NAMES[language]).width(180.).show_ui(ui, |ui| {
                for (index, name) in crate::i18n::NAMES.into_iter().enumerate() {
                    ui.selectable_value(&mut language, index, name);
                }
            });
        });
        if language != crate::i18n::index() {
            crate::i18n::set_index(language);
            self.keep(if cfg!(test) { Ok(()) } else { crate::i18n::save_language_file().map_err(|e| e.to_string()) });
        }
        let mut start = get().start;
        setting(ui, tr("When Studio starts"), "", |ui| {
            ui.vertical(|ui| {
                ui.radio_value(&mut start, Start::Window, tr("Show the start window with templates and recent projects"));
                ui.radio_value(&mut start, Start::LastProject, tr("Open the project I worked on last"));
            });
        });
        self.keep(change(|p| p.start = start));
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tr("Theme")).strong());
        ui.add_space(4.);
        let own = theme::own_file(ui.ctx());
        let mut result = Ok(());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12., 10.);
            for one in theme::Theme::ALL {
                let selected = own.is_none() && theme::current() == one;
                if theme_card(ui, one.label(), one.sample(), selected) && !selected {
                    result = theme::select(ui.ctx(), one);
                }
            }
        });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Load theme definition…")).on_hover_text(tr("A theme.toml with your company's colours and logo")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Theme definition", &["toml"]).pick_file() {
                    result = theme::select_file(ui.ctx(), &path);
                }
            }
            if let Some(path) = &own {
                if ui.button(tr("Reload active definition")).clicked() {
                    result = theme::select_file(ui.ctx(), Path::new(path));
                }
                theme::note(ui, path);
            }
        });
        if let Some(error) = theme::startup_error(ui.ctx()) {
            ui.colored_label(theme::warning(), error);
        }
        self.keep(result);
        ui.add_space(12.);
        let now = (ui.ctx().zoom_factor() * 100.).round();
        let mut zoom = now;
        setting(ui, tr("Zoom"), tr("Ctrl and + or − anywhere in Studio does the same."), |ui| {
            egui::ComboBox::from_id_salt("preference-zoom").selected_text(format!("{now:.0} %")).show_ui(ui, |ui| {
                for value in [75., 90., 100., 110., 125., 150., 175., 200.] {
                    ui.selectable_value(&mut zoom, value, format!("{value:.0} %"));
                }
            });
        });
        if zoom != now {
            ui.ctx().set_zoom_factor(zoom / 100.);
        }
        let mut folded = crate::ribbon::folded(ui.ctx());
        setting(ui, tr("Ribbon"), "", |ui| {
            if ui.checkbox(&mut folded, tr("Show only the ribbon's tabs until one is pressed (Ctrl+F1)")).changed() {
                crate::ribbon::set_folded(ui.ctx(), folded);
            }
        });
        setting(ui, tr("Panes"), tr("Puts the project tree, the messages and the other panels back where they were from the start."), |ui| {
            if ui.button(tr("Reset the layout")).clicked() {
                self.layouts.use_workspace(crate::dock_layout::Workspace::Programming);
                self.flags_from_layout();
            }
        });
    }

    fn editor_page(&mut self, ui: &mut egui::Ui) {
        setting(ui, tr("Live ST"), tr("Checks the program and what it uses while you write, a moment after the last key. Nothing is built or uploaded."), |ui| {
            ui.checkbox(&mut self.auto_check.enabled, tr("Check while I write"));
        });
    }

    /// True when the page of extensions is wanted.
    fn extensions_page(&mut self, ui: &mut egui::Ui) -> bool {
        let open = ui.button(tr("Open the page of extensions")).clicked();
        ui.add_space(12.);
        let mut fetch = get().fetch_extensions;
        setting(ui, tr("The catalog of extensions"), tr("The catalog is read from GitHub, and nothing about you or the project is sent. Without it, press the refresh button on the page."), |ui| {
            ui.checkbox(&mut fetch, tr("Look for new extensions and versions when the page is opened"));
        });
        self.keep(change(|p| p.fetch_extensions = fetch));
        ui.label(RichText::new(tr("May change the project without asking")).strong());
        theme::note(ui, tr("Extensions and electrical drawings you have let change the project at once. All others show each proposal first."));
        ui.add_space(4.);
        let allowed = self.engineering.allowed();
        if allowed.is_empty() {
            ui.label(RichText::new(tr("None")).color(theme::muted()));
        }
        let mut stop = None;
        for (key, name) in &allowed {
            ui.horizontal(|ui| {
                if ui.button(tr("Ask again")).clicked() {
                    stop = Some(key.clone());
                }
                ui.add(egui::Label::new(name).truncate());
            });
        }
        if let Some(key) = stop {
            let result = self.engineering.trust(&key, false);
            self.keep(result);
        }
        open
    }

    fn folders_page(&mut self, ui: &mut egui::Ui) {
        let mut error = None;
        folder(ui, tr("Studio's settings and work files"), plc_studio::state::dir(), &mut error);
        let own: [(&str, Option<PathBuf>); 4] = [
            (tr("My templates"), crate::user_templates::folder()),
            (tr("My extensions"), crate::packages::user_folder()),
            (tr("My devices"), crate::device_catalog::own_folder()),
            (tr("My scope views"), crate::scope_view_templates::folder()),
        ];
        for (name, path) in own {
            if let Some(path) = path {
                folder(ui, name, &path, &mut error);
            }
        }
        if error.is_some() {
            self.preferences.error = error;
        }
        ui.add_space(8.);
        ui.label(RichText::new(tr("Build tools")).strong());
        theme::note(ui, tr("Studio fetches the ST compiler and the C++ compiler the first time a program is built, and checks them against their known SHA-256."));
        ui.add_space(4.);
        let tools = plc_studio::state::path("toolchains");
        for (name, place) in [("STruC++ 0.8.1", "strucpp-0.8.1/node_modules/strucpp"), ("Zig 0.17.1", "zig-0.17.1")] {
            ui.horizontal(|ui| {
                ui.label(name);
                if tools.join(place).is_dir() {
                    theme::pill(ui, tr("Installed"), theme::success());
                } else {
                    theme::pill(ui, tr("Fetched at the first build"), theme::muted());
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_are_read_with_the_defaults_for_what_is_missing() {
        assert_eq!(toml::from_str::<Preferences>("").unwrap(), Preferences::default());
        let text = "ribbon_folded = true\nstart = \"last-project\"\nof_a_newer_studio = 3\n";
        let read: Preferences = toml::from_str(text).unwrap();
        assert!(read.ribbon_folded && read.live_st && read.fetch_extensions);
        assert_eq!(read.start, Start::LastProject);
        assert_eq!(toml::from_str::<Preferences>(&toml::to_string(&read).unwrap()).unwrap(), read);
    }

    #[test]
    fn every_page_is_drawn_and_live_st_is_remembered() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        for page in Page::ALL {
            studio.preferences.open(page);
            for _ in 0..2 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 700.))), ..Default::default() };
                let _ = procerion_ui::preview::run(&ctx, input, |ctx| studio.preferences_window(ctx));
            }
            assert_eq!(studio.preferences.page, Some(page));
            assert_eq!(studio.preferences.error, None);
        }
        studio.auto_check.enabled = false;
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| studio.preferences_tick(ctx));
        assert!(!get().live_st);
        let _ = change(|p| *p = Preferences::default());
    }
}
