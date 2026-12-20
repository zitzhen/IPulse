use std::collections::VecDeque;
use std::sync::Arc;

use iced::futures::stream;
use iced::widget::row;
use iced::{Element, Size, Subscription, Task, Theme, clipboard, window};
use ipulse_core::config::{
    AccountConfig, Config, IpDetectionMode, LanguagePreference, ProxyMode, RecordConfig,
    ThemePreference, TokenSource, WebhookConfig, WebhookEventKind, store_keyring_token,
};
use ipulse_core::engine::{
    EngineEvent, EngineHandle, EngineSnapshot, LogEntry, LogLevel, SyncEngine,
};
use ipulse_core::history::{HistoryEntry, HistoryStore};
use ipulse_core::ip::NetworkInterfaceInfo;
use ipulse_core::paths::AppPaths;
use ipulse_core::provider::cloudflare::CloudflareProvider;
use ipulse_core::webhook::{WebhookDispatcher, WebhookPreset};
use tokio::sync::{Mutex, mpsc};
use tracing::warn;

use crate::i18n::Lang;
use crate::platform::{SingleInstanceGuard, send_notification, set_autostart};
use crate::theme::ActiveTheme;
use crate::tray::{TrayCommand, TrayHandle, TraySnapshot};
use crate::ui;
use crate::ui::records::RecordForm;
use crate::ui::settings::{SettingsDraft, WebhookForm};

const MAX_IN_MEMORY_LOGS: usize = 300;
const MAX_IN_MEMORY_HISTORY: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Records,
    History,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryTab {
    Timeline,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub enum Message {
    Navigate(Page),
    WindowOpened(window::Id),
    WindowCloseRequested(window::Id),
    SnapshotUpdated(Box<EngineSnapshot>),
    EngineEventReceived(Box<EngineEvent>),
    TrayCommandReceived(TrayCommand),
    SyncNow,
    TogglePause,
    CopyIp(&'static str, String),
    ClearCopied,
    InterfacesLoaded(Vec<NetworkInterfaceInfo>),

    // Records CRUD
    OpenAddRecord,
    EditRecord(usize),
    DeleteRecord(usize),
    CancelRecordForm,
    RecordFormDomain(String),
    RecordFormAccount(String),
    RecordFormZoneId(String),
    RecordFormTtl(String),
    RecordFormIpv4(bool),
    RecordFormIpv6(bool),
    RecordFormProxied(bool),
    RecordFormCreateMissing(bool),
    SaveRecordForm,

    // History & Logs
    SetHistoryTab(HistoryTab),
    SetLogFilter(LogFilter),
    ClearLogs,
    CopyLogs,

    // Settings & Live Appearance
    SetLanguage(LanguagePreference),
    SetTheme(ThemePreference),
    SettingsPollInterval(String),
    SettingsDebounceSecs(String),
    SettingsWatchNetwork(bool),
    SettingsProxyMode(ProxyMode),
    SettingsProxyUrl(String),
    SettingsCloseToTray(bool),
    SettingsAutostart(bool),
    SettingsNotifyChange(bool),
    SettingsNotifyError(bool),
    SettingsTokenSource(TokenSource),
    SettingsTokenEnv(String),
    SettingsTokenValue(String),
    SaveTokenToKeyring,
    TestCloudflareToken,
    CloudflareTokenTested(Result<String, String>),
    SettingsV4Enabled(bool),
    SettingsV4Mode(IpDetectionMode),
    SettingsV4Fallback(bool),
    SettingsV4Interface(String),
    SettingsV6Enabled(bool),
    SettingsV6Mode(IpDetectionMode),
    SettingsV6Fallback(bool),
    SettingsV6IgnoreTemp(bool),
    SettingsV6Interface(String),
    RefreshInterfaces,
    SaveSettings,

    // Webhooks CRUD & Test
    OpenAddWebhook,
    EditWebhook(usize),
    DeleteWebhook(usize),
    CancelWebhookForm,
    WebhookApplyPreset(WebhookPreset),
    WebhookFormName(String),
    WebhookFormUrl(String),
    WebhookFormBody(String),
    WebhookFormEnabled(bool),
    WebhookFormOnChange(bool),
    WebhookFormOnError(bool),
    SaveWebhookForm,
    TestWebhook(usize),
    WebhookTested(Result<String, String>),
}

pub struct App {
    pub paths: AppPaths,
    pub config: Config,
    pub engine: EngineHandle,
    pub tray: TrayHandle,
    pub _instance_guard: Option<SingleInstanceGuard>,
    pub backend_rx: Arc<Mutex<mpsc::UnboundedReceiver<Message>>>,

    pub main_window: Option<window::Id>,
    pub page: Page,
    pub lang: Lang,
    pub active_theme: ActiveTheme,

    pub snapshot: EngineSnapshot,
    pub history: VecDeque<HistoryEntry>,
    pub logs: VecDeque<LogEntry>,
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub copied_label: Option<&'static str>,

    pub record_form: Option<RecordForm>,
    pub history_tab: HistoryTab,
    pub log_filter: LogFilter,

    pub settings: SettingsDraft,
    pub settings_feedback: Option<(bool, String)>,
    pub testing_token: bool,
    pub token_test_result: Option<(bool, String)>,
    pub webhook_form: Option<WebhookForm>,
    pub webhook_test_result: Option<(bool, String)>,
}

pub fn run_daemon() -> iced::Result {
    let fonts = crate::theme::init_system_fonts();
    tracing::info!(
        sans = fonts.sans_name,
        mono = fonts.mono_name,
        "launching IPulse desktop daemon"
    );
    iced::daemon(App::title, App::update, App::view)
        .default_font(fonts.sans)
        .subscription(App::subscription)
        .theme(App::theme)
        .run_with(App::boot)
}

impl App {
    fn boot() -> (Self, Task<Message>) {
        let paths = AppPaths::resolve(None).expect("failed to resolve OS app directories");
        let _ = paths.ensure_dirs();

        let instance_guard = match SingleInstanceGuard::acquire(&paths.lock_file) {
            Ok(g) => Some(g),
            Err(err) => {
                warn!(error = %err, "single-instance lock could not be acquired");
                None
            }
        };

        let config = Config::load_or_default(&paths.config_file).unwrap_or_else(|err| {
            warn!(error = %err, "failed to load config.toml; falling back to defaults");
            Config::default()
        });

        let history_store = HistoryStore::new(&paths.history_file);
        let initial_history: VecDeque<HistoryEntry> = history_store
            .load_recent(MAX_IN_MEMORY_HISTORY)
            .unwrap_or_default()
            .into();

        let lang = Lang::resolve(config.general.language);
        let active_theme = ActiveTheme::resolve(config.general.theme);

        let engine = SyncEngine::spawn(config.clone(), history_store)
            .expect("failed to start IPulse core engine");
        let initial_snap = engine.snapshot();

        let initial_tray = build_tray_snapshot(&initial_snap, &config, lang);
        let (tray, mut tray_rx) = TrayHandle::start(initial_tray);

        let (msg_tx, msg_rx) = mpsc::unbounded_channel::<Message>();
        let mut snap_rx = engine.subscribe_snapshot();
        let mut event_rx = engine.subscribe_events();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    Ok(()) = snap_rx.changed() => {
                        let snap = snap_rx.borrow().clone();
                        if msg_tx.send(Message::SnapshotUpdated(Box::new(snap))).is_err() {
                            break;
                        }
                    }
                    evt = event_rx.recv() => {
                        match evt {
                            Ok(e) => {
                                if msg_tx.send(Message::EngineEventReceived(Box::new(e))).is_err() {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                    Some(cmd) = tray_rx.recv() => {
                        if msg_tx.send(Message::TrayCommandReceived(cmd)).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let (win_id, open_task) = open_main_window();

        let detect_ifaces = Task::perform(
            async {
                ipulse_core::ip::interface::list_interfaces()
                    .await
                    .unwrap_or_default()
            },
            Message::InterfacesLoaded,
        );

        let settings_draft = SettingsDraft::from_config(&config);
        let app = Self {
            paths,
            config,
            engine,
            tray,
            _instance_guard: instance_guard,
            backend_rx: Arc::new(Mutex::new(msg_rx)),
            main_window: Some(win_id),
            page: Page::Dashboard,
            lang,
            active_theme,
            snapshot: initial_snap,
            history: initial_history,
            logs: VecDeque::new(),
            interfaces: Vec::new(),
            copied_label: None,
            record_form: None,
            history_tab: HistoryTab::Timeline,
            log_filter: LogFilter::All,
            settings: settings_draft,
            settings_feedback: None,
            testing_token: false,
            token_test_result: None,
            webhook_form: None,
            webhook_test_result: None,
        };

        (
            app,
            Task::batch([open_task.map(Message::WindowOpened), detect_ifaces]),
        )
    }

    fn title(&self, _window: window::Id) -> String {
        "IPulse — Cloudflare DDNS".to_string()
    }

    fn theme(&self, _window: window::Id) -> Theme {
        self.active_theme.iced_theme()
    }

    fn subscription(&self) -> Subscription<Message> {
        let rx = Arc::clone(&self.backend_rx);
        let backend_sub = Subscription::run_with_id(
            "ipulse-backend-stream",
            stream::unfold(rx, |rx| async move {
                let mut guard = rx.lock().await;
                let msg = guard.recv().await?;
                drop(guard);
                Some((msg, rx))
            }),
        );

        let close_sub = window::close_requests().map(Message::WindowCloseRequested);

        Subscription::batch([backend_sub, close_sub])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(page) => {
                self.page = page;
                Task::none()
            }

            Message::WindowOpened(id) => {
                self.main_window = Some(id);
                Task::none()
            }

            Message::WindowCloseRequested(id) => {
                if self.config.general.close_to_tray && self.tray.is_available() {
                    if self.main_window == Some(id) {
                        self.main_window = None;
                    }
                    window::close(id)
                } else {
                    self.engine.try_shutdown();
                    iced::exit()
                }
            }

            Message::SnapshotUpdated(snap) => {
                self.snapshot = *snap;
                self.sync_tray();
                Task::none()
            }

            Message::EngineEventReceived(evt) => {
                match *evt {
                    EngineEvent::Log(entry) => {
                        self.push_log(entry);
                    }
                    EngineEvent::HistoryAppended(entry) => {
                        self.history.push_front(entry);
                        while self.history.len() > MAX_IN_MEMORY_HISTORY {
                            self.history.pop_back();
                        }
                    }
                    EngineEvent::IpChanged {
                        domain,
                        record_type,
                        old_ip,
                        new_ip,
                    } => {
                        if self.config.general.notify_on_change {
                            let s = self.lang.strings();
                            let old_str = old_ip
                                .map(|ip| ip.to_string())
                                .unwrap_or_else(|| "-".to_string());
                            send_notification(
                                s.notif_changed_title,
                                &format!("{domain} ({record_type}): {old_str} -> {new_ip}"),
                            );
                        }
                    }
                    EngineEvent::SyncError { domain, message } => {
                        if self.config.general.notify_on_error {
                            let s = self.lang.strings();
                            let body = match domain {
                                Some(d) => format!("{d}: {message}"),
                                None => message,
                            };
                            send_notification(s.notif_error_title, &body);
                        }
                    }
                }
                Task::none()
            }

            Message::TrayCommandReceived(cmd) => match cmd {
                TrayCommand::OpenWindow => {
                    if let Some(id) = self.main_window {
                        window::gain_focus(id)
                    } else {
                        let (id, task) = open_main_window();
                        self.main_window = Some(id);
                        task.map(Message::WindowOpened)
                    }
                }
                TrayCommand::SyncNow => {
                    self.engine.try_sync_now(true);
                    Task::none()
                }
                TrayCommand::TogglePause => {
                    if self.snapshot.paused {
                        self.engine.try_resume();
                    } else {
                        self.engine.try_pause();
                    }
                    Task::none()
                }
                TrayCommand::ToggleAutostart => {
                    let next = !self.config.general.autostart;
                    if set_autostart(next).is_ok() {
                        self.config.general.autostart = next;
                        let _ = self.config.save_atomic(&self.paths.config_file);
                        self.sync_tray();
                    }
                    Task::none()
                }
                TrayCommand::Quit => {
                    self.engine.try_shutdown();
                    iced::exit()
                }
            },

            Message::SyncNow => {
                self.engine.try_sync_now(true);
                Task::none()
            }

            Message::TogglePause => {
                if self.snapshot.paused {
                    self.engine.try_resume();
                } else {
                    self.engine.try_pause();
                }
                Task::none()
            }

            Message::CopyIp(tag, value) => {
                self.copied_label = Some(tag);
                let clear = Task::perform(
                    async {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    },
                    |()| Message::ClearCopied,
                );
                Task::batch([clipboard::write(value), clear])
            }

            Message::ClearCopied => {
                self.copied_label = None;
                Task::none()
            }

            Message::InterfacesLoaded(list) => {
                self.interfaces = list;
                Task::none()
            }

            Message::OpenAddRecord => {
                let default_acc = self
                    .config
                    .accounts
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "default".to_string());
                self.record_form = Some(RecordForm::new_empty(default_acc));
                Task::none()
            }

            Message::EditRecord(idx) => {
                if let Some(rec) = self.config.records.get(idx) {
                    self.record_form = Some(RecordForm::from_existing(idx, rec));
                }
                Task::none()
            }

            Message::DeleteRecord(idx) => {
                if idx < self.config.records.len() {
                    let removed = self.config.records.remove(idx);
                    self.persist_and_reload();
                    self.push_info_log("CONFIG", format!("deleted record {}", removed.name));
                }
                Task::none()
            }

            Message::CancelRecordForm => {
                self.record_form = None;
                Task::none()
            }

            Message::RecordFormDomain(v) => {
                if let Some(f) = &mut self.record_form {
                    f.name = v;
                }
                Task::none()
            }
            Message::RecordFormAccount(v) => {
                if let Some(f) = &mut self.record_form {
                    f.account = v;
                }
                Task::none()
            }
            Message::RecordFormZoneId(v) => {
                if let Some(f) = &mut self.record_form {
                    f.zone_id = v;
                }
                Task::none()
            }
            Message::RecordFormTtl(v) => {
                if let Some(f) = &mut self.record_form {
                    f.ttl = v;
                }
                Task::none()
            }
            Message::RecordFormIpv4(v) => {
                if let Some(f) = &mut self.record_form {
                    f.ipv4 = v;
                }
                Task::none()
            }
            Message::RecordFormIpv6(v) => {
                if let Some(f) = &mut self.record_form {
                    f.ipv6 = v;
                }
                Task::none()
            }
            Message::RecordFormProxied(v) => {
                if let Some(f) = &mut self.record_form {
                    f.proxied = v;
                }
                Task::none()
            }
            Message::RecordFormCreateMissing(v) => {
                if let Some(f) = &mut self.record_form {
                    f.create_if_missing = v;
                }
                Task::none()
            }

            Message::SaveRecordForm => {
                let Some(form) = self.record_form.clone() else {
                    return Task::none();
                };
                let ttl = match form.ttl.trim().parse::<u32>() {
                    Ok(t) => t,
                    Err(_) => {
                        if let Some(f) = &mut self.record_form {
                            f.error = Some("TTL must be a positive integer (1 = Auto)".into());
                        }
                        return Task::none();
                    }
                };
                let new_rec = RecordConfig {
                    account: form.account.trim().to_string(),
                    name: form.name.trim().to_string(),
                    zone_id: {
                        let z = form.zone_id.trim();
                        if z.is_empty() { None } else { Some(z.to_string()) }
                    },
                    ipv4: form.ipv4,
                    ipv6: form.ipv6,
                    proxied: form.proxied,
                    ttl,
                    create_if_missing: form.create_if_missing,
                    ..RecordConfig::default()
                };

                let mut candidate = self.config.clone();
                if let Some(idx) = form.editing_index {
                    if idx < candidate.records.len() {
                        candidate.records[idx] = new_rec;
                    }
                } else {
                    candidate.records.push(new_rec);
                }

                match candidate.validate() {
                    Ok(()) => {
                        self.config = candidate;
                        self.record_form = None;
                        self.persist_and_reload();
                        self.push_info_log("CONFIG", "saved DNS record changes");
                    }
                    Err(err) => {
                        if let Some(f) = &mut self.record_form {
                            f.error = Some(err.to_string());
                        }
                    }
                }
                Task::none()
            }

            Message::SetHistoryTab(tab) => {
                self.history_tab = tab;
                Task::none()
            }

            Message::SetLogFilter(filter) => {
                self.log_filter = filter;
                Task::none()
            }

            Message::ClearLogs => {
                self.logs.clear();
                Task::none()
            }

            Message::CopyLogs => {
                let text_dump = self
                    .logs
                    .iter()
                    .filter(|e| match self.log_filter {
                        LogFilter::All => true,
                        LogFilter::Info => e.level == LogLevel::Info,
                        LogFilter::Warn => e.level == LogLevel::Warn,
                        LogFilter::Error => e.level == LogLevel::Error,
                    })
                    .map(|e| {
                        format!(
                            "{} [{}] {}",
                            e.timestamp.format("%Y-%m-%d %H:%M:%S"),
                            e.tag,
                            e.message
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.copied_label = Some("logs");
                let clear = Task::perform(
                    async {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    },
                    |()| Message::ClearCopied,
                );
                Task::batch([clipboard::write(text_dump), clear])
            }

            Message::SetLanguage(pref) => {
                self.config.general.language = pref;
                self.lang = Lang::resolve(pref);
                let _ = self.config.save_atomic(&self.paths.config_file);
                self.sync_tray();
                Task::none()
            }

            Message::SetTheme(pref) => {
                self.config.general.theme = pref;
                self.active_theme = ActiveTheme::resolve(pref);
                let _ = self.config.save_atomic(&self.paths.config_file);
                Task::none()
            }

            Message::SettingsPollInterval(v) => {
                self.settings.poll_interval = v;
                Task::none()
            }
            Message::SettingsDebounceSecs(v) => {
                self.settings.debounce_secs = v;
                Task::none()
            }
            Message::SettingsWatchNetwork(v) => {
                self.settings.watch_network = v;
                Task::none()
            }
            Message::SettingsProxyMode(v) => {
                self.settings.proxy_mode = v;
                Task::none()
            }
            Message::SettingsProxyUrl(v) => {
                self.settings.proxy_url = v;
                Task::none()
            }
            Message::SettingsCloseToTray(v) => {
                self.settings.close_to_tray = v;
                Task::none()
            }
            Message::SettingsAutostart(v) => {
                self.settings.autostart = v;
                Task::none()
            }
            Message::SettingsNotifyChange(v) => {
                self.settings.notify_on_change = v;
                Task::none()
            }
            Message::SettingsNotifyError(v) => {
                self.settings.notify_on_error = v;
                Task::none()
            }
            Message::SettingsTokenSource(v) => {
                self.settings.token_source = v;
                Task::none()
            }
            Message::SettingsTokenEnv(v) => {
                self.settings.token_env = v;
                Task::none()
            }
            Message::SettingsTokenValue(v) => {
                self.settings.token_input = v;
                Task::none()
            }

            Message::SaveTokenToKeyring => {
                if self.settings.token_input.trim().is_empty() {
                    self.token_test_result = Some((false, "Token input is empty".to_string()));
                } else {
                    match store_keyring_token("default", &self.settings.token_input) {
                        Ok(()) => {
                            self.settings.token_input.clear();
                            self.token_test_result =
                                Some((true, "Token stored securely in OS Keyring".to_string()));
                        }
                        Err(err) => {
                            self.token_test_result = Some((false, err.to_string()));
                        }
                    }
                }
                Task::none()
            }

            Message::TestCloudflareToken => {
                self.testing_token = true;
                self.token_test_result = None;
                let draft_account = AccountConfig {
                    token_source: self.settings.token_source,
                    token_env: Some(self.settings.token_env.clone()),
                    token: if self.settings.token_source == TokenSource::Inline {
                        Some(self.settings.token_input.clone())
                    } else {
                        None
                    },
                    ..AccountConfig::default()
                };
                let proxy = ipulse_core::config::ProxyConfig {
                    mode: self.settings.proxy_mode,
                    url: {
                        let u = self.settings.proxy_url.trim();
                        if u.is_empty() { None } else { Some(u.to_string()) }
                    },
                };

                Task::perform(
                    async move {
                        let token = draft_account
                            .resolve_token("default")
                            .map_err(|e| e.to_string())?;
                        let cf = CloudflareProvider::new(token, &proxy)
                            .map_err(|e| e.to_string())?;
                        let info = cf.verify_token().await.map_err(|e| e.to_string())?;
                        let zones: Vec<String> = info.zones.into_iter().map(|z| z.name).collect();
                        Ok(format!(
                            "OK (status={}) · zones: {}",
                            info.status,
                            if zones.is_empty() {
                                "none".to_string()
                            } else {
                                zones.join(", ")
                            }
                        ))
                    },
                    Message::CloudflareTokenTested,
                )
            }

            Message::CloudflareTokenTested(res) => {
                self.testing_token = false;
                self.token_test_result = Some(match res {
                    Ok(msg) => (true, msg),
                    Err(err) => (false, err),
                });
                Task::none()
            }

            Message::SettingsV4Enabled(v) => {
                self.settings.v4_enabled = v;
                Task::none()
            }
            Message::SettingsV4Mode(v) => {
                self.settings.v4_mode = v;
                Task::none()
            }
            Message::SettingsV4Fallback(v) => {
                self.settings.v4_fallback = v;
                Task::none()
            }
            Message::SettingsV4Interface(v) => {
                self.settings.v4_interface = v;
                Task::none()
            }
            Message::SettingsV6Enabled(v) => {
                self.settings.v6_enabled = v;
                Task::none()
            }
            Message::SettingsV6Mode(v) => {
                self.settings.v6_mode = v;
                Task::none()
            }
            Message::SettingsV6Fallback(v) => {
                self.settings.v6_fallback = v;
                Task::none()
            }
            Message::SettingsV6IgnoreTemp(v) => {
                self.settings.v6_ignore_temp = v;
                Task::none()
            }
            Message::SettingsV6Interface(v) => {
                self.settings.v6_interface = v;
                Task::none()
            }

            Message::RefreshInterfaces => Task::perform(
                async {
                    ipulse_core::ip::interface::list_interfaces()
                        .await
                        .unwrap_or_default()
                },
                Message::InterfacesLoaded,
            ),

            Message::SaveSettings => {
                let poll = match self.settings.poll_interval.trim().parse::<u64>() {
                    Ok(v) if v >= 10 => v,
                    _ => {
                        self.settings_feedback = Some((
                            true,
                            "check_interval_secs must be an integer >= 10".to_string(),
                        ));
                        return Task::none();
                    }
                };
                let debounce = match self.settings.debounce_secs.trim().parse::<u64>() {
                    Ok(v) => v,
                    Err(_) => {
                        self.settings_feedback =
                            Some((true, "debounce_secs must be a valid integer".to_string()));
                        return Task::none();
                    }
                };

                let mut candidate = self.config.clone();
                candidate.general.check_interval_secs = poll;
                candidate.general.debounce_secs = debounce;
                candidate.general.watch_network = self.settings.watch_network;
                candidate.general.close_to_tray = self.settings.close_to_tray;
                candidate.general.notify_on_change = self.settings.notify_on_change;
                candidate.general.notify_on_error = self.settings.notify_on_error;

                if candidate.general.autostart != self.settings.autostart {
                    if let Err(err) = set_autostart(self.settings.autostart) {
                        self.settings_feedback =
                            Some((true, format!("autostart update failed: {err}")));
                        return Task::none();
                    }
                    candidate.general.autostart = self.settings.autostart;
                }

                candidate.api_proxy.mode = self.settings.proxy_mode;
                candidate.api_proxy.url = {
                    let u = self.settings.proxy_url.trim();
                    if u.is_empty() { None } else { Some(u.to_string()) }
                };

                candidate.ip.v4.enabled = self.settings.v4_enabled;
                candidate.ip.v4.mode = self.settings.v4_mode;
                candidate.ip.v4.fallback_to_public = self.settings.v4_fallback;
                candidate.ip.v4.interface = non_empty_opt(&self.settings.v4_interface);

                candidate.ip.v6.enabled = self.settings.v6_enabled;
                candidate.ip.v6.mode = self.settings.v6_mode;
                candidate.ip.v6.fallback_to_public = self.settings.v6_fallback;
                candidate.ip.v6.ignore_temporary = self.settings.v6_ignore_temp;
                candidate.ip.v6.interface = non_empty_opt(&self.settings.v6_interface);

                let acc = candidate
                    .accounts
                    .entry("default".to_string())
                    .or_default();
                acc.token_source = self.settings.token_source;
                acc.token_env = non_empty_opt(&self.settings.token_env);
                acc.token = if self.settings.token_source == TokenSource::Inline {
                    non_empty_opt(&self.settings.token_input)
                } else {
                    None
                };

                match candidate.validate() {
                    Ok(()) => {
                        self.config = candidate;
                        self.persist_and_reload();
                        self.sync_tray();
                        self.settings_feedback =
                            Some((false, self.lang.strings().settings_saved.to_string()));
                    }
                    Err(err) => {
                        self.settings_feedback = Some((true, err.to_string()));
                    }
                }
                Task::none()
            }

            Message::OpenAddWebhook => {
                self.webhook_form = Some(WebhookForm::new_empty());
                Task::none()
            }
            Message::EditWebhook(idx) => {
                if let Some(wh) = self.config.webhooks.get(idx) {
                    self.webhook_form = Some(WebhookForm::from_existing(idx, wh));
                }
                Task::none()
            }
            Message::DeleteWebhook(idx) => {
                if idx < self.config.webhooks.len() {
                    self.config.webhooks.remove(idx);
                    self.persist_and_reload();
                }
                Task::none()
            }
            Message::CancelWebhookForm => {
                self.webhook_form = None;
                Task::none()
            }
            Message::WebhookApplyPreset(preset) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.apply_preset(preset);
                }
                Task::none()
            }
            Message::WebhookFormName(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.name = v;
                }
                Task::none()
            }
            Message::WebhookFormUrl(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.url = v;
                }
                Task::none()
            }
            Message::WebhookFormBody(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.body_template = v;
                }
                Task::none()
            }
            Message::WebhookFormEnabled(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.enabled = v;
                }
                Task::none()
            }
            Message::WebhookFormOnChange(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.on_change = v;
                }
                Task::none()
            }
            Message::WebhookFormOnError(v) => {
                if let Some(wf) = &mut self.webhook_form {
                    wf.on_error = v;
                }
                Task::none()
            }
            Message::SaveWebhookForm => {
                let Some(wf) = self.webhook_form.clone() else {
                    return Task::none();
                };
                let mut events = Vec::new();
                if wf.on_change {
                    events.push(WebhookEventKind::IpChanged);
                }
                if wf.on_error {
                    events.push(WebhookEventKind::SyncFailed);
                }
                let wh = WebhookConfig {
                    name: wf.name.trim().to_string(),
                    enabled: wf.enabled,
                    url: wf.url.trim().to_string(),
                    method: wf.method,
                    body_template: non_empty_opt(&wf.body_template),
                    events,
                    ..WebhookConfig::default()
                };
                let mut candidate = self.config.clone();
                if let Some(idx) = wf.editing_index {
                    if idx < candidate.webhooks.len() {
                        candidate.webhooks[idx] = wh;
                    }
                } else {
                    candidate.webhooks.push(wh);
                }
                match candidate.validate() {
                    Ok(()) => {
                        self.config = candidate;
                        self.webhook_form = None;
                        self.persist_and_reload();
                        self.webhook_test_result = None;
                    }
                    Err(err) => {
                        self.webhook_test_result = Some((false, err.to_string()));
                    }
                }
                Task::none()
            }

            Message::TestWebhook(idx) => {
                let Some(wh) = self.config.webhooks.get(idx).cloned() else {
                    return Task::none();
                };
                let proxy = self.config.api_proxy.clone();
                self.webhook_test_result = Some((true, format!("Sending test to '{}'...", wh.name)));
                Task::perform(
                    async move {
                        let dispatcher =
                            WebhookDispatcher::new(&proxy).map_err(|e| e.to_string())?;
                        let code = dispatcher.send_test(&wh).await.map_err(|e| e.to_string())?;
                        Ok(format!("Webhook '{}' -> HTTP {code} OK", wh.name))
                    },
                    Message::WebhookTested,
                )
            }

            Message::WebhookTested(res) => {
                self.webhook_test_result = Some(match res {
                    Ok(msg) => (true, msg),
                    Err(err) => (false, err),
                });
                Task::none()
            }
        }
    }

    pub fn persist_and_reload(&mut self) {
        if let Err(err) = self.config.save_atomic(&self.paths.config_file) {
            self.push_log(LogEntry {
                timestamp: chrono::Utc::now(),
                level: LogLevel::Error,
                tag: "CONFIG".to_string(),
                message: format!("failed to save config: {err}"),
            });
            return;
        }
        let engine = self.engine.clone();
        let cfg = self.config.clone();
        tokio::spawn(async move {
            engine.reload_config(cfg).await;
        });
    }

    fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let p = self.active_theme.palette();
        let body = match self.page {
            Page::Dashboard => ui::dashboard::view(self, p),
            Page::Records => ui::records::view(self, p),
            Page::History => ui::history::view(self, p),
            Page::Settings => ui::settings::view(self, p),
        };

        row![ui::sidebar::view(self, p), body].into()
    }

    pub fn sync_tray(&self) {
        self.tray
            .update(build_tray_snapshot(&self.snapshot, &self.config, self.lang));
    }

    pub fn push_log(&mut self, entry: LogEntry) {
        self.logs.push_front(entry);
        while self.logs.len() > MAX_IN_MEMORY_LOGS {
            self.logs.pop_back();
        }
    }

    #[allow(dead_code)]
    pub fn push_info_log(&mut self, tag: &str, msg: impl Into<String>) {
        self.push_log(LogEntry {
            timestamp: chrono::Utc::now(),
            level: LogLevel::Info,
            tag: tag.to_string(),
            message: msg.into(),
        });
    }
}

fn non_empty_opt(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn open_main_window() -> (window::Id, Task<window::Id>) {
    let icon = window::icon::from_rgba(
        crate::tray::icons::render_rgba(crate::tray::icons::TrayIconTone::Ok),
        crate::tray::icons::ICON_SIZE as u32,
        crate::tray::icons::ICON_SIZE as u32,
    )
    .ok();

    window::open(window::Settings {
        size: Size::new(1000.0, 640.0),
        min_size: Some(Size::new(860.0, 540.0)),
        icon,
        exit_on_close_request: false,
        ..window::Settings::default()
    })
}

fn build_tray_snapshot(snap: &EngineSnapshot, cfg: &Config, lang: Lang) -> TraySnapshot {
    TraySnapshot {
        health: snap.health,
        paused: snap.paused,
        autostart: cfg.general.autostart,
        ipv4: snap.ipv4.as_ref().map(|ip| ip.addr.to_string()),
        ipv6: snap.ipv6.as_ref().map(|ip| ip.addr.to_string()),
        lang,
    }
}
