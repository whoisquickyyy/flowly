use serde::{Deserialize, Serialize};

pub const DEFAULT_ARTWORK_SVG: &str = "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 240 240'><defs><radialGradient id='g' cx='50%25' cy='45%25' r='68%25'><stop offset='0%25' stop-color='%23292044'/><stop offset='55%25' stop-color='%23161622'/><stop offset='100%25' stop-color='%230c0c12'/></radialGradient><linearGradient id='w' x1='0%25' y1='0%25' x2='100%25' y2='0%25'><stop offset='0%25' stop-color='%23a855f7'/><stop offset='50%25' stop-color='%23818cf8'/><stop offset='100%25' stop-color='%2338bdf8'/></linearGradient></defs><rect width='240' height='240' fill='url(%23g)'/><circle cx='120' cy='120' r='82' fill='none' stroke='%23ffffff' stroke-opacity='0.06' stroke-width='1.5'/><circle cx='120' cy='120' r='58' fill='none' stroke='%23a855f7' stroke-opacity='0.14' stroke-width='1.5'/><rect x='76' y='76' width='88' height='88' rx='24' fill='%23181726' stroke='url(%23w)' stroke-opacity='0.45' stroke-width='2.5'/><path d='M96 132 C104 108 112 108 120 120 C128 132 136 132 144 108' fill='none' stroke='url(%23w)' stroke-width='6.5' stroke-linecap='round' stroke-linejoin='round'/><circle cx='144' cy='108' r='4.5' fill='%23ffffff'/></svg>";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Yandex,
    SoundCloud,
    Local,
}

impl SourceKind {
    pub fn display_name(&self) -> &'static str {
        match self {
            SourceKind::Yandex => "Яндекс Музыка",
            SourceKind::SoundCloud => "SoundCloud",
            SourceKind::Local => "Локальные файлы",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    Direct,
    Socks5,
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl ProxyConfig {
    pub fn direct() -> Self {
        Self {
            mode: ProxyMode::Direct,
            host: String::new(),
            port: 1080,
            username: None,
            password: None,
        }
    }

    pub fn local_socks5(port: u16) -> Self {
        Self {
            mode: ProxyMode::Socks5,
            host: "127.0.0.1".to_string(),
            port,
            username: None,
            password: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub can_search: bool,
    pub can_stream_in_app: bool,
    pub can_remote_control: bool,
    pub can_seek: bool,
    pub can_control_volume: bool,
    pub can_read_library: bool,
    pub can_read_playlists: bool,
    pub auth_method: String,
    pub playback_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    pub source: SourceKind,
    pub connected: bool,
    pub account_name: Option<String>,
    pub capabilities: ProviderCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceStatus {
    pub source: SourceKind,
    pub name: String,
    pub proxy: ProxyConfig,
    pub is_reachable: Option<bool>,
    pub latency_ms: Option<u64>,
    pub last_error: Option<String>,
    pub auth: AuthStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: String,
    pub duration: u32,
    pub source: SourceKind,
    pub genre: Option<String>,
    pub release_year: Option<u16>,
    pub playback_url: Option<String>,
    pub external_url: String,
    pub audio_quality: Option<String>,
    pub rating: Option<f32>,
    pub accent_color: String,
    #[serde(default)]
    pub background_video_url: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub source: Option<SourceKind>,
    pub is_local: bool,
    pub artwork: Option<String>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibrarySection {
    AllTracks,
    Albums,
    Artists,
    Playlists,
    LikedSongs,
    RecentlyPlayed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchArtistItem {
    pub id: String,
    pub name: String,
    pub artwork: Option<String>,
    pub available: bool,
    pub source: SourceKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAlbumItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artwork: Option<String>,
    pub year: Option<u32>,
    pub track_count: Option<u32>,
    pub release_type: Option<String>,
    pub available: bool,
    pub source: SourceKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPlaylistItem {
    pub id: String,
    pub title: String,
    pub owner: Option<String>,
    pub artwork: Option<String>,
    pub track_count: Option<u32>,
    pub source: SourceKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchBestResult {
    pub kind: String,
    pub track: Option<Track>,
    pub artist: Option<SearchArtistItem>,
    pub album: Option<SearchAlbumItem>,
    pub playlist: Option<SearchPlaylistItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedSearchResult {
    pub source: SourceKind,
    pub source_name: String,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub best: Option<SearchBestResult>,
    #[serde(default)]
    pub artists: Vec<SearchArtistItem>,
    #[serde(default)]
    pub albums: Vec<SearchAlbumItem>,
    #[serde(default)]
    pub playlists: Vec<SearchPlaylistItem>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackOrderMode {
    #[default]
    Original,
    Shuffle,
    SmartMix,
}

fn default_target_lufs() -> f64 {
    -14.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEffectsConfig {
    pub eq_enabled: bool,
    pub preset: String,
    pub bands: [f32; 10],
    #[serde(default)]
    pub preamp_db: f32,
    pub crossfade_sec: u8,
    pub normalize_volume: bool,
    #[serde(default = "default_target_lufs")]
    pub loudness_target_lufs: f64,
    pub bass_boost: u8,
    pub spatial_audio: bool,
}

impl Default for AudioEffectsConfig {
    fn default() -> Self {
        Self {
            eq_enabled: true,
            preset: "Flat".to_string(),
            bands: [0.0; 10],
            preamp_db: 0.0,
            crossfade_sec: 4,
            normalize_volume: true,
            loudness_target_lufs: -14.0,
            bass_boost: 0,
            spatial_audio: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PlaybackContext {
    Neutral,
    WavePersonal,
    WaveArtist {
        artist_id: String,
        artist_name: String,
    },
    WaveTrack {
        track_id: String,
        title: String,
    },
    WaveStation {
        tag: String,
        title: String,
    },
    LikedTracks,
    Playlist {
        id: String,
        title: String,
    },
    Album {
        id: String,
        title: String,
    },
    Artist {
        id: String,
        name: String,
    },
    Search {
        query: String,
    },
    Chart,
    LocalLibrary,
    Together {
        room_id: String,
    },
    Custom {
        label: String,
    },
}

impl Default for PlaybackContext {
    fn default() -> Self {
        Self::Neutral
    }
}

impl PlaybackContext {
    pub fn is_wave(&self) -> bool {
        matches!(
            self,
            Self::WavePersonal
                | Self::WaveArtist { .. }
                | Self::WaveTrack { .. }
                | Self::WaveStation { .. }
        )
    }

    /// Stable machine key independent of display title.
    pub fn context_key(&self) -> String {
        match self {
            Self::Neutral => "neutral".to_string(),
            Self::WavePersonal => "wave:personal".to_string(),
            Self::WaveArtist { artist_id, .. } => format!("wave:artist:{artist_id}"),
            Self::WaveTrack { track_id, .. } => format!("wave:track:{track_id}"),
            Self::WaveStation { tag, .. } => format!("wave:station:{tag}"),
            Self::LikedTracks => "liked".to_string(),
            Self::Playlist { id, .. } => format!("playlist:{id}"),
            Self::Album { id, .. } => format!("album:{id}"),
            Self::Artist { id, .. } => format!("artist:{id}"),
            Self::Search { query } => format!("search:{query}"),
            Self::Chart => "chart".to_string(),
            Self::LocalLibrary => "local".to_string(),
            Self::Together { room_id } => format!("together:{room_id}"),
            Self::Custom { label } => format!("custom:{label}"),
        }
    }

    /// Yandex `/plays` context + contextItem pair.
    pub fn yandex_play_context(&self) -> (&'static str, String) {
        match self {
            Self::WavePersonal => ("radio", "user:onyourwave".to_string()),
            Self::WaveArtist { artist_id, .. } => ("radio", format!("artist:{artist_id}")),
            Self::WaveTrack { track_id, .. } => {
                let raw = track_id.strip_prefix("ym:").unwrap_or(track_id);
                ("radio", format!("track:{raw}"))
            }
            Self::WaveStation { tag, .. } => ("radio", tag.clone()),
            Self::LikedTracks => ("library", "liked".to_string()),
            Self::Playlist { id, .. } => ("playlist", id.clone()),
            Self::Album { id, .. } => ("album", id.clone()),
            Self::Artist { id, .. } => ("artist", id.clone()),
            Self::Search { query } => ("search", query.clone()),
            Self::Chart => ("chart", "chart".to_string()),
            Self::LocalLibrary => ("local", "local".to_string()),
            Self::Together { room_id } => ("together", room_id.clone()),
            Self::Custom { label } => ("custom", label.clone()),
            Self::Neutral => ("various", "player".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerState {
    pub current_track: Option<Track>,
    pub is_playing: bool,
    pub position_sec: u32,
    pub volume: u8,
    pub shuffle: bool,
    #[serde(default)]
    pub order_mode: PlaybackOrderMode,
    pub repeat: RepeatMode,
    pub queue: Vec<Track>,
    #[serde(default)]
    pub shuffle_order: Vec<String>,
    #[serde(default)]
    pub playback_context: PlaybackContext,
    #[serde(default)]
    pub queue_generation: u64,
    #[serde(default)]
    pub queue_revision: u64,
    #[serde(default)]
    pub current_queue_entry_id: Option<String>,
    #[serde(default)]
    pub queue_entry_ids: Vec<String>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            current_track: None,
            is_playing: false,
            position_sec: 0,
            volume: 80,
            shuffle: false,
            order_mode: PlaybackOrderMode::Original,
            repeat: RepeatMode::All,
            queue: Vec::new(),
            shuffle_order: Vec::new(),
            playback_context: PlaybackContext::Neutral,
            queue_generation: 0,
            queue_revision: 0,
            current_queue_entry_id: None,
            queue_entry_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistRelease {
    pub id: String,
    pub title: String,
    pub artwork: String,
    pub year: Option<u16>,
    pub release_type: Option<String>,
    pub release_date: Option<String>,
    pub track_count: Option<u32>,
    pub external_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtist {
    pub id: String,
    pub name: String,
    pub artwork: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistYandexInfo {
    pub id: String,
    pub name: String,
    pub artwork: Option<String>,
    pub monthly_listeners: Option<u64>,
    pub latest_release: Option<ArtistRelease>,
    pub external_url: String,
    #[serde(default)]
    pub similar_artists: Vec<SimilarArtist>,
    #[serde(default)]
    pub albums: Vec<ArtistRelease>,
    #[serde(default)]
    pub singles: Vec<ArtistRelease>,
    #[serde(default)]
    pub popular_tracks: Vec<Track>,
    #[serde(default)]
    pub all_tracks: Vec<Track>,
    #[serde(default)]
    pub genres: Vec<String>,
}
