use std::time::Duration;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, IpulseError>;

#[derive(Debug, Error)]
pub enum IpulseError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to parse TOML configuration: {0}")]
    TomlDeserialize(#[from] toml::de::Error),

    #[error("failed to serialize TOML configuration: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("IP detection failed: {0}")]
    IpDetection(String),

    #[error("authentication failed: {0}")]
    Auth(String),

    #[error("rate limited (retry after {retry_after_secs}s): {message}")]
    RateLimited {
        retry_after_secs: u64,
        message: String,
    },

    #[error("transient provider error: {0}")]
    ProviderTransient(String),

    #[error("provider error: {0}")]
    ProviderPermanent(String),

    #[error("keyring error: {0}")]
    Keyring(String),

    #[error("webhook dispatch failed: {0}")]
    Webhook(String),
}

impl IpulseError {
    /// Returns true if the error is likely transient and safe to retry with backoff.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Http(_)
                | Self::IpDetection(_)
                | Self::RateLimited { .. }
                | Self::ProviderTransient(_)
        )
    }

    /// Returns a suggested retry delay if the server explicitly provided one.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::RateLimited {
                retry_after_secs, ..
            } => Some(Duration::from_secs((*retry_after_secs).max(1))),
            _ => None,
        }
    }
}
