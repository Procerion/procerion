//! Startup workspace and file-driven project setup.
use crate::{
    icons::{self, Icon},
    project_templates::{self, Choices, Template},
    theme, Studio, Tab,
};
use eframe::egui::{self, Color32, RichText, Stroke};
use std::{
    collections::HashMap,
    path::PathBuf,
};

#[derive(Default)]
pub struct StartScreen {
    pub visible: bool,
    loaded: bool,
    loader:Option<crate::template_loading::Loader>,
    progress:Option<(String,usize,usize)>,
    templates: Vec<Template>,
    errors: Vec<String>,
    selected: usize,
    reveal_details: bool,
    show_details: bool,
    step: Option<usize>,
    choices: Option<Choices>,
    message: String,
    pictures: HashMap<PathBuf, Result<egui::TextureHandle, String>>,
    navigation_image: Option<Result<egui::TextureHandle, String>>,
    /// A template package waiting for the user to confirm its installation.
    install: Option<(PathBuf, crate::user_templates::Inspected)>,
    /// One of the user's templates waiting for the user to confirm its deletion.
    delete: Option<usize>,
    /// What the last template action did, when it went well.
    notice: String,
    /// The template to select when the templates are read again (after an installation or
    /// Save as template).
    pub(super) select_after: Option<String>,
    /// Which templates the window lists.
    filter: Filter,
    /// The search over name, description, category and highlights.
    search: String,
    /// The featured template shown in the slideshow, and when it came (egui time).
    slide: usize,
    slide_shown: f64,
    /// The ids of the favorite templates, read from `.studio` the first time.
    favorites: Option<Vec<String>>,
}

/// Which templates the start window lists.
#[derive(Clone, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Favorites,
    Mine,
    Category(String),
}

/// Where the favorite templates are kept, one id per line.
/// The template a closed start window gives.
const EMPTY: &str = "org.procerion.empty";
fn favorites() -> std::path::PathBuf {
    plc_studio::state::path("favorite-templates")
}
/// The slideshow when no template is marked `featured`.
const FEATURED: [&str; 3] = ["org.procerion.runtime-starter", "org.procerion.cnc-starter", "org.procerion.building-starter"];
/// How long a featured template stays before the next one comes.
const SLIDE_SECONDS: f64 = 8.0;
/// How long the next picture takes to fade in.
const FADE_SECONDS: f64 = 0.4;

/// A picture cropped to fill `rect`.
fn paint_texture(ui: &egui::Ui, texture: &egui::TextureHandle, rect: egui::Rect, tint: Color32, corners: egui::CornerRadius) {
    let scale = (rect.width() / texture.size_vec2().x).max(rect.height() / texture.size_vec2().y);
    let visible = rect.size() / (texture.size_vec2() * scale);
    let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), visible);
    egui::Image::from_texture(egui::load::SizedTexture::from_handle(texture))
        .uv(uv)
        .corner_radius(corners)
        .tint(tint)
        .paint_at(ui, rect);
}

/// A small rounded label on a template card.
/// The window width from which the recent projects stand at the right.
const RECENT_FROM: f32 = 1060.0;

fn badge(ui: &mut egui::Ui, text: &str) {
    // A wrapping row does not know a frame's width beforehand: break the line here.
    let font = egui::TextStyle::Small.resolve(ui.style());
    let width = ui.painter().layout_no_wrap(text.to_owned(), font, theme::accent()).size().x + 12.0;
    if width > ui.available_size_before_wrap().x {
        ui.end_row();
    }
    egui::Frame::new()
        .fill(theme::toolbar())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).small().color(theme::accent())).extend())
        });
}

/// A five-pointed star, filled or as an outline.
fn paint_star(painter: &egui::Painter, center: egui::Pos2, radius: f32, filled: bool, color: Color32) {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            let r = if i % 2 == 0 { radius } else { radius * 0.45 };
            center + egui::vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    if filled {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, color);
        for point in &points {
            mesh.colored_vertex(*point, color);
        }
        for i in 0..10u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
        }
        painter.add(mesh);
    }
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.4_f32, color)));
}

fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
enum Action {
    None,
    Open,
    Recent(PathBuf),
    Continue,
    Library,
    Create,
    /// The window was closed: back to the project, or an empty project when there is none.
    Close,
}

impl StartScreen {
    fn navigation_background(&mut self, ui: &egui::Ui) {
        if !self.loaded && self.navigation_image.is_none(){ui.painter().rect_filled(ui.max_rect(),0,theme::panel());return;}
        let image = self.navigation_image.get_or_insert_with(|| {
            let rgba = image::load_from_memory(include_bytes!("../assets/start-navigation.png"))
                .map_err(|error| error.to_string())?
                .into_rgba8();
            Ok(ui.ctx().load_texture(
                "start-navigation-background",
                egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    &rgba,
                ),
                Default::default(),
            ))
        });
        if let Ok(image) = image {
            let rect = ui.max_rect();
            let scale =
                (rect.width() / image.size_vec2().x).max(rect.height() / image.size_vec2().y);
            let visible = rect.size() / (image.size_vec2() * scale);
            // Cover the menu without stretching; keep the pipework at the left/bottom.
            let uv = egui::Rect::from_min_max(
                egui::pos2(0.0, 1.0 - visible.y),
                egui::pos2(visible.x, 1.0),
            );
            ui.painter().image(image.id(), rect, uv, Color32::WHITE);
            ui.painter()
                .rect_filled(rect, 0, theme::panel().gamma_multiply(if theme::light() { 0.96 } else { 0.84 }));
        }
    }
    /// A flat row as in the project tree: the text, and a count at the right.
    fn navigation_button(
        ui: &mut egui::Ui,
        text: &str,
        count: Option<usize>,
        selected: bool,
        enabled: bool,
    ) -> egui::Response {
        ui.add_enabled_ui(enabled, |ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, text));
            if selected {
                ui.painter().rect_filled(rect, 4, theme::selection());
                let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
                ui.painter().rect_filled(bar, 1, theme::accent());
            } else if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 4, theme::text().gamma_multiply(0.08));
            }
            let mut room = rect.width() - 20.0;
            if let Some(count) = count {
                let count = ui.painter().text(
                    egui::pos2(rect.right() - 10.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    count,
                    egui::FontId::proportional(12.0),
                    theme::muted(),
                );
                room -= count.width() + 8.0;
            }
            let mut job = egui::text::LayoutJob::simple(text.to_owned(), egui::FontId::proportional(14.0), theme::text(), room);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = ui.fonts(|fonts| fonts.layout_job(job));
            let cut = galley.elided;
            ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if cut { response.on_hover_text(text) } else { response }
        })
        .inner
    }
    fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
        // `add_sized` centres the text, which a least size alone does not.
        let label = crate::i18n::tr(text);
        let width = ui.painter().layout_no_wrap(label.to_owned(), egui::TextStyle::Button.resolve(ui.style()), theme::text()).size().x;
        let response = ui.add_sized(
            [width + 28.0, 34.0],
            egui::Button::new(RichText::new(label).color(theme::on_accent()).strong()).fill(theme::accent()),
        );
        if response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(
                response.rect,
                3,
                Stroke::new(1.0_f32, Color32::from_rgb(255, 204, 125)),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
    fn card_hover(ui: &egui::Ui, response: &egui::Response, selected: bool) {
        if response.enabled() && (response.hovered() || response.has_focus()) {
            ui.painter().rect_filled(
                response.rect,
                7,
                Color32::from_rgba_unmultiplied(136, 169, 197, 10),
            );
            ui.painter().rect_stroke(
                response.rect,
                7,
                Stroke::new(
                    1.0_f32,
                    if selected || response.has_focus() {
                        theme::accent()
                    } else {
                        Color32::from_rgb(102, 125, 145)
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
    pub(super) fn begin_loading(&mut self,ctx:&egui::Context){
        self.loader=Some(crate::template_loading::Loader::start(ctx.clone(),crate::user_templates::roots()));
        self.loaded=false;self.templates.clear();self.errors.clear();self.pictures.clear();self.choices=None;self.selected=0;self.step=None;self.reveal_details=false;self.show_details=false;
        self.progress=Some((crate::i18n::tr("Loading templates…").into(),0,0));
    }
    pub(super) fn poll_loading(&mut self,ctx:&egui::Context){
        if self.loader.is_none(){return;}
        for _ in 0..4 {
            let event=match self.loader.as_ref().unwrap().next(){Ok(e)=>e,Err(std::sync::mpsc::TryRecvError::Empty)=>break,Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.loader=None;self.loaded=true;self.errors.push("Template loader stopped unexpectedly".into());break;}};
            match event {
                crate::template_loading::Event::Progress(label,done,total)=>self.progress=Some((label,done,total)),
                crate::template_loading::Event::Navigation(image)=>self.navigation_image=Some(Ok(ctx.load_texture("start-navigation-background",image,Default::default()))),
                crate::template_loading::Event::Picture(path,image)=>{self.pictures.insert(path.clone(),image.map(|image|ctx.load_texture(path.display().to_string(),image,Default::default())));},
                crate::template_loading::Event::Done(templates,errors)=>{self.templates=templates;self.errors=errors;self.choices=self.templates.first().map(|t|Choices::defaults(&t.manifest));self.loaded=true;self.loader=None;self.progress=None;
                    if let Some(index)=self.select_after.take().and_then(|id|self.templates.iter().position(|t|t.manifest.id==id)){self.select(index);}
                    break;}
            }
            ctx.request_repaint();
        }
    }
    pub(super) fn loading_status(&self)->(String,usize,usize,bool){let(s,d,t)=self.progress.clone().unwrap_or(("Ready".into(),1,1));(s,d,t,self.loaded)}
    pub(super) fn ensure_loading(&mut self,ctx:&egui::Context){if !self.loaded&&self.loader.is_none(){self.begin_loading(ctx);}self.poll_loading(ctx);}
    fn reload(&mut self) {
        (self.templates, self.errors) = project_templates::discover_all(&crate::user_templates::roots(), |_, _| {});
        self.selected = 0;
        self.reveal_details = false;
        self.step = None;
        self.choices = self
            .templates
            .first()
            .map(|t| Choices::defaults(&t.manifest));
        self.loaded = true;
        self.pictures.clear();
    }
    /// The texture of a template picture, read once.
    fn texture(
        &mut self,
        ctx: &egui::Context,
        template: &Template,
        asset: Option<&str>,
    ) -> Option<Result<egui::TextureHandle, String>> {
        asset.map(|asset| template.asset(asset)).map(|path| {
            path.and_then(|path| {
                self.pictures
                    .entry(path.clone())
                    .or_insert_with(|| {
                        if std::fs::metadata(&path).map_err(|e| e.to_string())?.len()
                            > 8 * 1024 * 1024
                        {
                            return Err("Image exceeds 8 MiB".into());
                        }
                        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                        if bytes.len() > 8 * 1024 * 1024 {
                            return Err("Image exceeds 8 MiB".into());
                        }
                        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
                            .with_guessed_format()
                            .map_err(|e| e.to_string())?;
                        let (width, height) =
                            reader.into_dimensions().map_err(|e| e.to_string())?;
                        if width > 4096 || height > 4096 {
                            return Err("Image exceeds 4096 × 4096".into());
                        }
                        let rgba = image::load_from_memory(&bytes)
                            .map_err(|e| e.to_string())?
                            .into_rgba8();
                        Ok(ctx.load_texture(
                            path.display().to_string(),
                            egui::ColorImage::from_rgba_unmultiplied(
                                [width as usize, height as usize],
                                &rgba,
                            ),
                            Default::default(),
                        ))
                    })
                    .as_ref()
                    .map(Clone::clone)
                    .map_err(Clone::clone)
            })
        })
    }
    fn picture(
        &mut self,
        ui: &mut egui::Ui,
        template: &Template,
        asset: Option<&str>,
        size: egui::Vec2,
    ) {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        if let Some(error) = self.paint_picture(ui, template, asset, rect, 1.0, 6.into()) {
            response.on_hover_text(crate::i18n::format("Picture unavailable: {}", &[&error]));
        }
    }
    /// Paints a template's picture over `rect`, cropped to fill it, or a drawn stand-in when the
    /// template has none. `alpha` fades the picture in. Gives the error when the picture could
    /// not be read.
    fn paint_picture(
        &mut self,
        ui: &egui::Ui,
        template: &Template,
        asset: Option<&str>,
        rect: egui::Rect,
        alpha: f32,
        corners: egui::CornerRadius,
    ) -> Option<String> {
        let texture = self.texture(ui.ctx(), template, asset);
        if let Some(Ok(texture)) = texture.as_ref() {
            paint_texture(ui, texture, rect, Color32::WHITE.gamma_multiply(alpha), corners);
            return None;
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, corners, theme::toolbar());
        // A soft band of the accent colour, so a template without a picture still has a face.
        let mut glow = egui::Mesh::default();
        let accent = theme::accent().gamma_multiply(0.28 * alpha);
        glow.colored_vertex(rect.left_top(), accent);
        glow.colored_vertex(rect.right_top(), Color32::TRANSPARENT);
        glow.colored_vertex(rect.right_bottom(), Color32::TRANSPARENT);
        glow.colored_vertex(rect.left_bottom(), accent.gamma_multiply(0.4));
        glow.add_triangle(0, 1, 2);
        glow.add_triangle(0, 2, 3);
        painter.add(glow);
        let side = (rect.height() * 0.32).clamp(32.0, 72.0);
        icons::paint(
            ui,
            egui::Rect::from_center_size(rect.center(), egui::vec2(side, side)),
            if !template.manifest.hardware.is_empty() {
                Icon::Device
            } else if !template.manifest.libraries.is_empty() {
                Icon::Library
            } else {
                Icon::Project
            },
        );
        for offset in [-1.0, 1.0] {
            let y = rect.center().y + offset * side * 0.42;
            for (from, to) in [
                (rect.left() + 12.0, rect.center().x - side * 0.75),
                (rect.center().x + side * 0.75, rect.right() - 12.0),
            ] {
                painter.line_segment(
                    [egui::pos2(from, y), egui::pos2(to, y)],
                    Stroke::new(1.0_f32, Color32::from_rgb(67, 105, 124)),
                );
            }
        }
        match texture {
            Some(Err(error)) => Some(error),
            _ => None,
        }
    }
    pub(super) fn preview_args(&mut self, args: &[String]) {
        if let Some(id) = args
            .windows(2)
            .find(|a| a[0] == "--preview-start-template")
            .map(|a| &a[1])
        {
            self.reload();
            if let Some(index) = self.templates.iter().position(|t| &t.manifest.id == id) {
                self.select(index);
                self.step = args
                    .windows(2)
                    .find(|a| a[0] == "--preview-start-step")
                    .and_then(|a| a[1].parse::<usize>().ok())
                    .map(|step| step.min(self.templates[index].manifest.steps.len()));
            }
        }
    }
    /// The templates as a window over the workspace (Studio 0.999.264): navigation to the left,
    /// recent projects to the right, the featured templates as a slideshow and every template
    /// as a card below it.
    fn show(
        &mut self,
        ctx: &egui::Context,
        can_continue: bool,
        project_message: &str,
        models: &[plc_catalog::AvailableModel],
    ) -> Action {
        self.ensure_loading(ctx);
        let mut action = Action::None;
        let screen = ctx.screen_rect().size();
        let size = egui::vec2(
            (screen.x - 64.0).min(1240.0).max((screen.x - 16.0).min(640.0)),
            (screen.y - 64.0).min(860.0).max((screen.y - 16.0).min(480.0)),
        );
        egui::Modal::new(egui::Id::new("start-templates"))
            .frame(
                egui::Frame::new()
                    .fill(theme::editor())
                    .stroke(Stroke::new(1.0_f32, theme::border()))
                    .corner_radius(12),
            )
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                self.contents(ui, size.x, can_continue, project_message, models, &mut action);
            });
        if self.install.is_none()
            && self.delete.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if !self.search.is_empty() {
                self.search.clear();
            } else if self.step.is_some() || self.show_details {
                self.step = None;
                self.show_details = false;
            } else {
                action = Action::Close;
            }
        }
        self.package_windows(ctx);
        action
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        can_continue: bool,
        project_message: &str,
        models: &[plc_catalog::AvailableModel],
        action: &mut Action,
    ) {
        let ctx = ui.ctx().clone();
        egui::TopBottomPanel::top("start-head")
            .frame(
                egui::Frame::new()
                    .fill(theme::header())
                    .corner_radius(egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if !crate::branding::logo(ui, 26.0) {
                        icons::icon(ui, Icon::Catalog);
                        ui.strong(crate::branding::company());
                    }
                    ui.label(RichText::new("Logic Studio").color(theme::muted()));
                    ui.separator();
                    ui.label(
                        RichText::new(if self.step.is_some() {
                            crate::i18n::tr("Project setup")
                        } else {
                            crate::i18n::tr("Start")
                        })
                        .size(20.0)
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close = ui
                            .add(egui::Button::new(RichText::new("×").size(20.0)).frame(false))
                            .on_hover_text(crate::i18n::tr(if can_continue {
                                "Close and go back to the project"
                            } else {
                                "Close and start with an empty project"
                            }));
                        if close.clicked() {
                            *action = Action::Close;
                        }
                        ui.add_space(10.0);
                        if self.step.is_none() && !self.show_details {
                            ui.add(
                                crate::theme::field(&mut self.search)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("Search templates")))
                                    .desired_width(240.0),
                            );
                        }
                    });
                });
            });
        egui::TopBottomPanel::bottom("start-foot")
            .frame(
                egui::Frame::new()
                    .fill(theme::header())
                    .corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 })
                    .inner_margin(egui::Margin::symmetric(16, 5)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::theme::note(ui, concat!("Procerion Logic Studio · v", env!("CARGO_PKG_VERSION")));
                    if !project_message.is_empty() {
                        ui.separator();
                        ui.add(egui::Label::new(RichText::new(project_message).small()).truncate())
                            .on_hover_text(project_message);
                    }
                });
            });
        egui::SidePanel::left("start-navigation")
            .exact_width(224.0)
            .resizable(false)
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                self.navigation_background(ui);
                egui::ScrollArea::vertical().id_salt("start-navigation-scroll").show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(10)
                        .show(ui, |ui| self.navigation(ui, &ctx, can_continue, width >= RECENT_FROM, action));
                });
            });
        if width >= RECENT_FROM {
            egui::SidePanel::right("start-recent")
                .exact_width(270.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(12, 0)))
                .show_inside(ui, |ui| {
                    if let Some(request) = crate::start_recent::show(ui) {
                        *action = match request {
                            crate::start_recent::Request::Open => Action::Open,
                            crate::start_recent::Request::Project(path) => Action::Recent(path),
                        };
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::editor()).inner_margin(18))
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("start-content")
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        if !self.loaded {
                            let (label, done, total, _) = self.loading_status();
                            ui.heading(crate::i18n::tr("Loading templates…"));
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(&label);
                            });
                            if total > 0 {
                                ui.add(egui::ProgressBar::new(done as f32 / total as f32).text(format!("{done} / {total}")));
                            }
                            ui.label(crate::i18n::tr("You can open an existing project while templates load."));
                            return;
                        }
                        if self.step.is_some() || self.show_details {
                            self.details(ui, models, action);
                        } else {
                            self.browse(ui, models, action);
                        }
                        if !self.notice.is_empty() {
                            ui.colored_label(theme::accent(), &self.notice);
                        }
                        if !self.message.is_empty() {
                            ui.colored_label(crate::theme::error(), &self.message);
                        }
                        for error in &self.errors {
                            ui.colored_label(crate::theme::error(), error);
                        }
                    });
            });
    }

    fn navigation(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        can_continue: bool,
        recent_shown: bool,
        action: &mut Action,
    ) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let caption = |ui: &mut egui::Ui, text: &str| {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                theme::note(ui, crate::i18n::tr(text));
            });
        };
        caption(ui, "Templates");
        let favorites = self.favorite_ids().to_vec();
        let mine = self.templates.iter().filter(|t| t.origin == project_templates::Origin::User).count();
        let mut entries = vec![
            (Filter::All, crate::i18n::tr("All templates").to_owned(), self.templates.len()),
            (
                Filter::Favorites,
                crate::i18n::tr("Favorites").to_owned(),
                self.templates.iter().filter(|t| favorites.contains(&t.manifest.id)).count(),
            ),
        ];
        if mine > 0 {
            entries.push((Filter::Mine, crate::i18n::tr("My templates").to_owned(), mine));
        }
        for category in self.categories() {
            let count = self.templates.iter().filter(|t| t.manifest.category.trim() == category).count();
            let label = self
                .templates
                .iter()
                .find(|t| t.manifest.category.trim() == category)
                .map_or_else(|| crate::i18n::tr(&category).to_owned(), |t| t.manifest.category_in(crate::i18n::code()).to_owned());
            entries.push((Filter::Category(category.clone()), label, count));
        }
        for (filter, label, count) in entries {
            let selected = self.filter == filter && self.step.is_none() && !self.show_details;
            if Self::navigation_button(ui, &label, Some(count), selected, self.loaded).clicked() {
                self.filter = filter;
                self.step = None;
                self.show_details = false;
            }
        }
        ui.add_space(14.0);
        caption(ui, "Project");
        // Beside the recent projects there is a button for it already.
        if !recent_shown && Self::navigation_button(ui, crate::i18n::tr("Open project…"), None, false, true).clicked() {
            *action = Action::Open;
        }
        if can_continue
            && Self::navigation_button(ui, crate::i18n::tr("Back to workspace"), None, false, true).clicked()
        {
            *action = Action::Continue;
        }
        if Self::navigation_button(ui, crate::i18n::tr("Enhetsbeskrivelser"), None, false, true).clicked() {
            *action = Action::Library;
        }
        ui.add_space(14.0);
        caption(ui, "Template files");
        if Self::navigation_button(ui, crate::i18n::tr("Load template…"), None, false, self.loaded)
            .on_hover_text(crate::i18n::tr("Select a template.toml file; resources stay in its folder"))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Project template", &["toml"])
                .pick_file()
            {
                match Template::load(&path) {
                    Ok(template) => {
                        let index = match self.templates.iter().position(|t| t.manifest.id == template.manifest.id) {
                            Some(index) => {
                                self.templates[index] = template;
                                index
                            }
                            None => {
                                self.templates.push(template);
                                self.templates.len() - 1
                            }
                        };
                        self.select(index);
                    }
                    Err(error) => self.message = error,
                }
            }
        }
        if Self::navigation_button(ui, crate::i18n::tr("Install template…"), None, false, self.loaded)
            .on_hover_text(crate::i18n::tr("Install a template package (.procerion-template) into your template folder"))
            .clicked()
        {
            self.choose_package();
        }
        if Self::navigation_button(ui, crate::i18n::tr("Reload templates"), None, false, true).clicked() {
            self.begin_loading(ctx);
        }
        if let Some(folder) = crate::user_templates::folder() {
            if Self::navigation_button(ui, crate::i18n::tr("My template folder"), None, false, true)
                .on_hover_text(folder.display().to_string())
                .clicked()
            {
                if let Err(error) = crate::user_templates::reveal(&folder) {
                    self.message = error;
                }
            }
        }
    }

    /// The featured slideshow, the favorites and the templates the navigation and the search
    /// let through.
    fn browse(
        &mut self,
        ui: &mut egui::Ui,
        models: &[plc_catalog::AvailableModel],
        action: &mut Action,
    ) {
        let search = self.search.trim().to_lowercase();
        let favorites = self.favorite_ids().to_vec();
        if self.filter == Filter::All && search.is_empty() {
            let featured = self.featured();
            self.hero(ui, &featured, models, action);
            let shown: Vec<usize> = (0..self.templates.len())
                .filter(|&i| favorites.contains(&self.templates[i].manifest.id))
                .collect();
            if !shown.is_empty() {
                ui.add_space(16.0);
                Self::section(ui, crate::i18n::tr("Favorites"), shown.len());
                self.template_cards(ui, &shown, "favorites");
            }
        }
        let shown: Vec<usize> = (0..self.templates.len())
            .filter(|&i| self.shows(i, &favorites, &search))
            .collect();
        ui.add_space(16.0);
        let title = match &self.filter {
            Filter::All => crate::i18n::tr("All templates").to_owned(),
            Filter::Favorites => crate::i18n::tr("Favorites").to_owned(),
            Filter::Mine => crate::i18n::tr("My templates").to_owned(),
            Filter::Category(category) => self
                .templates
                .iter()
                .find(|t| t.manifest.category.trim() == category)
                .map_or_else(|| crate::i18n::tr(category).to_owned(), |t| t.manifest.category_in(crate::i18n::code()).to_owned()),
        };
        Self::section(ui, &title, shown.len());
        if shown.is_empty() {
            ui.weak(crate::i18n::tr(if !search.is_empty() {
                "No templates match the search."
            } else if self.filter == Filter::Favorites {
                "Mark a template with the star to keep it here."
            } else {
                "No templates found. Load a template file or add a folder under templates/."
            }));
        } else {
            self.template_cards(ui, &shown, "shown");
        }
    }

    fn section(ui: &mut egui::Ui, title: &str, count: usize) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(19.0).strong());
            ui.label(RichText::new(count.to_string()).small().color(theme::muted()));
        });
        ui.add_space(6.0);
    }

    /// Whether the template at `index` is let through by the navigation and the search
    /// (lower case).
    fn shows(&self, index: usize, favorites: &[String], search: &str) -> bool {
        let template = &self.templates[index];
        let manifest = &template.manifest;
        let chosen = match &self.filter {
            Filter::All => true,
            Filter::Favorites => favorites.contains(&manifest.id),
            Filter::Mine => template.origin == project_templates::Origin::User,
            Filter::Category(category) => manifest.category.trim() == category,
        };
        chosen && (search.is_empty() || manifest.matches(search, crate::i18n::code()))
    }

    /// The templates of the slideshow: those marked `featured` in order, otherwise the old
    /// three.
    fn featured(&self) -> Vec<usize> {
        let mut featured: Vec<usize> = (0..self.templates.len())
            .filter(|&i| self.templates[i].manifest.featured.is_some())
            .collect();
        featured.sort_by_key(|&i| self.templates[i].manifest.featured);
        if featured.is_empty() {
            featured = FEATURED
                .iter()
                .filter_map(|id| self.templates.iter().position(|t| t.manifest.id == *id))
                .collect();
        }
        featured
    }

    /// One featured template at a time, changing by itself every few seconds (not while the
    /// pointer is over it), with arrows and dots to move between them.
    fn hero(
        &mut self,
        ui: &mut egui::Ui,
        featured: &[usize],
        models: &[plc_catalog::AvailableModel],
        action: &mut Action,
    ) {
        if featured.is_empty() {
            return;
        }
        let count = featured.len();
        self.slide %= count;
        let now = ui.input(|i| i.time);
        if self.slide_shown <= 0.0 || self.slide_shown > now {
            self.slide_shown = now;
        }
        let width = ui.available_width();
        let wide = width > 700.0;
        let height = if wide { 270.0 } else { 380.0 };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        if count > 1 {
            if ui.rect_contains_pointer(rect) {
                self.slide_shown = self.slide_shown.max(now - SLIDE_SECONDS + 3.0);
            } else if now - self.slide_shown >= SLIDE_SECONDS {
                self.slide = (self.slide + 1) % count;
                self.slide_shown = now;
            }
        }
        let age = now - self.slide_shown;
        if age < FADE_SECONDS {
            ui.ctx().request_repaint();
        } else if count > 1 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((SLIDE_SECONDS - age).max(0.1)));
        }
        let index = featured[self.slide];
        let template = self.templates[index].clone();
        let manifest = &template.manifest;
        ui.painter().rect_filled(rect, 12, theme::panel());
        let picture = if wide {
            egui::Rect::from_min_size(rect.min, egui::vec2((width * 0.42).min(540.0), height))
        } else {
            egui::Rect::from_min_size(rect.min, egui::vec2(width, 160.0))
        };
        let corners = if wide {
            egui::CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 }
        } else {
            egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }
        };
        let fade = (age / FADE_SECONDS).clamp(0.0, 1.0) as f32;
        // A template without a picture of its own gets the plant behind the navigation.
        match (&manifest.cover_image, &self.navigation_image) {
            (None, Some(Ok(plant))) => paint_texture(ui, plant, picture, Color32::WHITE.gamma_multiply(fade), corners),
            _ => {
                self.paint_picture(ui, &template, manifest.cover_image.as_deref(), picture, fade, corners);
            }
        }
        ui.painter().rect_stroke(rect, 12, Stroke::new(1.0_f32, theme::accent()), egui::StrokeKind::Inside);
        let text = if wide {
            egui::Rect::from_min_max(
                egui::pos2(picture.right() + 22.0, rect.top() + 18.0),
                egui::pos2(rect.right() - 52.0, rect.bottom() - 14.0),
            )
        } else {
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + 18.0, picture.bottom() + 12.0),
                egui::pos2(rect.right() - 18.0, rect.bottom() - 12.0),
            )
        };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(text);
        child.label(RichText::new(crate::i18n::tr("Featured")).small().strong().color(theme::accent()));
        let language = crate::i18n::code();
        child.label(RichText::new(manifest.name_in(language)).size(26.0).strong().color(theme::text()));
        if !manifest.category.trim().is_empty() {
            child.label(RichText::new(manifest.category_in(language)).small().color(theme::muted()));
        }
        child.add_space(6.0);
        child.add(egui::Label::new(manifest.description_in(language)).wrap());
        child.add_space(4.0);
        for highlight in manifest.highlights_in(language).iter().take(if wide { 3 } else { 2 }) {
            child.label(RichText::new(format!("•  {highlight}")).small());
        }
        child.add_space(10.0);
        let id = manifest.id.clone();
        let favorite = self.favorite_ids().contains(&id);
        child.horizontal_wrapped(|ui| {
            if Self::primary_button(ui, crate::i18n::tr("Start with this template ›")).clicked() {
                self.start_template(index, models, action);
            }
            if ui.button(crate::i18n::tr("Details")).clicked() {
                self.select(index);
            }
            if Self::star_button(ui, favorite).clicked() {
                self.toggle_favorite(&id);
            }
        });
        if count > 1 {
            let y = if wide { rect.center().y } else { picture.center().y };
            for (forward, x) in [(false, rect.left() + 24.0), (true, rect.right() - 24.0)] {
                let arrow = egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(34.0, 34.0));
                let response = ui
                    .interact(arrow, ui.id().with(("start-slide", forward)), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(crate::i18n::tr(if forward { "Next" } else { "Previous" }));
                let painter = ui.painter();
                painter.circle_filled(
                    arrow.center(),
                    17.0,
                    Color32::from_black_alpha(if response.hovered() { 200 } else { 120 }),
                );
                let center = arrow.center();
                let side = if forward { 1.0 } else { -1.0 };
                painter.add(egui::Shape::line(
                    vec![
                        center + egui::vec2(-4.0 * side, -7.0),
                        center + egui::vec2(4.0 * side, 0.0),
                        center + egui::vec2(-4.0 * side, 7.0),
                    ],
                    Stroke::new(2.5_f32, Color32::WHITE),
                ));
                if response.clicked() {
                    self.slide = if forward { (self.slide + 1) % count } else { (self.slide + count - 1) % count };
                    self.slide_shown = now;
                }
            }
            ui.add_space(8.0);
            let (dots, _) = ui.allocate_exact_size(egui::vec2(width, 12.0), egui::Sense::hover());
            let spacing = 18.0;
            let first = dots.center().x - spacing * (count as f32 - 1.0) / 2.0;
            for (dot, &template) in featured.iter().enumerate() {
                let center = egui::pos2(first + spacing * dot as f32, dots.center().y);
                let name = self.templates[template].manifest.name_in(crate::i18n::code()).to_owned();
                let response = ui
                    .interact(
                        egui::Rect::from_center_size(center, egui::vec2(16.0, 16.0)),
                        ui.id().with(("start-dot", dot)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name);
                let color = if dot == self.slide {
                    theme::accent()
                } else if response.hovered() {
                    theme::text()
                } else {
                    theme::muted()
                };
                ui.painter().circle_filled(center, if dot == self.slide { 5.0 } else { 3.5 }, color);
                if response.clicked() {
                    self.slide = dot;
                    self.slide_shown = now;
                }
            }
        }
    }

    /// Starts from a template straight away: the setup when it has steps, otherwise the project
    /// is made at once when nothing is missing (then the details say what is).
    fn start_template(
        &mut self,
        index: usize,
        models: &[plc_catalog::AvailableModel],
        action: &mut Action,
    ) {
        self.select(index);
        if !self.templates[index].manifest.steps.is_empty() {
            self.step = Some(0);
        } else if crate::template_setup::target_issues(&self.templates[index], self.choices.as_ref().unwrap(), models)
            .is_empty()
        {
            *action = Action::Create;
        }
    }

    /// The chosen template: its picture, what it holds and its setup.
    fn details(
        &mut self,
        ui: &mut egui::Ui,
        models: &[plc_catalog::AvailableModel],
        action: &mut Action,
    ) {
        if std::mem::take(&mut self.reveal_details) {
            ui.scroll_to_cursor(Some(egui::Align::Min));
        }
        if ui.link(crate::i18n::tr("‹ All templates")).clicked() {
            self.step = None;
            self.show_details = false;
            return;
        }
        let Some(template) = self.templates.get(self.selected).cloned() else {
            self.step = None;
            self.show_details = false;
            return;
        };
        let m = &template.manifest;
        ui.add_space(8.0);
        if self.step.is_none() {
            self.picture(ui, &template, m.cover_image.as_deref(), egui::vec2(ui.available_width(), 210.0));
            ui.add_space(10.0);
        }
        egui::Frame::new().fill(theme::panel()).stroke(Stroke::new(1.0_f32, theme::border())).corner_radius(8).inner_margin(16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let language = crate::i18n::code();
            ui.colored_label(theme::accent(), RichText::new(m.name_in(language)).size(21.0).strong());
            ui.label(m.description_in(language));
            if m.project.is_none() {
                ui.weak(crate::i18n::tr("Choose the resources for your new project."));
            }
            ui.separator();
            if let Some(step) = self.step {
                ui.horizontal_wrapped(|ui| {
                    for index in 0..m.steps.len() {
                        let (title, _) = m.step_in(index, language);
                        if ui.selectable_label(index == step, format!("{}  {}", index + 1, title)).clicked() { self.step = Some(index); }
                        ui.label("›");
                    }
                    if ui.selectable_label(step == m.steps.len(), crate::i18n::tr("Review & create")).clicked() { self.step = Some(m.steps.len()); }
                });
                ui.separator();
                if let Some(s) = m.steps.get(step) {
                    let (title, description) = m.step_in(step, language);
                    ui.heading(title);
                    ui.label(description);
                    if let Some(image) = s.image.as_deref() { self.picture(ui, &template, Some(image), egui::vec2(ui.available_width().min(500.0), 150.0)); }
                    crate::template_setup::selection(ui, &template, self.choices.as_mut().unwrap(), step, models);
                } else {
                    ui.strong(crate::i18n::tr("Review project contents"));
                    crate::template_setup::summary(ui, &template, self.choices.as_ref().unwrap());
                }
                ui.add_space(16.0);
                let missing = crate::template_setup::target_issues(&template, self.choices.as_ref().unwrap(), models);
                let ready = if step == m.steps.len() { crate::template_setup::readiness(ui, &missing) } else { true };
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Back")).clicked() { self.step = step.checked_sub(1); if self.step.is_none() {self.show_details=false;} }
                    if ui.button(crate::i18n::tr("Cancel setup")).clicked() { self.step = None; self.show_details=false; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if step < m.steps.len() {
                        if ui.add_enabled_ui(ready, |ui| Self::primary_button(ui,"Next step ›")).inner.clicked() { self.step = Some(step + 1); }
                    } else if ui.add_enabled_ui(ready, |ui| Self::primary_button(ui, "Create project")).inner.clicked() { *action = Action::Create; }
                    });
                });
            } else {
                crate::template_setup::summary(ui, &template, self.choices.as_ref().unwrap());
                ui.add_space(15.0);
                let button = if m.steps.is_empty() { "Create project" } else { "Configure project ›" };
                let missing = crate::template_setup::target_issues(&template, self.choices.as_ref().unwrap(), models);
                let ready = if m.steps.is_empty() { crate::template_setup::readiness(ui, &missing) } else { true };
                if ui.add_enabled_ui(ready, |ui| Self::primary_button(ui, button)).inner.clicked() {
                    if m.steps.is_empty() { *action = Action::Create; } else { self.step = Some(0); }
                }
            }
            crate::theme::note(ui, crate::i18n::tr("Library sources are copied into the project and saved with it. Device packages must already be installed."));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let favorite = self.favorite_ids().contains(&m.id);
                if Self::star_button(ui, favorite).clicked() {
                    self.toggle_favorite(&m.id);
                }
                if ui.button(crate::i18n::tr("Export template…"))
                    .on_hover_text(crate::i18n::tr("Save the template as one file (.procerion-template) to send to another Procerion user"))
                    .clicked()
                {
                    self.export_template(&template);
                }
                if template.origin == project_templates::Origin::User {
                    if ui.button(crate::i18n::tr("Show in folder")).clicked() {
                        if let Err(error) = crate::user_templates::reveal(&template.root) {
                            self.message = error;
                        }
                    }
                    if ui.button(crate::i18n::tr("Delete template…")).clicked() {
                        self.delete = Some(self.selected);
                    }
                }
            });
        });
    }

    /// The ids of the templates marked as favorites, read once from `.studio`.
    fn favorite_ids(&mut self) -> &[String] {
        self.favorites.get_or_insert_with(|| {
            std::fs::read_to_string(favorites())
                .map(|text| {
                    text.lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    fn toggle_favorite(&mut self, id: &str) {
        let mut list = self.favorite_ids().to_vec();
        match list.iter().position(|favorite| favorite == id) {
            Some(index) => {
                list.remove(index);
            }
            None => list.push(id.to_owned()),
        }
        if let Err(error) = plc_studio::state::create().and_then(|_| std::fs::write(favorites(), list.join("\n"))) {
            self.message = crate::i18n::format("The favorites could not be saved: {}", &[&error.to_string()]);
        }
        self.favorites = Some(list);
    }

    /// A button with a star that is filled for a favorite.
    fn star_button(ui: &mut egui::Ui, favorite: bool) -> egui::Response {
        let response = ui
            .add(egui::Button::new("").min_size(egui::vec2(30.0, 28.0)))
            .on_hover_text(crate::i18n::tr(if favorite { "Remove from favorites" } else { "Add to favorites" }));
        paint_star(
            ui.painter(),
            response.rect.center(),
            8.0,
            favorite,
            if favorite { theme::accent() } else { theme::text() },
        );
        response
    }

    /// The categories of the templates, for Save as template.
    pub(super) fn categories(&self) -> Vec<String> {
        let mut categories: Vec<String> = self.templates.iter().map(|t| t.manifest.category.trim().to_owned()).filter(|c| !c.is_empty()).collect();
        categories.sort();
        categories.dedup();
        categories
    }

    /// The templates are read again the next time the start page shows; then the template with
    /// the id `select` is selected.
    pub(super) fn templates_changed(&mut self, select: Option<String>) {
        self.loaded = false;
        self.loader = None;
        self.select_after = select;
    }

    fn built_in_ids(&self) -> Vec<String> {
        self.templates
            .iter()
            .filter(|t| t.origin == project_templates::Origin::BuiltIn)
            .map(|t| t.manifest.id.clone())
            .collect()
    }

    /// Picks a template package and shows what it holds before it is installed.
    fn choose_package(&mut self) {
        self.message.clear();
        self.notice.clear();
        let Some(path) = rfd::FileDialog::new()
            .add_filter(crate::i18n::tr("Template package"), &[crate::user_templates::EXTENSION])
            .pick_file()
        else {
            return;
        };
        let Some(root) = crate::user_templates::folder() else {
            self.message = crate::i18n::tr("Studio does not know where your template folder is.").into();
            return;
        };
        match crate::user_templates::inspect(&path, &root, &self.built_in_ids()) {
            Ok(seen) => self.install = Some((path, seen)),
            Err(error) => self.message = error,
        }
    }

    fn export_template(&mut self, template: &Template) {
        self.message.clear();
        self.notice.clear();
        let Some(path) = rfd::FileDialog::new()
            .add_filter(crate::i18n::tr("Template package"), &[crate::user_templates::EXTENSION])
            .set_file_name(format!("{}.{}", crate::user_templates::slug(&template.manifest.name), crate::user_templates::EXTENSION))
            .save_file()
        else {
            return;
        };
        match crate::user_templates::export(template, &path) {
            Ok(()) => self.notice = crate::i18n::format("The template is saved as {}.", &[&path.display().to_string()]),
            Err(error) => self.message = error,
        }
    }

    /// The windows that confirm installing a package and deleting one of the user's templates.
    fn package_windows(&mut self, ctx: &egui::Context) {
        let mut reload = false;
        if let Some((path, seen)) = self.install.clone() {
            let mut open = true;
            let mut decided = None;
            let shown = egui::Modal::new(egui::Id::new("start-install-template")).show(ctx, |ui| {
                    ui.heading(crate::i18n::tr("Install template"));
                    ui.set_max_width(460.0);
                    ui.colored_label(theme::accent(), RichText::new(&seen.name).size(19.0).strong());
                    if !seen.category.is_empty() {
                        crate::theme::note(ui, crate::i18n::tr(&seen.category));
                    }
                    ui.label(&seen.description);
                    ui.add_space(6.0);
                    crate::theme::note(ui, crate::i18n::format("{} files, {} · {}", &[
                        &seen.files.to_string(),
                        &size_text(seen.bytes),
                        crate::i18n::tr(if seen.project { "Complete project" } else { "ST sources" }),
                    ]));
                    crate::theme::note(ui, format!("{} · {}", seen.id, path.display()));
                    ui.add_space(6.0);
                    ui.label(crate::i18n::tr("Nothing in the template runs when it is installed. Its programs run on the PLC only when you build and upload them: look through them before you use them on a real plant."));
                    if seen.built_in {
                        ui.colored_label(theme::error(), crate::i18n::tr("A template delivered with Studio has the same id, so this package cannot be installed."));
                    } else if seen.replaces.is_some() {
                        ui.colored_label(theme::warning(), crate::i18n::tr("You already have this template. Installing replaces it."));
                    }
                    ui.add_space(8.0);
                    crate::page::dialog_buttons(ui, |ui| {
                        let label = if seen.replaces.is_some() { "Replace" } else { "Install" };
                        if crate::page::primary(ui, !seen.built_in, crate::i18n::tr(label)).clicked() {
                            decided = Some(true);
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            decided = Some(false);
                        }
                    });
                });
            if shown.should_close() {
                open = false;
            }
            if !open {
                decided = Some(false);
            }
            match decided {
                Some(true) => {
                    self.install = None;
                    match crate::user_templates::folder()
                        .ok_or_else(|| crate::i18n::tr("Studio does not know where your template folder is.").to_owned())
                        .and_then(|root| crate::user_templates::install(&path, &root, &self.built_in_ids(), seen.replaces.is_some()))
                    {
                        Ok(template) => {
                            self.notice = crate::i18n::format("Installed the template {}.", &[&template.manifest.name]);
                            self.select_after = Some(template.manifest.id);
                            reload = true;
                        }
                        Err(error) => self.message = error,
                    }
                }
                Some(false) => self.install = None,
                None => {}
            }
        }
        if let Some(index) = self.delete {
            let Some(template) = self.templates.get(index).cloned() else {
                self.delete = None;
                return;
            };
            let mut open = true;
            let mut decided = None;
            let shown = egui::Modal::new(egui::Id::new("start-delete-template")).show(ctx, |ui| {
                    ui.heading(crate::i18n::tr("Delete template"));
                    ui.set_max_width(460.0);
                    ui.label(crate::i18n::format("Delete the template {} and its folder? Projects made from it are not changed.", &[&template.manifest.name]));
                    crate::theme::note(ui, template.root.display().to_string());
                    ui.add_space(8.0);
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::danger(ui, true, crate::i18n::tr("Delete")).clicked() {
                            decided = Some(true);
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            decided = Some(false);
                        }
                    });
                });
            if shown.should_close() {
                open = false;
            }
            if !open {
                decided = Some(false);
            }
            if let Some(yes) = decided {
                self.delete = None;
                if yes {
                    match crate::user_templates::folder()
                        .ok_or_else(|| crate::i18n::tr("Studio does not know where your template folder is.").to_owned())
                        .and_then(|root| crate::user_templates::delete(&template, &root))
                    {
                        Ok(()) => {
                            self.notice = crate::i18n::format("Deleted the template {}.", &[&template.manifest.name]);
                            self.show_details = false;
                            reload = true;
                        }
                        Err(error) => self.message = error,
                    }
                }
            }
        }
        if reload {
            self.begin_loading(ctx);
        }
    }
    /// A grid of template cards; a click shows the template, the star marks it as a favorite.
    fn template_cards(&mut self, ui: &mut egui::Ui, indices: &[usize], section: &str) {
        let columns = ((ui.available_width() / 215.0) as usize).clamp(1, 5);
        let favorites = self.favorite_ids().to_vec();
        for (number, row) in indices.chunks(columns).enumerate() {
            ui.push_id((section, number), |ui| ui.columns(columns, |uis| {
                for (&index, ui) in row.iter().zip(uis) {
                    let template = self.templates[index].clone();
                    let card = egui::Frame::new().fill(theme::panel()).stroke(Stroke::new(1.0_f32, theme::border())).corner_radius(8).inner_margin(10).show(ui, |ui| {
                        ui.set_min_height(250.0);
                        self.picture(ui, &template, template.manifest.cover_image.as_deref(), egui::vec2(ui.available_width(), 110.0));
                        ui.add_space(6.0);
                        let language = crate::i18n::code();
                        ui.label(RichText::new(template.manifest.name_in(language)).strong().color(theme::text()));
                        ui.horizontal_wrapped(|ui| {
                            if !template.manifest.category.trim().is_empty() {
                                ui.label(RichText::new(template.manifest.category_in(language)).small().color(theme::muted()));
                            }
                            if template.manifest.project.is_some() {
                                badge(ui, crate::i18n::tr("Complete project"));
                            }
                            if template.origin == project_templates::Origin::User {
                                badge(ui, crate::i18n::tr("Mine"));
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(template.manifest.description_in(language)).small()).wrap());
                    });
                    let rect = card.response.rect;
                    let response = ui.interact(rect, ui.id().with(("template-card", section, index)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    Self::card_hover(ui, &response, false);
                    let star = egui::Rect::from_center_size(egui::pos2(rect.right() - 26.0, rect.top() + 26.0), egui::vec2(28.0, 28.0));
                    let favorite = favorites.contains(&template.manifest.id);
                    let star_response = ui
                        .interact(star, ui.id().with(("template-star", section, index)), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::i18n::tr(if favorite { "Remove from favorites" } else { "Add to favorites" }));
                    if favorite || response.hovered() || star_response.hovered() {
                        ui.painter().circle_filled(star.center(), 14.0, Color32::from_black_alpha(if star_response.hovered() { 210 } else { 150 }));
                        paint_star(ui.painter(), star.center(), 8.0, favorite, if favorite { theme::brand() } else { Color32::WHITE });
                    }
                    if star_response.clicked() {
                        self.toggle_favorite(&template.manifest.id);
                    } else if response.clicked() {
                        self.select(index);
                    }
                }
            }));
            ui.add_space(10.0);
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.reveal_details = true;
        self.show_details = true;
        self.choices = Some(Choices::defaults(&self.templates[index].manifest));
        self.message.clear();
    }
}
impl Studio {
    pub(super) fn start_ui(&mut self, ctx: &egui::Context) {
        // Another dialog (unsaved changes, recovery copies) asks first; it would be behind the
        // start window.
        if self.pending_new || self.pending_open.is_some() || self.pending_exit || self.recovery.browser {
            return;
        }
        let models = self.runtimes.models();
        let can_continue = !self.source.is_empty()
            || !self.instances.is_empty()
            || !self.objects.is_empty()
            || self.project_path.is_some();
        let action = self.start.show(ctx, can_continue, &self.project_message, &models);
        match action {
            Action::None => {}
            Action::Open => self.choose_project(),
            Action::Recent(path) => self.pending_open = Some(path),
            Action::Continue => self.start.visible = false,
            Action::Close if can_continue => self.start.visible = false,
            Action::Close => self.start_empty_project(&models),
            Action::Library => {
                self.start.visible = false;
                self.open(Tab::Devices);
            }
            Action::Create => {
                if self.runtime.busy() || self.instances.iter().any(|d| d.runtime.busy()) {
                    self.start.message = "Wait for the current runtime operation to finish.".into();
                } else if let Some(template) = self.start.templates.get(self.start.selected) {
                    match template.prepare(self.start.choices.as_ref().unwrap(), &models) {
                        Ok(prepared) => {
                            self.pending_template = Some(prepared);
                            self.pending_new = true;
                            if !self.has_unsaved_changes() {
                                self.finish_project_change();
                            }
                        }
                        Err(error) => self.start.message = error,
                    }
                }
            }
        }
    }
    /// Closing the start window without a project gives an empty one, as the template Empty
    /// project makes it, not yet changed.
    fn start_empty_project(&mut self, models: &[plc_catalog::AvailableModel]) {
        let empty = self.start.templates.iter().find(|t| t.manifest.id == EMPTY).cloned();
        let Some(template) = empty else {
            self.start.visible = false;
            return;
        };
        match template.prepare(&Choices::defaults(&template.manifest), models) {
            Ok(prepared) => {
                self.apply_project_template(prepared);
                self.project_dirty = false;
                self.dirty_checked = None;
                self.project_message = crate::i18n::tr("New empty project. Use Save As to name and save it.").into();
            }
            Err(error) => {
                self.start.visible = false;
                self.project_message = error;
            }
        }
    }
    /// Adds the template's catalogue libraries to every device that takes ST function blocks,
    /// as the library catalogue's «Add» does. Returns what could not be added.
    fn add_template_catalog(&mut self, catalog: &[project_templates::CatalogLibrary]) -> Vec<String> {
        let mut problems = Vec::new();
        if catalog.is_empty() {
            return problems;
        }
        let packages: Vec<_> = catalog
            .iter()
            .filter_map(|library| {
                crate::library_view::catalogue_package(&catalogue_base(), &library.id, &library.version)
                    .map_err(|error| problems.push(error))
                    .ok()
            })
            .collect();
        let devices: Vec<_> = self.instances.iter().map(|d| (d.id, d.name.clone())).collect();
        let before = self.active_device;
        for (id, name) in devices {
            self.active_device = Some(id);
            for package in &packages {
                // Added already, as another library needed it.
                if self.library_version_in_target(&package.manifest.id).as_deref() == Some(package.manifest.version.as_str()) {
                    continue;
                }
                if let Err(error) = self.add_library_with_requirements(package, &catalogue_base()) {
                    problems.push(format!("{name}: {} {}: {}", package.manifest.name, package.manifest.version, crate::i18n::tr(&error)));
                }
            }
        }
        self.active_device = before;
        problems
    }
    pub(super) fn apply_project_template(&mut self, prepared: project_templates::Prepared) {
        if let Some(path) = &prepared.project {
            if self.load_template_project(path, &prepared.name) {
                self.start.visible = false;
            }
            return;
        }
        self.dialect = st_language::Dialect::Portable;
        self.source = if prepared.hardware.is_empty() {
            prepared.main.clone()
        } else {
            String::new()
        };
        self.instances = prepared
            .hardware
            .into_iter()
            .enumerate()
            .map(|(i, selection)| {
                let mut device = crate::add_device::ProjectDevice::new(i as u64 + 1, selection);
                device.main = prepared.device_main.get(&device.name).unwrap_or(&prepared.main).clone();
                device.runtime.runtime_io = prepared.runtime_io.get(&device.name).cloned();
                device
            })
            .collect();
        self.objects = prepared.objects;
        self.project_tools.close_all();
        self.engineering.close_all();
        self.settings_pages = Default::default();
        self.visu_designers.clear();
            self.visu_dialogs = Default::default();
            self.trace_dialogs = Default::default();
        if !prepared.tools.is_empty() {let mut info=crate::project_info::Information::new(prepared.name.clone());for key in &prepared.tools {info.tools.insert(key.clone(),toml::Value::Table(Default::default()));}self.project_info=Some(info);}
        self.next_device_id = self.instances.len() as u64 + 1;
        let problems = self.add_template_catalog(&prepared.catalog);
        self.select_device(self.instances.first().map(|d| d.id));
        self.project_message = format!(
            "Created from template: {}. Use Save As to name and save the project.",
            prepared.name
        );
        if !problems.is_empty() {
            self.project_message = format!("{} {}", self.project_message, problems.join(" "));
        }
        self.start.visible = false;
        self.project_dirty = true;
        self.dirty_checked = None;
    }
}

/// Where the library catalogue is read from: the resource folder Studio runs in, or the
/// repository in tests.
pub(crate) fn catalogue_base() -> std::path::PathBuf {
    #[cfg(test)]
    {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }
    #[cfg(not(test))]
    {
        std::path::PathBuf::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn start_and_each_wizard_page_render_at_minimum_and_normal_window_sizes() {
        let (templates, errors) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        assert!(errors.is_empty());
        for width in [960.0, 1440.0] {
            let ctx = egui::Context::default();
            let mut start = StartScreen {
                loaded: true,
                templates: templates.clone(),
                ..Default::default()
            };
            start.select(
                start
                    .templates
                    .iter()
                    .position(|t| t.manifest.id == "org.procerion.openplc-starter")
                    .unwrap(),
            );
            for step in [None, Some(0), Some(1), Some(2)] {
                start.step = step;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 640.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        assert!(matches!(start.show(ctx, true, "", &[]), Action::None));
                    },
                );
                assert!(start
                    .choices
                    .as_ref()
                    .unwrap()
                    .hardware
                    .contains("controller"));
            }
        }
    }
    /// The start page with one of the user's templates, its buttons and the install window.
    #[test]
    fn my_templates_and_the_install_window_render() {
        let (mut templates, errors) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        assert!(errors.is_empty());
        let mut mine = templates.iter().find(|t| t.manifest.id == "org.procerion.brewing").unwrap().clone();
        mine.origin = project_templates::Origin::User;
        mine.manifest.id = "user.brew-1".into();
        templates.push(mine);
        let index = templates.len() - 1;
        let ctx = egui::Context::default();
        let mut start = StartScreen { loaded: true, templates, ..Default::default() };
        start.select(index);
        start.install = Some((
            PathBuf::from("brew.procerion-template"),
            crate::user_templates::Inspected {
                id: "user.brew-2".into(),
                name: "Brew".into(),
                description: "A brewery".into(),
                category: "Brewing".into(),
                files: 12,
                bytes: 2_500_000,
                project: true,
                replaces: Some(PathBuf::from("brew")),
                built_in: false,
            },
        ));
        for _ in 0..2 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                    ..Default::default()
                },
                |ctx| {
                    assert!(matches!(start.show(ctx, true, "", &[]), Action::None));
                },
            );
        }
        assert!(start.install.is_some(), "the window waits for the user");
        assert_eq!(start.categories().iter().filter(|c| c.as_str() == "Application example").count(), 1);
    }
    /// Closing the start window with no project gives an empty, unchanged project; with a
    /// project the window just goes away.
    #[test]
    fn closing_the_start_window_without_a_project_gives_an_empty_one() {
        let (templates, errors) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        assert!(errors.is_empty());
        let mut studio = crate::Studio::new();
        studio.source.clear();
        studio.start = StartScreen { loaded: true, templates, visible: true, ..Default::default() };
        studio.start_empty_project(&[]);
        assert!(!studio.start.visible);
        assert!(!studio.project_dirty);
        assert!(studio.instances.is_empty());
        assert!(studio.project_message.contains("empty"), "{}", studio.project_message);
    }
    /// The slideshow follows the `featured` order of the templates.
    #[test]
    fn the_slideshow_shows_the_featured_templates_in_order() {
        let (templates, _) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        let start = StartScreen { loaded: true, templates, ..Default::default() };
        let ids: Vec<&str> = start.featured().iter().map(|&i| start.templates[i].manifest.id.as_str()).collect();
        assert_eq!(ids.first(), Some(&"org.procerion.runtime-starter"));
        assert!(ids.contains(&"org.procerion.brewing") && ids.contains(&"org.procerion.cnc-starter"));
    }
    /// The start window over an empty workspace on a large and a small screen, dark and light:
    /// `PROCERION_UI_PREVIEW=folder cargo test start_window_previews -- --ignored`.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_start_window_previews() {
        use crate::theme::Theme;
        let folder = crate::ui_preview::folder().expect("PROCERION_UI_PREVIEW");
        let (templates, errors) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        assert!(errors.is_empty());
        for language in crate::ui_preview::languages() {
        assert!(procerion_i18n::set_code(&language));
        for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light-green")] {
            for (size, label) in [(egui::vec2(1920.0, 1080.0), "large"), (egui::vec2(1100.0, 720.0), "small"), (egui::vec2(960.0, 640.0), "960")] {
                for view in ["browse", "favorites", "details"] {
                    let ctx = egui::Context::default();
                    crate::theme::set_for_test(&ctx, theme);
                    let mut start = StartScreen { loaded: true, templates: templates.clone(), favorites: Some(vec!["org.procerion.brewing".into(), "org.procerion.empty".into()]), ..Default::default() };
                    match view {
                        "favorites" => start.filter = Filter::Favorites,
                        "details" => start.select(start.templates.iter().position(|t| t.manifest.id == "org.procerion.ventilation").unwrap()),
                        _ => {}
                    }
                    let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| ui.label("Workspace"));
                        let _ = start.show(ctx, false, "", &[]);
                    });
                    std::fs::write(folder.join(format!("start-{view}-{language}-{label}-{name}.svg")), svg).unwrap();
                }
            }
        }
        }
        procerion_i18n::set_code("en");
    }
    #[test]
    fn cover_and_step_pngs_load_and_missing_images_use_fallback() {
        let root =
            std::env::temp_dir().join(format!("procerion-template-image-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("cover.png");
        image::save_buffer(&path, &[20, 40, 60, 255], 1, 1, image::ColorType::Rgba8).unwrap();
        let (mut templates, _) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        let mut template = templates.remove(0);
        template.root = root.canonicalize().unwrap();
        let ctx = egui::Context::default();
        let mut start = StartScreen::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                start.picture(ui, &template, Some("cover.png"), egui::vec2(100.0, 50.0));
                start.picture(ui, &template, Some("missing.png"), egui::vec2(100.0, 50.0));
            });
        });
        assert!(start.pictures.values().any(Result::is_ok));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
