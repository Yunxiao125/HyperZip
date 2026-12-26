//! HyperZip Core Engine
//!
//! High-performance, memory-safe multi-format compression, extraction, AES-256 encryption,
//! multi-volume splitting/merging, integrity testing, repair/salvage, hashing, and benchmarking.

pub mod bench;
pub mod compress;
pub mod error;
pub mod extract;
pub mod format;
pub mod hash;
pub mod inspect;
pub mod ops;
pub mod security;
pub mod volume;

pub use bench::{run_benchmark, BenchmarkReport, BenchmarkRow};
pub use compress::{compress, summarize_compress, CompressOptions, CompressReport};
pub use error::{HyperZipError, Result};
pub use extract::{extract, ExtractOptions, ExtractReport};
pub use format::{strip_archive_extension, ArchiveFormat, CompressionLevel, FormatInfo, ZipMethod};
pub use hash::{compute_batch_hashes, compute_bytes_hashes, compute_file_hashes, format_bytes, FileHashes};
pub use inspect::{list_archive, preview_entry, ArchiveListing, EntryInfo, PreviewResult};
pub use ops::{
    convert_archive, repair_archive, test_archive, zip_delete_entries, RepairReport, TestReport,
};
pub use security::SecurityPolicy;
pub use volume::{
    discover_volume_parts, is_volume_part, merge_volumes, parse_byte_size, split_file,
    VolumeManifest, VolumePartInfo,
};
