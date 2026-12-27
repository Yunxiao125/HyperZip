#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use hyperzip_core::{
    compress, extract, format_bytes, ArchiveFormat, CompressOptions, CompressionLevel,
    ExtractOptions, SecurityPolicy,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::{WebContext, WebViewBuilder};

const ICON_PNG_BYTES: &[u8] = include_bytes!("../../../assets/icon-256.png");

/// Show a lightweight native message dialog (Windows MessageBoxW; stderr fallback elsewhere).
fn show_message(title: &str, message: &str, is_error: bool) {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn MessageBoxW(
                hwnd: *mut core::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                u_type: u32,
            ) -> i32;
        }
        let wide_msg: Vec<u16> = OsStr::new(message).encode_wide().chain(Some(0)).collect();
        let wide_title: Vec<u16> = OsStr::new(title).encode_wide().chain(Some(0)).collect();
        // MB_OK = 0x0, MB_ICONERROR = 0x10, MB_ICONINFORMATION = 0x40, MB_TOPMOST = 0x40000
        let flags = if is_error {
            0x10 | 0x40000
        } else {
            0x40 | 0x40000
        };
        unsafe {
            MessageBoxW(
                core::ptr::null_mut(),
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                flags,
            );
        }
    }
    #[cfg(not(windows))]
    {
        if is_error {
            eprintln!("[{title}] {message}");
        } else {
            println!("[{title}] {message}");
        }
    }
}

fn load_window_icon() -> Option<Icon> {
    let custom_bytes = hyperzip_server::get_saved_logo_bytes();
    let raw = custom_bytes.as_deref().unwrap_or(ICON_PNG_BYTES);
    let img = image::load_from_memory(raw)
        .or_else(|_| image::load_from_memory(ICON_PNG_BYTES))
        .ok()?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).ok()
}

fn webview_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("xZip")
        .join("WebView2")
}

fn unique_download_path(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".into());
    let ext = target
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for i in 1..10_000 {
        let candidate = parent.join(format!("{stem} ({i}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    target.to_path_buf()
}

fn unique_archive_output(input: &Path, fmt: ArchiveFormat) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let raw_name = input
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".into());
    let base_name = if input.is_dir() {
        raw_name
    } else {
        hyperzip_core::strip_archive_extension(&raw_name)
    };
    let candidate = parent.join(format!("{base_name}.{}", fmt.extension()));
    if !candidate.exists() {
        return candidate;
    }
    for i in 1..10_000 {
        let alt = parent.join(format!("{base_name} ({i}).{}", fmt.extension()));
        if !alt.exists() {
            return alt;
        }
    }
    candidate
}

fn run_quick_extract(archive: &Path, to_named_folder: bool) -> Result<()> {
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let named;
    let dest: &Path = if to_named_folder {
        let raw = archive
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "output".into());
        named = parent.join(hyperzip_core::strip_archive_extension(&raw));
        let _ = std::fs::create_dir_all(&named);
        &named
    } else {
        parent
    };
    let opts = ExtractOptions {
        smart_extract: !to_named_folder,
        overwrite: true,
        ..Default::default()
    };
    match extract(archive, dest, &opts, &SecurityPolicy::default()) {
        Ok(rep) => {
            show_message(
                "xZip — 解压完成",
                &format!(
                    "已智能解压 {} 个文件（{}）\n输出目录：{}",
                    rep.files_extracted,
                    format_bytes(rep.total_bytes),
                    rep.output_dir
                ),
                false,
            );
            Ok(())
        }
        Err(e) => {
            show_message(
                "xZip — 解压失败",
                &format!("无法直接解压：{}\n\n若压缩包已加密，请使用「用 xZip 打开」输入密码。", e),
                true,
            );
            Err(e.into())
        }
    }
}

fn run_quick_compress(format_str: &str, inputs: &[PathBuf]) -> Result<()> {
    let fmt = ArchiveFormat::parse(format_str)?;
    let out = unique_archive_output(&inputs[0], fmt);
    let opts = CompressOptions {
        format: fmt,
        level: CompressionLevel::Normal,
        ..Default::default()
    };
    match compress(inputs, &out, &opts) {
        Ok(rep) => {
            show_message(
                "xZip — 压缩完成",
                &format!(
                    "已生成：{}\n原始大小：{} → 压缩后：{}（{:.1}%）",
                    out.display(),
                    format_bytes(rep.original_bytes),
                    format_bytes(rep.compressed_bytes),
                    rep.ratio_percent
                ),
                false,
            );
            Ok(())
        }
        Err(e) => {
            show_message("xZip — 压缩失败", &e.to_string(), true);
            Err(e.into())
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Handle Windows right-click shell context menu actions cleanly with no console flash
    let mut initial_archive: Option<PathBuf> = None;
    if !args.is_empty() {
        match args[0].as_str() {
            "--extract" if args.len() >= 2 => {
                let archive = PathBuf::from(&args[1]);
                let _ = run_quick_extract(&archive, false);
                return Ok(());
            }
            "--extract-folder" if args.len() >= 2 => {
                let archive = PathBuf::from(&args[1]);
                let _ = run_quick_extract(&archive, true);
                return Ok(());
            }
            "--compress" if args.len() >= 3 => {
                let fmt = &args[1];
                let inputs: Vec<PathBuf> = args[2..].iter().map(PathBuf::from).collect();
                let _ = run_quick_compress(fmt, &inputs);
                return Ok(());
            }
            other => {
                let p = PathBuf::from(other);
                if p.exists() && p.is_file() {
                    initial_archive = Some(p);
                }
            }
        }
    }

    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let prefs_hook: hyperzip_server::PrefsHook = Arc::new(move |_| {
        let _ = proxy.send_event(());
    });

    // Run embedded Axum + rust-embed server on a random free loopback port (127.0.0.1:0)
    // inside the same single process (no extra daemon / child process).
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to build Tokio runtime");
        rt.block_on(async move {
            match hyperzip_server::start_embedded_server_with_options(
                initial_archive,
                Some(prefs_hook),
            )
            .await
            {
                Ok((addr, server_task)) => {
                    let _ = tx.send(Ok(addr));
                    let _ = server_task.await;
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        });
    });

    let addr = rx
        .recv()
        .map_err(|e| anyhow::anyhow!("Embedded server failed to initialize: {e}"))??;
    let url = format!("http://{addr}");

    let mut win_builder = WindowBuilder::new()
        .with_title("xZip")
        .with_inner_size(LogicalSize::new(1240.0, 800.0))
        .with_min_inner_size(LogicalSize::new(880.0, 600.0))
        .with_resizable(true);

    if let Some(icon) = load_window_icon() {
        win_builder = win_builder.with_window_icon(Some(icon));
    }

    let window = win_builder.build(&event_loop)?;

    let data_dir = webview_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let mut web_context = WebContext::new(Some(data_dir));

    let _webview = match WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_clipboard(true)
        .with_download_started_handler(|_uri, dest| {
            if let Some(dl_dir) = dirs::download_dir() {
                let _ = std::fs::create_dir_all(&dl_dir);
                if let Some(fname) = dest.file_name().map(|n| n.to_os_string()) {
                    let proposed = dl_dir.join(fname);
                    *dest = unique_download_path(&proposed);
                }
            } else {
                *dest = unique_download_path(dest);
            }
            true
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(e) => {
            show_message(
                "xZip — 启动失败",
                &format!(
                    "无法初始化 WebView2 界面组件：{e}\n\n请确认系统已安装 Microsoft Edge WebView2 运行时（Windows 10/11 通常已自带）。\n官方下载地址：https://developer.microsoft.com/zh-cn/microsoft-edge/webview2/"
                ),
                true,
            );
            return Err(e.into());
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::UserEvent(()) => {
                if let Some(icon) = load_window_icon() {
                    window.set_window_icon(Some(icon));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
