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

  const isPackaging = $derived(status === 'packaging' || status === 'validating');
  const isCompleted = $derived(status === 'completed' || status === 'completed_with_warnings');
  const isStopped = $derived(status === 'failed' || status === 'cancelled');
  const isPushingOut = $derived(isPackaging || isCompleted);
  const clamped = $derived(
    isCompleted
      ? Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 100))
      : Math.max(0, Math.min(99, Number.isFinite(percent) ? percent : 0))
  );

  const safeCompleted = $derived(Math.max(0, Math.floor(Number.isFinite(completedVideos) ? completedVideos : 0)));

  // During mining, miner advances right from x=126 to x=512 (cart trails behind her on the left).
  // During packaging, she turns around to face the mine entrance and pushes the cart back out to x=166.
  // Once completed, she and her cart rest proudly at the sunlit mine exit (x=152).
  const minerX = $derived(
    isCompleted
      ? 152
      : isPackaging
        ? 168
        : 126 + (clamped / 100) * 386
  );

  // Keep the excavated tunnel revealed during packaging/completed so the exit path is visible.
  const tunnelEnd = $derived(
    isPushingOut ? 626 : Math.max(158, Math.min(626, minerX + 68))
  );

  // Track persisted completed count strictly per job so replayed SSE events NEVER duplicate nuggets.
  let seenKey = $state('');
  let seenCompleted = $state(0);
  let dropBurst = $state<number[]>([]);
  let dropSeq = 0;

  $effect(() => {
    const key = jobKey || 'default';
    const cur = safeCompleted;

    if (key !== seenKey) {
      seenKey = key;
      seenCompleted = cur;
      dropBurst = [];
      return;
    }

    if (cur > seenCompleted && !isPushingOut) {
      const added = Math.min(3, cur - seenCompleted);
      seenCompleted = cur;
      const newIds: number[] = [];
      for (let i = 0; i < added; i++) {
        dropSeq += 1;
        newIds.push(dropSeq);
      }
      dropBurst = [...dropBurst, ...newIds];
      const timer = setTimeout(() => {
        dropBurst = dropBurst.filter((id) => !newIds.includes(id));
      }, 920);
      return () => clearTimeout(timer);
    } else if (cur !== seenCompleted) {
      seenCompleted = cur;
    }
  });

  // Up to 14 crisp nugget polygons in the cart (never hundreds/thousands of SVG nodes)
  const nuggetSlots = [
    { x: 10, y: 16 }, { x: 20, y: 17 }, { x: 30, y: 16 }, { x: 39, y: 17 },
    { x: 15, y: 11 }, { x: 25, y: 11 }, { x: 35, y: 11 },
    { x: 19, y: 6 },  { x: 29, y: 6 },
    { x: 12, y: 7 },  { x: 36, y: 7 },
    { x: 24, y: 2 },  { x: 16, y: 3 },  { x: 32, y: 3 },
  ];
  const visibleNuggets = $derived(nuggetSlots.slice(0, Math.min(safeCompleted, nuggetSlots.length)));

  const stateClass = $derived(
    status === 'encoding'
      ? 'state-digging'
      : status === 'downloading'
        ? 'state-walking'
        : status === 'packaging'
          ? 'state-packaging'
          : status === 'validating'
            ? 'state-packaging'
            : status === 'completed'
            ? 'state-celebrate'
            : status === 'completed_with_warnings'
              ? 'state-celebrate state-warnings'
              : isStopped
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
            ? 'Advancing through the tunnel and collecting original videos'
            : 'Advancing through the archive tunnel'
          : status === 'encoding'
            ? 'Swinging hard — refining videos inside the cavern'
            : status === 'packaging'
              ? 'Compressing gold nuggets into your ZIP and pushing the cart out...'
              : status === 'validating'
                ? 'Checking the ZIP archive integrity before leaving the mine...'
                : status === 'completed'
                ? 'Out of the mine! Your ZIP archive is ready to download'
                : status === 'completed_with_warnings'
                  ? 'Archive ready at the exit (some items were skipped)'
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
  aria-label={`${caption} — ${Math.round(clamped)}% overall progress, ${safeCompleted} completed video${safeCompleted === 1 ? '' : 's'}`}
>
  <svg viewBox="0 0 640 150" preserveAspectRatio="xMidYMid meet" class="scene-svg" aria-hidden="true" focusable="false">
    <defs>
      <linearGradient id="minerHeadlamp" x1="0" y1="0.5" x2="1" y2="0.5">
        <stop offset="0%" stop-color="#ffe47a" stop-opacity="0.56" />
        <stop offset="60%" stop-color="#ffe47a" stop-opacity="0.16" />
        <stop offset="100%" stop-color="#ffe47a" stop-opacity="0" />
      </linearGradient>
      <linearGradient id="exitDaylight" x1="0" y1="0.5" x2="1" y2="0.5">
        <stop offset="0%" stop-color="#8be9b8" stop-opacity="0.34" />
        <stop offset="55%" stop-color="#ffe699" stop-opacity="0.14" />
        <stop offset="100%" stop-color="#ffe699" stop-opacity="0" />
      </linearGradient>
      <linearGradient id="nuggetGold" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="#fff099" />
        <stop offset="50%" stop-color="#f2b830" />
        <stop offset="100%" stop-color="#b8760d" />
      </linearGradient>
      <linearGradient id="zipBody" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#58c796" />
        <stop offset="100%" stop-color="#2c8f66" />
      </linearGradient>
      <filter id="goldGlow" x="-40%" y="-40%" width="180%" height="180%">
        <feGaussianBlur stdDeviation="2.4" result="blur" />
        <feMerge>
          <feMergeNode in="blur" />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <clipPath id="minerTunnelClip">
        <rect x="0" y="18" width={tunnelEnd} height="106" rx="18" />
      </clipPath>
    </defs>

    <!-- Unexcavated earth background -->
    <rect x="0" y="0" width="640" height="150" rx="14" class="earth-bg" />
    <path d="M0 24 Q160 12 320 26 T640 18 L640 150 L0 150 Z" class="earth-mid" />
    <circle cx="585" cy="48" r="3" class="ore-glint" />
    <circle cx="545" cy="88" r="3.4" class="rock-speck" />
    <circle cx="608" cy="80" r="2.8" class="ore-glint" />
    <circle cx="495" cy="42" r="3.5" class="rock-speck" />
    <circle cx="430" cy="100" r="3.2" class="rock-speck" />
    <circle cx="350" cy="52" r="2.8" class="ore-glint" />

    <!-- Excavated tunnel revealed strictly by real progress -->
    <g clip-path="url(#minerTunnelClip)">
      <rect x="8" y="20" width="624" height="102" rx="22" class="tunnel-cavern" />
      <!-- Warm daylight glow coming in from mine entrance -->
      <rect x="10" y="22" width="165" height="98" rx="18" fill="url(#exitDaylight)" />
      <!-- Timber beams -->
      {#each [96, 208, 320, 432, 544] as beamX}
        <rect x={beamX} y="20" width="8" height="92" rx="2" class="timber" opacity="0.46" />
        <rect x={beamX - 8} y="20" width="24" height="6" rx="2" class="timber" opacity="0.54" />
      {/each}
      <!-- Mine floor & rail -->
      <rect x="14" y="112" width="612" height="5.5" rx="2.5" class="rail-bed" />
      <line x1="18" y1="112" x2="620" y2="112" class="rail-line" stroke-dasharray="14 8" />
    </g>

    <!-- Exterior daylight patch & mine entrance arch on the left -->
    <path d="M12 118 L12 30 Q12 18 28 18 L44 18 L44 28 L27 28 Q22 28 22 34 L22 118 Z" class="timber" />
    <rect x="8" y="117" width="38" height="5" rx="2" class="exit-ground" />
    <!-- Tiny sign showing mine exit -->
    <g class="exit-sign" transform="translate(26, 20)">
      <rect x="0" y="0" width="30" height="12" rx="3" fill="#2c8f66" opacity={isPushingOut ? 1 : 0.45} />
      <text x="15" y="8.8" text-anchor="middle" font-size="6.8" font-weight="700" fill="#fff" letter-spacing="0.4">EXIT</text>
    </g>

    <!-- Moving rig: cart + articulated miner synced to real minerX -->
    <g class="miner-rig" style={`transform: translateX(${minerX}px);`}>
      <!-- Ground contact shadows -->
      <ellipse cx="-52" cy="113" rx="24" ry="3.2" fill="#000" opacity="0.28" />
      <ellipse cx="0" cy="113" rx="14" ry="2.8" fill="#000" opacity="0.28" />

      <!-- Mining cart (always rides on the left of the miner: behind while digging, in front while pushing out!) -->
      <g transform="translate(-78, 70)">
        <g class="cart-bob">
          <!-- Push handle connecting directly toward the miner's hands when pushing out -->
          <path d="M49 19 L59 19 L59 24" fill="none" stroke="#8a94a6" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" />
          <!-- Tow line visible only while mining forward -->
          <line
            x1="50"
            y1="22"
            x2="70"
            y2="20"
            stroke="#9a7b6c"
            stroke-width="2"
            stroke-dasharray="4 2"
            opacity={isPushingOut ? 0 : 0.72}
          />

          <!-- Gold nuggets inside cart (converge & fade during packaging -> ZIP icon!) -->
          <g class="nugget-pile">
            {#each visibleNuggets as n, i (i)}
              <polygon
                class="pile-nugget"
                style={`--nx: ${24 - n.x}px; --ny: ${11 - n.y}px;`}
                points={`${n.x - 4},${n.y + 4} ${n.x},${n.y - 3} ${n.x + 5},${n.y + 1} ${n.x + 3},${n.y + 6} ${n.x - 3},${n.y + 6}`}
                fill="url(#nuggetGold)"
                stroke="#8a5a08"
                stroke-width="0.7"
              />
            {/each}
          </g>

          <!-- Animated falling gold nugget(s) when a video completes -->
          {#each dropBurst as id (id)}
            <g class="falling-nugget">
              <polygon
                points="-5,3 0,-5 6,0 4,6 -4,6"
                fill="url(#nuggetGold)"
                stroke="#8a5a08"
                stroke-width="0.9"
              />
            </g>
          {/each}

          <!-- Single ZIP archive icon revealed as gold nuggets merge during packaging/completed -->
          <g transform="translate(26, 2)">
            <g class="zip-icon-group">
              <!-- Soft aura -->
              <circle cx="0" cy="0" r="16" fill="#51b98b" opacity="0.2" class="zip-halo" />
              <!-- Archive folder/file body -->
              <rect x="-11" y="-14" width="22" height="26" rx="4" fill="url(#zipBody)" stroke="#164e36" stroke-width="1.4" />
              <!-- Corner fold -->
              <path d="M5 -14 L11 -8 L5 -8 Z" fill="#a7f3d0" opacity="0.85" />
              <!-- Zipper teeth down the center -->
              <rect x="-2.1" y="-11" width="4.2" height="2.6" rx="0.5" fill="#e2fff1" />
              <rect x="-2.1" y="-7.2" width="4.2" height="2.6" rx="0.5" fill="#e2fff1" />
              <rect x="-2.1" y="-3.4" width="4.2" height="2.6" rx="0.5" fill="#e2fff1" />
              <!-- Zipper pull tab -->
              <rect x="-3.4" y="0.2" width="6.8" height="7" rx="1.6" fill="#fef08a" stroke="#854d0e" stroke-width="0.9" />
              <circle cx="0" cy="3.7" r="1.4" fill="#854d0e" />
              <!-- Small ZIP label -->
              <text x="0" y="10.2" text-anchor="middle" font-size="4.4" font-weight="800" fill="#ecfdf5" letter-spacing="0.3">ZIP</text>
              {#if status === 'completed_with_warnings'}
                <circle cx="10.5" cy="-11" r="4.5" fill="#f5b342" stroke="#451a03" stroke-width="0.9" />
                <text x="10.5" y="-8.5" text-anchor="middle" font-size="6.4" font-weight="900" fill="#1c1917">!</text>
              {:else if status === 'completed'}
                <circle cx="10.5" cy="-11" r="4.5" fill="#4ade80" stroke="#14532d" stroke-width="0.9" />
                <path d="M8.3 -11 L9.9 -9.4 L12.9 -12.6" fill="none" stroke="#052e16" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
              {/if}
            </g>
          </g>

          <!-- Cart tub -->
          <path d="M2 18 L50 18 L44 36 L8 36 Z" class="cart-body" />
          <line x1="7" y1="24" x2="45" y2="24" class="cart-stripe" />
          <rect x="2" y="16" width="48" height="3.5" rx="1.5" class="cart-rim" />

          <!-- Spoked rotating wheels (outer translate + inner rotate around 0,0!) -->
          <g transform="translate(15, 38)">
            <g class="wheel-spin">
              <circle cx="0" cy="0" r="5.5" class="wheel" />
              <line x1="-4" y1="0" x2="4" y2="0" stroke="#cbd5e1" stroke-width="1.2" />
              <line x1="0" y1="-4" x2="0" y2="4" stroke="#cbd5e1" stroke-width="1.2" />
              <circle cx="0" cy="0" r="1.5" fill="#e56a4f" />
            </g>
          </g>
          <g transform="translate(37, 38)">
            <g class="wheel-spin">
              <circle cx="0" cy="0" r="5.5" class="wheel" />
              <line x1="-4" y1="0" x2="4" y2="0" stroke="#cbd5e1" stroke-width="1.2" />
              <line x1="0" y1="-4" x2="0" y2="4" stroke="#cbd5e1" stroke-width="1.2" />
              <circle cx="0" cy="0" r="1.5" fill="#e56a4f" />
            </g>
          </g>
        </g>
      </g>

      <!-- Articulated Little Girl Miner (faces right while mining; flips cleanly left to push cart!) -->
      <g transform="translate(0, 44)">
        <g class="miner-facing">
          <!-- Warm headlamp cone ahead of her -->
          {#if !isStopped}
            <polygon points="15,12 104,-8 104,52 15,24" fill="url(#minerHeadlamp)" class="headlamp-beam" />
          {/if}

          <g class="miner-bob">
            <!-- Grounded Legs (outer translate at hip, inner rotate around 0,0!) -->
            <g transform="translate(-4, 49)">
              <g class="leg-a-rot">
                <rect x="-3.5" y="0" width="7" height="14" rx="3" fill="#2d4a58" />
                <rect x="-4.5" y="12" width="10.5" height="6" rx="2.5" fill="#4e342e" />
                <rect x="-4.5" y="16" width="10.5" height="2" rx="1" fill="#2b1b17" />
              </g>
            </g>
            <g transform="translate(4, 49)">
              <g class="leg-b-rot">
                <rect x="-3.5" y="0" width="7" height="14" rx="3" fill="#263f4c" />
                <rect x="-4.5" y="12" width="10.5" height="6" rx="2.5" fill="#4e342e" />
                <rect x="-4.5" y="16" width="10.5" height="2" rx="1" fill="#2b1b17" />
              </g>
            </g>

            <!-- Torso anchor at hips (0, 49) -->
            <g transform="translate(0, 49)">
              <g class="torso-rot">
                <!-- Back arm anchored at back shoulder (-5, -15) -->
                <g transform="translate(-5, -15)">
                  <g class="back-arm-rot">
                    <line x1="0" y1="0" x2="8" y2="8" stroke="#e5d0b4" stroke-width="5.2" stroke-linecap="round" />
                    <g transform="translate(8, 8)">
                      <g class="back-forearm-rot">
                        <line x1="0" y1="0" x2="10" y2="-3" stroke="#f7cfb0" stroke-width="4.4" stroke-linecap="round" />
                        <circle cx="10" cy="-3" r="3" fill="#f7cfb0" stroke="#c89572" stroke-width="0.6" />
                      </g>
                    </g>
                  </g>
                </g>

                <!-- Backpack (holds tucked pickaxe during pushing/completed!) -->
                <rect x="-15" y="-17" width="8" height="16" rx="3" fill="#7c5032" stroke="#4a2e1a" stroke-width="1" />
                {#if isPushingOut}
                  <!-- Pickaxe visibly tucked diagonally behind her backpack -->
                  <g transform="translate(-14, -12) rotate(-32)">
                    <line x1="0" y1="10" x2="0" y2="-16" stroke="#8d6e63" stroke-width="3.2" stroke-linecap="round" />
                    <path d="M-9 -17 Q0 -21 9 -14 Q0 -14 -9 -13 Z" fill="#cbd5e1" stroke="#475569" stroke-width="0.9" />
                  </g>
                {/if}

                <!-- Overall torso & shirt -->
                <rect x="-10" y="-19" width="21" height="22" rx="6" fill="#2f7d86" />
                <rect x="-6" y="-19" width="13" height="6" rx="2" fill="#f3e5d0" />
                <rect x="-6" y="-19" width="3.5" height="9" fill="#236168" />
                <rect x="3.5" y="-19" width="3.5" height="9" fill="#236168" />
                <!-- Tool belt -->
                <rect x="-11" y="-4" width="23" height="4.5" rx="2" fill="#5d4037" />
                <rect x="-2" y="-4.5" width="6" height="5.5" rx="1" fill="#e5b84b" />

                <!-- Head anchor at neck (1, -20) -->
                <g transform="translate(1, -20)">
                  <g class="head-rot">
                    <!-- Ponytail -->
                    <path d="M-11 -11 Q-25 -7 -20 7 Q-14 4 -11 -2 Z" fill="#6b4226" />
                    <!-- Face -->
                    <circle cx="0" cy="-11" r="12.5" fill="#f7cfb0" />
                    <circle cx="-5.5" cy="-8" r="2.2" fill="#f08b7d" opacity="0.55" />
                    <circle cx="7.5" cy="-8" r="2.2" fill="#f08b7d" opacity="0.55" />
                    <circle cx="-2.5" cy="-12" r="1.7" fill="#2b211a" />
                    <circle cx="5.5" cy="-12" r="1.7" fill="#2b211a" />
                    <!-- Expression -->
                    {#if isStopped}
                      <path d="M-2.5 -4.5 Q1.5 -7 5.5 -4.5" fill="none" stroke="#6d4c41" stroke-width="1.6" stroke-linecap="round" />
                    {:else if isCompleted}
                      <path d="M-3 -6.5 Q1.5 -1.5 6.5 -6.5" fill="none" stroke="#6d4c41" stroke-width="1.8" stroke-linecap="round" />
                    {:else}
                      <path d="M-2 -6 Q1.5 -3.5 5 -6" fill="none" stroke="#6d4c41" stroke-width="1.5" stroke-linecap="round" />
                    {/if}
                    <!-- Helmet & headlamp -->
                    <path d="M-13 -14 Q-13 -28 0 -28 Q13 -28 13 -14 Z" fill="#f2b830" />
                    <rect x="-15" y="-16" width="30" height="4" rx="2" fill="#d99b1e" />
                    <rect x="9" y="-23" width="7" height="7" rx="2" fill="#4b5563" />
                    <circle cx="15.5" cy="-19.5" r="2.9" class="lamp-bulb" />
                  </g>
                </g>

                <!-- FRONT ARM: mathematically locked shoulder -> elbow -> wrist -> pickaxe shaft -> gripping fist -->
                <g transform="translate(5, -14)">
                  <g class="upper-arm-rot">
                    <line x1="0" y1="0" x2="10" y2="7" stroke="#f3e5d0" stroke-width="5.6" stroke-linecap="round" />
                    <!-- Elbow joint at (10, 7) -->
                    <g transform="translate(10, 7)">
                      <g class="forearm-rot">
                        <line x1="0" y1="0" x2="10" y2="-7" stroke="#f7cfb0" stroke-width="4.8" stroke-linecap="round" />
                        <!-- Wrist / Hand joint at (10, -7) -->
                        <g transform="translate(10, -7)">
                          <g class="wrist-rot">
                            {#if !isPushingOut}
                              <!-- Pickaxe shaft passes DIRECTLY through hand center (0, 0) -->
                              <line x1="-7" y1="8" x2="21" y2="-23" stroke="#795548" stroke-width="3.8" stroke-linecap="round" />
                              <line x1="-7" y1="8" x2="21" y2="-23" stroke="#a17b68" stroke-width="1.2" stroke-linecap="round" opacity="0.55" />
                              <!-- Steel pickaxe head securely mounted near tip (18, -19.5) -->
                              <path
                                d="M7 -24 Q18 -26 28 -14 Q19 -17 11 -16 Z"
                                fill="#cbd5e1"
                                stroke="#334155"
                                stroke-width="1.2"
                                stroke-linejoin="round"
                              />
                              <circle cx="17.8" cy="-19.6" r="2.1" fill="#475569" />
                            {/if}
                            <!-- Gripping fist rendered OVER the shaft so hand visibly wraps around it -->
                            <circle cx="0" cy="0" r="3.6" fill="#f7cfb0" stroke="#c89572" stroke-width="0.7" />
                            {#if !isPushingOut}
                              <path d="M-2.2 -1.2 Q0.5 -2.8 2.6 -0.8" fill="none" stroke="#c89572" stroke-width="1.1" stroke-linecap="round" />
                              <path d="M-1.8 1.2 Q0.8 0 2.4 1.6" fill="none" stroke="#c89572" stroke-width="1" stroke-linecap="round" />
                            {/if}
                          </g>
                        </g>
                      </g>
                    </g>
                  </g>
                </g>
              </g>
            </g>
          </g>

          <!-- Impact sparks, rock chips & dust puffs aligned to wall contact point -->
          <g transform="translate(51, 36)">
            <g class="impact-burst">
              <circle cx="0" cy="0" r="2.7" fill="#ffe066" class="spark s1" />
              <circle cx="4" cy="-5" r="2.1" fill="#ff9e64" class="spark s2" />
              <polygon points="0,-2 3,0 2,3 -2,2" fill="#cbd5e1" class="rock r1" />
              <circle cx="-1" cy="6" r="3" class="dust d1" />
              <circle cx="7" cy="9" r="2.6" class="dust d2" />
            </g>
          </g>

          <!-- Celebration stars at the sunlit exit -->
          <g class="celebrate-stars">
            <path d="M-18 -8 l2 5 5 2 -5 2 -2 5 -2 -5 -5 -2 5 -2z" fill="#ffe066" />
            <path d="M22 -14 l1.6 4 4 1.6 -4 1.6 -1.6 4 -1.6 -4 -4 -1.6 4 -1.6z" fill="#72e5b2" />
          </g>
        </g>
      </g>
    </g>
  </svg>

  <div class="miner-caption">
    <span class="caption-text">{caption}</span>
    <span class="caption-right tabular">
      <span class="nugget-badge" title="Completed videos collected (preserved through ZIP packaging)">
        {#if isPushingOut}
          <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
            <rect x="2.5" y="1.5" width="11" height="13" rx="2" fill="#46b586" stroke="#164e36" stroke-width="1" />
            <rect x="6.7" y="3" width="2.6" height="2" fill="#ecfdf5" />
            <rect x="6.7" y="6" width="2.6" height="2" fill="#ecfdf5" />
            <rect x="6" y="9" width="4" height="3.2" rx="0.8" fill="#fef08a" stroke="#854d0e" stroke-width="0.7" />
          </svg>
        {:else}
          <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
            <polygon points="2,10 6,3 13,5 14,11 7,13" fill="url(#nuggetGold)" stroke="#8a5a08" stroke-width="1" />
          </svg>
        {/if}
        {safeCompleted}
      </span>
      <span class="caption-pct">{isCompleted ? '100%' : `${Math.min(99, Math.round(clamped))}%`}</span>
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
    max-height: 150px;
  }

  :global(html[data-theme='dark']) .earth-bg { fill: #181b22; }
  :global(html[data-theme='dark']) .earth-mid { fill: #20242e; }
  :global(html[data-theme='dark']) .tunnel-cavern { fill: #0d1016; }
  :global(html[data-theme='dark']) .rail-bed { fill: #2b3140; }
  :global(html[data-theme='dark']) .rail-line { stroke: #58627a; stroke-width: 1.5; }
  :global(html[data-theme='dark']) .timber { fill: #5e432c; }
  :global(html[data-theme='dark']) .exit-ground { fill: #334e40; }
  :global(html[data-theme='dark']) .rock-speck { fill: #333949; }
  :global(html[data-theme='dark']) .ore-glint { fill: #e56a4f; opacity: 0.78; }
  :global(html[data-theme='dark']) .dust { fill: #7b889e; }

  :global(html[data-theme='light']) .earth-bg { fill: #dfd5c5; }
  :global(html[data-theme='light']) .earth-mid { fill: #d4c7b3; }
  :global(html[data-theme='light']) .tunnel-cavern { fill: #332a25; }
  :global(html[data-theme='light']) .rail-bed { fill: #594b42; }
  :global(html[data-theme='light']) .rail-line { stroke: #b8a797; stroke-width: 1.5; }
  :global(html[data-theme='light']) .timber { fill: #7c5838; }
  :global(html[data-theme='light']) .exit-ground { fill: #4f7d64; }
  :global(html[data-theme='light']) .rock-speck { fill: #b8a892; }
  :global(html[data-theme='light']) .ore-glint { fill: #c94e35; opacity: 0.85; }
  :global(html[data-theme='light']) .dust { fill: #d6cbb8; }

  .cart-body { fill: #5a6577; stroke: #2c3340; stroke-width: 1.4; }
  .cart-rim { fill: #7b879a; }
  .cart-stripe { stroke: #e56a4f; stroke-width: 2.5; }
  .wheel { fill: #232833; stroke: #94a3b8; stroke-width: 1.6; }
  .lamp-bulb { fill: #ffe680; }
  .state-stopped .lamp-bulb { fill: #7d8594; }

  /* Rig movement: smooth forward progress during mining, smooth return exit during packaging */
  .miner-rig {
    transition: transform 720ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .state-packaging .miner-rig {
    transition: transform 2400ms cubic-bezier(0.4, 0, 0.2, 1);
  }

  /* Every rotating joint uses an outer SVG translate wrapper + inner origin (0, 0) for universal accuracy */
  .miner-facing {
    transform-origin: 0 0;
    transition: transform 420ms cubic-bezier(0.4, 0, 0.2, 1);
  }
  .state-packaging .miner-facing,
  .state-celebrate .miner-facing {
    transform: scaleX(-1);
  }

  .torso-rot,
  .head-rot,
  .upper-arm-rot,
  .forearm-rot,
  .wrist-rot,
  .back-arm-rot,
  .back-forearm-rot,
  .leg-a-rot,
  .leg-b-rot,
  .wheel-spin,
  .zip-icon-group {
    transform-origin: 0px 0px;
  }

  .impact-burst,
  .celebrate-stars {
    opacity: 0;
  }

  /* ZIP icon hidden while mining, blooms as nuggets converge during packaging/completed */
  .zip-icon-group {
    opacity: 0;
    transform: scale(0.18);
    transition: opacity 420ms ease 360ms, transform 560ms cubic-bezier(0.16, 1, 0.3, 1) 360ms;
  }
  .state-packaging .zip-icon-group,
  .state-celebrate .zip-icon-group {
    opacity: 1;
    transform: scale(1);
  }
  .state-packaging .zip-halo {
    animation: zip-pulse 1.5s ease-in-out infinite;
  }

  /* Gold nuggets converge to cart center & shrink as they merge into the ZIP archive icon */
  .pile-nugget {
    transition: transform 520ms cubic-bezier(0.55, 0, 0.85, 0.35), opacity 420ms ease 260ms, filter 300ms ease;
  }
  .state-packaging .pile-nugget,
  .state-celebrate .pile-nugget {
    transform: translate(var(--nx), var(--ny)) scale(0.15);
    opacity: 0;
    filter: url(#goldGlow);
  }

  .falling-nugget {
    animation: nugget-drop 860ms cubic-bezier(0.16, 1, 0.3, 1) forwards;
  }

  /* Idle / queued */
  .state-idle .torso-rot { animation: idle-breathe 2.6s ease-in-out infinite; }
  .state-idle .upper-arm-rot { animation: idle-arm 2.6s ease-in-out infinite; }

  /* Walking / downloading: energetic stride + pickaxe swing + rolling cart */
  .state-walking .miner-bob { animation: walk-bob 0.64s ease-in-out infinite; }
  .state-walking .cart-bob { animation: cart-bump 0.64s ease-in-out infinite; }
  .state-walking .wheel-spin { animation: wheel-fwd 0.9s linear infinite; }
  .state-walking .leg-a-rot { animation: leg-a 0.64s ease-in-out infinite; }
  .state-walking .leg-b-rot { animation: leg-b 0.64s ease-in-out infinite; }
  .state-walking .torso-rot { animation: dig-torso 0.96s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-walking .upper-arm-rot { animation: dig-upper 0.96s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-walking .forearm-rot { animation: dig-fore 0.96s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-walking .wrist-rot { animation: dig-wrist 0.96s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-walking .impact-burst { opacity: 1; }
  .state-walking .s1 { animation: spark-pop 0.96s ease-out infinite; }
  .state-walking .s2 { animation: spark-pop 0.96s ease-out 0.05s infinite; }
  .state-walking .r1 { animation: rock-pop 0.96s ease-out infinite; }
  .state-walking .d1 { animation: dust-puff 0.96s ease-out infinite; }

  /* Active digging / compressing: crisp overhead wind-up & forceful wall strike */
  .state-digging .torso-rot { animation: dig-torso 0.72s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .head-rot { animation: dig-head 0.72s ease-in-out infinite; }
  .state-digging .upper-arm-rot { animation: dig-upper 0.72s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .forearm-rot { animation: dig-fore 0.72s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .wrist-rot { animation: dig-wrist 0.72s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .back-arm-rot { animation: dig-back 0.72s cubic-bezier(0.45, 0, 0.2, 1) infinite; }
  .state-digging .impact-burst { opacity: 1; }
  .state-digging .s1 { animation: spark-pop 0.72s ease-out infinite; }
  .state-digging .s2 { animation: spark-pop 0.72s ease-out 0.04s infinite; }
  .state-digging .r1 { animation: rock-pop 0.72s ease-out infinite; }
  .state-digging .d1 { animation: dust-puff 0.72s ease-out infinite; }
  .state-digging .d2 { animation: dust-puff 0.72s ease-out 0.06s infinite; }

  /* Packaging: miner turns LEFT, hands grip cart push bar, leans forward, pushes cart out! */
  .state-packaging .torso-rot { transform: rotate(13deg); animation: push-lean 0.72s ease-in-out infinite; }
  .state-packaging .upper-arm-rot { transform: rotate(22deg); }
  .state-packaging .forearm-rot { transform: rotate(18deg); }
  .state-packaging .back-arm-rot { transform: rotate(14deg); }
  .state-packaging .back-forearm-rot { transform: rotate(16deg); }
  .state-packaging .miner-bob { animation: walk-bob 0.62s ease-in-out infinite; }
  .state-packaging .cart-bob { animation: cart-bump 0.62s ease-in-out infinite; }
  .state-packaging .wheel-spin { animation: wheel-rev 0.78s linear infinite; }
  .state-packaging .leg-a-rot { animation: leg-a 0.62s ease-in-out infinite; }
  .state-packaging .leg-b-rot { animation: leg-b 0.62s ease-in-out infinite; }

  /* Completed: parked proudly at exit with gleaming ZIP icon */
  .state-celebrate .miner-bob { animation: happy-hop 1.05s ease-in-out infinite; }
  .state-celebrate .upper-arm-rot { animation: cheer-arm 1.05s ease-in-out infinite; }
  .state-celebrate .forearm-rot { transform: rotate(-28deg); }
  .state-celebrate .celebrate-stars { opacity: 1; animation: twinkle 1.25s ease-in-out infinite; }

  @keyframes nugget-drop {
    0% { opacity: 0; transform: translate(24px, -22px) scale(0.7); }
    28% { opacity: 1; transform: translate(24px, 14px) scale(1.12); }
    55% { opacity: 1; transform: translate(24px, 2px) scale(0.95); }
    80% { opacity: 1; transform: translate(24px, 13px) scale(1.03); }
    100% { opacity: 0; transform: translate(24px, 12px) scale(0.9); }
  }

  @keyframes idle-breathe {
    0%, 100% { transform: rotate(0deg); }
    50% { transform: rotate(-2.5deg); }
  }
  @keyframes idle-arm {
    0%, 100% { transform: rotate(-10deg); }
    50% { transform: rotate(-2deg); }
  }

  @keyframes walk-bob {
    0%, 100% { transform: translateY(0px); }
    50% { transform: translateY(-2.4px); }
  }
  @keyframes cart-bump {
    0%, 100% { transform: translateY(0px); }
    50% { transform: translateY(-1.2px); }
  }
  @keyframes push-lean {
    0%, 100% { transform: rotate(12deg); }
    50% { transform: rotate(17deg); }
  }

  @keyframes leg-a {
    0%, 100% { transform: rotate(-16deg); }
    50% { transform: rotate(16deg); }
  }
  @keyframes leg-b {
    0%, 100% { transform: rotate(16deg); }
    50% { transform: rotate(-16deg); }
  }

  @keyframes wheel-fwd {
    from { transform: rotate(0deg); }
    to { transform: rotate(360deg); }
  }
  @keyframes wheel-rev {
    from { transform: rotate(0deg); }
    to { transform: rotate(-360deg); }
  }

  /* Synchronized overhead swing: wind up -> pause -> strike -> recoil */
  @keyframes dig-torso {
    0%, 100% { transform: rotate(-4deg); }
    30% { transform: rotate(-13deg); }
    56% { transform: rotate(14deg); }
    72% { transform: rotate(9deg); }
  }
  @keyframes dig-head {
    0%, 100% { transform: rotate(2deg); }
    30% { transform: rotate(-6deg); }
    56% { transform: rotate(8deg); }
  }
  @keyframes dig-upper {
    0%, 100% { transform: rotate(-18deg); }
    30% { transform: rotate(-76deg); }
    56% { transform: rotate(28deg); }
    72% { transform: rotate(18deg); }
  }
  @keyframes dig-fore {
    0%, 100% { transform: rotate(-8deg); }
    30% { transform: rotate(-36deg); }
    56% { transform: rotate(18deg); }
    72% { transform: rotate(10deg); }
  }
  @keyframes dig-wrist {
    0%, 100% { transform: rotate(0deg); }
    30% { transform: rotate(-16deg); }
    56% { transform: rotate(22deg); }
    72% { transform: rotate(14deg); }
  }
  @keyframes dig-back {
    0%, 100% { transform: rotate(8deg); }
    30% { transform: rotate(-22deg); }
    56% { transform: rotate(20deg); }
  }

  @keyframes spark-pop {
    0%, 50% { opacity: 0; transform: scale(0.3) translate(0, 0); }
    58% { opacity: 1; transform: scale(1.2) translate(6px, -6px); }
    88%, 100% { opacity: 0; transform: scale(0.2) translate(16px, 4px); }
  }
  @keyframes rock-pop {
    0%, 50% { opacity: 0; transform: translate(0, 0) rotate(0deg); }
    60% { opacity: 0.95; transform: translate(8px, -5px) rotate(80deg); }
    92%, 100% { opacity: 0; transform: translate(19px, 16px) rotate(220deg); }
  }
  @keyframes dust-puff {
    0%, 52% { opacity: 0; transform: scale(0.4) translate(0, 0); }
    66% { opacity: 0.48; transform: scale(1.25) translate(2px, -3px); }
    96%, 100% { opacity: 0; transform: scale(1.9) translate(7px, -9px); }
  }

  @keyframes zip-pulse {
    0%, 100% { opacity: 0.16; transform: scale(0.95); }
    50% { opacity: 0.36; transform: scale(1.12); }
  }

  @keyframes happy-hop {
    0%, 100% { transform: translateY(0px); }
    45% { transform: translateY(-7px); }
  }
  @keyframes cheer-arm {
    0%, 100% { transform: rotate(-56deg); }
    45% { transform: rotate(-86deg); }
  }
  @keyframes twinkle {
    0%, 100% { opacity: 0.35; transform: scale(0.94); }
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
    color: #744a04;
  }

  @media (max-width: 640px) {
    .miner-caption { flex-wrap: wrap; }
    .caption-text { white-space: normal; }
  }

  .caption-pct {
    font-weight: 640;
    color: var(--text);
  }

  @media (prefers-reduced-motion: reduce) {
    .miner-rig, .miner-facing, .pile-nugget, .zip-icon-group { transition: none; }
    .torso-rot, .head-rot, .miner-bob, .cart-bob, .upper-arm-rot, .forearm-rot,
    .wrist-rot, .back-arm-rot, .back-forearm-rot, .leg-a-rot, .leg-b-rot,
    .wheel-spin, .spark, .rock, .dust, .zip-halo, .celebrate-stars, .falling-nugget {
      animation: none !important;
    }
  }
</style>
