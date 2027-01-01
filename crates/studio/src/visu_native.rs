use crate::visu_alarms::{AlarmEntry, PlcHistory};
use crate::visu_design::{
    ButtonAlignment, ButtonMargins, ButtonPosition, DataRow, Kind, RailLayout, Widget,
};
use egui::{self, pos2, vec2, Color32, Rect, Stroke};

#[derive(Clone, Copy)]
pub struct Colors {
    pub toolbar: Color32,
    pub accent: Color32,
    pub border: Color32,
    pub text: Color32,
    pub editor: Color32,
    pub muted: Color32,
}

impl Colors {
    /// The colours of the HMI: the same in Visu Designer, procerion-visu and the web page,
    /// whatever theme Studio or Windows has, so a design looks as it was drawn.
    pub const HMI: Self = Self {
        toolbar: Color32::from_rgb(0x1c, 0x2a, 0x38),
        accent: Color32::from_rgb(0xf7, 0xab, 0x38),
        border: Color32::from_rgb(0x46, 0x60, 0x78),
        text: Color32::from_rgb(0xe8, 0xed, 0xf3),
        editor: Color32::from_rgb(0x15, 0x1f, 0x2a),
        muted: Color32::from_rgb(0xae, 0xbd, 0xcb),
    };
}

impl From<&egui::Visuals> for Colors {
    fn from(visuals: &egui::Visuals) -> Self {
        Self {
            toolbar: visuals.widgets.noninteractive.bg_fill,
            accent: if visuals.dark_mode {
                Color32::from_rgb(247, 171, 56)
            } else {
                Color32::from_rgb(141, 83, 0)
            },
            border: visuals.widgets.noninteractive.bg_stroke.color,
            text: visuals.text_color(),
            editor: visuals.extreme_bg_color,
            muted: visuals.weak_text_color(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WidgetSignal<'a> {
    Sample,
    Missing,
    Text(&'a str),
    Series(&'a [f64]),
}

/// Resolves signal paths for a widget's main binding and for table or alarm rows.
pub trait SignalSource {
    fn signal(&self, binding: &str) -> WidgetSignal<'_>;

    /// Live sources treat sample content as absent, so unbound alarms stay inactive.
    fn live(&self) -> bool {
        false
    }

    /// Runtime alarm state with activation time, when the source tracks alarms.
    fn alarm(&self, _row: &DataRow) -> Option<&AlarmEntry> {
        None
    }

    /// Recent values of a binding that has a single value, for a Trend widget.
    fn history(&self, _binding: &str) -> Option<&[f64]> {
        None
    }

    /// Whether flows move (pipes, energy flow). The designer's editing view stays still.
    fn animate(&self) -> bool {
        self.live()
    }

    /// The PLC's alarm history, when the source can show it (Studio 0.999.199): alarm lists
    /// with PLC alarms get a History button, and show the history while `shown`.
    fn plc_history(&self) -> Option<&PlcHistory> {
        None
    }
}

/// The alarm list's "Acknowledge" button in its header row, in widget-relative scale.
pub fn acknowledge_rect(widget: &Widget, rect: Rect, scale: f32) -> Option<Rect> {
    (widget.preset.kind == Kind::AlarmList && !widget.preset.rows.is_empty()).then(|| {
        Rect::from_min_size(
            pos2(rect.right() - 106. * scale, rect.top() + 8. * scale),
            vec2(94., 24.) * scale,
        )
    })
}

/// The alarm list's "History" button, left of "Acknowledge": only for a list with PLC alarms
/// (Studio 0.999.199). The caller shows it when the source has a history.
pub fn history_rect(widget: &Widget, rect: Rect, scale: f32) -> Option<Rect> {
    let acknowledge = acknowledge_rect(widget, rect, scale)?;
    widget.preset.rows.iter().any(|row| row.plc).then(|| {
        Rect::from_min_size(
            pos2(acknowledge.left() - 82. * scale, acknowledge.top()),
            vec2(76., 24.) * scale,
        )
    })
}

/// The numeric keypad of an operator input: the allowed keys, backspace and clear. Returns
/// whether the text changed.
pub fn keypad(ui: &mut egui::Ui, text: &mut String, input: &crate::visu_design::Input) -> bool {
    let mut changed = false;
    let size = vec2(52., 40.);
    egui::Grid::new("visu-keypad").spacing(vec2(6., 6.)).show(ui, |ui| {
        for (index, key) in input.keys().into_iter().enumerate() {
            // The decimal key follows the design: a comma for 17,9.
            let key = if key == '.' && decimal_comma() { ',' } else { key };
            if ui
                .add_sized(size, egui::Button::new(egui::RichText::new(key.to_string()).size(20.)))
                .clicked()
            {
                text.push(key);
                changed = true;
            }
            if index % 3 == 2 {
                ui.end_row();
            }
        }
        ui.end_row();
        if ui.add_sized(size, egui::Button::new(egui::RichText::new("Del").size(16.))).clicked() {
            text.pop();
            changed = true;
        }
        if ui.add_sized(size, egui::Button::new("C")).clicked() {
            text.clear();
            changed = true;
        }
    });
    changed
}

/// The keys of a PIN on a touch panel: digits only (Studio 0.999.274).
pub fn pin_input() -> crate::visu_design::Input {
    crate::visu_design::Input {
        allowed: "0123456789".into(),
        keypad: true,
        password: true,
        ..Default::default()
    }
}

/// How long after the latest note of activity a panel tells the gateway again that the
/// operator is there (Studio 0.999.274).
pub const ACTIVITY_NOTE: std::time::Duration = std::time::Duration::from_secs(20);

/// A page the login does not see (Studio 0.999.274): a lock and the role it needs, in the middle
/// of `board`. Gives the rect to click for logging in.
pub fn paint_locked_page(painter: &egui::Painter, board: Rect, needed: crate::visu_design::Role, colors: Colors) -> Rect {
    let text = format!(
        "This page is for {} or higher.
Log in to see it.",
        crate::visu_design::role_label(needed).to_lowercase()
    );
    let galley = painter.layout(text, egui::FontId::proportional(18.), colors.text, board.width() * 0.8);
    let size = galley.size() + vec2(40., 76.);
    let rect = Rect::from_center_size(board.center(), size);
    painter.rect_filled(rect, 8., colors.toolbar);
    painter.rect_stroke(rect, 8., Stroke::new(1.5_f32, colors.border), egui::StrokeKind::Inside);
    // A padlock: a body and a shackle.
    let lock = Rect::from_center_size(pos2(rect.center().x, rect.top() + 30.), vec2(22., 16.));
    painter.rect_filled(lock, 3., colors.accent);
    painter.circle_stroke(pos2(lock.center().x, lock.top()), 7., Stroke::new(2.5_f32, colors.accent));
    painter.galley(pos2(rect.center().x - galley.size().x / 2., rect.top() + 52.), galley, colors.text);
    rect
}

/// The slider of an operator input; keeps `text` in step with it. Returns whether it moved.
pub fn input_slider(ui: &mut egui::Ui, text: &mut String, input: &crate::visu_design::Input) -> bool {
    let Some((min, max, step)) = input.slider_range() else {
        return false;
    };
    let mut value = crate::visu_design::parse_number(text).unwrap_or(min).clamp(min, max);
    let mut slider = egui::Slider::new(&mut value, min..=max).show_value(false);
    if let Some(step) = step {
        slider = slider.step_by(step);
    }
    ui.spacing_mut().slider_width = 220.;
    let moved = ui.add(slider).changed();
    if moved {
        let decimals = step.map_or(1, |step| {
            let text = format!("{step}");
            text.split_once('.').map_or(0, |(_, fraction)| fraction.len())
        });
        *text = shown_number(&format!("{value:.decimals$}")).into_owned();
    }
    moved
}

/// The choices of an operator input as buttons; returns the value of the one clicked.
pub fn option_buttons(ui: &mut egui::Ui, input: &crate::visu_design::Input, current: &str) -> Option<String> {
    let mut picked = None;
    let selected = input.option_label(current);
    ui.horizontal_wrapped(|ui| {
        for option in &input.options {
            let text = egui::RichText::new(&option.label).size(18.);
            let active = selected == Some(option.label.as_str());
            if ui
                .add(egui::Button::new(text).selected(active).min_size(vec2(72., 40.)))
                .clicked()
            {
                picked = Some(option.value.clone());
            }
        }
    });
    picked
}

/// Shows every widget with its sample content, as in the designer.
pub struct SampleSignals;

impl SignalSource for SampleSignals {
    fn signal(&self, _binding: &str) -> WidgetSignal<'_> {
        WidgetSignal::Sample
    }
}

/// Sample content with moving flows, for the designer's preview.
pub struct AnimatedSample;

impl SignalSource for AnimatedSample {
    fn signal(&self, _binding: &str) -> WidgetSignal<'_> {
        WidgetSignal::Sample
    }

    fn animate(&self) -> bool {
        true
    }
}

fn legacy_action_rect(widget: &Widget, rect: Rect, index: usize, scale: f32) -> Rect {
    let header = if widget.preset.title.trim().is_empty() {
        4.
    } else {
        (rect.height() / scale - 24.).clamp(4., 34.)
    };
    let top = rect.top() + header * scale;
    let total_height = (rect.bottom() - top - 8. * scale).max(0.);
    let free = widget.preset.kind == Kind::ButtonRail
        && widget.preset.actions[index].alignment == ButtonAlignment::None;
    let (row, height) = if free {
        (0., total_height)
    } else {
        (
            index as f32,
            total_height / widget.preset.actions.len().max(1) as f32,
        )
    };
    let action = &widget.preset.actions[index];
    let margins = action
        .margins
        .unwrap_or_else(|| ButtonMargins::uniform(widget.preset.button_margin));
    let x = |margin: u32| (margin as f32 * scale).min((rect.width() * 0.5 - 9. * scale).max(0.));
    let y = |margin: u32| (margin as f32 * scale).min(height * 0.4);
    let available = Rect::from_min_max(
        pos2(
            rect.left() + 8. * scale + x(margins.left),
            top + row * height + y(margins.top),
        ),
        pos2(
            rect.right() - 8. * scale - x(margins.right),
            top + (row + 1.) * height - y(margins.bottom),
        ),
    );
    let default_width = if free {
        available.width().min(120. * scale)
    } else {
        available.width()
    };
    let default_height = if free {
        available.height().min(36. * scale)
    } else {
        available.height()
    };
    let size = vec2(
        action.width.map_or(default_width, |width| {
            (width as f32 * scale).min(available.width())
        }),
        action.height.map_or(default_height, |height| {
            (height as f32 * scale).min(available.height())
        }),
    );
    let centered = available.center() - size / 2.;
    let max = (available.max - size).max(available.min);
    let origin = match action.alignment {
        ButtonAlignment::Top => pos2(centered.x, available.top()),
        ButtonAlignment::Bottom => pos2(centered.x, max.y),
        ButtonAlignment::Left => pos2(available.left(), centered.y),
        ButtonAlignment::Right => pos2(max.x, centered.y),
        ButtonAlignment::None if free => {
            let position = action.position.map_or(centered, |position| {
                rect.min + vec2(position.x as f32, position.y as f32) * scale
            });
            pos2(
                position.x.clamp(available.left(), max.x),
                position.y.clamp(available.top(), max.y),
            )
        }
        _ => centered,
    };
    Rect::from_min_size(origin, size)
}

fn rail_content(widget: &Widget) -> Rect {
    let top = if widget.preset.title.trim().is_empty() {
        4.
    } else {
        34.
    };
    Rect::from_min_max(
        pos2(8., top),
        pos2(widget.width as f32 - 8., widget.height as f32 - 8.),
    )
}

fn margins(widget: &Widget, index: usize) -> ButtonMargins {
    widget.preset.actions[index]
        .margins
        .unwrap_or_else(|| ButtonMargins::uniform(widget.preset.button_margin))
}

fn packed_buttons(widget: &Widget, layout: RailLayout) -> Vec<Rect> {
    let content = rail_content(widget);
    let horizontal = matches!(layout, RailLayout::Left | RailLayout::Right);
    let reverse = matches!(layout, RailLayout::Bottom | RailLayout::Right);
    let axis = usize::from(!horizontal);
    let cross = 1 - axis;
    let mut items: Vec<_> = widget
        .preset
        .actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let m = margins(widget, index);
            let leading = vec2(m.left as f32, m.top as f32);
            let trailing = vec2(m.right as f32, m.bottom as f32);
            let mut size = vec2(
                action.width.unwrap_or(120) as f32,
                action.height.unwrap_or(36) as f32,
            );
            if action.width.is_none() && !horizontal {
                size.x = content.width() - leading.x - trailing.x;
            }
            size[cross] = size[cross]
                .min(content.size()[cross] - leading[cross] - trailing[cross])
                .max(0.);
            (leading, size, trailing)
        })
        .collect();
    let total_margins: f32 = items
        .iter()
        .map(|(lead, _, trail)| lead[axis] + trail[axis])
        .sum();
    let total_size: f32 = items.iter().map(|(_, size, _)| size[axis]).sum();
    let room = content.size()[axis];
    let margin_fit = if total_margins < room {
        1.
    } else {
        room / (total_margins + total_size).max(1.)
    };
    let fit = ((room - total_margins * margin_fit) / total_size.max(1.)).clamp(0., 1.);
    let mut cursor = if reverse {
        content.max[axis]
    } else {
        content.min[axis]
    };
    items
        .iter_mut()
        .map(|(lead, size, trail)| {
            size[axis] *= fit;
            let mut origin = content.min;
            origin[cross] +=
                (content.size()[cross] - size[cross] + lead[cross] - trail[cross]) / 2.;
            if reverse {
                origin[axis] = cursor - trail[axis] * margin_fit - size[axis];
                cursor = origin[axis] - lead[axis] * margin_fit;
            } else {
                origin[axis] = cursor + lead[axis] * margin_fit;
                cursor = origin[axis] + size[axis] + trail[axis] * margin_fit;
            }
            Rect::from_min_size(origin, *size)
        })
        .collect()
}

fn free_rect(
    widget: &Widget,
    index: usize,
    requested: egui::Pos2,
    occupied: &[(usize, Rect)],
    grid: Option<u32>,
) -> Option<Rect> {
    let content = rail_content(widget);
    let action = &widget.preset.actions[index];
    let m = margins(widget, index);
    let min = content.min + vec2(m.left as f32, m.top as f32);
    let far = content.max - vec2(m.right as f32, m.bottom as f32);
    let size = vec2(
        action.width.unwrap_or(120) as f32,
        action.height.unwrap_or(36) as f32,
    )
    .min(far - min);
    if size.x <= 0. || size.y <= 0. {
        return None;
    }
    let max = far - size;
    // Exclusion boxes are expressed in coordinates of the moving button's top-left.
    let exclusion: Vec<_> = occupied
        .iter()
        .map(|&(other, rect)| {
            let other = margins(widget, other);
            Rect::from_min_max(
                rect.min
                    - size
                    - vec2((other.left + m.right) as f32, (other.top + m.bottom) as f32),
                rect.max + vec2((other.right + m.left) as f32, (other.bottom + m.top) as f32),
            )
        })
        .collect();
    let requested = pos2(
        requested.x.clamp(min.x, max.x),
        requested.y.clamp(min.y, max.y),
    );
    let allowed = |p: egui::Pos2| {
        p.x >= min.x
            && p.x <= max.x
            && p.y >= min.y
            && p.y <= max.y
            && !exclusion
                .iter()
                .any(|r| p.x > r.left() && p.x < r.right() && p.y > r.top() && p.y < r.bottom())
    };
    let nearest = |a: &egui::Pos2, b: &egui::Pos2| {
        a.distance_sq(requested)
            .total_cmp(&b.distance_sq(requested))
    };
    if let Some(step) = grid.filter(|&step| step > 0) {
        let grid_axis = |min: f32, max: f32, origin: u32| {
            let step = step as f32;
            let origin = origin as f32;
            let first = ((min + origin) / step).ceil() as i32;
            let last = ((max + origin) / step).floor() as i32;
            (first..=last).map(move |point| point as f32 * step - origin)
        };
        let ys: Vec<_> = grid_axis(min.y, max.y, widget.y).collect();
        let point = grid_axis(min.x, max.x, widget.x)
            .flat_map(|x| ys.iter().map(move |&y| pos2(x, y)))
            .filter(|&p| allowed(p))
            .min_by(nearest);
        if let Some(origin) = point {
            return Some(Rect::from_min_size(origin, size));
        }
    }
    let xs = [requested.x, min.x, max.x].into_iter().chain(
        exclusion
            .iter()
            .flat_map(|rect| [rect.left(), rect.right()]),
    );
    let ys: Vec<_> = [requested.y, min.y, max.y]
        .into_iter()
        .chain(
            exclusion
                .iter()
                .flat_map(|rect| [rect.top(), rect.bottom()]),
        )
        .collect();
    xs.flat_map(|x| ys.iter().map(move |&y| pos2(x, y)))
        .filter(|&p| allowed(p))
        .min_by(nearest)
        .map(|origin| Rect::from_min_size(origin, size))
}

fn free_rail_rects(widget: &Widget) -> Option<Vec<(usize, Rect)>> {
    let mut placed = Vec::new();
    for (index, action) in widget.preset.actions.iter().enumerate() {
        let requested = action
            .position
            .map_or(rail_content(widget).min, |p| pos2(p.x as f32, p.y as f32));
        let rect = free_rect(widget, index, requested, &placed, None)?;
        placed.push((index, rect));
    }
    Some(placed)
}

pub fn set_rail_layout(widget: &mut Widget, layout: RailLayout) -> bool {
    if widget.preset.rail_layout == layout {
        return false;
    }
    if layout == RailLayout::Free {
        let bounds = Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(widget.width as f32, widget.height as f32),
        );
        let buttons: Vec<_> = (0..widget.preset.actions.len())
            .map(|index| action_rect(widget, bounds, index, 1.))
            .collect();
        for (action, button) in widget.preset.actions.iter_mut().zip(buttons) {
            action.position = Some(ButtonPosition {
                x: button.left().round() as u32,
                y: button.top().round() as u32,
            });
            let width = (button.width().floor() as u32).max(16);
            let height = (button.height().floor() as u32).max(16);
            if width != action.width.unwrap_or(120) {
                action.width = Some(width);
            }
            if height != action.height.unwrap_or(36) {
                action.height = Some(height);
            }
        }
    }
    widget.preset.rail_layout = layout;
    true
}

pub fn free_rail_fits(widget: &Widget) -> bool {
    widget.preset.rail_layout != RailLayout::Free || free_rail_rects(widget).is_some()
}

fn configured_rail_rects(widget: &Widget) -> Vec<Rect> {
    if widget.preset.rail_layout != RailLayout::Free {
        return packed_buttons(widget, widget.preset.rail_layout);
    }
    free_rail_rects(widget).map_or_else(
        || packed_buttons(widget, RailLayout::Top),
        |placed| placed.into_iter().map(|(_, rect)| rect).collect(),
    )
}

pub fn move_free_button(widget: &mut Widget, index: usize, requested: ButtonPosition) -> bool {
    place_free_button(widget, index, requested, None)
}

pub fn place_free_button(
    widget: &mut Widget,
    index: usize,
    requested: ButtonPosition,
    grid: Option<u32>,
) -> bool {
    if widget.preset.rail_layout == RailLayout::Free {
        let Some(mut occupied) = free_rail_rects(widget) else {
            return false;
        };
        let before = occupied.remove(index).1;
        let Some(rect) = free_rect(
            widget,
            index,
            pos2(requested.x as f32, requested.y as f32),
            &occupied,
            grid,
        ) else {
            return false;
        };
        if rect == before {
            return false;
        }
        occupied.push((index, rect));
        for (button, rect) in occupied {
            widget.preset.actions[button].position = Some(ButtonPosition {
                x: rect.left().round() as u32,
                y: rect.top().round() as u32,
            });
        }
        return true;
    }
    let action = &mut widget.preset.actions[index];
    let changed = action.position != Some(requested);
    action.position = Some(requested);
    changed
}

pub fn action_rect(widget: &Widget, rect: Rect, index: usize, scale: f32) -> Rect {
    if widget.preset.kind == Kind::ButtonRail && widget.preset.rail_layout != RailLayout::Auto {
        let button = configured_rail_rects(widget)[index];
        Rect::from_min_size(
            rect.min + button.min.to_vec2() * scale,
            button.size() * scale,
        )
    } else {
        legacy_action_rect(widget, rect, index, scale)
    }
}

pub fn web_button_rects(widgets: &[Widget]) -> String {
    let rects: Vec<Vec<[f32; 4]>> = widgets
        .iter()
        .map(|widget| {
            let rect = Rect::from_min_size(
                pos2(0., 0.),
                vec2(widget.width as f32, widget.height as f32),
            );
            (0..widget.preset.actions.len())
                .map(|index| {
                    let button = action_rect(widget, rect, index, 1.);
                    [button.left(), button.top(), button.width(), button.height()]
                })
                .collect()
        })
        .collect();
    serde_json::to_string(&rects).expect("finite button coordinates")
}

pub fn action_index_at(
    widget: &Widget,
    rect: Rect,
    scale: f32,
    pointer: egui::Pos2,
) -> Option<usize> {
    (0..widget.preset.actions.len())
        .rev()
        .find(|&index| action_rect(widget, rect, index, scale).contains(pointer))
}

pub fn panel_action(widget: &Widget, rect: Rect, scale: f32, pointer: egui::Pos2) -> Option<&str> {
    let index = action_index_at(widget, rect, scale, pointer)?;
    let target = widget.preset.actions[index].target.trim();
    (!target.is_empty()).then_some(target)
}

/// The rows of a parameter list that fit its widget: (row index, the whole row, its control
/// on the right). Rows below the widget's bottom are left out.
pub fn parameter_rows(widget: &Widget, rect: Rect, scale: f32) -> Vec<(usize, Rect, Rect)> {
    let top = if widget.preset.title.trim().is_empty() { 8. } else { 38. };
    let mut y = rect.top() + top * scale;
    let left = rect.left() + 12. * scale;
    let right = rect.right() - 12. * scale;
    let mut rows = Vec::new();
    for (index, row) in widget.preset.rows.iter().enumerate() {
        let height = if row.kind == crate::visu_design::ParameterKind::Heading { 28. } else { 34. } * scale;
        if y + height > rect.bottom() - 4. * scale {
            break;
        }
        let whole = Rect::from_min_max(pos2(left, y), pos2(right, y + height));
        let width = (whole.width() * 0.42).max(96. * scale).min(whole.width() * 0.6);
        let control = Rect::from_min_max(
            pos2(right - width, y + 3. * scale),
            pos2(right, y + height - 3. * scale),
        );
        rows.push((index, whole, control));
        y += height;
    }
    rows
}

/// The row of a parameter list under the pointer that the operator can use: a Number, Time,
/// Switch or Button row with a variable.
pub fn parameter_row_at(widget: &Widget, rect: Rect, scale: f32, pointer: egui::Pos2) -> Option<usize> {
    use crate::visu_design::ParameterKind;
    if widget.preset.kind != Kind::Parameters {
        return None;
    }
    parameter_rows(widget, rect, scale)
        .into_iter()
        .find(|(_, whole, _)| whole.contains(pointer))
        .map(|(index, _, _)| index)
        .filter(|&index| {
            let row = &widget.preset.rows[index];
            !row.binding.trim().is_empty()
                && match row.kind {
                    ParameterKind::Number | ParameterKind::Time => row.input.is_some(),
                    ParameterKind::Switch | ParameterKind::Button => true,
                    ParameterKind::Value | ParameterKind::Heading => false,
                }
        })
}

/// How a parameter row shows its value: a choice by name, a time as T#…, a number with the
/// design's decimal separator and its unit.
pub fn parameter_text(row: &DataRow, value: &str) -> String {
    use crate::visu_design::ParameterKind;
    if let Some(label) = row.input.as_ref().and_then(|input| input.option_label(value)) {
        return label.to_owned();
    }
    if row.kind == ParameterKind::Time {
        if let Some(ms) = crate::visu_design::parse_time_ms(value) {
            return crate::visu_design::time_text(ms);
        }
    }
    let value = crate::visu_widgets::rounded(value, row.decimals);
    crate::visu_widgets::with_unit(&shown_number(&value), &row.unit)
}

/// What a parameter row shows in the designer before it has live values.
fn parameter_sample(kind: crate::visu_design::ParameterKind) -> &'static str {
    use crate::visu_design::ParameterKind;
    match kind {
        ParameterKind::Number => "12.5",
        ParameterKind::Time => "T#30s",
        ParameterKind::Switch | ParameterKind::Button => "FALSE",
        ParameterKind::Value => "42",
        ParameterKind::Heading => "",
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_parameters(
    painter: &egui::Painter,
    rect: Rect,
    widget: &Widget,
    scale: f32,
    colors: Colors,
    signals: &dyn SignalSource,
    button_background: Option<egui::Color32>,
    button_text: Option<egui::Color32>,
) {
    use crate::visu_design::ParameterKind;
    let font = |size: f32| egui::FontId::proportional((size * scale).max(8.));
    if widget.preset.rows.is_empty() {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Add parameter rows", font(14.), colors.muted);
        return;
    }
    for (index, whole, control) in parameter_rows(widget, rect, scale) {
        let row = &widget.preset.rows[index];
        let label = row.label.trim();
        if row.kind == ParameterKind::Heading {
            painter.text(
                pos2(whole.left(), whole.center().y),
                egui::Align2::LEFT_CENTER,
                if label.is_empty() { "Heading" } else { label },
                font(14.),
                colors.accent,
            );
            painter.line_segment(
                [whole.left_bottom() - vec2(0., 3. * scale), whole.right_bottom() - vec2(0., 3. * scale)],
                Stroke::new(1.0_f32, colors.border),
            );
            continue;
        }
        let label_area = Rect::from_min_max(whole.min, pos2(control.left() - 8. * scale, whole.max.y));
        painter.with_clip_rect(label_area).text(
            pos2(whole.left(), whole.center().y),
            egui::Align2::LEFT_CENTER,
            if label.is_empty() { row.binding.trim() } else { label },
            font(14.),
            colors.text,
        );
        let value: Option<&str> = match signals.signal(&row.binding) {
            WidgetSignal::Text(text) => Some(text),
            WidgetSignal::Sample => Some(parameter_sample(row.kind)),
            WidgetSignal::Missing | WidgetSignal::Series(_) => None,
        };
        let corner = 4. * scale;
        let painter = painter.with_clip_rect(control.intersect(rect));
        match row.kind {
            ParameterKind::Heading => {}
            ParameterKind::Value => {
                let text = value.map_or_else(|| "—".to_owned(), |value| parameter_text(row, value));
                painter.text(pos2(control.right(), control.center().y), egui::Align2::RIGHT_CENTER, text, font(15.), colors.text);
            }
            ParameterKind::Number | ParameterKind::Time => {
                let editable = row.input.is_some();
                painter.rect_filled(control, corner, colors.editor);
                painter.rect_stroke(
                    control,
                    corner,
                    Stroke::new(1.0_f32, if editable { colors.accent } else { colors.border }),
                    egui::StrokeKind::Inside,
                );
                let text = value.map_or_else(|| "—".to_owned(), |value| parameter_text(row, value));
                painter.text(
                    pos2(control.right() - 8. * scale, control.center().y),
                    egui::Align2::RIGHT_CENTER,
                    text,
                    font(15.),
                    colors.text,
                );
                if editable {
                    let size = 12. * scale;
                    crate::visu_lucide::paint(
                        &painter,
                        Rect::from_center_size(pos2(control.left() + 6. * scale + size / 2., control.center().y), vec2(size, size)),
                        "pencil",
                        colors.muted,
                    );
                }
            }
            ParameterKind::Switch => {
                let on = value.and_then(crate::visu_widgets::state_on);
                let height = control.height().min(24. * scale);
                let pill = Rect::from_center_size(
                    pos2(control.right() - height, control.center().y),
                    vec2(height * 2., height),
                );
                let fill = match on {
                    Some(true) => colors.accent,
                    Some(false) => colors.editor,
                    None => colors.border,
                };
                painter.rect_filled(pill, height / 2., fill);
                painter.rect_stroke(pill, height / 2., Stroke::new(1.0_f32, colors.border), egui::StrokeKind::Inside);
                let knob = if on == Some(true) { pill.right() - height / 2. } else { pill.left() + height / 2. };
                painter.circle_filled(pos2(knob, pill.center().y), height / 2. - 3. * scale, colors.text);
                let state = match on {
                    Some(true) => "On",
                    Some(false) => "Off",
                    None => "—",
                };
                painter.text(pos2(pill.left() - 8. * scale, pill.center().y), egui::Align2::RIGHT_CENTER, state, font(13.), colors.muted);
            }
            ParameterKind::Button => {
                let held = value.and_then(crate::visu_widgets::state_on) == Some(true);
                let base = button_background.unwrap_or(colors.editor);
                painter.rect_filled(control, corner, if held { base.lerp_to_gamma(colors.accent, 0.5) } else { base });
                painter.rect_stroke(control, corner, Stroke::new(1.0_f32, colors.accent), egui::StrokeKind::Inside);
                let caption = row.unit.trim();
                painter.text(
                    control.center(),
                    egui::Align2::CENTER_CENTER,
                    if caption.is_empty() { "Press" } else { caption },
                    font(14.),
                    button_text.unwrap_or(colors.text),
                );
            }
        }
    }
}

pub fn button_help(widget: &Widget, rect: Rect, scale: f32, response: &egui::Response) {
    if let Some(text) = response
        .hover_pos()
        .and_then(|pointer| action_index_at(widget, rect, scale, pointer))
        .and_then(|index| widget.preset.actions[index].help_text())
    {
        response.clone().on_hover_text(text);
    }
}

pub fn paint_widget(
    painter: &egui::Painter,
    rect: Rect,
    widget: &Widget,
    selected: bool,
    scale: f32,
    colors: Colors,
    signals: &dyn SignalSource,
    active_panel: &str,
) {
    let signal = signals.signal(&widget.preset.binding);
    let kind = widget.preset.kind;
    let framed =
        !kind.frameless() && !(kind == Kind::Button && widget.preset.title.trim().is_empty());
    // The widget's own style, where it has one; otherwise the theme.
    let style = widget.preset.style.as_ref();
    let color_of = |pick: fn(&crate::visu_design::Style) -> &String| {
        style
            .and_then(|style| crate::visu_design::parse_color(pick(style)))
            .map(|[r, g, b, a]| egui::Color32::from_rgba_unmultiplied(r, g, b, a))
    };
    let radius = style.and_then(|s| s.radius).map_or(5., |r| r as f32 * scale);
    let background = color_of(|s| &s.background);
    let border_width = style.and_then(|s| s.border_width).map_or(1.5, |w| w as f32 * scale);
    let colors = Colors { text: color_of(|s| &s.text).unwrap_or(colors.text), ..colors };
    if framed || background.is_some() {
        painter.rect_filled(rect, radius, background.unwrap_or(colors.toolbar));
    }
    if selected || (framed && border_width > 0.) || (color_of(|s| &s.border).is_some() && border_width > 0.) {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(
                if selected { 1.5_f32 } else { border_width },
                if selected {
                    colors.accent
                } else {
                    color_of(|s| &s.border).unwrap_or(colors.border)
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    let button_background = color_of(|s| &s.button_background);
    let button_text = color_of(|s| &s.button_text);
    let font = |size: f32| egui::FontId::proportional((size * scale).max(8.));
    if !widget.preset.title.trim().is_empty() {
        painter.text(
            rect.min + vec2(12., 10.) * scale,
            egui::Align2::LEFT_TOP,
            &widget.preset.title,
            font(if widget.preset.kind == Kind::Text {
                // A low text gets a smaller font, so a label fits its box.
                24_f32.min((rect.height() / scale - 10.) * 0.8).max(10.)
            } else {
                17.
            }),
            colors.text,
        );
    }
    let plot = Rect::from_min_max(
        rect.min + vec2(16., 39.) * scale,
        rect.max - vec2(16., 22.) * scale,
    );
    let point = |x: f32, y: f32| {
        pos2(
            plot.left() + plot.width() * x,
            plot.top() + plot.height() * y,
        )
    };
    let stroke = Stroke::new(2.0_f32, colors.accent);
    let polyline = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ))
    };
    let branches;
    let display_value = if widget.preset.kind == Kind::EnergyFlow && !widget.preset.rows.is_empty() {
        branches = crate::visu_widgets::energy_branches(
            &widget.preset.rows,
            signals,
            widget.preset.sample_value().unwrap_or_default(),
        );
        branches.as_str()
    } else if widget.preset.kind == Kind::StatusList && !widget.preset.rows.is_empty() {
        branches = crate::visu_widgets::status_lamps(&widget.preset.rows, signals);
        branches.as_str()
    } else {
        match signal {
            WidgetSignal::Sample => widget.preset.sample_value().unwrap_or_default(),
            WidgetSignal::Text(value) => value,
            WidgetSignal::Missing | WidgetSignal::Series(_) => "—",
        }
    };
    // Shown with the design's decimal separator; every reader of the value accepts both.
    let rounded = crate::visu_widgets::rounded(display_value, widget.preset.decimals);
    let localized = shown_number(&rounded);
    let display_value: &str = &localized;
    // Beyond a limit, the fill of a gauge, bar, progress or tank turns yellow or red.
    let level = widget
        .preset
        .limits
        .as_ref()
        .map_or(crate::visu_design::Level::Normal, |limits| limits.level(display_value));
    let colors = match crate::visu_widgets::fill_level_color(level) {
        Some(fill) if widget.preset.kind != Kind::Numeric && widget.preset.kind.takes_limits() => {
            Colors { accent: fill, ..colors }
        }
        _ => colors,
    };
    let stroke = Stroke::new(2.0_f32, colors.accent);
    match widget.preset.kind {
        Kind::Text | Kind::Panel => {}
        Kind::Button | Kind::ButtonRail => {
            for (index, action) in widget.preset.actions.iter().enumerate() {
                let button = action_rect(widget, rect, index, scale);
                let active = !active_panel.is_empty() && action.target.trim() == active_panel;
                let base = button_background.unwrap_or(colors.editor);
                let background = if active { base.lerp_to_gamma(colors.accent, 0.18) } else { base };
                let colors = Colors { text: button_text.unwrap_or(colors.text), ..colors };
                let corner = style.and_then(|s| s.radius).map_or(4., |r| r as f32 * scale);
                painter.rect_filled(button, corner, background);
                if active {
                    painter.rect_stroke(
                        button,
                        corner,
                        Stroke::new((1.5 * scale).max(1.), colors.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                let label = action.label.trim();
                let painter = painter.with_clip_rect(button.intersect(rect));
                let icon_size = (18. * scale).min(button.height()).min(button.width());
                let galley = painter.layout_no_wrap(label.to_owned(), font(15.), colors.text);
                let text_width = galley.size().x;
                let gap = if action.icon.is_some() && !label.is_empty() {
                    5. * scale
                } else {
                    0.
                };
                let content_width =
                    text_width + action.icon.as_ref().map_or(0., |_| icon_size + gap);
                let mut left = button.center().x - content_width.min(button.width()) / 2.;
                if let Some(icon) = &action.icon {
                    crate::visu_lucide::paint(
                        &painter,
                        Rect::from_center_size(
                            pos2(left + icon_size / 2., button.center().y),
                            vec2(icon_size, icon_size),
                        ),
                        icon,
                        colors.text,
                    );
                    left += icon_size + gap;
                }
                painter.galley(
                    pos2(left, button.center().y - galley.size().y / 2.),
                    galley,
                    colors.text,
                );
            }
            if widget.preset.actions.is_empty() {
                painter.text(
                    plot.center(),
                    egui::Align2::CENTER_CENTER,
                    "Add a panel action",
                    font(14.),
                    colors.muted,
                );
            }
        }
        Kind::Numeric => {
            if widget.preset.input.as_ref().is_some_and(|input| input.password) {
                // A secret is never shown: four dots, drawn so every font works.
                let radius = 5. * scale;
                for dot in 0..4 {
                    let x = plot.center().x + (dot as f32 - 1.5) * radius * 3.2;
                    painter.circle_filled(pos2(x, plot.center().y), radius, colors.muted);
                }
            } else {
                // A value with a named choice shows its name (Auto instead of 0).
                let label = widget.preset.input.as_ref().and_then(|input| input.option_label(display_value));
                painter.text(
                    plot.center(),
                    egui::Align2::CENTER_CENTER,
                    match label {
                        Some(label) => label.to_owned(),
                        None => crate::visu_widgets::with_unit(display_value, &widget.preset.unit),
                    },
                    font(28.),
                    crate::visu_widgets::level_color(level, colors),
                );
            }
            // Operator input: a pencil in the corner says the value can be set.
            if widget.preset.input.is_some() {
                let size = 14. * scale;
                crate::visu_lucide::paint(
                    painter,
                    Rect::from_min_size(rect.right_top() + vec2(-size - 10. * scale, 10. * scale), vec2(size, size)),
                    "pencil",
                    colors.accent,
                );
            }
        }
        Kind::Parameters => {
            paint_parameters(painter, rect, widget, scale, colors, signals, button_background, button_text);
        }
        Kind::Status => {
            // Under the title, or in the middle of a status without one (a slim pill).
            let area = if widget.preset.title.trim().is_empty() {
                rect.shrink2(vec2(12., 2.) * scale)
            } else {
                Rect::from_min_max(
                    rect.min + vec2(12., 32.) * scale,
                    (rect.max - vec2(12., 6.) * scale).max(rect.min + vec2(12., 32.) * scale),
                )
            };
            let size = 19_f32.min(area.height() / scale * 0.7).max(9.);
            let radius = (size * 0.33 * scale).max(2.);
            let lamp = pos2(area.left() + radius, area.center().y);
            // A BOOL that is off is an empty ring, so it is not read as a warning.
            if matches!(signal, WidgetSignal::Text(value) if value.trim().eq_ignore_ascii_case("FALSE")) {
                painter.circle_stroke(lamp, radius - 0.75 * scale, Stroke::new((1.5 * scale).max(1.), colors.muted));
            } else {
                painter.circle_filled(lamp, radius, colors.accent);
            }
            painter.text(
                pos2(area.left() + radius * 2. + 8. * scale, area.center().y),
                egui::Align2::LEFT_CENTER,
                display_value,
                font(size),
                colors.text,
            );
        }
        Kind::Toolpath => {
            polyline(&[
                (0.05, 0.62),
                (0.31, 0.15),
                (0.95, 0.35),
                (0.75, 0.85),
                (0.05, 0.62),
                (0.4, 0.43),
                (0.8, 0.59),
            ]);
        }
        Kind::Trend => {
            const SAMPLE: &[f64] = &[3., 5., 4., 8., 7., 10., 9., 11.];
            let series = match signal {
                WidgetSignal::Sample => SAMPLE,
                WidgetSignal::Series(values) => values,
                _ => signals.history(&widget.preset.binding).unwrap_or(&[]),
            };
            if let Some((last, low, high)) = trend_stats(series) {
                let scale = low.abs().max(high.abs()).max(f64::MIN_POSITIVE);
                let low_normalized = low / scale;
                let high_normalized = high / scale;
                let points: Vec<_> = series
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let x = index as f32 / (series.len() - 1) as f32;
                        let y = if low_normalized == high_normalized {
                            0.6
                        } else {
                            0.9 - 0.6
                                * ((value / scale - low_normalized)
                                    / (high_normalized - low_normalized))
                                    as f32
                        };
                        (x, y)
                    })
                    .collect();
                polyline(&points);
                let label = shown_number(&format!(
                    "Last {}  ·  Min {}  ·  Max {}",
                    trend_number(last),
                    trend_number(low),
                    trend_number(high)
                ))
                .into_owned();
                painter.text(
                    plot.left_top(),
                    egui::Align2::LEFT_TOP,
                    label,
                    font(13.),
                    colors.muted,
                );
            } else {
                painter.text(
                    plot.center(),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    font(19.),
                    colors.muted,
                );
            }
        }
        Kind::Gauge => {
            let radius = (plot.height() * 0.68).min(plot.width() * 0.36);
            let center = point(0.5, 0.8);
            let arc = |fraction: f32| {
                (0..=32)
                    .map(|i| {
                        let angle = std::f32::consts::PI * (1. + fraction * i as f32 / 32.);
                        center + vec2(angle.cos(), angle.sin()) * radius
                    })
                    .collect()
            };
            painter.add(egui::Shape::line(
                arc(1.),
                Stroke::new(2.0_f32, colors.border),
            ));
            let mut label = "—".to_owned();
            if let Some(percent) = gauge_percent(display_value) {
                if percent > 0. {
                    painter.add(egui::Shape::line(arc((percent / 100.) as f32), stroke));
                }
                let number = format!("{percent:.1}");
                label = format!("{}%", number.strip_suffix(".0").unwrap_or(&number));
            }
            painter.text(
                center,
                egui::Align2::CENTER_BOTTOM,
                label,
                font(19.),
                colors.text,
            );
        }
        Kind::VirtualControls => {
            for (i, label) in ["Cycle start", "Feed hold", "Stop"].into_iter().enumerate() {
                let left = i as f32 / 3.;
                let button = Rect::from_min_max(point(left, 0.2), point(left + 0.31, 0.8));
                painter.rect_filled(button, 4., colors.editor);
                painter.text(
                    button.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    font(13.),
                    colors.muted,
                );
            }
        }
        Kind::Climate | Kind::Lighting => {
            painter.text(
                plot.center(),
                egui::Align2::CENTER_CENTER,
                display_value,
                font(22.),
                colors.text,
            );
        }
        _ => {
            let inset = match kind {
                Kind::Image => 0.,
                _ if kind.frameless() => 2.,
                _ => 14.,
            };
            let acknowledge = acknowledge_rect(widget, rect, scale);
            let top = if widget.preset.title.trim().is_empty() && acknowledge.is_none() {
                inset
            } else {
                39.
            };
            let history = signals.plc_history();
            if let (Some(button), Some(history)) = (history_rect(widget, rect, scale), history) {
                let (fill, label) = if history.shown {
                    (colors.text, colors.toolbar)
                } else {
                    (colors.editor, colors.text)
                };
                painter.rect(
                    button,
                    4. * scale,
                    fill,
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                painter.text(button.center(), egui::Align2::CENTER_CENTER, "History", font(12.), label);
            }
            let history = history.filter(|history| history.shown && widget.preset.rows.iter().any(|row| row.plc));
            if let Some(button) = acknowledge {
                let pending = signals.live()
                    && widget
                        .preset
                        .rows
                        .iter()
                        .filter_map(|row| signals.alarm(row))
                        .any(|entry| entry.status != crate::visu_alarms::AlarmStatus::Acknowledged);
                let (fill, label) = if pending {
                    (colors.accent, colors.toolbar)
                } else {
                    (colors.editor, colors.muted)
                };
                painter.rect(
                    button,
                    4. * scale,
                    fill,
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    button.center(),
                    egui::Align2::CENTER_CENTER,
                    "Acknowledge",
                    font(12.),
                    label,
                );
            }
            let min = rect.min + vec2(inset, top) * scale;
            let body = Rect::from_min_max(min, (rect.max - vec2(inset, inset) * scale).max(min));
            let series = match signal {
                WidgetSignal::Series(values) => Some(values),
                WidgetSignal::Sample => None,
                _ => Some(&[][..]),
            };
            let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
            if kind == Kind::Image {
                crate::visu_image::paint(
                    &clipped,
                    body,
                    &widget.preset.image,
                    widget.preset.image_fit,
                    colors,
                    scale,
                );
                if selected {
                    painter.rect_stroke(
                        rect,
                        5.,
                        Stroke::new(1.5_f32, colors.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            } else if let (Kind::AlarmList, Some(history)) = (kind, history) {
                crate::visu_widgets::paint_history(&clipped, body, scale, colors, &widget.preset.rows, history);
            } else if matches!(kind, Kind::Table | Kind::AlarmList)
                && !widget.preset.rows.is_empty()
            {
                crate::visu_widgets::paint_rows(
                    &clipped,
                    body,
                    kind,
                    scale,
                    colors,
                    &widget.preset.rows,
                    signals,
                );
            } else {
                let clock = (signals.animate() && crate::visu_widgets::animated(kind, display_value)).then(|| {
                    painter
                        .ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                    painter.ctx().input(|input| input.time)
                });
                crate::visu_widgets::paint(
                    &clipped,
                    rect,
                    body,
                    &widget.preset,
                    scale,
                    colors,
                    display_value,
                    series,
                    clock,
                );
            }
        }
    }
}

fn trend_stats(values: &[f64]) -> Option<(f64, f64, f64)> {
    if values.len() < 2 || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let (low, high) = values
        .iter()
        .copied()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    Some((*values.last()?, low, high))
}

pub(crate) fn trend_number(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude != 0. && !(0.01..10_000.).contains(&magnitude) {
        return format!("{value:.2e}");
    }
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

pub(crate) fn gauge_percent(value: &str) -> Option<f64> {
    let value = value.trim();
    let percent = crate::visu_design::parse_number(value.strip_suffix('%').unwrap_or(value))?;
    (0.0..=100.0).contains(&percent).then_some(percent)
}

thread_local! {
    static DECIMAL_COMMA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LANGUAGE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Sets the language rows are shown in (`DataRow::label_in`); empty: their own labels.
pub fn set_language(code: &str) {
    LANGUAGE.with(|cell| {
        if *cell.borrow() != code {
            *cell.borrow_mut() = code.to_owned();
        }
    });
}

pub fn language() -> String {
    LANGUAGE.with(|cell| cell.borrow().clone())
}

/// Sets how the design being painted shows numbers; renderers call it before painting.
pub fn set_decimal_comma(comma: bool) {
    DECIMAL_COMMA.with(|cell| cell.set(comma));
}

pub fn decimal_comma() -> bool {
    DECIMAL_COMMA.with(std::cell::Cell::get)
}

/// `text` as shown: with a decimal comma, a point between two digits becomes a comma
/// (17.9 °C → 17,9 °C); names such as MAIN_1.TEMP keep their points.
pub fn shown_number(text: &str) -> std::borrow::Cow<'_, str> {
    if !decimal_comma() || !text.contains('.') {
        return std::borrow::Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let shown = chars
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            let digit = |at: Option<&char>| at.is_some_and(char::is_ascii_digit);
            if c == '.' && index > 0 && digit(chars.get(index - 1)) && digit(chars.get(index + 1)) {
                ','
            } else {
                c
            }
        })
        .collect();
    std::borrow::Cow::Owned(shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visu_design::{ButtonPosition, Canvas, PanelAction, Preset};

    #[test]
    fn trend_stats_preserve_source_order_and_range() {
        assert_eq!(trend_stats(&[2., -7., 20., 4.]), Some((4., -7., 20.)));
        assert_eq!(trend_stats(&[2.]), None);
        assert_eq!(trend_stats(&[2., f64::NAN]), None);
    }

    #[test]
    fn gauge_accepts_percent_numbers_and_rejects_missing_or_out_of_range_values() {
        for (input, expected) in [("0", 0.), (" 72.5 % ", 72.5), ("100", 100.)] {
            assert_eq!(gauge_percent(input), Some(expected));
        }
        for input in ["—", "", "-1", "100.1", "NaN", "Infinity", "72 kW"] {
            assert_eq!(gauge_percent(input), None);
        }
    }

    #[test]
    fn switching_to_free_keeps_automatically_sized_buttons() {
        let mut widget = Widget::new(Preset::builtin(Kind::ButtonRail), 0, Canvas::default());
        widget.preset.title.clear();
        widget.width = 240;
        widget.height = 112;
        widget.preset.rail_layout = RailLayout::Top;
        widget.preset.actions = vec![PanelAction::default(); 3];
        let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(240., 112.));
        let before: Vec<_> = (0..3)
            .map(|index| action_rect(&widget, bounds, index, 1.))
            .collect();
        assert!(set_rail_layout(&mut widget, RailLayout::Free));
        assert!(free_rail_fits(&widget));
        for (index, expected) in before.into_iter().enumerate() {
            let actual = action_rect(&widget, bounds, index, 1.);
            assert_eq!(actual.width(), expected.width());
            assert!(
                actual.height() <= expected.height() && expected.height() - actual.height() < 1.
            );
            assert!(actual.min.distance(expected.min) < 1.);
        }
    }

    #[test]
    fn configured_rail_packs_from_each_edge_and_free_buttons_snap_past_margins() {
        let mut widget = Widget::new(Preset::builtin(Kind::ButtonRail), 0, Canvas::default());
        widget.preset.title.clear();
        widget.width = 240;
        widget.height = 160;
        widget.preset.actions = vec![
            PanelAction {
                width: Some(40),
                height: Some(20),
                ..Default::default()
            };
            2
        ];
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(240., 160.));
        for (layout, axis, first, second) in [
            (RailLayout::Top, 1, 6., 30.),
            (RailLayout::Bottom, 1, 130., 106.),
            (RailLayout::Left, 0, 10., 54.),
            (RailLayout::Right, 0, 190., 146.),
        ] {
            widget.preset.rail_layout = layout;
            assert_eq!(action_rect(&widget, rect, 0, 1.).min[axis], first);
            assert_eq!(action_rect(&widget, rect, 1, 1.).min[axis], second);
        }
        assert!(set_rail_layout(&mut widget, RailLayout::Free));
        assert_eq!(widget.preset.actions[0].position.unwrap().x, 190);
        assert_eq!(widget.preset.actions[1].position.unwrap().x, 146);
        assert!(!set_rail_layout(&mut widget, RailLayout::Free));
        widget.preset.actions[0].position = Some(ButtonPosition { x: 120, y: 70 });
        widget.preset.actions[1].position = Some(ButtonPosition { x: 70, y: 70 });
        widget.preset.actions[0].margins = Some(ButtonMargins {
            left: 3,
            right: 8,
            top: 4,
            bottom: 5,
        });
        widget.preset.actions[1].margins = Some(ButtonMargins {
            left: 7,
            right: 2,
            top: 1,
            bottom: 2,
        });
        assert!(move_free_button(
            &mut widget,
            1,
            ButtonPosition { x: 161, y: 70 }
        ));
        assert_eq!(action_rect(&widget, rect, 0, 1.).min, pos2(120., 70.));
        assert_eq!(action_rect(&widget, rect, 1, 1.).min, pos2(175., 70.));
        widget.x = 0;
        widget.y = 10;
        assert!(place_free_button(
            &mut widget,
            1,
            ButtonPosition { x: 161, y: 70 },
            Some(20)
        ));
        assert_eq!(action_rect(&widget, rect, 1, 1.).min, pos2(180., 70.));
        let web: Vec<Vec<[f32; 4]>> = serde_json::from_str(&web_button_rects(&[widget])).unwrap();
        assert_eq!(web[0][1], [180., 70., 40., 20.]);
    }

    #[test]
    fn rail_alignment_and_free_placement_share_web_geometry() {
        let mut widget = Widget::new(Preset::builtin(Kind::ButtonRail), 0, Canvas::default());
        widget.preset.title.clear();
        widget.width = 200;
        widget.height = 160;
        widget.preset.actions = vec![
            PanelAction {
                width: Some(40),
                height: Some(20),
                ..Default::default()
            },
            PanelAction::default(),
        ];
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(200., 160.));
        for (alignment, origin) in [
            (ButtonAlignment::Top, pos2(80., 6.)),
            (ButtonAlignment::Bottom, pos2(80., 56.)),
            (ButtonAlignment::Left, pos2(10., 31.)),
            (ButtonAlignment::Right, pos2(150., 31.)),
        ] {
            widget.preset.actions[0].alignment = alignment;
            assert_eq!(action_rect(&widget, rect, 0, 1.).min, origin);
        }
        widget.preset.actions[0].alignment = ButtonAlignment::None;
        widget.preset.actions[0].position = Some(ButtonPosition { x: 28, y: 118 });
        assert_eq!(action_index_at(&widget, rect, 1., pos2(28., 118.)), Some(1));
        let web: Vec<Vec<[f32; 4]>> = serde_json::from_str(&web_button_rects(&[widget])).unwrap();
        assert_eq!(web[0][0], [28., 118., 40., 20.]);
    }
}
