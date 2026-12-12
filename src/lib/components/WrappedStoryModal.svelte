<script lang="ts">
  import { onDestroy } from 'svelte';
  import { formatGenre } from '../genres';
  import {
    ChevronLeft,
    ChevronRight,
    Disc3,
    Pause,
    Play,
    Share2,
    Sparkles,
    Volume2,
    VolumeX,
    X,
  } from 'lucide-svelte';
  import type { ListeningRecap, RecapPeriod, Track } from '../types';
  import * as api from '../api';
  import { audioEngine } from '../audioEngine';

  interface Props {
    open: boolean;
    recap: ListeningRecap;
    period: RecapPeriod;
    volume?: number;
    onClose: () => void;
    onPlayTrack: (track: Track) => void;
    onOpenShareCard: () => void;
    onSavePlaylist?: () => Promise<void>;
    onEnterStory?: () => void;
    onExitStory?: () => void;
  }

  let {
    open,
    recap,
    period,
    volume = 55,
    onClose,
    onPlayTrack,
    onOpenShareCard,
    onSavePlaylist,
    onEnterStory,
    onExitStory,
  }: Props = $props();

  const TOTAL_SLIDES = 8;
  const SLIDE_MS = 7000;

  let slide = $state(0);
  let paused = $state(false);
  let musicEnabled = $state(true);
  let progress = $state(0);
  let animatedMinutes = $state(0);
  let playlistSaved = $state(false);
  let playlistSaving = $state(false);
  let currentBgTrack = $state<Track | null>(null);
  let lastAutoTrackId = '';
  let timerId: ReturnType<typeof setInterval> | null = null;
  let countRaf: number | null = null;
  let storyAudioEl = $state<HTMLAudioElement | undefined>(undefined);
  let proxyPort = 0;
  let playSeq = 0;
  const resolvedUrlCache = new Map<string, string>();

  const periodTitle = $derived.by(() => {
    if (period === 'year') return `${new Date().getFullYear()} год`;
    if (period === 'month') return 'Этот месяц';
    if (period === 'week') return 'Эта неделя';
    if (period === 'all') return 'Всё время';
    return 'Сегодня';
  });

  const minutesTotal = $derived(Math.max(1, Math.round(recap.totalSec / 60)));
  const topArtist = $derived(recap.topArtists[0] ?? null);
  const topTrack = $derived(recap.topTracks[0] ?? null);
  const topGenre = $derived(recap.topGenre || recap.summary.badge || 'Музыка');
  const peakLabel = $derived.by(() => {
    const h = recap.peakHour;
    if (h === null || h === undefined) return 'Любимое время — когда играет музыка';
    const hh = String(h).padStart(2, '0');
    const mood = h >= 22 || h < 5 ? 'ночной меломан' : h < 12 ? 'утренний старт' : h < 18 ? 'дневной драйв' : 'вечерний чилл';
    return `Пик в ${hh}:00 — ${mood}`;
  });

  function pickSlideTrack(s: number): Track | null {
    const list = recap.topTracks;
    if (!list.length) return null;
    if (s <= 1) return list[0]?.track ?? null;
    if (s === 2 || s === 3) return list[1]?.track ?? list[0]?.track ?? null;
    if (s === 4) return list[2]?.track ?? list[0]?.track ?? null;
    if (s === 5) return list[0]?.track ?? null;
    if (s === 6) return list[3]?.track ?? list[1]?.track ?? list[0]?.track ?? null;
    return list[4]?.track ?? list[0]?.track ?? null;
  }

  function stopStoryAudio() {
    playSeq += 1;
    if (storyAudioEl) {
      storyAudioEl.pause();
      storyAudioEl.removeAttribute('src');
      storyAudioEl.load();
    }
  }

  async function playIsolatedTrack(t: Track) {
    if (!open || !musicEnabled) return;
    const seq = ++playSeq;
    currentBgTrack = t;
    lastAutoTrackId = t.id;

    if (!proxyPort) {
      proxyPort = await api.getAudioProxyPort().catch(() => 0);
    }
    let rawUrl = resolvedUrlCache.get(t.id) || (t.source === 'local' ? t.playbackUrl || '' : '');
    if (!rawUrl) {
      rawUrl = (await api.revalidatePlaybackUrl(t).catch(() => null)) || t.playbackUrl || '';
      if (rawUrl) resolvedUrlCache.set(t.id, rawUrl);
    }
    if (seq !== playSeq || !open || !musicEnabled || !rawUrl || !storyAudioEl) return;

    const proxied =
      proxyPort > 0 && rawUrl.startsWith('local://')
        ? `http://127.0.0.1:${proxyPort}/local?path=${encodeURIComponent(rawUrl.slice(8))}`
        : proxyPort > 0 && rawUrl.startsWith('http')
          ? `http://127.0.0.1:${proxyPort}/proxy?source=${t.source}&url=${encodeURIComponent(rawUrl)}`
          : rawUrl;

    const startAt = t.duration > 40 ? Math.min(48, Math.floor(t.duration * 0.3)) : 0;
    audioEngine.attachExtraAudio(storyAudioEl);
    storyAudioEl.onloadedmetadata = null;
    storyAudioEl.oncanplay = null;
    storyAudioEl.src = proxied;
    storyAudioEl.volume = Math.max(0, Math.min(1, volume / 100));
    let seeked = false;
    storyAudioEl.onloadedmetadata = () => {
      if (seq !== playSeq || !storyAudioEl || seeked) return;
      seeked = true;
      if (startAt > 0 && Number.isFinite(storyAudioEl.duration) && storyAudioEl.duration > startAt + 5) {
        storyAudioEl.currentTime = startAt;
      }
      if (!paused) {
        void storyAudioEl.play().catch(() => {});
      }
    };
    storyAudioEl.oncanplay = () => {
      if (seq !== playSeq || !storyAudioEl || paused) return;
      if (storyAudioEl.paused) {
        void storyAudioEl.play().catch(() => {});
      }
    };
    storyAudioEl.load();
    if (!paused) {
      void storyAudioEl.play().catch(() => {});
    }
  }

  function triggerSlideMusic(s: number) {
    if (!open || !musicEnabled) return;
    const t = pickSlideTrack(s);
    if (!t) return;
    if (t.id !== lastAutoTrackId) {
      void playIsolatedTrack(t);
    }
  }

  function runCountUp(target: number) {
    if (countRaf) cancelAnimationFrame(countRaf);
    const start = performance.now();
    const dur = 950;
    const step = (now: number) => {
      const k = Math.min(1, (now - start) / dur);
      const eased = 1 - Math.pow(1 - k, 3);
      animatedMinutes = Math.round(target * eased);
      if (k < 1) countRaf = requestAnimationFrame(step);
    };
    countRaf = requestAnimationFrame(step);
  }

  function stopTimer() {
    if (timerId) {
      clearInterval(timerId);
      timerId = null;
    }
    if (countRaf) {
      cancelAnimationFrame(countRaf);
      countRaf = null;
    }
  }

  function startTimer() {
    if (timerId) clearInterval(timerId);
    progress = 0;
    timerId = setInterval(() => {
      if (paused || !open) return;
      progress += 100 / (SLIDE_MS / 50);
      if (progress >= 100) {
        if (slide < TOTAL_SLIDES - 1) {
          goSlide(slide + 1);
        } else {
          progress = 100;
          if (timerId) {
            clearInterval(timerId);
            timerId = null;
          }
        }
      }
    }, 50);
  }

  async function prefetchAllSlideTracks() {
    if (!proxyPort) {
      proxyPort = await api.getAudioProxyPort().catch(() => 0);
    }
    const candidates = recap.topTracks.slice(0, 5).map((item) => item.track);
    await Promise.allSettled(
      candidates.map(async (t) => {
        if (resolvedUrlCache.has(t.id)) return;
        if (t.source === 'local' && t.playbackUrl) {
          resolvedUrlCache.set(t.id, t.playbackUrl);
          return;
        }
        const url = await api.revalidatePlaybackUrl(t).catch(() => null);
        if (url) resolvedUrlCache.set(t.id, url);
      }),
    );
  }

  $effect(() => {
    if (open) {
      slide = 0;
      paused = false;
      lastAutoTrackId = '';
      onEnterStory?.();
      startTimer();
      void prefetchAllSlideTracks();
      triggerSlideMusic(0);
    } else {
      stopTimer();
      stopStoryAudio();
      if (lastAutoTrackId || currentBgTrack) {
        onExitStory?.();
      }
      lastAutoTrackId = '';
      currentBgTrack = null;
    }
  });

  $effect(() => {
    if (!storyAudioEl) return;
    storyAudioEl.volume = Math.max(0, Math.min(1, volume / 100));
  });

  $effect(() => {
    if (!storyAudioEl || !open) return;
    if (paused || !musicEnabled) {
      storyAudioEl.pause();
    } else if (storyAudioEl.src) {
      void storyAudioEl.play().catch(() => {});
    }
  });

  onDestroy(() => {
    stopTimer();
    stopStoryAudio();
  });

  function goSlide(next: number) {
    if (next < 0) {
      slide = 0;
      progress = 0;
      return;
    }
    if (next >= TOTAL_SLIDES) {
      onClose();
      return;
    }
    slide = next;
    startTimer();
    triggerSlideMusic(next);
    if (next === 1) runCountUp(minutesTotal);
  }

  function handleKey(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'Escape') onClose();
    else if (e.key === 'ArrowRight') goSlide(slide + 1);
    else if (e.key === 'ArrowLeft') goSlide(slide - 1);
    else if (e.key === ' ') {
      e.preventDefault();
      paused = !paused;
    }
  }
</script>

<svelte:window onkeydown={handleKey} />

<audio bind:this={storyAudioEl} crossorigin="anonymous" preload="auto" aria-hidden="true"></audio>

{#if open}
  <div class="ws-backdrop" role="dialog" aria-modal="true" aria-label="Flowly Wrapped">
    <div class="ws-phone">
      <!-- Динамическая голографическая аура под слайдами -->
      <div class={`ws-aura mood-${slide % 4}`}></div>

      <!-- Верхние прогресс-бары историй -->
      <div class="ws-top">
        <div class="ws-bars" style={`grid-template-columns: repeat(${TOTAL_SLIDES}, 1fr);`}>
          {#each Array(TOTAL_SLIDES) as _, i (i)}
            <button
              type="button"
              class="ws-bar-track"
              onclick={() => goSlide(i)}
              aria-label={`Слайд ${i + 1}`}
            >
              <div
                class="ws-bar-fill"
                style={`width: ${i < slide ? 100 : i === slide ? progress : 0}%`}
              ></div>
            </button>
          {/each}
        </div>
        <div class="ws-head">
          <span class="ws-brand">
            <Sparkles size={13} />
            <span>FLOWLY WRAPPED · {periodTitle.toUpperCase()}</span>
          </span>
          <div class="ws-head-btns">
            <button
              type="button"
              class="ws-icon-btn"
              onclick={() => {
                musicEnabled = !musicEnabled;
                if (musicEnabled) triggerSlideMusic(slide);
              }}
              title={musicEnabled ? 'Авто-музыка: Вкл' : 'Авто-музыка: Выкл'}
              aria-label="Переключить авто-музыку"
            >
              {#if musicEnabled}
                <Volume2 size={14} />
              {:else}
                <VolumeX size={14} />
              {/if}
            </button>
            <button
              type="button"
              class="ws-icon-btn"
              onclick={() => (paused = !paused)}
              aria-label={paused ? 'Продолжить' : 'Пауза'}
            >
              {#if paused}
                <Play size={14} fill="currentColor" />
              {:else}
                <Pause size={14} fill="currentColor" />
              {/if}
            </button>
            <button type="button" class="ws-icon-btn" onclick={onClose} aria-label="Закрыть">
              <X size={15} />
            </button>
          </div>
        </div>
      </div>

      <!-- Контент слайдов -->
      <div class="ws-body">
        {#key slide}
          <div class="ws-slide">
            {#if slide === 0}
              <div class="ws-kicker">ТВОЙ МУЗЫКАЛЬНЫЙ ИТОГ</div>
              {#if recap.topTracks.length > 0}
                <div class="ws-collage">
                  {#each recap.topTracks.slice(0, 3) as item, idx (item.track.id)}
                    {#if item.track.artwork}
                      <img
                        class={`ws-col-img c${idx}`}
                        src={item.track.artwork}
                        alt={item.track.title}
                      />
                    {/if}
                  {/each}
                </div>
              {/if}
              <h2 class="ws-hero">{periodTitle} в Flowly</h2>
              <p class="ws-sub">{recap.summary.headline}</p>
              <div class="ws-big-pill">{recap.summary.badge}</div>
            {:else if slide === 1}
              <div class="ws-kicker">ВРЕМЯ И РИТМ</div>
              <div class="ws-big-num">{animatedMinutes.toLocaleString('ru-RU')}</div>
              <div class="ws-hero compact">минут в музыке</div>
              <p class="ws-sub">{peakLabel}</p>
              <div class="ws-mini-stats">
                <div>
                  <strong>{recap.totalPlays}</strong>
                  <span>прослушиваний</span>
                </div>
                <div>
                  <strong>{recap.uniqueTracks}</strong>
                  <span>разных треков</span>
                </div>
                <div>
                  <strong>{recap.streakDays ?? 0} дн.</strong>
                  <span>серия</span>
                </div>
              </div>
            {:else if slide === 2}
              <div class="ws-kicker">ДНК ТВОЕГО ВКУСА</div>
              <h2 class="ws-hero">{topGenre}</h2>
              <p class="ws-sub">Твой главный жанр среди {recap.genres.length || 1} направлений</p>
              <div class="ws-genres">
                {#each recap.genres.slice(0, 4) as g, idx (g.genre)}
                  <div class="ws-genre-row" style={`--d: ${idx * 90}ms`}>
                    <div class="ws-genre-head">
                      <span>{formatGenre(g.genre)}</span>
                      <span>{Math.round(g.percent)}%</span>
                    </div>
                    <div class="ws-genre-track">
                      <div class="ws-genre-fill" style={`--w: ${Math.max(8, g.percent)}%`}></div>
                    </div>
                  </div>
                {/each}
              </div>
            {:else if slide === 3}
              <div class="ws-kicker">АРТИСТ №1</div>
              {#if topArtist}
                <div class="ws-spotlight">
                  {#if topArtist.artwork}
                    <img class="ws-cover round pulse" src={topArtist.artwork} alt={topArtist.name} />
                  {:else}
                    <div class="ws-cover round fallback"><Disc3 size={48} /></div>
                  {/if}
                </div>
                <h2 class="ws-hero">{topArtist.name}</h2>
                <p class="ws-sub">{topArtist.plays} прослушиваний — твой главный саундтрек</p>
              {:else}
                <h2 class="ws-hero">Твой топ артистов</h2>
              {/if}
            {:else if slide === 4}
              <div class="ws-kicker">ТОП-5 АРТИСТОВ</div>
              <h2 class="ws-hero compact">Кто звучал чаще всех</h2>
              <div class="ws-list">
                {#each recap.topArtists.slice(0, 5) as art, idx (art.name)}
                  <div class="ws-row" style={`--d: ${idx * 75}ms`}>
                    <span class="ws-num">{idx + 1}</span>
                    {#if art.artwork}
                      <img class="ws-mini-art round" src={art.artwork} alt={art.name} />
                    {/if}
                    <span class="ws-name">{art.name}</span>
                    <span class="ws-meta">{art.plays}</span>
                  </div>
                {/each}
              </div>
            {:else if slide === 5}
              <div class="ws-kicker">ТРЕК НА РЕПИТЕ</div>
              {#if topTrack}
                <div class="ws-spotlight">
                  {#if topTrack.track.artwork}
                    <img class="ws-cover spin-glow" src={topTrack.track.artwork} alt={topTrack.track.title} />
                  {/if}
                </div>
                <h2 class="ws-hero compact">{topTrack.track.title}</h2>
                <p class="ws-sub">{topTrack.track.artist} · {topTrack.plays} раз</p>
                <button
                  type="button"
                  class="ws-play-chip"
                  onclick={() => {
                    void playIsolatedTrack(topTrack.track);
                  }}
                >
                  <Play size={13} fill="currentColor" />
                  <span>Включить сейчас</span>
                </button>
              {/if}
            {:else if slide === 6}
              <div class="ws-kicker">ТОП-5 ТРЕКОВ</div>
              <h2 class="ws-hero compact">Твоя пятёрка хитов</h2>
              <div class="ws-list">
                {#each recap.topTracks.slice(0, 5) as item, idx (item.track.id)}
                  <button
                    type="button"
                    class="ws-row clickable"
                    style={`--d: ${idx * 75}ms`}
                    onclick={() => {
                      void playIsolatedTrack(item.track);
                    }}
                  >
                    <span class="ws-num">{idx + 1}</span>
                    {#if item.track.artwork}
                      <img class="ws-mini-art" src={item.track.artwork} alt={item.track.title} />
                    {/if}
                    <span class="ws-name">{item.track.title}</span>
                    <span class="ws-meta">{item.plays}</span>
                  </button>
                {/each}
              </div>
            {:else}
              <div class="ws-kicker">ТВОЯ АУРА В FLOWLY</div>
              <div class="ws-big-pill">{recap.summary.badge}</div>
              <h2 class="ws-hero">{minutesTotal.toLocaleString('ru-RU')} мин · {topGenre}</h2>
              <p class="ws-sub">{recap.summary.description}</p>
              {#if recap.discovery?.artist}
                <div class="ws-discovery">Открытие периода: <strong>{recap.discovery.artist}</strong></div>
              {/if}
              <div class="ws-final-btns">
                <button
                  type="button"
                  class="ws-share-cta"
                  onclick={() => {
                    onClose();
                    onOpenShareCard();
                  }}
                >
                  <Share2 size={16} />
                  <span>Открыть карточку 9:16</span>
                </button>
                {#if onSavePlaylist && recap.topTracks.length > 0}
                  <button
                    type="button"
                    class="ws-save-pl-btn"
                    disabled={playlistSaving || playlistSaved}
                    onclick={async () => {
                      if (!onSavePlaylist || playlistSaving || playlistSaved) return;
                      playlistSaving = true;
                      try {
                        await onSavePlaylist();
                        playlistSaved = true;
                      } finally {
                        playlistSaving = false;
                      }
                    }}
                  >
                    <span>
                      {playlistSaved
                        ? 'Плейлист сохранён!'
                        : playlistSaving
                          ? 'Сохраняем...'
                          : 'Сохранить Топ-25 в плейлисты'}
                    </span>
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        {/key}
      </div>

      <!-- Плашка играющего фоном трека + навигация -->
      <div class="ws-bottom">
        {#if currentBgTrack && musicEnabled}
          <div class="ws-now-playing">
            <div class="ws-eq">
              <i></i><i></i><i></i><i></i>
            </div>
            <span>{currentBgTrack.title} — {currentBgTrack.artist}</span>
          </div>
        {/if}

        <div class="ws-nav">
          <button
            type="button"
            class="ws-nav-btn"
            disabled={slide === 0}
            onclick={() => goSlide(slide - 1)}
            aria-label="Назад"
          >
            <ChevronLeft size={18} />
          </button>
          <span class="ws-step">{slide + 1} / {TOTAL_SLIDES}</span>
          <button
            type="button"
            class="ws-nav-btn"
            onclick={() => goSlide(slide + 1)}
            aria-label="Дальше"
          >
            <ChevronRight size={18} />
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .ws-backdrop {
    position: fixed;
    inset: 0;
    z-index: 95;
    background: rgba(5, 6, 10, 0.86);
    backdrop-filter: blur(20px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 18px;
    animation: ws-fade 220ms ease;
  }

  @keyframes ws-fade {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  .ws-phone {
    position: relative;
    width: min(420px, 94vw);
    height: min(760px, 92vh);
    border-radius: 28px;
    overflow: hidden;
    background: #121217;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow: 0 32px 96px rgba(0, 0, 0, 0.78);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 16px 18px 18px;
    animation: ws-pop 280ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  @keyframes ws-pop {
    from { opacity: 0; transform: scale(0.93) translateY(12px); }
    to { opacity: 1; transform: scale(1) translateY(0); }
  }

  .ws-aura {
    position: absolute;
    inset: -25%;
    pointer-events: none;
    background:
      radial-gradient(circle at 20% 20%, rgba(34, 211, 102, 0.44), transparent 52%),
      radial-gradient(circle at 82% 24%, rgba(56, 189, 248, 0.38), transparent 52%),
      radial-gradient(circle at 50% 78%, rgba(244, 168, 150, 0.32), transparent 56%);
    filter: blur(36px);
    transition: transform 700ms cubic-bezier(0.22, 1, 0.36, 1), filter 700ms ease;
  }

  .ws-aura.mood-1 {
    transform: rotate(35deg) scale(1.08);
    filter: blur(38px) hue-rotate(36deg);
  }

  .ws-aura.mood-2 {
    transform: rotate(-28deg) scale(1.12);
    filter: blur(38px) hue-rotate(-40deg);
  }

  .ws-aura.mood-3 {
    transform: rotate(65deg) scale(1.06);
    filter: blur(38px) hue-rotate(95deg);
  }

  .ws-top {
    position: relative;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .ws-bars {
    display: grid;
    gap: 4px;
  }

  .ws-bar-track {
    height: 3.5px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.22);
    overflow: hidden;
    cursor: pointer;
  }

  .ws-bar-fill {
    height: 100%;
    background: #fff;
    border-radius: 999px;
    transition: width 50ms linear;
  }

  .ws-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ws-brand {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 10px;
    font-weight: 800;
    letter-spacing: 0.06em;
    color: #f4a896;
  }

  .ws-head-btns {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .ws-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(0, 0, 0, 0.38);
    color: #fff;
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: transform 100ms ease, background-color 140ms ease;
  }

  .ws-icon-btn:active {
    transform: scale(0.9);
  }

  .ws-body {
    position: relative;
    z-index: 2;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 0;
  }

  .ws-slide {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 12px;
    animation: ws-slide-in 360ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  @keyframes ws-slide-in {
    from { opacity: 0; transform: translateY(18px) scale(0.96); }
    to { opacity: 1; transform: translateY(0) scale(1); }
  }

  .ws-kicker {
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.14em;
    color: rgba(255, 255, 255, 0.65);
  }

  .ws-hero {
    margin: 0;
    font-size: 31px;
    font-weight: 900;
    line-height: 1.08;
    letter-spacing: -0.025em;
    color: #f4a896;
  }

  .ws-hero.compact {
    font-size: 24px;
  }

  .ws-sub {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    color: rgba(255, 255, 255, 0.8);
    max-width: 320px;
  }

  .ws-collage {
    position: relative;
    width: 210px;
    height: 136px;
    margin: 4px 0;
  }

  .ws-col-img {
    position: absolute;
    width: 108px;
    height: 108px;
    border-radius: 14px;
    object-fit: cover;
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.16);
    animation: ws-float 4s ease-in-out infinite alternate;
  }

  .ws-col-img.c0 { left: 50%; top: 10px; transform: translateX(-50%) rotate(-3deg); z-index: 3; }
  .ws-col-img.c1 { left: 6px; top: 22px; transform: rotate(-10deg) scale(0.88); z-index: 2; animation-delay: 0.4s; }
  .ws-col-img.c2 { right: 6px; top: 22px; transform: rotate(9deg) scale(0.88); z-index: 1; animation-delay: 0.8s; }

  @keyframes ws-float {
    from { margin-top: 0; }
    to { margin-top: -6px; }
  }

  .ws-big-pill {
    padding: 6px 15px;
    border-radius: 999px;
    background: rgba(244, 168, 150, 0.16);
    border: 1px solid rgba(244, 168, 150, 0.45);
    color: #f4a896;
    font-size: 12.5px;
    font-weight: 800;
  }

  .ws-spotlight {
    padding: 6px;
    border-radius: 24px;
    background: radial-gradient(circle, rgba(244, 168, 150, 0.25), transparent 72%);
  }

  .ws-cover {
    width: 152px;
    height: 152px;
    border-radius: 18px;
    object-fit: cover;
    box-shadow: 0 20px 48px rgba(0, 0, 0, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.16);
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(255, 255, 255, 0.06);
  }

  .ws-cover.round {
    border-radius: 50%;
  }

  .ws-cover.pulse {
    animation: ws-pulse 3.2s ease-in-out infinite alternate;
  }

  .ws-cover.spin-glow {
    animation: ws-pulse 2.6s ease-in-out infinite alternate;
  }

  @keyframes ws-pulse {
    from { transform: scale(1); }
    to { transform: scale(1.045); }
  }

  .ws-play-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 999px;
    border: none;
    background: #fff;
    color: #141418;
    font-size: 12px;
    font-weight: 800;
    cursor: pointer;
  }

  .ws-genres {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 6px;
  }

  .ws-genre-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    animation: ws-row-in 360ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    animation-delay: var(--d, 0ms);
  }

  .ws-genre-head {
    display: flex;
    justify-content: space-between;
    font-size: 12.5px;
    font-weight: 700;
    color: #fff;
  }

  .ws-genre-track {
    height: 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }

  .ws-genre-fill {
    width: var(--w, 20%);
    height: 100%;
    border-radius: 999px;
    background: linear-gradient(90deg, #34d399, #f4a896);
    animation: ws-bar-grow 700ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
  }

  @keyframes ws-bar-grow {
    from { width: 0%; }
    to { width: var(--w, 20%); }
  }

  .ws-list {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 4px;
  }

  .ws-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 11px;
    border-radius: 12px;
    border: none;
    background: rgba(255, 255, 255, 0.065);
    text-align: left;
    animation: ws-row-in 340ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    animation-delay: var(--d, 0ms);
  }

  .ws-row.clickable {
    cursor: pointer;
    transition: background-color 140ms ease, transform 100ms ease;
  }

  .ws-row.clickable:hover {
    background: rgba(255, 255, 255, 0.12);
  }

  .ws-mini-art {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .ws-mini-art.round {
    border-radius: 50%;
  }

  @keyframes ws-row-in {
    from { opacity: 0; transform: translateX(-12px); }
    to { opacity: 1; transform: translateX(0); }
  }

  .ws-num {
    width: 18px;
    font-size: 13px;
    font-weight: 800;
    color: #f4a896;
    flex-shrink: 0;
  }

  .ws-name {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    font-weight: 700;
    color: #fff;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-meta {
    font-size: 11.5px;
    color: rgba(255, 255, 255, 0.62);
    font-variant-numeric: tabular-nums;
  }

  .ws-big-num {
    font-size: 56px;
    font-weight: 900;
    line-height: 1;
    color: #f4a896;
    font-variant-numeric: tabular-nums;
  }

  .ws-mini-stats {
    display: flex;
    gap: 24px;
    margin-top: 8px;
  }

  .ws-mini-stats > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ws-mini-stats strong {
    font-size: 20px;
    font-weight: 800;
    color: #fff;
  }

  .ws-mini-stats span {
    font-size: 11px;
    color: rgba(255, 255, 255, 0.6);
  }

  .ws-discovery {
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.78);
    padding: 6px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.06);
  }

  .ws-share-cta {
    margin-top: 8px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 12px 22px;
    border-radius: 999px;
    border: none;
    background: #f4a896;
    color: #141418;
    font-size: 13.5px;
    font-weight: 800;
    cursor: pointer;
    box-shadow: 0 12px 28px rgba(244, 168, 150, 0.35);
    transition: transform 140ms ease;
  }

  .ws-share-cta:hover {
    transform: translateY(-2px);
  }

  .ws-final-btns {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
  }

  .ws-save-pl-btn {
    padding: 9px 18px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.18);
    background: rgba(255, 255, 255, 0.08);
    color: #fff;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    transition: background-color 140ms ease;
  }

  .ws-save-pl-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.14);
  }

  .ws-save-pl-btn:disabled {
    opacity: 0.72;
    cursor: default;
  }

  .ws-bottom {
    position: relative;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .ws-now-playing {
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    padding: 5px 12px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.38);
    border: 1px solid rgba(255, 255, 255, 0.1);
    font-size: 11px;
    color: rgba(255, 255, 255, 0.85);
  }

  .ws-now-playing span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-eq {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 11px;
    flex-shrink: 0;
  }

  .ws-eq i {
    display: block;
    width: 2px;
    height: 4px;
    border-radius: 2px;
    background: #f4a896;
    animation: ws-eq-bounce 0.7s ease-in-out infinite alternate;
  }

  .ws-eq i:nth-child(2) { animation-delay: 0.18s; }
  .ws-eq i:nth-child(3) { animation-delay: 0.34s; }
  .ws-eq i:nth-child(4) { animation-delay: 0.1s; }

  @keyframes ws-eq-bounce {
    from { height: 3px; }
    to { height: 11px; }
  }

  .ws-nav {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .ws-nav-btn {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: #fff;
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .ws-nav-btn:disabled {
    opacity: 0.3;
    cursor: default;
  }

  .ws-step {
    font-size: 11.5px;
    font-weight: 700;
    color: rgba(255, 255, 255, 0.65);
  }
</style>
