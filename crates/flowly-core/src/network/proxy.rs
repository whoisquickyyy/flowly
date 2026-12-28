use reqwest::{Client, Proxy};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use thiserror::Error;

use crate::models::{ProxyConfig, ProxyMode};
use crate::network::doh::DohResolver;

static SHARED_DOH: OnceLock<Arc<DohResolver>> = OnceLock::new();
static SHARED_DIRECT_CLIENT: OnceLock<std::sync::RwLock<Client>> = OnceLock::new();
static NETWORK_GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn network_generation() -> u64 {
    NETWORK_GENERATION.load(Ordering::SeqCst)
}

pub fn shared_doh() -> Arc<DohResolver> {
    Arc::clone(SHARED_DOH.get_or_init(|| Arc::new(DohResolver::new())))
}

/// Long-lived shared Direct HTTP client reusing connection pools and `shared_doh()`.
pub fn shared_direct_client() -> Client {
    let lock = SHARED_DIRECT_CLIENT.get_or_init(|| {
        std::sync::RwLock::new(
            build_client(&ProxyConfig::direct()).unwrap_or_else(|_| Client::new()),
        )
    });
    lock.read().map(|g| g.clone()).unwrap_or_else(|_| Client::new())
}

/// Rebuilds the shared direct HTTP client pool & DoH client (used after long background suspension or network/VPN change).
pub fn refresh_direct_client() {
    NETWORK_GENERATION.fetch_add(1, Ordering::SeqCst);
    shared_doh().refresh_doh_client();
    let fresh = build_client(&ProxyConfig::direct()).unwrap_or_else(|_| Client::new());
    let lock = SHARED_DIRECT_CLIENT.get_or_init(|| std::sync::RwLock::new(fresh.clone()));
    if let Ok(mut g) = lock.write() {
        *g = fresh;
    }
}

/// Parses raw `Retry-After` integer seconds header (minimum 1 second).
pub fn parse_raw_retry_after_secs(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let raw = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim();
    let secs = raw.parse::<u64>().ok()?;
    Some(secs.max(1))
}

/// Parses `Retry-After` integer seconds header, clamped to [1, 5] seconds.
pub fn parse_retry_after_secs(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    parse_raw_retry_after_secs(headers).map(|secs| secs.clamp(1, 5))
}

/// Executes an idempotent request closure with bounded retries on transport errors,
/// HTTP 429 (honoring `Retry-After` up to 5s; returning 429 immediately if > 5s),
/// and transient 502/503/504 responses, returning both the result and retry count.
pub async fn send_idempotent_with_retry_counted<F, Fut>(
    max_retries: usize,
    mut make_request: F,
) -> (Result<reqwest::Response, reqwest::Error>, usize)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    let mut attempt = 0usize;
    let start_net_gen = network_generation();
    loop {
        match make_request().await {
            Ok(resp) => {
                let status = resp.status();
                if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    if let Some(secs) = parse_raw_retry_after_secs(resp.headers()) {
                        if secs > 5 {
                            return (Ok(resp), attempt);
                        }
                    }
                }
                let should_retry = status == reqwest::StatusCode::TOO_MANY_REQUESTS
                    || status == reqwest::StatusCode::BAD_GATEWAY
                    || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                    || status == reqwest::StatusCode::GATEWAY_TIMEOUT;
                if should_retry && attempt < max_retries {
                    let delay_ms = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        parse_retry_after_secs(resp.headers())
                            .map(|s| s * 1000)
                            .unwrap_or(500 * (attempt as u64 + 1))
                    } else {
                        200 * (1u64 << attempt.min(3))
                    };
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    continue;
                }
                return (Ok(resp), attempt);
            }
            Err(err) => {
                let route_changed = network_generation() != start_net_gen;
                let transient_transport = err.is_timeout()
                    || err.is_connect()
                    || err.is_request()
                    || err.is_body()
                    || route_changed;
                if attempt < max_retries && transient_transport {
                    let delay_ms = if route_changed {
                        50
                    } else {
                        200 * (1u64 << attempt.min(3))
                    };
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    continue;
                }
                return (Err(err), attempt);
            }
        }
    }
}

/// Executes an idempotent request closure with bounded retries on transport errors,
/// HTTP 429 (honoring `Retry-After` up to 5s; returning 429 immediately if > 5s),
/// and transient 502/503/504 responses.
pub async fn send_idempotent_with_retry<F, Fut>(
    max_retries: usize,
    make_request: F,
) -> Result<reqwest::Response, reqwest::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    send_idempotent_with_retry_counted(max_retries, make_request).await.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn retry_after_parsing_and_clamping() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(reqwest::header::RETRY_AFTER, "3".parse().unwrap());
        assert_eq!(parse_retry_after_secs(&h), Some(3));

        h.insert(reqwest::header::RETRY_AFTER, "99".parse().unwrap());
        assert_eq!(parse_retry_after_secs(&h), Some(5));

        h.insert(reqwest::header::RETRY_AFTER, "0".parse().unwrap());
        assert_eq!(parse_retry_after_secs(&h), Some(1));
    }

    #[tokio::test]
    async fn idempotent_retry_handles_429_and_bounds_attempts() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                if attempt == 0 {
                    let _ = sock
                        .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\n\r\n")
                        .await;
                } else {
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                }
            }
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/test");
        let resp = send_idempotent_with_retry(2, || client.get(&url).send())
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn idempotent_retry_recovers_on_connection_reset_and_route_change() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                if attempt == 0 {
                    // Simulate abrupt socket drop (VPN toggle / stale pooled socket)
                    drop(sock);
                } else {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                }
            }
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/reset-test");
        let (resp_res, retries) = send_idempotent_with_retry_counted(2, || client.get(&url).send()).await;
        let resp = resp_res.expect("should recover from abrupt socket drop");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert_eq!(retries, 1);
        server.await.unwrap();
    }
}

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("Ошибка сборки HTTP-клиента: {0}")]
    ClientBuild(#[from] reqwest::Error),
    #[error("Некорректный адрес прокси: {0}")]
    InvalidProxy(String),
}

/// Собирает изолированный HTTP-клиент для конкретного музыкального источника.
/// Для каждого провайдера используется свой экземпляр, что обеспечивает split-tunneling:
/// Например, Яндекс Музыка ходит напрямую (Direct), а SoundCloud — через SOCKS5.
pub fn build_client(config: &ProxyConfig) -> Result<Client, NetworkError> {
    let mut builder = Client::builder()
        .read_timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .http1_only()
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(90))
        .user_agent("FlowlyMusicPlayer/0.1.0");

    match config.mode {
        ProxyMode::Direct => {
            // Явно отключаем системный прокси и используем встроенный DoH (1.1.1.1 / 8.8.8.8)
            builder = builder.no_proxy().dns_resolver(shared_doh());
        }
        ProxyMode::Socks5 | ProxyMode::Http => {
            if config.host.trim().is_empty() || config.port == 0 {
                return Err(NetworkError::InvalidProxy(
                    "Укажите хост и порт прокси".to_string(),
                ));
            }
            // Используем socks5h:// чтобы DNS-запросы также шли через прокси (защита от DNS-блокировок)
            let scheme = match config.mode {
                ProxyMode::Socks5 => "socks5h",
                ProxyMode::Http => "http",
                ProxyMode::Direct => unreachable!(),
            };
            let proxy_url = format!("{}://{}:{}", scheme, config.host.trim(), config.port);
            let mut proxy = Proxy::all(&proxy_url)?;

            if let (Some(user), Some(pass)) = (&config.username, &config.password) {
                if !user.is_empty() {
                    proxy = proxy.basic_auth(user, pass);
                }
            }
            builder = builder.proxy(proxy);
        }
    }

    Ok(builder.build()?)
}
