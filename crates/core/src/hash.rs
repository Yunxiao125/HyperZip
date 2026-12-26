use crate::error::Result;
use md5::{Digest as Md5Digest, Md5};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

/// Complete multi-algorithm cryptographic and checksum digest for a file or buffer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHashes {
    pub path: Option<String>,
    pub size: u64,
    pub crc32: String,
    pub md5: String,
    pub sha256: String,
    pub blake3: String,
}

/// Compute CRC32, MD5, SHA-256, and BLAKE3 in a single streaming pass.
pub fn compute_file_hashes(path: &Path) -> Result<FileHashes> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);

    let mut crc_hasher = crc32fast::Hasher::new();
    let mut md5_hasher = Md5::new();
    let mut sha256_hasher = Sha256::new();
    let mut blake3_hasher = blake3::Hasher::new();

    let mut buf = vec![0u8; 256 * 1024];
    let mut total_size = 0u64;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        total_size += n as u64;
        crc_hasher.update(chunk);
        md5_hasher.update(chunk);
        sha256_hasher.update(chunk);
        blake3_hasher.update(chunk);
    }

    Ok(FileHashes {
        path: Some(path.display().to_string()),
        size: total_size,
        crc32: format!("{:08x}", crc_hasher.finalize()),
        md5: hex::encode(md5_hasher.finalize()),
        sha256: hex::encode(sha256_hasher.finalize()),
        blake3: blake3_hasher.finalize().to_hex().to_string(),
    })
}

/// Compute hashes for multiple files in parallel across all CPU cores using Rayon.
pub fn compute_batch_hashes(paths: &[std::path::PathBuf]) -> Vec<Result<FileHashes>> {
    use rayon::prelude::*;
    paths.par_iter().map(|p| compute_file_hashes(p)).collect()
}

/// Compute CRC32, MD5, SHA-256, and BLAKE3 for an in-memory byte slice.
pub fn compute_bytes_hashes(data: &[u8]) -> FileHashes {
    let mut crc_hasher = crc32fast::Hasher::new();
    crc_hasher.update(data);
    let md5 = hex::encode(Md5::digest(data));
    let sha256 = hex::encode(Sha256::digest(data));
    let blake3 = blake3::hash(data).to_hex().to_string();

    FileHashes {
        path: None,
        size: data.len() as u64,
        crc32: format!("{:08x}", crc_hasher.finalize()),
        md5,
        sha256,
        blake3,
    }
}

/// Format byte count into a human-readable string (e.g. `12.4 MiB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    format!("{val:.2} {}", UNITS[idx])
}
