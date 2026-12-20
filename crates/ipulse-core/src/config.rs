use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{IpulseError, Result};

pub const DEFAULT_MANAGED_COMMENT: &str = "managed-by:ipulse";
pub const KEYRING_SERVICE: &str = "ipulse-ddns";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub ip: IpConfig,
    pub api_proxy: ProxyConfig,
    pub accounts: BTreeMap<String, AccountConfig>,
    pub records: Vec<RecordConfig>,
    pub webhooks: Vec<WebhookConfig>,
}

impl Default for Config {
    fn default() -> Self {
        let mut accounts = BTreeMap::new();
        accounts.insert("default".to_string(), AccountConfig::default());
        Self {
            general: GeneralConfig::default(),
            ip: IpConfig::default(),
            api_proxy: ProxyConfig::default(),
            accounts,
            records: Vec::new(),
            webhooks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GeneralConfig {
    pub check_interval_secs: u64,
    pub debounce_secs: u64,
    pub watch_network: bool,
    pub language: LanguagePreference,
    pub theme: ThemePreference,
    pub notify_on_change: bool,
    pub notify_on_error: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            check_interval_secs: 300,
            debounce_secs: 3,
            watch_network: true,
            language: LanguagePreference::Auto,
            theme: ThemePreference::Auto,
            notify_on_change: true,
            notify_on_error: true,
            close_to_tray: true,
            autostart: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LanguagePreference {
    #[default]
    Auto,
    ZhCn,
    En,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreference {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct IpConfig {
    pub v4: IpStackConfig,
    pub v6: IpStackConfig,
}

impl Default for IpConfig {
    fn default() -> Self {
        Self {
            v4: IpStackConfig::default_v4(),
            v6: IpStackConfig::default_v6(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum IpDetectionMode {
    #[default]
    Interface,
    Public,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct IpStackConfig {
    pub enabled: bool,
    pub mode: IpDetectionMode,
    pub fallback_to_public: bool,
    pub interface: Option<String>,
    pub ignore_temporary: bool,
    pub endpoints: Vec<String>,
}

impl Default for IpStackConfig {
    fn default() -> Self {
        Self::default_v4()
    }
}

impl IpStackConfig {
    pub fn default_v4() -> Self {
        Self {
            enabled: true,
            mode: IpDetectionMode::Interface,
            fallback_to_public: true,
            interface: None,
            ignore_temporary: true,
            endpoints: vec![
                "https://1.1.1.1/cdn-cgi/trace".to_string(),
                "https://api.ipify.org".to_string(),
                "https://ipv4.icanhazip.com".to_string(),
            ],
        }
    }

    pub fn default_v6() -> Self {
        Self {
            enabled: true,
            mode: IpDetectionMode::Interface,
            fallback_to_public: true,
            interface: None,
            ignore_temporary: true,
            endpoints: vec![
                "https://[2606:4700:4700::1111]/cdn-cgi/trace".to_string(),
                "https://api6.ipify.org".to_string(),
                "https://ipv6.icanhazip.com".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ProxyMode {
    #[default]
    Direct,
    System,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    #[default]
    Cloudflare,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TokenSource {
    #[default]
    Env,
    Keyring,
    Inline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AccountConfig {
    pub provider: ProviderKind,
    pub token_source: TokenSource,
    pub token_env: Option<String>,
    pub keyring_key: Option<String>,
    pub token: Option<String>,
}

impl Default for AccountConfig {
    fn default() -> Self {
        Self {
            provider: ProviderKind::Cloudflare,
            token_source: TokenSource::Env,
            token_env: Some("CF_API_TOKEN".to_string()),
            keyring_key: None,
            token: None,
        }
    }
}

impl AccountConfig {
    /// Resolve the active API token according to `token_source`.
    pub fn resolve_token(&self, account_name: &str) -> Result<String> {
        let token = match self.token_source {
            TokenSource::Env => {
                let env_name = self
                    .token_env
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("CF_API_TOKEN");
                std::env::var(env_name).map_err(|_| {
                    IpulseError::Config(format!(
                        "account '{account_name}': environment variable '{env_name}' is not set"
                    ))
                })?
            }
            TokenSource::Inline => self
                .token
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    IpulseError::Config(format!(
                        "account '{account_name}': inline token is empty"
                    ))
                })?,
            TokenSource::Keyring => {
                let key = self
                    .keyring_key
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(account_name);
                load_keyring_token(key)?
            }
        };

        let trimmed = token.trim().to_string();
        if trimmed.is_empty() {
            return Err(IpulseError::Config(format!(
                "account '{account_name}': resolved API token is empty"
            )));
        }
        Ok(trimmed)
    }
}

/// Store a token inside the OS credential store (requires the `keyring` crate feature).
pub fn store_keyring_token(key: &str, token: &str) -> Result<()> {
    #[cfg(feature = "keyring")]
    {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|e| IpulseError::Keyring(e.to_string()))?;
        entry
            .set_password(token.trim())
            .map_err(|e| IpulseError::Keyring(e.to_string()))?;
        Ok(())
    }

    #[cfg(not(feature = "keyring"))]
    {
        let _ = (key, token);
        Err(IpulseError::Keyring(
            "this binary was compiled without OS keyring support; use env or inline token_source"
                .into(),
        ))
    }
}

/// Read a token from the OS credential store (requires the `keyring` crate feature).
pub fn load_keyring_token(key: &str) -> Result<String> {
    #[cfg(feature = "keyring")]
    {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|e| IpulseError::Keyring(e.to_string()))?;
        entry
            .get_password()
            .map_err(|e| IpulseError::Keyring(format!("failed to read keyring '{key}': {e}")))
    }

    #[cfg(not(feature = "keyring"))]
    {
        let _ = key;
        Err(IpulseError::Keyring(
            "this binary was compiled without OS keyring support; use env or inline token_source"
                .into(),
        ))
    }
}

/// Delete a token from the OS credential store.
pub fn delete_keyring_token(key: &str) -> Result<()> {
    #[cfg(feature = "keyring")]
    {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|e| IpulseError::Keyring(e.to_string()))?;
        entry
            .delete_credential()
            .map_err(|e| IpulseError::Keyring(e.to_string()))?;
        Ok(())
    }

    #[cfg(not(feature = "keyring"))]
    {
        let _ = key;
        Err(IpulseError::Keyring(
            "this binary was compiled without OS keyring support".into(),
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RecordConfig {
    pub account: String,
    pub name: String,
    pub zone_id: Option<String>,
    pub ipv4: bool,
    pub ipv6: bool,
    pub proxied: bool,
    pub ttl: u32,
    pub create_if_missing: bool,
    pub comment: Option<String>,
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            account: "default".to_string(),
            name: String::new(),
            zone_id: None,
            ipv4: true,
            ipv6: true,
            proxied: false,
            ttl: 1,
            create_if_missing: true,
            comment: Some(DEFAULT_MANAGED_COMMENT.to_string()),
        }
    }
}

impl RecordConfig {
    pub fn effective_comment(&self) -> &str {
        self.comment
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_MANAGED_COMMENT)
    }

    pub fn effective_zone_id(&self) -> Option<&str> {
        self.zone_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum WebhookMethod {
    #[default]
    Post,
    Get,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum WebhookEventKind {
    IpChanged,
    SyncFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WebhookConfig {
    pub name: String,
    pub enabled: bool,
    pub url: String,
    pub method: WebhookMethod,
    pub headers: BTreeMap<String, String>,
    pub body_template: Option<String>,
    pub events: Vec<WebhookEventKind>,
    pub error_cooldown_secs: u64,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            name: "default-webhook".to_string(),
            enabled: true,
            url: String::new(),
            method: WebhookMethod::Post,
            headers: BTreeMap::new(),
            body_template: None,
            events: vec![WebhookEventKind::IpChanged, WebhookEventKind::SyncFailed],
            error_cooldown_secs: 600,
        }
    }
}

impl Config {
    /// Load configuration from a TOML file.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&raw)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Load configuration from `path` if it exists, otherwise return `Config::default()`.
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::load(path)
        } else {
            Ok(Self::default())
        }
    }

    /// Atomically serialize and write configuration to `path` via a sibling temporary file.
    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }

        let content = toml::to_string_pretty(self)?;
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("config.toml");
        let tmp_name = format!(".{file_name}.tmp.{}", std::process::id());
        let tmp_path = path.with_file_name(tmp_name);

        {
            let mut file = std::fs::File::create(&tmp_path)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
        }

        std::fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Validate structural invariants in the configuration.
    pub fn validate(&self) -> Result<()> {
        if self.general.check_interval_secs < 10 {
            return Err(IpulseError::Config(
                "general.check_interval_secs must be at least 10 seconds".into(),
            ));
        }

        if self.api_proxy.mode == ProxyMode::Custom
            && self
                .api_proxy
                .url
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        {
            return Err(IpulseError::Config(
                "api_proxy.url must be set when api_proxy.mode is 'custom'".into(),
            ));
        }

        for (idx, record) in self.records.iter().enumerate() {
            let name = record.name.trim();
            if name.is_empty() {
                return Err(IpulseError::Config(format!(
                    "records[{idx}].name cannot be empty"
                )));
            }
            if !is_valid_dns_name(name) {
                return Err(IpulseError::Config(format!(
                    "records[{idx}].name '{name}' is not a valid domain name"
                )));
            }
            if !self.accounts.contains_key(&record.account) {
                return Err(IpulseError::Config(format!(
                    "records[{idx}] references unknown account '{}'",
                    record.account
                )));
            }
            if record.ttl != 1 && !(60..=86400).contains(&record.ttl) {
                return Err(IpulseError::Config(format!(
                    "records[{idx}].ttl must be 1 (Auto) or between 60 and 86400"
                )));
            }
        }

        for (idx, wh) in self.webhooks.iter().enumerate() {
            if wh.enabled && wh.url.trim().is_empty() {
                return Err(IpulseError::Config(format!(
                    "webhooks[{idx}].url cannot be empty when enabled"
                )));
            }
        }

        Ok(())
    }

    /// Produce a well-commented starter TOML configuration for `ipulse init`.
    pub fn sample_toml() -> String {
        r#"# IPulse DDNS Configuration
# Docs: https://github.com/ZIT-Studio/IPulse

[general]
check_interval_secs = 300   # Fallback polling interval in seconds
debounce_secs = 3           # Coalesce burst network-interface events
watch_network = true        # Enable native OS interface change watcher
language = "auto"           # "auto" | "zh-cn" | "en"
theme = "auto"              # "auto" | "light" | "dark"
notify_on_change = true
notify_on_error = true
close_to_tray = true
autostart = false

[ip.v4]
enabled = true
mode = "interface"          # "interface" (NIC-first) | "public" (HTTP probe only)
fallback_to_public = true   # If NIC has only private IPv4 (NAT), fall back to HTTP probe
# interface = "eth0"        # Optional: pin a specific network interface
endpoints = [
  "https://1.1.1.1/cdn-cgi/trace",
  "https://api.ipify.org",
  "https://ipv4.icanhazip.com",
]

[ip.v6]
enabled = true
mode = "interface"          # Reads stable public GUA directly from NIC by default
fallback_to_public = true
ignore_temporary = true     # Filter RFC 4941 temporary privacy IPv6 addresses
# interface = "eth0"
endpoints = [
  "https://[2606:4700:4700::1111]/cdn-cgi/trace",
  "https://api6.ipify.org",
  "https://ipv6.icanhazip.com",
]

[api_proxy]
# Applies ONLY to Cloudflare API and Webhook requests; IP probes always bypass proxies.
mode = "direct"             # "direct" | "system" | "custom"
# url = "http://127.0.0.1:7890"

[accounts.default]
provider = "cloudflare"
token_source = "env"        # "env" | "keyring" | "inline"
token_env = "CF_API_TOKEN"
# token = ""                # Only used when token_source = "inline"

[[records]]
account = "default"
name = "home.example.com"
zone_id = ""                # Leave empty to auto-resolve and cache from Cloudflare
ipv4 = true
ipv6 = true
proxied = false
ttl = 1                     # 1 = Auto, or 60..86400
create_if_missing = true
comment = "managed-by:ipulse"

# [[webhooks]]
# name = "feishu-bot"
# enabled = true
# url = "https://open.feishu.cn/open-apis/bot/v2/hook/your-hook-id"
# method = "POST"
# events = ["ip_changed", "sync_failed"]
# error_cooldown_secs = 600
# body_template = '{"msg_type":"text","content":{"text":"[IPulse] {{domain}} ({{record_type}}) {{old_ip}} -> {{new_ip}}"}}'
"#
        .to_string()
    }
}

fn is_valid_dns_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = trimmed.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for (i, label) in labels.iter().enumerate() {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if i == 0 && *label == "*" {
            continue;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_toml_parses_and_validates() {
        let cfg: Config = toml::from_str(&Config::sample_toml()).expect("sample TOML must parse");
        cfg.validate().expect("sample TOML must validate");
        assert_eq!(cfg.ip.v4.mode, IpDetectionMode::Interface);
        assert!(cfg.ip.v4.fallback_to_public);
        assert_eq!(cfg.ip.v6.mode, IpDetectionMode::Interface);
        assert!(cfg.ip.v6.ignore_temporary);
        assert_eq!(cfg.records.len(), 1);
        assert_eq!(cfg.records[0].name, "home.example.com");
    }

    #[test]
    fn atomic_save_and_reload_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ipulse-test-cfg-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut cfg = Config::default();
        cfg.records.push(RecordConfig {
            name: "*.home.example.co.uk".to_string(),
            proxied: true,
            ..RecordConfig::default()
        });

        cfg.save_atomic(&path).expect("atomic save should succeed");
        let loaded = Config::load(&path).expect("load should succeed");
        assert_eq!(loaded, cfg);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validation_rejects_invalid_interval_and_unknown_account() {
        let mut cfg = Config::default();
        cfg.general.check_interval_secs = 5;
        assert!(cfg.validate().is_err());

        let mut cfg = Config::default();
        cfg.records.push(RecordConfig {
            account: "missing".into(),
            name: "a.example.com".into(),
            ..RecordConfig::default()
        });
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn valid_dns_names_accept_root_sub_and_wildcard() {
        assert!(is_valid_dns_name("example.com"));
        assert!(is_valid_dns_name("home.example.co.uk"));
        assert!(is_valid_dns_name("*.home.example.com"));
        assert!(!is_valid_dns_name("localhost"));
        assert!(!is_valid_dns_name("bad domain.com"));
        assert!(!is_valid_dns_name("-bad.example.com"));
    }
}
