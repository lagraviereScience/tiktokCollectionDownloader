(function () {
  "use strict";

  const MAX_AUTHOR_CACHE = 50;
  const authorCache = new Map(); // authorId -> full profile JSON
  const AVATAR_PALETTE = [
    "#b8432d", "#245994", "#246e49", "#875013",
    "#5c3ca8", "#9c286c", "#086f85", "#434c5e",
  ];

  const dirState = {
    query: "",
    filter: "all", // all | has_bio | has_links | incomplete
    sort: "videos-desc",
  };

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function avatarColor(seed) {
    let hash = 0;
    const str = String(seed || "creator");
    for (let i = 0; i < str.length; i += 1) {
      hash = (hash * 31 + str.charCodeAt(i)) | 0;
    }
    return AVATAR_PALETTE[Math.abs(hash) % AVATAR_PALETTE.length];
  }

  function avatarInitials(displayName, username) {
    const src = String(displayName || username || "?").trim().replace(/^@/, "");
    const parts = src.split(/\s+/).filter(Boolean);
    if (parts.length >= 2) {
      return (Array.from(parts[0])[0] + Array.from(parts[1])[0]).toUpperCase();
    }
    return Array.from(src).slice(0, 2).join("").toUpperCase() || "?";
  }

  function isSafeExternalUrl(raw) {
    if (typeof raw !== "string" || !raw.trim()) return false;
    try {
      const u = new URL(raw.trim());
      if (u.protocol !== "https:" && u.protocol !== "http:") return false;
      if (u.username || u.password) return false;
      return true;
    } catch (_) {
      return false;
    }
  }

  function isSafeTikTokProfileUrl(raw) {
    if (!isSafeExternalUrl(raw)) return false;
    try {
      const u = new URL(raw.trim());
      const h = u.hostname.toLowerCase();
      return u.protocol === "https:" && (h === "www.tiktok.com" || h === "tiktok.com" || h === "m.tiktok.com");
    } catch (_) {
      return false;
    }
  }

  function sanitizeHandle(raw) {
    if (typeof raw !== "string") return null;
    const cleaned = raw.trim().replace(/^@/, "");
    if (!cleaned || cleaned.length > 64 || cleaned.includes("..")) return null;
    return /^[A-Za-z0-9._]+$/.test(cleaned) ? cleaned : null;
  }

  function isUnknownAuthorId(authorId) {
    if (!authorId) return true;
    const s = String(authorId);
    return s === "unknown" || s === "author-unknown" || s.startsWith("unknown:");
  }

  function formatDateSafe(iso, precision) {
    if (!iso) return "—";
    if (precision === "date" && /^\d{4}-\d{2}-\d{2}$/.test(iso)) {
      const parts = iso.split("-").map(Number);
      const d = new Date(Date.UTC(parts[0], parts[1] - 1, parts[2]));
      if (!Number.isNaN(d.getTime())) {
        try {
          return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
        } catch (_) {
          return iso;
        }
      }
      return iso;
    }
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    try {
      return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
    } catch (_) {
      return iso.slice(0, 10);
    }
  }

  function createVerifiedIcon() {
    const svgNS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(svgNS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("width", "14");
    svg.setAttribute("height", "14");
    svg.setAttribute("class", "author-verified-icon");
    svg.setAttribute("aria-label", "Verified account");
    svg.setAttribute("role", "img");
    const circle = document.createElementNS(svgNS, "circle");
    circle.setAttribute("cx", "12");
    circle.setAttribute("cy", "12");
    circle.setAttribute("r", "10");
    circle.setAttribute("fill", "currentColor");
    const path = document.createElementNS(svgNS, "path");
    path.setAttribute("d", "m8.5 12.2 2.4 2.4 4.8-5.1");
    path.setAttribute("fill", "none");
    path.setAttribute("stroke", "var(--bg-elev)");
    path.setAttribute("stroke-width", "2.2");
    path.setAttribute("stroke-linecap", "round");
    path.setAttribute("stroke-linejoin", "round");
    svg.append(circle, path);
    return svg;
  }

  function createExternalIcon() {
    const svgNS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(svgNS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("width", "13");
    svg.setAttribute("height", "13");
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "2");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    const p1 = document.createElementNS(svgNS, "path");
    p1.setAttribute("d", "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6");
    const poly = document.createElementNS(svgNS, "polyline");
    poly.setAttribute("points", "15 3 21 3 21 9");
    const line = document.createElementNS(svgNS, "line");
    line.setAttribute("x1", "10");
    line.setAttribute("y1", "14");
    line.setAttribute("x2", "21");
    line.setAttribute("y2", "3");
    svg.append(p1, poly, line);
    return svg;
  }

  /**
   * SINGLE reusable clickable author link helper used EVERYWHERE in LocalApp
   * (video table, video player bar, Authors directory, Statistics tables/charts, drilldowns).
   */
  function createAuthorLink(authorId, label, opts) {
    const options = opts || {};
    const text = String(label || "Unknown creator").trim() || "Unknown creator";
    const onOpen = options.onOpen;
    if (!authorId || isUnknownAuthorId(authorId) || typeof onOpen !== "function") {
      return el("span", options.className || "author-plain", text);
    }
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `author-link${options.className ? " " + options.className : ""}`;
    btn.textContent = text;
    btn.setAttribute("aria-label", options.ariaLabel || `View archived profile for ${text}`);
    if (options.verified) {
      btn.append(" ", createVerifiedIcon());
    }
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      onOpen(authorId);
    });
    return btn;
  }

  function statusBadgeMeta(status) {
    switch (String(status || "").toLowerCase()) {
      case "complete":
        return { label: "Complete", cls: "status-pill status-complete" };
      case "partial":
        return { label: "Partial", cls: "status-pill status-partial" };
      case "private":
        return { label: "Private", cls: "status-pill status-muted" };
      case "unavailable":
        return { label: "Unavailable", cls: "status-pill status-muted" };
      case "failed":
        return { label: "Failed", cls: "status-pill status-failed" };
      default:
        return { label: "Metadata only", cls: "status-pill status-muted" };
    }
  }

  function authorDisplayLabel(author) {
    if (!author) return "Unknown creator";
    if (author.display_name && author.display_name.trim()) return author.display_name.trim();
    if (author.username && author.username.trim()) return `@${author.username.trim().replace(/^@/, "")}`;
    return author.id === "author-unknown" ? "Unknown creator" : author.id;
  }

  function getAuthorSummary(manifest, authorId) {
    if (!manifest || !authorId) return null;
    const list = Array.isArray(manifest.authors) ? manifest.authors : [];
    const exact = list.find((a) => a.id === authorId);
    if (exact) return exact;
    return null;
  }

  function buildFallbackAuthorsFromCollections(manifest) {
    const map = new Map();
    const cols = Array.isArray(manifest && manifest.collections) ? manifest.collections : [];
    for (const col of cols) {
      for (const v of col.videos || []) {
        if (isUnknownAuthorId(v.author_id) && !sanitizeHandle(v.uploader)) continue;
        const cleanHandle = sanitizeHandle(v.uploader);
        const key = v.author_id || (cleanHandle ? `handle:${cleanHandle.toLowerCase()}` : null);
        if (!key) continue;
        if (!map.has(key)) {
          map.set(key, {
            id: key,
            tiktok_user_id: null,
            username: cleanHandle || null,
            display_name: cleanHandle ? `@${cleanHandle}` : "Creator",
            profile_path: null,
            profile_script_path: null,
            profile_url: cleanHandle ? `https://www.tiktok.com/@${encodeURIComponent(cleanHandle)}` : null,
            verified: false,
            status: "legacy",
            has_bio: false,
            link_count: 0,
            archived_video_count: 0,
            collection_count: 0,
            _cols: new Set(),
          });
        }
        const entry = map.get(key);
        entry.archived_video_count += 1;
        entry._cols.add(col.id);
      }
    }
    return Array.from(map.values())
      .map((a) => ({
        id: a.id,
        tiktok_user_id: a.tiktok_user_id,
        username: a.username,
        display_name: a.display_name,
        profile_path: a.profile_path,
        profile_script_path: a.profile_script_path,
        profile_url: a.profile_url,
        verified: a.verified,
        status: a.status,
        has_bio: a.has_bio,
        link_count: a.link_count,
        archived_video_count: a.archived_video_count,
        collection_count: a._cols.size,
      }))
      .sort((a, b) => b.archived_video_count - a.archived_video_count);
  }

  function listAuthors(manifest) {
    if (manifest && Array.isArray(manifest.authors) && manifest.authors.length > 0) {
      return manifest.authors;
    }
    return buildFallbackAuthorsFromCollections(manifest);
  }

  function cacheSet(key, val) {
    if (authorCache.has(key)) authorCache.delete(key);
    else if (authorCache.size >= MAX_AUTHOR_CACHE) {
      const oldest = authorCache.keys().next().value;
      if (oldest !== undefined) authorCache.delete(oldest);
    }
    authorCache.set(key, val);
  }

  function loadAuthorScriptLazy(authorId, scriptRelPath, helpers) {
    return new Promise((resolve, reject) => {
      const normalized = String(scriptRelPath || "").replace(/^\.\//, "");
      if (
        !helpers.isSafeRelativePath(scriptRelPath) ||
        !normalized.startsWith("authors/") ||
        !normalized.endsWith(".js")
      ) {
        reject(new Error("unsafe author path"));
        return;
      }
      const store = window.ExitTikTokAuthors;
      const existing = store && Object.prototype.hasOwnProperty.call(store, authorId) ? store[authorId] : null;
      if (existing) {
        delete store[authorId];
        resolve(existing);
        return;
      }
      const script = document.createElement("script");
      script.src = helpers.toSafeRelativeUrl(scriptRelPath);
      script.async = true;
      script.onload = () => {
        const st = window.ExitTikTokAuthors;
        const data = st && Object.prototype.hasOwnProperty.call(st, authorId) ? st[authorId] : null;
        if (st && Object.prototype.hasOwnProperty.call(st, authorId)) {
          delete st[authorId];
        }
        script.remove();
        if (data && typeof data === "object") resolve(data);
        else reject(new Error("missing author payload"));
      };
      script.onerror = () => {
        script.remove();
        reject(new Error("author script failed"));
      };
      document.head.appendChild(script);
    });
  }

  async function loadAuthorProfile(summary, sourceMode, fileMap, helpers) {
    if (!summary) return null;
    if (authorCache.has(summary.id)) return authorCache.get(summary.id);
    if (!summary.profile_path && !summary.profile_script_path) return null;

    let doc = null;
    if (sourceMode === "direct" && summary.profile_script_path) {
      doc = await loadAuthorScriptLazy(summary.id, summary.profile_script_path, helpers);
    } else if (summary.profile_path) {
      const rel = helpers.normalizePath(summary.profile_path.replace(/^\.\//, ""));
      const entry = fileMap && fileMap.get(rel);
      if (entry) {
        const file = await helpers.getFileFromEntry(entry);
        doc = JSON.parse(await file.text());
      }
    }
    if (doc) cacheSet(summary.id, doc);
    return doc;
  }

  function clearCache() {
    authorCache.clear();
  }

  /**
   * Render text containing HTTP/HTTPS URLs as safe DOM nodes (never innerHTML).
   */
  function appendLinkifiedText(parent, text) {
    const src = String(text || "");
    const re = /https?:\/\/[^\s<>"')\]\u200b]+/g;
    let last = 0;
    let match;
    while ((match = re.exec(src)) !== null) {
      if (match.index > last) {
        parent.appendChild(document.createTextNode(src.slice(last, match.index)));
      }
      const rawUrl = match[0].replace(/[.,;:!?]+$/, "");
      const trailing = match[0].slice(rawUrl.length);
      if (isSafeExternalUrl(rawUrl)) {
        const a = document.createElement("a");
        a.href = rawUrl;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.className = "ext-link";
        a.textContent = rawUrl;
        const sr = el("span", "sr-only", " (opens in a new tab)");
        a.appendChild(sr);
        parent.appendChild(a);
      } else {
        parent.appendChild(document.createTextNode(rawUrl));
      }
      if (trailing) {
        parent.appendChild(document.createTextNode(trailing));
      }
      last = match.index + match[0].length;
    }
    if (last < src.length) {
      parent.appendChild(document.createTextNode(src.slice(last)));
    }
  }

  function collectVideosForAuthor(manifest, authorId) {
    const out = [];
    for (const col of (manifest && manifest.collections) || []) {
      for (const v of col.videos || []) {
        const vidAuthor = v.author_id || (v.uploader ? `handle:${String(v.uploader).toLowerCase()}` : "author-unknown");
        if (vidAuthor === authorId) {
          out.push({ video: v, collection: col });
        }
      }
    }
    return out;
  }

  /**
   * Render the Authors Directory view (searchable, filterable, sortable table).
   */
  function renderAuthorsDirectory(container, manifest, opts) {
    container.innerHTML = "";
    const allAuthors = listAuthors(manifest);
    const onOpenAuthor = opts.onOpenAuthor;

    const head = el("div", "section-head");
    const headLeft = el("div");
    headLeft.appendChild(el("h1", "", "Authors"));
    const withBioCount = allAuthors.filter((a) => a.has_bio).length;
    const withLinksCount = allAuthors.filter((a) => (a.link_count || 0) > 0).length;
    headLeft.appendChild(
      el(
        "p",
        "muted",
        `${allAuthors.length.toLocaleString()} unique creator${allAuthors.length === 1 ? "" : "s"} · ${withBioCount} with archived bio · ${withLinksCount} with public links`
      )
    );
    head.appendChild(headLeft);

    const controls = el("div", "table-controls");
    const search = document.createElement("input");
    search.type = "search";
    search.className = "input";
    search.placeholder = "Search creators or @handles...";
    search.setAttribute("aria-label", "Search authors");
    search.value = dirState.query;

    const filterSel = document.createElement("select");
    filterSel.className = "input select";
    filterSel.setAttribute("aria-label", "Filter authors");
    [
      ["all", "All authors"],
      ["has_bio", "With archived bio"],
      ["has_links", "With public links"],
      ["incomplete", "Partial / unavailable"],
    ].forEach(([val, label]) => {
      const o = document.createElement("option");
      o.value = val;
      o.textContent = label;
      if (dirState.filter === val) o.selected = true;
      filterSel.appendChild(o);
    });

    const sortSel = document.createElement("select");
    sortSel.className = "input select";
    sortSel.setAttribute("aria-label", "Sort authors");
    [
      ["videos-desc", "Most videos first"],
      ["videos-asc", "Fewest videos first"],
      ["collections-desc", "Most collections"],
      ["name-asc", "Name A–Z"],
      ["links-desc", "Most links"],
    ].forEach(([val, label]) => {
      const o = document.createElement("option");
      o.value = val;
      o.textContent = label;
      if (dirState.sort === val) o.selected = true;
      sortSel.appendChild(o);
    });

    controls.append(search, filterSel, sortSel);
    head.appendChild(controls);
    container.appendChild(head);

    if (!manifest.authors_included) {
      const notice = el(
        "div",
        "archive-notice",
        "This archive was created before ReplicatedBio author snapshots were introduced. Basic creator handles from video metadata are listed below."
      );
      notice.setAttribute("role", "status");
      container.appendChild(notice);
    }

    const wrap = el("div", "table-wrap");
    const table = document.createElement("table");
    table.className = "video-table authors-table";
    table.appendChild(el("caption", "sr-only", "Archived creators in this archive"));

    const thead = document.createElement("thead");
    const hrow = document.createElement("tr");
    [
      ["Author", ""],
      ["Videos", "col-num"],
      ["Collections", "col-num"],
      ["Links", "col-num"],
      ["Profile status", ""],
    ].forEach(([label, cls]) => {
      const th = el("th", cls, label);
      th.setAttribute("scope", "col");
      hrow.appendChild(th);
    });
    thead.appendChild(hrow);
    const tbody = document.createElement("tbody");
    table.append(thead, tbody);
    wrap.appendChild(table);
    const empty = el("p", "empty-state hidden", "No authors match your search or filter.");
    empty.setAttribute("role", "status");
    wrap.appendChild(empty);
    container.appendChild(wrap);

    function drawRows() {
      const q = dirState.query.trim().toLowerCase();
      let list = allAuthors.filter((a) => {
        if (dirState.filter === "has_bio" && !a.has_bio) return false;
        if (dirState.filter === "has_links" && !(a.link_count > 0)) return false;
        if (dirState.filter === "incomplete" && a.status === "complete") return false;
        if (!q) return true;
        return (
          String(a.display_name || "").toLowerCase().includes(q) ||
          String(a.username || "").toLowerCase().includes(q) ||
          String(a.tiktok_user_id || "").toLowerCase().includes(q)
        );
      });

      list = list.slice().sort((a, b) => {
        switch (dirState.sort) {
          case "videos-asc":
            return (a.archived_video_count || 0) - (b.archived_video_count || 0);
          case "collections-desc":
            return (b.collection_count || 0) - (a.collection_count || 0) || (b.archived_video_count || 0) - (a.archived_video_count || 0);
          case "name-asc":
            return authorDisplayLabel(a).localeCompare(authorDisplayLabel(b));
          case "links-desc":
            return (b.link_count || 0) - (a.link_count || 0) || (b.archived_video_count || 0) - (a.archived_video_count || 0);
          default:
            return (b.archived_video_count || 0) - (a.archived_video_count || 0) || authorDisplayLabel(a).localeCompare(authorDisplayLabel(b));
        }
      });

      tbody.innerHTML = "";
      empty.classList.toggle("hidden", list.length > 0);
      const frag = document.createDocumentFragment();
      for (const a of list) {
        const tr = document.createElement("tr");
        const tdAuthor = document.createElement("td");
        const cell = el("div", "author-cell");
        const av = el("span", "author-avatar-sm", avatarInitials(a.display_name, a.username));
        av.style.background = avatarColor(a.username || a.display_name || a.id);
        av.setAttribute("aria-hidden", "true");
        const textWrap = el("div", "author-cell-text");
        textWrap.appendChild(
          createAuthorLink(a.id, authorDisplayLabel(a), {
            onOpen: onOpenAuthor,
            verified: Boolean(a.verified),
          })
        );
        if (a.username) {
          textWrap.appendChild(el("div", "video-sub-cell", `@${String(a.username).replace(/^@/, "")}`));
        }
        cell.append(av, textWrap);
        tdAuthor.appendChild(cell);

        const tdVids = el("td", "col-num tabular", String(a.archived_video_count || 0));
        const tdCols = el("td", "col-num tabular", String(a.collection_count || 0));
        const tdLinks = el("td", "col-num tabular", a.link_count ? String(a.link_count) : "—");
        const tdStatus = document.createElement("td");
        const badgeMeta = statusBadgeMeta(a.status);
        const badge = el("span", badgeMeta.cls, badgeMeta.label);
        tdStatus.appendChild(badge);
        if (a.has_bio) {
          tdStatus.append(" ", el("span", "bio-dot-pill", "Bio"));
        }

        tr.append(tdAuthor, tdVids, tdCols, tdLinks, tdStatus);
        tr.addEventListener("click", () => onOpenAuthor(a.id));
        frag.appendChild(tr);
      }
      tbody.appendChild(frag);
    }

    search.addEventListener("input", () => { dirState.query = search.value; drawRows(); });
    filterSel.addEventListener("change", () => { dirState.filter = filterSel.value; drawRows(); });
    sortSel.addEventListener("change", () => { dirState.sort = sortSel.value; drawRows(); });
    drawRows();
  }

  /**
   * Render the ReplicatedBio profile view for one creator.
   */
  async function renderReplicatedBio(container, manifest, authorId, opts) {
    container.innerHTML = "";
    const summary = getAuthorSummary(manifest, authorId) ||
      listAuthors(manifest).find((a) => a.id === authorId) || {
        id: authorId,
        display_name: "Unknown creator",
        username: null,
        status: "unavailable",
        has_bio: false,
        link_count: 0,
        archived_video_count: 0,
        collection_count: 0,
      };

    const nav = el("div", "detail-nav");
    const backBtn = document.createElement("button");
    backBtn.type = "button";
    backBtn.className = "btn btn-ghost";
    backBtn.textContent = `← ${opts.backLabel || "Back"}`;
    backBtn.addEventListener("click", opts.onBack);
    nav.appendChild(backBtn);
    container.appendChild(nav);

    const statusLine = el("div", "bio-loading", "Loading archived profile...");
    statusLine.setAttribute("role", "status");
    container.appendChild(statusLine);

    let doc = null;
    try {
      doc = await loadAuthorProfile(summary, opts.sourceMode, opts.fileMap, opts.helpers);
    } catch (_) {
      doc = null;
    }
    if (opts.isStale && opts.isStale()) return;
    statusLine.remove();

    const data = doc || summary;
    const displayName = authorDisplayLabel(data);
    const username = data.username ? String(data.username).replace(/^@/, "") : "";
    const status = data.status || summary.status || "unavailable";
    const statusMeta = statusBadgeMeta(status);
    const isLegacy = status === "legacy";
    const links = Array.isArray(data.links) ? data.links : [];
    const videosForAuthor = collectVideosForAuthor(manifest, authorId);

    // Header card
    const card = el("article", "replicated-bio-card");
    const hero = el("div", "bio-hero");
    const av = el("div", "author-avatar-lg", avatarInitials(displayName, username));
    av.style.background = avatarColor(username || displayName || authorId);
    av.setAttribute("aria-hidden", "true");

    const identity = el("div", "bio-identity");
    const titleRow = el("div", "bio-title-row");
    const h1 = el("h1", "bio-display-name", displayName);
    titleRow.appendChild(h1);
    if (data.verified) titleRow.appendChild(createVerifiedIcon());
    titleRow.appendChild(el("span", statusMeta.cls, isLegacy ? "Basic metadata" : statusMeta.label));
    identity.appendChild(titleRow);

    const handleRow = el("div", "bio-handle-row");
    if (username) handleRow.appendChild(el("span", "bio-handle", `@${username}`));
    if (data.tiktok_user_id) {
      handleRow.appendChild(el("span", "bio-id-chip tabular", `ID: ${data.tiktok_user_id}`));
    }
    if (isSafeTikTokProfileUrl(data.profile_url)) {
      const ext = document.createElement("a");
      ext.href = data.profile_url;
      ext.target = "_blank";
      ext.rel = "noopener noreferrer";
      ext.className = "bio-ext-profile-link";
      ext.append("Open on TikTok ", createExternalIcon(), el("span", "sr-only", " (opens in a new tab)"));
      handleRow.appendChild(ext);
    }
    if (handleRow.childNodes.length) identity.appendChild(handleRow);

    if (data.archived_at) {
      identity.appendChild(
        el(
          "p",
          "bio-snapshot-note",
          `Profile information archived on ${formatDateSafe(data.archived_at, "timestamp")}. Stored offline — changes on TikTok after this date are not reflected.`
        )
      );
    } else if (data.profile_last_checked_at) {
      identity.appendChild(
        el(
          "p",
          "bio-snapshot-note",
          `Profile page could not be archived (last checked ${formatDateSafe(data.profile_last_checked_at, "timestamp")}). Showing basic metadata captured from archived videos.`
        )
      );
    }
    hero.append(av, identity);
    card.appendChild(hero);

    // Biography section
    const bioSection = el("section", "bio-section");
    bioSection.appendChild(el("h2", "bio-section-title", "Biography"));
    if (data.bio && String(data.bio).trim()) {
      const bioP = el("p", "bio-text");
      appendLinkifiedText(bioP, data.bio);
      bioSection.appendChild(bioP);
    } else if (data.is_private || status === "private") {
      bioSection.appendChild(el("p", "bio-empty", "This TikTok account was private when archived; its biography could not be accessed."));
    } else if (isLegacy) {
      bioSection.appendChild(el("p", "bio-empty", "This archive predates ReplicatedBio snapshots, so only the creator handle from video metadata is available."));
    } else if (status === "failed" || status === "unavailable") {
      bioSection.appendChild(
        el(
          "p",
          "bio-empty",
          data.error || "The public profile page could not be retrieved when this archive was created."
        )
      );
    } else {
      bioSection.appendChild(el("p", "bio-empty", "No public biography text was listed on this profile at archive time."));
    }
    card.appendChild(bioSection);

    // Public links & expanded Linktree / aggregator links
    const linksSection = el("section", "bio-section");
    linksSection.appendChild(el("h2", "bio-section-title", "Public links"));
    if (!links.length) {
      linksSection.appendChild(el("p", "bio-empty", "No public links were found in this profile's bio."));
    } else {
      const directLinks = links.filter((l) => l.source === "bio" || l.source === "bio_link");
      const expandedLinks = links.filter((l) => l.source !== "bio" && l.source !== "bio_link");

      const renderLinkGroup = (label, items) => {
        if (!items.length) return;
        const grp = el("div", "bio-link-group");
        if (directLinks.length && expandedLinks.length) {
          grp.appendChild(el("h3", "bio-link-group-title", label));
        }
        const ul = el("ul", "bio-link-list");
        for (const l of items) {
          const li = el("li", "bio-link-item");
          const top = el("div", "bio-link-top");
          if (isSafeExternalUrl(l.url)) {
            const a = document.createElement("a");
            a.href = l.url;
            a.target = "_blank";
            a.rel = "noopener noreferrer";
            a.className = "bio-link-anchor";
            a.append(l.title || l.url, " ", createExternalIcon(), el("span", "sr-only", " (opens in a new tab)"));
            top.appendChild(a);
          } else {
            top.appendChild(el("span", "bio-link-anchor", l.title || l.url || "Link"));
          }
          if (l.source && l.source !== "bio" && l.source !== "bio_link") {
            top.appendChild(el("span", "bio-source-pill", l.source));
          }
          if (l.status && l.status !== "available") {
            const isDelegatedLt = l.status === "not_applicable" && /^linktree/i.test(String(l.title || ""));
            if (isDelegatedLt) {
              top.appendChild(el("span", "bio-source-pill", "Analyzed below"));
            } else {
              const sm = statusBadgeMeta(l.status === "no_links_found" ? "unavailable" : l.status);
              top.appendChild(el("span", sm.cls, l.status.replace(/_/g, " ")));
            }
          }
          li.appendChild(top);
          if (l.url) {
            li.appendChild(el("div", "bio-link-url", l.url));
          }
          if (l.description) {
            li.appendChild(el("div", "bio-link-desc", l.description));
          }
          if (l.note) {
            li.appendChild(el("div", "bio-link-note", l.note));
          }
          ul.appendChild(li);
        }
        grp.appendChild(ul);
        linksSection.appendChild(grp);
      };

      renderLinkGroup("Profile & bio links", directLinks);
      renderLinkGroup("Expanded Linktree & link pages", expandedLinks);
    }
    card.appendChild(linksSection);

    // Structured Linktree Research Snapshots (when present in schema v2+)
    const ltProfiles = Array.isArray(data.linktree_profiles) ? data.linktree_profiles : [];
    if (ltProfiles.length > 0) {
      const ltSection = el("section", "bio-section");
      ltSection.appendChild(el("h2", "bio-section-title", "Structured Linktree metadata"));
      ltSection.appendChild(
        el(
          "p",
          "bio-snapshot-note",
          "Extracted facts (title, URL, position, section) come directly from the public Linktree response. Platform, category, and confidence pills are inferred locally by the classification registry."
        )
      );
      for (const lp of ltProfiles) {
        const box = el("div", "lt-bio-box");
        const metaRow = el("div", "lt-bio-meta");
        metaRow.appendChild(el("span", `status-pill ${lp.status === "complete" ? "status-complete" : lp.status === "access_denied" ? "status-partial" : "status-muted"}`, String(lp.status || "").replace(/_/g, " ")));
        if (lp.extraction_method && lp.extraction_method !== "none") {
          metaRow.appendChild(el("span", "bio-source-pill", `method: ${lp.extraction_method}`));
        }
        if (lp.ingest_source) {
          metaRow.appendChild(el("span", "bio-source-pill", `source: ${String(lp.ingest_source).replace(/_/g, " ")}`));
        }
        if (lp.parser_version) {
          metaRow.appendChild(el("span", "bio-id-chip", lp.parser_version));
        }
        if (lp.classifier_version) {
          metaRow.appendChild(el("span", "bio-id-chip", lp.classifier_version));
        }
        if (typeof lp.completeness === "number") {
          metaRow.appendChild(el("span", "bio-id-chip tabular", `Completeness ${Math.round(lp.completeness * 100)}%`));
        }
        if (lp.truncated) {
          metaRow.appendChild(el("span", "status-pill status-partial", "Truncated (>200 links)"));
        }
        if (lp.content_sha256) {
          metaRow.appendChild(el("span", "bio-id-chip", `SHA-256 ${String(lp.content_sha256).slice(0, 12)}…`));
        }
        box.appendChild(metaRow);
        if (lp.extracted_at) {
          box.appendChild(
            el("div", "bio-link-note", `Observed ${formatDateSafe(lp.extracted_at, "timestamp")}${Array.isArray(lp.strategies_attempted) && lp.strategies_attempted.length ? ` · Strategies tried: ${lp.strategies_attempted.join(", ")}` : ""}`)
          );
        }

        const lpLinks = Array.isArray(lp.links) ? lp.links : [];
        if (lpLinks.length > 0) {
          const ul = el("ul", "bio-link-list");
          for (const item of lpLinks) {
            const li = el("li", "bio-link-item");
            const top = el("div", "bio-link-top");
            const isBlockedSsrf = item.validation_status === "blocked_ssrf";
            if (!isBlockedSsrf && isSafeExternalUrl(item.original_url)) {
              const a = document.createElement("a");
              a.href = item.original_url;
              a.target = "_blank";
              a.rel = "noopener noreferrer";
              a.className = "bio-link-anchor";
              a.append(item.title || item.original_url, " ", createExternalIcon(), el("span", "sr-only", " (opens in a new tab)"));
              top.appendChild(a);
            } else {
              top.appendChild(el("span", "bio-link-anchor", item.title || item.original_url || "Link"));
              if (isBlockedSsrf) {
                top.appendChild(el("span", "status-pill status-failed", "Blocked unsafe URL"));
              }
            }
            if (item.platform && item.platform !== "unknown") {
              top.appendChild(el("span", "lt-chip lt-chip-platform", `Inferred: ${item.platform}`));
            }
            if (item.category) {
              top.appendChild(el("span", "lt-chip", String(item.category).replace(/_/g, " ")));
            }
            if (item.platform_confidence) {
              top.appendChild(el("span", "lt-chip", String(item.platform_confidence).replace(/_/g, " ")));
            }
            if (item.is_duplicate) {
              top.appendChild(el("span", "status-pill status-partial", "duplicate"));
            }
            if (item.thumbnail_url) {
              top.appendChild(el("span", "bio-source-pill", "thumbnail recorded"));
            }
            li.appendChild(top);
            const subParts = [];
            if (item.position) subParts.push(`#${item.position}`);
            if (item.registrable_domain) subParts.push(item.registrable_domain);
            if (item.group_header) subParts.push(`Group: ${item.group_header}`);
            if (item.source_section) subParts.push(item.source_section);
            if (subParts.length) {
              li.appendChild(el("div", "bio-link-url", subParts.join(" · ")));
            }
            if (item.description) {
              li.appendChild(el("div", "bio-link-desc", item.description));
            }
            ul.appendChild(li);
          }
          box.appendChild(ul);
        } else if (Array.isArray(lp.warnings) && lp.warnings.length > 0) {
          box.appendChild(el("p", "bio-empty", lp.warnings.join(" · ")));
        }
        if (Array.isArray(lp.notes) && lp.notes.length > 0) {
          box.appendChild(el("p", "bio-link-note", lp.notes.join(" · ")));
        }
        ltSection.appendChild(box);
      }
      card.appendChild(ltSection);
    }

    // Author archive statistics
    const statsData = (doc && doc.statistics) || null;
    const totalComments = statsData
      ? Number(statsData.total_text_comments || 0)
      : videosForAuthor.reduce((acc, it) => acc + Number((it.video.comments && it.video.comments.total_text_comments) || 0), 0);
    const totalReplies = statsData
      ? Number(statsData.total_replies || 0)
      : videosForAuthor.reduce((acc, it) => acc + Number((it.video.comments && it.video.comments.replies) || 0), 0);

    const colCounts = new Map();
    for (const it of videosForAuthor) {
      const entry = colCounts.get(it.collection.id) || { collection: it.collection, count: 0 };
      entry.count += 1;
      colCounts.set(it.collection.id, entry);
    }

    const statsSection = el("section", "bio-section");
    statsSection.appendChild(el("h2", "bio-section-title", "In your archive"));
    const kpiRow = el("div", "bio-kpi-row");
    const addKpi = (label, val) => {
      const k = el("div", "bio-kpi");
      k.append(el("span", "bio-kpi-val tabular", val), el("span", "bio-kpi-label", label));
      kpiRow.appendChild(k);
    };
    addKpi("Archived videos", videosForAuthor.length.toLocaleString());
    addKpi("Collections", colCounts.size.toLocaleString());
    addKpi("Text comments", totalComments.toLocaleString());
    addKpi("Replies", totalReplies.toLocaleString());
    if (statsData && statsData.earliest_published_at) {
      const earliest = formatDateSafe(statsData.earliest_published_at, statsData.earliest_published_at.length === 10 ? "date" : "timestamp");
      const latest = statsData.latest_published_at
        ? formatDateSafe(statsData.latest_published_at, statsData.latest_published_at.length === 10 ? "date" : "timestamp")
        : earliest;
      addKpi("Publication span", earliest === latest ? earliest : `${earliest} – ${latest}`);
    }
    statsSection.appendChild(kpiRow);

    if (colCounts.size) {
      const chips = el("div", "bio-col-chips");
      for (const entry of colCounts.values()) {
        const chip = document.createElement("button");
        chip.type = "button";
        chip.className = "bio-col-chip";
        chip.textContent = `${entry.collection.name} (${entry.count})`;
        chip.addEventListener("click", () => opts.onOpenCollection(entry.collection));
        chips.appendChild(chip);
      }
      statsSection.appendChild(chips);
    }
    card.appendChild(statsSection);
    container.appendChild(card);

    // Author's archived videos table
    const vidSection = el("section", "bio-videos-section");
    vidSection.appendChild(el("h2", "section-subhead", `Archived videos (${videosForAuthor.length})`));
    if (!videosForAuthor.length) {
      vidSection.appendChild(el("p", "empty-state", "No completed videos from this author in this archive."));
    } else {
      const wrap = el("div", "table-wrap");
      const table = document.createElement("table");
      table.className = "video-table";
      table.appendChild(el("caption", "sr-only", `Archived videos by ${displayName}`));
      const thead = document.createElement("thead");
      const hrow = document.createElement("tr");
      [
        ["Video", ""],
        ["Collection", ""],
        ["Published", "col-res"],
        ["Duration", "col-num"],
        ["Play", "col-act"],
      ].forEach(([label, cls]) => {
        const th = el("th", cls, label);
        th.setAttribute("scope", "col");
        hrow.appendChild(th);
      });
      thead.appendChild(hrow);
      const tbody = document.createElement("tbody");
      const listOnly = videosForAuthor.map((x) => x.video);
      videosForAuthor.forEach((entry, idx) => {
        const v = entry.video;
        const tr = document.createElement("tr");
        const tdT = document.createElement("td");
        tdT.appendChild(el("div", "video-title-cell", v.title || v.filename));
        const tdC = el("td");
        const colBtn = el("button", "author-link", entry.collection.name);
        colBtn.type = "button";
        colBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          opts.onOpenCollection(entry.collection);
        });
        tdC.appendChild(colBtn);
        const tdP = el("td", "col-res tabular", formatDateSafe(v.published_at, v.published_at_precision));
        const tdD = el("td", "col-num tabular", opts.formatDuration(v.duration_secs));
        const tdA = el("td", "col-act");
        const playBtn = document.createElement("button");
        playBtn.type = "button";
        playBtn.className = "play-pill-btn";
        playBtn.setAttribute("aria-label", `Play ${v.title || v.filename}`);
        playBtn.innerHTML = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true" focusable="false"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
        playBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          opts.onPlayVideos(listOnly, idx, displayName);
        });
        tdA.appendChild(playBtn);
        tr.append(tdT, tdC, tdP, tdD, tdA);
        tr.addEventListener("click", () => opts.onPlayVideos(listOnly, idx, displayName));
        tbody.appendChild(tr);
      });
      table.append(thead, tbody);
      wrap.appendChild(table);
      vidSection.appendChild(wrap);
    }
    container.appendChild(vidSection);
  }

  window.ExitTikTokAuthorsUI = {
    createAuthorLink,
    getAuthorSummary,
    listAuthors,
    authorDisplayLabel,
    isUnknownAuthorId,
    renderAuthorsDirectory,
    renderReplicatedBio,
    clearCache,
    formatDateSafe,
    isSafeExternalUrl,
    isSafeTikTokProfileUrl,
  };
})();
