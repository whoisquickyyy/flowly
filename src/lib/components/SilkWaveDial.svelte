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

  let dialEl: HTMLDivElement | undefined = $state();
  let dragging = $state(false);
  let dragAngle = $state<number | null>(null);

  const activeIdx = $derived(Math.max(0, MODES.findIndex((m) => m.id === mode)));
  const activeMode = $derived(MODES[activeIdx] ?? MODES[1]);
  const otherModes = $derived(MODES.filter((m) => m.id !== mode));
  const targetAngle = $derived(activeMode.angle);
  const currentAngle = $derived(dragAngle !== null ? dragAngle : targetAngle);

  // Active sector arc along the outer scale (-120deg to currentAngle)
  const sectorArcPath = $derived.by(() => {
    const r = 74;
    const cx = 100;
    const cy = 100;
    const startDeg = -120 - 90;
    const endDeg = Math.max(-118, currentAngle) - 90;
    const sRad = (startDeg * Math.PI) / 180;
    const eRad = (endDeg * Math.PI) / 180;
    const x1 = cx + r * Math.cos(sRad);
    const y1 = cy + r * Math.sin(sRad);
    const x2 = cx + r * Math.cos(eRad);
    const y2 = cy + r * Math.sin(eRad);
    const largeArc = endDeg - startDeg > 180 ? 1 : 0;
    return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  });

  // 64 dense radial tick marks around full 360°
  const ticks = $derived.by(() => {
    return Array.from({ length: 64 }, (_, i) => {
      const deg = i * (360 / 64);
      const signedDeg = deg > 180 ? deg - 360 : deg;
      const rad = ((deg - 90) * Math.PI) / 180;
      const isTopNeedle = i === 0;
      const isMajor = i % 8 === 0;
      const inSector = signedDeg >= -120 && signedDeg <= currentAngle;
      const r1 = isTopNeedle ? 70 : 77;
      const r2 = isTopNeedle ? 90 : isMajor ? 86 : 83;
      return {
        x1: 100 + r1 * Math.cos(rad),
        y1: 100 + r1 * Math.sin(rad),
        x2: 100 + r2 * Math.cos(rad),
        y2: 100 + r2 * Math.sin(rad),
        isTopNeedle,
        isMajor,
        inSector,
      };
    });
  });

  // 8 layered thin interwoven elliptical silk rings with depth & volume
  const silkPaths = $derived.by(() => {
    const cx = 100;
    const cy = 100;
    const buildEllipse = (rx: number, ry: number, rotDeg: number, lobes: number, amp: number, phase: number) => {
      const pts: string[] = [];
      const steps = 96;
      const rot = (rotDeg * Math.PI) / 180;
      const cosR = Math.cos(rot);
      const sinR = Math.sin(rot);
      for (let i = 0; i <= steps; i++) {
        const t = (i / steps) * Math.PI * 2;
        const mod = 1 + (Math.sin(t * lobes + phase) * amp) / rx;
        const lx = rx * mod * Math.cos(t);
        const ly = ry * mod * Math.sin(t);
        const x = cx + lx * cosR - ly * sinR;
        const y = cy + lx * sinR + ly * cosR;
        pts.push(`${i === 0 ? 'M' : 'L'} ${x.toFixed(1)} ${y.toFixed(1)}`);
      }
      return pts.join(' ') + ' Z';
    };
    return [
      { d: buildEllipse(60, 54, 12, 3, 2.2, 0.3), w: 1.8, op: 0.9 },
      { d: buildEllipse(62, 53, -24, 4, 2.0, 1.1), w: 1.4, op: 0.72 },
      { d: buildEllipse(56, 61, 44, 3, 2.4, 2.1), w: 1.2, op: 0.56 },
      { d: buildEllipse(63, 55, -58, 5, 1.7, 0.8), w: 1.0, op: 0.42 },
      { d: buildEllipse(54, 59, 78, 2, 2.1, 2.9), w: 0.9, op: 0.34 },
      { d: buildEllipse(59, 51, -86, 4, 1.5, 1.7), w: 0.85, op: 0.28 },
      { d: buildEllipse(52, 57, 112, 3, 1.8, 0.5), w: 0.8, op: 0.22 },
      { d: buildEllipse(61, 57, 145, 5, 1.3, 2.5), w: 0.75, op: 0.18 },
    ];
  });

  const knobRad = $derived(((currentAngle - 90) * Math.PI) / 180);
  const knobX = $derived(100 + 74 * Math.cos(knobRad));
  const knobY = $derived(100 + 74 * Math.sin(knobRad));

  function angleFromPointer(e: PointerEvent): number {
    if (!dialEl) return 0;
    const rect = dialEl.getBoundingClientRect();
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    let deg = (Math.atan2(e.clientY - cy, e.clientX - cx) * 180) / Math.PI + 90;
    if (deg > 180) deg -= 360;
    return Math.max(-120, Math.min(120, deg));
  }

  function nearestMode(deg: number): QuickVibeMode {
    if (deg < -60) return 'focus';
    if (deg > 60) return 'energetic';
    return 'chill';
  }

  function handlePointerDown(e: PointerEvent) {
    if ((e.target as HTMLElement)?.closest('button')) return;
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
    class:playing={waveActive && isPlaying && !ramSaver}
    class:dragging
    bind:this={dialEl}
    role="slider"
    tabindex="0"
    aria-label="Режим Моей волны"
    aria-valuemin={0}
    aria-valuemax={2}
    aria-valuenow={activeIdx}
    aria-valuetext={activeMode.label}
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={() => {
      dragging = false;
      dragAngle = null;
    }}
    onwheel={handleWheel}
    onkeydown={handleKeyDown}
  >
    <svg class="dial-svg" viewBox="0 0 200 200" aria-hidden="true">
      <defs>
        <radialGradient id="silkDialAmbient" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.28" />
          <stop offset="65%" stop-color="var(--accent)" stop-opacity="0.08" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </radialGradient>
        <linearGradient id="silkRingGrad" x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stop-color="#ffd5cd" />
          <stop offset="50%" stop-color="var(--accent)" />
          <stop offset="100%" stop-color="color-mix(in srgb, var(--accent) 68%, #d97a6c)" />
        </linearGradient>
      </defs>

      <circle cx="100" cy="100" r="88" fill="url(#silkDialAmbient)" />

      <!-- 64 плотных контрастных деления -->
      {#each ticks as t, i (i)}
        <line
          x1={t.x1.toFixed(1)}
          y1={t.y1.toFixed(1)}
          x2={t.x2.toFixed(1)}
          y2={t.y2.toFixed(1)}
          stroke={t.isTopNeedle ? '#F6F0ED' : t.inSector ? 'var(--accent)' : 'rgba(255, 240, 236, 0.26)'}
          stroke-width={t.isTopNeedle ? '2.2' : t.isMajor ? '1.3' : '0.9'}
          stroke-opacity={t.isTopNeedle ? 1 : t.inSector ? 0.85 : 0.7}
          stroke-linecap="round"
        />
      {/each}

      <!-- Активный сектор шкалы -->
      <path
        d={sectorArcPath}
        fill="none"
        stroke="var(--accent)"
        stroke-width="2"
        stroke-opacity="0.55"
        stroke-linecap="round"
      />

      <!-- Множество тонких переплетающихся эллиптических линий Silk -->
      <g
        class="silk-rings"
        style={`transform: rotate(${(currentAngle * 0.42).toFixed(1)}deg); transform-origin: 100px 100px;`}
      >
        {#each silkPaths as p, idx (idx)}
          <path
            d={p.d}
            fill="none"
            stroke="url(#silkRingGrad)"
            stroke-width={p.w}
            stroke-opacity={waveActive ? Math.min(1, p.op + 0.1) : p.op}
          />
        {/each}
      </g>

      <!-- Индикатор положения на шкале -->
      <circle
        cx={knobX.toFixed(1)}
        cy={knobY.toFixed(1)}
        r="4.2"
        fill="#F6F0ED"
        stroke="var(--accent)"
        stroke-width="2"
      />
    </svg>

    <!-- Центральный индикатор режима -->
    <button
      type="button"
      class="dial-center-btn"
      class:active={waveActive}
      disabled={busy}
      onclick={onToggleWave}
      title={waveActive ? 'Обновить волну' : 'Включить Мою волну'}
      aria-label={`${activeMode.label} — ${waveActive ? 'Волна активна' : 'Включить волну'}`}
    >
      <span class="dial-mode-ico">
        {#if mode === 'focus'}
          <Disc size={19} />
        {:else if mode === 'energetic'}
          <Sun size={19} />
        {:else}
          <Moon size={19} />
        {/if}
      </span>
      <span class="dial-mode-name">{activeMode.label}</span>
    </button>
  </div>

  <!-- Переключение режимов под крутилкой -->
  <div class="dial-modes-row" role="group" aria-label="Быстрый вайб">
    {#each otherModes as m (m.id)}
      <button
        type="button"
        class="dial-mode-link"
        onclick={() => onSelectMode(m.id, true)}
      >
        {#if m.id === 'focus'}
          <Disc size={13} />
        {:else if m.id === 'energetic'}
          <Sun size={13} />
        {:else}
          <Moon size={13} />
        {/if}
        <span>{m.shortLabel}</span>
      </button>
    {/each}
  </div>
</div>

<style>
  .silk-dial-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: clamp(8px, 1vh, 14px);
    width: 100%;
  }

  .silk-dial {
    position: relative;
    width: clamp(176px, 12.2vw, 232px);
    height: clamp(176px, 12.2vw, 232px);
    display: grid;
    place-items: center;
    cursor: grab;
    touch-action: none;
    outline: none;
    border-radius: 50%;
  }

  .silk-dial.dragging {
    cursor: grabbing;
  }

  .silk-dial:focus-visible {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 55%, transparent);
  }

  .dial-svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }

  .silk-rings {
    transition: transform 0.36s var(--silk-ease, cubic-bezier(0.22, 1, 0.36, 1));
    filter: drop-shadow(0 0 10px color-mix(in srgb, var(--accent) 36%, transparent));
  }

  .silk-dial.playing .silk-rings {
    animation: silkBreathe 12s ease-in-out infinite;
  }

  @keyframes silkBreathe {
    0%, 100% {
      filter: drop-shadow(0 0 8px color-mix(in srgb, var(--accent) 30%, transparent));
    }
    50% {
      filter: drop-shadow(0 0 15px color-mix(in srgb, var(--accent) 50%, transparent));
    }
  }

  .dial-center-btn {
    position: absolute;
    width: 46%;
    height: 46%;
    border-radius: 50%;
    border: none;
    background: radial-gradient(circle, rgba(24, 18, 20, 0.88) 55%, rgba(24, 18, 20, 0.45) 100%);
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    cursor: pointer;
    transition: transform 0.16s ease, background-color 0.2s ease;
  }

  .dial-center-btn:hover {
    transform: scale(1.04);
  }

  .dial-mode-ico {
    color: var(--text-secondary);
    display: grid;
    place-items: center;
  }

  .dial-center-btn.active .dial-mode-ico {
    color: var(--accent-text, var(--accent));
  }

  .dial-mode-name {
    font-size: clamp(14px, 1vw, 17px);
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.1;
  }

  .dial-modes-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: clamp(18px, 1.8vw, 30px);
    width: 100%;
    padding: 2px 0;
  }

  .dial-mode-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: clamp(12.5px, 0.85vw, 15px);
    font-weight: 500;
    cursor: pointer;
    border-radius: 8px;
    transition: color 0.15s ease, background-color 0.15s ease;
  }

  .dial-mode-link:hover {
    color: var(--text-primary);
    background: rgba(255, 245, 242, 0.06);
  }

  @media (prefers-reduced-motion: reduce) {
    .silk-dial.playing .silk-rings {
      animation: none;
    }
  }
</style>
