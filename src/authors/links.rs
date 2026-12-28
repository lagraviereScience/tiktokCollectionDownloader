use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use url::Url;

use crate::authors::ssrf::{fetch_text_safe, validate_external_url, MAX_HTML_RESPONSE_BYTES};
use crate::authors::{AuthorLink, LinkExtractionStatus};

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
}

pub fn detect_link_aggregator(raw_url: &str) -> Option<LinkAggregator> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "linktr.ee" || host == "www.linktr.ee" {
        Some(LinkAggregator::Linktree)
    } else if host == "beacons.ai" || host == "www.beacons.ai" {
        Some(LinkAggregator::Beacons)
    } else if host == "bio.site" || host == "www.bio.site" {
        Some(LinkAggregator::Biosite)
    } else if host.ends_with(".carrd.co") {
        Some(LinkAggregator::Carrd)
    } else {
        None
    }
}

/// Extract deduplicated HTTP/HTTPS URLs embedded directly inside biography text.
pub fn extract_urls_from_bio(bio: &str) -> Vec<String> {
    let re = Regex::new(r#"https?://[^\s<>"'\)\]]+"#).unwrap();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for m in re.find_iter(bio) {
        let cleaned = m
            .as_str()
            .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?'));
        if validate_external_url(cleaned).is_ok() && seen.insert(cleaned.to_string()) {
            out.push(cleaned.to_string());
        }
    }
    out
}

/// Build direct links from TikTok `bioLink.link` and URLs in `signature` bio text,
/// then expand recognized link aggregators (Linktree prioritized, plus Beacons/Bio.site/Carrd).
/// Failures on external pages never erase the original link or fail the author snapshot.
pub async fn collect_author_links(
    client: &Client,
    bio: Option<&str>,
    bio_link: Option<&str>,
) -> Vec<AuthorLink> {
    let mut results = Vec::new();
    let mut seed_urls: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    if let Some(bl) = bio_link.map(str::trim).filter(|s| !s.is_empty()) {
        if validate_external_url(bl).is_ok() && seen.insert(bl.to_string()) {
            seed_urls.push((bl.to_string(), "bio_link".to_string()));
        }
    }
    if let Some(text) = bio {
        for u in extract_urls_from_bio(text) {
            if seen.insert(u.clone()) {
                seed_urls.push((u, "bio".to_string()));
            }
        }
    }

    // Cap aggregator fetches per author to prevent runaway fanout
    let mut agg_fetches = 0usize;
    for (url, source) in seed_urls {
        let Some(agg) = detect_link_aggregator(&url) else {
            let label = readable_domain(&url).unwrap_or_else(|| url.clone());
            results.push(AuthorLink {
                title: label,
                url,
                description: None,
                source,
                status: LinkExtractionStatus::Available,
                position: Some(results.len() + 1),
                note: None,
            });
            continue;
        };

        if agg_fetches >= 2 {
            results.push(AuthorLink {
                title: format!("{} link page", agg_label(agg)),
                url,
                description: None,
                source,
                status: LinkExtractionStatus::NotApplicable,
                position: Some(results.len() + 1),
                note: Some("Skipped automatic expansion (per-author limit).".to_string()),
            });
            continue;
        }
        agg_fetches += 1;

        match expand_aggregator_page(client, &url, agg).await {
            Ok(extracted) if !extracted.is_empty() => {
                // Keep the original aggregator URL entry too so context is never lost
                results.push(AuthorLink {
                    title: format!("{} ({} link{})", agg_label(agg), extracted.len(), if extracted.len() == 1 { "" } else { "s" }),
                    url: url.clone(),
                    description: None,
                    source,
                    status: LinkExtractionStatus::Available,
                    position: Some(results.len() + 1),
                    note: None,
                });
                for mut lnk in extracted {
                    if seen.insert(lnk.url.clone()) {
                        lnk.position = Some(results.len() + 1);
                        results.push(lnk);
                    }
                }
            }
            Ok(_) => {
                results.push(AuthorLink {
                    title: agg_label(agg).to_string(),
                    url,
                    description: None,
                    source,
                    status: LinkExtractionStatus::NoLinksFound,
                    position: Some(results.len() + 1),
                    note: Some("No public links were extracted from this page.".to_string()),
                });
            }
            Err(reason) => {
                let status = if reason.contains("HTTP 403") || reason.contains("HTTP 404") || reason.contains("HTTP 410") {
                    LinkExtractionStatus::Unavailable
                } else {
                    LinkExtractionStatus::Failed
                };
                results.push(AuthorLink {
                    title: agg_label(agg).to_string(),
                    url,
                    description: None,
                    source,
                    status,
                    position: Some(results.len() + 1),
                    note: Some(reason),
                });
            }
        }
    }

    results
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
    Url::parse(raw_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
}

async fn expand_aggregator_page(
    client: &Client,
    url: &str,
    agg: LinkAggregator,
) -> Result<Vec<AuthorLink>, String> {
    let (status, final_url, html) = fetch_text_safe(client, url, MAX_HTML_RESPONSE_BYTES).await?;
    if status >= 400 {
        return Err(format!("{} returned HTTP {status}", agg_label(agg)));
    }
    let links = match agg {
        LinkAggregator::Linktree => parse_linktree_html(&html, &final_url),
        LinkAggregator::Beacons | LinkAggregator::Biosite | LinkAggregator::Carrd => {
            parse_generic_aggregator_html(&html, &final_url, agg)
        }
    };
    Ok(links)
}

/// Parse Linktree `__NEXT_DATA__` JSON (preserving exact displayed link order, title, URL, description).
/// Falls back cleanly to public `<a>` links if `__NEXT_DATA__` is absent.
pub fn parse_linktree_html(html: &str, page_url: &str) -> Vec<AuthorLink> {
    let re = Regex::new(r#"(?s)<script[^>]*id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#).unwrap();
    if let Some(caps) = re.captures(html) {
        if let Ok(root) = serde_json::from_str::<Value>(caps.get(1).map(|m| m.as_str()).unwrap_or("")) {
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
                let mut seen = std::collections::HashSet::new();
                for item in items {
                    let link_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if matches!(link_type, "HEADER" | "GROUP") {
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
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .or_else(|| readable_domain(raw_url))
                        .unwrap_or_else(|| raw_url.to_string());
                    let description = item
                        .get("description")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.chars().take(240).collect::<String>());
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
    }

    parse_generic_aggregator_html(html, page_url, LinkAggregator::Linktree)
}

/// Parse public outbound `<a href="...">` links from Beacons, Bio.site, Carrd, or Linktree fallback.
pub fn parse_generic_aggregator_html(
    html: &str,
    page_url: &str,
    agg: LinkAggregator,
) -> Vec<AuthorLink> {
    let page_host = Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_default();

    let anchor_re = Regex::new(r#"(?is)<a\b[^>]*href=["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap();
    let tag_re = Regex::new(r#"(?s)<[^>]+>"#).unwrap();

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for caps in anchor_re.captures_iter(html) {
        let href = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if href.is_empty() || validate_external_url(href).is_err() {
            continue;
        }
        let Ok(parsed) = Url::parse(href) else {
            continue;
        };
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        // Skip internal platform nav/footer/privacy links
        if !page_host.is_empty() && (host == page_host || host.ends_with(&format!(".{page_host}"))) {
            continue;
        }
        if matches!(
            host.as_str(),
            "privacy.linktr.ee" | "help.linktr.ee" | "beacons.ai" | "bio.site" | "carrd.co"
        ) {
            continue;
        }
        if !seen.insert(href.to_string()) {
            continue;
        }

        let inner = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let stripped = tag_re.replace_all(inner, " ");
        let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = if collapsed.is_empty() {
            readable_domain(href).unwrap_or_else(|| href.to_string())
        } else {
            decode_basic_entities(&collapsed).chars().take(120).collect()
        };

        out.push(AuthorLink {
            title,
            url: href.to_string(),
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

fn decode_basic_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linktree_next_data_in_order_with_descriptions() {
        let html = r#"
        <html><head><script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"links":[
          {"id":"h1","type":"HEADER","title":"My stuff"},
          {"id":"1","type":"CLASSIC","title":"My Site","url":"https://example.com","description":"Portfolio & notes"},
          {"id":"2","type":"CLASSIC","title":"YouTube","url":"https://youtube.com/@demo"},
          {"id":"3","type":"CLASSIC","title":"Bad Local","url":"http://127.0.0.1/secret"}
        ]}}}
        </script></head></html>"#;

        let links = parse_linktree_html(html, "https://linktr.ee/demo");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].title, "My Site");
        assert_eq!(links[0].url, "https://example.com");
        assert_eq!(links[0].description.as_deref(), Some("Portfolio & notes"));
        assert_eq!(links[0].source, "linktree");
        assert_eq!(links[1].title, "YouTube");
    }

    #[test]
    fn extracts_direct_bio_urls_and_detects_aggregators() {
        let urls = extract_urls_from_bio("Check https://linktr.ee/alice, and https://example.org/work.");
        assert_eq!(urls, vec!["https://linktr.ee/alice", "https://example.org/work"]);
        assert_eq!(detect_link_aggregator("https://linktr.ee/alice"), Some(LinkAggregator::Linktree));
        assert_eq!(detect_link_aggregator("https://beacons.ai/alice"), Some(LinkAggregator::Beacons));
        assert_eq!(detect_link_aggregator("https://bio.site/alice"), Some(LinkAggregator::Biosite));
        assert_eq!(detect_link_aggregator("https://alice.carrd.co"), Some(LinkAggregator::Carrd));
        assert_eq!(detect_link_aggregator("https://example.org"), None);
    }
}
