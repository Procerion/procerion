//! Original, code-native line icons. No external artwork or icon font required.
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

#[derive(Clone, Copy)]
pub enum Icon {
    Project,
    Device,
    Program,
    Library,
    Task,
    Io,
    Catalog,
    Link,
    Plus,
    /// A POU in Structured Text: a page with text lines.
    St,
    /// A POU in Function Block Diagram: a block with inputs and an output.
    Fbd,
    /// A POU in Ladder Diagram: two rails with a contact.
    Ld,
    /// A Global Variable List: a globe, as in other IEC 61131-3 tools.
    Gvl,
    /// A Data Unit Type: a structure with fields.
    Dut,
    /// An interface: a circle on a stem, as in UML (0.999.168).
    Interface,
    /// A class: a box in three parts (name, variables, methods), as in UML (0.999.181).
    Class,
    /// A method: brackets around an arrow.
    Method,
    /// A property: a value in a box with a dot to read and write it.
    Property,
    /// A trace: a screen with a pulse on it (0.999.192).
    Trace,
    /// A symbol configuration: a list with a key (0.999.193).
    Symbols,
    Recipe,
    Alarm,
    /// Data sources: a cloud with an arrow down (0.999.249).
    DataSource,
    /// Home Assistant under the data sources: a house (0.999.289).
    HomeAssistant,
    /// The black box: a cylinder, as the scope's button (0.999.204).
    BlackBox,
    /// The settings of a device: three sliders (0.999.363).
    Settings,
}

/// The tree icon of a program object: GVL and DUT by kind, POUs by language.
pub fn object(kind: crate::objects::Kind, language: crate::objects::Language) -> Icon {
    use crate::objects::{Kind, Language};
    match (kind, language) {
        (Kind::Gvl, _) => Icon::Gvl,
        (Kind::Dut, _) => Icon::Dut,
        (Kind::Interface, _) => Icon::Interface,
        (Kind::Class, _) => Icon::Class,
        (Kind::Method, _) => Icon::Method,
        (Kind::Property, _) => Icon::Property,
        (_, Language::St) => Icon::St,
        (_, Language::Fbd) => Icon::Fbd,
        (_, Language::Ld) => Icon::Ld,
        _ => Icon::Program,
    }
}
pub fn icon(ui: &mut egui::Ui, kind: Icon) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(17.0, 18.0), egui::Sense::hover());
    paint(ui, rect.shrink(2.0), kind);
}
pub fn paint(ui: &egui::Ui, rect: Rect, kind: Icon) {
    paint_on(ui.painter(), rect, kind);
}
/// The icon on a painter of the caller's, such as a dimmed one for a command that is off.
pub fn paint_on(p: &egui::Painter, rect: Rect, kind: Icon) {
    let color = match kind {
        Icon::Project | Icon::Catalog | Icon::Plus => super::theme::accent(),
        Icon::Device | Icon::Link => if crate::theme::light() { crate::theme::wire() } else { Color32::from_rgb(114, 177, 190) },
        Icon::Program | Icon::St | Icon::Fbd | Icon::Ld => if crate::theme::light() { crate::theme::info() } else { Color32::from_rgb(158, 174, 219) },
        Icon::Gvl => if crate::theme::light() { Color32::from_rgb(150, 92, 20) } else { Color32::from_rgb(222, 178, 112) },
        Icon::Dut | Icon::Interface | Icon::Class => if crate::theme::light() { Color32::from_rgb(110, 65, 138) } else { Color32::from_rgb(196, 160, 214) },
        Icon::Method | Icon::Property => if crate::theme::light() { crate::theme::info() } else { Color32::from_rgb(158, 174, 219) },
        Icon::Alarm => crate::theme::warning(),
        Icon::Library => if crate::theme::light() { Color32::from_rgb(110, 65, 138) } else { Color32::from_rgb(172, 160, 193) },
        Icon::Task | Icon::Io | Icon::Trace | Icon::Symbols | Icon::Recipe | Icon::BlackBox | Icon::DataSource | Icon::HomeAssistant | Icon::Settings => if crate::theme::light() { Color32::from_rgb(55, 106, 48) } else { Color32::from_rgb(162, 187, 143) },
    };
    let stroke = Stroke::new(1.3_f32, color);
    let pt = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    let line = |a, b| {
        p.line_segment([a, b], stroke);
    };
    match kind {
        Icon::Project => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.0, 0.27), pt(1.0, 0.92)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(pt(0.0, 0.27), pt(0.0, 0.1));
            line(pt(0.0, 0.1), pt(0.4, 0.1));
            line(pt(0.4, 0.1), pt(0.6, 0.27));
        }
        Icon::Device => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.15, 0.0), pt(0.85, 1.0)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            for y in [0.25, 0.55, 0.78] {
                line(pt(0.32, y), pt(0.67, y));
            }
            p.circle_filled(pt(0.32, 0.25), 1.4, color);
        }
        Icon::Program => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.12, 0.0), pt(0.9, 1.0)),
                1,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(pt(0.42, 0.3), pt(0.25, 0.5));
            line(pt(0.25, 0.5), pt(0.42, 0.7));
            line(pt(0.62, 0.3), pt(0.79, 0.5));
            line(pt(0.79, 0.5), pt(0.62, 0.7));
        }
        Icon::Library => {
            for x in [0.05, 0.39, 0.73] {
                p.rect_stroke(
                    Rect::from_min_max(pt(x, 0.15), pt(x + 0.23, 0.95)),
                    1,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Task => {
            p.circle_stroke(rect.center(), rect.width() * 0.45, stroke);
            line(pt(0.5, 0.2), pt(0.5, 0.5));
            line(pt(0.5, 0.5), pt(0.75, 0.6));
        }
        Icon::Io => {
            for y in [0.15, 0.5, 0.85] {
                p.circle_stroke(pt(0.15, y), 1.6, stroke);
                line(pt(0.33, y), pt(0.9, y));
            }
        }
        Icon::Catalog => {
            for x in [0.0, 0.57] {
                for y in [0.05, 0.59] {
                    p.rect_stroke(
                        Rect::from_min_max(pt(x, y), pt(x + 0.4, y + 0.35)),
                        1,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        Icon::Link => {
            p.circle_stroke(pt(0.25, 0.5), rect.width() * 0.23, stroke);
            p.circle_stroke(pt(0.75, 0.5), rect.width() * 0.23, stroke);
            line(pt(0.35, 0.5), pt(0.65, 0.5));
        }
        Icon::Settings => {
            for (y, x) in [(0.18, 0.7), (0.5, 0.3), (0.82, 0.6)] {
                line(pt(0.02, y), pt(0.98, y));
                p.circle_filled(pt(x, y), rect.width() * 0.13, color);
            }
        }
        Icon::Plus => {
            line(pt(0.5, 0.1), pt(0.5, 0.9));
            line(pt(0.1, 0.5), pt(0.9, 0.5));
        }
        Icon::St => {
            p.add(egui::Shape::closed_line(
                vec![pt(0.12, 0.0), pt(0.62, 0.0), pt(0.9, 0.28), pt(0.9, 1.0), pt(0.12, 1.0)],
                stroke,
            ));
            line(pt(0.62, 0.0), pt(0.62, 0.28));
            line(pt(0.62, 0.28), pt(0.9, 0.28));
            for (y, end) in [(0.48, 0.72), (0.66, 0.6), (0.84, 0.72)] {
                line(pt(0.28, y), pt(end, y));
            }
        }
        Icon::Fbd => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.3, 0.08), pt(0.72, 0.92)),
                1,
                stroke,
                egui::StrokeKind::Inside,
            );
            for y in [0.32, 0.68] {
                line(pt(0.0, y), pt(0.3, y));
            }
            line(pt(0.72, 0.5), pt(1.0, 0.5));
        }
        Icon::Ld => {
            line(pt(0.04, 0.0), pt(0.04, 1.0));
            line(pt(0.96, 0.0), pt(0.96, 1.0));
            line(pt(0.04, 0.5), pt(0.38, 0.5));
            line(pt(0.62, 0.5), pt(0.96, 0.5));
            line(pt(0.38, 0.25), pt(0.38, 0.75));
            line(pt(0.62, 0.25), pt(0.62, 0.75));
        }
        Icon::Gvl => {
            let center = rect.center();
            let radius = rect.width().min(rect.height()) * 0.47;
            p.circle_stroke(center, radius, stroke);
            p.line_segment([center - egui::vec2(radius, 0.0), center + egui::vec2(radius, 0.0)], stroke);
            let meridian = (0..=16)
                .map(|step| {
                    let angle = std::f32::consts::PI * step as f32 / 16.0;
                    center + egui::vec2(radius * 0.45 * angle.sin(), -radius * angle.cos())
                })
                .collect::<Vec<_>>();
            let mirrored = meridian.iter().map(|q| Pos2::new(2.0 * center.x - q.x, q.y)).collect();
            p.add(egui::Shape::line(meridian, stroke));
            p.add(egui::Shape::line(mirrored, stroke));
        }
        Icon::Interface => {
            p.circle_stroke(pt(0.5, 0.3), rect.width().min(rect.height()) * 0.26, stroke);
            line(pt(0.5, 0.56), pt(0.5, 1.0));
            line(pt(0.22, 1.0), pt(0.78, 1.0));
        }
        Icon::Class => {
            p.rect_stroke(Rect::from_min_max(pt(0.1, 0.06), pt(0.9, 0.94)), 1, stroke, egui::StrokeKind::Inside);
            line(pt(0.1, 0.34), pt(0.9, 0.34));
            line(pt(0.1, 0.62), pt(0.9, 0.62));
            line(pt(0.3, 0.2), pt(0.7, 0.2));
            line(pt(0.24, 0.48), pt(0.6, 0.48));
            line(pt(0.24, 0.78), pt(0.7, 0.78));
        }
        Icon::Method => {
            for (x, dx) in [(0.12, 0.14), (0.88, -0.14)] {
                line(pt(x + dx, 0.08), pt(x, 0.08));
                line(pt(x, 0.08), pt(x, 0.92));
                line(pt(x, 0.92), pt(x + dx, 0.92));
            }
            line(pt(0.32, 0.5), pt(0.68, 0.5));
            line(pt(0.68, 0.5), pt(0.52, 0.34));
            line(pt(0.68, 0.5), pt(0.52, 0.66));
        }
        Icon::Symbols => {
            for (i, y) in [0.22, 0.42, 0.62].into_iter().enumerate() {
                p.circle_filled(pt(0.1, y), 1.2, color);
                line(pt(0.22, y), pt(if i == 1 { 0.55 } else { 0.7 }, y));
            }
            p.circle_stroke(pt(0.72, 0.74), 2.6, stroke);
            line(pt(0.8, 0.8), pt(0.96, 0.96));
        }
        Icon::Alarm => {
            let bell = [pt(0.22, 0.74), pt(0.3, 0.62), pt(0.3, 0.38), pt(0.4, 0.2), pt(0.5, 0.16), pt(0.6, 0.2), pt(0.7, 0.38), pt(0.7, 0.62), pt(0.78, 0.74)];
            for pair in bell.windows(2) {
                line(pair[0], pair[1]);
            }
            line(pt(0.22, 0.74), pt(0.78, 0.74));
            p.circle_filled(pt(0.5, 0.86), 1.6, color);
            line(pt(0.5, 0.06), pt(0.5, 0.16));
        }
        Icon::Recipe => {
            p.rect_stroke(Rect::from_min_max(pt(0.08, 0.06), pt(0.92, 0.94)), 2, stroke, egui::StrokeKind::Inside);
            line(pt(0.08, 0.3), pt(0.92, 0.3));
            line(pt(0.38, 0.06), pt(0.38, 0.94));
            line(pt(0.08, 0.54), pt(0.92, 0.54));
            line(pt(0.08, 0.76), pt(0.92, 0.76));
        }
        Icon::DataSource => {
            let cloud = [pt(0.2, 0.5), pt(0.1, 0.4), pt(0.14, 0.28), pt(0.28, 0.24), pt(0.38, 0.12), pt(0.56, 0.1), pt(0.68, 0.2), pt(0.84, 0.22), pt(0.92, 0.36), pt(0.84, 0.5)];
            for pair in cloud.windows(2) {
                line(pair[0], pair[1]);
            }
            line(pt(0.2, 0.5), pt(0.36, 0.5));
            line(pt(0.64, 0.5), pt(0.84, 0.5));
            line(pt(0.5, 0.36), pt(0.5, 0.9));
            line(pt(0.36, 0.76), pt(0.5, 0.9));
            line(pt(0.64, 0.76), pt(0.5, 0.9));
        }
        Icon::HomeAssistant => {
            let house = [pt(0.16, 0.9), pt(0.16, 0.46), pt(0.5, 0.12), pt(0.84, 0.46), pt(0.84, 0.9), pt(0.16, 0.9)];
            for pair in house.windows(2) {
                line(pair[0], pair[1]);
            }
            line(pt(0.06, 0.56), pt(0.16, 0.46));
            line(pt(0.84, 0.46), pt(0.94, 0.56));
            p.rect_stroke(Rect::from_min_max(pt(0.42, 0.58), pt(0.58, 0.9)), 1, stroke, egui::StrokeKind::Inside);
        }
        Icon::BlackBox => {
            crate::scope_icons::paint(p, rect, crate::scope_icons::Glyph::BlackBox, color);
        }
        Icon::Trace => {
            p.rect_stroke(Rect::from_min_max(pt(0.04, 0.14), pt(0.96, 0.86)), 2, stroke, egui::StrokeKind::Inside);
            let wave = [pt(0.14, 0.62), pt(0.34, 0.62), pt(0.42, 0.3), pt(0.52, 0.72), pt(0.6, 0.48), pt(0.86, 0.48)];
            for pair in wave.windows(2) {
                line(pair[0], pair[1]);
            }
        }
        Icon::Property => {
            p.rect_stroke(Rect::from_min_max(pt(0.08, 0.2), pt(0.92, 0.8)), 2, stroke, egui::StrokeKind::Inside);
            p.circle_filled(pt(0.32, 0.5), 1.6, color);
            line(pt(0.48, 0.5), pt(0.78, 0.5));
        }
        Icon::Dut => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.05, 0.08), pt(0.95, 0.92)),
                1,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(pt(0.05, 0.34), pt(0.95, 0.34));
            for y in [0.53, 0.73] {
                p.circle_filled(pt(0.24, y), 1.0, color);
                line(pt(0.38, y), pt(0.8, y));
            }
        }
    }
}

/// Font-independent toolbar glyphs with accessible text and tooltips.
pub fn tool(ui: &mut egui::Ui, enabled: bool, kind: &str, tip: &str) -> egui::Response {
    glyph_button(ui, enabled, false, kind, tip)
}

/// A toolbar glyph that shows an on/off state (drawn as selected while on).
pub fn tool_toggle(ui: &mut egui::Ui, enabled: bool, on: bool, kind: &str, tip: &str) -> egui::Response {
    glyph_button(ui, enabled, on, kind, tip)
}

/// Where the toolbar glyph named `tip` was drawn last, for tests that click it.
#[cfg(test)]
pub fn tool_position(ctx: &egui::Context, tip: &str) -> Option<Pos2> {
    ctx.data(|data| data.get_temp::<Rect>(egui::Id::new(("tool", tip.to_owned())))).map(|rect| rect.center())
}

fn glyph_button(ui: &mut egui::Ui, enabled: bool, selected: bool, kind: &str, tip: &str) -> egui::Response {
    {
        // Added straight to the Ui, not inside a child Ui: a child Ui is placed before its size
        // is known, so wrapped toolbars could not break the line and grew past the panel.
        // Flat until the pointer is over it, so a toolbar reads as glyphs and not as boxes.
        let background = ui.painter().add(egui::Shape::Noop);
        let r = ui.add_enabled(
            enabled,
            egui::Button::new("").frame(false).min_size(egui::vec2(26., 26.)),
        );
        let fill = if selected {
            Some(crate::theme::selection())
        } else if enabled && (r.hovered() || r.has_focus()) {
            Some(crate::theme::text().gamma_multiply(if r.is_pointer_button_down_on() { 0.18 } else { 0.1 }))
        } else {
            None
        };
        if let Some(fill) = fill {
            ui.painter().set(background, egui::Shape::rect_filled(r.rect, 4., fill));
        }
        let color = if enabled {
            ui.style().interact(&r).fg_stroke.color
        } else {
            ui.visuals().widgets.noninteractive.fg_stroke.color.gamma_multiply(0.45)
        };
        paint_glyph(ui.painter(), r.rect.shrink(6.), kind, color);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("tool", tip.to_owned())), r.rect));
        r
    }
    .on_hover_text(crate::i18n::tr(tip))
}

/// Paints a toolbar glyph into `rect`.
pub fn paint_glyph(p: &egui::Painter, rect: Rect, kind: &str, color: Color32) {
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let stroke = Stroke::new(1.5_f32, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    match kind {
        "stop" => {
            p.rect_stroke(Rect::from_min_max(pt(0.08, 0.08), pt(0.92, 0.92)), 1, stroke, egui::StrokeKind::Inside);
        }
        "screen" => {
            p.rect_stroke(Rect::from_min_max(pt(0., 0.08), pt(1., 0.72)), 1, stroke, egui::StrokeKind::Inside);
            line((0.5, 0.72), (0.5, 0.95));
            line((0.25, 0.95), (0.75, 0.95));
        }
        "check" => {
            p.rect_stroke(Rect::from_min_max(pt(0., 0.), pt(1., 1.)), 1, stroke, egui::StrokeKind::Inside);
            line((0.22, 0.52), (0.44, 0.75));
            line((0.44, 0.75), (0.8, 0.25));
        }
        "pane-left" | "pane-right" | "pane-bottom" | "split-right" | "split-down" => {
            p.rect_stroke(Rect::from_min_max(pt(0., 0.08), pt(1., 0.92)), 1, stroke, egui::StrokeKind::Inside);
            match kind {
                "pane-left" => line((0.32, 0.08), (0.32, 0.92)),
                "pane-right" => line((0.68, 0.08), (0.68, 0.92)),
                "pane-bottom" => line((0., 0.62), (1., 0.62)),
                "split-right" => line((0.5, 0.08), (0.5, 0.92)),
                _ => line((0., 0.5), (1., 0.5)),
            }
        }
        "chat" => {
            p.add(egui::Shape::closed_line(
                vec![pt(0., 0.08), pt(1., 0.08), pt(1., 0.7), pt(0.5, 0.7), pt(0.25, 0.98), pt(0.25, 0.7), pt(0., 0.7)],
                stroke,
            ));
        }
        "help" => {
            p.circle_stroke(pt(0.5, 0.5), rect.width() * 0.5, stroke);
            p.text(pt(0.5, 0.5), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(rect.height() * 0.8), color);
        }
        "disclosure-right" => {
            line((0.3, 0.1), (0.75, 0.5));
            line((0.75, 0.5), (0.3, 0.9));
        }
        "disclosure-left" => {
            line((0.7, 0.1), (0.25, 0.5));
            line((0.25, 0.5), (0.7, 0.9));
        }
        "disclosure-down" => {
            line((0.1, 0.3), (0.5, 0.75));
            line((0.5, 0.75), (0.9, 0.3));
        }
        "collapse" | "expand" => {
            let direction = if kind == "expand" { -1. } else { 1. };
            for (y, sign) in [(0.1, direction), (0.9, -direction)] {
                line((0.15, y), (0.5, y + 0.25 * sign));
                line((0.5, y + 0.25 * sign), (0.85, y));
            }
        }
        "find" => {
            p.circle_stroke(pt(0.4, 0.4), rect.width() * 0.35, stroke);
            line((0.65, 0.65), (1., 1.));
        }
        "refresh" => {
            let points = (0..=20)
                .map(|step| {
                    let angle = 0.65 + step as f32 * 4.95 / 20.;
                    pt(0.5 + 0.43 * angle.cos(), 0.5 + 0.43 * angle.sin())
                })
                .collect();
            p.add(egui::Shape::line(points, stroke));
            let end = 5.6_f32;
            let x = 0.5 + 0.43 * end.cos();
            let y = 0.5 + 0.43 * end.sin();
            line((x, y), (x - 0.27, y - 0.03));
            line((x, y), (x - 0.02, y - 0.27));
        }
        "undo" | "redo" => {
            let flip = if kind == "undo" { 0. } else { 1. };
            line((flip, 0.3), (1. - flip, 0.3));
            line((1. - flip, 0.3), (1. - flip, 0.9));
            line((flip, 0.3), (0.5, 0.));
            line((flip, 0.3), (0.5, 0.6));
        }
        "grid" | "snap" => {
            for v in [0., 0.5, 1.] {
                line((v, 0.), (v, 1.));
                line((0., v), (1., v));
            }
        }
        "cancel" => {
            line((0., 0.), (1., 1.));
            line((1., 0.), (0., 1.));
        }
        "cut" => {
            p.circle_stroke(pt(0.2, 0.8), rect.width() * 0.18, stroke);
            p.circle_stroke(pt(0.8, 0.8), rect.width() * 0.18, stroke);
            line((0.3, 0.65), (0.9, 0.));
            line((0.7, 0.65), (0.1, 0.));
        }
        "focus" => {
            for (x, y, dx, dy) in [
                (0., 0., 1., 1.),
                (1., 0., -1., 1.),
                (0., 1., 1., -1.),
                (1., 1., -1., -1.),
            ] {
                line((x, y), (x + dx * 0.3, y));
                line((x, y), (x, y + dy * 0.3));
            }
            p.circle_filled(pt(0.5, 0.5), 1.5, stroke.color);
        }
        "references" => {
            p.circle_stroke(pt(0.25, 0.5), rect.width() * 0.25, stroke);
            p.circle_stroke(pt(0.75, 0.5), rect.width() * 0.25, stroke);
            line((0.25, 0.5), (0.75, 0.5));
        }
        "diagnostics" => {
            p.circle_stroke(pt(0.5, 0.5), rect.width() * 0.5, stroke);
            line((0.5, 0.2), (0.5, 0.55));
            p.circle_filled(pt(0.5, 0.8), 1., stroke.color);
        }
        "preview" => {
            line((0., 0.5), (0.25, 0.));
            line((0.25, 0.), (0.75, 0.));
            line((0.75, 0.), (1., 0.5));
            line((1., 0.5), (0.75, 1.));
            line((0.75, 1.), (0.25, 1.));
            line((0.25, 1.), (0., 0.5));
            p.circle_stroke(pt(0.5, 0.5), 2., stroke);
        }
        "step" | "macro-in" | "macro-out" => {
            p.rect_stroke(Rect::from_min_max(pt(0.1, 0.2), pt(0.9, 0.8)), 1, stroke, egui::StrokeKind::Inside);
            match kind {
                "macro-in" => {
                    line((0.5, 0.), (0.5, 0.6));
                    line((0.5, 0.6), (0.32, 0.42));
                    line((0.5, 0.6), (0.68, 0.42));
                }
                "macro-out" => {
                    line((0.5, 0.6), (0.5, 0.));
                    line((0.5, 0.), (0.32, 0.18));
                    line((0.5, 0.), (0.68, 0.18));
                }
                _ => {
                    line((0.5, 0.), (0.5, 0.2));
                    line((0.5, 0.8), (0.5, 1.));
                }
            }
        }
        "transition" => {
            line((0.5, 0.), (0.5, 1.));
            line((0.2, 0.5), (0.8, 0.5));
        }
        "network" => {
            // A rung between its rails, and a plus for the new one.
            line((0., 0.), (0., 1.));
            line((1., 0.), (1., 0.5));
            line((0., 0.3), (1., 0.3));
            line((0.7, 0.6), (0.7, 1.));
            line((0.5, 0.8), (0.9, 0.8));
        }
        "contact-no" | "contact-nc" => {
            line((0., 0.5), (0.33, 0.5));
            line((0.67, 0.5), (1., 0.5));
            line((0.33, 0.12), (0.33, 0.88));
            line((0.67, 0.12), (0.67, 0.88));
            if kind == "contact-nc" {
                line((0.2, 0.95), (0.8, 0.05));
            }
        }
        "branch" => {
            line((0., 0.2), (1., 0.2));
            line((0.2, 0.2), (0.2, 0.8));
            line((0.2, 0.8), (0.8, 0.8));
            line((0.8, 0.8), (0.8, 0.2));
        }
        "pin-in" | "pin-out" => {
            let (box_left, wire) = if kind == "pin-in" { (0., (0.6, 1.)) } else { (0.4, (0., 0.4)) };
            p.rect_stroke(Rect::from_min_max(pt(box_left, 0.2), pt(box_left + 0.6, 0.8)), 1, stroke, egui::StrokeKind::Inside);
            line((wire.0, 0.5), (wire.1, 0.5));
        }
        "gate-and" | "gate-or" | "gate-not" | "block" | "compare" | "counter" => {
            p.rect_stroke(Rect::from_min_max(pt(0., 0.), pt(1., 1.)), 1, stroke, egui::StrokeKind::Inside);
            let text = match kind {
                "gate-and" => "&",
                "gate-or" => "≥1",
                "gate-not" => "1",
                "compare" => ">",
                "counter" => "+1",
                _ => "FB",
            };
            p.text(pt(0.5, 0.5), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(rect.height() * 0.62), color);
        }
        "timer" => {
            p.circle_stroke(pt(0.5, 0.5), rect.width() * 0.5, stroke);
            line((0.5, 0.5), (0.5, 0.2));
            line((0.5, 0.5), (0.72, 0.6));
        }
        "feedback" => {
            line((0., 0.2), (1., 0.2));
            line((1., 0.2), (1., 0.8));
            line((1., 0.8), (0., 0.8));
            line((0., 0.8), (0.3, 0.5));
        }
        "move-up" | "move-down" => {
            let up = kind == "move-up";
            let tip = if up { 0. } else { 1. };
            let tail = 1. - tip;
            line((0.5, tail), (0.5, tip));
            line((0.5, tip), (0., 0.5));
            line((0.5, tip), (1., 0.5));
        }
        "delete" => {
            line((0., 0.2), (1., 0.2));
            line((0.3, 0.), (0.7, 0.));
            line((0.15, 0.2), (0.25, 1.));
            line((0.25, 1.), (0.75, 1.));
            line((0.75, 1.), (0.85, 0.2));
            line((0.4, 0.4), (0.4, 0.8));
            line((0.6, 0.4), (0.6, 0.8));
        }
        "play" => {
            p.add(egui::Shape::convex_polygon(
                vec![pt(0.2, 0.), pt(0.95, 0.5), pt(0.2, 1.)],
                stroke.color,
                Stroke::NONE,
            ));
        }
        "pause" => {
            let bar = Stroke::new(3_f32, stroke.color);
            p.line_segment([pt(0.3, 0.05), pt(0.3, 0.95)], bar);
            p.line_segment([pt(0.7, 0.05), pt(0.7, 0.95)], bar);
        }
        "read-once" => {
            line((0.5, 0.), (0.5, 0.7));
            line((0.5, 0.7), (0.2, 0.4));
            line((0.5, 0.7), (0.8, 0.4));
            line((0.1, 1.), (0.9, 1.));
        }
        "export" => {
            line((0., 0.55), (0., 1.));
            line((0., 1.), (1., 1.));
            line((1., 1.), (1., 0.55));
            line((0.5, 0.75), (0.5, 0.));
            line((0.5, 0.), (0.2, 0.3));
            line((0.5, 0.), (0.8, 0.3));
        }
        "symbols" => {
            for (outer, inner, tip) in [(0.35, 0.2, 0.), (0.65, 0.8, 1.)] {
                line((outer, 0.), (inner, 0.1));
                line((inner, 0.1), (inner, 0.4));
                line((inner, 0.4), (tip, 0.5));
                line((tip, 0.5), (inner, 0.6));
                line((inner, 0.6), (inner, 0.9));
                line((inner, 0.9), (outer, 1.));
            }
        }
        "force" => {
            let points = [(0.65, 0.), (0.2, 0.58), (0.5, 0.58), (0.35, 1.), (0.8, 0.42), (0.5, 0.42), (0.65, 0.)];
            p.add(egui::Shape::line(points.iter().map(|&(x, y)| pt(x, y)).collect(), stroke));
        }
        "graph" => {
            line((0., 0.), (0., 1.));
            line((0., 1.), (1., 1.));
            line((0.15, 0.75), (0.4, 0.35));
            line((0.4, 0.35), (0.65, 0.6));
            line((0.65, 0.6), (1., 0.1));
        }
        "pop-out" => {
            line((0.45, 0.15), (0., 0.15));
            line((0., 0.15), (0., 1.));
            line((0., 1.), (0.85, 1.));
            line((0.85, 1.), (0.85, 0.55));
            line((0.4, 0.6), (1., 0.));
            line((1., 0.), (0.6, 0.));
            line((1., 0.), (1., 0.4));
        }
        "upload" => {
            line((0.5, 1.), (0.5, 0.));
            line((0.5, 0.), (0., 0.5));
            line((0.5, 0.), (1., 0.5));
        }
        "build" => {
            line((0., 1.), (0.8, 0.2));
            line((0.4, 0.), (1., 0.6));
            line((0.4, 0.), (0.6, 0.));
        }
        "edit" => {
            // A pencil, point down to the left.
            line((0.75, 0.), (1., 0.25));
            line((0.75, 0.), (0.12, 0.63));
            line((1., 0.25), (0.37, 0.88));
            line((0.12, 0.63), (0., 1.));
            line((0.37, 0.88), (0., 1.));
            line((0.62, 0.13), (0.87, 0.38));
        }
        "open" => {
            line((0., 0.2), (0.4, 0.2));
            line((0.4, 0.2), (0.6, 0.4));
            line((0., 0.2), (0., 1.));
            line((0., 1.), (0.8, 1.));
            line((0.8, 1.), (1., 0.4));
            line((1., 0.4), (0., 0.4));
        }
        _ => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.15, 0.15), pt(1., 1.)),
                1,
                stroke,
                egui::StrokeKind::Inside,
            );
            if kind == "save" {
                line((0.35, 0.2), (0.35, 0.5));
                line((0.35, 0.5), (0.8, 0.5));
            } else {
                line((0., 0.8), (0., 0.));
                line((0., 0.), (0.8, 0.));
                if kind == "paste" {
                    line((0.4, 0.6), (0.8, 0.6));
                }
            }
        }
    }
}

pub struct ToolButton<'a> {
    kind: &'a str,
    tip: &'a str,
}
impl<'a> ToolButton<'a> {
    pub fn new(kind: &'a str, tip: &'a str) -> Self {
        Self { kind, tip }
    }
}
impl egui::Widget for ToolButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        tool(ui, ui.is_enabled(), self.kind, self.tip)
    }
}

/// A button with a glyph before its text, as high as the ordinary buttons.
pub fn command(ui: &mut egui::Ui, enabled: bool, kind: &str, label: &str) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let galley = ui.painter().layout_no_wrap(label.to_owned(), egui::TextStyle::Button.resolve(ui.style()), Color32::PLACEHOLDER);
        let pad = ui.spacing().button_padding;
        let size = egui::vec2(galley.size().x + 19. + 2. * pad.x, galley.size().y + 2. * pad.y);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        let visuals = *ui.style().interact(&response);
        ui.painter().rect(rect, visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
        let color = if crate::theme::light() { crate::theme::accent() } else { Color32::from_rgb(105, 211, 153) };
        let glyph = Rect::from_center_size(egui::pos2(rect.left() + pad.x + 6., rect.center().y), egui::vec2(12., 12.));
        paint_glyph(ui.painter(), glyph, kind, color);
        let at = egui::pos2(rect.right() - pad.x - galley.size().x, rect.center().y - galley.size().y / 2.);
        ui.painter().galley(at, galley, crate::theme::text());
        response
    })
    .inner
}
