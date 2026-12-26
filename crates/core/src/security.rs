use crate::error::{HyperZipError, Result};
use std::path::{Component, Path, PathBuf};

/// Safety limits to prevent Zip-Slip and decompression bomb attacks.
#[derive(Debug, Clone)]
pub struct SecurityPolicy {
    /// Reject entries with absolute paths or `..` parent traversal.
    pub block_path_traversal: bool,
    /// Skip symlinks/hardlinks pointing outside destination directory.
    pub block_unsafe_links: bool,
    /// Optional maximum total extracted size in bytes (None = unlimited).
    pub max_total_bytes: Option<u64>,
    /// Optional maximum compression ratio guard (e.g., 1000x for files > 1 MiB).
    pub max_ratio: Option<f64>,
    /// Optional maximum number of files extracted.
    pub max_entries: Option<usize>,
}

impl Default for SecurityPolicy {
    fn default() -> Self {
        Self {
            block_path_traversal: true,
            block_unsafe_links: true,
            max_total_bytes: Some(50 * 1024 * 1024 * 1024), // 50 GiB safety ceiling
            max_ratio: Some(1000.0),
            max_entries: Some(500_000),
        }
    }
}

/// Sanitize an archive entry path and safely join it onto `base_dir`.
/// Prevents Zip-Slip vulnerabilities (`../`, absolute paths, Windows drive prefixes).
pub fn safe_join(base_dir: &Path, entry_name: &str, policy: &SecurityPolicy) -> Result<PathBuf> {
    let normalized = entry_name.replace('\\', "/");
    let raw_path = Path::new(&normalized);

    let mut clean = PathBuf::new();
    for component in raw_path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if policy.block_path_traversal {
                    return Err(HyperZipError::SecurityViolation(format!(
                        "Blocked parent directory traversal in archive entry: '{entry_name}'"
                    )));
                }
                clean.pop();
            }
            Component::RootDir | Component::Prefix(_) => {
                if policy.block_path_traversal {
                    return Err(HyperZipError::SecurityViolation(format!(
                        "Blocked absolute path in archive entry: '{entry_name}'"
                    )));
                }
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Ok(base_dir.to_path_buf());
    }

    Ok(base_dir.join(clean))
}

/// Normalize an archive entry path for consistent display and matching (forward slashes, no leading `./` or `/`).
pub fn normalize_entry_name(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim_start_matches('/');
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        parts.push(seg);
    }
    let joined = parts.join("/");
    if replaced.ends_with('/') && !joined.is_empty() {
        format!("{joined}/")
    } else {
        joined
    }
}

/// Validate compression ratio against decompression bomb threshold.
pub fn check_bomb_ratio(
    entry_name: &str,
    compressed_size: u64,
    uncompressed_size: u64,
    policy: &SecurityPolicy,
) -> Result<()> {
    if let Some(max_ratio) = policy.max_ratio {
        // Only check reasonably large outputs (> 16 MiB) to avoid false positives on empty/highly repetitive small files.
        if uncompressed_size > 16 * 1024 * 1024 && compressed_size > 0 {
            let ratio = uncompressed_size as f64 / compressed_size as f64;
            if ratio > max_ratio {
                return Err(HyperZipError::SecurityViolation(format!(
                    "Potential decompression bomb detected in '{entry_name}' (ratio {ratio:.1}x exceeds limit {max_ratio:.0}x)"
                )));
            }
        }
    }
    Ok(())
}

/// Return true if entry list contains a single top-level directory or single top-level file,
/// meaning smart extraction does not need to wrap output in an extra folder.
pub fn should_create_smart_folder(entry_names: &[String]) -> bool {
    let mut roots = std::collections::HashSet::new();
    for raw in entry_names {
        let norm = normalize_entry_name(raw);
        let trimmed = norm.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.split('/').next().unwrap_or(trimmed);
        if !first.is_empty() {
            roots.insert(first.to_string());
            if roots.len() > 1 {
                return true;
            }
        }
    }
    false
}
