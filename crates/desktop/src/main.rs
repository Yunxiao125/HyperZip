#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use std::path::PathBuf;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::{Icon, WindowBuilder};
use wry::{WebContext, WebViewBuilder};

const ICON_PNG_BYTES: &[u8] = include_bytes!("../../../assets/icon-256.png");

fn load_window_icon() -> Option<Icon> {
    let img = image::load_from_memory(ICON_PNG_BYTES).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).ok()
}

fn webview_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("HyperZip")
        .join("WebView2")
}

fn unique_download_path(target: &PathBuf) -> PathBuf {
    if !target.exists() {
        return target.clone();
    }
    let parent = target.parent().unwrap_or_else(|| std::path::Path::new("."));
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
    target.clone()
}

fn main() -> Result<()> {
    // Run our embedded Axum + rust-embed server on a random free loopback port (127.0.0.1:0)
    // inside the same single process (no extra daemon / child process).
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to build Tokio runtime");
        rt.block_on(async move {
            match hyperzip_server::start_embedded_server().await {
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

    let event_loop = EventLoop::new();
    let mut win_builder = WindowBuilder::new()
        .with_title("HyperZip")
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

    let _webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_clipboard(true)
        .with_download_started_handler(|_uri, dest| {
            // Ensure downloaded archives save cleanly to the user's Downloads folder without overwriting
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
        .build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {}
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
