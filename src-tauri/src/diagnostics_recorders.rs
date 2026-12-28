use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const MAX_DIAGNOSTICS_TOTAL_BYTES: u64 = 30 * 1024 * 1024; // 30 MB combined cap
const MAX_SESSIONS_PER_TYPE: usize = 10;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsConfig {
    pub automix_enabled: bool,
    pub queue_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoMixEvent {
    pub timestamp_ms: u64,
    pub event_kind: String, // plan | replan | analysis_request | preload_done | preload_cancel | transition_executed | transition_cancelled
    #[serde(default)]
    pub transition_id: Option<u64>,
    #[serde(default)]
    pub from_track_id: Option<String>,
    #[serde(default)]
    pub from_title: Option<String>,
    #[serde(default)]
    pub from_artist: Option<String>,
    #[serde(default)]
    pub to_track_id: Option<String>,
    #[serde(default)]
    pub to_title: Option<String>,
    #[serde(default)]
    pub to_artist: Option<String>,
    #[serde(default)]
    pub from_bpm: Option<f64>,
    #[serde(default)]
    pub to_bpm: Option<f64>,
    #[serde(default)]
    pub from_camelot: Option<String>,
    #[serde(default)]
    pub to_camelot: Option<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub readiness_a: Option<String>,
    #[serde(default)]
    pub readiness_b: Option<String>,
    #[serde(default)]
    pub requested_planner: Option<String>,
    #[serde(default)]
    pub planned_strategy: Option<String>,
    #[serde(default)]
    pub executed_strategy: Option<String>,
    #[serde(default)]
    pub planned_dsp_preset: Option<String>,
    #[serde(default)]
    pub actual_dsp_preset: Option<String>,
    #[serde(default)]
    pub in_start_sec: Option<f64>,
    #[serde(default)]
    pub out_start_sec: Option<f64>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default)]
    pub stretch_ratio: Option<f64>,
    #[serde(default)]
    pub planned_start_sec: Option<f64>,
    #[serde(default)]
    pub actual_start_sec: Option<f64>,
    #[serde(default)]
    pub timing_error_ms: Option<i64>,
    #[serde(default)]
    pub fallback_reason: Option<String>,
    #[serde(default)]
    pub cancel_reason: Option<String>,
    #[serde(default)]
    pub replan_reason: Option<String>,
    #[serde(default)]
    pub analysis_requests: Option<u64>,
    #[serde(default)]
    pub cache_hits: Option<u64>,
    #[serde(default)]
    pub cache_misses: Option<u64>,
    #[serde(default)]
    pub dedup_hits: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoMixSessionSummary {
    pub enabled: bool,
    pub session_id: String,
    pub started_at_ms: u64,
    pub total_events: usize,
    pub completed_transitions: u64,
    pub cancelled_transitions: u64,
    pub replan_count: u64,
    pub planner_calls: u64,
    pub dedup_hits: u64,
    pub analysis_requests: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub preload_done_count: u64,
    pub preload_cancel_count: u64,
    pub avg_timing_error_ms: Option<f64>,
    pub max_timing_error_ms: Option<i64>,
    pub strategy_counts: HashMap<String, usize>,
    pub dsp_preset_counts: HashMap<String, usize>,
    pub fallback_counts: HashMap<String, usize>,
    pub storage_bytes: u64,
    pub session_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AutoMixSessionFile {
    schema_version: u32,
    session_id: String,
    started_at_ms: u64,
    updated_at_ms: u64,
    summary: AutoMixSessionSummary,
    events: Vec<AutoMixEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEvent {
    pub timestamp_ms: u64,
    pub event_kind: String, // session_start | mode_change | smart_mix_decision | pagination_append | queue_rebuild | track_played
    pub collection_id: String,
    pub collection_size: usize,
    pub loaded_count: usize,
    pub order_mode: String,
    pub seed: Option<u64>,
    pub queue_revision: u64,
    pub queue_generation: u64,
    pub selected_track_id: Option<String>,
    pub selected_title: Option<String>,
    pub selected_artist: Option<String>,
    pub selection_reason: Option<String>,
    pub analyzed_pool_size: Option<usize>,
    pub unexplored_pool_size: Option<usize>,
    pub compatibility_score: Option<f64>,
    pub history_penalty: Option<f64>,
    pub near_tie_count: Option<usize>,
    pub near_tie_selected: Option<bool>,
    pub music_index_coverage_pct: Option<f32>,
    pub unexplored_ratio_pct: Option<f32>,
    pub is_repeat: bool,
    pub is_unexplored: bool,
    pub compatibility_bucket: String, // analyzed_compatible | analyzed_incompatible | unknown
    #[serde(default)]
    pub current_track_id: Option<String>,
    #[serde(default)]
    pub planned_next_track_id: Option<String>,
    #[serde(default)]
    pub actual_next_track_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuePlayedEntry {
    pub timestamp_ms: u64,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub order_mode: String,
    pub queue_revision: u64,
    pub is_repeat: bool,
    pub is_unexplored: bool,
    pub compatibility_bucket: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSessionSummary {
    pub enabled: bool,
    pub session_id: String,
    pub started_at_ms: u64,
    pub collection_id: String,
    pub collection_size: usize,
    pub loaded_count: usize,
    pub total_played: usize,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub repeats_count: usize,
    pub queue_rebuilds_count: u64,
    pub pagination_appends_count: u64,
    pub mode_changes_count: u64,
    pub music_index_coverage_pct: f32,
    pub unexplored_played_count: usize,
    pub unexplored_ratio_pct: f32,
    pub analyzed_compatible_count: usize,
    pub analyzed_incompatible_count: usize,
    pub unknown_compat_count: usize,
    pub analyzed_compatibility_pct: f32,
    pub session_overlap_with_previous_pct: f32,
    pub avg_history_penalty: f64,
    pub near_tie_selections_count: usize,
    pub storage_bytes: u64,
    pub session_file: String,
    #[serde(default)]
    pub analysis_requested_count: u64,
    #[serde(default)]
    pub analysis_pending_count: usize,
    #[serde(default)]
    pub analysis_completed_count: u64,
    #[serde(default)]
    pub analysis_failed_count: u64,
    #[serde(default)]
    pub analysis_cache_hits: u64,
    #[serde(default)]
    pub analysis_last_failure_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueSessionFile {
    schema_version: u32,
    session_id: String,
    started_at_ms: u64,
    updated_at_ms: u64,
    summary: QueueSessionSummary,
    events: Vec<QueueEvent>,
    played_sequence: Vec<QueuePlayedEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsOverview {
    pub automix: AutoMixSessionSummary,
    pub queue: QueueSessionSummary,
    pub logs_dir: String,
    pub total_storage_bytes: u64,
}

pub struct DiagnosticsRecorders {
    base_dir: PathBuf,
    automix_dir: PathBuf,
    queue_dir: PathBuf,
    config_path: PathBuf,
    config: DiagnosticsConfig,
    automix_session_id: String,
    automix_started_ms: u64,
    automix_file: PathBuf,
    automix_events: Vec<AutoMixEvent>,
    recorded_completed_transition_keys: HashSet<(String, String, u64)>,
    automix_dirty: bool,
    queue_session_id: String,
    queue_started_ms: u64,
    queue_file: PathBuf,
    queue_events: Vec<QueueEvent>,
    queue_played: Vec<QueuePlayedEntry>,
    prev_session_top50: HashSet<String>,
    queue_dirty: bool,
    analysis_snapshot: Option<(u64, usize, u64, u64, u64, Option<String>)>,
}

impl DiagnosticsRecorders {
    pub fn load(app_data_dir: &Path) -> Self {
        let base_dir = app_data_dir.join("diagnostics");
        let automix_dir = base_dir.join("automix");
        let queue_dir = base_dir.join("queue");
        let config_path = base_dir.join("config.json");
        let _ = std::fs::create_dir_all(&automix_dir);
        let _ = std::fs::create_dir_all(&queue_dir);

        let config = std::fs::read(&config_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<DiagnosticsConfig>(&b).ok())
            .unwrap_or(DiagnosticsConfig {
                automix_enabled: true,
                queue_enabled: true,
            });

        let ts = now_ms();
        let automix_session_id = format!("automix_{ts}");
        let automix_file = automix_dir.join(format!("session_{ts}.json"));
        let queue_session_id = format!("queue_{ts}");
        let queue_file = queue_dir.join(format!("session_{ts}.json"));
        let prev_session_top50 = load_latest_queue_top50(&queue_dir);

        Self {
            base_dir,
            automix_dir,
            queue_dir,
            config_path,
            config,
            automix_session_id,
            automix_started_ms: ts,
            automix_file,
            automix_events: Vec::new(),
            recorded_completed_transition_keys: HashSet::new(),
            automix_dirty: false,
            queue_session_id,
            queue_started_ms: ts,
            queue_file,
            queue_events: Vec::new(),
            queue_played: Vec::new(),
            prev_session_top50,
            queue_dirty: false,
            analysis_snapshot: None,
        }
    }

    pub fn update_analysis_snapshot(&mut self, stats: &crate::analysis_v2::MusicIndexStats) {
        self.analysis_snapshot = Some((
            stats.diagnostics.requested_count,
            stats.diagnostics.pending_cache_count + stats.diagnostics.queue_depth,
            stats.diagnostics.analyzed_tracks_count,
            stats.diagnostics.failed_count,
            stats.diagnostics.cache_hits,
            stats.diagnostics.last_failure_reason.clone(),
        ));
    }

    pub fn logs_dir(&self) -> &Path {
        &self.base_dir
    }

    pub fn set_enabled(&mut self, automix_enabled: Option<bool>, queue_enabled: Option<bool>) {
        if let Some(v) = automix_enabled {
            self.config.automix_enabled = v;
        }
        if let Some(v) = queue_enabled {
            self.config.queue_enabled = v;
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&self.config) {
            let _ = std::fs::write(&self.config_path, bytes);
        }
    }

    pub fn record_automix_event(&mut self, ev: AutoMixEvent) {
        if !self.config.automix_enabled {
            return;
        }
        if matches!(
            ev.event_kind.as_str(),
            "transition_executed" | "transition_completed"
        ) {
            if let Some(tid) = ev.transition_id.filter(|&id| id > 0) {
                let key = (
                    ev.from_track_id.clone().unwrap_or_default(),
                    ev.to_track_id.clone().unwrap_or_default(),
                    tid,
                );
                if !self.recorded_completed_transition_keys.insert(key) {
                    return;
                }
            }
        }
        self.automix_events.push(ev);
        if self.automix_events.len() > 2000 {
            let drop_n = self.automix_events.len() - 2000;
            self.automix_events.drain(0..drop_n);
        }
        self.automix_dirty = true;
    }

    pub fn record_queue_event(&mut self, ev: QueueEvent) {
        if !self.config.queue_enabled {
            return;
        }
        if ev.event_kind == "track_played" {
            if let Some(ref tid) = ev.selected_track_id {
                self.queue_played.push(QueuePlayedEntry {
                    timestamp_ms: ev.timestamp_ms,
                    track_id: tid.clone(),
                    title: ev.selected_title.clone().unwrap_or_default(),
                    artist: ev.selected_artist.clone().unwrap_or_default(),
                    order_mode: ev.order_mode.clone(),
                    queue_revision: ev.queue_revision,
                    is_repeat: ev.is_repeat,
                    is_unexplored: ev.is_unexplored,
                    compatibility_bucket: ev.compatibility_bucket.clone(),
                });
                if self.queue_played.len() > 2500 {
                    let drop_n = self.queue_played.len() - 2500;
                    self.queue_played.drain(0..drop_n);
                }
            }
        }
        self.queue_events.push(ev);
        if self.queue_events.len() > 3000 {
            let drop_n = self.queue_events.len() - 3000;
            self.queue_events.drain(0..drop_n);
        }
        self.queue_dirty = true;
    }

    pub fn start_new_queue_session(&mut self) {
        if self.queue_dirty {
            self.flush_dirty();
        }
        self.prev_session_top50 = self
            .queue_played
            .iter()
            .take(50)
            .map(|e| e.track_id.clone())
            .collect();
        let ts = now_ms();
        self.queue_session_id = format!("queue_{ts}");
        self.queue_started_ms = ts;
        self.queue_file = self.queue_dir.join(format!("session_{ts}.json"));
        self.queue_events.clear();
        self.queue_played.clear();
        self.queue_dirty = false;
    }

    pub fn automix_summary(&self) -> AutoMixSessionSummary {
        let mut completed = 0u64;
        let mut cancelled = 0u64;
        let mut replans = 0u64;
        let mut planner_calls = 0u64;
        let mut dedup_hits = 0u64;
        let mut analysis_reqs = 0u64;
        let mut cache_hits = 0u64;
        let mut cache_misses = 0u64;
        let mut preload_done = 0u64;
        let mut preload_cancel = 0u64;
        let mut err_sum = 0i64;
        let mut err_count = 0i64;
        let mut max_err: Option<i64> = None;
        let mut strategy_counts: HashMap<String, usize> = HashMap::new();
        let mut dsp_preset_counts: HashMap<String, usize> = HashMap::new();
        let mut fallback_counts: HashMap<String, usize> = HashMap::new();

        for ev in &self.automix_events {
            match ev.event_kind.as_str() {
                "plan" => planner_calls += 1,
                "replan" => {
                    planner_calls += 1;
                    replans += 1;
                }
                "analysis_request" => analysis_reqs += 1,
                "preload_done" => preload_done += 1,
                "preload_cancel" => preload_cancel += 1,
                "transition_executed" | "transition_completed" => completed += 1,
                "transition_cancelled" => cancelled += 1,
                _ => {}
            }
            if let Some(d) = ev.dedup_hits {
                dedup_hits = dedup_hits.max(d);
            }
            if let Some(ar) = ev.analysis_requests {
                analysis_reqs = analysis_reqs.max(ar);
            }
            if let Some(ch) = ev.cache_hits {
                cache_hits = cache_hits.max(ch);
            }
            if let Some(cm) = ev.cache_misses {
                cache_misses = cache_misses.max(cm);
            }
            if let Some(err) = ev.timing_error_ms {
                err_sum += err.abs();
                err_count += 1;
                max_err = Some(max_err.map_or(err.abs(), |m| m.max(err.abs())));
            }
            if matches!(
                ev.event_kind.as_str(),
                "transition_executed" | "transition_completed"
            ) {
                if let Some(ref s) = ev.executed_strategy {
                    *strategy_counts.entry(s.clone()).or_insert(0) += 1;
                }
                if let Some(ref p) = ev.actual_dsp_preset {
                    *dsp_preset_counts.entry(p.clone()).or_insert(0) += 1;
                }
            }
            if let Some(ref fb) = ev.fallback_reason {
                if !fb.trim().is_empty() {
                    *fallback_counts.entry(fb.clone()).or_insert(0) += 1;
                }
            }
        }

        AutoMixSessionSummary {
            enabled: self.config.automix_enabled,
            session_id: self.automix_session_id.clone(),
            started_at_ms: self.automix_started_ms,
            total_events: self.automix_events.len(),
            completed_transitions: completed,
            cancelled_transitions: cancelled,
            replan_count: replans,
            planner_calls,
            dedup_hits,
            analysis_requests: analysis_reqs,
            cache_hits,
            cache_misses,
            preload_done_count: preload_done,
            preload_cancel_count: preload_cancel,
            avg_timing_error_ms: if err_count > 0 {
                Some((err_sum as f64 / err_count as f64 * 10.0).round() / 10.0)
            } else {
                None
            },
            max_timing_error_ms: max_err,
            strategy_counts,
            dsp_preset_counts,
            fallback_counts,
            storage_bytes: dir_size_bytes(&self.automix_dir),
            session_file: self.automix_file.to_string_lossy().to_string(),
        }
    }

    pub fn queue_summary(&self) -> QueueSessionSummary {
        let mut collection_id = String::new();
        let mut collection_size = 0usize;
        let mut loaded_count = 0usize;
        let mut rebuilds = 0u64;
        let mut appends = 0u64;
        let mut mode_changes = 0u64;
        let mut cov_pct = 0.0f32;
        let mut pen_sum = 0.0f64;
        let mut pen_cnt = 0usize;
        let mut near_ties = 0usize;

        for ev in &self.queue_events {
            if !ev.collection_id.is_empty() {
                collection_id = ev.collection_id.clone();
            }
            collection_size = collection_size.max(ev.collection_size);
            loaded_count = loaded_count.max(ev.loaded_count);
            if let Some(c) = ev.music_index_coverage_pct {
                cov_pct = c;
            }
            match ev.event_kind.as_str() {
                "queue_rebuild" => rebuilds += 1,
                "pagination_append" => appends += 1,
                "mode_change" => mode_changes += 1,
                _ => {}
            }
            if let Some(p) = ev.history_penalty {
                pen_sum += p;
                pen_cnt += 1;
            }
            if ev.near_tie_selected == Some(true) {
                near_ties += 1;
            }
        }

        let mut uniq_tracks = HashSet::new();
        let mut uniq_artists = HashSet::new();
        let mut repeats = 0usize;
        let mut unexplored_played = 0usize;
        let mut compat_ok = 0usize;
        let mut compat_bad = 0usize;
        let mut compat_unknown = 0usize;

        for p in &self.queue_played {
            if !uniq_tracks.insert(p.track_id.clone()) || p.is_repeat {
                repeats += 1;
            }
            if !p.artist.trim().is_empty() {
                uniq_artists.insert(p.artist.trim().to_lowercase());
            }
            if p.is_unexplored {
                unexplored_played += 1;
            }
            match p.compatibility_bucket.as_str() {
                "analyzed_compatible" => compat_ok += 1,
                "analyzed_incompatible" => compat_bad += 1,
                _ => compat_unknown += 1,
            }
        }

        let total_played = self.queue_played.len();
        let unexplored_ratio = if total_played > 0 {
            ((unexplored_played as f32 / total_played as f32) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let analyzed_total = compat_ok + compat_bad;
        let analyzed_compat_pct = if analyzed_total > 0 {
            ((compat_ok as f32 / analyzed_total as f32) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let overlap_pct = if !self.prev_session_top50.is_empty() && total_played > 0 {
            let cur_top50: Vec<&str> = self
                .queue_played
                .iter()
                .take(50)
                .map(|e| e.track_id.as_str())
                .collect();
            let hits = cur_top50
                .iter()
                .filter(|id| self.prev_session_top50.contains(**id))
                .count();
            ((hits as f32 / cur_top50.len() as f32) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        QueueSessionSummary {
            enabled: self.config.queue_enabled,
            session_id: self.queue_session_id.clone(),
            started_at_ms: self.queue_started_ms,
            collection_id,
            collection_size,
            loaded_count,
            total_played,
            unique_tracks: uniq_tracks.len(),
            unique_artists: uniq_artists.len(),
            repeats_count: repeats,
            queue_rebuilds_count: rebuilds,
            pagination_appends_count: appends,
            mode_changes_count: mode_changes,
            music_index_coverage_pct: cov_pct,
            unexplored_played_count: unexplored_played,
            unexplored_ratio_pct: unexplored_ratio,
            analyzed_compatible_count: compat_ok,
            analyzed_incompatible_count: compat_bad,
            unknown_compat_count: compat_unknown,
            analyzed_compatibility_pct: analyzed_compat_pct,
            session_overlap_with_previous_pct: overlap_pct,
            avg_history_penalty: if pen_cnt > 0 {
                (pen_sum / pen_cnt as f64 * 100.0).round() / 100.0
            } else {
                0.0
            },
            near_tie_selections_count: near_ties,
            storage_bytes: dir_size_bytes(&self.queue_dir),
            session_file: self.queue_file.to_string_lossy().to_string(),
            analysis_requested_count: self.analysis_snapshot.as_ref().map_or(0, |s| s.0),
            analysis_pending_count: self.analysis_snapshot.as_ref().map_or(0, |s| s.1),
            analysis_completed_count: self.analysis_snapshot.as_ref().map_or(0, |s| s.2),
            analysis_failed_count: self.analysis_snapshot.as_ref().map_or(0, |s| s.3),
            analysis_cache_hits: self.analysis_snapshot.as_ref().map_or(0, |s| s.4),
            analysis_last_failure_reason: self.analysis_snapshot.as_ref().and_then(|s| s.5.clone()),
        }
    }

    pub fn overview(&self) -> DiagnosticsOverview {
        let am = self.automix_summary();
        let q = self.queue_summary();
        let total = am.storage_bytes + q.storage_bytes;
        DiagnosticsOverview {
            automix: am,
            queue: q,
            logs_dir: self.base_dir.to_string_lossy().to_string(),
            total_storage_bytes: total,
        }
    }

    pub fn flush_dirty(&mut self) {
        let ts = now_ms();
        if self.automix_dirty {
            let summary = self.automix_summary();
            let payload = AutoMixSessionFile {
                schema_version: 1,
                session_id: self.automix_session_id.clone(),
                started_at_ms: self.automix_started_ms,
                updated_at_ms: ts,
                summary,
                events: self.automix_events.clone(),
            };
            if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
                let _ = std::fs::create_dir_all(&self.automix_dir);
                let _ = std::fs::write(&self.automix_file, bytes);
            }
            self.automix_dirty = false;
        }
        if self.queue_dirty {
            let summary = self.queue_summary();
            let payload = QueueSessionFile {
                schema_version: 1,
                session_id: self.queue_session_id.clone(),
                started_at_ms: self.queue_started_ms,
                updated_at_ms: ts,
                summary,
                events: self.queue_events.clone(),
                played_sequence: self.queue_played.clone(),
            };
            if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
                let _ = std::fs::create_dir_all(&self.queue_dir);
                let _ = std::fs::write(&self.queue_file, bytes);
            }
            self.queue_dirty = false;
        }
        enforce_retention(&self.automix_dir, &self.queue_dir);
    }

    pub fn clear_all(&mut self) {
        self.automix_events.clear();
        self.recorded_completed_transition_keys.clear();
        self.queue_events.clear();
        self.queue_played.clear();
        self.automix_dirty = false;
        self.queue_dirty = false;
        for dir in [&self.automix_dir, &self.queue_dir] {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    if e.path().extension().is_some_and(|x| x == "json") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }
}

fn dir_size_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

fn load_latest_queue_top50(queue_dir: &Path) -> HashSet<String> {
    let mut files: Vec<(u64, PathBuf)> = std::fs::read_dir(queue_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let modified = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            Some((modified, e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files {
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(parsed) = serde_json::from_slice::<QueueSessionFile>(&bytes) {
                if !parsed.played_sequence.is_empty() {
                    return parsed
                        .played_sequence
                        .iter()
                        .take(50)
                        .map(|e| e.track_id.clone())
                        .collect();
                }
            }
        }
    }
    HashSet::new()
}

fn list_session_files(dir: &Path) -> Vec<(u64, u64, PathBuf)> {
    let mut out: Vec<(u64, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            Some((mtime, meta.len(), e.path()))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0)); // oldest first
    out
}

fn enforce_retention(automix_dir: &Path, queue_dir: &Path) {
    // Keep at most MAX_SESSIONS_PER_TYPE in each directory
    for dir in [automix_dir, queue_dir] {
        let mut files = list_session_files(dir);
        while files.len() > MAX_SESSIONS_PER_TYPE {
            let (_, _, oldest) = files.remove(0);
            let _ = std::fs::remove_file(oldest);
        }
    }
    // Enforce combined 30 MB cap
    let mut all = list_session_files(automix_dir);
    all.extend(list_session_files(queue_dir));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let mut total: u64 = all.iter().map(|x| x.1).sum();
    for (_, sz, path) in all {
        if total <= MAX_DIAGNOSTICS_TOTAL_BYTES {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total = total.saturating_sub(sz);
        }
    }
}

pub fn spawn_diagnostics_flusher(
    recorders: Arc<Mutex<DiagnosticsRecorders>>,
    analysis_v2: Arc<crate::analysis_v2::AnalysisCoordinator>,
) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(2));
        loop {
            interval.tick().await;
            let rec = Arc::clone(&recorders);
            let av2 = Arc::clone(&analysis_v2);
            let _ = tokio::task::spawn_blocking(move || {
                let stats = av2.stats();
                if let Ok(mut guard) = rec.lock() {
                    guard.update_analysis_snapshot(&stats);
                    guard.flush_dirty();
                }
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_automix_event_deduplicates_transition_completed_by_id() {
        let tmp = std::env::temp_dir().join(format!("flowly_rec_test_{}", now_ms()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut rec = DiagnosticsRecorders::load(&tmp);
        let mk = |kind: &str, tid: Option<u64>, to_id: &str| AutoMixEvent {
            timestamp_ms: 1,
            event_kind: kind.to_string(),
            transition_id: tid,
            from_track_id: Some("a".to_string()),
            from_title: None,
            from_artist: None,
            to_track_id: Some(to_id.to_string()),
            to_title: None,
            to_artist: None,
            from_bpm: None,
            to_bpm: None,
            from_camelot: None,
            to_camelot: None,
            confidence: None,
            readiness_a: None,
            readiness_b: None,
            requested_planner: None,
            planned_strategy: None,
            executed_strategy: Some("BassSwap".to_string()),
            planned_dsp_preset: None,
            actual_dsp_preset: Some("BassSwap".to_string()),
            in_start_sec: None,
            out_start_sec: None,
            duration_sec: None,
            stretch_ratio: None,
            planned_start_sec: None,
            actual_start_sec: None,
            timing_error_ms: Some(12),
            fallback_reason: None,
            cancel_reason: None,
            replan_reason: None,
            analysis_requests: None,
            cache_hits: None,
            cache_misses: None,
            dedup_hits: None,
        };
        rec.record_automix_event(mk("transition_completed", Some(42), "b"));
        rec.record_automix_event(mk("transition_executed", Some(42), "b"));
        rec.record_automix_event(mk("transition_completed", Some(42), "c"));
        let summary = rec.automix_summary();
        assert_eq!(summary.completed_transitions, 2);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
