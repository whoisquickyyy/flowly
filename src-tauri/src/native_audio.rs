use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use flowly_audio::{
    AudioSourceKind, DeckId, EngineState, FxVolumeCurve, LegacyFxPreset, ManualSkipStyle,
    MasterEqSettings, NativeAudioEngine, StreamReadiness, StreamingMediaSource, TransitionPhase,
};
use serde::{Deserialize, Serialize};
use symphonia::core::io::MediaSource;

const HTTP_CHUNK_BYTES: usize = 256 * 1024;

static SHARED_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

fn shared_http_client() -> Result<&'static reqwest::Client, String> {
    if let Some(c) = SHARED_HTTP_CLIENT.get() {
        return Ok(c);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(4)
        .build()
        .map_err(|e| format!("reqwest client error: {e}"))?;
    let _ = SHARED_HTTP_CLIENT.set(client);
    Ok(SHARED_HTTP_CLIENT.get().expect("initialized shared http client"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioEngineBackend {
    Webaudio,
    #[default]
    Native,
}

impl AudioEngineBackend {
    pub fn from_str_lossy(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("webaudio") {
            Self::Webaudio
        } else {
            Self::Native
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Webaudio => "webaudio",
            Self::Native => "native",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeAudioDiagnostics {
    pub backend: String,
    pub active: bool,
    pub state: String,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub buffer_fill_pct: f32,
    pub underrun_count: u64,
    pub callback_count: u64,
    pub reconnect_count: u64,
    pub device_lost: bool,
    pub device_name: Option<String>,
    pub eof: bool,
    pub seek_seq: u64,
    pub process_rss_mb: f64,
    pub source_kind: String,
    pub last_error: Option<String>,
    pub executed_recipe: String,
    pub executed_fx_style: String,
    pub executed_loop_mode: String,
    pub beat_sync_ratio: f64,
    pub timing_error_ms: f64,
    pub crossfade_active: bool,
    pub standby_deck_ready: bool,
    pub transition_id: u64,
    pub transition_phase: String,
    pub transition_progress: f32,
    pub transition_duration_sec: f64,
    pub active_deck: String,
    pub incoming_position_sec: f64,
    pub incoming_duration_sec: f64,
}

fn ext_from_content_type(ct: Option<&str>) -> Option<String> {
    let ct = ct?.split(';').next()?.trim().to_ascii_lowercase();
    match ct.as_str() {
        "audio/mpeg" | "audio/mp3" => Some("mp3".to_string()),
        "audio/flac" | "audio/x-flac" => Some("flac".to_string()),
        "audio/mp4" | "audio/aac" | "audio/x-m4a" | "audio/aacp" => Some("m4a".to_string()),
        "audio/ogg" | "audio/vorbis" | "application/ogg" => Some("ogg".to_string()),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav".to_string()),
        _ => None,
    }
}

fn extract_local_query_path(url_or_path: &str) -> Option<PathBuf> {
    if let Some(stripped) = url_or_path.strip_prefix("local://") {
        return Some(PathBuf::from(stripped));
    }
    if let Some(stripped) = url_or_path.strip_prefix("file:///") {
        return Some(PathBuf::from(stripped.replace('/', "\\")));
    }
    if url_or_path.contains("/local?") {
        if let Ok(parsed) = url::Url::parse(url_or_path) {
            for (k, v) in parsed.query_pairs() {
                if k == "path" {
                    return Some(PathBuf::from(v.into_owned()));
                }
            }
        }
    }
    None
}

/// Progressive HTTP Range `MediaSource` for `proxy_server.rs` (`AudioCacheV2`)
/// and remote HTTP streams, keeping only a bounded 256 KB chunk in RAM.
pub struct HttpRangeMediaSource {
    url: String,
    client: reqwest::Client,
    rt: tokio::runtime::Handle,
    pos: u64,
    total_bytes: Option<u64>,
    seekable: bool,
    extension_hint: Option<String>,
    chunk_start: u64,
    chunk_buf: Vec<u8>,
    header_buf: Vec<u8>,
    available_bytes: Arc<AtomicU64>,
    complete: Arc<AtomicBool>,
}

impl HttpRangeMediaSource {
    pub async fn open_async(url: String, rt: tokio::runtime::Handle) -> Result<Self, String> {
        let client = shared_http_client()?.clone();

        let resp = client
            .get(&url)
            .header(
                reqwest::header::RANGE,
                format!("bytes=0-{}", HTTP_CHUNK_BYTES - 1),
            )
            .send()
            .await
            .map_err(|e| format!("HTTP range probe error: {e}"))?;

        let status = resp.status();
        if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(format!("HTTP status {status}"));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let extension_hint = ext_from_content_type(content_type.as_deref());

        let seekable = status == reqwest::StatusCode::PARTIAL_CONTENT
            || resp
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);

        let total_bytes = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|cr| cr.split('/').nth(1))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .or_else(|| {
                if status == reqwest::StatusCode::OK {
                    resp.content_length()
                } else {
                    None
                }
            });

        let first_chunk = resp
            .bytes()
            .await
            .map_err(|e| format!("HTTP initial chunk error: {e}"))?
            .to_vec();

        let avail = first_chunk.len() as u64;
        let is_complete = total_bytes.map(|t| avail >= t).unwrap_or(false);

        let header_buf = if is_complete && status == reqwest::StatusCode::OK {
            Vec::new()
        } else {
            first_chunk.clone()
        };
        Ok(Self {
            url,
            client,
            rt,
            pos: 0,
            total_bytes,
            seekable,
            extension_hint,
            chunk_start: 0,
            header_buf,
            chunk_buf: first_chunk,
            available_bytes: Arc::new(AtomicU64::new(avail)),
            complete: Arc::new(AtomicBool::new(is_complete)),
        })
    }

    pub fn extension_hint(&self) -> Option<String> {
        self.extension_hint.clone()
    }

    fn fetch_chunk_at(&mut self, offset: u64) -> std::io::Result<usize> {
        if let Some(total) = self.total_bytes {
            if offset >= total {
                return Ok(0);
            }
        }
        let end = offset.saturating_add(HTTP_CHUNK_BYTES as u64 - 1);
        let range_hdr = format!("bytes={offset}-{end}");
        let mut last_err = String::new();

        for attempt in 0..3 {
            let res = self.rt.block_on(async {
                let resp = self
                    .client
                    .get(&self.url)
                    .header(reqwest::header::RANGE, &range_hdr)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                let status = resp.status();
                if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
                    return Err(format!("HTTP {status}"));
                }
                let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
                Ok::<Vec<u8>, String>(bytes.to_vec())
            });

            match res {
                Ok(data) => {
                    let len = data.len();
                    self.chunk_start = offset;
                    self.chunk_buf = data;
                    self.available_bytes
                        .fetch_max(offset + len as u64, Ordering::AcqRel);
                    if let Some(total) = self.total_bytes {
                        if offset + len as u64 >= total {
                            self.complete.store(true, Ordering::Release);
                        }
                    }
                    return Ok(len);
                }
                Err(err) => {
                    last_err = err;
                    std::thread::sleep(Duration::from_millis(120 * (attempt + 1) as u64));
                }
            }
        }

        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("HTTP range fetch failed: {last_err}"),
        ))
    }
}

impl Read for HttpRangeMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(total) = self.total_bytes {
            if self.pos >= total {
                return Ok(0);
            }
        }
        if self.pos < self.header_buf.len() as u64 {
            let off = self.pos as usize;
            let to_copy = (self.header_buf.len() - off).min(buf.len());
            buf[..to_copy].copy_from_slice(&self.header_buf[off..off + to_copy]);
            self.pos += to_copy as u64;
            return Ok(to_copy);
        }
        let chunk_end = self.chunk_start + self.chunk_buf.len() as u64;
        if self.pos < self.chunk_start || self.pos >= chunk_end {
            let fetched = self.fetch_chunk_at(self.pos)?;
            if fetched == 0 {
                return Ok(0);
            }
        }
        let local_off = (self.pos - self.chunk_start) as usize;
        let available = self.chunk_buf.len().saturating_sub(local_off);
        let to_copy = available.min(buf.len());
        buf[..to_copy].copy_from_slice(&self.chunk_buf[local_off..local_off + to_copy]);
        self.pos += to_copy as u64;
        Ok(to_copy)
    }
}

impl Seek for HttpRangeMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let next: i64 = match pos {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::Current(delta) => self.pos as i64 + delta,
            SeekFrom::End(delta) => {
                let total = self.total_bytes.ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::Unsupported, "Unknown byte length")
                })?;
                total as i64 + delta
            }
        };
        if next < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Negative seek position",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

impl MediaSource for HttpRangeMediaSource {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.total_bytes
    }
}

impl StreamingMediaSource for HttpRangeMediaSource {
    fn readiness(&self) -> StreamReadiness {
        StreamReadiness {
            available_bytes: self.available_bytes.load(Ordering::Acquire),
            total_bytes: self.total_bytes,
            is_complete: self.complete.load(Ordering::Acquire),
        }
    }

    fn reopen_source(&self) -> Option<Box<dyn StreamingMediaSource>> {
        Some(Box::new(Self {
            url: self.url.clone(),
            client: self.client.clone(),
            rt: self.rt.clone(),
            pos: 0,
            total_bytes: self.total_bytes,
            seekable: self.seekable,
            extension_hint: self.extension_hint.clone(),
            chunk_start: 0,
            chunk_buf: self.header_buf.clone(),
            header_buf: self.header_buf.clone(),
            available_bytes: Arc::clone(&self.available_bytes),
            complete: Arc::clone(&self.complete),
        }))
    }
}

pub enum PreparedNativeSource {
    Local(PathBuf),
    Http {
        source: HttpRangeMediaSource,
        ext_hint: Option<String>,
    },
}

pub async fn prepare_native_source(
    url_or_path: &str,
    rt: tokio::runtime::Handle,
) -> Result<PreparedNativeSource, String> {
    if let Some(local_path) = extract_local_query_path(url_or_path) {
        return Ok(PreparedNativeSource::Local(local_path));
    }
    if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        let src = HttpRangeMediaSource::open_async(url_or_path.to_string(), rt).await?;
        let ext_hint = src.extension_hint();
        return Ok(PreparedNativeSource::Http {
            source: src,
            ext_hint,
        });
    }
    Ok(PreparedNativeSource::Local(PathBuf::from(url_or_path)))
}

pub(crate) fn trace_file_log(msg: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("flowly-native-trace.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let _ = writeln!(f, "[{ts:.3}] {msg}");
    }
}

pub struct NativeAudioController {
    backend: AudioEngineBackend,
    engine: Option<NativeAudioEngine>,
    last_error: Option<String>,
    source_kind: String,
    last_health_check: Option<std::time::Instant>,
    last_rss_check: Option<std::time::Instant>,
    cached_rss_mb: f64,
    executed_recipe: String,
    executed_fx_style: String,
    executed_loop_mode: String,
    beat_sync_ratio: f64,
    master_volume: u8,
    master_eq: Option<MasterEqSettings>,
    norm_gain_a: f32,
    norm_gain_b: f32,
    last_logged_phase: String,
}

impl NativeAudioController {
    pub fn new() -> Self {
        Self {
            backend: AudioEngineBackend::Native,
            engine: None,
            last_error: None,
            source_kind: "none".to_string(),
            last_health_check: None,
            last_rss_check: None,
            cached_rss_mb: 0.0,
            executed_recipe: "none".to_string(),
            executed_fx_style: "none".to_string(),
            executed_loop_mode: "None".to_string(),
            beat_sync_ratio: 1.0,
            master_volume: 100,
            master_eq: None,
            norm_gain_a: 1.0,
            norm_gain_b: 1.0,
            last_logged_phase: "Idle".to_string(),
        }
    }

    pub fn backend(&self) -> AudioEngineBackend {
        self.backend
    }

    pub fn set_backend(&mut self, backend: AudioEngineBackend) {
        eprintln!("[native-audio] set_backend -> {:?}", backend);
        self.backend = backend;
        if backend == AudioEngineBackend::Webaudio {
            if let Some(mut eng) = self.engine.take() {
                eng.stop();
            }
            self.source_kind = "none".to_string();
            self.last_error = None;
        }
    }

    fn ensure_engine(&mut self) -> &mut NativeAudioEngine {
        if self.engine.is_none() {
            let mut eng = NativeAudioEngine::new();
            eng.set_master_volume(Self::volume_to_linear(self.master_volume));
            eng.set_deck_normalization(DeckId::A, self.norm_gain_a);
            eng.set_deck_normalization(DeckId::B, self.norm_gain_b);
            if let Some(eq) = self.master_eq {
                eng.set_master_eq(eq);
            }
            self.engine = Some(eng);
        }
        self.engine.as_mut().unwrap()
    }

    fn volume_to_linear(volume: u8) -> f32 {
        let norm = (volume.min(100) as f32) / 100.0;
        norm * norm
    }

    pub fn load_prepared(
        &mut self,
        prepared: PreparedNativeSource,
        volume: u8,
        start_playing: bool,
    ) -> Result<(), String> {
        self.backend = AudioEngineBackend::Native;
        self.last_error = None;
        self.master_volume = volume;
        let vol_lin = Self::volume_to_linear(volume);

        let msg = format!(
            "[native-audio] load_prepared start_playing={} vol={:.2} normA={:.2} normB={:.2}",
            start_playing, vol_lin, self.norm_gain_a, self.norm_gain_b
        );
        eprintln!("{msg}");
        trace_file_log(&msg);
        let res = match prepared {
            PreparedNativeSource::Local(path) => {
                self.source_kind = "local".to_string();
                let eng = self.ensure_engine();
                eng.cancel_transition();
                eng.stop_deck(DeckId::B);
                eng.set_master_volume(vol_lin);
                let r = eng
                    .load_deck_file(DeckId::A, &path, start_playing)
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                if r.is_ok() && !start_playing {
                    eng.set_active_deck(DeckId::A);
                }
                r
            }
            PreparedNativeSource::Http { source, ext_hint } => {
                self.source_kind = format!(
                    "http-range({})",
                    ext_hint.as_deref().unwrap_or("probe")
                );
                let eng = self.ensure_engine();
                eng.cancel_transition();
                eng.stop_deck(DeckId::B);
                eng.set_master_volume(vol_lin);
                let r = eng
                    .load_deck_source(
                        DeckId::A,
                        AudioSourceKind::Custom {
                            extension_hint: ext_hint,
                            source: Box::new(source),
                        },
                        None,
                        start_playing,
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                if r.is_ok() && !start_playing {
                    eng.set_active_deck(DeckId::A);
                }
                r
            }
        };
        if res.is_ok() {
            self.executed_recipe = "none".to_string();
            self.executed_fx_style = "none".to_string();
            self.executed_loop_mode = "None".to_string();
            self.beat_sync_ratio = 1.0;
            self.last_logged_phase = "Idle".to_string();
        }

        if let Err(ref e) = res {
            self.last_error = Some(e.clone());
        }
        res
    }

    pub fn load_and_manual_skip_prepared(
        &mut self,
        prepared: PreparedNativeSource,
        volume: u8,
        style: ManualSkipStyle,
    ) -> Result<(), String> {
        self.backend = AudioEngineBackend::Native;
        self.last_error = None;
        self.master_volume = volume;
        let vol_lin = Self::volume_to_linear(volume);

        let can_handoff = self
            .engine
            .as_ref()
            .map(|e| e.snapshot().state == EngineState::Playing)
            .unwrap_or(false);
        if !can_handoff {
            return self.load_prepared(prepared, volume, true);
        }

        self.source_kind = match &prepared {
            PreparedNativeSource::Local(_) => "local".to_string(),
            PreparedNativeSource::Http { ext_hint, .. } => format!(
                "http-range({})",
                ext_hint.as_deref().unwrap_or("probe")
            ),
        };

        let eng = self.ensure_engine();
        let snap = eng.snapshot();
        let from = snap.active_deck;
        let to = from.other();
        eng.cancel_transition();
        eng.set_master_volume(vol_lin);

        let res = match prepared {
            PreparedNativeSource::Local(path) => eng
                .load_deck_file(to, &path, false)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            PreparedNativeSource::Http { source, ext_hint } => eng
                .load_deck_source(
                    to,
                    AudioSourceKind::Custom {
                        extension_hint: ext_hint,
                        source: Box::new(source),
                    },
                    None,
                    false,
                )
                .map(|_| ())
                .map_err(|e| e.to_string()),
        };

        if let Err(e) = res {
            self.last_error = Some(e.clone());
            return Err(e);
        }

        let _ = eng.wait_deck_ready(to, 800);
        if eng.is_deck_ready(to) {
            if let Err(e) = eng.trigger_manual_skip_fx(from, to, style) {
                let msg = format!("[native-audio] trigger_manual_skip_fx fallback: {e}");
                eprintln!("{msg}");
                trace_file_log(&msg);
                eng.stop_deck(from);
                eng.set_active_deck(to);
                eng.resume();
            } else {
                self.executed_recipe = "ManualSkip".to_string();
                self.executed_fx_style = format!("{style:?}");
                self.executed_loop_mode = "None".to_string();
                self.beat_sync_ratio = 1.0;
                self.last_logged_phase = "Mixing".to_string();
            }
        } else {
            eng.stop_deck(from);
            eng.set_active_deck(to);
            eng.resume();
        }
        Ok(())
    }

    pub fn set_playing(&mut self, playing: bool) {
        eprintln!("[native-audio] set_playing({})", playing);
        if let Some(eng) = self.engine.as_mut() {
            if playing {
                eng.resume();
            } else {
                eng.pause();
            }
        }
    }

    pub fn seek(&mut self, position_sec: f64) -> Result<(), String> {
        eprintln!("[native-audio] seek({:.2}s)", position_sec);
        if let Some(eng) = self.engine.as_mut() {
            eng.seek(position_sec).map_err(|e| e.to_string())
        } else {
            Ok(())
        }
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.master_volume = volume;
        if let Some(eng) = self.engine.as_mut() {
            eng.set_master_volume(Self::volume_to_linear(volume));
        }
    }

    pub fn cancel_transition(&mut self) {
        if let Some(eng) = self.engine.as_mut() {
            eng.cancel_transition();
        }
    }

    pub fn complete_transition_and_seek(&mut self, position_sec: f64) -> Result<(), String> {
        eprintln!("[native-audio] complete_transition_and_seek({:.2}s)", position_sec);
        if let Some(eng) = self.engine.as_mut() {
            eng.complete_transition_and_seek(position_sec)
                .map_err(|e| e.to_string())
        } else {
            Ok(())
        }
    }

    pub fn preload_prepared(
        &mut self,
        prepared: PreparedNativeSource,
    ) -> Result<(), String> {
        self.preload_prepared_at_cue(prepared, 0.0)
    }

    pub fn preload_prepared_at_cue(
        &mut self,
        prepared: PreparedNativeSource,
        cue_sec: f64,
    ) -> Result<(), String> {
        let eng = self.ensure_engine();
        let snap = eng.snapshot();
        if matches!(
            snap.transition_phase,
            TransitionPhase::Scheduled | TransitionPhase::Mixing
        ) || snap.crossfade_active
        {
            return Err("Transition active, deferring preload".to_string());
        }
        let target_deck = snap.active_deck.other();
        match prepared {
            PreparedNativeSource::Local(path) => eng
                .load_deck_file(target_deck, &path, false)
                .map(|_| ())
                .map_err(|e| e.to_string())?,
            PreparedNativeSource::Http { source, ext_hint } => eng
                .load_deck_source(
                    target_deck,
                    AudioSourceKind::Custom {
                        extension_hint: ext_hint,
                        source: Box::new(source),
                    },
                    None,
                    false,
                )
                .map(|_| ())
                .map_err(|e| e.to_string())?,
        }
        if cue_sec.is_finite() && cue_sec > 0.25 {
            eng.seek_deck(target_deck, cue_sec).map_err(|e| e.to_string())?;
        }
        let _ = eng.wait_deck_ready(target_deck, 200);
        let msg = format!(
            "[native-audio] preload_prepared_at_cue deck={target_deck:?} cue={cue_sec:.2}s ready={}",
            eng.is_deck_ready(target_deck)
        );
        eprintln!("{msg}");
        trace_file_log(&msg);
        Ok(())
    }

    pub fn schedule_recipe_transition(
        &mut self,
        recipe: &flowly_core::transition_planner::TransitionRecipe,
        delay_sec: f64,
        duration_sec: f64,
        from_bpm: Option<f64>,
        target_tempo_ratio: f64,
    ) -> Result<u64, String> {
        let Some(eng) = self.engine.as_mut() else {
            return Err("Native audio engine is not initialized".to_string());
        };
        let from = eng.clock().active_deck();
        let to = from.other();
        let ready = eng.wait_deck_ready(to, 600);
        if !ready {
            let msg = format!(
                "[native-audio] schedule_recipe_transition: deck {to:?} not ready after 600ms (state={:?})",
                eng.clock().deck(to).state()
            );
            eprintln!("{msg}");
            trace_file_log(&msg);
        }
        if duration_sec <= 0.1 {
            let res = eng
                .schedule_gapless(from, to, delay_sec)
                .map_err(|e| e.to_string())?;
            self.executed_recipe = "Gapless".to_string();
            self.executed_fx_style = "Gapless".to_string();
            self.executed_loop_mode = "None".to_string();
            self.beat_sync_ratio = 1.0;
            let msg = format!(
                "[native-audio] schedule_gapless from={from:?} to={to:?} delay={delay_sec:.2}s"
            );
            eprintln!("{msg}");
            trace_file_log(&msg);
            return Ok(res);
        }
        let res = eng
            .schedule_recipe_transition(
                from,
                to,
                delay_sec,
                duration_sec,
                recipe,
                from_bpm,
                target_tempo_ratio,
            )
            .map_err(|e| {
                let err_str = e.to_string();
                let msg = format!(
                    "[native-audio] schedule_recipe_transition ERROR from={from:?} to={to:?} recipe={}: {err_str}",
                    recipe.recipe_name
                );
                eprintln!("{msg}");
                trace_file_log(&msg);
                err_str
            })?;
        self.executed_recipe = recipe.recipe_name.clone();
        self.executed_fx_style = format!("{:?}", recipe.fx_style);
        self.executed_loop_mode = format!("{:?}", recipe.loop_mode);
        self.beat_sync_ratio = target_tempo_ratio;
        let msg = format!(
            "[native-audio] schedule_recipe_transition from={from:?} to={to:?} recipe={} fx={:?} loop={:?} delay={delay_sec:.2}s dur={duration_sec:.2}s sync={target_tempo_ratio:.3}",
            recipe.recipe_name, recipe.fx_style, recipe.loop_mode
        );
        eprintln!("{msg}");
        trace_file_log(&msg);
        Ok(res)
    }

    pub fn schedule_prerender_transition(
        &mut self,
        wav_path: &str,
        delay_sec: f64,
        recipe_name: &str,
    ) -> Result<u64, String> {
        let Some(eng) = self.engine.as_mut() else {
            return Err("Native audio engine is not initialized".to_string());
        };
        let from = eng.clock().active_deck();
        let to = from.other();
        let _ = eng.wait_deck_ready(to, 600);
        let res = eng
            .schedule_prerender_transition(from, to, delay_sec, std::path::Path::new(wav_path))
            .map_err(|e| e.to_string())?;
        self.executed_recipe = format!("PreRender:{recipe_name}");
        self.executed_fx_style = "PreRender".to_string();
        self.executed_loop_mode = "PreRender".to_string();
        self.beat_sync_ratio = 1.0;
        let msg = format!(
            "[native-audio] schedule_prerender_transition from={from:?} to={to:?} recipe={recipe_name} delay={delay_sec:.2}s wav={wav_path}"
        );
        eprintln!("{msg}");
        trace_file_log(&msg);
        Ok(res)
    }

    pub fn schedule_fx_transition(
        &mut self,
        preset: &str,
        curve: &str,
        delay_sec: f64,
        duration_sec: f64,
    ) -> Result<u64, String> {
        let Some(eng) = self.engine.as_mut() else {
            return Err("Native audio engine is not initialized".to_string());
        };
        let from = eng.clock().active_deck();
        let to = from.other();
        let ready = eng.wait_deck_ready(to, 600);
        if !ready {
            eprintln!(
                "[native-audio] schedule_fx_transition: deck {:?} not ready after 600ms (state={:?})",
                to,
                eng.clock().deck(to).state()
            );
        }
        let fx_preset = match preset.trim().to_ascii_lowercase().as_str() {
            "rise" => LegacyFxPreset::Rise,
            "muffle" => LegacyFxPreset::Muffle,
            "bass-swap" | "bass_swap" | "bassswap" => LegacyFxPreset::BassSwap,
            "bass-cut" | "bass_cut" | "basscut" => LegacyFxPreset::BassCut,
            _ => LegacyFxPreset::Fade,
        };
        let fx_curve = match curve.trim().to_ascii_lowercase().as_str() {
            "linear" => FxVolumeCurve::Linear,
            "s-curve" | "s_curve" | "scurve" => FxVolumeCurve::SCurve,
            _ => FxVolumeCurve::EqualPower,
        };
        if duration_sec <= 0.1 {
            return eng
                .schedule_gapless(from, to, delay_sec)
                .map_err(|e| e.to_string());
        }
        eng.schedule_fx_transition(from, to, delay_sec, duration_sec, fx_preset, fx_curve)
            .map_err(|e| e.to_string())
    }

    pub fn set_master_eq(
        &mut self,
        enabled: bool,
        preamp_db: f64,
        bands_db: [f64; 10],
        bass_boost_db: f64,
    ) {
        let settings = MasterEqSettings {
            enabled,
            preamp_db,
            bands_db,
            bass_boost_db,
        };
        self.master_eq = Some(settings);
        if let Some(eng) = self.engine.as_mut() {
            eng.set_master_eq(settings);
        }
    }

    pub fn set_deck_normalization(&mut self, deck: &str, gain_linear: f32) {
        let id = if deck.eq_ignore_ascii_case("B") {
            self.norm_gain_b = gain_linear;
            DeckId::B
        } else {
            self.norm_gain_a = gain_linear;
            DeckId::A
        };
        if let Some(eng) = self.engine.as_mut() {
            eng.set_deck_normalization(id, gain_linear);
        }
    }

    pub fn stop(&mut self) {
        eprintln!("[native-audio] stop()");
        if let Some(eng) = self.engine.as_mut() {
            eng.stop();
        }
        self.source_kind = "none".to_string();
    }

    pub fn diagnostics(&mut self) -> NativeAudioDiagnostics {
        let should_refresh_rss = self
            .last_rss_check
            .map(|t| t.elapsed() >= Duration::from_secs(3))
            .unwrap_or(true);
        if should_refresh_rss {
            self.cached_rss_mb = current_process_rss_mb();
            self.last_rss_check = Some(std::time::Instant::now());
        }
        let rss_mb = self.cached_rss_mb;
        if let Some(eng) = self.engine.as_mut() {
            let should_check = self
                .last_health_check
                .map(|t| t.elapsed() >= Duration::from_secs(2))
                .unwrap_or(true)
                || eng.snapshot().device_lost;
            if should_check {
                let _ = eng.check_device_health();
                self.last_health_check = Some(std::time::Instant::now());
            }
            let snap = eng.snapshot();
            let state_str = match snap.state {
                EngineState::Playing => "Playing",
                EngineState::Paused => "Paused",
                EngineState::Buffering => "Buffering",
                EngineState::Ready => "Ready",
                EngineState::Stopped => "Stopped",
            };
            let phase_str = snap.transition_phase.as_str().to_string();
            if phase_str != self.last_logged_phase {
                self.last_logged_phase = phase_str.clone();
                let msg = format!(
                    "[native-trace] phase={} tid={} deck={:?} gen={} pos={:.2}s seekSeq={} vol={:.2} normA={:.2} normB={:.2} recipe={}",
                    phase_str,
                    snap.transition_id,
                    snap.active_deck,
                    snap.generation,
                    snap.position_sec,
                    snap.seek_seq,
                    Self::volume_to_linear(self.master_volume),
                    self.norm_gain_a,
                    self.norm_gain_b,
                    self.executed_recipe
                );
                eprintln!("{msg}");
                trace_file_log(&msg);
            }
            let in_transition = matches!(
                snap.transition_phase,
                TransitionPhase::Scheduled | TransitionPhase::Mixing
            ) || snap.crossfade_active;
            let incoming_snap = match snap.active_deck.other() {
                DeckId::A => &snap.deck_a,
                DeckId::B => &snap.deck_b,
            };
            NativeAudioDiagnostics {
                backend: self.backend.as_str().to_string(),
                active: snap.state != EngineState::Stopped,
                state: state_str.to_string(),
                position_sec: snap.position_sec,
                duration_sec: snap.duration_sec,
                sample_rate: snap.sample_rate,
                buffer_fill_pct: (snap.buffer_fill_ratio * 100.0).round(),
                underrun_count: snap.underrun_count,
                callback_count: snap.callback_count,
                reconnect_count: snap.reconnect_count,
                device_lost: snap.device_lost,
                device_name: snap.device_name,
                eof: snap.eof,
                seek_seq: snap.seek_seq,
                process_rss_mb: rss_mb,
                source_kind: self.source_kind.clone(),
                last_error: self.last_error.clone(),
                executed_recipe: self.executed_recipe.clone(),
                executed_fx_style: self.executed_fx_style.clone(),
                executed_loop_mode: self.executed_loop_mode.clone(),
                beat_sync_ratio: self.beat_sync_ratio,
                timing_error_ms: snap.transition_timing_error_ms,
                crossfade_active: snap.crossfade_active,
                standby_deck_ready: !in_transition && eng.is_deck_ready(snap.active_deck.other()),
                transition_id: snap.transition_id,
                transition_phase: snap.transition_phase.as_str().to_string(),
                transition_progress: snap.transition_progress,
                transition_duration_sec: snap.transition_duration_sec,
                active_deck: match snap.active_deck {
                    DeckId::A => "A",
                    DeckId::B => "B",
                }
                .to_string(),
                incoming_position_sec: incoming_snap.position_sec,
                incoming_duration_sec: incoming_snap.duration_sec,
            }
        } else {
            NativeAudioDiagnostics {
                backend: self.backend.as_str().to_string(),
                active: false,
                state: "Idle".to_string(),
                position_sec: 0.0,
                duration_sec: 0.0,
                sample_rate: 0,
                buffer_fill_pct: 0.0,
                underrun_count: 0,
                callback_count: 0,
                reconnect_count: 0,
                device_lost: false,
                device_name: None,
                eof: false,
                seek_seq: 0,
                process_rss_mb: rss_mb,
                source_kind: self.source_kind.clone(),
                last_error: self.last_error.clone(),
                executed_recipe: self.executed_recipe.clone(),
                executed_fx_style: self.executed_fx_style.clone(),
                executed_loop_mode: self.executed_loop_mode.clone(),
                beat_sync_ratio: self.beat_sync_ratio,
                timing_error_ms: 0.0,
                crossfade_active: false,
                standby_deck_ready: false,
                transition_id: 0,
                transition_phase: "Idle".to_string(),
                transition_progress: 0.0,
                transition_duration_sec: 0.0,
                active_deck: "A".to_string(),
                incoming_position_sec: 0.0,
                incoming_duration_sec: 0.0,
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn current_process_rss_mb() -> f64 {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    unsafe {
        let mut counters: ProcessMemoryCounters = std::mem::zeroed();
        counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
            return (counters.working_set_size as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
        }
    }
    0.0
}

#[cfg(not(target_os = "windows"))]
fn current_process_rss_mb() -> f64 {
    0.0
}
