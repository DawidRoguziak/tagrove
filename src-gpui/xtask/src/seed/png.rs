//! `plain_png`: the one-colour PNG of the seeds, written byte by byte (port of `plainPng` of
//! `e2e/gpui/seed.js`). The pixel rows go into one stored block of a zlib stream, so the file
//! depends on no compressor and the same arguments give the same bytes in every run.

/// The eight bytes every PNG begins with.
pub const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    table
}

fn crc32(table: &[u32; 256], bytes: &[u8]) -> u32 {
    let mut value = 0xffff_ffffu32;
    for byte in bytes {
        value = table[((value ^ u32::from(*byte)) & 0xff) as usize] ^ (value >> 8);
    }
    value ^ 0xffff_ffff
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut low, mut high) = (1u32, 0u32);
    for byte in bytes {
        low = (low + u32::from(*byte)) % 65_521;
        high = (high + low) % 65_521;
    }
    (high << 16) | low
}

fn chunk(table: &[u32; 256], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    let mut bytes = Vec::with_capacity(body.len() + 8);
    bytes.extend_from_slice(&(data.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&body);
    bytes.extend_from_slice(&crc32(table, &body).to_be_bytes());
    bytes
}

/// A square PNG of one colour (8-bit RGB, no filter). The size is 1 to 128 pixels, so the
/// rows (at most 128 * 385 = 49,280 bytes) fit one stored block.
pub fn plain_png(size: usize, [red, green, blue]: [u8; 3]) -> Result<Vec<u8>, String> {
    if !(1..=128).contains(&size) {
        return Err(format!("Unsupported PNG size: {size}"));
    }
    let row_length = 1 + size * 3;
    let mut rows = vec![0u8; row_length * size];
    for y in 0..size {
        for x in 0..size {
            let at = y * row_length + 1 + x * 3;
            rows[at..at + 3].copy_from_slice(&[red, green, blue]);
        }
    }
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&(size as u32).to_be_bytes());
    header.extend_from_slice(&(size as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    // Deflate: one final stored block (length and its complement, little-endian), then Adler-32.
    let length = rows.len() as u16;
    let mut stream = Vec::with_capacity(rows.len() + 11);
    stream.extend_from_slice(&[0x78, 0x01, 0x01]);
    stream.extend_from_slice(&length.to_le_bytes());
    stream.extend_from_slice(&(!length).to_le_bytes());
    stream.extend_from_slice(&rows);
    stream.extend_from_slice(&adler32(&rows).to_be_bytes());

    let table = crc_table();
    let mut png = SIGNATURE.to_vec();
    png.extend(chunk(&table, b"IHDR", &header));
    png.extend(chunk(&table, b"IDAT", &stream));
    png.extend(chunk(&table, b"IEND", &[]));
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    // Recorded from `plainPng` of seed.js before it was ported (node v26, 2026-12-06).
    #[test]
    fn the_bytes_are_the_ones_the_javascript_wrote() {
        assert_eq!(
            sha256(&plain_png(64, [200, 60, 60]).expect("a PNG")),
            "5107217fb464b4a580f1622f37e38028ad30dacb3907e64af594cc2c0c534528"
        );
        assert_eq!(
            sha256(&plain_png(8, [1, 2, 3]).expect("a PNG")),
            "f434fdcf42aeeae6b1bf8eb7f3279922e63721537b879a3a69bc3a128dcb2af2"
        );
        let one: String = plain_png(1, [1, 2, 3])
            .expect("a PNG")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            one,
            "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de0000000f494441547801010400fbff00010203000e00072da233ec0000000049454e44ae426082"
        );
    }

    #[test]
    fn a_plain_png_is_a_valid_image_of_one_colour_the_same_bytes_every_time() {
        let png = plain_png(4, [10, 200, 30]).expect("a PNG");
        assert_eq!(png, plain_png(4, [10, 200, 30]).expect("a PNG"));
        assert_eq!(png[..8], SIGNATURE);

        // Every chunk's checksum, by an independent CRC-32.
        let mut kinds = Vec::new();
        let mut at = 8;
        while at < png.len() {
            let length = u32::from_be_bytes(png[at..at + 4].try_into().expect("length")) as usize;
            let kind = std::str::from_utf8(&png[at + 4..at + 8]).expect("a chunk type");
            let stored = u32::from_be_bytes(
                png[at + 8 + length..at + 12 + length]
                    .try_into()
                    .expect("checksum"),
            );
            assert_eq!(
                stored,
                crc32fast::hash(&png[at + 4..at + 8 + length]),
                "{kind}"
            );
            kinds.push(kind.to_owned());
            at += length + 12;
        }
        assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);

        // A real decoder (which also checks the Adler-32) gets the four by four pixels back.
        let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .expect("the PNG decodes")
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (4, 4));
        assert!(decoded.pixels().all(|pixel| pixel.0 == [10, 200, 30]));
    }

    #[test]
    fn a_size_outside_one_to_128_is_refused() {
        for size in [0, 129] {
            assert_eq!(
                plain_png(size, [0, 0, 0]),
                Err(format!("Unsupported PNG size: {size}"))
            );
        }
        assert!(plain_png(128, [255, 255, 255]).is_ok());
    }
}
