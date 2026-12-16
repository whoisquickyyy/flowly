use std::sync::Arc;

use futures_util::StreamExt;
use reqwest::Client;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::RwLock;

use crate::models::{ProxyMode, SourceKind};
use crate::providers::{sc_worker_endpoint, MusicProvider, ProviderRegistry};

fn is_allowed_origin(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    o == "http://tauri.localhost"
        || o == "https://tauri.localhost"
        || o == "tauri://localhost"
        || o == "http://localhost:1420"
        || o == "http://127.0.0.1:1420"
        || o.starts_with("http://127.0.0.1:")
        || o.starts_with("http://localhost:")
}

fn cors_allow_origin(origin: Option<&str>) -> String {
    match origin {
        Some(o) if is_allowed_origin(o) => format!("Access-Control-Allow-Origin: {o}\r\nVary: Origin\r\n"),
        _ => String::new(),
    }
}

fn is_allowed_local_ext(path: &str) -> bool {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "webm"
            | "mp4" | "mov" | "m4v"
            | "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "svg"
    )
}

fn parse_range(range_header: Option<&str>, total_len: u64) -> (u64, u64, bool) {
    if total_len == 0 {
        return (0, 0, false);
    }
    if let Some(rng) = range_header {
        if let Some(spec) = rng.strip_prefix("bytes=") {
            let mut parts = spec.split('-');
            let s = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let e = parts
                .next()
                .and_then(|v| if v.is_empty() { None } else { v.parse::<u64>().ok() })
                .unwrap_or(total_len - 1)
                .min(total_len - 1);
            if s <= e && s < total_len {
                return (s, e, true);
            }
        }
    }
    (0, total_len - 1, false)
}

pub fn bind_proxy_listener() -> std::io::Result<(std::net::TcpListener, u16)> {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let port = std_listener.local_addr()?.port();
    Ok((std_listener, port))
}

pub async fn run_proxy_server(
    std_listener: std::net::TcpListener,
    registry: Arc<RwLock<ProviderRegistry>>,
    cache: crate::track_cache::TrackCache,
    player: Arc<RwLock<crate::models::PlayerState>>,
    analysis_v2: Option<Arc<crate::analysis_v2::AnalysisCoordinator>>,
) {
    let listener = match TcpListener::from_std(std_listener) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to start audio proxy listener: {}", e);
            return;
        }
    };

    let fallback_client = Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("Mozilla/5.0")
        .build()
        .unwrap_or_else(|_| Client::new());

    loop {
        let Ok((mut socket, _)) = listener.accept().await else {
            continue;
        };
        let reg = Arc::clone(&registry);
        let fb = fallback_client.clone();
        let cache = cache.clone();
        let player = Arc::clone(&player);
        let analysis_v2 = analysis_v2.clone();

        tokio::spawn(async move {
            let (reader, mut writer) = socket.split();
            let mut buf_reader = BufReader::new(reader);

            let read_hdrs = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let mut request_line = String::new();
                if buf_reader.read_line(&mut request_line).await.unwrap_or(0) == 0 || request_line.len() > 8192 {
                    return None;
                }
                let mut range_header: Option<String> = None;
                let mut origin_header: Option<String> = None;
                for _ in 0..64 {
                    let mut line = String::new();
                    if buf_reader.read_line(&mut line).await.unwrap_or(0) == 0 || line.len() > 8192 {
                        break;
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = trimmed.split_once(':') {
                        if k.eq_ignore_ascii_case("range") {
                            range_header = Some(v.trim().to_string());
                        } else if k.eq_ignore_ascii_case("origin") {
                            origin_header = Some(v.trim().to_string());
                        }
                    }
                }
                Some((request_line, range_header, origin_header))
            })
            .await;

            let Ok(Some((request_line, range_header, origin_header))) = read_hdrs else {
                return;
            };

            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or("GET");
            let path = parts.next().unwrap_or("/");

            if let Some(ref orig) = origin_header {
                if !is_allowed_origin(orig) && !path.starts_with("/obs") {
                    let _ = writer
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                }
            }
            let cors_line = cors_allow_origin(origin_header.as_deref());

            if method.eq_ignore_ascii_case("OPTIONS") {
                let allow_origin = if path.starts_with("/obs") {
                    "Access-Control-Allow-Origin: *\r\n".to_string()
                } else {
                    cors_line
                };
                let resp = format!(
                    "HTTP/1.1 204 No Content\r\n\
                    {allow_origin}\
                    Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                    Access-Control-Allow-Headers: Range\r\n\
                    Connection: close\r\n\r\n"
                );
                let _ = writer.write_all(resp.as_bytes()).await;
                return;
            }

            let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{}", path)) else {
                let _ = writer
                    .write_all(b"HTTP/1.1 400 Bad Request\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            };

            if parsed.path() == "/obs/state" {
                let p = player.read().await;
                let json = if let Some(ref tr) = p.current_track {
                    serde_json::json!({
                        "playing": p.is_playing,
                        "title": tr.title,
                        "artist": tr.artist,
                        "album": tr.album,
                        "artwork": tr.artwork,
                        "positionSec": p.position_sec,
                        "durationSec": tr.duration,
                        "accentColor": tr.accent_color,
                    })
                } else {
                    serde_json::json!({
                        "playing": false,
                        "title": "",
                        "artist": "",
                        "album": "",
                        "artwork": "",
                        "positionSec": 0,
                        "durationSec": 0,
                        "accentColor": "#ff3b5c",
                    })
                };
                let body = json.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = writer.write_all(resp.as_bytes()).await;
                return;
            }

            if parsed.path() == "/obs" {
                let mut theme = "dark".to_string();
                for (k, v) in parsed.query_pairs() {
                    if k == "theme" {
                        theme = v.to_string();
                    }
                }
                let html = obs_overlay_html(&theme);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = writer.write_all(resp.as_bytes()).await;
                return;
            }

            if parsed.path() == "/local" {
                let mut local_path: Option<String> = None;
                for (k, v) in parsed.query_pairs() {
                    if k == "path" {
                        local_path = Some(v.to_string());
                    }
                }
                let Some(file_path) = local_path else {
                    let _ = writer
                        .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                };
                if !is_allowed_local_ext(&file_path) {
                    let _ = writer
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                }
                serve_local_file(&file_path, None, range_header.as_deref(), &cors_line, &mut writer).await;
                return;
            }

            let mut target_url: Option<String> = None;
            let mut source_str: Option<String> = None;
            for (k, v) in parsed.query_pairs() {
                if k == "url" {
                    target_url = Some(v.to_string());
                } else if k == "source" {
                    source_str = Some(v.to_string());
                }
            }

            let Some(url) = target_url else {
                let _ = writer
                    .write_all(b"HTTP/1.1 400 Bad Request\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            };

            // URL на доменах SoundCloud (в т.ч. обложки с source=image):
            // в Direct-режиме напрямую они недоступны — как и весь SC-трафик
            // отправляем их через Worker. Ключ кэша остаётся исходным URL.
            let is_sc_host = url::Url::parse(&url)
                .ok()
                .map(|u| {
                    let h = u.host_str().unwrap_or("").to_ascii_lowercase();
                    h == "sndcdn.com"
                        || h.ends_with(".sndcdn.com")
                        || h == "soundcloud.com"
                        || h.ends_with(".soundcloud.com")
                })
                .unwrap_or(false);
            let fetch_url = if is_sc_host && source_str.as_deref() != Some("soundcloud") {
                let r = reg.read().await;
                if r.soundcloud.proxy_config().mode == ProxyMode::Direct {
                    sc_worker_endpoint(&url)
                } else {
                    url.clone()
                }
            } else {
                url.clone()
            };

            let (client, account_scope, quality, auth_epoch) = {
                let r = reg.read().await;
                match source_str.as_deref() {
                    Some("yandex") => (
                        r.yandex.client().clone(),
                        r.yandex.account_scope(),
                        r.yandex.quality(),
                        r.yandex.auth_epoch(),
                    ),
                    Some("soundcloud") => (
                        r.soundcloud.client().clone(),
                        "sc".to_string(),
                        0u8,
                        0u64,
                    ),
                    // Обложки SoundCloud приходят с source=image на URL sndcdn.com
                    _ if is_sc_host => (r.soundcloud.client().clone(), "sc".to_string(), 0u8, 0u64),
                    _ => (fb.clone(), "public".to_string(), 0u8, 0u64),
                }
            };
            let source_tag = source_str.as_deref().unwrap_or("public");
            let scoped_key =
                crate::track_cache::TrackCache::scoped_key(source_tag, &account_scope, quality, &url);
            let allow_legacy = quality == 0 && auth_epoch <= 1;

            if let Some((cached_path, cached_mime)) =
                cache.get_cached_scoped(&scoped_key, &url, allow_legacy)
            {
                if let Some(ref av2) = analysis_v2 {
                    av2.on_cache_committed(&scoped_key, &cached_path);
                }
                let _protect_guard = cache.protect_guard(cached_path.clone());
                serve_local_file(
                    &cached_path.to_string_lossy(),
                    Some(&cached_mime),
                    range_header.as_deref(),
                    &cors_line,
                    &mut writer,
                )
                .await;
                return;
            }

            // SoundCloud HLS: все треки теперь отдаются m3u8-плейлистами (fMP4-сегменты),
            // которые <audio> проиграть не может. Собираем init + сегменты в цельный MP4.
            if url.to_lowercase().contains(".m3u8") {
                let wrap_via_worker = {
                    let r = reg.read().await;
                    source_str.as_deref() == Some("soundcloud")
                        && r.soundcloud.proxy_config().mode == ProxyMode::Direct
                };
                if serve_hls_as_mp4(
                    &client,
                    &url,
                    wrap_via_worker,
                    range_header.as_deref(),
                    &cors_line,
                    &cache,
                    &mut writer,
                )
                .await
                {
                    return;
                }
                // Плейлист не разобрался — падаем в обычную стриминговую ветку ниже.
            }

            let is_yandex_host = url::Url::parse(&fetch_url)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
                .is_some_and(|h| {
                    h.ends_with(".yandex.net")
                        || h.ends_with(".yandex.ru")
                        || h == "yandex.net"
                        || h == "yandex.ru"
                });
            // Первичный GET: до 3 попыток (для сторонних URL подмены сначала системный клиент fb, затем client)
            let mut upstream = None;
            for attempt in 0..3u32 {
                if attempt > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(300 * attempt as u64)).await;
                }
                let use_client = if source_str.as_deref() == Some("yandex") && !is_yandex_host {
                    if attempt == 1 {
                        &client
                    } else {
                        &fb
                    }
                } else if attempt == 1 && source_str.as_deref() == Some("yandex") {
                    &fb
                } else {
                    &client
                };
                let mut req = use_client.get(&fetch_url);
                if let Some(ref rng) = range_header {
                    req = req.header("Range", rng);
                }
                match tokio::time::timeout(std::time::Duration::from_secs(10), req.send()).await {
                    Ok(Ok(r)) => {
                        if r.status().is_server_error() && attempt < 2 {
                            eprintln!("[proxy] upstream {} for {}", r.status(), fetch_url);
                            continue;
                        }
                        upstream = Some(r);
                        break;
                    }
                    Ok(Err(e)) => {
                        eprintln!("[proxy] attempt {} error for {}: {}", attempt + 1, fetch_url, e);
                        if attempt < 2 {
                            continue;
                        }
                    }
                    Err(_) => {
                        eprintln!("[proxy] attempt {} headers timeout for {}", attempt + 1, fetch_url);
                        if attempt < 2 {
                            continue;
                        }
                    }
                }
            }
            let Some(mut upstream) = upstream else {
                let _ = writer
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            };

            let status = upstream.status();
            let status_line = format!(
                "HTTP/1.1 {} {}\r\n",
                status.as_u16(),
                status.canonical_reason().unwrap_or("OK")
            );

            let mut headers = String::from(&status_line);
            headers.push_str(&cors_line);
            headers.push_str("Access-Control-Allow-Headers: Range\r\n");
            headers.push_str("Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges\r\n");
            headers.push_str("Accept-Ranges: bytes\r\n");
            headers.push_str("Connection: close\r\n");

            if let Some(ct) = upstream.headers().get("content-type").and_then(|v| v.to_str().ok()) {
                headers.push_str(&format!("Content-Type: {}\r\n", ct));
            }
            let content_len: Option<u64> = upstream
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse().ok());
            if let Some(cl) = content_len {
                headers.push_str(&format!("Content-Length: {}\r\n", cl));
            }
            let content_range_hdr = upstream
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            if let Some(ref cr) = content_range_hdr {
                headers.push_str(&format!("Content-Range: {}\r\n", cr));
            }
            headers.push_str("\r\n");

            if writer.write_all(headers.as_bytes()).await.is_err() {
                return;
            }

            let parsed_cr = content_range_hdr.as_deref().and_then(parse_content_range);
            let start_offset = parsed_cr.map(|(s, _, _)| s).unwrap_or(0);
            let is_full_206 = status.as_u16() == 206
                && parsed_cr.is_some_and(|(s, e, total)| s == 0 && e + 1 == total);
            let expected_total = if status.as_u16() == 200 {
                content_len
            } else if is_full_206 {
                parsed_cr.map(|(_, _, total)| total)
            } else {
                None
            };

            let is_full_200_range = range_header
                .as_deref()
                .is_none_or(|r| r.trim().eq_ignore_ascii_case("bytes=0-"));
            let should_cache = (status.as_u16() == 200 && is_full_200_range || is_full_206)
                && cache.is_enabled()
                && source_str.as_deref() != Some("video");
            let mut stream_writer = if should_cache {
                cache.try_begin_stream_write(&scoped_key).await
            } else {
                None
            };
            let mut cache_ok = stream_writer.is_some();
            let mut writer_ok = true;
            let mut bytes_sent: u64 = 0;
            let mut resume_retries: u32 = 0;

            loop {
                let chunk_res = match tokio::time::timeout(
                    std::time::Duration::from_secs(20),
                    upstream.chunk(),
                )
                .await
                {
                    Ok(r) => r,
                    Err(_) => {
                        eprintln!(
                            "[proxy] chunk read timeout at byte {}",
                            start_offset + bytes_sent
                        );
                        if resume_retries >= 2 || bytes_sent == 0 {
                            cache_ok = false;
                            break;
                        }
                        resume_retries += 1;
                        let resume_from = start_offset + bytes_sent;
                        let req = client
                            .get(&fetch_url)
                            .header("Range", format!("bytes={}-", resume_from));
                        match tokio::time::timeout(std::time::Duration::from_secs(10), req.send()).await {
                            Ok(Ok(r)) if r.status().as_u16() == 206 => {
                                upstream = r;
                                continue;
                            }
                            _ => {
                                cache_ok = false;
                                break;
                            }
                        }
                    }
                };
                match chunk_res {
                    Ok(Some(chunk)) => {
                        bytes_sent += chunk.len() as u64;
                        if cache_ok {
                            if let Some(ref mut sw) = stream_writer {
                                if sw.write_chunk(&chunk).await.is_err() {
                                    cache_ok = false;
                                }
                            }
                        }
                        if writer_ok && writer.write_all(&chunk).await.is_err() {
                            writer_ok = false;
                        }
                        if !writer_ok && (!cache_ok || !cache.is_enabled() || bytes_sent > 80 * 1024 * 1024) {
                            cache_ok = false;
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!(
                            "[proxy] mid-stream error at byte {}: {}",
                            start_offset + bytes_sent,
                            e
                        );
                        if resume_retries >= 2 || bytes_sent == 0 {
                            cache_ok = false;
                            break;
                        }
                        resume_retries += 1;
                        let resume_from = start_offset + bytes_sent;
                        tokio::time::sleep(std::time::Duration::from_millis(
                            350 * resume_retries as u64,
                        ))
                        .await;
                        let req = client
                            .get(&fetch_url)
                            .header("Range", format!("bytes={}-", resume_from));
                        match tokio::time::timeout(std::time::Duration::from_secs(10), req.send()).await {
                            Ok(Ok(r)) if r.status().as_u16() == 206 => {
                                upstream = r;
                            }
                            _ => {
                                cache_ok = false;
                                break;
                            }
                        }
                    }
                }
            }
            let complete = expected_total.is_none_or(|t| bytes_sent == t);
            if let Some(sw) = stream_writer {
                if cache_ok && complete {
                    if let Ok(committed_path) = sw.commit().await {
                        if let Some(ref av2) = analysis_v2 {
                            av2.on_cache_committed(&scoped_key, &committed_path);
                        }
                    }
                } else {
                    sw.abort().await;
                }
            }
        });
    }
}

#[allow(dead_code)]
fn _ensure_source_kind_used(_: SourceKind) {}

fn parse_content_range(cr: &str) -> Option<(u64, u64, u64)> {
    let rest = cr.trim().strip_prefix("bytes ")?;
    let (span, total_str) = rest.split_once('/')?;
    let (start_s, end_s) = span.split_once('-')?;
    let start: u64 = start_s.trim().parse().ok()?;
    let end: u64 = end_s.trim().parse().ok()?;
    let total: u64 = total_str.trim().parse().ok()?;
    (start <= end && end < total).then_some((start, end, total))
}

/// Скачивает один HLS-сегмент целиком. Обрыв соединения — не повод терять всю
/// сборку: до 3 попыток с бэкоффом.
async fn fetch_segment(client: &Client, url: String) -> Option<Vec<u8>> {
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(400 * attempt as u64)).await;
        }
        if let Some(resp) = client.get(&url).send().await.ok() {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(b) = ok_r.bytes().await {
                    return Some(b.to_vec());
                }
            }
        }
    }
    None
}

/// Загружает HLS-плейлист (VOD), скачивает init-сегмент и все медиа-сегменты
/// и склеивает их в цельный MP4 (fMP4-фрагменты конкатенируются корректно).
/// Используется и прокси-сервером (отдача клиенту), и фоновым прогревом
/// следующих треков (warm_up_next_tracks).
pub(crate) async fn assemble_hls_mp4(
    client: &Client,
    playlist_url: &str,
    wrap_via_worker: bool,
) -> Option<Vec<u8>> {
    // 1. Плейлист (маленький текстовый файл), 2 попытки
    let mut text = String::new();
    for attempt in 0..2u32 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        if let Some(resp) = client.get(playlist_url).send().await.ok() {
            if let Ok(t) = resp.text().await {
                text = t;
                break;
            }
        }
    }
    if text.is_empty() {
        return None;
    }
    if !text.trim_start().starts_with("#EXTM3U") {
        return None;
    }

    // 2. Разбор плейлиста: EXT-X-MAP (init.mp4) + абсолютные URL сегментов
    let base = url::Url::parse(playlist_url).ok()?;
    let mut init_url: Option<String> = None;
    let mut segments: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:URI=\"") {
            if let Some(u) = rest.split('"').next() {
                init_url = Some(u.to_string());
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            if let Ok(abs) = base.join(line) {
                segments.push(abs.to_string());
            }
        }
    }
    if segments.is_empty() {
        return None;
    }

    // 3. В Direct-режиме сегменты тоже должны идти через Worker
    let wrap = |u: &str| -> String {
        if wrap_via_worker {
            sc_worker_endpoint(u)
        } else {
            u.to_string()
        }
    };

    let mut fetch_urls: Vec<String> = Vec::with_capacity(segments.len() + 1);
    if let Some(init) = &init_url {
        fetch_urls.push(wrap(init));
    }
    fetch_urls.extend(segments.iter().map(|s| wrap(s)));

    // 4. Параллельная загрузка сегментов (buffered сохраняет порядок)
    let parts: Vec<Option<Vec<u8>>> =
        futures_util::stream::iter(fetch_urls.into_iter().map(|u| fetch_segment(client, u)))
            .buffered(8)
            .collect()
            .await;

    if parts.iter().any(|p| p.is_none()) {
        return None;
    }

    // 5. Склейка init.mp4 + data*.m4s -> валидный MP4
    let mut buf: Vec<u8> = Vec::new();
    for part in parts.into_iter().flatten() {
        buf.extend_from_slice(&part);
    }
    if buf.len() < 1024 {
        return None;
    }
    Some(buf)
}

/// Загружает HLS-плейлист (VOD), собирает цельный MP4 и отдаёт клиенту
/// с поддержкой Range. Результат кэшируется под ключом playlist_url.
/// Возвращает true, если ответ полностью отдан клиенту.
#[allow(clippy::too_many_arguments)]
async fn serve_hls_as_mp4(
    client: &Client,
    playlist_url: &str,
    wrap_via_worker: bool,
    range_header: Option<&str>,
    cors_line: &str,
    cache: &crate::track_cache::TrackCache,
    writer: &mut tokio::net::tcp::WriteHalf<'_>,
) -> bool {
    let Some(buf) = assemble_hls_mp4(client, playlist_url, wrap_via_worker).await else {
        return false;
    };

    // Кэш (дедуп при повторном воспроизведении; лимиты внутри store_bytes)
    cache.store_bytes(playlist_url, "audio/mp4", &buf).await;

    // Отдача с Range-поддержкой
    serve_bytes(&buf, "audio/mp4", range_header, cors_line, writer).await;
    true
}

/// Отдаёт буфер памяти как HTTP-ответ с поддержкой Range (аналог serve_local_file).
async fn serve_bytes(
    data: &[u8],
    mime: &str,
    range_header: Option<&str>,
    cors_line: &str,
    writer: &mut tokio::net::tcp::WriteHalf<'_>,
) {
    let total_len = data.len() as u64;
    if total_len == 0 {
        let _ = writer
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    }

    let (start, end, is_partial) = parse_range(range_header, total_len);

    let content_len = end - start + 1;
    let mut headers = String::new();
    if is_partial {
        headers.push_str("HTTP/1.1 206 Partial Content\r\n");
        headers.push_str(&format!("Content-Range: bytes {}-{}/{}\r\n", start, end, total_len));
    } else {
        headers.push_str("HTTP/1.1 200 OK\r\n");
    }
    headers.push_str(cors_line);
    headers.push_str("Access-Control-Allow-Headers: Range\r\n");
    headers.push_str("Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges\r\n");
    headers.push_str("Accept-Ranges: bytes\r\n");
    headers.push_str(&format!("Content-Type: {}\r\n", mime));
    headers.push_str(&format!("Content-Length: {}\r\n", content_len));
    headers.push_str("Connection: close\r\n\r\n");

    if writer.write_all(headers.as_bytes()).await.is_err() {
        return;
    }
    let _ = writer
        .write_all(&data[start as usize..=(end as usize)])
        .await;
}

async fn serve_local_file(
    file_path: &str,
    mime_override: Option<&str>,
    range_header: Option<&str>,
    cors_line: &str,
    writer: &mut tokio::net::tcp::WriteHalf<'_>,
) {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let Ok(mut file) = tokio::fs::File::open(file_path).await else {
        let _ = writer
            .write_all(b"HTTP/1.1 404 Not Found\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")
            .await;
        return;
    };
    let Ok(meta) = file.metadata().await else {
        return;
    };
    let total_len = meta.len();
    if total_len == 0 {
        let _ = writer
            .write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    }

    let ext = std::path::Path::new(file_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "webm" => "audio/webm",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => mime_override.unwrap_or("application/octet-stream"),
    };

    let (start, end, is_partial) = parse_range(range_header, total_len);

    let content_len = end - start + 1;
    let mut headers = String::new();
    if is_partial {
        headers.push_str("HTTP/1.1 206 Partial Content\r\n");
        headers.push_str(&format!("Content-Range: bytes {}-{}/{}\r\n", start, end, total_len));
    } else {
        headers.push_str("HTTP/1.1 200 OK\r\n");
    }
    headers.push_str(cors_line);
    headers.push_str("Access-Control-Allow-Headers: Range\r\n");
    headers.push_str("Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges\r\n");
    headers.push_str("Accept-Ranges: bytes\r\n");
    headers.push_str(&format!("Content-Type: {}\r\n", mime));
    headers.push_str(&format!("Content-Length: {}\r\n", content_len));
    headers.push_str("Connection: close\r\n\r\n");

    if writer.write_all(headers.as_bytes()).await.is_err() {
        return;
    }

    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return;
    }

    let mut remaining = content_len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        match file.read(&mut buf[..to_read]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if writer.write_all(&buf[..n]).await.is_err() {
                    break;
                }
                remaining -= n as u64;
            }
        }
    }
}

fn obs_overlay_html(theme: &str) -> String {
    let theme_class = match theme {
        "glass" => "theme-glass",
        "minimal" => "theme-minimal",
        _ => "theme-dark",
    };
    format!(
        r##"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>Flowly OBS Overlay</title>
<style>
  * {{ box-sizing: border-box; margin: 0; padding: 0; }}
  html, body {{ width: 100%; height: 100%; background: transparent; overflow: hidden; font-family: 'Inter', 'Segoe UI', system-ui, sans-serif; color: #f5f5f7; }}
  .wrap {{ padding: 12px; }}
  .card {{
    display: flex; align-items: center; gap: 14px;
    width: 420px; max-width: 100%; padding: 12px 14px;
    border-radius: 16px; transition: opacity .35s ease, transform .35s ease;
    opacity: 0; transform: translateY(6px);
    --ac: #ff3b5c;
  }}
  .card.visible {{ opacity: 1; transform: translateY(0); }}
  .theme-dark .card {{
    background: rgba(16, 16, 22, 0.92);
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }}
  .theme-glass .card {{
    background: rgba(20, 20, 28, 0.56);
    backdrop-filter: blur(18px) saturate(150%);
    -webkit-backdrop-filter: blur(18px) saturate(150%);
    border: 1px solid rgba(255, 255, 255, 0.16);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.35);
  }}
  .theme-minimal .card {{
    background: transparent;
    border: none;
    text-shadow: 0 2px 10px rgba(0, 0, 0, 0.85);
  }}
  .art {{
    width: 58px; height: 58px; border-radius: 10px; object-fit: cover; flex-shrink: 0;
    background: rgba(255, 255, 255, 0.06);
  }}
  .meta {{ min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 4px; }}
  .title {{ font-size: 15px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
  .artist {{ font-size: 12.5px; color: rgba(245, 245, 247, 0.72); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
  .bar {{ height: 4px; border-radius: 999px; background: rgba(255, 255, 255, 0.14); overflow: hidden; margin-top: 4px; }}
  .fill {{ height: 100%; width: 0%; background: var(--ac); border-radius: 999px; transition: width .35s linear; }}
</style>
</head>
<body class="{theme_class}">
  <div class="wrap">
    <div id="card" class="card">
      <img id="art" class="art" alt="" />
      <div class="meta">
        <div id="title" class="title">Flowly</div>
        <div id="artist" class="artist"></div>
        <div class="bar"><div id="fill" class="fill"></div></div>
      </div>
    </div>
  </div>
  <script>
    const card = document.getElementById('card');
    const art = document.getElementById('art');
    const title = document.getElementById('title');
    const artist = document.getElementById('artist');
    const fill = document.getElementById('fill');
    async function poll() {{
      try {{
        const res = await fetch('/obs/state', {{ cache: 'no-store' }});
        const d = await res.json();
        if (!d.title) {{ card.classList.remove('visible'); return; }}
        card.classList.add('visible');
        card.style.setProperty('--ac', d.accentColor || '#ff3b5c');
        title.textContent = d.title;
        artist.textContent = d.artist || '';
        if (d.artwork) {{
          if (art.src !== d.artwork) art.src = d.artwork;
          art.style.display = 'block';
        }} else {{
          art.style.display = 'none';
        }}
        const pct = d.durationSec > 0 ? Math.min(100, Math.max(0, (d.positionSec / d.durationSec) * 100)) : 0;
        fill.style.width = pct.toFixed(1) + '%';
      }} catch {{}}
    }}
    poll();
    setInterval(poll, 800);
  </script>
</body>
</html>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_allows_tauri_and_rejects_external() {
        assert!(is_allowed_origin("http://tauri.localhost"));
        assert!(is_allowed_origin("tauri://localhost"));
        assert!(is_allowed_origin("http://localhost:1420"));
        assert!(!is_allowed_origin("https://evil.example"));
        assert!(!is_allowed_origin("null"));
    }

    #[test]
    fn local_ext_allows_media_and_blocks_secrets() {
        assert!(is_allowed_local_ext("C:\\Music\\song.flac"));
        assert!(is_allowed_local_ext("/tmp/bg.webp"));
        assert!(!is_allowed_local_ext("C:\\Users\\x\\aura_vault.json"));
        assert!(!is_allowed_local_ext("/etc/passwd"));
    }

    #[test]
    fn range_parsing_clamps_and_validates() {
        assert_eq!(parse_range(Some("bytes=0-99"), 1000), (0, 99, true));
        assert_eq!(parse_range(Some("bytes=500-"), 1000), (500, 999, true));
        assert_eq!(parse_range(Some("bytes=2000-2500"), 1000), (0, 999, false));
        assert_eq!(parse_range(None, 1000), (0, 999, false));
    }

    #[test]
    fn content_range_parses_full_and_partial() {
        assert_eq!(parse_content_range("bytes 0-999/1000"), Some((0, 999, 1000)));
        assert_eq!(parse_content_range("bytes 500-999/1000"), Some((500, 999, 1000)));
        assert_eq!(parse_content_range("bytes 0-1000/1000"), None);
        assert_eq!(parse_content_range("bytes */1000"), None);
    }

    #[tokio::test]
    async fn serve_local_file_flac_and_mp3_with_http_range() {
        use tokio::io::AsyncReadExt;

        let dir = std::env::temp_dir().join(format!("flowly_proxy_range_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let flac_path = dir.join("track.flac");
        let mut flac_data = b"fLaC\x00\x00\x00\x22".to_vec();
        flac_data.resize(4096, 0x7A);
        std::fs::write(&flac_path, &flac_data).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let p_clone = flac_path.to_string_lossy().to_string();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let (_, mut writer) = sock.split();
                serve_local_file(
                    &p_clone,
                    None,
                    Some("bytes=100-199"),
                    "Access-Control-Allow-Origin: *\r\n",
                    &mut writer,
                )
                .await;
            }
        });

        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        let split = resp.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let hdrs = String::from_utf8_lossy(&resp[..split]);
        let body = &resp[split + 4..];
        assert!(hdrs.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(hdrs.contains("Content-Type: audio/flac"));
        assert!(hdrs.contains("Content-Range: bytes 100-199/4096"));
        assert!(hdrs.contains("Accept-Ranges: bytes"));
        assert_eq!(body.len(), 100);
        assert_eq!(body, &flac_data[100..200]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
