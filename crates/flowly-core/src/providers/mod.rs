pub mod yandex;

use std::time::Instant;

use async_trait::async_trait;
use reqwest::Client;
use thiserror::Error;

use crate::models::{AuthStatus, ProviderCapabilities, ProxyConfig, SourceKind, Track};
use crate::network::proxy::NetworkError;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("Ошибка сети: {0}")]
    Network(#[from] NetworkError),
    #[error("Ошибка HTTP-запроса: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Требуется авторизация в сервисе")]
    Unauthorized,
    #[error("Превышен лимит запросов, повторите через {retry_after_secs} сек.")]
    RateLimited { retry_after_secs: u64 },
    #[error("Некорректный ответ сервиса: {0}")]
    InvalidResponse(String),
    #[error("Ошибка API: {0}")]
    Api(String),
}

#[async_trait]
pub trait MusicProvider: Send + Sync {
    #[allow(dead_code)]
    fn kind(&self) -> SourceKind;
    fn health_check_url(&self) -> &'static str;
    fn proxy_config(&self) -> &ProxyConfig;
    fn set_proxy_config(&mut self, config: ProxyConfig) -> Result<(), ProviderError>;
    fn client(&self) -> &Client;
    fn capabilities(&self) -> ProviderCapabilities;
    fn auth_status(&self) -> AuthStatus;

    async fn search(&self, query: &str) -> Result<Vec<Track>, ProviderError>;
    async fn resolve_playback_url(&self, track_id: &str) -> Result<Option<String>, ProviderError>;

    async fn check_connection(&self) -> Result<u64, ProviderError> {
        let start = Instant::now();
        let resp = self.client().head(self.health_check_url()).send().await?;
        let _ = resp.status();
        Ok(start.elapsed().as_millis() as u64)
    }
}
