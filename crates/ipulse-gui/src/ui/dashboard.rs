use iced::widget::{
    Column, button, column, container, horizontal_rule, horizontal_space, row, scrollable,
};
use iced::{Alignment, Element, Length};
use ipulse_core::engine::{LogLevel, RecordSyncState};
use ipulse_core::ip::{DetectedIp, IpSourceKind};

use crate::app::{App, Message};
use crate::i18n::Strings;
use crate::theme::{self, Palette, txt as text};

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();
    let snap = &app.snapshot;

    let synced_count = snap
        .records
        .iter()
        .filter(|r| matches!(r.state, RecordSyncState::Synced | RecordSyncState::Updated))
        .count();
    let total_count = snap.records.len();

    let title_elem: Element<'a, Message> = if p.is_terminal {
        text(format!(
            "STATUS // {synced_count}/{total_count} {}",
            s.records_section
        ))
        .size(13)
        .font(p.mono_font())
        .color(p.ink)
        .into()
    } else {
        text(s.dash_title)
            .size(18)
            .font(p.body_font())
            .color(p.ink)
            .into()
    };

    let pause_btn = button(
        text(if snap.paused { s.btn_resume } else { s.btn_pause })
            .size(12)
            .font(p.body_font()),
    )
    .padding([7, 14])
    .style(theme::secondary_button(p))
    .on_press(Message::TogglePause);

    let sync_btn = button(
        text(s.btn_sync_now)
            .size(12)
            .font(p.body_font()),
    )
    .padding([7, 14])
    .style(theme::primary_button(p))
    .on_press(Message::SyncNow);

    let top_bar = row![title_elem, horizontal_space(), pause_btn, sync_btn]
        .spacing(8)
        .align_y(Alignment::Center);

    let v4_card = ip_meter_card(
        "IPv4 · A",
        false,
        app.config.ip.v4.enabled,
        snap.ipv4.as_ref(),
        snap.ipv4_error.as_deref(),
        app.copied_label == Some("v4"),
        "v4",
        s,
        p,
    );

    let v6_card = ip_meter_card(
        "IPv6 · AAAA",
        true,
        app.config.ip.v6.enabled,
        snap.ipv6.as_ref(),
        snap.ipv6_error.as_deref(),
        app.copied_label == Some("v6"),
        "v6",
        s,
        p,
    );

    let ip_row = row![v4_card, v6_card].spacing(12);

    // Cloudflare records table
    let table_head = container(
        row![
            text(s.col_domain).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(4)),
            text(s.col_type).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(1)),
            text(s.col_ip).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(4)),
            text(s.col_proxy).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
            text(s.col_status).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .width(Length::Fill)
    .style(theme::table_header_style(p));

    let mut rows_col = Column::new().push(table_head);

    if snap.records.is_empty() {
        rows_col = rows_col.push(
            container(
                text(s.no_records_hint)
                    .size(13)
                    .font(p.body_font())
                    .color(p.muted),
            )
            .padding(18),
        );
    } else {
        for rec in &snap.records {
            let ip_text = rec
                .current_ip
                .map(|ip| ip.to_string())
                .unwrap_or_else(|| "-".to_string());

            let (proxy_label, proxy_color) = if rec.proxied {
                (s.proxied, p.warn)
            } else {
                (s.dns_only, p.muted)
            };

            let (state_text, state_color) = match &rec.state {
                RecordSyncState::Synced => (s.state_synced.to_string(), p.ok),
                RecordSyncState::Updated => (s.state_updated.to_string(), p.ok),
                RecordSyncState::Pending => (s.state_pending.to_string(), p.muted),
                RecordSyncState::Skipped(_) => (s.state_skipped.to_string(), p.muted),
                RecordSyncState::Error(_) => (s.state_failed.to_string(), p.error),
            };

            let type_badge = container(
                text(rec.record_type.as_str())
                    .size(11)
                    .font(p.mono_font())
                    .color(p.ink),
            )
            .padding([2, 6])
            .style(theme::pill_style(p));

            let status_cell = row![
                container(text(""))
                    .width(6)
                    .height(6)
                    .style(theme::dot_style(state_color)),
                text(state_text).size(12).font(p.body_font()).color(state_color),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::FillPortion(2));

            let r = row![
                text(&rec.name)
                    .size(12)
                    .font(p.mono_font())
                    .color(p.ink)
                    .width(Length::FillPortion(4)),
                container(type_badge).width(Length::FillPortion(1)),
                text(ip_text)
                    .size(12)
                    .font(p.mono_font())
                    .color(p.ink)
                    .width(Length::FillPortion(4)),
                text(proxy_label)
                    .size(12)
                    .font(p.body_font())
                    .color(proxy_color)
                    .width(Length::FillPortion(2)),
                status_cell,
            ]
            .spacing(8)
            .padding([10, 14])
            .align_y(Alignment::Center);

            rows_col = rows_col.push(horizontal_rule(1)).push(r);
        }
    }

    let records_card = container(rows_col)
        .width(Length::Fill)
        .style(theme::card_style(p));

    let mut page_col = column![top_bar, ip_row, records_card].spacing(16);

    // Live event log strip — always prominent in Dark (Brutalist Terminal) mode,
    // and shown compactly in Light mode whenever events exist.
    if p.is_terminal || !app.logs.is_empty() {
        let mut log_col = Column::new().spacing(4);
        let visible_logs: Vec<_> = app.logs.iter().take(4).collect();
        if visible_logs.is_empty() {
            log_col = log_col.push(
                text(format!("{} // {}", s.live_log_title, s.no_logs))
                    .size(11)
                    .font(p.mono_font())
                    .color(p.muted),
            );
        } else {
            for entry in visible_logs {
                let ts = entry.timestamp.format("%H:%M:%S").to_string();
                let tag_color = match entry.level {
                    LogLevel::Info => p.ok,
                    LogLevel::Warn => p.warn,
                    LogLevel::Error => p.error,
                };
                let line = row![
                    text(ts).size(11).font(p.mono_font()).color(p.muted),
                    text(format!("[{}]", entry.tag))
                        .size(11)
                        .font(p.mono_font())
                        .color(tag_color),
                    text(&entry.message)
                        .size(11)
                        .font(p.mono_font())
                        .color(p.ink),
                ]
                .spacing(8);
                log_col = log_col.push(line);
            }
        }

        let log_strip = container(log_col)
            .padding([10, 14])
            .width(Length::Fill)
            .style(theme::log_box_style(p));
        page_col = page_col.push(log_strip);
    }

    scrollable(container(page_col).padding(22).width(Length::Fill))
        .height(Length::Fill)
        .into()
}

#[allow(clippy::too_many_arguments)]
fn ip_meter_card<'a>(
    label: &'a str,
    is_v6: bool,
    enabled: bool,
    detected: Option<&'a DetectedIp>,
    err: Option<&'a str>,
    is_copied: bool,
    copy_key: &'static str,
    s: Strings,
    p: Palette,
) -> Element<'a, Message> {
    let (source_tag, detail_line, ip_display, copy_value) = if !enabled {
        (
            s.ip_disabled.to_string(),
            String::new(),
            "-".to_string(),
            None,
        )
    } else if let Some(ip) = detected {
        let (src, detail) = match &ip.source {
            IpSourceKind::Interface { name, flags } => (
                format!("{} · {name}", s.src_nic),
                format!("flags={}", flags.join(",")),
            ),
            IpSourceKind::Public {
                endpoint,
                fallback_from_interface,
            } => {
                let tag = if *fallback_from_interface {
                    s.src_fallback.to_string()
                } else {
                    s.src_public.to_string()
                };
                let rtt = ip
                    .rtt_ms
                    .map(|ms| format!(" · rtt={ms}ms"))
                    .unwrap_or_default();
                let short_ep = endpoint
                    .trim_start_matches("https://")
                    .trim_start_matches("http://");
                (tag, format!("src={short_ep}{rtt}"))
            }
        };
        (src, detail, ip.addr.to_string(), Some(ip.addr.to_string()))
    } else if let Some(err_msg) = err {
        (
            s.state_failed.to_string(),
            err_msg.chars().take(60).collect(),
            "-".to_string(),
            None,
        )
    } else {
        (
            s.state_pending.to_string(),
            s.ip_unavailable.to_string(),
            "-".to_string(),
            None,
        )
    };

    let mut top = row![
        text(label).size(11).font(p.mono_font()).color(p.muted),
        horizontal_space(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if let Some(val) = copy_value {
        let btn_label = if is_copied { s.copied } else { s.btn_copy };
        top = top.push(
            button(text(btn_label).size(11).font(p.mono_font()))
                .padding([3, 8])
                .style(theme::secondary_button(p))
                .on_press(Message::CopyIp(copy_key, val)),
        );
    }

    let ip_size = if is_v6 { 15 } else { 18 };
    let ip_line = text(ip_display)
        .size(ip_size)
        .font(p.mono_font())
        .color(p.ink);

    let detail_color = if err.is_some() && detected.is_none() {
        p.error
    } else if p.is_terminal {
        p.info
    } else {
        p.muted
    };

    let content = column![
        top,
        ip_line,
        text(source_tag)
            .size(11)
            .font(p.mono_font())
            .color(p.muted),
        text(detail_line)
            .size(11)
            .font(p.mono_font())
            .color(detail_color),
    ]
    .spacing(6);

    container(content)
        .padding([14, 16])
        .width(Length::Fill)
        .style(theme::card_style(p))
        .into()
}
