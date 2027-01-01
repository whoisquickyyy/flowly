use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;

use crate::models::{
    AuthStatus, Playlist, ProviderCapabilities, ProxyConfig, SourceKind, Track,
};
use crate::network::proxy::build_client;
use crate::providers::{MusicProvider, ProviderError};

#[derive(Clone)]
pub struct SoundCloudProvider {
    proxy: ProxyConfig,
    client: Client,
    oauth_token: Option<String>,
    client_id: Option<String>,
    account_name: Option<String>,
    auto_client_id: std::sync::Arc<tokio::sync::RwLock<Option<String>>>,
    auto_fail_until: std::sync::Arc<std::sync::atomic::AtomicU64>,
    bypass_worker: std::sync::Arc<std::sync::atomic::AtomicBool>,
    wave_seen: std::collections::HashSet<String>,
    wave_seeds: Vec<String>,
}

impl SoundCloudProvider {
    pub fn new(
        proxy: ProxyConfig,
        oauth_token: Option<String>,
        client_id: Option<String>,
        account_name: Option<String>,
    ) -> Self {
        let client = build_client(&proxy).unwrap_or_else(|_| Client::new());
        Self {
            proxy,
            client,
            oauth_token,
            client_id,
            account_name,
            auto_client_id: std::sync::Arc::new(tokio::sync::RwLock::new(None)),
            auto_fail_until: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            bypass_worker: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            wave_seen: std::collections::HashSet::new(),
            wave_seeds: Vec::new(),
        }
    }

    pub fn set_wave_seeds(&mut self, seeds: Vec<String>) {
        self.wave_seeds = seeds;
        self.wave_seen.clear();
    }

    pub fn reset_wave_session(&mut self) {
        self.wave_seeds.clear();
        self.wave_seen.clear();
    }

    pub fn wave_seeds_snapshot(&self) -> Vec<String> {
        self.wave_seeds.clone()
    }

    pub fn take_wave_seen(&mut self) -> std::collections::HashSet<String> {
        std::mem::take(&mut self.wave_seen)
    }

    pub fn replace_wave_seen(&mut self, seen: std::collections::HashSet<String>) {
        self.wave_seen = seen;
    }

    pub fn sc_endpoint(&self, target: &str) -> String {
        if self.bypass_worker.load(std::sync::atomic::Ordering::Relaxed) {
            return target.to_string();
        }
        super::wrap_sc_url(&self.proxy.mode, target)
    }

    /// Выполняет GET-запрос; если в режиме Direct воркер sc-proxy вернул 403/ошибку,
    /// автоматически пробует прямой запрос (например, через WARP/VPN) и запоминает обход.
    async fn sc_get_with_fallback(
        &self,
        url: &str,
        auth_header: Option<&str>,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let apply_headers = |mut req: reqwest::RequestBuilder| -> reqwest::RequestBuilder {
            if let Some(auth) = auth_header {
                req = req.header("Authorization", auth);
            }
            req.header("Accept", "application/json")
                .header("Origin", "https://soundcloud.com")
                .header("Referer", "https://soundcloud.com/")
                .header(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0 Safari/537.36",
                )
        };

        let endpoint = self.sc_endpoint(url);
        let first = apply_headers(self.client.get(&endpoint)).send().await;
        if endpoint == url {
            return first;
        }
        let should_fallback = match &first {
            Ok(resp) => {
                let s = resp.status();
                s == reqwest::StatusCode::FORBIDDEN || s.is_server_error()
            }
            Err(_) => true,
        };
        if should_fallback {
            if let Ok(direct_resp) = apply_headers(self.client.get(url)).send().await {
                if direct_resp.status().is_success() {
                    self.bypass_worker.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                return Ok(direct_resp);
            }
        }
        first
    }

    pub async fn resolve_public_client_id(&self) -> Option<String> {
        self.resolve_public_client_id_inner().await
    }

    async fn resolve_public_client_id_inner(&self) -> Option<String> {
        if let Some(ref cid) = self.client_id {
            return Some(cid.clone());
        }
        if let Some(ref cached) = *self.auto_client_id.read().await {
            return Some(cached.clone());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if self.auto_fail_until.load(std::sync::atomic::Ordering::Relaxed) > now {
            return None;
        }

        let html = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            async {
                self.sc_get_with_fallback("https://soundcloud.com", None)
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?
                    .text()
                    .await
                    .ok()
            },
        )
        .await
        .ok()
        .flatten();

        let Some(html) = html else {
            self.auto_fail_until.store(now + 180, std::sync::atomic::Ordering::Relaxed);
            return None;
        };

        let mut script_urls = Vec::new();
        let mut rest = html.as_str();
        while let Some(pos) = rest.find("https://a-v2.sndcdn.com/assets/") {
            let sub = &rest[pos..];
            if let Some(end) = sub.find('"') {
                let candidate = &sub[..end];
                if candidate.ends_with(".js") {
                    script_urls.push(candidate.to_string());
                }
                rest = &sub[end..];
            } else {
                break;
            }
        }

        for js_url in script_urls.into_iter().rev().take(12) {
            let Ok(Ok(resp)) = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                self.sc_get_with_fallback(&js_url, None),
            )
            .await
            else {
                continue;
            };
            let Ok(js) = resp.text().await else {
                continue;
            };
            for needle in ["client_id:\"", "client_id=\"", "client_id:'", "client_id:'"] {
                if let Some(idx) = js.find(needle) {
                    let after = &js[idx + needle.len()..];
                    let quote = if needle.ends_with('\'') { '\'' } else { '"' };
                    if let Some(q) = after.find(quote) {
                        let cid = after[..q].trim();
                        if cid.len() >= 20 && cid.len() <= 48 && cid.chars().all(|c| c.is_ascii_alphanumeric()) {
                            *self.auto_client_id.write().await = Some(cid.to_string());
                            return Some(cid.to_string());
                        }
                    }
                }
            }
        }

        self.auto_fail_until.store(now + 180, std::sync::atomic::Ordering::Relaxed);
        None
    }

    pub fn set_credentials(
        &mut self,
        oauth_token: Option<String>,
        client_id: Option<String>,
        account_name: Option<String>,
    ) {
        self.oauth_token = oauth_token;
        self.client_id = client_id;
        self.account_name = account_name;
    }

    pub async fn verify_credentials(
        &mut self,
        oauth_token: Option<String>,
        client_id: Option<String>,
    ) -> Result<String, ProviderError> {
        if let Some(ref tok) = oauth_token {
            // Сначала проверяем официальный OAuth 2.1 эндпоинт (Bearer), затем fallback на api-v2 (OAuth)
            let mut me_json: Option<Value> = None;
            let mut last_err: Option<ProviderError> = None;
            let mut saw_403 = false;
            let mut saw_401 = false;
            let cid = match client_id {
                Some(ref c) if !c.trim().is_empty() => Some(c.clone()),
                _ => self.resolve_public_client_id().await,
            };

            let v2_me = match cid {
                Some(ref c) => format!("https://api-v2.soundcloud.com/me?client_id={}", c),
                None => "https://api-v2.soundcloud.com/me".to_string(),
            };

            for (url, auth_val) in [
                ("https://api.soundcloud.com/me", format!("Bearer {}", tok)),
                ("https://api.soundcloud.com/me", format!("OAuth {}", tok)),
                (v2_me.as_str(), format!("OAuth {}", tok)),
                (v2_me.as_str(), format!("Bearer {}", tok)),
            ] {
                let endpoint = self.sc_endpoint(url);
                let mut attempts = vec![(endpoint.clone(), false)];
                if endpoint != url {
                    attempts.push((url.to_string(), true));
                }
                for (req_url, is_direct_fallback) in attempts {
                    match self
                        .client
                        .get(&req_url)
                        .header("Authorization", &auth_val)
                        .header("Accept", "application/json")
                        .header("Origin", "https://soundcloud.com")
                        .header("Referer", "https://soundcloud.com/")
                        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0 Safari/537.36")
                        .send()
                        .await
                    {
                        Ok(resp) => {
                            let status = resp.status();
                            if status == reqwest::StatusCode::FORBIDDEN {
                                saw_403 = true;
                            } else if status == reqwest::StatusCode::UNAUTHORIZED {
                                saw_401 = true;
                            }
                            match resp.error_for_status() {
                                Ok(ok_r) => match ok_r.json::<Value>().await {
                                    Ok(j) => {
                                        if is_direct_fallback {
                                            self.bypass_worker.store(true, std::sync::atomic::Ordering::Relaxed);
                                        }
                                        me_json = Some(j);
                                        break;
                                    }
                                    Err(e) => last_err = Some(e.into()),
                                },
                                Err(e) => last_err = Some(e.into()),
                            }
                        }
                        Err(e) => last_err = Some(e.into()),
                    }
                }
                if me_json.is_some() {
                    break;
                }
            }

            if me_json.is_none() && saw_403 && !saw_401 && !tok.trim().is_empty() {
                // IP воркера или WARP попал под DataDome 403 на /me, но токен не получил 401 — не блокируем вход
                self.bypass_worker.store(true, std::sync::atomic::Ordering::Relaxed);
                self.oauth_token = oauth_token;
                if client_id.is_some() {
                    self.client_id = client_id;
                } else if self.client_id.is_none() {
                    self.client_id = cid;
                }
                self.account_name = Some("SoundCloud User".to_string());
                return Ok("SoundCloud User".to_string());
            }

            let json = match me_json {
                Some(j) => j,
                None => return Err(last_err.unwrap_or(ProviderError::Unauthorized)),
            };

            let name = json["username"]
                .as_str()
                .unwrap_or("SoundCloud User")
                .to_string();
            self.oauth_token = oauth_token;
            self.client_id = client_id;
            self.account_name = Some(name.clone());
            return Ok(name);
        }

        if let Some(ref cid) = client_id {
            self.client
                .get(self.sc_endpoint("https://api-v2.soundcloud.com/search/tracks"))
                .query(&[("q", "ambient"), ("limit", "1"), ("client_id", cid.as_str())])
                .send()
                .await?
                .error_for_status()?;
            self.client_id = client_id;
            self.account_name = Some("SoundCloud Client".to_string());
            return Ok("SoundCloud Client".to_string());
        }

        Err(ProviderError::Unauthorized)
    }

    fn parse_track(t: &Value) -> Option<Track> {
        let id = t["id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| t["id"].as_str().map(String::from))?;
        let title = t["title"].as_str()?.to_string();
        let artist = t["user"]["username"]
            .as_str()
            .unwrap_or("SoundCloud Artist")
            .to_string();

        let artwork = t["artwork_url"]
            .as_str()
            .map(|u| u.replace("-large.", "-t500x500."))
            .or_else(|| t["user"]["avatar_url"].as_str().map(String::from))
            .unwrap_or_else(|| {
                crate::models::DEFAULT_ARTWORK_SVG.to_string()
            });

        let duration = (t["duration"].as_u64().unwrap_or(0) / 1000) as u32;
        let genre = t["genre"].as_str().filter(|s| !s.is_empty()).map(String::from);
        let release_year = t["created_at"]
            .as_str()
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<u16>().ok());

        let external_url = t["permalink_url"]
            .as_str()
            .unwrap_or("https://soundcloud.com")
            .to_string();

        Some(Track {
            id: format!("sc:{}", id),
            title,
            artist,
            album: "SoundCloud".to_string(),
            artwork,
            duration,
            source: SourceKind::SoundCloud,
            genre,
            release_year,
            playback_url: None,
            external_url,
            audio_quality: Some("MP3 128-256 kbps".to_string()),
            rating: None,
            accent_color: "#f97316".to_string(),
            background_video_url: None,
            version: None,
            disc: None,
        })
    }

    async fn resolve_user_id(&self) -> Option<u64> {
        if let Some(ref tok) = self.oauth_token {
            // 1) SoundCloud OAuth токен формата 2-<app_id>-<user_id>-<hash>
            if let Some(uid_str) = tok.split('-').nth(2) {
                if let Ok(uid) = uid_str.parse::<u64>() {
                    if uid > 0 {
                        return Some(uid);
                    }
                }
            }
            // 2) JWT-токен (OAuth 2.1): достаём sub / user_id из payload
            if let Some(payload_b64) = tok.split('.').nth(1) {
                use base64::Engine;
                if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload_b64) {
                    if let Ok(j) = serde_json::from_slice::<Value>(&bytes) {
                        if let Some(uid) = j["sub"]
                            .as_u64()
                            .or_else(|| j["sub"].as_str().and_then(|s| s.parse::<u64>().ok()))
                            .or_else(|| j["user_id"].as_u64())
                        {
                            if uid > 0 {
                                return Some(uid);
                            }
                        }
                    }
                }
            }
        }
        let name = self.account_name.as_deref()?.trim();
        if name.is_empty() || name == "SoundCloud User" || name == "SoundCloud Client" {
            return None;
        }
        let cid = self.resolve_public_client_id().await?;
        let profile_url = format!("https://soundcloud.com/{}", name);
        let resolve_url = format!(
            "https://api-v2.soundcloud.com/resolve?url={}&client_id={}",
            url::form_urlencoded::byte_serialize(profile_url.as_bytes()).collect::<String>(),
            cid
        );
        if let Ok(resp) = self.sc_get_with_fallback(&resolve_url, None).await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(uid) = json["id"].as_u64() {
                        return Some(uid);
                    }
                }
            }
        }
        let search_url = format!(
            "https://api-v2.soundcloud.com/search/users?q={}&limit=1&client_id={}",
            url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>(),
            cid
        );
        if let Ok(resp) = self.sc_get_with_fallback(&search_url, None).await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(uid) = json["collection"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|u| u["id"].as_u64())
                    {
                        return Some(uid);
                    }
                }
            }
        }
        None
    }

    pub async fn fetch_liked_tracks(&self) -> Result<Vec<Track>, ProviderError> {
        if let Some(ref tok) = self.oauth_token {
            // 1. Официальный OAuth 2.1 эндпоинт /me/likes/tracks и /me/favorites (Bearer, с пагинацией до 3 страниц)
            for base_url in [
                "https://api.soundcloud.com/me/likes/tracks?limit=100&linked_partitioning=1",
                "https://api.soundcloud.com/me/favorites?limit=100&linked_partitioning=1",
            ] {
                let mut collected: Vec<Track> = Vec::new();
                let mut next_url: Option<String> = Some(base_url.to_string());
                for _ in 0..3 {
                    let Some(cur_url) = next_url.take() else { break };
                    let Ok(resp) = self
                        .sc_get_with_fallback(&cur_url, Some(&format!("Bearer {}", tok)))
                        .await
                    else {
                        break;
                    };
                    let Ok(ok_r) = resp.error_for_status() else { break };
                    let Ok(json) = ok_r.json::<Value>().await else { break };
                    let arr_opt = json.as_array().or_else(|| json["collection"].as_array());
                    if let Some(arr) = arr_opt {
                        for item in arr {
                            let tr = if item["track"].is_object() {
                                Self::parse_track(&item["track"])
                            } else {
                                Self::parse_track(item)
                            };
                            if let Some(t) = tr {
                                collected.push(t);
                            }
                        }
                    }
                    next_url = json["next_href"].as_str().map(String::from);
                }
                if !collected.is_empty() {
                    return Ok(collected);
                }
            }

            // 2. Попытка через v2 /me/track_likes (для cookie/OAuth токенов)
            let v2_likes_url = if let Some(ref cid) = self.client_id {
                format!("https://api-v2.soundcloud.com/me/track_likes?limit=50&client_id={}", cid)
            } else {
                "https://api-v2.soundcloud.com/me/track_likes?limit=50".to_string()
            };
            let req = self
                .client
                .get(self.sc_endpoint(&v2_likes_url))
                .header("Authorization", format!("OAuth {}", tok));
            if let Ok(resp) = req.send().await {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        let tracks: Vec<Track> = json["collection"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|item| {
                                        if item["track"].is_object() {
                                            Self::parse_track(&item["track"])
                                        } else {
                                            Self::parse_track(item)
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if !tracks.is_empty() {
                            return Ok(tracks);
                        }
                    }
                }
            }

            // 2. Fallback через v1 /me/favorites (работает только с OAuth токеном без client_id)
            if let Ok(resp) = self
                .client
                .get(self.sc_endpoint("https://api.soundcloud.com/me/favorites"))
                .query(&[("limit", "50")])
                .header("Authorization", format!("OAuth {}", tok))
                .send()
                .await
            {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        let arr_opt = json.as_array().or_else(|| json["collection"].as_array());
                        if let Some(arr) = arr_opt {
                            let tracks: Vec<Track> = arr.iter().filter_map(Self::parse_track).collect();
                            if !tracks.is_empty() {
                                return Ok(tracks);
                            }
                        }
                    }
                }
            }

            // 3. Fallback через публичный /users/{user_id}/track_likes (как на сайте soundcloud.com)
            if let (Some(uid), Some(cid)) = (self.resolve_user_id().await, self.resolve_public_client_id().await) {
                let mut collected: Vec<Track> = Vec::new();
                let mut next_url: Option<String> = Some(format!(
                    "https://api-v2.soundcloud.com/users/{}/track_likes?client_id={}&limit=100&linked_partitioning=1",
                    uid, cid
                ));
                for _ in 0..3 {
                    let Some(cur_url) = next_url.take() else { break };
                    let Ok(resp) = self.sc_get_with_fallback(&cur_url, None).await else {
                        break;
                    };
                    let Ok(ok_r) = resp.error_for_status() else { break };
                    let Ok(json) = ok_r.json::<Value>().await else { break };
                    if let Some(arr) = json["collection"].as_array() {
                        for item in arr {
                            let tr = if item["track"].is_object() {
                                Self::parse_track(&item["track"])
                            } else {
                                Self::parse_track(item)
                            };
                            if let Some(t) = tr {
                                collected.push(t);
                            }
                        }
                    }
                    next_url = json["next_href"].as_str().map(|u| {
                        if u.contains("client_id=") {
                            u.to_string()
                        } else if u.contains('?') {
                            format!("{}&client_id={}", u, cid)
                        } else {
                            format!("{}?client_id={}", u, cid)
                        }
                    });
                }
                if !collected.is_empty() {
                    return Ok(collected);
                }
            }

            // 4. Fallback через v2 /me/play-history/tracks (работает только с OAuth токеном)
            if let Ok(resp) = self
                .client
                .get(self.sc_endpoint("https://api-v2.soundcloud.com/me/play-history/tracks"))
                .query(&[("limit", "40")])
                .header("Authorization", format!("OAuth {}", tok))
                .send()
                .await
            {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        let tracks: Vec<Track> = json["collection"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|item| Self::parse_track(&item["track"]))
                                    .collect()
                            })
                            .unwrap_or_default();
                        if !tracks.is_empty() {
                            return Ok(tracks);
                        }
                    }
                }
            }
        }

        if let Some(ref cid) = self.client_id {
            let resp = self
                .client
                .get(self.sc_endpoint("https://api-v2.soundcloud.com/charts"))
                .query(&[
                    ("kind", "top"),
                    ("genre", "soundcloud:genres:all-music"),
                    ("limit", "30"),
                    ("client_id", cid.as_str()),
                ])
                .send()
                .await?
                .error_for_status()?;
            let json: Value = resp.json().await?;
            return Ok(json["collection"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| Self::parse_track(&item["track"]))
                        .collect()
                })
                .unwrap_or_default());
        }

        Err(ProviderError::Unauthorized)
    }

    async fn fetch_related_for_seed(
        &self,
        seed_id: &str,
        limit: &str,
        cid: Option<&str>,
    ) -> Vec<Track> {
        let Some(c) = cid else { return Vec::new(); };
        let raw_id = seed_id.trim_start_matches("sc:");
        let url = format!(
            "https://api-v2.soundcloud.com/tracks/{}/related?limit={}&client_id={}",
            raw_id, limit, c
        );
        if let Ok(resp) = self.sc_get_with_fallback(&url, None).await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(arr) = json["collection"].as_array() {
                        return arr.iter().filter_map(Self::parse_track).collect();
                    }
                }
            }
        }
        Vec::new()
    }

    async fn fetch_genre_chart_tracks(&self, genre_slug: &str, cid: Option<&str>) -> Vec<Track> {
        let Some(c) = cid else { return Vec::new(); };
        // 1. Пробуем чарты жанра
        let chart_url = format!(
            "https://api-v2.soundcloud.com/charts?kind=top&genre=soundcloud%3Agenres%3A{}&limit=25&client_id={}",
            genre_slug, c
        );
        if let Ok(resp) = self.sc_get_with_fallback(&chart_url, None).await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(arr) = json["collection"].as_array() {
                        let parsed: Vec<Track> = arr
                            .iter()
                            .filter_map(|item| Self::parse_track(&item["track"]))
                            .collect();
                        if !parsed.is_empty() {
                            return parsed;
                        }
                    }
                }
            }
        }
        // 2. Надёжный фолбэк: поиск треков по жанру/тегу
        let q: String = url::form_urlencoded::byte_serialize(genre_slug.as_bytes()).collect();
        let search_url = format!(
            "https://api-v2.soundcloud.com/search/tracks?q={}&filter.genre_or_tag={}&limit=25&client_id={}",
            q, q, c
        );
        if let Ok(resp) = self.sc_get_with_fallback(&search_url, None).await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(arr) = json["collection"].as_array() {
                        return arr.iter().filter_map(Self::parse_track).collect();
                    }
                }
            }
        }
        Vec::new()
    }

    /// Умная SoundWave-генерация для SoundCloud:
    /// - режимы `sc:mode:from-track:<id>` и `sc:mode:from-artist:<id>` (как в SoundCloud-Desktop)
    /// - фильтр по жанрам `sc:genre:<slug>` (чарты + буст совпадений)
    /// - `sc:hide_listened` + stateful-курсор `wave_seen`, чтобы пачки не повторялись
    /// - ранжирование по весам фидбэка `wave_weights` (артист / жанр)
    pub async fn fetch_wave_tracks_with_options(
        &mut self,
        exclude_ids: &std::collections::HashSet<String>,
        weights: &std::collections::HashMap<String, f32>,
    ) -> Result<Vec<Track>, ProviderError> {
        use rand::seq::SliceRandom;
        use rand::Rng;

        let cid = self.resolve_public_client_id_inner().await;
        let mut from_track: Option<String> = None;
        let mut from_artist: Option<String> = None;
        let mut genres: Vec<String> = Vec::new();
        let mut hide_listened = false;

        for s in &self.wave_seeds {
            if let Some(id) = s.strip_prefix("sc:mode:from-track:") {
                if !id.is_empty() {
                    from_track = Some(id.to_string());
                }
            } else if let Some(id) = s.strip_prefix("sc:mode:from-artist:") {
                if !id.is_empty() {
                    from_artist = Some(id.to_string());
                }
            } else if let Some(g) = s.strip_prefix("sc:genre:") {
                if !g.is_empty() {
                    genres.push(g.to_lowercase());
                }
            } else if s == "sc:hide_listened" {
                hide_listened = true;
            }
        }

        let mut pool: Vec<Track> = Vec::new();
        let mut seen_local: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut base_ids: std::collections::HashSet<String> = std::collections::HashSet::new();

        let push_candidate = |t: Track, pool: &mut Vec<Track>, seen: &mut std::collections::HashSet<String>| {
            if exclude_ids.contains(&t.id) {
                return;
            }
            if hide_listened && self.wave_seen.contains(&t.id) {
                return;
            }
            if !hide_listened && self.wave_seen.contains(&t.id) {
                return;
            }
            if seen.insert(t.id.clone()) {
                pool.push(t);
            }
        };

        if let Some(ref tid) = from_track {
            let related = self.fetch_related_for_seed(tid, "35", cid.as_deref()).await;
            for t in related {
                push_candidate(t, &mut pool, &mut seen_local);
            }
        } else if let Some(ref aid) = from_artist {
            let raw_aid = aid.trim_start_matches("sc:user:").trim_start_matches("sc:");
            let mut artist_tracks: Vec<Track> = Vec::new();
            if let Some(ref c) = cid {
                let url = format!(
                    "https://api-v2.soundcloud.com/users/{}/tracks?limit=15&client_id={}",
                    raw_aid, c
                );
                if let Ok(resp) = self.sc_get_with_fallback(&url, None).await {
                    if let Ok(ok_r) = resp.error_for_status() {
                        if let Ok(json) = ok_r.json::<Value>().await {
                            if let Some(arr) = json["collection"].as_array() {
                                artist_tracks = arr.iter().filter_map(Self::parse_track).collect();
                            }
                        }
                    }
                }
            }
            for t in &artist_tracks {
                push_candidate(t.clone(), &mut pool, &mut seen_local);
            }
            for t in artist_tracks.iter().take(3) {
                let rel = self.fetch_related_for_seed(&t.id, "20", cid.as_deref()).await;
                for r in rel {
                    push_candidate(r, &mut pool, &mut seen_local);
                }
            }
        }

        if !genres.is_empty() {
            let genre_futs: Vec<_> = genres
                .iter()
                .take(3)
                .map(|g| self.fetch_genre_chart_tracks(g, cid.as_deref()))
                .collect();
            for chart in futures_util::future::join_all(genre_futs).await {
                for t in chart {
                    push_candidate(t, &mut pool, &mut seen_local);
                }
            }
        }

        if pool.len() < 15 {
            let (liked_res, recent_res) = tokio::join!(
                self.fetch_liked_tracks(),
                self.fetch_recently_played()
            );
            let mut base = liked_res.unwrap_or_default();
            if let Ok(recent) = recent_res {
                for t in recent {
                    if !base.iter().any(|x| x.id == t.id) {
                        base.push(t);
                    }
                }
            }
            for t in &base {
                base_ids.insert(t.id.clone());
            }
            {
                let mut rng = rand::thread_rng();
                base.shuffle(&mut rng);
            }

            // Если выбраны жанры — приоритет отдаём сидам с подходящим жанром
            if !genres.is_empty() {
                base.sort_by_key(|t| {
                    let g = t.genre.as_deref().unwrap_or("").to_lowercase();
                    if genres.iter().any(|want| g.contains(want)) { 0 } else { 1 }
                });
            }

            let seed_ids: Vec<String> = base
                .iter()
                .take(5)
                .map(|t| t.id.trim_start_matches("sc:").to_string())
                .collect();

            let rel_futs: Vec<_> = seed_ids
                .iter()
                .map(|seed_id| self.fetch_related_for_seed(seed_id, "25", cid.as_deref()))
                .collect();
            for related in futures_util::future::join_all(rel_futs).await {
                for t in related {
                    if !base_ids.contains(&t.id) {
                        push_candidate(t, &mut pool, &mut seen_local);
                    }
                }
            }

            // Если /related дал мало треков — добираем свежие треки по жанру/поиску, чтобы волна не состояла из 1 трека
            if pool.len() < 8 {
                let q_genre = genres
                    .first()
                    .cloned()
                    .or_else(|| base.iter().find_map(|t| t.genre.clone()).map(|g| g.to_lowercase()))
                    .unwrap_or_else(|| "electronic".to_string());
                let extra = self.fetch_genre_chart_tracks(&q_genre, cid.as_deref()).await;
                for t in extra {
                    push_candidate(t, &mut pool, &mut seen_local);
                }
            }

            if pool.is_empty() {
                for t in base {
                    if !exclude_ids.contains(&t.id) && seen_local.insert(t.id.clone()) {
                        pool.push(t);
                    }
                }
            }
        }

        // Если курсор wave_seen всё отфильтровал (пользователь пролистал всю выдачу) — сбрасываем курсор и пробуем без него
        if pool.is_empty() && !self.wave_seen.is_empty() {
            self.wave_seen.clear();
            let liked = self.fetch_liked_tracks().await.unwrap_or_default();
            for t in liked.iter().take(3) {
                let rel = self.fetch_related_for_seed(&t.id, "25", cid.as_deref()).await;
                for r in rel {
                    if !exclude_ids.contains(&r.id) && seen_local.insert(r.id.clone()) {
                        pool.push(r);
                    }
                }
            }
        }

        // Ранжирование с учётом весов фидбэка (артист/жанр), выбранных жанров и свежего рандома
        let mut rng = rand::thread_rng();
        let mut scored: Vec<(f32, Track)> = pool
            .into_iter()
            .map(|t| {
                let art = t
                    .artist
                    .split(&[',', '&'][..])
                    .next()
                    .unwrap_or(&t.artist)
                    .trim()
                    .to_lowercase();
                let mut score = *weights.get(&format!("a:{}", art)).unwrap_or(&0.0);
                if let Some(ref g) = t.genre {
                    let gl = g.trim().to_lowercase();
                    if !gl.is_empty() {
                        score += *weights.get(&format!("g:{}", gl)).unwrap_or(&0.0);
                        if genres.iter().any(|want| gl.contains(want)) {
                            score += 2.0;
                        }
                    }
                }
                score += rng.gen_range(0.0..1.4);
                (score, t)
            })
            .collect();

        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let result: Vec<Track> = scored.into_iter().map(|(_, t)| t).collect();
        for t in &result {
            self.wave_seen.insert(t.id.clone());
        }
        Ok(result)
    }

    /// Находит самый энергичный 22-секундный фрагмент (дроп) трека по JSON-форме волны SoundCloud.
    pub async fn fetch_snippet_peak_sec(&self, track_id: &str, duration_sec: u32) -> Option<f64> {
        let dur = duration_sec as f64;
        if dur < 35.0 {
            return None;
        }
        let cid = self.resolve_public_client_id_inner().await?;
        let raw_id = track_id.trim_start_matches("sc:");
        let meta_url = format!(
            "https://api-v2.soundcloud.com/tracks/{}?client_id={}",
            raw_id, cid
        );
        let resp = self.sc_get_with_fallback(&meta_url, None).await.ok()?.error_for_status().ok()?;
        let json: Value = resp.json().await.ok()?;
        let raw_wave = json["waveform_url"].as_str()?;
        let wave_json = raw_wave
            .replace("http://", "https://")
            .replace(".png", ".json");

        let wresp = self.sc_get_with_fallback(&wave_json, None).await.ok()?.error_for_status().ok()?;
        let wjson: Value = wresp.json().await.ok()?;
        let samples = wjson["samples"].as_array()?;
        let n = samples.len();
        if n < 20 {
            return None;
        }
        let vals: Vec<f64> = samples.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
        let win = ((22.0 / dur) * n as f64).round().max(4.0) as usize;
        if win >= n {
            return None;
        }
        let start_idx = (n as f64 * 0.12) as usize;
        let end_idx = ((n as f64 * 0.85) as usize).saturating_sub(win).max(start_idx + 1);
        let mut best_idx = start_idx;
        let mut best_energy = -1.0_f64;
        for i in start_idx..end_idx.min(n - win) {
            let energy: f64 = vals[i..i + win].iter().map(|x| x * x).sum();
            if energy > best_energy {
                best_energy = energy;
                best_idx = i;
            }
        }
        let sec = (best_idx as f64 / n as f64) * dur;
        Some(sec.max(5.0).min((dur - 24.0).max(5.0)))
    }

    #[allow(dead_code)]
    pub async fn fetch_wave_tracks(&mut self) -> Result<Vec<Track>, ProviderError> {
        let empty_ex = std::collections::HashSet::new();
        let empty_w = std::collections::HashMap::new();
        self.fetch_wave_tracks_with_options(&empty_ex, &empty_w).await
    }

    pub async fn set_track_like(&self, track_id: &str, liked: bool) -> Result<(), ProviderError> {
        let tok = self.oauth_token.as_ref().ok_or(ProviderError::Unauthorized)?;
        let raw_id = track_id.strip_prefix("sc:").unwrap_or(track_id);
        let v1_like_url = self.sc_endpoint(&format!(
            "https://api.soundcloud.com/likes/tracks/{}",
            raw_id
        ));
        let req = if liked {
            self.client.post(&v1_like_url)
        } else {
            self.client.delete(&v1_like_url)
        };
        if let Ok(resp) = req
            .header("Authorization", format!("Bearer {}", tok))
            .header("Accept", "application/json")
            .send()
            .await
        {
            if resp.status().is_success() {
                return Ok(());
            }
        }

        let url = self.sc_endpoint(&format!("https://api.soundcloud.com/me/favorites/{}", raw_id));
        let req = if liked {
            self.client.put(&url)
        } else {
            self.client.delete(&url)
        };
        req.header("Authorization", format!("OAuth {}", tok))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn fetch_recently_played(&self) -> Result<Vec<Track>, ProviderError> {
        if let Some(ref tok) = self.oauth_token {
            let mut req = self
                .client
                .get(self.sc_endpoint("https://api-v2.soundcloud.com/me/play-history/tracks"))
                .query(&[("limit", "30")])
                .header("Authorization", format!("OAuth {}", tok));
            if let Some(ref cid) = self.client_id {
                req = req.query(&[("client_id", cid.as_str())]);
            }
            if let Ok(resp) = req.send().await {
                if let Ok(ok_resp) = resp.error_for_status() {
                    let json: Value = ok_resp.json().await?;
                    let tracks: Vec<Track> = json["collection"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| Self::parse_track(&item["track"]))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !tracks.is_empty() {
                        return Ok(tracks);
                    }
                }
            }
        }
        self.fetch_liked_tracks().await
    }

    pub async fn fetch_playlists(&self) -> Result<Vec<Playlist>, ProviderError> {
        let tok = self.oauth_token.as_ref().ok_or(ProviderError::Unauthorized)?;
        // 1. Официальный OAuth 2.1 эндпоинт /me/playlists (Bearer)
        if let Ok(resp) = self
            .client
            .get(self.sc_endpoint("https://api.soundcloud.com/me/playlists?limit=25"))
            .header("Authorization", format!("Bearer {}", tok))
            .header("Accept", "application/json")
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0 Safari/537.36")
            .send()
            .await
        {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    let arr_opt = json.as_array().or_else(|| json["collection"].as_array());
                    if let Some(arr) = arr_opt {
                        let pls: Vec<Playlist> = arr
                            .iter()
                            .filter_map(|p| {
                                let id = p["id"].as_u64()?;
                                let title = p["title"].as_str()?.to_string();
                                let artwork = p["artwork_url"]
                                    .as_str()
                                    .map(|u| u.replace("-large.", "-t500x500."));
                                let tracks = p["tracks"]
                                    .as_array()
                                    .map(|ts| ts.iter().filter_map(Self::parse_track).collect())
                                    .unwrap_or_default();
                                Some(Playlist {
                                    id: format!("sc-pl:{}", id),
                                    title,
                                    description: p["description"].as_str().map(String::from),
                                    source: Some(SourceKind::SoundCloud),
                                    is_local: false,
                                    artwork,
                                    tracks,
                                })
                            })
                            .collect();
                        if !pls.is_empty() {
                            return Ok(pls);
                        }
                    }
                }
            }
        }

        let mut req = self
            .client
            .get(self.sc_endpoint("https://api-v2.soundcloud.com/me/playlists"))
            .query(&[("limit", "25")])
            .header("Authorization", format!("OAuth {}", tok));
        if let Some(ref cid) = self.client_id {
            req = req.query(&[("client_id", cid.as_str())]);
        }
        if let Ok(resp) = req.send().await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(json) = ok_r.json::<Value>().await {
                    if let Some(arr) = json["collection"].as_array() {
                        let pls: Vec<Playlist> = arr
                            .iter()
                            .filter_map(|p| {
                                let id = p["id"].as_u64()?;
                                let title = p["title"].as_str()?.to_string();
                                let artwork = p["artwork_url"]
                                    .as_str()
                                    .map(|u| u.replace("-large.", "-t500x500."));
                                let tracks = p["tracks"]
                                    .as_array()
                                    .map(|ts| ts.iter().filter_map(Self::parse_track).collect())
                                    .unwrap_or_default();
                                Some(Playlist {
                                    id: format!("sc-pl:{}", id),
                                    title,
                                    description: p["description"].as_str().map(String::from),
                                    source: Some(SourceKind::SoundCloud),
                                    is_local: false,
                                    artwork,
                                    tracks,
                                })
                            })
                            .collect();
                        if !pls.is_empty() {
                            return Ok(pls);
                        }
                    }
                }
            }
        }

        // 3. Fallback через публичный /users/{user_id}/playlists
        if let (Some(uid), Some(cid)) = (self.resolve_user_id().await, self.resolve_public_client_id().await) {
            let url = format!(
                "https://api-v2.soundcloud.com/users/{}/playlists?client_id={}&limit=25",
                uid, cid
            );
            if let Ok(resp) = self.sc_get_with_fallback(&url, None).await {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        if let Some(arr) = json["collection"].as_array() {
                            let pls: Vec<Playlist> = arr
                                .iter()
                                .filter_map(|p| {
                                    let id = p["id"].as_u64()?;
                                    let title = p["title"].as_str()?.to_string();
                                    let artwork = p["artwork_url"]
                                        .as_str()
                                        .map(|u| u.replace("-large.", "-t500x500."));
                                    let tracks = p["tracks"]
                                        .as_array()
                                        .map(|ts| ts.iter().filter_map(Self::parse_track).collect())
                                        .unwrap_or_default();
                                    Some(Playlist {
                                        id: format!("sc-pl:{}", id),
                                        title,
                                        description: p["description"].as_str().map(String::from),
                                        source: Some(SourceKind::SoundCloud),
                                        is_local: false,
                                        artwork,
                                        tracks,
                                    })
                                })
                                .collect();
                            return Ok(pls);
                        }
                    }
                }
            }
        }
        Ok(Vec::new())
    }
}

#[async_trait]
impl MusicProvider for SoundCloudProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::SoundCloud
    }

    fn health_check_url(&self) -> &'static str {
        "https://soundcloud.com"
    }

    fn proxy_config(&self) -> &ProxyConfig {
        &self.proxy
    }

    fn set_proxy_config(&mut self, config: ProxyConfig) -> Result<(), ProviderError> {
        self.client = build_client(&config)?;
        self.proxy = config;
        Ok(())
    }

    fn client(&self) -> &Client {
        &self.client
    }

    // В Direct-режиме soundcloud.com напрямую недоступен — проверяем связь через Worker,
    // как и все остальные запросы провайдера.
    async fn check_connection(&self) -> Result<u64, ProviderError> {
        let start = std::time::Instant::now();
        let resp = self
            .client
            .head(self.sc_endpoint(self.health_check_url()))
            .send()
            .await?;
        let _ = resp.status();
        Ok(start.elapsed().as_millis() as u64)
    }

    fn capabilities(&self) -> ProviderCapabilities {
        let connected = self.oauth_token.is_some() || self.client_id.is_some();
        ProviderCapabilities {
            can_search: connected,
            can_stream_in_app: connected,
            can_remote_control: false,
            can_seek: true,
            can_control_volume: true,
            can_read_library: connected,
            can_read_playlists: self.oauth_token.is_some(),
            auth_method: "OAuth Token / Client ID".to_string(),
            playback_note: if connected {
                "Потоковое воспроизведение официальных progressive MP3-стримов SoundCloud".to_string()
            } else {
                "Укажите OAuth Token или Client ID SoundCloud в настройках".to_string()
            },
        }
    }

    fn auth_status(&self) -> AuthStatus {
        let connected = self.oauth_token.is_some() || self.client_id.is_some();
        AuthStatus {
            source: SourceKind::SoundCloud,
            connected,
            account_name: self.account_name.clone(),
            capabilities: self.capabilities(),
        }
    }

    async fn search(&self, query: &str) -> Result<Vec<Track>, ProviderError> {
        let v1_search = format!(
            "https://api.soundcloud.com/tracks?q={}&limit=20",
            url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
        );
        if let Some(ref tok) = self.oauth_token {
            if let Ok(resp) = self
                .client
                .get(self.sc_endpoint(&v1_search))
                .header("Authorization", format!("Bearer {}", tok))
                .header("Accept", "application/json")
                .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0 Safari/537.36")
                .send()
                .await
            {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        let arr_opt = json.as_array().or_else(|| json["collection"].as_array());
                        if let Some(arr) = arr_opt {
                            let tracks: Vec<Track> = arr.iter().filter_map(Self::parse_track).collect();
                            if !tracks.is_empty() {
                                return Ok(tracks);
                            }
                        }
                    }
                }
            }
        }

        let eff_cid = self.resolve_public_client_id().await;
        let v2_search = if let Some(ref cid) = eff_cid {
            format!(
                "https://api-v2.soundcloud.com/search/tracks?q={}&limit=20&client_id={}",
                url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>(),
                cid
            )
        } else {
            format!(
                "https://api-v2.soundcloud.com/search/tracks?q={}&limit=20",
                url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
            )
        };
        let mut req = self.client.get(self.sc_endpoint(&v2_search));

        if eff_cid.is_none() {
            if let Some(ref tok) = self.oauth_token {
                req = req.header("Authorization", format!("OAuth {}", tok));
            } else {
                return Err(ProviderError::Unauthorized);
            }
        }

        let resp = req.send().await?.error_for_status()?;
        let json: Value = resp.json().await?;
        Ok(json["collection"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Self::parse_track).collect())
            .unwrap_or_default())
    }

    async fn resolve_playback_url(&self, track_id: &str) -> Result<Option<String>, ProviderError> {
        let raw_id = track_id.strip_prefix("sc:").unwrap_or(track_id);
        if let Some(ref tok) = self.oauth_token {
            let v1_streams = format!("https://api.soundcloud.com/tracks/{}/streams", raw_id);
            if let Ok(resp) = self
                .client
                .get(self.sc_endpoint(&v1_streams))
                .header("Authorization", format!("Bearer {}", tok))
                .header("Accept", "application/json")
                .send()
                .await
            {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(streams) = ok_r.json::<Value>().await {
                        // HLS-плейлисты (hls_mp3_128_url и т.п.) <audio> играть не умеет —
                        // принимаем только цельный MP3-поток, иначе уходим в api-v2 ниже.
                        if let Some(u) = streams["http_mp3_128_url"].as_str() {
                            return Ok(Some(self.sc_endpoint(u)));
                        }
                    }
                }
            }
        }

        let eff_cid = self.resolve_public_client_id().await;
        let v2_track = if let Some(ref cid) = eff_cid {
            format!("https://api-v2.soundcloud.com/tracks/{}?client_id={}", raw_id, cid)
        } else {
            format!("https://api-v2.soundcloud.com/tracks/{}", raw_id)
        };
        let mut req = self.client.get(self.sc_endpoint(&v2_track));

        if eff_cid.is_none() {
            if let Some(ref tok) = self.oauth_token {
                req = req.header("Authorization", format!("OAuth {}", tok));
            } else {
                return Err(ProviderError::Unauthorized);
            }
        }

        let json: Value = req.send().await?.error_for_status()?.json().await?;

        // SoundCloud перевёл все треки на HLS-транскодинги (progressive больше не отдаётся).
        // Выбираем лучший доступный: для длинных миксов берём aac_96k, иначе aac_160k.
        // Локальный proxy_server собирает m3u8-плейлист в цельный MP4 перед отдачей в <audio>.
        let duration_ms = json["duration"].as_u64().unwrap_or(0);
        let hls_preset = if duration_ms > 1_200_000 { "aac_96k" } else { "aac_160k" };
        let transcodings = json["media"]["transcodings"]
            .as_array()
            .ok_or_else(|| ProviderError::Api("Нет доступных транскодингов".into()))?;

        let transcoding = transcodings
            .iter()
            .find(|t| t["format"]["protocol"].as_str() == Some("progressive"))
            .or_else(|| {
                transcodings.iter().find(|t| {
                    t["format"]["protocol"].as_str() == Some("hls")
                        && t["format"]["mime_type"].as_str()
                            .map(|m| m.starts_with("audio/mp4"))
                            .unwrap_or(false)
                        && t["preset"].as_str() == Some(hls_preset)
                })
            })
            .or_else(|| {
                transcodings.iter().find(|t| {
                    t["format"]["protocol"].as_str() == Some("hls")
                        && t["format"]["mime_type"].as_str()
                            .map(|m| m.starts_with("audio/mp4"))
                            .unwrap_or(false)
                })
            })
            .or_else(|| {
                transcodings.iter().find(|t| t["format"]["protocol"].as_str() == Some("hls"))
            })
            .or_else(|| transcodings.first());

        let transcoding_url = transcoding
            .and_then(|t| t["url"].as_str())
            .ok_or_else(|| ProviderError::Api("Нет доступного аудиопотока".into()))?;

        let trans_target = if let Some(ref cid) = eff_cid {
            let sep = if transcoding_url.contains('?') { '&' } else { '?' };
            format!("{}{}client_id={}", transcoding_url, sep, cid)
        } else {
            transcoding_url.to_string()
        };
        let mut stream_req = self.client.get(self.sc_endpoint(&trans_target));
        if eff_cid.is_none() {
            if let Some(ref tok) = self.oauth_token {
                stream_req = stream_req.header("Authorization", format!("OAuth {}", tok));
            }
        }

        let stream_json: Value = stream_req.send().await?.error_for_status()?.json().await?;
        let playlist_url = stream_json["url"]
            .as_str()
            .ok_or_else(|| ProviderError::Api("SoundCloud не вернул URL плейлиста".into()))?;
        Ok(Some(self.sc_endpoint(playlist_url)))
    }
}
