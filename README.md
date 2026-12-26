<p align="center">
  <img src="assets/logo.png" alt="HyperZip Logo" width="112" style="border-radius: 16px;" />
</p>

# HyperZip — 新一代高性能全格式压（解压）缩软件

基于 **Rust + 现代多线程压缩引擎 + 内嵌 Web 工作台** 构建的跨平台压缩与解压套件。兼具 **7-Zip / WinRAR / Bandizip / PeaZip** 的核心实用功能，提供 **零外部系统依赖、内存安全、现代美观** 的完整工程实现。

## 核心亮点

- **最先进的技术栈**
  - **Rust** 核心引擎（`hyperzip-core`）：零 GC、内存安全、编译为单一静态/独立二进制。
  - **纯 Rust / 官方多线程编解码**：
    - `zstd`（Facebook Zstandard 官方引擎，启用 `zstdmt` 多线程压缩）
    - `flate2`（启用 `zlib-rs` SIMD 加速纯 Rust Deflate/Gzip）
    - `lzma-rust2`（纯 Rust XZ / LZMA2 / Lzip）
    - `sevenz-rust2`（纯 Rust 7Z，支持 LZMA2 + AES-256 + 文件头加密）
    - `zip` 9.x（支持 Store / Deflate / Bzip2 / Zstd / LZMA + AES-256 加密 + 注释）
    - `bzip2`（纯 Rust `libbz2-rs-sys`）
    - `lz4_flex`（纯 Rust 安全极速 LZ4 Frame）
    - `brotli`（纯 Rust Brotli）
    - `blake3` + `sha2` + `md-5` + `crc32fast` + `rayon` 并行批处理哈希校验
  - **Axum + `rust-embed` 内嵌 Web 工作台**：无需 Node/前端构建步骤，界面直接嵌入单个二进制文件，开箱即用。
  - **桌面端就绪**：`crates/core` 与界面彻底解耦，可直接接入 **Tauri v2** 构建 Windows / macOS / Linux 原生桌面客户端（见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)）。

## 完整功能矩阵

| 类别 | 功能 | 说明 |
| --- | --- | --- |
| **全格式支持** | 容器格式 | `.zip`、`.7z`、`.rar`（RAR1.5–4/RAR5/RAR7）、`.tar`、`.tar.zst`、`.tar.gz`、`.tar.xz`、`.tar.bz2`、`.tar.lz4`、`.tar.br`、`.tar.lz` |
| | 单文件格式 | `.zst`、`.gz`、`.xz`、`.bz2`、`.lz4`、`.br`、`.lz` |
| | 智能识别 | 扩展名 + 文件魔数（Magic Bytes）双重识别 |
| **加密与安全** | AES-256 加密 | ZIP 与 7Z 支持 AES-256 加密；7Z 默认加密文件头/文件名 |
| | 密码本自动尝试 | `--password-file` 按行批量尝试常用密码 |
| | 安全解压防护 | 拦截 Zip-Slip（`../` / 绝对路径）、不安全符号链接与解压炸弹倍率阈值 |
| **智能体验** | 智能解压 | 自动判断根目录条目数：单文件夹直接解压，多根项目自动新建同名子文件夹 |
| | 免解压浏览 & 预览 | 不落盘查看目录、原始/压缩大小、压缩率、CRC32；支持文本/代码、图片与二进制 Hex 内存预览 |
| | 选择性解压 | 仅导出包内指定文件或文件夹 |
| | 过滤排除 | 支持 `--exclude "*.tmp" --exclude node_modules` glob 规则 |
| **专业工具** | 分卷压缩与合并 | 自动切分 `.part001` 并生成 `.hzvol.json` 校验清单；支持直接从 `.part001` 解压或合并校验 SHA-256 |
| | 完整性校验 | `test` 逐项验证解压流与 CRC32 |
| | 损坏包修复/抢救 | `repair` 对受损/截断的 ZIP 或 TAR 逐项挽回完好数据并生成新 ZIP |
| | 格式一键转换 | `convert` 实现无损互转（如 `.zip` → `.tar.zst` / `.7z`） |
| | 包内编辑 | `delete` 原地原子移除 ZIP 中指定条目 |
| | 多算法哈希 | 单遍流式并行计算 **CRC32 / MD5 / SHA-256 / BLAKE3** 并支持 `--verify` 比对 |
| | 实时基准测试 | `bench` 一键实测 7 档主流算法的压缩率、压缩速度与解压速度 |
| **可视化 UI** | 本地 Web 工作台 | `hyperzip ui` 启动精致浅色/深色双主题工作台，支持拖拽压缩、预览、转换、修复、哈希与实时柱状图 |

## 下载与安装（普通用户推荐）

前往 **[GitHub Releases](https://github.com/Yunxiao125/HyperZip/releases)** 直接下载：

- **`HyperZip-Setup-1.3.0.exe`（推荐）**：Windows 安装包，支持自定义目录、开始菜单、桌面快捷方式、**资源管理器右键菜单与「打开方式」**、可选命令行 `PATH` 与完整卸载（**无需管理员权限**）。
- **`HyperZip-1.3.0-Portable.exe`**：Windows 单文件便携版，双击即用，无需安装。
- **`hyperzip-cli-1.3.0-windows-x64.exe`**：Windows 独立命令行工具。
- **`hyperzip-1.3.0-linux-x86_64.tar.zst`**：Linux x86_64 单文件二进制（含内嵌 Web 工作台）。

> **Windows 11 右键说明**：安装时默认勾选「注册右键菜单与『打开方式』」，无需管理员权限或重启资源管理器即可立即在：
> - **Windows 11 右键 →「打开方式」** 中直接看到 **HyperZip**（带专属图标），选择后直接打开该压缩包进入浏览/预览界面；
> - **右键 →「显示更多选项」（或 `Shift+F10` / Windows 10）** 中看到 **「使用 HyperZip 智能解压」** 以及 **HyperZip 级联子菜单**（压缩为 ZIP / TAR.ZST / 7Z / 打开并浏览）。
>
> Windows 桌面版基于系统自带 Microsoft Edge WebView2（Windows 10/11 默认预装），无 Electron 臃肿运行时。

## 快速开始

### 从源码编译（Release 模式）

```bash
cargo build --release
```

编译产物位于 `target/release/hyperzip`。

### 启动现代 Web 工作台

```bash
./target/release/hyperzip ui --port 8765
```

浏览器打开 `http://127.0.0.1:8765` 即可使用可视化工作台。

### 常用 CLI 命令示例

```bash
# 压缩为多线程 TAR.ZST，并排除临时文件与依赖目录
hyperzip c -o backup.tar.zst ./my_project --level maximum -e "*.tmp" -e node_modules

# AES-256 加密 7Z（默认连同文件名一起加密）
hyperzip c -o secret.7z ./docs -p "MyStrongPass!" --level ultra

# 加密 ZIP（内部使用 Zstd 算法）并添加分卷与注释
hyperzip c -o release.zip ./dist --zip-method zstd -p "123456" --split 10MB --comment "v1.0"

# 免解压查看目录（或加 --json 输出结构化数据）
hyperzip l backup.tar.zst

# 内存预览包内文件（不写入磁盘）
hyperzip preview backup.tar.zst my_project/README.md

# 智能解压（可选密码本自动尝试）
hyperzip x secret.7z -o ./out --password-file passwords.txt

# 仅解压指定文件
hyperzip x backup.tar.zst -o ./out --select my_project/src/main.rs

# 完整性校验
hyperzip t backup.tar.zst

# 格式一键转换
hyperzip convert release.zip release.tar.zst --level maximum

# 损坏包抢救修复
hyperzip repair broken.zip salvaged.zip

# 并行计算多算法哈希并核对
hyperzip hash backup.tar.zst --verify <sha256_or_blake3>

# 运行实时算法性能基准测试
hyperzip bench --size-mb 8
```

## 运行测试

```bash
cargo test --workspace
```

## 项目结构

```text
hyperzip/
├── Cargo.toml                  # Workspace 配置与优化策略 (opt-level=3, thin LTO)
├── README.md                   # 项目说明与使用指南
├── docs/
│   └── ARCHITECTURE.md         # 架构说明与 Tauri v2 桌面端集成指南
├── crates/
│   ├── core/                   # hyperzip-core 核心库
│   │   ├── src/
│   │   │   ├── format.rs       # 格式识别（扩展名 + Magic Bytes）与压缩级别预设
│   │   │   ├── security.rs     # Zip-Slip / 炸弹防护 / 智能解压判定
│   │   │   ├── hash.rs         # 流式多哈希 + Rayon 并行批处理
│   │   │   ├── volume.rs       # 分卷切割 / 发现 / 合并 / 清单校验
│   │   │   ├── compress.rs     # 全格式统一压缩引擎
│   │   │   ├── extract.rs      # 智能解压 / 选择性解压 / 密码本
│   │   │   ├── inspect.rs      # 免解压目录浏览与内存预览
│   │   │   ├── ops.rs          # 完整性测试 / 格式转换 / 修复抢救 / ZIP 编辑
│   │   │   └── bench.rs        # 实时多算法基准测试
│   │   └── tests/integration.rs # 端到端集成测试
│   └── cli/                    # hyperzip CLI + Axum 内嵌 Web 服务器
│       └── src/
│           ├── main.rs         # clap 子命令
│           └── server.rs       # REST API + rust-embed 静态资源托管
└── web/                        # 零构建现代 Web 工作台（嵌入二进制）
    ├── index.html
    ├── styles.css
    └── app.js
```

## 许可协议

MIT OR Apache-2.0
