use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use sha2::{Digest, Sha256};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::models::TransitionPlan;
use super::offline_render::render_composite_transition_stereo;

const DEFAULT_MAX_ENTRIES: usize = 16;
const DEFAULT_MAX_BYTES: u64 = 48 * 1024 * 1024; // 48 MB bounded LRU
const TARGET_PRERENDER_SR: u32 = 44_100;

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPreRenderedTransition {
    pub wav_path: String,
    pub cache_key: String,
    pub out_start_sec: f64,
    pub in_resume_sec: f64,
    pub duration_sec: f64,
    pub render_time_ms: f64,
    pub rtf: f64,
    pub cache_bytes: u64,
    pub peak_dbfs: f64,
    pub max_step_delta: f32,
    pub beat_loop_applied: bool,
    pub drop_swap_applied: bool,
    pub vocal_pocket_applied: bool,
    pub echo_tail_applied: bool,
    pub reverb_wash_applied: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPreRenderCacheStats {
    pub entry_count: u32,
    pub total_bytes: u64,
    pub max_entries: u32,
    pub max_bytes: u64,
}

#[inline]
pub fn is_generation_current(active_gen: &AtomicU64, expected_gen: u64) -> bool {
    active_gen.load(Ordering::Acquire) == expected_gen
}

pub struct TransitionPreRenderCache {
    dir: PathBuf,
    max_entries: usize,
    max_bytes: u64,
    lock: Mutex<()>,
}

impl TransitionPreRenderCache {
    pub fn new(cache_root: &Path) -> Self {
        Self::new_with_limits(cache_root, DEFAULT_MAX_ENTRIES, DEFAULT_MAX_BYTES)
    }

    pub fn new_with_limits(cache_root: &Path, max_entries: usize, max_bytes: u64) -> Self {
        let dir = cache_root.join("prerender_transitions");
        let _ = std::fs::create_dir_all(&dir);
        // Clean up any stale .tmp files left by previous runs
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                if e.path().extension().and_then(|s| s.to_str()) == Some("tmp") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Self {
            dir,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(64 * 1024),
            lock: Mutex::new(()),
        }
    }

    fn wav_path(&self, key: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(key.as_bytes());
        let hex: String = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect();
        self.dir.join(format!("{}.wav", hex))
    }

    pub fn get_wav_path(&self, key: &str) -> Option<(PathBuf, u64)> {
        let p = self.wav_path(key);
        let meta = std::fs::metadata(&p).ok()?;
        if meta.len() <= 44 {
            return None;
        }
        Some((p, meta.len()))
    }

    pub fn store_wav(&self, key: &str, pcm_stereo: &[f32], sample_rate: u32) -> std::io::Result<(PathBuf, u64)> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::create_dir_all(&self.dir);
        let target = self.wav_path(key);
        let tmp = self.dir.join(format!(
            ".tmp_{}_{}.tmp",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));

        let num_samples = pcm_stereo.len();
        let data_bytes = (num_samples * 2) as u32;
        let riff_size = 36u32.saturating_add(data_bytes);
        let byte_rate = sample_rate * 2 * 2;

        {
            let mut f = File::create(&tmp)?;
            f.write_all(b"RIFF")?;
            f.write_all(&riff_size.to_le_bytes())?;
            f.write_all(b"WAVE")?;
            f.write_all(b"fmt ")?;
            f.write_all(&16u32.to_le_bytes())?;
            f.write_all(&1u16.to_le_bytes())?; // PCM
            f.write_all(&2u16.to_le_bytes())?; // stereo
            f.write_all(&sample_rate.to_le_bytes())?;
            f.write_all(&byte_rate.to_le_bytes())?;
            f.write_all(&4u16.to_le_bytes())?; // block align
            f.write_all(&16u16.to_le_bytes())?; // bits per sample
            f.write_all(b"data")?;
            f.write_all(&data_bytes.to_le_bytes())?;

            let mut bytes = Vec::with_capacity(num_samples * 2);
            for &s in pcm_stereo {
                let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                bytes.extend_from_slice(&q.to_le_bytes());
            }
            f.write_all(&bytes)?;
            f.flush()?;
        }

        std::fs::rename(&tmp, &target)?;
        let size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        self.evict_if_needed_locked(&target);
        Ok((target, size))
    }

    pub fn clear(&self) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for e in entries.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    pub fn stats(&self) -> FfiPreRenderCacheStats {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut count = 0u32;
        let mut total = 0u64;
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("wav") {
                    if let Ok(m) = e.metadata() {
                        count += 1;
                        total += m.len();
                    }
                }
            }
        }
        FfiPreRenderCacheStats {
            entry_count: count,
            total_bytes: total,
            max_entries: self.max_entries as u32,
            max_bytes: self.max_bytes,
        }
    }

    fn evict_if_needed_locked(&self, keep_path: &Path) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("wav") {
                continue;
            }
            if let Ok(m) = e.metadata() {
                let mtime = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                items.push((p, m.len(), mtime));
            }
        }
        items.sort_by_key(|x| x.2);
        let mut total_bytes: u64 = items.iter().map(|x| x.1).sum();
        let mut count = items.len();
        for (p, sz, _) in items {
            if count <= self.max_entries && total_bytes <= self.max_bytes {
                break;
            }
            if p == keep_path {
                continue;
            }
            if std::fs::remove_file(&p).is_ok() {
                total_bytes = total_bytes.saturating_sub(sz);
                count = count.saturating_sub(1);
            }
        }
    }
}

fn decode_window_stereo_f32(
    path: &str,
    win_start_sec: f64,
    win_end_sec: f64,
    target_sr: u32,
    active_gen: &AtomicU64,
    expected_gen: u64,
) -> Option<Vec<f32>> {
    if !is_generation_current(active_gen, expected_gen) {
        return None;
    }
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = Path::new(path).extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions {
                limit_metadata_bytes: symphonia::core::meta::Limit::Maximum(64 * 1024),
                limit_visual_bytes: symphonia::core::meta::Limit::Maximum(0),
            },
        )
        .ok()?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.unwrap_or(target_sr).max(8000);
    let time_base = track.codec_params.time_base;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;

    if win_start_sec > 1.5 {
        let seek_sec = (win_start_sec - 0.5).max(0.0);
        let _ = format.seek(
            symphonia::core::formats::SeekMode::Coarse,
            symphonia::core::formats::SeekTo::Time {
                time: symphonia::core::units::Time::from(seek_sec),
                track_id: Some(track_id),
            },
        );
    }

    let mut raw_stereo: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut started_capture = false;
    let mut captured_frames = 0usize;
    let need_frames = ((win_end_sec - win_start_sec).max(0.5) * src_sr as f64).ceil() as usize;

    while is_generation_current(active_gen, expected_gen) {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let pkt_sec = time_base
            .map(|tb| {
                let t = tb.calc_time(packet.ts());
                t.seconds as f64 + t.frac
            })
            .unwrap_or(0.0);

        if pkt_sec + 1.0 < win_start_sec {
            continue;
        }

        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let frames = decoded.frames();
        let sb = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        sb.copy_interleaved_ref(decoded);
        let samples = sb.samples();

        let skip_f = if !started_capture && pkt_sec < win_start_sec {
            ((win_start_sec - pkt_sec) * src_sr as f64).round() as usize
        } else {
            0
        };
        started_capture = true;

        for f in skip_f..frames {
            let l = samples[f * ch];
            let r = if ch > 1 { samples[f * ch + 1] } else { l };
            raw_stereo.push(l);
            raw_stereo.push(r);
            captured_frames += 1;
            if captured_frames >= need_frames {
                break;
            }
        }
        if captured_frames >= need_frames {
            break;
        }
    }

    if !is_generation_current(active_gen, expected_gen) || raw_stereo.is_empty() {
        return None;
    }

    if src_sr == target_sr {
        return Some(raw_stereo);
    }

    // Linear resample to target_sr
    let src_frames = raw_stereo.len() / 2;
    let out_frames = ((src_frames as f64) * target_sr as f64 / src_sr as f64).round() as usize;
    let mut resampled = Vec::with_capacity(out_frames * 2);
    let step = src_sr as f64 / target_sr as f64;
    for i in 0..out_frames {
        let pos = i as f64 * step;
        let i0 = (pos.floor() as usize).min(src_frames.saturating_sub(1));
        let i1 = (i0 + 1).min(src_frames.saturating_sub(1));
        let frac = (pos - i0 as f64) as f32;
        let l = raw_stereo[i0 * 2] * (1.0 - frac) + raw_stereo[i1 * 2] * frac;
        let r = raw_stereo[i0 * 2 + 1] * (1.0 - frac) + raw_stereo[i1 * 2 + 1] * frac;
        resampled.push(l);
        resampled.push(r);
    }
    Some(resampled)
}

pub fn prerender_transition_to_cache(
    cache: &TransitionPreRenderCache,
    active_gen: &AtomicU64,
    from_path: &str,
    to_path: &str,
    plan: &TransitionPlan,
    expected_gen: u64,
) -> Option<FfiPreRenderedTransition> {
    let t0 = Instant::now();
    if !is_generation_current(active_gen, expected_gen) || plan.duration_sec <= 0.25 {
        return None;
    }

    let cache_key = format!(
        "{}:{}:{:.3}:{:.3}:{:.3}:{}:{}:{:?}:{:.3}:{:.3}",
        plan.from_track_id,
        plan.to_track_id,
        plan.out_start_source_sec,
        plan.in_start_source_sec,
        plan.duration_sec,
        plan.recipe.recipe_name,
        plan.recipe.loop_duration_beats,
        plan.recipe.fx_style,
        plan.outgoing_gain_linear,
        plan.incoming_gain_linear
    );

    if let Some((cached_wav, cached_bytes)) = cache.get_wav_path(&cache_key) {
        let render_time_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let dur_ms = (plan.duration_sec * 1000.0).max(1.0);
        return Some(FfiPreRenderedTransition {
            wav_path: cached_wav.to_string_lossy().to_string(),
            cache_key,
            out_start_sec: plan.out_start_source_sec,
            in_resume_sec: (plan.in_start_source_sec + plan.duration_sec).max(0.0),
            duration_sec: plan.duration_sec,
            render_time_ms: (render_time_ms * 100.0).round() / 100.0,
            rtf: ((render_time_ms / dur_ms) * 1000.0).round() / 1000.0,
            cache_bytes: cached_bytes,
            peak_dbfs: -1.0,
            max_step_delta: 0.0,
            beat_loop_applied: plan.recipe.loop_duration_beats > 0,
            drop_swap_applied: false,
            vocal_pocket_applied: plan.recipe.vocal_pocket_db < -0.5,
            echo_tail_applied: plan.recipe.echo_tail_wet > 0.01,
            reverb_wash_applied: plan.recipe.reverb_wash_wet > 0.01,
        });
    }

    let loop_pad_sec = if plan.recipe.loop_duration_beats > 0 { 12.5 } else { 0.5 };
    let from_win_start = (plan.out_start_source_sec - loop_pad_sec).max(0.0);
    let from_win_end = plan.out_end_source_sec + 0.25;
    let to_win_start = plan.in_start_source_sec.max(0.0);
    let to_win_end = to_win_start + plan.duration_sec + 2.5;

    let from_pcm = decode_window_stereo_f32(
        from_path,
        from_win_start,
        from_win_end,
        TARGET_PRERENDER_SR,
        active_gen,
        expected_gen,
    )?;
    let to_pcm = decode_window_stereo_f32(
        to_path,
        to_win_start,
        to_win_end,
        TARGET_PRERENDER_SR,
        active_gen,
        expected_gen,
    )?;

    if !is_generation_current(active_gen, expected_gen) {
        return None;
    }

    let mut local_plan = plan.clone();
    local_plan.out_start_source_sec = (plan.out_start_source_sec - from_win_start).max(0.0);
    local_plan.out_end_source_sec = (plan.out_end_source_sec - from_win_start).max(local_plan.out_start_source_sec);
    local_plan.in_start_source_sec = 0.0;

    let rendered = render_composite_transition_stereo(&from_pcm, &to_pcm, TARGET_PRERENDER_SR, &local_plan);
    if !is_generation_current(active_gen, expected_gen) || rendered.pcm_stereo.is_empty() {
        return None;
    }

    let (wav_path, cache_bytes) = cache
        .store_wav(&cache_key, &rendered.pcm_stereo, TARGET_PRERENDER_SR)
        .ok()?;
    let render_time_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let dur_ms = (rendered.duration_sec * 1000.0).max(1.0);

    Some(FfiPreRenderedTransition {
        wav_path: wav_path.to_string_lossy().to_string(),
        cache_key,
        out_start_sec: plan.out_start_source_sec,
        in_resume_sec: (to_win_start + rendered.in_resume_sec * 1000.0 / 1000.0 * 1000.0).round() / 1000.0,
        duration_sec: rendered.duration_sec,
        render_time_ms: (render_time_ms * 100.0).round() / 100.0,
        rtf: ((render_time_ms / dur_ms) * 1000.0).round() / 1000.0,
        cache_bytes,
        peak_dbfs: (rendered.report.peak_dbfs * 100.0).round() / 100.0,
        max_step_delta: rendered.report.max_step_delta,
        beat_loop_applied: rendered.beat_loop_applied,
        drop_swap_applied: rendered.drop_swap_applied,
        vocal_pocket_applied: rendered.vocal_pocket_applied,
        echo_tail_applied: rendered.echo_tail_applied,
        reverb_wash_applied: rendered.reverb_wash_applied,
    })
}
