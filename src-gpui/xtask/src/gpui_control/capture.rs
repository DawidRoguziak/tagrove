//! A capture of the private display (port of `capture` of `gpui-control.js`): `import` writes
//! the root window into a file through the guarded X tool runner, and a second program
//! describes the file (`magick identify`; a parameter, so a test needs no ImageMagick).
//! For internal launch settle checks, [`capture_raw`] writes an uncompressed PPM through the
//! same guarded `XTool` and hashes the bytes in-process with SHA-256 to avoid PNG encoding,
//! spawning `magick identify`, and PNG decoding on every settle iteration.

use std::{fs, path::Path};

use sha2::{Digest, Sha256};

use super::{
    settle::{parse_image_info, ImageInfo},
    xtool::{ToolError, XTool},
};

/// Captures the display of `xtool`'s session into `file` and returns what `describe` says of
/// it: signature and size.
pub fn capture(
    xtool: &XTool,
    describe: &dyn Fn(&Path) -> Result<String, String>,
    file: &Path,
) -> Result<ImageInfo, String> {
    let manifest = xtool.manifest();
    let display = manifest
        .get("display")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let arguments = [
        "-display".to_owned(),
        display,
        "-window".to_owned(),
        "root".to_owned(),
        format!("png:{}", file.display()),
    ];
    xtool
        .run("import", &arguments, None)
        .map_err(|ToolError { message, .. }| message)?;
    parse_image_info(Some(&describe(file)?))
}

/// Captures the display of `xtool`'s session as an uncompressed binary PPM (`P6`) into `file`
/// and computes its SHA-256 signature and dimensions in-process. Used for launch settle checks
/// where only pixel equality against baseline/previous captures matters.
pub fn capture_raw(xtool: &XTool, file: &Path) -> Result<ImageInfo, String> {
    let manifest = xtool.manifest();
    let display = manifest
        .get("display")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let arguments = [
        "-display".to_owned(),
        display,
        "-window".to_owned(),
        "root".to_owned(),
        format!("ppm:{}", file.display()),
    ];
    xtool
        .run("import", &arguments, None)
        .map_err(|ToolError { message, .. }| message)?;
    let bytes = fs::read(file).map_err(|error| crate::fsx::node_message(&error, "open", file))?;
    parse_ppm_info(&bytes)
}

/// Parses a binary PPM (`P6`) header for `(width, height)` and hashes the pixel payload with
/// SHA-256 into a 64-character lowercase hex signature.
fn parse_ppm_info(bytes: &[u8]) -> Result<ImageInfo, String> {
    let mut tokens = Vec::with_capacity(4);
    let mut i = 0;
    while tokens.len() < 4 && i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'#' {
            i += 1;
        }
        if i == start {
            break;
        }
        tokens.push(&bytes[start..i]);
    }
    if tokens.len() < 4 || tokens[0] != b"P6" || i >= bytes.len() || !bytes[i].is_ascii_whitespace()
    {
        return Err("Unexpected PPM capture header".to_owned());
    }
    let parse_u64 = |tok: &[u8]| {
        std::str::from_utf8(tok)
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
    };
    let (Some(width), Some(height), Some(maxval)) = (
        parse_u64(tokens[1]),
        parse_u64(tokens[2]),
        parse_u64(tokens[3]),
    ) else {
        return Err("Unexpected PPM capture dimensions".to_owned());
    };
    if width == 0 || height == 0 || maxval == 0 || maxval > 65535 {
        return Err(format!(
            "Invalid PPM capture header: {width}x{height} maxval={maxval}"
        ));
    }
    let payload = &bytes[i + 1..];
    let channels = if maxval < 256 { 3_u64 } else { 6_u64 };
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(channels));
    if expected != Some(payload.len() as u64) {
        return Err(format!(
            "Truncated PPM capture: expected {:?} pixel bytes, got {}",
            expected,
            payload.len()
        ));
    }
    let digest = Sha256::digest(payload);
    let mut signature = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut signature, "{byte:02x}");
    }
    Ok(ImageInfo {
        signature,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ppm_header_and_pixel_payload_hash_deterministically() {
        let mut ppm = b"P6\n# comment\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        let info = parse_ppm_info(&ppm).expect("valid PPM");
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(info.signature.len(), 64);

        let mut other = b"P6\n2 1\n255\n".to_vec();
        other.extend_from_slice(&[10, 20, 30, 40, 50, 61]);
        let other_info = parse_ppm_info(&other).expect("valid PPM");
        assert_ne!(info.signature, other_info.signature);

        // Identical pixel bytes produce identical signature regardless of comment in header.
        let mut same_pixels = b"P6 2 1 255 ".to_vec();
        same_pixels.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        assert_eq!(parse_ppm_info(&same_pixels).expect("same"), info);

        assert!(parse_ppm_info(b"P3\n1 1\n255\n0 0 0").is_err());
        assert!(parse_ppm_info(b"P6\n2 1\n255\n123").is_err());
    }
}
