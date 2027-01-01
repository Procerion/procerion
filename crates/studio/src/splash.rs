//! Startup-only splash. It does not delay application readiness artificially.
use eframe::egui;
#[derive(Default)]
pub struct State {
    pub active: bool,
    frames: u8,
    hold: bool,
    background: Option<egui::TextureHandle>,
}
pub fn enabled(args: &[String]) -> bool {
    !args.iter().any(|a| a == "--nosplash")
        && (!args.iter().any(|a| a == "--preview-capture")
            || args.iter().any(|a| a == "--preview-splash"))
}
impl State {
    pub fn native(args: &[String]) -> Self {
        Self {
            active: enabled(args),
            hold: cfg!(debug_assertions) && args.iter().any(|a| a == "--preview-splash"),
            ..Default::default()
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, status: (String, usize, usize, bool)) -> bool {
        if !self.active {
            return false;
        }
        self.frames = self.frames.saturating_add(1);
        let (label, done, total, ready) = status;
        if ready && self.frames > 2 && !self.hold {
            self.active = false;
            ui.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
            ui.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
            ui.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(960., 640.)));
            let size = crate::preview::viewport_size();
            ui.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                size[0], size[1],
            )));
            ui.request_repaint();
            return true;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::editor())
                    .inner_margin(0),
            )
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let p = ui.painter();
                let split = rect.left() + rect.width() * 0.66;
                let right = egui::Rect::from_min_max(egui::pos2(split - 80., rect.top()), rect.max);
                let texture = crate::branding::texture(ui, true).or_else(|| {
                    if self.background.is_none() {
                        if let Ok(image) = image::load_from_memory(include_bytes!(
                            "../assets/start-navigation.png"
                        )) {
                            let rgba = image.thumbnail(700, 800).into_rgba8();
                            self.background = Some(ui.load_texture(
                                "splash-industrial",
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [rgba.width() as usize, rgba.height() as usize],
                                    &rgba,
                                ),
                                Default::default(),
                            ));
                        }
                    }
                    self.background.clone()
                });
                if let Some(texture) = texture {
                    let scale = (right.width() / texture.resolution_vec2().x)
                        .max(right.height() / texture.resolution_vec2().y);
                    let uv = egui::Rect::from_center_size(
                        egui::pos2(0.5, 0.5),
                        right.size() / (texture.resolution_vec2() * scale),
                    );
                    p.image(texture.id(), right, uv, egui::Color32::WHITE);
                }
                p.add(egui::Shape::convex_polygon(
                    vec![
                        rect.min,
                        egui::pos2(split + 25., rect.top()),
                        egui::pos2(split - 90., rect.bottom()),
                        rect.left_bottom(),
                    ],
                    crate::theme::editor(),
                    egui::Stroke::NONE,
                ));
                p.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(split + 25., rect.top()),
                        egui::pos2(split + 35., rect.top()),
                        egui::pos2(split - 80., rect.bottom()),
                        egui::pos2(split - 90., rect.bottom()),
                    ],
                    crate::theme::brand(),
                    egui::Stroke::NONE,
                ));
                let x = rect.left() + 36.;
                let width = (split - 120. - x).max(250.);
                let mut product = crate::branding::product();
                let own_logo = crate::branding::texture(ui, false);
                let banner = own_logo.is_none().then(|| crate::branding::banner(ui, width)).flatten();
                if let Some(banner) = banner {
                    let size = banner.resolution_vec2();
                    p.image(
                        banner.id(),
                        egui::Rect::from_min_size(
                            egui::pos2(x, rect.top() + 26.),
                            egui::vec2(width, width * size.y / size.x),
                        ),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                    // The banner says the name already.
                    if let Some(rest) = product.strip_prefix("Procerion ") {
                        product = rest.to_owned();
                    }
                } else if let Some(logo) = own_logo {
                    let size = egui::vec2(
                        (40. * logo.resolution_vec2().x / logo.resolution_vec2().y).min(width),
                        40.,
                    );
                    p.image(
                        logo.id(),
                        egui::Rect::from_min_size(egui::pos2(x, rect.top() + 30.), size),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                } else {
                    p.text(
                        egui::pos2(x, rect.top() + 35.),
                        egui::Align2::LEFT_TOP,
                        crate::branding::company(),
                        egui::FontId::proportional(22.),
                        crate::theme::brand(),
                    );
                }
                let mut job = egui::text::LayoutJob::simple(
                    product,
                    egui::FontId::proportional(26.),
                    crate::theme::text(),
                    width,
                );
                job.wrap.max_rows = 2;
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(
                    egui::pos2(x, rect.top() + 118.),
                    galley,
                    crate::theme::text(),
                );
                p.text(
                    egui::pos2(x, rect.top() + 176.),
                    egui::Align2::LEFT_TOP,
                    crate::branding::subtitle(),
                    egui::FontId::proportional(16.),
                    crate::theme::accent(),
                );
                let progress_rect = egui::Rect::from_min_size(
                    egui::pos2(x, rect.top() + 237.),
                    egui::vec2(width, 60.),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(progress_rect), |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if ready {
                            crate::i18n::tr("Opening workspace…")
                        } else {
                            &label
                        });
                    });
                    if total > 0 {
                        ui.add(
                            egui::ProgressBar::new((done as f32 / total as f32).clamp(0., 1.))
                                .text(format!("{done} / {total}")),
                        );
                    }
                });
                ui.painter().text(
                    egui::pos2(x, rect.bottom() - 37.),
                    egui::Align2::LEFT_TOP,
                    crate::i18n::format("Powered by Procerion · v{}", &[env!("CARGO_PKG_VERSION")]),
                    egui::FontId::proportional(12.),
                    crate::theme::muted(),
                );
                let close = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-35., 9.),
                    egui::vec2(25., 25.),
                );
                if ui
                    .put(close, egui::Button::new("×"))
                    .on_hover_text(crate::i18n::tr("Lukk"))
                    .clicked()
                {
                    ui.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ui.painter().rect_stroke(
                    rect.shrink(1.),
                    8,
                    egui::Stroke::new(2_f32, crate::theme::brand()),
                    egui::StrokeKind::Inside,
                );
            });
        ui.request_repaint_after(std::time::Duration::from_millis(30));
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nosplash_overrides_normal_and_preview_startup() {
        assert!(enabled(&[]));
        assert!(!enabled(&["--nosplash".into()]));
        assert!(!enabled(&["--preview-capture".into()]));
        assert!(enabled(&[
            "--preview-capture".into(),
            "--preview-splash".into()
        ]));
        assert!(!enabled(&["--nosplash".into(), "--preview-splash".into()]));
    }
    #[test]
    fn ready_workspace_closes_splash_after_initial_paint_without_a_timer(){
        let ctx=egui::Context::default();let mut state=State::native(&[]);
        for _ in 0..3{let _=procerion_ui::preview::run(&ctx, egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(760.,380.))),..Default::default()},|ctx|{state.show(ctx,("Ready".into(),1,1,true));});}
        assert!(!state.active);
    }
    /// The splash in every appearance: PROCERION_UI_PREVIEW=<folder>, --ignored.
    #[test]
    #[ignore]
    fn write_previews_of_the_splash() {
        let Some(folder) = crate::ui_preview::folder() else { return };
        for (name, theme) in [("dark", crate::theme::Theme::Dark), ("light", crate::theme::Theme::Red)] {
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let mut state = State { active: true, hold: true, ..Default::default() };
            let svg = crate::ui_preview::render(&ctx, egui::vec2(760., 380.), |ctx| {
                state.show(ctx, ("Reading templates".into(), 6, 15, false));
            });
            std::fs::write(folder.join(format!("splash-{name}.svg")), svg).unwrap();
        }
    }
}
