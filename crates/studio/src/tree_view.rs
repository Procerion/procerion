//! The rows of the project tree: every row spans the pane, with a chevron column, an icon, the
//! name with what follows it dimmed, and a mark at the right edge.
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

pub const ROW: f32 = 24.0;
/// The chevron's column, which a row without children leaves empty so icons line up.
const CHEVRON: f32 = 16.0;
const INDENT: f32 = 14.0;
const TEXT: f32 = 13.5;

pub struct Row<'a> {
    icon: Icon,
    label: &'a str,
    selected: bool,
    strong: bool,
    color: Option<Color32>,
    /// A count at the right edge, such as the errors of a program.
    badge: Option<(String, Color32)>,
    /// A dot at the right edge, such as the PLC's state.
    dot: Option<Color32>,
}

impl<'a> Row<'a> {
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            selected: false,
            strong: false,
            color: None,
            badge: None,
            dot: None,
        }
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn strong(mut self, strong: bool) -> Self {
        self.strong = strong;
        self
    }
    pub fn color(mut self, color: Option<Color32>) -> Self {
        self.color = color;
        self
    }
    pub fn badge(mut self, badge: Option<(String, Color32)>) -> Self {
        self.badge = badge;
        self
    }
    pub fn dot(mut self, dot: Option<Color32>) -> Self {
        self.dot = dot;
        self
    }
    /// A row without children.
    pub fn show(self, ui: &mut Ui) -> Response {
        self.paint(ui, None).0
    }

    /// The row, and whether its chevron was clicked.
    fn paint(self, ui: &mut Ui, open: Option<bool>) -> (Response, bool) {
        let size = Vec2::new(ui.available_width().max(60.0), ROW);
        let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        ui.spacing_mut().item_spacing.y = spacing;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                self.selected,
                self.label,
            )
        });
        let clip = ui.clip_rect();
        let whole = Rect::from_x_y_ranges(clip.x_range(), rect.y_range());
        let painter = ui.painter();
        if self.selected {
            painter.rect_filled(whole, 0.0, theme::selection());
            painter.rect_filled(
                Rect::from_min_size(whole.min, Vec2::new(3.0, ROW)),
                0.0,
                theme::accent(),
            );
        } else if response.hovered() || response.context_menu_opened() {
            painter.rect_filled(whole, 0.0, theme::text().gamma_multiply(0.07));
        }
        if response.has_focus() && !self.selected {
            painter.rect_stroke(
                whole.shrink(1.0),
                2.0,
                Stroke::new(1.0_f32, theme::border()),
                egui::StrokeKind::Inside,
            );
        }
        let mut toggled = false;
        if let Some(open) = open {
            let cell = Rect::from_min_size(rect.min, Vec2::new(CHEVRON, ROW));
            let chevron = ui.interact(cell, response.id.with("chevron"), Sense::click());
            toggled = chevron.clicked();
            let color = if chevron.hovered() {
                theme::text()
            } else {
                theme::muted()
            };
            let c = cell.center();
            let points: [Pos2; 3] = if open {
                [
                    c + Vec2::new(-3.5, -1.7),
                    c + Vec2::new(0.0, 2.0),
                    c + Vec2::new(3.5, -1.7),
                ]
            } else {
                [
                    c + Vec2::new(-1.7, -3.5),
                    c + Vec2::new(2.0, 0.0),
                    c + Vec2::new(-1.7, 3.5),
                ]
            };
            ui.painter().add(egui::Shape::line(
                points.to_vec(),
                Stroke::new(1.4_f32, color),
            ));
        }
        let mut right = clip.right().min(rect.right()) - 4.0;
        if let Some((text, color)) = &self.badge {
            let galley =
                ui.painter()
                    .layout_no_wrap(text.clone(), FontId::proportional(11.0), *color);
            let pill = Rect::from_min_size(
                Pos2::new(
                    right - galley.size().x.max(6.0) - 10.0,
                    rect.center().y - 8.0,
                ),
                Vec2::new(galley.size().x.max(6.0) + 10.0, 16.0),
            );
            ui.painter()
                .rect_filled(pill, 8.0, color.gamma_multiply(0.18));
            ui.painter()
                .galley(pill.center() - galley.size() / 2.0, galley, *color);
            right = pill.left() - 4.0;
        }
        if let Some(color) = self.dot {
            ui.painter()
                .circle_filled(Pos2::new(right - 5.0, rect.center().y), 4.0, color);
            right -= 14.0;
        }
        let icon = Rect::from_center_size(
            Pos2::new(rect.left() + CHEVRON + 8.0, rect.center().y),
            Vec2::splat(14.0),
        );
        icons::paint(ui, icon, self.icon);
        let left = icon.right() + 7.0;
        let color = self
            .color
            .or(ui.visuals().override_text_color)
            .unwrap_or_else(theme::text);
        let (name, rest) = split(self.label);
        let mut job = egui::text::LayoutJob::default();
        let font = FontId::proportional(TEXT);
        let name_color = if self.strong && self.color.is_none() {
            theme::accent()
        } else {
            color
        };
        job.append(
            name,
            0.0,
            egui::TextFormat::simple(font.clone(), name_color),
        );
        job.append(rest, 0.0, egui::TextFormat::simple(font, theme::muted()));
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(20.0));
        let galley = ui.painter().layout_job(job);
        let elided = galley.elided;
        ui.painter().galley(
            Pos2::new(left, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        let response = if elided {
            response.on_hover_text(self.label)
        } else {
            response
        };
        (response, toggled)
    }
}

/// The name, and what is dimmed after it: a kind or count in parentheses, or details after « · ».
fn split(label: &str) -> (&str, &str) {
    let at = label
        .find(" · ")
        .or_else(|| label.ends_with(')').then(|| label.rfind(" (")).flatten());
    label.split_at(at.unwrap_or(label.len()))
}

/// A row with children under it. A click on the chevron folds it, and so does a double click, or
/// a click anywhere when `folds` (the row opens nothing itself).
pub fn branch(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    open: bool,
    folds: bool,
    row: Row,
    body: impl FnOnce(&mut Ui),
) -> Response {
    let id = ui.make_persistent_id(id);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let (response, chevron) = row.paint(ui, Some(state.is_open()));
    if chevron
        || if folds {
            response.clicked()
        } else {
            response.double_clicked()
        }
    {
        state.toggle(ui);
    }
    state.show_body_unindented(ui, |ui| indented(ui, body));
    response
}

/// Rows one level in, with a faint line down from the row above them.
pub fn indented(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let mut rect = ui.available_rect_before_wrap();
    let line = rect.left() + CHEVRON / 2.0;
    let top = rect.top();
    rect.min.x += INDENT;
    let inner = ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        body(ui);
    });
    let bottom = inner.response.rect.bottom();
    if bottom > top + 1.0 {
        ui.painter().vline(
            line,
            top..=bottom - 2.0,
            Stroke::new(1.0_f32, theme::border().gamma_multiply(0.5)),
        );
    }
}

/// A dimmed «+ …» row that adds something.
pub fn action(ui: &mut Ui, label: &str) -> Response {
    Row::new(Icon::Plus, label.trim_start_matches("+ "))
        .color(Some(theme::muted()))
        .show(ui)
}

/// The same look for a row that opens a menu.
pub fn action_menu<R>(ui: &mut Ui, label: &str, menu: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    ui.horizontal(|ui| {
        ui.set_min_height(ROW);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(CHEVRON + 1.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        icons::paint(ui, rect, Icon::Plus);
        let text = egui::RichText::new(label).size(TEXT).color(theme::muted());
        ui.add_space(7.0);
        egui::menu::menu_custom_button(ui, egui::Button::new(text).frame(false), menu).inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_follows_a_name_is_dimmed() {
        assert_eq!(split("FB_Pump (FB)"), ("FB_Pump", " (FB)"));
        assert_eq!(split("MainTask · 100 ms"), ("MainTask", " · 100 ms"));
        assert_eq!(split("Libraries"), ("Libraries", ""));
        assert_eq!(split("(FB)"), ("(FB)", ""));
    }

    #[test]
    fn a_branch_folds_by_its_chevron_and_opens_by_its_name() {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0))),
                events,
                ..Default::default()
            };
            let (mut children, mut clicked, mut rect) = (false, false, Rect::NOTHING);
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = branch(
                        ui,
                        "device",
                        true,
                        false,
                        Row::new(Icon::Device, "PLC"),
                        |ui| {
                            children = true;
                            Row::new(Icon::St, "Main (PRG)").show(ui);
                        },
                    );
                    clicked = row.clicked();
                    rect = row.rect;
                });
            });
            (children, clicked, rect)
        };
        let click = |at: Pos2| {
            [true, false].map(|pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let (children, _, rect) = frame(vec![]);
        assert!(children);
        let name = rect.left_center() + Vec2::new(120.0, 0.0);
        let chevron = rect.left_center() + Vec2::new(8.0, 0.0);
        frame(vec![egui::Event::PointerMoved(name)]);
        let (children, clicked, _) = frame(click(name).to_vec());
        assert!(children && clicked);
        frame(vec![egui::Event::PointerMoved(chevron)]);
        let (_, clicked, _) = frame(click(chevron).to_vec());
        assert!(!clicked, "the chevron only folds");
        ctx.style_mut(|s| s.animation_time = 0.0);
        frame(vec![]);
        assert!(!frame(vec![]).0);
    }
}
