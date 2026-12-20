use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use tokio::io::unix::AsyncFd;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::error::{IpulseError, Result};

// macOS <net/route.h> message types
const RTM_NEWADDR: u8 = 0x0c;
const RTM_DELADDR: u8 = 0x0d;
const RTM_IFINFO: u8 = 0x0e;

pub fn spawn(tx: mpsc::UnboundedSender<String>) -> Result<JoinHandle<()>> {
    let raw_fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    if raw_fd < 0 {
        return Err(IpulseError::IpDetection(format!(
            "failed to open PF_ROUTE socket: {}",
            std::io::Error::last_os_error()
        )));
    }

    let owned = unsafe { OwnedFd::from_raw_fd(raw_fd) };

    let flags = unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(IpulseError::IpDetection(format!(
            "failed to set PF_ROUTE socket non-blocking: {}",
            std::io::Error::last_os_error()
        )));
    }

    let async_fd = AsyncFd::new(owned)?;

    let task = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        loop {
            let mut guard = match async_fd.readable().await {
                Ok(g) => g,
                Err(err) => {
                    warn!(error = %err, "PF_ROUTE readable wait failed");
                    break;
                }
            };

            let n = unsafe {
                libc::read(
                    async_fd.as_raw_fd(),
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                )
            };

            if n > 3 {
                // rt_msghdr layout on macOS: [u16 rtm_msglen, u8 rtm_version, u8 rtm_type, ...]
                let msg_type = buf[3];
                if matches!(msg_type, RTM_NEWADDR | RTM_DELADDR | RTM_IFINFO)
                    && tx.send("macos-pf-route-change".to_string()).is_err()
                {
                    break;
                }
            } else if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::WouldBlock {
                    guard.clear_ready();
                } else {
                    warn!(error = %err, "PF_ROUTE read error");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            }
        }
    });

    Ok(task)
}
