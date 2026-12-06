<script lang="ts">
  import { Loader2, Music } from 'lucide-svelte';
  import * as api from '../api';
  import type { LyricsLine, LyricsResponse, Track } from '../types';
  import { fetchWordSyncedLyrics } from '../lyricsWordSync';

  interface Props {
    track: Track;
    positionSec: number;
    isPlaying: boolean;
    onSeek: (sec: number) => void;
  }

  let {
    track,
    positionSec,
    isPlaying,
    onSeek,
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

  // Плавное обновление времени: RAF крутится ТОЛЬКО для играющего синхронного текста
  // (как tickOn в yamusic-client) — иначе пустой цикл жжет CPU впустую
  $effect(() => {
    const baseMs = positionSec * 1000;
    smoothMs = baseMs;
    if (!isPlaying) return;
    const synced = !!lyrics?.synced && lyrics.lines.length > 0;
    if (!synced) return;

    const startPerf = performance.now();
    let lastPush = startPerf;
    let raf = 0;
    function tick(now: number) {
      if (now - lastPush >= 16) {
        lastPush = now;
        smoothMs = baseMs + Math.min(980, now - startPerf);
        updateDots();
      }
      raf = requestAnimationFrame(tick);
    }
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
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

    const withTimeout = <T,>(p: Promise<T>, fallback: T, ms = 10000) =>
      Promise.race([
        p,
        new Promise<T>((resolve) => setTimeout(() => resolve(fallback), ms)),
      ]);

    void (async () => {
      try {
        const [wordRes, autoRes] = await Promise.all([
          fetchWordSyncedLyrics(current).catch(() => null),
          withTimeout(
            api.getTrackLyrics(current, 'auto'),
            { synced: false, source: 'Таймаут', lines: [] } as LyricsResponse,
          ),
        ]);
        if (cancelled) return;

        if (wordRes && wordRes.lines.length > 0) {
          lyrics = { synced: true, source: wordRes.source, lines: wordRes.lines };
          return;
        }

        if (autoRes.synced && autoRes.lines.length > 0) {
          lyrics = autoRes;
          return;
        }

        // Если auto не нашёл синхронный текст и трек из ЯМ — пробуем Яндекс автоматически
        if (current.source === 'yandex') {
          const ymRes = await withTimeout(
            api.getTrackLyrics(current, 'yandex'),
            { synced: false, source: '', lines: [] } as LyricsResponse,
            7000,
          );
          if (cancelled) return;
          if (ymRes.lines.length > 0 && (ymRes.synced || autoRes.lines.length === 0)) {
            lyrics = ymRes;
            return;
          }
        }

        lyrics = autoRes;
      } catch {
        if (!cancelled) lyrics = { synced: false, source: 'Ошибка', lines: [] };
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
    if (line.words && line.words.length === words.length) {
      const start = line.words[wIdx].timeMs;
      const end =
        line.words[wIdx + 1]?.timeMs ??
        nextLineMs ??
        start + Math.max(280, words[wIdx].length * 75);
      const span = Math.max(120, end - start);
      return Math.max(0, Math.min(100, ((smoothMs - start) / span) * 100));
    }
    let totalWeight = 0;
    let beforeWeight = 0;
    for (let i = 0; i < words.length; i++) {
      const w = Math.max(2, words[i].length + 1);
      if (i < wIdx) beforeWeight += w;
      totalWeight += w;
    }
    const curWeight = Math.max(2, words[wIdx].length + 1);
    const wStart = (beforeWeight / totalWeight) * 100;
    const wEnd = ((beforeWeight + curWeight) / totalWeight) * 100;
    return Math.max(0, Math.min(100, ((activeProgressPct - wStart) / Math.max(1, wEnd - wStart)) * 100));
  }

  $effect(() => {
    const idx = activeIdx;
    if (idx < 0 || !scrollEl) return;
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
  {:else if !lyrics || lyrics.lines.length === 0}
    <div class="l-state">
      <Music size={18} />
      <span>Текст для этого трека не найден</span>
    </div>
  {:else}
    <div class="l-fade">
      <div class="l-scroll" bind:this={scrollEl}>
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
          {@const words = line.text.split(' ')}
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
            {:else if isActive && words.length > 0}
              {@const nextLineMs = lyrics.lines[idx + 1]?.timeMs ?? null}
              {#each words as word, wIdx (wIdx)}
                {@const wFill = calcWordFill(line, words, wIdx, nextLineMs)}
                <span
                  class="l-word"
                  class:lit={wFill > 18}
                  style="--wfill: {wFill.toFixed(1)}%"
                >{word}{wIdx < words.length - 1 ? ' ' : ''}</span>
              {/each}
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
    font-family: 'SF Pro Display', 'SF Pro Text', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
    border: none;
    background: transparent;
    text-align: center;
    font-size: 20px;
    font-weight: 700;
    line-height: 1.32;
    letter-spacing: -0.025em;
    color: rgba(255, 255, 255, 0.52);
    transform-origin: center center;
    transform: scale(0.94);
    transition:
      transform 0.35s cubic-bezier(0.22, 1, 0.36, 1),
      color 0.25s ease,
      opacity 0.25s ease;
    padding: 2px 6px;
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
    font-size: 25px;
    font-weight: 800;
    transform: scale(1.04);
    opacity: 1;
    color: rgba(255, 255, 255, 0.96);
    animation: lyric-focus 0.56s cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  @keyframes lyric-focus {
    from {
      opacity: 0.5;
      transform: translateY(7px) scale(0.99);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1.04);
    }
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

  .l-word {
    --sweep: calc(var(--wfill, 0%) * 1.28 - 14%);
    display: inline-block;
    white-space: pre;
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
