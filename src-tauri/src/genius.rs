//! Тексты с Genius: поиск через публичный сайт-API (без ключа) + скрейп страницы песни.
//! Компактный порт из aeviww/yandex-music-client (genius/{search,lyrics,parse}.rs) —
//! только то, что нужно для текстов: без аннотаций/цитат/коинтов.

use serde_json::Value;

use crate::lyrics::{LyricsLine, LyricsResponse};

const HIT_LIMIT: usize = 8;

/// Нормализация строки: lowercase, ё→е, только алфанумерика, одиночные пробелы
fn norm(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut gap = false;

    for ch in value.to_lowercase().chars() {
        let ch = if ch == 'ё' { 'е' } else { ch };
        if ch.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(ch);
        } else {
            gap = true;
        }
    }

    out
}

/// «Ядро» названия: без скобок и феатов — «Song (feat. X) [Remix]» → «song»
fn core(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut depth = 0usize;

    for ch in value.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            other if depth == 0 => plain.push(other),
            _ => {}
        }
    }

    let mut lower = plain.to_lowercase();
    for marker in [
        " feat.", " feat ", " ft.", " ft ", " prod.", " prod ", " with ", " совместно ",
    ] {
        if let Some(at) = lower.find(marker) {
            lower.truncate(at);
        }
    }

    norm(&lower)
}

fn score(hit_title: &str, hit_artist: &str, title: &str, artist: &str) -> i32 {
    let want_title = core(title);
    let want_artist = norm(artist);
    let got_title = core(hit_title);
    let got_artist = norm(hit_artist);

    let mut points = 0;

    if !want_title.is_empty() && !got_title.is_empty() {
        if got_title == want_title {
            points += 3;
        } else if got_title.contains(&want_title) || want_title.contains(&got_title) {
            points += 2;
        }
    }

    if !want_artist.is_empty() && !got_artist.is_empty() {
        if got_artist == want_artist {
            points += 2;
        } else if got_artist.contains(&want_artist) || want_artist.contains(&got_artist) {
            points += 1;
        }
    }

    points
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&#x27;", "'")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&nbsp;", " ")
        .replace("&hellip;", "…")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn tidy(lines: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        if line.is_empty() && out.last().map(String::is_empty).unwrap_or(true) {
            continue;
        }
        out.push(line);
    }
    while out.last().map(String::is_empty).unwrap_or(false) {
        out.pop();
    }
    out
}

/// Собрать содержимое сбалансированных <div> после маркера атрибута
fn blocks_by(html: &str, needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = 0usize;

    while let Some(found) = html[cursor..].find(needle) {
        let attr = cursor + found;
        let Some(tag_end) = html[attr..].find('>') else {
            break;
        };

        let start = attr + tag_end + 1;
        let mut depth = 1usize;
        let mut i = start;
        let mut end = start;

        while i < html.len() {
            let rest = &html[i..];
            if rest.starts_with("<div") {
                depth += 1;
                i += 4;
                continue;
            }
            if rest.starts_with("</div>") {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
                i += 6;
                continue;
            }
            i += rest.chars().next().map(char::len_utf8).unwrap_or(1);
        }

        if end > start {
            out.push(html[start..end].to_string());
            cursor = end;
        } else {
            cursor = start;
        }
    }

    out
}

fn lyric_blocks(html: &str) -> Vec<String> {
    for needle in [
        "data-lyrics-container=\"true\"",
        "data-lyrics-container='true'",
        "class=\"lyrics\"",
        "class=\"Lyrics__Container",
    ] {
        let found = blocks_by(html, needle);
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

fn block_to_lines(fragment: &str) -> Vec<String> {
    let normalized = fragment
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("</div>", "\n")
        .replace("</p>", "\n");

    let mut plain = String::with_capacity(normalized.len());
    let mut inside_tag = false;
    for ch in normalized.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            other if !inside_tag => plain.push(other),
            _ => {}
        }
    }

    decode_entities(&plain)
        .split('\n')
        .map(|l| l.trim().to_string())
        .collect()
}

struct GeniusHit {
    title: String,
    artist: String,
    url: String,
}

/// Поиск по сайт-API genius.com (без ключа): response.sections[].hits[]
async fn genius_hits(client: &reqwest::Client, query: &str) -> Result<Vec<GeniusHit>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // genius.com за Cloudflare: без этих заголовков сайт-API часто отдаёт 403,
    // а без X-Requested-With может вернуть challenge-страницу вместо JSON
    let resp = client
        .get(format!(
            "https://genius.com/api/search/multi?per_page=10&q={}",
            urlencode(query)
        ))
        .header("Accept", "application/json")
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Referer", "https://genius.com/")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;

    let mut out: Vec<GeniusHit> = body["response"]["sections"]
        .as_array()
        .map(|sections| {
            sections
                .iter()
                .filter_map(|s| s.get("hits"))
                .filter_map(|h| h.as_array())
                .flatten()
                .filter(|item| item.get("type").and_then(Value::as_str).unwrap_or("song") == "song")
                .filter_map(|item| item.get("result"))
                .filter_map(|r| {
                    // Чистое название важнее full_title: в full_title уже вшито
                    // «Song by Artist», что ломает скоринг точного совпадения
                    let title = r.get("title").or_else(|| r.get("full_title"))?.as_str()?.to_string();
                    let url = r.get("url")?.as_str()?.to_string();
                    let artist = r
                        .pointer("/primary_artist/name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    Some(GeniusHit { title, artist, url })
                })
                .take(HIT_LIMIT)
                .collect()
        })
        .unwrap_or_default();
    // Убираем дубликаты секций
    out.dedup_by(|a, b| a.url == b.url);
    Ok(out)
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            for byte in ch.to_string().as_bytes() {
                out.push_str(&format!("%{:02X}", byte));
            }
        }
    }
    out
}

/// Служебные строки genius-страницы (шапка песни/кнопки), не текст песни
fn is_chrome(line: &str) -> bool {
    let n = norm(line);
    matches!(n.as_str(), "embed" | "read more" | "you might also like")
        || n.starts_with("written by")
        || n.starts_with("produced by")
        || n.starts_with("release date")
}

/// Текст трека с Genius: поиск лучшего совпадения → скрейп страницы
pub async fn genius_lyrics(client: reqwest::Client, track: crate::models::Track) -> Option<LyricsResponse> {
    // Артист может быть строкой «A / B» (SoundCloud): в запрос идёт первый артист,
    // в скоринге учитываются все варианты
    let artist_variants: Vec<String> = track
        .artist
        .split(&[',', '&', '/'][..])
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    let query_artist = artist_variants
        .first()
        .cloned()
        .unwrap_or_else(|| track.artist.clone());

    let query = format!("{} {}", query_artist, track.title);
    let hits = match genius_hits(&client, &query).await {
        Ok(hits) => hits,
        Err(e) => {
            eprintln!("[genius] поиск не удался ({query}): {e}");
            return None;
        }
    };

    let best = hits
        .iter()
        .map(|h| {
            let points = artist_variants
                .iter()
                .map(|a| score(&h.title, &h.artist, &track.title, a))
                .max()
                .unwrap_or(0);
            (h, points)
        })
        .max_by_key(|(_, points)| *points)
        .filter(|(_, points)| *points >= 3) // хотя бы совпадение по названию
        .map(|(h, points)| (h.clone(), points));

    let Some((best, best_points)) = best else {
        let top = hits
            .iter()
            .map(|h| score(&h.title, &h.artist, &track.title, &query_artist))
            .max()
            .unwrap_or(0);
        eprintln!("[genius] подходящий хит не найден ({query}): хитов {}, лучший скоринг {top}", hits.len());
        return None;
    };

    // Страница genius.com тоже за Cloudflare: нужен браузерный Accept/Accept-Language
    let resp = match client
        .get(&best.url)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9,ru;q=0.8")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(e) => {
            eprintln!("[genius] страница не скачалась: {e}");
            return None;
        }
    };
    if !resp.status().is_success() {
        eprintln!("[genius] страница вернула HTTP {}", resp.status());
        return None;
    }
    let html = resp.text().await.ok()?;

    let mut lines: Vec<String> = Vec::new();
    for block in lyric_blocks(&html) {
        lines.extend(block_to_lines(&block));
    }
    let lines = tidy(lines.into_iter().filter(|l| !is_chrome(l)).collect());
    if lines.is_empty() {
        eprintln!("[genius] на странице нет текста песни (скоринг хита {best_points})");
        return None;
    }

    Some(LyricsResponse {
        synced: false,
        source: "Genius".into(),
        lines: lines
            .into_iter()
            .map(|text| LyricsLine { time_ms: None, text })
            .collect(),
    })
}
