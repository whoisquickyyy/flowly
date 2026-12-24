use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

pub const DEFAULT_WAVE_RECORDER_MAX_BYTES: usize = 10 * 1024 * 1024; // 10 MB

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct WaveRecordedEvent {
    pub seq: u64,
    pub ts_iso: String,
    pub kind: String,
    pub endpoint: Option<String>,
    pub http_status: Option<u16>,
    pub session_id: Option<String>,
    pub batch_id: Option<String>,
    pub generation: u64,
    pub track_id: Option<String>,
    pub artist: Option<String>,
    pub title: Option<String>,
    pub raw_count: Option<u32>,
    pub accepted_count: Option<u32>,
    pub excluded_queue_count: Option<u32>,
    pub excluded_history_count: Option<u32>,
    pub remaining_queue: Option<u32>,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct WaveRecorderSummary {
    pub enabled: bool,
    pub event_count: u32,
    pub approx_bytes: u64,
    pub max_bytes: u64,
    pub dropped_events_count: u64,
    pub unique_tracks_count: u32,
    pub unique_artists_count: u32,
    pub batches_count: u32,
    pub plays_ok: u32,
    pub plays_fail: u32,
    pub feedback_ok: u32,
    pub feedback_fail: u32,
}

#[derive(Debug)]
struct RecorderState {
    enabled: bool,
    max_bytes: usize,
    next_seq: u64,
    approx_bytes: usize,
    dropped_events_count: u64,
    started_at_iso: Option<String>,
    events: VecDeque<(WaveRecordedEvent, usize)>,
}

impl Default for RecorderState {
    fn default() -> Self {
        Self {
            enabled: false, // Disabled by default per spec
            max_bytes: DEFAULT_WAVE_RECORDER_MAX_BYTES,
            next_seq: 1,
            approx_bytes: 0,
            dropped_events_count: 0,
            started_at_iso: None,
            events: VecDeque::new(),
        }
    }
}

pub struct WaveSessionRecorder {
    inner: Mutex<RecorderState>,
}

impl Default for WaveSessionRecorder {
    fn default() -> Self {
        Self::new(DEFAULT_WAVE_RECORDER_MAX_BYTES)
    }
}

impl WaveSessionRecorder {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(RecorderState {
                max_bytes: max_bytes.max(4096),
                ..Default::default()
            }),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.inner.lock().map(|g| g.enabled).unwrap_or(false)
    }

    pub fn start(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.enabled = true;
            if g.started_at_iso.is_none() {
                g.started_at_iso = Some(iso8601_utc_now());
            }
        }
    }

    pub fn stop(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.enabled = false;
        }
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.events.clear();
            g.approx_bytes = 0;
            g.dropped_events_count = 0;
            g.next_seq = 1;
            g.started_at_iso = if g.enabled {
                Some(iso8601_utc_now())
            } else {
                None
            };
        }
    }

    pub fn record(&self, mut event: WaveRecordedEvent) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        if !g.enabled {
            return;
        }
        event.seq = g.next_seq;
        g.next_seq = g.next_seq.saturating_add(1);
        if event.ts_iso.is_empty() {
            event.ts_iso = iso8601_utc_now();
        }
        event.details = scrub_secrets(&event.details);
        if let Some(ref mut sid) = event.session_id {
            *sid = scrub_secrets(sid);
        }

        let est_size = serde_json::to_string(&event).map(|s| s.len() + 2).unwrap_or(256);
        while g.approx_bytes.saturating_add(est_size) > g.max_bytes && !g.events.is_empty() {
            if let Some((_, popped_bytes)) = g.events.pop_front() {
                g.approx_bytes = g.approx_bytes.saturating_sub(popped_bytes);
                g.dropped_events_count = g.dropped_events_count.saturating_add(1);
            }
        }
        if est_size <= g.max_bytes {
            g.approx_bytes = g.approx_bytes.saturating_add(est_size);
            g.events.push_back((event, est_size));
        } else {
            g.dropped_events_count = g.dropped_events_count.saturating_add(1);
        }
    }

    pub fn summary(&self) -> WaveRecorderSummary {
        let Ok(g) = self.inner.lock() else {
            return WaveRecorderSummary {
                enabled: false,
                event_count: 0,
                approx_bytes: 0,
                max_bytes: DEFAULT_WAVE_RECORDER_MAX_BYTES as u64,
                dropped_events_count: 0,
                unique_tracks_count: 0,
                unique_artists_count: 0,
                batches_count: 0,
                plays_ok: 0,
                plays_fail: 0,
                feedback_ok: 0,
                feedback_fail: 0,
            };
        };
        Self::compute_summary(&g)
    }

    fn compute_summary(g: &RecorderState) -> WaveRecorderSummary {
        let mut tracks: HashSet<&str> = HashSet::new();
        let mut artists: HashSet<&str> = HashSet::new();
        let mut batches: u32 = 0;
        let mut plays_ok: u32 = 0;
        let mut plays_fail: u32 = 0;
        let mut feedback_ok: u32 = 0;
        let mut feedback_fail: u32 = 0;

        for (ev, _) in &g.events {
            if let Some(ref tid) = ev.track_id {
                if !tid.is_empty() {
                    tracks.insert(tid.as_str());
                }
            }
            if let Some(ref art) = ev.artist {
                if !art.is_empty() {
                    artists.insert(art.as_str());
                }
            }
            if ev.kind == "rotor_batch" {
                batches = batches.saturating_add(1);
            }
            match ev.endpoint.as_deref() {
                Some("/plays") => {
                    if ev.http_status.is_some_and(|s| (200..300).contains(&s)) {
                        plays_ok = plays_ok.saturating_add(1);
                    } else {
                        plays_fail = plays_fail.saturating_add(1);
                    }
                }
                Some("/feedback") => {
                    if ev.http_status.is_some_and(|s| (200..300).contains(&s)) {
                        feedback_ok = feedback_ok.saturating_add(1);
                    } else {
                        feedback_fail = feedback_fail.saturating_add(1);
                    }
                }
                _ => {}
            }
        }

        WaveRecorderSummary {
            enabled: g.enabled,
            event_count: g.events.len() as u32,
            approx_bytes: g.approx_bytes as u64,
            max_bytes: g.max_bytes as u64,
            dropped_events_count: g.dropped_events_count,
            unique_tracks_count: tracks.len() as u32,
            unique_artists_count: artists.len() as u32,
            batches_count: batches,
            plays_ok,
            plays_fail,
            feedback_ok,
            feedback_fail,
        }
    }

    pub fn export_json(&self) -> String {
        let Ok(g) = self.inner.lock() else {
            return "{}".to_string();
        };
        let summary = Self::compute_summary(&g);
        let events: Vec<&WaveRecordedEvent> = g.events.iter().map(|(e, _)| e).collect();
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": "flowly.wave_session_recorder.v1",
            "startedAt": g.started_at_iso,
            "exportedAt": iso8601_utc_now(),
            "summary": summary,
            "events": events,
        }))
        .unwrap_or_else(|_| "{}".to_string())
    }

    pub fn export_txt(&self) -> String {
        let Ok(g) = self.inner.lock() else {
            return String::new();
        };
        let summary = Self::compute_summary(&g);
        let mut out = String::with_capacity(4096);
        out.push_str("=== Flowly Wave Session Recorder ===\n");
        out.push_str(&format!(
            "Recording: {} | Started: {} | Exported: {}\n",
            summary.enabled,
            g.started_at_iso.as_deref().unwrap_or("-"),
            iso8601_utc_now()
        ));
        out.push_str(&format!(
            "Events: {} (dropped: {}) | Size: {} / {} bytes\n",
            summary.event_count, summary.dropped_events_count, summary.approx_bytes, summary.max_bytes
        ));
        out.push_str(&format!(
            "Tracks: {} unique | Artists: {} unique | Batches: {}\n",
            summary.unique_tracks_count, summary.unique_artists_count, summary.batches_count
        ));
        out.push_str(&format!(
            "/plays OK/Fail: {}/{} | /feedback OK/Fail: {}/{}\n",
            summary.plays_ok, summary.plays_fail, summary.feedback_ok, summary.feedback_fail
        ));
        out.push_str("------------------------------------\n");
        for (ev, _) in &g.events {
            let status = ev
                .http_status
                .map(|s| format!(" HTTP={s}"))
                .unwrap_or_default();
            let ep = ev
                .endpoint
                .as_deref()
                .map(|e| format!(" ep={e}"))
                .unwrap_or_default();
            let sid = ev
                .session_id
                .as_deref()
                .map(|s| format!(" sid={}", &s[..s.len().min(8)]))
                .unwrap_or_default();
            let bid = ev
                .batch_id
                .as_deref()
                .map(|b| format!(" bid={}", &b[..b.len().min(8)]))
                .unwrap_or_default();
            let track = ev
                .track_id
                .as_deref()
                .map(|t| format!(" track={t}"))
                .unwrap_or_default();
            let counts = match (ev.raw_count, ev.accepted_count) {
                (Some(r), Some(a)) => format!(
                    " raw={r} acc={a} exQ={} exH={}",
                    ev.excluded_queue_count.unwrap_or(0),
                    ev.excluded_history_count.unwrap_or(0)
                ),
                _ => String::new(),
            };
            let rem = ev
                .remaining_queue
                .map(|q| format!(" remQ={q}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "#{} [{}] {} gen={}{}{}{}{}{}{}{} | {}\n",
                ev.seq, ev.ts_iso, ev.kind, ev.generation, ep, status, sid, bid, track, counts, rem, ev.details
            ));
        }
        out
    }
}

pub fn scrub_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for prefix in ["OAuth ", "Bearer ", "token=", "Authorization:"] {
        if let Some(idx) = out.find(prefix) {
            let start = idx + prefix.len();
            let end = out[start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '&' || c == ';')
                .map(|e| start + e)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "[REDACTED]");
            }
        }
    }
    out
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProxyConfig, SourceKind, Track};
    use crate::providers::yandex::{RotorBatchDiagnostics, RotorFetchOutcome, YandexMusicProvider};
    use std::collections::HashSet;

    fn make_track(id: &str, artist: &str) -> Track {
        Track {
            id: id.to_string(),
            title: format!("Title {id}"),
            artist: artist.to_string(),
            album: "Album".to_string(),
            artwork: String::new(),
            duration: 180,
            source: SourceKind::Yandex,
            genre: None,
            release_year: None,
            playback_url: None,
            external_url: String::new(),
            audio_quality: None,
            rating: None,
            accent_color: "#000000".to_string(),
            background_video_url: None,
            is_available: true,
        }
    }

    #[test]
    fn wave_recorder_disabled_by_default_caps_at_limit_and_scrubs_secrets() {
        let rec = WaveSessionRecorder::new(4096);
        assert!(!rec.is_recording());
        rec.record(WaveRecordedEvent {
            seq: 0,
            ts_iso: String::new(),
            kind: "ignored".into(),
            endpoint: None,
            http_status: None,
            session_id: None,
            batch_id: None,
            generation: 1,
            track_id: Some("ym:1".into()),
            artist: Some("A".into()),
            title: Some("T".into()),
            raw_count: None,
            accepted_count: None,
            excluded_queue_count: None,
            excluded_history_count: None,
            remaining_queue: None,
            details: "should not record".into(),
        });
        assert_eq!(rec.summary().event_count, 0);

        rec.start();
        assert!(rec.is_recording());
        for i in 0..80 {
            rec.record(WaveRecordedEvent {
                seq: 0,
                ts_iso: String::new(),
                kind: "rotor_batch".into(),
                endpoint: Some("/plays".into()),
                http_status: Some(200),
                session_id: Some("sess-123".into()),
                batch_id: Some("batch-456".into()),
                generation: 1,
                track_id: Some(format!("ym:{i}")),
                artist: Some(format!("Artist {i}")),
                title: Some(format!("Track {i}")),
                raw_count: Some(5),
                accepted_count: Some(5),
                excluded_queue_count: Some(0),
                excluded_history_count: Some(0),
                remaining_queue: Some(5),
                details: "Authorization OAuth secret_tok_999 Bearer abc123".into(),
            });
        }
        let s = rec.summary();
        assert!(s.approx_bytes <= 4096);
        assert!(s.dropped_events_count > 0);
        let json = rec.export_json();
        assert!(!json.contains("secret_tok_999"));
        assert!(!json.contains("abc123"));
        assert!(json.contains("[REDACTED]"));
        let txt = rec.export_txt();
        assert!(txt.contains("Flowly Wave Session Recorder"));
        rec.clear();
        assert_eq!(rec.summary().event_count, 0);
    }

    #[test]
    fn wave_200_transitions_and_recovery_regression() {
        let mut ym = YandexMusicProvider::new(ProxyConfig::direct(), Some("tok".into()), Some("u1".into()));
        let rec = WaveSessionRecorder::default();
        rec.start();

        ym.reset_rotor();
        let g1 = ym.wave_generation();
        let mut queue: VecDeque<Track> = VecDeque::new();
        let mut played_ids: Vec<String> = Vec::new();
        let mut batch_num: usize = 0;

        // Helper to commit a simulated Rotor batch cleanly through YandexMusicProvider::commit_rotor_fetch
        fn push_simulated_batch(
            ym: &mut YandexMusicProvider,
            queue: &mut VecDeque<Track>,
            batch_num: &mut usize,
            g1: u64,
            raw_ids: Vec<usize>,
            soft_relaxed: bool,
        ) -> u32 {
            *batch_num += 1;
            let raw_tracks: Vec<Track> = raw_ids
                .iter()
                .map(|id| make_track(&format!("ym:{id}"), &format!("Artist {}", id % 70)))
                .collect();
            let mut accepted = Vec::new();
            let mut ex_q = 0u32;
            let mut ex_h = 0u32;
            let q_set: HashSet<String> = queue.iter().map(|t| t.id.clone()).collect();
            let h_set: HashSet<String> = ym.export_wave_history().into_iter().collect();
            for t in &raw_tracks {
                let raw_id = t.id.trim_start_matches("ym:");
                if q_set.contains(&t.id) {
                    ex_q += 1;
                } else if !soft_relaxed && (h_set.contains(&t.id) || h_set.contains(raw_id)) {
                    ex_h += 1;
                } else {
                    accepted.push(t.clone());
                }
            }
            let outcome = RotorFetchOutcome {
                session_id: Some("sess-200".into()),
                batch_id: format!("batch-{}", *batch_num),
                new_prev: accepted.last().map(|t| t.id.clone()),
                deferred_consumed: 0,
                new_settings: None,
                raw_tracks: raw_tracks.clone(),
                tracks: accepted.clone(),
                diagnostics: RotorBatchDiagnostics {
                    session_mode: "initial".into(),
                    used_seeds: vec!["user:onyourwave".into()],
                    raw_count: raw_tracks.len() as u32,
                    accepted_count: accepted.len() as u32,
                    excluded_queue_count: ex_q,
                    excluded_history_count: ex_h,
                    filtered_disliked_count: 0,
                    soft_history_relaxed: soft_relaxed,
                    deferred_sent_count: 0,
                    radio_started_sent: *batch_num == 1,
                },
                snapshot_wave_gen: g1,
                snapshot_auth_epoch: ym.auth_epoch(),
            };
            let committed = ym.commit_rotor_fetch(outcome).unwrap();
            for t in committed.tracks {
                queue.push_back(t);
            }
            committed.diagnostics.accepted_count
        }

        // Initial batch
        assert!(push_simulated_batch(&mut ym, &mut queue, &mut batch_num, g1, vec![1, 2, 3, 4, 5], false) == 5);
        let mut next_synthetic_id = 6usize;

        for step in 1..=205 {
            // Simulate all-filtered batch recovery at step 40
            if step == 40 {
                // Batch returns IDs already in recent history -> accepted == 0
                let recent_start = next_synthetic_id.saturating_sub(10);
                let already_hist: Vec<usize> = (recent_start..recent_start + 5).collect();
                let acc1 = push_simulated_batch(&mut ym, &mut queue, &mut batch_num, g1, already_hist, false);
                assert_eq!(acc1, 0, "Expected all-filtered batch at step 40");
                // Stage 2 recovery: retry with relaxed history or fresh tracks without stopping Wave
                let acc2 = push_simulated_batch(&mut ym, &mut queue, &mut batch_num, g1, vec![next_synthetic_id, next_synthetic_id + 1], true);
                next_synthetic_id += 2;
                assert!(acc2 > 0, "Expected recovery batch to replenish queue");
            }

            // Simulate empty batch at step 80 followed by valid batch
            if step == 80 {
                let acc_empty = push_simulated_batch(&mut ym, &mut queue, &mut batch_num, g1, vec![], false);
                assert_eq!(acc_empty, 0);
                let acc_recover = push_simulated_batch(
                    &mut ym,
                    &mut queue,
                    &mut batch_num,
                    g1,
                    (next_synthetic_id..next_synthetic_id + 5).collect(),
                    false,
                );
                next_synthetic_id += 5;
                assert_eq!(acc_recover, 5);
            }

            // Refill when queue <= 3
            if queue.len() <= 3 {
                let ids: Vec<usize> = (next_synthetic_id..next_synthetic_id + 5).collect();
                next_synthetic_id += 5;
                let acc = push_simulated_batch(&mut ym, &mut queue, &mut batch_num, g1, ids, false);
                assert!(acc > 0);
            }

            let track = queue.pop_front().expect("Queue must never starve across 200+ transitions");
            played_ids.push(track.id.clone());

            // Verify ISO-8601 UTC clientNow on /plays request
            let (_client, url, _tok, _dev, body) = ym
                .prepare_play_report_request_full(
                    &track.id,
                    125.0,
                    Some(180.0),
                    None,
                    step % 7 != 0,
                    "radio",
                    "onyourwave",
                    true,
                )
                .unwrap();
            assert!(url.contains("clientNow="));
            let client_now = url.split("clientNow=").nth(1).unwrap();
            assert_eq!(client_now.len(), 24);
            assert!(client_now.ends_with('Z'));
            assert_eq!(body["plays"][0]["radioSessionId"], "sess-200");

            // Mid-queue dislike (step 55) & last-track dislike (step 120): single dislike, no duplicate skip
            if step == 55 || step == 120 {
                assert!(ym.queue_rotor_feedback("dislike", Some(&track.id), Some(14.2)));
            } else if step % 7 == 0 {
                assert!(ym.queue_rotor_feedback("skip", Some(&track.id), Some(18.0)));
            } else {
                assert!(ym.queue_rotor_feedback("trackFinished", Some(&track.id), Some(180.0)));
            }

            rec.record(WaveRecordedEvent {
                seq: 0,
                ts_iso: String::new(),
                kind: "track_played".into(),
                endpoint: Some("/plays".into()),
                http_status: Some(200),
                session_id: Some("sess-200".into()),
                batch_id: Some(format!("batch-{batch_num}")),
                generation: g1,
                track_id: Some(track.id),
                artist: Some(track.artist),
                title: Some(track.title),
                raw_count: None,
                accepted_count: None,
                excluded_queue_count: None,
                excluded_history_count: None,
                remaining_queue: Some(queue.len() as u32),
                details: format!("transition #{step}"),
            });
        }

        // Verify 20, 30, 50, 100, 200 boundaries crossed cleanly
        assert!(played_ids.len() >= 200);
        let unique: HashSet<&String> = played_ids.iter().collect();
        assert_eq!(unique.len(), played_ids.len(), "No unintended track repeats");
        assert!(ym.wave_diagnostics_snapshot().2 > 0);
        // Stale generation check: resetting wave increments generation and invalidates old work
        ym.reset_rotor();
        let g2 = ym.wave_generation();
        assert!(g2 > g1);
    }
}
