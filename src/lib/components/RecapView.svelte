<script lang="ts">
  import { onMount } from 'svelte';
  import { formatGenre } from '../genres';
  import {
    BarChart3,
    Clock,
    Disc3,
    Heart,
    Music2,
    Play,
    RefreshCw,
    Sparkles,
    Users,
    Flame,
    Compass,
    Share2,
    Check,
    Radio,
    ExternalLink,
    Download,
    X,
  } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import BadgeEmblem from './BadgeEmblem.svelte';
  import WrappedStoryModal from './WrappedStoryModal.svelte';
  import {
    computeAchievements,
    computeCollectionStats,
    getRankProgress,
    type CollectionStats,
  } from '../badges';
  import * as api from '../api';
  import type { ListeningRecap, Playlist, RecapPeriod, Track } from '../types';

  interface Props {
    currentTrackId: string | null;
    likedIds: Set<string>;
    volume?: number;
    onPlayTrack: (track: Track, queue?: Track[], source?: string) => void;
    onToggleLike: (track: Track) => void;
    onOpenArtist: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onOpenTrack?: (track: Track) => void;
    onSaveWrappedPlaylist?: (recap: ListeningRecap) => Promise<void>;
    onEnterWrapped?: () => void;
    onExitWrapped?: () => void;
  }

  let {
    currentTrackId,
    likedIds,
    volume = 55,
    onPlayTrack,
    onToggleLike,
    onOpenArtist,
    onOpenAlbum,
    onOpenTrack,
    onSaveWrappedPlaylist,
    onEnterWrapped,
    onExitWrapped,
  }: Props = $props();

  let period = $state<RecapPeriod>('day');
  let recap = $state<ListeningRecap | null>(null);
  let loading = $state(true);
  let posterCopied = $state(false);
  let posterPreviewUrl = $state<string | null>(null);
  let posterBlob = $state<Blob | null>(null);
  let posterBusy = $state(false);
  let posterTheme = $state<'aura' | 'collage' | 'neon'>('aura');
  let showWrapped = $state(false);
  let yandexRewindPlaylist = $state<Playlist | null>(null);
  let allTimeForRank = $state<ListeningRecap | null>(null);
  let collectionStats = $state<CollectionStats | null>(null);

  const rankProgress = $derived(
    getRankProgress(period === 'all' ? recap : (allTimeForRank ?? recap), collectionStats),
  );
  const unlockedBadges = $derived(
    computeAchievements(period === 'all' ? recap : (allTimeForRank ?? recap), collectionStats).filter(
      (a) => a.unlocked,
    ),
  );

  const periods: { id: RecapPeriod; label: string }[] = [
    { id: 'day', label: 'Сегодня' },
    { id: 'week', label: 'Неделя' },
    { id: 'month', label: 'Месяц' },
    { id: 'year', label: 'Год' },
    { id: 'all', label: 'Всё время' },
  ];

  const genrePalette = ['#ff3b5c', '#f59e0b', '#10b981', '#3b82f6', '#a855f7', '#ec4899'];

  async function loadRecap(target: RecapPeriod = period) {
    loading = true;
    try {
      recap = await api.getListeningRecap(target);
    } catch (e) {
      console.error('Ошибка загрузки итогов:', e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    loadRecap(period);
    api
      .getListeningRecap('all')
      .then((res) => (allTimeForRank = res))
      .catch(() => {});
    api
      .getLibrarySection('likedSongs', null)
      .then((tracks) => (collectionStats = computeCollectionStats(tracks)))
      .catch(() => {});
    api
      .getAllPlaylists()
      .then((pls) => {
        const match = pls.find(
          (p) => p.source === 'yandex' && /итоги|перемотка|rewind|2026|2025/i.test(p.title),
        );
        if (match) yandexRewindPlaylist = match;
      })
      .catch(() => {});
  });

  function selectPeriod(next: RecapPeriod) {
    period = next;
    loadRecap(next);
  }

  function formatTotalTime(sec: number): string {
    if (sec < 60) return `${sec} сек`;
    const mins = Math.floor(sec / 60);
    const hrs = Math.floor(mins / 60);
    const remMins = mins % 60;
    if (hrs === 0) return `${mins} мин`;
    return `${hrs} ч ${remMins} мин`;
  }

  function playTopTracks() {
    if (!recap || recap.topTracks.length === 0) return;
    const list = recap.topTracks.map((t) => t.track);
    onPlayTrack(list[0], list, 'Из итогов');
  }

  function startRecapWave() {
    if (!recap || recap.topTracks.length === 0) return;
    const list = [...recap.topTracks.map((t) => t.track)];
    for (let i = list.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [list[i], list[j]] = [list[j], list[i]];
    }
    onPlayTrack(list[0], list, 'Из итогов');
  }

  function loadCanvasImg(src: string): Promise<HTMLImageElement | null> {
    return new Promise((resolve) => {
      if (!src) {
        resolve(null);
        return;
      }
      const img = new Image();
      img.crossOrigin = 'anonymous';
      img.onload = () => resolve(img);
      img.onerror = () => resolve(null);
      img.src = src;
    });
  }

  function fitCanvasText(ctx: CanvasRenderingContext2D, text: string, maxW: number): string {
    if (ctx.measureText(text).width <= maxW) return text;
    let out = text;
    while (out.length > 1 && ctx.measureText(`${out}…`).width > maxW) {
      out = out.slice(0, -1);
    }
    return `${out}…`;
  }

  async function sharePoster() {
    if (!recap || posterBusy) return;
    posterBusy = true;
    try {
      const w = 1080;
      const h = 1920;
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const peach = posterTheme === 'collage' ? '#c4b5fd' : posterTheme === 'neon' ? '#34d399' : '#f4a896';
      const baseBg = posterTheme === 'neon' ? '#0d0e13' : '#161618';
      ctx.fillStyle = baseBg;
      ctx.fillRect(0, 0, w, h);

      // Верхняя голографическая аура
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, w, 920);
      ctx.clip();

      const drawAuraBlob = (cx: number, cy: number, r: number, color: string) => {
        const g = ctx.createRadialGradient(cx, cy, r * 0.08, cx, cy, r);
        g.addColorStop(0, color);
        g.addColorStop(0.55, color.replace(/[\d.]+\)$/, '0.38)'));
        g.addColorStop(1, 'rgba(22, 22, 24, 0)');
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, w, 920);
      };

      if (posterTheme === 'collage') {
        drawAuraBlob(180, 220, 560, 'rgba(99, 102, 241, 0.85)');
        drawAuraBlob(900, 230, 560, 'rgba(52, 211, 153, 0.72)');
        drawAuraBlob(540, 540, 520, 'rgba(139, 92, 246, 0.82)');
      } else if (posterTheme === 'neon') {
        drawAuraBlob(240, 220, 560, 'rgba(16, 185, 129, 0.82)');
        drawAuraBlob(860, 260, 540, 'rgba(6, 182, 212, 0.78)');
        drawAuraBlob(540, 560, 480, 'rgba(59, 130, 246, 0.55)');
      } else {
        drawAuraBlob(140, 200, 560, 'rgba(34, 211, 102, 0.85)');
        drawAuraBlob(940, 210, 560, 'rgba(52, 211, 153, 0.8)');
        drawAuraBlob(540, 120, 540, 'rgba(251, 113, 133, 0.72)');
        drawAuraBlob(240, 620, 480, 'rgba(56, 189, 248, 0.78)');
        drawAuraBlob(860, 610, 500, 'rgba(168, 85, 247, 0.78)');
        drawAuraBlob(540, 440, 420, 'rgba(250, 204, 21, 0.35)');
      }

      // Плавный переход в тёмный низ
      const fade = ctx.createLinearGradient(0, 660, 0, 920);
      fade.addColorStop(0, 'rgba(22, 22, 24, 0)');
      fade.addColorStop(1, baseBg);
      ctx.fillStyle = fade;
      ctx.fillRect(0, 660, w, 260);
      ctx.restore();

      if (posterTheme === 'collage') {
        // Коллаж из до 5 обложек (как в Spotify Wrapped)
        const artUrls: string[] = [];
        for (const t of recap.topTracks) {
          if (t.track.artwork && !artUrls.includes(t.track.artwork)) artUrls.push(t.track.artwork);
          if (artUrls.length >= 5) break;
        }
        const imgs = await Promise.all(artUrls.map((u) => loadCanvasImg(u)));
        const slots: [number, number, number][] = [
          [110, 175, 340],
          [500, 205, 355],
          [220, 430, 275],
          [460, 495, 225],
          [690, 435, 265],
        ];
        slots.forEach(([sx, sy, sSize], idx) => {
          const im = imgs[idx % Math.max(1, imgs.length)];
          ctx.save();
          ctx.shadowColor = 'rgba(0,0,0,0.55)';
          ctx.shadowBlur = 30;
          ctx.shadowOffsetY = 12;
          ctx.fillStyle = '#232329';
          ctx.fillRect(sx, sy, sSize, sSize);
          ctx.restore();
          if (im) {
            const iw = im.naturalWidth || sSize;
            const ih = im.naturalHeight || sSize;
            const side = Math.min(iw, ih);
            ctx.drawImage(im, (iw - side) / 2, (ih - side) / 2, side, side, sx, sy, sSize, sSize);
          }
        });
      } else {
        // Главная обложка в центре верхнего блока
        const coverUrl =
          recap.topTracks[0]?.track.artwork ||
          recap.topArtists[0]?.artwork ||
          recap.topTracks[1]?.track.artwork ||
          '';
        const coverImg = await loadCanvasImg(coverUrl);
        const artSize = 510;
        const artX = (w - artSize) / 2;
        const artY = 195;

        ctx.save();
        ctx.shadowColor = 'rgba(0, 0, 0, 0.55)';
        ctx.shadowBlur = 44;
        ctx.shadowOffsetY = 18;
        ctx.fillStyle = '#232329';
        ctx.fillRect(artX, artY, artSize, artSize);
        ctx.restore();

        if (coverImg) {
          const iw = coverImg.naturalWidth || artSize;
          const ih = coverImg.naturalHeight || artSize;
          const side = Math.min(iw, ih);
          const sx = (iw - side) / 2;
          const sy = (ih - side) / 2;
          ctx.drawImage(coverImg, sx, sy, side, side, artX, artY, artSize, artSize);
        }
      }

      // 2 колонки: Топ исполнителей и Топ треков
      const leftX = 96;
      const rightX = 564;
      const colMaxW = 420;
      const listStartY = 980;

      ctx.fillStyle = 'rgba(255, 255, 255, 0.72)';
      ctx.font = '600 28px Inter, Segoe UI, Arial, sans-serif';
      ctx.fillText('Топ исполнителей', leftX, listStartY);
      ctx.fillText('Топ треков', rightX, listStartY);

      const artists = recap.topArtists.slice(0, 5);
      const tracks = recap.topTracks.slice(0, 5);

      ctx.font = '800 38px Inter, Segoe UI, Arial, sans-serif';
      for (let i = 0; i < 5; i++) {
        const y = listStartY + 68 + i * 64;
        const art = artists[i];
        if (art) {
          ctx.fillStyle = peach;
          ctx.fillText(`${i + 1}`, leftX, y);
          ctx.fillText(fitCanvasText(ctx, art.name, colMaxW - 44), leftX + 44, y);
        }
        const tr = tracks[i];
        if (tr) {
          ctx.fillStyle = peach;
          ctx.fillText(`${i + 1}`, rightX, y);
          ctx.fillText(fitCanvasText(ctx, tr.track.title, colMaxW - 44), rightX + 44, y);
        }
      }

      // Нижние крупные метрики
      const statsY = 1445;
      ctx.fillStyle = 'rgba(255, 255, 255, 0.72)';
      ctx.font = '600 28px Inter, Segoe UI, Arial, sans-serif';
      ctx.fillText('Прослушано минут', leftX, statsY);
      ctx.fillText('Любимый жанр', rightX, statsY);

      const minutesStr = Math.max(1, Math.round(recap.totalSec / 60)).toLocaleString('ru-RU');
      const topGenre = recap.topGenre || recap.summary.badge || 'Музыка';

      ctx.fillStyle = peach;
      ctx.font = '800 78px Inter, Segoe UI, Arial, sans-serif';
      ctx.fillText(minutesStr, leftX, statsY + 92);

      // Подгоняем шрифт жанра, если название длинное
      let genreSize = 74;
      ctx.font = `800 ${genreSize}px Inter, Segoe UI, Arial, sans-serif`;
      while (genreSize > 42 && ctx.measureText(topGenre).width > colMaxW) {
        genreSize -= 4;
        ctx.font = `800 ${genreSize}px Inter, Segoe UI, Arial, sans-serif`;
      }
      ctx.fillText(fitCanvasText(ctx, topGenre, colMaxW), rightX, statsY + 92);

      // Футер с фирменным логотипом Flowly (скруглённый квадрат + S-волна + точка)
      const footY = 1785;
      const logoSize = 86;
      const lx = leftX;
      const ly = footY - 58;
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(lx, ly, logoSize, logoSize, 24);
      ctx.fillStyle = 'rgba(244, 168, 150, 0.16)';
      ctx.fill();
      ctx.lineWidth = 4;
      ctx.strokeStyle = peach;
      ctx.stroke();

      // Фирменная волна Flowly: M6.5 14.5 C8.2 9.5 10.2 9.5 12 12 C13.8 14.5 15.8 14.5 17.5 9.5 (масштаб 24 -> 86)
      const sc = logoSize / 24;
      ctx.beginPath();
      ctx.moveTo(lx + 6.5 * sc, ly + 14.5 * sc);
      ctx.bezierCurveTo(
        lx + 8.2 * sc,
        ly + 9.5 * sc,
        lx + 10.2 * sc,
        ly + 9.5 * sc,
        lx + 12 * sc,
        ly + 12 * sc,
      );
      ctx.bezierCurveTo(
        lx + 13.8 * sc,
        ly + 14.5 * sc,
        lx + 15.8 * sc,
        ly + 14.5 * sc,
        lx + 17.5 * sc,
        ly + 9.5 * sc,
      );
      ctx.strokeStyle = peach;
      ctx.lineWidth = 7.5;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(lx + 17.5 * sc, ly + 9.5 * sc, 5.2, 0, Math.PI * 2);
      ctx.fillStyle = '#ffffff';
      ctx.fill();
      ctx.restore();

      const periodLabel = period === 'year' ? `${new Date().getFullYear()}` : periods.find((p) => p.id === period)?.label.toUpperCase() || 'ИТОГИ';
      ctx.fillStyle = peach;
      ctx.textAlign = 'right';
      ctx.font = '800 34px Inter, Segoe UI, Arial, sans-serif';
      ctx.fillText(`FLOWLY · ${periodLabel}`, w - 96, footY);
      ctx.textAlign = 'left';

      const blob = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob((b) => resolve(b), 'image/png'),
      );
      if (!blob) return;
      if (posterPreviewUrl) URL.revokeObjectURL(posterPreviewUrl);
      posterBlob = blob;
      posterPreviewUrl = URL.createObjectURL(blob);
    } finally {
      posterBusy = false;
    }
  }

  async function copyPosterBlob() {
    if (!posterBlob) return;
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': posterBlob })]);
      posterCopied = true;
      setTimeout(() => (posterCopied = false), 2000);
    } catch {
      downloadPosterBlob();
    }
  }

  function downloadPosterBlob() {
    if (!posterBlob) return;
    const url = URL.createObjectURL(posterBlob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `flowly-wrapped-${period}.png`;
    a.click();
    URL.revokeObjectURL(url);
  }

  function closePosterModal() {
    if (posterPreviewUrl) URL.revokeObjectURL(posterPreviewUrl);
    posterPreviewUrl = null;
    posterBlob = null;
  }
</script>

<section class="recap-view tab-enter">
  <div class="recap-head">
    <div class="head-title">
      <BarChart3 size={20} />
      <div>
        <h2>Итоги прослушивания</h2>
        <p>Персональная статистика и вайб-разбор на основе твоей истории</p>
      </div>
    </div>

    <div class="head-controls">
      <div class="period-pills">
        {#each periods as p (p.id)}
          <button
            type="button"
            class="period-btn"
            class:active={period === p.id}
            onclick={() => selectPeriod(p.id)}
          >
            {p.label}
          </button>
        {/each}
      </div>
      <button
        type="button"
        class="refresh-btn"
        onclick={() => loadRecap(period)}
        title="Обновить итоги"
        aria-label="Обновить итоги"
      >
        <RefreshCw size={14} class={loading ? 'spin' : ''} />
      </button>
    </div>
  </div>

  {#if loading && !recap}
    <div class="empty-box">Собираем твои музыкальные итоги...</div>
  {:else if recap}
    {#if period === 'year'}
      <div class="year-rewind-banner">
        <div class="yr-left">
          <span class="yr-kicker">Итоги года · Перемотка</span>
          <h3>Твой музыкальный год</h3>
          <p>
            {#if yandexRewindPlaylist}
              Найден твой плейлист Яндекса «{yandexRewindPlaylist.title}» ({yandexRewindPlaylist.tracks.length} тр.)
            {:else}
              Собрано по твоей истории в Flowly — и можно сразу открыть официальную Перемотку Яндекса
            {/if}
          </p>
        </div>
        <div class="yr-actions">
          {#if yandexRewindPlaylist && yandexRewindPlaylist.tracks.length > 0}
            <button
              type="button"
              class="play-top-btn"
              onclick={() =>
                yandexRewindPlaylist &&
                onPlayTrack(yandexRewindPlaylist.tracks[0], yandexRewindPlaylist.tracks, 'Итоги года Яндекса')
              }
            >
              <Play size={14} fill="currentColor" />
              <span>Слушать плейлист Яндекса</span>
            </button>
          {/if}
          <button
            type="button"
            class="share-btn"
            onclick={() => api.openExternalUrl('https://music.yandex.ru/rewind')}
          >
            <ExternalLink size={13} />
            <span>Перемотка Яндекса</span>
          </button>
        </div>
      </div>

      {#if recap.totalPlays > 0}
        <div class="year-stories-grid">
          <div class="story-card story-time">
            <span class="st-label">Время в музыке</span>
            <strong class="st-val">{formatTotalTime(recap.totalSec)}</strong>
            <span class="st-sub">{recap.totalPlays} прослушиваний · {recap.uniqueTracks} треков</span>
          </div>
          {#if recap.topArtists[0]}
            {@const topArt = recap.topArtists[0]}
            <button type="button" class="story-card story-artist" onclick={() => onOpenArtist(topArt.name)}>
              <span class="st-label">Артист года</span>
              <div class="st-art-row">
                <img src={topArt.artwork} alt={topArt.name} />
                <div>
                  <strong class="st-val">{topArt.name}</strong>
                  <span class="st-sub">{topArt.plays} прослушиваний</span>
                </div>
              </div>
            </button>
          {/if}
          {#if recap.topTracks[0]}
            {@const topTr = recap.topTracks[0]}
            <button
              type="button"
              class="story-card story-track"
              onclick={() => onPlayTrack(topTr.track, recap?.topTracks.map((x) => x.track) ?? [], 'Итоги года')}
            >
              <span class="st-label">Трек года</span>
              <div class="st-art-row">
                <img src={topTr.track.artwork} alt={topTr.track.title} />
                <div>
                  <strong class="st-val">{topTr.track.title}</strong>
                  <span class="st-sub">{topTr.track.artist} · {topTr.plays} раз</span>
                </div>
              </div>
            </button>
          {/if}
          <div class="story-card story-rhythm">
            <span class="st-label">Главный вайб</span>
            <strong class="st-val">{recap.topGenre || 'Свой стиль'}</strong>
            <span class="st-sub">
              {#if recap.peakHour !== null && recap.peakHour !== undefined}
                Пик в {String(recap.peakHour).padStart(2, '0')}:00
              {:else}
                Серия: {recap.streakDays} дн.
              {/if}
            </span>
          </div>
        </div>
      {/if}
    {/if}

    <!-- Hero-карточка вайба -->
    <div
      class="vibe-hero"
      style={`--vibe-accent: ${recap.summary.accentColor || '#6366f1'}`}
    >
      <div class="vibe-top">
        <span class="vibe-badge">
          <Sparkles size={13} />
          <span>{recap.summary.badge}</span>
        </span>
        <div class="vibe-actions">
          <button type="button" class="play-top-btn" onclick={() => (showWrapped = true)} title="Интерактивная история итогов">
            <Sparkles size={13} />
            <span>Wrapped</span>
          </button>
          <button type="button" class="share-btn" disabled={posterBusy} onclick={sharePoster} title="Открыть карточку итогов для публикации">
            <Share2 size={13} />
            <span>{posterBusy ? 'Создаём...' : 'Поделиться карточкой'}</span>
          </button>
          {#if recap.topTracks.length > 0}
            <button type="button" class="share-btn" onclick={startRecapWave} title="Перемешать и запустить волну по итогам">
              <Radio size={13} />
              <span>Волна по итогам</span>
            </button>
            <button type="button" class="play-top-btn" onclick={playTopTracks}>
              <Play size={14} fill="currentColor" />
              <span>Запустить топ периода</span>
            </button>
          {/if}
        </div>
      </div>

      <h3>{recap.summary.headline}</h3>
      <p>{recap.summary.description}</p>
    </div>

    <!-- Звание и открытые значки -->
    <div class="recap-rank-strip">
      <div class="rr-left">
        <BadgeEmblem
          gradient={rankProgress.current.gradient}
          shape={rankProgress.current.shape}
          size={34}
          title={rankProgress.current.title}
        />
        <div>
          <div class="rr-title" style={`color: ${rankProgress.current.color}`}>
            Звание: {rankProgress.current.title}
          </div>
          <div class="rr-sub">
            {#if rankProgress.next}
              {rankProgress.totalMinutes} мин · до «{rankProgress.next.title}» ещё {rankProgress.minutesToNext} мин
            {:else}
              {rankProgress.totalMinutes} мин · максимальное звание
            {/if}
          </div>
        </div>
      </div>
      {#if unlockedBadges.length > 0}
        <div class="rr-badges">
          {#each unlockedBadges as b (b.id)}
            <span class="rr-badge-pill" title={`${b.title}: ${b.description}`}>
              <BadgeEmblem gradient={b.gradient} shape={b.icon} size={20} title={b.title} />
              <span>{b.title}</span>
            </span>
          {/each}
        </div>
      {/if}
    </div>

    <!-- 4 метрики -->
    <div class="stats-grid">
      <div class="stat-card">
        <div class="stat-lbl"><Clock size={13} /> <span>Время в музыке</span></div>
        <div class="stat-val">{formatTotalTime(recap.totalSec)}</div>
      </div>
      <div class="stat-card">
        <div class="stat-lbl"><Disc3 size={13} /> <span>Прослушиваний</span></div>
        <div class="stat-val">
          {recap.totalPlays}
          <span class="stat-sub">({recap.uniqueTracks} уник.)</span>
        </div>
      </div>
      <div class="stat-card">
        <div class="stat-lbl"><Users size={13} /> <span>Артистов</span></div>
        <div class="stat-val">{recap.uniqueArtists}</div>
      </div>
      <div class="stat-card">
        <div class="stat-lbl"><Music2 size={13} /> <span>Главный жанр</span></div>
        <div class="stat-val genre-val">{recap.topGenre ?? '—'}</div>
      </div>
      <div class="stat-card">
        <div class="stat-lbl"><Flame size={13} /> <span>Серия дней</span></div>
        <div class="stat-val">{recap.streakDays ?? 0} <span class="stat-sub">дн. подряд</span></div>
      </div>
    </div>

    {#if recap.hourlyPlays && recap.hourlyPlays.some((c) => c > 0)}
      {@const maxHourVal = Math.max(1, ...recap.hourlyPlays)}
      <div class="block-card">
        <div class="block-head-row">
          <span class="block-head">Активность по часам</span>
          {#if recap.peakHour !== null && recap.peakHour !== undefined}
            <span class="peak-badge">Пиковый час: {String(recap.peakHour).padStart(2, '0')}:00</span>
          {/if}
        </div>
        <div class="hourly-chart">
          {#each recap.hourlyPlays as count, hr (hr)}
            <div class="hr-col" title={`${String(hr).padStart(2, '0')}:00 — ${count} просл.`}>
              <div class="hr-bar-wrap">
                <div
                  class="hr-bar"
                  class:peak={recap.peakHour === hr}
                  style={`height: ${count > 0 ? Math.max(10, Math.round((count / maxHourVal) * 100)) : 4}%`}
                ></div>
              </div>
              {#if hr % 3 === 0}
                <span class="hr-lbl">{String(hr).padStart(2, '0')}</span>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if recap.discovery}
      {@const disc = recap.discovery}
      <div class="block-card discovery-card">
        <div class="block-head-row">
          <span class="block-head"><Compass size={14} /> Открытие периода</span>
          <span class="peak-badge">Новый артист в истории</span>
        </div>
        <div class="discovery-row">
          <img src={disc.track.artwork} alt={disc.track.title} />
          <div class="disc-meta">
            <button type="button" class="disc-artist" onclick={() => onOpenArtist(disc.artist)}>
              {disc.artist}
            </button>
            <div class="disc-track">{disc.track.title}</div>
          </div>
          <button
            type="button"
            class="play-top-btn"
            onclick={() => onPlayTrack(disc.track, [disc.track], 'Из итогов')}
          >
            <Play size={13} fill="currentColor" />
            <span>Слушать</span>
          </button>
        </div>
      </div>
    {/if}

    {#if recap.genres.length > 0}
      <div class="block-card">
        <div class="block-head">Распределение жанров</div>
        <div class="genre-bar">
          {#each recap.genres as g, i (g.genre)}
            <div
              class="genre-seg"
              style={`width: ${Math.max(g.percent, 4)}%; background: ${genrePalette[i % genrePalette.length]}`}
              title={`${formatGenre(g.genre)}: ${g.percent}%`}
            ></div>
          {/each}
        </div>
        <div class="genre-tags">
          {#each recap.genres as g, i (g.genre)}
            <span class="g-tag">
              <span class="g-dot" style={`background: ${genrePalette[i % genrePalette.length]}`}></span>
              <span>{formatGenre(g.genre)}</span>
              <span class="g-pct">{g.percent}%</span>
            </span>
          {/each}
        </div>
      </div>
    {/if}

    {#if recap.topArtists.length > 0}
      <div class="block-card">
        <div class="block-head">Топ артистов</div>
        <div class="artists-grid">
          {#each recap.topArtists as art, idx (art.name)}
            <button type="button" class="artist-card" onclick={() => onOpenArtist(art.name)}>
              <span class="rank-pill">#{idx + 1}</span>
              <img src={art.artwork} alt={art.name} />
              <div class="art-name">{art.name}</div>
              <div class="art-meta">{art.plays} просл. · {formatTotalTime(art.totalSec)}</div>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if recap.topTracks.length > 0}
      <div class="block-card">
        <div class="block-head">Топ треков</div>
        <div class="tracks-list">
          {#each recap.topTracks as item, idx (item.track.id)}
            {@const tr = item.track}
            {@const active = currentTrackId === tr.id}
            {@const liked = likedIds.has(tr.id)}
            <div class="t-row" class:active>
              <span class="t-rank">{idx + 1}</span>
              <button
                type="button"
                class="t-cover-btn"
                onclick={() => onPlayTrack(tr, recap?.topTracks.map((x) => x.track) ?? [tr], 'Из итогов')}
                aria-label={`Воспроизвести ${tr.title}`}
              >
                <img src={tr.artwork} alt={tr.title} />
              </button>
              <div class="t-meta">
                <button
                  type="button"
                  class="t-title-btn"
                  onclick={() => {
                    if (onOpenTrack) onOpenTrack(tr);
                    else onPlayTrack(tr, recap?.topTracks.map((x) => x.track) ?? [tr], 'Из итогов');
                  }}
                >
                  {tr.title}
                </button>
                <div class="t-sub">
                  <button type="button" class="t-link" onclick={() => onOpenArtist(tr.artist)}>
                    {tr.artist}
                  </button>
                  {#if tr.album && onOpenAlbum}
                    <span>·</span>
                    <button
                      type="button"
                      class="t-link"
                      onclick={() => onOpenAlbum(tr.artist, tr.album!)}
                      title={`Открыть альбом «${tr.album}»`}
                    >
                      {tr.album}
                    </button>
                  {/if}
                  {#if tr.genre}
                    <span>· {formatGenre(tr.genre)}</span>
                  {/if}
                </div>
              </div>
              <SourceBadge source={tr.source} showLabel={false} />
              <span class="t-plays">{item.plays}×</span>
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
      </div>
    {/if}
  {/if}
</section>

{#if recap}
  <WrappedStoryModal
    open={showWrapped}
    {recap}
    {period}
    {volume}
    onClose={() => (showWrapped = false)}
    onPlayTrack={(t) => onPlayTrack(t)}
    onOpenShareCard={() => void sharePoster()}
    onSavePlaylist={onSaveWrappedPlaylist ? () => onSaveWrappedPlaylist(recap!) : undefined}
    onEnterStory={onEnterWrapped}
    onExitStory={onExitWrapped}
  />
{/if}

{#if posterPreviewUrl}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="wrapped-overlay"
    role="dialog"
    aria-modal="true"
    aria-label="Карточка итогов"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) closePosterModal();
    }}
  >
    <div class="wrapped-modal">
      <button type="button" class="wrapped-close" onclick={closePosterModal} aria-label="Закрыть">
        <X size={16} />
      </button>
      <div class="wrapped-themes">
        {#each [['aura', 'Голографик'], ['collage', 'Коллаж 5 обложек'], ['neon', 'Тёмный Неон']] as [tid, tlabel] (tid)}
          <button
            type="button"
            class="wt-pill"
            class:active={posterTheme === tid}
            onclick={() => {
              posterTheme = tid as 'aura' | 'collage' | 'neon';
              void sharePoster();
            }}
          >
            {tlabel}
          </button>
        {/each}
      </div>
      <img class="wrapped-img" src={posterPreviewUrl} alt="Карточка итогов Flowly" />
      <div class="wrapped-actions">
        <button type="button" class="play-top-btn" onclick={copyPosterBlob}>
          {#if posterCopied}
            <Check size={14} />
            <span>Скопировано в буфер</span>
          {:else}
            <Share2 size={14} />
            <span>Скопировать PNG</span>
          {/if}
        </button>
        <button type="button" class="share-btn" onclick={downloadPosterBlob}>
          <Download size={14} />
          <span>Скачать PNG</span>
        </button>
      </div>
    </div>
  </div>
{/if}


<style>
  .recap-view {
    padding: 20px 28px 34px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .recap-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
  }

  .head-title {
    display: flex;
    align-items: center;
    gap: 12px;
    color: var(--accent-text, var(--accent));
  }

  .head-title h2 {
    font-size: 20px;
    font-weight: 800;
    color: var(--text-primary);
  }

  .head-title p {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .head-controls {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .period-pills {
    display: inline-flex;
    padding: 3px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .period-btn {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    padding: 6px 12px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .period-btn.active {
    background: var(--accent);
    color: #0b0b0e;
  }

  .refresh-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .refresh-btn:hover {
    color: var(--text-primary);
    background: var(--bg-elevated);
  }

  :global(.spin) {
    animation: recap-spin 0.9s linear infinite;
  }

  @keyframes recap-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .vibe-hero {
    padding: 20px 22px;
    border-radius: 18px;
    border: 1px solid color-mix(in srgb, var(--vibe-accent) 42%, transparent);
    background: linear-gradient(
      135deg,
      color-mix(in srgb, var(--vibe-accent) 26%, rgba(18, 18, 24, 0.92)),
      rgba(16, 16, 22, 0.88)
    );
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.35);
  }

  .vibe-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .vibe-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 700;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .play-top-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 999px;
    border: none;
    background: var(--accent);
    color: #0b0b0e;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }

  .vibe-hero h3 {
    font-size: clamp(20px, 2.2vw, 26px);
    font-weight: 800;
    letter-spacing: -0.02em;
  }

  .vibe-hero p {
    font-size: 13.5px;
    line-height: 1.5;
    color: rgba(255, 255, 255, 0.84);
    max-width: 760px;
  }

  .stats-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 12px;
  }

  .stat-card {
    padding: 14px 16px;
    border-radius: 14px;
    background: rgba(19, 19, 24, 0.72);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .stat-lbl {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .stat-val {
    font-size: 20px;
    font-weight: 800;
    color: var(--text-primary);
  }

  .stat-sub {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .genre-val {
    text-transform: capitalize;
  }

  .block-card {
    padding: 16px 18px;
    border-radius: 16px;
    background: rgba(19, 19, 24, 0.72);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .block-head {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .genre-bar {
    height: 10px;
    border-radius: 999px;
    overflow: hidden;
    display: flex;
    gap: 2px;
    background: rgba(255, 255, 255, 0.06);
  }

  .genre-seg {
    height: 100%;
    border-radius: 4px;
  }

  .genre-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .g-tag {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    font-size: 12px;
    text-transform: capitalize;
  }

  .g-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }

  .g-pct {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .artists-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 12px;
  }

  .artist-card {
    position: relative;
    padding: 12px;
    border-radius: 14px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
    cursor: pointer;
    transition: background 0.15s ease, transform 0.15s ease;
  }

  .artist-card:hover {
    background: var(--bg-elevated);
    transform: translateY(-2px);
  }

  .rank-pill {
    position: absolute;
    top: 8px;
    left: 8px;
    font-size: 10px;
    font-weight: 800;
    padding: 2px 6px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.55);
    color: var(--accent-text, var(--accent));
  }

  .artist-card img {
    width: 72px;
    height: 72px;
    border-radius: 50%;
    object-fit: cover;
  }

  .art-name {
    font-size: 13px;
    font-weight: 700;
    width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .art-meta {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .tracks-list {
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
    border: 1px solid transparent;
  }

  .t-row:hover {
    background: rgba(255, 255, 255, 0.04);
  }

  .t-row.active {
    background: var(--bg-elevated);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .t-rank {
    width: 22px;
    text-align: center;
    font-size: 12px;
    font-weight: 700;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .t-meta {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
  }

  .t-cover-btn {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    flex-shrink: 0;
    display: grid;
    place-items: center;
  }

  .t-cover-btn img {
    width: 38px;
    height: 38px;
    border-radius: 7px;
    object-fit: cover;
    display: block;
  }

  .t-title-btn {
    border: none;
    background: transparent;
    padding: 0;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
    text-align: left;
    cursor: pointer;
  }

  .t-title-btn:hover {
    text-decoration: underline;
  }

  .t-sub {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .t-link {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 180px;
  }

  .t-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }

  .t-plays {
    font-size: 12px;
    font-weight: 700;
    color: var(--accent-text, var(--accent));
    font-variant-numeric: tabular-nums;
    min-width: 32px;
    text-align: right;
  }

  .t-act {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .t-act:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .t-act.liked {
    color: #ff3b5c;
  }

  .empty-box {
    padding: 40px 0;
    text-align: center;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .vibe-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .share-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .share-btn:hover {
    background: rgba(255, 255, 255, 0.12);
  }

  .block-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .peak-badge {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text, var(--accent));
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    padding: 3px 9px;
    border-radius: 999px;
  }

  .hourly-chart {
    display: grid;
    grid-template-columns: repeat(24, minmax(0, 1fr));
    gap: 4px;
    height: 82px;
    align-items: end;
    padding-top: 8px;
  }

  .hr-col {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .hr-bar-wrap {
    flex: 1;
    width: 100%;
    display: flex;
    align-items: flex-end;
  }

  .hr-bar {
    width: 100%;
    border-radius: 4px 4px 2px 2px;
    background: rgba(255, 255, 255, 0.14);
    transition: height 200ms ease;
  }

  .hr-bar.peak {
    background: var(--accent);
  }

  .hr-lbl {
    font-size: 9px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .discovery-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .discovery-row img {
    width: 48px;
    height: 48px;
    border-radius: 10px;
    object-fit: cover;
  }

  .disc-meta {
    flex: 1;
    min-width: 0;
  }

  .disc-artist {
    border: none;
    background: transparent;
    padding: 0;
    color: var(--text-primary);
    font-size: 14px;
    font-weight: 700;
    cursor: pointer;
  }

  .disc-artist:hover {
    color: var(--accent-text, var(--accent));
  }

  .disc-track {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .year-rewind-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    padding: 18px 20px;
    border-radius: 16px;
    background: linear-gradient(135deg, rgba(255, 193, 7, 0.14), rgba(236, 72, 153, 0.12));
    border: 1px solid rgba(255, 255, 255, 0.12);
  }

  .yr-kicker {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent-text, var(--accent));
  }

  .yr-left h3 {
    margin: 4px 0 4px;
    font-size: 18px;
    font-weight: 800;
  }

  .yr-left p {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .yr-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .year-stories-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 12px;
  }

  .story-card {
    text-align: left;
    padding: 16px;
    border-radius: 14px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: rgba(255, 255, 255, 0.04);
    display: flex;
    flex-direction: column;
    gap: 8px;
    color: var(--text-primary);
    transition: transform 0.15s, border-color 0.15s;
  }

  button.story-card {
    cursor: pointer;
  }

  button.story-card:hover {
    transform: translateY(-2px);
    border-color: var(--accent);
  }

  .st-label {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
  }

  .st-val {
    font-size: 17px;
    font-weight: 800;
    line-height: 1.2;
    display: block;
  }

  .st-sub {
    font-size: 12px;
    color: var(--text-secondary);
    display: block;
  }

  .st-art-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .st-art-row img {
    width: 44px;
    height: 44px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .recap-rank-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    padding: 14px 18px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.09);
  }

  .rr-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .rr-title {
    font-size: 14px;
    font-weight: 800;
  }

  .rr-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .rr-badges {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .rr-badge-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 4px 6px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.12);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .wrapped-overlay {
    position: fixed;
    inset: 0;
    z-index: 90;
    background: rgba(6, 7, 10, 0.78);
    backdrop-filter: blur(14px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    animation: wrapped-fade 180ms ease;
  }

  @keyframes wrapped-fade {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  .wrapped-modal {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    max-height: 92vh;
    animation: wrapped-pop 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  @keyframes wrapped-pop {
    from { opacity: 0; transform: scale(0.95) translateY(8px); }
    to { opacity: 1; transform: scale(1) translateY(0); }
  }

  .wrapped-close {
    position: absolute;
    top: -10px;
    right: -10px;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(22, 23, 30, 0.94);
    color: var(--text-primary);
    display: grid;
    place-items: center;
    cursor: pointer;
    z-index: 2;
  }

  .wrapped-img {
    height: min(74vh, 660px);
    width: auto;
    border-radius: 18px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
    border: 1px solid rgba(255, 255, 255, 0.1);
  }

  .wrapped-actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .wrapped-themes {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.1);
  }

  .wt-pill {
    padding: 5px 12px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .wt-pill.active {
    background: rgba(255, 255, 255, 0.14);
    color: #fff;
  }
</style>
