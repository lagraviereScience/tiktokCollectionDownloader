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

  async function remove(e: MouseEvent, id: string) {
    e.stopPropagation();
    if (!confirm('Delete this job and its archive permanently?')) return;
    await api.deleteJob(id);
    await load();
  }
</script>

<section class="card">
  <div class="head">
    <h2>Previous archives</h2>
    <button class="btn btn-ghost" type="button" onclick={load}>Refresh</button>
  </div>

  {#if loading}
    <p class="muted">Loading history...</p>
  {:else if error}
    <div class="alert alert-error">{error}</div>
  {:else if jobs.length === 0}
    <p class="muted">You haven't launched any archive jobs yet.</p>
  {:else}
    <div class="list">
      {#each jobs as job (job.id)}
        <div class="row" role="button" tabindex="0" onclick={() => onSelectJob(job.id)} onkeydown={(e) => e.key === 'Enter' && onSelectJob(job.id)}>
          <div class="info">
            <div class="title">
              <strong>@{job.profile_username}</strong>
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
            {#if job.archive_ready && job.archive_validated && !isArchiveExpired(job)}
              <a class="btn btn-primary" href={`/api/jobs/${encodeURIComponent(job.id)}/archive`} onclick={(e) => e.stopPropagation()} download>
                ZIP
              </a>
            {/if}
            <button class="btn btn-danger" type="button" onclick={(e) => remove(e, job.id)}>Delete</button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 1rem;
  }
  h2 { margin: 0; font-size: 1.2rem; }
  .list { display: flex; flex-direction: column; gap: 0.65rem; }
  .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    padding: 0.9rem 1rem;
    border-radius: var(--radius-md);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    cursor: pointer;
    transition: border-color 120ms ease;
  }
  .row:hover { border-color: var(--accent); }
  .title { display: flex; align-items: center; gap: 0.55rem; }
  .meta { margin-top: 0.25rem; font-size: 0.84rem; color: var(--text-muted); }
  .row-actions { display: flex; gap: 0.45rem; }
</style>
