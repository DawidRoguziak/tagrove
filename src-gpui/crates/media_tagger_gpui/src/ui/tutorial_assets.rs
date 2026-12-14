//! Embedded animated demo GIFs for the first-run onboarding tutorial modal.
//!
//! Each slide in [`media_tagger_client::tutorial::TUTORIAL_SLIDES`] has a matching
//! `720×450` (16:10) animated GIF built directly into the binary from
//! `assets/tutorial/` via `include_bytes!`, keeping Flatpak and AppImage packaging
//! self-contained with zero external data files.

use media_tagger_client::tutorial::TUTORIAL_SLIDES;

/// Embedded GIF bytes for every slide, in the exact order of [`TUTORIAL_SLIDES`].
pub const SLIDE_GIFS: [(&str, &[u8]); 12] = [
    (
        "01-folders.gif",
        include_bytes!("../../assets/tutorial/01-folders.gif"),
    ),
    (
        "02-gallery.gif",
        include_bytes!("../../assets/tutorial/02-gallery.gif"),
    ),
    (
        "03-search.gif",
        include_bytes!("../../assets/tutorial/03-search.gif"),
    ),
    (
        "04-tag-list.gif",
        include_bytes!("../../assets/tutorial/04-tag-list.gif"),
    ),
    (
        "05-lightbox.gif",
        include_bytes!("../../assets/tutorial/05-lightbox.gif"),
    ),
    (
        "06-tagging.gif",
        include_bytes!("../../assets/tutorial/06-tagging.gif"),
    ),
    (
        "07-favorites.gif",
        include_bytes!("../../assets/tutorial/07-favorites.gif"),
    ),
    (
        "08-bulk.gif",
        include_bytes!("../../assets/tutorial/08-bulk.gif"),
    ),
    (
        "09-groups.gif",
        include_bytes!("../../assets/tutorial/09-groups.gif"),
    ),
    (
        "10-tags-v2.gif",
        include_bytes!("../../assets/tutorial/10-tags-v2.gif"),
    ),
    (
        "11-duplicates.gif",
        include_bytes!("../../assets/tutorial/11-duplicates.gif"),
    ),
    (
        "12-appearance.gif",
        include_bytes!("../../assets/tutorial/12-appearance.gif"),
    ),
];

/// Returns the embedded GIF bytes for slide `index` (`0..TUTORIAL_SLIDES.len()`).
pub fn slide_gif(index: usize) -> Option<&'static [u8]> {
    let slide = TUTORIAL_SLIDES.get(index)?;
    SLIDE_GIFS
        .get(index)
        .filter(|(filename, _)| *filename == slide.filename)
        .map(|(_, bytes)| *bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use media_tagger_client::{
        animation::Plays, lightbox::PictureFormat, tutorial::TUTORIAL_SLIDES,
    };

    use super::{slide_gif, SLIDE_GIFS};
    use crate::media::animation::{Fit, FrameSource, Step};

    #[test]
    fn every_tutorial_slide_has_a_valid_embedded_gif() {
        assert_eq!(SLIDE_GIFS.len(), TUTORIAL_SLIDES.len());
        for (index, slide) in TUTORIAL_SLIDES.iter().enumerate() {
            assert_eq!(SLIDE_GIFS[index].0, slide.filename);
            let bytes = slide_gif(index).expect("embedded gif");
            assert!(
                bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a"),
                "{}: missing GIF header",
                slide.filename
            );
            let mut source = FrameSource::from_reader(
                Cursor::new(bytes),
                PictureFormat::Gif,
                Plays::Forever,
                (720, 450),
                Fit::Contain,
            )
            .unwrap_or_else(|| panic!("{}: FrameSource refused GIF", slide.filename));
            assert!(
                matches!(source.decode_next(), Step::Frame(_)),
                "{}: first frame failed to decode",
                slide.filename
            );
        }
        assert!(slide_gif(TUTORIAL_SLIDES.len()).is_none());
    }
}
