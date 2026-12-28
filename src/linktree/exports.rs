use std::collections::BTreeMap;

use serde::Serialize;

use crate::linktree::models::LinktreeProfileSnapshot;
use crate::linktree::{PARSER_VERSION, RESEARCH_SCHEMA_VERSION};

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn opt_s(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("")
}

fn opt_b(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    }
}

pub struct AuthorExportRow {
    pub author_id: String,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub profile_url: Option<String>,
    pub status: String,
    pub verified: Option<bool>,
    pub is_private: bool,
    pub has_bio: bool,
    pub link_count: usize,
    pub has_linktree: bool,
    pub archived_video_count: usize,
    pub collection_count: usize,
}

/// Export archived authors to RFC 4180 CSV (pseudonymized internal `author_id` by default).
pub fn render_authors_csv(authors: &[AuthorExportRow], pseudonymize: bool) -> String {
    let mut out = String::from(
        "author_id,username,display_name,profile_url,status,verified,is_private,has_bio,link_count,has_linktree,archived_video_count,collection_count\n",
    );
    for a in authors {
        let uname = if pseudonymize { "" } else { opt_s(&a.username) };
        let dname = if pseudonymize { "" } else { opt_s(&a.display_name) };
        let purl = if pseudonymize { "" } else { opt_s(&a.profile_url) };
        let row = [
            csv_escape(&a.author_id),
            csv_escape(uname),
            csv_escape(dname),
            csv_escape(purl),
            csv_escape(&a.status),
            opt_b(a.verified).to_string(),
            a.is_private.to_string(),
            a.has_bio.to_string(),
            a.link_count.to_string(),
            a.has_linktree.to_string(),
            a.archived_video_count.to_string(),
            a.collection_count.to_string(),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Export Linktree profiles to RFC 4180 CSV (pseudonymized internal `author_id` by default).
pub fn render_profiles_csv(
    snapshots: &[LinktreeProfileSnapshot],
    pseudonymize: bool,
) -> String {
    let mut out = String::from(
        "snapshot_id,author_id,original_url,canonical_url,username,display_name,provider,status,extraction_method,parser_version,http_status,content_sha256,completeness,link_count,unique_destination_count,duplicate_link_count,social_link_count,is_verified,country,locale,vertical,tier,extracted_at,last_successful_at,warnings\n",
    );
    for s in snapshots {
        let orig = if pseudonymize { "" } else { &s.original_url };
        let canon = if pseudonymize { "" } else { opt_s(&s.canonical_url) };
        let uname = if pseudonymize { "" } else { opt_s(&s.username) };
        let dname = if pseudonymize { "" } else { opt_s(&s.display_name) };
        let http_s = s.http_status.map(|n| n.to_string()).unwrap_or_default();
        let row = [
            csv_escape(&s.id),
            csv_escape(&s.author_id),
            csv_escape(orig),
            csv_escape(canon),
            csv_escape(uname),
            csv_escape(dname),
            csv_escape(&s.provider),
            csv_escape(s.status.as_str()),
            csv_escape(&s.extraction_method),
            csv_escape(&s.parser_version),
            csv_escape(&http_s),
            csv_escape(opt_s(&s.content_sha256)),
            format!("{:.2}", s.completeness),
            s.link_count.to_string(),
            s.unique_destination_count.to_string(),
            s.duplicate_link_count.to_string(),
            s.social_link_count.to_string(),
            opt_b(s.is_verified).to_string(),
            csv_escape(opt_s(&s.country)),
            csv_escape(opt_s(&s.locale)),
            csv_escape(opt_s(&s.vertical)),
            csv_escape(opt_s(&s.tier)),
            csv_escape(&s.extracted_at),
            csv_escape(opt_s(&s.last_successful_at)),
            csv_escape(&s.warnings.join(" | ")),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Export individual extracted links to RFC 4180 CSV with provenance & classification confidence.
pub fn render_links_csv(
    snapshots: &[LinktreeProfileSnapshot],
    pseudonymize: bool,
) -> String {
    let mut out = String::from(
        "link_id,snapshot_id,author_id,position,source_section,group_header,link_type,title,description,original_url,normalized_url,original_hostname,registrable_domain,platform,platform_confidence,category,category_basis,icon_or_type,is_active,is_locked,is_duplicate,duplicate_of_id,validation_status,extracted_at\n",
    );
    for s in snapshots {
        for l in &s.links {
            let orig = if pseudonymize { "" } else { &l.original_url };
            let norm = if pseudonymize { "" } else { &l.normalized_url };
            let row = [
                csv_escape(&l.id),
                csv_escape(&s.id),
                csv_escape(&l.author_id),
                l.position.to_string(),
                csv_escape(&l.source_section),
                csv_escape(opt_s(&l.group_header)),
                csv_escape(opt_s(&l.link_type)),
                csv_escape(opt_s(&l.title)),
                csv_escape(opt_s(&l.description)),
                csv_escape(orig),
                csv_escape(norm),
                csv_escape(&l.original_hostname),
                csv_escape(&l.registrable_domain),
                csv_escape(&l.platform),
                csv_escape(l.platform_confidence.as_str()),
                csv_escape(&l.category),
                csv_escape(&l.category_basis),
                csv_escape(opt_s(&l.icon_or_type)),
                opt_b(l.is_active).to_string(),
                opt_b(l.is_locked).to_string(),
                l.is_duplicate.to_string(),
                csv_escape(opt_s(&l.duplicate_of_id)),
                csv_escape(&l.validation_status),
                csv_escape(&l.extracted_at),
            ];
            out.push_str(&row.join(","));
            out.push('\n');
        }
    }
    out
}

/// Export aggregate platform summary table with explicit creator & link denominators.
pub fn render_platform_summary_csv(snapshots: &[LinktreeProfileSnapshot]) -> String {
    let analyzed: Vec<&LinktreeProfileSnapshot> = snapshots
        .iter()
        .filter(|s| s.status.is_successfully_analyzed())
        .collect();
    let n_analyzed = analyzed.len();

    let mut total_links = 0usize;
    let mut by_plat: BTreeMap<String, (String, usize, std::collections::HashSet<String>, Vec<usize>)> =
        BTreeMap::new();
    for s in &analyzed {
        for l in &s.links {
            total_links += 1;
            let e = by_plat
                .entry(l.platform.clone())
                .or_insert_with(|| (l.category.clone(), 0, std::collections::HashSet::new(), Vec::new()));
            e.1 += 1;
            e.2.insert(s.author_id.clone());
            e.3.push(l.position);
        }
    }

    let mut out = String::from(
        "platform,category,link_count,creator_count,n_analyzed_profiles,pct_of_analyzed_profiles,pct_of_all_links,mean_position,first_position_count,top3_position_count\n",
    );
    for (plat, (cat, lc, creators, positions)) in by_plat {
        let cc = creators.len();
        let pct_prof = if n_analyzed > 0 { cc as f64 / n_analyzed as f64 * 100.0 } else { 0.0 };
        let pct_links = if total_links > 0 { lc as f64 / total_links as f64 * 100.0 } else { 0.0 };
        let mean_pos = if !positions.is_empty() {
            positions.iter().sum::<usize>() as f64 / positions.len() as f64
        } else {
            0.0
        };
        let first_cnt = positions.iter().filter(|&&p| p == 1).count();
        let top3_cnt = positions.iter().filter(|&&p| p <= 3).count();
        out.push_str(&format!(
            "{},{},{},{},{},{:.2},{:.2},{:.2},{},{}\n",
            csv_escape(&plat),
            csv_escape(&cat),
            lc,
            cc,
            n_analyzed,
            pct_prof,
            pct_links,
            mean_pos,
            first_cnt,
            top3_cnt
        ));
    }
    out
}

#[derive(Debug, Serialize)]
pub struct ResearchFieldSpec {
    pub dataset: &'static str,
    pub field: &'static str,
    pub data_type: &'static str,
    pub provenance: &'static str,
    pub missing_representation: &'static str,
    pub description: &'static str,
}

/// Machine-readable data dictionary shipped inside every archive (`research/data_dictionary.json`).
pub fn build_data_dictionary() -> serde_json::Value {
    let fields = vec![
        ResearchFieldSpec { dataset: "linktree_profiles", field: "snapshot_id", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Deterministic SHA-256-derived identifier for this observation." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "author_id", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Stable internal pseudonymized author identifier (joins with authors & links)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "status", data_type: "enum", provenance: "observed", missing_representation: "never_null", description: "One of: complete, partial, no_links_found, temporarily_unavailable, access_denied, rate_limited, unsupported_structure, invalid_url, network_failure, parse_failure." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "extraction_method", data_type: "enum", provenance: "observed", missing_representation: "none", description: "next_data, hydration_json, json_ld, semantic_html, manual_import, or none." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "content_sha256", data_type: "hex64", provenance: "computed", missing_representation: "empty_string", description: "SHA-256 digest of the fetched/imported raw response body for auditability." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "completeness", data_type: "float [0..1]", provenance: "computed", missing_representation: "0.00", description: "Fraction of 5 core profile facets populated (display_name, username, bio, canonical_url, >=1 link)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "extracted_at", data_type: "ISO-8601 UTC", provenance: "generated", missing_representation: "never_null", description: "Timestamp when extraction ran." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "last_successful_at", data_type: "ISO-8601 UTC", provenance: "generated", missing_representation: "empty_string", description: "Timestamp of last successful parse (empty if page was inaccessible)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "original_url", data_type: "url", provenance: "observed", missing_representation: "empty_in_pseudonymized", description: "Exact URL declared by Linktree (query parameters retained)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "normalized_url", data_type: "url", provenance: "computed", missing_representation: "empty_in_pseudonymized", description: "Lowercased scheme/host, stripped default port & trailing dot; query params preserved verbatim." },
        ResearchFieldSpec { dataset: "linktree_links", field: "registrable_domain", data_type: "string", provenance: "computed", missing_representation: "never_null", description: "Public-Suffix-aware eTLD+1 domain (common ccTLD & multi-tenant hosting subset)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "platform", data_type: "string", provenance: "inferred", missing_representation: "unknown", description: "Platform identifier matched from registry or heuristic (unknown when unmatched)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "platform_confidence", data_type: "enum", provenance: "inferred", missing_representation: "unknown", description: "confirmed, high_confidence_domain, heuristic, or unknown." },
        ResearchFieldSpec { dataset: "linktree_links", field: "category", data_type: "enum", provenance: "inferred", missing_representation: "personal_or_other", description: "Transparent analytical category (social_network, messaging_community, music_audio, creator_support, fundraising, commerce_shop, merchandising, payment, link_aggregator, code_portfolio, publishing, url_shortener, personal_website, personal_or_other)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "category_basis", data_type: "string", provenance: "inferred", missing_representation: "no_registry_match", description: "Exact rule or source hint responsible for platform classification." },
        ResearchFieldSpec { dataset: "linktree_links", field: "is_duplicate", data_type: "boolean", provenance: "computed", missing_representation: "false", description: "True if another link in the same snapshot points to the same normalized_url (duplicates are retained, never silently dropped)." },
    ];
    serde_json::json!({
        "schema_version": RESEARCH_SCHEMA_VERSION,
        "parser_version": PARSER_VERSION,
        "notes": "Direct creator handles/URLs are omitted by default in pseudonymized CSV exports. Missing values are represented as empty strings (never zeros).",
        "fields": fields,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linktree::parser::parse_linktree_document;

    #[test]
    fn exports_pseudonymized_and_non_pseudonymized_csv_and_dictionary() {
        let html = r#"<script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"username":"alice","pageTitle":"Alice","links":[
          {"id":"1","type":"CLASSIC","title":"Shop","url":"https://brand.myshopify.com/item?x=1","position":0}
        ]}}}
        </script>"#;
        let snap = parse_linktree_document("author-001", "id:1", "https://linktr.ee/alice", html, Some(200), None, None, None).snapshot;

        let anon = render_profiles_csv(&[snap.clone()], true);
        assert!(!anon.contains("alice"), "pseudonymized profile CSV must omit direct handle");
        assert!(anon.contains("author-001"));

        let full = render_profiles_csv(&[snap.clone()], false);
        assert!(full.contains("https://linktr.ee/alice"));

        let links_csv = render_links_csv(&[snap.clone()], true);
        assert!(links_csv.contains("brand.myshopify.com"));
        assert!(links_csv.contains("commerce_shop"));
        assert!(links_csv.contains("high_confidence_domain"));

        let plat_csv = render_platform_summary_csv(&[snap]);
        assert!(plat_csv.contains("shopify,commerce_shop,1,1,1,100.00,100.00,1.00,1,1"));

        let dict = build_data_dictionary();
        assert_eq!(dict["schema_version"], RESEARCH_SCHEMA_VERSION);
    }
}
