//! Headless previews of a window (tests only): a frame drawn by egui written as SVG,
//! to look at a surface without a window and without screenshots of the user's screen, for
//! example rasterised with Edge `--headless --screenshot`. Each shape is clipped to its clip
//! rectangle, as on screen, and text is written a row at a time, a colour per row.
use egui::{self, epaint, Color32, Pos2, Rect, Vec2};

/// The colour without its alpha: egui's colours are premultiplied, and SVG takes the opacity
/// apart, so a translucent colour written as it is would come out darkened twice.
fn color(c: Color32) -> String {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    format!("rgb({r},{g},{b})")
}

fn opacity(c: Color32) -> String {
    format!("{:.3}", c.a() as f32 / 255.)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

thread_local! {
    /// The pictures loaded while rendering (not the fonts), so a mesh that shows one can be
    /// drawn (0.999.150, the scope's spectrogram).
    static IMAGES: std::cell::RefCell<std::collections::HashMap<egui::TextureId, std::sync::Arc<egui::ColorImage>>> = Default::default();
}

/// A picture as cells of colour, at most 240 × 120 of them.
fn image(mesh: &epaint::Mesh, out: &mut String) {
    let Some(picture) = IMAGES.with(|i| i.borrow().get(&mesh.texture_id).cloned()) else {
        return;
    };
    let bounds = mesh.vertices.iter().fold(Rect::NOTHING, |r, v| {
        r.union(Rect::from_min_max(v.pos, v.pos))
    });
    let [width, height] = picture.resolution();
    if width == 0 || height == 0 || !bounds.is_positive() {
        return;
    }
    let (cols, rows) = (width.min(240), height.min(120));
    let (cw, ch) = (bounds.width() / cols as f32, bounds.height() / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            let pixel = picture.pixels()[(row * height / rows) * width + col * width / cols];
            if pixel.a() == 0 {
                continue;
            }
            out.push_str(&format!(
                "<rect x='{}' y='{}' width='{}' height='{}' fill='{}'/>",
                bounds.left() + col as f32 * cw,
                bounds.top() + row as f32 * ch,
                cw + 0.3,
                ch + 0.3,
                color(pixel)
            ));
        }
    }
}

/// A picture painted as a textured rectangle (egui::Image), cropped to `uv`.
fn textured(texture: egui::TextureId, rect: Rect, uv: Rect, out: &mut String) {
    let Some(picture) = IMAGES.with(|i| i.borrow().get(&texture).cloned()) else {
        return;
    };
    let [width, height] = picture.resolution();
    if width == 0 || height == 0 || !rect.is_positive() {
        return;
    }
    let (cols, rows) = (160usize, 90usize);
    let (cw, ch) = (rect.width() / cols as f32, rect.height() / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            let u = uv.min.x + uv.width() * (col as f32 + 0.5) / cols as f32;
            let v = uv.min.y + uv.height() * (row as f32 + 0.5) / rows as f32;
            let x = ((u * width as f32) as usize).min(width - 1);
            let y = ((v * height as f32) as usize).min(height - 1);
            let pixel = picture.pixels()[y * width + x];
            if pixel.a() == 0 {
                continue;
            }
            out.push_str(&format!(
                "<rect x='{}' y='{}' width='{}' height='{}' fill='{}'/>",
                rect.left() + col as f32 * cw,
                rect.top() + row as f32 * ch,
                cw + 0.3,
                ch + 0.3,
                color(pixel)
            ));
        }
    }
}

/// The section of each character of the text: egui no longer keeps it on the glyphs.
fn sections(job: &epaint::text::LayoutJob) -> Vec<usize> {
    job.text
        .char_indices()
        .map(|(at, _)| {
            job.sections
                .iter()
                .position(|s| (s.byte_range.start.0..s.byte_range.end.0).contains(&at))
                .unwrap_or(0)
        })
        .collect()
}

fn shape(shape: &egui::Shape, out: &mut String) {
    match shape {
        // A coloured quad (a shade that fades sideways) as strips; the rest are pictures.
        egui::Shape::Mesh(mesh) if mesh.vertices.len() == 4 && !IMAGES.with(|i| i.borrow().contains_key(&mesh.texture_id)) => {
            let (a, b) = (mesh.vertices[0], mesh.vertices[2]);
            let (height, step) = (mesh.vertices[1].pos.y - a.pos.y, (b.pos.x - a.pos.x) / 16.);
            for n in 0..16 {
                let t = (n as f32 + 0.5) / 16.;
                let base = if a.color.a() >= b.color.a() { a.color } else { b.color };
                let x = a.pos.x + step * n as f32;
                out.push_str(&format!(
                    "<rect x='{}' y='{}' width='{}' height='{height}' fill='{}' fill-opacity='{}'/>",
                    x.min(x + step), a.pos.y, step.abs(), color(base), (a.color.a() as f32 * (1. - t) + b.color.a() as f32 * t) / 255.
                ));
            }
        }
        egui::Shape::Mesh(mesh) => image(mesh, out),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| self::shape(s, out)),
        egui::Shape::LineSegment { points, stroke } => out.push_str(&format!(
            "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-opacity='{}' stroke-width='{}'/>",
            points[0].x, points[0].y, points[1].x, points[1].y, color(stroke.color), opacity(stroke.color), stroke.width
        )),
        egui::Shape::Rect(r) if r.brush.is_some() => {
            let brush = r.brush.as_ref().unwrap();
            textured(brush.fill_texture_id, r.rect, brush.uv, out);
        }
        egui::Shape::Rect(r) => {
            let radius = r.corner_radius.nw as f32;
            out.push_str(&format!(
                "<rect x='{}' y='{}' width='{}' height='{}' rx='{radius}' fill='{}' fill-opacity='{}' stroke='{}' stroke-opacity='{}' stroke-width='{}'/>",
                r.rect.min.x,
                r.rect.min.y,
                r.rect.width(),
                r.rect.height(),
                color(r.fill),
                opacity(r.fill),
                color(r.stroke.color),
                opacity(r.stroke.color),
                r.stroke.width
            ));
        }
        egui::Shape::Circle(c) => out.push_str(&format!(
            "<circle cx='{}' cy='{}' r='{}' fill='{}' fill-opacity='{}' stroke='{}' stroke-opacity='{}' stroke-width='{}'/>",
            c.center.x, c.center.y, c.radius, color(c.fill), opacity(c.fill), color(c.stroke.color), opacity(c.stroke.color), c.stroke.width
        )),
        egui::Shape::Path(p) => {
            let points: Vec<String> = p.points.iter().map(|q| format!("{},{}", q.x, q.y)).collect();
            let tag = if p.closed { "polygon" } else { "polyline" };
            let (stroke, seen) = match &p.stroke.color {
                epaint::ColorMode::Solid(c) => (color(*c), opacity(*c)),
                _ => ("none".into(), "1".into()),
            };
            out.push_str(&format!(
                "<{tag} points='{}' fill='{}' fill-opacity='{}' stroke='{stroke}' stroke-opacity='{seen}' stroke-width='{}'/>",
                points.join(" "),
                if p.closed { color(p.fill) } else { "none".into() },
                opacity(p.fill),
                p.stroke.width
            ));
        }
        egui::Shape::Text(t) => {
            // A scaled layer (a zoomed diagram) scales the rows but not the glyphs in them.
            let scale = t.galley.rows.iter().find_map(|row| {
                let glyph = row.glyphs.iter().find(|g| g.uv_rect.size.x > 0.)?;
                let at = glyph.first_vertex as usize;
                let corners = row.visuals.mesh.vertices.get(at..at + 4)?;
                let (left, right) = corners.iter().fold((f32::MAX, f32::MIN), |(l, r), v| (l.min(v.pos.x), r.max(v.pos.x)));
                Some((right - left) / glyph.uv_rect.size.x)
            }).unwrap_or(1.);
            if t.angle != 0. {
                out.push_str(&format!("<g transform='rotate({} {} {})'>", t.angle.to_degrees(), t.pos.x, t.pos.y));
            }
            let sections = sections(&t.galley.job);
            let mut from = 0;
            for row in &t.galley.rows {
                let start = from;
                from += row.glyphs.len() + usize::from(row.ends_with_newline);
                let glyphs: Vec<(usize, &epaint::text::Glyph)> = row.glyphs.iter().enumerate().map(|(n, g)| (sections.get(start + n).or(sections.last()).copied().unwrap_or(0), g)).collect();
                // One text per colour, as a name with its kind dimmed after it.
                for glyphs in glyphs.chunk_by(|a, b| a.0 == b.0) {
                let (section, first) = glyphs[0];
                let text: String = glyphs.iter().map(|(_, g)| g.chr).collect();
                if text.trim().is_empty() {
                    continue;
                }
                let section = t.galley.job.sections.get(section);
                let size = section.map_or(13., |s| s.format.font_id.size);
                let mut fill = section.map_or(Color32::WHITE, |s| s.format.color);
                if fill == Color32::PLACEHOLDER {
                    fill = t.fallback_color;
                }
                if let Some(over) = t.override_text_color {
                    fill = over;
                }
                let family = match section.map(|s| &s.format.font_id.family) {
                    Some(egui::FontFamily::Monospace) => "Consolas",
                    _ => "Segoe UI",
                };
                out.push_str(&format!(
                    "<text x='{}' y='{}' font-size='{}' font-family='{family}' fill='{}' fill-opacity='{:.3}' xml:space='preserve'>{}</text>",
                    t.pos.x + row.pos.x + first.pos.x * scale,
                    t.pos.y + row.pos.y + first.pos.y * scale,
                    size * scale,
                    color(fill),
                    fill.a() as f32 / 255. * t.opacity_factor,
                    escape(&text)
                ));
                }
            }
            if t.angle != 0. {
                out.push_str("</g>");
            }
        }
        _ => {}
    }
}

/// The frame's shapes as an SVG of `size`, on `background`.
pub fn svg(shapes: &[epaint::ClippedShape], size: Vec2, background: Color32) -> String {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{0}' height='{1}'><rect width='{0}' height='{1}' fill='{2}'/>",
        size.x,
        size.y,
        color(background)
    );
    for (index, clipped) in shapes.iter().enumerate() {
        let clip = clipped.clip_rect.intersect(screen);
        if !clip.is_positive() {
            continue;
        }
        let mut inner = String::new();
        shape(&clipped.shape, &mut inner);
        if inner.is_empty() {
            continue;
        }
        if clip == screen {
            out.push_str(&inner);
        } else {
            out.push_str(&format!(
                "<clipPath id='c{index}'><rect x='{}' y='{}' width='{}' height='{}'/></clipPath><g clip-path='url(#c{index})'>{inner}</g>",
                clip.min.x,
                clip.min.y,
                clip.width(),
                clip.height()
            ));
        }
    }
    out.push_str("</svg>");
    out
}

/// One frame without a window. egui wants to know that nobody draws its textures.
pub fn run(
    ctx: &egui::Context,
    input: egui::RawInput,
    ui: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, ui);
    output.textures_delta.clear();
    output
}

/// As [`run`], and the pictures it uses are kept for [`svg`].
pub fn run_with_pictures(
    ctx: &egui::Context,
    input: egui::RawInput,
    ui: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, ui);
    keep_pictures(&mut output);
    output
}

fn keep_pictures(output: &mut egui::FullOutput) {
    for (id, delta) in output
        .textures_delta
        .set
        .iter()
        .flat_map(|(id, all)| all.iter().map(move |delta| (id, delta)))
    {
        // The first texture is the letters, which are written as text.
        if *id == egui::TextureId::default() {
            continue;
        }
        if let (epaint::ImageData::Color(picture), None) = (&delta.image, delta.pos) {
            IMAGES.with(|i| i.borrow_mut().insert(*id, picture.clone()));
        }
    }
    output.textures_delta.clear();
}

/// The events of a frame with these modifier keys held.
pub fn held(modifiers: egui::Modifiers, mut events: Vec<egui::Event>) -> Vec<egui::Event> {
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    events
}

/// Runs `ui` for a few frames (layouts settle on the second) and returns the last as SVG.
pub fn render(ctx: &egui::Context, size: Vec2, mut ui: impl FnMut(&mut egui::Ui)) -> String {
    let mut last = String::new();
    // Windows fade in over a few frames; the preview shows them as they end up.
    ctx.all_styles_mut(|style| style.animation_time = 0.);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, &mut ui);
        keep_pictures(&mut output);
        last = svg(&output.shapes, size, crate::look::panel());
    }
    last
}

/// Where previews go: `PROCERION_UI_PREVIEW` (a folder), made if needed.
pub fn folder() -> Option<std::path::PathBuf> {
    // An empty value is no folder: the previews would land in the working directory.
    let folder = std::path::PathBuf::from(
        std::env::var_os("PROCERION_UI_PREVIEW").filter(|v| !v.is_empty())?,
    );
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}
