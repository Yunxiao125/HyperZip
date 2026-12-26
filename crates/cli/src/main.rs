use anyhow::Result;
use clap::{Parser, Subcommand};
use hyperzip_core::{
    compress, compute_batch_hashes, convert_archive, extract, format_bytes, list_archive,
    merge_volumes, parse_byte_size, preview_entry, repair_archive, run_benchmark, split_file,
    summarize_compress, test_archive, zip_delete_entries, ArchiveFormat, CompressOptions,
    CompressionLevel, ExtractOptions, SecurityPolicy, ZipMethod,
};
use std::path::PathBuf;

/// HyperZip — Next-generation high-performance multi-format compression & decompression suite.
#[derive(Parser)]
#[command(name = "hyperzip", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Compress files or directories into an archive (ZIP, 7Z, TAR.*, GZ, BZ2, XZ, ZST, LZ4, BR, LZ).
    #[command(visible_alias = "c")]
    Compress {
        /// Output archive file path (format auto-detected from extension unless --format is given).
        #[arg(short, long)]
        output: PathBuf,

        /// Input files or directories.
        #[arg(required = true)]
        inputs: Vec<PathBuf>,

        /// Explicit output format override (zip, 7z, tar.zst, tar.gz, tar.xz, tar.bz2, tar.lz4, tar.br, tar.lz, tar, zst, gz, ...).
        #[arg(short, long)]
        format: Option<String>,

        /// Compression level: store(0), fastest(1), fast(3), normal(5), maximum(7), ultra(9).
        #[arg(short, long, default_value = "normal")]
        level: String,

        /// Inner compression method for ZIP archives (store, deflate, bzip2, zstd, lzma).
        #[arg(long, default_value = "deflate")]
        zip_method: String,

        /// AES-256 encryption password (ZIP and 7Z only).
        #[arg(short, long)]
        password: Option<String>,

        /// Disable filename/header encryption for 7Z archives.
        #[arg(long)]
        no_encrypt_headers: bool,

        /// Optional ZIP archive comment.
        #[arg(long)]
        comment: Option<String>,

        /// Exclude glob patterns (can be repeated, e.g. --exclude '*.tmp' --exclude node_modules).
        #[arg(short = 'e', long = "exclude")]
        excludes: Vec<String>,

        /// Number of worker threads (0 = auto-detect).
        #[arg(short = 'j', long, default_value_t = 0)]
        threads: usize,

        /// Split archive into multi-volume parts (e.g. 10MB, 100MB, 512KB).
        #[arg(short, long)]
        split: Option<String>,
    },

    /// Extract an archive with smart folder creation, Zip-Slip protection, and optional password dictionary.
    #[command(visible_alias = "x")]
    Extract {
        /// Path to the archive (or any split volume part like `.part001`).
        archive: PathBuf,

        /// Destination directory.
        #[arg(short, long, default_value = ".")]
        output: PathBuf,

        /// Disable smart subfolder creation.
        #[arg(long)]
        no_smart: bool,

        /// Do not overwrite existing files.
        #[arg(long)]
        skip_existing: bool,

        /// Flatten directory structure into destination directory.
        #[arg(long)]
        flatten: bool,

        /// Password for encrypted archive.
        #[arg(short, long)]
        password: Option<String>,

        /// Candidate passwords file (one per line) to auto-try.
        #[arg(long)]
        password_file: Option<PathBuf>,

        /// Extract only specified entry paths (repeatable).
        #[arg(long = "select")]
        selected: Vec<String>,
    },

    /// List archive contents without extracting.
    #[command(visible_alias = "l")]
    List {
        /// Path to the archive.
        archive: PathBuf,

        /// Password for encrypted archive.
        #[arg(short, long)]
        password: Option<String>,

        /// Output JSON instead of a formatted table.
        #[arg(long)]
        json: bool,
    },

    /// Preview a file inside an archive directly in memory.
    Preview {
        /// Path to the archive.
        archive: PathBuf,

        /// Entry path inside the archive.
        entry: String,

        /// Password for encrypted archive.
        #[arg(short, long)]
        password: Option<String>,

        /// Maximum bytes to read.
        #[arg(long, default_value_t = 65536)]
        max_bytes: usize,
    },

    /// Verify integrity of an archive by decoding and checking checksums.
    #[command(visible_alias = "t")]
    Test {
        /// Path to the archive.
        archive: PathBuf,

        /// Password for encrypted archive.
        #[arg(short, long)]
        password: Option<String>,
    },

    /// Convert an archive from one format to another (e.g. `.zip` -> `.tar.zst` or `.7z`).
    Convert {
        /// Source archive path.
        input: PathBuf,

        /// Destination archive path.
        output: PathBuf,

        /// Target format override.
        #[arg(short, long)]
        format: Option<String>,

        /// Compression level.
        #[arg(short, long, default_value = "normal")]
        level: String,

        /// Source archive password.
        #[arg(long)]
        in_password: Option<String>,

        /// Output archive password.
        #[arg(long)]
        out_password: Option<String>,
    },

    /// Salvage readable entries from a corrupted or truncated ZIP/TAR archive into a new clean ZIP.
    Repair {
        /// Damaged source archive.
        input: PathBuf,

        /// Repaired output ZIP path.
        output: PathBuf,

        /// Optional password.
        #[arg(short, long)]
        password: Option<String>,
    },

    /// Delete one or more entries from an existing ZIP archive.
    Delete {
        /// ZIP archive path.
        archive: PathBuf,

        /// Entry paths to remove.
        #[arg(required = true)]
        entries: Vec<String>,
    },

    /// Split a file/archive into `.part001` multi-volume parts with an integrity manifest.
    Split {
        /// Input file path.
        input: PathBuf,

        /// Part size (e.g. 1MB, 10MB, 100MB).
        #[arg(short, long)]
        size: String,

        /// Optional output directory.
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
    },

    /// Merge `.part001` volume parts back into the original file and verify SHA-256 manifest if present.
    Merge {
        /// Path to any part (e.g. `backup.zip.part001`).
        part: PathBuf,

        /// Optional merged output path.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Compute CRC32, MD5, SHA-256, and BLAKE3 hashes for one or more files in parallel.
    Hash {
        /// File paths to hash.
        #[arg(required = true)]
        files: Vec<PathBuf>,

        /// Optional expected hash to compare against.
        #[arg(long)]
        verify: Option<String>,

        /// Output JSON.
        #[arg(long)]
        json: bool,
    },

    /// Benchmark all compression algorithms on your CPU.
    Bench {
        /// Synthetic mixed corpus size in MiB.
        #[arg(short, long, default_value_t = 4)]
        size_mb: usize,

        /// Optional custom file to benchmark against.
        #[arg(short, long)]
        file: Option<PathBuf>,

        /// Output JSON.
        #[arg(long)]
        json: bool,
    },

    /// List all supported archive formats and capabilities.
    Formats,

    /// Launch the embedded local Web Workbench UI.
    Ui {
        /// Host address to bind.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,

        /// Port to listen on.
        #[arg(short, long, default_value_t = 8765)]
        port: u16,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Compress {
            output,
            inputs,
            format,
            level,
            zip_method,
            password,
            no_encrypt_headers,
            comment,
            excludes,
            threads,
            split,
        } => {
            let fmt = match format {
                Some(ref f) => ArchiveFormat::parse(f)?,
                None => ArchiveFormat::detect(&output)?,
            };
            let split_size = match split {
                Some(ref s) => Some(parse_byte_size(s)?),
                None => None,
            };
            let opts = CompressOptions {
                format: fmt,
                level: CompressionLevel::parse(&level)?,
                zip_method: ZipMethod::parse(&zip_method)?,
                password,
                encrypt_headers: !no_encrypt_headers,
                comment,
                exclude_patterns: excludes,
                threads,
                split_size,
            };
            let report = compress(&inputs, &output, &opts)?;
            println!("{}", summarize_compress(&report));
            if let Some(ref vol) = report.volumes {
                println!(
                    "Split into {} volumes (SHA-256: {})",
                    vol.part_count, vol.sha256
                );
            }
        }

        Commands::Extract {
            archive,
            output,
            no_smart,
            skip_existing,
            flatten,
            password,
            password_file,
            selected,
        } => {
            let mut candidates = Vec::new();
            if let Some(pf) = password_file {
                let text = std::fs::read_to_string(pf)?;
                for line in text.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        candidates.push(trimmed.to_string());
                    }
                }
            }
            let opts = ExtractOptions {
                smart_extract: !no_smart,
                overwrite: !skip_existing,
                password,
                password_candidates: candidates,
                selected_entries: selected,
                flatten,
            };
            let report = extract(&archive, &output, &opts, &SecurityPolicy::default())?;
            println!(
                "Extracted {} files, {} dirs ({}) -> {} in {} ms{}",
                report.files_extracted,
                report.dirs_created,
                format_bytes(report.total_bytes),
                report.output_dir,
                report.elapsed_ms,
                if report.smart_folder_created {
                    " [smart folder created]"
                } else {
                    ""
                }
            );
        }

        Commands::List {
            archive,
            password,
            json,
        } => {
            let listing = list_archive(&archive, password.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&listing)?);
            } else {
                println!(
                    "Archive: {} | Format: {} | Size: {} | {} files, {} dirs | Ratio: {:.1}%{}",
                    listing.path,
                    listing.format_name,
                    format_bytes(listing.archive_size),
                    listing.file_count,
                    listing.dir_count,
                    listing.ratio_percent,
                    if listing.encrypted { " [ENCRYPTED]" } else { "" }
                );
                if let Some(ref c) = listing.comment {
                    println!("Comment: {c}");
                }
                println!("{:-<96}", "");
                println!(
                    "{:<12} {:<12} {:<8} {:<10} {}",
                    "Size", "Packed", "Ratio", "CRC32", "Name"
                );
                println!("{:-<96}", "");
                for e in &listing.entries {
                    let sz = if e.is_dir {
                        "<DIR>".into()
                    } else {
                        format_bytes(e.size)
                    };
                    let pk = if e.is_dir || e.compressed_size == 0 {
                        "-".into()
                    } else {
                        format_bytes(e.compressed_size)
                    };
                    let rt = if e.is_dir || e.size == 0 || e.compressed_size == 0 {
                        "-".into()
                    } else {
                        format!("{:.1}%", e.ratio_percent)
                    };
                    let crc = e.crc32.as_deref().unwrap_or("-");
                    let lock = if e.encrypted { "* " } else { "" };
                    println!("{:<12} {:<12} {:<8} {:<10} {}{}", sz, pk, rt, crc, lock, e.path);
                }
            }
        }

        Commands::Preview {
            archive,
            entry,
            password,
            max_bytes,
        } => {
            let p = preview_entry(&archive, &entry, password.as_deref(), max_bytes)?;
            println!(
                "=== {} ({}, {}, kind: {}) ===",
                p.entry_path,
                format_bytes(p.size),
                p.mime_type,
                p.kind
            );
            if let Some(text) = p.text_content {
                print!("{text}");
                if !text.ends_with('\n') {
                    println!();
                }
            } else if p.kind == "image" {
                println!("[Image data: {} base64 chars]", p.base64_content.unwrap_or_default().len());
            }
        }

        Commands::Test { archive, password } => {
            let report = test_archive(&archive, password.as_deref())?;
            if report.ok {
                println!(
                    "OK: {} ({} entries checked, {} verified)",
                    report.archive_path,
                    report.entries_checked,
                    format_bytes(report.bytes_verified)
                );
            } else {
                eprintln!(
                    "FAILED: {} ({} errors found)",
                    report.archive_path,
                    report.errors.len()
                );
                for err in &report.errors {
                    eprintln!("  - {err}");
                }
                std::process::exit(1);
            }
        }

        Commands::Convert {
            input,
            output,
            format,
            level,
            in_password,
            out_password,
        } => {
            let fmt = match format {
                Some(ref f) => ArchiveFormat::parse(f)?,
                None => ArchiveFormat::detect(&output)?,
            };
            let opts = CompressOptions {
                format: fmt,
                level: CompressionLevel::parse(&level)?,
                password: out_password,
                ..Default::default()
            };
            let report = convert_archive(&input, &output, in_password.as_deref(), &opts)?;
            println!("{}", summarize_compress(&report));
        }

        Commands::Repair {
            input,
            output,
            password,
        } => {
            let report = repair_archive(&input, &output, password.as_deref())?;
            println!(
                "Repaired -> {} ({} salvaged, {} failed)",
                report.repaired_archive, report.entries_salvaged, report.entries_failed
            );
            for d in &report.details {
                println!("  * {d}");
            }
        }

        Commands::Delete { archive, entries } => {
            let removed = zip_delete_entries(&archive, &entries)?;
            println!("Removed {removed} entry(s) from {}", archive.display());
        }

        Commands::Split {
            input,
            size,
            output_dir,
        } => {
            let part_size = parse_byte_size(&size)?;
            let manifest = split_file(&input, part_size, output_dir.as_deref())?;
            println!(
                "Split {} into {} parts ({} total, SHA-256: {})",
                manifest.original_name,
                manifest.part_count,
                format_bytes(manifest.total_size),
                manifest.sha256
            );
        }

        Commands::Merge { part, output } => {
            let (out_path, total, verified) = merge_volumes(&part, output.as_deref())?;
            println!(
                "Merged -> {} ({}){}",
                out_path.display(),
                format_bytes(total),
                if verified {
                    " [SHA-256 verified]"
                } else {
                    ""
                }
            );
        }

        Commands::Hash {
            files,
            verify,
            json,
        } => {
            let results = compute_batch_hashes(&files);
            let mut parsed = Vec::new();
            let mut mismatch = false;
            for r in results {
                let h = r?;
                if let Some(ref expected) = verify {
                    let e = expected.trim().to_lowercase();
                    let ok = h.crc32 == e || h.md5 == e || h.sha256 == e || h.blake3 == e;
                    if !ok {
                        mismatch = true;
                    }
                }
                parsed.push(h);
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&parsed)?);
            } else {
                for h in &parsed {
                    println!(
                        "File: {} ({})",
                        h.path.as_deref().unwrap_or("<mem>"),
                        format_bytes(h.size)
                    );
                    println!("  CRC32  : {}", h.crc32);
                    println!("  MD5    : {}", h.md5);
                    println!("  SHA-256: {}", h.sha256);
                    println!("  BLAKE3 : {}", h.blake3);
                }
                if verify.is_some() {
                    if mismatch {
                        eprintln!("VERIFY: MISMATCH!");
                        std::process::exit(1);
                    } else {
                        println!("VERIFY: MATCH OK");
                    }
                }
            }
        }

        Commands::Bench {
            size_mb,
            file,
            json,
        } => {
            let custom_data = match file {
                Some(ref p) => Some(std::fs::read(p)?),
                None => None,
            };
            let report = run_benchmark(custom_data.as_deref(), size_mb)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Benchmark: {} | Input: {} | CPU Threads: {}",
                    report.dataset_name,
                    format_bytes(report.input_bytes as u64),
                    report.cpu_threads
                );
                println!("{:-<90}", "");
                println!(
                    "{:<18} {:<10} {:<12} {:<8} {:<12} {:<12}",
                    "Algorithm", "Level", "Output", "Ratio", "Compress", "Decompress"
                );
                println!("{:-<90}", "");
                for r in &report.results {
                    println!(
                        "{:<18} {:<10} {:<12} {:>6.2}% {:>8.1} MB/s {:>8.1} MB/s",
                        r.algorithm,
                        r.level,
                        format_bytes(r.output_bytes as u64),
                        r.ratio_percent,
                        r.compress_mb_s,
                        r.decompress_mb_s
                    );
                }
            }
        }

        Commands::Formats => {
            println!(
                "{:<14} {:<24} {:<10} {:<10} {}",
                "Format", "Description", "MultiFile", "Encrypt", "Comment"
            );
            println!("{:-<76}", "");
            for f in ArchiveFormat::all_info() {
                println!(
                    "{:<14} {:<24} {:<10} {:<10} {}",
                    f.extension,
                    f.name,
                    if !f.single_file_only { "Yes" } else { "Single" },
                    if f.supports_encryption { "AES-256" } else { "-" },
                    if f.supports_comment { "Yes" } else { "-" },
                );
            }
        }

        Commands::Ui { host, port } => {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(hyperzip_server::run_server(&host, port))?;
        }
    }

    Ok(())
}
