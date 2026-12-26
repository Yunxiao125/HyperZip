use crate::error::{HyperZipError, Result};
use crate::format::{strip_volume_suffix, ArchiveFormat};
use crate::inspect::{list_archive, open_codec_reader, resolve_archive_path};
use crate::security::{check_bomb_ratio, normalize_entry_name, safe_join, should_create_smart_folder, SecurityPolicy};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::time::Instant;
use zip::ZipArchive;

/// Options controlling archive extraction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractOptions {
    /// Automatically create a named subfolder when the archive has multiple root items.
    #[serde(default = "default_true")]
    pub smart_extract: bool,
    /// Overwrite existing files if present.
    #[serde(default = "default_true")]
    pub overwrite: bool,
    /// Optional password for encrypted archives.
    #[serde(default)]
    pub password: Option<String>,
    /// Optional list of candidate passwords to try automatically (password book).
    #[serde(default)]
    pub password_candidates: Vec<String>,
    /// Optional subset of entry paths to extract (selective extraction).
    #[serde(default)]
    pub selected_entries: Vec<String>,
    /// Skip directory structure and place all files directly in output dir.
    #[serde(default)]
    pub flatten: bool,
}

fn default_true() -> bool {
    true
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            smart_extract: true,
            overwrite: true,
            password: None,
            password_candidates: Vec::new(),
            selected_entries: Vec::new(),
            flatten: false,
        }
    }
}

/// Result summary after extracting an archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractReport {
    pub archive_path: String,
    pub output_dir: String,
    pub smart_folder_created: bool,
    pub format: ArchiveFormat,
    pub files_extracted: usize,
    pub dirs_created: usize,
    pub skipped_count: usize,
    pub total_bytes: u64,
    pub elapsed_ms: u128,
    pub used_password: bool,
}

fn derive_folder_stem(archive_path: &Path) -> String {
    let raw = archive_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "extracted".into());
    let stripped = strip_volume_suffix(&raw);
    let lower = stripped.to_lowercase();
    for ext in [
        ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.zstd", ".tar.lz4", ".tar.br",
        ".tar.lz", ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".tlz4", ".tbr", ".tlz", ".zip",
        ".cbz", ".jar", ".7z", ".rar", ".cbr", ".tar", ".gz", ".bz2", ".xz", ".zst", ".zstd",
        ".lz4", ".br", ".lz",
    ] {
        if lower.ends_with(ext) && stripped.len() > ext.len() {
            return stripped[..stripped.len() - ext.len()].to_string();
        }
    }
    stripped.to_string()
}

fn build_target_path(
    base_dir: &Path,
    raw_name: &str,
    flatten: bool,
    policy: &SecurityPolicy,
) -> Result<PathBuf> {
    if flatten {
        let norm = normalize_entry_name(raw_name);
        let base_name = norm
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(&norm);
        safe_join(base_dir, base_name, policy)
    } else {
        safe_join(base_dir, raw_name, policy)
    }
}

fn matches_selection(entry_name: &str, selection: &HashSet<String>) -> bool {
    if selection.is_empty() {
        return true;
    }
    let norm = normalize_entry_name(entry_name);
    if selection.contains(&norm) || selection.contains(norm.trim_end_matches('/')) {
        return true;
    }
    // Also match children of a selected folder
    for sel in selection {
        let folder = if sel.ends_with('/') {
            sel.clone()
        } else {
            format!("{sel}/")
        };
        if norm.starts_with(&folder) {
            return true;
        }
    }
    false
}

/// Extract an archive into `output_dir`, supporting smart extraction, selective extraction,
/// AES-256 decryption (with optional password dictionary auto-try), and Zip-Slip/bomb guards.
pub fn extract(
    archive_path: &Path,
    output_dir: &Path,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<ExtractReport> {
    let start = Instant::now();
    let (resolved, _tmp) = resolve_archive_path(archive_path)?;
    let format = ArchiveFormat::detect(archive_path)?;

    let mut candidates: Vec<Option<String>> = Vec::new();
    if let Some(p) = options.password.as_deref().filter(|s| !s.is_empty()) {
        candidates.push(Some(p.to_string()));
    }
    for p in &options.password_candidates {
        if !p.is_empty() && !candidates.iter().any(|c| c.as_deref() == Some(p.as_str())) {
            candidates.push(Some(p.clone()));
        }
    }
    if candidates.is_empty() {
        candidates.push(None);
    }

    let selection: HashSet<String> = options
        .selected_entries
        .iter()
        .map(|s| normalize_entry_name(s))
        .collect();

    // Determine effective destination (smart extract subfolder if needed)
    let mut final_dest = output_dir.to_path_buf();
    let mut smart_folder_created = false;
    if options.smart_extract && !format.is_single_file_codec() && selection.is_empty() {
        for cand in &candidates {
            if let Ok(listing) = list_archive(archive_path, cand.as_deref()) {
                let names: Vec<String> = listing.entries.iter().map(|e| e.path.clone()).collect();
                if should_create_smart_folder(&names) {
                    final_dest = output_dir.join(derive_folder_stem(archive_path));
                    smart_folder_created = true;
                }
                break;
            }
        }
    }
    fs::create_dir_all(&final_dest)?;

    let mut last_err: Option<HyperZipError> = None;
    for candidate in &candidates {
        let pw = candidate.as_deref();
        let res = match format {
            ArchiveFormat::Zip => {
                extract_zip(&resolved, &final_dest, pw, &selection, options, policy)
            }
            ArchiveFormat::SevenZ => {
                extract_7z(&resolved, &final_dest, pw, &selection, options, policy)
            }
            ArchiveFormat::Rar => {
                extract_rar(&resolved, &final_dest, pw, &selection, options, policy)
            }
            ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarBz2
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarZst
            | ArchiveFormat::TarLz4
            | ArchiveFormat::TarBr
            | ArchiveFormat::TarLz => {
                extract_tar(&resolved, format, &final_dest, &selection, options, policy)
            }
            single => extract_single_file(archive_path, &resolved, single, &final_dest, options, policy),
        };

        match res {
            Ok((files_extracted, dirs_created, skipped_count, total_bytes)) => {
                return Ok(ExtractReport {
                    archive_path: archive_path.display().to_string(),
                    output_dir: final_dest.display().to_string(),
                    smart_folder_created,
                    format,
                    files_extracted,
                    dirs_created,
                    skipped_count,
                    total_bytes,
                    elapsed_ms: start.elapsed().as_millis(),
                    used_password: pw.is_some(),
                });
            }
            Err(e @ HyperZipError::InvalidPassword)
            | Err(e @ HyperZipError::PasswordRequired) => {
                last_err = Some(e);
                continue;
            }
            Err(other) => return Err(other),
        }
    }

    Err(last_err.unwrap_or(HyperZipError::PasswordRequired))
}

fn extract_zip(
    path: &Path,
    dest: &Path,
    password: Option<&str>,
    selection: &HashSet<String>,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<(usize, usize, usize, u64)> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(path)?))?;
    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut skipped = 0usize;
    let mut total_bytes = 0u64;

    if let Some(max_entries) = policy.max_entries {
        if archive.len() > max_entries {
            return Err(HyperZipError::SecurityViolation(format!(
                "Archive entry count ({}) exceeds safety limit ({max_entries})",
                archive.len()
            )));
        }
    }

    for i in 0..archive.len() {
        let is_encrypted = {
            let raw = archive.by_index_raw(i)?;
            raw.encrypted()
        };
        let mut entry = if is_encrypted {
            match password {
                Some(pw) => archive.by_index_decrypt(i, pw.as_bytes())?,
                None => return Err(HyperZipError::PasswordRequired),
            }
        } else {
            archive.by_index(i)?
        };

        let name = entry.name()?.to_string();
        if !matches_selection(&name, selection) {
            continue;
        }

        check_bomb_ratio(&name, entry.compressed_size(), entry.size(), policy)?;

        if entry.is_dir() {
            if !options.flatten {
                let target = safe_join(dest, &name, policy)?;
                fs::create_dir_all(&target)?;
                dirs += 1;
            }
            continue;
        }

        let target = build_target_path(dest, &name, options.flatten, policy)?;
        if target.exists() && !options.overwrite {
            skipped += 1;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut out = BufWriter::with_capacity(256 * 1024, File::create(&target)?);
        let written = io::copy(&mut entry, &mut out)?;
        total_bytes += written;
        if let Some(max_total) = policy.max_total_bytes {
            if total_bytes > max_total {
                return Err(HyperZipError::SecurityViolation(format!(
                    "Extracted size exceeds safety ceiling ({max_total} bytes)"
                )));
            }
        }

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
        }

        files += 1;
    }

    Ok((files, dirs, skipped, total_bytes))
}

fn extract_7z(
    path: &Path,
    dest: &Path,
    password: Option<&str>,
    selection: &HashSet<String>,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<(usize, usize, usize, u64)> {
    let pwd = match password {
        Some(p) => sevenz_rust2::Password::from(p),
        None => sevenz_rust2::Password::empty(),
    };
    let mut reader = sevenz_rust2::ArchiveReader::open(path, pwd)?;

    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut skipped = 0usize;
    let mut total_bytes = 0u64;
    let mut policy_err: Option<HyperZipError> = None;

    reader.for_each_entries(|entry, r| {
        let name = entry.name().to_string();
        if !matches_selection(&name, selection) {
            return Ok(true);
        }

        if entry.is_directory() {
            if !options.flatten {
                match safe_join(dest, &name, policy) {
                    Ok(target) => {
                        fs::create_dir_all(&target)?;
                        dirs += 1;
                    }
                    Err(e) => {
                        policy_err = Some(e);
                        return Ok(false);
                    }
                }
            }
            return Ok(true);
        }

        let target = match build_target_path(dest, &name, options.flatten, policy) {
            Ok(t) => t,
            Err(e) => {
                policy_err = Some(e);
                return Ok(false);
            }
        };

        if target.exists() && !options.overwrite {
            skipped += 1;
            return Ok(true);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut out = BufWriter::with_capacity(256 * 1024, File::create(&target)?);
        let written = io::copy(r, &mut out)?;
        total_bytes += written;
        if let Some(max_total) = policy.max_total_bytes {
            if total_bytes > max_total {
                policy_err = Some(HyperZipError::SecurityViolation(format!(
                    "Extracted size exceeds safety ceiling ({max_total} bytes)"
                )));
                return Ok(false);
            }
        }
        files += 1;
        Ok(true)
    })?;

    if let Some(err) = policy_err {
        return Err(err);
    }

    Ok((files, dirs, skipped, total_bytes))
}

fn extract_rar(
    path: &Path,
    dest: &Path,
    password: Option<&str>,
    selection: &HashSet<String>,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<(usize, usize, usize, u64)> {
    let mut reader = match password {
        Some(p) => rar_rs::ArchiveReader::open_with_password(path, p)?,
        None => rar_rs::ArchiveReader::open(path)?,
    };

    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut skipped = 0usize;
    let mut total_bytes = 0u64;

    let entry_list: Vec<_> = reader
        .entries()
        .map(|e| (e.id(), e.name().to_string(), e.is_dir(), e.packed_size(), e.unpacked_size()))
        .collect();

    if let Some(max_entries) = policy.max_entries {
        if entry_list.len() > max_entries {
            return Err(HyperZipError::SecurityViolation(format!(
                "Archive entry count ({}) exceeds safety limit ({max_entries})",
                entry_list.len()
            )));
        }
    }

    for (id, name, is_dir, packed, unpacked) in entry_list {
        if !matches_selection(&name, selection) {
            continue;
        }
        check_bomb_ratio(&name, packed, unpacked, policy)?;

        if is_dir {
            if !options.flatten {
                let target = safe_join(dest, &name, policy)?;
                fs::create_dir_all(&target)?;
                dirs += 1;
            }
            continue;
        }

        let target = build_target_path(dest, &name, options.flatten, policy)?;
        if target.exists() && !options.overwrite {
            skipped += 1;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        let data = reader.read_entry(id)?;
        total_bytes += data.len() as u64;
        if let Some(max_total) = policy.max_total_bytes {
            if total_bytes > max_total {
                return Err(HyperZipError::SecurityViolation(format!(
                    "Extracted size exceeds safety ceiling ({max_total} bytes)"
                )));
            }
        }
        fs::write(&target, &data)?;
        files += 1;
    }

    Ok((files, dirs, skipped, total_bytes))
}

fn extract_tar(
    path: &Path,
    format: ArchiveFormat,
    dest: &Path,
    selection: &HashSet<String>,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<(usize, usize, usize, u64)> {
    let decoder = open_codec_reader(path, format)?;
    let mut archive = tar::Archive::new(decoder);

    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut skipped = 0usize;
    let mut total_bytes = 0u64;

    for item in archive.entries()? {
        let mut entry = item?;
        let entry_type = entry.header().entry_type();
        let raw_name = entry.path()?.to_string_lossy().to_string();

        if !matches_selection(&raw_name, selection) {
            continue;
        }

        if entry_type.is_symlink() || entry_type.is_hard_link() {
            if policy.block_unsafe_links {
                skipped += 1;
                continue;
            }
        }

        if entry_type.is_dir() {
            if !options.flatten {
                let target = safe_join(dest, &raw_name, policy)?;
                fs::create_dir_all(&target)?;
                dirs += 1;
            }
            continue;
        }

        if !entry_type.is_file() {
            skipped += 1;
            continue;
        }

        let target = build_target_path(dest, &raw_name, options.flatten, policy)?;
        if target.exists() && !options.overwrite {
            skipped += 1;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut out = BufWriter::with_capacity(256 * 1024, File::create(&target)?);
        let written = io::copy(&mut entry, &mut out)?;
        total_bytes += written;
        if let Some(max_total) = policy.max_total_bytes {
            if total_bytes > max_total {
                return Err(HyperZipError::SecurityViolation(format!(
                    "Extracted size exceeds safety ceiling ({max_total} bytes)"
                )));
            }
        }

        #[cfg(unix)]
        if let Ok(mode) = entry.header().mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
        }

        files += 1;
    }

    Ok((files, dirs, skipped, total_bytes))
}

fn extract_single_file(
    original_path: &Path,
    resolved: &Path,
    format: ArchiveFormat,
    dest: &Path,
    options: &ExtractOptions,
    policy: &SecurityPolicy,
) -> Result<(usize, usize, usize, u64)> {
    let output_name = derive_folder_stem(original_path);
    let target = safe_join(dest, &output_name, policy)?;
    if target.exists() && !options.overwrite {
        return Ok((0, 0, 1, 0));
    }
    let mut decoder = open_codec_reader(resolved, format)?;
    let mut out = BufWriter::with_capacity(256 * 1024, File::create(&target)?);
    let written = io::copy(&mut decoder, &mut out)?;
    Ok((1, 0, 0, written))
}
