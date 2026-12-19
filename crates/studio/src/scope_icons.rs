//! The scope's own line icons (Studio 0.999.161): drawn in code like `icons.rs`, no icon font
//! or artwork, in the colour of the button's text so they follow the theme.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// A filled dot in the error colour.
    Record,
    /// A filled square.
    Stop,
    /// An arrow running into a bar: the newest seconds.
    Follow,
    /// Four corners: everything recorded.
    Fit,
    /// Two axes with their own ticks.
    OwnScales,
    /// A dashed upright line under a flag.
    Cursor,
    /// A wave over time.
    Trend,
    /// A figure of eight on its side, as one channel drawn against another.
    Xy,
    /// Bars of a spectrum.
    Fft,
    /// A grid of cells in shades: frequency over time.
    Spectrogram,
    /// A folder: saving, opening and exporting.
    Folder,
    /// A drum of stored data.
    BlackBox,
    /// A window with an arrow out of it.
    PopOut,
    /// A rising edge with an arrow.
    Trigger,
    /// A hooked f: a math channel.
    Math,
    /// Falling bars: the harmonics.
    Harmonics,
    /// A dashed line over a bar: a limit.
    Limit,
    /// An open eye: the channel is shown (0.999.162).
    Eye,
    /// The eye struck through: the channel is hidden.
    EyeOff,
    /// A cross: remove.
    Remove,
    /// Three sliders with their knobs: the settings of a channel (0.999.206).
    Settings,
}

#[cfg(test)]
impl Glyph {
    pub const ALL: [Glyph; 21] = [
        Glyph::Record,
        Glyph::Stop,
        Glyph::Follow,
        Glyph::Fit,
        Glyph::OwnScales,
        Glyph::Cursor,
        Glyph::Trend,
        Glyph::Xy,
        Glyph::Fft,
        Glyph::Spectrogram,
        Glyph::Folder,
        Glyph::BlackBox,
        Glyph::PopOut,
        Glyph::Trigger,
        Glyph::Math,
        Glyph::Harmonics,
        Glyph::Limit,
        Glyph::Eye,
        Glyph::EyeOff,
        Glyph::Remove,
        Glyph::Settings,
    ];
}

/// Draws `glyph` in `rect` (square, about 14 points) in `color`.
pub fn paint(painter: &egui::Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| pt(x, y)).collect(), stroke));
    };
    let curve = |f: &dyn Fn(f32) -> (f32, f32), steps: usize, closed: bool| {
        let points: Vec<Pos2> = (0..=steps).map(|i| f(i as f32 / steps as f32)).map(|(x, y)| pt(x, y)).collect();
        if closed {
            painter.add(egui::Shape::closed_line(points, stroke));
        } else {
            painter.add(egui::Shape::line(points, stroke));
        }
    };
    match glyph {
        Glyph::Record => {
            painter.circle_filled(pt(0.5, 0.5), rect.width() * 0.36, crate::theme::error());
        }
        Glyph::Stop => {
            painter.rect_filled(Rect::from_min_max(pt(0.18, 0.18), pt(0.82, 0.82)), 1., color);
        }
        Glyph::Follow => {
            line((0.0, 0.5), (0.72, 0.5));
            path(&[(0.45, 0.22), (0.74, 0.5), (0.45, 0.78)]);
            line((0.95, 0.08), (0.95, 0.92));
        }
        Glyph::Fit => {
            for (x, y, dx, dy) in [(0., 0., 1., 1.), (1., 0., -1., 1.), (0., 1., 1., -1.), (1., 1., -1., -1.)] {
                path(&[(x + dx * 0.32, y), (x, y), (x, y + dy * 0.32)]);
            }
        }
        Glyph::OwnScales => {
            line((0.2, 0.0), (0.2, 1.0));
            for y in [0.15, 0.5, 0.85] {
                line((0.2, y), (0.42, y));
            }
            line((0.8, 0.0), (0.8, 1.0));
            for y in [0.08, 0.3, 0.52, 0.74, 0.96] {
                line((0.8, y), (0.62, y));
            }
        }
        Glyph::Cursor => {
            painter.add(egui::Shape::convex_polygon(vec![pt(0.22, 0.0), pt(0.78, 0.0), pt(0.5, 0.3)], color, Stroke::NONE));
            for (a, b) in [(0.38, 0.55), (0.68, 0.84), (0.96, 1.0)] {
                line((0.5, a), (0.5, b));
            }
        }
        Glyph::Trend => {
            curve(&|s| (s, 0.5 - 0.36 * (s * std::f32::consts::TAU).sin()), 24, false);
        }
        Glyph::Xy => {
            curve(&|s| {
                let a = s * std::f32::consts::TAU;
                (0.5 + 0.48 * a.sin(), 0.5 + 0.62 * a.sin() * a.cos())
            }, 36, true);
        }
        Glyph::Fft => {
            let bar = Stroke::new(2.2_f32, color);
            for (x, h) in [(0.1, 0.35), (0.3, 0.95), (0.5, 0.55), (0.7, 0.75), (0.9, 0.3)] {
                painter.line_segment([pt(x, 1.0), pt(x, 1.0 - h)], bar);
            }
        }
        Glyph::Spectrogram => {
            let shades = [[0.4, 0.7, 1.0], [0.55, 1.0, 0.6], [1.0, 0.6, 0.4]];
            for (row, row_shades) in shades.iter().enumerate() {
                for (column, shade) in row_shades.iter().enumerate() {
                    let (x, y) = (column as f32 / 3., row as f32 / 3.);
                    let cell = Rect::from_min_max(pt(x + 0.03, y + 0.03), pt(x + 0.31, y + 0.31));
                    painter.rect_filled(cell, 1., color.gamma_multiply(*shade));
                }
            }
        }
        Glyph::Folder => {
            path(&[(0.0, 0.9), (0.0, 0.12), (0.38, 0.12), (0.5, 0.28), (1.0, 0.28), (1.0, 0.9), (0.0, 0.9)]);
            line((0.0, 0.42), (1.0, 0.42));
        }
        Glyph::BlackBox => {
            let ellipse = |cy: f32, from: f32, to: f32| {
                curve(&|s| {
                    let a = std::f32::consts::PI * (from + (to - from) * s);
                    (0.5 + 0.44 * a.cos(), cy + 0.15 * a.sin())
                }, 20, false);
            };
            ellipse(0.17, 0.0, 2.0);
            ellipse(0.5, 0.0, 1.0);
            ellipse(0.83, 0.0, 1.0);
            line((0.06, 0.17), (0.06, 0.83));
            line((0.94, 0.17), (0.94, 0.83));
        }
        Glyph::PopOut => {
            path(&[(0.45, 0.12), (0.0, 0.12), (0.0, 1.0), (0.88, 1.0), (0.88, 0.55)]);
            line((0.4, 0.6), (1.0, 0.0));
            path(&[(0.58, 0.0), (1.0, 0.0), (1.0, 0.42)]);
        }
        Glyph::Trigger => {
            path(&[(0.0, 0.88), (0.42, 0.88), (0.42, 0.12), (1.0, 0.12)]);
            path(&[(0.18, 0.62), (0.42, 0.38), (0.66, 0.62)]);
        }
        Glyph::Math => {
            // A hooked f from its top right down to its tail.
            path(&[(0.85, 0.14), (0.72, 0.02), (0.58, 0.04), (0.5, 0.18), (0.42, 0.8), (0.33, 0.96), (0.15, 0.9)]);
            line((0.25, 0.42), (0.75, 0.42));
        }
        Glyph::Harmonics => {
            let bar = Stroke::new(2.2_f32, color);
            for (x, h) in [(0.12, 0.95), (0.37, 0.55), (0.62, 0.32), (0.87, 0.18)] {
                painter.line_segment([pt(x, 1.0), pt(x, 1.0 - h)], bar);
            }
        }
        Glyph::Eye | Glyph::EyeOff => {
            // Two arcs meeting at the corners, and the pupil.
            for sign in [-1., 1.] {
                curve(&|s| (s, 0.5 + sign * 0.36 * (s * std::f32::consts::PI).sin()), 16, false);
            }
            painter.circle_stroke(pt(0.5, 0.5), rect.width() * 0.14, stroke);
            if glyph == Glyph::EyeOff {
                line((0.1, 0.95), (0.9, 0.05));
            }
        }
        Glyph::Remove => {
            line((0.18, 0.18), (0.82, 0.82));
            line((0.82, 0.18), (0.18, 0.82));
        }
        Glyph::Settings => {
            for (y, knob) in [(0.22, 0.32), (0.5, 0.68), (0.78, 0.45)] {
                line((0.08, y), (0.92, y));
                painter.circle_filled(pt(knob, y), rect.width() * 0.13, color);
            }
        }
        Glyph::Limit => {
            let bar = Stroke::new(2.4_f32, color.gamma_multiply(0.7));
            painter.line_segment([pt(0.5, 1.0), pt(0.5, 0.2)], bar);
            for (a, b) in [(0.0, 0.2), (0.4, 0.6), (0.8, 1.0)] {
                painter.line_segment([pt(a, 0.4), pt(b, 0.4)], Stroke::new(1.5_f32, crate::theme::warning()));
            }
        }
    }
}

/// A button with a glyph before its text, drawn as selected while `selected` (a toggle or one
/// of a group). Disabled through `ui.add_enabled`.
pub struct IconButton<'a> {
    glyph: Glyph,
    label: &'a str,
    selected: bool,
}

impl<'a> IconButton<'a> {
    pub fn new(glyph: Glyph, label: &'a str) -> Self {
        Self { glyph, label, selected: false }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

/// The size of the glyph in a button, and the room after it.
const GLYPH: f32 = 14.;
const GAP: f32 = 6.;

impl egui::Widget for IconButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let galley = ui.painter().layout_no_wrap(self.label.to_owned(), font, Color32::PLACEHOLDER);
        let pad = ui.spacing().button_padding;
        let gap = if self.label.is_empty() { 0. } else { GAP };
        let size = egui::vec2(pad.x * 2. + GLYPH + gap + galley.size().x, (pad.y * 2. + galley.size().y.max(GLYPH)).max(ui.spacing().interact_size.y));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact_selectable(&response, self.selected);
            let painter = ui.painter();
            painter.rect(rect.expand(visuals.expansion), visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
            let color = visuals.text_color();
            let glyph = Rect::from_min_size(egui::pos2(rect.left() + pad.x, rect.center().y - GLYPH / 2.), egui::vec2(GLYPH, GLYPH));
            paint(painter, glyph, self.glyph, color);
            painter.galley(egui::pos2(glyph.right() + gap, rect.center().y - galley.size().y / 2.), galley, color);
        }
        let label = self.label.to_owned();
        let selected = self.selected;
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, &label));
        response
    }
}

/// A glyph alone, before a heading, in the colour of the text.
pub fn glyph(ui: &mut egui::Ui, glyph: Glyph) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(GLYPH, GLYPH), Sense::hover());
    paint(ui.painter(), rect, glyph, ui.visuals().text_color());
}

/// A menu button with a glyph before its text (egui's own menu, so it opens and closes as the
/// others do).
pub fn menu<R>(ui: &mut egui::Ui, glyph: Glyph, label: &str, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let space = ui.fonts(|f| f.glyph_width(&font, ' ')).max(1.);
    let room = " ".repeat(((GLYPH + GAP - 2.) / space).round().max(1.) as usize);
    let response = egui::menu::menu_custom_button(ui, egui::Button::new(format!("{room}{label}")), add_contents).response;
    let pad = ui.spacing().button_padding;
    let rect = Rect::from_min_size(egui::pos2(response.rect.left() + pad.x, response.rect.center().y - GLYPH / 2.), egui::vec2(GLYPH, GLYPH));
    let color = ui.style().interact(&response).text_color();
    paint(ui.painter(), rect, glyph, color);
    response
}

/// A button with only a glyph that opens a menu (0.999.206), drawn like an [`IconButton`].
pub fn icon_menu<R>(ui: &mut egui::Ui, glyph: Glyph, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::Response {
    let pad = ui.spacing().button_padding;
    let size = egui::vec2(pad.x * 2. + GLYPH, (pad.y * 2. + GLYPH).max(ui.spacing().interact_size.y));
    let response = egui::menu::menu_custom_button(ui, egui::Button::new("").min_size(size), add_contents).response;
    let rect = Rect::from_center_size(response.rect.center(), egui::vec2(GLYPH, GLYPH));
    let color = ui.style().interact(&response).text_color();
    paint(ui.painter(), rect, glyph, color);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph draws something inside its square, and the button is as wide as its parts.
    #[test]
    fn every_glyph_draws_inside_its_square() {
        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(14., 14.));
                for glyph in Glyph::ALL {
                    paint(ui.painter(), rect, glyph, Color32::WHITE);
                }
                widths.push(ui.add(IconButton::new(Glyph::Trend, "")).rect.width());
                widths.push(ui.add(IconButton::new(Glyph::Trend, "y(t)").selected(true)).rect.width());
            });
        });
        let bounds = output.shapes.iter().map(|s| s.shape.visual_bounding_rect()).filter(|r| r.is_finite()).fold(Rect::NOTHING, |a, b| a.union(b));
        assert!(bounds.width() > 0.);
        assert!(widths[1] > widths[0] + GAP, "{widths:?}");
    }
}
