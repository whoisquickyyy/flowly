<script module lang="ts">
  import type { LandingBlock as ModuleLandingBlock, LandingSkeleton as ModuleLandingSkeleton } from '../types';
  const TRENDS_TTL_MS = 180_000;
  let cachedTrendsSkeleton: { ts: number; data: ModuleLandingSkeleton | null } | null = null;
  const blockCache = new Map<string, Promise<ModuleLandingBlock | null>>();
</script>

<script lang="ts">
  // Вкладка «Тренды» («Для вас и Тренды» Яндекса): серверные блоки лендинга.
  // Скелет задаёт порядок и вкладки, каждый блок грузится отдельно по source.uri.
  import { Flame, Play, ArrowUp, ArrowDown, Sparkles, ExternalLink, Heart, RefreshCw, MoreHorizontal } from 'lucide-svelte';
  import * as api from '../api';
  import type { LandingBlock, LandingBlockDef, LandingCard, LandingSkeleton, Playlist, Track } from '../types';
  import { behavior } from '../behavior.svelte';
  import { ensureAiTracks, isAiTrack } from '../aiTag.svelte';
  import AiBadge from './AiBadge.svelte';
  import ArtistLinks from './ArtistLinks.svelte';
  import SilkContextMenu from './SilkContextMenu.svelte';
  import { splitTrackTitle } from '../trackTitle';

  interface Props {
    currentTrackId?: string | null;
    isPlaying?: boolean;
    likedIds?: Set<string>;
    localPlaylists?: Playlist[];
    onPlayTrack: (track: Track, queue?: Track[], source?: string) => void;
    onPlayNext?: (track: Track) => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
    onOpenArtist: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onToggleLike?: (track: Track) => void;
    onStartStation?: (seed: string) => void;
  }

  let {
    currentTrackId = null,
    isPlaying = false,
    likedIds = new Set(),
    localPlaylists = [],
    onPlayTrack,
    onPlayNext,
    onAddToPlaylist,
    onOpenArtist,
    onOpenAlbum,
    onToggleLike,
    onStartStation,
  }: Props = $props();

  let menuOpen = $state(false);
  let menuAnchorEl = $state<HTMLElement | null>(null);
  let menuTrack = $state<Track | null>(null);

  function openTrackMenu(track: Track, anchor: HTMLElement | null) {
    menuTrack = track;
    menuAnchorEl = anchor;
    menuOpen = true;
  }

  // Подпись источника по типу блока (для «откуда играет» на главной)
  function blockLabel(kind: string): string {
    if (kind.startsWith('CHART')) return 'Из чарта';
    if (kind.includes('NEW_RELEASES')) return 'Из новинок';
    if (kind.includes('PLAYLIST')) return 'Из плейлиста';
    if (kind.includes('WAVES')) return 'Из волн';
    return 'Из трендов';
  }

  let skeleton = $state<LandingSkeleton | null>(cachedTrendsSkeleton?.data ?? null);
  let loading = $state(!(cachedTrendsSkeleton?.data));
  let error = $state('');
  let selectedTab = $state(cachedTrendsSkeleton?.data?.selected ?? 0);
  let loadingTarget = $state<string | null>(null);
  // Выбранная внутренняя вкладка блока («В стиле»): id блока → индекс
  let blockTab = $state<Record<string, number>>({});

  function getBlock(def: LandingBlockDef): Promise<LandingBlock | null> {
    const key = `${def.kind}|${def.uri}`;
    let p = blockCache.get(key);
    if (!p) {
      p = api
        .trendsBlock(def.kind, def.uri ?? '')
        .then((res) => {
          ensureTracksAi(res);
          return res;
        })
        .catch((err) => {
          blockCache.delete(key);
          throw err;
        });
      blockCache.set(key, p);
    }
    return p;
  }

  function loadTrends(force = false) {
    if (force) {
      blockCache.clear();
      cachedTrendsSkeleton = null;
    } else if (cachedTrendsSkeleton && Date.now() - cachedTrendsSkeleton.ts < TRENDS_TTL_MS) {
      skeleton = cachedTrendsSkeleton.data;
      selectedTab = cachedTrendsSkeleton.data?.selected ?? 0;
      loading = false;
      return;
    } else if (cachedTrendsSkeleton) {
      blockCache.clear();
      cachedTrendsSkeleton = null;
    }
    loading = true;
    error = '';
    api
      .trendsSkeleton()
      .then((sk) => {
        if (!sk || (sk.head.length === 0 && sk.tabs.length === 0)) {
          error = 'Тренды временно недоступны';
          loading = false;
          return;
        }
        cachedTrendsSkeleton = { ts: Date.now(), data: sk };
        skeleton = sk;
        selectedTab = sk.selected ?? 0;
        loading = false;
      })
      .catch(() => {
        error = 'Не удалось загрузить Тренды';
        loading = false;
      });
  }

  $effect(() => {
    loadTrends(false);
  });

  // Блоки активной вкладки скелета
  const currentDefs = $derived.by<LandingBlockDef[]>(() => {
    if (!skeleton) return [];
    if (skeleton.tabs.length > 0) {
      const tab = skeleton.tabs[Math.min(selectedTab, skeleton.tabs.length - 1)];
      return [...skeleton.head, ...tab.blocks];
    }
    return skeleton.head;
  });

  function trendIcon(t: number) {
    return t === 2 ? ArrowUp : t === 3 ? ArrowDown : t === 4 ? Sparkles : null;
  }

  // ── Действия карточек ────────────────────────────────────────
  async function playTargetTracks(tracks: import('../types').Track[], label: string) {
    if (tracks.length === 0) return;
    onPlayTrack(tracks[0], tracks, label);
  }

  async function playCardDirect(card: LandingCard, label: string) {
    if (loadingTarget === card.target) return;
    const [kind, arg] = card.target.split(/:(.+)/);
    loadingTarget = card.target;
    try {
      if (kind === 'album') {
        const tracks = await api.getYandexAlbumTracks(arg);
        await playTargetTracks(tracks, label);
      } else if (kind === 'playlist') {
        const [uid, k] = arg.split(':');
        const tracks = await api.trendsPlaylistTracks(uid, k);
        await playTargetTracks(tracks, label);
      }
    } finally {
      loadingTarget = null;
    }
  }

  async function openCard(card: LandingCard, label: string) {
    if (loadingTarget === card.target) return;
    const [kind, arg] = card.target.split(/:(.+)/);
    loadingTarget = card.target;
    try {
      switch (kind) {
        case 'album': {
          if (onOpenAlbum) {
            let artist = card.subtitle?.split('•')[0]?.split(',')[0]?.trim() || '';
            let albumTitle = card.title;
            if (!artist) {
              const tracks = await api.getYandexAlbumTracks(arg);
              artist = tracks[0]?.artist ?? '';
              if (!albumTitle) albumTitle = tracks[0]?.album ?? '';
            }
            if (artist && albumTitle) {
              onOpenAlbum(artist, albumTitle);
              break;
            }
          }
          const tracks = await api.getYandexAlbumTracks(arg);
          await playTargetTracks(tracks, label);
          break;
        }
        case 'playlist': {
          const [uid, k] = arg.split(':');
          const tracks = await api.trendsPlaylistTracks(uid, k);
          await playTargetTracks(tracks, label);
          break;
        }
        case 'artist': {
          if (card.title) onOpenArtist(card.title);
          break;
        }
        case 'station': {
          if (arg && onStartStation) onStartStation(arg);
          break;
        }
        case 'tag': {
          if (arg) {
            if (onStartStation) onStartStation(`genre:${arg}`);
            else void api.openExternalUrl(`https://music.yandex.ru/tag/${encodeURIComponent(arg)}`);
          }
          break;
        }
        case 'landing': {
          if (arg) void api.openExternalUrl(`https://music.yandex.ru/landing/${arg}`);
          break;
        }
        case 'url': {
          if (arg) void api.openExternalUrl(arg);
          break;
        }
        default:
          break;
      }
    } finally {
      loadingTarget = null;
    }
  }

  function openMore(target: string) {
    const [kind, arg] = target.split(/:(.+)/);
    if (kind === 'url' && arg) void api.openExternalUrl(arg);
  }

  // AI-метки для трековых блоков
  function ensureTracksAi(block: LandingBlock | null) {
    if (!block || !behavior.aiLabels) return;
    ensureAiTracks(block.tracks.map((t) => t.id));
  }

  function trackTrend(block: LandingBlock, idx: number): number {
    return block.chart[idx]?.[1] ?? 1;
  }

  function formatLikes(n: number | null): string {
    if (!n) return '';
    return n >= 1000 ? `${(n / 1000).toFixed(0)}K` : String(n);
  }

  // Колесо над лентой листает ТОЛЬКО её вбок: полностью перехватываем прокрутку,
  // страница под курсором не двигается вообще. Svelte 5 вешает wheel пассивно,
  // поэтому для preventDefault нужен action с { passive: false }
  function hscroll(node: HTMLElement) {
    const onWheel = (e: WheelEvent) => {
      if (node.scrollWidth <= node.clientWidth) return;
      e.preventDefault();
      node.scrollLeft += e.deltaY + e.deltaX;
    };
    node.addEventListener('wheel', onWheel, { passive: false });
    return {
      destroy() {
        node.removeEventListener('wheel', onWheel);
      },
    };
  }
</script>

<section class="trends-view tab-enter">
  {#if loading}
    <div class="trends-skeleton">
      {#each Array(4) as _, i (i)}
        <div class="skel-row"></div>
      {/each}
    </div>
  {:else if error}
    <div class="trends-error">
      <Flame size={28} />
      <h2>Тренды недоступны</h2>
      <p>{error}. Подключи Яндекс Музыку в настройках и попробуй снова.</p>
      <button type="button" class="t-pill active" onclick={() => loadTrends(true)}>
        <RefreshCw size={12} />
        <span>Повторить</span>
      </button>
    </div>
  {:else if skeleton}
    <header class="trends-header">
      <h1 class="trends-title">Тренды</h1>
      <div class="trends-top-bar">
        {#if skeleton.tabs.length > 1}
          <div class="trends-tabs">
            {#each skeleton.tabs as tab, i (tab.id)}
              <button
                type="button"
                class="t-pill"
                class:active={selectedTab === i}
                onclick={() => (selectedTab = i)}
              >
                {tab.title}
              </button>
            {/each}
          </div>
        {/if}
        <button
          type="button"
          class="t-pill t-refresh"
          onclick={() => loadTrends(true)}
          title="Обновить Тренды"
        >
          <RefreshCw size={12} class={loading ? 'spin' : ''} />
          <span>Обновить</span>
        </button>
      </div>
    </header>

    {#each currentDefs as def (def.id + def.kind)}
      <!-- Описание жанра — текст из самого скелета -->
      {#if def.kind === 'OVERVIEW' && def.text}
        <div class="overview-block">
          <h3>{def.title}</h3>
          <p>{def.text}</p>
        </div>
      {:else if def.kind === 'TABS'}
        <!-- Полоса вкладок уже отрисована выше -->
      {:else if def.uri}
        {#await getBlock(def) then block}
          {#if block && (block.cards.length > 0 || block.tracks.length > 0 || block.tabs.length > 0)}
            {@const inner = blockTab[def.id] ?? 0}
            <div class="landing-block">
              <div class="block-head">
                <h3>{def.title || skeleton.title}</h3>
                {#if def.more && def.more_target}
                  <button type="button" class="more-link" onclick={() => openMore(def.more_target ?? '')}>
                    Смотреть все
                    <ExternalLink size={11} />
                  </button>
                {/if}
              </div>

              {@render blockContent(block, inner, def)}

              {#if block.tabs.length > 1}
                <div class="block-tabs">
                  {#each block.tabs as bt, i (bt.title + i)}
                    <button
                      type="button"
                      class="t-pill"
                      class:active={inner === i}
                      onclick={() => (blockTab[def.id] = i)}
                    >
                      {bt.title}
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        {/await}
      {/if}
    {/each}
  {:else}
    <div class="trends-state">
      <p>Не удалось отобразить Тренды</p>
      <button type="button" class="retry-btn" onclick={() => loadTrends(true)}>
        <RefreshCw size={14} />
        Повторить
      </button>
    </div>
  {/if}
</section>

{#snippet blockContent(block: LandingBlock, inner: number, def: LandingBlockDef)}
  <!-- Трековый блок: чарт или открытый плейлист -->
  {#if block.tracks.length > 0}
    {@const extraClass = def.kind === 'CHART_TRACKS' ? 'chart' : ''}
    {#if block.cover && def.kind !== 'CHART_TRACKS'}
      <div class="playlist-head">
        {#if block.cover}
          <img src={block.cover} alt="" />
        {/if}
        <div>
          <div class="playlist-name">{def.title}</div>
          <button type="button" class="playlist-play" onclick={() => playTargetTracks(block.tracks, blockLabel(def.kind))}>
            <Play size={14} fill="currentColor" />
            <span>Слушать</span>
          </button>
        </div>
      </div>
    {/if}
    <div class="track-list {extraClass}">
      {#each block.tracks as tr, i (tr.id + i)}
        {@const trendT = trackTrend(block, i)}
        {@const TrendIcon = trendIcon(trendT)}
        {@const isActive = currentTrackId === tr.id}
        {@const isLiked = likedIds.has(tr.id)}
        {@const parsed = splitTrackTitle(tr)}
        <div
          class="tl-row"
          class:active={isActive}
          role="button"
          tabindex="0"
          onclick={() => onPlayTrack(tr, block.tracks, blockLabel(def.kind))}
          oncontextmenu={(e) => {
            e.preventDefault();
            openTrackMenu(tr, e.currentTarget as HTMLElement);
          }}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onPlayTrack(tr, block.tracks, blockLabel(def.kind));
            }
          }}
        >
          {#if def.kind === 'CHART_TRACKS'}
            <span class="tl-pos">{block.chart[i]?.[0] ?? i + 1}</span>
            {#if TrendIcon}
              <span class="tl-trend t{trendT}"><TrendIcon size={11} /></span>
            {:else}
              <span class="tl-trend"></span>
            {/if}
          {/if}
          <div class="tl-cover-wrap">
            <img class="tl-cover" src={tr.artwork} alt="" loading="lazy" decoding="async" />
            <span class="tl-cover-play">
              {#if isActive}
                <span class="eq-bars" class:paused={!isPlaying}><span></span><span></span><span></span></span>
              {:else}
                <Play size={12} fill="currentColor" />
              {/if}
            </span>
          </div>
          <span class="tl-meta">
            <span class="tl-title">
              <span class="tl-title-txt">{parsed.title}</span>
              {#if parsed.version}
                <span class="tl-ver">({parsed.version})</span>
              {/if}
              {#if tr.explicit}
                <span class="tl-exp" title="Explicit">E</span>
              {/if}
              <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
            </span>
            <span class="tl-artist">
              <ArtistLinks artist={tr.artist} {onOpenArtist} />
            </span>
          </span>
          {#if onToggleLike}
            <button
              type="button"
              class="tl-like"
              class:liked={isLiked}
              onclick={(e) => {
                e.stopPropagation();
                onToggleLike(tr);
              }}
              aria-label="Нравится"
            >
              <Heart size={13} fill={isLiked ? 'currentColor' : 'none'} />
            </button>
          {/if}
          <span class="tl-dur">
            {Math.floor(tr.duration / 60)}:{String(tr.duration % 60).padStart(2, '0')}
          </span>
          <button
            type="button"
            class="tl-more"
            aria-label="Действия"
            onclick={(e) => {
              e.stopPropagation();
              openTrackMenu(tr, e.currentTarget as HTMLElement);
            }}
          >
            <MoreHorizontal size={14} />
          </button>
        </div>
      {/each}
    </div>
  {:else if block.cards.length > 0 || block.tabs.length > 0}
    {@const cards = block.tabs.length > 0 ? (block.tabs[inner]?.cards ?? []) : block.cards}
    <div class="card-row" use:hscroll>
      {#each cards as card (card.title + card.target)}
        {@const isVibe = card.target.startsWith('station:')}
        {@const canQuickPlay = card.target.startsWith('album:') || card.target.startsWith('playlist:')}
        <div
          role="button"
          tabindex="0"
          class="l-card"
          class:round={card.round}
          class:vibe={isVibe}
          class:loading={loadingTarget === card.target}
          style={card.bg ? `--card-bg: ${card.bg}` : ''}
          onclick={() => openCard(card, blockLabel(def.kind))}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              openCard(card, blockLabel(def.kind));
            }
          }}
        >
          {#if card.pos > 0}
            <span class="card-pos">{card.pos}</span>
          {/if}
          {#if card.covers[0]}
            <img
              src={card.covers[0]}
              alt={card.title}
              loading="lazy"
              onerror={(e) => {
                (e.currentTarget as HTMLImageElement).style.display = 'none';
              }}
            />
          {:else if !isVibe}
            <span class="card-placeholder">{card.title.slice(0, 1)}</span>
          {/if}
          {#if canQuickPlay}
            <button
              type="button"
              class="card-play-fab"
              title="Слушать"
              aria-label={`Слушать ${card.title}`}
              onclick={(e) => {
                e.stopPropagation();
                void playCardDirect(card, blockLabel(def.kind));
              }}
            >
              <Play size={14} fill="currentColor" />
            </button>
          {/if}
          <span class="card-title">
            {#if card.extra}<em class="card-extra">{card.extra}</em>{/if}
            {card.title}
            <span class="card-explicit" class:on={card.explicit}>E</span>
          </span>
          {#if card.subtitle}<span class="card-sub">{card.subtitle}</span>{/if}
          {#if card.sub2}<span class="card-sub2">{card.sub2}</span>{/if}
          {#if card.likes}<span class="card-likes">♥ {formatLikes(card.likes)}</span>{/if}
        </div>
      {/each}
    </div>
  {/if}
{/snippet}

{#if menuTrack}
  <SilkContextMenu
    open={menuOpen}
    track={menuTrack}
    anchorEl={menuAnchorEl}
    {localPlaylists}
    onClose={() => (menuOpen = false)}
    {onPlayNext}
    {onAddToPlaylist}
  />
{/if}

<style>
  .trends-view {
    padding: 8px clamp(20px, 3vw, 40px) 104px;
    max-width: 1220px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }

  .trends-header {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .trends-title {
    margin: 0;
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: clamp(22px, 2.2vw, 28px);
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
  }

  .trends-skeleton {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .skel-row {
    height: 150px;
    border-radius: 16px;
    background: rgba(255, 255, 255, 0.04);
    animation: pulse 1.4s ease-in-out infinite;
  }

  @keyframes pulse {
    0%, 100% { opacity: 0.5; }
    50% { opacity: 1; }
  }

  .trends-error {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 48px 0;
    color: var(--text-secondary);
    text-align: center;
  }

  .trends-error h2 {
    color: var(--text-primary);
    font-size: 18px;
    margin: 0;
  }

  .trends-error p {
    margin: 0;
    font-size: 13px;
    max-width: 380px;
  }

  .trends-tabs {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  /* Пилюли-вкладки (заливка, как по всему приложению) */
  .t-pill {
    padding: 5px 12px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .t-pill:hover:not(.active) {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
  }

  .t-pill.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent, #ffffff);
  }

  .overview-block {
    padding: 14px 18px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
  }

  .overview-block h3 {
    margin: 0 0 6px;
    font-size: 15px;
  }

  .overview-block p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .landing-block {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .block-head h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
  }

  .more-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
  }

  .more-link:hover {
    color: var(--accent-text, var(--accent));
  }

  .block-tabs {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  /* Горизонтальная лента карточек — без скроллбара, крутится колесом мыши */
  .card-row {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    overflow-x: auto;
    padding-bottom: 4px;
    scrollbar-width: none;
  }

  .card-row::-webkit-scrollbar {
    display: none;
  }

  .l-card {
    flex: 0 0 148px;
    width: 148px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    position: relative;
  }

  .l-card img {
    width: 148px;
    height: 148px;
    border-radius: 12px;
    object-fit: cover;
    background: rgba(255, 255, 255, 0.05);
    margin-bottom: 6px;
  }

  .l-card.round img {
    border-radius: 50%;
  }

  .l-card.vibe {
    flex: 0 0 168px;
    width: 168px;
    height: 124px;
    min-height: 124px;
    border-radius: 14px;
    padding: 12px 14px;
    justify-content: flex-end;
    overflow: hidden;
    isolation: isolate;
    background:
      radial-gradient(circle at 86% 18%, color-mix(in srgb, var(--card-bg, var(--accent)) 42%, transparent), transparent 64%),
      linear-gradient(145deg, color-mix(in srgb, var(--card-bg, var(--accent)) 24%, #17131a) 0%, color-mix(in srgb, var(--card-bg, var(--accent)) 10%, #110f14) 100%);
    border: 1px solid rgba(255, 240, 236, 0.08);
    box-shadow: inset 0 -46px 36px -18px rgba(10, 8, 12, 0.72);
    transition: transform 0.16s ease, border-color 0.16s ease, box-shadow 0.16s ease;
  }

  .l-card.vibe::before {
    content: '';
    position: absolute;
    top: -22px;
    right: -22px;
    width: 84px;
    height: 84px;
    border-radius: 50%;
    border: 1px solid color-mix(in srgb, var(--card-bg, var(--accent)) 36%, rgba(255, 240, 236, 0.16));
    background: radial-gradient(circle, color-mix(in srgb, var(--card-bg, var(--accent)) 22%, transparent), transparent 70%);
    pointer-events: none;
    z-index: 0;
  }

  .l-card.vibe:hover {
    transform: translateY(-2px);
    border-color: color-mix(in srgb, var(--card-bg, var(--accent)) 40%, rgba(255, 240, 236, 0.18));
    box-shadow: inset 0 -46px 36px -18px rgba(10, 8, 12, 0.78), 0 10px 24px rgba(0, 0, 0, 0.32);
  }

  .card-play-fab {
    position: absolute;
    top: 106px;
    right: 8px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: none;
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    transform: translateY(4px);
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
    transition: opacity 0.16s ease, transform 0.16s ease, filter 0.14s ease;
    z-index: 3;
  }

  .l-card:hover .card-play-fab,
  :global(html[data-input-modality='keyboard']) .card-play-fab:focus-visible {
    opacity: 1;
    transform: translateY(0);
  }

  .card-play-fab:hover {
    filter: brightness(1.1);
    transform: scale(1.06);
  }

  .l-card.vibe img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: 14px;
    object-fit: cover;
    margin-bottom: 0;
    z-index: -1;
    opacity: 0.42;
    mask-image: radial-gradient(circle at 82% 24%, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.35) 54%, transparent 84%);
    -webkit-mask-image: radial-gradient(circle at 82% 24%, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.35) 54%, transparent 84%);
  }

  .l-card.vibe .card-title {
    position: relative;
    z-index: 1;
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.28;
    color: #fff;
    white-space: normal;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    text-shadow: 0 1px 6px rgba(0, 0, 0, 0.45);
  }

  .l-card.vibe .card-extra {
    position: relative;
    z-index: 1;
    font-family: 'Expressway', sans-serif;
    font-size: 9.5px;
    color: color-mix(in srgb, var(--card-bg, var(--accent)) 36%, #fff);
    opacity: 0.88;
    margin-bottom: 2px;
    text-shadow: 0 1px 4px rgba(0, 0, 0, 0.4);
  }

  .card-placeholder {
    width: 148px;
    height: 148px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: 32px;
    font-weight: 700;
    color: rgba(255, 255, 255, 0.88);
    background:
      radial-gradient(circle at 28% 24%, color-mix(in srgb, var(--card-bg, var(--accent)) 56%, #2a222c), color-mix(in srgb, var(--card-bg, var(--accent)) 20%, #131017) 78%);
    border: 1px solid rgba(255, 240, 236, 0.08);
    margin-bottom: 6px;
  }

  .card-pos {
    position: absolute;
    top: 8px;
    left: 8px;
    min-width: 22px;
    height: 22px;
    border-radius: 7px;
    background: rgba(0, 0, 0, 0.7);
    color: #fff;
    font-size: 12px;
    font-weight: 800;
    display: grid;
    place-items: center;
    padding: 0 5px;
  }

  .card-title {
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.3;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card-extra {
    display: block;
    font-style: normal;
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
  }

  .card-explicit {
    display: none;
    margin-left: 4px;
    padding: 0 4px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.14);
    font-size: 9px;
    font-weight: 700;
    vertical-align: middle;
  }

  .card-explicit.on {
    display: inline-block;
  }

  .card-sub,
  .card-sub2,
  .card-likes {
    font-size: 11px;
    color: var(--text-secondary);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card-likes {
    color: var(--accent-text, var(--accent));
    font-weight: 600;
  }

  /* Трековые блоки */
  .playlist-head {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 12px 14px;
    border-radius: 16px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
  }

  .playlist-head img {
    width: 72px;
    height: 72px;
    border-radius: 10px;
    object-fit: cover;
  }

  .playlist-name {
    font-size: 15px;
    font-weight: 700;
    margin-bottom: 8px;
  }

  .playlist-play {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 999px;
    border: none;
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }

  .track-list {
    display: flex;
    flex-direction: column;
  }

  .tl-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .tl-row:hover {
    background: rgba(255, 255, 255, 0.05);
  }

  .tl-pos {
    width: 22px;
    text-align: right;
    font-size: 13px;
    font-weight: 800;
    color: var(--text-secondary);
    flex: 0 0 auto;
  }

  .tl-trend {
    width: 14px;
    display: inline-flex;
    justify-content: center;
    flex: 0 0 auto;
  }

  .tl-trend.t2 { color: rgb(52, 211, 153); }
  .tl-trend.t3 { color: rgb(248, 113, 113); }
  .tl-trend.t4 { color: var(--accent-text, var(--accent)); }

  .tl-cover {
    width: 40px;
    height: 40px;
    border-radius: 8px;
    object-fit: cover;
    flex: 0 0 auto;
  }

  .tl-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .tl-title {
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tl-artist {
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tl-dur {
    font-size: 11.5px;
    color: var(--text-secondary);
    flex: 0 0 auto;
  }

  .tl-play {
    opacity: 0;
    color: var(--text-secondary);
    flex: 0 0 auto;
    transition: opacity 0.14s ease;
  }

  .tl-row:hover .tl-play {
    opacity: 1;
  }

  .trends-top-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .t-refresh {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }

  .tl-row.active {
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.04));
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .tl-row.active .tl-title {
    color: var(--accent-text, var(--accent));
  }

  .tl-like {
    border: none;
    background: transparent;
    color: var(--text-muted);
    padding: 4px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    transition: opacity 0.14s, color 0.14s, background 0.14s;
  }

  .tl-row:hover .tl-like,
  .tl-like.liked {
    opacity: 1;
  }

  .tl-like.liked {
    color: var(--accent-text, var(--accent));
  }

  .tl-like:hover {
    background: rgba(255, 255, 255, 0.1);
  }

  .l-card.loading {
    opacity: 0.65;
    animation: pulse 0.9s ease-in-out infinite;
  }

  .tl-artist-btn {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font: inherit;
    cursor: pointer;
    width: fit-content;
  }

  .tl-artist-btn:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
  }

  .block-head h3,
  .playlist-name {
    font-family: 'Unbounded', 'Expressway', sans-serif;
    letter-spacing: -0.01em;
  }

  .l-card {
    content-visibility: auto;
    contain-intrinsic-size: 148px 196px;
  }

  .l-card.vibe {
    contain-intrinsic-size: 168px 124px;
  }

  .tl-row {
    content-visibility: auto;
    contain-intrinsic-size: 56px;
  }

  .tl-cover-wrap {
    position: relative;
    width: 38px;
    height: 38px;
    border-radius: 8px;
    overflow: hidden;
    flex-shrink: 0;
    background: rgba(255, 255, 255, 0.05);
  }

  .tl-cover-wrap .tl-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    border-radius: 0;
  }

  .tl-cover-play {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgba(12, 10, 11, 0.56);
    color: #fff;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .tl-row:hover .tl-cover-play,
  .tl-row.active .tl-cover-play {
    opacity: 1;
  }

  .tl-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .tl-title-txt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tl-ver {
    font-size: 12px;
    color: var(--text-muted);
    font-weight: 400;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .tl-exp {
    display: inline-grid;
    place-items: center;
    width: 14px;
    height: 14px;
    border-radius: 3px;
    background: rgba(255, 240, 236, 0.14);
    color: var(--text-secondary);
    font-size: 9px;
    font-weight: 700;
    flex-shrink: 0;
  }

  .tl-more {
    border: none;
    background: transparent;
    color: var(--text-muted);
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0.7;
    flex-shrink: 0;
  }

  .tl-row:hover .tl-more {
    opacity: 1;
  }

  .tl-more:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .eq-bars {
    display: inline-flex;
    align-items: flex-end;
    gap: 2px;
    height: 12px;
  }

  .eq-bars span {
    width: 2.5px;
    background: var(--accent);
    border-radius: 2px;
    animation: eqBar 780ms ease-in-out infinite alternate;
  }

  .eq-bars span:nth-child(2) {
    animation-delay: 180ms;
  }

  .eq-bars span:nth-child(3) {
    animation-delay: 360ms;
  }

  .eq-bars.paused span {
    animation-play-state: paused;
    height: 4px;
  }

  @keyframes eqBar {
    from {
      height: 3px;
    }
    to {
      height: 12px;
    }
  }
</style>
