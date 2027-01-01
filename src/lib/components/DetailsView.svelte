<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ExternalLink,
    Star,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Shuffle,
    Repeat,
    Repeat1,
    Sliders,
    Music2,
    Volume2,
    VolumeX,
    Sparkles,
    ChevronDown,
    Heart,
    ThumbsDown,
    RotateCcw,
    Plus,
    Share2,
    Check,
    Quote,
    GitBranch,
    MoreHorizontal,
    SlidersHorizontal,
    Radio,
    Sun,
    Moon,
    Maximize2,
    Minimize2,
    Gauge,
    User,
    Library,
    X,
    Image as ImageIcon,
    ListPlus,
    GripVertical,
    Film,
    ListMusic,
  } from 'lucide-svelte';
  import {
    formatRelativeListenTime,
    isFriendLive,
    isFriendOnline,
    type FriendActivityItem,
  } from '../friendsActivity';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import SourceBadge from './SourceBadge.svelte';
  import { shareTrackCardPng } from '../shareCard';
  import AiBadge from './AiBadge.svelte';
  import MicroBadge from './MicroBadge.svelte';
  import { getTrackAudioFeatures, camelotCompatibility } from '../camelot';
  import { behavior } from '../behavior.svelte';
  import { ensureAiTracks, isAiTrack } from '../aiTag.svelte';
  import { getOverride, hasOverride, setOverride, clearOverride } from '../censorOverrides';
  import LyricsPanel from './LyricsPanel.svelte';
  import ProgressBarMD3 from './ProgressBarMD3.svelte';
  import WaveformProgressBar from './WaveformProgressBar.svelte';
  import SilkWaveDial, { type QuickVibeMode } from './SilkWaveDial.svelte';
  import SilkContextMenu from './SilkContextMenu.svelte';
  import ArtistLinks from './ArtistLinks.svelte';
  import { formatTrackTitle, splitTrackTitle } from '../trackTitle';
  import RadixSlider from './ui/RadixSlider.svelte';
  import * as api from '../api';
  import { formatGenre } from '../genres';
  import { audioEngine } from '../audioEngine';
  import type {
    ArtistYandexInfo,
    AudioEffectsConfig,
    AuthStatus,
    LayoutStyle,
    MixConfig,
    MixPreset,
    Playlist,
    RepeatMode,
    SourceKind,
    Track,
    VibePreset,
    WaveConfig,
    WaveMood,
    WaveSettingGroupUI,
    WaveSettingOption,
  } from '../types';

  interface Props {
    track: Track | null;
    queue: Track[];
    shuffleOrder?: string[];
    waveActive?: boolean;
    jamActive?: boolean;
    sourceLabel?: string;
    censorReplaced?: boolean;
    censorAvailable?: boolean;
    waveTracks?: Track[];
    waveConfig?: WaveConfig;
    enabledSources?: SourceKind[];
    mix?: MixConfig;
    activeDjPreset?: MixPreset;
    transitionActive?: boolean;
    transitionProgress?: number;
    transitionIncomingTrack?: Track | null;
    likedTracks?: Track[];
    recentTracks?: Track[];
    localPlaylists?: Playlist[];
    playlists?: Playlist[];
    totalPlaylistsCount?: number;
    likedIds?: Set<string>;
    layoutStyle?: LayoutStyle;
    focusMode?: boolean;
    kineticPoster?: boolean;
    isPlaying: boolean;
    positionSec: number;
    volume: number;
    shuffle: boolean;
    orderMode?: 'original' | 'shuffle' | 'smartMix';
    repeat: RepeatMode;
    effects: AudioEffectsConfig;
    vibeMode?: VibePreset;
    vibeEffective?: 'off' | 'slowed' | 'nightcore';
    vibeRate?: number;
    authStatuses: AuthStatus[];
    onTogglePlay: () => void;
    onPrev: () => void;
    onNext: () => void;
    onSeek: (sec: number) => void;
    onVolumeChange: (vol: number) => void;
    onToggleShuffle?: () => void;
    onCycleRepeat?: () => void;
    onCyclePlaybackMode?: () => void;
    onPlayTrack: (
      track: Track,
      queue?: Track[],
      source?: string,
      orderMode?: 'original' | 'shuffle' | 'smartMix',
    ) => void;
    onStartWave: (sourceFilter: SourceKind | null, seeds?: string[]) => Promise<void>;
    onResetWave?: () => Promise<void>;
    onWaveConfigChange?: (next: WaveConfig) => void;
    onToggleLike: (track: Track) => void;
    onDislikeTrack?: (track: Track) => void;
    onOpenArtist: (artist: string) => void;
    onOpenAlbum?: (artist: string, albumTitle: string) => void;
    onAddToPlaylist: (playlistId: string, track: Track) => void;
    onToggleEq: () => void;
    onToggleNormalize?: () => void;
    onToggleSpatial?: () => void;
    onToggleMix?: () => void;
    onOpenEqTab: () => void;
    onGoSettings: () => void;
    onVibeChange?: (mode: VibePreset, rate?: number) => void;
    audioProxyPort?: number;
    onDuckMainAudio?: (duck: boolean) => void;
    onPlayNext?: (track: Track) => void;
    onReorderQueue?: (nextUpNext: Track[]) => void;
    onRemoveFromQueue?: (trackId: string) => void;
    sleepTimerSec?: number | null;
    sleepOnTrackEnd?: boolean;
    onSetSleepTimer?: (minutes: number | 'track-end' | null) => void;
    ramSaverEnabled?: boolean;
    onOpenLibrary?: () => void;
    onOpenPlaylists?: () => void;
    onOpenPlaylist?: (playlistId: string) => void;
    friendsActivityList?: FriendActivityItem[];
    friendsSignedIn?: boolean;
    onPlayFriendTrack?: (friend: FriendActivityItem) => void;
    onOpenFriendProfile?: (userId: string) => void;
    onOpenFriendsTab?: () => void;
  }

  let {
    track,
    queue,
    shuffleOrder = [],
    waveActive = false,
    jamActive = false,
    sourceLabel = 'Из коллекции',
    censorReplaced = false,
    censorAvailable = false,
    waveTracks = [],
    waveConfig = { sourceFilter: null, mood: 'mix' },
    enabledSources = ['yandex', 'soundcloud'],
    mix = { enabled: true, preset: 'auto', curve: 'equal-power', durationSec: 6 },
    activeDjPreset = 'auto',
    transitionActive = false,
    transitionProgress = 0,
    transitionIncomingTrack = null,
    likedTracks = [],
    recentTracks = [],
    localPlaylists = [],
    playlists = [],
    totalPlaylistsCount,
    likedIds = new Set(),
    layoutStyle = 'modern-analog',
    focusMode = false,
    kineticPoster = false,
    isPlaying,
    positionSec,
    volume,
    shuffle,
    orderMode = 'original',
    repeat,
    effects,
    vibeMode = 'off',
    vibeEffective = 'off',
    vibeRate = 1,
    authStatuses,
    onTogglePlay,
    onPrev,
    onNext,
    onSeek,
    onVolumeChange,
    onToggleShuffle = () => {},
    onCycleRepeat = () => {},
    onCyclePlaybackMode = () => {},
    onPlayTrack,
    onStartWave,
    onResetWave = async () => {},
    onWaveConfigChange = () => {},
    onToggleLike,
    onDislikeTrack = () => {},
    onOpenArtist,
    onOpenAlbum = () => {},
    onAddToPlaylist,
    onToggleEq,
    onToggleNormalize = () => onOpenEqTab(),
    onToggleSpatial = () => onOpenEqTab(),
    onToggleMix = () => onOpenEqTab(),
    onOpenEqTab,
    onGoSettings,
    onVibeChange = () => {},
    audioProxyPort = 0,
    onDuckMainAudio = () => {},
    onPlayNext,
    onReorderQueue,
    onRemoveFromQueue,
    sleepTimerSec = null,
    sleepOnTrackEnd = false,
    onSetSleepTimer = () => {},
    ramSaverEnabled = false,
    onOpenLibrary = () => {},
    onOpenPlaylists = () => {},
    onOpenPlaylist,
    friendsActivityList = [],
    friendsSignedIn = false,
    onPlayFriendTrack = () => {},
    onOpenFriendProfile = () => {},
    onOpenFriendsTab = () => {},
  }: Props = $props();

  const visibleFriends = $derived(friendsActivityList.slice(0, 4));

  type ContinueItem =
    | { id: string; kind: 'album'; title: string; subtitle: string; artwork: string; artist: string; album: string }
    | { id: string; kind: 'playlist'; title: string; subtitle: string; artwork: string; playlistId: string };

  const continueItems = $derived.by((): ContinueItem[] => {
    const out: ContinueItem[] = [];
    const seen = new Set<string>();
    for (const tr of recentTracks) {
      if (!tr.album || !tr.artwork) continue;
      const artist = tr.artist.split(/[,&]/)[0]?.trim() || tr.artist;
      const key = `alb:${artist.toLowerCase()}|${tr.album.trim().toLowerCase()}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({
        id: key,
        kind: 'album',
        title: tr.album,
        subtitle: artist,
        artwork: tr.artwork,
        artist,
        album: tr.album,
      });
      if (out.length >= 3) return out;
    }
    for (const pl of [...localPlaylists, ...playlists]) {
      const art = pl.artwork || pl.tracks[0]?.artwork || '';
      if (!art) continue;
      const key = `pl:${pl.id}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({
        id: key,
        kind: 'playlist',
        title: pl.title,
        subtitle: `${pl.tracks.length} тр.`,
        artwork: art,
        playlistId: pl.id,
      });
      if (out.length >= 3) return out;
    }
    return out;
  });

  // ── Клип (YouTube через yt-dlp + локальный прокси) ─────────────────────────
  type ClipMode = 'cover' | 'clip' | 'cinema';
  let clipMode = $state<ClipMode>('cover');
  let clipInfo = $state<api.ClipInfo | null>(null);
  let clipLoading = $state(false);
  let clipError = $state<string | null>(null);
  let clipTrackId = $state<string | null>(null);
  let clipVideoEl = $state<HTMLVideoElement | null>(null);
  let cinemaVideoEl = $state<HTMLVideoElement | null>(null);
  const clipMemory = new Map<string, api.ClipInfo | null>();

  const displayTrack = $derived(
    transitionActive && transitionIncomingTrack && transitionProgress >= 0.5
      ? transitionIncomingTrack
      : track,
  );
  const viewTrack = $derived(displayTrack ?? track);
  const metaFadeOpacity = $derived.by(() => {
    if (!transitionActive || !transitionIncomingTrack) return 1;
    const p = Math.max(0, Math.min(1, transitionProgress));
    if (p < 0.36) return 1;
    if (p < 0.5) return Math.max(0, 1 - (p - 0.36) / 0.14);
    if (p < 0.64) return Math.max(0, (p - 0.5) / 0.14);
    return 1;
  });
  const displayDurationSec = $derived(
    transitionActive &&
      transitionIncomingTrack &&
      transitionProgress >= 0.5 &&
      transitionIncomingTrack.duration > 0
      ? transitionIncomingTrack.duration
      : (track?.duration ?? 0),
  );

  let prevArtworkUrl = $state<string | null>(null);
  let activeArtworkTrackId = '';
  let activeArtworkUrl = '';
  let artworkFadeTimer: ReturnType<typeof setTimeout> | null = null;
  let lastHandoffIncomingId = $state('');
  let suppressCoverEnter = $state(false);

  const decodedArtworks = new Set<string>();
  $effect(() => {
    const urls = [
      transitionIncomingTrack?.artwork,
      upNext[0]?.artwork,
      upNext[1]?.artwork,
      upNext[2]?.artwork,
      upNext[3]?.artwork,
    ].filter((u): u is string => Boolean(u));
    if (urls.length === 0 || typeof Image === 'undefined') return;
    for (const u of urls) {
      if (decodedArtworks.has(u)) continue;
      if (decodedArtworks.size >= 64) {
        const oldest = decodedArtworks.values().next().value;
        if (oldest !== undefined) decodedArtworks.delete(oldest);
      }
      decodedArtworks.add(u);
      const preImg = new Image();
      preImg.decoding = 'async';
      preImg.src = u;
      void preImg.decode?.().catch(() => {});
    }
  });

  interface StackCardItem {
    entryId: string;
    track: Track;
    role: 'pos-0' | 'pos-1' | 'pos-2' | 'exit-fwd' | 'exit-rev';
    entering?: boolean;
  }

  let stackCards = $state<StackCardItem[]>([]);
  let stackDir = $state<'fwd' | 'rev'>('fwd');
  let prevStackSig = '';
  let prevStackIds: string[] = [];
  let stackPruneTimer: ReturnType<typeof setTimeout> | null = null;

  function buildStackEntryIds(tracks: Track[]): string[] {
    const counts = new Map<string, number>();
    return tracks.map((t) => {
      const n = counts.get(t.id) ?? 0;
      counts.set(t.id, n + 1);
      return `${t.id}#${n}`;
    });
  }

  $effect(() => {
    const curThree = upNext.slice(0, 3);
    const newIds = buildStackEntryIds(curThree);
    const sig = newIds.join('|');
    if (sig === prevStackSig) {
      // Keep track references fresh without re-triggering card flow animation or $effect loop
      untrack(() => {
        if (stackCards.length > 0 && curThree.length > 0) {
          const byEntryId = new Map(curThree.map((t, i) => [newIds[i], t]));
          let changed = false;
          const updated = stackCards.map((item) => {
            const hit = byEntryId.get(item.entryId);
            if (hit && hit !== item.track) {
              changed = true;
              return { ...item, track: hit };
            }
            return item;
          });
          if (changed) stackCards = updated;
        }
      });
      return;
    }

    const isReverse =
      prevStackIds.length > 0 &&
      newIds.length > 1 &&
      prevStackIds[0] === newIds[1];
    const dir: 'fwd' | 'rev' = isReverse ? 'rev' : 'fwd';
    stackDir = dir;

    if (stackPruneTimer) {
      clearTimeout(stackPruneTimer);
      stackPruneTimer = null;
    }

    const shouldAnimate =
      !ramSaverEnabled &&
      prevStackIds.length > 0 &&
      curThree.length > 0 &&
      !(typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches);

    const nextItems: StackCardItem[] = curThree.map((t, idx) => ({
      entryId: newIds[idx],
      track: t,
      role: (`pos-${idx}` as 'pos-0' | 'pos-1' | 'pos-2'),
      entering: shouldAnimate && !prevStackIds.includes(newIds[idx]),
    }));

    if (shouldAnimate) {
      const curSnapshot = untrack(() => stackCards);
      const exitingCandidate =
        dir === 'fwd'
          ? curSnapshot.find((c) => c.role === 'pos-0' && !newIds.includes(c.entryId))
          : curSnapshot.find((c) => c.role === 'pos-2' && !newIds.includes(c.entryId));
      if (exitingCandidate) {
        nextItems.push({
          entryId: `${exitingCandidate.entryId}:exit`,
          track: exitingCandidate.track,
          role: dir === 'fwd' ? 'exit-fwd' : 'exit-rev',
          entering: false,
        });
      }
      stackPruneTimer = setTimeout(() => {
        stackPruneTimer = null;
        stackCards = stackCards
          .filter((c) => c.role === 'pos-0' || c.role === 'pos-1' || c.role === 'pos-2')
          .map((c) => (c.entering ? { ...c, entering: false } : c));
      }, 430);
    }

    stackCards = nextItems;
    prevStackSig = sig;
    prevStackIds = newIds;
  });

  $effect(() => {
    if (transitionActive && transitionIncomingTrack?.id) {
      lastHandoffIncomingId = transitionIncomingTrack.id;
    }
  });

  $effect(() => {
    const tid = track?.id ?? '';
    const art = track?.artwork ?? '';
    if (tid !== activeArtworkTrackId) {
      if (artworkFadeTimer) {
        clearTimeout(artworkFadeTimer);
        artworkFadeTimer = null;
      }
      if (lastHandoffIncomingId === tid) {
        // AutoMix already crossfaded into this cover — adopt cleanly without double fade or cover-enter
        prevArtworkUrl = null;
        suppressCoverEnter = true;
        lastHandoffIncomingId = '';
      } else if (activeArtworkUrl && activeArtworkUrl !== art) {
        suppressCoverEnter = false;
        prevArtworkUrl = activeArtworkUrl;
        artworkFadeTimer = setTimeout(() => {
          prevArtworkUrl = null;
          artworkFadeTimer = null;
        }, 330);
      } else {
        suppressCoverEnter = false;
        prevArtworkUrl = null;
      }
      activeArtworkTrackId = tid;
      activeArtworkUrl = art;
    }
  });

  let clipReqSeq = 0;

  async function requestClip(targetMode: 'clip' | 'cinema' = 'clip', force = false) {
    if (!track) return;
    const tid = track.id;
    const reqSeq = ++clipReqSeq;
    if (!force && clipMemory.has(tid)) {
      const cached = clipMemory.get(tid) ?? null;
      clipInfo = cached;
      clipTrackId = tid;
      clipLoading = false;
      if (cached) {
        clipError = null;
        clipMode = targetMode;
      } else {
        clipError = 'Клип не найден';
        clipMode = 'cover';
      }
      return;
    }

    clipLoading = true;
    clipError = null;
    try {
      const found = await api.findTrackClip(
        tid,
        track.artist,
        track.title,
        Math.round(track.duration || 0),
        force,
      );
      clipMemory.set(tid, found);
      if (reqSeq === clipReqSeq && track?.id === tid) {
        clipInfo = found;
        clipTrackId = tid;
        if (found) {
          clipMode = targetMode;
        } else {
          clipError = 'Клип не найден';
          clipMode = 'cover';
        }
      }
    } catch (e) {
      if (reqSeq === clipReqSeq && track?.id === tid) {
        clipError = e instanceof Error ? e.message : String(e);
        clipMode = 'cover';
      }
    } finally {
      if (reqSeq === clipReqSeq) clipLoading = false;
    }
  }

  $effect(() => {
    const tid = track?.id ?? null;
    if (tid === clipTrackId) return;
    clipTrackId = tid;
    clipError = null;
    if (!tid) {
      clipInfo = null;
      clipMode = 'cover';
      return;
    }
    if (clipMemory.has(tid)) {
      const cached = clipMemory.get(tid) ?? null;
      clipInfo = cached;
      if (!cached) clipMode = 'cover';
    } else {
      clipInfo = null;
      if (clipMode !== 'cover') {
        void requestClip(clipMode);
      }
    }
  });

  $effect(() => {
    const video = clipMode === 'cinema' ? cinemaVideoEl : clipMode === 'clip' ? clipVideoEl : null;
    if (!video || !clipInfo?.streamUrl) return;
    const targetRate = vibeRate || 1;
    if (Math.abs(video.playbackRate - targetRate) > 0.02) {
      video.playbackRate = targetRate;
    }
    if (Number.isFinite(positionSec) && video.readyState >= 1) {
      const dur = Number.isFinite(video.duration) && video.duration > 0 ? video.duration : Infinity;
      const targetTime = Math.min(positionSec, dur);
      if (Math.abs(video.currentTime - targetTime) > 0.7) {
        try {
          video.currentTime = targetTime;
        } catch {
          // ignore seek before metadata
        }
      }
    }
    if (isPlaying && video.paused) {
      void video.play().catch(() => {});
    } else if (!isPlaying && !video.paused) {
      video.pause();
    }
  });

  // ── Автоскрытие интерфейса в «Кинотеатре» + живой ambient-фон из видео ──
  let cinemaIdle = $state(false);
  let cinemaPillarbox = $state(false);
  let cinemaAmbientCanvas = $state<HTMLCanvasElement | null>(null);
  let cinemaIdleTimer: ReturnType<typeof setTimeout> | null = null;

  function bumpCinemaActivity() {
    cinemaIdle = false;
    if (cinemaIdleTimer) clearTimeout(cinemaIdleTimer);
    if (clipMode === 'cinema') {
      cinemaIdleTimer = setTimeout(() => {
        if (clipMode === 'cinema') cinemaIdle = true;
      }, 3200);
    }
  }

  $effect(() => {
    if (clipMode === 'cinema' && clipInfo?.streamUrl) {
      bumpCinemaActivity();
      return () => {
        if (cinemaIdleTimer) {
          clearTimeout(cinemaIdleTimer);
          cinemaIdleTimer = null;
        }
      };
    } else {
      cinemaIdle = false;
      cinemaPillarbox = false;
      if (cinemaIdleTimer) {
        clearTimeout(cinemaIdleTimer);
        cinemaIdleTimer = null;
      }
    }
  });

  $effect(() => {
    if (clipMode !== 'cinema' || !cinemaVideoEl || !cinemaAmbientCanvas) return;
    const video = cinemaVideoEl;
    const canvas = cinemaAmbientCanvas;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let rafId = 0;
    let lastDraw = 0;
    let lastProbe = 0;
    const probeCanvas = document.createElement('canvas');
    probeCanvas.width = 16;
    probeCanvas.height = 9;
    const probeCtx = probeCanvas.getContext('2d', { willReadFrequently: true });
    const luma = (d: Uint8ClampedArray) => (d[0] + d[1] + d[2]) / 3;
    const tick = (ts: number) => {
      if (document.hidden) {
        rafId = 0;
        return;
      }
      rafId = requestAnimationFrame(tick);
      if (ts - lastDraw < 75 || video.readyState < 2) return;
      lastDraw = ts;
      const vw = video.videoWidth;
      const vh = video.videoHeight;
      if (!vw || !vh) return;
      try {
        // Рисуем центральные 68% ширины, чтобы даже у 4:3 клипа с вшитыми чёрными полями
        // по бокам был живой цвет кадра, а не чернота.
        const sx = Math.round(vw * 0.16);
        const sw = Math.round(vw * 0.68);
        ctx.drawImage(video, sx, 0, sw, vh, 0, 0, canvas.width, canvas.height);

        // Проверяем крайние 6% самого кадра на вшитые чёрные полосы (pillarbox) не чаще раза в 1.5с
        if (probeCtx && ts - lastProbe >= 1500) {
          lastProbe = ts;
          probeCtx.drawImage(video, 0, 0, 16, 9);
          const leftPx = probeCtx.getImageData(0, 4, 1, 1).data;
          const rightPx = probeCtx.getImageData(15, 4, 1, 1).data;
          const centerPx = probeCtx.getImageData(8, 4, 1, 1).data;
          cinemaPillarbox = luma(leftPx) < 12 && luma(rightPx) < 12 && luma(centerPx) > 16;
        }
      } catch {
        // fallback if canvas readback fails
      }
    };
    const onVis = () => {
      if (!document.hidden && !rafId) {
        rafId = requestAnimationFrame(tick);
      }
    };
    document.addEventListener('visibilitychange', onVis);
    if (!document.hidden) {
      rafId = requestAnimationFrame(tick);
    }
    return () => {
      cancelAnimationFrame(rafId);
      document.removeEventListener('visibilitychange', onVis);
    };
  });

  const MOOD_LABELS: Record<string, string> = {
    energetic: 'Бодрое',
    chill: 'Чилл',
    focus: 'Фокус',
    romantic: 'Романтика',
  };

  let greetingMode = $state<'greeting' | 'context'>((() => {
    try {
      if (typeof sessionStorage !== 'undefined' && typeof localStorage !== 'undefined') {
        if (!sessionStorage.getItem('flowly_greeting_flipped')) {
          const prev = localStorage.getItem('flowly_greeting_mode') || 'greeting';
          const next = prev === 'greeting' ? 'context' : 'greeting';
          localStorage.setItem('flowly_greeting_mode', next);
          sessionStorage.setItem('flowly_greeting_flipped', '1');
          return next as 'greeting' | 'context';
        }
        return (localStorage.getItem('flowly_greeting_mode') as 'greeting' | 'context') || 'context';
      }
    } catch {
      // ignore
    }
    return 'context';
  })());

  function toggleGreetingMode() {
    greetingMode = greetingMode === 'greeting' ? 'context' : 'greeting';
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('flowly_greeting_mode', greetingMode);
      }
    } catch {
      // ignore
    }
  }

  const phraseSeed = Math.floor(Math.random() * 12);

  const userDisplayName = $derived(
    authStatuses.find((s) => s.source === 'yandex' && s.connected && s.account_name)?.account_name ||
      authStatuses.find((s) => s.connected && s.account_name)?.account_name ||
      '',
  );

  function getTimeGreetingParts(name: string): { lead: string; name: string; suffix: string; kind: 'sun' | 'moon' } {
    const now = new Date();
    const h = now.getHours();
    const day = now.getDay();
    let pool: string[];
    let kind: 'sun' | 'moon' = 'sun';

    if (h >= 0 && h < 5) {
      pool = ['Ночной вайб', 'Не спится', 'Ночная сессия', 'Поздняя волна'];
      kind = 'moon';
    } else if (h >= 5 && h < 12) {
      pool =
        day === 5
          ? ['Доброе утро', 'Отличной пятницы', 'Бодрого утра']
          : day === 0 || day === 6
            ? ['Доброе утро', 'Отличных выходных', 'Доброго уикенда']
            : ['Доброе утро', 'Продуктивного дня', 'Бодрого утра'];
      kind = 'sun';
    } else if (h >= 12 && h < 18) {
      pool = ['Добрый день', 'Хорошего дня', 'На своей волне'];
      kind = 'sun';
    } else {
      pool = ['Добрый вечер', 'Время выдохнуть', 'Вечерний вайб'];
      kind = 'moon';
    }

    const phrase = pool[phraseSeed % pool.length];
    const isQuestion = phrase === 'Не спится';
    if (!name) {
      return { lead: isQuestion ? `${phrase}?` : phrase, name: '', suffix: '', kind };
    }
    return {
      lead: `${phrase}, `,
      name,
      suffix: isQuestion ? '?' : '',
      kind,
    };
  }

  const centerBanner = $derived.by(() => {
    const base = getTimeGreetingParts(userDisplayName);
    if (greetingMode === 'greeting' || !track) return base;
    if (vibeEffective === 'slowed') {
      return { lead: 'Ночной вайб · ', name: 'Slowed + Reverb', suffix: '', kind: 'moon' as const };
    }
    if (vibeEffective === 'nightcore') {
      return { lead: 'Ускоренный вайб · ', name: 'Nightcore', suffix: '', kind: 'sparkles' as const };
    }
    if (waveActive && waveConfig.mood && waveConfig.mood !== 'mix') {
      return {
        lead: 'Твоя волна · ',
        name: MOOD_LABELS[waveConfig.mood] ?? waveConfig.mood,
        suffix: '',
        kind: 'sparkles' as const,
      };
    }
    if (likedIds.has(track.id)) {
      return {
        lead: userDisplayName ? 'В твоём любимом, ' : 'В твоём любимом',
        name: userDisplayName,
        suffix: '',
        kind: 'sparkles' as const,
      };
    }
    if (track.audioQuality?.toLowerCase().includes('flac')) {
      return {
        lead: 'Lossless FLAC',
        name: userDisplayName ? ` · ${userDisplayName}` : '',
        suffix: '',
        kind: 'sparkles' as const,
      };
    }
    return base;
  });

  let dragQueueId = $state<string | null>(null);
  let dragOverQueueId = $state<string | null>(null);
  let shareCardStatus = $state('');

  async function handleShareCard() {
    if (!track) return;
    shareCardStatus = '...';
    try {
      const res = await shareTrackCardPng(track);
      shareCardStatus = res === 'copied' ? 'PNG скопирован!' : 'PNG сохранён!';
    } catch {
      shareCardStatus = 'Ошибка';
    } finally {
      setTimeout(() => {
        shareCardStatus = '';
      }, 2200);
    }
  }

  function handleQueueDrop(targetId: string) {
    if (!dragQueueId || dragQueueId === targetId || !onReorderQueue) {
      dragQueueId = null;
      dragOverQueueId = null;
      return;
    }
    const list = [...upNext];
    const fromIdx = list.findIndex((t) => t.id === dragQueueId);
    const toIdx = list.findIndex((t) => t.id === targetId);
    dragQueueId = null;
    dragOverQueueId = null;
    if (fromIdx < 0 || toIdx < 0) return;
    const [moved] = list.splice(fromIdx, 1);
    list.splice(toIdx, 0, moved);
    onReorderQueue(list);
  }

  function startQueuePointerDrag(e: PointerEvent, itemId: string) {
    if (e.button !== 0 || !onReorderQueue || waveActive) return;
    e.preventDefault();
    e.stopPropagation();
    dragQueueId = itemId;
    dragOverQueueId = itemId;

    const onMove = (ev: PointerEvent) => {
      const el = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>('[data-qid]');
      const hitId = el?.dataset.qid;
      if (hitId) {
        dragOverQueueId = hitId;
      }
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
      const target = dragOverQueueId;
      if (target) handleQueueDrop(target);
      else {
        dragQueueId = null;
        dragOverQueueId = null;
      }
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }

  let prevVolume = $state(80);
  let waveBusy = $state(false);
  let showWaveSettings = $state(false);
  let quickVibeMode = $state<QuickVibeMode>('chill');
  type RightPanelMode = 'default' | 'queue' | 'lyrics' | 'sound' | 'timer' | 'artist';
  const RIGHT_TAB_STORAGE_KEY = 'flowly_right_panel_mode_v1';
  let rightPanelMode = $state<RightPanelMode>((() => {
    try {
      const saved = typeof localStorage !== 'undefined' ? localStorage.getItem(RIGHT_TAB_STORAGE_KEY) : null;
      if (saved === 'default' || saved === 'queue' || saved === 'lyrics' || saved === 'sound' || saved === 'timer' || saved === 'artist') {
        return saved;
      }
    } catch {}
    return 'lyrics';
  })());
  let lyricsAvailable = $state<boolean | null>(null);
  let showSpeedPitchPop = $state(false);

  const QUICK_VIBE_SEEDS: Record<QuickVibeMode, string> = {
    focus: 'activity:work',
    chill: 'mood:calm',
    energetic: 'mood:energetic',
  };

  function handleQuickVibeSelect(next: QuickVibeMode, launch = true) {
    quickVibeMode = next;
    if (launch) {
      waveBusy = true;
      void onStartWave(waveConfig.sourceFilter ?? null, [QUICK_VIBE_SEEDS[next]]).finally(() => {
        waveBusy = false;
      });
    }
  }

  function toggleRightMode(target: RightPanelMode) {
    rightPanelMode = rightPanelMode === target ? 'default' : target;
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(RIGHT_TAB_STORAGE_KEY, rightPanelMode);
      }
    } catch {}
  }

  const MIX_EFFECT_LABELS: Record<string, string> = {
    SmoothFade: 'Плавный кроссфейд',
    PhraseBassSwap: 'Фразовый Bass Swap',
    BassSwap: 'Bass Swap',
    EchoOutWash: 'Эхо-переход',
    EchoOut: 'Эхо-переход',
    BeatBlend: 'Ритм-сведение',
    PhraseMix: 'Фразовое сведение',
    EnergyMatch: 'Баланс энергии',
    Gapless: 'Бесшовный переход',
    LowPassSweep: 'Мягкий фильтр',
    FilterSweep: 'Фильтр-сведение',
  };

  function formatMixEffectLabel(raw: string | null | undefined): string {
    if (!raw) return 'AutoMix';
    const clean = raw.replace(/^PreRender:/i, '').trim();
    if (MIX_EFFECT_LABELS[clean]) return MIX_EFFECT_LABELS[clean];
    if (clean in djPresetLabels) return djPresetLabels[clean as MixPreset];
    return clean.replace(/([a-z])([A-Z])/g, '$1 $2');
  }

  function splitAudioQuality(raw: string | null | undefined): { codec: string; detail: string } | null {
    if (!raw) return null;
    const trimmed = raw.trim();
    if (!trimmed) return null;
    const parts = trimmed.split(/\s+/);
    if (parts.length >= 2) {
      return { codec: parts[0], detail: parts.slice(1).join(' ') };
    }
    return { codec: trimmed, detail: 'Качество' };
  }

  const trackDna = $derived(viewTrack ? getTrackAudioFeatures(viewTrack) : null);
  const trackQualityParts = $derived(splitAudioQuality(viewTrack?.audioQuality));
  let showMoreMenu = $state(false);
  let moreBtnEl = $state<HTMLButtonElement | null>(null);
  let showLyrics = $state(false);
  // Свой звук без цензуры (override) для текущего трека
  let showCensorOverride = $state(false);
  let overrideInput = $state('');
  let showSamples = $state(false);
  let samplesLoading = $state(false);
  let samplesTrackId = $state<string | null>(null);
  let samplesData = $state<import('../types').TrackSamplesResponse | null>(null);
  let playingSampleMbid = $state<string | null>(null);
  let copied = $state(false);
  let tvIdle = $state(false);

  const collectionTracks = $derived.by(() => {
    const map = new Map<string, Track>();
    const add = (list: Track[]) => {
      for (const t of list) {
        if (!t?.id) continue;
        if (enabledSources.length > 0 && !enabledSources.includes(t.source)) continue;
        if (!map.has(t.id)) map.set(t.id, t);
      }
    };
    add(likedTracks);
    for (const pl of localPlaylists) {
      add(pl.tracks);
    }
    add(recentTracks);
    return [...map.values()];
  });

  // Подпись источника приходит из App (комната > тренды/поиск/плейлист > волна > коллекция)

  function playRandomFromCollection() {
    if (collectionTracks.length === 0) return;
    onPlayTrack(collectionTracks[0], collectionTracks, 'Из коллекции', 'shuffle');
  }
  let tvFullscreen = $state(false);
  let tvNow = $state(new Date());
  let tvIdleTimer: ReturnType<typeof setTimeout> | null = null;

  function bumpTvActivity() {
    tvIdle = false;
    if (tvIdleTimer) clearTimeout(tvIdleTimer);
    tvIdleTimer = setTimeout(() => {
      if (layoutStyle === 'tv-mode') tvIdle = true;
    }, 3500);
  }

  async function toggleTvFullscreen() {
    if (api.isTauri()) {
      try {
        const win = getCurrentWindow();
        const cur = await win.isFullscreen().catch(() => tvFullscreen);
        const next = !cur;
        await win.setFullscreen(next);
        tvFullscreen = next;
        return;
      } catch (e) {
        console.warn('Tauri setFullscreen failed, trying DOM fullscreen:', e);
      }
    }
    try {
      if (!document.fullscreenElement) {
        await document.documentElement.requestFullscreen();
        tvFullscreen = true;
      } else {
        await document.exitFullscreen();
        tvFullscreen = false;
      }
    } catch {
      // ignore
    }
  }

  $effect(() => {
    if (layoutStyle !== 'tv-mode') {
      tvIdle = false;
      return;
    }
    bumpTvActivity();
    const clock = setInterval(() => {
      tvNow = new Date();
    }, 15_000);
    return () => {
      clearInterval(clock);
      if (tvIdleTimer) clearTimeout(tvIdleTimer);
    };
  });

  let queueVisibleLimit = $state(60);

  let samplesReqSeq = 0;

  $effect(() => {
    void track?.id;
    showSamples = false;
    showMoreMenu = false;
    samplesTrackId = null;
    samplesData = null;
    samplesLoading = false;
    samplesReqSeq++;
    lyricsAvailable = null;
    queueVisibleLimit = 60;
  });

  // AI-проверка: текущий трек + видимая часть «Далее» (для меток AI)
  $effect(() => {
    if (!behavior.aiLabels) return;
    ensureAiTracks([...upNext.slice(0, queueVisibleLimit).map((t) => t.id), track?.id, ...queue.slice(0, 40).map((t) => t.id)]);
  });

  async function toggleSamplesPopover() {
    showSamples = !showSamples;
    showMoreMenu = false;
    const t = viewTrack;
    if (!showSamples || !t) return;
    if (samplesTrackId === t.id && samplesData) return;

    const reqId = t.id;
    const seq = ++samplesReqSeq;
    samplesTrackId = reqId;
    samplesLoading = true;
    try {
      const res = await api.getTrackSamples(t.artist, t.title);
      if (seq === samplesReqSeq && viewTrack?.id === reqId) {
        samplesData = res;
      }
    } catch {
      if (seq === samplesReqSeq && viewTrack?.id === reqId) {
        samplesData = { samples: [], whosampledUrl: '' };
      }
    } finally {
      if (seq === samplesReqSeq) samplesLoading = false;
    }
  }

  async function playSampleOriginal(sample: import('../types').TrackSample) {
    if (playingSampleMbid) return;
    playingSampleMbid = sample.mbid;
    try {
      const res = await api.searchGrouped(`${sample.artist} ${sample.title}`, null);
      const found = res.flatMap((g) => g.tracks)[0];
      if (found) {
        showSamples = false;
        onPlayTrack(found, [found]);
      }
    } finally {
      playingSampleMbid = null;
    }
  }

  const waveMoods: { id: WaveMood; label: string }[] = [
    { id: 'mix', label: 'Микс' },
    { id: 'energy', label: 'Энергия' },
    { id: 'chill', label: 'Чилл' },
    { id: 'discovery', label: 'Открытия' },
    { id: 'favorites', label: 'Любимое' },
  ];

  // ── Настройки «Моей волны» с сервера (rotor/wave/settings, как в yamusic-rs):
  // «Под занятие», «По характеру» (diversity), «Под настроение» (moodEnergy), «По языку»
  let waveGroups = $state<WaveSettingGroupUI[]>([]);
  let selectedSeeds = $state<Record<string, string>>({});
  let waveGroupsLoaded = false;
  let waveGroupsLoading = false;
  let waveGroupsError = $state(false);
  let showWaveTuning = $state(false);

  function parseWaveGroups(raw: Record<string, unknown>): WaveSettingGroupUI[] {
    const v = raw as Record<string, any>;
    const groups: WaveSettingGroupUI[] = [];
    const acts: WaveSettingOption[] = [];
    for (const b of (v?.blocks ?? []) as Record<string, any>[]) {
      if (b?.type !== 'contexts') continue;
      for (const it of b.items ?? []) {
        if (!it?.name || !it?.id?.tag) continue;
        acts.push({
          name: it.name,
          seed: `${it.id.type ?? 'activity'}:${it.id.tag}`,
          image: it.fullImageUrl ? String(it.fullImageUrl).replace('%%', '48x48') : undefined,
        });
      }
    }
    if (acts.length > 0) groups.push({ name: 'Под занятие', options: acts });
    const restrictions = (v?.settingRestrictions ?? {}) as Record<string, any>;
    for (const key of ['diversity', 'moodEnergy', 'language']) {
      const g = restrictions[key];
      if (!g) continue;
      const options: WaveSettingOption[] = (g.possibleValues ?? [])
        .map((o: Record<string, any>) => ({
          name: o?.name ?? '',
          seed: o?.serializedSeed ?? '',
          image: o?.imageUrl ? String(o.imageUrl).replace('%%', '48x48') : undefined,
        }))
        .filter((o: WaveSettingOption) => o.seed && o.name);
      if (options.length > 0) groups.push({ name: g.name ?? key, options });
    }
    return groups;
  }

  function loadWaveGroups() {
    if (waveGroupsLoaded || waveGroupsLoading || !enabledSources.includes('yandex')) return;
    waveGroupsLoading = true;
    waveGroupsError = false;
    void api
      .waveSettingGroups()
      .then((res) => {
        const parsed = res ? parseWaveGroups(res) : [];
        if (parsed.length > 0) {
          waveGroups = parsed;
          waveGroupsLoaded = true;
        } else {
          waveGroupsError = true;
        }
      })
      .catch(() => {
        waveGroupsError = true;
      })
      .finally(() => {
        waveGroupsLoading = false;
      });
  }

  $effect(() => {
    loadWaveGroups();
  });

  $effect(() => {
    if ((showWaveTuning || showWaveSettings) && !waveGroupsLoaded && waveGroupsError) {
      loadWaveGroups();
    }
  });

  // Восстановить выбор из сохранённой конфигурации, когда группы загрузились
  $effect(() => {
    if (waveGroups.length === 0) return;
    const saved = waveConfig.seeds ?? [];
    const restored: Record<string, string> = {};
    for (const g of waveGroups) {
      for (const o of g.options) {
        if (saved.includes(o.seed)) restored[g.name] = o.seed;
      }
    }
    selectedSeeds = restored;
  });

  // ── Настройки SoundCloud SoundWave (как в SoundCloud-Desktop) ──────────────
  type ScWaveMode = 'user' | 'from-track';
  const scGenresList: { id: string; label: string }[] = [
    { id: 'electronic', label: 'Электроника' },
    { id: 'hiphoprap', label: 'Хип-хоп' },
    { id: 'phonk', label: 'Фонк' },
    { id: 'trap', label: 'Трэп' },
    { id: 'rock', label: 'Рок' },
    { id: 'indie', label: 'Инди' },
    { id: 'pop', label: 'Поп' },
    { id: 'lofi', label: 'Лоу-фай' },
    { id: 'ambient', label: 'Амбиент' },
    { id: 'metal', label: 'Метал' },
  ];

  let scWaveMode = $state<ScWaveMode>('user');
  let scSelectedGenres = $state<string[]>([]);
  let scHideListened = $state<boolean>(true);

  $effect(() => {
    const saved = waveConfig.seeds ?? [];
    const genres = saved
      .filter((s) => s.startsWith('sc:genre:'))
      .map((s) => s.slice('sc:genre:'.length));
    if (genres.length > 0) scSelectedGenres = genres;
    if (saved.some((s) => s.startsWith('sc:mode:from-track:'))) scWaveMode = 'from-track';
    if (saved.includes('sc:hide_listened')) scHideListened = true;
  });

  function buildScSeeds(): string[] {
    const out: string[] = [];
    if (scWaveMode === 'from-track' && track?.source === 'soundcloud') {
      out.push(`sc:mode:from-track:${track.id.replace(/^sc:/, '')}`);
    }
    for (const g of scSelectedGenres) {
      out.push(`sc:genre:${g}`);
    }
    if (scHideListened) {
      out.push('sc:hide_listened');
    }
    return out;
  }

  function syncAllSeedsToConfig() {
    const combined = [...Object.values(selectedSeeds), ...buildScSeeds()];
    onWaveConfigChange({ ...waveConfig, seeds: combined });
  }

  function toggleScGenre(id: string) {
    if (scSelectedGenres.includes(id)) {
      scSelectedGenres = scSelectedGenres.filter((g) => g !== id);
    } else {
      scSelectedGenres = [...scSelectedGenres, id];
    }
    syncAllSeedsToConfig();
  }

  function setScMode(mode: ScWaveMode) {
    scWaveMode = mode;
    syncAllSeedsToConfig();
  }

  function toggleScHideListened() {
    scHideListened = !scHideListened;
    syncAllSeedsToConfig();
  }

  function toggleWaveSeed(group: string, seed: string) {
    const next = { ...selectedSeeds };
    if (next[group] === seed) {
      delete next[group];
    } else {
      next[group] = seed;
    }
    selectedSeeds = next;
    syncAllSeedsToConfig();
  }

  const effectiveWaveSource = $derived<SourceKind | 'mix'>(
    waveConfig.sourceFilter ??
      (enabledSources.length === 1 ? enabledSources[0] : 'mix'),
  );

  const waveCardTitle = $derived(
    effectiveWaveSource === 'soundcloud'
      ? 'SoundWave · SC'
      : effectiveWaveSource === 'yandex'
        ? 'Моя волна'
        : 'Общая волна',
  );

  const waveTuneCount = $derived(
    effectiveWaveSource === 'soundcloud'
      ? scSelectedGenres.length + (scWaveMode === 'from-track' ? 1 : 0)
      : effectiveWaveSource === 'yandex'
        ? Object.keys(selectedSeeds).length
        : Object.keys(selectedSeeds).length + scSelectedGenres.length,
  );

  const djPresetLabels: Record<MixPreset, string> = {
    auto: 'Auto',
    fade: 'Fade',
    rise: 'Rise',
    muffle: 'Muffle',
    'bass-swap': 'Bass Swap',
    'bass-cut': 'Bass Cut',
  };

  const playbackModeInfo = $derived.by(() => {
    if (orderMode === 'smartMix') return { icon: 'smart-mix', label: 'Smart Mix (умный порядок)', active: true };
    if (shuffle || orderMode === 'shuffle') return { icon: 'shuffle-bold', label: 'Шафл (Shuffle)', active: true };
    if (repeat === 'one') return { icon: 'repeat-one-bold', label: 'Повтор 1 (Repeat One)', active: true };
    if (repeat === 'all') return { icon: 'repeat-bold', label: 'Повтор (Repeat All)', active: true };
    return { icon: 'repeat-linear', label: 'По порядку (Sequential)', active: false };
  });

  const isDevBuild = Boolean((import.meta as unknown as { env?: { DEV?: boolean } }).env?.DEV);
  let showAutomixIndicator = $state<boolean>(
    typeof localStorage !== 'undefined'
      ? localStorage.getItem('flowly_automix_indicator') !== null
        ? localStorage.getItem('flowly_automix_indicator') === '1'
        : isDevBuild
      : isDevBuild
  );
  let showDebugHud = $state<boolean>(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_debug_hud_enabled') === '1'
  );
  let hybridDiag = $state<import('../types').AutoMixHybridDiagnostics | null>(
    typeof window !== 'undefined'
      ? ((window as unknown as Record<string, unknown>).__flowlyHybridDiag as import('../types').AutoMixHybridDiagnostics | null) ?? null
      : null
  );
  let mixingProgressPct = $state<number>(0);

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onDiag = (ev: Event) => {
      hybridDiag = (ev as CustomEvent<import('../types').AutoMixHybridDiagnostics>).detail;
    };
    const onInd = (ev: Event) => {
      showAutomixIndicator = Boolean((ev as CustomEvent<boolean>).detail);
    };
    const onHud = (ev: Event) => {
      showDebugHud = Boolean((ev as CustomEvent<boolean>).detail);
    };
    window.addEventListener('flowly:hybrid-diag-updated', onDiag);
    window.addEventListener('flowly:automix-indicator-changed', onInd);
    window.addEventListener('flowly:debug-hud-changed', onHud);
    return () => {
      window.removeEventListener('flowly:hybrid-diag-updated', onDiag);
      window.removeEventListener('flowly:automix-indicator-changed', onInd);
      window.removeEventListener('flowly:debug-hud-changed', onHud);
    };
  });

  $effect(() => {
    if ((!showDebugHud && !showAutomixIndicator) || !hybridDiag?.mixingActive || !isPlaying || typeof window === 'undefined') {
      mixingProgressPct = 0;
      return;
    }
    let raf = 0;
    const tick = () => {
      if (document.hidden) {
        raf = 0;
        return;
      }
      const startCtx = hybridDiag?.mixingStartedCtxSec;
      const dur = hybridDiag?.mixingDurationSec;
      if (startCtx !== null && startCtx !== undefined && dur && dur > 0) {
        const nowCtx = audioEngine.getClockTime();
        const pct = Math.max(0, Math.min(100, Math.round(((nowCtx - startCtx) / dur) * 100)));
        mixingProgressPct = pct;
        if (pct < 100 && hybridDiag?.mixingActive) {
          raf = requestAnimationFrame(tick);
        }
      }
    };
    const onVis = () => {
      cancelAnimationFrame(raf);
      raf = 0;
      if (!document.hidden && hybridDiag?.mixingActive && isPlaying) {
        raf = requestAnimationFrame(tick);
      }
    };
    document.addEventListener('visibilitychange', onVis);
    if (!document.hidden) {
      raf = requestAnimationFrame(tick);
    }
    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener('visibilitychange', onVis);
    };
  });

  const isLiked = $derived(track ? likedIds.has(track.id) : false);

  function copyTrackLink() {
    if (!track) return;
    navigator.clipboard?.writeText(`${track.artist} — ${track.title}\n${track.externalUrl}`).catch(() => {});
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const currentAuth = $derived(
    track ? authStatuses.find((a) => a.source === track.source) ?? null : null
  );

  const leftWave = $derived(
    waveActive
      ? (waveTracks.length ? waveTracks : queue)
          .filter((t) => enabledSources.includes(t.source))
          .slice(0, 25)
      : []
  );
  const upNext = $derived.by(() => {
    const allowed = queue.filter((t) => enabledSources.includes(t.source));
    if (shuffle && !waveActive && shuffleOrder.length > 0) {
      const byId = new Map(allowed.map((t) => [t.id, t]));
      const ordered = shuffleOrder
        .map((id) => byId.get(id))
        .filter((t): t is Track => Boolean(t));
      if (ordered.length > 0) return ordered;
    }
    if (!track) return allowed;
    const idx = allowed.findIndex((t) => t.id === track.id);
    if (idx === -1) return allowed;
    if (waveActive || repeat !== 'all') {
      return allowed.slice(idx + 1);
    }
    return [...allowed.slice(idx + 1), ...allowed.slice(0, idx)];
  });

  const camelotTransition = $derived.by(() => {
    if (!mix?.enabled || !track || upNext.length === 0) return null;
    const fA = getTrackAudioFeatures(track);
    const fB = getTrackAudioFeatures(upNext[0]);
    if (!fA.analyzed || !fB.analyzed) return null;
    const compat = camelotCompatibility(fA.camelot, fB.camelot);
    const tone = compat >= 0.88 ? 'emerald' : compat >= 0.55 ? 'sky' : 'amber';
    const hint =
      compat >= 0.88
        ? 'Гармоничный переход (Smart Mix)'
        : compat >= 0.55
          ? 'Плавный тональный переход (Smart Mix)'
          : 'Контрастный переход (Smart Mix)';
    return {
      from: fA.camelot,
      to: fB.camelot,
      tone,
      title: `${hint}: ${fA.camelot} → ${fB.camelot}`,
    } as const;
  });

  function toggleMute() {
    if (volume > 0) {
      prevVolume = volume;
      onVolumeChange(0);
    } else {
      onVolumeChange(prevVolume || 80);
    }
  }

  async function launchWave(overrideSource?: SourceKind | null) {
    waveBusy = true;
    const targetSource = overrideSource !== undefined ? overrideSource : waveConfig.sourceFilter;
    try {
      const seeds =
        targetSource === 'soundcloud'
          ? buildScSeeds()
          : targetSource === 'yandex'
            ? Object.values(selectedSeeds)
            : [...Object.values(selectedSeeds), ...buildScSeeds()];
      await onStartWave(targetSource, seeds);
      showWaveSettings = false;
    } finally {
      waveBusy = false;
    }
  }

  let artistInfo = $state<ArtistYandexInfo | null>(null);
  let artistLoading = $state(false);
  const artistCache = new Map<string, ArtistYandexInfo | null>();

  const primaryArtistName = $derived.by(() => {
    if (!viewTrack?.artist) return '';
    return viewTrack.artist.split(/[,&]/)[0]?.trim() || viewTrack.artist;
  });

  $effect(() => {
    const name = primaryArtistName;
    if (!name) {
      artistInfo = null;
      artistLoading = false;
      return;
    }
    if (artistCache.has(name)) {
      artistInfo = artistCache.get(name) ?? null;
      artistLoading = false;
      return;
    }
    let cancelled = false;
    artistInfo = null;
    artistLoading = true;
    api
      .getArtistYandexInfo(name)
      .then((res) => {
        if (cancelled) return;
        artistCache.set(name, res);
        artistInfo = res;
      })
      .catch(() => {
        if (!cancelled) artistInfo = null;
      })
      .finally(() => {
        if (!cancelled) artistLoading = false;
      });
    return () => {
      cancelled = true;
    };
  });

  function formatListeners(n: number): string {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)} млн слушателей/мес`;
    if (n >= 1_000) return `${Math.round(n / 1_000)} тыс. слушателей/мес`;
    return `${n} слушателей/мес`;
  }

  // Hover-превью похожих артистов (задержка 350 мс + ducking основного трека)
  let previewArtistId = $state<string | null>(null);
  let previewProgress = $state(0);
  let previewStartSec = 0;
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;
  let previewAudioEl = $state<HTMLAudioElement | undefined>(undefined);
  const previewTrackCache = new Map<string, Track | null>();
  const PREVIEW_MAX_SEC = 24;

  function stopArtistPreview() {
    if (hoverTimer) {
      clearTimeout(hoverTimer);
      hoverTimer = null;
    }
    if (previewAudioEl) {
      previewAudioEl.pause();
      previewAudioEl.removeAttribute('src');
    }
    if (previewArtistId !== null) {
      previewArtistId = null;
      previewProgress = 0;
      onDuckMainAudio(false);
    }
  }

  function handleSimilarEnter(artistId: string, artistName: string) {
    if (hoverTimer) clearTimeout(hoverTimer);
    hoverTimer = setTimeout(async () => {
      hoverTimer = null;
      previewArtistId = artistId;
      previewProgress = 0;
      let tr: Track | null = null;
      if (previewTrackCache.has(artistId)) {
        tr = previewTrackCache.get(artistId) ?? null;
      } else {
        tr = await api.getArtistPreviewTrack(artistId, artistName).catch(() => null);
        previewTrackCache.set(artistId, tr);
      }
      if (previewArtistId !== artistId || !tr?.playbackUrl || !previewAudioEl) {
        if (previewArtistId === artistId) stopArtistPreview();
        return;
      }
      const rawUrl = tr.playbackUrl;
      const proxied =
        audioProxyPort > 0 && rawUrl.startsWith('http')
          ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${tr.source}&url=${encodeURIComponent(rawUrl)}`
          : rawUrl;
      const startAt = tr.duration > 40 ? Math.min(45, Math.floor(tr.duration * 0.3)) : 0;
      previewStartSec = startAt;
      audioEngine.attachExtraAudio(previewAudioEl);
      previewAudioEl.src = proxied;
      previewAudioEl.volume = Math.max(0.05, Math.min(1, volume / 100));
      const startPlay = () => {
        if (!previewAudioEl || previewArtistId !== artistId) return;
        if (startAt > 0 && Number.isFinite(previewAudioEl.duration) && previewAudioEl.duration > startAt + 5) {
          previewAudioEl.currentTime = startAt;
        }
        onDuckMainAudio(true);
        previewAudioEl.play().catch(() => stopArtistPreview());
      };
      previewAudioEl.onloadedmetadata = startPlay;
      previewAudioEl.load();
    }, 350);
  }

  function handlePreviewTimeUpdate() {
    if (!previewAudioEl || !previewArtistId) return;
    const elapsed = Math.max(0, previewAudioEl.currentTime - previewStartSec);
    previewProgress = Math.min(1, elapsed / PREVIEW_MAX_SEC);
    if (elapsed >= PREVIEW_MAX_SEC) {
      stopArtistPreview();
    }
  }

  $effect(() => {
    void track?.id;
    return () => {
      stopArtistPreview();
    };
  });

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

{#if layoutStyle === 'tv-mode'}
  <section
    class="tv-stage"
    class:tv-idle={tvIdle}
    role="presentation"
    onpointermove={bumpTvActivity}
    onclick={bumpTvActivity}
  >
    <!-- Кинозал: размытый фон обложки + виньетка -->
    {#if (displayTrack ?? track)?.artwork}
      <div class="tv-bg-art" style="background-image: url({(displayTrack ?? track)?.artwork})" aria-hidden="true"></div>
    {/if}
    <div class="tv-dim" aria-hidden="true"></div>

    <div class="tv-top-actions">
      {#if track}
        <button
          type="button"
          class="tv-mode-pill"
          class:on={showLyrics}
          onclick={() => (showLyrics = !showLyrics)}
          title="Переключить: Часы / Текст песни"
        >
          <Quote size={13} />
          <span>{showLyrics ? 'Часы и очередь' : 'Текст песни'}</span>
        </button>
      {/if}
      <button
        type="button"
        class="tv-fs-btn"
        onclick={toggleTvFullscreen}
        title={tvFullscreen ? 'Выйти из полного экрана' : 'Полный экран (TV)'}
        aria-label="Полный экран"
      >
        {#if tvFullscreen}
          <Minimize2 size={16} />
        {:else}
          <Maximize2 size={16} />
        {/if}
      </button>
    </div>

    <div class="tv-left">
      {#if track}
        <div class="tv-cover-wrap" class:playing={isPlaying}>
          <img
            class="tv-cover"
            src={track.artwork}
            alt={track.title}
            style={transitionActive && transitionIncomingTrack?.artwork
              ? `opacity: ${Math.max(0, 1 - transitionProgress)}; transform: scale(${1 - 0.02 * transitionProgress}); will-change: opacity, transform;`
              : ''}
          />
          {#if transitionActive && transitionIncomingTrack?.artwork}
            <img
              class="tv-cover"
              src={transitionIncomingTrack.artwork}
              alt={transitionIncomingTrack.title}
              style={`position: absolute; inset: 0; opacity: ${Math.max(0, Math.min(1, transitionProgress))}; transform: scale(${0.98 + 0.02 * transitionProgress}); will-change: opacity, transform;`}
            />
          {/if}
        </div>
        <div class="tv-meta" style={`opacity: ${metaFadeOpacity}; will-change: opacity;`}>
          <h1 class="tv-title">{displayTrack?.title ?? track.title}</h1>
          <div class="tv-artist-row">
            <button type="button" class="artist-link" onclick={() => onOpenArtist((displayTrack ?? track).artist)}>
              {(displayTrack ?? track).artist}
            </button>
            {#if enabledSources.length > 1 || (displayTrack ?? track).source === 'local'}
              <SourceBadge source={(displayTrack ?? track).source} showLabel={true} />
            {/if}
          </div>
          {#if (displayTrack ?? track).album || (displayTrack ?? track).releaseYear || (displayTrack ?? track).genre}
            {@const tvMeta = displayTrack ?? track}
            <div class="tv-sub">
              {#if tvMeta.album}
                <button type="button" class="inline-meta-link" onclick={() => onOpenAlbum(tvMeta.artist, tvMeta.album)}>
                  {tvMeta.album}
                </button>
              {/if}
              {#if tvMeta.releaseYear} · {tvMeta.releaseYear}{/if}
              {#if tvMeta.genre} · {formatGenre(tvMeta.genre)}{/if}
            </div>
          {/if}
        </div>

        <div class="tv-controls">
          <ProgressBarMD3 {positionSec} durationSec={displayDurationSec} {isPlaying} {onSeek} />
          <div class="tv-transport">
            <button type="button" class="circle-act" class:liked={isLiked} onclick={() => onToggleLike(track)} aria-label="Лайк">
              <Heart size={15} fill={isLiked ? 'currentColor' : 'none'} />
            </button>
            <button type="button" class="t-btn" onclick={onPrev} aria-label="Назад">
              <SkipBack size={20} />
            </button>
            <button type="button" class="t-play" onclick={onTogglePlay} aria-label={isPlaying ? 'Пауза' : 'Плей'}>
              {#if isPlaying}
                <Pause size={22} fill="currentColor" />
              {:else}
                <Play size={22} fill="currentColor" />
              {/if}
            </button>
            <button type="button" class="t-btn" onclick={onNext} aria-label="Вперёд">
              <SkipForward size={20} />
            </button>
            <button type="button" class="circle-act" class:on={showLyrics} onclick={() => (showLyrics = !showLyrics)} title="Текст / Часы" aria-label="Текст">
              <Quote size={14} />
            </button>
          </div>
          <div class="tv-volume">
            <button type="button" class="tv-vol-btn" onclick={toggleMute} aria-label="Mute">
              {#if volume === 0}
                <VolumeX size={14} />
              {:else}
                <Volume2 size={14} />
              {/if}
            </button>
            <input
              type="range"
              min="0"
              max="100"
              value={volume}
              aria-label="Громкость"
              oninput={(e) => onVolumeChange(Number((e.target as HTMLInputElement).value))}
            />
            <span class="tv-vol-pct">{volume}%</span>
          </div>
        </div>
      {/if}
    </div>

    <div class="tv-right">
      {#if showLyrics && track}
        <div class="tv-lyrics-wrap">
          <LyricsPanel track={viewTrack ?? track} {positionSec} {isPlaying} {onSeek} />
        </div>
      {:else}
        <div class="tv-lounge">
          <div class="tv-clock">
            {tvNow.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' })}
          </div>
          <div class="tv-date">
            {tvNow.toLocaleDateString('ru-RU', { weekday: 'long', day: 'numeric', month: 'long' })}
          </div>
          {#if upNext.length > 0}
            <div class="tv-upnext-list">
              <span class="tv-un-lbl">Далее в очереди</span>
              {#each upNext.slice(0, 3) as item (item.id)}
                <button type="button" class="tv-upnext" onclick={() => onPlayTrack(item, undefined, 'Из очереди')}>
                  <img src={item.artwork} alt={item.title} />
                  <div class="tv-un-meta">
                    <div class="tv-un-title">{item.title}</div>
                    <div class="tv-un-art">{item.artist}</div>
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </section>
{:else}
<div class="details-root">
  {#snippet waveSettings()}
    {#if effectiveWaveSource === 'yandex' || effectiveWaveSource === 'mix'}
      {#if enabledSources.includes('yandex')}
        {#if waveGroups.length === 0}
          {#if waveGroupsError}
            <button type="button" class="wave-set-loading wave-set-retry" onclick={() => loadWaveGroups()}>
              Не удалось загрузить настройки · Повторить
            </button>
          {:else}
            <div class="wave-set-loading">Загружаем настройки волны...</div>
          {/if}
        {/if}
        {#each waveGroups as g (g.name)}
          <div class="wave-set-group">
            <span class="wave-set-name">{g.name}</span>
            <div class="wave-set-row">
              {#each g.options as o (o.seed)}
                <button
                  type="button"
                  class="wave-set-pill"
                  class:active={selectedSeeds[g.name] === o.seed}
                  title={o.name}
                  onmousedown={(e) => e.preventDefault()}
                  onclick={() => toggleWaveSeed(g.name, o.seed)}
                >
                  {o.name}
                </button>
              {/each}
            </div>
          </div>
        {/each}
      {/if}
    {/if}

    {#if effectiveWaveSource === 'soundcloud' || effectiveWaveSource === 'mix'}
      {#if enabledSources.includes('soundcloud')}
        <div class="wave-set-group">
          <span class="wave-set-name">Режим SoundWave</span>
          <div class="wave-set-row">
            <button
              type="button"
              class="wave-set-pill"
              class:active={scWaveMode === 'user'}
              onclick={() => setScMode('user')}
            >
              По моим лайкам
            </button>
            <button
              type="button"
              class="wave-set-pill"
              class:active={scWaveMode === 'from-track'}
              disabled={track?.source !== 'soundcloud'}
              title={track?.source === 'soundcloud' ? 'Подобрать похожие на текущий трек' : 'Включите трек SoundCloud'}
              onclick={() => setScMode('from-track')}
            >
              По треку
            </button>
            <button
              type="button"
              class="wave-set-pill"
              class:active={scHideListened}
              onclick={toggleScHideListened}
            >
              Без повторов
            </button>
          </div>
        </div>
        <div class="wave-set-group">
          <span class="wave-set-name">Жанры SoundCloud</span>
          <div class="wave-set-row">
            {#each scGenresList as g (g.id)}
              <button
                type="button"
                class="wave-set-pill"
                class:active={scSelectedGenres.includes(g.id)}
                onclick={() => toggleScGenre(g.id)}
              >
                {g.label}
              </button>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
  {/snippet}
  <section
    class="sc-stage tab-enter"
    role="presentation"
    class:jam-stage={jamActive}
    class:focus-stage={focusMode || clipMode === 'cinema'}
    class:cinema-stage={clipMode === 'cinema' && !!clipInfo?.streamUrl}
    class:cinema-idle={clipMode === 'cinema' && !!clipInfo?.streamUrl && cinemaIdle}
    class:kinetic-poster-stage={kineticPoster}
    onmousemove={clipMode === 'cinema' ? bumpCinemaActivity : undefined}
    onpointerdown={clipMode === 'cinema' ? bumpCinemaActivity : undefined}
  >
    {#if clipMode === 'cinema' && clipInfo?.streamUrl}
      <div class="cinema-bg" aria-hidden="true">
        <canvas bind:this={cinemaAmbientCanvas} width="64" height="36" class="cinema-ambient"></canvas>
        <video
          bind:this={cinemaVideoEl}
          class="cinema-video"
          class:pillarbox={cinemaPillarbox}
          src={clipInfo.streamUrl}
          crossorigin="anonymous"
          muted
          playsinline
          preload="auto"
          onloadedmetadata={() => {
            if (cinemaVideoEl && Number.isFinite(positionSec)) {
              try {
                cinemaVideoEl.currentTime = positionSec;
              } catch {}
            }
            if (cinemaVideoEl && isPlaying) void cinemaVideoEl.play().catch(() => {});
          }}
        ></video>
        <div class="cinema-vignette"></div>
      </div>
      <div class="cinema-hud">
        <span class="cinema-title" title={clipInfo.title}>{clipInfo.title}</span>
        <button
          type="button"
          class="clip-pill-btn"
          onclick={() => (clipMode = 'clip')}
          title="Вернуть в рамку постера"
        >
          <Minimize2 size={13} />
          <span>Постер</span>
        </button>
        <button
          type="button"
          class="clip-pill-btn"
          onclick={() => (clipMode = 'cover')}
          title="Показать обложку"
        >
          <ImageIcon size={13} />
          <span>Обложка</span>
        </button>
      </div>
    {/if}
    {#if !jamActive}
      <!-- Левая колонка: Моя волна (на общем динамическом фоне) и Медиатека / Расширенные настройки -->
      <aside class="side-panel side-left silk-left" aria-hidden={focusMode}>
        <div class="silk-wave-header">
          <div class="silk-wave-title-wrap">
            {#if waveActive}
              <span class="wave-live-dot"></span>
            {/if}
            <span class="silk-wave-title">{waveCardTitle}</span>
          </div>
          <div class="wave-head-acts">
            {#if waveActive}
              <button
                type="button"
                class="wave-gear"
                onmousedown={(e) => e.preventDefault()}
                onclick={onResetWave}
                title="Сбросить волну"
                aria-label="Сбросить волну"
              >
                <RotateCcw size={12} />
              </button>
            {/if}
            <button
              type="button"
              class="wave-gear"
              class:on={showWaveSettings}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => (showWaveSettings = !showWaveSettings)}
              title="Настройки волны"
              aria-label="Настройки волны"
            >
              <SlidersHorizontal size={12} />
            </button>
          </div>
        </div>

        <SilkWaveDial
          mode={quickVibeMode}
          {waveActive}
          {isPlaying}
          busy={waveBusy}
          ramSaver={ramSaverEnabled}
          onSelectMode={handleQuickVibeSelect}
          onToggleWave={() => void launchWave()}
        />

        {#if enabledSources.length > 1}
          <div class="silk-source-row">
            {#if enabledSources.includes('yandex')}
              <button
                type="button"
                class="silk-src-pill"
                class:active={waveConfig.sourceFilter === 'yandex'}
                onclick={() => onWaveConfigChange({ ...waveConfig, sourceFilter: 'yandex' })}
              >
                <span class="silk-src-dot ym"></span>
                <span>Яндекс Музыка</span>
              </button>
            {/if}
            {#if enabledSources.includes('soundcloud')}
              <button
                type="button"
                class="silk-src-pill"
                class:active={waveConfig.sourceFilter === 'soundcloud'}
                onclick={() => onWaveConfigChange({ ...waveConfig, sourceFilter: 'soundcloud' })}
              >
                <span class="silk-src-dot sc"></span>
                <span>SC</span>
              </button>
            {/if}
            <button
              type="button"
              class="silk-src-pill"
              class:active={waveConfig.sourceFilter === null}
              onclick={() => onWaveConfigChange({ ...waveConfig, sourceFilter: null })}
            >
              <span>Микс</span>
            </button>
          </div>
        {:else}
          <div class="silk-source-single">
            <span class="silk-src-dot ym"></span>
            <span>{effectiveWaveSource === 'soundcloud' ? 'SoundCloud' : 'Яндекс Музыка'}</span>
          </div>
        {/if}

        {#if !showWaveSettings}
          <button type="button" class="silk-wave-cta" disabled={waveBusy} onclick={() => launchWave()}>
            <Play size={13} fill="currentColor" />
            <span>{waveBusy ? 'Подбираем...' : waveActive ? 'Обновить волну' : 'Включить волну'}</span>
          </button>

          {#if continueItems.length > 0}
            <div class="silk-continue-section">
              <div class="silk-left-subhead">Продолжить слушать</div>
              <div class="silk-continue-grid">
                {#each continueItems as item (item.id)}
                  <button
                    type="button"
                    class="silk-continue-card"
                    onclick={() => {
                      if (item.kind === 'album') onOpenAlbum?.(item.artist, item.album);
                      else if (onOpenPlaylist) onOpenPlaylist(item.playlistId);
                      else onOpenPlaylists();
                    }}
                    title={`${item.title} — ${item.subtitle}`}
                  >
                    <div class="silk-continue-art">
                      <img src={item.artwork} alt={item.title} loading="lazy" decoding="async" />
                    </div>
                    <span class="silk-continue-title">{item.title}</span>
                    <span class="silk-continue-sub">{item.subtitle}</span>
                  </button>
                {/each}
              </div>
            </div>
          {/if}

          <div class="silk-lib-section">
            <div class="silk-left-subhead">Медиатека</div>
            <div class="silk-lib-shortcuts">
              <button
                type="button"
                class="silk-lib-tile"
                onclick={() => onOpenLibrary()}
                title="Открыть любимые треки"
              >
                <span class="silk-lib-ico"><Heart size={19} /></span>
                <span class="silk-lib-lbl">Любимые</span>
                <span class="silk-lib-cnt">{likedTracks.length}</span>
              </button>
              <button
                type="button"
                class="silk-lib-tile"
                onclick={() => onOpenPlaylists()}
                title="Открыть плейлисты"
              >
                <span class="silk-lib-ico"><ListMusic size={19} /></span>
                <span class="silk-lib-lbl">Плейлисты</span>
                <span class="silk-lib-cnt">{totalPlaylistsCount ?? localPlaylists.length}</span>
              </button>
              <button
                type="button"
                class="silk-lib-tile"
                disabled={collectionTracks.length === 0}
                onclick={playRandomFromCollection}
                title="Включить случайный трек из вашей коллекции"
              >
                <span class="silk-lib-ico"><Shuffle size={19} /></span>
                <span class="silk-lib-lbl">Случайный</span>
              </button>
            </div>
          </div>

          <div class="silk-friends-section">
            <div class="silk-left-subhead">Друзья</div>
            {#if visibleFriends.length > 0}
              <div class="silk-friends-list">
                {#each visibleFriends as friend (friend.userId)}
                  {@const live = isFriendLive(friend)}
                  {@const online = isFriendOnline(friend)}
                  {@const hasTrack = Boolean(friend.trackId && friend.title)}
                  <div class="silk-friend-row" class:live>
                    <button
                      type="button"
                      class="silk-friend-ava"
                      class:live={live || online}
                      onclick={() => onOpenFriendProfile(friend.userId)}
                      title={`Открыть профиль ${friend.username}`}
                    >
                      {#if friend.avatarUrl}
                        <img src={friend.avatarUrl} alt={friend.username} loading="lazy" decoding="async" />
                      {:else}
                        <span>{friend.username.slice(0, 1).toUpperCase()}</span>
                      {/if}
                      {#if live || online}
                        <i class="silk-friend-dot" aria-hidden="true"></i>
                      {/if}
                    </button>

                    <button
                      type="button"
                      class="silk-friend-track-btn"
                      disabled={!hasTrack}
                      onclick={() => hasTrack && onPlayFriendTrack(friend)}
                      title={hasTrack ? `Включить ${friend.title} — ${friend.artist}` : friend.username}
                    >
                      <span class="silk-friend-meta">
                        <span class="silk-friend-top">
                          <span class="silk-friend-name">{friend.username}</span>
                          {#if live}
                            <span class="silk-friend-live-eq" aria-label="Слушает сейчас">
                              <i></i><i></i><i></i>
                            </span>
                          {:else if hasTrack}
                            <span class="silk-friend-time">
                              {formatRelativeListenTime(friend.lastPlayedAt || friend.updatedAt)}
                            </span>
                          {/if}
                        </span>
                        {#if hasTrack}
                          <span class="silk-friend-song">{friend.title} · {friend.artist}</span>
                        {:else if online}
                          <span class="silk-friend-song">В сети</span>
                        {:else}
                          <span class="silk-friend-song muted">Не в сети</span>
                        {/if}
                      </span>
                      {#if hasTrack && friend.artwork}
                        <img class="silk-friend-art" src={friend.artwork} alt="" loading="lazy" decoding="async" />
                      {/if}
                    </button>
                  </div>
                {/each}
              </div>
              <button type="button" class="silk-friends-all-btn" onclick={() => onOpenFriendsTab()}>
                <span>Все друзья</span>
              </button>
            {:else}
              <div class="silk-friends-empty">
                <span>
                  {friendsSignedIn
                    ? 'Добавьте друзей, чтобы видеть, что они слушают'
                    : 'Войдите в Flowly, чтобы видеть активность друзей'}
                </span>
                <button type="button" class="silk-friends-all-btn" onclick={() => onOpenFriendsTab()}>
                  <span>{friendsSignedIn ? 'Найти друзей' : 'Открыть профиль'}</span>
                </button>
              </div>
            {/if}
          </div>
        {:else}
          <div class="silk-wave-settings-panel">
            <div class="silk-wave-settings-scroll">
              {@render waveSettings()}
            </div>
            <button type="button" class="silk-wave-cta" disabled={waveBusy} onclick={() => launchWave()}>
              <Play size={13} fill="currentColor" />
              <span>{waveBusy ? 'Подбираем...' : 'Включить волну'}</span>
            </button>
          </div>
        {/if}
      </aside>
    {/if}

    <!-- Центральная сцена -->
    <div class="now-center">
      {#if track}
        {#key centerBanner.lead + centerBanner.name}
          <button
            type="button"
            class="np-greeting"
            onclick={toggleGreetingMode}
            title="Нажмите, чтобы переключить приветствие / статус"
          >
            <span>{centerBanner.lead}{#if centerBanner.name}<span class="np-greeting-name">{centerBanner.name}</span>{/if}{centerBanner.suffix}</span>
          </button>
        {/key}
        {#key (displayTrack ?? track).id}
          {@const titleParts = splitTrackTitle(displayTrack ?? track)}
          <h1
            class="np-heading"
            style={transitionActive ? `opacity: ${metaFadeOpacity}; will-change: opacity;` : ''}
          >
            {titleParts.title}
            <AiBadge show={behavior.aiLabels && isAiTrack((displayTrack ?? track).id)} />
          </h1>
          {#if titleParts.version}
            <div
              class="np-version"
              style={transitionActive ? `opacity: ${metaFadeOpacity}; will-change: opacity;` : ''}
            >
              {titleParts.version}
            </div>
          {/if}
        {/key}

        {#if track.source === 'yandex' && (censorReplaced || censorAvailable)}
          <div class="np-censor">
            {#if censorReplaced}
              <MicroBadge
                tone="emerald"
                dot
                title="Оригинал заменён на версию без цензуры из FckCensorData"
              >
                Без цензуры
              </MicroBadge>
            {:else}
              <MicroBadge
                muted
                title="В базе FckCensorData есть версия без цензуры — включи «Обход цензуры» в настройках, чтобы играть её"
              >
                С цензурой
              </MicroBadge>
            {/if}
          </div>
        {/if}

        <div
          class="artwork-wrap"
          class:playing={isPlaying}
          class:clip-art={clipMode === 'clip' && !!clipInfo?.streamUrl}
          class:cinema-hidden={clipMode === 'cinema' && !!clipInfo?.streamUrl}
        >
          <div class="artwork-glow"></div>
          <div class="artwork-media-box">
            {#if prevArtworkUrl}
              {#key prevArtworkUrl}
                <img
                  class="artwork-img artwork-prev"
                  src={prevArtworkUrl}
                  alt=""
                  aria-hidden="true"
                />
              {/key}
            {/if}
            {#if track.artwork}
              {@const isHandoffAdopt = lastHandoffIncomingId === track.id}
              <img
                class="artwork-img"
                class:no-enter={suppressCoverEnter || isHandoffAdopt || (transitionActive && !!transitionIncomingTrack?.artwork)}
                class:media-out={clipMode === 'clip' && !!clipInfo?.streamUrl}
                src={track.artwork}
                alt={track.title}
                style={transitionActive && transitionIncomingTrack?.artwork
                  ? `opacity: ${Math.max(0, 1 - transitionProgress)}; transform: scale(${1 - 0.02 * transitionProgress}); transition: none; will-change: opacity, transform;`
                  : isHandoffAdopt
                    ? 'opacity: 1; transform: scale(1); transition: none;'
                    : ''}
              />
            {:else}
              <div class="artwork-img artwork-placeholder">
                <Music2 size={56} />
              </div>
            {/if}
            {#if transitionActive && transitionIncomingTrack?.artwork}
              <img
                class="artwork-img"
                src={transitionIncomingTrack.artwork}
                alt={transitionIncomingTrack.title}
                style={`z-index: 2; opacity: ${Math.max(0, Math.min(1, transitionProgress))}; transform: scale(${0.98 + 0.02 * transitionProgress}); transition: none; will-change: opacity, transform;`}
              />
            {/if}
            {#if transitionActive && !ramSaverEnabled}
              {@const weaveOpacity = Math.sin(Math.max(0, Math.min(1, transitionProgress)) * Math.PI)}
              <svg
                class="silk-automix-weave"
                viewBox="0 0 200 200"
                preserveAspectRatio="none"
                aria-hidden="true"
                style={`opacity: ${(weaveOpacity * 0.72).toFixed(3)};`}
              >
                <path
                  d="M-10,124 C45,86 95,154 150,104 C178,78 196,92 212,84"
                  fill="none"
                  stroke="var(--accent)"
                  stroke-width="1.35"
                  stroke-dasharray="280"
                  stroke-dashoffset={(1 - transitionProgress) * 140}
                />
                <path
                  d="M-10,138 C52,166 106,88 158,124 C182,140 198,124 212,130"
                  fill="none"
                  stroke="rgba(255, 240, 236, 0.52)"
                  stroke-width="0.95"
                  stroke-dasharray="280"
                  stroke-dashoffset={(transitionProgress - 0.5) * 110}
                />
              </svg>
            {/if}
            {#if clipInfo?.streamUrl}
              <video
                bind:this={clipVideoEl}
                class="artwork-video"
                class:media-in={clipMode === 'clip'}
                src={clipInfo.streamUrl}
                muted
                playsinline
                preload="auto"
                onloadedmetadata={() => {
                  if (clipVideoEl && Number.isFinite(positionSec)) {
                    try {
                      clipVideoEl.currentTime = positionSec;
                    } catch {}
                  }
                  if (clipVideoEl && isPlaying && clipMode === 'clip') void clipVideoEl.play().catch(() => {});
                }}
              ></video>
            {/if}
          </div>
          {#if clipMode === 'clip' && clipInfo?.streamUrl}
            <div class="clip-switch-bar visible">
              <button
                type="button"
                class="clip-pill-btn"
                onclick={() => (clipMode = 'cover')}
                title="Показать обложку"
              >
                <ImageIcon size={12} />
                <span>Обложка</span>
              </button>
              <button
                type="button"
                class="clip-pill-btn"
                onclick={() => (clipMode = 'cinema')}
                title="Развернуть в режим Кинотеатр"
              >
                <Maximize2 size={12} />
                <span>Кинотеатр</span>
              </button>
            </div>
          {:else}
            <div class="clip-switch-bar" class:visible={clipLoading || !!clipError}>
              <button
                type="button"
                class="clip-pill-btn"
                disabled={clipLoading}
                onclick={() => void requestClip('clip', !!clipError)}
                title={clipError
                  ? `${clipError} · Нажмите, чтобы повторить`
                  : 'Найти и включить видеоклип с YouTube (первый запуск может занять ~5–10 сек)'}
              >
                <Film size={12} />
                <span>
                  {#if clipLoading}
                    Поиск клипа...
                  {:else if clipError}
                    Не найден · Повтор
                  {:else}
                    Клип
                  {/if}
                </span>
              </button>
            </div>
          {/if}
        </div>

        {#key (displayTrack ?? track).id}
          <div
            class="artist-row"
            style={transitionActive ? `opacity: ${metaFadeOpacity}; will-change: opacity;` : ''}
          >
            <ArtistLinks
              artist={(displayTrack ?? track).artist}
              {onOpenArtist}
              className="artist-link"
            />
            {#if enabledSources.length > 1 || (displayTrack ?? track).source === 'local'}
              <SourceBadge source={(displayTrack ?? track).source} showLabel={true} />
            {/if}
            <AiBadge show={behavior.aiLabels && isAiTrack((displayTrack ?? track).id)} />
          </div>
        {/key}

        <div class="meta-line">
          {#if viewTrack && (viewTrack.explicit || (viewTrack.id === track.id && censorAvailable))}
            <span class="explicit-badge" title="Explicit">E</span>
          {/if}
          {#if viewTrack?.album}
            <button
              type="button"
              class="inline-meta-link"
              onclick={() => viewTrack && onOpenAlbum(viewTrack.artist, viewTrack.album)}
              title="Открыть альбом"
            >
              {viewTrack.album}
            </button>
          {/if}
          {#if viewTrack?.releaseYear}
            <span>·</span>
            <span>{viewTrack.releaseYear}</span>
          {/if}
          <span>·</span>
          <SourceBadge source={(viewTrack ?? track).source} showLabel={true} />
          {#if viewTrack?.rating !== null && viewTrack?.rating !== undefined}
            <span>·</span>
            <span class="rating"><Star size={11} fill="currentColor" /> {viewTrack.rating.toFixed(1)}</span>
          {/if}
        </div>

        <!-- Waveform progress bar Silk + компактные действия -->
        {@const viewLiked = viewTrack ? likedIds.has(viewTrack.id) : false}
        <div class="wave-pill-row">
          <div class="wave-side-left">
            <button
              type="button"
              class="circle-act like-btn"
              class:liked={viewLiked}
              onclick={() => viewTrack && onToggleLike(viewTrack)}
              title={viewLiked ? 'Убрать из любимых' : 'Добавить в любимые'}
              aria-label="Лайк"
            >
              <Heart size={16} fill={viewLiked ? 'currentColor' : 'none'} />
            </button>

            <button
              type="button"
              class="circle-act dislike-btn"
              onclick={() => viewTrack && onDislikeTrack(viewTrack)}
              title="Не нравится (пропустить и не включать)"
              aria-label="Дизлайк"
            >
              <ThumbsDown size={15} />
            </button>

            <span class="wave-timecode">{formatDuration(positionSec)}</span>
          </div>

          <WaveformProgressBar
            trackId={(viewTrack ?? track).id}
            {positionSec}
            durationSec={displayDurationSec}
            {isPlaying}
            {onSeek}
            hideTimecodes={true}
            mixMarkerSec={showAutomixIndicator && mix?.enabled ? (hybridDiag?.plannedTriggerSec ?? null) : null}
            mixDurationSec={showAutomixIndicator && mix?.enabled ? (hybridDiag?.mixingActive ? (hybridDiag?.mixingDurationSec ?? hybridDiag?.plannedDurationSec ?? mix?.durationSec ?? 6) : (hybridDiag?.plannedDurationSec ?? mix?.durationSec ?? 6)) : null}
            mixActive={Boolean(showAutomixIndicator && hybridDiag?.mixingActive)}
            mixProgressPct={mixingProgressPct}
            mixEffect={formatMixEffectLabel(hybridDiag?.activeEffect || hybridDiag?.strategy)}
            mixNextTrack={upNext[0] ? { title: upNext[0].title, artist: upNext[0].artist } : null}
          />

          <div class="wave-side-right">
            <span class="wave-timecode">{formatDuration(displayDurationSec)}</span>
            <div class="vol-pop-wrap">
              <button
                type="button"
                class="circle-act"
                class:on={showMoreMenu || showSamples}
                bind:this={moreBtnEl}
                onclick={() => {
                  if (showSamples) {
                    showSamples = false;
                  } else {
                    showMoreMenu = !showMoreMenu;
                  }
                }}
                title="Ещё"
                aria-label="Ещё действия"
              >
                <MoreHorizontal size={15} />
              </button>

            {#if showSamples}
              <div class="samples-popover">
                <div class="pl-pop-title">Сэмплы в треке</div>
                {#if samplesLoading}
                  <div class="samples-msg">Поиск сэмплов...</div>
                {:else if samplesData && samplesData.samples.length > 0}
                  <div class="samples-list">
                    {#each samplesData.samples as smp (smp.mbid)}
                      <div class="sample-item">
                        <div class="sample-meta">
                          <span class="sample-rel">{smp.relation}</span>
                          <div class="sample-title">{smp.title}</div>
                          <div class="sample-artist">{smp.artist}</div>
                        </div>
                        <button
                          type="button"
                          class="sample-play"
                          disabled={playingSampleMbid === smp.mbid}
                          onclick={() => playSampleOriginal(smp)}
                          title="Включить оригинальный трек"
                        >
                          <Play size={12} fill="currentColor" />
                          <span>{playingSampleMbid === smp.mbid ? '...' : 'Оригинал'}</span>
                        </button>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <div class="samples-msg">Сэмплы в базе MusicBrainz не найдены.</div>
                {/if}
                {#if samplesData?.whosampledUrl}
                  <button
                    type="button"
                    class="pl-pop-item"
                    onclick={() => samplesData?.whosampledUrl && api.openExternalUrl(samplesData.whosampledUrl)}
                  >
                    <ExternalLink size={13} />
                    <span>Открыть на WhoSampled</span>
                  </button>
                {/if}
              </div>
            {/if}

            <SilkContextMenu
              open={showMoreMenu}
              track={viewTrack ?? track}
              anchorEl={moreBtnEl}
              {localPlaylists}
              {copied}
              {shareCardStatus}
              hasCensorOverride={hasOverride((viewTrack ?? track).id)}
              onClose={() => (showMoreMenu = false)}
              {onPlayNext}
              onShareCard={() => void handleShareCard()}
              onOpenSamples={toggleSamplesPopover}
              onCopyLink={copyTrackLink}
              onOpenExternal={() => api.openExternalUrl((viewTrack ?? track).externalUrl)}
              onToggleCensorOverride={() => {
                showMoreMenu = false;
                showCensorOverride = !showCensorOverride;
                overrideInput = getOverride((viewTrack ?? track).id)?.source ?? '';
              }}
              {onAddToPlaylist}
            />

            {#if showCensorOverride}
              <div class="more-popover">
                <div class="censor-override-box">
                  <input
                    type="text"
                    bind:value={overrideInput}
                    placeholder="URL или путь к файлу (mp3/flac)"
                    spellcheck="false"
                  />
                  <div class="override-actions">
                    <button
                      type="button"
                      onclick={() => {
                        setOverride(track.id, overrideInput, 'Свой звук');
                        showCensorOverride = false;
                      }}
                    >
                      Сохранить
                    </button>
                    <button
                      type="button"
                      onclick={() => {
                        clearOverride(track.id);
                        overrideInput = '';
                        showCensorOverride = false;
                      }}
                    >
                      Убрать замену
                    </button>
                  </div>
                  <p class="override-hint">
                    Свой звук играет вместо цензурной версии и имеет приоритет над базой. Применится при следующем воспроизведении трека.
                  </p>
                </div>
              </div>
            {/if}
            </div>
          </div>
        </div>

        <!-- Центральное управление: Повтор | Назад | Play/Pause | Вперёд | Перемешать -->
        <div class="transport">
          <div class="transport-core">
            <button
              type="button"
              class="t-btn"
              class:active={repeat !== 'off'}
              onclick={onCycleRepeat}
              title="Повтор"
              aria-label="Повтор"
            >
              {#if repeat === 'one'}
                <Repeat1 size={17} />
              {:else}
                <Repeat size={17} />
              {/if}
            </button>
            <button type="button" class="t-btn" onclick={onPrev} aria-label="Предыдущий трек">
              <SkipBack size={19} fill="currentColor" />
            </button>
            <button
              type="button"
              class="t-play"
              onclick={onTogglePlay}
              aria-label={isPlaying ? 'Пауза' : 'Воспроизвести'}
            >
              {#if isPlaying}
                <Pause size={22} fill="currentColor" />
              {:else}
                <Play size={22} fill="currentColor" />
              {/if}
            </button>
            <button type="button" class="t-btn" onclick={onNext} aria-label="Следующий трек">
              <SkipForward size={19} fill="currentColor" />
            </button>
            <button
              type="button"
              class="t-btn"
              class:active={playbackModeInfo.active || shuffle}
              onclick={onCyclePlaybackMode}
              title="Режим воспроизведения: {playbackModeInfo.label} (нажмите для смены)"
              aria-label="Режим воспроизведения"
            >
              {#if orderMode === 'smartMix'}
                <Sparkles size={17} />
              {:else}
                <Shuffle size={17} />
              {/if}
            </button>
          </div>
        </div>

        <div class="stage-volume">
          <button type="button" class="vol-mute" onclick={toggleMute} aria-label="Mute">
            {#if volume === 0}
              <VolumeX size={15} />
            {:else}
              <Volume2 size={15} />
            {/if}
          </button>
          <input
            type="range"
            min="0"
            max="100"
            value={volume}
            aria-label="Громкость"
            oninput={(e) => onVolumeChange(Number((e.target as HTMLInputElement).value))}
          />
          <span class="vol-pct">{volume}%</span>
        </div>

        {#if currentAuth && !currentAuth.connected}
          <button type="button" class="connect-hint" onclick={onGoSettings}>
            Подключить {currentAuth.source} для полного трека
          </button>
        {/if}
      {:else}
        <div class="empty-stage">
          <Music2 size={40} />
          <h2>Нет активного трека</h2>
          <p>Запустите «Мою волну» слева или выберите трек в Библиотеке / Поиске.</p>
        </div>
      {/if}
    </div>

    <!-- Правая колонка: Далее + Быстрые действия Silk -->
    <aside class="side-panel side-right silk-right" class:analog-right={layoutStyle === 'modern-analog'} aria-hidden={focusMode}>
      <div class="panel-head">
        <span>{waveActive ? 'Далее в волне' : 'Далее'}</span>
        <div class="panel-head-right">
          {#if camelotTransition}
            <MicroBadge
              tone={camelotTransition.tone}
              size="sm"
              dot
              tabular
              title={camelotTransition.title}
            >
              {camelotTransition.from} → {camelotTransition.to}
            </MicroBadge>
          {/if}
          {#if upNext.length > 0}
            <button
              type="button"
              class="silk-queue-link"
              class:active={rightPanelMode === 'queue'}
              onclick={() => toggleRightMode('queue')}
              title={rightPanelMode === 'queue' ? 'Свернуть очередь' : 'Открыть полную очередь'}
            >
              {rightPanelMode === 'queue' ? 'Свернуть' : `Очередь (${upNext.length})`}
            </button>
          {/if}
        </div>
      </div>

      <!-- Компактная карточка «Далее» с центрированным веером перекрывающихся обложек -->
      {#if upNext.length > 0}
        {@const nextTr = upNext[0]}
        <div class="silk-next-hero">
          <button
            type="button"
            class="silk-cover-stack"
            onclick={() => onPlayTrack(nextTr, undefined, 'Из очереди')}
            title={`Включить: ${nextTr.title}`}
            aria-label={`Включить следующий трек ${nextTr.title}`}
          >
            {#each stackCards as card (card.entryId)}
              {#if card.track.artwork}
                <img
                  class="silk-stack-img {card.role}"
                  class:entering-back={card.entering && card.role === 'pos-2'}
                  class:entering-front={card.entering && card.role === 'pos-0'}
                  src={card.track.artwork}
                  alt={card.track.title}
                  decoding="async"
                />
              {:else}
                <span class="silk-stack-img silk-stack-empty {card.role}"><Music2 size={16} /></span>
              {/if}
            {/each}
          </button>
          {#key nextTr.id}
            <div class="silk-next-meta" class:dir-rev={stackDir === 'rev'}>
              <button
                type="button"
                class="s-title-btn"
                onclick={() => onPlayTrack(nextTr, undefined, 'Из очереди')}
              >
                {formatTrackTitle(nextTr)}
              </button>
              <ArtistLinks
                artist={nextTr.artist}
                {onOpenArtist}
                className="s-link"
              />
            </div>
          {/key}
        </div>
      {:else}
        <div class="silk-next-empty">Очередь пуста — включите «Мою волну» или трек из библиотеки</div>
      {/if}

      <!-- Быстрые действия: Текст, Звук, Таймер, Артист -->
      <div class="silk-quick-actions" role="group" aria-label="Быстрые действия">
        <button
          type="button"
          class="silk-qa-btn"
          class:active={rightPanelMode === 'lyrics'}
          onclick={() => toggleRightMode('lyrics')}
          title="Текст песни"
        >
          <Quote size={14} />
          <span>Текст</span>
        </button>
        <button
          type="button"
          class="silk-qa-btn"
          class:active={rightPanelMode === 'sound'}
          onclick={() => toggleRightMode('sound')}
          title="Звук, EQ и AutoMix"
        >
          <Sliders size={14} />
          <span>Звук</span>
        </button>
        <button
          type="button"
          class="silk-qa-btn"
          class:active={rightPanelMode === 'timer' || sleepTimerSec !== null || sleepOnTrackEnd}
          onclick={() => toggleRightMode('timer')}
          title="Таймер сна"
        >
          <Moon size={14} />
          <span>
            {#if sleepTimerSec !== null}
              {Math.ceil(sleepTimerSec / 60)}м
            {:else if sleepOnTrackEnd}
              1 тр.
            {:else}
              Таймер
            {/if}
          </span>
        </button>
        <button
          type="button"
          class="silk-qa-btn"
          class:active={rightPanelMode === 'artist'}
          disabled={!track || !primaryArtistName}
          onclick={() => toggleRightMode('artist')}
          title="Об исполнителе"
        >
          <User size={14} />
          <span>Артист</span>
        </button>
      </div>

      <!-- Раскрывающийся блок внутри правой колонки -->
      {#if rightPanelMode === 'queue'}
        <div class="silk-right-drawer">
          <div class="track-stack">
            {#each upNext.slice(0, queueVisibleLimit) as item (item.id)}
              <div
                class="stack-item"
                class:dragging={dragQueueId === item.id}
                class:drag-over={dragOverQueueId === item.id && dragQueueId !== null && dragQueueId !== item.id}
                data-qid={item.id}
                role="listitem"
              >
                {#if onReorderQueue && !waveActive}
                  <button
                    type="button"
                    class="stack-grip"
                    title="Потяните, чтобы изменить порядок"
                    aria-label="Перетащить трек"
                    onpointerdown={(e) => startQueuePointerDrag(e, item.id)}
                  >
                    <GripVertical size={12} />
                  </button>
                {/if}
                <button
                  type="button"
                  class="stack-cover-btn"
                  onclick={() => onPlayTrack(item, undefined, 'Из очереди')}
                  aria-label={`Воспроизвести ${item.title}`}
                >
                  <img src={item.artwork} alt={item.title} loading="lazy" decoding="async" draggable="false" />
                </button>
                <div class="s-meta">
                  <button
                    type="button"
                    class="s-title-btn"
                    onclick={() => onPlayTrack(item, undefined, 'Из очереди')}
                  >
                    {formatTrackTitle(item)}
                  </button>
                  <div class="s-artist">
                    <ArtistLinks
                      artist={item.artist}
                      {onOpenArtist}
                      className="s-link"
                    />
                    {#if item.album && onOpenAlbum}
                      <span class="s-sep">·</span>
                      <button
                        type="button"
                        class="s-link"
                        onclick={() => onOpenAlbum(item.artist, item.album!)}
                        title={`Открыть альбом «${item.album}»`}
                      >
                        {item.album}
                      </button>
                    {/if}
                    <AiBadge show={behavior.aiLabels && isAiTrack(item.id)} />
                  </div>
                </div>
                <span class="s-dur">{formatDuration(item.duration)}</span>
                {#if onRemoveFromQueue && !waveActive}
                  <button
                    type="button"
                    class="stack-del-btn"
                    onclick={() => onRemoveFromQueue(item.id)}
                    title="Убрать из очереди"
                    aria-label="Убрать из очереди"
                  >
                    <X size={12} />
                  </button>
                {/if}
              </div>
            {/each}
            {#if upNext.length > queueVisibleLimit}
              <button
                type="button"
                class="queue-more-btn"
                onclick={() => (queueVisibleLimit += 60)}
              >
                Показать ещё (+{Math.min(60, upNext.length - queueVisibleLimit)} из {upNext.length - queueVisibleLimit})
              </button>
            {/if}
          </div>
          {#if recentTracks.length > 0}
            <div class="silk-history-head">Недавно играли</div>
            <div class="track-stack">
              {#each recentTracks.slice(0, 6) as hist (hist.id)}
                <div class="stack-item">
                  <button
                    type="button"
                    class="stack-cover-btn"
                    onclick={() => onPlayTrack(hist, undefined, 'Из истории')}
                    aria-label={`Воспроизвести ${hist.title}`}
                  >
                    <img src={hist.artwork} alt={hist.title} loading="lazy" decoding="async" />
                  </button>
                  <div class="s-meta">
                    <button type="button" class="s-title-btn" onclick={() => onPlayTrack(hist, undefined, 'Из истории')}>
                      {formatTrackTitle(hist)}
                    </button>
                    <div class="s-artist">
                      <ArtistLinks
                        artist={hist.artist}
                        {onOpenArtist}
                        className="s-link"
                      />
                    </div>
                  </div>
                  <span class="s-dur">{formatDuration(hist.duration)}</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {:else if rightPanelMode === 'lyrics' && (viewTrack ?? track) && lyricsAvailable !== false}
        {@const lyricsTrack = (viewTrack ?? track)!}
        <div class="silk-right-drawer silk-lyrics-drawer">
          <LyricsPanel
            track={lyricsTrack}
            {positionSec}
            {isPlaying}
            {onSeek}
            onAvailabilityChange={(avail) => {
              lyricsAvailable = avail;
            }}
          />
        </div>
      {:else if rightPanelMode === 'timer'}
        <div class="silk-right-drawer silk-timer-box">
          <div class="silk-timer-head">
            <span class="silk-timer-title"><Moon size={13} /><span>Таймер сна</span></span>
            <div class="silk-timer-head-r">
              {#if sleepTimerSec !== null}
                <span class="silk-timer-rem">{Math.floor(sleepTimerSec / 60)}:{String(sleepTimerSec % 60).padStart(2, '0')}</span>
              {:else if sleepOnTrackEnd}
                <span class="silk-timer-rem">После трека</span>
              {/if}
              <button type="button" class="silk-timer-close" onclick={() => toggleRightMode('timer')} aria-label="Закрыть таймер">
                <X size={12} />
              </button>
            </div>
          </div>
          <div class="silk-timer-pills">
            <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec <= 15 * 60 && sleepTimerSec > 0} onclick={() => onSetSleepTimer(15)}>15 мин</button>
            <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec > 15 * 60 && sleepTimerSec <= 30 * 60} onclick={() => onSetSleepTimer(30)}>30 мин</button>
            <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec > 30 * 60} onclick={() => onSetSleepTimer(60)}>1 час</button>
          </div>
          <button type="button" class="silk-timer-end-row" class:active={sleepOnTrackEnd} onclick={() => onSetSleepTimer(sleepOnTrackEnd ? null : 'track-end')}>
            <span>До конца трека</span>
            <span>→</span>
          </button>
        </div>
      {:else if rightPanelMode === 'artist' && track && primaryArtistName}
        <div class="artist-info-box">
          <div class="artist-info-head">
            <span>Об исполнителе</span>
            <button type="button" class="artist-open-link" onclick={() => onOpenArtist(primaryArtistName)}>
              Профиль →
            </button>
          </div>
          <button type="button" class="artist-info-card" onclick={() => onOpenArtist(primaryArtistName)}>
            {#if artistInfo?.artwork || track.artwork}
              <img class="artist-info-avatar" src={artistInfo?.artwork || track.artwork} alt={primaryArtistName} />
            {:else}
              <div class="artist-info-avatar placeholder"><User size={16} /></div>
            {/if}
            <div class="artist-info-meta">
              <div class="artist-info-name">{artistInfo?.name || primaryArtistName}</div>
              <div class="artist-info-sub">
                {#if artistLoading}
                  Загрузка...
                {:else if artistInfo?.monthlyListeners}
                  {formatListeners(artistInfo.monthlyListeners)}
                {:else if track.genre}
                  {formatGenre(track.genre)}
                {:else}
                  Исполнитель
                {/if}
              </div>
            </div>
          </button>
          {#if artistInfo?.latestRelease}
            <div class="artist-latest-release">
              <span>Последний релиз:</span>
              <b>{artistInfo.latestRelease.title}{artistInfo.latestRelease.year ? ` (${artistInfo.latestRelease.year})` : ''}</b>
            </div>
          {/if}

          {#if artistInfo?.similarArtists && artistInfo.similarArtists.length > 0}
            <div class="similar-artists-block">
              <div class="similar-head">
                <span>Похожие артисты</span>
                <span class="similar-hint">Наведите для превью</span>
              </div>
              <div class="similar-row">
                {#each artistInfo.similarArtists.slice(0, 5) as sa (sa.id)}
                  {@const isPrev = previewArtistId === sa.id}
                  <button
                    type="button"
                    class="similar-chip"
                    class:previewing={isPrev}
                    title={sa.name}
                    onpointerenter={() => handleSimilarEnter(sa.id, sa.name)}
                    onpointerleave={stopArtistPreview}
                    onclick={() => {
                      stopArtistPreview();
                      onOpenArtist(sa.name);
                    }}
                  >
                    <div class="similar-ring-wrap">
                      {#if sa.artwork}
                        <img src={sa.artwork} alt={sa.name} />
                      {:else}
                        <span class="similar-fallback">{sa.name.slice(0, 1).toUpperCase()}</span>
                      {/if}
                      {#if isPrev}
                        <svg class="similar-ring" viewBox="0 0 46 46">
                          <circle
                            cx="23"
                            cy="23"
                            r="21"
                            fill="none"
                            stroke="var(--accent)"
                            stroke-width="2.5"
                            stroke-dasharray={131.95}
                            stroke-dashoffset={131.95 * (1 - previewProgress)}
                            transform="rotate(-90 23 23)"
                          />
                        </svg>
                      {/if}
                    </div>
                    <span class="similar-name">{sa.name}</span>
                  </button>
                {/each}
              </div>
            </div>
          {/if}
        </div>
      {:else if rightPanelMode === 'sound'}
        <div class="dsp-box">
          <div class="dsp-head">
            <span>Настройки звука</span>
            <button type="button" class="dsp-open-btn" onclick={onOpenEqTab}>
              Эквалайзер →
            </button>
          </div>
          <div class="dsp-grid">
            <button type="button" class="dsp-tile" class:on={effects.eq_enabled} onclick={onToggleEq}>
              <span class="dsp-tile-ico"><Sliders size={13} /></span>
              <span class="dsp-tile-meta">
                <span class="dsp-tile-name">EQ</span>
                <span class="dsp-tile-val">{effects.eq_enabled ? effects.preset : 'Выкл'}</span>
              </span>
            </button>
            <button type="button" class="dsp-tile" class:on={effects.normalize_volume} onclick={onToggleNormalize}>
              <span class="dsp-tile-ico"><Volume2 size={13} /></span>
              <span class="dsp-tile-meta">
                <span class="dsp-tile-name">Баланс</span>
                <span class="dsp-tile-val">{effects.normalize_volume ? 'Вкл' : 'Выкл'}</span>
              </span>
            </button>
            <button type="button" class="dsp-tile" class:on={effects.spatial_audio} onclick={onToggleSpatial}>
              <span class="dsp-tile-ico"><Sparkles size={13} /></span>
              <span class="dsp-tile-meta">
                <span class="dsp-tile-name">3D-сцена</span>
                <span class="dsp-tile-val">{effects.spatial_audio ? 'Вкл' : 'Выкл'}</span>
              </span>
            </button>
            <button type="button" class="dsp-tile" class:on={mix.enabled} onclick={onToggleMix}>
              <span class="dsp-tile-ico"><Shuffle size={13} /></span>
              <span class="dsp-tile-meta">
                <span class="dsp-tile-name">Mix</span>
                <span class="dsp-tile-val">
                  {mix.enabled ? (djPresetLabels[mix.preset] ?? djPresetLabels[activeDjPreset]) : 'Выкл'}
                </span>
              </span>
            </button>
            <button
              type="button"
              class="dsp-tile dsp-tile-wide"
              class:on={vibeMode !== 'off' || showSpeedPitchPop}
              onclick={() => (showSpeedPitchPop = !showSpeedPitchPop)}
            >
              <span class="dsp-tile-ico"><Gauge size={13} /></span>
              <span class="dsp-tile-meta">
                <span class="dsp-tile-name">Темп / Vibe</span>
                <span class="dsp-tile-val">
                  {#if vibeMode === 'off'}
                    Обычный
                  {:else if vibeMode === 'auto'}
                    Авто → {vibeEffective === 'slowed' ? 'Slowed' : 'Nightcore'} {vibeRate.toFixed(2).replace(/\.?0+$/, '')}X
                  {:else if vibeMode === 'slowed'}
                    Slowed + Reverb · {vibeRate.toFixed(2).replace(/\.?0+$/, '')}X
                  {:else}
                    Nightcore · {vibeRate.toFixed(2).replace(/\.?0+$/, '')}X
                  {/if}
                </span>
              </span>
            </button>
          </div>
          {#if showSpeedPitchPop}
            {@const semi = vibeEffective === 'off' ? 0 : Math.round(12 * Math.log2(vibeRate) * 10) / 10}
            <div class="dsp-vibe-pop">
              <div class="dsp-vibe-seg">
                {#each [
                  { id: 'off', lbl: 'Обычный' },
                  { id: 'slowed', lbl: 'Slowed' },
                  { id: 'nightcore', lbl: 'Nightcore' },
                  { id: 'auto', lbl: 'Авто' },
                ] as opt (opt.id)}
                  <button
                    type="button"
                    class="dsp-vibe-opt"
                    class:active={vibeMode === opt.id}
                    onclick={() => onVibeChange(opt.id as VibePreset)}
                  >
                    {opt.lbl}
                  </button>
                {/each}
              </div>

              {#if vibeEffective !== 'off'}
                {@const isSlow = vibeEffective === 'slowed'}
                <div class="dsp-vibe-slider-head">
                  <span>{isSlow ? 'Slowed + Reverb' : 'Nightcore (скорость ↔ тон)'}</span>
                  <b>{vibeRate.toFixed(2).replace(/\.?0+$/, '')}X · {semi > 0 ? `+${semi}` : semi} ст</b>
                </div>
                <RadixSlider
                  value={vibeRate}
                  min={isSlow ? 0.72 : 1.06}
                  max={isSlow ? 0.95 : 1.38}
                  step={0.01}
                  ariaLabel="Сила эффекта"
                  onValueChange={(v) => onVibeChange(vibeMode, v)}
                />
              {/if}
            </div>
          {/if}
        </div>
      {:else}
        <!-- Now Playing Overview: редакционный Song DNA и информация о предстоящем AutoMix -->
        <div class="silk-overview-editorial">
          {#if track && trackDna}
            <div class="silk-dna-editorial" aria-label="Song DNA">
              <div class="dna-col">
                <span class="dna-val">{Math.round(trackDna.bpm)}</span>
                <span class="dna-key">BPM</span>
              </div>
              <div class="dna-sep" aria-hidden="true"></div>
              <div class="dna-col">
                <span class="dna-val">{trackDna.keyName}</span>
                <span class="dna-key">{trackDna.camelot}</span>
              </div>
              {#if trackQualityParts}
                <div class="dna-sep" aria-hidden="true"></div>
                <div class="dna-col">
                  <span class="dna-val">{trackQualityParts.codec}</span>
                  <span class="dna-key">{trackQualityParts.detail}</span>
                </div>
              {/if}
            </div>
          {/if}

          {#if mix?.enabled && hybridDiag && (hybridDiag.activeEffect || hybridDiag.strategy)}
            <div class="silk-automix-editorial">
              <div class="am-ed-head">
                <span class="am-ed-title">AutoMix</span>
                <span class="am-ed-mode">{djPresetLabels[mix.preset] ?? djPresetLabels[activeDjPreset]}</span>
              </div>
              <div class="am-ed-body">
                <span class="am-ed-effect">{formatMixEffectLabel(hybridDiag.activeEffect || hybridDiag.strategy)}</span>
                <span class="am-ed-dur">{Math.round(hybridDiag.mixingDurationSec ?? mix.durationSec)}с</span>
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </aside>
  </section>

  <audio
    bind:this={previewAudioEl}
    crossorigin="anonymous"
    ontimeupdate={handlePreviewTimeUpdate}
    onended={stopArtistPreview}
    onerror={stopArtistPreview}
  ></audio>
</div>
{/if}

<style>
  .automix-diag-strip {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 6px 10px;
    padding: 4px 10px;
    margin: -4px auto 4px;
    max-width: 100%;
    border-radius: 999px;
    background: rgba(16, 18, 26, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 10.5px;
    line-height: 1.2;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .am-badge {
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent, #818cf8) 20%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .am-badge.mixing {
    background: rgba(52, 211, 153, 0.2);
    color: #34d399;
  }

  .am-meta {
    color: var(--text-secondary);
  }

  .am-fallback {
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: #fbbf24;
  }
  .details-root {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .sc-stage {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    display: grid;
    grid-template-columns: clamp(244px, 18.5vw, 316px) minmax(0, 1fr) clamp(244px, 18.5vw, 316px);
    grid-template-rows: minmax(0, 1fr);
    gap: clamp(18px, 2.2vw, 40px);
    padding: clamp(12px, 1.6vh, 20px) clamp(24px, 3vw, 48px) 84px;
    align-items: stretch;
    transition:
      grid-template-columns 380ms cubic-bezier(0.22, 1, 0.36, 1),
      gap 380ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  /* В Jam-комнате левая панель скрыта — зеркальная пустая колонка держит сцену по центру окна */
  .sc-stage.jam-stage {
    grid-template-columns: 258px 1fr 258px;
  }

  .sc-stage.focus-stage {
    grid-template-columns: 0px 1fr 0px;
    gap: 0;
  }

  .sc-stage.jam-stage.focus-stage {
    grid-template-columns: 0px 1fr 0px;
  }

  .sc-stage.jam-stage .now-center {
    grid-column: 2;
  }

  .side-panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    transition:
      opacity 280ms cubic-bezier(0.22, 1, 0.36, 1),
      transform 380ms cubic-bezier(0.22, 1, 0.36, 1),
      filter 280ms ease;
  }

  .sc-stage.focus-stage .side-panel {
    opacity: 0;
    pointer-events: none;
    filter: blur(4px);
  }

  .sc-stage.focus-stage .side-left {
    transform: translateX(-28px) scale(0.96);
  }

  .sc-stage.focus-stage .side-right {
    transform: translateX(28px) scale(0.96);
  }

  .sc-stage .now-center {
    transition:
      transform 380ms cubic-bezier(0.22, 1, 0.36, 1),
      opacity 260ms ease;
  }

  .sc-stage.kinetic-poster-stage .now-center {
    opacity: 0;
    pointer-events: none;
    transform: scale(0.95);
  }

  .sc-stage.focus-stage .now-center {
    transform: scale(1.04);
  }

  .inline-lyrics-slot {
    width: 100%;
    max-width: 600px;
    height: 196px;
    margin-top: 14px;
    animation: pop-in 0.24s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    padding: 0 4px;
  }

  .wave-sources {
    display: flex;
    gap: 4px;
  }

  .track-stack {
    display: flex;
    flex-direction: column;
    gap: 5px;
    overflow-y: auto;
  }

  .queue-more-btn {
    margin-top: 4px;
    padding: 7px 10px;
    border-radius: 10px;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    text-align: center;
    transition: background-color 0.14s ease, color 0.14s ease;
  }

  .queue-more-btn:hover {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .stack-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 9px;
    border-radius: 10px;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--glass-highlight);
    color: inherit;
    text-align: left;
    transition: background-color 0.14s ease, border-color 0.14s ease, transform 0.1s ease;
  }

  .stack-item:hover {
    background: var(--glass-pill-hover);
  }

  .stack-item.dragging {
    opacity: 0.45;
  }

  .stack-item.drag-over {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.05));
  }

  .stack-grip {
    border: none;
    background: transparent;
    padding: 4px 2px;
    color: var(--text-muted);
    opacity: 0.5;
    display: grid;
    place-items: center;
    cursor: grab;
    flex-shrink: 0;
    margin-left: -3px;
    touch-action: none;
    transition: opacity 0.12s ease, color 0.12s ease;
  }

  .stack-grip:active {
    cursor: grabbing;
    color: var(--accent-text, var(--accent));
  }

  .stack-item:hover .stack-grip {
    opacity: 0.85;
  }

  .stack-del-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    width: 20px;
    height: 20px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0;
    flex-shrink: 0;
    transition: opacity 0.12s ease, background-color 0.12s ease, color 0.12s ease;
  }

  .stack-item:hover .stack-del-btn {
    opacity: 1;
  }

  .stack-del-btn:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
  }

  .stack-cover-btn {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    flex-shrink: 0;
    display: grid;
    place-items: center;
  }

  .stack-item img {
    width: 36px;
    height: 36px;
    border-radius: 6px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .s-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }

  .s-title-btn {
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    max-width: 100%;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
  }

  .s-title-btn:hover {
    text-decoration: underline;
  }

  .s-artist {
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
    max-width: 115px;
  }

  .s-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }

  .s-sep {
    opacity: 0.6;
    flex-shrink: 0;
  }

  .s-dur {
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .dsp-box {
    margin-top: auto;
    padding: 12px;
    border-radius: 14px;
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--glass-border);
    box-shadow: var(--glass-highlight);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .artist-info-box {
    padding: 12px;
    border-radius: 14px;
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--glass-border);
    box-shadow: var(--glass-highlight);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .artist-info-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    font-weight: 700;
    color: var(--text-secondary);
  }

  .artist-open-link {
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    padding: 0;
  }

  .artist-open-link:hover {
    text-decoration: underline;
  }

  .artist-info-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.14s ease;
  }

  .artist-info-card:hover {
    background: rgba(255, 255, 255, 0.05);
  }

  .artist-info-avatar {
    width: 44px;
    height: 44px;
    border-radius: 50%;
    object-fit: cover;
    flex-shrink: 0;
    border: 1px solid rgba(255, 255, 255, 0.12);
  }

  .artist-info-avatar.placeholder {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .artist-info-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .artist-info-name {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .artist-info-sub {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .artist-latest-release {
    font-size: 11px;
    color: var(--text-secondary);
    padding-top: 6px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .artist-latest-release b {
    color: var(--text-primary);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .similar-artists-block {
    padding-top: 8px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .similar-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 10.5px;
    color: var(--text-secondary);
    font-weight: 600;
  }

  .similar-hint {
    font-size: 10px;
    color: var(--text-muted);
    font-weight: 400;
  }

  .similar-row {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 6px;
  }

  .similar-chip {
    border: none;
    background: transparent;
    padding: 2px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    color: var(--text-secondary);
    transition: transform 130ms ease, color 130ms ease;
  }

  .similar-chip:hover,
  .similar-chip.previewing {
    transform: translateY(-2px);
    color: var(--text-primary);
  }

  .similar-ring-wrap {
    position: relative;
    width: 42px;
    height: 42px;
    border-radius: 50%;
    display: grid;
    place-items: center;
  }

  .similar-ring-wrap img,
  .similar-fallback {
    width: 38px;
    height: 38px;
    border-radius: 50%;
    object-fit: cover;
    border: 1px solid rgba(255, 255, 255, 0.14);
  }

  .similar-fallback {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.08);
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .similar-ring {
    position: absolute;
    inset: -2px;
    width: 46px;
    height: 46px;
    pointer-events: none;
  }

  .similar-name {
    width: 100%;
    font-size: 10px;
    text-align: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .side-panel.analog-right .track-stack {
    flex: 0 1 auto;
    max-height: 186px;
    overflow-y: auto;
    padding-right: 2px;
  }

  .side-panel.analog-right .dsp-box {
    margin-top: 0;
    flex: 0 0 auto;
    padding: 13px 14px;
    gap: 10px;
  }

  .side-panel.analog-right .dsp-head {
    font-size: 12px;
  }

  .side-panel.analog-right .dsp-grid {
    gap: 8px;
  }

  .side-panel.analog-right .dsp-tile {
    padding: 9px 10px;
  }

  .dsp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    font-weight: 700;
    color: var(--text-secondary);
  }

  .dsp-open-btn {
    border: none;
    background: transparent;
    padding: 0;
    color: var(--accent-text, var(--accent));
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    opacity: 0.9;
  }

  .dsp-open-btn:hover {
    opacity: 1;
    text-decoration: underline;
  }

  .dsp-tile-wide {
    grid-column: span 2;
  }

  .dsp-vibe-pop {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 8px;
    border-top: 1px solid rgba(255, 255, 255, 0.07);
  }

  .dsp-vibe-seg {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 4px;
    padding: 3px;
    border-radius: 10px;
    background: rgba(0, 0, 0, 0.25);
    border: 1px solid rgba(255, 255, 255, 0.06);
  }

  .dsp-vibe-opt {
    padding: 5px 4px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.14s ease;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dsp-vibe-opt:hover {
    color: var(--text-primary);
  }

  .dsp-vibe-opt.active {
    background: var(--accent);
    color: #09090d;
  }

  .dsp-vibe-slider-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .dsp-vibe-slider-head b {
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
  }

  .dsp-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 7px;
  }

  .dsp-tile {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 9px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-secondary);
    text-align: left;
    cursor: pointer;
    min-width: 0;
    transition: background-color 0.14s ease, border-color 0.14s ease, transform 0.12s ease;
  }

  .dsp-tile:hover {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-primary);
  }

  .dsp-tile.on {
    border-color: color-mix(in srgb, var(--accent) 42%, transparent);
    background: color-mix(in srgb, var(--accent) 14%, rgba(255, 255, 255, 0.03));
    color: var(--text-primary);
  }

  .dsp-tile-ico {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.06);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .dsp-tile.on .dsp-tile-ico {
    background: var(--accent);
    color: var(--on-accent, #ffffff);
  }

  .dsp-tile-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .dsp-tile-name {
    font-size: 11px;
    font-weight: 700;
    line-height: 1.15;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dsp-tile-val {
    font-size: 10px;
    color: var(--text-muted);
    line-height: 1.15;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dsp-tile.on .dsp-tile-val {
    color: color-mix(in srgb, var(--accent) 75%, #fff);
  }

  .now-center {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    min-width: 0;
    min-height: 0;
  }

  .np-greeting {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border: none;
    background: transparent;
    font-size: clamp(14px, 1.1vw, 20px);
    font-weight: 500;
    color: var(--text-secondary);
    letter-spacing: -0.01em;
    margin-bottom: clamp(2px, 0.5vh, 6px);
    cursor: pointer;
    transition: opacity 0.15s ease;
  }

  .np-greeting:hover {
    opacity: 0.9;
  }

  .np-greeting-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: color-mix(in srgb, var(--accent) 82%, #ffffff);
    opacity: 0.85;
  }

  .np-greeting-ico.live {
    animation: greetPulse 2.4s ease-in-out infinite;
  }

  .np-greeting-name {
    color: color-mix(in srgb, var(--accent) 82%, #ffffff);
    font-weight: 700;
  }

  @keyframes greetIn {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  @keyframes greetPulse {
    0%, 100% {
      opacity: 0.72;
      transform: scale(1);
    }
    50% {
      opacity: 1;
      transform: scale(1.12);
    }
  }

  .np-caption {
    font-size: 10.5px;
    font-weight: 700;
    color: rgba(255, 255, 255, 0.82);
    text-transform: uppercase;
    letter-spacing: 0.14em;
    text-shadow: 0 2px 14px rgba(0, 0, 0, 0.88), 0 1px 3px rgba(0, 0, 0, 0.92);
  }

  .np-heading {
    font-family: var(--font-display, var(--ui-font));
    font-size: clamp(22px, 2.5vw, 42px);
    font-weight: 700;
    letter-spacing: -0.025em;
    text-align: center;
    max-width: min(640px, 100%);
    line-height: 1.14;
    margin-top: 0;
    margin-bottom: clamp(8px, 1.2vh, 14px);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    color: var(--text-primary);
    text-shadow: 0 2px 12px rgba(0, 0, 0, 0.3);
    animation: trackTextIn 220ms cubic-bezier(0.25, 1, 0.5, 1) both;
  }

  .np-version {
    font-size: clamp(12.5px, 1.05vw, 15px);
    font-weight: 500;
    color: var(--text-muted);
    text-align: center;
    letter-spacing: 0.01em;
    line-height: 1.15;
    margin-top: clamp(-10px, -0.9vh, -6px);
    margin-bottom: clamp(8px, 1vh, 12px);
    max-width: min(560px, 100%);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    animation: trackTextIn 220ms cubic-bezier(0.25, 1, 0.5, 1) both;
  }

  /* Плашка цензуры под названием на главной */
  .np-censor {
    display: flex;
    justify-content: center;
    margin-top: -2px;
    margin-bottom: 4px;
  }

  /* Смена трека: заголовок и артист мягко всплывают (элементы пересоздаются {#key track.id}) */
  @keyframes trackTextIn {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .np-heading {
      animation: none;
    }
  }

  .artwork-wrap {
    position: relative;
    width: clamp(232px, 35vh, 386px);
    height: clamp(232px, 35vh, 386px);
    display: grid;
    place-items: center;
    transition:
      width 0.46s cubic-bezier(0.22, 1, 0.36, 1),
      height 0.46s cubic-bezier(0.22, 1, 0.36, 1),
      opacity 0.32s ease,
      transform 0.42s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .artwork-wrap.lyrics-art {
    width: clamp(190px, 26vh, 250px);
    height: clamp(190px, 26vh, 250px);
  }

  .artwork-glow {
    position: absolute;
    inset: -10px;
    border-radius: 24px;
    background: radial-gradient(circle, color-mix(in srgb, var(--accent) 20%, transparent), transparent 72%);
    filter: blur(18px);
    opacity: 0.38;
    pointer-events: none;
    transition: opacity 0.4s ease, transform 0.4s ease;
  }

  .artwork-wrap.playing .artwork-glow {
    opacity: 0.52;
  }

  @keyframes art-glow-pulse {
    from {
      transform: scale(0.97);
      opacity: 0.78;
    }
    to {
      transform: scale(1.07);
      opacity: 1;
    }
  }

  .artwork-img {
    position: relative;
    z-index: 1;
    width: 100%;
    height: 100%;
    border-radius: 16px;
    object-fit: cover;
    border: 1px solid var(--border-strong);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.58);
    transform: scale(0.97);
    opacity: 0.92;
    transition: transform 0.32s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.24s ease, box-shadow 0.35s ease;
  }

  .artwork-img.no-enter {
    transition: box-shadow 0.35s ease;
  }

  .artwork-img.artwork-prev {
    z-index: 2;
    animation: cover-exit 0.32s cubic-bezier(0.16, 1, 0.3, 1) forwards;
    pointer-events: none;
  }

  .artwork-wrap.playing .artwork-img {
    transform: scale(1);
    opacity: 1;
    box-shadow:
      0 24px 54px rgba(0, 0, 0, 0.7),
      0 8px 28px color-mix(in srgb, var(--accent) 24%, transparent);
  }

  @keyframes cover-enter {
    from {
      opacity: 0;
      transform: scale(0.94);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  @keyframes cover-exit {
    from {
      opacity: 1;
      transform: scale(1);
    }
    to {
      opacity: 0;
      transform: scale(1.04);
    }
  }

  .artist-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
    animation: trackTextIn 220ms 40ms cubic-bezier(0.25, 1, 0.5, 1) both;
  }

  @media (prefers-reduced-motion: reduce) {
    .artist-row {
      animation: none;
    }
  }

  :global(.artist-link) {
    border: none;
    background: transparent;
    font-size: clamp(15px, 1.25vw, 23px);
    font-weight: 600;
    color: rgba(255, 250, 248, 0.94);
    text-shadow: 0 2px 14px rgba(0, 0, 0, 0.72);
    cursor: pointer;
    padding: 0;
    transition: color 0.14s ease;
  }

  :global(.artist-link:hover) {
    color: #ffffff;
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .like-btn.liked {
    color: #ff3b5c;
    border-color: rgba(255, 59, 92, 0.45);
    background: rgba(255, 59, 92, 0.12);
    animation: heart-pop 0.25s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .dislike-btn:hover {
    color: #fb7185;
    border-color: rgba(251, 113, 133, 0.45);
    background: rgba(251, 113, 133, 0.12);
  }

  @keyframes heart-pop {
    0% { transform: scale(1); }
    50% { transform: scale(1.22); }
    100% { transform: scale(1); }
  }

  .more-popover {
    position: absolute;
    bottom: 42px;
    right: 0;
    min-width: 196px;
    padding: 6px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.72);
    z-index: 35;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .more-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 2px;
  }

  .samples-popover {
    position: absolute;
    bottom: 38px;
    right: 0;
    width: 280px;
    padding: 10px;
    border-radius: 14px;
    background: var(--glass-bg-strong);
    border: 1px solid var(--glass-border);
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.65), var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur-heavy);
    backdrop-filter: var(--glass-blur-heavy);
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .censor-override-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
  }

  .censor-override-box input {
    width: 100%;
    padding: 7px 10px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: rgba(0, 0, 0, 0.3);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .censor-override-box input:focus {
    border-color: var(--accent);
  }

  .override-actions {
    display: flex;
    gap: 6px;
  }

  .override-actions button {
    flex: 1;
    padding: 6px 8px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .override-actions button:hover {
    background: var(--bg-hover, rgba(255, 255, 255, 0.09));
  }

  .override-hint {
    margin: 0;
    font-size: 10.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .samples-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 220px;
    overflow-y: auto;
  }

  .sample-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 8px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.04);
  }

  .sample-meta {
    flex: 1;
    min-width: 0;
  }

  .sample-rel {
    font-size: 9px;
    font-weight: 800;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--accent-text, var(--accent));
  }

  .sample-title {
    font-size: 12px;
    font-weight: 700;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sample-artist {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sample-play {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 9px;
    border-radius: 999px;
    border: none;
    background: var(--accent);
    color: #0b0b0e;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    flex-shrink: 0;
  }

  .samples-msg {
    font-size: 11.5px;
    color: var(--text-secondary);
    padding: 6px 4px;
  }

  .pl-pop-title {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    color: var(--text-muted);
    padding: 3px 8px;
  }

  .pl-pop-item {
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    padding: 7px 9px;
    border-radius: 8px;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pl-pop-item:hover {
    background: var(--bg-elevated);
  }

  .wave-head-acts {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .wave-gear {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: all 0.14s ease;
  }

  .wave-gear:hover,
  .wave-gear.on {
    color: var(--text-primary);
    border-color: color-mix(in srgb, var(--accent) 50%, transparent);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }

  .wave-stub {
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: 9px;
    padding: 14px 12px;
    border-radius: 14px;
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--glass-border);
    box-shadow: var(--glass-highlight);
  }

  .wave-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    margin-bottom: 2px;
  }

  .wave-live-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--accent) 32%, rgba(255, 255, 255, 0.1));
    background: color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.05));
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    font-size: 10.5px;
    font-weight: 700;
    color: var(--accent-text, var(--accent));
  }

  .wave-live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
  }

  .wave-stub-icon {
    width: 46px;
    height: 46px;
    border-radius: 14px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--accent-text, var(--accent));
    display: grid;
    place-items: center;
    animation: art-glow-pulse 2.6s ease-in-out infinite alternate;
  }

  .wave-stub-title {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .wave-stub-desc {
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-secondary);
    max-width: 200px;
  }

  /* Свёрнутый блок настроек волны («Настроить волну») */
  .wave-tune-toggle {
    margin-top: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .wave-tune-toggle:hover {
    color: var(--text-primary);
  }

  .wave-tune-toggle :global(svg) {
    transition: transform 0.16s ease;
  }

  .wave-tune-toggle :global(svg.open) {
    transform: rotate(180deg);
  }

  /* Группы настроек волны с сервера (Под занятие / По характеру / Под настроение / По языку) */
  .wave-set-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 12px;
    min-width: 0;
  }

  .wave-set-name {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
    margin-bottom: 2px;
  }

  .wave-set-row {
    display: flex;
    gap: 7px;
    flex-wrap: wrap;
    max-height: 96px;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .wave-set-row::-webkit-scrollbar {
    display: none;
  }

  .wave-set-pill {
    padding: 4px 9px;
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: var(--glass-pill-bg);
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .wave-set-pill:hover:not(.active) {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .wave-set-pill.active {
    background: color-mix(in srgb, var(--accent) 24%, rgba(255, 255, 255, 0.06));
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    color: #fff;
  }

  .wave-set-loading {
    margin-top: 6px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .wave-set-retry {
    background: none;
    border: none;
    padding: 2px 0;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .wave-set-retry:hover {
    color: var(--text-primary);
  }

  .wave-start-btn {
    margin-top: 4px;
    width: 100%;
    padding: 9px 12px;
    border-radius: 999px;
    border: none;
    background: linear-gradient(135deg, var(--accent), color-mix(in srgb, var(--accent) 70%, #7c3aed));
    color: #fff;
    font-size: 12px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    cursor: pointer;
    box-shadow: 0 8px 20px color-mix(in srgb, var(--accent) 30%, transparent);
    transition: transform 0.14s ease, filter 0.14s ease, box-shadow 0.14s ease;
  }

  .wave-start-btn:hover {
    transform: translateY(-1px);
    filter: brightness(1.08);
  }

  .wave-start-btn:disabled {
    opacity: 0.65;
    cursor: wait;
  }

  .meta-line {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
    color: rgba(255, 255, 255, 0.82);
    text-shadow: 0 2px 14px rgba(0, 0, 0, 0.88), 0 1px 3px rgba(0, 0, 0, 0.92);
    margin-top: -4px;
  }

  .rating {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--accent-text, var(--accent));
  }

  /* Pill Waveform */
  .wave-pill-row {
    display: grid;
    grid-template-columns: minmax(108px, 1fr) minmax(0, clamp(236px, 23vw, 390px)) minmax(108px, 1fr);
    align-items: center;
    gap: 10px;
    width: 100%;
    max-width: clamp(472px, 40vw, 680px);
  }

  .wave-side-left {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    min-width: 0;
  }

  .wave-side-right {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 6px;
    min-width: 0;
  }

  .wave-timecode {
    font-size: 12px;
    font-weight: 600;
    color: rgba(255, 246, 242, 0.74);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .circle-act {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
    transition: color 0.14s ease, background 0.14s ease, border-color 0.14s ease;
  }

  .circle-act:hover,
  .circle-act.on {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.09);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .vol-pop-wrap {
    position: relative;
  }

  .transport {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    gap: 12px;
  }

  .transport-core {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: clamp(14px, 1.4vw, 22px);
  }

  .transport-side {
    display: flex;
    align-items: center;
  }

  .transport-side.right {
    justify-content: flex-start;
  }

  .t-btn {
    width: 32px;
    height: 32px;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: color 0.14s ease, background-color 0.14s ease, transform 0.12s ease;
  }

  .t-btn:active,
  .circle-act:active,
  .t-play:active {
    transform: scale(0.92);
  }

  .t-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.08);
  }

  .t-btn.active {
    color: var(--accent-text, var(--accent));
    background: transparent;
  }

  .more-popover {
    animation: pop-in 0.16s cubic-bezier(0.22, 1, 0.36, 1);
    transform-origin: bottom right;
  }

  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.95);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .t-play {
    width: clamp(46px, 3.1vw, 58px);
    height: clamp(46px, 3.1vw, 58px);
    border-radius: 50%;
    border: none;
    background: #fff;
    color: #0e0f15;
    display: grid;
    place-items: center;
    cursor: pointer;
    box-shadow: 0 8px 24px rgba(255, 255, 255, 0.2);
    transition: transform 0.14s ease, background 0.14s ease, color 0.14s ease, box-shadow 0.14s ease;
  }

  .t-play:hover {
    transform: scale(1.06);
    background: var(--accent);
    color: var(--on-accent, #ffffff);
    box-shadow: 0 10px 28px color-mix(in srgb, var(--accent) 36%, transparent);
  }

  .stage-volume {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 176px;
    padding: 2px 0;
    background: transparent;
    border: none;
  }

  .vol-mute {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    padding: 2px;
    flex-shrink: 0;
  }

  .stage-volume input[type='range'] {
    flex: 1;
    min-width: 0;
    height: 4px;
    cursor: pointer;
  }

  .vol-pct {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    min-width: 34px;
    flex-shrink: 0;
    text-align: right;
  }

  .connect-hint {
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent-text, var(--accent));
    font-size: 11px;
    padding: 4px 12px;
    border-radius: 999px;
    cursor: pointer;
  }

  .empty-stage {
    text-align: center;
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  @media (prefers-reduced-motion: reduce) {
    .artwork-img,
    .t-play {
      animation: none;
      transition: none;
    }
  }

  @media (max-height: 780px) {
    .artwork-wrap.lyrics-art {
      width: 152px;
      height: 152px;
    }
    .inline-lyrics-slot {
      height: 152px;
    }
  }

  @media (max-width: 980px) {
    .sc-stage,
    .sc-stage.jam-stage {
      grid-template-columns: 1fr;
    }
    .sc-stage.jam-stage .now-center {
      grid-column: auto;
    }
    .side-panel {
      display: none;
    }
  }

  /* ── TV Mode ────────────────────────────────────────────── */
  .tv-stage {
    position: relative;
    height: 100%;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(340px, 1.05fr) minmax(320px, 0.95fr);
    align-items: center;
    gap: clamp(28px, 4vw, 64px);
    padding: clamp(24px, 4vh, 48px) clamp(28px, 5vw, 72px);
    overflow: hidden;
  }

  .tv-bg-art {
    position: absolute;
    inset: -6%;
    background-size: cover;
    background-position: center;
    filter: blur(88px) saturate(1.55);
    opacity: 0.42;
    transform: scale(1.12);
    pointer-events: none;
    transition: opacity 0.6s ease, background-image 0.6s ease;
    z-index: 0;
  }

  .tv-stage.tv-idle .tv-bg-art {
    opacity: 0.18;
  }

  .tv-top-actions {
    position: absolute;
    top: 18px;
    right: 22px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .tv-mode-pill {
    height: 38px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg);
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition: opacity 0.35s ease, background 0.2s ease, border-color 0.2s ease;
  }

  .tv-mode-pill:hover,
  .tv-mode-pill.on {
    background: color-mix(in srgb, var(--accent) 26%, rgba(15, 20, 32, 0.72));
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }

  .tv-fs-btn {
    width: 38px;
    height: 38px;
    border-radius: 50%;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg);
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    color: var(--text-primary);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: opacity 0.35s ease, transform 0.2s ease, background 0.2s ease;
  }

  .tv-fs-btn:hover {
    background: rgba(255, 255, 255, 0.16);
    transform: scale(1.06);
  }

  .tv-left {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 18px;
    min-width: 0;
    transition: opacity 0.5s ease;
  }

  .tv-cover-wrap {
    position: relative;
    width: clamp(240px, 35vh, 385px);
    height: clamp(240px, 35vh, 385px);
    border-radius: 26px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    box-shadow:
      0 28px 70px rgba(0, 0, 0, 0.58),
      0 0 90px color-mix(in srgb, var(--accent, #6366f1) 36%, transparent);
    overflow: hidden;
    transform: scale(0.95);
    transition: transform 0.45s cubic-bezier(0.22, 1, 0.36, 1), box-shadow 0.45s ease;
  }

  .tv-cover-wrap.playing {
    transform: scale(1);
  }

  .tv-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tv-meta {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    max-width: 100%;
  }

  .tv-title {
    margin: 0;
    font-size: clamp(22px, 2.8vw, 34px);
    font-weight: 800;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    line-height: 1.15;
    max-width: 560px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tv-artist-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 16px;
  }

  .tv-sub {
    font-size: 13px;
    color: var(--text-secondary);
    opacity: 0.85;
  }

  .tv-controls {
    width: min(460px, 100%);
    display: flex;
    flex-direction: column;
    gap: 12px;
    transition: opacity 0.45s ease;
  }

  /* Громкость в ТВ-режиме — та же капсула, что на обычной сцене */
  .tv-volume {
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(460px, 100%);
    margin: 2px auto 0;
    padding: 6px 14px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
  }

  .tv-vol-btn {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    padding: 2px;
    flex-shrink: 0;
  }

  .tv-volume input[type='range'] {
    flex: 1;
    min-width: 0;
    height: 4px;
    cursor: pointer;
  }

  .tv-vol-pct {
    font-size: 11px;
    color: var(--text-secondary);
    min-width: 34px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .tv-transport {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 14px;
  }

  /* ── Затухание в idle ─────────────────────────────────────
     Фон сильно темнеет, обложка с текстом и часы/«далее» держатся
     ярче кнопок. Гаснет всё медленно (~9с), просыпается быстро. */
  .tv-dim {
    position: absolute;
    inset: 0;
    background: #000;
    opacity: 0.35;
    pointer-events: none;
    transition: opacity 0.45s ease;
  }

  .tv-cover-wrap,
  .tv-meta,
  .tv-lounge {
    transition: opacity 0.45s ease;
  }

  .tv-stage.tv-idle .tv-dim {
    opacity: 0.78;
    transition: opacity 9s ease;
  }

  .tv-stage.tv-idle .tv-cover-wrap,
  .tv-stage.tv-idle .tv-meta,
  .tv-stage.tv-idle .tv-lounge {
    opacity: 0.55;
    transition: opacity 9s ease;
  }

  .tv-stage.tv-idle .tv-controls,
  .tv-stage.tv-idle .tv-fs-btn {
    opacity: 0.22;
    transition: opacity 9s ease;
  }

  .tv-stage.tv-idle .tv-controls:hover,
  .tv-stage.tv-idle .tv-fs-btn:hover {
    opacity: 1;
    transition: opacity 0.45s ease;
  }

  .tv-right {
    height: 100%;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .tv-lyrics-wrap {
    width: 100%;
    height: min(520px, 72vh);
    min-height: 0;
  }

  .tv-lounge {
    width: 100%;
    max-width: 460px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 12px;
  }

  .tv-clock {
    font-size: clamp(60px, 8.5vw, 102px);
    font-weight: 300;
    line-height: 0.95;
    letter-spacing: -0.05em;
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    text-shadow: 0 8px 32px rgba(0, 0, 0, 0.45);
  }

  .tv-date {
    font-size: clamp(16px, 1.8vw, 22px);
    font-weight: 500;
    color: var(--text-secondary);
    text-transform: capitalize;
  }

  .tv-upnext-list {
    margin-top: 14px;
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-align: left;
  }

  .tv-upnext {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 16px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.055);
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
    text-align: left;
    cursor: pointer;
    transition: transform 0.18s ease, background 0.18s ease, border-color 0.18s ease;
  }

  .tv-upnext:hover {
    transform: translateY(-2px);
    background: rgba(255, 255, 255, 0.11);
    border-color: rgba(255, 255, 255, 0.2);
  }

  .tv-upnext img {
    width: 44px;
    height: 44px;
    border-radius: 10px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .tv-un-meta {
    min-width: 0;
    flex: 1;
  }

  .tv-un-lbl {
    display: block;
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--accent-text, var(--accent));
    margin-bottom: 2px;
  }

  .tv-un-title {
    font-size: 15px;
    font-weight: 700;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 320px;
  }

  .tv-un-art {
    font-size: 13px;
    color: var(--text-secondary);
  }

  @media (max-width: 860px) {
    .tv-stage {
      grid-template-columns: 1fr;
      overflow-y: auto;
    }
  }

  .lib-quick-card {
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 14px;
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--glass-border);
    box-shadow: var(--glass-highlight);
  }

  .quick-vibe-row {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }

  .qv-pill {
    padding: 6px 8px;
    border-radius: 9px;
    border: 1px solid rgba(255, 255, 255, 0.07);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .qv-pill:hover {
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.06));
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--text-primary);
  }

  .lib-quick-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .lib-quick-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .lib-quick-count {
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 700;
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .lib-quick-sub {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .lib-rand-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    width: 100%;
    padding: 8px 12px;
    border-radius: 10px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s ease, transform 0.1s ease;
  }

  .lib-rand-btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 26%, transparent);
  }

  .lib-rand-btn:active:not(:disabled) {
    transform: scale(0.98);
  }

  .lib-rand-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .inline-meta-link {
    border: none;
    background: transparent;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    transition: color 0.14s;
  }

  .inline-meta-link:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
  }

  /* ── Клипы YouTube: постер 16:9 и режим «Кинотеатр» ─────────────────────── */
  .artwork-media-box {
    position: relative;
    z-index: 1;
    width: 100%;
    height: 100%;
    border-radius: 18px;
    overflow: hidden;
    background: var(--bg-surface, #151214);
    border: 1px solid var(--border-strong);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.58);
    transition: box-shadow 0.42s ease;
  }

  .artwork-wrap.playing .artwork-media-box {
    box-shadow:
      0 24px 54px rgba(0, 0, 0, 0.72),
      0 8px 28px color-mix(in srgb, var(--accent) 24%, transparent);
  }

  .silk-automix-weave {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    z-index: 2;
    pointer-events: none;
    mix-blend-mode: screen;
  }

  .artwork-media-box .artwork-img {
    position: absolute;
    inset: 0;
    border: none;
    box-shadow: none;
    border-radius: 18px;
    transform: scale(1);
    opacity: 1;
    transition: box-shadow 0.35s ease;
  }

  .artwork-wrap.playing .artwork-media-box .artwork-img {
    transform: scale(1);
    border-radius: 18px;
    box-shadow: none;
  }

  .artwork-media-box .artwork-img.no-enter {
    transition: none;
  }

  .artwork-media-box .artwork-img.media-out {
    opacity: 0;
    transform: scale(1.06);
    pointer-events: none;
  }

  .artwork-wrap.clip-art {
    width: min(420px, 88vw);
    height: min(236px, 49.5vw);
  }

  .artwork-wrap.cinema-hidden {
    height: 0;
    margin: 0;
    opacity: 0;
    transform: scale(0.9);
    overflow: hidden;
    pointer-events: none;
  }

  .artwork-video {
    position: absolute;
    inset: 0;
    z-index: 2;
    width: 100%;
    height: 100%;
    object-fit: cover;
    background: #000;
    opacity: 0;
    transform: scale(0.96);
    pointer-events: none;
    transition:
      opacity 0.38s cubic-bezier(0.22, 1, 0.36, 1),
      transform 0.44s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .artwork-video.media-in {
    opacity: 1;
    transform: scale(1);
    pointer-events: auto;
  }

  .clip-switch-bar {
    position: absolute;
    right: 10px;
    bottom: 10px;
    z-index: 4;
    display: flex;
    align-items: center;
    gap: 6px;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity 0.18s ease, transform 0.18s ease;
  }

  .artwork-wrap:hover .clip-switch-bar,
  .clip-switch-bar.visible {
    opacity: 1;
    transform: translateY(0);
  }

  .clip-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.18);
    background: rgba(12, 12, 18, 0.72);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    color: #f4f4f7;
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s ease, border-color 0.15s ease, transform 0.12s ease;
  }

  .clip-pill-btn:hover:not(:disabled) {
    background: rgba(24, 24, 34, 0.88);
    border-color: color-mix(in srgb, var(--accent) 60%, rgba(255, 255, 255, 0.3));
  }

  .clip-pill-btn:active:not(:disabled) {
    transform: scale(0.96);
  }

  .clip-pill-btn:disabled {
    opacity: 0.8;
    cursor: wait;
  }

  .sc-stage.cinema-stage {
    position: relative;
    padding: 0;
  }

  .sc-stage.cinema-stage.cinema-idle {
    cursor: none;
  }

  .sc-stage.cinema-stage .np-greeting {
    display: none;
  }

  .sc-stage.cinema-stage .now-center {
    position: relative;
    z-index: 2;
    justify-content: flex-end;
    padding: 0 20px 18px;
    transform: none;
    text-shadow: 0 2px 14px rgba(0, 0, 0, 0.85);
    transition: opacity 0.4s ease, transform 0.4s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .sc-stage.cinema-stage.cinema-idle .now-center {
    opacity: 0;
    pointer-events: none;
    transform: translateY(16px);
  }

  .cinema-bg {
    position: absolute;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    border-radius: inherit;
    pointer-events: none;
    background: #07070b;
  }

  .cinema-ambient {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(56px) saturate(1.55) brightness(0.68);
    transform: scale(1.18);
    opacity: 0.92;
  }

  .cinema-video {
    position: relative;
    z-index: 1;
    width: 100%;
    height: 100%;
    object-fit: contain;
    filter: brightness(0.92) saturate(1.04);
    transition: mask-image 0.35s ease;
  }

  .cinema-video.pillarbox {
    mask-image: linear-gradient(
      to right,
      transparent 0%,
      transparent 14%,
      black 23%,
      black 77%,
      transparent 86%,
      transparent 100%
    );
    -webkit-mask-image: linear-gradient(
      to right,
      transparent 0%,
      transparent 14%,
      black 23%,
      black 77%,
      transparent 86%,
      transparent 100%
    );
  }

  .cinema-vignette {
    position: absolute;
    inset: 0;
    z-index: 2;
    transition: opacity 0.45s ease;
    background:
      linear-gradient(to bottom, rgba(7, 7, 11, 0.38) 0%, transparent 22%, rgba(7, 7, 11, 0.42) 66%, rgba(7, 7, 11, 0.92) 100%);
  }

  .sc-stage.cinema-stage.cinema-idle .cinema-vignette {
    opacity: 0.25;
  }

  .cinema-hud {
    position: absolute;
    top: 14px;
    right: 16px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: min(560px, 85vw);
    transition: opacity 0.35s ease, transform 0.35s cubic-bezier(0.22, 1, 0.36, 1);
  }

  .sc-stage.cinema-stage.cinema-idle .cinema-hud {
    opacity: 0;
    pointer-events: none;
    transform: translateY(-8px);
  }

  .cinema-title {
    font-size: 11px;
    font-weight: 500;
    color: rgba(244, 244, 247, 0.78);
    background: rgba(12, 12, 18, 0.56);
    backdrop-filter: blur(10px);
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* ── Silk Redesign Additions ─────────────────────────────── */
  .silk-left {
    background: transparent;
    border: none;
    box-shadow: none;
    gap: 10px;
    justify-content: flex-start;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .silk-left::-webkit-scrollbar {
    display: none;
  }

  .silk-wave-header {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 28px;
    padding: 2px 54px 0;
    flex-shrink: 0;
  }

  .silk-wave-title-wrap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-width: 0;
  }

  .silk-wave-header .wave-head-acts {
    position: absolute;
    right: 0;
    top: 50%;
    transform: translateY(-50%);
  }

  .silk-wave-title {
    font-family: var(--font-display, var(--ui-font));
    font-size: clamp(15px, 1.2vw, 22px);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .silk-wave-settings-panel {
    display: flex;
    flex-direction: column;
    gap: 16px;
    flex: 0 1 auto;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    padding: 4px 0 0;
    background: transparent;
    border: none;
    animation: silkWavePanelIn var(--dur-silk-base, 220ms) var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) both;
  }

  @keyframes silkWavePanelIn {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .silk-wave-settings-scroll {
    flex: 0 1 auto;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-right: 2px;
  }

  .silk-wave-settings-scroll::-webkit-scrollbar {
    display: none;
  }

  .silk-source-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .silk-src-pill,
  .silk-source-single {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 3px 8px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
  }

  .silk-src-pill {
    cursor: pointer;
  }

  .silk-src-pill.active {
    color: var(--text-primary);
    background: rgba(255, 245, 242, 0.06);
  }

  .silk-src-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #f5c542;
    flex-shrink: 0;
  }

  .silk-src-dot.sc {
    background: #ff7733;
  }

  .silk-wave-cta {
    width: 100%;
    height: 38px;
    border-radius: 999px;
    border: none;
    background: var(--accent, #ffb1a3);
    color: #161112;
    font-size: 13px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    cursor: pointer;
    flex-shrink: 0;
    box-shadow: none;
    transition: transform 0.14s ease, filter 0.14s ease;
  }

  .silk-wave-cta:hover:not(:disabled) {
    filter: brightness(1.06);
    transform: translateY(-1px);
  }

  .silk-wave-cta:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .silk-left-subhead {
    text-align: center;
    font-family: var(--font-display, var(--ui-font));
    font-size: clamp(13px, 0.98vw, 16px);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .silk-continue-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 14px;
    padding-top: 15px;
    padding-bottom: 14px;
    border-top: 1px solid rgba(255, 240, 236, 0.08);
    flex-shrink: 0;
  }

  .silk-continue-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .silk-continue-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: none;
    background: transparent;
    text-align: center;
    cursor: pointer;
    min-width: 0;
  }

  .silk-continue-art {
    width: 100%;
    aspect-ratio: 1 / 1;
    border-radius: 11px;
    overflow: hidden;
    background: rgba(255, 240, 236, 0.05);
    border: 1px solid rgba(255, 240, 236, 0.07);
  }

  .silk-continue-art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 220ms var(--silk-ease, ease);
  }

  .silk-continue-card:hover .silk-continue-art img {
    transform: scale(1.05);
  }

  .silk-continue-title {
    width: 100%;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .silk-continue-sub {
    width: 100%;
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .silk-lib-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 2px;
    padding-top: 14px;
    border-top: 1px solid rgba(255, 240, 236, 0.08);
    flex-shrink: 0;
  }

  .silk-lib-shortcuts {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }

  .silk-lib-tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    gap: 4px;
    padding: 8px 4px;
    border: none;
    border-radius: 10px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    min-width: 0;
    transition: color 140ms ease, transform 140ms ease;
  }

  .silk-lib-tile:hover:not(:disabled) {
    color: var(--text-primary);
    transform: translateY(-1px);
  }

  .silk-lib-tile:hover:not(:disabled) .silk-lib-ico {
    color: var(--accent-text, var(--accent));
  }

  .silk-lib-tile:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .silk-lib-ico {
    display: grid;
    place-items: center;
    color: var(--text-secondary);
    transition: color 140ms ease;
  }

  .silk-lib-lbl {
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }

  .silk-friends-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 2px;
    padding-top: 14px;
    border-top: 1px solid rgba(255, 240, 236, 0.08);
    flex-shrink: 0;
  }

  .silk-friends-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .silk-friend-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 10px;
    transition: background-color 140ms ease;
  }

  .silk-friend-row:hover {
    background: rgba(255, 245, 242, 0.045);
  }

  .silk-friend-ava {
    position: relative;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: 1px solid rgba(255, 240, 236, 0.16);
    background: rgba(255, 245, 242, 0.08);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 700;
    display: grid;
    place-items: center;
    padding: 0;
    flex-shrink: 0;
    cursor: pointer;
    overflow: visible;
  }

  .silk-friend-ava.live {
    border-color: color-mix(in srgb, var(--accent) 65%, transparent);
  }

  .silk-friend-ava img {
    width: 100%;
    height: 100%;
    border-radius: 50%;
    object-fit: cover;
  }

  .silk-friend-dot {
    position: absolute;
    right: -1px;
    bottom: -1px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
    border: 1.5px solid #131014;
  }

  .silk-friend-track-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .silk-friend-track-btn:disabled {
    cursor: default;
  }

  .silk-friend-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .silk-friend-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .silk-friend-name {
    font-size: 12.5px;
    font-weight: 600;
    color: rgba(255, 250, 248, 0.94);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .silk-friend-time {
    font-size: 10px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .silk-friend-live-eq {
    display: inline-flex;
    align-items: flex-end;
    gap: 1.5px;
    height: 9px;
    flex-shrink: 0;
  }

  .silk-friend-live-eq i {
    width: 2px;
    height: 100%;
    border-radius: 1px;
    background: var(--accent);
    transform-origin: bottom;
    animation: eqPulse 0.9s ease-in-out infinite alternate;
  }

  .silk-friend-live-eq i:nth-child(2) {
    animation-delay: 0.2s;
  }

  .silk-friend-live-eq i:nth-child(3) {
    animation-delay: 0.4s;
  }

  @keyframes eqPulse {
    0% {
      transform: scaleY(0.32);
    }
    100% {
      transform: scaleY(1);
    }
  }

  .silk-friend-song {
    font-size: 11.5px;
    color: rgba(255, 242, 238, 0.72);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .silk-friend-song.muted {
    color: var(--text-muted);
  }

  .silk-friend-art {
    width: 32px;
    height: 32px;
    border-radius: 7px;
    object-fit: cover;
    flex-shrink: 0;
    background: rgba(255, 245, 242, 0.06);
  }

  .silk-friends-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    text-align: center;
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--text-muted);
  }

  .silk-friends-all-btn {
    align-self: center;
    padding: 2px 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: color 140ms ease;
  }

  .silk-friends-all-btn:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .silk-lib-cnt {
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .silk-lib-count {
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .explicit-badge {
    display: inline-grid;
    place-items: center;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    background: rgba(255, 240, 236, 0.14);
    border: 1px solid rgba(255, 240, 236, 0.22);
    color: var(--text-primary);
    font-size: 9.5px;
    font-weight: 700;
    line-height: 1;
    flex-shrink: 0;
  }

  .artwork-placeholder {
    display: grid;
    place-items: center;
    background: radial-gradient(circle at 35% 30%, color-mix(in srgb, var(--accent) 18%, var(--bg-elevated)), var(--bg-surface));
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
  }

  .panel-head-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .silk-queue-link {
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 6px;
  }

  .silk-queue-link:hover,
  .silk-queue-link.active {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .wave-pill-row .circle-act {
    background: transparent;
    border: none;
    box-shadow: none;
    width: 32px;
    height: 32px;
    color: rgba(255, 246, 242, 0.78);
  }

  .wave-pill-row .circle-act:hover {
    background: rgba(255, 245, 242, 0.08);
    color: var(--text-primary);
  }

  .wave-pill-row .circle-act.liked,
  .wave-pill-row .circle-act.on {
    color: var(--accent-text, var(--accent));
  }

  .silk-next-hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 4px 0 6px;
  }

  .silk-cover-stack {
    position: relative;
    width: clamp(190px, 16vw, 290px);
    height: clamp(114px, 10vw, 182px);
    flex-shrink: 0;
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
  }

  .silk-stack-img {
    position: absolute;
    top: 4px;
    left: 50%;
    width: clamp(106px, 9.2vw, 172px);
    height: clamp(106px, 9.2vw, 172px);
    border-radius: 16px;
    object-fit: cover;
    background: var(--bg-surface, #151214);
    border: 1px solid rgba(255, 240, 236, 0.16);
    box-shadow: 0 14px 32px rgba(0, 0, 0, 0.55);
    will-change: transform, opacity;
    transition:
      transform 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)),
      opacity 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1));
  }

  .silk-stack-img.pos-0 {
    z-index: 3;
    transform: translateX(-50%) scale(1) rotate(0deg);
    opacity: 1;
  }

  .silk-stack-img.pos-1 {
    z-index: 2;
    transform: translateX(calc(-50% - clamp(34px, 3vw, 56px))) translateY(6px) scale(0.84) rotate(-8deg);
    opacity: 0.78;
  }

  .silk-stack-img.pos-2 {
    z-index: 1;
    transform: translateX(calc(-50% + clamp(34px, 3vw, 56px))) translateY(6px) scale(0.84) rotate(8deg);
    opacity: 0.78;
  }

  .silk-stack-img.exit-fwd {
    z-index: 4;
    pointer-events: none;
    animation: silkCardExitFwd 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) forwards;
  }

  .silk-stack-img.exit-rev {
    z-index: 0;
    pointer-events: none;
    animation: silkCardExitRev 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) forwards;
  }

  .silk-stack-img.entering-back {
    animation: silkCardEnterBack 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) both;
  }

  .silk-stack-img.entering-front {
    animation: silkCardEnterFront 420ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) both;
  }

  @keyframes silkCardExitFwd {
    from {
      opacity: 1;
      transform: translateX(-50%) scale(1) rotate(0deg);
    }
    to {
      opacity: 0;
      transform: translateX(calc(-50% - clamp(64px, 5vw, 96px))) scale(0.82) rotate(-11deg);
    }
  }

  @keyframes silkCardExitRev {
    from {
      opacity: 0.78;
      transform: translateX(calc(-50% + clamp(34px, 3vw, 56px))) translateY(6px) scale(0.84) rotate(8deg);
    }
    to {
      opacity: 0;
      transform: translateX(calc(-50% + clamp(58px, 4.5vw, 86px))) translateY(10px) scale(0.76) rotate(12deg);
    }
  }

  @keyframes silkCardEnterBack {
    from {
      opacity: 0;
      transform: translateX(calc(-50% + clamp(52px, 4vw, 76px))) translateY(10px) scale(0.76) rotate(11deg);
    }
    to {
      opacity: 0.78;
      transform: translateX(calc(-50% + clamp(34px, 3vw, 56px))) translateY(6px) scale(0.84) rotate(8deg);
    }
  }

  @keyframes silkCardEnterFront {
    from {
      opacity: 0;
      transform: translateX(calc(-50% - clamp(52px, 4vw, 76px))) scale(0.86) rotate(-9deg);
    }
    to {
      opacity: 1;
      transform: translateX(-50%) scale(1) rotate(0deg);
    }
  }

  .silk-cover-stack:hover .silk-stack-img.pos-0 {
    transform: translateX(-50%) translateY(-2px) scale(1) rotate(0deg);
  }

  .silk-stack-empty {
    display: grid;
    place-items: center;
    background: var(--bg-elevated);
    color: var(--text-muted);
  }

  .silk-next-meta {
    min-width: 0;
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 2px;
    animation: silkMetaSlideFwd 400ms var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)) both;
  }

  .silk-next-meta.dir-rev {
    animation-name: silkMetaSlideRev;
  }

  @keyframes silkMetaSlideFwd {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  @keyframes silkMetaSlideRev {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .silk-stack-img,
    .silk-next-meta {
      animation: none !important;
      transition: none !important;
    }
  }

  .silk-next-meta .s-title-btn {
    text-align: center;
    font-size: clamp(14.5px, 1.05vw, 19px);
    font-weight: 700;
  }

  .meta-line :global(.micro-badge),
  .meta-line :global(.src-badge),
  .meta-line :global(.source-badge) {
    background: transparent !important;
    border: none !important;
    padding: 0 !important;
    box-shadow: none !important;
    color: var(--text-secondary) !important;
    font-size: inherit !important;
    font-weight: 500 !important;
  }

  .silk-next-empty {
    padding: 12px;
    border-radius: 14px;
    background: rgba(255, 245, 242, 0.03);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .silk-quick-actions {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 2px;
    padding: 4px;
    border-radius: 16px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 245, 242, 0.045);
  }

  .silk-qa-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    padding: 8px 4px;
    border-radius: 12px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.15s ease, color 0.15s ease;
  }

  .silk-qa-btn:hover:not(:disabled) {
    background: rgba(255, 245, 242, 0.07);
    color: var(--text-primary);
  }

  .silk-qa-btn.active {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .silk-qa-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .silk-right-drawer {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .silk-lyrics-drawer {
    padding: 4px 0;
    border-radius: 0;
    background: transparent;
    border: none;
  }

  .silk-timer-box {
    flex: 0 0 auto;
    padding: 12px 14px;
    border-radius: 16px;
    background: var(--glass-bg);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--border-subtle);
    gap: 10px;
  }

  .silk-timer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .silk-timer-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .silk-timer-head-r {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .silk-timer-close {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .silk-timer-close:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .silk-timer-rem {
    font-size: 11px;
    font-weight: 700;
    color: var(--accent-text, var(--accent));
    font-variant-numeric: tabular-nums;
  }

  .silk-timer-pills {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .silk-timer-pills .seg-btn {
    padding: 7px 6px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 245, 242, 0.05);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .silk-timer-pills .seg-btn.active {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    border-color: color-mix(in srgb, var(--accent) 52%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .silk-timer-end-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 245, 242, 0.03);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .silk-timer-end-row.active {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    border-color: color-mix(in srgb, var(--accent) 48%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .silk-history-head {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    margin-top: 6px;
  }

  .silk-overview-editorial {
    display: flex;
    flex-direction: column;
    gap: 16px;
    margin-top: 6px;
  }

  .silk-dna-editorial {
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    padding: 10px 4px;
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
  }

  .dna-col {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    min-width: 0;
    padding: 0 6px;
  }

  .dna-val {
    font-family: var(--font-display, var(--ui-font));
    font-size: clamp(14px, 1.05vw, 18px);
    font-weight: 600;
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }

  .dna-key {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-muted);
  }

  .dna-sep {
    width: 1px;
    background: var(--border-subtle);
    flex-shrink: 0;
  }

  .silk-automix-editorial {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 2px 4px;
  }

  .am-ed-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 10.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--text-muted);
  }

  .am-ed-mode {
    color: var(--accent-text, var(--accent));
  }

  .am-ed-body {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }

  .am-ed-effect {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .am-ed-dur {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }
</style>
