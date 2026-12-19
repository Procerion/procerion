//! Compact recent-project list for the Start workspace.
use crate::{
    icons::{self, Icon},
    theme,
};
use eframe::egui::{self, Color32, FontId, RichText, Stroke};
use std::path::{Path, PathBuf};

pub enum Request {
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
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

fn project_row(ui: &mut egui::Ui, path: &Path, index: usize) -> bool {
    let exists = path.is_file();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), if exists { 64.0 } else { 80.0 }),
        if exists {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let hovered = exists && response.hovered();
    let focused = exists && response.has_focus();
    let p = ui.painter();
    if hovered || focused {
        p.rect_filled(rect.shrink(1.0), 5, theme::selection());
    }
    if focused {
        p.rect_stroke(
            rect.shrink(1.0),
            5,
            Stroke::new(1.5_f32, theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect =
        egui::Rect::from_min_size(rect.min + egui::vec2(11.0, 19.0), egui::vec2(19.0, 23.0));
    p.rect_filled(icon_rect.expand(5.0), 5, theme::toolbar());
    icons::paint(ui, icon_rect.shrink(1.0), Icon::Program);
    let x = rect.left() + 45.0;
    let width = rect.right() - x - 26.0;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    line(
        ui,
        &name,
        egui::pos2(x, rect.top() + 11.0),
        width,
        15.0,
        if exists {
            theme::text()
        } else {
            theme::muted()
        },
    );
    line(
        ui,
        &folder_label(path),
        egui::pos2(x, rect.top() + 34.0),
        width,
        12.0,
        theme::muted(),
    );
    if !exists {
        line(
            ui,
            crate::i18n::tr("File unavailable"),
            egui::pos2(x, rect.top() + 54.0),
            width,
            11.0,
            theme::error(),
        );
    }
    if hovered || focused {
        let c = egui::pos2(rect.right() - 14.0, rect.center().y);
        p.line_segment(
            [c + egui::vec2(-3.0, -4.0), c + egui::vec2(1.0, 0.0)],
            Stroke::new(1.2_f32, theme::muted()),
        );
        p.line_segment(
            [c + egui::vec2(1.0, 0.0), c + egui::vec2(-3.0, 4.0)],
            Stroke::new(1.2_f32, theme::muted()),
        );
    }
    if index > 0 {
        p.line_segment(
            [
                egui::pos2(x, rect.top()),
                egui::pos2(rect.right() - 10.0, rect.top()),
            ],
            Stroke::new(1.0_f32, theme::border()),
        );
    }
    let tooltip = format!("{}\n{}", name, readable_path(path));
    if exists {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip)
            .clicked()
    } else {
        response.on_hover_text(crate::i18n::format("{}\nThe file cannot currently be found.", &[&tooltip.to_string()]));
        false
    }
}

pub fn show(ui: &mut egui::Ui) -> Option<Request> {
    let mut request = None;
    let recent = crate::recent::load();
    ui.add_space(20.0);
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
    let max_height = (ui.available_height() - 92.0).max(100.0);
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
    ui.add_space(12.0);
    if ui
        .add_sized(
            [ui.available_width(), 34.0],
            egui::Button::new(crate::i18n::tr("Open project …")),
        )
        .clicked()
    {
        request = Some(Request::Open);
    }
    ui.add_space(5.0);
    ui.label(
        RichText::new(crate::i18n::tr("Full location is shown on hover."))
            .small()
            .color(theme::muted()),
    );
    request
}
