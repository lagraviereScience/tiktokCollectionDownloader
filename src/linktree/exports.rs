use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::linktree::classifier::generalize_domain_for_pseudonymization;
use crate::linktree::models::LinktreeProfileSnapshot;
use crate::linktree::{CLASSIFIER_VERSION, PARSER_VERSION, RESEARCH_SCHEMA_VERSION};

/// RFC 4180 quoting PLUS spreadsheet formula injection neutralization (CWE-1236) for text fields.
/// Numeric values must be formatted separately so negative numbers are never prefixed.
fn csv_text(field: &str) -> String {
    let cleaned = field.replace('\0', "");
    let trimmed = cleaned.trim_start();
    let needs_prefix = cleaned.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || trimmed.starts_with(['=', '+', '-', '@']);
    let safe = if needs_prefix {
        format!("'{cleaned}")
    } else {
        cleaned
    };
    if safe.contains(',') || safe.contains('"') || safe.contains('\n') || safe.contains('\r') {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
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

/// Export archived authors to RFC 4180 CSV (CRLF, formula-safe, pseudonymized by default).
pub fn render_authors_csv(authors: &[AuthorExportRow], pseudonymize: bool) -> String {
    let mut out = String::from(
        "author_id,username,display_name,profile_url,status,verified,is_private,has_bio,link_count,has_linktree,archived_video_count,collection_count\r\n",
    );
    for a in authors {
        let row = [
            csv_text(&a.author_id),
            csv_text(if pseudonymize { "" } else { opt_s(&a.username) }),
            csv_text(if pseudonymize {
                ""
            } else {
                opt_s(&a.display_name)
            }),
            csv_text(if pseudonymize {
                ""
            } else {
                opt_s(&a.profile_url)
            }),
            csv_text(&a.status),
            opt_b(a.verified).to_string(),
            a.is_private.to_string(),
            a.has_bio.to_string(),
            a.link_count.to_string(),
            a.has_linktree.to_string(),
            a.archived_video_count.to_string(),
            a.collection_count.to_string(),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Export Linktree profiles (and optional historical observations) to RFC 4180 CSV.
pub fn render_profiles_csv(
    snapshots: &[LinktreeProfileSnapshot],
    latest_ids: &HashSet<String>,
    pseudonymize: bool,
) -> String {
    let mut out = String::from(
        "snapshot_id,is_latest,author_id,original_url,canonical_url,username,display_name,provider,status,extraction_method,ingest_source,parser_version,classifier_version,strategies_attempted,truncated,http_status,content_sha256,completeness,link_count,unique_destination_count,duplicate_link_count,social_link_count,is_verified,has_page_password,has_sensitive_content,country,locale,vertical,tier,linktree_created_at,linktree_updated_at,extracted_at,last_successful_at,warning_count,warnings\r\n",
    );
    for s in snapshots {
        let http_s = s.http_status.map(|n| n.to_string()).unwrap_or_default();
        let warns_joined = if pseudonymize {
            String::new()
        } else {
            s.warnings.join(" | ")
        };
        let row = [
            csv_text(&s.id),
            latest_ids.contains(&s.id).to_string(),
            csv_text(&s.author_id),
            csv_text(if pseudonymize { "" } else { &s.original_url }),
            csv_text(if pseudonymize {
                ""
            } else {
                opt_s(&s.canonical_url)
            }),
            csv_text(if pseudonymize { "" } else { opt_s(&s.username) }),
            csv_text(if pseudonymize {
                ""
            } else {
                opt_s(&s.display_name)
            }),
            csv_text(&s.provider),
            csv_text(s.status.as_str()),
            csv_text(&s.extraction_method),
            csv_text(&s.ingest_source),
            csv_text(&s.parser_version),
            csv_text(&s.classifier_version),
            csv_text(&s.strategies_attempted.join(";")),
            s.truncated.to_string(),
            http_s,
            csv_text(if pseudonymize {
                ""
            } else {
                opt_s(&s.content_sha256)
            }),
            format!("{:.2}", s.completeness),
            s.link_count.to_string(),
            s.unique_destination_count.to_string(),
            s.duplicate_link_count.to_string(),
            s.social_link_count.to_string(),
            opt_b(s.is_verified).to_string(),
            opt_b(s.has_page_password).to_string(),
            opt_b(s.has_sensitive_content).to_string(),
            csv_text(opt_s(&s.country)),
            csv_text(opt_s(&s.locale)),
            csv_text(opt_s(&s.vertical)),
            csv_text(opt_s(&s.tier)),
            csv_text(opt_s(&s.linktree_created_at)),
            csv_text(opt_s(&s.linktree_updated_at)),
            csv_text(&s.extracted_at),
            csv_text(opt_s(&s.last_successful_at)),
            s.warnings.len().to_string(),
            csv_text(&warns_joined),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Export individual extracted links to RFC 4180 CSV with full provenance & classification confidence.
pub fn render_links_csv(snapshots: &[LinktreeProfileSnapshot], pseudonymize: bool) -> String {
    let mut out = String::from(
        "link_id,stable_link_key,snapshot_id,author_id,position,source_section,group_header,link_type,title,description,original_url,normalized_url,original_hostname,registrable_domain,resolved_hostname,platform,platform_confidence,category,category_basis,classifier_version,icon_or_type,has_thumbnail,is_active,is_locked,is_duplicate,duplicate_of_id,validation_status,extracted_at\r\n",
    );
    for s in snapshots {
        for l in &s.links {
            let domain_out = if pseudonymize {
                generalize_domain_for_pseudonymization(&l.registrable_domain, &l.platform)
            } else {
                l.registrable_domain.clone()
            };
            let row = [
                csv_text(&l.id),
                csv_text(&l.stable_link_key),
                csv_text(&s.id),
                csv_text(&l.author_id),
                l.position.to_string(),
                csv_text(&l.source_section),
                csv_text(if pseudonymize {
                    ""
                } else {
                    opt_s(&l.group_header)
                }),
                csv_text(opt_s(&l.link_type)),
                csv_text(if pseudonymize { "" } else { opt_s(&l.title) }),
                csv_text(if pseudonymize {
                    ""
                } else {
                    opt_s(&l.description)
                }),
                csv_text(if pseudonymize { "" } else { &l.original_url }),
                csv_text(if pseudonymize { "" } else { &l.normalized_url }),
                csv_text(if pseudonymize {
                    ""
                } else {
                    &l.original_hostname
                }),
                csv_text(&domain_out),
                csv_text(if pseudonymize {
                    ""
                } else {
                    opt_s(&l.resolved_hostname)
                }),
                csv_text(&l.platform),
                csv_text(l.platform_confidence.as_str()),
                csv_text(&l.category),
                csv_text(&l.category_basis),
                csv_text(&l.classifier_version),
                csv_text(opt_s(&l.icon_or_type)),
                l.thumbnail_url.is_some().to_string(),
                opt_b(l.is_active).to_string(),
                opt_b(l.is_locked).to_string(),
                l.is_duplicate.to_string(),
                csv_text(opt_s(&l.duplicate_of_id)),
                csv_text(&l.validation_status),
                csv_text(&l.extracted_at),
            ];
            out.push_str(&row.join(","));
            out.push_str("\r\n");
        }
    }
    out
}

/// Export aggregate platform summary table with corrected denominators:
/// - Unique creators (`n_analyzed_creators`) distinct from analyzed profile URLs (`n_analyzed_profiles`).
/// - Duplicate occurrences separated from unique destination links.
/// - Position statistics computed strictly on primary `source_section == "links"`.
/// - Grouped by `(platform, category)` so multi-category mappings are never collapsed.
pub fn render_platform_summary_csv(snapshots: &[LinktreeProfileSnapshot]) -> String {
    let analyzed: Vec<&LinktreeProfileSnapshot> = snapshots
        .iter()
        .filter(|s| s.status.is_successfully_analyzed())
        .collect();
    let n_analyzed_profiles = analyzed.len();
    let analyzed_creators: HashSet<&str> = analyzed.iter().map(|s| s.author_id.as_str()).collect();
    let n_analyzed_creators = analyzed_creators.len();

    let mut total_unique_links = 0usize;
    let mut total_occurrences = 0usize;
    type PlatformSummaryAgg = (usize, usize, HashSet<String>, Vec<usize>, usize, usize);
    let mut by_key: BTreeMap<(String, String), PlatformSummaryAgg> = BTreeMap::new();

    for s in &analyzed {
        for l in &s.links {
            total_occurrences += 1;
            if !l.is_duplicate {
                total_unique_links += 1;
            }
            let e = by_key
                .entry((l.platform.clone(), l.category.clone()))
                .or_insert_with(|| (0, 0, HashSet::new(), Vec::new(), 0, 0));
            e.0 += 1; // total occurrences
            if !l.is_duplicate {
                e.1 += 1; // unique destinations
            }
            e.2.insert(s.author_id.clone());
            if l.source_section == "links" && !l.is_duplicate && l.position > 0 {
                e.3.push(l.position);
            }
            match l.platform_confidence {
                crate::linktree::PlatformConfidence::Confirmed
                | crate::linktree::PlatformConfidence::HighConfidenceDomain => e.4 += 1,
                _ => e.5 += 1,
            }
        }
    }

    let mut out = String::from(
        "platform,category,total_link_occurrences,unique_link_count,creator_count,n_analyzed_creators,n_analyzed_profiles,pct_of_analyzed_creators,pct_of_unique_links,pct_of_all_occurrences,high_conf_links,heuristic_or_unknown_links,primary_mean_position,primary_first_count,primary_top3_count\r\n",
    );
    for ((plat, cat), (occ, uniq, creators, positions, hi_conf, lo_conf)) in by_key {
        let cc = creators.len();
        let pct_creators = if n_analyzed_creators > 0 {
            cc as f64 / n_analyzed_creators as f64 * 100.0
        } else {
            0.0
        };
        let pct_uniq = if total_unique_links > 0 {
            uniq as f64 / total_unique_links as f64 * 100.0
        } else {
            0.0
        };
        let pct_occ = if total_occurrences > 0 {
            occ as f64 / total_occurrences as f64 * 100.0
        } else {
            0.0
        };
        let mean_pos = if !positions.is_empty() {
            format!(
                "{:.2}",
                positions.iter().sum::<usize>() as f64 / positions.len() as f64
            )
        } else {
            String::new()
        };
        let first_cnt = positions.iter().filter(|&&p| p == 1).count();
        let top3_cnt = positions.iter().filter(|&&p| p <= 3).count();
        let row = [
            csv_text(&plat),
            csv_text(&cat),
            occ.to_string(),
            uniq.to_string(),
            cc.to_string(),
            n_analyzed_creators.to_string(),
            n_analyzed_profiles.to_string(),
            format!("{pct_creators:.2}"),
            format!("{pct_uniq:.2}"),
            format!("{pct_occ:.2}"),
            hi_conf.to_string(),
            lo_conf.to_string(),
            mean_pos,
            first_cnt.to_string(),
            top3_cnt.to_string(),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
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

/// Complete machine-readable data dictionary shipped inside every archive (`research/data_dictionary.json`).
pub fn build_data_dictionary() -> serde_json::Value {
    let fields = vec![
        ResearchFieldSpec { dataset: "authors", field: "author_id", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Per-archive pseudonymized creator ID (author-001..N). Scope: single archive; joins authors, profiles, and links." },
        ResearchFieldSpec { dataset: "authors", field: "status", data_type: "enum", provenance: "observed", missing_representation: "never_null", description: "Author profile extraction status (complete, partial, private, unavailable, failed)." },
        ResearchFieldSpec { dataset: "authors", field: "has_linktree", data_type: "boolean", provenance: "observed", missing_representation: "false", description: "Whether at least one public Linktree URL was discovered for this creator." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "snapshot_id", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Unique nonced observation ID for this fetch or manual import." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "is_latest", data_type: "boolean", provenance: "computed", missing_representation: "false", description: "True for the latest successful (or latest attempt if none succeeded) observation per author+URL." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "status", data_type: "enum", provenance: "observed", missing_representation: "never_null", description: "One of: complete, partial, no_links_found, not_found, temporarily_unavailable, access_denied, rate_limited, unsupported_structure, invalid_url, network_failure, parse_failure." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "extraction_method", data_type: "enum", provenance: "observed", missing_representation: "none", description: "Actual parser strategy that extracted data (next_data, hydration_json, json_ld, semantic_html, none)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "ingest_source", data_type: "enum", provenance: "observed", missing_representation: "never_null", description: "Origin of the document (live_fetch, cache, not_modified_304, manual_import)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "parser_version", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Parser version identifier (reproducibility)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "classifier_version", data_type: "string", provenance: "generated", missing_representation: "never_null", description: "Platform classification registry version (reproducibility & reclassification)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "strategies_attempted", data_type: "semicolon list", provenance: "observed", missing_representation: "empty_string", description: "Ordered list of parser strategies executed on the response." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "truncated", data_type: "boolean", provenance: "observed", missing_representation: "false", description: "True if profile exceeded MAX_LINKS_PER_PROFILE (200)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "content_sha256", data_type: "hex64", provenance: "computed", missing_representation: "empty_in_pseudonymized", description: "SHA-256 digest of raw fetched/imported response body (omitted in pseudonymized exports)." },
        ResearchFieldSpec { dataset: "linktree_profiles", field: "completeness", data_type: "float [0..1]", provenance: "computed", missing_representation: "0.00", description: "Fraction of 5 core profile facets populated (display_name, username, bio, canonical_url, >=1 link)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "stable_link_key", data_type: "string", provenance: "computed", missing_representation: "never_null", description: "Cross-snapshot key derived from (source_section, normalized_url) for longitudinal joins." },
        ResearchFieldSpec { dataset: "linktree_links", field: "position", data_type: "integer", provenance: "observed", missing_representation: "empty_string", description: "1-based display order scoped to source_section." },
        ResearchFieldSpec { dataset: "linktree_links", field: "registrable_domain", data_type: "string", provenance: "computed", missing_representation: "never_null", description: "Full Mozilla PSL eTLD+1 domain; generalized as [tenant].<root> or [custom_domain] in pseudonymized exports." },
        ResearchFieldSpec { dataset: "linktree_links", field: "platform", data_type: "string", provenance: "inferred", missing_representation: "unknown", description: "Platform matched from registry or heuristic (unknown when unmatched)." },
        ResearchFieldSpec { dataset: "linktree_links", field: "platform_confidence", data_type: "enum", provenance: "inferred", missing_representation: "unknown", description: "confirmed, high_confidence_domain, heuristic, or unknown." },
        ResearchFieldSpec { dataset: "linktree_links", field: "category", data_type: "enum", provenance: "inferred", missing_representation: "personal_or_other", description: "Analytical destination category." },
        ResearchFieldSpec { dataset: "linktree_links", field: "category_basis", data_type: "string", provenance: "inferred", missing_representation: "no_registry_match", description: "Exact registry domain or heuristic rule responsible for classification." },
        ResearchFieldSpec { dataset: "linktree_links", field: "is_duplicate", data_type: "boolean", provenance: "computed", missing_representation: "false", description: "True if another link in the same snapshot targets the same normalized_url (retained, never dropped)." },
        ResearchFieldSpec { dataset: "platform_summary", field: "pct_of_analyzed_creators", data_type: "float [0..100]", provenance: "computed", missing_representation: "0.00", description: "Unique creators linking this platform divided by n_analyzed_creators." },
        ResearchFieldSpec { dataset: "platform_summary", field: "primary_mean_position", data_type: "float", provenance: "computed", missing_representation: "empty_string", description: "Mean 1-based position across primary 'links' section only (social icons excluded)." },
    ];
    serde_json::json!({
        "schema_version": RESEARCH_SCHEMA_VERSION,
        "parser_version": PARSER_VERSION,
        "classifier_version": CLASSIFIER_VERSION,
        "csv_format": "RFC 4180 (CRLF, UTF-8, formula-injection neutralized with leading apostrophe on =,+,-,@,tab,CR text prefixes)",
        "pseudonymization_notes": "Default exports omit direct handles, URLs, free-text titles/descriptions/group_headers/warnings, content_sha256, and generalize custom or multi-tenant creator domains.",
        "fields": fields,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linktree::parser::parse_linktree_document;

    #[test]
    fn exports_formula_safe_pseudonymized_csv_and_fixed_platform_summary() {
        let html = r#"<script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"username":"alice","pageTitle":"=CMD|' /C calc'!A0","links":[
          {"id":"1","type":"CLASSIC","title":"=HYPERLINK(\"http://evil\")","url":"https://brand.myshopify.com/item?x=1","position":0},
          {"id":"2","type":"CLASSIC","title":"Dup","url":"https://brand.myshopify.com/item?x=1","position":1}
        ],"socialLinks":[
          {"type":"INSTAGRAM","url":"https://instagram.com/alice"}
        ]}}}
        </script>"#;
        let snap = parse_linktree_document(
            "author-001",
            "id:1",
            "https://linktr.ee/alice",
            html,
            Some(200),
            None,
            None,
            None,
        )
        .snapshot;
        let latest = HashSet::from([snap.id.clone()]);

        let anon = render_profiles_csv(std::slice::from_ref(&snap), &latest, true);
        assert!(anon.contains("\r\n"), "CSV must use RFC 4180 CRLF");
        assert!(
            !anon.contains("alice"),
            "pseudonymized profile CSV must omit handle"
        );
        assert!(
            !anon.contains("=CMD"),
            "pseudonymized profile CSV must omit display_name"
        );

        let full = render_profiles_csv(std::slice::from_ref(&snap), &latest, false);
        assert!(
            full.contains("'=CMD|' /C calc'!A0"),
            "formula injection must be neutralized"
        );

        let links_anon = render_links_csv(std::slice::from_ref(&snap), true);
        assert!(
            links_anon.contains("[tenant].myshopify.com"),
            "multi-tenant domain must be generalized"
        );
        assert!(!links_anon.contains("brand.myshopify.com"));
        assert!(!links_anon.contains("HYPERLINK"));

        let links_full = render_links_csv(std::slice::from_ref(&snap), false);
        assert!(
            links_full.contains("'=HYPERLINK"),
            "formula prefix in title must be neutralized"
        );

        let plat_csv = render_platform_summary_csv(&[snap]);
        // shopify: 2 occurrences, 1 unique, 1/1 creator (100%), primary_mean_position=1.00
        assert!(
            plat_csv.contains("shopify,commerce_shop,2,1,1,1,1,100.00,50.00,66.67,2,0,1.00,1,1"),
            "got: {plat_csv}"
        );
        // instagram social_link has empty primary_mean_position!
        assert!(
            plat_csv.contains("instagram,social_network,1,1,1,1,1,100.00,50.00,33.33,1,0,,0,0"),
            "got: {plat_csv}"
        );

        let dict = build_data_dictionary();
        assert_eq!(dict["schema_version"], RESEARCH_SCHEMA_VERSION);
        assert_eq!(dict["classifier_version"], CLASSIFIER_VERSION);
    }
}
