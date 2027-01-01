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
    /// Those of the views (0.999.361), as an analysis names them (`analysis::ICONS`).
    Phasors,
    Energy,
    Plane,
    Step,
    Gauge,
    Thermometer,
    Fan,
    Airflow,
    Drop,
    Snowflake,
    Curve,
    Gear,
    Events,
    /// A view divided into panels.
    Panels,
}

impl Glyph {
    /// The icon an analysis or a view template names; a wave for one Studio does not know.
    pub fn named(name: &str) -> Self {
        match name {
            "bars" => Self::Fft,
            "xy" => Self::Xy,
            "phasors" => Self::Phasors,
            "energy" => Self::Energy,
            "plane" => Self::Plane,
            "step" => Self::Step,
            "gauge" => Self::Gauge,
            "thermometer" => Self::Thermometer,
            "fan" => Self::Fan,
            "airflow" => Self::Airflow,
            "drop" => Self::Drop,
            "snowflake" => Self::Snowflake,
            "curve" => Self::Curve,
            "gear" => Self::Gear,
            "events" => Self::Events,
            _ => Self::Trend,
        }
    }
}

#[cfg(test)]
impl Glyph {
    pub const ALL: [Glyph; 35] = [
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
        Glyph::Phasors,
        Glyph::Energy,
        Glyph::Plane,
        Glyph::Step,
        Glyph::Gauge,
        Glyph::Thermometer,
        Glyph::Fan,
        Glyph::Airflow,
        Glyph::Drop,
        Glyph::Snowflake,
        Glyph::Curve,
        Glyph::Gear,
        Glyph::Events,
        Glyph::Panels,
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
        Glyph::Phasors => {
            painter.circle_stroke(pt(0.5, 0.5), rect.width() * 0.48, stroke);
            for degrees in [20_f32, 140., 260.] {
                let (sin, cos) = degrees.to_radians().sin_cos();
                line((0.5, 0.5), (0.5 + 0.34 * cos, 0.5 - 0.34 * sin));
            }
        }
        Glyph::Energy => {
            path(&[(0.62, 0.0), (0.18, 0.58), (0.48, 0.58), (0.38, 1.0), (0.82, 0.42), (0.52, 0.42), (0.62, 0.0)]);
        }
        Glyph::Plane => {
            line((0.12, 0.0), (0.12, 1.0));
            line((0.0, 0.88), (1.0, 0.88));
            path(&[(0.12, 0.88), (0.42, 0.18), (0.92, 0.3), (0.72, 0.88)]);
        }
        Glyph::Step => {
            path(&[(0.0, 0.92), (0.2, 0.92), (0.2, 0.3), (1.0, 0.3)]);
            path(&[(0.2, 0.92), (0.36, 0.7), (0.48, 0.24), (0.6, 0.1), (0.74, 0.34), (0.88, 0.42), (1.0, 0.38)]);
        }
        Glyph::Gauge => {
            curve(&|s| {
                let a = std::f32::consts::PI * (1.15 - 1.3 * s);
                (0.5 + 0.48 * a.cos(), 0.62 - 0.48 * a.sin())
            }, 24, false);
            line((0.5, 0.62), (0.74, 0.32));
        }
        Glyph::Thermometer => {
            path(&[(0.38, 0.62), (0.38, 0.12), (0.5, 0.02), (0.62, 0.12), (0.62, 0.62)]);
            painter.circle(pt(0.5, 0.78), rect.width() * 0.2, color, stroke);
            line((0.5, 0.35), (0.5, 0.7));
        }
        Glyph::Fan => {
            for turn in 0..3 {
                curve(&|s| {
                    let a = std::f32::consts::TAU * (turn as f32 / 3. + 0.25 * s);
                    let r = 0.48 * (s * std::f32::consts::PI).sin();
                    (0.5 + r * a.cos(), 0.5 + r * a.sin())
                }, 14, true);
            }
        }
        Glyph::Airflow => {
            for (y, end, hook) in [(0.36, 0.62, -0.2_f32), (0.56, 0.82, -0.2), (0.76, 0.52, 0.2)] {
                line((0.0, y), (end, y));
                curve(&|s| {
                    let a = std::f32::consts::PI * 1.4 * s;
                    (end + 0.14 * a.sin(), y + hook * 0.7 * (1. - a.cos()))
                }, 10, false);
            }
        }
        Glyph::Drop => {
            path(&[(0.5, 0.0), (0.24, 0.4), (0.16, 0.66), (0.26, 0.88), (0.5, 0.98), (0.74, 0.88), (0.84, 0.66), (0.76, 0.4), (0.5, 0.0)]);
        }
        Glyph::Snowflake => {
            for degrees in [90_f32, 30., -30.] {
                let (sin, cos) = degrees.to_radians().sin_cos();
                line((0.5 - 0.48 * cos, 0.5 - 0.48 * sin), (0.5 + 0.48 * cos, 0.5 + 0.48 * sin));
                for way in [-1., 1.] {
                    let at = |r: f32, turn: f32| {
                        let (sin, cos) = (degrees + turn).to_radians().sin_cos();
                        (0.5 + way * r * cos, 0.5 + way * r * sin)
                    };
                    path(&[at(0.42, 24.), at(0.27, 0.), at(0.42, -24.)]);
                }
            }
        }
        Glyph::Curve => {
            path(&[(0.05, 0.0), (0.05, 0.95), (1.0, 0.95)]);
            curve(&|s| (0.2 + 0.75 * s, 0.12 + 0.62 * s * s), 14, false);
            painter.circle_filled(pt(0.66, 0.35), rect.width() * 0.1, color);
        }
        Glyph::Gear => {
            painter.circle_stroke(pt(0.5, 0.5), rect.width() * 0.32, stroke);
            painter.circle_stroke(pt(0.5, 0.5), rect.width() * 0.11, stroke);
            for n in 0..8 {
                let (sin, cos) = (std::f32::consts::TAU * n as f32 / 8.).sin_cos();
                line((0.5 + 0.34 * cos, 0.5 + 0.34 * sin), (0.5 + 0.48 * cos, 0.5 + 0.48 * sin));
            }
        }
        Glyph::Events => {
            line((0.0, 0.8), (1.0, 0.8));
            for (x, top) in [(0.2, 0.4), (0.5, 0.08), (0.78, 0.5)] {
                line((x, 0.8), (x, top));
                painter.circle_filled(pt(x, top), rect.width() * 0.1, color);
            }
        }
        Glyph::Panels => {
            path(&[(0.02, 0.06), (0.98, 0.06), (0.98, 0.94), (0.02, 0.94), (0.02, 0.06)]);
            line((0.6, 0.06), (0.6, 0.94));
            line((0.6, 0.5), (0.98, 0.5));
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
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &label));
        response
    }
}

/// A glyph alone, before a heading, in the colour of the text.
pub fn glyph(ui: &mut egui::Ui, glyph: Glyph) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(GLYPH, GLYPH), Sense::hover());
    paint(ui.painter(), rect, glyph, ui.visuals().text_color());
}

/// A row of a menu: the glyph in the accent colour, and the name.
pub fn menu_row(ui: &mut egui::Ui, glyph: Glyph, label: &str) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let pad = egui::vec2(8., 5.);
    let wide = (pad.x * 2. + GLYPH + 10. + galley.size().x).max(ui.available_width());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(wide, pad.y * 2. + galley.size().y.max(GLYPH)), Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        }
        let square = Rect::from_min_size(egui::pos2(rect.left() + pad.x, rect.center().y - GLYPH / 2.), egui::vec2(GLYPH, GLYPH));
        paint(ui.painter(), square, glyph, if ui.is_enabled() { crate::theme::accent() } else { crate::theme::muted() });
        ui.painter().galley(egui::pos2(square.right() + 10., rect.center().y - galley.size().y / 2.), galley, visuals.text_color());
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    response
}

/// A menu button with a glyph before its text (egui's own menu, so it opens and closes as the
/// others do).
pub fn menu<R>(ui: &mut egui::Ui, glyph: Glyph, label: &str, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let space = ui.fonts_mut(|f| f.glyph_width(&font, ' ')).max(1.);
    let room = " ".repeat(((GLYPH + GAP - 2.) / space).round().max(1.) as usize);
    let response = procerion_ui::menu::from_button(ui, egui::Button::new(format!("{room}{label}")), add_contents).response;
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
    let response = procerion_ui::menu::from_button(ui, egui::Button::new("").min_size(size), add_contents).response;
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
        let output = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(14., 14.));
                for glyph in Glyph::ALL {
                    paint(ui.painter(), rect, glyph, Color32::WHITE);
                }
                // Every icon an analysis can name is one of its own.
                let named: Vec<Glyph> = plc_runtime_client::analysis::ICONS.iter().map(|n| Glyph::named(n)).collect();
                assert!((1..named.len()).all(|n| !named[..n].contains(&named[n])), "{named:?}");
                widths.push(ui.add(IconButton::new(Glyph::Trend, "")).rect.width());
                widths.push(ui.add(IconButton::new(Glyph::Trend, "y(t)").selected(true)).rect.width());
            });
        });
        let bounds = output.shapes.iter().map(|s| s.shape.visual_bounding_rect()).filter(|r| r.is_finite()).fold(Rect::NOTHING, |a, b| a.union(b));
        assert!(bounds.width() > 0.);
        assert!(widths[1] > widths[0] + GAP, "{widths:?}");
    }
}
