(function () {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";
  const DRILLDOWN_PAGE_SIZE = 25;
  const TABLE_PAGE_SIZE = 20;

  // Transparent, editable local keyword taxonomy (English / French / Spanish).
  // Clearly presented to users as inferred locally from captions & hashtags.
  const THEME_RULES = [
    { name: "Tech & AI", tokens: ["ai", "ia", "artificial", "llm", "gpt", "claude", "openai", "gemini", "robot", "tech", "gadget", "homelab", "hardware", "gpu", "cpu", "server", "cyber", "cybersecurity", "linux", "docker", "apple", "android", "iphone", "smartphone", "technologie", "informatique", "tecnologia"] },
    { name: "Coding & Software", tokens: ["code", "coding", "programming", "dev", "developer", "rust", "python", "javascript", "typescript", "svelte", "react", "github", "opensource", "git", "sql", "api", "app", "software", "backend", "frontend", "css", "html", "bug", "webdev", "programmation", "developpeur", "codigo"] },
    { name: "Gaming", tokens: ["game", "gaming", "gamer", "playstation", "ps5", "xbox", "nintendo", "switch", "steam", "pcgaming", "minecraft", "fortnite", "valorant", "eldenring", "zelda", "rpg", "fps", "esports", "twitch", "jeuxvideo", "jeu", "videojuegos"] },
    { name: "Cinema & TV", tokens: ["movie", "movies", "film", "cinema", "series", "show", "netflix", "hbo", "actor", "actress", "director", "trailer", "scene", "hollywood", "anime", "manga", "oscars", "cine", "serie", "pelicula", "peliculas"] },
    { name: "Music & Audio", tokens: ["music", "song", "album", "singer", "rap", "hiphop", "rock", "pop", "jazz", "guitar", "piano", "beat", "producer", "concert", "vinyl", "audio", "playlist", "spotify", "musique", "chanson", "musica", "cancion"] },
    { name: "Comedy & Memes", tokens: ["funny", "comedy", "meme", "memes", "humor", "humour", "joke", "parody", "skit", "pov", "relatable", "lol", "drole", "blague", "risa", "gracioso", "chiste"] },
    { name: "Food & Cooking", tokens: ["food", "recipe", "cooking", "cook", "chef", "bake", "baking", "pasta", "pizza", "dessert", "coffee", "tea", "ramen", "sushi", "restaurant", "cuisine", "recette", "repas", "comida", "receta", "cocina"] },
    { name: "Science & Education", tokens: ["science", "physics", "chemistry", "biology", "space", "nasa", "astronomy", "math", "history", "learn", "education", "study", "tutorial", "explain", "explained", "facts", "psychology", "histoire", "apprendre", "ciencia", "historia"] },
    { name: "Fitness & Sports", tokens: ["fitness", "gym", "workout", "training", "run", "running", "muscle", "sport", "sports", "football", "soccer", "nba", "basketball", "tennis", "boxing", "mma", "yoga", "health", "musculation", "entrainement", "deporte"] },
    { name: "Travel & Nature", tokens: ["travel", "trip", "vacation", "nature", "mountain", "beach", "ocean", "forest", "hike", "hiking", "city", "japan", "paris", "roadtrip", "voyage", "randonnee", "viaje", "naturaleza"] },
    { name: "Fashion & Style", tokens: ["fashion", "outfit", "ootd", "style", "streetwear", "makeup", "skincare", "beauty", "hair", "shoes", "sneakers", "thrift", "mode", "beaute", "moda", "belleza"] },
    { name: "Art & Design", tokens: ["art", "artist", "drawing", "painting", "design", "ui", "ux", "illustration", "photography", "photo", "camera", "architecture", "sketch", "sculpture", "dessin", "peinture", "arte", "diseno"] },
    { name: "News & Society", tokens: ["news", "politics", "economy", "finance", "money", "business", "startup", "career", "job", "society", "world", "breaking", "actualite", "politique", "economie", "noticias", "economia"] },
    { name: "Lifestyle & Productivity", tokens: ["productivity", "habits", "routine", "minimalism", "home", "diy", "organize", "books", "reading", "vlog", "lifestyle", "life", "mindset", "motivation", "tips", "astuce", "livre", "consejos"] },
  ];

  // Multilingual stop words (EN / FR / ES + TikTok filler tags)
  const STOP_WORDS = new Set([
    "the", "and", "for", "that", "this", "with", "you", "your", "from", "have", "are", "was", "were", "will", "not", "but", "what", "all", "can", "had", "has", "out", "one", "get", "like", "just", "more", "about", "how", "when", "who", "they", "them", "their", "its", "been", "into", "than", "then", "also", "very", "here", "there", "some", "would", "could", "should", "make", "made", "know", "only", "over", "after", "before", "because", "really", "actually", "dont", "cant", "youre", "thats", "its", "ive", "im", "did", "does", "done", "too", "yes", "now", "way", "new", "day", "time", "video", "videos", "part", "watch", "follow", "save", "share", "comment", "comments", "check", "link", "bio", "fyp", "foryou", "foryoupage", "viral", "trending", "tiktok", "pourtoi", "parati", "xyzbca", "fy", "cap", "edit",
    "les", "des", "une", "est", "sont", "pour", "dans", "par", "sur", "pas", "plus", "avec", "tout", "tous", "mais", "qui", "que", "quoi", "comme", "cest", "etre", "avoir", "fait", "faire", "mon", "ton", "son", "mes", "tes", "ses", "nos", "vos", "leur", "leurs", "aux", "ces", "cette", "cet", "moi", "toi", "lui", "elle", "nous", "vous", "ils", "elles", "bien", "tres", "aussi", "quand", "donc", "alors", "chez", "entre", "vers", "sans", "sous", "encore",
    "los", "las", "una", "uno", "por", "para", "con", "sin", "del", "que", "como", "pero", "mas", "muy", "este", "esta", "estos", "estas", "todo", "todos", "sobre", "entre", "cuando", "donde", "porque", "desde", "hasta", "hay", "fue", "ser", "son", "sus", "mis", "tus", "nos", "les", "aqui", "ahora", "solo", "algo", "nada",
  ]);

  const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const BAR_PALETTE = [
    "var(--accent)", "#3b82f6", "#10b981", "#f59e0b", "#8b5cf6", "#ec4899", "#06b6d4", "#84cc16",
  ];

  const statsState = {
    section: "overview", // overview | timeline | authors | collections | themes | hashtags | content
    collectionId: "",
    authorId: "",
    dateFrom: "",
    dateTo: "",
    theme: "",
    hashtag: "",
    keyword: "",
    timelineGran: "month", // year | month | week | day | hour
    tzMode: "utc", // utc | local
    authorChartLimit: 10,
    authorSort: "count-desc",
    authorFilter: "",
    tablePage: 1,
    tableSortMap: {}, // tableId -> { colIdx, dir: 'asc'|'desc' }
    drillPage: 1,
    drillSort: "date-desc",
    cachedKey: "",
    cachedRecords: null,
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

  function formatPct(part, total) {
    if (!total) return "0%";
    const pct = (part / total) * 100;
    return pct >= 10 || pct === 0 ? `${pct.toFixed(0)}%` : `${pct.toFixed(1)}%`;
  }

  function extractHashtagsClient(text) {
    const out = [];
    const seen = new Set();
    const re = /(?:^|[\s(["',—-])#([\p{L}\p{N}_]{1,64})/gu;
    let m;
    const src = String(text || "");
    while ((m = re.exec(src)) !== null) {
      const tag = m[1];
      const low = tag.toLowerCase();
      if (!seen.has(low)) {
        seen.add(low);
        out.push(tag);
      }
    }
    return out;
  }

  function tokenizeKeywords(text) {
    const cleaned = String(text || "")
      .replace(/https?:\/\/\S+/g, " ")
      .replace(/@[\p{L}\p{N}_.]+/gu, " ")
      .replace(/#([\p{L}\p{N}_]+)/gu, " $1 ")
      .toLowerCase();
    const raw = cleaned.match(/[\p{L}\p{N}]{3,}/gu) || [];
    const unique = [];
    const seen = new Set();
    for (const tok of raw) {
      if (STOP_WORDS.has(tok) || /^\d+$/.test(tok)) continue;
      if (!seen.has(tok)) {
        seen.add(tok);
        unique.push(tok);
      }
    }
    return unique;
  }

  function classifyThemes(hashtags, keywords) {
    const tokens = new Set([...hashtags.map((h) => h.toLowerCase()), ...keywords]);
    const matched = [];
    for (const rule of THEME_RULES) {
      const hits = [];
      for (const kw of rule.tokens) {
        if (tokens.has(kw)) hits.push(kw);
      }
      if (hits.length > 0) {
        matched.push({ name: rule.name, hits, score: hits.length });
      }
    }
    matched.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name));
    if (!matched.length) return [{ name: "Unclassified", hits: [], score: 0 }];
    return matched;
  }

  function parseDateInfo(iso, precision) {
    if (!iso) return null;
    if (precision === "date" && /^\d{4}-\d{2}-\d{2}$/.test(iso)) {
      const [y, m, d] = iso.split("-").map(Number);
      const dt = new Date(Date.UTC(y, m - 1, d));
      if (Number.isNaN(dt.getTime())) return null;
      return { dt, dayKey: iso, monthKey: iso.slice(0, 7), yearKey: iso.slice(0, 4), hasTime: false };
    }
    const dt = new Date(iso);
    if (Number.isNaN(dt.getTime())) return null;
    const y = dt.getUTCFullYear();
    const m = String(dt.getUTCMonth() + 1).padStart(2, "0");
    const d = String(dt.getUTCDate()).padStart(2, "0");
    return {
      dt,
      dayKey: `${y}-${m}-${d}`,
      monthKey: `${y}-${m}`,
      yearKey: String(y),
      hasTime: precision === "timestamp" || iso.includes("T"),
    };
  }

  function isoWeekKey(dt) {
    const tmp = new Date(Date.UTC(dt.getUTCFullYear(), dt.getUTCMonth(), dt.getUTCDate()));
    const dayNum = tmp.getUTCDay() || 7;
    tmp.setUTCDate(tmp.getUTCDate() + 4 - dayNum);
    const yearStart = new Date(Date.UTC(tmp.getUTCFullYear(), 0, 1));
    const week = Math.ceil(((tmp - yearStart) / 86400000 + 1) / 7);
    return `${tmp.getUTCFullYear()}-W${String(week).padStart(2, "0")}`;
  }

  function parseResolutionBucket(v) {
    const r = String(v.resolution || "");
    const m = r.match(/^(\d+)[xX×](\d+)$/);
    if (!m) return { w: 0, h: 0, orient: "Unknown", resLabel: "Unknown" };
    const w = Number(m[1]);
    const h = Number(m[2]);
    let orient = "Square (1:1)";
    if (w > h) orient = "Landscape";
    else if (h > w) orient = "Portrait";
    return { w, h, orient, resLabel: `${w}×${h}` };
  }

  function durationBucket(secs) {
    if (typeof secs !== "number" || !isFinite(secs) || secs <= 0) return { key: "Unknown", order: 99 };
    if (secs < 15) return { key: "< 15s", order: 1 };
    if (secs < 30) return { key: "15–30s", order: 2 };
    if (secs < 60) return { key: "30–60s", order: 3 };
    if (secs < 180) return { key: "1–3 min", order: 4 };
    if (secs < 300) return { key: "3–5 min", order: 5 };
    return { key: "5+ min", order: 6 };
  }

  function commentBucket(count) {
    if (count === 0) return { key: "0 comments", order: 1 };
    if (count <= 10) return { key: "1–10", order: 2 };
    if (count <= 50) return { key: "11–50", order: 3 };
    if (count <= 200) return { key: "51–200", order: 4 };
    if (count <= 1000) return { key: "201–1,000", order: 5 };
    return { key: "1,000+", order: 6 };
  }

  function getUniqueRecords(records) {
    const seen = new Set();
    const out = [];
    for (const r of records) {
      if (seen.has(r.video.id)) continue;
      seen.add(r.video.id);
      out.push(r);
    }
    return out;
  }

  function formatDateBucket(dateInfo, gran, tzMode) {
    if (!dateInfo) return null;
    if (!dateInfo.hasTime || tzMode === "utc") {
      if (gran === "year") return dateInfo.yearKey;
      if (gran === "month") return dateInfo.monthKey;
      if (gran === "week") return isoWeekKey(dateInfo.dt);
      if (gran === "day") return dateInfo.dayKey;
      return `${String(dateInfo.dt.getUTCHours()).padStart(2, "0")}:00`;
    }
    const dt = dateInfo.dt;
    const y = dt.getFullYear();
    const m = String(dt.getMonth() + 1).padStart(2, "0");
    const d = String(dt.getDate()).padStart(2, "0");
    if (gran === "year") return String(y);
    if (gran === "month") return `${y}-${m}`;
    if (gran === "day") return `${y}-${m}-${d}`;
    if (gran === "week") {
      return isoWeekKey(new Date(Date.UTC(y, dt.getMonth(), dt.getDate())));
    }
    return `${String(dt.getHours()).padStart(2, "0")}:00`;
  }

  function buildRecords(manifest) {
    const cacheKey = `${manifest.generated_at || ""}:${manifest.total_videos || 0}:${manifest.total_collections || 0}:${(manifest.authors || []).length}`;
    if (statsState.cachedKey === cacheKey && statsState.cachedRecords) {
      return statsState.cachedRecords;
    }

    const authorsById = new Map();
    const authorList = window.ExitTikTokAuthorsUI.listAuthors(manifest);
    for (const a of authorList) authorsById.set(a.id, a);

    const records = [];
    for (const col of manifest.collections || []) {
      for (const v of col.videos || []) {
        const isUnknown = window.ExitTikTokAuthorsUI.isUnknownAuthorId(v.author_id) && !v.uploader;
        const rawAuthorId = v.author_id || (v.uploader ? `handle:${String(v.uploader).toLowerCase()}` : null);
        const authorId = isUnknown ? null : rawAuthorId;
        const authorObj = authorId ? (authorsById.get(authorId) || {
          id: authorId,
          display_name: v.uploader ? `@${v.uploader}` : "Unknown creator",
          username: v.uploader || null,
          verified: false,
        }) : null;
        const textSource = v.description || v.title || "";
        const hashtags = Array.isArray(v.hashtags) && v.hashtags.length
          ? v.hashtags
          : extractHashtagsClient(textSource);
        const keywords = tokenizeKeywords(textSource);
        const themes = classifyThemes(hashtags, keywords);
        const dateInfo = parseDateInfo(v.published_at, v.published_at_precision);
        const resInfo = parseResolutionBucket(v);
        const cmtCount = v.comments ? Number(v.comments.total_text_comments || 0) : 0;
        const replyCount = v.comments ? Number(v.comments.replies || 0) : 0;

        records.push({
          video: v,
          collection: col,
          authorId,
          authorLabel: authorObj ? window.ExitTikTokAuthorsUI.authorDisplayLabel(authorObj) : "Unknown creator",
          authorVerified: Boolean(authorObj && authorObj.verified),
          hashtags,
          hashtagLowerSet: new Set(hashtags.map((h) => h.toLowerCase())),
          keywords,
          themes,
          primaryTheme: themes[0].name,
          dateInfo,
          orient: resInfo.orient,
          resLabel: resInfo.resLabel,
          codec: v.codecs || "Unknown",
          size: Number(v.file_size_bytes || 0),
          origSize: typeof v.original_size_bytes === "number" ? v.original_size_bytes : null,
          duration: typeof v.duration_secs === "number" && isFinite(v.duration_secs) ? v.duration_secs : null,
          comments: cmtCount,
          replies: replyCount,
          hasComments: Boolean(v.comments && (v.comments.path || v.comments.script_path)),
        });
      }
    }

    statsState.cachedKey = cacheKey;
    statsState.cachedRecords = records;
    return records;
  }

  function applyGlobalFilters(records) {
    return records.filter((r) => {
      if (statsState.collectionId && r.collection.id !== statsState.collectionId) return false;
      if (statsState.authorId && r.authorId !== statsState.authorId) return false;
      if (statsState.theme && !r.themes.some((t) => t.name === statsState.theme)) return false;
      if (statsState.hashtag && !r.hashtagLowerSet.has(statsState.hashtag.toLowerCase())) return false;
      if (statsState.keyword && !r.keywords.includes(statsState.keyword.toLowerCase())) return false;
      if (statsState.dateFrom) {
        if (!r.dateInfo || r.dateInfo.dayKey < statsState.dateFrom) return false;
      }
      if (statsState.dateTo) {
        if (!r.dateInfo || r.dateInfo.dayKey > statsState.dateTo) return false;
      }
      return true;
    });
  }

  // Interactive pure-SVG chart helpers (zero external libs!)
  function showTooltip(tipEl, ev, text) {
    tipEl.textContent = text;
    tipEl.classList.remove("hidden");
    const rect = tipEl.parentElement.getBoundingClientRect();
    const x = Math.min(Math.max(8, ev.clientX - rect.left + 12), Math.max(8, rect.width - 210));
    const y = Math.max(6, ev.clientY - rect.top - 34);
    tipEl.style.left = `${x}px`;
    tipEl.style.top = `${y}px`;
  }

  function renderHorizontalBarChart(opts) {
    const figure = el("figure", "stat-chart-card");
    const cap = el("figcaption", "stat-chart-title", opts.title);
    figure.appendChild(cap);
    if (opts.subtitle) figure.appendChild(el("p", "stat-chart-sub", opts.subtitle));

    const rows = (opts.rows || []).slice(0, opts.maxBars || 12);
    if (!rows.length) {
      figure.appendChild(el("p", "stat-chart-empty", "No data for the active filters."));
      return figure;
    }

    const maxVal = Math.max(...rows.map((r) => r.value), 1);
    const tip = el("div", "chart-tooltip hidden");
    tip.setAttribute("role", "presentation");
    const wrap = el("div", "chart-body-wrap");
    wrap.appendChild(tip);

    const list = el("div", "hbar-list");
    rows.forEach((row, idx) => {
      const item = el("div", "hbar-row");
      const labelCell = el("div", "hbar-label");
      if (row.customLabelEl) {
        labelCell.appendChild(row.customLabelEl);
      } else {
        labelCell.textContent = row.label;
      }

      const track = el("button", "hbar-track");
      track.type = "button";
      track.setAttribute("aria-label", `${row.label}: ${row.valueText || row.value}`);
      if (!row.onClick) track.disabled = true;
      const fill = el("span", "hbar-fill");
      fill.style.width = `${Math.max(2, (row.value / maxVal) * 100)}%`;
      fill.style.background = row.color || BAR_PALETTE[idx % BAR_PALETTE.length];
      track.appendChild(fill);

      const valCell = el("div", "hbar-val tabular", row.valueText || String(row.value));
      const tipText = row.tooltip || `${row.label} — ${row.valueText || row.value}`;
      track.addEventListener("mousemove", (ev) => showTooltip(tip, ev, tipText));
      track.addEventListener("mouseleave", () => tip.classList.add("hidden"));
      track.addEventListener("focus", () => {
        tip.textContent = tipText;
        tip.style.left = "12px";
        tip.style.top = "6px";
        tip.classList.remove("hidden");
      });
      track.addEventListener("blur", () => tip.classList.add("hidden"));
      if (row.onClick) track.addEventListener("click", row.onClick);

      item.append(labelCell, track, valCell);
      list.appendChild(item);
    });

    wrap.appendChild(list);
    figure.appendChild(wrap);
    return figure;
  }

  function renderVerticalBarChart(opts) {
    const figure = el("figure", "stat-chart-card");
    figure.appendChild(el("figcaption", "stat-chart-title", opts.title));
    if (opts.subtitle) figure.appendChild(el("p", "stat-chart-sub", opts.subtitle));

    const rows = opts.rows || [];
    if (!rows.length) {
      figure.appendChild(el("p", "stat-chart-empty", "No data for the active filters."));
      return figure;
    }

    const maxVal = Math.max(...rows.map((r) => r.value), 1);
    const tip = el("div", "chart-tooltip hidden");
    const wrap = el("div", "chart-body-wrap chart-scroll-x");
    wrap.appendChild(tip);

    const w = Math.max(760, rows.length * 42 + 56);
    const h = 220;
    const padL = 42;
    const padR = 16;
    const padT = 18;
    const padB = 46;
    const plotW = w - padL - padR;
    const plotH = h - padT - padB;

    const svg = svgEl("svg", {
      viewBox: `0 0 ${w} ${h}`,
      class: "vbar-svg",
      role: "img",
      "aria-label": opts.title,
    });
    if (rows.length > 18) {
      svg.style.minWidth = `${Math.min(w, 1200)}px`;
    }

    // Deduplicated integer Y-axis ticks (fixes duplicate 0/1/1 when maxVal === 1)
    const tickSet = new Set([0, maxVal]);
    if (maxVal >= 2) {
      tickSet.add(Math.round(maxVal / 2));
    }
    const ticks = Array.from(tickSet).sort((a, b) => a - b);
    ticks.forEach((tv) => {
      const frac = maxVal > 0 ? tv / maxVal : 0;
      const y = padT + plotH - frac * plotH;
      svg.appendChild(svgEl("line", {
        x1: padL, y1: y, x2: w - padR, y2: y, class: "chart-gridline",
      }));
      const lbl = svgEl("text", { x: padL - 8, y: y + 4, class: "chart-axis-text", "text-anchor": "end" });
      lbl.textContent = String(tv);
      svg.appendChild(lbl);
    });

    const step = plotW / rows.length;
    const barW = Math.max(8, Math.min(28, step * 0.68));
    const showEvery = rows.length > 24 ? Math.ceil(rows.length / 12) : rows.length > 14 ? 2 : 1;

    rows.forEach((row, idx) => {
      const x = padL + idx * step + (step - barW) / 2;
      const bh = row.value > 0 ? Math.max(3, (row.value / maxVal) * plotH) : 0;
      const y = padT + plotH - bh;
      const tipText = row.tooltip || `${row.label}: ${row.valueText || row.value}`;
      const g = svgEl("g", { class: row.onClick ? "vbar-group is-clickable" : "vbar-group" });
      if (row.onClick) {
        g.setAttribute("tabindex", "0");
        g.setAttribute("role", "button");
        g.setAttribute("aria-label", tipText);
        g.addEventListener("click", row.onClick);
        g.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            row.onClick();
          }
        });
      }
      const rect = svgEl("rect", {
        x, y, width: barW, height: bh, rx: 3, class: "vbar-rect",
      });
      rect.style.fill = row.color || "var(--accent)";
      g.addEventListener("mousemove", (ev) => showTooltip(tip, ev, tipText));
      g.addEventListener("mouseleave", () => tip.classList.add("hidden"));
      g.appendChild(rect);
      svg.appendChild(g);

      if (idx % showEvery === 0 || idx === rows.length - 1) {
        const xl = svgEl("text", {
          x: padL + idx * step + step / 2,
          y: padT + plotH + 18,
          class: "chart-axis-text",
          "text-anchor": "middle",
        });
        xl.textContent = row.shortLabel || row.label;
        svg.appendChild(xl);
      }
    });

    wrap.appendChild(svg);
    figure.appendChild(wrap);
    return figure;
  }

  function renderHeatmapMatrix(opts) {
    const figure = el("figure", "stat-chart-card");
    figure.appendChild(el("figcaption", "stat-chart-title", opts.title));
    if (opts.subtitle) figure.appendChild(el("p", "stat-chart-sub", opts.subtitle));

    if (!opts.rows.length || !opts.cols.length) {
      figure.appendChild(el("p", "stat-chart-empty", "Not enough data for an Author × Collection matrix."));
      return figure;
    }

    const maxCount = Math.max(1, ...opts.rows.flatMap((r) => r.counts));
    const wrap = el("div", "heatmap-scroll");
    const table = document.createElement("table");
    table.className = "heatmap-table";
    const thead = document.createElement("thead");
    const hrow = document.createElement("tr");
    const corner = el("th", "heatmap-corner", "Author \\ Collection");
    corner.setAttribute("scope", "col");
    hrow.appendChild(corner);
    opts.cols.forEach((c) => {
      const th = el("th", "heatmap-col-head", c.name);
      th.setAttribute("scope", "col");
      th.title = c.name;
      hrow.appendChild(th);
    });
    thead.appendChild(hrow);
    const tbody = document.createElement("tbody");

    opts.rows.forEach((r) => {
      const tr = document.createElement("tr");
      const th = el("th", "heatmap-row-head");
      th.setAttribute("scope", "row");
      th.appendChild(
        window.ExitTikTokAuthorsUI.createAuthorLink(r.authorId, r.authorLabel, {
          onOpen: opts.onOpenAuthor,
          verified: r.verified,
        })
      );
      tr.appendChild(th);
      r.counts.forEach((cnt, ci) => {
        const td = document.createElement("td");
        td.className = "heatmap-cell tabular";
        if (cnt > 0) {
          const ratio = cnt / maxCount;
          const alpha = 0.16 + 0.72 * ratio;
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `heatmap-btn${ratio >= 0.45 ? " is-strong" : ""}`;
          btn.style.background = `rgba(229, 106, 79, ${alpha.toFixed(2)})`;
          btn.textContent = String(cnt);
          btn.setAttribute("aria-label", `${r.authorLabel} in ${opts.cols[ci].name}: ${cnt} video${cnt === 1 ? "" : "s"}`);
          btn.title = `${r.authorLabel} · ${opts.cols[ci].name}: ${cnt}`;
          btn.addEventListener("click", () => opts.onCellClick(r.authorId, opts.cols[ci].id));
          td.appendChild(btn);
        } else {
          td.textContent = "·";
          td.classList.add("is-zero");
        }
        tr.appendChild(td);
      });
      tbody.appendChild(tr);
    });

    table.append(thead, tbody);
    wrap.appendChild(table);
    figure.appendChild(wrap);
    return figure;
  }

  function renderDataTable(opts) {
    const wrap = el("div", "table-wrap stat-table-wrap");
    const table = document.createElement("table");
    table.className = "video-table stat-table";
    if (opts.caption) table.appendChild(el("caption", "sr-only", opts.caption));

    const sortKey = opts.sortId || opts.caption || "";
    const curSort = sortKey ? statsState.tableSortMap[sortKey] : null;
    let displayRows = (opts.rows || []).slice();
    if (curSort && opts.columns[curSort.colIdx]) {
      const col = opts.columns[curSort.colIdx];
      const mult = curSort.dir === "asc" ? 1 : -1;
      displayRows.sort((a, b) => {
        const va = col.sortValue ? col.sortValue(a) : (col.render ? col.render(a) : a[col.key]);
        const vb = col.sortValue ? col.sortValue(b) : (col.render ? col.render(b) : b[col.key]);
        if (typeof va === "number" && typeof vb === "number") return (va - vb) * mult;
        const sa = va instanceof Node ? (va.textContent || "") : String(va ?? "");
        const sb = vb instanceof Node ? (vb.textContent || "") : String(vb ?? "");
        const na = Number(sa.replace(/,/g, "").replace(/%$/, ""));
        const nb = Number(sb.replace(/,/g, "").replace(/%$/, ""));
        if (col.align === "right" && Number.isFinite(na) && Number.isFinite(nb) && sa.trim() !== "—" && sb.trim() !== "—") {
          return (na - nb) * mult;
        }
        return sa.localeCompare(sb) * mult;
      });
    }

    const thead = document.createElement("thead");
    const hrow = document.createElement("tr");
    opts.columns.forEach((col, ci) => {
      const th = document.createElement("th");
      if (col.align === "right") th.className = "col-num";
      th.setAttribute("scope", "col");
      if (sortKey && col.sortable !== false && opts.onSortChange) {
        const active = curSort && curSort.colIdx === ci;
        th.setAttribute("aria-sort", active ? (curSort.dir === "asc" ? "ascending" : "descending") : "none");
        const sbtn = document.createElement("button");
        sbtn.type = "button";
        sbtn.className = `sort-th-btn${col.align === "right" ? " is-right" : ""}`;
        const arrow = active ? (curSort.dir === "asc" ? " ▲" : " ▼") : "";
        sbtn.textContent = `${col.label}${arrow}`;
        sbtn.addEventListener("click", () => {
          const nextDir = active && curSort.dir === "desc" ? "asc" : "desc";
          statsState.tableSortMap[sortKey] = { colIdx: ci, dir: nextDir };
          opts.onSortChange();
        });
        th.appendChild(sbtn);
      } else {
        th.textContent = col.label;
      }
      hrow.appendChild(th);
    });
    thead.appendChild(hrow);

    const tbody = document.createElement("tbody");
    const pageSize = opts.pageSize || TABLE_PAGE_SIZE;
    const total = displayRows.length;
    const page = opts.page || 1;
    const start = (page - 1) * pageSize;
    const slice = displayRows.slice(start, start + pageSize);

    if (!slice.length) {
      wrap.appendChild(table);
      table.append(thead, tbody);
      wrap.appendChild(el("p", "empty-state", opts.emptyText || "No matching records."));
      return wrap;
    }

    slice.forEach((row) => {
      const tr = document.createElement("tr");
      opts.columns.forEach((col) => {
        const td = document.createElement("td", col.align === "right" ? "col-num tabular" : "");
        const val = col.render ? col.render(row) : row[col.key];
        if (val instanceof Node) td.appendChild(val);
        else td.textContent = val === undefined || val === null ? "—" : String(val);
        tr.appendChild(td);
      });
      if (opts.onRowClick) tr.addEventListener("click", () => opts.onRowClick(row));
      tbody.appendChild(tr);
    });

    table.append(thead, tbody);
    wrap.appendChild(table);

    if (total > pageSize && opts.onPageChange) {
      const pager = el("div", "stat-pager");
      const maxPage = Math.ceil(total / pageSize);
      const prev = el("button", "btn btn-secondary pager-btn", "Previous");
      prev.type = "button";
      prev.disabled = page <= 1;
      prev.addEventListener("click", () => opts.onPageChange(page - 1));
      const next = el("button", "btn btn-secondary pager-btn", "Next");
      next.type = "button";
      next.disabled = page >= maxPage;
      next.addEventListener("click", () => opts.onPageChange(page + 1));
      pager.append(prev, el("span", "pager-info tabular", `Page ${page} of ${maxPage} (${total} rows)`), next);
      wrap.appendChild(pager);
    }

    return wrap;
  }

  function renderStatsDashboard(container, manifest, opts) {
    const allRecords = buildRecords(manifest);
    const rerender = () => renderStatsDashboard(container, manifest, opts);

    container.innerHTML = "";
    const head = el("div", "section-head");
    const headLeft = el("div");
    headLeft.appendChild(el("h1", "", "Your Statistics"));
    headLeft.appendChild(
      el(
        "p",
        "muted",
        "Explore your archived TikTok Collections completely offline. Click chart bars, matrix cells, hashtags, or creator names to filter or open ReplicatedBio."
      )
    );
    head.appendChild(headLeft);
    container.appendChild(head);

    // Global filters bar
    const filterBar = el("div", "stats-filter-bar");
    const makeSel = (label, options, value, onChange) => {
      const grp = el("label", "stats-filter-field");
      grp.appendChild(el("span", "stats-filter-label", label));
      const sel = document.createElement("select");
      sel.className = "input select stats-select";
      options.forEach(([v, txt]) => {
        const o = document.createElement("option");
        o.value = v;
        o.textContent = txt;
        if (String(value) === String(v)) o.selected = true;
        sel.appendChild(o);
      });
      sel.addEventListener("change", () => { statsState.drillPage = 1; statsState.tablePage = 1; onChange(sel.value); rerender(); });
      grp.appendChild(sel);
      return grp;
    };

    const colOpts = [["", "All collections"], ...(manifest.collections || []).map((c) => [c.id, c.name])];
    const authOpts = [["", "All authors"], ...window.ExitTikTokAuthorsUI.listAuthors(manifest).map((a) => [a.id, window.ExitTikTokAuthorsUI.authorDisplayLabel(a)])];
    const themeOpts = [["", "All themes"], ...THEME_RULES.map((t) => [t.name, t.name]), ["Unclassified", "Unclassified"]];

    filterBar.append(
      makeSel("Collection", colOpts, statsState.collectionId, (v) => { statsState.collectionId = v; }),
      makeSel("Author", authOpts, statsState.authorId, (v) => { statsState.authorId = v; }),
      makeSel("Theme (inferred)", themeOpts, statsState.theme, (v) => { statsState.theme = v; })
    );

    const fromLbl = el("label", "stats-filter-field");
    fromLbl.appendChild(el("span", "stats-filter-label", "Published from"));
    const fromIn = document.createElement("input");
    fromIn.type = "date";
    fromIn.className = "input stats-date-input";
    fromIn.value = statsState.dateFrom;
    fromIn.addEventListener("change", () => { statsState.dateFrom = fromIn.value; statsState.drillPage = 1; rerender(); });
    fromLbl.appendChild(fromIn);

    const toLbl = el("label", "stats-filter-field");
    toLbl.appendChild(el("span", "stats-filter-label", "Published to"));
    const toIn = document.createElement("input");
    toIn.type = "date";
    toIn.className = "input stats-date-input";
    toIn.value = statsState.dateTo;
    toIn.addEventListener("change", () => { statsState.dateTo = toIn.value; statsState.drillPage = 1; rerender(); });
    toLbl.appendChild(toIn);

    const resetBtn = el("button", "btn btn-secondary stats-reset-btn", "Reset filters");
    resetBtn.type = "button";
    resetBtn.addEventListener("click", () => {
      statsState.collectionId = "";
      statsState.authorId = "";
      statsState.dateFrom = "";
      statsState.dateTo = "";
      statsState.theme = "";
      statsState.hashtag = "";
      statsState.keyword = "";
      statsState.drillPage = 1;
      statsState.tablePage = 1;
      rerender();
    });
    filterBar.append(fromLbl, toLbl, resetBtn);
    container.appendChild(filterBar);

    // Active chip indicators
    const activeChips = [];
    if (statsState.hashtag) activeChips.push([`#${statsState.hashtag}`, () => { statsState.hashtag = ""; rerender(); }]);
    if (statsState.keyword) activeChips.push([`Keyword: ${statsState.keyword}`, () => { statsState.keyword = ""; rerender(); }]);
    if (activeChips.length) {
      const chipRow = el("div", "stats-active-chips");
      for (const [label, onClear] of activeChips) {
        const b = el("button", "active-filter-chip", `${label} ×`);
        b.type = "button";
        b.setAttribute("aria-label", `Remove filter ${label}`);
        b.addEventListener("click", onClear);
        chipRow.appendChild(b);
      }
      container.appendChild(chipRow);
    }

    const filtered = applyGlobalFilters(allRecords);

    // Section navigation tabs
    const sections = [
      ["overview", "Overview"],
      ["timeline", "Timeline & Activity"],
      ["authors", "Authors & Accounts"],
      ["collections", "Collections"],
      ["themes", "Themes & Topics"],
      ["hashtags", "Hashtags & Keywords"],
      ["content", "Content & Storage"],
      ["linktree", "Linktree & External Presence"],
    ];
    const secNav = el("div", "stats-section-nav");
    secNav.setAttribute("role", "tablist");
    secNav.setAttribute("aria-label", "Statistics categories");
    sections.forEach(([key, label]) => {
      const b = el("button", `stats-tab-btn${statsState.section === key ? " is-active" : ""}`, label);
      b.type = "button";
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", statsState.section === key ? "true" : "false");
      b.addEventListener("click", () => { statsState.section = key; statsState.tablePage = 1; rerender(); });
      secNav.appendChild(b);
    });
    container.appendChild(secNav);

    const body = el("div", "stats-section-body");
    container.appendChild(body);

    const renderers = {
      overview: renderOverview,
      timeline: renderTimeline,
      authors: renderAuthorsSection,
      collections: renderCollectionsSection,
      themes: renderThemesSection,
      hashtags: renderHashtagsSection,
      content: renderContentSection,
      linktree: (b, _f, _a, m, o, rr) => {
        if (window.ExitTikTokLinktreeStatsUI && window.ExitTikTokLinktreeStatsUI.renderLinktreeSection) {
          window.ExitTikTokLinktreeStatsUI.renderLinktreeSection(b, m, m.linktree_dataset || null, o, rr);
        }
      },
    };
    (renderers[statsState.section] || renderOverview)(body, filtered, allRecords, manifest, opts, rerender);

    // Shared drilldown video list (always matches active global filters)
    renderDrilldown(container, filtered, opts, rerender);
  }

  function renderOverview(body, records, allRecords, manifest, opts, rerender) {
    const uniqueRecords = getUniqueRecords(records);
    const uniqueAll = getUniqueRecords(allRecords);
    const memberships = records.length;
    const uniqueAuthors = new Set(uniqueRecords.filter((r) => r.authorId).map((r) => r.authorId));
    const uniqueCols = new Set(records.map((r) => r.collection.id));
    const totalBytes = uniqueRecords.reduce((s, r) => s + r.size, 0);
    const totalDur = uniqueRecords.reduce((s, r) => s + (r.duration || 0), 0);
    const totalCmts = uniqueRecords.reduce((s, r) => s + r.comments, 0);
    const missingDates = uniqueRecords.filter((r) => !r.dateInfo).length;
    const unknownAuthors = uniqueRecords.filter((r) => !r.authorId).length;

    const kpis = el("div", "stats-kpi-grid");
    const vidLabel = memberships > uniqueRecords.length
      ? `${uniqueRecords.length.toLocaleString()} (${memberships.toLocaleString()} memberships)`
      : `${uniqueRecords.length.toLocaleString()}${uniqueRecords.length !== uniqueAll.length ? ` / ${uniqueAll.length.toLocaleString()}` : ""}`;
    [
      ["Unique videos matched", vidLabel],
      ["Collections", uniqueCols.size.toLocaleString()],
      ["Unique authors", uniqueAuthors.size.toLocaleString()],
      ["Total storage (unique)", opts.formatBytes(totalBytes)],
      ["Total watch time", opts.formatDuration(totalDur)],
      ["Archived comments", totalCmts.toLocaleString()],
    ].forEach(([lbl, val]) => {
      const card = el("div", "stats-kpi-card");
      card.append(el("span", "stats-kpi-val tabular", val), el("span", "stats-kpi-lbl", lbl));
      kpis.appendChild(card);
    });
    body.appendChild(kpis);

    if (missingDates > 0 || unknownAuthors > 0 || memberships > uniqueRecords.length) {
      const note = el("div", "stats-honesty-note");
      const parts = [];
      if (memberships > uniqueRecords.length) {
        parts.push(`${memberships - uniqueRecords.length} duplicate video membership(s) across Collections (deduplicated from storage, comment, and unique-video totals)`);
      }
      if (missingDates > 0) parts.push(`${missingDates} video${missingDates === 1 ? " lacks" : "s lack"} a source publication date`);
      if (unknownAuthors > 0) parts.push(`${unknownAuthors} video${unknownAuthors === 1 ? " lacks" : "s lack"} creator identity metadata`);
      note.textContent = `Data completeness note: ${parts.join("; ")}. Missing values are excluded from charts that require them rather than fabricated.`;
      body.appendChild(note);
    }

    const colAgg = new Map();
    for (const r of records) {
      const e = colAgg.get(r.collection.id) || { col: r.collection, count: 0, bytes: 0, authors: new Set(), comments: 0 };
      e.count += 1;
      e.bytes += r.size;
      if (r.authorId) e.authors.add(r.authorId);
      e.comments += r.comments;
      colAgg.set(r.collection.id, e);
    }
    const rows = Array.from(colAgg.values()).sort((a, b) => b.count - a.count);

    body.appendChild(renderHorizontalBarChart({
      title: "Videos per Collection",
      subtitle: "Click any bar to filter all statistics to that Collection.",
      rows: rows.map((r) => ({
        label: r.col.name,
        value: r.count,
        valueText: `${r.count} (${formatPct(r.count, records.length)})`,
        onClick: () => { statsState.collectionId = r.col.id; statsState.drillPage = 1; rerender(); },
      })),
    }));

    body.appendChild(renderDataTable({
      caption: "Overview breakdown by collection",
      onSortChange: rerender,
      columns: [
        { label: "Collection", render: (r) => r.col.name },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Share", align: "right", sortValue: (r) => r.count, render: (r) => formatPct(r.count, records.length) },
        { label: "Authors", align: "right", sortValue: (r) => r.authors.size, render: (r) => r.authors.size.toLocaleString() },
        { label: "Comments", align: "right", sortValue: (r) => r.comments, render: (r) => r.comments.toLocaleString() },
        { label: "Storage", align: "right", sortValue: (r) => r.bytes, render: (r) => opts.formatBytes(r.bytes) },
      ],
      rows,
      onRowClick: (r) => { statsState.collectionId = r.col.id; statsState.drillPage = 1; rerender(); },
    }));
  }

  function renderTimeline(body, records, _all, _manifest, _opts, rerender) {
    const unique = getUniqueRecords(records);
    const dated = unique.filter((r) => r.dateInfo);
    const dateOnlyCount = dated.filter((r) => !r.dateInfo.hasTime).length;
    const missing = unique.length - dated.length;
    const tzLabel = statsState.tzMode === "local" ? "Local time" : "UTC";
    const notice = el("div", "stats-honesty-note");
    notice.textContent = `Showing video publication dates (when creators posted on TikTok), not save/bookmark dates — TikTok does not expose bookmark timestamps. ${dateOnlyCount > 0 ? `${dateOnlyCount} video(s) have date-only precision (excluded from hour-of-day). ` : ""}${missing > 0 ? `${missing} video${missing === 1 ? " has" : "s have"} an unknown publication date and are excluded below.` : "All matched videos include a publication date."}`;
    body.appendChild(notice);

    const granBar = el("div", "stats-inline-controls");
    [["year", "Year"], ["month", "Month"], ["week", "Week"], ["day", "Day"], ["hour", `Hour (${tzLabel})`]].forEach(([k, lbl]) => {
      const b = el("button", `pill-toggle${statsState.timelineGran === k ? " is-active" : ""}`, lbl);
      b.type = "button";
      b.addEventListener("click", () => { statsState.timelineGran = k; statsState.tablePage = 1; rerender(); });
      granBar.appendChild(b);
    });
    const tzWrap = el("span", "tz-toggle-group");
    [["utc", "UTC"], ["local", "Local"]].forEach(([mode, lbl]) => {
      const tb = el("button", `pill-toggle${statsState.tzMode === mode ? " is-active" : ""}`, lbl);
      tb.type = "button";
      tb.setAttribute("aria-pressed", statsState.tzMode === mode ? "true" : "false");
      tb.addEventListener("click", () => { statsState.tzMode = mode; rerender(); });
      tzWrap.appendChild(tb);
    });
    granBar.appendChild(tzWrap);
    body.appendChild(granBar);

    const buckets = new Map();
    const withTime = dated.filter((r) => r.dateInfo.hasTime);
    const sourceSet = statsState.timelineGran === "hour" ? withTime : dated;
    for (const r of sourceSet) {
      const key = formatDateBucket(r.dateInfo, statsState.timelineGran, statsState.tzMode);
      const cur = buckets.get(key) || { key, count: 0, comments: 0, bytes: 0 };
      cur.count += 1;
      cur.comments += r.comments;
      cur.bytes += r.size;
      buckets.set(key, cur);
    }

    const rows = Array.from(buckets.values()).sort((a, b) => a.key.localeCompare(b.key));
    const peak = rows.slice().sort((a, b) => b.count - a.count)[0];
    if (peak) {
      body.appendChild(el("p", "stat-insight-line", `Peak ${statsState.timelineGran}: ${peak.key} with ${peak.count} video${peak.count === 1 ? "" : "s"} (${formatPct(peak.count, sourceSet.length)} of ${statsState.timelineGran === "hour" ? "timestamped" : "dated"} videos).`));
    }

    body.appendChild(renderVerticalBarChart({
      title: `Videos by publication ${statsState.timelineGran} (${tzLabel})`,
      subtitle: statsState.timelineGran === "hour" ? `Includes ${withTime.length} video(s) with exact timestamp precision (date-only entries excluded).` : "Click a period bar to filter by that date range.",
      rows: rows.map((r) => ({
        label: r.key,
        shortLabel: r.key.length > 7 ? r.key.slice(2) : r.key,
        value: r.count,
        tooltip: `${r.key}: ${r.count} video(s), ${r.comments.toLocaleString()} comments`,
        onClick: statsState.timelineGran === "year" ? () => { statsState.dateFrom = `${r.key}-01-01`; statsState.dateTo = `${r.key}-12-31`; rerender(); }
          : statsState.timelineGran === "month" ? () => {
              const [yr, mo] = r.key.split("-").map(Number);
              const last = new Date(Date.UTC(yr, mo, 0)).getUTCDate();
              statsState.dateFrom = `${r.key}-01`;
              statsState.dateTo = `${r.key}-${String(last).padStart(2, "0")}`;
              rerender();
            }
          : statsState.timelineGran === "day" ? () => { statsState.dateFrom = r.key; statsState.dateTo = r.key; rerender(); }
          : null,
      })),
    }));

    // Weekday distribution (date-only videos remain in UTC so dates never shift day!)
    const wdCounts = new Array(7).fill(0);
    for (const r of dated) {
      const wd = r.dateInfo.hasTime && statsState.tzMode === "local"
        ? r.dateInfo.dt.getDay()
        : r.dateInfo.dt.getUTCDay();
      wdCounts[(wd + 6) % 7] += 1;
    }
    body.appendChild(renderVerticalBarChart({
      title: `Distribution by weekday (${tzLabel}; date-only kept in UTC)`,
      rows: WEEKDAYS.map((d, i) => ({ label: d, value: wdCounts[i], tooltip: `${d}: ${wdCounts[i]} video(s)` })),
    }));

    body.appendChild(renderDataTable({
      caption: `Publication timeline table grouped by ${statsState.timelineGran}`,
      onSortChange: rerender,
      columns: [
        { label: "Period", render: (r) => r.key },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Share", align: "right", sortValue: (r) => r.count, render: (r) => formatPct(r.count, sourceSet.length) },
        { label: "Comments", align: "right", sortValue: (r) => r.comments, render: (r) => r.comments.toLocaleString() },
      ],
      rows: rows.slice().reverse(),
      page: statsState.tablePage,
      onPageChange: (p) => { statsState.tablePage = p; rerender(); },
    }));
  }

  function renderAuthorsSection(body, records, _all, manifest, opts, rerender) {
    const unique = getUniqueRecords(records);
    const agg = new Map();
    let unknownCount = 0;
    for (const r of unique) {
      if (!r.authorId) {
        unknownCount += 1;
        continue;
      }
      const e = agg.get(r.authorId) || {
        authorId: r.authorId,
        label: r.authorLabel,
        verified: r.authorVerified,
        count: 0,
        cols: new Set(),
        colCounts: new Map(),
        comments: 0,
        bytes: 0,
      };
      e.count += 1;
      e.comments += r.comments;
      e.bytes += r.size;
      agg.set(r.authorId, e);
    }
    // Populate collection counts across all memberships for the heatmap & collections column
    for (const r of records) {
      if (!r.authorId) continue;
      const e = agg.get(r.authorId);
      if (!e) continue;
      e.cols.add(r.collection.id);
      e.colCounts.set(r.collection.id, (e.colCounts.get(r.collection.id) || 0) + 1);
    }

    const q = statsState.authorFilter.trim().toLowerCase();
    let rows = Array.from(agg.values()).filter((a) => !q || a.label.toLowerCase().includes(q));
    const totalAuthors = agg.size;
    const sortedDesc = Array.from(agg.values()).sort((a, b) => b.count - a.count);
    const top5Share = sortedDesc.slice(0, 5).reduce((s, a) => s + a.count, 0);
    const multiColCount = sortedDesc.filter((a) => a.cols.size >= 2).length;

    body.appendChild(el(
      "p",
      "stat-insight-line",
      `${totalAuthors} unique creator${totalAuthors === 1 ? "" : "s"} · Top 5 represent ${formatPct(top5Share, unique.length)} of unique videos · ${multiColCount} appear across 2+ Collections.${unknownCount > 0 ? ` (${unknownCount} video(s) lack author identity and are excluded from creator rankings.)` : ""}`
    ));

    const ctrl = el("div", "stats-inline-controls");
    [10, 25].forEach((n) => {
      const b = el("button", `pill-toggle${statsState.authorChartLimit === n ? " is-active" : ""}`, `Top ${n}`);
      b.type = "button";
      b.addEventListener("click", () => { statsState.authorChartLimit = n; rerender(); });
      ctrl.appendChild(b);
    });
    const search = document.createElement("input");
    search.type = "search";
    search.className = "input";
    search.placeholder = "Filter authors table...";
    search.setAttribute("aria-label", "Filter authors statistics table");
    search.value = statsState.authorFilter;
    search.addEventListener("input", () => { statsState.authorFilter = search.value; statsState.tablePage = 1; rerender(); });

    const sortSel = document.createElement("select");
    sortSel.className = "input select";
    sortSel.setAttribute("aria-label", "Sort authors statistics");
    [
      ["count-desc", "Most videos first"],
      ["count-asc", "Fewest videos first"],
      ["cols-desc", "Most collections"],
      ["comments-desc", "Most comments"],
      ["name-asc", "Name A–Z"],
    ].forEach(([v, lbl]) => {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = lbl;
      if (statsState.authorSort === v) o.selected = true;
      sortSel.appendChild(o);
    });
    sortSel.addEventListener("change", () => { statsState.authorSort = sortSel.value; statsState.tablePage = 1; rerender(); });
    ctrl.append(search, sortSel);
    body.appendChild(ctrl);

    const chartSlice = sortedDesc.slice(0, statsState.authorChartLimit);
    body.appendChild(renderHorizontalBarChart({
      title: `Top ${statsState.authorChartLimit} most archived authors`,
      subtitle: "Click a creator name to open their ReplicatedBio, or click a bar to filter.",
      maxBars: statsState.authorChartLimit,
      rows: chartSlice.map((a) => ({
        label: a.label,
        customLabelEl: window.ExitTikTokAuthorsUI.createAuthorLink(a.authorId, a.label, {
          onOpen: opts.onOpenAuthor,
          verified: a.verified,
        }),
        value: a.count,
        valueText: `${a.count} (${formatPct(a.count, unique.length)})`,
        onClick: () => { statsState.authorId = a.authorId; statsState.drillPage = 1; rerender(); },
      })),
    }));

    // Author x Collection heatmap matrix (top 12 authors across collections)
    const activeCols = (manifest.collections || []).filter((c) => records.some((r) => r.collection.id === c.id)).slice(0, 12);
    body.appendChild(renderHeatmapMatrix({
      title: "Author × Collection overlap matrix",
      subtitle: "Top 12 authors vs. Collections. Click any cell to inspect matching videos.",
      cols: activeCols,
      rows: sortedDesc.slice(0, 12).map((a) => ({
        authorId: a.authorId,
        authorLabel: a.label,
        verified: a.verified,
        counts: activeCols.map((c) => a.colCounts.get(c.id) || 0),
      })),
      onOpenAuthor: opts.onOpenAuthor,
      onCellClick: (authorId, colId) => {
        statsState.authorId = authorId;
        statsState.collectionId = colId;
        statsState.drillPage = 1;
        rerender();
      },
    }));

    rows = rows.slice().sort((a, b) => {
      switch (statsState.authorSort) {
        case "count-asc": return a.count - b.count || a.label.localeCompare(b.label);
        case "cols-desc": return b.cols.size - a.cols.size || b.count - a.count;
        case "comments-desc": return b.comments - a.comments || b.count - a.count;
        case "name-asc": return a.label.localeCompare(b.label);
        default: return b.count - a.count || a.label.localeCompare(b.label);
      }
    });

    body.appendChild(renderDataTable({
      caption: "All authors ranked by archived video count",
      onSortChange: rerender,
      columns: [
        {
          label: "Author",
          sortValue: (r) => r.label,
          render: (r) => window.ExitTikTokAuthorsUI.createAuthorLink(r.authorId, r.label, {
            onOpen: opts.onOpenAuthor,
            verified: r.verified,
          }),
        },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Share", align: "right", sortValue: (r) => r.count, render: (r) => formatPct(r.count, unique.length) },
        { label: "Collections", align: "right", sortValue: (r) => r.cols.size, render: (r) => r.cols.size.toLocaleString() },
        { label: "Comments", align: "right", sortValue: (r) => r.comments, render: (r) => r.comments.toLocaleString() },
        { label: "Storage", align: "right", sortValue: (r) => r.bytes, render: (r) => opts.formatBytes(r.bytes) },
      ],
      rows,
      page: statsState.tablePage,
      onPageChange: (p) => { statsState.tablePage = p; rerender(); },
    }));
  }

  function renderCollectionsSection(body, records, _all, _manifest, opts, rerender) {
    const agg = new Map();
    for (const r of records) {
      const e = agg.get(r.collection.id) || { col: r.collection, count: 0, bytes: 0, dur: 0, authors: new Set(), comments: 0 };
      e.count += 1;
      e.bytes += r.size;
      e.dur += r.duration || 0;
      e.authors.add(r.authorId);
      e.comments += r.comments;
      agg.set(r.collection.id, e);
    }
    const rows = Array.from(agg.values()).sort((a, b) => b.count - a.count);

    body.appendChild(renderHorizontalBarChart({
      title: "Storage consumption by Collection",
      subtitle: "Click a bar to open that Collection directly.",
      rows: rows.slice().sort((a, b) => b.bytes - a.bytes).map((r) => ({
        label: r.col.name,
        value: r.bytes,
        valueText: opts.formatBytes(r.bytes),
        onClick: () => opts.onOpenCollection(r.col),
      })),
    }));

    body.appendChild(renderDataTable({
      caption: "Detailed Collection comparison table",
      columns: [
        { label: "Collection", render: (r) => r.col.name },
        { label: "Videos", align: "right", render: (r) => r.count.toLocaleString() },
        { label: "Unique authors", align: "right", render: (r) => r.authors.size.toLocaleString() },
        { label: "Duration", align: "right", render: (r) => opts.formatDuration(r.dur) },
        { label: "Avg size", align: "right", render: (r) => opts.formatBytes(r.count ? r.bytes / r.count : 0) },
        { label: "Total size", align: "right", render: (r) => opts.formatBytes(r.bytes) },
      ],
      rows,
      onRowClick: (r) => opts.onOpenCollection(r.col),
    }));
  }

  function renderThemesSection(body, records, _all, _manifest, _opts, rerender) {
    const unique = getUniqueRecords(records);
    const note = el(
      "div",
      "stats-honesty-note",
      "Inferred themes: assigned transparently on your device using rule-based English, French, and Spanish keyword/hashtag lists. Matched tokens are shown below; a video may belong to more than one theme."
    );
    body.appendChild(note);

    const agg = new Map();
    for (const r of unique) {
      for (const t of r.themes) {
        const e = agg.get(t.name) || { name: t.name, count: 0, tokenHits: new Map() };
        e.count += 1;
        for (const h of t.hits) e.tokenHits.set(h, (e.tokenHits.get(h) || 0) + 1);
        agg.set(t.name, e);
      }
    }
    const rows = Array.from(agg.values()).sort((a, b) => b.count - a.count);

    body.appendChild(renderHorizontalBarChart({
      title: "Themes & Topics (inferred locally)",
      subtitle: "Click a bar to filter all statistics and drilldown videos to that theme.",
      maxBars: 15,
      rows: rows.map((r) => ({
        label: r.name,
        value: r.count,
        valueText: `${r.count} (${formatPct(r.count, unique.length)})`,
        onClick: () => { statsState.theme = r.name; statsState.drillPage = 1; rerender(); },
      })),
    }));

    body.appendChild(renderDataTable({
      caption: "Inferred themes and matched tokens",
      onSortChange: rerender,
      columns: [
        { label: "Theme (inferred)", render: (r) => r.name },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Share", align: "right", sortValue: (r) => r.count, render: (r) => formatPct(r.count, unique.length) },
        {
          label: "Top matched tokens",
          render: (r) => Array.from(r.tokenHits.entries()).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([k, n]) => `${k} (${n})`).join(", ") || "—",
        },
      ],
      rows,
      onRowClick: (r) => { statsState.theme = r.name; statsState.drillPage = 1; rerender(); },
    }));
  }

  function renderHashtagsSection(body, records, _all, _manifest, _opts, rerender) {
    const unique = getUniqueRecords(records);
    const tagMap = new Map();
    const pairMap = new Map();
    const kwMap = new Map();

    for (const r of unique) {
      const tags = r.hashtags.slice(0, 20);
      for (const h of tags) {
        const k = h.toLowerCase();
        const e = tagMap.get(k) || { key: k, display: `#${h}`, count: 0 };
        e.count += 1;
        tagMap.set(k, e);
      }
      for (let i = 0; i < tags.length; i += 1) {
        for (let j = i + 1; j < tags.length; j += 1) {
          const a = tags[i].toLowerCase();
          const b = tags[j].toLowerCase();
          const pk = a < b ? `${a}|${b}` : `${b}|${a}`;
          pairMap.set(pk, (pairMap.get(pk) || 0) + 1);
        }
      }
      for (const kw of r.keywords) {
        kwMap.set(kw, (kwMap.get(kw) || 0) + 1);
      }
    }

    const tags = Array.from(tagMap.values()).sort((a, b) => b.count - a.count);
    const pairs = Array.from(pairMap.entries()).map(([k, n]) => ({ pair: k.split("|").map((x) => `#${x}`).join(" + "), count: n })).sort((a, b) => b.count - a.count).slice(0, 30);
    const kws = Array.from(kwMap.entries()).map(([k, n]) => ({ word: k, count: n })).sort((a, b) => b.count - a.count);

    const grid = el("div", "stats-two-col");
    grid.append(
      renderHorizontalBarChart({
        title: "Top hashtags",
        subtitle: "Click any bar to filter videos by hashtag.",
        maxBars: 12,
        rows: tags.slice(0, 12).map((t) => ({
          label: t.display,
          value: t.count,
          onClick: () => { statsState.hashtag = t.key; statsState.drillPage = 1; rerender(); },
        })),
      }),
      renderHorizontalBarChart({
        title: "Top caption keywords (stop-words filtered)",
        subtitle: "Click any bar to filter videos by keyword.",
        maxBars: 12,
        rows: kws.slice(0, 12).map((w) => ({
          label: w.word,
          value: w.count,
          onClick: () => { statsState.keyword = w.word; statsState.drillPage = 1; rerender(); },
        })),
      })
    );
    body.appendChild(grid);

    body.appendChild(el("h3", "section-subhead-sm", "Hashtag frequency table"));
    body.appendChild(renderDataTable({
      caption: "Hashtag frequency",
      onSortChange: rerender,
      columns: [
        { label: "Hashtag", render: (r) => r.display },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Share", align: "right", sortValue: (r) => r.count, render: (r) => formatPct(r.count, unique.length) },
      ],
      rows: tags.slice(0, 100),
      pageSize: 15,
      page: statsState.tablePage,
      onPageChange: (p) => { statsState.tablePage = p; rerender(); },
      onRowClick: (r) => { statsState.hashtag = r.key; statsState.drillPage = 1; rerender(); },
    }));

    if (pairs.length) {
      body.appendChild(el("h3", "section-subhead-sm", "Frequently co-occurring hashtags"));
      body.appendChild(renderDataTable({
        caption: "Hashtag co-occurrence pairs",
        columns: [
          { label: "Pair", render: (r) => r.pair },
          { label: "Videos together", align: "right", render: (r) => r.count.toLocaleString() },
        ],
        rows: pairs,
      }));
    }
  }

  function renderContentSection(body, records, _all, _manifest, opts, rerender) {
    const unique = getUniqueRecords(records);
    const durMap = new Map();
    const orientMap = new Map();
    const codecMap = new Map();
    const cmtMap = new Map();
    const authCmtMap = new Map();
    let origTotal = 0;
    let finalWithOrig = 0;
    let savedCount = 0;

    for (const r of unique) {
      const db = durationBucket(r.duration);
      const de = durMap.get(db.key) || { key: db.key, order: db.order, count: 0, bytes: 0 };
      de.count += 1;
      de.bytes += r.size;
      durMap.set(db.key, de);

      const oe = orientMap.get(r.orient) || { key: r.orient, count: 0, bytes: 0 };
      oe.count += 1;
      oe.bytes += r.size;
      orientMap.set(r.orient, oe);

      const ce = codecMap.get(r.codec) || { key: r.codec, count: 0, bytes: 0 };
      ce.count += 1;
      ce.bytes += r.size;
      codecMap.set(r.codec, ce);

      const cb = commentBucket(r.comments);
      const cbe = cmtMap.get(cb.key) || { key: cb.key, order: cb.order, count: 0 };
      cbe.count += 1;
      cmtMap.set(cb.key, cbe);

      if (r.authorId) {
        const ac = authCmtMap.get(r.authorId) || { authorId: r.authorId, label: r.authorLabel, verified: r.authorVerified, comments: 0, replies: 0, videos: 0 };
        ac.comments += r.comments;
        ac.replies += r.replies;
        ac.videos += 1;
        authCmtMap.set(r.authorId, ac);
      }

      if (r.origSize && r.origSize > 0) {
        origTotal += r.origSize;
        finalWithOrig += r.size;
        if (r.origSize > r.size) savedCount += 1;
      }
    }

    if (savedCount > 0 && origTotal > finalWithOrig) {
      const diff = origTotal - finalWithOrig;
      body.appendChild(el("div", "stats-honesty-note", `Video compression savings (source vs. archived MP4 — distinct from ZIP compression): ${opts.formatBytes(diff)} saved (${formatPct(diff, origTotal)}) across ${savedCount} compressed video${savedCount === 1 ? "" : "s"}.`));
    }

    const durRows = Array.from(durMap.values()).sort((a, b) => a.order - b.order);
    const orientRows = Array.from(orientMap.values()).sort((a, b) => b.count - a.count);
    const codecRows = Array.from(codecMap.values()).sort((a, b) => b.bytes - a.bytes);
    const cmtRows = Array.from(cmtMap.values()).sort((a, b) => a.order - b.order);
    const topAuthCmts = Array.from(authCmtMap.values()).filter((a) => a.comments > 0).sort((a, b) => b.comments - a.comments);

    const grid1 = el("div", "stats-two-col");
    grid1.append(
      renderVerticalBarChart({
        title: "Duration distribution",
        rows: durRows.map((r) => ({ label: r.key, value: r.count, tooltip: `${r.key}: ${r.count} video(s)` })),
      }),
      renderVerticalBarChart({
        title: "Comment volume distribution",
        rows: cmtRows.map((r) => ({ label: r.key, value: r.count, tooltip: `${r.key}: ${r.count} video(s)` })),
      })
    );
    body.appendChild(grid1);

    const grid2 = el("div", "stats-two-col");
    grid2.append(
      renderHorizontalBarChart({
        title: "Video orientation",
        rows: orientRows.map((r) => ({ label: r.key, value: r.count, valueText: `${r.count} (${formatPct(r.count, unique.length)})` })),
      }),
      renderHorizontalBarChart({
        title: "Storage by codec",
        rows: codecRows.map((r) => ({ label: r.key, value: r.bytes, valueText: `${opts.formatBytes(r.bytes)} (${r.count})` })),
      })
    );
    body.appendChild(grid2);

    body.appendChild(renderDataTable({
      caption: "Codec and storage breakdown",
      onSortChange: rerender,
      columns: [
        { label: "Codec", render: (r) => r.key },
        { label: "Videos", align: "right", sortValue: (r) => r.count, render: (r) => r.count.toLocaleString() },
        { label: "Storage", align: "right", sortValue: (r) => r.bytes, render: (r) => opts.formatBytes(r.bytes) },
        { label: "Avg size", align: "right", sortValue: (r) => (r.count ? r.bytes / r.count : 0), render: (r) => opts.formatBytes(r.count ? r.bytes / r.count : 0) },
      ],
      rows: codecRows,
    }));

    if (topAuthCmts.length) {
      body.appendChild(el("h3", "section-subhead-sm", "Most commented authors"));
      body.appendChild(renderDataTable({
        caption: "Authors ranked by archived text comments",
        columns: [
          {
            label: "Author",
            render: (r) => window.ExitTikTokAuthorsUI.createAuthorLink(r.authorId, r.label, {
              onOpen: opts.onOpenAuthor,
              verified: r.verified,
            }),
          },
          { label: "Videos", align: "right", render: (r) => r.videos.toLocaleString() },
          { label: "Text comments", align: "right", render: (r) => r.comments.toLocaleString() },
          { label: "Replies", align: "right", render: (r) => r.replies.toLocaleString() },
        ],
        rows: topAuthCmts.slice(0, 25),
      }));
    }
  }

  function renderDrilldown(container, filtered, opts, rerender) {
    const sec = el("section", "stats-drilldown");
    const head = el("div", "section-head stats-drill-head");
    head.appendChild(el("h2", "section-subhead", `Filtered videos (${filtered.length.toLocaleString()})`));

    const sortSel = document.createElement("select");
    sortSel.className = "input select";
    sortSel.setAttribute("aria-label", "Sort filtered videos");
    [
      ["date-desc", "Newest published"],
      ["date-asc", "Oldest published"],
      ["comments-desc", "Most commented"],
      ["size-desc", "Largest file"],
      ["duration-desc", "Longest video"],
    ].forEach(([v, lbl]) => {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = lbl;
      if (statsState.drillSort === v) o.selected = true;
      sortSel.appendChild(o);
    });
    sortSel.addEventListener("change", () => { statsState.drillSort = sortSel.value; statsState.drillPage = 1; rerender(); });
    head.appendChild(sortSel);
    sec.appendChild(head);

    const sorted = filtered.slice().sort((a, b) => {
      switch (statsState.drillSort) {
        case "date-asc": return (a.dateInfo ? a.dateInfo.dayKey : "9999").localeCompare(b.dateInfo ? b.dateInfo.dayKey : "9999");
        case "comments-desc": return b.comments - a.comments;
        case "size-desc": return b.size - a.size;
        case "duration-desc": return (b.duration || 0) - (a.duration || 0);
        default: return (b.dateInfo ? b.dateInfo.dayKey : "").localeCompare(a.dateInfo ? a.dateInfo.dayKey : "");
      }
    });
    const listOnly = sorted.map((r) => r.video);

    sec.appendChild(renderDataTable({
      caption: "Videos matching active statistics filters",
      pageSize: DRILLDOWN_PAGE_SIZE,
      page: statsState.drillPage,
      onPageChange: (p) => { statsState.drillPage = p; rerender(); },
      columns: [
        { label: "Video", render: (r) => r.video.title || r.video.filename },
        {
          label: "Author",
          render: (r) => window.ExitTikTokAuthorsUI.createAuthorLink(r.authorId, r.authorLabel, {
            onOpen: opts.onOpenAuthor,
            verified: r.authorVerified,
          }),
        },
        { label: "Collection", render: (r) => r.collection.name },
        { label: "Published", render: (r) => window.ExitTikTokAuthorsUI.formatDateSafe(r.video.published_at, r.video.published_at_precision) },
        { label: "Theme", render: (r) => r.primaryTheme },
        { label: "Comments", align: "right", render: (r) => r.comments.toLocaleString() },
        {
          label: "Play",
          align: "right",
          render: (r) => {
            const idx = sorted.indexOf(r);
            const b = document.createElement("button");
            b.type = "button";
            b.className = "play-pill-btn";
            b.setAttribute("aria-label", `Play ${r.video.title || r.video.filename}`);
            b.innerHTML = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true" focusable="false"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
            b.addEventListener("click", (ev) => {
              ev.stopPropagation();
              opts.onPlayVideos(listOnly, idx, "Filtered Statistics");
            });
            return b;
          },
        },
      ],
      rows: sorted,
      emptyText: "No videos match the active statistics filters. Click Reset filters to see all archived videos.",
    }));
    container.appendChild(sec);
  }

  window.ExitTikTokStatsUI = {
    renderStatsDashboard,
  };
})();
