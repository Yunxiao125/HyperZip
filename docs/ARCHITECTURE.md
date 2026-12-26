# HyperZip 架构设计

## 1. 分层架构

```text
┌──────────────────────────────────────────────────────────┐
│                 Presentation Layer                       │
│   CLI (clap)   │   Web Workbench (Axum + HTML/CSS/JS)    │
│                │   [未来] Tauri v2 桌面端 / 右键菜单       │
└────────────────────────────┬─────────────────────────────┘
                             │
┌────────────────────────────▼─────────────────────────────┐
│                   hyperzip-core (Rust)                   │
│  ┌───────────┬────────────┬────────────┬──────────────┐  │
│  │ compress  │  extract   │  inspect   │     ops      │  │
│  │ (多格式)   │ (智能/安全) │ (预览/列表) │ (校验/转换/修)│  │
│  └───────────┴────────────┴────────────┴──────────────┘  │
│  ┌───────────┬────────────┬────────────┬──────────────┐  │
│  │  format   │  security  │   volume   │  hash / bench│  │
│  └───────────┴────────────┴────────────┴──────────────┘  │
└──────────────────────────────────────────────────────────┘
                             │
┌────────────────────────────▼─────────────────────────────┐
│              Pure-Rust / Bundled Codecs                  │
│  zstdmt · zlib-rs · lzma-rust2 · sevenz-rust2 · zip 9.x  │
│  libbz2-rs-sys · lz4_flex · brotli · blake3 · rayon      │
└──────────────────────────────────────────────────────────┘
```

## 2. 安全设计

1. **Zip-Slip 路径穿越防护**：所有归档条目的解包路径必须经过 `security::safe_join`，拒绝 `..`、绝对路径、盘符前缀。
2. **解压炸弹防护**：`security::check_bomb_ratio` 针对 >16 MiB 输出且高压缩率（默认 >1000x）的异常条目拦截并报错；默认限制单次解压上限 50 GiB 与 500,000 条目。
3. **不安全链接防护**：TAR 归档默认跳过符号链接与硬链接（`block_unsafe_links = true`）。
4. **AES-256 加密**：ZIP 使用标准 WinZip AES-256；7Z 使用 AES-256 + SHA-256 密钥派生并默认开启文件头加密（隐藏包内文件名）。

## 3. Tauri v2 桌面客户端扩展方式

由于 `hyperzip-core` 是完全独立的 Rust 库，封装为跨平台桌面 App 仅需：

1. 新建 `src-tauri/` 目录，依赖 `hyperzip-core = { path = "../crates/core" }`。
2. 复用 `web/` 目录作为 `frontendDist`。
3. 为 `compress`、`extract`、`list_archive`、`preview_entry`、`test_archive`、`run_benchmark` 注册 `#[tauri::command]` 即可零改动复用全部前端逻辑与原生文件选择器。
