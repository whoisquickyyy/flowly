<script module lang="ts">
  import type { Track as ModuleTrack } from '../types';
  const sectionCache = new Map<string, { ts: number; tracks: ModuleTrack[] }>();
  const SECTION_CACHE_MAX = 8;
  function setSectionCache(key: string, tracks: ModuleTrack[]) {
    if (sectionCache.has(key)) sectionCache.delete(key);
    else if (sectionCache.size >= SECTION_CACHE_MAX) {
      const oldest = sectionCache.keys().next().value;
      if (oldest !== undefined) sectionCache.delete(oldest);
    }
    sectionCache.set(key, { ts: Date.now(), tracks });
  }
</script>

<script lang="ts">
  import { Play, Plus, ExternalLink, Heart, Search, FolderPlus, RefreshCw, X, LayoutGrid, List, Shuffle, Disc3 } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import AiBadge from './AiBadge.svelte';
  import ArtistLinks from './ArtistLinks.svelte';
  import AlbumPage from './AlbumPage.svelte';
  import { formatTrackTitle } from '../trackTitle';
  import { behavior } from '../behavior.svelte';
  import { scheduleHoverPreload, cancelHoverPreload } from '../hoverPreload';
  import { ensureAiTracks, isAiTrack } from '../aiTag.svelte';
  import * as api from '../api';
  import { fuzzySearchTracks } from '../fuzzySearch';
  import type { AuthStatus, LibrarySection, Playlist, SourceKind, Track } from '../types';

  interface Props {
    currentTrackId: string | null;
    isPlaying?: boolean;
    localPlaylists: Playlist[];
    likedIds?: Set<string>;
    enabledSources?: SourceKind[];
    authStatuses?: AuthStatus[];
    audioProxyPort?: number;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onAddToPlaylist: (playlistId: string, track: Track) => void;
    onToggleLike?: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onOpenTrack?: (track: Track) => void;
    onPlayNext?: (track: Track) => void;
    onOpenAuth?: () => void;
  }

  let {
    currentTrackId,
    isPlaying = true,
    localPlaylists,
    likedIds = new Set(),
    enabledSources = ['yandex', 'soundcloud'],
    authStatuses = [],
    audioProxyPort = 0,
    onPlayTrack,
    onAddToPlaylist,
    onToggleLike,
    onOpenArtist,
    onOpenAlbum,
    onOpenTrack,
    onPlayNext,
    onOpenAuth,
  }: Props = $props();

  type LibTab = LibrarySection | 'playlists';
  let section = $state<LibTab>('allTracks');
  let sourceFilter = $state<SourceKind | null>(null);
  let tracks = $state<Track[]>([]);
  let loading = $state(false);
  let selectedPlaylistId = $state<string>('');
  let sortMode = $state<'default' | 'title' | 'artist'>('default');
  let selectedAlbum = $state<string | null>(null);
  let selectedPlaylist = $state<Playlist | null>(null);
  let libQuery = $state('');
  let localFolders = $state<string[]>([]);
  let scanningLocal = $state(false);
  let viewMode = $state<'grid' | 'list'>('grid');
  let visibleLimit = $state(90);
  let loadToken = 0;

  // Pop-анимация сердечка: только на клик (justLikedId живёт 260 мс),
  // чтобы лайкнутые плитки не анимировались при открытии вкладки
  let justLikedId: string | null = $state(null);
  let justLikedTimer: ReturnType<typeof setTimeout> | null = null;
  function markJustLiked(id: string) {
    justLikedId = id;
    if (justLikedTimer) clearTimeout(justLikedTimer);
    justLikedTimer = setTimeout(() => (justLikedId = null), 260);
  }

  const groupedAlbums = $derived.by(() => {
    const map = new Map<string, { title: string; artist: string; artwork: string; source: SourceKind; tracks: Track[] }>();
    for (const t of tracks) {
      const key = t.album || 'Single';
      const existing = map.get(key);
      if (existing) {
        existing.tracks.push(t);
      } else {
        map.set(key, {
          title: key,
          artist: t.artist,
          artwork: t.artwork,
          source: t.source,
          tracks: [t],
        });
      }
    }
    let list = Array.from(map.values());
    const q = libQuery.trim().toLowerCase();
    if (q) {
      list = list.filter((a) => a.title.toLowerCase().includes(q) || a.artist.toLowerCase().includes(q));
    }
    if (sortMode === 'title') {
      list = [...list].sort((a, b) => a.title.localeCompare(b.title, 'ru'));
    } else if (sortMode === 'artist') {
      list = [...list].sort((a, b) => a.artist.localeCompare(b.artist, 'ru'));
    }
    return list;
  });

  const groupedArtists = $derived.by(() => {
    const map = new Map<string, { name: string; artwork: string; tracks: Track[] }>();
    for (const t of tracks) {
      const name = t.artist.split(/[,&]/)[0]?.trim() || t.artist;
      const existing = map.get(name);
      if (existing) {
        existing.tracks.push(t);
      } else {
        map.set(name, {
          name,
          artwork: t.artwork,
          tracks: [t],
        });
      }
    }
    let list = Array.from(map.values());
    const q = libQuery.trim().toLowerCase();
    if (q) {
      list = list.filter((a) => a.name.toLowerCase().includes(q));
    }
    if (sortMode === 'title' || sortMode === 'artist') {
      list = [...list].sort((a, b) => a.name.localeCompare(b.name, 'ru'));
    }
    return list;
  });

  const filteredPlaylists = $derived.by(() => {
    let list = localPlaylists;
    const q = libQuery.trim().toLowerCase();
    if (q) {
      list = list.filter((p) => p.title.toLowerCase().includes(q));
    }
    if (sortMode === 'title' || sortMode === 'artist') {
      list = [...list].sort((a, b) => a.title.localeCompare(b.title, 'ru'));
    }
    return list;
  });

  const displayedTracks = $derived.by(() => {
    const base =
      section === 'albums' && selectedAlbum
        ? tracks.filter((t) => (t.album || 'Single') === selectedAlbum)
        : section === 'playlists' && selectedPlaylist
          ? selectedPlaylist.tracks
          : tracks;
    const searched = libQuery.trim() ? fuzzySearchTracks(libQuery, base, 160) : base;
    if (sortMode === 'title') {
      return [...searched].sort((a, b) => a.title.localeCompare(b.title, 'ru'));
    }
    if (sortMode === 'artist') {
      return [...searched].sort((a, b) => a.artist.localeCompare(b.artist, 'ru'));
    }
    return searched;
  });

  const renderedTracks = $derived(displayedTracks.slice(0, visibleLimit));
  const renderedAlbums = $derived(groupedAlbums.slice(0, visibleLimit));
  const renderedArtists = $derived(groupedArtists.slice(0, visibleLimit));
  const renderedPlaylists = $derived(filteredPlaylists.slice(0, visibleLimit));
  const currentTotalCount = $derived(
    section === 'albums' && !selectedAlbum
      ? groupedAlbums.length
      : section === 'artists'
        ? groupedArtists.length
        : section === 'playlists' && !selectedPlaylist
          ? filteredPlaylists.length
          : displayedTracks.length,
  );

  function observeLoadMore(node: HTMLElement) {
    let rafId = 0;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && currentTotalCount > visibleLimit) {
          visibleLimit += 120;
          rafId = requestAnimationFrame(() => {
            observer.unobserve(node);
            observer.observe(node);
          });
        }
      },
      { rootMargin: '500px 0px' },
    );
    observer.observe(node);
    return {
      destroy() {
        cancelAnimationFrame(rafId);
        observer.disconnect();
      },
    };
  }

  // AI-проверка видимых треков (только инкрементально для новых элементов)
  let lastAiSource: Track[] | null = null;
  let lastAiEnd = 0;
  $effect(() => {
    if (!behavior.aiLabels) return;
    if (displayedTracks !== lastAiSource) {
      lastAiSource = displayedTracks;
      lastAiEnd = 0;
    }
    if (renderedTracks.length <= lastAiEnd) return;
    const slice = renderedTracks.slice(lastAiEnd);
    lastAiEnd = renderedTracks.length;
    ensureAiTracks(slice.map((t) => t.id));
  });

  const sections: { id: LibTab; label: string }[] = [
    { id: 'allTracks', label: 'Все треки' },
    { id: 'albums', label: 'Альбомы' },
    { id: 'artists', label: 'Исполнители' },
    { id: 'playlists', label: 'Плейлисты' },
    { id: 'likedSongs', label: 'Любимые' },
    { id: 'recentlyPlayed', label: 'Недавние' },
    { id: 'localFiles', label: 'Локальные файлы' },
  ];

  $effect(() => {
    if (!selectedPlaylistId && localPlaylists.length > 0) {
      selectedPlaylistId = localPlaylists[0].id;
    }
  });

  async function refreshLocalFoldersAndTracks() {
    scanningLocal = true;
    try {
      const [folders, scanned] = await Promise.all([
        api.getLocalFolders(),
        api.scanLocalTracks(),
      ]);
      localFolders = folders;
      tracks = scanned;
    } finally {
      scanningLocal = false;
    }
  }

  async function handleAddLocalFolder() {
    scanningLocal = true;
    try {
      localFolders = await api.pickAndAddLocalFolder();
      tracks = await api.scanLocalTracks();
    } finally {
      scanningLocal = false;
    }
  }

  async function handleRemoveLocalFolder(path: string) {
    scanningLocal = true;
    try {
      localFolders = await api.removeLocalFolder(path);
      tracks = await api.scanLocalTracks();
    } finally {
      scanningLocal = false;
    }
  }

  async function load(force = false) {
    const token = ++loadToken;
    visibleLimit = 90;
    if (section === 'playlists') {
      loading = false;
      return;
    }
    if (section === 'localFiles') {
      loading = true;
      try {
        await refreshLocalFoldersAndTracks();
      } finally {
        if (token === loadToken) loading = false;
      }
      return;
    }

    const effectiveFilter =
      sourceFilter && enabledSources.includes(sourceFilter)
        ? sourceFilter
        : enabledSources.length === 1
          ? enabledSources[0]
          : null;
    const cacheKey = `${section}:${effectiveFilter ?? 'all'}`;
    const now = Date.now();

    if (!force) {
      const hit = sectionCache.get(cacheKey);
      if (hit && now - hit.ts < 180_000) {
        tracks = hit.tracks.filter((t) => enabledSources.includes(t.source));
        loading = false;
        return;
      }
      // Если уже загружены все треки этой же секции — фильтруем по сервису мгновенно без сети
      if (effectiveFilter) {
        const allHit = sectionCache.get(`${section}:all`);
        if (allHit && now - allHit.ts < 180_000) {
          tracks = allHit.tracks.filter((t) => enabledSources.includes(t.source) && t.source === effectiveFilter);
          loading = false;
          return;
        }
      }
      if (section === 'artists' || section === 'albums') {
        const allHit = sectionCache.get(`allTracks:${effectiveFilter ?? 'all'}`);
        if (allHit && now - allHit.ts < 180_000) {
          tracks = allHit.tracks.filter((t) => enabledSources.includes(t.source));
          loading = false;
          return;
        }
      }
    }

    loading = true;
    try {
      const res = await api.getLibrarySection(section, effectiveFilter);
      if (token !== loadToken) return;
      const filtered = res.filter((t) => enabledSources.includes(t.source));
      setSectionCache(cacheKey, filtered);
      tracks = filtered;
    } finally {
      if (token === loadToken) loading = false;
    }
  }

  $effect(() => {
    section;
    sourceFilter;
    load();
  });

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

<section class="library-view tab-enter">
  <div class="lib-header">
    {#if section !== 'localFiles' && section !== 'playlists' && enabledSources.length > 1}
      <div class="source-filters">
        <button
          class="filter-chip"
          class:active={sourceFilter === null}
          onclick={() => (sourceFilter = null)}
        >
          Все
        </button>
        {#if enabledSources.includes('yandex')}
          <button
            class="filter-chip"
            class:active={sourceFilter === 'yandex'}
            onclick={() => (sourceFilter = 'yandex')}
          >
            Яндекс Музыка
          </button>
        {/if}
        {#if enabledSources.includes('soundcloud')}
          <button
            class="filter-chip"
            class:active={sourceFilter === 'soundcloud'}
            onclick={() => (sourceFilter = 'soundcloud')}
          >
            SoundCloud
          </button>
        {/if}
      </div>
    {/if}

    <div class="section-tabs">
      {#each sections as sec (sec.id)}
        <button
          class="tab-btn"
          class:active={section === sec.id}
          onclick={() => {
            section = sec.id;
            selectedAlbum = null;
            selectedPlaylist = null;
          }}
        >
          {sec.label}
        </button>
      {/each}
    </div>

    <div class="lib-view-actions">
      <div class="lib-fuzzy-box">
        <Search size={13} />
        <input
          type="text"
          bind:value={libQuery}
          placeholder="Умный поиск"
        />
      </div>
      <button
        type="button"
        class="filter-chip"
        disabled={displayedTracks.length === 0}
        onclick={() => {
          if (displayedTracks[0]) onPlayTrack(displayedTracks[0], displayedTracks, 'Из коллекции', 'shuffle');
        }}
        title="Перемешать и слушать"
      >
        <Shuffle size={12} />
        <span>Микс</span>
      </button>
      <button
        type="button"
        class="filter-chip"
        class:active={sortMode !== 'default'}
        onclick={() => {
          sortMode = sortMode === 'default' ? 'title' : sortMode === 'title' ? 'artist' : 'default';
        }}
        title="Сортировка треков"
      >
        <span>{sortMode === 'default' ? 'Порядок' : sortMode === 'title' ? 'А–Я' : 'Артист'}</span>
      </button>
      <div class="view-toggle">
        <button
          type="button"
          class:active={viewMode === 'grid'}
          onclick={() => (viewMode = 'grid')}
          title="Сетка обложек"
          aria-label="Сетка"
        >
          <LayoutGrid size={14} />
        </button>
        <button
          type="button"
          class:active={viewMode === 'list'}
          onclick={() => (viewMode = 'list')}
          title="Список"
          aria-label="Список"
        >
          <List size={14} />
        </button>
      </div>
      <button
        type="button"
        class="filter-chip"
        disabled={loading}
        onclick={() => load(true)}
        title="Обновить медиатеку"
      >
        <RefreshCw size={12} class={loading ? 'spin' : ''} />
      </button>
    </div>
  </div>

  {#if section === 'localFiles'}
    <div class="local-bar">
      <div class="local-bar-actions">
        <button type="button" class="btn-add-folder" disabled={scanningLocal} onclick={handleAddLocalFolder}>
          <FolderPlus size={14} />
          <span>Добавить папку</span>
        </button>
        <button type="button" class="filter-chip" disabled={scanningLocal} onclick={refreshLocalFoldersAndTracks}>
          <RefreshCw size={12} class={scanningLocal ? 'spin' : ''} />
          <span>{scanningLocal ? 'Сканирование...' : `Обновить (${tracks.length})`}</span>
        </button>
      </div>
      {#if localFolders.length > 0}
        <div class="local-folders-list">
          {#each localFolders as folder (folder)}
            <span class="folder-pill" title={folder}>
              <span class="folder-path">{folder}</span>
              <button type="button" class="folder-del" onclick={() => handleRemoveLocalFolder(folder)} aria-label="Удалить папку">
                <X size={11} />
              </button>
            </span>
          {/each}
        </div>
      {:else}
        <div class="local-hint">Добавьте папку с MP3, FLAC, WAV, OGG или M4A — треки появятся здесь с обложками и тегами.</div>
      {/if}
    </div>
  {/if}

  {#if viewMode === 'list' && localPlaylists.length > 0}
    <div class="playlist-target">
      <span>Быстрое добавление в подборку:</span>
      <select bind:value={selectedPlaylistId}>
        {#each localPlaylists as pl (pl.id)}
          <option value={pl.id}>{pl.title}</option>
        {/each}
      </select>
    </div>
  {/if}

  {#if section !== 'localFiles' && authStatuses.length > 0}
    {@const anyConnected = authStatuses.some((a) => enabledSources.includes(a.source) && a.connected)}
    {@const filterAuth = sourceFilter ? authStatuses.find((a) => a.source === sourceFilter) : null}
    {#if !anyConnected || (filterAuth && !filterAuth.connected)}
      <div class="lib-unauth-banner">
        <div class="lib-unauth-text">
          <strong>Вы не авторизованы</strong>
          <span>
            {#if filterAuth && !filterAuth.connected}
              Подключите {sourceFilter === 'yandex' ? 'Яндекс Музыку' : 'SoundCloud'}, чтобы видеть медиатеку этого сервиса.
            {:else}
              Войдите хотя бы в один музыкальный сервис, чтобы загрузить вашу медиатеку.
            {/if}
          </span>
        </div>
        {#if onOpenAuth}
          <button type="button" class="lib-unauth-btn" onclick={onOpenAuth}>Войти</button>
        {/if}
      </div>
    {/if}
  {/if}

  {#if loading}
    {#if viewMode === 'grid'}
      <div class="lib-bento-grid">
        {#each Array(9) as _, i (i)}
          <div class="skeleton-tile" class:featured={i === 0}></div>
        {/each}
      </div>
    {:else}
      <div class="tracks-table">
        {#each Array(8) as _, i (i)}
          <div class="skeleton-row"></div>
        {/each}
      </div>
    {/if}
  {:else if section === 'playlists' && !selectedPlaylist}
    {#if renderedPlaylists.length === 0}
      <div class="state-msg">Плейлисты не найдены.</div>
    {:else if viewMode === 'grid'}
      <div class="cards-grid">
        {#each renderedPlaylists as pl (pl.id)}
          {@const coverArt = pl.artwork || pl.tracks[0]?.artwork || ''}
          <button type="button" class="lib-card" onclick={() => (selectedPlaylist = pl)}>
            <div class="lc-media">
              {#if coverArt}
                <img src={coverArt} alt={pl.title} loading="lazy" decoding="async" />
              {:else}
                <span class="lc-empty"><Disc3 size={28} /></span>
              {/if}
              <span class="lc-play-pill" aria-hidden="true"><Play size={15} fill="currentColor" /></span>
            </div>
            <div class="lc-title">{pl.title}</div>
            <div class="lc-sub">{pl.tracks.length} трек.</div>
          </button>
        {/each}
      </div>
    {:else}
      <div class="tracks-table">
        {#each renderedPlaylists as pl, idx (pl.id)}
          {@const coverArt = pl.artwork || pl.tracks[0]?.artwork || ''}
          <div
            class="track-row"
            role="button"
            tabindex="0"
            onclick={() => (selectedPlaylist = pl)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                selectedPlaylist = pl;
              }
            }}
          >
            <span class="idx">{idx + 1}</span>
            <span class="play-row-btn">
              {#if coverArt}
                <img src={coverArt} alt={pl.title} loading="lazy" decoding="async" />
              {:else}
                <Disc3 size={18} />
              {/if}
            </span>
            <div class="main-col">
              <span class="title-btn">{pl.title}</span>
              <span class="artist-btn">Плейлист</span>
            </div>
            <div class="album-col">{pl.tracks.length} трек.</div>
          </div>
        {/each}
      </div>
    {/if}
  {:else if tracks.length === 0 && section !== 'playlists'}
    <div class="state-msg">
      {section === 'localFiles'
        ? 'Локальные треки не найдены — добавьте папку с музыкой выше.'
        : 'Треки не найдены. Подключите сервисы в разделе аккаунтов.'}
    </div>
  {:else if section === 'albums' && !selectedAlbum}
    {#if viewMode === 'grid'}
      <div class="cards-grid">
        {#each renderedAlbums as alb (alb.title)}
          <button type="button" class="lib-card" onclick={() => (selectedAlbum = alb.title)}>
            <div class="lc-media">
              {#if alb.artwork}
                <img src={alb.artwork} alt={alb.title} loading="lazy" decoding="async" />
              {:else}
                <span class="lc-empty"><Disc3 size={28} /></span>
              {/if}
              <span class="lc-play-pill" aria-hidden="true"><Play size={15} fill="currentColor" /></span>
            </div>
            <div class="lc-title">{alb.title}</div>
            <div class="lc-sub">{alb.artist} · {alb.tracks.length} трек.</div>
          </button>
        {/each}
      </div>
    {:else}
      <div class="tracks-table">
        {#each renderedAlbums as alb, idx (alb.title)}
          <div
            class="track-row"
            role="button"
            tabindex="0"
            onclick={() => (selectedAlbum = alb.title)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                selectedAlbum = alb.title;
              }
            }}
          >
            <span class="idx">{idx + 1}</span>
            <span class="play-row-btn">
              <img src={alb.artwork} alt={alb.title} loading="lazy" decoding="async" />
            </span>
            <div class="main-col">
              <span class="title-btn">{alb.title}</span>
              <span class="artist-btn">{alb.artist}</span>
            </div>
            <div class="album-col">{alb.tracks.length} трек.</div>
            <div class="source-col"><SourceBadge source={alb.source} /></div>
          </div>
        {/each}
      </div>
    {/if}
  {:else if section === 'artists'}
    {#if viewMode === 'grid'}
      <div class="cards-grid">
        {#each renderedArtists as art (art.name)}
          <button type="button" class="lib-card artist-card" onclick={() => onOpenArtist?.(art.name)}>
            <div class="lc-media">
              {#if art.artwork}
                <img src={art.artwork} alt={art.name} loading="lazy" decoding="async" />
              {:else}
                <span class="lc-empty"><Disc3 size={28} /></span>
              {/if}
              <span class="lc-play-pill" aria-hidden="true"><Play size={15} fill="currentColor" /></span>
            </div>
            <div class="lc-title">{art.name}</div>
            <div class="lc-sub">{art.tracks.length} трек.</div>
          </button>
        {/each}
      </div>
    {:else}
      <div class="tracks-table">
        {#each renderedArtists as art, idx (art.name)}
          <div
            class="track-row"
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
            <span class="idx">{idx + 1}</span>
            <span class="play-row-btn">
              <img src={art.artwork} alt={art.name} loading="lazy" decoding="async" style="border-radius: 50%;" />
            </span>
            <div class="main-col">
              <span class="title-btn">{art.name}</span>
              <span class="artist-btn">Исполнитель</span>
            </div>
            <div class="album-col">{art.tracks.length} трек.</div>
          </div>
        {/each}
      </div>
    {/if}
  {:else if section === 'albums' && selectedAlbum}
    {@const albTracks = displayedTracks}
    {@const albArtist = albTracks[0]?.artist ?? ''}
    {@const otherLibAlbums = groupedAlbums
      .filter((a) => a.title !== selectedAlbum && (!albArtist || a.artist.split(/[,&]/)[0]?.trim() === albArtist.split(/[,&]/)[0]?.trim()))
      .slice(0, 6)
      .map((a) => ({ id: a.title, title: a.title, artwork: a.artwork, year: a.tracks[0]?.releaseYear ?? null, releaseType: 'album' }))}
    <AlbumPage
      title={selectedAlbum}
      artist={albArtist}
      artwork={albTracks[0]?.artwork ?? ''}
      tracks={albTracks}
      otherReleases={otherLibAlbums}
      {currentTrackId}
      {isPlaying}
      {likedIds}
      {localPlaylists}
      {audioProxyPort}
      onBack={() => (selectedAlbum = null)}
      onOpenOtherRelease={(rel) => (selectedAlbum = rel.title)}
      {onPlayTrack}
      {onToggleLike}
      {onOpenArtist}
      {onPlayNext}
      {onAddToPlaylist}
    />
  {:else}
    {#if section === 'playlists' && selectedPlaylist}
      <div class="album-bar">
        <button type="button" class="filter-chip" onclick={() => (selectedPlaylist = null)}>
          ← Все плейлисты
        </button>
        <span class="album-bar-title">{selectedPlaylist.title}</span>
      </div>
    {/if}
    {#if viewMode === 'grid'}
      <div class="lib-bento-grid">
        {#each renderedTracks as track, idx (track.id)}
          {@const active = currentTrackId === track.id}
          {@const isLiked = likedIds.has(track.id)}
          <div
            class="bento-tile"
            class:featured={idx === 0 && renderedTracks.length > 4}
            class:active
            role="button"
            tabindex="0"
            onmouseenter={() => scheduleHoverPreload(track)}
            onmouseleave={cancelHoverPreload}
            onclick={() => onPlayTrack(track, displayedTracks, 'Из коллекции')}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onPlayTrack(track, displayedTracks, 'Из коллекции');
              }
            }}
          >
            <div class="bento-cover">
              <img src={track.artwork} alt={track.title} loading="lazy" decoding="async" />
              <div class="bento-grad"></div>
              <div class="bento-hover-top">
                <SourceBadge source={track.source} showLabel={false} />
              </div>
              {#if onToggleLike}
                <button
                  type="button"
                  class="bento-like"
                  class:liked={isLiked}
                  class:just-liked={justLikedId === track.id}
                  onclick={(e) => {
                    e.stopPropagation();
                    markJustLiked(track.id);
                    onToggleLike(track);
                  }}
                  aria-label="Нравится"
                >
                  <Heart size={13} fill={isLiked ? 'currentColor' : 'none'} />
                </button>
              {/if}
              {#if active}
                <div class="bento-eq" class:paused={!isPlaying} aria-hidden="true"><i></i><i></i><i></i></div>
              {:else}
                <div class="bento-play-pill"><Play size={15} fill="currentColor" /></div>
              {/if}
            </div>
            <div class="bento-meta">
              <div class="bento-title">{formatTrackTitle(track)}</div>
              <div class="bento-sub">
                <ArtistLinks artist={track.artist} {onOpenArtist} className="artist-btn" />
                <AiBadge show={behavior.aiLabels && isAiTrack(track.id)} />
              </div>
            </div>
          </div>
        {/each}
      </div>
    {:else}
      <div class="tracks-table">
        {#each renderedTracks as track, idx (track.id)}
        {@const active = currentTrackId === track.id}
        <div
          class="track-row"
          class:active
          role="button"
          tabindex="0"
          onmouseenter={() => scheduleHoverPreload(track)}
          onmouseleave={cancelHoverPreload}
          onclick={() => onPlayTrack(track, displayedTracks, 'Из коллекции')}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onPlayTrack(track, displayedTracks, 'Из коллекции');
            }
          }}
        >
          <span class="idx">{idx + 1}</span>
          <button
            type="button"
            class="play-row-btn"
            onclick={(e) => {
              e.stopPropagation();
              onPlayTrack(track, displayedTracks, 'Из коллекции');
            }}
            aria-label="Слушать"
          >
            <img src={track.artwork} alt={track.title} loading="lazy" decoding="async" />
            <span class="play-hover"><Play size={14} fill="currentColor" /></span>
          </button>

          <div class="main-col">
            <div class="title-line">
              <button
                type="button"
                class="title-btn link-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  if (onOpenTrack) onOpenTrack(track);
                  else onPlayTrack(track, displayedTracks, 'Из коллекции');
                }}
                title="Открыть трек"
              >
                {formatTrackTitle(track)}
              </button>
              <AiBadge show={behavior.aiLabels && isAiTrack(track.id)} />
            </div>
            <div class="artist-btn" onclick={(e) => e.stopPropagation()} role="presentation">
              <ArtistLinks artist={track.artist} {onOpenArtist} className="artist-btn" />
            </div>
          </div>

          <button
            type="button"
            class="album-col link-btn"
            onclick={(e) => {
              e.stopPropagation();
              onOpenAlbum?.(track.artist, track.album);
            }}
            title="Открыть альбом"
          >
            {track.album}
          </button>

          <div class="source-col">
            <SourceBadge source={track.source} />
          </div>

          <div class="dur-col">{formatDuration(track.duration)}</div>

          <div class="row-actions">
            {#if onToggleLike}
              {@const liked = likedIds.has(track.id)}
              <button
                type="button"
                class="icon-action"
                class:liked
                class:just-liked={justLikedId === track.id}
                title={liked ? 'Убрать лайк' : 'Лайкнуть'}
                onclick={(e) => {
                  e.stopPropagation();
                  markJustLiked(track.id);
                  onToggleLike(track);
                }}
              >
                <Heart size={14} fill={liked ? 'currentColor' : 'none'} />
              </button>
            {/if}
            {#if selectedPlaylistId}
              <button
                type="button"
                class="icon-action"
                title="Добавить в локальный плейлист"
                onclick={(e) => {
                  e.stopPropagation();
                  onAddToPlaylist(selectedPlaylistId, track);
                }}
              >
                <Plus size={14} />
              </button>
            {/if}
            <button
              type="button"
              class="icon-action"
              title="Открыть в оригинальном сервисе"
              onclick={(e) => {
                e.stopPropagation();
                api.openExternalUrl(track.externalUrl);
              }}
            >
              <ExternalLink size={14} />
            </button>
          </div>
        </div>
      {/each}
    </div>
    {/if}

    {#if currentTotalCount > visibleLimit}
      <div class="load-more-wrap" use:observeLoadMore>
        <button type="button" class="load-more-btn" onclick={() => (visibleLimit += 120)}>
          Показать ещё ({currentTotalCount - visibleLimit} осталось)
        </button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .library-view {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 18px 28px 96px;
  }

  .lib-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding-bottom: 4px;
  }

  .section-tabs,
  .source-filters {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .tab-btn,
  .filter-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 13px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 160ms var(--silk-ease, ease), color 160ms var(--silk-ease, ease), border-color 160ms var(--silk-ease, ease);
  }

  .filter-chip {
    background: var(--silk-glass-pill, rgba(255, 245, 242, 0.045));
    border-color: var(--silk-divider, rgba(255, 240, 236, 0.08));
  }

  .tab-btn:hover,
  .filter-chip:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.1));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .tab-btn.active {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent-text, var(--accent));
    border-color: color-mix(in srgb, var(--accent) 26%, transparent);
    font-weight: 600;
  }

  .filter-chip.active {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent-text, var(--accent));
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
  }

  .playlist-target {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .playlist-target select {
    background: var(--bg-surface);
    color: var(--text-primary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 4px 10px;
    font-size: 12px;
  }

  .tracks-table {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .track-row {
    display: grid;
    grid-template-columns: 28px 44px 1.6fr 1.1fr 140px 56px 64px;
    align-items: center;
    gap: 12px;
    padding: clamp(8px, 0.7vw, 11px) 12px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    outline: none;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
    transition: background 0.12s ease;
  }

  .track-row:focus,
  .track-row:focus:not(:focus-visible) {
    outline: none;
  }

  .track-row:focus-visible {
    outline: none;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--accent) 75%, white);
  }

  .track-row:hover {
    background: var(--bg-surface);
  }

  .track-row.active {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    border-color: transparent;
  }

  .track-row.active .title-btn {
    color: var(--accent-text, var(--accent));
  }

  .idx {
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .play-row-btn {
    position: relative;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    border: none;
    padding: 0;
    cursor: pointer;
    background: var(--bg-surface);
  }

  .play-row-btn img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .play-hover {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    color: white;
    display: grid;
    place-items: center;
    opacity: 0;
    transition: opacity 0.12s ease;
  }

  .track-row:hover .play-hover {
    opacity: 1;
  }

  .main-col {
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }

  .title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }

  .title-btn {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    cursor: pointer;
    max-width: 100%;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .artist-btn {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    cursor: pointer;
    max-width: 100%;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .artist-btn:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }

  .icon-action.liked {
    color: #ff3b5c;
  }

  .album-col {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dur-col {
    font-size: 12px;
    color: var(--text-muted);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .row-actions {
    display: flex;
    justify-content: flex-end;
    gap: 4px;
  }

  .icon-action {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .icon-action:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .state-msg {
    padding: 40px 0;
    text-align: center;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .cards-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(clamp(168px, 13.5vw, 214px), 1fr));
    gap: 18px 14px;
  }

  .lib-card {
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.025);
    border-radius: 16px;
    padding: 10px;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 8px;
    outline: none;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: 180px 230px;
    transition: transform 180ms var(--silk-ease, ease), background-color 180ms var(--silk-ease, ease), border-color 180ms var(--silk-ease, ease);
  }

  .lib-card:focus,
  .lib-card:focus:not(:focus-visible) {
    outline: none;
  }

  .lib-card:focus-visible {
    outline: none;
    border-color: color-mix(in srgb, var(--accent) 75%, white);
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--accent) 75%, white);
  }

  .lib-card:hover {
    transform: translateY(-2px);
    background: rgba(255, 245, 242, 0.055);
    border-color: var(--silk-divider-strong, rgba(255, 240, 236, 0.16));
  }

  .lc-media {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
    border-radius: 12px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
  }

  .lib-card.artist-card .lc-media {
    border-radius: 50%;
  }

  .lc-media img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 320ms var(--silk-ease, cubic-bezier(0.22, 1, 0.36, 1));
  }

  .lib-card:hover .lc-media img {
    transform: scale(1.045);
  }

  .lc-empty {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .lc-play-pill {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent, #0b0b0e);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(4px) scale(0.92);
    transition: opacity 160ms var(--silk-ease, ease), transform 160ms var(--silk-ease, ease);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.42);
  }

  .lib-card:hover .lc-play-pill,
  .lib-card:focus-visible .lc-play-pill {
    opacity: 1;
    transform: translateY(0) scale(1);
  }

  .lib-card.artist-card .lc-play-pill {
    right: 50%;
    bottom: 12px;
    transform: translateX(50%) translateY(4px) scale(0.92);
  }

  .lib-card.artist-card:hover .lc-play-pill,
  .lib-card.artist-card:focus-visible .lc-play-pill {
    transform: translateX(50%) translateY(0) scale(1);
  }

  .lc-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .lc-sub {
    font-size: 11.5px;
    color: var(--silk-text-muted, var(--text-secondary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .album-bar {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .album-bar-title {
    font-size: 15px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .lib-fuzzy-box {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 12px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    min-width: 220px;
  }

  .lib-fuzzy-box input {
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
    width: 100%;
  }

  .local-bar {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .local-bar-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .btn-add-folder {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 13px;
    border-radius: 10px;
    border: none;
    background: var(--accent);
    color: #0b0b0e;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }

  .local-folders-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .folder-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    color: var(--text-secondary);
    max-width: 340px;
  }

  .folder-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-del {
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
    padding: 1px;
  }

  .folder-del:hover {
    color: #ef4444;
  }

  .local-hint {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .lib-unauth-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 16px;
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--accent, #6366f1) 11%, var(--bg-surface));
    border: 1px solid color-mix(in srgb, var(--accent, #6366f1) 30%, transparent);
  }

  .lib-unauth-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .lib-unauth-text strong {
    font-size: 13px;
    color: var(--text-primary);
  }

  .lib-unauth-btn {
    flex-shrink: 0;
    padding: 7px 14px;
    border-radius: var(--radius-sm);
    border: none;
    background: var(--accent, #6366f1);
    color: var(--on-accent, #ffffff);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .lib-unauth-btn:hover {
    filter: brightness(1.08);
  }

  .lib-view-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
  }

  .view-toggle {
    display: inline-flex;
    padding: 3px;
    border-radius: 10px;
    background: var(--silk-glass-pill, rgba(255, 245, 242, 0.045));
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    gap: 2px;
  }

  .view-toggle button {
    border: none;
    background: transparent;
    color: var(--silk-text-secondary, var(--text-secondary));
    padding: 5px 8px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .view-toggle button.active {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .lib-bento-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
    grid-auto-rows: auto;
    grid-auto-flow: dense;
    gap: 16px 14px;
  }

  .bento-tile {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    outline: none;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: 160px 210px;
  }

  .bento-tile:focus,
  .bento-tile:focus:not(:focus-visible) {
    outline: none;
  }

  .bento-cover {
    position: relative;
    aspect-ratio: 1;
    border-radius: 14px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.06);
    transition: box-shadow 180ms var(--silk-ease, ease), border-color 180ms var(--silk-ease, ease);
  }

  .bento-tile:hover .bento-cover {
    border-color: var(--border-strong);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.42);
  }

  .bento-tile:focus-visible .bento-cover {
    border-color: transparent;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--accent) 80%, white), 0 10px 28px rgba(0, 0, 0, 0.42);
  }

  .bento-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 320ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .bento-tile:hover .bento-cover img {
    transform: scale(1.045);
  }

  /* Затемнение — только у плитки-героя, где текст лежит на обложке */
  .bento-grad {
    display: none;
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(0, 0, 0, 0) 42%, rgba(8, 8, 12, 0.85) 100%);
  }

  .bento-hover-top {
    position: absolute;
    top: 8px;
    left: 8px;
    right: 8px;
    display: flex;
    align-items: center;
    justify-content: flex-start;
    opacity: 0;
    transition: opacity 150ms ease;
  }

  .bento-tile:hover .bento-hover-top,
  .bento-tile:focus-visible .bento-hover-top {
    opacity: 1;
  }

  .bento-like {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 27px;
    height: 27px;
    border-radius: 50%;
    border: none;
    background: rgba(12, 12, 16, 0.72);
    color: rgba(255, 255, 255, 0.82);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    visibility: hidden;
    transition: color 150ms ease, opacity 150ms ease, visibility 150ms ease;
  }

  .bento-tile:hover .bento-like,
  .bento-tile:focus-visible .bento-like {
    opacity: 1;
    visibility: visible;
  }

  .bento-like:hover {
    color: #fff;
  }

  .bento-like.liked {
    color: var(--accent-text, var(--accent));
  }

  /* Pop сердечка — только на клик (класс just-liked живёт 260 мс) */
  .bento-like.just-liked,
  .icon-action.just-liked {
    animation: likePop 260ms cubic-bezier(0.34, 1.56, 0.64, 1);
  }

  @keyframes likePop {
    0% {
      transform: scale(0.72);
    }
    60% {
      transform: scale(1.16);
    }
    100% {
      transform: scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .bento-like.just-liked,
    .icon-action.just-liked {
      animation: none;
    }
  }

  .bento-play-pill {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(6px);
    transition: opacity 150ms ease, transform 150ms ease;
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.45);
  }

  .bento-tile:hover .bento-play-pill,
  .bento-tile:focus-visible .bento-play-pill {
    opacity: 1;
    transform: translateY(0);
  }

  /* Индикатор «сейчас играет» */
  .bento-eq {
    position: absolute;
    right: 8px;
    bottom: 8px;
    height: 22px;
    padding: 4px 6px;
    border-radius: 7px;
    background: rgba(13, 11, 12, 0.64);
    display: flex;
    align-items: flex-end;
    gap: 2.5px;
    pointer-events: none;
  }

  .bento-eq i {
    width: 2.5px;
    border-radius: 2px;
    background: var(--accent-text, var(--accent));
    transform-origin: bottom;
    animation: eqBounce 0.9s ease-in-out infinite;
    transition: transform 180ms var(--silk-ease, ease);
  }

  .bento-eq.paused i {
    animation-play-state: paused;
    transform: scaleY(0.45);
  }

  .bento-eq i:nth-child(1) {
    height: 9px;
    animation-delay: 0s;
  }

  .bento-eq i:nth-child(2) {
    height: 14px;
    animation-delay: 0.22s;
  }

  .bento-eq i:nth-child(3) {
    height: 11px;
    animation-delay: 0.44s;
  }

  @keyframes eqBounce {
    0%,
    100% {
      transform: scaleY(0.38);
    }
    50% {
      transform: scaleY(1);
    }
  }

  .bento-meta {
    padding: 9px 4px 2px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .bento-title {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: color 180ms var(--silk-ease, ease);
  }

  .bento-tile.active .bento-title {
    color: var(--accent-text, var(--accent));
  }

  .bento-sub {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* Плитка-герой: текст поверх с затемнением; на широких экранах — 2x2 */
  .bento-tile.featured .bento-grad {
    display: block;
    background: linear-gradient(180deg, rgba(13, 11, 12, 0) 44%, rgba(13, 11, 12, 0.88) 100%);
  }

  .bento-tile.featured .bento-meta {
    position: absolute;
    left: 16px;
    right: 16px;
    bottom: 14px;
    padding: 0;
    z-index: 2;
  }

  .bento-tile.featured .bento-title {
    font-family: var(--font-display);
    font-size: clamp(16px, 1.35vw, 20px);
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.15;
    color: #fff;
  }

  .bento-tile.featured.active .bento-title {
    color: var(--accent-text, var(--accent));
  }

  .bento-tile.featured .bento-sub {
    font-size: 12.5px;
    color: rgba(246, 240, 237, 0.82);
  }

  /* Спаны включаем только когда колонок гарантированно ≥2,
     иначе span 2 создаёт неявную колонку с ломаной шириной */
  @media (min-width: 700px) {
    .bento-tile.featured {
      grid-column: span 2;
      grid-row: span 2;
      contain-intrinsic-size: 330px 360px;
    }

    .bento-tile.featured .bento-cover {
      aspect-ratio: auto;
      flex: 1;
      min-height: 200px;
      border-radius: 18px;
    }
  }

  .load-more-wrap {
    display: flex;
    justify-content: center;
    padding: 10px 0 6px;
  }

  .load-more-btn {
    padding: 8px 18px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .load-more-btn:hover {
    background: var(--bg-elevated);
  }

  .skeleton-tile {
    aspect-ratio: 1;
    border-radius: 16px;
    background: linear-gradient(90deg, rgba(255, 255, 255, 0.04) 25%, rgba(255, 255, 255, 0.08) 50%, rgba(255, 255, 255, 0.04) 75%);
    background-size: 200% 100%;
    animation: skelShimmer 1.4s infinite linear;
  }

  .skeleton-tile.featured {
    grid-column: span 2;
    grid-row: span 2;
  }

  .skeleton-row {
    height: 48px;
    border-radius: 10px;
    background: linear-gradient(90deg, rgba(255, 255, 255, 0.03) 25%, rgba(255, 255, 255, 0.07) 50%, rgba(255, 255, 255, 0.03) 75%);
    background-size: 200% 100%;
    animation: skelShimmer 1.4s infinite linear;
  }

  @keyframes skelShimmer {
    0% { background-position: 200% 0; }
    100% { background-position: -200% 0; }
  }
  .link-btn {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .link-btn:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
  }
</style>
