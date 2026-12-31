// Проверка треков/артистов на ИИ-музыку через slopless.art
// (порт из yandex-music-client, desktop/src-tauri/src/commands/ai.rs).
// Flowly не знает ID артистов, поэтому артист-чек работает по доле ИИ-треков на странице артиста.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;

const SLOPLESS_API: &str = "https://slopless.art";
const AI_TRACK_THRESHOLD: f64 = 0.5;
// Параллельность запросов к slopless: большихflush'ей не должно быть (UI шлёт только видимые треки)
const MAX_PARALLEL: usize = 8;

#[derive(Serialize, Clone)]
pub struct AiTrackResult {
    pub id: String,
    pub ai: bool,
    pub score: Option<f64>,
}

fn track_cache() -> &'static Mutex<HashMap<String, AiTrackResult>> {
    static CACHE: OnceLock<Mutex<HashMap<String, AiTrackResult>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn shared_ai_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .pool_idle_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

async fn fetch_track(client: &reqwest::Client, id: &str) -> AiTrackResult {
    let url = format!("{SLOPLESS_API}/api/track/{id}");
    let score = async {
        let resp = client.get(&url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let v: serde_json::Value = resp.json().await.ok()?;
        Some(v.get("score").and_then(|x| x.as_f64()))
    }
    .await
    .flatten();

    AiTrackResult {
        id: id.to_string(),
        ai: score.map(|s| s > AI_TRACK_THRESHOLD).unwrap_or(false),
        score,
    }
}

/// Резервная загрузка базы цензуры на стороне Rust: вебвью может не отрезолвить
/// raw.githubusercontent.com (DNS/Zapret), reqwest — справляется
pub async fn censor_fetch_list() -> Result<serde_json::Value, String> {
    let client = shared_ai_client();
    let resp = client
        .get("https://raw.githubusercontent.com/Hazzz895/FckCensorData/refs/heads/main/list.json")
        .header("User-Agent", "Flowly")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(v.get("tracks")
        .cloned()
        .unwrap_or(serde_json::Value::Object(Default::default())))
}

pub async fn ai_check_tracks(ids: Vec<String>) -> Result<Vec<AiTrackResult>, String> {
    let client = shared_ai_client().clone();
    let mut out = Vec::with_capacity(ids.len());

    // Сначала отдаём из кэша всё, что есть; остальное — батчами с ограниченной параллельностью
    let mut missing: Vec<String> = Vec::new();
    for id in ids {
        if id.is_empty() {
            continue;
        }
        let cached = track_cache().lock().ok().and_then(|c| c.get(&id).cloned());
        match cached {
            Some(hit) => out.push(hit),
            None => missing.push(id),
        }
    }

    for chunk in missing.chunks(MAX_PARALLEL).map(|c| c.to_vec()) {
        let mut handles = Vec::with_capacity(chunk.len());
        for id in chunk {
            let client = client.clone();
            handles.push(tokio::spawn(async move {
                let res = fetch_track(&client, &id).await;
                if let Ok(mut c) = track_cache().lock() {
                    if c.len() >= 1500 {
                        c.clear();
                    }
                    c.insert(id.clone(), res.clone());
                }
                res
            }));
        }
        for handle in handles {
            if let Ok(res) = handle.await {
                out.push(res);
            }
        }
    }

    Ok(out)
}
