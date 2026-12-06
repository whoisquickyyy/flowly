//! Серверные блоки вкладки «Тренды» («Для вас и Тренды» Яндекса): скелет
//! `/landing/skeleton/main` задаёт порядок блоков и вкладки, каждый блок грузится
//! отдельно по своему `source.uri`. Порт парсинга из SpolzerMod/yamusic-rs (landing.rs).

use serde::Serialize;
use serde_json::Value;
use tauri::State;

use crate::models::Track;
use crate::player::AppState;
use crate::providers::yandex::YandexMusicProvider;

fn str_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn uri_of(v: &Value, path: &str) -> Option<String> {
    v.pointer(path)
        .and_then(|u| u.as_str())
        .filter(|u| !u.is_empty())
        .map(String::from)
}

/// Ссылка из блока: внутренняя страница или веб-страница (упрощённый web_target)
pub fn web_target(link: &str) -> String {
    let q = |name: &str| {
        link.split(['?', '&'])
            .find_map(|p| p.strip_prefix(&format!("{name}=")))
            .map(|v| v.to_string())
    };
    if link.starts_with("/album") {
        if let Some(id) = q("albumId")
            .or_else(|| link.strip_prefix("/album/").map(|r| r.split(['/', '?']).next().unwrap_or("").to_string()))
        {
            if !id.is_empty() {
                return format!("album:{id}");
            }
        }
    }
    if link.starts_with("/artist") {
        if let Some(id) = q("artistId")
            .or_else(|| link.strip_prefix("/artist/").map(|r| r.split(['/', '?']).next().unwrap_or("").to_string()))
        {
            if !id.is_empty() {
                return format!("artist:{id}");
            }
        }
    }
    for (prefix, kind) in [("/tag/", "tag"), ("/landing/", "landing")] {
        if let Some(id) = link
            .strip_prefix(prefix)
            .map(|r| r.split(['/', '?', '#']).next().unwrap_or("").to_string())
            .filter(|id| !id.is_empty())
        {
            return format!("{kind}:{id}");
        }
    }
    if link.starts_with('/') {
        return format!("url:https://music.yandex.ru{link}");
    }
    format!("url:{link}")
}

fn cover_url(uri: &str, size: &str) -> Option<String> {
    if uri.is_empty() {
        return None;
    }
    // Лендинг присылает URI местами уже со схемой — срезаем её, иначе выходит
    // «https://https://avatars…» и битая картинка (баг баннера «Премьера»)
    let uri = uri
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    if uri.is_empty() {
        return None;
    }
    Some(format!("https://{}", uri.replace("%%", size)))
}

fn hex_color(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    if !s.starts_with('#') {
        return None;
    }
    let r = u8::from_str_radix(s.get(1..3)?, 16).ok()?;
    let g = u8::from_str_radix(s.get(3..5)?, 16).ok()?;
    let b = u8::from_str_radix(s.get(5..7)?, 16).ok()?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Блок скелета: что за блок и откуда брать данные.
#[derive(Serialize, Clone)]
pub struct BlockDef {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub uri: Option<String>,
    pub more: bool,
    pub more_target: Option<String>,
    pub text: String,
    pub lines: u32,
}

#[derive(Serialize, Clone)]
pub struct LandingTab {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub covers: Vec<String>,
    pub blocks: Vec<BlockDef>,
}

#[derive(Serialize, Clone)]
pub struct LandingSkeleton {
    pub title: String,
    pub head: Vec<BlockDef>,
    pub tabs: Vec<LandingTab>,
    pub selected: usize,
}

/// Карточка любого блока.
#[derive(Serialize, Clone, Default)]
pub struct LandingCard {
    pub title: String,
    pub subtitle: String,
    pub sub2: String,
    pub extra: String,
    pub covers: Vec<String>,
    pub round: bool,
    pub explicit: bool,
    pub likes: Option<u64>,
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub pos: u32,
    /// 1 same, 2 up, 3 down, 4 new
    pub trend: i32,
    pub target: String,
}

#[derive(Serialize, Clone, Default)]
pub struct LandingTabData {
    pub title: String,
    pub cover: Option<String>,
    pub cards: Vec<LandingCard>,
}

#[derive(Serialize, Clone, Default)]
pub struct LandingBlock {
    pub cards: Vec<LandingCard>,
    /// Вкладки внутри блока («В стиле»: название, обложка, карточки)
    pub tabs: Vec<LandingTabData>,
    pub tracks: Vec<Track>,
    /// Место и движение для треков чарта
    pub chart: Vec<(u32, i32)>,
    pub cover: Option<String>,
    pub target: Option<String>,
}

const MONTHS: [&str; 12] = [
    "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря",
];

/// Дата релиза по Москве: в ISO она в UTC, «2026-10-29T21:00» — это 30 октября.
fn release_day(iso: &str) -> String {
    let n = |r: std::ops::Range<usize>| iso.get(r).and_then(|s| s.parse::<i64>().ok());
    let Some((y, mut m, mut d)) = (|| Some((n(0..4)? as i32, n(5..7)? as u32, n(8..10)? as u32)))() else {
        return String::new();
    };
    if !(1..=12).contains(&m) {
        return String::new();
    }
    if iso.get(11..13).and_then(|h| h.parse::<u32>().ok()).unwrap_or(0) + 3 >= 24 {
        let days = match m {
            2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        d += 1;
        if d > days {
            d = 1;
            m = m % 12 + 1;
        }
    }
    format!("{d} {}", MONTHS[m as usize - 1])
}

fn defs(v: &Value) -> Vec<BlockDef> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|b| {
                    let d = b.get("data").cloned().unwrap_or(Value::Null);
                    Some(BlockDef {
                        id: str_of(b, "id"),
                        kind: b.get("type")?.as_str()?.to_string(),
                        title: str_of(&d, "title").trim().to_string(),
                        uri: d.pointer("/source/uri").and_then(|u| u.as_str()).map(String::from),
                        more: d.get("viewAllAction").is_some(),
                        more_target: d.pointer("/viewAllAction/weblink").and_then(|w| w.as_str()).map(web_target),
                        text: str_of(&d, "message"),
                        lines: d.get("visibleLines").and_then(|n| n.as_u64()).unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Скелет страницы; вкладки с подписями и обложками приходят отдельным запросом.
pub fn parse_skeleton(v: &Value, tabs: Option<&Value>) -> LandingSkeleton {
    let mut sk = LandingSkeleton {
        title: str_of(v, "title"),
        head: Vec::new(),
        tabs: Vec::new(),
        selected: 0,
    };
    for b in v.get("blocks").and_then(|b| b.as_array()).into_iter().flatten() {
        if b.get("type").and_then(|t| t.as_str()) != Some("TABS") {
            sk.head.extend(defs(&Value::Array(vec![b.clone()])));
            continue;
        }
        let d = b.get("data").cloned().unwrap_or(Value::Null);
        sk.selected = d.get("selectedTabIndex").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        for t in d.get("tabs").and_then(|t| t.as_array()).into_iter().flatten() {
            let id = str_of(t, "id");
            let extra = tabs
                .and_then(|x| x.get("tabs"))
                .and_then(|x| x.as_array())
                .and_then(|a| a.iter().find(|x| str_of(x, "id") == id));
            sk.tabs.push(LandingTab {
                id,
                title: str_of(t, "title"),
                subtitle: extra.map(|e| str_of(e, "subtitle")).unwrap_or_default(),
                covers: extra
                    .and_then(|e| e.get("covers"))
                    .and_then(|c| c.as_array())
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect())
                    .unwrap_or_default(),
                blocks: defs(t.get("blocks").unwrap_or(&Value::Null)),
            });
        }
    }
    sk
}

fn merged<'a>(v: &'a Value, key: &str) -> Option<Value> {
    let inner = v.get(key)?;
    if inner.is_null() {
        return None;
    }
    let mut obj = inner.clone();
    if let (Some(dst), Some(src)) = (obj.as_object_mut(), v.as_object()) {
        for (k, val) in src {
            if dst.get(k).is_none() {
                dst.insert(k.clone(), val.clone());
            }
        }
    }
    Some(obj)
}

fn album_lcard(v: &Value) -> Option<LandingCard> {
    let title = str_of(v, "title");
    if title.is_empty() {
        return None;
    }
    let id = v.get("id").map(|i| match i {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    })?;
    if id.is_empty() {
        return None;
    }
    let artists = v["artists"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a["name"].as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let kind = str_of(v, "albumType");
    let cover = uri_of(v, "/cover/uri");
    Some(LandingCard {
        title,
        subtitle: artists,
        sub2: if kind == "single" { "Сингл".into() } else { String::new() },
        covers: cover_url(cover.as_deref().unwrap_or(""), "300x300").into_iter().collect(),
        explicit: v.get("contentWarning").and_then(|c| c.as_str()) == Some("explicit"),
        target: format!("album:{id}"),
        ..Default::default()
    })
}

/// Элемент `items` блока: альбом, плейлист, исполнитель, подборка.
fn item_card(it: &Value) -> Option<LandingCard> {
    let d = it.get("data").unwrap_or(it);
    match it.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "album_item" => album_lcard(&merged(d, "album")?),
        "liked_playlist_item" | "playlist_item" | "personal_playlist_item" => {
            let p = merged(d, "playlist")?;
            let title = str_of(&p, "title");
            if title.is_empty() {
                return None;
            }
            let uid = p.pointer("/owner/uid").map(|u| match u {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => String::new(),
            })?;
            let kind = p.get("kind").map(|k| match k {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => String::new(),
            })?;
            if uid.is_empty() || kind.is_empty() {
                return None;
            }
            let cover = uri_of(&p, "/cover/uri").or_else(|| uri_of(&p, "/ogImage"));
            Some(LandingCard {
                title,
                subtitle: str_of(d, "description"),
                likes: d.get("likesCount").and_then(|x| x.as_u64()),
                covers: cover_url(cover.as_deref().unwrap_or(""), "300x300").into_iter().collect(),
                target: format!("playlist:{uid}:{kind}"),
                ..Default::default()
            })
        }
        "artist_item" => {
            let a = d.get("artist")?;
            let name = str_of(a, "name");
            if name.is_empty() {
                return None;
            }
            let cover = uri_of(a, "/cover/uri");
            Some(LandingCard {
                title: name,
                covers: cover_url(cover.as_deref().unwrap_or(""), "200x200").into_iter().collect(),
                round: true,
                target: format!("artist:{}", a["id"].as_u64().map(|n| n.to_string()).unwrap_or_default()),
                ..Default::default()
            })
        }
        "mix_card_item" | "mixes_grid_item" | "mix_item" => Some(LandingCard {
            title: str_of(d, "title"),
            covers: d
                .get("covers")
                .and_then(|c| c.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c.get("uri")?.as_str().map(|u| cover_url(u, "300x300")).unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default(),
            bg: hex_color(d.pointer("/covers/1/color")).or_else(|| hex_color(d.pointer("/covers/0/color"))),
            target: d.pointer("/action/weblink").and_then(|w| w.as_str()).map(web_target).unwrap_or_default(),
            ..Default::default()
        }),
        "track_item" => {
            let t = d.get("track")?;
            let parsed = YandexMusicProvider::parse_track(t)?;
            Some(LandingCard {
                title: parsed.title.clone(),
                subtitle: parsed.artist.clone(),
                covers: vec![parsed.artwork.clone()],
                explicit: t.get("contentWarning").and_then(|c| c.as_str()) == Some("explicit"),
                target: format!("album:{}", parsed.album),
                ..Default::default()
            })
        }
        _ => None,
    }
}

/// Карточка нового релиза: исполнитель, под ним плашка с датой.
fn release_lcard(r: &Value) -> Option<LandingCard> {
    let al = r.get("album")?;
    let mut card = album_lcard(al)?;
    if card.title.is_empty() {
        return None;
    }
    let names: Vec<String> = r
        .get("artists")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.get("name")?.as_str().map(String::from)).collect())
        .unwrap_or_default();
    if !names.is_empty() {
        card.subtitle = names.join(", ");
    }
    let kind = if al.get("albumType").is_some() { str_of(al, "albumType") } else { str_of(al, "type") };
    let date = release_day(&str_of(r, "releaseDate"));
    card.sub2 = [if kind == "single" { "сингл" } else { "" }.to_string(), date]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" • ");
    card.explicit = al.get("contentWarning").and_then(|c| c.as_str()) == Some("explicit");
    Some(card)
}

/// Кнопка вайба: «Сет Моей волны под занятие / Бег».
fn vibe_card(it: &Value) -> Option<LandingCard> {
    let title = str_of(it, "title");
    if title.is_empty() {
        return None;
    }
    Some(LandingCard {
        title,
        extra: str_of(it, "header"),
        covers: uri_of(it, "/backgroundImageUrl")
            .and_then(|u| cover_url(&u, "400x400"))
            .into_iter()
            .collect(),
        bg: hex_color(it.pointer("/colors/average")),
        fg: hex_color(it.pointer("/colors/waveText")),
        target: format!("station:{}", str_of(it, "stationId")),
        ..Default::default()
    })
}

fn trend_of(p: &str) -> i32 {
    match p {
        "up" => 2,
        "down" => 3,
        "new" => 4,
        _ => 1,
    }
}

pub fn parse_block(kind: &str, v: &Value) -> LandingBlock {
    let mut b = LandingBlock::default();
    let items = |key: &str| v.get(key).and_then(|i| i.as_array()).cloned().unwrap_or_default();
    match kind {
        "NEW_RELEASES" | "EDITORIAL_NEW_RELEASES" => {
            b.cards = items("newReleases").iter().filter_map(release_lcard).collect();
        }
        "IN_STYLE" => {
            for t in items("inStyleTabs") {
                let cards = t
                    .get("items")
                    .and_then(|i| i.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|it| album_lcard(&merged(it, "album")?))
                    .collect();
                b.tabs.push(LandingTabData {
                    title: str_of(&t, "title"),
                    cover: uri_of(&t, "/cover/uri").and_then(|u| cover_url(&u, "100x100")),
                    cards,
                });
            }
        }
        "SETS_BY_WAVES" | "WAVES" => {
            for t in items("waves") {
                let cards = t
                    .get("items")
                    .and_then(|i| i.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(vibe_card)
                    .collect();
                b.tabs.push(LandingTabData {
                    title: str_of(&t, "title"),
                    cover: None,
                    cards,
                });
            }
        }
        "EDITORIAL_WAVES" | "META_TAG_WAVE" => {
            b.cards = items("items").iter().filter_map(vibe_card).collect();
        }
        "CHART_TRACKS" => {
            for t in v.pointer("/chart/tracks").and_then(|t| t.as_array()).into_iter().flatten() {
                let Some(tr) = YandexMusicProvider::parse_track(t.get("track").unwrap_or(t)) else {
                    continue;
                };
                let pos = t.pointer("/chart/position").and_then(|p| p.as_u64()).unwrap_or(0) as u32;
                let progress = t.pointer("/chart/progress").and_then(|p| p.as_str()).unwrap_or("same");
                b.tracks.push(tr);
                b.chart.push((pos, trend_of(progress)));
            }
            b.target = Some("chart".into());
        }
        "CHART_ALBUMS" => {
            for it in items("items") {
                let d = it.get("data").unwrap_or(&it);
                let Some(al) = merged(d, "album") else { continue };
                let Some(mut c) = album_lcard(&al) else { continue };
                c.pos = d.pointer("/chart/position").and_then(|p| p.as_u64()).unwrap_or(0) as u32;
                c.trend = trend_of(d.pointer("/chart/progress").and_then(|p| p.as_str()).unwrap_or("same"));
                c.likes = d.get("likesCount").or_else(|| al.get("likesCount")).and_then(|l| l.as_u64());
                c.sub2 = String::new();
                b.cards.push(c);
            }
        }
        "SMART_OPEN_PLAYLIST" | "OPEN_PLAYLIST" => {
            for t in v.get("tracks").and_then(|t| t.as_array()).into_iter().flatten() {
                if let Some(tr) = YandexMusicProvider::parse_track(t.get("track").unwrap_or(t)) {
                    b.tracks.push(tr);
                }
            }
            b.cover = uri_of(v, "/cover/uri")
                .or_else(|| uri_of(v, "/playlist/cover/uri"))
                .and_then(|u| cover_url(&u, "300x300"));
            if let Some(p) = v.get("playlist") {
                let uid = p.pointer("/owner/uid").map(|u| u.to_string().trim_matches('"').to_string()).unwrap_or_default();
                let kind_num = p.get("kind").map(|k| k.to_string().trim_matches('"').to_string()).unwrap_or_default();
                if !uid.is_empty() && !kind_num.is_empty() {
                    b.target = Some(format!("playlist:{uid}:{kind_num}"));
                }
            }
        }
        _ => {
            b.cards = items("items").iter().filter_map(item_card).collect();
        }
    }
    b
}

// ── Tauri-команды ────────────────────────────────────────────

#[tauri::command]
pub async fn trends_skeleton(state: State<'_, AppState>) -> Result<LandingSkeleton, String> {
    let registry = state.registry.read().await;
    let (sk, tabs) = registry
        .yandex
        .fetch_landing_skeleton()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_skeleton(&sk, tabs.as_ref()))
}

#[tauri::command]
pub async fn trends_block(state: State<'_, AppState>, kind: String, uri: String) -> Result<LandingBlock, String> {
    let registry = state.registry.read().await;
    let v = registry.yandex.yandex_get(&uri).await.map_err(|e| e.to_string())?;
    Ok(parse_block(&kind, &v))
}

#[tauri::command]
pub async fn trends_playlist_tracks(
    state: State<'_, AppState>,
    uid: String,
    kind: String,
) -> Result<Vec<Track>, String> {
    let registry = state.registry.read().await;
    registry
        .yandex
        .fetch_landing_playlist_tracks(&uid, &kind)
        .await
        .map_err(|e| e.to_string())
}
