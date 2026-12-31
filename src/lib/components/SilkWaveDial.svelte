<script lang="ts">
  import { Moon, Sun, Disc } from 'lucide-svelte';

  export type QuickVibeMode = 'focus' | 'chill' | 'energetic';

  interface Props {
    mode: QuickVibeMode;
    waveActive: boolean;
    isPlaying: boolean;
    busy?: boolean;
    ramSaver?: boolean;
    onSelectMode: (mode: QuickVibeMode, launch?: boolean) => void;
    onToggleWave: () => void;
  }

  let {
    mode,
    waveActive,
    isPlaying,
    busy = false,
    ramSaver = false,
    onSelectMode,
    onToggleWave,
  }: Props = $props();

  const MODES: { id: QuickVibeMode; label: string; shortLabel: string; angle: number }[] = [
    { id: 'focus', label: 'Фокус', shortLabel: 'Фокус', angle: -120 },
    { id: 'chill', label: 'Чилл', shortLabel: 'Чилл', angle: 0 },
    { id: 'energetic', label: 'Бодрое', shortLabel: 'Бодро', angle: 120 },
  ];

  const RING_SPECS = [
    { rx: 56, ry: 50, rot: 14, lobes: 3, amp: 2.2, phase: 0.3, w: 1.75, op: 0.88 },
    { rx: 58, ry: 49, rot: -26, lobes: 4, amp: 2.0, phase: 1.2, w: 1.35, op: 0.68 },
    { rx: 52, ry: 57, rot: 46, lobes: 3, amp: 2.4, phase: 2.2, w: 1.15, op: 0.52 },
    { rx: 59, ry: 52, rot: -62, lobes: 5, amp: 1.6, phase: 0.8, w: 0.95, op: 0.38 },
    { rx: 51, ry: 55, rot: 82, lobes: 2, amp: 2.0, phase: 3.0, w: 0.85, op: 0.30 },
    { rx: 55, ry: 48, rot: -92, lobes: 4, amp: 1.5, phase: 1.7, w: 0.8, op: 0.24 },
  ];

  let dialEl: HTMLDivElement | undefined = $state();
  let pathEls: (SVGPathElement | null)[] = [];
  let dragging = $state(false);
  let dragAngle = $state<number | null>(null);

  const activeIdx = $derived(Math.max(0, MODES.findIndex((m) => m.id === mode)));
  const activeMode = $derived(MODES[activeIdx] ?? MODES[1]);
  const targetAngle = $derived(activeMode.angle);
  const currentAngle = $derived(dragAngle !== null ? dragAngle : targetAngle);

  // Open 240° arc (-120° to +120°)
  function describeArc(startDeg: number, endDeg: number, r = 76): string {
    const cx = 100;
    const cy = 96;
    const sRad = ((startDeg - 90) * Math.PI) / 180;
    const eRad = ((endDeg - 90) * Math.PI) / 180;
    const x1 = cx + r * Math.cos(sRad);
    const y1 = cy + r * Math.sin(sRad);
    const x2 = cx + r * Math.cos(eRad);
    const y2 = cy + r * Math.sin(eRad);
    const largeArc = endDeg - startDeg > 180 ? 1 : 0;
    return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  }

  const baseArcPath = describeArc(-120, 120, 76);
  const sectorArcPath = $derived(
    currentAngle <= -118 ? '' : describeArc(-120, Math.min(120, currentAngle), 76)
  );

  // 37 delicate ticks strictly along the open 240° arc (no unused bottom ticks)
  const ticks = $derived.by(() => {
    const count = 37;
    return Array.from({ length: count }, (_, i) => {
      const deg = -120 + (i / (count - 1)) * 240;
      const rad = ((deg - 90) * Math.PI) / 180;
      const isEndpointOrCenter = i === 0 || i === 18 || i === count - 1;
      const isMajor = i % 6 === 0;
      const inSector = deg <= currentAngle + 1;
      const r1 = 80;
      const r2 = isEndpointOrCenter ? 88 : isMajor ? 86 : 84;
      return {
        x1: 100 + r1 * Math.cos(rad),
        y1: 96 + r1 * Math.sin(rad),
        x2: 100 + r2 * Math.cos(rad),
        y2: 96 + r2 * Math.sin(rad),
        isEndpointOrCenter,
        inSector,
      };
    });
  });

  function buildThreadPath(
    spec: (typeof RING_SPECS)[number],
    tPhase: number,
    ampScale: number,
    breath: number
  ): string {
    const cx = 100;
    const cy = 96;
    const steps = 84;
    const rot = ((spec.rot + Math.sin(tPhase * 0.35 + spec.phase) * 6) * Math.PI) / 180;
    const cosR = Math.cos(rot);
    const sinR = Math.sin(rot);
    const rx = spec.rx * (1 + breath);
    const ry = spec.ry * (1 - breath * 0.65);
    const pts: string[] = [];
    for (let i = 0; i <= steps; i++) {
      const t = (i / steps) * Math.PI * 2;
      const wave = Math.sin(t * spec.lobes + spec.phase + tPhase) * spec.amp * ampScale;
      const subWave = Math.cos(t * (spec.lobes - 1) - tPhase * 0.7) * (spec.amp * 0.35 * ampScale);
      const mod = 1 + (wave + subWave) / rx;
      const lx = rx * mod * Math.cos(t);
      const ly = ry * mod * Math.sin(t);
      const x = cx + lx * cosR - ly * sinR;
      const y = cy + lx * sinR + ly * cosR;
      pts.push(`${i === 0 ? 'M' : 'L'} ${x.toFixed(1)} ${y.toFixed(1)}`);
    }
    return pts.join(' ') + ' Z';
  }

  const staticPaths = RING_SPECS.map((s) => buildThreadPath(s, 0, 1, 0));

  // Isolated rAF animation loop mutating SVG path `d` attributes directly (zero app reactivity)
  $effect(() => {
    const reducedMotion =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    if (reducedMotion || ramSaver || (!isPlaying && !waveActive)) return;

    let raf = 0;
    let last = performance.now();
    let phase = 0;

    const tick = (now: number) => {
      if (document.hidden || ramSaver || (!isPlaying && !waveActive)) {
        raf = 0;
        return;
      }
      const dtMs = now - last;
      const minStep = 50;
      if (dtMs >= minStep) {
        const dt = Math.min(0.1, dtMs / 1000);
        last = now;
        const speed =
          mode === 'focus' ? 0.55 : mode === 'energetic' ? (isPlaying ? 2.1 : 1.35) : isPlaying ? 1.05 : 0.75;
        const ampScale =
          mode === 'focus' ? 0.78 : mode === 'energetic' ? 1.35 : 1.05;
        phase = (phase + dt * speed) % (Math.PI * 200);
        const breath = Math.sin(phase * 0.8) * (mode === 'focus' ? 0.015 : 0.028);

        for (let i = 0; i < RING_SPECS.length; i++) {
          const el = pathEls[i];
          if (el) {
            const dir = i % 2 === 0 ? 1 : -1;
            el.setAttribute('d', buildThreadPath(RING_SPECS[i], phase * dir, ampScale, breath));
          }
        }
      }
      raf = requestAnimationFrame(tick);
    };

    const onVis = () => {
      cancelAnimationFrame(raf);
      if (!document.hidden && !ramSaver) {
        last = performance.now();
        raf = requestAnimationFrame(tick);
      }
    };

    document.addEventListener('visibilitychange', onVis);
    if (!document.hidden) {
      raf = requestAnimationFrame(tick);
    }

    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener('visibilitychange', onVis);
    };
  });

  const knobRad = $derived(((currentAngle - 90) * Math.PI) / 180);
  const knobX = $derived(100 + 76 * Math.cos(knobRad));
  const knobY = $derived(96 + 76 * Math.sin(knobRad));

  let cachedDialRect: DOMRect | null = null;

  function angleFromPointer(e: PointerEvent): number {
    if (!dialEl) return 0;
    const rect = cachedDialRect ?? (cachedDialRect = dialEl.getBoundingClientRect());
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height * (96 / 192);
    let deg = (Math.atan2(e.clientY - cy, e.clientX - cx) * 180) / Math.PI + 90;
    if (deg > 180) deg -= 360;
    return Math.max(-120, Math.min(120, deg));
  }

  function nearestMode(deg: number): QuickVibeMode {
    if (deg < -55) return 'focus';
    if (deg > 55) return 'energetic';
    return 'chill';
  }

  function handlePointerDown(e: PointerEvent) {
    if ((e.target as HTMLElement)?.closest('button')) return;
    if (dialEl) cachedDialRect = dialEl.getBoundingClientRect();
    dragging = true;
    dragAngle = angleFromPointer(e);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    if (!dragging) return;
    dragAngle = angleFromPointer(e);
  }

  function handlePointerUp() {
    if (!dragging) return;
    dragging = false;
    cachedDialRect = null;
    const next = nearestMode(dragAngle ?? targetAngle);
    dragAngle = null;
    onSelectMode(next, true);
  }

  function handleWheel(e: WheelEvent) {
    e.preventDefault();
    const dir = e.deltaY > 0 ? 1 : -1;
    const nextIdx = Math.max(0, Math.min(MODES.length - 1, activeIdx + dir));
    if (nextIdx !== activeIdx) {
      onSelectMode(MODES[nextIdx].id, true);
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
      e.preventDefault();
      const prev = Math.max(0, activeIdx - 1);
      if (prev !== activeIdx) onSelectMode(MODES[prev].id, true);
    } else if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
      e.preventDefault();
      const next = Math.min(MODES.length - 1, activeIdx + 1);
      if (next !== activeIdx) onSelectMode(MODES[next].id, true);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onToggleWave();
    }
  }
</script>

<div class="silk-dial-wrap">
  <div
    class="silk-dial"
    class:active={waveActive}
    class:dragging
    bind:this={dialEl}
    role="slider"
    tabindex="0"
    aria-label="Режим Моей волны"
    aria-valuemin={0}
    aria-valuemax={2}
    aria-valuenow={activeIdx}
    aria-valuetext={activeMode.label}
    onpointerdown={(e) => {
      e.preventDefault();
      handlePointerDown(e);
    }}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={() => {
      dragging = false;
      dragAngle = null;
    }}
    onwheel={handleWheel}
    onkeydown={handleKeyDown}
  >
    <svg class="dial-svg" viewBox="0 0 200 176" aria-hidden="true">
      <defs>
        <radialGradient id="silkDialAmbient" cx="50%" cy="54%" r="50%">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.22" />
          <stop offset="68%" stop-color="var(--accent)" stop-opacity="0.06" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </radialGradient>
        <linearGradient id="silkRingGrad" x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stop-color="color-mix(in srgb, var(--accent) 70%, #ffffff)" />
          <stop offset="50%" stop-color="var(--accent)" />
          <stop offset="100%" stop-color="color-mix(in srgb, var(--accent) 78%, #000000)" />
        </linearGradient>
      </defs>

      <circle cx="100" cy="96" r="82" fill="url(#silkDialAmbient)" />

      <!-- Деликатные деления по открытой дуге 240° -->
      {#each ticks as t, i (i)}
        <line
          x1={t.x1.toFixed(1)}
          y1={t.y1.toFixed(1)}
          x2={t.x2.toFixed(1)}
          y2={t.y2.toFixed(1)}
          stroke={t.inSector ? 'var(--accent)' : 'rgba(255, 240, 236, 0.24)'}
          stroke-width={t.isEndpointOrCenter ? '1.6' : '0.9'}
          stroke-opacity={t.inSector ? 0.85 : 0.65}
          stroke-linecap="round"
          class="dial-color-smooth"
        />
      {/each}

      <!-- Открытая базовая дуга 240° и активный сектор -->
      <path
        d={baseArcPath}
        fill="none"
        stroke="rgba(255, 240, 236, 0.1)"
        stroke-width="1.6"
        stroke-linecap="round"
      />
      {#if sectorArcPath}
        <path
          d={sectorArcPath}
          fill="none"
          stroke="var(--accent)"
          stroke-width="2"
          stroke-opacity="0.72"
          stroke-linecap="round"
          class="dial-color-smooth"
        />
      {/if}

      <!-- Органичные переплетающиеся нити Silk -->
      <g class="silk-rings">
        {#each RING_SPECS as spec, idx (idx)}
          <path
            bind:this={pathEls[idx]}
            d={staticPaths[idx]}
            fill="none"
            stroke="url(#silkRingGrad)"
            stroke-width={spec.w}
            stroke-opacity={waveActive ? Math.min(0.95, spec.op + 0.08) : spec.op}
            class="dial-color-smooth"
          />
        {/each}
      </g>

      <!-- Аккуратный индикатор положения -->
      <circle
        cx={knobX.toFixed(1)}
        cy={knobY.toFixed(1)}
        r="4.2"
        fill="#F6F0ED"
        stroke="var(--accent)"
        stroke-width="2"
        class="dial-knob"
        class:dragging
      />
    </svg>

    <!-- Центральное ядро (Чилл / активный режим) -->
    <button
      type="button"
      class="dial-center-btn"
      class:active={waveActive}
      disabled={busy}
      onclick={() => {
        if (mode !== 'chill') onSelectMode('chill', true);
        else onToggleWave();
      }}
      title={mode !== 'chill' ? 'Переключить на Чилл' : waveActive ? 'Обновить волну' : 'Включить Мою волну'}
      aria-label={`${activeMode.label} — ${waveActive ? 'Волна активна' : 'Включить волну'}`}
    >
      <span class="dial-mode-ico">
        {#if mode === 'focus'}
          <Disc size={18} />
        {:else if mode === 'energetic'}
          <Sun size={18} />
        {:else}
          <Moon size={18} />
        {/if}
      </span>
      <span class="dial-mode-name">{activeMode.label}</span>
    </button>

    <!-- Крайние режимы у концов открытой дуги 240° -->
    <button
      type="button"
      class="dial-edge-btn left"
      class:active={mode === 'focus'}
      onclick={() => onSelectMode('focus', true)}
    >
      <Disc size={12} />
      <span>Фокус</span>
    </button>
    <button
      type="button"
      class="dial-edge-btn right"
      class:active={mode === 'energetic'}
      onclick={() => onSelectMode('energetic', true)}
    >
      <Sun size={12} />
      <span>Бодро</span>
    </button>
  </div>
</div>

<style>
  .silk-dial-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    margin-bottom: 2px;
    user-select: none;
    -webkit-user-select: none;
  }

  .silk-dial {
    position: relative;
    width: clamp(188px, 13.2vw, 240px);
    height: clamp(166px, 11.6vw, 212px);
    display: grid;
    place-items: center;
    cursor: grab;
    touch-action: none;
    outline: none;
  }

  .silk-dial.dragging {
    cursor: grabbing;
  }

  :global(html[data-input-modality='keyboard']) .silk-dial:focus-visible {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 55%, transparent);
    border-radius: 20px;
  }

  .dial-svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }

  .dial-color-smooth {
    transition: stroke 0.6s ease, color 0.6s ease;
  }

  .dial-knob {
    transition: cx 0.32s var(--silk-ease, cubic-bezier(0.22, 1, 0.36, 1)), cy 0.32s var(--silk-ease, cubic-bezier(0.22, 1, 0.36, 1)), stroke 0.6s ease;
  }

  .dial-knob.dragging {
    transition: stroke 0.6s ease;
  }

  .silk-rings {
    filter: drop-shadow(0 0 7px color-mix(in srgb, var(--accent) 26%, transparent));
  }

  .dial-center-btn {
    position: absolute;
    top: 54.5%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: 44%;
    aspect-ratio: 1;
    border-radius: 50%;
    border: none;
    background: radial-gradient(circle, rgba(22, 17, 19, 0.86) 56%, rgba(22, 17, 19, 0.38) 100%);
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    cursor: pointer;
    transition: transform 0.16s ease, background-color 0.25s ease;
  }

  .dial-center-btn:hover {
    transform: translate(-50%, -50%) scale(1.04);
  }

  .dial-mode-ico {
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    transition: color 0.6s ease;
  }

  .dial-center-btn.active .dial-mode-ico {
    color: var(--accent-text, var(--accent));
  }

  .dial-mode-name {
    font-size: clamp(13.5px, 1vw, 17px);
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.1;
  }

  .dial-edge-btn {
    position: absolute;
    bottom: 0;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: clamp(12px, 0.82vw, 14.5px);
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: color 0.2s ease, background-color 0.2s ease;
  }

  .dial-edge-btn.left {
    left: 17%;
  }

  .dial-edge-btn.right {
    left: 83%;
  }

  .dial-edge-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 245, 242, 0.06);
  }

  .dial-edge-btn.active {
    color: var(--accent-text, var(--accent));
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
</style>
