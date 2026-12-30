<script lang="ts">
  import { onMount } from 'svelte';

  interface Props {
    positionSec: number;
    durationSec: number;
    isPlaying: boolean;
    onSeek: (sec: number) => void;
    mixMarkerSec?: number | null;
    mixActive?: boolean;
  }

  let { positionSec, durationSec, isPlaying, onSeek, mixMarkerSec = null, mixActive = false }: Props = $props();

  const mixMarkerPct = $derived.by(() => {
    if (mixMarkerSec === null || !Number.isFinite(mixMarkerSec) || durationSec <= 0) return null;
    if (mixMarkerSec <= 0 || mixMarkerSec >= durationSec) return null;
    return Math.max(0, Math.min(100, (mixMarkerSec / durationSec) * 100));
  });

  let trackEl: HTMLDivElement | undefined = $state();
  let trackWidth = $state(280);
  let dragging = $state(false);
  let hoverPct = $state<number | null>(null);
  let dragPct = $state(0);
  let phase = $state(0);

  const displayPct = $derived.by(() => {
    if (dragging) return dragPct;
    if (durationSec <= 0) return 0;
    return Math.max(0, Math.min(100, (positionSec / durationSec) * 100));
  });

  const displaySec = $derived(
    dragging && durationSec > 0 ? Math.round((dragPct / 100) * durationSec) : positionSec
  );

  function formatTime(sec: number): string {
    const s = Math.max(0, Math.floor(sec));
    const m = Math.floor(s / 60);
    const rem = s % 60;
    return `${m}:${rem.toString().padStart(2, '0')}`;
  }

  let cachedRect: DOMRect | null = null;

  function updateCachedRect() {
    if (trackEl) cachedRect = trackEl.getBoundingClientRect();
  }

  function pctFromEvent(e: PointerEvent): number {
    if (!trackEl) return 0;
    const rect = cachedRect ?? (cachedRect = trackEl.getBoundingClientRect());
    if (rect.width <= 0) return 0;
    return Math.max(0, Math.min(100, ((e.clientX - rect.left) / rect.width) * 100));
  }

  function handlePointerDown(e: PointerEvent) {
    if (durationSec <= 0) return;
    updateCachedRect();
    dragging = true;
    dragPct = pctFromEvent(e);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    if (!cachedRect) updateCachedRect();
    const pct = pctFromEvent(e);
    hoverPct = pct;
    if (dragging) {
      dragPct = pct;
    }
  }

  function handlePointerUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    const pct = pctFromEvent(e);
    if (durationSec > 0) {
      onSeek(Math.floor((pct / 100) * durationSec));
    }
  }

  onMount(() => {
    if (!trackEl) return;
    const measure = () => {
      if (!trackEl) return;
      cachedRect = trackEl.getBoundingClientRect();
      const w = cachedRect.width || trackEl.clientWidth;
      if (w > 0 && Math.abs(w - trackWidth) > 1) {
        trackWidth = w;
      }
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(trackEl);
    return () => ro.disconnect();
  });

  $effect(() => {
    if (!isPlaying) return;
    let raf = 0;
    let last = performance.now();

    const tick = (now: number) => {
      if (document.hidden) {
        raf = 0;
        return;
      }
      const dtMs = now - last;
      if (dtMs >= 32) {
        phase = (phase + (dtMs / 1000) * 5.2) % (Math.PI * 2);
        last = now;
      }
      raf = requestAnimationFrame(tick);
    };

    const onVis = () => {
      cancelAnimationFrame(raf);
      if (!document.hidden && isPlaying) {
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

  const activeEndX = $derived.by(() => {
    const thumbX = (displayPct / 100) * trackWidth;
    return Math.max(0, thumbX - 7);
  });

  const inactiveStartX = $derived.by(() => {
    const thumbX = (displayPct / 100) * trackWidth;
    return Math.min(trackWidth, thumbX + 7);
  });

  const uid = $props.id();
  const clipId = `md3-clip-${uid}`;
  const WAVE_LEN = 18;
  const staticWavePath = $derived.by(() => {
    const midY = 12;
    const amp = isPlaying ? 3.2 : 0.6;
    const step = 3;
    const totalW = trackWidth + WAVE_LEN * 2;
    let d = `M 0 ${midY.toFixed(2)}`;
    for (let x = step; x <= totalW; x += step) {
      const y = midY + Math.sin((x / WAVE_LEN) * Math.PI * 2) * amp;
      d += ` L ${x.toFixed(1)} ${y.toFixed(2)}`;
    }
    return d;
  });

  const waveShiftPx = $derived(((phase / (Math.PI * 2)) * WAVE_LEN) % WAVE_LEN);
</script>

<div class="md3-progress-wrap" class:dragging>
  <span class="time-lbl">{formatTime(displaySec)}</span>

  <div
    class="md3-track-hit"
    bind:this={trackEl}
    role="slider"
    tabindex="0"
    aria-label="Перемотка трека"
    aria-valuenow={displaySec}
    aria-valuemin={0}
    aria-valuemax={durationSec}
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={() => (dragging = false)}
    onpointerleave={() => (hoverPct = null)}
    onkeydown={(e) => {
      if (e.key === 'ArrowRight') onSeek(Math.min(durationSec, positionSec + 5));
      if (e.key === 'ArrowLeft') onSeek(Math.max(0, positionSec - 5));
    }}
  >
    <svg class="md3-svg" width="100%" height="24" viewBox="0 0 {trackWidth} 24" preserveAspectRatio="none">
      <defs>
        <clipPath id={clipId}>
          <rect x="0" y="0" width={activeEndX} height="24" />
        </clipPath>
      </defs>
      {#if inactiveStartX < trackWidth - 2}
        <line
          x1={inactiveStartX}
          y1="12"
          x2={trackWidth}
          y2="12"
          stroke="rgba(255, 255, 255, 0.16)"
          stroke-width="4"
          stroke-linecap="round"
        />
      {/if}

      {#if activeEndX > 2}
        <g clip-path="url(#{clipId})">
          <path
            d={staticWavePath}
            transform="translate({(-waveShiftPx).toFixed(2)}, 0)"
            fill="none"
            stroke="var(--accent)"
            stroke-width="3.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
      {/if}
    </svg>

    <div class="md3-thumb" style="left: {displayPct}%"></div>

    {#if mixMarkerPct !== null}
      <div
        class="md3-mix-marker"
        class:active={mixActive}
        style="left: {mixMarkerPct}%"
        title="AutoMix: {formatTime(mixMarkerSec ?? 0)}"
      ></div>
    {/if}

    {#if hoverPct !== null && durationSec > 0}
      <div class="hover-tip" style="left: {hoverPct}%">
        {formatTime(Math.round((hoverPct / 100) * durationSec))}
      </div>
    {/if}
  </div>

  <span class="time-lbl right">{formatTime(durationSec)}</span>
</div>

<style>
  .md3-progress-wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 6px;
  }

  .md3-mix-marker {
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 2px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--accent, #818cf8) 85%, #ffffff);
    box-shadow: 0 0 6px color-mix(in srgb, var(--accent, #818cf8) 55%, transparent);
    transform: translateX(-50%);
    pointer-events: none;
    z-index: 2;
    opacity: 0.85;
  }

  .md3-mix-marker.active {
    background: #34d399;
    box-shadow: 0 0 8px rgba(52, 211, 153, 0.7);
    opacity: 1;
  }

  .time-lbl {
    font-size: 11px;
    font-weight: 600;
    color: rgba(255, 255, 255, 0.78);
    text-shadow: 0 1px 8px rgba(0, 0, 0, 0.65);
    font-variant-numeric: tabular-nums;
    min-width: 34px;
    flex-shrink: 0;
    transition: color 0.15s ease;
  }

  .time-lbl.right {
    text-align: right;
  }

  .md3-progress-wrap.dragging .time-lbl,
  .md3-progress-wrap:hover .time-lbl {
    color: var(--text-primary);
  }

  .md3-track-hit {
    position: relative;
    flex: 1;
    min-width: 0;
    height: 28px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    outline: none;
  }

  .md3-track-hit:focus,
  .md3-track-hit:focus-visible {
    outline: none;
  }

  .md3-svg {
    display: block;
    overflow: visible;
    pointer-events: none;
  }

  .md3-thumb {
    position: absolute;
    top: 50%;
    width: 4px;
    height: 18px;
    border-radius: 999px;
    background: var(--text-primary);
    transform: translate(-50%, -50%);
    pointer-events: none;
    box-shadow: 0 0 10px color-mix(in srgb, var(--accent) 55%, transparent);
    transition: width 0.16s cubic-bezier(0.2, 0, 0, 1), height 0.16s cubic-bezier(0.2, 0, 0, 1), background-color 0.16s ease;
  }

  .md3-track-hit:hover .md3-thumb,
  .md3-progress-wrap.dragging .md3-thumb {
    width: 6px;
    height: 24px;
    background: #ffffff;
    box-shadow: 0 0 14px var(--accent);
  }

  .hover-tip {
    position: absolute;
    bottom: 30px;
    transform: translateX(-50%);
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 10px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
    white-space: nowrap;
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.55);
  }
</style>
