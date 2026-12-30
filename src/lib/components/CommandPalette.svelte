<script lang="ts">
  import { Search, Play, Sparkles, Compass, Moon, PictureInPicture2, CircuitBoard, ListMusic, User, Disc3, History } from 'lucide-svelte';
  import * as api from '../api';
  import type { Playlist, Track } from '../types';
  import { formatTrackTitle } from '../trackTitle';

  interface CommandItem {
    id: string;
    group: string;
    title: string;
    subtitle?: string;
    artwork?: string | null;
    keywords: string;
    icon: 'nav' | 'action' | 'track' | 'playlist' | 'search' | 'artist' | 'album' | 'history';
    run: () => void;
  }

  interface Props {
    open: boolean;
    likedTracks?: Track[];
    playlists?: Playlist[];
    sleepActive?: boolean;
    ramSaverEnabled?: boolean;
    onClose: () => void;
    onGoTab: (tab: 'details' | 'trends' | 'library' | 'playlists' | 'search' | 'recap' | 'room' | 'equalizer' | 'settings') => void;
    onPlayTrack: (track: Track, queue?: Track[], source?: string) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenAlbum?: (artist: string, album: string) => void;
    onStartWave: () => void;
    onToggleMiniMode: () => void;
    onSetSleepTimer: (minutes: number | 'track-end' | null) => void;
    onToggleRamSaver: () => void;
    onSearchQuery: (q: string) => void;
  }

  let {
    open,
    likedTracks = [],
    playlists = [],
    sleepActive = false,
    ramSaverEnabled = false,
    onClose,
    onGoTab,
    onPlayTrack,
    onOpenArtist = () => {},
    onOpenAlbum = () => {},
    onStartWave,
    onToggleMiniMode,
    onSetSleepTimer,
    onToggleRamSaver,
    onSearchQuery,
  }: Props = $props();

  const HISTORY_KEY = 'flowly_search_history_v1';
  let query = $state('');
  let selectedIdx = $state(0);
  let inputEl: HTMLInputElement | undefined = $state();
  let liveTracks = $state<Track[]>([]);
  let liveLoading = $state(false);
  let searchSeq = 0;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let searchHistory = $state<string[]>((() => {
    try {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(HISTORY_KEY) : null;
      return raw ? (JSON.parse(raw) as string[]).slice(0, 6) : [];
    } catch {
      return [];
    }
  })());

  function pushSearchHistory(q: string) {
    const clean = q.trim();
    if (clean.length < 2) return;
    searchHistory = [clean, ...searchHistory.filter((h) => h.toLowerCase() !== clean.toLowerCase())].slice(0, 6);
    try {
      if (typeof localStorage !== 'undefined') localStorage.setItem(HISTORY_KEY, JSON.stringify(searchHistory));
    } catch {}
  }

  $effect(() => {
    if (open) {
      query = '';
      selectedIdx = 0;
      liveTracks = [];
      liveLoading = false;
      setTimeout(() => inputEl?.focus(), 10);
    } else if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
  });

  $effect(() => {
    if (!open) return;
    const q = query.trim();
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
    if (q.length < 2) {
      searchSeq++;
      liveTracks = [];
      liveLoading = false;
      return;
    }
    const seq = ++searchSeq;
    liveLoading = true;
    searchTimer = setTimeout(async () => {
      searchTimer = null;
      try {
        const groups = await api.searchGrouped(q, null);
        if (seq !== searchSeq) return;
        const merged: Track[] = [];
        const seen = new Set<string>();
        for (const g of groups) {
          for (const t of g.tracks) {
            if (!seen.has(t.id)) {
              seen.add(t.id);
              merged.push(t);
            }
          }
        }
        liveTracks = merged.slice(0, 10);
      } catch {
        if (seq === searchSeq) liveTracks = [];
      } finally {
        if (seq === searchSeq) liveLoading = false;
      }
    }, 220);
  });

  const baseItems = $derived.by((): CommandItem[] => {
    const navs: CommandItem[] = [
      { id: 'nav-details', group: 'Навигация', title: 'Плеер', subtitle: 'Текущий трек и очередь', keywords: 'плеер details играет', icon: 'nav', run: () => onGoTab('details') },
      { id: 'nav-trends', group: 'Навигация', title: 'Тренды', subtitle: 'Чарты, новинки, волны', keywords: 'тренды чарты новинки trends', icon: 'nav', run: () => onGoTab('trends') },
      { id: 'nav-library', group: 'Навигация', title: 'Медиатека', subtitle: 'Любимые треки и локалка', keywords: 'медиатека лайки библиотека library', icon: 'nav', run: () => onGoTab('library') },
      { id: 'nav-playlists', group: 'Навигация', title: 'Плейлисты', subtitle: 'Коллекции и подборки', keywords: 'плейлисты playlists', icon: 'nav', run: () => onGoTab('playlists') },
      { id: 'nav-recap', group: 'Навигация', title: 'Итоги', subtitle: 'Статистика и звания', keywords: 'итоги статистика год recap', icon: 'nav', run: () => onGoTab('recap') },
      { id: 'nav-room', group: 'Навигация', title: 'Jam-комната', subtitle: 'Совместное прослушивание', keywords: 'jam комната вместе room', icon: 'nav', run: () => onGoTab('room') },
      { id: 'nav-eq', group: 'Навигация', title: 'Эквалайзер', subtitle: '10-полосный EQ и эффекты', keywords: 'эквалайзер звук eq', icon: 'nav', run: () => onGoTab('equalizer') },
      { id: 'nav-settings', group: 'Навигация', title: 'Настройки', subtitle: 'Сервисы, темы, хоткеи, бэкап', keywords: 'настройки темы хоткеи settings', icon: 'nav', run: () => onGoTab('settings') },
    ];

    const actions: CommandItem[] = [
      { id: 'act-wave', group: 'Действия', title: 'Запустить Мою волну', subtitle: 'Бесконечный поток рекомендаций', keywords: 'волна радио wave', icon: 'action', run: () => onStartWave() },
      { id: 'act-mini', group: 'Действия', title: 'Переключить мини-плеер', subtitle: 'Компактное окно поверх всех окон', keywords: 'мини плеер mini pip', icon: 'action', run: () => onToggleMiniMode() },
      { id: 'act-sleep-15', group: 'Действия', title: 'Таймер сна: 15 минут', subtitle: 'Плавное затухание и пауза', keywords: 'таймер сна 15 sleep', icon: 'action', run: () => onSetSleepTimer(15) },
      { id: 'act-sleep-30', group: 'Действия', title: 'Таймер сна: 30 минут', subtitle: 'Плавное затухание и пауза', keywords: 'таймер сна 30 sleep', icon: 'action', run: () => onSetSleepTimer(30) },
      { id: 'act-sleep-60', group: 'Действия', title: 'Таймер сна: 60 минут', subtitle: 'Плавное затухание и пауза', keywords: 'таймер сна 60 sleep', icon: 'action', run: () => onSetSleepTimer(60) },
      ...(sleepActive
        ? [{ id: 'act-sleep-off', group: 'Действия', title: 'Отключить таймер сна', keywords: 'отключить таймер сна sleep off', icon: 'action' as const, run: () => onSetSleepTimer(null) }]
        : []),
      {
        id: 'act-ram',
        group: 'Действия',
        title: ramSaverEnabled ? 'Выключить режим экономии ОЗУ' : 'Включить режим экономии ОЗУ',
        subtitle: 'Заморозка анимаций и выгрузка фонов',
        keywords: 'экономия озу память ram',
        icon: 'action',
        run: () => onToggleRamSaver(),
      },
    ];

    return [...actions, ...navs];
  });

  const filteredItems = $derived.by((): CommandItem[] => {
    const q = query.trim().toLowerCase();
    const list: CommandItem[] = [];

    if (!q && searchHistory.length > 0) {
      for (const h of searchHistory) {
        list.push({
          id: `hist-${h}`,
          group: 'Недавний поиск',
          title: h,
          keywords: '',
          icon: 'history',
          run: () => onSearchQuery(h),
        });
      }
    }

    for (const item of baseItems) {
      if (!q || item.title.toLowerCase().includes(q) || (item.subtitle?.toLowerCase().includes(q) ?? false) || item.keywords.includes(q)) {
        list.push(item);
      }
    }

    if (q.length >= 2) {
      const seenArtists = new Set<string>();
      const seenAlbums = new Set<string>();
      const combinedTracks = [...likedTracks.filter((tr) => formatTrackTitle(tr).toLowerCase().includes(q) || tr.artist.toLowerCase().includes(q)).slice(0, 4), ...liveTracks];
      const seenTrackIds = new Set<string>();

      for (const tr of combinedTracks) {
        const firstArtist = tr.artist.split(/[,&]/)[0]?.trim();
        if (firstArtist && firstArtist.toLowerCase().includes(q) && !seenArtists.has(firstArtist.toLowerCase()) && seenArtists.size < 3) {
          seenArtists.add(firstArtist.toLowerCase());
          list.push({
            id: `art-${firstArtist}`,
            group: 'Исполнители',
            title: firstArtist,
            subtitle: 'Профиль исполнителя',
            artwork: tr.artwork,
            keywords: '',
            icon: 'artist',
            run: () => {
              pushSearchHistory(query);
              onOpenArtist(firstArtist);
            },
          });
        }
        if (tr.album && tr.album.toLowerCase().includes(q) && !seenAlbums.has(`${tr.artist}::${tr.album}`) && seenAlbums.size < 2) {
          seenAlbums.add(`${tr.artist}::${tr.album}`);
          list.push({
            id: `alb-${tr.id}`,
            group: 'Альбомы',
            title: tr.album,
            subtitle: tr.artist,
            artwork: tr.artwork,
            keywords: '',
            icon: 'album',
            run: () => {
              pushSearchHistory(query);
              onOpenAlbum(tr.artist, tr.album);
            },
          });
        }
        if (!seenTrackIds.has(tr.id) && seenTrackIds.size < 8) {
          seenTrackIds.add(tr.id);
          list.push({
            id: `tr-${tr.id}`,
            group: 'Треки',
            title: formatTrackTitle(tr),
            subtitle: tr.artist,
            artwork: tr.artwork,
            keywords: '',
            icon: 'track',
            run: () => {
              pushSearchHistory(query);
              onPlayTrack(tr, combinedTracks, 'Из быстрого поиска');
            },
          });
        }
      }

      let plHits = 0;
      for (const pl of playlists) {
        if (pl.title.toLowerCase().includes(q)) {
          list.push({
            id: `pl-${pl.id}`,
            group: 'Плейлисты',
            title: pl.title,
            subtitle: `${pl.tracks.length} треков`,
            artwork: pl.artwork,
            keywords: '',
            icon: 'playlist',
            run: () => {
              pushSearchHistory(query);
              if (pl.tracks[0]) onPlayTrack(pl.tracks[0], pl.tracks, 'Из плейлиста');
              else onGoTab('playlists');
            },
          });
          plHits += 1;
          if (plHits >= 3) break;
        }
      }

      list.push({
        id: 'search-all',
        group: 'Поиск',
        title: liveLoading ? `Ищем «${query.trim()}»…` : `Искать «${query.trim()}» во всех источниках`,
        subtitle: 'Яндекс Музыка, SoundCloud и медиатека',
        keywords: '',
        icon: 'search',
        run: () => {
          pushSearchHistory(query);
          onSearchQuery(query.trim());
        },
      });
    }

    return list.slice(0, 16);
  });

  $effect(() => {
    if (selectedIdx >= filteredItems.length) {
      selectedIdx = Math.max(0, filteredItems.length - 1);
    }
  });

  function executeItem(item: CommandItem) {
    onClose();
    item.run();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredItems.length > 0) selectedIdx = (selectedIdx + 1) % filteredItems.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredItems.length > 0) selectedIdx = (selectedIdx - 1 + filteredItems.length) % filteredItems.length;
    } else if (e.key === 'Enter') {
      const target = filteredItems[selectedIdx];
      if (target) {
        e.preventDefault();
        executeItem(target);
      }
    }
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="cp-backdrop"
    onmousedown={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
    onkeydown={handleKeydown}
  >
    <div class="cp-modal" role="dialog" aria-modal="true" aria-label="Быстрые команды">
      <div class="cp-input-row">
        <Search size={16} />
        <input
          bind:this={inputEl}
          type="text"
          bind:value={query}
          placeholder="Команда, раздел, трек или поиск..."
        />
        <kbd class="cp-kbd">Esc</kbd>
      </div>
      <div class="cp-list">
        {#if filteredItems.length === 0}
          <div class="cp-empty">Ничего не найдено</div>
        {:else}
          {#each filteredItems as item, idx (item.id)}
            <button
              type="button"
              class="cp-item"
              class:selected={idx === selectedIdx}
              onmouseenter={() => (selectedIdx = idx)}
              onclick={() => executeItem(item)}
            >
              <span class="cp-icon">
                {#if item.artwork}
                  <img class="cp-art" src={item.artwork} alt="" />
                {:else if item.icon === 'track'}
                  <Play size={13} fill="currentColor" />
                {:else if item.icon === 'artist'}
                  <User size={13} />
                {:else if item.icon === 'album'}
                  <Disc3 size={13} />
                {:else if item.icon === 'history'}
                  <History size={13} />
                {:else if item.icon === 'playlist'}
                  <ListMusic size={13} />
                {:else if item.icon === 'search'}
                  <Search size={13} />
                {:else if item.id.startsWith('act-sleep')}
                  <Moon size={13} />
                {:else if item.id === 'act-mini'}
                  <PictureInPicture2 size={13} />
                {:else if item.id === 'act-ram'}
                  <CircuitBoard size={13} />
                {:else if item.icon === 'action'}
                  <Sparkles size={13} />
                {:else}
                  <Compass size={13} />
                {/if}
              </span>
              <span class="cp-text">
                <span class="cp-title">{item.title}</span>
                {#if item.subtitle}
                  <span class="cp-sub">{item.subtitle}</span>
                {/if}
              </span>
              <span class="cp-group">{item.group}</span>
            </button>
          {/each}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .cp-backdrop {
    position: fixed;
    inset: 0;
    z-index: 9500;
    background: rgba(6, 7, 12, 0.62);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: min(14vh, 110px);
    animation: tabIn 140ms ease-out;
  }

  .cp-modal {
    width: min(620px, calc(100vw - 32px));
    border-radius: 18px;
    border: 1px solid var(--border-strong);
    background: rgba(20, 16, 18, 0.94);
    backdrop-filter: var(--glass-blur-heavy);
    box-shadow: 0 28px 70px rgba(0, 0, 0, 0.72), var(--glass-highlight);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    animation: modalPop 180ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .cp-input-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 13px 16px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .cp-input-row input {
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 14px;
    outline: none;
  }

  .cp-kbd {
    font-size: 10.5px;
    font-family: inherit;
    padding: 2px 6px;
    border-radius: 5px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-muted);
  }

  .cp-list {
    max-height: 360px;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cp-item {
    border: none;
    background: transparent;
    color: var(--text-primary);
    padding: 9px 12px;
    border-radius: 10px;
    display: flex;
    align-items: center;
    gap: 11px;
    text-align: left;
    cursor: pointer;
  }

  .cp-item.selected {
    background: color-mix(in srgb, var(--accent) 18%, rgba(255, 255, 255, 0.06));
  }

  .cp-icon {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--accent-text, var(--accent));
    display: grid;
    place-items: center;
    flex-shrink: 0;
    overflow: hidden;
  }

  .cp-art {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .cp-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .cp-title {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cp-sub {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cp-group {
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .cp-empty {
    padding: 24px;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }
</style>
