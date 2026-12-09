//! The tag icon encoder (ADR 0081): any supported picture becomes the 32 px square PNG a
//! tag stores. Pure (no database, no files); shared by the tag use cases (an icon chosen
//! from a file) and the metadata import (an icon entry of the archive).

use std::io::Cursor;

use image::{imageops::FilterType, metadata::Orientation, ImageDecoder, ImageEncoder};

use crate::{
    db,
    error::{AppError, AppResult},
    models::{tag_errors, TAG_ICON_SIZE},
};

/// The largest picture file an icon is made from.
pub const MAX_TAG_ICON_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
/// The most pixels of a picture an icon is made from (checked from the header, before
/// the picture is decoded).
pub const MAX_TAG_ICON_SOURCE_PIXELS: u64 = 40_000_000;

fn refused(text: &str) -> AppError {
    AppError::Message(text.to_string())
}

/// A tag icon from the bytes of a PNG, JPEG, WebP or GIF picture (the first frame of an
/// animation): the EXIF orientation applied, the centred square cut out, scaled to
/// [`TAG_ICON_SIZE`] square and encoded as an RGBA PNG. A picture of more than
/// [`MAX_TAG_ICON_SOURCE_PIXELS`] is refused from its header, before it is decoded.
pub fn encode_tag_icon(bytes: &[u8]) -> AppResult<Vec<u8>> {
    let unreadable = |_| refused(tag_errors::ICON_UNREADABLE);
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(unreadable)?;
    if !matches!(
        reader.format(),
        Some(
            image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::WebP
                | image::ImageFormat::Gif
        )
    ) {
        return Err(refused(tag_errors::ICON_UNREADABLE));
    }
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| refused(tag_errors::ICON_UNREADABLE))?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return Err(refused(tag_errors::ICON_UNREADABLE));
    }
    if u64::from(width) * u64::from(height) > MAX_TAG_ICON_SOURCE_PIXELS {
        return Err(refused(tag_errors::ICON_TOO_MANY_PIXELS));
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder)
        .map_err(|_| refused(tag_errors::ICON_UNREADABLE))?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let side = width.min(height);
    let icon = picture
        .crop_imm((width - side) / 2, (height - side) / 2, side, side)
        .resize_exact(TAG_ICON_SIZE, TAG_ICON_SIZE, FilterType::Lanczos3)
        .to_rgba8();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            icon.as_raw(),
            TAG_ICON_SIZE,
            TAG_ICON_SIZE,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| AppError::Anyhow(error.into()))?;
    if png.len() > db::MAX_TAG_ICON_BYTES {
        return Err(refused(tag_errors::ICON_FILE_TOO_LARGE));
    }
    Ok(png)
}
