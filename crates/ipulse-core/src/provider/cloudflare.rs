use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tracing::{debug, info};

use crate::config::ProxyConfig;
use crate::error::{IpulseError, Result};
use crate::provider::{
    SyncOutcome, SyncRecordRequest, TokenVerifyInfo, ZoneInfo, build_api_client,
};

pub const DEFAULT_CLOUDFLARE_API_BASE: &str = "https://api.cloudflare.com/client/v4";

#[derive(Clone)]
pub struct CloudflareProvider {
    client: reqwest::Client,
    api_token: String,
    base_url: String,
    zone_cache: Arc<RwLock<HashMap<String, String>>>,
}

#[derive(Debug, Deserialize)]
struct CfEnvelope<T> {
    success: bool,
    #[serde(default)]
    errors: Vec<CfApiError>,
    result: Option<T>,
}

#[derive(Debug, Deserialize)]
struct CfApiError {
    code: i64,
    message: String,
}

#[derive(Debug, Deserialize)]
struct CfTokenVerifyResult {
    id: Option<String>,
    status: String,
}

#[derive(Debug, Deserialize)]
struct CfZone {
    id: String,
    name: String,
    #[serde(default)]
    status: String,
}

#[derive(Debug, Deserialize)]
struct CfDnsRecord {
    id: String,
    #[serde(rename = "type")]
    _record_type: String,
    #[serde(rename = "name")]
    _name: String,
    content: String,
    #[serde(default)]
    proxied: bool,
    #[serde(default = "default_ttl")]
    ttl: u32,
    #[serde(default)]
    comment: Option<String>,
}

fn default_ttl() -> u32 {
    1
}

#[derive(Debug, Serialize)]
struct CfPatchRecordBody<'a> {
    #[serde(rename = "type")]
    record_type: &'a str,
    name: &'a str,
    content: String,
    ttl: u32,
    proxied: bool,
    comment: &'a str,
}

impl CloudflareProvider {
    pub fn new(api_token: String, proxy: &ProxyConfig) -> Result<Self> {
        let client = build_api_client(proxy)?;
        Ok(Self {
            client,
            api_token,
            base_url: DEFAULT_CLOUDFLARE_API_BASE.to_string(),
            zone_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    /// Verify API token validity and list accessible active zones.
    pub async fn verify_token(&self) -> Result<TokenVerifyInfo> {
        let url = format!("{}/user/tokens/verify", self.base_url);
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&self.api_token)
            .send()
            .await?;
        let verified: CfTokenVerifyResult = parse_cf_response(resp).await?;
        let zones = self.list_zones().await.unwrap_or_default();

        Ok(TokenVerifyInfo {
            status: verified.status,
            id: verified.id,
            zones,
        })
    }

    /// Fetch accessible active zones for this token.
    pub async fn list_zones(&self) -> Result<Vec<ZoneInfo>> {
        let url = format!("{}/zones?status=active&per_page=50", self.base_url);
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&self.api_token)
            .send()
            .await?;
        let zones: Vec<CfZone> = parse_cf_response(resp).await?;

        let mut cache = self.zone_cache.write().await;
        for z in &zones {
            cache.insert(z.name.to_ascii_lowercase(), z.id.clone());
        }

        Ok(zones
            .into_iter()
            .map(|z| ZoneInfo {
                id: z.id,
                name: z.name,
                status: z.status,
            })
            .collect())
    }

    /// Resolve a domain name (including multi-level TLDs and wildcards) to its Cloudflare `zone_id`.
    pub async fn resolve_zone_id(&self, domain: &str) -> Result<String> {
        let candidates = domain_suffix_candidates(domain);
        if candidates.is_empty() {
            return Err(IpulseError::ProviderPermanent(format!(
                "invalid domain name '{domain}' for zone lookup"
            )));
        }

        {
            let cache = self.zone_cache.read().await;
            for candidate in &candidates {
                if let Some(id) = cache.get(candidate) {
                    return Ok(id.clone());
                }
            }
        }

        for candidate in &candidates {
            let url = format!("{}/zones", self.base_url);
            let resp = self
                .client
                .get(&url)
                .bearer_auth(&self.api_token)
                .query(&[("name", candidate.as_str()), ("status", "active")])
                .send()
                .await?;
            let zones: Vec<CfZone> = parse_cf_response(resp).await?;
            if let Some(zone) = zones.into_iter().next() {
                debug!(domain, zone = %zone.name, zone_id = %zone.id, "resolved Cloudflare zone");
                let mut cache = self.zone_cache.write().await;
                cache.insert(zone.name.to_ascii_lowercase(), zone.id.clone());
                cache.insert(domain.trim_end_matches('.').to_ascii_lowercase(), zone.id.clone());
                return Ok(zone.id);
            }
        }

        Err(IpulseError::ProviderPermanent(format!(
            "no active Cloudflare zone found matching '{domain}'"
        )))
    }

    /// Synchronize a single A or AAAA DNS record idempotently.
    pub async fn sync_record(&self, req: &SyncRecordRequest) -> Result<SyncOutcome> {
        let zone_id = match req.zone_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => self.resolve_zone_id(&req.name).await?,
        };

        let list_url = format!("{}/zones/{zone_id}/dns_records", self.base_url);
        let resp = self
            .client
            .get(&list_url)
            .bearer_auth(&self.api_token)
            .query(&[
                ("type", req.record_type.as_str()),
                ("name", req.name.as_str()),
            ])
            .send()
            .await?;
        let existing: Vec<CfDnsRecord> = parse_cf_response(resp).await?;

        let target_record = match existing.len() {
            0 => None,
            1 => existing.into_iter().next(),
            n => {
                let managed: Vec<CfDnsRecord> = existing
                    .into_iter()
                    .filter(|r| {
                        r.comment
                            .as_deref()
                            .map(|c| c.contains(&req.comment))
                            .unwrap_or(false)
                    })
                    .collect();
                if managed.len() == 1 {
                    managed.into_iter().next()
                } else {
                    return Err(IpulseError::ProviderPermanent(format!(
                        "found {n} {} records for '{}' and {} match comment '{}'; refusing to overwrite ambiguous records",
                        req.record_type,
                        req.name,
                        managed.len(),
                        req.comment
                    )));
                }
            }
        };

        match target_record {
            Some(record) => {
                let old_ip = record.content.trim().parse::<IpAddr>().ok();
                let ip_matches = old_ip == Some(req.ip);
                let meta_matches = record.proxied == req.proxied && record.ttl == req.ttl;

                if ip_matches && meta_matches {
                    debug!(
                        name = %req.name,
                        record_type = %req.record_type,
                        ip = %req.ip,
                        "Cloudflare DNS record already up to date"
                    );
                    return Ok(SyncOutcome::Unchanged {
                        current_ip: req.ip,
                        record_id: record.id,
                    });
                }

                let patch_url =
                    format!("{}/zones/{zone_id}/dns_records/{}", self.base_url, record.id);
                let body = CfPatchRecordBody {
                    record_type: req.record_type.as_str(),
                    name: &req.name,
                    content: req.ip.to_string(),
                    ttl: req.ttl,
                    proxied: req.proxied,
                    comment: &req.comment,
                };

                let patch_resp = self
                    .client
                    .patch(&patch_url)
                    .bearer_auth(&self.api_token)
                    .json(&body)
                    .send()
                    .await?;
                let updated: CfDnsRecord = parse_cf_response(patch_resp).await?;

                info!(
                    name = %req.name,
                    record_type = %req.record_type,
                    old = ?old_ip,
                    new = %req.ip,
                    "updated Cloudflare DNS record"
                );
                Ok(SyncOutcome::Updated {
                    old_ip,
                    new_ip: req.ip,
                    record_id: updated.id,
                })
            }
            None => {
                if !req.create_if_missing {
                    return Err(IpulseError::ProviderPermanent(format!(
                        "{} record for '{}' does not exist and create_if_missing is false",
                        req.record_type, req.name
                    )));
                }

                let create_url = format!("{}/zones/{zone_id}/dns_records", self.base_url);
                let body = CfPatchRecordBody {
                    record_type: req.record_type.as_str(),
                    name: &req.name,
                    content: req.ip.to_string(),
                    ttl: req.ttl,
                    proxied: req.proxied,
                    comment: &req.comment,
                };

                let create_resp = self
                    .client
                    .post(&create_url)
                    .bearer_auth(&self.api_token)
                    .json(&body)
                    .send()
                    .await?;
                let created: CfDnsRecord = parse_cf_response(create_resp).await?;

                info!(
                    name = %req.name,
                    record_type = %req.record_type,
                    ip = %req.ip,
                    "created Cloudflare DNS record"
                );
                Ok(SyncOutcome::Created {
                    new_ip: req.ip,
                    record_id: created.id,
                })
            }
        }
    }
}

/// Build progressive candidate zone names from most-specific to least-specific (min 2 labels).
pub fn domain_suffix_candidates(domain: &str) -> Vec<String> {
    let cleaned = domain
        .trim()
        .trim_end_matches('.')
        .trim_start_matches("*.")
        .to_ascii_lowercase();
    let labels: Vec<&str> = cleaned.split('.').filter(|s| !s.is_empty()).collect();
    if labels.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for start in 0..=(labels.len() - 2) {
        out.push(labels[start..].join("."));
    }
    out
}

async fn parse_cf_response<T: for<'de> Deserialize<'de>>(resp: reqwest::Response) -> Result<T> {
    let status = resp.status();
    let retry_after = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(60);

    let body_text = resp.text().await?;

    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(IpulseError::Auth(format!(
            "Cloudflare HTTP {}: {}",
            status.as_u16(),
            extract_cf_error_summary(&body_text)
        )));
    }

    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(IpulseError::RateLimited {
            retry_after_secs: retry_after,
            message: extract_cf_error_summary(&body_text),
        });
    }

    if status.is_server_error() {
        return Err(IpulseError::ProviderTransient(format!(
            "Cloudflare server error HTTP {}: {}",
            status.as_u16(),
            extract_cf_error_summary(&body_text)
        )));
    }

    let envelope: CfEnvelope<T> = serde_json::from_str(&body_text).map_err(|e| {
        IpulseError::ProviderTransient(format!(
            "unexpected Cloudflare response (HTTP {}): {e}",
            status.as_u16()
        ))
    })?;

    if !envelope.success || !status.is_success() {
        let msg = if envelope.errors.is_empty() {
            format!("HTTP {}", status.as_u16())
        } else {
            envelope
                .errors
                .iter()
                .map(|e| format!("[{}] {}", e.code, e.message))
                .collect::<Vec<_>>()
                .join("; ")
        };
        if status.is_client_error() {
            return Err(IpulseError::ProviderPermanent(msg));
        }
        return Err(IpulseError::ProviderTransient(msg));
    }

    envelope.result.ok_or_else(|| {
        IpulseError::ProviderTransient("Cloudflare response had success=true but empty result".into())
    })
}

fn extract_cf_error_summary(body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(arr) = val.get("errors").and_then(|v| v.as_array())
        && !arr.is_empty()
    {
        return arr
            .iter()
            .filter_map(|e| {
                let code = e.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
                let msg = e.get("message").and_then(|m| m.as_str())?;
                Some(format!("[{code}] {msg}"))
            })
            .collect::<Vec<_>>()
            .join("; ");
    }
    body.chars().take(180).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::RecordType;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server(
        handler: impl Fn(&str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");

                    let (status, extra_headers, body) = handler(method, path);
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        format!("http://{addr}")
    }

    #[test]
    fn suffix_candidates_handle_multilevel_and_wildcard() {
        assert_eq!(
            domain_suffix_candidates("*.nas.home.example.co.uk"),
            vec![
                "nas.home.example.co.uk",
                "home.example.co.uk",
                "example.co.uk",
                "co.uk",
            ]
        );
    }

    #[tokio::test]
    async fn sync_skips_canonical_equal_ipv6_and_patches_on_change() {
        let base = spawn_mock_server(|method, path| {
            if method == "GET" && path.starts_with("/zones?") {
                if path.contains("name=example.co.uk") {
                    return (
                        200,
                        "",
                        r#"{"success":true,"errors":[],"result":[{"id":"z1","name":"example.co.uk","status":"active"}]}"#.into(),
                    );
                }
                return (200, "", r#"{"success":true,"errors":[],"result":[]}"#.into());
            }
            if method == "GET" && path.starts_with("/zones/z1/dns_records") {
                return (
                    200,
                    "",
                    r#"{"success":true,"errors":[],"result":[{"id":"r1","type":"AAAA","name":"home.example.co.uk","content":"240e:03b1:0000:0000:0000:0000:0000:1a4f","proxied":false,"ttl":1,"comment":"managed-by:ipulse"}]}"#.into(),
                );
            }
            if method == "PATCH" && path == "/zones/z1/dns_records/r1" {
                return (
                    200,
                    "",
                    r#"{"success":true,"errors":[],"result":{"id":"r1","type":"AAAA","name":"home.example.co.uk","content":"240e:3b1::2b5e","proxied":false,"ttl":1,"comment":"managed-by:ipulse"}}"#.into(),
                );
            }
            (404, "", r#"{"success":false,"errors":[{"code":404,"message":"not found"}]}"#.into())
        })
        .await;

        let cf = CloudflareProvider::new("tok".into(), &ProxyConfig::default())
            .unwrap()
            .with_base_url(base);

        // Canonical-equal IPv6 -> Unchanged
        let res1 = cf
            .sync_record(&SyncRecordRequest {
                name: "home.example.co.uk".into(),
                zone_id: None,
                record_type: RecordType::Aaaa,
                ip: "240e:3b1::1a4f".parse().unwrap(),
                proxied: false,
                ttl: 1,
                create_if_missing: true,
                comment: "managed-by:ipulse".into(),
            })
            .await
            .unwrap();
        assert!(matches!(res1, SyncOutcome::Unchanged { .. }));

        // Different IPv6 -> Updated via PATCH (and zone_id served from cache)
        let res2 = cf
            .sync_record(&SyncRecordRequest {
                name: "home.example.co.uk".into(),
                zone_id: None,
                record_type: RecordType::Aaaa,
                ip: "240e:3b1::2b5e".parse().unwrap(),
                proxied: false,
                ttl: 1,
                create_if_missing: true,
                comment: "managed-by:ipulse".into(),
            })
            .await
            .unwrap();
        assert!(matches!(res2, SyncOutcome::Updated { .. }));
    }

    #[tokio::test]
    async fn sync_protects_ambiguous_multiple_records_and_handles_rate_limit() {
        let base = spawn_mock_server(|method, path| {
            if method == "GET" && path.contains("name=ambig.example.com") {
                return (
                    200,
                    "",
                    r#"{"success":true,"errors":[],"result":[
                        {"id":"r1","type":"A","name":"ambig.example.com","content":"1.1.1.1","proxied":false,"ttl":1},
                        {"id":"r2","type":"A","name":"ambig.example.com","content":"1.1.1.2","proxied":false,"ttl":1}
                    ]}"#.into(),
                );
            }
            if method == "GET" && path.contains("name=limited.example.com") {
                return (
                    429,
                    "Retry-After: 42\r\n",
                    r#"{"success":false,"errors":[{"code":10000,"message":"rate limited"}]}"#.into(),
                );
            }
            (401, "", r#"{"success":false,"errors":[{"code":9109,"message":"invalid token"}]}"#.into())
        })
        .await;

        let cf = CloudflareProvider::new("tok".into(), &ProxyConfig::default())
            .unwrap()
            .with_base_url(base);

        let err = cf
            .sync_record(&SyncRecordRequest {
                name: "ambig.example.com".into(),
                zone_id: Some("z1".into()),
                record_type: RecordType::A,
                ip: "203.0.113.10".parse().unwrap(),
                proxied: false,
                ttl: 1,
                create_if_missing: true,
                comment: "managed-by:ipulse".into(),
            })
            .await
            .unwrap_err();
        assert!(matches!(err, IpulseError::ProviderPermanent(_)));

        let err429 = cf
            .sync_record(&SyncRecordRequest {
                name: "limited.example.com".into(),
                zone_id: Some("z1".into()),
                record_type: RecordType::A,
                ip: "203.0.113.10".parse().unwrap(),
                proxied: false,
                ttl: 1,
                create_if_missing: true,
                comment: "managed-by:ipulse".into(),
            })
            .await
            .unwrap_err();
        assert!(matches!(
            err429,
            IpulseError::RateLimited {
                retry_after_secs: 42,
                ..
            }
        ));
        assert!(err429.is_transient());

        let err401 = cf.verify_token().await.unwrap_err();
        assert!(matches!(err401, IpulseError::Auth(_)));
        assert!(!err401.is_transient());
    }
}
