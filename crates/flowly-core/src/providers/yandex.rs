use async_trait::async_trait;
use base64::Engine as _;
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use reqwest::Client;
use serde_json::Value;
use sha2::Sha256;

const DESKTOP_CLIENT: &str = "YandexMusicDesktopAppWindows/5.126.1";
const SIGN_KEY: &str = "p93jhgh689SBReK6ghtw62";

use crate::models::{
    AlbumDetails, ArtistRelease, ArtistYandexInfo, AuthStatus, Playlist, ProviderCapabilities,
    ProxyConfig, SourceKind, Track,
};
use crate::network::proxy::{build_client, send_idempotent_with_retry};
use crate::providers::{MusicProvider, ProviderError};

const RESOLVE_URL_TTL_SECS: u64 = 300; // 5 минут

pub fn canonical_yandex_track_id(id: &str) -> String {
    let raw = id.strip_prefix("ym:").unwrap_or(id);
    if let Some((left, right)) = raw.split_once(':') {
        if !left.is_empty()
            && !right.is_empty()
            && left.bytes().all(|b| b.is_ascii_digit())
            && right.bytes().all(|b| b.is_ascii_digit())
        {
            return format!("ym:{left}");
        }
    }
    format!("ym:{raw}")
}

#[derive(Clone, Debug)]
struct CachedResolvedUrl {
    url: String,
    expires_at: std::time::SystemTime,
    quality: u8,
    epoch: u64,
}

/// Результат загрузки коллекции с явным признаком полноты.
#[derive(Debug, Clone)]
pub struct CollectionLoadResult<T> {
    pub items: Vec<T>,
    pub is_partial: bool,
    pub total_expected: Option<usize>,
}

/// Типизированная информация о Rotor-сессии (подготовка для Phase 13B Wave Engine 2.0).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RotorSessionInfo {
    pub session_id: String,
    pub batch_id: Option<String>,
    pub pumpkin: bool,
}

/// Типизированный пакет треков Rotor.
fn iso8601_utc_now() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs() as i64;
    let millis = dur.subsec_millis();
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    // Howard Hinnant civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

pub fn new_play_id() -> String {
    let mut b: [u8; 16] = rand::random();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

#[derive(Debug, Clone)]
pub struct RotorBatch {
    pub session: RotorSessionInfo,
    pub tracks: Vec<Track>,
    pub raw_tracks: Vec<Track>,
    pub diagnostics: RotorBatchDiagnostics,
}

/// Типизированное событие обратной связи Rotor.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RotorFeedbackEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    pub timestamp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_played_seconds: Option<f64>,
}

/// Загружает стабильный 32-символьный hex `device_id` из `data_dir/ym_device_id.txt`
/// или создаёт и сохраняет новый.
pub fn load_or_create_device_id(data_dir: &std::path::Path) -> String {
    let path = data_dir.join("ym_device_id.txt");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if trimmed.len() == 32 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_ascii_lowercase();
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let hex: String = hasher
        .finalize()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect();
    let tmp = data_dir.join("ym_device_id.txt.tmp");
    if std::fs::write(&tmp, &hex).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
    hex
}

const MAX_WAVE_HISTORY: usize = 30;
const MAX_ROTOR_DEFERRED: usize = 50;

/// Диагностика одного батча Rotor (без секретов, токенов и персональных данных).
#[derive(Debug, Clone, Default)]
pub struct RotorBatchDiagnostics {
    pub session_mode: String,
    pub used_seeds: Vec<String>,
    pub raw_count: u32,
    pub accepted_count: u32,
    pub excluded_queue_count: u32,
    pub excluded_history_count: u32,
    pub filtered_disliked_count: u32,
    pub soft_history_relaxed: bool,
    pub deferred_sent_count: u32,
    pub radio_started_sent: bool,
}

/// Снимок состояния Rotor для выполнения сетевых запросов без удержания блокировки.
#[derive(Debug, Clone)]
pub struct RotorFetchSnapshot {
    pub client: Client,
    pub token: String,
    pub device_header: String,
    pub rotor_base_url: String,
    pub rotor_session: Option<String>,
    pub rotor_prev: Option<String>,
    pub rotor_batch_id: Option<String>,
    pub rotor_deferred: Vec<serde_json::Value>,
    pub clone_pending: bool,
    pub rotor_settings: Option<Vec<String>>,
    pub wave_tuned_seeds: Option<Vec<String>>,
    pub wave_generation: u64,
    pub auth_epoch: u64,
    pub wave_recent_history: std::collections::VecDeque<String>,
    pub disliked_ids: std::collections::HashSet<String>,
}

/// Результат сетевого запроса Rotor до атомарного коммита.
#[derive(Debug, Clone)]
pub struct RotorFetchOutcome {
    pub session_id: Option<String>,
    pub batch_id: String,
    pub new_prev: Option<String>,
    pub deferred_consumed: usize,
    pub new_settings: Option<Vec<String>>,
    pub tracks: Vec<Track>,
    pub raw_tracks: Vec<Track>,
    pub diagnostics: RotorBatchDiagnostics,
    pub snapshot_wave_gen: u64,
    pub snapshot_auth_epoch: u64,
}

pub struct YandexMusicProvider {
    proxy: ProxyConfig,
    client: Client,
    token: Option<String>,
    account_name: Option<String>,
    uid: std::sync::Mutex<Option<u64>>,
    auth_epoch: std::sync::atomic::AtomicU64,
    liked_cache: std::sync::Mutex<Option<(std::time::SystemTime, u64, Vec<Track>)>>,
    liked_ids_cache: std::sync::Mutex<Option<(std::time::SystemTime, u64, Vec<String>)>>,
    liked_artists_cache: std::sync::Mutex<Option<(std::time::SystemTime, u64, Vec<String>)>>,
    disliked_ids: std::sync::Mutex<std::collections::HashSet<String>>,
    data_dir: Option<std::path::PathBuf>,
    /// Живая ротор-сессия волны (radioSessionId): держим между пакетами
    rotor_session: Option<String>,
    /// Предыдущий трек для rotor-queue ([prev, current], как у оригинала)
    rotor_prev: Option<String>,
    /// batchId последнего пакета (для plays)
    rotor_batch_id: Option<String>,
    /// Отложенные фидбеки сессии: уезжают следующим пакетом волны
    rotor_deferred: Vec<serde_json::Value>,
    /// Настройки волны («По характеру»/«Под настроение») из rotor/wave/last, кэш
    rotor_settings: Option<Vec<String>>,
    /// Явно выбранные в Flowly настройки волны (serializedSeed'ы из rotor/wave/settings).
    /// Some — перекрывает rotor_settings (пустой vec = «любое» по всем группам)
    wave_tuned_seeds: Option<Vec<String>>,
    /// Поколение волны (растёт при смене настроения/seeds, reset_rotor и смене аккаунта)
    wave_generation: u64,
    /// Ограниченная cross-mood история недавно проигранных/рекомендованных треков (raw IDs)
    wave_recent_history: std::collections::VecDeque<String>,
    /// Базовый URL Rotor API (переопределяется в тестах для mock HTTP)
    rotor_base_url: String,
    /// Постоянный 32-символьный device_id для заголовков клиента и OAuth
    device_id: String,
    /// Операционная система устройства для `X-Yandex-Music-Device` (`iOS`, `win32` и т.д.)
    device_os: String,
    /// Качество звука: 0 = FLAC / Превосходное, 1 = Оптимальное (320), 2 = Экономичное
    quality: u8,
    /// Флаг клонирования восстановленной сессии волны (TTL 9ч)
    clone_pending: bool,
    /// Кэш резолвов playback_url с TTL и изоляцией по качеству и auth_epoch.
    resolve_cache: std::sync::Mutex<std::collections::HashMap<String, CachedResolvedUrl>>,
}

fn yandex_r128_hints() -> &'static std::sync::Mutex<std::collections::HashMap<String, (f64, f64)>> {
    static HINTS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, (f64, f64)>>,
    > = std::sync::OnceLock::new();
    HINTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Extract EBU R128 loudness `(integrated_lufs, true_peak_linear)` from Yandex track JSON when present.
pub fn extract_yandex_r128(t: &Value) -> Option<(f64, f64)> {
    let r128 = t
        .get("r128")
        .filter(|v| v.is_object())
        .or_else(|| t.pointer("/derivedData/r128").filter(|v| v.is_object()))?;
    let i = r128.get("i")?.as_f64()?;
    if !i.is_finite() || !(-70.0..=-0.5).contains(&i) {
        return None;
    }
    let tp_db = r128
        .get("tp")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let tp_lin = 10.0f64.powf(tp_db.clamp(-40.0, 6.0) / 20.0);
    Some((i, tp_lin))
}

impl YandexMusicProvider {
    pub fn cached_r128_hint(track_id: &str) -> Option<(f64, f64)> {
        yandex_r128_hints()
            .lock()
            .ok()
            .and_then(|m| m.get(track_id).copied())
    }
    pub fn new(proxy: ProxyConfig, token: Option<String>, account_name: Option<String>) -> Self {
        let client = build_client(&proxy).unwrap_or_else(|_| Client::new());
        Self {
            rotor_session: None,
            rotor_prev: None,
            rotor_batch_id: None,
            rotor_deferred: Vec::new(),
            rotor_settings: None,
            wave_tuned_seeds: None,
            wave_generation: 1,
            wave_recent_history: std::collections::VecDeque::with_capacity(MAX_WAVE_HISTORY),
            rotor_base_url: "https://api.music.yandex.net".to_string(),
            device_id: format!(
                "{:032x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
            device_os: "win32".to_string(),
            quality: 0,
            clone_pending: false,
            resolve_cache: std::sync::Mutex::new(std::collections::HashMap::new()),
            proxy,
            client,
            token,
            account_name,
            uid: std::sync::Mutex::new(None),
            auth_epoch: std::sync::atomic::AtomicU64::new(1),
            liked_cache: std::sync::Mutex::new(None),
            liked_ids_cache: std::sync::Mutex::new(None),
            liked_artists_cache: std::sync::Mutex::new(None),
            disliked_ids: std::sync::Mutex::new(std::collections::HashSet::new()),
            data_dir: None,
        }
    }

    pub fn set_data_dir(&mut self, dir: impl Into<std::path::PathBuf>) {
        self.data_dir = Some(dir.into());
        self.load_disliked_from_disk();
    }

    fn dislikes_file_path(&self) -> Option<std::path::PathBuf> {
        let dir = self.data_dir.as_ref()?;
        let scope = self.account_scope();
        Some(dir.join(format!("dislikes_{scope}.json")))
    }

    fn load_disliked_from_disk(&self) {
        let Some(path) = self.dislikes_file_path() else { return };
        let Ok(data) = std::fs::read_to_string(&path) else { return };
        let Ok(items) = serde_json::from_str::<Vec<String>>(&data) else { return };
        if let Ok(mut g) = self.disliked_ids.lock() {
            g.clear();
            for id in items {
                g.insert(canonical_yandex_track_id(&id));
            }
        }
    }

    fn save_disliked_to_disk(&self) {
        let Some(path) = self.dislikes_file_path() else { return };
        let snapshot: Vec<String> = self
            .disliked_ids
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&snapshot) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn get_disliked_track_ids(&self) -> Vec<String> {
        self.disliked_ids
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_track_disliked(&self, track_id: &str) -> bool {
        let canon = canonical_yandex_track_id(track_id);
        self.disliked_ids
            .lock()
            .map(|g| g.contains(&canon))
            .unwrap_or(false)
    }

    pub fn liked_cache_age_secs(&self) -> Option<u64> {
        let guard = self.liked_ids_cache.lock().ok()?;
        let (ts, epoch, _) = guard.as_ref()?;
        if *epoch != self.auth_epoch() {
            return None;
        }
        ts.elapsed().ok().map(|d| d.as_secs())
    }

    pub fn set_device_id(&mut self, device_id: String) {
        if device_id.len() == 32 && device_id.chars().all(|c| c.is_ascii_hexdigit()) {
            self.device_id = device_id.to_ascii_lowercase();
        }
    }

    pub fn set_device_os(&mut self, os: impl Into<String>) {
        let trimmed = os.into().trim().to_string();
        if !trimmed.is_empty() {
            self.device_os = trimmed;
        }
    }

    pub fn device_os(&self) -> &str {
        &self.device_os
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn set_quality(&mut self, quality: u8) {
        let q = quality.min(2);
        if self.quality != q {
            self.quality = q;
            self.resolve_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }
    }

    pub fn auth_epoch(&self) -> u64 {
        self.auth_epoch.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn account_scope(&self) -> String {
        if let Some(uid) = *self.uid.lock().unwrap_or_else(|e| e.into_inner()) {
            return format!("ym_uid_{uid}");
        }
        if let Some(ref tok) = self.token {
            let mut hasher = Sha256::new();
            hasher.update(tok.as_bytes());
            let hex: String = hasher
                .finalize()
                .iter()
                .take(8)
                .map(|b| format!("{b:02x}"))
                .collect();
            return format!("ym_tok_{hex}");
        }
        "ym_anon".to_string()
    }

    pub fn invalidate_resolved_url(&self, track_id: &str) {
        let raw_id = track_id.strip_prefix("ym:").unwrap_or(track_id);
        self.resolve_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(raw_id);
    }

    pub fn clear_resolve_cache(&self) {
        self.resolve_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn refresh_http_client(&mut self) {
        if let Ok(fresh) = build_client(&self.proxy) {
            self.client = fresh;
        }
    }

    pub fn is_direct_proxy(&self) -> bool {
        self.proxy.mode == crate::models::ProxyMode::Direct
    }

    pub fn http_client(&self) -> Client {
        if self.proxy.mode == crate::models::ProxyMode::Direct {
            crate::network::proxy::shared_direct_client()
        } else {
            self.client.clone()
        }
    }

    pub fn quality(&self) -> u8 {
        self.quality
    }

    pub fn token_ref(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub fn set_rotor_base_url(&mut self, base_url: impl Into<String>) {
        self.rotor_base_url = base_url.into().trim_end_matches('/').to_string();
    }

    pub fn wave_generation(&self) -> u64 {
        self.wave_generation
    }

    pub fn record_wave_history(&mut self, track_id: &str) {
        let raw = track_id.trim_start_matches("ym:").to_string();
        if raw.is_empty() {
            return;
        }
        if let Some(pos) = self.wave_recent_history.iter().position(|x| x == &raw) {
            self.wave_recent_history.remove(pos);
        }
        self.wave_recent_history.push_back(raw);
        while self.wave_recent_history.len() > MAX_WAVE_HISTORY {
            self.wave_recent_history.pop_front();
        }
    }

    pub fn wave_session_info(&self) -> (Option<String>, Option<String>, u64, Vec<String>) {
        (
            self.rotor_session.clone(),
            self.rotor_batch_id.clone(),
            self.wave_generation,
            self.wave_tuned_seeds.clone().unwrap_or_default(),
        )
    }

    pub fn restore_wave_session(&mut self, session_id: String, last_track: Option<String>) {
        if !session_id.is_empty() {
            self.rotor_session = Some(session_id);
            self.rotor_prev = last_track.map(|s| s.trim_start_matches("ym:").to_string());
            self.clone_pending = true;
            self.wave_generation = self.wave_generation.wrapping_add(1);
        }
    }

    pub fn wave_session_snapshot(&self) -> (Option<String>, Option<String>) {
        (self.rotor_session.clone(), self.rotor_prev.clone())
    }

    pub fn export_wave_history(&self) -> Vec<String> {
        self.wave_recent_history.iter().cloned().collect()
    }

    pub fn restore_wave_history(&mut self, ids: &[String]) {
        for id in ids {
            self.record_wave_history(id);
        }
    }

    pub fn wave_diagnostics_snapshot(&self) -> (u64, usize, usize) {
        (
            self.wave_generation,
            self.rotor_deferred.len(),
            self.wave_recent_history.len(),
        )
    }

    fn device_header(&self) -> String {
        let id = if self.device_id.len() >= 32 {
            &self.device_id[..32]
        } else {
            "00000000000000000000000000000000"
        };
        let uuid = format!(
            "{}-{}-{}-{}-{}",
            &id[..8],
            &id[8..12],
            &id[12..16],
            &id[16..20],
            &id[20..32]
        );
        let dev_hash: String = Sha256::digest(id.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!(
            "manufacturer=; model=; uuid={uuid}; os={}; os_version=; device_id={dev_hash}; clid=0",
            self.device_os
        )
    }

    /// Преобразует HTTP-статус ответа Яндекс Музыки в типизированную `ProviderError`.
    pub fn check_response(resp: reqwest::Response) -> Result<reqwest::Response, ProviderError> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(ProviderError::Unauthorized);
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let retry_after_secs =
                crate::network::proxy::parse_raw_retry_after_secs(resp.headers()).unwrap_or(5);
            return Err(ProviderError::RateLimited { retry_after_secs });
        }
        Err(ProviderError::Api(format!("HTTP {}", status.as_u16())))
    }

    pub fn set_credentials(
        &mut self,
        token: Option<String>,
        account_name: Option<String>,
        uid: Option<u64>,
    ) {
        self.reset_rotor();
        self.wave_recent_history.clear();
        self.rotor_settings = None;
        self.auth_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.resolve_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.token = token;
        self.account_name = account_name;
        *self.uid.lock().unwrap_or_else(|e| e.into_inner()) = uid;
        *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_artists_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Ok(mut d) = self.disliked_ids.lock() {
            d.clear();
        }
        self.load_disliked_from_disk();
    }

    pub async fn fetch_account_status_with_client(
        client: &Client,
        token: &str,
    ) -> Result<(String, u64), ProviderError> {
        let resp = match send_idempotent_with_retry(2, || {
            client
                .get("https://api.music.yandex.net/account/status")
                .header("Authorization", format!("OAuth {}", token))
                .send()
        })
        .await
        {
            Ok(r) => r,
            Err(_) => {
                let fallback = Client::builder()
                    .http1_only()
                    .connect_timeout(std::time::Duration::from_secs(10))
                    .read_timeout(std::time::Duration::from_secs(20))
                    .build()
                    .unwrap_or_else(|_| client.clone());
                fallback
                    .get("https://api.music.yandex.net/account/status")
                    .header("Authorization", format!("OAuth {}", token))
                    .send()
                    .await?
            }
        };
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(ProviderError::Unauthorized);
        }
        let resp = resp.error_for_status()?;

        let json: Value = resp.json().await?;
        let account = &json["result"]["account"];
        let uid = account["uid"]
            .as_u64()
            .ok_or_else(|| ProviderError::Api("Не удалось получить UID Яндекс аккаунта".into()))?;
        let display = account["displayName"]
            .as_str()
            .or_else(|| account["login"].as_str())
            .unwrap_or("Yandex User")
            .to_string();
        Ok((display, uid))
    }

    pub async fn verify_and_fetch_account(
        &mut self,
        token: &str,
    ) -> Result<(String, u64), ProviderError> {
        let (display, uid) = Self::fetch_account_status_with_client(&self.client, token).await?;
        self.set_credentials(Some(token.to_string()), Some(display.clone()), Some(uid));
        Ok((display, uid))
    }

    async fn ensure_uid(&self) -> Result<u64, ProviderError> {
        if let Some(uid) = *self.uid.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(uid);
        }
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let (_, uid) = Self::fetch_account_status_with_client(&self.client, &token).await?;
        *self.uid.lock().unwrap_or_else(|e| e.into_inner()) = Some(uid);
        Ok(uid)
    }

    /// Явные настройки волны из Flowly: перекрывают настройки из других клиентов.
    /// Сессия ротора сбрасывается, чтобы новый пакет волны завёлся с новыми seeds
    pub fn set_wave_tuned_seeds(&mut self, seeds: Vec<String>) {
        self.wave_tuned_seeds = Some(seeds);
        self.reset_rotor();
    }

    /// Какие настройки есть у «Моей волны»: названия, картинки и seeds приходят
    /// с сервера (/rotor/wave/settings → settingRestrictions + blocks[contexts])
    pub async fn fetch_wave_setting_groups(&self) -> Result<Value, ProviderError> {
        let v = self.yandex_get("/rotor/wave/settings").await?;
        if let Some(res) = v.get("result").filter(|r| !r.is_null()) {
            Ok(res.clone())
        } else {
            Ok(v)
        }
    }

    /// Обычный GET к API Яндекса с авторизацией (для лендинга и прочих «плоских» запросов)
    pub async fn yandex_get(&self, path: &str) -> Result<Value, ProviderError> {
        let use_desktop = path.starts_with("/landing")
            || path.starts_with("/rotor")
            || path.starts_with("/wheel");
        let mut req = self
            .client
            .get(format!("https://api.music.yandex.net{path}"))
            .header("User-Agent", "Yandex-Music-API")
            .header(
                "X-Yandex-Music-Client",
                if use_desktop {
                    DESKTOP_CLIENT
                } else {
                    "YandexMusicAndroid/24023621"
                },
            );
        if use_desktop {
            req = req
                .header("X-Yandex-Music-Device", self.device_header())
                .header("X-Yandex-Music-Without-Invocation-Info", "1");
        }
        if let Some(ref token) = self.token {
            req = req.header("Authorization", format!("OAuth {}", token));
        }
        let resp = req.send().await?.error_for_status()?;
        Ok(resp.json::<Value>().await?)
    }

    /// Скелет «Для вас и Тренды» + вкладки (отдельный запрос по uri блока /tabs)
    pub async fn fetch_landing_skeleton(&self) -> Result<(Value, Option<Value>), ProviderError> {
        let sk = self
            .yandex_get("/landing/skeleton/main?showWizard=false")
            .await?;
        let tabs_uri = sk
            .pointer("/blocks")
            .and_then(|b| b.as_array())
            .and_then(|a| {
                a.iter().find_map(|b| {
                    b.pointer("/data/source/uri")
                        .and_then(|u| u.as_str())
                        .filter(|u| u.ends_with("/tabs"))
                })
            })
            .map(String::from);
        let tabs = match tabs_uri {
            Some(u) => self.yandex_get(&u).await.ok(),
            None => None,
        };
        Ok((sk, tabs))
    }

    /// Треки плейлиста по владельцу и kind (для карточек playlist:UID:KIND)
    pub async fn fetch_landing_playlist_tracks(
        &self,
        uid: &str,
        kind: &str,
    ) -> Result<Vec<Track>, ProviderError> {
        let json = self
            .yandex_get(&format!("/users/{uid}/playlists/{kind}/with-tracks"))
            .await?;
        let mut tracks = Vec::new();
        if let Some(arr) = json.pointer("/result/tracks").and_then(|t| t.as_array()) {
            for t in arr {
                if let Some(parsed) = Self::parse_track(t.get("track").unwrap_or(t)) {
                    tracks.push(parsed);
                }
            }
        }
        Ok(tracks)
    }


    pub fn parse_track(t: &Value) -> Option<Track> {
        let id = t["id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| t["id"].as_str().map(String::from))?;
        let title = t["title"].as_str()?.to_string();
        let artist = t["artists"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown Artist".to_string());

        let album_obj = t["albums"].as_array().and_then(|a| a.first());
        let album = album_obj
            .and_then(|a| a["title"].as_str())
            .unwrap_or("Single")
            .to_string();
        let genre = album_obj
            .and_then(|a| a["genre"].as_str())
            .map(String::from);
        let release_year = album_obj.and_then(|a| a["year"].as_u64()).map(|y| y as u16);

        let cover_uri = t["coverUri"]
            .as_str()
            .or_else(|| album_obj.and_then(|a| a["coverUri"].as_str()))
            .unwrap_or("");
        let artwork = if cover_uri.is_empty() {
            crate::models::DEFAULT_ARTWORK_SVG.to_string()
        } else {
            format!("https://{}", cover_uri.replace("%%", "600x600"))
        };

        let duration = (t["durationMs"].as_u64().unwrap_or(0) / 1000) as u32;
        let external_url = format!("https://music.yandex.ru/track/{}", id);
        let background_video_url = t["backgroundVideoUri"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(String::from);
        let api_available = t["available"].as_bool();
        let has_error = t["error"].as_str().is_some_and(|s| !s.is_empty()) || t["error"].is_object();
        let is_available = api_available != Some(false) && !has_error;

        let track_id = format!("ym:{}", id);
        if let Some((lufs, tp_lin)) = extract_yandex_r128(t) {
            if let Ok(mut hints) = yandex_r128_hints().lock() {
                if hints.len() >= 4096 {
                    hints.clear();
                }
                hints.insert(track_id.clone(), (lufs, tp_lin));
            }
        }

        Some(Track {
            id: track_id,
            title,
            artist,
            album,
            artwork,
            duration,
            source: SourceKind::Yandex,
            genre,
            release_year,
            playback_url: None,
            external_url,
            audio_quality: Some("MP3 320 kbps".to_string()),
            rating: None,
            accent_color: "#f59e0b".to_string(),
            background_video_url,
            is_available,
        })
    }

    /// Быстро получает полный упорядоченный список ID всех любимых треков (один HTTP-запрос).
    pub async fn fetch_liked_track_ids(&self) -> Result<Vec<String>, ProviderError> {
        self.fetch_liked_track_ids_with_options(false).await
    }

    pub async fn fetch_liked_track_ids_fresh(&self) -> Result<Vec<String>, ProviderError> {
        self.fetch_liked_track_ids_with_options(true).await
    }

    async fn fetch_liked_track_ids_with_options(
        &self,
        force_refresh: bool,
    ) -> Result<Vec<String>, ProviderError> {
        let start_epoch = self.auth_epoch();
        if !force_refresh {
            let guard = self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((ts, cached_epoch, ref cached)) = *guard {
                if cached_epoch == start_epoch
                    && ts.elapsed().unwrap_or(std::time::Duration::MAX)
                        < std::time::Duration::from_secs(120)
                    && !cached.is_empty()
                {
                    return Ok(cached.clone());
                }
            }
        }
        if !force_refresh {
            let guard = self.liked_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((ts, cached_epoch, ref cached)) = *guard {
                if cached_epoch == start_epoch
                    && ts.elapsed().unwrap_or(std::time::Duration::MAX)
                        < std::time::Duration::from_secs(120)
                    && !cached.is_empty()
                {
                    return Ok(cached
                        .iter()
                        .map(|t| canonical_yandex_track_id(&t.id))
                        .collect());
                }
            }
        }
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;

        let likes_url = format!("https://api.music.yandex.net/users/{}/likes/tracks", uid);
        let likes_resp = send_idempotent_with_retry(2, || {
            self.client
                .get(&likes_url)
                .header("Authorization", format!("OAuth {}", token))
                .send()
        })
        .await?
        .error_for_status()?;

        let likes_json: Value = likes_resp.json().await?;
        let track_ids: Vec<String> = likes_json["result"]["library"]["tracks"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_str()
                            .map(String::from)
                            .or_else(|| item["id"].as_u64().map(|n| n.to_string()))
                    })
                    .map(|raw| canonical_yandex_track_id(&raw))
                    .collect()
            })
            .unwrap_or_default();

        if self.auth_epoch() == start_epoch {
            *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((std::time::SystemTime::now(), start_epoch, track_ids.clone()));
        }
        Ok(track_ids)
    }

    /// Синхронизирует серверный список дизлайкнутых треков (`/users/{uid}/dislikes/tracks`).
    pub async fn fetch_disliked_track_ids(&self) -> Result<Vec<String>, ProviderError> {
        let start_epoch = self.auth_epoch();
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let url = format!("https://api.music.yandex.net/users/{}/dislikes/tracks", uid);
        let resp = send_idempotent_with_retry(2, || {
            self.client
                .get(&url)
                .header("Authorization", format!("OAuth {}", token))
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .send()
        })
        .await?
        .error_for_status()?;

        let json: Value = resp.json().await?;
        let arr_opt = json["result"]["library"]["tracks"]
            .as_array()
            .or_else(|| json["result"]["tracks"].as_array())
            .or_else(|| json["result"].as_array());
        let ids: Vec<String> = arr_opt
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_str()
                            .map(String::from)
                            .or_else(|| item["id"].as_u64().map(|n| n.to_string()))
                            .or_else(|| item.as_str().map(String::from))
                    })
                    .map(|raw| canonical_yandex_track_id(&raw))
                    .collect()
            })
            .unwrap_or_default();

        if self.auth_epoch() == start_epoch {
            if let Ok(mut g) = self.disliked_ids.lock() {
                for id in &ids {
                    g.insert(id.clone());
                }
            }
            self.save_disliked_to_disk();
        }
        Ok(ids)
    }

    /// Лениво загружает метаданные только для указанного списка ID (чанки по 100, порядок сохраняется).
    pub async fn fetch_tracks_by_ids(&self, track_ids: &[String]) -> Result<Vec<Track>, ProviderError> {
        if track_ids.is_empty() {
            return Ok(Vec::new());
        }
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let raw_ids: Vec<String> = track_ids
            .iter()
            .map(|id| id.strip_prefix("ym:").unwrap_or(id).to_string())
            .collect();

        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
        let mut set = tokio::task::JoinSet::new();
        let total_chunks = raw_ids.chunks(100).len();
        for chunk in raw_ids.chunks(100) {
            let client = self.client.clone();
            let tok = token.clone();
            let sem = sem.clone();
            let form_body = format!("track-ids={}", chunk.join(","));
            set.spawn(async move {
                let _permit = sem.acquire_owned().await.ok()?;
                let resp = client
                    .post("https://api.music.yandex.net/tracks")
                    .header("Authorization", format!("OAuth {}", tok))
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(form_body)
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?;
                let json: Value = resp.json().await.ok()?;
                let tracks: Vec<Track> = json["result"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(Self::parse_track).collect())
                    .unwrap_or_default();
                Some(tracks)
            });
        }

        let mut map = std::collections::HashMap::with_capacity(track_ids.len());
        let mut failed_chunks = 0usize;
        while let Some(res) = set.join_next().await {
            match res {
                Ok(Some(tracks)) => {
                    for t in tracks {
                        map.insert(t.id.clone(), t);
                    }
                }
                _ => failed_chunks += 1,
            }
        }
        if total_chunks > 0 && failed_chunks == total_chunks {
            return Err(ProviderError::Api(
                "Не удалось загрузить метаданные треков".into(),
            ));
        }

        let mut ordered = Vec::with_capacity(track_ids.len());
        for id in track_ids {
            let norm = if id.starts_with("ym:") {
                id.clone()
            } else {
                format!("ym:{}", id)
            };
            if let Some(t) = map.get(&norm) {
                ordered.push(t.clone());
            }
        }
        Ok(ordered)
    }

    pub async fn fetch_liked_tracks(&self) -> Result<Vec<Track>, ProviderError> {
        let start_epoch = self.auth_epoch();
        {
            let guard = self.liked_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((ts, cached_epoch, ref cached)) = *guard {
                if cached_epoch == start_epoch
                    && ts.elapsed().unwrap_or(std::time::Duration::MAX)
                        < std::time::Duration::from_secs(120)
                    && !cached.is_empty()
                {
                    return Ok(cached.clone());
                }
            }
        }
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;

        let likes_url = format!("https://api.music.yandex.net/users/{}/likes/tracks", uid);
        let likes_resp = send_idempotent_with_retry(2, || {
            self.client
                .get(&likes_url)
                .header("Authorization", format!("OAuth {}", token))
                .send()
        })
        .await?
        .error_for_status()?;

        let likes_json: Value = likes_resp.json().await?;
        let track_ids: Vec<String> = likes_json["result"]["library"]["tracks"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_str()
                            .map(String::from)
                            .or_else(|| item["id"].as_u64().map(|n| n.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        if self.auth_epoch() == start_epoch {
            let norm_ids: Vec<String> = track_ids
                .iter()
                .map(|raw| {
                    if raw.starts_with("ym:") {
                        raw.clone()
                    } else {
                        format!("ym:{}", raw)
                    }
                })
                .collect();
            *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((std::time::SystemTime::now(), start_epoch, norm_ids));
        }

        if track_ids.is_empty() {
            if self.auth_epoch() == start_epoch {
                *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((std::time::SystemTime::now(), start_epoch, Vec::new()));
            }
            return Ok(Vec::new());
        }

        // Загружаем всю коллекцию чанками по 100 с ограничением параллелизма (до 6 запросов одновременно)
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
        let mut set = tokio::task::JoinSet::new();
        let total_chunks = track_ids.chunks(100).len();
        for (idx, chunk) in track_ids.chunks(100).enumerate() {
            let client = self.client.clone();
            let tok = token.clone();
            let sem = sem.clone();
            let form_body = format!("track-ids={}", chunk.join(","));
            set.spawn(async move {
                let _permit = sem.acquire_owned().await.ok()?;
                let resp = client
                    .post("https://api.music.yandex.net/tracks")
                    .header("Authorization", format!("OAuth {}", tok))
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(form_body)
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?;
                let json: Value = resp.json().await.ok()?;
                let tracks: Vec<Track> = json["result"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(Self::parse_track).collect())
                    .unwrap_or_default();
                Some((idx, tracks))
            });
        }

        let mut batches = Vec::new();
        let mut failed_chunks = 0usize;
        while let Some(res) = set.join_next().await {
            match res {
                Ok(Some(batch)) => batches.push(batch),
                _ => failed_chunks += 1,
            }
        }
        if total_chunks > 0 && failed_chunks == total_chunks {
            return Err(ProviderError::Api(
                "Не удалось загрузить метаданные любимых треков".into(),
            ));
        }
        batches.sort_by_key(|(idx, _)| *idx);
        let all_tracks: Vec<Track> = batches.into_iter().flat_map(|(_, t)| t).collect();
        if failed_chunks == 0 && self.auth_epoch() == start_epoch && !all_tracks.is_empty() {
            *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((std::time::SystemTime::now(), start_epoch, all_tracks.clone()));
        }
        Ok(all_tracks)
    }

    pub async fn fetch_liked_albums(&self) -> Result<Vec<Track>, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;

        let resp = self
            .client
            .get(format!(
                "https://api.music.yandex.net/users/{}/likes/albums",
                uid
            ))
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .send()
            .await?
            .error_for_status()?;

        let json: Value = resp.json().await?;
        let album_ids: Vec<String> = json["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| item["id"].as_str().map(String::from))
                    })
                    .take(18)
                    .collect()
            })
            .unwrap_or_default();

        if album_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut set = tokio::task::JoinSet::new();
        for (idx, aid) in album_ids.into_iter().enumerate() {
            let client = self.client.clone();
            let tok = token.clone();
            set.spawn(async move {
                let url = format!("https://api.music.yandex.net/albums/{}/with-tracks", aid);
                let r = client
                    .get(&url)
                    .header("Authorization", format!("OAuth {}", tok))
                    .header("User-Agent", "Yandex-Music-API")
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?;
                let a_json: Value = r.json().await.ok()?;
                let res = &a_json["result"];
                let is_podcast = res["type"].as_str() == Some("podcast")
                    || res["metaType"].as_str() == Some("podcast")
                    || res["genre"].as_str() == Some("podcasts");
                if is_podcast {
                    return None;
                }
                let mut tracks = Vec::new();
                if let Some(volumes) = res["volumes"].as_array() {
                    for vol in volumes {
                        if let Some(arr) = vol.as_array() {
                            for t in arr {
                                if let Some(parsed) = Self::parse_track(t) {
                                    tracks.push(parsed);
                                }
                            }
                        }
                    }
                }
                Some((idx, tracks))
            });
        }

        let mut batches = Vec::new();
        while let Some(res) = set.join_next().await {
            if let Ok(Some(batch)) = res {
                batches.push(batch);
            }
        }
        batches.sort_by_key(|(idx, _)| *idx);
        let result: Vec<Track> = batches.into_iter().flat_map(|(_, t)| t).collect();
        Ok(result)
    }

    // ---------- волна: rotor-сессии ----------

    async fn rotor_post_with_client(
        client: &Client,
        token: &str,
        device_header: &str,
        url: &str,
        body: &serde_json::Value,
    ) -> Result<Value, ProviderError> {
        let resp = client
            .post(url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", DESKTOP_CLIENT)
            .header("X-Yandex-Music-Device", device_header)
            .header("X-Yandex-Music-Without-Invocation-Info", "1")
            .json(body)
            .send()
            .await?;
        let ok = Self::check_response(resp)?;
        ok.json::<Value>()
            .await
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))
    }

    async fn rotor_post(
        &self,
        url: &str,
        body: &serde_json::Value,
    ) -> Result<Value, ProviderError> {
        let token = self.token.as_deref().ok_or(ProviderError::Unauthorized)?;
        Self::rotor_post_with_client(&self.client, token, &self.device_header(), url, body).await
    }

    fn parse_rotor_session_id(v: &Value) -> Option<String> {
        v["result"]["radioSessionId"]
            .as_str()
            .or_else(|| v["radioSessionId"].as_str())
            .or_else(|| v["result"]["sessionId"].as_str())
            .or_else(|| v["sessionId"].as_str())
            .or_else(|| v["result"]["id"].as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn parse_rotor_batch(v: &Value) -> Option<(String, Vec<Track>)> {
        let batch_id = v["result"]["batchId"]
            .as_str()
            .or_else(|| v["batchId"].as_str())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let seq = v["result"]["sequence"]
            .as_array()
            .or_else(|| v["sequence"].as_array())?;
        let tracks: Vec<Track> = seq
            .iter()
            .filter_map(|item| {
                let t_val = item
                    .get("track")
                    .or_else(|| item.pointer("/data/track"))
                    .unwrap_or(item);
                Self::parse_track(t_val)
            })
            .collect();
        if tracks.is_empty() {
            None
        } else {
            Some((batch_id, tracks))
        }
    }

    /// Настройки волны («По характеру»/«Под настроение»/«По языку»), выбранные в
    /// любом клиенте Яндекса: seeds `setting…` из rotor/wave/last, если последняя
    /// волна была «Моей». Кэшируется на жизнь провайдера.
    /// Перекрывается явным выбором из Flowly (wave_tuned_seeds).
    /// Маппинг UI-настроения в корректный Rotor serializedSeed.
    pub fn resolve_wave_seed(seed: &str) -> String {
        if let Some(rest) = seed.strip_prefix("mood:") {
            match rest {
                "energetic" => "settingEnergy:energetic".to_string(),
                "calm" => "settingEnergy:calm".to_string(),
                "happy" => "settingMood:happy".to_string(),
                "sad" => "settingMood:sad".to_string(),
                other => format!("settingMood:{other}"),
            }
        } else {
            seed.to_string()
        }
    }

    async fn rotor_settings_seeds_with_client(
        client: &Client,
        token: &str,
        device_header: &str,
        base_url: &str,
    ) -> Option<Vec<String>> {
        let url = format!("{base_url}/rotor/wave/last");
        let res = client
            .get(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", DESKTOP_CLIENT)
            .header("X-Yandex-Music-Device", device_header)
            .header("X-Yandex-Music-Without-Invocation-Info", "1")
            .send()
            .await;
        let resp = res.ok()?;
        let ok_resp = Self::check_response(resp).ok()?;
        let v: Value = ok_resp.json().await.ok()?;
        let arr = v["result"]["seeds"].as_array().cloned().unwrap_or_default();
        let strs: Vec<String> = arr
            .into_iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect();
        let (settings, rest): (Vec<String>, Vec<String>) =
            strs.into_iter().partition(|s| s.starts_with("setting"));
        if rest.len() == 1 && rest[0] == "user:onyourwave" {
            Some(settings)
        } else {
            Some(Vec::new())
        }
    }

    /// Подготавливает снимок состояния Rotor для выполнения сетевых запросов без блокировки.
    pub fn prepare_rotor_fetch(
        &self,
        expected_wave_gen: Option<u64>,
    ) -> Result<RotorFetchSnapshot, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        if let Some(expected) = expected_wave_gen {
            if expected != self.wave_generation {
                return Err(ProviderError::Api("Stale wave generation".into()));
            }
        }
        Ok(RotorFetchSnapshot {
            client: self.client.clone(),
            token,
            device_header: self.device_header(),
            rotor_base_url: self.rotor_base_url.clone(),
            rotor_session: self.rotor_session.clone(),
            rotor_prev: self.rotor_prev.clone(),
            rotor_batch_id: self.rotor_batch_id.clone(),
            rotor_deferred: self.rotor_deferred.clone(),
            clone_pending: self.clone_pending,
            rotor_settings: self.rotor_settings.clone(),
            wave_tuned_seeds: self.wave_tuned_seeds.clone(),
            wave_generation: self.wave_generation,
            auth_epoch: self.auth_epoch(),
            wave_recent_history: self.wave_recent_history.clone(),
            disliked_ids: self
                .disliked_ids
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default(),
        })
    }

    fn is_transient_rotor_error(err: &ProviderError) -> bool {
        matches!(
            err,
            ProviderError::Unauthorized
                | ProviderError::RateLimited { .. }
                | ProviderError::Network(_)
                | ProviderError::Http(_)
        )
    }

    /// Выполняет запрос следующего батча Rotor (или создание/клонирование сессии) без удержания lock.
    pub async fn execute_rotor_fetch(
        snapshot: RotorFetchSnapshot,
        exclude_ids: &std::collections::HashSet<String>,
        current_track_id: Option<&str>,
    ) -> Result<RotorFetchOutcome, ProviderError> {
        let base = snapshot.rotor_base_url.as_str();
        let current = current_track_id
            .map(|s| s.trim_start_matches("ym:").to_string())
            .filter(|s| !s.is_empty());

        // Формируем queue = [prev, current] (или [current]) для контекста Rotor.
        let mut queue: Vec<String> = Vec::new();
        if let Some(ref p) = snapshot.rotor_prev {
            if !p.is_empty() {
                queue.push(p.clone());
            }
        }
        if let Some(ref c) = current {
            if queue.last() != Some(c) {
                queue.push(c.clone());
            }
        }

        let mut active_session = snapshot.rotor_session.clone();
        let mut batch_result: Option<(String, Vec<Track>)> = None;
        let mut deferred_consumed: usize = 0;
        let mut created_new_session = false;

        if let Some(ref sid) = active_session.clone() {
            if snapshot.clone_pending {
                let mut clone_body = serde_json::json!({
                    "queue": queue,
                    "includeTracksInResponse": true,
                    "includeWaveModel": true,
                    "interactive": false,
                });
                if !snapshot.rotor_deferred.is_empty() {
                    clone_body["feedbacks"] = serde_json::json!(snapshot.rotor_deferred);
                }
                match Self::rotor_post_with_client(
                    &snapshot.client,
                    &snapshot.token,
                    &snapshot.device_header,
                    &format!("{base}/rotor/session/{sid}/clone"),
                    &clone_body,
                )
                .await
                {
                    Ok(v) => {
                        let new_sid = v["result"]["radioSessionId"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(String::from);
                        if let Some(ns) = new_sid {
                            active_session = Some(ns);
                        }
                        if let Some((bid, tracks)) = Self::parse_rotor_batch(&v) {
                            deferred_consumed = snapshot.rotor_deferred.len();
                            batch_result = Some((bid, tracks));
                        } else {
                            active_session = None;
                        }
                    }
                    Err(e) if Self::is_transient_rotor_error(&e) => {
                        // Сохраняем сессию и отложенные фидбеки для повторной попытки
                        return Err(e);
                    }
                    Err(_) => {
                        active_session = None;
                    }
                }
            } else {
                let mut body = serde_json::json!({
                    "queue": queue,
                    "includeTracksInResponse": true,
                });
                if !snapshot.rotor_deferred.is_empty() {
                    body["feedbacks"] = serde_json::json!(snapshot.rotor_deferred);
                }
                match Self::rotor_post_with_client(
                    &snapshot.client,
                    &snapshot.token,
                    &snapshot.device_header,
                    &format!("{base}/rotor/session/{sid}/tracks"),
                    &body,
                )
                .await
                {
                    Ok(v) => {
                        if let Some((bid, tracks)) = Self::parse_rotor_batch(&v) {
                            deferred_consumed = snapshot.rotor_deferred.len();
                            batch_result = Some((bid, tracks));
                        } else {
                            active_session = None;
                        }
                    }
                    Err(e) if Self::is_transient_rotor_error(&e) => {
                        // Не сбрасываем сессию и не теряем feedbacks при сетевой ошибке / 429 / 401
                        return Err(e);
                    }
                    Err(_) => {
                        // Сессия истекла на сервере (400/404/410) — создадим новую ниже
                        active_session = None;
                    }
                }
            }
        }

        let mut new_settings: Option<Vec<String>> = None;
        let mut session_mode = if active_session.is_some() {
            if snapshot.clone_pending {
                "cloned".to_string()
            } else {
                "continued".to_string()
            }
        } else {
            "new".to_string()
        };
        let mut used_seeds: Vec<String> = Vec::new();
        let (batch_id, raw_tracks) = if let Some(res) = batch_result {
            if let Some(ref tuned) = snapshot.wave_tuned_seeds {
                used_seeds = tuned.iter().map(|s| Self::resolve_wave_seed(s)).collect();
            }
            res
        } else {
            session_mode = "new".to_string();
            let settings = match snapshot.rotor_settings {
                Some(ref s) => s.clone(),
                None => {
                    let fetched = Self::rotor_settings_seeds_with_client(
                        &snapshot.client,
                        &snapshot.token,
                        &snapshot.device_header,
                        base,
                    )
                    .await;
                    if let Some(ref f) = fetched {
                        new_settings = Some(f.clone());
                    }
                    fetched.unwrap_or_default()
                }
            };

            let mut seeds: Vec<String> = Vec::new();
            match snapshot.wave_tuned_seeds {
                Some(ref tuned) if !tuned.is_empty() => {
                    let cleaned: Vec<String> = tuned
                        .iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| Self::resolve_wave_seed(s))
                        .collect();
                    let is_standalone_station = cleaned.iter().any(|s| {
                        s.starts_with("track:")
                            || s.starts_with("genre:")
                            || s.starts_with("artist:")
                            || s.starts_with("album:")
                            || s.starts_with("playlist:")
                    });
                    if is_standalone_station {
                        seeds = cleaned;
                    } else {
                        seeds.push("user:onyourwave".to_string());
                        seeds.extend(cleaned.iter().cloned());
                        // Наследуем неконфликтующие настройки аккаунта (язык/разнообразие) из rotor/wave/last
                        let has_energy = cleaned.iter().any(|s| s.starts_with("settingEnergy:"));
                        let has_mood = cleaned.iter().any(|s| s.starts_with("settingMood:"));
                        for s in &settings {
                            if (has_energy && s.starts_with("settingEnergy:"))
                                || (has_mood && s.starts_with("settingMood:"))
                            {
                                continue;
                            }
                            if !seeds.contains(s) {
                                seeds.push(s.clone());
                            }
                        }
                    }
                }
                _ => {
                    seeds.push("user:onyourwave".to_string());
                    seeds.extend(settings);
                }
            }
            used_seeds = seeds.clone();

            let mut body = serde_json::json!({
                "seeds": seeds,
                "includeTracksInResponse": true,
                "includeWaveModel": true,
                "interactive": true,
            });
            if !queue.is_empty() {
                body["queue"] = serde_json::json!(queue);
            }
            let v = match Self::rotor_post_with_client(
                &snapshot.client,
                &snapshot.token,
                &snapshot.device_header,
                &format!("{base}/rotor/session/new"),
                &body,
            )
            .await
            {
                Ok(resp) if Self::parse_rotor_batch(&resp).is_some() => resp,
                Err(e) if Self::is_transient_rotor_error(&e) => return Err(e),
                Ok(_) | Err(_)
                    if seeds != vec!["user:onyourwave".to_string()] || !queue.is_empty() =>
                {
                    let mut fallback_seeds = vec!["user:onyourwave".to_string()];
                    if let Some(ref acct_settings) =
                        new_settings.as_ref().or(snapshot.rotor_settings.as_ref())
                    {
                        fallback_seeds.extend((*acct_settings).iter().cloned());
                    }
                    used_seeds = fallback_seeds.clone();
                    let fallback_body = serde_json::json!({
                        "seeds": fallback_seeds,
                        "includeTracksInResponse": true,
                        "includeWaveModel": true,
                        "interactive": true,
                    });
                    Self::rotor_post_with_client(
                        &snapshot.client,
                        &snapshot.token,
                        &snapshot.device_header,
                        &format!("{base}/rotor/session/new"),
                        &fallback_body,
                    )
                    .await?
                }
                Ok(resp) => resp,
                Err(e) => return Err(e),
            };

            let sid = Self::parse_rotor_session_id(&v);
            active_session = sid;
            created_new_session = active_session.is_some();
            Self::parse_rotor_batch(&v)
                .ok_or_else(|| ProviderError::Api("Rotor returned empty sequence".into()))?
        };

        let mut radio_started_sent = false;
        if created_new_session {
            if let Some(ref sid) = active_session {
                let fb_body = Self::build_rotor_feedback_body(
                    "radioStarted",
                    None,
                    None,
                    if batch_id.is_empty() {
                        None
                    } else {
                        Some(batch_id.as_str())
                    },
                );
                let client_bg = snapshot.client.clone();
                let token_bg = snapshot.token.clone();
                let dev_bg = snapshot.device_header.clone();
                let url_bg = format!("{base}/rotor/session/{sid}/feedback/");
                tokio::spawn(async move {
                    let _ = Self::rotor_post_with_client(
                        &client_bg,
                        &token_bg,
                        &dev_bg,
                        &url_bg,
                        &fb_body,
                    )
                    .await;
                });
                radio_started_sent = true;
            }
        }

        // Разделяем строгую дедупликацию текущей очереди/текущего батча + дизлайков и мягкое ограничение недавних повторов.
        // Сохраняем точный серверный порядок Rotor и никогда не подменяем /tracks/{id}/similar или лайками.
        let mut hard_exclude: std::collections::HashSet<String> = std::collections::HashSet::new();
        for id in exclude_ids {
            let canon = canonical_yandex_track_id(id);
            let raw = canon.trim_start_matches("ym:").to_string();
            if !raw.is_empty() {
                hard_exclude.insert(raw);
            }
        }
        let disliked_raw: std::collections::HashSet<String> = snapshot
            .disliked_ids
            .iter()
            .map(|id| canonical_yandex_track_id(id).trim_start_matches("ym:").to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let soft_history: std::collections::HashSet<String> =
            snapshot.wave_recent_history.iter().cloned().collect();

        let mut raw_tracks = raw_tracks;
        let mut batch_id = batch_id;
        let mut raw_count = raw_tracks.len() as u32;
        let mut batch_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut after_queue: Vec<Track> = Vec::new();
        let mut excluded_queue_count: u32 = 0;
        let mut filtered_disliked_count: u32 = 0;

        for attempt in 0..=2 {
            for t in &raw_tracks {
                let canon_raw = canonical_yandex_track_id(&t.id)
                    .trim_start_matches("ym:")
                    .to_string();
                if disliked_raw.contains(&canon_raw) {
                    filtered_disliked_count += 1;
                    continue;
                }
                if !batch_seen.insert(canon_raw.clone()) || hard_exclude.contains(&canon_raw) {
                    excluded_queue_count += 1;
                    continue;
                }
                after_queue.push(t.clone());
            }
            if !after_queue.is_empty() || attempt == 2 {
                break;
            }
            let Some(ref sid) = active_session else {
                break;
            };
            let next_body = serde_json::json!({
                "queue": queue,
                "includeTracksInResponse": true,
                "includeWaveModel": true,
            });
            match Self::rotor_post_with_client(
                &snapshot.client,
                &snapshot.token,
                &snapshot.device_header,
                &format!("{base}/rotor/session/{sid}/tracks"),
                &next_body,
            )
            .await
            {
                Ok(v) => {
                    if let Some((next_bid, next_tracks)) = Self::parse_rotor_batch(&v) {
                        batch_id = next_bid;
                        raw_tracks = next_tracks;
                        raw_count += raw_tracks.len() as u32;
                    } else {
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        let mut after_soft: Vec<Track> = Vec::new();
        let mut excluded_history_count: u32 = 0;
        for t in &after_queue {
            let raw_id = t.id.trim_start_matches("ym:").to_string();
            if soft_history.contains(&raw_id) {
                excluded_history_count += 1;
                continue;
            }
            after_soft.push(t.clone());
        }

        let (collected, soft_history_relaxed) =
            if after_soft.len() >= 3 || after_soft.len() == after_queue.len() {
                (after_soft, false)
            } else {
                excluded_history_count = 0;
                (after_queue, true)
            };

        if collected.is_empty() {
            return Err(ProviderError::Api(
                "Моя волна не вернула новых рекомендаций".into(),
            ));
        }

        let new_prev = current.or_else(|| {
            collected
                .first()
                .map(|t| t.id.trim_start_matches("ym:").to_string())
        });

        let diagnostics = RotorBatchDiagnostics {
            session_mode,
            used_seeds,
            raw_count,
            accepted_count: collected.len() as u32,
            excluded_queue_count,
            excluded_history_count,
            filtered_disliked_count,
            soft_history_relaxed,
            deferred_sent_count: deferred_consumed as u32,
            radio_started_sent,
        };

        Ok(RotorFetchOutcome {
            session_id: active_session,
            batch_id,
            new_prev,
            deferred_consumed,
            new_settings,
            tracks: collected,
            raw_tracks,
            diagnostics,
            snapshot_wave_gen: snapshot.wave_generation,
            snapshot_auth_epoch: snapshot.auth_epoch,
        })
    }

    /// Атомарно фиксирует результат Rotor-запроса при совпадении поколения волны и auth_epoch.
    pub fn commit_rotor_fetch(
        &mut self,
        outcome: RotorFetchOutcome,
    ) -> Result<RotorBatch, ProviderError> {
        if self.wave_generation != outcome.snapshot_wave_gen
            || self.auth_epoch() != outcome.snapshot_auth_epoch
        {
            return Err(ProviderError::Api("Stale wave response discarded".into()));
        }

        self.rotor_session = outcome.session_id.clone();
        self.rotor_batch_id = if outcome.batch_id.is_empty() {
            None
        } else {
            Some(outcome.batch_id.clone())
        };
        if let Some(ref p) = outcome.new_prev {
            self.rotor_prev = Some(p.clone());
            self.record_wave_history(p);
        }
        self.clone_pending = false;

        if outcome.new_settings.is_some() && self.rotor_settings.is_none() {
            self.rotor_settings = outcome.new_settings;
        }
        if outcome.deferred_consumed > 0 {
            let drain_n = outcome.deferred_consumed.min(self.rotor_deferred.len());
            self.rotor_deferred.drain(0..drain_n);
        }

        for t in &outcome.tracks {
            self.record_wave_history(&t.id);
        }

        Ok(RotorBatch {
            session: RotorSessionInfo {
                session_id: outcome.session_id.unwrap_or_default(),
                batch_id: self.rotor_batch_id.clone(),
                pumpkin: false,
            },
            tracks: outcome.tracks,
            raw_tracks: outcome.raw_tracks,
            diagnostics: outcome.diagnostics,
        })
    }

    pub fn build_rotor_feedback_body(
        kind: &str,
        track_id: Option<&str>,
        played_sec: Option<f64>,
        batch_id: Option<&str>,
    ) -> serde_json::Value {
        let ts = iso8601_utc_now();
        let mut event = serde_json::json!({ "type": kind, "timestamp": ts });
        if kind == "radioStarted" {
            event["from"] = serde_json::json!("desktop-wave_landing_screen-my_wave-radio-default");
        }
        if let Some(t) = track_id {
            let raw = t.trim_start_matches("ym:");
            if !raw.is_empty() {
                event["trackId"] = serde_json::json!(raw);
            }
        }
        if let Some(p) = played_sec {
            event["totalPlayedSeconds"] = serde_json::json!((p.max(0.0) * 1000.0).round() / 1000.0);
        }
        if let Some(bid) = batch_id.filter(|b| !b.is_empty()) {
            event["batchId"] = serde_json::json!(bid);
        }
        let mut body = serde_json::json!({
            "event": event,
            "from": "desktop-wave_landing_screen-my_wave-radio-default"
        });
        if let Some(bid) = batch_id.filter(|b| !b.is_empty()) {
            body["batchId"] = serde_json::json!(bid);
        }
        body
    }

    /// Синхронно ставит deferred-фидбек (`trackFinished`/`skip`/`dislike`) в буфер текущей сессии
    /// и обновляет `wave_recent_history`. Возвращает `true`, если фидбек поставлен в активную сессию.
    pub fn queue_rotor_feedback(
        &mut self,
        kind: &str,
        track_id: Option<&str>,
        played_sec: Option<f64>,
    ) -> bool {
        if let Some(t) = track_id {
            self.record_wave_history(t);
            if kind == "dislike" {
                let canon = canonical_yandex_track_id(t);
                if let Ok(mut g) = self.disliked_ids.lock() {
                    g.insert(canon);
                }
                self.save_disliked_to_disk();
            }
        }
        if self.rotor_session.is_none() {
            return false;
        }
        let body = Self::build_rotor_feedback_body(
            kind,
            track_id,
            played_sec,
            self.rotor_batch_id.as_deref(),
        );
        if self.rotor_deferred.len() >= MAX_ROTOR_DEFERRED {
            let overflow = self.rotor_deferred.len() + 1 - MAX_ROTOR_DEFERRED;
            self.rotor_deferred.drain(0..overflow);
        }
        self.rotor_deferred.push(body);
        true
    }

    /// Подготавливает данные для отправки `trackStarted` без удержания блокировки.
    pub fn prepare_track_started_request(
        &self,
        track_id: &str,
    ) -> Option<(Client, String, String, String, serde_json::Value)> {
        let token = self.token.clone()?;
        let sid = self.rotor_session.as_ref()?;
        let url = format!("{}/rotor/session/{sid}/feedback/", self.rotor_base_url);
        let body = Self::build_rotor_feedback_body(
            "trackStarted",
            Some(track_id),
            None,
            self.rotor_batch_id.as_deref(),
        );
        Some((self.client.clone(), url, token, self.device_header(), body))
    }

    /// Фидбек события сессии ротора (radioStarted/trackStarted/trackFinished/skip):
    /// при живой сессии уходит сразу, иначе ждёт следующего пакета волны.
    pub async fn rotor_track_event(
        &mut self,
        kind: &str,
        track_id: Option<&str>,
        played_sec: Option<f64>,
    ) {
        if let Some(t) = track_id {
            self.record_wave_history(t);
        }
        let body = Self::build_rotor_feedback_body(
            kind,
            track_id,
            played_sec,
            self.rotor_batch_id.as_deref(),
        );
        // Как в yamusic-rs: skip/dislike/trackFinished накапливаются и уходят вместе со следующим /tracks
        if self.rotor_session.is_some() && matches!(kind, "skip" | "dislike" | "trackFinished") {
            if self.rotor_deferred.len() >= MAX_ROTOR_DEFERRED {
                let overflow = self.rotor_deferred.len() + 1 - MAX_ROTOR_DEFERRED;
                self.rotor_deferred.drain(0..overflow);
            }
            self.rotor_deferred.push(body);
        } else if let Some(ref sid) = self.rotor_session.clone() {
            let url = format!("{}/rotor/session/{sid}/feedback/", self.rotor_base_url);
            let _ = self.rotor_post(&url, &body).await;
        } else if matches!(kind, "skip" | "dislike" | "trackFinished") {
            // Без активной Rotor-сессии не копим мусорные события от чужих контекстов
        } else {
            self.rotor_deferred.push(body);
        }
    }

    /// Выход из контекста волны (плейлист/станция/медиатека) гасит rotor-сессию:
    /// иначе она протянула бы устаревший контекст до следующего запуска волны.
    /// Настройки волны (rotor_settings) и cross-mood история (wave_recent_history) сохраняются.
    pub fn reset_rotor(&mut self) {
        self.rotor_session = None;
        self.rotor_prev = None;
        self.rotor_batch_id = None;
        self.rotor_deferred.clear();
        self.clone_pending = false;
        self.wave_generation = self.wave_generation.wrapping_add(1);
    }

    /// Живая rotor-сессия: пока она есть, поток курует сервер, и локальная
    /// пересортировка хвоста очереди по псевдо-BPM его выдачу не трогает.
    pub fn rotor_active(&self) -> bool {
        self.rotor_session.is_some()
    }

    /// Builds an HTTP `/plays` request without holding any provider lock across `.await`.
    pub fn prepare_play_report_request(
        &self,
        track_id: &str,
        played_sec: f64,
        finished: bool,
        context: &str,
        context_item: &str,
        is_wave: bool,
    ) -> Option<(Client, String, String, String, serde_json::Value)> {
        self.prepare_play_report_request_with_duration(
            track_id,
            played_sec,
            None,
            finished,
            context,
            context_item,
            is_wave,
        )
    }

    pub fn prepare_play_report_request_with_duration(
        &self,
        track_id: &str,
        played_sec: f64,
        track_duration_sec: Option<f64>,
        finished: bool,
        context: &str,
        context_item: &str,
        is_wave: bool,
    ) -> Option<(Client, String, String, String, serde_json::Value)> {
        self.prepare_play_report_request_full(
            track_id,
            played_sec,
            track_duration_sec,
            None,
            finished,
            context,
            context_item,
            is_wave,
        )
    }

    pub fn prepare_play_report_request_full(
        &self,
        track_id: &str,
        played_sec: f64,
        track_duration_sec: Option<f64>,
        play_id: Option<&str>,
        finished: bool,
        context: &str,
        context_item: &str,
        is_wave: bool,
    ) -> Option<(Client, String, String, String, serde_json::Value)> {
        let token = self.token.clone()?;
        let raw = track_id.trim_start_matches("ym:").to_string();
        let ts_iso = iso8601_utc_now();
        let played_clamped = (played_sec.max(0.0).min(3600.0) * 1000.0).round() / 1000.0;
        let track_len = track_duration_sec
            .unwrap_or(played_clamped)
            .max(played_clamped)
            .max(1.0);
        let pid = play_id
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(new_play_id);
        let mut play = serde_json::json!({
            "playId": pid,
            "trackId": raw,
            "from": if is_wave {
                "desktop-wave_landing_screen-my_wave-radio-default"
            } else {
                "desktop-flowly-player"
            },
            "totalPlayedSeconds": played_clamped,
            "endPositionSeconds": played_clamped,
            "trackLengthSeconds": (track_len * 1000.0).round() / 1000.0,
            "timestamp": ts_iso,
            "context": context,
            "contextItem": context_item,
            "audioOutputType": "Speaker",
            "maxPlayerStage": "play",
            "changeReason": if finished { "finish" } else { "skip" },
            "isFromAutoflow": false,
            "isFromPumpkin": false,
        });
        if is_wave {
            if let Some(ref bid) = self.rotor_batch_id {
                play["batchId"] = serde_json::json!(bid);
            }
            if let Some(ref sid) = self.rotor_session {
                play["radioSessionId"] = serde_json::json!(sid);
            }
        }
        let url = format!("{}/plays?clientNow={}", self.rotor_base_url, ts_iso);
        Some((
            self.client.clone(),
            url,
            token,
            self.device_header(),
            serde_json::json!({ "plays": [play] }),
        ))
    }

    /// Executes a prepared `/plays` or `/feedback/` POST request lock-free and returns HTTP status or sanitized error.
    pub async fn send_prepared_post(
        client: Client,
        url: String,
        token: String,
        device_header: String,
        body: serde_json::Value,
    ) -> Result<u16, String> {
        let resp = client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", DESKTOP_CLIENT)
            .header("X-Yandex-Music-Device", device_header)
            .header("X-Yandex-Music-Without-Invocation-Info", "1")
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "timeout".to_string()
                } else {
                    format!("network: {}", e)
                }
            })?;
        let status = resp.status();
        if status.is_success() {
            Ok(status.as_u16())
        } else {
            let body_txt = resp.text().await.unwrap_or_default();
            let clean: String = body_txt
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(160)
                .collect();
            Err(format!("HTTP {}: {}", status.as_u16(), clean.trim()))
        }
    }

    /// Отправка `/plays` с реальным контекстом воспроизведения.
    /// События Rotor (`radioSessionId`, `batchId`, `rotor_deferred`) добавляются ТОЛЬКО в контексте `is_wave`.
    pub async fn report_play_with_context(
        &mut self,
        track_id: &str,
        played_sec: f64,
        finished: bool,
        context: &str,
        context_item: &str,
        is_wave: bool,
    ) {
        let Some(ref token) = self.token.clone() else {
            return;
        };
        let raw = track_id.trim_start_matches("ym:").to_string();
        let ts_iso = iso8601_utc_now();
        let mut play = serde_json::json!({
            "playId": new_play_id(),
            "trackId": raw,
            "from": if is_wave {
                "desktop-wave_landing_screen-my_wave-radio-default"
            } else {
                "ios-flowly-player"
            },
            "totalPlayedSeconds": (played_sec.max(0.0).min(3600.0) * 1000.0).round() / 1000.0,
            "endPositionSeconds": (played_sec.max(0.0).min(3600.0) * 1000.0).round() / 1000.0,
            "timestamp": ts_iso,
            "context": context,
            "contextItem": context_item,
            "audioOutputType": "Speaker",
            "maxPlayerStage": "play",
            "changeReason": if finished { "finish" } else { "skip" },
            "isFromAutoflow": false,
            "isFromPumpkin": false,
        });
        if is_wave {
            if let Some(ref bid) = self.rotor_batch_id {
                play["batchId"] = serde_json::json!(bid);
            }
            if let Some(ref sid) = self.rotor_session {
                play["radioSessionId"] = serde_json::json!(sid);
            }
        }
        let url = format!("{}/plays?clientNow={}", self.rotor_base_url, ts_iso);
        let _ = self
            .client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", DESKTOP_CLIENT)
            .header("X-Yandex-Music-Device", self.device_header())
            .header("X-Yandex-Music-Without-Invocation-Info", "1")
            .json(&serde_json::json!({ "plays": [play] }))
            .send()
            .await;

        if is_wave {
            let kind = if finished { "trackFinished" } else { "skip" };
            self.rotor_track_event(kind, Some(&raw), Some(played_sec))
                .await;
        }
    }

    /// Совместимый метод для legacy/Desktop вызовов: отчитывается как `radio` (`user:onyourwave`).
    pub async fn rotor_report_play(&mut self, track_id: &str, played_sec: f64, finished: bool) {
        self.report_play_with_context(
            track_id,
            played_sec,
            finished,
            "radio",
            "user:onyourwave",
            true,
        )
        .await;
    }

    /// Finalizes a Rotor batch: deduplicates against `seen` without excluding liked tracks
    /// genuinely recommended by Rotor, and returns an explicit error if empty (never falling back to library).
    pub fn finalize_rotor_batch(
        batch: &[Track],
        seen: &mut std::collections::HashSet<String>,
    ) -> Result<Vec<Track>, ProviderError> {
        let mut collected = Vec::new();
        for t in batch {
            if seen.insert(t.id.clone()) {
                collected.push(t.clone());
            }
        }
        if collected.is_empty() {
            return Err(ProviderError::Api(
                "Моя волна не вернула новых рекомендаций".into(),
            ));
        }
        Ok(collected)
    }

    pub async fn fetch_wave_tracks_excluding(
        &mut self,
        exclude_ids: &std::collections::HashSet<String>,
        seed_track_id: Option<&str>,
    ) -> Result<Vec<Track>, ProviderError> {
        let snapshot = self.prepare_rotor_fetch(None)?;
        let outcome = Self::execute_rotor_fetch(snapshot, exclude_ids, seed_track_id).await?;
        let batch = self.commit_rotor_fetch(outcome)?;
        Ok(batch.tracks)
    }

    #[allow(dead_code)]
    pub async fn fetch_wave_tracks(&mut self) -> Result<Vec<Track>, ProviderError> {
        let empty = std::collections::HashSet::new();
        self.fetch_wave_tracks_excluding(&empty, None).await
    }

    pub async fn fetch_similar_tracks(&self, track_id: &str) -> Result<Vec<Track>, ProviderError> {
        let token = self.token.as_deref().ok_or(ProviderError::Unauthorized)?;
        let raw_seed = track_id.trim_start_matches("ym:");
        let sim_url = format!("{}/tracks/{}/similar", self.rotor_base_url, raw_seed);
        let resp = self
            .client
            .get(&sim_url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .send()
            .await?;
        let ok = Self::check_response(resp)?;
        let json: Value = ok
            .json()
            .await
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;
        let mut tracks = Vec::new();
        if let Some(arr) = json["result"]["similarTracks"].as_array() {
            for item in arr {
                if let Some(t) = Self::parse_track(item) {
                    tracks.push(t);
                }
            }
        }
        Ok(tracks)
    }


    pub async fn set_track_dislike_with_context(
        &self,
        track_id: &str,
        is_wave: bool,
    ) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_artists_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let canon = canonical_yandex_track_id(track_id);
        if let Ok(mut g) = self.disliked_ids.lock() {
            g.insert(canon);
        }
        self.save_disliked_to_disk();
        let raw_id = track_id.strip_prefix("ym:").unwrap_or(track_id);
        let url = format!(
            "https://api.music.yandex.net/users/{}/dislikes/tracks/add",
            uid
        );
        self.client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("track-ids", raw_id)])
            .send()
            .await?
            .error_for_status()?;

        if is_wave {
            if let Some(ref sid) = self.rotor_session {
                let fb_url = format!("{}/rotor/session/{sid}/feedback/", self.rotor_base_url);
                let body = Self::build_rotor_feedback_body(
                    "dislike",
                    Some(raw_id),
                    None,
                    self.rotor_batch_id.as_deref(),
                );
                let _ = self.rotor_post(&fb_url, &body).await;
            } else {
                let fb_url = format!(
                    "{}/rotor/station/user:onyourwave/feedback",
                    self.rotor_base_url
                );
                let _ = self
                    .client
                    .post(&fb_url)
                    .header("Authorization", format!("OAuth {}", token))
                    .header("User-Agent", "Yandex-Music-API")
                    .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                    .json(&serde_json::json!({
                        "type": "dislike",
                        "trackId": raw_id
                    }))
                    .send()
                    .await;
            }
        }
        Ok(())
    }

    pub async fn set_track_dislike(&self, track_id: &str) -> Result<(), ProviderError> {
        self.set_track_dislike_with_context(track_id, true).await
    }

    pub async fn remove_track_dislike(&self, track_id: &str) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let raw_id = track_id.strip_prefix("ym:").unwrap_or(track_id);
        let url = format!(
            "https://api.music.yandex.net/users/{}/dislikes/tracks/remove",
            uid
        );
        self.client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("track-ids", raw_id)])
            .send()
            .await?
            .error_for_status()?;
        let canon = canonical_yandex_track_id(track_id);
        if let Ok(mut g) = self.disliked_ids.lock() {
            g.remove(&canon);
        }
        self.save_disliked_to_disk();
        Ok(())
    }

    pub async fn set_track_like(&self, track_id: &str, liked: bool) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let raw_id = track_id.strip_prefix("ym:").unwrap_or(track_id);
        let url = if liked {
            format!(
                "https://api.music.yandex.net/users/{}/likes/tracks/add-multiple",
                uid
            )
        } else {
            format!(
                "https://api.music.yandex.net/users/{}/likes/tracks/remove",
                uid
            )
        };

        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("track-ids", raw_id)])
            .send()
            .await?;

        if resp.status().is_success() {
            *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_artists_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Ok(());
        }

        // Fallback на /add или query-параметр
        let fallback_url = if liked {
            format!(
                "https://api.music.yandex.net/users/{}/likes/tracks/add",
                uid
            )
        } else {
            url
        };
        self.client
            .post(&fallback_url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("track-ids", raw_id)])
            .send()
            .await?
            .error_for_status()?;
        *self.liked_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_ids_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.liked_artists_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }

    pub async fn fetch_playlists(&self) -> Result<Vec<Playlist>, ProviderError> {
        Ok(self.fetch_playlists_with_completeness().await?.items)
    }

    /// Загружает все плейлисты пользователя без жёстких лимитов (bounded concurrency = 6,
    /// батчи треков по 100 шт.) и возвращает признак `is_partial`, если хотя бы один
    /// плейлист не удалось догрузить.
    pub async fn fetch_playlists_with_completeness(
        &self,
    ) -> Result<CollectionLoadResult<Playlist>, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;

        let list_url = format!("https://api.music.yandex.net/users/{}/playlists/list", uid);
        let list_resp = send_idempotent_with_retry(2, || {
            self.client
                .get(&list_url)
                .header("Authorization", format!("OAuth {}", token))
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .header("X-Yandex-Music-Device", self.device_header())
                .send()
        })
        .await?;
        let list_resp = Self::check_response(list_resp)?;
        let json: Value = list_resp
            .json()
            .await
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;

        let mut playlists: Vec<Playlist> = json["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|pl| {
                        let kind = pl["kind"].as_u64()?;
                        let title = pl["title"].as_str()?.to_string();
                        let cover = pl["cover"]["uri"]
                            .as_str()
                            .map(|u| format!("https://{}", u.replace("%%", "400x400")));
                        let owner_uid = pl["owner"]["uid"]
                            .as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| pl["owner"]["uid"].as_str().map(String::from));
                        let owner_name = pl["owner"]["name"]
                            .as_str()
                            .or_else(|| pl["owner"]["login"].as_str())
                            .map(String::from);
                        let is_own = owner_uid
                            .as_deref()
                            .map(|o| o == uid.to_string())
                            .unwrap_or(true);
                        let revision = pl["revision"].as_u64().map(|r| r as u32);
                        Some(Playlist {
                            id: format!("ym-pl:{}", kind),
                            title,
                            description: pl["description"].as_str().map(String::from),
                            source: Some(SourceKind::Yandex),
                            is_local: false,
                            artwork: cover,
                            tracks: Vec::new(),
                            owner_name,
                            owner_uid,
                            kind: Some(kind.to_string()),
                            revision,
                            is_own,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let total_expected = playlists.len();
        let mut is_partial = false;

        if !playlists.is_empty() {
            let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
            let device_hdr = self.device_header();
            let mut set = tokio::task::JoinSet::new();
            for pl in &playlists {
                let kind = pl.id.trim_start_matches("ym-pl:").to_string();
                let client = self.client.clone();
                let tok = token.clone();
                let dev = device_hdr.clone();
                let permit_sem = sem.clone();
                set.spawn(async move {
                    let _permit = permit_sem.acquire_owned().await.ok()?;
                    let url = format!(
                        "https://api.music.yandex.net/users/{}/playlists/{}",
                        uid, kind
                    );
                    let resp = send_idempotent_with_retry(2, || {
                        client
                            .get(&url)
                            .query(&[("rich-tracks", "true")])
                            .header("Authorization", format!("OAuth {}", tok))
                            .header("User-Agent", "Yandex-Music-API")
                            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                            .header("X-Yandex-Music-Device", dev.as_str())
                            .send()
                    })
                    .await
                    .ok()?;
                    let resp = Self::check_response(resp).ok()?;
                    let json: Value = resp.json().await.ok()?;
                    let t_arr = json["result"]["tracks"].as_array()?;

                    // 1. Пробуем распарсить встроенный объект track
                    let mut tracks: Vec<Track> = t_arr
                        .iter()
                        .filter_map(|item| Self::parse_track(&item["track"]))
                        .collect();

                    // 2. Если Яндекс вернул только id треков без объекта track — догружаем батчами по 100
                    if tracks.is_empty() && !t_arr.is_empty() {
                        let ids: Vec<String> = t_arr
                            .iter()
                            .filter_map(|item| {
                                item["id"]
                                    .as_u64()
                                    .map(|n| n.to_string())
                                    .or_else(|| item["id"].as_str().map(String::from))
                                    .or_else(|| item["trackId"].as_u64().map(|n| n.to_string()))
                                    .or_else(|| item["trackId"].as_str().map(String::from))
                            })
                            .collect();
                        for chunk in ids.chunks(100) {
                            let body = format!("track-ids={}", chunk.join(","));
                            if let Ok(tr_resp) = client
                                .post("https://api.music.yandex.net/tracks")
                                .header("Authorization", format!("OAuth {}", tok))
                                .header("User-Agent", "Yandex-Music-API")
                                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                                .header("X-Yandex-Music-Device", dev.as_str())
                                .header("Content-Type", "application/x-www-form-urlencoded")
                                .body(body)
                                .send()
                                .await
                            {
                                if let Ok(tr_resp) = Self::check_response(tr_resp) {
                                    if let Ok(tr_json) = tr_resp.json::<Value>().await {
                                        if let Some(arr) = tr_json["result"].as_array() {
                                            tracks.extend(arr.iter().filter_map(Self::parse_track));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let revision = json["result"]["revision"].as_u64().map(|r| r as u32);
                    Some((format!("ym-pl:{}", kind), tracks, revision))
                });
            }

            while let Some(res) = set.join_next().await {
                match res {
                    Ok(Some((pl_id, tracks, rev))) => {
                        if let Some(target) = playlists.iter_mut().find(|pl| pl.id == pl_id) {
                            target.tracks = tracks;
                            if rev.is_some() {
                                target.revision = rev;
                            }
                        }
                    }
                    _ => {
                        is_partial = true;
                    }
                }
            }
        }

        Ok(CollectionLoadResult {
            items: playlists,
            is_partial,
            total_expected: Some(total_expected),
        })
    }

    pub fn parse_artist_release(r: &Value, fallback_artwork: Option<&str>) -> Option<ArtistRelease> {
        let rid = r["id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| r["id"].as_str().map(String::from))?;
        let r_title = r["title"].as_str().unwrap_or("Релиз").to_string();
        let r_cover = r["coverUri"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(|u| format!("https://{}", u.replace("%%", "400x400")))
            .unwrap_or_else(|| {
                fallback_artwork
                    .map(String::from)
                    .unwrap_or_else(|| crate::models::DEFAULT_ARTWORK_SVG.to_string())
            });
        let r_type = r["type"]
            .as_str()
            .or_else(|| r["metaType"].as_str())
            .map(String::from);
        Some(ArtistRelease {
            external_url: format!("https://music.yandex.ru/album/{}", rid),
            id: rid,
            title: r_title,
            artwork: r_cover,
            year: r["year"].as_u64().map(|y| y as u16),
            release_type: r_type,
            release_date: r["releaseDate"].as_str().map(String::from),
            track_count: r["trackCount"].as_u64().map(|c| c as u32),
        })
    }

    pub fn is_collaboration_release(r: &Value, target_artist_id: &str) -> bool {
        let Some(artists) = r["artists"].as_array() else {
            return false;
        };
        if artists.is_empty() {
            return false;
        }
        let ids: Vec<String> = artists
            .iter()
            .filter_map(|a| {
                a["id"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| a["id"].as_str().map(String::from))
            })
            .collect();
        if ids.len() > 1 {
            return true;
        }
        ids.iter().any(|id| id != target_artist_id)
    }

    pub fn parse_artist_bio(res: &Value) -> Option<String> {
        let raw = res["artist"]["description"]["text"]
            .as_str()
            .or_else(|| res["artist"]["description"].as_str())
            .or_else(|| res["description"]["text"].as_str())?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    pub fn parse_liked_artist_ids(json: &Value) -> Vec<String> {
        json["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| item["id"].as_str().map(String::from))
                            .or_else(|| {
                                item["artist"]["id"]
                                    .as_u64()
                                    .map(|n| n.to_string())
                                    .or_else(|| item["artist"]["id"].as_str().map(String::from))
                            })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn fetch_liked_artist_ids(&self) -> Result<Vec<String>, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let epoch = self.auth_epoch();
        {
            let guard = self
                .liked_artists_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((ts, cached_epoch, ref ids)) = *guard {
                if cached_epoch == epoch && ts.elapsed().unwrap_or_default().as_secs() < 60 {
                    return Ok(ids.clone());
                }
            }
        }
        let uid = self.ensure_uid().await?;
        let url = format!("https://api.music.yandex.net/users/{}/likes/artists", uid);
        let resp = self
            .client
            .get(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .send()
            .await?
            .error_for_status()?;
        let json: Value = resp.json().await?;
        let ids = Self::parse_liked_artist_ids(&json);
        *self
            .liked_artists_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((std::time::SystemTime::now(), epoch, ids.clone()));
        Ok(ids)
    }

    pub async fn set_artist_like(&self, artist_id: &str, liked: bool) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let raw_id = artist_id.strip_prefix("ym:").unwrap_or(artist_id).trim();
        if raw_id.is_empty() {
            return Err(ProviderError::Api("Empty artist id".into()));
        }
        let url = if liked {
            format!(
                "https://api.music.yandex.net/users/{}/likes/artists/add",
                uid
            )
        } else {
            format!(
                "https://api.music.yandex.net/users/{}/likes/artists/remove",
                uid
            )
        };

        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("artist-ids", raw_id)])
            .send()
            .await?;

        if resp.status().is_success() {
            *self
                .liked_artists_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = None;
            return Ok(());
        }

        if liked {
            let fallback_url = format!(
                "https://api.music.yandex.net/users/{}/likes/artists/add-multiple",
                uid
            );
            self.client
                .post(&fallback_url)
                .header("Authorization", format!("OAuth {}", token))
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .form(&[("artist-ids", raw_id)])
                .send()
                .await?
                .error_for_status()?;
        } else {
            resp.error_for_status()?;
        }
        *self
            .liked_artists_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }

    pub async fn fetch_artist_tracks(
        &self,
        artist_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<Track>, ProviderError> {
        let raw_id = artist_id.strip_prefix("ym:").unwrap_or(artist_id).trim();
        if raw_id.is_empty() {
            return Ok(Vec::new());
        }
        let clamped_size = page_size.clamp(1, 100);
        let page_str = page.to_string();
        let size_str = clamped_size.to_string();
        let mut req = self
            .client
            .get(format!(
                "https://api.music.yandex.net/artists/{}/tracks",
                raw_id
            ))
            .query(&[("page", page_str.as_str()), ("page-size", size_str.as_str())])
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
        if let Some(ref token) = self.token {
            req = req.header("Authorization", format!("OAuth {}", token));
        }
        let resp = req.send().await?.error_for_status()?;
        let json: Value = resp.json().await?;
        let mut tracks = Vec::new();
        if let Some(arr) = json["result"]["tracks"].as_array() {
            for item in arr {
                if let Some(tr) = Self::parse_track(item) {
                    tracks.push(tr);
                }
            }
        }
        Ok(tracks)
    }


    pub async fn fetch_artist_info(
        &self,
        artist_name: &str,
    ) -> Result<Option<ArtistYandexInfo>, ProviderError> {
        let trimmed = artist_name.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        let primary = trimmed
            .split(&[',', '&'][..])
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed);

        // Сначала основной артист (до запятой/&) — поиск по полной строке
        // вида «euro91, Someone» даёт чужую страницу
        let mut candidates = vec![primary.to_string()];
        if primary != trimmed {
            candidates.push(trimmed.to_string());
        }

        let mut found_artist: Option<Value> = None;
        for query in &candidates {
            let mut req = self
                .client
                .get("https://api.music.yandex.net/search")
                .query(&[("text", query.as_str()), ("type", "artist"), ("page", "0")])
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
            if let Some(ref token) = self.token {
                req = req.header("Authorization", format!("OAuth {}", token));
            }
            if let Ok(resp) = req.send().await {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        if let Some(arr) = json["result"]["artists"]["results"].as_array() {
                            // Берём ТОЛЬКО совпадение по имени (точное или явное вхождение):
                            // вслепую брать первый результат поиска = открыть чужого артиста
                            let ql = query.to_lowercase();
                            let mut best: Option<&Value> = None;
                            let mut best_score = 0i32;
                            for a in arr {
                                let name = a["name"].as_str().unwrap_or("").trim().to_lowercase();
                                if name.is_empty() {
                                    continue;
                                }
                                let mut points = 0i32;
                                if name == ql {
                                    points = 3;
                                } else if name.contains(&ql) || ql.contains(&name) {
                                    points = 2;
                                }
                                if points > best_score {
                                    best_score = points;
                                    best = Some(a);
                                }
                            }
                            if let Some(a) = best.filter(|_| best_score >= 2) {
                                found_artist = Some(a.clone());
                                break;
                            }
                            // Совпадения нет — пробуем следующий кандидат, а не чужого артиста
                        }
                    }
                }
            }
        }

        let Some(artist_val) = found_artist else {
            return Ok(None);
        };

        let artist_id = artist_val["id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| artist_val["id"].as_str().map(String::from));
        let Some(artist_id) = artist_id else {
            return Ok(None);
        };

        let name = artist_val["name"].as_str().unwrap_or(primary).to_string();
        let mut artwork = artist_val["cover"]["uri"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(|u| format!("https://{}", u.replace("%%", "1000x1000")));

        let mut req = self
            .client
            .get(format!(
                "https://api.music.yandex.net/artists/{}/brief-info",
                artist_id
            ))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
        if let Some(ref token) = self.token {
            req = req.header("Authorization", format!("OAuth {}", token));
        }

        let mut monthly_listeners: Option<u64> = None;
        let mut latest_release: Option<ArtistRelease> = None;
        let mut similar_artists: Vec<crate::models::SimilarArtist> = Vec::new();
        let mut albums: Vec<ArtistRelease> = Vec::new();
        let mut singles: Vec<ArtistRelease> = Vec::new();
        let mut eps: Vec<ArtistRelease> = Vec::new();
        let mut appearances: Vec<ArtistRelease> = Vec::new();
        let mut popular_tracks: Vec<Track> = Vec::new();
        let mut genres: Vec<String> = Vec::new();
        let mut bio: Option<String> = None;

        if let Ok(resp) = req.send().await {
            if let Ok(ok_r) = resp.error_for_status() {
                if let Ok(brief) = ok_r.json::<Value>().await {
                    let res = &brief["result"];
                    if artwork.is_none() {
                        artwork = res["artist"]["cover"]["uri"]
                            .as_str()
                            .or_else(|| res["artist"]["ogImage"].as_str())
                            .filter(|u| !u.is_empty())
                            .map(|u| format!("https://{}", u.replace("%%", "1000x1000")));
                    }
                    bio = Self::parse_artist_bio(res);
                    if let Some(g_arr) = res["artist"]["genres"].as_array() {
                        for g in g_arr.iter().take(6) {
                            if let Some(gs) = g.as_str().filter(|s| !s.is_empty()) {
                                genres.push(gs.to_string());
                            }
                        }
                    }
                    monthly_listeners = res["stats"]["lastMonthListeners"]
                        .as_u64()
                        .or_else(|| res["artist"]["stats"]["lastMonthListeners"].as_u64())
                        .or_else(|| res["lastMonthListeners"].as_u64());

                    let fallback_art = artwork.as_deref();
                    let rel_val = res["lastReleases"]
                        .as_array()
                        .and_then(|a| a.first())
                        .or_else(|| res["albums"].as_array().and_then(|a| a.first()));

                    if let Some(r) = rel_val {
                        latest_release = Self::parse_artist_release(r, fallback_art);
                    }

                    let mut seen_rel_ids = std::collections::HashSet::new();
                    let mut seen_app_ids = std::collections::HashSet::new();
                    let mut classify_release = |r: &Value| {
                        let Some(rel) = Self::parse_artist_release(r, fallback_art) else {
                            return;
                        };
                        if Self::is_collaboration_release(r, &artist_id)
                            && seen_app_ids.insert(rel.id.clone())
                            && appearances.len() < 24
                        {
                            appearances.push(rel.clone());
                        }
                        if !seen_rel_ids.insert(rel.id.clone()) {
                            return;
                        }
                        let rtype = rel.release_type.as_deref().unwrap_or("").to_lowercase();
                        if rtype == "ep" {
                            if eps.len() < 24 {
                                eps.push(rel);
                            }
                        } else if rtype == "single" {
                            if singles.len() < 24 {
                                singles.push(rel);
                            }
                        } else if albums.len() < 24 {
                            albums.push(rel);
                        }
                    };

                    if let Some(alb_arr) = res["albums"].as_array() {
                        for r in alb_arr.iter().take(48) {
                            classify_release(r);
                        }
                    }
                    if let Some(last_arr) = res["lastReleases"].as_array() {
                        for r in last_arr.iter().take(24) {
                            classify_release(r);
                        }
                    }
                    if let Some(also_arr) = res["alsoInAlbums"].as_array() {
                        for r in also_arr.iter().take(24) {
                            if let Some(rel) = Self::parse_artist_release(r, fallback_art) {
                                if seen_app_ids.insert(rel.id.clone()) && appearances.len() < 24 {
                                    appearances.push(rel);
                                }
                            }
                        }
                    }
                    if let Some(pop_arr) = res["popularTracks"].as_array() {
                        for t in pop_arr.iter().take(20) {
                            if let Some(tr) = Self::parse_track(t) {
                                popular_tracks.push(tr);
                            }
                        }
                    }

                    if let Some(sim_arr) = res["similarArtists"].as_array() {
                        for sa in sim_arr.iter().take(12) {
                            let sid = sa["id"]
                                .as_u64()
                                .map(|n| n.to_string())
                                .or_else(|| sa["id"].as_str().map(String::from));
                            let Some(sid) = sid else { continue };
                            let sname = sa["name"].as_str().unwrap_or("").trim().to_string();
                            if sname.is_empty() {
                                continue;
                            }
                            let scover = sa["cover"]["uri"]
                                .as_str()
                                .filter(|u| !u.is_empty())
                                .map(|u| format!("https://{}", u.replace("%%", "200x200")));
                            similar_artists.push(crate::models::SimilarArtist {
                                id: sid,
                                name: sname,
                                artwork: scover,
                            });
                        }
                    }
                }
            }
        }

        // Fallback для слушателей за месяц через web handler, если brief-info не вернул stats
        if monthly_listeners.is_none() {
            if let Ok(resp) = self
                .client
                .get("https://music.yandex.ru/handlers/artist.jsx")
                .query(&[
                    ("artist", artist_id.as_str()),
                    ("what", "info"),
                    ("lang", "ru"),
                ])
                .header(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                )
                .send()
                .await
            {
                if let Ok(json) = resp.json::<Value>().await {
                    monthly_listeners = json["stats"]["lastMonthListeners"]
                        .as_u64()
                        .or_else(|| json["artist"]["stats"]["lastMonthListeners"].as_u64());
                }
            }
        }

        Ok(Some(ArtistYandexInfo {
            external_url: format!("https://music.yandex.ru/artist/{}", artist_id),
            id: artist_id,
            name,
            artwork,
            monthly_listeners,
            latest_release,
            similar_artists,
            albums,
            singles,
            eps,
            appearances,
            popular_tracks,
            all_tracks: Vec::new(),
            genres,
            bio,
        }))
    }

    pub async fn fetch_artist_preview_track(
        &self,
        artist_id: &str,
        artist_name: &str,
    ) -> Result<Option<Track>, ProviderError> {
        let mut picked: Option<Track> = None;
        if !artist_id.trim().is_empty() {
            let mut req = self
                .client
                .get(format!(
                    "https://api.music.yandex.net/artists/{}/tracks",
                    artist_id.trim()
                ))
                .query(&[("page", "0"), ("page-size", "3")])
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
            if let Some(ref token) = self.token {
                req = req.header("Authorization", format!("OAuth {}", token));
            }
            if let Ok(resp) = req.send().await {
                if let Ok(ok_r) = resp.error_for_status() {
                    if let Ok(json) = ok_r.json::<Value>().await {
                        picked = json["result"]["tracks"]
                            .as_array()
                            .and_then(|arr| arr.iter().find_map(Self::parse_track));
                    }
                }
            }
        }
        if picked.is_none() && !artist_name.trim().is_empty() {
            if let Ok(list) = self.search(artist_name.trim()).await {
                picked = list.into_iter().next();
            }
        }
        if let Some(mut t) = picked {
            if let Ok(Some(url)) = self.resolve_playback_url(&t.id).await {
                t.playback_url = Some(url);
            }
            return Ok(Some(t));
        }
        Ok(None)
    }

    pub async fn search_page(&self, query: &str, page: u32) -> Result<Vec<Track>, ProviderError> {
        let token = self.token.as_ref().ok_or(ProviderError::Unauthorized)?;
        let page_str = page.to_string();
        let resp = send_idempotent_with_retry(2, || {
            self.client
                .get("https://api.music.yandex.net/search")
                .query(&[
                    ("text", query),
                    ("type", "track"),
                    ("page", page_str.as_str()),
                ])
                .header("Authorization", format!("OAuth {}", token))
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .header("X-Yandex-Music-Device", self.device_header())
                .send()
        })
        .await?;
        let resp = Self::check_response(resp)?;

        let json: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;
        Ok(json["result"]["tracks"]["results"]
            .as_array()
            .map(|arr| arr.iter().filter_map(Self::parse_track).collect())
            .unwrap_or_default())
    }

    pub async fn fetch_album_tracks(&self, album_id: &str) -> Result<Vec<Track>, ProviderError> {
        let clean_id = album_id.trim();
        if clean_id.is_empty() {
            return Ok(Vec::new());
        }
        let mut req = self
            .client
            .get(format!(
                "https://api.music.yandex.net/albums/{}/with-tracks",
                clean_id
            ))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
        if let Some(ref token) = self.token {
            req = req.header("Authorization", format!("OAuth {}", token));
        }
        let resp = req.send().await?.error_for_status()?;
        let json: Value = resp.json().await?;
        let mut tracks = Vec::new();
        if let Some(volumes) = json["result"]["volumes"].as_array() {
            for vol in volumes {
                if let Some(arr) = vol.as_array() {
                    for t in arr {
                        if let Some(parsed) = Self::parse_track(t) {
                            tracks.push(parsed);
                        }
                    }
                }
            }
        }
        Ok(tracks)
    }

    pub fn parse_album_details(res: &Value, album_id: &str) -> Option<AlbumDetails> {
        let id = res["id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| res["id"].as_str().map(String::from))
            .unwrap_or_else(|| album_id.to_string());
        let title = res["title"].as_str()?.to_string();
        let artist_name = res["artists"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown Artist".to_string());
        let cover_uri = res["coverUri"].as_str().unwrap_or("");
        let artwork = if cover_uri.is_empty() {
            crate::models::DEFAULT_ARTWORK_SVG.to_string()
        } else {
            format!("https://{}", cover_uri.replace("%%", "1000x1000"))
        };
        let release_type = res["type"]
            .as_str()
            .or_else(|| res["metaType"].as_str())
            .map(String::from);
        let year = res["year"].as_u64().map(|y| y as u16);
        let release_date = res["releaseDate"].as_str().map(String::from);
        let genre = res["genre"].as_str().map(String::from);
        let labels = res["labels"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|l| l["name"].as_str().or_else(|| l.as_str()))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        let mut discs: Vec<Vec<Track>> = Vec::new();
        if let Some(volumes) = res["volumes"].as_array() {
            for vol in volumes {
                if let Some(arr) = vol.as_array() {
                    let parsed_disc: Vec<Track> = arr.iter().filter_map(Self::parse_track).collect();
                    if !parsed_disc.is_empty() {
                        discs.push(parsed_disc);
                    }
                }
            }
        }

        Some(AlbumDetails {
            external_url: format!("https://music.yandex.ru/album/{}", id),
            id,
            title,
            artist_name,
            artwork,
            release_type,
            year,
            release_date,
            genre,
            labels,
            discs,
            })
    }

    pub async fn fetch_album_details(
        &self,
        album_id: &str,
    ) -> Result<Option<AlbumDetails>, ProviderError> {
        let clean_id = album_id.trim();
        if clean_id.is_empty() {
            return Ok(None);
        }
        let mut req = self
            .client
            .get(format!(
                "https://api.music.yandex.net/albums/{}/with-tracks",
                clean_id
            ))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
        if let Some(ref token) = self.token {
            req = req.header("Authorization", format!("OAuth {}", token));
        }
        let resp = req.send().await?.error_for_status()?;
        let json: Value = resp.json().await?;
        Ok(Self::parse_album_details(&json["result"], clean_id))
    }

    pub async fn fetch_liked_album_ids(&self) -> Result<Vec<String>, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let resp = self
            .client
            .get(format!(
                "https://api.music.yandex.net/users/{}/likes/albums",
                uid
            ))
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .send()
            .await?
            .error_for_status()?;
        let json: Value = resp.json().await?;
        let ids = json["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item["id"]
                            .as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| item["id"].as_str().map(String::from))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ids)
    }

    pub async fn set_album_like(&self, album_id: &str, liked: bool) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let clean = album_id.trim();
        let url = if liked {
            format!(
                "https://api.music.yandex.net/users/{}/likes/albums/add",
                uid
            )
        } else {
            format!(
                "https://api.music.yandex.net/users/{}/likes/albums/remove",
                uid
            )
        };
        self.client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("album-ids", clean)])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn fetch_liked_playlist_ids(&self) -> Result<Vec<String>, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let resp = self
            .client
            .get(format!(
                "https://api.music.yandex.net/users/{}/likes/playlists",
                uid
            ))
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .send()
            .await?
            .error_for_status()?;
        let json: Value = resp.json().await?;
        let ids = json["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let pl = if item["playlist"].is_object() {
                            &item["playlist"]
                        } else {
                            item
                        };
                        let kind = pl["kind"]
                            .as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| pl["kind"].as_str().map(String::from))?;
                        Some(format!("ym-pl:{}", kind))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ids)
    }

    pub async fn set_playlist_like(
        &self,
        owner_uid: &str,
        kind: &str,
        liked: bool,
    ) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let url = if liked {
            format!(
                "https://api.music.yandex.net/users/{}/likes/playlists/add",
                uid
            )
        } else {
            format!(
                "https://api.music.yandex.net/users/{}/likes/playlists/remove",
                uid
            )
        };
        let pid = format!("{}:{}", owner_uid.trim(), kind.trim());
        self.client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("playlist-ids", pid.as_str())])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub fn parse_playlist_change_response(json: &Value) -> Result<u32, ProviderError> {
        if let Some(err_name) = json["error"]["name"].as_str() {
            let msg = json["error"]["message"]
                .as_str()
                .unwrap_or(err_name)
                .to_string();
            return Err(ProviderError::Api(format!("{}: {}", err_name, msg)));
        }
        if let Some(rev) = json["result"]["revision"].as_u64() {
            return Ok(rev as u32);
        }
        Err(ProviderError::InvalidResponse(
            "Missing playlist revision in response".into(),
        ))
    }

    pub async fn rename_yandex_playlist(
        &self,
        kind: &str,
        new_title: &str,
    ) -> Result<(), ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let url = format!(
            "https://api.music.yandex.net/users/{}/playlists/{}/name",
            uid,
            kind.trim()
        );
        // Non-idempotent mutation: single POST without automatic retry
        self.client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("value", new_title.trim())])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn remove_track_from_yandex_playlist(
        &self,
        kind: &str,
        revision: u32,
        from_index: u32,
        to_index: u32,
    ) -> Result<u32, ProviderError> {
        let token = self.token.clone().ok_or(ProviderError::Unauthorized)?;
        let uid = self.ensure_uid().await?;
        let diff = serde_json::json!([{
            "op": "delete",
            "from": from_index,
            "to": to_index
        }])
        .to_string();
        let rev_str = revision.to_string();
        let url = format!(
            "https://api.music.yandex.net/users/{}/playlists/{}/change",
            uid,
            kind.trim()
        );
        // Non-idempotent playlist diff: NEVER auto-retry POST /change to prevent duplicate deletes
        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("OAuth {}", token))
            .header("User-Agent", "Yandex-Music-API")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[
                ("kind", kind.trim()),
                ("revision", rev_str.as_str()),
                ("diff", diff.as_str()),
            ])
            .send()
            .await?;
        let status = resp.status();
        let json: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;
        if !status.is_success() {
            return Self::parse_playlist_change_response(&json)
                .and_then(|_| Err(ProviderError::Api(format!("HTTP {}", status))));
        }
        Self::parse_playlist_change_response(&json)
    }
}

#[async_trait]
impl MusicProvider for YandexMusicProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Yandex
    }

    fn health_check_url(&self) -> &'static str {
        "https://api.music.yandex.net"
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

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_search: true,
            can_stream_in_app: self.token.is_some(),
            can_remote_control: false,
            can_seek: true,
            can_control_volume: true,
            can_read_library: self.token.is_some(),
            can_read_playlists: self.token.is_some(),
            auth_method: "Yandex OAuth Token".to_string(),
            playback_note: if self.token.is_some() {
                "Прямое воспроизведение через официальный поток Яндекс Музыки".to_string()
            } else {
                "Подключите OAuth-токен для доступа к вашим трекам и воспроизведению".to_string()
            },
        }
    }

    fn auth_status(&self) -> AuthStatus {
        AuthStatus {
            source: SourceKind::Yandex,
            connected: self.token.is_some(),
            account_name: self.account_name.clone(),
            capabilities: self.capabilities(),
        }
    }

    async fn search(&self, query: &str) -> Result<Vec<Track>, ProviderError> {
        self.search_page(query, 0).await
    }

    async fn resolve_playback_url(&self, track_id: &str) -> Result<Option<String>, ProviderError> {
        let token = self.token.as_ref().ok_or(ProviderError::Unauthorized)?;
        let raw_id = track_id.strip_prefix("ym:").unwrap_or(track_id);
        let start_epoch = self.auth_epoch();
        let quality = self.quality;
        let now = std::time::SystemTime::now();

        // Кэш с TTL: preload_next_track и next_track резолвят один трек дважды подряд —
        // без кэша получались разные CDN-хосты и предзагруженная дека перезагружалась
        {
            let mut cache = self.resolve_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = cache.get(raw_id) {
                if now < cached.expires_at
                    && cached.quality == quality
                    && cached.epoch == start_epoch
                {
                    return Ok(Some(cached.url.clone()));
                }
                cache.remove(raw_id);
            }
        }

        // Если качество = 0 (Превосходное), сначала пробуем получить FLAC через get-file-info
        // (UGC-треки с UUID не бывают lossless FLAC — пропускаем лишний запрос)
        if quality == 0 && !raw_id.contains('-') {
            if let Ok(Some(flac_url)) = self
                .fetch_file_info_url(raw_id, "lossless", "flac-mp4,flac")
                .await
            {
                if self.auth_epoch() == start_epoch {
                    let mut cache = self.resolve_cache.lock().unwrap_or_else(|e| e.into_inner());
                    if cache.len() > 64 {
                        cache.retain(|_, v| now < v.expires_at);
                        if cache.len() > 64 {
                            cache.clear();
                        }
                    }
                    cache.insert(
                        raw_id.to_string(),
                        CachedResolvedUrl {
                            url: flac_url.clone(),
                            expires_at: std::time::SystemTime::now()
                                + std::time::Duration::from_secs(RESOLVE_URL_TTL_SECS),
                            quality,
                            epoch: start_epoch,
                        },
                    );
                }
                return Ok(Some(flac_url));
            }
        }

        let info_url = format!(
            "https://api.music.yandex.net/tracks/{}/download-info",
            raw_id
        );
        let info_resp = send_idempotent_with_retry(2, || {
            self.http_client()
                .get(&info_url)
                .header("Authorization", format!("OAuth {}", token))
                .send()
        })
        .await?
        .error_for_status()?;

        let info_json: Value = info_resp.json().await?;
        let best = info_json["result"]
            .as_array()
            .and_then(|arr| Self::select_best_mp3_info(arr, quality))
            .ok_or_else(|| ProviderError::Api("Поток воспроизведения недоступен".into()))?;

        if best["direct"].as_bool() == Some(true) {
            if let Some(direct_url) = best["url"]
                .as_str()
                .or_else(|| best["downloadInfoUrl"].as_str())
                .filter(|u| u.starts_with("http"))
            {
                if self.auth_epoch() == start_epoch {
                    let mut cache = self.resolve_cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.insert(
                        raw_id.to_string(),
                        CachedResolvedUrl {
                            url: direct_url.to_string(),
                            expires_at: std::time::SystemTime::now()
                                + std::time::Duration::from_secs(RESOLVE_URL_TTL_SECS),
                            quality,
                            epoch: start_epoch,
                        },
                    );
                }
                return Ok(Some(direct_url.to_string()));
            }
        }

        let download_info_url = best["downloadInfoUrl"]
            .as_str()
            .ok_or_else(|| ProviderError::Api("Отсутствует downloadInfoUrl".into()))?;

        let xml = send_idempotent_with_retry(1, || {
            self.client
                .get(download_info_url)
                .header("Authorization", format!("OAuth {}", token))
                .send()
        })
        .await?
        .error_for_status()?
        .text()
        .await?;

        let host = extract_xml_tag(&xml, "host")
            .ok_or_else(|| ProviderError::Api("XML host missing".into()))?;
        let path = extract_xml_tag(&xml, "path")
            .ok_or_else(|| ProviderError::Api("XML path missing".into()))?;
        let ts = extract_xml_tag(&xml, "ts")
            .ok_or_else(|| ProviderError::Api("XML ts missing".into()))?;
        let s =
            extract_xml_tag(&xml, "s").ok_or_else(|| ProviderError::Api("XML s missing".into()))?;

        let sign_src = format!(
            "XGRlBW9FXlekgbPrRHuSiA{}{}",
            path.trim_start_matches('/'),
            s
        );
        let mut hasher = Md5::new();
        hasher.update(sign_src.as_bytes());
        let sign = format!("{:x}", hasher.finalize());

        let url = format!("https://{}/get-mp3/{}/{}{}", host, sign, ts, path);
        if self.auth_epoch() == start_epoch {
            let mut cache = self.resolve_cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() > 64 {
                cache.retain(|_, v| now < v.expires_at);
                if cache.len() > 64 {
                    cache.clear();
                }
            }
            cache.insert(
                raw_id.to_string(),
                CachedResolvedUrl {
                    url: url.clone(),
                    expires_at: std::time::SystemTime::now()
                        + std::time::Duration::from_secs(RESOLVE_URL_TTL_SECS),
                    quality,
                    epoch: start_epoch,
                },
            );
        }
        Ok(Some(url))
    }
}

impl YandexMusicProvider {
    /// Pure MP3 bitrate selector:
    /// - `quality == 2`: economical (lowest MP3 bitrate)
    /// - `quality == 1`: optimal (highest MP3 bitrate up to 320 kbps)
    /// - `quality == 0`: best available MP3 fallback (highest MP3)
    pub fn select_best_mp3_info(arr: &[Value], quality: u8) -> Option<&Value> {
        let mut mp3s: Vec<&Value> = arr
            .iter()
            .filter(|item| item["codec"].as_str() == Some("mp3"))
            .collect();
        mp3s.sort_by_key(|item| item["bitrateInKbps"].as_u64().unwrap_or(0));
        match quality {
            2 => mp3s.first().copied(),
            1 => mp3s
                .iter()
                .rev()
                .find(|item| item["bitrateInKbps"].as_u64().unwrap_or(0) <= 320)
                .copied()
                .or_else(|| mp3s.last().copied()),
            _ => mp3s.last().copied(),
        }
        .or_else(|| arr.first())
    }

    async fn fetch_file_info_url(
        &self,
        track_id: &str,
        quality: &str,
        codecs: &str,
    ) -> Result<Option<String>, ProviderError> {
        let token = self.token.as_ref().ok_or(ProviderError::Unauthorized)?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();
        let transports = "raw";
        let payload = format!("{ts}{track_id}{quality}{codecs}{transports}").replace(',', "");
        let mut mac = Hmac::<Sha256>::new_from_slice(SIGN_KEY.as_bytes())
            .map_err(|e| ProviderError::Api(format!("hmac: {e}")))?;
        mac.update(payload.as_bytes());
        let mut sg = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        sg.pop();

        let resp = send_idempotent_with_retry(2, || {
            self.http_client()
                .get("https://api.music.yandex.net/get-file-info")
                .header("Authorization", format!("OAuth {}", token))
                .header("User-Agent", "Yandex-Music-API")
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .query(&[
                    ("ts", ts.as_str()),
                    ("trackId", track_id),
                    ("quality", quality),
                    ("codecs", codecs),
                    ("transports", transports),
                    ("sign", sg.as_str()),
                ])
                .send()
        })
        .await?
        .error_for_status()?;
        let v: Value = resp.json().await?;
        let di = &v["result"]["downloadInfo"];
        let codec = di["codec"].as_str().unwrap_or("");
        if !codec.starts_with("flac") {
            return Ok(None);
        }
        let url = di["url"]
            .as_str()
            .or_else(|| di["urls"][0].as_str())
            .map(String::from);
        Ok(url)
    }

    /// Старт входа по коду устройства (ya.ru/device)
    pub async fn start_device_auth(&self) -> Result<(String, String, u64), ProviderError> {
        let form = [
            ("client_id", "23cabbbdc6cd418abb4b39c32c41195d"),
            ("device_id", self.device_id.as_str()),
            ("device_name", "Flowly (iOS)"),
            ("scope", "music:content music:read music:write"),
        ];
        let resp = match self
            .client
            .post("https://oauth.yandex.ru/device/code")
            .form(&form)
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => {
                // Fallback to system-DNS/proxy client if custom DoH/no_proxy client fails on mobile network
                let fallback = Client::builder()
                    .http1_only()
                    .connect_timeout(std::time::Duration::from_secs(10))
                    .read_timeout(std::time::Duration::from_secs(20))
                    .build()
                    .unwrap_or_else(|_| self.client.clone());
                fallback
                    .post("https://oauth.yandex.ru/device/code")
                    .form(&form)
                    .send()
                    .await?
            }
        };
        let v: Value = resp.json().await?;
        let device_code = v["device_code"].as_str().map(String::from).ok_or_else(|| {
            ProviderError::Api(
                v["error_description"]
                    .as_str()
                    .unwrap_or("Не удалось получить код")
                    .into(),
            )
        })?;
        let user_code = v["user_code"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| ProviderError::Api("Отсутствует user_code".into()))?;
        let interval = v["interval"].as_u64().unwrap_or(5).max(2);
        Ok((device_code, user_code, interval))
    }

    /// Опрос токена по device_code; Ok(Some(token)) — готов, Ok(None) — пользователь ещё вводит код
    pub async fn poll_device_auth(
        &self,
        device_code: &str,
    ) -> Result<Option<String>, ProviderError> {
        let form = [
            ("grant_type", "device_code"),
            ("code", device_code),
            ("client_id", "23cabbbdc6cd418abb4b39c32c41195d"),
            ("client_secret", "53bc75238f0c4d08a118e51fe9203300"),
        ];
        let resp = match self
            .client
            .post("https://oauth.yandex.ru/token")
            .form(&form)
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => {
                let fallback = Client::builder()
                    .http1_only()
                    .connect_timeout(std::time::Duration::from_secs(10))
                    .read_timeout(std::time::Duration::from_secs(20))
                    .build()
                    .unwrap_or_else(|_| self.client.clone());
                fallback
                    .post("https://oauth.yandex.ru/token")
                    .form(&form)
                    .send()
                    .await?
            }
        };
        let v: Value = resp.json().await?;
        if let Some(tok) = v["access_token"].as_str() {
            return Ok(Some(tok.to_string()));
        }
        match v["error"].as_str() {
            Some("authorization_pending") | Some("slow_down") => Ok(None),
            _ => Err(ProviderError::Api(
                v["error_description"]
                    .as_str()
                    .unwrap_or("Вход не удался или код истёк")
                    .into(),
            )),
        }
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitrate_selection_quality_0_1_2() {
        let arr = vec![
            serde_json::json!({"codec": "mp3", "bitrateInKbps": 128, "downloadInfoUrl": "u128"}),
            serde_json::json!({"codec": "mp3", "bitrateInKbps": 192, "downloadInfoUrl": "u192"}),
            serde_json::json!({"codec": "mp3", "bitrateInKbps": 320, "downloadInfoUrl": "u320"}),
            serde_json::json!({"codec": "aac", "bitrateInKbps": 256, "downloadInfoUrl": "uaac"}),
        ];

        assert_eq!(
            YandexMusicProvider::select_best_mp3_info(&arr, 2)
                .and_then(|v| v["bitrateInKbps"].as_u64()),
            Some(128)
        );
        // quality == 1 ("Оптимальное 320") must select 320 kbps, NOT 192 kbps.
        assert_eq!(
            YandexMusicProvider::select_best_mp3_info(&arr, 1)
                .and_then(|v| v["bitrateInKbps"].as_u64()),
            Some(320)
        );
        assert_eq!(
            YandexMusicProvider::select_best_mp3_info(&arr, 0)
                .and_then(|v| v["bitrateInKbps"].as_u64()),
            Some(320)
        );
    }

    #[test]
    fn account_switching_increments_epoch_and_clears_caches() {
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), None, None);
        let e0 = ym.auth_epoch();
        ym.set_credentials(Some("tok_a".into()), Some("User A".into()), Some(1001));
        let e1 = ym.auth_epoch();
        assert!(e1 > e0);
        assert_eq!(ym.account_scope(), "ym_uid_1001");

        {
            let mut cache = ym.resolve_cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.insert(
                "42".into(),
                CachedResolvedUrl {
                    url: "https://cdn.example/42.mp3".into(),
                    expires_at: std::time::SystemTime::now() + std::time::Duration::from_secs(300),
                    quality: 1,
                    epoch: e1,
                },
            );
        }
        {
            let mut liked = ym.liked_cache.lock().unwrap_or_else(|e| e.into_inner());
            *liked = Some((std::time::SystemTime::now(), e1, Vec::new()));
        }

        ym.set_credentials(Some("tok_b".into()), Some("User B".into()), Some(2002));
        assert!(ym.auth_epoch() > e1);
        assert_eq!(ym.account_scope(), "ym_uid_2002");
        assert!(ym.resolve_cache.lock().unwrap().is_empty());
        assert!(ym.liked_cache.lock().unwrap().is_none());
    }

    #[test]
    fn resolve_cache_invalidation_removes_entry() {
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("t".into()), None);
        ym.set_credentials(Some("t".into()), None, Some(77));
        let e = ym.auth_epoch();
        ym.resolve_cache.lock().unwrap().insert(
            "999".into(),
            CachedResolvedUrl {
                url: "https://cdn.example/999.mp3".into(),
                expires_at: std::time::SystemTime::now() + std::time::Duration::from_secs(300),
                quality: 1,
                epoch: e,
            },
        );
        ym.invalidate_resolved_url("ym:999");
        assert!(!ym.resolve_cache.lock().unwrap().contains_key("999"));
    }

    #[test]
    fn rotor_empty_or_invalid_response_never_falls_back_to_library() {
        let empty_json = serde_json::json!({"result": {"batchId": "b1", "sequence": []}});
        assert!(YandexMusicProvider::parse_rotor_batch(&empty_json).is_none());

        let mut seen = std::collections::HashSet::new();
        let err = YandexMusicProvider::finalize_rotor_batch(&[], &mut seen);
        assert!(err.is_err());

        // Valid track in Rotor batch is preserved even if caller also likes it.
        let t = YandexMusicProvider::parse_track(&serde_json::json!({
            "id": "123",
            "title": "Wave Track",
            "artists": [{"name": "Artist"}],
            "albums": [{"title": "Album"}],
            "durationMs": 180000
        }))
        .unwrap();
        let ok = YandexMusicProvider::finalize_rotor_batch(&[t.clone(), t], &mut seen).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].id, "ym:123");
        assert!(ok[0].is_available);

        let blocked = YandexMusicProvider::parse_track(&serde_json::json!({
            "id": "124",
            "title": "Blocked",
            "available": false,
            "durationMs": 180000
        }))
        .unwrap();
        assert!(!blocked.is_available);

        let errored = YandexMusicProvider::parse_track(&serde_json::json!({
            "id": "125",
            "title": "Deleted",
            "error": "not-found",
            "durationMs": 180000
        }))
        .unwrap();
        assert!(!errored.is_available);

        let explicit = YandexMusicProvider::parse_track(&serde_json::json!({
            "id": "126",
            "title": "Explicit",
            "available": true,
            "disclaimers": ["explicit"],
            "durationMs": 180000
        }))
        .unwrap();
        assert!(explicit.is_available);
    }

    #[test]
    fn persistent_device_id_and_ios_header() {
        let dir = std::env::temp_dir().join(format!("flowly_dev_id_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let id1 = load_or_create_device_id(&dir);
        let id2 = load_or_create_device_id(&dir);
        assert_eq!(id1.len(), 32);
        assert_eq!(id1, id2);

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), None, None);
        ym.set_device_id(id1);
        ym.set_device_os("iOS");
        assert!(ym.device_header().contains("os=iOS"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn retry_after_above_5s_returns_429_immediately_for_rate_limit_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits_srv = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                hits_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 42\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/test");
        let resp = send_idempotent_with_retry(2, || client.get(&url).send())
            .await
            .unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        match YandexMusicProvider::check_response(resp) {
            Err(ProviderError::RateLimited { retry_after_secs }) => {
                assert_eq!(retry_after_secs, 42);
            }
            other => panic!("Expected RateLimited(42), got {:?}", other),
        }
    }

    #[test]
    fn collection_load_result_tracks_partial_state() {
        let res = CollectionLoadResult::<Track> {
            items: Vec::new(),
            is_partial: true,
            total_expected: Some(50),
        };
        assert!(res.is_partial);
        assert_eq!(res.total_expected, Some(50));
    }

    fn make_mock_track_json(id: &str, title: &str) -> serde_json::Value {
        serde_json::json!({
            "track": {
                "id": id,
                "title": title,
                "artists": [{"name": "Test Artist"}],
                "albums": [{"title": "Test Album"}],
                "durationMs": 180000
            }
        })
    }

    async fn read_http_request(sock: &mut tokio::net::TcpStream) -> (String, String) {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 2048];
        let mut header_end = None;
        let mut content_len = 0usize;
        loop {
            let n = sock.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]);
                    for line in headers.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(end) = header_end {
                if buf.len() >= end + content_len {
                    break;
                }
            }
        }
        let end = header_end.unwrap_or(buf.len());
        let req_line = String::from_utf8_lossy(&buf[..end])
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let body = if buf.len() > end {
            String::from_utf8_lossy(&buf[end..]).to_string()
        } else {
            String::new()
        };
        (req_line, body)
    }

    #[tokio::test]
    async fn rotor_continuous_session_and_feedback_ordering() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let rec_srv = recorded.clone();

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (req_line, body) = read_http_request(&mut sock).await;
                rec_srv
                    .lock()
                    .unwrap()
                    .push((req_line.clone(), body.clone()));
                let resp_json = if req_line.contains("/rotor/wave/last") {
                    serde_json::json!({ "result": { "seeds": ["user:onyourwave"] } })
                } else if req_line.contains("/rotor/session/new") {
                    serde_json::json!({
                        "result": {
                            "radioSessionId": "sid-1",
                            "batchId": "b-1",
                            "sequence": [
                                make_mock_track_json("101", "Track 101"),
                                make_mock_track_json("102", "Track 102"),
                                make_mock_track_json("103", "Track 103"),
                                make_mock_track_json("104", "Track 104")
                            ]
                        }
                    })
                } else if req_line.contains("/rotor/session/sid-1/tracks") {
                    serde_json::json!({
                        "result": {
                            "radioSessionId": "sid-1",
                            "batchId": "b-2",
                            "sequence": [
                                make_mock_track_json("105", "Track 105"),
                                make_mock_track_json("106", "Track 106"),
                                make_mock_track_json("107", "Track 107"),
                                make_mock_track_json("108", "Track 108")
                            ]
                        }
                    })
                } else {
                    serde_json::json!({ "result": "ok" })
                };
                let body_str = resp_json.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body_str.len(),
                    body_str
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        ym.set_rotor_base_url(format!("http://{addr}"));

        // Batch 1: starts session sid-1
        let snap1 = ym.prepare_rotor_fetch(None).unwrap();
        let out1 = YandexMusicProvider::execute_rotor_fetch(
            snap1,
            &std::collections::HashSet::new(),
            None,
        )
        .await
        .unwrap();
        let b1 = ym.commit_rotor_fetch(out1).unwrap();
        assert_eq!(b1.session.session_id, "sid-1");
        assert_eq!(b1.session.batch_id.as_deref(), Some("b-1"));
        assert_eq!(b1.tracks.len(), 4);

        // Queue trackFinished feedback before batch 2
        ym.queue_rotor_feedback("trackFinished", Some("ym:101"), Some(180.0));

        // Batch 2: continues sid-1 (no /session/new!), sends feedbacks & queue
        let snap2 = ym.prepare_rotor_fetch(Some(ym.wave_generation())).unwrap();
        let out2 = YandexMusicProvider::execute_rotor_fetch(
            snap2,
            &std::collections::HashSet::new(),
            Some("ym:102"),
        )
        .await
        .unwrap();
        let b2 = ym.commit_rotor_fetch(out2).unwrap();
        assert_eq!(b2.session.session_id, "sid-1");
        assert_eq!(b2.session.batch_id.as_deref(), Some("b-2"));
        assert_eq!(b2.tracks.len(), 4);
        assert!(ym.rotor_deferred.is_empty());

        let log = recorded.lock().unwrap();
        let tracks_req = log
            .iter()
            .find(|(req, _)| req.contains("/rotor/session/sid-1/tracks"))
            .expect("expected /tracks request on sid-1");
        let parsed: serde_json::Value = serde_json::from_str(&tracks_req.1).unwrap();
        assert_eq!(parsed["queue"], serde_json::json!(["101", "102"]));
        let fbs = parsed["feedbacks"].as_array().unwrap();
        assert_eq!(fbs.len(), 1);
        assert_eq!(fbs[0]["event"]["type"], "trackFinished");
        assert_eq!(fbs[0]["event"]["trackId"], "101");
        assert_eq!(fbs[0]["event"]["batchId"], "b-1");
    }

    #[tokio::test]
    async fn rotor_mood_change_discards_stale_response_and_preserves_history() {
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        ym.record_wave_history("ym:901");
        let g1 = ym.wave_generation();

        // Simulate in-flight outcome from generation g1
        let stale_outcome = RotorFetchOutcome {
            session_id: Some("old-sid".into()),
            batch_id: "old-batch".into(),
            new_prev: Some("902".into()),
            deferred_consumed: 0,
            new_settings: None,
            tracks: vec![],
            raw_tracks: vec![],
            diagnostics: RotorBatchDiagnostics::default(),
            snapshot_wave_gen: g1,
            snapshot_auth_epoch: ym.auth_epoch(),
        };

        // User switches mood -> bumps generation
        ym.set_wave_tuned_seeds(vec!["mood:happy".into()]);
        assert_ne!(ym.wave_generation(), g1);

        // Stale outcome from g1 must be discarded without mutating state
        let err = ym.commit_rotor_fetch(stale_outcome).unwrap_err();
        assert!(err.to_string().contains("Stale"));
        assert!(ym.rotor_session.is_none());

        // Cross-mood history (901) is preserved after mood change!
        let snap2 = ym.prepare_rotor_fetch(Some(ym.wave_generation())).unwrap();
        assert!(snap2.wave_recent_history.contains(&"901".to_string()));
    }

    #[tokio::test]
    async fn rotor_network_error_preserves_session_and_deferred_feedbacks() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let _ = read_http_request(&mut sock).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 15\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        });

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        ym.set_rotor_base_url(format!("http://{addr}"));
        ym.rotor_session = Some("sid-keep".into());
        ym.rotor_batch_id = Some("b-keep".into());
        ym.queue_rotor_feedback("skip", Some("ym:555"), Some(5.0));

        let snap = ym.prepare_rotor_fetch(None).unwrap();
        let err = YandexMusicProvider::execute_rotor_fetch(
            snap,
            &std::collections::HashSet::new(),
            Some("ym:555"),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            ProviderError::RateLimited {
                retry_after_secs: 15
            }
        ));
        // Session and deferred feedbacks must remain intact for retry!
        assert_eq!(ym.rotor_session.as_deref(), Some("sid-keep"));
        assert_eq!(ym.rotor_deferred.len(), 1);
    }

    #[tokio::test]
    async fn rotor_context_isolation_non_wave_does_not_touch_deferred() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let rec_srv = recorded.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (_req_line, body) = read_http_request(&mut sock).await;
                rec_srv.lock().unwrap().push(body);
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n{\"result\":\"ok\"}")
                    .await;
            }
        });

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        ym.set_rotor_base_url(format!("http://{addr}"));
        ym.rotor_session = Some("sid-wave".into());
        ym.rotor_batch_id = Some("b-wave".into());

        ym.report_play_with_context("ym:777", 120.0, true, "album", "album:42", false)
            .await;

        assert!(ym.rotor_deferred.is_empty());
        let log = recorded.lock().unwrap();
        assert_eq!(log.len(), 1);
        let payload: serde_json::Value = serde_json::from_str(&log[0]).unwrap();
        assert_eq!(payload["plays"][0]["context"], "album");
        assert_eq!(payload["plays"][0]["contextItem"], "album:42");
        assert!(payload["plays"][0].get("radioSessionId").is_none());
    }

    #[test]
    fn rotor_mood_seed_mapping_uses_energy_and_mood_prefixes() {
        assert_eq!(
            YandexMusicProvider::resolve_wave_seed("mood:energetic"),
            "settingEnergy:energetic"
        );
        assert_eq!(
            YandexMusicProvider::resolve_wave_seed("mood:calm"),
            "settingEnergy:calm"
        );
        assert_eq!(
            YandexMusicProvider::resolve_wave_seed("mood:happy"),
            "settingMood:happy"
        );
        assert_eq!(
            YandexMusicProvider::resolve_wave_seed("mood:sad"),
            "settingMood:sad"
        );
        assert_eq!(
            YandexMusicProvider::resolve_wave_seed("artist:12345"),
            "artist:12345"
        );
    }

    #[tokio::test]
    async fn rotor_soft_history_relaxes_and_preserves_server_order_without_similar_injection() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let similar_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sim_srv = similar_hits.clone();

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (req_line, _body) = read_http_request(&mut sock).await;
                if req_line.contains("/similar") {
                    sim_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
                let resp_json = if req_line.contains("/rotor/wave/last") {
                    serde_json::json!({ "result": { "seeds": ["user:onyourwave"] } })
                } else if req_line.contains("/rotor/session/new") {
                    serde_json::json!({
                        "result": {
                            "radioSessionId": "sid-order",
                            "batchId": "b-order",
                            "sequence": [
                                make_mock_track_json("201", "First"),
                                make_mock_track_json("202", "Second"),
                                make_mock_track_json("203", "Third")
                            ]
                        }
                    })
                } else {
                    serde_json::json!({ "result": "ok" })
                };
                let body_str = resp_json.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body_str.len(),
                    body_str
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        ym.set_rotor_base_url(format!("http://{addr}"));
        // Put 201 and 202 in soft history: only 1 track (203) would remain (< 3), so soft history relaxes!
        ym.record_wave_history("ym:201");
        ym.record_wave_history("ym:202");

        let snap = ym.prepare_rotor_fetch(None).unwrap();
        let out =
            YandexMusicProvider::execute_rotor_fetch(snap, &std::collections::HashSet::new(), None)
                .await
                .unwrap();
        let batch = ym.commit_rotor_fetch(out).unwrap();
        assert_eq!(similar_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(batch.diagnostics.soft_history_relaxed);
        assert_eq!(batch.diagnostics.raw_count, 3);
        assert_eq!(batch.diagnostics.accepted_count, 3);
        assert_eq!(
            batch
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            vec!["ym:201", "ym:202", "ym:203"]
        );
    }

    #[tokio::test]
    async fn http_status_401_403_429_5xx_mapping() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn serve_once(status_line: &'static str, extra_hdr: &'static str) -> String {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let resp = format!(
                        "{status_line}\r\n{extra_hdr}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });
            format!("http://{addr}/test")
        }

        let client = reqwest::Client::new();
        for status in ["HTTP/1.1 401 Unauthorized", "HTTP/1.1 403 Forbidden"] {
            let url = serve_once(status, "").await;
            let resp = client.get(&url).send().await.unwrap();
            assert!(matches!(
                YandexMusicProvider::check_response(resp),
                Err(ProviderError::Unauthorized)
            ));
        }

        let url_429 = serve_once("HTTP/1.1 429 Too Many Requests", "Retry-After: 12\r\n").await;
        let resp_429 = client.get(&url_429).send().await.unwrap();
        assert!(matches!(
            YandexMusicProvider::check_response(resp_429),
            Err(ProviderError::RateLimited {
                retry_after_secs: 12
            })
        ));

        let url_503 = serve_once("HTTP/1.1 503 Service Unavailable", "").await;
        let resp_503 = client.get(&url_503).send().await.unwrap();
        assert!(matches!(
            YandexMusicProvider::check_response(resp_503),
            Err(ProviderError::Api(_))
        ));
    }

    #[test]
    fn url_ttl_expiration_and_account_epoch_isolation() {
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok1".into()), Some("u1".into()));
        let key = "777".to_string();
        {
            let mut guard = ym.resolve_cache.lock().unwrap();
            guard.insert(
                key.clone(),
                CachedResolvedUrl {
                    url: "https://cdn.example/expired.mp3".to_string(),
                    expires_at: std::time::SystemTime::now()
                        - std::time::Duration::from_secs(5),
                    quality: ym.quality(),
                    epoch: ym.auth_epoch(),
                },
            );
        }
        // Expired entry must be treated as stale
        let now = std::time::SystemTime::now();
        let is_fresh = ym
            .resolve_cache
            .lock()
            .unwrap()
            .get(&key)
            .is_some_and(|e| e.expires_at > now);
        assert!(!is_fresh);

        let e1 = ym.auth_epoch();
        ym.set_credentials(Some("tok2".into()), Some("u2".into()), Some(999));
        let e2 = ym.auth_epoch();
        assert!(e2 > e1);
        assert!(ym.resolve_cache.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn parallel_request_cancellation_leaves_provider_healthy() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((_sock, _)) = listener.accept().await {
                // Keep socket open without replying to simulate slow upstream
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        });

        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), None);
        let initial_epoch = ym.auth_epoch();
        ym.set_rotor_base_url(format!("http://{addr}"));
        let snap = ym.prepare_rotor_fetch(None).unwrap();
        let handle = tokio::spawn(async move {
            YandexMusicProvider::execute_rotor_fetch(snap, &std::collections::HashSet::new(), None).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        handle.abort();
        let _ = handle.await;
        assert_eq!(ym.auth_epoch(), initial_epoch);
    }

    #[test]
    fn plays_and_rotor_timestamps_match_strict_rfc3339_millis_z() {
        let ts = iso8601_utc_now();
        assert_eq!(ts.len(), 24, "Expected YYYY-MM-DDThh:mm:ss.SSSZ, got {ts}");
        assert!(ts.ends_with('Z'));
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[7..8], "-");
        assert_eq!(&ts[10..11], "T");
        assert_eq!(&ts[13..14], ":");
        assert_eq!(&ts[16..17], ":");
        assert_eq!(&ts[19..20], ".");
        assert!(ts[20..23].chars().all(|c| c.is_ascii_digit()));

        let fb = YandexMusicProvider::build_rotor_feedback_body(
            "skip",
            Some("ym:999"),
            Some(12.345),
            Some("batch-xyz"),
        );
        assert_eq!(fb["batchId"], "batch-xyz");
        assert_eq!(fb["event"]["batchId"], "batch-xyz");
        assert_eq!(fb["event"]["timestamp"].as_str().unwrap().len(), 24);
        assert!(fb["event"]["timestamp"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn canonical_track_id_handles_album_suffix_without_merging_distinct_ids() {
        assert_eq!(canonical_yandex_track_id("12345"), "ym:12345");
        assert_eq!(canonical_yandex_track_id("ym:12345"), "ym:12345");
        assert_eq!(canonical_yandex_track_id("ym:12345:67890"), "ym:12345");
        assert_eq!(canonical_yandex_track_id("12345:67890"), "ym:12345");
        // Distinct tracks or UUIDs must never be merged
        assert_ne!(
            canonical_yandex_track_id("ym:12345"),
            canonical_yandex_track_id("ym:54321")
        );
        assert_eq!(
            canonical_yandex_track_id("ym:abc-uuid-1"),
            "ym:abc-uuid-1"
        );
    }

    #[tokio::test]
    async fn dislike_persists_per_account_filters_rotor_and_undislike_restores() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body = if req.contains("/rotor/session/new") {
                        serde_json::json!({
                            "result": {
                                "radioSessionId": "sid-dislike-test",
                                "batchId": "b-1",
                                "sequence": [
                                    { "track": { "id": 701, "title": "Disliked Song", "durationMs": 180000, "artists": [{"name": "A"}] } },
                                    { "track": { "id": 702, "title": "Good Song", "durationMs": 180000, "artists": [{"name": "B"}] } }
                                ]
                            }
                        })
                        .to_string()
                    } else {
                        r#"{"result":"ok"}"#.to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let dir = std::env::temp_dir().join(format!("flowly_dislike_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok1".into()), Some("A".into()));
        ym.set_data_dir(&dir);
        ym.set_credentials(Some("tok1".into()), Some("A".into()), Some(101));
        ym.set_rotor_base_url(format!("http://{addr}"));

        // Queue dislike feedback on track 701 (persists to account 101 disk file)
        assert!(!ym.is_track_disliked("ym:701"));
        ym.queue_rotor_feedback("dislike", Some("ym:701"), Some(4.0));
        assert!(ym.is_track_disliked("ym:701"));

        // Account switch isolates dislikes
        ym.set_credentials(Some("tok2".into()), Some("B".into()), Some(202));
        assert!(!ym.is_track_disliked("ym:701"));

        // Switch back to account 101 -> dislike reloads from disk
        ym.set_credentials(Some("tok1".into()), Some("A".into()), Some(101));
        assert!(ym.is_track_disliked("ym:701"));

        // Rotor batch must strictly exclude disliked track 701 even when < 3 tracks remain
        let snap = ym.prepare_rotor_fetch(None).unwrap();
        let out = YandexMusicProvider::execute_rotor_fetch(snap, &std::collections::HashSet::new(), None)
            .await
            .unwrap();
        let batch = ym.commit_rotor_fetch(out).unwrap();
        assert_eq!(batch.diagnostics.filtered_disliked_count, 1);
        assert_eq!(
            batch.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["ym:702"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn artist_release_and_bio_parsing_uses_ids_not_string_matching() {
        let solo_album = serde_json::json!({
            "id": 1001,
            "title": "Solo LP & Friends",
            "type": "album",
            "year": 2024,
            "trackCount": 12,
            "artists": [{"id": 42, "name": "Target Artist"}]
        });
        let ep_release = serde_json::json!({
            "id": 1002,
            "title": "Autumn EP",
            "type": "ep",
            "year": 2025,
            "trackCount": 5,
            "artists": [{"id": 42, "name": "Target Artist"}]
        });
        let collab_by_id = serde_json::json!({
            "id": 1003,
            "title": "Joint Project",
            "type": "album",
            "year": 2025,
            "trackCount": 8,
            "artists": [
                {"id": 99, "name": "Other Artist"},
                {"id": 42, "name": "Target Artist"}
            ]
        });

        assert!(!YandexMusicProvider::is_collaboration_release(&solo_album, "42"));
        assert!(!YandexMusicProvider::is_collaboration_release(&ep_release, "42"));
        assert!(YandexMusicProvider::is_collaboration_release(&collab_by_id, "42"));

        let parsed_ep = YandexMusicProvider::parse_artist_release(&ep_release, None).unwrap();
        assert_eq!(parsed_ep.id, "1002");
        assert_eq!(parsed_ep.release_type.as_deref(), Some("ep"));

        let bio_obj = serde_json::json!({
            "artist": {
                "description": { "text": "  Electronic duo from Moscow.  " }
            }
        });
        assert_eq!(
            YandexMusicProvider::parse_artist_bio(&bio_obj).as_deref(),
            Some("Electronic duo from Moscow.")
        );

        let empty_bio = serde_json::json!({
            "artist": {
                "description": { "text": "   " }
            }
        });
        assert_eq!(YandexMusicProvider::parse_artist_bio(&empty_bio), None);
    }

    #[test]
    fn liked_artist_ids_json_parses_both_shapes() {
        let payload = serde_json::json!({
            "result": [
                {"id": 42, "name": "A"},
                {"artist": {"id": "99", "name": "B"}}
            ]
        });
        let ids = YandexMusicProvider::parse_liked_artist_ids(&payload);
        assert_eq!(ids, vec!["42".to_string(), "99".to_string()]);
    }

    #[test]
    fn album_details_parses_multidisc_volumes_labels_and_date() {
        let json = serde_json::json!({
            "result": {
                "id": 555,
                "title": "Double LP",
                "type": "album",
                "year": 2024,
                "releaseDate": "2024-05-10T00:00:00+03:00",
                "genre": "electronic",
                "coverUri": "avatars.yandex.net/get-music-content/1/%%",
                "artists": [{"id": 10, "name": "Artist One"}],
                "labels": [{"name": "Warp Records"}],
                "volumes": [
                    [{"id": 1, "title": "Disc 1 Track", "durationMs": 180000, "artists": [{"name": "Artist One"}]}],
                    [{"id": 2, "title": "Disc 2 Track", "durationMs": 200000, "artists": [{"name": "Artist One"}]}]
                ]
            }
        });
        let details = YandexMusicProvider::parse_album_details(&json["result"], "555").unwrap();
        assert_eq!(details.id, "555");
        assert_eq!(details.title, "Double LP");
        assert_eq!(details.artist_name, "Artist One");
        assert_eq!(details.labels, vec!["Warp Records".to_string()]);
        assert_eq!(details.discs.len(), 2);
        assert_eq!(details.discs[0].len(), 1);
        assert_eq!(details.discs[1].len(), 1);
        assert_eq!(details.release_date.as_deref(), Some("2024-05-10T00:00:00+03:00"));
    }

    #[test]
    fn playlist_change_detects_revision_conflict_and_parses_revision() {
        let conflict_json = serde_json::json!({
            "error": { "name": "wrong-revision", "message": "revision mismatch" }
        });
        let err = YandexMusicProvider::parse_playlist_change_response(&conflict_json);
        assert!(matches!(err, Err(ProviderError::Api(_))));

        let ok_json = serde_json::json!({
            "result": { "revision": 17 }
        });
        assert_eq!(
            YandexMusicProvider::parse_playlist_change_response(&ok_json).unwrap(),
            17
        );
    }
}
