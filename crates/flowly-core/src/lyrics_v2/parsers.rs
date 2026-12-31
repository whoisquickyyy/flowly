use crate::lyrics_v2::models::{LyricsLine, LyricsSyncType, LyricsWord};

#[derive(Debug, Clone)]
pub struct ParsedLyrics {
    pub sync_type: LyricsSyncType,
    pub provider_offset_ms: i32,
    pub lines: Vec<LyricsLine>,
}

/// Parses plain un-synced lyrics into `LyricsLine` items with `LyricsSyncType::None`.
pub fn parse_plain(plain: &str) -> ParsedLyrics {
    let lines = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| LyricsLine {
            start_ms: None,
            end_ms: None,
            text: l.to_string(),
            words: Vec::new(),
            is_instrumental_break: false,
        })
        .collect();

    ParsedLyrics {
        sync_type: LyricsSyncType::None,
        provider_offset_ms: 0,
        lines,
    }
}

/// Parses standard LRC and Enhanced LRC (`<mm:ss.xx>word`) with `[offset:+/-ms]` support,
/// multiple timestamps per line, instrumental breaks, and Unicode text.
/// Never fabricates word timestamps.
pub fn parse_lrc(lrc: &str) -> ParsedLyrics {
    let mut lines = Vec::new();
    let mut provider_offset_ms: i32 = 0;
    let mut has_any_word_sync = false;
    let mut has_any_line_sync = false;

    for raw in lrc.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Check [offset:...] metadata tag
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some((key, val)) = inner.split_once(':') {
                if key.trim().eq_ignore_ascii_case("offset") {
                    if let Ok(off) = val.trim().parse::<i32>() {
                        provider_offset_ms = off;
                    }
                    continue;
                }
            }
        }

        let mut rest = trimmed;
        let mut timestamps = Vec::new();
        let mut had_bracket_prefix = false;

        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            had_bracket_prefix = true;
            let tag = &rest[1..end];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                timestamps.push(ms);
            }
            rest = rest[end + 1..].trim_start();
        }

        let content = rest.trim();
        if content.is_empty() {
            if !timestamps.is_empty() {
                has_any_line_sync = true;
                for ts in timestamps {
                    lines.push(LyricsLine {
                        start_ms: Some(ts),
                        end_ms: None,
                        text: String::new(),
                        words: Vec::new(),
                        is_instrumental_break: true,
                    });
                }
            }
            continue;
        }

        // Skip non-timestamp metadata tags like [ar:Artist], [ti:Title]
        if timestamps.is_empty() && had_bracket_prefix && rest.is_empty() {
            continue;
        }
        if timestamps.is_empty() && trimmed.starts_with('[') && trimmed.ends_with(']') {
            continue;
        }

        let (plain_text, words) = parse_enhanced_lrc_words(content);
        if !words.is_empty() {
            has_any_word_sync = true;
        }

        if timestamps.is_empty() {
            lines.push(LyricsLine {
                start_ms: None,
                end_ms: None,
                text: plain_text,
                words,
                is_instrumental_break: false,
            });
        } else {
            has_any_line_sync = true;
            for ts in timestamps {
                lines.push(LyricsLine {
                    start_ms: Some(ts),
                    end_ms: None,
                    text: plain_text.clone(),
                    words: words.clone(),
                    is_instrumental_break: false,
                });
            }
        }
    }

    lines.sort_by_key(|l| l.start_ms.unwrap_or(u64::MAX));

    let sync_type = if has_any_word_sync {
        LyricsSyncType::WordSynced
    } else if has_any_line_sync {
        LyricsSyncType::LineSynced
    } else {
        LyricsSyncType::None
    };

    ParsedLyrics {
        sync_type,
        provider_offset_ms,
        lines,
    }
}

fn parse_enhanced_lrc_words(content: &str) -> (String, Vec<LyricsWord>) {
    if !content.contains('<') {
        return (content.to_string(), Vec::new());
    }

    let mut words = Vec::new();
    let mut plain_parts = Vec::new();
    let mut rest = content;

    while let Some(lt) = rest.find('<') {
        let before = rest[..lt].trim();
        if !before.is_empty() && words.is_empty() {
            plain_parts.push(before.to_string());
        }
        let after_lt = &rest[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            let tail = rest.trim();
            if !tail.is_empty() {
                plain_parts.push(tail.to_string());
            }
            return (plain_parts.join(" "), words);
        };
        let tag = &after_lt[..gt];
        let after_gt = &after_lt[gt + 1..];
        let next_lt = after_gt.find('<').unwrap_or(after_gt.len());
        let raw_seg = &after_gt[..next_lt];
        let has_leading_ws = raw_seg.chars().next().is_some_and(char::is_whitespace);
        let has_trailing_ws = raw_seg.chars().last().is_some_and(char::is_whitespace);
        let trimmed_seg = raw_seg.trim();

        if let Some(ms) = parse_lrc_timestamp(tag) {
            if !trimmed_seg.is_empty() {
                if has_leading_ws {
                    if let Some(prev) = words.last_mut() {
                        if !prev.text.ends_with(' ') {
                            prev.text.push(' ');
                        }
                    }
                    if let Some(prev_p) = plain_parts.last_mut() {
                        if !prev_p.ends_with(' ') {
                            prev_p.push(' ');
                        }
                    }
                }
                let mut seg_text = trimmed_seg.to_string();
                if has_trailing_ws {
                    seg_text.push(' ');
                }
                words.push(LyricsWord {
                    start_ms: ms,
                    end_ms: None,
                    text: trimmed_seg.to_string(),
                });
                plain_parts.push(seg_text);
            } else if (has_leading_ws || has_trailing_ws) && !words.is_empty() {
                if let Some(prev) = words.last_mut() {
                    if !prev.text.ends_with(' ') {
                        prev.text.push(' ');
                    }
                }
                if let Some(prev_p) = plain_parts.last_mut() {
                    if !prev_p.ends_with(' ') {
                        prev_p.push(' ');
                    }
                }
            }
        } else if !trimmed_seg.is_empty() {
            let mut seg_text = trimmed_seg.to_string();
            if has_trailing_ws {
                seg_text.push(' ');
            }
            plain_parts.push(seg_text);
        }

        rest = &after_gt[next_lt..];
    }

    let tail = rest.trim();
    if !tail.is_empty() {
        plain_parts.push(tail.to_string());
    }

    // Fill end_ms from next word's start_ms when consecutive word timestamps exist
    for i in 0..words.len().saturating_sub(1) {
        let next_start = words[i + 1].start_ms;
        if next_start > words[i].start_ms {
            words[i].end_ms = Some(next_start);
        }
    }

    let joined = plain_parts.concat().trim().to_string();
    let final_text = if joined.is_empty() {
        content.to_string()
    } else {
        joined
    };
    (final_text, words)
}

pub fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (m_str, s_part) = tag.trim().split_once(':')?;
    let mins: u64 = m_str.trim().parse().ok()?;
    let (s_str, ms_str) = match s_part.split_once('.') {
        Some((s, ms)) => (s, ms),
        None => (s_part, "0"),
    };
    let secs: u64 = s_str.trim().parse().ok()?;
    if secs >= 60 {
        return None;
    }
    let ms_digits: String = ms_str
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(3)
        .collect();
    let ms_val: u64 = if ms_digits.is_empty() {
        0
    } else {
        ms_digits.parse().ok()?
    };
    let ms = match ms_digits.len() {
        0 => 0,
        1 => ms_val * 100,
        2 => ms_val * 10,
        _ => ms_val,
    };
    Some(mins * 60_000 + secs * 1_000 + ms)
}

pub fn parse_clock_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(secs_str) = s.strip_suffix('s') {
        if !secs_str.contains(':') {
            let secs: f64 = secs_str.parse().ok()?;
            return (secs >= 0.0).then_some((secs * 1000.0).round() as u64);
        }
    }
    let parts: Vec<f64> = s
        .split(':')
        .map(|p| p.parse::<f64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let total_sec = match parts.as_slice() {
        [sec] => *sec,
        [min, sec] => min * 60.0 + sec,
        [hr, min, sec] => hr * 3600.0 + min * 60.0 + sec,
        _ => return None,
    };
    if total_sec < 0.0 || !total_sec.is_finite() {
        return None;
    }
    Some((total_sec * 1000.0).round() as u64)
}

/// Lightweight TTML parser extracting `<p begin="..." end="...">` and `<span begin="..." end="...">word</span>`.
/// Sets `LyricsSyncType::WordSynced` only when real `<span>` word timestamps are present.
pub fn parse_ttml(ttml: &str) -> ParsedLyrics {
    let mut lines = Vec::new();
    let mut has_word_sync = false;
    let mut cursor = ttml;

    while let Some(p_start) = find_tag_start(cursor, "p") {
        let after_p = &cursor[p_start..];
        let Some(p_open_end) = after_p.find('>') else {
            break;
        };
        let open_tag = &after_p[..p_open_end + 1];
        let body_start = &after_p[p_open_end + 1..];
        let Some(p_close) = body_start.find("</p>") else {
            break;
        };
        let p_body = &body_start[..p_close];
        cursor = &body_start[p_close + 4..];

        let Some(line_begin) = extract_xml_attr(open_tag, "begin").and_then(|v| parse_clock_ms(&v))
        else {
            continue;
        };
        let line_end = extract_xml_attr(open_tag, "end").and_then(|v| parse_clock_ms(&v));

        let (text, words) = parse_ttml_spans(p_body);
        if !words.is_empty() {
            has_word_sync = true;
            let text = text.trim().to_string();
            lines.push(LyricsLine {
                start_ms: Some(line_begin),
                end_ms: line_end,
                text,
                words,
                is_instrumental_break: false,
            });
        } else {
            let text = strip_xml_tags(p_body);
            let trimmed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                lines.push(LyricsLine {
                    start_ms: Some(line_begin),
                    end_ms: line_end,
                    text: trimmed,
                    words: Vec::new(),
                    is_instrumental_break: false,
                });
            }
        }
    }

    lines.sort_by_key(|l| l.start_ms.unwrap_or(u64::MAX));

    let sync_type = if has_word_sync {
        LyricsSyncType::WordSynced
    } else if !lines.is_empty() {
        LyricsSyncType::LineSynced
    } else {
        LyricsSyncType::None
    };

    ParsedLyrics {
        sync_type,
        provider_offset_ms: 0,
        lines,
    }
}

fn find_tag_start(haystack: &str, tag: &str) -> Option<usize> {
    let needle = format!("<{tag}");
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(&needle) {
        let abs = offset + pos;
        let next_char = haystack[abs + needle.len()..].chars().next();
        if matches!(next_char, Some(' ') | Some('>') | Some('\t') | Some('\n')) {
            return Some(abs);
        }
        offset = abs + needle.len();
    }
    None
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let pattern = format!("{attr}={quote}");
        if let Some(idx) = tag.find(&pattern) {
            let rest = &tag[idx + pattern.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn parse_ttml_spans(p_body: &str) -> (String, Vec<LyricsWord>) {
    let mut words: Vec<LyricsWord> = Vec::new();
    let mut plain_text = String::new();
    let mut cursor = p_body;

    while let Some(span_start) = find_tag_start(cursor, "span") {
        let between = &cursor[..span_start];
        if between.chars().any(char::is_whitespace) && !plain_text.is_empty() && !plain_text.ends_with(' ') {
            plain_text.push(' ');
        }
        let after_span = &cursor[span_start..];
        let Some(open_end) = after_span.find('>') else {
            break;
        };
        let open_tag = &after_span[..open_end + 1];
        let body = &after_span[open_end + 1..];
        let Some(close_idx) = body.find("</span>") else {
            break;
        };
        let inner = &body[..close_idx];
        cursor = &body[close_idx + 7..];

        // Skip wrapper spans that contain nested spans
        if find_tag_start(inner, "span").is_some() {
            let (nested_txt, nested) = parse_ttml_spans(inner);
            plain_text.push_str(&nested_txt);
            words.extend(nested);
            continue;
        }

        let Some(start_ms) = extract_xml_attr(open_tag, "begin").and_then(|v| parse_clock_ms(&v))
        else {
            continue;
        };
        let end_ms = extract_xml_attr(open_tag, "end").and_then(|v| parse_clock_ms(&v));
        let decoded = decode_xml_entities(inner);
        let has_leading_ws = decoded.chars().next().is_some_and(char::is_whitespace);
        let has_trailing_ws = decoded.chars().last().is_some_and(char::is_whitespace);
        let trimmed = decoded.trim();
        if !trimmed.is_empty() {
            if has_leading_ws && !plain_text.is_empty() && !plain_text.ends_with(' ') {
                plain_text.push(' ');
            }
            plain_text.push_str(trimmed);
            if has_trailing_ws && !plain_text.ends_with(' ') {
                plain_text.push(' ');
            }
            words.push(LyricsWord {
                start_ms,
                end_ms,
                text: trimmed.to_string(),
            });
        }
    }

    (plain_text, words)
}

fn strip_xml_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_xml_entities(&out)
}

fn decode_xml_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}
