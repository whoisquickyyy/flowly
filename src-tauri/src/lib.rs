mod activity;
mod ai;
mod auth;
mod landing;
pub mod together;
mod commands;
mod discord_rpc;
mod local_library;
mod loudness;
mod lyrics;
mod media_controls;
mod models;
mod network;
mod player;
mod providers;
mod proxy_server;
mod recap;
mod samples;
mod taskbar_controls;
mod track_cache;

use std::sync::Arc;
use player::AppState;
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("aura-music"));
            let (listener, proxy_port) = proxy_server::bind_proxy_listener()
                .expect("failed to bind local audio proxy");
            let state = AppState::new(data_dir, proxy_port);
            let registry = Arc::clone(&state.registry);
            let track_cache = state.track_cache.clone();
            tauri::async_runtime::spawn(proxy_server::run_proxy_server(listener, Arc::clone(&registry), track_cache));
            app.manage(media_controls::SmtcHandle::spawn(app.handle()));
            taskbar_controls::init(app.handle());
            app.manage(together::state::TogetherState::default());
            app.manage(together::relay::RelayState::default());
            app.manage(together::server_embed::RelayServerState::default());
            app.manage(state);

            // Прогреваем playback_url последнего трека в фоне после холодного старта
            let warm_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = warm_handle.state::<AppState>();
                let target = { st.player.read().await.current_track.clone() };
                if let Some(tr) = target {
                    if tr.source != models::SourceKind::Local && tr.playback_url.is_none() {
                        let reg = st.registry.read().await;
                        if let Ok(Some(url)) = reg.resolve_playback_url(tr.source, &tr.id).await {
                            let mut pl = st.player.write().await;
                            if let Some(ref mut cur) = pl.current_track {
                                if cur.id == tr.id && cur.playback_url.is_none() {
                                    cur.playback_url = Some(url);
                                }
                            }
                        }
                    }
                }
            });

            let show_item = MenuItemBuilder::with_id("show", "Открыть Flowly").build(app)?;
            let quit_item = MenuItemBuilder::with_id("quit", "Выйти").build(app)?;
            let tray_menu = MenuBuilder::new(app)
                .items(&[&show_item, &quit_item])
                .build()?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("Flowly")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let close_to_tray = state.vault.blocking_read().data.close_to_tray.unwrap_or(false);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .on_page_load(|window, _| {
            let _ = window.show();
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_library_section,
            commands::search_grouped,
            ai::ai_check_tracks,
            ai::censor_fetch_list,
            commands::wave_setting_groups,
            commands::update_wave_settings,
            commands::clear_restored_session,
            landing::trends_skeleton,
            landing::trends_block,
            landing::trends_playlist_tracks,
            commands::get_player_state,
            commands::play_track,
            commands::get_liked_ids,
            commands::toggle_like_track,
            commands::get_disliked_ids,
            commands::dislike_track,
            commands::start_my_wave,
            commands::reset_wave_to_library,
            commands::toggle_playback,
            commands::next_track,
            commands::prev_track,
            commands::seek_to,
            commands::set_volume,
            commands::toggle_shuffle,
            commands::update_queue,
            commands::cycle_repeat,
            commands::get_sources_status,
            commands::update_source_proxy,
            commands::test_source_connection,
            commands::connect_yandex,
            commands::connect_soundcloud,
            commands::start_soundcloud_oauth,
            commands::poll_soundcloud_oauth,
            commands::cancel_soundcloud_oauth,
            commands::disconnect_source,
            commands::get_all_playlists,
            commands::create_local_playlist,
            commands::add_track_to_playlist,
            commands::remove_track_from_playlist,
            commands::get_audio_effects,
            commands::update_audio_effects,
            commands::get_network_lyrics_settings,
            commands::update_network_lyrics_settings,
            commands::test_doh_server,
            commands::get_track_lyrics,
            commands::get_artist_yandex_info,
            commands::get_artist_preview_track,
            commands::get_yandex_album_tracks,
            commands::record_listen,
            commands::get_listening_recap,
            commands::export_backup,
            commands::import_backup,
            commands::get_track_samples,
            commands::preload_next_track,
            commands::get_loudness_cache_map,
            commands::get_cached_track_loudness,
            commands::analyze_track_loudness,
            commands::revalidate_playback_url,
            commands::warm_up_next_tracks,
            commands::top_up_wave,
            commands::start_station,
            commands::rotor_track_started,
            commands::get_active_window_info,
            commands::get_audio_proxy_port,
            commands::get_local_folders,
            commands::pick_and_add_local_folder,
            commands::remove_local_folder,
            commands::get_custom_background,
            commands::pick_custom_background,
            commands::save_custom_background_bytes,
            commands::clear_custom_background,
            commands::scan_local_tracks,
            commands::update_smtc_state,
            commands::set_track_cache_enabled,
            commands::report_wave_feedback,
            commands::open_external_url,
            together::commands::together_host,
            together::commands::together_join,
            together::commands::together_leave,
            together::commands::together_send,
            together::commands::together_status,
            together::commands::together_peer_address,
            together::commands::together_log_path,
            together::server_embed::relay_server_start,
            together::server_embed::relay_server_stop,
            together::server_embed::relay_server_running,
            together::server_embed::relay_server_local_ip,
            together::server_embed::relay_server_local_ips,
            together::relay::commands::together_relay_create,
            together::relay::commands::together_relay_join,
            together::relay::commands::together_relay_leave,
            together::relay::commands::together_relay_send,
            together::relay::commands::together_relay_handoff,
            together::relay::commands::together_relay_status,
            together::relay::commands::together_relay_seed_exists,
            together::relay::commands::together_relay_invite_new,
            together::relay::commands::together_relay_seed_show,
            together::relay::commands::together_relay_seed_set,
            together::relay::commands::together_relay_seed_new,
            together::relay::commands::together_relay_seed_forget,
            together::relay::commands::together_relay_identity,
            together::relay::commands::together_relay_invite,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
