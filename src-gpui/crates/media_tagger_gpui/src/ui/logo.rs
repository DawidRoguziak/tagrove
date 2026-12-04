//! The Tagrove logo of each palette (`assets/logo/<palette>.svg` of this crate, copies of
//! `docs/design/logo-<palette>.svg`), drawn in its own colours. The views draw the logo
//! of the palette they are drawn in (plan new-design-v2, D10); the launcher icon of the
//! packages is the Indigo logo whatever the profile prefers.

use std::sync::{Arc, LazyLock};

use gpui::{img, px, Image, ImageFormat, Img, Styled as _};
use media_tagger_client::theme::Palette;

/// The logo files, built into the binary, in the order of [`Palette::ALL`].
const LOGO_FILES: [(Palette, &[u8]); 4] = [
    (
        Palette::Indigo,
        include_bytes!("../../assets/logo/indigo.svg"),
    ),
    (
        Palette::Primer,
        include_bytes!("../../assets/logo/primer.svg"),
    ),
    (
        Palette::Obsidian,
        include_bytes!("../../assets/logo/obsidian.svg"),
    ),
    (
        Palette::TealCoral,
        include_bytes!("../../assets/logo/teal-coral.svg"),
    ),
];

/// The SVG source of `palette`'s logo.
pub fn logo_svg(palette: Palette) -> &'static [u8] {
    LOGO_FILES
        .iter()
        .find(|(owner, _)| *owner == palette)
        .map(|(_, bytes)| *bytes)
        .expect("every palette has a logo (tested)")
}

/// The logos as images, decoded once each, in the order of [`Palette::ALL`].
static LOGOS: LazyLock<[Arc<Image>; 4]> = LazyLock::new(|| {
    Palette::ALL.map(|palette| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            logo_svg(palette).to_vec(),
        ))
    })
});

/// The logo image of `palette`.
pub fn logo_image(palette: Palette) -> Arc<Image> {
    let index = Palette::ALL
        .iter()
        .position(|candidate| *candidate == palette)
        .expect("Palette::ALL lists every palette");
    LOGOS[index].clone()
}

/// `palette`'s logo, `size` CSS pixels square.
pub fn logo(palette: Palette, size: f32) -> Img {
    img(logo_image(palette)).size(px(size)).flex_none()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::TestAppContext;
    use media_tagger_client::theme::Palette;

    use super::{logo_image, logo_svg};

    /// The design file of `palette`'s logo.
    fn design_file(palette: Palette) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/design")
            .join(format!("logo-{}.svg", palette.css_name()));
        std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    #[test]
    fn each_palette_draws_its_own_logo_from_the_design_files() {
        for palette in Palette::ALL {
            assert_eq!(
                logo_svg(palette),
                design_file(palette).as_slice(),
                "assets/logo/{}.svg is a copy of docs/design/logo-{0}.svg",
                palette.css_name()
            );
            assert_eq!(logo_image(palette).bytes(), logo_svg(palette));
        }
        for (index, palette) in Palette::ALL.iter().enumerate() {
            for other in &Palette::ALL[index + 1..] {
                assert_ne!(
                    logo_svg(*palette),
                    logo_svg(*other),
                    "{palette:?} {other:?}"
                );
            }
        }
    }

    /// GPUI's SVG renderer (resvg) draws what the logos use: the gradients, the mask
    /// that cuts the gap around the tag out of the frame, and the eyelet hole of the
    /// even-odd tag.
    #[gpui::test]
    fn the_svg_renderer_draws_the_mask_gradients_and_holes(cx: &mut TestAppContext) {
        let renderer = cx.update(|cx| cx.svg_renderer());
        let mut tag_colors = Vec::new();
        for palette in Palette::ALL {
            let picture = logo_image(palette)
                .to_image_data(renderer.clone())
                .expect("the logo renders");
            let size = picture.size(0);
            let (width, height) = (size.width.0 as usize, size.height.0 as usize);
            assert_eq!(width, height, "{palette:?}: a square picture");
            let bytes = picture.as_bytes(0).expect("a frame");
            // A point of the 512-unit view box.
            let pixel = |x: f32, y: f32| {
                let scale = width as f32 / 512.0;
                let (x, y) = ((x * scale) as usize, (y * scale) as usize);
                let at = (y * width + x) * 4;
                [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
            };
            let alpha = |x, y| pixel(x, y)[3];
            // The frame's left side, the tag's body and the corner outside both.
            assert_eq!(alpha(74.0, 232.0), 255, "{palette:?}: the frame");
            assert_eq!(alpha(380.0, 300.0), 255, "{palette:?}: the tag");
            assert_eq!(alpha(10.0, 10.0), 0, "{palette:?}: the background");
            // The frame's right side passes 13 units above the tag: the mask cuts it.
            assert_eq!(
                alpha(358.0, 150.0),
                255,
                "{palette:?}: the frame above the gap"
            );
            assert_eq!(alpha(358.0, 201.0), 0, "{palette:?}: the masked gap");
            // The eyelet is a hole of the even-odd tag.
            assert_eq!(alpha(294.0, 268.0), 0, "{palette:?}: the eyelet");
            tag_colors.push(pixel(380.0, 300.0));
        }
        for (index, color) in tag_colors.iter().enumerate() {
            assert!(
                !tag_colors[index + 1..].contains(color),
                "each palette's tag has its own colour: {tag_colors:?}"
            );
        }
    }
}
