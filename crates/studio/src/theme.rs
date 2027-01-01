use eframe::egui::{self, Color32, FontId, Stroke};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme { #[default] Dark, Red, Green, Teal }
impl Theme {
    fn parse(value: &str) -> Option<Self> {
        match value.trim() { "dark" => Some(Self::Dark), "light-red" => Some(Self::Red), "light-green" => Some(Self::Green), "light-teal" => Some(Self::Teal),
            // The keys of earlier versions, still in saved preferences and custom themes.
            "abb" => Some(Self::Red), "wago" => Some(Self::Green), "phoenix-contact" => Some(Self::Teal), _ => None }
    }
    fn key(self) -> &'static str { match self { Self::Dark => "dark", Self::Red => "light-red", Self::Green => "light-green", Self::Teal => "light-teal" } }
    pub fn label(self) -> &'static str { match self { Self::Dark => "Procerion Dark", Self::Red => "Procerion Light · Red", Self::Green => "Procerion Light · Green", Self::Teal => "Procerion Light · Teal" } }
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
    ctx.data_mut(|data|data.insert_temp(egui::Id::unique("custom-theme-file"),None::<String>));
    CURRENT.set(theme);
    apply_style(ctx);
    ctx.request_repaint();
}
/// Native startup only: tests and report rendering never load user preferences.
fn custom(ctx:&egui::Context,path:&std::path::Path)->Result<(),String>{
    let base=crate::branding::load(path)?;
    CURRENT.set(if base=="light"{Theme::Teal}else{Theme::parse(&base).unwrap_or_default()});apply_style(ctx);ctx.request_repaint();
    let path=path.canonicalize().map_err(|e|e.to_string())?.display().to_string();
    ctx.data_mut(|data|data.insert_temp(egui::Id::unique("custom-theme-file"),Some(path)));Ok(())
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
    if let Some(file)=file{if let Err(error)=custom(ctx,std::path::Path::new(&file)){ctx.data_mut(|d|d.insert_temp(egui::Id::unique("theme-save-error"),Some(format!("Custom theme could not be loaded: {error}"))));}}
}
/// What Preferences shows of a theme: its bar, panel, editor, accent and text.
#[derive(Clone, Copy)]
pub struct Sample { pub bar: Color32, pub panel: Color32, pub editor: Color32, pub accent: Color32, pub text: Color32 }
impl Theme {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Red, Self::Green, Self::Teal];
    pub fn sample(self) -> Sample {
        let rgb = Color32::from_rgb;
        let accent = match self { Self::Dark => rgb(255, 165, 36), Self::Red => rgb(196, 0, 24), Self::Green => rgb(52, 110, 0), Self::Teal => rgb(0, 105, 103) };
        if self == Self::Dark {
            Sample { bar: rgb(26, 32, 40), panel: rgb(23, 29, 36), editor: rgb(14, 19, 25), accent, text: rgb(225, 233, 242) }
        } else {
            Sample { bar: rgb(226, 231, 236), panel: rgb(240, 243, 246), editor: Color32::WHITE, accent, text: rgb(28, 36, 45) }
        }
    }
}
fn save(text: String) -> Result<(), String> {
    if cfg!(test) { return Ok(()); }
    plc_studio::state::create().and_then(|()| std::fs::write(plc_studio::state::path("ui-theme"), text)).map_err(|e| e.to_string())
}
pub fn current() -> Theme { CURRENT.get() }
/// The user's own theme file, when one is in use.
pub fn own_file(ctx: &egui::Context) -> Option<String> { ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::unique("custom-theme-file"))).flatten() }
/// Why the chosen theme could not be used at the start.
pub fn startup_error(ctx: &egui::Context) -> Option<String> { ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::unique("theme-save-error"))).flatten() }
/// Uses one of Studio's themes and remembers it.
pub fn select(ctx: &egui::Context, theme: Theme) -> Result<(), String> {
    choose(ctx, theme);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("theme-save-error"), None::<String>));
    save(theme.key().into())
}
/// Uses the user's own theme file and remembers it.
pub fn select_file(ctx: &egui::Context, path: &std::path::Path) -> Result<(), String> {
    custom(ctx, path)?;
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("theme-save-error"), None::<String>));
    save(format!("file:{}", path.canonicalize().map_err(|e| e.to_string())?.display()))
}

pub fn apply(ctx: &egui::Context) {
    procerion_ui::font(ctx);
    crate::branding::clear();CURRENT.set(Theme::Dark);
    apply_style(ctx);
}
/// The colours of the chosen theme, for `procerion_ui`'s widgets and the tools Studio starts.
pub fn palette() -> procerion_ui::Palette {
    procerion_ui::Palette {
        light: light(),
        toolbar: toolbar(),
        panel: panel(),
        editor: editor(),
        accent: accent(),
        muted: muted(),
        text: text(),
        border: border(),
        selection: selection(),
        error: error(),
        warning: warning(),
        success: success(),
        on_accent: on_accent(),
    }
}
fn apply_style(ctx: &egui::Context) {
    procerion_ui::set(ctx, palette());
}

pub fn panel_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.horizontal_wrapped(|ui| {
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
    let height = if header { 28. } else { 26. };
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
                    muted()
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
        if header && index > 0 {
            ui.painter().line_segment(
                [cell.left_top() + egui::vec2(0., 7.), cell.left_bottom() - egui::vec2(0., 7.)],
                Stroke::new(1.0_f32, grid),
            );
        }
        x += width;
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, if header { grid } else { grid.gamma_multiply(0.35) }),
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

/// The height of a tab in a strip, and of the document tabs' row.
pub const TAB: f32 = 30.0;

/// A flat tab as the ribbon's: dimmed until chosen, then with the accent line under it.
pub fn panel_tab(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(13.5), Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(galley.size().x + 20., TAB), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let hot = response.hovered() || response.has_focus();
    if hot && !selected {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(1., 3.)), 4., text().gamma_multiply(0.07));
    }
    if selected {
        ui.painter().hline(rect.shrink2(egui::vec2(6., 0.)).x_range(), rect.bottom() - 1., Stroke::new(2_f32, accent()));
    }
    let color = if selected || hot { text() } else { muted() };
    ui.painter().galley(rect.center() - galley.size() / 2., galley, color);
    response
}

/// A row of `panel_tab`s with a hairline under it across the pane. The tabs wrap in a narrow one.
pub fn tab_strip<R>(ui: &mut egui::Ui, tabs: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let line = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2., 0.);
        tabs(ui)
    });
    let y = inner.response.rect.bottom() - 0.5;
    let x = ui.max_rect().x_range();
    ui.painter().set(line, egui::Shape::line_segment([egui::pos2(x.min, y), egui::pos2(x.max, y)], Stroke::new(1_f32, border().gamma_multiply(0.7))));
    ui.add_space(3.);
    inner.inner
}

pub use procerion_ui::{column, field, flat, hint, note, pill};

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
    tab_strip(ui, |ui| {
        for (view, label) in labels.iter().enumerate() {
            let response = panel_tab(ui, *selected == view, crate::i18n::tr(label))
                .on_hover_text(crate::i18n::format("Show {}", &[label]));
            if response.clicked() {
                *selected = view;
            }
        }
        ui.small_button("?").on_hover_text(help);
    });
}

/// The look of the dockable panes: Studio's header, panel and accent colours.
/// How far the wheel turned in this frame, in points and without the smoothing a scroll area has.
pub fn wheel(input: &egui::InputState) -> egui::Vec2 {
    input
        .events
        .iter()
        .filter_map(|event| match event {
            egui::Event::MouseWheel { unit, delta, modifiers, .. } => {
                let points = match unit {
                    egui::MouseWheelUnit::Point => 1.,
                    egui::MouseWheelUnit::Line => 40.,
                    egui::MouseWheelUnit::Page => input.content_rect().height(),
                };
                let delta = *delta * points;
                Some(if modifiers.shift { egui::vec2(delta.x + delta.y, 0.) } else { delta })
            }
            _ => None,
        })
        .fold(egui::Vec2::ZERO, |all, delta| all + delta)
}

pub fn dock_style(ctx: &egui::Context) -> egui_dock::Style {
    let mut style = egui_dock::Style::from_egui(ctx.global_style().as_ref());
    style.tab_bar.bg_fill = header();
    style.tab_bar.height = TAB;
    style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
    style.tab_bar.hline_color = border().gamma_multiply(0.7);
    style.tab.tab_body.bg_fill = panel();
    style.tab.tab_body.inner_margin = egui::Margin::ZERO;
    style.tab.tab_body.stroke = Stroke::NONE;
    style.tab.tab_body.corner_radius = egui::CornerRadius::ZERO;
    // Flat tabs: the front one shares its pane's colour, and only the focused one is lit.
    for (tab, fill, color) in [
        (&mut style.tab.active, panel(), text()),
        (&mut style.tab.focused, panel(), accent()),
        (&mut style.tab.inactive, header(), muted()),
        (&mut style.tab.hovered, toolbar(), text()),
        (&mut style.tab.inactive_with_kb_focus, toolbar(), text()),
        (&mut style.tab.active_with_kb_focus, panel(), accent()),
        (&mut style.tab.focused_with_kb_focus, panel(), accent()),
    ] {
        tab.bg_fill = fill;
        tab.text_color = color;
        tab.outline_color = Color32::TRANSPARENT;
        tab.corner_radius = egui::CornerRadius::ZERO;
    }
    style.tab.hline_below_active_tab_name = false;
    style.buttons.close_tab_color = muted();
    style.buttons.close_tab_active_color = text();
    style.buttons.close_tab_bg_fill = text().gamma_multiply(0.1);
    style.overlay.selection_color = accent().gamma_multiply(0.35);
    style.separator.width = 2.;
    style.separator.extra_interact_width = 6.;
    style.separator.color_idle = border().gamma_multiply(0.6);
    style.separator.color_hovered = accent().gamma_multiply(0.6);
    style.separator.color_dragged = accent();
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
            choose(&ctx, theme);assert!(light());assert!(!ctx.global_style().visuals.dark_mode);accents.push(accent());
            for background in [header(), toolbar(), panel(), editor(), selection()] {
                assert!(contrast(text(), background) >= 7.0);
                assert!(contrast(muted(), background) >= 4.5);
            }
            assert!(contrast(accent(), editor()) >= 4.5);assert!(contrast(on_accent(), accent()) >= 4.5);
            assert!(contrast(success(), editor()) >= 4.5);assert!(contrast(type_color(), editor()) >= 4.5);assert!(contrast(error(), editor()) >= 4.5);assert!(contrast(warning(), editor()) >= 4.5);
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| { table_row(ui, &["Warning", "Review mapping"], &[1., 3.], 0, false, false);studio.library_view(ui); });
            });
            assert_eq!(before, studio.project_text().unwrap());
        }
        assert_ne!(accents[0], accents[1]);assert_ne!(accents[1], accents[2]);
        choose(&ctx, Theme::Dark);assert!(!light());assert!(ctx.global_style().visuals.dark_mode);
    }
    #[test]
    fn preference_keys_are_stable_and_unknown_preferences_are_rejected() {
        for theme in [Theme::Dark, Theme::Red, Theme::Green, Theme::Teal] { assert_eq!(Theme::parse(theme.key()), Some(theme)); }
        for invalid in ["", "system", "light-green/new", "<script>", "LIGHT-RED"] { assert_eq!(Theme::parse(invalid), None); }
        for (old, theme) in [("abb", Theme::Red), ("wago", Theme::Green), ("phoenix-contact", Theme::Teal)] { assert_eq!(Theme::parse(old), Some(theme)); }
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;

    /// Every field goes through `field` and `hint`: a plain hint is drawn as strong as content.
    #[test]
    fn fields_and_their_hints_look_the_same_everywhere() {
        fn walk(dir: &std::path::Path, wrong: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    // The programs beside Studio have no Studio theme.
                    if !path.ends_with("bin") {
                        walk(&path, wrong);
                    }
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("theme.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (i, line) in text.lines().enumerate() {
                    let plain = line.contains("TextEdit::singleline(")
                        || line.contains("text_edit_singleline(")
                        || (line.contains(".hint_text(") && !line.contains("theme::hint(") && !line.trim_end().ends_with(".hint_text("));
                    if plain {
                        wrong.push(format!("{}:{}", path.display(), i + 1));
                    }
                }
            }
        }
        let mut wrong = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut wrong);
        assert!(wrong.is_empty(), "use theme::field and theme::hint: {wrong:#?}");
    }

    #[test]
    fn a_field_is_as_high_as_the_button_beside_it() {
        let ctx = egui::Context::default();
        apply_style(&ctx);
        let mut text = String::new();
        let (mut field_height, mut button_height) = (0., 1.);
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    field_height = ui.add(field(&mut text)).rect.height();
                    button_height = ui.button("Ok").rect.height();
                });
            });
        });
        assert!((field_height - button_height).abs() < 1.5, "{field_height} {button_height}");
    }
}
