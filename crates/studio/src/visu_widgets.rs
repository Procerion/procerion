use crate::visu_alarms::AlarmStatus;
use crate::visu_design::{DataRow, Kind, Severity};
use crate::visu_native::{Colors, SignalSource, WidgetSignal};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Shape, Stroke};
use std::f32::consts::{PI, TAU};

const RUNNING: Color32 = Color32::from_rgb(76, 186, 96);
const ALARM: Color32 = Color32::from_rgb(232, 84, 72);
const WARNING: Color32 = Color32::from_rgb(247, 171, 56);
const SAMPLE_SERIES: &[f64] = &[3., 5., 4., 8., 7., 10., 9.];

/// Lucide icons a component draws itself; the Web export bundles them.
pub fn icons(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Kpi => &["activity"],
        Kind::PvArray => &["solar-panel"],
        Kind::Inverter => &["zap"],
        Kind::Grid => &["utility-pole"],
        Kind::PowerMeter => &["plug-zap"],
        Kind::Irradiance => &["sun"],
        Kind::Weather => &["cloud-sun"],
        Kind::HvacZone => &["snowflake"],
        Kind::AirQuality => &["wind"],
        Kind::EnergyFlow => &["zap", "solar-panel", "battery", "utility-pole", "house"],
        Kind::Jog => &[
            "arrow-up",
            "arrow-down",
            "arrow-left",
            "arrow-right",
            "crosshair",
        ],
        _ => &[],
    }
}

/// Interprets operator-facing state text. `None` means the state is unknown.
pub fn state_on(value: &str) -> Option<bool> {
    let value = value.trim().to_lowercase();
    match value.as_str() {
        "on" | "true" | "running" | "run" | "open" | "auto" | "active" | "yes" => Some(true),
        "off" | "false" | "stopped" | "stop" | "closed" | "inactive" | "no" => Some(false),
        _ => crate::visu_design::parse_number(&value).map(|v| v > 0.),
    }
}

/// Whether a widget moves with this value when the source animates: flows always, a fan,
/// pump or motor while it runs, a status list while a row is in alarm (it blinks).
pub fn animated(kind: Kind, value: &str) -> bool {
    match kind {
        Kind::Pipe | Kind::EnergyFlow => true,
        Kind::Fan | Kind::Pump | Kind::Motor => state_on(value) == Some(true),
        Kind::StatusList => status_rows(value)
            .iter()
            .any(|(_, state)| *state == StatusLamp::Alarm),
        _ => false,
    }
}

/// The colour of a value at a limit level: yellow for a warning, red for an alarm.
pub fn level_color(level: crate::visu_design::Level, colors: Colors) -> Color32 {
    match level {
        crate::visu_design::Level::Alarm => ALARM,
        crate::visu_design::Level::Warning => WARNING,
        crate::visu_design::Level::Normal => colors.text,
    }
}

/// The fill of a gauge, bar, progress or tank beyond a limit: yellow for a warning (distinct
/// from the orange accent of a normal fill), red for an alarm.
pub fn fill_level_color(level: crate::visu_design::Level) -> Option<Color32> {
    match level {
        crate::visu_design::Level::Alarm => Some(ALARM),
        crate::visu_design::Level::Warning => Some(Color32::from_rgb(232, 196, 40)),
        crate::visu_design::Level::Normal => None,
    }
}

/// A number rounded to `decimals` digits after the point; anything else as it is.
pub fn rounded(value: &str, decimals: Option<u8>) -> String {
    match (decimals, crate::visu_design::parse_number(value)) {
        (Some(decimals), Some(number)) if number.is_finite() => format!("{number:.*}", decimals as usize),
        _ => value.to_owned(),
    }
}

/// A value with its unit, unless there is no value.
pub fn with_unit(value: &str, unit: &str) -> String {
    let (value, unit) = (value.trim(), unit.trim());
    if unit.is_empty() || value.is_empty() || value == "—" {
        value.to_owned()
    } else {
        format!("{value} {unit}")
    }
}

/// Alarm lamps blink once a second while the source animates.
fn blink_dim(clock: Option<f64>) -> bool {
    clock.is_some_and(|time| time.rem_euclid(1.) >= 0.5)
}

/// The signed flow a value describes: a number with or without unit (`-77.4 kW`, `−3`), or
/// a state word (on = 1, off = 0). The sign gives the direction.
pub fn flow_rate(value: &str) -> Option<f64> {
    let value = value.trim().replace('−', "-");
    let number: String = value
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ',' | 'e' | 'E'))
        .collect();
    crate::visu_design::parse_number(&number)
        .or_else(|| state_on(&value).map(|on| if on { 1. } else { 0. }))
}

/// Where a pipe crosses over another: a short stroke in the canvas colour along the pipe, a
/// little wider than it, so the pipe below shows a gap and this one bridges it.
fn bridge_gaps(
    painter: &egui::Painter,
    rect: Rect,
    bridges: &[[u32; 2]],
    course: &[egui::Pos2],
    thickness: f32,
    scale: f32,
    background: egui::Color32,
) {
    for [x, y] in bridges {
        let at = rect.min + vec2(*x as f32, *y as f32) * scale;
        // The segment the bridge lies on gives its direction.
        let Some(direction) = course
            .windows(2)
            .min_by(|a, b| {
                let distance = |s: &[egui::Pos2]| distance_to_segment(at, s[0], s[1]);
                distance(a).total_cmp(&distance(b))
            })
            .map(|s| (s[1] - s[0]).normalized())
        else {
            continue;
        };
        let half = direction * (thickness * 1.3);
        painter.line_segment([at - half, at + half], Stroke::new(thickness + 6. * scale, background));
    }
}

fn distance_to_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0., 1.);
    (a + ab * t - p).length()
}

/// Dots moving from `from` to `to`, `travelled` pixels along; or, without a clock, one
/// chevron in the middle showing the direction.
fn flow_marks(
    painter: &egui::Painter,
    from: egui::Pos2,
    to: egui::Pos2,
    travelled: Option<f32>,
    size: f32,
    color: Color32,
) {
    let length = from.distance(to);
    if length < size * 2. {
        return;
    }
    let direction = (to - from) / length;
    match travelled {
        Some(travelled) => {
            let spacing = size * 5.;
            let mut at = travelled.rem_euclid(spacing);
            while at < length {
                painter.circle_filled(from + direction * at, size * 0.55, color);
                at += spacing;
            }
        }
        None => {
            let middle = from + (to - from) * 0.5;
            let normal = vec2(-direction.y, direction.x);
            let back = middle - direction * size;
            painter.add(Shape::line(
                vec![back + normal * size, middle + direction * size * 0.4, back - normal * size],
                Stroke::new((size * 0.45).max(1.), color),
            ));
        }
    }
}

/// The Energy flow text (`PV | battery | grid | load`) from one binding per branch, each
/// with its unit. Unbound branches and sample sources show the sample's part.
pub fn energy_branches(rows: &[DataRow], signals: &dyn SignalSource, sample: &str) -> String {
    let samples = parts(sample);
    (0..crate::visu_design::ENERGY_BRANCHES.len())
        .map(|index| {
            let fallback = samples.get(index).copied().unwrap_or("—").to_owned();
            let Some(row) = rows.get(index).filter(|row| !row.binding.trim().is_empty()) else {
                return if signals.live() { "—".to_owned() } else { fallback };
            };
            match signals.signal(&row.binding) {
                WidgetSignal::Sample => fallback,
                signal => {
                    let value = rounded(&row_value(signal), row.decimals);
                    let unit = row.unit.trim();
                    if unit.is_empty() || value == "—" {
                        value
                    } else {
                        format!("{value} {unit}")
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The status list text (`label=state | …`) from one binding per lamp. A lamp whose signal
/// is on shows the colour its severity gives (Info/Low green, Medium yellow, High red); a
/// status word such as Fault or Warning sets the colour itself. Sample sources show every
/// lamp on.
pub fn status_lamps(rows: &[DataRow], signals: &dyn SignalSource) -> String {
    rows.iter()
        .map(|row| {
            let label = row.label.trim().replace('|', "/").replace('=', ":");
            let on = match row.severity {
                Severity::High => "alarm",
                Severity::Medium => "warning",
                Severity::Low | Severity::Info => "on",
            };
            let state = if row.binding.trim().is_empty() {
                if signals.live() { "off".to_owned() } else { on.to_owned() }
            } else {
                match signals.signal(&row.binding) {
                    WidgetSignal::Sample => on.to_owned(),
                    signal => {
                        let value = row_value(signal).trim().to_lowercase();
                        match value.as_str() {
                            "warning" | "warn" | "medium" | "alarm" | "fault" | "error" | "high"
                            | "trip" | "ok" => value,
                            _ if state_on(&value) == Some(true) => on.to_owned(),
                            _ => "off".to_owned(),
                        }
                    }
                }
            };
            format!("{label}={state}")
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn parts(value: &str) -> Vec<&str> {
    value.split('|').map(str::trim).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusLamp {
    On,
    Off,
    Warning,
    Alarm,
}

/// Parses `Label=state | Label=state`; rows without a state are shown as off.
pub fn status_rows(value: &str) -> Vec<(&str, StatusLamp)> {
    parts(value)
        .into_iter()
        .filter(|row| !row.is_empty())
        .map(|row| {
            let (label, state) = row.rsplit_once('=').unwrap_or((row, ""));
            let state = state.trim().to_lowercase();
            let lamp = match state.as_str() {
                "warning" | "warn" | "medium" => StatusLamp::Warning,
                "alarm" | "fault" | "error" | "high" | "trip" => StatusLamp::Alarm,
                _ if state_on(&state) == Some(true) || state == "ok" => StatusLamp::On,
                _ => StatusLamp::Off,
            };
            (label.trim(), lamp)
        })
        .collect()
}

pub fn paint(
    painter: &egui::Painter,
    rect: Rect,
    body: Rect,
    preset: &crate::visu_design::Preset,
    scale: f32,
    colors: Colors,
    value: &str,
    series: Option<&[f64]>,
    clock: Option<f64>,
) {
    let kind = preset.kind;
    let font = |size: f32| FontId::proportional((size * scale).max(7.));
    let line = (1.5 * scale).max(1.);
    let state_fill = |state: Option<bool>| match state {
        Some(true) => RUNNING,
        Some(false) => colors.border,
        None => colors.editor,
    };
    let percent = crate::visu_native::gauge_percent(value);
    let text = |pos, align, text: &str, size: f32, color| {
        painter.text(pos, align, text, font(size), color);
    };
    match kind {
        // A rectangle with its own style is already painted in its colours by the frame.
        Kind::Rectangle if preset.style.is_some() => {}
        Kind::Rectangle => {
            painter.rect(
                rect.shrink(1.),
                6. * scale,
                colors.toolbar,
                Stroke::new(line, colors.border),
                egui::StrokeKind::Inside,
            );
        }
        Kind::Ellipse => {
            let radius = rect.shrink(1.).size() / 2.;
            let points = (0..64)
                .map(|i| {
                    let angle = TAU * i as f32 / 64.;
                    rect.center() + vec2(angle.cos() * radius.x, angle.sin() * radius.y)
                })
                .collect();
            painter.add(Shape::convex_polygon(
                points,
                colors.toolbar,
                Stroke::new(line, colors.border),
            ));
        }
        Kind::Line => {
            let points = if rect.width() >= rect.height() {
                [rect.left_center(), rect.right_center()]
            } else {
                [rect.center_top(), rect.center_bottom()]
            };
            painter.line_segment(points, Stroke::new((2. * scale).max(1.), colors.muted));
        }
        Kind::Pipe if preset.points.len() >= 2 || preset.duct => {
            // A pipe with bends: the course through its points, with the flow along it. A duct
            // is wider, filled, with square ends.
            let duct = preset.duct;
            let course: Vec<egui::Pos2> = if preset.points.len() >= 2 {
                preset.points.iter().map(|[x, y]| rect.min + vec2(*x as f32, *y as f32) * scale).collect()
            } else if rect.width() >= rect.height() {
                vec![rect.left_center(), rect.right_center()]
            } else {
                vec![rect.center_top(), rect.center_bottom()]
            };
            let cross = if preset.points.len() >= 2 { f32::INFINITY } else { rect.width().min(rect.height()) };
            let thickness = if duct { (22. * scale).min(cross).max(4.) } else { (12. * scale).max(2.) };
            bridge_gaps(painter, rect, &preset.bridges, &course, thickness, scale, colors.editor);
            painter.add(Shape::line(course.clone(), Stroke::new(thickness, colors.border)));
            if duct {
                painter.add(Shape::line(course.clone(), Stroke::new(thickness - 3. * scale, colors.toolbar)));
            }
            for point in &course {
                if !duct {
                    painter.circle_filled(*point, thickness / 2., colors.border);
                }
            }
            if duct {
                // Square joints: fill the corners the strokes leave open.
                for point in &course[1..course.len() - 1] {
                    painter.rect_filled(Rect::from_center_size(*point, vec2(thickness, thickness)), 0., colors.border);
                    painter.rect_filled(Rect::from_center_size(*point, vec2(thickness - 3. * scale, thickness - 3. * scale)), 0., colors.toolbar);
                }
            }
            let rate = flow_rate(value).unwrap_or(0.) * if preset.reverse_flow { -1. } else { 1. };
            if rate != 0. {
                if !duct {
                    painter.add(Shape::line(course.clone(), Stroke::new(thickness * 0.4, colors.accent)));
                }
                let course: Vec<egui::Pos2> = if rate > 0. { course } else { course.into_iter().rev().collect() };
                let speed = crate::visu_design::parse_number(&preset.flow_scale)
                    .filter(|full| *full > 0.)
                    .map_or(1., |full| (rate.abs() / full).clamp(0.15, 2.5));
                let size = if duct { (thickness * 0.25).max(2.) } else { (thickness * 0.4).max(2.) };
                let mark = if duct { colors.accent } else { colors.editor };
                match clock {
                    Some(time) => {
                        // Dots spaced along the whole course, so they turn the bends.
                        let spacing = size * 5.;
                        let mut at = ((time * 40. * speed) as f32 * scale).rem_euclid(spacing);
                        let mut start = 0.;
                        for pair in course.windows(2) {
                            let length = pair[0].distance(pair[1]);
                            while at < start + length {
                                let t = (at - start) / length.max(f32::EPSILON);
                                painter.circle_filled(pair[0] + (pair[1] - pair[0]) * t, size * 0.55, mark);
                                at += spacing;
                            }
                            start += length;
                        }
                    }
                    None => {
                        for pair in course.windows(2) {
                            flow_marks(painter, pair[0], pair[1], None, size, mark);
                        }
                    }
                }
            }
        }
        Kind::Pipe => {
            let horizontal = rect.width() >= rect.height();
            let cross = if horizontal {
                rect.height()
            } else {
                rect.width()
            };
            let thickness = (cross * 0.7).min(16. * scale).max(2.);
            let inset = thickness / 2.;
            let points = if horizontal {
                [
                    rect.left_center() + vec2(inset, 0.),
                    rect.right_center() - vec2(inset, 0.),
                ]
            } else {
                [
                    rect.center_top() + vec2(0., inset),
                    rect.center_bottom() - vec2(0., inset),
                ]
            };
            bridge_gaps(painter, rect, &preset.bridges, &points, thickness, scale, colors.editor);
            painter.line_segment(points, Stroke::new(thickness, colors.border));
            for point in points {
                painter.circle_filled(point, inset, colors.border);
            }
            let rate = flow_rate(value).unwrap_or(0.) * if preset.reverse_flow { -1. } else { 1. };
            if rate != 0. {
                painter.line_segment(points, Stroke::new(thickness * 0.4, colors.accent));
                let [start, end] = if rate > 0. { points } else { [points[1], points[0]] };
                // With a full-speed value the flow moves faster or slower with the value.
                let speed = crate::visu_design::parse_number(&preset.flow_scale)
                    .filter(|full| *full > 0.)
                    .map_or(1., |full| (rate.abs() / full).clamp(0.15, 2.5));
                let travelled = clock.map(|time| (time * 40. * speed) as f32 * scale);
                flow_marks(painter, start, end, travelled, (thickness * 0.4).max(2.), colors.editor);
            }
        }
        Kind::Tank => {
            let height = body.height() - 4. * scale;
            let width = (body.width() - 44. * scale).min(height * 0.75).max(12.);
            let vessel = Rect::from_center_size(
                pos2(body.center().x - 16. * scale, body.center().y),
                vec2(width, height),
            );
            let radius = (width * 0.22).min(height * 0.2).min(60.);
            painter.rect_filled(vessel, radius, colors.editor);
            if let Some(percent) = percent {
                let level = Rect::from_min_max(
                    pos2(
                        vessel.left(),
                        vessel.bottom() - vessel.height() * percent as f32 / 100.,
                    ),
                    vessel.max,
                );
                painter
                    .with_clip_rect(level.intersect(painter.clip_rect()))
                    .rect_filled(vessel, radius, colors.accent.gamma_multiply(0.85));
            }
            painter.rect_stroke(
                vessel,
                radius,
                Stroke::new(line, colors.border),
                egui::StrokeKind::Inside,
            );
            for step in 0..=4 {
                let y = vessel.bottom() - vessel.height() * step as f32 / 4.;
                painter.line_segment(
                    [
                        pos2(vessel.right() + 4. * scale, y),
                        pos2(vessel.right() + 10. * scale, y),
                    ],
                    Stroke::new(1.0_f32, colors.muted),
                );
                text(
                    pos2(vessel.right() + 13. * scale, y),
                    Align2::LEFT_CENTER,
                    &format!("{} %", step * 25),
                    10.,
                    colors.muted,
                );
            }
            value_badge(painter, vessel.center(), value, font(14.), colors);
        }
        Kind::Bar => {
            let vertical = body.height() >= body.width();
            let label_room = 22. * scale;
            let track = if vertical {
                let width = (body.width() * 0.45).min(36. * scale);
                Rect::from_min_max(
                    pos2(body.center().x - width / 2., body.top() + label_room),
                    pos2(body.center().x + width / 2., body.bottom()),
                )
            } else {
                let height = (body.height() * 0.4).min(24. * scale);
                Rect::from_min_max(
                    pos2(body.left(), body.bottom() - height),
                    pos2(body.right(), body.bottom()),
                )
            };
            painter.rect_filled(track, 3. * scale, colors.editor);
            if let Some(percent) = percent {
                let fraction = percent as f32 / 100.;
                let fill = if vertical {
                    Rect::from_min_max(
                        pos2(track.left(), track.bottom() - track.height() * fraction),
                        track.max,
                    )
                } else {
                    Rect::from_min_max(
                        track.min,
                        pos2(track.left() + track.width() * fraction, track.bottom()),
                    )
                };
                painter.rect_filled(fill, 3. * scale, colors.accent);
            }
            painter.rect_stroke(
                track,
                3. * scale,
                Stroke::new(1.0_f32, colors.border),
                egui::StrokeKind::Inside,
            );
            let anchor = if vertical {
                pos2(body.center().x, body.top())
            } else {
                body.left_top()
            };
            let align = if vertical {
                Align2::CENTER_TOP
            } else {
                Align2::LEFT_TOP
            };
            text(anchor, align, value, 16., colors.text);
        }
        Kind::Progress => {
            let track = Rect::from_min_size(
                pos2(body.left(), body.bottom() - 12. * scale),
                vec2(body.width(), 10. * scale),
            );
            painter.rect_filled(track, 5. * scale, colors.editor);
            if let Some(percent) = percent {
                let mut fill = track;
                fill.set_width(track.width() * percent as f32 / 100.);
                painter.rect_filled(fill, 5. * scale, colors.accent);
            }
            text(body.left_top(), Align2::LEFT_TOP, value, 20., colors.text);
        }
        Kind::Battery => {
            let height = (body.height() * 0.6).min(48. * scale);
            let width = (height * 1.9).min(body.width() * 0.45);
            let shell = Rect::from_min_size(
                pos2(body.left(), body.center().y - height / 2.),
                vec2(width, height),
            );
            let nub = Rect::from_center_size(
                shell.right_center() + vec2(3. * scale, 0.),
                vec2(5. * scale, height * 0.4),
            );
            painter.rect_filled(nub, 1., colors.border);
            painter.rect_filled(shell, 4. * scale, colors.editor);
            if let Some(percent) = percent {
                let color = if percent > 20. { RUNNING } else { ALARM };
                let inner = shell.shrink(3. * scale);
                let mut fill = inner;
                fill.set_width(inner.width() * percent as f32 / 100.);
                painter.rect_filled(fill, 2. * scale, color);
            }
            painter.rect_stroke(
                shell,
                4. * scale,
                Stroke::new(line, colors.border),
                egui::StrokeKind::Inside,
            );
            text(
                pos2(nub.right() + 12. * scale, body.center().y),
                Align2::LEFT_CENTER,
                value,
                24.,
                colors.text,
            );
        }
        Kind::Pump | Kind::Valve | Kind::Motor | Kind::Fan | Kind::Damper => {
            let state = state_on(value);
            let show_label = body.height() > 64. * scale;
            let label_room = if show_label { 16. * scale } else { 0. };
            let size = body.width().min(body.height() - label_room).max(8.);
            let area = Rect::from_center_size(
                pos2(
                    body.center().x,
                    body.top() + (body.height() - label_room) / 2.,
                ),
                vec2(size, size),
            );
            // A running fan turns its blades; a running pump or motor turns a ring of dots.
            let spin = clock
                .filter(|_| state == Some(true))
                .map_or(0., |time| (time * if kind == Kind::Fan { 3.5 } else { 2.2 }).rem_euclid(TAU as f64) as f32);
            paint_symbol(painter, area, kind, state_fill(state), line, colors, spin);
            // A valve with a position (0–100) shows how far it is open.
            let position = (kind == Kind::Valve)
                .then(|| crate::visu_design::parse_number(value.trim_end_matches('%')))
                .flatten()
                .map(|percent| percent.clamp(0., 100.));
            if let Some(percent) = position {
                let track = Rect::from_min_size(
                    pos2(area.left() + area.width() * 0.1, area.bottom() - 4. * scale),
                    vec2(area.width() * 0.8, (4. * scale).max(2.)),
                );
                painter.rect_filled(track, 2., colors.editor);
                let mut fill = track;
                fill.set_width(track.width() * percent as f32 / 100.);
                painter.rect_filled(fill, 2., if percent > 0. { RUNNING } else { colors.border });
            }
            if show_label {
                let label = match position {
                    Some(percent) => format!("{} %", crate::visu_native::shown_number(&format!("{percent:.0}"))),
                    None => value.to_owned(),
                };
                text(
                    body.center_bottom(),
                    Align2::CENTER_BOTTOM,
                    &label,
                    11.,
                    colors.muted,
                );
            }
        }
        Kind::Kpi
        | Kind::PvArray
        | Kind::Inverter
        | Kind::Grid
        | Kind::PowerMeter
        | Kind::Irradiance
        | Kind::Weather
        | Kind::AirQuality
        | Kind::HvacZone => {
            let lines = parts(value);
            let icon_size = (body.height() * 0.55).min(34. * scale);
            let icon = Rect::from_min_size(
                pos2(body.left(), body.center().y - icon_size / 2.),
                vec2(icon_size, icon_size),
            );
            if let Some(name) = icons(kind).first() {
                crate::visu_lucide::paint(painter, icon, name, colors.accent);
            }
            let left = icon.right() + 12. * scale;
            let main_y = if lines.len() > 1 {
                body.center().y - 8. * scale
            } else {
                body.center().y
            };
            let main = painter.layout_no_wrap(lines[0].to_owned(), font(26.), colors.text);
            let room = (body.right() - left).max(1.);
            let size = if main.size().x > room {
                (26. * room / main.size().x).max(10.)
            } else {
                26.
            };
            text(
                pos2(left, main_y),
                Align2::LEFT_CENTER,
                lines[0],
                size,
                colors.text,
            );
            for (row, sub) in lines.iter().skip(1).enumerate() {
                text(
                    pos2(left, main_y + (20. + 15. * row as f32) * scale),
                    Align2::LEFT_CENTER,
                    sub,
                    12.,
                    colors.muted,
                );
            }
        }
        Kind::Setpoint => {
            let size = (body.height() * 0.6).min(34. * scale);
            for (center, label) in [
                (body.left_center() + vec2(size / 2., 0.), "−"),
                (body.right_center() - vec2(size / 2., 0.), "+"),
            ] {
                let button = Rect::from_center_size(center, vec2(size, size));
                painter.rect(
                    button,
                    4. * scale,
                    colors.editor,
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                text(center, Align2::CENTER_CENTER, label, 20., colors.text);
            }
            text(
                body.center(),
                Align2::CENTER_CENTER,
                value,
                24.,
                colors.text,
            );
        }
        Kind::Dro => {
            let rows = parts(value);
            let height = (body.height() / rows.len().max(1) as f32).min(30. * scale);
            for (row, entry) in rows.iter().enumerate() {
                let y = body.top() + height * (row as f32 + 0.5);
                let (axis, position) = entry.split_once(' ').unwrap_or((entry, ""));
                painter.circle_filled(pos2(body.left() + 4. * scale, y), 3. * scale, RUNNING);
                text(
                    pos2(body.left() + 14. * scale, y),
                    Align2::LEFT_CENTER,
                    axis,
                    17.,
                    colors.accent,
                );
                painter.text(
                    pos2(body.right(), y),
                    Align2::RIGHT_CENTER,
                    position.trim(),
                    FontId::monospace((17. * scale).max(7.)),
                    colors.text,
                );
            }
        }
        Kind::Jog => {
            let size = body.width().min(body.height());
            let cell = size / 3.;
            let origin = body.center() - vec2(size, size) / 2.;
            for (column, row, icon) in [
                (1., 0., "arrow-up"),
                (0., 1., "arrow-left"),
                (1., 1., "crosshair"),
                (2., 1., "arrow-right"),
                (1., 2., "arrow-down"),
            ] {
                let button =
                    Rect::from_min_size(origin + vec2(column * cell, row * cell), vec2(cell, cell))
                        .shrink(3. * scale);
                painter.rect(
                    button,
                    4. * scale,
                    colors.editor,
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                crate::visu_lucide::paint(
                    painter,
                    button.shrink(button.width() * 0.28),
                    icon,
                    colors.text,
                );
            }
        }
        Kind::Knob => {
            let radius = (body.width().min(body.height()) * 0.42).max(6.);
            let center = body.center();
            let arc = |fraction: f32| -> Vec<egui::Pos2> {
                (0..=40)
                    .map(|i| {
                        let angle = 0.75 * PI + 1.5 * PI * fraction * i as f32 / 40.;
                        center + vec2(angle.cos(), angle.sin()) * radius
                    })
                    .collect()
            };
            painter.add(Shape::line(arc(1.), Stroke::new(6. * scale, colors.editor)));
            if let Some(percent) = percent {
                painter.add(Shape::line(
                    arc(percent as f32 / 100.),
                    Stroke::new(6. * scale, colors.accent),
                ));
            }
            painter.circle(
                center,
                radius * 0.68,
                colors.editor,
                Stroke::new(1.0_f32, colors.border),
            );
            text(center, Align2::CENTER_CENTER, value, 20., colors.text);
        }
        Kind::DonutChart => {
            let radius = (body.width().min(body.height()) * 0.4).max(6.);
            let center = body.center();
            let ring = |fraction: f32| -> Vec<egui::Pos2> {
                (0..=64)
                    .map(|i| {
                        let angle = -0.5 * PI + TAU * fraction * i as f32 / 64.;
                        center + vec2(angle.cos(), angle.sin()) * radius
                    })
                    .collect()
            };
            let width = (radius * 0.3).max(2.);
            painter.add(Shape::line(ring(1.), Stroke::new(width, colors.editor)));
            if let Some(percent) = percent {
                painter.add(Shape::line(
                    ring(percent as f32 / 100.),
                    Stroke::new(width, colors.accent),
                ));
            }
            text(center, Align2::CENTER_CENTER, value, 20., colors.text);
        }
        Kind::BarChart => {
            let values = series.unwrap_or(SAMPLE_SERIES);
            let high = values.iter().copied().fold(0., f64::max);
            if values.is_empty() || !values.iter().all(|v| v.is_finite()) || high <= 0. {
                text(body.center(), Align2::CENTER_CENTER, "—", 19., colors.muted);
                return;
            }
            let slot = body.width() / values.len() as f32;
            for (index, value) in values.iter().enumerate() {
                let height = body.height() * (value.max(0.) / high) as f32;
                let bar = Rect::from_min_max(
                    pos2(
                        body.left() + slot * (index as f32 + 0.18),
                        body.bottom() - height,
                    ),
                    pos2(body.left() + slot * (index as f32 + 0.82), body.bottom()),
                );
                painter.rect_filled(bar, 2. * scale, colors.accent);
            }
            painter.line_segment(
                [body.left_bottom(), body.right_bottom()],
                Stroke::new(1.0_f32, colors.border),
            );
        }
        Kind::StatusList => {
            let rows = status_rows(value);
            let height = (body.height() / rows.len().max(1) as f32).min(26. * scale);
            for (row, (label, state)) in rows.iter().enumerate() {
                let y = body.top() + height * (row as f32 + 0.5);
                let lamp = match state {
                    StatusLamp::On => RUNNING,
                    StatusLamp::Warning => WARNING,
                    StatusLamp::Alarm if blink_dim(clock) => ALARM.gamma_multiply(0.25),
                    StatusLamp::Alarm => ALARM,
                    StatusLamp::Off => colors.border,
                };
                painter.circle_filled(pos2(body.left() + 6. * scale, y), 5. * scale, lamp);
                text(
                    pos2(body.left() + 18. * scale, y),
                    Align2::LEFT_CENTER,
                    label,
                    13.,
                    colors.text,
                );
            }
        }
        Kind::AlarmList => {
            let rows = [
                (
                    "14:27:18",
                    "High",
                    "Product tank high level",
                    "Active",
                    ALARM,
                ),
                (
                    "14:26:51",
                    "Medium",
                    "Pump current above limit",
                    "Active",
                    WARNING,
                ),
                (
                    "14:24:09",
                    "Low",
                    "Raw material low level",
                    "Acknowledged",
                    colors.muted,
                ),
            ];
            sample_table(
                painter,
                body,
                scale,
                colors,
                &ALARM_HEADER,
                &ALARM_TABLE,
                &rows.map(|(time, severity, message, status, color)| {
                    ([time, severity, message, status], Some((1, color)))
                }),
            );
        }
        Kind::Table => {
            let rows = [
                ["T-101.Level", "63.0", "%"],
                ["P-101.Current", "12.4", "A"],
                ["FT-201.Flow", "1.24", "m³/h"],
                ["TT-301.Temp", "72.6", "°C"],
            ];
            sample_table(
                painter,
                body,
                scale,
                colors,
                &["Tag", "Value", "Unit"],
                &VALUE_TABLE,
                &rows.map(|row| (row, None)),
            );
        }
        Kind::EnergyFlow => {
            let values = parts(value);
            let center = body.center();
            let (w, h) = (body.width(), body.height());
            let nodes = [
                (
                    "solar-panel",
                    "Solar / PV",
                    pos2(center.x, body.top() + h * 0.14),
                ),
                ("battery", "Battery", pos2(body.left() + w * 0.13, center.y)),
                (
                    "utility-pole",
                    "Grid",
                    pos2(body.right() - w * 0.13, center.y),
                ),
                ("house", "Load", pos2(center.x, body.bottom() - h * 0.14)),
            ];
            let hub = (w.min(h) * 0.09).max(6.);
            let rates: Vec<f64> = (0..nodes.len())
                .map(|index| values.get(index).and_then(|v| flow_rate(v)).unwrap_or(0.))
                .collect();
            let largest = rates.iter().fold(0_f64, |m, r| m.max(r.abs()));
            for (index, (_, _, position)) in nodes.iter().enumerate() {
                let rate = rates[index];
                let color = if rate != 0. { RUNNING } else { colors.border };
                painter.line_segment([center, *position], Stroke::new((2. * scale).max(1.), color));
                if rate == 0. {
                    continue;
                }
                // Sources (PV, battery, grid) feed the hub when positive; the load draws from it.
                let into_hub = if index == 3 { rate < 0. } else { rate > 0. };
                let (from, to) = if into_hub { (*position, center) } else { (center, *position) };
                let speed = 0.35 + 0.65 * rate.abs() / largest;
                let travelled = clock.map(|time| (time * 55. * speed) as f32 * scale);
                flow_marks(painter, from, to, travelled, (3.5 * scale).max(2.), RUNNING);
            }
            painter.circle(center, hub, colors.editor, Stroke::new(line, colors.accent));
            crate::visu_lucide::paint(
                painter,
                Rect::from_center_size(center, vec2(hub, hub) * 1.2),
                "zap",
                colors.accent,
            );
            let icon_size = (w.min(h) * 0.1).max(8.);
            for (index, (icon, label, position)) in nodes.iter().enumerate() {
                let card =
                    Rect::from_center_size(*position, vec2(icon_size * 3.6, icon_size * 2.4));
                painter.rect(
                    card,
                    4. * scale,
                    colors.editor,
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                crate::visu_lucide::paint(
                    painter,
                    Rect::from_center_size(
                        card.center_top() + vec2(0., icon_size * 0.6),
                        vec2(icon_size, icon_size) * 0.8,
                    ),
                    icon,
                    colors.accent,
                );
                text(
                    card.center() + vec2(0., icon_size * 0.15),
                    Align2::CENTER_CENTER,
                    label,
                    10.,
                    colors.muted,
                );
                text(
                    card.center_bottom() - vec2(0., icon_size * 0.4),
                    Align2::CENTER_CENTER,
                    values.get(index).copied().unwrap_or("—"),
                    12.,
                    colors.text,
                );
            }
        }
        _ => {}
    }
}

fn value_badge(
    painter: &egui::Painter,
    center: egui::Pos2,
    value: &str,
    font: FontId,
    colors: Colors,
) {
    let galley = painter.layout_no_wrap(value.to_owned(), font, colors.text);
    let badge = Rect::from_center_size(center, galley.size() + vec2(12., 6.));
    painter.rect_filled(badge, 4., colors.editor.gamma_multiply(0.85));
    painter.galley(badge.center() - galley.size() / 2., galley, colors.text);
}

fn paint_symbol(
    painter: &egui::Painter,
    area: Rect,
    kind: Kind,
    fill: Color32,
    line: f32,
    colors: Colors,
    spin: f32,
) {
    let center = area.center();
    let radius = area.width() * 0.42;
    let outline = Stroke::new(line, colors.muted);
    // Three dots turning inside the rim while a pump or motor runs.
    let running_ring = |painter: &egui::Painter| {
        if spin != 0. {
            for dot in 0..3 {
                let angle = spin + TAU * dot as f32 / 3.;
                painter.circle_filled(
                    center + vec2(angle.cos(), angle.sin()) * radius * 0.8,
                    (radius * 0.07).max(1.),
                    RUNNING,
                );
            }
        }
    };
    match kind {
        Kind::Pump => {
            painter.circle(center, radius, colors.editor, outline);
            painter.add(Shape::convex_polygon(
                vec![
                    center + vec2(-radius * 0.38, -radius * 0.58),
                    center + vec2(radius * 0.72, 0.),
                    center + vec2(-radius * 0.38, radius * 0.58),
                ],
                fill,
                outline,
            ));
            running_ring(painter);
        }
        Kind::Valve => {
            let body = Rect::from_center_size(
                center + vec2(0., radius * 0.3),
                vec2(radius * 2., radius * 1.1),
            );
            for (edge, tip) in [
                ((body.left_top(), body.left_bottom()), body.center()),
                ((body.right_top(), body.right_bottom()), body.center()),
            ] {
                painter.add(Shape::convex_polygon(
                    vec![edge.0, tip, edge.1],
                    fill,
                    outline,
                ));
            }
            let actuator = Rect::from_center_size(
                pos2(center.x, area.top() + radius * 0.35),
                vec2(radius * 0.9, radius * 0.5),
            );
            painter.line_segment([body.center(), actuator.center_bottom()], outline);
            painter.rect(actuator, 2., fill, outline, egui::StrokeKind::Inside);
        }
        Kind::Motor => {
            painter.circle(center, radius, colors.editor, Stroke::new(line * 1.5, fill));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "M",
                FontId::proportional((radius * 0.9).max(7.)),
                colors.text,
            );
            running_ring(painter);
        }
        Kind::Fan => {
            painter.circle(center, radius, colors.editor, outline);
            for blade in 0..3 {
                let angle = TAU * blade as f32 / 3. - PI / 2. + spin;
                let tip = center + vec2(angle.cos(), angle.sin()) * radius * 0.85;
                let side = vec2(-angle.sin(), angle.cos()) * radius * 0.28;
                painter.add(Shape::convex_polygon(
                    vec![center, tip + side, tip - side * 0.2],
                    fill,
                    Stroke::NONE,
                ));
            }
            painter.circle_filled(center, radius * 0.12, colors.muted);
        }
        Kind::Damper => {
            let frame = Rect::from_center_size(center, vec2(radius * 2., radius * 2.));
            painter.rect_stroke(frame, 2., outline, egui::StrokeKind::Inside);
            let open = fill == RUNNING;
            let angle: f32 = if open { 0. } else { 1.2 };
            let half = vec2(angle.cos(), angle.sin()) * radius * 0.85;
            let blade = if open { RUNNING } else { colors.muted };
            painter.line_segment(
                [center - half, center + half],
                Stroke::new(line * 2.5, blade),
            );
            painter.circle_filled(center, line * 1.6, colors.text);
        }
        _ => {}
    }
}

pub fn severity_color(severity: Severity, colors: Colors) -> Color32 {
    match severity {
        Severity::High => ALARM,
        Severity::Medium => WARNING,
        Severity::Low => Color32::from_rgb(120, 170, 230),
        Severity::Info => colors.muted,
    }
}

const ALARM_HEADER: [&str; 4] = ["Time", "Severity", "Message", "Status"];
const HISTORY_HEADER: [&str; 4] = ["Time", "Severity", "Message", "Event"];
const HISTORY_TABLE: Columns<4> = Columns { starts: [0., 0.25, 0.4, 0.8], ..ALARM_TABLE };

/// The PLC's alarm history in an alarm list (Studio 0.999.199): the events of its own alarms,
/// newest first, as many as fit.
pub fn paint_history(
    painter: &egui::Painter,
    body: Rect,
    scale: f32,
    colors: Colors,
    rows: &[DataRow],
    history: &crate::visu_alarms::PlcHistory,
) {
    let language = crate::visu_native::language();
    let fit = (body.height() / (22. * scale).max(10.)) as usize;
    let shown: Vec<_> = history.shown_with(rows).take(fit.max(1)).collect();
    let texts: Vec<[String; 2]> = shown
        .iter()
        .map(|event| [crate::visu_alarms::history_time(event.time_ms), event.text(rows, &language).to_owned()])
        .collect();
    let cells: Vec<SampleRow<'_, 4>> = shown
        .iter()
        .zip(&texts)
        .map(|(event, [time, text])| {
            let color = match (event.severity, event.event.as_str()) {
                (Some(severity), "raised") => severity_color(severity, colors),
                _ => colors.muted,
            };
            (
                [time.as_str(), event.severity.map_or("", Severity::label), text.as_str(), event.event_label()],
                Some((1, color)),
            )
        })
        .collect();
    sample_table(painter, body, scale, colors, &HISTORY_HEADER, &HISTORY_TABLE, &cells);
    if shown.is_empty() {
        let text = match &history.message {
            Some(message) if !history.available || history.events.is_empty() => message.as_str(),
            _ => "No alarm history",
        };
        painter.text(
            body.center() + vec2(0., 11. * scale),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional((13. * scale).max(7.)),
            colors.muted,
        );
    }
}
const ALARM_TABLE: Columns<4> = Columns { starts: [0., 0.17, 0.34, 0.78], wide: 2, mark: Some(1) };
const VALUE_TABLE: Columns<3> = Columns { starts: [0., 0.55, 0.8], wide: 0, mark: None };

/// Alarms are listed while their signal reads as on or the runtime still tracks them
/// (cleared but unacknowledged, or acknowledged but still on); sample data previews every alarm.
pub fn active_alarms<'a>(rows: &'a [DataRow], signals: &dyn SignalSource) -> Vec<&'a DataRow> {
    let mut active: Vec<_> = rows
        .iter()
        .filter(|row| {
            signals.alarm(row).is_some()
                || match signals.signal(&row.binding) {
                    WidgetSignal::Sample => !signals.live(),
                    WidgetSignal::Text(value) => state_on(value) == Some(true),
                    WidgetSignal::Missing | WidgetSignal::Series(_) => false,
                }
        })
        .collect();
    active.sort_by_key(|row| {
        let acknowledged =
            signals.alarm(row).map(|entry| entry.status) == Some(AlarmStatus::Acknowledged);
        (acknowledged, row.severity)
    });
    active
}

pub fn row_value(signal: WidgetSignal<'_>) -> String {
    match signal {
        WidgetSignal::Text(value) => value.to_owned(),
        WidgetSignal::Series(values) => values.last().map_or_else(
            || "—".to_owned(),
            |&last| crate::visu_native::trend_number(last),
        ),
        WidgetSignal::Sample | WidgetSignal::Missing => "—".to_owned(),
    }
}

pub fn paint_rows(
    painter: &egui::Painter,
    body: Rect,
    kind: Kind,
    scale: f32,
    colors: Colors,
    rows: &[DataRow],
    signals: &dyn SignalSource,
) {
    if kind == Kind::AlarmList {
        let active = active_alarms(rows, signals);
        let language = crate::visu_native::language();
        let cells: Vec<SampleRow<'_, 4>> = active
            .iter()
            .map(|row| {
                let entry = signals.alarm(row);
                let since = match entry {
                    Some(entry) => entry.since.as_str(),
                    None if signals.live() => "",
                    None => "--:--:--",
                };
                let status = entry.map_or(AlarmStatus::Active, |entry| entry.status);
                let color = match status {
                    AlarmStatus::Acknowledged => colors.muted,
                    _ => severity_color(row.severity, colors),
                };
                (
                    [
                        since,
                        row.severity.label(),
                        row.label_in(&language),
                        status.label(),
                    ],
                    Some((1, color)),
                )
            })
            .collect();
        sample_table(
            painter,
            body,
            scale,
            colors,
            &ALARM_HEADER,
            &ALARM_TABLE,
            &cells,
        );
        if active.is_empty() {
            painter.text(
                body.center() + vec2(0., 11. * scale),
                Align2::CENTER_CENTER,
                "No active alarms",
                FontId::proportional((13. * scale).max(7.)),
                colors.muted,
            );
        }
        return;
    }
    let values: Vec<String> = rows
        .iter()
        .map(|row| {
            let value = rounded(&row_value(signals.signal(&row.binding)), row.decimals);
            crate::visu_native::shown_number(&value).into_owned()
        })
        .collect();
    let cells: Vec<SampleRow<'_, 3>> = rows
        .iter()
        .zip(&values)
        .map(|(row, value)| {
            (
                [row.label.as_str(), value.as_str(), row.unit.as_str()],
                None,
            )
        })
        .collect();
    sample_table(
        painter,
        body,
        scale,
        colors,
        &["Name", "Value", "Unit"],
        &VALUE_TABLE,
        &cells,
    );
}

/// The columns of a table: where they start, as shares of the width, when everything fits that
/// way, and which one takes the room that is left when it does not.
struct Columns<const N: usize> {
    starts: [f32; N],
    wide: usize,
    /// A column that becomes a coloured mark when the wide one is short of room.
    mark: Option<usize>,
}

/// Where the columns of a table stand (Studio 0.999.387).
#[derive(Debug, PartialEq)]
struct Placed<const N: usize> {
    left: [f32; N],
    room: [f32; N],
    marked: bool,
}

/// Places the columns for texts of these widths. Each gets its usual place while the texts fit
/// there. Otherwise the narrow ones get what they need and the wide one the rest, never less
/// than a third of the table.
fn place_columns<const N: usize>(columns: &Columns<N>, needs: [f32; N], width: f32, gap: f32) -> Placed<N> {
    let usual: [f32; N] = std::array::from_fn(|i| gap + width * columns.starts[i]);
    let room: [f32; N] = std::array::from_fn(|i| usual.get(i + 1).copied().unwrap_or(width) - usual[i] - gap * 0.5);
    if (0..N).all(|i| needs[i] <= room[i]) {
        return Placed { left: usual, room, marked: false };
    }
    let place = |needs: [f32; N], marked: bool| {
        let narrow: f32 = (0..N).filter(|i| *i != columns.wide).map(|i| needs[i]).sum();
        let all = (width - gap * (N as f32 + 1.)).max(1.);
        let share = (all * 2. / 3. / narrow.max(1.)).min(1.);
        let mut room = needs.map(|need| need * share);
        room[columns.wide] = all - narrow * share;
        let mut left = [gap; N];
        for i in 1..N {
            left[i] = left[i - 1] + room[i - 1] + gap;
        }
        Placed { left, room, marked }
    };
    let placed = place(needs, false);
    match columns.mark {
        Some(mark) if placed.room[columns.wide] < needs[columns.wide] => {
            let mut needs = needs;
            needs[mark] = gap;
            place(needs, true)
        }
        _ => placed,
    }
}

type SampleRow<'a, const N: usize> = ([&'a str; N], Option<(usize, Color32)>);

fn sample_table<const N: usize>(
    painter: &egui::Painter,
    body: Rect,
    scale: f32,
    colors: Colors,
    header: &[&str; N],
    columns: &Columns<N>,
    rows: &[SampleRow<'_, N>],
) {
    let height = (22. * scale).max(10.);
    let font = FontId::proportional((12. * scale).max(7.));
    let gap = 6. * scale;
    // The header is a row of the table; the last row says how many rows there is no room for.
    let fit = (((body.height() + 1.) / height) as usize).saturating_sub(1);
    let shown = if rows.len() > fit { fit.saturating_sub(1) } else { rows.len() };
    let measure = |text: &str| painter.layout_no_wrap(text.to_owned(), font.clone(), colors.text).size().x;
    let needs = std::array::from_fn(|column| {
        rows[..shown].iter().map(|(cells, _)| measure(cells[column])).fold(measure(header[column]), f32::max)
    });
    let placed = place_columns(columns, needs, body.width(), gap);
    let marked = |column: usize| placed.marked && columns.mark == Some(column);
    let write = |row: usize, column: usize, text: &str, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
        // Half a point more than measured, so a text that just fits is not cut.
        job.wrap = egui::text::TextWrapping::truncate_at_width(placed.room[column] + 0.5);
        let galley = painter.layout_job(job);
        let middle = body.top() + height * (row as f32 + 0.5);
        painter.galley(pos2(body.left() + placed.left[column], middle - galley.size().y * 0.5), galley, color);
    };
    for (column, label) in header.iter().enumerate() {
        if !marked(column) {
            write(0, column, label, colors.muted);
        }
    }
    painter.line_segment(
        [
            pos2(body.left(), body.top() + height),
            pos2(body.right(), body.top() + height),
        ],
        Stroke::new(1.0_f32, colors.border),
    );
    for (index, (cells, highlight)) in rows[..shown].iter().enumerate() {
        let row = index + 1;
        if index % 2 == 1 {
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(body.left(), body.top() + height * row as f32),
                    vec2(body.width(), height),
                ),
                0.,
                colors.editor.gamma_multiply(0.6),
            );
        }
        for (column, value) in cells.iter().enumerate() {
            let color = match highlight {
                Some((highlighted, color)) if *highlighted == column => *color,
                _ => colors.text,
            };
            if !marked(column) {
                write(row, column, value, color);
            } else if !value.is_empty() {
                let left = body.left() + placed.left[column];
                let top = body.top() + height * row as f32;
                painter.rect_filled(
                    Rect::from_min_max(pos2(left, top + 4. * scale), pos2(left + gap, top + height - 4. * scale)),
                    2. * scale,
                    color,
                );
            }
        }
    }
    if shown < rows.len() && fit > 0 {
        // In the colour of the first row that is left out, which is the most urgent of them.
        let color = rows[shown].1.map_or(colors.muted, |(_, color)| color);
        painter.text(
            pos2(body.left() + gap, body.top() + height * (shown as f32 + 1.5)),
            Align2::LEFT_CENTER,
            format!("+ {} more", rows.len() - shown),
            font,
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_alarm_message_stays_out_of_the_status_column() {
        // Short texts keep the usual places.
        let usual = place_columns(&ALARM_TABLE, [40., 40., 100., 50.], 600., 6.);
        assert_eq!(usual.left[2], 6. + 600. * 0.34);
        // A longer message takes the room the others do not need.
        let wide = place_columns(&ALARM_TABLE, [50., 50., 330., 80.], 600., 6.);
        assert!(!wide.marked && wide.room[2] >= 330., "{wide:?}");
        // In a small list the severity is a colour, and nothing stands over anything else.
        let small = place_columns(&ALARM_TABLE, [50., 50., 330., 80.], 300., 6.);
        assert!(small.marked, "{small:?}");
        for placed in [usual, wide, small] {
            let right = [placed.left[1], placed.left[2], placed.left[3], 600.];
            assert!((0..4).all(|i| placed.left[i] + placed.room[i] <= right[i]), "{placed:?}");
        }
        // However little room there is, the message keeps a third of it.
        let tiny = place_columns(&ALARM_TABLE, [50., 50., 330., 80.], 90., 6.);
        assert!(tiny.room[2] >= 20. && tiny.left[3] + tiny.room[3] <= 90., "{tiny:?}");
    }

    #[test]
    fn a_small_alarm_list_says_how_many_alarms_it_leaves_out() {
        let colors = Colors::HMI;
        let row = |message: &'static str| (["14:27:18", "High", message, "Acknowledged"], Some((1, ALARM)));
        let rows = [
            row("Ice water temperature out of the chiller is too high"),
            row("Pump current above limit"),
            row("Filter"),
            row("Door"),
        ];
        let context = egui::Context::default();
        // Room for a header and three rows.
        let body = Rect::from_min_size(pos2(10., 10.), vec2(280., 90.));
        let output = procerion_ui::preview::run(&context, egui::RawInput::default(), |ui| {
            sample_table(ui.painter(), body, 1., colors, &ALARM_HEADER, &ALARM_TABLE, &rows);
        });
        let texts: Vec<(String, Rect)> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    let shown = text.galley.rows.iter().map(|row| row.text()).collect::<String>();
                    Some((shown, text.galley.rect.translate(text.pos.to_vec2())))
                }
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|(text, _)| text == "+ 2 more"), "{texts:?}");
        assert!(texts.iter().any(|(text, _)| text.starts_with("Ice water") && text.ends_with('…')), "{texts:?}");
        for (i, (text, rect)) in texts.iter().enumerate() {
            assert!(rect.right() <= body.right() + 1. && rect.bottom() <= body.bottom() + 1., "{text}");
            for (other, place) in &texts[i + 1..] {
                let over = rect.intersect(*place);
                assert!(over.width() <= 0.5 || over.height() <= 0.5, "{text} stands over {other}");
            }
        }
    }

    #[test]
    fn a_number_is_rounded_to_the_widgets_decimals() {
        assert_eq!(rounded("66.43217", Some(1)), "66.4");
        assert_eq!(rounded("1.0181", Some(3)), "1.018");
        assert_eq!(rounded("66", Some(1)), "66.0");
        assert_eq!(rounded("66.43217", None), "66.43217");
        assert_eq!(rounded("Mash rest", Some(1)), "Mash rest");
        assert_eq!(rounded("—", Some(1)), "—");
        let row = DataRow { unit: "kWh".into(), decimals: Some(2), ..DataRow::default() };
        assert_eq!(crate::visu_native::parameter_text(&row, "0.960173"), "0.96 kWh");
    }

    #[test]
    fn status_lamps_come_from_one_binding_each() {
        use crate::visu_native::SampleSignals;
        use crate::visu_signals::{LiveSignals, Signal, Signals};
        let row = |label: &str, binding: &str, severity| DataRow {
            label: label.into(),
            binding: binding.into(),
            severity,
            ..Default::default()
        };
        let rows = [
            row("Pump", "Main.Pump", Severity::Info),
            row("Filter", "Main.Filter", Severity::Medium),
            row("Heater", "Main.HeaterFault", Severity::High),
            row("Mode", "Main.Mode", Severity::Info),
            row("Spare", "", Severity::Info),
        ];
        assert_eq!(
            status_lamps(&rows, &SampleSignals),
            "Pump=on | Filter=warning | Heater=alarm | Mode=on | Spare=on"
        );
        let values = Signals::from([
            ("Main.Pump".to_owned(), Signal::Text("TRUE".into())),
            ("Main.Filter".to_owned(), Signal::Text("FALSE".into())),
            ("Main.HeaterFault".to_owned(), Signal::Text("TRUE".into())),
            ("Main.Mode".to_owned(), Signal::Text("Trip".into())),
        ]);
        let text = status_lamps(&rows, &LiveSignals(&values));
        assert_eq!(text, "Pump=on | Filter=off | Heater=alarm | Mode=trip | Spare=off");
        let lamps: Vec<_> = status_rows(&text).into_iter().map(|(_, lamp)| lamp).collect();
        assert_eq!(
            lamps,
            [StatusLamp::On, StatusLamp::Off, StatusLamp::Alarm, StatusLamp::Alarm, StatusLamp::Off]
        );
        assert!(status_lamps(&[row("A|B=C", "", Severity::Info)], &SampleSignals).starts_with("A/B:C="));
    }

    #[test]
    fn energy_flow_branches_come_from_one_binding_each() {
        use crate::visu_native::SampleSignals;
        use crate::visu_signals::{LiveSignals, Signal, Signals};
        let row = |binding: &str, unit: &str| DataRow {
            binding: binding.into(),
            unit: unit.into(),
            ..Default::default()
        };
        let rows = [row("PV.Power", "kW"), row("Battery.Power", "kW"), row("", ""), row("Load.Power", "")];
        let sample = "1 kW | 2 kW | 3 kW | 4 kW";
        assert_eq!(energy_branches(&rows, &SampleSignals, sample), sample);
        let values = Signals::from([
            ("PV.Power".to_owned(), Signal::Text("12.5".into())),
            ("Battery.Power".to_owned(), Signal::Text("-3".into())),
            ("Load.Power".to_owned(), Signal::Text("9.5".into())),
        ]);
        // The unbound grid shows "—" with live data, and the units follow the values.
        assert_eq!(energy_branches(&rows, &LiveSignals(&values), sample), "12.5 kW | -3 kW | — | 9.5");
        let missing = Signals::new();
        assert_eq!(energy_branches(&rows, &LiveSignals(&missing), sample), "— | — | — | —");
        let mut design = crate::visu_design::Design::default();
        let mut flow = crate::visu_design::Widget::new(
            crate::visu_design::Preset::builtin(Kind::EnergyFlow),
            0,
            design.canvas,
        );
        flow.preset.rows = rows.to_vec();
        design.widgets.push(flow);
        assert!(design.validate().is_ok());
        design.widgets[0].preset.rows.push(DataRow::default());
        assert!(design.validate().is_err(), "at most one row per branch");
    }

    #[test]
    fn flow_rate_reads_signed_numbers_with_units_and_states() {
        for (value, rate) in [
            ("428.6 kW", Some(428.6)),
            ("−77.4 kW", Some(-77.4)),
            ("-3", Some(-3.)),
            ("+2.5m³/h", Some(2.5)),
            ("1e3", Some(1000.)),
            ("TRUE", Some(1.)),
            ("Running", Some(1.)),
            ("off", Some(0.)),
            ("—", None),
            ("", None),
        ] {
            assert_eq!(flow_rate(value), rate, "{value}");
        }
        assert!(animated(Kind::Pipe, "") && animated(Kind::EnergyFlow, "") && !animated(Kind::Tank, "50%"));
        assert!(animated(Kind::Fan, "Running") && !animated(Kind::Fan, "Off") && !animated(Kind::Pump, "—"));
        assert!(animated(Kind::StatusList, "Pump=Fault | Fan=on") && !animated(Kind::StatusList, "Fan=on"));
        assert!(!blink_dim(None) && !blink_dim(Some(10.2)) && blink_dim(Some(10.7)));
    }

    #[test]
    fn state_text_accepts_operator_words_and_numbers() {
        for value in ["On", " running ", "OPEN", "1", "2.5", "auto"] {
            assert_eq!(state_on(value), Some(true), "{value}");
        }
        for value in ["Off", "stopped", "Closed", "0", "-1", "false"] {
            assert_eq!(state_on(value), Some(false), "{value}");
        }
        for value in ["", "—", "Fault", "NaN"] {
            assert_eq!(state_on(value), None, "{value}");
        }
    }

    struct Snapshot(Vec<(&'static str, &'static str)>);

    impl SignalSource for Snapshot {
        fn signal(&self, binding: &str) -> WidgetSignal<'_> {
            if binding.is_empty() {
                return WidgetSignal::Sample;
            }
            self.0
                .iter()
                .find(|(path, _)| *path == binding)
                .map_or(WidgetSignal::Missing, |(_, value)| {
                    WidgetSignal::Text(value)
                })
        }

        fn live(&self) -> bool {
            true
        }
    }

    #[test]
    fn alarms_follow_their_signals_and_sort_by_severity() {
        let alarm = |label: &str, binding: &str, severity| DataRow {
            label: label.into(),
            binding: binding.into(),
            severity,
            ..Default::default()
        };
        let rows = [
            alarm("Door open", "Door", Severity::Low),
            alarm("Pump fault", "Pump", Severity::Medium),
            alarm("Tank high", "Tank", Severity::High),
            alarm("Unknown", "Missing", Severity::High),
            alarm("Unbound", "", Severity::High),
        ];
        let live = Snapshot(vec![("Door", "On"), ("Pump", "1"), ("Tank", "Off")]);
        let labels = |active: Vec<&DataRow>| -> Vec<String> {
            active.into_iter().map(|row| row.label.clone()).collect()
        };
        assert_eq!(
            labels(active_alarms(&rows, &live)),
            ["Pump fault", "Door open"]
        );
        assert_eq!(
            labels(active_alarms(&rows, &crate::visu_native::SampleSignals)),
            ["Tank high", "Unknown", "Unbound", "Pump fault", "Door open"]
        );
        assert_eq!(row_value(WidgetSignal::Series(&[1., 2.5])), "2.5");
        assert_eq!(row_value(WidgetSignal::Missing), "—");
    }

    #[test]
    fn status_rows_map_states_to_lamps() {
        assert_eq!(
            status_rows("Running=on | Pump=Fault |  | Door=warning | Spare | Mode=0"),
            vec![
                ("Running", StatusLamp::On),
                ("Pump", StatusLamp::Alarm),
                ("Door", StatusLamp::Warning),
                ("Spare", StatusLamp::Off),
                ("Mode", StatusLamp::Off),
            ]
        );
    }

    #[test]
    fn every_kind_paints_without_panicking_at_minimum_and_default_size() {
        let ctx = egui::Context::default();
        let colors = Colors::from(&egui::Visuals::dark());
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            for kind in Kind::ALL {
                for (width, height) in [kind.minimum_size(), kind.default_size()] {
                    let rect =
                        Rect::from_min_size(pos2(10., 10.), vec2(width as f32, height as f32));
                    for value in ["", "—", "On", "0%", "100%", "a | b | c | d | e", "-5 kW | 3 | 0 | −2"] {
                        for clock in [None, Some(12.5)] {
                            paint(
                                &painter,
                                rect,
                                rect.shrink(6.),
                                &crate::visu_design::Preset::builtin(kind),
                                0.5,
                                colors,
                                value,
                                None,
                                clock,
                            );
                        }
                    }
                    paint(&painter, rect, rect, &crate::visu_design::Preset::builtin(kind), 1., colors, "42%", Some(&[]), None);
                }
            }
        });
    }
}
