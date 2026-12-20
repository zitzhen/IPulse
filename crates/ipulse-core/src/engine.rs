use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, watch};
use tracing::{error, info, warn};

use crate::config::{Config, WebhookEventKind};
use crate::error::Result;
use crate::history::{HistoryAction, HistoryEntry, HistoryStore};
use crate::ip::{DetectedIp, IpDetector};
use crate::provider::cloudflare::CloudflareProvider;
use crate::provider::{RecordType, SyncOutcome, SyncRecordRequest};
use crate::watcher::{NetworkChangeEvent, NetworkWatcherHandle, spawn_network_watcher};
use crate::webhook::{WebhookDispatcher, WebhookPayload, detect_hostname};

#[derive(Debug, Clone)]
pub enum EngineCommand {
    SyncNow { force: bool },
    Pause,
    Resume,
    ReloadConfig(Box<Config>),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineHealth {
    Idle,
    Syncing,
    Synced,
    Paused,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordSyncState {
    Pending,
    Synced,
    Updated,
    Error(String),
    Skipped(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordStatusSnapshot {
    pub account: String,
    pub name: String,
    pub record_type: RecordType,
    pub proxied: bool,
    pub ttl: u32,
    pub current_ip: Option<IpAddr>,
    pub state: RecordSyncState,
    pub last_synced: Option<DateTime<Utc>>,
    pub last_latency_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub health: EngineHealth,
    pub paused: bool,
    pub watcher_active: bool,
    pub ipv4: Option<DetectedIp>,
    pub ipv6: Option<DetectedIp>,
    pub ipv4_error: Option<String>,
    pub ipv6_error: Option<String>,
    pub records: Vec<RecordStatusSnapshot>,
    pub last_sync_at: Option<DateTime<Utc>>,
    pub next_poll_at: Option<DateTime<Utc>>,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            health: EngineHealth::Idle,
            paused: false,
            watcher_active: false,
            ipv4: None,
            ipv6: None,
            ipv4_error: None,
            ipv6_error: None,
            records: Vec::new(),
            last_sync_at: None,
            next_poll_at: None,
            consecutive_failures: 0,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: LogLevel,
    pub tag: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Log(LogEntry),
    IpChanged {
        domain: String,
        record_type: RecordType,
        old_ip: Option<IpAddr>,
        new_ip: IpAddr,
    },
    SyncError {
        domain: Option<String>,
        message: String,
    },
    HistoryAppended(HistoryEntry),
}

/// Control & observation handle for a running `SyncEngine`.
#[derive(Clone)]
pub struct EngineHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
    snapshot_rx: watch::Receiver<EngineSnapshot>,
    event_tx: broadcast::Sender<EngineEvent>,
}

impl EngineHandle {
    pub async fn sync_now(&self, force: bool) {
        let _ = self.cmd_tx.send(EngineCommand::SyncNow { force }).await;
    }

    pub fn try_sync_now(&self, force: bool) {
        let _ = self.cmd_tx.try_send(EngineCommand::SyncNow { force });
    }

    pub async fn pause(&self) {
        let _ = self.cmd_tx.send(EngineCommand::Pause).await;
    }

    pub fn try_pause(&self) {
        let _ = self.cmd_tx.try_send(EngineCommand::Pause);
    }

    pub async fn resume(&self) {
        let _ = self.cmd_tx.send(EngineCommand::Resume).await;
    }

    pub fn try_resume(&self) {
        let _ = self.cmd_tx.try_send(EngineCommand::Resume);
    }

    pub async fn reload_config(&self, config: Config) {
        let _ = self
            .cmd_tx
            .send(EngineCommand::ReloadConfig(Box::new(config)))
            .await;
    }

    pub async fn shutdown(&self) {
        let _ = self.cmd_tx.send(EngineCommand::Shutdown).await;
    }

    pub fn try_shutdown(&self) {
        let _ = self.cmd_tx.try_send(EngineCommand::Shutdown);
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn subscribe_snapshot(&self) -> watch::Receiver<EngineSnapshot> {
        self.snapshot_rx.clone()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<EngineEvent> {
        self.event_tx.subscribe()
    }
}

pub struct SyncEngine;

impl SyncEngine {
    /// Spawn the continuous DDNS sync engine in a background Tokio task.
    pub fn spawn(config: Config, history_store: HistoryStore) -> Result<EngineHandle> {
        let detector = IpDetector::new()?;
        let webhook_dispatcher = WebhookDispatcher::new(&config.api_proxy)?;

        let (cmd_tx, cmd_rx) = mpsc::channel(32);
        let initial_snapshot = build_initial_snapshot(&config);
        let (snapshot_tx, snapshot_rx) = watch::channel(initial_snapshot);
        let (event_tx, _) = broadcast::channel(256);

        let runner = EngineRunner {
            config,
            detector,
            webhook_dispatcher,
            history_store: Some(history_store),
            providers: HashMap::new(),
            snapshot_tx,
            event_tx: event_tx.clone(),
            hostname: detect_hostname(),
        };

        tokio::spawn(runner.run_loop(cmd_rx));

        Ok(EngineHandle {
            cmd_tx,
            snapshot_rx,
            event_tx,
        })
    }

    /// Execute a single detection & DNS synchronization cycle (used by `ipulse once`).
    pub async fn run_once(
        config: &Config,
        history_store: Option<HistoryStore>,
    ) -> Result<EngineSnapshot> {
        let detector = IpDetector::new()?;
        let webhook_dispatcher = WebhookDispatcher::new(&config.api_proxy)?;
        let initial_snapshot = build_initial_snapshot(config);
        let (snapshot_tx, snapshot_rx) = watch::channel(initial_snapshot);
        let (event_tx, _) = broadcast::channel(64);

        let mut runner = EngineRunner {
            config: config.clone(),
            detector,
            webhook_dispatcher,
            history_store,
            providers: HashMap::new(),
            snapshot_tx,
            event_tx,
            hostname: detect_hostname(),
        };

        let _ = runner.execute_sync("once", true).await;
        Ok(snapshot_rx.borrow().clone())
    }
}

struct EngineRunner {
    config: Config,
    detector: IpDetector,
    webhook_dispatcher: WebhookDispatcher,
    history_store: Option<HistoryStore>,
    providers: HashMap<String, CloudflareProvider>,
    snapshot_tx: watch::Sender<EngineSnapshot>,
    event_tx: broadcast::Sender<EngineEvent>,
    hostname: String,
}

impl EngineRunner {
    async fn run_loop(mut self, mut cmd_rx: mpsc::Receiver<EngineCommand>) {
        let mut watcher_handle: Option<NetworkWatcherHandle> = None;
        let mut watcher_rx: Option<mpsc::Receiver<NetworkChangeEvent>> = None;

        self.setup_watcher(&mut watcher_handle, &mut watcher_rx);

        // Trigger initial sync shortly after startup
        let initial_retry = self.execute_sync("startup", true).await;
        let mut next_retry_deadline = initial_retry.map(|d| tokio::time::Instant::now() + d);

        let mut poll_interval = Duration::from_secs(self.config.general.check_interval_secs.max(10));
        let poll_sleep = tokio::time::sleep(poll_interval);
        tokio::pin!(poll_sleep);
        self.update_next_poll_at(poll_interval);

        let retry_sleep = tokio::time::sleep(Duration::from_secs(3600));
        tokio::pin!(retry_sleep);
        if let Some(deadline) = next_retry_deadline {
            retry_sleep.as_mut().reset(deadline);
        }

        loop {
            let has_retry = next_retry_deadline.is_some();

            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(EngineCommand::SyncNow { force }) => {
                            next_retry_deadline = None;
                            if let Some(d) = self.execute_sync("manual", force).await {
                                let dl = tokio::time::Instant::now() + d;
                                next_retry_deadline = Some(dl);
                                retry_sleep.as_mut().reset(dl);
                            }
                            poll_sleep.as_mut().reset(tokio::time::Instant::now() + poll_interval);
                            self.update_next_poll_at(poll_interval);
                        }
                        Some(EngineCommand::Pause) => {
                            self.set_paused(true);
                            next_retry_deadline = None;
                            self.emit_log(LogLevel::Info, "ENGINE", "automatic synchronization paused");
                        }
                        Some(EngineCommand::Resume) => {
                            self.set_paused(false);
                            self.emit_log(LogLevel::Info, "ENGINE", "automatic synchronization resumed");
                            if let Some(d) = self.execute_sync("resume", false).await {
                                let dl = tokio::time::Instant::now() + d;
                                next_retry_deadline = Some(dl);
                                retry_sleep.as_mut().reset(dl);
                            }
                        }
                        Some(EngineCommand::ReloadConfig(new_cfg)) => {
                            self.apply_reloaded_config(*new_cfg, &mut watcher_handle, &mut watcher_rx);
                            poll_interval = Duration::from_secs(self.config.general.check_interval_secs.max(10));
                            poll_sleep.as_mut().reset(tokio::time::Instant::now() + poll_interval);
                            self.update_next_poll_at(poll_interval);
                            next_retry_deadline = None;
                            if !self.snapshot_tx.borrow().paused
                                && let Some(d) = self.execute_sync("config-reload", true).await
                            {
                                let dl = tokio::time::Instant::now() + d;
                                next_retry_deadline = Some(dl);
                                retry_sleep.as_mut().reset(dl);
                            }
                        }
                        Some(EngineCommand::Shutdown) | None => {
                            self.emit_log(LogLevel::Info, "ENGINE", "shutting down sync engine");
                            break;
                        }
                    }
                }

                maybe_net = recv_optional(&mut watcher_rx) => {
                    if let Some(evt) = maybe_net {
                        if self.snapshot_tx.borrow().paused {
                            continue;
                        }
                        self.emit_log(
                            LogLevel::Info,
                            "WATCHER",
                            format!("network change detected ({}); triggering sync", evt.reason),
                        );
                        next_retry_deadline = None;
                        if let Some(d) = self.execute_sync("network-event", false).await {
                            let dl = tokio::time::Instant::now() + d;
                            next_retry_deadline = Some(dl);
                            retry_sleep.as_mut().reset(dl);
                        }
                    } else {
                        // Watcher closed; mark inactive
                        watcher_rx = None;
                        self.snapshot_tx.send_modify(|s| s.watcher_active = false);
                    }
                }

                () = &mut poll_sleep => {
                    poll_sleep.as_mut().reset(tokio::time::Instant::now() + poll_interval);
                    self.update_next_poll_at(poll_interval);
                    if !self.snapshot_tx.borrow().paused {
                        next_retry_deadline = None;
                        if let Some(d) = self.execute_sync("poll", false).await {
                            let dl = tokio::time::Instant::now() + d;
                            next_retry_deadline = Some(dl);
                            retry_sleep.as_mut().reset(dl);
                        }
                    }
                }

                () = &mut retry_sleep, if has_retry => {
                    next_retry_deadline = None;
                    if !self.snapshot_tx.borrow().paused
                        && let Some(d) = self.execute_sync("retry", false).await
                    {
                        let dl = tokio::time::Instant::now() + d;
                        next_retry_deadline = Some(dl);
                        retry_sleep.as_mut().reset(dl);
                    }
                }
            }
        }
    }

    fn setup_watcher(
        &mut self,
        watcher_handle: &mut Option<NetworkWatcherHandle>,
        watcher_rx: &mut Option<mpsc::Receiver<NetworkChangeEvent>>,
    ) {
        *watcher_handle = None;
        *watcher_rx = None;

        if !self.config.general.watch_network {
            self.snapshot_tx.send_modify(|s| s.watcher_active = false);
            return;
        }

        let debounce = Duration::from_secs(self.config.general.debounce_secs.max(1));
        match spawn_network_watcher(debounce) {
            Ok((handle, rx)) => {
                *watcher_handle = Some(handle);
                *watcher_rx = Some(rx);
                self.snapshot_tx.send_modify(|s| s.watcher_active = true);
                self.emit_log(LogLevel::Info, "WATCHER", "OS network change watcher active");
            }
            Err(err) => {
                self.snapshot_tx.send_modify(|s| s.watcher_active = false);
                warn!(error = %err, "failed to start network watcher; falling back to polling only");
                self.emit_log(
                    LogLevel::Warn,
                    "WATCHER",
                    format!("network watcher unavailable ({err}); polling fallback active"),
                );
            }
        }
    }

    fn apply_reloaded_config(
        &mut self,
        new_cfg: Config,
        watcher_handle: &mut Option<NetworkWatcherHandle>,
        watcher_rx: &mut Option<mpsc::Receiver<NetworkChangeEvent>>,
    ) {
        self.config = new_cfg;
        self.providers.clear();
        if let Ok(dispatcher) = WebhookDispatcher::new(&self.config.api_proxy) {
            self.webhook_dispatcher = dispatcher;
        }
        self.setup_watcher(watcher_handle, watcher_rx);
        let reset_records = build_initial_snapshot(&self.config).records;
        self.snapshot_tx.send_modify(|s| {
            s.records = reset_records;
            s.last_error = None;
        });
        self.emit_log(LogLevel::Info, "CONFIG", "reloaded configuration");
    }

    fn set_paused(&self, paused: bool) {
        self.snapshot_tx.send_modify(|s| {
            s.paused = paused;
            s.health = if paused {
                EngineHealth::Paused
            } else {
                EngineHealth::Idle
            };
        });
    }

    fn update_next_poll_at(&self, interval: Duration) {
        let next = Utc::now()
            + chrono::Duration::from_std(interval).unwrap_or_else(|_| chrono::Duration::seconds(300));
        self.snapshot_tx.send_modify(|s| s.next_poll_at = Some(next));
    }

    /// Execute one full IP detection + Cloudflare sync pass.
    /// Returns `Some(delay)` if a transient failure occurred and should be retried with backoff.
    async fn execute_sync(&mut self, trigger: &str, _force: bool) -> Option<Duration> {
        self.snapshot_tx.send_modify(|s| s.health = EngineHealth::Syncing);
        self.emit_log(LogLevel::Info, "SYNC", format!("starting sync pass ({trigger})"));

        let mut any_transient_failure = false;
        let mut any_error: Option<String> = None;
        let mut explicit_retry_after: Option<Duration> = None;

        // 1. Detect IPv4 (preserving previous known IP on outage)
        let detected_v4 = if self.config.ip.v4.enabled {
            match self.detector.detect_v4(&self.config.ip.v4).await {
                Ok(ip) => {
                    self.snapshot_tx.send_modify(|s| {
                        s.ipv4 = Some(ip.clone());
                        s.ipv4_error = None;
                    });
                    Some(ip.addr)
                }
                Err(err) => {
                    let msg = err.to_string();
                    warn!(error = %msg, "IPv4 detection failed; preserving previous known IP");
                    self.emit_log(LogLevel::Warn, "IPV4", format!("detection failed: {msg}"));
                    self.snapshot_tx
                        .send_modify(|s| s.ipv4_error = Some(msg.clone()));
                    any_transient_failure = true;
                    any_error.get_or_insert(msg);
                    None
                }
            }
        } else {
            self.snapshot_tx.send_modify(|s| s.ipv4_error = None);
            None
        };

        // 2. Detect IPv6 (preserving previous known IP on outage)
        let detected_v6 = if self.config.ip.v6.enabled {
            match self.detector.detect_v6(&self.config.ip.v6).await {
                Ok(ip) => {
                    self.snapshot_tx.send_modify(|s| {
                        s.ipv6 = Some(ip.clone());
                        s.ipv6_error = None;
                    });
                    Some(ip.addr)
                }
                Err(err) => {
                    let msg = err.to_string();
                    warn!(error = %msg, "IPv6 detection failed; preserving previous known IP");
                    self.emit_log(LogLevel::Warn, "IPV6", format!("detection failed: {msg}"));
                    self.snapshot_tx
                        .send_modify(|s| s.ipv6_error = Some(msg.clone()));
                    any_transient_failure = true;
                    any_error.get_or_insert(msg);
                    None
                }
            }
        } else {
            self.snapshot_tx.send_modify(|s| s.ipv6_error = None);
            None
        };

        // 3. Synchronize configured DNS records
        let mut record_snapshots = Vec::new();
        let records = self.config.records.clone();

        for rec in &records {
            let pairs: &[(bool, RecordType, Option<IpAddr>)] = &[
                (rec.ipv4, RecordType::A, detected_v4),
                (rec.ipv6, RecordType::Aaaa, detected_v6),
            ];

            for &(enabled, record_type, maybe_ip) in pairs {
                if !enabled {
                    continue;
                }

                let Some(ip) = maybe_ip else {
                    record_snapshots.push(RecordStatusSnapshot {
                        account: rec.account.clone(),
                        name: rec.name.clone(),
                        record_type,
                        proxied: rec.proxied,
                        ttl: rec.ttl,
                        current_ip: None,
                        state: RecordSyncState::Skipped("IP unavailable".to_string()),
                        last_synced: None,
                        last_latency_ms: None,
                    });
                    continue;
                };

                let provider = match self.get_or_create_provider(&rec.account) {
                    Ok(p) => p,
                    Err(err) => {
                        let msg = err.to_string();
                        self.emit_log(
                            LogLevel::Error,
                            "AUTH",
                            format!("{} {}: {msg}", rec.name, record_type),
                        );
                        any_error.get_or_insert(msg.clone());
                        record_snapshots.push(RecordStatusSnapshot {
                            account: rec.account.clone(),
                            name: rec.name.clone(),
                            record_type,
                            proxied: rec.proxied,
                            ttl: rec.ttl,
                            current_ip: Some(ip),
                            state: RecordSyncState::Error(msg),
                            last_synced: None,
                            last_latency_ms: None,
                        });
                        continue;
                    }
                };

                let start = Instant::now();
                let req = SyncRecordRequest {
                    name: rec.name.clone(),
                    zone_id: rec.effective_zone_id().map(str::to_string),
                    record_type,
                    ip,
                    proxied: rec.proxied,
                    ttl: rec.ttl,
                    create_if_missing: rec.create_if_missing,
                    comment: rec.effective_comment().to_string(),
                };

                match provider.sync_record(&req).await {
                    Ok(SyncOutcome::Unchanged { current_ip, .. }) => {
                        let latency_ms = start.elapsed().as_millis() as u64;
                        record_snapshots.push(RecordStatusSnapshot {
                            account: rec.account.clone(),
                            name: rec.name.clone(),
                            record_type,
                            proxied: rec.proxied,
                            ttl: rec.ttl,
                            current_ip: Some(current_ip),
                            state: RecordSyncState::Synced,
                            last_synced: Some(Utc::now()),
                            last_latency_ms: Some(latency_ms),
                        });
                    }
                    Ok(SyncOutcome::Updated { old_ip, new_ip, .. }) => {
                        let latency_ms = start.elapsed().as_millis() as u64;
                        let old_str = old_ip
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "-".to_string());
                        self.emit_log(
                            LogLevel::Info,
                            "PATCH",
                            format!(
                                "{} {} {} -> {} ({latency_ms}ms)",
                                rec.name, record_type, old_str, new_ip
                            ),
                        );
                        let _ = self.event_tx.send(EngineEvent::IpChanged {
                            domain: rec.name.clone(),
                            record_type,
                            old_ip,
                            new_ip,
                        });
                        self.record_history(HistoryEntry {
                            timestamp: Utc::now(),
                            domain: rec.name.clone(),
                            record_type,
                            action: HistoryAction::Updated,
                            old_ip,
                            new_ip: Some(new_ip),
                            latency_ms,
                            error: None,
                        });
                        self.fire_webhooks(WebhookPayload {
                            event: WebhookEventKind::IpChanged,
                            hostname: self.hostname.clone(),
                            domain: rec.name.clone(),
                            record_type: record_type.as_str().to_string(),
                            old_ip: old_str,
                            new_ip: new_ip.to_string(),
                            error: String::new(),
                            timestamp: Utc::now(),
                        });
                        record_snapshots.push(RecordStatusSnapshot {
                            account: rec.account.clone(),
                            name: rec.name.clone(),
                            record_type,
                            proxied: rec.proxied,
                            ttl: rec.ttl,
                            current_ip: Some(new_ip),
                            state: RecordSyncState::Updated,
                            last_synced: Some(Utc::now()),
                            last_latency_ms: Some(latency_ms),
                        });
                    }
                    Ok(SyncOutcome::Created { new_ip, .. }) => {
                        let latency_ms = start.elapsed().as_millis() as u64;
                        self.emit_log(
                            LogLevel::Info,
                            "POST",
                            format!(
                                "created {} {} -> {} ({latency_ms}ms)",
                                rec.name, record_type, new_ip
                            ),
                        );
                        let _ = self.event_tx.send(EngineEvent::IpChanged {
                            domain: rec.name.clone(),
                            record_type,
                            old_ip: None,
                            new_ip,
                        });
                        self.record_history(HistoryEntry {
                            timestamp: Utc::now(),
                            domain: rec.name.clone(),
                            record_type,
                            action: HistoryAction::Created,
                            old_ip: None,
                            new_ip: Some(new_ip),
                            latency_ms,
                            error: None,
                        });
                        self.fire_webhooks(WebhookPayload {
                            event: WebhookEventKind::IpChanged,
                            hostname: self.hostname.clone(),
                            domain: rec.name.clone(),
                            record_type: record_type.as_str().to_string(),
                            old_ip: "-".to_string(),
                            new_ip: new_ip.to_string(),
                            error: String::new(),
                            timestamp: Utc::now(),
                        });
                        record_snapshots.push(RecordStatusSnapshot {
                            account: rec.account.clone(),
                            name: rec.name.clone(),
                            record_type,
                            proxied: rec.proxied,
                            ttl: rec.ttl,
                            current_ip: Some(new_ip),
                            state: RecordSyncState::Updated,
                            last_synced: Some(Utc::now()),
                            last_latency_ms: Some(latency_ms),
                        });
                    }
                    Err(err) => {
                        let latency_ms = start.elapsed().as_millis() as u64;
                        let msg = err.to_string();
                        if err.is_transient() {
                            any_transient_failure = true;
                            if let Some(ra) = err.retry_after() {
                                explicit_retry_after = Some(
                                    explicit_retry_after.map_or(ra, |prev| prev.max(ra)),
                                );
                            }
                        }
                        any_error.get_or_insert(msg.clone());
                        error!(domain = %rec.name, %record_type, error = %msg, "DNS sync failed");
                        self.emit_log(
                            LogLevel::Error,
                            "SYNC",
                            format!("{} {} failed: {msg}", rec.name, record_type),
                        );
                        let _ = self.event_tx.send(EngineEvent::SyncError {
                            domain: Some(rec.name.clone()),
                            message: msg.clone(),
                        });
                        self.record_history(HistoryEntry {
                            timestamp: Utc::now(),
                            domain: rec.name.clone(),
                            record_type,
                            action: HistoryAction::Failed,
                            old_ip: None,
                            new_ip: Some(ip),
                            latency_ms,
                            error: Some(msg.clone()),
                        });
                        self.fire_webhooks(WebhookPayload {
                            event: WebhookEventKind::SyncFailed,
                            hostname: self.hostname.clone(),
                            domain: rec.name.clone(),
                            record_type: record_type.as_str().to_string(),
                            old_ip: String::new(),
                            new_ip: ip.to_string(),
                            error: msg.clone(),
                            timestamp: Utc::now(),
                        });
                        record_snapshots.push(RecordStatusSnapshot {
                            account: rec.account.clone(),
                            name: rec.name.clone(),
                            record_type,
                            proxied: rec.proxied,
                            ttl: rec.ttl,
                            current_ip: Some(ip),
                            state: RecordSyncState::Error(msg),
                            last_synced: None,
                            last_latency_ms: Some(latency_ms),
                        });
                    }
                }
            }
        }

        let mut failures = self.snapshot_tx.borrow().consecutive_failures;
        if any_error.is_some() {
            failures = failures.saturating_add(1);
        } else {
            failures = 0;
        }

        let health = if self.snapshot_tx.borrow().paused {
            EngineHealth::Paused
        } else if any_error.is_some() {
            EngineHealth::Error
        } else {
            EngineHealth::Synced
        };

        self.snapshot_tx.send_modify(|s| {
            s.health = health;
            s.records = record_snapshots;
            s.last_sync_at = Some(Utc::now());
            s.consecutive_failures = failures;
            s.last_error = any_error;
        });

        if any_transient_failure {
            let delay = explicit_retry_after.unwrap_or_else(|| backoff_delay(failures));
            self.emit_log(
                LogLevel::Warn,
                "RETRY",
                format!("scheduling backoff retry in {}s", delay.as_secs()),
            );
            Some(delay)
        } else {
            None
        }
    }

    fn get_or_create_provider(&mut self, account_name: &str) -> Result<CloudflareProvider> {
        if let Some(p) = self.providers.get(account_name) {
            return Ok(p.clone());
        }
        let account = self.config.accounts.get(account_name).ok_or_else(|| {
            crate::error::IpulseError::Config(format!("account '{account_name}' not found"))
        })?;
        let token = account.resolve_token(account_name)?;
        let provider = CloudflareProvider::new(token, &self.config.api_proxy)?;
        self.providers.insert(account_name.to_string(), provider.clone());
        Ok(provider)
    }

    fn record_history(&self, entry: HistoryEntry) {
        if let Some(store) = &self.history_store
            && let Err(err) = store.append(&entry)
        {
            warn!(error = %err, "failed to append history.jsonl");
        }
        let _ = self.event_tx.send(EngineEvent::HistoryAppended(entry));
    }

    fn fire_webhooks(&self, payload: WebhookPayload) {
        let webhooks = self.config.webhooks.clone();
        if webhooks.is_empty() {
            return;
        }
        let dispatcher = self.webhook_dispatcher.clone();
        let event_tx = self.event_tx.clone();
        tokio::spawn(async move {
            let results = dispatcher.dispatch_all(&webhooks, &payload).await;
            for res in results {
                let (level, msg) = match (res.status_code, res.error) {
                    (Some(code), _) => (
                        LogLevel::Info,
                        format!("{} -> HTTP {code} OK", res.webhook_name),
                    ),
                    (_, Some(err)) => (
                        LogLevel::Warn,
                        format!("{} failed: {err}", res.webhook_name),
                    ),
                    _ => continue,
                };
                let _ = event_tx.send(EngineEvent::Log(LogEntry {
                    timestamp: Utc::now(),
                    level,
                    tag: "WEBHOOK".to_string(),
                    message: msg,
                }));
            }
        });
    }

    fn emit_log(&self, level: LogLevel, tag: &str, message: impl Into<String>) {
        let msg = message.into();
        match level {
            LogLevel::Info => info!(tag, "{msg}"),
            LogLevel::Warn => warn!(tag, "{msg}"),
            LogLevel::Error => error!(tag, "{msg}"),
        }
        let _ = self.event_tx.send(EngineEvent::Log(LogEntry {
            timestamp: Utc::now(),
            level,
            tag: tag.to_string(),
            message: msg,
        }));
    }
}

async fn recv_optional<T>(rx: &mut Option<mpsc::Receiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

fn build_initial_snapshot(config: &Config) -> EngineSnapshot {
    let mut records = Vec::new();
    for rec in &config.records {
        if rec.ipv4 {
            records.push(RecordStatusSnapshot {
                account: rec.account.clone(),
                name: rec.name.clone(),
                record_type: RecordType::A,
                proxied: rec.proxied,
                ttl: rec.ttl,
                current_ip: None,
                state: RecordSyncState::Pending,
                last_synced: None,
                last_latency_ms: None,
            });
        }
        if rec.ipv6 {
            records.push(RecordStatusSnapshot {
                account: rec.account.clone(),
                name: rec.name.clone(),
                record_type: RecordType::Aaaa,
                proxied: rec.proxied,
                ttl: rec.ttl,
                current_ip: None,
                state: RecordSyncState::Pending,
                last_synced: None,
                last_latency_ms: None,
            });
        }
    }
    EngineSnapshot {
        records,
        ..EngineSnapshot::default()
    }
}

/// Deterministic exponential backoff schedule capped at 60s (5s, 15s, 30s, 60s...).
pub fn backoff_delay(consecutive_failures: u32) -> Duration {
    let secs = match consecutive_failures {
        0 | 1 => 5,
        2 => 15,
        3 => 30,
        _ => 60,
    };
    Duration::from_secs(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_schedule_caps_at_60s() {
        assert_eq!(backoff_delay(1), Duration::from_secs(5));
        assert_eq!(backoff_delay(2), Duration::from_secs(15));
        assert_eq!(backoff_delay(3), Duration::from_secs(30));
        assert_eq!(backoff_delay(4), Duration::from_secs(60));
        assert_eq!(backoff_delay(99), Duration::from_secs(60));
    }

    #[tokio::test]
    async fn engine_supports_pause_resume_and_clean_shutdown() {
        let mut cfg = Config::default();
        cfg.general.watch_network = false;
        cfg.ip.v4.enabled = false;
        cfg.ip.v6.enabled = false;

        let dir = std::env::temp_dir().join(format!("ipulse-test-eng-{}", std::process::id()));
        let store = HistoryStore::new(dir.join("history.jsonl"));

        let handle = SyncEngine::spawn(cfg, store).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;

        handle.pause().await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(handle.snapshot().paused);
        assert_eq!(handle.snapshot().health, EngineHealth::Paused);

        handle.resume().await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!handle.snapshot().paused);

        handle.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
