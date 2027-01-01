use egui::{self, pos2, vec2, Color32, Rect};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::{Arc, Weak};

/// Encoded size limit for one embedded picture, in data URL characters.
pub const MAX_IMAGE_CHARS: usize = 700 * 1024;
/// Combined limit for all pictures in one design.
pub const MAX_DESIGN_IMAGE_CHARS: usize = 6 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EDGE: u32 = 1280;
const PNG: &str = "data:image/png;base64,";
const JPEG: &str = "data:image/jpeg;base64,";
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A picture embedded as a PNG or JPEG data URL. Clones share the text, so undo history
/// and texture caching stay cheap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageData(Arc<str>);

impl Serialize for ImageData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ImageData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self(text.into()))
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Contain,
    Cover,
    Stretch,
}

impl ImageFit {
    pub const ALL: [Self; 3] = [Self::Contain, Self::Cover, Self::Stretch];

    pub fn label(self) -> &'static str {
        match self {
            Self::Contain => "Fit inside",
            Self::Cover => "Fill and crop",
            Self::Stretch => "Stretch",
        }
    }

    pub fn is_contain(&self) -> bool {
        *self == Self::Contain
    }
}

impl ImageData {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn payload(&self) -> Option<&str> {
        self.0
            .strip_prefix(PNG)
            .or_else(|| self.0.strip_prefix(JPEG))
    }

    /// Only base64 PNG or JPEG data URLs are accepted, so the text is safe as an `img` source.
    pub fn valid(&self) -> bool {
        self.is_empty()
            || (self.len() <= MAX_IMAGE_CHARS
                && self.payload().is_some_and(|payload| {
                    payload.len().is_multiple_of(4)
                        && payload
                            .trim_end_matches('=')
                            .bytes()
                            .all(|byte| value(byte).is_some())
                }))
    }

    pub fn decode(&self) -> Option<image::RgbaImage> {
        let bytes = decode_base64(self.payload()?)?;
        image::load_from_memory(&bytes)
            .ok()
            .map(|image| image.to_rgba8())
    }

    pub fn from_file(path: &std::path::Path) -> Result<Self, String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|error| error.to_string())?
            .take(MAX_SOURCE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_SOURCE_BYTES {
            return Err("Picture exceeds 32 MiB.".into());
        }
        let image = image::load_from_memory(&bytes)
            .map_err(|_| "Unsupported picture. Use PNG, JPEG or BMP.".to_owned())?;
        Self::from_image(image)
    }

    /// Scales the picture down to at most 1280 px and re-encodes it until it fits the limit.
    pub fn from_image(mut image: image::DynamicImage) -> Result<Self, String> {
        use image::imageops::FilterType;
        if image.width() > MAX_EDGE || image.height() > MAX_EDGE {
            image = image.resize(MAX_EDGE, MAX_EDGE, FilterType::Triangle);
        }
        let opaque = image.to_rgba8().pixels().all(|pixel| pixel[3] == u8::MAX);
        loop {
            let mut bytes = Vec::new();
            let prefix = if opaque {
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 80)
                    .encode_image(&image.to_rgb8())
                    .map_err(|error| error.to_string())?;
                JPEG
            } else {
                image
                    .write_to(
                        &mut std::io::Cursor::new(&mut bytes),
                        image::ImageFormat::Png,
                    )
                    .map_err(|error| error.to_string())?;
                PNG
            };
            if prefix.len() + bytes.len().div_ceil(3) * 4 <= MAX_IMAGE_CHARS {
                return Ok(Self(format!("{prefix}{}", encode_base64(&bytes)).into()));
            }
            if image.width().max(image.height()) <= 160 {
                return Err("Picture is too detailed to embed. Use a smaller picture.".into());
            }
            image = image.resize(
                image.width() * 3 / 4,
                image.height() * 3 / 4,
                FilterType::Triangle,
            );
        }
    }
}

fn value(byte: u8) -> Option<u32> {
    let value = match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(u32::from(value))
}

/// Standard base64 with padding.
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let triple = byte(0) << 16 | byte(1) << 8 | byte(2);
        for index in 0..4 {
            text.push(if index <= chunk.len() {
                char::from(ALPHABET[(triple >> (18 - 6 * index)) as usize & 63])
            } else {
                '='
            });
        }
    }
    text
}

/// Decodes standard padded base64, or `None` for anything else.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let groups = bytes.len() / 4;
    let mut decoded = Vec::with_capacity(groups * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let padding = chunk.iter().rev().take_while(|&&byte| byte == b'=').count();
        if padding > 2 || (padding > 0 && index + 1 != groups) {
            return None;
        }
        let mut triple = 0;
        for &byte in &chunk[..4 - padding] {
            triple = triple << 6 | value(byte)?;
        }
        triple <<= 6 * padding;
        decoded.extend_from_slice(&triple.to_be_bytes()[1..4 - padding]);
    }
    Some(decoded)
}

#[derive(Clone, Default)]
struct TextureCache(Vec<(Weak<str>, Option<egui::TextureHandle>)>);

fn texture(ctx: &egui::Context, image: &ImageData) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("visu-image-textures");
    let cached = ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<TextureCache>(id);
        cache.0.retain(|(source, _)| source.strong_count() > 0);
        cache
            .0
            .iter()
            .find(|(source, _)| std::ptr::addr_eq(source.as_ptr(), Arc::as_ptr(&image.0)))
            .map(|(_, texture)| texture.clone())
    });
    if let Some(texture) = cached {
        return texture;
    }
    let texture = image.decode().map(|pixels| {
        let size = [pixels.width() as usize, pixels.height() as usize];
        ctx.load_texture(
            "visu-image",
            egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()),
            egui::TextureOptions::LINEAR,
        )
    });
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<TextureCache>(id)
            .0
            .push((Arc::downgrade(&image.0), texture.clone()));
    });
    texture
}

/// Paints the picture, or a placeholder that explains how to add one.
pub fn paint(
    painter: &egui::Painter,
    rect: Rect,
    image: &ImageData,
    fit: ImageFit,
    colors: crate::visu_native::Colors,
    scale: f32,
) {
    let Some(texture) = (!image.is_empty())
        .then(|| texture(painter.ctx(), image))
        .flatten()
    else {
        painter.rect(
            rect,
            4.,
            colors.editor,
            egui::Stroke::new(1.0_f32, colors.border),
            egui::StrokeKind::Inside,
        );
        let icon = (rect.height() * 0.3)
            .min(rect.width() * 0.3)
            .min(36. * scale);
        crate::visu_lucide::paint(
            painter,
            Rect::from_center_size(rect.center() - vec2(0., icon * 0.3), vec2(icon, icon)),
            "image",
            colors.muted,
        );
        if rect.height() > 70. * scale {
            painter.text(
                rect.center() + vec2(0., icon * 0.5 + 8. * scale),
                egui::Align2::CENTER_CENTER,
                if image.is_empty() {
                    "Choose a picture in Properties"
                } else {
                    "Picture unavailable"
                },
                egui::FontId::proportional((11. * scale).max(7.)),
                colors.muted,
            );
        }
        return;
    };
    let size = texture.resolution_vec2();
    let full = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let (target, uv) = match fit {
        ImageFit::Stretch => (rect, full),
        ImageFit::Contain => {
            let factor = (rect.width() / size.x).min(rect.height() / size.y);
            (Rect::from_center_size(rect.center(), size * factor), full)
        }
        ImageFit::Cover => {
            let factor = (rect.width() / size.x).max(rect.height() / size.y);
            let visible = vec2(
                rect.width() / (size.x * factor),
                rect.height() / (size.y * factor),
            );
            (rect, Rect::from_center_size(pos2(0.5, 0.5), visible))
        }
    };
    painter.image(texture.id(), target, uv, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrips_every_padding_length_and_rejects_garbage() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(decode_base64(&encode_base64(bytes)).unwrap(), bytes);
        }
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        for text in ["Zm8", "Zm=8", "Z===", "Zm8=Zm8=", "Zm8*"] {
            assert!(decode_base64(text).is_none(), "{text}");
        }
    }

    #[test]
    fn imported_pictures_are_scaled_embedded_and_validated() {
        let photo = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(2400, 1200, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8])
        }));
        let data = ImageData::from_image(photo).unwrap();
        assert!(data.as_str().starts_with(JPEG));
        assert!(data.valid());
        let decoded = data.decode().unwrap();
        assert!(decoded.width() <= MAX_EDGE && decoded.height() <= MAX_EDGE);
        assert_eq!(decoded.width(), 2 * decoded.height());

        let logo = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(64, 32, |x, _| {
            image::Rgba([255, 128, 0, if x < 32 { 0 } else { 255 }])
        }));
        let data = ImageData::from_image(logo).unwrap();
        assert!(data.as_str().starts_with(PNG));
        assert_eq!(data.decode().unwrap().get_pixel(0, 0)[3], 0);

        for text in [
            "javascript:alert(1)",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "data:image/png;base64,abc\"",
            "data:image/png;base64,Zm8",
        ] {
            assert!(!ImageData(text.into()).valid(), "{text}");
        }
        assert!(ImageData::default().valid());
    }
}
