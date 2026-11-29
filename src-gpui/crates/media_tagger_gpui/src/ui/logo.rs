//! The Tagrove logo (`assets/tagrove.svg` of this crate, the image the Tauri header
//! showed), drawn in its own colours.

use std::sync::{Arc, LazyLock};

use gpui::{img, px, Image, ImageFormat, Img, Styled as _};

/// The logo file, built into the binary.
pub const LOGO_SVG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/tagrove.svg"));

static LOGO: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Svg, LOGO_SVG.to_vec())));

/// The logo, `size` CSS pixels square.
pub fn logo(size: f32) -> Img {
    img(LOGO.clone()).size(px(size)).flex_none()
}
