use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme};
use ipulse_core::config::ThemePreference;

/// Resolved concrete visual mode:
/// - `Light` implements Direction A (Dieter Rams Industrial)
/// - `Dark` implements Direction C (Brutalist Terminal)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTheme {
    Light,
    Dark,
}

impl ActiveTheme {
    pub fn resolve(pref: ThemePreference) -> Self {
        match pref {
            ThemePreference::Light => Self::Light,
            ThemePreference::Dark => Self::Dark,
            ThemePreference::Auto => match dark_light::detect() {
                dark_light::Mode::Dark => Self::Dark,
                dark_light::Mode::Light | dark_light::Mode::Default => Self::Light,
            },
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Light => Palette::dieter_rams_light(),
            Self::Dark => Palette::brutalist_dark(),
        }
    }

    pub fn iced_theme(self) -> Theme {
        let p = self.palette();
        Theme::custom(
            match self {
                Self::Light => "IPulse Light (Dieter Rams)".to_string(),
                Self::Dark => "IPulse Dark (Brutalist Terminal)".to_string(),
            },
            iced::theme::Palette {
                background: p.window_bg,
                text: p.ink,
                primary: p.accent,
                success: p.ok,
                danger: p.error,
            },
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub window_bg: Color,
    pub sidebar_bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub nav_active_bg: Color,
    pub log_bg: Color,
    pub border: Color,
    pub border_strong: Color,
    pub ink: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_border: Color,
    pub accent_text: Color,
    pub ok: Color,
    pub warn: Color,
    pub error: Color,
    pub info: Color,
    pub radius: f32,
    pub is_terminal: bool,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

impl Palette {
    /// Direction A · Dieter Rams Industrial (Braun / Vitsœ)
    pub const fn dieter_rams_light() -> Self {
        Self {
            window_bg: rgb(0xF4, 0xF2, 0xEC),
            sidebar_bg: rgb(0xEC, 0xEA, 0xE3),
            surface: rgb(0xFA, 0xF9, 0xF5),
            surface_alt: rgb(0xEF, 0xEC, 0xE4),
            nav_active_bg: rgb(0xDF, 0xDC, 0xD4),
            log_bg: rgb(0xF0, 0xEE, 0xE7),
            border: rgb(0xD6, 0xD2, 0xC8),
            border_strong: rgb(0xC5, 0xC1, 0xB7),
            ink: rgb(0x1D, 0x1D, 0x1B),
            muted: rgb(0x6E, 0x6B, 0x63),
            accent: rgb(0xD9, 0x54, 0x1E),
            accent_border: rgb(0xC1, 0x47, 0x15),
            accent_text: rgb(0xFA, 0xF9, 0xF5),
            ok: rgb(0x2B, 0x8A, 0x3E),
            warn: rgb(0xD9, 0x54, 0x1E),
            error: rgb(0xC9, 0x2A, 0x2A),
            info: rgb(0x25, 0x63, 0xEB),
            radius: 5.0,
            is_terminal: false,
        }
    }

    /// Direction C · Brutalist Terminal (Obsidian Ops Console)
    pub const fn brutalist_dark() -> Self {
        Self {
            window_bg: rgb(0x0B, 0x0D, 0x0F),
            sidebar_bg: rgb(0x0E, 0x11, 0x14),
            surface: rgb(0x0F, 0x13, 0x17),
            surface_alt: rgb(0x12, 0x16, 0x1B),
            nav_active_bg: rgb(0x17, 0x1D, 0x23),
            log_bg: rgb(0x08, 0x0A, 0x0C),
            border: rgb(0x24, 0x2B, 0x33),
            border_strong: rgb(0x35, 0x40, 0x4B),
            ink: rgb(0xE4, 0xE8, 0xEC),
            muted: rgb(0x7D, 0x87, 0x92),
            accent: rgb(0x22, 0xC5, 0x5E),
            accent_border: rgb(0x22, 0xC5, 0x5E),
            accent_text: rgb(0x0B, 0x0D, 0x0F),
            ok: rgb(0x22, 0xC5, 0x5E),
            warn: rgb(0xF5, 0x9E, 0x0B),
            error: rgb(0xEF, 0x44, 0x44),
            info: rgb(0x5F, 0xA8, 0xD3),
            radius: 2.0,
            is_terminal: true,
        }
    }

    pub fn body_font(self) -> Font {
        if self.is_terminal {
            Font::MONOSPACE
        } else {
            Font::DEFAULT
        }
    }

    pub fn mono_font(self) -> Font {
        Font::MONOSPACE
    }
}

pub fn sidebar_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(p.ink),
        shadow: Shadow::default(),
    }
}

pub fn card_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.surface)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: p.radius.into(),
        },
        text_color: Some(p.ink),
        shadow: Shadow::default(),
    }
}

pub fn table_header_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_alt)),
        border: Border {
            color: p.border,
            width: 0.0,
            radius: 0.0.into(),
        },
        text_color: Some(p.muted),
        shadow: Shadow::default(),
    }
}

pub fn log_box_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.log_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: p.radius.into(),
        },
        text_color: Some(p.muted),
        shadow: Shadow::default(),
    }
}

pub fn pill_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_alt)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: (p.radius.min(3.0)).into(),
        },
        text_color: Some(p.ink),
        shadow: Shadow::default(),
    }
}

pub fn dot_style(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 99.0.into(),
        },
        text_color: None,
        shadow: Shadow::default(),
    }
}

pub fn primary_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, fg, border_color) = if p.is_terminal {
            if hovered {
                (p.accent, p.accent_text, p.accent)
            } else {
                (p.surface_alt, p.accent, p.accent_border)
            }
        } else {
            let bg = if hovered { p.accent_border } else { p.accent };
            (bg, p.accent_text, p.accent_border)
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: p.radius.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn secondary_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                p.nav_active_bg
            } else {
                p.surface
            })),
            text_color: p.ink,
            border: Border {
                color: p.border_strong,
                width: 1.0,
                radius: p.radius.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn danger_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                p.error
            } else {
                p.surface
            })),
            text_color: if hovered { p.accent_text } else { p.error },
            border: Border {
                color: p.error,
                width: 1.0,
                radius: p.radius.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn toggle_button(p: Palette, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if active {
            primary_button(p)(theme, status)
        } else {
            secondary_button(p)(theme, status)
        }
    }
}

pub fn nav_button(p: Palette, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        let bg = if active {
            Some(Background::Color(p.nav_active_bg))
        } else if hovered {
            Some(Background::Color(p.surface_alt))
        } else {
            None
        };
        button::Style {
            background: bg,
            text_color: if active { p.ink } else { p.muted },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: p.radius.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn input_style(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let focused = matches!(status, text_input::Status::Focused);
        text_input::Style {
            background: Background::Color(p.surface),
            border: Border {
                color: if focused { p.accent } else { p.border_strong },
                width: 1.0,
                radius: p.radius.into(),
            },
            icon: p.muted,
            placeholder: p.muted,
            value: p.ink,
            selection: p.nav_active_bg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_explicit_light_and_dark_themes() {
        assert_eq!(ActiveTheme::resolve(ThemePreference::Light), ActiveTheme::Light);
        assert_eq!(ActiveTheme::resolve(ThemePreference::Dark), ActiveTheme::Dark);
        assert!(!ActiveTheme::Light.palette().is_terminal);
        assert!(ActiveTheme::Dark.palette().is_terminal);
    }
}
