//! Draws the panels an analysis gives (`plc_runtime_client::analysis::Panel`) in a view of the
//! scope: a phasor diagram, a table, bars, lines, a chart, values and texts, in Studio's colours.
use crate::i18n::format;
use crate::scope::{axis_time, color, padded, ticks, time_text, time_ticks, trace, value_axis};
use crate::theme;
use eframe::egui::{self, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};
use plc_runtime_client::analysis::{Bars, Chart, ChartAxis, Curve, Level, Line, Lines, Panel, Phasors, Plane, Scale, Table, Values, Vector};

/// What the user did in a panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// Clicked this moment on the scope's time axis.
    Moment(f64),
    /// Pressed the button with this id.
    Press(String),
}

/// Draws `panel` over the whole of `ui`. `at`: cursor A in seconds.
pub fn show(ui: &mut egui::Ui, id: egui::Id, panel: &Panel, at: Option<f64>) -> Option<Did> {
    match panel {
        Panel::Phasors(phasors) => show_phasors(ui, id, phasors),
        Panel::Table(table) => show_table(ui, id, table),
        Panel::Bars(bars) => show_bars(ui, id, bars),
        Panel::Lines(lines) => return show_lines(ui, id, lines, at).map(Did::Moment),
        Panel::Values(values) => return show_values(ui, id, values).map(Did::Press),
        Panel::Plane(plane) => return show_plane(ui, id, plane).map(Did::Moment),
        Panel::Chart(chart) => return show_chart(ui, id, chart).map(Did::Moment),
        Panel::Text { text } => note(ui, text),
    }
    None
}

/// A text alone in the middle of a panel.
pub fn note(ui: &mut egui::Ui, text: &str) {
    let rect = ui.max_rect();
    let width = (rect.width() - 24.).clamp(40., 420.);
    let galley = ui.painter().layout(text.to_owned(), FontId::proportional(13.), theme::muted(), width);
    ui.painter().galley(rect.center() - galley.size() / 2., galley, theme::muted());
}

fn number(v: f64) -> String {
    match v.abs() {
        _ if !v.is_finite() => "–".into(),
        a if a >= 1000. => format!("{v:.0}"),
        a if a >= 100. => format!("{v:.1}"),
        a if a >= 1. || a == 0. => format!("{v:.2}"),
        _ => format!("{v:.3}"),
    }
}

/// The outer ring for vectors up to `largest`: a round number a little above it.
fn full_scale(largest: f64) -> f64 {
    if largest.is_nan() || largest <= 0. {
        return 1.;
    }
    let decade = 10_f64.powf(largest.log10().floor());
    [1., 1.2, 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10., 12.].into_iter().map(|m| m * decade).find(|full| *full >= largest * 1.04).unwrap_or(largest)
}

fn scale_of(phasors: &Phasors, index: usize) -> f64 {
    let largest = || phasors.vectors.iter().filter(|v| v.scale as usize == index && v.size.is_finite()).map(|v| v.size).fold(0., f64::max);
    match phasors.scales.get(index) {
        Some(Scale { full, .. }) if *full > 0. && full.is_finite() => *full,
        _ => full_scale(largest()),
    }
}

/// Where a vector of `share` of the outer ring points; 90° is up.
fn tip(center: Pos2, radius: f32, share: f64, degrees: f64) -> Pos2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    center + vec2(cos as f32, -sin as f32) * radius * share as f32
}

fn show_phasors(ui: &mut egui::Ui, id: egui::Id, phasors: &Phasors) {
    let rect = ui.max_rect().shrink(4.);
    let response = ui.interact(rect, id, Sense::hover());
    let painter = ui.painter_at(rect);
    let small = FontId::proportional(11.);
    let unit = |v: &Vector| phasors.scales.get(v.scale as usize).map_or("", |s| s.unit.as_str());
    let shown: Vec<&Vector> = phasors.vectors.iter().filter(|v| v.size.is_finite() && v.angle_deg.is_finite()).collect();
    let value = |v: &Vector| format!("{} {} ∠ {:.1}°", number(v.size), unit(v), v.angle_deg);

    // The legend beside the circle in a wide panel, under it in a high one, else left to the
    // pointer.
    let row = 17.;
    let legend: Vec<_> = shown.iter().map(|v| painter.layout_no_wrap(format!("{}  {}", v.name, value(v)), small.clone(), theme::text())).collect();
    let wide = legend.iter().map(|g| g.size().x).fold(0., f32::max) + 34.;
    let high = legend.len() as f32 * row;
    let scales: Vec<String> = phasors
        .scales
        .iter()
        .enumerate()
        .filter(|(n, _)| shown.iter().any(|v| v.scale as usize == *n))
        .map(|(n, s)| format!("{} {} {}", s.name, number(scale_of(phasors, n)), s.unit))
        .collect();
    let under = if scales.is_empty() { 0. } else { 16. };
    let mut area = Rect::from_min_max(rect.min, rect.max - vec2(0., under));
    let room = |a: Rect| a.width().min(a.height());
    let beside = Rect::from_min_max(area.min + vec2(wide, 0.), area.max);
    let below = Rect::from_min_max(area.min, area.max - vec2(0., high + 4.));
    let mut corner = None;
    if phasors.legend && !legend.is_empty() {
        let best = if room(beside) >= room(below) { beside } else { below };
        if room(best) >= (room(area) * 0.72).max(110.) {
            corner = Some(if best == beside { area.left_bottom() - vec2(0., high) } else { below.left_bottom() + vec2(0., 4.) });
            area = best;
        }
    }

    let labels = room(area) > 190.;
    let radius = (room(area) / 2. - if labels { 24. } else { 22. }).max(20.);
    let center = area.center();
    let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.7));
    let axis = Stroke::new(1_f32, theme::border());
    painter.circle(center, radius, theme::editor(), axis);
    let full = scale_of(phasors, 0);
    let rings: Vec<f64> = ticks(0., full, if labels { 5 } else { 3 }).into_iter().filter(|v| *v > 0. && *v < full * 0.97).collect();
    for v in &rings {
        painter.circle_stroke(center, radius * (*v / full) as f32, grid);
    }
    let mut taken: Vec<Rect> = Vec::new();
    for degrees in (0..360).step_by(30) {
        let edge = tip(center, radius, 1., degrees.into());
        painter.line_segment([center, edge], if degrees % 90 == 0 { axis } else { grid });
        if labels || degrees % 90 == 0 {
            let shown = if degrees > 180 { degrees - 360 } else { degrees };
            let text = if shown == 180 { "±180°".into() } else { format!("{shown}°") };
            let out = tip(center, radius + if degrees % 180 == 0 { 15. } else { 11. }, 1., degrees.into());
            taken.push(painter.text(out, Align2::CENTER_CENTER, text, FontId::proportional(if labels { 11. } else { 10. }), theme::muted()).expand(3.));
        }
    }
    // The rings' values up the vertical axis.
    for v in rings.iter().filter(|_| labels) {
        let at = center - vec2(-3., radius * (*v / full) as f32);
        painter.text(at, Align2::LEFT_BOTTOM, number_short(*v), FontId::proportional(10.), theme::muted());
    }

    let mut nearest: Option<(f32, &Vector)> = None;
    for v in shown.iter().rev() {
        let share = (v.size / scale_of(phasors, v.scale as usize)).clamp(0., 1.05);
        let end = tip(center, radius, share, v.angle_deg);
        let paint = color(v.color as usize);
        let length = (end - center).length();
        if length > 1. {
            let ahead = (end - center) / length;
            let head = (length * 0.4).min(if v.dashed { 8. } else { 11. });
            let neck = end - ahead * head;
            let stroke = Stroke::new(if v.dashed { 1.6_f32 } else { 2.6 }, paint);
            if v.dashed {
                painter.extend(Shape::dashed_line(&[center, neck], stroke, 6., 4.));
            } else {
                painter.line_segment([center, neck], stroke);
            }
            let aside = vec2(-ahead.y, ahead.x) * head * 0.42;
            painter.add(Shape::convex_polygon(vec![end, neck + aside, neck - aside], paint, Stroke::NONE));
        }
        if let Some(pointer) = response.hover_pos() {
            let along = if length > 0. { ((pointer - center).dot(end - center) / (length * length)).clamp(0., 1.) } else { 0. };
            let away = (pointer - (center + (end - center) * along)).length();
            if away < 9. && nearest.is_none_or(|(d, _)| away < d) {
                nearest = Some((away, v));
            }
        }
        // The name where it covers no other name: outside the tip first, then around it.
        let galley = painter.layout_no_wrap(v.name.clone(), FontId::proportional(if labels { 13. } else { 11. }), paint);
        let half = galley.size() / 2.;
        let base = if length > 1. { v.angle_deg } else { 0. };
        let place = [0., 40., -40., 75., -75., 110., -110., 150.]
            .into_iter()
            .map(|turn| {
                let reach = half.x.min(16.) * (base + turn).to_radians().cos().abs() as f32 + half.y + 3.;
                Rect::from_center_size(tip(end, reach.max(9.), 1., base + turn), galley.size())
            })
            .find(|r| area.expand(4.).contains_rect(*r) && !taken.iter().any(|t| t.intersects(*r)))
            .unwrap_or(Rect::from_center_size(end + vec2(0., -10.), galley.size()));
        painter.rect_filled(place.expand(1.), 2., theme::editor().gamma_multiply(0.75));
        painter.galley(place.min, galley, paint);
        taken.push(place);
    }
    if !scales.is_empty() {
        painter.text(rect.right_bottom() - vec2(6., 0.), Align2::RIGHT_BOTTOM, format("Outer ring: {}", &[&scales.join(" · ")]), small, theme::muted());
    }
    if let Some(corner) = corner {
        for (n, (v, galley)) in shown.iter().zip(legend).enumerate() {
            let y = corner.y + (n as f32 + 0.5) * row;
            let line = [Pos2::new(corner.x + 2., y), Pos2::new(corner.x + 24., y)];
            let stroke = Stroke::new(2_f32, color(v.color as usize));
            if v.dashed {
                painter.extend(Shape::dashed_line(&line, stroke, 5., 3.));
            } else {
                painter.line_segment(line, stroke);
            }
            painter.galley(Pos2::new(corner.x + 30., y - galley.size().y / 2.), galley, theme::text());
        }
    }
    if let Some((_, v)) = nearest {
        response.on_hover_text_at_pointer(format!("{}\n{}", v.name, value(v)));
    }
}

/// A ring's value without needless decimals.
fn number_short(v: f64) -> String {
    format!("{}", (v * 1e6).round() / 1e6)
}

fn show_table(ui: &mut egui::Ui, id: egui::Id, table: &Table) {
    // Numbers line up to the right: a fixed-width font, filled up with spaces.
    let width: Vec<usize> = (0..table.columns.len())
        .map(|c| table.rows.iter().filter_map(|r| r.cells.get(c)).map(|t| t.chars().count()).max().unwrap_or(0))
        .collect();
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        let height = ui.available_height();
        procerion_ui::wide_table::scroll(ui, id, height, |ui| {
            egui::Grid::new(id.with("grid")).striped(true).spacing([18., 6.]).show(ui, |ui| {
                for name in &table.columns {
                    theme::column(ui, name);
                }
                ui.end_row();
                for row in &table.rows {
                    for (c, room) in width.iter().copied().enumerate() {
                        let text = row.cells.get(c).map_or("", String::as_str);
                        if c == 0 {
                            ui.horizontal(|ui| {
                                if let Some(n) = row.color {
                                    let (dot, _) = ui.allocate_exact_size(vec2(9., 9.), Sense::hover());
                                    ui.painter().rect_filled(dot, 2., color(n as usize));
                                }
                                ui.label(text);
                            });
                        } else {
                            ui.label(egui::RichText::new(format!("{text:>room$}")).monospace());
                        }
                    }
                    ui.end_row();
                }
            });
        });
    });
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Normal => theme::text(),
        Level::Good => theme::success(),
        Level::Warning => theme::warning(),
        Level::Error => theme::error(),
    }
}

fn show_values(ui: &mut egui::Ui, id: egui::Id, values: &Values) -> Option<String> {
    let mut pressed = None;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(22., 8.);
                for card in &values.values {
                    let name = ui.painter().layout_no_wrap(card.name.clone(), FontId::proportional(11.5), theme::muted());
                    let text = ui.painter().layout_no_wrap(card.text.clone(), FontId::proportional(20.), level_color(card.level));
                    let size = vec2(name.size().x.max(text.size().x), name.size().y + text.size().y + 1.);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let under = rect.min + vec2(0., name.size().y + 1.);
                    ui.painter().galley(rect.min, name, theme::muted());
                    ui.painter().galley(under, text, theme::text());
                    if !card.hint.is_empty() {
                        response.on_hover_text(&card.hint);
                    }
                }
            });
            if !values.actions.is_empty() {
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    for action in &values.actions {
                        let mut button = ui.button(&action.name);
                        if !action.hint.is_empty() {
                            button = button.on_hover_text(&action.hint);
                        }
                        if button.clicked() {
                            pressed = Some(action.id.clone());
                        }
                    }
                });
            }
        });
    });
    pressed
}

/// The names of lines or series with their colours along the top; how high it is.
fn names<'a>(painter: &egui::Painter, area: Rect, names: impl Iterator<Item = (&'a str, u32, bool)>) -> f32 {
    let (mut x, mut y) = (area.left(), area.top() + 8.);
    for (name, n, dashed) in names {
        let galley = painter.layout_no_wrap(name.to_owned(), FontId::proportional(11.5), theme::text());
        // On the next row when it does not fit; more than three rows would leave too little plot.
        if x > area.left() && x + 21. + galley.size().x > painter.clip_rect().right() && y < area.top() + 8. + 2. * 16. {
            (x, y) = (area.left(), y + 16.);
        }
        let line = [Pos2::new(x, y), Pos2::new(x + 16., y)];
        let stroke = Stroke::new(2.4_f32, color(n as usize));
        if dashed {
            painter.extend(Shape::dashed_line(&line, stroke, 4., 3.));
        } else {
            painter.line_segment(line, stroke);
        }
        let width = galley.size().x;
        painter.galley(Pos2::new(x + 21., y - galley.size().y / 2.), galley, theme::text());
        x += width + 38.;
    }
    y - area.top() + 10.
}

fn show_bars(ui: &mut egui::Ui, id: egui::Id, bars: &Bars) {
    let rect = ui.max_rect().shrink(6.);
    let response = ui.interact(rect, id, Sense::hover());
    let painter = ui.painter_at(rect);
    let top = names(&painter, rect.translate(vec2(46., 0.)), bars.series.iter().map(|s| (s.name.as_str(), s.color, false)));
    let plot = Rect::from_min_max(rect.min + vec2(46., top + 4.), rect.max - vec2(4., 18.));
    if plot.height() < 20. || bars.categories.is_empty() || bars.series.is_empty() {
        return;
    }
    let largest = bars.series.iter().flat_map(|s| &s.values).chain(&bars.limits).copied().filter(|v| v.is_finite()).fold(0., f64::max);
    let full = full_scale(largest);
    value_axis(&painter, plot, (0., full), theme::muted());
    painter.text(rect.min + vec2(0., 8.), Align2::LEFT_CENTER, &bars.unit, FontId::proportional(11.), theme::muted());
    painter.rect_stroke(plot, 0., Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);
    let step = plot.width() / bars.categories.len() as f32;
    let each = (step * 0.76 / bars.series.len() as f32).max(1.);
    let y_of = |v: f64| plot.bottom() - (v / full).clamp(0., 1.) as f32 * plot.height();
    // Every name that has room.
    let every = (24. / step).ceil().max(1.) as usize;
    for (c, category) in bars.categories.iter().enumerate() {
        let middle = plot.left() + (c as f32 + 0.5) * step;
        if c % every == 0 {
            painter.text(Pos2::new(middle, plot.bottom() + 3.), Align2::CENTER_TOP, category, FontId::proportional(11.), theme::muted());
        }
        let limit = bars.limits.get(c).copied().filter(|v| v.is_finite());
        let left = middle - each * bars.series.len() as f32 / 2.;
        for (n, series) in bars.series.iter().enumerate() {
            let Some(v) = series.values.get(c).copied().filter(|v| v.is_finite()) else { continue };
            let bar = Rect::from_min_max(Pos2::new(left + n as f32 * each, y_of(v)), Pos2::new(left + (n + 1) as f32 * each - 0.5, plot.bottom()));
            painter.rect_filled(bar, 0., color(series.color as usize));
            if limit.is_some_and(|l| v > l) {
                painter.rect_stroke(bar, 0., Stroke::new(1.5_f32, theme::error()), egui::StrokeKind::Outside);
            }
        }
        if let Some(limit) = limit {
            let y = y_of(limit);
            painter.line_segment([Pos2::new(middle - step * 0.44, y), Pos2::new(middle + step * 0.44, y)], Stroke::new(1.5_f32, theme::warning()));
        }
    }
    if let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p)) {
        let c = (((pointer.x - plot.left()) / step) as usize).min(bars.categories.len() - 1);
        let mut text = bars.categories[c].clone();
        for series in &bars.series {
            let value = series.values.get(c).copied().unwrap_or(f64::NAN);
            text += &format!("\n{}  {} {}", series.name, number(value), bars.unit);
        }
        if let Some(limit) = bars.limits.get(c).filter(|v| v.is_finite()) {
            text += &format!("\n{}", format("Limit {} {}", &[&number(*limit), &bars.unit]));
        }
        response.on_hover_text_at_pointer(text);
    }
}

/// The range of an axis: with 0 when it asks for it, and never less high than `least`.
fn axis_range((mut low, mut high): (f64, f64), from_zero: bool, least: f64) -> (f64, f64) {
    if !low.is_finite() || !high.is_finite() {
        return padded((low, high));
    }
    if from_zero {
        (low, high) = (low.min(0.), high.max(0.));
    }
    let more = least - (high - low);
    if more > 0. {
        (low, high) = (low - more / 2., high + more / 2.);
    }
    let (under, over) = padded((low, high));
    // On 0 itself the axis stands at the edge.
    (if from_zero && low == 0. { 0. } else { under }, if from_zero && high == 0. { 0. } else { over })
}

/// What a plane shows at least: its own range, or everything in it with 0.
fn plane_range(plane: &Plane) -> [f64; 4] {
    plane.range.unwrap_or_else(|| {
        let areas = plane.areas.iter().map(|a| (&a.x, &a.y));
        let paths = plane.paths.iter().map(|p| (&p.x, &p.y));
        let points = areas.chain(paths).flat_map(|(x, y)| x.iter().copied().zip(y.iter().copied()));
        points.chain(plane.marks.iter().map(|m| (m.x, m.y))).filter(|(x, y)| x.is_finite() && y.is_finite()).fold([0_f64; 4], |r, (x, y)| {
            [r[0].min(x), r[1].max(x), r[2].min(y), r[3].max(y)]
        })
    })
}

fn arrow_head(painter: &egui::Painter, from: Pos2, end: Pos2, size: f32, paint: Color32) {
    let length = (end - from).length();
    if length < 1. {
        return;
    }
    let ahead = (end - from) / length;
    let neck = end - ahead * size;
    let aside = vec2(-ahead.y, ahead.x) * size * 0.42;
    painter.add(Shape::convex_polygon(vec![end, neck + aside, neck - aside], paint, Stroke::NONE));
}

fn show_plane(ui: &mut egui::Ui, id: egui::Id, plane: &Plane) -> Option<f64> {
    let rect = ui.max_rect().shrink(6.);
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter_at(rect);
    let small = FontId::proportional(11.);
    let plot = if plane.bare {
        rect.shrink2(vec2(rect.width().min(300.) * 0.12, 26_f32.min(rect.height() * 0.15)))
    } else {
        let areas = plane.areas.iter().map(|a| (a.name.as_str(), a.color, a.dashed));
        let top = names(&painter, rect.translate(vec2(56., 0.)), plane.paths.iter().map(|p| (p.name.as_str(), p.color, false)).chain(areas));
        Rect::from_min_max(rect.min + vec2(56., top + 4.), rect.max - vec2(4., 18.))
    };
    if plot.width() < 30. || plot.height() < 30. {
        return None;
    }
    // One scale both ways, with a little air around what is shown.
    let [left, right, bottom, top] = plane_range(plane);
    let air = if plane.bare { 1. } else { 1.14 };
    let largest = (right - left).max(top - bottom).max(1e-9);
    let per_point = ((right - left).max(largest * 0.02) * air / f64::from(plot.width())).max((top - bottom).max(largest * 0.02) * air / f64::from(plot.height()));
    let (mid_x, mid_y) = ((left + right) / 2., (bottom + top) / 2.);
    let place = |x: f64, y: f64| {
        // Far outside is as good as at the edge, and fits a number of the painter.
        let away = |v: f64| (v / per_point).clamp(-1e5, 1e5) as f32;
        plot.center() + vec2(away(x - mid_x), -away(y - mid_y))
    };
    let half = (per_point * f64::from(plot.width()) / 2., per_point * f64::from(plot.height()) / 2.);
    if !plane.bare {
        let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.6));
        for x in ticks(mid_x - half.0, mid_x + half.0, ((plot.width() / 70.) as usize).max(2)) {
            let at = place(x, 0.).x;
            painter.line_segment([Pos2::new(at, plot.top()), Pos2::new(at, plot.bottom())], grid);
            painter.text(Pos2::new(at, plot.bottom() + 3.), Align2::CENTER_TOP, number_short(x), small.clone(), theme::muted());
        }
        value_axis(&painter, plot, (mid_y - half.1, mid_y + half.1), theme::muted());
        painter.text(rect.min + vec2(0., 8.), Align2::LEFT_CENTER, &plane.y_name, small.clone(), theme::muted());
        painter.rect_stroke(plot, 0., Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);
    }
    let inside = if plane.bare { painter.clone() } else { painter.with_clip_rect(plot) };
    if !plane.bare {
        let zero = place(0., 0.);
        let axis = Stroke::new(1.4_f32, theme::muted());
        inside.line_segment([Pos2::new(plot.left(), zero.y), Pos2::new(plot.right(), zero.y)], axis);
        inside.line_segment([Pos2::new(zero.x, plot.top()), Pos2::new(zero.x, plot.bottom())], axis);
        inside.text(plot.right_bottom() - vec2(6., 4.), Align2::RIGHT_BOTTOM, &plane.x_name, small.clone(), theme::muted());
    }
    for area in &plane.areas {
        let corners: Vec<Pos2> = area.x.iter().zip(&area.y).map(|(x, y)| place(*x, *y)).collect();
        let paint = color(area.color as usize);
        if area.dashed {
            let around: Vec<Pos2> = corners.iter().chain(corners.first()).copied().collect();
            inside.extend(Shape::dashed_line(&around, Stroke::new(1.4_f32, paint), 7., 5.));
        } else {
            inside.add(Shape::convex_polygon(corners, paint.gamma_multiply(0.16), Stroke::new(1.4_f32, paint)));
        }
    }
    let known = |p: &plc_runtime_client::analysis::Path| -> Vec<(usize, Pos2)> {
        // A steady value is one point, not a knot of tiny lines; its newest moment counts.
        let mut points: Vec<(usize, Pos2)> = Vec::new();
        for (n, (x, y)) in p.x.iter().zip(&p.y).enumerate().filter(|(_, (x, y))| x.is_finite() && y.is_finite()) {
            let at = place(*x, *y);
            match points.last_mut() {
                Some(last) if (last.1 - at).length() < 0.8 => last.0 = n,
                _ => points.push((n, at)),
            }
        }
        points
    };
    // The middle of the figure the labelled paths make.
    let halves: Vec<Pos2> = plane.paths.iter().filter(|p| !p.label.is_empty()).filter_map(|p| {
        let points = known(p);
        Some(points.first()?.1 + (points.last()?.1 - points.first()?.1) / 2.)
    }).collect();
    let middle = (halves.iter().fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2()) / halves.len().max(1) as f32).to_pos2();
    let mut nearest: Option<(f32, &plc_runtime_client::analysis::Path, usize)> = None;
    for path in &plane.paths {
        let paint = color(path.color as usize);
        let points = known(path);
        let Some(&(_, end)) = points.last() else { continue };
        inside.add(Shape::line(points.iter().map(|p| p.1).collect(), Stroke::new(if path.arrow { 2.2_f32 } else { 1.6 }, paint)));
        if path.arrow {
            // Its direction over a few pixels, not between the two last samples.
            if let Some((_, from)) = points.iter().rev().find(|(_, p)| (*p - end).length() > 6.) {
                arrow_head(&inside, *from, end, if plane.bare { 13. } else { 10. }, paint);
            }
        }
        if !path.label.is_empty() {
            let half_way = points[0].1 + (end - points[0].1) / 2.;
            let galley = inside.layout_no_wrap(path.label.clone(), FontId::proportional(14.), paint);
            // On the side away from the rest of the figure.
            let along = end - points[0].1;
            let mut aside = vec2(-along.y, along.x).normalized();
            if aside.dot(half_way - middle) < 0. || (aside.dot(half_way - middle) == 0. && aside.y < 0.) {
                aside = -aside;
            }
            let reach = galley.size().x / 2. * aside.x.abs() + galley.size().y / 2. * aside.y.abs() + 7.;
            let mut spot = Rect::from_center_size(half_way + aside * reach, galley.size());
            let room = rect.shrink(2.);
            spot = spot.translate(vec2((room.left() - spot.left()).max(0.) - (spot.right() - room.right()).max(0.), (room.top() - spot.top()).max(0.) - (spot.bottom() - room.bottom()).max(0.)));
            inside.galley(spot.min, galley, paint);
        }
        if let Some(pointer) = response.hover_pos() {
            for (n, at) in &points {
                let away = (pointer - *at).length();
                if path.label.is_empty() && away < 14. && nearest.is_none_or(|(d, _, _)| away < d) {
                    nearest = Some((away, path, *n));
                }
            }
        }
    }
    for mark in plane.marks.iter().filter(|m| m.x.is_finite() && m.y.is_finite()) {
        let at = place(mark.x, mark.y);
        let paint = color(mark.color as usize);
        if !mark.bare {
            if mark.ring {
                inside.circle(at, 6., theme::editor(), Stroke::new(2.4_f32, paint));
            } else {
                inside.circle_filled(at, 4.5, paint);
            }
        }
        if mark.text.is_empty() {
            continue;
        }
        let galley = inside.layout_no_wrap(mark.text.clone(), FontId::proportional(12.), if mark.bare { paint } else { theme::text() });
        // To the right and under, or where there is room for it.
        let size = galley.size() + vec2(10., 6.);
        let gap = if mark.bare { vec2(2., -size.y / 2.) } else { vec2(12., 10.) };
        let x = if at.x + gap.x + size.x > plot.right() && !mark.bare { at.x - gap.x - size.x } else { at.x + gap.x };
        let y = if at.y + gap.y + size.y > plot.bottom() && !mark.bare { at.y - gap.y - size.y } else { at.y + gap.y };
        let spot = Rect::from_min_size(Pos2::new(x, y), size);
        if !mark.bare {
            inside.rect(spot, 3., theme::editor().gamma_multiply(0.92), Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);
        }
        inside.galley(spot.min + vec2(5., 3.), galley, theme::text());
    }
    let (_, path, n) = nearest?;
    let when = path.times_s.get(n).copied();
    let mut text = format!("{}\n{}  {}\n{}  {}", path.name, plane.x_name, number(path.x[n]), plane.y_name, number(path.y[n]));
    if let Some(t) = when {
        text += &format!("\n{}", time_text(t, 1.));
    }
    let clicked = response.clicked();
    response.on_hover_text_at_pointer(text);
    when.filter(|_| clicked)
}

/// The scale of an axis of a chart, in what it is drawn after: the value or its logarithm.
struct Along {
    low: f64,
    high: f64,
    log: bool,
}

impl Along {
    fn new(axis: &ChartAxis, values: impl Iterator<Item = f64>) -> Self {
        let log = axis.log;
        let of = move |v: f64| if log { v.log10() } else { v };
        if let Some([low, high]) = axis.range {
            return Self { low: of(low), high: of(high), log };
        }
        let (low, high) = values.map(of).filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
        let (low, high) = padded((low, high));
        Self { low, high, log }
    }
    /// 0 to 1 along the axis; NaN for what it cannot show.
    fn share(&self, v: f64) -> f64 {
        let v = if !self.log {
            v
        } else if v > 0. {
            v.log10()
        } else {
            f64::NAN
        };
        (v - self.low) / (self.high - self.low)
    }
    fn ticks(&self, count: usize) -> Vec<f64> {
        if !self.log {
            return ticks(self.low, self.high, count);
        }
        // 1, 2 and 5 of every decade, or the decades alone when they are many.
        let steps: &[f64] = if self.high - self.low > 4. { &[1.] } else { &[1., 2., 5.] };
        (self.low.floor() as i32..=self.high.ceil() as i32)
            .flat_map(|d| steps.iter().map(move |s| s * 10_f64.powi(d)))
            .filter(|v| (-1e-9..=1. + 1e-9).contains(&self.share(*v)))
            .collect()
    }
}

fn show_chart(ui: &mut egui::Ui, id: egui::Id, chart: &Chart) -> Option<f64> {
    let rect = ui.max_rect().shrink(6.);
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter_at(rect);
    let small = FontId::proportional(11.);
    let named = |c: &&Curve| c.color.is_some() && !c.name.is_empty();
    let areas = chart.areas.iter().filter(|a| !a.name.is_empty()).map(|a| (a.name.as_str(), a.color, a.dashed));
    let side = 56.;
    let legend = rect.translate(vec2(if chart.y_right { 12. } else { side }, 0.));
    let top = names(&painter, legend, chart.curves.iter().filter(named).map(|c| (c.name.as_str(), c.color.unwrap_or(0), c.dashed)).chain(areas));
    let (left, right) = if chart.y_right { (12., side) } else { (side, 4.) };
    let plot = Rect::from_min_max(rect.min + vec2(left, top + 4.), rect.max - vec2(right, 34.));
    if plot.width() < 40. || plot.height() < 40. {
        return None;
    }
    let every = |curve: fn(&Curve) -> &Vec<f64>, area: fn(&plc_runtime_client::analysis::Area) -> &Vec<f64>, mark: fn(&plc_runtime_client::analysis::Mark) -> f64| {
        chart.curves.iter().flat_map(curve).chain(chart.areas.iter().flat_map(area)).copied().chain(chart.marks.iter().map(mark)).collect::<Vec<f64>>()
    };
    let x = Along::new(&chart.x, every(|c| &c.x, |a| &a.x, |m| m.x).into_iter());
    let y = Along::new(&chart.y, every(|c| &c.y, |a| &a.y, |m| m.y).into_iter());
    let place = |vx: f64, vy: f64| -> Option<Pos2> {
        let (sx, sy) = (x.share(vx), y.share(vy));
        // Far outside is as good as at the edge, and fits a number of the painter.
        (sx.is_finite() && sy.is_finite()).then(|| Pos2::new(plot.left() + sx.clamp(-50., 50.) as f32 * plot.width(), plot.bottom() - sy.clamp(-50., 50.) as f32 * plot.height()))
    };
    let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.6));
    for v in x.ticks(((plot.width() / 70.) as usize).max(2)) {
        let at = plot.left() + x.share(v) as f32 * plot.width();
        painter.line_segment([Pos2::new(at, plot.top()), Pos2::new(at, plot.bottom())], grid);
        painter.text(Pos2::new(at, plot.bottom() + 3.), Align2::CENTER_TOP, number_short(v), small.clone(), theme::muted());
    }
    let (edge, align) = if chart.y_right { (plot.right() + 5., Align2::LEFT_CENTER) } else { (plot.left() - 5., Align2::RIGHT_CENTER) };
    for v in y.ticks(((plot.height() / 34.) as usize).max(2)) {
        let at = plot.bottom() - y.share(v) as f32 * plot.height();
        painter.line_segment([Pos2::new(plot.left(), at), Pos2::new(plot.right(), at)], grid);
        painter.text(Pos2::new(edge, at), align, number_short(v), small.clone(), theme::muted());
    }
    painter.text(Pos2::new(plot.center().x, rect.bottom()), Align2::CENTER_BOTTOM, &chart.x.name, small.clone(), theme::muted());
    // The name of the upright axis stands along it, as its numbers leave little room beside them.
    let galley = painter.layout_no_wrap(chart.y.name.clone(), small.clone(), theme::muted());
    let middle = Pos2::new(if chart.y_right { rect.right() - galley.size().y / 2. } else { rect.left() + galley.size().y / 2. }, plot.center().y);
    let start = middle + vec2(-galley.size().y / 2., galley.size().x / 2.);
    painter.add(egui::epaint::TextShape::new(start, galley, theme::muted()).with_angle(-std::f32::consts::FRAC_PI_2));
    painter.rect_stroke(plot, 0., Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);

    let inside = painter.with_clip_rect(plot);
    for area in &chart.areas {
        let corners: Vec<Pos2> = area.x.iter().zip(&area.y).filter_map(|(x, y)| place(*x, *y)).collect();
        let paint = color(area.color as usize);
        if area.dashed {
            let around: Vec<Pos2> = corners.iter().chain(corners.first()).copied().collect();
            inside.extend(Shape::dashed_line(&around, Stroke::new(1.4_f32, paint), 7., 5.));
        } else {
            inside.add(Shape::convex_polygon(corners, paint.gamma_multiply(0.14), Stroke::new(1_f32, paint.gamma_multiply(0.6))));
        }
    }
    let mut taken: Vec<Rect> = Vec::new();
    let mut nearest: Option<(f32, &Curve, usize)> = None;
    for curve in &chart.curves {
        let paint = curve.color.map_or(theme::muted().gamma_multiply(0.75), |c| color(c as usize));
        // A missing value is a hole in the line.
        let mut parts: Vec<Vec<(usize, Pos2)>> = vec![Vec::new()];
        for (n, (vx, vy)) in curve.x.iter().zip(&curve.y).enumerate() {
            let Some(at) = place(*vx, *vy) else {
                parts.push(Vec::new());
                continue;
            };
            let part = parts.last_mut().expect("there is always one");
            match part.last_mut() {
                // The newest moment of the same spot counts.
                Some(last) if (last.1 - at).length() < 0.8 => last.0 = n,
                _ => part.push((n, at)),
            }
        }
        let stroke = Stroke::new(if curve.color.is_none() { 1_f32 } else { 1.8 }, paint);
        for part in parts.iter().filter(|p| !p.is_empty()) {
            let line: Vec<Pos2> = part.iter().map(|p| p.1).collect();
            if curve.dots {
                for at in line {
                    inside.circle_filled(at, 1.8, paint);
                }
            } else if curve.dashed {
                inside.extend(Shape::dashed_line(&line, stroke, 5., 4.));
            } else {
                inside.add(Shape::line(line, stroke));
            }
        }
        let points: Vec<(usize, Pos2)> = parts.into_iter().flatten().collect();
        if let Some(&(_, end)) = points.last().filter(|_| curve.arrow) {
            if let Some((_, from)) = points.iter().rev().find(|(_, p)| (*p - end).length() > 6.) {
                arrow_head(&inside, *from, end, 10., paint);
            }
        }
        // The label where the curve leaves the plot, or ends in it.
        if let Some((_, at)) = points.iter().rev().find(|(_, p)| plot.contains(*p)).filter(|_| !curve.label.is_empty()) {
            let galley = inside.layout_no_wrap(curve.label.clone(), FontId::proportional(10.5), paint);
            let min = Pos2::new((at.x - galley.size().x - 3.).clamp(plot.left() + 2., plot.right() - galley.size().x - 2.), (at.y - galley.size().y - 1.).max(plot.top() + 1.));
            let spot = Rect::from_min_size(min, galley.size());
            if !taken.iter().any(|t| t.intersects(spot.expand(3.))) {
                inside.galley(min, galley, paint);
                taken.push(spot);
            }
        }
        if let Some(pointer) = response.hover_pos().filter(|_| named(&curve)) {
            for (n, at) in &points {
                let away = (pointer - *at).length();
                if away < 14. && nearest.is_none_or(|(d, _, _)| away < d) {
                    nearest = Some((away, curve, *n));
                }
            }
        }
    }
    let marks: Vec<_> = chart.marks.iter().filter_map(|m| Some((m, place(m.x, m.y)?))).collect();
    taken.extend(marks.iter().filter(|(m, _)| !m.bare).map(|(_, at)| Rect::from_center_size(*at, vec2(12., 12.))));
    for (mark, at) in marks {
        let paint = color(mark.color as usize);
        if !mark.bare {
            if mark.ring {
                inside.circle(at, 6., theme::editor(), Stroke::new(2.4_f32, paint));
            } else {
                inside.circle_filled(at, 5., paint);
            }
        }
        if mark.text.is_empty() {
            continue;
        }
        let galley = inside.layout_no_wrap(mark.text.clone(), FontId::proportional(12.), if mark.bare { paint } else { theme::text() });
        let size = galley.size() + vec2(10., 6.);
        let room = plot.shrink(2.);
        // Beside the mark where it covers least.
        let mut spots: Vec<Rect> = if mark.bare {
            vec![Rect::from_center_size(at, size)]
        } else {
            [(1., 1.), (1., -1.), (-1., -1.), (-1., 1.)]
                .iter()
                .flat_map(|(h, v)| [12., 34., 60.].map(|gap| Rect::from_center_size(at + vec2(h * (gap + size.x / 2.), v * (gap + size.y / 2.)), size)))
                .collect()
        };
        let covered = |r: &Rect| {
            let over: f32 = taken.iter().map(|t| t.intersect(*r)).filter(|i| i.is_positive()).map(|i| i.area()).sum();
            over + if room.contains_rect(*r) { 0. } else { 1e6 }
        };
        spots.sort_by(|a, b| covered(a).total_cmp(&covered(b)));
        let mut spot = spots[0];
        spot = spot.translate(vec2((room.left() - spot.left()).max(0.) - (spot.right() - room.right()).max(0.), (room.top() - spot.top()).max(0.) - (spot.bottom() - room.bottom()).max(0.)));
        if !mark.bare {
            inside.rect(spot, 3., theme::editor().gamma_multiply(0.92), Stroke::new(1_f32, paint), egui::StrokeKind::Inside);
        }
        inside.galley(spot.min + vec2(5., 3.), galley, theme::text());
        taken.push(spot);
    }
    let (_, curve, n) = nearest?;
    let when = curve.times_s.get(n).copied();
    let mut text = format!("{}
{}  {}
{}  {}", curve.name, chart.x.name, number(curve.x[n]), chart.y.name, number(curve.y[n]));
    if let Some(t) = when {
        text += &format!("
{}", time_text(t, 1.));
    }
    let clicked = response.clicked();
    response.on_hover_text_at_pointer(text);
    when.filter(|_| clicked)
}

fn show_lines(ui: &mut egui::Ui, id: egui::Id, lines: &Lines, at: Option<f64>) -> Option<f64> {
    let rect = ui.max_rect().shrink(6.);
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter_at(rect);
    let named: Vec<String> = lines.lines.iter().map(|l| if l.value.is_empty() { l.name.clone() } else { format!("{}  {}", l.name, l.value) }).collect();
    let top = names(&painter, rect.translate(vec2(56., 0.)), named.iter().zip(&lines.lines).map(|(name, l)| (name.as_str(), l.color, l.dashed)));
    let aside = if lines.right.is_some() { 48. } else { 4. };
    let plot = Rect::from_min_max(rect.min + vec2(56., top + 4.), rect.max - vec2(aside, 18.));
    if plot.height() < 20. {
        return None;
    }
    let span = |of: fn(&Line) -> &Vec<f64>, which: fn(&Line) -> bool| {
        lines.lines.iter().filter(|l| which(l)).flat_map(of).filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)))
    };
    let (start, end) = span(|l| &l.x, |_| true);
    if !start.is_finite() || end <= start {
        return None;
    }
    let shown = span(|l| &l.y, |l| !l.right);
    let shown = lines.bands.iter().filter_map(|b| b.y).fold(shown, |(l, h), [low, high]| (l.min(low), h.max(high)));
    let (low, high) = axis_range(shown, lines.from_zero, lines.least);
    let right = lines.right.as_ref().map(|axis| (axis, axis_range(span(|l| &l.y, |l| l.right), axis.from_zero, axis.least)));
    let width = end - start;
    let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.6));
    let small = FontId::proportional(11.);
    let x_of = |x: f64| plot.left() + ((x - start) / width) as f32 * plot.width();
    value_axis(&painter, plot, (low, high), theme::muted());
    let count = ((plot.width() / 80.) as usize).max(2);
    for x in if lines.time { time_ticks(start, end, count) } else { ticks(start, end, count) } {
        painter.line_segment([Pos2::new(x_of(x), plot.top()), Pos2::new(x_of(x), plot.bottom())], grid);
        let text = if lines.time { axis_time(x, width) } else { number_short(x) };
        painter.text(Pos2::new(x_of(x), plot.bottom() + 3.), Align2::CENTER_TOP, text, small.clone(), theme::muted());
    }
    painter.text(rect.min + vec2(0., 8.), Align2::LEFT_CENTER, &lines.y_name, small.clone(), theme::muted());
    if let Some((axis, (low, high))) = &right {
        for v in ticks(*low, *high, ((plot.height() / 30.) as usize).max(4)) {
            let y = plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height();
            painter.text(Pos2::new(plot.right() + 5., y), Align2::LEFT_CENTER, number_short(v), small.clone(), theme::muted());
        }
        painter.text(rect.right_top() + vec2(0., 8.), Align2::RIGHT_CENTER, &axis.name, small, theme::muted());
    } else if !lines.x_name.is_empty() {
        painter.text(rect.right_top() + vec2(0., 8.), Align2::RIGHT_CENTER, &lines.x_name, small, theme::muted());
    }
    painter.rect_stroke(plot, 0., Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);
    let inside = painter.with_clip_rect(plot);
    for band in &lines.bands {
        let y_of = |v: f64| plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height();
        let [from, to] = band.x.map_or([plot.left(), plot.right()], |x| x.map(x_of));
        let [under, over] = band.y.map_or([plot.bottom(), plot.top()], |y| y.map(y_of));
        let part = Rect::from_min_max(Pos2::new(from, over), Pos2::new(to, under)).intersect(plot);
        let paint = color(band.color as usize);
        inside.rect_filled(part, 0., paint.gamma_multiply(0.13));
        if band.y.is_some() {
            for y in [over, under] {
                inside.line_segment([Pos2::new(part.left(), y), Pos2::new(part.right(), y)], Stroke::new(1_f32, paint.gamma_multiply(0.45)));
            }
        }
        // Above a level, where the curve inside it is not covered, when there is room.
        let (at, align) = if band.y.is_some() && part.top() - plot.top() > 16. { (vec2(-4., -1.), Align2::RIGHT_BOTTOM) } else { (vec2(-4., 2.), Align2::RIGHT_TOP) };
        inside.text(part.right_top() + at, align, &band.name, FontId::proportional(10.5), paint);
    }
    for line in &lines.lines {
        let (low, high) = match &right {
            Some((_, range)) if line.right => *range,
            _ => (low, high),
        };
        let y_of = |v: f64| plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height();
        let points = trace(line.x.iter().copied().zip(line.y.iter().copied()), line.x.len(), plot, start, width, y_of, false);
        let stroke = Stroke::new(1.8_f32, color(line.color as usize));
        if line.dashed {
            inside.extend(Shape::dashed_line(&points, stroke, 6., 4.));
        } else {
            inside.add(Shape::line(points, stroke));
        }
    }
    // The flags' names stand at the top, each under those it would cover.
    let mut taken: Vec<Rect> = Vec::new();
    for flag in lines.flags.iter().filter(|f| (start..=end).contains(&f.x)) {
        let (x, paint) = (x_of(flag.x), color(flag.color as usize));
        inside.extend(Shape::dashed_line(&[Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.4_f32, paint), 5., 4.));
        let galley = inside.layout_no_wrap(flag.text.clone(), FontId::proportional(11.5), paint);
        let left = if x + 4. + galley.size().x > plot.right() { x - 4. - galley.size().x } else { x + 4. };
        let mut spot = Rect::from_min_size(Pos2::new(left, plot.top() + 3.), galley.size());
        while taken.iter().any(|t| t.intersects(spot)) && spot.bottom() < plot.bottom() {
            spot = spot.translate(vec2(0., spot.height() + 2.));
        }
        inside.rect_filled(spot.expand(1.), 2., theme::editor().gamma_multiply(0.8));
        inside.galley(spot.min, galley, paint);
        taken.push(spot);
    }
    if let Some(at) = at.filter(|t| lines.time && (start..=end).contains(t)) {
        let x = x_of(at);
        inside.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.5_f32, theme::accent()));
        let galley = inside.layout_no_wrap(format!("A  {}", axis_time(at, width)), FontId::proportional(11.), theme::accent());
        let left = (x + 4.).min(plot.right() - galley.size().x - 4.);
        inside.galley(Pos2::new(left, plot.top() + 3.), galley, theme::accent());
    }
    let pointer = response.hover_pos().filter(|p| plot.contains(*p))?;
    let x = start + ((pointer.x - plot.left()) / plot.width()) as f64 * width;
    inside.line_segment([Pos2::new(pointer.x, plot.top()), Pos2::new(pointer.x, plot.bottom())], Stroke::new(1_f32, theme::muted().gamma_multiply(0.6)));
    let mut text = if lines.time { axis_time(x, width) } else { number_short(x) };
    for line in &lines.lines {
        let after = line.x.partition_point(|v| *v < x);
        let near = if after > 0 && line.x.get(after).is_none_or(|v| v - x > x - line.x[after - 1]) { after - 1 } else { after };
        if let Some(y) = line.y.get(near) {
            text += &format!("\n{}  {}", line.name, number(*y));
        }
    }
    let clicked = response.clicked();
    response.on_hover_text_at_pointer(text);
    (clicked && lines.time).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outer_ring_is_a_round_number_over_the_largest_vector() {
        for (largest, full) in [(230., 250.), (9.98, 12.), (0.017, 0.02), (1., 1.2), (0., 1.), (f64::NAN, 1.)] {
            assert!((full_scale(largest) - full).abs() < 1e-9, "{largest}: {}", full_scale(largest));
        }
    }

    #[test]
    fn an_axis_keeps_noise_small_and_stands_on_zero() {
        assert_eq!(axis_range((3., 7.), true, 0.), (0., 7.35));
        let (low, high) = axis_range((229.9, 230.1), false, 4.);
        assert!(high - low >= 4. && (low + high - 460.).abs() < 1e-6);
        assert_eq!(axis_range((f64::INFINITY, f64::NEG_INFINITY), true, 0.), (0., 1.));
    }

    #[test]
    fn a_logarithmic_axis_has_its_decades_and_no_zero() {
        let axis = |range, log| ChartAxis { name: String::new(), range, log };
        let along = Along::new(&axis(Some([0.1, 100.]), true), std::iter::empty());
        assert!((along.share(1.) - 1. / 3.).abs() < 1e-9 && along.share(0.).is_nan());
        let shown: Vec<String> = along.ticks(5).into_iter().map(number_short).collect();
        assert_eq!(shown, ["0.1", "0.2", "0.5", "1", "2", "5", "10", "20", "50", "100"]);
        let free = Along::new(&axis(None, false), [2., f64::NAN, 4.].into_iter());
        assert!(free.low < 2. && free.high > 4. && free.high < 5.);
        // Nothing to show still gives an axis.
        assert!(Along::new(&axis(None, true), std::iter::empty()).share(1.).is_finite());
    }

    #[test]
    fn a_click_on_a_path_gives_its_moment_and_a_button_its_id() {
        use plc_runtime_client::analysis::{Action, Path};
        let path = Path { name: "Z".into(), x: vec![-10., 0., 10.], y: vec![-10., 0., 10.], times_s: vec![1., 2., 3.], ..Default::default() };
        let plane = Panel::Plane(Plane { range: Some([-10., 10., -10., 10.]), paths: vec![path], ..Default::default() });
        let values = Panel::Values(Values { actions: vec![Action { id: "reset".into(), name: "Reset to zero".into(), hint: String::new() }], ..Default::default() });
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(400., 400.));
        let run = |panel: &Panel, at: Pos2| {
            let ctx = egui::Context::default();
            let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let mut did = None;
            for events in [vec![], vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
                let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
                let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| did = show(ui, ui.scope_id().with("x"), panel, None).or(did.take()));
                });
            }
            did
        };
        // The middle of the plot: left 6 + 56, top 6 + 18 + 4, right 6 + 4, bottom 6 + 18.
        assert_eq!(run(&plane, Pos2::new(226., 202.)), Some(Did::Moment(2.)));
        assert_eq!(run(&plane, Pos2::new(300., 300.)), None);
        let curve = Curve { name: "Z".into(), color: Some(0), x: vec![0., 5., 10.], y: vec![0., 5., 10.], times_s: vec![1., 2., 3.], ..Default::default() };
        let axis = || ChartAxis { name: "x".into(), range: Some([0., 10.]), log: false };
        let chart = Panel::Chart(Chart { x: axis(), y: axis(), curves: vec![curve], ..Default::default() });
        // Left 6 + 56, right 6 + 4, top 6 + 18 + 4, bottom 6 + 34.
        assert_eq!(run(&chart, Pos2::new(226., 194.)), Some(Did::Moment(2.)));
        assert_eq!(run(&values, Pos2::new(20., 24.)), Some(Did::Press("reset".into())));
    }

    #[test]
    fn angles_count_counter_clockwise_from_the_right() {
        let center = Pos2::new(100., 100.);
        assert!((tip(center, 50., 1., 0.) - Pos2::new(150., 100.)).length() < 1e-3);
        assert!((tip(center, 50., 1., 90.) - Pos2::new(100., 50.)).length() < 1e-3);
        assert!((tip(center, 50., 0.5, -90.) - Pos2::new(100., 125.)).length() < 1e-3);
    }
}
