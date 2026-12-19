use egui::{self, pos2, Color32, Rect, Stroke};
use std::collections::BTreeMap;
use std::sync::LazyLock;

type Paths = Vec<Vec<[f32; 2]>>;
type Catalog = BTreeMap<String, (Vec<String>, Paths)>;

// Lucide 1.72.0 vectors and search tags. See visu_lucide.LICENSE.
const LICENSE: &str = include_str!("visu_lucide.LICENSE");
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("visu_lucide.json")).expect("bundled Lucide catalog")
});

pub fn canonical_name(name: &str) -> &str {
    match name {
        "home" => "house",
        "trend" => "trending-up",
        "alarm" => "bell",
        "stop" => "square",
        "back" => "arrow-left",
        _ => name,
    }
}

pub fn contains(name: &str) -> bool {
    CATALOG.contains_key(canonical_name(name))
}

pub fn search(query: &str) -> impl Iterator<Item = &'static str> {
    let query = query.to_lowercase();
    CATALOG.iter().filter_map(move |(name, (tags, _))| {
        query
            .split_whitespace()
            .all(|word| name.contains(word) || tags.iter().any(|tag| tag.contains(word)))
            .then_some(name.as_str())
    })
}

pub fn paint(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) {
    let Some((_, paths)) = CATALOG.get(canonical_name(name)) else {
        return;
    };
    let scale = rect.width().min(rect.height()) / 24.;
    for path in paths {
        let points = path
            .iter()
            .map(|[x, y]| {
                pos2(
                    rect.center().x + (x - 12.) * scale,
                    rect.center().y + (y - 12.) * scale,
                )
            })
            .collect::<Vec<_>>();
        if points.iter().all(|point| *point == points[0]) {
            painter.circle_filled(points[0], scale, color);
        } else {
            painter.add(egui::Shape::line(points, Stroke::new(2. * scale, color)));
        }
    }
}

pub fn web_paths<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let paths: BTreeMap<_, _> = names
        .filter_map(|name| {
            let name = canonical_name(name);
            CATALOG.get(name).map(|(_, paths)| (name, paths))
        })
        .collect();
    serde_json::to_string(&paths).expect("finite Lucide coordinates")
}

pub fn license() -> &'static str {
    LICENSE
}
