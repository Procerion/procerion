//! Line pictures for the top of a tool's window and its empty pages, drawn in code.
use crate::look::accent;
use egui::{pos2, Painter, Pos2, Rect, Stroke, StrokeKind};

fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x,
        rect.top() + rect.height() * y,
    )
}

fn stroke(rect: Rect) -> Stroke {
    Stroke::new((rect.width() / 13.).max(1.3), accent())
}

fn path(painter: &Painter, rect: Rect, points: &[(f32, f32)]) {
    for pair in points.windows(2) {
        let ends = [
            at(rect, pair[0].0, pair[0].1),
            at(rect, pair[1].0, pair[1].1),
        ];
        painter.line_segment(ends, stroke(rect));
    }
}

fn frame(painter: &Painter, rect: Rect, [left, top, right, bottom]: [f32; 4]) {
    let area = Rect::from_min_max(at(rect, left, top), at(rect, right, bottom));
    painter.rect_stroke(area, 2., stroke(rect), StrokeKind::Inside);
}

/// A house, for what shows the plant in a home.
pub fn house(painter: &Painter, rect: Rect) {
    let walls = [(0.16, 0.42), (0.16, 0.92), (0.84, 0.92), (0.84, 0.42)];
    path(painter, rect, &walls);
    path(painter, rect, &[(0.04, 0.52), (0.5, 0.1), (0.96, 0.52)]);
    path(
        painter,
        rect,
        &[(0.41, 0.92), (0.41, 0.62), (0.59, 0.62), (0.59, 0.92)],
    );
}

/// A charging post with its cable.
pub fn charger(painter: &Painter, rect: Rect) {
    frame(painter, rect, [0.12, 0.06, 0.6, 0.94]);
    let bolt = [(0.4, 0.2), (0.27, 0.48), (0.45, 0.48), (0.32, 0.76)];
    path(painter, rect, &bolt);
    let cable = [
        (0.6, 0.72),
        (0.78, 0.72),
        (0.78, 0.4),
        (0.92, 0.4),
        (0.92, 0.22),
    ];
    path(painter, rect, &cable);
}

/// A screen on its foot, for an HMI.
pub fn screen(painter: &Painter, rect: Rect) {
    frame(painter, rect, [0.02, 0.12, 0.98, 0.74]);
    path(painter, rect, &[(0.5, 0.74), (0.5, 0.92)]);
    path(painter, rect, &[(0.28, 0.92), (0.72, 0.92)]);
    path(
        painter,
        rect,
        &[(0.18, 0.56), (0.36, 0.38), (0.54, 0.5), (0.8, 0.28)],
    );
}
