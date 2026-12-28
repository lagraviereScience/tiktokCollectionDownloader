use std::net::IpAddr;

use crate::authors::ssrf::normalize_host;
use crate::linktree::models::{LinktreeLinkRecord, PlatformConfidence};
use crate::linktree::CLASSIFIER_VERSION;

/// Multi-tenant hosting roots treated as effective creator boundaries even when they are
/// ordinary ICANN domains (e.g., `alice.substack.com` != `bob.substack.com`), while
/// infrastructure subdomains (`www.substack.com`) collapse to the root.
const MULTI_TENANT_HOSTING_ROOTS: &[&str] = &[
    "carrd.co",
    "github.io",
    "gitlab.io",
    "netlify.app",
    "vercel.app",
    "pages.dev",
    "substack.com",
    "myshopify.com",
    "blogspot.com",
    "wordpress.com",
    "tumblr.com",
    "wixsite.com",
    "webflow.io",
    "notion.site",
    "gumroad.com",
];

#[derive(Debug, Clone)]
pub struct PlatformClassification {
    pub platform: String,
    pub category: String,
    pub confidence: PlatformConfidence,
    pub basis: String,
}

struct PlatformRule {
    platform: &'static str,
    category: &'static str,
    domains: &'static [&'static str],
    social_type_hints: &'static [&'static str],
}

/// Maintainable, transparent platform classification registry.
/// Extend by adding a `PlatformRule` entry — no parser rewrite required.
const PLATFORM_RULES: &[PlatformRule] = &[
    // Social Networks
    PlatformRule {
        platform: "instagram",
        category: "social_network",
        domains: &["instagram.com", "instagr.am"],
        social_type_hints: &["INSTAGRAM"],
    },
    PlatformRule {
        platform: "youtube",
        category: "social_network",
        domains: &["youtube.com", "youtu.be", "music.youtube.com"],
        social_type_hints: &["YOUTUBE", "YOUTUBE_CHANNEL", "YOUTUBE_VIDEO"],
    },
    PlatformRule {
        platform: "tiktok",
        category: "social_network",
        domains: &["tiktok.com", "vm.tiktok.com", "vt.tiktok.com"],
        social_type_hints: &["TIKTOK", "TIKTOK_PROFILE", "TIKTOK_VIDEO"],
    },
    PlatformRule {
        platform: "twitch",
        category: "social_network",
        domains: &["twitch.tv"],
        social_type_hints: &["TWITCH"],
    },
    PlatformRule {
        platform: "x",
        category: "social_network",
        domains: &["x.com", "twitter.com"],
        social_type_hints: &["X", "TWITTER", "TWITTER_PROFILE"],
    },
    PlatformRule {
        platform: "facebook",
        category: "social_network",
        domains: &["facebook.com", "fb.com", "fb.watch"],
        social_type_hints: &["FACEBOOK"],
    },
    PlatformRule {
        platform: "linkedin",
        category: "social_network",
        domains: &["linkedin.com", "lnkd.in"],
        social_type_hints: &["LINKEDIN"],
    },
    PlatformRule {
        platform: "reddit",
        category: "social_network",
        domains: &["reddit.com", "redd.it"],
        social_type_hints: &["REDDIT"],
    },
    PlatformRule {
        platform: "pinterest",
        category: "social_network",
        domains: &["pinterest.com", "pin.it"],
        social_type_hints: &["PINTEREST"],
    },
    PlatformRule {
        platform: "snapchat",
        category: "social_network",
        domains: &["snapchat.com"],
        social_type_hints: &["SNAPCHAT"],
    },
    PlatformRule {
        platform: "threads",
        category: "social_network",
        domains: &["threads.net"],
        social_type_hints: &["THREADS"],
    },
    PlatformRule {
        platform: "bluesky",
        category: "social_network",
        domains: &["bsky.app"],
        social_type_hints: &["BLUESKY"],
    },
    PlatformRule {
        platform: "kick",
        category: "social_network",
        domains: &["kick.com"],
        social_type_hints: &["KICK"],
    },
    PlatformRule {
        platform: "vimeo",
        category: "social_network",
        domains: &["vimeo.com"],
        social_type_hints: &["VIMEO"],
    },
    PlatformRule {
        platform: "letterboxd",
        category: "social_network",
        domains: &["letterboxd.com", "boxd.it"],
        social_type_hints: &[],
    },
    // Messaging & Community
    PlatformRule {
        platform: "discord",
        category: "messaging_community",
        domains: &["discord.gg", "discord.com", "discordapp.com"],
        social_type_hints: &["DISCORD"],
    },
    PlatformRule {
        platform: "telegram",
        category: "messaging_community",
        domains: &["t.me", "telegram.me", "telegram.org"],
        social_type_hints: &["TELEGRAM"],
    },
    PlatformRule {
        platform: "whatsapp",
        category: "messaging_community",
        domains: &["wa.me", "whatsapp.com", "chat.whatsapp.com"],
        social_type_hints: &["WHATSAPP"],
    },
    PlatformRule {
        platform: "signal",
        category: "messaging_community",
        domains: &["signal.me", "signal.group"],
        social_type_hints: &["SIGNAL"],
    },
    // Music & Audio
    PlatformRule {
        platform: "spotify",
        category: "music_audio",
        domains: &["open.spotify.com", "spotify.com", "spotify.link"],
        social_type_hints: &["SPOTIFY", "SPOTIFY_PLAYLIST", "SPOTIFY_ARTIST"],
    },
    PlatformRule {
        platform: "apple_music",
        category: "music_audio",
        domains: &["music.apple.com", "podcasts.apple.com"],
        social_type_hints: &["APPLE_MUSIC", "APPLE_PODCAST"],
    },
    PlatformRule {
        platform: "soundcloud",
        category: "music_audio",
        domains: &["soundcloud.com", "on.soundcloud.com"],
        social_type_hints: &["SOUNDCLOUD"],
    },
    PlatformRule {
        platform: "bandcamp",
        category: "music_audio",
        domains: &["bandcamp.com"],
        social_type_hints: &["BANDCAMP"],
    },
    PlatformRule {
        platform: "deezer",
        category: "music_audio",
        domains: &["deezer.com"],
        social_type_hints: &["DEEZER"],
    },
    // Creator Support, Membership & Fundraising
    PlatformRule {
        platform: "patreon",
        category: "creator_support",
        domains: &["patreon.com"],
        social_type_hints: &["PATREON"],
    },
    PlatformRule {
        platform: "kofi",
        category: "creator_support",
        domains: &["ko-fi.com"],
        social_type_hints: &["KOFI", "KO_FI"],
    },
    PlatformRule {
        platform: "buymeacoffee",
        category: "creator_support",
        domains: &["buymeacoffee.com"],
        social_type_hints: &["BUYMEACOFFEE"],
    },
    PlatformRule {
        platform: "substack",
        category: "creator_support",
        domains: &["substack.com"],
        social_type_hints: &["SUBSTACK"],
    },
    PlatformRule {
        platform: "tipeee",
        category: "creator_support",
        domains: &["tipeee.com", "fr.tipeee.com"],
        social_type_hints: &["TIPEEE"],
    },
    PlatformRule {
        platform: "gofundme",
        category: "fundraising",
        domains: &["gofundme.com", "gofund.me"],
        social_type_hints: &["GOFUNDME"],
    },
    PlatformRule {
        platform: "ulule",
        category: "fundraising",
        domains: &["ulule.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "onlyfans",
        category: "creator_support",
        domains: &["onlyfans.com"],
        social_type_hints: &["ONLYFANS"],
    },
    PlatformRule {
        platform: "fansly",
        category: "creator_support",
        domains: &["fansly.com"],
        social_type_hints: &[],
    },
    // Commerce, Shops, Merch & Payments
    PlatformRule {
        platform: "shopify",
        category: "commerce_shop",
        domains: &["myshopify.com", "shopify.com"],
        social_type_hints: &["SHOPIFY"],
    },
    PlatformRule {
        platform: "etsy",
        category: "commerce_shop",
        domains: &["etsy.com"],
        social_type_hints: &["ETSY"],
    },
    PlatformRule {
        platform: "amazon",
        category: "commerce_shop",
        domains: &[
            "amazon.com",
            "amazon.fr",
            "amazon.co.uk",
            "amazon.de",
            "amazon.es",
            "amzn.to",
        ],
        social_type_hints: &["AMAZON"],
    },
    PlatformRule {
        platform: "gumroad",
        category: "commerce_shop",
        domains: &["gumroad.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "redbubble",
        category: "merchandising",
        domains: &["redbubble.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "spring",
        category: "merchandising",
        domains: &["teespring.com", "spri.ng"],
        social_type_hints: &["SPRING"],
    },
    PlatformRule {
        platform: "fourthwall",
        category: "merchandising",
        domains: &["fourthwall.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "depop",
        category: "commerce_shop",
        domains: &["depop.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "vinted",
        category: "commerce_shop",
        domains: &["vinted.fr", "vinted.com", "vinted.co.uk"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "paypal",
        category: "payment",
        domains: &["paypal.me", "paypal.com"],
        social_type_hints: &["PAYPAL"],
    },
    PlatformRule {
        platform: "stripe",
        category: "payment",
        domains: &["buy.stripe.com", "stripe.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "venmo",
        category: "payment",
        domains: &["venmo.com"],
        social_type_hints: &["VENMO"],
    },
    // Link Aggregators
    PlatformRule {
        platform: "linktree",
        category: "link_aggregator",
        domains: &["linktr.ee"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "beacons",
        category: "link_aggregator",
        domains: &["beacons.ai"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "biosite",
        category: "link_aggregator",
        domains: &["bio.site"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "carrd",
        category: "link_aggregator",
        domains: &["carrd.co"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "bento",
        category: "link_aggregator",
        domains: &["bento.me"],
        social_type_hints: &[],
    },
    // Code & Portfolio
    PlatformRule {
        platform: "github",
        category: "code_portfolio",
        domains: &["github.com", "github.io"],
        social_type_hints: &["GITHUB"],
    },
    PlatformRule {
        platform: "gitlab",
        category: "code_portfolio",
        domains: &["gitlab.com", "gitlab.io"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "behance",
        category: "code_portfolio",
        domains: &["behance.net"],
        social_type_hints: &["BEHANCE"],
    },
    PlatformRule {
        platform: "dribbble",
        category: "code_portfolio",
        domains: &["dribbble.com"],
        social_type_hints: &[],
    },
    PlatformRule {
        platform: "medium",
        category: "publishing",
        domains: &["medium.com"],
        social_type_hints: &["MEDIUM"],
    },
    PlatformRule {
        platform: "notion",
        category: "personal_website",
        domains: &["notion.so", "notion.site"],
        social_type_hints: &[],
    },
    // URL Shorteners (flagged explicitly so researchers never miscount them as destinations)
    PlatformRule {
        platform: "url_shortener",
        category: "url_shortener",
        domains: &[
            "bit.ly",
            "tinyurl.com",
            "t.co",
            "goo.gl",
            "rb.gy",
            "shorturl.at",
            "buff.ly",
            "is.gd",
            "ow.ly",
            "cutt.ly",
        ],
        social_type_hints: &[],
    },
];

/// Extract the registrable domain (eTLD+1) using an embedded multi-part public-suffix table.
/// Extract the registrable domain (eTLD+1) using the **full Mozilla Public Suffix List**
/// compiled into native Rust via the `psl` crate (zero runtime network access), plus
/// multi-tenant creator-space preservation (`alice.substack.com`, `brand.myshopify.com`,
/// while collapsing infrastructure `www.`/`m.` prefixes to the root domain).
pub fn extract_registrable_domain(raw_host: &str) -> String {
    let host = normalize_host(raw_host);
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return host;
    }

    // Check explicit multi-tenant creator hosting roots first (collapsing www./m./app. to root).
    for root in MULTI_TENANT_HOSTING_ROOTS {
        if host == *root {
            return (*root).to_string();
        }
        let suffix = format!(".{root}");
        if let Some(sub) = host.strip_suffix(&suffix) {
            let tenant = sub.split('.').next_back().unwrap_or("");
            if tenant.is_empty()
                || matches!(tenant, "www" | "m" | "app" | "help" | "support" | "docs")
            {
                return (*root).to_string();
            }
            return format!("{tenant}.{root}");
        }
    }

    if let Some(dom) = psl::domain(host.as_bytes()) {
        if let Ok(s) = std::str::from_utf8(dom.as_bytes()) {
            return s.to_string();
        }
    }
    host
}

/// True when a registrable domain could identify an individual creator on a custom or
/// multi-tenant subdomain (used to generalize domains in pseudonymized research exports).
pub fn is_multi_tenant_or_custom_domain(registrable_domain: &str, platform: &str) -> bool {
    if platform == "unknown" || platform == "online_shop" || platform == "newsletter" {
        return true;
    }
    let bare = normalize_host(registrable_domain);
    MULTI_TENANT_HOSTING_ROOTS
        .iter()
        .any(|root| bare.ends_with(&format!(".{root}")))
}

/// Generalize potentially identifying creator domains in pseudonymized CSV/JSON exports.
pub fn generalize_domain_for_pseudonymization(registrable_domain: &str, platform: &str) -> String {
    if platform != "unknown" && !is_multi_tenant_or_custom_domain(registrable_domain, platform) {
        return registrable_domain.to_string();
    }
    for root in MULTI_TENANT_HOSTING_ROOTS {
        if registrable_domain.ends_with(&format!(".{root}")) {
            return format!("[tenant].{root}");
        }
    }
    "[custom_domain]".to_string()
}

/// Re-run the current platform classification registry & PSL domain extractor over an
/// already-archived link record WITHOUT re-fetching the original Linktree page.
#[allow(dead_code)] // Public offline reclassification helper used by research tooling/tests.
pub fn reclassify_link_record(rec: &mut LinktreeLinkRecord) {
    rec.registrable_domain = extract_registrable_domain(&rec.original_hostname);
    let cls = classify_destination(
        &rec.original_hostname,
        rec.icon_or_type.as_deref().or(rec.link_type.as_deref()),
        rec.title.as_deref(),
    );
    rec.platform = cls.platform;
    rec.platform_confidence = cls.confidence;
    rec.category = cls.category;
    rec.category_basis = cls.basis;
    rec.classifier_version = CLASSIFIER_VERSION.to_string();
}

/// Classify a destination URL transparently, keeping source-declared `icon_or_type`,
/// domain match, confidence level, and analytical category strictly distinct.
pub fn classify_destination(
    hostname: &str,
    icon_or_type: Option<&str>,
    title_hint: Option<&str>,
) -> PlatformClassification {
    let host = normalize_host(hostname);
    let upper_type = icon_or_type.map(|s| s.trim().to_ascii_uppercase());

    // 1. Check domain registry (strongest objective signal)
    for rule in PLATFORM_RULES {
        if let Some(matched_dom) = rule
            .domains
            .iter()
            .find(|d| host == **d || host.ends_with(&format!(".{}", *d)))
        {
            let type_corroborates = upper_type
                .as_deref()
                .map(|t| rule.social_type_hints.contains(&t))
                .unwrap_or(false);
            let (confidence, basis) = if type_corroborates {
                (
                    PlatformConfidence::Confirmed,
                    format!(
                        "source_type:{}+domain:{matched_dom}",
                        upper_type.unwrap_or_default()
                    ),
                )
            } else {
                (
                    PlatformConfidence::HighConfidenceDomain,
                    format!("registry:{matched_dom}"),
                )
            };
            return PlatformClassification {
                platform: rule.platform.to_string(),
                category: rule.category.to_string(),
                confidence,
                basis,
            };
        }
    }

    // 2. Check heuristic signals (e.g., Linktree social type hint or obvious shop subdomain)
    if let Some(ref ut) = upper_type {
        for rule in PLATFORM_RULES {
            if rule.social_type_hints.contains(&ut.as_str()) {
                return PlatformClassification {
                    platform: rule.platform.to_string(),
                    category: rule.category.to_string(),
                    confidence: PlatformConfidence::Heuristic,
                    basis: format!("source_type_only:{ut}"),
                };
            }
        }
        if ut == "EMAIL_ADDRESS" || ut == "EMAIL" {
            return PlatformClassification {
                platform: "email".to_string(),
                category: "messaging_community".to_string(),
                confidence: PlatformConfidence::Heuristic,
                basis: format!("source_type:{ut}"),
            };
        }
    }

    let lower_title = title_hint.unwrap_or("").to_ascii_lowercase();
    if host.starts_with("shop.") || host.starts_with("store.") || host.starts_with("merch.") {
        return PlatformClassification {
            platform: "online_shop".to_string(),
            category: "commerce_shop".to_string(),
            confidence: PlatformConfidence::Heuristic,
            basis: "subdomain_prefix:shop/store/merch".to_string(),
        };
    }
    if host.starts_with("newsletter.")
        || (lower_title.contains("newsletter") && !lower_title.contains("unsubscribe"))
    {
        return PlatformClassification {
            platform: "newsletter".to_string(),
            category: "publishing".to_string(),
            confidence: PlatformConfidence::Heuristic,
            basis: "keyword_hint:newsletter".to_string(),
        };
    }

    // 3. Honest Unknown classification (never silently pretend an unknown site is known!)
    PlatformClassification {
        platform: "unknown".to_string(),
        category: "personal_or_other".to_string(),
        confidence: PlatformConfidence::Unknown,
        basis: "no_registry_match".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_registrable_domains_with_full_psl_and_multitenant_hosts() {
        assert_eq!(
            extract_registrable_domain("www.instagram.com"),
            "instagram.com"
        );
        assert_eq!(
            extract_registrable_domain("shop.brand.co.uk."),
            "brand.co.uk"
        );
        assert_eq!(extract_registrable_domain("a.b.c.tokyo.jp"), "c.tokyo.jp");
        assert_eq!(
            extract_registrable_domain("sub.example.com.br"),
            "example.com.br"
        );
        assert_eq!(
            extract_registrable_domain("sub.alice.github.io"),
            "alice.github.io"
        );
        assert_eq!(
            extract_registrable_domain("mystore.myshopify.com"),
            "mystore.myshopify.com"
        );
        assert_eq!(
            extract_registrable_domain("www.substack.com"),
            "substack.com"
        );
        assert_eq!(
            extract_registrable_domain("alice.substack.com"),
            "alice.substack.com"
        );
        assert_eq!(
            extract_registrable_domain("news.creator.com.au"),
            "creator.com.au"
        );
        assert_eq!(
            extract_registrable_domain("alice.carrd.co"),
            "alice.carrd.co"
        );
        assert_eq!(
            extract_registrable_domain("xn--bcher-kva.example"),
            "xn--bcher-kva.example"
        );
        assert_eq!(extract_registrable_domain("93.184.216.34"), "93.184.216.34");
        assert_eq!(
            generalize_domain_for_pseudonymization("alice.myshopify.com", "shopify"),
            "[tenant].myshopify.com"
        );
        assert_eq!(
            generalize_domain_for_pseudonymization("instagram.com", "instagram"),
            "instagram.com"
        );
        assert_eq!(
            generalize_domain_for_pseudonymization("alice-blog.org", "unknown"),
            "[custom_domain]"
        );
    }

    #[test]
    fn ground_truth_platform_classification_accuracy_suite() {
        // Controlled ground-truth corpus measuring accuracy, false positives, and false negatives
        type ClassCase<'a> = (
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            &'a str,
            &'a str,
            PlatformConfidence,
        );
        let cases: &[ClassCase<'_>] = &[
            (
                "www.instagram.com",
                Some("INSTAGRAM"),
                None,
                "instagram",
                "social_network",
                PlatformConfidence::Confirmed,
            ),
            (
                "youtu.be",
                None,
                None,
                "youtube",
                "social_network",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "tiktok.com",
                Some("TIKTOK"),
                None,
                "tiktok",
                "social_network",
                PlatformConfidence::Confirmed,
            ),
            (
                "discord.gg",
                None,
                None,
                "discord",
                "messaging_community",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "open.spotify.com",
                Some("SPOTIFY"),
                None,
                "spotify",
                "music_audio",
                PlatformConfidence::Confirmed,
            ),
            (
                "ko-fi.com",
                None,
                None,
                "kofi",
                "creator_support",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "www.patreon.com",
                None,
                None,
                "patreon",
                "creator_support",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "brand.myshopify.com",
                None,
                None,
                "shopify",
                "commerce_shop",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "paypal.me",
                None,
                None,
                "paypal",
                "payment",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "bit.ly",
                None,
                None,
                "url_shortener",
                "url_shortener",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "boxd.it",
                None,
                None,
                "letterboxd",
                "social_network",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "fr.tipeee.com",
                None,
                None,
                "tipeee",
                "creator_support",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "www.ulule.com",
                None,
                None,
                "ulule",
                "fundraising",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "github.com",
                Some("GITHUB"),
                None,
                "github",
                "code_portfolio",
                PlatformConfidence::Confirmed,
            ),
            (
                "t.me",
                None,
                None,
                "telegram",
                "messaging_community",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "wa.me",
                None,
                None,
                "whatsapp",
                "messaging_community",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "x.com",
                None,
                None,
                "x",
                "social_network",
                PlatformConfidence::HighConfidenceDomain,
            ),
            (
                "twitter.com",
                Some("TWITTER"),
                None,
                "x",
                "social_network",
                PlatformConfidence::Confirmed,
            ),
            (
                "shop.example-artist.com",
                None,
                None,
                "online_shop",
                "commerce_shop",
                PlatformConfidence::Heuristic,
            ),
            (
                "alice-portfolio.org",
                None,
                Some("My Work"),
                "unknown",
                "personal_or_other",
                PlatformConfidence::Unknown,
            ),
            (
                "example.org",
                Some("YOUTUBE"),
                None,
                "youtube",
                "social_network",
                PlatformConfidence::Heuristic,
            ),
            (
                "totally-unlisted-site.xyz",
                None,
                None,
                "unknown",
                "personal_or_other",
                PlatformConfidence::Unknown,
            ),
        ];

        let mut correct = 0usize;
        for (host, hint, title, exp_plat, exp_cat, exp_conf) in cases {
            let got = classify_destination(host, *hint, *title);
            if got.platform == *exp_plat && got.category == *exp_cat && got.confidence == *exp_conf
            {
                correct += 1;
            } else {
                panic!(
                    "classification mismatch for {host}: got ({}, {}, {:?}) expected ({exp_plat}, {exp_cat}, {exp_conf:?})",
                    got.platform, got.category, got.confidence
                );
            }
        }
        assert_eq!(correct, cases.len());
    }
}
