use std::collections::BTreeMap;

use futures::TryStreamExt;
use netlink_packet_route::address::{AddressAttribute, AddressFlag, AddressHeaderFlag};
use netlink_packet_route::link::{LinkAttribute, LinkFlag};

use crate::error::{IpulseError, Result};
use crate::ip::{InterfaceAddress, NetworkInterfaceInfo};

pub async fn list_interfaces() -> Result<Vec<NetworkInterfaceInfo>> {
    let (connection, handle, _) = rtnetlink::new_connection()
        .map_err(|e| IpulseError::IpDetection(format!("failed to open netlink socket: {e}")))?;

    let conn_task = tokio::spawn(connection);

    let mut ifaces: BTreeMap<u32, NetworkInterfaceInfo> = BTreeMap::new();

    let mut links = handle.link().get().execute();
    while let Some(link) = links
        .try_next()
        .await
        .map_err(|e| IpulseError::IpDetection(format!("netlink link query failed: {e}")))?
    {
        let mut name = None;
        for attr in link.attributes {
            if let LinkAttribute::IfName(ifname) = attr {
                name = Some(ifname);
                break;
            }
        }
        let Some(name) = name else { continue };
        let is_up = link.header.flags.contains(&LinkFlag::Up);
        let is_loopback = link.header.flags.contains(&LinkFlag::Loopback);
        ifaces.insert(
            link.header.index,
            NetworkInterfaceInfo {
                name,
                is_up,
                is_loopback,
                addresses: Vec::new(),
            },
        );
    }

    let mut addrs = handle.address().get().execute();
    while let Some(msg) = addrs
        .try_next()
        .await
        .map_err(|e| IpulseError::IpDetection(format!("netlink address query failed: {e}")))?
    {
        let Some(iface) = ifaces.get_mut(&msg.header.index) else {
            continue;
        };

        let header_flags = &msg.header.flags;
        let mut ext_flags: Vec<AddressFlag> = Vec::new();
        let mut addr = None;
        for attr in msg.attributes {
            match attr {
                AddressAttribute::Address(ip) => addr = Some(ip),
                AddressAttribute::Local(ip) if addr.is_none() => addr = Some(ip),
                AddressAttribute::Flags(flags) => {
                    ext_flags.extend(flags);
                }
                _ => {}
            }
        }

        if let Some(ip) = addr {
            // In Linux <linux/if_addr.h>, IFA_F_TEMPORARY is an alias for IFA_F_SECONDARY (0x01) on IPv6.
            let is_secondary = header_flags.contains(&AddressHeaderFlag::Secondary)
                || ext_flags.contains(&AddressFlag::Secondary);
            let is_temporary = ip.is_ipv6() && is_secondary;
            let is_deprecated = header_flags.contains(&AddressHeaderFlag::Deprecated)
                || ext_flags.contains(&AddressFlag::Deprecated);
            let is_tentative = header_flags.contains(&AddressHeaderFlag::Tentative)
                || ext_flags.contains(&AddressFlag::Tentative);
            iface.addresses.push(InterfaceAddress {
                addr: ip,
                prefix_len: msg.header.prefix_len,
                is_temporary,
                is_deprecated,
                is_tentative,
            });
        }
    }

    conn_task.abort();

    let mut result: Vec<NetworkInterfaceInfo> = ifaces.into_values().collect();
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}
