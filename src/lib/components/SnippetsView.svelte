<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import {
    Play,
    Pause,
    Heart,
    ThumbsDown,
    Plus,
    RotateCcw,
    ChevronUp,
    ChevronDown,
    RefreshCw,
    Sparkles,
    Disc3,
    Check,
    Flame,
  } from 'lucide-svelte';
  import * as api from '../api';
  import { formatGenre } from '../genres';
  import { audioEngine } from '../audioEngine';
  import type { Playlist, SourceKind, Track } from '../types';

  interface Props {
    enabledSources: SourceKind[];
    likedIds: Set<string>;
    localPlaylists: Playlist[];
    volume: number;
    audioProxyPort: number;
    mainIsPlaying: boolean;
    onPauseMain: () => void;
    onPlayFullTrack: (track: Track, queue?: Track[], source?: string) => void;
    onToggleLike: (track: Track) => void;
    onAddToPlaylist: (playlistId: string, track: Track) => void;
    onOpenArtist: (artist: string) => void;
  }

  let {
    enabledSources = ['yandex', 'soundcloud'],
    likedIds = new Set(),
    localPlaylists = [],
    volume = 80,
    audioProxyPort = 0,
    mainIsPlaying = false,
    onPauseMain,
    onPlayFullTrack,
    onToggleLike,
    onAddToPlaylist,
    onOpenArtist,
  }: Props = $props();

  const SNIPPET_LEN = 22;

  let sourceFilter = $state<SourceKind | null>(null);
  let feed = $state<Track[]>([]);
  let loading = $state(false);
  let loadingMore = $state(false);
  let activeIdx = $state(0);
  let autoSwipe = $state(true);

  let isSnippetPlaying = $state(false);
  let isBuffering = $state(false);
  let snippetElapsed = $state(0);
  let snippetStartSec = $state(0);
  let isDropDetected = $state(false);
  let playlistMenuFor = $state<string | null>(null);
  let addedPlaylistId = $state<string | null>(null);

  let feedEl = $state<HTMLDivElement | undefined>(undefined);
  let audioEl = $state<HTMLAudioElement | undefined>(undefined);

  const urlCache = new Map<string, string>();
  const peakCache = new Map<string, number | null>();
  const seenIds = new Set<string>();
  let playToken = 0;

  const currentTrack = $derived(feed[activeIdx] ?? null);

  function fmtSec(sec: number): string {
    const s = Math.max(0, Math.floor(sec));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  }

  function toProxyUrl(track: Track, rawUrl: string): string {
    if (audioProxyPort > 0 && rawUrl.startsWith('http')) {
      return `http://127.0.0.1:${audioProxyPort}/proxy?source=${track.source}&url=${encodeURIComponent(rawUrl)}`;
    }
    return rawUrl;
  }

  async function resolveTrackUrl(track: Track): Promise<string | null> {
    if (urlCache.has(track.id)) return urlCache.get(track.id)!;
    if (track.source === 'local' && track.playbackUrl) {
      urlCache.set(track.id, track.playbackUrl);
      return track.playbackUrl;
    }
    const resolved = await api.revalidatePlaybackUrl(track).catch(() => null);
    const finalUrl = resolved || track.playbackUrl || null;
    if (finalUrl) {
      urlCache.set(track.id, finalUrl);
    }
    return finalUrl;
  }

  async function resolveStartSec(track: Track): Promise<{ start: number; detected: boolean }> {
    const dur = track.duration || 0;
    if (track.source === 'soundcloud' && dur >= 35) {
      if (!peakCache.has(track.id)) {
        const peak = await api.getSnippetPeak(track.id, dur);
        peakCache.set(track.id, peak);
      }
      const cached = peakCache.get(track.id);
      if (typeof cached === 'number' && Number.isFinite(cached)) {
        return { start: Math.floor(cached), detected: true };
      }
    }
    if (dur > SNIPPET_LEN + 18) {
      return { start: Math.min(55, Math.floor(dur * 0.34)), detected: false };
    }
    return { start: 0, detected: false };
  }

  function prefetchNext(idx: number) {
    const next = feed[idx + 1];
    if (!next) return;
    void resolveTrackUrl(next);
    void resolveStartSec(next);
  }

  async function loadInitialFeed(reset = false) {
    if (loading) return;
    loading = true;
    if (reset) {
      seenIds.clear();
      feed = [];
      activeIdx = 0;
      stopAudio();
    }
    try {
      const items = await api.getSnippetFeed(sourceFilter, Array.from(seenIds));
      for (const t of items) seenIds.add(t.id);
      feed = items;
      activeIdx = 0;
      if (items.length > 0) {
        void startSnippetAt(0);
      }
    } finally {
      loading = false;
    }
  }

  async function loadMoreIfNeeded(idx: number) {
    if (loadingMore || feed.length - idx > 5) return;
    loadingMore = true;
    try {
      const more = await api.getSnippetFeed(sourceFilter, Array.from(seenIds));
      const fresh = more.filter((t) => !seenIds.has(t.id));
      for (const t of fresh) seenIds.add(t.id);
      if (fresh.length > 0) {
        feed = [...feed, ...fresh];
      }
    } finally {
      loadingMore = false;
    }
  }

  function toAudioVolume(pct: number): number {
    const norm = Math.max(0, Math.min(1, pct / 100));
    return Math.pow(norm, 2.0);
  }

  function computeSnippetGain(rel: number): number {
    if (rel < 1.2) return Math.max(0.08, rel / 1.2);
    if (rel > SNIPPET_LEN - 1.4) return Math.max(0.05, (SNIPPET_LEN - rel) / 1.4);
    return 1;
  }

  function syncSnippetVolume() {
    if (!audioEl) return;
    const base = toAudioVolume(volume);
    if (base <= 0) {
      audioEl.volume = 0;
      return;
    }
    const rel = Math.max(0, audioEl.currentTime - snippetStartSec);
    audioEl.volume = Math.max(0, Math.min(1, base * computeSnippetGain(rel)));
  }

  $effect(() => {
    void volume;
    syncSnippetVolume();
  });

  $effect(() => {
    if (mainIsPlaying && isSnippetPlaying && audioEl && !audioEl.paused) {
      audioEl.pause();
      isSnippetPlaying = false;
    }
  });

  function stopAudio() {
    if (!audioEl) return;
    audioEl.onloadedmetadata = null;
    audioEl.oncanplay = null;
    audioEl.onseeked = null;
    audioEl.pause();
    audioEl.removeAttribute('src');
    audioEl.load();
    isSnippetPlaying = false;
    isBuffering = false;
    snippetElapsed = 0;
  }

  async function startSnippetAt(idx: number) {
    const track = feed[idx];
    if (!track || !audioEl) return;
    const token = ++playToken;
    playlistMenuFor = null;
    isBuffering = true;
    isSnippetPlaying = false;
    snippetElapsed = 0;

    if (mainIsPlaying) {
      onPauseMain();
    }

    const [rawUrl, startInfo] = await Promise.all([
      resolveTrackUrl(track),
      resolveStartSec(track),
    ]);
    if (token !== playToken || !audioEl) return;
    if (!rawUrl) {
      isBuffering = false;
      if (idx + 1 < feed.length) {
        scrollToIdx(idx + 1);
      }
      return;
    }

    snippetStartSec = startInfo.start;
    isDropDetected = startInfo.detected;
    audioEngine.attachExtraAudio(audioEl);
    audioEl.onloadedmetadata = null;
    audioEl.oncanplay = null;
    audioEl.onseeked = null;
    const src = toProxyUrl(track, rawUrl);
    audioEl.src = src;
    audioEl.volume = 0;

    let started = false;
    const doPlay = () => {
      if (!audioEl || token !== playToken || started) return;
      started = true;
      audioEngine.attachExtraAudio(audioEl);
      syncSnippetVolume();
      audioEl
        .play()
        .then(() => {
          if (token === playToken) {
            isSnippetPlaying = true;
            isBuffering = false;
            syncSnippetVolume();
            prefetchNext(idx);
            void loadMoreIfNeeded(idx);
          }
        })
        .catch(() => {
          if (token === playToken) {
            isBuffering = false;
            isSnippetPlaying = false;
          }
        });
    };

    const prepareSeekAndPlay = () => {
      if (!audioEl || token !== playToken || started) return;
      const canSeek =
        startInfo.start > 0 &&
        Number.isFinite(audioEl.duration) &&
        audioEl.duration > startInfo.start + 6;
      if (!canSeek) {
        snippetStartSec = 0;
        doPlay();
        return;
      }
      let seekFallback: ReturnType<typeof setTimeout> | null = setTimeout(() => {
        seekFallback = null;
        if (audioEl) audioEl.onseeked = null;
        doPlay();
      }, 900);
      audioEl.onseeked = () => {
        if (seekFallback) {
          clearTimeout(seekFallback);
          seekFallback = null;
        }
        if (audioEl) audioEl.onseeked = null;
        doPlay();
      };
      try {
        audioEl.currentTime = startInfo.start;
      } catch {
        if (seekFallback) clearTimeout(seekFallback);
        snippetStartSec = 0;
        doPlay();
      }
    };

    if (audioEl.readyState >= 1) {
      prepareSeekAndPlay();
    } else {
      audioEl.onloadedmetadata = () => {
        if (audioEl) audioEl.onloadedmetadata = null;
        prepareSeekAndPlay();
      };
    }
  }

  let stallTimer: ReturnType<typeof setTimeout> | null = null;
  function handleAudioStalled() {
    if (!audioEl || !isSnippetPlaying) return;
    if (stallTimer) clearTimeout(stallTimer);
    stallTimer = setTimeout(() => {
      stallTimer = null;
      if (!audioEl || !isSnippetPlaying) return;
      if (audioEl.paused || audioEl.readyState < 3) {
        void audioEl.play().catch(() => {});
      }
    }, 1200);
  }

  function handleAudioTimeUpdate() {
    if (!audioEl || !isSnippetPlaying) return;
    if (stallTimer) {
      clearTimeout(stallTimer);
      stallTimer = null;
    }
    const rel = Math.max(0, audioEl.currentTime - snippetStartSec);
    snippetElapsed = rel;
    syncSnippetVolume();

    if (rel >= SNIPPET_LEN) {
      if (currentTrack) {
        void api.reportWaveFeedback(currentTrack, true, Math.round(rel));
      }
      if (autoSwipe && activeIdx + 1 < feed.length) {
        scrollToIdx(activeIdx + 1);
      } else {
        // Повтор сниппета с начала отрывка
        audioEl.currentTime = snippetStartSec;
      }
    }
  }

  function togglePlayPause() {
    if (!audioEl) return;
    if (isSnippetPlaying) {
      audioEl.pause();
      isSnippetPlaying = false;
    } else if (audioEl.src) {
      if (mainIsPlaying) onPauseMain();
      void audioEl.play().then(() => {
        isSnippetPlaying = true;
      });
    } else if (currentTrack) {
      void startSnippetAt(activeIdx);
    }
  }

  function replaySnippet() {
    if (!audioEl || !currentTrack) return;
    if (audioEl.src) {
      audioEl.currentTime = snippetStartSec;
      if (!isSnippetPlaying) {
        if (mainIsPlaying) onPauseMain();
        void audioEl.play().then(() => {
          isSnippetPlaying = true;
        });
      }
    } else {
      void startSnippetAt(activeIdx);
    }
  }

  function scrollToIdx(idx: number) {
    if (!feedEl || idx < 0 || idx >= feed.length) return;
    const h = feedEl.clientHeight;
    feedEl.scrollTo({ top: idx * h, behavior: 'smooth' });
  }

  let scrollDebounce: ReturnType<typeof setTimeout> | null = null;
  function handleScroll() {
    if (!feedEl) return;
    const h = Math.max(1, feedEl.clientHeight);
    const idx = Math.round(feedEl.scrollTop / h);
    if (idx !== activeIdx && idx >= 0 && idx < feed.length) {
      if (scrollDebounce) clearTimeout(scrollDebounce);
      scrollDebounce = setTimeout(() => {
        const prev = feed[activeIdx];
        if (prev && snippetElapsed > 0) {
          void api.reportWaveFeedback(prev, snippetElapsed >= 10, Math.round(snippetElapsed));
        }
        activeIdx = idx;
        void startSnippetAt(idx);
      }, 110);
    }
  }

  function handleDislikeAndNext(track: Track) {
    void api.reportWaveFeedback(track, false, Math.round(snippetElapsed));
    if (activeIdx + 1 < feed.length) {
      scrollToIdx(activeIdx + 1);
    } else {
      void loadMoreIfNeeded(activeIdx);
    }
  }

  function handleLikeSnippet(track: Track) {
    const already = likedIds.has(track.id);
    onToggleLike(track);
    if (!already) {
      void api.reportWaveFeedback(track, true, Math.round(snippetElapsed));
    }
  }

  function handleOpenFull(track: Track) {
    stopAudio();
    const tail = feed.slice(activeIdx);
    onPlayFullTrack(track, tail.length > 0 ? tail : [track], 'Из сниппетов');
  }

  function handleKeyDown(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA') return;
    if (e.code === 'ArrowDown') {
      e.preventDefault();
      scrollToIdx(activeIdx + 1);
    } else if (e.code === 'ArrowUp') {
      e.preventDefault();
      scrollToIdx(activeIdx - 1);
    } else if (e.code === 'Space') {
      e.preventDefault();
      togglePlayPause();
    } else if (e.code === 'KeyL' && currentTrack) {
      e.preventDefault();
      handleLikeSnippet(currentTrack);
    } else if (e.code === 'Enter' && currentTrack) {
      e.preventDefault();
      handleOpenFull(currentTrack);
    }
  }

  onMount(() => {
    void loadInitialFeed(true);
    window.addEventListener('keydown', handleKeyDown);
  });

  onDestroy(() => {
    window.removeEventListener('keydown', handleKeyDown);
    if (scrollDebounce) clearTimeout(scrollDebounce);
    stopAudio();
  });
</script>

<audio
  bind:this={audioEl}
  crossorigin="anonymous"
  preload="auto"
  ontimeupdate={handleAudioTimeUpdate}
  onstalled={handleAudioStalled}
  onwaiting={handleAudioStalled}
  onpause={() => {
    if (audioEl && !audioEl.ended && audioEl.src) {
      isSnippetPlaying = false;
    }
  }}
  onplay={() => {
    isSnippetPlaying = true;
    isBuffering = false;
    syncSnippetVolume();
  }}
  onended={() => {
    if (autoSwipe && activeIdx + 1 < feed.length) scrollToIdx(activeIdx + 1);
  }}
></audio>

<section class="snippets-shell">
  <!-- Верхняя панель фильтров -->
  <header class="snip-topbar">
    <div class="snip-brand">
      <Flame size={16} />
      <span>Сниппеты</span>
    </div>

    <div class="snip-filters">
      <button
        type="button"
        class="snip-chip"
        class:active={sourceFilter === null}
        onclick={() => {
          sourceFilter = null;
          void loadInitialFeed(true);
        }}
      >
        Все
      </button>
      {#if enabledSources.includes('yandex')}
        <button
          type="button"
          class="snip-chip"
          class:active={sourceFilter === 'yandex'}
          onclick={() => {
            sourceFilter = 'yandex';
            void loadInitialFeed(true);
          }}
        >
          Яндекс
        </button>
      {/if}
      {#if enabledSources.includes('soundcloud')}
        <button
          type="button"
          class="snip-chip"
          class:active={sourceFilter === 'soundcloud'}
          onclick={() => {
            sourceFilter = 'soundcloud';
            void loadInitialFeed(true);
          }}
        >
          SoundCloud
        </button>
      {/if}
    </div>

    <div class="snip-top-right">
      <button
        type="button"
        class="snip-chip"
        class:active={autoSwipe}
        onclick={() => (autoSwipe = !autoSwipe)}
        title="Автоматически перелистывать после окончания сниппета"
      >
        Авто-свайп
      </button>
      <button
        type="button"
        class="snip-ico-btn"
        onclick={() => loadInitialFeed(true)}
        title="Обновить ленту сниппетов"
        aria-label="Обновить"
      >
        <RefreshCw size={14} class={loading ? 'spin' : ''} />
      </button>
    </div>
  </header>

  {#if loading && feed.length === 0}
    <div class="snip-empty">
      <Disc3 size={34} class="spin" />
      <p>Подбираем сочные фрагменты из рекомендаций…</p>
    </div>
  {:else if feed.length === 0}
    <div class="snip-empty">
      <Flame size={34} />
      <p>Не удалось загрузить сниппеты — проверьте подключение сервисов.</p>
      <button type="button" class="snip-retry" onclick={() => loadInitialFeed(true)}>Попробовать снова</button>
    </div>
  {:else}
    <div class="snip-feed" bind:this={feedEl} onscroll={handleScroll}>
      {#each feed as track, idx (track.id)}
        {@const isCurrent = idx === activeIdx}
        {@const liked = likedIds.has(track.id)}
        {@const pct = isCurrent ? Math.min(100, (snippetElapsed / SNIPPET_LEN) * 100) : 0}
        <article class="snip-slide">
          {#if track.artwork}
            <div class="snip-bg" style={`background-image: url("${track.artwork}")`}></div>
          {/if}
          <div class="snip-vignette"></div>

          <div class="snip-stage">
            <div class="snip-card">
              <!-- Обложка + Play/Pause оверлей -->
              <button
                type="button"
                class="snip-cover-wrap"
                class:playing={isCurrent && isSnippetPlaying}
                onclick={() => (isCurrent ? togglePlayPause() : scrollToIdx(idx))}
                aria-label={isCurrent && isSnippetPlaying ? 'Пауза' : 'Играть сниппет'}
              >
                {#if track.artwork}
                  <img src={track.artwork} alt={track.title} class="snip-cover" />
                {:else}
                  <div class="snip-cover snip-cover-empty"><Disc3 size={48} /></div>
                {/if}
                <div class="snip-play-badge" class:buffering={isCurrent && isBuffering}>
                  {#if isCurrent && isBuffering}
                    <span class="snip-spinner" aria-label="Загрузка"></span>
                  {:else if isCurrent && isSnippetPlaying}
                    <span class="snip-play-pill"><Pause size={20} fill="currentColor" /></span>
                  {:else}
                    <span class="snip-play-pill"><Play size={20} fill="currentColor" /></span>
                  {/if}
                </div>
              </button>

              <!-- Информация о треке -->
              <div class="snip-meta">
                <div class="snip-badges">
                  {#if enabledSources.length > 1 || track.source === 'local'}
                    <span class="snip-src-badge" class:sc={track.source === 'soundcloud'}>
                      {track.source === 'soundcloud' ? 'SoundCloud' : 'Яндекс Музыка'}
                    </span>
                  {/if}
                  {#if track.genre}
                    <span class="snip-genre-badge">{formatGenre(track.genre)}</span>
                  {/if}
                  {#if isCurrent}
                    <span class="snip-drop-badge">
                      <Sparkles size={11} />
                      {isDropDetected ? 'Дроп' : 'Фрагмент'} · {fmtSec(snippetStartSec)}–{fmtSec(snippetStartSec + SNIPPET_LEN)}
                    </span>
                  {/if}
                </div>

                <h2 class="snip-title">{track.title}</h2>
                <button
                  type="button"
                  class="snip-artist"
                  onclick={() => onOpenArtist(track.artist)}
                >
                  {track.artist}
                </button>

                <!-- Прогресс 22-секундного сниппета -->
                <div class="snip-progress-wrap">
                  <div class="snip-progress-track">
                    <div class="snip-progress-fill" style={`width: ${pct}%`}></div>
                  </div>
                  <div class="snip-progress-times">
                    <span>{isCurrent ? fmtSec(snippetElapsed) : '0:00'}</span>
                    <span>{fmtSec(SNIPPET_LEN)} · трек {fmtSec(track.duration)}</span>
                  </div>
                </div>

                <div class="snip-cta-row">
                  <button
                    type="button"
                    class="snip-full-btn"
                    onclick={() => handleOpenFull(track)}
                  >
                    <Play size={14} fill="currentColor" />
                    <span>Слушать целиком</span>
                  </button>
                  <button
                    type="button"
                    class="snip-replay-btn"
                    onclick={replaySnippet}
                    title="Повторить фрагмент"
                  >
                    <RotateCcw size={14} />
                  </button>
                </div>
              </div>
            </div>

            <!-- Правая панель быстрых действий (как в Reels/Spotify) -->
            <div class="snip-rail">
              <button
                type="button"
                class="rail-btn"
                class:liked
                onclick={() => handleLikeSnippet(track)}
                title="Нравится (L)"
              >
                <Heart size={20} fill={liked ? 'currentColor' : 'none'} />
                <span>{liked ? 'В любимом' : 'Лайк'}</span>
              </button>

              <button
                type="button"
                class="rail-btn"
                onclick={() => handleDislikeAndNext(track)}
                title="Не моё — следующий"
              >
                <ThumbsDown size={19} />
                <span>Мимо</span>
              </button>

              <div class="rail-pl-wrap">
                <button
                  type="button"
                  class="rail-btn"
                  onclick={() => (playlistMenuFor = playlistMenuFor === track.id ? null : track.id)}
                  title="Добавить в плейлист"
                >
                  <Plus size={20} />
                  <span>Плейлист</span>
                </button>

                {#if playlistMenuFor === track.id}
                  <div class="rail-pl-menu">
                    {#if localPlaylists.length === 0}
                      <div class="rail-pl-empty">Нет локальных плейлистов</div>
                    {:else}
                      {#each localPlaylists as pl (pl.id)}
                        <button
                          type="button"
                          class="rail-pl-item"
                          onclick={() => {
                            onAddToPlaylist(pl.id, track);
                            addedPlaylistId = pl.id;
                            setTimeout(() => {
                              addedPlaylistId = null;
                              playlistMenuFor = null;
                            }, 700);
                          }}
                        >
                          <span>{pl.title}</span>
                          {#if addedPlaylistId === pl.id}
                            <Check size={13} />
                          {/if}
                        </button>
                      {/each}
                    {/if}
                  </div>
                {/if}
              </div>

              <div class="rail-nav">
                <button
                  type="button"
                  class="rail-nav-btn"
                  disabled={idx === 0}
                  onclick={() => scrollToIdx(idx - 1)}
                  title="Предыдущий (↑)"
                  aria-label="Предыдущий"
                >
                  <ChevronUp size={18} />
                </button>
                <button
                  type="button"
                  class="rail-nav-btn"
                  disabled={idx >= feed.length - 1}
                  onclick={() => scrollToIdx(idx + 1)}
                  title="Следующий (↓)"
                  aria-label="Следующий"
                >
                  <ChevronDown size={18} />
                </button>
              </div>
            </div>
          </div>
        </article>
      {/each}
    </div>
  {/if}
</section>

<style>
  .snippets-shell {
    position: relative;
    height: calc(100vh - 132px);
    min-height: 480px;
    border-radius: 0;
    overflow: hidden;
    background: transparent;
    border: none;
    display: flex;
    flex-direction: column;
  }

  .snip-topbar {
    position: absolute;
    top: 14px;
    left: 16px;
    right: 16px;
    z-index: 12;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    pointer-events: none;
  }

  .snip-brand,
  .snip-filters,
  .snip-top-right {
    pointer-events: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 999px;
    background: rgba(14, 14, 19, 0.72);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.1);
  }

  .snip-brand {
    padding: 6px 12px;
    font-size: 13px;
    font-weight: 700;
    color: #fff;
  }

  .snip-chip {
    border: none;
    border-radius: 999px;
    padding: 5px 12px;
    background: transparent;
    color: rgba(255, 255, 255, 0.68);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.14s ease;
  }

  .snip-chip:hover {
    color: #fff;
  }

  .snip-chip.active {
    background: var(--accent, #ff6b2c);
    color: #09090d;
  }

  .snip-ico-btn {
    width: 28px;
    height: 28px;
    border-radius: 999px;
    border: none;
    background: rgba(255, 255, 255, 0.06);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .snip-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    color: var(--muted, #8e8e98);
    text-align: center;
    padding: 24px;
  }

  .snip-retry {
    padding: 8px 16px;
    border-radius: 999px;
    border: none;
    background: var(--accent, #ff6b2c);
    color: #09090d;
    font-weight: 700;
    cursor: pointer;
  }

  .snip-feed {
    flex: 1;
    overflow-y: auto;
    scroll-snap-type: y mandatory;
    scrollbar-width: none;
  }

  .snip-feed::-webkit-scrollbar {
    display: none;
  }

  .snip-slide {
    position: relative;
    height: 100%;
    scroll-snap-align: start;
    scroll-snap-stop: always;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 64px 28px 28px;
    overflow: hidden;
  }

  .snip-bg {
    position: absolute;
    inset: -30px;
    background-size: cover;
    background-position: center;
    filter: blur(44px) saturate(1.35) brightness(0.45);
    transform: scale(1.12);
    z-index: 0;
  }

  .snip-vignette {
    position: absolute;
    inset: 0;
    background: radial-gradient(circle at 45% 45%, rgba(12, 12, 16, 0.28), rgba(8, 8, 12, 0.88));
    z-index: 1;
  }

  .snip-stage {
    position: relative;
    z-index: 2;
    width: min(860px, 100%);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 28px;
  }

  .snip-card {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 28px;
    padding: 26px 30px 26px 26px;
    border-radius: 26px;
    background: rgba(16, 16, 22, 0.64);
    backdrop-filter: blur(28px);
    -webkit-backdrop-filter: blur(28px);
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.12),
      0 26px 64px rgba(0, 0, 0, 0.48);
  }

  @media (max-width: 760px) {
    .snip-card {
      flex-direction: column;
      text-align: center;
    }
    .snip-badges,
    .snip-cta-row {
      justify-content: center;
    }
  }

  .snip-cover-wrap {
    position: relative;
    flex: 0 0 256px;
    width: 256px;
    height: 256px;
    border-radius: 18px;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.16);
    padding: 0;
    background: #141418;
    cursor: pointer;
    transition: transform 0.25s ease;
  }

  .snip-cover-wrap.playing {
    transform: scale(1.02);
    box-shadow: 0 12px 36px color-mix(in srgb, var(--accent, #ff6b2c) 28%, transparent);
  }

  .snip-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .snip-cover-empty {
    display: flex;
    align-items: center;
    justify-content: center;
    color: rgba(255, 255, 255, 0.4);
  }

  .snip-play-badge {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.22);
    color: #fff;
    opacity: 0;
    transition: opacity 0.18s ease;
  }

  .snip-play-badge.buffering,
  .snip-cover-wrap:hover .snip-play-badge,
  .snip-cover-wrap:not(.playing) .snip-play-badge {
    opacity: 1;
  }

  .snip-play-pill {
    width: 48px;
    height: 48px;
    border-radius: 999px;
    background: rgba(14, 14, 20, 0.72);
    backdrop-filter: blur(10px);
    border: 1px solid rgba(255, 255, 255, 0.2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.35);
  }

  .snip-spinner {
    width: 30px;
    height: 30px;
    border-radius: 999px;
    border: 2.5px solid rgba(255, 255, 255, 0.2);
    border-top-color: #fff;
    animation: snipSpin 0.8s linear infinite;
  }

  .snip-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .snip-badges {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .snip-src-badge,
  .snip-genre-badge,
  .snip-drop-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: rgba(255, 255, 255, 0.08);
    color: rgba(255, 255, 255, 0.85);
  }

  .snip-src-badge.sc {
    background: rgba(255, 107, 44, 0.2);
    color: #ff9c6e;
  }

  .snip-drop-badge {
    background: color-mix(in srgb, var(--accent, #ff6b2c) 22%, transparent);
    color: #fff;
  }

  .snip-title {
    margin: 0;
    font-size: 22px;
    font-weight: 800;
    line-height: 1.2;
    color: #fff;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .snip-artist {
    align-self: flex-start;
    border: none;
    background: transparent;
    padding: 0;
    color: rgba(255, 255, 255, 0.72);
    font-size: 15px;
    font-weight: 600;
    cursor: pointer;
    text-align: left;
  }

  .snip-artist:hover {
    color: #fff;
    text-decoration: underline;
  }

  .snip-progress-wrap {
    margin-top: 4px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .snip-progress-track {
    height: 5px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.14);
    overflow: hidden;
  }

  .snip-progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent, #ff6b2c);
    transition: width 0.2s linear;
  }

  .snip-progress-times {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
    color: rgba(255, 255, 255, 0.56);
    font-variant-numeric: tabular-nums;
  }

  .snip-cta-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
  }

  .snip-full-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 18px;
    border-radius: 999px;
    border: none;
    background: #fff;
    color: #09090d;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
    transition: transform 0.14s ease;
  }

  .snip-full-btn:hover {
    transform: scale(1.03);
  }

  .snip-replay-btn {
    width: 36px;
    height: 36px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.16);
    background: rgba(255, 255, 255, 0.08);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  /* Правая вертикальная панель действий */
  .snip-rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
  }

  .rail-btn {
    width: 52px;
    padding: 0;
    border: none;
    background: transparent;
    color: rgba(255, 255, 255, 0.82);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    font-size: 10.5px;
    font-weight: 600;
    cursor: pointer;
    transition: transform 0.14s ease, color 0.14s ease;
  }

  .rail-btn :global(svg) {
    width: 42px;
    height: 42px;
    padding: 11px;
    box-sizing: border-box;
    border-radius: 999px;
    background: rgba(18, 18, 24, 0.68);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.11);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.08);
    transition: border-color 0.14s ease, background 0.14s ease;
  }

  .rail-btn:hover {
    transform: translateY(-1px);
    color: #fff;
  }

  .rail-btn:hover :global(svg) {
    border-color: rgba(255, 255, 255, 0.28);
    background: rgba(28, 28, 36, 0.82);
  }

  .rail-btn.liked {
    color: #ff4d6d;
  }

  .rail-btn.liked :global(svg) {
    border-color: rgba(255, 77, 109, 0.48);
    background: rgba(255, 77, 109, 0.14);
  }

  .rail-pl-wrap {
    position: relative;
  }

  .rail-pl-menu {
    position: absolute;
    right: 66px;
    top: 0;
    width: 190px;
    max-height: 200px;
    overflow-y: auto;
    padding: 6px;
    border-radius: 12px;
    background: rgba(20, 20, 26, 0.96);
    border: 1px solid rgba(255, 255, 255, 0.14);
    box-shadow: 0 14px 32px rgba(0, 0, 0, 0.5);
    display: flex;
    flex-direction: column;
    gap: 3px;
    z-index: 20;
  }

  .rail-pl-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 10px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: #eee;
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }

  .rail-pl-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .rail-pl-empty {
    padding: 8px;
    font-size: 11.5px;
    color: var(--muted, #8e8e98);
    text-align: center;
  }

  .rail-nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 3px;
    margin-top: 4px;
    border-radius: 999px;
    background: rgba(18, 18, 24, 0.68);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.1);
  }

  .rail-nav-btn {
    width: 34px;
    height: 34px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: rgba(255, 255, 255, 0.85);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.14s ease;
  }

  .rail-nav-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.1);
  }

  .rail-nav-btn:disabled {
    opacity: 0.3;
    cursor: default;
  }

  :global(.spin) {
    animation: snipSpin 1.1s linear infinite;
  }

  @keyframes snipSpin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
