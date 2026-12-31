<script lang="ts">
  import { untrack } from 'svelte';
  import { Loader2, Music } from 'lucide-svelte';
  import * as api from '../api';
  import { audioEngine } from '../audioEngine';
  import { groupLyricsWordSegments } from '../lyricsWords';
  import type { LyricsLine, LyricsResponse, Track } from '../types';

  interface Props {
    track: Track;
    positionSec: number;
    isPlaying: boolean;
    onSeek: (sec: number) => void;
    onAvailabilityChange?: (hasLyrics: boolean | null) => void;
  }

  let {
    track,
    positionSec,
    isPlaying,
    onSeek,
    onAvailabilityChange = () => {},
  }: Props = $props();

  let lyrics = $state<LyricsResponse | null>(null);
  let loading = $state(false);
  let scrollEl: HTMLDivElement | undefined = $state();
  let lineEls = $state<(HTMLButtonElement | null)[]>([]);
  let smoothMs = $state(0);

  let lastKey = '';

  // Точки в инструментальных паузах, как в Apple Music (порт из yamusic-client):
  // паузы от 4с — задержка 700мс, заливка точек по очереди, «схлопывание» за 450мс до строки
  const DOTS_MIN_GAP = 4000;
  const DOTS_LEAD = 700;
  const DOTS_TAIL = 450;

  let dotsFill = $state(0);
  let dotsOut = $state(false);

  function gapProgress(elapsed: number, total: number): number {
    const usable = total - DOTS_LEAD - DOTS_TAIL;
    if (usable <= 0) return 0;
    return Math.min(100, Math.max(0, ((elapsed - DOTS_LEAD) / usable) * 100));
  }

  function dotLevel(n: number): number {
    // заливка точки n (0..2) — три точки заполняются по очереди
    return Math.min(1, Math.max(0, (dotsFill / 100) * 3 - n));
  }

  let lastSyncBaseMs = 0;
  let lastSyncPerf = 0;

  $effect(() => {
    const offsetMs = (lyrics?.providerOffsetMs ?? 0) + (lyrics?.userOffsetMs ?? 0);
    const nextBase = Math.max(0, positionSec * 1000 + offsetMs);
    if (!isPlaying || lyrics?.syncType !== 'wordSynced') {
      smoothMs = nextBase;
      lastSyncBaseMs = nextBase;
      return;
    }
    // Only snap smoothMs when seek/track jump exceeds 1.5s; avoid tearing down rAF every 1s
    if (Math.abs(nextBase - smoothMs) > 1500) {
      smoothMs = nextBase;
      lastSyncBaseMs = nextBase;
      lastSyncPerf = performance.now();
    }
  });

  // Плавное обновление времени: RAF крутится ТОЛЬКО для играющего пословного текста
  $effect(() => {
    if (!isPlaying) return;
    const synced = !!lyrics?.synced && lyrics.lines.length > 0;
    if (!synced) return;
    const needsRaf = lyrics?.syncType === 'wordSynced';
    if (!needsRaf) {
      updateDots();
      return;
    }

    const offsetMs = (lyrics?.providerOffsetMs ?? 0) + (lyrics?.userOffsetMs ?? 0);
    lastSyncBaseMs = Math.max(0, untrack(() => positionSec) * 1000 + offsetMs);
    lastSyncPerf = performance.now();
    smoothMs = lastSyncBaseMs;
    let lastPush = lastSyncPerf;
    let raf = 0;
    function tick(now: number) {
      if (typeof document !== 'undefined' && document.hidden) {
        raf = 0;
        return;
      }
      if (now - lastPush >= 33) {
        lastPush = now;
        const speed = audioEngine.getPlaybackSpeed();
        smoothMs = lastSyncBaseMs + (now - lastSyncPerf) * speed;
        updateDots();
      }
      raf = requestAnimationFrame(tick);
    }
    const onVis = () => {
      cancelAnimationFrame(raf);
      if (typeof document !== 'undefined' && !document.hidden) {
        lastSyncBaseMs = Math.max(0, untrack(() => positionSec) * 1000 + offsetMs);
        lastSyncPerf = performance.now();
        raf = requestAnimationFrame(tick);
      }
    };
    if (typeof document !== 'undefined') document.addEventListener('visibilitychange', onVis);
    if (typeof document === 'undefined' || !document.hidden) {
      raf = requestAnimationFrame(tick);
    }
    return () => {
      cancelAnimationFrame(raf);
      if (typeof document !== 'undefined') document.removeEventListener('visibilitychange', onVis);
    };
  });

  function updateDots() {
    const list = lyrics?.lines ?? [];
    if (!lyrics?.synced || list.length === 0) {
      dotsFill = 0;
      return;
    }
    // текущая строка для smoothMs — та же логика, что в activeIdx
    let idx = -1;
    for (let i = 0; i < list.length; i++) {
      const t = list[i].timeMs;
      if (t !== null && t <= smoothMs + 180) idx = i;
      else if (t !== null) break;
    }
    if (idx < 0) {
      // Вступление до первой строки
      const first = list[0]?.timeMs ?? 0;
      dotsFill = first > 0 ? gapProgress(smoothMs, first) : 0;
    } else if ((list[idx]?.text ?? '') === '') {
      // инструментальная пауза
      const start = list[idx].timeMs ?? 0;
      const end = list[idx + 1]?.timeMs ?? start + 4200;
      dotsFill = gapProgress(smoothMs - start, end - start);
    } else {
      dotsFill = 0;
    }
    dotsOut = dotsFill >= 100;
  }

  $effect(() => {
    const current = track;
    const key = current?.id ?? '';
    if (!current || key === lastKey) return;
    lastKey = key;
    let cancelled = false;
    loading = true;
    lyrics = null;
    onAvailabilityChange(null);

    const withTimeout = <T,>(p: Promise<T>, fallback: T, ms = 10000) =>
      Promise.race([
        p,
        new Promise<T>((resolve) => setTimeout(() => resolve(fallback), ms)),
      ]);

    void (async () => {
      try {
        const autoRes = await withTimeout(
          api.getTrackLyrics(current, 'auto'),
          { synced: false, source: 'Таймаут', lines: [] } as LyricsResponse,
          12000,
        );
        if (cancelled) return;
        lyrics = autoRes;
        onAvailabilityChange(autoRes.lines.length > 0);
      } catch {
        if (!cancelled) {
          lyrics = { synced: false, source: 'Ошибка', lines: [] };
          onAvailabilityChange(false);
        }
      } finally {
        if (!cancelled) loading = false;
      }
    })();

    return () => {
      cancelled = true;
    };
  });

  const activeIdx = $derived.by(() => {
    if (!lyrics || !lyrics.synced || lyrics.lines.length === 0) return -1;
    let idx = -1;
    for (let i = 0; i < lyrics.lines.length; i++) {
      const t = lyrics.lines[i].timeMs;
      if (t !== null && t <= smoothMs + 180) {
        idx = i;
      } else if (t !== null && t > smoothMs + 180) {
        break;
      }
    }
    return idx;
  });

  const introDots = $derived(
    !!lyrics?.synced && activeIdx < 0 && (lyrics.lines[0]?.timeMs ?? 0) >= DOTS_MIN_GAP,
  );

  function lineDotsAllowed(i: number): boolean {
    const list = lyrics?.lines ?? [];
    const next = list[i + 1];
    const cur = list[i];
    return !!next && !!cur && cur.timeMs !== null && next.timeMs !== null && next.timeMs - cur.timeMs >= DOTS_MIN_GAP;
  }

  const activeProgressPct = $derived.by(() => {
    if (!lyrics || !lyrics.synced || activeIdx < 0) return 100;
    const cur = lyrics.lines[activeIdx]?.timeMs ?? 0;
    const next = lyrics.lines[activeIdx + 1]?.timeMs ?? cur + 4000;
    const span = Math.max(400, next - cur);
    return Math.max(0, Math.min(100, ((smoothMs - cur) / span) * 100));
  });

  function calcWordFill(
    line: LyricsLine,
    words: string[],
    wIdx: number,
    nextLineMs: number | null,
  ): number {
    if (
      lyrics?.syncType === 'wordSynced' &&
      line.words &&
      line.words.length === words.length
    ) {
      const start = line.words[wIdx].timeMs;
      const end =
        line.words[wIdx].endMs ??
        line.words[wIdx + 1]?.timeMs ??
        nextLineMs ??
        start + Math.max(280, words[wIdx].length * 75);
      const span = Math.max(120, end - start);
      return Math.max(0, Math.min(100, ((smoothMs - start) / span) * 100));
    }
    // Не выдаём приблизительные пословные тайминги за оригинальную пословную синхронизацию
    return 100;
  }

  let userScrollUntil = 0;

  $effect(() => {
    const idx = activeIdx;
    if (idx < 0 || !scrollEl) return;
    if (Date.now() < userScrollUntil) return;
    const el = lineEls[idx];
    if (el) {
      const targetTop = el.offsetTop - scrollEl.clientHeight / 2 + el.clientHeight / 2;
      scrollEl.scrollTo({ top: Math.max(0, targetTop), behavior: 'smooth' });
    }
  });
</script>

<div class="lyrics-panel">
  {#if loading}
    <div class="l-state">
      <Loader2 size={18} class="spin" />
      <span>Ищем текст песни...</span>
    </div>
  {:else if lyrics?.state === 'instrumental'}
    <div class="l-state">
      <Music size={18} />
      <span>Инструментальная композиция</span>
    </div>
  {:else if !lyrics || lyrics.lines.length === 0}
    <div class="l-state">
      <Music size={18} />
      <span>Текст для этого трека не найден</span>
    </div>
  {:else}
    <div class="l-fade">
      <div
        class="l-scroll"
        role="presentation"
        bind:this={scrollEl}
        onwheel={() => { userScrollUntil = Date.now() + 2800; }}
        ontouchstart={() => { userScrollUntil = Date.now() + 2800; }}
      >
        <div class="l-spacer"></div>
        {#if introDots}
          <div class="l-line l-dots-row intro">
            <span class="l-dots live" class:out={dotsOut}>
              <i style="--f: {dotLevel(0)}"></i>
              <i style="--f: {dotLevel(1)}"></i>
              <i style="--f: {dotLevel(2)}"></i>
            </span>
          </div>
        {/if}
        {#each lyrics.lines as line, idx (idx)}
          {@const isActive = lyrics.synced && idx === activeIdx}
          {@const dist = activeIdx >= 0 ? Math.abs(idx - activeIdx) : 0}
          <button
            type="button"
            bind:this={lineEls[idx]}
            class="l-line"
            class:active={isActive}
            class:past={lyrics.synced && activeIdx >= 0 && idx < activeIdx}
            class:far={lyrics.synced && dist >= 2}
            class:clickable={line.timeMs !== null}
            onclick={() => {
              if (line.timeMs !== null) {
                userScrollUntil = 0;
                onSeek(Math.floor(line.timeMs / 1000));
              }
            }}
          >
            {#if line.text === '' && lyrics.synced && lineDotsAllowed(idx)}
              <span class="l-dots" class:live={isActive} class:out={isActive && dotsOut}>
                <i style="--f: {isActive ? dotLevel(0) : 0}"></i>
                <i style="--f: {isActive ? dotLevel(1) : 0}"></i>
                <i style="--f: {isActive ? dotLevel(2) : 0}"></i>
              </span>
            {:else if isActive && lyrics.syncType === 'wordSynced' && line.words && line.words.length > 0}
              {@const wordGroups = groupLyricsWordSegments(line.text, line.words)}
              {@const flatWords = line.words.map((w) => w.text)}
              {@const nextLineMs = lyrics.lines[idx + 1]?.timeMs ?? null}
              {#each wordGroups as group, gIdx (gIdx)}<span class="l-word-group">{#each group.segments as seg (seg.wordIdx)}{@const wFill = calcWordFill(line, flatWords, seg.wordIdx, nextLineMs)}<span
                      class="l-word"
                      class:lit={wFill > 18}
                      style="--wfill: {wFill.toFixed(1)}%"
                    >{seg.text}</span>{/each}</span>{#if gIdx < wordGroups.length - 1}{' '}{/if}{/each}
            {:else if line.text !== ''}
              {line.text}
            {/if}
          </button>
        {/each}
        <div class="l-source">Источник: {lyrics.source}{lyrics.synced ? ' · Synced' : ''}</div>
        <div class="l-spacer"></div>
      </div>
    </div>
  {/if}
</div>

<style>
  .lyrics-panel {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  /* Затухание краёв — только у скроллящегося текста: маска на всей панели
     срезала верх, где лежит ряд источников текста */
  .l-fade {
    position: relative;
    flex: 1;
    min-height: 0;
    -webkit-mask-image: linear-gradient(transparent 0%, black 22%, black 78%, transparent 100%);
    mask-image: linear-gradient(transparent 0%, black 22%, black 78%, transparent 100%);
    -webkit-mask-image: linear-gradient(transparent 0%, black 22%, black 78%, transparent 100%);
  }

  .l-scroll {
    position: relative;
    height: 100%;
    overflow-y: auto;
    padding: 0 18px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    scrollbar-width: none;
  }

  .l-scroll::-webkit-scrollbar {
    display: none;
  }

  .l-spacer {
    /* Растягиваются, когда текст короче слота: блок центрируется по вертикали
       вместо «прилипания» к выбору источника и пустоты снизу; при переполнении
       остаются по 52px и работают как обычные отступы скролла */
    flex: 1 0 52px;
  }

  .l-line {
    font-family: var(--font-display, var(--ui-font, 'Expressway', 'Manrope', sans-serif));
    border: none;
    background: transparent;
    text-align: center;
    font-size: clamp(16px, 1.22vw, 20px);
    font-weight: 700;
    line-height: 1.38;
    letter-spacing: -0.015em;
    word-break: normal;
    overflow-wrap: break-word;
    color: rgba(246, 240, 237, 0.42);
    transform-origin: center center;
    transform: scale(0.92);
    transition:
      transform var(--dur-silk-slow, 320ms) var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)),
      color var(--dur-silk-base, 240ms) ease,
      opacity var(--dur-silk-base, 240ms) ease;
    padding: 4px 6px;
  }

  .l-line.clickable {
    cursor: pointer;
  }

  .l-line.clickable:hover {
    color: rgba(255, 255, 255, 0.88);
  }

  .l-line.far {
    opacity: 0.42;
  }

  .l-line.past {
    color: rgba(255, 255, 255, 0.34);
  }

  .l-line.active {
    transform: scale(1.04);
    opacity: 1;
    color: var(--text-primary, #f6f0ed);
  }

  /* Точки в инструментальных паузах (как в Apple Music / yamusic-client) */
  .l-dots {
    display: inline-flex;
    align-items: center;
    gap: 0.3em;
    height: 1em;
    vertical-align: middle;
    transition: opacity 0.4s ease;
  }

  .l-dots i {
    --f: 0;
    width: 0.34em;
    height: 0.34em;
    border-radius: 50%;
    background: #fff;
    opacity: calc(0.28 + 0.72 * var(--f));
    transform: scale(calc(0.8 + 0.2 * var(--f)));
    transition:
      opacity 0.12s linear,
      transform 0.12s linear;
  }

  .l-dots.live {
    animation:
      lDotsIn 0.6s cubic-bezier(0.2, 0.8, 0.2, 1) 0.35s both,
      lDotsBreath 2.6s ease-in-out 0.95s infinite;
  }

  .l-dots.live.out {
    animation: lDotsOut 0.45s cubic-bezier(0.4, 0, 0.2, 1) forwards;
  }

  @keyframes lDotsIn {
    from {
      opacity: 0;
      transform: scale(0.4);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  @keyframes lDotsBreath {
    0%,
    100% {
      scale: 1;
    }
    50% {
      scale: 1.14;
    }
  }

  @keyframes lDotsOut {
    from {
      opacity: 1;
      transform: scale(1);
    }
    to {
      opacity: 0;
      transform: scale(0.4);
    }
  }

  .l-word-group {
    display: inline-block;
    white-space: nowrap;
  }

  .l-word {
    --sweep: calc(var(--wfill, 0%) * 1.28 - 14%);
    display: inline;
    white-space: normal;
    background: linear-gradient(
      90deg,
      #ffffff calc(var(--sweep) - 14%),
      rgba(255, 255, 255, 0.34) calc(var(--sweep) + 14%)
    );
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    will-change: transform;
    transition:
      transform 0.36s cubic-bezier(0.22, 1, 0.36, 1),
      text-shadow 0.36s ease;
  }

  .l-word.lit {
    transform: translateY(-1px);
    text-shadow: 0 0 16px color-mix(in srgb, var(--accent) 42%, transparent);
  }

  .l-source {
    font-size: 9px;
    color: rgba(255, 255, 255, 0.45);
    margin-top: 4px;
  }

  .l-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  :global(.spin) {
    animation: spin-anim 1s linear infinite;
  }

  @keyframes spin-anim {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .l-line {
      transition: none;
      filter: none;
    }
  }
</style>
