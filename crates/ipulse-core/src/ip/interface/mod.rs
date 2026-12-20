#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use crate::error::Result;
use crate::ip::NetworkInterfaceInfo;

/// List local network interfaces with OS-native IPv6 address flags (temporary/deprecated/tentative).
pub async fn list_interfaces() -> Result<Vec<NetworkInterfaceInfo>> {
    #[cfg(target_os = "linux")]
    {
        linux::list_interfaces().await
    }
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(windows::list_interfaces)
            .await
            .map_err(|e| crate::error::IpulseError::IpDetection(format!("join error: {e}")))?
    }
    #[cfg(target_os = "macos")]
    {
        tokio::task::spawn_blocking(macos::list_interfaces)
            .await
            .map_err(|e| crate::error::IpulseError::IpDetection(format!("join error: {e}")))?
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Ok(Vec::new())
    }
}
