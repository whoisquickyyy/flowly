//! Headless Transition Sound Lab for Flowly Desktop QA (zero UI changes).
//!
//! Scans real cached tracks from `%APPDATA%\com.flowly.music\track_cache`, runs
//! AnalysisV2 + TransitionPlannerEngine, executes ALL DSP recipes through BOTH
//! Pre-render (`offline_render::render_composite_transition`) and Real-Time
//! (`OfflineMixerHarness`), detects sonic defects, compares A (legacy/unfixed) vs
//! B (improved) variants at identical -14.0 LUFS loudness, and exports labeled WAVs
//! plus Gain-vs-Time CSV/SVG diagnostics to `C:\Projects\flowly-transition-qa`.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use flowly_audio::clock::{AudioClock, EngineState};
use flowly_audio::output::{create_mixer_command_ring, MixerCommand, OfflineMixerHarness};
use flowly_audio::resample::AudioResampler;
use flowly_audio::ring::create_pcm_ring;
use flowly_audio::DeckId;
use flowly_core::audio_analyzer::{
    measure_stereo_lufs_and_true_peak, AudioAnalysisV2, AudioAnalyzerEngine,
};
use flowly_core::transition_planner::offline_render::render_composite_transition_stereo;
use flowly_core::transition_planner::{
    AutoMixSettingsInput, AutoMixTimelineMode, TransitionEqPlanMode, TransitionFilterMode,
    TransitionFxStyle, TransitionLoopMode, TransitionPlan, TransitionPlanRequest,
    TransitionPlannerEngine, TransitionVolumeProfile,
};
use ringbuf::traits::Producer;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

const TARGET_SR: u32 = 48_000;

#[allow(dead_code)]
struct DecodedTrack {
    name: String,
    path: PathBuf,
    stereo_48k: Vec<f32>,
    duration_sec: f64,
    analysis: AudioAnalysisV2,
    lufs: f64,
    true_peak: f64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct TransitionAudit {
    label: String,
    lufs: f64,
    true_peak_db: f64,
    clipped: usize,
    max_step_delta: f32,
    bass_overlap_ratio_db: f64,
    vocal_overlap_ratio_db: f64,
    mid_dip_db: f64,
    tail_seam_jump_db: f64,
    warnings: Vec<String>,
}

fn decode_file_to_48k_stereo(path: &Path) -> Result<(Vec<f32>, f64), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("open: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("probe: {e}"))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?;
    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.unwrap_or(44_100).max(8000);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("decoder: {e}"))?;

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut stereo_src = Vec::new();
    let mut resampled_out = Vec::new();
    let mut resampler = AudioResampler::new(src_sr, TARGET_SR);

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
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
        let ch = spec.channels.count().max(1);
        let buf = sample_buf
            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if buf.capacity() < decoded.frames() * ch {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let raw = buf.samples();
        stereo_src.clear();
        if ch == 1 {
            stereo_src.reserve(raw.len() * 2);
            for &s in raw {
                stereo_src.push(s);
                stereo_src.push(s);
            }
        } else {
            stereo_src.reserve((raw.len() / ch) * 2);
            for frame in raw.chunks_exact(ch) {
                stereo_src.push(frame[0]);
                stereo_src.push(frame[1]);
            }
        }
        let mut temp = Vec::new();
        resampler.process(&stereo_src, &mut temp);
        resampled_out.extend_from_slice(&temp);
    }

    let dur = (resampled_out.len() / 2) as f64 / TARGET_SR as f64;
    Ok((resampled_out, dur))
}

fn rms_band_db(stereo: &[f32], start_f: usize, end_f: usize, mode: &str) -> f64 {
    let total_f = stereo.len() / 2;
    let s = start_f.min(total_f);
    let e = end_f.min(total_f);
    if e <= s {
        return -120.0;
    }
    let dt = 1.0 / TARGET_SR as f64;
    let mut lp_120 = 0.0f64;
    let a_120 = dt / (1.0 / (2.0 * PI * 120.0) + dt);
    let mut lp_350 = 0.0f64;
    let a_350 = dt / (1.0 / (2.0 * PI * 350.0) + dt);
    let mut lp_3200 = 0.0f64;
    let a_3200 = dt / (1.0 / (2.0 * PI * 3200.0) + dt);

    let mut sum_sq = 0.0f64;
    for f in s..e {
        let m = 0.5 * (stereo[f * 2] as f64 + stereo[f * 2 + 1] as f64);
        let val = match mode {
            "bass" => {
                lp_120 += a_120 * (m - lp_120);
                lp_120
            }
            "vocal" => {
                lp_350 += a_350 * (m - lp_350);
                lp_3200 += a_3200 * (m - lp_3200);
                lp_3200 - lp_350
            }
            _ => m,
        };
        sum_sq += val * val;
    }
    let rms = (sum_sq / (e - s) as f64).sqrt().max(1e-9);
    20.0 * rms.log10()
}

fn audit_transition_pcm(
    label: &str,
    pcm: &[f32],
    pre_frames: usize,
    overlap_frames: usize,
    from_dry_bass_db: f64,
    to_dry_bass_db: f64,
    from_dry_vocal_db: f64,
    to_dry_vocal_db: f64,
) -> TransitionAudit {
    let (lufs, tp_lin) = measure_stereo_lufs_and_true_peak(pcm, TARGET_SR);
    let tp_db = if tp_lin > 1e-9 {
        20.0 * tp_lin.log10()
    } else {
        -120.0
    };
    let mut clipped = 0usize;
    let mut max_step = 0.0f32;
    let total_f = pcm.len() / 2;
    for f in 0..total_f {
        let l = pcm[f * 2];
        let r = pcm[f * 2 + 1];
        if l.abs() > 0.999 || r.abs() > 0.999 || !l.is_finite() || !r.is_finite() {
            clipped += 1;
        }
        if f > 0 {
            let dl = (l - pcm[(f - 1) * 2]).abs();
            let dr = (r - pcm[(f - 1) * 2 + 1]).abs();
            max_step = max_step.max(dl).max(dr);
        }
    }

    let pre_rms = rms_band_db(pcm, 0, pre_frames.min(total_f), "full");
    let ov_start = pre_frames.min(total_f);
    let ov_end = (pre_frames + overlap_frames).min(total_f);
    let ov_mid_s = ov_start + overlap_frames / 4;
    let ov_mid_e = ov_start + (overlap_frames * 3) / 4;
    let ov_bass = rms_band_db(pcm, ov_mid_s, ov_mid_e, "bass");
    let ov_vocal = rms_band_db(pcm, ov_mid_s, ov_mid_e, "vocal");

    let ref_bass = from_dry_bass_db.max(to_dry_bass_db);
    let ref_vocal = from_dry_vocal_db.max(to_dry_vocal_db);
    let bass_overlap_ratio_db = ov_bass - ref_bass;
    let vocal_overlap_ratio_db = ov_vocal - ref_vocal;

    // 300ms windowed RMS across overlap to detect loudness dips
    let win = (TARGET_SR as usize * 3) / 10;
    let mut min_ov_rms = 0.0f64;
    let mut first_win = true;
    let mut pos = ov_start;
    while pos + win <= ov_end {
        let w_db = rms_band_db(pcm, pos, pos + win, "full");
        if first_win || w_db < min_ov_rms {
            min_ov_rms = w_db;
            first_win = false;
        }
        pos += win / 2;
    }
    let mid_dip_db = if first_win { 0.0 } else { min_ov_rms - pre_rms };

    // Tail seam jump at ov_end (+/- 50ms)
    let seam_w = (TARGET_SR as usize / 20).max(1);
    let before_seam = rms_band_db(pcm, ov_end.saturating_sub(seam_w), ov_end, "full");
    let after_seam = rms_band_db(pcm, ov_end, (ov_end + seam_w).min(total_f), "full");
    let tail_seam_jump_db = after_seam - before_seam;

    let mut warnings = Vec::new();
    if clipped > 0 || tp_db > -0.2 {
        warnings.push(format!("clip/tp={tp_db:.2}dB"));
    }
    if max_step > 0.35 {
        warnings.push(format!("click max_step={max_step:.3}"));
    }
    if bass_overlap_ratio_db > 2.5 {
        warnings.push(format!("bass_buildup +{bass_overlap_ratio_db:.1}dB"));
    } else if bass_overlap_ratio_db < -5.5 {
        warnings.push(format!("bass_hole {bass_overlap_ratio_db:.1}dB"));
    }
    if vocal_overlap_ratio_db > 2.4 {
        warnings.push(format!("vocal_clash +{vocal_overlap_ratio_db:.1}dB"));
    }
    if mid_dip_db < -5.5 {
        warnings.push(format!("loudness_dip {mid_dip_db:.1}dB"));
    }

    TransitionAudit {
        label: label.to_string(),
        lufs,
        true_peak_db: tp_db,
        clipped,
        max_step_delta: max_step,
        bass_overlap_ratio_db,
        vocal_overlap_ratio_db,
        mid_dip_db,
        tail_seam_jump_db,
        warnings,
    }
}

fn match_to_target_lufs(pcm: &[f32], target_lufs: f64) -> Vec<f32> {
    let (lufs, tp) = measure_stereo_lufs_and_true_peak(pcm, TARGET_SR);
    let mut gain = 10.0f64.powf((target_lufs - lufs) / 20.0);
    if tp > 1e-6 && tp * gain > 0.94 {
        gain = (0.94 / tp).min(gain);
    }
    pcm.iter().map(|&s| (s as f64 * gain) as f32).collect()
}

fn write_wav(path: &Path, stereo: &[f32], sr: u32) {
    let data_bytes = (stereo.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&sr.to_le_bytes());
    buf.extend_from_slice(&(sr * 4).to_le_bytes());
    buf.extend_from_slice(&4u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in stereo {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, &buf).expect("write wav");
}

fn render_rt_snippet(
    from: &DecodedTrack,
    to: &DecodedTrack,
    plan: &TransitionPlan,
    pre_sec: f64,
    post_sec: f64,
) -> (Vec<f32>, usize, usize) {
    let sr = TARGET_SR;
    let pre_frames = (pre_sec * sr as f64).round() as usize;
    let ov_frames = (plan.duration_sec * sr as f64).round() as usize;
    let post_frames = (post_sec * sr as f64).round() as usize;

    let from_f_total = from.stereo_48k.len() / 2;
    let to_f_total = to.stereo_48k.len() / 2;
    let out_start_f = ((plan.out_start_source_sec * sr as f64).round() as usize).min(from_f_total);
    let pre_start_f = out_start_f.saturating_sub(pre_frames);
    let actual_pre = out_start_f - pre_start_f;
    let from_end_f = (out_start_f + ov_frames + sr as usize * 3).min(from_f_total);
    let in_start_f = ((plan.in_start_source_sec * sr as f64).round() as usize).min(to_f_total);
    let in_end_f = (in_start_f + ((ov_frames as f64 * 1.35) as usize) + post_frames + sr as usize * 2)
        .min(to_f_total);

    let need_frames = actual_pre + ov_frames + post_frames;
    let (mut prod_a, cons_a) = create_pcm_ring(need_frames + sr as usize * 2, 2);
    let (mut prod_b, cons_b) = create_pcm_ring(need_frames + sr as usize * 2, 2);
    let (mut cmd_prod, cmd_cons) = create_mixer_command_ring();
    let clock = AudioClock::new(sr);
    clock.deck(DeckId::A).set_state(EngineState::Playing);
    clock.deck(DeckId::B).set_state(EngineState::Ready);
    clock.set_active_deck(DeckId::A);

    let _ = prod_a.push_slice(&from.stereo_48k[pre_start_f * 2..from_end_f * 2]);
    let _ = prod_b.push_slice(&to.stereo_48k[in_start_f * 2..in_end_f * 2]);

    let mut harness = OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());
    let _ = cmd_prod.try_push(MixerCommand::SetDeckNormalization {
        deck: DeckId::A,
        gain_linear: plan.outgoing_gain_linear as f32,
    });
    let _ = cmd_prod.try_push(MixerCommand::SetDeckNormalization {
        deck: DeckId::B,
        gain_linear: plan.incoming_gain_linear as f32,
    });
    let _ = cmd_prod.try_push(MixerCommand::ScheduleRecipeTransition {
        from: DeckId::A,
        to: DeckId::B,
        start_output_frame: actual_pre as u64,
        duration_frames: (ov_frames as u64).max(1),
        from_gen: clock.deck(DeckId::A).generation(),
        to_gen: clock.deck(DeckId::B).generation(),
        fx_style: plan.recipe.fx_style,
        volume_profile: plan.recipe.gain_profile,
        eq_mode: plan.recipe.eq_mode,
        filter_mode: plan.recipe.filter_mode,
        loop_mode: plan.recipe.loop_mode,
        loop_duration_beats: plan.recipe.loop_duration_beats,
        vocal_pocket_db: plan.recipe.vocal_pocket_db,
        echo_tail_wet: plan.recipe.echo_tail_wet,
        reverb_wash_wet: plan.recipe.reverb_wash_wet,
        from_bpm: plan.from_bpm,
        target_tempo_ratio: plan.target_tempo_ratio,
    });

    let mut out = Vec::with_capacity(need_frames * 2);
    let mut chunk = Vec::new();
    let batch = 512usize;
    let total_batches = (need_frames + batch - 1) / batch;
    for _ in 0..total_batches {
        harness.render_stereo_frames(batch, &mut chunk);
        out.extend_from_slice(&chunk);
    }
    out.truncate(need_frames * 2);
    (out, actual_pre, ov_frames)
}

fn generate_gain_timeline_artifacts(qa_dir: &Path, loud_lufs: f64, quiet_lufs: f64) {
    // Compare Old Cold-Cache (0.562 -> instant snap to unclamped +12/-18) vs V2 Cold-Cache (0.53 -> +/-3.5dB gentle slew) & Warm-Cache (locked exact gain from t=0)
    let mut csv = String::from("t_sec,old_cold_loud_gain,new_v2_cold_loud_gain,new_v2_warm_loud_gain,old_cold_quiet_gain,new_v2_cold_quiet_gain\n");
    let (_, canon_loud, _) = flowly_core::transition_planner::compute_canonical_normalization_gain(
        loud_lufs, Some(1.05), -14.0, 1.0,
    );
    let (_, canon_quiet, _) = flowly_core::transition_planner::compute_canonical_normalization_gain(
        quiet_lufs, Some(0.85), -14.0, 1.0,
    );
    let old_loud = 10.0f64.powf((-14.0 - loud_lufs).clamp(-18.0, 12.0) / 20.0);
    let old_quiet = 10.0f64.powf((-14.0 - quiet_lufs).clamp(-18.0, 12.0) / 20.0);
    let bounded_cold_loud = canon_loud.clamp(0.53 * 0.668, 0.53 * 1.496);
    let bounded_cold_quiet = canon_quiet.clamp(0.53 * 0.668, 0.53 * 1.496);

    let mut cur_new_loud = 0.53f64;
    let mut cur_new_quiet = 0.53f64;
    let dt = 0.05f64;
    let alpha = 1.0 - (-dt / 0.55).exp();
    let mut pts_old = Vec::new();
    let mut pts_new = Vec::new();
    let mut pts_warm = Vec::new();

    for step in 0..=160 {
        let t = step as f64 * dt; // 0..8s
        let analysis_done = t >= 1.5;
        let o_loud = if analysis_done { old_loud } else { 0.562 };
        let o_quiet = if analysis_done { old_quiet } else { 0.562 };
        if analysis_done {
            cur_new_loud += (bounded_cold_loud - cur_new_loud) * alpha;
            cur_new_quiet += (bounded_cold_quiet - cur_new_quiet) * alpha;
        }
        csv.push_str(&format!(
            "{t:.2},{o_loud:.4},{cur_new_loud:.4},{canon_loud:.4},{o_quiet:.4},{cur_new_quiet:.4}\n"
        ));
        let x = 60.0 + (t / 8.0) * 680.0;
        let to_y = |g: f64| 280.0 - (g.clamp(0.15, 2.15) - 0.15) / 2.0 * 220.0;
        pts_old.push(format!("{x:.1},{:.1}", to_y(o_quiet)));
        pts_new.push(format!("{x:.1},{:.1}", to_y(cur_new_quiet)));
        pts_warm.push(format!("{x:.1},{:.1}", to_y(canon_quiet)));
    }
    let _ = std::fs::write(qa_dir.join("gain_timeline_ab.csv"), csv);

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="340" viewBox="0 0 800 340">
<rect width="800" height="340" fill="#0f1117"/>
<text x="60" y="32" fill="#e5e7eb" font-family="Segoe UI,sans-serif" font-size="16" font-weight="600">Loudness Gain Over Time (Cold vs Warm Cache, Quiet Track {quiet_lufs:.1} LUFS -> -14 LUFS)</text>
<line x1="60" y1="60" x2="60" y2="280" stroke="#374151" stroke-width="1"/>
<line x1="60" y1="280" x2="740" y2="280" stroke="#374151" stroke-width="1"/>
<line x1="187.5" y1="60" x2="187.5" y2="280" stroke="#4b5563" stroke-dasharray="4 4"/>
<text x="192" y="75" fill="#9ca3af" font-family="Segoe UI,sans-serif" font-size="11">Analysis finishes @ 1.5s</text>
<polyline fill="none" stroke="#ef4444" stroke-width="2.5" points="{}"/>
<polyline fill="none" stroke="#22c55e" stroke-width="2.5" points="{}"/>
<polyline fill="none" stroke="#3b82f6" stroke-width="2" stroke-dasharray="6 3" points="{}"/>
<text x="60" y="315" fill="#ef4444" font-family="Segoe UI,sans-serif" font-size="12">Red: Old Cold-Cache (instant snap jump)</text>
<text x="320" y="315" fill="#22c55e" font-family="Segoe UI,sans-serif" font-size="12">Green: V2 Cold-Cache (bounded slew)</text>
<text x="575" y="315" fill="#3b82f6" font-family="Segoe UI,sans-serif" font-size="12">Blue: V2 Warm/r128 (locked t=0)</text>
</svg>"##,
        pts_old.join(" "),
        pts_new.join(" "),
        pts_warm.join(" ")
    );
    let _ = std::fs::write(qa_dir.join("gain_timeline_cold_cache_ab.svg"), svg);
}

fn main() {
    let qa_dir = PathBuf::from(r"C:\Projects\flowly-transition-qa");
    let _ = std::fs::create_dir_all(&qa_dir);

    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| r"C:\Users\Квики\AppData\Roaming".into());
    let cache_dir = PathBuf::from(&appdata).join("com.flowly.music").join("track_cache");
    let lab_cache = std::env::temp_dir().join("flowly_transition_sound_lab_analysis_v5");
    let _ = std::fs::create_dir_all(&lab_cache);

    let mut files: Vec<PathBuf> = std::fs::read_dir(&cache_dir)
        .expect("read track_cache")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            (ext.eq_ignore_ascii_case("m4a") || ext.eq_ignore_ascii_case("mp3"))
                && p.metadata().map(|m| m.len() > 3_500_000).unwrap_or(false)
        })
        .collect();
    files.sort();
    // Deduplicate identical file sizes (same underlying track cached under different keys)
    let mut seen_lens = HashMap::new();
    let mut unique_files = Vec::new();
    for p in files {
        let len = p.metadata().map(|m| m.len()).unwrap_or(0);
        if seen_lens.insert(len, true).is_none() {
            unique_files.push(p);
        }
    }

    println!("Found {} unique real cached tracks in {:?}", unique_files.len(), cache_dir);
    let engine = AudioAnalyzerEngine::new(&lab_cache);
    let mut tracks: Vec<DecodedTrack> = Vec::new();
    for (idx, p) in unique_files.iter().take(14).enumerate() {
        let fname = p.file_name().unwrap().to_string_lossy().to_string();
        let short = fname
            .rsplit('_')
            .next()
            .unwrap_or(&fname)
            .chars()
            .take(10)
            .collect::<String>();
        let tid = format!("lab_{idx}_{short}");
        let Ok((pcm, dur)) = decode_file_to_48k_stereo(p) else {
            eprintln!("Skip undecodable {fname}");
            continue;
        };
        if dur < 60.0 {
            continue;
        }
        let analysis = if let Some(cached) = engine.get_cached(&tid) {
            cached
        } else {
            let sess = engine.begin_session(tid.clone(), TARGET_SR, 2, dur);
            for chunk in pcm.chunks(8192 * 2) {
                sess.push_interleaved_f32(chunk);
            }
            match sess.finish() {
                Some(a) => a,
                None => continue,
            }
        };
        let (lufs, tp) = measure_stereo_lufs_and_true_peak(&pcm, TARGET_SR);
        println!(
            "[{idx:02}] {short} | dur={dur:5.1}s | BPM={:>5} conf={:.2} | key={:>3} | LUFS={lufs:5.1} TP={:.2} | E={:.2} | Vout={:.2} Vin={:.2}",
            analysis.bpm.map(|b| format!("{b:.1}")).unwrap_or_else(|| "?".into()),
            analysis.bpm_confidence,
            analysis.camelot_key.as_deref().unwrap_or("?"),
            20.0 * tp.max(1e-6).log10(),
            analysis.average_energy,
            analysis.tail_vocal,
            analysis.head_vocal,
        );
        tracks.push(DecodedTrack {
            name: short,
            path: p.clone(),
            stereo_48k: pcm,
            duration_sec: dur,
            analysis,
            lufs,
            true_peak: tp,
        });
    }

    if tracks.len() < 4 {
        eprintln!("Need at least 4 decoded real tracks!");
        return;
    }

    let planner = TransitionPlannerEngine::new();
    let mut fx_counts: HashMap<String, usize> = HashMap::new();
    let mut all_audits: Vec<(TransitionAudit, TransitionAudit)> = Vec::new();
    let mut report = String::from("# Flowly Transition Sound Lab — Real-Track QA Report\n\n");

    // 1) Sweep consecutive real track pairs across the natural Intelligent Planner
    println!("\n=== Natural Intelligent Planner Sweep (Real Tracks) ===");
    for i in 0..(tracks.len() - 1) {
        let from = &tracks[i];
        let to = &tracks[i + 1];
        let from_pos = (from.duration_sec - 28.0).max(0.0);
        let plan = planner.plan(&TransitionPlanRequest {
            from_track_id: from.name.clone(),
            to_track_id: to.name.clone(),
            from_analysis: Some(from.analysis.clone()),
            to_analysis: Some(to.analysis.clone()),
            from_duration_sec: from.duration_sec,
            from_position_sec: from_pos,
            to_duration_sec: to.duration_sec,
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec: 8.0,
                target_lufs: -14.0,
                preserve_pitch_tempo_sync: false,
                max_tempo_shift_ratio: 0.08,
                timeline_mode: AutoMixTimelineMode::Intelligent,
            },
            manual_override: None,
            account_epoch: 1,
            queue_generation: (i + 1) as u64,
        });
        *fx_counts.entry(format!("{:?}", plan.recipe.fx_style)).or_default() += 1;

        let comp = render_composite_transition_stereo(&from.stereo_48k, &to.stereo_48k, TARGET_SR, &plan);
        let (rt_pcm, pre_f, ov_f) = render_rt_snippet(from, to, &plan, 3.0, 2.5);

        let from_dry_bass = rms_band_db(
            &from.stereo_48k,
            ((plan.out_start_source_sec * TARGET_SR as f64) as usize).saturating_sub(TARGET_SR as usize * 3),
            (plan.out_start_source_sec * TARGET_SR as f64) as usize,
            "bass",
        );
        let to_dry_bass = rms_band_db(
            &to.stereo_48k,
            (plan.in_start_source_sec * TARGET_SR as f64) as usize,
            ((plan.in_start_source_sec + 3.0) * TARGET_SR as f64) as usize,
            "bass",
        );
        let from_dry_vocal = rms_band_db(
            &from.stereo_48k,
            ((plan.out_start_source_sec * TARGET_SR as f64) as usize).saturating_sub(TARGET_SR as usize * 3),
            (plan.out_start_source_sec * TARGET_SR as f64) as usize,
            "vocal",
        );
        let to_dry_vocal = rms_band_db(
            &to.stereo_48k,
            (plan.in_start_source_sec * TARGET_SR as f64) as usize,
            ((plan.in_start_source_sec + 3.0) * TARGET_SR as f64) as usize,
            "vocal",
        );

        let aud_rt = audit_transition_pcm(
            &format!("RT {}->{}", from.name, to.name),
            &rt_pcm,
            pre_f,
            ov_f,
            from_dry_bass,
            to_dry_bass,
            from_dry_vocal,
            to_dry_vocal,
        );
        let aud_pre = audit_transition_pcm(
            &format!("Pre {}->{}", from.name, to.name),
            &comp.pcm_stereo,
            0,
            comp.report.overlap_frames,
            from_dry_bass,
            to_dry_bass,
            from_dry_vocal,
            to_dry_vocal,
        );

        println!(
            "Pair {i:02}: {} -> {} | recipe={} fx={:?} loop={:?} ({}b) sync={:.3} dur={:.1}s | RT LUFS={:.1} dip={:.1}dB bass={:+.1}dB voc={:+.1}dB | Pre LUFS={:.1} | warn={:?}",
            from.name,
            to.name,
            plan.recipe.recipe_name,
            plan.recipe.fx_style,
            plan.recipe.loop_mode,
            plan.recipe.loop_duration_beats,
            plan.target_tempo_ratio,
            plan.duration_sec,
            aud_rt.lufs,
            aud_rt.mid_dip_db,
            aud_rt.bass_overlap_ratio_db,
            aud_rt.vocal_overlap_ratio_db,
            aud_pre.lufs,
            aud_rt.warnings
        );
        all_audits.push((aud_rt, aud_pre));
    }

    println!("\nFX distribution: {fx_counts:?}");

    // 2) Forced DSP & Recipe Stress Sweep on full-energy real track sections + apples-to-apples RT vs Pre-render parity
    let from = &tracks[0];
    let to = &tracks[1];
    let sync_pair = tracks
        .windows(2)
        .find_map(|w| {
            let (b0, b1) = (w[0].analysis.bpm?, w[1].analysis.bpm?);
            let r = b0 / b1;
            if (r - 1.0).abs() > 0.025 && (r - 1.0).abs() < 0.085 {
                Some((&w[0], &w[1], r))
            } else {
                None
            }
        })
        .unwrap_or((from, to, 0.94));

    let styles = [
        ("01_smooth_fade", TransitionFxStyle::SmoothFade, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("02_bass_swap", TransitionFxStyle::BassSwap, TransitionVolumeProfile::Overlap, TransitionEqPlanMode::CenterBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("03_bass_cut", TransitionFxStyle::BassCut, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::EarlyBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("04_rise", TransitionFxStyle::Rise, TransitionVolumeProfile::Overlap, TransitionEqPlanMode::EarlyBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("05_muffle", TransitionFxStyle::Muffle, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("06_filter_cut", TransitionFxStyle::FilterCut, TransitionVolumeProfile::Fade, TransitionEqPlanMode::LateBassSwap, TransitionFilterMode::HighPass, TransitionLoopMode::None, 0.0, 0.0, 0.14, 1.0),
        ("07_echo_out", TransitionFxStyle::EchoTail, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::EarlyBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.28, 0.0, 1.0),
        ("08_reverb_wash", TransitionFxStyle::BassSwap, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::CenterBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, -2.5, 0.0, 0.22, 1.0),
        ("09_vinyl_brake", TransitionFxStyle::VinylBrake, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("10_tape_whoosh", TransitionFxStyle::TapeWhoosh, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("11_clean_whip", TransitionFxStyle::CleanWhip, TransitionVolumeProfile::Smooth, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0, 1.0),
        ("12_beat_loop_vocal_pocket", TransitionFxStyle::BassSwap, TransitionVolumeProfile::Overlap, TransitionEqPlanMode::EarlyBassSwap, TransitionFilterMode::None, TransitionLoopMode::BeatLoop2Bar, -3.5, 0.0, 0.0, 1.0),
    ];

    println!("\n=== All 12 DSP Recipes Full-Energy Mid-to-Mid Audit & Apples-to-Apples RT vs Pre Parity ===");
    report.push_str("## All 12 DSP Effects (Real Cached Audio, Mid-to-Mid Stress Window)\n\n| Case | RT-Ov LUFS | Pre LUFS | Delta LUFS | Dip dB | Bass Overlap dB | Voc Overlap dB | Seam Jump dB | Warnings |\n|---|---:|---:|---:|---:|---:|---:|---:|---|\n");

    let mut base_plan = planner.plan(&TransitionPlanRequest {
        from_track_id: from.name.clone(),
        to_track_id: to.name.clone(),
        from_analysis: Some(from.analysis.clone()),
        to_analysis: Some(to.analysis.clone()),
        from_duration_sec: from.duration_sec,
        from_position_sec: 32.0,
        to_duration_sec: to.duration_sec,
        settings: AutoMixSettingsInput {
            enabled: true,
            smart_automix_enabled: true,
            preferred_crossfade_sec: 7.5,
            target_lufs: -14.0,
            preserve_pitch_tempo_sync: false,
            max_tempo_shift_ratio: 0.08,
            timeline_mode: AutoMixTimelineMode::DjMix,
        },
        manual_override: None,
        account_epoch: 1,
        queue_generation: 100,
    });
    // Place cues in energetic chorus/verse body (35s -> 35s) for real bass + vocal + groove stress test
    base_plan.out_start_source_sec = 35.0;
    base_plan.out_end_source_sec = 42.5;
    base_plan.in_start_source_sec = 35.0;
    base_plan.duration_sec = 7.5;

    let from_dry_bass = rms_band_db(&from.stereo_48k, TARGET_SR as usize * 35, TARGET_SR as usize * 42, "bass");
    let to_dry_bass = rms_band_db(&to.stereo_48k, TARGET_SR as usize * 35, TARGET_SR as usize * 42, "bass");
    let from_dry_vocal = rms_band_db(&from.stereo_48k, TARGET_SR as usize * 35, TARGET_SR as usize * 42, "vocal");
    let to_dry_vocal = rms_band_db(&to.stereo_48k, TARGET_SR as usize * 35, TARGET_SR as usize * 42, "vocal");

    for (slug, fx, vp, eq, flt, lm, pocket, echo, rev, ratio) in styles {
        base_plan.recipe.recipe_name = slug.to_string();
        base_plan.recipe.fx_style = fx;
        base_plan.recipe.gain_profile = vp;
        base_plan.recipe.eq_mode = eq;
        base_plan.recipe.filter_mode = flt;
        base_plan.recipe.loop_mode = lm;
        base_plan.recipe.loop_duration_beats = if lm == TransitionLoopMode::None { 0 } else { 8 };
        base_plan.recipe.vocal_pocket_db = pocket;
        base_plan.recipe.echo_tail_wet = echo;
        base_plan.recipe.reverb_wash_wet = rev;
        base_plan.target_tempo_ratio = ratio;

        let comp = render_composite_transition_stereo(&from.stereo_48k, &to.stereo_48k, TARGET_SR, &base_plan);
        let (rt_pcm, pre_f, ov_f) = render_rt_snippet(from, to, &base_plan, 3.0, 2.5);
        let aud_rt = audit_transition_pcm(slug, &rt_pcm, pre_f, ov_f, from_dry_bass, to_dry_bass, from_dry_vocal, to_dry_vocal);
        // Apples-to-apples RT overlap+tail slice vs Pre-render overlap+tail buffer
        let rt_ov_end = (pre_f + comp.report.total_frames).min(rt_pcm.len() / 2);
        let (rt_ov_lufs, _) = measure_stereo_lufs_and_true_peak(&rt_pcm[pre_f * 2..rt_ov_end * 2], TARGET_SR);
        let aud_pre = audit_transition_pcm(slug, &comp.pcm_stereo, 0, comp.report.overlap_frames, from_dry_bass, to_dry_bass, from_dry_vocal, to_dry_vocal);

        let delta_lufs = (rt_ov_lufs - aud_pre.lufs).abs();
        let warn_str = if aud_rt.warnings.is_empty() { "OK".into() } else { aud_rt.warnings.join(", ") };
        println!(
            "{slug:<26} | RT_ov={:5.1} Pre={:5.1} (d={delta_lufs:4.2}) | dip={:5.1} bass={:+5.1} voc={:+5.1} seam={:+5.1} | {warn_str}",
            rt_ov_lufs, aud_pre.lufs, aud_rt.mid_dip_db, aud_rt.bass_overlap_ratio_db, aud_rt.vocal_overlap_ratio_db, aud_rt.tail_seam_jump_db
        );
        report.push_str(&format!(
            "| {slug} | {:.1} | {:.1} | {:.2} | {:.1} | {:+.1} | {:+.1} | {:+.1} | {} |\n",
            rt_ov_lufs, aud_pre.lufs, delta_lufs, aud_rt.mid_dip_db, aud_rt.bass_overlap_ratio_db, aud_rt.vocal_overlap_ratio_db, aud_rt.tail_seam_jump_db, warn_str
        ));

        let rt_matched = match_to_target_lufs(&rt_pcm, -14.0);
        let pre_matched = match_to_target_lufs(&comp.pcm_stereo, -14.0);
        write_wav(&qa_dir.join(format!("fx_{slug}_RT_matched14LUFS.wav")), &rt_matched, TARGET_SR);
        write_wav(&qa_dir.join(format!("fx_{slug}_PreRender_matched14LUFS.wav")), &pre_matched, TARGET_SR);
    }

    // Export explicit equal-loudness A (Before) vs B (After) listening pairs for every critical issue
    let export_ab = |name: &str, pcm_before: &[f32], pcm_after: &[f32]| {
        write_wav(
            &qa_dir.join(format!("AB_{name}_A_before_matched14LUFS.wav")),
            &match_to_target_lufs(pcm_before, -14.0),
            TARGET_SR,
        );
        write_wav(
            &qa_dir.join(format!("AB_{name}_B_after_matched14LUFS.wav")),
            &match_to_target_lufs(pcm_after, -14.0),
            TARGET_SR,
        );
    };

    // A/B 1: CleanWhip (Before silence gap -> After smooth cross)
    let legacy_whip = |out_pcm: &[f32], in_pcm: &[f32]| -> Vec<f32> {
        let pre = TARGET_SR as usize * 2;
        let ov = TARGET_SR as usize * 6;
        let post = TARGET_SR as usize * 2;
        let mut res = Vec::with_capacity((pre + ov + post) * 2);
        for f in 0..(pre + ov + post) {
            let l_idx = (TARGET_SR as usize * 33 + f) * 2;
            let r_idx = (TARGET_SR as usize * 33 + f.saturating_sub(pre)) * 2;
            let (og, ig) = if f < pre {
                (1.0, 0.0)
            } else if f < pre + ov {
                let u = (f - pre) as f64 / ov as f64;
                ((1.0 - u / 0.38).clamp(0.0, 1.0), ((u - 0.55) / 0.34).clamp(0.0, 1.0))
            } else {
                (0.0, 1.0)
            };
            res.push((out_pcm[l_idx] as f64 * og + in_pcm[r_idx] as f64 * ig) as f32);
            res.push((out_pcm[l_idx + 1] as f64 * og + in_pcm[r_idx + 1] as f64 * ig) as f32);
        }
        res
    };
    base_plan.recipe.fx_style = TransitionFxStyle::CleanWhip;
    base_plan.recipe.loop_mode = TransitionLoopMode::None;
    base_plan.recipe.echo_tail_wet = 0.0;
    base_plan.recipe.reverb_wash_wet = 0.0;
    base_plan.recipe.vocal_pocket_db = 0.0;
    base_plan.target_tempo_ratio = 1.0;
    let (whip_after, _, _) = render_rt_snippet(from, to, &base_plan, 2.0, 2.0);
    export_ab("01_clean_whip_silence_fix", &legacy_whip(&from.stereo_48k, &to.stereo_48k), &whip_after);

    // A/B 2: Cold-cache Loudness jump (Before: 0.562 -> instant +8dB/-8dB step at t=1.5s vs After: bounded smooth slew)
    let cold_loudness_ab = |after: bool| -> Vec<f32> {
        let len_f = TARGET_SR as usize * 6;
        let step_f = TARGET_SR as usize * 2;
        let start_f = TARGET_SR as usize * 35;
        let quiet_gain = 1.45f64;
        let bounded = 0.53 * 1.496;
        let mut cur = 0.53f64;
        let alpha = 1.0 / (TARGET_SR as f64 * 0.55);
        let mut out = Vec::with_capacity(len_f * 2);
        for f in 0..len_f {
            let g = if !after {
                if f < step_f { 0.562 } else { quiet_gain }
            } else {
                if f >= step_f {
                    cur += (bounded - cur) * alpha;
                }
                cur
            };
            out.push((from.stereo_48k[(start_f + f) * 2] as f64 * g) as f32);
            out.push((from.stereo_48k[(start_f + f) * 2 + 1] as f64 * g) as f32);
        }
        out
    };
    export_ab("02_cold_cache_loudness_no_snap", &cold_loudness_ab(false), &cold_loudness_ab(true));

    // A/B 4: FilterCut (Before -40dB Fade canyon -> After balanced FilterCut)
    let legacy_filter_cut = {
        let pre = TARGET_SR as usize * 2;
        let ov = (7.5 * TARGET_SR as f64) as usize;
        let post = TARGET_SR as usize * 2;
        let dt = 1.0 / TARGET_SR as f64;
        let mut lp = [0.0f64; 2];
        let mut out = Vec::with_capacity((pre + ov + post) * 2);
        for f in 0..(pre + ov + post) {
            let oi = (TARGET_SR as usize * 33 + f) * 2;
            let ii = (TARGET_SR as usize * 33 + f.saturating_sub(pre)) * 2;
            let (og, ig, fc) = if f < pre {
                (1.0, 0.0, 20000.0)
            } else if f < pre + ov {
                let u = (f - pre) as f64 / ov as f64;
                ((1.0 - u * 1.85).max(0.0), ((u - 0.45) / 0.55).max(0.0), 4500.0 * (280.0 / 4500.0f64).powf(u))
            } else {
                (0.0, 1.0, 20000.0)
            };
            let a = dt / (1.0 / (2.0 * PI * fc) + dt);
            for ch in 0..2 {
                lp[ch] += a * (from.stereo_48k[oi + ch] as f64 - lp[ch]);
                let sig = lp[ch] * og + to.stereo_48k[ii + ch] as f64 * ig;
                out.push(sig as f32);
            }
        }
        out
    };
    base_plan.recipe.fx_style = TransitionFxStyle::FilterCut;
    base_plan.recipe.gain_profile = TransitionVolumeProfile::Fade;
    base_plan.recipe.eq_mode = TransitionEqPlanMode::LateBassSwap;
    base_plan.recipe.filter_mode = TransitionFilterMode::HighPass;
    let (filter_cut_after, _, _) = render_rt_snippet(from, to, &base_plan, 2.0, 2.0);
    export_ab("04_filter_cut_canyon_fix", &legacy_filter_cut, &filter_cut_after);

    // A/B 5: BassSwap (Before mid-mix -16dB bass hole -> After equal-power bass crossover)
    let legacy_bass_swap = {
        let pre = TARGET_SR as usize * 2;
        let ov = (7.5 * TARGET_SR as f64) as usize;
        let post = TARGET_SR as usize * 2;
        let dt = 1.0 / TARGET_SR as f64;
        let a_b = dt / (1.0 / (2.0 * PI * 120.0) + dt);
        let mut lp_o = [0.0f64; 2];
        let mut lp_i = [0.0f64; 2];
        let mut out = Vec::with_capacity((pre + ov + post) * 2);
        for f in 0..(pre + ov + post) {
            let oi = (TARGET_SR as usize * 33 + f) * 2;
            let ii = (TARGET_SR as usize * 33 + f.saturating_sub(pre)) * 2;
            let u = if f < pre { 0.0 } else if f < pre + ov { (f - pre) as f64 / ov as f64 } else { 1.0 };
            let (vo, vi) = (
                if u < 0.72 { 1.0 } else { ((1.0 - u) / 0.28).max(0.0) },
                if u > 0.25 { 1.0 } else { (u / 0.25).min(1.0) },
            );
            let bo = 1.0 - (u * 2.2).min(1.0);
            let bi = ((u - 0.35) / 0.65).clamp(0.0, 1.0);
            for ch in 0..2 {
                let s_o = from.stereo_48k[oi + ch] as f64;
                let s_i = to.stereo_48k[ii + ch] as f64;
                lp_o[ch] += a_b * (s_o - lp_o[ch]);
                lp_i[ch] += a_b * (s_i - lp_i[ch]);
                let sig = ((s_o - lp_o[ch]) + lp_o[ch] * bo) * vo + ((s_i - lp_i[ch]) + lp_i[ch] * bi) * vi;
                out.push(sig as f32);
            }
        }
        out
    };
    base_plan.recipe.fx_style = TransitionFxStyle::BassSwap;
    base_plan.recipe.gain_profile = TransitionVolumeProfile::Overlap;
    base_plan.recipe.eq_mode = TransitionEqPlanMode::CenterBassSwap;
    base_plan.recipe.filter_mode = TransitionFilterMode::None;
    let (bass_swap_after, _, _) = render_rt_snippet(from, to, &base_plan, 2.0, 2.0);
    export_ab("05_bass_swap_no_hole", &legacy_bass_swap, &bass_swap_after);

    // A/B 6: VinylBrake (Before aliased 1.0x pitch vs After true Catmull-Rom deceleration)
    let legacy_vinyl_broken = {
        let pre = TARGET_SR as usize * 2;
        let ov = (7.5 * TARGET_SR as f64) as usize;
        let post = TARGET_SR as usize * 2;
        let mut phase = 1.0f64;
        let mut prev = [0.0f32; 2];
        let mut curr = [0.0f32; 2];
        let mut out = Vec::with_capacity((pre + ov + post) * 2);
        for f in 0..(pre + ov + post) {
            let oi = (TARGET_SR as usize * 33 + f) * 2;
            let ii = (TARGET_SR as usize * 33 + f.saturating_sub(pre)) * 2;
            let u = if f < pre { 0.0 } else if f < pre + ov { (f - pre) as f64 / ov as f64 } else { 1.0 };
            let bu = ((u - 0.50) / 0.50).clamp(0.0, 1.0);
            let rate = (1.0 - 0.58 * bu * bu).clamp(0.42, 1.0);
            let raw_l = from.stereo_48k[oi];
            let raw_r = from.stereo_48k[oi + 1];
            let (ol, or) = if f >= pre && rate < 0.999 {
                phase += rate;
                if phase >= 1.0 {
                    phase -= 1.0;
                    prev = curr;
                    curr = [raw_l, raw_r];
                }
                (prev[0] + (curr[0] - prev[0]) * phase as f32, prev[1] + (curr[1] - prev[1]) * phase as f32)
            } else {
                curr = [raw_l, raw_r];
                prev = curr;
                (raw_l, raw_r)
            };
            let og = (1.0 - ((u - 0.15).max(0.0) / 0.85).powf(1.2)).clamp(0.0, 1.0) as f32;
            let ig = ((u - 0.30) / 0.50).clamp(0.0, 1.0) as f32;
            out.push(ol * og + to.stereo_48k[ii] * ig);
            out.push(or * og + to.stereo_48k[ii + 1] * ig);
        }
        out
    };
    base_plan.recipe.fx_style = TransitionFxStyle::VinylBrake;
    base_plan.recipe.gain_profile = TransitionVolumeProfile::Smooth;
    base_plan.recipe.eq_mode = TransitionEqPlanMode::None;
    let (vinyl_after, _, _) = render_rt_snippet(from, to, &base_plan, 2.0, 2.0);
    export_ab("06_vinyl_brake_true_decel", &legacy_vinyl_broken, &vinyl_after);

    // 3) Dedicated BeatSync TempoRampBack real-track A/B test + Export
    let (s_from, s_to, s_ratio) = sync_pair;
    let mut sync_plan = planner.plan(&TransitionPlanRequest {
        from_track_id: s_from.name.clone(),
        to_track_id: s_to.name.clone(),
        from_analysis: Some(s_from.analysis.clone()),
        to_analysis: Some(s_to.analysis.clone()),
        from_duration_sec: s_from.duration_sec,
        from_position_sec: 32.0,
        to_duration_sec: s_to.duration_sec,
        settings: AutoMixSettingsInput {
            enabled: true,
            smart_automix_enabled: true,
            preferred_crossfade_sec: 7.5,
            target_lufs: -14.0,
            preserve_pitch_tempo_sync: false,
            max_tempo_shift_ratio: 0.09,
            timeline_mode: AutoMixTimelineMode::DjMix,
        },
        manual_override: None,
        account_epoch: 2,
        queue_generation: 200,
    });
    sync_plan.out_start_source_sec = 35.0;
    sync_plan.out_end_source_sec = 42.5;
    sync_plan.in_start_source_sec = 35.0;
    sync_plan.duration_sec = 7.5;
    sync_plan.target_tempo_ratio = s_ratio;
    let (rt_beatsync_fixed, _, _) = render_rt_snippet(s_from, s_to, &sync_plan, 3.0, 4.0);
    // Simulate legacy snapped BeatSync (held constant `s_ratio` across transition, then abrupt 1.0 snap after handoff)
    let legacy_snap_beatsync = {
        let sr = TARGET_SR;
        let pre_f = sr as usize * 3;
        let ov_f = (7.5 * sr as f64) as usize;
        let post_f = sr as usize * 4;
        let total = pre_f + ov_f + post_f;
        let mut out = Vec::with_capacity(total * 2);
        let s_out = 32.0 * sr as f64;
        let mut in_pos = 35.0 * sr as f64;
        for f in 0..total {
            let out_idx = (s_out as usize + f) * 2;
            let ol = s_from.stereo_48k[out_idx] as f64;
            let or = s_from.stereo_48k[out_idx + 1] as f64;
            let (og, ig) = if f < pre_f {
                (1.0, 0.0)
            } else if f < pre_f + ov_f {
                let u = (f - pre_f) as f64 / ov_f as f64;
                ((u * std::f64::consts::FRAC_PI_2).cos(), (u * std::f64::consts::FRAC_PI_2).sin())
            } else {
                (0.0, 1.0)
            };
            let i0 = (in_pos as usize).min(s_to.stereo_48k.len() / 2 - 2);
            let il = s_to.stereo_48k[i0 * 2] as f64;
            let ir = s_to.stereo_48k[i0 * 2 + 1] as f64;
            if f >= pre_f && f < pre_f + ov_f {
                in_pos += s_ratio; // Constant tempo shift during overlap, then abrupt 1.0 jump at t=1.0!
            } else if f >= pre_f + ov_f {
                in_pos += 1.0;
            }
            out.push((ol * og + il * ig) as f32);
            out.push((or * og + ir * ig) as f32);
        }
        out
    };
    export_ab("03_beatsync_tempo_rampback", &legacy_snap_beatsync, &rt_beatsync_fixed);

    // 4) Gain Timeline artifacts (Loudness Normalization V2)
    let loudest = tracks.iter().max_by(|a, b| a.lufs.partial_cmp(&b.lufs).unwrap()).unwrap();
    let quietest = tracks.iter().min_by(|a, b| a.lufs.partial_cmp(&b.lufs).unwrap()).unwrap();
    generate_gain_timeline_artifacts(&qa_dir, loudest.lufs, quietest.lufs);

    let _ = std::fs::write(qa_dir.join("QA_REPORT.md"), &report);
    println!("\nExported WAVs + QA_REPORT.md + gain timeline SVG/CSV to {:?}", qa_dir);
}
