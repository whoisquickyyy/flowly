use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::models::Track;
use crate::player::RotorDiagnostics;

const MAX_RECORDER_BYTES: usize = 10 * 1024 * 1024; // 10 MB

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveRawBatchTrack {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub raw_position: usize,
    pub accepted_by_flowly: bool,
    pub in_recent_history: bool,
    pub was_previously_skipped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveRawBatchRecord {
    pub timestamp_ms: u64,
    pub session_number: u64,
    pub batch_number: u64,
    pub fetch_duration_ms: u64,
    pub batch_boundary_gap_ms: Option<u64>,
    pub raw_count: usize,
    pub accepted_count: usize,
    pub tracks: Vec<WaveRawBatchTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveRecordedTrack {
    pub timestamp_ms: u64,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub session_number: u64,
    pub batch_number: u64,
    pub raw_batch_position: Option<usize>,
    pub queue_position: Option<usize>,
    pub listened_sec: f64,
    pub switch_reason: String,
    pub feedback_result: String,
    pub in_recent_history: bool,
    pub was_previously_skipped: bool,
    pub is_cross_session_repeat: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopArtistStat {
    pub artist: String,
    pub count: usize,
    pub share_pct: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveSessionSummary {
    pub recording_enabled: bool,
    pub total_played: usize,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub top_artists: Vec<TopArtistStat>,
    pub repeated_tracks_count: usize,
    pub cross_session_repeats_count: usize,
    pub previously_skipped_reappeared_count: usize,
    pub feedback_accepted: u64,
    pub feedback_failed: u64,
    pub batch_refresh_count: u64,
    pub avg_batch_fetch_ms: u64,
    pub max_batch_fetch_ms: u64,
    pub batch_boundary_pauses_count: usize,
    pub max_batch_boundary_pause_ms: u64,
    pub raw_rotor_tracks_total: usize,
    pub raw_rotor_unique_tracks: usize,
    pub raw_rotor_unique_artists: usize,
    pub raw_top_artists: Vec<TopArtistStat>,
    pub filtered_out_count: usize,
    pub storage_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueMutationEvent {
    pub timestamp_ms: u64,
    pub operation: String,
    pub reason: String,
    pub queue_revision_before: u64,
    pub queue_revision_after: u64,
    pub queue_generation: u64,
    pub current_queue_entry_id: Option<String>,
    pub affected_queue_entry_ids: Vec<String>,
    pub queue_length_before: usize,
    pub queue_length_after: usize,
    pub remaining_tracks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveRefillEvent {
    pub refill_requested_at_ms: u64,
    pub refill_started_at_ms: u64,
    pub refill_completed_at_ms: u64,
    pub trigger_reason: String,
    pub remaining_before: usize,
    pub remaining_after: usize,
    pub raw_count: usize,
    pub accepted_count: usize,
    pub enqueued_count: usize,
    pub rejection_reasons: Vec<String>,
    pub retry_count: u8,
    pub session_recovery_reason: Option<String>,
    pub final_outcome: String,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecorderData {
    recording_enabled: bool,
    session_counter: u64,
    batch_counter: u64,
    raw_batches: Vec<WaveRawBatchRecord>,
    events: Vec<WaveRecordedTrack>,
    #[serde(default)]
    queue_mutations: Vec<QueueMutationEvent>,
    #[serde(default)]
    refill_events: Vec<WaveRefillEvent>,
    #[serde(default)]
    track_origin: HashMap<String, (u64, usize, bool, bool)>,
    #[serde(default)]
    session_start_history: HashSet<String>,
}

pub struct WaveRecorder {
    file_path: PathBuf,
    data: RecorderData,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn primary_artist_key(artist: &str) -> String {
    artist
        .split(&[',', '&'][..])
        .next()
        .unwrap_or(artist)
        .trim()
        .to_lowercase()
}

fn compute_top_artists<'a, I>(artists: I, total: usize) -> (usize, Vec<TopArtistStat>)
where
    I: Iterator<Item = (&'a str, String)>,
{
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for (display, key) in artists {
        if key.is_empty() {
            continue;
        }
        let entry = counts
            .entry(key)
            .or_insert_with(|| (display.trim().to_string(), 0));
        entry.1 += 1;
    }
    let unique = counts.len();
    let mut sorted: Vec<(String, usize)> = counts.into_values().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let top = sorted
        .into_iter()
        .take(10)
        .map(|(artist, count)| TopArtistStat {
            artist,
            count,
            share_pct: if total == 0 {
                0.0
            } else {
                ((count as f32) * 1000.0 / (total as f32)).round() / 10.0
            },
        })
        .collect();
    (unique, top)
}

impl WaveRecorder {
    pub fn load(app_data_dir: &Path) -> Self {
        let file_path = app_data_dir.join("wave_session_recorder.json");
        let data = std::fs::read(&file_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<RecorderData>(&bytes).ok())
            .unwrap_or_default();
        Self { file_path, data }
    }

    pub fn is_recording(&self) -> bool {
        self.data.recording_enabled
    }

    pub fn set_recording(&mut self, enabled: bool) {
        self.data.recording_enabled = enabled;
        self.save();
    }

    pub fn clear(&mut self) {
        let keep_enabled = self.data.recording_enabled;
        self.data = RecorderData {
            recording_enabled: keep_enabled,
            ..Default::default()
        };
        self.save();
    }

    pub fn record_queue_mutation(&mut self, ev: QueueMutationEvent) {
        if !self.data.recording_enabled {
            return;
        }
        self.data.queue_mutations.push(ev);
        if self.data.queue_mutations.len() > 600 {
            let drop_n = self.data.queue_mutations.len() - 500;
            self.data.queue_mutations.drain(0..drop_n);
        }
        self.save();
    }

    pub fn record_refill_event(&mut self, ev: WaveRefillEvent) {
        if !self.data.recording_enabled {
            return;
        }
        self.data.refill_events.push(ev);
        if self.data.refill_events.len() > 300 {
            let drop_n = self.data.refill_events.len() - 250;
            self.data.refill_events.drain(0..drop_n);
        }
        self.save();
    }

    pub fn record_raw_batch(
        &mut self,
        is_new_session: bool,
        raw_tracks: &[Track],
        accepted_ids: &HashSet<String>,
        recent_history: &HashSet<String>,
        skipped_ids: &HashSet<String>,
        fetch_duration_ms: u64,
        batch_boundary_gap_ms: Option<u64>,
    ) {
        if !self.data.recording_enabled {
            return;
        }
        if is_new_session || self.data.session_counter == 0 {
            self.data.session_counter += 1;
            self.data.session_start_history = recent_history.clone();
        }
        self.data.batch_counter += 1;
        let session_number = self.data.session_counter;
        let batch_number = self.data.batch_counter;

        let mut items = Vec::with_capacity(raw_tracks.len());
        let mut accepted_count = 0usize;
        for (idx, t) in raw_tracks.iter().enumerate() {
            let raw_id = t.id.trim_start_matches("ym:").to_string();
            let accepted = accepted_ids.contains(&t.id);
            if accepted {
                accepted_count += 1;
            }
            let in_hist = recent_history.contains(&raw_id);
            let prev_skip = skipped_ids.contains(&raw_id);
            // Привязываем trackOrigin только к принятому экземпляру, а не к отклонённому в раннем батче
            if accepted {
                self.data
                    .track_origin
                    .entry(raw_id.clone())
                    .or_insert((batch_number, idx + 1, in_hist, prev_skip));
            }
            items.push(WaveRawBatchTrack {
                track_id: raw_id,
                title: t.title.clone(),
                artist: t.artist.clone(),
                raw_position: idx + 1,
                accepted_by_flowly: accepted,
                in_recent_history: in_hist,
                was_previously_skipped: prev_skip,
            });
        }

        self.data.raw_batches.push(WaveRawBatchRecord {
            timestamp_ms: now_ms(),
            session_number,
            batch_number,
            fetch_duration_ms,
            batch_boundary_gap_ms,
            raw_count: raw_tracks.len(),
            accepted_count,
            tracks: items,
        });
        self.save();
    }

    pub fn record_track_event(
        &mut self,
        track: &Track,
        queue_position: Option<usize>,
        listened_sec: f64,
        switch_reason: &str,
        feedback_result: &str,
        in_recent_history: bool,
        was_previously_skipped: bool,
        is_cross_session_repeat: bool,
    ) {
        if !self.data.recording_enabled {
            return;
        }
        let raw_id = track.id.trim_start_matches("ym:").to_string();
        let origin = self.data.track_origin.get(&raw_id).copied();
        let batch_number = origin.map(|o| o.0).unwrap_or(self.data.batch_counter);
        let raw_pos = origin.map(|o| o.1);
        let orig_hist = origin.map(|o| o.2).unwrap_or(false);
        let orig_skip = origin.map(|o| o.3).unwrap_or(false);
        let cross_repeat = is_cross_session_repeat || self.data.session_start_history.contains(&raw_id);

        self.data.events.push(WaveRecordedTrack {
            timestamp_ms: now_ms(),
            track_id: raw_id,
            title: track.title.clone(),
            artist: track.artist.clone(),
            session_number: self.data.session_counter.max(1),
            batch_number,
            raw_batch_position: raw_pos,
            queue_position,
            listened_sec: (listened_sec.max(0.0) * 10.0).round() / 10.0,
            switch_reason: switch_reason.to_string(),
            feedback_result: feedback_result.to_string(),
            in_recent_history: in_recent_history || orig_hist,
            was_previously_skipped: was_previously_skipped || orig_skip,
            is_cross_session_repeat: cross_repeat,
        });
        self.save();
    }

    pub fn summary(&self, diag: &RotorDiagnostics) -> WaveSessionSummary {
        let total_played = self.data.events.len();
        let mut seen_tracks = HashSet::new();
        let mut repeated_tracks_count = 0usize;
        let mut cross_session_repeats_count = 0usize;
        let mut previously_skipped_reappeared_count = 0usize;
        for ev in &self.data.events {
            if !seen_tracks.insert(ev.track_id.as_str()) {
                repeated_tracks_count += 1;
            }
            if ev.is_cross_session_repeat {
                cross_session_repeats_count += 1;
            }
            if ev.was_previously_skipped {
                previously_skipped_reappeared_count += 1;
            }
        }
        let (unique_artists, top_artists) = compute_top_artists(
            self.data
                .events
                .iter()
                .map(|e| (e.artist.as_str(), primary_artist_key(&e.artist))),
            total_played,
        );

        let mut raw_total = 0usize;
        let mut raw_unique = HashSet::new();
        let mut raw_artists_iter = Vec::new();
        let mut filtered_out_count = 0usize;
        let mut fetch_sum = 0u64;
        let mut max_fetch = 0u64;
        let mut boundary_pauses = 0usize;
        let mut max_boundary_pause = 0u64;

        for b in &self.data.raw_batches {
            fetch_sum += b.fetch_duration_ms;
            max_fetch = max_fetch.max(b.fetch_duration_ms);
            if let Some(gap) = b.batch_boundary_gap_ms {
                if gap > 0 {
                    boundary_pauses += 1;
                    max_boundary_pause = max_boundary_pause.max(gap);
                }
            }
            for t in &b.tracks {
                raw_total += 1;
                raw_unique.insert(t.track_id.as_str());
                raw_artists_iter.push((t.artist.as_str(), primary_artist_key(&t.artist)));
                if !t.accepted_by_flowly {
                    filtered_out_count += 1;
                }
            }
        }
        let avg_fetch = if self.data.raw_batches.is_empty() {
            0
        } else {
            fetch_sum / (self.data.raw_batches.len() as u64)
        };
        let (raw_unique_artists, raw_top_artists) =
            compute_top_artists(raw_artists_iter.into_iter(), raw_total);

        let storage_bytes = std::fs::metadata(&self.file_path)
            .map(|m| m.len() as usize)
            .unwrap_or(0);

        WaveSessionSummary {
            recording_enabled: self.data.recording_enabled,
            total_played,
            unique_tracks: seen_tracks.len(),
            unique_artists,
            top_artists,
            repeated_tracks_count,
            cross_session_repeats_count,
            previously_skipped_reappeared_count,
            feedback_accepted: diag.feedback_accepted,
            feedback_failed: diag.feedback_failed,
            batch_refresh_count: self.data.raw_batches.len() as u64,
            avg_batch_fetch_ms: avg_fetch,
            max_batch_fetch_ms: max_fetch,
            batch_boundary_pauses_count: boundary_pauses,
            max_batch_boundary_pause_ms: max_boundary_pause,
            raw_rotor_tracks_total: raw_total,
            raw_rotor_unique_tracks: raw_unique.len(),
            raw_rotor_unique_artists: raw_unique_artists,
            raw_top_artists,
            filtered_out_count,
            storage_bytes,
        }
    }

    pub fn export_json(&self, diag: &RotorDiagnostics) -> Result<String, String> {
        let payload = serde_json::json!({
            "summary": self.summary(diag),
            "rotorDiagnostics": diag,
            "rawBatches": self.data.raw_batches,
            "playedEvents": self.data.events,
            "queueMutations": self.data.queue_mutations,
            "refillEvents": self.data.refill_events,
        });
        serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())
    }

    pub fn export_txt(&self, diag: &RotorDiagnostics) -> String {
        let s = self.summary(diag);
        let mut out = String::with_capacity(4096);
        out.push_str("=== FLOWLY WAVE DIAGNOSTIC REPORT ===\n");
        out.push_str(&format!("Recording enabled: {}\n", s.recording_enabled));
        out.push_str(&format!(
            "Played tracks: {} | Unique tracks: {} | Unique artists: {}\n",
            s.total_played, s.unique_tracks, s.unique_artists
        ));
        out.push_str(&format!(
            "Repeats: {} | Cross-session repeats: {} | Previously skipped reappeared: {}\n",
            s.repeated_tracks_count,
            s.cross_session_repeats_count,
            s.previously_skipped_reappeared_count
        ));
        out.push_str(&format!(
            "Feedback: accepted={}, failed={}, deferred_pending={}\n",
            s.feedback_accepted, s.feedback_failed, diag.deferred_feedback_count
        ));
        out.push_str(&format!(
            "Batches: count={} | avg_fetch={}ms | max_fetch={}ms | boundary_pauses={} (max={}ms)\n\n",
            s.batch_refresh_count,
            s.avg_batch_fetch_ms,
            s.max_batch_fetch_ms,
            s.batch_boundary_pauses_count,
            s.max_batch_boundary_pause_ms
        ));

        out.push_str("--- RAW YANDEX ROTOR VS ACTUAL PLAYBACK ---\n");
        out.push_str(&format!(
            "Raw Rotor tracks: {} (unique: {}, artists: {}) | Filtered out by Flowly: {}\n",
            s.raw_rotor_tracks_total,
            s.raw_rotor_unique_tracks,
            s.raw_rotor_unique_artists,
            s.filtered_out_count
        ));
        out.push_str("Top-10 Artists (Actual Played):\n");
        for (i, a) in s.top_artists.iter().enumerate() {
            out.push_str(&format!("  {}. {} — {} ({:.1}%)\n", i + 1, a.artist, a.count, a.share_pct));
        }
        out.push_str("Top-10 Artists (Raw Rotor Batches):\n");
        for (i, a) in s.raw_top_artists.iter().enumerate() {
            out.push_str(&format!("  {}. {} — {} ({:.1}%)\n", i + 1, a.artist, a.count, a.share_pct));
        }
        out.push('\n');

        if !diag.queue_windows.is_empty() {
            out.push_str("--- ROLLING WINDOWS (QUEUE) ---\n");
            for w in &diag.queue_windows {
                out.push_str(&format!(
                    "Window {}: tracks={}, uniqueTracks={}, uniqueArtists={}, topArtist='{}' ({}, {:.1}%), crossRepeats={}, consecArtists={}, prevSkipped={}\n",
                    w.window_size, w.track_count, w.unique_tracks, w.unique_artists,
                    w.top_artist_name, w.top_artist_count, w.top_artist_concentration * 100.0,
                    w.cross_session_repeats, w.consecutive_artist_repeats, w.previously_skipped_count
                ));
            }
            out.push('\n');
        }

        out.push_str("--- RAW BATCH LOG ---\n");
        for b in &self.data.raw_batches {
            out.push_str(&format!(
                "[ts={}] Session #{} Batch #{} | fetch={}ms | boundary_gap={}ms | raw={} -> accepted={}\n",
                b.timestamp_ms,
                b.session_number,
                b.batch_number,
                b.fetch_duration_ms,
                b.batch_boundary_gap_ms.unwrap_or(0),
                b.raw_count,
                b.accepted_count
            ));
        }
        out.push('\n');

        out.push_str("--- PLAYED TRACK LOG ---\n");
        for ev in &self.data.events {
            out.push_str(&format!(
                "[ts={}] S{} B{} | rawPos={:?} queuePos={:?} | {} - {} (id={}) | played={:.1}s | reason={} | fb={} | inHist={} | crossRepeat={} | prevSkip={}\n",
                ev.timestamp_ms,
                ev.session_number,
                ev.batch_number,
                ev.raw_batch_position,
                ev.queue_position,
                ev.artist,
                ev.title,
                ev.track_id,
                ev.listened_sec,
                ev.switch_reason,
                ev.feedback_result,
                ev.in_recent_history,
                ev.is_cross_session_repeat,
                ev.was_previously_skipped
            ));
        }
        out
    }

    fn save(&mut self) {
        if let Ok(mut bytes) = serde_json::to_vec(&self.data) {
            while bytes.len() > MAX_RECORDER_BYTES
                && (!self.data.events.is_empty() || !self.data.raw_batches.is_empty())
            {
                if self.data.events.len() > 1 {
                    let drop_n = (self.data.events.len() / 5).max(1);
                    self.data.events.drain(0..drop_n);
                }
                if self.data.raw_batches.len() > 1 {
                    let drop_b = (self.data.raw_batches.len() / 5).max(1);
                    self.data.raw_batches.drain(0..drop_b);
                }
                bytes = match serde_json::to_vec(&self.data) {
                    Ok(b) => b,
                    Err(_) => return,
                };
            }
            if let Some(parent) = self.file_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&self.file_path, bytes);
        }
    }
}
