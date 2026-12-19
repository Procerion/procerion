use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme { #[default] Dark, Red, Green, Teal }
impl Theme {
    fn parse(value: &str) -> Option<Self> {
        match value.trim() { "dark" => Some(Self::Dark), "light-red" => Some(Self::Red), "light-green" => Some(Self::Green), "light-teal" => Some(Self::Teal),
            // The keys of earlier versions, still in saved preferences and custom themes.
            "abb" => Some(Self::Red), "wago" => Some(Self::Green), "phoenix-contact" => Some(Self::Teal), _ => None }
    }
    fn key(self) -> &'static str { match self { Self::Dark => "dark", Self::Red => "light-red", Self::Green => "light-green", Self::Teal => "light-teal" } }
    fn label(self) -> &'static str { match self { Self::Dark => "Procerion Dark", Self::Red => "Procerion Light · Red", Self::Green => "Procerion Light · Green", Self::Teal => "Procerion Light · Teal" } }
}
thread_local! { static CURRENT: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::Dark) }; }
pub fn light() -> bool { CURRENT.get() != Theme::Dark }
pub fn header() -> Color32 { crate::branding::color("header", if light() { Color32::from_rgb(248, 249, 250) } else { Color32::from_rgb(20, 25, 31) } ) }
pub fn toolbar() -> Color32 { crate::branding::color("toolbar", if light() { Color32::from_rgb(237, 240, 243) } else { Color32::from_rgb(26, 32, 40) } ) }
pub fn panel() -> Color32 { crate::branding::color("panel", if light() { Color32::from_rgb(245, 247, 249) } else { Color32::from_rgb(23, 29, 36) } ) }
pub fn editor() -> Color32 { crate::branding::color("editor", if light() { Color32::WHITE } else { Color32::from_rgb(14, 19, 25) } ) }
pub fn accent() -> Color32 { crate::branding::color("accent", match CURRENT.get() { Theme::Dark => Color32::from_rgb(255, 165, 36), Theme::Red => Color32::from_rgb(196, 0, 24), Theme::Green => Color32::from_rgb(52, 110, 0), Theme::Teal => Color32::from_rgb(0, 105, 103) } ) }
pub fn brand() -> Color32 { crate::branding::color("brand", match CURRENT.get() { Theme::Dark => accent(), Theme::Red => Color32::from_rgb(255, 0, 15), Theme::Green => Color32::from_rgb(110, 200, 0), Theme::Teal => Color32::from_rgb(0, 154, 147) } ) }
pub fn muted() -> Color32 { crate::branding::color("muted", if light() { Color32::from_rgb(85, 99, 112) } else { Color32::from_rgb(161, 176, 191) } ) }
pub fn text() -> Color32 { crate::branding::color("text", if light() { Color32::from_rgb(28, 36, 45) } else { Color32::from_rgb(225, 233, 242) } ) }
pub fn border() -> Color32 { crate::branding::color("border", if light() { Color32::from_rgb(176, 188, 199) } else { Color32::from_rgb(61, 78, 96) } ) }
pub fn selection() -> Color32 { crate::branding::color("selection", if light() { Color32::from_rgb(255, 255, 255).lerp_to_gamma(brand(), 0.14) } else { Color32::from_rgb(81, 61, 30) } ) }
pub fn wire() -> Color32 { crate::branding::color("wire", if light() { Color32::from_rgb(37, 103, 120) } else { Color32::from_rgb(125, 179, 191) } ) }
pub fn error() -> Color32 { crate::branding::color("error", if light() { Color32::from_rgb(177, 25, 40) } else { Color32::LIGHT_RED } ) }
pub fn warning() -> Color32 { crate::branding::color("warning", if light() { Color32::from_rgb(136, 82, 0) } else { Color32::from_rgb(255, 165, 36) } ) }
pub fn info() -> Color32 { crate::branding::color("info", if light() { Color32::from_rgb(0, 87, 160) } else { Color32::from_rgb(110, 185, 248) } ) }
pub fn success() -> Color32 { crate::branding::color("success", if light() { Color32::from_rgb(28, 112, 48) } else { Color32::LIGHT_GREEN } ) }
pub fn type_color() -> Color32 { crate::branding::color("type_color", if light() { info() } else { Color32::from_rgb(85, 202, 245) } ) }
pub fn on_accent() -> Color32 { crate::branding::color("on_accent", if light() { Color32::WHITE } else { editor() } ) }
fn choose(ctx: &egui::Context, theme: Theme) {
    crate::branding::clear();
    let path=std::path::PathBuf::from("themes").join(theme.key()).join("theme.toml");
    if path.is_file(){if let Err(error)=crate::branding::load(&path){eprintln!("Theme fallback: {error}");}}
    ctx.data_mut(|data|data.insert_temp(egui::Id::new("custom-theme-file"),None::<String>));
    CURRENT.set(theme);
    apply_style(ctx);
    ctx.request_repaint();
}
/// Native startup only: tests and report rendering never load user preferences.
fn custom(ctx:&egui::Context,path:&std::path::Path)->Result<(),String>{
    let base=crate::branding::load(path)?;
    CURRENT.set(if base=="light"{Theme::Teal}else{Theme::parse(&base).unwrap_or_default()});apply_style(ctx);ctx.request_repaint();
    let path=path.canonicalize().map_err(|e|e.to_string())?.display().to_string();
    ctx.data_mut(|data|data.insert_temp(egui::Id::new("custom-theme-file"),Some(path)));Ok(())
}
/// A theme for a headless preview or test, without the user's preferences.
#[cfg(test)]
pub fn set_for_test(ctx: &egui::Context, theme: Theme) {
    crate::branding::clear();
    CURRENT.set(theme);
    apply_style(ctx);
}
pub fn restore(ctx: &egui::Context) {
    let args:Vec<_>=std::env::args().collect();
    let saved=std::fs::read_to_string(plc_studio::state::path("ui-theme")).unwrap_or_default();
    let selected=args.windows(2).find(|p|p[0]=="--theme").and_then(|p|Theme::parse(&p[1])).or_else(||Theme::parse(&saved)).unwrap_or_default();
    choose(ctx,selected);
    let file=args.windows(2).find(|p|p[0]=="--theme-file").map(|p|p[1].clone()).or_else(||if args.iter().any(|a|a=="--theme"){None}else{saved.strip_prefix("file:").map(str::to_owned)});
    if let Some(file)=file{if let Err(error)=custom(ctx,std::path::Path::new(&file)){ctx.data_mut(|d|d.insert_temp(egui::Id::new("theme-save-error"),Some(format!("Custom theme could not be loaded: {error}"))));}}
}
pub fn menu(ui: &mut egui::Ui) {
    ui.menu_button(crate::i18n::tr("Theme"), |ui| {
        ui.weak(crate::i18n::tr("Appearance"));
        for theme in [Theme::Dark, Theme::Red, Theme::Green, Theme::Teal] {
            if ui.selectable_label(CURRENT.get() == theme && ui.ctx().data(|d|d.get_temp::<Option<String>>(egui::Id::new("custom-theme-file"))).flatten().is_none(), theme.label()).clicked() {
                choose(ui.ctx(), theme);
                let error = plc_studio::state::create().and_then(|_| std::fs::write(plc_studio::state::path("ui-theme"), theme.key())).err().map(|error| format!("Theme changed, but preference could not be saved: {error}"));
                ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("theme-save-error"), error));
                ui.close_menu();
            }
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Load theme definition…")).clicked(){
            if let Some(path)=rfd::FileDialog::new().add_filter("Theme definition", &["toml"]).pick_file(){
                let result=custom(ui.ctx(),&path).and_then(|_|{let path=path.canonicalize().map_err(|e|e.to_string())?;plc_studio::state::create().and_then(|_|std::fs::write(plc_studio::state::path("ui-theme"),format!("file:{}",path.display()))).map_err(|e|e.to_string())});
                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("theme-save-error"),result.err()));
            }
        }
        if let Some(Some(path))=ui.ctx().data(|d|d.get_temp::<Option<String>>(egui::Id::new("custom-theme-file"))){
            ui.small(&path);if ui.button(crate::i18n::tr("Reload active definition")).clicked(){let error=custom(ui.ctx(),std::path::Path::new(&path)).err();ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("theme-save-error"),error));}
        }
        ui.small(crate::i18n::tr("Appearance profiles · device support is unchanged."));
        if let Some(Some(error)) = ui.ctx().data(|data| data.get_temp::<Option<String>>(egui::Id::new("theme-save-error"))) { ui.label(error); }
    });
}

pub fn apply(ctx: &egui::Context) {
    // Use the installed system UI font; never redistribute proprietary font files.
    #[cfg(windows)]
    if let Some(font) = std::env::var_os("WINDIR").and_then(|root| {
        std::fs::read(std::path::PathBuf::from(root).join("Fonts/segoeui.ttf")).ok()
    }) {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("system-ui".into(), egui::FontData::from_owned(font).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "system-ui".into());
        ctx.set_fonts(fonts);
    }
    crate::branding::clear();CURRENT.set(Theme::Dark);
    apply_style(ctx);
}
fn apply_style(ctx: &egui::Context) {
    let mut style = egui::Style {
        visuals: egui::Visuals::dark(),
        ..Default::default()
    };
    style.visuals.override_text_color = Some(Color32::from_rgb(222, 231, 239));
    style.visuals.panel_fill = panel();
    style.visuals.window_fill = panel();
    style.visuals.extreme_bg_color = Color32::from_rgb(28, 38, 50);
    style.visuals.faint_bg_color = Color32::from_rgb(29, 37, 46);
    style.visuals.selection.bg_fill = Color32::from_rgb(81, 61, 30);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, accent());
    style.visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(86, 105, 124));
    style.visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(112, 136, 157));
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent());
    style.visuals.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(27, 35, 44);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 54, 66);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(31, 40, 50);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 57, 73);
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(34, 48, 62);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(93, 66, 30);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    style.visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(43, 54, 66));
    style.visuals.window_corner_radius = egui::CornerRadius::same(4);
    style.visuals.menu_corner_radius = egui::CornerRadius::same(3);
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        widget.corner_radius = egui::CornerRadius::same(3);
    }
    if light() {
        style.visuals = egui::Visuals::light();
        style.visuals.override_text_color = Some(text());
        style.visuals.panel_fill = panel();style.visuals.window_fill = panel();
        style.visuals.extreme_bg_color = editor();style.visuals.faint_bg_color = toolbar();
        style.visuals.selection.bg_fill = selection();style.visuals.selection.stroke = Stroke::new(1_f32, accent());
        style.visuals.hyperlink_color = accent();style.visuals.warn_fg_color = warning();style.visuals.error_fg_color = error();
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, text());
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, border());
        style.visuals.widgets.inactive.bg_fill = Color32::WHITE;
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(234, 238, 242);
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, border());
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1_f32, text());
        style.visuals.widgets.hovered.bg_fill = selection();style.visuals.widgets.hovered.weak_bg_fill = selection();
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, accent());style.visuals.widgets.hovered.fg_stroke = Stroke::new(1_f32, text());
        style.visuals.widgets.active.bg_fill = selection();style.visuals.widgets.active.weak_bg_fill = selection();
        style.visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, accent());style.visuals.widgets.active.fg_stroke = Stroke::new(1_f32, text());
        style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    }
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(9.0, 4.0);
    style.spacing.interact_size.y = 23.0;
    style.spacing.indent = 16.0;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(17.0, FontFamily::Proportional),
    );
    style.visuals.override_text_color=Some(text());style.visuals.panel_fill=panel();style.visuals.window_fill=panel();
    style.visuals.extreme_bg_color=editor();style.visuals.faint_bg_color=toolbar();style.visuals.selection.bg_fill=selection();
    style.visuals.selection.stroke=Stroke::new(1_f32,accent());style.visuals.hyperlink_color=accent();style.visuals.warn_fg_color=warning();style.visuals.error_fg_color=error();
    ctx.set_style(style);
}

pub fn panel_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(accent(), "•");
        ui.strong(title);
        if !subtitle.is_empty() {
            ui.label(egui::RichText::new(subtitle).small().color(muted()));
        }
    });
    let rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [rect.left_top(), egui::pos2(rect.right(), rect.top())],
        Stroke::new(1.0_f32, border()),
    );
    ui.add_space(5.);
}

/// Paint a compact table row with fixed column proportions and full-row interaction.
/// Cells clip long text; the hover tooltip keeps the full values available.
pub fn table_row(
    ui: &mut egui::Ui,
    cells: &[&str],
    proportions: &[f32],
    row: usize,
    selected: bool,
    header: bool,
) -> egui::Response {
    let height = if header { 30. } else { 28. };
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width().min(ui.clip_rect().width()).max(1.),
            height,
        ),
        if header {
            egui::Sense::hover()
        } else {
            egui::Sense::click()
        },
    );
    let grid = border();
    let fill = if header {
        Color32::from_rgb(40, 53, 68)
    } else if selected {
        Color32::from_rgb(91, 64, 29)
    } else if response.hovered() {
        Color32::from_rgb(44, 59, 75)
    } else if row.is_multiple_of(2) {
        Color32::from_rgb(23, 32, 42)
    } else {
        Color32::from_rgb(30, 41, 54)
    };
    let fill = if light() {
        if selected || response.hovered() { selection() } else if header { Color32::from_rgb(222, 229, 235) } else if row.is_multiple_of(2) { Color32::WHITE } else { Color32::from_rgb(242, 245, 248) }
    } else { fill };
    ui.painter().rect_filled(rect, 0., fill);
    let total = proportions.iter().sum::<f32>().max(1.);
    let mut x = rect.left();
    for (index, cell_text) in cells.iter().enumerate() {
        let width = rect.width() * proportions.get(index).copied().unwrap_or(1.) / total;
        let cell = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(x + width, rect.bottom()),
        );
        ui.painter()
            .with_clip_rect(cell.shrink2(egui::vec2(8., 0.)).intersect(ui.clip_rect()))
            .text(
                egui::pos2(x + 8., rect.center().y),
                egui::Align2::LEFT_CENTER,
                cell_text,
                FontId::proportional(13.),
                if header {
                    text()
                } else {
                    match cell_text.to_ascii_lowercase().as_str() {
                        "error" => error(),
                        "warning" => warning(),
                        "info" => info(),
                        _ if cell_text.starts_with('●') => accent(),
                        _ => text(),
                    }
                },
            );
        if index > 0 {
            ui.painter().line_segment(
                [cell.left_top(), cell.left_bottom()],
                Stroke::new(1.0_f32, grid),
            );
        }
        x += width;
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, grid),
    );
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(3., rect.height())),
            0.,
            accent(),
        );
    }
    response.on_hover_text(cells.join("\n"))
}

/// Bordered panel tabs share the editor's amber active marker.
pub fn panel_tab(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let response = ui.add(
        egui::Button::new(label)
            .selected(selected)
            .min_size(egui::vec2(75., 30.)),
    );
    let rect = response.rect;
    ui.painter().vline(
        rect.right(),
        rect.y_range(),
        Stroke::new(1_f32, border()),
    );
    if selected {
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(2_f32, accent()));
    }
    response
}

/// Full-width network insertion target, shared by LD and FBD. No icon-font dependency.
pub fn add_network(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(80.), 38.),
                egui::Sense::click(),
            );
            let color = if response.hovered() { accent() } else { muted() };
            ui.painter()
                .rect_filled(rect, 3., if response.hovered() { toolbar() } else { editor() });
            let stroke = Stroke::new(1_f32, color);
            for (a, b) in [
                (rect.left_top(), rect.right_top()),
                (rect.left_bottom(), rect.right_bottom()),
                (rect.left_top(), rect.left_bottom()),
                (rect.right_top(), rect.right_bottom()),
            ] {
                let delta = b - a;
                let length = delta.length();
                let direction = delta.normalized();
                let mut offset = 0.;
                while offset < length {
                    ui.painter().line_segment(
                        [
                            a + direction * offset,
                            a + direction * (offset + 4.).min(length),
                        ],
                        stroke,
                    );
                    offset += 8.;
                }
            }
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr("+  Add network"),
                FontId::proportional(14.),
                color,
            );
            response
        })
        .inner;
    response.on_hover_text(if enabled {
        crate::i18n::tr("Append a new network")
    } else {
        "Read-only view or network limit reached"
    })
}

// Keep all peer views visible as one tab strip within the coupler page.
pub fn view_tabs(ui: &mut eframe::egui::Ui, selected: &mut usize, labels: &[&str], help: &str) {
    use eframe::egui::{self, Stroke};
    egui::Frame::new()
        .fill(crate::theme::header())
        .stroke(Stroke::new(1_f32, border()))
        .inner_margin(6)
        .corner_radius(4)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                for (view, label) in labels.iter().enumerate() {
                    let active = *selected == view;
                    let button =
                        egui::Button::new(egui::RichText::new(crate::i18n::tr(label)).strong().color(if active {
                            crate::theme::accent()
                        } else {
                            text()
                        }))
                        .min_size(egui::vec2(100., 34.))
                        .fill(if active {
                            selection()
                        } else {
                            crate::theme::toolbar()
                        })
                        .stroke(Stroke::new(
                            1_f32,
                            if active {
                                crate::theme::accent()
                            } else {
                                border()
                            },
                        ));
                    let response = ui.add(button).on_hover_text(crate::i18n::format("Show {}", &[label]));
                    if active {
                        let rect = response.rect;
                        ui.painter().line_segment(
                            [
                                rect.left_top() + egui::vec2(3., 1.5),
                                rect.right_top() + egui::vec2(-3., 1.5),
                            ],
                            Stroke::new(3_f32, crate::theme::accent()),
                        );
                    }
                    if response.clicked() {
                        *selected = view;
                    }
                }
                ui.small_button("?").on_hover_text(help);
            });
        });
}

/// The look of the dockable panes: Studio's header, panel and accent colours.
pub fn dock_style(ctx: &egui::Context) -> egui_dock::Style {
    let mut style = egui_dock::Style::from_egui(ctx.style().as_ref());
    style.tab_bar.bg_fill = header();
    style.tab_bar.height = 26.;
    style.tab.tab_body.bg_fill = panel();
    style.tab.tab_body.inner_margin = egui::Margin::ZERO;
    style.tab.focused.outline_color = accent();
    style.tab.hline_below_active_tab_name = true;
    style.overlay.selection_color = accent().gamma_multiply(0.35);
    style.separator.width = 2.;
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| { let value = value as f32 / 255.;if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) } };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }
    fn contrast(a: Color32, b: Color32) -> f32 { let a = luminance(a);let b = luminance(b);(a.max(b) + 0.05) / (a.min(b) + 0.05) }
    #[test]
    fn light_themes_have_readable_text_and_restore_dark_without_project_changes() {
        let ctx = egui::Context::default();apply(&ctx);
        let mut studio = crate::Studio::new();let before = studio.project_text().unwrap();
        let mut accents = Vec::new();
        for theme in [Theme::Red, Theme::Green, Theme::Teal] {
            choose(&ctx, theme);assert!(light());assert!(!ctx.style().visuals.dark_mode);accents.push(accent());
            for background in [header(), toolbar(), panel(), editor(), selection()] {
                assert!(contrast(text(), background) >= 7.0);
                assert!(contrast(muted(), background) >= 4.5);
            }
            assert!(contrast(accent(), editor()) >= 4.5);assert!(contrast(on_accent(), accent()) >= 4.5);
            assert!(contrast(success(), editor()) >= 4.5);assert!(contrast(type_color(), editor()) >= 4.5);assert!(contrast(error(), editor()) >= 4.5);assert!(contrast(warning(), editor()) >= 4.5);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| { table_row(ui, &["Warning", "Review mapping"], &[1., 3.], 0, false, false);studio.library_view(ui); });
            });
            assert_eq!(before, studio.project_text().unwrap());
        }
        assert_ne!(accents[0], accents[1]);assert_ne!(accents[1], accents[2]);
        choose(&ctx, Theme::Dark);assert!(!light());assert!(ctx.style().visuals.dark_mode);
    }
    #[test]
    fn preference_keys_are_stable_and_unknown_preferences_are_rejected() {
        for theme in [Theme::Dark, Theme::Red, Theme::Green, Theme::Teal] { assert_eq!(Theme::parse(theme.key()), Some(theme)); }
        for invalid in ["", "system", "light-green/new", "<script>", "LIGHT-RED"] { assert_eq!(Theme::parse(invalid), None); }
        for (old, theme) in [("abb", Theme::Red), ("wago", Theme::Green), ("phoenix-contact", Theme::Teal)] { assert_eq!(Theme::parse(old), Some(theme)); }
    }
}
