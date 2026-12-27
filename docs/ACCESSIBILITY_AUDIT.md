# Exit TikTok — Accessibility Audit & Remediation (`docs/ACCESSIBILITY_AUDIT.md`)

**Date:** 2026-12-27  
**Version:** `exit-tiktok:0.10.0`  
**Target Standard:** W3C WCAG 2.2 Level AA (engineering target — not a formal legal conformance certification)

---

## A. Scope

All user-facing views, components, and interactive states across both applications were inspected:

**Main Web Application (`frontend/` — Svelte 5 + TypeScript):**
- Shell, navigation, header, skip link, footer (`App.svelte`, `app.css`, `ThemeToggle.svelte`)
- Authentication (`AuthView.svelte` — Sign in & Create account tabs, password visibility toggle, errors, hints)
- Profile discovery & recent profile autocomplete (`ArchiveWizard.svelte`, `ProfileUrlCombobox.svelte`)
- Collection selection, encoding options, compatibility toggles, max file size input, download review (`ArchiveWizard.svelte`)
- Job progress, mining mascot animation, packaging/validating states, error summaries (`JobProgress.svelte`, `MinerProgress.svelte`)
- Job history & destructive actions (`JobHistory.svelte`)
- Help & Free Software credits (`HelpView.svelte`, `FreeSoftwareView.svelte`)

**Offline Archive Viewer (`offline-viewer/` — self-contained HTML/CSS/JS, zero external dependencies):**
- Welcome screen, drag-and-drop zone, directory picker & compatibility fallback (`index.html`)
- Collections overview grid & archive notice
- Collection detail video table, search & sort controls
- Modal vertical video player, custom playback controls, seek/volume sliders, fullscreen, audio-only & HEVC error cards
- Integrated Comments panel, mobile bottom sheet, reply threads, local comment search

---

## B. Standards & Official WAI Resources Reviewed

- **WCAG 2.2 Quick Reference (Level A & AA):** Perceivable, Operable, Understandable, Robust — including new WCAG 2.2 AA criteria **2.4.11 Focus Not Obscured (Minimum)**, **2.5.8 Target Size (Minimum)**, and **3.3.8 Accessible Authentication (Minimum)**.
- **WAI-ARIA Authoring Practices Guide (APG):**
  - Editable Combobox with Listbox Autocomplete (`aria-activedescendant`, DOM focus retained on input, auto-scrolling active option, ArrowUp/ArrowDown/Enter/Escape/Tab behavior)
  - Tabs Pattern (roving `tabindex`, ArrowLeft/ArrowRight/Home/End, `tabpanel` wiring)
  - Modal Dialog Pattern (focus move, `Tab`/`Shift+Tab` trap, background `inert`, focus restoration)
- **WAI Tutorials — Forms:** Explicit labels, `aria-describedby` instructions, `aria-invalid` validation errors, `<fieldset>`/`<legend>` grouping.
- **WAI Evaluation Guidance:** Automated checks alone do not prove accessibility; manual keyboard, contrast, reflow, reduced-motion, and screen-reader testing are explicitly tracked.

---

## C. Audit Results & Remediations

| Component | WCAG Criterion | Problem | Severity | Fix | Status |
|---|---|---|---|---|---|
| `ArchiveWizard.svelte` encoding radios | 2.1.1, 2.4.7, 4.1.2 | `.mode-card input { display: none; }` removed all 4 encoding radio buttons from Tab order & AT tree | P0 | Replaced with `.sr-only` (`clip-path: inset(50%)`), added `:has(input:focus-visible)` outline, wrapped in `<fieldset><legend>` | Fixed |
| `JobHistory.svelte` job rows | 2.1.1, 4.1.2 | Nested `<a download>` & `<button>` inside `<div role="button">`; Enter bubbled from Delete/ZIP to `onSelectJob` | P0 | Replaced with semantic `<article>` inside `<ul>`/`<li>`, dedicated title `<button>`, sibling `Details`/`ZIP`/`Delete` controls with contextual `aria-label`s | Fixed |
| `offline-viewer` `#playerOverlay` | 2.1.2, 2.4.3, 4.1.2 | Modal dialog (`role="dialog" aria-modal="true"`) lacked focus move, Tab trap, background `inert`, and focus restore | P0 | Saved `previousFocus`, set `inert` on `<header>`/`<main>`, trapped `Tab`/`Shift+Tab` inside visible modal controls, restored focus on close, switched to `aria-labelledby="playerTitle"` | Fixed |
| Dark primary button & `.player-collection` | 1.4.3 | `#ffffff` on `#e56a4f` = **3.23:1** (`:hover` `#ef7a60` = **2.75:1**); player pill = **3.99:1** | P1 | Added `--accent-fg: #140b09` (**6.02:1** default, **7.05:1** hover) in both apps | Fixed |
| Light `--accent` text & `.nugget-badge` | 1.4.3 | Light `#c94e35` on `#fffdf9` = **4.47:1**, on `--accent-soft` = **3.41–3.93:1**; `.sw-url` = **3.86:1**; `.nugget-badge` = **4.35:1** | P1 | Darkened light `--accent` (`#b53f28`), added `--accent-text` (light `#a23722`, dark `#f2856c`) achieving **>=5.02:1** across all surfaces; light `.nugget-badge` → `#744a04` (**5.65:1**) | Fixed |
| Interactive control borders (both themes) | 1.4.11 | `--border` contrast was **1.26:1** (dark) and **1.22–1.42:1** (light) | P1 | Added `--border-control` (`#667085` dark **3.24–3.50:1**; `#8a8074` light **3.29–3.81:1**) for inputs, buttons, interactive cards, drop zone | Fixed |
| `AuthView.svelte` tabs | 2.1.1, 4.1.2 | Tabs lacked `aria-label`, roving `tabindex`, Arrow/Home/End navigation, and `role="tabpanel"` wiring | P1 | Implemented full WAI-ARIA Tabs Pattern + `aria-invalid`/`aria-describedby` + `novalidate` + Show/Hide password toggle | Fixed |
| `App.svelte` & `offline-viewer` | 2.4.1 | Missing skip-to-content link and `<main>` focus target | P1 | Added `.skip-link` as first focusable element targeting `<main tabindex="-1">` | Fixed |
| Sticky `.topbar` (both apps) | 2.4.11 | No `scroll-padding-top`; wrapped mobile header could obscure focused elements | P1 | Added `scroll-padding-top: 76px` (`124px` at `<=680px` in main app) | Fixed |
| `offline-viewer` `#dirInputFallback` | 2.4.7 | `.sr-only` file input had no visible focus style on its `<label>` | P1 | Reordered `<input>` before `<label class="dir-fallback-label">` and styled `#dirInputFallback:focus-visible + .dir-fallback-label` | Fixed |
| Async errors & status messages | 4.1.3 | Multiple error banners and status areas lacked `role="alert"` / `role="status"` | P1 | Added `role="alert"` on all error messages; polite `role="status"` for discovery status, major job stage transitions (no per-tick spam), drop status, empty filter state, video counter | Fixed |
| `ArchiveWizard.svelte` hints & groups | 1.3.1, 3.3.1, 3.3.3 | Missing `<fieldset>/<legend>`, unlinked hints/errors, long checkbox `<label>` wrapping helper text | P1 | Wrapped Collection & encoding groups in `<fieldset>/<legend>`, moved helper text outside `<label>` linked via `aria-describedby`, added `aria-invalid` | Fixed |
| `offline-viewer` `#toggleCommentsBtn` | 4.1.2 | Accessible name resolved to literally `"0"` | P1 | Dynamically sets `aria-label="Comments (N)"` and hides numeric badge with `aria-hidden="true"` | Fixed |
| `offline-viewer` `#brandBtn` | 2.5.3 | Visible text `"Exit TikTok Archive"` did not appear in `aria-label="Back to collections"` | P1 | Updated to `aria-label="Exit TikTok Archive — back to collections"` and disabled when no archive is loaded | Fixed |
| `offline-viewer` reply toggles | 4.1.2, 2.5.8 | Missing `aria-expanded`/`aria-controls`; height ~19.8px (<24px) | P1 | Added unique `repliesList.id`, `aria-controls`, live `aria-expanded`, `min-height: 28px` (`44px` on `pointer: coarse`) | Fixed |
| Target sizes (`.footer-link`, sliders) | 2.5.8 | `.footer-link` ~18px tall; range inputs <24px height | P1 | Increased to `min-height: 28–32px` desktop, `min-height: 44px` under `@media (pointer: coarse)` | Fixed |
| `offline-viewer` `.video-table` | 1.3.1, 2.1.1, 4.1.2 | No `<caption>`, no `scope="col"`, clickable `<tr>` instead of real button | P1 | Added dynamic `<caption class="sr-only">`, `scope="col"` on all `<th>`, real `<button class="play-pill-btn">` with `aria-label="Play {title}"` | Fixed |
| Logged-in view headings | 1.3.1, 2.4.6 | `ArchiveWizard`, `JobHistory`, `JobProgress` lacked `<h1>` | P1 | Promoted primary heading of each view to `<h1>` | Fixed |
| 320px Reflow | 1.4.10 | `FreeSoftwareView` `minmax(280px, 1fr)` overflowed; `offline-viewer` table hid Play behind scroll | P1 | Switched grids to `minmax(min(..., 100%), 1fr)`, reduced mobile card padding, hid secondary columns (`#`, `Comments`, `Resolution`) on `<=680px` | Fixed |
| `ProfileUrlCombobox.svelte` (new) | 2.1.1, 4.1.2, 4.1.3 | New autocomplete widget must satisfy APG Combobox | High (new) | `role="combobox"`, `aria-autocomplete="list"`, `aria-expanded`, `aria-controls`, `aria-activedescendant`, ArrowUp/ArrowDown/Enter/Escape/Tab, `scrollIntoView`, polite count announcer, sibling remove button (not nested in `role="option"`) | Fixed |
| Dynamic labels & range `aria-valuetext` | 4.1.2 | Static labels on theme/play/mute/fullscreen toggles; raw numeric slider announcements | P2 | Dynamic `aria-label` on all toggles; `aria-valuetext` on `#seekBar` (`"0:12 of 1:05"`) and `#volumeBar` (`"Muted"` / `"80%"`) | Fixed |
| `offline-viewer` mobile comments sheet | 2.4.11, 2.4.3 | Sheet obscured player buttons that remained Tab-focusable; `Escape` closed whole player | P2 | Marked `#playerStage` `inert` when sheet open at `<=960px`, moved/restored focus, `Escape` dismisses sheet first | Fixed |
| `offline-viewer` reduced motion | 2.3.3 | Missing `@media (prefers-reduced-motion: reduce)` and autoplay guard | P2 | Added global reduced-motion block in both apps, disabled `.progress-fill` transition, skipped initial autoplay when reduced motion requested | Fixed |
| Decorative SVGs & external links | 1.1.1, 3.2.5 | Icon SVGs lacked `aria-hidden="true"`; `target="_blank"` links lacked new-tab notice | P2 | Added `aria-hidden="true" focusable="false"` across both apps; added `<span class="sr-only"> (opens in a new tab)</span>` on all 20 external links in `FreeSoftwareView.svelte` | Fixed |
| `App.svelte` & `offline-viewer` nav | 2.4.2, 2.4.3, 2.4.8 | No `aria-current="page"`, no `document.title` update, no focus move on view switch | P2 | Added `aria-current="page"`, per-view `document.title`, and `main.focus()` on view transitions | Fixed |
| `offline-viewer` collection cards & `autoplayHint` | 1.3.1, 4.1.2 | `<h2>` nested inside `<button>`; non-interactive `<div>` autoplay hint | P2 | Switched card title to `<span>`; converted `#autoplayHint` to focusable `<button>` | Fixed |
| `MinerProgress.svelte` polish | 1.1.1, 1.4.10 | Inner `<svg>` inside `role="img"` exposed tiny `<text>`; caption truncated on mobile | P3 | Added `aria-hidden="true" focusable="false"` on `<svg>`, allowed caption wrap below `640px`, replaced bounce easing with smooth exponential ease-out | Fixed |
| Literal symbols `↳`, `♥`, `❤️` | 1.1.1 | Announced literally by screen readers | P3 | Wrapped in `<span aria-hidden="true">` with `<span class="sr-only"> likes</span>` | Fixed |

---

## D. Automated Test Results

- **Impeccable deterministic detector (`impeccable detect --json --changed`):**
  - Before remediation: **5 findings** (`low-contrast` `#fff` on `#e56a4f` 3.2:1, `:hover` 2.8:1, `icon-tile-stack`, 2 `bounce-easing` advisories).
  - After remediation: **`[]` (0 findings)**.
- **Programmatic WCAG contrast verification (Python relative-luminance & alpha-compositing audit):**
  - All 14 dark & light foreground/background/border pairs verified **`ALL_OK: True`** (`>= 4.5:1` text, `>= 3.0:1` UI component borders).
- **Offline viewer static integrity:** `node --check offline-viewer/assets/js/app.js` passed; `grep` verified zero external URLs/CDNs.
- **Rust unit & SQLite integration tests (`cargo test --release` inside Docker build):** covers profile history empty state, normalization/dedup, recency ordering, invalid/SSRF rejection, user isolation, max-limit pruning, remove one, clear all, and account-deletion cascade (in addition to existing retention, encoding, comments, unified progress, and ZIP validation tests).
- **Not run in this headless Linux environment:** `axe-core` / Lighthouse / Playwright browser automation (no Chromium binary installed).

---

## E. Manual Test Results & Environment Limitations

- **Code-level keyboard review:** verified Tab order, `role="combobox"` keyboard loop (`ArrowDown`/`ArrowUp`/`Enter`/`Escape`/`Tab`), `AuthView` tab arrow navigation, encoding radio keyboard reachability, `JobHistory` Enter bubbling fix, and `offline-viewer` modal focus trap/restore.
- **Screen readers:** Orca (`/usr/bin/orca`) and Firefox (`/usr/bin/firefox`) are present on the host, while NVDA (Windows) and VoiceOver (macOS) are unavailable in this Linux environment. Live interactive screen-reader walkthroughs were **not** executed in this headless tool session and should be performed by a human operator on Firefox + Orca / Chrome + NVDA / Safari + VoiceOver.
- **Visual zoom / 320px reflow:** verified mathematically via CSS grid tracks, padding budgets, and column visibility rules; live rendered browser screenshots at 200% zoom and forced-colors mode remain recommended.

---

## F. Remaining Limitations

1. **Video captions (`SC 1.2.2`):** TikTok source caption tracks are not currently extracted/bundled into archived MP4s.
2. **Native `confirm()` dialogs:** Delete confirmations in `JobHistory.svelte` and `JobProgress.svelte` still use browser-native `confirm()` (keyboard-accessible, though inline custom modals would be more cohesive).
3. **Browser password-manager overrides:** Standards-based opt-outs (`autocomplete="off"`, `data-lpignore`, `data-1p-ignore`) are present on the profile URL input, though individual browser extensions may still override them.
4. **Live assistive-technology verification:** No formal WCAG 2.2 AA conformance claim is made without live screen-reader and rendered-viewport testing across target browsers.

---

## G. Conformance Assessment

All identified **P0** keyboard/focus blockers and **P1** WCAG 2.2 Level AA code-level violations (contrast, non-text border contrast, missing labels/legends/live regions, modal focus trapping, table semantics, target sizes, and 320px reflow) have been remediated and verified statically and via unit tests. Formal WCAG 2.2 AA conformance should only be claimed after completing live human testing with Orca/NVDA/VoiceOver and automated axe/Lighthouse runs in a graphical browser.
