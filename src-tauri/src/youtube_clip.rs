use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipInfo {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_sec: u64,
    pub stream_url: String,
    pub youtube_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedClipEntry {
    video_id: Option<String>,
    title: String,
    channel: String,
    duration_sec: u64,
    raw_stream_url: Option<String>,
    stream_expires_at: u64,
    checked_at: u64,
}

static DOWNLOAD_LOCK: OnceCell<Mutex<()>> = OnceCell::const_new();
static CACHE_LOCK: OnceCell<Mutex<HashMap<String, CachedClipEntry>>> = OnceCell::const_new();

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn cache_file(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("clips_cache.json")
}

async fn load_cache(app_data_dir: &Path) -> &'static Mutex<HashMap<String, CachedClipEntry>> {
    CACHE_LOCK
        .get_or_init(|| async {
            let path = cache_file(app_data_dir);
            let map = tokio::fs::read_to_string(&path)
                .await
                .ok()
                .and_then(|s| serde_json::from_str::<HashMap<String, CachedClipEntry>>(&s).ok())
                .unwrap_or_default();
            Mutex::new(map)
        })
        .await
}

async fn save_cache(app_data_dir: &Path, map: &HashMap<String, CachedClipEntry>) {
    if let Ok(json) = serde_json::to_string(map) {
        let _ = tokio::fs::write(cache_file(app_data_dir), json).await;
    }
}

fn new_hidden_cmd(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn bin_path_in_data(app_data_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        app_data_dir.join("bin").join("yt-dlp.exe")
    }
    #[cfg(not(windows))]
    {
        app_data_dir.join("bin").join("yt-dlp")
    }
}

pub async fn find_yt_dlp(app_data_dir: &Path) -> Option<PathBuf> {
    let local = bin_path_in_data(app_data_dir);
    if local.exists() {
        return Some(local);
    }
    let sys_name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let ok = new_hidden_cmd(Path::new(sys_name))
        .arg("--version")
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false);
    if ok {
        Some(PathBuf::from(sys_name))
    } else {
        None
    }
}

pub async fn ensure_yt_dlp(app_data_dir: &Path) -> Result<PathBuf, String> {
    if let Some(p) = find_yt_dlp(app_data_dir).await {
        return Ok(p);
    }

    let lock = DOWNLOAD_LOCK.get_or_init(|| async { Mutex::new(()) }).await;
    let _guard = lock.lock().await;

    if let Some(p) = find_yt_dlp(app_data_dir).await {
        return Ok(p);
    }

    let target = bin_path_in_data(app_data_dir);
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Не удалось создать папку для yt-dlp: {}", e))?;
    }

    let download_url = if cfg!(windows) {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent("Flowly-Music/1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Не удалось скачать yt-dlp: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Ошибка загрузки yt-dlp: {}", e))?;

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Ошибка чтения yt-dlp: {}", e))?;

    if bytes.len() < 1_000_000 {
        return Err("Скачанный файл yt-dlp слишком мал".into());
    }

    let tmp = target.with_extension("part");
    tokio::fs::write(&tmp, &bytes)
        .await
        .map_err(|e| format!("Не удалось сохранить yt-dlp: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    tokio::fs::rename(&tmp, &target)
        .await
        .map_err(|e| format!("Не удалось переименовать yt-dlp: {}", e))?;

    Ok(target)
}

#[derive(Debug, Deserialize)]
struct YtSearchEntry {
    id: Option<String>,
    title: Option<String>,
    channel: Option<String>,
    uploader: Option<String>,
    duration: Option<f64>,
}

fn score_candidate(entry: &YtSearchEntry, artist: &str, track_title: &str, track_dur: u64) -> i32 {
    let title = entry.title.as_deref().unwrap_or("").to_lowercase();
    let channel = entry
        .channel
        .as_deref()
        .or(entry.uploader.as_deref())
        .unwrap_or("")
        .to_lowercase();
    let track_l = track_title.to_lowercase();
    let artist_l = artist.to_lowercase();
    let dur = entry.duration.unwrap_or(0.0).round() as u64;

    if title.contains("#shorts") || (dur > 0 && (dur < 45 || dur > 600)) {
        return -10_000;
    }

    let mut score: i32 = 0;
    if title.contains("official video")
        || title.contains("official music video")
        || title.contains("официальный клип")
        || title.contains("клип")
    {
        score += 45;
    } else if title.contains("music video") || title.contains(" m/v") || title.contains(" mv") {
        score += 25;
    }

    if channel.contains("vevo") || (!artist_l.is_empty() && channel.contains(&artist_l)) {
        score += 20;
    }

    for bad in [
        "lyrics",
        "lyric video",
        "audio",
        "slowed",
        "reverb",
        "nightcore",
        "8d",
        "reaction",
        "реакция",
        "karaoke",
        "караоке",
        "cover",
        "кавер",
        "live",
        "concert",
        "концерт",
    ] {
        if title.contains(bad) && !track_l.contains(bad) {
            score -= 35;
        }
    }

    if track_dur > 0 && dur > 0 {
        let diff = track_dur.abs_diff(dur) as i32;
        if diff <= 12 {
            score += 25;
        } else if diff <= 40 {
            score += 10;
        } else {
            score -= diff / 3;
        }
    }

    score
}

async fn resolve_stream_url(yt_dlp: &Path, video_id: &str) -> Result<String, String> {
    let url = format!("https://www.youtube.com/watch?v={}", video_id);
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        new_hidden_cmd(yt_dlp)
            .args([
                "-f",
                "bestvideo[height<=720][ext=mp4]/best[height<=720][ext=mp4]/bestvideo[height<=720]/best[height<=720]",
                "--no-playlist",
                "--no-warnings",
                "-g",
                &url,
            ])
            .output(),
    )
    .await
    .map_err(|_| "Таймаут получения видеопотока".to_string())?
    .map_err(|e| format!("Ошибка запуска yt-dlp: {}", e))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("yt-dlp не смог получить поток: {}", err.trim()));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stream = stdout
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("http"))
        .ok_or_else(|| "Пустой поток от yt-dlp".to_string())?;

    Ok(stream.to_string())
}

async fn search_best_video(
    yt_dlp: &Path,
    artist: &str,
    title: &str,
    duration_sec: u64,
) -> Result<Option<(String, String, String, u64)>, String> {
    let query = format!("ytsearch5:{} - {} official video", artist, title);
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        new_hidden_cmd(yt_dlp)
            .args(["--dump-json", "--flat-playlist", "--no-warnings", &query])
            .output(),
    )
    .await
    .map_err(|_| "Таймаут поиска клипа на YouTube".to_string())?
    .map_err(|e| format!("Ошибка запуска yt-dlp: {}", e))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Ошибка поиска клипа: {}", err.trim()));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut best: Option<(i32, YtSearchEntry)> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<YtSearchEntry>(line) else {
            continue;
        };
        if entry.id.as_deref().unwrap_or("").is_empty() {
            continue;
        }
        let sc = score_candidate(&entry, artist, title, duration_sec);
        if sc <= -5_000 {
            continue;
        }
        if best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
            best = Some((sc, entry));
        }
    }

    let Some((_, winner)) = best else {
        return Ok(None);
    };
    let vid = winner.id.unwrap_or_default();
    let vtitle = winner.title.unwrap_or_else(|| title.to_string());
    let channel = winner.channel.or(winner.uploader).unwrap_or_default();
    let dur = winner.duration.unwrap_or(0.0).round() as u64;
    Ok(Some((vid, vtitle, channel, dur)))
}

fn wrap_proxy_url(proxy_port: u16, raw_stream_url: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(raw_stream_url.as_bytes()).collect();
    format!("http://127.0.0.1:{}/?url={}&source=video", proxy_port, encoded)
}

pub async fn find_and_resolve_clip(
    app_data_dir: &Path,
    proxy_port: u16,
    track_id: &str,
    artist: &str,
    title: &str,
    duration_sec: u64,
    force: bool,
) -> Result<Option<ClipInfo>, String> {
    let now = now_unix();
    let cache = load_cache(app_data_dir).await;

    let cached_video_id: Option<(String, String, String, u64)> = {
        let map = cache.lock().await;
        if !force {
            if let Some(entry) = map.get(track_id) {
                match &entry.video_id {
                    None => {
                        if now.saturating_sub(entry.checked_at) < 24 * 3600 {
                            return Ok(None);
                        }
                        None
                    }
                    Some(vid) => {
                        if let Some(ref raw) = entry.raw_stream_url {
                            if entry.stream_expires_at > now + 120 {
                                return Ok(Some(ClipInfo {
                                    video_id: vid.clone(),
                                    title: entry.title.clone(),
                                    channel: entry.channel.clone(),
                                    duration_sec: entry.duration_sec,
                                    stream_url: wrap_proxy_url(proxy_port, raw),
                                    youtube_url: format!("https://www.youtube.com/watch?v={}", vid),
                                }));
                            }
                        }
                        Some((
                            vid.clone(),
                            entry.title.clone(),
                            entry.channel.clone(),
                            entry.duration_sec,
                        ))
                    }
                }
            } else {
                None
            }
        } else {
            None
        }
    };

    let yt_dlp = ensure_yt_dlp(app_data_dir).await?;

    let (vid, vtitle, channel, dur) = if let Some(cached) = cached_video_id {
        cached
    } else {
        match search_best_video(&yt_dlp, artist, title, duration_sec).await? {
            Some(found) => found,
            None => {
                let mut map = cache.lock().await;
                map.insert(
                    track_id.to_string(),
                    CachedClipEntry {
                        video_id: None,
                        title: String::new(),
                        channel: String::new(),
                        duration_sec: 0,
                        raw_stream_url: None,
                        stream_expires_at: 0,
                        checked_at: now,
                    },
                );
                save_cache(app_data_dir, &map).await;
                return Ok(None);
            }
        }
    };

    let raw_stream = resolve_stream_url(&yt_dlp, &vid).await?;
    {
        let mut map = cache.lock().await;
        map.insert(
            track_id.to_string(),
            CachedClipEntry {
                video_id: Some(vid.clone()),
                title: vtitle.clone(),
                channel: channel.clone(),
                duration_sec: dur,
                raw_stream_url: Some(raw_stream.clone()),
                stream_expires_at: now + 3 * 3600,
                checked_at: now,
            },
        );
        save_cache(app_data_dir, &map).await;
    }

    Ok(Some(ClipInfo {
        stream_url: wrap_proxy_url(proxy_port, &raw_stream),
        youtube_url: format!("https://www.youtube.com/watch?v={}", vid),
        video_id: vid,
        title: vtitle,
        channel,
        duration_sec: dur,
    }))
}
