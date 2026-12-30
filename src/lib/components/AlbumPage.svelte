<script lang="ts">
  import { ArrowLeft, Play, Shuffle, Heart, MoreHorizontal, ExternalLink, Disc3 } from 'lucide-svelte';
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
  import * as api from '../api';
  import type { Playlist, Track } from '../types';

  export interface RelatedRelease {
    id: string;
    title: string;
    artwork?: string | null;
    year?: number | null;
    releaseType?: string | null;
  }

  interface Props {
    title: string;
    artist: string;
    artistAvatar?: string | null;
    artistMonthlyListeners?: number | null;
    artwork: string;
    releaseType?: string | null;
    year?: number | null;
    genre?: string | null;
    externalUrl?: string | null;
    tracks: Track[];
    otherReleases?: RelatedRelease[];
    loading?: boolean;
    currentTrackId: string | null;
    isPlaying?: boolean;
    likedIds?: Set<string>;
    localPlaylists?: Playlist[];
    audioProxyPort?: number;
    onBack: () => void;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onToggleLike?: (track: Track) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenOtherRelease?: (rel: RelatedRelease) => void;
    onPlayNext?: (track: Track) => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
  }

  let {
    title,
    artist,
    artistAvatar = null,
    artistMonthlyListeners = null,
    artwork,
    releaseType = 'album',
    year = null,
    genre = null,
    externalUrl = null,
    tracks,
    otherReleases = [],
    loading = false,
    currentTrackId,
    isPlaying = true,
    likedIds = new Set(),
    localPlaylists = [],
    audioProxyPort = 0,
    onBack,
    onPlayTrack,
    onToggleLike,
    onOpenArtist,
    onOpenOtherRelease,
    onPlayNext,
    onAddToPlaylist,
  }: Props = $props();

  const DEFAULT_PALETTE: CoverPalette = {
    primary: '#ffb1a3',
    secondary: '#a855f7',
    tertiary: '#3b82f6',
    quaternary: '#ec4899',
    quinary: '#10b981',
  };

  let albumPalette = $state<CoverPalette>(DEFAULT_PALETTE);
  let lastPaletteArt = '';

  $effect(() => {
    const art = artwork;
    if (!art) {
      albumPalette = DEFAULT_PALETTE;
      lastPaletteArt = '';
      return;
    }
    if (art === lastPaletteArt) return;
    lastPaletteArt = art;
    let cancelled = false;
    void extractCoverPalette(art, '#ffb1a3', audioProxyPort).then((res) => {
      if (!cancelled) albumPalette = res;
    });
    return () => {
      cancelled = true;
    };
  });

  const albumAccent = $derived(normalizeAccentHex(albumPalette.primary || '#ffb1a3'));
  const albumOnAccent = $derived(getOnAccentColor(albumAccent));
  const albumAccentText = $derived(getAccentTextColor(albumAccent));

  const resolvedArtist = $derived(artist || tracks[0]?.artist || '');
  const resolvedYear = $derived(year ?? tracks.find((t) => t.releaseYear)?.releaseYear ?? null);
  const resolvedGenre = $derived(genre ?? tracks.find((t) => t.genre)?.genre ?? null);

  const totalDurationSec = $derived(tracks.reduce((acc, t) => acc + (t.duration || 0), 0));

  function formatTotalDuration(sec: number): string {
    const totalMin = Math.max(0, Math.round(sec / 60));
    if (totalMin < 60) return `${totalMin} мин`;
    const h = Math.floor(totalMin / 60);
    const m = totalMin % 60;
    return m > 0 ? `${h} ч ${m} мин` : `${h} ч`;
  }

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }

  function formatReleaseLabel(rt?: string | null): string {
    const low = (rt ?? 'album').toLowerCase();
    if (low === 'single') return 'Сингл';
    if (low === 'ep') return 'EP';
    if (low === 'compilation') return 'Сборник';
    return 'Альбом';
  }

  function pluralTracks(n: number): string {
    const mod10 = n % 10;
    const mod100 = n % 100;
    if (mod10 === 1 && mod100 !== 11) return `${n} трек`;
    if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return `${n} трека`;
    return `${n} треков`;
  }

  const discGroups = $derived.by(() => {
    const discs = new Map<number, Track[]>();
    for (const t of tracks) {
      const d = t.disc && t.disc > 0 ? t.disc : 1;
      const arr = discs.get(d);
      if (arr) arr.push(t);
      else discs.set(d, [t]);
    }
    return Array.from(discs.entries()).sort((a, b) => a[0] - b[0]);
  });

  const isMultiDisc = $derived(discGroups.length > 1);

  const allTracksLiked = $derived(
    tracks.length > 0 && tracks.every((t) => likedIds.has(t.id)),
  );

  function toggleAlbumCollection() {
    if (!onToggleLike || tracks.length === 0) return;
    if (allTracksLiked) {
      for (const t of tracks) {
        if (likedIds.has(t.id)) onToggleLike(t);
      }
    } else {
      for (const t of tracks) {
        if (!likedIds.has(t.id)) onToggleLike(t);
      }
    }
  }

  let menuOpen = $state(false);
  let menuTrack = $state<Track | null>(null);
  let menuAnchorEl = $state<HTMLElement | null>(null);
  let copied = $state(false);

  function openTrackMenu(tr: Track, el: HTMLElement | null) {
    menuTrack = tr;
    menuAnchorEl = el;
    menuOpen = true;
    copied = false;
  }

  function copyTrackLink(tr: Track) {
    navigator.clipboard
      ?.writeText(`${tr.artist} — ${tr.title}\n${tr.externalUrl}`)
      .catch(() => {});
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
</script>

<section
  class="silk-album-page tab-enter"
  style="
    --album-accent: {albumAccent};
    --album-on-accent: {albumOnAccent};
    --album-accent-text: {albumAccentText};
    --album-amb-1: {albumPalette.primary};
    --album-amb-2: {albumPalette.secondary};
    --album-amb-3: {albumPalette.tertiary};
  "
>
  <div class="album-atmo" aria-hidden="true"></div>

  <div class="album-shell">
    <div class="album-top-nav">
      <button type="button" class="album-back-btn" onclick={onBack}>
        <ArrowLeft size={15} />
        <span>Назад</span>
      </button>
    </div>

    <header class="album-hero">
      <div class="album-cover-wrap">
        {#if artwork}
          <img class="album-cover" src={artwork} alt={title} decoding="async" />
        {:else}
          <div class="album-cover album-cover-empty"><Disc3 size={48} /></div>
        {/if}
      </div>

      <div class="album-hero-info">
        <div class="album-eyebrow">{formatReleaseLabel(releaseType)}</div>
        <h1 class="album-title">{title}</h1>

        <div class="album-meta-row">
          {#if resolvedArtist}
            <span class="album-artist-wrap">
              <ArtistLinks artist={resolvedArtist} {onOpenArtist} className="album-artist-link" />
            </span>
          {/if}
          {#if resolvedYear}
            <span class="meta-dot">·</span>
            <span>{resolvedYear}</span>
          {/if}
          {#if resolvedGenre}
            <span class="meta-dot">·</span>
            <span>{resolvedGenre}</span>
          {/if}
          {#if tracks.length > 0}
            <span class="meta-dot">·</span>
            <span>{pluralTracks(tracks.length)}</span>
            <span class="meta-dot">·</span>
            <span>{formatTotalDuration(totalDurationSec)}</span>
          {/if}
        </div>

        <div class="album-actions">
          <button
            type="button"
            class="btn-album-play"
            disabled={tracks.length === 0}
            onclick={() => {
              if (tracks[0]) onPlayTrack(tracks[0], tracks, 'Из альбома', 'original');
            }}
          >
            <Play size={15} fill="currentColor" />
            <span>Слушать</span>
          </button>

          <button
            type="button"
            class="btn-album-glass"
            disabled={tracks.length === 0}
            onclick={() => {
              if (tracks[0]) onPlayTrack(tracks[0], tracks, 'Из альбома', 'shuffle');
            }}
          >
            <Shuffle size={14} />
            <span>Перемешать</span>
          </button>

          {#if onToggleLike && tracks.length > 0}
            <button
              type="button"
              class="btn-album-glass"
              class:active={allTracksLiked}
              onclick={toggleAlbumCollection}
              title={allTracksLiked ? 'Убрать альбом из любимых' : 'Добавить все треки в любимые'}
            >
              <Heart size={14} fill={allTracksLiked ? 'currentColor' : 'none'} />
              <span>{allTracksLiked ? 'В коллекции' : 'В коллекцию'}</span>
            </button>
          {/if}

          {#if externalUrl}
            <button
              type="button"
              class="btn-album-icon"
              onclick={() => externalUrl && api.openExternalUrl(externalUrl)}
              title="Открыть в источнике"
              aria-label="Открыть в источнике"
            >
              <ExternalLink size={15} />
            </button>
          {/if}

          {#if tracks[0]}
            <button
              type="button"
              class="btn-album-icon"
              onclick={(e) => openTrackMenu(tracks[0], e.currentTarget as HTMLElement)}
              title="Ещё"
              aria-label="Действия с альбомом"
            >
              <MoreHorizontal size={16} />
            </button>
          {/if}
        </div>
      </div>
    </header>

    <div class="album-body-grid" class:with-aside={otherReleases.length > 0 || tracks.length > 0}>
      <div class="album-main-col">
        <div class="album-tracks-wrap">
          {#if loading}
            <div class="album-state">Загружаем треклист...</div>
          {:else if tracks.length === 0}
            <div class="album-state">Треки релиза не найдены.</div>
          {:else}
            {#each discGroups as [discNum, discTracks] (discNum)}
              {#if isMultiDisc}
                <div class="disc-header">
                  <Disc3 size={14} />
                  <span>Диск {discNum}</span>
                </div>
              {/if}
              <div class="album-tracklist">
                {#each discTracks as tr, i (tr.id)}
                  {@const active = currentTrackId === tr.id}
                  {@const liked = likedIds.has(tr.id)}
                  {@const parts = splitTrackTitle(tr)}
                  <div
                    class="album-track-row"
                    class:active
                    role="button"
                    tabindex="0"
                    onclick={() => onPlayTrack(tr, tracks, 'Из альбома')}
                    onkeydown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        onPlayTrack(tr, tracks, 'Из альбома');
                      }
                    }}
                  >
                    <div class="at-num">
                      {#if active}
                        <div class="at-eq" class:paused={!isPlaying} aria-hidden="true">
                          <i></i><i></i><i></i>
                        </div>
                      {:else}
                        <span>{i + 1}</span>
                      {/if}
                    </div>

                    <div class="at-main">
                      <div class="at-title-line">
                        <span class="at-title">{parts.title}</span>
                        {#if parts.version}
                          <span class="at-version">({parts.version})</span>
                        {/if}
                        {#if tr.explicit}
                          <span class="at-explicit" title="Explicit">E</span>
                        {/if}
                      </div>
                      <div class="at-sub">
                        <ArtistLinks artist={tr.artist} {onOpenArtist} className="at-artist-link" />
                      </div>
                    </div>

                    <div class="at-dur">{formatDuration(tr.duration)}</div>

                    <div class="at-actions">
                      {#if onToggleLike}
                        <button
                          type="button"
                          class="at-icon-btn"
                          class:liked
                          onclick={(e) => {
                            e.stopPropagation();
                            onToggleLike(tr);
                          }}
                          aria-label="Нравится"
                        >
                          <Heart size={14} fill={liked ? 'currentColor' : 'none'} />
                        </button>
                      {/if}
                      <button
                        type="button"
                        class="at-icon-btn"
                        onclick={(e) => {
                          e.stopPropagation();
                          openTrackMenu(tr, e.currentTarget as HTMLElement);
                        }}
                        aria-label="Ещё"
                      >
                        <MoreHorizontal size={15} />
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/each}
          {/if}
        </div>

        {#if otherReleases.length > 0}
          <section class="album-more-section">
            <h2 class="album-section-heading">Другие релизы исполнителя</h2>
            <div class="album-more-grid">
              {#each otherReleases.slice(0, 6) as rel (rel.id)}
                <button
                  type="button"
                  class="more-rel-card"
                  onclick={() => onOpenOtherRelease?.(rel)}
                >
                  <div class="more-rel-cover">
                    {#if rel.artwork}
                      <img src={rel.artwork} alt={rel.title} loading="lazy" decoding="async" />
                    {:else}
                      <span class="more-rel-empty"><Disc3 size={22} /></span>
                    {/if}
                  </div>
                  <div class="more-rel-title">{rel.title}</div>
                  <div class="more-rel-sub">
                    {formatReleaseLabel(rel.releaseType)}
                    {#if rel.year} · {rel.year}{/if}
                  </div>
                </button>
              {/each}
            </div>
          </section>
        {/if}
      </div>

      {#if tracks.length > 0 || otherReleases.length > 0}
        <aside class="album-aside">
          {#if resolvedArtist}
            <button
              type="button"
              class="aside-artist-card"
              onclick={() => onOpenArtist?.(resolvedArtist.split(/[,&]/)[0]?.trim() || resolvedArtist)}
            >
              {#if artistAvatar}
                <img class="aside-artist-ava" src={artistAvatar} alt={resolvedArtist} decoding="async" />
              {:else}
                <span class="aside-artist-ava aside-artist-empty"><Disc3 size={18} /></span>
              {/if}
              <div class="aside-artist-meta">
                <span class="aside-artist-kicker">Исполнитель</span>
                <span class="aside-artist-name">{resolvedArtist}</span>
                {#if artistMonthlyListeners}
                  <span class="aside-artist-listeners">{artistMonthlyListeners.toLocaleString('ru-RU')} слушателей / мес</span>
                {/if}
              </div>
            </button>
          {/if}

          <div class="album-info-block">
            <div class="aside-heading">О релизе</div>
            <dl class="album-facts">
              <div class="fact-row">
                <dt>Исполнитель</dt>
                <dd><ArtistLinks artist={resolvedArtist} {onOpenArtist} className="aside-artist-link" /></dd>
              </div>
              <div class="fact-row">
                <dt>Тип</dt>
                <dd>{formatReleaseLabel(releaseType)}</dd>
              </div>
              {#if resolvedYear}
                <div class="fact-row">
                  <dt>Год</dt>
                  <dd>{resolvedYear}</dd>
                </div>
              {/if}
              {#if resolvedGenre}
                <div class="fact-row">
                  <dt>Жанр</dt>
                  <dd>{resolvedGenre}</dd>
                </div>
              {/if}
              {#if tracks.length > 0}
                <div class="fact-row">
                  <dt>Треков</dt>
                  <dd>{tracks.length}{#if isMultiDisc} ({discGroups.length} диска){/if}</dd>
                </div>
                <div class="fact-row">
                  <dt>Длительность</dt>
                  <dd>{formatTotalDuration(totalDurationSec)}</dd>
                </div>
              {/if}
            </dl>
          </div>

          {#if otherReleases.length > 0}
            <div class="album-aside-releases">
              <div class="aside-heading">Ещё у артиста</div>
              <div class="aside-rel-list">
                {#each otherReleases.slice(0, 4) as rel (rel.id)}
                  <button
                    type="button"
                    class="aside-rel-item"
                    onclick={() => onOpenOtherRelease?.(rel)}
                  >
                    {#if rel.artwork}
                      <img src={rel.artwork} alt={rel.title} loading="lazy" decoding="async" />
                    {:else}
                      <span class="aside-rel-empty"><Disc3 size={16} /></span>
                    {/if}
                    <div class="aside-rel-meta">
                      <span class="aside-rel-title">{rel.title}</span>
                      <span class="aside-rel-sub">
                        {formatReleaseLabel(rel.releaseType)}{#if rel.year} · {rel.year}{/if}
                      </span>
                    </div>
                  </button>
                {/each}
              </div>
            </div>
          {/if}
        </aside>
      {/if}
    </div>
  </div>
</section>

{#if menuOpen && menuTrack}
  <SilkContextMenu
    open={menuOpen}
    track={menuTrack}
    anchorEl={menuAnchorEl}
    {localPlaylists}
    {copied}
    onClose={() => (menuOpen = false)}
    onPlayNext={onPlayNext}
    onCopyLink={() => menuTrack && copyTrackLink(menuTrack)}
    onOpenExternal={() => menuTrack && api.openExternalUrl(menuTrack.externalUrl)}
    {onAddToPlaylist}
  />
{/if}

<style>
  .silk-album-page {
    position: relative;
    padding: 20px 32px 84px;
    min-height: 100%;
    overflow-x: clip;
  }

  .album-shell {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 1220px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }

  .album-body-grid {
    display: grid;
    grid-template-columns: 1fr;
    gap: 28px;
    align-items: start;
  }

  .album-main-col {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }

  .album-aside {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 18px 20px;
    border-radius: 16px;
    background: rgba(255, 245, 242, 0.028);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
  }

  @media (min-width: 1080px) {
    .album-body-grid.with-aside {
      grid-template-columns: minmax(0, 1fr) 310px;
      gap: 32px;
    }
  }

  @media (min-width: 1080px) and (min-height: 680px) {
    .album-aside {
      position: sticky;
      top: 18px;
    }
  }

  .aside-artist-card {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px;
    border-radius: 12px;
    border: 1px solid rgba(255, 240, 236, 0.06);
    background: rgba(255, 245, 242, 0.03);
    text-align: left;
    cursor: pointer;
    outline: none;
    transition: background-color 150ms var(--silk-ease, ease), border-color 150ms var(--silk-ease, ease);
  }

  .aside-artist-card:hover {
    background: rgba(255, 245, 242, 0.07);
    border-color: var(--silk-divider-strong, rgba(255, 240, 236, 0.16));
  }

  .aside-artist-ava {
    width: 48px;
    height: 48px;
    border-radius: 50%;
    object-fit: cover;
    flex-shrink: 0;
    background: var(--silk-bg-surface, var(--bg-surface));
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .aside-artist-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .aside-artist-kicker {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .aside-artist-name {
    font-size: 14px;
    font-weight: 700;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .aside-artist-listeners {
    font-size: 11.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .aside-heading {
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--silk-text-muted, var(--text-muted));
    margin-bottom: 10px;
  }

  .album-facts {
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

  .fact-row dd :global(.aside-artist-link) {
    border: none;
    background: transparent;
    padding: 0;
    font-size: 12.5px;
    color: var(--silk-text-primary, var(--text-primary));
    cursor: pointer;
    outline: none;
  }

  .fact-row dd :global(.aside-artist-link:hover) {
    color: var(--album-accent-text);
    text-decoration: underline;
  }

  .aside-rel-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .aside-rel-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px;
    border-radius: 10px;
    border: none;
    background: transparent;
    text-align: left;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms var(--silk-ease, ease);
  }

  .aside-rel-item:hover {
    background: rgba(255, 245, 242, 0.06);
  }

  .aside-rel-item img,
  .aside-rel-empty {
    width: 42px;
    height: 42px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
    background: var(--silk-bg-surface, var(--bg-surface));
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .aside-rel-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .aside-rel-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .aside-rel-sub {
    font-size: 11.5px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .album-more-section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-top: 8px;
    border-top: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
  }

  .album-section-heading {
    margin: 0;
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--silk-text-primary, var(--text-primary));
  }

  .album-more-grid {
    display: flex;
    gap: 14px;
    overflow-x: auto;
    scroll-snap-type: x proximity;
    padding-bottom: 6px;
    scrollbar-width: thin;
  }

  .more-rel-card {
    flex: 0 0 152px;
    scroll-snap-align: start;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0;
    border: none;
    background: transparent;
    text-align: left;
    cursor: pointer;
    outline: none;
  }

  .more-rel-cover {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 12px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid rgba(255, 240, 236, 0.06);
  }

  .more-rel-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 280ms var(--silk-ease, ease);
  }

  .more-rel-card:hover .more-rel-cover img {
    transform: scale(1.04);
  }

  .more-rel-empty {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .more-rel-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .more-rel-sub {
    font-size: 11px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .album-atmo {
    position: absolute;
    inset: -40px -20px auto -20px;
    height: 440px;
    pointer-events: none;
    z-index: 0;
    background:
      radial-gradient(ellipse 68% 72% at 18% 22%, color-mix(in srgb, var(--album-amb-1) 28%, transparent), transparent 72%),
      radial-gradient(ellipse 56% 68% at 62% 14%, color-mix(in srgb, var(--album-amb-2) 18%, transparent), transparent 70%),
      radial-gradient(ellipse 52% 60% at 88% 36%, color-mix(in srgb, var(--album-amb-3) 14%, transparent), transparent 72%);
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
  }

  .album-top-nav,
  .album-hero,
  .album-tracks-wrap {
    position: relative;
    z-index: 1;
  }

  .album-back-btn {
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

  .album-back-btn:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .album-hero {
    display: flex;
    align-items: flex-end;
    gap: 28px;
    flex-wrap: wrap;
  }

  .album-cover-wrap {
    flex-shrink: 0;
    width: clamp(180px, 17vw, 232px);
    aspect-ratio: 1;
    border-radius: 18px;
    overflow: hidden;
    background: var(--silk-bg-surface, var(--bg-surface));
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.1));
    box-shadow: 0 22px 48px rgba(0, 0, 0, 0.45);
  }

  .album-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .album-cover-empty {
    display: grid;
    place-items: center;
    color: var(--silk-text-muted, var(--text-muted));
  }

  .album-hero-info {
    flex: 1;
    min-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .album-eyebrow {
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--album-accent-text);
  }

  .album-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: clamp(24px, 2.8vw, 38px);
    font-weight: 700;
    letter-spacing: -0.025em;
    line-height: 1.1;
    color: var(--silk-text-primary, var(--text-primary));
    word-break: break-word;
  }

  .album-meta-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 13.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .album-artist-wrap :global(.album-artist-link) {
    border: none;
    background: transparent;
    padding: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    cursor: pointer;
    outline: none;
  }

  .album-artist-wrap :global(.album-artist-link:hover) {
    color: var(--album-accent-text);
    text-decoration: underline;
  }

  .meta-dot {
    opacity: 0.55;
  }

  .album-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 6px;
  }

  .btn-album-play {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 22px;
    border-radius: 999px;
    border: none;
    background: var(--album-accent);
    color: var(--album-on-accent);
    font-size: 13.5px;
    font-weight: 700;
    cursor: pointer;
    outline: none;
    transition: transform 160ms var(--silk-ease, ease), filter 160ms var(--silk-ease, ease);
  }

  .btn-album-play:hover:not(:disabled) {
    transform: translateY(-1px);
    filter: brightness(1.06);
  }

  .btn-album-play:disabled,
  .btn-album-glass:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .btn-album-glass {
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

  .btn-album-glass:hover:not(:disabled) {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
  }

  .btn-album-glass.active {
    background: color-mix(in srgb, var(--album-accent) 16%, transparent);
    border-color: color-mix(in srgb, var(--album-accent) 32%, transparent);
    color: var(--album-accent-text);
  }

  .btn-album-icon {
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

  .btn-album-icon:hover {
    background: var(--silk-glass-pill-hover, rgba(255, 245, 242, 0.11));
    color: var(--silk-text-primary, var(--text-primary));
  }

  .album-tracks-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .album-state {
    padding: 40px 0;
    text-align: center;
    font-size: 13.5px;
    color: var(--silk-text-secondary, var(--text-secondary));
  }

  .disc-header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px 6px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--silk-text-muted, var(--text-muted));
    border-bottom: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
  }

  .album-tracklist {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .album-track-row {
    display: grid;
    grid-template-columns: 36px 1fr 58px 72px;
    align-items: center;
    gap: 12px;
    padding: 9px 12px;
    border-radius: 12px;
    outline: none;
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: auto 54px;
    transition: background-color 140ms var(--silk-ease, ease);
  }

  .album-track-row:focus,
  .album-track-row:focus:not(:focus-visible) {
    outline: none;
  }

  .album-track-row:focus-visible {
    outline: none;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--album-accent) 75%, white);
  }

  .album-track-row:hover {
    background: rgba(255, 245, 242, 0.05);
  }

  .album-track-row.active {
    background: color-mix(in srgb, var(--album-accent) 10%, transparent);
  }

  .at-num {
    display: grid;
    place-items: center;
    font-size: 13px;
    color: var(--silk-text-muted, var(--text-muted));
    font-variant-numeric: tabular-nums;
  }

  .at-eq {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 14px;
  }

  .at-eq i {
    width: 2.5px;
    border-radius: 2px;
    background: var(--album-accent-text);
    transform-origin: bottom;
    animation: albumEqBounce 0.9s ease-in-out infinite;
    transition: transform 180ms var(--silk-ease, ease);
  }

  .at-eq.paused i {
    animation-play-state: paused;
    transform: scaleY(0.42);
  }

  .at-eq i:nth-child(1) {
    height: 8px;
    animation-delay: 0s;
  }

  .at-eq i:nth-child(2) {
    height: 13px;
    animation-delay: 0.22s;
  }

  .at-eq i:nth-child(3) {
    height: 10px;
    animation-delay: 0.44s;
  }

  @keyframes albumEqBounce {
    0%,
    100% {
      transform: scaleY(0.38);
    }
    50% {
      transform: scaleY(1);
    }
  }

  .at-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .at-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .at-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: color 180ms var(--silk-ease, ease);
  }

  .album-track-row.active .at-title {
    color: var(--album-accent-text);
  }

  .at-version {
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
    white-space: nowrap;
    flex-shrink: 0;
  }

  .at-explicit {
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

  .at-sub {
    font-size: 12px;
    color: var(--silk-text-secondary, var(--text-secondary));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .at-sub :global(.at-artist-link) {
    border: none;
    background: transparent;
    padding: 0;
    font-size: 12px;
    color: var(--silk-text-secondary, var(--text-secondary));
    cursor: pointer;
    outline: none;
  }

  .at-sub :global(.at-artist-link:hover) {
    color: var(--silk-text-primary, var(--text-primary));
    text-decoration: underline;
  }

  .at-dur {
    font-size: 12.5px;
    color: var(--silk-text-muted, var(--text-muted));
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .at-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .at-icon-btn {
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

  .album-track-row:hover .at-icon-btn,
  .at-icon-btn.liked {
    opacity: 1;
  }

  .at-icon-btn:hover {
    background: rgba(255, 245, 242, 0.08);
    color: var(--silk-text-primary, var(--text-primary));
  }

  .at-icon-btn.liked {
    color: var(--album-accent-text);
  }
</style>
