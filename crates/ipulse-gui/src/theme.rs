use std::sync::OnceLock;

use iced::advanced::graphics::text as gfx_text;
use iced::widget::{button, container, text, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme};
use ipulse_core::config::ThemePreference;

#[derive(Debug, Clone, Copy)]
pub struct ResolvedFonts {
    pub sans_name: &'static str,
    pub mono_name: &'static str,
    pub sans: Font,
    pub mono: Font,
}

static RESOLVED_FONTS: OnceLock<ResolvedFonts> = OnceLock::new();

const SANS_CANDIDATES: &[&str] = &[
    "Noto Sans CJK SC",
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "IBM Plex Sans",
    "DejaVu Sans",
];

const MONO_CANDIDATES: &[&str] = &[
    "Noto Sans Mono CJK SC",
    "Sarasa Mono SC",
    "IBM Plex Mono",
    "JetBrains Mono",
    "Cascadia Mono",
    "SF Mono",
    "Menlo",
    "DejaVu Sans Mono",
    "Hack",
    "Consolas",
];

/// Probe installed OS fonts and repair `fontdb`'s generic `sans-serif` / `monospace` families.
///
/// On Linux, `fontdb 0.16` iterates all `/etc/fonts/conf.d/*` aliases and keeps the last one
/// (often a non-Latin-only font like `Lohit`), which causes every Latin/CJK glyph to render as
/// tofu boxes. Explicitly pinning real installed families fixes all Iced widgets globally.
pub fn init_system_fonts() -> ResolvedFonts {
    *RESOLVED_FONTS.get_or_init(|| {
        let mut fs = gfx_text::font_system()
            .write()
            .expect("lock iced font system");
        let db = fs.raw().db_mut();

        let has_family = |target: &str, db: &gfx_text::cosmic_text::fontdb::Database| -> bool {
            db.faces().any(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(target))
            })
        };

        let sans_name = SANS_CANDIDATES
            .iter()
            .copied()
            .find(|name| has_family(name, db));

        let mono_name = MONO_CANDIDATES
            .iter()
            .copied()
            .find(|name| has_family(name, db));

        if let Some(sans) = sans_name {
            db.set_sans_serif_family(sans);
        }
        if let Some(mono) = mono_name {
            db.set_monospace_family(mono);
        }

        let sans_resolved = sans_name.unwrap_or("sans-serif");
        let mono_resolved = mono_name.or(sans_name).unwrap_or("monospace");

        let sans = match sans_name {
            Some(name) => Font::with_name(name),
            None => Font::DEFAULT,
        };
        let mono = match mono_name.or(sans_name) {
            Some(name) => Font::with_name(name),
            None => Font::MONOSPACE,
        };

        tracing::info!(
            sans = sans_resolved,
            mono = mono_resolved,
            "initialized GUI font families"
        );

        ResolvedFonts {
            sans_name: sans_resolved,
            mono_name: mono_resolved,
            sans,
            mono,
        }
    })
}

/// Create a text widget with `Shaping::Advanced` enabled so CJK and multi-script fallback always work.
pub fn txt<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content).shaping(text::Shaping::Advanced)
}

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
        let fonts = init_system_fonts();
        if self.is_terminal {
            fonts.mono
        } else {
            fonts.sans
        }
    }

    pub fn mono_font(self) -> Font {
        init_system_fonts().mono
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

    #[test]
    fn initialized_fonts_render_latin_and_cjk_without_tofu_glyphs() {
        let fonts = init_system_fonts();
        assert_ne!(fonts.sans_name, "sans-serif");
        assert_ne!(fonts.mono_name, "monospace");

        let mut fs_guard = gfx_text::font_system().write().unwrap();
        let fs = fs_guard.raw();

        for (label, font, shaping, sample) in [
            (
                "sans-zh-advanced",
                fonts.sans,
                gfx_text::cosmic_text::Shaping::Advanced,
                "网络与解析状态 · 已同步 IPulse 203.0.113.42",
            ),
            (
                "mono-zh-advanced",
                fonts.mono,
                gfx_text::cosmic_text::Shaping::Advanced,
                "IPULSE [LIVE] 240e:3b1:24a0::1a4f 网卡直读",
            ),
            (
                "sans-zh-basic",
                fonts.sans,
                gfx_text::cosmic_text::Shaping::Basic,
                "维护 IPv4 (A 记录)",
            ),
            (
                "mono-zh-basic",
                fonts.mono,
                gfx_text::cosmic_text::Shaping::Basic,
                "IPULSE [LIVE] 240e:3b1::1",
            ),
        ] {
            let mut buffer = gfx_text::cosmic_text::Buffer::new(
                fs,
                gfx_text::cosmic_text::Metrics::new(14.0, 20.0),
            );
            buffer.set_size(fs, Some(800.0), Some(200.0));
            buffer.set_text(fs, sample, gfx_text::to_attributes(font), shaping);
            buffer.shape_until_scroll(fs, false);

            let mut glyph_count = 0usize;
            for run in buffer.layout_runs() {
                for g in run.glyphs {
                    glyph_count += 1;
                    assert_ne!(
                        g.glyph_id, 0,
                        "{label}: found .notdef tofu glyph for sample '{sample}'"
                    );
                }
            }
            assert!(glyph_count > 10, "{label}: expected shaped glyphs");
        }
    }
}
