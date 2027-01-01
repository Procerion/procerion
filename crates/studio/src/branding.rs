//! Local, data-only appearance profiles. No executable extensions or project changes.
use eframe::egui::{self, Color32};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub schema_version: u32,
    pub name: String,
    pub base: String,
    #[serde(default)]
    pub palette: BTreeMap<String, String>,
    #[serde(default)]
    pub branding: Branding,
}
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Branding {
    pub company: String,
    pub product: String,
    pub subtitle: String,
    pub logo: Option<String>,
    pub splash_image: Option<String>,
}
impl Default for Branding {
    fn default() -> Self {
        Self {
            company: "Procerion".into(),
            product: "Procerion Logic Studio".into(),
            subtitle: "Automation engineering".into(),
            logo: None,
            splash_image: None,
        }
    }
}
#[derive(Clone)]
struct Active {
    definition: Definition,
    root: PathBuf,
    colors: BTreeMap<String, Color32>,
    key: String,
}
thread_local! {static ACTIVE:std::cell::RefCell<Option<Arc<Active>>>=const{std::cell::RefCell::new(None)};}
const COLORS: &[&str] = &[
    "header",
    "toolbar",
    "panel",
    "editor",
    "accent",
    "brand",
    "muted",
    "text",
    "border",
    "selection",
    "wire",
    "error",
    "warning",
    "info",
    "success",
    "type_color",
    "on_accent",
];
fn parse_color(text: &str) -> Result<Color32, String> {
    let hex = text.strip_prefix('#').ok_or("Colors must use #RRGGBB")?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Colors must use #RRGGBB".into());
    }
    let n = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
    Ok(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
fn validate(definition: &Definition) -> Result<BTreeMap<String, Color32>, String> {
    if definition.schema_version != 1
        || definition.name.trim().is_empty()
        || definition.name.len() > 100
    {
        return Err("Invalid theme schema or name".into());
    }
    if !["dark", "light", "light-red", "light-green", "light-teal", "abb", "wago", "phoenix-contact"].contains(&definition.base.as_str()) {
        return Err("Unknown base theme".into());
    }
    for text in [
        &definition.branding.company,
        &definition.branding.product,
        &definition.branding.subtitle,
    ] {
        if text.len() > 160 || text.chars().any(char::is_control) {
            return Err("Invalid branding text".into());
        }
    }
    for asset in [&definition.branding.logo, &definition.branding.splash_image]
        .into_iter()
        .flatten()
    {
        if asset.is_empty()
            || !Path::new(asset)
                .components()
                .all(|p| matches!(p, Component::Normal(_)))
        {
            return Err("Brand assets must be relative paths inside the theme folder".into());
        }
    }
    definition
        .palette
        .iter()
        .map(|(key, value)| {
            if !COLORS.contains(&key.as_str()) {
                return Err(format!("Unknown palette entry: {key}"));
            }
            Ok((key.clone(), parse_color(value)?))
        })
        .collect()
}
pub fn clear() {
    ACTIVE.with_borrow_mut(|p| *p = None);
}
pub fn load(path: &Path) -> Result<String, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("Theme definition exceeds 64 KiB".into());
    }
    let definition: Definition =
        toml::from_str(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let colors = validate(&definition)?;
    let base = definition.base.clone();
    let root = path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Theme folder is missing")?
        .to_owned();
    let key = format!("{}-{:?}", path.display(), std::time::SystemTime::now());
    ACTIVE.with_borrow_mut(|p| {
        *p = Some(Arc::new(Active {
            definition,
            root,
            colors,
            key,
        }))
    });
    Ok(base)
}
pub fn color(key: &str, fallback: Color32) -> Color32 {
    ACTIVE.with_borrow(|p| {
        p.as_ref()
            .and_then(|p| p.colors.get(key).copied())
            .unwrap_or(fallback)
    })
}
pub fn company() -> String {
    ACTIVE.with_borrow(|p| {
        p.as_ref().map_or_else(
            || "Procerion".into(),
            |p| p.definition.branding.company.clone(),
        )
    })
}
pub fn product() -> String {
    ACTIVE.with_borrow(|p| {
        p.as_ref().map_or_else(
            || "Procerion Logic Studio".into(),
            |p| p.definition.branding.product.clone(),
        )
    })
}
pub fn subtitle() -> String {
    ACTIVE.with_borrow(|p| {
        p.as_ref().map_or_else(
            || "Automation engineering".into(),
            |p| p.definition.branding.subtitle.clone(),
        )
    })
}
pub fn read_image(path: &Path) -> Result<egui::ColorImage, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Image exceeds 8 MiB".into());
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if w > 4096 || h > 4096 {
        return Err("Image exceeds 4096 x 4096".into());
    }
    let rgba = image::load_from_memory(&bytes)
        .map_err(|e| e.to_string())?
        .thumbnail(1280, 800)
        .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}
pub fn texture(ctx: &egui::Context, splash: bool) -> Option<egui::TextureHandle> {
    let active = ACTIVE.with_borrow(|p| p.clone())?;
    let name = if splash {
        active.definition.branding.splash_image.as_ref()
    } else {
        active.definition.branding.logo.as_ref()
    }?;
    let id = egui::Id::unique(("branding-image", &active.key, splash));
    if let Some(result) = ctx.data(|d| d.get_temp::<Result<egui::TextureHandle, String>>(id)) {
        return result.ok();
    }
    let result:Result<egui::TextureHandle,String> = (|| {
        let path = active
            .root
            .join(name)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !path.starts_with(&active.root) {
            return Err("Brand image leaves theme folder".into());
        }
        let image = read_image(&path)?;
        Ok(ctx.load_texture(
            format!("brand-{}-{splash}", active.key),
            image,
            Default::default(),
        ))
    })();
    ctx.data_mut(|d| d.insert_temp(id, result.clone()));
    result.ok()
}
/// The brand first in the window: the theme's own logo, the project's logo and name, or the
/// name of a theme's company that has no logo.
pub fn head(ui: &mut egui::Ui, height: f32) {
    if logo(ui, height) {
        return;
    }
    if own() {
        procerion_ui::brand::mark(ui, height * 0.75);
    } else {
        crate::icons::icon(ui, crate::icons::Icon::Catalog);
    }
    ui.strong(company());
}
/// Whether the theme leaves the name as it is, so the project's own logo belongs beside it.
fn own() -> bool {
    company() == Branding::default().company
}
/// The project's banner for the splash, when the theme has no brand of its own.
pub fn banner(ctx: &egui::Context, width: f32) -> Option<egui::TextureHandle> {
    if !own() {
        return None;
    }
    let light = crate::theme::light();
    let pixels = (width * ctx.pixels_per_point()).round().max(1.) as u32;
    let id = egui::Id::unique(("procerion-banner", light, pixels));
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let file: &[u8] = if light {
        include_bytes!("../assets/banner-light.png")
    } else {
        include_bytes!("../assets/banner-dark.png")
    };
    // Premultiplied before it is made smaller, or the clear pixels leave a dark edge.
    let mut image = image::load_from_memory(file).ok()?.into_rgba8();
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let part = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
        pixel.0 = [part(r), part(g), part(b), a];
    }
    let height = pixels * image.height() / image.width();
    let image = image::imageops::thumbnail(&image, pixels, height.max(1));
    let image = egui::ColorImage::from_rgba_premultiplied(
        [image.width() as usize, image.height() as usize],
        &image,
    );
    let texture = ctx.load_texture("procerion-banner", image, Default::default());
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}
fn logo(ui:&mut egui::Ui,height:f32)->bool {
    if let Some(texture)=texture(ui.ctx(),false){let size=texture.resolution_vec2();let scale=(height/size.y).min(160./size.x);ui.add(egui::Image::new(&texture).fit_to_exact_size(size*scale));true}else{false}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_profiles_and_rejects_bad_palette_and_escaping_assets() {
        let mut definition: Definition = toml::from_str(
            "schema_version=1\nname='Demo'\nbase='light'\n[palette]\naccent='#006967'\n",
        )
        .unwrap();
        assert!(validate(&definition).is_ok());
        definition.palette.insert("accent".into(), "#xyzxyz".into());
        assert!(validate(&definition).is_err());
        definition.palette.clear();
        definition.branding.logo = Some("../logo.png".into());
        assert!(validate(&definition).is_err());
        definition.branding.logo = Some("assets/logo.png".into());
        assert!(validate(&definition).is_ok());
    }
    #[test]
    fn builtin_files_parse() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        for name in ["dark", "light-red", "light-green", "light-teal", "custom-example"] {
            let definition: Definition = toml::from_str(
                &std::fs::read_to_string(root.join(name).join("theme.toml")).unwrap(),
            )
            .unwrap();
            assert!(validate(&definition).is_ok());
        }
    }
    #[test]
    fn invalid_reload_preserves_last_good_brand_and_palette(){
        let root=std::env::temp_dir().join(format!("procerion-brand-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();let file=root.join("theme.toml");
        std::fs::write(&file,"schema_version=1\nname='Custom'\nbase='light'\n[palette]\naccent='#123456'\n[branding]\ncompany='Test Company'\n").unwrap();
        assert_eq!(load(&file).unwrap(),"light");assert_eq!(company(),"Test Company");assert_eq!(color("accent",Color32::BLACK),Color32::from_rgb(0x12,0x34,0x56));
        std::fs::write(&file,"schema_version=2\nname='Bad'\nbase='light'\n").unwrap();assert!(load(&file).is_err());assert_eq!(company(),"Test Company");
        clear();std::fs::remove_file(file).unwrap();std::fs::remove_dir(root).unwrap();
    }

}
