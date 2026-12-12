//! Ynison: получение текущего трека/позиции с других устройств Яндекс Музыки (телефон, браузер).

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

const REDIRECT_URL: &str =
    "wss://ynison.music.yandex.ru/redirector.YnisonRedirectService/GetRedirectToYnison";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YnisonPlayingState {
    pub entity_type: String,
    pub entity_id: String,
    pub track_ids: Vec<String>,
    pub index: usize,
    pub progress_sec: u32,
}

fn build_ws_request(url: &str, token: &str, device_id: &str) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, String> {
    let mut req = url.into_client_request().map_err(|e| format!("ynison req: {e}"))?;
    let info = json!({
        "app_name": "Yandex Music",
        "app_version": "5.126.1",
        "device_id": device_id,
        "type": 1,
    })
    .to_string();
    let headers = req.headers_mut();
    headers.insert("Origin", HeaderValue::from_static("https://music.yandex.ru"));
    headers.insert(
        "Authorization",
        HeaderValue::from_str(&format!("OAuth {token}")).map_err(|e| format!("auth hdr: {e}"))?,
    );
    headers.insert(
        "Ynison-Device-Id",
        HeaderValue::from_str(device_id).map_err(|e| format!("dev hdr: {e}"))?,
    );
    headers.insert(
        "Ynison-Device-Info",
        HeaderValue::from_str(&info).map_err(|e| format!("info hdr: {e}"))?,
    );
    Ok(req)
}

async fn read_first_json(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
) -> Result<Value, String> {
    while let Some(msg) = ws.next().await {
        match msg.map_err(|e| format!("ynison ws: {e}"))? {
            Message::Text(txt) => {
                return serde_json::from_str::<Value>(&txt).map_err(|e| format!("ynison json: {e}"));
            }
            Message::Close(_) => return Err("ynison: соединение закрыто".into()),
            _ => {}
        }
    }
    Err("ynison: нет ответа".into())
}

pub async fn fetch_ynison_playing(token: &str, device_id: &str) -> Result<YnisonPlayingState, String> {
    tokio::time::timeout(std::time::Duration::from_secs(10), async move {
        let req1 = build_ws_request(REDIRECT_URL, token, device_id)?;
        let (mut ws1, _) = connect_async(req1)
            .await
            .map_err(|e| format!("ynison redirect: {e}"))?;
        let redir = read_first_json(&mut ws1).await?;
        let _ = ws1.close(None).await;

        let host = redir["host"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("ynison: нет redirect host")?;
        let ticket = redir["redirect_ticket"]
            .as_str()
            .ok_or("ynison: нет redirect_ticket")?;
        let state_url = format!("wss://{host}/ynison_state.YnisonStateService/PutYnisonState");

        let mut req2 = build_ws_request(&state_url, token, device_id)?;
        req2.headers_mut().insert(
            "Ynison-Redirect-Ticket",
            HeaderValue::from_str(ticket).map_err(|e| format!("ticket hdr: {e}"))?,
        );
        req2.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            HeaderValue::from_static("Bearer, v2"),
        );

        let (mut ws2, _) = connect_async(req2)
            .await
            .map_err(|e| format!("ynison state: {e}"))?;
        let state = read_first_json(&mut ws2).await?;
        let _ = ws2.close(None).await;

        let pq = &state["player_state"]["player_queue"];
        let list = pq["playable_list"]
            .as_array()
            .ok_or("ynison: пустая очередь на других устройствах")?;
        let track_ids: Vec<String> = list
            .iter()
            .filter_map(|item| item["playable_id"].as_str().map(|id| format!("ym:{id}")))
            .collect();
        if track_ids.is_empty() {
            return Err("ynison: нет активного трека на других устройствах".into());
        }
        let index = pq["current_playable_index"]
            .as_u64()
            .unwrap_or(0) as usize;
        let progress_ms = state["player_state"]["status"]["progress_ms"]
            .as_u64()
            .unwrap_or(0);
        Ok(YnisonPlayingState {
            entity_type: pq["entity_type"].as_str().unwrap_or("VARIOUS").to_string(),
            entity_id: pq["entity_id"].as_str().unwrap_or("").to_string(),
            track_ids,
            index: index.min(list.len().saturating_sub(1)),
            progress_sec: (progress_ms / 1000) as u32,
        })
    })
    .await
    .map_err(|_| "ynison: таймаут подключения".to_string())?
}
