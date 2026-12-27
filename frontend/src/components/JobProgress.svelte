<script lang="ts">
  import { api, ApiError } from '../lib/api';
  import { encodingLabel, formatBytes, formatDate, formatTimeRemaining, isArchiveExpired, isTerminalStatus, statusBadgeClass, statusLabel } from '../lib/format';
  import type { JobDetail } from '../lib/types';
  import MinerProgress from './MinerProgress.svelte';

  let { jobId, onBack, onDeleted }: { jobId: string; onBack: () => void; onDeleted: () => void } = $props();

  let detail = $state<JobDetail | null>(null);
  let error = $state('');
  let actionError = $state('');
  let loading = $state(true);
  let lastAnnouncedStatus = $state('');
  let stageAnnouncement = $state('');

  const isArchiveFullyReady = $derived(
    Boolean(
      detail &&
        detail.archive_ready &&
        detail.archive_validated &&
        (detail.status === 'completed' || detail.status === 'completed_with_warnings')
    )
  );
  const isPackingOrValidating = $derived(
    Boolean(detail && (detail.status === 'packaging' || detail.status === 'validating'))
  );
  const overallPercent = $derived.by(() => {
    if (!detail) return 0;
    if (isArchiveFullyReady) return 100;
    const raw = Number.isFinite(detail.overall_progress) ? detail.overall_progress : 0;
    return Math.max(0, Math.min(99, raw));
  });
  const displayPercent = $derived(
    isArchiveFullyReady ? 100 : Math.min(99, Math.round(overallPercent))
  );
  const videoPercent = $derived(
    detail ? Math.max(0, Math.min(100, Math.round(detail.video_progress || 0))) : 0
  );
  const commentPercent = $derived(
    detail ? Math.max(0, Math.min(100, Math.round(detail.comment_progress || 0))) : 0
  );
  const packagingPercent = $derived(
    detail ? Math.max(0, Math.min(100, Math.round(detail.packaging_progress || 0))) : 0
  );

  let stopPolling: (() => void) | null = null;
  let notFound = $state(false);

  async function refresh() {
    try {
      detail = await api.getJob(jobId);
      error = '';
      notFound = false;
      if (detail && isTerminalStatus(detail.status) && stopPolling) {
        stopPolling();
      }
    } catch (err) {
      if (err instanceof ApiError && (err.status === 404 || err.status === 401 || err.status === 403)) {
        notFound = err.status === 404;
        error =
          err.status === 404
            ? 'This job no longer exists or was deleted.'
            : err.message;
        if (stopPolling) stopPolling();
      } else {
        error = err instanceof Error ? err.message : 'Failed to load job status.';
      }
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const id = jobId;
    loading = true;
    notFound = false;
    let stopped = false;

    const es = new EventSource(`/api/jobs/${encodeURIComponent(id)}/events`);
    let poll: ReturnType<typeof setInterval> | null = null;

    const cleanup = () => {
      if (stopped) return;
      stopped = true;
      if (poll !== null) {
        clearInterval(poll);
        poll = null;
      }
      es.close();
    };
    stopPolling = cleanup;

    es.addEventListener('progress', () => {
      if (!stopped) refresh();
    });
    es.onerror = () => {
      // Avoid tight reconnect storms if job was deleted or auth expired
      if (notFound || (detail && isTerminalStatus(detail.status))) {
        cleanup();
      }
    };

    refresh();

    poll = setInterval(() => {
      if (stopped) return;
      if (detail && isTerminalStatus(detail.status)) {
        cleanup();
      } else {
        refresh();
      }
    }, 4000);

    return () => {
      cleanup();
      stopPolling = null;
    };
  });

  // Announce only major stage transitions (never every percentage update) to screen readers.
  $effect(() => {
    const st = detail?.status;
    if (!st || st === lastAnnouncedStatus) return;
    lastAnnouncedStatus = st;
    if (st === 'completed') {
      stageAnnouncement = 'Archive complete and validated. Ready to download ZIP.';
    } else if (st === 'completed_with_warnings') {
      stageAnnouncement = 'Archive complete with warnings and validated. Ready to download ZIP.';
    } else if (st === 'failed') {
      stageAnnouncement = 'Download job failed.';
    } else if (st === 'cancelled') {
      stageAnnouncement = 'Download job cancelled.';
    } else {
      stageAnnouncement = `Stage changed to ${statusLabel(st)}.`;
    }
  });

  async function cancel() {
    if (!detail) return;
    actionError = '';
    try {
      await api.cancelJob(detail.id);
      await refresh();
    } catch (err) {
      actionError = err instanceof Error ? err.message : 'Could not cancel job.';
    }
  }

  async function remove() {
    if (!detail) return;
    actionError = '';
    if (!confirm('Delete this job and its archived ZIP file permanently?')) return;
    try {
      await api.deleteJob(detail.id);
      onDeleted();
    } catch (err) {
      actionError = err instanceof Error ? err.message : 'Could not delete job.';
    }
  }
</script>

<div class="job-view">
  <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">{stageAnnouncement}</div>
  <div class="top-nav">
    <button class="btn btn-ghost" type="button" onclick={onBack}>
      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
        <path d="m15 18-6-6 6-6" />
      </svg>
      Back
    </button>
  </div>

  {#if loading}
    <div class="card muted" role="status" aria-live="polite">Loading job details...</div>
  {:else if error}
    <div class="alert alert-error" role="alert">{error}</div>
  {:else if detail}
    <section class="card">
      <div class="head">
        <div>
          <div class="title-row">
            <h1>@{detail.profile_username}</h1>
            <span class={`badge ${statusBadgeClass(detail.status)}`}>{statusLabel(detail.status)}</span>
            {#if isArchiveExpired(detail)}
              <span class="badge badge-neutral">Archive expired</span>
            {/if}
          </div>
          <p class="muted sub">
            Started {formatDate(detail.created_at)} · {encodingLabel(detail.encoding_mode)}
            {#if detail.avoid_h265}
              · H.264 compat
            {/if}
            {#if detail.max_video_size_bytes}
              · max {formatBytes(detail.max_video_size_bytes)}/video
            {/if}
            {#if detail.finished_at}
              · Finished {formatDate(detail.finished_at)}
            {/if}
          </p>
        </div>

        <div class="actions">
          {#if isArchiveFullyReady && !isArchiveExpired(detail)}
            <a class="btn btn-primary" href={`/api/jobs/${encodeURIComponent(detail.id)}/archive`} download>
              Download ZIP ({formatBytes(detail.archive_size_bytes)})
            </a>
          {/if}
          {#if !isTerminalStatus(detail.status)}
            <button class="btn btn-secondary" type="button" onclick={cancel}>Cancel</button>
          {/if}
          <button class="btn btn-danger" type="button" onclick={remove}>Delete</button>
        </div>
      </div>

      {#if actionError}
        <div class="alert alert-error mt" role="alert">{actionError}</div>
      {/if}

      {#if isArchiveExpired(detail)}
        <div class="alert alert-warn mt">
          Your archive expired and was automatically deleted after 24 hours. Create a new download to access these videos again.
        </div>
      {:else if detail.archive_ready && detail.artifacts_expire_at}
        <div class="alert alert-ok mt tabular">
          Available until {formatDate(detail.artifacts_expire_at)} ({formatTimeRemaining(detail.artifacts_expire_at)}). All downloaded files and the ZIP archive are automatically deleted 24 hours after completion.
        </div>
      {/if}

      {#if detail.status === 'packaging'}
        <div class="bg-notice packaging-notice mt" role="status">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" />
            <path d="m3.3 7 8.7 5 8.7-5" />
            <path d="M12 22V12" />
          </svg>
          <span>
            {#if detail.include_comments}
              <strong>Videos and comments are ready!</strong> We're now packing everything into your ZIP archive ({packagingPercent}%). You can leave this page while we finish.
            {:else}
              <strong>All videos are ready!</strong> We're now preparing your ZIP archive ({packagingPercent}%). You can leave this page while we finish packaging everything.
            {/if}
          </span>
        </div>
      {:else if detail.status === 'validating'}
        <div class="bg-notice packaging-notice mt" role="status">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
            <path d="m9 12 2 2 4-4" />
          </svg>
          <span>
            <strong>Validating ZIP archive integrity...</strong> Checking manifest, videos, comments, and archive structure before unlocking download.
          </span>
        </div>
      {:else if isArchiveFullyReady && !isArchiveExpired(detail)}
        <div class="bg-notice mt" role="status">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M22 11.08V12a10 10 0 1 1-5.93-9.14" />
            <polyline points="22 4 12 14.01 9 11.01" />
          </svg>
          <span>
            <strong>Your archive is ready!</strong> Your Collections are validated and safely packaged.
          </span>
        </div>
      {:else if !isTerminalStatus(detail.status)}
        <div class="bg-notice mt" role="status">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M22 11.08V12a10 10 0 1 1-5.93-9.14" />
            <polyline points="22 4 12 14.01 9 11.01" />
          </svg>
          <span>
            You're all set! Your download will continue in the background. You can safely close this tab or your browser and come back later to retrieve your ZIP archive.
          </span>
        </div>
      {/if}

      <MinerProgress
        percent={overallPercent}
        status={detail.status}
        encodingMode={detail.encoding_mode}
        completedVideos={detail.completed_videos}
        jobKey={detail.id}
      />

      <p class="stage">
        {detail.status === 'validating'
          ? 'Validating ZIP archive integrity...'
          : detail.stage_message}
      </p>

      <div
        class="progress-track"
        role="progressbar"
        aria-label={isPackingOrValidating ? 'Packaging and validating ZIP archive' : 'Overall archive progress'}
        aria-valuenow={displayPercent}
        aria-valuetext={`${displayPercent}% — ${statusLabel(detail.status)}`}
        aria-valuemin="0"
        aria-valuemax="100"
      >
        <div
          class="progress-fill"
          class:is-packaging={isPackingOrValidating}
          class:is-done={detail.status === 'completed' && isArchiveFullyReady}
          class:is-warn={detail.status === 'completed_with_warnings' && isArchiveFullyReady}
          style={`width: ${displayPercent}%`}
        ></div>
      </div>

      <div class="stats tabular">
        <div>
          <span class="label">Overall progress</span>
          <strong>{displayPercent}%</strong>
        </div>
        <div><span class="label">Completed</span><strong>{detail.completed_videos} / {detail.total_videos}</strong></div>
        <div><span class="label">Failed</span><strong>{detail.failed_videos}</strong></div>
        <div><span class="label">Archive size</span><strong>{formatBytes(detail.archive_size_bytes)}</strong></div>
      </div>

      <div class="workstream-strip tabular" aria-label="Progress breakdown by stage">
        <span class="ws-chip">Videos: <strong>{videoPercent}%</strong></span>
        {#if detail.include_comments}
          <span class="ws-chip">Comments: <strong>{commentPercent}%</strong></span>
        {/if}
        <span class="ws-chip">ZIP archive: <strong>{packagingPercent}%</strong></span>
      </div>

      {#if detail.pipeline && !isTerminalStatus(detail.status)}
        <div class="pipeline-strip tabular">
          <span class="pipe-pill">Queued download: <strong>{detail.pipeline.queued_download}</strong></span>
          <span class="pipe-pill pipe-active">Downloading: <strong>{detail.pipeline.downloading}</strong></span>
          <span class="pipe-pill">Queued compression: <strong>{detail.pipeline.queued_compression}</strong></span>
          <span class="pipe-pill pipe-active">Compressing: <strong>{detail.pipeline.encoding}</strong></span>
          {#if detail.include_comments}
            <span class="pipe-pill">Comments queued: <strong>{detail.pipeline.comments_pending}</strong></span>
            <span class="pipe-pill pipe-active">Fetching comments: <strong>{detail.pipeline.comments_fetching}</strong></span>
          {/if}
        </div>
      {/if}

      {#if detail.include_comments}
        <div class="comments-summary-box tabular">
          <div class="comments-summary-title">Text comments &amp; replies</div>
          <div class="comments-summary-grid">
            <span><strong>{detail.total_text_comments.toLocaleString()}</strong> text comments kept</span>
            <span><strong>{detail.total_replies_retrieved.toLocaleString()}</strong> replies</span>
            <span><strong>{detail.comments_complete_videos}</strong> complete</span>
            {#if detail.comments_partial_videos > 0}
              <span class="warn-txt"><strong>{detail.comments_partial_videos}</strong> partial</span>
            {/if}
            {#if detail.comments_unavailable_videos > 0}
              <span><strong>{detail.comments_unavailable_videos}</strong> unavailable/disabled</span>
            {/if}
            {#if detail.comments_failed_videos > 0}
              <span class="err-txt"><strong>{detail.comments_failed_videos}</strong> failed</span>
            {/if}
          </div>
        </div>
      {:else}
        <div class="comments-summary-box muted">
          Comment archiving was disabled for this job.
        </div>
      {/if}

      {#if detail.current_collection || detail.current_video}
        <div class="current-box">
          {#if detail.current_collection}
            <div><span class="muted">Collection:</span> {detail.current_collection}</div>
          {/if}
          {#if detail.current_video}
            <div class="truncate"><span class="muted">Current video:</span> {detail.current_video}</div>
          {/if}
        </div>
      {/if}

      {#if detail.error_summary}
        <div class={`alert ${detail.archive_ready ? 'alert-warn' : 'alert-error'} mt`} role={detail.archive_ready ? 'status' : 'alert'}>
          {detail.error_summary}
        </div>
      {/if}
    </section>

    <section class="card">
      <h3>Collections ({detail.collections.length})</h3>
      <div class="col-rows">
        {#each detail.collections as col (col.id)}
          <div class="col-row">
            <div>
              <strong>{col.name}</strong>
              <span class="muted tabular"> · {col.discovered_video_count || col.reported_video_count} videos</span>
            </div>
            <span class="badge badge-neutral">{col.status}</span>
          </div>
        {/each}
      </div>
    </section>

    {#if detail.failures.length > 0}
      <section class="card">
        <h3>Failed or skipped videos ({detail.failures.length})</h3>
        <div class="failures">
          {#each detail.failures as f}
            <div class="failure-row">
              <div>
                <strong>{f.title}</strong>
                <span class="muted"> ({f.collection_name})</span>
              </div>
              <div class="failure-msg">{f.error_message}</div>
            </div>
          {/each}
        </div>
      </section>
    {/if}
  {/if}
</div>

<style>
  .job-view { display: flex; flex-direction: column; gap: 1.15rem; }
  .top-nav { margin-bottom: -0.4rem; }
  .head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 1rem; }
  .title-row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.45rem 0.65rem; }
  h1 { margin: 0; font-size: 1.35rem; word-break: break-word; }
  h2, h3 { margin: 0 0 0.85rem; font-size: 1.02rem; }
  .sub { margin: 0.25rem 0 0; font-size: 0.88rem; }
  .actions { display: flex; flex-wrap: wrap; gap: 0.5rem; }
  .stage { margin: 1.15rem 0 0.65rem; font-size: 0.94rem; }
  .mt { margin-top: 1rem; }

  .bg-notice {
    display: flex;
    align-items: flex-start;
    gap: 0.65rem;
    padding: 0.85rem 1rem;
    border-radius: var(--radius-sm);
    background: var(--ok-bg);
    color: var(--ok-text);
    border: 1px solid rgba(52, 199, 134, 0.35);
    font-size: 0.92rem;
    line-height: 1.48;
  }
  :global(html[data-theme='light']) .bg-notice {
    border-color: rgba(21, 128, 61, 0.25);
  }
  .bg-notice svg {
    flex-shrink: 0;
    margin-top: 0.1rem;
  }

  .progress-track {
    width: 100%;
    height: 12px;
    border-radius: 999px;
    background: var(--bg-elev-2);
    overflow: hidden;
  }
  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 260ms ease, background 260ms ease;
    border-radius: 999px;
  }
  .progress-fill.is-packaging {
    background: repeating-linear-gradient(
      45deg,
      #51b98b 0px,
      #51b98b 12px,
      #7ad8a9 12px,
      #7ad8a9 24px
    );
    background-size: 34px 34px;
    animation: zip-stripes 0.9s linear infinite;
  }
  .progress-fill.is-done {
    background: #3fb984;
  }
  .progress-fill.is-warn {
    background: #f5b342;
  }
  @keyframes zip-stripes {
    from { background-position: 0 0; }
    to { background-position: 34px 0; }
  }
  @media (prefers-reduced-motion: reduce) {
    .progress-fill { transition: none; }
    .progress-fill.is-packaging { animation: none; }
  }

  .stats {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 0.85rem;
    margin-top: 1.1rem;
  }
  .stats .label {
    display: block;
    font-size: 0.78rem;
    color: var(--text-muted);
    margin-bottom: 0.15rem;
  }
  .stats strong { font-size: 1.05rem; }

  .current-box {
    margin-top: 1rem;
    padding: 0.75rem 0.9rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    font-size: 0.88rem;
    line-height: 1.5;
  }
  .pipeline-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-top: 0.95rem;
  }
  .workstream-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem 0.65rem;
    margin-top: 0.8rem;
  }
  .ws-chip {
    font-size: 0.8rem;
    padding: 0.24rem 0.6rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    color: var(--text-muted);
  }
  .ws-chip strong { color: var(--text); }
  .pipe-pill {
    font-size: 0.8rem;
    padding: 0.28rem 0.65rem;
    border-radius: 999px;
    background: var(--bg-elev-2);
    color: var(--text-muted);
  }
  .pipe-pill strong { color: var(--text); }
  .pipe-active {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .pipe-active strong { color: var(--accent-text); }
  .truncate { overflow-wrap: anywhere; }

  .comments-summary-box {
    margin-top: 0.95rem;
    padding: 0.72rem 0.9rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    font-size: 0.85rem;
  }
  .comments-summary-title {
    font-size: 0.76rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    font-weight: 640;
    margin-bottom: 0.35rem;
  }
  .comments-summary-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
  }
  .warn-txt { color: var(--warn-text, #f5b342); }
  .err-txt { color: var(--danger-text); }

  .col-rows, .failures { display: flex; flex-direction: column; gap: 0.55rem; }
  .col-row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.45rem;
    padding: 0.6rem 0.8rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    font-size: 0.9rem;
  }

  .failure-row {
    padding: 0.65rem 0.85rem;
    border-radius: var(--radius-sm);
    background: var(--danger-bg);
    font-size: 0.86rem;
  }
  .failure-msg {
    margin-top: 0.2rem;
    color: var(--danger-text);
  }

  @media (max-width: 640px) {
    .stats { grid-template-columns: repeat(2, 1fr); }
  }
</style>
