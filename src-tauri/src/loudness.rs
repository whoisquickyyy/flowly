use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ebur128::{EbuR128, Mode};
use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tokio::sync::{Mutex, RwLock};

use crate::models::{ProxyMode, SourceKind, Track};
use crate::providers::{MusicProvider, ProviderRegistry};
use crate::track_cache::TrackCache;

pub const DEFAULT_TARGET_LUFS: f64 = -14.0;
const STREAM_MAX_ACTIVE_SECS: f64 = 60.0;
const STREAM_DOWNLOAD_CAP_BYTES: usize = 5 * 1024 * 1024; // 5 MB (~2 min of 320kbps MP3)
const MAX_CACHE_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoudnessInfo {
    pub integrated_lufs: f64,
    pub true_peak: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoudnessResult {
    pub track_id: String,
    pub source: SourceKind,
    pub integrated_lufs: f64,
    pub true_peak: f64,
    pub gain_db: f64,
    pub gain_linear: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedLoudnessEntry {
    pub integrated_lufs: f64,
    pub true_peak: f64,
    pub gain_db: f64,
    pub updated_at: u64,
}

pub enum AudioInput {
    Path(PathBuf),
    Bytes {
        data: Vec<u8>,
        ext_hint: Option<String>,
        max_active_secs: Option<f64>,
    },
}

pub fn compute_gain_with_peak(
    integrated_lufs: f64,
    true_peak_linear: f64,
    target_lufs: f64,
) -> (f64, f64) {
    let tp = if true_peak_linear.is_finite() && true_peak_linear > 1e-6 {
        Some(true_peak_linear)
    } else {
        None
    };
    let (gain_db, gain_linear, _) =
        flowly_core::transition_planner::compute_canonical_normalization_gain(
            integrated_lufs,
            tp,
            target_lufs,
            1.0,
        );
    (gain_db, gain_linear)
}

pub fn compute_gain(integrated_lufs: f64, target_lufs: f64) -> (f64, f64) {
    compute_gain_with_peak(integrated_lufs, 0.0, target_lufs)
}

fn cache_key(source: SourceKind, track_id: &str) -> String {
    let src = match source {
        SourceKind::Yandex => "yandex",
        SourceKind::SoundCloud => "soundcloud",
        SourceKind::Local => "local",
    };
    format!("{}:{}", src, track_id)
}

pub fn effective_loudness_cache_key(track: &Track) -> String {
    let base = cache_key(track.source, &track.id);
    if let Some(url) = track.playback_url.as_deref() {
        let lower = url.to_ascii_lowercase();
        if track.source == SourceKind::Local
            || (!lower.is_empty()
                && !lower.contains("yandex.net")
                && !lower.contains("yandex.ru")
                && !lower.contains("soundcloud.com")
                && !lower.contains("sndcdn.com"))
        {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            url.hash(&mut h);
            return format!("{}:ver_{:08x}", base, (h.finish() & 0xffff_ffff) as u32);
        }
    }
    base
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct LoudnessCache {
    file_path: PathBuf,
    entries: RwLock<HashMap<String, CachedLoudnessEntry>>,
    inflight: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl LoudnessCache {
    pub fn load(app_data_dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(app_data_dir);
        let file_path = app_data_dir.join("loudness_cache.json");
        let entries = std::fs::read_to_string(&file_path)
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, CachedLoudnessEntry>>(&s).ok())
            .unwrap_or_default();
        Self {
            file_path,
            entries: RwLock::new(entries),
            inflight: Mutex::new(HashMap::new()),
        }
    }

    pub async fn get_by_key(&self, key: &str) -> Option<LoudnessInfo> {
        let guard = self.entries.read().await;
        guard.get(key).map(|e| LoudnessInfo {
            integrated_lufs: e.integrated_lufs,
            true_peak: e.true_peak,
        })
    }

    pub async fn get(&self, source: SourceKind, track_id: &str) -> Option<LoudnessInfo> {
        let key = cache_key(source, track_id);
        self.get_by_key(&key).await
    }

    pub async fn all_lufs_map(&self) -> HashMap<String, f64> {
        let guard = self.entries.read().await;
        guard
            .iter()
            .map(|(k, v)| (k.clone(), v.integrated_lufs))
            .collect()
    }

    pub async fn put_by_key(&self, key: String, info: &LoudnessInfo) {
        let (gain_db, _) =
            compute_gain_with_peak(info.integrated_lufs, info.true_peak, DEFAULT_TARGET_LUFS);
        let entry = CachedLoudnessEntry {
            integrated_lufs: (info.integrated_lufs * 100.0).round() / 100.0,
            true_peak: (info.true_peak * 10000.0).round() / 10000.0,
            gain_db: (gain_db * 100.0).round() / 100.0,
            updated_at: now_unix_secs(),
        };

        let snapshot = {
            let mut guard = self.entries.write().await;
            guard.insert(key, entry);
            if guard.len() > MAX_CACHE_ENTRIES {
                let mut oldest: Vec<(String, u64)> = guard
                    .iter()
                    .map(|(k, v)| (k.clone(), v.updated_at))
                    .collect();
                oldest.sort_by_key(|(_, ts)| *ts);
                let remove_count = guard.len() - (MAX_CACHE_ENTRIES * 9 / 10);
                for (k, _) in oldest.into_iter().take(remove_count) {
                    guard.remove(&k);
                }
            }
            guard.clone()
        };

        let path = self.file_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(json) = serde_json::to_string(&snapshot) {
                let tmp = path.with_extension("json.tmp");
                if std::fs::write(&tmp, json.as_bytes()).is_ok() {
                    let _ = std::fs::rename(&tmp, &path);
                }
            }
        })
        .await;
    }

    pub async fn put(&self, source: SourceKind, track_id: &str, info: &LoudnessInfo) {
        self.put_by_key(cache_key(source, track_id), info).await;
    }

    async fn lock_for(&self, key: &str) -> Arc<Mutex<()>> {
        let mut map = self.inflight.lock().await;
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}

fn parse_replaygain_db(raw: &str) -> Option<f64> {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
        .trim()
        .replace(',', ".");
    let val = cleaned.parse::<f64>().ok()?;
    if val.is_finite() && (-40.0..=40.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}

fn parse_r128_q78_db(raw: &str) -> Option<f64> {
    let val = raw.trim().parse::<f64>().ok()?;
    let db = val / 256.0;
    if db.is_finite() && (-40.0..=40.0).contains(&db) {
        Some(db)
    } else {
        None
    }
}

/// Проверяет теги REPLAYGAIN_TRACK_GAIN и R128_TRACK_GAIN у локального файла.
/// Возвращает integrated_lufs в шкале EBU R128 (ReplayGain: -18 LUFS ref, R128: -23 LUFS ref).
fn read_loudness_tags(path: &Path) -> Option<LoudnessInfo> {
    let tagged = lofty::read_from_path(path).ok()?;
    let mut rg_gain_db: Option<f64> = None;
    let mut r128_gain_db: Option<f64> = None;
    let mut true_peak: f64 = 0.0;

    for tag in tagged.tags() {
        for item in tag.items() {
            let Some(val) = item.value().text() else {
                continue;
            };
            match item.key() {
                ItemKey::ReplayGainTrackGain => {
                    if rg_gain_db.is_none() {
                        rg_gain_db = parse_replaygain_db(val);
                    }
                }
                ItemKey::ReplayGainTrackPeak => {
                    if let Ok(p) = val.trim().parse::<f64>() {
                        if p.is_finite() && p > 0.0 {
                            true_peak = p;
                        }
                    }
                }
                ItemKey::Unknown(k) => {
                    let upper = k.to_ascii_uppercase();
                    if upper == "REPLAYGAIN_TRACK_GAIN" && rg_gain_db.is_none() {
                        rg_gain_db = parse_replaygain_db(val);
                    } else if upper == "R128_TRACK_GAIN" && r128_gain_db.is_none() {
                        r128_gain_db = parse_r128_q78_db(val);
                    } else if upper == "REPLAYGAIN_TRACK_PEAK" && true_peak == 0.0 {
                        if let Ok(p) = val.trim().parse::<f64>() {
                            if p.is_finite() && p > 0.0 {
                                true_peak = p;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(r128_db) = r128_gain_db {
        // R128_TRACK_GAIN задан относительно -23.0 LUFS
        let integrated_lufs = -23.0 - r128_db;
        return Some(LoudnessInfo {
            integrated_lufs,
            true_peak,
        });
    }

    if let Some(rg_db) = rg_gain_db {
        // REPLAYGAIN_TRACK_GAIN задан относительно -18.0 LUFS
        let integrated_lufs = -18.0 - rg_db;
        return Some(LoudnessInfo {
            integrated_lufs,
            true_peak,
        });
    }

    None
}

fn analyze_mss(mss: MediaSourceStream, hint: Hint, max_active_secs: Option<f64>) -> Result<LoudnessInfo, String> {
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("symphonia probe failed: {}", e))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "No audio track found".to_string())?;
    let track_id = track.id;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("symphonia decoder init failed: {}", e))?;

    let mut ebu: Option<EbuR128> = None;
    let mut channels: usize = 0;
    let mut sample_rate: u32 = 0;
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut started_audio = false;
    let mut analyzed_frames: u64 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let ch = spec.channels.count();
        if ch == 0 || spec.rate == 0 {
            continue;
        }

        if ebu.is_none() {
            channels = ch;
            sample_rate = spec.rate;
            let meter = EbuR128::new(ch as u32, spec.rate, Mode::I | Mode::TRUE_PEAK)
                .map_err(|e| format!("ebur128 init failed: {:?}", e))?;
            ebu = Some(meter);
        } else if ch != channels || spec.rate != sample_rate {
            // Смена формата посреди потока: пропускаем нестандартный пакет
            continue;
        }

        let buf = sample_buf.get_or_insert_with(|| {
            SampleBuffer::<f32>::new(decoded.capacity() as u64, spec)
        });
        if buf.capacity() < decoded.frames() * ch {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let samples = buf.samples();
        if samples.is_empty() {
            continue;
        }

        // Исключаем тишину в начале трека
        if !started_audio {
            let peak = samples.iter().fold(0.0f32, |acc, &s| acc.max(s.abs()));
            if peak < 1e-4 {
                continue;
            }
            started_audio = true;
        }

        if let Some(ref mut meter) = ebu {
            if meter.add_frames_f32(samples).is_ok() {
                analyzed_frames += (samples.len() / channels) as u64;
            }
        }

        if let Some(max_secs) = max_active_secs {
            if sample_rate > 0 && (analyzed_frames as f64 / sample_rate as f64) >= max_secs {
                break;
            }
        }
    }

    let meter = ebu.ok_or_else(|| "No decodable audio frames".to_string())?;
    let integrated_lufs = meter
        .loudness_global()
        .map_err(|e| format!("loudness_global failed: {:?}", e))?;
    if !integrated_lufs.is_finite() || integrated_lufs < -70.0 {
        return Err("Track is silent or too quiet to measure".to_string());
    }

    let mut max_tp = 0.0f64;
    for ch in 0..channels {
        if let Ok(tp) = meter.true_peak(ch as u32) {
            if tp.is_finite() && tp > max_tp {
                max_tp = tp;
            }
        }
    }

    Ok(LoudnessInfo {
        integrated_lufs,
        true_peak: max_tp,
    })
}

pub fn analyze_loudness(input: AudioInput) -> Result<LoudnessInfo, String> {
    match input {
        AudioInput::Path(path) => {
            if let Some(from_tags) = read_loudness_tags(&path) {
                return Ok(from_tags);
            }
            let file = std::fs::File::open(&path)
                .map_err(|e| format!("Failed to open audio file: {}", e))?;
            let mss = MediaSourceStream::new(Box::new(file), Default::default());
            let mut hint = Hint::new();
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                hint.with_extension(ext);
            }
            analyze_mss(mss, hint, None)
        }
        AudioInput::Bytes {
            data,
            ext_hint,
            max_active_secs,
        } => {
            let cursor = Cursor::new(data);
            let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
            let mut hint = Hint::new();
            if let Some(ext) = ext_hint {
                hint.with_extension(&ext);
            }
            analyze_mss(mss, hint, max_active_secs)
        }
    }
}

fn guess_ext_from_mime_or_url(mime: Option<&str>, url: &str) -> Option<String> {
    if let Some(m) = mime {
        let lower = m.to_ascii_lowercase();
        if lower.contains("mpeg") || lower.contains("mp3") {
            return Some("mp3".to_string());
        }
        if lower.contains("mp4") || lower.contains("aac") || lower.contains("m4a") {
            return Some("mp4".to_string());
        }
        if lower.contains("flac") {
            return Some("flac".to_string());
        }
        if lower.contains("ogg") || lower.contains("opus") || lower.contains("vorbis") {
            return Some("ogg".to_string());
        }
        if lower.contains("wav") {
            return Some("wav".to_string());
        }
    }
    let path_part = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    for ext in ["mp3", "m4a", "mp4", "aac", "flac", "ogg", "opus", "wav"] {
        if path_part.ends_with(&format!(".{}", ext)) {
            return Some(if ext == "m4a" { "mp4".to_string() } else { ext.to_string() });
        }
    }
    None
}

pub async fn analyze_and_cache_track(
    track: &Track,
    target_lufs: f64,
    loudness_cache: &LoudnessCache,
    track_cache: &TrackCache,
    registry: &Arc<RwLock<ProviderRegistry>>,
) -> Result<LoudnessResult, String> {
    let key = effective_loudness_cache_key(track);
    if let Some(cached) = loudness_cache.get_by_key(&key).await {
        let (gain_db, gain_linear) =
            compute_gain_with_peak(cached.integrated_lufs, cached.true_peak, target_lufs);
        return Ok(LoudnessResult {
            track_id: track.id.clone(),
            source: track.source,
            integrated_lufs: cached.integrated_lufs,
            true_peak: cached.true_peak,
            gain_db,
            gain_linear,
        });
    }

    // Fast metadata path: Yandex API EBU R128 hint when standard version (no UNCUT/UGC override)
    if track.source == SourceKind::Yandex && key == cache_key(track.source, &track.id) {
        if let Some((lufs, tp_lin)) =
            crate::providers::yandex::YandexMusicProvider::cached_r128_hint(&track.id)
        {
            let info = LoudnessInfo {
                integrated_lufs: lufs,
                true_peak: tp_lin,
            };
            loudness_cache.put_by_key(key, &info).await;
            let (gain_db, gain_linear) =
                compute_gain_with_peak(info.integrated_lufs, info.true_peak, target_lufs);
            return Ok(LoudnessResult {
                track_id: track.id.clone(),
                source: track.source,
                integrated_lufs: info.integrated_lufs,
                true_peak: info.true_peak,
                gain_db,
                gain_linear,
            });
        }
    }

    let lock = loudness_cache.lock_for(&key).await;
    let _guard = lock.lock().await;

    // Повторная проверка после захвата лока (другой поток мог уже посчитать)
    if let Some(cached) = loudness_cache.get_by_key(&key).await {
        let (gain_db, gain_linear) =
            compute_gain_with_peak(cached.integrated_lufs, cached.true_peak, target_lufs);
        return Ok(LoudnessResult {
            track_id: track.id.clone(),
            source: track.source,
            integrated_lufs: cached.integrated_lufs,
            true_peak: cached.true_peak,
            gain_db,
            gain_linear,
        });
    }

    let info = if track.source == SourceKind::Local {
        let raw_url = track
            .playback_url
            .as_deref()
            .ok_or_else(|| "Local track has no path".to_string())?;
        let path_str = raw_url.strip_prefix("local://").unwrap_or(raw_url).to_string();
        let path = PathBuf::from(path_str);
        tokio::task::spawn_blocking(move || analyze_loudness(AudioInput::Path(path)))
            .await
            .map_err(|e| format!("Loudness task join error: {}", e))??
    } else {
        let playback_url = match track.playback_url.clone() {
            Some(u) if !u.is_empty() => u,
            _ => {
                let reg = registry.read().await;
                reg.resolve_playback_url(track.source, &track.id)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Playback URL unavailable".to_string())?
            }
        };

        if let Some((cached_path, mime)) = track_cache.get_cached(&playback_url) {
            let ext = guess_ext_from_mime_or_url(Some(&mime), &playback_url);
            tokio::task::spawn_blocking(move || {
                let data = std::fs::read(&cached_path)
                    .map_err(|e| format!("Failed to read cached audio: {}", e))?;
                analyze_loudness(AudioInput::Bytes {
                    data,
                    ext_hint: ext,
                    max_active_secs: Some(STREAM_MAX_ACTIVE_SECS),
                })
            })
            .await
            .map_err(|e| format!("Loudness task join error: {}", e))??
        } else if playback_url.to_ascii_lowercase().contains(".m3u8") {
            let (client, wrap) = {
                let reg = registry.read().await;
                (
                    reg.soundcloud.client().clone(),
                    reg.soundcloud.proxy_config().mode == ProxyMode::Direct,
                )
            };
            let buf = crate::proxy_server::assemble_hls_mp4(&client, &playback_url, wrap)
                .await
                .ok_or_else(|| "Failed to assemble HLS stream for loudness analysis".to_string())?;
            track_cache
                .store_bytes(&playback_url, "audio/mp4", &buf)
                .await;
            tokio::task::spawn_blocking(move || {
                analyze_loudness(AudioInput::Bytes {
                    data: buf,
                    ext_hint: Some("mp4".to_string()),
                    max_active_secs: Some(STREAM_MAX_ACTIVE_SECS),
                })
            })
            .await
            .map_err(|e| format!("Loudness task join error: {}", e))??
        } else {
            let client = {
                let reg = registry.read().await;
                match track.source {
                    SourceKind::Yandex => reg.yandex.client().clone(),
                    SourceKind::SoundCloud => reg.soundcloud.client().clone(),
                    SourceKind::Local => unreachable!(),
                }
            };
            let resp = client
                .get(&playback_url)
                .send()
                .await
                .map_err(|e| format!("Stream download failed: {}", e))?;
            if !resp.status().is_success() {
                return Err(format!("Stream HTTP {}", resp.status()));
            }
            let mime = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let ext = guess_ext_from_mime_or_url(mime.as_deref(), &playback_url);

            let mut resp = resp;
            let mut buf = Vec::with_capacity(1024 * 1024);
            let mut truncated = false;
            while let Ok(Some(chunk)) = resp.chunk().await {
                let remaining = STREAM_DOWNLOAD_CAP_BYTES.saturating_sub(buf.len());
                if remaining == 0 {
                    truncated = true;
                    break;
                }
                if chunk.len() > remaining {
                    buf.extend_from_slice(&chunk[..remaining]);
                    truncated = true;
                    break;
                }
                buf.extend_from_slice(&chunk);
            }

            if !truncated && buf.len() >= 16 * 1024 {
                track_cache
                    .store_bytes(
                        &playback_url,
                        mime.as_deref().unwrap_or("audio/mpeg"),
                        &buf,
                    )
                    .await;
            }

            tokio::task::spawn_blocking(move || {
                analyze_loudness(AudioInput::Bytes {
                    data: buf,
                    ext_hint: ext,
                    max_active_secs: Some(STREAM_MAX_ACTIVE_SECS),
                })
            })
            .await
            .map_err(|e| format!("Loudness task join error: {}", e))??
        }
    };

    loudness_cache.put_by_key(key, &info).await;
    let (gain_db, gain_linear) =
        compute_gain_with_peak(info.integrated_lufs, info.true_peak, target_lufs);
    Ok(LoudnessResult {
        track_id: track.id.clone(),
        source: track.source,
        integrated_lufs: info.integrated_lufs,
        true_peak: info.true_peak,
        gain_db,
        gain_linear,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_loudness_protects_true_peak_and_isolates_uncut_keys() {
        // Loud -5.0 LUFS track attenuates down to -14.0 LUFS (-9.0 dB)
        let (db_loud, lin_loud) = compute_gain_with_peak(-5.0, 1.0, -14.0);
        assert!((db_loud - (-9.0)).abs() < 0.01);
        assert!((lin_loud - 0.355).abs() < 0.01);

        // Quiet -20.0 LUFS track with 0.90 linear true peak (-0.9 dBTP) must be capped so true peak + gain <= -2.0 dBTP
        let (db_quiet, lin_quiet) = compute_gain_with_peak(-20.0, 0.90, -14.0);
        assert!(db_quiet < 0.0, "High-peak quiet track must not boost into clipping: db={db_quiet}");
        assert!(lin_quiet < 1.0);

        let (db_plain, _) = compute_gain(-8.0, -14.0);
        assert!((db_plain - (-6.0)).abs() < 0.01);

        let base_tr = Track {
            id: "ym:123".into(),
            title: "T".into(),
            artist: "A".into(),
            album: "Al".into(),
            artwork: String::new(),
            duration: 180,
            source: SourceKind::Yandex,
            genre: None,
            release_year: None,
            playback_url: Some("https://s1.storage.yandex.net/get-mp3/abc/123".into()),
            external_url: String::new(),
            audio_quality: None,
            rating: None,
            accent_color: "#fff".into(),
            background_video_url: None,
            version: None,
            disc: None,
        };
        let mut uncut_tr = base_tr.clone();
        uncut_tr.playback_url = Some("https://cdn.ugc.example/uncut/123.flac".into());
        assert_ne!(
            effective_loudness_cache_key(&base_tr),
            effective_loudness_cache_key(&uncut_tr),
            "UNCUT/UGC replacement URL must never reuse original Yandex loudness key"
        );
    }
}
