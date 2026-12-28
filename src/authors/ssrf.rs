use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{redirect::Policy, Client, Response};
use url::Url;

pub const MAX_EXTERNAL_REDIRECTS: usize = 5;
pub const DNS_TIMEOUT_SECS: u64 = 4;
pub const CONNECT_TIMEOUT_SECS: u64 = 5;
pub const EXTERNAL_REQUEST_TIMEOUT_SECS: u64 = 12;
pub const FETCH_OVERALL_TIMEOUT_SECS: u64 = 20;
pub const MAX_HTML_RESPONSE_BYTES: usize = 2 * 1024 * 1024; // 2 MiB hard cap

pub const DESKTOP_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Check whether an IP address is non-public and must never be contacted.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => is_blocked_v6(v6),
    }
}

fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 0 // "this host on this network" 0.0.0.0/8
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        // CGNAT 100.64.0.0/10
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        // IETF protocol assignments 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // Documentation ranges
        || (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
        // 6to4 relay anycast 192.88.99.0/24
        || (o[0] == 192 && o[1] == 88 && o[2] == 99)
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // Class E reserved / future use 240.0.0.0/4
        || o[0] >= 240
}

/// Strict IPv6 allowlist: permit ONLY global unicast (`2000::/3`), explicitly rejecting
/// embedded-IPv4, NAT64, Teredo, 6to4, documentation, benchmarking, ORCHID, and mapped ranges.
fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_v4(mapped);
    }
    let segs = ip.segments();
    let is_global_unicast = (segs[0] & 0xe000) == 0x2000;
    if !is_global_unicast {
        return true;
    }
    // Reject special-purpose ranges inside 2000::/3
    let is_teredo = segs[0] == 0x2001 && segs[1] == 0x0000; // 2001::/32
    let is_benchmarking = segs[0] == 0x2001 && segs[1] == 0x0002 && segs[2] == 0x0000; // 2001:2::/48
    let is_orchid = segs[0] == 0x2001 && (segs[1] & 0xfff0) == 0x0010; // 2001:10::/28
    let is_orchid2 = segs[0] == 0x2001 && (segs[1] & 0xfff0) == 0x0020; // 2001:20::/28
    let is_doc_v6 = segs[0] == 0x2001 && segs[1] == 0x0db8; // 2001:db8::/32
    let is_6to4 = segs[0] == 0x2002; // 2002::/16
    let is_doc_3fff = segs[0] == 0x3fff && (segs[1] & 0xf000) == 0x0000; // 3fff::/20 (RFC 9637)

    is_teredo || is_benchmarking || is_orchid || is_orchid2 || is_doc_v6 || is_6to4 || is_doc_3fff
}

/// Normalize a hostname by stripping trailing dots and lowercasing.
pub fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_end_matches('.')
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase()
}

/// Strictly validate an external HTTP/HTTPS URL against SSRF rules.
pub fn validate_external_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|_| "Invalid URL".to_string())?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "https" | "http") {
        return Err("Unsupported URL scheme".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URLs with embedded credentials are blocked".to_string());
    }
    // Restrict ports to standard web ports only (block :9999 Portainer, :8080, :2375, :6379, etc.)
    match (scheme, parsed.port()) {
        ("https", None | Some(443)) | ("http", None | Some(80)) => {}
        _ => return Err("Non-standard port blocked".to_string()),
    }

    let raw_host = parsed
        .host_str()
        .ok_or_else(|| "URL is missing a hostname".to_string())?;
    let host = normalize_host(raw_host);

    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".localdomain")
        || host.ends_with(".internal")
        || host.ends_with(".home.arpa")
        || host.ends_with(".arpa")
        || host == "metadata.google.internal"
        || host == "metadata"
    {
        return Err("Blocked internal hostname".to_string());
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("Blocked non-public IP address".to_string());
        }
    } else if !host.contains('.') {
        // Reject single-label Docker/service hostnames like `portainer`, `traefik`, `db`, `redis`.
        return Err("Blocked single-label internal hostname".to_string());
    }

    Ok(parsed)
}

/// Custom DNS resolver pinned directly into `reqwest` to eliminate DNS-rebinding TOCTOU races.
/// Every returned address is validated against `is_blocked_ip()`; if ANY resolved address is
/// non-public, the entire resolution fails before a socket connection is attempted.
#[derive(Debug, Default)]
struct SafeDnsResolver;

impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = normalize_host(name.as_str());
        Box::pin(async move {
            if let Ok(ip) = host.parse::<IpAddr>() {
                if is_blocked_ip(ip) {
                    tracing::warn!(host = %host, ip = %ip, "blocked non-public IP literal in safe DNS resolver");
                    return Err(Box::new(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "Blocked non-public IP address",
                    ))
                        as Box<dyn std::error::Error + Send + Sync>);
                }
                let addrs: Addrs = Box::new(std::iter::once(SocketAddr::new(ip, 0)));
                return Ok(addrs);
            }

            if host.is_empty()
                || !host.contains('.')
                || host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".localdomain")
                || host.ends_with(".internal")
                || host.ends_with(".home.arpa")
                || host.ends_with(".arpa")
            {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Blocked internal hostname",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }

            let lookup = tokio::time::timeout(
                Duration::from_secs(DNS_TIMEOUT_SECS),
                tokio::net::lookup_host((host.as_str(), 0)),
            )
            .await
            .map_err(|_| {
                tracing::warn!(host = %host, "DNS lookup timed out");
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "DNS lookup timed out",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?
            .map_err(|e| {
                tracing::warn!(host = %host, error = %e, "DNS resolution failed");
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "DNS lookup failed",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?;

            let mut validated = Vec::new();
            for addr in lookup {
                if is_blocked_ip(addr.ip()) {
                    tracing::warn!(host = %host, ip = %addr.ip(), "host resolved to blocked IP");
                    return Err(Box::new(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "Blocked non-public destination",
                    ))
                        as Box<dyn std::error::Error + Send + Sync>);
                }
                validated.push(addr);
            }
            if validated.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "DNS lookup returned no addresses",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let addrs: Addrs = Box::new(validated.into_iter());
            Ok(addrs)
        })
    }
}

/// Build an SSRF-safe `reqwest::Client`:
/// - Custom `SafeDnsResolver` pinned inside the connector (eliminates DNS-rebinding TOCTOU)
/// - `.no_proxy()` so env proxy variables cannot bypass DNS/IP checks
/// - Redirects disabled (each hop is validated manually)
/// - Bounded connect & request timeouts
pub fn build_safe_client() -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(SafeDnsResolver))
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(EXTERNAL_REQUEST_TIMEOUT_SECS))
        .redirect(Policy::none())
        .user_agent(DESKTOP_UA)
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

/// Strip query strings and fragments before logging URLs to prevent leaking tokens.
pub fn redact_url_for_log(url: &Url) -> String {
    match url.host_str() {
        Some(h) => format!("{}://{}{}", url.scheme(), h, url.path()),
        None => "[invalid-url]".to_string(),
    }
}

pub struct ConditionalFetchResult {
    pub status: u16,
    pub final_url: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub retry_after_secs: Option<u64>,
    pub body: String,
}

/// Fetch a URL safely across up to `MAX_EXTERNAL_REDIRECTS` hops with an overall deadline,
/// optional conditional GET headers (`If-None-Match` / `If-Modified-Since`),
/// HTTPS → HTTP downgrade protection, host allowlist enforcement, strict `Content-Type`
/// validation (rejecting missing MIME on `200 OK`), and capped body reads.
pub async fn fetch_conditional_safe_with_policy<F>(
    client: &Client,
    initial_url: &str,
    max_bytes: usize,
    if_none_match: Option<&str>,
    if_modified_since: Option<&str>,
    allowed_host: Option<F>,
) -> Result<ConditionalFetchResult, String>
where
    F: Fn(&str) -> bool,
{
    tokio::time::timeout(Duration::from_secs(FETCH_OVERALL_TIMEOUT_SECS), async move {
        let mut current = validate_external_url(initial_url)?;
        if let Some(ref check) = allowed_host {
            let h = normalize_host(current.host_str().unwrap_or(""));
            if !check(&h) {
                return Err("Destination host is not allowed".to_string());
            }
        }
        let mut saw_https = current.scheme() == "https";

        for _hop in 0..=MAX_EXTERNAL_REDIRECTS {
            let mut req = client
                .get(current.clone())
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Accept-Encoding", "identity");
            if let Some(etag) = if_none_match {
                req = req.header(reqwest::header::IF_NONE_MATCH, etag);
            }
            if let Some(lm) = if_modified_since {
                req = req.header(reqwest::header::IF_MODIFIED_SINCE, lm);
            }

            let resp: Response = req.send().await.map_err(|e| {
                tracing::warn!(url = %redact_url_for_log(&current), error = %e, "safe external fetch failed");
                if e.is_timeout() {
                    "Request timed out".to_string()
                } else if e.is_connect() {
                    "Connection blocked or failed".to_string()
                } else {
                    "Request failed".to_string()
                }
            })?;

            let code = resp.status().as_u16();
            if matches!(code, 301 | 302 | 303 | 307 | 308) {
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| "Redirect response missing Location header".to_string())?;
                let next = current
                    .join(loc)
                    .map_err(|_| "Invalid redirect Location URL".to_string())?;
                let validated = validate_external_url(next.as_str())?;
                if saw_https && validated.scheme() == "http" {
                    return Err("Blocked HTTPS-to-HTTP redirect downgrade".to_string());
                }
                if let Some(ref check) = allowed_host {
                    let h = normalize_host(validated.host_str().unwrap_or(""));
                    if !check(&h) {
                        return Err("Redirect to disallowed host blocked".to_string());
                    }
                }
                saw_https |= validated.scheme() == "https";
                current = validated;
                continue;
            }

            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let last_modified = resp
                .headers()
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(ToString::to_string);
            let retry_after_secs = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|s| s.min(300));

            if code == 304 {
                return Ok(ConditionalFetchResult {
                    status: 304,
                    final_url: current.to_string(),
                    etag,
                    last_modified,
                    retry_after_secs,
                    body: String::new(),
                });
            }

            if !is_allowed_content_type(&resp, code) {
                return Err("Unsupported response content type".to_string());
            }

            let body = read_body_capped(resp, max_bytes).await?;
            return Ok(ConditionalFetchResult {
                status: code,
                final_url: current.to_string(),
                etag,
                last_modified,
                retry_after_secs,
                body,
            });
        }

        Err("Exceeded maximum redirect count".to_string())
    })
    .await
    .map_err(|_| "Request timed out".to_string())?
}

/// Fetch a URL safely across up to `MAX_EXTERNAL_REDIRECTS` hops with an overall deadline,
/// disallowing HTTPS → HTTP downgrades, enforcing an optional host allowlist predicate,
/// checking `Content-Type`, disabling automatic compression negotiation, and capping body bytes.
/// Returns sanitized user-facing error strings (never internal IPs or raw resolver errors).
pub async fn fetch_text_safe_with_policy<F>(
    client: &Client,
    initial_url: &str,
    max_bytes: usize,
    allowed_host: Option<F>,
) -> Result<(u16, String, String), String>
where
    F: Fn(&str) -> bool,
{
    let res = fetch_conditional_safe_with_policy(
        client,
        initial_url,
        max_bytes,
        None,
        None,
        allowed_host,
    )
    .await?;
    Ok((res.status, res.final_url, res.body))
}

fn is_allowed_content_type(resp: &Response, status_code: u16) -> bool {
    let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    else {
        // Missing Content-Type is accepted only for minimal error pages (4xx/5xx), NOT 200 OK.
        return status_code >= 400;
    };
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.is_empty() {
        return status_code >= 400;
    }
    matches!(
        mime.as_str(),
        "text/html" | "application/xhtml+xml" | "text/plain" | "application/json"
    )
}

async fn read_body_capped(mut resp: Response, max_bytes: usize) -> Result<String, String> {
    if let Some(cl) = resp.content_length() {
        if cl > max_bytes as u64 {
            return Err("Response exceeded maximum allowed size".to_string());
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        tracing::warn!(error = %e, "error reading external response body");
        "Error reading response body".to_string()
    })? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err("Response exceeded maximum allowed size".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8(buf).unwrap_or_else(|e| {
        let mut s = String::from_utf8_lossy(e.as_bytes()).into_owned();
        if s.len() > max_bytes {
            let mut end = max_bytes;
            while !s.is_char_boundary(end) {
                end = end.saturating_sub(1);
            }
            s.truncate(end);
        }
        s
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ssrf_targets_ipv6_transition_ports_and_internal_hosts() {
        let blocked = [
            "http://127.0.0.1/secret",
            "http://127.0.0.1:8080/secret",
            "http://127.1/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://0.0.0.1/",
            "http://192.0.0.1/",
            "http://192.88.99.1/",
            "http://240.0.0.1/",
            "http://localhost/admin",
            "http://portainer/",
            "http://traefik/",
            "http://db/",
            "http://foo.home.arpa/",
            "http://foo.localdomain/",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://100.64.0.1/",
            "http://172.16.0.5/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://[::127.0.0.1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:169.254.169.254]/",
            "http://[64:ff9b::169.254.169.254]/",
            "http://[64:ff9b:1::1]/",
            "http://[2002:7f00:1::]/",
            "http://[2001::1]/",
            "http://[2001:db8::1]/",
            "http://[3fff::1]/",
            "http://[fc00::1]/",
            "http://[fe80::1]/",
            "http://[fec0::1]/",
            "http://[100::1]/",
            "https://linktr.ee:9999/foo",
            "https://linktr.ee:8080/foo",
            "http://linktr.ee:443/foo",
            "file:///etc/passwd",
            "https://user:pass@linktr.ee/foo",
            "http://metadata.google.internal/",
        ];
        for url in blocked {
            assert!(
                validate_external_url(url).is_err(),
                "expected blocked: {url}"
            );
        }
        assert!(validate_external_url("https://linktr.ee/tiktok").is_ok());
        assert!(validate_external_url("https://linktr.ee./tiktok").is_ok());
        assert!(validate_external_url("https://boxd.it/xkLN").is_ok());
        assert!(validate_external_url("http://example.org/page").is_ok());
        assert!(!is_blocked_ip("2606:4700:4700::1111".parse().unwrap()));
        assert!(!is_blocked_ip("93.184.216.34".parse().unwrap()));
    }
}
