<script lang="ts">
  import {
    Search,
    Play,
    Sparkles,
    Heart,
    Clock,
    X,
    MoreHorizontal,
    ListMusic,
    Disc3,
    User,
  } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import AiBadge from './AiBadge.svelte';
  import ArtistLinks from './ArtistLinks.svelte';
  import SilkContextMenu from './SilkContextMenu.svelte';
  import { behavior } from '../behavior.svelte';
  import { scheduleHoverPreload, cancelHoverPreload } from '../hoverPreload';
  import { ensureAiTracks, isAiTrack } from '../aiTag.svelte';
  import { fuzzySearchTracks } from '../fuzzySearch';
  import {
    fetchGroupedSearch,
    getCachedGroupedSearch,
    buildUnifiedSearchResults,
  } from '../searchCore';
  import type { AuthStatus, GroupedSearchResult, Playlist, SourceKind, Track } from '../types';
  import { splitTrackTitle } from '../trackTitle';

  export type SearchCategoryFilter = 'all' | 'tracks' | 'albums' | 'artists' | 'playlists';

  interface Props {
    initialQuery?: string;
    initialTypeFilter?: SearchCategoryFilter;
    initialSourceFilter?: SourceKind | null;
    active?: boolean;
    currentTrackId?: string | null;
    isPlaying?: boolean;
    enabledSources?: SourceKind[];
    authStatuses?: AuthStatus[];
    likedIds?: Set<string>;
    localLibrary?: Track[];
    playlists?: Playlist[];
    localPlaylists?: Playlist[];
    onStateChange?: (state: {
      query: string;
      typeFilter: SearchCategoryFilter;
      sourceFilter: SourceKind | null;
    }) => void;
    onPlayTrack: (track: Track, queue?: Track[], source?: string) => void;
    onPlayNext?: (track: Track) => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
    onToggleLike?: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onOpenPlaylist?: (playlistId: string) => void;
    onOpenTrack?: (track: Track) => void;
    onOpenAuth?: () => void;
  }

  let {
    initialQuery = '',
    initialTypeFilter = 'all',
    initialSourceFilter = null,
    active = false,
    currentTrackId = null,
    isPlaying = false,
    enabledSources = ['yandex', 'soundcloud'],
    authStatuses = [],
    likedIds = new Set(),
    localLibrary = [],
    playlists = [],
    localPlaylists = [],
    onStateChange,
    onPlayTrack,
    onPlayNext,
    onAddToPlaylist,
    onToggleLike,
    onOpenArtist,
    onOpenAlbum,
    onOpenPlaylist,
    onOpenTrack,
    onOpenAuth,
  }: Props = $props();

  let query = $state(initialQuery);
  let sourceFilter = $state<SourceKind | null>(initialSourceFilter);
  let typeFilter = $state<SearchCategoryFilter>(initialTypeFilter);
  let groups = $state<GroupedSearchResult[]>([]);
  let loading = $state(false);
  let searchInputEl: HTMLInputElement | undefined = $state();
  let searchSeq = 0;

  // Context menu state
  let menuOpen = $state(false);
  let menuAnchorEl = $state<HTMLElement | null>(null);
  let menuTrack = $state<Track | null>(null);

  function openTrackMenu(track: Track, anchor: HTMLElement | null) {
    menuTrack = track;
    menuAnchorEl = anchor;
    menuOpen = true;
  }

  // Sync external initialQuery changes (e.g. from Spotlight)
  let lastSyncedInitial = initialQuery;
  $effect(() => {
    if (initialQuery !== lastSyncedInitial) {
      lastSyncedInitial = initialQuery;
      query = initialQuery;
    }
  });

  $effect(() => {
    onStateChange?.({ query, typeFilter, sourceFilter });
  });

  $effect(() => {
    if (active) {
      setTimeout(() => {
        if (document.activeElement?.closest('.cp-modal, .top-search')) return;
        searchInputEl?.focus();
      }, 25);
    }
  });

  const RECENT_KEY = 'flowly_recent_searches';
  let recentQueries = $state<string[]>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(RECENT_KEY) : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed)) return parsed.filter((x): x is string => typeof x === 'string').slice(0, 10);
        }
      } catch {
        // ignore
      }
      return [];
    })()
  );

  function saveRecentQuery(rawQ: string) {
    const clean = rawQ.trim();
    if (clean.length < 2) return;
    const next = [clean, ...recentQueries.filter((x) => x.toLowerCase() !== clean.toLowerCase())].slice(0, 10);
    recentQueries = next;
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {
      // ignore
    }
  }

  function removeRecentQuery(target: string) {
    recentQueries = recentQueries.filter((x) => x !== target);
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(recentQueries));
    } catch {
      // ignore
    }
  }

  function clearRecentQueries() {
    recentQueries = [];
    try {
      localStorage.removeItem(RECENT_KEY);
    } catch {
      // ignore
    }
  }

  const MOOD_CARDS = [
    { title: 'Phonk', sub: 'Драйв и басы', q: 'phonk', grad: 'linear-gradient(135deg, #4c1d95, #be185d)' },
    { title: 'Lo-Fi & Chill', sub: 'Спокойный фон', q: 'lofi chill beats', grad: 'linear-gradient(135deg, #0f766e, #1d4ed8)' },
    { title: 'Русский рэп', sub: 'Новинки и хиты', q: 'русский рэп', grad: 'linear-gradient(135deg, #991b1b, #d97706)' },
    { title: 'Электроника', sub: 'Synth, House, Techno', q: 'electronic house', grad: 'linear-gradient(135deg, #0369a1, #6d28d9)' },
    { title: 'Инди и рок', sub: 'Гитары и атмосфера', q: 'indie rock', grad: 'linear-gradient(135deg, #3f6212, #0d9488)' },
    { title: 'Ночной драйв', sub: 'Для поздних поездок', q: 'night drive synthwave', grad: 'linear-gradient(135deg, #312e81, #701a75)' },
    { title: 'Для фокуса', sub: 'Кодинг и работа', q: 'ambient instrumental', grad: 'linear-gradient(135deg, #1e293b, #0f766e)' },
    { title: 'Саундтреки', sub: 'Кино и игры', q: 'soundtrack ost', grad: 'linear-gradient(135deg, #7c2d12, #9f1239)' },
  ];

  const libraryArtists = $derived.by(() => {
    const map = new Map<string, { name: string; artwork: string }>();
    for (const t of localLibrary) {
      const name = t.artist.split(/[,&]/)[0]?.trim() || t.artist;
      if (name && t.artwork && !map.has(name)) {
        map.set(name, { name, artwork: t.artwork });
        if (map.size >= 10) break;
      }
    }
    return Array.from(map.values());
  });

  const quickTracks = $derived(localLibrary.slice(0, 8));

  const localFuzzyMatches = $derived.by(() => {
    if (!query.trim() || localLibrary.length === 0) return [];
    return fuzzySearchTracks(query, localLibrary, 8).filter((t) =>
      enabledSources.includes(t.source) && (!sourceFilter || t.source === sourceFilter)
    );
  });

  const unified = $derived.by(() =>
    buildUnifiedSearchResults(
      groups,
      query,
      localFuzzyMatches,
      playlists,
      localPlaylists,
      enabledSources,
      sourceFilter,
    ),
  );

  const mergedTracks = $derived(unified.tracks);
  const foundArtists = $derived(unified.artists);
  const foundAlbums = $derived(unified.albums);
  const foundPlaylists = $derived(unified.playlists);
  const topResult = $derived(unified.best);

  const liveSuggestions = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const out: { label: string; kind: 'query' | 'artist'; value: string }[] = [];
    const seen = new Set<string>();
    for (const rq of recentQueries) {
      if (rq.toLowerCase().includes(q) && rq.toLowerCase() !== q && !seen.has(rq.toLowerCase())) {
        seen.add(rq.toLowerCase());
        out.push({ label: rq, kind: 'query', value: rq });
        if (out.length >= 3) break;
      }
    }
    for (const art of foundArtists) {
      if (!seen.has(art.name.toLowerCase())) {
        seen.add(art.name.toLowerCase());
        out.push({ label: art.name, kind: 'artist', value: art.name });
        if (out.length >= 6) break;
      }
    }
    return out;
  });

  $effect(() => {
    if (!behavior.aiLabels) return;
    if (mergedTracks.length > 0) {
      ensureAiTracks(mergedTracks.slice(0, 40).map((t) => t.id));
    }
  });

  async function runSearch(force = false) {
    const cleanQ = query.trim();
    if (!cleanQ) {
      searchSeq++;
      groups = [];
      loading = false;
      return;
    }

    if (!force) {
      const cached = getCachedGroupedSearch(cleanQ, sourceFilter, enabledSources);
      if (cached) {
        searchSeq++;
        groups = cached;
        loading = false;
        return;
      }
    }

    const seq = ++searchSeq;
    loading = true;
    try {
      const filtered = await fetchGroupedSearch(cleanQ, sourceFilter, enabledSources, force);
      if (seq !== searchSeq) return;
      groups = filtered;
      if (filtered.some((g) => g.tracks.length > 0 || (g.artists?.length ?? 0) > 0 || (g.albums?.length ?? 0) > 0)) {
        saveRecentQuery(cleanQ);
      }
    } finally {
      if (seq === searchSeq) loading = false;
    }
  }

  let searchDebounce: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    const q = query;
    const sf = sourceFilter;
    if (searchDebounce) clearTimeout(searchDebounce);
    const cleanQ = q.trim();
    if (!cleanQ) {
      searchSeq++;
      groups = [];
      loading = false;
      return;
    }
    const cached = getCachedGroupedSearch(cleanQ, sf, enabledSources);
    if (cached) {
      searchSeq++;
      groups = cached;
      loading = false;
      return;
    }
    loading = true;
    searchDebounce = setTimeout(() => {
      runSearch();
    }, 260);
    return () => {
      if (searchDebounce) clearTimeout(searchDebounce);
    };
  });

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

<section class="search-view tab-enter">
  <div class="search-head">
    <form
      class="search-bar"
      onsubmit={(e) => {
        e.preventDefault();
        if (query.trim()) saveRecentQuery(query);
        runSearch(true);
      }}
    >
      <Search size={17} class="search-bar-ic" />
      <input
        bind:this={searchInputEl}
        type="text"
        bind:value={query}
        placeholder="Треки, артисты, альбомы, плейлисты..."
      />
      {#if query}
        <button
          type="button"
          class="search-clear"
          onclick={() => {
            query = '';
            groups = [];
            searchInputEl?.focus();
          }}
          aria-label="Очистить поиск"
        >
          <X size={14} />
        </button>
      {/if}
      <button type="submit" class="search-btn">Найти</button>
    </form>

    {#if liveSuggestions.length > 0}
      <div class="live-suggest-row">
        {#each liveSuggestions as sug (`${sug.kind}-${sug.value}`)}
          <button
            type="button"
            class="live-suggest-pill"
            onclick={() => {
              if (sug.kind === 'artist' && onOpenArtist) {
                onOpenArtist(sug.value);
              } else {
                query = sug.value;
                saveRecentQuery(sug.value);
                runSearch(true);
              }
            }}
          >
            {#if sug.kind === 'query'}
              <Clock size={11} />
            {:else}
              <Sparkles size={11} />
            {/if}
            <span>{sug.label}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if enabledSources.length > 1 || query.trim()}
      <div class="search-toolbar">
        {#if query.trim()}
          <div class="filters" role="tablist" aria-label="Категория">
            <button type="button" class:active={typeFilter === 'all'} onclick={() => (typeFilter = 'all')}>Всё</button>
            <button type="button" class:active={typeFilter === 'tracks'} onclick={() => (typeFilter = 'tracks')}>Треки</button>
            <button type="button" class:active={typeFilter === 'artists'} onclick={() => (typeFilter = 'artists')}>Артисты</button>
            <button type="button" class:active={typeFilter === 'albums'} onclick={() => (typeFilter = 'albums')}>Альбомы</button>
            <button type="button" class:active={typeFilter === 'playlists'} onclick={() => (typeFilter = 'playlists')}>Плейлисты</button>
          </div>
        {/if}

        {#if enabledSources.length > 1}
          <div class="filters" role="tablist" aria-label="Источник">
            <button type="button" class:active={sourceFilter === null} onclick={() => (sourceFilter = null)}>Все</button>
            {#if enabledSources.includes('yandex')}
              <button type="button" class:active={sourceFilter === 'yandex'} onclick={() => (sourceFilter = 'yandex')}>Яндекс Музыка</button>
            {/if}
            {#if enabledSources.includes('soundcloud')}
              <button type="button" class:active={sourceFilter === 'soundcloud'} onclick={() => (sourceFilter = 'soundcloud')}>SoundCloud</button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>

  {#if !query.trim() && !loading}
    <div class="search-discover">
      {#if recentQueries.length > 0}
        <div class="disc-section">
          <div class="disc-head">
            <h3>Недавние запросы</h3>
            <button type="button" class="disc-clear-btn" onclick={clearRecentQueries}>Очистить</button>
          </div>
          <div class="recent-chips">
            {#each recentQueries as rq (rq)}
              <div class="recent-chip">
                <button
                  type="button"
                  class="recent-chip-main"
                  onclick={() => {
                    query = rq;
                    runSearch(true);
                  }}
                >
                  <Clock size={12} />
                  <span>{rq}</span>
                </button>
                <button
                  type="button"
                  class="recent-chip-del"
                  onclick={() => removeRecentQuery(rq)}
                  aria-label={`Удалить ${rq}`}
                >
                  <X size={11} />
                </button>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div class="disc-section">
        <div class="disc-head">
          <h3>Обзор по жанрам и настроениям</h3>
        </div>
        <div class="mood-grid">
          {#each MOOD_CARDS as card (card.q)}
            <button
              type="button"
              class="mood-card"
              style="background: {card.grad}"
              onclick={() => {
                query = card.q;
                saveRecentQuery(card.q);
                runSearch(true);
              }}
            >
              <span class="mood-title">{card.title}</span>
              <span class="mood-sub">{card.sub}</span>
            </button>
          {/each}
        </div>
      </div>

      {#if libraryArtists.length > 0}
        <div class="disc-section">
          <div class="disc-head">
            <h3>Артисты из вашей медиатеки</h3>
          </div>
          <div class="artists-grid">
            {#each libraryArtists as art (art.name)}
              <button type="button" class="artist-card" onclick={() => onOpenArtist?.(art.name)}>
                <div class="artist-photo-wrap">
                  <img src={art.artwork} alt={art.name} loading="lazy" decoding="async" />
                </div>
                <span class="artist-name">{art.name}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if quickTracks.length > 0}
        <div class="disc-section">
          <div class="disc-head">
            <h3>Быстрый старт</h3>
          </div>
          <div class="track-list">
            {#each quickTracks as track, i (track.id)}
              {@const parsed = splitTrackTitle(track)}
              {@const isCurr = currentTrackId === track.id}
              {@const isLiked = likedIds.has(track.id)}
              <div
                class="s-row"
                class:playing={isCurr}
                role="button"
                tabindex="0"
                onclick={() => onPlayTrack(track, quickTracks, 'Из поиска')}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  openTrackMenu(track, e.currentTarget as HTMLElement);
                }}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onPlayTrack(track, quickTracks, 'Из поиска');
                  }
                }}
              >
                <span class="s-num">{i + 1}</span>
                <div class="s-cover">
                  <img src={track.artwork} alt="" loading="lazy" decoding="async" />
                  <span class="s-play">
                    {#if isCurr}
                      <span class="eq-bars" class:paused={!isPlaying}><span></span><span></span><span></span></span>
                    {:else}
                      <Play size={13} fill="currentColor" />
                    {/if}
                  </span>
                </div>
                <div class="s-meta">
                  <div class="s-title-row">
                    <span class="s-title">{parsed.title}</span>
                    {#if parsed.version}
                      <span class="s-ver">({parsed.version})</span>
                    {/if}
                    {#if track.explicit}
                      <span class="s-exp" title="Explicit">E</span>
                    {/if}
                  </div>
                  <div class="s-sub">
                    <ArtistLinks artist={track.artist} onOpenArtist={onOpenArtist} />
                    {#if track.album}
                      <span class="s-dot">·</span>
                      <button
                        type="button"
                        class="s-link"
                        onclick={(e) => {
                          e.stopPropagation();
                          onOpenAlbum?.(track.artist, track.album!);
                        }}
                      >
                        {track.album}
                      </button>
                    {/if}
                  </div>
                </div>
                <SourceBadge source={track.source} showLabel={false} />
                {#if onToggleLike}
                  <button
                    type="button"
                    class="s-act"
                    class:liked={isLiked}
                    aria-label="Нравится"
                    onclick={(e) => {
                      e.stopPropagation();
                      onToggleLike(track);
                    }}
                  >
                    <Heart size={14} fill={isLiked ? 'currentColor' : 'none'} />
                  </button>
                {/if}
                <span class="s-dur">{formatDuration(track.duration)}</span>
                <button
                  type="button"
                  class="s-act"
                  aria-label="Действия"
                  onclick={(e) => {
                    e.stopPropagation();
                    openTrackMenu(track, e.currentTarget as HTMLElement);
                  }}
                >
                  <MoreHorizontal size={15} />
                </button>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  {:else if loading}
    <div class="search-skel">
      <div class="skel-hero"></div>
      <div class="skel-rows">
        {#each Array(6) as _, i (i)}
          <div class="skel-row"></div>
        {/each}
      </div>
    </div>
  {:else}
    {#each groups as group (group.source)}
      {@const isConnected = authStatuses.find((a) => a.source === group.source)?.connected ?? false}
      {#if (!isConnected && authStatuses.length > 0) || group.error === 'Вы не авторизованы'}
        <div class="unauth-card">
          <div class="unauth-text">
            <strong>Вы не авторизованы ({group.sourceName})</strong>
            <span>Войдите в {group.sourceName}, чтобы искать и слушать треки из этого сервиса.</span>
          </div>
          {#if onOpenAuth}
            <button type="button" class="unauth-btn" onclick={onOpenAuth}>Войти</button>
          {/if}
        </div>
      {/if}
    {/each}

    {#if typeFilter === 'all'}
      {#if topResult || mergedTracks.length > 0}
        <div class="top-and-tracks">
          {#if topResult}
            <div class="top-col">
              <div class="sec-head"><h3>Лучший результат</h3></div>
              {#if topResult.kind === 'artist' && topResult.artist}
                {@const art = topResult.artist}
                <div
                  class="top-result-card"
                  role="button"
                  tabindex="0"
                  onclick={() => onOpenArtist?.(art.name)}
                  onkeydown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onOpenArtist?.(art.name);
                    }
                  }}
                >
                  <div class="tr-art round">
                    {#if art.artwork}
                      <img src={art.artwork} alt={art.name} />
                    {:else}
                      <User size={34} />
                    {/if}
                  </div>
                  <div class="tr-body">
                    <span class="tr-kind">Исполнитель</span>
                    <div class="tr-title">{art.name}</div>
                    {#if !art.available}
                      <div class="tr-unavail">Недоступен в регионе</div>
                    {/if}
                    <div class="tr-actions">
                      <button
                        type="button"
                        class="tr-play-btn"
                        onclick={(e) => {
                          e.stopPropagation();
                          onOpenArtist?.(art.name);
                        }}
                      >
                        <User size={14} />
                        <span>Открыть профиль</span>
                      </button>
                    </div>
                  </div>
                </div>
              {:else if topResult.kind === 'track' && topResult.track}
                {@const tr = topResult.track}
                {@const parsed = splitTrackTitle(tr)}
                {@const isLiked = likedIds.has(tr.id)}
                <div
                  class="top-result-card"
                  role="button"
                  tabindex="0"
                  onclick={() => onPlayTrack(tr, mergedTracks, 'Из поиска')}
                  oncontextmenu={(e) => {
                    e.preventDefault();
                    openTrackMenu(tr, e.currentTarget as HTMLElement);
                  }}
                  onkeydown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onPlayTrack(tr, mergedTracks, 'Из поиска');
                    }
                  }}
                >
                  <div class="tr-art">
                    <img src={tr.artwork} alt={tr.title} />
                  </div>
                  <div class="tr-body">
                    <span class="tr-kind">Трек</span>
                    <div class="tr-title-wrap">
                      <span class="tr-title">{parsed.title}</span>
                      {#if tr.explicit}
                        <span class="s-exp" title="Explicit">E</span>
                      {/if}
                    </div>
                    {#if parsed.version}
                      <div class="tr-ver">{parsed.version}</div>
                    {/if}
                    <div class="tr-sub">
                      <ArtistLinks artist={tr.artist} onOpenArtist={onOpenArtist} />
                    </div>
                    <div class="tr-actions">
                      <button
                        type="button"
                        class="tr-play-btn"
                        onclick={(e) => {
                          e.stopPropagation();
                          onPlayTrack(tr, mergedTracks, 'Из поиска');
                        }}
                      >
                        <Play size={15} fill="currentColor" />
                        <span>Слушать</span>
                      </button>
                      {#if onToggleLike}
                        <button
                          type="button"
                          class="tr-icon-btn"
                          class:liked={isLiked}
                          aria-label="Нравится"
                          onclick={(e) => {
                            e.stopPropagation();
                            onToggleLike(tr);
                          }}
                        >
                          <Heart size={15} fill={isLiked ? 'currentColor' : 'none'} />
                        </button>
                      {/if}
                      <button
                        type="button"
                        class="tr-icon-btn"
                        aria-label="Действия"
                        onclick={(e) => {
                          e.stopPropagation();
                          openTrackMenu(tr, e.currentTarget as HTMLElement);
                        }}
                      >
                        <MoreHorizontal size={15} />
                      </button>
                    </div>
                  </div>
                </div>
              {:else if topResult.kind === 'album' && topResult.album}
                {@const alb = topResult.album}
                <div
                  class="top-result-card"
                  role="button"
                  tabindex="0"
                  onclick={() => onOpenAlbum?.(alb.artist, alb.title)}
                  onkeydown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onOpenAlbum?.(alb.artist, alb.title);
                    }
                  }}
                >
                  <div class="tr-art">
                    {#if alb.artwork}
                      <img src={alb.artwork} alt={alb.title} />
                    {:else}
                      <Disc3 size={34} />
                    {/if}
                  </div>
                  <div class="tr-body">
                    <span class="tr-kind">Альбом</span>
                    <div class="tr-title">{alb.title}</div>
                    <div class="tr-sub">
                      <ArtistLinks artist={alb.artist} onOpenArtist={onOpenArtist} />
                      {#if alb.year}<span> · {alb.year}</span>{/if}
                    </div>
                    {#if !alb.available}
                      <div class="tr-unavail">Недоступен в регионе</div>
                    {/if}
                  </div>
                </div>
              {:else if topResult.kind === 'playlist' && topResult.playlist}
                {@const pl = topResult.playlist}
                <div
                  class="top-result-card"
                  role="button"
                  tabindex="0"
                  onclick={() => onOpenPlaylist?.(pl.id)}
                  onkeydown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onOpenPlaylist?.(pl.id);
                    }
                  }}
                >
                  <div class="tr-art">
                    {#if pl.artwork}
                      <img src={pl.artwork} alt={pl.title} />
                    {:else}
                      <ListMusic size={34} />
                    {/if}
                  </div>
                  <div class="tr-body">
                    <span class="tr-kind">Плейлист</span>
                    <div class="tr-title">{pl.title}</div>
                    <div class="tr-sub">{pl.trackCount ? `${pl.trackCount} треков` : pl.owner ?? 'Плейлист'}</div>
                  </div>
                </div>
              {/if}
            </div>
          {/if}

          {#if mergedTracks.length > 0}
            <div class="tracks-col">
              <div class="sec-head">
                <h3>Треки</h3>
                {#if mergedTracks.length > 5}
                  <button type="button" class="sec-more" onclick={() => (typeFilter = 'tracks')}>Показать все</button>
                {/if}
              </div>
              <div class="track-list compact">
                {#each mergedTracks.slice(0, 5) as track, i (track.id)}
                  {@const parsed = splitTrackTitle(track)}
                  {@const isCurr = currentTrackId === track.id}
                  {@const isLiked = likedIds.has(track.id)}
                  <div
                    class="s-row"
                    class:playing={isCurr}
                    role="button"
                    tabindex="0"
                    onmouseenter={() => scheduleHoverPreload(track)}
                    onmouseleave={cancelHoverPreload}
                    onclick={() => onPlayTrack(track, mergedTracks, 'Из поиска')}
                    oncontextmenu={(e) => {
                      e.preventDefault();
                      openTrackMenu(track, e.currentTarget as HTMLElement);
                    }}
                    onkeydown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        onPlayTrack(track, mergedTracks, 'Из поиска');
                      }
                    }}
                  >
                    <div class="s-cover">
                      <img src={track.artwork} alt="" loading="lazy" decoding="async" />
                      <span class="s-play">
                        {#if isCurr}
                          <span class="eq-bars" class:paused={!isPlaying}><span></span><span></span><span></span></span>
                        {:else}
                          <Play size={13} fill="currentColor" />
                        {/if}
                      </span>
                    </div>
                    <div class="s-meta">
                      <div class="s-title-row">
                        <span class="s-title">{parsed.title}</span>
                        {#if parsed.version}
                          <span class="s-ver">({parsed.version})</span>
                        {/if}
                        {#if track.explicit}
                          <span class="s-exp" title="Explicit">E</span>
                        {/if}
                      </div>
                      <div class="s-sub">
                        <ArtistLinks artist={track.artist} onOpenArtist={onOpenArtist} />
                        <AiBadge show={behavior.aiLabels && isAiTrack(track.id)} />
                      </div>
                    </div>
                    <SourceBadge source={track.source} showLabel={false} />
                    {#if onToggleLike}
                      <button
                        type="button"
                        class="s-act"
                        class:liked={isLiked}
                        aria-label="Нравится"
                        onclick={(e) => {
                          e.stopPropagation();
                          onToggleLike(track);
                        }}
                      >
                        <Heart size={14} fill={isLiked ? 'currentColor' : 'none'} />
                      </button>
                    {/if}
                    <span class="s-dur">{formatDuration(track.duration)}</span>
                    <button
                      type="button"
                      class="s-act"
                      aria-label="Действия"
                      onclick={(e) => {
                        e.stopPropagation();
                        openTrackMenu(track, e.currentTarget as HTMLElement);
                      }}
                    >
                      <MoreHorizontal size={15} />
                    </button>
                  </div>
                {/each}
              </div>
            </div>
          {/if}
        </div>
      {/if}

      {#if foundArtists.length > 0}
        <div class="disc-section">
          <div class="sec-head">
            <h3>Исполнители</h3>
            {#if foundArtists.length > 6}
              <button type="button" class="sec-more" onclick={() => (typeFilter = 'artists')}>Все</button>
            {/if}
          </div>
          <div class="h-ribbon silk-ribbon">
            {#each foundArtists.slice(0, 12) as art (`${art.id}-${art.name}`)}
              <button type="button" class="artist-card ribbon-item" onclick={() => onOpenArtist?.(art.name)}>
                <div class="artist-photo-wrap">
                  {#if art.artwork}
                    <img src={art.artwork} alt={art.name} loading="lazy" decoding="async" />
                  {:else}
                    <div class="sc-placeholder"><User size={28} /></div>
                  {/if}
                </div>
                <span class="artist-name">{art.name}</span>
                {#if !art.available}
                  <span class="card-unavail">Недоступен</span>
                {/if}
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if foundAlbums.length > 0}
        <div class="disc-section">
          <div class="sec-head">
            <h3>Альбомы</h3>
            {#if foundAlbums.length > 6}
              <button type="button" class="sec-more" onclick={() => (typeFilter = 'albums')}>Все</button>
            {/if}
          </div>
          <div class="h-ribbon silk-ribbon">
            {#each foundAlbums.slice(0, 12) as alb (`${alb.id}-${alb.artist}|${alb.title}`)}
              <div
                class="square-card silk-ribbon-card ribbon-card"
                role="button"
                tabindex="0"
                onclick={() => onOpenAlbum?.(alb.artist, alb.title)}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onOpenAlbum?.(alb.artist, alb.title);
                  }
                }}
              >
                <div class="sc-art silk-square-art">
                  {#if alb.artwork}
                    <img src={alb.artwork} alt={alb.title} loading="lazy" decoding="async" />
                  {:else}
                    <div class="sc-placeholder"><Disc3 size={28} /></div>
                  {/if}
                </div>
                <div class="sc-title">{alb.title}</div>
                <div class="sc-sub">
                  <ArtistLinks artist={alb.artist} onOpenArtist={onOpenArtist} />
                  {#if alb.year}
                    <span> · {alb.year}</span>
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      {#if foundPlaylists.length > 0}
        <div class="disc-section">
          <div class="sec-head">
            <h3>Плейлисты</h3>
            {#if foundPlaylists.length > 6}
              <button type="button" class="sec-more" onclick={() => (typeFilter = 'playlists')}>Все</button>
            {/if}
          </div>
          <div class="h-ribbon silk-ribbon">
            {#each foundPlaylists.slice(0, 12) as pl (pl.id)}
              <button type="button" class="square-card silk-ribbon-card ribbon-card" onclick={() => onOpenPlaylist?.(pl.id)}>
                <div class="sc-art silk-square-art">
                  {#if pl.artwork}
                    <img src={pl.artwork} alt={pl.title} loading="lazy" decoding="async" />
                  {:else}
                    <div class="sc-placeholder"><ListMusic size={28} /></div>
                  {/if}
                </div>
                <div class="sc-title">{pl.title}</div>
                <div class="sc-sub">{pl.trackCount ? `${pl.trackCount} треков` : pl.owner ?? 'Плейлист'}</div>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if mergedTracks.length === 0 && foundArtists.length === 0 && foundAlbums.length === 0 && foundPlaylists.length === 0 && localFuzzyMatches.length === 0}
        <div class="hint">Ничего не найдено по запросу «{query}».</div>
      {/if}
    {:else if typeFilter === 'tracks'}
      {#if mergedTracks.length > 0}
        <div class="track-list">
          {#each mergedTracks as track, i (track.id)}
            {@const parsed = splitTrackTitle(track)}
            {@const isCurr = currentTrackId === track.id}
            {@const isLiked = likedIds.has(track.id)}
            <div
              class="s-row"
              class:playing={isCurr}
              role="button"
              tabindex="0"
              onmouseenter={() => scheduleHoverPreload(track)}
              onmouseleave={cancelHoverPreload}
              onclick={() => onPlayTrack(track, mergedTracks, 'Из поиска')}
              oncontextmenu={(e) => {
                e.preventDefault();
                openTrackMenu(track, e.currentTarget as HTMLElement);
              }}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onPlayTrack(track, mergedTracks, 'Из поиска');
                }
              }}
            >
              <span class="s-num">{i + 1}</span>
              <div class="s-cover">
                <img src={track.artwork} alt="" loading="lazy" decoding="async" />
                <span class="s-play">
                  {#if isCurr}
                    <span class="eq-bars" class:paused={!isPlaying}><span></span><span></span><span></span></span>
                  {:else}
                    <Play size={13} fill="currentColor" />
                  {/if}
                </span>
              </div>
              <div class="s-meta">
                <div class="s-title-row">
                  <span class="s-title">{parsed.title}</span>
                  {#if parsed.version}
                    <span class="s-ver">({parsed.version})</span>
                  {/if}
                  {#if track.explicit}
                    <span class="s-exp" title="Explicit">E</span>
                  {/if}
                </div>
                <div class="s-sub">
                  <ArtistLinks artist={track.artist} onOpenArtist={onOpenArtist} />
                  {#if track.album}
                    <span class="s-dot">·</span>
                    <button
                      type="button"
                      class="s-link"
                      onclick={(e) => {
                        e.stopPropagation();
                        onOpenAlbum?.(track.artist, track.album!);
                      }}
                    >
                      {track.album}
                    </button>
                  {/if}
                  <AiBadge show={behavior.aiLabels && isAiTrack(track.id)} />
                </div>
              </div>
              <SourceBadge source={track.source} showLabel={false} />
              {#if onToggleLike}
                <button
                  type="button"
                  class="s-act"
                  class:liked={isLiked}
                  aria-label="Нравится"
                  onclick={(e) => {
                    e.stopPropagation();
                    onToggleLike(track);
                  }}
                >
                  <Heart size={14} fill={isLiked ? 'currentColor' : 'none'} />
                </button>
              {/if}
              <span class="s-dur">{formatDuration(track.duration)}</span>
              <button
                type="button"
                class="s-act"
                aria-label="Действия"
                onclick={(e) => {
                  e.stopPropagation();
                  openTrackMenu(track, e.currentTarget as HTMLElement);
                }}
              >
                <MoreHorizontal size={15} />
              </button>
            </div>
          {/each}
        </div>
      {:else}
        <div class="hint">Треки по запросу «{query}» не найдены.</div>
      {/if}
    {:else if typeFilter === 'artists'}
      {#if foundArtists.length > 0}
        <div class="artists-grid">
          {#each foundArtists as art (`${art.id}-${art.name}`)}
            <button type="button" class="artist-card" onclick={() => onOpenArtist?.(art.name)}>
              <div class="artist-photo-wrap">
                {#if art.artwork}
                  <img src={art.artwork} alt={art.name} loading="lazy" decoding="async" />
                {:else}
                  <div class="sc-placeholder"><User size={28} /></div>
                {/if}
              </div>
              <span class="artist-name">{art.name}</span>
              {#if !art.available}
                <span class="card-unavail">Недоступен</span>
              {/if}
            </button>
          {/each}
        </div>
      {:else}
        <div class="hint">Артисты по запросу «{query}» не найдены.</div>
      {/if}
    {:else if typeFilter === 'albums'}
      {#if foundAlbums.length > 0}
        <div class="square-cards-grid">
          {#each foundAlbums as alb (`${alb.id}-${alb.artist}|${alb.title}`)}
            <div
              class="square-card"
              role="button"
              tabindex="0"
              onclick={() => onOpenAlbum?.(alb.artist, alb.title)}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onOpenAlbum?.(alb.artist, alb.title);
                }
              }}
            >
              <div class="sc-art">
                {#if alb.artwork}
                  <img src={alb.artwork} alt={alb.title} loading="lazy" decoding="async" />
                {:else}
                  <div class="sc-placeholder"><Disc3 size={28} /></div>
                {/if}
              </div>
              <div class="sc-title">{alb.title}</div>
              <div class="sc-sub">
                <ArtistLinks artist={alb.artist} onOpenArtist={onOpenArtist} />
                {#if alb.year}
                  <span> · {alb.year}</span>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="hint">Альбомы по запросу «{query}» не найдены.</div>
      {/if}
    {:else if typeFilter === 'playlists'}
      {#if foundPlaylists.length > 0}
        <div class="square-cards-grid">
          {#each foundPlaylists as pl (pl.id)}
            <button type="button" class="square-card" onclick={() => onOpenPlaylist?.(pl.id)}>
              <div class="sc-art">
                {#if pl.artwork}
                  <img src={pl.artwork} alt={pl.title} loading="lazy" decoding="async" />
                {:else}
                  <div class="sc-placeholder"><ListMusic size={28} /></div>
                {/if}
              </div>
              <div class="sc-title">{pl.title}</div>
              <div class="sc-sub">{pl.trackCount ? `${pl.trackCount} треков` : pl.owner ?? 'Плейлист'}</div>
            </button>
          {/each}
        </div>
      {:else}
        <div class="hint">Плейлисты по запросу «{query}» не найдены.</div>
      {/if}
    {/if}
  {/if}
</section>

{#if menuTrack}
  <SilkContextMenu
    open={menuOpen}
    track={menuTrack}
    anchorEl={menuAnchorEl}
    {localPlaylists}
    onClose={() => (menuOpen = false)}
    onPlayNext={onPlayNext}
    onAddToPlaylist={onAddToPlaylist}
  />
{/if}

<style>
  .search-view {
    max-width: 1220px;
    margin: 0 auto;
    padding: 8px 24px 104px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .search-head {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .search-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px 8px 16px;
    border-radius: 16px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 240, 236, 0.04);
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .search-bar:focus-within {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: rgba(255, 240, 236, 0.06);
  }

  :global(.search-bar-ic) {
    color: var(--accent-text, var(--accent));
    flex-shrink: 0;
  }

  .search-bar input {
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 15px;
    outline: none;
    min-width: 0;
  }

  .search-bar input::placeholder {
    color: var(--text-muted);
  }

  .search-clear {
    width: 28px;
    height: 28px;
    border-radius: 999px;
    border: none;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .search-clear:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
  }

  .search-btn {
    border: none;
    border-radius: 11px;
    padding: 8px 16px;
    background: var(--accent);
    color: var(--on-accent, #181316);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .search-btn:hover {
    filter: brightness(1.06);
  }

  .live-suggest-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .live-suggest-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
  }

  .live-suggest-pill:hover {
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.06));
    border-color: color-mix(in srgb, var(--accent) 36%, transparent);
    color: var(--text-primary);
  }

  .search-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .filters button {
    border: 1px solid transparent;
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    padding: 6px 14px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .filters button:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .filters button.active {
    background: color-mix(in srgb, var(--accent) 18%, rgba(255, 255, 255, 0.04));
    border-color: color-mix(in srgb, var(--accent) 42%, transparent);
    color: var(--accent-text, var(--accent));
    font-weight: 600;
  }

  .search-discover {
    display: flex;
    flex-direction: column;
    gap: 26px;
  }

  .disc-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .disc-head,
  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .disc-head h3,
  .sec-head h3 {
    margin: 0;
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: 16px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .disc-clear-btn,
  .sec-more {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    padding: 4px 8px;
    border-radius: 8px;
  }

  .disc-clear-btn:hover,
  .sec-more:hover {
    color: var(--accent-text, var(--accent));
    background: rgba(255, 255, 255, 0.05);
  }

  .recent-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .recent-chip {
    display: inline-flex;
    align-items: center;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    overflow: hidden;
  }

  .recent-chip-main {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    padding: 6px 10px 6px 12px;
    font-size: 12.5px;
    cursor: pointer;
  }

  .recent-chip-main:hover {
    color: var(--text-primary);
  }

  .recent-chip-del {
    border: none;
    background: transparent;
    color: var(--text-muted);
    padding: 6px 10px 6px 4px;
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .recent-chip-del:hover {
    color: var(--text-primary);
  }

  .mood-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 12px;
  }

  .mood-card {
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 16px;
    padding: 16px 18px;
    min-height: 82px;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: flex-start;
    gap: 3px;
    text-align: left;
    color: #fff;
    cursor: pointer;
    transition: transform 150ms ease, filter 150ms ease;
  }

  .mood-card:hover {
    transform: translateY(-2px);
    filter: brightness(1.08);
  }

  .mood-title {
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: 14px;
    font-weight: 600;
  }

  .mood-sub {
    font-size: 11.5px;
    opacity: 0.85;
  }

  .top-and-tracks {
    display: grid;
    grid-template-columns: minmax(280px, 370px) minmax(0, 1fr);
    gap: 22px;
    align-items: start;
  }

  @media (max-width: 900px) {
    .top-and-tracks {
      grid-template-columns: 1fr;
    }
  }

  .top-col,
  .tracks-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .top-result-card {
    border: 1px solid rgba(255, 240, 236, 0.08);
    background: rgba(255, 240, 236, 0.03);
    border-radius: 18px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    cursor: pointer;
    transition: border-color 160ms ease, background-color 160ms ease, transform 160ms ease;
  }

  .top-result-card:hover {
    border-color: color-mix(in srgb, var(--accent) 32%, transparent);
    background: rgba(255, 240, 236, 0.045);
    transform: translateY(-1px);
  }

  .tr-art {
    width: 88px;
    height: 88px;
    border-radius: 13px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.05);
    display: grid;
    place-items: center;
    color: var(--text-muted);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.28);
  }

  .tr-unavail,
  .card-unavail {
    font-size: 11px;
    color: var(--text-muted);
    opacity: 0.85;
  }

  .h-ribbon {
    display: flex;
    flex-wrap: nowrap;
    align-items: flex-start;
    gap: 14px;
    overflow-x: auto;
    scrollbar-width: none;
    padding-bottom: 4px;
  }

  .h-ribbon::-webkit-scrollbar {
    display: none;
  }

  .ribbon-item {
    flex: 0 0 136px;
    width: 136px;
    min-width: 136px;
    max-width: 136px;
    content-visibility: visible;
    contain-intrinsic-size: auto;
  }

  .ribbon-card {
    flex: 0 0 164px;
    width: 164px;
    min-width: 164px;
    max-width: 164px;
    height: auto;
    overflow: hidden;
    content-visibility: visible;
    contain-intrinsic-size: auto;
  }

  .ribbon-card .sc-art {
    width: 148px;
    height: 148px;
    aspect-ratio: 1 / 1;
    flex-shrink: 0;
  }

  .tr-art.round {
    border-radius: 50%;
  }

  .tr-art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tr-body {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }

  .tr-kind {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--accent-text, var(--accent));
  }

  .tr-title-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .tr-title {
    font-family: 'Unbounded', 'Expressway', sans-serif;
    font-size: 20px;
    font-weight: 600;
    line-height: 1.22;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tr-ver {
    font-size: 13px;
    color: var(--text-muted);
  }

  .tr-sub {
    font-size: 13.5px;
    color: var(--text-secondary);
  }

  .tr-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }

  .tr-play-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    border: none;
    border-radius: 999px;
    padding: 9px 18px;
    background: var(--accent);
    color: var(--on-accent, #181316);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .tr-play-btn:hover {
    filter: brightness(1.06);
  }

  .tr-icon-btn {
    width: 34px;
    height: 34px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .tr-icon-btn:hover,
  .tr-icon-btn.liked {
    color: var(--accent-text, var(--accent));
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }

  .track-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .s-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 10px;
    border-radius: 12px;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: 56px;
    transition: background-color 120ms ease;
  }

  .s-row:hover {
    background: rgba(255, 240, 236, 0.06);
  }

  .s-row.playing .s-title {
    color: var(--accent-text, var(--accent));
  }

  .s-num {
    width: 22px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .s-cover {
    position: relative;
    width: 42px;
    height: 42px;
    border-radius: 9px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.06);
    flex-shrink: 0;
  }

  .s-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .s-play {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgba(12, 10, 11, 0.54);
    color: #fff;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .s-row:hover .s-play,
  .s-row.playing .s-play {
    opacity: 1;
  }

  .s-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .s-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .s-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .s-ver {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .s-exp {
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

  .s-sub {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .s-dot {
    opacity: 0.6;
  }

  .s-link {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .s-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }

  .s-act {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0.72;
    flex-shrink: 0;
  }

  .s-row:hover .s-act,
  .s-act.liked {
    opacity: 1;
  }

  .s-act:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .s-act.liked {
    color: var(--accent-text, var(--accent));
  }

  .s-dur {
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    min-width: 36px;
    text-align: right;
    flex-shrink: 0;
  }

  .artists-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(136px, 1fr));
    gap: 16px;
  }

  .artist-card {
    border: none;
    background: transparent;
    padding: 10px;
    border-radius: 16px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    cursor: pointer;
    transition: background-color 140ms ease, transform 140ms ease;
  }

  .artists-grid .artist-card {
    content-visibility: auto;
    contain-intrinsic-size: 136px 168px;
  }

  .artist-card:hover {
    background: rgba(255, 240, 236, 0.05);
    transform: translateY(-2px);
  }

  .artist-photo-wrap {
    width: 112px;
    height: 112px;
    border-radius: 50%;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.06);
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.35);
    border: 1px solid rgba(255, 240, 236, 0.1);
  }

  .artist-photo-wrap img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .artist-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    text-align: center;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .square-cards-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(164px, 1fr));
    gap: 16px;
  }

  .square-card {
    border: none;
    background: transparent;
    padding: 8px;
    border-radius: 16px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    min-width: 0;
    transition: background-color 140ms ease, transform 140ms ease;
  }

  .square-cards-grid .square-card {
    content-visibility: auto;
    contain-intrinsic-size: 164px 212px;
  }

  .square-card:hover {
    background: rgba(255, 240, 236, 0.05);
    transform: translateY(-2px);
  }

  .sc-art {
    position: relative;
    width: 100%;
    aspect-ratio: 1 / 1;
    flex-shrink: 0;
    border-radius: 14px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.05);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.3);
  }

  .sc-art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .sc-placeholder {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--text-muted);
  }

  .sc-play {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    border: none;
    background: var(--accent);
    color: var(--on-accent, #181316);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 150ms ease, transform 150ms ease;
    cursor: pointer;
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
  }

  .square-card:hover .sc-play {
    opacity: 1;
    transform: translateY(0);
  }

  .sc-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sc-sub {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .unauth-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 14px 18px;
    border-radius: 16px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.03);
  }

  .unauth-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 13px;
  }

  .unauth-text span {
    color: var(--text-muted);
    font-size: 12px;
  }

  .unauth-btn {
    border: none;
    border-radius: 10px;
    padding: 8px 16px;
    background: var(--accent);
    color: var(--on-accent, #181316);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .search-skel {
    display: grid;
    grid-template-columns: minmax(280px, 370px) minmax(0, 1fr);
    gap: 22px;
  }

  .skel-hero {
    height: 220px;
    border-radius: 20px;
    background: rgba(255, 255, 255, 0.04);
  }

  .skel-rows {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .skel-row {
    height: 52px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
  }

  .hint {
    padding: 36px 16px;
    text-align: center;
    color: var(--text-muted);
    font-size: 14px;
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

  :is(button, [role='button']):focus:not(:focus-visible) {
    outline: none;
  }

  :is(button, [role='button']):focus-visible {
    outline: 2px solid color-mix(in srgb, var(--accent) 72%, #fff);
    outline-offset: 2px;
  }
</style>
