mod i18n;
mod theme;

fn main() {
    let _ = (theme::ActiveTheme::Light, i18n::Lang::ZhCn);
    println!("{} GUI", ipulse_core::APP_NAME);
}
