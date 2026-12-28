//! The project's logo, for windows, taskbars and pages. The files in assets/ are made from
//! branding/ by scripts/brand-assets.mjs.
use egui::{Color32, ColorImage, IconData, Rect, TextureHandle, TextureOptions};
use std::sync::{Arc, OnceLock};

/// The logo's coverage, one byte per pixel.
const MARK: &[u8] = include_bytes!("../assets/mark.alpha");
const WIDTH: usize = 280;
const HEIGHT: usize = 200;
const COLOR: [u8; 3] = [0xff, 0xa3, 0x1a];

/// The icon of a window (`ViewportBuilder::with_icon`), 256 px square.
pub fn icon() -> Arc<IconData> {
    static ICON: OnceLock<Arc<IconData>> = OnceLock::new();
    ICON.get_or_init(|| {
        const SIZE: usize = 256;
        let height = SIZE * HEIGHT / WIDTH;
        let mark = shrink(SIZE, height);
        let mut rgba = [COLOR[0], COLOR[1], COLOR[2], 0].repeat(SIZE * SIZE);
        let first = (SIZE - height) / 2 * SIZE;
        for (index, alpha) in mark.iter().enumerate() {
            rgba[(first + index) * 4 + 3] = *alpha;
        }
        Arc::new(IconData {
            rgba,
            width: SIZE as u32,
            height: SIZE as u32,
        })
    })
    .clone()
}

/// The logo in a row of a page, `height` points high.
pub fn mark(ui: &mut egui::Ui, height: f32) -> egui::Response {
    let size = egui::vec2(height * WIDTH as f32 / HEIGHT as f32, height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let scale = ui.ctx().pixels_per_point();
    let pixels = [
        ((size.x * scale).round() as usize).clamp(1, WIDTH),
        ((size.y * scale).round() as usize).clamp(1, HEIGHT),
    ];
    let texture = texture(ui.ctx(), pixels);
    let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
    ui.painter()
        .image(texture.id(), rect, whole, Color32::WHITE);
    response
}

/// Drawn at the size it is shown, so small logos stay sharp.
fn texture(ctx: &egui::Context, [width, height]: [usize; 2]) -> TextureHandle {
    let id = egui::Id::new(("procerion-mark", width, height));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let [r, g, b] = COLOR;
    let pixels = shrink(width, height)
        .into_iter()
        .map(|alpha| Color32::from_rgba_unmultiplied(r, g, b, alpha))
        .collect();
    let image = ColorImage {
        size: [width, height],
        pixels,
    };
    let texture = ctx.load_texture("procerion-mark", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

/// The coverage at another size: the average of what each new pixel covers.
fn shrink(width: usize, height: usize) -> Vec<u8> {
    let span = |at: usize, of: usize, from: usize| {
        let scale = from as f32 / of as f32;
        (at as f32 * scale, (at + 1) as f32 * scale)
    };
    let part = |at: usize, (from, to): (f32, f32)| (at as f32 + 1.).min(to) - (at as f32).max(from);
    let mut result = Vec::with_capacity(width * height);
    for y in 0..height {
        let rows = span(y, height, HEIGHT);
        for x in 0..width {
            let columns = span(x, width, WIDTH);
            let mut sum = 0.;
            for v in rows.0 as usize..(rows.1.ceil() as usize).min(HEIGHT) {
                for u in columns.0 as usize..(columns.1.ceil() as usize).min(WIDTH) {
                    sum += f32::from(MARK[v * WIDTH + u]) * part(v, rows) * part(u, columns);
                }
            }
            let area = (rows.1 - rows.0) * (columns.1 - columns.0);
            result.push((sum / area).round().clamp(0., 255.) as u8);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_the_logo_on_nothing() {
        assert_eq!(MARK.len(), WIDTH * HEIGHT);
        let icon = icon();
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        let alpha = |x: usize, y: usize| icon.rgba[(y * 256 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "the corner is clear");
        assert_eq!(alpha(25, 200), 255, "the foot of the P is filled");
        assert_eq!(&icon.rgba[..3], &COLOR);
    }

    #[test]
    fn a_smaller_logo_keeps_its_weight() {
        let mean =
            |pixels: &[u8]| pixels.iter().map(|p| f32::from(*p)).sum::<f32>() / pixels.len() as f32;
        let small = shrink(28, 20);
        assert_eq!(small.len(), 560);
        assert!((mean(&small) - mean(MARK)).abs() < 1.);
    }

    /// What scripts/brand-assets.mjs writes: the resource holds the images of the icon file.
    #[test]
    fn the_windows_resource_holds_the_icon() {
        let ico = include_bytes!("../assets/procerion.ico");
        let res = include_bytes!("../assets/procerion.res");
        let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
        let count = usize::from(ico[4]);
        assert_eq!(count, 9);
        for image in 0..count {
            let entry = 6 + image * 16;
            let (size, at) = (number(entry + 8), number(entry + 12));
            let data = &ico[at..at + size];
            assert!(res.windows(size).any(|part| part == data), "image {image}");
        }
    }
}
