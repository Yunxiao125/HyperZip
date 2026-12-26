use crate::error::{HyperZipError, Result};
use crate::format::ArchiveFormat;
use crate::security::normalize_entry_name;
use crate::volume::{is_volume_part, merge_volumes};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use tempfile::NamedTempFile;
use zip::ZipArchive;

/// Metadata for a single archive entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryInfo {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed_size: u64,
    pub ratio_percent: f64,
    pub crc32: Option<String>,
    pub method: String,
    pub encrypted: bool,
    pub modified: Option<String>,
}

/// Summary metadata for an inspected archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveListing {
    pub path: String,
    pub format: ArchiveFormat,
    pub format_name: String,
    pub archive_size: u64,
    pub total_uncompressed: u64,
    pub total_compressed: u64,
    pub ratio_percent: f64,
    pub entry_count: usize,
    pub file_count: usize,
    pub dir_count: usize,
    pub encrypted: bool,
    pub comment: Option<String>,
    pub entries: Vec<EntryInfo>,
}

/// In-memory preview payload for a file inside an archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewResult {
    pub entry_path: String,
    pub size: u64,
    pub mime_type: String,
    /// `"text"`, `"image"`, or `"binary"`
    pub kind: String,
    pub truncated: bool,
    pub text_content: Option<String>,
    pub base64_content: Option<String>,
}

/// Open a stream decoder for TAR-wrapped compressed formats.
pub(crate) fn open_codec_reader(
    path: &Path,
    format: ArchiveFormat,
) -> Result<Box<dyn Read + Send>> {
    let file = BufReader::with_capacity(256 * 1024, File::open(path)?);
    let reader: Box<dyn Read + Send> = match format {
        ArchiveFormat::Tar => Box::new(file),
        ArchiveFormat::TarGz | ArchiveFormat::Gz => {
            Box::new(flate2::read::MultiGzDecoder::new(file))
        }
        ArchiveFormat::TarBz2 | ArchiveFormat::Bz2 => {
            Box::new(bzip2::read::MultiBzDecoder::new(file))
        }
        ArchiveFormat::TarXz | ArchiveFormat::Xz => {
            Box::new(lzma_rust2::XzReader::new(file, false))
        }
        ArchiveFormat::TarZst | ArchiveFormat::Zst => {
            let dec = zstd::stream::read::Decoder::new(file)?;
            Box::new(dec)
        }
        ArchiveFormat::TarLz4 | ArchiveFormat::Lz4 => {
            Box::new(lz4_flex::frame::FrameDecoder::new(file))
        }
        ArchiveFormat::TarBr | ArchiveFormat::Br => {
            Box::new(brotli::Decompressor::new(file, 64 * 1024))
        }
        ArchiveFormat::TarLz | ArchiveFormat::Lz => {
            Box::new(lzma_rust2::LzipReader::new(file))
        }
        _ => {
            return Err(HyperZipError::UnsupportedFormat(format!(
                "Cannot open stream decoder for {}",
                format.display_name()
            )));
        }
    };
    Ok(reader)
}

/// Resolve a path that may be a split volume part into a temporary merged file if needed.
pub(crate) fn resolve_archive_path(
    path: &Path,
) -> Result<(std::path::PathBuf, Option<NamedTempFile>)> {
    if is_volume_part(path) {
        let tmp = NamedTempFile::new()?;
        let tmp_path = tmp.path().to_path_buf();
        merge_volumes(path, Some(&tmp_path))?;
        Ok((tmp_path, Some(tmp)))
    } else {
        Ok((path.to_path_buf(), None))
    }
}

/// List all entries and summary stats inside an archive without extracting to disk.
pub fn list_archive(path: &Path, password: Option<&str>) -> Result<ArchiveListing> {
    let (resolved, _tmp) = resolve_archive_path(path)?;
    let format = ArchiveFormat::detect(path)?;
    let archive_size = std::fs::metadata(&resolved)?.len();
    let pw = password.filter(|p| !p.is_empty());

    let mut entries = Vec::new();
    let mut comment = None;
    let mut encrypted = false;

    match format {
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(BufReader::new(File::open(&resolved)?))?;
            if !archive.comment().is_empty() {
                comment = Some(String::from_utf8_lossy(archive.comment()).to_string());
            }
            for i in 0..archive.len() {
                let entry = match archive.by_index_raw(i) {
                    Ok(e) => e,
                    Err(e) => return Err(e.into()),
                };
                if entry.encrypted() {
                    encrypted = true;
                }
                let size = entry.size();
                let comp = entry.compressed_size();
                let ratio = if size > 0 {
                    (comp as f64 / size as f64) * 100.0
                } else {
                    0.0
                };
                let modified = entry.last_modified().map(|dt| {
                    format!(
                        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                        dt.year(),
                        dt.month(),
                        dt.day(),
                        dt.hour(),
                        dt.minute(),
                        dt.second()
                    )
                });
                let entry_name = entry.name()?.to_string();
                entries.push(EntryInfo {
                    path: normalize_entry_name(&entry_name),
                    is_dir: entry.is_dir(),
                    size,
                    compressed_size: comp,
                    ratio_percent: ratio,
                    crc32: Some(format!("{:08x}", entry.crc32())),
                    method: format!("{:?}", entry.compression()),
                    encrypted: entry.encrypted(),
                    modified,
                });
            }
        }
        ArchiveFormat::SevenZ => {
            let pwd = match pw {
                Some(p) => sevenz_rust2::Password::from(p),
                None => sevenz_rust2::Password::empty(),
            };
            let reader = sevenz_rust2::ArchiveReader::open(&resolved, pwd)?;
            for entry in &reader.archive().files {
                let is_dir = entry.is_directory();
                let size = entry.size();
                let modified = if entry.has_last_modified_date {
                    let nt = entry.last_modified_date();
                    Some(format!("{nt:?}"))
                } else {
                    None
                };
                entries.push(EntryInfo {
                    path: normalize_entry_name(entry.name()),
                    is_dir,
                    size,
                    compressed_size: 0,
                    ratio_percent: 0.0,
                    crc32: if entry.has_crc {
                        Some(format!("{:08x}", entry.crc))
                    } else {
                        None
                    },
                    method: "7z".into(),
                    encrypted: pw.is_some(),
                    modified,
                });
            }
        }
        ArchiveFormat::Rar => {
            let reader = match pw {
                Some(p) => rar_rs::ArchiveReader::open_with_password(&resolved, p)?,
                None => rar_rs::ArchiveReader::open(&resolved)?,
            };
            for entry in reader.entries() {
                let is_dir = entry.is_dir();
                let size = entry.unpacked_size();
                let comp = entry.packed_size();
                if entry.is_encrypted() {
                    encrypted = true;
                }
                let ratio = if size > 0 {
                    (comp as f64 / size as f64) * 100.0
                } else {
                    0.0
                };
                let mtime = entry.raw_mtime();
                let modified = if mtime > 0 {
                    // DOS date/time unpacking for RAR timestamps
                    let year = ((mtime >> 25) & 0x7f) + 1980;
                    let month = (mtime >> 21) & 0x0f;
                    let day = (mtime >> 16) & 0x1f;
                    let hour = (mtime >> 11) & 0x1f;
                    let min = (mtime >> 5) & 0x3f;
                    let sec = (mtime & 0x1f) * 2;
                    if (1..=12).contains(&month) && (1..=31).contains(&day) {
                        Some(format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}"))
                    } else {
                        None
                    }
                } else {
                    None
                };
                entries.push(EntryInfo {
                    path: normalize_entry_name(entry.name()),
                    is_dir,
                    size,
                    compressed_size: comp,
                    ratio_percent: ratio,
                    crc32: entry.crc32().map(|c| format!("{c:08x}")),
                    method: entry.method_name().to_string(),
                    encrypted: entry.is_encrypted(),
                    modified,
                });
            }
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarLz4
        | ArchiveFormat::TarBr
        | ArchiveFormat::TarLz => {
            let decoder = open_codec_reader(&resolved, format)?;
            let mut archive = tar::Archive::new(decoder);
            for item in archive.entries()? {
                let entry = item?;
                let header = entry.header();
                let is_dir = header.entry_type().is_dir();
                let size = header.size().unwrap_or(0);
                let path_str = entry
                    .path()?
                    .to_string_lossy()
                    .to_string();
                let modified = header.mtime().ok().and_then(|secs| {
                    chrono::DateTime::from_timestamp(secs as i64, 0)
                        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
                });
                entries.push(EntryInfo {
                    path: normalize_entry_name(&path_str),
                    is_dir,
                    size,
                    compressed_size: 0,
                    ratio_percent: 0.0,
                    crc32: None,
                    method: format.display_name().to_string(),
                    encrypted: false,
                    modified,
                });
            }
        }
        single => {
            let raw_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            let ext_dot = format!(".{}", single.extension());
            let inner_name = raw_name
                .strip_suffix(&ext_dot)
                .unwrap_or("output.bin")
                .to_string();
            entries.push(EntryInfo {
                path: inner_name,
                is_dir: false,
                size: 0,
                compressed_size: archive_size,
                ratio_percent: 0.0,
                crc32: None,
                method: single.display_name().to_string(),
                encrypted: false,
                modified: None,
            });
        }
    }

    let file_count = entries.iter().filter(|e| !e.is_dir).count();
    let dir_count = entries.iter().filter(|e| e.is_dir).count();
    let total_uncompressed: u64 = entries.iter().map(|e| e.size).sum();
    let total_compressed = if matches!(format, ArchiveFormat::Zip) {
        entries.iter().map(|e| e.compressed_size).sum()
    } else {
        archive_size
    };
    let ratio_percent = if total_uncompressed > 0 {
        (archive_size as f64 / total_uncompressed as f64) * 100.0
    } else {
        0.0
    };

    Ok(ArchiveListing {
        path: path.display().to_string(),
        format,
        format_name: format.display_name().to_string(),
        archive_size,
        total_uncompressed,
        total_compressed,
        ratio_percent,
        entry_count: entries.len(),
        file_count,
        dir_count,
        encrypted,
        comment,
        entries,
    })
}

/// Preview an entry inside an archive directly in memory without extracting to disk.
pub fn preview_entry(
    path: &Path,
    target_entry: &str,
    password: Option<&str>,
    max_bytes: usize,
) -> Result<PreviewResult> {
    let (resolved, _tmp) = resolve_archive_path(path)?;
    let format = ArchiveFormat::detect(path)?;
    let norm_target = normalize_entry_name(target_entry);
    let pw = password.filter(|p| !p.is_empty());
    let limit = max_bytes.max(1024).min(8 * 1024 * 1024);

    let (buf, total_size) = match format {
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(BufReader::new(File::open(&resolved)?))?;
            let (idx, is_encrypted) = {
                let mut found = None;
                for i in 0..archive.len() {
                    let raw = archive.by_index_raw(i)?;
                    let raw_name = raw.name()?.to_string();
                    if normalize_entry_name(&raw_name) == norm_target {
                        found = Some((i, raw.encrypted()));
                        break;
                    }
                }
                found.ok_or_else(|| {
                    HyperZipError::InvalidArgument(format!("Entry not found: {target_entry}"))
                })?
            };
            let mut file = if is_encrypted {
                match pw {
                    Some(p) => archive.by_index_decrypt(idx, p.as_bytes())?,
                    None => return Err(HyperZipError::PasswordRequired),
                }
            } else {
                archive.by_index(idx)?
            };
            let total = file.size();
            let mut out = Vec::new();
            file.by_ref().take(limit as u64).read_to_end(&mut out)?;
            (out, total)
        }
        ArchiveFormat::SevenZ => {
            let pwd = match pw {
                Some(p) => sevenz_rust2::Password::from(p),
                None => sevenz_rust2::Password::empty(),
            };
            let mut reader = sevenz_rust2::ArchiveReader::open(&resolved, pwd)?;
            let mut found_data: Option<(Vec<u8>, u64)> = None;
            reader.for_each_entries(|entry, r| {
                if normalize_entry_name(entry.name()) == norm_target && !entry.is_directory() {
                    let mut out = Vec::new();
                    let _ = r.take(limit as u64).read_to_end(&mut out)?;
                    found_data = Some((out, entry.size()));
                    return Ok(false);
                }
                Ok(true)
            })?;
            found_data.ok_or_else(|| {
                HyperZipError::InvalidArgument(format!("Entry not found: {target_entry}"))
            })?
        }
        ArchiveFormat::Rar => {
            let mut reader = match pw {
                Some(p) => rar_rs::ArchiveReader::open_with_password(&resolved, p)?,
                None => rar_rs::ArchiveReader::open(&resolved)?,
            };
            let target = reader
                .entries()
                .find(|e| !e.is_dir() && normalize_entry_name(e.name()) == norm_target)
                .map(|e| (e.id(), e.unpacked_size()))
                .ok_or_else(|| {
                    HyperZipError::InvalidArgument(format!("Entry not found: {target_entry}"))
                })?;
            let mut data = reader.read_entry(target.0)?;
            if data.len() > limit {
                data.truncate(limit);
            }
            (data, target.1)
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarLz4
        | ArchiveFormat::TarBr
        | ArchiveFormat::TarLz => {
            let decoder = open_codec_reader(&resolved, format)?;
            let mut archive = tar::Archive::new(decoder);
            let mut found_data = None;
            for item in archive.entries()? {
                let mut entry = item?;
                let p = normalize_entry_name(&entry.path()?.to_string_lossy());
                if p == norm_target {
                    let total = entry.header().size().unwrap_or(0);
                    let mut out = Vec::new();
                    entry.by_ref().take(limit as u64).read_to_end(&mut out)?;
                    found_data = Some((out, total));
                    break;
                }
            }
            found_data.ok_or_else(|| {
                HyperZipError::InvalidArgument(format!("Entry not found: {target_entry}"))
            })?
        }
        single => {
            let mut decoder = open_codec_reader(&resolved, single)?;
            let mut out = Vec::new();
            decoder.by_ref().take(limit as u64).read_to_end(&mut out)?;
            let sz = out.len() as u64;
            (out, sz)
        }
    };

    let truncated = total_size > buf.len() as u64;
    let mime = mime_guess::from_path(&norm_target)
        .first_or_octet_stream()
        .essence_str()
        .to_string();

    if mime.starts_with("image/") && !truncated {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
        return Ok(PreviewResult {
            entry_path: norm_target,
            size: total_size,
            mime_type: mime,
            kind: "image".into(),
            truncated: false,
            text_content: None,
            base64_content: Some(b64),
        });
    }

    // Check if content looks like valid UTF-8 text without excessive NUL bytes
    let has_nul = buf.iter().take(4096).any(|&b| b == 0);
    if !has_nul {
        if let Ok(text) = String::from_utf8(buf.clone()) {
            return Ok(PreviewResult {
                entry_path: norm_target,
                size: total_size,
                mime_type: if mime == "application/octet-stream" {
                    "text/plain".into()
                } else {
                    mime
                },
                kind: "text".into(),
                truncated,
                text_content: Some(text),
                base64_content: None,
            });
        }
    }

    // Hex preview for binary files (first 512 bytes)
    let hex_len = buf.len().min(512);
    let mut hex_dump = String::new();
    for (i, chunk) in buf[..hex_len].chunks(16).enumerate() {
        hex_dump.push_str(&format!("{:08x}  ", i * 16));
        for b in chunk {
            hex_dump.push_str(&format!("{b:02x} "));
        }
        for _ in chunk.len()..16 {
            hex_dump.push_str("   ");
        }
        hex_dump.push_str(" |");
        for &b in chunk {
            let c = if (32..=126).contains(&b) { b as char } else { '.' };
            hex_dump.push(c);
        }
        hex_dump.push_str("|\n");
    }

    Ok(PreviewResult {
        entry_path: norm_target,
        size: total_size,
        mime_type: mime,
        kind: "binary".into(),
        truncated: total_size > hex_len as u64,
        text_content: Some(hex_dump),
        base64_content: None,
    })
}
