<script lang="ts">
  import { api, ApiError } from './lib/api';
  import type { JobSummary, User } from './lib/types';
  import ThemeToggle from './lib/ThemeToggle.svelte';
  import AuthView from './components/AuthView.svelte';
  import ArchiveWizard from './components/ArchiveWizard.svelte';
  import JobProgress from './components/JobProgress.svelte';
  import JobHistory from './components/JobHistory.svelte';
  import HelpView from './components/HelpView.svelte';
  import FreeSoftwareView from './components/FreeSoftwareView.svelte';

  type View = 'archive' | 'history' | 'job' | 'help' | 'credits';

  let user = $state<User | null>(null);
  let checkingAuth = $state(true);
  let view = $state<View>('archive');
  let previousView = $state<View>('archive');
  let activeJobId = $state<string | null>(null);
  let mainEl = $state<HTMLElement | null>(null);

  const pageTitles: Record<View, string> = {
    archive: 'New Archive — Exit TikTok',
    history: 'Job History — Exit TikTok',
    job: 'Archive Progress — Exit TikTok',
    help: 'Help — Exit TikTok',
    credits: 'Free Software Credits — Exit TikTok',
  };

  $effect(() => {
    if (checkingAuth) {
      document.title = 'Exit TikTok — Archive Your Collections';
    } else if (!user && view !== 'help' && view !== 'credits') {
      document.title = 'Sign In — Exit TikTok';
    } else {
      document.title = pageTitles[view];
    }
  });

  function focusMain() {
    requestAnimationFrame(() => mainEl?.focus({ preventScroll: false }));
  }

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

  function navigate(next: View) {
    if (view !== 'help' && view !== 'credits') {
      previousView = view;
    }
    view = next;
    focusMain();
  }

  function goBackFromInfo() {
    view = previousView === 'job' && !activeJobId ? 'history' : previousView;
    focusMain();
  }

  async function logout() {
    await api.logout();
    user = null;
    view = 'archive';
    previousView = 'archive';
    activeJobId = null;
    focusMain();
  }

  function onJobCreated(job: JobSummary) {
    activeJobId = job.id;
    view = 'job';
    previousView = 'job';
    focusMain();
  }

  function openJob(id: string) {
    activeJobId = id;
    view = 'job';
    previousView = 'job';
    focusMain();
  }
</script>

<div class="shell">
  <a class="skip-link" href="#main-content">Skip to main content</a>
  <header class="topbar">
    <button
      class="brand"
      type="button"
      onclick={() => { view = 'archive'; previousView = 'archive'; focusMain(); }}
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
            aria-current={view === 'archive' ? 'page' : undefined}
            onclick={() => navigate('archive')}
          >
            New archive
          </button>
          <button
            class="btn"
            class:btn-secondary={view === 'history' || view === 'job'}
            class:btn-ghost={view !== 'history' && view !== 'job'}
            type="button"
            aria-current={view === 'history' || view === 'job' ? 'page' : undefined}
            onclick={() => navigate('history')}
          >
            History
          </button>
        </nav>
        <span class="user-pill">{user.login}</span>
        <button class="btn btn-ghost" type="button" onclick={logout}>Sign out</button>
      {/if}
      <button
        class="btn"
        class:btn-secondary={view === 'help'}
        class:btn-ghost={view !== 'help'}
        type="button"
        aria-current={view === 'help' ? 'page' : undefined}
        onclick={() => navigate('help')}
      >
        Help
      </button>
      <ThemeToggle />
    </div>
  </header>

  <main id="main-content" class="main" tabindex="-1" bind:this={mainEl}>
    {#if view === 'help'}
      <HelpView onBack={goBackFromInfo} />
    {:else if view === 'credits'}
      <FreeSoftwareView onBack={goBackFromInfo} />
    {:else if checkingAuth}
      <div class="loading muted" role="status" aria-live="polite">Loading...</div>
    {:else if !user}
      <AuthView onAuthenticated={(u) => { user = u; view = 'archive'; previousView = 'archive'; focusMain(); }} />
    {:else if view === 'job' && activeJobId}
      <JobProgress
        jobId={activeJobId}
        onBack={() => { view = 'history'; previousView = 'history'; focusMain(); }}
        onDeleted={() => { activeJobId = null; view = 'history'; previousView = 'history'; focusMain(); }}
      />
    {:else if view === 'history'}
      <JobHistory onSelectJob={openJob} />
    {:else}
      <ArchiveWizard {onJobCreated} />
    {/if}
  </main>

  <footer class="footer">
    <button
      type="button"
      class="footer-link"
      aria-current={view === 'credits' ? 'page' : undefined}
      onclick={() => navigate('credits')}
    >
      This Was Made Possible With Free Software
    </button>
  </footer>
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
    border-radius: var(--radius-sm);
    padding: 0.2rem 0.35rem 0.2rem 0.2rem;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 1.02rem;
    font-weight: 660;
    letter-spacing: -0.02em;
    cursor: pointer;
  }

  .brand:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .brand-mark {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .nav-right {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .nav-links {
    display: flex;
    gap: 0.25rem;
  }

  .user-pill {
    font-size: 0.86rem;
    color: var(--text-muted);
    padding: 0 0.4rem;
  }

  .main {
    flex: 1;
    width: 100%;
    max-width: 960px;
    margin: 0 auto;
    padding: 1.75rem 1.5rem 2.5rem;
  }
  .main:focus {
    outline: none;
  }
  .main:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .loading {
    text-align: center;
    padding: 4rem 1rem;
  }

  .footer {
    border-top: 1px solid var(--border);
    padding: 1rem 1.5rem;
    text-align: center;
    background: var(--bg);
  }

  .footer-link {
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.85rem;
    min-height: 32px;
    padding: 0.45rem 0.65rem;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 3px;
    transition: color 130ms ease;
  }
  .footer-link:hover { color: var(--accent-text); }
  .footer-link:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
    border-radius: 4px;
  }

  @media (pointer: coarse) {
    .footer-link { min-height: 44px; }
  }

  @media (max-width: 680px) {
    .topbar { padding: 0.7rem 0.9rem; flex-wrap: wrap; }
    .user-pill { display: none; }
    .main { padding: 1.25rem 0.9rem 2rem; }
  }
</style>
