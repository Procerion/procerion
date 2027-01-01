//! Diagrams as pages for the electrical design (Studio 0.999.374): an FBD or Ladder network, or
//! an SFC chart, drawn as SVG on a page of a fixed size, black on white.
//!
//! The same diagram gives the same bytes on every computer, so a program that shows the page can
//! tell a changed diagram from one that was only saved again: nothing is measured with the
//! computer's fonts, the words are always English, and no date or version is written. The file
//! uses lines, rectangles, circles, polygons and text in millimetres, without scripts, styles,
//! links or anything outside the file.
//!
//! A diagram that would be too small to read on one page is cut into sheets, between its blocks
//! where that is possible, and each line that goes on says on which sheet.
use crate::fbd::{Block, BlockKind};
use crate::ladder::{Contact, CounterKind, Edge, Rung, TimerKind};
use crate::networks::Network;
use crate::sfc::Chart;
use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// The page the diagrams are drawn on, on its side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    A3,
    A4,
    AnsiB,
}
impl Paper {
    pub const ALL: [Self; 3] = [Self::A3, Self::A4, Self::AnsiB];
    pub fn name(self) -> &'static str {
        match self {
            Self::A3 => "A3",
            Self::A4 => "A4",
            Self::AnsiB => "ANSI B",
        }
    }
    /// Width and height in millimetres.
    pub fn size(self) -> [f32; 2] {
        match self {
            Self::A3 => [420., 297.],
            Self::A4 => [297., 210.],
            Self::AnsiB => [431.8, 279.4],
        }
    }
}

/// The margin round the page, and the room the headings take, in millimetres.
const MARGIN: f32 = 10.;
const HEADING: f32 = 18.;
/// Room at the edges for «goes on at sheet 2», when there are several sheets.
const EDGE: f32 = 9.;
/// Millimetres per unit of the drawing: never larger, on one page never smaller, and on sheets.
const LARGEST: f32 = 0.28;
const SMALLEST: f32 = 0.18;
const ON_SHEETS: f32 = 0.21;
/// The font size of the drawing's texts, in its own units.
const TEXT: f32 = 12.;
const SMALL: f32 = 10.5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    Start,
    Middle,
    End,
}
#[derive(Clone, Debug)]
enum Item {
    Line {
        points: Vec<Pos2>,
        width: f32,
        dashed: bool,
    },
    /// White inside.
    Rect {
        rect: Rect,
        width: f32,
    },
    Circle {
        center: Pos2,
        radius: f32,
        filled: bool,
    },
    Filled(Vec<Pos2>),
    /// Centred on the height of `at`.
    Text {
        at: Pos2,
        anchor: Anchor,
        size: f32,
        bold: bool,
        text: String,
        full: Option<String>,
    },
}

/// A diagram in its own units, before it is put on a page.
#[derive(Default)]
struct Drawing {
    items: Vec<Item>,
    /// What a cut between two sheets goes round.
    whole: Vec<Rect>,
}

/// About how wide a text is, without the computer's fonts: the width of Arial's letters.
fn text_width(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '|' | '\'' | '!' => 0.26,
            'f' | 't' | 'r' | ' ' | '(' | ')' | '[' | ']' | '/' | '-' => 0.34,
            'm' | 'w' | 'M' | 'W' | '%' | '@' | '→' | '⇄' => 0.9,
            'A'..='Z' => 0.69,
            _ => 0.56,
        })
        .sum::<f32>()
        * size
}
/// The text, shortened with «…» to `room`.
fn fitted(text: &str, size: f32, room: f32) -> String {
    if text_width(text, size) <= room {
        return text.to_owned();
    }
    let mut short = String::new();
    for c in text.chars() {
        short.push(c);
        if text_width(&short, size) + size * 0.9 > room {
            short.pop();
            break;
        }
    }
    format!("{}…", short.trim_end())
}
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Drawing {
    fn line(&mut self, points: &[Pos2]) {
        self.items.push(Item::Line {
            points: points.to_vec(),
            width: 1.4,
            dashed: false,
        });
    }
    fn heavy(&mut self, points: &[Pos2], width: f32) {
        self.items.push(Item::Line {
            points: points.to_vec(),
            width,
            dashed: false,
        });
    }
    fn rect(&mut self, rect: Rect, width: f32) {
        self.items.push(Item::Rect { rect, width });
        self.whole.push(rect);
    }
    /// A text no wider than `room`; the area it takes.
    fn text(&mut self, at: Pos2, anchor: Anchor, size: f32, text: &str, room: f32) -> Rect {
        self.words(at, anchor, size, false, text, room)
    }
    fn bold(&mut self, at: Pos2, anchor: Anchor, size: f32, text: &str, room: f32) -> Rect {
        self.words(at, anchor, size, true, text, room)
    }
    fn words(&mut self, at: Pos2, anchor: Anchor, size: f32, bold: bool, text: &str, room: f32) -> Rect {
        let text = one_line(text);
        let short = fitted(&text, size, room);
        let area = text_area(at, anchor, size, &short);
        if !short.is_empty() {
            self.whole.push(area);
            let full = (short != text).then_some(text);
            self.items.push(Item::Text {
                at,
                anchor,
                size,
                bold,
                text: short,
                full,
            });
        }
        area
    }
    fn bounds(&self) -> Rect {
        let all = self.items.iter().fold(Rect::NOTHING, |all, item| all.union(area(item)));
        if all.is_finite() && all.width() >= 0. {
            all.expand(4.)
        } else {
            Rect::from_min_size(Pos2::ZERO, Vec2::new(100., 60.))
        }
    }
}
fn text_area(at: Pos2, anchor: Anchor, size: f32, text: &str) -> Rect {
    let width = text_width(text, size);
    let left = match anchor {
        Anchor::Start => at.x,
        Anchor::Middle => at.x - width / 2.,
        Anchor::End => at.x - width,
    };
    Rect::from_min_size(pos2(left, at.y - size * 0.6), vec2(width, size * 1.2))
}
fn area(item: &Item) -> Rect {
    let of = |points: &[Pos2]| points.iter().fold(Rect::NOTHING, |r, &p| r.union(Rect::from_min_max(p, p)));
    match item {
        Item::Line { points, .. } | Item::Filled(points) => of(points),
        Item::Rect { rect, .. } => *rect,
        Item::Circle { center, radius, .. } => Rect::from_center_size(*center, Vec2::splat(radius * 2.)),
        Item::Text {
            at, anchor, size, text, ..
        } => text_area(*at, *anchor, *size, text),
    }
}

// FBD

/// What is written on an input pin without a wire: its value, or a timer's or counter's preset.
fn pin_value(graph: &crate::fbd::Graph, block: &Block, pin: usize) -> Option<String> {
    if graph.wires.iter().any(|w| w.to == block.id && w.pin == pin) {
        return None;
    }
    if let Some(value) = block.input_value(pin) {
        Some(value.to_owned())
    } else if block.timer_pt_pin() == Some(pin) {
        Some(format!("T#{}ms", block.delay_ms))
    } else if block.counter_pv_pin() == Some(pin) {
        Some(block.preset.to_string())
    } else {
        None
    }
}
const VALUE: f32 = 220.;
/// How much further apart than in the editor the blocks stand, so what is written on the pins
/// has room between them.
fn spread(graph: &crate::fbd::Graph) -> f32 {
    let room = |value: Option<String>| value.map_or(0., |v| text_width(&one_line(&v), SMALL).min(VALUE) + 20.);
    let before = |b: &Block| (0..b.pin_inputs()).map(|pin| room(pin_value(graph, b, pin))).fold(0., f32::max);
    let after = |b: &Block| {
        (0..b.pin_outputs())
            .map(|pin| room(b.output_value(pin).map(str::to_owned)))
            .fold(0., f32::max)
    };
    let sides: Vec<_> = graph.blocks.iter().map(|b| (b, before(b), after(b))).collect();
    let mut factor = 1f32;
    for (b, left, _) in &sides {
        for (a, _, right) in &sides {
            let apart = b.x - a.x;
            let beside = a.y < b.y + b.height() && b.y < a.y + a.height();
            if beside && apart >= 180. && left + right > 0. {
                // Room for the wires between them too.
                factor = factor.max((180. + left + right + 40.) / apart);
            }
        }
    }
    factor.min(2.2)
}
/// The wires of a network as they are laid: past the blocks and the values on the pins, and never
/// along a wire of another output, which would look like a connection.
struct Router<'a> {
    blocks: &'a [Rect],
    values: &'a [Rect],
    /// The straight parts so far, each with the output it comes from.
    laid: Vec<(Output, Pos2, Pos2)>,
}
/// A block and its output.
type Output = (u64, usize);

impl Router<'_> {
    fn cost(&self, source: Output, points: &[Pos2]) -> usize {
        let over = |areas: &[Rect], r: Rect| {
            areas
                .iter()
                .filter(|a| a.left() < r.right() && r.left() < a.right() && a.top() < r.bottom() && r.top() < a.bottom())
                .count()
        };
        points
            .windows(2)
            .map(|w| {
                let line = Rect::from_two_pos(w[0], w[1]);
                if line.width() < 0.1 && line.height() < 0.1 {
                    return 0;
                }
                let upright = line.height() > line.width();
                let along = self.laid.iter().filter(|(from, a, b)| {
                    let other = Rect::from_two_pos(*a, *b);
                    let same_way = (other.height() > other.width()) == upright && other.width() + other.height() > 0.1;
                    *from != source
                        && same_way
                        && if upright {
                            (other.left() - line.left()).abs() < 7. && other.top() < line.bottom() + 4. && line.top() < other.bottom() + 4.
                        } else {
                            (other.top() - line.top()).abs() < 5. && other.left() < line.right() + 4. && line.left() < other.right() + 4.
                        }
                });
                over(self.blocks, line) * 40 + over(self.values, line) * 10 + along.count() * 30
            })
            .sum()
    }
    /// The way from an output to an input to the right of it.
    fn way(&mut self, source: Output, start: Pos2, end: Pos2) -> Vec<Pos2> {
        let bend = |x: f32| vec![start, pos2(x, start.y), pos2(x, end.y), end];
        // Where a wire of this output already turns comes first: they share the way.
        let shared: Vec<f32> = self
            .laid
            .iter()
            .filter(|(from, a, b)| *from == source && a.x == b.x && a.x > start.x && a.x < end.x)
            .map(|l| l.1.x)
            .collect();
        let steps = (((end.x - start.x - 24.).max(0.) / 9.) as usize).min(120);
        let places = shared.into_iter().chain((0..=steps).map(|k| start.x + 12. + k as f32 * 9.));
        let mut best: Option<(usize, Vec<Pos2>)> = None;
        let mut consider = |cost: usize, points: Vec<Pos2>| {
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, points));
            }
            cost == 0
        };
        if !places.map(bend).any(|points| consider(self.cost(source, &points), points)) {
            // Along the free space above or below a block, the nearest first.
            let mut lanes: Vec<f32> = self
                .blocks
                .iter()
                .flat_map(|b| [7., 14., 21.].into_iter().flat_map(|d| [b.top() - d, b.bottom() + d]))
                .collect();
            let far = |y: f32| (y - start.y).abs() + (y - end.y).abs();
            lanes.sort_by(|a, b| far(*a).total_cmp(&far(*b)).then(a.total_cmp(b)));
            lanes.dedup();
            'lanes: for y in lanes.into_iter().take(24) {
                for k in 0..5 {
                    for j in 0..5 {
                        let (out, back) = (start.x + 12. + k as f32 * 9., end.x - 12. - j as f32 * 9.);
                        if out > back {
                            continue;
                        }
                        let points = vec![start, pos2(out, start.y), pos2(out, y), pos2(back, y), pos2(back, end.y), end];
                        if consider(self.cost(source, &points), points) {
                            break 'lanes;
                        }
                    }
                }
            }
        }
        best.map_or_else(|| bend((start.x + end.x) / 2.), |b| b.1)
    }
    fn lay(&mut self, source: Output, points: &[Pos2]) {
        self.laid.extend(
            points
                .windows(2)
                .filter(|w| w[0].distance(w[1]) > 0.1)
                .map(|w| (source, w[0], w[1])),
        );
    }
    /// Where the wires of one output part: a dot, as on a drawing.
    fn dots(&self) -> Vec<Pos2> {
        let mut dots: Vec<Pos2> = Vec::new();
        for &(source, a, b) in &self.laid {
            for at in [a, b] {
                let mut ways = [false; 4];
                for &(_, a, b) in self.laid.iter().filter(|l| l.0 == source) {
                    let r = Rect::from_two_pos(a, b);
                    if r.height() < 0.1 && (r.top() - at.y).abs() < 0.1 && r.left() - 0.1 < at.x && at.x < r.right() + 0.1 {
                        ways[0] |= r.left() < at.x - 0.1;
                        ways[1] |= r.right() > at.x + 0.1;
                    }
                    if r.width() < 0.1 && (r.left() - at.x).abs() < 0.1 && r.top() - 0.1 < at.y && at.y < r.bottom() + 0.1 {
                        ways[2] |= r.top() < at.y - 0.1;
                        ways[3] |= r.bottom() > at.y + 0.1;
                    }
                }
                if ways.iter().filter(|w| **w).count() > 2 && !dots.iter().any(|d| d.distance(at) < 0.1) {
                    dots.push(at);
                }
            }
        }
        dots
    }
}

fn fbd(network: &Network) -> Drawing {
    let mut d = Drawing::default();
    let graph = &network.graph;
    let find = |id| graph.blocks.iter().find(|b| b.id == id);
    let factor = spread(graph);
    let first = graph.blocks.iter().map(|b| b.x).fold(f32::MAX, f32::min);
    let rect = |b: &Block| Rect::from_min_size(pos2(first + (b.x - first) * factor, b.y), vec2(180., b.height()));
    let blocks: Vec<Rect> = graph.blocks.iter().map(|b| rect(b).expand2(vec2(-1., 5.))).collect();
    let values: Vec<Rect> = graph
        .blocks
        .iter()
        .flat_map(|b| (0..b.pin_inputs()).filter_map(move |pin| Some((b, pin, pin_value(graph, b, pin)?))))
        .map(|(b, pin, value)| {
            text_area(
                crate::fbd_ui::port(rect(b), true, pin) - vec2(15., 0.),
                Anchor::End,
                SMALL,
                &fitted(&one_line(&value), SMALL, VALUE),
            )
            .expand(2.)
        })
        .collect();
    let mut router = Router {
        blocks: &blocks,
        values: &values,
        laid: Vec::new(),
    };
    let bottom = graph.blocks.iter().map(|b| b.y + b.height()).fold(0., f32::max);
    let mut lane = 0;
    let mut wires: Vec<_> = graph
        .wires
        .iter()
        .filter_map(|wire| {
            let (from, to) = (find(wire.from)?, find(wire.to)?);
            Some((
                wire,
                crate::fbd_ui::output_port(rect(from), from, wire.from_pin),
                crate::fbd_ui::port(rect(to), true, wire.pin),
            ))
        })
        .collect();
    // The straight ones first, then the short ones, so the long ones go round them.
    wires.sort_by(|(_, a, b), (_, c, d)| {
        let long = |a: &Pos2, b: &Pos2| {
            if (a.y - b.y).abs() < 0.1 {
                0.
            } else {
                (a.x - b.x).abs() + (a.y - b.y).abs()
            }
        };
        long(a, b).total_cmp(&long(c, d))
    });
    for (wire, start, end) in wires {
        let source = (wire.from, wire.from_pin);
        let points = if wire.feedback || end.x <= start.x {
            // Round below the blocks, each such wire on its own height.
            lane += 1;
            let y = bottom + 14. + lane as f32 * 14.;
            let (out, back) = (start.x + 14. + lane as f32 * 3., end.x - 14. - lane as f32 * 3.);
            vec![start, pos2(out, start.y), pos2(out, y), pos2(back, y), pos2(back, end.y), end]
        } else {
            router.way(source, start, end)
        };
        router.lay(source, &points);
        if wire.feedback {
            d.text(
                pos2((points[2].x + points[3].x) / 2., points[2].y - 7.),
                Anchor::Middle,
                SMALL,
                "previous scan",
                200.,
            );
        }
        d.items.push(Item::Line {
            points,
            width: 1.4,
            dashed: wire.feedback,
        });
        if wire.inverted {
            d.items.push(Item::Circle {
                center: end - vec2(5., 0.),
                radius: 4.5,
                filled: false,
            });
        }
    }
    for center in router.dots() {
        d.items.push(Item::Circle {
            center,
            radius: 2.6,
            filled: true,
        });
    }
    for block in &graph.blocks {
        let r = rect(block);
        d.rect(r, 1.8);
        d.line(&[pos2(r.left(), r.top() + 26.), pos2(r.right(), r.top() + 26.)]);
        d.bold(pos2(r.center().x, r.top() + 13.), Anchor::Middle, TEXT + 1., &block.label(), 170.);
        let wired_out = |pin| graph.wires.iter().any(|w| w.from == block.id && w.from_pin == pin);
        for pin in 0..block.pin_inputs() {
            let at = crate::fbd_ui::port(r, true, pin);
            // The name may use what the output on the same height leaves.
            let beside = (0..block.pin_outputs())
                .filter(|&out| (crate::fbd_ui::output_port(r, block, out).y - at.y).abs() < 12.)
                .map(|out| text_width(&block.output_name_at(out), SMALL).min(78.))
                .fold(0., f32::max);
            d.text(at + vec2(7., 0.), Anchor::Start, SMALL, &block.input_name(pin), 158. - beside);
            if let Some(value) = pin_value(graph, block, pin) {
                d.line(&[at - vec2(12., 0.), at]);
                let area = d.text(at - vec2(15., 0.), Anchor::End, SMALL, &value, VALUE);
                d.whole.push(area.union(Rect::from_min_max(at, at)));
            }
        }
        for pin in 0..block.pin_outputs() {
            let at = crate::fbd_ui::output_port(r, block, pin);
            d.text(at - vec2(7., 0.), Anchor::End, SMALL, &block.output_name_at(pin), 78.);
            if let Some(value) = block.output_value(pin) {
                if wired_out(pin) {
                    d.text(at + vec2(5., -8.), Anchor::Start, SMALL, value, VALUE);
                } else {
                    d.line(&[at, at + vec2(12., 0.)]);
                    let area = d.text(at + vec2(15., 0.), Anchor::Start, SMALL, value, VALUE);
                    d.whole.push(area.union(Rect::from_min_max(at, at)));
                }
            }
        }
        // The variable of an input or output, else the constant; the instance of a block.
        let name = match block.kind {
            BlockKind::Jump => format!("→ {}", block.target.trim()),
            BlockKind::Input if block.binding.trim().is_empty() => constant(block),
            _ if !block.binding.trim().is_empty() => block.binding.trim().to_owned(),
            _ => block.name.clone(),
        };
        d.text(pos2(r.center().x, r.bottom() - 11.), Anchor::Middle, TEXT, &name, 168.);
        if block.kind == BlockKind::Execute {
            // As many lines of the code as the block has room for.
            let lines: Vec<&str> = block.execute_code.lines().filter(|l| !l.trim().is_empty()).collect();
            let room = ((r.height() - 56.) / 13.) as usize;
            for (n, line) in lines.iter().take(room).enumerate() {
                let line = if n + 1 == room && lines.len() > room { "…" } else { line };
                d.text(pos2(r.left() + 50., r.top() + 40. + n as f32 * 13.), Anchor::Start, 9., line, 100.);
            }
        }
        // What the block is bound to beside its pins: its I/O module and variable-bound ports.
        let mut bound: Vec<String> = block
            .port_bindings
            .iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|(port, v)| format!("{port}: {}", v.trim().trim_start_matches('@')))
            .collect();
        if !block.module.trim().is_empty() {
            bound.insert(0, format!("Module {}", block.module.trim()));
        }
        if !bound.is_empty() {
            d.text(pos2(r.left(), r.top() - 9.), Anchor::Start, SMALL, &bound.join(" · "), 240.);
        }
    }
    d
}
fn constant(block: &Block) -> String {
    let value = if !block.signal_type.is_bool() {
        block.constant_literal().unwrap_or_else(|_| block.numeric_value.clone())
    } else if block.value {
        "TRUE".into()
    } else {
        "FALSE".into()
    };
    if block.name.trim().is_empty() || block.name.trim() == value {
        value
    } else {
        format!("{} = {value}", block.name.trim())
    }
}

// Ladder

/// Room for a contact with its variable above it, and the height of a row.
const CONTACT: f32 = 150.;
const ROW: f32 = 62.;
/// A box on the power line: how wide, and how far below the line its other pins start.
const BOX: f32 = 170.;
const PIN: f32 = 22.;

/// A coil's arc on a circle of radius 1: written out, so it is the same on every computer.
const ARC: [(f32, f32); 9] = [
    (0.582, -0.813),
    (0.757, -0.654),
    (0.889, -0.457),
    (0.972, -0.235),
    (1., 0.),
    (0.972, 0.235),
    (0.889, 0.457),
    (0.757, 0.654),
    (0.582, 0.813),
];

fn contact(d: &mut Drawing, c: &Contact, x: f32, y: f32) {
    let middle = x + CONTACT / 2.;
    if let Some(timer) = &c.timer {
        let frame = Rect::from_center_size(pos2(middle, y), vec2(CONTACT - 24., 34.));
        d.line(&[pos2(x, y), pos2(frame.left(), y)]);
        d.line(&[pos2(frame.right(), y), pos2(x + CONTACT, y)]);
        d.line(&[frame.left_top(), frame.right_top(), frame.right_bottom(), frame.left_bottom(), frame.left_top()]);
        d.text(pos2(middle, y - 7.), Anchor::Middle, TEXT, timer.kind.label(), frame.width() - 6.);
        d.text(pos2(middle, y + 8.), Anchor::Middle, SMALL, &format!("PT {} ms", timer.preset_ms), frame.width() - 6.);
        d.whole.push(frame);
        return;
    }
    d.line(&[pos2(x, y), pos2(middle - 7., y)]);
    d.line(&[pos2(middle + 7., y), pos2(x + CONTACT, y)]);
    for side in [-7., 7.] {
        d.heavy(&[pos2(middle + side, y - 13.), pos2(middle + side, y + 13.)], 2.2);
    }
    if c.normally_closed {
        d.heavy(&[pos2(middle - 12., y + 14.), pos2(middle + 12., y - 14.)], 1.8);
    }
    let mark = match c.edge {
        Edge::Level => "",
        Edge::Rising => "P",
        Edge::Falling => "N",
        Edge::FallingInitialPulse => "N*",
    };
    d.text(pos2(middle, y), Anchor::Middle, SMALL, mark, 13.);
    d.text(pos2(middle, y - 23.), Anchor::Middle, TEXT, &c.variable, CONTACT - 8.);
    d.whole.push(Rect::from_center_size(pos2(middle, y), vec2(28., 30.)));
}
/// Contacts in series from `x`, with what is nested in parallel below them: the size they take.
fn series(d: &mut Drawing, contacts: &[Contact], x: f32, y: f32) -> Vec2 {
    let (mut right, mut height) = (x, ROW);
    let mut next = 0;
    while let Some(c) = contacts.get(next) {
        if let Some(b) = c.counter.as_ref().map(counter_box).or_else(|| c.block.as_deref().map(block_box)) {
            let (on, down) = boxed(d, &b, right + 8., y);
            d.line(&[pos2(right, y), pos2(right + 8., y)]);
            right = on;
            height = height.max(down + 50.);
            next += 1;
            continue;
        }
        contact(d, c, right, y);
        if c.parallel.is_empty() {
            right += CONTACT;
            next += 1;
            continue;
        }
        // The contact and those its parallel branches also go round.
        let end = (next + 1 + c.bridges).min(contacts.len());
        let inside = series(d, &contacts[next + 1..end], right + CONTACT, y);
        let mut below = inside.y.max(ROW);
        let mut width = CONTACT + if end > next + 1 { inside.x } else { 0. };
        let mut ends = vec![(width, 0.)];
        for branch in &c.parallel {
            let size = series(d, &branch.contacts, right, y + below);
            ends.push((size.x, below));
            width = width.max(size.x);
            below += size.y;
        }
        for &(at, down) in &ends {
            if at < width {
                d.line(&[pos2(right + at, y + down), pos2(right + width, y + down)]);
            }
        }
        let last = ends.last().map_or(0., |e| e.1);
        for side in [right, right + width] {
            d.line(&[pos2(side, y), pos2(side, y + last)]);
        }
        right += width;
        height = height.max(below);
        next = end;
    }
    vec2(right - x, height)
}

/// A comparison, timer, counter or function block on the power line.
#[derive(Default)]
struct Boxed {
    title: String,
    above: String,
    power: (String, String),
    inputs: Vec<(String, String)>,
    outputs: Vec<(String, String)>,
}
/// The box after `x`; where the power goes on, and how far down it reaches.
fn boxed(d: &mut Drawing, b: &Boxed, x: f32, y: f32) -> (f32, f32) {
    let widest = |pins: &[(String, String)]| pins.iter().map(|(_, v)| text_width(v, SMALL).min(200.) + 22.).fold(24., f32::max);
    let left = x + widest(&b.inputs);
    let rows = b.inputs.len().max(b.outputs.len());
    let r = Rect::from_min_max(pos2(left, y - 34.), pos2(left + BOX, y + 16. + rows as f32 * PIN));
    d.line(&[pos2(x, y), pos2(left, y)]);
    d.rect(r, 1.8);
    d.bold(pos2(r.center().x, r.top() + 11.), Anchor::Middle, TEXT, &b.title, BOX - 10.);
    d.text(pos2(r.center().x, r.top() - 9.), Anchor::Middle, TEXT, &b.above, BOX + 30.);
    d.text(pos2(r.left() + 6., y), Anchor::Start, SMALL, &b.power.0, 74.);
    d.text(pos2(r.right() - 6., y), Anchor::End, SMALL, &b.power.1, 74.);
    for (n, (pin, value)) in b.inputs.iter().enumerate() {
        let at = pos2(r.left(), y + (n + 1) as f32 * PIN);
        d.text(at + vec2(6., 0.), Anchor::Start, SMALL, pin, 74.);
        d.line(&[at - vec2(10., 0.), at]);
        d.text(at - vec2(13., 0.), Anchor::End, SMALL, value, 200.);
    }
    for (n, (pin, value)) in b.outputs.iter().enumerate() {
        let at = pos2(r.right(), y + (n + 1) as f32 * PIN);
        d.text(at - vec2(6., 0.), Anchor::End, SMALL, pin, 74.);
        d.line(&[at, at + vec2(10., 0.)]);
        d.text(at + vec2(13., 0.), Anchor::Start, SMALL, value, 200.);
    }
    let on = r.right() + widest(&b.outputs);
    d.line(&[pos2(r.right(), y), pos2(on, y)]);
    // A cut between two sheets goes beside the box and what is written on its pins.
    d.whole.push(Rect::from_min_max(pos2(x + 6., r.top()), pos2(on - 6., r.bottom())));
    (on, r.bottom() - y)
}
/// The pins that have a value.
fn given(pins: &[(&str, &str)]) -> Vec<(String, String)> {
    pins.iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(p, v)| (p.to_string(), v.trim().to_owned()))
        .collect()
}
fn counter_box(c: &crate::ladder::Counter) -> Boxed {
    let preset = c.preset.to_string();
    let (title, power, inputs) = match c.kind {
        CounterKind::Ctu => ("CTU", "CU", given(&[("R", &c.control), ("PV", &preset)])),
        CounterKind::Ctd => ("CTD", "CD", given(&[("LD", &c.control), ("PV", &preset)])),
        CounterKind::Ctud => (
            "CTUD",
            "CU",
            given(&[("CD", &c.down), ("R", &c.control), ("LD", &c.load), ("PV", &preset)]),
        ),
    };
    Boxed {
        title: title.into(),
        power: (power.into(), c.output().into()),
        inputs,
        outputs: given(&[("CV", &c.value)]),
        ..Default::default()
    }
}
fn block_box(b: &crate::ladder_blocks::LdBlock) -> Boxed {
    let pins = |map: &std::collections::BTreeMap<String, String>| {
        map.iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|(p, v)| (p.clone(), v.trim().to_owned()))
            .collect()
    };
    Boxed {
        title: b.type_name.trim().into(),
        above: b.instance.trim().into(),
        power: (b.power_in_label().into(), b.power_out_label().into()),
        inputs: pins(&b.inputs),
        outputs: pins(&b.outputs),
    }
}
fn boxes(rung: &Rung) -> Vec<Boxed> {
    let mut all = Vec::new();
    if let Some(c) = &rung.comparison {
        all.push(Boxed {
            title: c.operator.symbol().into(),
            inputs: given(&[("IN1", &c.left), ("IN2", &c.right)]),
            ..Default::default()
        });
    }
    all.extend(rung.counter.as_ref().map(counter_box));
    if let Some(t) = &rung.timer {
        let title = match t.kind {
            TimerKind::Ton => "TON",
            TimerKind::Tof => "TOF",
            TimerKind::Tp => "TP",
        };
        let preset = format!("T#{}ms", t.preset_ms);
        all.push(Boxed {
            title: title.into(),
            power: ("IN".into(), "Q".into()),
            inputs: given(&[("PT", &preset)]),
            outputs: given(&[("ET", &t.elapsed)]),
            ..Default::default()
        });
    }
    all.extend(rung.boxes().map(block_box));
    all
}
fn ladder(rung: &Rung) -> Drawing {
    let mut d = Drawing::default();
    let top = 60.;
    let mut rows = Vec::new();
    let (mut y, mut merge) = (top, 20f32);
    for branch in &rung.branches {
        let size = series(&mut d, &branch.contacts, 20., y);
        d.line(&[pos2(0., y), pos2(20., y)]);
        rows.push((y, 20. + size.x));
        merge = merge.max(20. + size.x);
        y += size.y;
    }
    for &(at, right) in rows.iter().filter(|r| r.1 < merge) {
        d.line(&[pos2(right, at), pos2(merge, at)]);
    }
    if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
        if rows.len() > 1 {
            d.line(&[pos2(merge, first.0), pos2(merge, last.0)]);
        }
    }
    let mut lowest = y - ROW + 24.;
    let mut x = merge;
    for b in boxes(rung) {
        let (on, down) = boxed(&mut d, &b, x, top);
        x = on;
        lowest = lowest.max(top + down + 8.);
    }
    let coils: Vec<_> = rung.all_coils().collect();
    let widest = coils.iter().map(|(name, _)| text_width(name, TEXT)).fold(80., f32::max).min(260.);
    let (middle, right) = (x + 24. + widest / 2., x + 48. + widest);
    for (n, (name, coil)) in coils.iter().enumerate() {
        let y = top + n as f32 * ROW;
        d.line(&[pos2(x, y), pos2(middle - 14., y)]);
        // A coil is two arcs with its mark between them; a jump and a return are words.
        use crate::ladder::Coil;
        match coil {
            Coil::Jump | Coil::Return => {
                d.bold(pos2(middle, y), Anchor::Middle, TEXT, coil.mark(), 28.);
            }
            _ => {
                for side in [-1f32, 1.] {
                    let arc: Vec<Pos2> = ARC
                        .iter()
                        .map(|&(across, down)| pos2(middle + side * 14. * across, y + 14. * down))
                        .collect();
                    d.heavy(&arc, 2.);
                }
                d.text(pos2(middle, y), Anchor::Middle, SMALL, coil.mark(), 20.);
                d.line(&[pos2(middle + 14., y), pos2(right, y)]);
            }
        }
        d.text(pos2(middle, y - 24.), Anchor::Middle, TEXT, name, widest + 10.);
        d.whole.push(Rect::from_center_size(pos2(middle, y), Vec2::splat(30.)));
        lowest = lowest.max(y + 24.);
    }
    if coils.len() > 1 {
        d.line(&[pos2(x, top), pos2(x, top + (coils.len() - 1) as f32 * ROW)]);
    }
    for rail in [0., right] {
        d.heavy(&[pos2(rail, top - 40.), pos2(rail, lowest)], 3.);
    }
    d
}

// SFC

/// How much wider the columns are than on screen, so the actions and conditions have room.
const WIDER: std::ops::RangeInclusive<f32> = 1.55..=2.5;

/// An action as the page writes it: the whole of its code, where the editor shows the first line.
fn action_label(action: &crate::sfc::Action) -> String {
    match &action.target {
        crate::sfc::Target::Code(code) => {
            let time = if action.qualifier.timed() {
                format!(" T#{}ms", action.time_ms)
            } else {
                String::new()
            };
            format!("{}{time} {{ {} }}", action.qualifier.label(), one_line(code))
        }
        _ => one_line(&crate::sfc_ui::action_text(action)),
    }
}

fn sfc(chart: &Chart) -> Drawing {
    let mut d = Drawing::default();
    let (mut boxes, _) = crate::sfc_ui::step_boxes(chart);
    let widest = chart
        .steps
        .iter()
        .flat_map(|s| &s.actions)
        .map(|a| text_width(&action_label(a), SMALL))
        .fold(0., f32::max);
    let wider = ((widest + 120.) / 280.).clamp(*WIDER.start(), *WIDER.end());
    for r in boxes.values_mut() {
        let left = r.left();
        *r = r.translate(vec2(left * (wider - 1.), 0.));
    }
    let column = 280. * wider;
    for route in crate::sfc_ui::chart_routes(chart, &boxes) {
        let Some(t) = chart.transitions.iter().find(|t| t.id == route.id) else {
            continue;
        };
        let lines = crate::sfc_ui::route_lines(chart, &route);
        for line in &lines.lines {
            if line[0] != line[1] {
                d.line(line);
            }
        }
        d.items.extend(lines.arrows.iter().map(|a| Item::Filled(a.to_vec())));
        if let Some((at, text)) = lines.jump {
            d.text(at, Anchor::Start, SMALL, &text, column - 60.);
        }
        d.heavy(&[route.bar - vec2(20., 0.), route.bar + vec2(20., 0.)], 4.);
        d.whole.push(Rect::from_center_size(route.bar, vec2(40., 40.)));
        d.text(route.bar + vec2(26., 0.), Anchor::Start, TEXT, &t.condition, column - 70.);
        if let Some(branch) = route.branch {
            d.text(route.bar - vec2(24., 0.), Anchor::End, SMALL, &format!("{}.", branch + 1), 30.);
        }
    }
    for step in &chart.steps {
        let Some(&r) = boxes.get(&step.id) else { continue };
        d.rect(r, 2.);
        if step.initial {
            d.items.push(Item::Rect {
                rect: r.shrink(4.),
                width: 1.2,
            });
        }
        if step.body.is_some() {
            for y in [r.top() + 5., r.bottom() - 5.] {
                d.line(&[pos2(r.left(), y), pos2(r.right(), y)]);
            }
        }
        d.bold(r.center(), Anchor::Middle, TEXT, &step.name, r.width() - 14.);
        // The actions may go on to the line through the next steps beside them.
        let beside = boxes
            .values()
            .filter(|b| b.left() > r.right())
            .map(|b| b.center().x)
            .fold(r.right() + 700., f32::min);
        let free = beside - r.right() - 40.;
        for (k, action) in step.actions.iter().enumerate() {
            let y = r.center().y + k as f32 * 16.;
            let left = r.right() + 10.;
            let label = action_label(action);
            let width = text_width(&label, SMALL).min(free) + 12.;
            if y < r.bottom() {
                d.line(&[pos2(r.right(), y), pos2(left, y)]);
            }
            d.rect(Rect::from_min_size(pos2(left, y - 8.), vec2(width, 16.)), 1.);
            d.text(pos2(left + 6., y), Anchor::Start, SMALL, &label, free);
        }
    }
    d
}

// Pages

/// What a page says about its diagram.
#[derive(Clone, Debug, Default)]
struct Heading {
    title: String,
    note: String,
    /// The network is switched off: drawn in grey.
    disabled: bool,
}

/// The sheets of an FBD network: `program · Network 2: name`.
pub fn fbd_pages(program: &str, number: usize, network: &Network, paper: Paper) -> Vec<String> {
    let heading = network_heading(program, number, &network.name, &network.label, &network.comment, network.enabled);
    pages(vec![(heading, fbd(network))], paper)
}
pub fn ladder_pages(program: &str, number: usize, rung: &Rung, paper: Paper) -> Vec<String> {
    let heading = network_heading(program, number, &rung.name, &rung.label, &rung.comment, rung.enabled);
    pages(vec![(heading, ladder(rung))], paper)
}
/// A chart, then the chart of each of its macro steps.
pub fn sfc_pages(program: &str, chart: &Chart, paper: Paper) -> Vec<String> {
    fn level(program: &str, path: &str, chart: &Chart, out: &mut Vec<(Heading, Drawing)>) {
        let title = if path.is_empty() {
            program.to_owned()
        } else {
            format!("{program} · Macro step {path}")
        };
        let note = if chart.reset.trim().is_empty() {
            String::new()
        } else {
            format!("Reset: {}", one_line(&chart.reset))
        };
        out.push((
            Heading {
                title,
                note,
                disabled: false,
            },
            sfc(chart),
        ));
        for step in &chart.steps {
            if let Some(body) = &step.body {
                let path = if path.is_empty() {
                    step.name.clone()
                } else {
                    format!("{path} / {}", step.name)
                };
                level(program, &path, body, out);
            }
        }
    }
    let mut all = Vec::new();
    level(program, "", chart, &mut all);
    pages(all, paper)
}
/// The title of a network, on its page and in the index.
pub fn network_title(program: &str, number: usize, name: &str) -> String {
    let own = one_line(name);
    let plain = format!("Network {number}");
    if own.is_empty() || own == plain {
        format!("{program} · {plain}")
    } else {
        format!("{program} · {plain}: {own}")
    }
}
fn network_heading(program: &str, number: usize, name: &str, label: &str, comment: &str, enabled: bool) -> Heading {
    let mut title = network_title(program, number, name);
    if !label.trim().is_empty() {
        title.push_str(&format!(" · label {}", label.trim()));
    }
    if !enabled {
        title.push_str(" · disabled");
    }
    Heading {
        title,
        note: one_line(comment),
        disabled: !enabled,
    }
}

/// Where to cut `low..high` so no part is longer than `room`: between the things in `whole`
/// when there is such a place in the last part of the sheet.
fn cuts(low: f32, high: f32, room: f32, whole: &[(f32, f32)]) -> Vec<f32> {
    let mut at = vec![low];
    let mut start = low;
    while high - start > room && at.len() < 40 {
        let limit = start + room;
        let free = |c: f32| whole.iter().all(|&(a, b)| c <= a || c >= b);
        let cut = std::iter::once(limit)
            .chain(whole.iter().map(|w| w.0 - 3.))
            .filter(|&c| c <= limit && c > start + room * 0.35 && free(c))
            .fold(f32::MIN, f32::max);
        start = if cut > start { cut } else { limit };
        at.push(start);
    }
    at.push(high.max(start));
    at
}

struct Sheet<'a> {
    heading: &'a Heading,
    drawing: &'a Drawing,
    scale: f32,
    /// The part of the drawing on this sheet.
    part: Rect,
    /// The neighbouring sheets by number: left, right, above, below.
    beside: [Option<usize>; 4],
}
fn pages(drawings: Vec<(Heading, Drawing)>, paper: Paper) -> Vec<String> {
    let [width, height] = paper.size();
    let room = vec2(width - 2. * MARGIN, height - 2. * MARGIN - HEADING);
    let mut sheets: Vec<Sheet> = Vec::new();
    for (heading, drawing) in &drawings {
        let bounds = drawing.bounds();
        let fits = (room.x / bounds.width()).min(room.y / bounds.height()).min(LARGEST);
        if fits >= SMALLEST {
            sheets.push(Sheet {
                heading,
                drawing,
                scale: fits,
                part: bounds,
                beside: [None; 4],
            });
            continue;
        }
        let part = (room - Vec2::splat(2. * EDGE)) / ON_SHEETS;
        let along = |f: fn(&Rect) -> (f32, f32)| drawing.whole.iter().map(f).collect::<Vec<_>>();
        let columns = cuts(bounds.left(), bounds.right(), part.x, &along(|r| (r.left(), r.right())));
        let rows = cuts(bounds.top(), bounds.bottom(), part.y, &along(|r| (r.top(), r.bottom())));
        // Parts with nothing in them get no sheet.
        let mut number = sheets.len();
        let mut numbered = std::collections::BTreeMap::new();
        for r in 0..rows.len() - 1 {
            for c in 0..columns.len() - 1 {
                let area = Rect::from_min_max(pos2(columns[c], rows[r]), pos2(columns[c + 1], rows[r + 1]));
                if drawing.items.iter().any(|item| !primitives(item, area).is_empty()) {
                    number += 1;
                    numbered.insert((r, c), (number, area));
                }
            }
        }
        for (&(r, c), &(_, area)) in &numbered {
            let at = |r: Option<usize>, c: Option<usize>| numbered.get(&(r?, c?)).map(|s| s.0);
            let beside = [
                at(Some(r), c.checked_sub(1)),
                at(Some(r), Some(c + 1)),
                at(r.checked_sub(1), Some(c)),
                at(Some(r + 1), Some(c)),
            ];
            sheets.push(Sheet {
                heading,
                drawing,
                scale: ON_SHEETS,
                part: area,
                beside,
            });
        }
    }
    let count = sheets.len();
    sheets
        .iter()
        .enumerate()
        .map(|(n, sheet)| page(sheet, n + 1, count, paper))
        .collect()
}

/// The part of the segment inside `area`.
fn clipped(a: Pos2, b: Pos2, area: Rect) -> Option<[Pos2; 2]> {
    let (mut from, mut to) = (0f32, 1f32);
    let way = b - a;
    for (start, step, low, high) in [(a.x, way.x, area.left(), area.right()), (a.y, way.y, area.top(), area.bottom())] {
        if step.abs() < 1e-6 {
            // On the border it belongs to the sheet before.
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let (mut near, mut far) = ((low - start) / step, (high - start) / step);
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        from = from.max(near);
        to = to.min(far);
    }
    (to - from > 1e-5).then(|| [a + way * from, a + way * to])
}
/// What a sheet shows of an item: the item itself, its lines cut at the edge, or nothing.
fn primitives(item: &Item, part: Rect) -> Vec<Item> {
    let within = area(item);
    if part.contains_rect(within) {
        return vec![item.clone()];
    }
    if !part.intersects(within) {
        return Vec::new();
    }
    let cut = |points: &[Pos2], width: f32, dashed: bool| {
        points
            .windows(2)
            .filter_map(|w| clipped(w[0], w[1], part))
            .map(|line| Item::Line {
                points: line.to_vec(),
                width,
                dashed,
            })
            .collect()
    };
    match item {
        Item::Line { points, width, dashed } => cut(points, *width, *dashed),
        Item::Rect { rect: r, width } => cut(
            &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
            *width,
            false,
        ),
        _ if within.center().x < part.right() && within.center().y < part.bottom() && part.contains(within.center()) => vec![item.clone()],
        _ => Vec::new(),
    }
}
/// Where lines leave the sheet: left, right, above and below, each place once.
fn crossings(drawing: &Drawing, part: Rect) -> [Vec<f32>; 4] {
    let mut out: [Vec<f32>; 4] = Default::default();
    for item in &drawing.items {
        let Item::Line { points, .. } = item else { continue };
        for w in points.windows(2) {
            let (a, b) = (w[0], w[1]);
            for (side, edge) in [(0, part.left()), (1, part.right())] {
                if (a.x - edge) * (b.x - edge) < 0. && part.y_range().contains(a.y) {
                    out[side].push(a.y);
                }
            }
            for (side, edge) in [(2, part.top()), (3, part.bottom())] {
                if (a.y - edge) * (b.y - edge) < 0. && part.x_range().contains(a.x) {
                    out[side].push(a.x);
                }
            }
        }
    }
    for places in &mut out {
        places.sort_by(f32::total_cmp);
        places.dedup_by(|a, b| (*a - *b).abs() < 10.);
    }
    out
}

fn n(value: f32) -> String {
    // Hundredths of a millimetre; never «-0».
    let rounded = (value * 100.).round() / 100.;
    format!("{}", if rounded == 0. { 0. } else { rounded })
}
fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}
fn write_text(svg: &mut String, at: Pos2, anchor: Anchor, size: f32, bold: bool, text: &str, full: Option<&str>) {
    let anchor = match anchor {
        Anchor::Start => "",
        Anchor::Middle => " text-anchor=\"middle\"",
        Anchor::End => " text-anchor=\"end\"",
    };
    let words = format!(
        "<text x=\"{}\" y=\"{}\" font-size=\"{}\"{anchor}{}>{}</text>",
        n(at.x),
        n(at.y + size * 0.36),
        n(size),
        if bold { " font-weight=\"bold\"" } else { "" },
        escape(text)
    );
    match full {
        Some(full) => svg.push_str(&format!("<g><title>{}</title>{words}</g>\n", escape(full))),
        None => svg.push_str(&format!("{words}\n")),
    }
}
fn page(sheet: &Sheet, number: usize, count: usize, paper: Paper) -> String {
    let [width, height] = paper.size();
    let ink = if sheet.heading.disabled { "#808080" } else { "#000000" };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}mm\" height=\"{1}mm\" viewBox=\"0 0 {0} {1}\">\n<title>{2}</title>\n<rect x=\"0\" y=\"0\" width=\"{0}\" height=\"{1}\" fill=\"#ffffff\"/>\n",
        n(width),
        n(height),
        escape(&sheet.heading.title)
    );
    let wide = width - 2. * MARGIN;
    svg.push_str("<g font-family=\"Arial, Helvetica, sans-serif\" fill=\"#000000\">\n");
    let title = fitted(&sheet.heading.title, 4.5, wide - 40.);
    let full = (title != sheet.heading.title).then_some(sheet.heading.title.as_str());
    write_text(&mut svg, pos2(MARGIN, MARGIN + 2.5), Anchor::Start, 4.5, true, &title, full);
    if count > 1 {
        write_text(
            &mut svg,
            pos2(width - MARGIN, MARGIN + 2.5),
            Anchor::End,
            3.5,
            false,
            &format!("Sheet {number} of {count}"),
            None,
        );
    }
    if !sheet.heading.note.is_empty() {
        let note = fitted(&sheet.heading.note, 3.2, wide);
        let full = (note != sheet.heading.note).then_some(sheet.heading.note.as_str());
        write_text(&mut svg, pos2(MARGIN, MARGIN + 8.5), Anchor::Start, 3.2, false, &note, full);
    }
    svg.push_str("</g>\n");

    let split = sheet.beside.iter().any(Option::is_some);
    let edge = if split { EDGE } else { 0. };
    let corner = pos2(MARGIN + edge, MARGIN + HEADING + edge);
    let put = |p: Pos2| corner + (p - sheet.part.min) * sheet.scale;
    let points = |points: &[Pos2]| {
        points
            .iter()
            .map(|&p| put(p))
            .map(|p| format!("{},{}", n(p.x), n(p.y)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    svg.push_str(&format!("<g font-family=\"Arial, Helvetica, sans-serif\" fill=\"{ink}\" stroke=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n"));
    for item in sheet.drawing.items.iter().flat_map(|item| primitives(item, sheet.part)) {
        match &item {
            Item::Line {
                points: line,
                width,
                dashed,
            } => svg.push_str(&format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\"{}/>\n",
                points(line),
                n(width * sheet.scale),
                if *dashed { " stroke-dasharray=\"1.6 1.1\"" } else { "" }
            )),
            Item::Rect { rect, width } => {
                let at = put(rect.min);
                svg.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#ffffff\" stroke=\"{ink}\" stroke-width=\"{}\"/>\n",
                    n(at.x),
                    n(at.y),
                    n(rect.width() * sheet.scale),
                    n(rect.height() * sheet.scale),
                    n(width * sheet.scale)
                ));
            }
            Item::Circle { center, radius, filled } => {
                let at = put(*center);
                let inside = if *filled { ink } else { "#ffffff" };
                svg.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{inside}\" stroke=\"{ink}\" stroke-width=\"{}\"/>\n",
                    n(at.x),
                    n(at.y),
                    n(radius * sheet.scale),
                    n(1.4 * sheet.scale)
                ));
            }
            Item::Filled(line) => svg.push_str(&format!("<polygon points=\"{}\"/>\n", points(line))),
            Item::Text {
                at,
                anchor,
                size,
                bold,
                text,
                full,
            } => write_text(&mut svg, put(*at), *anchor, size * sheet.scale, *bold, text, full.as_deref()),
        }
    }
    let [left, right, above, below] = crossings(sheet.drawing, sheet.part);
    let far = put(sheet.part.max);
    let mut on = |side: usize, at: Pos2, anchor: Anchor, arrow: &str| {
        if let Some(number) = sheet.beside[side] {
            // Left and above come before, right and below after.
            let text = if matches!(side, 0 | 2) {
                format!("{number}{arrow}")
            } else {
                format!("{arrow}{number}")
            };
            write_text(&mut svg, at, anchor, 2.6, false, &text, None);
        }
    };
    let across = |y: f32| put(pos2(sheet.part.left(), y)).y;
    let down = |x: f32| put(pos2(x, sheet.part.top())).x;
    left.iter().for_each(|&y| on(0, pos2(corner.x - 1., across(y)), Anchor::End, " →"));
    right.iter().for_each(|&y| on(1, pos2(far.x + 1., across(y)), Anchor::Start, "→ "));
    above
        .iter()
        .for_each(|&x| on(2, pos2(down(x), corner.y - 2.5), Anchor::Middle, " ↓"));
    below.iter().for_each(|&x| on(3, pos2(down(x), far.y + 2.5), Anchor::Middle, "↓ "));
    svg.push_str("</g>\n</svg>\n");
    svg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_the_same_every_time_and_says_what_it_shows() {
        let mut network = crate::networks::Document::demo().networks.remove(0);
        network.name = "<Pump> & æøå".into();
        network.graph.wires[0].inverted = true;
        network.graph.wires[0].feedback = true;
        let one = fbd_pages("Main", 1, &network, Paper::A3);
        assert_eq!(one, fbd_pages("Main", 1, &network, Paper::A3));
        assert_eq!(one.len(), 1);
        let svg = &one[0];
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"420mm\" height=\"297mm\" viewBox=\"0 0 420 297\">"));
        assert!(svg.contains("Main · Network 1: &lt;Pump&gt; &amp; æøå"));
        assert!(svg.contains("previous scan") && svg.contains("stroke-dasharray"));
        for outside in ["<script", "href", "style=", "<image", "NaN", "inf"] {
            assert!(!svg.contains(outside), "{outside}");
        }
        network.enabled = false;
        assert!(fbd_pages("Main", 1, &network, Paper::A4)[0].contains("disabled"));
    }

    #[test]
    fn a_wide_network_is_cut_between_its_blocks_and_the_sheets_refer_to_each_other() {
        let mut network = crate::networks::Document::demo().networks.remove(0);
        let mut first = network.graph.blocks[0].clone();
        first.kind = BlockKind::Not;
        network.graph.blocks = (0..20u64)
            .map(|k| Block {
                id: k + 1,
                x: k as f32 * 260.,
                y: 0.,
                name: format!("B{k}"),
                ..first.clone()
            })
            .collect();
        network.graph.wires = (1..20u64)
            .map(|k| crate::fbd::Wire {
                from: k,
                from_pin: 0,
                to: k + 1,
                pin: 0,
                feedback: false,
                inverted: false,
            })
            .collect();
        let sheets = fbd_pages("Main", 1, &network, Paper::A3);
        assert!(sheets.len() > 2 && sheets.len() < 6, "{}", sheets.len());
        assert!(sheets[0].contains(&format!("Sheet 1 of {}", sheets.len())));
        assert!(sheets[0].contains("→ 2") && sheets[1].contains("1 →") && sheets[1].contains("→ 3"));
        // Each block stands whole on exactly one sheet.
        let whole: usize = sheets.iter().map(|s| s.matches("width=\"37.8\"").count()).sum();
        assert_eq!(whole, 20);
        for k in 0..20 {
            assert_eq!(sheets.iter().filter(|s| s.contains(&format!(">B{k}</text>"))).count(), 1);
        }
    }

    #[test]
    fn a_ladder_network_shows_its_nested_branches_boxes_and_coils() {
        let mut held = Contact::on("Start", false);
        held.parallel = vec![crate::ladder::Branch {
            contacts: vec![Contact::on("Running", false), Contact::on("Hold", true)],
        }];
        let rung = Rung {
            branches: vec![crate::ladder::Branch {
                contacts: vec![held, Contact::on("Stop", true)],
            }],
            block: Some(crate::ladder_blocks::LdBlock {
                type_name: "FB_Pump".into(),
                instance: "Pump1".into(),
                inputs: [("Speed".to_owned(), "42.5".to_owned())].into(),
                outputs: [("Flow".to_owned(), "PumpFlow".to_owned())].into(),
                ..Default::default()
            }),
            output: "Running".into(),
            coils: vec![crate::ladder::ParallelCoil {
                output: "Lamp".into(),
                coil: crate::ladder::Coil::Set,
            }],
            ..Rung::default()
        };
        let sheets = ladder_pages("Pumps", 3, &rung, Paper::A3);
        assert_eq!(sheets.len(), 1);
        for text in [
            "Start", "Hold", "Stop", "FB_Pump", "Pump1", "Speed", "42.5", "Flow", "PumpFlow", "ENO", "Lamp", ">S<",
        ] {
            assert!(sheets[0].contains(text), "{text}");
        }
        assert_eq!(sheets[0].matches(">Running</text>").count(), 2);
    }

    #[test]
    fn a_chart_with_macro_steps_gives_a_sheet_for_each_chart() {
        let chart = crate::sfc::tests::with_macro();
        let sheets = sfc_pages("Batch", &chart, Paper::A3);
        assert_eq!(sheets.len(), 2);
        assert!(sheets[1].contains("Batch · Macro step "));
        assert!(sheets[1].contains("Sheet 2 of 2"));
    }

    #[test]
    fn wires_of_different_outputs_keep_apart_and_values_have_room() {
        let text = include_str!("../../../templates/12-ventilation/Ventilation.procerion");
        let project: toml::Value = toml::from_str(text).unwrap();
        let documents = project["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| o["language"].as_str() == Some("Fbd"));
        let mut networks = 0;
        for object in documents {
            let document: crate::networks::Document = object["fbd"].clone().try_into().unwrap();
            for network in &document.networks {
                networks += 1;
                let d = fbd(network);
                // No wire lies along a wire of another output, or runs under a block.
                let graph = &network.graph;
                let mut lines = Vec::new();
                for item in &d.items {
                    if let Item::Line {
                        points,
                        dashed: false,
                        width,
                    } = item
                    {
                        if points.len() > 2 && *width == 1.4 {
                            lines.push(points.clone());
                        }
                    }
                }
                assert_eq!(lines.len(), graph.wires.iter().filter(|w| !w.feedback).count());
                for (k, a) in lines.iter().enumerate() {
                    for b in lines.iter().skip(k + 1).filter(|b| b[0] != a[0]) {
                        for (p, q) in a.windows(2).flat_map(|p| b.windows(2).map(move |q| (p, q))) {
                            let (p, q) = (Rect::from_two_pos(p[0], p[1]), Rect::from_two_pos(q[0], q[1]));
                            let common = p.intersect(q);
                            let along = common.width().max(common.height()) > 1. && common.width() >= 0. && common.height() >= 0.;
                            assert!(!along, "{}: {p:?} {q:?}", network.name);
                        }
                    }
                }
                let blocks: Vec<Rect> = d
                    .items
                    .iter()
                    .filter_map(|i| {
                        if let Item::Rect { rect, .. } = i {
                            Some(rect.shrink(1.))
                        } else {
                            None
                        }
                    })
                    .collect();
                for item in &d.items {
                    if let Item::Text {
                        at,
                        anchor: Anchor::End,
                        size,
                        text,
                        ..
                    } = item
                    {
                        let area = text_area(*at, Anchor::End, *size, text);
                        let crossed = blocks.iter().filter(|b| b.intersects(area) && !b.contains_rect(area)).count();
                        assert_eq!(crossed, 0, "{}: {text}", network.name);
                    }
                }
            }
        }
        assert!(networks > 5);
    }

    /// The pages of the templates' diagrams, to look at.
    #[test]
    #[ignore = "writes to PROCERION_UI_PREVIEW"]
    fn write_pages_of_the_templates() {
        let Some(folder) = crate::ui_preview::folder() else { return };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        // A Ladder network with a bit of everything.
        let mut held = Contact::on("StartButton", false);
        held.bridges = 1;
        held.parallel = vec![
            crate::ladder::Branch {
                contacts: vec![
                    Contact::on("Running", false),
                    Contact::on("Hold", true),
                    Contact::on("Remote", false),
                ],
            },
            crate::ladder::Branch {
                contacts: vec![Contact::on("Test", false)],
            },
        ];
        let mut pulse = Contact::on("Reset", false);
        pulse.edge = Edge::Rising;
        let block = |t: &str, i: &str| crate::ladder_blocks::LdBlock {
            type_name: t.into(),
            instance: i.into(),
            inputs: [
                ("Speed".to_owned(), "SpeedSetpoint".to_owned()),
                ("Ramp".to_owned(), "T#5s".to_owned()),
            ]
            .into(),
            outputs: [("Flow".to_owned(), "PumpFlow".to_owned())].into(),
            ..Default::default()
        };
        let mut rung = Rung {
            name: "Circulation pump".into(),
            comment: "Started from the panel or remotely; stops on low level.".into(),
            branches: vec![
                crate::ladder::Branch {
                    contacts: vec![held, Contact::on("Enabled", false), Contact::on("LowLevel", true)],
                },
                crate::ladder::Branch { contacts: vec![pulse] },
            ],
            timer: Some(crate::ladder::Timer {
                kind: TimerKind::Ton,
                preset_ms: 2000,
                elapsed: "StartDelay".into(),
            }),
            output: "PumpOn".into(),
            coils: vec![crate::ladder::ParallelCoil {
                output: "PumpLamp".into(),
                coil: crate::ladder::Coil::Set,
            }],
            ..Rung::default()
        };
        std::fs::write(folder.join("page-ladder-1.svg"), &ladder_pages("Pumps", 3, &rung, Paper::A3)[0]).unwrap();
        rung.timer = None;
        rung.block = Some(block("FB_Pump", "Pump1"));
        rung.more_blocks = vec![block("FB_Pump", "Pump2"), block("FB_Watch", "")];
        for (k, page) in ladder_pages("Pumps", 4, &rung, Paper::A4).iter().enumerate() {
            std::fs::write(folder.join(format!("page-ladder-wide-{}.svg", k + 1)), page).unwrap();
        }
        for (name, file) in [
            ("ventilation", "12-ventilation/Ventilation.procerion"),
            ("brewing", "13-brewing-sfc/BrewingSfc.procerion"),
        ] {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else {
                eprintln!("no {file}");
                continue;
            };
            let project: toml::Value = toml::from_str(&text).unwrap();
            for object in project["objects"].as_array().unwrap() {
                let title = object["name"].as_str().unwrap();
                let pages: Vec<String> = match object["language"].as_str().unwrap() {
                    "Fbd" | "fbd" | "FBD" => {
                        let doc: crate::networks::Document = object["fbd"].clone().try_into().unwrap();
                        doc.networks
                            .iter()
                            .enumerate()
                            .flat_map(|(k, n)| fbd_pages(title, k + 1, n, Paper::A3))
                            .collect()
                    }
                    "Sfc" | "sfc" | "SFC" => sfc_pages(title, &object["sfc"].clone().try_into().unwrap(), Paper::A3),
                    _ => continue,
                };
                for (k, page) in pages.iter().enumerate() {
                    std::fs::write(folder.join(format!("page-{name}-{}.svg", k + 1)), page).unwrap();
                }
            }
        }
    }
}
