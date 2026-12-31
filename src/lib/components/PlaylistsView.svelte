<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ChevronDown,
    ChevronRight,
    Clock,
    Folder,
    Heart,
    LayoutGrid,
    Link2,
    List,
    ListMusic,
    MoreHorizontal,
    Play,
    Plus,
    Search,
    Shuffle,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { scheduleHoverPreload, cancelHoverPreload } from '../hoverPreload';
  import * as api from '../api';
  import type { Playlist, SourceKind, Track } from '../types';
  import { splitTrackTitle } from '../trackTitle';
  import {
    extractCoverPalette,
    normalizeAccentHex,
    getOnAccentColor,
    getAccentTextColor,
  } from '../colorExtract';
  import ArtistLinks from './ArtistLinks.svelte';
  import SilkContextMenu from './SilkContextMenu.svelte';

  interface Props {
    playlists: Playlist[];
    localPlaylists?: Playlist[];
    currentTrackId?: string | null;
    isPlaying?: boolean;
    likedIds?: Set<string>;
    audioProxyPort?: number | null;
    initialPlaylistId?: string | null;
    onSelectPlaylist?: (id: string) => void;
    onCreatePlaylist: (title: string) => Promise<void>;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onPlayNext?: (track: Track) => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
    onRemoveTrack: (playlistId: string, trackId: string) => Promise<void>;
    onToggleLike?: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onOpenTrack?: (track: Track) => void;
  }

  let {
    playlists,
    localPlaylists = [],
    currentTrackId = null,
    isPlaying = false,
    likedIds = new Set(),
    audioProxyPort = null,
    initialPlaylistId = null,
    onSelectPlaylist,
    onCreatePlaylist,
    onPlayTrack,
    onPlayNext,
    onAddToPlaylist,
    onRemoveTrack,
    onToggleLike,
    onOpenArtist,
    onOpenAlbum,
    onOpenTrack,
  }: Props = $props();

  type PlaylistFilter = 'all' | 'local' | 'yandex' | 'soundcloud';
  type TrackSort = 'default' | 'title' | 'artist' | 'duration';

  let newTitle = $state('');
  let showCreate = $state(false);
  let showImport = $state(false);
  let importUrl = $state('');
  let importBusy = $state(false);
  let importError = $state('');
  let playlistQuery = $state('');
  let playlistFilter = $state<PlaylistFilter>('all');
  let trackQuery = $state('');
  let trackSort = $state<TrackSort>('default');
  let selectedId = $state<string | null>(untrack(() => initialPlaylistId));
  let sidebarMode = $state<'list' | 'grid'>('list');
  let showStickyBar = $state(false);

  // Isolated dynamic palette for active playlist
  let plAccent = $state('#ffb1a3');
  let plAccentText = $state('#ffd2c9');
  let plOnAccent = $state('#181316');
  let plAmb1 = $state('#ffb1a3');
  let plAmb2 = $state('#8c626e');
  let plAmb3 = $state('#352a38');

  // Context menu state
  let menuOpen = $state(false);
  let menuAnchorEl = $state<HTMLElement | null>(null);
  let menuTrack = $state<Track | null>(null);

  function openTrackMenu(track: Track, anchor: HTMLElement | null) {
    menuTrack = track;
    menuAnchorEl = anchor;
    menuOpen = true;
  }

  async function handleImportByUrl(e: Event) {
    e.preventDefault();
    const raw = importUrl.trim();
    if (!raw || importBusy) return;
    importBusy = true;
    importError = '';
    try {
      const plMatch = raw.match(/users\/([^/]+)\/playlists\/(\d+)/i);
      const albMatch = raw.match(/album\/(\d+)/i);
      let loaded: Track[] = [];
      let label = 'По ссылке';
      if (plMatch) {
        loaded = await api.trendsPlaylistTracks(plMatch[1], plMatch[2]);
        label = 'Из плейлиста';
      } else if (albMatch) {
        loaded = await api.getYandexAlbumTracks(albMatch[1]);
        label = 'Из альбома';
      } else {
        importError = 'Вставьте ссылку вида music.yandex.ru/album/... или .../playlists/...';
        return;
      }
      if (loaded.length === 0) {
        importError = 'Не удалось загрузить треки по этой ссылке';
        return;
      }
      importUrl = '';
      showImport = false;
      onPlayTrack(loaded[0], loaded, label);
    } catch (err) {
      importError = `Ошибка: ${String(err)}`;
    } finally {
      importBusy = false;
    }
  }

  let lastInitialPlaylistId = untrack(() => initialPlaylistId);
  $effect(() => {
    if (initialPlaylistId && initialPlaylistId !== lastInitialPlaylistId) {
      lastInitialPlaylistId = initialPlaylistId;
      selectedId = initialPlaylistId;
    } else if (!selectedId && playlists.length > 0) {
      selectedId = playlists[0].id;
    }
  });

  $effect(() => {
    if (selectedId) {
      onSelectPlaylist?.(selectedId);
    }
  });

  const hasSoundCloud = $derived(
    playlists.some((p) => !p.isLocal && p.source === 'soundcloud')
  );

  const filteredPlaylists = $derived.by(() => {
    const q = playlistQuery.trim().toLowerCase();
    return playlists.filter((pl) => {
      if (playlistFilter === 'local' && !pl.isLocal) return false;
      if (playlistFilter === 'yandex' && (pl.isLocal || pl.source !== 'yandex')) return false;
      if (playlistFilter === 'soundcloud' && (pl.isLocal || pl.source !== 'soundcloud')) return false;
      if (q && !pl.title.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  const activePlaylist = $derived(
    playlists.find((p) => p.id === selectedId) ?? filteredPlaylists[0] ?? playlists[0] ?? null
  );

  const heroCovers = $derived(activePlaylist ? getCollageCovers(activePlaylist) : []);

  let paletteSeq = 0;
  $effect(() => {
    const cover = heroCovers[0] ?? '';
    const seq = ++paletteSeq;
    if (!cover) {
      plAccent = '#ffb1a3';
      plAccentText = '#ffd2c9';
      plOnAccent = '#181316';
      plAmb1 = '#ffb1a3';
      plAmb2 = '#8c626e';
      plAmb3 = '#352a38';
      return;
    }
    void extractCoverPalette(cover, '#ffb1a3', audioProxyPort ?? 0).then((pal) => {
      if (seq !== paletteSeq) return;
      if (!pal) return;
      const accent = normalizeAccentHex(pal.primary || '#ffb1a3');
      plAccent = accent;
      plAccentText = getAccentTextColor(accent);
      plOnAccent = getOnAccentColor(accent);
      plAmb1 = pal.primary || accent;
      plAmb2 = pal.secondary || '#8c626e';
      plAmb3 = pal.secondary || '#352a38';
    });
  });

  const visibleTracks = $derived.by(() => {
    if (!activePlaylist) return [];
    const q = trackQuery.trim().toLowerCase();
    let list = q
      ? activePlaylist.tracks.filter(
          (t) =>
            t.title.toLowerCase().includes(q) ||
            t.artist.toLowerCase().includes(q) ||
            (t.album && t.album.toLowerCase().includes(q))
        )
      : activePlaylist.tracks;

    if (trackSort === 'title') {
      list = [...list].sort((a, b) => a.title.localeCompare(b.title, 'ru'));
    } else if (trackSort === 'artist') {
      list = [...list].sort((a, b) => a.artist.localeCompare(b.artist, 'ru'));
    } else if (trackSort === 'duration') {
      list = [...list].sort((a, b) => (b.duration || 0) - (a.duration || 0));
    }
    return list;
  });

  const totalDurationLabel = $derived.by(() => {
    if (!activePlaylist) return '';
    const totalSec = activePlaylist.tracks.reduce((acc, t) => acc + (t.duration || 0), 0);
    if (totalSec <= 0) return '';
    const mins = Math.round(totalSec / 60);
    if (mins < 60) return `${mins} мин`;
    const hrs = Math.floor(mins / 60);
    const rem = mins % 60;
    return rem > 0 ? `${hrs} ч ${rem} мин` : `${hrs} ч`;
  });

  function handleContentScroll(e: Event) {
    const el = e.currentTarget as HTMLElement;
    showStickyBar = el.scrollTop > 190;
  }

  let collapsedFolders = $state<Record<string, boolean>>((() => {
    try {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_pl_collapsed_folders') : null;
      return raw ? JSON.parse(raw) : {};
    } catch {
      return {};
    }
  })());

  function toggleFolder(name: string) {
    collapsedFolders = { ...collapsedFolders, [name]: !collapsedFolders[name] };
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('flowly_pl_collapsed_folders', JSON.stringify(collapsedFolders));
      }
    } catch {
      // ignore
    }
  }

  function splitFolderTitle(title: string): { folder: string | null; shortTitle: string } {
    const idx = title.indexOf(' / ');
    if (idx <= 0) return { folder: null, shortTitle: title };
    const folder = title.slice(0, idx).trim();
    const rest = title.slice(idx + 3).trim();
    if (!folder || !rest) return { folder: null, shortTitle: title };
    return { folder, shortTitle: rest };
  }

  const groupedPlaylists = $derived.by(() => {
    const folders = new Map<string, { pl: Playlist; shortTitle: string }[]>();
    const root: Playlist[] = [];
    for (const pl of filteredPlaylists) {
      const { folder, shortTitle } = splitFolderTitle(pl.title);
      if (folder) {
        const list = folders.get(folder) ?? [];
        list.push({ pl, shortTitle });
        folders.set(folder, list);
      } else {
        root.push(pl);
      }
    }
    return {
      folders: Array.from(folders.entries()).map(([name, items]) => ({ name, items })),
      root,
    };
  });

  function formatDuration(sec: number): string {
    if (!sec || sec <= 0) return '0:00';
    const s = Math.floor(sec);
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const r = s % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
    return `${m}:${String(r).padStart(2, '0')}`;
  }

  function pluralTracks(n: number): string {
    const mod10 = n % 10;
    const mod100 = n % 100;
    if (mod10 === 1 && mod100 !== 11) return `${n} трек`;
    if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return `${n} трека`;
    return `${n} треков`;
  }

  function getCollageCovers(pl: Playlist): string[] {
    if (pl.artwork) return [pl.artwork];
    const seen = new Set<string>();
    const res: string[] = [];
    for (const t of pl.tracks) {
      if (t.artwork && !seen.has(t.artwork)) {
        seen.add(t.artwork);
        res.push(t.artwork);
        if (res.length === 4) break;
      }
    }
    return res;
  }

  function sourceLabel(src: SourceKind | null, isLocal: boolean): string {
    if (isLocal) return 'Локальная подборка';
    if (src === 'yandex') return 'Яндекс Музыка';
    if (src === 'soundcloud') return 'SoundCloud';
    return 'Плейлист';
  }

  function sourceDotColor(src: SourceKind | null, isLocal: boolean): string {
    if (isLocal) return 'var(--pl-accent)';
    if (src === 'yandex') return '#fcca00';
    if (src === 'soundcloud') return '#f97316';
    return '#a855f7';
  }

  async function handleCreate(e: Event) {
    e.preventDefault();
    if (!newTitle.trim()) return;
    await onCreatePlaylist(newTitle.trim());
    newTitle = '';
    showCreate = false;
  }

  function handleShufflePlay() {
    if (!activePlaylist || activePlaylist.tracks.length === 0) return;
    onPlayTrack(activePlaylist.tracks[0], activePlaylist.tracks, 'Из плейлиста', 'shuffle');
  }

  function cycleSort() {
    trackSort =
      trackSort === 'default'
        ? 'title'
        : trackSort === 'title'
          ? 'artist'
          : trackSort === 'artist'
            ? 'duration'
            : 'default';
  }
</script>

<section
  class="playlists-view tab-enter"
  style="
    --pl-accent: {plAccent};
    --pl-accent-text: {plAccentText};
    --pl-on-accent: {plOnAccent};
    --pl-amb-1: {plAmb1};
    --pl-amb-2: {plAmb2};
    --pl-amb-3: {plAmb3};
  "
>
  <aside class="pl-sidebar">
    <div class="pl-side-head">
      <div class="pl-side-title-row">
        <h3>Плейлисты</h3>
        <div class="pl-head-btns">
          <button
            type="button"
            class="pl-add-toggle"
            class:active={sidebarMode === 'grid'}
            onclick={() => (sidebarMode = sidebarMode === 'list' ? 'grid' : 'list')}
            title={sidebarMode === 'list' ? 'Сетка обложек' : 'Список'}
            aria-label="Переключить вид списка"
          >
            {#if sidebarMode === 'list'}
              <LayoutGrid size={14} />
            {:else}
              <List size={14} />
            {/if}
          </button>
          <button
            type="button"
            class="pl-add-toggle"
            class:active={showImport}
            onclick={() => {
              showImport = !showImport;
              if (showImport) showCreate = false;
            }}
            title="Открыть альбом или плейлист по ссылке"
            aria-label="Открыть по ссылке"
          >
            <Link2 size={14} />
          </button>
          <button
            type="button"
            class="pl-add-toggle"
            class:active={showCreate}
            onclick={() => {
              showCreate = !showCreate;
              if (showCreate) showImport = false;
            }}
            title="Создать локальный плейлист"
            aria-label="Создать локальный плейлист"
          >
            <Plus size={15} />
          </button>
        </div>
      </div>

      {#if showImport}
        <form class="create-form" onsubmit={handleImportByUrl}>
          <input type="text" bind:value={importUrl} placeholder="Ссылка Яндекс Музыки..." />
          <button type="submit" disabled={importBusy}>{importBusy ? '...' : 'Открыть'}</button>
        </form>
        {#if importError}
          <div class="pl-import-err">{importError}</div>
        {/if}
      {/if}

      {#if showCreate}
        <form class="create-form" onsubmit={handleCreate}>
          <input type="text" bind:value={newTitle} placeholder="Название подборки..." />
          <button type="submit" aria-label="Создать">Создать</button>
        </form>
      {/if}

      <div class="pl-side-search">
        <Search size={13} />
        <input type="text" bind:value={playlistQuery} placeholder="Фильтр плейлистов..." />
        {#if playlistQuery}
          <button type="button" class="clear-x" onclick={() => (playlistQuery = '')} aria-label="Очистить">
            <X size={12} />
          </button>
        {/if}
      </div>

      <div class="pl-filter-pills">
        <button type="button" class:active={playlistFilter === 'all'} onclick={() => (playlistFilter = 'all')}>Все</button>
        <button type="button" class:active={playlistFilter === 'local'} onclick={() => (playlistFilter = 'local')}>Мои</button>
        <button type="button" class:active={playlistFilter === 'yandex'} onclick={() => (playlistFilter = 'yandex')}>Яндекс</button>
        {#if hasSoundCloud}
          <button type="button" class:active={playlistFilter === 'soundcloud'} onclick={() => (playlistFilter = 'soundcloud')}>SC</button>
        {/if}
      </div>
    </div>

    <div class="pl-list" class:grid-view={sidebarMode === 'grid'}>
      {#each groupedPlaylists.folders as grp (grp.name)}
        {@const isCollapsed = Boolean(collapsedFolders[grp.name])}
        <div class="pl-folder-group">
          <button
            type="button"
            class="pl-folder-head"
            onclick={() => toggleFolder(grp.name)}
          >
            {#if isCollapsed}
              <ChevronRight size={14} />
            {:else}
              <ChevronDown size={14} />
            {/if}
            <Folder size={14} />
            <span class="pl-folder-name">{grp.name}</span>
            <span class="pl-folder-count">{grp.items.length}</span>
          </button>
          {#if !isCollapsed}
            <div class="pl-folder-items">
              {#each grp.items as item, pIdx (`${item.pl.id}-${pIdx}`)}
                {@const pl = item.pl}
                {@const covers = getCollageCovers(pl)}
                <button
                  type="button"
                  class="pl-item in-folder"
                  class:active={activePlaylist?.id === pl.id}
                  onclick={() => {
                    selectedId = pl.id;
                    trackQuery = '';
                    trackSort = 'default';
                  }}
                >
                  <div class="pl-thumb" class:quad={covers.length === 4}>
                    {#if covers.length === 4}
                      {#each covers as c}
                        <img src={c} alt="" loading="lazy" decoding="async" />
                      {/each}
                    {:else if covers.length > 0}
                      <img src={covers[0]} alt="" loading="lazy" decoding="async" />
                    {:else}
                      <div class="pl-thumb-empty">
                        <ListMusic size={16} />
                      </div>
                    {/if}
                  </div>
                  <div class="pl-item-meta">
                    <span class="pl-name">{item.shortTitle}</span>
                    <span class="pl-sub">
                      <i class="pl-dot" style="background: {sourceDotColor(pl.source, pl.isLocal)}"></i>
                      <span>{pluralTracks(pl.tracks.length)}</span>
                    </span>
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}

      {#each groupedPlaylists.root as pl, pIdx (`${pl.id}-${pIdx}`)}
        {@const covers = getCollageCovers(pl)}
        <button
          type="button"
          class="pl-item"
          class:active={activePlaylist?.id === pl.id}
          onclick={() => {
            selectedId = pl.id;
            trackQuery = '';
            trackSort = 'default';
          }}
        >
          <div class="pl-thumb" class:quad={covers.length === 4}>
            {#if covers.length === 4}
              {#each covers as c}
                <img src={c} alt="" loading="lazy" decoding="async" />
              {/each}
            {:else if covers.length > 0}
              <img src={covers[0]} alt="" loading="lazy" decoding="async" />
            {:else}
              <div class="pl-thumb-empty">
                <ListMusic size={16} />
              </div>
            {/if}
          </div>
          <div class="pl-item-meta">
            <span class="pl-name">{pl.title}</span>
            <span class="pl-sub">
              <i class="pl-dot" style="background: {sourceDotColor(pl.source, pl.isLocal)}"></i>
              <span>{pluralTracks(pl.tracks.length)}</span>
            </span>
          </div>
        </button>
      {/each}
      {#if filteredPlaylists.length === 0}
        <div class="pl-side-empty">Ничего не найдено</div>
      {/if}
    </div>
  </aside>

  <div class="pl-content" onscroll={handleContentScroll}>
    <div class="pl-atmo" aria-hidden="true"></div>
    <div class="pl-shell">
      {#if activePlaylist}
        {#if showStickyBar}
          <div class="pl-sticky-bar">
            <span class="pl-sticky-title">{activePlaylist.title}</span>
            {#if activePlaylist.tracks.length > 0}
              <button
                type="button"
                class="btn-hero-play btn-sticky-play"
                onclick={() => onPlayTrack(activePlaylist.tracks[0], activePlaylist.tracks, 'Из плейлиста')}
              >
                <Play size={13} fill="currentColor" />
                <span>Слушать</span>
              </button>
            {/if}
            <div class="pl-track-search pl-sticky-search">
              <Search size={12} />
              <input type="text" bind:value={trackQuery} placeholder="Поиск..." />
            </div>
          </div>
        {/if}

        <div class="pl-hero">
          <div class="pl-hero-cover" class:quad={heroCovers.length === 4}>
            {#if heroCovers.length === 4}
              {#each heroCovers as c}
                <img src={c} alt="" decoding="async" />
              {/each}
            {:else if heroCovers.length > 0}
              <img src={heroCovers[0]} alt={activePlaylist.title} decoding="async" />
            {:else}
              <div class="pl-hero-empty">
                <ListMusic size={44} />
              </div>
            {/if}
          </div>

          <div class="pl-hero-info">
            <div class="pl-hero-kicker">
              <i class="pl-dot" style="background: {sourceDotColor(activePlaylist.source, activePlaylist.isLocal)}"></i>
              <span>{sourceLabel(activePlaylist.source, activePlaylist.isLocal)}</span>
            </div>
            <h2 title={activePlaylist.title}>{activePlaylist.title}</h2>
            <p class="pl-hero-desc">
              {activePlaylist.description ||
                (activePlaylist.isLocal
                  ? 'Локальная подборка треков'
                  : 'Плейлист подключённого стримингового сервиса')}
            </p>
            <div class="pl-hero-stats">
              <span>{pluralTracks(activePlaylist.tracks.length)}</span>
              {#if totalDurationLabel}
                <span>·</span>
                <span>{totalDurationLabel}</span>
              {/if}
            </div>

            <div class="pl-hero-actions">
              {#if activePlaylist.tracks.length > 0}
                <button
                  type="button"
                  class="btn-hero-play"
                  onclick={() => onPlayTrack(activePlaylist.tracks[0], activePlaylist.tracks, 'Из плейлиста')}
                >
                  <Play size={14} fill="currentColor" />
                  <span>Слушать</span>
                </button>
                <button
                  type="button"
                  class="btn-hero-ghost"
                  onclick={handleShufflePlay}
                  title="Перемешать и запустить"
                >
                  <Shuffle size={14} />
                  <span>Перемешать</span>
                </button>
              {/if}

              <div class="pl-track-search">
                <Search size={13} />
                <input type="text" bind:value={trackQuery} placeholder="Поиск в плейлисте..." />
                {#if trackQuery}
                  <button type="button" class="clear-x" onclick={() => (trackQuery = '')} aria-label="Очистить">
                    <X size={12} />
                  </button>
                {/if}
              </div>

              {#if activePlaylist.tracks.length > 1}
                <button
                  type="button"
                  class="btn-sort-pill"
                  class:active={trackSort !== 'default'}
                  onclick={cycleSort}
                  title="Сортировка треков"
                >
                  {trackSort === 'default'
                    ? 'Порядок'
                    : trackSort === 'title'
                      ? 'А–Я'
                      : trackSort === 'artist'
                        ? 'Исполнитель'
                        : 'Длительность'}
                </button>
              {/if}
            </div>
          </div>
        </div>

        {#if activePlaylist.tracks.length === 0}
          <div class="pl-empty">
            В этом плейлисте пока нет треков. Добавляйте треки из Библиотеки или Главного экрана с помощью кнопки «+».
          </div>
        {:else if visibleTracks.length === 0}
          <div class="pl-empty">По запросу «{trackQuery}» треки не найдены.</div>
        {:else}
          <div class="pl-table-head">
            <span class="col-num">#</span>
            <span class="col-title">Трек</span>
            <span class="col-alb-head">Альбом</span>
            <span class="col-dur" title="Длительность"><Clock size={13} /></span>
            <span class="col-act"></span>
          </div>

          <div class="pl-tracks">
            {#each visibleTracks as track, tIdx (`${track.id}-${tIdx}`)}
              {@const isCurrent = currentTrackId === track.id}
              {@const isLiked = likedIds.has(track.id)}
              {@const parts = splitTrackTitle(track)}
              <div
                class="pl-row"
                class:current={isCurrent}
                role="button"
                tabindex="0"
                onmouseenter={() => scheduleHoverPreload(track)}
                onmouseleave={cancelHoverPreload}
                onclick={(e) => {
                  if ((e.target as HTMLElement)?.closest('button, a')) return;
                  onPlayTrack(track, visibleTracks, 'Из плейлиста');
                }}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onPlayTrack(track, visibleTracks, 'Из плейлиста');
                  }
                }}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  openTrackMenu(track, e.currentTarget as HTMLElement);
                }}
              >
                <button
                  type="button"
                  class="col-num-btn"
                  onclick={() => onPlayTrack(track, visibleTracks, 'Из плейлиста')}
                  aria-label={`Воспроизвести ${track.title}`}
                >
                  {#if isCurrent}
                    <span class="eq-bars" class:paused={!isPlaying} aria-hidden="true"><i></i><i></i><i></i></span>
                  {:else}
                    <span class="num-txt">{tIdx + 1}</span>
                    <span class="num-play"><Play size={13} fill="currentColor" /></span>
                  {/if}
                </button>

                <div class="col-track">
                  <button
                    type="button"
                    class="pl-cover-btn"
                    onclick={() => onPlayTrack(track, visibleTracks, 'Из плейлиста')}
                  >
                    {#if track.artwork}
                      <img src={track.artwork} alt={track.title} loading="lazy" decoding="async" />
                    {:else}
                      <div class="pl-cover-empty"><ListMusic size={15} /></div>
                    {/if}
                  </button>
                  <div class="pl-meta">
                    <div class="pl-title-line">
                      <button
                        type="button"
                        class="pl-t"
                        onclick={() => {
                          if (onOpenTrack) onOpenTrack(track);
                          else onPlayTrack(track, visibleTracks, 'Из плейлиста');
                        }}
                      >
                        {parts.title}
                      </button>
                      {#if parts.version}
                        <span class="pl-ver">{parts.version}</span>
                      {/if}
                      {#if track.explicit}
                        <span class="pl-exp" title="Explicit">E</span>
                      {/if}
                    </div>
                    <div class="pl-sub-row">
                      {#if onOpenArtist}
                        <ArtistLinks
                          artist={track.artist}
                          onOpenArtist={(name) => onOpenArtist(name)}
                        />
                      {:else}
                        <span class="pl-a">{track.artist}</span>
                      {/if}
                      {#if track.album && onOpenAlbum}
                        <span class="pl-sep">·</span>
                        <button
                          type="button"
                          class="pl-a"
                          onclick={() => onOpenAlbum(track.artist, track.album!)}
                          title={`Открыть альбом «${track.album}»`}
                        >
                          {track.album}
                        </button>
                      {/if}
                    </div>
                  </div>
                </div>

                <div class="col-alb">
                  {#if track.album && onOpenAlbum}
                    <button
                      type="button"
                      class="pl-alb-btn"
                      onclick={() => onOpenAlbum(track.artist, track.album!)}
                      title={`Открыть альбом «${track.album}»`}
                    >
                      {track.album}
                    </button>
                  {:else}
                    <span class="pl-alb-empty">{track.album || (track.releaseYear ? String(track.releaseYear) : '—')}</span>
                  {/if}
                </div>

                <div class="col-dur">{formatDuration(track.duration)}</div>

                <div class="col-act">
                  {#if onToggleLike}
                    <button
                      type="button"
                      class="row-icon-btn"
                      class:liked={isLiked}
                      onclick={() => onToggleLike(track)}
                      title={isLiked ? 'Убрать из избранного' : 'Нравится'}
                      aria-label="Лайк"
                    >
                      <Heart size={14} fill={isLiked ? 'currentColor' : 'none'} />
                    </button>
                  {/if}
                  {#if activePlaylist.isLocal}
                    <button
                      type="button"
                      class="row-icon-btn del"
                      title="Удалить из подборки"
                      onclick={() => onRemoveTrack(activePlaylist.id, track.id)}
                      aria-label="Удалить из подборки"
                    >
                      <Trash2 size={14} />
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="row-icon-btn"
                    title="Ещё"
                    aria-label="Действия с треком"
                    onclick={(e) => {
                      openTrackMenu(track, e.currentTarget as HTMLElement);
                    }}
                  >
                    <MoreHorizontal size={14} />
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      {:else}
        <div class="pl-empty">Создайте первый локальный плейлист слева или подключите сервис в Настройках.</div>
      {/if}
    </div>
  </div>

  {#if menuOpen && menuTrack}
    <SilkContextMenu
      open={menuOpen}
      track={menuTrack}
      anchorEl={menuAnchorEl}
      localPlaylists={localPlaylists.length > 0 ? localPlaylists : playlists.filter((p) => p.isLocal)}
      onClose={() => (menuOpen = false)}
      onPlayNext={onPlayNext ? (t) => onPlayNext(t) : undefined}
      onAddToPlaylist={onAddToPlaylist ? (pid, t) => onAddToPlaylist(pid, t) : undefined}
    />
  {/if}
</section>

<style>
  .playlists-view {
    height: 100%;
    display: grid;
    grid-template-columns: clamp(276px, 21vw, 332px) 1fr;
    gap: 0;
    overflow: hidden;
  }

  .pl-sidebar {
    border-right: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    padding: 16px 12px 96px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    background: rgba(255, 245, 242, 0.018);
    min-height: 0;
  }

  .pl-side-head {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .pl-side-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px;
  }

  .pl-side-title-row h3 {
    margin: 0;
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 13.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-head-btns {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .pl-add-toggle {
    width: 28px;
    height: 28px;
    border-radius: 999px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.04);
    color: var(--silk-text-secondary, var(--text-secondary));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    transition: background-color 150ms var(--silk-ease, ease), color 150ms var(--silk-ease, ease), border-color 150ms var(--silk-ease, ease);
  }

  .pl-add-toggle:hover {
    background: rgba(255, 245, 242, 0.1);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-add-toggle.active {
    background: var(--pl-accent);
    border-color: var(--pl-accent);
    color: var(--pl-on-accent);
  }

  .create-form {
    display: flex;
    gap: 6px;
  }

  .create-form input {
    flex: 1;
    min-width: 0;
    height: 32px;
    border-radius: 10px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.04);
    color: var(--silk-text-primary, var(--text-primary));
    padding: 0 10px;
    font-size: 12px;
    outline: none;
  }

  .create-form input:focus {
    border-color: color-mix(in srgb, var(--pl-accent) 48%, transparent);
  }

  .create-form button {
    height: 32px;
    padding: 0 12px;
    border-radius: 10px;
    border: none;
    background: var(--pl-accent);
    color: var(--pl-on-accent);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
  }

  .pl-import-err {
    font-size: 11px;
    color: #fb7185;
    line-height: 1.3;
  }

  .pl-side-search {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 32px;
    padding: 0 10px;
    border-radius: 10px;
    background: rgba(255, 245, 242, 0.04);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.07));
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-side-search:focus-within {
    border-color: color-mix(in srgb, var(--pl-accent) 42%, transparent);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-side-search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--silk-text-primary, var(--text-primary));
    font-size: 12px;
    outline: none;
  }

  .clear-x {
    border: none;
    background: transparent;
    color: var(--silk-text-muted, var(--text-muted));
    display: grid;
    place-items: center;
    padding: 2px;
    cursor: pointer;
    outline: none;
  }

  .pl-filter-pills {
    display: flex;
    gap: 4px;
  }

  .pl-filter-pills button {
    flex: 1;
    height: 26px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: rgba(255, 245, 242, 0.035);
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms var(--silk-ease, ease), color 140ms var(--silk-ease, ease);
  }

  .pl-filter-pills button:hover {
    background: rgba(255, 245, 242, 0.08);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-filter-pills button.active {
    background: color-mix(in srgb, var(--pl-accent) 18%, transparent);
    color: var(--pl-accent-text);
    border-color: color-mix(in srgb, var(--pl-accent) 28%, transparent);
    font-weight: 600;
  }

  .pl-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding-right: 2px;
  }

  .pl-list.grid-view {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    align-content: start;
  }

  .pl-folder-group {
    grid-column: 1 / -1;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .pl-folder-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
    text-align: left;
  }

  .pl-folder-head:hover {
    background: rgba(255, 245, 242, 0.045);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-folder-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pl-folder-count {
    font-size: 11px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-folder-items {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-left: 10px;
  }

  .pl-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 6px 8px;
    border-radius: 11px;
    border: 1px solid transparent;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms var(--silk-ease, ease), border-color 140ms var(--silk-ease, ease);
  }

  .pl-list.grid-view .pl-item {
    flex-direction: column;
    align-items: stretch;
    padding: 6px;
    gap: 6px;
  }

  .pl-item:hover {
    background: rgba(255, 245, 242, 0.045);
  }

  .pl-item.active {
    background: color-mix(in srgb, var(--pl-accent) 13%, transparent);
    border-color: color-mix(in srgb, var(--pl-accent) 24%, transparent);
  }

  .pl-thumb {
    width: 40px;
    height: 40px;
    border-radius: 9px;
    overflow: hidden;
    flex-shrink: 0;
    background: rgba(255, 245, 242, 0.04);
  }

  .pl-list.grid-view .pl-thumb {
    width: 100%;
    height: auto;
    aspect-ratio: 1;
    border-radius: 10px;
  }

  .pl-thumb.quad {
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-template-rows: 1fr 1fr;
  }

  .pl-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .pl-thumb-empty {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-item-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pl-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pl-item.active .pl-name {
    color: var(--pl-accent-text);
    font-weight: 600;
  }

  .pl-sub {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .pl-side-empty {
    padding: 20px 10px;
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
    text-align: center;
  }

  .pl-content {
    position: relative;
    min-width: 0;
    height: 100%;
    overflow-y: auto;
    overflow-x: clip;
    padding: 24px 32px 104px;
  }

  .pl-atmo {
    position: absolute;
    inset: -30px -20px auto -20px;
    height: 360px;
    pointer-events: none;
    z-index: 0;
    background:
      radial-gradient(ellipse 64% 72% at 16% 20%, color-mix(in srgb, var(--pl-amb-1) 28%, transparent), transparent 72%),
      radial-gradient(ellipse 52% 68% at 62% 14%, color-mix(in srgb, var(--pl-amb-2) 18%, transparent), transparent 70%),
      radial-gradient(ellipse 48% 58% at 88% 36%, color-mix(in srgb, var(--pl-amb-3) 14%, transparent), transparent 72%);
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
  }

  .pl-shell {
    position: relative;
    z-index: 1;
    max-width: 1120px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .pl-sticky-bar {
    position: sticky;
    top: -10px;
    z-index: 12;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    margin: -10px -8px 4px;
    border-radius: 14px;
    background: rgba(18, 15, 20, 0.9);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.36);
  }

  .pl-sticky-title {
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 14px;
    font-weight: 700;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    margin-right: auto;
  }

  .btn-sticky-play {
    height: 32px !important;
    padding: 0 14px !important;
    font-size: 12px !important;
  }

  .pl-sticky-search {
    width: 180px !important;
    height: 32px !important;
  }

  .pl-hero {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 26px;
    flex-wrap: wrap;
    padding: 8px 0 6px;
  }

  .pl-hero-cover {
    width: clamp(148px, 14.5vw, 196px);
    aspect-ratio: 1;
    border-radius: 18px;
    overflow: hidden;
    flex-shrink: 0;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.1);
    box-shadow: 0 22px 48px rgba(0, 0, 0, 0.45);
  }

  .pl-hero-cover.quad {
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-template-rows: 1fr 1fr;
  }

  .pl-hero-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .pl-hero-empty {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-hero-info {
    flex: 1;
    min-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .pl-hero-kicker {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .pl-hero-info h2 {
    margin: 0;
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: clamp(22px, 2.8vw, 34px);
    font-weight: 700;
    letter-spacing: -0.025em;
    line-height: 1.12;
    color: var(--silk-text-primary, var(--text-primary));
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .pl-hero-desc {
    margin: 0;
    font-size: 13px;
    color: var(--silk-text-secondary, var(--text-secondary));
    line-height: 1.45;
    max-width: 60ch;
  }

  .pl-hero-stats {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-hero-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 6px;
  }

  .btn-hero-play,
  .btn-hero-ghost,
  .btn-sort-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 36px;
    padding: 0 18px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
    transition: transform 140ms var(--silk-ease, ease), background-color 150ms var(--silk-ease, ease), filter 150ms var(--silk-ease, ease);
  }

  .btn-hero-play {
    border: none;
    background: var(--pl-accent);
    color: var(--pl-on-accent);
  }

  .btn-hero-play:hover {
    filter: brightness(1.06);
    transform: translateY(-1px);
  }

  .btn-hero-ghost,
  .btn-sort-pill {
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.1));
    background: rgba(255, 245, 242, 0.05);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .btn-hero-ghost:hover,
  .btn-sort-pill:hover {
    background: rgba(255, 245, 242, 0.1);
  }

  .btn-sort-pill {
    height: 34px;
    padding: 0 13px;
    font-size: 12px;
    font-weight: 500;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .btn-sort-pill.active {
    background: color-mix(in srgb, var(--pl-accent) 16%, transparent);
    border-color: color-mix(in srgb, var(--pl-accent) 28%, transparent);
    color: var(--pl-accent-text);
  }

  .pl-track-search {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 34px;
    width: 210px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(255, 245, 242, 0.045);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-track-search:focus-within {
    border-color: color-mix(in srgb, var(--pl-accent) 44%, transparent);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-track-search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--silk-text-primary, var(--text-primary));
    font-size: 12.5px;
    outline: none;
  }

  .pl-empty {
    padding: 28px 16px;
    font-size: 13.5px;
    color: var(--silk-text-muted, var(--text-muted));
    text-align: center;
  }

  .pl-table-head {
    display: grid;
    grid-template-columns: 36px minmax(0, 1.4fr) minmax(0, 0.9fr) 54px 86px;
    align-items: center;
    gap: 12px;
    padding: 0 10px 8px;
    border-bottom: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.07));
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-tracks {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pl-row {
    display: grid;
    grid-template-columns: 36px minmax(0, 1.4fr) minmax(0, 0.9fr) 54px 86px;
    align-items: center;
    gap: 12px;
    padding: 7px 10px;
    border-radius: 12px;
    cursor: pointer;
    outline: none;
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
    transition: background-color 140ms var(--silk-ease, ease);
  }

  .pl-row:hover {
    background: rgba(255, 245, 242, 0.05);
  }

  .pl-row.current {
    background: color-mix(in srgb, var(--pl-accent) 10%, transparent);
  }

  .col-num-btn {
    width: 32px;
    height: 32px;
    border: none;
    background: transparent;
    color: var(--silk-text-muted, var(--text-muted));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }

  .col-num-btn .num-play {
    display: none;
    color: var(--silk-text-primary, var(--text-primary));
  }

  .pl-row:hover .col-num-btn .num-txt {
    display: none;
  }

  .pl-row:hover .col-num-btn .num-play {
    display: grid;
  }

  .eq-bars {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 14px;
  }

  .eq-bars i {
    display: block;
    width: 2.5px;
    height: 12px;
    border-radius: 2px;
    background: var(--pl-accent);
    animation: pl-eq 0.9s ease-in-out infinite alternate;
  }

  .eq-bars i:nth-child(2) {
    animation-delay: 0.25s;
  }

  .eq-bars i:nth-child(3) {
    animation-delay: 0.45s;
  }

  .eq-bars.paused i {
    animation: none;
    transform: scaleY(0.45);
  }

  @keyframes pl-eq {
    from {
      transform: scaleY(0.32);
    }
    to {
      transform: scaleY(1);
    }
  }

  .col-track {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .pl-cover-btn {
    width: 40px;
    height: 40px;
    border-radius: 8px;
    overflow: hidden;
    border: none;
    padding: 0;
    background: rgba(255, 245, 242, 0.04);
    flex-shrink: 0;
    cursor: pointer;
    outline: none;
  }

  .pl-cover-btn img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .pl-cover-empty {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .pl-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pl-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .pl-t {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
    outline: none;
  }

  .pl-row.current .pl-t {
    color: var(--pl-accent-text);
    font-weight: 600;
  }

  .pl-t:hover {
    text-decoration: underline;
  }

  .pl-ver {
    font-size: 11.5px;
    color: var(--silk-text-muted, var(--text-muted));
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pl-exp {
    display: inline-grid;
    place-items: center;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    font-size: 9.5px;
    font-weight: 700;
    background: rgba(255, 245, 242, 0.12);
    color: var(--silk-text-secondary, var(--text-secondary));
    flex-shrink: 0;
  }

  .pl-sub-row {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--silk-text-secondary, var(--text-secondary));
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }

  .pl-a {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    outline: none;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pl-a:hover {
    color: var(--pl-accent-text);
    text-decoration: underline;
  }

  .pl-sep {
    opacity: 0.5;
  }

  .col-alb {
    min-width: 0;
    overflow: hidden;
  }

  .pl-alb-btn {
    border: none;
    background: transparent;
    padding: 0;
    max-width: 100%;
    text-align: left;
    font-size: 12.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
    outline: none;
  }

  .pl-alb-btn:hover {
    color: var(--pl-accent-text);
    text-decoration: underline;
  }

  .pl-alb-empty {
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .col-dur {
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .col-act {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .row-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--silk-text-muted, var(--text-muted));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    opacity: 0;
    transition: opacity 120ms ease, background-color 140ms var(--silk-ease, ease), color 140ms var(--silk-ease, ease);
  }

  .pl-row:hover .row-icon-btn,
  .pl-row:focus-within .row-icon-btn,
  .row-icon-btn.liked {
    opacity: 1;
  }

  .row-icon-btn:hover {
    background: rgba(255, 245, 242, 0.08);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .row-icon-btn.liked {
    color: var(--pl-accent);
  }

  .row-icon-btn.del:hover {
    color: #fb7185;
  }

  /* Focus-visible only (no sticky outline after mouse clicks) */
  .pl-row:focus:not(:focus-visible),
  .pl-item:focus:not(:focus-visible),
  .pl-folder-head:focus:not(:focus-visible),
  .pl-add-toggle:focus:not(:focus-visible),
  .pl-filter-pills button:focus:not(:focus-visible),
  .btn-hero-play:focus:not(:focus-visible),
  .btn-hero-ghost:focus:not(:focus-visible),
  .btn-sort-pill:focus:not(:focus-visible),
  .row-icon-btn:focus:not(:focus-visible),
  .col-num-btn:focus:not(:focus-visible),
  .pl-cover-btn:focus:not(:focus-visible),
  .pl-t:focus:not(:focus-visible),
  .pl-a:focus:not(:focus-visible),
  .pl-alb-btn:focus:not(:focus-visible) {
    outline: none;
    box-shadow: none;
  }

  .pl-row:focus-visible,
  .pl-item:focus-visible,
  .pl-folder-head:focus-visible,
  .pl-add-toggle:focus-visible,
  .pl-filter-pills button:focus-visible,
  .btn-hero-play:focus-visible,
  .btn-hero-ghost:focus-visible,
  .btn-sort-pill:focus-visible,
  .row-icon-btn:focus-visible,
  .col-num-btn:focus-visible {
    outline: none;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--pl-accent) 75%, white);
  }

  @media (max-width: 900px) {
    .playlists-view {
      grid-template-columns: 1fr;
    }

    .pl-sidebar {
      border-right: none;
      border-bottom: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
      max-height: 280px;
      padding-bottom: 16px;
    }

    .pl-table-head,
    .pl-row {
      grid-template-columns: 32px minmax(0, 1fr) 50px 76px;
    }

    .col-alb,
    .col-alb-head {
      display: none;
    }
  }
</style>
