//! The app icon, the bar heart (`packaging/icons`). An image, not a gpui `svg`, because gpui
//! paints an `svg` in one color and the icon has several.

use std::sync::{Arc, LazyLock};

use gpui_kit::*;

/// The largest size, in pixels, that takes the small drawing: under it the bars of the large one
/// blur together.
const SMALL_UP_TO: f32 = 24.0;

fn svg_image(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))
}

// Parsed once and shared, so gpui's image cache keeps one rasterization per size.
static LARGE: LazyLock<Arc<Image>> =
    LazyLock::new(|| svg_image(include_bytes!("../../assets/latexo.svg")));
static SMALL: LazyLock<Arc<Image>> =
    LazyLock::new(|| svg_image(include_bytes!("../../assets/latexo-small.svg")));

/// The icon, `size` logical pixels square.
pub fn logo(size: f32) -> Img {
    let image = if size <= SMALL_UP_TO { &SMALL } else { &LARGE };
    img(Arc::clone(image)).flex_none().size(px(size))
}
