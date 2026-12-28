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
    make_link_id, make_snapshot_id, make_stable_link_key, sha256_hex, LinktreeExtractionStatus,
    LinktreeLinkRecord, LinktreeProfileSnapshot,
};
use crate::linktree::{CLASSIFIER_VERSION, PARSER_VERSION};

const MAX_LINKS_PER_PROFILE: usize = 200;
const MAX_HEADERS_PER_PROFILE: usize = 100;
const MAX_TITLE_CHARS: usize = 200;
const MAX_DESC_CHARS: usize = 400;
const MAX_META_CHARS: usize = 160;
const MAX_URL_CHARS: usize = 2048;
const MAX_NESTED_DEPTH: usize = 3;

fn next_data_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<script\b[^>]*\bid=(?:"__NEXT_DATA__"|'__NEXT_DATA__')[^>]*>(.*?)</script>"#,
        )
        .expect("valid __NEXT_DATA__ regex")
    })
}

fn json_ld_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<script\b[^>]*\btype=(?:"application/ld\+json"|'application/ld\+json')[^>]*>(.*?)</script>"#)
            .expect("valid json-ld regex")
    })
}

fn strip_non_content_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<!--.*?-->|<(script|style|noscript|template)\b[^>]*>.*?</(script|style|noscript|template)>"#)
            .expect("valid strip regex")
    })
}

fn canonical_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?is)<link\b[^>]*>"#).expect("valid link tag regex"))
}

fn meta_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?is)<meta\b[^>]*>"#).expect("valid meta tag regex"))
}

fn attr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)([a-z][a-z0-9_:-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#)
            .expect("valid attr regex")
    })
}

fn anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?is)<a\b([^>]*)>(.*?)</a>"#).expect("valid anchor regex"))
}

fn html_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?s)<[^>]+>"#).expect("valid tag regex"))
}

pub struct ExtractionOutcome {
    pub snapshot: LinktreeProfileSnapshot,
}

fn parse_attrs(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for caps in attr_re().captures_iter(raw) {
        let Some(k) = caps.get(1).map(|m| m.as_str().to_ascii_lowercase()) else {
            continue;
        };
        let v = caps
            .get(2)
            .or_else(|| caps.get(3))
            .or_else(|| caps.get(4))
            .map(|m| m.as_str())
            .unwrap_or("");
        map.entry(k).or_insert_with(|| v.to_string());
    }
    map
}

fn cap_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

/// Normalize a URL conservatively WITHOUT silently dropping query parameters or altering destinations.
pub fn normalize_link_url(raw: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_URL_CHARS {
        return Err("url_too_long".to_string());
    }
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

/// Multi-strategy Linktree HTML / JSON parser with explicit completeness diagnostics:
/// 1. `__NEXT_DATA__` (validates Linktree schema keys; supports nested children, headers, pinned/shop/page/social/leapLink)
/// 2. Raw JSON import (validates Linktree schema keys so arbitrary JSON objects are not reported as empty profiles)
/// 3. Generic hydration JSON (balanced-brace extraction for `window.__INITIAL_STATE__`/`__NUXT__`/`__DATA__`)
/// 4. JSON-LD (`@graph`, `significantLink` string/array, `sameAs`)
/// 5. Semantic HTML `<a href>` (strips script/style/noscript/template/comments; order-independent attributes)
#[allow(clippy::too_many_arguments)]
pub fn parse_linktree_document(
    author_id: &str,
    author_key: &str,
    original_url: &str,
    body: &str,
    http_status: Option<u16>,
    etag: Option<String>,
    last_modified: Option<String>,
    ingest_source: Option<&str>,
) -> ExtractionOutcome {
    let extracted_at = Utc::now().to_rfc3339();
    let content_sha256 = sha256_hex(body.as_bytes());
    let snapshot_id = make_snapshot_id(author_key, original_url, &extracted_at);
    let mut warnings = Vec::new();
    let mut notes = Vec::new();
    let mut strategies_attempted = Vec::new();
    let mut truncated = false;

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
        extraction_method: "none".to_string(),
        ingest_source: ingest_source.unwrap_or("live_fetch").to_string(),
        parser_version: PARSER_VERSION.to_string(),
        classifier_version: CLASSIFIER_VERSION.to_string(),
        strategies_attempted: Vec::new(),
        truncated: false,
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
        notes: Vec::new(),
        source_fragment_json: None,
        links: Vec::new(),
    };

    let mut candidates: Vec<RawLinkCandidate> = Vec::new();
    let mut metadata_method: Option<&'static str> = None;
    let mut link_source_method: Option<&'static str> = None;

    // Strategy 1: __NEXT_DATA__ embedded JSON inside HTML
    strategies_attempted.push("next_data".to_string());
    let (next_opt, next_warn) = extract_next_data_json(body);
    if let Some(w) = next_warn {
        warnings.push(w);
    }
    if let Some(next_root) = next_opt {
        if looks_like_linktree_json(&next_root) {
            parse_next_data_into(
                &next_root,
                &mut snap,
                &mut candidates,
                &mut notes,
                &mut truncated,
            );
            metadata_method = Some("next_data");
            if !candidates.is_empty() {
                link_source_method = Some("next_data");
            }
        } else {
            warnings.push(
                "Embedded __NEXT_DATA__ JSON lacked recognized Linktree profile fields."
                    .to_string(),
            );
        }
    } else if body.trim_start().starts_with('{') {
        // Strategy 2: Raw JSON import (must contain recognized Linktree keys!)
        strategies_attempted.push("raw_json".to_string());
        match serde_json::from_str::<Value>(body) {
            Ok(root) => {
                if looks_like_linktree_json(&root) {
                    parse_next_data_into(
                        &root,
                        &mut snap,
                        &mut candidates,
                        &mut notes,
                        &mut truncated,
                    );
                    metadata_method = Some("next_data");
                    if !candidates.is_empty() {
                        link_source_method = Some("next_data");
                    }
                } else {
                    warnings.push(
                        "JSON object did not match recognized Linktree profile schema.".to_string(),
                    );
                }
            }
            Err(_) => {
                warnings.push("Raw JSON payload could not be parsed.".to_string());
                snap.status = LinktreeExtractionStatus::ParseFailure;
                snap.strategies_attempted = strategies_attempted;
                snap.warnings = warnings;
                return ExtractionOutcome { snapshot: snap };
            }
        }
    }

    // Strategy 3: Generic hydration state JSON (balanced-brace extraction)
    if link_source_method.is_none() && metadata_method.is_none() {
        strategies_attempted.push("hydration_json".to_string());
        if let Some(root) = extract_hydration_json(body) {
            if looks_like_linktree_json(&root) {
                parse_next_data_into(
                    &root,
                    &mut snap,
                    &mut candidates,
                    &mut notes,
                    &mut truncated,
                );
                metadata_method = Some("hydration_json");
                if !candidates.is_empty() {
                    link_source_method = Some("hydration_json");
                }
            }
        }
    }

    // Strategy 4: JSON-LD structured metadata (always enriches missing metadata or provides links)
    strategies_attempted.push("json_ld".to_string());
    let mut ld_candidates = Vec::new();
    let ld_warn = parse_json_ld_into(body, &mut snap, &mut ld_candidates, &mut truncated);
    if let Some(w) = ld_warn {
        notes.push(w);
    }
    if candidates.is_empty() && !ld_candidates.is_empty() {
        candidates = ld_candidates;
        link_source_method = Some("json_ld");
        if metadata_method.is_none() {
            metadata_method = Some("json_ld");
        }
    }

    // Enrich profile display_name/description from OpenGraph meta tags if missing
    fill_meta_fallbacks(body, &mut snap);

    // Strategy 5: Semantic HTML anchor fallback (NEVER falsely marks Complete!)
    if candidates.is_empty() {
        strategies_attempted.push("semantic_html".to_string());
        let html_links = extract_semantic_html_links(body, original_url, &mut truncated);
        if !html_links.is_empty() {
            candidates = html_links;
            link_source_method = Some("semantic_html");
        }
    }

    if truncated {
        warnings.push(format!(
            "Profile exceeded {MAX_LINKS_PER_PROFILE} link cap; remaining links were truncated."
        ));
    }

    // Convert raw candidates into structured, classified, duplicate-marked records (NEVER drop dupes silently!)
    let mut links = Vec::new();
    let mut first_id_by_norm: HashMap<String, String> = HashMap::new();
    let mut section_seq: HashMap<String, usize> = HashMap::new();
    let mut social_count = 0usize;
    let mut dup_count = 0usize;

    for (ordinal, c) in candidates
        .into_iter()
        .take(MAX_LINKS_PER_PROFILE)
        .enumerate()
    {
        let Ok((normalized_url, orig_host, registrable_domain)) = normalize_link_url(&c.url) else {
            warnings.push("Skipped malformed or unsupported link URL.".to_string());
            continue;
        };
        let sec_counter = section_seq.entry(c.source_section.clone()).or_insert(0);
        *sec_counter += 1;
        let position = if c.source_section == "links" {
            c.position_override.unwrap_or(*sec_counter)
        } else {
            *sec_counter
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
        let link_id = make_link_id(&snapshot_id, ordinal, &c.source_section, &normalized_url);
        let stable_link_key = make_stable_link_key(&c.source_section, &normalized_url);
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
            stable_link_key,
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
            classifier_version: CLASSIFIER_VERSION.to_string(),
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

    let effective_method = link_source_method
        .or(metadata_method)
        .unwrap_or("none")
        .to_string();
    let link_count = links.len();
    let unique_dest_count = first_id_by_norm.len();

    let status = if snap.has_page_password == Some(true) {
        warnings.push("Linktree page is password-protected.".to_string());
        LinktreeExtractionStatus::AccessDenied
    } else if let Some(lm) = link_source_method {
        if lm == "semantic_html" || truncated || !warnings.is_empty() {
            LinktreeExtractionStatus::Partial
        } else {
            LinktreeExtractionStatus::Complete
        }
    } else if metadata_method.is_some() {
        LinktreeExtractionStatus::NoLinksFound
    } else if body.trim().is_empty() {
        LinktreeExtractionStatus::ParseFailure
    } else {
        warnings
            .push("No recognized Linktree structured data or outbound links found.".to_string());
        LinktreeExtractionStatus::UnsupportedStructure
    };

    if status.is_successfully_analyzed() {
        snap.last_successful_at = Some(extracted_at.clone());
    }

    let completeness = compute_completeness(&snap, link_count);
    let source_fragment = serde_json::json!({
        "parser_version": PARSER_VERSION,
        "classifier_version": CLASSIFIER_VERSION,
        "extraction_method": effective_method,
        "ingest_source": snap.ingest_source,
        "strategies_attempted": strategies_attempted,
        "truncated": truncated,
        "has_next_data": metadata_method == Some("next_data"),
        "link_count": link_count,
        "unique_destinations": unique_dest_count,
        "duplicate_links": dup_count,
        "social_links": social_count,
    });

    snap.extraction_method = effective_method;
    snap.status = status;
    snap.completeness = completeness;
    snap.link_count = link_count;
    snap.unique_destination_count = unique_dest_count;
    snap.duplicate_link_count = dup_count;
    snap.social_link_count = social_count;
    snap.strategies_attempted = strategies_attempted;
    snap.truncated = truncated;
    snap.warnings = warnings;
    snap.notes = notes;
    snap.source_fragment_json = serde_json::to_string(&source_fragment).ok();
    snap.links = links;

    ExtractionOutcome { snapshot: snap }
}

fn looks_like_linktree_json(root: &Value) -> bool {
    let pp = root
        .get("props")
        .and_then(|v| v.get("pageProps"))
        .unwrap_or(root);
    if !pp.is_object() {
        return false;
    }
    pp.get("links").and_then(|v| v.as_array()).is_some()
        || pp.get("socialLinks").and_then(|v| v.as_array()).is_some()
        || pp.get("pinnedLinks").and_then(|v| v.as_array()).is_some()
        || pp.get("shopLinks").and_then(|v| v.as_array()).is_some()
        || pp.get("pageLinks").and_then(|v| v.as_array()).is_some()
        || pp.get("account").and_then(|v| v.as_object()).is_some()
        || pp.get("isProfileVerified").is_some()
        || pp.get("hasPagePassword").is_some()
        || (pp.get("username").and_then(|v| v.as_str()).is_some()
            && pp.get("pageTitle").and_then(|v| v.as_str()).is_some())
}

fn compute_completeness(snap: &LinktreeProfileSnapshot, link_count: usize) -> f64 {
    let mut score: f64 = 0.0;
    let total: f64 = 5.0;
    if snap.display_name.is_some() {
        score += 1.0;
    }
    if snap.username.is_some() {
        score += 1.0;
    }
    if snap.bio_description.is_some() {
        score += 1.0;
    }
    if snap.canonical_url.is_some() {
        score += 1.0;
    }
    if link_count > 0 {
        score += 1.0;
    }
    (score / total * 100.0).round() / 100.0
}

fn extract_next_data_json(html: &str) -> (Option<Value>, Option<String>) {
    let mut warn = None;
    for caps in next_data_re().captures_iter(html) {
        let raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if raw.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(raw) {
            Ok(v) => return (Some(v), warn),
            Err(_) => warn = Some("Malformed __NEXT_DATA__ JSON block encountered.".to_string()),
        }
    }
    (None, warn)
}

fn extract_hydration_json(html: &str) -> Option<Value> {
    for marker in [
        "window.__INITIAL_STATE__",
        "window.__NUXT__",
        "window.__DATA__",
    ] {
        let Some(pos) = html.find(marker) else {
            continue;
        };
        let after = &html[pos + marker.len()..];
        let Some(eq_off) = after.find('=') else {
            continue;
        };
        let rest = after[eq_off + 1..].trim_start();
        if !rest.starts_with('{') {
            continue;
        }
        if let Some(json_slice) = slice_balanced_json_object(rest) {
            if let Ok(val) = serde_json::from_str::<Value>(json_slice) {
                return Some(val);
            }
        }
    }
    None
}

fn slice_balanced_json_object(s: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&s[..idx + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_next_data_into(
    root: &Value,
    snap: &mut LinktreeProfileSnapshot,
    out: &mut Vec<RawLinkCandidate>,
    notes: &mut Vec<String>,
    truncated: &mut bool,
) {
    let pp = root
        .get("props")
        .and_then(|v| v.get("pageProps"))
        .unwrap_or(root);
    let acct = pp.get("account");

    // Profile metadata (decoded & capped at parse time to prevent memory amplification!)
    snap.username = opt_str_capped(pp.get("username"), 64)
        .or_else(|| acct.and_then(|a| opt_str_capped(a.get("username"), 64)))
        .or(snap.username.take());
    snap.display_name = opt_str_capped(pp.get("pageTitle"), MAX_TITLE_CHARS)
        .or_else(|| acct.and_then(|a| opt_str_capped(a.get("pageTitle"), MAX_TITLE_CHARS)))
        .or_else(|| opt_str_capped(pp.get("metaTitle"), MAX_TITLE_CHARS))
        .map(|s| decode_html_entities(&s))
        .or(snap.display_name.take());
    snap.bio_description = opt_str_capped(pp.get("description"), MAX_DESC_CHARS)
        .or_else(|| acct.and_then(|a| opt_str_capped(a.get("description"), MAX_DESC_CHARS)))
        .or_else(|| opt_str_capped(pp.get("metaDescription"), MAX_DESC_CHARS))
        .map(|s| decode_html_entities(&s))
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
    snap.country = acct
        .and_then(|a| opt_str_capped(a.get("country"), 32))
        .or(snap.country.take());
    snap.locale = opt_str_capped(pp.get("locale"), 32).or(snap.locale.take());
    snap.vertical = opt_str_capped(pp.get("seoPrimaryVertical"), MAX_META_CHARS)
        .or_else(|| acct.and_then(|a| opt_str_capped(a.get("seoPrimaryVertical"), MAX_META_CHARS)))
        .or(snap.vertical.take());
    snap.tier = acct
        .and_then(|a| opt_str_capped(a.get("tier"), 64))
        .or(snap.tier.take());
    snap.linktree_created_at = acct
        .and_then(|a| opt_str_or_ts(a.get("createdAt")))
        .or(snap.linktree_created_at.take());
    snap.linktree_updated_at = acct
        .and_then(|a| opt_str_or_ts(a.get("updatedAt")))
        .or(snap.linktree_updated_at.take());

    let mut header_by_id: HashMap<String, String> = HashMap::new();
    let collect_headers = |arr: &Vec<Value>, map: &mut HashMap<String, String>| {
        for item in arr {
            if map.len() >= MAX_HEADERS_PER_PROFILE {
                break;
            }
            let t = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if matches!(t, "HEADER" | "GROUP") {
                if let (Some(id), Some(title)) = (
                    item.get("id").and_then(|v| {
                        v.as_str()
                            .map(|s| cap_chars(s, 64))
                            .or_else(|| v.as_i64().map(|n| n.to_string()))
                    }),
                    opt_str_capped(item.get("title"), MAX_TITLE_CHARS),
                ) {
                    map.insert(id, decode_html_entities(&title));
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
            if out.len() >= MAX_LINKS_PER_PROFILE {
                *truncated = true;
                break;
            }
            let t = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if matches!(t, "HEADER" | "GROUP") {
                active_header = opt_str_capped(item.get("title"), MAX_TITLE_CHARS)
                    .map(|s| decode_html_entities(&s));
                // Still inspect nested children if a GROUP embeds its child links directly
                traverse_nested_links(
                    item,
                    "links",
                    active_header.clone(),
                    &header_by_id,
                    out,
                    truncated,
                    0,
                );
                continue;
            }
            push_next_link(
                item,
                "links",
                active_header.clone(),
                &header_by_id,
                out,
                truncated,
            );
            traverse_nested_links(
                item,
                "links",
                active_header.clone(),
                &header_by_id,
                out,
                truncated,
                0,
            );
        }
    }

    for (key, section) in [
        ("pinnedLinks", "pinned_links"),
        ("shopLinks", "shop_links"),
        ("pageLinks", "page_links"),
    ] {
        if let Some(items) = pp.get(key).and_then(|v| v.as_array()) {
            for item in items {
                if out.len() >= MAX_LINKS_PER_PROFILE {
                    *truncated = true;
                    break;
                }
                push_next_link(item, section, None, &header_by_id, out, truncated);
                traverse_nested_links(item, section, None, &header_by_id, out, truncated, 0);
            }
        }
    }

    // Merge social links from both pageProps.socialLinks and account.socialLinks
    let mut seen_social = HashMap::<String, ()>::new();
    for arr in [
        pp.get("socialLinks").and_then(|v| v.as_array()),
        acct.and_then(|a| a.get("socialLinks").and_then(|v| v.as_array())),
    ]
    .into_iter()
    .flatten()
    {
        for s in arr {
            if out.len() >= MAX_LINKS_PER_PROFILE {
                *truncated = true;
                break;
            }
            let Some(url) = opt_str_capped(s.get("url"), MAX_URL_CHARS) else {
                continue;
            };
            if seen_social.insert(url.clone(), ()).is_some() {
                continue;
            }
            let stype = opt_str_capped(s.get("type"), 64);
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
                position_override: None,
            });
        }
    }

    let leap_opt = pp
        .get("leapLink")
        .or_else(|| acct.and_then(|a| a.get("leapLink")));
    if let Some(leap) = leap_opt {
        if out.len() < MAX_LINKS_PER_PROFILE
            && opt_str_capped(leap.get("url"), MAX_URL_CHARS).is_some()
        {
            notes.push("Linktree has an active Leap Link configured.".to_string());
            push_next_link(leap, "leap_link", None, &header_by_id, out, truncated);
        }
    }
}

fn traverse_nested_links(
    parent: &Value,
    section: &str,
    active_header: Option<String>,
    header_by_id: &HashMap<String, String>,
    out: &mut Vec<RawLinkCandidate>,
    truncated: &mut bool,
    depth: usize,
) {
    if depth >= MAX_NESTED_DEPTH {
        return;
    }
    for nested_key in ["children", "items", "subLinks", "links"] {
        if let Some(arr) = parent.get(nested_key).and_then(|v| v.as_array()) {
            for child in arr {
                if out.len() >= MAX_LINKS_PER_PROFILE {
                    *truncated = true;
                    return;
                }
                push_next_link(
                    child,
                    section,
                    active_header.clone(),
                    header_by_id,
                    out,
                    truncated,
                );
                traverse_nested_links(
                    child,
                    section,
                    active_header.clone(),
                    header_by_id,
                    out,
                    truncated,
                    depth + 1,
                );
            }
        }
    }
}

fn push_next_link(
    item: &Value,
    section: &str,
    active_header: Option<String>,
    header_by_id: &HashMap<String, String>,
    out: &mut Vec<RawLinkCandidate>,
    truncated: &mut bool,
) {
    if out.len() >= MAX_LINKS_PER_PROFILE {
        *truncated = true;
        return;
    }
    let Some(url) = opt_str_capped(item.get("url"), MAX_URL_CHARS) else {
        return;
    };
    let parent_id = item.get("parent").and_then(|p| {
        p.get("id")
            .and_then(|v| {
                v.as_str()
                    .map(|s| cap_chars(s, 64))
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .or_else(|| p.as_str().map(|s| cap_chars(s, 64)))
    });
    let group_header = parent_id
        .and_then(|pid| header_by_id.get(&pid).cloned())
        .or(active_header);

    let title =
        opt_str_capped(item.get("title"), MAX_TITLE_CHARS).map(|s| decode_html_entities(&s));
    let description = opt_str_capped(item.get("description"), MAX_DESC_CHARS)
        .or_else(|| {
            item.get("metaData")
                .and_then(|m| opt_str_capped(m.get("description"), MAX_DESC_CHARS))
        })
        .map(|s| decode_html_entities(&s));
    let link_type = opt_str_capped(item.get("type"), 64);
    let thumbnail_url = opt_str_capped(item.get("thumbnail"), MAX_URL_CHARS).or_else(|| {
        item.get("modifiers")
            .and_then(|m| opt_str_capped(m.get("thumbnailUrl"), MAX_URL_CHARS))
    });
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

fn parse_json_ld_into(
    html: &str,
    snap: &mut LinktreeProfileSnapshot,
    out: &mut Vec<RawLinkCandidate>,
    truncated: &mut bool,
) -> Option<String> {
    let mut warn = None;
    for caps in json_ld_re().captures_iter(html) {
        let raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let Ok(val) = serde_json::from_str::<Value>(raw) else {
            warn = Some("Malformed JSON-LD block encountered and skipped.".to_string());
            continue;
        };
        if let Some(arr) = val.as_array() {
            for item in arr {
                parse_json_ld_node(item, snap, out, truncated);
            }
        } else {
            parse_json_ld_node(&val, snap, out, truncated);
        }
    }
    warn
}

fn parse_json_ld_node(
    item: &Value,
    snap: &mut LinktreeProfileSnapshot,
    out: &mut Vec<RawLinkCandidate>,
    truncated: &mut bool,
) {
    if let Some(graph) = item.get("@graph").and_then(|v| v.as_array()) {
        for g in graph {
            parse_json_ld_node(g, snap, out, truncated);
        }
        return;
    }
    if snap.display_name.is_none() {
        snap.display_name = item
            .get("mainEntity")
            .and_then(|m| opt_str_capped(m.get("name"), MAX_TITLE_CHARS))
            .or_else(|| opt_str_capped(item.get("name"), MAX_TITLE_CHARS))
            .map(|s| decode_html_entities(&s));
    }
    if snap.bio_description.is_none() {
        snap.bio_description = item
            .get("mainEntity")
            .and_then(|m| opt_str_capped(m.get("description"), MAX_DESC_CHARS))
            .or_else(|| opt_str_capped(item.get("description"), MAX_DESC_CHARS))
            .map(|s| decode_html_entities(&s));
    }
    match item.get("significantLink") {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            if out.len() < MAX_LINKS_PER_PROFILE {
                out.push(RawLinkCandidate {
                    url: cap_chars(s.trim(), MAX_URL_CHARS),
                    source_section: "json_ld".to_string(),
                    link_type: Some("SIGNIFICANT_LINK".to_string()),
                    ..Default::default()
                });
            } else {
                *truncated = true;
            }
        }
        Some(Value::Array(arr)) => {
            for entry in arr {
                if out.len() >= MAX_LINKS_PER_PROFILE {
                    *truncated = true;
                    break;
                }
                if let Some(u) = opt_str_capped(Some(entry), MAX_URL_CHARS) {
                    out.push(RawLinkCandidate {
                        url: u,
                        source_section: "json_ld".to_string(),
                        link_type: Some("SIGNIFICANT_LINK".to_string()),
                        ..Default::default()
                    });
                }
            }
        }
        _ => {}
    }

    let same_as = item
        .get("mainEntity")
        .and_then(|m| m.get("sameAs"))
        .or_else(|| item.get("sameAs"));
    match same_as {
        Some(Value::String(u)) if !u.trim().is_empty() => {
            if out.len() < MAX_LINKS_PER_PROFILE {
                out.push(RawLinkCandidate {
                    url: cap_chars(u.trim(), MAX_URL_CHARS),
                    source_section: "json_ld".to_string(),
                    link_type: Some("SAME_AS".to_string()),
                    ..Default::default()
                });
            } else {
                *truncated = true;
            }
        }
        Some(Value::Array(arr)) => {
            for sa in arr {
                if out.len() >= MAX_LINKS_PER_PROFILE {
                    *truncated = true;
                    break;
                }
                if let Some(u) = opt_str_capped(Some(sa), MAX_URL_CHARS) {
                    out.push(RawLinkCandidate {
                        url: u,
                        source_section: "json_ld".to_string(),
                        link_type: Some("SAME_AS".to_string()),
                        ..Default::default()
                    });
                }
            }
        }
        _ => {}
    }
}

fn fill_meta_fallbacks(html: &str, snap: &mut LinktreeProfileSnapshot) {
    for m in meta_tag_re().find_iter(html) {
        let attrs = parse_attrs(m.as_str());
        let key = attrs
            .get("property")
            .or_else(|| attrs.get("name"))
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let Some(raw_val) = attrs.get("content") else {
            continue;
        };
        let val = decode_html_entities(raw_val.trim());
        if val.is_empty() {
            continue;
        }
        if key == "og:title" && snap.display_name.is_none() {
            snap.display_name = Some(cap_chars(&val, MAX_TITLE_CHARS));
        } else if (key == "og:description" || key == "description")
            && snap.bio_description.is_none()
        {
            snap.bio_description = Some(cap_chars(&val, MAX_DESC_CHARS));
        }
    }
}

fn extract_semantic_html_links(
    html: &str,
    page_url: &str,
    truncated: &mut bool,
) -> Vec<RawLinkCandidate> {
    let stripped_doc = strip_non_content_re().replace_all(html, " ");
    let page_host = Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(normalize_host))
        .map(|h| h.trim_start_matches("www.").to_string())
        .unwrap_or_default();
    let mut out = Vec::new();
    for caps in anchor_re().captures_iter(&stripped_doc) {
        let attr_str = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let attrs = parse_attrs(attr_str);
        let Some(raw_href) = attrs.get("href") else {
            continue;
        };
        let href = decode_html_entities(raw_href.trim());
        if href.is_empty() || href.len() > MAX_URL_CHARS || validate_external_url(&href).is_err() {
            continue;
        }
        let Ok(parsed) = Url::parse(&href) else {
            continue;
        };
        let host = normalize_host(parsed.host_str().unwrap_or(""));
        let bare = host.trim_start_matches("www.");
        if !page_host.is_empty() && (bare == page_host || bare.ends_with(&format!(".{page_host}")))
        {
            continue;
        }
        if out.len() >= MAX_LINKS_PER_PROFILE {
            *truncated = true;
            break;
        }
        let inner = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let stripped = html_tag_re().replace_all(inner, " ");
        let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = if !collapsed.is_empty() {
            Some(cap_chars(
                &decode_html_entities(&collapsed),
                MAX_TITLE_CHARS,
            ))
        } else {
            attrs
                .get("aria-label")
                .map(|s| cap_chars(&decode_html_entities(s.trim()), MAX_TITLE_CHARS))
                .filter(|s| !s.is_empty())
        };
        out.push(RawLinkCandidate {
            title,
            url: href,
            source_section: "semantic_html".to_string(),
            ..Default::default()
        });
    }
    out
}

fn extract_canonical_url(html: &str) -> Option<String> {
    for m in canonical_tag_re().find_iter(html) {
        let attrs = parse_attrs(m.as_str());
        let rel = attrs
            .get("rel")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if rel != "canonical" {
            continue;
        }
        let Some(raw_href) = attrs.get("href") else {
            continue;
        };
        let href = decode_html_entities(raw_href.trim());
        let Ok(mut parsed) = validate_external_url(&href) else {
            continue;
        };
        let host = normalize_host(parsed.host_str().unwrap_or(""));
        if host != "linktr.ee" && host != "www.linktr.ee" {
            continue;
        }
        parsed.set_query(None);
        parsed.set_fragment(None);
        return Some(parsed.to_string());
    }
    None
}

fn extract_username_from_url(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let seg = parsed.path_segments()?.next()?;
    let clean = seg.trim().trim_start_matches('@');
    let low = clean.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "" | "s"
            | "discover"
            | "admin"
            | "help"
            | "privacy"
            | "terms"
            | "login"
            | "register"
            | "marketplace"
    ) {
        return None;
    }
    (clean.len() <= 64).then(|| clean.to_string())
}

fn opt_str_capped(v: Option<&Value>, max_chars: usize) -> Option<String> {
    v.and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| cap_chars(s, max_chars))
}

fn opt_str_or_ts(v: Option<&Value>) -> Option<String> {
    let val = v?;
    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(cap_chars(s, 64));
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
          <head><link href="https://linktr.ee/alice?utm=ignore#top" rel="canonical"></head>
          <body>
            <script id="__NEXT_DATA__" type="application/json">
            {"props":{"pageProps":{
              "username":"alice",
              "pageTitle":"Alice &rsquo;s Links 🎬",
              "description":"Cinema &amp; Rust creator",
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
              ],
              "leapLink":{"url":"https://example.org/leap","title":"Leap"}
            }}}
            </script>
          </body>
        </html>"#;

        let out = parse_linktree_document(
            "author-001",
            "id:123",
            "https://linktr.ee/alice",
            html,
            Some(200),
            Some("\"abc\"".into()),
            None,
            Some("manual_import"),
        );
        let s = out.snapshot;
        assert_eq!(
            s.status,
            LinktreeExtractionStatus::Complete,
            "leapLink note must not downgrade Complete"
        );
        assert_eq!(
            s.extraction_method, "next_data",
            "ingest_source must not overwrite extraction_method"
        );
        assert_eq!(s.ingest_source, "manual_import");
        assert_eq!(s.canonical_url.as_deref(), Some("https://linktr.ee/alice"));
        assert!(!s
            .source_fragment_json
            .as_deref()
            .unwrap_or("")
            .contains("linktr.ee/alice"));
        assert_eq!(s.display_name.as_deref(), Some("Alice ’s Links 🎬"));
        assert_eq!(s.social_link_count, 2);
        assert_eq!(s.link_count, 5);
        assert_eq!(s.duplicate_link_count, 1);
        assert_eq!(s.unique_destination_count, 4);
        assert!(s.notes.iter().any(|n| n.contains("Leap Link")));
        assert!(s
            .links
            .iter()
            .any(|l| l.is_duplicate && l.duplicate_of_id.is_some()));
        assert!(s
            .links
            .iter()
            .any(|l| l.group_header.as_deref() == Some("Support")));
        assert!(s.links.iter().any(|l| l.normalized_url.contains("?ref=lt")));
    }

    #[test]
    fn semantic_html_fallback_never_claims_complete_and_strips_scripts() {
        let html = r#"<html><head><meta content="It's Alice" property="og:title"></head><body>
          <script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"username":"alice","links":[]}}}</script>
          <script>var x = '<a href="https://evil.example/from-script">bad</a>';</script>
          <a href="https://youtube.com/@alice">Watch</a>
        </body></html>"#;
        let out = parse_linktree_document(
            "a1",
            "id:1",
            "https://linktr.ee/alice",
            html,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(out.snapshot.status, LinktreeExtractionStatus::Partial);
        assert_eq!(out.snapshot.extraction_method, "semantic_html");
        assert_eq!(out.snapshot.display_name.as_deref(), Some("It's Alice"));
        assert_eq!(out.snapshot.link_count, 1);
        assert_eq!(out.snapshot.links[0].platform, "youtube");
    }

    #[test]
    fn rejects_arbitrary_json_and_detects_password_protection_and_truncation() {
        let junk = r#"{"error":"blocked"}"#;
        let out_junk = parse_linktree_document(
            "a",
            "id:1",
            "https://linktr.ee/x",
            junk,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(
            out_junk.snapshot.status,
            LinktreeExtractionStatus::UnsupportedStructure
        );

        let pw = r#"{"props":{"pageProps":{"hasPagePassword":true,"links":[{"url":"https://youtube.com/@teaser"}]}}}"#;
        let out_pw = parse_linktree_document(
            "a",
            "id:1",
            "https://linktr.ee/pw",
            pw,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(
            out_pw.snapshot.status,
            LinktreeExtractionStatus::AccessDenied
        );

        let big_items: Vec<String> = (0..250)
            .map(|i| format!(r#"{{"url":"https://example.org/{i}"}}"#))
            .collect();
        let big = format!(
            r#"{{"props":{{"pageProps":{{"links":[{}]}}}}}}"#,
            big_items.join(",")
        );
        let out_big = parse_linktree_document(
            "a",
            "id:1",
            "https://linktr.ee/big",
            &big,
            Some(200),
            None,
            None,
            None,
        );
        assert!(out_big.snapshot.truncated);
        assert_eq!(out_big.snapshot.link_count, 200);
        assert_eq!(out_big.snapshot.status, LinktreeExtractionStatus::Partial);
    }

    #[test]
    fn parses_json_ld_graph_and_handles_empty_or_malformed() {
        let ld = r#"<html><head><script type="application/ld+json">
          {"@graph":[{"@type":"ProfilePage","mainEntity":{"name":"Bob","sameAs":["https://youtube.com/@bob"]}}]}
        </script></head></html>"#;
        let out = parse_linktree_document(
            "author-002",
            "id:456",
            "https://linktr.ee/bob",
            ld,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(out.snapshot.extraction_method, "json_ld");
        assert_eq!(out.snapshot.link_count, 1);
        assert_eq!(out.snapshot.links[0].platform, "youtube");

        let empty_next = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"username":"empty","links":[]}}}</script></body></html>"#;
        let out2 = parse_linktree_document(
            "author-003",
            "id:789",
            "https://linktr.ee/empty",
            empty_next,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(out2.snapshot.status, LinktreeExtractionStatus::NoLinksFound);
        assert_eq!(out2.snapshot.link_count, 0);

        let bad_next = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{broken</script></body></html>"#;
        let out3 = parse_linktree_document(
            "author-004",
            "id:000",
            "https://linktr.ee/broken",
            bad_next,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(
            out3.snapshot.status,
            LinktreeExtractionStatus::UnsupportedStructure
        );
        assert!(out3
            .snapshot
            .warnings
            .iter()
            .any(|w| w.contains("Malformed __NEXT_DATA__")));
    }

    #[test]
    fn link_id_never_collides_for_duplicate_urls_with_same_position() {
        let raw = r#"{"props":{"pageProps":{"links":[
            {"url":"https://instagram.com/alice","position":0},
            {"url":"https://instagram.com/alice","position":0}
        ]}}}"#;
        let out = parse_linktree_document(
            "a1",
            "id:1",
            "https://linktr.ee/alice",
            raw,
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(out.snapshot.links.len(), 2);
        assert_ne!(out.snapshot.links[0].id, out.snapshot.links[1].id);
        assert!(out.snapshot.links[1].is_duplicate);
        assert_eq!(
            out.snapshot.links[1].duplicate_of_id.as_deref(),
            Some(out.snapshot.links[0].id.as_str())
        );
        assert_eq!(
            out.snapshot.links[0].stable_link_key,
            out.snapshot.links[1].stable_link_key
        );
    }
}
