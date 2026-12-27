<script lang="ts">
  import type { RecentProfile } from '../lib/types';

  let {
    value = $bindable(''),
    profiles = [],
    loading = false,
    hasError = false,
    errorId = undefined,
    onRemove,
    onClearAll,
  }: {
    value: string;
    profiles: RecentProfile[];
    loading?: boolean;
    hasError?: boolean;
    errorId?: string;
    onRemove: (id: string) => void | Promise<void>;
    onClearAll: () => void | Promise<void>;
  } = $props();

  const inputId = 'tiktok-archive-profile-url';
  const exampleId = 'tiktok-url-example';
  const listboxId = 'recent-profiles-listbox';

  let open = $state(false);
  let activeIndex = $state(-1);
  let confirmingClear = $state(false);
  let inputEl = $state<HTMLInputElement | null>(null);
  let wrapEl = $state<HTMLDivElement | null>(null);
  let statusAnnouncement = $state('');

  const filtered = $derived.by(() => {
    const q = value.trim().toLowerCase();
    if (!q) return profiles;
    return profiles.filter((p) => {
      const url = p.profile_url.toLowerCase();
      const uname = p.username.toLowerCase();
      const atUname = `@${uname}`;
      const dname = (p.display_name || '').toLowerCase();
      return url.includes(q) || uname.includes(q) || atUname.includes(q) || dname.includes(q);
    });
  });

  const showPopup = $derived(open && filtered.length > 0);
  const activeOptionId = $derived(
    showPopup && activeIndex >= 0 && activeIndex < filtered.length
      ? `recent-profile-opt-${filtered[activeIndex].id}`
      : undefined
  );
  const describedBy = $derived(
    [exampleId, hasError && errorId ? errorId : null].filter(Boolean).join(' ')
  );

  // Keep activeIndex in bounds whenever filtered list changes
  $effect(() => {
    const len = filtered.length;
    if (len === 0) {
      activeIndex = -1;
    } else if (activeIndex >= len) {
      activeIndex = len - 1;
    }
  });

  // Auto-scroll active option into view for aria-activedescendant navigation (WAI-ARIA APG)
  $effect(() => {
    const id = activeOptionId;
    if (!id) return;
    const el = document.getElementById(id);
    el?.scrollIntoView({ block: 'nearest' });
  });

  // Polite announcement only when popup state or match count changes meaningfully
  $effect(() => {
    if (!open || profiles.length === 0) {
      statusAnnouncement = '';
      return;
    }
    if (filtered.length === 0) {
      statusAnnouncement = 'No saved profiles match. You can submit this new TikTok profile URL.';
    } else if (activeIndex >= 0 && activeIndex < filtered.length) {
      const cur = filtered[activeIndex];
      statusAnnouncement = `${activeIndex + 1} of ${filtered.length}: @${cur.username}`;
    } else {
      statusAnnouncement = `${filtered.length} recently used profile${filtered.length === 1 ? '' : 's'} available. Use Up and Down arrow keys to browse.`;
    }
  });

  function openList() {
    confirmingClear = false;
    if (profiles.length > 0) {
      open = true;
    }
  }

  function closeList() {
    open = false;
    activeIndex = -1;
    confirmingClear = false;
  }

  function selectProfile(profile: RecentProfile) {
    value = profile.profile_url;
    closeList();
    statusAnnouncement = `Selected @${profile.username}. Press Enter or click Discover to load Collections.`;
    inputEl?.focus();
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      if (filtered.length === 0) return;
      e.preventDefault();
      if (!open) {
        open = true;
        activeIndex = 0;
      } else {
        activeIndex = (activeIndex + 1) % filtered.length;
      }
      return;
    }
    if (e.key === 'ArrowUp') {
      if (filtered.length === 0) return;
      e.preventDefault();
      if (!open) {
        open = true;
        activeIndex = filtered.length - 1;
      } else {
        activeIndex = activeIndex <= 0 ? filtered.length - 1 : activeIndex - 1;
      }
      return;
    }
    if (e.key === 'Enter' && showPopup && activeIndex >= 0 && activeIndex < filtered.length) {
      // APG: accept highlighted option without triggering form submit / discovery.
      e.preventDefault();
      selectProfile(filtered[activeIndex]);
      return;
    }
    if (e.key === 'Escape' && open) {
      e.preventDefault();
      e.stopPropagation();
      closeList();
      return;
    }
    if (e.key === 'Tab') {
      closeList();
    }
  }

  function handleFocusOut(e: FocusEvent) {
    const next = e.relatedTarget as Node | null;
    if (wrapEl && next && wrapEl.contains(next)) return;
    closeList();
  }

  async function handleRemove(id: string, username: string) {
    await onRemove(id);
    statusAnnouncement = `Removed @${username} from recently used profiles.`;
    if (profiles.length <= 1) {
      closeList();
    }
    inputEl?.focus();
  }

  async function handleClearConfirm() {
    if (!confirmingClear) {
      confirmingClear = true;
      return;
    }
    await onClearAll();
    statusAnnouncement = 'Cleared recently used profiles.';
    closeList();
    inputEl?.focus();
  }
</script>

<div class="combobox-wrap" bind:this={wrapEl} onfocusout={handleFocusOut}>
  <input
    bind:this={inputEl}
    id={inputId}
    name={inputId}
    class="input combobox-input"
    class:has-error={hasError}
    type="url"
    inputmode="url"
    role="combobox"
    aria-autocomplete="list"
    aria-haspopup="listbox"
    aria-expanded={showPopup ? 'true' : 'false'}
    aria-controls={showPopup ? listboxId : undefined}
    aria-activedescendant={activeOptionId}
    aria-invalid={hasError ? 'true' : undefined}
    aria-describedby={describedBy}
    autocomplete="off"
    autocorrect="off"
    autocapitalize="none"
    spellcheck="false"
    data-lpignore="true"
    data-1p-ignore="true"
    data-form-type="other"
    bind:value
    placeholder="https://www.tiktok.com/@username"
    required
    onfocus={openList}
    onclick={openList}
    oninput={() => { open = profiles.length > 0; activeIndex = -1; confirmingClear = false; }}
    onkeydown={handleKeyDown}
  />

  {#if loading && profiles.length === 0}
    <span class="sr-only" role="status">Loading recently used profiles...</span>
  {/if}

  <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {statusAnnouncement}
  </div>

  {#if showPopup}
    <div class="suggestions-panel" aria-label="Recently used TikTok profiles">
      <div class="suggestions-head">
        <span class="suggestions-heading" id="recent-profiles-heading">Recently used profiles</span>
        <button
          type="button"
          class="clear-history-btn"
          class:confirming={confirmingClear}
          onmousedown={(e) => e.preventDefault()}
          onclick={handleClearConfirm}
        >
          {confirmingClear ? 'Confirm clear all' : 'Clear history'}
        </button>
      </div>

      <div
        id={listboxId}
        role="listbox"
        aria-labelledby="recent-profiles-heading"
        class="suggestions-list"
      >
        {#each filtered as profile, idx (profile.id)}
          <div class="suggestion-row" class:is-active={idx === activeIndex}>
            <div
              id={`recent-profile-opt-${profile.id}`}
              role="option"
              aria-selected={idx === activeIndex ? 'true' : 'false'}
              tabindex="-1"
              class="suggestion-option"
              onmousedown={(e) => e.preventDefault()}
              onclick={() => selectProfile(profile)}
              onmouseenter={() => { activeIndex = idx; }}
            >
              <span class="suggestion-primary">
                <strong class="suggestion-handle">@{profile.username}</strong>
                {#if profile.display_name && profile.display_name.toLowerCase() !== profile.username.toLowerCase()}
                  <span class="suggestion-display">{profile.display_name}</span>
                {/if}
              </span>
              <span class="suggestion-url">{profile.profile_url}</span>
            </div>

            <button
              type="button"
              class="remove-suggestion-btn"
              aria-label={`Remove @${profile.username} from recent profiles`}
              title={`Remove @${profile.username}`}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => handleRemove(profile.id, profile.username)}
            >
              <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <line x1="18" y1="6" x2="6" y2="18" />
                <line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            </button>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .combobox-wrap {
    position: relative;
    flex: 1;
    min-width: 0;
  }

  .combobox-input.has-error {
    border-color: var(--danger-text);
  }

  .suggestions-panel {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    z-index: 35;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong, var(--border));
    background: var(--bg-elev);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .suggestions-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.5rem 0.7rem 0.5rem 0.85rem;
    border-bottom: 1px solid var(--border);
    background: var(--bg-elev-2);
  }

  .suggestions-heading {
    font-size: 0.74rem;
    font-weight: 660;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .clear-history-btn {
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.76rem;
    font-weight: 560;
    padding: 0.25rem 0.5rem;
    min-height: 28px;
    border-radius: 6px;
    cursor: pointer;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
  }
  .clear-history-btn:hover {
    background: var(--bg-elev-hover);
    color: var(--text);
  }
  .clear-history-btn.confirming {
    background: var(--danger-bg);
    color: var(--danger-text);
    border-color: var(--danger-text);
  }
  .clear-history-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .suggestions-list {
    max-height: 276px;
    overflow-y: auto;
    padding: 0.3rem;
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .suggestion-row {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    transition: background 110ms ease, border-color 110ms ease;
  }

  .suggestion-row:hover,
  .suggestion-row.is-active {
    background: var(--accent-soft);
    border-color: var(--accent);
  }

  .suggestion-option {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.12rem;
    padding: 0.55rem 0.65rem;
    cursor: pointer;
  }

  .suggestion-primary {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 0.45rem;
    min-width: 0;
  }

  .suggestion-handle {
    font-size: 0.92rem;
    color: var(--text);
  }

  .suggestion-display {
    font-size: 0.8rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .suggestion-url {
    font-size: 0.78rem;
    color: var(--text-muted);
    font-family: var(--font-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .remove-suggestion-btn {
    flex-shrink: 0;
    display: inline-grid;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-right: 0.3rem;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition: background 120ms ease, color 120ms ease;
  }
  .remove-suggestion-btn:hover {
    background: var(--danger-bg);
    color: var(--danger-text);
  }
  .remove-suggestion-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
