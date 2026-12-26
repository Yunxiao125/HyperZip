use std::path::PathBuf;
use thiserror::Error;

/// Unified error type for all HyperZip operations.
#[derive(Debug, Error)]
pub enum HyperZipError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Unsupported archive format: {0}")]
    UnsupportedFormat(String),

    #[error("Unknown or undetectable archive format for: {0}")]
    UnknownFormat(PathBuf),

    #[error("Password required to open encrypted archive")]
    PasswordRequired,

    #[error("Invalid password for encrypted archive")]
    InvalidPassword,

    #[error("Security violation: {0}")]
    SecurityViolation(String),

    #[error("Archive integrity check failed: {0}")]
    IntegrityError(String),

    #[error("Missing volume part: {0}")]
    MissingVolume(PathBuf),

    #[error("Invalid argument: {0}")]
    InvalidArgument(String),

    #[error("ZIP error: {0}")]
    Zip(String),

    #[error("7z error: {0}")]
    SevenZ(String),

    #[error("RAR error: {0}")]
    Rar(String),

    #[error("Walkdir error: {0}")]
    WalkDir(#[from] walkdir::Error),

    #[error("Glob pattern error: {0}")]
    Glob(#[from] globset::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Compression/Decompression error: {0}")]
    Codec(String),

    #[error("Operation failed: {0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, HyperZipError>;

impl From<zip::result::ZipError> for HyperZipError {
    fn from(err: zip::result::ZipError) -> Self {
        match err {
            zip::result::ZipError::InvalidPassword => HyperZipError::InvalidPassword,
            zip::result::ZipError::Io(e) => HyperZipError::Io(e),
            other => HyperZipError::Zip(other.to_string()),
        }
    }
}

impl From<sevenz_rust2::Error> for HyperZipError {
    fn from(err: sevenz_rust2::Error) -> Self {
        let msg = err.to_string();
        let lower = msg.to_lowercase();
        if lower.contains("password") {
            if lower.contains("required") || lower.contains("empty") {
                HyperZipError::PasswordRequired
            } else {
                HyperZipError::InvalidPassword
            }
        } else {
            HyperZipError::SevenZ(msg)
        }
    }
}

impl From<rar_rs::error::RarError> for HyperZipError {
    fn from(err: rar_rs::error::RarError) -> Self {
        let msg = err.to_string();
        let lower = msg.to_lowercase();
        if lower.contains("password") || lower.contains("encrypted") {
            if lower.contains("required") || lower.contains("missing") || lower.contains("no password") {
                HyperZipError::PasswordRequired
            } else {
                HyperZipError::InvalidPassword
            }
        } else {
            HyperZipError::Rar(msg)
        }
    }
}
