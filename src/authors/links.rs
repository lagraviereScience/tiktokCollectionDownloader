use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use url::Url;

use crate::authors::ssrf::{
    fetch_text_safe_with_policy, normalize_host, validate_external_url, MAX_HTML_RESPONSE_BYTES,
};
use crate::authors::{AuthorLink, LinkExtractionStatus};

const MAX_DIRECT_BIO_LINKS: usize = 30;
const MAX_AGGREGATOR_FETCHES_PER_AUTHOR: usize = 2;
const MAX_AGGREGATOR_LINKS_PER_PAGE: usize = 100;
const MAX_LINK_TITLE_CHARS: usize = 160;
const MAX_LINK_DESC_CHARS: usize = 240;

fn bio_url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"https?://[^\s<>"'\]]+"#).expect("valid static bio URL regex"))
}

fn next_data_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<script\b[^>]*\bid=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#)
            .expect("valid static __NEXT_DATA__ regex")
    })
}

fn anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*\bhref=["']([^"']+)["'][^>]*>(.*?)</a>"#)
            .expect("valid static anchor regex")
    })
}

fn html_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?s)<[^>]+>"#).expect("valid static HTML tag regex"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkAggregator {
    Linktree,
    Beacons,
    Biosite,
    Carrd,
}

impl LinkAggregator {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Linktree => "linktree",
            Self::Beacons => "beacons",
            Self::Biosite => "biosite",
            Self::Carrd => "carrd",
        }
    }

    pub fn matches_host(&self, raw_host: &str) -> bool {
        let host = normalize_host(raw_host);
        match self {
            Self::Linktree => host == "linktr.ee" || host == "www.linktr.ee",
            Self::Beacons => host == "beacons.ai" || host == "www.beacons.ai",
            Self::Biosite => host == "bio.site" || host == "www.bio.site",
            Self::Carrd => host.ends_with(".carrd.co"),
        }
    }
}

#[derive(Debug, Clone)]
enum ExpandError {
    Unavailable(String),
    Failed(String),
}

pub fn detect_link_aggregator(raw_url: &str) -> Option<LinkAggregator> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = normalize_host(parsed.host_str()?);
    if LinkAggregator::Linktree.matches_host(&host) {
        Some(LinkAggregator::Linktree)
    } else if LinkAggregator::Beacons.matches_host(&host) {
        Some(LinkAggregator::Beacons)
    } else if LinkAggregator::Biosite.matches_host(&host) {
        Some(LinkAggregator::Biosite)
    } else if LinkAggregator::Carrd.matches_host(&host) {
        Some(LinkAggregator::Carrd)
    } else {
        None
    }
}

/// Extract deduplicated HTTP/HTTPS URLs embedded directly inside biography text,
/// preserving balanced parentheses (e.g., Wikipedia links).
pub fn extract_urls_from_bio(bio: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for m in bio_url_re().find_iter(bio) {
        let mut s = m.as_str();
        while !s.is_empty() {
            let last = s.chars().last().unwrap();
            let trim_punct = matches!(last, '.' | ',' | ';' | ':' | '!' | '?');
            let unmatched_paren = last == ')'
                && s.chars().filter(|&c| c == ')').count()
                    > s.chars().filter(|&c| c == '(').count();
            if trim_punct || unmatched_paren {
                s = &s[..s.len() - last.len_utf8()];
            } else {
                break;
            }
        }
        if validate_external_url(s).is_ok() && seen.insert(s.to_string()) {
            out.push(s.to_string());
            if out.len() >= MAX_DIRECT_BIO_LINKS {
                break;
            }
        }
    }
    out
}

/// Build direct links from TikTok `bioLink.link` and URLs in `signature` bio text,
/// then expand recognized link aggregators (Linktree prioritized, plus Beacons/Bio.site/Carrd).
/// Richer aggregator titles/descriptions take precedence over bare domain entries.
/// Failures on external pages never erase the original link or fail the author snapshot.
pub async fn collect_author_links(
    client: &Client,
    bio: Option<&str>,
    bio_link: Option<&str>,
) -> Vec<AuthorLink> {
    let mut results = Vec::new();
    let mut url_index: HashMap<String, usize> = HashMap::new();
    let mut seed_urls: Vec<(String, String)> = Vec::new();
    let mut seen_seed = HashSet::new();

    if let Some(bl) = bio_link.map(str::trim).filter(|s| !s.is_empty()) {
        if validate_external_url(bl).is_ok() && seen_seed.insert(bl.to_string()) {
            seed_urls.push((bl.to_string(), "bio_link".to_string()));
        }
    }
    if let Some(text) = bio {
        for u in extract_urls_from_bio(text) {
            if seen_seed.insert(u.clone()) {
                seed_urls.push((u, "bio".to_string()));
            }
        }
    }

    let mut agg_fetches = 0usize;
    for (url, source) in seed_urls {
        let Some(agg) = detect_link_aggregator(&url) else {
            let label = readable_domain(&url).unwrap_or_else(|| url.clone());
            push_or_upgrade_link(
                &mut results,
                &mut url_index,
                AuthorLink {
                    title: label,
                    url,
                    description: None,
                    source,
                    status: LinkExtractionStatus::Available,
                    position: None,
                    note: None,
                },
            );
            continue;
        };

        if agg == LinkAggregator::Linktree {
            // Linktree extraction is performed ONCE via the paced, cached, singleflight
            // `crate::linktree::LinktreeFetcher` inside the worker pipeline.
            push_or_upgrade_link(
                &mut results,
                &mut url_index,
                AuthorLink {
                    title: "Linktree".to_string(),
                    url,
                    description: None,
                    source,
                    status: LinkExtractionStatus::NotApplicable,
                    position: None,
                    note: None,
                },
            );
            continue;
        }

        if agg_fetches >= MAX_AGGREGATOR_FETCHES_PER_AUTHOR {
            push_or_upgrade_link(
                &mut results,
                &mut url_index,
                AuthorLink {
                    title: format!("{} link page", agg_label(agg)),
                    url,
                    description: None,
                    source,
                    status: LinkExtractionStatus::NotApplicable,
                    position: None,
                    note: Some("Skipped automatic expansion (per-author limit).".to_string()),
                },
            );
            continue;
        }
        agg_fetches += 1;

        match expand_aggregator_page(client, &url, agg).await {
            Ok(extracted) if !extracted.is_empty() => {
                // Record placeholder first, insert deduplicated children, then update exact count!
                let parent_idx = results.len();
                push_or_upgrade_link(
                    &mut results,
                    &mut url_index,
                    AuthorLink {
                        title: agg_label(agg).to_string(),
                        url: url.clone(),
                        description: None,
                        source,
                        status: LinkExtractionStatus::Available,
                        position: None,
                        note: None,
                    },
                );
                let mut added_children = 0usize;
                for lnk in extracted {
                    if lnk.url == url {
                        continue;
                    }
                    let upgraded = push_or_upgrade_link(&mut results, &mut url_index, lnk);
                    if upgraded {
                        added_children += 1;
                    }
                }
                if let Some(parent) = results.get_mut(parent_idx) {
                    parent.title = if added_children > 0 {
                        format!(
                            "{} ({} link{})",
                            agg_label(agg),
                            added_children,
                            if added_children == 1 { "" } else { "s" }
                        )
                    } else {
                        agg_label(agg).to_string()
                    };
                }
            }
            Ok(_) => {
                push_or_upgrade_link(
                    &mut results,
                    &mut url_index,
                    AuthorLink {
                        title: agg_label(agg).to_string(),
                        url,
                        description: None,
                        source,
                        status: LinkExtractionStatus::NoLinksFound,
                        position: None,
                        note: Some("No public links were extracted from this page.".to_string()),
                    },
                );
            }
            Err(ExpandError::Unavailable(reason)) => {
                push_or_upgrade_link(
                    &mut results,
                    &mut url_index,
                    AuthorLink {
                        title: agg_label(agg).to_string(),
                        url,
                        description: None,
                        source,
                        status: LinkExtractionStatus::Unavailable,
                        position: None,
                        note: Some(reason),
                    },
                );
            }
            Err(ExpandError::Failed(reason)) => {
                push_or_upgrade_link(
                    &mut results,
                    &mut url_index,
                    AuthorLink {
                        title: agg_label(agg).to_string(),
                        url,
                        description: None,
                        source,
                        status: LinkExtractionStatus::Failed,
                        position: None,
                        note: Some(reason),
                    },
                );
            }
        }
    }

    for (idx, link) in results.iter_mut().enumerate() {
        link.position = Some(idx + 1);
    }
    results
}

/// Insert a new link or upgrade an existing plain bio/domain link with richer aggregator metadata.
fn push_or_upgrade_link(
    results: &mut Vec<AuthorLink>,
    url_index: &mut HashMap<String, usize>,
    incoming: AuthorLink,
) -> bool {
    if let Some(&idx) = url_index.get(&incoming.url) {
        let existing = &mut results[idx];
        let existing_is_bare = existing.source == "bio" && existing.description.is_none();
        let incoming_is_richer = incoming.source != "bio"
            && (incoming.description.is_some() || incoming.title != existing.title);
        if existing_is_bare && incoming_is_richer {
            existing.title = incoming.title;
            existing.description = incoming.description;
            existing.source = incoming.source;
            existing.status = incoming.status;
            existing.note = incoming.note;
            return true;
        }
        return false;
    }
    url_index.insert(incoming.url.clone(), results.len());
    results.push(incoming);
    true
}

/// Merge newly fetched links with previously archived links so a failed/unavailable retry
/// for an aggregator never destroys previously extracted child links.
pub fn merge_author_links(
    prev: &[AuthorLink],
    next: &[AuthorLink],
    fetch_succeeded: bool,
) -> Vec<AuthorLink> {
    if !fetch_succeeded {
        return prev.to_vec();
    }
    if next.is_empty() {
        return Vec::new();
    }
    let mut merged = next.to_vec();
    let failed_aggs: HashSet<&str> = next
        .iter()
        .filter(|l| {
            matches!(
                l.status,
                LinkExtractionStatus::Failed | LinkExtractionStatus::Unavailable
            )
        })
        .filter_map(|l| detect_link_aggregator(&l.url).map(|a| a.as_str()))
        .collect();

    if !failed_aggs.is_empty() {
        let mut seen: HashSet<String> = merged.iter().map(|l| l.url.clone()).collect();
        for old in prev {
            if old.status == LinkExtractionStatus::Available
                && failed_aggs.contains(old.source.as_str())
                && seen.insert(old.url.clone())
            {
                merged.push(old.clone());
            }
        }
    }
    for (idx, link) in merged.iter_mut().enumerate() {
        link.position = Some(idx + 1);
    }
    merged
}

fn agg_label(agg: LinkAggregator) -> &'static str {
    match agg {
        LinkAggregator::Linktree => "Linktree",
        LinkAggregator::Beacons => "Beacons",
        LinkAggregator::Biosite => "Bio.site",
        LinkAggregator::Carrd => "Carrd",
    }
}

fn readable_domain(raw_url: &str) -> Option<String> {
    Url::parse(raw_url).ok().and_then(|u| {
        u.host_str()
            .map(|h| normalize_host(h).trim_start_matches("www.").to_string())
    })
}

async fn expand_aggregator_page(
    client: &Client,
    url: &str,
    agg: LinkAggregator,
) -> Result<Vec<AuthorLink>, ExpandError> {
    let (status, final_url, html) = fetch_text_safe_with_policy(
        client,
        url,
        MAX_HTML_RESPONSE_BYTES,
        Some(move |h: &str| agg.matches_host(h)),
    )
    .await
    .map_err(ExpandError::Failed)?;

    if matches!(status, 403 | 404 | 410) {
        return Err(ExpandError::Unavailable(format!(
            "{} returned HTTP {status}",
            agg_label(agg)
        )));
    }
    if status >= 400 {
        return Err(ExpandError::Failed(format!(
            "{} returned HTTP {status}",
            agg_label(agg)
        )));
    }
    let links = match agg {
        LinkAggregator::Linktree => parse_linktree_html(&html, &final_url),
        LinkAggregator::Beacons | LinkAggregator::Biosite | LinkAggregator::Carrd => {
            parse_generic_aggregator_html(&html, &final_url, agg)
        }
    };
    Ok(links)
}

/// Parse Linktree `__NEXT_DATA__` JSON (preserving display order, title, URL, description).
/// Caps link count and title/description lengths; skips headers and inactive/locked links.
pub fn parse_linktree_html(html: &str, page_url: &str) -> Vec<AuthorLink> {
    for caps in next_data_re().captures_iter(html) {
        let json_body = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if json_body.is_empty() {
            continue;
        }
        let Ok(root) = serde_json::from_str::<Value>(json_body) else {
            continue;
        };
        let pp = root.get("props").and_then(|v| v.get("pageProps"));
        let arr = pp
            .and_then(|v| v.get("links"))
            .and_then(|v| v.as_array())
            .or_else(|| {
                pp.and_then(|v| v.get("account"))
                    .and_then(|a| a.get("links"))
                    .and_then(|v| v.as_array())
            });

        if let Some(items) = arr {
            let mut out = Vec::new();
            let mut seen = HashSet::new();
            for item in items {
                if out.len() >= MAX_AGGREGATOR_LINKS_PER_PAGE {
                    break;
                }
                let link_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if matches!(link_type, "HEADER" | "GROUP") {
                    continue;
                }
                if item.get("active").and_then(|v| v.as_bool()) == Some(false)
                    || item.get("enabled").and_then(|v| v.as_bool()) == Some(false)
                {
                    continue;
                }
                let Some(raw_url) = item.get("url").and_then(|v| v.as_str()).map(str::trim) else {
                    continue;
                };
                if raw_url.is_empty() || validate_external_url(raw_url).is_err() {
                    continue;
                }
                if !seen.insert(raw_url.to_string()) {
                    continue;
                }
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(|s| decode_html_entities(s.trim()))
                    .filter(|s| !s.is_empty())
                    .map(|s| s.chars().take(MAX_LINK_TITLE_CHARS).collect::<String>())
                    .or_else(|| readable_domain(raw_url))
                    .unwrap_or_else(|| raw_url.chars().take(MAX_LINK_TITLE_CHARS).collect());
                let description = item
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(|s| decode_html_entities(s.trim()))
                    .filter(|s| !s.is_empty())
                    .map(|s| s.chars().take(MAX_LINK_DESC_CHARS).collect::<String>());
                out.push(AuthorLink {
                    title,
                    url: raw_url.to_string(),
                    description,
                    source: "linktree".to_string(),
                    status: LinkExtractionStatus::Available,
                    position: Some(out.len() + 1),
                    note: None,
                });
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    parse_generic_aggregator_html(html, page_url, LinkAggregator::Linktree)
}

/// Parse public outbound `<a href="...">` links from Beacons, Bio.site, Carrd, or Linktree fallback.
/// Decodes HTML entities inside `href` before validation/dedup, strips `www.` on self-links.
pub fn parse_generic_aggregator_html(
    html: &str,
    page_url: &str,
    agg: LinkAggregator,
) -> Vec<AuthorLink> {
    let page_host = Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(normalize_host))
        .map(|h| h.trim_start_matches("www.").to_string())
        .unwrap_or_default();

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for caps in anchor_re().captures_iter(html) {
        let raw_href = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let href = decode_html_entities(raw_href);
        if href.is_empty() || validate_external_url(&href).is_err() {
            continue;
        }
        let Ok(parsed) = Url::parse(&href) else {
            continue;
        };
        let host = normalize_host(parsed.host_str().unwrap_or(""));
        let bare_host = host.trim_start_matches("www.");
        if !page_host.is_empty()
            && (bare_host == page_host || bare_host.ends_with(&format!(".{page_host}")))
        {
            continue;
        }
        if matches!(
            bare_host,
            "linktr.ee" | "beacons.ai" | "bio.site" | "carrd.co"
        ) && agg.matches_host(&host)
        {
            continue;
        }
        if !seen.insert(href.clone()) {
            continue;
        }

        let inner = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let stripped = html_tag_re().replace_all(inner, " ");
        let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = if collapsed.is_empty() {
            readable_domain(&href)
                .unwrap_or_else(|| href.chars().take(MAX_LINK_TITLE_CHARS).collect())
        } else {
            decode_html_entities(&collapsed)
                .chars()
                .take(MAX_LINK_TITLE_CHARS)
                .collect()
        };

        out.push(AuthorLink {
            title,
            url: href,
            description: None,
            source: agg.as_str().to_string(),
            status: LinkExtractionStatus::Available,
            position: Some(out.len() + 1),
            note: None,
        });
        if out.len() >= 50 {
            break;
        }
    }

    out
}

/// Single-pass HTML entity decoder (avoids `&amp;lt;` double-unescaping).
/// Handles named (`amp`, `lt`, `gt`, `quot`, `apos`, `nbsp`) and numeric (`&#39;`, `&#x27;`).
pub fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = s[i..].find(';') {
                if semi_rel <= 12 {
                    let entity = &s[i + 1..i + semi_rel];
                    let decoded: Option<char> = match entity {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "nbsp" => Some(' '),
                        "rsquo" => Some('\u{2019}'),
                        "lsquo" => Some('\u{2018}'),
                        "rdquo" => Some('\u{201D}'),
                        "ldquo" => Some('\u{201C}'),
                        "mdash" => Some('\u{2014}'),
                        "ndash" => Some('\u{2013}'),
                        "hellip" => Some('\u{2026}'),
                        "copy" => Some('\u{00A9}'),
                        "reg" => Some('\u{00AE}'),
                        "trade" => Some('\u{2122}'),
                        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                            u32::from_str_radix(&entity[2..], 16)
                                .ok()
                                .and_then(char::from_u32)
                        }
                        _ if entity.starts_with('#') => {
                            entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                        }
                        _ => None,
                    };
                    if let Some(ch) = decoded {
                        out.push(ch);
                        i += semi_rel + 1;
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linktree_next_data_in_order_and_skips_inactive() {
        let html = r#"
        <html><head><script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"links":[
          {"id":"h1","type":"HEADER","title":"My stuff"},
          {"id":"0","type":"CLASSIC","title":"Hidden","url":"https://hidden.example","active":false},
          {"id":"1","type":"CLASSIC","title":"My Site &amp; Notes","url":"https://example.com","description":"Portfolio"},
          {"id":"2","type":"CLASSIC","title":"YouTube","url":"https://youtube.com/@demo"},
          {"id":"3","type":"CLASSIC","title":"Bad Local","url":"http://127.0.0.1/secret"}
        ]}}}
        </script></head></html>"#;

        let links = parse_linktree_html(html, "https://linktr.ee/demo");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].title, "My Site & Notes");
        assert_eq!(links[0].url, "https://example.com");
        assert_eq!(links[0].description.as_deref(), Some("Portfolio"));
        assert_eq!(links[1].title, "YouTube");
    }

    #[test]
    fn decodes_html_entities_single_pass_without_double_unescape() {
        assert_eq!(
            decode_html_entities("&amp;lt;script&amp;gt;"),
            "&lt;script&gt;"
        );
        assert_eq!(
            decode_html_entities("a=1&amp;b=2 &#39;ok&#x27; &apos;!&apos;"),
            "a=1&b=2 'ok' '!'"
        );
    }

    #[test]
    fn decodes_href_entities_and_skips_www_self_links() {
        let html = r#"
        <a href="https://www.linktr.ee/help">Help</a>
        <a href="https://example.com/item?a=1&amp;b=2">Shop &amp; Go</a>
        "#;
        let links =
            parse_generic_aggregator_html(html, "https://linktr.ee/demo", LinkAggregator::Linktree);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://example.com/item?a=1&b=2");
        assert_eq!(links[0].title, "Shop & Go");
    }

    #[test]
    fn preserves_parentheses_in_bio_urls_and_detects_trailing_dot_aggregators() {
        let urls = extract_urls_from_bio("Read https://en.wikipedia.org/wiki/Rust_(programming_language), and (https://example.org/work).");
        assert_eq!(
            urls,
            vec![
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
                "https://example.org/work"
            ]
        );
        assert_eq!(
            detect_link_aggregator("https://linktr.ee./alice"),
            Some(LinkAggregator::Linktree)
        );
    }

    #[test]
    fn merge_retains_previous_aggregator_links_on_partial_retry_failure() {
        let prev = vec![
            AuthorLink {
                title: "Linktree (1 link)".into(),
                url: "https://linktr.ee/a".into(),
                description: None,
                source: "bio_link".into(),
                status: LinkExtractionStatus::Available,
                position: Some(1),
                note: None,
            },
            AuthorLink {
                title: "Portfolio".into(),
                url: "https://portfolio.example".into(),
                description: Some("Work".into()),
                source: "linktree".into(),
                status: LinkExtractionStatus::Available,
                position: Some(2),
                note: None,
            },
        ];
        let next = vec![AuthorLink {
            title: "Linktree".into(),
            url: "https://linktr.ee/a".into(),
            description: None,
            source: "bio_link".into(),
            status: LinkExtractionStatus::Unavailable,
            position: Some(1),
            note: Some("HTTP 403".into()),
        }];
        let merged = merge_author_links(&prev, &next, true);
        assert_eq!(merged.len(), 2);
        assert!(merged.iter().any(|l| l.url == "https://portfolio.example"));
    }
}
