//! Tables wider than their pane (Studio 0.999.354): the first column stays while the rest
//! scrolls sideways, and a shade at the right edge says that there is more. The table is one
//! ordinary grid; its first column only reserves room (`Pinned::cell`), and the cells are drawn
//! over the grid afterwards (`Pinned::show`), so the rows line up by themselves.
use crate::look as theme;
use egui::{self, epaint::Mesh, pos2, vec2, Color32, Rect, Sense, Stroke};

/// The gap between the pinned column and what scrolls beside it.
const GAP: f32 = 5.;

/// The first column of a table: one cell per row, the heading first.
pub struct Pinned {
    width: f32,
    cells: Vec<Rect>,
}

impl Pinned {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            cells: Vec::new(),
        }
    }

    /// Reserves the row's first cell in the grid.
    pub fn cell(&mut self, ui: &mut egui::Ui) {
        let height = ui.spacing().interact_size.y;
        let (rect, _) = ui.allocate_exact_size(vec2(self.width, height), Sense::hover());
        self.cells.push(rect);
    }

    /// How many rows have their cell, the heading too.
    pub fn rows(&self) -> usize {
        self.cells.len()
    }

    /// Draws the column where it stays in view: after the grid, in the same scroll area.
    /// `contents` draws row `n` (0 is the heading).
    pub fn show(self, ui: &mut egui::Ui, mut contents: impl FnMut(&mut egui::Ui, usize)) {
        let (Some(first), Some(last)) = (self.cells.first(), self.cells.last()) else {
            return;
        };
        let view = ui.clip_rect();
        let left = first.left().max(view.left());
        let moved = left - first.left();
        if moved > 0.5 {
            let back = Rect::from_min_max(
                pos2(view.left(), first.top() - 4.),
                pos2(left + self.width + GAP, last.bottom() + 4.),
            );
            ui.painter().rect_filled(back, 0., page(ui));
            let spacing = ui.spacing().item_spacing.y;
            // The grid's stripes go on under the column.
            for cell in self.cells.iter().skip(1).step_by(2) {
                let stripe =
                    Rect::from_x_y_ranges(back.x_range(), cell.y_range().expand(spacing / 2.));
                ui.painter()
                    .rect_filled(stripe, 0., ui.visuals().faint_bg_color);
            }
            ui.painter().vline(
                back.right(),
                back.y_range(),
                Stroke::new(1_f32, theme::border()),
            );
            let dark = Color32::from_black_alpha(70);
            shade(
                ui.painter(),
                dark,
                back.right(),
                back.right() + 8.,
                back.y_range(),
            );
            // What has scrolled under the column is not reached through it.
            ui.interact(back, ui.scope_id().with("pinned-back"), Sense::click());
        }
        for (row, cell) in self.cells.iter().enumerate() {
            let place = cell.translate(vec2(moved, 0.));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt(("pinned", row))
                    .max_rect(place)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| contents(ui, row),
            );
        }
    }
}

/// Scrolls `contents` both ways within `max_height` (only sideways when it is infinite), with scroll bars that are seen before the
/// pointer finds them and a shade at the right edge while there is more that way.
pub fn scroll<R>(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    max_height: f32,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.scope(|ui| {
        let mut bars = egui::style::ScrollStyle::solid();
        bars.bar_width = 6.;
        // The handle has a quiet colour of its own: a light theme's field colour is the page's.
        bars.foreground_color = true;
        ui.spacing_mut().scroll = bars;
        let visuals = ui.visuals().clone();
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.fg_stroke.color = theme::muted().gamma_multiply(0.55);
        widgets.hovered.fg_stroke.color = theme::muted();
        widgets.active.fg_stroke.color = theme::muted();
        let output = egui::ScrollArea::new([true, max_height.is_finite()])
            .id_salt(id)
            .max_height(max_height)
            .show(ui, |ui| {
                *ui.visuals_mut() = visuals;
                contents(ui)
            });
        let mut view = output.inner_rect;
        view.max.y = view.max.y.min(view.min.y + output.content_size.y);
        if output.content_size.x - output.state.clamped_offset().x > view.width() + 1. {
            // The cells fade into the page, which reads as «goes on» in dark and light themes.
            shade(
                ui.painter(),
                page(ui),
                view.right() + 1.,
                view.right() - 40.,
                view.y_range(),
            );
        }
        output.inner
    })
    .inner
}

thread_local! {
    static SURFACE: std::cell::Cell<Option<Color32>> = const { std::cell::Cell::new(None) };
}

/// Tables drawn by `contents` stand on `color`, as in a card.
pub fn on<R>(color: Color32, contents: impl FnOnce() -> R) -> R {
    let before = SURFACE.replace(Some(color));
    let inner = contents();
    SURFACE.set(before);
    inner
}

/// What the table stands on: its card, the document's page, or the window it is in.
fn page(ui: &egui::Ui) -> Color32 {
    if let Some(color) = SURFACE.get() {
        color
    } else if ui.layer_id().order == egui::Order::Background {
        theme::editor()
    } else {
        ui.visuals().window_fill
    }
}

/// `color` at `from`, fading to nothing at `to`.
fn shade(painter: &egui::Painter, color: Color32, from: f32, to: f32, y: egui::Rangef) {
    let mut mesh = Mesh::default();
    for (x, color) in [(from, color), (to, Color32::TRANSPARENT)] {
        mesh.colored_vertex(pos2(x, y.min), color);
        mesh.colored_vertex(pos2(x, y.max), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_at(shape: &egui::Shape, wanted: &str, found: &mut Vec<egui::Pos2>) {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == wanted => found.push(text.pos),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| text_at(s, wanted, found)),
            _ => {}
        }
    }

    #[test]
    fn the_first_column_stays_while_the_rest_scrolls() {
        let ctx = egui::Context::default();
        theme::set(&ctx, theme::Palette::DARK);
        let mut names = ["TankHigh".to_owned(), "PumpFault".to_owned()];
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 300.))),
                events,
                ..Default::default()
            };
            let output = crate::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    scroll(ui, "table", 200., |ui| {
                        let mut first = Pinned::new(110.);
                        egui::Grid::new("grid").striped(true).show(ui, |ui| {
                            for row in 0..=names.len() {
                                first.cell(ui);
                                for column in 0..8 {
                                    ui.add_sized(
                                        [80., 20.],
                                        egui::Label::new(format!("{row}.{column}")),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                        first.show(ui, |ui, row| {
                            match row.checked_sub(1) {
                                Some(at) => {
                                    ui.add(crate::field(&mut names[at]).desired_width(112.))
                                }
                                None => ui.label("Name"),
                            };
                        });
                    })
                });
            });
            if let Some(folder) = crate::preview::folder() {
                let svg = crate::preview::svg(&output.shapes, vec2(400., 300.), theme::editor());
                std::fs::write(folder.join("wide-table.svg"), svg).unwrap();
            }
            let place = |wanted: &str| {
                let mut found = Vec::new();
                output
                    .shapes
                    .iter()
                    .for_each(|s| text_at(&s.shape, wanted, &mut found));
                found.first().copied()
            };
            (
                place("PumpFault").unwrap(),
                place("Name").unwrap(),
                place("2.2").unwrap(),
            )
        };
        let before = frame(vec![]);
        assert!(
            (before.0.y - before.2.y).abs() < 4.,
            "the rows line up: {before:?}"
        );
        frame(vec![egui::Event::PointerMoved(pos2(250., 40.))]);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(-160., 0.),
            modifiers: Default::default(),
        };
        frame(vec![wheel]);
        let mut after = before;
        for _ in 0..40 {
            after = frame(vec![]);
        }
        assert!(
            after.2.x < before.2.x - 100.,
            "the table scrolled: {after:?}"
        );
        assert!(
            (after.0.x - before.0.x).abs() < 3. && (after.1.x - before.1.x).abs() < 3.,
            "{after:?}"
        );
        assert!((after.0.y - after.2.y).abs() < 4.);
    }
}
