(function () {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";
  const BAR_PALETTE = [
    "var(--accent)", "#3b82f6", "#10b981", "#f59e0b", "#8b5cf6", "#ec4899", "#06b6d4", "#84cc16",
  ];

  const CATEGORY_LABELS = {
    social_network: "Social network",
    messaging_community: "Messaging & community",
    music_audio: "Music & audio",
    creator_support: "Creator support",
    fundraising: "Fundraising & charity",
    commerce_shop: "Commerce & shop",
    merchandising: "Merchandising",
    payment: "Payment link",
    link_aggregator: "Link aggregator",
    code_portfolio: "Code & portfolio",
    publishing: "Publishing & newsletter",
    url_shortener: "URL shortener",
    personal_website: "Personal website",
    personal_or_other: "Personal / other",
  };

  const STATUS_LABELS = {
    complete: "Complete",
    partial: "Partial",
    no_links_found: "No links found (parsed)",
    temporarily_unavailable: "Temporarily unavailable",
    access_denied: "Access denied (HTTP 403)",
    rate_limited: "Rate limited (HTTP 429)",
    unsupported_structure: "Unsupported structure",
    invalid_url: "Invalid / blocked URL",
    network_failure: "Network failure",
    parse_failure: "Parse failure",
  };

  const ANALYZED_STATUSES = new Set(["complete", "partial", "no_links_found"]);

  const ltUiState = {
    pseudonymize: true,
    sortMap: {},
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

  function pct(part, denom) {
    if (!denom || denom <= 0) return "0%";
    const val = (part / denom) * 100;
    return val === 0 || val >= 10 ? `${val.toFixed(1)}%` : `${val.toFixed(1)}%`;
  }

  function csvEscape(field) {
    const s = field === null || field === undefined ? "" : String(field);
    if (s.includes(",") || s.includes('"') || s.includes("\n") || s.includes("\r")) {
      return `"${s.replace(/"/g, '""')}"`;
    }
    return s;
  }

  function computeMedian(sortedNums) {
    if (!sortedNums.length) return 0;
    const mid = Math.floor(sortedNums.length / 2);
    if (sortedNums.length % 2 === 1) return sortedNums[mid];
    return (sortedNums[mid - 1] + sortedNums[mid]) / 2;
  }

  function isAnalyzed(profile) {
    return profile && ANALYZED_STATUSES.has(String(profile.status || ""));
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

    const statusCounts = {};
    for (const p of profiles) {
      const st = String(p.status || "parse_failure");
      statusCounts[st] = (statusCounts[st] || 0) + 1;
    }

    const analyzed = profiles.filter(isAnalyzed);
    const nAnalyzed = analyzed.length;
    const withLinks = analyzed.filter((p) => Array.isArray(p.links) && p.links.length > 0);
    const nWithLinks = withLinks.length;

    const countsPerProfile = analyzed
      .map((p) => (Array.isArray(p.links) ? p.links.length : 0))
      .sort((a, b) => a - b);

    const totalLinks = countsPerProfile.reduce((a, b) => a + b, 0);
    const meanLinks = nAnalyzed > 0 ? totalLinks / nAnalyzed : 0;
    const medianLinks = computeMedian(countsPerProfile);
    const minLinks = countsPerProfile.length ? countsPerProfile[0] : 0;
    const maxLinks = countsPerProfile.length ? countsPerProfile[countsPerProfile.length - 1] : 0;

    // Histogram buckets (analyzed profiles only — 403/failed excluded!)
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
    let totalDuplicates = 0;
    let profilesWithDupes = 0;
    let distinctPlatformSum = 0;
    const multiLinkSamePlat = new Map();

    for (const p of analyzed) {
      const links = Array.isArray(p.links) ? p.links : [];
      const seenPlats = new Set();
      const platCountsOnProfile = new Map();
      let hasDupe = false;

      for (const l of links) {
        const plat = String(l.platform || "unknown");
        const cat = String(l.category || "personal_or_other");
        const dom = String(l.registrable_domain || l.original_hostname || "unknown");
        const conf = String(l.platform_confidence || "unknown");
        const pos = Number(l.position || 0);

        if (l.is_duplicate) {
          totalDuplicates += 1;
          hasDupe = true;
        }

        if (!platformMap.has(plat)) {
          platformMap.set(plat, {
            platform: plat,
            category: cat,
            links: 0,
            creators: new Set(),
            positions: [],
            firstCount: 0,
            top3Count: 0,
            confidences: {},
          });
        }
        const pe = platformMap.get(plat);
        pe.links += 1;
        pe.creators.add(p.author_id);
        if (pos > 0) {
          pe.positions.push(pos);
          if (pos === 1) pe.firstCount += 1;
          if (pos <= 3) pe.top3Count += 1;
        }
        pe.confidences[conf] = (pe.confidences[conf] || 0) + 1;

        if (!categoryMap.has(cat)) {
          categoryMap.set(cat, { category: cat, links: 0, creators: new Set() });
        }
        const ce = categoryMap.get(cat);
        ce.links += 1;
        ce.creators.add(p.author_id);

        if (!domainMap.has(dom)) {
          domainMap.set(dom, { domain: dom, platform: plat, category: cat, links: 0, creators: new Set() });
        }
        const de = domainMap.get(dom);
        de.links += 1;
        de.creators.add(p.author_id);

        if (plat !== "unknown") {
          seenPlats.add(plat);
        }
        platCountsOnProfile.set(plat, (platCountsOnProfile.get(plat) || 0) + 1);
      }

      if (hasDupe) profilesWithDupes += 1;
      distinctPlatformSum += seenPlats.size;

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

      const sortedPlats = Array.from(seenPlats).sort();
      for (let i = 0; i < sortedPlats.length; i += 1) {
        for (let j = i + 1; j < sortedPlats.length; j += 1) {
          const pk = `${sortedPlats[i]} + ${sortedPlats[j]}`;
          pairMap.set(pk, (pairMap.get(pk) || 0) + 1);
        }
      }
    }

    const avgDistinctPlatforms = nAnalyzed > 0 ? distinctPlatformSum / nAnalyzed : 0;

    const platforms = Array.from(platformMap.values()).map((e) => {
      const meanPos = e.positions.length
        ? e.positions.reduce((a, b) => a + b, 0) / e.positions.length
        : null;
      return {
        platform: e.platform,
        category: e.category,
        links: e.links,
        creators: e.creators.size,
        pctAnalyzed: nAnalyzed > 0 ? (e.creators.size / nAnalyzed) * 100 : 0,
        pctAllAuthors: totalAllAuthors > 0 ? (e.creators.size / totalAllAuthors) * 100 : 0,
        pctLinks: totalLinks > 0 ? (e.links / totalLinks) * 100 : 0,
        meanPos,
        firstCount: e.firstCount,
        firstPct: e.links > 0 ? (e.firstCount / e.links) * 100 : 0,
        top3Count: e.top3Count,
        top3Pct: e.links > 0 ? (e.top3Count / e.links) * 100 : 0,
        confidences: e.confidences,
      };
    }).sort((a, b) => b.creators - a.creators || b.links - a.links || a.platform.localeCompare(b.platform));

    const categories = Array.from(categoryMap.values()).map((c) => ({
      category: c.category,
      label: CATEGORY_LABELS[c.category] || c.category,
      links: c.links,
      creators: c.creators.size,
      pctLinks: totalLinks > 0 ? (c.links / totalLinks) * 100 : 0,
      pctAnalyzed: nAnalyzed > 0 ? (c.creators.size / nAnalyzed) * 100 : 0,
    })).sort((a, b) => b.links - a.links || a.category.localeCompare(b.category));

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
        pctAnalyzed: nAnalyzed > 0 ? (count / nAnalyzed) * 100 : 0,
      }))
      .sort((a, b) => b.count - a.count || a.pair.localeCompare(b.pair));

    const multiLinkRows = Array.from(multiLinkSamePlat.values())
      .sort((a, b) => b.profiles - a.profiles || b.extraLinks - a.extraLinks);

    const statusRows = Object.entries(statusCounts)
      .map(([status, count]) => ({
        status,
        label: STATUS_LABELS[status] || status,
        count,
        pctProfiles: profiles.length > 0 ? (count / profiles.length) * 100 : 0,
      }))
      .sort((a, b) => b.count - a.count || a.status.localeCompare(b.status));

    return {
      schemaVersion: ds.schema_version || 1,
      parserVersion: ds.parser_version || "unknown",
      totalAllAuthors,
      authorsWithLinktree,
      totalProfiles: profiles.length,
      nAnalyzed,
      nWithLinks,
      totalLinks,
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
      "snapshot_id,author_id,original_url,canonical_url,username,display_name,provider,status,extraction_method,parser_version,http_status,content_sha256,completeness,link_count,unique_destination_count,duplicate_link_count,social_link_count,is_verified,country,locale,vertical,tier,extracted_at,last_successful_at,warnings",
    ];
    for (const s of profiles) {
      profLines.push([
        s.id,
        s.author_id,
        pseudonymize ? "" : s.original_url,
        pseudonymize ? "" : s.canonical_url,
        pseudonymize ? "" : s.username,
        pseudonymize ? "" : s.display_name,
        s.provider || "linktree",
        s.status,
        s.extraction_method,
        s.parser_version,
        s.http_status !== null && s.http_status !== undefined ? s.http_status : "",
        s.content_sha256 || "",
        typeof s.completeness === "number" ? s.completeness.toFixed(2) : "",
        s.link_count || 0,
        s.unique_destination_count || 0,
        s.duplicate_link_count || 0,
        s.social_link_count || 0,
        s.is_verified === true ? "true" : s.is_verified === false ? "false" : "",
        s.country || "",
        s.locale || "",
        s.vertical || "",
        s.tier || "",
        s.extracted_at || "",
        s.last_successful_at || "",
        Array.isArray(s.warnings) ? s.warnings.join(" | ") : "",
      ].map(csvEscape).join(","));
    }

    const linkLines = [
      "link_id,snapshot_id,author_id,position,source_section,group_header,link_type,title,description,original_url,normalized_url,original_hostname,registrable_domain,platform,platform_confidence,category,category_basis,icon_or_type,is_active,is_locked,is_duplicate,duplicate_of_id,validation_status,extracted_at",
    ];
    for (const s of profiles) {
      for (const l of Array.isArray(s.links) ? s.links : []) {
        linkLines.push([
          l.id,
          s.id,
          l.author_id || s.author_id,
          l.position || "",
          l.source_section || "",
          l.group_header || "",
          l.link_type || "",
          l.title || "",
          l.description || "",
          pseudonymize ? "" : (l.original_url || ""),
          pseudonymize ? "" : (l.normalized_url || ""),
          l.original_hostname || "",
          l.registrable_domain || "",
          l.platform || "unknown",
          l.platform_confidence || "unknown",
          l.category || "personal_or_other",
          l.category_basis || "",
          l.icon_or_type || "",
          l.is_active === true ? "true" : l.is_active === false ? "false" : "",
          l.is_locked === true ? "true" : l.is_locked === false ? "false" : "",
          l.is_duplicate ? "true" : "false",
          l.duplicate_of_id || "",
          l.validation_status || "valid",
          l.extracted_at || "",
        ].map(csvEscape).join(","));
      }
    }

    const platLines = [
      "platform,category,link_count,creator_count,n_analyzed_profiles,n_all_authors,pct_of_analyzed_profiles,pct_of_all_authors,pct_of_all_links,mean_position,first_position_count,top3_position_count",
    ];
    for (const p of stats.platforms) {
      platLines.push([
        p.platform,
        p.category,
        p.links,
        p.creators,
        stats.nAnalyzed,
        stats.totalAllAuthors,
        p.pctAnalyzed.toFixed(2),
        p.pctAllAuthors.toFixed(2),
        p.pctLinks.toFixed(2),
        p.meanPos !== null ? p.meanPos.toFixed(2) : "",
        p.firstCount,
        p.top3Count,
      ].map(csvEscape).join(","));
    }

    return {
      profilesCsv: profLines.join("\n") + "\n",
      linksCsv: linkLines.join("\n") + "\n",
      platformSummaryCsv: platLines.join("\n") + "\n",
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
      const rect = svgEl("rect", {
        x, y: padT + plotH - bh, width: barW, height: bh, rx: 3, class: "vbar-rect",
      });
      rect.style.fill = "var(--accent)";
      svg.appendChild(rect);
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
    const cur = ltUiState.sortMap[sortKey];
    const rows = (opts.rows || []).slice();
    if (cur && opts.columns[cur.colIdx]) {
      const col = opts.columns[cur.colIdx];
      const mult = cur.dir === "asc" ? 1 : -1;
      rows.sort((a, b) => {
        const va = col.sortValue ? col.sortValue(a) : a[col.key];
        const vb = col.sortValue ? col.sortValue(b) : b[col.key];
        if (typeof va === "number" && typeof vb === "number") return (va - vb) * mult;
        return String(va ?? "").localeCompare(String(vb ?? "")) * mult;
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
          ltUiState.sortMap[sortKey] = {
            colIdx: ci,
            dir: active && cur.dir === "desc" ? "asc" : "desc",
          };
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

    // Sample-size & denominator transparency banner
    const denomBox = el("div", "lt-denom-bar");
    [
      ["All authors", stats.totalAllAuthors],
      ["With Linktree URL", stats.authorsWithLinktree],
      ["Analyzed OK", stats.nAnalyzed],
      ["With ≥1 link", stats.nWithLinks],
      ["Total links", stats.totalLinks],
      ["Unique domains", stats.uniqueDomains],
    ].forEach(([lbl, val]) => {
      const pill = el("div", "lt-denom-pill");
      pill.append(el("span", "lt-denom-val tabular", String(val)), el("span", "lt-denom-lbl", lbl));
      denomBox.appendChild(pill);
    });
    body.appendChild(denomBox);

    // Export toolbar (Pseudonymized ON by default!)
    const expBar = el("div", "lt-export-bar");
    const chkLbl = el("label", "lt-pseudo-toggle");
    const chk = document.createElement("input");
    chk.type = "checkbox";
    chk.checked = ltUiState.pseudonymize;
    chk.addEventListener("change", () => { ltUiState.pseudonymize = chk.checked; });
    chkLbl.append(chk, el("span", "", "Pseudonymize author IDs (omit handles & direct URLs in exports)"));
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
              pseudonymized: true,
              total_all_authors: stats.totalAllAuthors,
              authors_with_linktree: stats.authorsWithLinktree,
              profiles: stats.profiles.map((p) => ({
                ...p,
                original_url: null,
                canonical_url: null,
                username: null,
                display_name: null,
                links: (p.links || []).map((l) => ({ ...l, original_url: null, normalized_url: null })),
              })),
            }
          : (dataset || {});
        triggerDownload("linktree_dataset.json", "application/json;charset=utf-8", JSON.stringify(payload, null, 2));
      }),
      makeExpBtn("Data Dictionary JSON", () => {
        triggerDownload(
          "data_dictionary.json",
          "application/json;charset=utf-8",
          JSON.stringify(stats.dataDictionary || { schema_version: stats.schemaVersion, parser_version: stats.parserVersion }, null, 2)
        );
      })
    );
    expBar.appendChild(btnGroup);
    body.appendChild(expBar);

    if (stats.totalProfiles === 0) {
      const empty = el(
        "div",
        "stat-chart-card",
        "No Linktree profiles were recorded in this archive. Archives created with Exit TikTok v0.14.0+ automatically fetch public Linktree pages and include structured research CSV/JSON exports here. Inaccessible or HTTP 403 pages are recorded separately rather than omitted or counted as zero links."
      );
      body.appendChild(empty);
      return;
    }

    // KPI grid computed strictly over analyzed profiles
    const kpiGrid = el("div", "lt-kpi-grid");
    const addKpi = (label, val, sub) => {
      const c = el("div", "lt-kpi-card");
      c.append(el("div", "lt-kpi-val tabular", val), el("div", "lt-kpi-lbl", label));
      if (sub) c.append(el("div", "lt-kpi-sub", sub));
      kpiGrid.appendChild(c);
    };
    addKpi("Analyzed profiles", `${stats.nAnalyzed} / ${stats.totalProfiles}`, "Excludes 403 / failed fetches");
    addKpi("Mean links / profile", stats.nAnalyzed ? stats.meanLinks.toFixed(2) : "—", `n = ${stats.nAnalyzed} analyzed`);
    addKpi("Median links / profile", stats.nAnalyzed ? stats.medianLinks.toFixed(1) : "—", `Min ${stats.minLinks} · Max ${stats.maxLinks}`);
    addKpi("Avg distinct platforms", stats.nAnalyzed ? stats.avgDistinctPlatforms.toFixed(2) : "—", "Known platforms per creator");
    addKpi("Duplicate links retained", String(stats.totalDuplicates), `${stats.profilesWithDupes} profile(s) with dupes`);
    body.appendChild(kpiGrid);

    // 1. Extraction completeness & missing data
    const sec1 = el("div", "lt-grid-2");
    sec1.appendChild(renderHBar(
      "Extraction completeness & missing data",
      `Out of N = ${stats.totalProfiles} observed Linktree profile(s). Access denied / failed fetches are never treated as zero links.`,
      stats.statusRows.map((s) => ({
        label: s.label,
        value: s.count,
        valueText: `${s.count} (${s.pctProfiles.toFixed(1)}%)`,
        color: s.status === "complete" ? "#10b981" : s.status === "partial" ? "#3b82f6" : s.status === "no_links_found" ? "#06b6d4" : s.status === "access_denied" ? "#f59e0b" : "#ef4444",
      })),
      10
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

    // 2. Platforms & Categories
    const sec2 = el("div", "lt-grid-2");
    sec2.appendChild(renderHBar(
      "Most frequently linked platforms",
      `Creators linking each platform (% of n = ${stats.nAnalyzed} analyzed profiles).`,
      stats.platforms.map((p) => ({
        label: p.platform,
        value: p.creators,
        valueText: `${p.creators} (${p.pctAnalyzed.toFixed(1)}%)`,
      })),
      12
    ));
    sec2.appendChild(renderHBar(
      "Destination categories",
      `Share of N = ${stats.totalLinks} total extracted links (transparent registry taxonomy).`,
      stats.categories.map((c) => ({
        label: c.label,
        value: c.links,
        valueText: `${c.links} (${c.pctLinks.toFixed(1)}%)`,
      })),
      12
    ));
    body.appendChild(sec2);

    body.appendChild(el(
      "p",
      "stat-chart-sub",
      `Platform denominators: % Analyzed (n=${stats.nAnalyzed} parsed Linktree profiles) · % Authors (N=${stats.totalAllAuthors} archived creators) · % Links (N=${stats.totalLinks} extracted links)`
    ));
    body.appendChild(renderSortableTable({
      sortId: "lt-platforms",
      caption: `Platform prevalence (n=${stats.nAnalyzed} analyzed, N=${stats.totalAllAuthors} all authors, N=${stats.totalLinks} links)`,
      columns: [
        { label: "Platform", key: "platform" },
        { label: "Category", key: "category", render: (r) => CATEGORY_LABELS[r.category] || r.category },
        { label: "Links", key: "links", align: "right" },
        { label: "Creators", key: "creators", align: "right" },
        { label: `% Analyzed`, key: "pctAnalyzed", align: "right", render: (r) => `${r.pctAnalyzed.toFixed(1)}%` },
        { label: `% Authors`, key: "pctAllAuthors", align: "right", render: (r) => `${r.pctAllAuthors.toFixed(1)}%` },
        { label: `% Links`, key: "pctLinks", align: "right", render: (r) => `${r.pctLinks.toFixed(1)}%` },
        { label: "Mean pos.", key: "meanPos", align: "right", render: (r) => (r.meanPos !== null ? r.meanPos.toFixed(1) : "—") },
        { label: "% 1st", key: "firstPct", align: "right", render: (r) => `${r.firstPct.toFixed(1)}%` },
        { label: "% Top 3", key: "top3Pct", align: "right", render: (r) => `${r.top3Pct.toFixed(1)}%` },
      ],
      rows: stats.platforms,
      emptyText: "No links extracted from successfully analyzed profiles.",
    }, rerender));

    // 3. Co-occurrence & Multi-link / Duplicate analysis
    const sec3 = el("div", "lt-grid-2");
    sec3.appendChild(renderHBar(
      "Platform co-occurrence pairs",
      `Pairs of distinct known platforms linked together by the same creator (n = ${stats.nAnalyzed}).`,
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
        { label: "Platform (≥2 links)", key: "platform" },
        { label: "Profiles", key: "profiles", align: "right" },
        { label: "Extra links beyond 1st", key: "extraLinks", align: "right" },
      ],
      rows: stats.multiLinkRows,
      emptyText: "No creator linked the same platform more than once.",
    }, rerender));
    body.appendChild(sec3);

    // 4. Top registrable domains (PSL-aware)
    body.appendChild(renderSortableTable({
      sortId: "lt-domains",
      caption: "Top registrable destination domains (eTLD+1)",
      columns: [
        { label: "Registrable domain", key: "domain" },
        { label: "Inferred platform", key: "platform" },
        { label: "Category", key: "category", render: (r) => CATEGORY_LABELS[r.category] || r.category },
        { label: "Links", key: "links", align: "right" },
        { label: "Creators", key: "creators", align: "right" },
        { label: "% of all links", key: "pctLinks", align: "right", render: (r) => `${r.pctLinks.toFixed(1)}%` },
      ],
      rows: stats.domains,
      maxRows: 30,
    }, rerender));

    // 5. Longitudinal snapshot diffs (if historical observations exist)
    if (stats.diffs.length > 0) {
      body.appendChild(el("h2", "section-subhead", `Longitudinal snapshot changes (${stats.diffs.length})`));
      body.appendChild(renderSortableTable({
        sortId: "lt-diffs",
        caption: "Historical changes detected between consecutive Linktree snapshots",
        columns: [
          { label: "From", key: "from_extracted_at", render: (r) => String(r.from_extracted_at || "").slice(0, 10) },
          { label: "To", key: "to_extracted_at", render: (r) => String(r.to_extracted_at || "").slice(0, 10) },
          { label: "Link delta", key: "link_count_delta", align: "right" },
          { label: "Added URLs", key: "added_urls", align: "right", render: (r) => (r.added_urls || []).length },
          { label: "Removed URLs", key: "removed_urls", align: "right", render: (r) => (r.removed_urls || []).length },
          { label: "Reordered", key: "reordered_urls", align: "right", render: (r) => (r.reordered_urls || []).length },
          { label: "Platforms +/-", key: "platforms_added", render: (r) => `+${(r.platforms_added || []).length} / -${(r.platforms_removed || []).length}` },
        ],
        rows: stats.diffs,
      }, rerender));
    }

    // Methodology transparency note
    body.appendChild(el(
      "p",
      "stat-chart-sub lt-method-note",
      `Methodology: schema v${stats.schemaVersion} · parser ${stats.parserVersion}. Every creator percentage clearly states its denominator (analyzed Linktree profiles n=${stats.nAnalyzed} vs. all archived authors N=${stats.totalAllAuthors}). Duplicate links are retained with is_duplicate=true. Inaccessible / HTTP 403 pages are excluded from link averages. Exports omit direct creator handles and URLs while Pseudonymize is checked.`
    ));
  }

  window.ExitTikTokLinktreeStatsUI = {
    renderLinktreeSection,
    computeLinktreeAnalytics,
    renderCsvs,
  };
})();
