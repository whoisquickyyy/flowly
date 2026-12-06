// Встроенный релей mashiro-together: поднимается внутри Flowly одной командой,
// чтобы хостить комнаты без отдельной программы.

use std::process::Stdio;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

use crate::together::log;

pub struct RelayServerState {
    // (shutdown-канал, порт, upnp_external_ip, upnp_mapped, tunnel_url, tunnel_child)
    shutdown: Mutex<Option<RunningRelay>>,
}

struct RunningRelay {
    tx: watch::Sender<bool>,
    port: u16,
    upnp_external_ip: Option<String>,
    upnp_mapped: bool,
    tunnel_url: Option<String>,
    tunnel_child: Option<tokio::process::Child>,
}

impl Default for RelayServerState {
    fn default() -> Self {
        Self {
            shutdown: Mutex::new(None),
        }
    }
}

impl Drop for RelayServerState {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.shutdown.lock() {
            if let Some(mut running) = guard.take() {
                let _ = running.tx.send(true);
                if let Some(ref mut child) = running.tunnel_child {
                    let _ = child.start_kill();
                }
            }
        }
    }
}

#[derive(Clone, serde::Serialize)]
pub struct RelayServerInfo {
    pub address: String,
    pub port: u16,
    pub upnp_external_ip: Option<String>,
    pub upnp_mapped: bool,
    pub tunnel_url: Option<String>,
}

fn pick_physical_lan_ipv4() -> Option<std::net::Ipv4Addr> {
    // При включённом WARP (172.16.0.2) или Radmin (26.x) обычный default-маршрут
    // ведёт в туннель, поэтому для UPnP SSDP ищем физический LAN IP (192.168.x / 10.x).
    for c in relay_server_local_ips() {
        if let Ok(ip) = c.ip.parse::<std::net::Ipv4Addr>() {
            let oct = ip.octets();
            if oct[0] == 192 && oct[1] == 168 {
                return Some(ip);
            }
            if oct[0] == 10 {
                return Some(ip);
            }
        }
    }
    crate::together::wire::local_ip().and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
}

async fn try_upnp_forward(app: &AppHandle, port: u16) -> (Option<String>, bool) {
    let lan_v4 = pick_physical_lan_ipv4();
    let mut opts = igd_next::SearchOptions {
        timeout: Some(std::time::Duration::from_secs(2)),
        ..Default::default()
    };
    if let Some(ip) = lan_v4 {
        opts.bind_addr = std::net::SocketAddr::V4(std::net::SocketAddrV4::new(ip, 0));
    }
    let gw = match igd_next::aio::tokio::search_gateway(opts).await {
        Ok(g) => g,
        Err(e) => {
            log::write(app, "relay-server", &format!("UPnP шлюз не найден: {e}"));
            return (None, false);
        }
    };

    let Some(v4) = lan_v4 else {
        log::write(app, "relay-server", "UPnP: не удалось определить локальный IPv4");
        return (None, false);
    };

    let local_addr = std::net::SocketAddr::V4(std::net::SocketAddrV4::new(v4, port));
    if let Err(e) = gw
        .add_port(igd_next::PortMappingProtocol::TCP, port, local_addr, 0, "Flowly Jam")
        .await
    {
        log::write(app, "relay-server", &format!("UPnP add_port({port}) не удался: {e}"));
        return (None, false);
    }

    let ext_ip = match gw.get_external_ip().await {
        Ok(ip) => {
            let s = ip.to_string();
            if let Ok(parsed) = s.parse::<std::net::Ipv4Addr>() {
                if !parsed.is_private() && !parsed.is_unspecified() && !parsed.is_loopback() {
                    Some(s)
                } else {
                    None
                }
            } else {
                None
            }
        }
        Err(_) => None,
    };

    log::write(
        app,
        "relay-server",
        &format!("UPnP порт {port} открыт -> ext_ip={:?}", ext_ip),
    );
    (ext_ip, true)
}

async fn try_upnp_remove(port: u16) {
    let mut opts = igd_next::SearchOptions {
        timeout: Some(std::time::Duration::from_secs(2)),
        ..Default::default()
    };
    if let Some(ip) = pick_physical_lan_ipv4() {
        opts.bind_addr = std::net::SocketAddr::V4(std::net::SocketAddrV4::new(ip, 0));
    }
    if let Ok(gw) = igd_next::aio::tokio::search_gateway(opts).await {
        let _ = gw.remove_port(igd_next::PortMappingProtocol::TCP, port).await;
    }
}

fn emit_tunnel_status(app: &AppHandle, message: &str) {
    let _ = app.emit("together://relay-tunnel-status", message.to_string());
}

fn extract_trycloudflare_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = &line[start..];
    let host_and_scheme: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '-' | '.'))
        .collect();
    if host_and_scheme.ends_with(".trycloudflare.com")
        && host_and_scheme.len() > "https://.trycloudflare.com".len()
    {
        let host = host_and_scheme.trim_start_matches("https://");
        Some(format!("wss://{host}/ws"))
    } else {
        None
    }
}

async fn ensure_cloudflared(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("app_local_data_dir: {e}"))?;
    let bin_dir = data_dir.join("bin");
    let exe_name = if cfg!(target_os = "windows") {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    let bin_path = bin_dir.join(exe_name);
    if bin_path.exists() {
        return Ok(bin_path);
    }

    #[cfg(not(target_os = "windows"))]
    {
        return Err("Авто-туннель поддерживается на Windows".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        tokio::fs::create_dir_all(&bin_dir)
            .await
            .map_err(|e| format!("Не удалось создать папку для туннеля: {e}"))?;

        emit_tunnel_status(app, "Скачиваем встроенный туннель (один раз, ~35 МБ)...");
        log::write(app, "relay-server", "Скачиваем cloudflared-windows-amd64.exe...");

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()
            .map_err(|e| format!("HTTP client: {e}"))?;

        let url = "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe";
        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Не удалось скачать туннель: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Ошибка загрузки туннеля: HTTP {}", resp.status()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Ошибка чтения файла туннеля: {e}"))?;
        if bytes.len() < 1_000_000 {
            return Err("Скачанный файл туннеля повреждён".to_string());
        }

        let part_path = bin_dir.join("cloudflared.exe.part");
        tokio::fs::write(&part_path, &bytes)
            .await
            .map_err(|e| format!("Не удалось сохранить туннель: {e}"))?;
        tokio::fs::rename(&part_path, &bin_path)
            .await
            .map_err(|e| format!("Не удалось переименовать туннель: {e}"))?;

        log::write(app, "relay-server", "cloudflared.exe успешно скачан");
        Ok(bin_path)
    }
}

async fn start_cloudflared_tunnel(
    app: &AppHandle,
    port: u16,
) -> Result<(String, tokio::process::Child), String> {
    let bin_path = ensure_cloudflared(app).await?;
    emit_tunnel_status(app, "Поднимаем защищённый туннель до твоего ПК...");

    let mut cmd = tokio::process::Command::new(&bin_path);
    cmd.args([
        "tunnel",
        "--no-autoupdate",
        "--protocol",
        "http2",
        "--url",
        &format!("http://127.0.0.1:{port}"),
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .stdin(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить туннель: {e}"))?;

    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Не удалось прочитать вывод туннеля".to_string())?;
    let mut reader = BufReader::new(stderr).lines();

    let found_url = tokio::time::timeout(std::time::Duration::from_secs(18), async {
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(ws_url) = extract_trycloudflare_url(&line) {
                return Ok(ws_url);
            }
        }
        Err("Туннель закрылся до выдачи адреса".to_string())
    })
    .await;

    match found_url {
        Ok(Ok(ws_url)) => {
            // Продолжаем вычитывать stderr в фоне, чтобы буфер трубы не переполнился
            tauri::async_runtime::spawn(async move {
                while let Ok(Some(_)) = reader.next_line().await {}
            });
            log::write(app, "relay-server", &format!("Туннель готов: {ws_url}"));
            emit_tunnel_status(app, "");
            Ok((ws_url, child))
        }
        Ok(Err(e)) => {
            let _ = child.start_kill();
            emit_tunnel_status(app, "");
            Err(e)
        }
        Err(_) => {
            let _ = child.start_kill();
            emit_tunnel_status(app, "");
            Err("Туннель не ответил за 18 сек".to_string())
        }
    }
}

#[tauri::command]
pub async fn relay_server_start(
    app: AppHandle,
    state: State<'_, RelayServerState>,
    port: u16,
    use_tunnel: Option<bool>,
) -> Result<RelayServerInfo, String> {
    // Уже запущен — идемпотентно возвращаем существующий сервер
    let existing = {
        let guard = state.shutdown.lock().unwrap();
        guard.as_ref().map(|r| {
            (
                r.port,
                r.upnp_external_ip.clone(),
                r.upnp_mapped,
                r.tunnel_url.clone(),
            )
        })
    };

    if let Some((running_port, ext_ip, mapped, existing_tunnel)) = existing {
        if existing_tunnel.is_some() || use_tunnel == Some(false) {
            return Ok(RelayServerInfo {
                address: format!("0.0.0.0:{running_port}"),
                port: running_port,
                upnp_external_ip: ext_ip,
                upnp_mapped: mapped,
                tunnel_url: existing_tunnel,
            });
        }
        // Если туннеля ещё не было, но пользователь включил / UPnP не дал внешний IP — поднимаем туннель к уже работающему серверу
        if use_tunnel == Some(true) || ext_ip.is_none() {
            if let Ok((t_url, child)) = start_cloudflared_tunnel(&app, running_port).await {
                let mut guard = state.shutdown.lock().unwrap();
                if let Some(ref mut r) = *guard {
                    r.tunnel_url = Some(t_url.clone());
                    r.tunnel_child = Some(child);
                }
                return Ok(RelayServerInfo {
                    address: format!("0.0.0.0:{running_port}"),
                    port: running_port,
                    upnp_external_ip: ext_ip,
                    upnp_mapped: mapped,
                    tunnel_url: Some(t_url),
                });
            }
        }
        return Ok(RelayServerInfo {
            address: format!("0.0.0.0:{running_port}"),
            port: running_port,
            upnp_external_ip: ext_ip,
            upnp_mapped: mapped,
            tunnel_url: existing_tunnel,
        });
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

    let (upnp_external_ip, upnp_mapped) = try_upnp_forward(&app, port).await;

    // Если UPnP не дал публичный IP (CGNAT / отключён UPnP) или явно запрошен туннель —
    // поднимаем встроенный cloudflared-туннель к локальному 127.0.0.1:port.
    let should_tunnel = match use_tunnel {
        Some(v) => v,
        None => upnp_external_ip.is_none(),
    };
    let (tunnel_url, tunnel_child) = if should_tunnel {
        match start_cloudflared_tunnel(&app, port).await {
            Ok((url, child)) => (Some(url), Some(child)),
            Err(e) => {
                log::write(&app, "relay-server", &format!("Авто-туннель не поднялся: {e}"));
                (None, None)
            }
        }
    } else {
        (None, None)
    };

    let (tx, rx) = watch::channel(false);
    {
        let mut guard = state.shutdown.lock().unwrap();
        // Стоп мог happen-после-старта (два параллельных запроса): глушим лишний бинд
        if let Some(ref r) = *guard {
            drop(server);
            if let Some(mut c) = tunnel_child {
                let _ = c.start_kill();
            }
            return Ok(RelayServerInfo {
                address: format!("0.0.0.0:{}", r.port),
                port: r.port,
                upnp_external_ip: r.upnp_external_ip.clone(),
                upnp_mapped: r.upnp_mapped,
                tunnel_url: r.tunnel_url.clone(),
            });
        }
        *guard = Some(RunningRelay {
            tx,
            port,
            upnp_external_ip: upnp_external_ip.clone(),
            upnp_mapped,
            tunnel_url: tunnel_url.clone(),
            tunnel_child,
        });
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
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    Ok(RelayServerInfo {
        address,
        port,
        upnp_external_ip,
        upnp_mapped,
        tunnel_url,
    })
}

#[tauri::command]
pub async fn relay_server_stop(state: State<'_, RelayServerState>) -> Result<(), String> {
    let entry = {
        let mut guard = state.shutdown.lock().unwrap();
        guard.take()
    };
    if let Some(mut running) = entry {
        let _ = running.tx.send(true);
        if let Some(ref mut child) = running.tunnel_child {
            let _ = child.start_kill();
        }
        if running.upnp_mapped {
            let port = running.port;
            tauri::async_runtime::spawn(async move {
                try_upnp_remove(port).await;
            });
        }
        // Ждём фактического освобождения порта (serve выходит в пределах ~200 мс),
        // чтобы следующий «поднять релей» не упёрся в занятый порт
        for _ in 0..30 {
            match std::net::TcpListener::bind(("0.0.0.0", running.port)) {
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
    guard.as_ref().map(|r| r.port)
}

#[derive(Clone, serde::Serialize)]
pub struct LocalIpCandidate {
    pub ip: String,
    pub label: String,
}

fn ip_priority_and_label(ip: std::net::Ipv4Addr, adapter_hint: &str) -> Option<(u8, String)> {
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return None;
    }
    let oct = ip.octets();
    let lower_hint = adapter_hint.to_lowercase();
    if lower_hint.contains("radmin") || oct[0] == 26 {
        return Some((0, "Radmin VPN".to_string()));
    }
    if lower_hint.contains("hamachi") || oct[0] == 25 {
        return Some((1, "Hamachi".to_string()));
    }
    if lower_hint.contains("zerotier") || lower_hint.contains("tailscale") || (oct[0] == 100 && (64..=127).contains(&oct[1])) {
        return Some((1, "VPN".to_string()));
    }
    // Cloudflare WARP (172.16.0.2) / Hyper-V / Docker не принимают входящие подключения — исключаем из кандидатов
    if lower_hint.contains("cloudflare")
        || lower_hint.contains("warp")
        || lower_hint.contains("vethernet")
        || (oct[0] == 172 && oct[1] == 16 && oct[2] == 0 && oct[3] == 2)
    {
        return None;
    }
    if oct[0] == 192 && oct[1] == 168 {
        return Some((2, "Локальная сеть".to_string()));
    }
    if oct[0] == 10 {
        return Some((2, "Локальная сеть".to_string()));
    }
    if oct[0] == 172 && (16..=31).contains(&oct[1]) {
        return Some((3, "Подсеть".to_string()));
    }
    Some((3, "Сеть".to_string()))
}

// Локальный IP для подстановки в адрес релея (с приоритетом Radmin/LAN над WARP)
#[tauri::command]
pub fn relay_server_local_ip() -> Option<String> {
    relay_server_local_ips()
        .into_iter()
        .next()
        .map(|c| c.ip)
        .or_else(crate::together::wire::local_ip)
}

#[tauri::command]
pub fn relay_server_local_ips() -> Vec<LocalIpCandidate> {
    let mut found: Vec<(u8, LocalIpCandidate)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("ipconfig")
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut current_adapter = String::new();
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !line.starts_with(' ') && !line.starts_with('\t') && trimmed.ends_with(':') {
                    current_adapter = trimmed.to_string();
                    continue;
                }
                if trimmed.contains("IPv4") || trimmed.contains("IP Address") {
                    if let Some(colon_idx) = trimmed.rfind(':') {
                        let raw_ip = trimmed[colon_idx + 1..]
                            .trim()
                            .trim_end_matches("(Основной)")
                            .trim_end_matches("(Preferred)")
                            .trim();
                        if let Ok(ip) = raw_ip.parse::<std::net::Ipv4Addr>() {
                            if let Some((prio, label)) = ip_priority_and_label(ip, &current_adapter) {
                                let ip_str = ip.to_string();
                                if seen.insert(ip_str.clone()) {
                                    found.push((prio, LocalIpCandidate { ip: ip_str, label }));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(def_ip) = crate::together::wire::local_ip() {
        if seen.insert(def_ip.clone()) {
            if let Ok(ip) = def_ip.parse::<std::net::Ipv4Addr>() {
                if let Some((prio, label)) = ip_priority_and_label(ip, "") {
                    found.push((prio, LocalIpCandidate { ip: def_ip, label }));
                }
            }
        }
    }

    found.sort_by_key(|(prio, _)| *prio);
    found.into_iter().map(|(_, c)| c).collect()
}
