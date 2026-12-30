<script lang="ts">
  import {
    Search,
    Play,
    Sparkles,
    Compass,
    Moon,
    PictureInPicture2,
    CircuitBoard,
    ListMusic,
    User,
    Disc3,
    History,
    ArrowRight,
    X,
  } from 'lucide-svelte';
  import * as api from '../api';
  import type { Playlist, SourceKind, Track } from '../types';
  import { splitTrackTitle } from '../trackTitle';

  interface CommandItem {
    id: string;
    group: string;
    title: string;
    version?: string | null;
    explicit?: boolean;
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
    enabledSources?: SourceKind[];
    sleepActive?: boolean;
    ramSaverEnabled?: boolean;
    onClose: () => void;
    onGoTab: (tab: 'details' | 'trends' | 'library' | 'playlists' | 'search' | 'recap' | 'room' | 'equalizer' | 'settings') => void;
    onPlayTrack: (track: Track, queue?: Track[], source?: string) => void;
    onOpenArtist?: (artist: string) => void;
    onOpenAlbum?: (artist: string, album: string) => void;
    onOpenPlaylist?: (playlistId: string) => void;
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
    enabledSources = ['yandex', 'soundcloud'],
    sleepActive = false,
    ramSaverEnabled = false,
    onClose,
    onGoTab,
    onPlayTrack,
    onOpenArtist = () => {},
    onOpenAlbum = () => {},
    onOpenPlaylist,
    onStartWave,
    onToggleMiniMode,
    onSetSleepTimer,
    onToggleRamSaver,
    onSearchQuery,
  }: Props = $props();

  const HISTORY_KEY = 'flowly_recent_searches';
  const CACHE_LIMIT = 20;
  const searchCache = new Map<string, Track[]>();

  let query = $state('');
  let selectedIdx = $state(0);
  let inputEl: HTMLInputElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();
  let liveTracks = $state<Track[]>([]);
  let liveLoading = $state(false);
  let searchSeq = 0;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  let searchHistory = $state<string[]>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(HISTORY_KEY) : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed)) return parsed.filter((x): x is string => typeof x === 'string').slice(0, 8);
        }
      } catch {
        // ignore
      }
      return [];
    })()
  );

  function pushSearchHistory(q: string) {
    const clean = q.trim();
    if (clean.length < 2) return;
    searchHistory = [clean, ...searchHistory.filter((h) => h.toLowerCase() !== clean.toLowerCase())].slice(0, 8);
    try {
      if (typeof localStorage !== 'undefined') localStorage.setItem(HISTORY_KEY, JSON.stringify(searchHistory));
    } catch {
      // ignore
    }
  }

  function removeHistoryItem(target: string, e: MouseEvent) {
    e.stopPropagation();
    searchHistory = searchHistory.filter((h) => h !== target);
    try {
      if (typeof localStorage !== 'undefined') localStorage.setItem(HISTORY_KEY, JSON.stringify(searchHistory));
    } catch {
      // ignore
    }
  }

  function clearHistory() {
    searchHistory = [];
    try {
      if (typeof localStorage !== 'undefined') localStorage.removeItem(HISTORY_KEY);
    } catch {
      // ignore
    }
  }

  function formatDuration(sec: number): string {
    if (!sec || !Number.isFinite(sec)) return '';
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }

  $effect(() => {
    if (open) {
      query = '';
      selectedIdx = 0;
      liveTracks = [];
      liveLoading = false;
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(HISTORY_KEY) : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed)) searchHistory = parsed.filter((x): x is string => typeof x === 'string').slice(0, 8);
        }
      } catch {
        // ignore
      }
      setTimeout(() => inputEl?.focus(), 10);
    } else if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
      searchSeq++;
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

    const cacheKey = `${enabledSources.join(',')}::${q.toLowerCase()}`;
    const cached = searchCache.get(cacheKey);
    if (cached) {
      searchSeq++;
      liveTracks = cached;
      liveLoading = false;
      return;
    }

    const seq = ++searchSeq;
    liveLoading = true;
    searchTimer = setTimeout(async () => {
      searchTimer = null;
      try {
        const groups = await api.searchGrouped(q, enabledSources.length === 1 ? enabledSources[0] : null);
        if (seq !== searchSeq) return;
        const merged: Track[] = [];
        const seen = new Set<string>();
        for (const g of groups) {
          if (!enabledSources.includes(g.source)) continue;
          for (const t of g.tracks) {
            if (!seen.has(t.id)) {
              seen.add(t.id);
              merged.push(t);
            }
          }
        }
        const top = merged.slice(0, 12);
        if (searchCache.size >= CACHE_LIMIT) {
          const oldest = searchCache.keys().next().value;
          if (oldest !== undefined) searchCache.delete(oldest);
        }
        searchCache.set(cacheKey, top);
        liveTracks = top;
      } catch {
        if (seq === searchSeq) liveTracks = [];
      } finally {
        if (seq === searchSeq) liveLoading = false;
      }
    }, 220);
  });

  const baseItems = $derived.by((): CommandItem[] => {
    const navs: CommandItem[] = [
      { id: 'nav-details', group: 'Навигация', title: 'Сейчас играет', subtitle: 'Плеер, волна и очередь', keywords: 'плеер details играет сейчас', icon: 'nav', run: () => onGoTab('details') },
      { id: 'nav-library', group: 'Навигация', title: 'Медиатека', subtitle: 'Любимые треки, альбомы и артисты', keywords: 'медиатека лайки библиотека library', icon: 'nav', run: () => onGoTab('library') },
      { id: 'nav-playlists', group: 'Навигация', title: 'Плейлисты', subtitle: 'Коллекции и подборки', keywords: 'плейлисты playlists', icon: 'nav', run: () => onGoTab('playlists') },
      { id: 'nav-trends', group: 'Навигация', title: 'Тренды', subtitle: 'Чарты, новинки, волны', keywords: 'тренды чарты новинки trends', icon: 'nav', run: () => onGoTab('trends') },
      { id: 'nav-search', group: 'Навигация', title: 'Поиск', subtitle: 'Полная страница результатов', keywords: 'поиск search найти', icon: 'search', run: () => onGoTab('search') },
      { id: 'nav-recap', group: 'Навигация', title: 'Итоги', subtitle: 'Статистика прослушиваний', keywords: 'итоги статистика год recap', icon: 'nav', run: () => onGoTab('recap') },
      { id: 'nav-room', group: 'Навигация', title: 'Jam-комната', subtitle: 'Совместное прослушивание', keywords: 'jam комната вместе room', icon: 'nav', run: () => onGoTab('room') },
      { id: 'nav-eq', group: 'Навигация', title: 'Эквалайзер', subtitle: '10-полосный EQ и эффекты', keywords: 'эквалайзер звук eq', icon: 'nav', run: () => onGoTab('equalizer') },
      { id: 'nav-settings', group: 'Навигация', title: 'Настройки', subtitle: 'Сервисы, темы, хоткеи, бэкап', keywords: 'настройки темы хоткеи settings', icon: 'nav', run: () => onGoTab('settings') },
    ];

    const actions: CommandItem[] = [
      { id: 'act-wave', group: 'Действия', title: 'Запустить Мою волну', subtitle: 'Персональный поток музыки', keywords: 'волна радио wave', icon: 'action', run: () => onStartWave() },
      { id: 'act-mini', group: 'Действия', title: 'Мини-плеер', subtitle: 'Компактное окно поверх всех окон', keywords: 'мини плеер mini pip', icon: 'action', run: () => onToggleMiniMode() },
      { id: 'act-sleep-15', group: 'Действия', title: 'Таймер сна: 15 минут', subtitle: 'Плавное затухание и пауза', keywords: 'таймер сна 15 sleep', icon: 'action', run: () => onSetSleepTimer(15) },
      { id: 'act-sleep-30', group: 'Действия', title: 'Таймер сна: 30 минут', subtitle: 'Плавное затухание и пауза', keywords: 'таймер сна 30 sleep', icon: 'action', run: () => onSetSleepTimer(30) },
      ...(sleepActive
        ? [{ id: 'act-sleep-off', group: 'Действия', title: 'Отключить таймер сна', keywords: 'отключить таймер сна sleep off', icon: 'action' as const, run: () => onSetSleepTimer(null) }]
        : []),
      {
        id: 'act-ram',
        group: 'Действия',
        title: ramSaverEnabled ? 'Выключить экономию ОЗУ' : 'Включить экономию ОЗУ',
        subtitle: 'Снижение нагрузки на анимации и фон',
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

    if (!q) {
      if (searchHistory.length > 0) {
        for (const h of searchHistory.slice(0, 5)) {
          list.push({
            id: `hist-${h}`,
            group: 'Недавний поиск',
            title: h,
            subtitle: 'Открыть результаты',
            keywords: '',
            icon: 'history',
            run: () => {
              pushSearchHistory(h);
              onSearchQuery(h);
            },
          });
        }
      }
      for (const item of baseItems.slice(0, 8)) {
        list.push(item);
      }
      return list;
    }

    if (q.length >= 2) {
      const seenArtists = new Set<string>();
      const seenAlbums = new Set<string>();
      const localMatches = likedTracks
        .filter((tr) => {
          const parsed = splitTrackTitle(tr);
          return parsed.title.toLowerCase().includes(q) || tr.artist.toLowerCase().includes(q);
        })
        .slice(0, 4);

      const combinedTracks: Track[] = [];
      const seenTrackIds = new Set<string>();
      for (const tr of [...localMatches, ...liveTracks]) {
        if (!seenTrackIds.has(tr.id)) {
          seenTrackIds.add(tr.id);
          combinedTracks.push(tr);
        }
      }

      // Artists (real portraits)
      for (const tr of combinedTracks) {
        const firstArtist = tr.artist.split(/[,&]/)[0]?.trim();
        if (firstArtist && firstArtist.toLowerCase().includes(q) && !seenArtists.has(firstArtist.toLowerCase()) && seenArtists.size < 3) {
          seenArtists.add(firstArtist.toLowerCase());
          list.push({
            id: `art-${firstArtist}`,
            group: 'Артисты',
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
      }

      // Tracks (real covers + versions)
      for (const tr of combinedTracks.slice(0, 6)) {
        const parsed = splitTrackTitle(tr);
        const dur = formatDuration(tr.duration);
        list.push({
          id: `tr-${tr.id}`,
          group: 'Треки',
          title: parsed.title,
          version: parsed.version,
          explicit: tr.explicit,
          subtitle: dur ? `${tr.artist} · ${dur}` : tr.artist,
          artwork: tr.artwork,
          keywords: '',
          icon: 'track',
          run: () => {
            pushSearchHistory(query);
            onPlayTrack(tr, combinedTracks, 'Из Spotlight');
          },
        });
      }

      // Albums (real square covers)
      for (const tr of combinedTracks) {
        if (tr.album && (tr.album.toLowerCase().includes(q) || tr.artist.toLowerCase().includes(q))) {
          const albKey = `${tr.artist.toLowerCase()}::${tr.album.toLowerCase()}`;
          if (!seenAlbums.has(albKey) && seenAlbums.size < 3) {
            seenAlbums.add(albKey);
            list.push({
              id: `alb-${tr.id}`,
              group: 'Альбомы',
              title: tr.album,
              subtitle: tr.releaseYear ? `${tr.artist} · ${tr.releaseYear}` : tr.artist,
              artwork: tr.artwork,
              keywords: '',
              icon: 'album',
              run: () => {
                pushSearchHistory(query);
                onOpenAlbum(tr.artist, tr.album!);
              },
            });
          }
        }
      }

      // Playlists (real covers)
      let plHits = 0;
      for (const pl of playlists) {
        if (pl.title.toLowerCase().includes(q)) {
          list.push({
            id: `pl-${pl.id}`,
            group: 'Плейлисты',
            title: pl.title,
            subtitle: `${pl.tracks.length} треков`,
            artwork: pl.artwork || pl.tracks[0]?.artwork || null,
            keywords: '',
            icon: 'playlist',
            run: () => {
              pushSearchHistory(query);
              if (onOpenPlaylist) {
                onOpenPlaylist(pl.id);
              } else if (pl.tracks[0]) {
                onPlayTrack(pl.tracks[0], pl.tracks, 'Из плейлиста');
              } else {
                onGoTab('playlists');
              }
            },
          });
          plHits += 1;
          if (plHits >= 3) break;
        }
      }
    }

    // Matching commands/navigation
    for (const item of baseItems) {
      if (item.title.toLowerCase().includes(q) || (item.subtitle?.toLowerCase().includes(q) ?? false) || item.keywords.includes(q)) {
        list.push(item);
      }
    }

    // Quick jump to full SearchView
    list.push({
      id: 'search-all',
      group: 'Полный поиск',
      title: liveLoading ? `Ищем «${query.trim()}»…` : `Все результаты для «${query.trim()}»`,
      subtitle: 'Открыть страницу поиска по всем источникам',
      keywords: '',
      icon: 'search',
      run: () => {
        pushSearchHistory(query);
        onSearchQuery(query.trim());
      },
    });

    return list.slice(0, 18);
  });

  $effect(() => {
    if (selectedIdx >= filteredItems.length) {
      selectedIdx = Math.max(0, filteredItems.length - 1);
    }
  });

  function scrollSelectedIntoView(idx: number) {
    requestAnimationFrame(() => {
      const btn = listEl?.querySelectorAll<HTMLElement>('.cp-item')[idx];
      btn?.scrollIntoView({ block: 'nearest' });
    });
  }

  function executeItem(item: CommandItem) {
    onClose();
    item.run();
  }

  function submitFullSearch() {
    const clean = query.trim();
    if (!clean) return;
    pushSearchHistory(clean);
    onClose();
    onSearchQuery(clean);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredItems.length > 0) {
        selectedIdx = (selectedIdx + 1) % filteredItems.length;
        scrollSelectedIntoView(selectedIdx);
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredItems.length > 0) {
        selectedIdx = (selectedIdx - 1 + filteredItems.length) % filteredItems.length;
        scrollSelectedIntoView(selectedIdx);
      }
    } else if (e.key === 'Enter' && e.shiftKey && query.trim()) {
      e.preventDefault();
      submitFullSearch();
    } else if (e.key === 'Enter') {
      const target = filteredItems[selectedIdx];
      if (target) {
        e.preventDefault();
        executeItem(target);
      } else if (query.trim()) {
        e.preventDefault();
        submitFullSearch();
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
    <div class="cp-modal" role="dialog" aria-modal="true" aria-label="Быстрый поиск и команды">
      <div class="cp-input-row">
        <Search size={17} class="cp-search-ic" />
        <input
          bind:this={inputEl}
          type="text"
          bind:value={query}
          placeholder="Треки, артисты, альбомы, плейлисты или команды..."
        />
        {#if query}
          <button
            type="button"
            class="cp-clear"
            onclick={() => {
              query = '';
              inputEl?.focus();
            }}
            aria-label="Очистить"
          >
            <X size={14} />
          </button>
        {/if}
        <kbd class="cp-kbd">Esc</kbd>
      </div>

      <div class="cp-list" bind:this={listEl}>
        {#if !query.trim() && searchHistory.length > 0}
          <div class="cp-section-bar">
            <span>Недавний поиск</span>
            <button type="button" class="cp-clear-hist" onclick={clearHistory}>Очистить</button>
          </div>
        {/if}

        {#if filteredItems.length === 0}
          <div class="cp-empty">Ничего не найдено</div>
        {:else}
          {#each filteredItems as item, idx (item.id)}
            <div
              class="cp-item"
              class:selected={idx === selectedIdx}
              role="button"
              tabindex="-1"
              onmouseenter={() => (selectedIdx = idx)}
              onclick={() => executeItem(item)}
              onkeydown={(e) => {
                if (e.key === 'Enter') executeItem(item);
              }}
            >
              <span class="cp-icon" class:round={item.icon === 'artist'}>
                {#if item.artwork}
                  <img class="cp-art" src={item.artwork} alt="" loading="lazy" decoding="async" />
                {:else if item.icon === 'track'}
                  <Play size={13} fill="currentColor" />
                {:else if item.icon === 'artist'}
                  <User size={14} />
                {:else if item.icon === 'album'}
                  <Disc3 size={14} />
                {:else if item.icon === 'history'}
                  <History size={13} />
                {:else if item.icon === 'playlist'}
                  <ListMusic size={14} />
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
                <span class="cp-title-row">
                  <span class="cp-title">{item.title}</span>
                  {#if item.version}
                    <span class="cp-version">({item.version})</span>
                  {/if}
                  {#if item.explicit}
                    <span class="cp-exp" title="Explicit">E</span>
                  {/if}
                </span>
                {#if item.subtitle}
                  <span class="cp-sub">{item.subtitle}</span>
                {/if}
              </span>
              {#if item.icon === 'history'}
                <button
                  type="button"
                  class="cp-hist-del"
                  aria-label="Удалить из истории"
                  onclick={(e) => removeHistoryItem(item.title, e)}
                >
                  <X size={12} />
                </button>
              {/if}
              <span class="cp-group">{item.group}</span>
            </div>
          {/each}
        {/if}
      </div>

      <div class="cp-footer">
        <div class="cp-hints">
          <span><kbd>↑↓</kbd> выбор</span>
          <span><kbd>Enter</kbd> открыть</span>
          {#if query.trim()}
            <span><kbd>Shift+Enter</kbd> все результаты</span>
          {/if}
        </div>
        {#if query.trim()}
          <button type="button" class="cp-full-btn" onclick={submitFullSearch}>
            <span>Полные результаты</span>
            <ArrowRight size={13} />
          </button>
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
    background: rgba(8, 6, 7, 0.64);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: min(12vh, 96px);
    animation: tabIn var(--dur-silk-fast, 145ms) ease-out;
  }

  .cp-modal {
    width: min(660px, calc(100vw - 32px));
    border-radius: 20px;
    border: 1px solid rgba(255, 240, 236, 0.14);
    background: rgba(19, 15, 17, 0.96);
    box-shadow: 0 28px 80px rgba(0, 0, 0, 0.72), inset 0 1px 0 rgba(255, 240, 236, 0.08);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    animation: modalPop var(--dur-silk-base, 220ms) var(--ease-silk-out, cubic-bezier(0.16, 1, 0.3, 1));
  }

  .cp-input-row {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 15px 18px;
    border-bottom: 1px solid rgba(255, 240, 236, 0.08);
    color: var(--accent-text, var(--accent));
  }

  .cp-input-row input {
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 15px;
    outline: none;
  }

  .cp-input-row input::placeholder {
    color: var(--text-muted);
  }

  .cp-clear {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    border: none;
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .cp-clear:hover {
    background: rgba(255, 255, 255, 0.14);
    color: var(--text-primary);
  }

  .cp-kbd {
    font-size: 10.5px;
    font-family: inherit;
    padding: 2px 7px;
    border-radius: 6px;
    border: 1px solid rgba(255, 240, 236, 0.14);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-muted);
  }

  .cp-section-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 12px 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.03em;
    color: var(--text-muted);
  }

  .cp-clear-hist {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 6px;
  }

  .cp-clear-hist:hover {
    color: var(--accent-text, var(--accent));
    background: rgba(255, 255, 255, 0.05);
  }

  .cp-list {
    max-height: min(420px, 56vh);
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cp-item {
    border: none;
    background: transparent;
    color: var(--text-primary);
    padding: 8px 11px;
    border-radius: 12px;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
    cursor: pointer;
    transition: background-color 120ms ease;
  }

  .cp-item.selected {
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.05));
  }

  .cp-icon {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--accent-text, var(--accent));
    display: grid;
    place-items: center;
    flex-shrink: 0;
    overflow: hidden;
  }

  .cp-icon.round {
    border-radius: 50%;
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
    gap: 2px;
  }

  .cp-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .cp-title {
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cp-version {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .cp-exp {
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

  .cp-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cp-hist-del {
    border: none;
    background: transparent;
    color: var(--text-muted);
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .cp-hist-del:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .cp-group {
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.04);
  }

  .cp-empty {
    padding: 28px;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }

  .cp-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 16px;
    border-top: 1px solid rgba(255, 240, 236, 0.08);
    background: rgba(255, 255, 255, 0.02);
  }

  .cp-hints {
    display: flex;
    align-items: center;
    gap: 14px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cp-hints kbd {
    font-family: inherit;
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid rgba(255, 240, 236, 0.14);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    margin-right: 4px;
  }

  .cp-full-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: none;
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.05));
    color: var(--accent-text, var(--accent));
    padding: 5px 11px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .cp-full-btn:hover {
    background: color-mix(in srgb, var(--accent) 26%, rgba(255, 255, 255, 0.08));
  }

  :is(button, [role='button']):focus:not(:focus-visible) {
    outline: none;
  }

  :is(button, [role='button']):focus-visible {
    outline: 2px solid color-mix(in srgb, var(--accent) 72%, #fff);
    outline-offset: 2px;
  }
</style>
