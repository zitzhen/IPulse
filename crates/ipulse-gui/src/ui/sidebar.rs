use iced::widget::{Column, button, column, container, horizontal_rule, row, vertical_space};
use iced::{Alignment, Element, Length};
use ipulse_core::engine::EngineHealth;

use crate::app::{App, Message, Page};
use crate::theme::{self, Palette, txt as text};

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();
    let snap = &app.snapshot;

    let (led_color, status_short) = match snap.health {
        EngineHealth::Synced | EngineHealth::Idle => (p.ok, "[LIVE]"),
        EngineHealth::Syncing => (p.warn, "[SYNC]"),
        EngineHealth::Paused => (p.muted, "[HOLD]"),
        EngineHealth::Error => (p.error, "[ERR!]"),
    };

    let header: Element<'a, Message> = if p.is_terminal {
        row![
            text("IPULSE")
                .size(14)
                .font(p.mono_font())
                .color(p.ink),
            iced::widget::horizontal_space(),
            text(status_short)
                .size(11)
                .font(p.mono_font())
                .color(led_color),
        ]
        .align_y(Alignment::Center)
        .padding([0, 12])
        .into()
    } else {
        row![
            container(text(""))
                .width(8)
                .height(8)
                .style(theme::dot_style(led_color)),
            text("IPulse").size(15).color(p.ink),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([0, 8])
        .into()
    };

    let nav_items: &[(Page, &str)] = &[
        (Page::Dashboard, s.nav_dashboard),
        (Page::Records, s.nav_records),
        (Page::History, s.nav_history),
        (Page::Settings, s.nav_settings),
    ];

    let mut nav_col = Column::new().spacing(if p.is_terminal { 2 } else { 4 });
    for &(page, label) in nav_items {
        let active = app.page == page;
        let display_label = if p.is_terminal && active {
            format!("> {label}")
        } else {
            label.to_string()
        };
        let btn = button(
            text(display_label)
                .size(13)
                .font(p.body_font()),
        )
        .width(Length::Fill)
        .padding([8, 12])
        .style(theme::nav_button(p, active))
        .on_press(Message::Navigate(page));
        nav_col = nav_col.push(btn);
    }

    let watcher_line = if snap.watcher_active {
        s.watcher_active
    } else {
        s.watcher_inactive
    };
    let enabled_webhooks = app.config.webhooks.iter().filter(|w| w.enabled).count();
    let meta_line = if p.is_terminal {
        format!(
            "POLL:{}s · WH:{enabled_webhooks}",
            app.config.general.check_interval_secs
        )
    } else {
        format!(
            "Webhook: {enabled_webhooks} · {}s",
            app.config.general.check_interval_secs
        )
    };

    let footer = column![
        horizontal_rule(1),
        text(watcher_line)
            .size(11)
            .font(p.mono_font())
            .color(if snap.watcher_active { p.ok } else { p.muted }),
        text(meta_line)
            .size(11)
            .font(p.mono_font())
            .color(p.muted),
    ]
    .spacing(6)
    .padding([10, 8]);

    let content = column![
        header,
        horizontal_rule(1),
        nav_col,
        vertical_space(),
        footer,
    ]
    .spacing(12)
    .padding([16, 10])
    .height(Length::Fill);

    container(content)
        .width(216)
        .height(Length::Fill)
        .style(theme::sidebar_style(p))
        .into()
}
