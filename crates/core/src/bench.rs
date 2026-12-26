use crate::error::Result;
use crate::format::CompressionLevel;
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use std::time::Instant;

/// Single algorithm benchmark row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkRow {
    pub algorithm: String,
    pub level: String,
    pub input_bytes: usize,
    pub output_bytes: usize,
    pub ratio_percent: f64,
    pub compress_ms: f64,
    pub decompress_ms: f64,
    pub compress_mb_s: f64,
    pub decompress_mb_s: f64,
}

/// Complete multi-algorithm benchmark report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkReport {
    pub dataset_name: String,
    pub input_bytes: usize,
    pub cpu_threads: usize,
    pub results: Vec<BenchmarkRow>,
}

/// Generate a realistic mixed corpus (source code, JSON, prose, logs, binary-ish bytes) for repeatable benchmarks.
pub fn generate_benchmark_corpus(size_bytes: usize) -> Vec<u8> {
    const SAMPLE: &[u8] = br#"// HyperZip benchmark corpus - realistic structured text, code, and JSON
pub fn process_record(id: u64, payload: &str) -> Result<usize, &'static str> {
    if payload.is_empty() { return Err("empty payload"); }
    let checksum = payload.bytes().fold(id, |acc, b| acc.wrapping_mul(16777619) ^ b as u64);
    Ok((checksum & 0xffff) as usize)
}
{"timestamp":"2026-12-26T08:45:00Z","level":"INFO","service":"hyperzip-engine","threads":8,"ratio":31.42,"message":"Compression pipeline initialized successfully."}
2026-12-26 08:45:01.123 [INFO] Worker #2 finished chunk 0042 (1048576 -> 298120 bytes, 28.43%)
The quick brown fox jumps over the lazy dog. Repetition helps dictionary compressors achieve great ratios while modern ANS/FSE codecs maximize throughput.
"#;

    let mut out = Vec::with_capacity(size_bytes);
    let mut seq = 0u64;
    while out.len() < size_bytes {
        let remaining = size_bytes - out.len();
        if remaining >= SAMPLE.len() {
            out.extend_from_slice(SAMPLE);
            // Inject small pseudo-random variation per block so data isn't trivially constant
            if remaining > SAMPLE.len() + 16 {
                let tag = format!("SEQ={seq:08x}\n");
                out.extend_from_slice(tag.as_bytes());
                seq = seq.wrapping_add(1);
            }
        } else {
            out.extend_from_slice(&SAMPLE[..remaining]);
        }
    }
    out
}

fn measure_row<C, D>(
    algorithm: &str,
    level: &str,
    data: &[u8],
    compress_fn: C,
    decompress_fn: D,
) -> Result<BenchmarkRow>
where
    C: Fn(&[u8]) -> Result<Vec<u8>>,
    D: Fn(&[u8]) -> Result<Vec<u8>>,
{
    let t0 = Instant::now();
    let compressed = compress_fn(data)?;
    let c_secs = t0.elapsed().as_secs_f64().max(0.000_001);

    let t1 = Instant::now();
    let restored = decompress_fn(&compressed)?;
    let d_secs = t1.elapsed().as_secs_f64().max(0.000_001);

    debug_assert_eq!(restored.len(), data.len(), "{algorithm} round-trip length mismatch");

    let mb = data.len() as f64 / (1024.0 * 1024.0);
    Ok(BenchmarkRow {
        algorithm: algorithm.into(),
        level: level.into(),
        input_bytes: data.len(),
        output_bytes: compressed.len(),
        ratio_percent: (compressed.len() as f64 / data.len().max(1) as f64) * 100.0,
        compress_ms: c_secs * 1000.0,
        decompress_ms: d_secs * 1000.0,
        compress_mb_s: mb / c_secs,
        decompress_mb_s: mb / d_secs,
    })
}

/// Run a live benchmark comparing Store, LZ4, Zstd, Gzip (Deflate/zlib-rs), Bzip2, Brotli, and XZ (LZMA2).
pub fn run_benchmark(input_data: Option<&[u8]>, size_mb: usize) -> Result<BenchmarkReport> {
    let owned;
    let (data, dataset_name) = match input_data {
        Some(d) => (d, "Custom File".to_string()),
        None => {
            let clamped = size_mb.clamp(1, 64);
            owned = generate_benchmark_corpus(clamped * 1024 * 1024);
            (owned.as_slice(), format!("Synthetic Mixed Corpus ({clamped} MiB)"))
        }
    };

    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let mut results = Vec::new();

    // 1. LZ4 (ultra-fast pure Rust)
    results.push(measure_row(
        "LZ4",
        "frame",
        data,
        |src| {
            let mut enc = lz4_flex::frame::FrameEncoder::new(Vec::new());
            enc.write_all(src)?;
            enc.finish().map_err(|e| crate::error::HyperZipError::Codec(e.to_string()))
        },
        |src| {
            let mut dec = lz4_flex::frame::FrameDecoder::new(Cursor::new(src));
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 2. Zstd Fast (level 1)
    results.push(measure_row(
        "Zstd (Fast)",
        "level 1",
        data,
        |src| {
            let mut enc = zstd::stream::write::Encoder::new(Vec::new(), 1)?;
            let _ = enc.multithread(cpu_threads as u32);
            enc.write_all(src)?;
            Ok(enc.finish()?)
        },
        |src| {
            let mut dec = zstd::stream::read::Decoder::new(Cursor::new(src))?;
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 3. Zstd Balanced (level 6)
    results.push(measure_row(
        "Zstd (Balanced)",
        "level 6",
        data,
        |src| {
            let mut enc = zstd::stream::write::Encoder::new(Vec::new(), 6)?;
            let _ = enc.multithread(cpu_threads as u32);
            enc.write_all(src)?;
            Ok(enc.finish()?)
        },
        |src| {
            let mut dec = zstd::stream::read::Decoder::new(Cursor::new(src))?;
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 4. Gzip / Deflate (zlib-rs SIMD)
    results.push(measure_row(
        "Gzip (zlib-rs)",
        "level 6",
        data,
        |src| {
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), CompressionLevel::Normal.to_flate2());
            enc.write_all(src)?;
            Ok(enc.finish()?)
        },
        |src| {
            let mut dec = flate2::read::GzDecoder::new(Cursor::new(src));
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 5. Brotli (level 5)
    results.push(measure_row(
        "Brotli",
        "quality 5",
        data,
        |src| {
            let mut out = Vec::new();
            {
                let mut enc = brotli::CompressorWriter::new(&mut out, 64 * 1024, 5, 22);
                enc.write_all(src)?;
            }
            Ok(out)
        },
        |src| {
            let mut dec = brotli::Decompressor::new(Cursor::new(src), 64 * 1024);
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 6. Bzip2 (pure Rust libbz2-rs-sys)
    results.push(measure_row(
        "Bzip2",
        "level 6",
        data,
        |src| {
            let mut enc = bzip2::write::BzEncoder::new(Vec::new(), CompressionLevel::Normal.to_bzip2());
            enc.write_all(src)?;
            Ok(enc.finish()?)
        },
        |src| {
            let mut dec = bzip2::read::BzDecoder::new(Cursor::new(src));
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    // 7. XZ / LZMA2 (pure Rust lzma-rust2, preset 3 for brisk interactive bench)
    results.push(measure_row(
        "XZ (LZMA2)",
        "preset 3",
        data,
        |src| {
            let opts = lzma_rust2::XzOptions::with_preset(3);
            let mut enc = lzma_rust2::XzWriter::new(Vec::new(), opts)?;
            enc.write_all(src)?;
            Ok(enc.finish()?)
        },
        |src| {
            let mut dec = lzma_rust2::XzReader::new(Cursor::new(src), false);
            let mut out = Vec::with_capacity(data.len());
            dec.read_to_end(&mut out)?;
            Ok(out)
        },
    )?);

    Ok(BenchmarkReport {
        dataset_name,
        input_bytes: data.len(),
        cpu_threads,
        results,
    })
}
