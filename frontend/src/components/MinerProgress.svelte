<script lang="ts">
  let {
    percent = 0,
    status = 'queued',
    encodingMode = 'preserve_source',
  }: {
    percent: number;
    status: string;
    encodingMode?: string;
  } = $props();

  const clamped = $derived(Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0)));

  // Miner travels cleanly from x = 8% (tunnel entrance) to x = 82% (just before the ore cart)
  const minerX = $derived(8 + (clamped / 100) * 74);

  // Excavated tunnel width tracks real progress strictly
  const tunnelW = $derived(Math.max(12, Math.min(92, 12 + (clamped / 100) * 80)));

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
            ? 'Collecting original videos (no compression)'
            : 'Moving forward through the archive tunnel'
          : status === 'encoding'
            ? 'Chipping videos down to size'
            : status === 'packaging'
              ? 'Loading archived gems into the ZIP cart'
              : status === 'completed'
                ? 'Archive complete! All gems safely collected'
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
  aria-label={`${caption} — ${Math.round(clamped)}% complete`}
>
  <svg viewBox="0 0 640 128" preserveAspectRatio="xMidYMid meet" class="scene-svg">
    <defs>
      <linearGradient id="headlampGlow" x1="0" y1="0.5" x2="1" y2="0.5">
        <stop offset="0%" stop-color="#ffd966" stop-opacity="0.55" />
        <stop offset="65%" stop-color="#ffd966" stop-opacity="0.16" />
        <stop offset="100%" stop-color="#ffd966" stop-opacity="0" />
      </linearGradient>
      <clipPath id="excavatedClip">
        <rect x="0" y="18" width={`${tunnelW * 6.4}`} height="92" rx="18" />
      </clipPath>
    </defs>

    <!-- Outer earth / rock strata (unexcavated) -->
    <rect x="0" y="0" width="640" height="128" rx="14" class="earth-bg" />
    <path d="M0 24 Q140 14 280 26 T640 20 L640 128 L0 128 Z" class="earth-mid" />
    <!-- Decorative rock pebbles & unmined ore glints -->
    <circle cx="520" cy="48" r="3.5" class="ore-glint" />
    <circle cx="566" cy="74" r="2.8" class="ore-glint" />
    <circle cx="485" cy="86" r="3" class="rock-speck" />
    <circle cx="430" cy="52" r="4" class="rock-speck" />
    <circle cx="370" cy="92" r="3.2" class="rock-speck" />
    <circle cx="604" cy="44" r="2.5" class="ore-glint" />

    <!-- Excavated tunnel background revealed strictly by real progress -->
    <g clip-path="url(#excavatedClip)">
      <rect x="8" y="20" width="624" height="88" rx="22" class="tunnel-cavern" />
      <!-- Floor rail track -->
      <rect x="14" y="96" width="612" height="5" rx="2.5" class="rail-bed" />
      <line x1="18" y1="96" x2="620" y2="96" class="rail-line" stroke-dasharray="14 8" />
      <!-- Timber support beams -->
      {#each [72, 184, 296, 408, 520] as beamX}
        <rect x={beamX} y="20" width="8" height="76" rx="2" class="timber" opacity="0.5" />
        <rect x={beamX - 8} y="20" width="24" height="6" rx="2" class="timber" opacity="0.55" />
      {/each}
    </g>

    <!-- Tunnel entrance arch -->
    <path d="M12 104 L12 30 Q12 18 28 18 L40 18 L40 28 L26 28 Q22 28 22 34 L22 104 Z" class="timber" />

    <!-- Ore cart waiting at tunnel exit -->
    <g transform="translate(556, 62)" class="ore-cart">
      <!-- Collected gems visible when packaging or complete -->
      {#if clamped >= 75 || status === 'packaging' || status === 'completed' || status === 'completed_with_warnings'}
        <polygon points="10,16 18,4 26,16" class="gem-primary" />
        <polygon points="22,17 31,2 40,17" class="gem-gold" />
        <polygon points="34,16 42,6 49,16" class="gem-teal" />
      {/if}
      <path d="M4 16 L54 16 L48 34 L10 34 Z" class="cart-body" />
      <line x1="10" y1="22" x2="48" y2="22" class="cart-stripe" />
      <circle cx="17" cy="36" r="5" class="wheel" />
      <circle cx="41" cy="36" r="5" class="wheel" />
    </g>

    <!-- Little Girl Miner Character (positioned strictly at minerX%) -->
    <g
      class="miner-rig"
      style={`transform: translateX(${minerX * 6.0}px);`}
    >
      <g class="miner-body" transform="translate(0, 31)">
        <!-- Headlamp warm light cone ahead -->
        {#if status !== 'failed' && status !== 'cancelled'}
          <polygon points="17,13 96,-4 96,46 17,22" fill="url(#headlampGlow)" class="headlamp-beam" />
        {/if}

        <!-- Ponytail peeking out from under helmet -->
        <path d="M-12 18 Q-24 22 -21 34 Q-16 32 -12 27 Z" fill="#6b4226" />

        <!-- Legs & sturdy mining boots -->
        <rect x="-7" y="50" width="7" height="12" rx="3" fill="#2d4a58" class="leg-left" />
        <rect x="2" y="50" width="7" height="12" rx="3" fill="#2d4a58" class="leg-right" />
        <rect x="-9" y="59" width="10" height="6" rx="2.5" fill="#4e342e" />
        <rect x="1" y="59" width="10" height="6" rx="2.5" fill="#4e342e" />

        <!-- Cozy overalls torso & shirt -->
        <rect x="-10" y="31" width="22" height="22" rx="6" fill="#2f7d86" />
        <rect x="-6" y="31" width="14" height="6" rx="2" fill="#f3e5d0" />
        <!-- Tool belt -->
        <rect x="-11" y="45" width="24" height="4.5" rx="2" fill="#5d4037" />
        <rect x="-2" y="44.5" width="6" height="5.5" rx="1" fill="#e5b84b" />

        <!-- Head -->
        <circle cx="1" cy="19" r="12.5" fill="#f7cfb0" />
        <!-- Rosy cheeks -->
        <circle cx="-5" cy="22" r="2.2" fill="#f08b7d" opacity="0.55" />
        <circle cx="8" cy="22" r="2.2" fill="#f08b7d" opacity="0.55" />
        <!-- Eyes -->
        <circle cx="-2.5" cy="18" r="1.7" fill="#2b211a" />
        <circle cx="5.5" cy="18" r="1.7" fill="#2b211a" />
        <!-- Expression -->
        {#if status === 'failed' || status === 'cancelled'}
          <path d="M-2 25.5 Q1.5 23 5 25.5" fill="none" stroke="#6d4c41" stroke-width="1.6" stroke-linecap="round" />
        {:else if status === 'completed' || status === 'completed_with_warnings'}
          <path d="M-3 23.5 Q1.5 28 6 23.5" fill="none" stroke="#6d4c41" stroke-width="1.7" stroke-linecap="round" />
        {:else}
          <path d="M-2 24 Q1.5 26.5 5 24" fill="none" stroke="#6d4c41" stroke-width="1.5" stroke-linecap="round" />
        {/if}

        <!-- Cute yellow mining helmet & headlamp -->
        <path d="M-12 16 Q-12 2 1 2 Q14 2 14 16 Z" fill="#f2b830" />
        <rect x="-14" y="14" width="30" height="4" rx="2" fill="#d99b1e" />
        <!-- Headlamp housing & glowing bulb -->
        <rect x="10" y="7" width="7" height="7" rx="2" fill="#4b5563" />
        <circle cx="16.5" cy="10.5" r="2.7" class="lamp-bulb" />

        <!-- Pickaxe arm -->
        <g class="pickaxe-arm" transform="translate(8, 36)">
          <line x1="0" y1="0" x2="17" y2="-16" stroke="#8d6e63" stroke-width="3.6" stroke-linecap="round" />
          <path d="M10 -22 Q18 -20 24 -10 Q17 -14 10 -13 Z" fill="#c7d0db" stroke="#64748b" stroke-width="1" />
        </g>

        <!-- Sparks & pebbles when actively digging/encoding -->
        <g class="dig-sparks" transform="translate(32, 22)">
          <circle cx="2" cy="-2" r="2.1" fill="#ffd966" class="spark spark-1" />
          <circle cx="7" cy="4" r="1.8" fill="#ff9e64" class="spark spark-2" />
          <circle cx="0" cy="7" r="1.6" fill="#ffd966" class="spark spark-3" />
        </g>

        <!-- Celebration sparkles when complete -->
        <g class="celebrate-stars">
          <path d="M-18 2 l2 5 5 2 -5 2 -2 5 -2 -5 -5 -2 5 -2z" fill="#ffd966" />
          <path d="M22 -4 l1.6 4 4 1.6 -4 1.6 -1.6 4 -1.6 -4 -4 -1.6 4 -1.6z" fill="#72e5b2" />
        </g>
      </g>
    </g>
  </svg>

  <div class="miner-caption">
    <span class="caption-text">{caption}</span>
    <span class="caption-pct tabular">{Math.round(clamped)}%</span>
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
    max-height: 126px;
  }

  /* Theme-aware subterranean palette */
  :global(html[data-theme='dark']) .earth-bg { fill: #181b22; }
  :global(html[data-theme='dark']) .earth-mid { fill: #20242e; }
  :global(html[data-theme='dark']) .tunnel-cavern { fill: #0d1016; }
  :global(html[data-theme='dark']) .rail-bed { fill: #2b3140; }
  :global(html[data-theme='dark']) .rail-line { stroke: #58627a; stroke-width: 1.5; }
  :global(html[data-theme='dark']) .timber { fill: #5e432c; }
  :global(html[data-theme='dark']) .rock-speck { fill: #333949; }
  :global(html[data-theme='dark']) .ore-glint { fill: #e56a4f; opacity: 0.75; }

  :global(html[data-theme='light']) .earth-bg { fill: #dfd5c5; }
  :global(html[data-theme='light']) .earth-mid { fill: #d4c7b3; }
  :global(html[data-theme='light']) .tunnel-cavern { fill: #3a312c; }
  :global(html[data-theme='light']) .rail-bed { fill: #594b42; }
  :global(html[data-theme='light']) .rail-line { stroke: #b8a797; stroke-width: 1.5; }
  :global(html[data-theme='light']) .timber { fill: #7c5838; }
  :global(html[data-theme='light']) .rock-speck { fill: #b8a892; }
  :global(html[data-theme='light']) .ore-glint { fill: #c94e35; opacity: 0.85; }

  .cart-body { fill: #5a6577; stroke: #3a4250; stroke-width: 1.5; }
  .cart-stripe { stroke: #e56a4f; stroke-width: 2.5; }
  .wheel { fill: #2b303a; stroke: #8a94a6; stroke-width: 1.8; }
  .gem-primary { fill: #e56a4f; }
  .gem-gold { fill: #f2b830; }
  .gem-teal { fill: #4fd1c5; }
  .lamp-bulb { fill: #ffe680; }
  .state-stopped .lamp-bulb { fill: #7d8594; }

  .miner-rig {
    transition: transform 650ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .dig-sparks,
  .celebrate-stars {
    opacity: 0;
  }

  .pickaxe-arm {
    transform-origin: 0px 0px;
  }

  /* Animations mapped strictly to actual job states */
  .state-idle .miner-body {
    animation: idle-breathe 2.6s ease-in-out infinite;
  }

  .state-walking .miner-body {
    animation: walk-bob 0.65s ease-in-out infinite;
  }

  .state-digging .pickaxe-arm {
    animation: pick-swing 0.55s ease-in-out infinite;
  }
  .state-digging .dig-sparks {
    opacity: 1;
  }
  .state-digging .spark-1 { animation: spark-pop 0.55s ease-out infinite; }
  .state-digging .spark-2 { animation: spark-pop 0.55s ease-out 0.14s infinite; }
  .state-digging .spark-3 { animation: spark-pop 0.55s ease-out 0.28s infinite; }

  .state-packaging .miner-body {
    animation: walk-bob 0.8s ease-in-out infinite;
  }

  .state-celebrate .miner-body {
    animation: happy-hop 0.9s ease-in-out infinite;
  }
  .state-celebrate .celebrate-stars {
    opacity: 1;
    animation: twinkle 1.3s ease-in-out infinite;
  }

  @keyframes idle-breathe {
    0%, 100% { transform: translate(0, 31px); }
    50% { transform: translate(0, 29px); }
  }

  @keyframes walk-bob {
    0%, 100% { transform: translate(0, 31px); }
    50% { transform: translate(0, 27.5px); }
  }

  @keyframes pick-swing {
    0%, 100% { transform: translate(8px, 36px) rotate(-18deg); }
    45% { transform: translate(8px, 36px) rotate(42deg); }
  }

  @keyframes spark-pop {
    0% { opacity: 0; transform: scale(0.4) translate(0, 0); }
    35% { opacity: 1; transform: scale(1.1) translate(5px, -5px); }
    100% { opacity: 0; transform: scale(0.3) translate(12px, 6px); }
  }

  @keyframes happy-hop {
    0%, 100% { transform: translate(0, 31px); }
    45% { transform: translate(0, 22px); }
  }

  @keyframes twinkle {
    0%, 100% { opacity: 0.45; transform: scale(0.95); }
    50% { opacity: 1; transform: scale(1.06); }
  }

  .miner-caption {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.75rem;
    padding: 0.48rem 0.85rem;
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

  .caption-pct {
    font-weight: 620;
    color: var(--text);
    flex-shrink: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .miner-rig { transition: none; }
    .miner-body,
    .pickaxe-arm,
    .spark,
    .celebrate-stars {
      animation: none !important;
    }
  }
</style>
