use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};

use crate::models::{PlayerState, Track};

pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1575481560205885641";

#[derive(Clone, Debug)]
pub struct DiscordRpcConfig {
    pub enabled: bool,
    pub client_id: String,
    pub mode: String,
    pub status: String,
    pub hide_paused: bool,
    pub show_button: bool,
}

impl Default for DiscordRpcConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            client_id: String::new(),
            mode: "track".to_string(),
            status: "app".to_string(),
            hide_paused: true,
            show_button: true,
        }
    }
}

pub enum RpcMessage {
    Configure(DiscordRpcConfig),
    Update {
        track: Option<Track>,
        is_playing: bool,
        position_sec: u32,
    },
}

pub struct DiscordRpcHandle {
    tx: Sender<RpcMessage>,
    conn_status: Arc<Mutex<String>>,
}

impl DiscordRpcHandle {
    pub fn spawn(initial: DiscordRpcConfig) -> Self {
        let (tx, rx) = mpsc::channel::<RpcMessage>();
        let conn_status = Arc::new(Mutex::new(if initial.enabled {
            "idle".to_string()
        } else {
            "idle".to_string()
        }));
        let conn_status_thread = Arc::clone(&conn_status);

        std::thread::spawn(move || {
            let mut cfg = initial;
            if cfg.client_id.trim().is_empty() {
                cfg.client_id = DEFAULT_DISCORD_CLIENT_ID.to_string();
            }
            let mut client: Option<DiscordIpcClient> = None;

            let set_status = |s: &str| {
                if let Ok(mut guard) = conn_status_thread.lock() {
                    *guard = s.to_string();
                }
            };

            let ensure_connected =
                |cli: &mut Option<DiscordIpcClient>, cid: &str| -> bool {
                    let effective = if cid.trim().is_empty() {
                        DEFAULT_DISCORD_CLIENT_ID
                    } else {
                        cid.trim()
                    };
                    if cli.is_some() {
                        set_status("connected");
                        return true;
                    }
                    let mut c = DiscordIpcClient::new(effective);
                    if c.connect().is_ok() {
                        *cli = Some(c);
                        set_status("connected");
                        true
                    } else {
                        set_status("unavailable");
                        false
                    }
                };

            let clear_activity = |cli: &mut Option<DiscordIpcClient>| {
                if let Some(ref mut c) = cli {
                    let _ = c.clear_activity();
                }
            };

            while let Ok(msg) = rx.recv() {
                match msg {
                    RpcMessage::Configure(mut new_cfg) => {
                        let effective_new = if new_cfg.client_id.trim().is_empty() {
                            DEFAULT_DISCORD_CLIENT_ID.to_string()
                        } else {
                            new_cfg.client_id.trim().to_string()
                        };
                        new_cfg.client_id = effective_new;
                        let cid_changed = cfg.client_id != new_cfg.client_id;
                        cfg = new_cfg;
                        if !cfg.enabled || cid_changed {
                            clear_activity(&mut client);
                            if let Some(mut c) = client.take() {
                                let _ = c.close();
                            }
                            if !cfg.enabled {
                                set_status("idle");
                            }
                        }
                    }
                    RpcMessage::Update {
                        track,
                        is_playing,
                        position_sec,
                    } => {
                        if !cfg.enabled {
                            clear_activity(&mut client);
                            set_status("idle");
                            continue;
                        }
                        let Some(tr) = track else {
                            clear_activity(&mut client);
                            continue;
                        };
                        if !is_playing && cfg.hide_paused {
                            clear_activity(&mut client);
                            continue;
                        }
                        if !ensure_connected(&mut client, &cfg.client_id) {
                            continue;
                        }

                        let now_sec = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        let start_ts = now_sec - (position_sec as i64);
                        let end_ts = if is_playing && tr.duration > 0 {
                            Some(start_ts + tr.duration as i64)
                        } else {
                            None
                        };

                        let mut ts = activity::Timestamps::new().start(start_ts);
                        if let Some(e) = end_ts {
                            ts = ts.end(e);
                        }

                        let (raw_details, raw_state) = match cfg.mode.as_str() {
                            "artist" => (
                                tr.artist.clone(),
                                if tr.album.is_empty() {
                                    tr.source.display_name().to_string()
                                } else {
                                    tr.album.clone()
                                },
                            ),
                            "activity" => (
                                "Flowly".to_string(),
                                if is_playing {
                                    "Слушает музыку".to_string()
                                } else {
                                    "На паузе".to_string()
                                },
                            ),
                            _ => (
                                tr.title.clone(),
                                if is_playing {
                                    format!("{} · {}", tr.artist, tr.source.display_name())
                                } else {
                                    format!("{} (на паузе)", tr.artist)
                                },
                            ),
                        };

                        let details_str = if raw_details.len() < 2 {
                            format!("{} ", raw_details)
                        } else {
                            raw_details
                        };
                        let state_str = if raw_state.len() < 2 {
                            format!("{} ", raw_state)
                        } else {
                            raw_state
                        };

                        let mut assets = activity::Assets::new().large_text(
                            if tr.album.is_empty() {
                                tr.title.as_str()
                            } else {
                                tr.album.as_str()
                            },
                        );
                        if tr.artwork.starts_with("http") {
                            assets = assets.large_image(tr.artwork.as_str());
                        }

                        let mut act = activity::Activity::new()
                            .activity_type(activity::ActivityType::Listening)
                            .details(details_str.as_str())
                            .state(state_str.as_str())
                            .assets(assets);

                        if is_playing {
                            act = act.timestamps(ts);
                        }

                        let btn_url = if cfg.show_button && tr.external_url.starts_with("http") {
                            Some(tr.external_url.clone())
                        } else {
                            None
                        };
                        if let Some(ref url) = btn_url {
                            act = act.buttons(vec![activity::Button::new("Слушать", url.as_str())]);
                        }

                        if let Some(ref mut c) = client {
                            if c.set_activity(act).is_err() {
                                let _ = c.close();
                                client = None;
                                set_status("unavailable");
                                if ensure_connected(&mut client, &cfg.client_id) {
                                    if let Some(ref mut c2) = client {
                                        let mut act2 = activity::Activity::new()
                                            .activity_type(activity::ActivityType::Listening)
                                            .details(details_str.as_str())
                                            .state(state_str.as_str());
                                        if is_playing {
                                            let mut ts2 = activity::Timestamps::new().start(start_ts);
                                            if let Some(e) = end_ts {
                                                ts2 = ts2.end(e);
                                            }
                                            act2 = act2.timestamps(ts2);
                                        }
                                        let _ = c2.set_activity(act2);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });

        Self { tx, conn_status }
    }

    pub fn configure(&self, cfg: DiscordRpcConfig) {
        let _ = self.tx.send(RpcMessage::Configure(cfg));
    }

    pub fn connection_status(&self) -> String {
        self.conn_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "idle".to_string())
    }

    pub fn update_from_player(&self, player: &PlayerState) {
        let _ = self.tx.send(RpcMessage::Update {
            track: player.current_track.clone(),
            is_playing: player.is_playing,
            position_sec: player.position_sec,
        });
    }
}
