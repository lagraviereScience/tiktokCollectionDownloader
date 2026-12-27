<script lang="ts">
  import { api } from '../lib/api';
  import { formatBytes, formatDate, formatTimeRemaining, isArchiveExpired, isTerminalStatus, statusBadgeClass, statusLabel } from '../lib/format';
  import type { JobSummary } from '../lib/types';

  let { onSelectJob }: { onSelectJob: (id: string) => void } = $props();

  let jobs = $state<JobSummary[]>([]);
  let loading = $state(true);
  let error = $state('');

  async function load() {
    try {
      jobs = await api.listJobs();
      error = '';
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to load job history.';
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    load();
  });

  let actionError = $state('');

  async function remove(id: string, username: string) {
    actionError = '';
    if (!confirm(`Delete the archive job for @${username} and its files permanently?`)) return;
    try {
      await api.deleteJob(id);
      await load();
    } catch (err) {
      actionError = err instanceof Error ? err.message : 'Failed to delete job.';
    }
  }
</script>

<section class="card">
  <div class="head">
    <h1>Previous archives</h1>
    <button class="btn btn-ghost" type="button" onclick={load}>Refresh</button>
  </div>

  {#if actionError}
    <div class="alert alert-error mb" role="alert">{actionError}</div>
  {/if}

  {#if loading}
    <p class="muted" role="status" aria-live="polite">Loading history...</p>
  {:else if error}
    <div class="alert alert-error" role="alert">{error}</div>
  {:else if jobs.length === 0}
    <p class="muted">You haven't launched any archive jobs yet.</p>
  {:else}
    <ul class="list">
      {#each jobs as job (job.id)}
        <li>
          <article class="row">
            <div class="info">
              <div class="title">
                <button
                  type="button"
                  class="row-title-btn"
                  onclick={() => onSelectJob(job.id)}
                  aria-label={`View details for @${job.profile_username}, ${statusLabel(job.status)}`}
                >
                  @{job.profile_username}
                </button>
                <span class={`badge ${statusBadgeClass(job.status)}`}>{statusLabel(job.status)}</span>
                {#if isArchiveExpired(job)}
                  <span class="badge badge-neutral">Expired</span>
                {/if}
              </div>
              <div class="meta tabular">
                {formatDate(job.created_at)}
                {#if !isTerminalStatus(job.status)}
                  · {Math.min(99, Math.round(job.overall_progress || 0))}%
                {/if}
                · {job.total_collections} collection{job.total_collections === 1 ? '' : 's'} · {job.completed_videos}/{job.total_videos} videos
                {#if job.include_comments}
                  · {job.total_text_comments.toLocaleString()} comment{job.total_text_comments === 1 ? '' : 's'}
                  {#if job.comments_partial_videos > 0}
                    ({job.comments_partial_videos} partial)
                  {/if}
                {:else}
                  · no comments
                {/if}
                {#if job.avoid_h265}
                  · H.264 compat
                {/if}
                {#if job.failed_videos > 0}
                  · {job.failed_videos} failed
                {/if}
                {#if job.archive_size_bytes}
                  · {formatBytes(job.archive_size_bytes)}
                {/if}
                {#if job.archive_ready && !isArchiveExpired(job) && job.artifacts_expire_at}
                  · {formatTimeRemaining(job.artifacts_expire_at)}
                {/if}
              </div>
            </div>
            <div class="row-actions">
              <button
                class="btn btn-secondary"
                type="button"
                onclick={() => onSelectJob(job.id)}
                aria-label={`Open job details for @${job.profile_username}`}
              >
                Details
              </button>
              {#if job.archive_ready && job.archive_validated && !isArchiveExpired(job)}
                <a
                  class="btn btn-primary"
                  href={`/api/jobs/${encodeURIComponent(job.id)}/archive`}
                  aria-label={`Download ZIP archive for @${job.profile_username} (${formatBytes(job.archive_size_bytes)})`}
                  download
                >
                  ZIP
                </a>
              {/if}
              <button
                class="btn btn-danger"
                type="button"
                aria-label={`Delete archive job for @${job.profile_username}`}
                onclick={() => remove(job.id, job.profile_username)}
              >
                Delete
              </button>
            </div>
          </article>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 1rem;
  }
  h1 { margin: 0; font-size: 1.25rem; }
  .mb { margin-bottom: 0.85rem; }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    padding: 0.9rem 1rem;
    border-radius: var(--radius-md);
    background: var(--bg-elev-2);
    border: 1px solid var(--border-control);
    transition: border-color 120ms ease;
  }
  .row:hover { border-color: var(--accent); }
  .info { min-width: 0; flex: 1; }
  .title { display: flex; flex-wrap: wrap; align-items: center; gap: 0.45rem 0.55rem; }
  .row-title-btn {
    border: 0;
    background: transparent;
    padding: 0.15rem 0.25rem;
    margin-left: -0.25rem;
    border-radius: 5px;
    font: inherit;
    font-size: 1rem;
    font-weight: 660;
    color: var(--text);
    cursor: pointer;
    text-align: left;
    word-break: break-word;
  }
  .row-title-btn:hover { color: var(--accent-text); text-decoration: underline; text-underline-offset: 2px; }
  .row-title-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .meta { margin-top: 0.25rem; font-size: 0.84rem; color: var(--text-muted); line-height: 1.45; }
  .row-actions { display: flex; flex-wrap: wrap; gap: 0.45rem; }
</style>
