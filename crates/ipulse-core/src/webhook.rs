use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use reqwest::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use serde::Serialize;
use tracing::{debug, warn};

use crate::config::{ProxyConfig, WebhookConfig, WebhookEventKind, WebhookMethod};
use crate::error::{IpulseError, Result};
use crate::provider::build_api_client;

#[derive(Debug, Clone, Serialize)]
pub struct WebhookPayload {
    pub event: WebhookEventKind,
    pub hostname: String,
    pub domain: String,
    pub record_type: String,
    pub old_ip: String,
    pub new_ip: String,
    pub error: String,
    pub timestamp: DateTime<Utc>,
}

impl WebhookPayload {
    pub fn sample_test() -> Self {
        Self {
            event: WebhookEventKind::IpChanged,
            hostname: detect_hostname(),
            domain: "test.example.com".to_string(),
            record_type: "AAAA".to_string(),
            old_ip: "240e:3b1::1".to_string(),
            new_ip: "240e:3b1::2".to_string(),
            error: String::new(),
            timestamp: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookPreset {
    GenericJson,
    Feishu,
    DingTalk,
    Discord,
    Slack,
    Telegram,
    Bark,
}

impl WebhookPreset {
    pub const ALL: &'static [Self] = &[
        Self::GenericJson,
        Self::Feishu,
        Self::DingTalk,
        Self::Discord,
        Self::Slack,
        Self::Telegram,
        Self::Bark,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::GenericJson => "Generic JSON",
            Self::Feishu => "Feishu / Lark",
            Self::DingTalk => "DingTalk",
            Self::Discord => "Discord",
            Self::Slack => "Slack",
            Self::Telegram => "Telegram Bot",
            Self::Bark => "Bark (iOS)",
        }
    }

    /// Return `(method, sample_url, body_template)` for quick GUI setup.
    pub fn template(&self) -> (WebhookMethod, &'static str, Option<&'static str>) {
        match self {
            Self::GenericJson => (WebhookMethod::Post, "https://example.com/webhook", None),
            Self::Feishu => (
                WebhookMethod::Post,
                "https://open.feishu.cn/open-apis/bot/v2/hook/YOUR_TOKEN",
                Some(
                    r#"{"msg_type":"text","content":{"text":"[IPulse] {{event}} | {{domain}} ({{record_type}}) {{old_ip}} -> {{new_ip}} {{error}}"}}"#,
                ),
            ),
            Self::DingTalk => (
                WebhookMethod::Post,
                "https://oapi.dingtalk.com/robot/send?access_token=YOUR_TOKEN",
                Some(
                    r#"{"msgtype":"text","text":{"content":"[IPulse] {{event}} | {{domain}} ({{record_type}}) {{old_ip}} -> {{new_ip}} {{error}}"}}"#,
                ),
            ),
            Self::Discord => (
                WebhookMethod::Post,
                "https://discord.com/api/webhooks/ID/TOKEN",
                Some(
                    r#"{"content":"**[IPulse]** `{{event}}` · `{{domain}}` ({{record_type}}): `{{old_ip}}` → `{{new_ip}}` {{error}}"}"#,
                ),
            ),
            Self::Slack => (
                WebhookMethod::Post,
                "https://hooks.slack.com/services/T000/B000/XXXX",
                Some(
                    r#"{"text":"[IPulse] {{event}} · {{domain}} ({{record_type}}): {{old_ip}} -> {{new_ip}} {{error}}"}"#,
                ),
            ),
            Self::Telegram => (
                WebhookMethod::Post,
                "https://api.telegram.org/botYOUR_BOT_TOKEN/sendMessage",
                Some(
                    r#"{"chat_id":"YOUR_CHAT_ID","text":"[IPulse] {{event}} | {{domain}} ({{record_type}}) {{old_ip}} -> {{new_ip}} {{error}}"}"#,
                ),
            ),
            Self::Bark => (
                WebhookMethod::Post,
                "https://api.day.app/YOUR_DEVICE_KEY",
                Some(
                    r#"{"title":"IPulse · {{event}}","body":"{{domain}} ({{record_type}}) {{old_ip}} -> {{new_ip}} {{error}}"}"#,
                ),
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WebhookDispatchResult {
    pub webhook_name: String,
    pub status_code: Option<u16>,
    pub error: Option<String>,
}

/// Asynchronous templated webhook dispatcher with per-webhook error cooldown suppression.
#[derive(Clone)]
pub struct WebhookDispatcher {
    client: reqwest::Client,
    error_cooldowns: Arc<Mutex<HashMap<String, Instant>>>,
}

impl WebhookDispatcher {
    pub fn new(proxy: &ProxyConfig) -> Result<Self> {
        let client = build_api_client(proxy)?;
        Ok(Self {
            client,
            error_cooldowns: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Dispatch a payload to all enabled webhooks subscribed to `payload.event`.
    pub async fn dispatch_all(
        &self,
        webhooks: &[WebhookConfig],
        payload: &WebhookPayload,
    ) -> Vec<WebhookDispatchResult> {
        let mut results = Vec::new();
        for wh in webhooks {
            if !wh.enabled || wh.url.trim().is_empty() || !wh.events.contains(&payload.event) {
                continue;
            }
            if payload.event == WebhookEventKind::SyncFailed && self.is_in_cooldown(wh, payload) {
                debug!(webhook = %wh.name, domain = %payload.domain, "skipping error webhook due to cooldown");
                continue;
            }

            match self.send_one(wh, payload).await {
                Ok(code) => {
                    if payload.event == WebhookEventKind::SyncFailed {
                        self.mark_cooldown(wh, payload);
                    }
                    results.push(WebhookDispatchResult {
                        webhook_name: wh.name.clone(),
                        status_code: Some(code),
                        error: None,
                    });
                }
                Err(err) => {
                    warn!(webhook = %wh.name, error = %err, "webhook delivery failed");
                    results.push(WebhookDispatchResult {
                        webhook_name: wh.name.clone(),
                        status_code: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }
        results
    }

    /// Send a single test notification immediately, bypassing event filter & cooldown.
    pub async fn send_test(&self, webhook: &WebhookConfig) -> Result<u16> {
        if webhook.url.trim().is_empty() {
            return Err(IpulseError::Webhook("webhook URL is empty".into()));
        }
        let payload = WebhookPayload::sample_test();
        self.send_one(webhook, &payload).await
    }

    async fn send_one(&self, wh: &WebhookConfig, payload: &WebhookPayload) -> Result<u16> {
        let rendered_url = render_template(&wh.url, payload, false);
        let mut req = match wh.method {
            WebhookMethod::Post => self.client.post(&rendered_url),
            WebhookMethod::Get => self.client.get(&rendered_url),
        };

        let mut has_content_type = false;
        for (k, v) in &wh.headers {
            if k.eq_ignore_ascii_case("content-type") {
                has_content_type = true;
            }
            let name = HeaderName::from_bytes(k.as_bytes())
                .map_err(|e| IpulseError::Webhook(format!("invalid header name '{k}': {e}")))?;
            let val = HeaderValue::from_str(&render_template(v, payload, false))
                .map_err(|e| IpulseError::Webhook(format!("invalid header value for '{k}': {e}")))?;
            req = req.header(name, val);
        }

        if wh.method == WebhookMethod::Post {
            let body = match wh
                .body_template
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(tmpl) => {
                    let is_json = tmpl.starts_with('{') || tmpl.starts_with('[');
                    render_template(tmpl, payload, is_json)
                }
                None => serde_json::to_string(payload)?,
            };

            if !has_content_type {
                req = req.header(CONTENT_TYPE, "application/json");
            }
            req = req.body(body);
        }

        let resp = req.timeout(Duration::from_secs(10)).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let snippet: String = text.chars().take(160).collect();
            return Err(IpulseError::Webhook(format!(
                "HTTP {}: {}",
                status.as_u16(),
                snippet
            )));
        }
        Ok(status.as_u16())
    }

    fn cooldown_key(wh: &WebhookConfig, payload: &WebhookPayload) -> String {
        format!("{}:{}:{}", wh.name, payload.domain, payload.record_type)
    }

    fn is_in_cooldown(&self, wh: &WebhookConfig, payload: &WebhookPayload) -> bool {
        if wh.error_cooldown_secs == 0 {
            return false;
        }
        let guard = self.error_cooldowns.lock().unwrap();
        let key = Self::cooldown_key(wh, payload);
        guard
            .get(&key)
            .map(|last| last.elapsed() < Duration::from_secs(wh.error_cooldown_secs))
            .unwrap_or(false)
    }

    fn mark_cooldown(&self, wh: &WebhookConfig, payload: &WebhookPayload) {
        let mut guard = self.error_cooldowns.lock().unwrap();
        guard.insert(Self::cooldown_key(wh, payload), Instant::now());
    }
}

/// Replace `{{placeholder}}` tokens in a webhook template or URL.
pub fn render_template(template: &str, payload: &WebhookPayload, json_escape: bool) -> String {
    let event_str = match payload.event {
        WebhookEventKind::IpChanged => "ip_changed",
        WebhookEventKind::SyncFailed => "sync_failed",
    };
    let ts = payload.timestamp.to_rfc3339();

    let wrap = |s: &str| -> String {
        if json_escape {
            escape_json_fragment(s)
        } else {
            s.to_string()
        }
    };

    template
        .replace("{{event}}", &wrap(event_str))
        .replace("{{hostname}}", &wrap(&payload.hostname))
        .replace("{{domain}}", &wrap(&payload.domain))
        .replace("{{record_type}}", &wrap(&payload.record_type))
        .replace("{{old_ip}}", &wrap(&payload.old_ip))
        .replace("{{new_ip}}", &wrap(&payload.new_ip))
        .replace("{{error}}", &wrap(&payload.error))
        .replace("{{timestamp}}", &wrap(&ts))
}

fn escape_json_fragment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub fn detect_hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown-host".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn template_rendering_escapes_json_safely() {
        let payload = WebhookPayload {
            event: WebhookEventKind::SyncFailed,
            hostname: "srv-01".into(),
            domain: "home.example.com".into(),
            record_type: "A".into(),
            old_ip: "203.0.113.1".into(),
            new_ip: "203.0.113.2".into(),
            error: "bad \"quote\"\nline2".into(),
            timestamp: Utc::now(),
        };

        let tmpl = r#"{"text":"{{domain}} {{error}}"}"#;
        let rendered = render_template(tmpl, &payload, true);
        let parsed: serde_json::Value =
            serde_json::from_str(&rendered).expect("rendered JSON must stay valid");
        assert_eq!(
            parsed["text"].as_str().unwrap(),
            "home.example.com bad \"quote\"\nline2"
        );
    }

    #[tokio::test]
    async fn webhook_dispatcher_sends_and_enforces_error_cooldown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    let _ = stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                        .await;
                });
            }
        });

        let dispatcher = WebhookDispatcher::new(&ProxyConfig::default()).unwrap();
        let wh = WebhookConfig {
            name: "test-hook".into(),
            enabled: true,
            url: format!("http://{addr}/hook"),
            error_cooldown_secs: 60,
            ..WebhookConfig::default()
        };

        let fail_payload = WebhookPayload {
            event: WebhookEventKind::SyncFailed,
            hostname: "node".into(),
            domain: "a.example.com".into(),
            record_type: "A".into(),
            old_ip: String::new(),
            new_ip: String::new(),
            error: "timeout".into(),
            timestamp: Utc::now(),
        };

        let r1 = dispatcher.dispatch_all(std::slice::from_ref(&wh), &fail_payload).await;
        assert_eq!(r1.len(), 1);
        assert_eq!(r1[0].status_code, Some(200));

        // Second identical failure inside cooldown should be skipped
        let r2 = dispatcher.dispatch_all(std::slice::from_ref(&wh), &fail_payload).await;
        assert!(r2.is_empty());
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}
