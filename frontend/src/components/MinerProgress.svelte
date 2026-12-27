<script lang="ts">
  let {
    percent = 0,
    status = 'queued',
    encodingMode = 'preserve_source',
    completedVideos = 0,
    jobKey = '',
  }: {
    percent: number;
    status: string;
    encodingMode?: string;
    completedVideos?: number;
    jobKey?: string;
  } = $props();

  const clamped = $derived(Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0)));
  const safeCompleted = $derived(Math.max(0, Math.floor(Number.isFinite(completedVideos) ? completedVideos : 0)));

  // Miner advances from x=120 to x=516 while her trailing cart rides ~58px behind her
  const minerX = $derived(120 + (clamped / 100) * 396);
  const tunnelEnd = $derived(Math.max(150, Math.min(622, minerX + 66)));

  // Track persisted completed count strictly per job so replayed SSE events NEVER duplicate nuggets.
  let seenKey = $state('');
  let seenCompleted = $state(0);
  let dropBurst = $state<number[]>([]);
  let dropSeq = 0;

  $effect(() => {
    const key = jobKey || 'default';
    const cur = safeCompleted;

    if (key !== seenKey) {
      // Initial mount or switched job: reconstruct cart silently without fake drop burst
      seenKey = key;
      seenCompleted = cur;
      dropBurst = [];
      return;
    }

    if (cur > seenCompleted) {
      const added = Math.min(3, cur - seenCompleted); // Cap simultaneous animated drops for large collections
      seenCompleted = cur;
      const newIds: number[] = [];
      for (let i = 0; i < added; i++) {
        dropSeq += 1;
        newIds.push(dropSeq);
      }
      dropBurst = [...dropBurst, ...newIds];
      const timer = setTimeout(() => {
        dropBurst = dropBurst.filter((id) => !newIds.includes(id));
      }, 950);
      return () => clearTimeout(timer);
    } else if (cur < seenCompleted) {
      seenCompleted = cur;
    }
  });

  // Render up to 14 crisp nugget polygons in the cart (never hundreds/thousands of SVG nodes)
  const nuggetSlots = [
    { x: 10, y: 17 }, { x: 20, y: 18 }, { x: 30, y: 17 }, { x: 39, y: 18 },
    { x: 15, y: 12 }, { x: 25, y: 12 }, { x: 35, y: 12 },
    { x: 19, y: 7 },  { x: 29, y: 7 },
    { x: 12, y: 8 },  { x: 36, y: 8 },
    { x: 24, y: 3 },  { x: 16, y: 4 },  { x: 32, y: 4 },
  ];
  const visibleNuggets = $derived(nuggetSlots.slice(0, Math.min(safeCompleted, nuggetSlots.length)));

  const stateClass = $derived(
    status === 'encoding'
      ? 'state-digging'
      : status === 'downloading'
        ? 'state-walking'
        : status === 'packaging'
          ? 'state-packaging'
          : status === 'completed' || status === 'completed_with_warnings'
            ? 'state-celebrate'
            : status === 'failed' || status === 'cancelled'
              ? 'state-stopped'
              : 'state-idle'
  );

  const caption = $derived(
    status === 'discovering'
      ? 'Scouting your Collections from the tunnel entrance...'
      : status === 'queued'
        ? 'Ready at the tunnel entrance with pickaxe in hand'
        : status === 'downloading'
          ? encodingMode === 'preserve_source' || encodingMode === 'as_is'
            ? 'Digging through and preserving original videos (no compression)'
            : 'Advancing through the archive tunnel'
          : status === 'encoding'
            ? 'Swinging hard — chipping videos down to size'
            : status === 'packaging'
              ? 'Gathering gold nuggets into the final ZIP cart'
              : status === 'completed'
                ? 'Archive complete! Every gold nugget is safely in the cart'
                : status === 'completed_with_warnings'
                  ? 'Archive complete with a few skipped items'
                  : status === 'cancelled'
                    ? 'Mining paused — job cancelled'
                    : status === 'failed'
                      ? 'Hit solid rock — job failed'
                      : 'Working on your archive'
  );
</script>

<div
  class={`miner-scene ${stateClass}`}
  role="img"
  aria-label={`${caption} — ${Math.round(clamped)}% complete, ${safeCompleted} gold nuggets collected`}
>
  <svg viewBox="0 0 640 140" preserveAspectRatio="xMidYMid meet" class="scene-svg">
    <defs>
      <linearGradient id="minerHeadlamp" x1="0" y1="0.5" x2="1" y2="0.5">
        <stop offset="0%" stop-color="#ffe066" stop-opacity="0.52" />
        <stop offset="65%" stop-color="#ffe066" stop-opacity="0.16" />
        <stop offset="100%" stop-color="#ffe066" stop-opacity="0" />
      </linearGradient>
      <linearGradient id="nuggetGold" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="#ffe680" />
        <stop offset="55%" stop-color="#f2b830" />
        <stop offset="100%" stop-color="#c98412" />
      </linearGradient>
      <clipPath id="minerTunnelClip">
        <rect x="0" y="18" width={tunnelEnd} height="100" rx="18" />
      </clipPath>
    </defs>

    <!-- Unexcavated earth background -->
    <rect x="0" y="0" width="640" height="140" rx="14" class="earth-bg" />
    <path d="M0 24 Q160 12 320 26 T640 18 L640 140 L0 140 Z" class="earth-mid" />
    <!-- Subtle ore specks in unmined rock -->
    <circle cx="585" cy="48" r="3" class="ore-glint" />
    <circle cx="545" cy="84" r="3.4" class="rock-speck" />
    <circle cx="608" cy="78" r="2.8" class="ore-glint" />
    <circle cx="495" cy="44" r="3.5" class="rock-speck" />
    <circle cx="430" cy="96" r="3.2" class="rock-speck" />
    <circle cx="350" cy="52" r="2.8" class="ore-glint" />

    <!-- Excavated tunnel revealed strictly by real progress -->
    <g clip-path="url(#minerTunnelClip)">
      <rect x="8" y="20" width="624" height="96" rx="22" class="tunnel-cavern" />
      <!-- Mine floor & rail -->
      <rect x="14" y="106" width="612" height="5" rx="2.5" class="rail-bed" />
      <line x1="18" y1="106" x2="620" y2="106" class="rail-line" stroke-dasharray="14 8" />
      <!-- Timber beams -->
      {#each [78, 194, 310, 426, 542] as beamX}
        <rect x={beamX} y="20" width="8" height="86" rx="2" class="timber" opacity="0.48" />
        <rect x={beamX - 8} y="20" width="24" height="6" rx="2" class="timber" opacity="0.54" />
      {/each}
    </g>

    <!-- Tunnel entrance arch -->
    <path d="M12 112 L12 30 Q12 18 28 18 L40 18 L40 28 L26 28 Q22 28 22 34 L22 112 Z" class="timber" />

    <!-- Moving rig: trailing ore cart + little girl miner synced to exact minerX -->
    <g class="miner-rig" style={`transform: translateX(${minerX}px);`}>
      <!-- Trailing mining cart (rides behind the miner at x = -72) -->
      <g class="trailing-cart" transform="translate(-76, 66)">
        <!-- Tow rope linking cart to miner's belt -->
        <line x1="50" y1="22" x2="72" y2="16" stroke="#8d6e63" stroke-width="2" stroke-dasharray="4 2" opacity="0.7" />

        <!-- Gold nuggets accumulated (1 per completed video, capped visual pile) -->
        {#each visibleNuggets as n, i (i)}
          <polygon
            points={`${n.x - 4},${n.y + 4} ${n.x},${n.y - 3} ${n.x + 5},${n.y + 1} ${n.x + 3},${n.y + 6} ${n.x - 3},${n.y + 6}`}
            fill="url(#nuggetGold)"
            stroke="#8a5a08"
            stroke-width="0.7"
          />
        {/each}

        <!-- Animated falling gold nugget(s) when a video completes -->
        {#each dropBurst as id (id)}
          <g class="falling-nugget" transform="translate(24, -18)">
            <polygon
              points="-5,3 0,-5 6,0 4,6 -4,6"
              fill="url(#nuggetGold)"
              stroke="#8a5a08"
              stroke-width="0.9"
            />
          </g>
        {/each}

        <!-- Cart body -->
        <path d="M3 18 L49 18 L43 35 L9 35 Z" class="cart-body" />
        <line x1="9" y1="24" x2="43" y2="24" class="cart-stripe" />
        <circle cx="15" cy="38" r="5" class="wheel" />
        <circle cx="37" cy="38" r="5" class="wheel" />
      </g>

      <!-- Little Girl Miner Character -->
      <g class="miner-body" transform="translate(0, 38)">
        <!-- Headlamp warm light cone ahead -->
        {#if status !== 'failed' && status !== 'cancelled'}
          <polygon points="18,12 104,-8 104,50 18,22" fill="url(#minerHeadlamp)" class="headlamp-beam" />
        {/if}

        <!-- Torso group (slight lean during swing) -->
        <g class="upper-body">
          <!-- Ponytail -->
          <path d="M-12 18 Q-25 22 -21 36 Q-15 33 -12 27 Z" fill="#6b4226" />

          <!-- Back arm (upper + forearm) -->
          <g class="back-arm" transform="translate(-4, 34)">
            <line x1="0" y1="0" x2="7" y2="9" stroke="#f0dcc0" stroke-width="5" stroke-linecap="round" />
            <g class="back-forearm" transform="translate(7, 9)">
              <line x1="0" y1="0" x2="10" y2="-4" stroke="#f7cfb0" stroke-width="4.4" stroke-linecap="round" />
            </g>
          </g>

          <!-- Overall torso & shirt -->
          <rect x="-10" y="30" width="22" height="23" rx="6" fill="#2f7d86" />
          <rect x="-6" y="30" width="14" height="6" rx="2" fill="#f3e5d0" />
          <!-- Straps -->
          <rect x="-6" y="30" width="3.5" height="9" fill="#236168" />
          <rect x="4.5" y="30" width="3.5" height="9" fill="#236168" />
          <!-- Tool belt -->
          <rect x="-11" y="45" width="24" height="4.5" rx="2" fill="#5d4037" />
          <rect x="-2" y="44.5" width="6" height="5.5" rx="1" fill="#e5b84b" />

          <!-- Head -->
          <circle cx="1" cy="18" r="12.5" fill="#f7cfb0" />
          <circle cx="-5" cy="21" r="2.2" fill="#f08b7d" opacity="0.55" />
          <circle cx="8" cy="21" r="2.2" fill="#f08b7d" opacity="0.55" />
          <circle cx="-2.5" cy="17" r="1.7" fill="#2b211a" />
          <circle cx="5.5" cy="17" r="1.7" fill="#2b211a" />

          <!-- Expression -->
          {#if status === 'failed' || status === 'cancelled'}
            <path d="M-2 24.5 Q1.5 22 5 24.5" fill="none" stroke="#6d4c41" stroke-width="1.6" stroke-linecap="round" />
          {:else if status === 'completed' || status === 'completed_with_warnings'}
            <path d="M-3 22.5 Q1.5 27 6 22.5" fill="none" stroke="#6d4c41" stroke-width="1.7" stroke-linecap="round" />
          {:else}
            <path d="M-2 23 Q1.5 25.5 5 23" fill="none" stroke="#6d4c41" stroke-width="1.5" stroke-linecap="round" />
          {/if}

          <!-- Mining helmet & headlamp -->
          <path d="M-12 15 Q-12 1 1 1 Q14 1 14 15 Z" fill="#f2b830" />
          <rect x="-14" y="13" width="30" height="4" rx="2" fill="#d99b1e" />
          <rect x="10" y="6" width="7" height="7" rx="2" fill="#4b5563" />
          <circle cx="16.5" cy="9.5" r="2.8" class="lamp-bulb" />

          <!-- Front articulated arm (shoulder -> upper arm -> forearm -> hand -> pickaxe) -->
          <g class="front-arm" transform="translate(6, 34)">
            <line x1="0" y1="0" x2="10" y2="5" stroke="#f3e5d0" stroke-width="5.2" stroke-linecap="round" />
            <g class="front-forearm" transform="translate(10, 5)">
              <line x1="0" y1="0" x2="10" y2="-10" stroke="#f7cfb0" stroke-width="4.4" stroke-linecap="round" />
              <!-- Hand -->
              <circle cx="10" cy="-10" r="3" fill="#f7cfb0" />
              <!-- Pickaxe -->
              <g class="pickaxe" transform="translate(10, -10)">
                <line x1="-3" y1="3" x2="18" y2="-20" stroke="#8d6e63" stroke-width="3.6" stroke-linecap="round" />
                <path d="M9 -25 Q18 -23 25 -12 Q17 -16 9 -15 Z" fill="#cbd5e1" stroke="#475569" stroke-width="1.1" />
              </g>
            </g>
          </g>
        </g>

        <!-- Legs & sturdy mining boots -->
        <rect x="-7" y="51" width="7" height="12" rx="3" fill="#2d4a58" class="leg-left" />
        <rect x="2" y="51" width="7" height="12" rx="3" fill="#2d4a58" class="leg-right" />
        <rect x="-9" y="60" width="10" height="6" rx="2.5" fill="#4e342e" />
        <rect x="1" y="60" width="10" height="6" rx="2.5" fill="#4e342e" />

        <!-- Impact effects at tunnel wall / strike point -->
        <g class="impact-burst" transform="translate(52, 42)">
          <circle cx="0" cy="0" r="2.6" fill="#ffe066" class="spark s1" />
          <circle cx="5" cy="-5" r="2.1" fill="#ff9e64" class="spark s2" />
          <circle cx="6" cy="5" r="2.2" fill="#cbd5e1" class="spark s3" />
          <circle cx="-2" cy="8" r="2.8" class="dust d1" />
          <circle cx="8" cy="10" r="2.4" class="dust d2" />
        </g>

        <!-- Celebration sparkles when complete -->
        <g class="celebrate-stars">
          <path d="M-20 -2 l2 5 5 2 -5 2 -2 5 -2 -5 -5 -2 5 -2z" fill="#ffe066" />
          <path d="M24 -8 l1.6 4 4 1.6 -4 1.6 -1.6 4 -1.6 -4 -4 -1.6 4 -1.6z" fill="#72e5b2" />
        </g>
      </g>
    </g>
  </svg>

  <div class="miner-caption">
    <span class="caption-text">{caption}</span>
    <span class="caption-right tabular">
      <span class="nugget-badge" title="Gold nuggets collected (1 per completed video)">
        <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
          <polygon points="2,10 6,3 13,5 14,11 7,13" fill="url(#nuggetGold)" stroke="#8a5a08" stroke-width="1" />
        </svg>
        {safeCompleted}
      </span>
      <span class="caption-pct">{Math.round(clamped)}%</span>
    </span>
  </div>
</div>

<style>
  .miner-scene {
    margin: 1rem 0 0.7rem;
    border-radius: var(--radius-md);
    overflow: hidden;
    border: 1px solid var(--border);
    background: var(--bg-elev-2);
  }

  .scene-svg {
    display: block;
    width: 100%;
    height: auto;
    max-height: 138px;
  }

  :global(html[data-theme='dark']) .earth-bg { fill: #181b22; }
  :global(html[data-theme='dark']) .earth-mid { fill: #20242e; }
  :global(html[data-theme='dark']) .tunnel-cavern { fill: #0d1016; }
  :global(html[data-theme='dark']) .rail-bed { fill: #2b3140; }
  :global(html[data-theme='dark']) .rail-line { stroke: #58627a; stroke-width: 1.5; }
  :global(html[data-theme='dark']) .timber { fill: #5e432c; }
  :global(html[data-theme='dark']) .rock-speck { fill: #333949; }
  :global(html[data-theme='dark']) .ore-glint { fill: #e56a4f; opacity: 0.78; }
  :global(html[data-theme='dark']) .dust { fill: #64748b; }

  :global(html[data-theme='light']) .earth-bg { fill: #dfd5c5; }
  :global(html[data-theme='light']) .earth-mid { fill: #d4c7b3; }
  :global(html[data-theme='light']) .tunnel-cavern { fill: #3a312c; }
  :global(html[data-theme='light']) .rail-bed { fill: #594b42; }
  :global(html[data-theme='light']) .rail-line { stroke: #b8a797; stroke-width: 1.5; }
  :global(html[data-theme='light']) .timber { fill: #7c5838; }
  :global(html[data-theme='light']) .rock-speck { fill: #b8a892; }
  :global(html[data-theme='light']) .ore-glint { fill: #c94e35; opacity: 0.85; }
  :global(html[data-theme='light']) .dust { fill: #d6cbb8; }

  .cart-body { fill: #5a6577; stroke: #3a4250; stroke-width: 1.5; }
  .cart-stripe { stroke: #e56a4f; stroke-width: 2.5; }
  .wheel { fill: #2b303a; stroke: #8a94a6; stroke-width: 1.8; }
  .lamp-bulb { fill: #ffe680; }
  .state-stopped .lamp-bulb { fill: #7d8594; }

  .miner-rig {
    transition: transform 700ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .upper-body { transform-origin: 1px 46px; }
  .front-arm { transform-origin: 6px 34px; }
  .front-forearm { transform-origin: 10px 5px; }
  .back-arm { transform-origin: -4px 34px; }
  .leg-left { transform-origin: -3.5px 51px; }
  .leg-right { transform-origin: 5.5px 51px; }
  .impact-burst, .celebrate-stars { opacity: 0; }

  /* Falling nugget animation when a video completes */
  .falling-nugget {
    animation: nugget-drop 850ms cubic-bezier(0.34, 1.45, 0.64, 1) forwards;
  }

  /* Idle / queued */
  .state-idle .upper-body { animation: idle-breathe 2.6s ease-in-out infinite; }
  .state-idle .front-arm { animation: idle-arm 2.6s ease-in-out infinite; }

  /* Walking / downloading: lively stride + gentle pickaxe swing */
  .state-walking .miner-body { animation: walk-bob 0.6s ease-in-out infinite; }
  .state-walking .leg-left { animation: leg-swing-a 0.6s ease-in-out infinite; }
  .state-walking .leg-right { animation: leg-swing-b 0.6s ease-in-out infinite; }
  .state-walking .front-arm { animation: dig-upper-arm 0.9s cubic-bezier(0.4, 0, 0.2, 1) infinite; }
  .state-walking .front-forearm { animation: dig-forearm 0.9s cubic-bezier(0.4, 0, 0.2, 1) infinite; }
  .state-walking .impact-burst { opacity: 1; }
  .state-walking .s1 { animation: spark-pop 0.9s ease-out infinite; }
  .state-walking .s2 { animation: spark-pop 0.9s ease-out 0.05s infinite; }
  .state-walking .s3 { animation: rock-pop 0.9s ease-out infinite; }
  .state-walking .d1 { animation: dust-puff 0.9s ease-out infinite; }

  /* Active digging / compressing: energetic overhead swing & crisp wall impact */
  .state-digging .upper-body { animation: dig-torso 0.68s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .front-arm { animation: dig-upper-arm 0.68s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .front-forearm { animation: dig-forearm 0.68s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .back-arm { animation: dig-back-arm 0.68s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .impact-burst { opacity: 1; }
  .state-digging .s1 { animation: spark-pop 0.68s ease-out infinite; }
  .state-digging .s2 { animation: spark-pop 0.68s ease-out 0.04s infinite; }
  .state-digging .s3 { animation: rock-pop 0.68s ease-out infinite; }
  .state-digging .d1 { animation: dust-puff 0.68s ease-out infinite; }
  .state-digging .d2 { animation: dust-puff 0.68s ease-out 0.06s infinite; }

  .state-packaging .upper-body { animation: walk-bob 0.8s ease-in-out infinite; }
  .state-packaging .front-arm { animation: idle-arm 0.8s ease-in-out infinite; }

  .state-celebrate .miner-body { animation: happy-hop 0.9s ease-in-out infinite; }
  .state-celebrate .front-arm { animation: cheer-arm 0.9s ease-in-out infinite; }
  .state-celebrate .celebrate-stars { opacity: 1; animation: twinkle 1.2s ease-in-out infinite; }

  @keyframes nugget-drop {
    0% { opacity: 0; transform: translate(24px, -24px) scale(0.7); }
    25% { opacity: 1; transform: translate(24px, 14px) scale(1.1); }
    52% { opacity: 1; transform: translate(24px, 2px) scale(0.96); }
    78% { opacity: 1; transform: translate(24px, 13px) scale(1.03); }
    100% { opacity: 0; transform: translate(24px, 12px) scale(0.9); }
  }

  @keyframes idle-breathe {
    0%, 100% { transform: translateY(0px); }
    50% { transform: translateY(-1.8px); }
  }
  @keyframes idle-arm {
    0%, 100% { transform: rotate(-6deg); }
    50% { transform: rotate(4deg); }
  }

  @keyframes walk-bob {
    0%, 100% { transform: translate(0, 38px); }
    50% { transform: translate(0, 35px); }
  }
  @keyframes leg-swing-a {
    0%, 100% { transform: rotate(-14deg); }
    50% { transform: rotate(14deg); }
  }
  @keyframes leg-swing-b {
    0%, 100% { transform: rotate(14deg); }
    50% { transform: rotate(-14deg); }
  }

  /* Overhead wind-up -> forceful downward impact -> return */
  @keyframes dig-torso {
    0%, 100% { transform: rotate(-4deg); }
    32% { transform: rotate(-11deg); }
    58% { transform: rotate(12deg); }
    74% { transform: rotate(8deg); }
  }
  @keyframes dig-upper-arm {
    0%, 100% { transform: rotate(-22deg); }
    32% { transform: rotate(-72deg); }
    58% { transform: rotate(34deg); }
    72% { transform: rotate(26deg); }
  }
  @keyframes dig-forearm {
    0%, 100% { transform: rotate(-10deg); }
    32% { transform: rotate(-38deg); }
    58% { transform: rotate(20deg); }
    72% { transform: rotate(12deg); }
  }
  @keyframes dig-back-arm {
    0%, 100% { transform: rotate(8deg); }
    32% { transform: rotate(-28deg); }
    58% { transform: rotate(22deg); }
  }

  @keyframes spark-pop {
    0%, 52% { opacity: 0; transform: scale(0.3) translate(0, 0); }
    60% { opacity: 1; transform: scale(1.15) translate(6px, -6px); }
    88%, 100% { opacity: 0; transform: scale(0.25) translate(16px, 4px); }
  }
  @keyframes rock-pop {
    0%, 52% { opacity: 0; transform: translate(0, 0); }
    62% { opacity: 0.95; transform: translate(8px, -4px); }
    92%, 100% { opacity: 0; transform: translate(18px, 16px); }
  }
  @keyframes dust-puff {
    0%, 54% { opacity: 0; transform: scale(0.4) translate(0, 0); }
    66% { opacity: 0.45; transform: scale(1.2) translate(2px, -3px); }
    96%, 100% { opacity: 0; transform: scale(1.9) translate(6px, -8px); }
  }

  @keyframes happy-hop {
    0%, 100% { transform: translate(0, 38px); }
    45% { transform: translate(0, 28px); }
  }
  @keyframes cheer-arm {
    0%, 100% { transform: rotate(-42deg); }
    45% { transform: rotate(-68deg); }
  }
  @keyframes twinkle {
    0%, 100% { opacity: 0.4; transform: scale(0.95); }
    50% { opacity: 1; transform: scale(1.08); }
  }

  .miner-caption {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    padding: 0.5rem 0.85rem;
    font-size: 0.82rem;
    color: var(--text-muted);
    border-top: 1px solid var(--border);
  }

  .caption-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .caption-right {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    flex-shrink: 0;
  }

  .nugget-badge {
    display: inline-flex;
    align-items: center;
    gap: 0.28rem;
    padding: 0.14rem 0.5rem;
    border-radius: 999px;
    background: rgba(242, 184, 48, 0.16);
    color: #f2b830;
    font-weight: 640;
  }

  :global(html[data-theme='light']) .nugget-badge {
    background: rgba(180, 118, 12, 0.14);
    color: #8a5a08;
  }

  .caption-pct {
    font-weight: 640;
    color: var(--text);
  }

  @media (prefers-reduced-motion: reduce) {
    .miner-rig { transition: none; }
    .upper-body, .miner-body, .front-arm, .front-forearm, .back-arm,
    .leg-left, .leg-right, .spark, .dust, .celebrate-stars, .falling-nugget {
      animation: none !important;
    }
  }
</style>
