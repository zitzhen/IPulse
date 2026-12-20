use std::sync::Mutex;
use std::time::Duration;

use ipulse_core::engine::EngineHealth;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tokio::sync::mpsc;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::tray::icons::{ICON_SIZE, TrayIconTone, render_rgba};
use crate::tray::{TrayCommand, TraySnapshot};

pub struct DesktopTray {
    tray: Mutex<TrayIcon>,
    item_status: MenuItem,
    item_v4: MenuItem,
    item_v6: MenuItem,
    item_sync: MenuItem,
    item_pause: MenuItem,
    item_open: MenuItem,
    item_autostart: CheckMenuItem,
    item_quit: MenuItem,
}

impl DesktopTray {
    pub fn start(
        initial: TraySnapshot,
        cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    ) -> Result<Self, String> {
        let s = initial.lang.strings();
        let menu = Menu::new();

        let item_status = MenuItem::new(status_label(&initial), false, None);
        let item_v4 = MenuItem::new(
            format!("IPv4: {}", initial.ipv4.as_deref().unwrap_or("-")),
            false,
            None,
        );
        let item_v6 = MenuItem::new(
            format!("IPv6: {}", initial.ipv6.as_deref().unwrap_or("-")),
            false,
            None,
        );
        let item_sync = MenuItem::new(s.tray_sync, true, None);
        let item_pause = MenuItem::new(
            if initial.paused {
                s.tray_resume
            } else {
                s.tray_pause
            },
            true,
            None,
        );
        let item_open = MenuItem::new(s.tray_open, true, None);
        let item_autostart = CheckMenuItem::new(s.tray_autostart, true, initial.autostart, None);
        let item_quit = MenuItem::new(s.tray_quit, true, None);

        let _ = menu.append_items(&[
            &item_status,
            &item_v4,
            &item_v6,
            &PredefinedMenuItem::separator(),
            &item_sync,
            &item_pause,
            &PredefinedMenuItem::separator(),
            &item_open,
            &item_autostart,
            &PredefinedMenuItem::separator(),
            &item_quit,
        ]);

        let icon = build_icon(TrayIconTone::from(initial.health))?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("IPulse DDNS")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;

        let id_sync = item_sync.id().clone();
        let id_pause = item_pause.id().clone();
        let id_open = item_open.id().clone();
        let id_autostart = item_autostart.id().clone();
        let id_quit = item_quit.id().clone();

        std::thread::spawn(move || {
            let menu_rx = MenuEvent::receiver();
            let tray_rx = TrayIconEvent::receiver();
            loop {
                while let Ok(evt) = menu_rx.try_recv() {
                    let cmd = if evt.id == id_sync {
                        Some(TrayCommand::SyncNow)
                    } else if evt.id == id_pause {
                        Some(TrayCommand::TogglePause)
                    } else if evt.id == id_open {
                        Some(TrayCommand::OpenWindow)
                    } else if evt.id == id_autostart {
                        Some(TrayCommand::ToggleAutostart)
                    } else if evt.id == id_quit {
                        Some(TrayCommand::Quit)
                    } else {
                        None
                    };
                    if let Some(c) = cmd
                        && cmd_tx.send(c).is_err()
                    {
                        return;
                    }
                }

                while let Ok(evt) = tray_rx.try_recv() {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = evt
                        && cmd_tx.send(TrayCommand::OpenWindow).is_err()
                    {
                        return;
                    }
                }

                std::thread::sleep(Duration::from_millis(60));
            }
        });

        Ok(Self {
            tray: Mutex::new(tray),
            item_status,
            item_v4,
            item_v6,
            item_sync,
            item_pause,
            item_open,
            item_autostart,
            item_quit,
        })
    }

    pub fn update(&self, snapshot: TraySnapshot) {
        let s = snapshot.lang.strings();
        self.item_status.set_text(status_label(&snapshot));
        self.item_v4.set_text(format!(
            "IPv4: {}",
            snapshot.ipv4.as_deref().unwrap_or("-")
        ));
        self.item_v6.set_text(format!(
            "IPv6: {}",
            snapshot.ipv6.as_deref().unwrap_or("-")
        ));
        self.item_sync.set_text(s.tray_sync);
        self.item_pause.set_text(if snapshot.paused {
            s.tray_resume
        } else {
            s.tray_pause
        });
        self.item_open.set_text(s.tray_open);
        self.item_autostart.set_text(s.tray_autostart);
        self.item_autostart.set_checked(snapshot.autostart);
        self.item_quit.set_text(s.tray_quit);

        if let Ok(icon) = build_icon(TrayIconTone::from(snapshot.health))
            && let Ok(guard) = self.tray.lock()
        {
            let _ = guard.set_icon(Some(icon));
        }
    }
}

fn status_label(snapshot: &TraySnapshot) -> String {
    let s = snapshot.lang.strings();
    let status = match snapshot.health {
        EngineHealth::Idle => s.status_idle,
        EngineHealth::Syncing => s.status_syncing,
        EngineHealth::Synced => s.status_synced,
        EngineHealth::Paused => s.status_paused,
        EngineHealth::Error => s.status_error,
    };
    format!("IPulse · {status}")
}

fn build_icon(tone: TrayIconTone) -> Result<Icon, String> {
    let rgba = render_rgba(tone);
    Icon::from_rgba(rgba, ICON_SIZE as u32, ICON_SIZE as u32).map_err(|e| e.to_string())
}
