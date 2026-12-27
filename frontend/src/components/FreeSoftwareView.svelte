<script lang="ts">
  let { onBack }: { onBack: () => void } = $props();

  interface SoftwareItem {
    name: string;
    role: string;
    category: 'Direct dependency' | 'Runtime & media tool' | 'Build & frontend' | 'Deployment infrastructure';
    license: string;
    url: string;
  }

  const projects: SoftwareItem[] = [
    { name: 'Rust', role: 'Systems programming language powering the backend server and worker schedulers.', category: 'Direct dependency', license: 'MIT / Apache-2.0', url: 'https://www.rust-lang.org/' },
    { name: 'Tokio', role: 'Asynchronous runtime driving concurrent downloads, encoding queues, and SSE streams.', category: 'Direct dependency', license: 'MIT', url: 'https://tokio.rs/' },
    { name: 'Axum', role: 'HTTP web framework serving the REST API, Range-capable ZIP downloads, and SPA.', category: 'Direct dependency', license: 'MIT', url: 'https://github.com/tokio-rs/axum' },
    { name: 'SQLite', role: 'Embedded relational database storing users, sessions, jobs, and retention metadata.', category: 'Direct dependency', license: 'Public Domain', url: 'https://sqlite.org/' },
    { name: 'SQLx', role: 'Async Rust SQL toolkit managing SQLite connections, queries, and migrations.', category: 'Direct dependency', license: 'MIT / Apache-2.0', url: 'https://github.com/launchbadge/sqlx' },
    { name: 'Argon2 (RustCrypto)', role: 'Modern password-hashing implementation protecting user accounts.', category: 'Direct dependency', license: 'MIT / Apache-2.0', url: 'https://github.com/RustCrypto/password-hashes' },
    { name: 'Reqwest', role: 'HTTP client fetching public TikTok profile metadata and Collection lists.', category: 'Direct dependency', license: 'MIT / Apache-2.0', url: 'https://github.com/seanmonstar/reqwest' },
    { name: 'Serde', role: 'Serialization and deserialization framework for API JSON and archive manifests.', category: 'Direct dependency', license: 'MIT / Apache-2.0', url: 'https://serde.rs/' },
    { name: 'zip-rs', role: 'Streaming ZIP archive writer packaging Collections and the offline viewer.', category: 'Direct dependency', license: 'MIT', url: 'https://github.com/zip-rs/zip2' },
    { name: 'yt-dlp', role: 'Media extractor discovering and downloading public TikTok Collections and items (pinned 2026.12.12).', category: 'Runtime & media tool', license: 'Unlicense', url: 'https://github.com/yt-dlp/yt-dlp' },
    { name: 'curl_cffi', role: 'TLS/HTTP impersonation bindings used by yt-dlp for reliable public webpage retrieval.', category: 'Runtime & media tool', license: 'MIT', url: 'https://github.com/lexiforest/curl_cffi' },
    { name: 'FFmpeg & FFprobe', role: 'Stream inspection, lossless remuxing, audio-only handling, and optional H.264 GPU/CPU encoding.', category: 'Runtime & media tool', license: 'GPLv2+ in this Debian build (LGPLv2.1+ depending on build flags)', url: 'https://ffmpeg.org/' },
    { name: 'Svelte', role: 'Reactive UI framework powering the main web interface.', category: 'Build & frontend', license: 'MIT', url: 'https://svelte.dev/' },
    { name: 'TypeScript', role: 'Static typing for frontend API contracts and UI components.', category: 'Build & frontend', license: 'Apache-2.0', url: 'https://www.typescriptlang.org/' },
    { name: 'Vite', role: 'Frontend development server and production bundler.', category: 'Build & frontend', license: 'MIT', url: 'https://vite.dev/' },
    { name: 'Docker', role: 'Container platform packaging Exit TikTok reproducibly with all media tools.', category: 'Deployment infrastructure', license: 'Apache-2.0 (Engine / Moby)', url: 'https://www.docker.com/' },
    { name: 'Traefik', role: 'Reverse proxy and automatic TLS terminator routing HTTPS traffic.', category: 'Deployment infrastructure', license: 'MIT', url: 'https://traefik.io/' },
  ];

  const groups: SoftwareItem['category'][] = [
    'Direct dependency',
    'Runtime & media tool',
    'Build & frontend',
    'Deployment infrastructure',
  ];
</script>

<div class="credits-page">
  <div class="page-head">
    <button class="btn btn-ghost" type="button" onclick={onBack}>
      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="m15 18-6-6 6-6" />
      </svg>
      Back
    </button>
    <h1>This Was Made Possible With Free Software</h1>
    <p class="muted lead">
      Exit TikTok is built using the work of many developers and communities who create and maintain Free Software. This project would not be possible without their contributions.
    </p>
  </div>

  {#each groups as group}
    <section class="card">
      <h2>{group}</h2>
      <div class="software-list">
        {#each projects.filter((p) => p.category === group) as p (p.name)}
          <a
            class="software-item"
            href={p.url}
            target="_blank"
            rel="noopener noreferrer"
          >
            <div class="sw-top">
              <strong class="sw-name">
                {p.name}
                <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
                  <polyline points="15 3 21 3 21 9" />
                  <line x1="10" y1="14" x2="21" y2="3" />
                </svg>
              </strong>
              <span class="badge badge-neutral">{p.license}</span>
            </div>
            <p class="sw-role">{p.role}</p>
            <span class="sw-url">{p.url}</span>
            <span class="sr-only">(opens in a new tab)</span>
          </a>
        {/each}
      </div>
    </section>
  {/each}

  <section class="card fsf-card">
    <h2>Free Software Foundation</h2>
    <p>
      The Free Software Foundation (FSF) advocates for computer users' freedoms — the freedom to run, study, share, and modify software. Exit TikTok is an independent project and is not endorsed, sponsored, or certified by the FSF.
    </p>
    <div class="fsf-links">
      <a class="btn btn-secondary" href="https://www.fsf.org/" target="_blank" rel="noopener noreferrer">fsf.org<span class="sr-only"> (opens in a new tab)</span></a>
      <a class="btn btn-secondary" href="https://www.gnu.org/philosophy/free-sw.html" target="_blank" rel="noopener noreferrer">What is Free Software?<span class="sr-only"> (opens in a new tab)</span></a>
      <a class="btn btn-secondary" href="https://www.gnu.org/" target="_blank" rel="noopener noreferrer">gnu.org<span class="sr-only"> (opens in a new tab)</span></a>
    </div>
  </section>

  <p class="thank-you">
    Made with appreciation for everyone who builds, maintains, documents, and shares Free Software. Thank you for making tools like this possible. <span aria-hidden="true">❤️</span>
  </p>
</div>

<style>
  .credits-page { display: flex; flex-direction: column; gap: 1.25rem; }
  .page-head { display: flex; flex-direction: column; align-items: flex-start; gap: 0.45rem; }
  h1 { margin: 0.15rem 0 0; font-size: 1.7rem; letter-spacing: -0.025em; }
  h2 { margin: 0 0 0.85rem; font-size: 1.08rem; letter-spacing: -0.015em; }
  .lead { margin: 0; font-size: 0.96rem; line-height: 1.55; }

  .software-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(280px, 100%), 1fr));
    gap: 0.75rem;
  }

  .software-item {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.9rem 1rem;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-control);
    background: var(--bg-elev-2);
    color: var(--text);
    text-decoration: none;
    transition: border-color 130ms ease, background 130ms ease;
  }
  .software-item:hover {
    border-color: var(--accent);
    background: var(--bg-elev-hover);
  }
  .software-item:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .sw-top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.4rem;
  }
  .sw-name {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.98rem;
  }
  .sw-role {
    margin: 0;
    font-size: 0.86rem;
    line-height: 1.45;
    color: var(--text-muted);
  }
  .sw-url {
    font-size: 0.76rem;
    color: var(--accent-text);
    word-break: break-all;
  }

  .fsf-card p {
    margin: 0 0 0.9rem;
    font-size: 0.93rem;
    line-height: 1.55;
    color: var(--text-muted);
  }
  .fsf-links {
    display: flex;
    flex-wrap: wrap;
    gap: 0.55rem;
  }

  .thank-you {
    text-align: center;
    font-size: 0.94rem;
    color: var(--text-muted);
    padding: 0.75rem 1rem 0.25rem;
    margin: 0;
    line-height: 1.55;
  }
</style>
