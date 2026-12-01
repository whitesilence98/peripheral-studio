//! Device artwork. A photo when one is shipped for this exact hardware, nothing
//! otherwise — the card keeps its type plate. Keyed by `(vid, pid)`, never by
//! product string, which differs per firmware locale and per Windows install
//! (plan §5).
use std::collections::HashMap;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use peripheral_core::HardwareId;

/// Compiled in, so a wrong filename fails the build instead of painting blank.
///
/// Empty means no device has art yet: every card falls back to its type plate,
/// which is exactly how the shell renders today. To add one, drop a PNG under
/// `crates/desktop/assets/devices/` and add a row here:
///
/// ```ignore
/// (HardwareId { vid: 0x1532, pid: 0xb007 },
///  include_bytes!("../../assets/devices/1532-b007.png")),
/// ```
///
/// ponytail: one photo per `(vid, pid)`. Add variants when two devices sharing
/// ids actually look different.
const PHOTOS: &[(HardwareId, &[u8])] = &[];

/// Decoded textures, one per device that has a photo.
///
/// Owned by `Shell` (it is view state, like `theme`), so a rescan does not
/// re-decode and the shell stays testable without a renderer.
#[derive(Default)]
pub struct Art {
    cache: HashMap<(u16, u16), Option<TextureHandle>>,
}

impl Art {
    /// `None` when no photo is shipped for this device, or the file will not
    /// decode — the caller falls back to the drawn plate either way.
    pub fn texture(&mut self, ctx: &Context, id: HardwareId) -> Option<&TextureHandle> {
        self.cache
            .entry((id.vid, id.pid))
            .or_insert_with(|| decode(ctx, id))
            .as_ref()
    }
}

fn decode(ctx: &Context, id: HardwareId) -> Option<TextureHandle> {
    let bytes = PHOTOS.iter().find(|(hw, _)| *hw == id)?.1;
    decode_bytes(ctx, bytes.to_vec())
}

/// Split out from `decode` so a test can hand it a PNG it built itself.
fn decode_bytes(ctx: &Context, bytes: Vec<u8>) -> Option<TextureHandle> {
    let img = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(
        "device photo",
        color,
        TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Art, PHOTOS, decode_bytes};

    /// Catches a mis-cropped or fully transparent file without opening the app.
    #[test]
    fn every_shipped_photo_decodes_and_is_not_blank() {
        for (id, bytes) in PHOTOS {
            let img = image::load_from_memory(bytes)
                .unwrap_or_else(|e| panic!("{id:?}: {e}"))
                .to_rgba8();
            assert!(img.width() >= 64 && img.height() >= 64, "{id:?} is tiny");
            assert!(
                img.pixels()
                    .any(|p| p[3] > 0 && (p[0] > 8 || p[1] > 8 || p[2] > 8)),
                "{id:?} decoded to a blank image"
            );
        }
    }

    #[test]
    fn a_device_with_no_photo_falls_back() {
        let ctx = egui::Context::default();
        let mut art = Art::default();
        let vxe = peripheral_core::HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        };
        assert!(art.texture(&ctx, vxe).is_none());
        // Asking twice must not decode twice; the cache holds the `None`.
        assert!(art.texture(&ctx, vxe).is_none());
    }

    /// The decode path itself, against a PNG written in the test — so a broken
    /// encoder/decoder pairing fails here rather than as a blank tile.
    #[test]
    fn a_decodable_png_becomes_a_texture() {
        let img = image::RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba([(x * 4) as u8, (y * 4) as u8, 0x40, 0xff])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();

        let ctx = egui::Context::default();
        let tex = decode_bytes(&ctx, png.into_inner()).expect("decoded");
        assert_eq!(tex.size(), [64, 64]);
    }

    #[test]
    fn garbage_is_not_a_texture() {
        let ctx = egui::Context::default();
        assert!(decode_bytes(&ctx, b"not a png".to_vec()).is_none());
    }
}
