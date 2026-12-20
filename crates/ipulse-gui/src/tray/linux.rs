use ipulse_core::engine::EngineHealth;
use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{Handle, Icon, MenuItem, Tray, TrayService};
use tokio::sync::mpsc;
use tracing::warn;

use crate::tray::icons::{ICON_SIZE, TrayIconTone, render_argb32};
use crate::tray::{TrayCommand, TraySnapshot};

pub struct LinuxTray {
    handle: Handle<IpulseKsniTray>,
}

struct IpulseKsniTray {
    snapshot: TraySnapshot,
    cmd_tx: mpsc::UnboundedSender<TrayCommand>,
}

impl LinuxTray {
    pub fn start(
        initial: TraySnapshot,
        cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    ) -> Option<Self> {
        // Avoid spawning a tray service if there is no active D-Bus session bus (e.g., headless CI)
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            warn!("DBUS_SESSION_BUS_ADDRESS not set; Linux system tray disabled");
            return None;
        }

        let tray = IpulseKsniTray {
            snapshot: initial,
            cmd_tx,
        };
        let service = TrayService::new(tray);
        let handle = service.handle();
        service.spawn();

        Some(Self { handle })
    }

    pub fn update(&self, snapshot: TraySnapshot) {
        self.handle.update(move |tray| {
            tray.snapshot = snapshot;
        });
    }
}

impl Tray for IpulseKsniTray {
    fn id(&self) -> String {
        "studio.zit.ipulse".to_string()
    }

    fn title(&self) -> String {
        "IPulse".to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let tone = TrayIconTone::from(self.snapshot.health);
        vec![Icon {
            width: ICON_SIZE as i32,
            height: ICON_SIZE as i32,
            data: render_argb32(tone),
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.cmd_tx.send(TrayCommand::OpenWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let s = self.snapshot.lang.strings();
        let status_text = match self.snapshot.health {
            EngineHealth::Idle => s.status_idle,
            EngineHealth::Syncing => s.status_syncing,
            EngineHealth::Synced => s.status_synced,
            EngineHealth::Paused => s.status_paused,
            EngineHealth::Error => s.status_error,
        };

        let v4_line = format!(
            "IPv4: {}",
            self.snapshot.ipv4.as_deref().unwrap_or("-")
        );
        let v6_line = format!(
            "IPv6: {}",
            self.snapshot.ipv6.as_deref().unwrap_or("-")
        );
        let pause_label = if self.snapshot.paused {
            s.tray_resume
        } else {
            s.tray_pause
        };

        vec![
            StandardItem {
                label: format!("IPulse · {status_text}"),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: v4_line,
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: v6_line,
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: s.tray_sync.to_string(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(TrayCommand::SyncNow);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: pause_label.to_string(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(TrayCommand::TogglePause);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: s.tray_open.to_string(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(TrayCommand::OpenWindow);
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: s.tray_autostart.to_string(),
                checked: self.snapshot.autostart,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(TrayCommand::ToggleAutostart);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: s.tray_quit.to_string(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(TrayCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}
