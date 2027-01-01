//! Compact recent-project list for the Start workspace.
use crate::{
    icons::{self, Icon},
    theme,
};
use eframe::egui::{self, Color32, FontId, RichText, Stroke};
use std::path::{Path, PathBuf};

pub enum Request {
    /// An empty program for the Procerion runtime.
    New,
    Open,
    Project(PathBuf),
}

fn readable_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

fn folder_label(path: &Path) -> String {
    let Some(parent) = path.parent() else {
        return String::new();
    };
    let components: Vec<_> = parent
        .components()
        .filter_map(|part| {
            if let std::path::Component::Normal(name) = part {
                Some(name.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .collect();
    let end = if components.len() > 1 && components[components.len() - 2].chars().count() > 20 {
        components.len() - 1
    } else {
        components.len().saturating_sub(2)
    };
    let suffix = components[end..].join(std::path::MAIN_SEPARATOR_STR);
    if end > 0 {
        format!("…{}{suffix}", std::path::MAIN_SEPARATOR)
    } else if suffix.is_empty() {
        readable_path(parent)
    } else {
        suffix
    }
}

fn line(ui: &egui::Ui, text: &str, pos: egui::Pos2, width: f32, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(size),
        color,
        width.max(0.0),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

fn project_row(ui: &mut egui::Ui, path: &Path, index: usize) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 54.0),
        egui::Sense::click(),
    );
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let hot = response.hovered() || response.has_focus();
    let p = ui.painter();
    if index > 0 {
        p.hline(
            (rect.left() + 41.0)..=(rect.right() - 8.0),
            rect.top(),
            Stroke::new(1.0_f32, theme::border().gamma_multiply(0.6)),
        );
    }
    if hot {
        p.rect_filled(rect.shrink(1.0), 5, theme::selection());
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        egui::vec2(18.0, 18.0),
    );
    icons::paint(ui, icon, Icon::Project);
    let x = rect.left() + 41.0;
    let width = rect.right() - x - 8.0;
    line(ui, &name, egui::pos2(x, rect.top() + 8.0), width, 14.5, theme::text());
    line(ui, &folder_label(path), egui::pos2(x, rect.top() + 30.0), width, 12.0, theme::muted());
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{name}\n{}", readable_path(path)))
        .clicked()
}

/// The column's main button, as wide as the column.
fn theme_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add_sized(
        [ui.available_width(), 34.0],
        egui::Button::new(RichText::new(label).color(theme::on_accent())).fill(theme::accent()),
    )
}

pub fn show(ui: &mut egui::Ui) -> Option<Request> {
    let mut request = None;
    let (recent, missing): (Vec<_>, Vec<_>) =
        crate::recent::load().into_iter().partition(|path| path.is_file());
    ui.add_space(20.0);
    if theme_button(ui, crate::i18n::tr("New empty project"))
        .on_hover_text(crate::i18n::tr("An empty program for the Procerion runtime, ready to write in and to simulate on this PC"))
        .clicked()
    {
        request = Some(Request::New);
    }
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        icons::icon(ui, Icon::Task);
        ui.heading(crate::i18n::tr("Recent projects"));
        ui.label(
            RichText::new(recent.len().to_string())
                .small()
                .color(theme::muted()),
        );
    });
    ui.add_space(3.0);
    ui.label(
        RichText::new(crate::i18n::tr("Pick up where you left off."))
            .small()
            .color(theme::muted()),
    );
    ui.add_space(12.0);
    let max_height = (ui.available_height() - if missing.is_empty() { 64.0 } else { 94.0 }).max(100.0);
    egui::Frame::new()
        .fill(theme::editor())
        .stroke(Stroke::new(1.0_f32, theme::border()))
        .corner_radius(7)
        .inner_margin(4)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("start-recent-list")
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if recent.is_empty() {
                        ui.add_space(22.0);
                        ui.vertical_centered(|ui| {
                            icons::icon(ui, Icon::Project);
                            ui.add_space(8.0);
                            ui.label(crate::i18n::tr("No recent projects yet"));
                            ui.label(
                                RichText::new(crate::i18n::tr("Open a project or create one from a template."))
                                    .small()
                                    .color(theme::muted()),
                            );
                        });
                        ui.add_space(22.0);
                    }
                    for (index, path) in recent.iter().enumerate() {
                        ui.push_id(path, |ui| {
                            if project_row(ui, path, index) {
                                request = Some(Request::Project(path.clone()));
                            }
                        });
                    }
                });
        });
    if !missing.is_empty() {
        ui.add_space(6.0);
        // One line for files that were moved or deleted, or whose drive is not connected now.
        let places: Vec<_> = missing.iter().map(|path| readable_path(path)).collect();
        ui.horizontal_wrapped(|ui| {
            theme::note(ui, crate::i18n::format("{} not found", &[&missing.len().to_string()]))
                .on_hover_text(places.join("\n"));
            if ui
                .small_button(crate::i18n::tr("Remove from the list"))
                .on_hover_text(places.join("\n"))
                .clicked()
            {
                let _ = crate::recent::forget(&missing);
            }
        });
    }
    ui.add_space(12.0);
    if ui
        .add_sized(
            [ui.available_width(), 34.0],
            egui::Button::new(crate::i18n::tr("Open project…")),
        )
        .clicked()
    {
        request = Some(Request::Open);
    }
    request
}
