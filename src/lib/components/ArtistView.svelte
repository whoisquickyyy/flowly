<script lang="ts">
  import {
    ArrowLeft,
    Play,
    Shuffle,
    Heart,
    ExternalLink,
    Disc3,
    Headphones,
    Radio,
    Check,
    MoreHorizontal,
    UserPlus,
    Search,
  } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import AiBadge from './AiBadge.svelte';
  import AlbumPage from './AlbumPage.svelte';
  import ArtistLinks from './ArtistLinks.svelte';
  import SilkContextMenu from './SilkContextMenu.svelte';
  import { splitTrackTitle } from '../trackTitle';
  import {
    extractCoverPalette,
    normalizeAccentHex,
    getOnAccentColor,
    getAccentTextColor,
    type CoverPalette,
  } from '../colorExtract';
  import { behavior } from '../behavior.svelte';
  import { ensureAiTracks, isAiArtistByTracks, isAiTrack } from '../aiTag.svelte';
  import * as api from '../api';
  import type { ArtistRelease, ArtistYandexInfo, GroupedSearchResult, Playlist, RecapArtistStat, SourceKind, Track } from '../types';

  interface Props {
    artistName: string;
    initialAlbum?: string | null;
    currentTrackId: string | null;
    isPlaying?: boolean;
    likedIds: Set<string>;
    enabledSources?: SourceKind[];
    localPlaylists?: Playlist[];
    audioProxyPort?: number;
    onBack: () => void;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onToggleLike: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onPlayNext?: (track: Track) => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
    onStartWave?: (seed: string) => void;
  }

  let {
    artistName,
    initialAlbum = null,
    currentTrackId,
    isPlaying = true,
    likedIds,
    enabledSources = ['yandex', 'soundcloud'],
    localPlaylists = [],
    audioProxyPort = 0,
    onBack,
    onPlayTrack,
    onToggleLike,
    onOpenArtist = () => {},
    onPlayNext,
    onAddToPlaylist,
    onStartWave,
  }: Props = $props();

  type ArtistTab = 'overview' | 'tracks' | 'albums' | 'singles' | 'similar';

  let groups = $state<GroupedSearchResult[]>([]);
  let loading = $state(true);
  let yandexInfo = $state<ArtistYandexInfo | null>(null);
  let activeTab = $state<ArtistTab>('overview');
  let loadingReleaseId = $state<string | null>(null);

  let openedAlbum = $state<ArtistRelease | null>(null);
  let openedAlbumTracks = $state<Track[]>([]);
  let openedAlbumLoading = $state(false);

  async function playRelease(rel: ArtistRelease) {
    if (loadingReleaseId === rel.id) return;
    loadingReleaseId = rel.id;
    try {
      const tracks = await api.getYandexAlbumTracks(rel.id);
      if (tracks.length > 0) {
        onPlayTrack(tracks[0], tracks, 'От артиста');
      }
    } catch (e) {
      console.error('Ошибка загрузки релиза:', e);
    } finally {
      loadingReleaseId = null;
    }
  }

  async function openAlbumDrawer(rel: ArtistRelease) {
    openedAlbum = rel;
    openedAlbumTracks = [];
    openedAlbumLoading = true;
    try {
      openedAlbumTracks = await api.getYandexAlbumTracks(rel.id);
    } catch (e) {
      console.error('Ошибка загрузки альбома:', e);
    } finally {
      openedAlbumLoading = false;
    }
  }

  // Ключ артиста: основной артист до «,» и «&», lowercase, ё→е — для отсечения
  // чужих треков из поисковой выдачи (поиск по имени матчит всё подряд)
  function artistKey(v: string): string {
    return v
      .split(/[,&]/)[0]
      .trim()
      .toLowerCase()
      .replace(/ё/g, 'е');
  }

  const allTracks = $derived.by(() => {
    const q = artistKey(artistName);
    const seen = new Set<string>();
    const merged: Track[] = [];
    const pushIfNew = (t: Track) => {
      if (!enabledSources.includes(t.source)) return;
      if (seen.has(t.id)) return;
      seen.add(t.id);
      merged.push(t);
    };

    for (const t of yandexInfo?.allTracks ?? []) pushIfNew(t);
    for (const t of yandexInfo?.popularTracks ?? []) pushIfNew(t);
    for (const g of groups) {
      for (const t of g.tracks) {
        const k = artistKey(t.artist);
        const fullArtist = t.artist.toLowerCase().replace(/ё/g, 'е');
        const matches =
          k === q || (q.length >= 3 && (k.includes(q) || q.includes(k) || fullArtist.includes(q)));
        if (matches) pushIfNew(t);
      }
    }
    return merged;
  });
  const popularTracks = $derived(
    yandexInfo?.popularTracks && yandexInfo.popularTracks.length > 0
      ? yandexInfo.popularTracks.filter((t) => enabledSources.includes(t.source))
      : allTracks
  );
  const albums = $derived(yandexInfo?.albums ?? []);
  const singles = $derived(yandexInfo?.singles ?? []);
  const similarArtists = $derived(yandexInfo?.similarArtists ?? []);
  const genres = $derived(yandexInfo?.genres ?? []);
  const heroArt = $derived(yandexInfo?.artwork ?? allTracks[0]?.artwork ?? null);
  // Артист считается ИИ, если ≥5% его проверенных треков помечены как ИИ (порог Slopless)
  const artistIsAi = $derived(isAiArtistByTracks(allTracks));

  const DEFAULT_ARTIST_PALETTE: CoverPalette = {
    primary: '#ffb1a3',
    secondary: '#a855f7',
    tertiary: '#3b82f6',
    quaternary: '#ec4899',
    quinary: '#10b981',
  };
  let artistPalette = $state<CoverPalette>(DEFAULT_ARTIST_PALETTE);
  let lastArtistPaletteArt = '';
  $effect(() => {
    const art = heroArt;
    if (!art) {
      artistPalette = DEFAULT_ARTIST_PALETTE;
      lastArtistPaletteArt = '';
      return;
    }
    if (art === lastArtistPaletteArt) return;
    lastArtistPaletteArt = art;
    let cancelled = false;
    void extractCoverPalette(art, '#ffb1a3', audioProxyPort).then((res) => {
      if (!cancelled) artistPalette = res;
    });
    return () => {
      cancelled = true;
    };
  });
  const artistAccent = $derived(normalizeAccentHex(artistPalette.primary || '#ffb1a3'));
  const artistOnAccent = $derived(getOnAccentColor(artistAccent));
  const artistAccentText = $derived(getAccentTextColor(artistAccent));

  // Подписка на артиста (локальное сохранение в коллекции)
  let followedArtists = $state<string[]>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_followed_artists') : null;
        return raw ? (JSON.parse(raw) as string[]) : [];
      } catch {
        return [];
      }
    })(),
  );
  const isFollowed = $derived(
    followedArtists.some((n) => artistKey(n) === artistKey(yandexInfo?.name || artistName)),
  );
  function toggleFollowArtist() {
    const targetName = yandexInfo?.name || artistName;
    const key = artistKey(targetName);
    const next = isFollowed
      ? followedArtists.filter((n) => artistKey(n) !== key)
      : [...followedArtists, targetName];
    followedArtists = next;
    try {
      localStorage.setItem('flowly_followed_artists', JSON.stringify(next));
    } catch {}
  }

  // Личная статистика прослушивания из RecapStore (реальные данные)
  let personalStat = $state<RecapArtistStat | null>(null);
  $effect(() => {
    const targetKey = artistKey(artistName);
    if (!targetKey) {
      personalStat = null;
      return;
    }
    let cancelled = false;
    void api
      .getListeningRecap('all')
      .then((recap) => {
        if (cancelled) return;
        const hit = recap.topArtists.find((a) => artistKey(a.name) === targetKey) ?? null;
        personalStat = hit;
      })
      .catch(() => {
        if (!cancelled) personalStat = null;
      });
    return () => {
      cancelled = true;
    };
  });

  const likedInArtistCount = $derived(
    allTracks.reduce((acc, t) => acc + (likedIds.has(t.id) ? 1 : 0), 0),
  );

  const GENRE_LABELS: Record<string, string> = {
    rusrap: 'Русский рэп',
    rap: 'Рэп',
    ruspop: 'Русская поп-музыка',
    pop: 'Поп',
    hyperpopgenre: 'Гиперпоп',
    hyperpop: 'Гиперпоп',
    electronic: 'Электроника',
    electronics: 'Электроника',
    rusrock: 'Русский рок',
    rock: 'Рок',
    indie: 'Инди',
    alternative: 'Альтернатива',
    metal: 'Метал',
    rnb: 'R&B',
    hiphop: 'Хип-хоп',
    phonk: 'Фонк',
    dance: 'Танцевальная',
    folk: 'Фолк',
    jazz: 'Джаз',
    classical: 'Классика',
    soundtrack: 'Саундтреки',
    films: 'Саундтреки',
    lounge: 'Лаунж',
    ambient: 'Эмбиент',
    punk: 'Панк',
    all: 'Разное',
  };

  function formatGenre(g: string): string {
    const k = g.trim().toLowerCase();
    return GENRE_LABELS[k] ?? (g.charAt(0).toUpperCase() + g.slice(1));
  }

  function formatReleaseMeta(year: number | null | undefined, releaseType: string | null | undefined, trackCount?: number | null): string {
    const parts: string[] = [];
    if (releaseType) parts.push(formatReleaseType(releaseType));
    if (year && year > 0) parts.push(String(year));
    if (trackCount && trackCount > 0) parts.push(`${trackCount} тр.`);
    return parts.join(' · ');
  }

  // Совместные треки (фиты) — разнообразная подборка по разным соавторам и названиям
  const collabTracks = $derived.by(() => {
    const raw = allTracks.filter((t) => /[,&]/.test(t.artist));
    const seen = new Set<string>();
    const out: Track[] = [];
    for (const t of raw) {
      const key = `${splitTrackTitle(t).title.toLowerCase()}::${t.artist.toLowerCase()}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(t);
    }
    return out;
  });

  // Поиск и сортировка во вкладке «Треки»
  let trackQuery = $state('');
  let trackSort = $state<'default' | 'title' | 'album' | 'duration'>('default');
  const filteredArtistTracks = $derived.by(() => {
    const q = trackQuery.trim().toLowerCase();
    const base = q
      ? allTracks.filter(
          (t) =>
            t.title.toLowerCase().includes(q) ||
            t.artist.toLowerCase().includes(q) ||
            (t.album && t.album.toLowerCase().includes(q)),
        )
      : allTracks;
    if (trackSort === 'title') {
      return [...base].sort((a, b) => a.title.localeCompare(b.title, 'ru'));
    }
    if (trackSort === 'album') {
      return [...base].sort((a, b) => (a.album || '').localeCompare(b.album || '', 'ru'));
    }
    if (trackSort === 'duration') {
      return [...base].sort((a, b) => (b.duration || 0) - (a.duration || 0));
    }
    return base;
  });

  // Дискография с фильтром
  let discogFilter = $state<'all' | 'albums' | 'singles'>('all');
  const filteredDiscography = $derived.by(() => {
    if (discogFilter === 'albums') return albums;
    if (discogFilter === 'singles') return singles;
    return [...albums, ...singles];
  });

  // Контекстное меню трека
  let ctxMenuOpen = $state(false);
  let ctxMenuTrack = $state<Track | null>(null);
  let ctxMenuAnchor = $state<HTMLElement | null>(null);
  let ctxCopied = $state(false);
  function openTrackCtxMenu(tr: Track, el: HTMLElement | null) {
    ctxMenuTrack = tr;
    ctxMenuAnchor = el;
    ctxMenuOpen = true;
    ctxCopied = false;
  }
  function copyArtistTrackLink(tr: Track) {
    navigator.clipboard?.writeText(`${tr.artist} — ${tr.title}\n${tr.externalUrl}`).catch(() => {});
    ctxCopied = true;
    setTimeout(() => (ctxCopied = false), 1500);
  }

  function formatMinutes(sec: number): string {
    const mins = Math.max(1, Math.round(sec / 60));
    if (mins < 60) return `${mins} мин`;
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return m > 0 ? `${h} ч ${m} мин` : `${h} ч`;
  }

  let showAllTracks = $state(false);
  let visibleTrackLimit = $state(90);
  const renderedArtistTracks = $derived(filteredArtistTracks.slice(0, visibleTrackLimit));

  function observeArtistTracks(node: HTMLElement) {
    let rafId = 0;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && filteredArtistTracks.length > visibleTrackLimit) {
          visibleTrackLimit += 90;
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

  // Колесо над лентой листает только её вбок (как ленты в Трендах)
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

  $effect(() => {
    if (!behavior.aiLabels) return;
    ensureAiTracks(popularTracks.slice(0, 40).map((t) => t.id));
    if (activeTab === 'tracks') {
      ensureAiTracks(allTracks.slice(0, 120).map((t) => t.id));
    }
  });

  let lastOpenedInitial = '';
  $effect(() => {
    const target = initialAlbum?.trim().toLowerCase();
    if (!target || !yandexInfo || lastOpenedInitial === `${artistName}::${target}`) return;
    const pool: ArtistRelease[] = [
      ...(yandexInfo.albums ?? []),
      ...(yandexInfo.singles ?? []),
      ...(yandexInfo.latestRelease ? [yandexInfo.latestRelease] : []),
    ];
    const match =
      pool.find((r) => r.title.trim().toLowerCase() === target) ??
      pool.find((r) => r.title.trim().toLowerCase().includes(target) || target.includes(r.title.trim().toLowerCase()));
    if (match) {
      lastOpenedInitial = `${artistName}::${target}`;
      void openAlbumDrawer(match);
    }
  });

  function openAlbumByTitle(title: string) {
    const target = title.trim().toLowerCase();
    if (!target || !yandexInfo) return;
    const pool: ArtistRelease[] = [
      ...(yandexInfo.albums ?? []),
      ...(yandexInfo.singles ?? []),
      ...(yandexInfo.latestRelease ? [yandexInfo.latestRelease] : []),
    ];
    const match =
      pool.find((r) => r.title.trim().toLowerCase() === target) ??
      pool.find((r) => r.title.trim().toLowerCase().includes(target));
    if (match) void openAlbumDrawer(match);
  }

  $effect(() => {
    const query = artistName.trim();
    if (!query) return;
    let cancelled = false;
    loading = true;
    yandexInfo = null;
    activeTab = 'overview';
    visibleTrackLimit = 90;
    openedAlbum = null;
    openedAlbumTracks = [];

    api
      .getArtistYandexInfo(query)
      .then((info) => {
        if (!cancelled) yandexInfo = info;
      })
      .catch(() => {});

    api
      .searchGrouped(query, null)
      .then((res) => {
        if (!cancelled) groups = res;
      })
      .finally(() => {
        if (!cancelled) loading = false;
      });

    return () => {
      cancelled = true;
    };
  });

  function formatListeners(count: number): string {
    return `${new Intl.NumberFormat('ru-RU').format(count)} слушателей за месяц`;
  }

  function formatReleaseType(t: string | null): string {
    switch (t?.toLowerCase()) {
      case 'single':
        return 'Сингл';
      case 'album':
        return 'Альбом';
      case 'ep':
        return 'EP';
      case 'podcast':
        return 'Подкаст';
      default:
        return 'Релиз';
    }
  }

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

{#if openedAlbum}
  {@const otherArtistReleases = [...(yandexInfo?.albums ?? []), ...(yandexInfo?.singles ?? [])]
    .filter((r) => r.id !== openedAlbum?.id && r.title !== openedAlbum?.title)
    .slice(0, 8)}
  <AlbumPage
    title={openedAlbum.title}
    artist={openedAlbumTracks[0]?.artist || artistName}
    artistAvatar={heroArt ?? null}
    artistMonthlyListeners={yandexInfo?.monthlyListeners ?? null}
    artwork={openedAlbum.artwork || openedAlbumTracks[0]?.artwork || ''}
    releaseType={openedAlbum.releaseType}
    year={openedAlbum.year}
    externalUrl={openedAlbum.externalUrl}
    tracks={openedAlbumTracks}
    otherReleases={otherArtistReleases}
    loading={openedAlbumLoading}
    {currentTrackId}
    {isPlaying}
    {likedIds}
    {localPlaylists}
    {audioProxyPort}
    onBack={() => (openedAlbum = null)}
    onOpenOtherRelease={(rel) => {
      const match = [...(yandexInfo?.albums ?? []), ...(yandexInfo?.singles ?? [])].find((r) => r.id === rel.id);
      if (match) void openAlbumDrawer(match);
    }}
    {onPlayTrack}
    {onToggleLike}
    {onOpenArtist}
    {onPlayNext}
    {onAddToPlaylist}
  />
{:else}
<section
  class="artist-view tab-enter"
  style="
    --artist-accent: {artistAccent};
    --artist-on-accent: {artistOnAccent};
    --artist-accent-text: {artistAccentText};
    --artist-amb-1: {artistPalette.primary};
    --artist-amb-2: {artistPalette.secondary};
    --artist-amb-3: {artistPalette.tertiary};
  "
>
  <div class="artist-atmo" aria-hidden="true"></div>

  <div class="artist-shell">
    <div class="artist-top">
      <button type="button" class="back-btn" onclick={onBack}>
        <ArrowLeft size={15} />
        <span>Назад</span>
      </button>
    </div>

    <header class="artist-hero">
      <div class="hero-art-wrap">
        {#if heroArt}
          <img class="hero-art" src={heroArt} alt={artistName} decoding="async" />
        {:else}
          <div class="hero-art placeholder"><Disc3 size={44} /></div>
        {/if}
      </div>

      <div class="hero-info">
        <div class="hero-tags-row">
          <span class="hero-eyebrow">Исполнитель</span>
          {#each genres as g (g)}
            <span class="hero-genre">{formatGenre(g)}</span>
          {/each}
          <AiBadge show={behavior.aiLabels && artistIsAi} />
        </div>
        <h1 class="artist-name">{yandexInfo?.name || artistName}</h1>
        {#if yandexInfo?.monthlyListeners != null}
          <div class="hero-listeners">
            <Headphones size={13} />
            <span>{formatListeners(yandexInfo.monthlyListeners)}</span>
          </div>
        {/if}

        <div class="hero-actions">
          <button
            type="button"
            class="btn-play-all"
            disabled={popularTracks.length === 0}
            onclick={() => popularTracks[0] && onPlayTrack(popularTracks[0], popularTracks, 'От артиста')}
          >
            <Play size={14} fill="currentColor" />
            <span>Слушать</span>
          </button>
          <button
            type="button"
            class="btn-glass"
            disabled={popularTracks.length === 0}
            onclick={() => {
              if (popularTracks[0]) onPlayTrack(popularTracks[0], popularTracks, 'От артиста', 'shuffle');
            }}
          >
            <Shuffle size={14} />
            <span>Перемешать</span>
          </button>
          {#if yandexInfo?.id && onStartWave}
            <button
              type="button"
              class="btn-glass"
              onclick={() => yandexInfo && onStartWave(`artist:${yandexInfo.id}`)}
              title="Запустить Мою волну по этому артисту"
            >
              <Radio size={14} />
              <span>Волна по артисту</span>
            </button>
          {/if}
          <button
            type="button"
            class="btn-glass"
            class:active={isFollowed}
            onclick={toggleFollowArtist}
            title="Локальная закладка исполнителя"
          >
            {#if isFollowed}
              <Check size={14} />
              <span>В закладках</span>
            {:else}
              <UserPlus size={14} />
              <span>В закладки</span>
            {/if}
          </button>
          {#if yandexInfo?.externalUrl}
            <button
              type="button"
              class="btn-icon-circle"
              onclick={() => yandexInfo && api.openExternalUrl(yandexInfo.externalUrl)}
              title="Открыть в Яндекс Музыке"
              aria-label="Открыть в Яндекс Музыке"
            >
              <ExternalLink size={14} />
            </button>
          {/if}
        </div>
      </div>
    </header>

    <div class="artist-tabs">
      <button type="button" class="a-tab" class:active={activeTab === 'overview'} onclick={() => (activeTab = 'overview')}>
        Обзор
      </button>
      {#if allTracks.length > 0}
        <button type="button" class="a-tab" class:active={activeTab === 'tracks'} onclick={() => (activeTab = 'tracks')}>
          Треки ({allTracks.length})
        </button>
      {/if}
      {#if albums.length > 0}
        <button type="button" class="a-tab" class:active={activeTab === 'albums'} onclick={() => (activeTab = 'albums')}>
          Альбомы ({albums.length})
        </button>
      {/if}
      {#if singles.length > 0}
        <button type="button" class="a-tab" class:active={activeTab === 'singles'} onclick={() => (activeTab = 'singles')}>
          Синглы и EP ({singles.length})
        </button>
      {/if}
      {#if similarArtists.length > 0}
        <button type="button" class="a-tab" class:active={activeTab === 'similar'} onclick={() => (activeTab = 'similar')}>
          Похожие ({similarArtists.length})
        </button>
      {/if}
    </div>

    {#if activeTab === 'overview'}
      {@const hasAside = Boolean(yandexInfo?.latestRelease || personalStat || likedInArtistCount > 0 || genres.length > 0)}
      <div class="artist-body-grid" class:with-aside={hasAside}>
        <div class="artist-main-col">
          <!-- Популярные треки -->
          <section class="section-block">
            <div class="sec-head">
              <h2>Популярные треки</h2>
              {#if popularTracks.length > 8}
                <button type="button" class="sec-more" onclick={() => (showAllTracks = !showAllTracks)}>
                  {showAllTracks ? 'Свернуть' : `Все (${popularTracks.length})`}
                </button>
              {/if}
            </div>
            {#if loading && popularTracks.length === 0}
              <div class="state-msg">Загружаем треки...</div>
            {:else if popularTracks.length === 0}
              <div class="state-msg">Треки артиста не найдены.</div>
            {:else}
              {@const showcase = showAllTracks ? popularTracks : popularTracks.slice(0, 8)}
              <div class="artist-tracklist">
                {#each showcase as tr, idx (tr.id)}
                  {@const active = currentTrackId === tr.id}
                  {@const liked = likedIds.has(tr.id)}
                  {@const parts = splitTrackTitle(tr)}
                  <div
                    class="ar-track-row"
                    class:active
                    role="button"
                    tabindex="0"
                    onclick={() => onPlayTrack(tr, showcase, 'От артиста')}
                    onkeydown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        onPlayTrack(tr, showcase, 'От артиста');
                      }
                    }}
                  >
                    <div class="ar-num">
                      {#if active}
                        <div class="ar-eq" class:paused={!isPlaying} aria-hidden="true"><i></i><i></i><i></i></div>
                      {:else}
                        <span>{idx + 1}</span>
                      {/if}
                    </div>
                    <img class="ar-art" src={tr.artwork} alt={tr.title} loading="lazy" decoding="async" />
                    <div class="ar-main">
                      <div class="ar-title-line">
                        <span class="ar-title">{parts.title}</span>
                        {#if parts.version}<span class="ar-version">({parts.version})</span>{/if}
                        {#if tr.explicit}<span class="ar-explicit" title="Explicit">E</span>{/if}
                        <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
                      </div>
                      <div class="ar-sub">
                        <ArtistLinks artist={tr.artist} {onOpenArtist} className="ar-link" />
                        {#if tr.album}
                          <span class="ar-dot">·</span>
                          <button type="button" class="ar-link" onclick={(e) => { e.stopPropagation(); openAlbumByTitle(tr.album); }}>
                            {tr.album}
                          </button>
                        {/if}
                      </div>
                    </div>
                    <div class="ar-dur">{formatDuration(tr.duration)}</div>
                    <div class="ar-actions">
                      <button
                        type="button"
                        class="ar-icon-btn"
                        class:liked
                        onclick={(e) => { e.stopPropagation(); onToggleLike(tr); }}
                        aria-label="Нравится"
                      >
                        <Heart size={14} fill={liked ? 'currentColor' : 'none'} />
                      </button>
                      <button
                        type="button"
                        class="ar-icon-btn"
                        onclick={(e) => { e.stopPropagation(); openTrackCtxMenu(tr, e.currentTarget as HTMLElement); }}
                        aria-label="Ещё"
                      >
                        <MoreHorizontal size={15} />
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </section>

          <!-- Дискография с фильтрами -->
          {#if albums.length > 0 || singles.length > 0}
            <section class="section-block">
              <div class="sec-head">
                <h2>Дискография</h2>
                <div class="discog-filters">
                  <button type="button" class="d-pill" class:active={discogFilter === 'all'} onclick={() => (discogFilter = 'all')}>
                    Все ({albums.length + singles.length})
                  </button>
                  {#if albums.length > 0}
                    <button type="button" class="d-pill" class:active={discogFilter === 'albums'} onclick={() => (discogFilter = 'albums')}>
                      Альбомы ({albums.length})
                    </button>
                  {/if}
                  {#if singles.length > 0}
                    <button type="button" class="d-pill" class:active={discogFilter === 'singles'} onclick={() => (discogFilter = 'singles')}>
                      Синглы и EP ({singles.length})
                    </button>
                  {/if}
                </div>
              </div>
              <div class="ribbon" use:hscroll>
                {#each filteredDiscography.slice(0, 16) as rel (rel.id)}
                  <div class="release-card">
                    <div class="rc-cover-wrap">
                      <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(rel)}>
                        <img src={rel.artwork} alt={rel.title} loading="lazy" decoding="async" />
                      </button>
                      <button type="button" class="rc-play" onclick={() => playRelease(rel)} aria-label={`Слушать ${rel.title}`}>
                        <Play size={15} fill="currentColor" />
                      </button>
                    </div>
                    <button type="button" class="rc-title" onclick={() => openAlbumDrawer(rel)}>{rel.title}</button>
                    <div class="rc-sub">
                      {formatReleaseMeta(rel.year, rel.releaseType)}
                    </div>
                  </div>
                {/each}
              </div>
            </section>
          {/if}

          <!-- Совместные треки -->
          {#if collabTracks.length > 0}
            <section class="section-block">
              <div class="sec-head">
                <h2>Совместные треки</h2>
              </div>
              <div class="ribbon" use:hscroll>
                {#each collabTracks.slice(0, 12) as tr (tr.id)}
                  {@const parts = splitTrackTitle(tr)}
                  <div class="release-card">
                    <div class="rc-cover-wrap">
                      <button type="button" class="rc-open-area" onclick={() => onPlayTrack(tr, collabTracks, 'Совместные треки')}>
                        <img src={tr.artwork} alt={tr.title} loading="lazy" decoding="async" />
                      </button>
                      <button type="button" class="rc-play" onclick={() => onPlayTrack(tr, collabTracks, 'Совместные треки')} aria-label={`Слушать ${tr.title}`}>
                        <Play size={15} fill="currentColor" />
                      </button>
                    </div>
                    <button type="button" class="rc-title" onclick={() => onPlayTrack(tr, collabTracks, 'Совместные треки')}>
                      {parts.title}
                    </button>
                    <div class="rc-sub">
                      <ArtistLinks artist={tr.artist} {onOpenArtist} className="ar-link" />
                    </div>
                  </div>
                {/each}
              </div>
            </section>
          {/if}

          <!-- Похожие исполнители -->
          {#if similarArtists.length > 0}
            <section class="section-block">
              <div class="sec-head">
                <h2>Похожие исполнители</h2>
              </div>
              <div class="ribbon" use:hscroll>
                {#each similarArtists as sim (sim.id)}
                  <button type="button" class="similar-card" onclick={() => onOpenArtist(sim.name)}>
                    {#if sim.artwork}
                      <img src={sim.artwork} alt={sim.name} loading="lazy" decoding="async" />
                    {:else}
                      <div class="sim-placeholder"><Disc3 size={28} /></div>
                    {/if}
                    <span>{sim.name}</span>
                  </button>
                {/each}
              </div>
            </section>
          {/if}
        </div>

        {#if hasAside}
          <aside class="artist-aside">
            {#if yandexInfo?.latestRelease}
              {@const rel = yandexInfo.latestRelease}
              <div class="aside-card">
                <div class="aside-heading">Последний релиз</div>
                <div class="aside-latest">
                  <button type="button" class="aside-rel-art-btn" onclick={() => openAlbumDrawer(rel)}>
                    <img src={rel.artwork} alt={rel.title} loading="lazy" decoding="async" />
                  </button>
                  <div class="aside-rel-info">
                    <button type="button" class="aside-rel-title" onclick={() => openAlbumDrawer(rel)}>{rel.title}</button>
                    <div class="aside-rel-sub">
                      {formatReleaseMeta(rel.year, rel.releaseType, rel.trackCount)}
                    </div>
                    <button
                      type="button"
                      class="btn-latest-play"
                      disabled={loadingReleaseId === rel.id}
                      onclick={() => playRelease(rel)}
                    >
                      <Play size={12} fill="currentColor" />
                      <span>{loadingReleaseId === rel.id ? 'Загрузка...' : 'Слушать'}</span>
                    </button>
                  </div>
                </div>
              </div>
            {/if}

            {#if personalStat || likedInArtistCount > 0}
              <div class="aside-card">
                <div class="aside-heading">Ваша статистика</div>
                <dl class="artist-facts">
                  {#if personalStat}
                    <div class="fact-row">
                      <dt>Прослушиваний</dt>
                      <dd>{personalStat.plays}</dd>
                    </div>
                    <div class="fact-row">
                      <dt>Время</dt>
                      <dd>{formatMinutes(personalStat.totalSec)}</dd>
                    </div>
                  {/if}
                  {#if likedInArtistCount > 0}
                    <div class="fact-row">
                      <dt>Любимых треков</dt>
                      <dd>{likedInArtistCount}</dd>
                    </div>
                  {/if}
                </dl>
              </div>
            {/if}

            {#if genres.length > 0 || albums.length > 0 || singles.length > 0}
              <div class="aside-card">
                <div class="aside-heading">О музыканте</div>
                <dl class="artist-facts">
                  {#if genres.length > 0}
                    <div class="fact-row">
                      <dt>Жанры</dt>
                      <dd>{genres.map(formatGenre).join(', ')}</dd>
                    </div>
                  {/if}
                  {#if albums.length > 0}
                    <div class="fact-row">
                      <dt>Альбомы</dt>
                      <dd>{albums.length}</dd>
                    </div>
                  {/if}
                  {#if singles.length > 0}
                    <div class="fact-row">
                      <dt>Синглы и EP</dt>
                      <dd>{singles.length}</dd>
                    </div>
                  {/if}
                </dl>
              </div>
            {/if}
          </aside>
        {/if}
      </div>
    {:else if activeTab === 'tracks'}
      <div class="section-block">
        <div class="sec-head">
          <h2>Все треки ({filteredArtistTracks.length})</h2>
          <div class="tracks-sub-controls">
            <div class="sub-search-box">
              <Search size={13} />
              <input
                type="text"
                bind:value={trackQuery}
                placeholder="Поиск по трекам..."
              />
            </div>
            <button
              type="button"
              class="d-pill"
              class:active={trackSort !== 'default'}
              onclick={() => {
                trackSort =
                  trackSort === 'default'
                    ? 'title'
                    : trackSort === 'title'
                      ? 'album'
                      : trackSort === 'album'
                        ? 'duration'
                        : 'default';
              }}
            >
              {trackSort === 'default'
                ? 'Порядок'
                : trackSort === 'title'
                  ? 'А–Я'
                  : trackSort === 'album'
                    ? 'Альбом'
                    : 'Длительность'}
            </button>
          </div>
        </div>
        {#if loading && allTracks.length === 0}
          <div class="state-msg">Загружаем треки...</div>
        {:else if filteredArtistTracks.length === 0}
          <div class="state-msg">Треки не найдены.</div>
        {:else}
          <div class="artist-tracklist">
            {#each renderedArtistTracks as tr, idx (tr.id)}
              {@const active = currentTrackId === tr.id}
              {@const liked = likedIds.has(tr.id)}
              {@const parts = splitTrackTitle(tr)}
              <div
                class="ar-track-row"
                class:active
                role="button"
                tabindex="0"
                onclick={() => onPlayTrack(tr, filteredArtistTracks, 'От артиста')}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onPlayTrack(tr, filteredArtistTracks, 'От артиста');
                  }
                }}
              >
                <div class="ar-num">
                  {#if active}
                    <div class="ar-eq" class:paused={!isPlaying} aria-hidden="true"><i></i><i></i><i></i></div>
                  {:else}
                    <span>{idx + 1}</span>
                  {/if}
                </div>
                <img class="ar-art" src={tr.artwork} alt={tr.title} loading="lazy" decoding="async" />
                <div class="ar-main">
                  <div class="ar-title-line">
                    <span class="ar-title">{parts.title}</span>
                    {#if parts.version}<span class="ar-version">({parts.version})</span>{/if}
                    {#if tr.explicit}<span class="ar-explicit" title="Explicit">E</span>{/if}
                    <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
                  </div>
                  <div class="ar-sub">
                    <ArtistLinks artist={tr.artist} {onOpenArtist} className="ar-link" />
                    {#if tr.album}
                      <span class="ar-dot">·</span>
                      <button type="button" class="ar-link" onclick={(e) => { e.stopPropagation(); openAlbumByTitle(tr.album); }}>
                        {tr.album}
                      </button>
                    {/if}
                  </div>
                </div>
                <div class="ar-dur">{formatDuration(tr.duration)}</div>
                <div class="ar-actions">
                  <button
                    type="button"
                    class="ar-icon-btn"
                    class:liked
                    onclick={(e) => { e.stopPropagation(); onToggleLike(tr); }}
                    aria-label="Нравится"
                  >
                    <Heart size={14} fill={liked ? 'currentColor' : 'none'} />
                  </button>
                  <button
                    type="button"
                    class="ar-icon-btn"
                    onclick={(e) => { e.stopPropagation(); openTrackCtxMenu(tr, e.currentTarget as HTMLElement); }}
                    aria-label="Ещё"
                  >
                    <MoreHorizontal size={15} />
                  </button>
                </div>
              </div>
            {/each}
          </div>
          {#if filteredArtistTracks.length > visibleTrackLimit}
            <div class="load-more-wrap" use:observeArtistTracks>
              <button type="button" class="sec-more" onclick={() => (visibleTrackLimit += 90)}>
                Показать ещё ({filteredArtistTracks.length - visibleTrackLimit})
              </button>
            </div>
          {/if}
        {/if}
      </div>
    {:else if activeTab === 'albums'}
      <div class="releases-grid">
        {#each albums as alb (alb.id)}
          <div class="release-card">
            <div class="rc-cover-wrap">
              <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(alb)}>
                <img src={alb.artwork} alt={alb.title} loading="lazy" decoding="async" />
              </button>
              <button type="button" class="rc-play" onclick={() => playRelease(alb)} aria-label={`Слушать ${alb.title}`}>
                <Play size={16} fill="currentColor" />
              </button>
            </div>
            <button type="button" class="rc-title" onclick={() => openAlbumDrawer(alb)}>{alb.title}</button>
            <div class="rc-sub">
              {alb.year ?? formatReleaseType(alb.releaseType)}{#if alb.trackCount} · {alb.trackCount} тр.{/if}
            </div>
          </div>
        {/each}
      </div>
    {:else if activeTab === 'singles'}
      <div class="releases-grid">
        {#each singles as sng (sng.id)}
          <div class="release-card">
            <div class="rc-cover-wrap">
              <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(sng)}>
                <img src={sng.artwork} alt={sng.title} loading="lazy" decoding="async" />
              </button>
              <button type="button" class="rc-play" onclick={() => playRelease(sng)} aria-label={`Слушать ${sng.title}`}>
                <Play size={16} fill="currentColor" />
              </button>
            </div>
            <button type="button" class="rc-title" onclick={() => openAlbumDrawer(sng)}>{sng.title}</button>
            <div class="rc-sub">{sng.year ?? ''} · {formatReleaseType(sng.releaseType)}</div>
          </div>
        {/each}
      </div>
    {:else if activeTab === 'similar'}
      <div class="similar-grid">
        {#each similarArtists as sim (sim.id)}
          <button type="button" class="similar-card" onclick={() => onOpenArtist(sim.name)}>
            {#if sim.artwork}
              <img src={sim.artwork} alt={sim.name} loading="lazy" decoding="async" />
            {:else}
              <div class="sim-placeholder"><Disc3 size={28} /></div>
            {/if}
            <span>{sim.name}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</section>
{/if}

{#if ctxMenuOpen && ctxMenuTrack}
  <SilkContextMenu
    open={ctxMenuOpen}
    track={ctxMenuTrack}
    anchorEl={ctxMenuAnchor}
    {localPlaylists}
    copied={ctxCopied}
    onClose={() => (ctxMenuOpen = false)}
    onPlayNext={onPlayNext}
    onCopyLink={() => ctxMenuTrack && copyArtistTrackLink(ctxMenuTrack)}
    onOpenExternal={() => ctxMenuTrack && api.openExternalUrl(ctxMenuTrack.externalUrl)}
    {onAddToPlaylist}
  />
{/if}

<style>
  .artist-view {
    position: relative;
    padding: 20px 32px 104px;
    min-height: 100%;
    overflow-x: clip;
  }

  .artist-atmo {
    position: absolute;
    inset: -40px -20px auto -20px;
    height: 460px;
    pointer-events: none;
    z-index: 0;
    background:
      radial-gradient(ellipse 68% 72% at 18% 22%, color-mix(in srgb, var(--artist-amb-1) 34%, transparent), transparent 72%),
      radial-gradient(ellipse 56% 68% at 62% 14%, color-mix(in srgb, var(--artist-amb-2) 22%, transparent), transparent 70%),
      radial-gradient(ellipse 52% 60% at 88% 36%, color-mix(in srgb, var(--artist-amb-3) 16%, transparent), transparent 72%);
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
  }

  .artist-shell {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 1220px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }

  .artist-top {
    display: flex;
    align-items: center;
  }

  .back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 999px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: var(--silk-glass-pill, rgba(255, 245, 242, 0.05));
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    outline: none;
    transition: background-color 160ms var(--silk-ease, ease), color 160ms var(--silk-ease, ease);
  }

  .back-btn:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .artist-hero {
    display: flex;
    align-items: flex-end;
    gap: 28px;
    flex-wrap: wrap;
  }

  .hero-art-wrap {
    flex-shrink: 0;
    width: clamp(164px, 15.5vw, 214px);
    aspect-ratio: 1;
    border-radius: 50%;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid color-mix(in srgb, var(--artist-accent) 26%, rgba(255, 240, 236, 0.14));
    box-shadow:
      0 24px 56px rgba(0, 0, 0, 0.5),
      0 0 42px -12px color-mix(in srgb, var(--artist-accent) 34%, transparent);
  }

  .hero-art {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .hero-art.placeholder {
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .hero-info {
    flex: 1;
    min-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .hero-tags-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .hero-eyebrow {
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--artist-accent-text);
  }

  .hero-genre {
    padding: 3px 10px;
    border-radius: 999px;
    background: rgba(255, 245, 242, 0.05);
    border: 1px solid rgba(255, 240, 236, 0.08);
    font-size: 11.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .artist-name {
    margin: 0;
    font-family: var(--font-display);
    font-size: clamp(26px, 3.2vw, 44px);
    font-weight: 700;
    letter-spacing: -0.025em;
    line-height: 1.08;
    color: var(--silk-text-primary, var(--text-primary));
    word-break: break-word;
  }

  .hero-listeners {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .hero-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 6px;
  }

  .btn-play-all {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 22px;
    border-radius: 999px;
    border: none;
    background: var(--artist-accent);
    color: var(--artist-on-accent);
    font-size: 13.5px;
    font-weight: 700;
    cursor: pointer;
    outline: none;
    transition: transform 160ms var(--silk-ease, ease), filter 160ms var(--silk-ease, ease);
  }

  .btn-play-all:hover:not(:disabled) {
    transform: translateY(-1px);
    filter: brightness(1.06);
  }

  .btn-play-all:disabled,
  .btn-glass:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .btn-glass {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 9px 16px;
    border-radius: 999px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.1));
    background: var(--silk-glass-pill, rgba(255, 245, 242, 0.05));
    color: var(--silk-text-primary, var(--text-primary));
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    outline: none;
    transition: background-color 160ms var(--silk-ease, ease), border-color 160ms var(--silk-ease, ease), color 160ms var(--silk-ease, ease);
  }

  .btn-glass:hover:not(:disabled) {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
  }

  .btn-glass.active {
    background: color-mix(in srgb, var(--artist-accent) 16%, transparent);
    border-color: color-mix(in srgb, var(--artist-accent) 32%, transparent);
    color: var(--artist-accent-text);
  }

  .btn-icon-circle {
    width: 38px;
    height: 38px;
    border-radius: 50%;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.1));
    background: var(--silk-glass-pill, rgba(255, 245, 242, 0.05));
    color: var(--silk-text-secondary, var(--text-secondary));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    transition: background-color 160ms var(--silk-ease, ease), color 160ms var(--silk-ease, ease);
  }

  .btn-icon-circle:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .artist-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-bottom: 4px;
  }

  .a-tab {
    padding: 7px 14px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    outline: none;
    transition: background-color 160ms var(--silk-ease, ease), color 160ms var(--silk-ease, ease), border-color 160ms var(--silk-ease, ease);
  }

  .a-tab:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.1));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .a-tab.active {
    background: color-mix(in srgb, var(--artist-accent) 16%, transparent);
    color: var(--artist-accent-text);
    border-color: color-mix(in srgb, var(--artist-accent) 26%, transparent);
    font-weight: 600;
  }

  .artist-body-grid {
    display: grid;
    grid-template-columns: 1fr;
    gap: 28px;
    align-items: start;
  }

  .artist-main-col {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }

  @media (min-width: 1080px) {
    .artist-body-grid.with-aside {
      grid-template-columns: minmax(0, 1fr) 310px;
      gap: 32px;
    }
  }

  .artist-aside {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  @media (min-width: 1080px) and (min-height: 680px) {
    .artist-aside {
      position: sticky;
      top: 18px;
    }
  }

  .aside-card {
    padding: 15px 17px;
    border-radius: 16px;
    background: rgba(255, 245, 242, 0.018);
    border: 1px solid rgba(255, 240, 236, 0.055);
  }

  .aside-heading {
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--silk-text-muted, var(--text-muted));
    margin-bottom: 12px;
  }

  .aside-latest {
    display: flex;
    gap: 14px;
    align-items: center;
  }

  .aside-rel-art-btn {
    border: none;
    padding: 0;
    background: transparent;
    width: 84px;
    height: 84px;
    border-radius: 12px;
    overflow: hidden;
    flex-shrink: 0;
    cursor: pointer;
    outline: none;
  }

  .aside-rel-art-btn img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .aside-rel-info {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .aside-rel-title {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 14px;
    font-weight: 700;
    color: var(--silk-text-primary, var(--text-primary));
    cursor: pointer;
    outline: none;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .aside-rel-title:hover {
    color: var(--artist-accent-text);
  }

  .aside-rel-sub {
    font-size: 12px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .btn-latest-play {
    margin-top: 4px;
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 13px;
    border-radius: 999px;
    border: none;
    background: var(--artist-accent);
    color: var(--artist-on-accent);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
    outline: none;
  }

  .artist-facts {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .fact-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
    font-size: 12.5px;
    padding-bottom: 7px;
    border-bottom: 1px solid rgba(255, 240, 236, 0.05);
  }

  .fact-row:last-child {
    border-bottom: none;
    padding-bottom: 0;
  }

  .fact-row dt {
    color: var(--silk-text-muted, var(--text-muted));
    flex-shrink: 0;
  }

  .fact-row dd {
    margin: 0;
    color: var(--silk-text-primary, var(--text-primary));
    text-align: right;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .section-block {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .sec-head h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--silk-text-primary, var(--text-primary));
  }

  .sec-more,
  .grp-count {
    font-size: 12.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
    background: transparent;
    border: none;
    cursor: pointer;
    outline: none;
  }

  .sec-more:hover {
    color: var(--artist-accent-text);
  }

  .discog-filters {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .d-pill {
    padding: 5px 11px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.08);
    background: rgba(255, 245, 242, 0.04);
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .d-pill.active {
    background: color-mix(in srgb, var(--artist-accent) 16%, transparent);
    border-color: color-mix(in srgb, var(--artist-accent) 30%, transparent);
    color: var(--artist-accent-text);
  }

  .artist-tracklist {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ar-track-row {
    display: grid;
    grid-template-columns: 32px 42px 1fr 52px 68px;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: 12px;
    outline: none;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
    transition: background-color 140ms var(--silk-ease, ease);
  }

  .ar-track-row:focus,
  .ar-track-row:focus:not(:focus-visible),
  .tk-card:focus,
  .release-card button:focus,
  .similar-card:focus,
  .back-btn:focus,
  .btn-play-all:focus,
  .btn-glass:focus,
  .btn-icon-circle:focus,
  .a-tab:focus,
  .a-tab:focus:not(:focus-visible),
  .d-pill:focus,
  .d-pill:focus:not(:focus-visible) {
    outline: none;
    box-shadow: none;
  }

  .ar-track-row:focus-visible,
  .similar-card:focus-visible,
  .back-btn:focus-visible,
  .btn-play-all:focus-visible,
  .btn-glass:focus-visible,
  .btn-icon-circle:focus-visible,
  .a-tab:focus-visible,
  .d-pill:focus-visible {
    outline: none;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--artist-accent) 75%, white);
  }

  .ar-track-row:hover {
    background: rgba(255, 245, 242, 0.05);
  }

  .ar-track-row.active {
    background: color-mix(in srgb, var(--artist-accent) 10%, transparent);
  }

  .ar-num {
    display: grid;
    place-items: center;
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
    font-variant-numeric: tabular-nums;
  }

  .ar-eq,
  .tk-eq {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 14px;
  }

  .ar-eq i,
  .tk-eq i {
    width: 2.5px;
    border-radius: 2px;
    background: var(--artist-accent-text);
    transform-origin: bottom;
    animation: artistEqBounce 0.9s ease-in-out infinite;
  }

  .ar-eq.paused i,
  .tk-eq.paused i {
    animation-play-state: paused;
    transform: scaleY(0.42);
  }

  .ar-eq i:nth-child(1),
  .tk-eq i:nth-child(1) { height: 8px; animation-delay: 0s; }
  .ar-eq i:nth-child(2),
  .tk-eq i:nth-child(2) { height: 13px; animation-delay: 0.22s; }
  .ar-eq i:nth-child(3),
  .tk-eq i:nth-child(3) { height: 10px; animation-delay: 0.44s; }

  @keyframes artistEqBounce {
    0%, 100% { transform: scaleY(0.38); }
    50% { transform: scaleY(1); }
  }

  .ar-art {
    width: 42px;
    height: 42px;
    border-radius: 8px;
    object-fit: cover;
    display: block;
    background: var(--silk-bg-surface, var(--bg-surface));
  }

  .ar-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ar-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ar-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ar-track-row.active .ar-title {
    color: var(--artist-accent-text);
  }

  .ar-version {
    font-size: 12px;
    color: var(--silk-text-muted, var(--text-muted));
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ar-explicit {
    display: inline-grid;
    place-items: center;
    width: 15px;
    height: 15px;
    border-radius: 3px;
    background: rgba(255, 245, 242, 0.14);
    color: var(--silk-text-secondary, var(--text-secondary));
    font-size: 9.5px;
    font-weight: 700;
    flex-shrink: 0;
  }

  .ar-sub {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-size: 12px;
    color: var(--silk-text-secondary, var(--text-secondary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ar-sub :global(.ar-link),
  .rc-sub :global(.ar-link) {
    border: none;
    background: transparent;
    padding: 0;
    font-size: 12px;
    color: var(--silk-text-secondary, var(--text-secondary));
    cursor: pointer;
    outline: none;
  }

  .ar-sub :global(.ar-link:hover),
  .rc-sub :global(.ar-link:hover) {
    color: var(--silk-text-primary, var(--text-primary));
    text-decoration: underline;
  }

  .ar-dot {
    opacity: 0.5;
  }

  .ar-dur {
    font-size: 12px;
    color: var(--silk-text-muted, var(--text-muted));
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .ar-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .ar-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--silk-text-secondary, var(--text-secondary));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    opacity: 0.72;
    transition: background-color 140ms ease, color 140ms ease, opacity 140ms ease;
  }

  .ar-track-row:hover .ar-icon-btn,
  .ar-icon-btn.liked {
    opacity: 1;
  }

  .ar-icon-btn:hover {
    background: rgba(255, 245, 242, 0.08);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .ar-icon-btn.liked {
    color: var(--artist-accent-text);
  }

  .ribbon {
    display: flex;
    gap: 14px;
    overflow-x: auto;
    scroll-snap-type: x proximity;
    scrollbar-width: none;
    padding-bottom: 4px;
  }

  .ribbon::-webkit-scrollbar {
    display: none;
  }

  .ribbon .release-card {
    flex: 0 0 156px;
    width: 156px;
    min-width: 156px;
    max-width: 156px;
    overflow: hidden;
    scroll-snap-align: start;
    content-visibility: visible;
    contain-intrinsic-size: auto;
  }

  .releases-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(clamp(160px, 13vw, 200px), 1fr));
    gap: 18px 14px;
  }

  .release-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    content-visibility: auto;
    contain-intrinsic-size: 160px 215px;
  }

  .rc-cover-wrap {
    position: relative;
    aspect-ratio: 1;
    border-radius: 14px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.06);
  }

  .rc-open-area {
    width: 100%;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    display: block;
    outline: none;
  }

  .rc-open-area img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 280ms var(--silk-ease, ease);
  }

  .release-card:hover .rc-open-area img {
    transform: scale(1.04);
  }

  .rc-play {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: none;
    background: var(--artist-accent);
    color: var(--artist-on-accent);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 160ms ease, transform 160ms ease;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.42);
  }

  .release-card:hover .rc-play,
  .release-card:focus-within .rc-play {
    opacity: 1;
    transform: translateY(0);
  }

  .rc-title {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rc-sub {
    font-size: 11.5px;
    color: var(--silk-text-muted, var(--text-muted));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .similar-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 16px;
  }

  .ribbon .similar-card {
    flex: 0 0 132px;
    scroll-snap-align: start;
  }

  .similar-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border-radius: 14px;
    border: none;
    background: transparent;
    color: var(--silk-text-primary, var(--text-primary));
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
    text-align: center;
    transition: background-color 140ms ease;
  }

  .similar-card:hover {
    background: rgba(255, 245, 242, 0.05);
  }

  .similar-card img,
  .sim-placeholder {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 50%;
    object-fit: cover;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.08);
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .tracks-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
    gap: 16px 14px;
  }

  .tk-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    content-visibility: auto;
    contain-intrinsic-size: 160px 210px;
  }

  .tk-cover {
    position: relative;
    aspect-ratio: 1;
    border-radius: 14px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.06);
  }

  .tk-open {
    width: 100%;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    display: block;
    outline: none;
  }

  .tk-open img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tk-play,
  .tk-like {
    position: absolute;
    border: none;
    border-radius: 50%;
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    transition: opacity 150ms ease;
  }

  .tk-play {
    right: 8px;
    bottom: 8px;
    width: 32px;
    height: 32px;
    background: var(--artist-accent);
    color: var(--artist-on-accent);
  }

  .tk-like {
    top: 8px;
    right: 8px;
    width: 26px;
    height: 26px;
    background: rgba(13, 11, 12, 0.68);
    color: #fff;
  }

  .tk-like.liked {
    color: var(--artist-accent-text);
  }

  .tk-card:hover .tk-play,
  .tk-card:hover .tk-like,
  .tk-card:focus-within .tk-play,
  .tk-card:focus-within .tk-like {
    opacity: 1;
  }

  .tk-eq {
    position: absolute;
    right: 8px;
    bottom: 8px;
    padding: 4px 6px;
    border-radius: 7px;
    background: rgba(13, 11, 12, 0.64);
  }

  .tk-title {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tk-card.active .tk-title {
    color: var(--artist-accent-text);
  }

  .tk-sub {
    font-size: 11.5px;
    color: var(--silk-text-muted, var(--text-muted));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .inline-album-btn {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    text-align: left;
    outline: none;
  }

  .inline-album-btn:hover {
    color: var(--artist-accent-text);
    text-decoration: underline;
  }

  .load-more-wrap {
    display: flex;
    justify-content: center;
    padding-top: 8px;
  }

  .state-msg {
    font-size: 13px;
    color: var(--silk-text-muted, var(--text-muted));
    padding: 14px 0;
  }

  .tracks-sub-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .sub-search-box {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    background: rgba(255, 245, 242, 0.04);
    border: 1px solid rgba(255, 240, 236, 0.08);
    color: var(--silk-text-muted, var(--text-muted));
    transition: border-color 150ms var(--silk-ease, ease), background-color 150ms var(--silk-ease, ease);
  }

  .sub-search-box:focus-within {
    border-color: color-mix(in srgb, var(--artist-accent) 42%, transparent);
    background: rgba(255, 245, 242, 0.065);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .sub-search-box input {
    width: 165px;
    border: none;
    background: transparent;
    color: var(--silk-text-primary, var(--text-primary));
    font-size: 12.5px;
    outline: none;
  }

  .sub-search-box input::placeholder {
    color: var(--silk-text-muted, var(--text-muted));
  }
</style>
