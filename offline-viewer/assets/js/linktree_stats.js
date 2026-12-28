(function () {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";
  const BAR_PALETTE = [
    "var(--accent)", "#3b82f6", "#10b981", "#f59e0b", "#8b5cf6", "#ec4899", "#06b6d4", "#84cc16",
  ];

  const CATEGORY_LABELS = new Map([
    ["social_network", "Social network"],
    ["messaging_community", "Messaging & community"],
    ["music_audio", "Music & audio"],
    ["creator_support", "Creator support"],
    ["fundraising", "Fundraising & charity"],
    ["commerce_shop", "Commerce & shop"],
    ["merchandising", "Merchandising"],
    ["payment", "Payment link"],
    ["link_aggregator", "Link aggregator"],
    ["code_portfolio", "Code & portfolio"],
    ["publishing", "Publishing & newsletter"],
    ["url_shortener", "URL shortener"],
    ["personal_website", "Personal website"],
    ["personal_or_other", "Personal / other"],
  ]);

  const STATUS_LABELS = new Map([
    ["complete", "Complete"],
    ["partial", "Partial"],
    ["no_links_found", "No links found (parsed)"],
    ["not_found", "Not found (HTTP 404/410)"],
    ["temporarily_unavailable", "Temporarily unavailable"],
    ["access_denied", "Access denied (HTTP 403)"],
    ["rate_limited", "Rate limited (HTTP 429)"],
    ["unsupported_structure", "Unsupported structure"],
    ["invalid_url", "Invalid / blocked URL"],
    ["network_failure", "Network failure"],
    ["parse_failure", "Parse failure"],
  ]);

  const ANALYZED_STATUSES = new Set(["complete", "partial", "no_links_found"]);

  const ltUiState = {
    pseudonymize: true,
    sortMap: new Map(),
  };

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function svgEl(tag, attrs) {
    const node = document.createElementNS(SVG_NS, tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v !== undefined && v !== null) node.setAttribute(k, String(v));
      }
    }
    return node;
  }

  function categoryLabel(cat) {
    return CATEGORY_LABELS.get(String(cat || "")) || String(cat || "Personal / other");
  }

  function statusLabel(st) {
    return STATUS_LABELS.get(String(st || "")) || String(st || "unknown");
  }

  // RFC 4180 + spreadsheet formula-injection neutralization (CWE-1236) for text fields.
  // Numeric values bypass prefixing so negative numbers (e.g., link_count_delta) stay valid numbers.
  function csvField(val) {
    if (val === null || val === undefined) return "";
    if (typeof val === "number") return Number.isFinite(val) ? String(val) : "";
    const cleaned = String(val).replace(/\0/g, "");
    const trimmed = cleaned.trimStart();
    const needsPrefix =
      /^[=+\-@\t\r]/.test(cleaned) || /^[=+\-@]/.test(trimmed);
    const safe = needsPrefix ? `'${cleaned}` : cleaned;
    if (safe.includes(",") || safe.includes('"') || safe.includes("\n") || safe.includes("\r")) {
      return `"${safe.replace(/"/g, '""')}"`;
    }
    return safe;
  }

  function computeMedian(sortedNums) {
    if (!sortedNums.length) return 0;
    const mid = Math.floor(sortedNums.length / 2);
    if (sortedNums.length % 2 === 1) return sortedNums[mid];
    return (sortedNums[mid - 1] + sortedNums[mid]) / 2;
  }

  function isAnalyzed(profile) {
    return Boolean(profile && ANALYZED_STATUSES.has(String(profile.status || "")));
  }

  function linkDomainValue(l) {
    return String(l.registrable_domain_generalized || l.registrable_domain || l.original_hostname || "unknown");
  }

  function pseudonymizeProfileObj(p) {
    return {
      id: p.id,
      author_id: p.author_id,
      provider: p.provider || "linktree",
      status: p.status,
      extraction_method: p.extraction_method,
      ingest_source: p.ingest_source || "live_fetch",
      parser_version: p.parser_version,
      classifier_version: p.classifier_version || "unknown",
      strategies_attempted: Array.isArray(p.strategies_attempted) ? p.strategies_attempted : [],
      truncated: Boolean(p.truncated),
      http_status: p.http_status !== undefined ? p.http_status : null,
      completeness: p.completeness,
      link_count: p.link_count || 0,
      unique_destination_count: p.unique_destination_count || 0,
      duplicate_link_count: p.duplicate_link_count || 0,
      social_link_count: p.social_link_count || 0,
      is_verified: p.is_verified !== undefined ? p.is_verified : null,
      has_page_password: p.has_page_password !== undefined ? p.has_page_password : null,
      has_sensitive_content: p.has_sensitive_content !== undefined ? p.has_sensitive_content : null,
      country: p.country || null,
      locale: p.locale || null,
      vertical: p.vertical || null,
      tier: p.tier || null,
      extracted_at: p.extracted_at || null,
      last_successful_at: p.last_successful_at || null,
      links: (Array.isArray(p.links) ? p.links : []).map((l) => ({
        id: l.id,
        stable_link_key: l.stable_link_key || null,
        author_id: l.author_id || p.author_id,
        position: l.position,
        source_section: l.source_section,
        link_type: l.link_type || null,
        platform: l.platform || "unknown",
        platform_confidence: l.platform_confidence || "unknown",
        category: l.category || "personal_or_other",
        category_basis: l.category_basis || "",
        classifier_version: l.classifier_version || "unknown",
        registrable_domain_generalized: linkDomainValue(l),
        has_title: typeof l.has_title === "boolean" ? l.has_title : Boolean(l.title),
        has_description: typeof l.has_description === "boolean" ? l.has_description : Boolean(l.description),
        has_group_header: typeof l.has_group_header === "boolean" ? l.has_group_header : Boolean(l.group_header),
        has_thumbnail: typeof l.has_thumbnail === "boolean" ? l.has_thumbnail : Boolean(l.thumbnail_url),
        is_active: l.is_active !== undefined ? l.is_active : null,
        is_locked: l.is_locked !== undefined ? l.is_locked : null,
        is_duplicate: Boolean(l.is_duplicate),
        duplicate_of_id: l.duplicate_of_id || null,
        validation_status: l.validation_status || "valid",
        extracted_at: l.extracted_at || null,
      })),
    };
  }

  function computeLinktreeAnalytics(dataset, manifest) {
    const ds = dataset && typeof dataset === "object" ? dataset : {};
    const profiles = Array.isArray(ds.profiles) ? ds.profiles : [];
    const snapshots = Array.isArray(ds.snapshots) ? ds.snapshots : [];
    const diffs = Array.isArray(ds.diffs) ? ds.diffs : [];

    const totalAllAuthors = Number(
      ds.total_all_authors !== undefined
        ? ds.total_all_authors
        : (manifest && manifest.authors ? manifest.authors.length : 0)
    );
    const authorsWithLinktreeSet = new Set(profiles.map((p) => p.author_id).filter(Boolean));
    const authorsWithLinktree = Math.max(
      Number(ds.authors_with_linktree || 0),
      authorsWithLinktreeSet.size
    );

    const statusCounts = new Map();
    for (const p of profiles) {
      const st = String(p.status || "parse_failure");
      statusCounts.set(st, (statusCounts.get(st) || 0) + 1);
    }

    const analyzed = profiles.filter(isAnalyzed);
    const nAnalyzedProfiles = analyzed.length;
    const analyzedCreatorSet = new Set(analyzed.map((p) => p.author_id).filter(Boolean));
    const nAnalyzedCreators = analyzedCreatorSet.size;
    const withLinks = analyzed.filter((p) => Array.isArray(p.links) && p.links.length > 0);
    const nWithLinks = withLinks.length;

    const countsPerProfile = analyzed
      .map((p) => (Array.isArray(p.links) ? p.links.length : 0))
      .sort((a, b) => a - b);

    const totalLinks = countsPerProfile.reduce((a, b) => a + b, 0);
    const meanLinks = nAnalyzedProfiles > 0 ? totalLinks / nAnalyzedProfiles : 0;
    const medianLinks = computeMedian(countsPerProfile);
    const minLinks = countsPerProfile.length ? countsPerProfile[0] : 0;
    const maxLinks = countsPerProfile.length ? countsPerProfile[countsPerProfile.length - 1] : 0;

    const histDefs = [
      { label: "0 links", min: 0, max: 0 },
      { label: "1–2", min: 1, max: 2 },
      { label: "3–5", min: 3, max: 5 },
      { label: "6–10", min: 6, max: 10 },
      { label: "11–20", min: 11, max: 20 },
      { label: "21+", min: 21, max: Infinity },
    ];
    const histogram = histDefs.map((d) => ({
      label: d.label,
      count: countsPerProfile.filter((n) => n >= d.min && n <= d.max).length,
    }));

    const platformMap = new Map();
    const categoryMap = new Map();
    const domainMap = new Map();
    const pairMap = new Map();
    let totalUniqueLinks = 0;
    let totalDuplicates = 0;
    let profilesWithDupes = 0;
    let distinctPlatformSum = 0;
    const multiLinkSamePlat = new Map();

    // Creator-level platform set (so an author with 2 Linktree URLs doesn't double-count co-occurrence!)
    const platsByCreator = new Map();

    for (const p of analyzed) {
      const links = Array.isArray(p.links) ? p.links : [];
      const seenProfilePlats = new Set();
      const platCountsOnProfile = new Map();
      let hasDupe = false;

      if (!platsByCreator.has(p.author_id)) {
        platsByCreator.set(p.author_id, new Set());
      }
      const creatorPlatSet = platsByCreator.get(p.author_id);

      for (const l of links) {
        const plat = String(l.platform || "unknown");
        const cat = String(l.category || "personal_or_other");
        const dom = linkDomainValue(l);
        const pos = Number(l.position || 0);
        const isPrimary = String(l.source_section || "links") === "links";
        const isDup = Boolean(l.is_duplicate);

        if (isDup) {
          totalDuplicates += 1;
          hasDupe = true;
        } else {
          totalUniqueLinks += 1;
        }

        const pKey = `${plat}\0${cat}`;
        if (!platformMap.has(pKey)) {
          platformMap.set(pKey, {
            platform: plat,
            category: cat,
            links: 0,
            uniqueLinks: 0,
            creators: new Set(),
            primaryPositions: [],
            firstCount: 0,
            top3Count: 0,
          });
        }
        const pe = platformMap.get(pKey);
        pe.links += 1;
        if (!isDup) pe.uniqueLinks += 1;
        pe.creators.add(p.author_id);
        if (isPrimary && !isDup && pos > 0) {
          pe.primaryPositions.push(pos);
          if (pos === 1) pe.firstCount += 1;
          if (pos <= 3) pe.top3Count += 1;
        }

        if (!categoryMap.has(cat)) {
          categoryMap.set(cat, { category: cat, links: 0, uniqueLinks: 0, creators: new Set() });
        }
        const ce = categoryMap.get(cat);
        ce.links += 1;
        if (!isDup) ce.uniqueLinks += 1;
        ce.creators.add(p.author_id);

        if (!domainMap.has(dom)) {
          domainMap.set(dom, { domain: dom, platform: plat, category: cat, links: 0, creators: new Set() });
        }
        const de = domainMap.get(dom);
        de.links += 1;
        de.creators.add(p.author_id);

        if (plat !== "unknown") {
          seenProfilePlats.add(plat);
          creatorPlatSet.add(plat);
        }
        if (!isDup) {
          platCountsOnProfile.set(plat, (platCountsOnProfile.get(plat) || 0) + 1);
        }
      }

      if (hasDupe) profilesWithDupes += 1;
      distinctPlatformSum += seenProfilePlats.size;

      for (const [pl, cnt] of platCountsOnProfile.entries()) {
        if (cnt >= 2) {
          if (!multiLinkSamePlat.has(pl)) {
            multiLinkSamePlat.set(pl, { platform: pl, profiles: 0, extraLinks: 0 });
          }
          const ml = multiLinkSamePlat.get(pl);
          ml.profiles += 1;
          ml.extraLinks += cnt - 1;
        }
      }
    }

    // Co-occurrence counted per unique CREATOR (never inflated by multiple snapshots/pages)
    for (const cSet of platsByCreator.values()) {
      const sortedPlats = Array.from(cSet).sort();
      for (let i = 0; i < sortedPlats.length; i += 1) {
        for (let j = i + 1; j < sortedPlats.length; j += 1) {
          const pk = `${sortedPlats[i]} + ${sortedPlats[j]}`;
          pairMap.set(pk, (pairMap.get(pk) || 0) + 1);
        }
      }
    }

    const avgDistinctPlatforms = nAnalyzedProfiles > 0 ? distinctPlatformSum / nAnalyzedProfiles : 0;

    const platforms = Array.from(platformMap.values()).map((e) => {
      const meanPos = e.primaryPositions.length
        ? e.primaryPositions.reduce((a, b) => a + b, 0) / e.primaryPositions.length
        : null;
      return {
        platform: e.platform,
        category: e.category,
        links: e.links,
        uniqueLinks: e.uniqueLinks,
        creators: e.creators.size,
        pctAnalyzed: nAnalyzedCreators > 0 ? (e.creators.size / nAnalyzedCreators) * 100 : 0,
        pctAllAuthors: totalAllAuthors > 0 ? (e.creators.size / totalAllAuthors) * 100 : 0,
        pctLinks: totalUniqueLinks > 0 ? (e.uniqueLinks / totalUniqueLinks) * 100 : 0,
        meanPos,
        firstCount: e.firstCount,
        firstPct: e.primaryPositions.length > 0 ? (e.firstCount / e.primaryPositions.length) * 100 : null,
        top3Count: e.top3Count,
        top3Pct: e.primaryPositions.length > 0 ? (e.top3Count / e.primaryPositions.length) * 100 : null,
      };
    }).sort((a, b) => b.creators - a.creators || b.uniqueLinks - a.uniqueLinks || a.platform.localeCompare(b.platform));

    const categories = Array.from(categoryMap.values()).map((c) => ({
      category: c.category,
      label: categoryLabel(c.category),
      links: c.links,
      uniqueLinks: c.uniqueLinks,
      creators: c.creators.size,
      pctLinks: totalUniqueLinks > 0 ? (c.uniqueLinks / totalUniqueLinks) * 100 : 0,
      pctAnalyzed: nAnalyzedCreators > 0 ? (c.creators.size / nAnalyzedCreators) * 100 : 0,
    })).sort((a, b) => b.uniqueLinks - a.uniqueLinks || a.category.localeCompare(b.category));

    const domains = Array.from(domainMap.values()).map((d) => ({
      domain: d.domain,
      platform: d.platform,
      category: d.category,
      links: d.links,
      creators: d.creators.size,
      pctLinks: totalLinks > 0 ? (d.links / totalLinks) * 100 : 0,
    })).sort((a, b) => b.links - a.links || a.domain.localeCompare(b.domain));

    const coOccurrence = Array.from(pairMap.entries())
      .map(([pair, count]) => ({
        pair,
        count,
        pctAnalyzed: nAnalyzedCreators > 0 ? (count / nAnalyzedCreators) * 100 : 0,
      }))
      .sort((a, b) => b.count - a.count || a.pair.localeCompare(b.pair));

    const multiLinkRows = Array.from(multiLinkSamePlat.values())
      .sort((a, b) => b.profiles - a.profiles || b.extraLinks - a.extraLinks);

    const statusRows = Array.from(statusCounts.entries())
      .map(([status, count]) => ({
        status,
        label: statusLabel(status),
        count,
        pctProfiles: profiles.length > 0 ? (count / profiles.length) * 100 : 0,
      }))
      .sort((a, b) => b.count - a.count || a.status.localeCompare(b.status));

    return {
      schemaVersion: ds.schema_version || 2,
      parserVersion: ds.parser_version || "unknown",
      classifierVersion: ds.classifier_version || "unknown",
      totalAllAuthors,
      authorsWithLinktree,
      totalProfiles: profiles.length,
      nAnalyzed: nAnalyzedProfiles,
      nAnalyzedCreators,
      nWithLinks,
      totalLinks,
      totalUniqueLinks,
      totalDuplicates,
      profilesWithDupes,
      uniqueDomains: domainMap.size,
      meanLinks,
      medianLinks,
      minLinks,
      maxLinks,
      avgDistinctPlatforms,
      statusRows,
      histogram,
      platforms,
      categories,
      domains,
      coOccurrence,
      multiLinkRows,
      profiles,
      snapshots,
      diffs,
      dataDictionary: ds.data_dictionary || null,
    };
  }

  function renderCsvs(dataset, manifest, pseudonymize) {
    const stats = computeLinktreeAnalytics(dataset, manifest);
    const profiles = stats.profiles;

    const profLines = [
      "snapshot_id,author_id,original_url,canonical_url,username,display_name,provider,status,extraction_method,ingest_source,parser_version,classifier_version,http_status,completeness,link_count,unique_destination_count,duplicate_link_count,social_link_count,is_verified,country,locale,vertical,tier,extracted_at,last_successful_at",
    ];
    for (const s of profiles) {
      profLines.push([
        s.id,
        s.author_id,
        pseudonymize ? "" : (s.original_url || ""),
        pseudonymize ? "" : (s.canonical_url || ""),
        pseudonymize ? "" : (s.username || ""),
        pseudonymize ? "" : (s.display_name || ""),
        s.provider || "linktree",
        s.status,
        s.extraction_method,
        s.ingest_source || "live_fetch",
        s.parser_version,
        s.classifier_version || "unknown",
        typeof s.http_status === "number" ? s.http_status : "",
        typeof s.completeness === "number" ? Number(s.completeness.toFixed(2)) : "",
        Number(s.link_count || 0),
        Number(s.unique_destination_count || 0),
        Number(s.duplicate_link_count || 0),
        Number(s.social_link_count || 0),
        s.is_verified === true ? "true" : s.is_verified === false ? "false" : "",
        s.country || "",
        s.locale || "",
        s.vertical || "",
        s.tier || "",
        s.extracted_at || "",
        s.last_successful_at || "",
      ].map(csvField).join(","));
    }

    const linkLines = [
      "link_id,stable_link_key,snapshot_id,author_id,position,source_section,link_type,registrable_domain,platform,platform_confidence,category,category_basis,classifier_version,is_active,is_locked,is_duplicate,duplicate_of_id,validation_status,extracted_at",
    ];
    for (const s of profiles) {
      for (const l of Array.isArray(s.links) ? s.links : []) {
        linkLines.push([
          l.id,
          l.stable_link_key || "",
          s.id,
          l.author_id || s.author_id,
          typeof l.position === "number" ? l.position : "",
          l.source_section || "",
          l.link_type || "",
          linkDomainValue(l),
          l.platform || "unknown",
          l.platform_confidence || "unknown",
          l.category || "personal_or_other",
          l.category_basis || "",
          l.classifier_version || "unknown",
          l.is_active === true ? "true" : l.is_active === false ? "false" : "",
          l.is_locked === true ? "true" : l.is_locked === false ? "false" : "",
          l.is_duplicate ? "true" : "false",
          l.duplicate_of_id || "",
          l.validation_status || "valid",
          l.extracted_at || "",
        ].map(csvField).join(","));
      }
    }

    const platLines = [
      "platform,category,total_link_occurrences,unique_link_count,creator_count,n_analyzed_creators,n_all_authors,pct_of_analyzed_creators,pct_of_all_authors,pct_of_unique_links,primary_mean_position,primary_first_pct,primary_top3_pct",
    ];
    for (const p of stats.platforms) {
      platLines.push([
        p.platform,
        p.category,
        Number(p.links),
        Number(p.uniqueLinks),
        Number(p.creators),
        Number(stats.nAnalyzedCreators),
        Number(stats.totalAllAuthors),
        Number(p.pctAnalyzed.toFixed(2)),
        Number(p.pctAllAuthors.toFixed(2)),
        Number(p.pctLinks.toFixed(2)),
        p.meanPos !== null ? Number(p.meanPos.toFixed(2)) : "",
        p.firstPct !== null ? Number(p.firstPct.toFixed(2)) : "",
        p.top3Pct !== null ? Number(p.top3Pct.toFixed(2)) : "",
      ].map(csvField).join(","));
    }

    return {
      profilesCsv: profLines.join("\r\n") + "\r\n",
      linksCsv: linkLines.join("\r\n") + "\r\n",
      platformSummaryCsv: platLines.join("\r\n") + "\r\n",
    };
  }

  function triggerDownload(filename, mime, content) {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function renderHBar(title, subtitle, rows, maxBars) {
    const fig = el("figure", "stat-chart-card");
    fig.appendChild(el("figcaption", "stat-chart-title", title));
    if (subtitle) fig.appendChild(el("p", "stat-chart-sub", subtitle));
    const slice = rows.slice(0, maxBars || 12);
    if (!slice.length) {
      fig.appendChild(el("p", "stat-chart-empty", "No extracted data available yet."));
      return fig;
    }
    const maxVal = Math.max(...slice.map((r) => r.value), 1);
    const list = el("div", "hbar-list");
    slice.forEach((r, idx) => {
      const row = el("div", "hbar-row");
      row.appendChild(el("div", "hbar-label", r.label));
      const track = el("div", "hbar-track");
      track.setAttribute("role", "img");
      track.setAttribute("aria-label", `${r.label}: ${r.valueText || r.value}`);
      const fill = el("span", "hbar-fill");
      fill.style.width = `${Math.max(2, (r.value / maxVal) * 100)}%`;
      fill.style.background = r.color || BAR_PALETTE[idx % BAR_PALETTE.length];
      track.appendChild(fill);
      row.appendChild(track);
      row.appendChild(el("div", "hbar-val tabular", r.valueText || String(r.value)));
      list.appendChild(row);
    });
    fig.appendChild(list);
    return fig;
  }

  function renderHistogram(title, subtitle, bins) {
    const fig = el("figure", "stat-chart-card");
    fig.appendChild(el("figcaption", "stat-chart-title", title));
    if (subtitle) fig.appendChild(el("p", "stat-chart-sub", subtitle));
    const maxVal = Math.max(...bins.map((b) => b.count), 1);
    const w = 680;
    const h = 210;
    const padL = 40;
    const padR = 16;
    const padT = 18;
    const padB = 40;
    const plotW = w - padL - padR;
    const plotH = h - padT - padB;
    const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "vbar-svg", role: "img", "aria-label": title });

    const tickSet = new Set([0, maxVal]);
    if (maxVal >= 2) tickSet.add(Math.round(maxVal / 2));
    Array.from(tickSet).sort((a, b) => a - b).forEach((tv) => {
      const y = padT + plotH - (tv / maxVal) * plotH;
      svg.appendChild(svgEl("line", { x1: padL, y1: y, x2: w - padR, y2: y, class: "chart-gridline" }));
      const t = svgEl("text", { x: padL - 8, y: y + 4, class: "chart-axis-text", "text-anchor": "end" });
      t.textContent = String(tv);
      svg.appendChild(t);
    });

    const step = plotW / Math.max(bins.length, 1);
    const barW = Math.min(54, step * 0.62);
    bins.forEach((b, i) => {
      const x = padL + i * step + (step - barW) / 2;
      const bh = b.count > 0 ? Math.max(3, (b.count / maxVal) * plotH) : 0;
      const g = svgEl("g");
      const titleNode = svgEl("title");
      titleNode.textContent = `${b.label}: ${b.count} profile${b.count === 1 ? "" : "s"}`;
      g.appendChild(titleNode);
      const rect = svgEl("rect", {
        x, y: padT + plotH - bh, width: barW, height: bh, rx: 3, class: "vbar-rect",
      });
      rect.style.fill = "var(--accent)";
      g.appendChild(rect);
      svg.appendChild(g);
      const lbl = svgEl("text", {
        x: padL + i * step + step / 2, y: padT + plotH + 18, class: "chart-axis-text", "text-anchor": "middle",
      });
      lbl.textContent = b.label;
      svg.appendChild(lbl);
      if (b.count > 0) {
        const vt = svgEl("text", {
          x: padL + i * step + step / 2, y: padT + plotH - bh - 5, class: "chart-axis-text", "text-anchor": "middle",
        });
        vt.textContent = String(b.count);
        svg.appendChild(vt);
      }
    });
    fig.appendChild(svg);
    return fig;
  }

  function renderSortableTable(opts, rerender) {
    const wrap = el("div", "table-wrap stat-table-wrap");
    const table = document.createElement("table");
    table.className = "video-table stat-table";
    if (opts.caption) table.appendChild(el("caption", "sr-only", opts.caption));

    const sortKey = opts.sortId;
    const cur = ltUiState.sortMap.get(sortKey) || null;
    const rows = (opts.rows || []).slice();
    if (cur && opts.columns[cur.colIdx]) {
      const col = opts.columns[cur.colIdx];
      const mult = cur.dir === "asc" ? 1 : -1;
      rows.sort((a, b) => {
        const va = col.sortValue ? col.sortValue(a) : a[col.key];
        const vb = col.sortValue ? col.sortValue(b) : b[col.key];
        if (va === null || va === undefined) return 1;
        if (vb === null || vb === undefined) return -1;
        if (typeof va === "number" && typeof vb === "number") return (va - vb) * mult;
        return String(va).localeCompare(String(vb)) * mult;
      });
    }

    const thead = document.createElement("thead");
    const hr = document.createElement("tr");
    opts.columns.forEach((col, ci) => {
      const th = document.createElement("th");
      if (col.align === "right") th.className = "col-num";
      th.setAttribute("scope", "col");
      if (col.sortable !== false) {
        const active = cur && cur.colIdx === ci;
        th.setAttribute("aria-sort", active ? (cur.dir === "asc" ? "ascending" : "descending") : "none");
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = `sort-th-btn${col.align === "right" ? " is-right" : ""}`;
        btn.textContent = `${col.label}${active ? (cur.dir === "asc" ? " ▲" : " ▼") : ""}`;
        btn.addEventListener("click", () => {
          ltUiState.sortMap.set(sortKey, {
            colIdx: ci,
            dir: active && cur.dir === "desc" ? "asc" : "desc",
          });
          rerender();
        });
        th.appendChild(btn);
      } else {
        th.textContent = col.label;
      }
      hr.appendChild(th);
    });
    thead.appendChild(hr);

    const tbody = document.createElement("tbody");
    if (!rows.length) {
      table.append(thead, tbody);
      wrap.appendChild(table);
      wrap.appendChild(el("p", "empty-state", opts.emptyText || "No records."));
      return wrap;
    }
    rows.slice(0, opts.maxRows || 40).forEach((r) => {
      const tr = document.createElement("tr");
      opts.columns.forEach((col) => {
        const td = el("td", col.align === "right" ? "col-num tabular" : "");
        const val = col.render ? col.render(r) : r[col.key];
        if (val instanceof Node) td.appendChild(val);
        else td.textContent = val === null || val === undefined ? "—" : String(val);
        tr.appendChild(td);
      });
      tbody.appendChild(tr);
    });
    table.append(thead, tbody);
    wrap.appendChild(table);
    return wrap;
  }

  function renderLinktreeSection(body, manifest, dataset, _opts, rerender) {
    const stats = computeLinktreeAnalytics(dataset, manifest);

    const denomBox = el("div", "lt-denom-bar");
    [
      ["All authors", stats.totalAllAuthors],
      ["With Linktree URL", stats.authorsWithLinktree],
      ["Analyzed profiles", stats.nAnalyzed],
      ["Analyzed creators", stats.nAnalyzedCreators],
      ["With ≥1 link", stats.nWithLinks],
      ["Unique links", stats.totalUniqueLinks],
      ["Duplicates retained", stats.totalDuplicates],
      ["Unique domains", stats.uniqueDomains],
    ].forEach(([lbl, val]) => {
      const pill = el("div", "lt-denom-pill");
      pill.append(el("span", "lt-denom-val tabular", String(val)), el("span", "lt-denom-lbl", lbl));
      denomBox.appendChild(pill);
    });
    body.appendChild(denomBox);

    if (stats.totalProfiles > 0 && stats.nAnalyzed < 10) {
      const note = el(
        "p",
        "archive-notice",
        `Small sample notice: n = ${stats.nAnalyzed} analyzed Linktree profile${stats.nAnalyzed === 1 ? "" : "s"} (${stats.nAnalyzedCreators} unique creator${stats.nAnalyzedCreators === 1 ? "" : "s"}). Percentages reflect this small sample only and should be interpreted with caution.`
      );
      note.setAttribute("role", "status");
      body.appendChild(note);
    }

    const expBar = el("div", "lt-export-bar");
    const chkLbl = el("label", "lt-pseudo-toggle");
    const chk = document.createElement("input");
    chk.type = "checkbox";
    chk.checked = ltUiState.pseudonymize;
    chk.addEventListener("change", () => { ltUiState.pseudonymize = chk.checked; });
    chkLbl.append(chk, el("span", "", "Pseudonymize exports (omit handles, direct URLs & free text; generalize custom domains)"));
    expBar.appendChild(chkLbl);

    const btnGroup = el("div", "lt-export-btns");
    const makeExpBtn = (label, onClick) => {
      const b = el("button", "btn btn-secondary lt-exp-btn", label);
      b.type = "button";
      b.disabled = stats.totalProfiles === 0 && label !== "Data Dictionary JSON";
      b.addEventListener("click", onClick);
      return b;
    };
    btnGroup.append(
      makeExpBtn("Profiles CSV", () => {
        const csvs = renderCsvs(dataset, manifest, ltUiState.pseudonymize);
        triggerDownload("linktree_profiles.csv", "text/csv;charset=utf-8", csvs.profilesCsv);
      }),
      makeExpBtn("Links CSV", () => {
        const csvs = renderCsvs(dataset, manifest, ltUiState.pseudonymize);
        triggerDownload("linktree_links.csv", "text/csv;charset=utf-8", csvs.linksCsv);
      }),
      makeExpBtn("Platform Summary CSV", () => {
        const csvs = renderCsvs(dataset, manifest, ltUiState.pseudonymize);
        triggerDownload("platform_summary.csv", "text/csv;charset=utf-8", csvs.platformSummaryCsv);
      }),
      makeExpBtn("JSON Dataset", () => {
        const payload = ltUiState.pseudonymize
          ? {
              schema_version: stats.schemaVersion,
              parser_version: stats.parserVersion,
              classifier_version: stats.classifierVersion,
              pseudonymized: true,
              total_all_authors: stats.totalAllAuthors,
              authors_with_linktree: stats.authorsWithLinktree,
              profiles: stats.profiles.map(pseudonymizeProfileObj),
            }
          : (dataset || {});
        triggerDownload("linktree_dataset.json", "application/json;charset=utf-8", JSON.stringify(payload, null, 2));
      }),
      makeExpBtn("Data Dictionary JSON", () => {
        triggerDownload(
          "data_dictionary.json",
          "application/json;charset=utf-8",
          JSON.stringify(stats.dataDictionary || { schema_version: stats.schemaVersion, parser_version: stats.parserVersion, classifier_version: stats.classifierVersion }, null, 2)
        );
      })
    );
    expBar.appendChild(btnGroup);
    body.appendChild(expBar);

    if (stats.totalProfiles === 0) {
      body.appendChild(el(
        "div",
        "stat-chart-card",
        "No Linktree profiles were recorded in this archive. Archives created with Exit TikTok v0.14.0+ automatically fetch public Linktree pages and include structured research CSV/JSON exports here. Inaccessible or HTTP 403 pages are recorded separately rather than omitted or counted as zero links."
      ));
      return;
    }

    const kpiGrid = el("div", "lt-kpi-grid");
    const addKpi = (label, val, sub) => {
      const c = el("div", "lt-kpi-card");
      c.append(el("div", "lt-kpi-val tabular", val), el("div", "lt-kpi-lbl", label));
      if (sub) c.appendChild(el("div", "lt-kpi-sub", sub));
      kpiGrid.appendChild(c);
    };
    addKpi("Analyzed profiles", `${stats.nAnalyzed} / ${stats.totalProfiles}`, "Excludes 403 / 404 / failed");
    addKpi("Mean links / profile", stats.nAnalyzed ? stats.meanLinks.toFixed(2) : "—", `n = ${stats.nAnalyzed} analyzed`);
    addKpi("Median links / profile", stats.nAnalyzed ? stats.medianLinks.toFixed(1) : "—", `Min ${stats.minLinks} · Max ${stats.maxLinks}`);
    addKpi("Avg distinct platforms", stats.nAnalyzed ? stats.avgDistinctPlatforms.toFixed(2) : "—", "Known platforms per profile");
    addKpi("Duplicate links retained", String(stats.totalDuplicates), `${stats.profilesWithDupes} profile(s) with dupes`);
    body.appendChild(kpiGrid);

    const sec1 = el("div", "lt-grid-2");
    sec1.appendChild(renderHBar(
      "Extraction completeness & missing data",
      `Out of N = ${stats.totalProfiles} observed Linktree profile(s). Access denied / not found / failed fetches are excluded from link averages.`,
      stats.statusRows.map((s) => ({
        label: s.label,
        value: s.count,
        valueText: `${s.count} (${s.pctProfiles.toFixed(1)}%)`,
        color: s.status === "complete" ? "#10b981" : s.status === "partial" ? "#3b82f6" : s.status === "no_links_found" ? "#06b6d4" : s.status === "access_denied" ? "#f59e0b" : "#ef4444",
      })),
      11
    ));
    sec1.appendChild(renderHistogram(
      "Links per Linktree profile",
      `Distribution over n = ${stats.nAnalyzed} successfully analyzed profile(s).`,
      stats.histogram
    ));
    body.appendChild(sec1);

    body.appendChild(renderSortableTable({
      sortId: "lt-status",
      caption: "Extraction status counts and missing-data categories",
      columns: [
        { label: "Status", key: "label" },
        { label: "Included in averages", key: "status", render: (r) => (ANALYZED_STATUSES.has(r.status) ? "Yes" : "No (excluded)") },
        { label: "Profiles", key: "count", align: "right" },
        { label: "% of Linktree profiles", key: "pctProfiles", align: "right", render: (r) => `${r.pctProfiles.toFixed(1)}%` },
      ],
      rows: stats.statusRows,
    }, rerender));

    const sec2 = el("div", "lt-grid-2");
    sec2.appendChild(renderHBar(
      "Most frequently linked platforms",
      `Unique creators linking each platform (% of n = ${stats.nAnalyzedCreators} analyzed creators).`,
      stats.platforms.map((p) => ({
        label: p.platform,
        value: p.creators,
        valueText: `${p.creators} (${p.pctAnalyzed.toFixed(1)}%)`,
      })),
      12
    ));
    sec2.appendChild(renderHBar(
      "Destination categories",
      `Share of N = ${stats.totalUniqueLinks} unique extracted links (duplicates excluded from share).`,
      stats.categories.map((c) => ({
        label: c.label,
        value: c.uniqueLinks,
        valueText: `${c.uniqueLinks} (${c.pctLinks.toFixed(1)}%)`,
      })),
      12
    ));
    body.appendChild(sec2);

    body.appendChild(el(
      "p",
      "stat-chart-sub",
      `Platform denominators: % Creators (n=${stats.nAnalyzedCreators} analyzed unique creators) · % Authors (N=${stats.totalAllAuthors} archived creators) · % Unique Links (N=${stats.totalUniqueLinks} non-duplicate destinations). Position stats cover primary 'links' section only.`
    ));
    body.appendChild(renderSortableTable({
      sortId: "lt-platforms",
      caption: "Platform prevalence and primary-link position analysis",
      columns: [
        { label: "Platform", key: "platform" },
        { label: "Category", key: "category", render: (r) => categoryLabel(r.category) },
        { label: "Unique", key: "uniqueLinks", align: "right" },
        { label: "Creators", key: "creators", align: "right" },
        { label: "% Creators", key: "pctAnalyzed", align: "right", render: (r) => `${r.pctAnalyzed.toFixed(1)}%` },
        { label: "% Authors", key: "pctAllAuthors", align: "right", render: (r) => `${r.pctAllAuthors.toFixed(1)}%` },
        { label: "% Links", key: "pctLinks", align: "right", render: (r) => `${r.pctLinks.toFixed(1)}%` },
        { label: "Mean pos.", key: "meanPos", align: "right", render: (r) => (r.meanPos !== null ? r.meanPos.toFixed(1) : "—") },
        { label: "% 1st", key: "firstPct", align: "right", render: (r) => (r.firstPct !== null ? `${r.firstPct.toFixed(1)}%` : "—") },
        { label: "% Top 3", key: "top3Pct", align: "right", render: (r) => (r.top3Pct !== null ? `${r.top3Pct.toFixed(1)}%` : "—") },
      ],
      rows: stats.platforms,
      emptyText: "No links extracted from successfully analyzed profiles.",
    }, rerender));

    const sec3 = el("div", "lt-grid-2");
    sec3.appendChild(renderHBar(
      "Platform co-occurrence pairs (per creator)",
      `Pairs of distinct known platforms linked together by the same unique creator (n = ${stats.nAnalyzedCreators}).`,
      stats.coOccurrence.map((p) => ({
        label: p.pair,
        value: p.count,
        valueText: `${p.count} (${p.pctAnalyzed.toFixed(1)}%)`,
      })),
      10
    ));
    sec3.appendChild(renderSortableTable({
      sortId: "lt-multilink",
      caption: "Multiple distinct links targeting the same platform on a single creator page",
      columns: [
        { label: "Platform (≥2 unique links)", key: "platform" },
        { label: "Profiles", key: "profiles", align: "right" },
        { label: "Extra unique links", key: "extraLinks", align: "right" },
      ],
      rows: stats.multiLinkRows,
      emptyText: "No creator linked the same platform more than once.",
    }, rerender));
    body.appendChild(sec3);

    body.appendChild(renderSortableTable({
      sortId: "lt-domains",
      caption: "Top registrable destination domains (full Mozilla PSL)",
      columns: [
        { label: "Registrable domain", key: "domain" },
        { label: "Inferred platform", key: "platform" },
        { label: "Category", key: "category", render: (r) => categoryLabel(r.category) },
        { label: "Links", key: "links", align: "right" },
        { label: "Creators", key: "creators", align: "right" },
        { label: "% of all links", key: "pctLinks", align: "right", render: (r) => `${r.pctLinks.toFixed(1)}%` },
      ],
      rows: stats.domains,
      maxRows: 30,
    }, rerender));

    if (stats.diffs.length > 0) {
      body.appendChild(el("h2", "section-subhead", `Longitudinal snapshot changes (${stats.diffs.length})`));
      body.appendChild(renderSortableTable({
        sortId: "lt-diffs",
        caption: "Historical changes detected between consecutive successful Linktree snapshots",
        columns: [
          { label: "From", key: "from_extracted_at", render: (r) => String(r.from_extracted_at || "").slice(0, 10) },
          { label: "To", key: "to_extracted_at", render: (r) => String(r.to_extracted_at || "").slice(0, 10) },
          { label: "Link delta", key: "link_count_delta", align: "right" },
          { label: "Added", key: "added_count", align: "right", render: (r) => (typeof r.added_count === "number" ? r.added_count : (r.added_urls || []).length) },
          { label: "Removed", key: "removed_count", align: "right", render: (r) => (typeof r.removed_count === "number" ? r.removed_count : (r.removed_urls || []).length) },
          { label: "Reordered", key: "reordered_count", align: "right", render: (r) => (typeof r.reordered_count === "number" ? r.reordered_count : (r.reordered_urls || []).length) },
          { label: "Platforms +/-", key: "platforms_added", render: (r) => `+${(r.platforms_added || []).length} / -${(r.platforms_removed || []).length}` },
        ],
        rows: stats.diffs,
      }, rerender));
    }

    body.appendChild(el(
      "p",
      "stat-chart-sub lt-method-note",
      `Methodology: schema v${stats.schemaVersion} · parser ${stats.parserVersion} · classifier ${stats.classifierVersion}. Full Mozilla Public Suffix List (psl crate). Unique-creator percentages use n=${stats.nAnalyzedCreators} analyzed creators vs N=${stats.totalAllAuthors} archived authors. Duplicate links are retained with is_duplicate=true. Inaccessible / 403 / 404 pages are excluded from link averages. Exports are RFC 4180 CRLF, formula-injection neutralized, and pseudonymized by default.`
    ));
  }

  window.ExitTikTokLinktreeStatsUI = {
    renderLinktreeSection,
    computeLinktreeAnalytics,
    renderCsvs,
  };
})();
