use iced::widget::{
    Column, button, column, container, horizontal_rule, horizontal_space, row, scrollable,
};
use iced::{Alignment, Element, Length};
use ipulse_core::engine::LogLevel;
use ipulse_core::history::HistoryAction;

use crate::app::{App, HistoryTab, LogFilter, Message};
use crate::theme::{self, Palette, txt as text};

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();

    let tab_timeline = button(text(s.tab_timeline).size(12).font(p.body_font()))
        .padding([6, 12])
        .style(theme::toggle_button(p, app.history_tab == HistoryTab::Timeline))
        .on_press(Message::SetHistoryTab(HistoryTab::Timeline));

    let tab_logs = button(text(s.tab_logs).size(12).font(p.body_font()))
        .padding([6, 12])
        .style(theme::toggle_button(p, app.history_tab == HistoryTab::Logs))
        .on_press(Message::SetHistoryTab(HistoryTab::Logs));

    let header = row![
        text(s.history_title)
            .size(if p.is_terminal { 14 } else { 18 })
            .font(p.body_font())
            .color(p.ink),
        horizontal_space(),
        tab_timeline,
        tab_logs,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let body: Element<'a, Message> = match app.history_tab {
        HistoryTab::Timeline => view_timeline(app, p),
        HistoryTab::Logs => view_logs(app, p),
    };

    let page_col = column![header, body].spacing(16);

    scrollable(container(page_col).padding(22).width(Length::Fill))
        .height(Length::Fill)
        .into()
}

fn view_timeline<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();

    let table_head = container(
        row![
            text(s.col_time).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
            text(s.col_domain).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(3)),
            text(s.col_type).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(1)),
            text(s.col_change).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(5)),
            text(s.col_status).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
        ]
        .spacing(8),
    )
    .padding([8, 14])
    .width(Length::Fill)
    .style(theme::table_header_style(p));

    let mut rows = Column::new().push(table_head);

    if app.history.is_empty() {
        rows = rows.push(
            container(
                text(s.no_history)
                    .size(13)
                    .font(p.body_font())
                    .color(p.muted),
            )
            .padding(18),
        );
    } else {
        for entry in &app.history {
            let ts = entry.timestamp.format("%m-%d %H:%M:%S").to_string();
            let change_desc = match entry.action {
                HistoryAction::Updated => {
                    let old_s = entry
                        .old_ip
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "-".into());
                    let new_s = entry
                        .new_ip
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "-".into());
                    format!("{old_s} -> {new_s} ({}ms)", entry.latency_ms)
                }
                HistoryAction::Created => {
                    let new_s = entry
                        .new_ip
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "-".into());
                    format!("+ {new_s} ({}ms)", entry.latency_ms)
                }
                HistoryAction::Failed => entry
                    .error
                    .clone()
                    .unwrap_or_else(|| s.state_failed.to_string()),
            };

            let (badge_text, badge_color) = match entry.action {
                HistoryAction::Updated => (s.state_updated, p.ok),
                HistoryAction::Created => ("POST", p.ok),
                HistoryAction::Failed => (s.state_failed, p.error),
            };

            let r = row![
                text(ts).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
                text(&entry.domain).size(12).font(p.mono_font()).color(p.ink).width(Length::FillPortion(3)),
                text(entry.record_type.as_str())
                    .size(11)
                    .font(p.mono_font())
                    .color(p.muted)
                    .width(Length::FillPortion(1)),
                text(change_desc)
                    .size(11)
                    .font(p.mono_font())
                    .color(if entry.action == HistoryAction::Failed { p.error } else { p.ink })
                    .width(Length::FillPortion(5)),
                text(badge_text)
                    .size(11)
                    .font(p.mono_font())
                    .color(badge_color)
                    .width(Length::FillPortion(2)),
            ]
            .spacing(8)
            .padding([10, 14])
            .align_y(Alignment::Center);

            rows = rows.push(horizontal_rule(1)).push(r);
        }
    }

    container(rows)
        .width(Length::Fill)
        .style(theme::card_style(p))
        .into()
}

fn view_logs<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();

    let filters: &[(LogFilter, &str)] = &[
        (LogFilter::All, s.filter_all),
        (LogFilter::Info, s.filter_info),
        (LogFilter::Warn, s.filter_warn),
        (LogFilter::Error, s.filter_error),
    ];

    let mut filter_bar = row![].spacing(6).align_y(Alignment::Center);
    for &(f, label) in filters {
        let active = app.log_filter == f;
        filter_bar = filter_bar.push(
            button(text(label).size(11).font(p.body_font()))
                .padding([5, 10])
                .style(theme::toggle_button(p, active))
                .on_press(Message::SetLogFilter(f)),
        );
    }

    filter_bar = filter_bar
        .push(horizontal_space())
        .push(
            button(
                text(if app.copied_label == Some("logs") {
                    s.copied
                } else {
                    s.btn_copy
                })
                .size(11)
                .font(p.body_font()),
            )
            .padding([5, 10])
            .style(theme::secondary_button(p))
            .on_press(Message::CopyLogs),
        )
        .push(
            button(text(s.clear_logs).size(11).font(p.body_font()))
                .padding([5, 10])
                .style(theme::secondary_button(p))
                .on_press(Message::ClearLogs),
        );

    let mut log_col = Column::new().spacing(5);
    let mut matched = 0usize;

    for entry in &app.logs {
        let keep = match app.log_filter {
            LogFilter::All => true,
            LogFilter::Info => entry.level == LogLevel::Info,
            LogFilter::Warn => entry.level == LogLevel::Warn,
            LogFilter::Error => entry.level == LogLevel::Error,
        };
        if !keep {
            continue;
        }
        matched += 1;

        let ts = entry.timestamp.format("%H:%M:%S").to_string();
        let tag_color = match entry.level {
            LogLevel::Info => p.ok,
            LogLevel::Warn => p.warn,
            LogLevel::Error => p.error,
        };

        log_col = log_col.push(
            row![
                text(ts).size(11).font(p.mono_font()).color(p.muted),
                text(format!("[{}]", entry.tag))
                    .size(11)
                    .font(p.mono_font())
                    .color(tag_color),
                text(&entry.message).size(11).font(p.mono_font()).color(p.ink),
            ]
            .spacing(8),
        );
    }

    if matched == 0 {
        log_col = log_col.push(
            text(s.no_logs)
                .size(12)
                .font(p.mono_font())
                .color(p.muted),
        );
    }

    let console = container(log_col)
        .padding(14)
        .width(Length::Fill)
        .style(theme::log_box_style(p));

    column![filter_bar, console].spacing(12).into()
}
