/// Deterministic SplitMix64 PRNG for portable Fisher-Yates shuffling and tests.
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9e3779b97f4a7c15 } else { seed },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    pub fn gen_range(&mut self, upper_bound: usize) -> usize {
        if upper_bound <= 1 {
            return 0;
        }
        // Rejection sampling to avoid modulo bias
        let threshold = (u64::MAX - (upper_bound as u64 - 1)) % (upper_bound as u64);
        loop {
            let r = self.next_u64();
            if r >= threshold {
                return (r % upper_bound as u64) as usize;
            }
        }
    }
}

/// Uniform Fisher-Yates shuffle in-place.
pub fn fisher_yates_shuffle<T>(items: &mut [T], seed: u64) {
    if items.len() <= 1 {
        return;
    }
    let mut rng = SplitMix64::new(seed);
    for i in (1..items.len()).rev() {
        let j = rng.gen_range(i + 1);
        items.swap(i, j);
    }
}

/// Merges newly paginated tracks into the remaining unplayed portion of a shuffled queue
/// without appending them chronologically at the end and without touching played/current prefix.
pub fn merge_paginated_into_shuffled_tail<T: Clone>(
    current_prefix: &[T],
    remaining_tail: &[T],
    newly_loaded: &[T],
    seed: u64,
) -> Vec<T> {
    let mut tail = Vec::with_capacity(remaining_tail.len() + newly_loaded.len());
    tail.extend_from_slice(remaining_tail);
    tail.extend_from_slice(newly_loaded);
    fisher_yates_shuffle(&mut tail, seed);

    let mut out = Vec::with_capacity(current_prefix.len() + tail.len());
    out.extend_from_slice(current_prefix);
    out.extend(tail);
    out
}

/// Resolves the authoritative queue IDs from the full collection when available,
/// falling back to the UI snapshot only if full IDs are unavailable.
pub fn resolve_collection_queue_ids<T: Clone>(
    full_collection_ids: &[T],
    ui_snapshot_ids: &[T],
    shuffled: bool,
    seed: u64,
) -> Vec<T> {
    let source = if !full_collection_ids.is_empty() {
        full_collection_ids
    } else {
        ui_snapshot_ids
    };
    let mut out = source.to_vec();
    if shuffled {
        fisher_yates_shuffle(&mut out, seed);
    }
    out
}

/// Selects representative indices across the entire remaining collection before applying
/// the bounded Smart Queue window (`window_size`), preventing recent-only bias.
pub fn sample_representative_candidate_indices(
    total_remaining: usize,
    window_size: usize,
    seed: u64,
) -> Vec<usize> {
    if total_remaining == 0 || window_size == 0 {
        return Vec::new();
    }
    if total_remaining <= window_size {
        return (0..total_remaining).collect();
    }
    let mut rng = SplitMix64::new(seed);
    let mut indices = Vec::with_capacity(window_size);
    for stratum in 0..window_size {
        let start = stratum * total_remaining / window_size;
        let end = ((stratum + 1) * total_remaining / window_size).max(start + 1);
        let span = end - start;
        let picked = start + rng.gen_range(span);
        indices.push(picked);
    }
    indices
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn uniformity_across_seeds_no_recent_bias() {
        let n = 100usize;
        let trials = 2000usize;
        let mut first_half_recent_hits = 0usize;

        // Track 0..9 represent "recently added" (first 10% of original list)
        for seed in 1..=trials as u64 {
            let mut arr: Vec<usize> = (0..n).collect();
            fisher_yates_shuffle(&mut arr, seed);
            // Count how many of the first 10 positions in shuffled output came from 0..10
            for &val in &arr[..10] {
                if val < 10 {
                    first_half_recent_hits += 1;
                }
            }
        }

        // Expected mean = 2000 * 10 * (10 / 100) = 2000
        let expected = (trials * 10) as f64 * 0.10;
        let actual = first_half_recent_hits as f64;
        assert!(
            (actual - expected).abs() / expected < 0.10,
            "recent items showed systematic bias: actual={}, expected={}",
            actual,
            expected
        );
    }

    #[test]
    fn large_collection_10000_tracks_no_losses_or_duplicates() {
        let mut ids: Vec<u32> = (0..10_000).collect();
        fisher_yates_shuffle(&mut ids, 987654321);
        assert_eq!(ids.len(), 10_000);
        let set: HashSet<u32> = ids.into_iter().collect();
        assert_eq!(set.len(), 10_000);
    }

    #[test]
    fn pagination_merge_does_not_append_chronologically() {
        let prefix = vec![0u32, 1]; // already played + current
        let mut tail: Vec<u32> = (2..150).collect();
        fisher_yates_shuffle(&mut tail, 42);
        let new_page: Vec<u32> = (150..500).collect();

        let merged = merge_paginated_into_shuffled_tail(&prefix, &tail, &new_page, 999);
        assert_eq!(merged.len(), 500);
        assert_eq!(&merged[..2], &[0, 1]);

        // Verify new_page items are distributed into the early tail, not stuck at the end
        let early_new_count = merged[2..52].iter().filter(|&&id| id >= 150).count();
        assert!(
            early_new_count >= 15,
            "newly paginated tracks were not uniformly mixed into tail: early_new_count={}",
            early_new_count
        );

        let set: HashSet<u32> = merged.into_iter().collect();
        assert_eq!(set.len(), 500);
    }

    #[test]
    fn deterministic_per_seed_and_preserves_all_positions() {
        let mut a: Vec<usize> = (0..500).collect();
        let mut b: Vec<usize> = (0..500).collect();
        fisher_yates_shuffle(&mut a, 12345);
        fisher_yates_shuffle(&mut b, 12345);
        assert_eq!(a, b);
        assert_ne!(a, (0..500).collect::<Vec<usize>>());
    }

    #[test]
    fn regression_3163_collection_with_150_partial_snapshot() {
        let full_collection_ids: Vec<u32> = (0..3163).collect();
        let partial_ui_snapshot_ids: Vec<u32> = (0..150).collect();

        // 1. Original Order uses full 3163 sequence
        let original = resolve_collection_queue_ids(
            &full_collection_ids,
            &partial_ui_snapshot_ids,
            false,
            42,
        );
        assert_eq!(original.len(), 3163);
        assert_eq!(original, full_collection_ids);

        // 2. Shuffle shuffles full 3163 IDs without recent-150 bias
        let shuffled = resolve_collection_queue_ids(
            &full_collection_ids,
            &partial_ui_snapshot_ids,
            true,
            1337,
        );
        assert_eq!(shuffled.len(), 3163);
        let unique: HashSet<u32> = shuffled.iter().copied().collect();
        assert_eq!(unique.len(), 3163);
        let non_recent_in_first_150 = shuffled[..150].iter().filter(|&&id| id >= 150).count();
        assert!(
            non_recent_in_first_150 >= 120,
            "shuffled queue biased to recent 150 snapshot: non_recent_in_first_150={}",
            non_recent_in_first_150
        );

        // 3. Smart Mix bounded window (12) samples across entire 3163 collection, not just 0..150
        let candidate_indices = sample_representative_candidate_indices(3163, 12, 2026);
        assert_eq!(candidate_indices.len(), 12);
        let outside_recent_snapshot = candidate_indices.iter().filter(|&&idx| idx >= 150).count();
        let deep_collection = candidate_indices.iter().filter(|&&idx| idx >= 1500).count();
        assert!(
            outside_recent_snapshot >= 10,
            "Smart Mix candidates trapped in recent 150: {:?}",
            candidate_indices
        );
        assert!(
            deep_collection >= 5,
            "Smart Mix candidates missing older half of collection: {:?}",
            candidate_indices
        );
    }
}
