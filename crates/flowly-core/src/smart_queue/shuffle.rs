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
}
