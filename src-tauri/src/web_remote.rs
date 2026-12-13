use std::collections::HashMap;
use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex, RwLock};

use crate::models::PlayerState;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteStatus {
    pub enabled: bool,
    pub url: String,
    pub pin: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteCommand {
    pub cmd: String,
    #[serde(default)]
    pub val: f64,
}

pub struct WebRemoteHandle {
    inner: Mutex<Option<RunningRemote>>,
}

struct RunningRemote {
    url: String,
    pin: String,
    stop_tx: watch::Sender<bool>,
}

impl WebRemoteHandle {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub async fn status(&self) -> WebRemoteStatus {
        let guard = self.inner.lock().await;
        if let Some(ref r) = *guard {
            WebRemoteStatus {
                enabled: true,
                url: r.url.clone(),
                pin: r.pin.clone(),
            }
        } else {
            WebRemoteStatus {
                enabled: false,
                url: String::new(),
                pin: String::new(),
            }
        }
    }

    pub async fn set_enabled(
        &self,
        enabled: bool,
        app: AppHandle,
        player: Arc<RwLock<PlayerState>>,
    ) -> Result<WebRemoteStatus, String> {
        let mut guard = self.inner.lock().await;
        if !enabled {
            if let Some(prev) = guard.take() {
                let _ = prev.stop_tx.send(true);
            }
            return Ok(WebRemoteStatus {
                enabled: false,
                url: String::new(),
                pin: String::new(),
            });
        }

        if let Some(ref r) = *guard {
            return Ok(WebRemoteStatus {
                enabled: true,
                url: r.url.clone(),
                pin: r.pin.clone(),
            });
        }

        let listener = TcpListener::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("Не удалось запустить Web Remote: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let pin = format!("{:08x}", rand::random::<u32>());
        let url = format!("http://{ip}:{port}/remote?pin={pin}");

        let (stop_tx, mut stop_rx) = watch::channel(false);
        let pin_srv = pin.clone();
        let failures = Arc::new(Mutex::new(HashMap::<IpAddr, (u32, Instant)>::new()));

        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    accept_res = listener.accept() => {
                        let Ok((mut socket, peer_addr)) = accept_res else { continue };
                        let app_c = app.clone();
                        let player_c = Arc::clone(&player);
                        let pin_c = pin_srv.clone();
                        let failures_c = Arc::clone(&failures);
                        tokio::spawn(async move {
                            handle_conn(&mut socket, peer_addr.ip(), &app_c, &player_c, &pin_c, &failures_c).await;
                        });
                    }
                }
            }
        });

        *guard = Some(RunningRemote {
            url: url.clone(),
            pin: pin.clone(),
            stop_tx,
        });

        Ok(WebRemoteStatus {
            enabled: true,
            url,
            pin,
        })
    }
}

fn detect_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let addr = sock.local_addr().ok()?;
    Some(addr.ip().to_string())
}

async fn handle_conn(
    socket: &mut tokio::net::TcpStream,
    peer_ip: IpAddr,
    app: &AppHandle,
    player: &Arc<RwLock<PlayerState>>,
    expected_pin: &str,
    failures: &Arc<Mutex<HashMap<IpAddr, (u32, Instant)>>>,
) {
    let (reader, mut writer) = socket.split();
    let mut buf_reader = BufReader::new(reader);

    let read_hdrs = tokio::time::timeout(Duration::from_secs(5), async {
        let mut req_line = String::new();
        if buf_reader.read_line(&mut req_line).await.unwrap_or(0) == 0 || req_line.len() > 8192 {
            return None;
        }
        let mut content_len: usize = 0;
        for _ in 0..64 {
            let mut line = String::new();
            if buf_reader.read_line(&mut line).await.unwrap_or(0) == 0 || line.len() > 8192 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        Some((req_line, content_len))
    })
    .await;

    let Ok(Some((req_line, content_len))) = read_hdrs else {
        return;
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");

    if method.eq_ignore_ascii_case("OPTIONS") {
        let _ = writer
            .write_all(b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n")
            .await;
        return;
    }

    {
        let mut map = failures.lock().await;
        if let Some((count, since)) = map.get(&peer_ip) {
            if *count >= 10 && since.elapsed() < Duration::from_secs(60) {
                let _ = writer
                    .write_all(b"HTTP/1.1 429 Too Many Requests\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            }
            if since.elapsed() >= Duration::from_secs(60) {
                map.remove(&peer_ip);
            }
        }
    }

    let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{raw_path}")) else {
        let _ = writer.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n").await;
        return;
    };

    let pin_ok = parsed
        .query_pairs()
        .any(|(k, v)| k == "pin" && v == expected_pin);
    if !pin_ok {
        {
            let mut map = failures.lock().await;
            let entry = map.entry(peer_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed() >= Duration::from_secs(60) {
                *entry = (1, Instant::now());
            } else {
                entry.0 += 1;
            }
        }
        let body = "Unauthorized: invalid PIN";
        let resp = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = writer.write_all(resp.as_bytes()).await;
        return;
    }

    if parsed.path() == "/remote/state" {
        let p = player.read().await;
        let queue_preview: Vec<serde_json::Value> = p
            .queue
            .iter()
            .take(12)
            .enumerate()
            .map(|(i, t)| {
                serde_json::json!({
                    "index": i,
                    "title": t.title,
                    "artist": t.artist,
                })
            })
            .collect();
        let json = if let Some(ref tr) = p.current_track {
            serde_json::json!({
                "playing": p.is_playing,
                "title": tr.title,
                "artist": tr.artist,
                "artwork": tr.artwork,
                "positionSec": p.position_sec,
                "durationSec": tr.duration,
                "volume": p.volume,
                "accentColor": tr.accent_color,
                "queue": queue_preview,
            })
        } else {
            serde_json::json!({
                "playing": false,
                "title": "Ничего не играет",
                "artist": "Flowly",
                "artwork": "",
                "positionSec": 0,
                "durationSec": 0,
                "volume": p.volume,
                "accentColor": "#ff3b5c",
                "queue": queue_preview,
            })
        };
        let body = json.to_string();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = writer.write_all(resp.as_bytes()).await;
        return;
    }

    if parsed.path() == "/remote/cmd" && method.eq_ignore_ascii_case("POST") {
        let mut body_buf = vec![0u8; content_len.min(4096)];
        if !body_buf.is_empty() {
            let _ = buf_reader.read_exact(&mut body_buf).await;
        }
        if let Ok(cmd) = serde_json::from_slice::<WebRemoteCommand>(&body_buf) {
            let _ = app.emit("web-remote-cmd", cmd);
        }
        let _ = writer
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"ok\":true}")
            .await;
        return;
    }

    if parsed.path() == "/remote" {
        let html = remote_html(expected_pin);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = writer.write_all(resp.as_bytes()).await;
        return;
    }

    let _ = writer.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n").await;
}

fn remote_html(pin: &str) -> String {
    format!(
        r##"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no" />
<title>Flowly Remote</title>
<style>
  * {{ box-sizing: border-box; margin: 0; padding: 0; -webkit-tap-highlight-color: transparent; }}
  body {{
    min-height: 100dvh; background: #0b0b0e; color: #f5f5f7;
    font-family: -apple-system, BlinkMacSystemFont, 'Inter', 'Segoe UI', sans-serif;
    padding: 20px 18px 28px; display: flex; flex-direction: column; gap: 18px;
    --ac: #ff3b5c;
  }}
  .top {{ display: flex; align-items: center; justify-content: space-between; font-size: 13px; color: #9090a2; font-weight: 600; }}
  .dot {{ width: 8px; height: 8px; border-radius: 50%; background: #23a55a; display: inline-block; margin-right: 6px; }}
  .cover-wrap {{ display: flex; justify-content: center; }}
  .cover {{
    width: min(72vw, 290px); height: min(72vw, 290px); border-radius: 20px; object-fit: cover;
    background: #16161d; box-shadow: 0 18px 46px rgba(0,0,0,0.55); border: 1px solid rgba(255,255,255,0.08);
  }}
  .meta {{ text-align: center; display: flex; flex-direction: column; gap: 4px; }}
  .title {{ font-size: 20px; font-weight: 700; line-height: 1.2; }}
  .artist {{ font-size: 14px; color: #b4b4c4; }}
  .prog {{ display: flex; flex-direction: column; gap: 6px; }}
  input[type=range] {{ width: 100%; accent-color: var(--ac); height: 6px; }}
  .times {{ display: flex; justify-content: space-between; font-size: 11px; color: #9090a2; font-variant-numeric: tabular-nums; }}
  .ctrls {{ display: flex; align-items: center; justify-content: center; gap: 18px; }}
  .btn {{
    width: 48px; height: 48px; border-radius: 50%; border: 1px solid rgba(255,255,255,0.1);
    background: rgba(255,255,255,0.06); color: #f5f5f7; font-size: 18px; display: grid; place-items: center; cursor: pointer;
  }}
  .btn.play {{ width: 64px; height: 64px; background: var(--ac); border-color: transparent; font-size: 22px; }}
  .vol-row {{ display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-radius: 14px; background: rgba(255,255,255,0.04); border: 1px solid rgba(255,255,255,0.07); }}
  .vol-lbl {{ font-size: 12px; color: #9090a2; min-width: 34px; text-align: right; font-variant-numeric: tabular-nums; }}
  .actions {{ display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }}
  .pill {{
    padding: 11px 12px; border-radius: 12px; border: 1px solid rgba(255,255,255,0.1);
    background: rgba(255,255,255,0.05); color: #f5f5f7; font-size: 13px; font-weight: 600; cursor: pointer;
  }}
  .queue {{ display: flex; flex-direction: column; gap: 6px; }}
  .q-head {{ font-size: 12px; color: #9090a2; font-weight: 600; margin-bottom: 2px; }}
  .q-item {{
    padding: 9px 12px; border-radius: 11px; background: rgba(255,255,255,0.03);
    border: 1px solid rgba(255,255,255,0.06); text-align: left; color: #f5f5f7; cursor: pointer;
  }}
  .q-t {{ font-size: 13px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
  .q-a {{ font-size: 11px; color: #9090a2; }}
</style>
</head>
<body>
  <div class="top"><span><i class="dot"></i>Flowly Remote</span><span>PIN {pin}</span></div>
  <div class="cover-wrap"><img id="art" class="cover" alt="" /></div>
  <div class="meta">
    <div id="title" class="title">Загрузка...</div>
    <div id="artist" class="artist"></div>
  </div>
  <div class="prog">
    <input id="seek" type="range" min="0" max="100" value="0" />
    <div class="times"><span id="tcur">0:00</span><span id="tdur">0:00</span></div>
  </div>
  <div class="ctrls">
    <button class="btn" onclick="send('prev')">⏮</button>
    <button id="playBtn" class="btn play" onclick="send('toggle')">▶</button>
    <button class="btn" onclick="send('next')">⏭</button>
  </div>
  <div class="vol-row">
    <span style="font-size:14px">🔊</span>
    <input id="vol" type="range" min="0" max="100" value="75" />
    <span id="volPct" class="vol-lbl">75%</span>
  </div>
  <div class="actions">
    <button class="pill" onclick="send('like')">♥ Лайк</button>
    <button class="pill" onclick="send('wave')">✦ Моя волна</button>
  </div>
  <div class="queue">
    <div class="q-head">Далее в очереди</div>
    <div id="qList" style="display:flex;flex-direction:column;gap:6px"></div>
  </div>
<script>
  const PIN = "{pin}";
  let draggingSeek = false, draggingVol = false;
  const fmt = (s) => {{ s = Math.max(0, Math.floor(s||0)); return Math.floor(s/60)+':'+String(s%60).padStart(2,'0'); }};
  async function send(cmd, val = 0) {{
    await fetch('/remote/cmd?pin=' + PIN, {{
      method: 'POST', headers: {{ 'Content-Type': 'application/json' }},
      body: JSON.stringify({{ cmd, val }})
    }}).catch(() => {{}});
    setTimeout(poll, 160);
  }}
  const seekEl = document.getElementById('seek');
  const volEl = document.getElementById('vol');
  seekEl.addEventListener('pointerdown', () => draggingSeek = true);
  seekEl.addEventListener('change', () => {{ draggingSeek = false; send('seek', Number(seekEl.value)); }});
  volEl.addEventListener('pointerdown', () => draggingVol = true);
  volEl.addEventListener('input', () => {{ document.getElementById('volPct').textContent = volEl.value + '%'; send('volume', Number(volEl.value)); }});
  volEl.addEventListener('change', () => draggingVol = false);

  async function poll() {{
    try {{
      const r = await fetch('/remote/state?pin=' + PIN, {{ cache: 'no-store' }});
      const d = await r.json();
      document.body.style.setProperty('--ac', d.accentColor || '#ff3b5c');
      document.getElementById('title').textContent = d.title || 'Flowly';
      document.getElementById('artist').textContent = d.artist || '';
      document.getElementById('playBtn').textContent = d.playing ? '⏸' : '▶';
      const art = document.getElementById('art');
      if (d.artwork) {{ if (art.src !== d.artwork) art.src = d.artwork; art.style.opacity = '1'; }}
      else {{ art.style.opacity = '0.25'; }}
      if (!draggingSeek) {{
        seekEl.max = Math.max(1, d.durationSec || 100);
        seekEl.value = Math.min(seekEl.max, d.positionSec || 0);
        document.getElementById('tcur').textContent = fmt(d.positionSec);
        document.getElementById('tdur').textContent = fmt(d.durationSec);
      }}
      if (!draggingVol) {{
        volEl.value = d.volume ?? 75;
        document.getElementById('volPct').textContent = (d.volume ?? 75) + '%';
      }}
      const qList = document.getElementById('qList');
      qList.innerHTML = '';
      (d.queue || []).slice(0, 6).forEach((q) => {{
        const b = document.createElement('button');
        b.className = 'q-item';
        b.innerHTML = '<div class="q-t"></div><div class="q-a"></div>';
        b.querySelector('.q-t').textContent = q.title;
        b.querySelector('.q-a').textContent = q.artist;
        b.onclick = () => send('playIndex', q.index);
        qList.appendChild(b);
      }});
    }} catch {{}}
  }}
  poll();
  setInterval(poll, 800);
</script>
</body>
</html>"##
    )
}
