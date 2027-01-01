//! Non-editing editor guides drawn from laid-out glyph geometry.
use eframe::egui;

fn guide_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(49, 65, 77)
    } else {
        egui::Color32::from_rgb(195, 204, 211)
    }
}
fn line_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(22, 32, 41)
    } else {
        egui::Color32::from_rgb(234, 241, 247)
    }
}
pub fn paint(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    backdrop: egui::layers::ShapeIdx,
    guides: bool,
    current_line: bool,
) {
    let clip = ui.clip_rect().intersect(output.text_clip_rect);
    if !clip.is_positive() {
        return;
    }
    let dark = ui.visuals().dark_mode;
    if current_line && output.response.has_focus() {
        if let Some(range) = output.cursor_range {
            let caret = output
                .galley
                .pos_from_cursor(range.primary)
                .translate(output.galley_pos.to_vec2());
            let rect = egui::Rect::from_min_max(
                egui::pos2(clip.left(), caret.top()),
                egui::pos2(clip.right(), caret.bottom()),
            )
            .intersect(clip);
            if rect.is_positive() {
                // The reserved shape precedes the text and selection in paint order.
                ui.painter().set(
                    backdrop,
                    egui::Shape::rect_filled(rect, 0., line_color(dark)),
                );
            }
        }
    }
    if !guides {
        return;
    }
    let painter = ui.painter().with_clip_rect(clip);
    for row in &output.galley.rows {
        let rect = row.rect().translate(output.galley_pos.to_vec2());
        if rect.bottom() < clip.top() {
            continue;
        }
        if rect.top() > clip.bottom() {
            break;
        }
        let mut column = 0;
        let mut group_x = output.galley_pos.x;
        for glyph in row
            .glyphs
            .iter()
            .take_while(|glyph| matches!(glyph.chr, ' ' | '\t'))
        {
            if column % 4 == 0 {
                group_x = output.galley_pos.x + glyph.pos.x + 0.5;
            }
            if group_x > clip.right() {
                break;
            }
            column = if glyph.chr == '\t' {
                (column / 4 + 1) * 4
            } else {
                column + 1
            };
            if column % 4 == 0 && group_x >= clip.left() {
                painter.line_segment(
                    [
                        egui::pos2(group_x, rect.top().max(clip.top())),
                        egui::pos2(group_x, rect.bottom().min(clip.bottom())),
                    ],
                    egui::Stroke::new(1_f32, guide_color(dark)),
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guides_and_active_line_are_clipped_nonediting_and_can_be_hidden() {
        let ctx = egui::Context::default();
        let original = "VAR\n    Måling : BOOL;\n\tFlag : BOOL;\n        Nested : BOOL;\nEND_VAR";
        let mut source = original.to_owned();
        let mut render = |guides, active| {
            procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 300.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id("guides-test");
                        ui.memory_mut(|memory| memory.request_focus(id));
                        let backdrop = ui.painter().add(egui::Shape::Noop);
                        let output = egui::TextEdit::multiline(&mut source)
                            .id(id)
                            .code_editor()
                            .font(egui::FontId::monospace(14.))
                            .show(ui);
                        paint(ui, &output, backdrop, guides, active);
                    });
                },
            )
        };
        let output = render(true, true);
        let lines: Vec<_> = output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::LineSegment {stroke, ..} if stroke.color == guide_color(true))).collect();
        assert!(lines.len() >= 4);
        for shape in lines {
            if let egui::Shape::LineSegment { points, .. } = &shape.shape {
                assert!(shape.clip_rect.contains(points[0]));
                assert!(shape.clip_rect.contains(points[1]));
            }
        }
        let background = output.shapes.iter().position(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.fill == line_color(true))).unwrap();
        let text = output
            .shapes
            .iter()
            .position(|shape| matches!(&shape.shape, egui::Shape::Text(_)))
            .unwrap();
        assert!(background < text);
        let hidden = render(false, false);
        assert!(!hidden.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::LineSegment {stroke, ..} if stroke.color == guide_color(true))));
        assert!(!hidden.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.fill == line_color(true))
        ));
        assert_eq!(source, original);
    }
}
