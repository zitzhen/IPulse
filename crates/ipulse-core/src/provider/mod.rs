pub mod cloudflare;

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::{ProxyConfig, ProxyMode};
use crate::error::{IpulseError, Result};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum RecordType {
    A,
    Aaaa,
}

impl RecordType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::A => "A",
            Self::Aaaa => "AAAA",
        }
    }
}

impl fmt::Display for RecordType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ZoneInfo {
    pub id: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenVerifyInfo {
    pub status: String,
    pub id: Option<String>,
    pub zones: Vec<ZoneInfo>,
}

#[derive(Debug, Clone)]
pub struct SyncRecordRequest {
    pub name: String,
    pub zone_id: Option<String>,
    pub record_type: RecordType,
    pub ip: IpAddr,
    pub proxied: bool,
    pub ttl: u32,
    pub create_if_missing: bool,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SyncOutcome {
    Unchanged {
        current_ip: IpAddr,
        record_id: String,
    },
    Updated {
        old_ip: Option<IpAddr>,
        new_ip: IpAddr,
        record_id: String,
    },
    Created {
        new_ip: IpAddr,
        record_id: String,
    },
}

/// Build an HTTP client for Cloudflare API or Webhook calls honoring `[api_proxy]`.
pub fn build_api_client(proxy: &ProxyConfig) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("IPulse/{}", env!("CARGO_PKG_VERSION")));

    match proxy.mode {
        ProxyMode::Direct => {
            builder = builder.no_proxy();
        }
        ProxyMode::System => {}
        ProxyMode::Custom => {
            let url = proxy
                .url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    IpulseError::Config("custom proxy mode requires a non-empty proxy URL".into())
                })?;
            builder = builder.proxy(reqwest::Proxy::all(url)?);
        }
    }

    Ok(builder.build()?)
}
