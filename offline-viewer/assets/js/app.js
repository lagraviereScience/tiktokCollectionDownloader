(function () {
  "use strict";

  const THEME_KEY = "exit-tiktok-offline-theme";

  const COMMENTS_PAGE_SIZE = 50;
  const MAX_COMMENT_CACHE = 25;
  const AVATAR_PALETTE = [
    "#c94e35", "#2b6cb0", "#2f855a", "#975a16",
    "#6b46c1", "#b83280", "#0987a0", "#4a5568",
  ];

  const state = {
    manifest: null,
    fileMap: new Map(), // normalized relative path -> File | FileSystemFileHandle
    currentCollection: null,
    filteredVideos: [],
    currentIndex: -1,
    activeObjectUrl: null,
    wheelLock: false,
    touchStartY: null,
    commentsOpen: window.innerWidth > 960,
    commentsCache: new Map(), // video_id -> parsed VideoCommentsArchive
    currentCommentArchive: null,
    currentCommentMeta: null,
    renderedRootCount: COMMENTS_PAGE_SIZE,
    commentQuery: "",
    loadSeq: 0,
    archiveLoadSeq: 0,
    sourceMode: "none", // "direct" (archive-index.js) | "manual" (folder handles / files)
    previousFocus: null,
    infoModalPreviousFocus: null,
    replySeq: 0,
    activeView: "welcome",
    authorReturnView: "collections",
    authorLoadSeq: 0,
    currentAuthorId: null,
    playerCollectionLabel: null,
  };

  // Elements
  const $ = (id) => document.getElementById(id);
  const welcomeView = $("welcomeView");
  const collectionsView = $("collectionsView");
  const collectionDetailView = $("collectionDetailView");
  const authorsView = $("authorsView");
  const authorView = $("authorView");
  const statsView = $("statsView");
  const playerOverlay = $("playerOverlay");

  const brandBtn = $("brandBtn");
  const activeArchiveBadge = $("activeArchiveBadge");
  const primaryNav = $("primaryNav");
  const navCollectionsBtn = $("navCollectionsBtn");
  const navAuthorsBtn = $("navAuthorsBtn");
  const navStatsBtn = $("navStatsBtn");
  const archiveMenuBtn = $("archiveMenuBtn");
  const archiveMenu = $("archiveMenu");
  const menuOpenArchiveBtn = $("menuOpenArchiveBtn");
  const menuAboutBtn = $("menuAboutBtn");
  const menuHelpBtn = $("menuHelpBtn");
  const returnToCurrentBtn = $("returnToCurrentBtn");
  const infoModalOverlay = $("infoModalOverlay");
  const infoModalTitle = $("infoModalTitle");
  const infoModalBody = $("infoModalBody");
  const closeInfoModalBtn = $("closeInfoModalBtn");
  const themeToggle = $("themeToggle");
  const themeIconSun = $("themeIconSun");
  const themeIconMoon = $("themeIconMoon");

  const welcomeHeading = $("welcomeHeading");
  const welcomeLead = $("welcomeLead");
  const pickDirApiBtn = $("pickDirApiBtn");
  const dirInputFallback = $("dirInputFallback");
  const dropZone = $("dropZone");
  const dropStatus = $("dropStatus");
  const welcomeError = $("welcomeError");
  const archiveNotice = $("archiveNotice");

  const archiveTitle = $("archiveTitle");
  const archiveSubtitle = $("archiveSubtitle");
  const archiveMeta = $("archiveMeta");
  const collectionsGrid = $("collectionsGrid");

  const backToCollectionsBtn = $("backToCollectionsBtn");
  const collectionTitle = $("collectionTitle");
  const collectionStats = $("collectionStats");
  const searchInput = $("searchInput");
  const sortSelect = $("sortSelect");
  const videoTableCaption = $("videoTableCaption");
  const videoTableBody = $("videoTableBody");
  const emptyTableState = $("emptyTableState");
  const headerEl = document.querySelector("header.topbar");
  const mainEl = document.getElementById("app");

  const closePlayerBtn = $("closePlayerBtn");
  const playerCounter = $("playerCounter");
  const fullscreenBtn = $("fullscreenBtn");
  const fsEnterIcon = $("fsEnterIcon");
  const fsExitIcon = $("fsExitIcon");
  const playerMuteBtn = $("playerMuteBtn");
  const volOnIcon = $("volOnIcon");
  const volOffIcon = $("volOffIcon");
  const playerStage = $("playerStage");
  const playerViewport = $("playerViewport");
  const videoEl = $("videoEl");
  const audioOnlyCard = $("audioOnlyCard");
  const playbackErrorCard = $("playbackErrorCard");
  const playbackErrorTitle = $("playbackErrorTitle");
  const playbackErrorText = $("playbackErrorText");
  const autoplayHint = $("autoplayHint");
  const playerCollection = $("playerCollection");
  const playerTitle = $("playerTitle");
  const playerSub = $("playerSub");
  const prevVideoBtn = $("prevVideoBtn");
  const playPauseBtn = $("playPauseBtn");
  const nextVideoBtn = $("nextVideoBtn");
  const pauseIcon = $("pauseIcon");
  const playIcon = $("playIcon");
  const seekBar = $("seekBar");
  const timeCurrent = $("timeCurrent");
  const timeDuration = $("timeDuration");
  const volumeBar = $("volumeBar");

  const toggleCommentsBtn = $("toggleCommentsBtn");
  const toggleCommentsCount = $("toggleCommentsCount");
  const closeCommentsBtn = $("closeCommentsBtn");
  const commentsPanel = $("commentsPanel");
  const commentsCountLabel = $("commentsCountLabel");
  const commentsStatusBadge = $("commentsStatusBadge");
  const commentSearchInput = $("commentSearchInput");
  const commentsBanner = $("commentsBanner");
  const commentsList = $("commentsList");
  const commentsFooter = $("commentsFooter");
  const loadMoreCommentsBtn = $("loadMoreCommentsBtn");

  // Theme initialization
  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    themeIconSun.classList.toggle("hidden", theme !== "dark");
    themeIconMoon.classList.toggle("hidden", theme === "dark");
    themeToggle.setAttribute(
      "aria-label",
      theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
    );
    try {
      localStorage.setItem(THEME_KEY, theme);
    } catch (_) {}
  }

  let initialTheme = "dark";
  try {
    const saved = localStorage.getItem(THEME_KEY);
    if (saved === "light" || saved === "dark") {
      initialTheme = saved;
    } else if (window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches) {
      initialTheme = "light";
    }
  } catch (_) {}
  applyTheme(initialTheme);

  themeToggle.addEventListener("click", () => {
    const cur = document.documentElement.getAttribute("data-theme");
    applyTheme(cur === "dark" ? "light" : "dark");
  });

  // Formatting helpers
  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return "—";
    const units = ["B", "KB", "MB", "GB"];
    let val = bytes;
    let idx = 0;
    while (val >= 1000 && idx < units.length - 1) {
      val /= 1000;
      idx += 1;
    }
    return `${val.toFixed(idx === 0 ? 0 : val >= 10 ? 1 : 2)} ${units[idx]}`;
  }

  function formatDuration(secs) {
    if (!secs || !isFinite(secs) || secs <= 0) return "—";
    const total = Math.round(secs);
    const m = Math.floor(total / 60);
    const s = total % 60;
    const h = Math.floor(m / 60);
    if (h > 0) {
      return `${h}:${String(m % 60).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
    }
    return `${m}:${String(s).padStart(2, "0")}`;
  }

  function showError(msg) {
    welcomeError.textContent = msg;
    welcomeError.classList.remove("hidden");
  }

  function clearError() {
    welcomeError.textContent = "";
    welcomeError.classList.add("hidden");
  }

  function normalizePath(p) {
    return String(p || "").replace(/\\/g, "/").replace(/^\/+/, "");
  }

  function setDropStatus(msg) {
    if (!dropStatus) return;
    if (!msg) {
      dropStatus.textContent = "";
      dropStatus.classList.add("hidden");
    } else {
      dropStatus.textContent = msg;
      dropStatus.classList.remove("hidden");
    }
  }

  function setArchiveNotice(msg) {
    if (!archiveNotice) return;
    if (!msg) {
      archiveNotice.textContent = "";
      archiveNotice.classList.add("hidden");
    } else {
      archiveNotice.textContent = msg;
      archiveNotice.classList.remove("hidden");
    }
  }

  function isSafeRelativePath(p) {
    if (typeof p !== "string") return false;
    const cleaned = p.replace(/^\.\//, "");
    if (!cleaned || cleaned.startsWith("/") || cleaned.startsWith("\\") || cleaned.includes("\\") || cleaned.includes("\0") || cleaned.includes(":")) {
      return false;
    }
    return !cleaned.split("/").some((seg) => !seg || seg === "." || seg === "..");
  }

  function toSafeRelativeUrl(p) {
    const cleaned = normalizePath(String(p || "").replace(/^\.\//, ""));
    return "./" + cleaned.split("/").map(encodeURIComponent).join("/");
  }

  function normalizeIndexToManifest(raw) {
    if (!raw || typeof raw !== "object") {
      return { error: "Archive index is missing or not an object." };
    }
    if (raw.schemaVersion !== 1 && raw.schemaVersion !== 2 && raw.schemaVersion !== 3) {
      return { error: `Unsupported archive index schema version: ${String(raw.schemaVersion)}.` };
    }
    if (!Array.isArray(raw.collections)) {
      return { error: "Archive index is missing its collections list." };
    }

    const authors = [];
    if (Array.isArray(raw.authors)) {
      for (const a of raw.authors) {
        if (!a || typeof a !== "object" || !a.id) continue;
        const safeJson = a.profilePath && isSafeRelativePath(a.profilePath)
          ? normalizePath(a.profilePath.replace(/^\.\//, ""))
          : null;
        const safeScript = a.profileScriptPath && isSafeRelativePath(a.profileScriptPath)
          ? normalizePath(a.profileScriptPath.replace(/^\.\//, ""))
          : null;
        authors.push({
          id: String(a.id),
          tiktok_user_id: a.tiktokUserId || null,
          username: a.username || null,
          display_name: a.displayName || null,
          profile_path: safeJson,
          profile_script_path: safeScript,
          profile_url: a.profileUrl || null,
          verified: typeof a.verified === "boolean" ? a.verified : null,
          status: a.status || "partial",
          has_bio: Boolean(a.hasBio),
          link_count: Number(a.linkCount || 0),
          archived_video_count: Number(a.videoCount || 0),
          collection_count: Number(a.collectionCount || 0),
        });
      }
    }

    const seenColIds = new Set();
    const seenVidIds = new Set();
    const collections = [];
    for (const col of raw.collections) {
      if (!col || typeof col !== "object" || !col.id || seenColIds.has(col.id)) {
        return { error: "Archive index contains an invalid or duplicate collection entry." };
      }
      seenColIds.add(col.id);
      if (!Array.isArray(col.videos)) {
        return { error: `Collection '${col.name || col.id}' is missing its video list.` };
      }
      const seenColVidIds = new Set();
      const videos = [];
      for (const v of col.videos) {
        if (!v || typeof v !== "object" || !v.id || seenColVidIds.has(v.id)) {
          return { error: "Archive index contains an invalid or duplicate video entry." };
        }
        seenColVidIds.add(v.id);
        seenVidIds.add(v.id);
        if (!isSafeRelativePath(v.path)) {
          return { error: `Video '${v.id}' has an unsafe or invalid relative path.` };
        }
        let comments = null;
        if (v.comments && typeof v.comments === "object") {
          const c = v.comments;
          const safeJson = c.path && isSafeRelativePath(c.path) ? normalizePath(c.path.replace(/^\.\//, "")) : null;
          const safeScript = c.scriptPath && isSafeRelativePath(c.scriptPath) ? normalizePath(c.scriptPath.replace(/^\.\//, "")) : null;
          comments = {
            path: safeJson,
            script_path: safeScript,
            status: c.status || "complete",
            source: c.source || null,
            archived_at: c.archivedAt || null,
            root_comments: Number(c.rootComments || 0),
            replies: Number(c.replies || 0),
            total_text_comments: Number(c.totalTextComments || 0),
            media_only_skipped: Number(c.mediaOnlySkipped || 0),
            pages_retrieved: Number(c.pagesRetrieved || 0),
            error: c.error || null,
          };
        }
        videos.push({
          id: String(v.id),
          filename: String(v.filename || v.path.split("/").pop() || v.id),
          relative_path: normalizePath(v.path.replace(/^\.\//, "")),
          title: String(v.title || v.filename || v.id),
          description: v.description || null,
          uploader: v.uploader || null,
          author_id: v.authorId || null,
          published_at: v.publishedAt || null,
          published_at_precision: v.publishedAtPrecision || null,
          hashtags: Array.isArray(v.hashtags) ? v.hashtags.map(String) : [],
          position: Number(v.position || videos.length + 1),
          duration_secs: typeof v.duration === "number" ? v.duration : null,
          resolution: v.resolution || (v.width && v.height ? `${v.width}x${v.height}` : null),
          file_size_bytes: Number(v.fileSize || 0),
          original_size_bytes: typeof v.originalSize === "number" ? v.originalSize : null,
          codecs: v.codec || null,
          comments,
        });
      }
      collections.push({
        id: String(col.id),
        name: String(col.name || col.id),
        folder_name: String(col.folderName || col.name || col.id),
        is_favorites: Boolean(col.isFavorites),
        position: Number(col.position || collections.length + 1),
        video_count: videos.length,
        videos,
      });
    }

    return {
      manifest: {
        app: "Exit TikTok",
        schema_version: Number(raw.manifestSchemaVersion || 3),
        index_schema_version: Number(raw.schemaVersion || 1),
        generated_at: raw.generatedAt || null,
        archive_name: raw.archiveName || (raw.profileUsername ? `@${raw.profileUsername}` : "Exit TikTok Archive"),
        profile_username: raw.profileUsername || "",
        encoding_mode: raw.encodingMode || "preserve_source",
        avoid_h265: Boolean(raw.avoidH265),
        comments_included: Boolean(raw.commentsIncluded),
        authors_included: Boolean(raw.authorsIncluded || authors.length > 0),
        linktree_included: Boolean(raw.linktreeIncluded),
        linktree_dataset: null,
        total_collections: collections.length,
        total_videos: seenVidIds.size,
        total_authors: Number(raw.totalAuthors || authors.length),
        authors_complete: Number(raw.authorsComplete || 0),
        authors_failed: Number(raw.authorsFailed || 0),
        linktree_profiles_total: Number(raw.linktreeProfilesTotal || 0),
        linktree_links_total: Number(raw.linktreeLinksTotal || 0),
        failed_videos: Number(raw.failedVideos || 0),
        total_text_comments: Number(raw.totalTextComments || 0),
        total_replies: Number(raw.totalReplies || 0),
        authors,
        collections,
      },
    };
  }

  function updateArchiveUiState() {
    const loaded = Boolean(state.manifest);
    if (brandBtn) brandBtn.disabled = !loaded;
    if (menuAboutBtn) menuAboutBtn.disabled = !loaded;
    if (primaryNav) primaryNav.classList.toggle("hidden", !loaded);
    if (returnToCurrentBtn) returnToCurrentBtn.classList.toggle("hidden", !loaded);
    if (activeArchiveBadge) {
      if (loaded) {
        const label = state.manifest.profile_username
          ? `@${state.manifest.profile_username}`
          : (state.manifest.archive_name || "Archive loaded");
        activeArchiveBadge.textContent = label;
        activeArchiveBadge.classList.remove("hidden");
      } else {
        activeArchiveBadge.textContent = "";
        activeArchiveBadge.classList.add("hidden");
      }
    }
  }

  function resetLoadedArchive() {
    closePlayer();
    state.commentsCache.clear();
    if (window.ExitTikTokAuthorsUI && window.ExitTikTokAuthorsUI.clearCache) {
      window.ExitTikTokAuthorsUI.clearCache();
    }
    state.currentCommentArchive = null;
    state.currentCommentMeta = null;
    state.fileMap = new Map();
    state.manifest = null;
    state.currentCollection = null;
    state.currentAuthorId = null;
    state.sourceMode = "none";
    window.ExitTikTokLinktree = null;
    setArchiveNotice("");
    updateArchiveUiState();
  }

  const VIDEO_EXT_RE = /\.(mp4|m4v|webm|mov|m4a|mp3)$/i;

  // Folder loading via File System Access API (zero-copy handle references only)
  if (typeof window.showDirectoryPicker !== "function") {
    pickDirApiBtn.classList.add("hidden");
  }

  async function scanDirectoryHandle(dirHandle, prefix, map, mySeq) {
    for await (const [name, handle] of dirHandle.entries()) {
      if (mySeq !== state.archiveLoadSeq) return;
      const rel = prefix ? `${prefix}/${name}` : name;
      if (handle.kind === "file") {
        map.set(normalizePath(rel), handle);
      } else if (handle.kind === "directory") {
        await scanDirectoryHandle(handle, rel, map, mySeq);
      }
    }
  }

  // Legacy File and Directory Entries API traversal (Firefox / Safari / Chromium fallback).
  // IMPORTANT: readEntries() must be called repeatedly until it returns an empty array.
  function readAllDirectoryEntries(reader) {
    return new Promise((resolve, reject) => {
      const collected = [];
      function readBatch() {
        reader.readEntries(
          (entries) => {
            if (!entries || entries.length === 0) {
              resolve(collected);
            } else {
              for (const entry of entries) collected.push(entry);
              readBatch();
            }
          },
          (err) => reject(err)
        );
      }
      readBatch();
    });
  }

  async function scanDirectoryEntry(dirEntry, prefix, map, mySeq) {
    if (mySeq !== state.archiveLoadSeq) return;
    const reader = dirEntry.createReader();
    const entries = await readAllDirectoryEntries(reader);
    for (const entry of entries) {
      if (mySeq !== state.archiveLoadSeq) return;
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isFile) {
        map.set(normalizePath(rel), entry);
      } else if (entry.isDirectory) {
        await scanDirectoryEntry(entry, rel, map, mySeq);
      }
    }
  }

  async function getFileFromEntry(entry) {
    if (!entry) return null;
    if (entry instanceof File) return entry;
    if (typeof entry.getFile === "function") return await entry.getFile();
    if (typeof entry.file === "function") {
      return await new Promise((resolve, reject) => entry.file(resolve, reject));
    }
    return null;
  }

  pickDirApiBtn.addEventListener("click", async () => {
    clearError();
    const mySeq = ++state.archiveLoadSeq;
    try {
      const dirHandle = await window.showDirectoryPicker({ mode: "read" });
      setDropStatus("Indexing archive folder (no files copied)...");
      const map = new Map();
      await scanDirectoryHandle(dirHandle, "", map, mySeq);
      if (mySeq !== state.archiveLoadSeq) return;
      setDropStatus("");
      await loadArchiveFromMap(map, mySeq);
    } catch (err) {
      setDropStatus("");
      if (err && err.name === "AbortError") return;
      showError("Could not read that folder. Try dragging the extracted archive folder above or using compatibility mode.");
    }
  });

  dirInputFallback.addEventListener("change", async (e) => {
    clearError();
    const files = Array.from(e.target.files || []);
    if (!files.length) return;
    const mySeq = ++state.archiveLoadSeq;
    const map = new Map();
    for (const file of files) {
      const rel = normalizePath(file.webkitRelativePath || file.name);
      const slash = rel.indexOf("/");
      const trimmed = slash !== -1 ? rel.slice(slash + 1) : rel;
      map.set(trimmed, file);
      map.set(rel, file);
    }
    await loadArchiveFromMap(map, mySeq);
    dirInputFallback.value = "";
  });

  // Zero-copy Drag-and-Drop directory handling (works on welcome screen & when switching archives)
  let dragDepth = 0;
  function isManualLoaderVisible() {
    return welcomeView && !welcomeView.classList.contains("hidden");
  }
  function handleDragEnter(e) {
    if (!isManualLoaderVisible()) return;
    e.preventDefault();
    dragDepth += 1;
    if (dropZone) dropZone.classList.add("is-dragover");
  }
  function handleDragOver(e) {
    if (!isManualLoaderVisible()) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    if (dropZone) dropZone.classList.add("is-dragover");
  }
  function handleDragLeave(e) {
    if (!isManualLoaderVisible()) return;
    e.preventDefault();
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0 && dropZone) dropZone.classList.remove("is-dragover");
  }

  async function handleArchiveDrop(e) {
    if (!isManualLoaderVisible()) return;
    e.preventDefault();
    dragDepth = 0;
    if (dropZone) dropZone.classList.remove("is-dragover");
    clearError();

    const items = Array.from((e.dataTransfer && e.dataTransfer.items) || []);
    if (!items.length) {
      showError("No folder was detected in that drop. Drop the extracted Exit-TikTok-Archive folder.");
      return;
    }

    const mySeq = ++state.archiveLoadSeq;
    setDropStatus("Opening dropped folder (read-only, no files copied)...");
    const map = new Map();

    try {
      // Method 2A: Modern File System Access handle (Chrome / Edge)
      const first = items[0];
      if (typeof first.getAsFileSystemHandle === "function") {
        const handle = await first.getAsFileSystemHandle();
        if (mySeq !== state.archiveLoadSeq) return;
        if (!handle || handle.kind !== "directory") {
          setDropStatus("");
          showError("Please drop the extracted archive folder (not a ZIP file or single video).");
          return;
        }
        await scanDirectoryHandle(handle, "", map, mySeq);
        if (mySeq !== state.archiveLoadSeq) return;
        setDropStatus("");
        await loadArchiveFromMap(map, mySeq, handle.name || "");
        return;
      }

      // Method 2B: File & Directory Entries API (Firefox / Safari / fallback)
      if (typeof first.webkitGetAsEntry === "function") {
        const entry = first.webkitGetAsEntry();
        if (!entry || !entry.isDirectory) {
          setDropStatus("");
          showError("Please drop the extracted archive folder (not a ZIP file or single video).");
          return;
        }
        await scanDirectoryEntry(entry, "", map, mySeq);
        if (mySeq !== state.archiveLoadSeq) return;
        setDropStatus("");
        await loadArchiveFromMap(map, mySeq, entry.name || "");
        return;
      }

      setDropStatus("");
      showError("Your browser does not support folder drag-and-drop. Use the folder selection button below.");
    } catch (_) {
      if (mySeq !== state.archiveLoadSeq) return;
      setDropStatus("");
      showError("Could not read the dropped folder. Please check permissions or use the folder selection button below.");
    }
  }

  document.addEventListener("dragenter", handleDragEnter);
  document.addEventListener("dragover", handleDragOver);
  document.addEventListener("dragleave", handleDragLeave);
  document.addEventListener("drop", handleArchiveDrop);

  function buildFallbackManifestFromCollectionsFolder(map, rootFolderName) {
    const byCol = new Map();
    for (const key of map.keys()) {
      const parts = key.split("/");
      if (parts.length < 2) continue;
      const filename = parts[parts.length - 1];
      if (!VIDEO_EXT_RE.test(filename)) continue;
      const colName = parts.length >= 2 ? parts[0] : "Collection";
      if (!byCol.has(colName)) byCol.set(colName, []);
      byCol.get(colName).push({ key, filename });
    }
    if (byCol.size === 0) return null;

    const collections = [];
    let totalVideos = 0;
    let cPos = 0;
    for (const [name, items] of byCol.entries()) {
      cPos += 1;
      items.sort((a, b) => a.filename.localeCompare(b.filename));
      const videos = items.map((it, idx) => ({
        id: `${cPos}-${idx + 1}`,
        filename: it.filename,
        relative_path: it.key,
        title: it.filename.replace(VIDEO_EXT_RE, ""),
        uploader: null,
        position: idx + 1,
        duration_secs: null,
        resolution: null,
        file_size_bytes: 0,
        codecs: null,
        comments: null,
      }));
      totalVideos += videos.length;
      collections.push({
        id: String(cPos),
        name,
        folder_name: name,
        is_favorites: name.toLowerCase() === "favorites",
        position: cPos,
        video_count: videos.length,
        videos,
      });
    }

    return {
      app: "Exit TikTok",
      schema_version: 0,
      profile_username: rootFolderName || "",
      encoding_mode: "unknown",
      comments_included: false,
      total_collections: collections.length,
      total_videos: totalVideos,
      total_text_comments: 0,
      collections,
    };
  }

  async function loadArchiveFromMap(map, mySeq, droppedFolderName) {
    // Prefer archive-index.js when opening a newer archive manually; fall back to manifest.json.
    let indexKey = null;
    let manifestKey = null;
    for (const key of map.keys()) {
      if (key === "archive-index.js" || key.endsWith("/archive-index.js")) {
        if (!indexKey || key.length < indexKey.length) indexKey = key;
      }
      if (key === "manifest.json" || key.endsWith("/manifest.json")) {
        if (!manifestKey || key.length < manifestKey.length) manifestKey = key;
      }
    }

    if (!manifestKey && !indexKey) {
      // Optional convenience: support dropping the `collections/` directory directly
      const fallback = buildFallbackManifestFromCollectionsFolder(map, droppedFolderName);
      if (fallback) {
        resetLoadedArchive();
        state.sourceMode = "manual";
        state.manifest = fallback;
        state.fileMap = map;
        setArchiveNotice(
          "Loaded directly from a collections folder without archive-index.js or manifest.json. Metadata, codecs, and archived comments are unavailable — open the full Exit-TikTok-Archive folder for full details."
        );
        updateArchiveUiState();
        renderCollections();
        showView("collections");
        return;
      }
      showError(
        "This doesn't look like an Exit TikTok archive. Please select or drop the extracted archive folder containing archive-index.js or manifest.json and collections/."
      );
      return;
    }

    let manifest = null;
    let basePrefix = "";
    if (manifestKey) {
      const slash = manifestKey.lastIndexOf("/");
      basePrefix = slash !== -1 ? manifestKey.slice(0, slash + 1) : "";
      try {
        const file = await getFileFromEntry(map.get(manifestKey));
        if (mySeq !== state.archiveLoadSeq) return;
        const text = await file.text();
        manifest = JSON.parse(text);
        if (!manifest || !Array.isArray(manifest.collections)) {
          throw new Error("invalid manifest");
        }
        for (const a of manifest.authors || []) {
          if (a && a.profile_path && !isSafeRelativePath(a.profile_path)) {
            showError(`Unsafe author profile path in manifest.json: ${a.id || "unknown"}`);
            return;
          }
          if (a && a.profile_script_path && !isSafeRelativePath(a.profile_script_path)) {
            showError(`Unsafe author script path in manifest.json: ${a.id || "unknown"}`);
            return;
          }
        }
        for (const col of manifest.collections) {
          for (const v of col.videos || []) {
            if (v && v.relative_path && !isSafeRelativePath(v.relative_path)) {
              showError(`Unsafe relative video path in manifest.json: ${v.id || "unknown"}`);
              return;
            }
            if (v && v.comments && v.comments.path && !isSafeRelativePath(v.comments.path)) {
              showError(`Unsafe comment path in manifest.json: ${v.id || "unknown"}`);
              return;
            }
            if (v && v.comments && v.comments.script_path && !isSafeRelativePath(v.comments.script_path)) {
              showError(`Unsafe comment script path in manifest.json: ${v.id || "unknown"}`);
              return;
            }
          }
        }
      } catch (_) {
        showError("manifest.json could not be parsed. Make sure the archive was extracted completely.");
        return;
      }
    } else if (indexKey) {
      const slash = indexKey.lastIndexOf("/");
      basePrefix = slash !== -1 ? indexKey.slice(0, slash + 1) : "";
      try {
        const file = await getFileFromEntry(map.get(indexKey));
        if (mySeq !== state.archiveLoadSeq) return;
        const text = await file.text();
        const trimmed = text.trim();
        const prefix = "window.ExitTikTokArchive = ";
        if (!trimmed.startsWith(prefix) || !trimmed.endsWith(";")) {
          throw new Error("bad format");
        }
        const parsed = JSON.parse(trimmed.slice(prefix.length, -1));
        const normalized = normalizeIndexToManifest(parsed);
        if (normalized.error) {
          showError(normalized.error);
          return;
        }
        manifest = normalized.manifest;
      } catch (_) {
        showError("archive-index.js could not be parsed. Make sure the archive was extracted completely.");
        return;
      }
    }

    if (!manifest || !Array.isArray(manifest.collections)) {
      showError("The archive index has an unexpected format.");
      return;
    }

    const normalizedMap = new Map();
    for (const [k, v] of map.entries()) {
      if (basePrefix && k.startsWith(basePrefix)) {
        normalizedMap.set(k.slice(basePrefix.length), v);
      } else {
        normalizedMap.set(k, v);
      }
    }

    if (!manifest.linktree_dataset && normalizedMap.has("research/linktree_dataset.json")) {
      try {
        const ltFile = await getFileFromEntry(normalizedMap.get("research/linktree_dataset.json"));
        if (mySeq !== state.archiveLoadSeq) return;
        manifest.linktree_dataset = JSON.parse(await ltFile.text());
      } catch (_) {}
    }

    resetLoadedArchive();
    state.sourceMode = "manual";
    state.manifest = manifest;
    state.fileMap = normalizedMap;
    updateArchiveUiState();
    renderCollections();
    showView("collections");
  }

  // Primary automatic startup: consume classic <script src="./archive-index.js"> directly.
  // Never calls fetch(), showDirectoryPicker(), or webkitdirectory on boot.
  function bootstrapFromArchiveIndex() {
    if (typeof window.ExitTikTokArchive === "undefined") {
      // Older archive without archive-index.js (or file missing): offer optional manual open.
      if (welcomeHeading) welcomeHeading.textContent = "Open an offline archive";
      if (welcomeLead) {
        welcomeLead.textContent =
          "This folder does not include archive-index.js (typical for archives created before automatic loading). Open the extracted archive folder below to browse and watch your videos without copying any files.";
      }
      showView("welcome");
      return;
    }

    const result = normalizeIndexToManifest(window.ExitTikTokArchive);
    if (result.error) {
      if (welcomeHeading) welcomeHeading.textContent = "Archive index could not be loaded";
      showError(result.error);
      showView("welcome");
      return;
    }

    if (!result.manifest.collections.length) {
      if (welcomeHeading) welcomeHeading.textContent = "This archive is empty";
      showError("archive-index.js loaded successfully, but no Collections were listed in this archive.");
      showView("welcome");
      return;
    }

    const initialLinktreeDataset = window.ExitTikTokLinktree || null;
    resetLoadedArchive();
    state.sourceMode = "direct";
    state.manifest = result.manifest;
    state.manifest.linktree_dataset = initialLinktreeDataset;
    updateArchiveUiState();
    renderCollections();
    showView("collections");
  }

  function setNavCurrent(view) {
    const map = [
      [navCollectionsBtn, view === "collections" || view === "detail"],
      [navAuthorsBtn, view === "authors" || view === "author"],
      [navStatsBtn, view === "stats"],
    ];
    for (const [btn, active] of map) {
      if (!btn) continue;
      btn.classList.toggle("is-active", active);
      if (active) btn.setAttribute("aria-current", "page");
      else btn.removeAttribute("aria-current");
    }
  }

  function showView(view) {
    state.activeView = view;
    welcomeView.classList.toggle("hidden", view !== "welcome");
    collectionsView.classList.toggle("hidden", view !== "collections");
    collectionDetailView.classList.toggle("hidden", view !== "detail");
    if (authorsView) authorsView.classList.toggle("hidden", view !== "authors");
    if (authorView) authorView.classList.toggle("hidden", view !== "author");
    if (statsView) statsView.classList.toggle("hidden", view !== "stats");
    setNavCurrent(view);
    if (brandBtn) brandBtn.disabled = !state.manifest;
    if (view === "welcome") {
      document.title = "Exit TikTok — Offline Archive";
    } else if (view === "collections") {
      const label = state.manifest && state.manifest.profile_username ? `@${state.manifest.profile_username}` : "Collections";
      document.title = `${label} — Exit TikTok Offline Archive`;
    } else if (view === "detail" && state.currentCollection) {
      document.title = `${state.currentCollection.name} — Exit TikTok Offline Archive`;
    } else if (view === "authors") {
      document.title = "Authors — Exit TikTok Offline Archive";
    } else if (view === "stats") {
      document.title = "Your Statistics — Exit TikTok Offline Archive";
    }
    if (mainEl) {
      mainEl.focus({ preventScroll: false });
    }
  }

  function resolveAuthorIdForVideo(v) {
    if (!v) return null;
    if (v.author_id && !(window.ExitTikTokAuthorsUI && window.ExitTikTokAuthorsUI.isUnknownAuthorId(v.author_id))) {
      return v.author_id;
    }
    if (v.uploader && /^[A-Za-z0-9._]{1,64}$/.test(String(v.uploader).trim().replace(/^@/, ""))) {
      return `handle:${String(v.uploader).trim().replace(/^@/, "").toLowerCase()}`;
    }
    return null;
  }

  function resolveAuthorLabelForVideo(v) {
    if (!v) return "Unknown creator";
    const aid = resolveAuthorIdForVideo(v);
    const summary = window.ExitTikTokAuthorsUI && window.ExitTikTokAuthorsUI.getAuthorSummary(state.manifest, aid);
    if (summary) return window.ExitTikTokAuthorsUI.authorDisplayLabel(summary);
    return v.uploader ? `@${v.uploader}` : "Unknown creator";
  }

  function openAuthorsDirectory() {
    if (!state.manifest || !window.ExitTikTokAuthorsUI) return;
    closePlayer();
    window.ExitTikTokAuthorsUI.renderAuthorsDirectory(authorsView, state.manifest, {
      onOpenAuthor: (authorId) => openAuthorProfile(authorId),
    });
    showView("authors");
  }

  function openStatsDashboard() {
    if (!state.manifest || !window.ExitTikTokStatsUI) return;
    closePlayer();
    window.ExitTikTokStatsUI.renderStatsDashboard(statsView, state.manifest, {
      formatBytes,
      formatDuration,
      onOpenAuthor: (authorId) => openAuthorProfile(authorId),
      onOpenCollection: (col) => openCollection(col),
      onPlayVideos: (videoList, index, label) => {
        state.filteredVideos = videoList;
        state.playerCollectionLabel = label || "Statistics";
        openPlayer(index);
      },
    });
    showView("stats");
  }

  function openAuthorProfile(authorId) {
    if (!state.manifest || !window.ExitTikTokAuthorsUI || !authorId) return;
    // Close player cleanly if opened from inside the video player overlay
    if (!playerOverlay.classList.contains("hidden")) {
      closePlayer();
    }
    if (state.activeView !== "author") {
      state.authorReturnView = state.activeView;
    }
    state.currentAuthorId = authorId;
    const seq = ++state.authorLoadSeq;
    const backLabels = {
      collections: "Collections",
      detail: state.currentCollection ? state.currentCollection.name : "Collection",
      authors: "Authors",
      stats: "Your Statistics",
    };
    const summary = window.ExitTikTokAuthorsUI.getAuthorSummary(state.manifest, authorId);
    const label = summary ? window.ExitTikTokAuthorsUI.authorDisplayLabel(summary) : authorId;
    document.title = `${label} — ReplicatedBio — Exit TikTok`;
    showView("author");
    window.ExitTikTokAuthorsUI.renderReplicatedBio(authorView, state.manifest, authorId, {
      sourceMode: state.sourceMode,
      fileMap: state.fileMap,
      helpers: { isSafeRelativePath, toSafeRelativeUrl, normalizePath, getFileFromEntry },
      isStale: () => seq !== state.authorLoadSeq,
      formatDuration,
      backLabel: backLabels[state.authorReturnView] || "Back",
      onBack: () => {
        if (state.authorReturnView === "authors") openAuthorsDirectory();
        else if (state.authorReturnView === "stats") openStatsDashboard();
        else if (state.authorReturnView === "detail" && state.currentCollection) showView("detail");
        else showView("collections");
      },
      onOpenCollection: (col) => openCollection(col),
      onPlayVideos: (videoList, index, creatorName) => {
        state.filteredVideos = videoList;
        state.playerCollectionLabel = creatorName;
        openPlayer(index);
      },
    });
  }

  if (navCollectionsBtn) {
    navCollectionsBtn.addEventListener("click", () => {
      if (!state.manifest) return;
      closePlayer();
      showView("collections");
    });
  }
  if (navAuthorsBtn) navAuthorsBtn.addEventListener("click", openAuthorsDirectory);
  if (navStatsBtn) navStatsBtn.addEventListener("click", openStatsDashboard);

  brandBtn.addEventListener("click", () => {
    if (!state.manifest) return;
    closePlayer();
    showView("collections");
  });

  // Top-bar archive menu (disclosure/menu keyboard pattern)
  function isArchiveMenuOpen() {
    return archiveMenu && !archiveMenu.classList.contains("hidden");
  }
  function setArchiveMenuOpen(open, focusFirst = false) {
    if (!archiveMenu || !archiveMenuBtn) return;
    archiveMenu.classList.toggle("hidden", !open);
    archiveMenuBtn.setAttribute("aria-expanded", open ? "true" : "false");
    if (open && focusFirst) {
      const first = archiveMenu.querySelector(".menu-item:not([disabled])");
      if (first) first.focus();
    }
  }
  if (archiveMenuBtn) {
    archiveMenuBtn.addEventListener("click", () => {
      setArchiveMenuOpen(!isArchiveMenuOpen(), false);
    });
    archiveMenuBtn.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" || e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        setArchiveMenuOpen(true, true);
      } else if (e.key === "Escape" && isArchiveMenuOpen()) {
        e.preventDefault();
        setArchiveMenuOpen(false);
      }
    });
  }
  if (archiveMenu) {
    archiveMenu.addEventListener("keydown", (e) => {
      const items = Array.from(archiveMenu.querySelectorAll(".menu-item:not([disabled])"));
      const idx = items.indexOf(document.activeElement);
      if (e.key === "Escape") {
        e.preventDefault();
        setArchiveMenuOpen(false);
        archiveMenuBtn.focus();
      } else if (e.key === "ArrowDown" && items.length) {
        e.preventDefault();
        items[(idx + 1) % items.length].focus();
      } else if (e.key === "ArrowUp" && items.length) {
        e.preventDefault();
        items[(idx <= 0 ? items.length : idx) - 1].focus();
      } else if (e.key === "Tab") {
        setArchiveMenuOpen(false);
      }
    });
  }
  document.addEventListener("click", (e) => {
    if (!isArchiveMenuOpen()) return;
    if (!archiveMenu.contains(e.target) && !archiveMenuBtn.contains(e.target)) {
      setArchiveMenuOpen(false);
    }
  });

  function openInfoModal(title, renderFn) {
    setArchiveMenuOpen(false);
    state.infoModalPreviousFocus = document.activeElement;
    infoModalTitle.textContent = title;
    infoModalBody.innerHTML = "";
    renderFn(infoModalBody);
    infoModalOverlay.classList.remove("hidden");
    if (headerEl) headerEl.inert = true;
    if (mainEl) mainEl.inert = true;
    closeInfoModalBtn.focus();
  }

  function closeInfoModal() {
    if (!infoModalOverlay || infoModalOverlay.classList.contains("hidden")) return;
    infoModalOverlay.classList.add("hidden");
    if (headerEl) headerEl.inert = false;
    if (mainEl) mainEl.inert = false;
    if (state.infoModalPreviousFocus && typeof state.infoModalPreviousFocus.focus === "function") {
      state.infoModalPreviousFocus.focus();
    }
    state.infoModalPreviousFocus = null;
  }

  closeInfoModalBtn.addEventListener("click", closeInfoModal);
  infoModalOverlay.addEventListener("click", (e) => {
    if (e.target === infoModalOverlay) closeInfoModal();
  });

  menuOpenArchiveBtn.addEventListener("click", () => {
    setArchiveMenuOpen(false);
    closePlayer();
    clearError();
    if (welcomeHeading) welcomeHeading.textContent = "Open another archive";
    showView("welcome");
  });

  menuAboutBtn.addEventListener("click", () => {
    const m = state.manifest;
    if (!m) return;
    openInfoModal("About this archive", (body) => {
      const dl = document.createElement("dl");
      dl.className = "info-dl";
      const rows = [
        ["Archive", m.archive_name || (m.profile_username ? `@${m.profile_username}` : "Exit TikTok Archive")],
        ["Profile", m.profile_username ? `@${m.profile_username}` : "—"],
        ["Collections", String(m.total_collections)],
        ["Videos", String(m.total_videos)],
        ["Unique authors", String(m.total_authors || (window.ExitTikTokAuthorsUI ? window.ExitTikTokAuthorsUI.listAuthors(m).length : 0))],
        ["Comments", m.comments_included ? `${Number(m.total_text_comments || 0).toLocaleString()} text comments` : "Not included"],
        ["Encoding mode", String(m.encoding_mode || "preserve_source").replace("_", " ")],
        ["H.264 compatibility", m.avoid_h265 ? "Enabled" : "Default"],
        ["Generated", m.generated_at ? formatCommentDate(m.generated_at) || m.generated_at : "—"],
        ["Loading mode", state.sourceMode === "direct" ? "Automatic (archive-index.js)" : "Manual folder selection"],
      ];
      for (const [k, v] of rows) {
        const dt = document.createElement("dt");
        dt.textContent = k;
        const dd = document.createElement("dd");
        dd.textContent = v;
        dl.append(dt, dd);
      }
      body.appendChild(dl);
    });
  });

  menuHelpBtn.addEventListener("click", () => {
    openInfoModal("Offline viewer help", (body) => {
      const intro = document.createElement("p");
      intro.textContent =
        "Extracted Exit TikTok archives load automatically via archive-index.js when you open index.html. Videos play directly from disk with zero copying and zero internet access.";
      const list = document.createElement("ul");
      list.className = "info-list";
      const tips = [
        "Scroll wheel / swipe up or down: next or previous video.",
        "ArrowDown / ArrowUp (or J / K): next or previous video.",
        "Space: play or pause.",
        "C: show or hide archived comments.",
        "F: toggle fullscreen.",
        "M: mute or unmute.",
        "Escape: close comments drawer (mobile), dialogs, or player.",
      ];
      for (const t of tips) {
        const li = document.createElement("li");
        li.textContent = t;
        list.appendChild(li);
      }
      body.append(intro, list);
    });
  });

  returnToCurrentBtn.addEventListener("click", () => {
    if (!state.manifest) return;
    showView("collections");
  });

  backToCollectionsBtn.addEventListener("click", () => {
    showView("collections");
  });

  function renderCollections() {
    const m = state.manifest;
    archiveTitle.textContent = m.profile_username ? `@${m.profile_username}` : "Collections";
    const cmtTotal = Number(m.total_text_comments || 0);
    const cmtBit = m.comments_included
      ? ` · ${cmtTotal.toLocaleString()} comment${cmtTotal === 1 ? "" : "s"}`
      : "";
    archiveSubtitle.textContent = `${m.total_collections} collection${m.total_collections === 1 ? "" : "s"} · ${m.total_videos} video${m.total_videos === 1 ? "" : "s"}${cmtBit} archived offline`;
    archiveMeta.textContent = `Mode: ${String(m.encoding_mode || "as_is").replace("_", " ")}`;

    collectionsGrid.innerHTML = "";
    for (const col of m.collections) {
      const totalBytes = (col.videos || []).reduce((acc, v) => acc + (v.file_size_bytes || 0), 0);
      const card = document.createElement("button");
      card.type = "button";
      card.className = "collection-card";

      const top = document.createElement("div");
      if (col.is_favorites) {
        const badge = document.createElement("span");
        badge.className = "collection-card-badge";
        badge.textContent = "Favorites";
        top.appendChild(badge);
      }
      const title = document.createElement("span");
      title.className = "collection-card-title";
      title.textContent = col.name;
      top.appendChild(title);

      const meta = document.createElement("div");
      meta.className = "collection-card-meta";
      const countSpan = document.createElement("span");
      countSpan.textContent = `${col.videos.length} video${col.videos.length === 1 ? "" : "s"}`;
      const sizeSpan = document.createElement("span");
      sizeSpan.textContent = formatBytes(totalBytes);
      meta.append(countSpan, sizeSpan);

      card.append(top, meta);
      card.addEventListener("click", () => openCollection(col));
      collectionsGrid.appendChild(card);
    }
  }

  function openCollection(col) {
    state.currentCollection = col;
    state.playerCollectionLabel = col.name;
    searchInput.value = "";
    sortSelect.value = "position-asc";
    collectionTitle.textContent = col.name;
    if (videoTableCaption) {
      videoTableCaption.textContent = `Videos in ${col.name}`;
    }
    const totalBytes = (col.videos || []).reduce((acc, v) => acc + (v.file_size_bytes || 0), 0);
    collectionStats.textContent = `${col.videos.length} video${col.videos.length === 1 ? "" : "s"} · ${formatBytes(totalBytes)}`;
    renderVideoTable();
    showView("detail");
  }

  function renderVideoTable() {
    const col = state.currentCollection;
    if (!col) return;
    const q = searchInput.value.trim().toLowerCase();
    let list = (col.videos || []).filter((v) => {
      if (!q) return true;
      return (
        (v.title || "").toLowerCase().includes(q) ||
        (v.filename || "").toLowerCase().includes(q) ||
        (v.uploader || "").toLowerCase().includes(q)
      );
    });

    const sort = sortSelect.value;
    list = list.slice().sort((a, b) => {
      switch (sort) {
        case "position-desc": return (b.position || 0) - (a.position || 0);
        case "title-asc": return (a.title || "").localeCompare(b.title || "");
        case "duration-desc": return (b.duration_secs || 0) - (a.duration_secs || 0);
        case "size-desc": return (b.file_size_bytes || 0) - (a.file_size_bytes || 0);
        case "size-asc": return (a.file_size_bytes || 0) - (b.file_size_bytes || 0);
        default: return (a.position || 0) - (b.position || 0);
      }
    });

    state.filteredVideos = list;
    videoTableBody.innerHTML = "";
    emptyTableState.classList.toggle("hidden", list.length > 0);

    const frag = document.createDocumentFragment();
    list.forEach((v, idx) => {
      const tr = document.createElement("tr");

      const tdPos = document.createElement("td");
      tdPos.className = "col-pos";
      tdPos.textContent = String(v.position || idx + 1);

      const tdTitle = document.createElement("td");
      const titleDiv = document.createElement("div");
      titleDiv.className = "video-title-cell";
      titleDiv.textContent = v.title || v.filename;
      const subDiv = document.createElement("div");
      subDiv.className = "video-sub-cell";
      if (v.uploader || v.author_id) {
        const aid = resolveAuthorIdForVideo(v);
        const label = resolveAuthorLabelForVideo(v);
        const summary = window.ExitTikTokAuthorsUI && window.ExitTikTokAuthorsUI.getAuthorSummary(state.manifest, aid);
        subDiv.appendChild(
          window.ExitTikTokAuthorsUI.createAuthorLink(aid, label, {
            onOpen: openAuthorProfile,
            verified: Boolean(summary && summary.verified),
          })
        );
      } else {
        subDiv.textContent = v.filename;
      }
      tdTitle.append(titleDiv, subDiv);

      const tdCmt = document.createElement("td");
      tdCmt.className = "col-num col-cmt cmt-count-chip";
      if (v.comments && typeof v.comments.total_text_comments === "number" && v.comments.path) {
        tdCmt.textContent = v.comments.total_text_comments.toLocaleString();
        if (v.comments.status === "partial") {
          const sr = document.createElement("span");
          sr.className = "sr-only";
          sr.textContent = " (partial comment archive)";
          tdCmt.appendChild(sr);
        }
      } else if (v.comments && (v.comments.status === "disabled" || v.comments.status === "unavailable")) {
        tdCmt.textContent = "—";
        const sr = document.createElement("span");
        sr.className = "sr-only";
        sr.textContent = `Comments ${v.comments.status}`;
        tdCmt.appendChild(sr);
      } else {
        tdCmt.textContent = "—";
      }

      const tdDur = document.createElement("td");
      tdDur.className = "col-num";
      tdDur.textContent = formatDuration(v.duration_secs);

      const tdRes = document.createElement("td");
      tdRes.className = "col-res";
      tdRes.textContent = v.resolution || "—";

      const tdSize = document.createElement("td");
      tdSize.className = "col-num";
      tdSize.textContent = formatBytes(v.file_size_bytes);

      const tdAct = document.createElement("td");
      tdAct.className = "col-act";
      const playBtn = document.createElement("button");
      playBtn.type = "button";
      playBtn.className = "play-pill-btn";
      playBtn.setAttribute("aria-label", `Play ${v.title || v.filename}`);
      playBtn.innerHTML = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true" focusable="false"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
      playBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        openPlayer(idx);
      });
      tdAct.appendChild(playBtn);

      tr.append(tdPos, tdTitle, tdCmt, tdDur, tdRes, tdSize, tdAct);
      tr.addEventListener("click", () => openPlayer(idx));
      frag.appendChild(tr);
    });
    videoTableBody.appendChild(frag);
  }

  searchInput.addEventListener("input", renderVideoTable);
  sortSelect.addEventListener("change", renderVideoTable);

  // Video player lifecycle
  function revokeCurrentUrl() {
    if (state.activeObjectUrl) {
      URL.revokeObjectURL(state.activeObjectUrl);
      state.activeObjectUrl = null;
    }
  }

  function isMobileCommentsSheet() {
    return window.innerWidth <= 960;
  }

  function setCommentsPanelOpen(open, manageFocus = false) {
    state.commentsOpen = open;
    commentsPanel.classList.toggle("is-closed", !open);
    toggleCommentsBtn.setAttribute("aria-expanded", open ? "true" : "false");
    if (playerStage) {
      playerStage.inert = Boolean(open && isMobileCommentsSheet());
    }
    if (manageFocus) {
      if (open) {
        closeCommentsBtn.focus();
      } else {
        toggleCommentsBtn.focus();
      }
    }
  }

  function updateCommentsButtonLabel(countText) {
    toggleCommentsCount.textContent = countText;
    toggleCommentsBtn.setAttribute("aria-label", `Comments (${countText})`);
  }

  async function openPlayer(index) {
    if (index < 0 || index >= state.filteredVideos.length) return;
    state.previousFocus = document.activeElement;
    state.currentIndex = index;
    playerOverlay.classList.remove("hidden");
    document.body.style.overflow = "hidden";
    if (headerEl) headerEl.inert = true;
    if (mainEl) mainEl.inert = true;
    setCommentsPanelOpen(window.innerWidth > 960, false);
    closePlayerBtn.focus();
    await loadCurrentVideo();
  }

  function closePlayer() {
    if (playerOverlay.classList.contains("hidden")) return;
    videoEl.pause();
    videoEl.removeAttribute("src");
    videoEl.load();
    revokeCurrentUrl();
    if (playerStage) playerStage.inert = false;
    playerOverlay.classList.add("hidden");
    document.body.style.overflow = "";
    if (headerEl) headerEl.inert = false;
    if (mainEl) mainEl.inert = false;
    state.currentIndex = -1;
    if (state.previousFocus && typeof state.previousFocus.focus === "function") {
      state.previousFocus.focus();
    }
    state.previousFocus = null;
  }

  function isHevcCodec(codecsStr) {
    const s = String(codecsStr || "").toLowerCase();
    return s.startsWith("hevc") || s.startsWith("h265") || s.includes("hvc1") || s.includes("hev1");
  }

  function isAudioOnlyItem(v) {
    const s = String(v.codecs || "").toLowerCase();
    return s.startsWith("none/");
  }

  function hidePlayerCards() {
    audioOnlyCard.classList.add("hidden");
    playbackErrorCard.classList.add("hidden");
    playbackErrorTitle.textContent = "Video could not be played";
    playbackErrorText.textContent = "";
    videoEl.classList.remove("hidden");
  }

  function showPlaybackError(v, reason) {
    autoplayHint.classList.add("hidden");
    audioOnlyCard.classList.add("hidden");
    const hevc = isHevcCodec(v && v.codecs);
    if (hevc) {
      playbackErrorTitle.textContent = "H.265 / HEVC video not supported by this browser";
      playbackErrorText.textContent =
        "This archived video uses H.265/HEVC, and your browser cannot decode it natively without the required OS or system codec (common on Linux Firefox). Re-archive with \"Avoid H.265 (maximum compatibility)\" enabled, or open the file in a browser/player with HEVC support (such as VLC or mpv).";
    } else {
      playbackErrorTitle.textContent = "Video could not be played";
      playbackErrorText.textContent =
        reason || "This browser could not decode the selected file.";
    }
    playbackErrorCard.classList.remove("hidden");
  }

  function updateOrientationMetadata() {
    const w = videoEl.videoWidth || 0;
    const h = videoEl.videoHeight || 0;
    if (w > 0 && h > 0) {
      let orient = "square";
      if (w > h) orient = "landscape";
      else if (h > w) orient = "portrait";
      playerViewport.setAttribute("data-orientation", orient);
      playerViewport.setAttribute("data-dimensions", `${w}x${h}`);
    } else {
      playerViewport.removeAttribute("data-orientation");
      playerViewport.removeAttribute("data-dimensions");
    }
  }

  function renderPlayerSub(v) {
    playerSub.innerHTML = "";
    const parts = [];
    if (v.uploader || v.author_id) {
      const aid = resolveAuthorIdForVideo(v);
      const label = resolveAuthorLabelForVideo(v);
      const summary = window.ExitTikTokAuthorsUI && window.ExitTikTokAuthorsUI.getAuthorSummary(state.manifest, aid);
      playerSub.appendChild(
        window.ExitTikTokAuthorsUI.createAuthorLink(aid, label, {
          className: "author-link-player",
          onOpen: openAuthorProfile,
          verified: Boolean(summary && summary.verified),
        })
      );
    }
    const liveW = videoEl.videoWidth || 0;
    const liveH = videoEl.videoHeight || 0;
    if (liveW > 0 && liveH > 0) parts.push(`${liveW}x${liveH}`);
    else if (v.resolution) parts.push(v.resolution);
    parts.push(formatBytes(v.file_size_bytes));
    if (v.codecs) parts.push(v.codecs);
    if (parts.length) {
      const sep = playerSub.childNodes.length ? " · " : "";
      playerSub.appendChild(document.createTextNode(sep + parts.join(" · ")));
    }
  }

  async function loadCurrentVideo() {
    const v = state.filteredVideos[state.currentIndex];
    if (!v) return;
    const mySeq = ++state.loadSeq;
    revokeCurrentUrl();
    hidePlayerCards();
    autoplayHint.classList.add("hidden");
    playerViewport.removeAttribute("data-orientation");
    playerViewport.removeAttribute("data-dimensions");

    const audioOnly = isAudioOnlyItem(v);
    if (audioOnly) {
      audioOnlyCard.classList.remove("hidden");
      videoEl.classList.add("hidden");
    }

    playerCounter.textContent = `${state.currentIndex + 1} / ${state.filteredVideos.length}`;
    playerCollection.textContent = state.playerCollectionLabel || (state.currentCollection ? state.currentCollection.name : "");
    playerTitle.textContent = v.title || v.filename;
    renderPlayerSub(v);

    prevVideoBtn.disabled = state.currentIndex <= 0;
    nextVideoBtn.disabled = state.currentIndex >= state.filteredVideos.length - 1;

    // Reset comment UI immediately and load comments lazily from local archive
    state.commentQuery = "";
    commentSearchInput.value = "";
    state.renderedRootCount = COMMENTS_PAGE_SIZE;
    loadCommentsForVideo(v, mySeq);

    const rel = normalizePath(v.relative_path || "");
    if (state.sourceMode === "direct") {
      // Direct native browser playback from relative path (no fetch, no ArrayBuffer, no Blob copy)
      if (!isSafeRelativePath(rel)) {
        showPlaybackError(v, "Video path is invalid or unsafe.");
        return;
      }
      videoEl.src = toSafeRelativeUrl(rel);
    } else {
      const entry = state.fileMap.get(rel);
      if (!entry) {
        showPlaybackError(v, "Video file was not found in the selected archive folder.");
        return;
      }
      const file = await getFileFromEntry(entry);
      if (!file || mySeq !== state.loadSeq) return;
      const url = URL.createObjectURL(file);
      state.activeObjectUrl = url;
      videoEl.src = url;
    }
    videoEl.volume = Number(volumeBar.value);
    updateVolumeValueText();
    const reduceMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reduceMotion) {
      autoplayHint.textContent = audioOnly ? "Press Play or Space to listen" : "Press Play or Space to play";
      autoplayHint.classList.remove("hidden");
      updatePlayPauseIcons();
      return;
    }
    try {
      await videoEl.play();
      updatePlayPauseIcons();
    } catch (_) {
      if (mySeq !== state.loadSeq) return;
      if (videoEl.error) {
        showPlaybackError(v, videoEl.error.message || "");
      } else {
        autoplayHint.textContent = audioOnly ? "Press Play or Space to listen" : "Press Play or Space to play";
        autoplayHint.classList.remove("hidden");
      }
      updatePlayPauseIcons();
    }
  }

  function avatarColor(seed) {
    let hash = 0;
    const str = seed || "user";
    for (let i = 0; i < str.length; i += 1) {
      hash = (hash * 31 + str.charCodeAt(i)) | 0;
    }
    return AVATAR_PALETTE[Math.abs(hash) % AVATAR_PALETTE.length];
  }

  function avatarInitials(displayName, username) {
    const src = (displayName || username || "?").trim();
    const parts = src.split(/\s+/).filter(Boolean);
    if (parts.length >= 2) {
      return (parts[0][0] + parts[1][0]).toUpperCase();
    }
    return Array.from(src).slice(0, 2).join("").toUpperCase() || "?";
  }

  function formatCommentDate(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    try {
      return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
    } catch (_) {
      return iso.slice(0, 10);
    }
  }

  function cacheSet(key, val) {
    if (state.commentsCache.has(key)) {
      state.commentsCache.delete(key);
    } else if (state.commentsCache.size >= MAX_COMMENT_CACHE) {
      const oldest = state.commentsCache.keys().next().value;
      if (oldest !== undefined) state.commentsCache.delete(oldest);
    }
    state.commentsCache.set(key, val);
  }

  function loadCommentScriptLazy(videoId, scriptRelPath) {
    return new Promise((resolve, reject) => {
      const normalized = String(scriptRelPath || "").replace(/^\.\//, "");
      if (
        !isSafeRelativePath(scriptRelPath) ||
        !normalized.startsWith("comments/") ||
        !normalized.endsWith(".js")
      ) {
        reject(new Error("unsafe path"));
        return;
      }
      const store = window.ExitTikTokComments;
      const existing = store && Object.prototype.hasOwnProperty.call(store, videoId) ? store[videoId] : null;
      if (existing) {
        delete store[videoId];
        resolve(existing);
        return;
      }
      const script = document.createElement("script");
      script.src = toSafeRelativeUrl(scriptRelPath);
      script.async = true;
      script.onload = () => {
        const st = window.ExitTikTokComments;
        const data = st && Object.prototype.hasOwnProperty.call(st, videoId) ? st[videoId] : null;
        if (st && Object.prototype.hasOwnProperty.call(st, videoId)) {
          delete st[videoId];
        }
        script.remove();
        if (data && typeof data === "object") {
          resolve(data);
        } else {
          reject(new Error("missing payload"));
        }
      };
      script.onerror = () => {
        script.remove();
        reject(new Error("script load failed"));
      };
      document.head.appendChild(script);
    });
  }

  async function loadCommentsForVideo(video, seq) {
    const meta = video.comments || null;
    state.currentCommentMeta = meta;
    state.currentCommentArchive = null;
    commentsList.innerHTML = "";
    commentsFooter.classList.add("hidden");
    commentsBanner.classList.add("hidden");
    commentsBanner.classList.remove("is-warn");

    if (!meta) {
      const legacyCount = 0;
      updateCommentsButtonLabel(String(legacyCount));
      commentsCountLabel.textContent = String(legacyCount);
      setStatusBadge("Not archived", "cmt-status-muted");
      renderEmptyCommentMessage("Comments were not archived for this video.");
      return;
    }

    const total = Number(meta.total_text_comments || 0);
    updateCommentsButtonLabel(total.toLocaleString());
    commentsCountLabel.textContent = total.toLocaleString();

    if (!meta.path && !meta.script_path) {
      if (meta.status === "disabled") {
        setStatusBadge("Disabled", "cmt-status-muted");
        renderEmptyCommentMessage("Comments are disabled on this TikTok video.");
      } else if (meta.status === "unavailable") {
        setStatusBadge("Unavailable", "cmt-status-muted");
        renderEmptyCommentMessage(meta.error || "TikTok did not make comments publicly accessible for this video.");
      } else if (meta.status === "failed") {
        setStatusBadge("Failed", "cmt-status-failed");
        renderEmptyCommentMessage(meta.error || "Comment extraction failed for this video.");
      } else {
        setStatusBadge("Not archived", "cmt-status-muted");
        renderEmptyCommentMessage("No comments file was included for this video.");
      }
      return;
    }

    const cached = state.commentsCache.get(video.id);
    if (cached) {
      state.currentCommentArchive = cached;
      renderCommentsView();
      return;
    }

    renderEmptyCommentMessage("Loading archived comments...");
    try {
      let parsed;
      if (state.sourceMode === "direct") {
        const scriptRel = normalizePath(meta.script_path || "");
        if (!scriptRel) {
          setStatusBadge("Not archived", "cmt-status-muted");
          renderEmptyCommentMessage("No offline comment script was bundled for this video.");
          return;
        }
        parsed = await loadCommentScriptLazy(video.id, scriptRel);
      } else {
        const rel = normalizePath(meta.path || "");
        const entry = state.fileMap.get(rel);
        if (!entry) {
          setStatusBadge("Missing file", "cmt-status-failed");
          renderEmptyCommentMessage("The comments file referenced by manifest.json was not found in the extracted folder.");
          return;
        }
        const file = await getFileFromEntry(entry);
        const text = await file.text();
        parsed = JSON.parse(text);
      }
      if (seq !== state.loadSeq) return;
      cacheSet(video.id, parsed);
      state.currentCommentArchive = parsed;
      renderCommentsView();
    } catch (_) {
      if (seq !== state.loadSeq) return;
      setStatusBadge("Error", "cmt-status-failed");
      renderEmptyCommentMessage("Could not load the archived comments file.");
    }
  }

  function setStatusBadge(label, cls) {
    commentsStatusBadge.textContent = label;
    commentsStatusBadge.className = `cmt-status-badge ${cls}`;
    commentsStatusBadge.classList.remove("hidden");
  }

  function renderEmptyCommentMessage(msg) {
    commentsList.innerHTML = "";
    const p = document.createElement("div");
    p.className = "comments-empty";
    p.textContent = msg;
    commentsList.appendChild(p);
  }

  function commentMatches(c, q) {
    if (!q) return true;
    const text = (c.text || "").toLowerCase();
    const author = ((c.author && c.author.display_name) || "").toLowerCase();
    const uname = ((c.author && c.author.username) || "").toLowerCase();
    return text.includes(q) || author.includes(q) || uname.includes(q);
  }

  function renderCommentsView() {
    const archive = state.currentCommentArchive;
    const meta = state.currentCommentMeta;
    if (!archive) return;

    const comp = archive.completeness || {};
    const status = archive.status || (meta && meta.status) || "complete";
    const total = Number(comp.text_comments_retained || 0);
    updateCommentsButtonLabel(total.toLocaleString());
    commentsCountLabel.textContent = total.toLocaleString();

    if (status === "complete") {
      setStatusBadge("Complete", "cmt-status-complete");
    } else if (status === "partial") {
      setStatusBadge("Partial", "cmt-status-partial");
    } else if (status === "disabled") {
      setStatusBadge("Disabled", "cmt-status-muted");
    } else if (status === "unavailable") {
      setStatusBadge("Unavailable", "cmt-status-muted");
    } else {
      setStatusBadge("Failed", "cmt-status-failed");
    }

    const bannerNotes = [];
    let isWarn = false;
    if (status === "partial") {
      isWarn = true;
      bannerNotes.push(comp.note || "Partial archive: some comments or replies could not be retrieved from TikTok.");
    }
    const skipped = Number(comp.media_only_comments_skipped || 0);
    if (skipped > 0) {
      bannerNotes.push(`${skipped} image/GIF/sticker-only comment${skipped === 1 ? "" : "s"} omitted (text-only archive).`);
    }
    if (bannerNotes.length) {
      commentsBanner.textContent = bannerNotes.join(" ");
      commentsBanner.classList.toggle("is-warn", isWarn);
      commentsBanner.classList.remove("hidden");
    } else {
      commentsBanner.classList.add("hidden");
    }

    const roots = Array.isArray(archive.comments) ? archive.comments : [];
    const q = state.commentQuery.trim().toLowerCase();
    const matched = [];

    for (const root of roots) {
      const children = Array.isArray(root.children) ? root.children : [];
      if (!q) {
        matched.push({ root, children, autoExpand: false });
      } else {
        const rootHit = commentMatches(root, q);
        const childHits = children.filter((ch) => commentMatches(ch, q));
        if (rootHit || childHits.length > 0) {
          matched.push({
            root,
            children: rootHit ? children : childHits,
            autoExpand: childHits.length > 0,
          });
        }
      }
    }

    commentsList.innerHTML = "";
    if (!matched.length) {
      renderEmptyCommentMessage(
        q
          ? "No comments match your search."
          : "No publicly accessible text comments were found on this video."
      );
      commentsFooter.classList.add("hidden");
      return;
    }

    const slice = matched.slice(0, state.renderedRootCount);
    const frag = document.createDocumentFragment();
    for (const entry of slice) {
      frag.appendChild(buildCommentNode(entry.root, entry.children, entry.autoExpand));
    }
    commentsList.appendChild(frag);

    const remaining = matched.length - slice.length;
    if (remaining > 0) {
      const batch = Math.min(COMMENTS_PAGE_SIZE, remaining);
      loadMoreCommentsBtn.textContent = `Load ${batch} more comment${batch === 1 ? "" : "s"} (${remaining} remaining)`;
      commentsFooter.classList.remove("hidden");
    } else {
      commentsFooter.classList.add("hidden");
    }
  }

  function buildCommentElement(comment, isReply) {
    const item = document.createElement("div");
    item.className = "cmt-item";

    const author = comment.author || {};
    const displayName = author.display_name || author.username || "TikTok user";
    const username = author.username || "";

    const avatar = document.createElement("div");
    avatar.className = isReply ? "cmt-avatar cmt-avatar-sm" : "cmt-avatar";
    avatar.style.background = avatarColor(username || displayName);
    avatar.textContent = avatarInitials(author.display_name, author.username);
    avatar.setAttribute("aria-hidden", "true");

    const body = document.createElement("div");
    body.className = "cmt-body";

    const authorRow = document.createElement("div");
    authorRow.className = "cmt-author-row";
    const nameEl = document.createElement("span");
    nameEl.className = "cmt-author";
    nameEl.textContent = displayName;
    authorRow.appendChild(nameEl);

    if (username && username !== displayName) {
      const handleEl = document.createElement("span");
      handleEl.className = "cmt-handle";
      handleEl.textContent = `@${username}`;
      authorRow.appendChild(handleEl);
    }

    if (comment.pinned) {
      const pinEl = document.createElement("span");
      pinEl.className = "cmt-pinned";
      pinEl.textContent = "Pinned";
      authorRow.appendChild(pinEl);
    }

    body.appendChild(authorRow);

    if (isReply && comment.reply_to_username) {
      const rt = document.createElement("div");
      rt.className = "cmt-reply-to";
      const arrow = document.createElement("span");
      arrow.setAttribute("aria-hidden", "true");
      arrow.textContent = "↳ ";
      rt.append(arrow, `replying to @${comment.reply_to_username}`);
      body.appendChild(rt);
    }

    // Strict textContent rendering — untrusted comment text can never execute HTML or JS
    const textEl = document.createElement("p");
    textEl.className = "cmt-text";
    textEl.textContent = comment.text || "";
    body.appendChild(textEl);

    const metaRow = document.createElement("div");
    metaRow.className = "cmt-meta";
    const dateStr = formatCommentDate(comment.created_at);
    if (dateStr) {
      const dateEl = document.createElement("span");
      dateEl.textContent = dateStr;
      metaRow.appendChild(dateEl);
    }
    if (typeof comment.like_count === "number") {
      const likesEl = document.createElement("span");
      const heart = document.createElement("span");
      heart.setAttribute("aria-hidden", "true");
      heart.textContent = "♥ ";
      const sr = document.createElement("span");
      sr.className = "sr-only";
      sr.textContent = " likes";
      likesEl.append(heart, comment.like_count.toLocaleString(), sr);
      metaRow.appendChild(likesEl);
    }
    if (metaRow.childNodes.length) {
      body.appendChild(metaRow);
    }

    item.append(avatar, body);
    return { item, body };
  }

  function buildCommentNode(root, children, autoExpand) {
    const { item, body } = buildCommentElement(root, false);

    if (children.length > 0) {
      const wrap = document.createElement("div");
      wrap.className = "cmt-replies-wrap";

      const toggleBtn = document.createElement("button");
      toggleBtn.type = "button";
      toggleBtn.className = "cmt-replies-toggle";

      const repliesList = document.createElement("div");
      repliesList.className = "cmt-replies-list";
      state.replySeq += 1;
      repliesList.id = `cmt-replies-${state.replySeq}`;
      toggleBtn.setAttribute("aria-controls", repliesList.id);
      let expanded = autoExpand;
      let populated = false;

      function syncReplies() {
        toggleBtn.setAttribute("aria-expanded", expanded ? "true" : "false");
        toggleBtn.textContent = expanded
          ? `Hide ${children.length} repl${children.length === 1 ? "y" : "ies"}`
          : `View ${children.length} repl${children.length === 1 ? "y" : "ies"}`;
        repliesList.classList.toggle("hidden", !expanded);
        if (expanded && !populated) {
          populated = true;
          const rFrag = document.createDocumentFragment();
          for (const ch of children) {
            rFrag.appendChild(buildCommentElement(ch, true).item);
          }
          repliesList.appendChild(rFrag);
        }
      }

      toggleBtn.addEventListener("click", () => {
        expanded = !expanded;
        syncReplies();
      });

      syncReplies();
      wrap.append(toggleBtn, repliesList);
      body.appendChild(wrap);
    }

    return item;
  }

  function stepVideo(delta) {
    const next = state.currentIndex + delta;
    if (next < 0 || next >= state.filteredVideos.length) return;
    state.currentIndex = next;
    loadCurrentVideo();
  }

  function updatePlayPauseIcons() {
    const paused = videoEl.paused;
    pauseIcon.classList.toggle("hidden", paused);
    playIcon.classList.toggle("hidden", !paused);
    playPauseBtn.setAttribute("aria-label", paused ? "Play" : "Pause");
  }

  function updateMuteIcons() {
    const muted = videoEl.muted || videoEl.volume === 0;
    volOnIcon.classList.toggle("hidden", muted);
    volOffIcon.classList.toggle("hidden", !muted);
    playerMuteBtn.setAttribute("aria-label", muted ? "Unmute" : "Mute");
    updateVolumeValueText();
  }

  function updateVolumeValueText() {
    const muted = videoEl.muted || videoEl.volume === 0;
    volumeBar.setAttribute("aria-valuetext", muted ? "Muted" : `${Math.round(Number(volumeBar.value) * 100)}%`);
  }

  function updateSeekValueText() {
    if (!videoEl.duration || !isFinite(videoEl.duration)) return;
    seekBar.setAttribute(
      "aria-valuetext",
      `${formatDuration(videoEl.currentTime)} of ${formatDuration(videoEl.duration)}`
    );
  }

  function togglePlay() {
    if (videoEl.paused) {
      videoEl.play().then(() => {
        autoplayHint.classList.add("hidden");
        updatePlayPauseIcons();
      }).catch(() => {});
    } else {
      videoEl.pause();
      updatePlayPauseIcons();
    }
  }

  function toggleFullscreen() {
    if (!document.fullscreenElement) {
      if (playerOverlay.requestFullscreen) {
        playerOverlay.requestFullscreen().catch(() => {});
      }
    } else if (document.exitFullscreen) {
      document.exitFullscreen().catch(() => {});
    }
  }

  document.addEventListener("fullscreenchange", () => {
    const active = Boolean(document.fullscreenElement);
    fsEnterIcon.classList.toggle("hidden", active);
    fsExitIcon.classList.toggle("hidden", !active);
    fullscreenBtn.setAttribute("aria-label", active ? "Exit fullscreen" : "Enter fullscreen");
  });

  fullscreenBtn.addEventListener("click", toggleFullscreen);

  videoEl.addEventListener("loadedmetadata", () => {
    updateOrientationMetadata();
    const v = state.filteredVideos[state.currentIndex];
    if (v) {
      renderPlayerSub(v);
      if (isFinite(videoEl.duration) && videoEl.duration > 0) {
        timeDuration.textContent = formatDuration(videoEl.duration);
      }
    }
  });

  videoEl.addEventListener("error", () => {
    const v = state.filteredVideos[state.currentIndex];
    if (!v || !videoEl.getAttribute("src")) return;
    showPlaybackError(v, videoEl.error ? videoEl.error.message : "");
  });

  closePlayerBtn.addEventListener("click", closePlayer);
  toggleCommentsBtn.addEventListener("click", () => setCommentsPanelOpen(!state.commentsOpen, true));
  closeCommentsBtn.addEventListener("click", () => setCommentsPanelOpen(false, true));
  autoplayHint.addEventListener("click", togglePlay);
  commentSearchInput.addEventListener("input", () => {
    state.commentQuery = commentSearchInput.value;
    state.renderedRootCount = COMMENTS_PAGE_SIZE;
    renderCommentsView();
  });
  loadMoreCommentsBtn.addEventListener("click", () => {
    state.renderedRootCount += COMMENTS_PAGE_SIZE;
    renderCommentsView();
  });
  prevVideoBtn.addEventListener("click", () => stepVideo(-1));
  nextVideoBtn.addEventListener("click", () => stepVideo(1));
  playPauseBtn.addEventListener("click", togglePlay);
  videoEl.addEventListener("click", togglePlay);
  videoEl.addEventListener("play", () => {
    autoplayHint.classList.add("hidden");
    updatePlayPauseIcons();
  });
  videoEl.addEventListener("pause", updatePlayPauseIcons);

  playerMuteBtn.addEventListener("click", () => {
    videoEl.muted = !videoEl.muted;
    updateMuteIcons();
  });

  volumeBar.addEventListener("input", () => {
    videoEl.volume = Number(volumeBar.value);
    if (videoEl.volume > 0 && videoEl.muted) videoEl.muted = false;
    updateMuteIcons();
  });

  videoEl.addEventListener("timeupdate", () => {
    if (!videoEl.duration || !isFinite(videoEl.duration)) return;
    timeCurrent.textContent = formatDuration(videoEl.currentTime);
    timeDuration.textContent = formatDuration(videoEl.duration);
    seekBar.value = String(Math.round((videoEl.currentTime / videoEl.duration) * 1000));
    updateSeekValueText();
  });

  seekBar.addEventListener("input", () => {
    if (!videoEl.duration || !isFinite(videoEl.duration)) return;
    videoEl.currentTime = (Number(seekBar.value) / 1000) * videoEl.duration;
    updateSeekValueText();
  });

  // Vertical wheel navigation inside current Collection (ignore wheel scrolling inside comments panel)
  playerViewport.addEventListener("wheel", (e) => {
    if (state.wheelLock || Math.abs(e.deltaY) < 28) return;
    e.preventDefault();
    state.wheelLock = true;
    stepVideo(e.deltaY > 0 ? 1 : -1);
    setTimeout(() => { state.wheelLock = false; }, 320);
  }, { passive: false });

  // Mobile touch swipe navigation (swipe up = next, swipe down = previous)
  playerViewport.addEventListener("touchstart", (e) => {
    if (e.touches.length === 1) {
      state.touchStartY = e.touches[0].clientY;
    }
  }, { passive: true });

  playerViewport.addEventListener("touchend", (e) => {
    if (state.touchStartY === null || !e.changedTouches.length) return;
    const dy = state.touchStartY - e.changedTouches[0].clientY;
    state.touchStartY = null;
    if (Math.abs(dy) > 55) {
      stepVideo(dy > 0 ? 1 : -1);
    }
  }, { passive: true });

  function getFocusableInModal() {
    const nodes = playerOverlay.querySelectorAll(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])'
    );
    return Array.from(nodes).filter((el) => {
      if (el.closest(".hidden") || el.closest(".is-closed") || el.closest("[inert]")) return false;
      const rect = el.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0;
    });
  }

  // Keyboard navigation & focus trap inside modal dialogs (WAI-ARIA APG)
  window.addEventListener("keydown", (e) => {
    if (infoModalOverlay && !infoModalOverlay.classList.contains("hidden")) {
      if (e.key === "Escape") {
        e.preventDefault();
        closeInfoModal();
      }
      return;
    }
    if (playerOverlay.classList.contains("hidden")) return;

    if (e.key === "Tab") {
      const focusable = getFocusableInModal();
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
      return;
    }

    const tag = (e.target && e.target.tagName) ? e.target.tagName.toLowerCase() : "";
    if (tag === "input" || tag === "textarea" || tag === "select") {
      if (e.key === "Escape") {
        e.preventDefault();
        e.target.blur();
      }
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      if (state.commentsOpen && isMobileCommentsSheet()) {
        setCommentsPanelOpen(false, true);
      } else {
        closePlayer();
      }
    } else if (e.key === "ArrowDown" || e.key === "j" || e.key === "J") {
      e.preventDefault();
      stepVideo(1);
    } else if (e.key === "ArrowUp" || e.key === "k" || e.key === "K") {
      e.preventDefault();
      stepVideo(-1);
    } else if (e.key === " ") {
      if (tag === "button" || tag === "a") return;
      e.preventDefault();
      togglePlay();
    } else if (e.key === "m" || e.key === "M") {
      e.preventDefault();
      videoEl.muted = !videoEl.muted;
      updateMuteIcons();
    } else if (e.key === "c" || e.key === "C") {
      e.preventDefault();
      setCommentsPanelOpen(!state.commentsOpen, true);
    } else if (e.key === "f" || e.key === "F") {
      e.preventDefault();
      toggleFullscreen();
    }
  });

  // Automatic startup via classic ./archive-index.js (no folder picker, no fetch, no drag-and-drop required).
  bootstrapFromArchiveIndex();
})();
