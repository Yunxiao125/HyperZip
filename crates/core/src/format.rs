use crate::error::{HyperZipError, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Supported archive and single-file compression formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    TarLz4,
    TarBr,
    TarLz,
    Gz,
    Bz2,
    Xz,
    Zst,
    Lz4,
    Br,
    Lz,
}

impl ArchiveFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Rar => "rar",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarBz2 => "tar.bz2",
            Self::TarXz => "tar.xz",
            Self::TarZst => "tar.zst",
            Self::TarLz4 => "tar.lz4",
            Self::TarBr => "tar.br",
            Self::TarLz => "tar.lz",
            Self::Gz => "gz",
            Self::Bz2 => "bz2",
            Self::Xz => "xz",
            Self::Zst => "zst",
            Self::Lz4 => "lz4",
            Self::Br => "br",
            Self::Lz => "lz",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z (LZMA2)",
            Self::Rar => "RAR (RAR5/RAR4)",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ (Gzip)",
            Self::TarBz2 => "TAR.BZ2 (Bzip2)",
            Self::TarXz => "TAR.XZ (LZMA2)",
            Self::TarZst => "TAR.ZST (Zstandard)",
            Self::TarLz4 => "TAR.LZ4 (LZ4)",
            Self::TarBr => "TAR.BR (Brotli)",
            Self::TarLz => "TAR.LZ (Lzip)",
            Self::Gz => "GZIP (.gz)",
            Self::Bz2 => "BZIP2 (.bz2)",
            Self::Xz => "XZ (.xz)",
            Self::Zst => "Zstandard (.zst)",
            Self::Lz4 => "LZ4 (.lz4)",
            Self::Br => "Brotli (.br)",
            Self::Lz => "Lzip (.lz)",
        }
    }

    pub fn is_single_file_codec(self) -> bool {
        matches!(
            self,
            Self::Gz | Self::Bz2 | Self::Xz | Self::Zst | Self::Lz4 | Self::Br | Self::Lz
        )
    }

    pub fn supports_encryption(self) -> bool {
        matches!(self, Self::Zip | Self::SevenZ | Self::Rar)
    }

    pub fn supports_comment(self) -> bool {
        matches!(self, Self::Zip)
    }

    pub fn parse(s: &str) -> Result<Self> {
        let norm = s.trim().trim_start_matches('.').to_lowercase().replace('_', ".");
        match norm.as_str() {
            "zip" | "cbz" | "jar" | "whl" | "epub" | "docx" | "xlsx" | "pptx" => Ok(Self::Zip),
            "7z" | "sevenz" | "seven.z" | "7zip" => Ok(Self::SevenZ),
            "rar" | "cbr" | "rar4" | "rar5" | "rar7" => Ok(Self::Rar),
            "tar" => Ok(Self::Tar),
            "tar.gz" | "tgz" | "targz" => Ok(Self::TarGz),
            "tar.bz2" | "tbz2" | "tbz" | "tarbz2" => Ok(Self::TarBz2),
            "tar.xz" | "txz" | "tarxz" => Ok(Self::TarXz),
            "tar.zst" | "tar.zstd" | "tzst" | "tzstd" | "tarzst" => Ok(Self::TarZst),
            "tar.lz4" | "tlz4" | "tarlz4" => Ok(Self::TarLz4),
            "tar.br" | "tbr" | "tarbr" => Ok(Self::TarBr),
            "tar.lz" | "tlz" | "tarlz" => Ok(Self::TarLz),
            "gz" | "gzip" => Ok(Self::Gz),
            "bz2" | "bzip2" => Ok(Self::Bz2),
            "xz" | "lzma2" => Ok(Self::Xz),
            "zst" | "zstd" | "zstandard" => Ok(Self::Zst),
            "lz4" => Ok(Self::Lz4),
            "br" | "brotli" => Ok(Self::Br),
            "lz" | "lzip" => Ok(Self::Lz),
            _ => Err(HyperZipError::UnsupportedFormat(s.to_string())),
        }
    }

    /// Detect format from file extension first, then fall back to magic bytes.
    pub fn detect(path: &Path) -> Result<Self> {
        if let Some(fmt) = Self::from_path_extension(path) {
            return Ok(fmt);
        }
        if path.is_file() {
            if let Some(fmt) = Self::from_magic_bytes(path)? {
                return Ok(fmt);
            }
        }
        Err(HyperZipError::UnknownFormat(path.to_path_buf()))
    }

    pub fn from_path_extension(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();

        // Strip trailing multi-volume suffix (.part001, .001) if present
        let stripped = strip_volume_suffix(&name);

        let compound_map: &[(&str, Self)] = &[
            (".tar.gz", Self::TarGz),
            (".tar.bz2", Self::TarBz2),
            (".tar.xz", Self::TarXz),
            (".tar.zst", Self::TarZst),
            (".tar.zstd", Self::TarZst),
            (".tar.lz4", Self::TarLz4),
            (".tar.br", Self::TarBr),
            (".tar.lz", Self::TarLz),
            (".tgz", Self::TarGz),
            (".tbz2", Self::TarBz2),
            (".tbz", Self::TarBz2),
            (".txz", Self::TarXz),
            (".tzst", Self::TarZst),
            (".tlz4", Self::TarLz4),
            (".tbr", Self::TarBr),
            (".tlz", Self::TarLz),
            (".zip", Self::Zip),
            (".cbz", Self::Zip),
            (".jar", Self::Zip),
            (".7z", Self::SevenZ),
            (".rar", Self::Rar),
            (".cbr", Self::Rar),
            (".tar", Self::Tar),
            (".gz", Self::Gz),
            (".bz2", Self::Bz2),
            (".xz", Self::Xz),
            (".zst", Self::Zst),
            (".zstd", Self::Zst),
            (".lz4", Self::Lz4),
            (".br", Self::Br),
            (".lz", Self::Lz),
        ];

        for (ext, fmt) in compound_map {
            if stripped.ends_with(ext) {
                return Some(*fmt);
            }
        }
        None
    }

    pub fn from_magic_bytes(path: &Path) -> Result<Option<Self>> {
        let mut file = File::open(path)?;
        let mut buf = [0u8; 512];
        let n = file.read(&mut buf)?;
        let header = &buf[..n];

        if header.len() >= 4 {
            // ZIP: PK\x03\x04, PK\x05\x06, PK\x07\x08
            if header.starts_with(b"PK\x03\x04")
                || header.starts_with(b"PK\x05\x06")
                || header.starts_with(b"PK\x07\x08")
            {
                return Ok(Some(Self::Zip));
            }
            // RAR 1.4 legacy: RE~^
            if header.starts_with(b"RE~^") {
                return Ok(Some(Self::Rar));
            }
            // ZSTD: 0x28 0xB5 0x2F 0xFD
            if header.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
                return Ok(Some(Self::Zst));
            }
            // LZ4 Frame: 0x04 0x22 0x4D 0x18
            if header.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
                return Ok(Some(Self::Lz4));
            }
            // LZIP: "LZIP"
            if header.starts_with(b"LZIP") {
                return Ok(Some(Self::Lz));
            }
        }
        if header.len() >= 7 {
            // RAR4: 52 61 72 21 1A 07 00 | RAR5/7: 52 61 72 21 1A 07 01 00
            if header.starts_with(b"Rar!\x1A\x07\x00") || header.starts_with(b"Rar!\x1A\x07\x01") {
                return Ok(Some(Self::Rar));
            }
        }
        if header.len() >= 6 {
            // 7z: 37 7A BC AF 27 1C
            if header.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
                return Ok(Some(Self::SevenZ));
            }
            // XZ: FD 37 7A 58 5A 00
            if header.starts_with(&[0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00]) {
                return Ok(Some(Self::Xz));
            }
        }
        if header.len() >= 3 {
            // Bzip2: "BZh"
            if header.starts_with(b"BZh") {
                return Ok(Some(Self::Bz2));
            }
        }
        if header.len() >= 2 {
            // Gzip: 1F 8B
            if header.starts_with(&[0x1F, 0x8B]) {
                return Ok(Some(Self::Gz));
            }
        }
        // POSIX ustar TAR magic at offset 257
        if header.len() >= 262 && &header[257..262] == b"ustar" {
            return Ok(Some(Self::Tar));
        }

        Ok(None)
    }

    pub fn all_info() -> Vec<FormatInfo> {
        let all = [
            Self::Zip,
            Self::SevenZ,
            Self::Rar,
            Self::TarZst,
            Self::TarGz,
            Self::TarXz,
            Self::TarBz2,
            Self::TarLz4,
            Self::TarBr,
            Self::TarLz,
            Self::Tar,
            Self::Zst,
            Self::Gz,
            Self::Xz,
            Self::Bz2,
            Self::Lz4,
            Self::Br,
            Self::Lz,
        ];
        all.iter()
            .map(|&f| FormatInfo {
                id: f,
                extension: f.extension(),
                name: f.display_name(),
                single_file_only: f.is_single_file_codec(),
                supports_encryption: f.supports_encryption(),
                supports_comment: f.supports_comment(),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatInfo {
    pub id: ArchiveFormat,
    pub extension: &'static str,
    pub name: &'static str,
    pub single_file_only: bool,
    pub supports_encryption: bool,
    pub supports_comment: bool,
}

/// Strip `.part001` or `.001` volume suffix for extension detection.
pub fn strip_volume_suffix(filename: &str) -> &str {
    if let Some(pos) = filename.rfind(".part") {
        let after = &filename[pos + 5..];
        if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) {
            return &filename[..pos];
        }
    }
    if let Some(pos) = filename.rfind('.') {
        let after = &filename[pos + 1..];
        if after.len() >= 3 && after.chars().all(|c| c.is_ascii_digit()) {
            return &filename[..pos];
        }
    }
    filename
}

/// Strip compound or single archive extensions (e.g. `backup.tar.zst` -> `backup`).
pub fn strip_archive_extension(filename: &str) -> String {
    let stripped = strip_volume_suffix(filename);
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

/// Normalized compression level presets shared across all codecs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompressionLevel {
    Store,
    Fastest,
    Fast,
    #[default]
    Normal,
    Maximum,
    Ultra,
}

impl CompressionLevel {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "0" | "store" | "none" | "copy" => Ok(Self::Store),
            "1" | "2" | "fastest" => Ok(Self::Fastest),
            "3" | "4" | "fast" => Ok(Self::Fast),
            "5" | "6" | "normal" | "default" | "balanced" => Ok(Self::Normal),
            "7" | "8" | "max" | "maximum" | "best" => Ok(Self::Maximum),
            "9" | "ultra" | "extreme" => Ok(Self::Ultra),
            _ => Err(HyperZipError::InvalidArgument(format!(
                "Invalid compression level: '{s}' (use 0/store, 1/fastest, 3/fast, 5/normal, 7/maximum, 9/ultra)"
            ))),
        }
    }

    pub fn as_numeric(self) -> u32 {
        match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 3,
            Self::Normal => 5,
            Self::Maximum => 7,
            Self::Ultra => 9,
        }
    }

    pub fn to_flate2(self) -> flate2::Compression {
        flate2::Compression::new(match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 3,
            Self::Normal => 6,
            Self::Maximum => 8,
            Self::Ultra => 9,
        })
    }

    pub fn to_bzip2(self) -> bzip2::Compression {
        match self {
            Self::Store => bzip2::Compression::fast(),
            Self::Fastest => bzip2::Compression::fast(),
            Self::Fast => bzip2::Compression::new(3),
            Self::Normal => bzip2::Compression::default(),
            Self::Maximum => bzip2::Compression::new(8),
            Self::Ultra => bzip2::Compression::best(),
        }
    }

    pub fn to_zstd(self) -> i32 {
        match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 3,
            Self::Normal => 6,
            Self::Maximum => 12,
            Self::Ultra => 19,
        }
    }

    pub fn to_xz(self) -> u32 {
        match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 3,
            Self::Normal => 6,
            Self::Maximum => 7,
            Self::Ultra => 9,
        }
    }

    pub fn to_brotli(self) -> u32 {
        match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 4,
            Self::Normal => 6,
            Self::Maximum => 9,
            Self::Ultra => 11,
        }
    }

    pub fn to_zip_level(self) -> i64 {
        match self {
            Self::Store => 0,
            Self::Fastest => 1,
            Self::Fast => 3,
            Self::Normal => 6,
            Self::Maximum => 8,
            Self::Ultra => 9,
        }
    }
}

/// Optional inner compression method for `.zip` archives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZipMethod {
    Store,
    #[default]
    Deflate,
    Bzip2,
    Zstd,
    Lzma,
}

impl ZipMethod {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "store" | "none" | "copy" => Ok(Self::Store),
            "deflate" | "gzip" | "zlib" => Ok(Self::Deflate),
            "bzip2" | "bz2" => Ok(Self::Bzip2),
            "zstd" | "zst" => Ok(Self::Zstd),
            "lzma" | "xz" => Ok(Self::Lzma),
            _ => Err(HyperZipError::InvalidArgument(format!(
                "Unsupported ZIP method: '{s}' (store, deflate, bzip2, zstd, lzma)"
            ))),
        }
    }
}
