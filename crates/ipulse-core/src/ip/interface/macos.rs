use std::collections::BTreeMap;
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::error::{IpulseError, Result};
use crate::ip::{InterfaceAddress, NetworkInterfaceInfo};

// macOS <netinet6/in6_var.h> constants for SIOCGIFAFLAG_IN6
const SIOCGIFAFLAG_IN6: libc::c_ulong = 0xc120_6949;
const IN6_IFF_TENTATIVE: i32 = 0x0002;
const IN6_IFF_DEPRECATED: i32 = 0x0010;
const IN6_IFF_TEMPORARY: i32 = 0x0080;

#[repr(C)]
struct In6IfreqFlags {
    ifr_name: [libc::c_char; libc::IFNAMSIZ],
    ifr_ifru_addr: libc::sockaddr_in6,
    _pad: [u8; 256],
}

pub fn list_interfaces() -> Result<Vec<NetworkInterfaceInfo>> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    let rc = unsafe { libc::getifaddrs(&mut ifap) };
    if rc != 0 {
        return Err(IpulseError::IpDetection(format!(
            "getifaddrs failed: {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut map: BTreeMap<String, NetworkInterfaceInfo> = BTreeMap::new();
    let sock6 = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_DGRAM, 0) };

    let mut cur = ifap;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        if !ifa.ifa_name.is_null() {
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .into_owned();
            let is_up = (ifa.ifa_flags as i32 & libc::IFF_UP) != 0;
            let is_loopback = (ifa.ifa_flags as i32 & libc::IFF_LOOPBACK) != 0;

            let entry = map.entry(name.clone()).or_insert_with(|| NetworkInterfaceInfo {
                name: name.clone(),
                is_up,
                is_loopback,
                addresses: Vec::new(),
            });

            if !ifa.ifa_addr.is_null() {
                let family = unsafe { (*ifa.ifa_addr).sa_family as i32 };
                if family == libc::AF_INET {
                    let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    entry.addresses.push(InterfaceAddress {
                        addr: IpAddr::V4(ip),
                        prefix_len: 32,
                        is_temporary: false,
                        is_deprecated: false,
                        is_tentative: false,
                    });
                } else if family == libc::AF_INET6 {
                    let sin6 = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in6) };
                    let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
                    let flags = if sock6 >= 0 {
                        query_in6_flags(sock6, &name, sin6)
                    } else {
                        0
                    };
                    entry.addresses.push(InterfaceAddress {
                        addr: IpAddr::V6(ip),
                        prefix_len: 64,
                        is_temporary: (flags & IN6_IFF_TEMPORARY) != 0,
                        is_deprecated: (flags & IN6_IFF_DEPRECATED) != 0,
                        is_tentative: (flags & IN6_IFF_TENTATIVE) != 0,
                    });
                }
            }
        }
        cur = ifa.ifa_next;
    }

    if sock6 >= 0 {
        unsafe { libc::close(sock6) };
    }
    unsafe { libc::freeifaddrs(ifap) };

    Ok(map.into_values().collect())
}

fn query_in6_flags(sock: libc::c_int, name: &str, sin6: &libc::sockaddr_in6) -> i32 {
    let mut req: In6IfreqFlags = unsafe { std::mem::zeroed() };
    let bytes = name.as_bytes();
    let copy_len = bytes.len().min(libc::IFNAMSIZ - 1);
    for (i, &b) in bytes[..copy_len].iter().enumerate() {
        req.ifr_name[i] = b as libc::c_char;
    }
    req.ifr_ifru_addr = *sin6;

    let rc = unsafe { libc::ioctl(sock, SIOCGIFAFLAG_IN6, &mut req) };
    if rc == 0 {
        let flags_ptr = (&req.ifr_ifru_addr as *const libc::sockaddr_in6) as *const i32;
        unsafe { *flags_ptr }
    } else {
        0
    }
}
