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
}
