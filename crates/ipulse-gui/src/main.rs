mod i18n;
mod platform;
mod theme;
mod tray;

fn main() {
    let _ = (theme::ActiveTheme::Light, i18n::Lang::ZhCn);
    println!("{} GUI", ipulse_core::APP_NAME);
}
