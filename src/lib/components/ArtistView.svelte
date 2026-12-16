<script lang="ts">
  import {
    ArrowLeft,
    Play,
    Sparkles,
    Heart,
    ExternalLink,
    Disc3,
    Headphones,
    X,
    Radio,
  } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import AiBadge from './AiBadge.svelte';
  import { behavior } from '../behavior.svelte';
  import { ensureAiTracks, isAiArtistByTracks, isAiTrack } from '../aiTag.svelte';
  import * as api from '../api';
  import type { ArtistRelease, ArtistYandexInfo, GroupedSearchResult, SourceKind, Track } from '../types';

  interface Props {
    artistName: string;
    initialAlbum?: string | null;
    currentTrackId: string | null;
    likedIds: Set<string>;
    enabledSources?: SourceKind[];
    onBack: () => void;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onToggleLike: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onStartWave?: (seed: string) => void;
  }

  let {
    artistName,
    initialAlbum = null,
    currentTrackId,
    likedIds,
    enabledSources = ['yandex', 'soundcloud'],
    onBack,
    onPlayTrack,
    onToggleLike,
    onOpenArtist = () => {},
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

  // Витрина: показывать все популярные треки или только топ-6
  let showAllTracks = $state(false);
  let visibleTrackLimit = $state(90);
  const renderedArtistTracks = $derived(allTracks.slice(0, visibleTrackLimit));

  function observeArtistTracks(node: HTMLElement) {
    let rafId = 0;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && allTracks.length > visibleTrackLimit) {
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

<section class="artist-view tab-enter">
  <div class="artist-top">
    <button type="button" class="back-btn" onclick={onBack}>
      <ArrowLeft size={15} />
      <span>Назад</span>
    </button>
  </div>

  <!-- Hero-баннер с размытым фоном и портретом -->
  <div class="artist-hero">
    {#if heroArt}
      <div class="hero-backdrop" style={`background-image: url('${heroArt}')`}></div>
    {/if}
    <div class="hero-scrim"></div>

    <div class="hero-content">
      {#if heroArt}
        <img class="hero-art" src={heroArt} alt={artistName} />
      {:else}
        <div class="hero-art placeholder"><Disc3 size={40} /></div>
      {/if}

      <div class="hero-info">
        <div class="hero-tags-row">
          <span class="hero-tag">Артист</span>
          {#each genres as g (g)}
            <span class="hero-genre">{g}</span>
          {/each}
          <AiBadge show={behavior.aiLabels && artistIsAi} />
        </div>
        <h1>{yandexInfo?.name || artistName}</h1>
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
            class="btn-wave"
            disabled={popularTracks.length === 0}
            onclick={() => {
              if (popularTracks[0]) onPlayTrack(popularTracks[0], popularTracks, 'От артиста', 'shuffle');
            }}
          >
            <Sparkles size={14} />
            <span>Микс по артисту</span>
          </button>
          {#if yandexInfo?.id && onStartWave}
            <button
              type="button"
              class="btn-wave"
              onclick={() => yandexInfo && onStartWave(`artist:${yandexInfo.id}`)}
              title="Запустить Мою волну по этому артисту"
            >
              <Radio size={14} />
              <span>Волна по артисту</span>
            </button>
          {/if}
          {#if yandexInfo?.externalUrl}
            <button
              type="button"
              class="btn-ext"
              onclick={() => yandexInfo && api.openExternalUrl(yandexInfo.externalUrl)}
              title="Открыть в Яндекс Музыке"
            >
              <ExternalLink size={14} />
              <span>Яндекс Музыка</span>
            </button>
          {/if}
        </div>
      </div>
    </div>
  </div>

  <!-- Навигация по разделам карточки -->
  <div class="artist-tabs">
    <button
      type="button"
      class="a-tab"
      class:active={activeTab === 'overview'}
      onclick={() => (activeTab = 'overview')}
    >
      Обзор
    </button>
    {#if allTracks.length > 0}
      <button
        type="button"
        class="a-tab"
        class:active={activeTab === 'tracks'}
        onclick={() => (activeTab = 'tracks')}
      >
        Треки ({allTracks.length})
      </button>
    {/if}
    {#if albums.length > 0}
      <button
        type="button"
        class="a-tab"
        class:active={activeTab === 'albums'}
        onclick={() => (activeTab = 'albums')}
      >
        Альбомы ({albums.length})
      </button>
    {/if}
    {#if singles.length > 0}
      <button
        type="button"
        class="a-tab"
        class:active={activeTab === 'singles'}
        onclick={() => (activeTab = 'singles')}
      >
        Синглы и EP ({singles.length})
      </button>
    {/if}
    {#if similarArtists.length > 0}
      <button
        type="button"
        class="a-tab"
        class:active={activeTab === 'similar'}
        onclick={() => (activeTab = 'similar')}
      >
        Похожие ({similarArtists.length})
      </button>
    {/if}
  </div>

  <!-- Встроенный просмотрщик выбранного альбома/сингла -->
  {#if openedAlbum}
    <div class="album-drawer">
      <div class="album-drawer-head">
        <img class="drawer-art" src={openedAlbum.artwork} alt={openedAlbum.title} />
        <div class="drawer-meta">
          <span class="rel-tag">
            {formatReleaseType(openedAlbum.releaseType)}
            {#if openedAlbum.year} · {openedAlbum.year}{/if}
          </span>
          <h3>{openedAlbum.title}</h3>
          {#if openedAlbumTracks.length > 0}
            <div class="drawer-acts">
              <button
                type="button"
                class="btn-play-all"
                onclick={() => onPlayTrack(openedAlbumTracks[0], openedAlbumTracks, 'Из альбома')}
              >
                <Play size={13} fill="currentColor" />
                <span>Слушать релиз</span>
              </button>
              <button
                type="button"
                class="btn-ext"
                onclick={() => openedAlbum && api.openExternalUrl(openedAlbum.externalUrl)}
              >
                <ExternalLink size={13} />
                <span>Открыть</span>
              </button>
            </div>
          {/if}
        </div>
        <button
          type="button"
          class="drawer-close"
          onclick={() => (openedAlbum = null)}
          aria-label="Закрыть релиз"
        >
          <X size={16} />
        </button>
      </div>

      {#if openedAlbumLoading}
        <div class="state-msg">Загружаем треклист...</div>
      {:else if openedAlbumTracks.length === 0}
        <div class="state-msg">Треки релиза не найдены.</div>
      {:else}
        <div class="grp-tracks">
          {#each openedAlbumTracks as tr, i (tr.id)}
            {@const active = currentTrackId === tr.id}
            {@const liked = likedIds.has(tr.id)}
            <div class="t-row" class:active>
              <button
                type="button"
                class="t-main"
                onclick={() => onPlayTrack(tr, openedAlbumTracks, 'Из альбома')}
              >
                <span class="t-idx">{i + 1}</span>
                <div class="t-meta">
                  <div class="t-title">{tr.title}</div>
                  <div class="t-sub">{tr.artist}</div>
                </div>
              </button>
              <span class="t-dur">{formatDuration(tr.duration)}</span>
              <button
                type="button"
                class="t-act"
                class:liked
                onclick={() => onToggleLike(tr)}
                aria-label="Лайк"
              >
                <Heart size={14} fill={liked ? 'currentColor' : 'none'} />
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  {#if activeTab === 'overview'}
    <!-- Последний релиз -->
    {#if yandexInfo?.latestRelease}
      {@const rel = yandexInfo.latestRelease}
      <div class="latest-release-card">
        <button type="button" class="rel-art-btn" onclick={() => openAlbumDrawer(rel)}>
          <img class="rel-art" src={rel.artwork} alt={rel.title} />
        </button>
        <div class="rel-info">
          <span class="rel-tag">Последний релиз · Яндекс Музыка</span>
          <button type="button" class="rel-title-btn" onclick={() => openAlbumDrawer(rel)}>
            {rel.title}
          </button>
          <div class="rel-meta">
            <span>{formatReleaseType(rel.releaseType)}</span>
            {#if rel.year}<span>· {rel.year}</span>{/if}
            {#if rel.trackCount}<span>· {rel.trackCount} трек.</span>{/if}
          </div>
        </div>
        <button
          type="button"
          class="btn-play-all"
          disabled={loadingReleaseId === rel.id}
          onclick={() => playRelease(rel)}
        >
          <Play size={14} fill="currentColor" />
          <span>{loadingReleaseId === rel.id ? 'Загрузка...' : 'Слушать'}</span>
        </button>
      </div>
    {/if}

    <!-- Популярные треки: витрина крупными карточками в 2 колонки -->
    <div class="section-block">
      <div class="sec-head">
        <h2>Популярные треки</h2>
        {#if popularTracks.length > 6}
          <button type="button" class="sec-more" onclick={() => (showAllTracks = !showAllTracks)}>
            {showAllTracks ? 'Свернуть' : `Смотреть все (${popularTracks.length})`}
          </button>
        {/if}
      </div>
      {#if loading && popularTracks.length === 0}
        <div class="state-msg">Загружаем треки...</div>
      {:else if popularTracks.length === 0}
        <div class="state-msg">Треки артиста не найдены.</div>
      {:else}
        {@const showcase = showAllTracks ? popularTracks : popularTracks.slice(0, 6)}
        <div class="showcase">
          {#each showcase as tr, idx (tr.id)}
            {@const active = currentTrackId === tr.id}
            <div class="sc-card" class:active>
              <button
                type="button"
                class="sc-cover"
                onclick={() => onPlayTrack(tr, showcase, 'От артиста')}
                aria-label={`Слушать ${tr.title}`}
              >
                <img src={tr.artwork} alt={tr.title} loading="lazy" />
                <span class="sc-play"><Play size={16} fill="currentColor" /></span>
                {#if active}
                  <span class="sc-eq"><i></i><i></i><i></i></span>
                {/if}
              </button>
              <button type="button" class="sc-title" onclick={() => onPlayTrack(tr, showcase, 'От артиста')}>
                {tr.title}
              </button>
              <div class="sc-sub">
                {#if tr.album}
                  <button type="button" class="inline-album-btn" onclick={() => openAlbumByTitle(tr.album)}>
                    {tr.album}
                  </button>
                {/if}
                <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Альбомы -->
    {#if albums.length > 0}
      <div class="section-block">
        <div class="sec-head">
          <h2>Альбомы</h2>
          {#if albums.length > 6}
            <button type="button" class="sec-more" onclick={() => (activeTab = 'albums')}>
              Все ({albums.length})
            </button>
          {/if}
        </div>
        <div class="ribbon" use:hscroll>
          {#each albums.slice(0, 12) as alb (alb.id)}
            <div class="release-card">
              <div class="rc-cover-wrap">
                <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(alb)}>
                  <img src={alb.artwork} alt={alb.title} />
                </button>
                <button
                  type="button"
                  class="rc-play"
                  onclick={() => playRelease(alb)}
                  aria-label={`Слушать ${alb.title}`}
                >
                  <Play size={16} fill="currentColor" />
                </button>
              </div>
              <button type="button" class="rc-title" onclick={() => openAlbumDrawer(alb)}>
                {alb.title}
              </button>
              <div class="rc-sub">
                {alb.year ?? formatReleaseType(alb.releaseType)}
                {#if alb.trackCount} · {alb.trackCount} тр.{/if}
              </div>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Синглы и EP -->
    {#if singles.length > 0}
      <div class="section-block">
        <div class="sec-head">
          <h2>Синглы и EP</h2>
          {#if singles.length > 6}
            <button type="button" class="sec-more" onclick={() => (activeTab = 'singles')}>
              Все ({singles.length})
            </button>
          {/if}
        </div>
        <div class="ribbon" use:hscroll>
          {#each singles.slice(0, 12) as sng (sng.id)}
            <div class="release-card">
              <div class="rc-cover-wrap">
                <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(sng)}>
                  <img src={sng.artwork} alt={sng.title} />
                </button>
                <button
                  type="button"
                  class="rc-play"
                  onclick={() => playRelease(sng)}
                  aria-label={`Слушать ${sng.title}`}
                >
                  <Play size={16} fill="currentColor" />
                </button>
              </div>
              <button type="button" class="rc-title" onclick={() => openAlbumDrawer(sng)}>
                {sng.title}
              </button>
              <div class="rc-sub">
                {sng.year ?? ''} · {formatReleaseType(sng.releaseType)}
              </div>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Похожие артисты -->
    {#if similarArtists.length > 0}
      <div class="section-block">
        <div class="sec-head">
          <h2>Похожие артисты</h2>
        </div>
        <div class="similar-grid">
          {#each similarArtists as sim (sim.id)}
            <button
              type="button"
              class="similar-card"
              onclick={() => onOpenArtist(sim.name)}
            >
              {#if sim.artwork}
                <img src={sim.artwork} alt={sim.name} />
              {:else}
                <div class="sim-placeholder"><Disc3 size={28} /></div>
              {/if}
              <span>{sim.name}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}
  {:else if activeTab === 'tracks'}
    <!-- Все треки артиста единой сеткой, как в библиотеке -->
    <div class="section-block">
      <div class="sec-head">
        <h2>Все треки</h2>
        <span class="grp-count">{allTracks.length} треков</span>
      </div>
      {#if loading && allTracks.length === 0}
        <div class="state-msg">Загружаем треки...</div>
      {:else if allTracks.length === 0}
        <div class="state-msg">Треки артиста не найдены.</div>
      {:else}
        <div class="tracks-grid">
          {#each renderedArtistTracks as tr (tr.id)}
            {@const active = currentTrackId === tr.id}
            {@const liked = likedIds.has(tr.id)}
            <div class="tk-card" class:active>
              <div class="tk-cover">
                <button
                  type="button"
                  class="tk-open"
                  onclick={() => onPlayTrack(tr, allTracks, 'От артиста')}
                  aria-label={`Слушать ${tr.title}`}
                >
                  <img src={tr.artwork} alt={tr.title} loading="lazy" />
                </button>
                <button
                  type="button"
                  class="tk-play"
                  onclick={() => onPlayTrack(tr, allTracks, 'От артиста')}
                  aria-label={`Слушать ${tr.title}`}
                >
                  <Play size={15} fill="currentColor" />
                </button>
                {#if active}
                  <span class="tk-eq"><i></i><i></i><i></i></span>
                {/if}
                <button
                  type="button"
                  class="tk-like"
                  class:liked
                  onclick={() => onToggleLike(tr)}
                  aria-label="Лайк"
                >
                  <Heart size={12} fill={liked ? 'currentColor' : 'none'} />
                </button>
              </div>
              <button type="button" class="tk-title" onclick={() => onPlayTrack(tr, allTracks, 'От артиста')}>
                {tr.title}
              </button>
              <div class="tk-sub">
                {#if tr.album}
                  <button type="button" class="inline-album-btn" onclick={() => openAlbumByTitle(tr.album)}>
                    {tr.album}
                  </button>
                {/if}
                <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
              </div>
            </div>
          {/each}
        </div>
        {#if allTracks.length > visibleTrackLimit}
          <div class="load-more-wrap" use:observeArtistTracks>
            <button type="button" class="sec-more" onclick={() => (visibleTrackLimit += 90)}>
              Показать ещё ({allTracks.length - visibleTrackLimit})
            </button>
          </div>
        {/if}
      {/if}
    </div>
  {:else if activeTab === 'albums'}
    <div class="releases-grid full">
      {#each albums as alb (alb.id)}
        <div class="release-card">
          <div class="rc-cover-wrap">
            <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(alb)}>
              <img src={alb.artwork} alt={alb.title} />
            </button>
            <button
              type="button"
              class="rc-play"
              onclick={() => playRelease(alb)}
              aria-label={`Слушать ${alb.title}`}
            >
              <Play size={16} fill="currentColor" />
            </button>
          </div>
          <button type="button" class="rc-title" onclick={() => openAlbumDrawer(alb)}>
            {alb.title}
          </button>
          <div class="rc-sub">
            {alb.year ?? formatReleaseType(alb.releaseType)}
            {#if alb.trackCount} · {alb.trackCount} тр.{/if}
          </div>
        </div>
      {/each}
    </div>
  {:else if activeTab === 'singles'}
    <div class="releases-grid full">
      {#each singles as sng (sng.id)}
        <div class="release-card">
          <div class="rc-cover-wrap">
            <button type="button" class="rc-open-area" onclick={() => openAlbumDrawer(sng)}>
              <img src={sng.artwork} alt={sng.title} />
            </button>
            <button
              type="button"
              class="rc-play"
              onclick={() => playRelease(sng)}
              aria-label={`Слушать ${sng.title}`}
            >
              <Play size={16} fill="currentColor" />
            </button>
          </div>
          <button type="button" class="rc-title" onclick={() => openAlbumDrawer(sng)}>
            {sng.title}
          </button>
          <div class="rc-sub">
            {sng.year ?? ''} · {formatReleaseType(sng.releaseType)}
          </div>
        </div>
      {/each}
    </div>
  {:else if activeTab === 'similar'}
    <div class="similar-grid">
      {#each similarArtists as sim (sim.id)}
        <button
          type="button"
          class="similar-card"
          onclick={() => onOpenArtist(sim.name)}
        >
          {#if sim.artwork}
            <img src={sim.artwork} alt={sim.name} />
          {:else}
            <div class="sim-placeholder"><Disc3 size={28} /></div>
          {/if}
          <span>{sim.name}</span>
        </button>
      {/each}
    </div>
  {/if}
</section>

<style>
  .artist-view {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 20px 24px 120px;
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
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .artist-hero {
    position: relative;
    overflow: hidden;
    border-radius: 22px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    min-height: 220px;
    display: flex;
    align-items: flex-end;
  }

  .hero-backdrop {
    position: absolute;
    inset: -24px;
    background-size: cover;
    background-position: center 25%;
    filter: blur(28px) saturate(1.25) brightness(0.65);
    transform: scale(1.08);
    pointer-events: none;
  }

  .hero-scrim {
    position: absolute;
    inset: 0;
    background: linear-gradient(
      180deg,
      rgba(12, 12, 16, 0.28) 0%,
      rgba(12, 12, 16, 0.78) 65%,
      rgba(12, 12, 16, 0.94) 100%
    );
    pointer-events: none;
  }

  .hero-content {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 22px;
    padding: 26px;
    width: 100%;
    flex-wrap: wrap;
  }

  .hero-art {
    width: 148px;
    height: 148px;
    border-radius: 50%;
    object-fit: cover;
    flex-shrink: 0;
    border: 2px solid rgba(255, 255, 255, 0.16);
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.55);
  }

  .hero-art.placeholder {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .hero-info {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .hero-tags-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .hero-tag {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--accent-text, var(--accent));
  }

  .hero-genre {
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 600;
    text-transform: capitalize;
  }

  .hero-info h1 {
    font-size: 34px;
    font-weight: 800;
    margin: 0;
    letter-spacing: -0.02em;
    line-height: 1.08;
    color: #fff;
  }

  .hero-listeners {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: rgba(255, 255, 255, 0.72);
  }

  .hero-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 6px;
    flex-wrap: wrap;
  }

  .btn-play-all,
  .btn-wave,
  .btn-ext {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 9px 18px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    border: none;
  }

  .btn-play-all {
    background: var(--accent);
    color: #0b0b0e;
  }

  .btn-wave,
  .btn-ext {
    background: rgba(255, 255, 255, 0.09);
    color: var(--text-primary);
    border: 1px solid rgba(255, 255, 255, 0.14);
  }

  .artist-tabs {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .a-tab {
    padding: 7px 14px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .a-tab.active {
    background: var(--accent);
    color: #0b0b0e;
    border-color: var(--accent);
  }



  /* Все треки артиста: сетка плиток как в библиотеке */
  .tracks-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 14px;
  }

  .tk-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .tk-cover {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
    border-radius: 12px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.04);
  }

  .tk-open {
    width: 100%;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    display: block;
  }

  .tk-open img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tk-play {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: none;
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 0.14s ease, transform 0.14s ease;
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.45);
    cursor: pointer;
  }

  .tk-cover:hover .tk-play,
  .tk-card.active .tk-play {
    opacity: 1;
    transform: translateY(0);
  }

  .tk-eq {
    position: absolute;
    left: 8px;
    bottom: 8px;
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 14px;
  }

  .tk-eq i {
    width: 3px;
    background: var(--accent);
    border-radius: 2px;
    animation: tkEq 0.9s ease-in-out infinite;
  }

  .tk-eq i:nth-child(1) { height: 6px; animation-delay: 0s; }
  .tk-eq i:nth-child(2) { height: 12px; animation-delay: 0.15s; }
  .tk-eq i:nth-child(3) { height: 9px; animation-delay: 0.3s; }

  @keyframes tkEq {
    0%, 100% { transform: scaleY(0.5); }
    50% { transform: scaleY(1); }
  }

  .tk-like {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: none;
    background: rgba(12, 12, 16, 0.62);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    transition: opacity 0.14s ease;
  }

  .tk-card:hover .tk-like,
  .tk-like.liked {
    opacity: 1;
  }

  .tk-like.liked {
    color: var(--accent-text, var(--accent));
  }

  .tk-title {
    margin-top: 4px;
    border: none;
    background: transparent;
    padding: 0;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 700;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tk-title:hover {
    text-decoration: underline;
  }

  .tk-sub {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Витрина топ-треков: адаптивные плитки ~170-240px (стиль «чистых плиток») */
  .showcase {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
    gap: 12px;
  }

  .sc-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding: 10px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
    transition: background-color 0.14s ease;
  }

  .sc-card:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .sc-card.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }

  .sc-cover {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
    border: none;
    padding: 0;
    border-radius: 10px;
    overflow: hidden;
    cursor: pointer;
    background: rgba(255, 255, 255, 0.04);
  }

  .sc-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .sc-play {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 0.14s ease, transform 0.14s ease;
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.45);
  }

  .sc-cover:hover .sc-play {
    opacity: 1;
    transform: translateY(0);
  }

  .sc-eq {
    position: absolute;
    left: 8px;
    bottom: 8px;
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 14px;
  }

  .sc-eq i {
    width: 3px;
    background: var(--accent);
    border-radius: 2px;
    animation: scEq 0.9s ease-in-out infinite;
  }

  .sc-eq i:nth-child(1) { height: 6px; animation-delay: 0s; }
  .sc-eq i:nth-child(2) { height: 12px; animation-delay: 0.15s; }
  .sc-eq i:nth-child(3) { height: 9px; animation-delay: 0.3s; }

  @keyframes scEq {
    0%, 100% { transform: scaleY(0.5); }
    50% { transform: scaleY(1); }
  }

  .sc-title {
    margin-top: 4px;
    border: none;
    background: transparent;
    padding: 0;
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 700;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sc-title:hover {
    text-decoration: underline;
  }

  .sc-sub {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Ленты релизов на обзоре: скрытый скроллбар, колесо листает вбок */
  .ribbon {
    display: flex;
    gap: 14px;
    overflow-x: auto;
    padding-bottom: 4px;
    scrollbar-width: none;
  }

  .ribbon::-webkit-scrollbar {
    display: none;
  }

  .ribbon .release-card {
    flex: 0 0 148px;
    width: 148px;
  }

  .latest-release-card {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 18px;
    border-radius: 16px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .rel-art-btn {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    flex-shrink: 0;
  }

  .rel-art {
    width: 64px;
    height: 64px;
    border-radius: 10px;
    object-fit: cover;
    display: block;
  }

  .rel-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .rel-tag {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent-text, var(--accent));
  }

  .rel-title-btn {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 15px;
    font-weight: 700;
    color: var(--text-primary);
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rel-meta {
    display: flex;
    gap: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .album-drawer {
    padding: 16px 18px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .album-drawer-head {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  .drawer-art {
    width: 84px;
    height: 84px;
    border-radius: 12px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .drawer-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .drawer-meta h3 {
    margin: 0;
    font-size: 18px;
    font-weight: 800;
    color: var(--text-primary);
  }

  .drawer-acts {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .drawer-close {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    align-self: flex-start;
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
  }

  .sec-head h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 800;
    color: var(--text-primary);
  }

  .sec-more {
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .releases-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
    gap: 14px;
  }

  .release-card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 10px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
    transition: background 0.15s ease;
  }

  .release-card:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .rc-cover-wrap {
    position: relative;
    aspect-ratio: 1 / 1;
    border-radius: 10px;
    overflow: hidden;
  }

  .rc-open-area {
    border: none;
    padding: 0;
    width: 100%;
    height: 100%;
    background: transparent;
    cursor: pointer;
    display: block;
  }

  .rc-open-area img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .rc-play {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: none;
    background: var(--accent);
    color: #0b0b0e;
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 0.15s ease, transform 0.15s ease;
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.45);
  }

  .release-card:hover .rc-play {
    opacity: 1;
    transform: translateY(0);
  }

  .rc-title {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rc-sub {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .similar-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 14px;
  }

  .similar-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 12px 8px;
    border-radius: 14px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    text-align: center;
  }

  .similar-card:hover {
    background: rgba(255, 255, 255, 0.07);
  }

  .similar-card img,
  .sim-placeholder {
    width: 82px;
    height: 82px;
    border-radius: 50%;
    object-fit: cover;
  }

  .sim-placeholder {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }






  .grp-tracks {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .t-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid transparent;
  }

  .t-row:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .t-row.active {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .t-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    padding: 0;
  }

  .t-idx {
    width: 20px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
    flex-shrink: 0;
  }


  .t-meta {
    min-width: 0;
    flex: 1;
  }

  .t-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .t-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .t-dur {
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .t-act {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    padding: 4px;
    display: grid;
    place-items: center;
  }

  .t-act.liked {
    color: var(--accent-text, var(--accent));
  }

  .state-msg {
    font-size: 13px;
    color: var(--text-muted);
    padding: 14px 0;
  }
  .inline-album-btn {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    text-align: left;
  }

  .inline-album-btn:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
  }
</style>
