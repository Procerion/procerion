//! Device drawings for the device view: the part of SVG the device catalog accepts, turned
//! into triangles, lines and text that Studio paints itself.
//!
//! Elements: `svg` (the root, with `viewBox`), `g`, `defs`, `use` (an `#id` in the same
//! file), `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (M L H V C S Q T Z,
//! absolute and relative; no arcs), `text` (plain text), `linearGradient` with `stop`,
//! `title`, `desc` and `metadata`. Presentation, as attributes or in `style`: `fill` and
//! `stroke` (`#rgb`, `#rrggbb`, `black`, `white`, `none` or `url(#gradient)`), `stroke-width`,
//! `font-size`, `font-weight`, `text-anchor`, and `transform` (matrix, translate, scale,
//! rotate, skewX, skewY). Other attributes are ignored, and so is text outside `text`, as in
//! a browser; any other element, or a value that does not read, rejects the drawing. Nothing
//! is fetched or executed.
//!
//! A root `width` in millimetres (`width="14.8mm"`) marks a drawing at real size. If its view
//! box starts left of 0, x from 0 is the housing, and what lies left of 0 (latches) reaches
//! over the module before it in the rack.
use std::collections::HashMap;

pub type Point = [f32; 2];
pub type Rgb = [u8; 3];

const MAX_ELEMENTS: usize = 4000;
const MAX_USE_DEPTH: usize = 8;
const MAX_SHAPES: usize = 5000;
const MAX_VERTICES: usize = 100_000;
const MAX_POINTS: usize = 2000;
const MAX_TEXT: usize = 64;
const CURVE_STEPS: usize = 8;
const CIRCLE_STEPS: usize = 32;
const CORNER_STEPS: usize = 6;

/// Where a text's x is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// One painted part of a drawing, in the view box's units.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Filled triangles; every vertex has its own colour, so gradients come out right.
    Fill {
        vertices: Vec<(Point, Rgb)>,
        triangles: Vec<[u32; 3]>,
    },
    Line {
        points: Vec<Point>,
        closed: bool,
        colour: Rgb,
        width: f32,
    },
    /// `at` is the start, middle or end of the baseline.
    Text {
        at: Point,
        size: f32,
        colour: Rgb,
        anchor: Anchor,
        bold: bool,
        text: String,
    },
}

/// A device drawing: its view box and what to paint, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The root `width` is in millimetres: the drawing is at real size.
    pub millimetres: bool,
    pub shapes: Vec<Shape>,
}

impl Drawing {
    /// The housing in x: from 0 when the view box starts left of it, else the whole view box.
    pub fn body(&self) -> (f32, f32) {
        let end = self.x + self.width;
        if self.x < 0.0 && end > 0.0 {
            (0.0, end)
        } else {
            (self.x, end)
        }
    }
}

struct Node {
    name: String,
    attributes: HashMap<String, String>,
    children: Vec<usize>,
    text: String,
}

const ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "defs",
    "use",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "path",
    "text",
    "linearGradient",
    "stop",
    "title",
    "desc",
    "metadata",
];

fn tree(text: &str) -> Option<Vec<Node>> {
    use quick_xml::events::{BytesStart, Event};
    let mut reader = quick_xml::Reader::from_str(text);
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let node = |e: &BytesStart, reader: &quick_xml::Reader<&[u8]>| -> Option<Node> {
        let name = std::str::from_utf8(e.name().as_ref()).ok()?.to_owned();
        if !ELEMENTS.contains(&name.as_str()) {
            return None;
        }
        let mut attributes = HashMap::new();
        for attribute in e.attributes() {
            let attribute = attribute.ok()?;
            let key = std::str::from_utf8(attribute.key.as_ref()).ok()?.to_owned();
            let value = attribute
                .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
                .ok()?
                .into_owned();
            attributes.insert(key, value);
        }
        Some(Node {
            name,
            attributes,
            children: Vec::new(),
            text: String::new(),
        })
    };
    let mut finished = false;
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let new = node(e, &reader)?;
                // One root, and it is the only `svg`.
                if finished || (stack.is_empty() != (new.name == "svg")) {
                    return None;
                }
                let index = nodes.len();
                nodes.push(new);
                if let Some(&parent) = stack.last() {
                    nodes[parent].children.push(index);
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(index);
                } else if stack.is_empty() {
                    finished = true;
                }
                if nodes.len() > MAX_ELEMENTS {
                    return None;
                }
            }
            Event::End(_) => {
                stack.pop()?;
                finished = stack.is_empty();
            }
            Event::Text(t) => {
                if let Some(&top) = stack.last() {
                    if nodes[top].name == "text" {
                        nodes[top]
                            .text
                            .push_str(std::str::from_utf8(t.as_ref()).ok()?);
                    }
                }
            }
            Event::GeneralRef(r) => {
                if let Some(&top) = stack.last() {
                    if nodes[top].name == "text" {
                        let name = std::str::from_utf8(r.as_ref()).ok()?;
                        let c = match name {
                            "amp" => '&',
                            "lt" => '<',
                            "gt" => '>',
                            "quot" => '"',
                            "apos" => '\'',
                            _ => {
                                let code = name.strip_prefix('#')?;
                                let value = match code.strip_prefix('x') {
                                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                                    None => code.parse().ok()?,
                                };
                                char::from_u32(value)?
                            }
                        };
                        nodes[top].text.push(c);
                    }
                }
            }
            Event::CData(_) | Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::DocType(_) => return None,
            Event::Eof => break,
        }
    }
    (finished && stack.is_empty()).then_some(nodes)
}

/// Reads numbers and command letters in path data, point lists and transforms.
struct Scanner<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    fn skip(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b',')
        {
            self.at += 1;
        }
    }

    fn done(&mut self) -> bool {
        self.skip();
        self.at >= self.bytes.len()
    }

    fn letter(&mut self) -> Option<u8> {
        self.skip();
        let b = *self.bytes.get(self.at)?;
        (b.is_ascii_alphabetic() && b != b'e' && b != b'E').then(|| {
            self.at += 1;
            b
        })
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.at;
        let digits = |s: &mut Self| {
            let from = s.at;
            while s.bytes.get(s.at).is_some_and(u8::is_ascii_digit) {
                s.at += 1;
            }
            s.at > from
        };
        if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let whole = digits(self);
        let mut fraction = false;
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            fraction = digits(self);
        }
        if !whole && !fraction {
            self.at = start;
            return None;
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !digits(self) {
                self.at = mark;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
        finite(text.parse().ok()?)
    }

    fn pair(&mut self) -> Option<Point> {
        Some([self.number()?, self.number()?])
    }

    fn rest(&self) -> &str {
        std::str::from_utf8(&self.bytes[self.at..]).unwrap_or("")
    }
}

fn finite(value: f32) -> Option<f32> {
    (value.is_finite() && value.abs() <= 100_000.0).then_some(value)
}

/// A length: a number, optionally in `px`.
fn length(text: &str) -> Option<f32> {
    let mut scanner = Scanner::new(text.trim());
    let value = scanner.number()?;
    matches!(scanner.rest(), "" | "px").then_some(value)
}

/// A fraction for gradients and stops: `0.5` or `50%`.
fn fraction(text: &str) -> Option<f32> {
    let mut scanner = Scanner::new(text.trim());
    let value = scanner.number()?;
    match scanner.rest() {
        "" => Some(value),
        "%" => Some(value / 100.0),
        _ => None,
    }
}

fn colour(text: &str) -> Option<Option<Rgb>> {
    let text = text.trim();
    match text {
        "none" | "transparent" => return Some(None),
        "black" => return Some(Some([0, 0, 0])),
        "white" => return Some(Some([255, 255, 255])),
        _ => {}
    }
    let hex = text.strip_prefix('#')?;
    let digit = |i: usize| u8::from_str_radix(hex.get(i..i + 1)?, 16).ok();
    match hex.len() {
        3 => Some(Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17])),
        6 => {
            let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
            Some(Some([byte(0)?, byte(2)?, byte(4)?]))
        }
        _ => None,
    }
}

/// a b c d e f, as in SVG's `matrix()`.
type Matrix = [f32; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn apply(m: &Matrix, [x, y]: Point) -> Point {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// `outer` after `inner`: points go through `inner` first.
fn multiply(outer: &Matrix, inner: &Matrix) -> Matrix {
    let [a, b, c, d, e, f] = *outer;
    let [g, h, i, j, k, l] = *inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

fn scale_of(m: &Matrix) -> f32 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

fn transform(text: &str) -> Option<Matrix> {
    let mut scanner = Scanner::new(text);
    let mut result = IDENTITY;
    while !scanner.done() {
        let start = scanner.at;
        while scanner
            .bytes
            .get(scanner.at)
            .is_some_and(u8::is_ascii_alphabetic)
        {
            scanner.at += 1;
        }
        let name = std::str::from_utf8(&scanner.bytes[start..scanner.at]).ok()?;
        scanner.skip();
        if scanner.bytes.get(scanner.at) != Some(&b'(') {
            return None;
        }
        scanner.at += 1;
        let mut values = Vec::new();
        while let Some(v) = scanner.number() {
            values.push(v);
            if values.len() > 6 {
                return None;
            }
        }
        scanner.skip();
        if scanner.bytes.get(scanner.at) != Some(&b')') {
            return None;
        }
        scanner.at += 1;
        let m = match (name, values.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => [a, b, c, d, e, f],
            ("translate", &[x]) => [1.0, 0.0, 0.0, 1.0, x, 0.0],
            ("translate", &[x, y]) => [1.0, 0.0, 0.0, 1.0, x, y],
            ("scale", &[s]) => [s, 0.0, 0.0, s, 0.0, 0.0],
            ("scale", &[x, y]) => [x, 0.0, 0.0, y, 0.0, 0.0],
            ("rotate", &[a]) | ("rotate", &[a, _, _]) => {
                let (sin, cos) = a.to_radians().sin_cos();
                let rotation = [cos, sin, -sin, cos, 0.0, 0.0];
                if let [_, cx, cy] = values[..] {
                    let there = [1.0, 0.0, 0.0, 1.0, cx, cy];
                    let back = [1.0, 0.0, 0.0, 1.0, -cx, -cy];
                    multiply(&multiply(&there, &rotation), &back)
                } else {
                    rotation
                }
            }
            ("skewX", &[a]) => [1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0],
            ("skewY", &[a]) => [1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => return None,
        };
        result = multiply(&result, &m);
    }
    result.iter().all(|v| v.is_finite()).then_some(result)
}

/// Path data as subpaths of points, curves flattened.
fn path(data: &str) -> Option<Vec<(Vec<Point>, bool)>> {
    let mut scanner = Scanner::new(data);
    let mut subpaths = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut position = [0.0, 0.0];
    let mut start = [0.0, 0.0];
    // The last curve's command and second control point, for S and T.
    let mut last: Option<(u8, Point)> = None;
    let mut command = 0u8;
    let add = |a: Point, b: Point| [a[0] + b[0], a[1] + b[1]];
    let reflect = |c: Point, p: Point| [2.0 * p[0] - c[0], 2.0 * p[1] - c[1]];
    while !scanner.done() {
        if let Some(letter) = scanner.letter() {
            command = letter;
        } else if command == 0 || command.eq_ignore_ascii_case(&b'z') {
            return None;
        }
        let relative = command.is_ascii_lowercase();
        let base = if relative { position } else { [0.0, 0.0] };
        let upper = command.to_ascii_uppercase();
        if upper != b'M' && upper != b'Z' && current.is_empty() {
            current.push(position);
        }
        let mut curve = None;
        match upper {
            b'M' => {
                let p = add(base, scanner.pair()?);
                if current.len() > 1 {
                    subpaths.push((std::mem::take(&mut current), false));
                }
                current = vec![p];
                position = p;
                start = p;
                command = if relative { b'l' } else { b'L' };
            }
            b'L' => {
                position = add(base, scanner.pair()?);
                current.push(position);
            }
            b'H' => {
                position[0] = scanner.number()? + base[0];
                current.push(position);
            }
            b'V' => {
                position[1] = scanner.number()? + base[1];
                current.push(position);
            }
            b'C' | b'S' => {
                let c1 = if upper == b'C' {
                    add(base, scanner.pair()?)
                } else {
                    match last {
                        Some((b'C', c)) => reflect(c, position),
                        _ => position,
                    }
                };
                let c2 = add(base, scanner.pair()?);
                let p = add(base, scanner.pair()?);
                for step in 1..=CURVE_STEPS {
                    let t = step as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    current.push([
                        w[0] * position[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * p[0],
                        w[0] * position[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * p[1],
                    ]);
                }
                position = p;
                curve = Some((b'C', c2));
            }
            b'Q' | b'T' => {
                let c = if upper == b'Q' {
                    add(base, scanner.pair()?)
                } else {
                    match last {
                        Some((b'Q', c)) => reflect(c, position),
                        _ => position,
                    }
                };
                let p = add(base, scanner.pair()?);
                for step in 1..=CURVE_STEPS {
                    let t = step as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let w = [u * u, 2.0 * u * t, t * t];
                    current.push([
                        w[0] * position[0] + w[1] * c[0] + w[2] * p[0],
                        w[0] * position[1] + w[1] * c[1] + w[2] * p[1],
                    ]);
                }
                position = p;
                curve = Some((b'Q', c));
            }
            b'Z' => {
                if current.len() > 1 {
                    subpaths.push((std::mem::take(&mut current), true));
                }
                current.clear();
                position = start;
            }
            _ => return None,
        }
        last = curve;
        if current.len() > MAX_POINTS {
            return None;
        }
    }
    if current.len() > 1 {
        subpaths.push((current, false));
    }
    Some(subpaths)
}

/// `points` of polyline and polygon.
fn point_list(text: &str) -> Option<Vec<Point>> {
    let mut scanner = Scanner::new(text);
    let mut points = Vec::new();
    while !scanner.done() {
        points.push(scanner.pair()?);
        if points.len() > MAX_POINTS {
            return None;
        }
    }
    Some(points)
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Point> {
    (0..CIRCLE_STEPS)
        .map(|i| {
            let (sin, cos) = (i as f32 / CIRCLE_STEPS as f32 * std::f32::consts::TAU).sin_cos();
            [cx + rx * cos, cy + ry * sin]
        })
        .collect()
}

fn rounded_rect(x: f32, y: f32, width: f32, height: f32, rx: f32, ry: f32) -> Vec<Point> {
    let rx = rx.clamp(0.0, width / 2.0);
    let ry = ry.clamp(0.0, height / 2.0);
    if rx <= 0.0 || ry <= 0.0 {
        return vec![
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ];
    }
    let mut points = Vec::new();
    // Corner centres clockwise from the top right, each with its starting angle.
    let corners = [
        (x + width - rx, y + ry, -90.0_f32),
        (x + width - rx, y + height - ry, 0.0),
        (x + rx, y + height - ry, 90.0),
        (x + rx, y + ry, 180.0),
    ];
    for (cx, cy, from) in corners {
        for step in 0..=CORNER_STEPS {
            let angle = (from + 90.0 * step as f32 / CORNER_STEPS as f32).to_radians();
            points.push([cx + rx * angle.cos(), cy + ry * angle.sin()]);
        }
    }
    points
}

fn cross(o: Point, a: Point, b: Point) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Ear clipping, so concave outlines fill correctly; a self-crossing rest is fanned.
fn triangulate(points: &[Point]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area.abs() < 1e-9 {
        return Vec::new();
    }
    let mut ring: Vec<usize> = if area > 0.0 {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let eps = 1e-9 * area.abs().max(1.0);
    let mut triangles = Vec::new();
    while ring.len() > 3 {
        let len = ring.len();
        let mut clipped = false;
        for k in 0..len {
            let (ia, ib, ic) = (ring[(k + len - 1) % len], ring[k], ring[(k + 1) % len]);
            let (a, b, c) = (points[ia], points[ib], points[ic]);
            let turn = cross(a, b, c);
            if turn.abs() <= eps {
                ring.remove(k);
                clipped = true;
                break;
            }
            if turn < 0.0 {
                continue;
            }
            let blocked = ring.iter().any(|&j| {
                let p = points[j];
                j != ia
                    && j != ib
                    && j != ic
                    && p != a
                    && p != b
                    && p != c
                    && cross(a, b, p) >= 0.0
                    && cross(b, c, p) >= 0.0
                    && cross(c, a, p) >= 0.0
            });
            if !blocked {
                triangles.push([ia, ib, ic]);
                ring.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            for k in 1..ring.len() - 1 {
                triangles.push([ring[0], ring[k], ring[k + 1]]);
            }
            return triangles;
        }
    }
    if cross(points[ring[0]], points[ring[1]], points[ring[2]]).abs() > eps {
        triangles.push([ring[0], ring[1], ring[2]]);
    }
    triangles
}

#[derive(Clone, Debug, PartialEq)]
enum Paint {
    None,
    Solid(Rgb),
    Gradient(usize),
}

#[derive(Clone)]
struct Style {
    fill: Paint,
    stroke: Paint,
    stroke_width: f32,
    font_size: f32,
    anchor: Anchor,
    bold: bool,
}

/// A linear gradient ready to use.
struct Gradient {
    from: Point,
    to: Point,
    /// Fractions of the shape's bounding box (the default) or view box units.
    bounding_box: bool,
    stops: Vec<(f32, Rgb)>,
}

impl Gradient {
    fn at(&self, t: f32) -> Rgb {
        let first = self.stops[0];
        if t <= first.0 {
            return first.1;
        }
        for pair in self.stops.windows(2) {
            let ((a, ca), (b, cb)) = (pair[0], pair[1]);
            if t <= b {
                let f = if b > a { (t - a) / (b - a) } else { 1.0 };
                let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
                return [mix(ca[0], cb[0]), mix(ca[1], cb[1]), mix(ca[2], cb[2])];
            }
        }
        self.stops[self.stops.len() - 1].1
    }

    fn middle(&self) -> Rgb {
        self.at(0.5)
    }
}

struct Render<'a> {
    nodes: &'a [Node],
    ids: HashMap<&'a str, usize>,
    shapes: Vec<Shape>,
    vertices: usize,
}

impl Render<'_> {
    fn reference(&self, text: &str) -> Option<usize> {
        self.ids.get(text.trim().strip_prefix('#')?).copied()
    }

    fn paint(&self, text: &str) -> Option<Paint> {
        let text = text.trim();
        if let Some(inner) = text.strip_prefix("url(").and_then(|t| t.strip_suffix(')')) {
            let index = self.reference(inner.trim().trim_matches(|c| c == '\'' || c == '"'))?;
            return (self.nodes[index].name == "linearGradient").then_some(Paint::Gradient(index));
        }
        Some(match colour(text)? {
            Some(rgb) => Paint::Solid(rgb),
            None => Paint::None,
        })
    }

    fn property(&self, style: &mut Style, name: &str, value: &str) -> Option<()> {
        match name {
            "fill" => style.fill = self.paint(value)?,
            "stroke" => style.stroke = self.paint(value)?,
            "stroke-width" => style.stroke_width = length(value)?.max(0.0),
            "font-size" => style.font_size = length(value)?.max(0.0),
            "text-anchor" => {
                style.anchor = match value.trim() {
                    "start" => Anchor::Start,
                    "middle" => Anchor::Middle,
                    "end" => Anchor::End,
                    _ => return None,
                }
            }
            "font-weight" => {
                let value = value.trim();
                style.bold = matches!(value, "bold" | "bolder")
                    || value.parse::<u32>().is_ok_and(|w| w >= 600);
            }
            _ => {}
        }
        Some(())
    }

    fn style(&self, node: &Node, style: &mut Style) -> Option<()> {
        for name in [
            "fill",
            "stroke",
            "stroke-width",
            "font-size",
            "text-anchor",
            "font-weight",
        ] {
            if let Some(value) = node.attributes.get(name) {
                self.property(style, name, value)?;
            }
        }
        if let Some(declarations) = node.attributes.get("style") {
            for declaration in declarations.split(';') {
                if let Some((name, value)) = declaration.split_once(':') {
                    self.property(style, name.trim(), value)?;
                }
            }
        }
        Some(())
    }

    fn gradient(&self, index: usize) -> Option<Gradient> {
        let node = &self.nodes[index];
        let get = |name: &str| node.attributes.get(name).map(String::as_str);
        if get("gradientTransform").is_some()
            || get("href").is_some()
            || get("xlink:href").is_some()
        {
            return None;
        }
        let bounding_box = match get("gradientUnits") {
            None | Some("objectBoundingBox") => true,
            Some("userSpaceOnUse") => false,
            Some(_) => return None,
        };
        let value = |name: &str, default: f32| match get(name) {
            None => Some(default),
            Some(v) if bounding_box => fraction(v),
            Some(v) => length(v),
        };
        let from = [value("x1", 0.0)?, value("y1", 0.0)?];
        let to = [value("x2", 1.0)?, value("y2", 0.0)?];
        let mut stops: Vec<(f32, Rgb)> = Vec::new();
        for &child in &node.children {
            let stop = &self.nodes[child];
            if stop.name != "stop" {
                return None;
            }
            let mut offset = match stop.attributes.get("offset") {
                Some(v) => fraction(v)?.clamp(0.0, 1.0),
                None => 0.0,
            };
            let mut rgb = [0, 0, 0];
            if let Some(v) = stop.attributes.get("stop-color") {
                rgb = colour(v)?.unwrap_or([0, 0, 0]);
            }
            if let Some(declarations) = stop.attributes.get("style") {
                for declaration in declarations.split(';') {
                    if let Some(("stop-color", v)) =
                        declaration.split_once(':').map(|(n, v)| (n.trim(), v))
                    {
                        rgb = colour(v)?.unwrap_or([0, 0, 0]);
                    }
                }
            }
            // Offsets never go back, as in SVG.
            if let Some(&(previous, _)) = stops.last() {
                offset = offset.max(previous);
            }
            stops.push((offset, rgb));
        }
        (!stops.is_empty()).then_some(Gradient {
            from,
            to,
            bounding_box,
            stops,
        })
    }

    fn solid(&self, paint: &Paint) -> Option<Option<Rgb>> {
        Some(match paint {
            Paint::None => None,
            Paint::Solid(rgb) => Some(*rgb),
            Paint::Gradient(index) => Some(self.gradient(*index)?.middle()),
        })
    }

    fn push(&mut self, shape: Shape) -> Option<()> {
        self.vertices += match &shape {
            Shape::Fill { vertices, .. } => vertices.len(),
            Shape::Line { points, .. } => points.len(),
            Shape::Text { .. } => 4,
        };
        self.shapes.push(shape);
        (self.shapes.len() <= MAX_SHAPES && self.vertices <= MAX_VERTICES).then_some(())
    }

    /// Fills and strokes one element's outline, given in its own coordinates.
    fn outline(
        &mut self,
        subpaths: Vec<(Vec<Point>, bool)>,
        m: &Matrix,
        style: &Style,
    ) -> Option<()> {
        let subpaths: Vec<(Vec<Point>, bool)> = subpaths
            .into_iter()
            .map(|(mut points, closed)| {
                points.dedup();
                if points.len() > 2 && points.first() == points.last() {
                    points.pop();
                }
                (points, closed)
            })
            .collect();
        if style.fill != Paint::None {
            let gradient = match &style.fill {
                Paint::Gradient(index) => Some(self.gradient(*index)?),
                _ => None,
            };
            let solid = self.solid(&style.fill)?.unwrap_or([0, 0, 0]);
            // The bounding box for a gradient in fractions.
            let all = subpaths.iter().flat_map(|(p, _)| p.iter());
            let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
            for p in all {
                for axis in 0..2 {
                    low[axis] = low[axis].min(p[axis]);
                    high[axis] = high[axis].max(p[axis]);
                }
            }
            let mut vertices = Vec::new();
            let mut triangles = Vec::new();
            for (points, _) in &subpaths {
                for [a, b, c] in triangulate(points) {
                    let corners = [points[a], points[b], points[c]];
                    match &gradient {
                        None => {
                            let first = vertices.len() as u32;
                            vertices.extend(corners.iter().map(|p| (apply(m, *p), solid)));
                            triangles.push([first, first + 1, first + 2]);
                        }
                        Some(g) => {
                            let t = |p: Point| {
                                let u = if g.bounding_box {
                                    let size = [
                                        (high[0] - low[0]).max(1e-6),
                                        (high[1] - low[1]).max(1e-6),
                                    ];
                                    [(p[0] - low[0]) / size[0], (p[1] - low[1]) / size[1]]
                                } else {
                                    p
                                };
                                let d = [g.to[0] - g.from[0], g.to[1] - g.from[1]];
                                let length = d[0] * d[0] + d[1] * d[1];
                                if length <= 0.0 {
                                    1.0
                                } else {
                                    ((u[0] - g.from[0]) * d[0] + (u[1] - g.from[1]) * d[1]) / length
                                }
                            };
                            split(&corners, &t, g, m, &mut vertices, &mut triangles);
                        }
                    }
                }
            }
            if !triangles.is_empty() {
                self.push(Shape::Fill {
                    vertices,
                    triangles,
                })?;
            }
        }
        if let (Some(colour), true) = (self.solid(&style.stroke)?, style.stroke_width > 0.0) {
            for (points, closed) in subpaths {
                if points.len() > 1 {
                    self.push(Shape::Line {
                        points: points.iter().map(|p| apply(m, *p)).collect(),
                        closed,
                        colour,
                        width: style.stroke_width * scale_of(m),
                    })?;
                }
            }
        }
        Some(())
    }

    fn node(
        &mut self,
        index: usize,
        parent: &Matrix,
        inherited: &Style,
        depth: usize,
    ) -> Option<()> {
        let node = &self.nodes[index];
        let mut style = inherited.clone();
        self.style(node, &mut style)?;
        let m = match node.attributes.get("transform") {
            Some(t) => multiply(parent, &transform(t)?),
            None => *parent,
        };
        let number = |name: &str| node.attributes.get(name).map(|v| length(v));
        let get = |name: &str| number(name).unwrap_or(Some(0.0));
        match node.name.as_str() {
            "svg" | "g" => {
                for &child in &node.children {
                    self.node(child, &m, &style, depth)?;
                }
            }
            "defs" | "title" | "desc" | "metadata" | "linearGradient" | "stop" => {}
            "use" => {
                if depth >= MAX_USE_DEPTH {
                    return None;
                }
                let href = node
                    .attributes
                    .get("href")
                    .or_else(|| node.attributes.get("xlink:href"))?;
                let target = self.reference(href)?;
                let moved = multiply(&m, &[1.0, 0.0, 0.0, 1.0, get("x")?, get("y")?]);
                self.node(target, &moved, &style, depth + 1)?;
            }
            "rect" => {
                let (width, height) = (number("width")??, number("height")??);
                let rx = match number("rx") {
                    Some(v) => Some(v?),
                    None => None,
                };
                let ry = match number("ry") {
                    Some(v) => Some(v?),
                    None => None,
                };
                let (rx, ry) = match (rx, ry) {
                    (Some(x), Some(y)) => (x, y),
                    (Some(r), None) | (None, Some(r)) => (r, r),
                    (None, None) => (0.0, 0.0),
                };
                if width > 0.0 && height > 0.0 {
                    let outline = rounded_rect(get("x")?, get("y")?, width, height, rx, ry);
                    self.outline(vec![(outline, true)], &m, &style)?;
                }
            }
            "circle" => {
                let r = number("r")??;
                if r > 0.0 {
                    let outline = ellipse(get("cx")?, get("cy")?, r, r);
                    self.outline(vec![(outline, true)], &m, &style)?;
                }
            }
            "ellipse" => {
                let (rx, ry) = (number("rx")??, number("ry")??);
                if rx > 0.0 && ry > 0.0 {
                    let outline = ellipse(get("cx")?, get("cy")?, rx, ry);
                    self.outline(vec![(outline, true)], &m, &style)?;
                }
            }
            "line" => {
                let line = vec![[get("x1")?, get("y1")?], [get("x2")?, get("y2")?]];
                let style = Style {
                    fill: Paint::None,
                    ..style
                };
                self.outline(vec![(line, false)], &m, &style)?;
            }
            "polyline" | "polygon" => {
                let points = point_list(node.attributes.get("points")?)?;
                let closed = node.name == "polygon";
                self.outline(vec![(points, closed)], &m, &style)?;
            }
            "path" => {
                let subpaths = path(node.attributes.get("d")?)?;
                self.outline(subpaths, &m, &style)?;
            }
            "text" => {
                let text = node.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
                    return None;
                }
                let first = |name: &str| match node.attributes.get(name) {
                    Some(v) => Scanner::new(v).number(),
                    None => Some(0.0),
                };
                let at = apply(&m, [first("x")?, first("y")?]);
                if let (false, Some(colour)) = (text.is_empty(), self.solid(&style.fill)?) {
                    self.push(Shape::Text {
                        at,
                        size: style.font_size * scale_of(&m),
                        colour,
                        anchor: style.anchor,
                        bold: style.bold,
                        text,
                    })?;
                }
            }
            _ => return None,
        }
        Some(())
    }
}

/// Splits a triangle along the gradient's stops, so the colours between stops are exact.
fn split(
    corners: &[Point; 3],
    t: &dyn Fn(Point) -> f32,
    gradient: &Gradient,
    m: &Matrix,
    vertices: &mut Vec<(Point, Rgb)>,
    triangles: &mut Vec<[u32; 3]>,
) {
    let mut piece: Vec<(Point, f32)> = corners.iter().map(|p| (*p, t(*p))).collect();
    let low = piece.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let high = piece.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    let mut emit = |piece: &[(Point, f32)]| {
        if piece.len() < 3 {
            return;
        }
        let first = vertices.len() as u32;
        vertices.extend(piece.iter().map(|(p, t)| (apply(m, *p), gradient.at(*t))));
        for k in 1..piece.len() as u32 - 1 {
            triangles.push([first, first + k, first + k + 1]);
        }
    };
    for &(cut, _) in &gradient.stops {
        if cut <= low || cut >= high {
            continue;
        }
        let (mut below, mut above) = (Vec::new(), Vec::new());
        for i in 0..piece.len() {
            let (p, tp) = piece[i];
            let (q, tq) = piece[(i + 1) % piece.len()];
            if tp <= cut {
                below.push((p, tp));
            }
            if tp >= cut {
                above.push((p, tp));
            }
            if (tp - cut) * (tq - cut) < 0.0 {
                let f = (cut - tp) / (tq - tp);
                let r = [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f];
                below.push((r, cut));
                above.push((r, cut));
            }
        }
        emit(&below);
        piece = above;
    }
    emit(&piece);
}

/// Reads a drawing; None if it uses anything outside the subset.
pub fn parse_drawing(text: &str) -> Option<Drawing> {
    let nodes = tree(text)?;
    let root = &nodes[0];
    let view: Vec<f32> = {
        let mut scanner = Scanner::new(root.attributes.get("viewBox")?);
        let mut values = Vec::new();
        while !scanner.done() {
            values.push(scanner.number()?);
        }
        values
    };
    let [x, y, width, height] = view[..] else {
        return None;
    };
    let size = 0.0..=1000.0;
    if !size.contains(&width) || !size.contains(&height) || width == 0.0 || height == 0.0 {
        return None;
    }
    if x.abs() > 1000.0 || y.abs() > 1000.0 {
        return None;
    }
    let millimetres = root
        .attributes
        .get("width")
        .is_some_and(|w| w.trim().ends_with("mm"));
    let mut ids = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(id) = node.attributes.get("id") {
            ids.insert(id.as_str(), index);
        }
    }
    let mut render = Render {
        nodes: &nodes,
        ids,
        shapes: Vec::new(),
        vertices: 0,
    };
    let style = Style {
        fill: Paint::Solid([0, 0, 0]),
        stroke: Paint::None,
        stroke_width: 1.0,
        font_size: 16.0,
        anchor: Anchor::Start,
        bold: false,
    };
    render.node(0, &IDENTITY, &style, 0)?;
    Some(Drawing {
        x,
        y,
        width,
        height,
        millimetres,
        shapes: render.shapes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 30 144\">\n<rect x=\"0.5\" y=\"0.5\" width=\"29\" height=\"143\" rx=\"2\" fill=\"#d6d6d6\" stroke=\"#6e6e6e\" stroke-width=\"1\"/>\n<circle cx=\"8\" cy=\"23\" r=\"2\" fill=\"#4ca05c\" stroke=\"none\"/>\n<line x1=\"2\" y1=\"132\" x2=\"28\" y2=\"132\" stroke=\"#9a9a9a\"/>\n</svg>\n";

    fn area(d: &Drawing) -> f32 {
        let mut total = 0.0;
        for shape in &d.shapes {
            if let Shape::Fill {
                vertices,
                triangles,
            } = shape
            {
                for [a, b, c] in triangles {
                    let (a, b, c) = (
                        vertices[*a as usize].0,
                        vertices[*b as usize].0,
                        vertices[*c as usize].0,
                    );
                    total += cross(a, b, c).abs() / 2.0;
                }
            }
        }
        total
    }

    #[test]
    fn simple_shapes_become_fills_and_lines() {
        let d = parse_drawing(SIMPLE).unwrap();
        assert_eq!(
            (d.x, d.y, d.width, d.height, d.millimetres),
            (0.0, 0.0, 30.0, 144.0, false)
        );
        // The rectangle's fill and outline, the circle's fill, the line.
        assert_eq!(d.shapes.len(), 4);
        assert!(matches!(d.shapes[1], Shape::Line { closed: true, .. }));
        assert!(matches!(
            d.shapes[3],
            Shape::Line {
                closed: false,
                colour: [0x9a, 0x9a, 0x9a],
                ..
            }
        ));
        assert_eq!(d.body(), (0.0, 30.0));
    }

    #[test]
    fn concave_paths_fill_only_their_inside() {
        // An L: 10 × 10 with the top right 5 × 5 cut away; area 75.
        let svg = "<svg viewBox=\"0 0 10 10\"><path d=\"M0 0 H5 V5 H10 V10 H0 Z\" fill=\"#ff0000\"/></svg>";
        let d = parse_drawing(svg).unwrap();
        assert!((area(&d) - 75.0).abs() < 1e-3, "{}", area(&d));
        // Relative commands and quadratic curves: a 2 × 2 square with rounded corners.
        let svg = "<svg viewBox=\"0 0 10 10\"><path d=\"m1 0h8q1 0 1 1v8q0 1-1 1h-8q-1 0-1-1v-8q0-1 1-1z\"/></svg>";
        let d = parse_drawing(svg).unwrap();
        let a = area(&d);
        assert!(a > 99.0 && a < 100.0, "{a}");
    }

    #[test]
    fn uses_transforms_and_gradients_are_followed() {
        let svg = "<svg width=\"14.8mm\" height=\"100mm\" viewBox=\"-2.8 0 14.8 100\">\
            <defs><linearGradient id=\"h\"><stop stop-color=\"#000000\"/><stop offset=\".5\" stop-color=\"#ffffff\"/><stop offset=\"1\" stop-color=\"#000000\"/></linearGradient>\
            <g id=\"hook\"><rect x=\"-2\" width=\"3\" height=\"3\" fill=\"#405965\"/></g></defs>\
            <use href=\"#hook\"/><use href=\"#hook\" transform=\"translate(0 100) scale(1 -1)\"/>\
            <rect width=\"12\" height=\"10\" fill=\"url(#h)\"/>\
            <text x=\"6\" y=\"9\" font-size=\"2\" text-anchor=\"middle\" font-weight=\"700\" fill=\"#f1f6f7\">750-652</text>\
            System.Object[]\
            </svg>";
        let d = parse_drawing(svg).unwrap();
        assert!(d.millimetres);
        assert_eq!(d.body(), (0.0, 12.0));
        let Shape::Fill { vertices, .. } = &d.shapes[1] else {
            panic!()
        };
        // The mirrored hook ends at the bottom.
        assert!(vertices.iter().all(|(p, _)| p[1] >= 97.0 - 1e-4));
        let Shape::Fill { vertices, .. } = &d.shapes[2] else {
            panic!()
        };
        // Split at the middle stop: white in the middle, black at the edges.
        assert!(vertices
            .iter()
            .any(|(p, c)| (p[0] - 6.0).abs() < 1e-4 && *c == [255, 255, 255]));
        assert!(vertices.iter().any(|(p, c)| p[0] == 0.0 && *c == [0, 0, 0]));
        assert_eq!(
            d.shapes[3],
            Shape::Text {
                at: [6.0, 9.0],
                size: 2.0,
                colour: [0xf1, 0xf6, 0xf7],
                anchor: Anchor::Middle,
                bold: true,
                text: "750-652".into()
            }
        );
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(parse_drawing(SIMPLE).is_some());
        for bad in [
            SIMPLE.replace("<line", "<script>alert(1)</script><line"),
            SIMPLE.replace("<line", "<image href=\"x.png\"/><line"),
            SIMPLE.replace("<line", "<foreignObject/><line"),
            SIMPLE.replace("<line", "<path d=\"M0 0 A1 1 0 0 1 2 2\"/><line"),
            SIMPLE.replace("#9a9a9a", "url(#missing)"),
            SIMPLE.replace("#9a9a9a", "url(http://example.com/x)"),
            SIMPLE.replace("0 0 30 144", "0 0 30 5000"),
            SIMPLE.replace("</svg>", ""),
            SIMPLE.replace("x2=\"28\"", "x2=\"NaN\""),
            SIMPLE.replace("<line", "<svg viewBox=\"0 0 1 1\"/><line"),
            SIMPLE.replace("<line", "<use href=\"#a\" id=\"a\"/><line"),
            format!("<!DOCTYPE svg [<!ENTITY x \"y\">]>{SIMPLE}"),
        ] {
            assert_eq!(parse_drawing(&bad), None, "{bad}");
        }
    }
}
