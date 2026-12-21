//! Pure-Rust container header parser for video duration (MP4/MOV, MKV/WebM, AVI).
//!
//! Reads only the single local file given (ADR 0028: never opens sibling files,
//! playlists, manifests, or URLs). Returns `None` for unrecognized, fragmented,
//! OpenDML multi-RIFF, streaming, or malformed containers so the caller falls
//! back to `ffprobe`/`ffmpeg` with `LOCAL_VIDEO_INPUT_ARGS`.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

const MAX_ISOBMFF_BOXES: usize = 256;
const MAX_EBML_ELEMENTS: usize = 128;
const MAX_RIFF_CHUNKS: usize = 64;

/// Best-effort duration in milliseconds from a single local container's header.
///
/// Supports ISO BMFF (`MP4`/`MOV` `moov`/`mvhd`), Matroska/WebM
/// (`Segment`/`Info`/`Duration`), and single-RIFF AVI (`hdrl`/`strh`/`avih`).
/// Returns `None` whenever the container cannot be parsed unambiguously from
/// its header alone.
pub(crate) fn probe_container_duration_ms(path: &Path) -> Option<i64> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let file_len = metadata.len();
    if file_len < 12 {
        return None;
    }
    let mut reader = BufReader::new(file);
    read_container_duration_ms(&mut reader, file_len)
}

fn read_container_duration_ms<R: Read + Seek>(reader: &mut R, file_len: u64) -> Option<i64> {
    if file_len < 12 {
        return None;
    }
    let mut head = [0u8; 12];
    reader.read_exact(&mut head).ok()?;

    if &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " {
        let riff_size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        return parse_avi_duration_ms(reader, riff_size, file_len);
    }
    if head[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return parse_matroska_duration_ms(reader, file_len);
    }
    if is_isobmff_top_box(&head[4..8]) {
        return parse_isobmff_duration_ms(reader, file_len);
    }
    None
}

fn seconds_to_duration_ms(seconds: f64) -> Option<i64> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    let ms = (seconds * 1000.0).round();
    if !ms.is_finite() || ms < 0.0 || ms > i64::MAX as f64 {
        return None;
    }
    Some(ms as i64)
}

// ---------------------------------------------------------------------------
// ISO BMFF (MP4 / MOV)
// ---------------------------------------------------------------------------

fn is_isobmff_top_box(box_type: &[u8]) -> bool {
    matches!(
        box_type,
        b"ftyp"
            | b"moov"
            | b"mdat"
            | b"free"
            | b"skip"
            | b"wide"
            | b"pnot"
            | b"meta"
            | b"styp"
            | b"pdin"
    )
}

struct IsoBoxHeader {
    box_type: [u8; 4],
    payload_start: u64,
    box_end: u64,
}

fn read_isobmff_box_header<R: Read>(reader: &mut R, pos: u64, limit: u64) -> Option<IsoBoxHeader> {
    if pos.checked_add(8)? > limit {
        return None;
    }
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).ok()?;
    let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let box_type = [header[4], header[5], header[6], header[7]];

    let (header_len, box_end) = match size32 {
        0 => (8u64, limit),
        1 => {
            if pos.checked_add(16)? > limit {
                return None;
            }
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext).ok()?;
            let size64 = u64::from_be_bytes(ext);
            if size64 < 16 {
                return None;
            }
            (16u64, pos.checked_add(size64)?)
        }
        2..=7 => return None,
        n => (8u64, pos.checked_add(u64::from(n))?),
    };

    if box_end > limit || box_end <= pos {
        return None;
    }
    let payload_start = pos.checked_add(header_len)?;
    if payload_start > box_end {
        return None;
    }
    Some(IsoBoxHeader {
        box_type,
        payload_start,
        box_end,
    })
}

fn parse_isobmff_duration_ms<R: Read + Seek>(reader: &mut R, file_len: u64) -> Option<i64> {
    let mut pos = 0u64;
    reader.seek(SeekFrom::Start(0)).ok()?;

    for _ in 0..MAX_ISOBMFF_BOXES {
        if pos >= file_len {
            return None;
        }
        let header = read_isobmff_box_header(reader, pos, file_len)?;
        if &header.box_type == b"moov" {
            return parse_moov_duration_ms(reader, header.payload_start, header.box_end);
        }
        pos = header.box_end;
        reader.seek(SeekFrom::Start(pos)).ok()?;
    }
    None
}

fn parse_moov_duration_ms<R: Read + Seek>(
    reader: &mut R,
    moov_start: u64,
    moov_end: u64,
) -> Option<i64> {
    let mut pos = moov_start;
    let mut duration_ms = None;

    for _ in 0..MAX_ISOBMFF_BOXES {
        if pos >= moov_end {
            break;
        }
        let header = read_isobmff_box_header(reader, pos, moov_end)?;
        if &header.box_type == b"mvex" {
            // Fragmented MP4: full duration spans moof fragments, not just mvhd.
            return None;
        }
        if &header.box_type == b"mvhd" && duration_ms.is_none() {
            let payload_len = header.box_end - header.payload_start;
            duration_ms = parse_mvhd_duration_ms(reader, payload_len);
        }
        pos = header.box_end;
        reader.seek(SeekFrom::Start(pos)).ok()?;
    }

    duration_ms
}

fn parse_mvhd_duration_ms<R: Read>(reader: &mut R, payload_len: u64) -> Option<i64> {
    if payload_len < 20 {
        return None;
    }
    let mut buf = [0u8; 32];
    let to_read = payload_len.min(32) as usize;
    reader.read_exact(&mut buf[..to_read]).ok()?;

    match buf[0] {
        0 => {
            let timescale = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
            let duration = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
            if timescale == 0 || duration == 0 || duration == u32::MAX {
                return None;
            }
            seconds_to_duration_ms(f64::from(duration) / f64::from(timescale))
        }
        1 => {
            if to_read < 32 {
                return None;
            }
            let timescale = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
            let duration = u64::from_be_bytes([
                buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
            ]);
            if timescale == 0 || duration == 0 || duration == u64::MAX {
                return None;
            }
            seconds_to_duration_ms((duration as f64) / f64::from(timescale))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Matroska / WebM (EBML)
// ---------------------------------------------------------------------------

const EBML_HEADER_ID: u32 = 0x1A45_DFA3;
const EBML_SEGMENT_ID: u32 = 0x1853_8067;
const EBML_INFO_ID: u32 = 0x1549_A966;
const EBML_CLUSTER_ID: u32 = 0x1F43_B675;
const EBML_VOID_ID: u32 = 0xEC;
const EBML_TIMESTAMP_SCALE_ID: u32 = 0x2A_D7B1;
const EBML_DURATION_ID: u32 = 0x4489;

fn read_byte<R: Read>(reader: &mut R) -> Option<u8> {
    let mut b = [0u8; 1];
    reader.read_exact(&mut b).ok()?;
    Some(b[0])
}

/// Reads an EBML element ID (1..=4 bytes), retaining the VINT marker bit.
fn read_ebml_id<R: Read>(reader: &mut R) -> Option<(u32, u64)> {
    let first = read_byte(reader)?;
    if first == 0 {
        return None;
    }
    let trailing = first.leading_zeros() as usize;
    if trailing > 3 {
        return None;
    }
    let mut id = u32::from(first);
    for _ in 0..trailing {
        id = (id << 8) | u32::from(read_byte(reader)?);
    }
    Some((id, (trailing + 1) as u64))
}

/// Reads an EBML element data size (1..=8 bytes). `None` payload size means
/// unknown/streaming size (all VINT data bits set).
fn read_ebml_size<R: Read>(reader: &mut R) -> Option<(Option<u64>, u64)> {
    let first = read_byte(reader)?;
    if first == 0 {
        return None;
    }
    let trailing = first.leading_zeros() as usize;
    let mask = if trailing == 7 {
        0u8
    } else {
        (1u8 << (7 - trailing)) - 1
    };
    let mut size = u64::from(first & mask);
    for _ in 0..trailing {
        size = (size << 8) | u64::from(read_byte(reader)?);
    }
    let data_bits = 7 * (trailing + 1);
    let unknown_sentinel = (1u64 << data_bits) - 1;
    let decoded = if size == unknown_sentinel {
        None
    } else {
        Some(size)
    };
    Some((decoded, (trailing + 1) as u64))
}

fn read_ebml_uint<R: Read>(reader: &mut R, len: u64) -> Option<u64> {
    if len == 0 || len > 8 {
        return None;
    }
    let mut buf = [0u8; 8];
    let n = len as usize;
    reader.read_exact(&mut buf[8 - n..]).ok()?;
    Some(u64::from_be_bytes(buf))
}

fn read_ebml_float<R: Read>(reader: &mut R, len: u64) -> Option<f64> {
    match len {
        4 => {
            let mut buf = [0u8; 4];
            reader.read_exact(&mut buf).ok()?;
            Some(f64::from(f32::from_be_bytes(buf)))
        }
        8 => {
            let mut buf = [0u8; 8];
            reader.read_exact(&mut buf).ok()?;
            Some(f64::from_be_bytes(buf))
        }
        _ => None,
    }
}

fn parse_matroska_duration_ms<R: Read + Seek>(reader: &mut R, file_len: u64) -> Option<i64> {
    reader.seek(SeekFrom::Start(0)).ok()?;
    let (ebml_id, id_len) = read_ebml_id(reader)?;
    if ebml_id != EBML_HEADER_ID {
        return None;
    }
    let (ebml_size, size_len) = read_ebml_size(reader)?;
    let mut pos = id_len.checked_add(size_len)?.checked_add(ebml_size?)?;
    if pos >= file_len {
        return None;
    }
    reader.seek(SeekFrom::Start(pos)).ok()?;

    // Locate the top-level Segment element (allowing leading Void elements).
    let (seg_start, seg_end) = {
        let mut found = None;
        for _ in 0..8 {
            if pos >= file_len {
                return None;
            }
            let (id, id_len) = read_ebml_id(reader)?;
            let (size_opt, size_len) = read_ebml_size(reader)?;
            let data_start = pos.checked_add(id_len)?.checked_add(size_len)?;
            if id == EBML_SEGMENT_ID {
                let end = match size_opt {
                    Some(sz) => data_start.checked_add(sz)?.min(file_len),
                    None => file_len,
                };
                found = Some((data_start, end));
                break;
            }
            if id != EBML_VOID_ID {
                return None;
            }
            pos = data_start.checked_add(size_opt?)?;
            if pos >= file_len {
                return None;
            }
            reader.seek(SeekFrom::Start(pos)).ok()?;
        }
        found?
    };

    pos = seg_start;
    for _ in 0..MAX_EBML_ELEMENTS {
        if pos >= seg_end {
            return None;
        }
        let (id, id_len) = read_ebml_id(reader)?;
        let (size_opt, size_len) = read_ebml_size(reader)?;
        let data_start = pos.checked_add(id_len)?.checked_add(size_len)?;
        match id {
            EBML_INFO_ID => {
                let info_end = data_start.checked_add(size_opt?)?;
                if info_end > seg_end {
                    return None;
                }
                return parse_matroska_info_duration_ms(reader, data_start, info_end);
            }
            EBML_CLUSTER_ID => {
                // Reached media clusters without seeing Info; fall back to ffprobe.
                return None;
            }
            _ => {
                let next = data_start.checked_add(size_opt?)?;
                if next <= pos || next > seg_end {
                    return None;
                }
                pos = next;
                reader.seek(SeekFrom::Start(pos)).ok()?;
            }
        }
    }
    None
}

fn parse_matroska_info_duration_ms<R: Read + Seek>(
    reader: &mut R,
    info_start: u64,
    info_end: u64,
) -> Option<i64> {
    let mut pos = info_start;
    // Per Matroska spec, TimestampScale defaults to 1,000,000 ns (1 ms).
    let mut timestamp_scale: u64 = 1_000_000;
    let mut duration_ticks: Option<f64> = None;

    for _ in 0..MAX_EBML_ELEMENTS {
        if pos >= info_end {
            break;
        }
        let (id, id_len) = read_ebml_id(reader)?;
        let (size_opt, size_len) = read_ebml_size(reader)?;
        let size = size_opt?;
        let data_start = pos.checked_add(id_len)?.checked_add(size_len)?;
        let elem_end = data_start.checked_add(size)?;
        if elem_end > info_end || elem_end <= pos {
            return None;
        }

        match id {
            EBML_TIMESTAMP_SCALE_ID => {
                timestamp_scale = read_ebml_uint(reader, size)?;
            }
            EBML_DURATION_ID => {
                duration_ticks = Some(read_ebml_float(reader, size)?);
            }
            _ => {
                reader.seek(SeekFrom::Start(elem_end)).ok()?;
            }
        }
        pos = elem_end;
    }

    let ticks = duration_ticks?;
    if timestamp_scale == 0 || !ticks.is_finite() || ticks <= 0.0 {
        return None;
    }
    let seconds = ticks * (timestamp_scale as f64) / 1_000_000_000.0;
    seconds_to_duration_ms(seconds)
}

// ---------------------------------------------------------------------------
// RIFF AVI
// ---------------------------------------------------------------------------

fn read_riff_chunk_header<R: Read>(
    reader: &mut R,
    pos: u64,
    limit: u64,
) -> Option<([u8; 4], u32, u64, u64)> {
    if pos.checked_add(8)? > limit {
        return None;
    }
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).ok()?;
    let fourcc = [header[0], header[1], header[2], header[3]];
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let data_start = pos.checked_add(8)?;
    let data_end = data_start.checked_add(u64::from(size))?;
    if data_end > limit {
        return None;
    }
    let padded_size = u64::from(size).checked_add(u64::from(size & 1))?;
    let next_pos = data_start.checked_add(padded_size)?.min(limit);
    Some((fourcc, size, data_end, next_pos))
}

fn parse_avi_duration_ms<R: Read + Seek>(
    reader: &mut R,
    riff_size: u32,
    file_len: u64,
) -> Option<i64> {
    if riff_size < 4 {
        return None;
    }
    let riff_end = 8u64.checked_add(u64::from(riff_size))?;
    if riff_end > file_len {
        return None;
    }
    let padded_riff_size = u64::from(riff_size).checked_add(u64::from(riff_size & 1))?;
    let mut trail_pos = 8u64.checked_add(padded_riff_size)?;
    // Reject OpenDML multi-RIFF files (e.g. trailing `RIFF`/`AVIX` chunks, even when
    // preceded by top-level `JUNK` padding or omitting `LIST`/`odml` inside `hdrl`).
    for _ in 0..8 {
        if trail_pos.checked_add(4).is_none_or(|end| end > file_len) {
            break;
        }
        reader.seek(SeekFrom::Start(trail_pos)).ok()?;
        let mut fourcc = [0u8; 4];
        reader.read_exact(&mut fourcc).ok()?;
        if &fourcc == b"RIFF" {
            return None;
        }
        if &fourcc != b"JUNK" {
            break;
        }
        reader.seek(SeekFrom::Start(trail_pos)).ok()?;
        let (_, _, _, next_pos) = read_riff_chunk_header(reader, trail_pos, file_len)?;
        if next_pos <= trail_pos {
            break;
        }
        trail_pos = next_pos;
    }

    let mut pos = 12u64;
    reader.seek(SeekFrom::Start(pos)).ok()?;

    for _ in 0..MAX_RIFF_CHUNKS {
        if pos + 8 > riff_end {
            return None;
        }
        let (fourcc, size, data_end, next_pos) = read_riff_chunk_header(reader, pos, riff_end)?;
        if &fourcc == b"LIST" && size >= 4 {
            let mut list_type = [0u8; 4];
            reader.read_exact(&mut list_type).ok()?;
            if &list_type == b"hdrl" {
                return parse_avi_hdrl_duration_ms(reader, pos + 12, data_end);
            }
            if &list_type == b"movi" {
                return None;
            }
        }
        if next_pos <= pos {
            return None;
        }
        pos = next_pos;
        reader.seek(SeekFrom::Start(pos)).ok()?;
    }
    None
}

fn parse_avi_hdrl_duration_ms<R: Read + Seek>(
    reader: &mut R,
    hdrl_start: u64,
    hdrl_end: u64,
) -> Option<i64> {
    let mut pos = hdrl_start;
    let mut avih_duration_s: Option<f64> = None;
    let mut max_stream_duration_s: Option<f64> = None;

    for _ in 0..MAX_RIFF_CHUNKS {
        if pos + 8 > hdrl_end {
            break;
        }
        let (fourcc, size, data_end, next_pos) = read_riff_chunk_header(reader, pos, hdrl_end)?;
        if &fourcc == b"avih" && size >= 40 {
            let mut buf = [0u8; 20];
            reader.read_exact(&mut buf).ok()?;
            let us_per_frame = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            let total_frames = u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]);
            if us_per_frame > 0 && total_frames > 0 {
                avih_duration_s =
                    Some((f64::from(total_frames) * f64::from(us_per_frame)) / 1_000_000.0);
            }
        } else if &fourcc == b"LIST" && size >= 4 {
            let mut list_type = [0u8; 4];
            reader.read_exact(&mut list_type).ok()?;
            if &list_type == b"odml" {
                // OpenDML multi-RIFF AVI: let ffprobe read extended segment total.
                return None;
            }
            if &list_type == b"strl" {
                if let Some(stream_s) = parse_avi_strl_duration_s(reader, pos + 12, data_end) {
                    max_stream_duration_s = Some(match max_stream_duration_s {
                        Some(current) => current.max(stream_s),
                        None => stream_s,
                    });
                }
            }
        }
        if next_pos <= pos {
            return None;
        }
        pos = next_pos;
        reader.seek(SeekFrom::Start(pos)).ok()?;
    }

    seconds_to_duration_ms(max_stream_duration_s.or(avih_duration_s)?)
}

fn parse_avi_strl_duration_s<R: Read + Seek>(
    reader: &mut R,
    strl_start: u64,
    strl_end: u64,
) -> Option<f64> {
    let mut pos = strl_start;
    for _ in 0..32 {
        if pos + 8 > strl_end {
            return None;
        }
        let (fourcc, size, _, next_pos) = read_riff_chunk_header(reader, pos, strl_end)?;
        if &fourcc == b"strh" && size >= 48 {
            let mut buf = [0u8; 36];
            reader.read_exact(&mut buf).ok()?;
            let fcc_type = &buf[0..4];
            let scale = u32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
            let rate = u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]);
            let length = u32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]);
            if (fcc_type == b"vids" || fcc_type == b"auds") && scale > 0 && rate > 0 && length > 0 {
                return Some((f64::from(length) * f64::from(scale)) / f64::from(rate));
            }
            return None;
        }
        if next_pos <= pos {
            return None;
        }
        pos = next_pos;
        reader.seek(SeekFrom::Start(pos)).ok()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn parse_bytes(bytes: &[u8]) -> Option<i64> {
        let mut cursor = Cursor::new(bytes);
        read_container_duration_ms(&mut cursor, bytes.len() as u64)
    }

    fn iso_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn mvhd_v0(timescale: u32, duration: u32) -> Vec<u8> {
        let mut payload = vec![0u8; 20];
        payload[12..16].copy_from_slice(&timescale.to_be_bytes());
        payload[16..20].copy_from_slice(&duration.to_be_bytes());
        iso_box(b"mvhd", &payload)
    }

    fn mvhd_v1(timescale: u32, duration: u64) -> Vec<u8> {
        let mut payload = vec![0u8; 32];
        payload[0] = 1;
        payload[20..24].copy_from_slice(&timescale.to_be_bytes());
        payload[24..32].copy_from_slice(&duration.to_be_bytes());
        iso_box(b"mvhd", &payload)
    }

    #[test]
    fn isobmff_parses_v0_v1_trailing_moov_and_skips_fragmented_or_corrupt() {
        // v0 with moov after mdat
        let mut mp4 = iso_box(b"ftyp", b"isom\0\0\0\0");
        mp4.extend(iso_box(b"mdat", &[0u8; 64]));
        mp4.extend(iso_box(b"moov", &mvhd_v0(1000, 12_345)));
        assert_eq!(parse_bytes(&mp4), Some(12_345));

        // v1 (64-bit duration)
        let mut mp4_v1 = iso_box(b"ftyp", b"isom\0\0\0\0");
        mp4_v1.extend(iso_box(b"moov", &mvhd_v1(90_000, 90_000 * 5 + 45_000)));
        assert_eq!(parse_bytes(&mp4_v1), Some(5_500));

        // Fragmented MP4 (contains mvex) returns None so ffprobe handles it.
        let mut moov_body = mvhd_v0(1000, 2_000);
        moov_body.extend(iso_box(b"mvex", &[0u8; 8]));
        let mut fmp4 = iso_box(b"ftyp", b"isom\0\0\0\0");
        fmp4.extend(iso_box(b"moov", &moov_body));
        assert_eq!(parse_bytes(&fmp4), None);

        // Zero or unspecified duration -> None
        let mut zero = iso_box(b"ftyp", b"isom\0\0\0\0");
        zero.extend(iso_box(b"moov", &mvhd_v0(1000, 0)));
        assert_eq!(parse_bytes(&zero), None);

        // Truncated box -> None (no panic)
        assert_eq!(parse_bytes(&mp4[..15]), None);
    }

    #[test]
    fn matroska_parses_f32_f64_duration_and_rejects_cluster_before_info() {
        let mut info_body = Vec::new();
        // TimestampScale = 500_000 ns (0.5 ms)
        info_body.extend_from_slice(&[0x2A, 0xD7, 0xB1, 0x83, 0x07, 0xA1, 0x20]);
        // Duration = 4800.0 ticks (f64) -> 2400 ms
        info_body.extend_from_slice(&[0x44, 0x89, 0x88]);
        info_body.extend_from_slice(&4800.0f64.to_be_bytes());

        let mut seg_body = Vec::new();
        seg_body.extend_from_slice(&[0x15, 0x49, 0xA9, 0x66]);
        seg_body.push(0x80 | (info_body.len() as u8));
        seg_body.extend_from_slice(&info_body);

        let mut mkv = vec![0x1A, 0x45, 0xDF, 0xA3, 0x81, 0x00]; // minimal EBML header
        mkv.extend_from_slice(&[
            0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ]); // unknown segment size
        mkv.extend_from_slice(&seg_body);
        assert_eq!(parse_bytes(&mkv), Some(2_400));

        // f32 duration with default TimestampScale (1_000_000 ns = 1 ms)
        let mut info_f32 = vec![0x44, 0x89, 0x84];
        info_f32.extend_from_slice(&1234.5f32.to_be_bytes());
        let mut webm = vec![0x1A, 0x45, 0xDF, 0xA3, 0x81, 0x00];
        webm.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x80 | (info_f32.len() as u8 + 5)]);
        webm.extend_from_slice(&[0x15, 0x49, 0xA9, 0x66, 0x80 | (info_f32.len() as u8)]);
        webm.extend_from_slice(&info_f32);
        assert_eq!(parse_bytes(&webm), Some(1_235));

        // Cluster before Info -> None
        let mut late_info = vec![0x1A, 0x45, 0xDF, 0xA3, 0x81, 0x00];
        late_info.extend_from_slice(&[
            0x18, 0x53, 0x80, 0x67, 0x86, 0x1F, 0x43, 0xB6, 0x75, 0x81, 0x00,
        ]);
        assert_eq!(parse_bytes(&late_info), None);
    }

    fn riff_chunk(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len() + (payload.len() & 1));
        out.extend_from_slice(fourcc);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() & 1 == 1 {
            out.push(0);
        }
        out
    }

    fn riff_list(list_type: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut payload = Vec::with_capacity(4 + body.len());
        payload.extend_from_slice(list_type);
        payload.extend_from_slice(body);
        riff_chunk(b"LIST", &payload)
    }

    fn avi_avih(us_per_frame: u32, total_frames: u32) -> Vec<u8> {
        let mut payload = vec![0u8; 56];
        payload[0..4].copy_from_slice(&us_per_frame.to_le_bytes());
        payload[16..20].copy_from_slice(&total_frames.to_le_bytes());
        riff_chunk(b"avih", &payload)
    }

    fn avi_strl(fcc_type: &[u8; 4], scale: u32, rate: u32, length: u32) -> Vec<u8> {
        let mut strh = vec![0u8; 56];
        strh[0..4].copy_from_slice(fcc_type);
        strh[20..24].copy_from_slice(&scale.to_le_bytes());
        strh[24..28].copy_from_slice(&rate.to_le_bytes());
        strh[32..36].copy_from_slice(&length.to_le_bytes());
        riff_list(b"strl", &riff_chunk(b"strh", &strh))
    }

    fn avi_riff(chunks: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + chunks.len());
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((4 + chunks.len()) as u32).to_le_bytes());
        out.extend_from_slice(b"AVI ");
        out.extend_from_slice(chunks);
        out
    }

    #[test]
    fn avi_parses_single_riff_and_rejects_opendml_trailing_riff_and_truncated_headers() {
        // Single-RIFF AVI prefers max stream duration over avih.
        let mut hdrl_body = avi_avih(40_000, 50); // 2000 ms
        hdrl_body.extend(avi_strl(b"vids", 1, 25, 75)); // 3000 ms
        hdrl_body.extend(avi_strl(b"auds", 1, 1000, 3_500)); // 3500 ms
        let single = avi_riff(&riff_list(b"hdrl", &hdrl_body));
        assert_eq!(parse_bytes(&single), Some(3_500));

        // Falls back to avih when no valid strh stream exists.
        let avih_only = avi_riff(&riff_list(b"hdrl", &avi_avih(40_000, 50)));
        assert_eq!(parse_bytes(&avih_only), Some(2_000));

        // OpenDML LIST/odml inside hdrl -> None (ffprobe fallback).
        let mut odml_hdrl = hdrl_body.clone();
        odml_hdrl.extend(riff_list(b"odml", &riff_chunk(b"dmlh", &[0u8; 4])));
        let odml_avi = avi_riff(&riff_list(b"hdrl", &odml_hdrl));
        assert_eq!(parse_bytes(&odml_avi), None);

        // Multi-RIFF AVI without LIST/odml (trailing RIFF/AVIX) -> None.
        let avix = {
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&4u32.to_le_bytes());
            out.extend_from_slice(b"AVIX");
            out
        };
        let mut multi_riff = single.clone();
        multi_riff.extend(&avix);
        assert_eq!(parse_bytes(&multi_riff), None);

        // Odd outer RIFF size (word-aligned padding) followed by trailing RIFF/AVIX -> None,
        // while the same odd outer RIFF size alone still parses cleanly.
        let mut odd_body = riff_list(b"hdrl", &hdrl_body);
        odd_body.extend_from_slice(b"JUNK");
        odd_body.extend_from_slice(&1u32.to_le_bytes());
        odd_body.push(0); // unpadded odd chunk payload -> outer riff_size is odd
        let odd_single = avi_riff(&odd_body);
        assert_eq!(parse_bytes(&odd_single), Some(3_500));
        let mut odd_multi = odd_single;
        odd_multi.push(0); // even-alignment pad byte after outer RIFF
        odd_multi.extend(&avix);
        assert_eq!(parse_bytes(&odd_multi), None);

        // Top-level JUNK between RIFF/AVI and trailing RIFF/AVIX -> None.
        let mut junk_multi = single.clone();
        junk_multi.extend(riff_chunk(b"JUNK", &[0u8; 8]));
        junk_multi.extend(&avix);
        assert_eq!(parse_bytes(&junk_multi), None);

        // Truncated outer RIFF (declared riff_end > file_len) -> None.
        let mut truncated = single.clone();
        truncated.pop();
        assert_eq!(parse_bytes(&truncated), None);

        // Malformed outer RIFF size (< 4) -> None.
        let mut tiny_riff = single;
        tiny_riff[4..8].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(parse_bytes(&tiny_riff), None);
    }

    #[test]
    fn non_containers_and_reference_manifests_return_none() {
        assert_eq!(parse_bytes(b""), None);
        assert_eq!(parse_bytes(b"not a video at all"), None);
        assert_eq!(parse_bytes(b"#EXTM3U\nhttp://127.0.0.1/a.ts\n"), None);
        assert_eq!(parse_bytes(b"ffconcat version 1.0\nfile 'a.mp4'\n"), None);
        assert_eq!(
            parse_bytes(b"<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\"/>"),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn native_parser_matches_ffprobe_across_generated_containers() {
        let ffmpeg = Path::new("/usr/bin/ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let specs: &[(&str, &[&str])] = &[
            ("clip.mp4", &["-c:v", "mpeg4", "-pix_fmt", "yuv420p"]),
            ("clip.mov", &["-c:v", "mpeg4", "-pix_fmt", "yuv420p"]),
            ("clip.mkv", &["-c:v", "mpeg4", "-pix_fmt", "yuv420p"]),
            ("clip.webm", &["-c:v", "libvpx", "-pix_fmt", "yuv420p"]),
            ("clip.avi", &["-c:v", "mpeg4", "-pix_fmt", "yuv420p"]),
        ];

        for (name, codec_args) in specs {
            let path = dir.path().join(name);
            let status = std::process::Command::new(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=64x64:r=25:d=1.6",
                ])
                .args(*codec_args)
                .arg("-y")
                .arg(&path)
                .status()
                .expect("generate fixture");
            assert!(status.success(), "ffmpeg failed for {name}");

            let native = probe_container_duration_ms(&path);
            let ffprobe = crate::thumbs::probe_video_duration_ms_via_tools(ffmpeg, &path);
            assert!(
                native.is_some() && ffprobe.is_some(),
                "{name}: native={native:?} ffprobe={ffprobe:?}"
            );
            let diff = (native.unwrap() - ffprobe.unwrap()).abs();
            assert!(
                diff <= 50,
                "{name}: native={native:?} differed from ffprobe={ffprobe:?} by {diff}ms"
            );
        }
    }
}
