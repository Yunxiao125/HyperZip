use crate::error::{HyperZipError, Result};
use crate::hash::compute_file_hashes;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

/// Metadata manifest generated alongside split volumes for verification and recovery awareness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeManifest {
    pub original_name: String,
    pub total_size: u64,
    pub part_size: u64,
    pub part_count: usize,
    pub sha256: String,
    pub blake3: String,
    pub parts: Vec<VolumePartInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumePartInfo {
    pub filename: String,
    pub index: usize,
    pub size: u64,
    pub crc32: String,
}

/// Parse human-readable size strings like `10M`, `100MB`, `1.5G`, `512K`, or plain bytes.
pub fn parse_byte_size(s: &str) -> Result<u64> {
    let raw = s.trim().to_uppercase();
    if raw.is_empty() {
        return Err(HyperZipError::InvalidArgument("Empty byte size".into()));
    }
    let (num_str, mult): (&str, f64) = if let Some(n) = raw.strip_suffix("GIB") {
        (n, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = raw.strip_suffix("GB") {
        (n, 1_000_000_000.0)
    } else if let Some(n) = raw.strip_suffix('G') {
        (n, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = raw.strip_suffix("MIB") {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = raw.strip_suffix("MB") {
        (n, 1_000_000.0)
    } else if let Some(n) = raw.strip_suffix('M') {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = raw.strip_suffix("KIB") {
        (n, 1024.0)
    } else if let Some(n) = raw.strip_suffix("KB") {
        (n, 1_000.0)
    } else if let Some(n) = raw.strip_suffix('K') {
        (n, 1024.0)
    } else if let Some(n) = raw.strip_suffix('B') {
        (n, 1.0)
    } else {
        (raw.as_str(), 1.0)
    };

    let value: f64 = num_str.trim().parse().map_err(|_| {
        HyperZipError::InvalidArgument(format!("Invalid byte size value: '{s}'"))
    })?;
    if !value.is_finite() || value <= 0.0 {
        return Err(HyperZipError::InvalidArgument(format!(
            "Byte size must be positive: '{s}'"
        )));
    }
    Ok((value * mult).round() as u64)
}

/// Split any file/archive into `.part001`, `.part002`, ... volumes + a `.hzvol.json` integrity manifest.
pub fn split_file(input: &Path, part_size: u64, output_dir: Option<&Path>) -> Result<VolumeManifest> {
    if part_size == 0 {
        return Err(HyperZipError::InvalidArgument(
            "Volume part size must be greater than 0".into(),
        ));
    }
    let meta = fs::metadata(input)?;
    let total_size = meta.len();
    let original_name = input
        .file_name()
        .ok_or_else(|| HyperZipError::InvalidArgument("Invalid input filename".into()))?
        .to_string_lossy()
        .to_string();

    let dest_dir = output_dir
        .map(Path::to_path_buf)
        .or_else(|| input.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&dest_dir)?;

    let hashes = compute_file_hashes(input)?;
    let mut reader = BufReader::with_capacity(256 * 1024, File::open(input)?);
    let mut buf = vec![0u8; 256 * 1024];

    let mut parts = Vec::new();
    let mut index = 1usize;

    loop {
        let part_filename = format!("{original_name}.part{index:03}");
        let part_path = dest_dir.join(&part_filename);
        let mut writer = BufWriter::with_capacity(256 * 1024, File::create(&part_path)?);
        let mut crc = crc32fast::Hasher::new();
        let mut written = 0u64;

        while written < part_size {
            let want = ((part_size - written) as usize).min(buf.len());
            let n = reader.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            crc.update(&buf[..n]);
            written += n as u64;
        }
        writer.flush()?;

        if written == 0 {
            let _ = fs::remove_file(&part_path);
            break;
        }

        parts.push(VolumePartInfo {
            filename: part_filename,
            index,
            size: written,
            crc32: format!("{:08x}", crc.finalize()),
        });
        index += 1;

        if written < part_size {
            break;
        }
    }

    let manifest = VolumeManifest {
        original_name: original_name.clone(),
        total_size,
        part_size,
        part_count: parts.len(),
        sha256: hashes.sha256,
        blake3: hashes.blake3,
        parts,
    };

    let manifest_path = dest_dir.join(format!("{original_name}.hzvol.json"));
    let json = serde_json::to_string_pretty(&manifest)?;
    fs::write(manifest_path, json)?;

    Ok(manifest)
}

/// Detect whether a path is a split volume (e.g. `foo.zip.part001` or `foo.zip.001`).
pub fn is_volume_part(path: &Path) -> bool {
    let name = match path.file_name() {
        Some(n) => n.to_string_lossy().to_lowercase(),
        None => return false,
    };
    if let Some(pos) = name.rfind(".part") {
        let after = &name[pos + 5..];
        if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    if let Some(pos) = name.rfind('.') {
        let after = &name[pos + 1..];
        if after.len() == 3 && after.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    false
}

/// Given any volume part path (e.g. `.part001` or `.part003`), discover all sequential volume parts.
pub fn discover_volume_parts(any_part: &Path) -> Result<(String, Vec<PathBuf>)> {
    let name = any_part
        .file_name()
        .ok_or_else(|| HyperZipError::InvalidArgument("Invalid volume path".into()))?
        .to_string_lossy()
        .to_string();
    let dir = any_part.parent().unwrap_or_else(|| Path::new("."));

    let (base_name, is_part_style, width) = if let Some(pos) = name.rfind(".part") {
        let after = &name[pos + 5..];
        if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) {
            (name[..pos].to_string(), true, after.len())
        } else {
            return Err(HyperZipError::InvalidArgument(format!(
                "Not a recognized volume filename: {name}"
            )));
        }
    } else if let Some(pos) = name.rfind('.') {
        let after = &name[pos + 1..];
        if after.len() >= 3 && after.chars().all(|c| c.is_ascii_digit()) {
            (name[..pos].to_string(), false, after.len())
        } else {
            return Err(HyperZipError::InvalidArgument(format!(
                "Not a recognized volume filename: {name}"
            )));
        }
    } else {
        return Err(HyperZipError::InvalidArgument(format!(
            "Not a recognized volume filename: {name}"
        )));
    };

    let mut parts = Vec::new();
    let mut idx = 1usize;
    loop {
        let fname = if is_part_style {
            format!("{base_name}.part{idx:0width$}")
        } else {
            format!("{base_name}.{idx:0width$}")
        };
        let p = dir.join(&fname);
        if !p.exists() {
            if idx == 1 {
                return Err(HyperZipError::MissingVolume(p));
            }
            break;
        }
        parts.push(p);
        idx += 1;
    }

    Ok((base_name, parts))
}

/// Merge sequential volume parts back into the original file, verifying manifest SHA-256 if present.
pub fn merge_volumes(any_part: &Path, output: Option<&Path>) -> Result<(PathBuf, u64, bool)> {
    let (base_name, parts) = discover_volume_parts(any_part)?;
    let dir = any_part.parent().unwrap_or_else(|| Path::new("."));
    let out_path = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dir.join(&base_name));

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let mut writer = BufWriter::with_capacity(256 * 1024, File::create(&out_path)?);
    let mut total_written = 0u64;
    let mut buf = vec![0u8; 256 * 1024];

    for part in &parts {
        let mut reader = BufReader::with_capacity(256 * 1024, File::open(part)?);
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            total_written += n as u64;
        }
    }
    writer.flush()?;

    // Verify manifest if present
    let manifest_path = dir.join(format!("{base_name}.hzvol.json"));
    let mut verified = false;
    if manifest_path.exists() {
        if let Ok(raw) = fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<VolumeManifest>(&raw) {
                let hashes = compute_file_hashes(&out_path)?;
                if hashes.sha256 != manifest.sha256 {
                    return Err(HyperZipError::IntegrityError(format!(
                        "Merged archive SHA-256 mismatch (expected {}, got {})",
                        manifest.sha256, hashes.sha256
                    )));
                }
                verified = true;
            }
        }
    }

    Ok((out_path, total_written, verified))
}
