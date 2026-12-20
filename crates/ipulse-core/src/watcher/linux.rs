use netlink_sys::protocols::NETLINK_ROUTE;
use netlink_sys::{AsyncSocket, AsyncSocketExt, SocketAddr, TokioSocket};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::error::{IpulseError, Result};

// Linux rtnetlink multicast group bitmasks (<linux/rtnetlink.h>)
const RTMGRP_LINK: u32 = 0x1;
const RTMGRP_IPV4_IFADDR: u32 = 0x10;
const RTMGRP_IPV6_IFADDR: u32 = 0x100;

pub fn spawn(tx: mpsc::UnboundedSender<String>) -> Result<JoinHandle<()>> {
    let mut socket = TokioSocket::new(NETLINK_ROUTE)
        .map_err(|e| IpulseError::IpDetection(format!("failed to create netlink watcher: {e}")))?;

    let groups = RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV6_IFADDR;
    socket
        .socket_mut()
        .bind(&SocketAddr::new(0, groups))
        .map_err(|e| IpulseError::IpDetection(format!("failed to bind netlink groups: {e}")))?;

    let task = tokio::spawn(async move {
        let mut buf = Vec::with_capacity(8192);
        loop {
            buf.clear();
            match socket.recv(&mut buf).await {
                Ok(()) if !buf.is_empty() => {
                    if tx.send("netlink-rtm-change".to_string()).is_err() {
                        break;
                    }
                }
                Ok(()) => continue,
                Err(err) => {
                    warn!(error = %err, "netlink watcher recv error");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            }
        }
    });

    Ok(task)
}
