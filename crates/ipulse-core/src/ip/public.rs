use std::net::IpAddr;
use std::time::Instant;

use tracing::debug;

use crate::error::{IpulseError, Result};
use crate::ip::is_public_ip;

/// Probe public IP address across configured HTTP endpoints in order.
pub async fn probe_public_ip(
    client: &reqwest::Client,
    endpoints: &[String],
    expect_v6: bool,
) -> Result<(IpAddr, String, u64)> {
    let label = if expect_v6 { "IPv6" } else { "IPv4" };
    if endpoints.is_empty() {
        return Err(IpulseError::IpDetection(format!(
            "no public {label} probe endpoints configured"
        )));
    }

    let mut errors = Vec::new();
    for endpoint in endpoints {
        let start = Instant::now();
        match client.get(endpoint).send().await {
            Ok(resp) => {
                if !resp.status().is_success() {
                    errors.push(format!("{endpoint}: HTTP {}", resp.status()));
                    continue;
                }
                match resp.text().await {
                    Ok(body) => {
                        let rtt_ms = start.elapsed().as_millis() as u64;
                        if let Some(ip) = parse_ip_response(&body) {
                            let family_ok = (expect_v6 && ip.is_ipv6()) || (!expect_v6 && ip.is_ipv4());
                            if family_ok && is_public_ip(ip) {
                                debug!(%endpoint, %ip, rtt_ms, "public IP probe succeeded");
                                return Ok((ip, endpoint.clone(), rtt_ms));
                            }
                            errors.push(format!(
                                "{endpoint}: returned non-matching or non-public IP '{ip}'"
                            ));
                        } else {
                            errors.push(format!("{endpoint}: could not parse IP from response"));
                        }
                    }
                    Err(e) => errors.push(format!("{endpoint}: read body failed ({e})")),
                }
            }
            Err(e) => errors.push(format!("{endpoint}: {e}")),
        }
    }

    Err(IpulseError::IpDetection(format!(
        "all {label} probe endpoints failed: {}",
        errors.join("; ")
    )))
}

/// Parse an IP address from Cloudflare `/cdn-cgi/trace`, plain-text body, or JSON `{"ip": "..."}`.
pub fn parse_ip_response(body: &str) -> Option<IpAddr> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Plain IP string
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Some(ip);
    }

    // 2. Cloudflare trace format (`ip=203.0.113.42`)
    for line in trimmed.lines() {
        if let Some(val) = line.trim().strip_prefix("ip=")
            && let Ok(ip) = val.trim().parse::<IpAddr>()
        {
            return Some(ip);
        }
    }

    // 3. Simple JSON response (`{"ip": "203.0.113.42"}`)
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(s) = val.get("ip").and_then(|v| v.as_str())
        && let Ok(ip) = s.trim().parse::<IpAddr>()
    {
        return Some(ip);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cloudflare_trace_plain_and_json() {
        let trace = "fl=21f45\nh=1.1.1.1\nip=203.0.113.42\nts=1700000000.123\n";
        assert_eq!(
            parse_ip_response(trace),
            Some("203.0.113.42".parse().unwrap())
        );

        let v6_trace = "h=2606:4700:4700::1111\nip=240e:3b1:24a0::1a4f\n";
        assert_eq!(
            parse_ip_response(v6_trace),
            Some("240e:3b1:24a0::1a4f".parse().unwrap())
        );

        assert_eq!(
            parse_ip_response("  1.1.1.1 \n"),
            Some("1.1.1.1".parse().unwrap())
        );

        assert_eq!(
            parse_ip_response(r#"{"ip":"203.0.113.88"}"#),
            Some("203.0.113.88".parse().unwrap())
        );

        assert_eq!(parse_ip_response("<html>portal</html>"), None);
    }
}
