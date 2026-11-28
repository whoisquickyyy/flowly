// Встроенный релей mashiro-together: поднимается внутри Flowly одной командой,
// чтобы хостить комнаты без отдельной программы.

use std::sync::Mutex;

use tauri::{AppHandle, State};
use tokio::sync::watch;

use crate::together::log;

pub struct RelayServerState {
    // (shutdown-канал, порт) — порт храним, чтобы старт был идемпотентным
    shutdown: Mutex<Option<(watch::Sender<bool>, u16)>>,
}

impl Default for RelayServerState {
    fn default() -> Self {
        Self {
            shutdown: Mutex::new(None),
        }
    }
}

#[derive(Clone, serde::Serialize)]
pub struct RelayServerInfo {
    pub address: String,
    pub port: u16,
}

#[tauri::command]
pub async fn relay_server_start(
    app: AppHandle,
    state: State<'_, RelayServerState>,
    port: u16,
) -> Result<RelayServerInfo, String> {
    // Уже запущен — идемпотентно возвращаем существующий сервер, чтобы кнопка
    // «поднять релей» работала и после пересоздания UI (перезагрузки вебвью)
    {
        let guard = state.shutdown.lock().unwrap();
        if let Some((_, running_port)) = guard.as_ref() {
            return Ok(RelayServerInfo {
                address: format!("0.0.0.0:{running_port}"),
                port: *running_port,
            });
        }
    }

    let mut config = relay::Config::default();
    config.server.address = "0.0.0.0".to_string();
    config.server.port = port;
    // Flowly-клиент всегда шлёт производный ticket — plain-код оставляем разрешённым
    // для гибкости (например, для проверки из браузера)
    config.privacy.allow_plain_invite = true;
    config.log.level = "warn".to_string();

    let server = relay::Server::bind(config)
        .await
        .map_err(|e| format!("Не удалось занять порт {port}: {e}"))?;
    let address = server.address().to_string();

    let (tx, rx) = watch::channel(false);
    {
        let mut guard = state.shutdown.lock().unwrap();
        // Стоп мог happen-после-старта (два параллельных запроса): глушим лишний бинд
        if let Some((_, running_port)) = guard.as_ref() {
            drop(server);
            return Ok(RelayServerInfo {
                address: format!("0.0.0.0:{running_port}"),
                port: *running_port,
            });
        }
        *guard = Some((tx, port));
    }

    let shutdown = async move {
        loop {
            if *rx.borrow() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    };

    let log_app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = server.serve(shutdown).await {
            log::write(&log_app, "relay-server", &format!("релей остановлен с ошибкой: {e}"));
        }
    });

    log::write(&app, "relay-server", &format!("релей слушает {address}"));
    Ok(RelayServerInfo {
        address,
        port,
    })
}

#[tauri::command]
pub async fn relay_server_stop(state: State<'_, RelayServerState>) -> Result<(), String> {
    let entry = {
        let mut guard = state.shutdown.lock().unwrap();
        guard.take()
    };
    if let Some((tx, port)) = entry {
        let _ = tx.send(true);
        // Ждём фактического освобождения порта (serve выходит в пределах ~200 мс),
        // чтобы следующий «поднять релей» не упёрся в занятый порт
        for _ in 0..30 {
            match std::net::TcpListener::bind(("0.0.0.0", port)) {
                Ok(probe) => {
                    drop(probe);
                    return Ok(());
                }
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn relay_server_running(state: State<'_, RelayServerState>) -> Option<u16> {
    let guard = state.shutdown.lock().unwrap();
    guard.as_ref().map(|(_, port)| *port)
}

// Локальный IP для подстановки в адрес релея (как local_ip из wire.rs)
#[tauri::command]
pub fn relay_server_local_ip() -> Option<String> {
    crate::together::wire::local_ip()
}
