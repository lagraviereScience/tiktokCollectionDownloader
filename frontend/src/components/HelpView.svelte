<script lang="ts">
  let { onBack }: { onBack: () => void } = $props();
</script>

<div class="help-page">
  <div class="page-head">
    <button class="btn btn-ghost" type="button" onclick={onBack}>
      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="m15 18-6-6 6-6" />
      </svg>
      Back
    </button>
    <h1>Help</h1>
    <p class="muted lead">
      Everything you need to know about archiving your TikTok Collections and watching them offline.
    </p>
  </div>

  <div class="help-grid">
    <section class="card">
      <h2>1. Finding your TikTok Collections</h2>
      <p>
        Enter your TikTok profile URL on the home screen. For example:
      </p>
      <p><code>https://www.tiktok.com/@username</code></p>
      <p class="muted">
        Use the profile address itself — not a single video link or a Collection link. Previously submitted valid profiles are saved to your account so you can quickly pick them with the mouse, touch, or keyboard (Up/Down arrow keys, Enter to select, Escape to close) next time you sign in. Click <strong>Discover</strong> to load the public Collections attached to that profile.
      </p>
    </section>

    <section class="card">
      <h2>2. Public visibility &amp; Favorites</h2>
      <p>
        Exit TikTok only accesses <strong>publicly visible</strong> Collections. It never asks for your TikTok password and cannot access private Collections without authorization.
      </p>
      <p class="muted">
        TikTok often keeps the default Favorites list private. To archive videos, place them inside a public Collection on TikTok first.
      </p>
    </section>

    <section class="card">
      <h2>3. Selecting Collections</h2>
      <p>
        Check the Collections you want to keep, or use <strong>Select all</strong> / <strong>Deselect all</strong>. A Download button appears both above and below the Collection list so you never have to scroll far.
      </p>
      <p class="muted">
        Audio-only TikTok posts (such as photo slideshows where only sound is exposed) are saved as playable AAC audio files with a note in the job report.
      </p>
    </section>

    <section class="card">
      <h2>4. Video quality &amp; optional compression</h2>
      <ul class="clean-list">
        <li><strong>Original (Default):</strong> No compression. Selects a sensible ~720p source when available and keeps streams intact without transcoding.</li>
        <li><strong>As is (Highest):</strong> No compression. Downloads the highest available quality unless a size limit forces encoding.</li>
        <li><strong>Normal / Aggressive compression:</strong> Optional H.264 re-encoding to reduce storage size, with audio quality always prioritized.</li>
        <li><strong>Avoid H.265 (maximum compatibility):</strong> Optional compatibility setting (off by default). Prefers non-watermarked H.264/AVC streams and converts H.265/non-H.264 videos to H.264 (<code>yuv420p</code>) so your offline archive plays reliably on more browsers (including Linux Firefox without system HEVC codecs). May increase processing time and file size.</li>
        <li><strong>Maximum individual video size:</strong> When set (in decimal MB), this hard limit overrides the default mode and triggers re-encoding so no included video exceeds it.</li>
      </ul>
    </section>

    <section class="card">
      <h2>5. Background downloads</h2>
      <p>
        Downloads run asynchronously on the server. Once started, you can safely close your tab, close your browser, or log out and return later from <strong>History</strong> to check progress or download your ZIP.
      </p>
      <p class="muted">
        In the miner progress animation, each completed video adds exactly one gold nugget to the mining cart behind the miner. Failed or queued items never add nuggets.
      </p>
    </section>

    <section class="card">
      <h2>6. Comments &amp; replies</h2>
      <p>
        By default, <strong>Archive text comments and replies</strong> is enabled. Publicly accessible text comments and nested replies are saved as versioned JSON files under <code>comments/</code> inside your ZIP archive.
      </p>
      <p class="muted">
        Only text is preserved — image, GIF, sticker attachments, and profile pictures are omitted. Each video tracks whether its comments are complete, partial, unavailable, disabled, or failed, and a comment failure never stops a video from downloading.
      </p>
    </section>

    <section class="card">
      <h2>7. ZIP archive &amp; offline viewer</h2>
      <p>
        Extract the entire ZIP archive to a folder on your computer. Every Collection is stored in its own subfolder alongside <code>comments/</code>, <code>manifest.json</code>, and a standalone <code>index.html</code> viewer.
      </p>
      <p class="muted">
        Open <code>index.html</code> in your browser, select the extracted archive folder when prompted, and browse videos alongside their expandable comment threads and local offline search. No server or internet connection is required.
      </p>
    </section>

    <section class="card highlight-warn">
      <h2>8. 24-hour retention policy</h2>
      <p>
        All downloaded videos, archived comment JSON files, temporary processing files, and generated ZIP archives are <strong>automatically deleted exactly 24 hours after a job reaches a terminal state</strong> (completed, completed with warnings, failed, or cancelled).
      </p>
      <p class="muted">
        This countdown is fixed and does not reset when you log in, check history, or download the ZIP. Your account and job history remain intact with an <strong>Expired</strong> indicator.
      </p>
    </section>
  </div>
</div>

<style>
  .help-page { display: flex; flex-direction: column; gap: 1.25rem; }
  .page-head { display: flex; flex-direction: column; align-items: flex-start; gap: 0.45rem; }
  h1 { margin: 0.15rem 0 0; font-size: 1.7rem; letter-spacing: -0.025em; }
  .lead { margin: 0; font-size: 0.96rem; line-height: 1.5; }
  .help-grid {
    display: grid;
    grid-template-columns: 1fr;
    gap: 1rem;
  }
  h2 { margin: 0 0 0.55rem; font-size: 1.1rem; letter-spacing: -0.015em; }
  p { margin: 0 0 0.65rem; font-size: 0.94rem; line-height: 1.55; }
  p:last-child { margin-bottom: 0; }
  code {
    font-family: var(--font-mono);
    font-size: 0.85rem;
    padding: 0.14rem 0.42rem;
    border-radius: 5px;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
  }
  .clean-list {
    margin: 0;
    padding-left: 1.2rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    font-size: 0.92rem;
    line-height: 1.5;
  }
  .highlight-warn {
    border-color: rgba(245, 179, 66, 0.45);
  }
</style>
