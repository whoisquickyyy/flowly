use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{SourceKind, Track};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsResponse {
    pub synced: bool,
    pub source: String,
    pub lines: Vec<LyricsLine>,
}

fn parse_lrc(lrc: &str) -> Vec<LyricsLine> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Парсим все [mm:ss.xx] теги в начале строки
        let mut rest = trimmed;
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                timestamps.push(ms);
            }
            rest = rest[end + 1..].trim_start();
        }
        let text = rest.trim().to_string();
        if text.is_empty() {
            // Пустые строки с валидным таймкодом = инструментальные паузы — нужны для
            // Apple Music-точек между строками; метатеги без таймкода отсеются ниже
            if !timestamps.is_empty() {
                for ts in timestamps {
                    lines.push(LyricsLine {
                        time_ms: Some(ts),
                        text: String::new(),
                    });
                }
            }
            continue;
        }
        if timestamps.is_empty() {
            // Пропускаем мета-теги типа [ar:...] [ti:...]
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                continue;
            }
            lines.push(LyricsLine {
                time_ms: None,
                text,
            });
        } else {
            for ts in timestamps {
                lines.push(LyricsLine {
                    time_ms: Some(ts),
                    text: text.clone(),
                });
            }
        }
    }
    lines.sort_by_key(|l| l.time_ms.unwrap_or(u64::MAX));
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (m_str, s_part) = tag.split_once(':')?;
    let mins: u64 = m_str.trim().parse().ok()?;
    let (s_str, ms_str) = match s_part.split_once('.') {
        Some((s, ms)) => (s, ms),
        None => (s_part, "0"),
    };
    let secs: u64 = s_str.trim().parse().ok()?;
    let ms_clean: String = ms_str.chars().take(3).collect();
    let ms_val: u64 = ms_clean.parse().unwrap_or(0);
    let ms = match ms_clean.len() {
        1 => ms_val * 100,
        2 => ms_val * 10,
        _ => ms_val,
    };
    Some(mins * 60_000 + secs * 1_000 + ms)
}

fn parse_plain(plain: &str) -> Vec<LyricsLine> {
    plain
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| LyricsLine {
            time_ms: None,
            text: l.to_string(),
        })
        .collect()
}

pub async fn fetch_lyrics(
    ym_client: &Client,
    ym_token: Option<&str>,
    mode: &str,
    track: &Track,
) -> LyricsResponse {
    let doh = crate::network::proxy::shared_doh();
    let lrc_client = Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(6))
        .http1_only()
        .tcp_nodelay(true)
        .dns_resolver(doh.clone())
        .user_agent("FlowlyMusicPlayer/0.1.0 (https://github.com/flowly)")
        .build()
        .unwrap_or_else(|_| Client::new());

    let primary_artist = track
        .artist
        .split(&[',', '&', '/'][..])
        .next()
        .unwrap_or(&track.artist)
        .trim()
        .to_string();

    // Порядок источников: auto → lrclib ∥ genius → Яндекс (фоллбэк, чтобы тексты
    // работали и при zapret без WARP, если lrclib/genius недоступны)
    match mode {
        "lrclib" => {
            if let Some(res) = lrclib_lyrics(&lrc_client, track, &primary_artist).await {
                return res;
            }
        }
        "genius" => {
            if let Some(res) = crate::genius::genius_lyrics(genius_client(doh), track.clone()).await {
                return res;
            }
        }
        "yandex" => {
            if let Some(res) = yandex_lyrics(ym_client, ym_token, track).await {
                return res;
            }
        }
        _ => {
            let genius_task =
                tokio::spawn(crate::genius::genius_lyrics(genius_client(doh), track.clone()));
            let ym_fut = yandex_lyrics(ym_client, ym_token, track);
            let (lrc_res, ym_res) = tokio::join!(
                lrclib_lyrics(&lrc_client, track, &primary_artist),
                ym_fut
            );
            if let Some(res) = lrc_res {
                return res;
            }
            if let Ok(Some(res)) = genius_task.await {
                return res;
            }
            if let Some(res) = ym_res {
                return res;
            }
        }
    }

    LyricsResponse {
        synced: false,
        source: "Не найдено".into(),
        lines: Vec::new(),
    }
}

fn genius_client(doh: std::sync::Arc<crate::network::doh::DohResolver>) -> Client {
    Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(6))
        .http1_only()
        .tcp_nodelay(true)
        .dns_resolver(doh)
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
        )
        .build()
        .unwrap_or_else(|_| Client::new())
}

async fn lrclib_lyrics(
    lrc_client: &Client,
    track: &Track,
    primary_artist: &str,
) -> Option<LyricsResponse> {
    // 1. LRCLIB exact match
    if let Ok(resp) = lrc_client
        .get("https://lrclib.net/api/get")
        .query(&[
            ("artist_name", primary_artist),
            ("track_name", track.title.as_str()),
            ("album_name", track.album.as_str()),
            ("duration", &track.duration.to_string()),
        ])
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some(synced) = json["syncedLyrics"].as_str().filter(|s| !s.trim().is_empty()) {
                    let lines = parse_lrc(synced);
                    if !lines.is_empty() {
                        return Some(LyricsResponse {
                            synced: true,
                            source: "LRCLIB".into(),
                            lines,
                        });
                    }
                }
                if let Some(plain) = json["plainLyrics"].as_str().filter(|s| !s.trim().is_empty()) {
                    let lines = parse_plain(plain);
                    if !lines.is_empty() {
                        return Some(LyricsResponse {
                            synced: false,
                            source: "LRCLIB".into(),
                            lines,
                        });
                    }
                }
            }
        }
    }

    // 2. LRCLIB search fallback
    let search_q = format!("{} {}", primary_artist, track.title);
    if let Ok(resp) = lrc_client
        .get("https://lrclib.net/api/search")
        .query(&[("q", search_q.as_str())])
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(arr) = resp.json::<Vec<Value>>().await {
                if let Some(best_synced) = arr
                    .iter()
                    .find(|item| item["syncedLyrics"].as_str().map(|s| !s.trim().is_empty()).unwrap_or(false))
                {
                    if let Some(s) = best_synced["syncedLyrics"].as_str() {
                        let lines = parse_lrc(s);
                        if !lines.is_empty() {
                            return Some(LyricsResponse {
                                synced: true,
                                source: "LRCLIB".into(),
                                lines,
                            });
                        }
                    }
                }
                if let Some(best_plain) = arr
                    .iter()
                    .find(|item| item["plainLyrics"].as_str().map(|s| !s.trim().is_empty()).unwrap_or(false))
                {
                    if let Some(p) = best_plain["plainLyrics"].as_str() {
                        let lines = parse_plain(p);
                        if !lines.is_empty() {
                            return Some(LyricsResponse {
                                synced: false,
                                source: "LRCLIB".into(),
                                lines,
                            });
                        }
                    }
                }
            }
        }
    }

    None
}

async fn yandex_lyrics(
    ym_client: &Client,
    ym_token: Option<&str>,
    track: &Track,
) -> Option<LyricsResponse> {
    if track.source != SourceKind::Yandex {
        return None;
    }
    let tok = ym_token?;
    let raw_id = track.id.strip_prefix("ym:").unwrap_or(&track.id);
    let resp = ym_client
        .get(format!(
            "https://api.music.yandex.net/tracks/{}/supplement",
            raw_id
        ))
        .header("Authorization", format!("OAuth {}", tok))
        .send()
        .await
        .ok()?;
    let json = resp.json::<Value>().await.ok()?;
    let full = json["result"]["lyrics"]["fullLyrics"]
        .as_str()
        .filter(|s| !s.trim().is_empty())?;
    let lines = parse_plain(full);
    if lines.is_empty() {
        return None;
    }
    Some(LyricsResponse {
        synced: false,
        source: "Яндекс".into(),
        lines,
    })
}
