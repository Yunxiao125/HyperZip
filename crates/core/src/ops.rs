use crate::compress::{compress, CompressOptions, CompressReport};
use crate::error::Result;
use crate::extract::{extract, ExtractOptions};
use crate::format::ArchiveFormat;
use crate::inspect::{open_codec_reader, resolve_archive_path};
use crate::security::{normalize_entry_name, SecurityPolicy};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Result of archive integrity testing (`test`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestReport {
    pub archive_path: String,
    pub format: ArchiveFormat,
    pub ok: bool,
    pub entries_checked: usize,
    pub bytes_verified: u64,
    pub errors: Vec<String>,
}

/// Result of attempting to salvage/repair a damaged archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairReport {
    pub source_archive: String,
    pub repaired_archive: String,
    pub entries_salvaged: usize,
    pub entries_failed: usize,
    pub details: Vec<String>,
}

/// Verify every entry of an archive can be decompressed and passes checksum checks.
pub fn test_archive(path: &Path, password: Option<&str>) -> Result<TestReport> {
    let (resolved, _tmp) = resolve_archive_path(path)?;
    let format = ArchiveFormat::detect(path)?;
    let pw = password.filter(|p| !p.is_empty());

    let mut entries_checked = 0usize;
    let mut bytes_verified = 0u64;
    let mut errors = Vec::new();

    match format {
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(BufReader::new(File::open(&resolved)?))?;
            for i in 0..archive.len() {
                let is_encrypted = archive.by_index_raw(i).map(|r| r.encrypted()).unwrap_or(false);
                let res = if is_encrypted {
                    match pw {
                        Some(p) => archive.by_index_decrypt(i, p.as_bytes()),
                        None => archive.by_index(i),
                    }
                } else {
                    archive.by_index(i)
                };
                match res {
                    Ok(mut entry) => {
                        let name = entry.name()?.to_string();
                        entries_checked += 1;
                        if entry.is_dir() {
                            continue;
                        }
                        let mut sink = io::sink();
                        match io::copy(&mut entry, &mut sink) {
                            Ok(n) => bytes_verified += n,
                            Err(e) => errors.push(format!("Entry '{name}' failed CRC/decode: {e}")),
                        }
                    }
                    Err(e) => {
                        errors.push(format!("Entry #{i} header/password error: {e}"));
                    }
                }
            }
        }
        ArchiveFormat::SevenZ => {
            let pwd = match pw {
                Some(p) => sevenz_rust2::Password::from(p),
                None => sevenz_rust2::Password::empty(),
            };
            let mut reader = sevenz_rust2::ArchiveReader::open(&resolved, pwd)?;
            reader.for_each_entries(|entry, r| {
                entries_checked += 1;
                if entry.is_directory() {
                    return Ok(true);
                }
                match io::copy(r, &mut io::sink()) {
                    Ok(n) => bytes_verified += n,
                    Err(e) => errors.push(format!("Entry '{}' failed: {e}", entry.name())),
                }
                Ok(true)
            })?;
        }
        ArchiveFormat::Rar => {
            let mut reader = match pw {
                Some(p) => rar_rs::ArchiveReader::open_with_password(&resolved, p)?,
                None => rar_rs::ArchiveReader::open(&resolved)?,
            };
            let list: Vec<_> = reader
                .entries()
                .map(|e| (e.id(), e.name().to_string(), e.is_dir()))
                .collect();
            for (id, name, is_dir) in list {
                entries_checked += 1;
                if is_dir {
                    continue;
                }
                match reader.read_entry(id) {
                    Ok(bytes) => bytes_verified += bytes.len() as u64,
                    Err(e) => errors.push(format!("Entry '{name}' failed: {e}")),
                }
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
                match item {
                    Ok(mut entry) => {
                        let name = entry
                            .path()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|_| "<unknown>".into());
                        entries_checked += 1;
                        if entry.header().entry_type().is_file() {
                            match io::copy(&mut entry, &mut io::sink()) {
                                Ok(n) => bytes_verified += n,
                                Err(e) => errors.push(format!("Entry '{name}' failed: {e}")),
                            }
                        }
                    }
                    Err(e) => errors.push(format!("TAR stream error: {e}")),
                }
            }
        }
        single => {
            let mut decoder = open_codec_reader(&resolved, single)?;
            entries_checked = 1;
            match io::copy(&mut decoder, &mut io::sink()) {
                Ok(n) => bytes_verified = n,
                Err(e) => errors.push(format!("Stream decode error: {e}")),
            }
        }
    }

    Ok(TestReport {
        archive_path: path.display().to_string(),
        format,
        ok: errors.is_empty(),
        entries_checked,
        bytes_verified,
        errors,
    })
}

/// Convert an archive from one format to another (e.g. `.zip` -> `.tar.zst` or `.7z`).
pub fn convert_archive(
    input: &Path,
    output: &Path,
    input_password: Option<&str>,
    options: &CompressOptions,
) -> Result<CompressReport> {
    let staging = TempDir::new()?;
    let ext_opts = ExtractOptions {
        smart_extract: false,
        overwrite: true,
        password: input_password.map(ToString::to_string),
        ..Default::default()
    };
    extract(input, staging.path(), &ext_opts, &SecurityPolicy::default())?;

    let mut top_items: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(staging.path())? {
        top_items.push(entry?.path());
    }
    compress(&top_items, output, options)
}

/// Attempt best-effort salvage/repair of a damaged or truncated ZIP/TAR archive into a new clean ZIP.
pub fn repair_archive(input: &Path, output: &Path, password: Option<&str>) -> Result<RepairReport> {
    let format = ArchiveFormat::detect(input).unwrap_or(ArchiveFormat::Zip);
    let pw = password.filter(|p| !p.is_empty());

    let mut salvaged = 0usize;
    let mut failed = 0usize;
    let mut details = Vec::new();

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let mut out_zip = ZipWriter::new(BufWriter::with_capacity(256 * 1024, File::create(output)?));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    match format {
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(BufReader::new(File::open(input)?))?;
            for i in 0..archive.len() {
                let is_encrypted = archive.by_index_raw(i).map(|r| r.encrypted()).unwrap_or(false);
                let res = if is_encrypted {
                    match pw {
                        Some(p) => archive.by_index_decrypt(i, p.as_bytes()),
                        None => archive.by_index(i),
                    }
                } else {
                    archive.by_index(i)
                };
                match res {
                    Ok(mut entry) => {
                        let entry_name = entry.name()?.to_string();
                        let name = normalize_entry_name(&entry_name);
                        if entry.is_dir() {
                            let _ = out_zip.add_directory(&name, opts);
                            salvaged += 1;
                            continue;
                        }
                        let mut data = Vec::new();
                        match entry.read_to_end(&mut data) {
                            Ok(_) => {
                                if out_zip.start_file(&name, opts).is_ok()
                                    && io::Write::write_all(&mut out_zip, &data).is_ok()
                                {
                                    salvaged += 1;
                                } else {
                                    failed += 1;
                                    details.push(format!("Failed writing salvaged entry '{name}'"));
                                }
                            }
                            Err(e) => {
                                if !data.is_empty() {
                                    // Preserve partial recovered bytes
                                    let partial_name = format!("{name}.partial");
                                    if out_zip.start_file(&partial_name, opts).is_ok()
                                        && io::Write::write_all(&mut out_zip, &data).is_ok()
                                    {
                                        salvaged += 1;
                                        details.push(format!(
                                            "Partially recovered '{name}' ({} bytes) despite error: {e}",
                                            data.len()
                                        ));
                                    } else {
                                        failed += 1;
                                    }
                                } else {
                                    failed += 1;
                                    details.push(format!("Unreadable entry '{name}': {e}"));
                                }
                            }
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        details.push(format!("Corrupt entry index #{i}: {e}"));
                    }
                }
            }
        }
        ArchiveFormat::Rar => {
            let mut reader = match pw {
                Some(p) => rar_rs::ArchiveReader::open_salvage_with_password(input, p)?,
                None => rar_rs::ArchiveReader::open_salvage(input)?,
            };
            let list: Vec<_> = reader
                .entries()
                .map(|e| (e.id(), e.name().to_string(), e.is_dir()))
                .collect();
            for (id, raw_name, is_dir) in list {
                let name = normalize_entry_name(&raw_name);
                if is_dir {
                    let _ = out_zip.add_directory(&name, opts);
                    salvaged += 1;
                    continue;
                }
                match reader.read_entry(id) {
                    Ok(data) => {
                        if out_zip.start_file(&name, opts).is_ok()
                            && io::Write::write_all(&mut out_zip, &data).is_ok()
                        {
                            salvaged += 1;
                        } else {
                            failed += 1;
                            details.push(format!("Failed writing salvaged RAR entry '{name}'"));
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        details.push(format!("Unreadable RAR entry '{name}': {e}"));
                    }
                }
            }
        }
        other => {
            let decoder = open_codec_reader(input, other)?;
            let mut archive = tar::Archive::new(decoder);
            match archive.entries() {
                Ok(entries) => {
                    for item in entries {
                        match item {
                            Ok(mut entry) => {
                                let name = normalize_entry_name(
                                    &entry.path().unwrap_or_default().to_string_lossy(),
                                );
                                if entry.header().entry_type().is_dir() {
                                    let _ = out_zip.add_directory(&name, opts);
                                    salvaged += 1;
                                    continue;
                                }
                                let mut data = Vec::new();
                                match entry.read_to_end(&mut data) {
                                    Ok(_) => {
                                        if out_zip.start_file(&name, opts).is_ok()
                                            && io::Write::write_all(&mut out_zip, &data).is_ok()
                                        {
                                            salvaged += 1;
                                        }
                                    }
                                    Err(e) => {
                                        failed += 1;
                                        details.push(format!("Failed reading '{name}': {e}"));
                                    }
                                }
                            }
                            Err(e) => {
                                failed += 1;
                                details.push(format!("Stream ended or corrupted: {e}"));
                                break;
                            }
                        }
                    }
                }
                Err(e) => {
                    failed += 1;
                    details.push(format!("Failed opening TAR stream: {e}"));
                }
            }
        }
    }

    out_zip.finish()?;

    Ok(RepairReport {
        source_archive: input.display().to_string(),
        repaired_archive: output.display().to_string(),
        entries_salvaged: salvaged,
        entries_failed: failed,
        details,
    })
}

/// Remove one or more entries from an existing ZIP archive in-place (via atomic staging file).
pub fn zip_delete_entries(archive_path: &Path, entries_to_remove: &[String]) -> Result<usize> {
    let targets: std::collections::HashSet<String> = entries_to_remove
        .iter()
        .map(|s| normalize_entry_name(s))
        .collect();

    let tmp_path = archive_path.with_extension("zip.hz_tmp");
    let mut removed = 0usize;

    let res: Result<usize> = (|| {
        let mut src = ZipArchive::new(BufReader::new(File::open(archive_path)?))?;
        let mut dst = ZipWriter::new(BufWriter::new(File::create(&tmp_path)?));
        if !src.comment().is_empty() {
            dst.set_comment(String::from_utf8_lossy(src.comment()).into_owned())?;
        }

        for i in 0..src.len() {
            let entry = src.by_index_raw(i)?;
            let entry_name = entry.name()?.to_string();
            let norm = normalize_entry_name(&entry_name);
            if targets.contains(&norm) || targets.contains(norm.trim_end_matches('/')) {
                removed += 1;
                continue;
            }
            dst.raw_copy_file(entry)?;
        }
        dst.finish()?;
        Ok(removed)
    })();

    match res {
        Ok(count) => {
            if let Err(e) = fs::rename(&tmp_path, archive_path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(e.into());
            }
            Ok(count)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            Err(e)
        }
    }
}
