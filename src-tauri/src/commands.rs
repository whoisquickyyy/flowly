use std::process::Command;

use tauri::State;

use crate::lyrics::LyricsResponse;
use crate::models::{
    AudioEffectsConfig, GroupedSearchResult, LibrarySection, PlayerState, Playlist, ProxyConfig,
    ProxyMode, RepeatMode, SourceKind, SourceStatus, Track,
};
use crate::player::AppState;
use crate::providers::{MusicProvider, ProviderRegistry};

/// Запас до истечения access_token, за который начинаем обновлять (3 мин)
const SC_TOKEN_REFRESH_MARGIN_SECS: u64 = 180;
/// Кулдаун после неудачной попытки обновления токена SoundCloud, чтобы не вешать UI/запросы
const SC_REFRESH_FAIL_COOLDOWN_SECS: u64 = 120;

static LAST_SC_REFRESH_FAIL: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn sc_refresh_in_cooldown() -> bool {
    let lock = LAST_SC_REFRESH_FAIL.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(ts) = *guard {
            return ts.elapsed().as_secs() < SC_REFRESH_FAIL_COOLDOWN_SECS;
        }
    }
    false
}

fn mark_sc_refresh_fail() {
    let lock = LAST_SC_REFRESH_FAIL.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(std::time::Instant::now());
    }
}

fn clear_sc_refresh_fail() {
    let lock = LAST_SC_REFRESH_FAIL.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = None;
    }
}

/// Access_token SoundCloud живёт ~1 час. Перед обращениями к API проверяем срок
/// и обновляем токен через Worker (/refresh), пока он ещё действует.
async fn ensure_sc_token_fresh(state: &AppState) {
    if !crate::providers::ENABLE_SOUNDCLOUD || sc_refresh_in_cooldown() {
        return;
    }
    let (tok, refresh, expires_at, relay, cid, account) = {
        let v = state.vault.read().await;
        (
            v.data.soundcloud_token.clone(),
            v.data.soundcloud_refresh_token.clone(),
            v.data.soundcloud_token_expires_at,
            v.data.soundcloud_oauth_relay.clone(),
            v.data.soundcloud_client_id.clone(),
            v.data.soundcloud_account.clone(),
        )
    };
    // Не подключён или старая сессия без refresh_token — авто-обновление недоступно
    let (Some(_tok), Some(refresh), Some(relay)) = (tok, refresh, relay) else {
        return;
    };

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(exp) = expires_at {
        if now + SC_TOKEN_REFRESH_MARGIN_SECS < exp {
            return; // ещё живой
        }
    }

    // Сериализуем параллельные вызовы и перепроверяем срок под мьютексом
    let _guard = state.sc_refresh_lock.lock().await;
    let now_fresh = state
        .vault
        .read()
        .await
        .data
        .soundcloud_token_expires_at
        .map(|exp| now + SC_TOKEN_REFRESH_MARGIN_SECS < exp)
        .unwrap_or(false);
    if now_fresh {
        return;
    }

    if sc_refresh_in_cooldown() {
        return;
    }

    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(3))
        .timeout(std::time::Duration::from_secs(4))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let poll_url = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("refresh_token", &refresh);
        format!("{}/refresh?{}", relay.trim_end_matches('/'), ser.finish())
    };

    let refreshed = match client.get(&poll_url).send().await {
        Ok(resp) => resp.json::<serde_json::Value>().await.ok(),
        Err(_) => {
            mark_sc_refresh_fail();
            None
        }
    };
    let Some(j) = refreshed else {
        mark_sc_refresh_fail();
        return;
    };
    if j["status"].as_str() != Some("ok") {
        mark_sc_refresh_fail();
        return;
    }
    let Some(new_tok) = j["access_token"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
    else {
        return;
    };
    let new_refresh = j["refresh_token"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let expires_in = j["expires_in"].as_u64().unwrap_or(3600);
    clear_sc_refresh_fail();

    {
        let mut v = state.vault.write().await;
        v.data.soundcloud_token = Some(new_tok.clone());
        if let Some(nr) = new_refresh {
            v.data.soundcloud_refresh_token = Some(nr);
        }
        v.data.soundcloud_token_expires_at = Some(now + expires_in);
        let _ = v.save();
    }
    let mut reg = state.registry.write().await;
    reg.soundcloud
        .set_credentials(Some(new_tok), cid, account);
}

#[tauri::command]
pub async fn get_library_section(
    state: State<'_, AppState>,
    section: LibrarySection,
    source_filter: Option<SourceKind>,
) -> Result<Vec<Track>, String> {
    ensure_sc_token_fresh(&state).await;
    let mut remote = {
        let mut registry = state.registry.write().await;
        registry.fetch_library(section, source_filter).await
    };

    if section == LibrarySection::RecentlyPlayed {
        let hist: Vec<Track> = state
            .play_history
            .read()
            .await
            .iter()
            .rev()
            .filter(|t| source_filter.is_none() || source_filter == Some(t.source))
            .cloned()
            .collect();
        let mut merged = Vec::with_capacity(hist.len() + remote.len());
        let mut seen = std::collections::HashSet::<String>::new();
        for t in hist.into_iter().chain(remote.into_iter()) {
            if seen.insert(t.id.clone()) {
                merged.push(t);
            }
        }
        remote = merged;
    } else if matches!(section, LibrarySection::LikedSongs | LibrarySection::AllTracks) {
        let vault = state.vault.read().await;
        let combined: Vec<Track> = vault
            .data
            .liked_tracks
            .iter()
            .filter(|t| source_filter.is_none() || source_filter == Some(t.source))
            .cloned()
            .collect();

        drop(vault);

        if !combined.is_empty() || section == LibrarySection::AllTracks {
            let mut merged = Vec::with_capacity(combined.len() + remote.len());
            let mut seen = std::collections::HashSet::<String>::new();
            for t in combined.into_iter().chain(remote.into_iter()) {
                if seen.insert(t.id.clone()) {
                    merged.push(t);
                }
            }
            remote = merged;
        }
    }

    Ok(remote)
}

#[tauri::command]
pub async fn search_grouped(
    state: State<'_, AppState>,
    query: String,
    source_filter: Option<SourceKind>,
) -> Result<Vec<GroupedSearchResult>, String> {
    ensure_sc_token_fresh(&state).await;
    let registry = state.registry.read().await;
    Ok(registry.search_grouped(&query, source_filter).await)
}

#[tauri::command]
pub async fn search_grouped_page(
    state: State<'_, AppState>,
    query: String,
    page: u32,
    source_filter: Option<SourceKind>,
) -> Result<Vec<GroupedSearchResult>, String> {
    ensure_sc_token_fresh(&state).await;
    let registry = state.registry.read().await;
    Ok(registry.search_grouped_page(&query, page, source_filter).await)
}

#[tauri::command]
pub async fn get_player_state(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let player = state.player.read().await;
    Ok(player.clone())
}

#[tauri::command]
pub async fn play_track(
    state: State<'_, AppState>,
    track: Track,
    queue: Option<Vec<Track>>,
    context: Option<crate::models::PlaybackContext>,
    order_mode: Option<crate::models::PlaybackOrderMode>,
) -> Result<PlayerState, String> {
    play_track_inner_with_order(&state, track, queue, true, context, order_mode).await
}

fn estimate_track_bpm(t: &Track) -> f32 {
    let g = t.genre.as_deref().unwrap_or("").to_lowercase();
    let mut h: u32 = 2166136261;
    for b in t.id.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    if g.contains("dnb") || g.contains("drum") || g.contains("jungle") {
        168.0 + (h % 10) as f32
    } else if g.contains("phonk") || g.contains("techno") || g.contains("hard") || g.contains("metal") || g.contains("punk") {
        132.0 + (h % 18) as f32
    } else if g.contains("rap") || g.contains("hip") || g.contains("trap") || g.contains("drill") {
        122.0 + (h % 24) as f32
    } else if g.contains("house") || g.contains("dance") || g.contains("electronic") || g.contains("edm") {
        120.0 + (h % 12) as f32
    } else if g.contains("rock") || g.contains("indie") || g.contains("alt") {
        112.0 + (h % 22) as f32
    } else if g.contains("chill") || g.contains("lo-fi") || g.contains("ambient") || g.contains("jazz") {
        82.0 + (h % 18) as f32
    } else {
        102.0 + (h % 26) as f32
    }
}

fn bpm_compat_score(a: f32, b: f32) -> f32 {
    let ratios = [a / b, a / (b * 2.0), (a * 2.0) / b];
    let best_diff = ratios
        .iter()
        .map(|r| (1.0 - r).abs())
        .fold(f32::MAX, f32::min);
    if best_diff <= 0.08 {
        1.5
    } else if best_diff <= 0.15 {
        0.9
    } else {
        0.0
    }
}

/// Заранее просчитанный шафл по всей очереди:
/// - `Classic`: честный Fisher-Yates с anti-repeat и мягким разносом подряд идущих артистов
/// - `BpmFlow`: плавная волна по BPM (включая кратность 2x/0.5x) с разносом артистов и альбомов
/// Возвращает стек (последний элемент будет взят первым через .pop()).
/// Синхронизирует player.queue с предвычисленной шафл-цепочкой:
/// queue = [текущий трек] + цепочка (в порядке bag.iter().rev(), т.е. реальный
/// порядок воспроизведения). Тогда список «Далее» в UI показывает именно
/// предзаготовленный шафл-плейлист, и порядок не «пролистывается» сам.
fn sync_queue_to_shuffle_chain(
    queue: &mut Vec<Track>,
    bag: &[String],
    current_id: Option<&str>,
) {
    let by_id: std::collections::HashMap<&str, &Track> =
        queue.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut next_queue: Vec<Track> = Vec::with_capacity(queue.len() + 1);
    if let Some(cid) = current_id {
        if let Some(t) = by_id.get(cid) {
            next_queue.push((*t).clone());
        }
    }
    let mut seen: std::collections::HashSet<String> =
        next_queue.iter().map(|t| t.id.clone()).collect();
    for id in bag.iter().rev() {
        if let Some(t) = by_id.get(id.as_str()) {
            if seen.insert(t.id.clone()) {
                next_queue.push((*t).clone());
            }
        }
    }
    // Хвост на всякий случай: треки, не вошедшие в цепочку
    for t in queue.iter() {
        if seen.insert(t.id.clone()) {
            next_queue.push(t.clone());
        }
    }
    *queue = next_queue;
}

pub(crate) fn build_shuffle_bag(queue: &[Track], curr: Option<&Track>, history: &[Track]) -> Vec<String> {
    use rand::Rng;
    let curr_id = curr.map(|c| c.id.as_str());
    let recent_ids: std::collections::HashSet<&str> = history
        .iter()
        .rev()
        .take(50)
        .map(|t| t.id.as_str())
        .collect();

    let mut fresh_pool: Vec<&Track> = Vec::new();
    let mut recent_pool: Vec<&Track> = Vec::new();
    for t in queue {
        if curr_id == Some(t.id.as_str()) {
            continue;
        }
        if recent_ids.contains(t.id.as_str()) {
            recent_pool.push(t);
        } else {
            fresh_pool.push(t);
        }
    }

    let mut rng = rand::thread_rng();
    let mut ordered: Vec<String> = Vec::with_capacity(fresh_pool.len() + recent_pool.len());

    let mut last_bpm = curr.map(estimate_track_bpm).unwrap_or(118.0);
    let mut recent_artists: std::collections::VecDeque<String> = std::collections::VecDeque::with_capacity(3);
    if let Some(c) = curr {
        recent_artists.push_back(c.artist.to_lowercase());
    }
    let mut last_album = curr.map(|c| c.album.to_lowercase()).unwrap_or_default();

    for mut pool in [fresh_pool, recent_pool] {
        while !pool.is_empty() {
            let sample_len = pool.len().min(32);
            let mut scored: Vec<(usize, f32)> = Vec::with_capacity(sample_len);
            for _ in 0..sample_len {
                let idx = rng.gen_range(0..pool.len());
                let cand = pool[idx];
                let artist_lc = cand.artist.to_lowercase();
                let album_lc = cand.album.to_lowercase();
                let cand_bpm = estimate_track_bpm(cand);

                let mut score = rng.gen_range(0.0_f32..1.6_f32);
                // SoundCloud: без BPM-цепочки — случайный разброс среди Яндекса
                if cand.source != SourceKind::SoundCloud {
                    score += bpm_compat_score(last_bpm, cand_bpm);
                }
                if recent_artists.iter().any(|a| a == &artist_lc) {
                    score -= 4.5;
                }
                if !album_lc.is_empty() && album_lc == last_album {
                    score -= 1.5;
                }
                scored.push((idx, score));
            }
            scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let top_k = scored.len().min(3);
            let chosen_idx = scored[rng.gen_range(0..top_k)].0;
            let chosen = pool.swap_remove(chosen_idx);

            ordered.push(chosen.id.clone());
            last_bpm = estimate_track_bpm(chosen);
            last_album = chosen.album.to_lowercase();
            if recent_artists.len() >= 2 {
                recent_artists.pop_front();
            }
            recent_artists.push_back(chosen.artist.to_lowercase());
        }
    }

    ordered.reverse();
    ordered
}

fn sync_queue_entries_and_bump_revision(
    player: &mut PlayerState,
    seq: &std::sync::atomic::AtomicU64,
    rebuild_all: bool,
) -> (u64, u64) {
    let rev_before = player.queue_revision;
    if rebuild_all {
        player.queue_entry_ids = player
            .queue
            .iter()
            .map(|t| {
                let n = seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                format!("qe:{n}:{}", t.id)
            })
            .collect();
    } else if player.queue_entry_ids.len() < player.queue.len() {
        for t in player.queue.iter().skip(player.queue_entry_ids.len()) {
            let n = seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            player.queue_entry_ids.push(format!("qe:{n}:{}", t.id));
        }
    } else if player.queue_entry_ids.len() > player.queue.len() {
        player.queue_entry_ids.truncate(player.queue.len());
    }
    if let Some(ref cur) = player.current_track {
        if let Some(idx) = player.queue.iter().position(|t| t.id == cur.id) {
            player.current_queue_entry_id = player.queue_entry_ids.get(idx).cloned();
        }
    } else {
        player.current_queue_entry_id = None;
    }
    player.queue_revision = player.queue_revision.wrapping_add(1);
    (rev_before, player.queue_revision)
}

async fn play_track_inner(
    state: &AppState,
    track: Track,
    queue: Option<Vec<Track>>,
    clear_forward: bool,
    context: Option<crate::models::PlaybackContext>,
) -> Result<PlayerState, String> {
    play_track_inner_with_order(state, track, queue, clear_forward, context, None).await
}

async fn play_track_inner_with_order(
    state: &AppState,
    mut track: Track,
    queue: Option<Vec<Track>>,
    clear_forward: bool,
    context: Option<crate::models::PlaybackContext>,
    initial_order_mode: Option<crate::models::PlaybackOrderMode>,
) -> Result<PlayerState, String> {
    let req_seq = state
        .playback_request_seq
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1;
    ensure_sc_token_fresh(state).await;
    if req_seq != state.playback_request_seq.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(state.player.read().await.clone());
    }
    if clear_forward {
        state.forward_history.write().await.clear();
    }
    *state.current_play_id.write().await = Some(flowly_core::providers::yandex::new_play_id());
    if track.source != SourceKind::Local {
        for attempt in 0..2 {
            if req_seq != state.playback_request_seq.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(state.player.read().await.clone());
            }
            let resolved =
                ProviderRegistry::resolve_playback_url_lockfree(&state.registry, track.source, &track.id).await;
            if let Ok(Some(url)) = resolved {
                if !url.trim().is_empty() {
                    track.playback_url = Some(url);
                    break;
                }
            }
            if attempt == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
    if req_seq != state.playback_request_seq.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(state.player.read().await.clone());
    }
    if track.source != SourceKind::Local && track.playback_url.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err("Не удалось получить аудиопоток трека".to_string());
    }
    {
        let (a_scope, a_q, a_epoch) = match track.source {
            SourceKind::Yandex => {
                let reg = state.registry.read().await;
                (
                    reg.yandex.account_scope(),
                    reg.yandex.quality(),
                    reg.yandex.auth_epoch(),
                )
            }
            SourceKind::SoundCloud => ("sc".to_string(), 0, 0),
            SourceKind::Local => ("local".to_string(), 0, 0),
        };
        let priority = if !*state.wave_active.read().await {
            crate::analysis_v2::AnalysisPriority::Current
        } else {
            crate::analysis_v2::AnalysisPriority::Next
        };
        let _ = state.analysis_v2.schedule_or_get(
            track.clone(),
            priority,
            &state.track_cache,
            &a_scope,
            a_q,
            a_epoch,
        );
    }

    let mut q_mut_op = "advance";
    let mut len_before = 0usize;
    let mut rev_before = 0u64;
    if let Some(q) = queue {
        q_mut_op = "replace";
        let next_ctx = context.unwrap_or(crate::models::PlaybackContext::Neutral);
        let is_wave_ctx = next_ctx.is_wave();
        *state.wave_active.write().await = is_wave_ctx;
        {
            let mut vault = state.vault.write().await;
            vault.data.wave_active = is_wave_ctx;
        }
        // Явный не-волновой источник (плейлист/станция/медиатека) гасит rotor-сессию —
        // иначе она протянула бы устаревший контекст до следующего запуска волны
        if !is_wave_ctx {
            let mut registry = state.registry.write().await;
            registry.yandex.reset_rotor();
            registry.soundcloud.reset_wave_session();
        }
        let hist = state.play_history.read().await.clone();
        let (account_key, account_epoch) = if !is_wave_ctx {
            let reg = state.registry.read().await;
            (reg.yandex.account_scope(), reg.yandex.auth_epoch())
        } else {
            (String::new(), 0)
        };
        let persistent_hist = if !is_wave_ctx {
            let vault = state.vault.read().await;
            vault.data.recent_history_by_account.get(&account_key).cloned()
        } else {
            None
        };
        let effects_cfg = if !is_wave_ctx {
            Some(state.effects.read().await.clone())
        } else {
            None
        };
        let mut player = state.player.write().await;
        if let Some(m) = initial_order_mode {
            if !is_wave_ctx {
                player.order_mode = m;
                player.shuffle = m != crate::models::PlaybackOrderMode::Original;
            }
        }
        len_before = player.queue.len();
        rev_before = player.queue_revision;
        player.queue_generation = player.queue_generation.wrapping_add(1);
        player.playback_context = next_ctx;
        player.queue = q;
        if is_wave_ctx {
            *state.timeline.write().await = None;
            player.shuffle_order.clear();
            state.shuffle_bag.write().await.clear();
            sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, true);
        } else {
            let ids: Vec<String> = player.queue.iter().map(|t| t.id.clone()).collect();
            let mut tl = flowly_core::smart_queue::timeline::PlaybackTimeline::new(
                account_key,
                &ids,
                crate::smart_timeline::to_timeline_order(player.order_mode),
                crate::smart_timeline::make_seed(player.queue_generation ^ player.queue_revision),
            );
            tl.repeat_mode = crate::smart_timeline::to_timeline_repeat(player.repeat);
            // If initial_order_mode was explicitly Shuffle without a specific track pinned,
            // let PlaybackTimeline's Fisher-Yates pick the shuffled starting track; otherwise keep `track` first.
            if initial_order_mode == Some(crate::models::PlaybackOrderMode::Shuffle) {
                if let Some(first_entry) = tl.current() {
                    if let Some(found) = player.queue.iter().find(|t| t.id == first_entry.track_id).cloned() {
                        track = found;
                    }
                }
            } else {
                let _ = tl.jump_to_track_id(&track.id);
                if player.order_mode != crate::models::PlaybackOrderMode::Original && tl.current_index > 0 {
                    let cur_entry = tl.entries.remove(tl.current_index);
                    tl.entries.insert(0, cur_entry);
                    tl.current_index = 0;
                    tl.committed_frontier = 0;
                }
            }
            if let Some(ref eff) = effects_cfg {
                let diag = crate::smart_timeline::apply_smart_mix_on_timeline_with_history(
                    &mut tl,
                    &player,
                    &hist,
                    persistent_hist.as_ref(),
                    &state.analysis_v2,
                    eff,
                    account_epoch,
                );
                crate::smart_timeline::sync_player_from_timeline(&mut player, &tl, &state.queue_entry_seq);
                if let Some(mut d) = diag {
                    d.queue_revision = player.queue_revision;
                    crate::smart_timeline::record_smart_mix_decision(
                        &state.diagnostics_recorders,
                        &player,
                        tl.unshuffled_entries.len(),
                        &d,
                    );
                    if let Ok(mut slot) = state.smart_queue_diag.lock() {
                        *slot = Some(d);
                    }
                }
            } else {
                crate::smart_timeline::sync_player_from_timeline(&mut player, &tl, &state.queue_entry_seq);
            }
            *state.timeline.write().await = Some(tl);
        }
    } else {
        let wave_on = *state.wave_active.read().await;
        let mut player = state.player.write().await;
        len_before = player.queue.len();
        rev_before = player.queue_revision;
        if !player.queue.iter().any(|t| t.id == track.id) {
            player.queue.push(track.clone());
            if !wave_on {
                if let Some(ref mut tl) = *state.timeline.write().await {
                    let _ = tl.append_paginated_tracks(
                        &[track.id.clone()],
                        crate::smart_timeline::make_seed(player.queue_revision),
                    );
                }
            }
        }
        if !wave_on {
            if let Some(ref mut tl) = *state.timeline.write().await {
                if tl.current().map(|c| c.track_id.as_str()) != Some(track.id.as_str()) {
                    let _ = tl.jump_to_track_id(&track.id);
                    crate::smart_timeline::sync_player_from_timeline(&mut player, tl, &state.queue_entry_seq);
                }
            }
        }
    }
    let has_timeline = !*state.wave_active.read().await && state.timeline.read().await.is_some();
    let account_key_for_hist = if !*state.wave_active.read().await {
        state.registry.read().await.yandex.account_scope()
    } else {
        String::new()
    };
    let snapshot = {
        let mut player = state.player.write().await;
        player.current_track = Some(track.clone());
        player.is_playing = true;
        player.position_sec = 0;
        if !has_timeline {
            sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
        }
        let cur_idx = player
            .queue
            .iter()
            .position(|t| t.id == track.id)
            .unwrap_or(0);
        let remaining = player.queue.len().saturating_sub(cur_idx + 1);
        if let Ok(mut rec) = state.wave_recorder.lock() {
            rec.record_queue_mutation(crate::wave_recorder::QueueMutationEvent {
                timestamp_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                operation: q_mut_op.to_string(),
                reason: "play_track_inner".to_string(),
                queue_revision_before: rev_before,
                queue_revision_after: player.queue_revision,
                queue_generation: player.queue_generation,
                current_queue_entry_id: player.current_queue_entry_id.clone(),
                affected_queue_entry_ids: player
                    .current_queue_entry_id
                    .iter()
                    .cloned()
                    .collect(),
                queue_length_before: len_before,
                queue_length_after: player.queue.len(),
                remaining_tracks: remaining,
            });
        }
        if !player.playback_context.is_wave() {
            let now_ms_q = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let cur_analyzed = state.analysis_v2.get_cached(&track.id).is_some();
            let analyzed_in_q = player
                .queue
                .iter()
                .filter(|t| state.analysis_v2.get_cached(&t.id).is_some())
                .count();
            let cov_pct = if player.queue.is_empty() {
                0.0
            } else {
                ((analyzed_in_q as f32 / player.queue.len() as f32) * 1000.0).round() / 10.0
            };
            let prev_id = state
                .play_history
                .read()
                .await
                .last()
                .map(|t| t.id.clone());
            let prev_analyzed = prev_id
                .as_deref()
                .and_then(|pid| state.analysis_v2.get_cached(pid));
            let cur_a_opt = state.analysis_v2.get_cached(&track.id);
            let (compat_bucket, compat_score) = match (prev_analyzed.as_ref(), cur_a_opt.as_ref()) {
                (Some(pa), Some(ca)) => {
                    let cand = flowly_core::smart_queue::models::MixCandidateInput {
                        track_id: track.id.clone(),
                        artist: track.artist.clone(),
                        original_index: cur_idx as u32,
                        analysis: Some(ca.clone()),
                        duration_sec: track.duration as f64,
                        is_manual_pinned: false,
                        deferred_count: 0,
                    };
                    let sc = flowly_core::smart_queue::compatibility::score_candidate_pair(
                        prev_id.as_deref().unwrap_or(""),
                        "",
                        Some(pa),
                        180.0,
                        &cand,
                        &[],
                        &flowly_core::transition_planner::AutoMixSettingsInput {
                            enabled: true,
                            smart_automix_enabled: true,
                            preferred_crossfade_sec: 5.0,
                            target_lufs: -14.0,
                            preserve_pitch_tempo_sync: true,
                            max_tempo_shift_ratio: 0.06,
                            timeline_mode: Default::default(),
                        },
                        &Default::default(),
                        0,
                        player.queue_generation,
                    )
                    .total_score;
                    let bucket = if sc >= 70.0 {
                        "analyzed_compatible"
                    } else {
                        "analyzed_incompatible"
                    };
                    (bucket.to_string(), Some(sc))
                }
                _ => ("unknown".to_string(), None),
            };
            let is_repeat = state
                .play_history
                .read()
                .await
                .iter()
                .any(|t| t.id == track.id);
            let ctx_key = player.playback_context.context_key();
            let mode_lbl = crate::smart_timeline::order_mode_label(player.order_mode).to_string();
            if let Ok(mut drec) = state.diagnostics_recorders.lock() {
                if q_mut_op == "replace" {
                    drec.start_new_queue_session();
                    drec.record_queue_event(crate::diagnostics_recorders::QueueEvent {
                        timestamp_ms: now_ms_q,
                        event_kind: "session_start".to_string(),
                        collection_id: ctx_key.clone(),
                        collection_size: player.queue.len(),
                        loaded_count: player.queue.len(),
                        order_mode: mode_lbl.clone(),
                        seed: Some(crate::smart_timeline::make_seed(player.queue_generation)),
                        queue_revision: player.queue_revision,
                        queue_generation: player.queue_generation,
                        selected_track_id: Some(track.id.clone()),
                        selected_title: Some(track.title.clone()),
                        selected_artist: Some(track.artist.clone()),
                        selection_reason: Some("Collection playback started".to_string()),
                        analyzed_pool_size: Some(analyzed_in_q),
                        unexplored_pool_size: Some(player.queue.len().saturating_sub(analyzed_in_q)),
                        compatibility_score: compat_score,
                        history_penalty: None,
                        near_tie_count: None,
                        near_tie_selected: None,
                        music_index_coverage_pct: Some(cov_pct),
                        unexplored_ratio_pct: Some(100.0 - cov_pct),
                        is_repeat,
                        is_unexplored: !cur_analyzed,
                        compatibility_bucket: compat_bucket.clone(),
                        current_track_id: Some(track.id.clone()),
                        planned_next_track_id: player.shuffle_order.first().cloned().or_else(|| player.queue.get(cur_idx + 1).map(|t| t.id.clone())),
                        actual_next_track_id: None,
                    });
                }
                drec.record_queue_event(crate::diagnostics_recorders::QueueEvent {
                    timestamp_ms: now_ms_q,
                    event_kind: "track_played".to_string(),
                    collection_id: ctx_key,
                    collection_size: player.queue.len(),
                    loaded_count: player.queue.len(),
                    order_mode: mode_lbl,
                    seed: None,
                    queue_revision: player.queue_revision,
                    queue_generation: player.queue_generation,
                    selected_track_id: Some(track.id.clone()),
                    selected_title: Some(track.title.clone()),
                    selected_artist: Some(track.artist.clone()),
                    selection_reason: Some(q_mut_op.to_string()),
                    analyzed_pool_size: Some(analyzed_in_q),
                    unexplored_pool_size: Some(player.queue.len().saturating_sub(analyzed_in_q)),
                    compatibility_score: compat_score,
                    history_penalty: None,
                    near_tie_count: None,
                    near_tie_selected: None,
                    music_index_coverage_pct: Some(cov_pct),
                    unexplored_ratio_pct: Some(100.0 - cov_pct),
                    is_repeat,
                    is_unexplored: !cur_analyzed,
                    compatibility_bucket: compat_bucket,
                    current_track_id: prev_id,
                    planned_next_track_id: player.shuffle_order.first().cloned(),
                    actual_next_track_id: Some(track.id.clone()),
                });
            }
        }

        {
            let now_sec = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let track_id_rec = track.id.clone();
            let track_artist_rec = track.artist.clone();
            let mut vault = state.vault.write().await;
            if !player.playback_context.is_wave() && !account_key_for_hist.is_empty() {
                let entry = vault
                    .data
                    .recent_history_by_account
                    .entry(account_key_for_hist.clone())
                    .or_insert_with(|| {
                        flowly_core::smart_queue::AccountRecentHistory::new(
                            account_key_for_hist.clone(),
                        )
                    });
                entry.record_play(&track_id_rec, &track_artist_rec, now_sec, 200);
            }
            vault.data.last_track = Some(track);
            vault.data.last_queue = player.queue.iter().take(2500).cloned().collect();
            vault.data.last_position_sec = Some(0);
            vault.data.last_is_playing = Some(true);
            vault.data.order_mode = Some(player.order_mode);
            vault.data.shuffle = Some(player.shuffle);
            if !player.playback_context.is_wave() {
                vault.data.timeline_state = state.timeline.read().await.clone();
            }
            let _ = vault.save();
        }
        player.clone()
    };

    state.discord_rpc.update_from_player(&snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn toggle_playback(state: State<'_, AppState>) -> Result<PlayerState, String> {
    ensure_sc_token_fresh(&state).await;
    let need_resolve = {
        let player = state.player.read().await;
        if let Some(ref tr) = player.current_track {
            !player.is_playing && tr.source != SourceKind::Local && tr.playback_url.is_none()
        } else {
            false
        }
    };

    if need_resolve {
        let target = { state.player.read().await.current_track.clone() };
        if let Some(tr) = target {
            if let Ok(Some(url)) =
                ProviderRegistry::resolve_playback_url_lockfree(&state.registry, tr.source, &tr.id).await
            {
                let mut player = state.player.write().await;
                if let Some(ref mut cur) = player.current_track {
                    if cur.id == tr.id {
                        cur.playback_url = Some(url);
                    }
                }
            }
        }
    }

    let mut player = state.player.write().await;
    if player.current_track.is_some() {
        player.is_playing = !player.is_playing;
    }
    let snapshot = player.clone();
    state.discord_rpc.update_from_player(&snapshot);
    Ok(snapshot)
}

/// Подкачка очереди «Моей волны»: вычисляет, пора ли (до конца очереди < 8 треков),
/// и дозагружает порцию рекомендаций через lock-free Rotor 2.0 (без fallback на медиатеку).
fn primary_artist_key(artist: &str) -> String {
    artist
        .split(&[',', '&'][..])
        .next()
        .unwrap_or(artist)
        .trim()
        .to_lowercase()
}

fn compute_window_stats(
    samples: &std::collections::VecDeque<crate::player::WaveDiagSample>,
    skipped_ids: &std::collections::HashSet<String>,
    window_size: usize,
) -> crate::player::WindowDiversityStats {
    let total = samples.len();
    let take_n = total.min(window_size);
    let skip_n = total.saturating_sub(take_n);
    let slice: Vec<&crate::player::WaveDiagSample> = samples.iter().skip(skip_n).collect();
    let mut unique_tracks = std::collections::HashSet::new();
    let mut artist_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut cross_repeats = 0usize;
    let mut consecutive_artist_repeats = 0usize;
    let mut previously_skipped_count = 0usize;
    let mut prev_artist: Option<&str> = None;

    for s in &slice {
        unique_tracks.insert(s.track_id.as_str());
        if !s.artist_key.is_empty() {
            *artist_counts.entry(s.artist_key.clone()).or_insert(0) += 1;
            if prev_artist == Some(s.artist_key.as_str()) {
                consecutive_artist_repeats += 1;
            }
            prev_artist = Some(s.artist_key.as_str());
        } else {
            prev_artist = None;
        }
        if s.cross_session_repeat {
            cross_repeats += 1;
        }
        if skipped_ids.contains(&s.track_id) {
            previously_skipped_count += 1;
        }
    }

    let (top_artist_name, top_artist_count) = artist_counts
        .iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, c)| (k.clone(), *c))
        .unwrap_or_default();
    let top_artist_concentration = if slice.is_empty() {
        0.0
    } else {
        (top_artist_count as f32) / (slice.len() as f32)
    };

    crate::player::WindowDiversityStats {
        window_size,
        track_count: slice.len(),
        unique_tracks: unique_tracks.len(),
        unique_artists: artist_counts.len(),
        top_artist_name,
        top_artist_count,
        top_artist_concentration,
        cross_session_repeats: cross_repeats,
        consecutive_artist_repeats,
        previously_skipped_count,
    }
}

fn push_diversity_samples(
    state: &AppState,
    raw_tracks: &[Track],
    queued_tracks: &[Track],
    prev_hist: &std::collections::HashSet<String>,
) {
    if let Ok(mut tracker) = state.wave_diversity.lock() {
        for t in raw_tracks {
            let tid = t.id.trim_start_matches("ym:").to_string();
            tracker.raw_samples.push_back(crate::player::WaveDiagSample {
                cross_session_repeat: prev_hist.contains(&tid),
                track_id: tid,
                artist_key: primary_artist_key(&t.artist),
            });
            while tracker.raw_samples.len() > 100 {
                tracker.raw_samples.pop_front();
            }
        }
        for t in queued_tracks {
            let tid = t.id.trim_start_matches("ym:").to_string();
            tracker.queue_samples.push_back(crate::player::WaveDiagSample {
                cross_session_repeat: prev_hist.contains(&tid),
                track_id: tid,
                artist_key: primary_artist_key(&t.artist),
            });
            while tracker.queue_samples.len() > 100 {
                tracker.queue_samples.pop_front();
            }
        }
    }
}

fn update_rotor_batch_diag(
    state: &AppState,
    tracks: &[Track],
    dups: u64,
    cross_repeats: u64,
    wave_gen: u64,
    deferred_len: usize,
    history_len: usize,
) {
    let mut artist_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for t in tracks {
        let k = primary_artist_key(&t.artist);
        if !k.is_empty() {
            *artist_counts.entry(k).or_insert(0) += 1;
        }
    }
    let unique_artists = artist_counts.len();
    let max_count = artist_counts.values().copied().max().unwrap_or(0);
    let max_conc = if tracks.is_empty() {
        0.0
    } else {
        (max_count as f32) / (tracks.len() as f32)
    };
    if let Ok(mut d) = state.rotor_diag.lock() {
        d.wave_generation = wave_gen;
        d.deferred_feedback_count = deferred_len;
        d.recent_history_size = history_len;
        d.duplicate_tracks_count += dups;
        d.cross_session_repeats += cross_repeats;
        d.unique_artists_count = unique_artists;
        d.max_artist_concentration = max_conc;
        d.batch_refresh_count += 1;
    }
}

fn record_rotor_feedback_http(state: &AppState, endpoint: &str, res: Result<u16, String>) {
    if let Ok(mut d) = state.rotor_diag.lock() {
        d.feedback_sent += 1;
        let status_key = match &res {
            Ok(code) => format!("{endpoint}:{code}"),
            Err(err) => {
                let short = err.split(':').next().unwrap_or(err.as_str()).trim();
                format!("{endpoint}:{short}")
            }
        };
        *d.http_status_counts.entry(status_key).or_insert(0) += 1;
        match res {
            Ok(_) => {
                d.feedback_accepted += 1;
                if endpoint == "plays" {
                    d.plays_accepted += 1;
                } else {
                    d.rotor_feedback_accepted += 1;
                    if endpoint == "trackStarted" {
                        d.track_started_ok += 1;
                    }
                }
            }
            Err(err) => {
                d.feedback_failed += 1;
                d.last_feedback_error = Some(err);
                if endpoint == "plays" {
                    d.plays_failed += 1;
                } else {
                    d.rotor_feedback_failed += 1;
                    if endpoint == "trackStarted" {
                        d.track_started_err += 1;
                    }
                }
            }
        }
    }
}

pub(crate) fn classify_feedback_result(
    rotor_queued: bool,
    http_res: Option<&Result<u16, String>>,
) -> String {
    match http_res {
        Some(Ok(_)) => "accepted".to_string(),
        Some(Err(e)) if e == "timeout" => {
            if rotor_queued {
                "queued (plays timeout)".to_string()
            } else {
                "timeout".to_string()
            }
        }
        Some(Err(e)) => {
            if rotor_queued {
                format!("queued (plays {e})")
            } else {
                format!("failed ({e})")
            }
        }
        None => {
            if rotor_queued {
                "queued".to_string()
            } else {
                "not_sent".to_string()
            }
        }
    }
}

pub(crate) fn pick_next_index_no_shuffle(
    curr_idx: Option<usize>,
    queue_len: usize,
    repeat: RepeatMode,
    wave_on: bool,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }
    if wave_on {
        return match curr_idx {
            Some(i) if i + 1 < queue_len => Some(i + 1),
            _ => None,
        };
    }
    match curr_idx {
        Some(i) if i + 1 < queue_len => Some(i + 1),
        Some(_) if repeat == RepeatMode::All => Some(0),
        Some(_) => None,
        None => Some(0),
    }
}

async fn refill_wave_if_needed(state: &AppState) -> Result<bool, String> {
    // Сериализуем подкачку батчей (single-flight): параллельные вызовы top_up_wave и next_track
    // не шлют дублирующие /rotor/session/{sid}/tracks запросы, а ждут завершения текущего.
    let _refill_guard = state.wave_refill_lock.lock().await;

    let (should_refill_wave, start_gen, ym_seed, mut exclude_ids, at_boundary) = {
        let wave_on = *state.wave_active.read().await;
        let player = state.player.read().await;
        if wave_on && player.playback_context.is_wave() {
            let curr_idx = player
                .current_track
                .as_ref()
                .and_then(|curr| player.queue.iter().position(|t| t.id == curr.id))
                .unwrap_or(0);
            let need = curr_idx + 8 >= player.queue.len();
            let at_boundary = curr_idx + 1 >= player.queue.len();
            // В качестве context-трека передаём текущий проигрываемый трек, а не будущий хвост очереди
            let seed = player
                .current_track
                .as_ref()
                .filter(|t| t.source == SourceKind::Yandex)
                .map(|t| t.id.clone());
            let mut ex: std::collections::HashSet<String> =
                player.queue.iter().map(|t| t.id.clone()).collect();
            for h in state.play_history.read().await.iter().rev().take(60) {
                ex.insert(h.id.clone());
            }
            (need, player.queue_generation, seed, ex, at_boundary)
        } else {
            (false, 0, None, std::collections::HashSet::new(), false)
        }
    };

    if !should_refill_wave {
        return Ok(false);
    }

    {
        let vault = state.vault.read().await;
        exclude_ids.extend(vault.data.disliked_ids.iter().cloned());
    }
    let wave_src = *state.wave_source.read().await;
    let weights_snap = state.wave_weights.read().await.clone();
    let (prev_hist_set, start_epoch): (std::collections::HashSet<String>, u64) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.export_wave_history().into_iter().collect(),
            reg.yandex.auth_epoch(),
        )
    };
    let fetch_started = std::time::Instant::now();
    let mut retry_count: u8 = 0;
    let mut recovery_reason: Option<String> = None;
    let (mut more, mut raw_more) = match crate::providers::ProviderRegistry::fetch_wave_batch_lockfree_with_raw(
        &state.registry,
        wave_src,
        &exclude_ids,
        ym_seed.as_deref(),
        &weights_snap,
    )
    .await
    {
        Ok(pair) => pair,
        Err(e) => {
            retry_count += 1;
            recovery_reason = Some(format!("first_fetch_err:{e}"));
            let relaxed_exclude = {
                let player = state.player.read().await;
                let mut ex: std::collections::HashSet<String> =
                    player.queue.iter().map(|t| t.id.clone()).collect();
                let vault = state.vault.read().await;
                ex.extend(vault.data.disliked_ids.iter().cloned());
                ex
            };
            match crate::providers::ProviderRegistry::fetch_wave_batch_lockfree_with_raw(
                &state.registry,
                wave_src,
                &relaxed_exclude,
                ym_seed.as_deref(),
                &weights_snap,
            )
            .await
            {
                Ok(pair) => {
                    exclude_ids = relaxed_exclude;
                    pair
                }
                Err(e2) => {
                    if !at_boundary {
                        let now_ms_val = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        if let Ok(mut rec) = state.wave_recorder.lock() {
                            rec.record_refill_event(crate::wave_recorder::WaveRefillEvent {
                                refill_requested_at_ms: now_ms_val,
                                refill_started_at_ms: now_ms_val,
                                refill_completed_at_ms: now_ms_val,
                                trigger_reason: "proactive_low_tail".to_string(),
                                remaining_before: 0,
                                remaining_after: 0,
                                raw_count: 0,
                                accepted_count: 0,
                                enqueued_count: 0,
                                rejection_reasons: vec![e2.to_string()],
                                retry_count,
                                session_recovery_reason: recovery_reason,
                                final_outcome: "failed".to_string(),
                                skip_reason: Some(e2.to_string()),
                            });
                        }
                        return Ok(false);
                    }
                    (Vec::new(), Vec::new())
                }
            }
        }
    };
    if at_boundary && more.is_empty() {
        // Ограниченное восстановление (до 2 дополнительных попыток с backoff + контролируемый reset_rotor)
        for attempt in 0..2 {
            retry_count += 1;
            tokio::time::sleep(std::time::Duration::from_millis(150 * (attempt as u64 + 1))).await;
            if attempt == 1 {
                recovery_reason = Some("boundary_reset_rotor".to_string());
                let mut reg = state.registry.write().await;
                if reg.yandex.auth_epoch() == start_epoch {
                    reg.yandex.reset_rotor();
                }
            } else {
                recovery_reason = Some("boundary_retry".to_string());
            }
            let relaxed_exclude = {
                let player = state.player.read().await;
                if player.queue_generation != start_gen || !player.playback_context.is_wave() {
                    return Ok(false);
                }
                let mut ex: std::collections::HashSet<String> =
                    player.queue.iter().map(|t| t.id.clone()).collect();
                let vault = state.vault.read().await;
                ex.extend(vault.data.disliked_ids.iter().cloned());
                ex
            };
            if let Ok((m2, r2)) = crate::providers::ProviderRegistry::fetch_wave_batch_lockfree_with_raw(
                &state.registry,
                wave_src,
                &relaxed_exclude,
                ym_seed.as_deref(),
                &weights_snap,
            )
            .await
            {
                if !m2.is_empty() {
                    exclude_ids = relaxed_exclude;
                    more = m2;
                    raw_more = r2;
                    break;
                }
            }
        }
    }
    let fetch_ms = fetch_started.elapsed().as_millis() as u64;

    let mut player = state.player.write().await;
    if player.queue_generation != start_gen
        || !player.playback_context.is_wave()
        || !*state.wave_active.read().await
    {
        return Ok(false);
    }
    let rev_before = player.queue_revision;
    let len_before = player.queue.len();
    let curr_idx_before = player
        .current_track
        .as_ref()
        .and_then(|c| player.queue.iter().position(|t| t.id == c.id))
        .unwrap_or(0);
    let remaining_before = len_before.saturating_sub(curr_idx_before + 1);

    let mut dups = 0u64;
    let mut accepted_for_queue = Vec::new();
    let mut rejection_reasons = Vec::new();
    let existing: std::collections::HashSet<String> =
        player.queue.iter().map(|t| t.id.clone()).collect();
    for t in &more {
        if existing.contains(&t.id) {
            dups += 1;
            rejection_reasons.push(format!("{}:in_queue", t.id));
        } else if exclude_ids.contains(&t.id) {
            dups += 1;
            rejection_reasons.push(format!("{}:excluded", t.id));
        } else {
            player.queue.push(t.clone());
            accepted_for_queue.push(t.clone());
        }
    }
    // В режиме «Моя волна» шафл отключён — треки идут строго в порядке потока
    if player.shuffle {
        player.shuffle = false;
        player.shuffle_order.clear();
        state.shuffle_bag.write().await.clear();
    }
    // Ограничим размер очереди сверху, удаляя старые пройденные треки в начале
    if player.queue.len() > 120 {
        let drain_count = player.queue.len() - 90;
        player.queue.drain(0..drain_count);
        let qe_drain = drain_count.min(player.queue_entry_ids.len());
        player.queue_entry_ids.drain(0..qe_drain);
    }
    sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
    let rev_after = player.queue_revision;
    let len_after = player.queue.len();
    let remaining_after = len_after.saturating_sub(
        player
            .current_track
            .as_ref()
            .and_then(|c| player.queue.iter().position(|t| t.id == c.id))
            .unwrap_or(0)
            + 1,
    );
    let cur_qe = player.current_queue_entry_id.clone();
    let new_qes: Vec<String> = player
        .queue_entry_ids
        .iter()
        .skip(len_after.saturating_sub(accepted_for_queue.len()))
        .cloned()
        .collect();
    drop(player);

    let now_ms_val = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if let Ok(mut rec) = state.wave_recorder.lock() {
        rec.record_queue_mutation(crate::wave_recorder::QueueMutationEvent {
            timestamp_ms: now_ms_val,
            operation: "append".to_string(),
            reason: "refill_wave_if_needed".to_string(),
            queue_revision_before: rev_before,
            queue_revision_after: rev_after,
            queue_generation: start_gen,
            current_queue_entry_id: cur_qe,
            affected_queue_entry_ids: new_qes,
            queue_length_before: len_before,
            queue_length_after: len_after,
            remaining_tracks: remaining_after,
        });
        rec.record_refill_event(crate::wave_recorder::WaveRefillEvent {
            refill_requested_at_ms: now_ms_val.saturating_sub(fetch_ms),
            refill_started_at_ms: now_ms_val.saturating_sub(fetch_ms),
            refill_completed_at_ms: now_ms_val,
            trigger_reason: if at_boundary {
                "boundary_exhausted".to_string()
            } else {
                "proactive_low_tail".to_string()
            },
            remaining_before,
            remaining_after,
            raw_count: raw_more.len(),
            accepted_count: more.len(),
            enqueued_count: accepted_for_queue.len(),
            rejection_reasons,
            retry_count,
            session_recovery_reason: recovery_reason,
            final_outcome: if accepted_for_queue.is_empty() {
                "empty".to_string()
            } else {
                "appended".to_string()
            },
            skip_reason: None,
        });
    }
    let (wg, def_len, hist_len, exported_hist) = {
        let reg = state.registry.read().await;
        let (wg, def_len, hist_len) = reg.yandex.wave_diagnostics_snapshot();
        (wg, def_len, hist_len, reg.yandex.export_wave_history())
    };
    let accepted_ids: std::collections::HashSet<String> =
        accepted_for_queue.iter().map(|t| t.id.clone()).collect();
    let skipped_set = state
        .wave_diversity
        .lock()
        .map(|d| d.skipped_ids.clone())
        .unwrap_or_default();
    let batch_for_raw = if raw_more.is_empty() { &more } else { &raw_more };
    if let Ok(mut rec) = state.wave_recorder.lock() {
        rec.record_raw_batch(
            false,
            batch_for_raw,
            &accepted_ids,
            &prev_hist_set,
            &skipped_set,
            fetch_ms,
            if at_boundary { Some(fetch_ms) } else { None },
        );
    }
    push_diversity_samples(state, batch_for_raw, &accepted_for_queue, &prev_hist_set);
    update_rotor_batch_diag(state, batch_for_raw, dups, 0, wg, def_len, hist_len);
    {
        let mut vault = state.vault.write().await;
        vault.data.wave_recent_history = exported_hist;
        let _ = vault.save();
    }
    Ok(true)
}


/// Локальные станции-кластеры: собираются из лайков и истории на устройстве,
/// без серверных рекомендаций (deep_cuts — малослушанное, fresh_drops — новинки,
/// same_artist — треки текущего артиста).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StationKind {
    DeepCuts,
    FreshDrops,
    SameArtist,
}

async fn build_station_tracks(
    state: &AppState,
    kind: StationKind,
    seed_artist: Option<String>,
) -> Result<Vec<Track>, String> {
    use rand::seq::SliceRandom;

    let vault = state.vault.read().await;
    let base: Vec<Track> = vault
        .data
        .liked_tracks
        .iter()
        .filter(|t| !vault.data.disliked_ids.contains(&t.id))
        .cloned()
        .collect();
    drop(vault);
    let history_ids: std::collections::HashSet<String> = state
        .play_history
        .read()
        .await
        .iter()
        .map(|t| t.id.clone())
        .collect();

    let mut rng = rand::thread_rng();
    let year_now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 31_557_600)
        .unwrap_or(56)
        + 1970;

    match kind {
        StationKind::DeepCuts => {
            let mut cuts: Vec<Track> = base
                .iter()
                .filter(|t| !history_ids.contains(&t.id))
                .cloned()
                .collect();
            if cuts.len() < 10 {
                // свежей истории мало — играем лайки целиком
                cuts = base;
            }
            cuts.shuffle(&mut rng);
            cuts.truncate(40);
            Ok(cuts)
        }
        StationKind::FreshDrops => {
            let mut fresh: Vec<Track> = base
                .into_iter()
                .filter(|t| t.release_year.map(|y| y as u64 >= year_now - 1).unwrap_or(false))
                .collect();
            fresh.sort_by(|a, b| b.release_year.unwrap_or(0).cmp(&a.release_year.unwrap_or(0)));
            fresh.truncate(40);
            Ok(fresh)
        }
        StationKind::SameArtist => {
            let Some(artist) = seed_artist.filter(|a| !a.trim().is_empty()) else {
                return Err("Нет текущего трека — станция «Этот артист» недоступна".into());
            };
            let lower = artist.to_lowercase();
            let mut same: Vec<Track> = base
                .into_iter()
                .filter(|t| t.artist.to_lowercase() == lower)
                .collect();
            same.shuffle(&mut rng);
            same.truncate(40);
            Ok(same)
        }
    }
}

/// Запуск локальной станции: собирает очередь из лайков/истории и играет.
/// Сброс восстановленной сессии (переключатель «Восстанавливать после перезапуска» выключен)
#[tauri::command]
pub async fn clear_restored_session(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let mut player = state.player.write().await;
    player.current_track = None;
    player.queue = Vec::new();
    player.position_sec = 0;
    player.is_playing = false;
    *state.wave_active.write().await = false;
    {
        let mut vault = state.vault.write().await;
        vault.data.last_track = None;
        vault.data.last_queue = Vec::new();
        vault.data.last_position_sec = None;
        vault.data.wave_active = false;
        let _ = vault.save();
    }
    Ok(player.clone())
}

#[tauri::command]
pub async fn wave_setting_groups(state: State<'_, AppState>) -> Result<serde_json::Value, String> {    let registry = state.registry.read().await;
    registry
        .yandex
        .fetch_wave_setting_groups()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_wave_settings(
    state: State<'_, AppState>,
    seeds: Vec<String>,
) -> Result<(), String> {
    let mut registry = state.registry.write().await;
    registry.yandex.set_wave_tuned_seeds(seeds);
    Ok(())
}

#[tauri::command]
pub async fn start_station(
    state: State<'_, AppState>,
    kind: StationKind,
) -> Result<PlayerState, String> {
    ensure_sc_token_fresh(&state).await;
    let seed_artist = state
        .player
        .read()
        .await
        .current_track
        .as_ref()
        .map(|t| t.artist.clone());
    let tracks = build_station_tracks(&state, kind, seed_artist).await?;
    if tracks.is_empty() {
        return Err("Для этой станции пока нет треков".into());
    }
    let first = tracks[0].clone();
    let station_ctx = crate::models::PlaybackContext::WaveStation {
        tag: format!("{kind:?}").to_lowercase(),
        title: "Станция".to_string(),
    };
    play_track_inner(&state, first, Some(tracks), false, Some(station_ctx)).await
}

/// Фоновый top-up очереди волны: зовётся фронтендом заранее (когда впереди ≤3
/// треков), чтобы генерация рекомендаций не блокировала переход в момент,
/// когда очередь уже кончилась.
#[tauri::command]
pub async fn top_up_wave(state: State<'_, AppState>) -> Result<PlayerState, String> {
    ensure_sc_token_fresh(&state).await;
    refill_wave_if_needed(&state).await?;
    let player = state.player.read().await;
    Ok(player.clone())
}

#[tauri::command]
pub async fn next_track(
    state: State<'_, AppState>,
    manual: Option<bool>,
) -> Result<PlayerState, String> {
    // Если пользователь нажал «Назад» — «Вперёд» (только вручную!) возвращает его
    // по forward_history. Автопереход по окончании трека историю не трогает,
    // иначе после единичного «Назад» плеер навсегда откатывался бы назад.
    if manual.unwrap_or(false) {
        let fwd_track = { state.forward_history.write().await.pop() };
        if let Some(fwd) = fwd_track {
            if let Some(curr) = state.player.read().await.current_track.clone() {
                let mut hist = state.play_history.write().await;
                if hist.last().map(|t| &t.id) != Some(&curr.id) {
                    hist.push(curr);
                    if hist.len() > 100 {
                        hist.remove(0);
                    }
                }
            }
            return play_track_inner(&state, fwd, None, false, None).await;
        }
    }

    // Быстрый неблокирующий путь: если следующий трек уже есть в очереди,
    // переключаемся мгновенно без ожидания сетевого refill_wave_if_needed.
    let wave_on = *state.wave_active.read().await;
    if !wave_on {
        let (account_key, account_epoch, yandex_quality) = {
            let reg = state.registry.read().await;
            (
                reg.yandex.account_scope(),
                reg.yandex.auth_epoch(),
                reg.yandex.quality(),
            )
        };
        let hist = state.play_history.read().await.clone();
        let persistent_hist = {
            let vault = state.vault.read().await;
            vault.data.recent_history_by_account.get(&account_key).cloned()
        };
        let effects_cfg = state.effects.read().await.clone();
        let mut maybe_next_track: Option<Track> = None;
        let mut outgoing_for_bg_analysis: Option<Track> = None;
        let mut ended_queue = false;
        let mut rollback_snap: Option<(
            PlayerState,
            Option<flowly_core::smart_queue::timeline::PlaybackTimeline>,
            Vec<Track>,
            u64,
        )> = None;
        {
            let mut player = state.player.write().await;
            if player.queue.is_empty() {
                return Ok(player.clone());
            }
            let mut tl_guard = state.timeline.write().await;
            if let Some(ref mut tl) = *tl_guard {
                let player_snap = player.clone();
                let tl_snap = Some(tl.clone());
                let hist_snap = state.play_history.read().await.clone();
                tl.repeat_mode = crate::smart_timeline::to_timeline_repeat(player.repeat);
                let finished = !manual.unwrap_or(false);
                if let Some(next_entry) = tl.next(finished).cloned() {
                    if let Some(cur) = player.current_track.clone() {
                        outgoing_for_bg_analysis = Some(cur.clone());
                        let mut h = state.play_history.write().await;
                        if h.last().map(|t| &t.id) != Some(&cur.id) {
                            h.push(cur);
                            if h.len() > 100 {
                                h.remove(0);
                            }
                        }
                    }
                    let diag = crate::smart_timeline::apply_smart_mix_on_timeline_with_history(
                        tl,
                        &player,
                        &hist,
                        persistent_hist.as_ref(),
                        &state.analysis_v2,
                        &effects_cfg,
                        account_epoch,
                    );
                    crate::smart_timeline::sync_player_from_timeline(
                        &mut player,
                        tl,
                        &state.queue_entry_seq,
                    );
                    if let Some(mut d) = diag {
                        d.queue_revision = player.queue_revision;
                        crate::smart_timeline::record_smart_mix_decision(
                            &state.diagnostics_recorders,
                            &player,
                            tl.unshuffled_entries.len(),
                            &d,
                        );
                        if let Ok(mut slot) = state.smart_queue_diag.lock() {
                            *slot = Some(d);
                        }
                    }
                    maybe_next_track = player
                        .queue
                        .iter()
                        .find(|t| t.id == next_entry.track_id)
                        .cloned();
                    if maybe_next_track.is_some() {
                        rollback_snap = Some((player_snap, tl_snap, hist_snap, player.queue_revision));
                    }
                } else {
                    player.is_playing = false;
                    ended_queue = true;
                }
            }
        }
        if let Some(out_tr) = outgoing_for_bg_analysis {
            let (bg_scope, bg_q, bg_epoch) = match out_tr.source {
                SourceKind::Yandex => (account_key.as_str(), yandex_quality, account_epoch),
                SourceKind::SoundCloud => ("sc", 0, 0),
                SourceKind::Local => ("local", 0, 0),
            };
            let _ = state.analysis_v2.schedule_or_get(
                out_tr,
                crate::analysis_v2::AnalysisPriority::Background,
                &state.track_cache,
                bg_scope,
                bg_q,
                bg_epoch,
            );
        }
        if ended_queue {
            return Ok(state.player.read().await.clone());
        }
        if let Some(next_item) = maybe_next_track {
            let res = play_track_inner(&state, next_item.clone(), None, false, None).await;
            let should_rollback = match &res {
                Err(_) => true,
                Ok(st) => st.current_track.as_ref().map(|t| t.id.as_str()) != Some(next_item.id.as_str()),
            };
            if should_rollback {
                if let Some((player_snap, tl_snap, hist_snap, mutated_rev)) = rollback_snap {
                    let mut p = state.player.write().await;
                    if p.queue_revision == mutated_rev {
                        *p = player_snap;
                        *state.timeline.write().await = tl_snap;
                        *state.play_history.write().await = hist_snap;
                    }
                }
                if let Ok(_) = res {
                    return Ok(state.player.read().await.clone());
                }
            }
            return res;
        }
    }

    if !manual.unwrap_or(false) && {
        let player = state.player.read().await;
        player.repeat == RepeatMode::One && player.current_track.is_some()
    } {
        let curr = state.player.read().await.current_track.clone();
        if let Some(track) = curr {
            return play_track_inner(&state, track, None, false, None).await;
        }
    }

    let immediate_next = {
        let mut player = state.player.write().await;
        if player.queue.is_empty() {
            return Ok(player.clone());
        }
        let curr_id = player.current_track.as_ref().map(|c| c.id.clone());
        let curr_idx = curr_id
            .as_ref()
            .and_then(|id| player.queue.iter().position(|t| &t.id == id));
        if player.shuffle && !wave_on && player.queue.len() > 1 {
            None
        } else {
            let picked = pick_next_index_no_shuffle(curr_idx, player.queue.len(), player.repeat, wave_on)
                .map(|idx| player.queue[idx].clone());
            if let Some(ref next_item) = picked {
                if let Some(curr) = player.current_track.clone() {
                    let mut hist = state.play_history.write().await;
                    if hist.last().map(|t| &t.id) != Some(&curr.id) {
                        hist.push(curr);
                        if hist.len() > 100 {
                            hist.remove(0);
                        }
                    }
                }
                player.current_track = Some(next_item.clone());
            }
            picked
        }
    };

    if let Some(next_item) = immediate_next {
        let first_err = match play_track_inner(&state, next_item.clone(), None, false, None).await {
            Ok(st) => return Ok(st),
            Err(e) => e,
        };
        let wave_on = *state.wave_active.read().await;
        if !wave_on {
            return Err(first_err);
        }
        // В Моей волне при сбое одного трека пробуем до 2 следующих в очереди, не останавливая волну
        let mut last_err = first_err;
        let mut failed_id = next_item.id;
        for _ in 0..2 {
            let candidate = {
                let player = state.player.read().await;
                let failed_idx = player.queue.iter().position(|t| t.id == failed_id);
                pick_next_index_no_shuffle(failed_idx, player.queue.len(), player.repeat, true)
                    .map(|idx| player.queue[idx].clone())
            };
            let Some(cand) = candidate else {
                break;
            };
            if cand.id == failed_id {
                break;
            }
            failed_id = cand.id.clone();
            match play_track_inner(&state, cand, None, false, None).await {
                Ok(st) => return Ok(st),
                Err(e) => last_err = e,
            }
        }
        return Err(last_err);
    }

    // Если дошли до конца очереди Волны (или шафл), подкачиваем следующий батч и продолжаем
    refill_wave_if_needed(&state).await?;
    let next_item = {
        let mut player = state.player.write().await;
        if player.queue.is_empty() {
            return Ok(player.clone());
        }
        if let Some(curr) = player.current_track.clone() {
            let mut hist = state.play_history.write().await;
            if hist.last().map(|t| &t.id) != Some(&curr.id) {
                hist.push(curr);
                if hist.len() > 100 {
                    hist.remove(0);
                }
            }
        }
        let curr_id = player.current_track.as_ref().map(|c| c.id.clone());
        let curr_idx = curr_id
            .as_ref()
            .and_then(|id| player.queue.iter().position(|t| &t.id == id));

        let wave_on = *state.wave_active.read().await;
        if player.shuffle && !wave_on && player.queue.len() > 1 {
            let hist = state.play_history.read().await.clone();
            let mut bag = state.shuffle_bag.write().await;
            // Удаляем из мешка id, которых больше нет в очереди или которые равны текущему треку
            let queue_ids: std::collections::HashSet<&str> =
                player.queue.iter().map(|t| t.id.as_str()).collect();
            bag.retain(|id| queue_ids.contains(id.as_str()) && curr_id.as_deref() != Some(id.as_str()));

            if bag.is_empty() {
                *bag = build_shuffle_bag(&player.queue, player.current_track.as_ref(), &hist);
            }

            let picked_id = bag.pop();
            player.shuffle_order = bag.iter().rev().cloned().collect();
            // Очередь = [выбранный] + остаток цепочки: «Далее» отражает реальный порядок шафла
            sync_queue_to_shuffle_chain(&mut player.queue, &bag, picked_id.as_deref());
            picked_id
                .and_then(|pid| player.queue.iter().find(|t| t.id == pid).cloned())
                .unwrap_or_else(|| player.queue[0].clone())
        } else {
            let Some(next_idx) = pick_next_index_no_shuffle(
                curr_idx,
                player.queue.len(),
                player.repeat,
                wave_on,
            ) else {
                // Обычная очередь не превращается автоматически в Мою волну после окончания;
                // при исчерпании батча/ошибке сети в волне также останавливаемся без зацикливания.
                player.is_playing = false;
                return Ok(player.clone());
            };
            player.queue[next_idx].clone()
        }
    };
    play_track_inner(&state, next_item, None, false, None).await
}

#[tauri::command]
pub async fn prev_track(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let wave_on = *state.wave_active.read().await;
    if !wave_on {
        let mut prev_from_tl: Option<Track> = None;
        let mut rollback_snap: Option<(
            PlayerState,
            Option<flowly_core::smart_queue::timeline::PlaybackTimeline>,
            u64,
        )> = None;
        {
            let mut player = state.player.write().await;
            let mut tl_guard = state.timeline.write().await;
            if let Some(ref mut tl) = *tl_guard {
                let player_snap = player.clone();
                let tl_snap = Some(tl.clone());
                if let Some(prev_entry) = tl.previous().cloned() {
                    crate::smart_timeline::sync_player_from_timeline(
                        &mut player,
                        tl,
                        &state.queue_entry_seq,
                    );
                    prev_from_tl = player
                        .queue
                        .iter()
                        .find(|t| t.id == prev_entry.track_id)
                        .cloned();
                    if prev_from_tl.is_some() {
                        rollback_snap = Some((player_snap, tl_snap, player.queue_revision));
                    }
                }
            }
        }
        if let Some(prev) = prev_from_tl {
            let res = play_track_inner(&state, prev.clone(), None, false, None).await;
            let should_rollback = match &res {
                Err(_) => true,
                Ok(st) => st.current_track.as_ref().map(|t| t.id.as_str()) != Some(prev.id.as_str()),
            };
            if should_rollback {
                if let Some((player_snap, tl_snap, mutated_rev)) = rollback_snap {
                    let mut p = state.player.write().await;
                    if p.queue_revision == mutated_rev {
                        *p = player_snap;
                        *state.timeline.write().await = tl_snap;
                    }
                }
                if res.is_ok() {
                    return Ok(state.player.read().await.clone());
                }
            }
            return res;
        }
    }

    let prev_from_hist = { state.play_history.write().await.pop() };
    if let Some(prev) = prev_from_hist {
        if let Some(curr) = state.player.read().await.current_track.clone() {
            let mut fwd = state.forward_history.write().await;
            if fwd.last().map(|t| &t.id) != Some(&curr.id) {
                fwd.push(curr);
                if fwd.len() > 100 {
                    fwd.remove(0);
                }
            }
        }
        return play_track_inner(&state, prev, None, false, None).await;
    }

    let prev_item = {
        let player = state.player.read().await;
        if player.queue.is_empty() {
            return Ok(player.clone());
        }
        let curr_idx = player
            .current_track
            .as_ref()
            .and_then(|curr| player.queue.iter().position(|t| t.id == curr.id));

        let prev_idx = match curr_idx {
            Some(i) => {
                if i == 0 {
                    player.queue.len() - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        player.queue[prev_idx].clone()
    };
    play_track_inner(&state, prev_item, None, false, None).await
}

#[tauri::command]
pub async fn seek_to(state: State<'_, AppState>, position_sec: u32) -> Result<u32, String> {
    let mut player = state.player.write().await;
    if let Some(duration) = player.current_track.as_ref().map(|t| t.duration) {
        player.position_sec = position_sec.min(duration);
    }
    let pos = player.position_sec;
    let snapshot_for_rpc = player.clone();
    drop(player);
    {
        let mut vault = state.vault.write().await;
        vault.data.last_position_sec = Some(pos);
        let _ = vault.save();
    }
    state.discord_rpc.update_from_player(&snapshot_for_rpc);
    Ok(pos)
}

#[tauri::command]
pub async fn set_volume(state: State<'_, AppState>, volume: u8) -> Result<(), String> {
    let clamped = volume.min(100);
    {
        let mut player = state.player.write().await;
        player.volume = clamped;
    }
    {
        let mut vault = state.vault.write().await;
        vault.data.volume = Some(clamped);
        let _ = vault.save();
    }
    Ok(())
}

#[tauri::command]
pub async fn toggle_shuffle(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let next_mode = {
        let player = state.player.read().await;
        if player.order_mode == crate::models::PlaybackOrderMode::Original {
            crate::models::PlaybackOrderMode::Shuffle
        } else {
            crate::models::PlaybackOrderMode::Original
        }
    };
    crate::smart_timeline::apply_order_mode(&state, next_mode).await
}

#[tauri::command]
pub async fn set_playback_order_mode(
    state: State<'_, AppState>,
    mode: crate::models::PlaybackOrderMode,
) -> Result<PlayerState, String> {
    crate::smart_timeline::apply_order_mode(&state, mode).await
}

#[tauri::command]
pub async fn append_queue_tracks(
    state: State<'_, AppState>,
    tracks: Vec<Track>,
    expected_generation: Option<u64>,
) -> Result<PlayerState, String> {
    crate::smart_timeline::append_partial_collection_tracks(&state, tracks, expected_generation).await
}

#[tauri::command]
pub async fn protect_next_queue_entry(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(ref mut tl) = *state.timeline.write().await {
        tl.protect_next_entry();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_smart_queue_diagnostics(
    state: State<'_, AppState>,
) -> Result<Option<crate::player::SmartQueueDiagnostics>, String> {
    Ok(state
        .smart_queue_diag
        .lock()
        .ok()
        .and_then(|g| g.clone()))
}

#[tauri::command]
pub async fn update_queue(
    state: State<'_, AppState>,
    queue: Vec<Track>,
) -> Result<PlayerState, String> {
    let wave_on = *state.wave_active.read().await;
    let (account_key, _account_epoch) = {
        let reg = state.registry.read().await;
        (reg.yandex.account_scope(), reg.yandex.auth_epoch())
    };

    let (snapshot, tl_to_save) = {
        let mut player = state.player.write().await;
        player.queue = queue;
        if player.queue.is_empty() {
            player.current_track = None;
            player.current_queue_entry_id = None;
            player.is_playing = false;
        } else if let Some(ref cur) = player.current_track {
            if !player.queue.iter().any(|t| t.id == cur.id) {
                if wave_on {
                    player.current_queue_entry_id = None;
                } else {
                    player.current_track = None;
                    player.current_queue_entry_id = None;
                    player.is_playing = false;
                }
            }
        }
        if !wave_on {
            let ids: Vec<String> = player.queue.iter().map(|t| t.id.clone()).collect();
            let cur_id = player.current_track.as_ref().map(|t| t.id.clone());
            let mut tl_guard = state.timeline.write().await;
            if player.queue.is_empty() {
                *tl_guard = None;
                sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
            } else if let Some(ref mut tl) = *tl_guard {
                tl.repeat_mode = crate::smart_timeline::to_timeline_repeat(player.repeat);
                tl.reconcile_queue_order(&ids, cur_id.as_deref());
                crate::smart_timeline::sync_player_from_timeline(
                    &mut player,
                    tl,
                    &state.queue_entry_seq,
                );
            } else {
                let mut tl = flowly_core::smart_queue::timeline::PlaybackTimeline::new(
                    account_key,
                    &ids,
                    crate::smart_timeline::to_timeline_order(player.order_mode),
                    crate::smart_timeline::make_seed(player.queue_revision),
                );
                tl.repeat_mode = crate::smart_timeline::to_timeline_repeat(player.repeat);
                if let Some(ref cur) = cur_id {
                    let _ = tl.jump_to_track_id(cur);
                }
                crate::smart_timeline::sync_player_from_timeline(
                    &mut player,
                    &tl,
                    &state.queue_entry_seq,
                );
                *tl_guard = Some(tl);
            }
        } else {
            sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
        }
        (player.clone(), state.timeline.read().await.clone())
    };
    {
        let mut vault = state.vault.write().await;
        vault.data.last_queue = snapshot.queue.iter().take(2500).cloned().collect();
        if !wave_on {
            vault.data.timeline_state = tl_to_save;
        }
        let _ = vault.save();
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn cycle_repeat(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let snapshot = {
        let mut player = state.player.write().await;
        player.repeat = match player.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        if let Some(ref mut tl) = *state.timeline.write().await {
            tl.repeat_mode = crate::smart_timeline::to_timeline_repeat(player.repeat);
        }
        player.clone()
    };
    {
        let mut vault = state.vault.write().await;
        vault.data.repeat = Some(snapshot.repeat);
        let _ = vault.save();
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn get_sources_status(state: State<'_, AppState>) -> Result<Vec<SourceStatus>, String> {
    let registry = state.registry.read().await;
    Ok(registry.all_statuses())
}

#[tauri::command]
pub async fn update_source_proxy(
    state: State<'_, AppState>,
    source: SourceKind,
    config: ProxyConfig,
) -> Result<Vec<SourceStatus>, String> {
    {
        let mut vault = state.vault.write().await;
        vault.data.proxies.insert(source, config.clone());
        let _ = vault.save();
    }
    let mut registry = state.registry.write().await;
    registry
        .update_proxy(source, config)
        .map_err(|e| e.to_string())?;
    Ok(registry.all_statuses())
}

#[tauri::command]
pub async fn test_source_connection(
    state: State<'_, AppState>,
    source: SourceKind,
) -> Result<SourceStatus, String> {
    let mut registry = state.registry.write().await;
    Ok(registry.test_connection(source).await)
}

#[tauri::command]
pub async fn connect_yandex(
    state: State<'_, AppState>,
    token: String,
) -> Result<Vec<SourceStatus>, String> {
    let raw = token.trim();
    // Если пользователь скопировал всю ссылку из адресной строки после OAuth
    let clean_token = if let Some(pos) = raw.find("access_token=") {
        let after = &raw[pos + "access_token=".len()..];
        after.split(&['&', '#'][..]).next().unwrap_or("").trim().to_string()
    } else {
        raw.to_string()
    };

    if clean_token.is_empty() {
        return Err("Вставьте OAuth-токен или скопированную ссылку после авторизации".into());
    }

    let account = {
        let mut registry = state.registry.write().await;
        let (name, _uid) = registry
            .yandex
            .verify_and_fetch_account(&clean_token)
            .await
            .map_err(|e| e.to_string())?;
        name
    };

    {
        let mut vault = state.vault.write().await;
        vault.data.yandex_token = Some(clean_token.clone());
        vault.data.yandex_account = Some(account);
        vault.save()?;
        *state.lyrics_token.write().await = Some(clean_token);
    }

    let registry = state.registry.read().await;
    Ok(registry.all_statuses())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundCloudPollResult {
    pub status: crate::auth::SoundCloudOAuthStatus,
    pub sources: Option<Vec<SourceStatus>>,
}

fn generate_sc_session_id() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let bytes: [u8; 16] = rng.gen();
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn generate_pkce_pair() -> (String, String) {
    use base64::Engine;
    use rand::Rng;
    use sha2::{Digest, Sha256};
    let mut rng = rand::thread_rng();
    let bytes: [u8; 32] = rng.gen();
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

#[tauri::command]
pub async fn start_soundcloud_oauth(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    relay_url: Option<String>,
) -> Result<crate::auth::SoundCloudOAuthStatus, String> {
    use tauri_plugin_opener::OpenerExt;

    let explicit_relay = relay_url
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty());
    let stored_relay = {
        let vault = state.vault.read().await;
        vault.data.soundcloud_oauth_relay.clone()
    };
    let default_relay = option_env!("FLOWLY_SC_OAUTH_URL")
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://flowly-sc-oauth.demashein.workers.dev".to_string());

    let relay = explicit_relay
        .clone()
        .or(stored_relay)
        .unwrap_or(default_relay);

    if !relay.starts_with("https://") && !relay.starts_with("http://") {
        return Err("Некорректный URL OAuth-ретранслятора (нужен https:// или http://)".to_string());
    }

    if let Some(ref r) = explicit_relay {
        let mut vault = state.vault.write().await;
        vault.data.soundcloud_oauth_relay = Some(r.clone());
        let _ = vault.save();
    }

    let session_id = generate_sc_session_id();
    let (code_verifier, code_challenge) = generate_pkce_pair();

    let auth_url = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("session_id", &session_id);
        ser.append_pair("code_challenge", &code_challenge);
        format!("{}/auth/start?{}", relay, ser.finish())
    };

    let status_snapshot = {
        let mut oauth = state.sc_oauth.write().await;
        oauth.session_id = Some(session_id);
        oauth.code_verifier = Some(code_verifier);
        oauth.relay_url = Some(relay);
        oauth.pending = true;
        oauth.authenticated = false;
        oauth.account_name = None;
        oauth.auth_url = Some(auth_url.clone());
        oauth.error = None;
        oauth.to_status()
    };

    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|e| format!("Не удалось открыть системный браузер: {}", e))?;

    Ok(status_snapshot)
}

#[tauri::command]
pub async fn poll_soundcloud_oauth(
    state: State<'_, AppState>,
) -> Result<SoundCloudPollResult, String> {
    let (pending, session_id, code_verifier, relay_url) = {
        let guard = state.sc_oauth.read().await;
        (
            guard.pending,
            guard.session_id.clone(),
            guard.code_verifier.clone(),
            guard.relay_url.clone(),
        )
    };

    if pending {
        if let (Some(sid), Some(verifier), Some(relay)) = (session_id, code_verifier, relay_url) {
            let poll_url = {
                let mut ser = url::form_urlencoded::Serializer::new(String::new());
                ser.append_pair("session_id", &sid);
                ser.append_pair("code_verifier", &verifier);
                format!("{}/session?{}", relay, ser.finish())
            };

            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(6))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());

            if let Ok(resp) = client.get(&poll_url).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    match json["status"].as_str() {
                        Some("ok") => {
                            if let Some(tok) = json["access_token"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                            {
                                let refresh_token = json["refresh_token"]
                                    .as_str()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(String::from);
                                let expires_in = json["expires_in"].as_u64().unwrap_or(3600);
                                let worker_username = json["username"]
                                    .as_str()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(String::from);

                                let verify_res = {
                                    let mut reg = state.registry.write().await;
                                    match reg
                                        .soundcloud
                                        .verify_credentials(Some(tok.clone()), None)
                                        .await
                                    {
                                        Ok(acc) => {
                                            if acc == "SoundCloud User" {
                                                if let Some(uname) = worker_username {
                                                    reg.soundcloud.set_credentials(
                                                        Some(tok.clone()),
                                                        None,
                                                        Some(uname.clone()),
                                                    );
                                                    Ok(uname)
                                                } else {
                                                    Ok(acc)
                                                }
                                            } else {
                                                Ok(acc)
                                            }
                                        }
                                        Err(e) => {
                                            if let Some(uname) = worker_username {
                                                reg.soundcloud.set_credentials(
                                                    Some(tok.clone()),
                                                    None,
                                                    Some(uname.clone()),
                                                );
                                                Ok(uname)
                                            } else {
                                                Err(e)
                                            }
                                        }
                                    }
                                };
                                match verify_res {
                                    Ok(account) => {
                                        {
                                            let mut vault = state.vault.write().await;
                                            vault.data.soundcloud_token = Some(tok);
                                            vault.data.soundcloud_refresh_token = refresh_token;
                                            vault.data.soundcloud_token_expires_at = Some(
                                                std::time::SystemTime::now()
                                                    .duration_since(std::time::UNIX_EPOCH)
                                                    .map(|d| d.as_secs())
                                                    .unwrap_or(0)
                                                    + expires_in,
                                            );
                                            vault.data.soundcloud_account = Some(account.clone());
                                            vault.data.soundcloud_session_id = Some(sid.clone());
                                            let _ = vault.save();
                                        }
                                        let mut guard = state.sc_oauth.write().await;
                                        guard.pending = false;
                                        guard.authenticated = true;
                                        guard.account_name = Some(account);
                                        guard.code_verifier = None;
                                        guard.error = None;
                                    }
                                    Err(e) => {
                                        let mut guard = state.sc_oauth.write().await;
                                        guard.pending = false;
                                        guard.authenticated = false;
                                        guard.code_verifier = None;
                                        guard.error = Some(e.to_string());
                                    }
                                }
                            }
                        }
                        Some("error") => {
                            let err = json["error"]
                                .as_str()
                                .unwrap_or("Ошибка авторизации SoundCloud")
                                .to_string();
                            let mut guard = state.sc_oauth.write().await;
                            guard.pending = false;
                            guard.code_verifier = None;
                            guard.error = Some(err);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let status = state.sc_oauth.read().await.to_status();
    let sources = if status.authenticated {
        Some(state.registry.read().await.all_statuses())
    } else {
        None
    };
    Ok(SoundCloudPollResult { status, sources })
}

#[tauri::command]
pub async fn set_soundcloud_profile(
    state: State<'_, AppState>,
    profile: String,
) -> Result<Vec<SourceStatus>, String> {
    let raw = profile.trim();
    let slug = raw
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(raw)
        .trim()
        .to_string();
    if slug.is_empty() {
        return Err("Укажите ник или ссылку на профиль SoundCloud".to_string());
    }
    {
        let mut vault = state.vault.write().await;
        vault.data.soundcloud_account = Some(slug.clone());
        let _ = vault.save();
    }
    let mut reg = state.registry.write().await;
    let (tok, cid) = {
        let v = state.vault.read().await;
        (v.data.soundcloud_token.clone(), v.data.soundcloud_client_id.clone())
    };
    reg.soundcloud.set_credentials(tok, cid, Some(slug));
    Ok(reg.all_statuses())
}

#[tauri::command]
pub async fn cancel_soundcloud_oauth(
    state: State<'_, AppState>,
) -> Result<crate::auth::SoundCloudOAuthStatus, String> {
    let mut oauth = state.sc_oauth.write().await;
    oauth.pending = false;
    oauth.code_verifier = None;
    oauth.auth_url = None;
    oauth.error = None;
    Ok(oauth.to_status())
}

#[tauri::command]
pub async fn connect_soundcloud(
    state: State<'_, AppState>,
    oauth_token: Option<String>,
    client_id: Option<String>,
) -> Result<Vec<SourceStatus>, String> {
    let tok = oauth_token.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let cid = client_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    let account = {
        let mut registry = state.registry.write().await;
        registry
            .soundcloud
            .verify_credentials(tok.clone(), cid.clone())
            .await
            .map_err(|e| e.to_string())?
    };

    let sid = generate_sc_session_id();
    {
        let mut vault = state.vault.write().await;
        vault.data.soundcloud_token = tok;
        vault.data.soundcloud_client_id = cid;
        vault.data.soundcloud_account = Some(account.clone());
        vault.data.soundcloud_session_id = Some(sid.clone());
        vault.save()?;
    }
    {
        let mut oauth = state.sc_oauth.write().await;
        oauth.session_id = Some(sid);
        oauth.pending = false;
        oauth.authenticated = true;
        oauth.account_name = Some(account);
        oauth.auth_url = None;
        oauth.error = None;
    }

    let registry = state.registry.read().await;
    Ok(registry.all_statuses())
}

#[tauri::command]
pub async fn disconnect_source(
    state: State<'_, AppState>,
    source: SourceKind,
) -> Result<Vec<SourceStatus>, String> {
    {
        let mut vault = state.vault.write().await;
        match source {
            SourceKind::Yandex => {
                vault.data.yandex_token = None;
                vault.data.yandex_account = None;
            }
            SourceKind::SoundCloud => {
                vault.data.soundcloud_token = None;
                vault.data.soundcloud_client_id = None;
                vault.data.soundcloud_account = None;
                vault.data.soundcloud_session_id = None;
            }
            SourceKind::Local => {}
        }
        vault.save()?;
    }

    if source == SourceKind::SoundCloud {
        let mut oauth = state.sc_oauth.write().await;
        oauth.session_id = None;
        oauth.pending = false;
        oauth.authenticated = false;
        oauth.account_name = None;
        oauth.auth_url = None;
        oauth.error = None;
    }

    {
        let mut player = state.player.write().await;
        player.queue_generation = player.queue_generation.wrapping_add(1);
        player.playback_context = crate::models::PlaybackContext::Neutral;
    }
    *state.wave_active.write().await = false;

    let mut registry = state.registry.write().await;
    match source {
        SourceKind::Yandex => {
            registry.yandex.set_credentials(None, None, None);
            *state.lyrics_token.write().await = None;
        }
        SourceKind::SoundCloud => registry.soundcloud.set_credentials(None, None, None),
        SourceKind::Local => {}
    }

    Ok(registry.all_statuses())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCollectionStatus {
    pub playlists: Vec<Playlist>,
    pub is_partial: bool,
    pub loaded_count: usize,
    pub expected_total: Option<usize>,
    pub failed_batches: usize,
}

#[tauri::command]
pub async fn get_all_playlists_status(
    state: State<'_, AppState>,
) -> Result<PlaylistCollectionStatus, String> {
    ensure_sc_token_fresh(&state).await;
    let local = {
        let vault = state.vault.read().await;
        vault.data.local_playlists.clone()
    };
    let (mut remote, is_partial, loaded_count, expected_total, failed_batches) = {
        let mut registry = state.registry.write().await;
        registry.fetch_remote_playlists_with_status().await
    };
    let mut playlists = local;
    playlists.append(&mut remote);
    Ok(PlaylistCollectionStatus {
        playlists,
        is_partial,
        loaded_count,
        expected_total,
        failed_batches,
    })
}

#[tauri::command]
pub async fn get_all_playlists(state: State<'_, AppState>) -> Result<Vec<Playlist>, String> {
    Ok(get_all_playlists_status(state).await?.playlists)
}

#[tauri::command]
pub async fn create_local_playlist(
    state: State<'_, AppState>,
    title: String,
    description: Option<String>,
) -> Result<Vec<Playlist>, String> {
    let clean = title.trim().to_string();
    if clean.is_empty() {
        return Err("Введите название плейлиста".into());
    }
    {
        let mut vault = state.vault.write().await;
        let id = format!(
            "local-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        vault.data.local_playlists.push(Playlist {
            id,
            title: clean,
            description,
            source: None,
            is_local: true,
            artwork: None,
            tracks: Vec::new(),
        });
        vault.save()?;
    }
    get_all_playlists(state).await
}

#[tauri::command]
pub async fn add_track_to_playlist(
    state: State<'_, AppState>,
    playlist_id: String,
    track: Track,
) -> Result<Vec<Playlist>, String> {
    {
        let mut vault = state.vault.write().await;
        if let Some(pl) = vault
            .data
            .local_playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
        {
            if !pl.tracks.iter().any(|t| t.id == track.id) {
                if pl.artwork.is_none() {
                    pl.artwork = Some(track.artwork.clone());
                }
                pl.tracks.push(track);
            }
            vault.save()?;
        }
    }
    get_all_playlists(state).await
}

#[tauri::command]
pub async fn remove_track_from_playlist(
    state: State<'_, AppState>,
    playlist_id: String,
    track_id: String,
) -> Result<Vec<Playlist>, String> {
    {
        let mut vault = state.vault.write().await;
        if let Some(pl) = vault
            .data
            .local_playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
        {
            pl.tracks.retain(|t| t.id != track_id);
            vault.save()?;
        }
    }
    get_all_playlists(state).await
}

#[tauri::command]
pub async fn get_audio_effects(state: State<'_, AppState>) -> Result<AudioEffectsConfig, String> {
    let effects = state.effects.read().await;
    Ok(effects.clone())
}

#[tauri::command]
pub async fn update_audio_effects(
    state: State<'_, AppState>,
    config: AudioEffectsConfig,
) -> Result<AudioEffectsConfig, String> {
    {
        let mut vault = state.vault.write().await;
        vault.data.effects = Some(config.clone());
        let _ = vault.save();
    }
    let mut effects = state.effects.write().await;
    *effects = config;
    Ok(effects.clone())
}

#[tauri::command]
pub async fn get_liked_ids(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let vault = state.vault.read().await;
    Ok(vault.data.liked_ids.iter().cloned().collect())
}

#[tauri::command]
pub async fn toggle_like_track(
    state: State<'_, AppState>,
    track: Track,
    liked: bool,
) -> Result<Vec<String>, String> {
    ensure_sc_token_fresh(&state).await;
    {
        let mut registry = state.registry.write().await;
        match track.source {
            SourceKind::Yandex => {
                if registry.yandex.auth_status().connected {
                    let _ = registry.yandex.set_track_like(&track.id, liked).await;
                }
            }
            SourceKind::SoundCloud => {
                if registry.soundcloud.auth_status().connected {
                    let _ = registry.soundcloud.set_track_like(&track.id, liked).await;
                }
            }
            SourceKind::Local => {}
        }
    }

    let mut vault = state.vault.write().await;
    let tid = track.id.clone();
    if liked {
        vault.data.liked_ids.insert(tid.clone());
        vault.data.liked_tracks.retain(|t| t.id != tid);
        vault.data.liked_tracks.insert(0, track);
    } else {
        vault.data.liked_ids.remove(&tid);
        vault.data.liked_tracks.retain(|t| t.id != tid);
    }
    let _ = vault.save();
    Ok(vault.data.liked_ids.iter().cloned().collect())
}

#[tauri::command]
pub async fn get_disliked_ids(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let vault = state.vault.read().await;
    Ok(vault.data.disliked_ids.iter().cloned().collect())
}

#[tauri::command]
pub async fn dislike_track(state: State<'_, AppState>, track: Track) -> Result<PlayerState, String> {
    let is_wave = {
        let player = state.player.read().await;
        player.playback_context.is_wave() && *state.wave_active.read().await
    };
    if track.source == SourceKind::Yandex {
        let can_dislike = {
            let registry = state.registry.read().await;
            registry.yandex.auth_status().connected
        };
        if can_dislike {
            let registry = state.registry.read().await;
            let _ = registry
                .yandex
                .set_track_dislike_with_context(&track.id, is_wave)
                .await;
        }
        if is_wave {
            let raw = track.id.trim_start_matches("ym:");
            let mut registry = state.registry.write().await;
            registry.yandex.queue_rotor_feedback("dislike", Some(raw), None);
        }
    }

    let tid = track.id.clone();
    {
        let mut vault = state.vault.write().await;
        vault.data.disliked_ids.insert(tid.clone());
        vault.data.liked_ids.remove(&tid);
        vault.data.liked_tracks.retain(|t| t.id != tid);
        let _ = vault.save();
    }

    state.forward_history.write().await.retain(|t| t.id != tid);
    state.play_history.write().await.retain(|t| t.id != tid);

    let (was_current, next_after_dislike, queue_pos) = {
        let mut player = state.player.write().await;
        let rev_before = player.queue_revision;
        let len_before = player.queue.len();
        let removed_idx = player.queue.iter().position(|t| t.id == tid);
        let removed_qe = removed_idx
            .and_then(|i| player.queue_entry_ids.get(i).cloned())
            .into_iter()
            .collect::<Vec<_>>();
        let is_cur = player.current_track.as_ref().is_some_and(|c| c.id == tid);
        if let Some(i) = removed_idx {
            player.queue.remove(i);
            if i < player.queue_entry_ids.len() {
                player.queue_entry_ids.remove(i);
            }
        } else {
            player.queue.retain(|t| t.id != tid);
        }
        sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
        let remaining_after_remove = match removed_idx {
            Some(i) => player.queue.len().saturating_sub(i),
            None => 0,
        };
        if let Ok(mut rec) = state.wave_recorder.lock() {
            rec.record_queue_mutation(crate::wave_recorder::QueueMutationEvent {
                timestamp_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                operation: "remove".to_string(),
                reason: "dislike_track".to_string(),
                queue_revision_before: rev_before,
                queue_revision_after: player.queue_revision,
                queue_generation: player.queue_generation,
                current_queue_entry_id: player.current_queue_entry_id.clone(),
                affected_queue_entry_ids: removed_qe,
                queue_length_before: len_before,
                queue_length_after: player.queue.len(),
                remaining_tracks: remaining_after_remove,
            });
        }
        {
            let mut bag = state.shuffle_bag.write().await;
            bag.retain(|id| id != &tid);
            player.shuffle_order = bag.iter().rev().cloned().collect();
        }
        let next_item = if is_cur {
            let next_idx = match removed_idx {
                Some(i) if i < player.queue.len() => Some(i),
                _ if !is_wave
                    && player.repeat == RepeatMode::All
                    && !player.queue.is_empty() =>
                {
                    Some(0)
                }
                _ => None,
            };
            next_idx.map(|i| player.queue[i].clone())
        } else {
            None
        };
        if !is_wave {
            if let Some(ref mut tl) = *state.timeline.write().await {
                let _ = tl.remove_track_id(&tid);
                if !(is_cur && player.repeat == RepeatMode::Off && next_item.is_none()) {
                    crate::smart_timeline::sync_player_from_timeline(
                        &mut player,
                        tl,
                        &state.queue_entry_seq,
                    );
                } else {
                    player.current_queue_entry_id = None;
                    if player.queue.is_empty() {
                        player.current_track = None;
                    }
                    sync_queue_entries_and_bump_revision(&mut player, &state.queue_entry_seq, false);
                }
            }
        }
        (is_cur, next_item, removed_idx.map(|i| i + 1))
    };

    if is_wave && track.source == SourceKind::Yandex {
        let raw_id = track.id.trim_start_matches("ym:").to_string();
        if let Ok(mut tracker) = state.wave_diversity.lock() {
            tracker.skipped_ids.insert(raw_id);
        }
        if let Ok(mut rec) = state.wave_recorder.lock() {
            rec.record_track_event(
                &track,
                queue_pos,
                0.0,
                "dislike",
                "queued",
                false,
                false,
                false,
            );
        }
    }

    if was_current {
        let next_resolved = if next_after_dislike.is_some() {
            next_after_dislike
        } else if is_wave {
            // Дизлайкнут последний трек Волны — пробуем подкачать продолжение вместо паузы
            let _ = refill_wave_if_needed(&state).await;
            let player = state.player.read().await;
            let idx = queue_pos.map(|p| p.saturating_sub(1)).unwrap_or(0);
            if idx < player.queue.len() {
                Some(player.queue[idx].clone())
            } else {
                player.queue.last().cloned()
            }
        } else {
            None
        };
        if let Some(next_item) = next_resolved {
            play_track_inner(&state, next_item, None, false, None).await
        } else {
            let mut p = state.player.write().await;
            p.is_playing = false;
            Ok(p.clone())
        }
    } else {
        let p = state.player.read().await.clone();
        Ok(p)
    }
}

#[tauri::command]
pub async fn start_my_wave(
    state: State<'_, AppState>,
    source_filter: Option<SourceKind>,
    seeds: Option<Vec<String>>,
) -> Result<PlayerState, String> {
    ensure_sc_token_fresh(&state).await;
    let exclude_ids = {
        let vault = state.vault.read().await;
        let mut ex = vault.data.disliked_ids.clone();
        for h in state.play_history.read().await.iter().rev().take(200) {
            ex.insert(h.id.clone());
        }
        let player = state.player.read().await;
        for t in &player.queue {
            ex.insert(t.id.clone());
        }
        ex
    };
    let start_gen = state.player.read().await.queue_generation;
    let saved_seeds = seeds.clone().unwrap_or_default();
    let weights_snap = state.wave_weights.read().await.clone();
    let already_active = *state.wave_active.read().await;
    let start_epoch = {
        let mut registry = state.registry.write().await;
        // Разделяем seeds для Яндекса (rotor) и SoundCloud (sc:*)
        if let Some(seeds) = seeds {
            let ym_seeds: Vec<String> = seeds.iter().filter(|s| !s.starts_with("sc:")).cloned().collect();
            let sc_seeds: Vec<String> = seeds.iter().filter(|s| s.starts_with("sc:")).cloned().collect();
            if ym_seeds.is_empty() {
                if !already_active {
                    registry.yandex.reset_rotor();
                }
            } else {
                registry.yandex.set_wave_tuned_seeds(ym_seeds);
            }
            registry.soundcloud.set_wave_seeds(sc_seeds);
        } else {
            // При «Применить и обновить» сохраняем живую rotor-сессию, чтобы сервер не выдавал заново стартовые треки
            if !already_active {
                registry.yandex.reset_rotor();
            }
            registry.soundcloud.reset_wave_session();
        }
        registry.yandex.auth_epoch()
    };
    let (prev_hist_set, start_epoch): (std::collections::HashSet<String>, u64) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.export_wave_history().into_iter().collect(),
            reg.yandex.auth_epoch(),
        )
    };
    let fetch_started = std::time::Instant::now();
    let (wave_tracks, raw_wave_tracks) = crate::providers::ProviderRegistry::fetch_wave_batch_lockfree_with_raw(
        &state.registry,
        source_filter,
        &exclude_ids,
        None,
        &weights_snap,
    )
    .await
    .map_err(|e| format!("Не удалось подобрать треки для волны: {e}"))?;
    let fetch_ms = fetch_started.elapsed().as_millis() as u64;
    let cross_repeats = wave_tracks
        .iter()
        .filter(|t| prev_hist_set.contains(t.id.trim_start_matches("ym:")))
        .count() as u64;
    {
        let cur_gen = state.player.read().await.queue_generation;
        let cur_epoch = state.registry.read().await.yandex.auth_epoch();
        if cur_gen != start_gen || cur_epoch != start_epoch {
            return Err("Запуск волны отменён из-за смены контекста или аккаунта".into());
        }
    }
    let Some(first) = wave_tracks.first().cloned() else {
        return Err("Не удалось подобрать треки для волны — подключите хотя бы один сервис".into());
    };
    {
        let mut player = state.player.write().await;
        player.shuffle = false;
        player.order_mode = crate::models::PlaybackOrderMode::Original;
        player.shuffle_order.clear();
        player.repeat = RepeatMode::Off;
    }
    state.shuffle_bag.write().await.clear();
    let mut res = play_track_inner(
        &state,
        first,
        Some(wave_tracks),
        true,
        Some(crate::models::PlaybackContext::WavePersonal),
    )
    .await?;
    res.shuffle = false;
    res.order_mode = crate::models::PlaybackOrderMode::Original;
    res.shuffle_order.clear();
    res.repeat = RepeatMode::Off;
    {
        let mut w = state.wave_active.write().await;
        *w = true;
    }
    {
        let mut ws = state.wave_source.write().await;
        *ws = source_filter;
    }
    {
        let (sid, last, wg, def_len, hist_len, exported_hist) = {
            let reg = state.registry.read().await;
            let (sid, last) = reg.yandex.wave_session_snapshot();
            let (wg, def_len, hist_len) = reg.yandex.wave_diagnostics_snapshot();
            (sid, last, wg, def_len, hist_len, reg.yandex.export_wave_history())
        };
        let accepted_ids: std::collections::HashSet<String> =
            res.queue.iter().map(|t| t.id.clone()).collect();
        let batch_for_raw = if raw_wave_tracks.is_empty() {
            &res.queue
        } else {
            &raw_wave_tracks
        };
        let skipped_set = state
            .wave_diversity
            .lock()
            .map(|d| d.skipped_ids.clone())
            .unwrap_or_default();
        if let Ok(mut rec) = state.wave_recorder.lock() {
            rec.record_raw_batch(
                true,
                batch_for_raw,
                &accepted_ids,
                &prev_hist_set,
                &skipped_set,
                fetch_ms,
                None,
            );
        }
        push_diversity_samples(&state, batch_for_raw, &res.queue, &prev_hist_set);
        update_rotor_batch_diag(&state, batch_for_raw, 0, cross_repeats, wg, def_len, hist_len);
        let mut vault = state.vault.write().await;
        vault.data.wave_active = true;
        vault.data.wave_source = source_filter;
        vault.data.wave_seeds = saved_seeds;
        vault.data.wave_session_id = sid;
        vault.data.wave_last_track_id = last;
        vault.data.wave_recent_history = exported_hist;
        vault.data.wave_saved_at = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        );
        let _ = vault.save();
    }
    Ok(res)
}

#[tauri::command]
pub async fn get_wave_state(state: State<'_, AppState>) -> Result<(bool, Option<SourceKind>), String> {
    let active = *state.wave_active.read().await;
    let source = *state.wave_source.read().await;
    Ok((active, source))
}

#[tauri::command]
pub async fn get_snippet_feed(
    state: State<'_, AppState>,
    source_filter: Option<SourceKind>,
    exclude_ids: Option<Vec<String>>,
) -> Result<Vec<Track>, String> {
    ensure_sc_token_fresh(&state).await;
    let mut ex = {
        let vault = state.vault.read().await;
        vault.data.disliked_ids.clone()
    };
    if let Some(extra) = exclude_ids {
        ex.extend(extra);
    }
    let weights_snap = state.wave_weights.read().await.clone();
    let mut tracks = {
        let mut registry = state.registry.write().await;
        registry
            .generate_wave_queue_excluding(source_filter, &ex, None, &weights_snap)
            .await
    };
    if tracks.is_empty() && source_filter.is_some() {
        let mut relaxed = {
            let vault = state.vault.read().await;
            vault.data.disliked_ids.clone()
        };
        if let Some(extra) = state.play_history.read().await.iter().rev().take(5).next() {
            relaxed.insert(extra.id.clone());
        }
        let mut registry = state.registry.write().await;
        tracks = registry
            .generate_wave_queue_excluding(source_filter, &relaxed, None, &weights_snap)
            .await;
    }
    tracks.truncate(18);
    Ok(tracks)
}

#[tauri::command]
pub async fn get_snippet_peak(
    state: State<'_, AppState>,
    track_id: String,
    duration_sec: u32,
) -> Result<Option<f64>, String> {
    if track_id.starts_with("sc:") {
        let registry = state.registry.read().await;
        return Ok(registry
            .soundcloud
            .fetch_snippet_peak_sec(&track_id, duration_sec)
            .await);
    }
    Ok(None)
}

#[tauri::command]
pub async fn reset_wave_to_library(
    state: State<'_, AppState>,
    source_filter: Option<SourceKind>,
) -> Result<PlayerState, String> {
    *state.wave_active.write().await = false;
    *state.wave_source.write().await = None;
    {
        let mut vault = state.vault.write().await;
        vault.data.wave_active = false;
        let _ = vault.save();
    }

    let mut lib_tracks = get_library_section(state.clone(), LibrarySection::AllTracks, source_filter).await?;
    let disliked = { state.vault.read().await.data.disliked_ids.clone() };
    lib_tracks.retain(|t| !disliked.contains(&t.id));

    if lib_tracks.is_empty() {
        return Err("Библиотека пуста — не удалось выбрать случайный трек".into());
    }

    {
        use rand::seq::SliceRandom;
        let mut rng = rand::thread_rng();
        lib_tracks.shuffle(&mut rng);
    }
    let first = lib_tracks[0].clone();
    play_track_inner(
        &state,
        first,
        Some(lib_tracks),
        true,
        Some(crate::models::PlaybackContext::LocalLibrary),
    )
    .await
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NetworkLyricsSettings {
    pub doh_enabled: bool,
    pub doh_provider: String,
    #[serde(default)]
    pub discord_rpc_enabled: bool,
    #[serde(default)]
    pub discord_client_id: String,
    #[serde(default = "default_dc_mode")]
    pub discord_rpc_mode: String,
    #[serde(default = "default_dc_status")]
    pub discord_rpc_status: String,
    #[serde(default = "default_true")]
    pub discord_rpc_hide_paused: bool,
    #[serde(default = "default_true")]
    pub discord_rpc_show_button: bool,
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default)]
    pub dynamic_theme_enabled: bool,
    #[serde(default)]
    pub weather_city: String,
}

fn default_dc_mode() -> String {
    "track".to_string()
}

fn default_dc_status() -> String {
    "app".to_string()
}

fn default_true() -> bool {
    true
}

#[tauri::command]
pub async fn get_network_lyrics_settings(
    state: State<'_, AppState>,
) -> Result<NetworkLyricsSettings, String> {
    let vault = state.vault.read().await;
    Ok(NetworkLyricsSettings {
        doh_enabled: vault.data.doh_enabled.unwrap_or(true),
        doh_provider: vault
            .data
            .doh_provider
            .clone()
            .unwrap_or_else(|| "cloudflare".to_string()),
        discord_rpc_enabled: vault.data.discord_rpc_enabled.unwrap_or(true),
        discord_client_id: vault.data.discord_client_id.clone().unwrap_or_default(),
        discord_rpc_mode: vault
            .data
            .discord_rpc_mode
            .clone()
            .unwrap_or_else(|| "track".to_string()),
        discord_rpc_status: vault
            .data
            .discord_rpc_status
            .clone()
            .unwrap_or_else(|| "app".to_string()),
        discord_rpc_hide_paused: vault.data.discord_rpc_hide_paused.unwrap_or(true),
        discord_rpc_show_button: vault.data.discord_rpc_show_button.unwrap_or(true),
        close_to_tray: vault.data.close_to_tray.unwrap_or(false),
        dynamic_theme_enabled: vault.data.dynamic_theme_enabled.unwrap_or(false),
        weather_city: vault.data.weather_city.clone().unwrap_or_default(),
    })
}

#[tauri::command]
pub async fn update_network_lyrics_settings(
    state: State<'_, AppState>,
    settings: NetworkLyricsSettings,
) -> Result<NetworkLyricsSettings, String> {
    crate::network::doh::set_doh_config(settings.doh_enabled, &settings.doh_provider);
    let clean_dc_id = settings.discord_client_id.trim().to_string();
    state
        .discord_rpc
        .configure(crate::discord_rpc::DiscordRpcConfig {
            enabled: settings.discord_rpc_enabled,
            client_id: clean_dc_id.clone(),
            mode: settings.discord_rpc_mode.clone(),
            status: settings.discord_rpc_status.clone(),
            hide_paused: settings.discord_rpc_hide_paused,
            show_button: settings.discord_rpc_show_button,
        });
    {
        let p = state.player.read().await.clone();
        state.discord_rpc.update_from_player(&p);
    }
    {
        let mut vault = state.vault.write().await;
        vault.data.doh_enabled = Some(settings.doh_enabled);
        vault.data.doh_provider = Some(settings.doh_provider.clone());
        vault.data.discord_rpc_enabled = Some(settings.discord_rpc_enabled);
        vault.data.discord_client_id = if clean_dc_id.is_empty() {
            None
        } else {
            Some(clean_dc_id)
        };
        vault.data.discord_rpc_mode = Some(settings.discord_rpc_mode.clone());
        vault.data.discord_rpc_status = Some(settings.discord_rpc_status.clone());
        vault.data.discord_rpc_hide_paused = Some(settings.discord_rpc_hide_paused);
        vault.data.discord_rpc_show_button = Some(settings.discord_rpc_show_button);
        vault.data.close_to_tray = Some(settings.close_to_tray);
        vault.data.dynamic_theme_enabled = Some(settings.dynamic_theme_enabled);
        let clean_city = settings.weather_city.trim().to_string();
        vault.data.weather_city = if clean_city.is_empty() {
            None
        } else {
            Some(clean_city)
        };
        let _ = vault.save();
    }
    get_network_lyrics_settings(state).await
}

#[tauri::command]
pub async fn get_artist_yandex_info(
    state: State<'_, AppState>,
    artist_name: String,
) -> Result<Option<crate::models::ArtistYandexInfo>, String> {
    let reg = state.registry.read().await;
    reg.yandex
        .fetch_artist_info(&artist_name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_artist_preview_track(
    state: State<'_, AppState>,
    artist_id: String,
    artist_name: String,
) -> Result<Option<Track>, String> {
    let reg = state.registry.read().await;
    reg.yandex
        .fetch_artist_preview_track(&artist_id, &artist_name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_yandex_album_tracks(
    state: State<'_, AppState>,
    album_id: String,
) -> Result<Vec<Track>, String> {
    let reg = state.registry.read().await;
    reg.yandex
        .fetch_album_tracks(&album_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn record_listen(
    state: State<'_, AppState>,
    track: Track,
    listened_sec: u32,
) -> Result<(), String> {
    let mut recap = state.recap.write().await;
    recap.record(track, listened_sec);
    Ok(())
}

#[tauri::command]
pub async fn get_listening_recap(
    state: State<'_, AppState>,
    period: crate::recap::RecapPeriod,
    tz_offset_min: i32,
) -> Result<crate::recap::ListeningRecap, String> {
    let recap = state.recap.read().await;
    Ok(recap.build_recap(period, tz_offset_min))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FlowlyBackup {
    pub version: u32,
    pub exported_at: u64,
    #[serde(default)]
    pub local_playlists: Vec<Playlist>,
    #[serde(default)]
    pub listening_history: Vec<crate::recap::ListenEvent>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportBackupResult {
    pub playlists_added: usize,
    pub history_added: usize,
}

#[tauri::command]
pub async fn export_backup(state: State<'_, AppState>) -> Result<FlowlyBackup, String> {
    let local_playlists = {
        let vault = state.vault.read().await;
        vault.data.local_playlists.clone()
    };
    let listening_history = {
        let recap = state.recap.read().await;
        recap.export_events()
    };
    let exported_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(FlowlyBackup {
        version: 1,
        exported_at,
        local_playlists,
        listening_history,
    })
}

#[tauri::command]
pub async fn import_backup(
    state: State<'_, AppState>,
    backup: FlowlyBackup,
) -> Result<ImportBackupResult, String> {
    let mut playlists_added = 0usize;
    {
        let mut vault = state.vault.write().await;
        for pl in backup.local_playlists {
            if let Some(existing) = vault
                .data
                .local_playlists
                .iter_mut()
                .find(|p| p.id == pl.id)
            {
                let mut existing_ids: std::collections::HashSet<String> =
                    existing.tracks.iter().map(|t| t.id.clone()).collect();
                for tr in pl.tracks {
                    if existing_ids.insert(tr.id.clone()) {
                        existing.tracks.push(tr);
                    }
                }
            } else {
                let mut new_pl = pl;
                new_pl.is_local = true;
                new_pl.source = None;
                vault.data.local_playlists.push(new_pl);
                playlists_added += 1;
            }
        }
        vault.save()?;
    }

    let history_added = {
        let mut recap = state.recap.write().await;
        recap.import_events(backup.listening_history)?
    };

    Ok(ImportBackupResult {
        playlists_added,
        history_added,
    })
}

#[tauri::command]
pub async fn get_track_samples(
    artist: String,
    title: String,
) -> Result<crate::samples::TrackSamplesResponse, String> {
    Ok(crate::samples::fetch_track_samples(&artist, &title).await)
}

#[tauri::command]
pub async fn preload_next_track(state: State<'_, AppState>) -> Result<Option<Track>, String> {
    let candidate = {
        let wave_on = *state.wave_active.read().await;
        let player = state.player.read().await;
        if player.queue.len() <= 1 {
            return Ok(None);
        }
        let tl_guard = state.timeline.read().await;
        if !wave_on {
            if let Some(ref tl) = *tl_guard {
                let next_tid = if player.repeat == RepeatMode::One {
                    tl.entries.get(tl.current_index).map(|e| e.track_id.as_str())
                } else if tl.current_index + 1 < tl.entries.len() {
                    tl.entries.get(tl.current_index + 1).map(|e| e.track_id.as_str())
                } else if player.repeat == RepeatMode::All {
                    tl.entries.first().map(|e| e.track_id.as_str())
                } else {
                    None
                };
                next_tid.and_then(|tid| player.queue.iter().find(|t| t.id == tid).cloned())
            } else {
                let curr_id = player.current_track.as_ref().map(|c| c.id.as_str());
                if player.shuffle {
                    player
                        .shuffle_order
                        .first()
                        .and_then(|id| player.queue.iter().find(|t| &t.id == id).cloned())
                } else {
                    let curr_idx = curr_id.and_then(|id| player.queue.iter().position(|t| t.id == id));
                    match curr_idx {
                        Some(i) if i + 1 >= player.queue.len() => {
                            if player.repeat == RepeatMode::All {
                                Some(player.queue[0].clone())
                            } else {
                                None
                            }
                        }
                        Some(i) => Some(player.queue[i + 1].clone()),
                        None => None,
                    }
                }
            }
        } else if player.repeat == RepeatMode::One {
            player.current_track.clone()
        } else {
            let curr_id = player.current_track.as_ref().map(|c| c.id.as_str());
            let curr_idx = curr_id.and_then(|id| player.queue.iter().position(|t| t.id == id));
            match curr_idx {
                Some(i) if i + 1 >= player.queue.len() => {
                    if player.repeat == RepeatMode::All {
                        Some(player.queue[0].clone())
                    } else {
                        None
                    }
                }
                Some(i) => Some(player.queue[i + 1].clone()),
                None => None,
            }
        }
    };

    let Some(mut track) = candidate else {
        return Ok(None);
    };
    if track.source != SourceKind::Local {
        for attempt in 0..2 {
            let resolved =
                ProviderRegistry::resolve_playback_url_lockfree(&state.registry, track.source, &track.id).await;
            if let Ok(Some(url)) = resolved {
                if !url.trim().is_empty() {
                    track.playback_url = Some(url);
                    break;
                }
            }
            if attempt == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
    {
        let (a_scope, a_q, a_epoch) = match track.source {
            SourceKind::Yandex => {
                let reg = state.registry.read().await;
                (
                    reg.yandex.account_scope(),
                    reg.yandex.quality(),
                    reg.yandex.auth_epoch(),
                )
            }
            SourceKind::SoundCloud => ("sc".to_string(), 0, 0),
            SourceKind::Local => ("local".to_string(), 0, 0),
        };
        let priority = if !*state.wave_active.read().await {
            crate::analysis_v2::AnalysisPriority::Current
        } else {
            crate::analysis_v2::AnalysisPriority::Next
        };
        let _ = state.analysis_v2.schedule_or_get(
            track.clone(),
            priority,
            &state.track_cache,
            &a_scope,
            a_q,
            a_epoch,
        );
    }
    // В фоне считаем EBU R128 громкость и гарантируем кэш для AnalysisV2 (чтобы Next-трек не ждал окончания текущего трека)
    let bg_track = track.clone();
    let bg_loudness = std::sync::Arc::clone(&state.loudness_cache);
    let bg_track_cache = state.track_cache.clone();
    let bg_registry = std::sync::Arc::clone(&state.registry);
    let bg_analysis_v2 = std::sync::Arc::clone(&state.analysis_v2);
    let bg_target_lufs = state.effects.read().await.loudness_target_lufs;
    tokio::spawn(async move {
        let _ = crate::loudness::analyze_and_cache_track(
            &bg_track,
            bg_target_lufs,
            &bg_loudness,
            &bg_track_cache,
            &bg_registry,
        )
        .await;
        if bg_track.source != SourceKind::Local {
            if let Some(url) = bg_track.playback_url.as_deref() {
                let (source_tag, a_scope, a_q, a_epoch, client) = {
                    let reg = bg_registry.read().await;
                    match bg_track.source {
                        SourceKind::Yandex => (
                            "yandex",
                            reg.yandex.account_scope(),
                            reg.yandex.quality(),
                            reg.yandex.auth_epoch(),
                            reg.yandex.client().clone(),
                        ),
                        SourceKind::SoundCloud => (
                            "soundcloud",
                            "sc".to_string(),
                            0u8,
                            0u64,
                            reg.soundcloud.client().clone(),
                        ),
                        SourceKind::Local => unreachable!(),
                    }
                };
                let scoped_key =
                    crate::track_cache::TrackCache::scoped_key(source_tag, &a_scope, a_q, url);
                let allow_legacy = a_q == 0 && a_epoch <= 1;
                if bg_track_cache
                    .get_cached_scoped(&scoped_key, url, allow_legacy)
                    .is_none()
                    && !url.to_ascii_lowercase().contains(".m3u8")
                {
                    let dl_start = std::time::Instant::now();
                    if let Ok(resp) = tokio::time::timeout(
                        std::time::Duration::from_secs(20),
                        client.get(url).send(),
                    )
                    .await
                    {
                        if let Ok(ok_resp) = resp {
                            if ok_resp.status().is_success() {
                                if let Ok(bytes) = ok_resp.bytes().await {
                                    if bytes.len() >= 16 * 1024 && bytes.len() <= 60 * 1024 * 1024 {
                                        if bg_track_cache
                                            .v2()
                                            .store_bytes_atomic(&scoped_key, &bytes)
                                            .is_ok()
                                        {
                                            if let Some((cached_path, _)) = bg_track_cache
                                                .get_cached_scoped(&scoped_key, url, allow_legacy)
                                            {
                                                let dl_ms = dl_start.elapsed().as_millis();
                                                if let Ok(mut f) = std::fs::OpenOptions::new()
                                                    .create(true)
                                                    .append(true)
                                                    .open(
                                                        std::env::temp_dir()
                                                            .join("flowly-native-trace.log"),
                                                    )
                                                {
                                                    use std::io::Write;
                                                    let ts = std::time::SystemTime::now()
                                                        .duration_since(std::time::UNIX_EPOCH)
                                                        .map(|d| d.as_secs_f64())
                                                        .unwrap_or(0.0);
                                                    let _ = writeln!(
                                                        f,
                                                        "[{ts:.3}] [analysis-v2-cache] track={} download_ms={dl_ms} bytes={}",
                                                        bg_track.id,
                                                        bytes.len()
                                                    );
                                                }
                                                bg_analysis_v2
                                                    .on_cache_committed(&scoped_key, &cached_path);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if let Some((cached_path, _)) =
                    bg_track_cache.get_cached_scoped(&scoped_key, url, allow_legacy)
                {
                    bg_analysis_v2.on_cache_committed(&scoped_key, &cached_path);
                }
            }
        }
    });
    Ok(Some(track))
}

#[tauri::command]
pub async fn get_loudness_cache_map(
    state: State<'_, AppState>,
) -> Result<std::collections::HashMap<String, f64>, String> {
    Ok(state.loudness_cache.all_lufs_map().await)
}

#[tauri::command]
pub async fn get_cached_track_loudness(
    state: State<'_, AppState>,
    track: Track,
    target_lufs: Option<f64>,
) -> Result<Option<crate::loudness::LoudnessResult>, String> {
    let target = target_lufs.unwrap_or(state.effects.read().await.loudness_target_lufs);
    let key = crate::loudness::effective_loudness_cache_key(&track);
    if let Some(info) = state.loudness_cache.get_by_key(&key).await {
        let (gain_db, gain_linear) = crate::loudness::compute_gain_with_peak(
            info.integrated_lufs,
            info.true_peak,
            target,
        );
        return Ok(Some(crate::loudness::LoudnessResult {
            track_id: track.id,
            source: track.source,
            integrated_lufs: info.integrated_lufs,
            true_peak: info.true_peak,
            gain_db,
            gain_linear,
        }));
    }
    // Check AnalysisV2 cache (shares EBU R128 + True Peak without duplicate work)
    let (account_scope, quality) = {
        let reg = state.registry.read().await;
        match track.source {
            SourceKind::Yandex => (reg.yandex.account_scope(), reg.yandex.quality()),
            SourceKind::SoundCloud => ("sc".to_string(), 0),
            SourceKind::Local => ("local".to_string(), 0),
        }
    };
    if let Some(a) = state
        .analysis_v2
        .get_cached_for_track(&track, &account_scope, quality)
    {
        if let Some(lufs) = a.integrated_lufs {
            let tp_lin = a
                .sample_peak_db
                .filter(|p| p.is_finite())
                .map(|db| 10.0f64.powf(db / 20.0))
                .unwrap_or(0.0);
            let (gain_db, gain_linear) =
                crate::loudness::compute_gain_with_peak(lufs, tp_lin, target);
            return Ok(Some(crate::loudness::LoudnessResult {
                track_id: track.id,
                source: track.source,
                integrated_lufs: lufs,
                true_peak: tp_lin,
                gain_db,
                gain_linear,
            }));
        }
    }
    // Fast Yandex API metadata hint if no UNCUT/UGC override
    if track.source == SourceKind::Yandex
        && key.ends_with(&format!("yandex:{}", track.id))
    {
        if let Some((lufs, tp_lin)) =
            crate::providers::yandex::YandexMusicProvider::cached_r128_hint(&track.id)
        {
            let (gain_db, gain_linear) =
                crate::loudness::compute_gain_with_peak(lufs, tp_lin, target);
            return Ok(Some(crate::loudness::LoudnessResult {
                track_id: track.id,
                source: track.source,
                integrated_lufs: lufs,
                true_peak: tp_lin,
                gain_db,
                gain_linear,
            }));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn analyze_track_loudness(
    state: State<'_, AppState>,
    track: Track,
    target_lufs: Option<f64>,
) -> Result<crate::loudness::LoudnessResult, String> {
    let target = target_lufs.unwrap_or(state.effects.read().await.loudness_target_lufs);
    crate::loudness::analyze_and_cache_track(
        &track,
        target,
        &state.loudness_cache,
        &state.track_cache,
        &state.registry,
    )
    .await
}

/// Пере-резолв ссылки воспроизведения: используется сторожем дек при зависании
/// загрузки (протухший подписанный URL, умершее соединение прокси и т.п.)
#[tauri::command]
pub async fn revalidate_playback_url(
    state: State<'_, AppState>,
    track: Track,
) -> Result<Option<String>, String> {
    ensure_sc_token_fresh(&state).await;
    if track.source == SourceKind::Local {
        return Ok(track.playback_url);
    }
    ProviderRegistry::resolve_playback_url_lockfree(&state.registry, track.source, &track.id)
        .await
        .map_err(|e| e.to_string())
}

/// Фоновый прогрев следующих треков цепочки: резолвит playback_url и для
/// SoundCloud-HLS собирает плейлист в цельный MP4 прямо в TrackCache под тем
/// же ключом, по которому локальный прокси отдаёт аудио. Переходы больше не
/// ждут сборки сегментов — к предыдущему треку уже готовы 2-3 следующих.
#[tauri::command]
pub async fn warm_up_next_tracks(
    state: State<'_, AppState>,
    count: Option<usize>,
) -> Result<(), String> {
    let n = count.unwrap_or(3).clamp(1, 4);
    let candidates: Vec<Track> = {
        let player = state.player.read().await;
        let wave_on = *state.wave_active.read().await;
        if player.shuffle && !wave_on {
            player
                .shuffle_order
                .iter()
                .take(n)
                .filter_map(|id| player.queue.iter().find(|t| &t.id == id).cloned())
                .collect()
        } else {
            let curr_idx = player
                .current_track
                .as_ref()
                .and_then(|c| player.queue.iter().position(|t| t.id == c.id));
            match curr_idx {
                Some(i) => player.queue[i + 1..].iter().take(n).cloned().collect(),
                None => Vec::new(),
            }
        }
    };

    let target_lufs = state.effects.read().await.loudness_target_lufs;
    for track in candidates {
        // Фоновый EBU R128 анализ для следующих 2-3 треков очереди
        let l_key = crate::loudness::effective_loudness_cache_key(&track);
        if state.loudness_cache.get_by_key(&l_key).await.is_none() {
            let bg_track = track.clone();
            let bg_loudness = std::sync::Arc::clone(&state.loudness_cache);
            let bg_track_cache = state.track_cache.clone();
            let bg_registry = std::sync::Arc::clone(&state.registry);
            tokio::spawn(async move {
                let _ = crate::loudness::analyze_and_cache_track(
                    &bg_track,
                    target_lufs,
                    &bg_loudness,
                    &bg_track_cache,
                    &bg_registry,
                )
                .await;
            });
        }
        // Греем только SoundCloud-HLS: цельные MP3/FLAC стримятся мгновенно
        if track.source != SourceKind::SoundCloud {
            continue;
        }
        let url = match ProviderRegistry::resolve_playback_url_lockfree(&state.registry, track.source, &track.id).await {
            Ok(Some(u)) => u,
            _ => continue,
        };
        if !url.to_lowercase().contains("m3u8") {
            continue;
        }
        if state.track_cache.get_cached(&url).is_some() {
            continue; // уже собран
        }
        let (client, wrap) = {
            let registry = state.registry.read().await;
            (
                registry.soundcloud.client().clone(),
                registry.soundcloud.proxy_config().mode == ProxyMode::Direct,
            )
        };
        if let Some(buf) = crate::proxy_server::assemble_hls_mp4(&client, &url, wrap).await {
            state
                .track_cache
                .store_bytes(&url, "audio/mp4", &buf)
                .await;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_active_window_info(
    custom_games: Vec<String>,
) -> Result<crate::activity::ActivityInfo, String> {
    Ok(crate::activity::detect_active_window(&custom_games))
}

#[tauri::command]
pub async fn test_doh_server(provider: String) -> Result<u64, String> {
    let resolver = crate::network::doh::DohResolver::new();
    resolver.test_provider(&provider).await
}

#[tauri::command]
pub async fn get_track_lyrics(
    state: State<'_, AppState>,
    track: Track,
    mode: Option<String>,
    force_refresh: Option<bool>,
) -> Result<LyricsResponse, String> {
    let token = {
        let mut guard = state.active_lyrics_fetch.lock().await;
        guard.0 = guard.0.wrapping_add(1);
        if let Some(prev) = guard.1.take() {
            prev.cancel();
        }
        let next = flowly_core::lyrics_v2::LyricsFetchToken::new();
        guard.1 = Some(next.clone());
        (guard.0, next)
    };
    let (fetch_gen, fetch_token) = token;
    let user_offset_ms = state.lyrics_engine.user_offset_ms(&track);

    if track.source == SourceKind::Local {
        if let Some(local_doc) = crate::lyrics::try_load_local_lyrics(&track) {
            return Ok(crate::lyrics::document_to_response(&local_doc, user_offset_ms));
        }
    }

    let options = flowly_core::lyrics_v2::LyricsFetchOptions {
        prefer_word_sync: true,
        allow_network: true,
        force_refresh: force_refresh.unwrap_or(false),
        provider_mode: mode.unwrap_or_else(|| "auto".to_string()),
    };

    let doc_opt = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        state
            .lyrics_engine
            .fetch::<fn(flowly_core::lyrics_v2::LyricsDocument)>(&track, options, &fetch_token, None),
    )
    .await
    .ok()
    .flatten();

    let current_gen = state.active_lyrics_fetch.lock().await.0;
    if current_gen != fetch_gen || fetch_token.is_cancelled() {
        return Ok(LyricsResponse {
            synced: false,
            source: String::new(),
            lines: Vec::new(),
            sync_type: None,
            state: None,
            confidence: None,
            provider_offset_ms: 0,
            user_offset_ms,
            canonical_key: None,
        });
    }

    match doc_opt {
        Some(doc) => Ok(crate::lyrics::document_to_response(&doc, user_offset_ms)),
        None => Ok(LyricsResponse {
            synced: false,
            source: "Таймаут".into(),
            lines: Vec::new(),
            sync_type: Some(flowly_core::lyrics_v2::LyricsSyncType::None),
            state: Some(flowly_core::lyrics_v2::LyricsResultState::TemporaryFailure),
            confidence: Some(0.0),
            provider_offset_ms: 0,
            user_offset_ms,
            canonical_key: None,
        }),
    }
}

#[tauri::command]
pub async fn get_lyrics_offset(
    state: State<'_, AppState>,
    track: Track,
) -> Result<i32, String> {
    Ok(state.lyrics_engine.user_offset_ms(&track))
}

#[tauri::command]
pub async fn set_lyrics_offset(
    state: State<'_, AppState>,
    track: Track,
    offset_ms: i32,
) -> Result<(), String> {
    state.lyrics_engine.set_user_offset_ms(&track, offset_ms);
    Ok(())
}

async fn fill_missing_playback_url(state: &AppState, track: &mut Track) {
    if track.playback_url.is_none() {
        let player = state.player.read().await;
        if let Some(ref cur) = player.current_track {
            if cur.id == track.id && cur.playback_url.is_some() {
                track.playback_url = cur.playback_url.clone();
            }
        }
        if track.playback_url.is_none() {
            if let Some(qtr) = player
                .queue
                .iter()
                .find(|t| t.id == track.id && t.playback_url.is_some())
            {
                track.playback_url = qtr.playback_url.clone();
            }
        }
    }
    if track.playback_url.is_none() && track.source != SourceKind::Local {
        if let Ok(Some(url)) =
            ProviderRegistry::resolve_playback_url_lockfree(&state.registry, track.source, &track.id).await
        {
            track.playback_url = Some(url);
        }
    }
}

#[tauri::command]
pub async fn analyze_track_v2(
    state: State<'_, AppState>,
    mut track: Track,
    priority: Option<crate::analysis_v2::AnalysisPriority>,
) -> Result<Option<crate::analysis_v2::LegacyAnalysisSnapshot>, String> {
    fill_missing_playback_url(&state, &mut track).await;
    let (account_scope, quality, auth_epoch) = if track.source == SourceKind::Yandex {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
        )
    } else if track.source == SourceKind::SoundCloud {
        ("sc".to_string(), 0, 0)
    } else {
        ("local".to_string(), 0, 0)
    };
    Ok(state.analysis_v2.schedule_or_get(
        track,
        priority.unwrap_or(crate::analysis_v2::AnalysisPriority::Current),
        &state.track_cache,
        &account_scope,
        quality,
        auth_epoch,
    ))
}

#[tauri::command]
pub async fn get_music_index_stats(
    state: State<'_, AppState>,
) -> Result<crate::analysis_v2::MusicIndexStats, String> {
    Ok(state.analysis_v2.stats())
}

#[tauri::command]
pub async fn shadow_compare_transition(
    state: State<'_, AppState>,
    from_track: Track,
    to_track: Track,
    preferred_crossfade_sec: f64,
) -> Result<crate::analysis_v2::ShadowComparisonReport, String> {
    let target_lufs = state.effects.read().await.loudness_target_lufs;
    let (account_scope, quality, auth_epoch) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
        )
    };
    let queue_gen = state.player.read().await.queue_generation;
    Ok(state.analysis_v2.shadow_plan(
        &from_track,
        &to_track,
        preferred_crossfade_sec,
        target_lufs,
        &account_scope,
        quality,
        auth_epoch,
        queue_gen,
    ))
}

#[tauri::command]
pub async fn plan_hybrid_transition(
    state: State<'_, AppState>,
    mut from_track: Track,
    mut to_track: Track,
    preferred_crossfade_sec: f64,
    from_position_sec: Option<f64>,
    timeline_mode: Option<String>,
    audio_backend: Option<String>,
) -> Result<crate::analysis_v2::HybridTransitionPlanDto, String> {
    let target_lufs = state.effects.read().await.loudness_target_lufs;
    let (account_scope, quality, auth_epoch) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
        )
    };
    fill_missing_playback_url(&state, &mut from_track).await;
    fill_missing_playback_url(&state, &mut to_track).await;
    let (queue_gen, cur_pos) = {
        let p = state.player.read().await;
        (p.queue_generation, p.position_sec as f64)
    };
    Ok(state.analysis_v2.plan_hybrid(
        &from_track,
        &to_track,
        preferred_crossfade_sec,
        from_position_sec.unwrap_or(cur_pos),
        target_lufs,
        &account_scope,
        quality,
        auth_epoch,
        queue_gen,
        timeline_mode.as_deref(),
        audio_backend.as_deref(),
    ))
}

#[tauri::command]
pub fn get_audio_proxy_port(state: State<'_, AppState>) -> u16 {
    state.audio_proxy_port
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Недопустимый URL".into());
    }
    open_in_browser(&url)
}

fn open_in_browser(url: &str) -> Result<(), String> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_local_folders(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let vault = state.vault.read().await;
    Ok(vault.data.local_folders.clone())
}

#[tauri::command]
pub async fn pick_and_add_local_folder(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите папку с музыкой")
        .pick_folder()
        .await;
    let Some(folder) = picked else {
        let vault = state.vault.read().await;
        return Ok(vault.data.local_folders.clone());
    };
    let path_str = folder.path().to_string_lossy().to_string();
    let mut vault = state.vault.write().await;
    if !vault.data.local_folders.iter().any(|p| p.eq_ignore_ascii_case(&path_str)) {
        vault.data.local_folders.push(path_str);
        vault.save()?;
    }
    Ok(vault.data.local_folders.clone())
}

#[tauri::command]
pub async fn remove_local_folder(state: State<'_, AppState>, path: String) -> Result<Vec<String>, String> {
    let mut vault = state.vault.write().await;
    vault.data.local_folders.retain(|p| p != &path);
    vault.save()?;
    Ok(vault.data.local_folders.clone())
}

fn remove_existing_custom_bg(dir: &std::path::Path) {
    for ext in ["png", "jpg", "jpeg", "webp", "gif"] {
        let p = dir.join(format!("custom_bg.{ext}"));
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[tauri::command]
pub async fn get_custom_background(state: State<'_, AppState>) -> Result<Option<String>, String> {
    for ext in ["png", "jpg", "jpeg", "webp", "gif"] {
        let p = state.app_data_dir.join(format!("custom_bg.{ext}"));
        if p.exists() {
            return Ok(Some(p.to_string_lossy().to_string()));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn pick_custom_background(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите картинку или GIF для фона")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file()
        .await;
    let Some(file) = picked else {
        return Ok(None);
    };
    let src = file.path();
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif"))
        .unwrap_or_else(|| "png".to_string());
    let _ = std::fs::create_dir_all(&state.app_data_dir);
    remove_existing_custom_bg(&state.app_data_dir);
    let dest = state.app_data_dir.join(format!("custom_bg.{ext}"));
    std::fs::copy(src, &dest).map_err(|e| format!("Не удалось скопировать файл фона: {e}"))?;
    Ok(Some(dest.to_string_lossy().to_string()))
}

#[tauri::command]
pub async fn save_custom_background_bytes(
    state: State<'_, AppState>,
    ext: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let clean_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let final_ext = match clean_ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" => clean_ext,
        _ => "png".to_string(),
    };
    let _ = std::fs::create_dir_all(&state.app_data_dir);
    remove_existing_custom_bg(&state.app_data_dir);
    let dest = state.app_data_dir.join(format!("custom_bg.{final_ext}"));
    std::fs::write(&dest, bytes).map_err(|e| format!("Не удалось сохранить файл фона: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn clear_custom_background(state: State<'_, AppState>) -> Result<(), String> {
    remove_existing_custom_bg(&state.app_data_dir);
    Ok(())
}

#[tauri::command]
pub async fn scan_local_tracks(state: State<'_, AppState>) -> Result<Vec<Track>, String> {
    let folders = {
        let vault = state.vault.read().await;
        vault.data.local_folders.clone()
    };
    tokio::task::spawn_blocking(move || crate::local_library::scan_local_folders(&folders))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_smtc_state(
    state: State<'_, AppState>,
    smtc: State<'_, crate::media_controls::SmtcHandle>,
    title: String,
    artist: String,
    album: String,
    cover_url: Option<String>,
    duration_sec: u32,
    playing: bool,
    position_sec: u32,
) -> Result<(), String> {
    smtc.send(crate::media_controls::SmtcCommand::Metadata {
        title,
        artist,
        album,
        cover_url,
        duration_sec,
    });
    smtc.send(crate::media_controls::SmtcCommand::Playback {
        playing,
        position_sec,
    });

    // Персист сессии для восстановления после перезапуска (как persistSession в
    // yandex-music-client): позиция и «играло ли», не чаще раза в 5 секунд
    let due = {
        let mut save_at = state.session_save_at.lock().unwrap();
        let now = std::time::Instant::now();
        let due = match *save_at {
            Some(t) => now.duration_since(t).as_secs() >= 5,
            None => true,
        };
        if due {
            *save_at = Some(now);
        }
        due
    };
    if !due {
        return Ok(());
    }
    let _ = crate::auth::SecretStore::save_playback_session(
        &state.app_data_dir,
        position_sec,
        playing,
    );
    Ok(())
}

fn wave_track_score(t: &Track, weights: &std::collections::HashMap<String, f32>) -> f32 {
    let art = t
        .artist
        .split(&[',', '&'][..])
        .next()
        .unwrap_or(&t.artist)
        .trim()
        .to_lowercase();
    let mut score = *weights.get(&format!("a:{}", art)).unwrap_or(&0.0);
    if let Some(ref g) = t.genre {
        let gl = g.trim().to_lowercase();
        if !gl.is_empty() {
            score += *weights.get(&format!("g:{}", gl)).unwrap_or(&0.0);
        }
    }
    score
}

#[tauri::command]
pub async fn report_wave_feedback(
    state: State<'_, AppState>,
    track: Track,
    positive: bool,
    played_sec: Option<f64>,
    switch_reason: Option<String>,
) -> Result<(), String> {
    let art = track
        .artist
        .split(&[',', '&'][..])
        .next()
        .unwrap_or(&track.artist)
        .trim()
        .to_lowercase();
    let mut weights = state.wave_weights.write().await;
    if !art.is_empty() {
        let k = format!("a:{}", art);
        let cur = *weights.get(&k).unwrap_or(&0.0);
        let delta = if positive { 1.5 } else { -2.5 };
        weights.insert(k, (cur + delta).clamp(-6.0, 6.0));
    }
    if let Some(ref g) = track.genre {
        let gl = g.trim().to_lowercase();
        if !gl.is_empty() {
            let k = format!("g:{}", gl);
            let cur = *weights.get(&k).unwrap_or(&0.0);
            let delta = if positive { 1.0 } else { -1.0 };
            weights.insert(k, (cur + delta).clamp(-4.0, 4.0));
        }
    }
    let snapshot_weights = weights.clone();
    drop(weights);

    if *state.wave_active.read().await {
        // Пока жива rotor-сессия для Яндекс-треков, хвост курует сервер ЯМ.
        // Для SoundCloud-волны локальная пересортировка по весам работает всегда.
        let rotor_curates = if track.source == SourceKind::Yandex {
            let registry = state.registry.read().await;
            registry.yandex.rotor_active()
        } else {
            false
        };
        if !rotor_curates {
            let mut player = state.player.write().await;
            if let Some(curr_id) = player.current_track.as_ref().map(|c| c.id.clone()) {
                if let Some(pos) = player.queue.iter().position(|t| t.id == curr_id) {
                    if pos + 2 < player.queue.len() {
                        player.queue[pos + 1..].sort_by(|a, b| {
                            wave_track_score(b, &snapshot_weights)
                                .partial_cmp(&wave_track_score(a, &snapshot_weights))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                    }
                }
            }
        } else if !positive {
            // Если пользователь скипнул трек в Роторе — убираем из ближайшего хвоста очереди другие треки того же артиста
            let skipped_artist = primary_artist_key(&track.artist);
            let mut player = state.player.write().await;
            if let Some(curr_id) = player.current_track.as_ref().map(|c| c.id.clone()) {
                if let Some(pos) = player.queue.iter().position(|t| t.id == curr_id) {
                    if pos + 2 < player.queue.len() {
                        let tail = player.queue.split_off(pos + 1);
                        let (other, same): (Vec<_>, Vec<_>) = tail
                            .into_iter()
                            .partition(|t| primary_artist_key(&t.artist) != skipped_artist);
                        player.queue.extend(other);
                        // Если других треков вообще нет, оставляем в конце; иначе не возвращаем сразу
                        if player.queue.len() <= pos + 1 {
                            player.queue.extend(same);
                        }
                    }
                }
            }
        }
    }

    // Ротор: plays + trackFinished/skip в сессию — только в волновом контексте, lock-free
    let (is_wave, ctx_pair, queue_pos) = {
        let player = state.player.read().await;
        let w = *state.wave_active.read().await && player.playback_context.is_wave();
        let qpos = player.queue.iter().position(|t| t.id == track.id).map(|i| i + 1);
        (w, player.playback_context.yandex_play_context(), qpos)
    };
    if track.source == SourceKind::Yandex {
        let raw_id = track.id.trim_start_matches("ym:").to_string();
        let was_prev_skipped = state
            .wave_diversity
            .lock()
            .map(|d| d.skipped_ids.contains(&raw_id))
            .unwrap_or(false);
        if !positive && is_wave {
            if let Ok(mut tracker) = state.wave_diversity.lock() {
                tracker.skipped_ids.insert(raw_id.clone());
            }
        }
        let played = played_sec.unwrap_or(track.duration as f64).max(0.0);
        let cur_play_id = state.current_play_id.read().await.clone();
        let (prepared, exported_hist, wg, def_len, hist_len, rotor_queued) = {
            let mut registry = state.registry.write().await;
            let queued = if is_wave {
                let kind = if positive { "trackFinished" } else { "skip" };
                registry
                    .yandex
                    .queue_rotor_feedback(kind, Some(&raw_id), Some(played))
            } else {
                false
            };
            let prep = registry.yandex.prepare_play_report_request_full(
                &track.id,
                played,
                Some(track.duration as f64),
                cur_play_id.as_deref(),
                positive,
                ctx_pair.0,
                &ctx_pair.1,
                is_wave,
            );
            let (wg, def_len, hist_len) = registry.yandex.wave_diagnostics_snapshot();
            (prep, registry.yandex.export_wave_history(), wg, def_len, hist_len, queued)
        };
        if let Ok(mut d) = state.rotor_diag.lock() {
            d.wave_generation = wg;
            d.deferred_feedback_count = def_len;
            d.recent_history_size = hist_len;
            if rotor_queued {
                d.rotor_feedback_queued += 1;
                if positive {
                    d.track_finished_queued += 1;
                } else {
                    d.skip_queued += 1;
                }
            }
        }
        if is_wave {
            let mut vault = state.vault.write().await;
            vault.data.wave_recent_history = exported_hist;
            let _ = vault.save();
        }
        let http_res = if let Some((client, url, token, dev_hdr, body)) = prepared {
            let res = crate::providers::yandex::YandexMusicProvider::send_prepared_post(
                client, url, token, dev_hdr, body,
            )
            .await;
            record_rotor_feedback_http(&state, "plays", res.clone());
            Some(res)
        } else {
            None
        };
        let fb_result = classify_feedback_result(rotor_queued, http_res.as_ref());
        if is_wave {
            let reason = switch_reason.unwrap_or_else(|| {
                if positive {
                    "trackFinished".to_string()
                } else {
                    "skip".to_string()
                }
            });
            if let Ok(mut rec) = state.wave_recorder.lock() {
                rec.record_track_event(
                    &track,
                    queue_pos,
                    played,
                    &reason,
                    &fb_result,
                    false,
                    was_prev_skipped,
                    false,
                );
            }
        }
    }
    Ok(())
}

/// trackStarted в rotor-сессию при старте волнового трека Яндекса (lock-free)
#[tauri::command]
pub async fn rotor_track_started(state: State<'_, AppState>, track: Track) -> Result<(), String> {
    let is_wave = {
        let player = state.player.read().await;
        *state.wave_active.read().await && player.playback_context.is_wave()
    };
    if track.source == SourceKind::Yandex && is_wave {
        let prepared = {
            let registry = state.registry.read().await;
            registry.yandex.prepare_track_started_request(&track.id)
        };
        if let Some((client, url, token, dev_hdr, body)) = prepared {
            let res = crate::providers::yandex::YandexMusicProvider::send_prepared_post(
                client, url, token, dev_hdr, body,
            )
            .await;
            record_rotor_feedback_http(&state, "trackStarted", res);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_rotor_diagnostics(
    state: State<'_, AppState>,
) -> Result<crate::player::RotorDiagnostics, String> {
    let (wg, def_len, hist_len) = {
        let reg = state.registry.read().await;
        reg.yandex.wave_diagnostics_snapshot()
    };
    let mut diag = state
        .rotor_diag
        .lock()
        .map_err(|_| "rotor_diag lock poisoned".to_string())?
        .clone();
    diag.wave_generation = wg;
    diag.deferred_feedback_count = def_len;
    diag.recent_history_size = hist_len;
    if let Ok(tracker) = state.wave_diversity.lock() {
        diag.raw_batch_windows = [20, 50, 100]
            .into_iter()
            .map(|w| compute_window_stats(&tracker.raw_samples, &tracker.skipped_ids, w))
            .collect();
        diag.queue_windows = [20, 50, 100]
            .into_iter()
            .map(|w| compute_window_stats(&tracker.queue_samples, &tracker.skipped_ids, w))
            .collect();
    }
    diag.raw_batch_windows = diag.raw_batch_windows.clone();
    Ok(diag)
}

#[tauri::command]
pub async fn get_wave_recorder_status(
    state: State<'_, AppState>,
) -> Result<crate::wave_recorder::WaveSessionSummary, String> {
    let diag = get_rotor_diagnostics(state.clone()).await?;
    let rec = state
        .wave_recorder
        .lock()
        .map_err(|_| "wave_recorder lock poisoned".to_string())?;
    Ok(rec.summary(&diag))
}

#[tauri::command]
pub async fn set_wave_recording(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<crate::wave_recorder::WaveSessionSummary, String> {
    let diag = get_rotor_diagnostics(state.clone()).await?;
    let mut rec = state
        .wave_recorder
        .lock()
        .map_err(|_| "wave_recorder lock poisoned".to_string())?;
    rec.set_recording(enabled);
    Ok(rec.summary(&diag))
}

#[tauri::command]
pub async fn export_wave_report(
    state: State<'_, AppState>,
    format: String,
) -> Result<String, String> {
    let diag = get_rotor_diagnostics(state.clone()).await?;
    let rec = state
        .wave_recorder
        .lock()
        .map_err(|_| "wave_recorder lock poisoned".to_string())?;
    if format.eq_ignore_ascii_case("json") {
        rec.export_json(&diag)
    } else {
        Ok(rec.export_txt(&diag))
    }
}

#[tauri::command]
pub async fn clear_wave_recorder(
    state: State<'_, AppState>,
) -> Result<crate::wave_recorder::WaveSessionSummary, String> {
    let diag = get_rotor_diagnostics(state.clone()).await?;
    let mut rec = state
        .wave_recorder
        .lock()
        .map_err(|_| "wave_recorder lock poisoned".to_string())?;
    rec.clear();
    Ok(rec.summary(&diag))
}

#[tauri::command]
pub fn get_diagnostics_overview(
    state: State<'_, AppState>,
) -> Result<crate::diagnostics_recorders::DiagnosticsOverview, String> {
    let mut rec = state
        .diagnostics_recorders
        .lock()
        .map_err(|_| "diagnostics_recorders lock poisoned".to_string())?;
    rec.flush_dirty();
    let mut ov = rec.overview();
    let astats = state.analysis_v2.stats();
    ov.queue.analysis_requested_count = astats.diagnostics.requested_count;
    ov.queue.analysis_pending_count = astats.diagnostics.pending_cache_count + astats.diagnostics.queue_depth;
    ov.queue.analysis_completed_count = astats.diagnostics.analyzed_tracks_count;
    ov.queue.analysis_failed_count = astats.diagnostics.failed_count;
    ov.queue.analysis_cache_hits = astats.diagnostics.cache_hits;
    ov.queue.analysis_last_failure_reason = astats.diagnostics.last_failure_reason;
    ov.automix.analysis_requests = ov.automix.analysis_requests.max(astats.diagnostics.requested_count);
    ov.automix.cache_hits = ov.automix.cache_hits.max(astats.diagnostics.cache_hits);
    ov.automix.cache_misses = ov.automix.cache_misses.max(astats.diagnostics.cache_misses);
    Ok(ov)
}

#[tauri::command]
pub fn set_diagnostics_enabled(
    state: State<'_, AppState>,
    automix_enabled: Option<bool>,
    queue_enabled: Option<bool>,
) -> Result<crate::diagnostics_recorders::DiagnosticsOverview, String> {
    let mut rec = state
        .diagnostics_recorders
        .lock()
        .map_err(|_| "diagnostics_recorders lock poisoned".to_string())?;
    rec.set_enabled(automix_enabled, queue_enabled);
    Ok(rec.overview())
}

#[tauri::command]
pub fn record_automix_diagnostic_event(
    state: State<'_, AppState>,
    event: crate::diagnostics_recorders::AutoMixEvent,
) -> Result<(), String> {
    if let Ok(mut rec) = state.diagnostics_recorders.lock() {
        rec.record_automix_event(event);
    }
    Ok(())
}

#[tauri::command]
pub fn clear_diagnostics_logs(
    state: State<'_, AppState>,
) -> Result<crate::diagnostics_recorders::DiagnosticsOverview, String> {
    let mut rec = state
        .diagnostics_recorders
        .lock()
        .map_err(|_| "diagnostics_recorders lock poisoned".to_string())?;
    rec.clear_all();
    Ok(rec.overview())
}

#[tauri::command]
pub fn open_diagnostics_folder(state: State<'_, AppState>) -> Result<String, String> {
    let dir = {
        let mut rec = state
            .diagnostics_recorders
            .lock()
            .map_err(|_| "diagnostics_recorders lock poisoned".to_string())?;
        rec.flush_dirty();
        rec.logs_dir().to_path_buf()
    };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open folder: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open folder: {e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open folder: {e}"))?;
    }
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
pub fn set_track_cache_enabled(state: State<'_, AppState>, enabled: bool) {
    state.track_cache.set_enabled(enabled);
}

#[tauri::command]
pub fn get_cache_stats(state: State<'_, AppState>) -> crate::track_cache::CacheStats {
    state.track_cache.stats()
}

#[tauri::command]
pub async fn set_audio_cache_limit(
    state: State<'_, AppState>,
    limit_mb: u64,
) -> Result<crate::track_cache::CacheStats, String> {
    state.track_cache.set_limit_mb(limit_mb);
    {
        let mut vault = state.vault.write().await;
        vault.data.audio_cache_limit_mb = Some(limit_mb);
        let _ = vault.save();
    }
    Ok(state.track_cache.stats())
}

#[tauri::command]
pub fn clear_audio_cache(state: State<'_, AppState>) -> crate::track_cache::CacheStats {
    state.track_cache.clear_audio();
    state.track_cache.stats()
}

#[tauri::command]
pub fn get_cache_dir(state: State<'_, AppState>) -> String {
    state.track_cache.dir_path()
}

#[tauri::command]
pub async fn pick_cache_dir(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите папку для хранения кэша Flowly")
        .pick_folder()
        .await;
    let Some(folder) = picked else {
        return Ok(None);
    };
    let path_str = folder.path().to_string_lossy().to_string();
    {
        let mut vault = state.vault.write().await;
        vault.data.custom_cache_dir = Some(path_str.clone());
        let _ = vault.save();
    }
    Ok(Some(path_str))
}

#[tauri::command]
pub async fn reset_cache_dir(state: State<'_, AppState>) -> Result<String, String> {
    {
        let mut vault = state.vault.write().await;
        vault.data.custom_cache_dir = None;
        let _ = vault.save();
    }
    Ok(state.app_data_dir.join("track_cache").to_string_lossy().to_string())
}

#[cfg(target_os = "windows")]
fn is_dev_target_exe(path_str: &str) -> bool {
    let lower = path_str.to_ascii_lowercase();
    lower.contains("\\target\\debug\\") || lower.contains("\\target\\release\\")
}

#[cfg(target_os = "windows")]
fn resolve_installed_autostart_exe() -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) {
        if let Ok(exe) = std::env::current_exe() {
            let s = exe.to_string_lossy();
            if !is_dev_target_exe(&s) && exe.is_file() {
                return Some(exe);
            }
        }
    }
    let mut candidates = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(std::path::PathBuf::from(&local).join("Flowly").join("flowly.exe"));
        candidates.push(std::path::PathBuf::from(local).join("Flowly").join("aura-music.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(std::path::PathBuf::from(&pf).join("Flowly").join("flowly.exe"));
        candidates.push(std::path::PathBuf::from(pf).join("Flowly").join("aura-music.exe"));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(std::path::PathBuf::from(&pf86).join("Flowly").join("flowly.exe"));
        candidates.push(std::path::PathBuf::from(pf86).join("Flowly").join("aura-music.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(target_os = "windows")]
pub fn migrate_legacy_autostart_exe() {
    if cfg!(debug_assertions) {
        return;
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(out) = Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Flowly",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    if is_dev_target_exe(&stdout) || !stdout.to_ascii_lowercase().contains("aura-music.exe") {
        return;
    }
    let Some(exe) = resolve_installed_autostart_exe() else {
        return;
    };
    if exe.file_name().and_then(|n| n.to_str()).map(|s| s.eq_ignore_ascii_case("flowly.exe")) != Some(true) {
        return;
    }
    let val = format!("\"{}\"", exe.to_string_lossy());
    let _ = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Flowly",
            "/t",
            "REG_SZ",
            "/d",
            &val,
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

#[tauri::command]
pub fn get_autostart_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Flowly",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if !out.status.success() {
                return false;
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            return !is_dev_target_exe(&stdout);
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[tauri::command]
pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if enabled {
            let exe = resolve_installed_autostart_exe().ok_or_else(|| {
                "Автозапуск доступен только для установленной standalone-версии Flowly".to_string()
            })?;
            let val = format!("\"{}\"", exe.to_string_lossy());
            let out = Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Flowly",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &val,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err("Не удалось записать ключ автозапуска".into());
            }
            Ok(true)
        } else {
            let _ = Command::new("reg")
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Flowly",
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            Ok(false)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Ok(false)
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetCheckItem {
    pub name: String,
    pub host: String,
    pub ok: bool,
    pub ms: Option<u64>,
    pub detail: String,
}

#[tauri::command]
pub async fn run_network_diagnostics() -> Vec<NetCheckItem> {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(5))
        .http1_only()
        .no_proxy()
        .dns_resolver(crate::network::proxy::shared_doh())
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let targets = [
        ("Яндекс Музыка API", "api.music.yandex.net", "https://api.music.yandex.net/account/status"),
        ("Яндекс OAuth", "oauth.yandex.ru", "https://oauth.yandex.ru"),
        ("Яндекс CDN (обложки)", "avatars.yandex.net", "https://avatars.yandex.net"),
        ("Flowly Auth (Supabase)", "vgdypuwsofnunubthwhr.supabase.co", "https://vgdypuwsofnunubthwhr.supabase.co/auth/v1/health"),
        ("DoH Cloudflare (1.1.1.1)", "1.1.1.1", "https://1.1.1.1/dns-query?name=api.music.yandex.net&type=A"),
        ("DoH Google (8.8.8.8)", "8.8.8.8", "https://8.8.8.8"),
    ];

    let mut futs = Vec::new();
    for (name, host, url) in targets {
        let c = client.clone();
        futs.push(async move {
            let start = std::time::Instant::now();
            match c.get(url).header("Accept", "application/dns-json").send().await {
                Ok(resp) => {
                    let ms = start.elapsed().as_millis() as u64;
                    let code = resp.status().as_u16();
                    NetCheckItem {
                        name: name.to_string(),
                        host: host.to_string(),
                        ok: code < 500,
                        ms: Some(ms),
                        detail: format!("HTTP {code}"),
                    }
                }
                Err(e) => NetCheckItem {
                    name: name.to_string(),
                    host: host.to_string(),
                    ok: false,
                    ms: None,
                    detail: e.to_string(),
                },
            }
        });
    }
    futures_util::future::join_all(futs).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupabaseHttpProxyResponse {
    pub status: u16,
    pub body: String,
}

#[tauri::command]
pub async fn supabase_http_proxy(
    url: String,
    method: String,
    headers: std::collections::HashMap<String, String>,
    body: Option<String>,
) -> Result<SupabaseHttpProxyResponse, String> {
    const MAX_REQ_BYTES: usize = 1024 * 1024;
    const MAX_RESP_BYTES: usize = 4 * 1024 * 1024;

    let parsed = url::Url::parse(&url).map_err(|_| "Некорректный URL".to_string())?;
    let path = parsed.path();
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("vgdypuwsofnunubthwhr.supabase.co")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || path.contains("..")
        || !(path.starts_with("/auth/v1/") || path.starts_with("/rest/v1/"))
    {
        return Err("Недопустимый URL для прокси авторизации".to_string());
    }

    let req_method = match method.trim().to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        "HEAD" => reqwest::Method::HEAD,
        _ => return Err("Недопустимый HTTP-метод".to_string()),
    };

    if let Some(ref b) = body {
        if b.len() > MAX_REQ_BYTES {
            return Err("Превышен допустимый размер тела запроса".to_string());
        }
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .connect_timeout(std::time::Duration::from_secs(10))
        .http1_only()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(crate::network::proxy::shared_doh())
        .user_agent("FlowlyMusicPlayer/0.1.0")
        .build()
        .map_err(|_| "Ошибка сборки HTTP-клиента".to_string())?;

    let mut req = client.request(req_method, parsed);
    for (k, v) in headers {
        let kl = k.trim().to_ascii_lowercase();
        let allowed = matches!(
            kl.as_str(),
            "apikey"
                | "authorization"
                | "content-type"
                | "accept"
                | "prefer"
                | "range"
                | "x-client-info"
        );
        if !allowed {
            continue;
        }
        if let (Ok(hk), Ok(hv)) = (
            reqwest::header::HeaderName::from_bytes(kl.as_bytes()),
            reqwest::header::HeaderValue::from_str(&v),
        ) {
            req = req.header(hk, hv);
        }
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let mut resp = req
        .send()
        .await
        .map_err(|e| format!("Сетевая ошибка (DNS/TLS): {}", e.without_url()))?;
    let status = resp.status().as_u16();
    if let Some(len) = resp.content_length() {
        if len > MAX_RESP_BYTES as u64 {
            return Err("Превышен допустимый размер ответа сервера".to_string());
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Ошибка чтения ответа: {}", e.without_url()))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_RESP_BYTES {
            return Err("Превышен допустимый размер ответа сервера".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    Ok(SupabaseHttpProxyResponse { status, body: text })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YandexDeviceCodeInfo {
    pub device_code: String,
    pub user_code: String,
    pub interval: u64,
    pub verification_url: String,
}

#[tauri::command]
pub async fn start_yandex_device_auth(
    state: State<'_, AppState>,
) -> Result<YandexDeviceCodeInfo, String> {
    let (device_code, user_code, interval) = {
        let reg = state.registry.read().await;
        reg.yandex.start_device_auth().await.map_err(|e| e.to_string())?
    };
    Ok(YandexDeviceCodeInfo {
        device_code,
        user_code,
        interval,
        verification_url: "https://ya.ru/device".to_string(),
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YandexDevicePollResult {
    pub done: bool,
    pub statuses: Option<Vec<SourceStatus>>,
}

#[tauri::command]
pub async fn poll_yandex_device_auth(
    state: State<'_, AppState>,
    device_code: String,
) -> Result<YandexDevicePollResult, String> {
    let maybe_token = {
        let reg = state.registry.read().await;
        reg.yandex
            .poll_device_auth(&device_code)
            .await
            .map_err(|e| e.to_string())?
    };
    let Some(token) = maybe_token else {
        return Ok(YandexDevicePollResult {
            done: false,
            statuses: None,
        });
    };

    let (account, device_id) = {
        let mut reg = state.registry.write().await;
        let (name, _uid) = reg
            .yandex
            .verify_and_fetch_account(&token)
            .await
            .map_err(|e| e.to_string())?;
        (name, reg.yandex.device_id().to_string())
    };
    {
        let mut vault = state.vault.write().await;
        vault.data.yandex_token = Some(token.clone());
        vault.data.yandex_account = Some(account);
        vault.data.yandex_device_id = Some(device_id);
        *state.lyrics_token.write().await = Some(token);
        let _ = vault.save();
    }
    let reg = state.registry.read().await;
    Ok(YandexDevicePollResult {
        done: true,
        statuses: Some(reg.all_statuses()),
    })
}

#[tauri::command]
pub async fn get_yandex_quality(state: State<'_, AppState>) -> Result<u8, String> {
    let reg = state.registry.read().await;
    Ok(reg.yandex.quality())
}

#[tauri::command]
pub async fn set_yandex_quality(state: State<'_, AppState>, quality: u8) -> Result<u8, String> {
    let q = quality.min(2);
    {
        let mut reg = state.registry.write().await;
        reg.yandex.set_quality(q);
    }
    {
        let mut vault = state.vault.write().await;
        vault.data.yandex_quality = Some(q);
        let _ = vault.save();
    }
    Ok(q)
}

#[tauri::command]
pub async fn sync_from_ynison(state: State<'_, AppState>) -> Result<PlayerState, String> {
    let (token, device_id) = {
        let vault = state.vault.read().await;
        let tok = vault
            .data
            .yandex_token
            .clone()
            .ok_or("Сначала войдите в Яндекс Музыку")?;
        let did = {
            let reg = state.registry.read().await;
            reg.yandex.device_id().to_string()
        };
        (tok, did)
    };
    let yn = crate::ynison::fetch_ynison_playing(&token, &device_id).await?;
    let raw_ids: Vec<String> = yn
        .track_ids
        .iter()
        .take(30)
        .map(|s| s.trim_start_matches("ym:").to_string())
        .collect();
    if raw_ids.is_empty() {
        return Err("В Ynison нет треков".into());
    }
    let tracks = {
        let reg = state.registry.read().await;
        let ids_param = raw_ids.join(",");
        let v = reg
            .yandex
            .yandex_get(&format!("/tracks?track-ids={ids_param}"))
            .await
            .map_err(|e| e.to_string())?;
        v["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(crate::providers::yandex::YandexMusicProvider::parse_track)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    if tracks.is_empty() {
        return Err("Не удалось загрузить треки из Ynison".into());
    }
    let target = tracks
        .get(yn.index)
        .or_else(|| tracks.first())
        .cloned()
        .unwrap();
    let mut res = play_track_inner(
        &state,
        target,
        Some(tracks),
        true,
        Some(crate::models::PlaybackContext::Custom {
            label: "ynison".to_string(),
        }),
    )
    .await?;
    {
        let mut pl = state.player.write().await;
        pl.position_sec = yn.progress_sec.min(pl.current_track.as_ref().map(|t| t.duration).unwrap_or(0));
        res.position_sec = pl.position_sec;
    }
    Ok(res)
}

#[tauri::command]
pub async fn get_discord_rpc_status(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.discord_rpc.connection_status())
}

#[tauri::command]
pub async fn cache_liked_tracks(state: State<'_, AppState>) -> Result<(usize, usize), String> {
    let mut tracks = {
        let vault = state.vault.read().await;
        vault.data.liked_tracks.clone()
    };
    let remote = {
        let mut reg = state.registry.write().await;
        reg.fetch_library(LibrarySection::LikedSongs, None).await
    };
    {
        let mut seen: std::collections::HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
        for t in remote {
            if seen.insert(t.id.clone()) {
                tracks.push(t);
            }
        }
    }

    let total = tracks.len();
    let cache = state.track_cache.clone();
    if !cache.is_enabled() {
        return Err("Аудиокэш выключен (лимит 0 MB)".into());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("Mozilla/5.0")
        .build()
        .map_err(|e| e.to_string())?;

    let mut newly_cached = 0usize;
    for tr in tracks.into_iter().take(150) {
        if tr.source == SourceKind::Local {
            continue;
        }
        let url_opt =
            ProviderRegistry::resolve_playback_url_lockfree(&state.registry, tr.source, &tr.id)
                .await
                .ok()
                .flatten();
        let Some(url) = url_opt else { continue };
        if !url.starts_with("http") {
            continue;
        }
        if cache.get_cached(&url).is_some() {
            continue;
        }
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                let mime = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("audio/mpeg")
                    .to_string();
                if let Ok(bytes) = resp.bytes().await {
                    if !bytes.is_empty() {
                        cache.store_bytes(&url, &mime, &bytes).await;
                        newly_cached += 1;
                    }
                }
            }
        }
    }

    Ok((newly_cached, total))
}

#[tauri::command]
pub async fn get_web_remote_status(
    remote: State<'_, crate::web_remote::WebRemoteHandle>,
) -> Result<crate::web_remote::WebRemoteStatus, String> {
    Ok(remote.status().await)
}

#[tauri::command]
pub async fn set_web_remote_enabled(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    remote: State<'_, crate::web_remote::WebRemoteHandle>,
    enabled: bool,
) -> Result<crate::web_remote::WebRemoteStatus, String> {
    remote
        .set_enabled(enabled, app, std::sync::Arc::clone(&state.player))
        .await
}

#[tauri::command]
pub async fn find_track_clip(
    state: State<'_, AppState>,
    track_id: String,
    artist: String,
    title: String,
    duration_sec: u64,
    force: Option<bool>,
) -> Result<Option<crate::youtube_clip::ClipInfo>, String> {
    crate::youtube_clip::find_and_resolve_clip(
        &state.app_data_dir,
        state.audio_proxy_port,
        &track_id,
        &artist,
        &title,
        duration_sec,
        force.unwrap_or(false),
    )
    .await
}

const BETA_OTA_ENDPOINT: &str =
    "https://github.com/whoisquickyyy/flowly/releases/download/beta/latest.json";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtaUpdateInfo {
    pub version: String,
    pub body: Option<String>,
    pub date: Option<String>,
}

fn format_ota_error(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        return format!("Таймаут подключения к GitHub Updates (проверьте интернет или VPN): {err}");
    }
    if lower.contains("signature") || lower.contains("minisign") || lower.contains("pubkey") {
        return format!("Ошибка проверки цифровой подписи обновления: {err}");
    }
    if lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("tls")
        || lower.contains("hyper")
        || lower.contains("reqwest")
    {
        return format!("Не удалось связаться с сервером обновлений GitHub (попробуйте сменить сеть или VPN): {err}");
    }
    err.to_string()
}

fn build_ota_updater(
    app: &tauri::AppHandle,
    beta: bool,
    timeout: std::time::Duration,
) -> Result<tauri_plugin_updater::Updater, String> {
    use tauri_plugin_updater::UpdaterExt;
    let mut builder = app.updater_builder().timeout(timeout);
    if beta {
        let url = url::Url::parse(BETA_OTA_ENDPOINT).map_err(|e| e.to_string())?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    builder.build().map_err(|e| format_ota_error(&e.to_string()))
}

#[tauri::command]
pub async fn check_ota_update(
    app: tauri::AppHandle,
    beta: bool,
) -> Result<Option<OtaUpdateInfo>, String> {
    let updater = build_ota_updater(&app, beta, std::time::Duration::from_secs(15))?;
    let update = updater
        .check()
        .await
        .map_err(|e| format_ota_error(&e.to_string()))?;
    Ok(update.map(|u| OtaUpdateInfo {
        version: u.version,
        body: u.body,
        date: u.date.map(|d| d.to_string()),
    }))
}

#[tauri::command]
pub async fn install_ota_update(app: tauri::AppHandle, beta: bool) -> Result<bool, String> {
    use tauri::Emitter;
    let updater = build_ota_updater(&app, beta, std::time::Duration::from_secs(180))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format_ota_error(&e.to_string()))?
    else {
        return Ok(false);
    };
    let mut downloaded: usize = 0;
    let app_handle = app.clone();
    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length);
                if let Some(total) = content_length.filter(|&t| t > 0) {
                    let pct = ((downloaded as f64 / total as f64) * 100.0).round().min(100.0) as u8;
                    let _ = app_handle.emit("ota-progress", pct);
                }
            },
            || {},
        )
        .await
        .map_err(|e| format_ota_error(&e.to_string()))?;
    Ok(true)
}

#[tauri::command]
pub async fn get_audio_engine_backend(state: State<'_, AppState>) -> Result<String, String> {
    let ctrl = state.native_audio.lock().await;
    Ok(ctrl.backend().as_str().to_string())
}

#[tauri::command]
pub async fn set_audio_engine_backend(
    state: State<'_, AppState>,
    backend: String,
) -> Result<String, String> {
    let next = crate::native_audio::AudioEngineBackend::from_str_lossy(&backend);
    let mut ctrl = state.native_audio.lock().await;
    ctrl.set_backend(next);
    Ok(ctrl.backend().as_str().to_string())
}

fn claim_native_load_token(
    watermark: &std::sync::Mutex<(u64, u64)>,
    client_epoch: Option<u64>,
    client_seq: Option<u64>,
) -> (u64, u64) {
    let mut guard = watermark.lock().unwrap_or_else(|e| e.into_inner());
    let epoch = client_epoch.unwrap_or(guard.0);
    let seq = match client_seq {
        Some(s) if s > 0 => s,
        _ => {
            if epoch > guard.0 {
                1
            } else {
                guard.1.saturating_add(1)
            }
        }
    };
    if epoch > guard.0 || (epoch == guard.0 && seq > guard.1) {
        *guard = (epoch, seq);
    }
    (epoch, seq)
}

fn is_native_load_token_current(
    watermark: &std::sync::Mutex<(u64, u64)>,
    token: (u64, u64),
) -> bool {
    let guard = watermark.lock().unwrap_or_else(|e| e.into_inner());
    token.0 > guard.0 || (token.0 == guard.0 && token.1 >= guard.1)
}

#[tauri::command]
pub async fn native_audio_load_and_play(
    state: State<'_, AppState>,
    url: String,
    volume: u8,
    start_playing: bool,
    load_epoch: Option<u64>,
    load_seq: Option<u64>,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let token = claim_native_load_token(&state.native_load_watermark, load_epoch, load_seq);
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        let mut ctrl = state.native_audio.lock().await;
        return Ok(ctrl.diagnostics());
    }
    // Stop any previous track immediately before async HTTP open so UI and audio never desync on slow/failing loads.
    {
        let mut ctrl = state.native_audio.lock().await;
        if !is_native_load_token_current(&state.native_load_watermark, token) {
            return Ok(ctrl.diagnostics());
        }
        ctrl.stop();
    }
    let rt = tokio::runtime::Handle::current();
    let prepared = crate::native_audio::prepare_native_source(&url, rt).await?;
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        let mut ctrl = state.native_audio.lock().await;
        return Ok(ctrl.diagnostics());
    }
    let ctrl_arc = std::sync::Arc::clone(&state.native_audio);
    let wm_arc = std::sync::Arc::clone(&state.native_load_watermark);
    tokio::task::spawn_blocking(move || {
        let mut ctrl = ctrl_arc.blocking_lock();
        if !is_native_load_token_current(&wm_arc, token) {
            return Ok(ctrl.diagnostics());
        }
        ctrl.load_prepared(prepared, volume, start_playing)?;
        Ok(ctrl.diagnostics())
    })
    .await
    .map_err(|e| format!("native audio task join error: {e}"))?
}

#[tauri::command]
pub async fn native_audio_manual_skip_load(
    state: State<'_, AppState>,
    url: String,
    volume: u8,
    style: Option<String>,
    load_epoch: Option<u64>,
    load_seq: Option<u64>,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let token = claim_native_load_token(&state.native_load_watermark, load_epoch, load_seq);
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        let mut ctrl = state.native_audio.lock().await;
        return Ok(ctrl.diagnostics());
    }
    let rt = tokio::runtime::Handle::current();
    let prepared = match crate::native_audio::prepare_native_source(&url, rt).await {
        Ok(p) => p,
        Err(e) => {
            if is_native_load_token_current(&state.native_load_watermark, token) {
                let mut ctrl = state.native_audio.lock().await;
                ctrl.stop();
            }
            return Err(e);
        }
    };
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        let mut ctrl = state.native_audio.lock().await;
        return Ok(ctrl.diagnostics());
    }
    let skip_style = match style.as_deref() {
        Some("vinyl-brake") => flowly_audio::ManualSkipStyle::VinylBrake,
        Some("tape-whoosh") => flowly_audio::ManualSkipStyle::TapeWhoosh,
        Some("clean-whip") => flowly_audio::ManualSkipStyle::CleanWhip,
        Some("echo-tail") => flowly_audio::ManualSkipStyle::EchoTail,
        _ => flowly_audio::ManualSkipStyle::FilterCut,
    };
    let ctrl_arc = std::sync::Arc::clone(&state.native_audio);
    let wm_arc = std::sync::Arc::clone(&state.native_load_watermark);
    tokio::task::spawn_blocking(move || {
        let mut ctrl = ctrl_arc.blocking_lock();
        if !is_native_load_token_current(&wm_arc, token) {
            return Ok(ctrl.diagnostics());
        }
        if let Err(e) = ctrl.load_and_manual_skip_prepared(prepared, volume, skip_style) {
            ctrl.stop();
            return Err(e);
        }
        Ok(ctrl.diagnostics())
    })
    .await
    .map_err(|e| format!("native audio manual skip join error: {e}"))?
}

#[tauri::command]
pub async fn native_audio_set_playing(
    state: State<'_, AppState>,
    playing: bool,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.set_playing(playing);
    Ok(ctrl.diagnostics())
}

#[tauri::command]
pub async fn native_audio_seek(
    state: State<'_, AppState>,
    position_sec: f64,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let ctrl_arc = std::sync::Arc::clone(&state.native_audio);
    tokio::task::spawn_blocking(move || {
        let mut ctrl = ctrl_arc.blocking_lock();
        ctrl.seek(position_sec)?;
        Ok(ctrl.diagnostics())
    })
    .await
    .map_err(|e| format!("native audio seek join error: {e}"))?
}

#[tauri::command]
pub async fn native_audio_preload(
    state: State<'_, AppState>,
    url: String,
    cue_sec: Option<f64>,
    load_epoch: Option<u64>,
    load_seq: Option<u64>,
) -> Result<(), String> {
    let token = {
        let guard = state
            .native_load_watermark
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (load_epoch.unwrap_or(guard.0), load_seq.unwrap_or(guard.1))
    };
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        return Ok(());
    }
    let rt = tokio::runtime::Handle::current();
    let prepared = crate::native_audio::prepare_native_source(&url, rt).await?;
    if !is_native_load_token_current(&state.native_load_watermark, token) {
        return Ok(());
    }
    let ctrl_arc = std::sync::Arc::clone(&state.native_audio);
    let wm_arc = std::sync::Arc::clone(&state.native_load_watermark);
    let cue = cue_sec.unwrap_or(0.0);
    tokio::task::spawn_blocking(move || {
        let mut ctrl = ctrl_arc.blocking_lock();
        if !is_native_load_token_current(&wm_arc, token) {
            return Ok(());
        }
        ctrl.preload_prepared_at_cue(prepared, cue)
    })
    .await
    .map_err(|e| format!("native audio preload join error: {e}"))?
}

#[tauri::command]
pub async fn native_audio_schedule_transition(
    state: State<'_, AppState>,
    preset: String,
    curve: String,
    delay_sec: f64,
    duration_sec: f64,
) -> Result<u64, String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.schedule_fx_transition(&preset, &curve, delay_sec, duration_sec)
}

#[tauri::command]
pub async fn native_audio_schedule_recipe_transition(
    state: State<'_, AppState>,
    mut from_track: Track,
    mut to_track: Track,
    preferred_crossfade_sec: f64,
    from_position_sec: Option<f64>,
    timeline_mode: Option<String>,
    delay_sec: f64,
) -> Result<u64, String> {
    fill_missing_playback_url(&state, &mut from_track).await;
    fill_missing_playback_url(&state, &mut to_track).await;
    let target_lufs = state.effects.read().await.loudness_target_lufs;
    let (account_scope, quality, auth_epoch) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
        )
    };
    let (queue_gen, cur_pos) = {
        let p = state.player.read().await;
        (p.queue_generation, p.position_sec as f64)
    };
    let plan = state.analysis_v2.plan_core_transition(
        &from_track,
        &to_track,
        preferred_crossfade_sec,
        from_position_sec.unwrap_or(cur_pos),
        target_lufs,
        &account_scope,
        quality,
        auth_epoch,
        queue_gen,
        timeline_mode.as_deref(),
    );
    let mut ctrl = state.native_audio.lock().await;
    ctrl.schedule_recipe_transition(
        &plan.recipe,
        delay_sec,
        plan.duration_sec,
        plan.from_bpm,
        plan.target_tempo_ratio,
    )
}

#[tauri::command]
pub async fn native_audio_set_eq(
    state: State<'_, AppState>,
    enabled: bool,
    preamp_db: f64,
    bands_db: Vec<f64>,
    bass_boost_db: f64,
) -> Result<(), String> {
    let mut bands = [0.0f64; 10];
    for (i, v) in bands_db.iter().take(10).enumerate() {
        bands[i] = *v;
    }
    let mut ctrl = state.native_audio.lock().await;
    ctrl.set_master_eq(enabled, preamp_db, bands, bass_boost_db);
    Ok(())
}

#[tauri::command]
pub async fn native_audio_set_normalization(
    state: State<'_, AppState>,
    deck: String,
    gain_linear: f32,
) -> Result<(), String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.set_deck_normalization(&deck, gain_linear);
    Ok(())
}

#[tauri::command]
pub async fn native_audio_set_volume(
    state: State<'_, AppState>,
    volume: u8,
) -> Result<(), String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.set_volume(volume);
    Ok(())
}

#[tauri::command]
pub async fn native_audio_cancel_transition(state: State<'_, AppState>) -> Result<(), String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.cancel_transition();
    Ok(())
}

#[tauri::command]
pub async fn native_audio_complete_transition_and_seek(
    state: State<'_, AppState>,
    position_sec: f64,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let ctrl_arc = std::sync::Arc::clone(&state.native_audio);
    tokio::task::spawn_blocking(move || {
        let mut ctrl = ctrl_arc.blocking_lock();
        ctrl.complete_transition_and_seek(position_sec)?;
        Ok(ctrl.diagnostics())
    })
    .await
    .map_err(|e| format!("native audio task join error: {e}"))?
}

#[tauri::command]
pub async fn native_audio_stop(state: State<'_, AppState>) -> Result<(), String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.stop();
    Ok(())
}

#[tauri::command]
pub async fn get_native_audio_diagnostics(
    state: State<'_, AppState>,
) -> Result<crate::native_audio::NativeAudioDiagnostics, String> {
    let mut ctrl = state.native_audio.lock().await;
    Ok(ctrl.diagnostics())
}

async fn ensure_cached_audio_for_prerender(
    track: &Track,
    track_cache: &crate::track_cache::TrackCache,
    account_scope: &str,
    quality: u8,
    auth_epoch: u64,
    yandex_client: &reqwest::Client,
    soundcloud_client: &reqwest::Client,
) -> Option<std::path::PathBuf> {
    if let Some(p) = crate::analysis_v2::AnalysisCoordinator::resolve_ready_audio_path(
        track,
        track_cache,
        account_scope,
        quality,
        auth_epoch,
    ) {
        return Some(p);
    }
    let url = track.playback_url.as_deref()?.trim();
    if url.is_empty() || url.to_ascii_lowercase().contains(".m3u8") || url.starts_with("local://")
    {
        return None;
    }
    let (source_tag, client) = match track.source {
        SourceKind::Yandex => ("yandex", yandex_client),
        SourceKind::SoundCloud => ("soundcloud", soundcloud_client),
        SourceKind::Local => return None,
    };
    let scoped_key =
        crate::track_cache::TrackCache::scoped_key(source_tag, account_scope, quality, url);
    let allow_legacy = quality == 0 && auth_epoch <= 1;
    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        client.get(url).send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() < 16 * 1024 || bytes.len() > 60 * 1024 * 1024 {
        return None;
    }
    track_cache.v2().store_bytes_atomic(&scoped_key, &bytes).ok()?;
    track_cache
        .get_cached_scoped(&scoped_key, url, allow_legacy)
        .map(|(p, _)| p)
}

#[tauri::command]
pub async fn prerender_hybrid_transition(
    state: State<'_, AppState>,
    mut from_track: Track,
    mut to_track: Track,
    preferred_crossfade_sec: f64,
    from_position_sec: Option<f64>,
    timeline_mode: Option<String>,
) -> Result<Option<crate::analysis_v2::PrerenderResultDto>, String> {
    fill_missing_playback_url(&state, &mut from_track).await;
    fill_missing_playback_url(&state, &mut to_track).await;
    let (account_scope, quality, auth_epoch, yandex_client, soundcloud_client) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
            reg.yandex.client().clone(),
            reg.soundcloud.client().clone(),
        )
    };
    let (from_ready, to_ready) = tokio::join!(
        ensure_cached_audio_for_prerender(
            &from_track,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            &yandex_client,
            &soundcloud_client,
        ),
        ensure_cached_audio_for_prerender(
            &to_track,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            &yandex_client,
            &soundcloud_client,
        ),
    );
    if from_ready.is_none() || to_ready.is_none() {
        return Ok(None);
    }
    let (queue_gen, cur_pos) = {
        let p = state.player.read().await;
        (p.queue_generation, p.position_sec as f64)
    };
    let (normalize_volume, target_lufs) = {
        let eff = state.effects.read().await;
        (eff.normalize_volume, eff.loudness_target_lufs)
    };
    async fn resolve_track_norm_gain(
        tr: &Track,
        cache: &crate::loudness::LoudnessCache,
        normalize_volume: bool,
        target_lufs: f64,
    ) -> Option<f64> {
        if !normalize_volume {
            return Some(1.0);
        }
        let key = crate::loudness::effective_loudness_cache_key(tr);
        if let Some(info) = cache.get_by_key(&key).await {
            let (_, gl) = crate::loudness::compute_gain_with_peak(
                info.integrated_lufs,
                info.true_peak,
                target_lufs,
            );
            return Some(gl);
        }
        if tr.source == SourceKind::Yandex && key.ends_with(&format!("yandex:{}", tr.id)) {
            if let Some((lufs, tp)) =
                crate::providers::yandex::YandexMusicProvider::cached_r128_hint(&tr.id)
            {
                let (_, gl) = crate::loudness::compute_gain_with_peak(lufs, tp, target_lufs);
                return Some(gl);
            }
        }
        None
    }
    let (override_out_gain, override_in_gain) = tokio::join!(
        resolve_track_norm_gain(&from_track, &state.loudness_cache, normalize_volume, target_lufs),
        resolve_track_norm_gain(&to_track, &state.loudness_cache, normalize_volume, target_lufs),
    );
    let out = state
        .analysis_v2
        .prerender_transition_with_gains_async(
            &from_track,
            &to_track,
            preferred_crossfade_sec,
            from_position_sec.unwrap_or(cur_pos),
            normalize_volume,
            target_lufs,
            override_out_gain,
            override_in_gain,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            queue_gen,
            timeline_mode.as_deref(),
        )
        .await;
    if let Some(ref pr) = out {
        crate::native_audio::trace_file_log(&format!(
            "[automix-prerender] ready from={} to={} out={:.2}s in_resume={:.2}s dur={:.2}s rtf={:.3} time={:.1}ms hit={} bytes={}",
            from_track.id,
            to_track.id,
            pr.out_start_sec,
            pr.in_resume_sec,
            pr.duration_sec,
            pr.rtf,
            pr.render_time_ms,
            pr.cache_hit,
            pr.cache_bytes,
        ));
    }
    Ok(out)
}

#[tauri::command]
pub async fn cancel_hybrid_prerender(state: State<'_, AppState>) -> Result<u64, String> {
    Ok(state.analysis_v2.cancel_prerender())
}

#[tauri::command]
pub async fn get_hybrid_prerender_stats(
    state: State<'_, AppState>,
) -> Result<crate::analysis_v2::PrerenderStatsDto, String> {
    Ok(state.analysis_v2.prerender_stats())
}

#[tauri::command]
pub async fn clear_hybrid_prerender_cache(state: State<'_, AppState>) -> Result<(), String> {
    state.analysis_v2.clear_prerender_cache();
    Ok(())
}

#[tauri::command]
pub async fn inspect_transition_quality_lab(
    state: State<'_, AppState>,
    mut from_track: Track,
    mut to_track: Track,
    preferred_crossfade_sec: f64,
    from_position_sec: Option<f64>,
    timeline_mode: Option<String>,
    force_recipe: Option<String>,
    export_wav: Option<bool>,
) -> Result<Option<crate::analysis_v2::TransitionQualityLabDto>, String> {
    fill_missing_playback_url(&state, &mut from_track).await;
    fill_missing_playback_url(&state, &mut to_track).await;
    let target_lufs = state.effects.read().await.loudness_target_lufs;
    let (account_scope, quality, auth_epoch, yandex_client, soundcloud_client) = {
        let reg = state.registry.read().await;
        (
            reg.yandex.account_scope(),
            reg.yandex.quality(),
            reg.yandex.auth_epoch(),
            reg.yandex.client().clone(),
            reg.soundcloud.client().clone(),
        )
    };
    let (from_ready, to_ready) = tokio::join!(
        ensure_cached_audio_for_prerender(
            &from_track,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            &yandex_client,
            &soundcloud_client,
        ),
        ensure_cached_audio_for_prerender(
            &to_track,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            &yandex_client,
            &soundcloud_client,
        ),
    );
    if from_ready.is_none() || to_ready.is_none() {
        return Ok(None);
    }
    let (queue_gen, cur_pos) = {
        let p = state.player.read().await;
        (p.queue_generation, p.position_sec as f64)
    };
    Ok(state
        .analysis_v2
        .inspect_quality_lab_async(
            &from_track,
            &to_track,
            preferred_crossfade_sec,
            from_position_sec.unwrap_or(cur_pos),
            target_lufs,
            &state.track_cache,
            &account_scope,
            quality,
            auth_epoch,
            queue_gen,
            timeline_mode.as_deref(),
            force_recipe.as_deref(),
            export_wav.unwrap_or(false),
        )
        .await)
}

#[tauri::command]
pub async fn native_audio_schedule_prerender_transition(
    state: State<'_, AppState>,
    wav_path: String,
    delay_sec: f64,
    recipe_name: String,
) -> Result<u64, String> {
    let mut ctrl = state.native_audio.lock().await;
    ctrl.schedule_prerender_transition(&wav_path, delay_sec, &recipe_name)
}

#[cfg(test)]
mod wave_regression_tests {
    use super::*;
    use crate::wave_recorder::WaveRecorder;
    use std::collections::HashSet;

    fn dummy_track(id: &str, artist: &str) -> Track {
        Track {
            id: id.to_string(),
            title: format!("Title {id}"),
            artist: artist.to_string(),
            album: String::new(),
            artwork: String::new(),
            duration: 180,
            source: SourceKind::Yandex,
            genre: None,
            release_year: None,
            playback_url: None,
            external_url: String::new(),
            audio_quality: None,
            rating: None,
            accent_color: String::new(),
            background_video_url: None,
            version: None,
            disc: None,
        }
    }

    #[test]
    fn wave_skip_never_rewinds_queue_to_start() {
        // Even if RepeatMode::All was left in player state, Wave never wraps to index 0
        assert_eq!(pick_next_index_no_shuffle(Some(2), 5, RepeatMode::All, true), Some(3));
        assert_eq!(pick_next_index_no_shuffle(Some(4), 5, RepeatMode::All, true), None);
        assert_eq!(pick_next_index_no_shuffle(None, 5, RepeatMode::All, true), None);
    }

    #[test]
    fn wave_dislike_never_rewinds_queue_to_start() {
        let mut queue = vec![
            dummy_track("ym:1", "A"),
            dummy_track("ym:2", "B"),
            dummy_track("ym:3", "C"),
        ];
        let removed_idx = queue.iter().position(|t| t.id == "ym:2").unwrap();
        queue.retain(|t| t.id != "ym:2");
        // Next track after disliking index 1 ("ym:2") is index 1 ("ym:3"), never index 0 ("ym:1")
        assert_eq!(queue[removed_idx].id, "ym:3");
        // Disliking the last track in Wave stops instead of wrapping to index 0
        let last_idx = queue.iter().position(|t| t.id == "ym:3").unwrap();
        queue.retain(|t| t.id != "ym:3");
        let next_after_last = if last_idx < queue.len() { Some(last_idx) } else { None };
        assert_eq!(next_after_last, None);
    }

    #[test]
    fn wave_exhaustion_stops_instead_of_looping_old_tracks() {
        assert_eq!(pick_next_index_no_shuffle(Some(9), 10, RepeatMode::All, true), None);
        assert_eq!(pick_next_index_no_shuffle(Some(9), 10, RepeatMode::Off, true), None);
        // Non-wave library with RepeatMode::All still wraps normally
        assert_eq!(pick_next_index_no_shuffle(Some(9), 10, RepeatMode::All, false), Some(0));
    }

    #[test]
    fn wave_feedback_distinguishes_queued_accepted_timeout_and_failed() {
        assert_eq!(classify_feedback_result(true, None), "queued");
        assert_eq!(classify_feedback_result(true, Some(&Ok(200))), "accepted");
        assert_eq!(
            classify_feedback_result(true, Some(&Err("timeout".into()))),
            "queued (plays timeout)"
        );
        assert_eq!(
            classify_feedback_result(false, Some(&Err("timeout".into()))),
            "timeout"
        );
        assert_eq!(
            classify_feedback_result(false, Some(&Err("HTTP 400: bad".into()))),
            "failed (HTTP 400: bad)"
        );
    }

    #[test]
    fn queue_append_preserves_current_entry_and_bumps_revision() {
        let seq = std::sync::atomic::AtomicU64::new(1);
        let mut p = PlayerState::default();
        p.queue = vec![dummy_track("ym:1", "A"), dummy_track("ym:2", "B")];
        p.current_track = Some(p.queue[0].clone());
        let (r0, r1) = sync_queue_entries_and_bump_revision(&mut p, &seq, true);
        assert_eq!(r0, 0);
        assert_eq!(r1, 1);
        let cur_qe = p.current_queue_entry_id.clone().unwrap();

        // Append a new track: currentQueueEntryId must stay identical, revision bumps
        p.queue.push(dummy_track("ym:3", "C"));
        let (r1b, r2) = sync_queue_entries_and_bump_revision(&mut p, &seq, false);
        assert_eq!(r1b, 1);
        assert_eq!(r2, 2);
        assert_eq!(p.current_queue_entry_id.as_deref(), Some(cur_qe.as_str()));
        assert_eq!(p.queue_entry_ids.len(), 3);
    }

    #[test]
    fn wave_plays_payload_has_play_id_iso_timestamp_and_track_length() {
        let ym = flowly_core::providers::yandex::YandexMusicProvider::new(
            flowly_core::models::ProxyConfig::direct(),
            Some("test-token".into()),
            None,
        );
        let (_client, url, _tok, _dev, body) = ym
            .prepare_play_report_request_with_duration(
                "ym:12345",
                42.5,
                Some(210.0),
                false,
                "radio",
                "user:onyourwave",
                true,
            )
            .expect("prepared request");
        assert!(url.contains("/plays?clientNow="));
        let client_now = url.split("clientNow=").nth(1).unwrap_or("");
        assert_eq!(client_now.len(), 24);
        assert!(client_now.ends_with('Z'));
        let play = &body["plays"][0];
        assert_eq!(play["trackId"], "12345");
        assert!(play["playId"].as_str().unwrap_or("").len() >= 32);
        assert_eq!(play["trackLengthSeconds"], 210.0);
        assert_eq!(play["totalPlayedSeconds"], 42.5);
        assert!(play["timestamp"].as_str().unwrap_or("").ends_with('Z'));
        assert_eq!(play["changeReason"], "skip");
    }

    #[tokio::test]
    async fn long_running_wave_200_transitions_no_stall_or_rewind() {
        let dir = std::env::temp_dir().join(format!("flowly_wave_200_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let batch_seq = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let batch_seq_srv = std::sync::Arc::clone(&batch_seq);
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let req = String::from_utf8_lossy(&buf);
                let body = if req.contains("/rotor/session/") && req.contains("/feedback") {
                    r#"{"result":"ok"}"#.to_string()
                } else {
                    let b_idx = batch_seq_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let start_id = b_idx * 5 + 1;
                    let items: Vec<String> = (0..5)
                        .map(|i| {
                            let id = start_id + i;
                            format!(
                                r#"{{"track":{{"id":"{id}","title":"Track {id}","durationMs":180000,"artists":[{{"name":"Artist {id}"}}]}}}}"#
                            )
                        })
                        .collect();
                    format!(
                        r#"{{"result":{{"radioSessionId":"sess-200","batchId":"batch-{b_idx}","sequence":[{}]}}}}"#,
                        items.join(",")
                    )
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let state = AppState::new(dir.clone(), 0);
        {
            let mut reg = state.registry.write().await;
            reg.yandex.set_credentials(Some("mock-token".into()), None, None);
            reg.yandex.set_rotor_base_url(format!("http://{addr}"));
        }

        // Start wave
        let (init_tracks, _) = crate::providers::ProviderRegistry::fetch_wave_batch_lockfree_with_raw(
            &state.registry,
            Some(SourceKind::Yandex),
            &HashSet::new(),
            None,
            &std::collections::HashMap::new(),
        )
        .await
        .unwrap();
        *state.wave_active.write().await = true;
        {
            let mut p = state.player.write().await;
            p.playback_context = crate::models::PlaybackContext::WavePersonal;
            p.queue = init_tracks;
            p.current_track = Some(p.queue[0].clone());
            p.is_playing = true;
            sync_queue_entries_and_bump_revision(&mut p, &state.queue_entry_seq, true);
        }

        let mut seen_ids = HashSet::new();
        let mut last_rev = 0u64;
        for step in 0..200 {
            let need_refill = {
                let p = state.player.read().await;
                let cur_idx = p
                    .current_track
                    .as_ref()
                    .and_then(|c| p.queue.iter().position(|t| t.id == c.id))
                    .unwrap();
                assert!(p.queue_revision >= last_rev);
                last_rev = p.queue_revision;
                assert!(p.current_queue_entry_id.as_ref().is_some_and(|qe| p.queue_entry_ids.contains(qe)));
                assert!(p.queue.len() <= 120, "Queue grew unbounded at step {step}");
                cur_idx + 5 >= p.queue.len()
            };
            if need_refill {
                let ok = refill_wave_if_needed(&state).await.unwrap();
                assert!(ok, "Refill failed at step {step}");
            }
            let next_track_item = {
                let mut p = state.player.write().await;
                let cur_idx = p
                    .current_track
                    .as_ref()
                    .and_then(|c| p.queue.iter().position(|t| t.id == c.id));
                let next_idx = pick_next_index_no_shuffle(cur_idx, p.queue.len(), RepeatMode::All, true)
                    .expect("Wave must have next track across 200 transitions");
                let nt = p.queue[next_idx].clone();
                if let Some(cur) = p.current_track.clone() {
                    let mut h = state.play_history.write().await;
                    h.push(cur);
                    if h.len() > 100 {
                        h.remove(0);
                    }
                }
                p.current_track = Some(nt.clone());
                sync_queue_entries_and_bump_revision(&mut p, &state.queue_entry_seq, false);
                nt
            };
            assert!(
                seen_ids.insert(next_track_item.id.clone()),
                "Track {} repeated/rewound at step {step}",
                next_track_item.id
            );
            // Simulate dislike at step 28 (~29 tracks)
            if step == 28 {
                let mut p = state.player.write().await;
                let cur_id = p.current_track.as_ref().unwrap().id.clone();
                let r_idx = p.queue.iter().position(|t| t.id == cur_id).unwrap();
                p.queue.remove(r_idx);
                if r_idx < p.queue_entry_ids.len() {
                    p.queue_entry_ids.remove(r_idx);
                }
                if r_idx >= p.queue.len() {
                    drop(p);
                    let _ = refill_wave_if_needed(&state).await;
                    let mut p2 = state.player.write().await;
                    p2.current_track = Some(p2.queue[r_idx].clone());
                    sync_queue_entries_and_bump_revision(&mut p2, &state.queue_entry_seq, false);
                } else {
                    p.current_track = Some(p.queue[r_idx].clone());
                    sync_queue_entries_and_bump_revision(&mut p, &state.queue_entry_seq, false);
                }
            }
        }
        assert_eq!(seen_ids.len(), 200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    #[ignore = "hits live Yandex Music API using local vault credentials"]
    async fn real_yandex_plays_and_rotor_smoke_test() {
        let app_data = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.flowly.music");
        let store = crate::auth::SecretStore::load(app_data);
        let token = store.data.yandex_token.clone().expect("yandex_token in vault");
        let mut ym = flowly_core::providers::yandex::YandexMusicProvider::new(
            flowly_core::models::ProxyConfig::direct(),
            Some(token),
            None,
        );
        if let Some(did) = store.data.yandex_device_id.clone() {
            ym.set_device_id(did);
        }
        let (client, url, tok, dev_hdr, body) = ym
            .prepare_play_report_request_full(
                "ym:559303",
                12.0,
                Some(200.0),
                None,
                false,
                "radio",
                "user:onyourwave",
                false,
            )
            .unwrap();
        let res = flowly_core::providers::yandex::YandexMusicProvider::send_prepared_post(
            client, url, tok, dev_hdr, body,
        )
        .await;
        println!("REAL /plays result: {res:?}");
        assert!(res.is_ok(), "Expected 2xx from /plays, got {res:?}");
    }

    #[test]
    fn wave_recorder_does_not_mark_first_play_as_repeat_and_preserves_origin() {
        let dir = std::env::temp_dir().join(format!("flowly_wrec_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut rec = WaveRecorder::load(&dir);
        rec.set_recording(true);
        let t1 = dummy_track("ym:101", "Artist 1");
        let accepted: HashSet<String> = ["ym:101".to_string()].into_iter().collect();
        let prev_hist: HashSet<String> = HashSet::new();
        let skipped: HashSet<String> = HashSet::new();

        rec.record_raw_batch(true, &[t1.clone()], &accepted, &prev_hist, &skipped, 120, None);
        // Re-appearance in batch 2 must NOT overwrite batch 1 origin
        rec.record_raw_batch(false, &[t1.clone()], &accepted, &prev_hist, &skipped, 90, None);
        rec.record_track_event(&t1, Some(1), 15.0, "skip", "queued", false, false, false);

        let diag = crate::player::RotorDiagnostics::default();
        let summary = rec.summary(&diag);
        assert_eq!(summary.total_played, 1);
        assert_eq!(summary.cross_session_repeats_count, 0);
        assert_eq!(summary.repeated_tracks_count, 0);
        let json = rec.export_json(&diag).unwrap();
        assert!(json.contains("\"batchNumber\": 1"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fast_skip_latest_request_wins_in_bursts_and_reverse_order() {
        let wm = std::sync::Mutex::new((0_u64, 0_u64));
        let epoch = 1700000000_u64;

        for burst in [2_u64, 3, 5, 10] {
            let iter_epoch = epoch + burst * 10;
            let mut claimed = Vec::new();
            for client_seq in 1..=burst {
                claimed.push(claim_native_load_token(&wm, Some(iter_epoch), Some(client_seq)));
            }

            let last_tok = claimed[(burst - 1) as usize];
            assert!(is_native_load_token_current(&wm, last_tok));
            for &stale in claimed[..(burst - 1) as usize].iter().rev() {
                assert!(
                    !is_native_load_token_current(&wm, stale),
                    "stale token {:?} must be rejected in burst {burst}",
                    stale
                );
            }
        }

        // Simulate IPC arrival out-of-order: seq=5 arrives before seq=2
        let wm2 = std::sync::Mutex::new((0_u64, 0_u64));
        let s5 = claim_native_load_token(&wm2, Some(100), Some(5));
        let s2 = claim_native_load_token(&wm2, Some(100), Some(2));
        assert!(is_native_load_token_current(&wm2, s5));
        assert!(!is_native_load_token_current(&wm2, s2));

        // Simulate WebView reload: new higher epoch with seq=1 must beat old epoch seq=99
        let s_reload = claim_native_load_token(&wm2, Some(200), Some(1));
        assert!(is_native_load_token_current(&wm2, s_reload));
        assert!(!is_native_load_token_current(&wm2, s5));
    }
}

