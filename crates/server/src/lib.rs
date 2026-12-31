use anyhow::Result;
use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use hyperzip_core::{
    compress, compute_file_hashes, convert_archive, extract, list_archive, parse_byte_size,
    preview_entry, repair_archive, run_benchmark, split_file, strip_archive_extension,
    test_archive, ArchiveFormat, CompressOptions, CompressionLevel, ExtractOptions,
    SecurityPolicy, ZipMethod,
};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tempfile::TempDir;
use tower_http::cors::{Any, CorsLayer};

use base64::Engine as _;

pub type PrefsHook = Arc<dyn Fn(&UserPrefs) + Send + Sync>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPrefs {
    #[serde(default = "default_logo_mode")]
    pub logo_mode: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub custom_logo: Option<String>,
    #[serde(default)]
    pub default_extract_dir: Option<String>,
}

fn default_logo_mode() -> String {
    "pure".to_string()
}

fn default_theme() -> String {
    "light".to_string()
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            logo_mode: default_logo_mode(),
            theme: default_theme(),
            custom_logo: None,
            default_extract_dir: None,
        }
    }
}

fn prefs_file_path() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("xZip")
        .join("prefs.json")
}

pub fn load_user_prefs() -> UserPrefs {
    let path = prefs_file_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<UserPrefs>(&s).ok())
        .unwrap_or_default()
}

fn save_user_prefs(prefs: &UserPrefs) -> Result<()> {
    let path = prefs_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(prefs)?;
    fs::write(path, json)?;
    Ok(())
}

/// Resolve the currently saved logo image bytes (for native window/taskbar icon).
pub fn get_saved_logo_bytes() -> Option<Vec<u8>> {
    let prefs = load_user_prefs();
    match prefs.logo_mode.as_str() {
        "anime" => WebAssets::get("logo-anime.png").map(|f| f.data.into_owned()),
        "girl" => WebAssets::get("logo-girl.png").map(|f| f.data.into_owned()),
        "custom" => {
            if let Some(ref data_url) = prefs.custom_logo {
                if let Some(b64) = data_url.split(',').nth(1) {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                        return Some(bytes);
                    }
                }
            }
            WebAssets::get("logo.png").map(|f| f.data.into_owned())
        }
        _ => WebAssets::get("logo.png").map(|f| f.data.into_owned()),
    }
}

#[derive(Clone, Default)]
pub struct AppState {
    pub initial_archive: Arc<RwLock<Option<PathBuf>>>,
    pub on_prefs_changed: Option<PrefsHook>,
}

#[derive(Embed)]
#[folder = "../../web"]
struct WebAssets;

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

fn api_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(ErrorBody { error: msg.into() })).into_response()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn sanitize_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file.bin".into());
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    if cleaned.is_empty() {
        "file.bin".into()
    } else {
        cleaned
    }
}

fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let target = dir.join(filename);
    if !target.exists() {
        return target;
    }
    let p = Path::new(filename);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    for i in 1..10_000 {
        let candidate = dir.join(format!("{stem} ({i}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    target
}

fn archive_stem(path: &Path, fallback: &str) -> String {
    path.file_name()
        .map(|n| strip_archive_extension(&n.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.into())
}

fn file_download_response(
    bytes: Vec<u8>,
    filename: &str,
    report_json: Option<String>,
) -> Response {
    let mime = mime_guess::from_path(filename)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    let encoded_name = percent_encode(filename);
    let cd = format!("attachment; filename=\"{encoded_name}\"; filename*=UTF-8''{encoded_name}");

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_DISPOSITION, cd)
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "Content-Disposition, X-HyperZip-Report");

    if let Some(json) = report_json {
        let encoded_report = percent_encode(&json);
        if let Ok(val) = HeaderValue::from_str(&encoded_report) {
            builder = builder.header("x-hyperzip-report", val);
        }
    }

    builder
        .body(axum::body::Body::from(bytes))
        .unwrap_or_else(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn static_handler(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let asset_path = if path.is_empty() { "index.html" } else { path };

    match WebAssets::get(asset_path) {
        Some(content) => {
            let mime = mime_guess::from_path(asset_path).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-store")
                .body(axum::body::Body::from(content.data.into_owned()))
                .unwrap()
        }
        None => match WebAssets::get("index.html") {
            Some(content) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .body(axum::body::Body::from(content.data.into_owned()))
                .unwrap(),
            None => (StatusCode::NOT_FOUND, "UI assets missing").into_response(),
        },
    }
}

#[derive(Serialize)]
struct InfoResponse {
    version: &'static str,
    cpu_threads: usize,
    formats: Vec<hyperzip_core::FormatInfo>,
}

async fn api_info() -> Json<InfoResponse> {
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    Json(InfoResponse {
        version: env!("CARGO_PKG_VERSION"),
        cpu_threads,
        formats: ArchiveFormat::all_info(),
    })
}

async fn api_compress(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let in_dir = tmp.path().join("in");
    let out_dir = tmp.path().join("out");
    if let Err(e) = fs::create_dir_all(&in_dir).and_then(|_| fs::create_dir_all(&out_dir)) {
        return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }

    let mut uploaded_paths: Vec<PathBuf> = Vec::new();
    let mut format_str = "tar_zst".to_string();
    let mut level_str = "normal".to_string();
    let mut zip_method_str = "deflate".to_string();
    let mut output_name = "archive".to_string();
    let mut password: Option<String> = None;
    let mut encrypt_headers = true;
    let mut split_size_str = String::new();
    let mut excludes_str = String::new();
    let mut comment: Option<String> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "files" {
            let fname = sanitize_filename(field.file_name().unwrap_or("file.bin"));
            let data = match field.bytes().await {
                Ok(b) => b,
                Err(e) => return api_err(StatusCode::BAD_REQUEST, format!("Upload error: {e}")),
            };
            let dest = unique_dest(&in_dir, &fname);
            if let Err(e) = fs::write(&dest, &data) {
                return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
            }
            uploaded_paths.push(dest);
        } else if let Ok(text) = field.text().await {
            match name.as_str() {
                "format" => format_str = text,
                "level" => level_str = text,
                "zip_method" => zip_method_str = text,
                "output_name" => output_name = text,
                "password" if !text.is_empty() => password = Some(text),
                "encrypt_headers" => encrypt_headers = text != "false",
                "split_size" => split_size_str = text,
                "exclude_patterns" => excludes_str = text,
                "comment" if !text.is_empty() => comment = Some(text),
                _ => {}
            }
        }
    }

    if uploaded_paths.is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "No files uploaded");
    }

    let format = match ArchiveFormat::parse(&format_str) {
        Ok(f) => f,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let level = match CompressionLevel::parse(&level_str) {
        Ok(l) => l,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let zip_method = match ZipMethod::parse(&zip_method_str) {
        Ok(m) => m,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let split_size = if split_size_str.trim().is_empty() {
        None
    } else {
        match parse_byte_size(&split_size_str) {
            Ok(s) => Some(s),
            Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
        }
    };
    let exclude_patterns: Vec<String> = excludes_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let safe_stem = sanitize_filename(&output_name);
    let out_filename = format!("{safe_stem}.{}", format.extension());
    let out_path = out_dir.join(&out_filename);

    let opts = CompressOptions {
        format,
        level,
        zip_method,
        password,
        encrypt_headers,
        comment,
        exclude_patterns,
        threads: 0,
        split_size,
    };

    let result = tokio::task::spawn_blocking(move || compress(&uploaded_paths, &out_path, &opts))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match result {
        Ok(report) => {
            // If multi-volume parts were generated, zip all parts + manifest for a single browser download
            if let Some(ref vol) = report.volumes {
                let mut vol_files: Vec<PathBuf> = vol
                    .parts
                    .iter()
                    .map(|p| out_dir.join(&p.filename))
                    .collect();
                vol_files.push(out_dir.join(format!("{out_filename}.hzvol.json")));
                let bundle_name = format!("{out_filename}.volumes.zip");
                let bundle_path = tmp.path().join(&bundle_name);
                let bundle_opts = CompressOptions {
                    format: ArchiveFormat::Zip,
                    level: CompressionLevel::Store,
                    ..Default::default()
                };
                if let Err(e) = compress(&vol_files, &bundle_path, &bundle_opts) {
                    return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
                }
                match fs::read(&bundle_path) {
                    Ok(bytes) => file_download_response(
                        bytes,
                        &bundle_name,
                        serde_json::to_string(&report).ok(),
                    ),
                    Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
                }
            } else {
                match fs::read(&report.output_path) {
                    Ok(bytes) => file_download_response(
                        bytes,
                        &out_filename,
                        serde_json::to_string(&report).ok(),
                    ),
                    Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
                }
            }
        }
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn save_single_upload(
    multipart: &mut Multipart,
    dir: &Path,
) -> Result<(Option<PathBuf>, String, String, String, String, String), Response> {
    let mut file_path: Option<PathBuf> = None;
    let mut password = String::new();
    let mut entry = String::new();
    let mut selected = String::new();
    let mut extra1 = String::new();
    let mut extra2 = String::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            let fname = sanitize_filename(field.file_name().unwrap_or("archive.zip"));
            let data = field
                .bytes()
                .await
                .map_err(|e| api_err(StatusCode::BAD_REQUEST, format!("Upload error: {e}")))?;
            let path = dir.join(&fname);
            fs::write(&path, &data)
                .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            file_path = Some(path);
        } else if let Ok(text) = field.text().await {
            match name.as_str() {
                "password" | "input_password" => password = text,
                "entry" => entry = text,
                "selected" => selected = text,
                "target_format" | "part_size" | "dest_dir" => extra1 = text,
                "level" | "output_password" => {
                    if name == "level" {
                        extra2 = text;
                    } else {
                        selected = text;
                    }
                }
                _ => {}
            }
        }
    }

    Ok((file_path, password, entry, selected, extra1, extra2))
}

async fn api_inspect(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, password, _, _, _, _) = match save_single_upload(&mut multipart, tmp.path()).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let pw = if password.is_empty() { None } else { Some(password) };
    let res = tokio::task::spawn_blocking(move || list_archive(&path, pw.as_deref()))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(listing) => Json(listing).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_preview(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, password, entry, _, _, _) = match save_single_upload(&mut multipart, tmp.path()).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let pw = if password.is_empty() { None } else { Some(password) };

    let res = tokio::task::spawn_blocking(move || preview_entry(&path, &entry, pw.as_deref(), 512 * 1024))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(preview) => Json(preview).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_test(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, password, _, _, _, _) = match save_single_upload(&mut multipart, tmp.path()).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let pw = if password.is_empty() { None } else { Some(password) };
    let res = tokio::task::spawn_blocking(move || test_archive(&path, pw.as_deref()))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(report) => Json(report).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_extract_download(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, password, _, selected_json, _, _) =
        match save_single_upload(&mut multipart, tmp.path()).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let selected_entries: Vec<String> = serde_json::from_str(&selected_json).unwrap_or_default();
    let extract_dir = tmp.path().join("extracted");
    let bundle_name = format!("{}_extracted.zip", archive_stem(&path, "files"));
    let bundle_path = tmp.path().join(&bundle_name);

    let res = tokio::task::spawn_blocking(move || {
        let ext_opts = ExtractOptions {
            smart_extract: false,
            overwrite: true,
            password: if password.is_empty() { None } else { Some(password) },
            selected_entries,
            ..Default::default()
        };
        let report = extract(&path, &extract_dir, &ext_opts, &SecurityPolicy::default())?;
        let mut items = Vec::new();
        for entry in fs::read_dir(&extract_dir)? {
            items.push(entry?.path());
        }
        if items.is_empty() {
            return Err(hyperzip_core::HyperZipError::InvalidArgument(
                "No matching files found to extract".into(),
            ));
        }
        compress(
            &items,
            &bundle_path,
            &CompressOptions {
                format: ArchiveFormat::Zip,
                level: CompressionLevel::Fast,
                ..Default::default()
            },
        )?;
        Ok::<_, hyperzip_core::HyperZipError>((bundle_path, report))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok((bundle_path, report)) => match fs::read(&bundle_path) {
            Ok(bytes) => file_download_response(
                bytes,
                &bundle_name,
                serde_json::to_string(&report).ok(),
            ),
            Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_extract_to_dir(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, password, _, selected_json, dest_raw, _) =
        match save_single_upload(&mut multipart, tmp.path()).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let dest_str = dest_raw
        .trim()
        .is_empty()
        .then(|| load_user_prefs().default_extract_dir)
        .flatten()
        .unwrap_or_else(|| dest_raw.trim().to_string());
    if dest_str.trim().is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "未指定目标解压目录");
    }
    let dest = PathBuf::from(dest_str.trim());
    let selected_entries: Vec<String> = serde_json::from_str(&selected_json).unwrap_or_default();

    let res = tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&dest)?;
        let ext_opts = ExtractOptions {
            smart_extract: selected_entries.is_empty(),
            overwrite: true,
            password: if password.is_empty() { None } else { Some(password) },
            selected_entries,
            ..Default::default()
        };
        extract(&path, &dest, &ext_opts, &SecurityPolicy::default())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(report) => Json(report).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_convert(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, in_pw, _, out_pw, target_fmt, level_str) =
        match save_single_upload(&mut multipart, tmp.path()).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let format = match ArchiveFormat::parse(&target_fmt) {
        Ok(f) => f,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let level = CompressionLevel::parse(&level_str).unwrap_or(CompressionLevel::Normal);
    let stem = archive_stem(&path, "converted");
    let out_filename = format!("{stem}_converted.{}", format.extension());
    let out_path = tmp.path().join(&out_filename);

    let opts = CompressOptions {
        format,
        level,
        password: if out_pw.is_empty() { None } else { Some(out_pw) },
        ..Default::default()
    };

    let res = tokio::task::spawn_blocking(move || {
        convert_archive(
            &path,
            &out_path,
            if in_pw.is_empty() { None } else { Some(in_pw.as_str()) },
            &opts,
        )
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(report) => match fs::read(&report.output_path) {
            Ok(bytes) => file_download_response(
                bytes,
                &out_filename,
                serde_json::to_string(&report).ok(),
            ),
            Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_repair(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, pw, _, _, _, _) = match save_single_upload(&mut multipart, tmp.path()).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No archive uploaded");
    };
    let stem = archive_stem(&path, "archive");
    let out_filename = format!("{stem}_repaired.zip");
    let out_path = tmp.path().join(&out_filename);

    let res = tokio::task::spawn_blocking(move || {
        repair_archive(
            &path,
            &out_path,
            if pw.is_empty() { None } else { Some(pw.as_str()) },
        )
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(report) => match fs::read(&report.repaired_archive) {
            Ok(bytes) => file_download_response(
                bytes,
                &out_filename,
                serde_json::to_string(&report).ok(),
            ),
            Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_hash(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, _, _, _, _, _) = match save_single_upload(&mut multipart, tmp.path()).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No file uploaded");
    };
    let res = tokio::task::spawn_blocking(move || compute_file_hashes(&path))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(hashes) => Json(hashes).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_split(mut multipart: Multipart) -> Response {
    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let (file_path, _, _, _, part_size_str, _) =
        match save_single_upload(&mut multipart, tmp.path()).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let Some(path) = file_path else {
        return api_err(StatusCode::BAD_REQUEST, "No file uploaded");
    };
    let part_size = match parse_byte_size(if part_size_str.is_empty() {
        "1MB"
    } else {
        &part_size_str
    }) {
        Ok(s) => s,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, e.to_string()),
    };

    let vol_dir = tmp.path().join("vols");
    let orig_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file.bin".into());
    let bundle_name = format!("{orig_name}.volumes.zip");
    let bundle_path = tmp.path().join(&bundle_name);

    let res = tokio::task::spawn_blocking(move || {
        let manifest = split_file(&path, part_size, Some(&vol_dir))?;
        let mut files: Vec<PathBuf> = manifest
            .parts
            .iter()
            .map(|p| vol_dir.join(&p.filename))
            .collect();
        files.push(vol_dir.join(format!("{}.hzvol.json", manifest.original_name)));
        compress(
            &files,
            &bundle_path,
            &CompressOptions {
                format: ArchiveFormat::Zip,
                level: CompressionLevel::Store,
                ..Default::default()
            },
        )?;
        Ok::<_, hyperzip_core::HyperZipError>((bundle_path, manifest))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok((bundle_path, manifest)) => match fs::read(&bundle_path) {
            Ok(bytes) => file_download_response(
                bytes,
                &bundle_name,
                serde_json::to_string(&manifest).ok(),
            ),
            Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

#[derive(Deserialize)]
struct BenchQuery {
    size_mb: Option<usize>,
}

async fn api_bench(Query(q): Query<BenchQuery>) -> Response {
    let size_mb = q.size_mb.unwrap_or(4).clamp(1, 32);
    let res = tokio::task::spawn_blocking(move || run_benchmark(None, size_mb))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(report) => Json(report).into_response(),
        Err(msg) => api_err(StatusCode::INTERNAL_SERVER_ERROR, msg),
    }
}

#[derive(Serialize)]
struct InitialArchiveResponse {
    has_file: bool,
    path: Option<String>,
    filename: Option<String>,
}

async fn api_initial_archive(State(state): State<AppState>) -> Json<InitialArchiveResponse> {
    let opt = state.initial_archive.read().ok().and_then(|g| g.clone());
    match opt {
        Some(p) => Json(InitialArchiveResponse {
            has_file: true,
            filename: p.file_name().map(|n| n.to_string_lossy().to_string()),
            path: Some(p.display().to_string()),
        }),
        None => Json(InitialArchiveResponse {
            has_file: false,
            path: None,
            filename: None,
        }),
    }
}

#[derive(Deserialize)]
struct LocalInspectReq {
    password: Option<String>,
}

async fn api_local_inspect(
    State(state): State<AppState>,
    Json(req): Json<LocalInspectReq>,
) -> Response {
    let Some(path) = state.initial_archive.read().ok().and_then(|g| g.clone()) else {
        return api_err(StatusCode::NOT_FOUND, "No local archive loaded");
    };
    let pw = req.password.filter(|s| !s.is_empty());
    let res = tokio::task::spawn_blocking(move || list_archive(&path, pw.as_deref()))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(listing) => Json(listing).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

#[derive(Deserialize)]
struct LocalPreviewReq {
    entry: String,
    password: Option<String>,
}

async fn api_local_preview(
    State(state): State<AppState>,
    Json(req): Json<LocalPreviewReq>,
) -> Response {
    let Some(path) = state.initial_archive.read().ok().and_then(|g| g.clone()) else {
        return api_err(StatusCode::NOT_FOUND, "No local archive loaded");
    };
    let pw = req.password.filter(|s| !s.is_empty());
    let entry = req.entry;
    let res =
        tokio::task::spawn_blocking(move || preview_entry(&path, &entry, pw.as_deref(), 512 * 1024))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(p) => Json(p).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

async fn api_local_test(
    State(state): State<AppState>,
    Json(req): Json<LocalInspectReq>,
) -> Response {
    let Some(path) = state.initial_archive.read().ok().and_then(|g| g.clone()) else {
        return api_err(StatusCode::NOT_FOUND, "No local archive loaded");
    };
    let pw = req.password.filter(|s| !s.is_empty());
    let res = tokio::task::spawn_blocking(move || test_archive(&path, pw.as_deref()))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(rep) => Json(rep).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

#[derive(Deserialize)]
struct LocalExtractReq {
    password: Option<String>,
    #[serde(default)]
    selected: Vec<String>,
    dest_dir: Option<String>,
}

async fn api_local_extract(
    State(state): State<AppState>,
    Json(req): Json<LocalExtractReq>,
) -> Response {
    let Some(path) = state.initial_archive.read().ok().and_then(|g| g.clone()) else {
        return api_err(StatusCode::NOT_FOUND, "No local archive loaded");
    };
    let prefs_default = load_user_prefs()
        .default_extract_dir
        .filter(|s| !s.trim().is_empty());
    let dest = req
        .dest_dir
        .filter(|s| !s.trim().is_empty())
        .or(prefs_default)
        .map(PathBuf::from)
        .or_else(|| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let opts = ExtractOptions {
        smart_extract: req.selected.is_empty(),
        overwrite: true,
        password: req.password.filter(|s| !s.is_empty()),
        selected_entries: req.selected,
        ..Default::default()
    };
    let res = tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&dest)?;
        extract(&path, &dest, &opts, &SecurityPolicy::default())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(rep) => Json(rep).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

#[derive(Deserialize)]
struct LocalDeleteReq {
    entries: Vec<String>,
}

async fn api_local_delete(
    State(state): State<AppState>,
    Json(req): Json<LocalDeleteReq>,
) -> Response {
    let Some(path) = state.initial_archive.read().ok().and_then(|g| g.clone()) else {
        return api_err(StatusCode::NOT_FOUND, "No local archive loaded");
    };
    if req.entries.is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "No entries selected");
    }
    let res = tokio::task::spawn_blocking(move || hyperzip_core::zip_delete_entries(&path, &req.entries))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(removed) => Json(serde_json::json!({ "removed": removed })).into_response(),
        Err(msg) => api_err(StatusCode::BAD_REQUEST, msg),
    }
}

#[derive(Deserialize)]
struct PickFolderQuery {
    initial: Option<String>,
    title: Option<String>,
}

#[derive(Serialize)]
struct PickFolderResponse {
    supported: bool,
    cancelled: bool,
    path: Option<String>,
    reason: Option<String>,
}

fn pick_folder_native(initial: Option<PathBuf>, title: &str) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        let mut dlg = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = initial.filter(|p| p.is_dir()) {
            dlg = dlg.set_directory(dir);
        }
        return Ok(dlg.pick_folder());
    }
    #[cfg(target_os = "macos")]
    {
        let escaped = title.replace('"', "\\\"");
        let script = format!("POSIX path of (choose folder with prompt \"{escaped}\")");
        let out = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| format!("osascript failed: {e}"))?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Ok((!p.is_empty()).then(|| PathBuf::from(p)));
        }
        return Ok(None);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        let _ = initial;
        if let Ok(out) = Command::new("zenity")
            .args(["--file-selection", "--directory", &format!("--title={title}")])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!p.is_empty()).then(|| PathBuf::from(p)));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }
        if let Ok(out) = Command::new("kdialog")
            .args(["--getexistingdirectory", ".", "--title", title])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!p.is_empty()).then(|| PathBuf::from(p)));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }
        Err("当前无图形界面目录选择器（Windows 桌面版原生支持文件夹选择框）".into())
    }
}

async fn api_pick_folder(Query(q): Query<PickFolderQuery>) -> Json<PickFolderResponse> {
    let initial = q
        .initial
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            load_user_prefs()
                .default_extract_dir
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
        })
        .or_else(dirs::download_dir);
    let title = q.title.unwrap_or_else(|| "选择解压目标文件夹".into());
    let res = tokio::task::spawn_blocking(move || pick_folder_native(initial, &title)).await;
    match res {
        Ok(Ok(Some(path))) => Json(PickFolderResponse {
            supported: true,
            cancelled: false,
            path: Some(path.display().to_string()),
            reason: None,
        }),
        Ok(Ok(None)) => Json(PickFolderResponse {
            supported: true,
            cancelled: true,
            path: None,
            reason: None,
        }),
        Ok(Err(reason)) => Json(PickFolderResponse {
            supported: false,
            cancelled: true,
            path: None,
            reason: Some(reason),
        }),
        Err(e) => Json(PickFolderResponse {
            supported: false,
            cancelled: true,
            path: None,
            reason: Some(e.to_string()),
        }),
    }
}

#[derive(Deserialize)]
struct UpdatePrefsRequest {
    logo_mode: Option<String>,
    theme: Option<String>,
    custom_logo: Option<String>,
    default_extract_dir: Option<String>,
}

fn apply_prefs_update(state: &AppState, req: UpdatePrefsRequest) -> Response {
    let mut prefs = load_user_prefs();
    let mut changed = false;
    if let Some(mode) = req.logo_mode {
        if matches!(mode.as_str(), "pure" | "anime" | "girl" | "custom") {
            prefs.logo_mode = mode;
            changed = true;
        }
    }
    if let Some(theme) = req.theme {
        if matches!(theme.as_str(), "light" | "dark") {
            prefs.theme = theme;
            changed = true;
        }
    }
    if let Some(custom) = req.custom_logo {
        prefs.custom_logo = if custom.is_empty() { None } else { Some(custom) };
        changed = true;
    }
    if let Some(dir) = req.default_extract_dir {
        let trimmed = dir.trim();
        prefs.default_extract_dir = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        changed = true;
    }
    if changed {
        if let Err(e) = save_user_prefs(&prefs) {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to save preferences: {e}"),
            );
        }
        if let Some(ref hook) = state.on_prefs_changed {
            hook(&prefs);
        }
    }
    Json(prefs).into_response()
}

async fn api_get_prefs(
    State(state): State<AppState>,
    Query(req): Query<UpdatePrefsRequest>,
) -> Response {
    apply_prefs_update(&state, req)
}

async fn api_set_prefs(
    State(state): State<AppState>,
    Json(req): Json<UpdatePrefsRequest>,
) -> Response {
    apply_prefs_update(&state, req)
}

/// Build the Axum Router serving both REST API endpoints and embedded Web Workbench assets.
pub fn build_router() -> Router {
    build_router_with_state(AppState::default())
}

/// Build the Axum Router with explicit server state (for preloaded local archive paths).
pub fn build_router_with_state(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/info", get(api_info))
        .route("/api/prefs", get(api_get_prefs).post(api_set_prefs))
        .route("/api/pick-folder", get(api_pick_folder))
        .route("/api/initial-archive", get(api_initial_archive))
        .route("/api/local-inspect", post(api_local_inspect))
        .route("/api/local-preview", post(api_local_preview))
        .route("/api/local-test", post(api_local_test))
        .route("/api/local-extract", post(api_local_extract))
        .route("/api/local-delete", post(api_local_delete))
        .route("/api/compress", post(api_compress))
        .route("/api/inspect", post(api_inspect))
        .route("/api/preview", post(api_preview))
        .route("/api/test", post(api_test))
        .route("/api/extract-download", post(api_extract_download))
        .route("/api/extract-to-dir", post(api_extract_to_dir))
        .route("/api/convert", post(api_convert))
        .route("/api/repair", post(api_repair))
        .route("/api/hash", post(api_hash))
        .route("/api/split", post(api_split))
        .route("/api/bench", get(api_bench).post(api_bench))
        .fallback(static_handler)
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024))
        .layer(cors)
        .with_state(state)
}

/// Bind to an ephemeral free loopback port (`127.0.0.1:0`) and spawn the Axum server in-process.
pub async fn start_embedded_server() -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    start_embedded_server_with_options(None, None).await
}

/// Bind to `127.0.0.1:0` and optionally preload a local archive opened from Windows Explorer.
pub async fn start_embedded_server_with_file(
    initial_archive: Option<PathBuf>,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    start_embedded_server_with_options(initial_archive, None).await
}

/// Bind to `127.0.0.1:0` with optional preloaded local archive and preferences change hook.
pub async fn start_embedded_server_with_options(
    initial_archive: Option<PathBuf>,
    on_prefs_changed: Option<PrefsHook>,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let state = AppState {
        initial_archive: Arc::new(RwLock::new(initial_archive)),
        on_prefs_changed,
    };
    let app = build_router_with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((addr, handle))
}

/// Start the embedded local Web Workbench HTTP server on a fixed host and port.
pub async fn run_server(host: &str, port: u16) -> Result<()> {
    let app = build_router();
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    println!("xZip Web Workbench running at http://{addr}");
    println!("Press Ctrl+C to stop.");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_logo_variants_exist() {
        assert!(WebAssets::get("logo.png").is_some());
        assert!(WebAssets::get("logo-anime.png").is_some());
        assert!(WebAssets::get("logo-girl.png").is_some());
    }

    #[test]
    fn user_prefs_roundtrip_json() {
        let p = UserPrefs {
            logo_mode: "girl".into(),
            theme: "dark".into(),
            custom_logo: Some("data:image/png;base64,AAAA".into()),
            default_extract_dir: Some("D:\\Downloads\\Extracted".into()),
        };
        let s = serde_json::to_string(&p).unwrap();
        let back: UserPrefs = serde_json::from_str(&s).unwrap();
        assert_eq!(back.logo_mode, "girl");
        assert_eq!(back.theme, "dark");
        assert_eq!(back.custom_logo.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(back.default_extract_dir.as_deref(), Some("D:\\Downloads\\Extracted"));
    }
}
