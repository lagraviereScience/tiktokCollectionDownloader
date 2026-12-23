(function () {
  "use strict";

  const THEME_KEY = "exit-tiktok-offline-theme";

  const state = {
    manifest: null,
    fileMap: new Map(), // normalized relative path -> File | FileSystemFileHandle
    currentCollection: null,
    filteredVideos: [],
    currentIndex: -1,
    activeObjectUrl: null,
    wheelLock: false,
    touchStartY: null,
  };

  // Elements
  const $ = (id) => document.getElementById(id);
  const welcomeView = $("welcomeView");
  const collectionsView = $("collectionsView");
  const collectionDetailView = $("collectionDetailView");
  const playerOverlay = $("playerOverlay");

  const brandBtn = $("brandBtn");
  const changeFolderBtn = $("changeFolderBtn");
  const themeToggle = $("themeToggle");
  const themeIconSun = $("themeIconSun");
  const themeIconMoon = $("themeIconMoon");

  const pickDirApiBtn = $("pickDirApiBtn");
  const dirInputFallback = $("dirInputFallback");
  const welcomeError = $("welcomeError");

  const archiveTitle = $("archiveTitle");
  const archiveSubtitle = $("archiveSubtitle");
  const archiveMeta = $("archiveMeta");
  const collectionsGrid = $("collectionsGrid");

  const backToCollectionsBtn = $("backToCollectionsBtn");
  const collectionTitle = $("collectionTitle");
  const collectionStats = $("collectionStats");
  const searchInput = $("searchInput");
  const sortSelect = $("sortSelect");
  const videoTableBody = $("videoTableBody");
  const emptyTableState = $("emptyTableState");

  const closePlayerBtn = $("closePlayerBtn");
  const playerCounter = $("playerCounter");
  const playerMuteBtn = $("playerMuteBtn");
  const volOnIcon = $("volOnIcon");
  const volOffIcon = $("volOffIcon");
  const playerStage = $("playerStage");
  const videoEl = $("videoEl");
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

  // Theme initialization
  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    themeIconSun.classList.toggle("hidden", theme !== "dark");
    themeIconMoon.classList.toggle("hidden", theme === "dark");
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
    return p.replace(/\\/g, "/").replace(/^\/+/, "");
  }

  // Folder loading via File System Access API
  if (typeof window.showDirectoryPicker !== "function") {
    pickDirApiBtn.classList.add("hidden");
  }

  async function scanDirectoryHandle(dirHandle, prefix, map) {
    for await (const [name, handle] of dirHandle.entries()) {
      const rel = prefix ? `${prefix}/${name}` : name;
      if (handle.kind === "file") {
        map.set(normalizePath(rel), handle);
      } else if (handle.kind === "directory") {
        await scanDirectoryHandle(handle, rel, map);
      }
    }
  }

  pickDirApiBtn.addEventListener("click", async () => {
    clearError();
    try {
      const dirHandle = await window.showDirectoryPicker({ mode: "read" });
      const map = new Map();
      await scanDirectoryHandle(dirHandle, "", map);
      await loadArchiveFromMap(map);
    } catch (err) {
      if (err && err.name === "AbortError") return;
      showError("Could not read that folder. Try choosing the extracted archive folder using compatibility mode.");
    }
  });

  dirInputFallback.addEventListener("change", async (e) => {
    clearError();
    const files = Array.from(e.target.files || []);
    if (!files.length) return;
    const map = new Map();
    for (const file of files) {
      const rel = normalizePath(file.webkitRelativePath || file.name);
      // Strip top-level folder name so manifest.json resolves consistently
      const slash = rel.indexOf("/");
      const trimmed = slash !== -1 ? rel.slice(slash + 1) : rel;
      map.set(trimmed, file);
      map.set(rel, file);
    }
    await loadArchiveFromMap(map);
    dirInputFallback.value = "";
  });

  async function getFileFromEntry(entry) {
    if (!entry) return null;
    if (entry instanceof File) return entry;
    if (typeof entry.getFile === "function") return await entry.getFile();
    return null;
  }

  async function loadArchiveFromMap(map) {
    // Find manifest.json at root or one folder deep
    let manifestKey = null;
    let basePrefix = "";
    for (const key of map.keys()) {
      if (key === "manifest.json" || key.endsWith("/manifest.json")) {
        if (!manifestKey || key.length < manifestKey.length) {
          manifestKey = key;
        }
      }
    }

    if (!manifestKey) {
      showError("manifest.json was not found in the selected folder. Please select the extracted Exit-TikTok-Archive folder.");
      return;
    }

    const slash = manifestKey.lastIndexOf("/");
    basePrefix = slash !== -1 ? manifestKey.slice(0, slash + 1) : "";

    let manifest;
    try {
      const file = await getFileFromEntry(map.get(manifestKey));
      const text = await file.text();
      manifest = JSON.parse(text);
    } catch (_) {
      showError("manifest.json could not be parsed. Make sure the archive was extracted completely.");
      return;
    }

    if (!manifest || !Array.isArray(manifest.collections)) {
      showError("manifest.json has an unexpected format.");
      return;
    }

    // Re-key map relative to manifest.json location
    const normalizedMap = new Map();
    for (const [k, v] of map.entries()) {
      if (basePrefix && k.startsWith(basePrefix)) {
        normalizedMap.set(k.slice(basePrefix.length), v);
      } else {
        normalizedMap.set(k, v);
      }
    }

    state.manifest = manifest;
    state.fileMap = normalizedMap;
    renderCollections();
    showView("collections");
    changeFolderBtn.classList.remove("hidden");
  }

  function showView(view) {
    welcomeView.classList.toggle("hidden", view !== "welcome");
    collectionsView.classList.toggle("hidden", view !== "collections");
    collectionDetailView.classList.toggle("hidden", view !== "detail");
  }

  brandBtn.addEventListener("click", () => {
    if (!state.manifest) return;
    closePlayer();
    showView("collections");
  });

  backToCollectionsBtn.addEventListener("click", () => {
    showView("collections");
  });

  changeFolderBtn.addEventListener("click", () => {
    closePlayer();
    clearError();
    showView("welcome");
  });

  function renderCollections() {
    const m = state.manifest;
    archiveTitle.textContent = m.profile_username ? `@${m.profile_username}` : "Collections";
    archiveSubtitle.textContent = `${m.total_collections} collection${m.total_collections === 1 ? "" : "s"} · ${m.total_videos} video${m.total_videos === 1 ? "" : "s"} archived offline`;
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
      const title = document.createElement("h2");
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
    searchInput.value = "";
    sortSelect.value = "position-asc";
    collectionTitle.textContent = col.name;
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
      tr.tabIndex = 0;

      const tdPos = document.createElement("td");
      tdPos.className = "col-pos";
      tdPos.textContent = String(v.position || idx + 1);

      const tdTitle = document.createElement("td");
      const titleDiv = document.createElement("div");
      titleDiv.className = "video-title-cell";
      titleDiv.textContent = v.title || v.filename;
      const subDiv = document.createElement("div");
      subDiv.className = "video-sub-cell";
      subDiv.textContent = v.uploader ? `@${v.uploader}` : v.filename;
      tdTitle.append(titleDiv, subDiv);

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
      const pill = document.createElement("span");
      pill.className = "play-pill";
      pill.innerHTML = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
      tdAct.appendChild(pill);

      tr.append(tdPos, tdTitle, tdDur, tdRes, tdSize, tdAct);
      tr.addEventListener("click", () => openPlayer(idx));
      tr.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          openPlayer(idx);
        }
      });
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

  async function openPlayer(index) {
    if (index < 0 || index >= state.filteredVideos.length) return;
    state.currentIndex = index;
    playerOverlay.classList.remove("hidden");
    document.body.style.overflow = "hidden";
    await loadCurrentVideo();
  }

  function closePlayer() {
    if (playerOverlay.classList.contains("hidden")) return;
    videoEl.pause();
    videoEl.removeAttribute("src");
    videoEl.load();
    revokeCurrentUrl();
    playerOverlay.classList.add("hidden");
    document.body.style.overflow = "";
    state.currentIndex = -1;
  }

  async function loadCurrentVideo() {
    const v = state.filteredVideos[state.currentIndex];
    if (!v) return;
    revokeCurrentUrl();
    autoplayHint.classList.add("hidden");

    playerCounter.textContent = `${state.currentIndex + 1} / ${state.filteredVideos.length}`;
    playerCollection.textContent = state.currentCollection ? state.currentCollection.name : "";
    playerTitle.textContent = v.title || v.filename;
    const parts = [];
    if (v.uploader) parts.push(`@${v.uploader}`);
    if (v.resolution) parts.push(v.resolution);
    parts.push(formatBytes(v.file_size_bytes));
    if (v.codecs) parts.push(v.codecs);
    playerSub.textContent = parts.join(" · ");

    prevVideoBtn.disabled = state.currentIndex <= 0;
    nextVideoBtn.disabled = state.currentIndex >= state.filteredVideos.length - 1;

    const rel = normalizePath(v.relative_path || "");
    const entry = state.fileMap.get(rel);
    if (!entry) {
      autoplayHint.textContent = "Video file not found in selected folder";
      autoplayHint.classList.remove("hidden");
      return;
    }

    const file = await getFileFromEntry(entry);
    if (!file) return;
    const url = URL.createObjectURL(file);
    state.activeObjectUrl = url;
    videoEl.src = url;
    videoEl.volume = Number(volumeBar.value);
    try {
      await videoEl.play();
      updatePlayPauseIcons();
    } catch (_) {
      autoplayHint.textContent = "Tap video to play";
      autoplayHint.classList.remove("hidden");
      updatePlayPauseIcons();
    }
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
  }

  function updateMuteIcons() {
    const muted = videoEl.muted || videoEl.volume === 0;
    volOnIcon.classList.toggle("hidden", muted);
    volOffIcon.classList.toggle("hidden", !muted);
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

  closePlayerBtn.addEventListener("click", closePlayer);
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
  });

  seekBar.addEventListener("input", () => {
    if (!videoEl.duration || !isFinite(videoEl.duration)) return;
    videoEl.currentTime = (Number(seekBar.value) / 1000) * videoEl.duration;
  });

  // Vertical wheel navigation inside current Collection
  playerStage.addEventListener("wheel", (e) => {
    if (state.wheelLock || Math.abs(e.deltaY) < 28) return;
    e.preventDefault();
    state.wheelLock = true;
    stepVideo(e.deltaY > 0 ? 1 : -1);
    setTimeout(() => { state.wheelLock = false; }, 320);
  }, { passive: false });

  // Mobile touch swipe navigation (swipe up = next, swipe down = previous)
  playerStage.addEventListener("touchstart", (e) => {
    if (e.touches.length === 1) {
      state.touchStartY = e.touches[0].clientY;
    }
  }, { passive: true });

  playerStage.addEventListener("touchend", (e) => {
    if (state.touchStartY === null || !e.changedTouches.length) return;
    const dy = state.touchStartY - e.changedTouches[0].clientY;
    state.touchStartY = null;
    if (Math.abs(dy) > 55) {
      stepVideo(dy > 0 ? 1 : -1);
    }
  }, { passive: true });

  // Keyboard navigation
  window.addEventListener("keydown", (e) => {
    if (playerOverlay.classList.contains("hidden")) return;
    if (e.key === "Escape") {
      e.preventDefault();
      closePlayer();
    } else if (e.key === "ArrowDown" || e.key === "j" || e.key === "J") {
      e.preventDefault();
      stepVideo(1);
    } else if (e.key === "ArrowUp" || e.key === "k" || e.key === "K") {
      e.preventDefault();
      stepVideo(-1);
    } else if (e.key === " ") {
      e.preventDefault();
      togglePlay();
    } else if (e.key === "m" || e.key === "M") {
      e.preventDefault();
      videoEl.muted = !videoEl.muted;
      updateMuteIcons();
    }
  });
})();
