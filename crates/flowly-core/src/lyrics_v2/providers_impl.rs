use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use base64::Engine;
use hmac::{Hmac, Mac};
use reqwest::Client;
use serde_json::Value;
use sha2::Sha256;
use tokio::sync::RwLock;

use crate::lyrics_v2::cache::now_epoch_ms;
use crate::lyrics_v2::matching::{
    clean_title, primary_artist, score_candidate, LyricsCandidateMeta, MIN_CONFIDENCE_THRESHOLD,
};
use crate::lyrics_v2::models::{
    LyricsDocument, LyricsLine, LyricsResultState, LyricsSyncType, LyricsWord,
    LYRICS_CACHE_SCHEMA_VERSION,
};
use crate::lyrics_v2::parsers::{parse_lrc, parse_plain, parse_ttml, ParsedLyrics};
use crate::lyrics_v2::provider::{
    LyricsProvider, LyricsProviderError, LyricsQuery, ProviderOutcome,
};
use crate::models::SourceKind;

const YANDEX_SIGN_KEY: &str = "p93jhgh689SBReK6ghtw62";

fn parsed_to_document(
    parsed: ParsedLyrics,
    canonical_key: String,
    source: &str,
    confidence: f32,
) -> LyricsDocument {
    LyricsDocument {
        schema_version: LYRICS_CACHE_SCHEMA_VERSION,
        canonical_key,
        sync_type: parsed.sync_type,
        state: LyricsResultState::Found,
        source: source.to_string(),
        confidence,
        provider_offset_ms: parsed.provider_offset_ms,
        language: None,
        lines: parsed.lines,
        cached_at_epoch_ms: now_epoch_ms(),
    }
}

fn check_http_status(
    resp: reqwest::Response,
) -> Result<Option<reqwest::Response>, LyricsProviderError> {
    let status = resp.status();
    if status.is_success() {
        Ok(Some(resp))
    } else if status.as_u16() == 404 {
        Ok(None)
    } else if status.is_server_error() || status.as_u16() == 429 {
        Err(LyricsProviderError::Temporary(format!("HTTP {status}")))
    } else {
        Ok(None)
    }
}

// MARK: - 1. LRCLIB Provider

pub struct LrclibProvider {
    base_url: String,
}

impl Default for LrclibProvider {
    fn default() -> Self {
        Self {
            base_url: "https://lrclib.net".to_string(),
        }
    }
}

impl LrclibProvider {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }
}

#[async_trait]
impl LyricsProvider for LrclibProvider {
    fn id(&self) -> &'static str {
        "lrclib"
    }

    fn priority(&self) -> u8 {
        10
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };

        // 1. Exact match via /api/get
        let get_url = format!("{}/api/get", self.base_url);
        let resp = client
            .get(&get_url)
            .query(&[
                ("artist_name", artist.as_str()),
                ("track_name", title_q.as_str()),
                ("album_name", query.album.as_str()),
                ("duration", &query.duration_sec.to_string()),
            ])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        if let Some(ok_resp) = check_http_status(resp)? {
            if let Ok(json) = ok_resp.json::<Value>().await {
                if json["instrumental"].as_bool() == Some(true) {
                    return Ok(ProviderOutcome::Instrumental {
                        source: "LRCLIB".into(),
                        confidence: 0.98,
                    });
                }
                if let Some(synced) = json["syncedLyrics"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                {
                    let parsed = parse_lrc(synced);
                    if !parsed.lines.is_empty() {
                        return Ok(ProviderOutcome::Found(parsed_to_document(
                            parsed,
                            query.identity.cache_key(&query.options),
                            "LRCLIB",
                            0.98,
                        )));
                    }
                }
                if let Some(plain) = json["plainLyrics"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                {
                    let parsed = parse_plain(plain);
                    if !parsed.lines.is_empty() {
                        return Ok(ProviderOutcome::Found(parsed_to_document(
                            parsed,
                            query.identity.cache_key(&query.options),
                            "LRCLIB",
                            0.95,
                        )));
                    }
                }
            }
        }

        // 2. Search fallback with strict confidence scoring
        let search_q = format!("{artist} {title_q}").trim().to_string();
        let search_url = format!("{}/api/search", self.base_url);
        let search_resp = client
            .get(&search_url)
            .query(&[("q", search_q.as_str())])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_search) = check_http_status(search_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };
        let arr: Vec<Value> = ok_search
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        let mut best_synced: Option<(f32, ParsedLyrics)> = None;
        let mut best_plain: Option<(f32, ParsedLyrics)> = None;
        let mut best_instrumental: Option<f32> = None;

        for item in &arr {
            let cand = LyricsCandidateMeta {
                title: item["trackName"].as_str().unwrap_or_default().to_string(),
                artist: item["artistName"].as_str().unwrap_or_default().to_string(),
                duration_sec: item["duration"].as_f64().map(|d| d.round().max(0.0) as u32),
            };
            let score = score_candidate(title_q, &artist, query.duration_sec, &cand);
            if score < MIN_CONFIDENCE_THRESHOLD {
                continue;
            }

            if item["instrumental"].as_bool() == Some(true) {
                if best_instrumental.map(|s| score > s).unwrap_or(true) {
                    best_instrumental = Some(score);
                }
                continue;
            }

            if let Some(synced) = item["syncedLyrics"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
            {
                let parsed = parse_lrc(synced);
                if !parsed.lines.is_empty()
                    && best_synced
                        .as_ref()
                        .map(|(s, _)| score > *s)
                        .unwrap_or(true)
                {
                    best_synced = Some((score, parsed));
                }
            } else if let Some(plain) = item["plainLyrics"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
            {
                let parsed = parse_plain(plain);
                if !parsed.lines.is_empty()
                    && best_plain.as_ref().map(|(s, _)| score > *s).unwrap_or(true)
                {
                    best_plain = Some((score, parsed));
                }
            }
        }

        if let Some((score, parsed)) = best_synced {
            return Ok(ProviderOutcome::Found(parsed_to_document(
                parsed,
                query.identity.cache_key(&query.options),
                "LRCLIB",
                score,
            )));
        }
        if let Some(score) = best_instrumental {
            return Ok(ProviderOutcome::Instrumental {
                source: "LRCLIB".into(),
                confidence: score,
            });
        }
        if let Some((score, parsed)) = best_plain {
            return Ok(ProviderOutcome::Found(parsed_to_document(
                parsed,
                query.identity.cache_key(&query.options),
                "LRCLIB",
                score,
            )));
        }

        Ok(ProviderOutcome::NotFound)
    }
}

// MARK: - 2. Yandex Music Provider (LRC /tracks/{id}/lyrics -> Plain /supplement)

pub struct YandexLyricsProvider {
    base_url: String,
    token: Arc<RwLock<Option<String>>>,
}

impl YandexLyricsProvider {
    pub fn new(token: Arc<RwLock<Option<String>>>) -> Self {
        Self {
            base_url: "https://api.music.yandex.net".to_string(),
            token,
        }
    }

    pub fn with_base_url(base_url: impl Into<String>, token: Arc<RwLock<Option<String>>>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token,
        }
    }

    fn sign_lyrics_request(track_id: &str, ts: u64) -> Option<String> {
        let payload = format!("{track_id}{ts}");
        let mut mac = Hmac::<Sha256>::new_from_slice(YANDEX_SIGN_KEY.as_bytes()).ok()?;
        mac.update(payload.as_bytes());
        Some(base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes()))
    }
}

#[async_trait]
impl LyricsProvider for YandexLyricsProvider {
    fn id(&self) -> &'static str {
        "yandex"
    }

    fn priority(&self) -> u8 {
        15
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        if query.identity.source_kind != SourceKind::Yandex {
            return Ok(ProviderOutcome::NotFound);
        }
        let Some(tok) = self.token.read().await.clone() else {
            return Ok(ProviderOutcome::NotFound);
        };
        let raw_id = query
            .identity
            .source_track_id
            .strip_prefix("ym:")
            .unwrap_or(&query.identity.source_track_id);

        // 1. Try synced LRC endpoint: /tracks/{id}/lyrics?format=LRC&timeStamp=...&sign=...
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if let Some(sign) = Self::sign_lyrics_request(raw_id, ts) {
            let lrc_meta_url = format!("{}/tracks/{}/lyrics", self.base_url, raw_id);
            let resp = client
                .get(&lrc_meta_url)
                .header("Authorization", format!("OAuth {tok}"))
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .query(&[
                    ("format", "LRC"),
                    ("timeStamp", &ts.to_string()),
                    ("sign", &sign),
                ])
                .timeout(Duration::from_secs(5))
                .send()
                .await;

            if let Ok(r) = resp {
                if let Some(ok_r) = check_http_status(r)? {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        if let Some(dl_url) = json["result"]["downloadUrl"].as_str() {
                            if let Ok(dl_resp) = client
                                .get(dl_url)
                                .timeout(Duration::from_secs(5))
                                .send()
                                .await
                            {
                                if dl_resp.status().is_success() {
                                    if let Ok(raw_lrc) = dl_resp.text().await {
                                        let parsed = parse_lrc(&raw_lrc);
                                        if !parsed.lines.is_empty() {
                                            return Ok(ProviderOutcome::Found(parsed_to_document(
                                                parsed,
                                                query.identity.cache_key(&query.options),
                                                "Яндекс",
                                                1.0,
                                            )));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Fallback to /tracks/{id}/supplement (plain lyrics)
        let supp_url = format!("{}/tracks/{}/supplement", self.base_url, raw_id);
        let supp_resp = client
            .get(&supp_url)
            .header("Authorization", format!("OAuth {tok}"))
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_supp) = check_http_status(supp_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };
        let json: Value = ok_supp
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        if let Some(full) = json["result"]["lyrics"]["fullLyrics"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        {
            let parsed = parse_plain(full);
            if !parsed.lines.is_empty() {
                return Ok(ProviderOutcome::Found(parsed_to_document(
                    parsed,
                    query.identity.cache_key(&query.options),
                    "Яндекс",
                    1.0,
                )));
            }
        }

        Ok(ProviderOutcome::NotFound)
    }
}

// MARK: - 3. KuGou Provider (with strict confidence & duration scoring)

pub struct KugouProvider {
    base_url: String,
}

impl Default for KugouProvider {
    fn default() -> Self {
        Self {
            base_url: "https://lyrics.kugou.com".to_string(),
        }
    }
}

impl KugouProvider {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }
}

#[async_trait]
impl LyricsProvider for KugouProvider {
    fn id(&self) -> &'static str {
        "kugou"
    }

    fn priority(&self) -> u8 {
        30
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };

        let keyword = format!("{artist} - {title_q}");
        let dur_ms = (query.duration_sec as u64).saturating_mul(1000).to_string();

        let search_url = format!("{}/search", self.base_url);
        let search_resp = client
            .get(&search_url)
            .query(&[
                ("ver", "1"),
                ("man", "yes"),
                ("client", "pc"),
                ("keyword", keyword.as_str()),
                ("duration", dur_ms.as_str()),
            ])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_search) = check_http_status(search_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };
        let search_json: Value = ok_search
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        let Some(candidates) = search_json["candidates"].as_array() else {
            return Ok(ProviderOutcome::NotFound);
        };

        let mut best: Option<(f32, &str, &str)> = None;
        for cand in candidates {
            let Some(id) = cand["id"].as_str() else {
                continue;
            };
            let Some(accesskey) = cand["accesskey"].as_str() else {
                continue;
            };
            let meta = LyricsCandidateMeta {
                title: cand["song"].as_str().unwrap_or(title_q).to_string(),
                artist: cand["singer"].as_str().unwrap_or(&artist).to_string(),
                duration_sec: cand["duration"].as_u64().map(|ms| (ms / 1000) as u32),
            };
            let score = score_candidate(title_q, &artist, query.duration_sec, &meta);
            if score >= MIN_CONFIDENCE_THRESHOLD && best.map(|(s, _, _)| score > s).unwrap_or(true)
            {
                best = Some((score, id, accesskey));
            }
        }

        let Some((score, id, accesskey)) = best else {
            return Ok(ProviderOutcome::NotFound);
        };

        let dl_url = format!("{}/download", self.base_url);
        let dl_resp = client
            .get(&dl_url)
            .query(&[
                ("ver", "1"),
                ("client", "pc"),
                ("id", id),
                ("accesskey", accesskey),
                ("fmt", "lrc"),
                ("charset", "utf8"),
            ])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_dl) = check_http_status(dl_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };
        let dl_json: Value = ok_dl
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        let Some(encoded) = dl_json["content"].as_str() else {
            return Ok(ProviderOutcome::NotFound);
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
            return Ok(ProviderOutcome::NotFound);
        };
        let Ok(raw_lrc) = String::from_utf8(bytes) else {
            return Ok(ProviderOutcome::NotFound);
        };
        let parsed = parse_lrc(&raw_lrc);
        if parsed.lines.is_empty() {
            return Ok(ProviderOutcome::NotFound);
        }

        Ok(ProviderOutcome::Found(parsed_to_document(
            parsed,
            query.identity.cache_key(&query.options),
            "KuGou",
            score,
        )))
    }
}

// MARK: - 4. Word-Sync Providers (TTML & LyricsPlus Syllabus)

pub struct BetterLyricsProvider {
    endpoint: String,
    label: &'static str,
}

impl BetterLyricsProvider {
    pub fn apple() -> Self {
        Self {
            endpoint: "https://lyrics-api.boidu.dev/getLyrics".to_string(),
            label: "BetterLyrics · Пословно",
        }
    }

    pub fn qq() -> Self {
        Self {
            endpoint: "https://lyrics-api.boidu.dev/qq/getLyrics".to_string(),
            label: "BetterLyrics QQ · Пословно",
        }
    }

    pub fn with_endpoint(endpoint: impl Into<String>, label: &'static str) -> Self {
        Self {
            endpoint: endpoint.into(),
            label,
        }
    }
}

#[async_trait]
impl LyricsProvider for BetterLyricsProvider {
    fn id(&self) -> &'static str {
        "betterlyrics"
    }

    fn priority(&self) -> u8 {
        40
    }

    fn supports_word_sync(&self) -> bool {
        true
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };

        let mut req = client
            .get(&self.endpoint)
            .query(&[("s", title_q.as_str()), ("a", artist.as_str())])
            .timeout(Duration::from_secs(4));
        if query.duration_sec > 0 {
            req = req.query(&[("d", &query.duration_sec.to_string())]);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;
        let Some(ok_resp) = check_http_status(resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };
        let json: Value = ok_resp
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;
        let Some(ttml) = json["ttml"].as_str().filter(|s| !s.trim().is_empty()) else {
            return Ok(ProviderOutcome::NotFound);
        };

        let parsed = parse_ttml(ttml);
        if parsed.sync_type != LyricsSyncType::WordSynced || parsed.lines.is_empty() {
            return Ok(ProviderOutcome::NotFound);
        }

        Ok(ProviderOutcome::Found(parsed_to_document(
            parsed,
            query.identity.cache_key(&query.options),
            self.label,
            0.90,
        )))
    }
}

pub struct LyricsPlusProvider {
    mirrors: Vec<String>,
}

impl Default for LyricsPlusProvider {
    fn default() -> Self {
        Self {
            mirrors: vec![
                "https://lyricsplus.prjktla.my.id".to_string(),
                "https://lyricsplus.atomix.one".to_string(),
                "https://lyricsplus.binimum.org".to_string(),
            ],
        }
    }
}

impl LyricsPlusProvider {
    pub fn with_mirrors(mirrors: Vec<String>) -> Self {
        Self { mirrors }
    }

    pub fn parse_syllabus_json(json: &Value) -> Option<ParsedLyrics> {
        let list = json["lyrics"].as_array()?;
        let mut lines = Vec::new();
        let mut has_word_sync = false;

        for item in list {
            let Some(line_time) = item["time"].as_u64() else {
                continue;
            };
            let words = item["syllabus"]
                .as_array()
                .map(|arr| merge_lyricsplus_syllables(arr))
                .unwrap_or_default();

            if !words.is_empty() {
                has_word_sync = true;
                let text = words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let start_ms = line_time.min(words[0].start_ms);
                lines.push(LyricsLine {
                    start_ms: Some(start_ms),
                    end_ms: None,
                    text,
                    words,
                    is_instrumental_break: false,
                });
            } else if let Some(text) = item["text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                lines.push(LyricsLine {
                    start_ms: Some(line_time),
                    end_ms: None,
                    text: text.to_string(),
                    words: Vec::new(),
                    is_instrumental_break: false,
                });
            }
        }

        if !has_word_sync || lines.is_empty() {
            return None;
        }

        lines.sort_by_key(|l| l.start_ms.unwrap_or(u64::MAX));
        Some(ParsedLyrics {
            sync_type: LyricsSyncType::WordSynced,
            provider_offset_ms: 0,
            lines,
        })
    }
}

fn merge_lyricsplus_syllables(syllabus: &[Value]) -> Vec<LyricsWord> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut start: u64 = 0;

    for s in syllabus {
        let Some(raw_text) = s["text"].as_str() else {
            continue;
        };
        if raw_text.trim().is_empty() {
            if !cur.is_empty() {
                words.push(LyricsWord {
                    start_ms: start,
                    end_ms: None,
                    text: std::mem::take(&mut cur),
                });
            }
            continue;
        }
        let Some(t) = s["time"].as_u64() else {
            continue;
        };
        if raw_text.starts_with(char::is_whitespace) && !cur.is_empty() {
            words.push(LyricsWord {
                start_ms: start,
                end_ms: None,
                text: std::mem::take(&mut cur),
            });
        }
        if cur.is_empty() {
            start = t;
        }
        cur.push_str(raw_text.trim());
        if raw_text.ends_with(' ') || raw_text.ends_with('\t') {
            words.push(LyricsWord {
                start_ms: start,
                end_ms: None,
                text: std::mem::take(&mut cur),
            });
        }
    }
    if !cur.is_empty() {
        words.push(LyricsWord {
            start_ms: start,
            end_ms: None,
            text: cur,
        });
    }
    words
}

#[async_trait]
impl LyricsProvider for LyricsPlusProvider {
    fn id(&self) -> &'static str {
        "lyricsplus"
    }

    fn priority(&self) -> u8 {
        45
    }

    fn supports_word_sync(&self) -> bool {
        true
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };

        let mut last_err: Option<LyricsProviderError> = None;
        for host in &self.mirrors {
            let url = format!("{}/v2/lyrics/get", host.trim_end_matches('/'));
            let mut req = client
                .get(&url)
                .query(&[("title", title_q.as_str()), ("artist", artist.as_str())])
                .timeout(Duration::from_secs(4));
            if query.duration_sec > 0 {
                req = req.query(&[("duration", &query.duration_sec.to_string())]);
            }
            if !query.album.is_empty() {
                req = req.query(&[("album", query.album.as_str())]);
            }

            match req.send().await {
                Ok(resp) => {
                    if let Ok(Some(ok_resp)) = check_http_status(resp) {
                        if let Ok(json) = ok_resp.json::<Value>().await {
                            if let Some(parsed) = Self::parse_syllabus_json(&json) {
                                return Ok(ProviderOutcome::Found(parsed_to_document(
                                    parsed,
                                    query.identity.cache_key(&query.options),
                                    "LyricsPlus · Пословно",
                                    0.88,
                                )));
                            }
                        }
                    }
                }
                Err(e) => {
                    last_err = Some(LyricsProviderError::Temporary(e.to_string()));
                }
            }
        }

        if let Some(err) = last_err {
            Err(err)
        } else {
            Ok(ProviderOutcome::NotFound)
        }
    }
}

// MARK: - 6. lrc.red Provider (Apple Music TTML by ISRC)

pub struct LrcRedProvider {
    base_url: String,
}

impl Default for LrcRedProvider {
    fn default() -> Self {
        Self {
            base_url: "https://lrc.red".to_string(),
        }
    }
}

impl LrcRedProvider {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    fn is_valid_isrc(isrc: &str) -> bool {
        let bytes = isrc.as_bytes();
        if bytes.len() != 12 {
            return false;
        }
        bytes[0..2].iter().all(|b| b.is_ascii_uppercase())
            && bytes[2..5]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && bytes[5..12].iter().all(|b| b.is_ascii_digit())
    }
}

#[async_trait]
impl LyricsProvider for LrcRedProvider {
    fn id(&self) -> &'static str {
        "lrc_red"
    }

    fn priority(&self) -> u8 {
        52
    }

    fn supports_word_sync(&self) -> bool {
        true
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };
        let q = format!("{title_q} {artist}").trim().to_string();
        if q.is_empty() {
            return Ok(ProviderOutcome::NotFound);
        }

        let search_url = format!("{}/search.json", self.base_url);
        let resp = client
            .get(&search_url)
            .query(&[("q", q.as_str())])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_resp) = check_http_status(resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };

        let json: Value = ok_resp
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        let Some(hits) = json.get("hits").and_then(|v| v.as_array()) else {
            return Ok(ProviderOutcome::NotFound);
        };

        let mut best_isrc: Option<String> = None;
        let mut best_score = 0.0f32;

        for hit in hits {
            let hit_title = hit.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let hit_artist = hit.get("artist").and_then(|v| v.as_str()).unwrap_or("");
            let hit_dur = hit
                .get("duration")
                .and_then(|v| v.as_f64())
                .filter(|d| *d > 0.0)
                .map(|d| d.round() as u32);
            let isrc = hit
                .get("isrc")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_uppercase())
                .unwrap_or_default();

            if !Self::is_valid_isrc(&isrc) {
                continue;
            }

            let meta = LyricsCandidateMeta {
                title: hit_title.to_string(),
                artist: hit_artist.to_string(),
                duration_sec: hit_dur,
            };
            let score = score_candidate(&query.title, &query.artist, query.duration_sec, &meta);
            if score >= MIN_CONFIDENCE_THRESHOLD && score > best_score {
                best_score = score;
                best_isrc = Some(isrc);
            }
        }

        let Some(isrc) = best_isrc else {
            return Ok(ProviderOutcome::NotFound);
        };

        let ttml_url = format!("{}/s/{isrc}.ttml", self.base_url);
        let ttml_resp = client
            .get(&ttml_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_ttml) = check_http_status(ttml_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };

        let ttml = ok_ttml
            .text()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;
        let parsed = parse_ttml(&ttml);
        if parsed.sync_type != LyricsSyncType::WordSynced || parsed.lines.is_empty() {
            return Ok(ProviderOutcome::NotFound);
        }

        Ok(ProviderOutcome::Found(parsed_to_document(
            parsed,
            query.identity.cache_key(&query.options),
            "lrc.red · Пословно",
            best_score,
        )))
    }
}

// MARK: - 7. BiniLyrics Provider (TTML)

pub struct BiniLyricsProvider {
    base_url: String,
}

impl Default for BiniLyricsProvider {
    fn default() -> Self {
        Self {
            base_url: "https://lyrics-api.binimum.org".to_string(),
        }
    }
}

impl BiniLyricsProvider {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }
}

#[async_trait]
impl LyricsProvider for BiniLyricsProvider {
    fn id(&self) -> &'static str {
        "bini_lyrics"
    }

    fn priority(&self) -> u8 {
        50
    }

    fn supports_word_sync(&self) -> bool {
        true
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        let artist = primary_artist(&query.artist);
        let title = clean_title(&query.title);
        let title_q = if title.is_empty() {
            &query.title
        } else {
            &title
        };

        let url = format!("{}/", self.base_url);
        let mut req = client
            .get(&url)
            .query(&[("track", title_q.as_str()), ("artist", artist.as_str())])
            .timeout(Duration::from_secs(5));
        if !query.album.is_empty() {
            req = req.query(&[("album", query.album.as_str())]);
        }
        if query.duration_sec > 0 {
            req = req.query(&[("duration", &query.duration_sec.to_string())]);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_resp) = check_http_status(resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };

        let json: Value = ok_resp
            .json()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;

        let Some(lyrics_url) = json
            .get("results")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("lyricsUrl"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            return Ok(ProviderOutcome::NotFound);
        };

        let ttml_resp = client
            .get(lyrics_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| LyricsProviderError::Temporary(e.to_string()))?;

        let Some(ok_ttml) = check_http_status(ttml_resp)? else {
            return Ok(ProviderOutcome::NotFound);
        };

        let ttml = ok_ttml
            .text()
            .await
            .map_err(|e| LyricsProviderError::InvalidResponse(e.to_string()))?;
        let parsed = parse_ttml(&ttml);
        if parsed.sync_type != LyricsSyncType::WordSynced || parsed.lines.is_empty() {
            return Ok(ProviderOutcome::NotFound);
        }

        Ok(ProviderOutcome::Found(parsed_to_document(
            parsed,
            query.identity.cache_key(&query.options),
            "BiniLyrics · Пословно",
            0.85,
        )))
    }
}
