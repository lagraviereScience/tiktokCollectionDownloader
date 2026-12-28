use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::Utc;
use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::authors::links::decode_html_entities;
use crate::authors::ssrf::{normalize_host, validate_external_url};
use crate::linktree::classifier::{classify_destination, extract_registrable_domain};
use crate::linktree::models::{
    make_link_id, make_snapshot_id, sha256_hex, LinktreeExtractionStatus, LinktreeLinkRecord,
    LinktreeProfileSnapshot,
};
use crate::linktree::PARSER_VERSION;

const MAX_LINKS_PER_PROFILE: usize = 200;
const MAX_TITLE_CHARS: usize = 200;
const MAX_DESC_CHARS: usize = 400;

fn next_data_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<script\b[^>]*\bid=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#)
            .expect("valid __NEXT_DATA__ regex")
    })
}

fn json_ld_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<script\b[^>]*\btype=["']application/ld\+json["'][^>]*>(.*?)</script>"#,
        )
        .expect("valid json-ld regex")
    })
}

fn hydration_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)window\.(?:__INITIAL_STATE__|__NUXT__|__DATA__)\s*=\s*(\{.*?\})\s*;"#,
        )
        .expect("valid hydration regex")
    })
}

fn canonical_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<link\b[^>]*\brel=["']canonical["'][^>]*\bhref=["']([^"']+)["']"#)
            .expect("valid canonical regex")
    })
}

fn og_meta_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<meta\b[^>]*\b(?:property|name)=["'](og:title|og:description|description)["'][^>]*\bcontent=["']([^"']*)["']"#,
        )
        .expect("valid meta regex")
    })
}

fn anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*\bhref=["']([^"']+)["'][^>]*>(.*?)</a>"#)
            .expect("valid anchor regex")
    })
}

fn html_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?s)<[^>]+>"#).expect("valid tag regex"))
}

pub struct ExtractionOutcome {
    pub snapshot: LinktreeProfileSnapshot,
}

/// Normalize a URL conservatively WITHOUT silently dropping query parameters or altering destinations.
/// Lowercases scheme and hostname, strips trailing dot on host, strips default `:80` / `:443`,
/// and canonicalizes bare root trailing slash.
pub fn normalize_link_url(raw: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    let mut parsed = Url::parse(trimmed).map_err(|_| "invalid_url".to_string())?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("unsupported_scheme".to_string());
    }
    let Some(raw_host) = parsed.host_str().map(ToString::to_string) else {
        return Err("missing_host".to_string());
    };
    let host = normalize_host(&raw_host);
    if host.is_empty() {
        return Err("missing_host".to_string());
    }
    let _ = parsed.set_host(Some(&host));
    if (parsed.scheme() == "https" && parsed.port() == Some(443))
        || (parsed.scheme() == "http" && parsed.port() == Some(80))
    {
        let _ = parsed.set_port(None);
    }
    let registrable = extract_registrable_domain(&host);
    let mut normalized = parsed.to_string();
    if parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none() {
        normalized = normalized.trim_end_matches('/').to_string();
    }
    Ok((normalized, host, registrable))
}

#[derive(Default)]
struct RawLinkCandidate {
    title: Option<String>,
    description: Option<String>,
    url: String,
    source_section: String,
    link_type: Option<String>,
    icon_or_type: Option<String>,
    thumbnail_url: Option<String>,
    group_header: Option<String>,
    is_active: Option<bool>,
    is_locked: Option<bool>,
    position_override: Option<usize>,
}

/// Multi-strategy Linktree HTML / JSON parser:
/// 1. `__NEXT_DATA__` (`props.pageProps` — supports links, socialLinks, pinnedLinks, shopLinks, pageLinks, leapLink, headers/groups)
/// 2. Raw JSON (for authorized manual imports of saved `__NEXT_DATA__` or pageProps JSON)
/// 3. Other hydration JSON (`window.__INITIAL_STATE__` / `__NUXT__` / `__DATA__`)
/// 4. JSON-LD (`application/ld+json` `significantLink` / `sameAs`)
/// 5. Semantic HTML `<a href>` + canonical/OpenGraph metadata fallback
pub fn parse_linktree_document(
    author_id: &str,
    author_key: &str,
    original_url: &str,
    body: &str,
    http_status: Option<u16>,
    etag: Option<String>,
    last_modified: Option<String>,
    method_override: Option<&str>,
) -> ExtractionOutcome {
    let extracted_at = Utc::now().to_rfc3339();
    let content_sha256 = sha256_hex(body.as_bytes());
    let snapshot_id = make_snapshot_id(author_key, original_url, &extracted_at);
    let mut warnings = Vec::new();

    let mut snap = LinktreeProfileSnapshot {
        id: snapshot_id.clone(),
        author_id: author_id.to_string(),
        author_key: author_key.to_string(),
        original_url: original_url.to_string(),
        canonical_url: extract_canonical_url(body),
        provider: "linktree".to_string(),
        username: extract_username_from_url(original_url),
        display_name: None,
        bio_description: None,
        is_verified: None,
        has_page_password: None,
        has_sensitive_content: None,
        country: None,
        locale: None,
        vertical: None,
        tier: None,
        linktree_created_at: None,
        linktree_updated_at: None,
        extracted_at: extracted_at.clone(),
        last_successful_at: None,
        status: LinktreeExtractionStatus::UnsupportedStructure,
        extraction_method: method_override.unwrap_or("none").to_string(),
        parser_version: PARSER_VERSION.to_string(),
        http_status,
        etag,
        last_modified,
        content_sha256: Some(content_sha256),
        completeness: 0.0,
        link_count: 0,
        unique_destination_count: 0,
        duplicate_link_count: 0,
        social_link_count: 0,
        warnings: Vec::new(),
        source_fragment_json: None,
        links: Vec::new(),
    };

    let mut candidates: Vec<RawLinkCandidate> = Vec::new();
    let mut parsed_method: Option<&'static str> = None;

    // Strategy 1: __NEXT_DATA__ embedded JSON inside HTML
    if let Some((next_root, parse_warn)) = extract_next_data_json(body) {
        if let Some(w) = parse_warn {
            warnings.push(w);
        }
        parse_next_data_into(&next_root, &mut snap, &mut candidates, &mut warnings);
        parsed_method = Some("next_data");
    } else if body.trim_start().starts_with('{') {
        // Strategy 2: Raw JSON import (e.g., saved __NEXT_DATA__ JSON)
        match serde_json::from_str::<Value>(body) {
            Ok(root) => {
                parse_next_data_into(&root, &mut snap, &mut candidates, &mut warnings);
                parsed_method = Some("next_data");
            }
            Err(_) => {
                warnings.push("Raw JSON payload could not be parsed.".to_string());
                snap.status = LinktreeExtractionStatus::ParseFailure;
                snap.warnings = warnings;
                return ExtractionOutcome { snapshot: snap };
            }
        }
    }

    // Strategy 3: Generic hydration state JSON fallback
    if parsed_method.is_none() {
        for caps in hydration_re().captures_iter(body) {
            if let Ok(root) = serde_json::from_str::<Value>(caps.get(1).map(|m| m.as_str()).unwrap_or("")) {
                parse_next_data_into(&root, &mut snap, &mut candidates, &mut warnings);
                if !candidates.is_empty() || snap.display_name.is_some() {
                    parsed_method = Some("hydration_json");
                    break;
                }
            }
        }
    }

    // Strategy 4: JSON-LD structured metadata (always enriches if missing or adds fallback links)
    let mut ld_candidates = Vec::new();
    parse_json_ld_into(body, &mut snap, &mut ld_candidates);
    if parsed_method.is_none() && (!ld_candidates.is_empty() || snap.display_name.is_some()) {
        candidates.extend(ld_candidates);
        parsed_method = Some("json_ld");
    } else if candidates.is_empty() && !ld_candidates.is_empty() {
        candidates.extend(ld_candidates);
    }

    // Enrich profile display_name/description from OpenGraph meta tags if missing
    fill_meta_fallbacks(body, &mut snap);

    // Strategy 5: Semantic HTML anchor fallback (when structured data yielded zero links)
    if candidates.is_empty() {
        let html_links = extract_semantic_html_links(body, original_url);
        if !html_links.is_empty() {
            candidates = html_links;
            if parsed_method.is_none() {
                parsed_method = Some("semantic_html");
            }
        }
    }

    // Convert raw candidates into structured, classified, duplicate-marked records (NEVER drop dupes silently!)
    let mut links = Vec::new();
    let mut first_id_by_norm: HashMap<String, String> = HashMap::new();
    let mut social_count = 0usize;
    let mut dup_count = 0usize;

    for (idx, c) in candidates.into_iter().take(MAX_LINKS_PER_PROFILE).enumerate() {
        let position = c.position_override.unwrap_or(idx + 1);
        let Ok((normalized_url, orig_host, registrable_domain)) = normalize_link_url(&c.url) else {
            warnings.push("Skipped malformed or unsupported link URL.".to_string());
            continue;
        };
        let validation_status = if validate_external_url(&c.url).is_ok() {
            "valid".to_string()
        } else {
            "blocked_ssrf".to_string()
        };

        let cls = classify_destination(
            &orig_host,
            c.icon_or_type.as_deref().or(c.link_type.as_deref()),
            c.title.as_deref(),
        );
        let link_id = make_link_id(&snapshot_id, position, &c.source_section, &normalized_url);
        let (is_duplicate, duplicate_of_id) = match first_id_by_norm.get(&normalized_url) {
            Some(first_id) => {
                dup_count += 1;
                (true, Some(first_id.clone()))
            }
            None => {
                first_id_by_norm.insert(normalized_url.clone(), link_id.clone());
                (false, None)
            }
        };
        if c.source_section == "social_links" {
            social_count += 1;
        }
        links.push(LinktreeLinkRecord {
            id: link_id,
            author_id: author_id.to_string(),
            title: c.title,
            description: c.description,
            original_url: c.url,
            normalized_url,
            original_hostname: orig_host,
            registrable_domain,
            resolved_hostname: None,
            platform: cls.platform,
            platform_confidence: cls.confidence,
            category: cls.category,
            category_basis: cls.basis,
            position,
            group_header: c.group_header,
            link_type: c.link_type,
            source_section: c.source_section,
            icon_or_type: c.icon_or_type,
            thumbnail_url: c.thumbnail_url.filter(|u| validate_external_url(u).is_ok()),
            is_active: c.is_active,
            is_locked: c.is_locked,
            is_duplicate,
            duplicate_of_id,
            validation_status,
            extracted_at: extracted_at.clone(),
        });
    }

    let method = method_override
        .map(ToString::to_string)
        .unwrap_or_else(|| parsed_method.unwrap_or("none").to_string());
    let link_count = links.len();
    let unique_dest_count = first_id_by_norm.len();

    let status = if let Some(m) = parsed_method {
        if link_count == 0 {
            if snap.has_page_password == Some(true) {
                warnings.push("Linktree page is password-protected.".to_string());
                LinktreeExtractionStatus::AccessDenied
            } else {
                LinktreeExtractionStatus::NoLinksFound
            }
        } else if m == "semantic_html" || !warnings.is_empty() {
            LinktreeExtractionStatus::Partial
        } else {
            LinktreeExtractionStatus::Complete
        }
    } else if !links.is_empty() {
        LinktreeExtractionStatus::Partial
    } else if body.trim().is_empty() {
        LinktreeExtractionStatus::ParseFailure
    } else {
        warnings.push("No recognized Linktree structured data or outbound links found.".to_string());
        LinktreeExtractionStatus::UnsupportedStructure
    };

    if status.is_successfully_analyzed() {
        snap.last_successful_at = Some(extracted_at.clone());
    }

    let completeness = compute_completeness(&snap, link_count);
    let source_fragment = serde_json::json!({
        "parser_version": PARSER_VERSION,
        "extraction_method": method,
        "has_next_data": parsed_method == Some("next_data"),
        "link_count": link_count,
        "unique_destinations": unique_dest_count,
        "duplicate_links": dup_count,
        "social_links": social_count,
        "canonical_url": snap.canonical_url,
    });

    snap.extraction_method = method;
    snap.status = status;
    snap.completeness = completeness;
    snap.link_count = link_count;
    snap.unique_destination_count = unique_dest_count;
    snap.duplicate_link_count = dup_count;
    snap.social_link_count = social_count;
    snap.warnings = warnings;
    snap.source_fragment_json = serde_json::to_string(&source_fragment).ok();
    snap.links = links;

    ExtractionOutcome { snapshot: snap }
}

fn compute_completeness(snap: &LinktreeProfileSnapshot, link_count: usize) -> f64 {
    let mut score: f64 = 0.0;
    let total: f64 = 5.0;
    if snap.display_name.is_some() { score += 1.0; }
    if snap.username.is_some() { score += 1.0; }
    if snap.bio_description.is_some() { score += 1.0; }
    if snap.canonical_url.is_some() { score += 1.0; }
    if link_count > 0 { score += 1.0; }
    (score / total * 100.0).round() / 100.0
}

fn extract_next_data_json(html: &str) -> Option<(Value, Option<String>)> {
    let mut warn = None;
    for caps in next_data_re().captures_iter(html) {
        let raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if raw.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(raw) {
            Ok(v) => return Some((v, warn)),
            Err(_) => warn = Some("Malformed __NEXT_DATA__ JSON block encountered.".to_string()),
        }
    }
    None
}

fn parse_next_data_into(
    root: &Value,
    snap: &mut LinktreeProfileSnapshot,
    out: &mut Vec<RawLinkCandidate>,
    warnings: &mut Vec<String>,
) {
    let pp = root
        .get("props")
        .and_then(|v| v.get("pageProps"))
        .unwrap_or(root);
    let acct = pp.get("account");

    // Profile metadata
    snap.username = opt_str(pp.get("username"))
        .or_else(|| acct.and_then(|a| opt_str(a.get("username"))))
        .or(snap.username.take());
    snap.display_name = opt_str(pp.get("pageTitle"))
        .or_else(|| acct.and_then(|a| opt_str(a.get("pageTitle"))))
        .or_else(|| opt_str(pp.get("metaTitle")))
        .or(snap.display_name.take());
    snap.bio_description = opt_str(pp.get("description"))
        .or_else(|| acct.and_then(|a| opt_str(a.get("description"))))
        .or_else(|| opt_str(pp.get("metaDescription")))
        .or(snap.bio_description.take());
    snap.is_verified = pp
        .get("isProfileVerified")
        .and_then(|v| v.as_bool())
        .or(snap.is_verified);
    snap.has_page_password = pp
        .get("hasPagePassword")
        .and_then(|v| v.as_bool())
        .or(snap.has_page_password);
    snap.has_sensitive_content = pp
        .get("hasSensitiveContent")
        .and_then(|v| v.as_bool())
        .or_else(|| acct.and_then(|a| a.get("isSensitive").and_then(|v| v.as_bool())))
        .or(snap.has_sensitive_content);
    snap.country = acct.and_then(|a| opt_str(a.get("country"))).or(snap.country.take());
    snap.locale = opt_str(pp.get("locale")).or(snap.locale.take());
    snap.vertical = opt_str(pp.get("seoPrimaryVertical"))
        .or_else(|| acct.and_then(|a| opt_str(a.get("seoPrimaryVertical"))))
        .or(snap.vertical.take());
    snap.tier = acct.and_then(|a| opt_str(a.get("tier"))).or(snap.tier.take());
    snap.linktree_created_at = acct
        .and_then(|a| opt_str_or_ts(a.get("createdAt")))
        .or(snap.linktree_created_at.take());
    snap.linktree_updated_at = acct
        .and_then(|a| opt_str_or_ts(a.get("updatedAt")))
        .or(snap.linktree_updated_at.take());

    // Build header/group map so child links retain their section header context
    let mut header_by_id: HashMap<String, String> = HashMap::new();
    let collect_headers = |arr: &Vec<Value>, map: &mut HashMap<String, String>| {
        for item in arr {
            let t = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if matches!(t, "HEADER" | "GROUP") {
                if let (Some(id), Some(title)) = (
                    item.get("id").and_then(|v| v.as_str().map(ToString::to_string).or_else(|| v.as_i64().map(|n| n.to_string()))),
                    opt_str(item.get("title")),
                ) {
                    map.insert(id, title);
                }
            }
        }
    };

    let primary_links = pp
        .get("links")
        .and_then(|v| v.as_array())
        .or_else(|| acct.and_then(|a| a.get("links").and_then(|v| v.as_array())));

    if let Some(items) = primary_links {
        collect_headers(items, &mut header_by_id);
        let mut active_header: Option<String> = None;
        for item in items {
            let t = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if matches!(t, "HEADER" | "GROUP") {
                active_header = opt_str(item.get("title"));
                continue;
            }
            push_next_link(item, "links", active_header.clone(), &header_by_id, out);
        }
    }

    for (key, section) in [
        ("pinnedLinks", "pinned_links"),
        ("shopLinks", "shop_links"),
        ("pageLinks", "page_links"),
    ] {
        if let Some(items) = pp.get(key).and_then(|v| v.as_array()) {
            for item in items {
                push_next_link(item, section, None, &header_by_id, out);
            }
        }
    }

    // Social links (pageProps.socialLinks or account.socialLinks)
    let social_arr = pp
        .get("socialLinks")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .or_else(|| acct.and_then(|a| a.get("socialLinks").and_then(|v| v.as_array())));
    if let Some(socials) = social_arr {
        for (si, s) in socials.iter().enumerate() {
            let Some(url) = opt_str(s.get("url")) else {
                continue;
            };
            let stype = opt_str(s.get("type"));
            out.push(RawLinkCandidate {
                title: stype.clone(),
                description: None,
                url,
                source_section: "social_links".to_string(),
                link_type: stype.clone(),
                icon_or_type: stype,
                thumbnail_url: None,
                group_header: None,
                is_active: Some(true),
                is_locked: Some(false),
                position_override: s
                    .get("position")
                    .and_then(|v| v.as_u64())
                    .map(|p| (p as usize) + 1)
                    .or(Some(si + 1)),
            });
        }
    }

    if let Some(leap) = pp.get("leapLink") {
        if let Some(url) = opt_str(leap.get("url")) {
            warnings.push("Linktree has an active Leap Link configured.".to_string());
            push_next_link(leap, "leap_link", None, &header_by_id, out);
            let _ = url;
        }
    }
}

fn push_next_link(
    item: &Value,
    section: &str,
    active_header: Option<String>,
    header_by_id: &HashMap<String, String>,
    out: &mut Vec<RawLinkCandidate>,
) {
    let Some(url) = opt_str(item.get("url")) else {
        return;
    };
    let parent_id = item.get("parent").and_then(|p| {
        p.get("id")
            .and_then(|v| v.as_str().map(ToString::to_string).or_else(|| v.as_i64().map(|n| n.to_string())))
            .or_else(|| p.as_str().map(ToString::to_string))
    });
    let group_header = parent_id
        .and_then(|pid| header_by_id.get(&pid).cloned())
        .or(active_header);

    let title = opt_str(item.get("title"))
        .map(|s| decode_html_entities(&s).chars().take(MAX_TITLE_CHARS).collect());
    let description = opt_str(item.get("description"))
        .or_else(|| item.get("metaData").and_then(|m| opt_str(m.get("description"))))
        .map(|s| decode_html_entities(&s).chars().take(MAX_DESC_CHARS).collect());
    let link_type = opt_str(item.get("type"));
    let thumbnail_url = opt_str(item.get("thumbnail"))
        .or_else(|| item.get("modifiers").and_then(|m| opt_str(m.get("thumbnailUrl"))));
    let is_active = item
        .get("active")
        .and_then(|v| v.as_bool())
        .or_else(|| item.get("enabled").and_then(|v| v.as_bool()));
    let is_locked = item.get("locked").and_then(|v| v.as_bool());
    let position_override = item
        .get("position")
        .and_then(|v| v.as_u64())
        .map(|p| (p as usize) + 1);

    out.push(RawLinkCandidate {
        title,
        description,
        url,
        source_section: section.to_string(),
        link_type: link_type.clone(),
        icon_or_type: link_type,
        thumbnail_url,
        group_header,
        is_active,
        is_locked,
        position_override,
    });
}

fn parse_json_ld_into(html: &str, snap: &mut LinktreeProfileSnapshot, out: &mut Vec<RawLinkCandidate>) {
    for caps in json_ld_re().captures_iter(html) {
        let raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let Ok(val) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let items = if let Some(arr) = val.as_array() {
            arr.clone()
        } else {
            vec![val]
        };
        for item in items {
            if snap.display_name.is_none() {
                snap.display_name = item
                    .get("mainEntity")
                    .and_then(|m| opt_str(m.get("name")))
                    .or_else(|| opt_str(item.get("name")));
            }
            if snap.bio_description.is_none() {
                snap.bio_description = item
                    .get("mainEntity")
                    .and_then(|m| opt_str(m.get("description")))
                    .or_else(|| opt_str(item.get("description")));
            }
            if let Some(sig) = opt_str(item.get("significantLink")) {
                out.push(RawLinkCandidate {
                    title: None,
                    description: None,
                    url: sig,
                    source_section: "json_ld".to_string(),
                    link_type: Some("SIGNIFICANT_LINK".to_string()),
                    ..Default::default()
                });
            }
            if let Some(same_as) = item
                .get("mainEntity")
                .and_then(|m| m.get("sameAs"))
                .or_else(|| item.get("sameAs"))
                .and_then(|v| v.as_array())
            {
                for sa in same_as {
                    if let Some(u) = sa.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        out.push(RawLinkCandidate {
                            title: None,
                            description: None,
                            url: u.to_string(),
                            source_section: "json_ld".to_string(),
                            link_type: Some("SAME_AS".to_string()),
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }
}

fn fill_meta_fallbacks(html: &str, snap: &mut LinktreeProfileSnapshot) {
    for caps in og_meta_re().captures_iter(html) {
        let key = caps.get(1).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
        let val = decode_html_entities(caps.get(2).map(|m| m.as_str().trim()).unwrap_or(""));
        if val.is_empty() {
            continue;
        }
        if key == "og:title" && snap.display_name.is_none() {
            snap.display_name = Some(val);
        } else if (key == "og:description" || key == "description") && snap.bio_description.is_none() {
            snap.bio_description = Some(val);
        }
    }
}

fn extract_semantic_html_links(html: &str, page_url: &str) -> Vec<RawLinkCandidate> {
    let page_host = Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(normalize_host))
        .map(|h| h.trim_start_matches("www.").to_string())
        .unwrap_or_default();
    let mut out = Vec::new();
    for caps in anchor_re().captures_iter(html) {
        let href = decode_html_entities(caps.get(1).map(|m| m.as_str().trim()).unwrap_or(""));
        if href.is_empty() || validate_external_url(&href).is_err() {
            continue;
        }
        let Ok(parsed) = Url::parse(&href) else {
            continue;
        };
        let host = normalize_host(parsed.host_str().unwrap_or(""));
        let bare = host.trim_start_matches("www.");
        if !page_host.is_empty() && (bare == page_host || bare.ends_with(&format!(".{page_host}"))) {
            continue;
        }
        let inner = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let stripped = html_tag_re().replace_all(inner, " ");
        let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = (!collapsed.is_empty())
            .then(|| decode_html_entities(&collapsed).chars().take(MAX_TITLE_CHARS).collect());
        out.push(RawLinkCandidate {
            title,
            url: href,
            source_section: "semantic_html".to_string(),
            ..Default::default()
        });
        if out.len() >= MAX_LINKS_PER_PROFILE {
            break;
        }
    }
    out
}

fn extract_canonical_url(html: &str) -> Option<String> {
    canonical_re()
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_html_entities(m.as_str().trim()))
        .filter(|u| validate_external_url(u).is_ok())
}

fn extract_username_from_url(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let seg = parsed.path_segments()?.next()?;
    let clean = seg.trim().trim_start_matches('@');
    (!clean.is_empty() && clean.len() <= 64).then(|| clean.to_string())
}

fn opt_str(v: Option<&Value>) -> Option<String> {
    v.and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn opt_str_or_ts(v: Option<&Value>) -> Option<String> {
    let val = v?;
    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    if let Some(ms) = val.as_i64() {
        let secs = if ms > 10_000_000_000 { ms / 1000 } else { ms };
        return chrono::DateTime::from_timestamp(secs, 0).map(|d| d.to_rfc3339());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_next_data_with_groups_social_links_duplicates_and_unicode() {
        let html = r#"
        <html>
          <head><link rel="canonical" href="https://linktr.ee/alice"></head>
          <body>
            <script id="__NEXT_DATA__" type="application/json">
            {"props":{"pageProps":{
              "username":"alice",
              "pageTitle":"Alice 🎬",
              "description":"Cinema & Rust creator",
              "isProfileVerified":true,
              "hasPagePassword":false,
              "account":{"country":"FR","tier":"PRO","socialLinks":[
                {"type":"INSTAGRAM","url":"https://www.instagram.com/alice","position":0},
                {"type":"TIKTOK","url":"https://tiktok.com/@alice","position":1}
              ]},
              "links":[
                {"id":"h1","type":"HEADER","title":"Support"},
                {"id":"1","type":"CLASSIC","title":"Patreon ✨","url":"https://www.patreon.com/alice?ref=lt","description":"Bonus essays","position":0,"locked":false,"active":true},
                {"id":"2","type":"CLASSIC","title":"Patreon Again","url":"https://www.patreon.com/alice?ref=lt","position":1}
              ]
            }}}
            </script>
          </body>
        </html>"#;

        let out = parse_linktree_document("author-001", "id:123", "https://linktr.ee/alice", html, Some(200), Some("\"abc\"".into()), None, None);
        let s = out.snapshot;
        assert_eq!(s.status, LinktreeExtractionStatus::Complete);
        assert_eq!(s.extraction_method, "next_data");
        assert_eq!(s.display_name.as_deref(), Some("Alice 🎬"));
        assert_eq!(s.is_verified, Some(true));
        assert_eq!(s.country.as_deref(), Some("FR"));
        assert_eq!(s.social_link_count, 2);
        assert_eq!(s.link_count, 4);
        assert_eq!(s.duplicate_link_count, 1);
        assert_eq!(s.unique_destination_count, 3);
        assert!(s.links.iter().any(|l| l.is_duplicate && l.duplicate_of_id.is_some()));
        assert!(s.links.iter().any(|l| l.group_header.as_deref() == Some("Support")));
        // Query parameters must NOT be stripped silently!
        assert!(s.links.iter().any(|l| l.normalized_url.contains("?ref=lt")));
    }

    #[test]
    fn parses_json_ld_fallback_and_handles_empty_or_malformed() {
        let ld = r#"<html><head><script type="application/ld+json">
          {"@type":"ProfilePage","mainEntity":{"name":"Bob","sameAs":["https://youtube.com/@bob"]}}
        </script></head></html>"#;
        let out = parse_linktree_document("author-002", "id:456", "https://linktr.ee/bob", ld, Some(200), None, None, None);
        assert_eq!(out.snapshot.extraction_method, "json_ld");
        assert_eq!(out.snapshot.link_count, 1);
        assert_eq!(out.snapshot.links[0].platform, "youtube");

        let empty_next = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"username":"empty","links":[]}}}</script></body></html>"#;
        let out2 = parse_linktree_document("author-003", "id:789", "https://linktr.ee/empty", empty_next, Some(200), None, None, None);
        assert_eq!(out2.snapshot.status, LinktreeExtractionStatus::NoLinksFound);
        assert_eq!(out2.snapshot.link_count, 0);

        let broken = r#"<html><body>No links here</body></html>"#;
        let out3 = parse_linktree_document("author-004", "id:000", "https://linktr.ee/broken", broken, Some(200), None, None, None);
        assert_eq!(out3.snapshot.status, LinktreeExtractionStatus::UnsupportedStructure);
    }
}
