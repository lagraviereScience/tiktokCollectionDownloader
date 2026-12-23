<script lang="ts">
  import { api, ApiError } from './lib/api';
  import type { JobSummary, User } from './lib/types';
  import ThemeToggle from './lib/ThemeToggle.svelte';
  import AuthView from './components/AuthView.svelte';
  import ArchiveWizard from './components/ArchiveWizard.svelte';
  import JobProgress from './components/JobProgress.svelte';
  import JobHistory from './components/JobHistory.svelte';

  let user = $state<User | null>(null);
  let checkingAuth = $state(true);
  let view = $state<'archive' | 'history' | 'job'>('archive');
  let activeJobId = $state<string | null>(null);

  $effect(() => {
    api.me()
      .then((u) => { user = u; })
      .catch((err) => {
        if (!(err instanceof ApiError && err.status === 401)) {
          console.error(err);
        }
      })
      .finally(() => { checkingAuth = false; });
  });

  async function logout() {
    await api.logout();
    user = null;
    view = 'archive';
    activeJobId = null;
  }

  function onJobCreated(job: JobSummary) {
    activeJobId = job.id;
    view = 'job';
  }

  function openJob(id: string) {
    activeJobId = id;
    view = 'job';
  }
</script>

<div class="shell">
  <header class="topbar">
    <button
      class="brand"
      type="button"
      onclick={() => { view = 'archive'; }}
    >
      <span class="brand-mark" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
          <path d="M21 8v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2Z" />
          <path d="m10 11 5 3-5 3v-6Z" />
        </svg>
      </span>
      <span>Exit TikTok</span>
    </button>

    <div class="nav-right">
      {#if user}
        <nav class="nav-links" aria-label="Main navigation">
          <button
            class="btn"
            class:btn-secondary={view === 'archive'}
            class:btn-ghost={view !== 'archive'}
            type="button"
            onclick={() => { view = 'archive'; }}
          >
            New archive
          </button>
          <button
            class="btn"
            class:btn-secondary={view === 'history' || view === 'job'}
            class:btn-ghost={view !== 'history' && view !== 'job'}
            type="button"
            onclick={() => { view = 'history'; }}
          >
            History
          </button>
        </nav>
        <span class="user-pill">{user.login}</span>
        <button class="btn btn-ghost" type="button" onclick={logout}>Sign out</button>
      {/if}
      <ThemeToggle />
    </div>
  </header>

  <main class="main">
    {#if checkingAuth}
      <div class="loading muted">Loading...</div>
    {:else if !user}
      <AuthView onAuthenticated={(u) => { user = u; view = 'archive'; }} />
    {:else if view === 'job' && activeJobId}
      <JobProgress
        jobId={activeJobId}
        onBack={() => { view = 'history'; }}
        onDeleted={() => { activeJobId = null; view = 'history'; }}
      />
    {:else if view === 'history'}
      <JobHistory onSelectJob={openJob} />
    {:else}
      <ArchiveWizard {onJobCreated} />
    {/if}
  </main>
</div>

<style>
  .shell { min-height: 100vh; display: flex; flex-direction: column; }

  .topbar {
    position: sticky;
    top: 0;
    z-index: 20;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.8rem 1.5rem;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }

  .brand {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 1.02rem;
    font-weight: 660;
    letter-spacing: -0.02em;
    cursor: pointer;
  }

  .brand-mark {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .nav-right {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .nav-links {
    display: flex;
    gap: 0.3rem;
  }

  .user-pill {
    font-size: 0.86rem;
    color: var(--text-muted);
    padding: 0 0.4rem;
  }

  .main {
    width: 100%;
    max-width: 960px;
    margin: 0 auto;
    padding: 1.75rem 1.5rem 4rem;
  }

  .loading {
    text-align: center;
    padding: 4rem 1rem;
  }

  @media (max-width: 680px) {
    .topbar { padding: 0.7rem 0.9rem; flex-wrap: wrap; }
    .user-pill { display: none; }
    .main { padding: 1.25rem 0.9rem 3rem; }
  }
</style>
