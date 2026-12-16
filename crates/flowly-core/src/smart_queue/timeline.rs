use serde::{Deserialize, Serialize};

use super::shuffle::{fisher_yates_shuffle, merge_paginated_into_shuffled_tail};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimelineOrderMode {
    Original,
    Shuffle,
    SmartMix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimelineRepeatMode {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEntry {
    pub entry_id: u64,
    pub track_id: String,
    pub is_manual_pinned: bool,
}

/// Unified Playback Timeline separating:
/// - Played history: `0..current_index`
/// - Current position: `current_index`
/// - Committed future entries (preserved across Previous/Next): `(current_index + 1)..=committed_frontier`
/// - Uncommitted future candidates (eligible for Smart Mix / Shuffle): `(committed_frontier + 1)..entries.len()`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackTimeline {
    pub account_key: String,
    pub entries: Vec<TimelineEntry>,
    pub unshuffled_entries: Vec<TimelineEntry>,
    pub current_index: usize,
    pub committed_frontier: usize,
    pub order_mode: TimelineOrderMode,
    pub repeat_mode: TimelineRepeatMode,
    pub queue_generation: u64,
    next_entry_id: u64,
}

impl PlaybackTimeline {
    pub fn new(
        account_key: impl Into<String>,
        track_ids: &[String],
        order_mode: TimelineOrderMode,
        shuffle_seed: u64,
    ) -> Self {
        let mut next_entry_id = 1u64;
        let mut unshuffled = Vec::with_capacity(track_ids.len());
        for id in track_ids {
            unshuffled.push(TimelineEntry {
                entry_id: next_entry_id,
                track_id: id.clone(),
                is_manual_pinned: false,
            });
            next_entry_id += 1;
        }
        let mut entries = unshuffled.clone();
        if order_mode == TimelineOrderMode::Shuffle {
            fisher_yates_shuffle(&mut entries, shuffle_seed);
        }
        Self {
            account_key: account_key.into(),
            entries,
            unshuffled_entries: unshuffled,
            current_index: 0,
            committed_frontier: 0,
            order_mode,
            repeat_mode: TimelineRepeatMode::All,
            queue_generation: 1,
            next_entry_id,
        }
    }

    pub fn current(&self) -> Option<&TimelineEntry> {
        self.entries.get(self.current_index)
    }

    pub fn previous(&mut self) -> Option<&TimelineEntry> {
        if self.entries.is_empty() || self.current_index == 0 {
            return None;
        }
        // Move pointer back WITHOUT destroying committed_frontier or future entries!
        self.current_index -= 1;
        self.entries.get(self.current_index)
    }

    pub fn next(&mut self, finished: bool) -> Option<&TimelineEntry> {
        if self.entries.is_empty() {
            return None;
        }
        if finished && self.repeat_mode == TimelineRepeatMode::One {
            return self.entries.get(self.current_index);
        }
        if self.current_index + 1 < self.entries.len() {
            self.current_index += 1;
            if self.current_index > self.committed_frontier {
                self.committed_frontier = self.current_index;
            }
            return self.entries.get(self.current_index);
        }
        if self.repeat_mode == TimelineRepeatMode::All {
            self.current_index = 0;
            return self.entries.get(self.current_index);
        }
        None
    }

    /// Inserts a manual "Play Next" track right after `current_index` without altering
    /// already-played history or losing `current_index`.
    pub fn play_next_in_queue(&mut self, track_id: String) -> u64 {
        let entry_id = self.next_entry_id;
        self.next_entry_id += 1;
        self.queue_generation = self.queue_generation.wrapping_add(1);
        let insert_pos = (self.current_index + 1).min(self.entries.len());
        self.entries.insert(
            insert_pos,
            TimelineEntry {
                entry_id,
                track_id,
                is_manual_pinned: true,
            },
        );
        if self.committed_frontier < insert_pos {
            self.committed_frontier = insert_pos;
        } else {
            self.committed_frontier += 1;
        }
        entry_id
    }

    /// Applies a Smart Queue reorder ONLY to the uncommitted tail `(committed_frontier + 1)..`,
    /// rejecting stale `queue_generation` updates and never mutating played or committed history.
    pub fn apply_smart_queue_reorder(
        &mut self,
        expected_generation: u64,
        reordered_entry_ids: &[u64],
    ) -> bool {
        if expected_generation != self.queue_generation {
            return false;
        }
        if self.order_mode != TimelineOrderMode::SmartMix {
            return false;
        }
        // If user navigated back into committed history, do not rewrite committed future!
        if self.current_index < self.committed_frontier {
            return false;
        }
        let mutable_start = self.committed_frontier + 1;
        if mutable_start >= self.entries.len() {
            return false;
        }

        let mut remaining: Vec<TimelineEntry> = self.entries[mutable_start..].to_vec();
        let mut reordered = Vec::with_capacity(remaining.len());
        for &eid in reordered_entry_ids {
            if let Some(pos) = remaining.iter().position(|e| e.entry_id == eid) {
                reordered.push(remaining.remove(pos));
            }
        }
        reordered.extend(remaining);
        self.entries.splice(mutable_start.., reordered);
        true
    }

    pub fn set_order_mode(&mut self, mode: TimelineOrderMode, shuffle_seed: u64) {
        if self.order_mode == mode {
            return;
        }
        self.order_mode = mode;
        self.queue_generation = self.queue_generation.wrapping_add(1);
        if self.entries.is_empty() {
            return;
        }
        let locked_end = self.current_index.max(self.committed_frontier);
        let tail_start = (locked_end + 1).min(self.entries.len());
        match mode {
            TimelineOrderMode::Original => {
                // Keep played+committed prefix intact; restore remaining items in unshuffled order
                let locked_ids: std::collections::HashSet<u64> =
                    self.entries[..tail_start].iter().map(|e| e.entry_id).collect();
                let mut restored_tail: Vec<TimelineEntry> = self
                    .unshuffled_entries
                    .iter()
                    .filter(|e| !locked_ids.contains(&e.entry_id))
                    .cloned()
                    .collect();
                // Also preserve any dynamically inserted manual entries not in unshuffled_entries
                for e in &self.entries[tail_start..] {
                    if !restored_tail.iter().any(|r| r.entry_id == e.entry_id) {
                        restored_tail.push(e.clone());
                    }
                }
                self.entries.splice(tail_start.., restored_tail);
            }
            TimelineOrderMode::Shuffle => {
                let mut tail = self.entries[tail_start..].to_vec();
                fisher_yates_shuffle(&mut tail, shuffle_seed);
                self.entries.splice(tail_start.., tail);
            }
            TimelineOrderMode::SmartMix => {
                // Keep locked prefix intact; uncommitted tail can now be optimized by Smart Mix
            }
        }
    }

    pub fn clear_future_queue(&mut self) {
        self.queue_generation = self.queue_generation.wrapping_add(1);
        if let Some(cur) = self.entries.get(self.current_index).cloned() {
            self.entries = vec![cur];
            self.current_index = 0;
            self.committed_frontier = 0;
        } else {
            self.entries.clear();
            self.current_index = 0;
            self.committed_frontier = 0;
        }
    }

    pub fn regenerate_smart_queue_from_collection(
        &mut self,
        collection_track_ids: &[String],
        preferred_front_ids: &[String],
        seed: u64,
    ) -> usize {
        self.queue_generation = self.queue_generation.wrapping_add(1);
        self.order_mode = TimelineOrderMode::SmartMix;

        let cur_track_id = self.current().map(|e| e.track_id.clone());
        let mut locked_ids: std::collections::HashSet<String> = self.entries
            [..=self.current_index.min(self.entries.len().saturating_sub(1))]
            .iter()
            .map(|e| e.track_id.clone())
            .collect();
        if let Some(ref c) = cur_track_id {
            locked_ids.insert(c.clone());
        }

        let mut pool: Vec<String> = Vec::new();
        let mut seen = locked_ids;
        for id in preferred_front_ids {
            if seen.insert(id.clone()) {
                pool.push(id.clone());
            }
        }
        let mut rest: Vec<String> = collection_track_ids
            .iter()
            .filter(|id| seen.insert((*id).clone()))
            .cloned()
            .collect();
        fisher_yates_shuffle(&mut rest, seed);
        pool.extend(rest);

        let keep_len = if self.entries.is_empty() {
            0
        } else {
            (self.current_index + 1).min(self.entries.len())
        };
        self.entries.truncate(keep_len);
        self.committed_frontier = self.current_index;

        let added = pool.len();
        for tid in pool {
            let eid = self.next_entry_id;
            self.next_entry_id += 1;
            self.entries.push(TimelineEntry {
                entry_id: eid,
                track_id: tid,
                is_manual_pinned: false,
            });
        }
        added
    }

    pub fn restore_for_account(&self, account_key: &str) -> Option<Self> {
        if self.account_key == account_key {
            Some(self.clone())
        } else {
            None
        }
    }

    /// Marks the immediate next entry (`current_index + 1`) as committed so that
    /// reactive `analysis-v2-ready` / Smart Mix re-evaluation never replaces a
    /// preloaded or transition-prepared next track.
    pub fn protect_next_entry(&mut self) {
        if self.current_index + 1 < self.entries.len() && self.committed_frontier <= self.current_index {
            self.committed_frontier = self.current_index + 1;
        }
    }

    /// Reconciles an explicit queue update (Play Next, manual drag reorder, remove track)
    /// while preserving `unshuffled_entries` (for returning to `Original`), existing
    /// `entry_id`s, `is_manual_pinned` flags, `current_index`, and `committed_frontier`.
    pub fn reconcile_queue_order(
        &mut self,
        new_track_ids: &[String],
        current_track_id: Option<&str>,
    ) {
        use std::collections::{HashMap, HashSet};

        self.queue_generation = self.queue_generation.wrapping_add(1);
        let new_set: HashSet<&str> = new_track_ids.iter().map(|s| s.as_str()).collect();

        // Keep unshuffled_entries intact: only remove deleted tracks and append newly introduced ones
        self.unshuffled_entries
            .retain(|e| new_set.contains(e.track_id.as_str()));
        let mut unshuffled_ids: HashSet<String> = self
            .unshuffled_entries
            .iter()
            .map(|e| e.track_id.clone())
            .collect();

        let mut existing_by_id: HashMap<String, Vec<TimelineEntry>> =
            HashMap::with_capacity(self.entries.len());
        for e in self.entries.drain(..) {
            existing_by_id.entry(e.track_id.clone()).or_default().push(e);
        }

        let mut next_entries = Vec::with_capacity(new_track_ids.len());
        for tid in new_track_ids {
            if let Some(list) = existing_by_id.get_mut(tid) {
                if !list.is_empty() {
                    next_entries.push(list.remove(0));
                    continue;
                }
            }
            let eid = self.next_entry_id;
            self.next_entry_id += 1;
            let entry = TimelineEntry {
                entry_id: eid,
                track_id: tid.clone(),
                is_manual_pinned: false,
            };
            if unshuffled_ids.insert(tid.clone()) {
                self.unshuffled_entries.push(entry.clone());
            }
            next_entries.push(entry);
        }

        self.entries = next_entries;
        if self.entries.is_empty() {
            self.current_index = 0;
            self.committed_frontier = 0;
            return;
        }
        if let Some(cur_id) = current_track_id {
            if let Some(idx) = self.entries.iter().position(|e| e.track_id == cur_id) {
                self.current_index = idx;
            } else {
                self.current_index = self.current_index.min(self.entries.len() - 1);
            }
        } else {
            self.current_index = self.current_index.min(self.entries.len() - 1);
        }
        self.committed_frontier = self
            .committed_frontier
            .max(self.current_index)
            .min(self.entries.len() - 1);
    }

    /// Moves `current_index` to an existing track in the timeline (preferring `>= current_index`).
    pub fn jump_to_track_id(&mut self, track_id: &str) -> Option<u64> {
        let pos = self
            .entries
            .iter()
            .enumerate()
            .skip(self.current_index)
            .find(|(_, e)| e.track_id == track_id)
            .map(|(i, _)| i)
            .or_else(|| self.entries.iter().position(|e| e.track_id == track_id))?;
        self.current_index = pos;
        if self.committed_frontier < pos {
            self.committed_frontier = pos;
        }
        Some(self.entries[pos].entry_id)
    }

    /// Appends newly paginated tracks from a partial collection without altering played/committed prefix.
    pub fn append_paginated_tracks(&mut self, track_ids: &[String], shuffle_seed: u64) -> usize {
        let existing: std::collections::HashSet<String> = self
            .unshuffled_entries
            .iter()
            .map(|e| e.track_id.clone())
            .collect();
        let mut added_entries = Vec::new();
        for id in track_ids {
            if !existing.contains(id) {
                let entry_id = self.next_entry_id;
                self.next_entry_id += 1;
                added_entries.push(TimelineEntry {
                    entry_id,
                    track_id: id.clone(),
                    is_manual_pinned: false,
                });
            }
        }
        if added_entries.is_empty() {
            return 0;
        }
        let added_count = added_entries.len();
        self.unshuffled_entries.extend(added_entries.clone());
        self.queue_generation = self.queue_generation.wrapping_add(1);

        if self.order_mode == TimelineOrderMode::Original || self.entries.is_empty() {
            self.entries.extend(added_entries);
        } else {
            let locked_end = self.current_index.max(self.committed_frontier);
            let split = (locked_end + 1).min(self.entries.len());
            let prefix = &self.entries[..split];
            let tail = &self.entries[split..];
            self.entries = merge_paginated_into_shuffled_tail(prefix, tail, &added_entries, shuffle_seed);
        }
        added_count
    }

    /// Removes a track by ID (e.g. dislike) while preserving valid `current_index` and `committed_frontier`.
    pub fn remove_track_id(&mut self, track_id: &str) -> bool {
        let before = self.entries.len();
        let mut removed_idx = None;
        if let Some(pos) = self.entries.iter().position(|e| e.track_id == track_id) {
            removed_idx = Some(pos);
            self.entries.remove(pos);
        }
        self.unshuffled_entries.retain(|e| e.track_id != track_id);
        if let Some(pos) = removed_idx {
            if self.entries.is_empty() {
                self.current_index = 0;
                self.committed_frontier = 0;
            } else {
                if pos < self.current_index {
                    self.current_index = self.current_index.saturating_sub(1);
                } else if self.current_index >= self.entries.len() {
                    self.current_index = self.entries.len() - 1;
                }
                if pos <= self.committed_frontier && self.committed_frontier > 0 {
                    self.committed_frontier = self.committed_frontier.saturating_sub(1);
                }
                self.committed_frontier = self.committed_frontier.min(self.entries.len() - 1);
            }
            self.queue_generation = self.queue_generation.wrapping_add(1);
        }
        self.entries.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tracks(count: usize) -> Vec<String> {
        (0..count).map(|i| format!("ym:t{}", i)).collect()
    }

    #[test]
    fn timeline_a_b_c_prev_prev_next_next_returns_c_in_all_modes() {
        for mode in [
            TimelineOrderMode::Original,
            TimelineOrderMode::Shuffle,
            TimelineOrderMode::SmartMix,
        ] {
            let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(10), mode, 777);
            let a = tl.current().unwrap().entry_id;
            let b = tl.next(false).unwrap().entry_id;
            let c = tl.next(false).unwrap().entry_id;
            assert_ne!(a, b);
            assert_ne!(b, c);

            // Previous -> Previous -> back at A
            assert_eq!(tl.previous().unwrap().entry_id, b);
            assert_eq!(tl.previous().unwrap().entry_id, a);

            // Next -> Next -> must return exact B and C!
            assert_eq!(tl.next(false).unwrap().entry_id, b);
            assert_eq!(tl.next(false).unwrap().entry_id, c);
        }
    }

    #[test]
    fn repeated_backward_and_forward_navigation_preserves_exact_timeline() {
        let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(8), TimelineOrderMode::Shuffle, 99);
        let t0 = tl.current().unwrap().entry_id;
        let t1 = tl.next(false).unwrap().entry_id;
        let t2 = tl.next(false).unwrap().entry_id;
        let t3 = tl.next(false).unwrap().entry_id;

        assert_eq!(tl.previous().unwrap().entry_id, t2);
        assert_eq!(tl.previous().unwrap().entry_id, t1);
        assert_eq!(tl.next(false).unwrap().entry_id, t2);
        assert_eq!(tl.previous().unwrap().entry_id, t1);
        assert_eq!(tl.previous().unwrap().entry_id, t0);
        assert!(tl.previous().is_none()); // At start of timeline
        assert_eq!(tl.next(false).unwrap().entry_id, t1);
        assert_eq!(tl.next(false).unwrap().entry_id, t2);
        assert_eq!(tl.next(false).unwrap().entry_id, t3);
    }

    #[test]
    fn persistence_roundtrip_and_account_isolation() {
        let mut tl = PlaybackTimeline::new("ym_uid_100", &sample_tracks(6), TimelineOrderMode::SmartMix, 12);
        let _ = tl.next(false);
        let c_id = tl.next(false).unwrap().entry_id;
        let _ = tl.previous(); // current_index = 1, committed_frontier = 2

        let json = serde_json::to_string(&tl).unwrap();
        let restored: PlaybackTimeline = serde_json::from_str(&json).unwrap();

        assert!(restored.restore_for_account("ym_uid_200").is_none());
        let mut same_account = restored.restore_for_account("ym_uid_100").unwrap();
        assert_eq!(same_account.current_index, 1);
        assert_eq!(same_account.committed_frontier, 2);
        assert_eq!(same_account.order_mode, TimelineOrderMode::SmartMix);
        assert_eq!(same_account.next(false).unwrap().entry_id, c_id);
    }

    #[test]
    fn repeat_one_and_repeat_all_behave_consistently() {
        let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(3), TimelineOrderMode::Original, 1);
        tl.repeat_mode = TimelineRepeatMode::One;
        let first = tl.current().unwrap().entry_id;
        assert_eq!(tl.next(true).unwrap().entry_id, first);
        // Manual skip even in repeat_one advances forward
        let second = tl.next(false).unwrap().entry_id;
        assert_ne!(first, second);

        tl.repeat_mode = TimelineRepeatMode::All;
        let _third = tl.next(false).unwrap();
        assert_eq!(tl.next(false).unwrap().entry_id, first);
    }

    #[test]
    fn manual_play_next_inserts_after_current_without_losing_position() {
        let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(4), TimelineOrderMode::Original, 1);
        let cur = tl.current().unwrap().entry_id;
        let pinned_id = tl.play_next_in_queue("ym:manual_999".to_string());
        assert_eq!(tl.current().unwrap().entry_id, cur);
        assert_eq!(tl.next(false).unwrap().entry_id, pinned_id);
    }

    #[test]
    fn duplicate_track_ids_are_disambiguated_by_unique_entry_ids() {
        let tracks = vec![
            "ym:dup".to_string(),
            "ym:mid".to_string(),
            "ym:dup".to_string(),
            "ym:end".to_string(),
        ];
        let mut tl = PlaybackTimeline::new("ym_uid_1", &tracks, TimelineOrderMode::Original, 1);
        let first_dup = tl.current().unwrap().entry_id;
        let mid = tl.next(false).unwrap().entry_id;
        let second_dup = tl.next(false).unwrap().entry_id;
        assert_ne!(first_dup, second_dup);
        assert_eq!(tl.previous().unwrap().entry_id, mid);
        assert_eq!(tl.previous().unwrap().entry_id, first_dup);
        assert_eq!(tl.next(false).unwrap().entry_id, mid);
        assert_eq!(tl.next(false).unwrap().entry_id, second_dup);
    }

    #[test]
    fn stale_smart_queue_generation_is_rejected_and_history_is_never_rewritten() {
        let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(6), TimelineOrderMode::SmartMix, 1);
        let stale_gen = tl.queue_generation;
        tl.play_next_in_queue("ym:pinned".to_string()); // increments queue_generation

        let last_eid = tl.entries.last().unwrap().entry_id;
        assert!(!tl.apply_smart_queue_reorder(stale_gen, &[last_eid]));

        // Navigating back into committed history also blocks Smart Mix from rewriting committed tracks
        let _ = tl.next(false);
        let _ = tl.next(false);
        let _ = tl.previous(); // current_index < committed_frontier
        let active_gen = tl.queue_generation;
        assert!(!tl.apply_smart_queue_reorder(active_gen, &[last_eid]));
    }

    #[test]
    fn normal_skip_never_regenerates_or_reorders_queue() {
        let mut tl = PlaybackTimeline::new("ym_uid_1", &sample_tracks(10), TimelineOrderMode::Shuffle, 55);
        let snapshot_order: Vec<u64> = tl.entries.iter().map(|e| e.entry_id).collect();
        for _ in 0..5 {
            let _ = tl.next(false);
        }
        for _ in 0..3 {
            let _ = tl.previous();
        }
        let after_order: Vec<u64> = tl.entries.iter().map(|e| e.entry_id).collect();
        assert_eq!(snapshot_order, after_order);
    }

    #[test]
    fn clear_queue_then_sparkles_regenerates_non_empty_smart_queue() {
        let collection = sample_tracks(500);
        let mut tl = PlaybackTimeline::new("ym_uid_1", &collection, TimelineOrderMode::Original, 1);
        let a = tl.current().unwrap().track_id.clone();
        let b = tl.next(false).unwrap().track_id.clone();

        // User taps trash -> clears future queue, preserving current track B
        tl.clear_future_queue();
        assert_eq!(tl.entries.len(), 1);
        assert_eq!(tl.current().unwrap().track_id, b);

        // User taps Sparkles -> regenerates new non-empty Smart Queue from full 500-track collection
        let preferred = vec!["ym:t450".to_string(), "ym:t220".to_string()];
        let added = tl.regenerate_smart_queue_from_collection(&collection, &preferred, 4242);
        assert!(added >= 498);
        assert_eq!(tl.order_mode, TimelineOrderMode::SmartMix);
        assert_eq!(tl.current().unwrap().track_id, b);
        assert!(!tl.entries.iter().skip(1).any(|e| e.track_id == b));
        assert_eq!(tl.next(false).unwrap().track_id, "ym:t450");
    }
}
