//! The colours and the egui style (Studio 0.999.356). Studio computes its palette from the
//! chosen theme and gives it to the tools it starts in the environment ([`THEME_VARIABLE`]); a
//! tool started by itself follows the window's light or dark mode.
use egui::{Color32, FontFamily, FontId, Stroke, TextStyle};
use std::cell::Cell;

/// The environment variable with the palette of the Studio that started the tool.
pub const THEME_VARIABLE: &str = "PROCERION_THEME";

macro_rules! palette {
    ($($name:ident),*) => {
        /// Every colour a window uses.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Palette { pub light: bool, $(pub $name: Color32),* }
        impl Palette {
            /// The palette as text: `light;accent=#rrggbb;…`.
            pub fn to_text(&self) -> String {
                let mut text = if self.light { "light" } else { "dark" }.to_owned();
                $(let c = self.$name;
                text.push_str(&format!(";{}=#{:02x}{:02x}{:02x}", stringify!($name), c.r(), c.g(), c.b()));)*
                text
            }
            fn put(&mut self, name: &str, color: Color32) {
                match name { $(stringify!($name) => self.$name = color,)* _ => {} }
            }
        }
        $(pub fn $name() -> Color32 { CURRENT.get().$name })*
    };
}
palette!(
    toolbar, panel, editor, accent, muted, text, border, selection, error, warning, success,
    on_accent
);

impl Palette {
    pub const DARK: Self = Self {
        light: false,
        toolbar: Color32::from_rgb(26, 32, 40),
        panel: Color32::from_rgb(23, 29, 36),
        editor: Color32::from_rgb(14, 19, 25),
        accent: Color32::from_rgb(255, 165, 36),
        muted: Color32::from_rgb(161, 176, 191),
        text: Color32::from_rgb(225, 233, 242),
        border: Color32::from_rgb(61, 78, 96),
        selection: Color32::from_rgb(81, 61, 30),
        error: Color32::LIGHT_RED,
        warning: Color32::from_rgb(255, 165, 36),
        success: Color32::LIGHT_GREEN,
        on_accent: Color32::from_rgb(14, 19, 25),
    };
    pub const LIGHT: Self = Self {
        light: true,
        toolbar: Color32::from_rgb(237, 240, 243),
        panel: Color32::from_rgb(245, 247, 249),
        editor: Color32::WHITE,
        accent: Color32::from_rgb(0, 105, 103),
        muted: Color32::from_rgb(85, 99, 112),
        text: Color32::from_rgb(28, 36, 45),
        border: Color32::from_rgb(176, 188, 199),
        selection: Color32::from_rgb(219, 241, 240),
        error: Color32::from_rgb(177, 25, 40),
        warning: Color32::from_rgb(136, 82, 0),
        success: Color32::from_rgb(28, 112, 48),
        on_accent: Color32::WHITE,
    };

    /// Reads [`Palette::to_text`]; names this version does not know are left out, and colours
    /// that are missing are the mode's own.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut parts = text.trim().split(';');
        let mut palette = match parts.next()? {
            "light" => Self::LIGHT,
            "dark" => Self::DARK,
            _ => return None,
        };
        for part in parts {
            let (name, hex) = part.split_once("=#")?;
            if hex.len() != 6 {
                return None;
            }
            let n = u32::from_str_radix(hex, 16).ok()?;
            palette.put(
                name,
                Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8),
            );
        }
        Some(palette)
    }
}

thread_local! {
    static CURRENT: Cell<Palette> = const { Cell::new(Palette::DARK) };
    /// Whether the window follows the system's light or dark mode.
    static FOLLOWS: Cell<bool> = const { Cell::new(false) };
}

pub fn light() -> bool {
    CURRENT.get().light
}

/// Uses `palette` from now on, for the functions here and for egui's own widgets.
pub fn set(ctx: &egui::Context, palette: Palette) {
    CURRENT.set(palette);
    ctx.set_global_style(style());
}

/// The look of a tool's window: the system's font, and the colours of the Studio that started
/// it, or else light or dark as the system's windows are.
pub fn start(ctx: &egui::Context) {
    font(ctx);
    let given = std::env::var(THEME_VARIABLE)
        .ok()
        .and_then(|text| Palette::from_text(&text));
    FOLLOWS.set(given.is_none());
    match given {
        Some(palette) => {
            fix(ctx, palette);
        }
        None => follow(ctx),
    }
}

/// One palette whatever the system's mode is.
pub fn fix(ctx: &egui::Context, palette: Palette) {
    FOLLOWS.set(false);
    ctx.set_theme(if palette.light {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });
    set(ctx, palette);
}

/// Called each frame: changes the colours when the system changes mode.
pub fn follow(ctx: &egui::Context) {
    if !FOLLOWS.get() {
        return;
    }
    let palette = match ctx.theme() {
        egui::Theme::Light => Palette::LIGHT,
        egui::Theme::Dark => Palette::DARK,
    };
    // The two modes have a style each in egui: the first frame in one gives it ours.
    let id = egui::Id::unique(("procerion-ui-look", palette.light));
    if CURRENT.get() != palette || ctx.data(|d| d.get_temp::<bool>(id)).is_none() {
        ctx.data_mut(|d| d.insert_temp(id, true));
        set(ctx, palette);
    }
}

/// Uses the installed system font; proprietary font files are never redistributed.
pub fn font(ctx: &egui::Context) {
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
    #[cfg(not(windows))]
    let _ = ctx;
}

/// egui's style in the current colours.
pub fn style() -> egui::Style {
    let line = |color| Stroke::new(1_f32, color);
    let rgb = Color32::from_rgb;
    let mut style = egui::Style {
        visuals: if light() {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        },
        ..Default::default()
    };
    let visuals = &mut style.visuals;
    let widgets = &mut visuals.widgets;
    if light() {
        widgets.noninteractive.fg_stroke = line(text());
        widgets.noninteractive.bg_stroke = line(border());
        widgets.inactive.bg_fill = Color32::WHITE;
        widgets.inactive.weak_bg_fill = rgb(234, 238, 242);
        widgets.inactive.bg_stroke = line(border());
        widgets.inactive.fg_stroke = line(text());
        widgets.hovered.bg_fill = selection();
        widgets.hovered.weak_bg_fill = selection();
        widgets.hovered.bg_stroke = line(accent());
        widgets.hovered.fg_stroke = line(text());
        widgets.active.bg_fill = selection();
        widgets.active.weak_bg_fill = selection();
        widgets.active.bg_stroke = Stroke::new(1.5_f32, accent());
        widgets.active.fg_stroke = line(text());
    } else {
        widgets.noninteractive.weak_bg_fill = rgb(27, 35, 44);
        widgets.noninteractive.bg_stroke = line(rgb(43, 54, 66));
        widgets.inactive.bg_fill = rgb(43, 54, 66);
        widgets.inactive.weak_bg_fill = rgb(31, 40, 50);
        widgets.inactive.bg_stroke = line(rgb(70, 87, 105));
        widgets.hovered.bg_fill = rgb(40, 57, 73);
        widgets.hovered.weak_bg_fill = rgb(34, 48, 62);
        widgets.hovered.bg_stroke = line(rgb(112, 136, 157));
        widgets.hovered.fg_stroke = line(Color32::WHITE);
        widgets.active.bg_fill = rgb(93, 66, 30);
        widgets.active.bg_stroke = line(accent());
        widgets.active.fg_stroke = line(Color32::WHITE);
    }
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(4);
        // A control that grows under the pointer makes the row beside it look restless.
        widget.expansion = 0.0;
    }
    // The title bar of windows, and a menu button while its menu is open.
    widgets.open.weak_bg_fill = toolbar();
    widgets.open.bg_stroke = line(border());
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    visuals.window_corner_radius = egui::CornerRadius::same(8);
    visuals.menu_corner_radius = egui::CornerRadius::same(6);
    visuals.window_stroke = line(border());
    visuals.override_text_color = Some(text());
    visuals.panel_fill = panel();
    visuals.window_fill = panel();
    visuals.extreme_bg_color = editor();
    visuals.faint_bg_color = toolbar();
    visuals.selection.bg_fill = selection();
    visuals.selection.stroke = line(accent());
    visuals.hyperlink_color = accent();
    visuals.warn_fg_color = warning();
    visuals.error_fg_color = error();
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(9.0, 4.0);
    style.spacing.interact_size.y = 23.0;
    // A menu with long lines or fields grows to this.
    style.spacing.default_area_size.x = 400.0;
    // egui shades the edges of what scrolls, also over code and diagrams; the wide tables have
    // their own shade, towards the side with more.
    style.spacing.scroll.fade.strength = 0.0;
    style.spacing.indent = 16.0;
    for (kind, size) in [
        (TextStyle::Body, 14.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Small, 12.0),
        (TextStyle::Heading, 17.0),
    ] {
        style
            .text_styles
            .insert(kind, FontId::new(size, FontFamily::Proportional));
    }
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.0, FontFamily::Monospace),
    );
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_travels_as_text() {
        let mut palette = Palette::LIGHT;
        palette.accent = Color32::from_rgb(1, 2, 3);
        assert_eq!(Palette::from_text(&palette.to_text()), Some(palette));
        // From a newer Studio: an unknown colour is left out, the rest is used.
        let text = "dark;glow=#112233;accent=#ff0000";
        assert_eq!(Palette::from_text(text).unwrap().accent, Color32::RED);
        assert_eq!(Palette::from_text("dark"), Some(Palette::DARK));
        for bad in ["", "blue", "dark;accent=red", "light;accent=#12345é"] {
            assert_eq!(Palette::from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_window_that_follows_the_system_changes_with_it() {
        let ctx = egui::Context::default();
        FOLLOWS.set(true);
        for theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            ctx.set_theme(theme);
            let _ = crate::preview::run(&ctx, Default::default(), |ctx| {
                follow(ctx);
                assert_eq!(light(), theme == egui::Theme::Light);
                assert_eq!(ctx.global_style().visuals.panel_fill, panel());
            });
        }
    }
}
