<script lang="ts">
  import { api } from '../lib/api';
  import type { User } from '../lib/types';

  let { onAuthenticated }: { onAuthenticated: (user: User) => void } = $props();

  let mode = $state<'login' | 'register'>('login');
  let login = $state('');
  let password = $state('');
  let error = $state('');
  let busy = $state(false);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = '';

    const trimmedLogin = login.trim();
    if (Array.from(trimmedLogin).length < 2 || Array.from(trimmedLogin).length > 64) {
      error = 'Login must be between 2 and 64 characters.';
      return;
    }

    const pwLen = Array.from(password).length;
    if (mode === 'register' && (pwLen < 6 || pwLen > 255)) {
      error = 'Password must be between 6 and 255 characters.';
      return;
    }
    if (mode === 'login' && pwLen === 0) {
      error = 'Please enter your password.';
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

    <div class="tabs" role="tablist">
      <button
        type="button"
        role="tab"
        aria-selected={mode === 'login'}
        class="tab"
        class:active={mode === 'login'}
        onclick={() => { mode = 'login'; error = ''; }}
      >
        Sign in
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={mode === 'register'}
        class="tab"
        class:active={mode === 'register'}
        onclick={() => { mode = 'register'; error = ''; }}
      >
        Create account
      </button>
    </div>

    <form onsubmit={submit} class="auth-form">
      <label class="field">
        <span>Login</span>
        <input
          class="input"
          type="text"
          autocomplete="username"
          bind:value={login}
          placeholder="your-handle"
          required
        />
      </label>

      <label class="field">
        <span>Password</span>
        <input
          class="input"
          type="password"
          autocomplete={mode === 'register' ? 'new-password' : 'current-password'}
          bind:value={password}
          placeholder={mode === 'register' ? '6 to 255 characters' : 'Your password'}
          required
        />
      </label>

      {#if mode === 'register'}
        <p class="hint">6 to 255 characters. No uppercase, digits, or symbol requirements.</p>
      {/if}

      {#if error}
        <div class="alert alert-error" role="alert">{error}</div>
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
    padding: 0.5rem 0.75rem;
    border-radius: 6px;
    cursor: pointer;
  }

  .tab.active {
    background: var(--bg-elev);
    color: var(--text);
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
