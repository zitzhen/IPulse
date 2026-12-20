use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::ffi::OsStringExt;

use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    IfOperStatusUp,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, IpDadStatePreferred, IpSuffixOriginRandom, SOCKADDR_IN,
    SOCKADDR_IN6,
};

use crate::error::{IpulseError, Result};
use crate::ip::{InterfaceAddress, NetworkInterfaceInfo};

pub fn list_interfaces() -> Result<Vec<NetworkInterfaceInfo>> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf_len: u32 = 16 * 1024;
    let mut buf = vec![0u8; buf_len as usize];

    let mut status = unsafe {
        GetAdaptersAddresses(
            AF_UNSPEC as u32,
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut buf_len,
        )
    };

    if status == ERROR_BUFFER_OVERFLOW {
        buf.resize(buf_len as usize, 0);
        status = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut buf_len,
            )
        };
    }

    if status != ERROR_SUCCESS {
        return Err(IpulseError::IpDetection(format!(
            "GetAdaptersAddresses failed with error code {status}"
        )));
    }

    let mut result = Vec::new();
    let mut current = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;

    while !current.is_null() {
        let adapter = unsafe { &*current };
        let name = wide_ptr_to_string(adapter.FriendlyName);
        let is_up = adapter.OperStatus == IfOperStatusUp;
        let is_loopback = adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK;

        let mut addresses = Vec::new();
        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            let ua = unsafe { &*unicast };
            let sa = ua.Address.lpSockaddr;
            if !sa.is_null() {
                let family = unsafe { (*sa).sa_family };
                let addr = if family == AF_INET {
                    let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                    let bytes = unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes();
                    Some(IpAddr::V4(Ipv4Addr::from(bytes)))
                } else if family == AF_INET6 {
                    let sin6 = unsafe { &*(sa as *const SOCKADDR_IN6) };
                    let bytes = unsafe { sin6.sin6_addr.u.Byte };
                    Some(IpAddr::V6(Ipv6Addr::from(bytes)))
                } else {
                    None
                };

                if let Some(ip) = addr {
                    let is_temporary = ip.is_ipv6() && ua.SuffixOrigin == IpSuffixOriginRandom;
                    let is_deprecated = ip.is_ipv6() && ua.PreferredLifetime == 0;
                    let is_tentative = ip.is_ipv6() && ua.DadState != IpDadStatePreferred;
                    addresses.push(InterfaceAddress {
                        addr: ip,
                        prefix_len: ua.OnLinkPrefixLength,
                        is_temporary,
                        is_deprecated,
                        is_tentative,
                    });
                }
            }
            unicast = ua.Next;
        }

        result.push(NetworkInterfaceInfo {
            name,
            is_up,
            is_loopback,
            addresses,
        });
        current = adapter.Next;
    }

    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        OsString::from_wide(slice).to_string_lossy().into_owned()
    }
}
