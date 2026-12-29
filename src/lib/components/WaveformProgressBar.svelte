<script lang="ts">
  interface Props {
    trackId?: string;
    positionSec: number;
    durationSec: number;
    isPlaying: boolean;
    onSeek: (sec: number) => void;
    mixMarkerSec?: number | null;
    mixActive?: boolean;
    peaks?: number[] | null;
  }

  let {
    trackId = '',
    positionSec,
    durationSec,
    isPlaying,
    onSeek,
    mixMarkerSec = null,
    mixActive = false,
    peaks = null,
  }: Props = $props();

  const BAR_COUNT = 60;
  let trackEl: HTMLDivElement | undefined = $state();
  let dragging = $state(false);
  let dragPct = $state(0);
  let hoverPct = $state<number | null>(null);

  const bars = $derived.by(() => {
    if (peaks && peaks.length >= 16) {
      const out: number[] = [];
      for (let i = 0; i < BAR_COUNT; i++) {
        const idx = Math.min(peaks.length - 1, Math.floor((i / BAR_COUNT) * peaks.length));
        out.push(Math.max(0.16, Math.min(1, peaks[idx])));
      }
      return out;
    }
    // Lightweight deterministic waveform silhouette seeded by trackId
    let seed = 2166136261;
    for (let i = 0; i < trackId.length; i++) {
      seed ^= trackId.charCodeAt(i);
      seed = Math.imul(seed, 16777619);
    }
    const out: number[] = [];
    for (let i = 0; i < BAR_COUNT; i++) {
      seed ^= seed << 13;
      seed ^= seed >>> 17;
      seed ^= seed << 5;
      const rand = ((seed >>> 0) % 1000) / 1000;
      const env = Math.sin((i / (BAR_COUNT - 1)) * Math.PI) * 0.45 + 0.55;
      const phrase = 0.5 + 0.5 * Math.sin(i * 0.28 + (seed % 7));
      const wave2 = 0.5 + 0.5 * Math.cos(i * 0.14 + (seed % 5));
      const h = 0.16 + (rand * 0.28 + phrase * 0.36 + wave2 * 0.2) * env;
      out.push(Math.max(0.14, Math.min(1, h)));
    }
    return out;
  });

  const displayPct = $derived.by(() => {
    if (dragging) return dragPct;
    if (durationSec <= 0) return 0;
    return Math.max(0, Math.min(100, (positionSec / durationSec) * 100));
  });

  const displaySec = $derived(
    dragging && durationSec > 0 ? Math.round((dragPct / 100) * durationSec) : positionSec
  );

  const mixMarkerPct = $derived.by(() => {
    if (mixMarkerSec === null || !Number.isFinite(mixMarkerSec) || durationSec <= 0) return null;
    if (mixMarkerSec <= 0 || mixMarkerSec >= durationSec) return null;
    return Math.max(0, Math.min(100, (mixMarkerSec / durationSec) * 100));
  });

  function formatTime(sec: number): string {
    const s = Math.max(0, Math.floor(sec));
    const m = Math.floor(s / 60);
    const rem = s % 60;
    return `${m}:${rem.toString().padStart(2, '0')}`;
  }

  function pctFromEvent(e: PointerEvent): number {
    if (!trackEl) return 0;
    const rect = trackEl.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    return Math.max(0, Math.min(100, ((e.clientX - rect.left) / rect.width) * 100));
  }

  function handlePointerDown(e: PointerEvent) {
    if (durationSec <= 0) return;
    dragging = true;
    dragPct = pctFromEvent(e);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    const pct = pctFromEvent(e);
    hoverPct = pct;
    if (dragging) dragPct = pct;
  }

  function handlePointerUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    const pct = pctFromEvent(e);
    if (durationSec > 0) {
      onSeek(Math.floor((pct / 100) * durationSec));
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (durationSec <= 0) return;
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      onSeek(Math.min(durationSec, Math.floor(positionSec + 5)));
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      onSeek(Math.max(0, Math.floor(positionSec - 5)));
    }
  }
</script>

<div class="silk-wave-wrap" class:playing={isPlaying}>
  <span class="silk-time">{formatTime(displaySec)}</span>

  <div
    class="silk-wave-track"
    bind:this={trackEl}
    role="slider"
    tabindex="0"
    aria-label="Позиция трека"
    aria-valuemin={0}
    aria-valuemax={Math.max(0, Math.floor(durationSec))}
    aria-valuenow={Math.floor(displaySec)}
    onpointerdown={handlePointerDown}
    onpointermove={handlePointerMove}
    onpointerup={handlePointerUp}
    onpointercancel={() => (dragging = false)}
    onpointerleave={() => (hoverPct = null)}
    onkeydown={handleKeyDown}
  >
    {#if hoverPct !== null && durationSec > 0}
      <div class="silk-hover-tip" style={`left: ${hoverPct}%`}>
        {formatTime((hoverPct / 100) * durationSec)}
      </div>
    {/if}

    <div class="silk-bars" aria-hidden="true">
      {#each bars as h, i (i)}
        {@const barPct = ((i + 0.5) / BAR_COUNT) * 100}
        {@const isPast = barPct <= displayPct}
        {@const isHoverPreview = hoverPct !== null && barPct <= hoverPct && !isPast}
        <span
          class="silk-bar"
          class:past={isPast}
          class:preview={isHoverPreview}
          style={`height: ${Math.max(16, Math.round(h * 100))}%`}
        ></span>
      {/each}
    </div>

    <span
      class="silk-playhead"
      style={`left: ${displayPct}%`}
      aria-hidden="true"
    ></span>

    {#if mixMarkerPct !== null}
      <span
        class="silk-mix-marker"
        class:active={mixActive}
        style={`left: ${mixMarkerPct}%`}
        title={`AutoMix · ${formatTime(mixMarkerSec ?? 0)}`}
      ></span>
    {/if}
  </div>

  <span class="silk-time right">{formatTime(durationSec)}</span>
</div>

<style>
  .silk-wave-wrap {
    flex: 1 1 0%;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .silk-time {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    min-width: 34px;
    flex-shrink: 0;
  }

  .silk-time.right {
    text-align: right;
  }

  .silk-wave-track {
    position: relative;
    flex: 1;
    height: 38px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    outline: none;
  }

  .silk-wave-track:focus-visible .silk-bars {
    outline: 1.5px solid var(--accent);
    outline-offset: 4px;
    border-radius: 6px;
  }

  .silk-bars {
    width: 100%;
    height: 32px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: clamp(1px, 0.14vw, 2px);
    overflow: hidden;
  }

  .silk-bar {
    flex: 1;
    min-width: 1.5px;
    max-width: 3px;
    border-radius: 999px;
    background: rgba(255, 240, 236, 0.24);
    transition: background-color 90ms ease;
  }

  .silk-playhead {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 2.5px;
    border-radius: 999px;
    background: #ffffff;
    box-shadow: 0 0 8px rgba(255, 255, 255, 0.55);
    transform: translateX(-50%);
    pointer-events: none;
  }

  .silk-bar.preview {
    background: color-mix(in srgb, var(--accent) 48%, rgba(255, 240, 236, 0.25));
  }

  .silk-bar.past {
    background: var(--accent);
  }

  .silk-wave-track:hover .silk-bar.past {
    filter: brightness(1.08);
  }

  .silk-hover-tip {
    position: absolute;
    bottom: calc(100% + 4px);
    transform: translateX(-50%);
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--glass-bg-strong);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 10px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
    white-space: nowrap;
  }

  .silk-mix-marker {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 2px;
    border-radius: 2px;
    background: rgba(255, 245, 242, 0.72);
    transform: translateX(-50%);
    pointer-events: none;
  }

  .silk-mix-marker.active {
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
  }
</style>
