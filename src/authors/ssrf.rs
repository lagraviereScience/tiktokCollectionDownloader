use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use reqwest::{redirect::Policy, Client, Response};
use url::Url;

pub const MAX_EXTERNAL_REDIRECTS: usize = 5;
pub const EXTERNAL_REQUEST_TIMEOUT_SECS: u64 = 12;
pub const MAX_HTML_RESPONSE_BYTES: usize = 2 * 1024 * 1024; // 2 MiB hard cap

pub const DESKTOP_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Check whether an IP address is non-public (loopback, private, link-local, metadata, unspecified, multicast).
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => is_blocked_v6(v6),
    }
}

fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        // CGNAT 100.64.0.0/10
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // Documentation ranges
        || (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
}

fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_v4(mapped);
    }
    let segs = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Unique local fc00::/7
        || (segs[0] & 0xfe00) == 0xfc00
        // Link-local fe80::/10
        || (segs[0] & 0xffc0) == 0xfe80
        // Documentation 2001:db8::/32
        || (segs[0] == 0x2001 && segs[1] == 0x0db8)
}

/// Strictly validate an external HTTP/HTTPS URL against SSRF rules.
pub fn validate_external_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|_| "Invalid URL".to_string())?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!("Unsupported URL scheme '{}'", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URLs with embedded credentials are blocked".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL is missing a hostname".to_string())?
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "metadata.google.internal"
        || host == "metadata"
    {
        return Err(format!("Blocked internal hostname '{host}'"));
    }

    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(format!("Blocked non-public IP address '{ip}'"));
        }
    }

    Ok(parsed)
}

/// Resolve hostname and verify every returned IP is publicly routable.
pub async fn ensure_public_host(url: &Url) -> Result<(), String> {
    let host = url
        .host_str()
        .ok_or_else(|| "Missing hostname".to_string())?
        .trim_matches(|c| c == '[' || c == ']');
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if is_blocked_ip(ip) {
            Err(format!("Blocked non-public IP '{ip}'"))
        } else {
            Ok(())
        };
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("DNS resolution failed for '{host}': {e}"))?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if is_blocked_ip(addr.ip()) {
            return Err(format!("Host '{host}' resolved to blocked IP '{}'", addr.ip()));
        }
    }
    if !saw_any {
        return Err(format!("Host '{host}' resolved to no addresses"));
    }
    Ok(())
}

/// Build an SSRF-safe reqwest client with redirects disabled (we validate each hop manually).
pub fn build_safe_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(EXTERNAL_REQUEST_TIMEOUT_SECS))
        .redirect(Policy::none())
        .user_agent(DESKTOP_UA)
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

/// Fetch a URL safely across up to `MAX_EXTERNAL_REDIRECTS` hops, validating every redirect target
/// and DNS resolution before requesting it, and capping response body size at `max_bytes`.
pub async fn fetch_text_safe(
    client: &Client,
    initial_url: &str,
    max_bytes: usize,
) -> Result<(u16, String, String), String> {
    let mut current = validate_external_url(initial_url)?;

    for _hop in 0..=MAX_EXTERNAL_REDIRECTS {
        ensure_public_host(&current).await?;
        let resp: Response = client
            .get(current.clone())
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
            .map_err(|e| format!("Request failed: {e}"))?;

        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect response missing Location header".to_string())?;
            let next = current
                .join(loc)
                .map_err(|_| "Invalid redirect Location URL".to_string())?;
            current = validate_external_url(next.as_str())?;
            continue;
        }

        let body = read_body_capped(resp, max_bytes).await?;
        return Ok((status.as_u16(), current.to_string(), body));
    }

    Err("Exceeded maximum redirect count".to_string())
}

async fn read_body_capped(mut resp: Response, max_bytes: usize) -> Result<String, String> {
    if let Some(cl) = resp.content_length() {
        if cl as usize > max_bytes {
            return Err("Response exceeded maximum allowed size".to_string());
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Error reading response body: {e}"))?
    {
        if buf.len() + chunk.len() > max_bytes {
            return Err("Response exceeded maximum allowed size".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ssrf_targets_and_allows_public_https() {
        assert!(validate_external_url("http://127.0.0.1:8080/secret").is_err());
        assert!(validate_external_url("http://localhost/admin").is_err());
        assert!(validate_external_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_external_url("http://10.0.0.1/").is_err());
        assert!(validate_external_url("http://192.168.1.1/").is_err());
        assert!(validate_external_url("http://[::1]/").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("https://user:pass@linktr.ee/foo").is_err());
        assert!(validate_external_url("http://metadata.google.internal/").is_err());
        assert!(validate_external_url("https://linktr.ee/tiktok").is_ok());
        assert!(validate_external_url("https://boxd.it/xkLN").is_ok());
    }
}
