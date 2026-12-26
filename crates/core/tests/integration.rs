use hyperzip_core::*;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn create_sample_tree(base: &Path) -> (PathBuf, Vec<PathBuf>) {
    let dir = base.join("sample_project");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("node_modules")).unwrap();

    let readme = dir.join("README.md");
    let main_rs = dir.join("src/main.rs");
    let data_bin = dir.join("data.bin");
    let tmp_file = dir.join("cache.tmp");
    let nm_file = dir.join("node_modules/pkg.js");

    fs::write(&readme, "# HyperZip Test\n你好世界！Hello, World!\n".repeat(20)).unwrap();
    fs::write(&main_rs, "fn main() { println!(\"HyperZip!\"); }\n".repeat(10)).unwrap();
    let bin_content: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
    fs::write(&data_bin, &bin_content).unwrap();
    fs::write(&tmp_file, "temporary garbage").unwrap();
    fs::write(&nm_file, "module.exports = {};").unwrap();

    (dir, vec![readme, main_rs, data_bin])
}

#[test]
fn test_all_container_formats_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let (sample_dir, _) = create_sample_tree(tmp.path());

    let formats = [
        ArchiveFormat::Zip,
        ArchiveFormat::SevenZ,
        ArchiveFormat::Tar,
        ArchiveFormat::TarGz,
        ArchiveFormat::TarBz2,
        ArchiveFormat::TarXz,
        ArchiveFormat::TarZst,
        ArchiveFormat::TarLz4,
        ArchiveFormat::TarBr,
        ArchiveFormat::TarLz,
    ];

    let orig_readme = fs::read(sample_dir.join("README.md")).unwrap();
    let orig_bin = fs::read(sample_dir.join("data.bin")).unwrap();

    for fmt in formats {
        let archive_path = tmp.path().join(format!("test_out.{}", fmt.extension()));
        let opts = CompressOptions {
            format: fmt,
            level: CompressionLevel::Fast,
            exclude_patterns: vec!["*.tmp".into(), "node_modules".into()],
            ..Default::default()
        };
        let report = compress(&[sample_dir.clone()], &archive_path, &opts)
            .unwrap_or_else(|e| panic!("compress failed for {fmt:?}: {e}"));
        assert!(archive_path.exists(), "missing output for {fmt:?}");
        assert!(report.files_count >= 3);

        // Inspect / List
        let listing = list_archive(&archive_path, None)
            .unwrap_or_else(|e| panic!("list failed for {fmt:?}: {e}"));
        assert!(listing.file_count >= 3);
        assert!(
            !listing.entries.iter().any(|e| e.path.ends_with("cache.tmp")),
            "exclude failed for *.tmp in {fmt:?}"
        );
        assert!(
            !listing.entries.iter().any(|e| e.path.contains("node_modules")),
            "exclude failed for node_modules in {fmt:?}"
        );

        // Integrity Test
        let test_rep = test_archive(&archive_path, None)
            .unwrap_or_else(|e| panic!("test failed for {fmt:?}: {e}"));
        assert!(test_rep.ok, "integrity failed for {fmt:?}: {:?}", test_rep.errors);

        // Preview in memory
        let preview = preview_entry(&archive_path, "sample_project/README.md", None, 4096)
            .unwrap_or_else(|e| panic!("preview failed for {fmt:?}: {e}"));
        assert_eq!(preview.kind, "text");
        assert!(preview.text_content.unwrap().contains("HyperZip Test"));

        // Extract
        let out_dir = tmp.path().join(format!("ext_{}", fmt.extension().replace('.', "_")));
        let ext_rep = extract(
            &archive_path,
            &out_dir,
            &ExtractOptions::default(),
            &SecurityPolicy::default(),
        )
        .unwrap_or_else(|e| panic!("extract failed for {fmt:?}: {e}"));
        assert!(!ext_rep.smart_folder_created, "single root dir should not trigger extra folder");

        let restored_readme = fs::read(out_dir.join("sample_project/README.md")).unwrap();
        let restored_bin = fs::read(out_dir.join("sample_project/data.bin")).unwrap();
        assert_eq!(restored_readme, orig_readme, "README mismatch for {fmt:?}");
        assert_eq!(restored_bin, orig_bin, "data.bin mismatch for {fmt:?}");
    }
}

#[test]
fn test_single_file_codecs_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let input = tmp.path().join("payload.txt");
    let data = b"HyperZip single-file codec test payload! ".repeat(500);
    fs::write(&input, &data).unwrap();

    for fmt in [
        ArchiveFormat::Gz,
        ArchiveFormat::Bz2,
        ArchiveFormat::Xz,
        ArchiveFormat::Zst,
        ArchiveFormat::Lz4,
        ArchiveFormat::Br,
        ArchiveFormat::Lz,
    ] {
        let out_file = tmp.path().join(format!("payload.txt.{}", fmt.extension()));
        compress(
            &[input.clone()],
            &out_file,
            &CompressOptions {
                format: fmt,
                level: CompressionLevel::Fast,
                ..Default::default()
            },
        )
        .unwrap();

        let ext_dir = tmp.path().join(format!("s_ext_{}", fmt.extension()));
        extract(
            &out_file,
            &ext_dir,
            &ExtractOptions::default(),
            &SecurityPolicy::default(),
        )
        .unwrap();
        let restored = fs::read(ext_dir.join("payload.txt")).unwrap();
        assert_eq!(restored, data, "single codec mismatch for {fmt:?}");
    }
}

#[test]
fn test_zip_aes256_encryption_comment_and_password_book() {
    let tmp = TempDir::new().unwrap();
    let (sample_dir, _) = create_sample_tree(tmp.path());
    let zip_path = tmp.path().join("secret.zip");

    compress(
        &[sample_dir.join("README.md"), sample_dir.join("src/main.rs")],
        &zip_path,
        &CompressOptions {
            format: ArchiveFormat::Zip,
            zip_method: ZipMethod::Zstd,
            level: CompressionLevel::Normal,
            password: Some("S3cr3t!Pass".into()),
            comment: Some("Top Secret Bundle".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let listing = list_archive(&zip_path, None).unwrap();
    assert!(listing.encrypted);
    assert_eq!(listing.comment.as_deref(), Some("Top Secret Bundle"));

    // No password should fail
    let ext_fail = extract(
        &zip_path,
        &tmp.path().join("fail_ext"),
        &ExtractOptions::default(),
        &SecurityPolicy::default(),
    );
    assert!(ext_fail.is_err());

    // Password book auto-try should succeed and create smart folder (2 root files!)
    let ext_ok_dir = tmp.path().join("ok_ext");
    let rep = extract(
        &zip_path,
        &ext_ok_dir,
        &ExtractOptions {
            password_candidates: vec!["wrong1".into(), "123456".into(), "S3cr3t!Pass".into()],
            ..Default::default()
        },
        &SecurityPolicy::default(),
    )
    .unwrap();
    assert!(rep.used_password);
    assert!(rep.smart_folder_created);
    assert!(ext_ok_dir.join("secret/README.md").exists());
}

#[test]
fn test_7z_aes256_encrypted_headers() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("note.txt");
    fs::write(&file, "Confidential 7z content 12345!").unwrap();
    let sz_path = tmp.path().join("vault.7z");

    compress(
        &[file],
        &sz_path,
        &CompressOptions {
            format: ArchiveFormat::SevenZ,
            level: CompressionLevel::Fast,
            password: Some("VaultKey#2026".into()),
            encrypt_headers: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert!(list_archive(&sz_path, None).is_err());
    let listing = list_archive(&sz_path, Some("VaultKey#2026")).unwrap();
    assert_eq!(listing.file_count, 1);

    let out_dir = tmp.path().join("vault_out");
    extract(
        &sz_path,
        &out_dir,
        &ExtractOptions {
            password: Some("VaultKey#2026".into()),
            ..Default::default()
        },
        &SecurityPolicy::default(),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(out_dir.join("note.txt")).unwrap(),
        "Confidential 7z content 12345!"
    );
}

#[test]
fn test_multi_volume_split_merge_and_extract() {
    let tmp = TempDir::new().unwrap();
    let src = tmp.path().join("big.txt");
    fs::write(&src, "0123456789ABCDEF".repeat(8192)).unwrap(); // 128 KiB
    let zip_path = tmp.path().join("bundle.zip");

    let rep = compress(
        &[src.clone()],
        &zip_path,
        &CompressOptions {
            format: ArchiveFormat::Zip,
            level: CompressionLevel::Store,
            split_size: Some(40 * 1024),
            ..Default::default()
        },
    )
    .unwrap();

    let vol = rep.volumes.expect("expected split volumes");
    assert!(vol.part_count >= 3);

    let part1 = tmp.path().join("bundle.zip.part001");
    let merged = tmp.path().join("merged.zip");
    let (_, _, verified) = merge_volumes(&part1, Some(&merged)).unwrap();
    assert!(verified, "manifest SHA-256 should be verified");

    // Extract directly from .part001
    let ext_dir = tmp.path().join("vol_ext");
    extract(
        &part1,
        &ext_dir,
        &ExtractOptions::default(),
        &SecurityPolicy::default(),
    )
    .unwrap();
    assert_eq!(fs::read(ext_dir.join("big.txt")).unwrap(), fs::read(src).unwrap());
}

#[test]
fn test_zip_slip_blocked() {
    let policy = SecurityPolicy::default();
    let base = Path::new("/tmp/safe_dest");
    assert!(security::safe_join(base, "../../etc/passwd", &policy).is_err());
    assert!(security::safe_join(base, "/etc/shadow", &policy).is_err());
    assert!(security::safe_join(base, "sub/../../evil", &policy).is_err());
    assert_eq!(
        security::safe_join(base, "folder/ok.txt", &policy).unwrap(),
        PathBuf::from("/tmp/safe_dest/folder/ok.txt")
    );
}

#[test]
fn test_convert_delete_and_hash() {
    let tmp = TempDir::new().unwrap();
    let (sample_dir, _) = create_sample_tree(tmp.path());
    let z = tmp.path().join("a.zip");
    let tz = tmp.path().join("b.tar.zst");

    compress(&[sample_dir], &z, &CompressOptions::default()).unwrap();
    let removed = zip_delete_entries(&z, &["sample_project/cache.tmp".into()]).unwrap();
    assert_eq!(removed, 1);

    let conv = convert_archive(&z, &tz, None, &CompressOptions {
        format: ArchiveFormat::TarZst,
        ..Default::default()
    })
    .unwrap();
    assert!(conv.compressed_bytes > 0);
    assert!(test_archive(&tz, None).unwrap().ok);

    let hashes = compute_batch_hashes(&[z, tz]);
    assert_eq!(hashes.len(), 2);
    for h in hashes {
        let info = h.unwrap();
        assert_eq!(info.crc32.len(), 8);
        assert_eq!(info.md5.len(), 32);
        assert_eq!(info.sha256.len(), 64);
        assert_eq!(info.blake3.len(), 64);
    }
}

#[test]
fn test_benchmark_runs() {
    let report = run_benchmark(None, 1).unwrap();
    assert_eq!(report.results.len(), 7);
    for r in &report.results {
        assert!(r.output_bytes > 0);
        assert!(r.compress_mb_s > 0.0);
        assert!(r.decompress_mb_s > 0.0);
    }
}

#[test]
fn test_underscore_format_ids_and_archive_stem() {
    let cases = [
        ("zip", ArchiveFormat::Zip),
        ("seven_z", ArchiveFormat::SevenZ),
        ("tar_zst", ArchiveFormat::TarZst),
        ("tar_gz", ArchiveFormat::TarGz),
        ("tar_xz", ArchiveFormat::TarXz),
        ("tar_bz2", ArchiveFormat::TarBz2),
        ("tar_lz4", ArchiveFormat::TarLz4),
        ("tar_br", ArchiveFormat::TarBr),
        ("tar_lz", ArchiveFormat::TarLz),
    ];
    for (raw, expected) in cases {
        assert_eq!(ArchiveFormat::parse(raw).unwrap(), expected, "failed for {raw}");
    }

    assert_eq!(strip_archive_extension("backup.tar.zst"), "backup");
    assert_eq!(strip_archive_extension("docs.tar.gz"), "docs");
    assert_eq!(strip_archive_extension("archive.zip.part001"), "archive");
    assert_eq!(strip_archive_extension("data.7z"), "data");
}

#[test]
fn test_repair_valid_zip_and_mixed_encryption() {
    let tmp = TempDir::new().unwrap();
    let zip_path = tmp.path().join("mixed.zip");

    // Create a ZIP containing one plain file and one AES-256 encrypted file
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let plain_opts = zip::write::SimpleFileOptions::default();
        zw.start_file("plain.txt", plain_opts).unwrap();
        std::io::Write::write_all(&mut zw, b"public text").unwrap();

        let enc_opts = zip::write::SimpleFileOptions::default()
            .with_aes_encryption(zip::AesMode::Aes256, "MixPass!1");
        zw.start_file("secret.txt", enc_opts).unwrap();
        std::io::Write::write_all(&mut zw, b"private text").unwrap();
        zw.finish().unwrap();
    }

    assert!(test_archive(&zip_path, Some("MixPass!1")).unwrap().ok);
    let p_plain = preview_entry(&zip_path, "plain.txt", None, 1024).unwrap();
    assert_eq!(p_plain.text_content.as_deref(), Some("public text"));
    let p_secret = preview_entry(&zip_path, "secret.txt", Some("MixPass!1"), 1024).unwrap();
    assert_eq!(p_secret.text_content.as_deref(), Some("private text"));

    let out_dir = tmp.path().join("mixed_out");
    extract(
        &zip_path,
        &out_dir,
        &ExtractOptions {
            password: Some("MixPass!1".into()),
            smart_extract: false,
            ..Default::default()
        },
        &SecurityPolicy::default(),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(out_dir.join("plain.txt")).unwrap(), "public text");
    assert_eq!(fs::read_to_string(out_dir.join("secret.txt")).unwrap(), "private text");

    let repaired = tmp.path().join("repaired.zip");
    let rep = repair_archive(&zip_path, &repaired, Some("MixPass!1")).unwrap();
    assert_eq!(rep.entries_salvaged, 2);
    assert_eq!(rep.entries_failed, 0);
}

#[test]
fn test_rar_roundtrip_and_magic_detect() {
    let tmp = TempDir::new().unwrap();
    let (sample_dir, _) = create_sample_tree(tmp.path());
    let rar_path = tmp.path().join("test_out.rar");

    let rep = compress(
        &[sample_dir.clone()],
        &rar_path,
        &CompressOptions {
            format: ArchiveFormat::Rar,
            level: CompressionLevel::Fast,
            exclude_patterns: vec!["*.tmp".into(), "node_modules".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(rep.files_count >= 3);
    assert!(rar_path.exists());

    // Copy to extensionless file to test magic bytes detection
    let no_ext = tmp.path().join("mystery_rar_blob");
    fs::copy(&rar_path, &no_ext).unwrap();
    assert_eq!(ArchiveFormat::detect(&no_ext).unwrap(), ArchiveFormat::Rar);

    let listing = list_archive(&rar_path, None).unwrap();
    assert!(listing.file_count >= 3);

    let test_rep = test_archive(&rar_path, None).unwrap();
    assert!(test_rep.ok, "RAR integrity check failed: {:?}", test_rep.errors);

    let preview = preview_entry(&rar_path, "sample_project/README.md", None, 4096).unwrap();
    assert_eq!(preview.kind, "text");
    assert!(preview.text_content.unwrap().contains("HyperZip Test"));

    let out_dir = tmp.path().join("rar_ext");
    extract(
        &rar_path,
        &out_dir,
        &ExtractOptions::default(),
        &SecurityPolicy::default(),
    )
    .unwrap();
    assert_eq!(
        fs::read(out_dir.join("sample_project/README.md")).unwrap(),
        fs::read(sample_dir.join("README.md")).unwrap()
    );
    assert_eq!(
        fs::read(out_dir.join("sample_project/data.bin")).unwrap(),
        fs::read(sample_dir.join("data.bin")).unwrap()
    );

    let repaired = tmp.path().join("rar_salvaged.zip");
    let rrep = repair_archive(&rar_path, &repaired, None).unwrap();
    assert!(rrep.entries_salvaged >= 3);
}
