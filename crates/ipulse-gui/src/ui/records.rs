use iced::widget::{
    Column, button, checkbox, column, container, horizontal_rule, horizontal_space, row, scrollable,
    text_input,
};
use iced::{Alignment, Element, Length};

use crate::app::{App, Message};
use crate::theme::{self, Palette, txt as text};

#[derive(Debug, Clone)]
pub struct RecordForm {
    pub editing_index: Option<usize>,
    pub name: String,
    pub account: String,
    pub zone_id: String,
    pub ttl: String,
    pub ipv4: bool,
    pub ipv6: bool,
    pub proxied: bool,
    pub create_if_missing: bool,
    pub error: Option<String>,
}

impl RecordForm {
    pub fn new_empty(default_account: String) -> Self {
        Self {
            editing_index: None,
            name: String::new(),
            account: default_account,
            zone_id: String::new(),
            ttl: "1".to_string(),
            ipv4: true,
            ipv6: true,
            proxied: false,
            create_if_missing: true,
            error: None,
        }
    }

    pub fn from_existing(idx: usize, rec: &ipulse_core::config::RecordConfig) -> Self {
        Self {
            editing_index: Some(idx),
            name: rec.name.clone(),
            account: rec.account.clone(),
            zone_id: rec.zone_id.clone().unwrap_or_default(),
            ttl: rec.ttl.to_string(),
            ipv4: rec.ipv4,
            ipv6: rec.ipv6,
            proxied: rec.proxied,
            create_if_missing: rec.create_if_missing,
            error: None,
        }
    }
}

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();

    let header = row![
        text(s.records_title)
            .size(if p.is_terminal { 14 } else { 18 })
            .font(p.body_font())
            .color(p.ink),
        horizontal_space(),
        button(text(s.add_record).size(12).font(p.body_font()))
            .padding([7, 14])
            .style(theme::primary_button(p))
            .on_press(Message::OpenAddRecord),
    ]
    .align_y(Alignment::Center);

    let mut page_col = column![header].spacing(16);

    if let Some(form) = &app.record_form {
        let form_title = if form.editing_index.is_some() {
            s.edit_record
        } else {
            s.add_record
        };

        let domain_field = column![
            text(s.field_domain).size(11).font(p.body_font()).color(p.muted),
            text_input("home.example.com", &form.name)
                .font(p.mono_font())
                .size(13)
                .padding([8, 10])
                .style(theme::input_style(p))
                .on_input(Message::RecordFormDomain),
        ]
        .spacing(4)
        .width(Length::FillPortion(3));

        let account_field = column![
            text(s.field_account).size(11).font(p.body_font()).color(p.muted),
            text_input("default", &form.account)
                .font(p.mono_font())
                .size(13)
                .padding([8, 10])
                .style(theme::input_style(p))
                .on_input(Message::RecordFormAccount),
        ]
        .spacing(4)
        .width(Length::FillPortion(1));

        let zone_field = column![
            text(s.field_zone_id).size(11).font(p.body_font()).color(p.muted),
            text_input(s.field_zone_placeholder, &form.zone_id)
                .font(p.mono_font())
                .size(13)
                .padding([8, 10])
                .style(theme::input_style(p))
                .on_input(Message::RecordFormZoneId),
        ]
        .spacing(4)
        .width(Length::FillPortion(3));

        let ttl_field = column![
            text(s.field_ttl).size(11).font(p.body_font()).color(p.muted),
            text_input("1", &form.ttl)
                .font(p.mono_font())
                .size(13)
                .padding([8, 10])
                .style(theme::input_style(p))
                .on_input(Message::RecordFormTtl),
        ]
        .spacing(4)
        .width(Length::FillPortion(1));

        let toggles_row1 = row![
            checkbox(s.field_enable_v4, form.ipv4)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::RecordFormIpv4),
            checkbox(s.field_enable_v6, form.ipv6)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::RecordFormIpv6),
        ]
        .spacing(24);

        let toggles_row2 = row![
            checkbox(s.field_proxied, form.proxied)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::RecordFormProxied),
            checkbox(s.field_create_missing, form.create_if_missing)
                .text_size(12)
                .font(p.body_font())
                .on_toggle(Message::RecordFormCreateMissing),
        ]
        .spacing(24);

        let mut form_body = column![
            text(form_title).size(14).font(p.body_font()).color(p.ink),
            horizontal_rule(1),
            row![domain_field, account_field].spacing(12),
            row![zone_field, ttl_field].spacing(12),
            toggles_row1,
            toggles_row2,
        ]
        .spacing(12);

        if let Some(err) = &form.error {
            form_body = form_body.push(
                text(err)
                    .size(12)
                    .font(p.mono_font())
                    .color(p.error),
            );
        }

        let actions = row![
            horizontal_space(),
            button(text(s.cancel).size(12).font(p.body_font()))
                .padding([7, 14])
                .style(theme::secondary_button(p))
                .on_press(Message::CancelRecordForm),
            button(text(s.save_record).size(12).font(p.body_font()))
                .padding([7, 14])
                .style(theme::primary_button(p))
                .on_press(Message::SaveRecordForm),
        ]
        .spacing(8);

        form_body = form_body.push(actions);

        page_col = page_col.push(
            container(form_body)
                .padding(16)
                .width(Length::Fill)
                .style(theme::card_style(p)),
        );
    }

    // Existing records table
    let table_head = container(
        row![
            text(s.col_domain).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(4)),
            text(s.field_account).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
            text(s.col_type).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
            text(s.col_proxy).size(11).font(p.mono_font()).color(p.muted).width(Length::FillPortion(2)),
            text("").width(Length::FillPortion(3)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .width(Length::Fill)
    .style(theme::table_header_style(p));

    let mut list_col = Column::new().push(table_head);

    if app.config.records.is_empty() {
        list_col = list_col.push(
            container(
                text(s.no_records_hint)
                    .size(13)
                    .font(p.body_font())
                    .color(p.muted),
            )
            .padding(18),
        );
    } else {
        for (idx, rec) in app.config.records.iter().enumerate() {
            let mut types = Vec::new();
            if rec.ipv4 {
                types.push("A");
            }
            if rec.ipv6 {
                types.push("AAAA");
            }
            let type_str = if types.is_empty() {
                "-".to_string()
            } else {
                types.join(" / ")
            };

            let (proxy_label, proxy_color) = if rec.proxied {
                (s.proxied, p.warn)
            } else {
                (s.dns_only, p.muted)
            };

            let row_actions = row![
                horizontal_space(),
                button(text(s.edit).size(11).font(p.body_font()))
                    .padding([4, 10])
                    .style(theme::secondary_button(p))
                    .on_press(Message::EditRecord(idx)),
                button(text(s.delete).size(11).font(p.body_font()))
                    .padding([4, 10])
                    .style(theme::danger_button(p))
                    .on_press(Message::DeleteRecord(idx)),
            ]
            .spacing(6)
            .width(Length::FillPortion(3));

            let r = row![
                text(&rec.name)
                    .size(12)
                    .font(p.mono_font())
                    .color(p.ink)
                    .width(Length::FillPortion(4)),
                text(&rec.account)
                    .size(12)
                    .font(p.mono_font())
                    .color(p.muted)
                    .width(Length::FillPortion(2)),
                container(
                    container(text(type_str).size(11).font(p.mono_font()).color(p.ink))
                        .padding([2, 6])
                        .style(theme::pill_style(p))
                )
                .width(Length::FillPortion(2)),
                text(proxy_label)
                    .size(12)
                    .font(p.body_font())
                    .color(proxy_color)
                    .width(Length::FillPortion(2)),
                row_actions,
            ]
            .spacing(8)
            .padding([10, 14])
            .align_y(Alignment::Center);

            list_col = list_col.push(horizontal_rule(1)).push(r);
        }
    }

    page_col = page_col.push(
        container(list_col)
            .width(Length::Fill)
            .style(theme::card_style(p)),
    );

    scrollable(container(page_col).padding(22).width(Length::Fill))
        .height(Length::Fill)
        .into()
}
