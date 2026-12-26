use crate::error::{HyperZipError, Result};
use crate::format::{ArchiveFormat, CompressionLevel, ZipMethod};
use crate::hash::format_bytes;
use crate::volume::{split_file, VolumeManifest};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipWriter};

/// Options controlling archive creation and compression.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressOptions {
    pub format: ArchiveFormat,
    #[serde(default)]
    pub level: CompressionLevel,
    /// Optional inner codec for `.zip` archives.
    #[serde(default)]
    pub zip_method: ZipMethod,
    /// Optional password for AES-256 encryption (supported on ZIP & 7Z).
    #[serde(default)]
    pub password: Option<String>,
    /// Encrypt archive headers/filenames when supported (7Z).
    #[serde(default = "default_true")]
    pub encrypt_headers: bool,
    /// Optional archive comment (supported on ZIP).
    #[serde(default)]
    pub comment: Option<String>,
    /// Exclude glob patterns (e.g. `node_modules`, `*.tmp`, `.git`).
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    /// Number of worker threads (0 = auto-detect CPU cores).
    #[serde(default)]
    pub threads: usize,
    /// Split resulting archive into multi-volume parts of this size (bytes).
    #[serde(default)]
    pub split_size: Option<u64>,
}

fn default_true() -> bool {
    true
}

impl Default for CompressOptions {
    fn default() -> Self {
        Self {
            format: ArchiveFormat::Zip,
            level: CompressionLevel::Normal,
            zip_method: ZipMethod::Deflate,
            password: None,
            encrypt_headers: true,
            comment: None,
            exclude_patterns: Vec::new(),
            threads: 0,
            split_size: None,
        }
    }
}

/// Summary returned after compressing files/directories.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressReport {
    pub output_path: String,
    pub format: ArchiveFormat,
    pub files_count: usize,
    pub dirs_count: usize,
    pub original_bytes: u64,
    pub compressed_bytes: u64,
    pub ratio_percent: f64,
    pub elapsed_ms: u128,
    pub speed_mb_s: f64,
    pub encrypted: bool,
    pub volumes: Option<VolumeManifest>,
}

#[derive(Debug, Clone)]
struct CollectedItem {
    disk_path: PathBuf,
    archive_path: String,
    is_dir: bool,
    size: u64,
}

fn build_exclude_set(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pat in patterns {
        let p = pat.trim();
        if p.is_empty() {
            continue;
        }
        builder.add(Glob::new(p)?);
        // Also match nested occurrences if user wrote simple name like `node_modules` or `*.tmp`
        if !p.contains('/') {
            builder.add(Glob::new(&format!("**/{p}"))?);
            builder.add(Glob::new(&format!("**/{p}/**"))?);
        }
    }
    Ok(builder.build()?)
}

fn collect_inputs(inputs: &[PathBuf], excludes: &GlobSet) -> Result<(Vec<CollectedItem>, usize, usize, u64)> {
    if inputs.is_empty() {
        return Err(HyperZipError::InvalidArgument(
            "No input files or directories specified".into(),
        ));
    }

    let mut items = Vec::new();
    let mut files_count = 0usize;
    let mut dirs_count = 0usize;
    let mut total_bytes = 0u64;

    for input in inputs {
        if !input.exists() {
            return Err(HyperZipError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Input path not found: {}", input.display()),
            )));
        }

        let root_name = input
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "archive".to_string());

        if input.is_file() {
            let meta = fs::metadata(input)?;
            if excludes.is_match(&root_name) {
                continue;
            }
            files_count += 1;
            total_bytes += meta.len();
            items.push(CollectedItem {
                disk_path: input.clone(),
                archive_path: root_name,
                is_dir: false,
                size: meta.len(),
            });
        } else if input.is_dir() {
            let walker = WalkDir::new(input)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    let rel = entry.path().strip_prefix(input).unwrap_or(entry.path());
                    let rel_str = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    rel_str.is_empty() || !excludes.is_match(&rel_str)
                });
            for entry in walker {
                let entry = entry?;
                let path = entry.path();
                let rel = path.strip_prefix(input).unwrap_or(path);
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");

                if !rel_str.is_empty() && excludes.is_match(&rel_str) {
                    continue;
                }
                let archive_path = if rel_str.is_empty() {
                    format!("{root_name}/")
                } else if path.is_dir() {
                    format!("{root_name}/{rel_str}/")
                } else {
                    format!("{root_name}/{rel_str}")
                };

                if path.is_dir() {
                    dirs_count += 1;
                    items.push(CollectedItem {
                        disk_path: path.to_path_buf(),
                        archive_path,
                        is_dir: true,
                        size: 0,
                    });
                } else if path.is_file() {
                    let meta = fs::metadata(path)?;
                    files_count += 1;
                    total_bytes += meta.len();
                    items.push(CollectedItem {
                        disk_path: path.to_path_buf(),
                        archive_path,
                        is_dir: false,
                        size: meta.len(),
                    });
                }
            }
        }
    }

    if items.is_empty() {
        return Err(HyperZipError::InvalidArgument(
            "No files remain after applying exclude patterns".into(),
        ));
    }

    Ok((items, files_count, dirs_count, total_bytes))
}

fn resolved_threads(requested: usize) -> u32 {
    if requested > 0 {
        requested as u32
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(2)
    }
}

/// Compress one or more input files/directories into `output`.
pub fn compress(inputs: &[PathBuf], output: &Path, options: &CompressOptions) -> Result<CompressReport> {
    let start = Instant::now();
    let excludes = build_exclude_set(&options.exclude_patterns)?;

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let password = options
        .password
        .as_deref()
        .filter(|p| !p.is_empty());

    if password.is_some() && !options.format.supports_encryption() {
        return Err(HyperZipError::InvalidArgument(format!(
            "Format {} does not support encryption; use ZIP or 7Z for AES-256 encryption",
            options.format.display_name()
        )));
    }

    let (items, files_count, dirs_count, original_bytes) = if options.format.is_single_file_codec() {
        if inputs.len() != 1 || !inputs[0].is_file() {
            return Err(HyperZipError::InvalidArgument(format!(
                "Single-file format {} expects exactly one file input (use tar.{} for directories)",
                options.format.display_name(),
                options.format.extension()
            )));
        }
        let meta = fs::metadata(&inputs[0])?;
        let name = inputs[0]
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        (
            vec![CollectedItem {
                disk_path: inputs[0].clone(),
                archive_path: name,
                is_dir: false,
                size: meta.len(),
            }],
            1,
            0,
            meta.len(),
        )
    } else {
        collect_inputs(inputs, &excludes)?
    };

    match options.format {
        ArchiveFormat::Zip => write_zip(&items, output, options, password)?,
        ArchiveFormat::SevenZ => write_7z(&items, output, options, password)?,
        ArchiveFormat::Rar => write_rar(&items, output, options, password)?,
        ArchiveFormat::Tar => write_tar_raw(&items, File::create(output)?)?,
        ArchiveFormat::TarGz => {
            let enc = flate2::write::GzEncoder::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                options.level.to_flate2(),
            );
            let inner = write_tar_finish(enc, &items)?;
            inner.finish()?;
        }
        ArchiveFormat::TarBz2 => {
            let enc = bzip2::write::BzEncoder::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                options.level.to_bzip2(),
            );
            let inner = write_tar_finish(enc, &items)?;
            inner.finish()?;
        }
        ArchiveFormat::TarXz => {
            let mut xz_opts = lzma_rust2::XzOptions::with_preset(options.level.to_xz());
            xz_opts.set_check_sum_type(lzma_rust2::CheckType::Crc64);
            let enc = lzma_rust2::XzWriter::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                xz_opts,
            )?;
            let inner = write_tar_finish(enc, &items)?;
            inner.finish()?;
        }
        ArchiveFormat::TarZst => {
            let mut enc = zstd::stream::write::Encoder::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                options.level.to_zstd(),
            )?;
            let threads = resolved_threads(options.threads);
            let _ = enc.multithread(threads);
            let inner = write_tar_finish(enc, &items)?;
            inner.finish()?;
        }
        ArchiveFormat::TarLz4 => {
            let enc = lz4_flex::frame::FrameEncoder::new(BufWriter::with_capacity(
                256 * 1024,
                File::create(output)?,
            ));
            let inner = write_tar_finish(enc, &items)?;
            inner.finish().map_err(|e| HyperZipError::Codec(e.to_string()))?;
        }
        ArchiveFormat::TarBr => {
            let q = options.level.to_brotli();
            let enc = brotli::CompressorWriter::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                64 * 1024,
                q,
                22,
            );
            let mut inner = write_tar_finish(enc, &items)?;
            inner.flush()?;
        }
        ArchiveFormat::TarLz => {
            let opts = lzma_rust2::LzipOptions::with_preset(options.level.to_xz());
            let enc = lzma_rust2::LzipWriter::new(
                BufWriter::with_capacity(256 * 1024, File::create(output)?),
                opts,
            );
            let inner = write_tar_finish(enc, &items)?;
            inner.finish()?;
        }
        ArchiveFormat::Gz
        | ArchiveFormat::Bz2
        | ArchiveFormat::Xz
        | ArchiveFormat::Zst
        | ArchiveFormat::Lz4
        | ArchiveFormat::Br
        | ArchiveFormat::Lz => {
            compress_single_file(&inputs[0], output, options)?;
        }
    }

    let compressed_bytes = fs::metadata(output)?.len();
    let elapsed_ms = start.elapsed().as_millis();
    let elapsed_s = start.elapsed().as_secs_f64().max(0.000_001);
    let ratio_percent = if original_bytes > 0 {
        (compressed_bytes as f64 / original_bytes as f64) * 100.0
    } else {
        100.0
    };
    let speed_mb_s = (original_bytes as f64 / (1024.0 * 1024.0)) / elapsed_s;

    let volumes = if let Some(part_size) = options.split_size {
        if part_size > 0 && compressed_bytes > part_size {
            let manifest = split_file(output, part_size, output.parent())?;
            Some(manifest)
        } else {
            None
        }
    } else {
        None
    };

    Ok(CompressReport {
        output_path: output.display().to_string(),
        format: options.format,
        files_count,
        dirs_count,
        original_bytes,
        compressed_bytes,
        ratio_percent,
        elapsed_ms,
        speed_mb_s,
        encrypted: password.is_some(),
        volumes,
    })
}

fn write_zip(
    items: &[CollectedItem],
    output: &Path,
    options: &CompressOptions,
    password: Option<&str>,
) -> Result<()> {
    let file = File::create(output)?;
    let writer = BufWriter::with_capacity(256 * 1024, file);
    let mut zip = ZipWriter::new(writer);

    if let Some(comment) = options.comment.as_deref() {
        zip.set_comment(comment)?;
    }

    let method = match options.level {
        CompressionLevel::Store => CompressionMethod::Stored,
        _ => match options.zip_method {
            ZipMethod::Store => CompressionMethod::Stored,
            ZipMethod::Deflate => CompressionMethod::Deflated,
            ZipMethod::Bzip2 => CompressionMethod::Bzip2,
            ZipMethod::Zstd => CompressionMethod::Zstd,
            ZipMethod::Lzma => CompressionMethod::Lzma,
        },
    };

    let mut base_opts = SimpleFileOptions::default().compression_method(method);
    if method != CompressionMethod::Stored {
        base_opts = base_opts.compression_level(Some(options.level.to_zip_level()));
    }
    if let Some(pw) = password {
        base_opts = base_opts.with_aes_encryption(AesMode::Aes256, pw);
    }

    for item in items {
        let mut opts = base_opts.clone();
        if item.size > 4 * 1024 * 1024 * 1024 {
            opts = opts.large_file(true);
        }

        if item.is_dir {
            let mut dir_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            if let Some(pw) = password {
                dir_opts = dir_opts.with_aes_encryption(AesMode::Aes256, pw);
            }
            zip.add_directory(&item.archive_path, dir_opts)?;
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = fs::metadata(&item.disk_path) {
                    opts = opts.unix_permissions(meta.permissions().mode());
                }
            }
            zip.start_file(&item.archive_path, opts)?;
            let mut src = BufReader::with_capacity(256 * 1024, File::open(&item.disk_path)?);
            io::copy(&mut src, &mut zip)?;
        }
    }

    let mut buf_writer = zip.finish()?;
    buf_writer.flush()?;
    Ok(())
}

fn write_7z(
    items: &[CollectedItem],
    output: &Path,
    options: &CompressOptions,
    password: Option<&str>,
) -> Result<()> {
    let mut writer = sevenz_rust2::ArchiveWriter::create(output)?;

    let mut methods = Vec::new();
    if let Some(pw) = password {
        let pwd = sevenz_rust2::Password::from(pw);
        methods.push(sevenz_rust2::encoder_options::AesEncoderOptions::new(pwd).into());
        writer.set_encrypt_header(options.encrypt_headers);
    }

    let compression_method = match options.level {
        CompressionLevel::Store => sevenz_rust2::EncoderMethod::COPY.into(),
        _ => {
            let dict_size = match options.level {
                CompressionLevel::Store => 0,
                CompressionLevel::Fastest => 1 << 18, // 256 KiB
                CompressionLevel::Fast => 1 << 20,    // 1 MiB
                CompressionLevel::Normal => 1 << 23,  // 8 MiB
                CompressionLevel::Maximum => 1 << 24, // 16 MiB
                CompressionLevel::Ultra => 1 << 25,   // 32 MiB
            };
            let mut lzma2_opts = sevenz_rust2::encoder_options::Lzma2Options::from_level(
                options.level.to_xz(),
            );
            if dict_size > 0 {
                lzma2_opts.set_dictionary_size(dict_size);
            }
            lzma2_opts.into()
        }
    };
    methods.push(compression_method);
    writer.set_content_methods(methods);

    for item in items {
        let entry = sevenz_rust2::ArchiveEntry::from_path(&item.disk_path, item.archive_path.clone());
        if item.is_dir {
            writer.push_archive_entry::<File>(entry, None)?;
        } else {
            let file = File::open(&item.disk_path)?;
            writer.push_archive_entry(entry, Some(file))?;
        }
    }

    writer.finish()?;
    Ok(())
}

fn write_rar(
    items: &[CollectedItem],
    output: &Path,
    options: &CompressOptions,
    password: Option<&str>,
) -> Result<()> {
    let mut writer_opts = rar_rs::WriterOptions::default();
    if let Some(pw) = password {
        writer_opts = writer_opts
            .password(pw)
            .encrypt_headers(options.encrypt_headers);
    }
    let rar_level = match options.level {
        CompressionLevel::Store => rar_rs::CompressionLevel::STORE,
        CompressionLevel::Fastest => rar_rs::CompressionLevel::FASTEST,
        CompressionLevel::Fast => rar_rs::CompressionLevel::FAST,
        CompressionLevel::Normal => rar_rs::CompressionLevel::NORMAL,
        CompressionLevel::Maximum => rar_rs::CompressionLevel::GOOD,
        CompressionLevel::Ultra => rar_rs::CompressionLevel::BEST,
    };
    let entry_opts = rar_rs::EntryWriteOptions::new().compression_level(rar_level);

    let mut writer = rar_rs::ArchiveWriter::create_with(output, writer_opts)?;
    for item in items {
        if item.is_dir {
            continue;
        }
        writer.add_path_as_with(&item.disk_path, &item.archive_path, entry_opts.clone())?;
    }
    writer.finish()?;
    Ok(())
}

fn write_tar_raw<W: Write>(items: &[CollectedItem], writer: W) -> Result<()> {
    let bw = write_tar_finish(BufWriter::with_capacity(256 * 1024, writer), items)?;
    bw.into_inner().map_err(|e| e.into_error())?.flush()?;
    Ok(())
}

fn write_tar_finish<W: Write>(writer: W, items: &[CollectedItem]) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    builder.follow_symlinks(false);

    for item in items {
        if item.is_dir {
            let dir_name = item.archive_path.trim_end_matches('/');
            if !dir_name.is_empty() {
                builder.append_dir(dir_name, &item.disk_path)?;
            }
        } else {
            builder.append_path_with_name(&item.disk_path, &item.archive_path)?;
        }
    }

    let inner = builder.into_inner()?;
    Ok(inner)
}

fn compress_single_file(input: &Path, output: &Path, options: &CompressOptions) -> Result<()> {
    let mut src = BufReader::with_capacity(256 * 1024, File::open(input)?);
    let dst = BufWriter::with_capacity(256 * 1024, File::create(output)?);

    match options.format {
        ArchiveFormat::Gz => {
            let mut enc = flate2::write::GzEncoder::new(dst, options.level.to_flate2());
            io::copy(&mut src, &mut enc)?;
            enc.finish()?;
        }
        ArchiveFormat::Bz2 => {
            let mut enc = bzip2::write::BzEncoder::new(dst, options.level.to_bzip2());
            io::copy(&mut src, &mut enc)?;
            enc.finish()?;
        }
        ArchiveFormat::Xz => {
            let mut xz_opts = lzma_rust2::XzOptions::with_preset(options.level.to_xz());
            xz_opts.set_check_sum_type(lzma_rust2::CheckType::Crc64);
            let mut enc = lzma_rust2::XzWriter::new(dst, xz_opts)?;
            io::copy(&mut src, &mut enc)?;
            enc.finish()?;
        }
        ArchiveFormat::Zst => {
            let mut enc = zstd::stream::write::Encoder::new(dst, options.level.to_zstd())?;
            let _ = enc.multithread(resolved_threads(options.threads));
            io::copy(&mut src, &mut enc)?;
            enc.finish()?;
        }
        ArchiveFormat::Lz4 => {
            let mut enc = lz4_flex::frame::FrameEncoder::new(dst);
            io::copy(&mut src, &mut enc)?;
            enc.finish().map_err(|e| HyperZipError::Codec(e.to_string()))?;
        }
        ArchiveFormat::Br => {
            let mut enc = brotli::CompressorWriter::new(dst, 64 * 1024, options.level.to_brotli(), 22);
            io::copy(&mut src, &mut enc)?;
            enc.flush()?;
        }
        ArchiveFormat::Lz => {
            let opts = lzma_rust2::LzipOptions::with_preset(options.level.to_xz());
            let mut enc = lzma_rust2::LzipWriter::new(dst, opts);
            io::copy(&mut src, &mut enc)?;
            enc.finish()?;
        }
        _ => {
            return Err(HyperZipError::InvalidArgument(format!(
                "Not a single-file codec: {}",
                options.format.display_name()
            )));
        }
    }

    Ok(())
}

/// Utility helper for printing a concise summary.
pub fn summarize_compress(report: &CompressReport) -> String {
    format!(
        "Created {} ({}, {} files, {} -> {}, {:.1}%, {:.2} MB/s, {} ms)",
        report.output_path,
        report.format.display_name(),
        report.files_count,
        format_bytes(report.original_bytes),
        format_bytes(report.compressed_bytes),
        report.ratio_percent,
        report.speed_mb_s,
        report.elapsed_ms
    )
}
