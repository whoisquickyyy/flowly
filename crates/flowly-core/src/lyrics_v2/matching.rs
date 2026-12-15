use std::collections::HashSet;

pub const MIN_CONFIDENCE_THRESHOLD: f32 = 0.60;
pub const MAX_DURATION_DELTA_SEC: u32 = 8;

#[derive(Debug, Clone)]
pub struct LyricsCandidateMeta {
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<u32>,
}

pub fn clean_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth_round = 0usize;
    let mut depth_square = 0usize;
    let mut depth_cjk = 0usize;

    for ch in raw.chars() {
        match ch {
            '(' => depth_round += 1,
            ')' if depth_round > 0 => depth_round -= 1,
            '[' => depth_square += 1,
            ']' if depth_square > 0 => depth_square -= 1,
            '【' => depth_cjk += 1,
            '】' if depth_cjk > 0 => depth_cjk -= 1,
            _ if depth_round == 0 && depth_square == 0 && depth_cjk == 0 => out.push(ch),
            _ => {}
        }
    }

    if let Some((head, _)) = out.split_once(" - ") {
        head.trim().to_string()
    } else {
        out.trim().to_string()
    }
}

pub fn primary_artist(raw: &str) -> String {
    let lower = raw.to_lowercase();
    for sep in [",", "&", "/", " feat. ", " feat ", " ft. ", " ft "] {
        if let Some(idx) = lower.find(sep) {
            return raw[..idx].trim().to_string();
        }
    }
    raw.trim().to_string()
}

pub fn normalize_text(raw: &str) -> String {
    let cleaned = clean_title(raw).to_lowercase();
    let mut out = String::with_capacity(cleaned.len());
    let mut prev_space = true;

    for ch in cleaned.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }

    out.trim().to_string()
}

pub fn token_similarity(a: &str, b: &str) -> f32 {
    let norm_a = normalize_text(a);
    let norm_b = normalize_text(b);
    if norm_a.is_empty() || norm_b.is_empty() {
        return 0.0;
    }
    if norm_a == norm_b {
        return 1.0;
    }

    let tokens_a: HashSet<&str> = norm_a.split_whitespace().collect();
    let tokens_b: HashSet<&str> = norm_b.split_whitespace().collect();
    if tokens_a.is_empty() || tokens_b.is_empty() {
        return 0.0;
    }

    let intersection = tokens_a.intersection(&tokens_b).count() as f32;
    let union = tokens_a.union(&tokens_b).count() as f32;
    if union == 0.0 {
        0.0
    } else {
        intersection / union
    }
}

/// Unified confidence scorer for lyrics candidates.
/// Rejects candidates with duration delta > `MAX_DURATION_DELTA_SEC` (returns `0.0`).
pub fn score_candidate(
    query_title: &str,
    query_artist: &str,
    query_duration_sec: u32,
    candidate: &LyricsCandidateMeta,
) -> f32 {
    let duration_score = match candidate.duration_sec {
        Some(cand_dur) if query_duration_sec > 0 && cand_dur > 0 => {
            let delta = query_duration_sec.abs_diff(cand_dur);
            if delta > MAX_DURATION_DELTA_SEC {
                return 0.0;
            }
            if delta <= 2 {
                0.45
            } else if delta <= 5 {
                0.25
            } else {
                0.05
            }
        }
        _ => 0.20,
    };

    let title_sim = token_similarity(query_title, &candidate.title);
    let artist_sim = token_similarity(
        &primary_artist(query_artist),
        &primary_artist(&candidate.artist),
    );

    let total = duration_score + (0.35 * title_sim) + (0.20 * artist_sim);
    total.clamp(0.0, 1.0)
}
