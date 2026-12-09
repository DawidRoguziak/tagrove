//! The safe opener of ZIP archives shared by the backup bundle (`backup_service`) and the
//! metadata export (`tag_transfer`): the declared central directory is bounded before the
//! `zip` crate materializes it.

use std::{fs, io::Read, path::Path};

use crate::error::AppResult;

/// Upper bound for a declared central directory: 2,000,000 entries at an average
/// of 512 bytes each. Archives written by this application use far less per entry.
pub(super) const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 1024 * 1024 * 1024;

/// Opens a ZIP archive (a backup bundle, a metadata export) after checking the entry count its end records
/// declare. `zip::ZipArchive::new` materializes the whole central directory (about
/// 200 bytes of memory per entry) before `validate_archive` can apply the entry limit,
/// so the declared count is bounded here first. `subject` names the archive in the
/// refusals ("Backup archive").
pub(super) fn open_archive(
    path: &Path,
    max_entries: u64,
    subject: &str,
) -> AppResult<zip::ZipArchive<fs::File>> {
    let mut file = fs::File::open(path)?;
    check_declared_central_directory(&mut file, max_entries, subject)?;
    Ok(zip::ZipArchive::new(file)?)
}

const EOCD_SIGNATURE: [u8; 4] = 0x0605_4b50u32.to_le_bytes();
const ZIP64_EOCD_SIGNATURE: [u8; 4] = 0x0606_4b50u32.to_le_bytes();
const ZIP64_LOCATOR_SIGNATURE: [u8; 4] = 0x0706_4b50u32.to_le_bytes();
const EOCD_LEN: u64 = 22;
const ZIP64_LOCATOR_LEN: u64 = 20;
const ZIP64_EOCD_FIXED_LEN: u64 = 56;
const CENTRAL_HEADER_MIN_LEN: u64 = 46;
/// The crate allocates a ZIP64 end record's extensible data sector in full; this
/// application writes none, so anything past 64 KiB is not a bundle.
const MAX_ZIP64_EXTENSIBLE_BYTES: u64 = 64 * 1024;

fn le_u16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default())
}

fn le_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default())
}

fn read_exact_at(
    reader: &mut (impl Read + std::io::Seek),
    offset: u64,
    buf: &mut [u8],
) -> AppResult<()> {
    reader.seek(std::io::SeekFrom::Start(offset))?;
    reader.read_exact(buf)?;
    Ok(())
}

/// Rejects an archive whose end of central directory records declare more than
/// `max_entries` entries or an implausible central directory size, reading only the
/// tail of the file and the ZIP64 end record.
///
/// Every end-of-central-directory signature in the region the `zip` crate searches
/// (the last 22 bytes plus a 64 KiB comment) is checked, not only the last one, because
/// the crate falls back to an earlier candidate when a later one does not parse. A
/// candidate the crate skips without reading entries is skipped here too. For a ZIP64
/// candidate the end record must sit exactly where its locator points and be
/// consistent; the crate then uses that record, so the count checked here is the count
/// it parses. Archives with data prepended before the ZIP (where the crate would search
/// further for the ZIP64 end record) are rejected; this application never writes them.
pub(super) fn check_declared_central_directory(
    reader: &mut (impl Read + std::io::Seek),
    max_entries: u64,
    subject: &str,
) -> AppResult<()> {
    let file_len = reader.seek(std::io::SeekFrom::End(0))?;
    let tail_len = file_len.min(EOCD_LEN + u64::from(u16::MAX) + 64);
    let tail_start = file_len - tail_len;
    let mut tail = vec![0u8; tail_len as usize];
    read_exact_at(reader, tail_start, &mut tail)?;

    for at in (0..tail.len().saturating_sub(EOCD_LEN as usize - 1)).rev() {
        if tail[at..at + 4] != EOCD_SIGNATURE {
            continue;
        }
        let eocd_offset = tail_start + at as u64;
        let eocd = &tail[at..at + EOCD_LEN as usize];
        let disk_number = le_u16(eocd, 4);
        let disk_with_directory = le_u16(eocd, 6);
        let files_on_disk = le_u16(eocd, 8);
        let files = le_u16(eocd, 10);
        let directory_size = le_u32(eocd, 12);
        let directory_offset = le_u32(eocd, 16);
        let comment_len = le_u16(eocd, 20);
        if eocd_offset + EOCD_LEN + u64::from(comment_len) > file_len {
            continue;
        }
        let may_be_zip64 =
            files == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX;
        let mut locator = [0u8; ZIP64_LOCATOR_LEN as usize];
        let has_locator = may_be_zip64
            && eocd_offset >= ZIP64_LOCATOR_LEN
            && read_exact_at(reader, eocd_offset - ZIP64_LOCATOR_LEN, &mut locator).is_ok()
            && locator[..4] == ZIP64_LOCATOR_SIGNATURE;

        if !has_locator {
            // ZIP32: at most 65,535 entries, so only the directory size can be implausible.
            if disk_number != 0
                || disk_with_directory != 0
                || files_on_disk != files
                || (files > 0 && u64::from(directory_offset) >= eocd_offset)
            {
                continue;
            }
            if u64::from(files) > max_entries {
                return Err(format!("{subject} contains too many entries").into());
            }
            if u64::from(directory_size) > MAX_CENTRAL_DIRECTORY_BYTES {
                return Err(format!("{subject} has an implausible central directory size").into());
            }
            continue;
        }

        let locator_offset = eocd_offset - ZIP64_LOCATOR_LEN;
        let locator_disk_with_directory = le_u32(&locator, 4);
        let zip64_offset = le_u64(&locator, 8);
        let number_of_disks = le_u32(&locator, 16);
        if zip64_offset >= locator_offset || number_of_disks > 1 {
            continue;
        }
        let invalid_zip64 = || format!("{subject} has an invalid ZIP64 end of central directory");
        if locator_offset - zip64_offset < ZIP64_EOCD_FIXED_LEN {
            return Err(invalid_zip64().into());
        }
        let mut record = [0u8; ZIP64_EOCD_FIXED_LEN as usize];
        read_exact_at(reader, zip64_offset, &mut record)?;
        let record_size = le_u64(&record, 4);
        let zip64_disk_number = le_u32(&record, 16);
        let zip64_disk_with_directory = le_u32(&record, 20);
        let zip64_files_on_disk = le_u64(&record, 24);
        let zip64_files = le_u64(&record, 32);
        let zip64_directory_size = le_u64(&record, 40);
        let zip64_directory_offset = le_u64(&record, 48);
        if record[..4] != ZIP64_EOCD_SIGNATURE
            || record_size.checked_add(12) != Some(locator_offset - zip64_offset)
            || record_size > ZIP64_EOCD_FIXED_LEN - 12 + MAX_ZIP64_EXTENSIBLE_BYTES
            || zip64_disk_number != 0
            || zip64_disk_with_directory != locator_disk_with_directory
            || zip64_files_on_disk != zip64_files
        {
            return Err(invalid_zip64().into());
        }
        if zip64_files > max_entries {
            return Err(format!("{subject} contains too many entries").into());
        }
        let directory_end = zip64_directory_offset.checked_add(zip64_directory_size);
        if zip64_directory_size > MAX_CENTRAL_DIRECTORY_BYTES
            || directory_end.is_none_or(|end| end > zip64_offset)
            || zip64_files.saturating_mul(CENTRAL_HEADER_MIN_LEN) > zip64_directory_size
        {
            return Err(format!("{subject} has an implausible central directory size").into());
        }
    }
    Ok(())
}
