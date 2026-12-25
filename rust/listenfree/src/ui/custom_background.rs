//! Bounded decode and exact original default assets for GlobalBackground Image
//! mode. Only the local file chosen by the user is read. Nothing is uploaded.
use gpui::RenderImage;
use image::{Frame, ImageFormat, RgbaImage};
use smallvec::smallvec;
use std::{fs::File, io::Read, path::Path, sync::Arc};

const DEFAULT_PASTEL: &str = include_str!("../../assets/images/listenfree/background-pastel.svg");
const DEFAULT_GRAIN: &str = include_str!("../../assets/images/listenfree/background-grain.svg");
const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// SettingsPage.qml uses the jpg/jpeg, png, webp and bmp picker. Check actual
/// contents as well as the extension, bound the encoded input before allocating,
/// and reuse the existing core's allocation and image-dimension limits.
pub(super) fn decode_selected_image(path: &Path) -> anyhow::Result<RgbaImage> {
    anyhow::ensure!(
        path.is_absolute() && !meliora_core::media::is_http_path(path),
        "not a local image path"
    );
    let extension = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let expected = match extension.as_str() {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "webp" => ImageFormat::WebP,
        "bmp" => ImageFormat::Bmp,
        _ => anyhow::bail!("unsupported background image format"),
    };
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    anyhow::ensure!(
        metadata.is_file() && metadata.len() <= MAX_INPUT_BYTES,
        "background image exceeds input limit"
    );
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_INPUT_BYTES + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_INPUT_BYTES,
        "background image exceeds input limit"
    );
    anyhow::ensure!(
        image::guess_format(&bytes)? == expected,
        "background image content does not match file type"
    );
    Ok(meliora_core::media::decode_image_limited(&bytes)?.to_rgba8())
}

fn rasterize_original(svg: &str) -> anyhow::Result<RgbaImage> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())?;
    let size = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| anyhow::anyhow!("background SVG allocation failed"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let mut pixels = pixmap.take();
    // tiny-skia premultiplies; GPUI RenderImage takes straight BGRA. Preserve the
    // transparent grain asset exactly instead of baking it into the blurred layer.
    for p in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(p[3]);
        if alpha > 0 && alpha < 255 {
            for c in 0..3 {
                p[c] = ((u32::from(p[c]) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(size.width(), size.height(), pixels)
        .ok_or_else(|| anyhow::anyhow!("invalid background dimensions"))
}

pub(super) fn original_pastel() -> anyhow::Result<RgbaImage> {
    rasterize_original(DEFAULT_PASTEL)
}
pub(super) fn original_grain() -> anyhow::Result<RgbaImage> {
    rasterize_original(DEFAULT_GRAIN)
}

pub(super) fn into_render_image(mut image: RgbaImage) -> Arc<RenderImage> {
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec![Frame::new(image)]))
}

#[cfg(test)]
mod tests {
    use super::{decode_selected_image, into_render_image, original_grain, original_pastel};
    #[test]
    fn renders_original_assets_with_color_and_alpha() {
        let pastel = original_pastel().unwrap();
        assert_eq!(pastel.dimensions(), (1600, 1000));
        assert_ne!(pastel.get_pixel(20, 20), pastel.get_pixel(1200, 700));
        assert!(pastel.pixels().all(|p| p[3] == 255));
        let grain = original_grain().unwrap();
        assert_eq!(grain.dimensions(), (128, 128));
        assert!(grain.pixels().any(|p| p[3] == 0));
        assert!(grain.pixels().any(|p| p[3] > 0));
        let expected = pastel.get_pixel(20, 20).0;
        let bgra = into_render_image(pastel);
        let i = (20 * 1600 + 20) * 4;
        assert_eq!(
            &bgra.as_bytes(0).unwrap()[i..i + 4],
            &[expected[2], expected[1], expected[0], expected[3]]
        );
    }
    #[test]
    fn refuses_relative_url_and_unknown_formats() {
        for path in [
            "relative.png",
            "https://example.invalid/image.png",
            "/tmp/file.svg",
        ] {
            assert!(decode_selected_image(std::path::Path::new(path)).is_err());
        }
    }
}
