# Site Architecture: xZip Desktop Compression Studio

- **Product:** xZip — High-performance Rust-powered multi-format archiver (ZIP, 7Z, RAR 1.4-7, TAR.ZST, GZ, BZ2, XZ, LZ4, Brotli, Lzip).
- **Shell:** Desktop-first hybrid app (WebView2 + Axum HTTP Workbench) with persistent sidebar navigation and 5 core workspaces:
  1. `compress` — 压缩打包 (File staging, format/level tuning, AES-256 encryption, split volumes)
  2. `inspect` — 浏览与解压 (Classic Explorer ribbon, Default Extraction Folder bar with native OS folder picker, address/search bar, sortable archive file tree, slide-over preview drawer)
  3. `tools` — 转换 / 校验 / 修复 (Format conversion, integrity verification, archive repair)
  4. `volume` — 分卷与哈希 (CRC32/MD5/SHA-256/BLAKE3 checksums & volume splitter)
  5. `bench` — 算法基准测试 (Multi-threaded compression/decompression benchmarks)
- **Persistence:** Disk-backed `%LOCALAPPDATA%\xZip\prefs.json` storing `logo_mode`, `custom_logo`, `theme`, and `default_extract_dir`.
