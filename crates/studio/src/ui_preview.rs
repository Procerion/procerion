//! Headless previews of Studio's surfaces (tests only): a frame drawn by egui written as SVG,
//! to look at a surface without a window and without screenshots of the user's screen, for
//! example rasterised with Edge `--headless --screenshot`. Each shape is clipped to its clip
//! rectangle, as on screen, and text is written a row at a time, a colour per row.
use eframe::egui::{self, epaint, Color32, Pos2, Rect, Vec2};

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
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

thread_local! {
    /// The pictures loaded while rendering (not the fonts), so a mesh that shows one can be
    /// drawn (0.999.150, the scope's spectrogram).
    static IMAGES: std::cell::RefCell<std::collections::HashMap<egui::TextureId, std::sync::Arc<egui::ColorImage>>> = Default::default();
}

/// A picture as cells of colour, at most 240 × 120 of them.
fn image(mesh: &epaint::Mesh, out: &mut String) {
    let Some(picture) = IMAGES.with(|i| i.borrow().get(&mesh.texture_id).cloned()) else { return };
    let bounds = mesh.vertices.iter().fold(Rect::NOTHING, |r, v| r.union(Rect::from_min_max(v.pos, v.pos)));
    let [width, height] = picture.size;
    if width == 0 || height == 0 || !bounds.is_positive() {
        return;
    }
    let (cols, rows) = (width.min(240), height.min(120));
    let (cw, ch) = (bounds.width() / cols as f32, bounds.height() / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            let pixel = picture.pixels[(row * height / rows) * width + col * width / cols];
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
    let Some(picture) = IMAGES.with(|i| i.borrow().get(&texture).cloned()) else { return };
    let [width, height] = picture.size;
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
            let pixel = picture.pixels[y * width + x];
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

fn shape(shape: &egui::Shape, out: &mut String) {
    match shape {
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
            "<circle cx='{}' cy='{}' r='{}' fill='{}' fill-opacity='{}' stroke='{}' stroke-width='{}'/>",
            c.center.x, c.center.y, c.radius, color(c.fill), opacity(c.fill), color(c.stroke.color), c.stroke.width
        )),
        egui::Shape::Path(p) => {
            let points: Vec<String> = p.points.iter().map(|q| format!("{},{}", q.x, q.y)).collect();
            let tag = if p.closed { "polygon" } else { "polyline" };
            let stroke = match &p.stroke.color {
                epaint::ColorMode::Solid(c) => color(*c),
                _ => "none".into(),
            };
            out.push_str(&format!(
                "<{tag} points='{}' fill='{}' fill-opacity='{}' stroke='{stroke}' stroke-width='{}'/>",
                points.join(" "),
                if p.closed { color(p.fill) } else { "none".into() },
                opacity(p.fill),
                p.stroke.width
            ));
        }
        egui::Shape::Text(t) => {
            // A scaled layer (the zoom of the Git comparison) scales the galley's rect but not
            // its glyph positions or font size.
            let laid = t.galley.rows.iter().fold(egui::Rect::NOTHING, |all, row| all.union(row.rect));
            let scale = if laid.height() > 0. { t.galley.rect.height() / laid.height() } else { 1. };
            for row in &t.galley.rows {
                let Some(first) = row.glyphs.first() else { continue };
                let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                if text.trim().is_empty() {
                    continue;
                }
                let section = t.galley.job.sections.get(first.section_index as usize);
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
                    "<text x='{}' y='{}' font-size='{}' font-family='{family}' fill='{}' xml:space='preserve'>{}</text>",
                    t.pos.x + first.pos.x * scale,
                    t.pos.y + first.pos.y * scale,
                    size * scale,
                    color(fill),
                    escape(&text)
                ));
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

/// Runs `ui` for a few frames (layouts settle on the second) and returns the last as SVG.
pub fn render(ctx: &egui::Context, size: Vec2, mut ui: impl FnMut(&egui::Context)) -> String {
    let mut last = String::new();
    // Windows fade in over a few frames; the preview shows them as they end up.
    ctx.style_mut(|style| style.animation_time = 0.);
    for _ in 0..3 {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
        let output = ctx.run(input, &mut ui);
        for (id, delta) in &output.textures_delta.set {
            if let (epaint::ImageData::Color(picture), None) = (&delta.image, delta.pos) {
                IMAGES.with(|i| i.borrow_mut().insert(*id, picture.clone()));
            }
        }
        last = svg(&output.shapes, size, crate::theme::panel());
    }
    last
}

/// Where previews go: `PROCERION_UI_PREVIEW` (a folder), made if needed.
pub fn folder() -> Option<std::path::PathBuf> {
    // An empty value is no folder: the previews would land in the working directory.
    let folder = std::path::PathBuf::from(std::env::var_os("PROCERION_UI_PREVIEW").filter(|v| !v.is_empty())?);
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// The languages a review renders: PROCERION_UI_LANGUAGES (comma separated), else all four.
pub fn languages() -> Vec<String> {
    std::env::var("PROCERION_UI_LANGUAGES").map(|t| t.split(",").map(|s| s.trim().to_owned()).collect()).unwrap_or_else(|_| ["en", "nb", "de", "fr"].map(String::from).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    /// A Studio with the Procerion Runtime template, as a new project.
    fn studio() -> crate::Studio {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/10-procerion/template.toml");
        let template = crate::project_templates::Template::load(&root).unwrap();
        let choices = crate::project_templates::Choices::defaults(&template.manifest);
        let models = plc_catalog::RuntimeCatalog::discover(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages")).models();
        let prepared = template.prepare(&choices, &models).unwrap();
        let mut studio = crate::Studio::new();
        studio.apply_project_template(prepared);
        studio
    }

    /// The surfaces new since the last screenshot round, in the dark and a light theme:
    /// `PROCERION_UI_PREVIEW=folder cargo test ui_preview -- --ignored`.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_new_surfaces() {
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let size = egui::vec2(1400., 860.);
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light-green")] {
            let write = |surface: &str, svg: String| std::fs::write(folder.join(format!("{surface}-{name}.svg")), svg).unwrap();
            // The SFC editor, with a step selected and one inside the macro step.
            for (surface, path) in [("sfc", vec![]), ("sfc-macro", vec![4_u32])] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let id = egui::Id::new("preview-sfc");
                let selection = if path.is_empty() { 2 } else { 1 };
                ctx.data_mut(|d| {
                    d.insert_temp(id.with(("sfc-selection", path.clone())), Some(crate::sfc_ui::Selection::Step(selection)));
                    d.insert_temp(id.with("sfc-path"), path.clone());
                });
                let mut chart = crate::sfc_ui::sample_chart();
                write(surface, render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| crate::sfc_ui::show(ui, &mut chart, crate::sfc_ui::SAMPLE_DECLARATIONS, true, id));
                }));
            }
            // The scope with two and a half seconds of a ramp, a sine and a BOOL, and both cursors.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(500));
            scope.set_cursors_for_test(0.5, 2.25);
            write("scope", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // A triggered window: T at the trigger and on the level.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.trigger_for_test();
            write("scope-trigger", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The black box panel beside the scope.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.black_box_for_test();
            write("scope-blackbox", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.205: a channel in ppm with a median, the raw curve faint behind it.
            {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.smoothed_for_test();
                write("scope-smoothed", render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["POU_MPBUS".into()], true, false));
                }));
            }
            // Phase 4: a math channel, events and a reference over time, then XY and FFT.
            for (name, mode) in [("scope-math", crate::scope::ViewMode::Time), ("scope-xy", crate::scope::ViewMode::Xy), ("scope-fft", crate::scope::ViewMode::Fft)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut scope = crate::scope::Scope::default();
                scope.configure(Some(&crate::scope::tests_artifact()));
                for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                    scope.add(path, kind);
                }
                scope.feed_for_test(crate::scope::tests_block(400));
                scope.phase_four_for_test(mode);
                write(name, render(&ctx, size, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
                }));
            }
            // Power per harmonic in the FFT view (0.999.155).
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "REAL"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.harmonics_for_test();
            write("scope-harmonics", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.158: the same as bars.
            scope.fft_bars_for_test();
            write("scope-harmonic-bars", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // Three-phase power (0.999.157).
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "REAL"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.three_phase_for_test();
            write("scope-three-phase", render(&ctx, egui::vec2(1400., 1000.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // Expression channels (0.999.148): a BOOL lane from a comparison and the editor.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(400));
            scope.expressions_for_test();
            write("scope-expr", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The spectrogram (0.999.150): a sweep with a steady tone under it.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut scope = crate::scope::Scope::default();
            scope.configure(Some(&crate::scope::tests_artifact()));
            for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
                scope.add(path, kind);
            }
            scope.feed_for_test(crate::scope::tests_block(2000));
            scope.spectrogram_for_test();
            write("scope-spectrogram", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // 0.999.153: a logarithmic axis zoomed to 20–100 Hz.
            scope.spectrogram_log_for_test();
            write("scope-spectrogram-log", render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into(), "Fast".into()], true, false));
            }));
            // The PLC services card, set up here.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut settings = Some(crate::plc_services::Settings::default());
            write("plc-services", render(&ctx, egui::vec2(900., 760.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::plc_services::show(ui, &mut settings, "192.168.10.90", "https"));
            }));
            // Object-oriented ST (0.999.168): a function block with a method and a property, and
            // an interface with a method, and a class with a method (0.999.181), in the tree; the last
            // method open.
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut oop = studio();
            let owner = oop.active_device;
            for (object, kind) in [("Motor", crate::objects::Kind::FunctionBlock), ("I_Run", crate::objects::Kind::Interface), ("Square", crate::objects::Kind::Class)] {
                oop.add_object(crate::objects::Request { owner, name: object.into(), kind, language: crate::objects::Language::St, return_type: "BOOL".into() }).unwrap();
            }
            oop.add_member(owner, "I_Run", crate::objects::Kind::Method, "Run", "INT").unwrap();
            oop.add_member(owner, "Motor", crate::objects::Kind::Property, "Speed", "REAL").unwrap();
            oop.add_member(owner, "Motor", crate::objects::Kind::Method, "Run", "INT").unwrap();
            oop.add_member(owner, "Square", crate::objects::Kind::Method, "Area", "REAL").unwrap();
            write("oop-tree", render(&ctx, size, |ctx| oop.dock(ctx, None)));
            // The Diagnostics and Devices workspaces with a project.
            for (surface, workspace) in [("diagnostics", crate::dock_layout::Workspace::Diagnostics), ("devices", crate::dock_layout::Workspace::Devices)] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut studio = studio();
                studio.layouts.use_workspace(workspace);
                studio.flags_from_layout();
                write(surface, render(&ctx, size, |ctx| studio.dock(ctx, None)));
            }
        }
    }

    /// The visual review (12.12.2026): every tab of the home brewery template in a dark and a
    /// light theme and all four languages, at 1200 × 800 and 960 × 640:
    /// `PROCERION_UI_PREVIEW=folder cargo test review_every_tab -- --ignored`. Only the tabs
    /// named in `PROCERION_UI_TABS` (comma-separated labels below) when it is set.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn review_every_tab() {
        use crate::Tab;
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let only: Option<Vec<String>> = std::env::var("PROCERION_UI_TABS").ok().map(|t| t.split(',').map(|s| s.trim().to_owned()).collect());
        let languages: Vec<String> = std::env::var("PROCERION_UI_LANGUAGES").map(|t| t.split(',').map(|s| s.trim().to_owned()).collect()).unwrap_or_else(|_| ["en", "nb", "de", "fr"].map(String::from).to_vec());
        let tabs: Vec<(&str, Tab)> = vec![
            ("main", Tab::Main),
            ("object", Tab::Object(1)),
            ("project-info", Tab::ProjectInfo),
            ("visu", Tab::Visu(0)),
            ("libraries", Tab::Libraries),
            ("tasks", Tab::Tasks),
            ("io", Tab::Io),
            ("connection", Tab::Connection),
            ("knx", Tab::Knx),
            ("device-view", Tab::DeviceView),
            ("scope", Tab::Scope),
            ("symbols", Tab::Symbols),
            ("recipes", Tab::Recipes(0)),
            ("alarms", Tab::Alarms),
            ("data-sources", Tab::DataSources),
        ];
        for language in &languages {
            assert!(procerion_i18n::set_code(language));
            for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Red, "light")] {
                for (size, size_name) in [(egui::vec2(1200., 800.), "1200"), (egui::vec2(960., 640.), "960")] {
                    for (name, tab) in &tabs {
                        if only.as_ref().is_some_and(|o| !o.iter().any(|t| t == name)) {
                            continue;
                        }
                        let ctx = egui::Context::default();
                        crate::theme::set_for_test(&ctx, theme);
                        let mut studio = crate::template_brewing::studio();
                        let device = studio.instances.first().map(|d| d.id);
                        studio.select_device(device);
                        if matches!(tab, Tab::Symbols) {
                            studio.begin_symbol_configuration(device);
                        }
                        studio.open(*tab);
                        // As the window does on its first frame.
                        studio.layouts.set_width(size.x);
                        let svg = render(&ctx, size, |ctx| studio.dock(ctx, None));
                        std::fs::write(folder.join(format!("{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                    }
                }
            }
        }
        procerion_i18n::set_code("en");
    }

    /// The parameter windows of a WAGO 750-375 from the real catalog (a checkout of
    /// procerion-devices in `PROCERION_DEVICE_CATALOG`): a 750-455's channel settings and the
    /// coupler's own. `PROCERION_UI_PREVIEW=folder`.
    #[test]
    #[ignore = "needs PROCERION_DEVICE_CATALOG, PROCERION_GSDML (WAGO 750/753) and PROCERION_UI_PREVIEW"]
    fn write_previews_of_profinet_parameters() {
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let directory = std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let catalog = crate::own_devices::with_makers_gsdml(std::path::Path::new(&directory));
        crate::device_catalog::set_active(Some(catalog));
        let mut studio = studio();
        let device = studio.instances[0].id;
        let mut pn = crate::io_topology::Coupler::wago(5);
        pn.definition = crate::io_topology::definition_for("wago", "750-375");
        pn.protocol = "profinet".into();
        pn.bus = "wago-kbus".into();
        pn.name = "Lab 375".into();
        pn.input_offset = 1000;
        pn.output_offset = 1000;
        for (slot, model) in [(1, "750-430"), (2, "750-455"), (3, "750-530")] {
            let mut module = crate::io_topology::Module {
                slot,
                model: model.into(),
                version: String::new(),
                source_hash: String::new(),
                submodule: String::new(),
                channels: Vec::new(),
                parameters: Vec::new(),
            };
            if slot == 2 {
                let tables = crate::device_view::packing(Some(&pn)).unwrap();
                let records = crate::profinet_parameters::module_records(&tables, model, "");
                assert!(!records.is_empty(), "the 750-455 has its channel settings");
                let field = &records[0].fields[0];
                crate::profinet_parameters::set(&mut module.parameters, &records[0], field, 1 - field.default);
            }
            pn.modules.push(module);
        }
        studio.instances[0].remote_io.push(pn);
        let station = crate::device_view::Station::Coupler(5);
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light-green")] {
            for (slot, surface) in [(2_u16, "profinet-parameters"), (0, "profinet-coupler-parameters")] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                studio.device_view.parameters = Some((device, station, slot));
                let svg = render(&ctx, egui::vec2(900., 760.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |_| {});
                    studio.device_view_parameters(ctx, 0, station);
                });
                std::fs::write(folder.join(format!("{surface}-{name}.svg")), svg).unwrap();
            }
        }
    }

    /// Visual review, round 2: the FBD, Ladder and SFC editors in their panes, the Add object and
    /// Add device dialogs, and the users and certificates cards of a connected runtime, in each
    /// language (`PROCERION_UI_LANGUAGES`), dark and light, at 1200 and 960 px. Only the
    /// surfaces in `PROCERION_UI_TABS` when set (fbd, ladder, sfc, add-object, add-device,
    /// cards). The start window and the Versions window have their own previews.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn review_round_two() {
        use crate::Tab;
        use plc_runtime_client::certificate::{CertificateList, ControlCertificate, PresentedCertificate, StoredCertificate};
        use plc_runtime_client::users::{Level, Login, Source, UserInfo, UserList};
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        let only: Option<Vec<String>> = std::env::var("PROCERION_UI_TABS").ok().map(|t| t.split(',').map(|s| s.trim().to_owned()).collect());
        let wanted = |name: &str| only.as_ref().is_none_or(|o| o.iter().any(|t| t == name));
        let open = |mut studio: crate::Studio, name: &str| {
            let index = studio.objects.iter().position(|o| o.name == name).unwrap();
            studio.open(Tab::Object(index));
            studio
        };
        let ladder = || {
            let mut studio = crate::template_brewing::studio();
            let owner = studio.instances.first().map(|d| d.id);
            let mut add = crate::objects::Object::new(owner, "FB_Add".into(), crate::objects::Kind::FunctionBlock, crate::objects::Language::St, "");
            add.source = crate::ladder::tests::ADD_BLOCK.into();
            let mut plant = crate::objects::Object::new(owner, "PlantFb".into(), crate::objects::Kind::FunctionBlock, crate::objects::Language::St, "");
            plant.source = "FUNCTION_BLOCK PlantFb\nVAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR\nLamp := Start;\nEND_FUNCTION_BLOCK\n".into();
            let mut program = crate::objects::Object::new(owner, "Blocks".into(), crate::objects::Kind::Program, crate::objects::Language::Ld, "");
            let mut doc = crate::ladder::tests::block_document();
            doc.rungs.push(crate::ladder::tests::chain_rung());
            doc.raise_schema();
            program.ladder = doc;
            program.declarations = crate::ladder::tests::CHAIN_DECLARATIONS.into();
            studio.objects.extend([add, plant, program]);
            open(studio, "Blocks")
        };
        let user = |name: &str, level: Level, has_pin: bool| UserInfo { name: name.into(), level, disabled: false, has_pin };
        let users = serde_json::to_value(UserList {
            you: Login { name: "admin".into(), level: Level::Admin, source: Source::Device },
            device: vec![user("admin", Level::Admin, false)],
            users: vec![user("engineer", Level::Engineer, false), user("operator-1", Level::Operator, true), user("viewer", Level::Viewer, false)],
        })
        .unwrap();
        let presented = |subject: &str, issuer: &str, ca: bool, not_after: &str| PresentedCertificate {
            pem: "-----BEGIN CERTIFICATE-----\n".into(),
            subject: subject.into(),
            issuer: issuer.into(),
            not_before: "2026-12-01".into(),
            not_after: not_after.into(),
            ca,
            sha256: "3F:A9:12:7C:44:0B:9E:21:5D:C8:73:AA:10:6E:F2:4B:91:0D:3C:57:E8:22:B6:4F:19:A0:7D:C3:5E:88:12:6B".into(),
        };
        let certificates = serde_json::to_value(CertificateList {
            control: Some(ControlCertificate {
                chain: vec![presented("plc-1", "Procerion PLC CA plc-1", false, "2036-12-01"), presented("Procerion PLC CA plc-1", "Procerion PLC CA plc-1", true, "2036-12-01")],
                hosts: vec!["plc-1".into(), "192.168.10.90".into()],
                days_left: 3640,
                own_authority: true,
            }),
            request: None,
            trusted: vec![StoredCertificate { certificate: presented("SCADA client", "SCADA client", false, "2028-06-30"), days_left: 566 }],
            rejected: vec![StoredCertificate { certificate: presented("UaExpert@laptop", "UaExpert@laptop", false, "2031-03-14"), days_left: 1554 }],
            issuers: vec![],
        })
        .unwrap();
        let mut capabilities = plc_runtime_client::Capabilities { status: true, start_stop: true, deploy: true, debug: true, users: true, certificates: true, pins: true, ..Default::default() };
        capabilities.variables.read = true;
        let mut snapshot = plc_runtime_client::Snapshot::new("procerion-runtime 0.76.0", plc_runtime_client::RunState::Running, capabilities);
        snapshot.login = Some(Login { name: "admin".into(), level: Level::Admin, source: Source::Device });
        for language in languages() {
            assert!(procerion_i18n::set_code(&language));
            for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Red, "light")] {
                for (size, size_name) in [(egui::vec2(1200., 800.), "1200"), (egui::vec2(960., 640.), "960")] {
                    let write = |name: &str, mut studio: crate::Studio, dialog: &mut dyn FnMut(&mut crate::Studio, &egui::Context)| {
                        if !wanted(name) {
                            return;
                        }
                        let ctx = egui::Context::default();
                        crate::theme::set_for_test(&ctx, theme);
                        for editor in ["fbd", "ladder"] {
                            crate::toolbar_fold::set_for_test(&ctx, editor, name.ends_with("-folded").then_some(true));
                        }
                        studio.layouts.set_width(size.x);
                        // The cards lie far down the connection page.
                        let size = if name == "cards" { egui::vec2(size.x, 1800.) } else { size };
                        let svg = render(&ctx, size, |ctx| {
                            studio.dock(ctx, None);
                            dialog(&mut studio, ctx);
                        });
                        std::fs::write(folder.join(format!("{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
                    };
                    let mut nothing = |_: &mut crate::Studio, _: &egui::Context| {};
                    if wanted("fbd") {
                        write("fbd", open(crate::template_ventilation::studio(), "Ahu"), &mut nothing);
                    }
                    if wanted("sfc") {
                        write("sfc", open(crate::template_brewing_sfc::studio(), "FB_Brewday"), &mut nothing);
                    }
                    if wanted("ladder") {
                        write("ladder", ladder(), &mut nothing);
                    }
                    if wanted("fbd-folded") {
                        write("fbd-folded", open(crate::template_ventilation::studio(), "Ahu"), &mut nothing);
                    }
                    if wanted("ladder-folded") {
                        write("ladder-folded", ladder(), &mut nothing);
                    }
                    if wanted("add-object") {
                        let mut studio = crate::template_brewing::studio();
                        let owner = studio.instances.first().map(|d| d.id);
                        studio.object_picker.begin(owner, crate::objects::Kind::FunctionBlock);
                        write("add-object", studio, &mut |studio, ctx| {
                            let caps = studio.editor_capabilities(owner);
                            let names = studio.object_names(owner);
                            let _ = studio.object_picker.show(ctx, &caps, &names);
                        });
                    }
                    if wanted("add-device") {
                        let mut studio = crate::template_brewing::studio();
                        studio.runtimes = plc_catalog::RuntimeCatalog::discover(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
                        studio.picker.begin();
                        write("add-device", studio, &mut |studio, ctx| {
                            let models = studio.runtimes.models();
                            let _ = studio.picker.show(ctx, &models, &[], "Brewery");
                        });
                    }
                    if wanted("cards") {
                        let mut studio = crate::template_brewing::studio();
                        let device = studio.instances.first().map(|d| d.id);
                        studio.select_device(device);
                        studio.instances[0].runtime.show_cards_for_test(snapshot.clone(), users.clone(), certificates.clone());
                        studio.open(Tab::Connection);
                        write("cards", studio, &mut nothing);
                    }
                }
            }
        }
        procerion_i18n::set_code("en");
    }
}
