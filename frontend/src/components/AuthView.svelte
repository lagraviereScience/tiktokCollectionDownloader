<script lang="ts">
  import { api } from '../lib/api';
  import type { User } from '../lib/types';

  let { onAuthenticated }: { onAuthenticated: (user: User) => void } = $props();

  let mode = $state<'login' | 'register'>('login');
  let login = $state('');
  let password = $state('');
  let showPassword = $state(false);
  let error = $state('');
  let errorField = $state<'login' | 'password' | 'both' | null>(null);
  let busy = $state(false);

  let loginTabEl = $state<HTMLButtonElement | null>(null);
  let registerTabEl = $state<HTMLButtonElement | null>(null);

  function setMode(next: 'login' | 'register', focusTab = false) {
    mode = next;
    error = '';
    errorField = null;
    if (focusTab) {
      requestAnimationFrame(() => {
        (next === 'login' ? loginTabEl : registerTabEl)?.focus();
      });
    }
  }

  function onTabKeyDown(e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      setMode(mode === 'login' ? 'register' : 'login', true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      setMode('login', true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setMode('register', true);
    }
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = '';
    errorField = null;

    const trimmedLogin = login.trim();
    if (Array.from(trimmedLogin).length < 2 || Array.from(trimmedLogin).length > 64) {
      error = 'Login must be between 2 and 64 characters.';
      errorField = 'login';
      return;
    }

    const pwLen = Array.from(password).length;
    if (mode === 'register' && (pwLen < 6 || pwLen > 255)) {
      error = 'Password must be between 6 and 255 characters.';
      errorField = 'password';
      return;
    }
    if (mode === 'login' && pwLen === 0) {
      error = 'Please enter your password.';
      errorField = 'password';
      return;
    }

    busy = true;
    try {
      const user =
        mode === 'register'
          ? await api.register(trimmedLogin, password)
          : await api.login(trimmedLogin, password);
      onAuthenticated(user);
    } catch (err) {
      error = err instanceof Error ? err.message : 'Authentication failed.';
      errorField = 'both';
    } finally {
      busy = false;
    }
  }
</script>

<div class="auth-wrap">
  <div class="card auth-card">
    <h1>Leave TikTok with your saved Collections intact</h1>
    <p class="muted auth-lead">
      Archive selected public Collections into a single ZIP with a self-contained offline video player. No email required.
    </p>

    <div class="tabs" role="tablist" aria-label="Authentication mode">
      <button
        bind:this={loginTabEl}
        id="tab-login"
        type="button"
        role="tab"
        aria-selected={mode === 'login'}
        aria-controls="auth-tabpanel"
        tabindex={mode === 'login' ? 0 : -1}
        class="tab"
        class:active={mode === 'login'}
        onclick={() => setMode('login')}
        onkeydown={onTabKeyDown}
      >
        Sign in
      </button>
      <button
        bind:this={registerTabEl}
        id="tab-register"
        type="button"
        role="tab"
        aria-selected={mode === 'register'}
        aria-controls="auth-tabpanel"
        tabindex={mode === 'register' ? 0 : -1}
        class="tab"
        class:active={mode === 'register'}
        onclick={() => setMode('register')}
        onkeydown={onTabKeyDown}
      >
        Create account
      </button>
    </div>

    <div
      id="auth-tabpanel"
      role="tabpanel"
      aria-labelledby={mode === 'login' ? 'tab-login' : 'tab-register'}
    >
      <form onsubmit={submit} class="auth-form" novalidate>
        <div class="field">
          <label for="auth-login-input">Login</label>
          <input
            id="auth-login-input"
            class="input"
            type="text"
            autocomplete="username"
            bind:value={login}
            placeholder="your-handle"
            aria-invalid={errorField === 'login' || errorField === 'both' ? 'true' : undefined}
            aria-describedby={error && (errorField === 'login' || errorField === 'both') ? 'auth-error-msg' : undefined}
            required
          />
        </div>

        <div class="field">
          <label for="auth-password-input">Password</label>
          <div class="pw-row">
            <input
              id="auth-password-input"
              class="input"
              type={showPassword ? 'text' : 'password'}
              autocomplete={mode === 'register' ? 'new-password' : 'current-password'}
              bind:value={password}
              placeholder={mode === 'register' ? '6 to 255 characters' : 'Your password'}
              aria-invalid={errorField === 'password' || errorField === 'both' ? 'true' : undefined}
              aria-describedby={[
                mode === 'register' ? 'auth-pw-hint' : null,
                error && (errorField === 'password' || errorField === 'both') ? 'auth-error-msg' : null
              ].filter(Boolean).join(' ') || undefined}
              required
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPassword ? 'Hide password' : 'Show password'}
              aria-pressed={showPassword}
              onclick={() => { showPassword = !showPassword; }}
            >
              {showPassword ? 'Hide' : 'Show'}
            </button>
          </div>
        </div>

        {#if mode === 'register'}
          <p class="hint" id="auth-pw-hint">6 to 255 characters. No uppercase, digits, or symbol requirements.</p>
        {/if}

        {#if error}
          <div class="alert alert-error" id="auth-error-msg" role="alert">{error}</div>
        {/if}

        <button class="btn btn-primary submit-btn" type="submit" disabled={busy}>
          {#if busy}
            Please wait...
          {:else if mode === 'register'}
            Create account
          {:else}
            Sign in
          {/if}
        </button>
      </form>
    </div>

    <p class="legal-note">
      Only archive content you are authorized to save. Respect applicable platform rules and copyright.
    </p>
  </div>
</div>

<style>
  .auth-wrap {
    display: grid;
    place-items: center;
    padding: 3rem 1rem 4rem;
  }

  .auth-card {
    width: 100%;
    max-width: 460px;
    padding: 2.2rem 2rem;
    box-shadow: var(--shadow);
  }

  h1 {
    margin: 0 0 0.6rem;
    font-size: 1.55rem;
    line-height: 1.2;
    letter-spacing: -0.025em;
  }

  .auth-lead {
    margin: 0 0 1.4rem;
    font-size: 0.94rem;
    line-height: 1.5;
  }

  .tabs {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.35rem;
    padding: 0.3rem;
    border-radius: var(--radius-sm);
    background: var(--bg-elev-2);
    margin-bottom: 1.25rem;
  }

  .tab {
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.9rem;
    font-weight: 560;
    min-height: 36px;
    padding: 0.5rem 0.75rem;
    border-radius: 6px;
    cursor: pointer;
  }

  .tab:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .tab.active {
    background: var(--bg-elev);
    color: var(--text);
  }

  .pw-row {
    display: flex;
    gap: 0.45rem;
    align-items: stretch;
  }
  .pw-row .input { flex: 1; min-width: 0; }
  .pw-toggle {
    flex-shrink: 0;
    min-width: 56px;
    min-height: 40px;
    padding: 0 0.75rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-control);
    background: var(--bg-elev-2);
    color: var(--text);
    font: inherit;
    font-size: 0.84rem;
    font-weight: 560;
    cursor: pointer;
  }
  .pw-toggle:hover { background: var(--bg-elev-hover); }
  .pw-toggle:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  @media (max-width: 680px) {
    .auth-wrap { padding: 1.5rem 0 2.5rem; }
    .auth-card { padding: 1.45rem 1.15rem; }
  }
  @media (pointer: coarse) {
    .tab, .pw-toggle { min-height: 44px; }
  }

  .auth-form {
    display: flex;
    flex-direction: column;
    gap: 0.95rem;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    font-size: 0.88rem;
    font-weight: 540;
  }

  .hint {
    margin: -0.45rem 0 0;
    font-size: 0.8rem;
    color: var(--text-muted);
  }

  .submit-btn {
    width: 100%;
    padding: 0.75rem 1rem;
    margin-top: 0.25rem;
  }

  .legal-note {
    margin: 1.4rem 0 0;
    padding-top: 1rem;
    border-top: 1px solid var(--border);
    font-size: 0.78rem;
    color: var(--text-muted);
    line-height: 1.45;
    text-align: center;
  }
</style>
