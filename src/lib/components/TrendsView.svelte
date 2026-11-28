<script lang="ts">
  // Вкладка «Тренды» («Для вас и Тренды» Яндекса): серверные блоки лендинга.
  // Скелет задаёт порядок и вкладки, каждый блок грузится отдельно по source.uri.
  import { Flame, Play, ArrowUp, ArrowDown, Sparkles, ExternalLink } from 'lucide-svelte';
  import * as api from '../api';
  import type { LandingBlock, LandingBlockDef, LandingCard, LandingSkeleton } from '../types';
  import { behavior } from '../behavior.svelte';
  import { ensureAiTracks, isAiTrack } from '../aiTag.svelte';
  import AiBadge from './AiBadge.svelte';

  interface Props {
    onPlayTrack: (track: import('../types').Track, queue?: import('../types').Track[], source?: string) => void;
    onOpenArtist: (artist: string) => void;
  }

  let { onPlayTrack, onOpenArtist }: Props = $props();

  // Подпись источника по типу блока (для «откуда играет» на главной)
  function blockLabel(kind: string): string {
    if (kind.startsWith('CHART')) return 'Из чарта';
    if (kind.includes('NEW_RELEASES')) return 'Из новинок';
    if (kind.includes('PLAYLIST')) return 'Из плейлиста';
    if (kind.includes('WAVES')) return 'Из волн';
    return 'Из трендов';
  }

  let skeleton = $state<LandingSkeleton | null>(null);
  let loading = $state(true);
  let error = $state('');
  let selectedTab = $state(0);
  // Выбранная внутренняя вкладка блока («В стиле»): id блока → индекс
  let blockTab = $state<Record<string, number>>({});
  // Кэш промисов блоков: ключ kind|uri, чтобы {#await} не перезапрашивал на каждом рендере
  const blockCache = new Map<string, Promise<LandingBlock | null>>();

  function getBlock(def: LandingBlockDef): Promise<LandingBlock | null> {
    const key = `${def.kind}|${def.uri}`;
    let p = blockCache.get(key);
    if (!p) {
      p = api.trendsBlock(def.kind, def.uri ?? '');
      blockCache.set(key, p);
    }
    return p;
  }

  $effect(() => {
    let cancelled = false;
    loading = true;
    error = '';
    api
      .trendsSkeleton()
      .then((sk) => {
        if (cancelled) return;
        skeleton = sk;
        selectedTab = sk?.selected ?? 0;
        loading = false;
      })
      .catch(() => {
        if (!cancelled) {
          error = 'Не удалось загрузить Тренды';
          loading = false;
        }
      });
    return () => {
      cancelled = true;
    };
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

  async function openCard(card: LandingCard, label: string) {
    const [kind, arg] = card.target.split(/:(.+)/);
    switch (kind) {
      case 'album': {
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
      case 'url': {
        if (arg) void api.openExternalUrl(arg);
        break;
      }
      default:
        // station:/tag:/landing: — пока открываем страницу Яндекса, если есть ссылка
        break;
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
    </div>
  {:else if skeleton}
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
          {#if block && (block.cards.length > 0 || block.tracks.length > 0)}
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
        <button
          type="button"
          class="tl-row"
          onclick={() => onPlayTrack(tr, block.tracks, blockLabel(def.kind))}
        >
          {#if def.kind === 'CHART_TRACKS'}
            <span class="tl-pos">{block.chart[i]?.[0] ?? i + 1}</span>
            {#if TrendIcon}
              <span class="tl-trend t{trendT}"><TrendIcon size={11} /></span>
            {:else}
              <span class="tl-trend"></span>
            {/if}
          {:else}
            <img class="tl-cover" src={tr.artwork} alt="" loading="lazy" />
          {/if}
          <span class="tl-meta">
            <span class="tl-title">
              {tr.title}
              <AiBadge show={behavior.aiLabels && isAiTrack(tr.id)} />
            </span>
            <span class="tl-artist">
              {tr.artist}
              {ensureTracksAi(block)}
            </span>
          </span>
          <span class="tl-dur">
            {Math.floor(tr.duration / 60)}:{String(tr.duration % 60).padStart(2, '0')}
          </span>
          <span class="tl-play"><Play size={13} fill="currentColor" /></span>
        </button>
      {/each}
    </div>
  {:else if block.cards.length > 0}
    {@const cards = block.tabs.length > 0 ? (block.tabs[inner]?.cards ?? []) : block.cards}
    <div class="card-row" use:hscroll>
      {#each cards as card (card.title + card.target)}
        <button
          type="button"
          class="l-card"
          class:round={card.round}
          class:vibe={card.target.startsWith('station:')}
          style={card.bg ? `background: linear-gradient(135deg, ${card.bg}, ${card.fg ?? card.bg})` : ''}
          onclick={() => openCard(card, blockLabel(def.kind))}
        >
          {#if card.pos > 0}
            <span class="card-pos">{card.pos}</span>
          {/if}
          {#if card.covers[0]}
            <img src={card.covers[0]} alt={card.title} loading="lazy" />
          {:else if card.bg}
            <span class="card-placeholder">{card.title.slice(0, 1)}</span>
          {/if}
          <span class="card-title">
            {#if card.extra}<em class="card-extra">{card.extra}</em>{/if}
            {card.title}
            <span class="card-explicit" class:on={card.explicit}>E</span>
          </span>
          {#if card.subtitle}<span class="card-sub">{card.subtitle}</span>{/if}
          {#if card.sub2}<span class="card-sub2">{card.sub2}</span>{/if}
          {#if card.likes}<span class="card-likes">♥ {formatLikes(card.likes)}</span>{/if}
        </button>
      {/each}
    </div>
  {/if}
{/snippet}

<style>
  .trends-view {
    /* Снизу хватит паддинга main-area (108px под плавающий плеер):
       раньше тут было ещё +100-130px, получалась пустота в конце списка */
    padding: clamp(16px, 2vw, 28px) clamp(24px, 3vw, 44px) 24px;
    max-width: 1260px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 22px;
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
    color: #fff;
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
    color: var(--accent);
  }

  .block-tabs {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  /* Горизонтальная лента карточек — без скроллбара, крутится колесом мыши */
  .card-row {
    display: flex;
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

  .l-card.vibe img {
    border-radius: 14px;
    aspect-ratio: 16 / 10;
    object-fit: cover;
  }

  .card-placeholder {
    width: 148px;
    height: 96px;
    border-radius: 14px;
    display: grid;
    place-items: center;
    font-size: 34px;
    font-weight: 800;
    color: rgba(255, 255, 255, 0.85);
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
    color: var(--accent);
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
    color: #fff;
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
  .tl-trend.t4 { color: var(--accent); }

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
</style>
