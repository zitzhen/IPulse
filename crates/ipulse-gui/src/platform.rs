use std::fs::{File, OpenOptions};
use std::path::Path;

use fs2::FileExt;
use tracing::warn;

/// Holds an exclusive OS file lock to prevent running duplicate desktop GUI instances.
pub struct SingleInstanceGuard {
    _file: File,
}

impl SingleInstanceGuard {
    pub fn acquire(lock_path: &Path) -> Result<Self, String> {
        if let Some(parent) = lock_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)
            .map_err(|e| e.to_string())?;
        file.try_lock_exclusive()
            .map_err(|_| "another IPulse desktop instance is already running".to_string())?;
        Ok(Self { _file: file })
    }
}

/// Enable or disable OS login autostart for the current executable.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().into_owned();

    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder.set_app_name("IPulse");
    builder.set_app_path(&exe_str);
    #[cfg(target_os = "macos")]
    builder.set_use_launch_agent(true);

    let launcher = builder.build().map_err(|e| e.to_string())?;
    if enabled {
        launcher.enable().map_err(|e| e.to_string())?;
    } else if launcher.is_enabled().unwrap_or(false) {
        launcher.disable().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Dispatch a non-blocking native desktop notification (best-effort).
pub fn send_notification(title: &str, body: &str) {
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        if let Err(err) = notify_rust::Notification::new()
            .appname("IPulse")
            .summary(&title)
            .body(&body)
            .show()
        {
            warn!(error = %err, "desktop notification failed");
        }
    });
}
