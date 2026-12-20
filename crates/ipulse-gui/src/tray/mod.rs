pub mod icons;

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod desktop;
#[cfg(target_os = "linux")]
mod linux;

use ipulse_core::engine::EngineHealth;
use tokio::sync::mpsc;

use crate::i18n::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenWindow,
    SyncNow,
    TogglePause,
    ToggleAutostart,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub health: EngineHealth,
    pub paused: bool,
    pub autostart: bool,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub lang: Lang,
}

impl Default for TraySnapshot {
    fn default() -> Self {
        Self {
            health: EngineHealth::Idle,
            paused: false,
            autostart: false,
            ipv4: None,
            ipv6: None,
            lang: Lang::ZhCn,
        }
    }
}

/// Cross-platform tray controller:
/// - Linux: `ksni` (pure Rust D-Bus StatusNotifierItem, zero GTK dependency)
/// - Windows & macOS: `tray-icon` + `muda`
pub struct TrayHandle {
    #[cfg(target_os = "linux")]
    inner: Option<linux::LinuxTray>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    inner: Option<desktop::DesktopTray>,
    available: bool,
}

impl TrayHandle {
    pub fn start(initial: TraySnapshot) -> (Self, mpsc::UnboundedReceiver<TrayCommand>) {
        let (tx, rx) = mpsc::unbounded_channel();

        #[cfg(target_os = "linux")]
        {
            match linux::LinuxTray::start(initial, tx) {
                Some(inner) => (
                    Self {
                        inner: Some(inner),
                        available: true,
                    },
                    rx,
                ),
                None => (
                    Self {
                        inner: None,
                        available: false,
                    },
                    rx,
                ),
            }
        }

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            match desktop::DesktopTray::start(initial, tx) {
                Ok(inner) => (
                    Self {
                        inner: Some(inner),
                        available: true,
                    },
                    rx,
                ),
                Err(err) => {
                    tracing::warn!(error = %err, "failed to initialize system tray; continuing in window mode");
                    (
                        Self {
                            inner: None,
                            available: false,
                        },
                        rx,
                    )
                }
            }
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            let _ = (initial, tx);
            (Self { available: false }, rx)
        }
    }

    pub fn is_available(&self) -> bool {
        self.available
    }

    pub fn update(&self, snapshot: TraySnapshot) {
        #[cfg(target_os = "linux")]
        if let Some(inner) = &self.inner {
            inner.update(snapshot);
        }

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(inner) = &self.inner {
            inner.update(snapshot);
        }
    }
}
