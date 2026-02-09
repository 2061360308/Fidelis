// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
mod custom_protocol_convert;
use wry::http::Response;
mod ffmpeg;
mod media;

use base64::{engine::general_purpose, Engine as _};
use media::Media;
use serde::Serialize;
use std::path::PathBuf;
mod custom_protocol;

const KEY_B64: &str = "WmeUP8rLc1Q0JRwnNUpqgQj+cQ/8m4jJUqLg+4GskFM=";
const NONCE_B64: &str = "mr6z3Hh8l3Z7SQ3M+9OTtw==";

fn decode_key_nonce() -> ([u8; 32], [u8; 16]) {
    let key: [u8; 32] = general_purpose::STANDARD
        .decode(KEY_B64)
        .expect("invalid KEY_B64")
        .try_into()
        .expect("KEY must be 32 bytes");
    let nonce: [u8; 16] = general_purpose::STANDARD
        .decode(NONCE_B64)
        .expect("invalid NONCE_B64")
        .try_into()
        .expect("NONCE must be 16 bytes");
    (key, nonce)
}

fn dat_dir() -> PathBuf {
    // 开发态优先：以当前工作目录为基准
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("dats2");
        if p.exists() {
            return p;
        }
    }
    // 发布态兜底：exe 同级
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("dats2");
            if p.exists() {
                return p;
            }
        }
    }
    PathBuf::from("dats2")
}

#[derive(Debug, Serialize)]
struct VideoListItem {
    id: String,
    title: String,
    genres: Vec<String>,
    tags: Vec<String>,
    cover: Option<String>,
    cover_mt: Option<String>,
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}


#[tauri::command]
fn list_videos() -> Vec<VideoListItem> {
    let (key, nonce) = decode_key_nonce();
    let dir = dat_dir();

    match dir.canonicalize() {
        Ok(abs) => println!("[list_videos] dat_dir = {}", abs.display()),
        Err(e) => {
            println!("[list_videos] dat_dir = {} (canonicalize failed: {})", dir.display(), e);
            if let Ok(cwd) = std::env::current_dir() {
                let abs = cwd.join(&dir);
                println!("[list_videos] dat_dir absolute = {}", abs.display());
            }
        }
    }

    let mut result = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return result;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        println!("[list_videos] found file: {}", path.display());
        if path.extension().and_then(|s| s.to_str()) != Some("dat") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string()) else {
            continue;
        };

        let mut media = Media::new(path, key, nonce);
        let meta = match media.0.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };

        let genres = meta
            .g
            .as_deref()
            .unwrap_or("")
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect::<Vec<_>>();

        let tags = meta
            .tg
            .as_deref()
            .unwrap_or("")
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect::<Vec<_>>();

        let (cover, cover_mt) = match meta.c {
            Some(c) => (
                Some(general_purpose::STANDARD.encode(c.d)),
                Some(c.mt),
            ),
            None => (None, None),
        };

        result.push(VideoListItem {
            id,
            title: meta.t,
            genres,
            tags,
            cover,
            cover_mt,
        });
    }
    result
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (key, nonce) = decode_key_nonce();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![list_videos])
        .invoke_handler(tauri::generate_handler![greet])
        // 自定义协议：video://{id}
        .register_uri_scheme_protocol("video", move |_app, request| {
            use custom_protocol::ProtocolResponse;
            let method = request.method().as_str().to_string();
            // Tauri v2: request.uri() 是 String
            let uri_str = request.uri().to_string();
            // Windows(WebView2) 下前端通常会以 `https://video.localhost/<id>` 的形式访问。
            // 其他平台可能是 `video://<id>` 或 `video://localhost/<id>`。
            let mut rest = uri_str
                .strip_prefix("video://")
                .or_else(|| uri_str.strip_prefix("https://video.localhost/"))
                .or_else(|| uri_str.strip_prefix("http://video.localhost/"))
                .unwrap_or(uri_str.as_str())
                .to_string();
            if let Some(pos) = rest.find('?') {
                rest.truncate(pos);
            }
            rest = rest.trim_start_matches('/').to_string();

            // 兼容：
            // - video://<id>
            // - video://localhost/<id>
            // - http://video.localhost/<id>
            let mut segs = rest.split('/').filter(|s| !s.is_empty());
            let first = segs.next().unwrap_or("");
            let second = segs.next().unwrap_or("");
            let id = if first.eq_ignore_ascii_case("localhost") || first.contains('.') || first.contains(':') {
                second.to_string()
            } else {
                first.to_string()
            };

            let file_path = dat_dir().join(format!("{id}.dat"));
            if !file_path.exists() {
                let resp = ProtocolResponse::new(404, b"not found".to_vec())
                    .header("Content-Type", "text/plain; charset=utf-8")
                    .header("Content-Length", "9");
                return Response::from(resp);
            }

            let mut media = Media::new(file_path, key, nonce);
            let size = media.size().unwrap_or(0);

            if size == 0 {
                let resp = ProtocolResponse::new(404, b"empty".to_vec())
                    .header("Content-Type", "text/plain; charset=utf-8")
                    .header("Content-Length", "5");
                return Response::from(resp);
            }

            // Range 解析
            let range = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok());

            // 关键：不要按请求的 open-ended range (例如 bytes=589824-) 直接返回到文件末尾。
            // 我们的实现是一次性读入 Vec<u8> 再解密，如果一次读几十 MB，会导致 UI 明显卡死。
            // 因此，无论是否带 Range，都强制把每次响应限制在一个较小的最大块。
            const MAX_RESPONSE_BYTES: u64 = 512 * 1024; // 512KiB

            let (start, mut end) = if let Some(r) = range {
                let r = r.trim();
                let r = r.strip_prefix("bytes=").unwrap_or("");
                let mut it = r.split('-');
                let s = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                let e = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(size.saturating_sub(1));
                (s, e)
            } else {
                // video 标签在某些情况下会先发一个不带 Range 的请求。
                // 由于我们这里是一次性把数据读进 Vec<u8>，必须强制按块返回。
                (0, size.saturating_sub(1))
            };

            // 统一限制最大返回字节数（range 里指定的 end 也会被 cap）。
            // 让播放器用多次 Range 请求逐步拉取，避免单次请求阻塞太久。
            let max_end = start.saturating_add(MAX_RESPONSE_BYTES.saturating_sub(1));
            end = end.min(max_end);

            let mut resp = if start >= size {
                ProtocolResponse::new(416, Vec::new())
                    .header("Content-Length", "0")
            } else {
                if end >= size {
                    end = size.saturating_sub(1);
                }
                if end < start {
                    end = start;
                }
                let want = (end - start + 1) as usize;
                let data = if method == "HEAD" {
                    Vec::new()
                } else {
                    media.get_chunk(start, want).unwrap_or_default()
                };

                let actual_end = if data.is_empty() {
                    end
                } else {
                    start.saturating_add(data.len().saturating_sub(1) as u64)
                };

                let status = 206;
                let mut pr = ProtocolResponse::new(status, data)
                    .mimetype("video/mp4")
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Length", &format!("{}", actual_end + 1 - start));
                pr = pr.header("Content-Range", &format!("bytes {start}-{actual_end}/{size}"));
                pr
            };

            // HEAD 必须返回空 body（但 header 保持一致）
            if method == "HEAD" {
                resp.body = Vec::new();
            }
            Response::from(resp)
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
