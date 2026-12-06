<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { CoverPalette } from '../colorExtract';
  import * as api from '../api';
  import type { BackgroundMode, LyricsLine, Track } from '../types';
  import KineticTypography from './KineticTypography.svelte';
  import { fetchWordSyncedLyrics } from '../lyricsWordSync';

  interface Props {
    mode: BackgroundMode;
    track: Track | null;
    palette: CoverPalette;
    isPlaying: boolean;
    positionSec: number;
    proxyPort: number;
    beatEnergy?: number;
    syncOffsetMs?: number;
    posterMode?: boolean;
  }

  let {
    mode,
    track,
    palette,
    isPlaying,
    positionSec,
    proxyPort,
    beatEnergy = 0,
    syncOffsetMs = 0,
    posterMode = false,
  }: Props = $props();

  // Для «Живой типографики» в стиле Kinetic Lyrics (в пределах SAFE_ZONES)
  type FontClass = 'f-cond' | 'f-black' | 'f-serif' | 'f-mono';
  type WordStyle = 'solid' | 'acc' | 'outline' | 'outline-acc' | 'ghost';
  type MotionTheme = 't-slam' | 't-drop' | 't-wipe' | 't-rise' | 't-pop' | 't-skew';

  interface KineticWord {
    id: number;
    text: string;
    x: number;
    y: number;
    wPct: number;
    hPct: number;
    size: number;
    fontClass: FontClass;
    wordStyle: WordStyle;
    motion: MotionTheme;
    rot: number;
    color: string;
  }

  let lyricLines = $state<LyricsLine[]>([]);
  let lyricsTrackId = $state<string | null>(null);
  let kineticWords = $state<KineticWord[]>([]);
  let camShift = $state({ x: 0, y: 0, rot: 0, scale: 1 });
  let lightPos = $state({ x: 32, y: 38 });
  let lastTriggeredLineIdx = -1;
  let wordSeq = 1;
  let wordTimers: ReturnType<typeof setTimeout>[] = [];

  const ALL_FONT_CLASSES: FontClass[] = ['f-cond', 'f-black', 'f-serif', 'f-mono'];
  const MOTION_THEMES: MotionTheme[] = ['t-slam', 't-drop', 't-wipe', 't-rise', 't-pop', 't-skew'];

  function pickGenreFontClass(genre?: string | null): FontClass {
    const g = (genre ?? '').toLowerCase();
    if (/rap|hip|trap|drill|phonk|cloud/.test(g)) {
      const pool: FontClass[] = ['f-cond', 'f-black', 'f-cond', 'f-mono'];
      return pool[Math.floor(Math.random() * pool.length)];
    }
    if (/rock|alt|punk|metal|emo|grunge/.test(g)) {
      const pool: FontClass[] = ['f-cond', 'f-black', 'f-serif', 'f-cond'];
      return pool[Math.floor(Math.random() * pool.length)];
    }
    if (/electr|house|techno|edm|dnb|synth|trance|dance/.test(g)) {
      const pool: FontClass[] = ['f-mono', 'f-black', 'f-cond', 'f-mono'];
      return pool[Math.floor(Math.random() * pool.length)];
    }
    if (/pop|indie|rnb|soul|jazz|chill|lo-?fi|acoustic/.test(g)) {
      const pool: FontClass[] = ['f-serif', 'f-cond', 'f-black', 'f-serif'];
      return pool[Math.floor(Math.random() * pool.length)];
    }
    return ALL_FONT_CLASSES[Math.floor(Math.random() * ALL_FONT_CLASSES.length)];
  }

  function clearWordTimers() {
    for (const t of wordTimers) clearTimeout(t);
    wordTimers = [];
  }

  let lastZoneIdx = -1;

  const SAFE_ZONES = [
    // Левый свободный коридор (между левой панелью и обложкой)
    { xMin: 25, xMax: 32, yMin: 24, yMax: 76 },
    // Правый свободный коридор (между обложкой и правой панелью)
    { xMin: 68, xMax: 75, yMin: 24, yMax: 76 },
    // Верхняя зона над заголовком
    { xMin: 34, xMax: 66, yMin: 11, yMax: 17 },
    // Нижняя зона под громкостью
    { xMin: 34, xMax: 66, yMin: 81, yMax: 89 },
  ];

  function pickSafePos(wPct: number, hPct: number): { x: number; y: number } | null {
    const overlaps = (x: number, y: number) =>
      kineticWords.some(
        (kw) =>
          Math.abs(x - kw.x) < (wPct + kw.wPct) * 0.55 &&
          Math.abs(y - kw.y) < (hPct + kw.hPct) * 0.65
      );

    for (let attempt = 0; attempt < 28; attempt++) {
      const zIdx = (lastZoneIdx + 1 + attempt) % SAFE_ZONES.length;
      const z = SAFE_ZONES[zIdx];
      const x = z.xMin + Math.random() * (z.xMax - z.xMin);
      const y = z.yMin + Math.random() * (z.yMax - z.yMin);
      if (!overlaps(x, y)) {
        lastZoneIdx = zIdx;
        return { x, y };
      }
    }
    return null;
  }

  function spawnKineticWord(text: string, emphasize = false) {
    if (kineticWords.length >= 8) return;
    const fontClass = pickGenreFontClass(track?.genre);
    const lenFactor = text.length > 8 ? 0.72 : text.length > 5 ? 0.85 : 1;
    const baseSize = emphasize ? 28 + Math.random() * 18 : 20 + Math.random() * 18;
    const size = Math.round(baseSize * lenFactor);
    const vw = typeof window !== 'undefined' ? Math.max(800, window.innerWidth) : 1280;
    const vh = typeof window !== 'undefined' ? Math.max(600, window.innerHeight) : 720;
    const wPct = Math.min(24, ((text.length * size * 0.65) / vw) * 100 + 3);
    const hPct = Math.min(16, ((size * 1.35) / vh) * 100 + 3);

    const pos = pickSafePos(wPct, hPct);
    if (!pos) return;

    const accents = [
      palette.primary || '#ff4d6d',
      palette.secondary || '#8b5cf6',
      palette.tertiary || '#38bdf8',
    ];
    const accentColor = accents[Math.floor(Math.random() * accents.length)];
    let wordStyle: WordStyle;
    if (emphasize) {
      wordStyle = Math.random() < 0.7 ? 'acc' : 'outline-acc';
    } else {
      const r = Math.random();
      wordStyle = r < 0.45 ? 'solid' : r < 0.72 ? 'outline' : r < 0.88 ? 'ghost' : 'acc';
    }
    const color = wordStyle === 'acc' || wordStyle === 'outline-acc' ? accentColor : '#f4f1ea';
    const motion = MOTION_THEMES[Math.floor(Math.random() * MOTION_THEMES.length)];

    const token: KineticWord = {
      id: wordSeq++,
      text,
      x: pos.x,
      y: pos.y,
      wPct,
      hPct,
      size,
      fontClass,
      wordStyle,
      motion,
      rot: Math.round((Math.random() - 0.5) * 9),
      color,
    };
    kineticWords = [...kineticWords.slice(-7), token];
    if (emphasize || motion === 't-slam' || motion === 't-pop') {
      // Лёгкий импульс камеры и сдвиг светового пятна в сторону акцентного слова (в пределах SAFE_ZONES)
      const dx = Math.max(-14, Math.min(14, (50 - pos.x) * 0.45));
      const dy = Math.max(-10, Math.min(10, (50 - pos.y) * 0.25));
      const drot = ((pos.x - 50) / 50) * 0.7;
      camShift = { x: dx, y: dy, rot: drot, scale: motion === 't-slam' ? 1.022 : 1.012 };
      lightPos = { x: pos.x, y: pos.y };
      const resetCam = setTimeout(() => {
        camShift = { x: 0, y: 0, rot: 0, scale: 1 };
      }, 420);
      wordTimers.push(resetCam);
    }
    const rmTimer = setTimeout(() => {
      kineticWords = kineticWords.filter((w) => w.id !== token.id);
    }, 2800);
    wordTimers.push(rmTimer);
  }

  $effect(() => {
    if (mode !== 'dynamic-lyrics' || !track) {
      clearWordTimers();
      kineticWords = [];
      return;
    }
    if (lyricsTrackId === track.id) return;
    lyricsTrackId = track.id;
    lyricLines = [];
    lastTriggeredLineIdx = -1;
    clearWordTimers();
    kineticWords = [];

    const targetId = track.id;
    api
      .getTrackLyrics(track)
      .then((res) => {
        if (lyricsTrackId === targetId && !lyricLines.some((l) => l.words?.length)) {
          lyricLines = res.lines ?? [];
        }
      })
      .catch(() => {});

    fetchWordSyncedLyrics(track)
      .then((wordRes) => {
        if (lyricsTrackId === targetId && wordRes && wordRes.lines.length > 0) {
          lyricLines = wordRes.lines;
        }
      })
      .catch(() => {});
  });

  $effect(() => {
    if (mode !== 'dynamic-lyrics' || !isPlaying || !track) return;

    const hasSynced = lyricLines.some((l) => l.timeMs !== null && l.text.trim());
    if (hasSynced) {
      const ms = positionSec * 1000 + 350 + syncOffsetMs;
      let idx = -1;
      for (let i = 0; i < lyricLines.length; i++) {
        const tm = lyricLines[i].timeMs;
        if (tm !== null && tm <= ms && lyricLines[i].text.trim()) {
          idx = i;
        }
      }
      if (idx >= 0 && idx !== lastTriggeredLineIdx) {
        lastTriggeredLineIdx = idx;
        const words = lyricLines[idx].text.trim().split(/\s+/).filter(Boolean);
        let longestIdx = 0;
        words.forEach((w, i) => {
          if (w.length > words[longestIdx].length) longestIdx = i;
        });
        const nextMs = lyricLines[idx + 1]?.timeMs ?? ms + 2200;
        const lineSpan = Math.max(800, Math.min(3500, nextMs - ms));
        const step = Math.min(340, Math.max(140, lineSpan / Math.max(1, words.length)));
        words.forEach((w, wi) => {
          const t = setTimeout(() => {
            if (mode === 'dynamic-lyrics' && isPlaying) {
              spawnKineticWord(w, wi === longestIdx);
            }
          }, wi * step);
          wordTimers.push(t);
        });
      }
    } else if (lyricLines.length > 0) {
      const secBucket = Math.floor(positionSec / 2);
      if (secBucket !== lastTriggeredLineIdx) {
        lastTriggeredLineIdx = secBucket;
        const nonEmpty = lyricLines.filter((l) => l.text.trim());
        const line = nonEmpty[secBucket % Math.max(1, nonEmpty.length)];
        if (line) {
          const words = line.text.trim().split(/\s+/).filter(Boolean).slice(0, 3);
          let longestIdx = 0;
          words.forEach((w, i) => {
            if (w.length > words[longestIdx].length) longestIdx = i;
          });
          words.forEach((w, wi) => {
            const t = setTimeout(() => {
              if (mode === 'dynamic-lyrics' && isPlaying) spawnKineticWord(w, wi === longestIdx);
            }, wi * 260);
            wordTimers.push(t);
          });
        }
      }
    } else {
      // Если текста нет — всплывают слова из названия и артиста
      const secBucket = Math.floor(positionSec / 2);
      if (secBucket !== lastTriggeredLineIdx) {
        lastTriggeredLineIdx = secBucket;
        const pool = [
          ...track.title.split(/\s+/),
          ...track.artist.split(/[,&\s]+/),
          track.genre ?? '',
        ].filter((w) => w.length > 1);
        const pick = pool[secBucket % Math.max(1, pool.length)];
        if (pick) spawnKineticWord(pick, secBucket % 3 === 0);
      }
    }
  });

  onDestroy(() => {
    clearWordTimers();
  });
</script>

{#if mode === 'dynamic-lyrics'}
  {#if track?.artwork}
    <div
      class="rb-layer rb-cover-drift"
      class:playing={isPlaying}
      style={`background-image: url('${track.artwork}')`}
    ></div>
  {/if}
  <div
    class="rb-layer rb-lyrics-ambient"
    class:playing={isPlaying}
    style={`--amb-1: ${palette.primary || '#ef4444'}; --amb-2: ${palette.secondary || '#8b5cf6'};`}
  ></div>
  <div class="rb-layer rb-lyrics-dim"></div>
  <div class="rb-layer rb-kinetic-wrap" class:poster={posterMode}>
    <KineticTypography
      {track}
      lines={lyricLines}
      {palette}
      {isPlaying}
      {positionSec}
      {beatEnergy}
      {syncOffsetMs}
    />
  </div>
  {#if !posterMode}
    <div class="rb-layer rb-kinetic-center-scrim"></div>
  {/if}
{/if}

<style>
  .rb-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    z-index: 0;
  }

  .rb-lyrics-dim {
    background: rgba(0, 0, 0, 0.55);
  }

  .rb-kinetic-wrap {
    opacity: 0.52;
    transition: opacity 0.35s ease;
    -webkit-mask-image: radial-gradient(
      ellipse 30% 44% at 50% 48%,
      rgba(0, 0, 0, 0.14) 0%,
      rgba(0, 0, 0, 0.45) 58%,
      #000 100%
    );
    mask-image: radial-gradient(
      ellipse 30% 44% at 50% 48%,
      rgba(0, 0, 0, 0.14) 0%,
      rgba(0, 0, 0, 0.45) 58%,
      #000 100%
    );
  }

  .rb-kinetic-wrap.poster {
    opacity: 1;
    -webkit-mask-image: none;
    mask-image: none;
  }

  .rb-kinetic-center-scrim {
    background: radial-gradient(
      ellipse 34% 48% at 50% 48%,
      rgba(10, 10, 14, 0.62) 0%,
      rgba(10, 10, 14, 0.25) 60%,
      transparent 100%
    );
  }

  .rb-cover-drift {
    inset: -8%;
    background-size: cover;
    background-position: center;
    opacity: 0.16;
    filter: blur(26px) saturate(1.2);
    will-change: transform;
    animation: kl-bg-drift 46s ease-in-out infinite alternate;
    animation-play-state: paused;
  }

  .rb-cover-drift.playing {
    animation-play-state: running;
  }

  @keyframes kl-bg-drift {
    0% {
      transform: scale(1.12) translate(-2%, -1.2%) rotate(-0.5deg);
    }
    50% {
      transform: scale(1.2) translate(1.8%, 1.2%) rotate(0.4deg);
    }
    100% {
      transform: scale(1.14) translate(0.8%, -1.5%) rotate(-0.3deg);
    }
  }

  .rb-lyrics-ambient {
    inset: -12%;
    background:
      radial-gradient(circle at 24% 30%, color-mix(in srgb, var(--amb-1, #ef4444) 36%, transparent), transparent 56%),
      radial-gradient(circle at 76% 68%, color-mix(in srgb, var(--amb-2, #8b5cf6) 30%, transparent), transparent 58%),
      radial-gradient(circle at 52% 48%, color-mix(in srgb, var(--amb-1, #ef4444) 16%, transparent), transparent 68%);
    filter: blur(34px) saturate(1.25);
    opacity: 0.72;
    transition: background 0.9s ease, opacity 0.6s ease;
    animation: rb-fog-drift 18s ease-in-out infinite alternate;
    animation-play-state: paused;
  }

  .rb-lyrics-ambient.playing {
    opacity: 0.92;
    animation-play-state: running;
  }

  @keyframes rb-fog-drift {
    from {
      transform: translate3d(-2%, -1%, 0) scale(1);
    }
    to {
      transform: translate3d(2%, 2%, 0) scale(1.07);
    }
  }
</style>
