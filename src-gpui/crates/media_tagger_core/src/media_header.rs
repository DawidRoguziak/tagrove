//! What the first bytes of a picture say about its animation, without decoding it
//! (ADR 0067): the loop count of a GIF (`NETSCAPE2.0`), the `acTL` chunk of an APNG,
//! the `ANIM` chunk and the animation flag of a WebP.
//!
//! The one parser of these headers: the indexer marks animated WebP and PNG files
//! with it ([`read_is_animated`]), and the client and the GPUI adapter read loop
//! counts and tell animations by it (`media_tagger_client::animation`). It is pure and
//! names nothing else of the core, so the client may import it besides `models` and
//! `error` (`tests/core/architecture_boundaries.rs`).

use std::io::{self, Read, Seek, SeekFrom};

/// The signature every PNG starts with.
pub const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// How many chunks of a PNG [`read_is_animated`] walks before it gives up: an `acTL`
/// chunk comes before the first `IDAT`, after a few others at most.
pub const PNG_CHUNKS_WALKED: usize = 64;

fn le16(bytes: &[u8], at: usize) -> Option<u32> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u32::from(u16::from_le_bytes([pair[0], pair[1]])))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

/// The size of a GIF colour table from the packed byte that announces it.
fn gif_color_table_len(packed: u8) -> usize {
    if packed & 0x80 == 0 {
        0
    } else {
        3 << ((packed & 0x07) + 1)
    }
}

/// The loop count of a GIF's `NETSCAPE2.0` (or `ANIMEXTS1.0`) extension: the
/// repetitions after the first play, 0 forever. Only the extensions before the first
/// picture are read, where every encoder writes it. `None` without one.
pub fn gif_loop_count(bytes: &[u8]) -> Option<u32> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let mut at = 13 + gif_color_table_len(*bytes.get(10)?);
    loop {
        match *bytes.get(at)? {
            // An extension: its label and its sub-blocks.
            0x21 => {
                let label = *bytes.get(at + 1)?;
                let mut block = at + 2;
                let first = block;
                loop {
                    let length = usize::from(*bytes.get(block)?);
                    if length == 0 {
                        block += 1;
                        break;
                    }
                    block = block.checked_add(1 + length)?;
                }
                if label == 0xff {
                    let identifier = bytes.get(first + 1..first + 12)?;
                    let netscape = identifier == b"NETSCAPE2.0" || identifier == b"ANIMEXTS1.0";
                    // The data sub-block: its length 3, the id 1 and the count.
                    let data = first + 12;
                    if netscape && *bytes.get(data)? == 3 && *bytes.get(data + 1)? == 1 {
                        return le16(bytes, data + 2);
                    }
                }
                at = block;
            }
            // The first picture or the trailer: no loop count before it.
            _ => return None,
        }
    }
}

/// The `acTL` chunk of a PNG before its first `IDAT`: its frames and plays (0
/// forever). `None` without one in `bytes`.
pub fn apng_control(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut at = PNG_SIGNATURE.len();
    loop {
        let length = usize::try_from(be32(bytes, at)?).ok()?;
        let name = bytes.get(at + 4..at + 8)?;
        match name {
            b"acTL" => return Some((be32(bytes, at + 8)?, be32(bytes, at + 12)?)),
            b"IDAT" | b"IEND" => return None,
            _ => at = at.checked_add(12)?.checked_add(length)?,
        }
    }
}

/// The loop count of a WebP's `ANIM` chunk (0 forever). `None` without one before
/// the first frame.
pub fn webp_loop_count(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut at = 12;
    loop {
        let name = bytes.get(at..at + 4)?;
        let size = usize::try_from(le32(bytes, at + 4)?).ok()?;
        if name == b"ANIM" {
            // The background colour, then the loop count.
            return le16(bytes, at + 12);
        }
        if name == b"ANMF" {
            return None;
        }
        at = at.checked_add(8 + size + (size & 1))?;
    }
}

/// Whether the first bytes of a file (its head) declare an animation: an `ANIM`
/// chunk of a WebP (or its VP8X animation flag), an `acTL` chunk of a PNG with more
/// than one frame. A GIF is not told by its head (its frames come after the first
/// picture).
pub fn is_animated(head: &[u8]) -> bool {
    if head.starts_with(PNG_SIGNATURE) {
        return apng_control(head).is_some_and(|(frames, _)| frames > 1);
    }
    if head.len() >= 21 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        // The VP8X header's flags: bit 1 is the animation.
        return (&head[12..16] == b"VP8X" && head[20] & 0x02 != 0)
            || webp_loop_count(head).is_some();
    }
    false
}

/// Whether the PNG or WebP `reader` holds is animated, reading no more than its
/// headers: the chunks of a PNG are walked by their lengths up to its `acTL` or first
/// `IDAT` (a large `iCCP` or `tEXt` before them is skipped, not read), at most
/// [`PNG_CHUNKS_WALKED`]; a WebP's first chunk (`VP8X` and its flag) is read. Any
/// other file is not. An error: the file could not be read as far as its headers
/// (it ends early, or reading failed).
pub fn read_is_animated<R: Read + Seek>(reader: &mut R) -> io::Result<bool> {
    let mut head = [0u8; 21];
    let read = read_up_to(reader, &mut head)?;
    if head[..read].starts_with(PNG_SIGNATURE) {
        reader.seek(SeekFrom::Start(PNG_SIGNATURE.len() as u64))?;
        for _ in 0..PNG_CHUNKS_WALKED {
            let mut header = [0u8; 8];
            reader.read_exact(&mut header)?;
            let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
            match &header[4..8] {
                b"acTL" => {
                    let mut control = [0u8; 8];
                    reader.read_exact(&mut control)?;
                    let frames =
                        u32::from_be_bytes([control[0], control[1], control[2], control[3]]);
                    return Ok(frames > 1);
                }
                b"IDAT" | b"IEND" => return Ok(false),
                // The data and the CRC.
                _ => {
                    reader.seek(SeekFrom::Current(i64::from(length) + 4))?;
                }
            }
        }
        return Ok(false);
    }
    if read >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        if read < 21 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        return Ok(is_animated(&head));
    }
    Ok(false)
}

/// Reads into `buffer` until it is full or the file ends: how much was read.
fn read_up_to<R: Read>(reader: &mut R, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    fn actl(frames: u32, plays: u32) -> Vec<u8> {
        let mut data = frames.to_be_bytes().to_vec();
        data.extend_from_slice(&plays.to_be_bytes());
        chunk(b"acTL", &data)
    }

    /// A PNG: its header, `before` (chunks before the picture), an `IDAT` and
    /// `after`.
    fn png(before: &[Vec<u8>], after: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        before.iter().for_each(|chunk| bytes.extend(chunk));
        bytes.extend(chunk(b"IDAT", &[]));
        after.iter().for_each(|chunk| bytes.extend(chunk));
        bytes.extend(chunk(b"IEND", &[]));
        bytes
    }

    fn animated(bytes: &[u8]) -> io::Result<bool> {
        read_is_animated(&mut Cursor::new(bytes))
    }

    #[test]
    fn an_apng_is_told_by_an_actl_chunk_of_more_than_one_frame_before_its_picture() {
        assert!(animated(&png(&[actl(2, 0)], &[])).unwrap());
        assert!(
            !animated(&png(&[actl(1, 0)], &[])).unwrap(),
            "one frame is still"
        );
        assert!(
            !animated(&png(&[], &[actl(2, 0)])).unwrap(),
            "after IDAT counts not"
        );
        assert!(!animated(&png(&[], &[])).unwrap());
        assert_eq!(apng_control(&png(&[actl(3, 2)], &[])), Some((3, 2)));
    }

    #[test]
    fn a_large_chunk_before_actl_is_skipped_not_read() {
        let icc = chunk(b"iCCP", &vec![7; 3 * 1024 * 1024]);
        let bytes = png(&[icc, chunk(b"tEXt", b"comment"), actl(2, 0)], &[]);
        assert!(animated(&bytes).unwrap());
        assert!(
            !is_animated(&bytes[..4096]),
            "a head of the file cannot tell"
        );
    }

    #[test]
    fn a_png_walk_stops_after_its_chunk_limit() {
        let many: Vec<Vec<u8>> = (0..PNG_CHUNKS_WALKED)
            .map(|_| chunk(b"tEXt", b"x"))
            .collect();
        let mut before = many.clone();
        before.push(actl(2, 0));
        assert!(!animated(&png(&before, &[])).unwrap());
        let mut within = many[..PNG_CHUNKS_WALKED - 2].to_vec();
        within.push(actl(2, 0));
        assert!(animated(&png(&within, &[])).unwrap());
    }

    #[test]
    fn a_truncated_header_is_an_error() {
        let bytes = png(&[actl(2, 0)], &[]);
        let header_end = PNG_SIGNATURE.len() + 25;
        assert!(animated(&bytes[..header_end + 4]).is_err());
        assert!(animated(&b"RIFF\0\0\0\0WEBPVP8X"[..]).is_err());
    }

    fn webp(first: &[u8], flags: u8, anim: bool) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        body.extend_from_slice(first);
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(&[flags, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        if anim {
            body.extend_from_slice(b"ANIM");
            body.extend_from_slice(&6u32.to_le_bytes());
            body.extend_from_slice(&[0, 0, 0, 0, 3, 0]);
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    #[test]
    fn a_webp_is_told_by_its_animation_flag_or_anim_chunk() {
        assert!(animated(&webp(b"VP8X", 0x02, true)).unwrap());
        assert!(animated(&webp(b"VP8X", 0x02, false)).unwrap(), "the flag");
        assert!(is_animated(&webp(b"VP8X", 0x00, true)), "the chunk");
        assert!(!animated(&webp(b"VP8X", 0x10, false)).unwrap());
        assert!(!animated(&webp(b"VP8 ", 0x02, false)).unwrap());
        assert!(!animated(&webp(b"VP8L", 0x02, false)).unwrap());
        assert_eq!(webp_loop_count(&webp(b"VP8X", 0x02, true)), Some(3));
    }

    #[test]
    fn other_files_are_no_animation() {
        assert!(!animated(b"\xff\xd8\xff\xe0 a jpeg").unwrap());
        assert!(!animated(b"").unwrap());
        assert!(
            !animated(b"GIF89a").unwrap(),
            "a GIF is not told by its head"
        );
    }

    #[test]
    fn a_gif_loop_count_comes_from_its_netscape_extension() {
        let mut bytes = b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec();
        bytes.extend_from_slice(&[0x21, 0xff, 11]);
        bytes.extend_from_slice(b"NETSCAPE2.0");
        bytes.extend_from_slice(&[3, 1, 5, 0, 0, 0x2c]);
        assert_eq!(gif_loop_count(&bytes), Some(5));
        assert_eq!(
            gif_loop_count(b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x2c"),
            None
        );
    }

    fn extension(label: u8, blocks: &[&[u8]]) -> Vec<u8> {
        let mut bytes = vec![0x21, label];
        for block in blocks {
            bytes.push(block.len() as u8);
            bytes.extend_from_slice(block);
        }
        bytes.push(0);
        bytes
    }

    /// An application extension: the `identifier` and a data sub-block with the loop
    /// `count`.
    fn loop_extension(identifier: &[u8], count: u16) -> Vec<u8> {
        let [low, high] = count.to_le_bytes();
        extension(0xff, &[identifier, &[1, low, high]])
    }

    /// A GIF: its screen descriptor with the `packed` byte, a colour table of
    /// `table` bytes, the `extensions` and the first picture's separator.
    fn gif(packed: u8, table: usize, extensions: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = b"GIF89a\x01\x00\x01\x00".to_vec();
        bytes.extend_from_slice(&[packed, 0, 0]);
        bytes.extend(vec![0; table]);
        extensions
            .iter()
            .for_each(|extension| bytes.extend(extension));
        bytes.push(0x2c);
        bytes
    }

    #[test]
    fn a_gif_loop_count_is_found_behind_the_global_colour_table_of_any_size() {
        for (packed, table) in [(0x80, 6), (0x81, 12), (0x87, 768)] {
            let bytes = gif(packed, table, &[loop_extension(b"NETSCAPE2.0", 7)]);
            assert_eq!(gif_loop_count(&bytes), Some(7), "packed {packed:#x}");
        }
        let without_table = gif(0x07, 0, &[loop_extension(b"NETSCAPE2.0", 7)]);
        assert_eq!(gif_loop_count(&without_table), Some(7), "no table flag");
    }

    #[test]
    fn a_gif_loop_count_skips_the_sub_blocks_of_extensions_before_it() {
        let comment = extension(0xfe, &[&[1, 2, 3]]);
        let control = extension(0xf9, &[&[4, 0, 0, 0]]);
        let bytes = gif(
            0x81,
            12,
            &[comment, control, loop_extension(b"NETSCAPE2.0", 9)],
        );
        assert_eq!(gif_loop_count(&bytes), Some(9));
    }

    #[test]
    fn a_gif_loop_count_is_read_from_animexts_like_from_netscape() {
        let bytes = gif(0, 0, &[loop_extension(b"ANIMEXTS1.0", 4)]);
        assert_eq!(gif_loop_count(&bytes), Some(4));
    }

    #[test]
    fn another_application_extension_is_no_loop_count() {
        let other = extension(0xff, &[b"OTHERAPP1.0", &[1, 9, 0]]);
        let bytes = gif(0, 0, &[other, loop_extension(b"NETSCAPE2.0", 5)]);
        assert_eq!(
            gif_loop_count(&bytes),
            Some(5),
            "the count of NETSCAPE, not 9"
        );
    }

    #[test]
    fn a_netscape_extension_with_a_malformed_data_block_has_no_loop_count() {
        let malformed = extension(0xff, &[b"NETSCAPE2.0", &[1, 5, 0, 0]]);
        assert_eq!(gif_loop_count(&gif(0, 0, &[malformed])), None);
    }

    #[test]
    fn an_actl_chunk_after_the_picture_is_no_apng_control() {
        assert_eq!(apng_control(&png(&[], &[actl(2, 0)])), None);
        assert_eq!(apng_control(&png(&[actl(2, 5)], &[])), Some((2, 5)));
    }

    /// A WebP: `chunk` of `size` bytes (and its padding byte when odd), then an `ANIM`
    /// chunk with the loop `count`.
    fn webp_after_chunk(chunk: &[u8; 4], size: usize, count: u16) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        body.extend_from_slice(chunk);
        body.extend_from_slice(&(size as u32).to_le_bytes());
        body.extend(vec![0; size + (size & 1)]);
        body.extend_from_slice(b"ANIM");
        body.extend_from_slice(&6u32.to_le_bytes());
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&count.to_le_bytes());
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    #[test]
    fn a_webp_loop_count_survives_a_truncated_riff_header() {
        assert_eq!(webp_loop_count(b""), None);
        assert_eq!(webp_loop_count(b"RIFF"), None);
        assert_eq!(webp_loop_count(b"RIFF\0\0\0\0"), None);
        assert_eq!(webp_loop_count(b"RIFF\0\0\0\0WEBP"), None);
    }

    #[test]
    fn a_riff_file_of_another_form_is_no_webp() {
        let mut bytes = webp(b"VP8X", 0x00, true);
        assert_eq!(webp_loop_count(&bytes), Some(3));
        bytes[8..12].copy_from_slice(b"WAVE");
        assert_eq!(webp_loop_count(&bytes), None);
        assert!(!is_animated(&bytes));
    }

    #[test]
    fn a_webp_loop_count_is_found_behind_a_chunk_of_odd_size() {
        assert_eq!(webp_loop_count(&webp_after_chunk(b"EXIF", 3, 6)), Some(6));
        assert_eq!(webp_loop_count(&webp_after_chunk(b"EXIF", 4, 6)), Some(6));
    }

    #[test]
    fn a_head_is_animated_by_the_frames_of_its_actl_chunk() {
        assert!(is_animated(&png(&[actl(2, 0)], &[])));
        assert!(is_animated(&png(&[actl(30, 0)], &[])));
        assert!(!is_animated(&png(&[actl(1, 0)], &[])));
        assert!(!is_animated(&png(&[actl(0, 0)], &[])));
    }

    #[test]
    fn a_head_that_is_not_a_complete_webp_header_is_no_animation() {
        let animated_webp = webp(b"VP8X", 0x02, false);
        assert!(is_animated(&animated_webp));
        assert!(!is_animated(&animated_webp[..16]), "ends in the VP8X tag");
        assert!(!is_animated(&animated_webp[..20]), "ends before the flags");
        let mut not_riff = animated_webp.clone();
        not_riff[0..4].copy_from_slice(b"JUNK");
        assert!(!is_animated(&not_riff), "WEBP and the flag without RIFF");
    }

    #[test]
    fn a_short_riff_file_of_another_form_is_no_error() {
        assert!(!animated(b"RIFF\x04\0\0\0WAVEfmt ").unwrap());
        assert!(!animated(b"RIFF\x04\0\0\0WAVE").unwrap());
    }

    /// A reader that fails once with `error` before it reads from `inner`.
    struct FailsOnce {
        inner: Cursor<Vec<u8>>,
        error: Option<io::ErrorKind>,
    }

    impl Read for FailsOnce {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.error.take() {
                Some(kind) => Err(kind.into()),
                None => self.inner.read(buffer),
            }
        }
    }

    impl Seek for FailsOnce {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            self.inner.seek(position)
        }
    }

    fn failing_once(error: io::ErrorKind, bytes: Vec<u8>) -> FailsOnce {
        FailsOnce {
            inner: Cursor::new(bytes),
            error: Some(error),
        }
    }

    #[test]
    fn an_interrupted_read_is_retried_and_any_other_read_error_is_an_error() {
        let apng = png(&[actl(2, 0)], &[]);
        let mut interrupted = failing_once(io::ErrorKind::Interrupted, apng.clone());
        assert!(read_is_animated(&mut interrupted).unwrap());
        let mut interrupted = failing_once(io::ErrorKind::Interrupted, webp(b"VP8X", 0x02, false));
        assert!(read_is_animated(&mut interrupted).unwrap());

        let mut broken = failing_once(io::ErrorKind::Other, apng);
        let error = read_is_animated(&mut broken).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Other);
    }
}
