use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::models::{AudioEffectsConfig, Playlist, ProxyConfig, RepeatMode, SourceKind, Track};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoredSecrets {
    pub yandex_token: Option<String>,
    pub yandex_account: Option<String>,
    pub soundcloud_token: Option<String>,
    pub soundcloud_client_id: Option<String>,
    pub soundcloud_account: Option<String>,
    #[serde(default)]
    pub soundcloud_session_id: Option<String>,
    #[serde(default)]
    pub soundcloud_oauth_relay: Option<String>,
    #[serde(default)]
    pub soundcloud_refresh_token: Option<String>,
    /// Unix-время (сек), когда access_token истечёт; заполняется при OAuth/refresh
    #[serde(default)]
    pub soundcloud_token_expires_at: Option<u64>,
    pub proxies: HashMap<SourceKind, ProxyConfig>,
    pub local_playlists: Vec<Playlist>,
    #[serde(default)]
    pub effects: Option<AudioEffectsConfig>,
    #[serde(default)]
    pub liked_ids: HashSet<String>,
    #[serde(default)]
    pub disliked_ids: HashSet<String>,
    #[serde(default)]
    pub liked_tracks: Vec<Track>,
    #[serde(default)]
    pub last_track: Option<Track>,
    #[serde(default)]
    pub last_queue: Vec<Track>,
    /// Позиция в треке и «играло ли» на момент последнего сохранения (сессия после перезапуска)
    #[serde(default)]
    pub last_position_sec: Option<u32>,
    #[serde(default)]
    pub last_is_playing: Option<bool>,
    #[serde(default)]
    pub volume: Option<u8>,
    #[serde(default)]
    pub shuffle: Option<bool>,
    #[serde(default)]
    pub order_mode: Option<crate::models::PlaybackOrderMode>,
    #[serde(default)]
    pub timeline_state: Option<flowly_core::smart_queue::timeline::PlaybackTimeline>,
    #[serde(default)]
    pub recent_history_by_account:
        HashMap<String, flowly_core::smart_queue::AccountRecentHistory>,
    #[serde(default)]
    pub repeat: Option<RepeatMode>,
    #[serde(default)]
    pub doh_enabled: Option<bool>,
    #[serde(default)]
    pub doh_provider: Option<String>,
    #[serde(default)]
    pub discord_rpc_enabled: Option<bool>,
    #[serde(default)]
    pub discord_client_id: Option<String>,
    #[serde(default)]
    pub discord_rpc_mode: Option<String>,
    #[serde(default)]
    pub discord_rpc_status: Option<String>,
    #[serde(default)]
    pub discord_rpc_hide_paused: Option<bool>,
    #[serde(default)]
    pub discord_rpc_show_button: Option<bool>,
    #[serde(default)]
    pub close_to_tray: Option<bool>,
    #[serde(default)]
    pub dynamic_theme_enabled: Option<bool>,
    #[serde(default)]
    pub weather_city: Option<String>,
    #[serde(default)]
    pub local_folders: Vec<String>,
    #[serde(default)]
    pub wave_active: bool,
    #[serde(default)]
    pub wave_source: Option<SourceKind>,
    #[serde(default)]
    pub wave_seeds: Vec<String>,
    #[serde(default)]
    pub yandex_device_id: Option<String>,
    /// Качество звука ЯМ: 0 = FLAC / Превосходное, 1 = Оптимальное (320), 2 = Экономичное
    #[serde(default)]
    pub yandex_quality: Option<u8>,
    #[serde(default)]
    pub wave_session_id: Option<String>,
    #[serde(default)]
    pub wave_last_track_id: Option<String>,
    #[serde(default)]
    pub wave_saved_at: Option<u64>,
    #[serde(default)]
    pub wave_recent_history: Vec<String>,
    #[serde(default)]
    pub audio_cache_limit_mb: Option<u64>,
    #[serde(default)]
    pub custom_cache_dir: Option<String>,
}

/// Состояние OAuth-сессии SoundCloud в Rust (единственный источник правды).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundCloudOAuthStatus {
    pub session_id: Option<String>,
    pub pending: bool,
    pub authenticated: bool,
    pub account_name: Option<String>,
    pub auth_url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SoundCloudOAuthState {
    pub session_id: Option<String>,
    pub code_verifier: Option<String>,
    pub relay_url: Option<String>,
    pub pending: bool,
    pub authenticated: bool,
    pub account_name: Option<String>,
    pub auth_url: Option<String>,
    pub error: Option<String>,
}

impl SoundCloudOAuthState {
    pub fn from_secrets(secrets: &StoredSecrets) -> Self {
        let authed = secrets.soundcloud_token.is_some() || secrets.soundcloud_client_id.is_some();
        Self {
            session_id: secrets.soundcloud_session_id.clone(),
            code_verifier: None,
            relay_url: secrets.soundcloud_oauth_relay.clone(),
            pending: false,
            authenticated: authed,
            account_name: secrets.soundcloud_account.clone(),
            auth_url: None,
            error: None,
        }
    }

    pub fn to_status(&self) -> SoundCloudOAuthStatus {
        SoundCloudOAuthStatus {
            session_id: self.session_id.clone(),
            pending: self.pending,
            authenticated: self.authenticated,
            account_name: self.account_name.clone(),
            auth_url: self.auth_url.clone(),
            error: self.error.clone(),
        }
    }
}

pub struct SecretStore {
    path: PathBuf,
    pub data: StoredSecrets,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PlaybackSession {
    position_sec: u32,
    is_playing: bool,
}

fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

impl SecretStore {
    pub fn load(app_data_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&app_data_dir);
        let path = app_data_dir.join("aura_vault.json");

        // Миграция со старого identifier (com.aura.music -> com.flowly.music)
        if !path.exists() {
            if let Some(parent) = app_data_dir.parent() {
                let legacy = parent.join("com.aura.music").join("aura_vault.json");
                if legacy.exists() {
                    let _ = fs::copy(&legacy, &path);
                }
            }
        }

        let mut data = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<StoredSecrets>(&raw) {
                Ok(parsed) => parsed,
                Err(e) => {
                    eprintln!("[vault] corrupt aura_vault.json ({e}), backing up to .corrupt");
                    let backup = app_data_dir.join("aura_vault.json.corrupt");
                    let _ = fs::copy(&path, &backup);
                    StoredSecrets::default()
                }
            },
            Err(_) => StoredSecrets::default(),
        };

        let session_path = app_data_dir.join("playback_session.json");
        if let Ok(raw) = fs::read_to_string(&session_path) {
            if let Ok(sess) = serde_json::from_str::<PlaybackSession>(&raw) {
                data.last_position_sec = Some(sess.position_sec);
                data.last_is_playing = Some(sess.is_playing);
            }
        }

        Self { path, data }
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.data).map_err(|e| e.to_string())?;
        atomic_write(&self.path, json.as_bytes())
    }

    pub fn save_playback_session(app_data_dir: &std::path::Path, position_sec: u32, is_playing: bool) -> Result<(), String> {
        let sess = PlaybackSession { position_sec, is_playing };
        let json = serde_json::to_string(&sess).map_err(|e| e.to_string())?;
        atomic_write(&app_data_dir.join("playback_session.json"), json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_round_trip_and_corrupt_backup() {
        let dir = std::env::temp_dir().join(format!("flowly_vault_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = SecretStore::load(dir.clone());
        store.data.yandex_token = Some("tok_123".into());
        store.save().expect("save succeeds");

        SecretStore::save_playback_session(&dir, 42, true).expect("session save succeeds");
        let reloaded = SecretStore::load(dir.clone());
        assert_eq!(reloaded.data.yandex_token.as_deref(), Some("tok_123"));
        assert_eq!(reloaded.data.last_position_sec, Some(42));
        assert_eq!(reloaded.data.last_is_playing, Some(true));

        fs::write(dir.join("aura_vault.json"), b"{broken json").unwrap();
        let recovered = SecretStore::load(dir.clone());
        assert!(recovered.data.yandex_token.is_none());
        assert!(dir.join("aura_vault.json.corrupt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
