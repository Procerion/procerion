//! Draws the panels an analysis gives (`plc_runtime_client::analysis::Panel`) in a view of the
//! scope: a phasor diagram, a table, bars, lines, values and texts, in Studio's colours.
use crate::i18n::format;
use crate::scope::{color, padded, ticks, time_text, trace, value_axis};
use crate::theme;
use eframe::egui::{self, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};
use plc_runtime_client::analysis::{Bars, Level, Lines, Panel, Phasors, Scale, Table, Values, Vector};

/// Draws `panel` over the whole of `ui`. `at`: cursor A in seconds. A click in lines over time
/// gives the moment clicked.
pub fn show(ui: &mut egui::Ui, id: egui::Id, panel: &Panel, at: Option<f64>) -> Option<f64> {
    match panel {
        Panel::Phasors(phasors) => show_phasors(ui, id, phasors),
        Panel::Table(table) => show_table(ui, id, table),
        Panel::Bars(bars) => show_bars(ui, id, bars),
        Panel::Lines(lines) => return show_lines(ui, id, lines, at),
        Panel::Values(values) => show_values(ui, id, values),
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

fn show_values(ui: &mut egui::Ui, id: egui::Id, values: &Values) {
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
        });
    });
}

/// The names of lines or series with their colours along the top; how high it is.
fn names<'a>(painter: &egui::Painter, area: Rect, names: impl Iterator<Item = (&'a str, u32, bool)>) -> f32 {
    let mut x = area.left();
    for (name, n, dashed) in names {
        let galley = painter.layout_no_wrap(name.to_owned(), FontId::proportional(11.5), theme::text());
        let y = area.top() + 8.;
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
    18.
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

fn show_lines(ui: &mut egui::Ui, id: egui::Id, lines: &Lines, at: Option<f64>) -> Option<f64> {
    let rect = ui.max_rect().shrink(6.);
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter_at(rect);
    let top = names(&painter, rect.translate(vec2(56., 0.)), lines.lines.iter().map(|l| (l.name.as_str(), l.color, l.dashed)));
    let plot = Rect::from_min_max(rect.min + vec2(56., top + 4.), rect.max - vec2(4., 18.));
    if plot.height() < 20. {
        return None;
    }
    let span = |of: fn(&plc_runtime_client::analysis::Line) -> &Vec<f64>| {
        lines.lines.iter().flat_map(of).filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)))
    };
    let (start, end) = span(|l| &l.x);
    if !start.is_finite() || end <= start {
        return None;
    }
    let (low, high) = padded(span(|l| &l.y));
    let width = end - start;
    let grid = Stroke::new(1_f32, theme::border().gamma_multiply(0.6));
    let small = FontId::proportional(11.);
    let x_of = |x: f64| plot.left() + ((x - start) / width) as f32 * plot.width();
    let y_of = |v: f64| plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height();
    value_axis(&painter, plot, (low, high), theme::muted());
    for x in ticks(start, end, ((plot.width() / 110.) as usize).max(2)) {
        painter.line_segment([Pos2::new(x_of(x), plot.top()), Pos2::new(x_of(x), plot.bottom())], grid);
        let text = if lines.time { time_text(x, width) } else { number_short(x) };
        painter.text(Pos2::new(x_of(x), plot.bottom() + 3.), Align2::CENTER_TOP, text, small.clone(), theme::muted());
    }
    painter.text(rect.min + vec2(0., 8.), Align2::LEFT_CENTER, &lines.y_name, small.clone(), theme::muted());
    if !lines.x_name.is_empty() {
        painter.text(rect.right_top() + vec2(0., 8.), Align2::RIGHT_CENTER, &lines.x_name, small, theme::muted());
    }
    painter.rect_stroke(plot, 0., Stroke::new(1_f32, theme::border()), egui::StrokeKind::Inside);
    let inside = painter.with_clip_rect(plot);
    for line in &lines.lines {
        let points = trace(line.x.iter().copied().zip(line.y.iter().copied()), line.x.len(), plot, start, width, y_of, false);
        let stroke = Stroke::new(1.8_f32, color(line.color as usize));
        if line.dashed {
            inside.extend(Shape::dashed_line(&points, stroke, 6., 4.));
        } else {
            inside.add(Shape::line(points, stroke));
        }
    }
    if let Some(at) = at.filter(|t| lines.time && (start..=end).contains(t)) {
        let x = x_of(at);
        inside.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.5_f32, theme::accent()));
        let galley = inside.layout_no_wrap(format!("A  {}", time_text(at, width)), FontId::proportional(11.), theme::accent());
        let left = (x + 4.).min(plot.right() - galley.size().x - 4.);
        inside.galley(Pos2::new(left, plot.top() + 3.), galley, theme::accent());
    }
    let pointer = response.hover_pos().filter(|p| plot.contains(*p))?;
    let x = start + ((pointer.x - plot.left()) / plot.width()) as f64 * width;
    inside.line_segment([Pos2::new(pointer.x, plot.top()), Pos2::new(pointer.x, plot.bottom())], Stroke::new(1_f32, theme::muted().gamma_multiply(0.6)));
    let mut text = if lines.time { time_text(x, width) } else { number_short(x) };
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
    fn angles_count_counter_clockwise_from_the_right() {
        let center = Pos2::new(100., 100.);
        assert!((tip(center, 50., 1., 0.) - Pos2::new(150., 100.)).length() < 1e-3);
        assert!((tip(center, 50., 1., 90.) - Pos2::new(100., 50.)).length() < 1e-3);
        assert!((tip(center, 50., 0.5, -90.) - Pos2::new(100., 125.)).length() < 1e-3);
    }
}
