//! Code-native block pictograms; no font-dependent timer or edge glyphs.
use crate::fbd::BlockKind;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};
pub fn paint_inputs(p: &Painter, rect: Rect, kind: BlockKind, inputs: usize, color: Color32) {
    if kind == BlockKind::Xor && inputs > 2 {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "2k+1",
            egui::FontId::proportional(rect.height() * 0.75),
            color,
        );
    } else {
        paint(p, rect, kind, color);
    }
}
pub fn paint(p: &Painter, rect: Rect, kind: BlockKind, color: Color32) {
    let stroke = Stroke::new(1.8_f32, color);
    let point = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    let line = |coords: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            coords.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };
    match kind {
        kind if kind.conversion_types().is_some() => {
            let (source, target) = kind.conversion_types().unwrap();
            let letter = |kind: crate::fbd_types::SignalType| match kind {
                crate::fbd_types::SignalType::Bool => "B",
                crate::fbd_types::SignalType::Int => "I",
                crate::fbd_types::SignalType::Dint => "D",
                crate::fbd_types::SignalType::Real => "R",
                crate::fbd_types::SignalType::Time => "T",
            };
            let (left, right) = (letter(source), letter(target));
            p.text(
                point(0.1, 0.5),
                egui::Align2::CENTER_CENTER,
                left,
                egui::FontId::monospace(rect.height() * 0.65),
                color,
            );
            p.text(
                point(0.9, 0.5),
                egui::Align2::CENTER_CENTER,
                right,
                egui::FontId::monospace(rect.height() * 0.65),
                color,
            );
            line(&[(0.3, 0.5), (0.7, 0.5), (0.55, 0.3)]);
            line(&[(0.7, 0.5), (0.55, 0.7)]);
        }
        BlockKind::Add => {
            line(&[(0.2, 0.5), (0.8, 0.5)]);
            line(&[(0.5, 0.15), (0.5, 0.85)]);
        }
        BlockKind::Div => line(&[(0.7, 0.1), (0.3, 0.9)]),
        BlockKind::Sub => line(&[(0.2, 0.5), (0.8, 0.5)]),
        BlockKind::Mul => {
            line(&[(0.25, 0.15), (0.75, 0.85)]);
            line(&[(0.25, 0.85), (0.75, 0.15)]);
        }
        BlockKind::Ton | BlockKind::Tof | BlockKind::Tp => {
            line(&[
                (0.02, 0.35),
                (0.20, 0.35),
                (0.20, 0.05),
                (0.62, 0.05),
                (0.62, 0.35),
                (0.98, 0.35),
            ]);
            match kind {
                BlockKind::Ton => line(&[
                    (0.02, 0.92),
                    (0.40, 0.92),
                    (0.40, 0.62),
                    (0.62, 0.62),
                    (0.62, 0.92),
                    (0.98, 0.92),
                ]),
                BlockKind::Tof => line(&[
                    (0.02, 0.92),
                    (0.20, 0.92),
                    (0.20, 0.62),
                    (0.84, 0.62),
                    (0.84, 0.92),
                    (0.98, 0.92),
                ]),
                _ => line(&[
                    (0.02, 0.92),
                    (0.20, 0.92),
                    (0.20, 0.62),
                    (0.48, 0.62),
                    (0.48, 0.92),
                    (0.98, 0.92),
                ]),
            }
        }
        BlockKind::Ctu | BlockKind::Ctd | BlockKind::Ctud => {
            let up = [
                (0.05, 0.90),
                (0.30, 0.90),
                (0.30, 0.65),
                (0.55, 0.65),
                (0.55, 0.40),
                (0.80, 0.40),
                (0.80, 0.15),
                (0.98, 0.15),
            ];
            let points: Vec<_> = up
                .iter()
                .map(|&(x, y)| (x, if kind == BlockKind::Ctd { 1. - y } else { y }))
                .collect();
            line(&points);
            if kind==BlockKind::Ctud {line(&[(0.05,0.15),(0.30,0.15),(0.30,0.40),(0.55,0.40),(0.55,0.65),(0.80,0.65),(0.80,0.90),(0.98,0.90)]);}
        }
        BlockKind::Rising | BlockKind::Falling => {
            let rising = kind == BlockKind::Rising;
            let a = if rising { 0.85 } else { 0.15 };
            let b = 1. - a;
            line(&[(0.02, a), (0.5, a), (0.5, b), (0.98, b)]);
            let tip = if rising { 0.25 } else { 0.75 };
            let base = if rising { 0.45 } else { 0.55 };
            line(&[(0.36, base), (0.5, tip), (0.64, base)]);
        }
        BlockKind::Input | BlockKind::Output => {
            line(&[
                (0.05, 0.2),
                (0.65, 0.2),
                (0.95, 0.5),
                (0.65, 0.8),
                (0.05, 0.8),
                (0.05, 0.2),
            ]);
            line(&[(0.22, 0.5), (0.7, 0.5)]);
        }
        BlockKind::Sr | BlockKind::Rs => {
            p.rect_stroke(rect.shrink(1.), 0., stroke, egui::StrokeKind::Inside);
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                kind.symbol(),
                egui::FontId::monospace(rect.height() * 0.65),
                color,
            );
        }
        _ => {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                kind.symbol(),
                egui::FontId::proportional(rect.height() * 0.85),
                color,
            );
        }
    }
}
