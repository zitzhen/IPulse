pub mod interface;
pub mod public;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::config::{IpDetectionMode, IpStackConfig};
use crate::error::{IpulseError, Result};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum IpSourceKind {
    Interface {
        name: String,
        flags: Vec<String>,
    },
    Public {
        endpoint: String,
        fallback_from_interface: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedIp {
    pub addr: IpAddr,
    pub source: IpSourceKind,
    pub detected_at: DateTime<Utc>,
    pub rtt_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub addr: IpAddr,
    pub prefix_len: u8,
    pub is_temporary: bool,
    pub is_deprecated: bool,
    pub is_tentative: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub is_up: bool,
    pub is_loopback: bool,
    pub addresses: Vec<InterfaceAddress>,
}

/// Dual-stack IP detector supporting NIC-first discovery and proxy-free public HTTP fallback.
#[derive(Clone)]
pub struct IpDetector {
    v4_client: reqwest::Client,
    v6_client: reqwest::Client,
}

impl IpDetector {
    pub fn new() -> Result<Self> {
        let timeout = Duration::from_secs(8);
        let user_agent = format!("IPulse/{}", env!("CARGO_PKG_VERSION"));

        let v4_client = reqwest::Client::builder()
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .no_proxy()
            .timeout(timeout)
            .user_agent(&user_agent)
            .build()?;

        let v6_client = reqwest::Client::builder()
            .local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED))
            .no_proxy()
            .timeout(timeout)
            .user_agent(&user_agent)
            .build()?;

        Ok(Self {
            v4_client,
            v6_client,
        })
    }

    /// Enumerate OS network interfaces and address metadata (including IPv6 flags).
    pub async fn list_interfaces(&self) -> Result<Vec<NetworkInterfaceInfo>> {
        interface::list_interfaces().await
    }

    /// Detect the current public IPv4 address using the configured strategy.
    pub async fn detect_v4(&self, cfg: &IpStackConfig) -> Result<DetectedIp> {
        self.detect_stack(cfg, false).await
    }

    /// Detect the current public IPv6 address using the configured strategy.
    pub async fn detect_v6(&self, cfg: &IpStackConfig) -> Result<DetectedIp> {
        self.detect_stack(cfg, true).await
    }

    async fn detect_stack(&self, cfg: &IpStackConfig, is_v6: bool) -> Result<DetectedIp> {
        let label = if is_v6 { "IPv6" } else { "IPv4" };
        let mut fell_back = false;

        if cfg.mode == IpDetectionMode::Interface {
            match self.list_interfaces().await {
                Ok(ifaces) => {
                    if let Some((addr, iface_name, flags)) =
                        select_best_interface_ip(&ifaces, cfg, is_v6)
                    {
                        debug!(stack = label, %addr, iface = %iface_name, "detected public IP from NIC");
                        return Ok(DetectedIp {
                            addr,
                            source: IpSourceKind::Interface {
                                name: iface_name,
                                flags,
                            },
                            detected_at: Utc::now(),
                            rtt_ms: None,
                        });
                    }
                    if !cfg.fallback_to_public {
                        return Err(IpulseError::IpDetection(format!(
                            "no public {label} address found on network interfaces and public fallback is disabled"
                        )));
                    }
                    fell_back = true;
                    debug!(
                        stack = label,
                        "no public address on local interfaces; falling back to public HTTP probe"
                    );
                }
                Err(err) => {
                    if !cfg.fallback_to_public {
                        return Err(err);
                    }
                    fell_back = true;
                    warn!(stack = label, error = %err, "NIC inspection failed; falling back to public HTTP probe");
                }
            }
        }

        let client = if is_v6 {
            &self.v6_client
        } else {
            &self.v4_client
        };
        let (addr, endpoint, rtt_ms) =
            public::probe_public_ip(client, &cfg.endpoints, is_v6).await?;
        Ok(DetectedIp {
            addr,
            source: IpSourceKind::Public {
                endpoint,
                fallback_from_interface: fell_back,
            },
            detected_at: Utc::now(),
            rtt_ms: Some(rtt_ms),
        })
    }
}

/// Returns true if an IPv4 address is globally routable (excludes private, CGNAT, loopback, link-local, etc.).
pub fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19);
    let is_ietf_protocol = octets[0] == 192 && octets[1] == 0 && octets[2] == 0;
    let is_reserved = octets[0] >= 240;

    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_broadcast()
        && !ip.is_multicast()
        && !ip.is_unspecified()
        && octets[0] != 0
        && !is_cgnat
        && !is_benchmark
        && !is_ietf_protocol
        && !is_reserved
}

/// Returns true if an IPv6 address is a Global Unicast Address (`2000::/3`).
pub fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    let is_global_unicast = (seg0 & 0xe000) == 0x2000;
    let is_doc = seg0 == 0x2001 && ip.segments()[1] == 0x0db8;
    is_global_unicast && !is_doc && !ip.is_loopback() && !ip.is_multicast() && !ip.is_unspecified()
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_virtual_interface_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "lo",
        "docker",
        "veth",
        "br-",
        "virbr",
        "cni",
        "flannel",
        "cali",
        "kube",
        "podman",
        "tun",
        "tap",
        "utun",
        "wg",
        "tailscale",
        "zt",
        "vmnet",
        "vboxnet",
    ];
    PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Select the best matching public IP address from discovered network interfaces.
pub fn select_best_interface_ip(
    interfaces: &[NetworkInterfaceInfo],
    cfg: &IpStackConfig,
    is_v6: bool,
) -> Option<(IpAddr, String, Vec<String>)> {
    let pinned = cfg
        .interface
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut candidates: Vec<(u8, IpAddr, String, Vec<String>)> = Vec::new();

    for iface in interfaces {
        if !iface.is_up || iface.is_loopback {
            continue;
        }
        if let Some(target) = pinned
            && iface.name != target
        {
            continue;
        }

        let virtual_penalty: u8 = if pinned.is_none() && is_virtual_interface_name(&iface.name) {
            10
        } else {
            0
        };

        for entry in &iface.addresses {
            let matches_family = match entry.addr {
                IpAddr::V4(v4) => !is_v6 && is_public_ipv4(v4),
                IpAddr::V6(v6) => is_v6 && is_public_ipv6(v6),
            };
            if !matches_family {
                continue;
            }
            if entry.is_tentative || entry.is_deprecated {
                continue;
            }
            if is_v6 && cfg.ignore_temporary && entry.is_temporary {
                continue;
            }

            let temp_penalty: u8 = if entry.is_temporary { 5 } else { 0 };
            let mut flags = Vec::new();
            if is_v6 {
                flags.push("GUA".to_string());
                if !entry.is_temporary {
                    flags.push("!TEMP".to_string());
                } else {
                    flags.push("TEMP".to_string());
                }
                if !entry.is_deprecated {
                    flags.push("!DEPRECATED".to_string());
                }
            } else {
                flags.push("PUBLIC".to_string());
            }

            candidates.push((
                virtual_penalty + temp_penalty,
                entry.addr,
                iface.name.clone(),
                flags,
            ));
        }
    }

    candidates.sort_by_key(|(score, addr, name, _)| (*score, name.clone(), *addr));
    candidates
        .into_iter()
        .next()
        .map(|(_, addr, name, flags)| (addr, name, flags))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_ipv4_filtering_excludes_private_and_cgnat() {
        assert!(!is_public_ipv4(Ipv4Addr::new(10, 0, 0, 1)));
        assert!(!is_public_ipv4(Ipv4Addr::new(172, 16, 5, 4)));
        assert!(!is_public_ipv4(Ipv4Addr::new(192, 168, 1, 10)));
        assert!(!is_public_ipv4(Ipv4Addr::new(100, 64, 1, 1)));
        assert!(!is_public_ipv4(Ipv4Addr::new(100, 127, 255, 254)));
        assert!(!is_public_ipv4(Ipv4Addr::new(127, 0, 0, 1)));
        assert!(!is_public_ipv4(Ipv4Addr::new(169, 254, 1, 2)));
        assert!(is_public_ipv4(Ipv4Addr::new(1, 1, 1, 1)));
        assert!(is_public_ipv4(Ipv4Addr::new(203, 0, 113, 42)));
    }

    #[test]
    fn public_ipv6_filtering_accepts_gua_and_rejects_ula_link_local() {
        assert!(is_public_ipv6("240e:3b1:24a0::1a4f".parse().unwrap()));
        assert!(is_public_ipv6("2606:4700:4700::1111".parse().unwrap()));
        assert!(!is_public_ipv6("fe80::1".parse().unwrap()));
        assert!(!is_public_ipv6("fd00::1".parse().unwrap()));
        assert!(!is_public_ipv6("fc00::1".parse().unwrap()));
        assert!(!is_public_ipv6("::1".parse().unwrap()));
        assert!(!is_public_ipv6("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn interface_selector_skips_temporary_and_deprecated_ipv6() {
        let ifaces = vec![
            NetworkInterfaceInfo {
                name: "docker0".into(),
                is_up: true,
                is_loopback: false,
                addresses: vec![InterfaceAddress {
                    addr: "240e:3b1:9999::1".parse().unwrap(),
                    prefix_len: 64,
                    is_temporary: false,
                    is_deprecated: false,
                    is_tentative: false,
                }],
            },
            NetworkInterfaceInfo {
                name: "eth0".into(),
                is_up: true,
                is_loopback: false,
                addresses: vec![
                    InterfaceAddress {
                        addr: "240e:3b1:24a0::aaaa".parse().unwrap(),
                        prefix_len: 64,
                        is_temporary: true,
                        is_deprecated: false,
                        is_tentative: false,
                    },
                    InterfaceAddress {
                        addr: "240e:3b1:24a0::bbbb".parse().unwrap(),
                        prefix_len: 64,
                        is_temporary: false,
                        is_deprecated: true,
                        is_tentative: false,
                    },
                    InterfaceAddress {
                        addr: "240e:3b1:24a0::1a4f".parse().unwrap(),
                        prefix_len: 64,
                        is_temporary: false,
                        is_deprecated: false,
                        is_tentative: false,
                    },
                ],
            },
        ];

        let cfg = IpStackConfig::default_v6();
        let selected = select_best_interface_ip(&ifaces, &cfg, true).expect("should find GUA");
        assert_eq!(selected.0, "240e:3b1:24a0::1a4f".parse::<IpAddr>().unwrap());
        assert_eq!(selected.1, "eth0");
    }
}
