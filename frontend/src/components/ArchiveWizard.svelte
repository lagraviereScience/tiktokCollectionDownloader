<script lang="ts">
  import { api } from '../lib/api';
  import { encodingLabel } from '../lib/format';
  import type { EncodingMode, JobSummary, ProfileDiscoveryResult, RecentProfile } from '../lib/types';
  import ProfileUrlCombobox from './ProfileUrlCombobox.svelte';

  let { onJobCreated }: { onJobCreated: (job: JobSummary) => void } = $props();

  let profileUrl = $state('');
  let recentProfiles = $state<RecentProfile[]>([]);
  let loadingRecent = $state(false);
  let discovering = $state(false);
  let discoverError = $state('');
  let discoveryStatus = $state('');
  let discovery = $state<ProfileDiscoveryResult | null>(null);
  let maxSizeError = $state('');

  let selectedIds = $state<Set<string>>(new Set());
  let encodingMode = $state<EncodingMode>('preserve_source');
  let maxSizeInput = $state('');
  let includeComments = $state(true);
  let avoidH265 = $state(false);
  let submitError = $state('');
  let submitting = $state(false);

  async function refreshRecentProfiles() {
    loadingRecent = true;
    try {
      const res = await api.listRecentProfiles();
      recentProfiles = res.profiles || [];
    } catch {
      // History API errors must never block profile discovery.
    } finally {
      loadingRecent = false;
    }
  }

  $effect(() => {
    refreshRecentProfiles();
  });

  async function removeRecentProfile(id: string) {
    try {
      await api.deleteRecentProfile(id);
      recentProfiles = recentProfiles.filter((p) => p.id !== id);
    } catch {
      // Ignore transient delete errors
    }
  }

  async function clearRecentProfiles() {
    try {
      await api.clearRecentProfiles();
      recentProfiles = [];
    } catch {
      // Ignore transient clear errors
    }
  }

  const selectedCollections = $derived(
    discovery
      ? discovery.collections.filter((c) => selectedIds.has(c.collection_id))
      : []
  );

  const totalSelectedVideos = $derived(
    selectedCollections.reduce((sum, c) => sum + (c.video_count || 0), 0)
  );

  // Only show the Favorites warning after a successful discovery when 0 or 1 Collections
  // were found AND TikTok explicitly reported openFavorite === false.
  const showFavoritesWarning = $derived(
    Boolean(
      discovery &&
      !discoverError &&
      discovery.open_favorite === false &&
      discovery.collections.length <= 1 &&
      discovery.favorites_note
    )
  );

  async function runDiscover(e: SubmitEvent) {
    e.preventDefault();
    discoverError = '';
    submitError = '';
    maxSizeError = '';
    discoveryStatus = '';
    discovery = null;
    selectedIds = new Set();

    const trimmed = profileUrl.trim();
    if (!trimmed) {
      discoverError = 'Enter a TikTok profile URL, for example: https://www.tiktok.com/@username';
      return;
    }

    discovering = true;
    discoveryStatus = 'Discovering public Collections...';
    try {
      const res = await api.discover(trimmed);
      discovery = res;
      selectedIds = new Set(res.collections.map((c) => c.collection_id));
      discoveryStatus = `Found ${res.collections.length} public Collection${res.collections.length === 1 ? '' : 's'} for @${res.username}.`;
    } catch (err) {
      discoverError = err instanceof Error ? err.message : 'Discovery failed.';
      discoveryStatus = '';
    } finally {
      discovering = false;
      // Refresh recent profiles after both successes and transient upstream errors.
      refreshRecentProfiles();
    }
  }

  function toggleCollection(id: string) {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  function selectAll() {
    if (!discovery) return;
    selectedIds = new Set(discovery.collections.map((c) => c.collection_id));
  }

  function deselectAll() {
    selectedIds = new Set();
  }

  async function launchDownload() {
    if (!discovery || submitting) return;
    submitError = '';
    maxSizeError = '';

    if (selectedCollections.length === 0) {
      submitError = 'Select at least one Collection to download.';
      return;
    }

    let maxMb: number | null = null;
    const raw = maxSizeInput.trim();
    if (raw !== '') {
      const parsed = Number(raw);
      if (!Number.isFinite(parsed) || parsed < 0.25 || parsed > 2048) {
        maxSizeError = 'Maximum video size must be between 0.25 and 2048 MB (or left empty).';
        submitError = maxSizeError;
        return;
      }
      maxMb = parsed;
    }

    submitting = true;
    try {
      const job = await api.createJob({
        profile_url: discovery.profile_url,
        collections: selectedCollections.map((c) => ({
          collection_id: c.collection_id,
          name: c.name,
          collection_url: c.collection_url,
          is_favorites: c.is_favorites,
          video_count: c.video_count
        })),
        encoding_mode: encodingMode,
        max_video_size_mb: maxMb,
        include_comments: includeComments,
        avoid_h265: avoidH265
      });
      onJobCreated(job);
    } catch (err) {
      submitError = err instanceof Error ? err.message : 'Could not start download job.';
    } finally {
      submitting = false;
    }
  }
</script>

<div class="wizard">
  <section class="card">
    <h1 class="section-h1">Find public Collections</h1>
    <p class="muted section-desc">
      Enter your TikTok profile URL to discover publicly visible Collections.
    </p>

    <form class="discover-form" onsubmit={runDiscover} autocomplete="off" novalidate>
      <div class="profile-field">
        <label class="profile-label" for="tiktok-archive-profile-url">
          TikTok profile URL
        </label>
        <p class="url-example" id="tiktok-url-example">
          Example: <code>https://www.tiktok.com/@username</code> — enter the profile link, not a video or Collection link.
        </p>
        <div class="discover-row">
          <ProfileUrlCombobox
            bind:value={profileUrl}
            profiles={recentProfiles}
            loading={loadingRecent}
            hasError={Boolean(discoverError)}
            errorId="discover-error-msg"
            onRemove={removeRecentProfile}
            onClearAll={clearRecentProfiles}
          />
          <button class="btn btn-primary discover-btn" type="submit" disabled={discovering}>
            {discovering ? 'Discovering...' : 'Discover'}
          </button>
        </div>
      </div>
    </form>

    <div class="sr-only" role="status" aria-live="polite">{discoveryStatus}</div>

    {#if discoverError}
      <div class="alert alert-error mt" id="discover-error-msg" role="alert">{discoverError}</div>
    {/if}
  </section>

  {#if discovery}
    <section class="card">
      <div class="col-head">
        <div>
          <h2>Select Collections for @{discovery.username}</h2>
          <p class="muted section-desc tabular">
            {selectedCollections.length} of {discovery.collections.length} selected · ~{totalSelectedVideos} videos total
          </p>
        </div>
        <div class="col-actions">
          <button class="btn btn-secondary" type="button" onclick={selectAll}>Select all</button>
          <button class="btn btn-ghost" type="button" onclick={deselectAll}>Deselect all</button>
        </div>
      </div>

      {#if showFavoritesWarning}
        <div class="alert alert-warn mb">{discovery.favorites_note}</div>
      {/if}

      {#each discovery.warnings as w}
        <div class="alert alert-warn mb">{w}</div>
      {/each}

      {#if discovery.collections.length > 0}
        <div class="top-download-bar">
          <span class="top-download-meta tabular">
            {selectedCollections.length} selected · ~{totalSelectedVideos} videos
          </span>
          <button
            class="btn btn-primary"
            type="button"
            disabled={submitting || selectedCollections.length === 0}
            onclick={launchDownload}
          >
            {submitting ? 'Starting job...' : `Download (${selectedCollections.length})`}
          </button>
        </div>

        {#if submitError}
          <div class="alert alert-error mb" role="alert">{submitError}</div>
        {/if}

        <fieldset class="bare-fieldset">
          <legend class="sr-only">Collections to download for @{discovery.username}</legend>
          <div class="collections-list">
            {#each discovery.collections as col (col.collection_id)}
              <label class="col-item" class:checked={selectedIds.has(col.collection_id)}>
                <input
                  type="checkbox"
                  checked={selectedIds.has(col.collection_id)}
                  onchange={() => toggleCollection(col.collection_id)}
                />
                <span class="col-info">
                  <span class="col-name">
                    {col.name}
                    {#if col.is_favorites}
                      <span class="badge fav-badge">Favorites</span>
                    {/if}
                  </span>
                  <span class="col-count tabular">{col.video_count} videos</span>
                </span>
              </label>
            {/each}
          </div>
        </fieldset>
      {/if}
    </section>

    {#if discovery.collections.length > 0}
      <section class="card">
        <h2>Video quality &amp; optional compression</h2>
        <p class="muted section-desc">
          By default, videos are saved without compression. Re-encoding only happens if you choose a compression profile or set a maximum file size.
        </p>

        <fieldset class="bare-fieldset">
          <legend class="sr-only">Video encoding and compression mode</legend>
          <div class="mode-grid">
            <label class="mode-card" class:selected={encodingMode === 'preserve_source'}>
              <input class="sr-only" type="radio" name="encoding" value="preserve_source" bind:group={encodingMode} />
              <strong>Original (Default)</strong>
              <span>No compression. Selects a sensible ~720p source when available and keeps streams intact.</span>
            </label>
            <label class="mode-card" class:selected={encodingMode === 'as_is'}>
              <input class="sr-only" type="radio" name="encoding" value="as_is" bind:group={encodingMode} />
              <strong>As is (Highest)</strong>
              <span>No compression. Downloads the highest available quality unless a max size forces encoding.</span>
            </label>
            <label class="mode-card" class:selected={encodingMode === 'normal'}>
              <input class="sr-only" type="radio" name="encoding" value="normal" bind:group={encodingMode} />
              <strong>Normal compression</strong>
              <span>Optional H.264 (up to 1080p) + AAC 128 kbps. Balanced visual quality and smaller size.</span>
            </label>
            <label class="mode-card" class:selected={encodingMode === 'aggressive'}>
              <input class="sr-only" type="radio" name="encoding" value="aggressive" bind:group={encodingMode} />
              <strong>Aggressive compression</strong>
              <span>Optional H.264 (up to 720p) + AAC 96 kbps. Maximum space savings with clear audio.</span>
            </label>
          </div>
        </fieldset>

        <div class="size-limit-box">
          <div class="field">
            <label for="maxSizeInput">
              Maximum size per individual video (optional, decimal MB: 1 MB = 1,000,000 bytes)
            </label>
            <div class="size-input-row">
              <input
                id="maxSizeInput"
                class="input"
                type="number"
                step="0.1"
                min="0.25"
                max="2048"
                placeholder="e.g. 9.8 (leave empty for no limit)"
                aria-invalid={maxSizeError ? 'true' : undefined}
                aria-describedby={['maxSizeHint', maxSizeError ? 'maxSizeError' : null].filter(Boolean).join(' ')}
                bind:value={maxSizeInput}
              />
              <span class="unit">MB</span>
            </div>
          </div>
          <p class="hint" id="maxSizeHint">
            When set, this becomes a hard per-video ceiling overriding the default mode. Oversized outputs are re-encoded with two-pass bitrate budgeting or reported as failed — never silently included.
          </p>
          {#if maxSizeError}
            <p class="alert alert-error mt-sm" id="maxSizeError" role="alert">{maxSizeError}</p>
          {/if}
        </div>

        <div class="size-limit-box">
          <div class="comments-option">
            <input
              id="avoidH265Toggle"
              type="checkbox"
              aria-describedby="avoidH265Hint"
              bind:checked={avoidH265}
            />
            <div class="comments-option-text">
              <label for="avoidH265Toggle"><strong>Avoid H.265 (maximum compatibility)</strong></label>
              <span class="hint" id="avoidH265Hint">
                Prefer broadly compatible video formats and convert H.265 videos to H.264 when necessary, so your offline archive can play on more browsers and devices. Can increase processing time and output file size.
              </span>
            </div>
          </div>
        </div>

        <div class="size-limit-box">
          <div class="comments-option">
            <input
              id="includeCommentsToggle"
              type="checkbox"
              aria-describedby="includeCommentsHint"
              bind:checked={includeComments}
            />
            <div class="comments-option-text">
              <label for="includeCommentsToggle"><strong>Archive text comments and replies</strong></label>
              <span class="hint" id="includeCommentsHint">
                Preserve publicly accessible text comments and replies alongside your videos. Image, GIF, and sticker attachments are omitted.
              </span>
            </div>
          </div>
        </div>
      </section>

      <section class="card review-card">
        <div class="review-summary">
          <div>
            <h2>Ready to download</h2>
            <p class="muted tabular">
              @{discovery.username} · {selectedCollections.length} Collection{selectedCollections.length === 1 ? '' : 's'} · ~{totalSelectedVideos} videos · {encodingLabel(encodingMode)}{avoidH265 ? ' · Avoid H.265' : ''}{includeComments ? ' · with text comments' : ' · no comments'}{maxSizeInput.trim() ? ` · max ${maxSizeInput.trim()} MB/video` : ''}
            </p>
          </div>
          <button
            class="btn btn-primary launch-btn"
            type="button"
            disabled={submitting || selectedCollections.length === 0}
            onclick={launchDownload}
          >
            {submitting ? 'Starting job...' : 'Download'}
          </button>
        </div>
        <p class="hint mt-sm">
          Downloads run asynchronously on the server. You can close your browser and come back later.
        </p>
        {#if submitError}
          <div class="alert alert-error mt" role="alert">{submitError}</div>
        {/if}
      </section>
    {/if}
  {/if}
</div>

<style>
  .wizard {
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
  }

  .section-h1, h2 {
    margin: 0;
    font-size: 1.18rem;
    letter-spacing: -0.015em;
  }

  .bare-fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
  }

  .fav-badge {
    background: var(--bg-elev);
    color: var(--accent-text);
    border: 1px solid var(--accent);
  }

  .section-desc {
    margin: 0.25rem 0 1rem;
    font-size: 0.9rem;
  }

  .mt { margin-top: 0.9rem; }
  .mt-sm { margin-top: 0.65rem; }
  .mb { margin-bottom: 0.85rem; }

  .profile-field {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .profile-label {
    font-size: 0.9rem;
    font-weight: 600;
    color: var(--text);
  }

  .url-example {
    margin: 0 0 0.25rem;
    font-size: 0.84rem;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .url-example code {
    font-family: var(--font-mono);
    font-size: 0.82rem;
    color: var(--text);
    background: var(--bg-elev-2);
    padding: 0.1rem 0.38rem;
    border-radius: 5px;
    border: 1px solid var(--border);
  }

  .discover-row {
    display: flex;
    gap: 0.65rem;
  }

  .discover-btn {
    flex-shrink: 0;
  }

  .col-head {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: flex-start;
    gap: 0.75rem;
    margin-bottom: 0.5rem;
  }

  .col-actions {
    display: flex;
    gap: 0.5rem;
  }

  .top-download-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.72rem 0.95rem;
    margin-bottom: 0.85rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
  }

  .top-download-meta {
    font-size: 0.88rem;
    color: var(--text-muted);
  }

  .collections-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(230px, 100%), 1fr));
    gap: 0.65rem;
  }

  .col-item {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.8rem 0.95rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-control);
    background: var(--bg-elev-2);
    cursor: pointer;
    transition: border-color 120ms ease, background 120ms ease;
  }

  .col-item:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .col-item.checked {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .col-item input[type='checkbox'] {
    accent-color: var(--accent);
    width: 17px;
    height: 17px;
    flex-shrink: 0;
  }

  .col-info {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
  }

  .col-name {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-weight: 560;
    font-size: 0.94rem;
    word-break: break-word;
  }

  .col-count {
    font-size: 0.8rem;
    color: var(--text-muted);
  }

  .mode-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0.75rem;
  }

  .mode-card {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 1rem;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-control);
    background: var(--bg-elev-2);
    cursor: pointer;
    font-size: 0.86rem;
    line-height: 1.4;
    color: var(--text-muted);
    position: relative;
  }

  .mode-card strong {
    color: var(--text);
    font-size: 0.98rem;
  }

  .mode-card:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .mode-card.selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .size-limit-box {
    margin-top: 1.15rem;
    padding-top: 1.15rem;
    border-top: 1px solid var(--border);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    font-size: 0.88rem;
    font-weight: 540;
  }

  .size-input-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    max-width: 340px;
  }

  .unit {
    font-weight: 600;
    color: var(--text-muted);
  }

  .hint {
    margin: 0.45rem 0 0;
    font-size: 0.82rem;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .review-summary {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
  }

  .review-summary p {
    margin: 0.25rem 0 0;
    font-size: 0.92rem;
  }

  .launch-btn {
    padding: 0.75rem 1.8rem;
    font-size: 0.98rem;
  }

  .comments-option {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    cursor: pointer;
  }
  .comments-option input[type='checkbox'] {
    accent-color: var(--accent);
    width: 18px;
    height: 18px;
    margin-top: 0.15rem;
    flex-shrink: 0;
  }
  .comments-option-text {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }
  .comments-option-text strong {
    font-size: 0.96rem;
    color: var(--text);
  }
  .comments-option-text .hint {
    margin: 0;
  }

  @media (max-width: 720px) {
    .discover-row { flex-direction: column; }
    .mode-grid { grid-template-columns: 1fr; }
  }
</style>
