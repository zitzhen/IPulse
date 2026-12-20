use iced::widget::{container, text};
use iced::{Element, Length};

use crate::app::{App, Message};
use crate::theme::Palette;

pub fn view<'a>(app: &'a App, p: Palette) -> Element<'a, Message> {
    let s = app.lang.strings();
    container(text(s.settings_title).size(16).font(p.body_font()).color(p.ink))
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
