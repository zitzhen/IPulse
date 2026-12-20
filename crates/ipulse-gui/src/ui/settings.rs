use iced::widget::{
    Column, button, checkbox, column, container, horizontal_rule, horizontal_space, pick_list, row,
    scrollable, text_input,
};
use iced::{Alignment, Element, Length};
use ipulse_core::config::{
    IpDetectionMode, LanguagePreference, ProxyMode, ThemePreference, TokenSource, WebhookConfig,
    WebhookEventKind, WebhookMethod,
};
use ipulse_core::webhook::WebhookPreset;

use crate::app::{App, Message};
use crate::theme::{self, Palette, txt as text};

#[derive(Debug, Clone)]
pub struct SettingsDraft {
    pub token_source: TokenSource,
    pub token_env: String,
    pub token_input: String,
    pub v4_enabled: bool,
    pub v4_mode: IpDetectionMode,
    pub v4_fallback: bool,
    pub v4_interface: String,
    pub v6_enabled: bool,
    pub v6_mode: IpDetectionMode,
    pub v6_fallback: bool,
    pub v6_ignore_temp: bool,
    pub v6_interface: String,
    pub poll_interval: String,
    pub debounce_secs: String,
    pub watch_network: bool,
    pub proxy_mode: ProxyMode,
    pub proxy_url: String,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub notify_on_change: bool,
    pub notify_on_error: bool,
}

impl SettingsDraft {
    pub fn from_config(cfg: &ipulse_core::config::Config) -> Self {
        let acc = cfg.accounts.get("default").cloned().unwrap_or_default();
        Self {
            token_source: acc.token_source,
            token_env: acc.token_env.unwrap_or_else(|| "CF_API_TOKEN".to_string()),
            token_input: acc.token.unwrap_or_default(),
            v4_enabled: cfg.ip.v4.enabled,
            v4_mode: cfg.ip.v4.mode,
            v4_fallback: cfg.ip.v4.fallback_to_public,
            v4_interface: cfg.ip.v4.interface.clone().unwrap_or_default(),
            v6_enabled: cfg.ip.v6.enabled,
            v6_mode: cfg.ip.v6.mode,
            v6_fallback: cfg.ip.v6.fallback_to_public,
            v6_ignore_temp: cfg.ip.v6.ignore_temporary,
            v6_interface: cfg.ip.v6.interface.clone().unwrap_or_default(),
            poll_interval: cfg.general.check_interval_secs.to_string(),
            debounce_secs: cfg.general.debounce_secs.to_string(),
            watch_network: cfg.general.watch_network,
            proxy_mode: cfg.api_proxy.mode,
            proxy_url: cfg.api_proxy.url.clone().unwrap_or_default(),
            close_to_tray: cfg.general.close_to_tray,
            autostart: cfg.general.autostart,
            notify_on_change: cfg.general.notify_on_change,
            notify_on_error: cfg.general.notify_on_error,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WebhookForm {
    pub editing_index: Option<usize>,
    pub name: String,
    pub enabled: bool,
    pub url: String,
    pub method: WebhookMethod,
    pub body_template: String,
    pub on_change: bool,
    pub on_error: bool,
}

impl WebhookForm {
    pub fn new_empty() -> Self {
        Self {
            editing_index: None,
            name: "webhook".to_string(),
            enabled: true,
            url: String::new(),
            method: WebhookMethod::Post,
            body_template: String::new(),
            on_change: true,
            on_error: true,
        }
    }

    pub fn from_existing(idx: usize, wh: &WebhookConfig) -> Self {
        Self {
            editing_index: Some(idx),
            name: wh.name.clone(),
            enabled: wh.enabled,
            url: wh.url.clone(),
            method: wh.method,
            body_template: wh.body_template.clone().unwrap_or_default(),
            on_change: wh.events.contains(&WebhookEventKind::IpChanged),
            on_error: wh.events.contains(&WebhookEventKind::SyncFailed),
        }
    }

    pub fn apply_preset(&mut self, preset: WebhookPreset) {
        let (method, url, body) = preset.template();
        self.name = preset.label().to_ascii_lowercase().replace([' ', '/', '(', ')'], "-");
        self.method = method;
        self.url = url.to_string();
        self.body_template = body.unwrap_or("").to_string();
    }
}

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();
    let d = &app.settings;

    let header = row![
        text(s.settings_title)
            .size(if p.is_terminal { 14 } else { 18 })
            .font(p.body_font())
            .color(p.ink),
        horizontal_space(),
        button(text(s.save_settings).size(12).font(p.body_font()))
            .padding([7, 14])
            .style(theme::primary_button(p))
            .on_press(Message::SaveSettings),
    ]
    .align_y(Alignment::Center);

    let mut page_col = column![header].spacing(16);

    if let Some((is_err, feedback)) = &app.settings_feedback {
        page_col = page_col.push(
            container(
                text(feedback)
                    .size(12)
                    .font(p.mono_font())
                    .color(if *is_err { p.error } else { p.ok }),
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(theme::card_style(p)),
        );
    }

    // =========================================================================
    // 1. General & Appearance (live theme & language switch)
    // =========================================================================
    let lang_row = row![
        text(s.language_label).size(12).font(p.body_font()).color(p.muted).width(140),
        button(text(s.theme_auto).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.language == LanguagePreference::Auto))
            .on_press(Message::SetLanguage(LanguagePreference::Auto)),
        button(text("中文").size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.language == LanguagePreference::ZhCn))
            .on_press(Message::SetLanguage(LanguagePreference::ZhCn)),
        button(text("English").size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.language == LanguagePreference::En))
            .on_press(Message::SetLanguage(LanguagePreference::En)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let theme_row = row![
        text(s.theme_label).size(12).font(p.body_font()).color(p.muted).width(140),
        button(text(s.theme_auto).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.theme == ThemePreference::Auto))
            .on_press(Message::SetTheme(ThemePreference::Auto)),
        button(text(s.theme_light).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.theme == ThemePreference::Light))
            .on_press(Message::SetTheme(ThemePreference::Light)),
        button(text(s.theme_dark).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, app.config.general.theme == ThemePreference::Dark))
            .on_press(Message::SetTheme(ThemePreference::Dark)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let timing_row = row![
        column![
            text(s.poll_interval).size(11).font(p.body_font()).color(p.muted),
            text_input("300", &d.poll_interval)
                .font(p.mono_font())
                .size(12)
                .padding([7, 10])
                .style(theme::input_style(p))
                .on_input(Message::SettingsPollInterval),
        ]
        .spacing(4)
        .width(Length::Fill),
        column![
            text(s.debounce_secs).size(11).font(p.body_font()).color(p.muted),
            text_input("3", &d.debounce_secs)
                .font(p.mono_font())
                .size(12)
                .padding([7, 10])
                .style(theme::input_style(p))
                .on_input(Message::SettingsDebounceSecs),
        ]
        .spacing(4)
        .width(Length::Fill),
    ]
    .spacing(12);

    let proxy_btns = row![
        text(s.api_proxy).size(12).font(p.body_font()).color(p.muted),
        horizontal_space(),
        button(text(s.proxy_direct).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.proxy_mode == ProxyMode::Direct))
            .on_press(Message::SettingsProxyMode(ProxyMode::Direct)),
        button(text(s.proxy_system).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.proxy_mode == ProxyMode::System))
            .on_press(Message::SettingsProxyMode(ProxyMode::System)),
        button(text(s.proxy_custom).size(11).font(p.body_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.proxy_mode == ProxyMode::Custom))
            .on_press(Message::SettingsProxyMode(ProxyMode::Custom)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut general_col = column![
        text(s.sec_general).size(14).font(p.body_font()).color(p.ink),
        horizontal_rule(1),
        lang_row,
        theme_row,
        timing_row,
        proxy_btns,
    ]
    .spacing(12);

    if d.proxy_mode == ProxyMode::Custom {
        general_col = general_col.push(
            text_input("http://127.0.0.1:7890", &d.proxy_url)
                .font(p.mono_font())
                .size(12)
                .padding([7, 10])
                .style(theme::input_style(p))
                .on_input(Message::SettingsProxyUrl),
        );
    }

    general_col = general_col.push(
        row![
            checkbox(s.watch_network, d.watch_network)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::SettingsWatchNetwork),
            checkbox(s.close_to_tray, d.close_to_tray)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::SettingsCloseToTray),
        ]
        .spacing(20),
    );
    general_col = general_col.push(
        row![
            checkbox(s.autostart, d.autostart)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::SettingsAutostart),
            checkbox(s.notify_change, d.notify_on_change)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::SettingsNotifyChange),
            checkbox(s.notify_error, d.notify_on_error)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::SettingsNotifyError),
        ]
        .spacing(16),
    );

    page_col = page_col.push(
        container(general_col)
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_style(p)),
    );

    // =========================================================================
    // 2. Cloudflare Account & Credentials
    // =========================================================================
    let source_row = row![
        text(s.token_source).size(12).font(p.body_font()).color(p.muted).width(140),
        button(text("Keyring").size(11).font(p.mono_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.token_source == TokenSource::Keyring))
            .on_press(Message::SettingsTokenSource(TokenSource::Keyring)),
        button(text("Env").size(11).font(p.mono_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.token_source == TokenSource::Env))
            .on_press(Message::SettingsTokenSource(TokenSource::Env)),
        button(text("Inline").size(11).font(p.mono_font()))
            .padding([5, 10])
            .style(theme::toggle_button(p, d.token_source == TokenSource::Inline))
            .on_press(Message::SettingsTokenSource(TokenSource::Inline)),
        horizontal_space(),
        button(
            text(if app.testing_token {
                s.testing
            } else {
                s.test_connection
            })
            .size(11)
            .font(p.body_font()),
        )
        .padding([6, 12])
        .style(theme::secondary_button(p))
        .on_press(Message::TestCloudflareToken),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut acc_col = column![
        text(s.sec_accounts).size(14).font(p.body_font()).color(p.ink),
        horizontal_rule(1),
        source_row,
    ]
    .spacing(10);

    match d.token_source {
        TokenSource::Env => {
            acc_col = acc_col.push(
                column![
                    text(s.token_env_var).size(11).font(p.body_font()).color(p.muted),
                    text_input("CF_API_TOKEN", &d.token_env)
                        .font(p.mono_font())
                        .size(12)
                        .padding([7, 10])
                        .style(theme::input_style(p))
                        .on_input(Message::SettingsTokenEnv),
                ]
                .spacing(4),
            );
        }
        TokenSource::Keyring => {
            acc_col = acc_col.push(
                column![
                    text(s.token_keyring_hint).size(11).font(p.body_font()).color(p.muted),
                    row![
                        text_input("Cloudflare Scoped API Token", &d.token_input)
                            .secure(true)
                            .font(p.mono_font())
                            .size(12)
                            .padding([7, 10])
                            .style(theme::input_style(p))
                            .on_input(Message::SettingsTokenValue),
                        button(text(s.save_to_keyring).size(11).font(p.body_font()))
                            .padding([7, 12])
                            .style(theme::primary_button(p))
                            .on_press(Message::SaveTokenToKeyring),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            );
        }
        TokenSource::Inline => {
            acc_col = acc_col.push(
                column![
                    text(s.token_value).size(11).font(p.body_font()).color(p.muted),
                    text_input("Cloudflare Scoped API Token", &d.token_input)
                        .secure(true)
                        .font(p.mono_font())
                        .size(12)
                        .padding([7, 10])
                        .style(theme::input_style(p))
                        .on_input(Message::SettingsTokenValue),
                ]
                .spacing(4),
            );
        }
    }

    if let Some((ok, msg)) = &app.token_test_result {
        acc_col = acc_col.push(
            text(msg)
                .size(11)
                .font(p.mono_font())
                .color(if *ok { p.ok } else { p.error }),
        );
    }

    page_col = page_col.push(
        container(acc_col)
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_style(p)),
    );

    // =========================================================================
    // 3. IPv4 / IPv6 Detection Strategy
    // =========================================================================
    let mut iface_options = vec![s.auto_interface.to_string()];
    for nic in &app.interfaces {
        if !nic.is_loopback {
            iface_options.push(nic.name.clone());
        }
    }

    let selected_v4_iface = if d.v4_interface.is_empty() {
        Some(s.auto_interface.to_string())
    } else {
        Some(d.v4_interface.clone())
    };
    let selected_v6_iface = if d.v6_interface.is_empty() {
        Some(s.auto_interface.to_string())
    } else {
        Some(d.v6_interface.clone())
    };

    let auto_label = s.auto_interface.to_string();
    let auto_label2 = auto_label.clone();

    let ip_col = column![
        row![
            text(s.sec_ip_probe).size(14).font(p.body_font()).color(p.ink),
            horizontal_space(),
            button(text(s.refresh_interfaces).size(11).font(p.body_font()))
                .padding([5, 10])
                .style(theme::secondary_button(p))
                .on_press(Message::RefreshInterfaces),
        ]
        .align_y(Alignment::Center),
        horizontal_rule(1),
        // IPv4 row
        row![
            checkbox("IPv4", d.v4_enabled)
                .text_size(12)
                .font(p.mono_font())
                .on_toggle(Message::SettingsV4Enabled),
            button(text(s.ip_mode_interface).size(11).font(p.body_font()))
                .padding([4, 10])
                .style(theme::toggle_button(p, d.v4_mode == IpDetectionMode::Interface))
                .on_press(Message::SettingsV4Mode(IpDetectionMode::Interface)),
            button(text(s.ip_mode_public).size(11).font(p.body_font()))
                .padding([4, 10])
                .style(theme::toggle_button(p, d.v4_mode == IpDetectionMode::Public))
                .on_press(Message::SettingsV4Mode(IpDetectionMode::Public)),
            horizontal_space(),
            text(s.select_interface).size(11).font(p.body_font()).color(p.muted),
            pick_list(iface_options.clone(), selected_v4_iface, move |choice| {
                let val = if choice == auto_label {
                    String::new()
                } else {
                    choice
                };
                Message::SettingsV4Interface(val)
            })
            .text_size(11)
            .width(170),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        checkbox(s.fallback_to_public, d.v4_fallback)
            .text_size(11)
            .font(p.body_font())
            .on_toggle(Message::SettingsV4Fallback),
        horizontal_rule(1),
        // IPv6 row
        row![
            checkbox("IPv6", d.v6_enabled)
                .text_size(12)
                .font(p.mono_font())
                .on_toggle(Message::SettingsV6Enabled),
            button(text(s.ip_mode_interface).size(11).font(p.body_font()))
                .padding([4, 10])
                .style(theme::toggle_button(p, d.v6_mode == IpDetectionMode::Interface))
                .on_press(Message::SettingsV6Mode(IpDetectionMode::Interface)),
            button(text(s.ip_mode_public).size(11).font(p.body_font()))
                .padding([4, 10])
                .style(theme::toggle_button(p, d.v6_mode == IpDetectionMode::Public))
                .on_press(Message::SettingsV6Mode(IpDetectionMode::Public)),
            horizontal_space(),
            text(s.select_interface).size(11).font(p.body_font()).color(p.muted),
            pick_list(iface_options, selected_v6_iface, move |choice| {
                let val = if choice == auto_label2 {
                    String::new()
                } else {
                    choice
                };
                Message::SettingsV6Interface(val)
            })
            .text_size(11)
            .width(170),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            checkbox(s.fallback_to_public, d.v6_fallback)
                .text_size(11)
                .font(p.body_font())
                .on_toggle(Message::SettingsV6Fallback),
            checkbox(s.ignore_temp_v6, d.v6_ignore_temp)
                .text_size(11)
                .font(p.body_font())
                .on_toggle(Message::SettingsV6IgnoreTemp),
        ]
        .spacing(20),
    ]
    .spacing(10);

    page_col = page_col.push(
        container(ip_col)
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_style(p)),
    );

    // =========================================================================
    // 4. Webhooks Section
    // =========================================================================
    let mut wh_col = column![
        row![
            text(s.sec_webhooks).size(14).font(p.body_font()).color(p.ink),
            horizontal_space(),
            button(text(s.add_webhook).size(11).font(p.body_font()))
                .padding([5, 10])
                .style(theme::primary_button(p))
                .on_press(Message::OpenAddWebhook),
        ]
        .align_y(Alignment::Center),
        horizontal_rule(1),
    ]
    .spacing(10);

    if let Some((ok, msg)) = &app.webhook_test_result {
        wh_col = wh_col.push(
            text(msg)
                .size(11)
                .font(p.mono_font())
                .color(if *ok { p.ok } else { p.error }),
        );
    }

    if let Some(wf) = &app.webhook_form {
        let mut preset_row = row![text(s.webhook_preset).size(11).font(p.body_font()).color(p.muted)]
            .spacing(6)
            .align_y(Alignment::Center);
        for &preset in WebhookPreset::ALL {
            preset_row = preset_row.push(
                button(text(preset.label()).size(10).font(p.mono_font()))
                    .padding([4, 7])
                    .style(theme::secondary_button(p))
                    .on_press(Message::WebhookApplyPreset(preset)),
            );
        }

        let form_box = column![
            preset_row,
            row![
                column![
                    text(s.webhook_name).size(11).font(p.body_font()).color(p.muted),
                    text_input("feishu-bot", &wf.name)
                        .font(p.mono_font())
                        .size(12)
                        .padding([6, 8])
                        .style(theme::input_style(p))
                        .on_input(Message::WebhookFormName),
                ]
                .spacing(4)
                .width(Length::FillPortion(1)),
                column![
                    text(s.webhook_url).size(11).font(p.body_font()).color(p.muted),
                    text_input("https://...", &wf.url)
                        .font(p.mono_font())
                        .size(12)
                        .padding([6, 8])
                        .style(theme::input_style(p))
                        .on_input(Message::WebhookFormUrl),
                ]
                .spacing(4)
                .width(Length::FillPortion(3)),
            ]
            .spacing(10),
            column![
                text(s.webhook_body).size(11).font(p.body_font()).color(p.muted),
                text_input(
                    r#"{"text":"[IPulse] {{domain}} {{old_ip}} -> {{new_ip}}"}"#,
                    &wf.body_template
                )
                .font(p.mono_font())
                .size(11)
                .padding([6, 8])
                .style(theme::input_style(p))
                .on_input(Message::WebhookFormBody),
            ]
            .spacing(4),
            row![
                checkbox(s.webhook_enabled, wf.enabled)
                    .text_size(11)
                    .font(p.body_font())
                    .on_toggle(Message::WebhookFormEnabled),
                checkbox(s.webhook_on_change, wf.on_change)
                    .text_size(11)
                    .font(p.body_font())
                    .on_toggle(Message::WebhookFormOnChange),
                checkbox(s.webhook_on_error, wf.on_error)
                    .text_size(11)
                    .font(p.body_font())
                    .on_toggle(Message::WebhookFormOnError),
                horizontal_space(),
                button(text(s.cancel).size(11).font(p.body_font()))
                    .padding([5, 10])
                    .style(theme::secondary_button(p))
                    .on_press(Message::CancelWebhookForm),
                button(text(s.save_record).size(11).font(p.body_font()))
                    .padding([5, 10])
                    .style(theme::primary_button(p))
                    .on_press(Message::SaveWebhookForm),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(10);

        wh_col = wh_col.push(
            container(form_box)
                .padding(12)
                .width(Length::Fill)
                .style(theme::log_box_style(p)),
        );
    }

    if app.config.webhooks.is_empty() {
        wh_col = wh_col.push(
            text("No webhooks configured.")
                .size(12)
                .font(p.mono_font())
                .color(p.muted),
        );
    } else {
        let mut list = Column::new().spacing(8);
        for (idx, wh) in app.config.webhooks.iter().enumerate() {
            list = list.push(
                row![
                    text(&wh.name)
                        .size(12)
                        .font(p.mono_font())
                        .color(if wh.enabled { p.ink } else { p.muted })
                        .width(Length::FillPortion(2)),
                    text(&wh.url)
                        .size(11)
                        .font(p.mono_font())
                        .color(p.muted)
                        .width(Length::FillPortion(4)),
                    button(text(s.webhook_test).size(11).font(p.body_font()))
                        .padding([4, 8])
                        .style(theme::secondary_button(p))
                        .on_press(Message::TestWebhook(idx)),
                    button(text(s.edit).size(11).font(p.body_font()))
                        .padding([4, 8])
                        .style(theme::secondary_button(p))
                        .on_press(Message::EditWebhook(idx)),
                    button(text(s.delete).size(11).font(p.body_font()))
                        .padding([4, 8])
                        .style(theme::danger_button(p))
                        .on_press(Message::DeleteWebhook(idx)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        wh_col = wh_col.push(list);
    }

    page_col = page_col.push(
        container(wh_col)
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_style(p)),
    );

    scrollable(container(page_col).padding(22).width(Length::Fill))
        .height(Length::Fill)
        .into()
}
