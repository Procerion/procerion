//! Read-only block help and declaration-based FBD-style previews.
use super::{Dialect, Package};
use eframe::egui;

pub(super) fn description(package: &Package, index: usize) -> String {
    let fallback = || package.manifest.description.clone();
    let Some(source) = package.sources.get(index) else {
        return fallback();
    };
    let Some(comment) = source
        .trim_start()
        .strip_prefix("(*")
        .and_then(|s| s.split_once("*)").map(|(s, _)| s))
    else {
        return fallback();
    };
    let mut lines = comment.lines();
    let first = lines.next().unwrap_or("").trim();
    let heading = if let Some((_, text)) = first.split_once("MIT.") {
        text.trim()
    } else if first.contains("MIT") {
        ""
    } else {
        first
    };
    let text = std::iter::once(heading)
        .chain(lines.map(str::trim))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        fallback()
    } else {
        text.chars().take(2400).collect()
    }
}
/// The first sentence of a block's description, over the line breaks of its source.
pub(super) fn first_sentence(description: &str) -> String {
    let text = description.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.find(". ") {
        Some(end) => text[..=end].to_owned(),
        None => text,
    }
}
#[derive(Clone)]
struct Port {
    name: String,
    datatype: String,
    section: String,
}
fn ports(source: &str, dialect: Dialect) -> Vec<Port> {
    let cursor = source.find("END_FUNCTION_BLOCK").unwrap_or(source.len());
    let cursor = source[..cursor].chars().count().saturating_sub(1);
    st_language::local_variable_info(source, cursor, dialect)
        .into_iter()
        .filter(|v| {
            matches!(
                v.section.as_str(),
                "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT"
            )
        })
        .map(|v| Port {
            name: v.name,
            datatype: v.declared_type,
            section: v.section,
        })
        .collect()
}
pub(super) fn preview(ui: &mut egui::Ui, package: &Package, index: usize, dialect: Dialect) {
    let Some(export) = package.manifest.exports.get(index) else {
        return;
    };
    let Some(source) = package.sources.get(index) else {
        return;
    };
    let key = egui::Id::unique(("library-declared-preview", &package.sha256, index, dialect == Dialect::Codesys));
    let ports = ui.ctx().data_mut(|data| {
        if let Some(ports) = data.get_temp::<Vec<Port>>(key) {
            ports
        } else {
            let value = ports(source, dialect);
            data.insert_temp(key, value.clone());
            value
        }
    });
    ui.strong(crate::i18n::tr("FBD preview"));
    crate::theme::note(ui, 
        crate::i18n::tr("Declared interface · read-only. Compiler analysis below determines supported FBD ports."),
    );
    let inputs: Vec<_> = ports.iter().filter(|p| p.section != "VAR_OUTPUT").collect();
    let outputs: Vec<_> = ports.iter().filter(|p| p.section != "VAR_INPUT").collect();
    let rows = inputs.len().max(outputs.len()).clamp(1, 16);
    egui::ScrollArea::horizontal()
        .id_salt(key.with("scroll"))
        .show(ui, |ui| {
            let width = ui.available_width().clamp(500., 760.);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(width, 54. + rows as f32 * 26.),
                egui::Sense::hover(),
            );
            let body = rect.shrink2(egui::vec2(28., 5.));
            let painter = ui.painter();
            painter.rect_filled(body, 5, crate::theme::editor());
            painter.rect_stroke(
                body,
                5,
                egui::Stroke::new(1.5_f32, crate::theme::muted()),
                egui::StrokeKind::Inside,
            );
            let header = egui::Rect::from_min_size(body.min, egui::vec2(body.width(), 30.));
            painter.rect_filled(header, 4, crate::theme::toolbar());
            painter.text(
                header.center(),
                egui::Align2::CENTER_CENTER,
                &export.name,
                egui::FontId::proportional(14.),
                crate::theme::text(),
            );
            for (left, list) in [(true, &inputs), (false, &outputs)] {
                for (row, port) in list.iter().take(16).enumerate() {
                    let y = header.bottom() + 16. + row as f32 * 26.;
                    let x = if left { body.left() } else { body.right() };
                    let point = egui::pos2(x, y);
                    let outside = point + egui::vec2(if left { -18. } else { 18. }, 0.);
                    painter.line_segment(
                        [point, outside],
                        egui::Stroke::new(1.5_f32, crate::theme::muted()),
                    );
                    painter.circle_filled(point, 3., crate::theme::accent());
                    let text = format!(
                        "{} : {}{}",
                        port.name,
                        port.datatype,
                        if port.section == "VAR_IN_OUT" {
                            " ↔"
                        } else {
                            ""
                        }
                    );
                    let half = egui::Rect::from_min_max(
                        egui::pos2(
                            if left {
                                body.left() + 8.
                            } else {
                                body.center().x + 6.
                            },
                            y - 11.,
                        ),
                        egui::pos2(
                            if left {
                                body.center().x - 6.
                            } else {
                                body.right() - 8.
                            },
                            y + 12.,
                        ),
                    );
                    painter.with_clip_rect(half).text(
                        if left {
                            half.left_center()
                        } else {
                            half.right_center()
                        },
                        if left {
                            egui::Align2::LEFT_CENTER
                        } else {
                            egui::Align2::RIGHT_CENTER
                        },
                        &text,
                        egui::FontId::proportional(12.),
                        crate::theme::text(),
                    );
                    ui.interact(half, key.with((left, row)), egui::Sense::hover())
                        .on_hover_text(format!("{} · {}", port.section, text));
                }
            }
        });
    if inputs.len().max(outputs.len()) > 16 {
        crate::theme::note(ui, 
            crate::i18n::tr("Preview shows the first 16 ports per side. Analyse interface for the complete list."),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_help_and_ports_match_the_verified_source() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/signal-processing/0.6.0/library.toml");
        let package = super::super::repository::read(&root).unwrap();
        let index = package
            .manifest
            .exports
            .iter()
            .position(|e| e.name == "FB_ANALOG_SCALE")
            .unwrap();
        let text = description(&package, index);
        assert!(text.contains("Linear REAL scaling"));
        assert!(text.contains("Valid"));
        let ports = ports(&package.sources[index], Dialect::Portable);
        assert_eq!(ports.iter().filter(|p| p.section == "VAR_INPUT").count(), 6);
        assert_eq!(
            ports.iter().filter(|p| p.section == "VAR_OUTPUT").count(),
            5
        );
        assert!(ports
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case("Raw") && p.datatype == "REAL"));
        let unusual="FUNCTION_BLOCK Example VAR_INPUT Enabled:BOOL; END_VAR 😀END_FUNCTION_BLOCK";
        assert_eq!(self::ports(unusual,Dialect::Portable).len(),1);
        let before = package.sources[index].clone();
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| preview(ui, &package, index, Dialect::Portable));
        });
        assert_eq!(package.sources[index], before);
    }
}
