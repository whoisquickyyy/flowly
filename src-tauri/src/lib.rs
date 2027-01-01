#[allow(unused_imports)]
use flowly_core as _;

mod activity;
mod ai;
mod analysis_v2;
mod auth;
mod wave_recorder;
mod diagnostics_recorders;
mod landing;
pub mod together;
mod commands;
mod discord_rpc;
mod local_library;
mod loudness;
mod lyrics;
mod media_controls;
mod models;
mod native_audio;
mod network;
mod player;
mod providers;
mod proxy_server;
mod recap;
mod samples;
mod smart_timeline;
mod taskbar_controls;
mod track_cache;
mod web_remote;
mod ynison;
mod youtube_clip;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use player::AppState;
use serde::{Deserialize, Serialize};
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, PhysicalPosition, PhysicalSize,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedWindowState {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

fn window_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("window_state.json")
}

fn intersects_any_monitor(win: &tauri::WebviewWindow, x: i32, y: i32, w: u32, h: u32) -> bool {
    let Ok(monitors) = win.available_monitors() else {
        return false;
    };
    if monitors.is_empty() {
        return false;
    }
    let rx2 = x.saturating_add(w as i32);
    let ry2 = y.saturating_add(h as i32);
    monitors.into_iter().any(|m| {
        let pos = m.position();
        let sz = m.size();
        let mx1 = pos.x;
        let my1 = pos.y;
        let mx2 = pos.x.saturating_add(sz.width as i32);
        let my2 = pos.y.saturating_add(sz.height as i32);
        let overlap_w = rx2.min(mx2) - x.max(mx1);
        let overlap_h = ry2.min(my2) - y.max(my1);
        overlap_w >= 80 && overlap_h >= 80
    })
}

fn restore_window_state(win: &tauri::WebviewWindow, data_dir: &Path) {
    let path = window_state_path(data_dir);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        eprintln!("[window] restore_window_state: no saved state at {}", path.display());
        return;
    };
    let Ok(saved) = serde_json::from_str::<SavedWindowState>(&raw) else {
        eprintln!("[window] restore_window_state: invalid json");
        return;
    };
    let w = saved.width.max(1060);
    let h = saved.height.max(740);
    if !intersects_any_monitor(win, saved.x, saved.y, w, h) {
        eprintln!("[window] restore_window_state: off-screen ({},{} {}x{}), centering", saved.x, saved.y, w, h);
        let _ = win.set_size(PhysicalSize::new(1280, 840));
        let _ = win.center();
        return;
    }
    eprintln!("[window] restore_window_state: applying ({},{} {}x{} max={})", saved.x, saved.y, w, h, saved.maximized);
    let _ = win.set_size(PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(saved.x, saved.y));
    if saved.maximized {
        let _ = win.maximize();
    }
}

fn save_window_state(win: &tauri::WebviewWindow, data_dir: &Path) {
    if win.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = win.is_maximized().unwrap_or(false);
    let path = window_state_path(data_dir);
    let prev = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<SavedWindowState>(&s).ok());

    let next = if maximized {
        // Сохраняем координаты текущего монитора (чтобы при развороте окно открылось на том же мониторе)
        let (x, y) = win
            .current_monitor()
            .ok()
            .flatten()
            .map(|m| {
                let p = m.position();
                (p.x + 40, p.y + 40)
            })
            .unwrap_or_else(|| {
                prev.as_ref().map(|p| (p.x, p.y)).unwrap_or((40, 40))
            });
        SavedWindowState {
            x,
            y,
            width: prev.as_ref().map(|p| p.width).unwrap_or(1280),
            height: prev.as_ref().map(|p| p.height).unwrap_or(840),
            maximized: true,
        }
    } else {
        let Ok(pos) = win.outer_position() else {
            return;
        };
        let Ok(size) = win.outer_size() else {
            return;
        };
        if size.width < 400 || size.height < 300 {
            return;
        }
        SavedWindowState {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: false,
        }
    };

    if let Ok(json) = serde_json::to_string(&next) {
        let _ = std::fs::write(&path, json.as_bytes());
    }
}

fn show_and_focus_main(app: &tauri::AppHandle, reason: &str) {
    set_tray_webview_state(app, false, false);
    if let Some(win) = app.get_webview_window("main") {
        let r_unmin = win.unminimize();
        let r_show = win.show();
        let r_focus = win.set_focus();
        let vis = win.is_visible();
        let min = win.is_minimized();
        let pos = win.outer_position();
        let sz = win.outer_size();
        eprintln!(
            "[window] show_and_focus_main({reason}): unmin={r_unmin:?} show={r_show:?} focus={r_focus:?} vis={vis:?} min={min:?} pos={pos:?} sz={sz:?}"
        );
    } else {
        eprintln!("[window] show_and_focus_main({reason}): main window NOT found!");
    }
}

fn is_qa_instance() -> bool {
    cfg!(debug_assertions)
        && (std::env::var_os("FLOWLY_QA_INSTANCE").is_some()
            || std::env::args().any(|a| a == "--qa-instance"))
}

fn instance_port_path(data_dir: &Path) -> PathBuf {
    if cfg!(debug_assertions) {
        if is_qa_instance() {
            data_dir.join("instance_qa.port")
        } else {
            data_dir.join("instance_dev.port")
        }
    } else {
        data_dir.join("instance.port")
    }
}

fn try_activate_existing_instance(data_dir: &Path) -> bool {
    let port_file = instance_port_path(data_dir);
    let Ok(raw) = std::fs::read_to_string(&port_file) else {
        return false;
    };
    let Ok(port) = raw.trim().parse::<u16>() else {
        return false;
    };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    if let Ok(mut stream) =
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(250))
    {
        use std::io::Write;
        let _ = stream.write_all(b"SHOW\n");
        return true;
    }
    false
}

fn spawn_instance_listener(app: tauri::AppHandle, data_dir: &Path) {
    let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let port_file = instance_port_path(data_dir);
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(&port_file, addr.port().to_string().as_bytes());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            drop(stream);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                show_and_focus_main(&handle, "single-instance");
            });
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(all(target_os = "windows", debug_assertions))]
    if is_qa_instance() {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            let qa_wv = PathBuf::from(local_app_data)
                .join("com.flowly.music")
                .join("EBWebView-qa");
            let _ = std::fs::create_dir_all(&qa_wv);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", qa_wv);
        }
    } else if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            let dev_wv = PathBuf::from(local_app_data)
                .join("com.flowly.music")
                .join("EBWebView-dev");
            let _ = std::fs::create_dir_all(&dev_wv);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dev_wv);
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("flowly"));
            #[cfg(target_os = "windows")]
            commands::migrate_legacy_autostart_exe();
            if try_activate_existing_instance(&data_dir) {
                app.handle().exit(0);
                return Ok(());
            }
            spawn_instance_listener(app.handle().clone(), &data_dir);

            let (listener, proxy_port) = proxy_server::bind_proxy_listener()
                .expect("failed to bind local audio proxy");
            let state = AppState::new(data_dir, proxy_port);
            diagnostics_recorders::spawn_diagnostics_flusher(
                state.diagnostics_recorders.clone(),
                Arc::clone(&state.analysis_v2),
            );
            state.analysis_v2.set_app_handle(app.handle().clone());
            let registry = Arc::clone(&state.registry);
            let track_cache = state.track_cache.clone();
            let player_arc = Arc::clone(&state.player);
            let analysis_v2 = Arc::clone(&state.analysis_v2);
            tauri::async_runtime::spawn(proxy_server::run_proxy_server(
                listener,
                Arc::clone(&registry),
                track_cache,
                player_arc,
                Some(analysis_v2),
            ));
            app.manage(media_controls::SmtcHandle::spawn(app.handle()));
            taskbar_controls::init(app.handle());
            app.manage(together::state::TogetherState::default());
            app.manage(together::relay::RelayState::default());
            app.manage(together::server_embed::RelayServerState::default());
            app.manage(web_remote::WebRemoteHandle::new());
            app.manage(state);

            if let Some(win) = app.get_webview_window("main") {
                let dir = app.state::<AppState>().app_data_dir.clone();
                restore_window_state(&win, &dir);
                if cfg!(debug_assertions) {
                    show_and_focus_main(app.handle(), "setup-dev");
                }
            } else {
                eprintln!("[window] setup: main window MISSING!");
            }

            // Прогреваем playback_url последнего трека в фоне после холодного старта
            let warm_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
                let st = warm_handle.state::<AppState>();
                let target = { st.player.read().await.current_track.clone() };
                if let Some(tr) = target {
                    if tr.source != models::SourceKind::Local && tr.playback_url.is_none() {
                        let reg = st.registry.read().await;
                        if let Ok(Ok(Some(url))) = tokio::time::timeout(
                            std::time::Duration::from_secs(6),
                            reg.resolve_playback_url(tr.source, &tr.id),
                        )
                        .await
                        {
                            drop(reg);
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
                        show_and_focus_main(app, "tray-menu");
                    }
                    "quit" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let dir = app.state::<AppState>().app_data_dir.clone();
                            save_window_state(&win, &dir);
                        }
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
                        show_and_focus_main(app, "tray-click");
                    }
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            #[cfg(target_os = "windows")]
            if !cfg!(debug_assertions) {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.with_webview(|webview| unsafe {
                        if let Ok(core) = webview.controller().CoreWebView2() {
                            if let Ok(settings) = core.Settings() {
                                let _ = settings.SetAreDefaultContextMenusEnabled(false);
                                let _ = settings.SetAreDevToolsEnabled(false);
                            }
                        }
                    });
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            static LAST_SAVE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            match event {
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let prev = LAST_SAVE_MS.load(std::sync::atomic::Ordering::Relaxed);
                    if now_ms.saturating_sub(prev) >= 500
                        && LAST_SAVE_MS
                            .compare_exchange(
                                prev,
                                now_ms,
                                std::sync::atomic::Ordering::Relaxed,
                                std::sync::atomic::Ordering::Relaxed,
                            )
                            .is_ok()
                    {
                        if let Some(win) = window.app_handle().get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) {
                                let dir = window.state::<AppState>().app_data_dir.clone();
                                save_window_state(&win, &dir);
                            }
                        }
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let state = window.state::<AppState>();
                    if let Some(win) = window.app_handle().get_webview_window("main") {
                        save_window_state(&win, &state.app_data_dir);
                    }
                    let close_to_tray = state.vault.blocking_read().data.close_to_tray.unwrap_or(false);
                    if close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                        let is_playing = state.player.blocking_read().is_playing;
                        set_tray_webview_state(window.app_handle(), true, !is_playing);
                    }
                }
                _ => {}
            }
        })
        .on_page_load(|window, _| {
            show_and_focus_main(window.app_handle(), "on_page_load");
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_library_section,
            commands::search_grouped,
            commands::search_grouped_page,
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
            commands::get_wave_state,
            commands::get_snippet_feed,
            commands::get_snippet_peak,
            commands::reset_wave_to_library,
            commands::toggle_playback,
            commands::next_track,
            commands::prev_track,
            commands::seek_to,
            commands::set_volume,
            commands::toggle_shuffle,
            commands::set_playback_order_mode,
            commands::append_queue_tracks,
            commands::protect_next_queue_entry,
            commands::get_smart_queue_diagnostics,
            commands::update_queue,
            commands::cycle_repeat,
            commands::get_sources_status,
            commands::update_source_proxy,
            commands::test_source_connection,
            commands::connect_yandex,
            commands::connect_soundcloud,
            commands::start_soundcloud_oauth,
            commands::poll_soundcloud_oauth,
            commands::set_soundcloud_profile,
            commands::cancel_soundcloud_oauth,
            commands::disconnect_source,
            commands::get_all_playlists,
            commands::get_all_playlists_status,
            commands::create_local_playlist,
            commands::add_track_to_playlist,
            commands::remove_track_from_playlist,
            commands::get_audio_effects,
            commands::update_audio_effects,
            commands::get_network_lyrics_settings,
            commands::update_network_lyrics_settings,
            commands::test_doh_server,
            commands::get_track_lyrics,
            commands::get_lyrics_offset,
            commands::set_lyrics_offset,
            commands::analyze_track_v2,
            commands::get_music_index_stats,
            commands::shadow_compare_transition,
            commands::plan_hybrid_transition,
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
            commands::get_rotor_diagnostics,
            commands::get_wave_recorder_status,
            commands::set_wave_recording,
            commands::export_wave_report,
            commands::clear_wave_recorder,
            commands::get_diagnostics_overview,
            commands::set_diagnostics_enabled,
            commands::record_automix_diagnostic_event,
            commands::clear_diagnostics_logs,
            commands::open_diagnostics_folder,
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
            commands::get_cache_stats,
            commands::set_audio_cache_limit,
            commands::clear_audio_cache,
            commands::get_cache_dir,
            commands::pick_cache_dir,
            commands::reset_cache_dir,
            commands::get_autostart_enabled,
            commands::set_autostart_enabled,
            commands::run_network_diagnostics,
            commands::supabase_http_proxy,
            commands::get_discord_rpc_status,
            commands::check_ota_update,
            commands::install_ota_update,
            commands::cache_liked_tracks,
            commands::get_web_remote_status,
            commands::set_web_remote_enabled,
            commands::find_track_clip,
            commands::start_yandex_device_auth,
            commands::poll_yandex_device_auth,
            commands::get_yandex_quality,
            commands::set_yandex_quality,
            commands::sync_from_ynison,
            commands::report_wave_feedback,
            commands::open_external_url,
            commands::get_audio_engine_backend,
            commands::set_audio_engine_backend,
            commands::native_audio_load_and_play,
            commands::native_audio_manual_skip_load,
            commands::native_audio_set_playing,
            commands::native_audio_seek,
            commands::native_audio_preload,
            commands::native_audio_schedule_transition,
            commands::native_audio_schedule_recipe_transition,
            commands::native_audio_set_eq,
            commands::native_audio_set_normalization,
            commands::native_audio_set_volume,
            commands::native_audio_cancel_transition,
            commands::native_audio_complete_transition_and_seek,
            commands::native_audio_stop,
            commands::get_native_audio_diagnostics,
            commands::prerender_hybrid_transition,
            commands::cancel_hybrid_prerender,
            commands::get_hybrid_prerender_stats,
            commands::clear_hybrid_prerender_cache,
            commands::inspect_transition_quality_lab,
            commands::native_audio_schedule_prerender_transition,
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

fn set_tray_webview_state(app: &tauri::AppHandle, hidden: bool, try_suspend: bool) {
    #[cfg(target_os = "windows")]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use webview2_com::TrySuspendCompletedHandler;
        use windows::core::Interface;
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.with_webview(move |webview| unsafe {
                let controller = webview.controller();
                if hidden {
                    let _ = controller.SetIsVisible(false);
                    if let Ok(core) = controller.CoreWebView2() {
                        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                            let _ = core19.SetMemoryUsageTargetLevel(
                                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                            );
                        }
                        if try_suspend {
                            if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                                let handler =
                                    TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                                let _ = core3.TrySuspend(&handler);
                            }
                        }
                    }
                } else {
                    if let Ok(core) = controller.CoreWebView2() {
                        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                            let _ = core19.SetMemoryUsageTargetLevel(
                                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
                            );
                        }
                        if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                            let _ = core3.Resume();
                        }
                    }
                    let _ = controller.SetIsVisible(true);
                }
            });
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (app, hidden, try_suspend);
}
