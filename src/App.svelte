<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { LogicalSize } from '@tauri-apps/api/dpi';
  import { listen } from '@tauri-apps/api/event';
  import ChangelogContent from './lib/components/ChangelogContent.svelte';
  import {
    detectDefaultUiLang,
    parseChangelogForLang,
    type ChangelogLang,
  } from './lib/changelogParser';
  import { extractCoverAccent } from './lib/shareCard';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import VibeBackground from './lib/components/VibeBackground.svelte';
  import {
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Shuffle,
    Repeat,
    Repeat1,
    Volume2,
    VolumeX,
    Sliders,
    ListMusic,
    Minus,
    Square,
    X,
    Disc3,
    Library,
    Search,
    Settings,
    Palette,
    LayoutGrid,
    CircuitBoard,
    BarChart3,
    Flame,
    Zap,
    Radio,
    User,
    Heart,
    Info,
    ExternalLink,
    Shield,
    Download,
    RefreshCw,
    Sparkles,
    PanelLeftClose,
    PanelLeftOpen,
    PictureInPicture2,
    Maximize2,
    Moon,
    SlidersHorizontal,
    Eye,
    Image,
  } from 'lucide-svelte';

  import DetailsView from './lib/components/DetailsView.svelte';
  import SilkFloatingDock, { type DockTab } from './lib/components/SilkFloatingDock.svelte';
  import {
    FriendsActivityManager,
    type FriendActivityItem,
    type FriendsPrivacySettings,
  } from './lib/friendsActivity';
  import LibraryView from './lib/components/LibraryView.svelte';
  import SearchView from './lib/components/SearchView.svelte';
  import PlaylistsView from './lib/components/PlaylistsView.svelte';
  import SourceBadge from './lib/components/SourceBadge.svelte';
  import AiBadge from './lib/components/AiBadge.svelte';
  import MicroBadge from './lib/components/MicroBadge.svelte';
  import FlowlyLogo from './lib/components/FlowlyLogo.svelte';
  import ArtistView from './lib/components/ArtistView.svelte';
  import AccountModal from './lib/components/AccountModal.svelte';
  import ReactiveBackground from './lib/components/ReactiveBackground.svelte';
  import RadixSlider from './lib/components/ui/RadixSlider.svelte';
  import RadixDialog from './lib/components/ui/RadixDialog.svelte';
  import './lib/styles/radix-ui.css';
  import * as sb from './lib/supabase';
  import type { FlowlyProfile, SupabaseSession } from './lib/supabase';
  import { createJamStore } from './lib/jamStore.svelte';
  import { audioEngine } from './lib/audioEngine';
  import { getAudioEngineBackend, setAudioEngineBackendState } from './lib/audioBackend.svelte';
  import { getTrackAudioFeatures, getHarmonicCrossfadeSec, camelotCompatibility, LiveAudioAnalyzer } from './lib/camelot';
  import { behavior } from './lib/behavior.svelte';
  import { ensureCensorList, censorUrl, isCensored, prefersOriginal, censorVersion } from './lib/censor.svelte';
  import { overrideUrl } from './lib/censorOverrides';
  import { ensureAiTracks, isAiTrack } from './lib/aiTag.svelte';
  import { extractCoverPalette, lerpCoverPalette, normalizeAccentHex, getOnAccentColor, getAccentTextColor, type CoverPalette } from './lib/colorExtract';
  import { getActiveAutoEq, refreshActiveAutoEqForDevice } from './lib/autoeq';
  import { planAutoTransition } from './lib/transitionPlanner';
  import {
    cancelPendingTransition,
    computeAudioClockDelaySec,
    computeTimingErrorMs,
    consumeExecutingTransition,
    createInitialHybridPlanSlotState,
    isMusicalHybridStrategy,
    lockExecutingTransition,
    mapHybridPlanToExecution,
    resolveSafeHybridStartSec,
    setPendingHybridPlan,
    shouldAcceptNativeClockSample,
    shouldSkipHybridReplan,
  } from './lib/hybridTransitionAdapter';
  import { withFxPlanTiming } from './lib/transitionFxPlan';
  import { formatTrackTitle } from './lib/trackTitle';
  import { decidePrevAction } from './lib/prevDecision';
  import { ListeningTracker } from './lib/listeningTracker';
  import {
    CloudStatsSync,
    getOrCreateDeviceId,
    type CloudListeningStats,
    type CloudSyncStatus,
  } from './lib/cloudStatsSync';
  import { computeCollectionStats } from './lib/badges';
  import type {
    AudioEngineBackend,
    AutoMixHybridDiagnostics,
    AutoMixPlannerMode,
    HybridTransitionPlan,
    TransitionFxPlan,
  } from './lib/types';
  import { analyzeTrackAudio, injectV2AnalysisSnapshot } from './lib/trackAnalyzer';
  import * as api from './lib/api';
  import type {
    AudioEffectsConfig,
    BackgroundMode,
    CustomBgConfig,
    LayoutStyle,
    MixConfig,
    CrossfadeCurve,
    MixPreset,
    VibePreset,
    PlayerState,
    Playlist,
    SourceStatus,
    Track,
    WaveConfig,
    ActivityCategory,
    ActivityConfig,
  } from './lib/types';

  type TabId = 'details' | 'trends' | 'snippets' | 'library' | 'search' | 'playlists' | 'recap' | 'room' | 'equalizer' | 'profile' | 'settings';

  const ALL_SOURCES: import('./lib/types').SourceKind[] = ['yandex'];

  let enabledSources = $state<import('./lib/types').SourceKind[]>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_enabled_sources') : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed) && parsed.length > 0) return parsed;
        }
      } catch {
        // ignore
      }
      return [...ALL_SOURCES];
    })()
  );

  function updateEnabledSources(next: import('./lib/types').SourceKind[]) {
    const safe = next.length > 0 ? next : [...ALL_SOURCES];
    enabledSources = safe;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_enabled_sources', JSON.stringify(safe));
    }
    if (safe.length === 1) {
      updateWaveConfig({ ...waveConfig, sourceFilter: safe[0] });
    } else if (waveConfig.sourceFilter && !safe.includes(waveConfig.sourceFilter)) {
      updateWaveConfig({ ...waveConfig, sourceFilter: null });
    }
  }

  let activeTab = $state<TabId>('details');
  let collectionAmbient = $state<string | null>(null);
  let collectionAmbient2 = $state<string | null>(null);
  let collectionAmbient3 = $state<string | null>(null);
  let collectionAmbientSource: string | null = null;
  let quickSearch = $state('');
  let searchTypeFilter = $state<'all' | 'tracks' | 'albums' | 'artists' | 'playlists'>('all');
  let searchSourceFilter = $state<import('./lib/types').SourceKind | null>(null);
  let activePlaylistId = $state<string | null>(null);
  interface NavEntry {
    activeTab: TabId;
    activeArtist: string | null;
    activeAlbumTarget: { artist: string; albumTitle: string } | null;
    activePlaylistId: string | null;
    scrollTop: number;
  }
  let navBackStack: NavEntry[] = [];
  let sources = $state<SourceStatus[]>([]);
  let playlists = $state<Playlist[]>([]);
  let effects = $state<AudioEffectsConfig>(
    (() => {
      const defaults: AudioEffectsConfig = {
        eq_enabled: true,
        preset: 'Flat',
        bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        crossfade_sec: 4,
        normalize_volume: true,
        loudness_target_lufs: -14,
        bass_boost: 0,
        spatial_audio: false,
      };
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_effects') : null;
        if (raw) return { ...defaults, ...(JSON.parse(raw) as Partial<AudioEffectsConfig>) };
      } catch {
        // ignore
      }
      return defaults;
    })(),
  );
  const loudnessMemoryCache = new Map<string, number>();
  const loudnessTruePeakCache = new Map<string, number>();
  let player = $state<PlayerState>({
    current_track: null,
    is_playing: false,
    position_sec: 0,
    volume: 80,
    shuffle: false,
    repeat: 'all',
    queue: [],
  });

  let audioA: HTMLAudioElement | undefined = $state();
  let audioB: HTMLAudioElement | undefined = $state();
  let activeDeck = $state<'A' | 'B'>('A');
  let lastLoadedUrl = $state<string | null>(null);
  // Трек, который реально загружен в деку сейчас (для guard'а подмены цензуры посреди игры)
  let lastLoadedTrackId: string | null = null;
  // Нереактивный: играет ли СЕЙЧАС в деке версия без цензуры. Эффект плеера его
  // читает, но НЕ должен читать реактивный censorReplacedNow — иначе цикл
  // effect_update_depth_exceeded (эффект пишет то же состояние, что читает)
  let censorSwapActive = false;
  // Состояние цензуры текущего трека — для плашек «без цензуры»/«с цензурой»
  let censorReplacedNow = $state(false);
  let censorAvailableNow = $state(false);
  let crossfadeTriggeredForId = $state<string | null>(null);
  let automixPlannerMode = $state<AutoMixPlannerMode>(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_automix_planner_mode') === 'hybrid'
      ? 'hybrid'
      : 'legacy'
  );
  const audioEngineBackend = $derived(getAudioEngineBackend());
  let activeAppliedBackend: AudioEngineBackend = getAudioEngineBackend();
  let nativePreloadInFlightForId = '';
  let nativeEofAdvanceTrackId = '';
  const NATIVE_LOAD_EPOCH = Date.now();
  let nativeLoadSeq = 0;
  let nativeClockTrackId = '';
  let nativeClockDeck: 'A' | 'B' = 'A';
  let nativeClockAnchorPosSec = 0;
  let nativeClockAnchorPerfMs = 0;
  let nativeClockPlaying = false;
  let nativeSeekInFlightCount = 0;
  let nativeConfirmedSeekSeq = 0;
  let nativeSeekRequestId = 0;
  let nativeSeekDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  let nativeLastSentPlaying: boolean | null = null;

  function rollbackToWebAudio(reason: string) {
    console.warn(`[audio-backend] rollback to webaudio (${reason})`);
    activeAppliedBackend = 'webaudio';
    setAudioEngineBackendState('webaudio');
    nativeClockPlaying = false;
    nativeSeekInFlightCount = 0;
    void api.setAudioEngineBackend('webaudio');
    void audioEngine.resume();
    if (player.current_track?.playbackUrl && audioA && audioB) {
      lastLoadedUrl = null;
      resumeSeekArmed = (player.position_sec ?? 0) > 1;
    }
  }

  const MAX_PRELOADED_ARTWORKS = 24;
  const MAX_PREFETCHED_PALETTES = 48;
  const preloadedArtworks = new Set<string>();
  const prefetchedPalettes = new Map<string, CoverPalette>();
  function preloadArtworkUrl(art?: string | null) {
    if (!art || preloadedArtworks.has(art) || typeof window === 'undefined' || !window.Image) return;
    if (typeof document !== 'undefined' && document.hidden && visualTransition.toTrack?.artwork !== art) return;
    preloadedArtworks.add(art);
    while (preloadedArtworks.size > MAX_PRELOADED_ARTWORKS) {
      const oldest = preloadedArtworks.values().next().value;
      if (oldest !== undefined) preloadedArtworks.delete(oldest);
      else break;
    }
    const img = new window.Image();
    img.decoding = 'async';
    img.src = art;
  }
  const inFlightPalettes = new Set<string>();
  function prefetchTrackPalette(tr?: Track | null) {
    if (!tr?.artwork || prefetchedPalettes.has(tr.id) || inFlightPalettes.has(tr.id)) return;
    inFlightPalettes.add(tr.id);
    const fallback = tr.accentColor ?? '#ffb1a3';
    void extractCoverPalette(tr.artwork, fallback, audioProxyPort)
      .then((res) => {
        if (prefetchedPalettes.has(tr.id)) prefetchedPalettes.delete(tr.id);
        while (prefetchedPalettes.size >= MAX_PREFETCHED_PALETTES) {
          const oldest = prefetchedPalettes.keys().next().value;
          if (oldest !== undefined) prefetchedPalettes.delete(oldest);
          else break;
        }
        prefetchedPalettes.set(tr.id, res);
      })
      .finally(() => {
        inFlightPalettes.delete(tr.id);
      });
  }

  let visualTransition = $state<{
    active: boolean;
    phase: 'Idle' | 'Scheduled' | 'Mixing' | 'Completed';
    progress: number;
    durationSec: number;
    fromTrack: Track | null;
    toTrack: Track | null;
    toPalette: CoverPalette | null;
  }>({
    active: false,
    phase: 'Idle',
    progress: 0,
    durationSec: 0,
    fromTrack: null,
    toTrack: null,
    toPalette: null,
  });
  let nativeTransAnchorProgress = 0;
  let nativeTransAnchorPerfMs = 0;
  let nativeTransDurationSec = 0;
  let nativeMidpointClockApplied = false;

  function resetVisualTransition() {
    nativeTransAnchorProgress = 0;
    nativeTransAnchorPerfMs = 0;
    nativeTransDurationSec = 0;
    nativeMidpointClockApplied = false;
    if (visualTransition.active || visualTransition.phase !== 'Idle') {
      visualTransition = {
        active: false,
        phase: 'Idle',
        progress: 0,
        durationSec: 0,
        fromTrack: null,
        toTrack: null,
        toPalette: null,
      };
    }
  }

  let hybridPrerenderEnabled = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_hybrid_prerender_enabled') === '1'
  );
  let readyPrerenderForPair: { fromId: string; toId: string; res: api.HybridPrerenderResult } | null = null;
  let prerenderInFlightKey = '';

  function clearHybridPrerenderState() {
    readyPrerenderForPair = null;
    prerenderInFlightKey = '';
    if (api.isTauri()) void api.cancelHybridPrerender();
  }

  function clearNativeArmedTransition() {
    nativeArmedFromTrackId = '';
    nativeArmedToTrackId = '';
    nativeScheduledTransitionTrackId = '';
    nativeScheduledFromTrackId = '';
    nativePreloadedForTrackId = '';
    nativePreloadInFlightForId = '';
    clearHybridPrerenderState();
    resetVisualTransition();
  }

  function sendNativePlaying(playing: boolean) {
    if (nativeLastSentPlaying === playing && nativeClockPlaying === playing) return;
    nativeLastSentPlaying = playing;
    void api.nativeAudioSetPlaying(playing);
  }

  function syncNativeEffects(eff: AudioEffectsConfig) {
    if (audioEngineBackend !== 'native') return;
    const autoEq = getActiveAutoEq();
    const autoPreamp = autoEq ? autoEq.preampDb : 0;
    const preampDb = Math.max(-24, Math.min(6, (eff.preamp_db ?? 0) + autoPreamp));
    const bands = Array.from({ length: 10 }, (_, idx) => {
      const autoBand = autoEq ? (autoEq.bands[idx] ?? 0) : 0;
      return Math.max(-18, Math.min(18, (eff.bands?.[idx] ?? 0) + autoBand));
    });
    const bassBoostDb = Math.max(0, Math.min(12, ((eff.bass_boost ?? 0) / 100) * 10.5));
    void api.nativeAudioSetEq(eff.eq_enabled, preampDb, bands, bassBoostDb);
  }

  function stopAndClearWebAudioDecks() {
    clearDeckTimers('A');
    clearDeckTimers('B');
    clearHybridTriggerTimer('backend_switch');
    hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'mode_change');
    pendingHybridPlan = null;
    lastLoadedUrl = null;
    for (const el of [audioA, audioB]) {
      if (!el) continue;
      try {
        audioEngine.cancelBeatmatch(el);
        el.pause();
        el.removeAttribute('src');
        el.load();
      } catch {
        // ignore
      }
    }
    void audioEngine.suspend();
  }
  let hybridPlanSlots = createInitialHybridPlanSlotState();
  let pendingHybridPlan = $state<HybridTransitionPlan | null>(null);
  let hybridPlanInFlightKey = '';
  let hybridPreloadedNextTrack: Track | null = null;
  let nativePreloadedForTrackId = '';
  let nativeScheduledTransitionTrackId = '';
  let nativeScheduledFromTrackId = '';
  let nativeArmedFromTrackId = '';
  let nativeArmedToTrackId = '';
  let nativeLastAdvancedTransitionId = 0;
  const nativeRecordedCompletedKeys = new Set<string>();
  let nativeActiveDeck: 'A' | 'B' = 'A';
  let nativeTransitionPhase: 'Idle' | 'Scheduled' | 'Mixing' | 'Completed' | 'Cancelled' = 'Idle';
  let automixTimelineMode = $state<import('./lib/types').AutoMixTimelineMode>(
    typeof localStorage !== 'undefined' &&
      (localStorage.getItem('flowly_automix_timeline_mode') === 'Classic' ||
        localStorage.getItem('flowly_automix_timeline_mode') === 'DjMix')
      ? (localStorage.getItem('flowly_automix_timeline_mode') as import('./lib/types').AutoMixTimelineMode)
      : 'Intelligent'
  );
  let hybridTriggerTimer: ReturnType<typeof setTimeout> | null = null;
  let hybridTransitionSeq = 0;
  let activePairPlanId = 0;
  let activeScheduledTransitionId = 0;
  let activePlannedSourceSec = 0;
  let activePlannedCtxSec = 0;
  let activePlannedQueueRev = 0;
  let hybridDiag = $state<AutoMixHybridDiagnostics>({
    plannerMode:
      typeof localStorage !== 'undefined' && localStorage.getItem('flowly_automix_planner_mode') === 'hybrid'
        ? 'hybrid'
        : 'legacy',
    requestedPlanner:
      typeof localStorage !== 'undefined' && localStorage.getItem('flowly_automix_planner_mode') === 'hybrid'
        ? 'hybrid'
        : 'legacy',
    executedPlanner:
      typeof localStorage !== 'undefined' && localStorage.getItem('flowly_automix_planner_mode') === 'hybrid'
        ? 'hybrid'
        : 'legacy',
    analysisReadinessA: 'missing',
    analysisReadinessB: 'missing',
    planStatus: 'idle',
    planningTimeUs: null,
    strategy: '—',
    fromBpm: null,
    toBpm: null,
    fromCamelot: null,
    toCamelot: null,
    confidence: null,
    plannedStartSec: null,
    actualStartSec: null,
    timingErrorMs: null,
    inStartSec: null,
    outStartSec: null,
    tempoStretchRatio: null,
    fallbackReason: null,
    preloadReady: false,
    completedTransitions: 0,
    cancelledTransitions: 0,
    transitionId: 0,
    plannedTriggerSec: null,
    plannedDurationSec: null,
    activeEffect: null,
    mixingActive: false,
    mixingStartedCtxSec: null,
    mixingDurationSec: null,
    plannerCallsCount: 0,
    plannerCallsPerSec: 0,
    replanCount: 0,
    analysisRequestsCount: 0,
    dedupHitsCount: 0,
    lastCancelReason: null,
    transitionHistory: [],
  });
  let mixingEndTimer: ReturnType<typeof setTimeout> | null = null;
  let plannerCallTimestamps: number[] = [];
  let requestedAnalysisKeys = new Set<string>();
  let lastPlannedSignature = '';

  function recordPlannerCallRate(): { total: number; perSec: number } {
    const now = Date.now();
    plannerCallTimestamps = plannerCallTimestamps.filter((t) => now - t < 1000);
    plannerCallTimestamps.push(now);
    return {
      total: hybridDiag.plannerCallsCount + 1,
      perSec: plannerCallTimestamps.length,
    };
  }

  function pushTransitionHistory(entry: import('./lib/types').TransitionHistoryEntry) {
    const next = [entry, ...hybridDiag.transitionHistory].slice(0, 30);
    hybridDiag = { ...hybridDiag, transitionHistory: next };
  }

  function clearHybridTriggerTimer(reason?: string) {
    const hadActive = activeScheduledTransitionId > 0 || Boolean(hybridTriggerTimer);
    if (hybridTriggerTimer) {
      clearTimeout(hybridTriggerTimer);
      hybridTriggerTimer = null;
    }
    activeScheduledTransitionId = 0;
    activePlannedSourceSec = 0;
    activePlannedCtxSec = 0;
    if (hadActive && reason) {
      hybridDiag = { ...hybridDiag, lastCancelReason: reason };
    }
  }

  function syncHybridDiagWindow() {
    if (typeof window !== 'undefined') {
      (window as unknown as Record<string, unknown>).__flowlyHybridDiag = { ...hybridDiag };
      window.dispatchEvent(new CustomEvent('flowly:hybrid-diag-updated', { detail: { ...hybridDiag } }));
    }
  }

  function resolveUpcomingTrackForPlan(): Track | null {
    if (hybridPreloadedNextTrack && hybridPreloadedNextTrack.id !== player.current_track?.id) {
      return hybridPreloadedNextTrack;
    }
    const cur = player.current_track;
    if (!cur) return null;
    const idx = player.queue.findIndex((t) => t.id === cur.id);
    if (idx >= 0 && idx + 1 < player.queue.length) return player.queue[idx + 1] ?? null;
    return null;
  }

  function maybeStartPrerenderForPair(curTr: Track, nextTr: Track, baseXf: number, posNow: number) {
    if (!hybridPrerenderEnabled || audioEngineBackend !== 'native') return;
    const prKey = `${curTr.id}::${nextTr.id}`;
    if (
      prerenderInFlightKey === prKey ||
      (readyPrerenderForPair?.fromId === curTr.id && readyPrerenderForPair?.toId === nextTr.id)
    ) {
      return;
    }
    const effCurTr = withEffectiveAudio(curTr);
    const effNextTr = withEffectiveAudio(nextTr);
    if (!effCurTr.playbackUrl || !effNextTr.playbackUrl) return;
    prerenderInFlightKey = prKey;
    void api
      .prerenderHybridTransition(effCurTr, effNextTr, baseXf, posNow, automixTimelineMode)
      .then((pr) => {
        if (prerenderInFlightKey === prKey) prerenderInFlightKey = '';
        if (pr && player.current_track?.id === curTr.id && hybridPrerenderEnabled) {
          readyPrerenderForPair = { fromId: curTr.id, toId: nextTr.id, res: pr };
          if (
            nativePreloadedForTrackId === curTr.id &&
            nativeTransitionPhase === 'Idle' &&
            pr.inResumeSec > 0.5
          ) {
            const rep = censorSourceFor(nextTr);
            const raw = rep ?? nextTr.playbackUrl;
            if (raw) {
              const prox =
                audioProxyPort > 0 && raw.startsWith('local://')
                  ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(raw.slice(8))}`
                  : audioProxyPort > 0 && raw.startsWith('http')
                    ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${nextTr.source}&url=${encodeURIComponent(raw)}`
                    : raw;
              void api.nativeAudioPreload(prox, pr.inResumeSec);
            }
          }
          console.info(
            `[automix-prerender] ready rtf=${pr.rtf.toFixed(3)} time=${pr.renderTimeMs.toFixed(1)}ms bytes=${pr.cacheBytes} hit=${pr.cacheHit}`
          );
        }
      });
  }

  let seekReplanPending = false;

  function scheduleHybridPlanForPair(
    curTr: Track,
    nextTr: Track,
    forceReplan = false,
    posOverrideSec?: number,
    replanReason: 'auto' | 'analysis' | 'preload' | 'queue' | 'mode' | 'seek-replan' = 'auto',
  ) {
    if (automixPlannerMode !== 'hybrid' || !mixConfig.enabled || curTr.id === nextTr.id) return;
    const pairKey = `${curTr.id}::${nextTr.id}`;
    const sig = `${pairKey}::${player.queue_revision ?? 0}::${automixTimelineMode}::${mixConfig.durationSec}::${mixConfig.preset}`;
    if (shouldSkipHybridReplan(hybridPlanSlots, sig, replanReason)) {
      hybridDiag = { ...hybridDiag, dedupHitsCount: hybridDiag.dedupHitsCount + 1 };
      syncHybridDiagWindow();
      return;
    }
    const isSamePairReplan = Boolean(
      hybridPlanSlots.pendingPlan &&
        hybridPlanSlots.pendingPlan.fromTrackId === curTr.id &&
        hybridPlanSlots.pendingPlan.toTrackId === nextTr.id,
    );
    if (!forceReplan && (hybridPlanInFlightKey === pairKey || (lastPlannedSignature === sig && hybridDiag.analysisReadinessB === 'ready'))) {
      hybridDiag = { ...hybridDiag, dedupHitsCount: hybridDiag.dedupHitsCount + 1 };
      syncHybridDiagWindow();
      if (hybridDiag.analysisReadinessA === 'ready' && hybridDiag.analysisReadinessB === 'ready') {
        const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
        const posNow =
          typeof posOverrideSec === 'number' && Number.isFinite(posOverrideSec)
            ? Math.max(0, posOverrideSec)
            : (getActiveAudio()?.currentTime ?? player.position_sec);
        maybeStartPrerenderForPair(curTr, nextTr, baseXf, posNow);
      }
      return;
    }
    if (
      isSamePairReplan &&
      hybridDiag.analysisReadinessA === 'ready' &&
      hybridDiag.analysisReadinessB === 'ready' &&
      activePlannedQueueRev === (player.queue_revision ?? 0)
    ) {
      hybridDiag = { ...hybridDiag, dedupHitsCount: hybridDiag.dedupHitsCount + 1 };
      syncHybridDiagWindow();
      const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
      const posNow =
        typeof posOverrideSec === 'number' && Number.isFinite(posOverrideSec)
          ? Math.max(0, posOverrideSec)
          : (getActiveAudio()?.currentTime ?? player.position_sec);
      maybeStartPrerenderForPair(curTr, nextTr, baseXf, posNow);
      return;
    }
    hybridPlanInFlightKey = pairKey;
    lastPlannedSignature = sig;
    const rate = recordPlannerCallRate();
    if (!isSamePairReplan || activePairPlanId === 0) {
      activePairPlanId = ++hybridTransitionSeq;
    }
    const pairTransitionId = activePairPlanId;
    void api.protectNextQueueEntry();
    const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
    const posNow =
      typeof posOverrideSec === 'number' && Number.isFinite(posOverrideSec)
        ? Math.max(0, posOverrideSec)
        : (getActiveAudio()?.currentTime ?? player.position_sec);
    hybridDiag = {
      ...hybridDiag,
      requestedPlanner: 'hybrid',
      planStatus: 'planning',
      plannerCallsCount: rate.total,
      plannerCallsPerSec: rate.perSec,
      replanCount: forceReplan && isSamePairReplan ? hybridDiag.replanCount + 1 : hybridDiag.replanCount,
      ...(isSamePairReplan
        ? {}
        : {
            executedPlanner: 'hybrid',
            fallbackReason: null,
            timingErrorMs: null,
            plannedStartSec: null,
            actualStartSec: null,
          }),
    };
    syncHybridDiagWindow();

    const effCurTr = withEffectiveAudio(curTr);
    const effNextTr = withEffectiveAudio(nextTr);
    void api
      .planHybridTransition(effCurTr, effNextTr, baseXf, posNow, automixTimelineMode, audioEngineBackend)
      .then((hp) => {
        if (hybridPlanInFlightKey === pairKey) hybridPlanInFlightKey = '';
        if (!hp || player.current_track?.id !== curTr.id || automixPlannerMode !== 'hybrid') {
          seekReplanPending = false;
          return;
        }

        const planQueueRev = player.queue_revision ?? 0;
        const lockedPlanned =
          Math.round(
            resolveSafeHybridStartSec(
              hp.outStartSourceSec,
              posNow,
              curTr.duration || 180,
              effectiveCrossfadeSec(nextTr) + (mixConfig.preset === 'auto' ? 2.5 : 0),
            ).plannedStartSec * 100,
          ) / 100;
        hybridPlanSlots = setPendingHybridPlan(
          hybridPlanSlots,
          hp,
          pairTransitionId,
          planQueueRev,
          sig,
          lockedPlanned,
        );
        seekReplanPending = false;
        pendingHybridPlan = hp;
        activePlannedQueueRev = planQueueRev;
        clearHybridTriggerTimer();
        const readA = hp.fromAnalysisReady ? 'ready' : 'missing';
        const readB = hp.toAnalysisReady ? 'ready' : 'missing';
        const execMapped = mapHybridPlanToExecution(hp, baseXf, nextTr.duration || 180);
        if (readA === 'ready' && readB === 'ready') {
          maybeStartPrerenderForPair(curTr, nextTr, baseXf, posNow);
        }
        console.debug('[automix-timeline]', {
          planId: pairTransitionId,
          generation: planQueueRev,
          phase: readA === 'ready' && readB === 'ready' ? 'confirmed' : 'preliminary',
          fromTrackId: curTr.id,
          toTrackId: nextTr.id,
          startSec: lockedPlanned,
          durationSec: hp.durationSec,
          trigger: replanReason,
        });
        hybridDiag = {
          ...hybridDiag,
          requestedPlanner: 'hybrid',
          executedPlanner: 'hybrid',
          analysisReadinessA: readA,
          analysisReadinessB: readB,
          planStatus: !readA || readA !== 'ready' || readB !== 'ready' || hp.fallbackReason ? 'fallback' : 'ready',
          planningTimeUs: hp.planningTimeUs,
          strategy: hp.strategy,
          fromBpm: hp.fromBpm,
          toBpm: hp.toBpm,
          fromCamelot: hp.fromCamelot,
          toCamelot: hp.toCamelot,
          confidence: hp.confidence,
          inStartSec: hp.inStartSourceSec,
          outStartSec: hp.outStartSourceSec,
          plannedTriggerSec: lockedPlanned,
          plannedDurationSec: hp.durationSec,
          mixingDurationSec: hybridDiag.mixingActive ? hybridDiag.mixingDurationSec : null,
          activeEffect: hp.executedRecipe ?? execMapped.preset,
          tempoStretchRatio: hp.targetTempoRatio,
          fallbackReason: hp.fallbackReason,
        };
        syncHybridDiagWindow();
        void api.recordAutomixDiagnosticEvent({
          timestampMs: Date.now(),
          eventKind: forceReplan && isSamePairReplan ? 'replan' : 'plan',
          transitionId: pairTransitionId,
          fromTrackId: curTr.id,
          fromTitle: curTr.title,
          fromArtist: curTr.artist,
          toTrackId: nextTr.id,
          toTitle: nextTr.title,
          toArtist: nextTr.artist,
          fromBpm: hp.fromBpm,
          toBpm: hp.toBpm,
          fromCamelot: hp.fromCamelot,
          toCamelot: hp.toCamelot,
          confidence: hp.confidence,
          readinessA: readA,
          readinessB: readB,
          requestedPlanner: 'hybrid',
          plannedStrategy: hp.strategy,
          executedStrategy: null,
          plannedDspPreset: execMapped.preset,
          actualDspPreset: null,
          inStartSec: hp.inStartSourceSec,
          outStartSec: hp.outStartSourceSec,
          durationSec: hp.durationSec,
          stretchRatio: hp.targetTempoRatio,
          plannedStartSec: hybridDiag.plannedTriggerSec,
          actualStartSec: null,
          timingErrorMs: null,
          fallbackReason: hp.fallbackReason,
          cancelReason: null,
          replanReason: forceReplan && isSamePairReplan ? 'analysis_or_queue_update' : null,
          analysisRequests: hybridDiag.analysisRequestsCount,
          cacheHits: null,
          cacheMisses: null,
          dedupHits: hybridDiag.dedupHitsCount,
        });

        // Schedule non-blocking analysis once per track when missing; 'analysis-v2-ready' event triggers replan
        if (!hp.fromAnalysisReady && !requestedAnalysisKeys.has(`A:${curTr.id}`)) {
          requestedAnalysisKeys.add(`A:${curTr.id}`);
          hybridDiag = {
            ...hybridDiag,
            analysisReadinessA: 'analyzing',
            analysisRequestsCount: hybridDiag.analysisRequestsCount + 1,
          };
          syncHybridDiagWindow();
          void api
            .analyzeTrackV2(withEffectiveAudio(curTr), 'current')
            .then((snap) => {
              if (snap) injectV2AnalysisSnapshot(snap);
            })
            .catch(() => {});
        }
        if (!hp.toAnalysisReady && !requestedAnalysisKeys.has(`B:${nextTr.id}`)) {
          requestedAnalysisKeys.add(`B:${nextTr.id}`);
          hybridDiag = {
            ...hybridDiag,
            analysisReadinessB: 'analyzing',
            analysisRequestsCount: hybridDiag.analysisRequestsCount + 1,
          };
          syncHybridDiagWindow();
          void api
            .analyzeTrackV2(effNextTr, 'next')
            .then((snap) => {
              if (snap) injectV2AnalysisSnapshot(snap);
            })
            .catch(() => {});
        }
      })
      .catch((err) => {
        seekReplanPending = false;
        if (hybridPlanInFlightKey === pairKey) hybridPlanInFlightKey = '';
        hybridDiag = {
          ...hybridDiag,
          planStatus: 'error',
          fallbackReason: `IPC error: ${String(err)}`,
        };
        syncHybridDiagWindow();
      });
  }

  let wakeNativeClockPoll: (() => void) | null = null;

  $effect(() => {
    if (audioEngineBackend !== 'native' || !api.isTauri()) return;
    let rafId = 0;
    let pollTimer: ReturnType<typeof setTimeout> | null = null;
    let secTimer: ReturnType<typeof setInterval> | null = null;
    let pollSeq = 0;
    let stopped = false;
    let lastDiagRemainingSec = 999;
    let lastDiagTransitionActive = false;

    const syncFromRustClock = async () => {
      if (stopped || audioEngineBackend !== 'native' || advanceInFlight) return;
      const trackId = player.current_track?.id ?? '';
      if (!trackId) return;
      const seqAtCall = nativeLoadSeq;
      const diag = await api.getNativeAudioDiagnostics();
      if (stopped || audioEngineBackend !== 'native') return;
      if (!diag || diag.backend !== 'native') return;
      if (seqAtCall !== nativeLoadSeq || (player.current_track?.id ?? '') !== trackId) return;

      const nowMs = performance.now();
      const diagPlaying = diag.state === 'Playing' && player.is_playing;
      nativeClockPlaying = diagPlaying;

      if (
        diag.executedRecipe &&
        diag.executedRecipe !== 'none' &&
        hybridDiag.activeEffect !== diag.executedRecipe
      ) {
        hybridDiag = {
          ...hybridDiag,
          activeEffect: diag.executedRecipe,
          timingErrorMs: typeof diag.timingErrorMs === 'number' ? Math.round(diag.timingErrorMs) : hybridDiag.timingErrorMs,
        };
        syncHybridDiagWindow();
      }

      // Native Audio AutoMix early trigger & TransitionRecipe execution
      if (diag.transitionPhase) nativeTransitionPhase = diag.transitionPhase;
      const inNativeTransition =
        diag.transitionPhase === 'Scheduled' ||
        diag.transitionPhase === 'Mixing' ||
        Boolean(diag.crossfadeActive);
      lastDiagTransitionActive = inNativeTransition;
      if (!inNativeTransition && diag.activeDeck) {
        nativeActiveDeck = diag.activeDeck;
      }
      const nextPreviewTr =
        hybridPreloadedNextTrack ??
        (nativeArmedToTrackId
          ? player.queue.find((q) => q.id === nativeArmedToTrackId) ?? resolveUpcomingTrackForPlan()
          : resolveUpcomingTrackForPlan());
      if (nextPreviewTr) {
        preloadArtworkUrl(nextPreviewTr.artwork);
        prefetchTrackPalette(nextPreviewTr);
      }
      const curTrForVis = player.current_track;
      if (diag.transitionPhase === 'Mixing' && curTrForVis && nextPreviewTr && curTrForVis.id !== nextPreviewTr.id) {
        const rustP = Math.max(0, Math.min(1, diag.transitionProgress ?? 0));
        const rustDur = diag.transitionDurationSec && diag.transitionDurationSec > 0.1
          ? diag.transitionDurationSec
          : Math.max(1, mixConfig.durationSec);
        nativeTransAnchorProgress = rustP;
        nativeTransAnchorPerfMs = performance.now();
        nativeTransDurationSec = rustDur;
        const nextPal = prefetchedPalettes.get(nextPreviewTr.id) ?? visualTransition.toPalette;
        if (!visualTransition.active || visualTransition.toTrack?.id !== nextPreviewTr.id) {
          nativeMidpointClockApplied = rustP >= 0.5;
          visualTransition = {
            active: true,
            phase: 'Mixing',
            progress: rustP,
            durationSec: rustDur,
            fromTrack: curTrForVis,
            toTrack: nextPreviewTr,
            toPalette: nextPal ?? null,
          };
        } else {
          const monotonicP = Math.max(visualTransition.progress, rustP);
          nativeTransAnchorProgress = Math.max(nativeTransAnchorProgress, monotonicP);
          visualTransition.phase = 'Mixing';
          visualTransition.progress = monotonicP;
          visualTransition.durationSec = rustDur;
          if (nextPal && !visualTransition.toPalette) visualTransition.toPalette = nextPal;
        }
      } else if (diag.transitionPhase === 'Completed') {
        if (visualTransition.active) {
          visualTransition.phase = 'Completed';
          visualTransition.progress = 1;
        }
      } else if (diag.transitionPhase === 'Cancelled' || diag.transitionPhase === 'Idle') {
        if (visualTransition.active) {
          resetVisualTransition();
        }
      }
      const clockDeckChanged = Boolean(diag.activeDeck && diag.activeDeck !== nativeClockDeck);
      if (
        shouldAcceptNativeClockSample({
          seekInFlightCount: nativeSeekInFlightCount,
          confirmedSeekSeq: nativeConfirmedSeekSeq,
          activeDeckChanged: clockDeckChanged,
          diagSeekSeq: diag.seekSeq,
        })
      ) {
        nativeConfirmedSeekSeq = diag.seekSeq;
        nativeClockTrackId = trackId;
        if (diag.activeDeck) nativeClockDeck = diag.activeDeck;
        const useIncomingDeckClock =
          diag.transitionPhase === 'Mixing' &&
          Boolean(visualTransition.active && visualTransition.toTrack && visualTransition.progress >= 0.5) &&
          Number.isFinite(diag.incomingPositionSec);
        const rawPos = useIncomingDeckClock ? (diag.incomingPositionSec ?? 0) : diag.positionSec;
        nativeClockAnchorPosSec = Number.isFinite(rawPos) ? Math.max(0, rawPos) : 0;
        nativeClockAnchorPerfMs = nowMs;
        if (!diagPlaying) {
          const sec = Math.max(0, Math.floor(nativeClockAnchorPosSec));
          if (player.position_sec !== sec) {
            player.position_sec = sec;
          }
        }
        // Feed ListeningTracker directly from real Rust audio engine position (works even when minimized/hidden)
        listeningTracker.update({
          track: player.current_track,
          positionSec: nativeClockAnchorPosSec,
          isPlaying: Boolean(diagPlaying && player.is_playing),
          isBuffering: diag.state === 'Buffering',
          nowMs: Date.now(),
        });
      } else if (diag.state === 'Buffering' && player.current_track) {
        listeningTracker.update({
          track: player.current_track,
          positionSec: nativeClockAnchorPosSec,
          isPlaying: Boolean(player.is_playing),
          isBuffering: true,
          nowMs: Date.now(),
        });
      }
      const diagTid = diag.transitionId ?? 0;
      if (
        diag.transitionPhase === 'Completed' &&
        nativeArmedFromTrackId === trackId &&
        nativeArmedToTrackId &&
        diagTid > 0 &&
        nativeLastAdvancedTransitionId !== diagTid &&
        !advanceInFlight
      ) {
        nativeLastAdvancedTransitionId = diagTid;
        isNaturalEndTransition = true;
        nativeScheduledTransitionTrackId = nativeArmedToTrackId;
        nativeEofAdvanceTrackId = trackId;
        nativeArmedFromTrackId = '';
        nativeArmedToTrackId = '';
        void handleNext(false);
        return;
      }
      if (diag.transitionPhase === 'Cancelled' && nativeArmedFromTrackId === trackId) {
        nativeArmedFromTrackId = '';
        nativeArmedToTrackId = '';
        nativeScheduledFromTrackId = '';
        crossfadeTriggeredForId = null;
      }
      const curTr = player.current_track;
      const nextTr = resolveUpcomingTrackForPlan();
      const dur = diag.durationSec > 1 ? diag.durationSec : (curTr?.duration ?? 0);
      const posSec = nativeClockAnchorPosSec;
      lastDiagRemainingSec = dur > 1 ? Math.max(0, dur - posSec) : 999;
      const xf = effectiveCrossfadeSec() + (mixConfig.preset === 'auto' ? 2.5 : 0);
      const hasPlan = Boolean(pendingHybridPlan && pendingHybridPlan.fromTrackId === trackId);
      const lockedStart =
        hybridPlanSlots.executingPlan?.fromTrackId === trackId && hybridPlanSlots.executingPlan.plannedStartSec !== null
          ? hybridPlanSlots.executingPlan.plannedStartSec
          : hasPlan && hybridPlanSlots.lockedPlannedTriggerSec !== null
            ? hybridPlanSlots.lockedPlannedTriggerSec
            : null;
      if (dur > 4 && mixConfig.enabled && !inNativeTransition && !seekReplanPending) {
        const plannedStartAt =
          automixPlannerMode === 'hybrid' && lockedStart !== null
            ? lockedStart
            : Math.max(0, dur - xf);
        const roundedPlanned = Math.round(plannedStartAt * 100) / 100;
        const roundedDuration =
          automixPlannerMode === 'hybrid' && hasPlan && lockedStart !== null
            ? hybridDiag.plannedDurationSec
            : Math.round(xf * 100) / 100;
        if (
          hybridDiag.plannedTriggerSec === null ||
          Math.abs(hybridDiag.plannedTriggerSec - roundedPlanned) >= 0.05 ||
          hybridDiag.plannedDurationSec !== roundedDuration
        ) {
          hybridDiag = {
            ...hybridDiag,
            plannedTriggerSec: roundedPlanned,
            plannedDurationSec: roundedDuration,
          };
          syncHybridDiagWindow();
        }
      }
      const plannedStartForPreload =
        automixPlannerMode === 'hybrid' && lockedStart !== null
          ? lockedStart
          : Math.max(0, dur - xf);
      // Safety-net preload ONLY when no transition is actively Scheduled or Mixing
      if (
        !inNativeTransition &&
        player.is_playing &&
        curTr &&
        xf > 0 &&
        mixConfig.enabled &&
        dur > 8 &&
        (dur - posSec <= Math.max(xf + 12, 18) || plannedStartForPreload - posSec <= 18) &&
        nativePreloadedForTrackId !== trackId &&
        nativePreloadInFlightForId !== trackId &&
        !(jamRoom.connected && !jamRoom.isHost) &&
        player.repeat !== 'one'
      ) {
        nativePreloadInFlightForId = trackId;
        void api.preloadNextTrack().then((preTr) => {
          if (!preTr || (player.current_track?.id ?? '') !== trackId) {
            if ((player.current_track?.id ?? '') === trackId) nativePreloadInFlightForId = '';
            return;
          }
          preloadArtworkUrl(preTr.artwork);
          prefetchTrackPalette(preTr);
          hybridPreloadedNextTrack = preTr;
          if (automixPlannerMode === 'hybrid') {
            scheduleHybridPlanForPair(curTr, preTr, false);
          }
          const rep = censorSourceFor(preTr);
          const raw = rep ?? preTr.playbackUrl;
          if (!raw) {
            nativePreloadInFlightForId = '';
            return;
          }
          const prox =
            audioProxyPort > 0 && raw.startsWith('local://')
              ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(raw.slice(8))}`
              : audioProxyPort > 0 && raw.startsWith('http')
                ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${preTr.source}&url=${encodeURIComponent(raw)}`
                : raw;
          const cueSec =
            pendingHybridPlan?.toTrackId === preTr.id &&
            Number.isFinite(pendingHybridPlan.inStartSourceSec) &&
            pendingHybridPlan.inStartSourceSec > 0.4
              ? pendingHybridPlan.inStartSourceSec
              : 0;
          void api.nativeAudioPreload(prox, cueSec).then((ok) => {
            if (ok && (player.current_track?.id ?? '') === trackId) {
              nativePreloadedForTrackId = trackId;
              syncDeckLoudness(nativeActiveDeck === 'A' ? 'B' : 'A', preTr);
              hybridDiag = { ...hybridDiag, preloadReady: true };
              syncHybridDiagWindow();
              console.info(`[automix-native] safety-net preload ready next="${preTr.title}" cue=${cueSec.toFixed(1)}s`);
            } else if ((player.current_track?.id ?? '') === trackId) {
              nativePreloadInFlightForId = '';
            }
          });
        }).catch(() => {
          if ((player.current_track?.id ?? '') === trackId) {
            nativePreloadInFlightForId = '';
          }
        });
      }
      if (
        !inNativeTransition &&
        player.is_playing &&
        curTr &&
        nextTr &&
        xf > 0 &&
        mixConfig.enabled &&
        !(jamRoom.connected && !jamRoom.isHost) &&
        player.repeat !== 'one' &&
        dur >= Math.max(xf + 4, 10) &&
        crossfadeTriggeredForId !== trackId &&
        nativeScheduledFromTrackId !== trackId &&
        (nativePreloadedForTrackId === trackId || Boolean(diag.standbyDeckReady))
      ) {
        const plannedStartAt =
          automixPlannerMode === 'hybrid' && lockedStart !== null
            ? lockedStart
            : Math.max(0, dur - xf);
        const roundedPlanned = Math.round(plannedStartAt * 100) / 100;
        const shouldFire =
          automixPlannerMode === 'hybrid' && lockedStart !== null
            ? posSec >= plannedStartAt - 0.15
            : dur - posSec <= xf;
        if (shouldFire) {
          crossfadeTriggeredForId = trackId;
          nativeScheduledFromTrackId = trackId;
          const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
          const delaySec = Math.max(0, plannedStartAt - posSec);
          const errMs = computeTimingErrorMs(plannedStartAt, posSec);
          if (automixPlannerMode === 'hybrid') {
            const lockRes = lockExecutingTransition(hybridPlanSlots, {
              fromTrackId: trackId,
              toTrackId: nextTr.id,
              fromDeck: activeDeck,
              toDeck: activeDeck === 'A' ? 'B' : 'A',
              queueGeneration: player.queue_revision ?? 0,
              fallbackTransitionId: activePairPlanId || ++hybridTransitionSeq,
              plannedStartSec: roundedPlanned,
              actualStartSec: Math.round(posSec * 1000) / 1000,
              timingErrorMs: errMs,
            });
            hybridPlanSlots = lockRes.nextState;
            pendingHybridPlan = hybridPlanSlots.pendingPlan;
            hybridDiag = {
              ...hybridDiag,
              plannedStartSec: roundedPlanned,
              actualStartSec: Math.round(posSec * 1000) / 1000,
              timingErrorMs: errMs,
            };
            syncHybridDiagWindow();
          }
          console.info(
            `[automix-native] trigger mode=${automixPlannerMode} pos=${posSec.toFixed(2)}/${dur.toFixed(1)}s planned=${roundedPlanned.toFixed(2)}s delay=${delaySec.toFixed(2)}s standby=${Boolean(diag.standbyDeckReady)}`
          );
          const matchedPrerender =
            hybridPrerenderEnabled &&
            readyPrerenderForPair &&
            readyPrerenderForPair.fromId === trackId &&
            readyPrerenderForPair.toId === nextTr.id
              ? readyPrerenderForPair.res
              : null;
          const schedPromise =
            automixPlannerMode === 'hybrid'
              ? matchedPrerender
                ? api
                    .nativeAudioSchedulePrerenderTransition(
                      matchedPrerender.wavPath,
                      delaySec,
                      pendingHybridPlan?.requestedRecipe?.recipeName ?? 'PreRender',
                    )
                    .then((r) =>
                      r !== null
                        ? r
                        : api.nativeAudioScheduleRecipeTransition(
                            withEffectiveAudio(curTr),
                            withEffectiveAudio(nextTr),
                            baseXf,
                            posSec,
                            automixTimelineMode,
                            delaySec,
                          ),
                    )
                : api.nativeAudioScheduleRecipeTransition(
                    withEffectiveAudio(curTr),
                    withEffectiveAudio(nextTr),
                    baseXf,
                    posSec,
                    automixTimelineMode,
                    delaySec,
                  )
              : api.nativeAudioScheduleTransition(mixConfig.preset, mixConfig.curve, delaySec, xf);
          void schedPromise.then((schedFrame) => {
            if (schedFrame !== null) {
              nativeArmedFromTrackId = trackId;
              nativeArmedToTrackId = nextTr.id;
            } else {
              nativeScheduledFromTrackId = '';
              nativeArmedFromTrackId = '';
              nativeArmedToTrackId = '';
              crossfadeTriggeredForId = null;
              console.warn('[automix-native] schedule failed, falling back to EOF/normal advance');
            }
          });
          return;
        }
      }

      if (
        !inNativeTransition &&
        !advanceInFlight &&
        player.is_playing &&
        (diag.eof || (diag.durationSec > 1 && diag.positionSec >= diag.durationSec - 0.15)) &&
        nativeEofAdvanceTrackId !== trackId
      ) {
        nativeEofAdvanceTrackId = trackId;
        void handleNext(false);
      }
    };

    const updateNativePositionSec = () => {
      if (player.is_playing && nativeClockPlaying && nativeClockTrackId === (player.current_track?.id ?? '')) {
        const elapsed = Math.max(0, (performance.now() - nativeClockAnchorPerfMs) / 1000);
        const dur =
          visualTransition.active &&
          visualTransition.toTrack &&
          visualTransition.progress >= 0.5 &&
          visualTransition.toTrack.duration > 0
            ? visualTransition.toTrack.duration
            : (player.current_track?.duration ?? 0);
        const est = nativeClockAnchorPosSec + elapsed;
        const clamped = dur > 0 ? Math.min(dur, est) : est;
        const sec = Math.max(0, Math.floor(clamped));
        if (player.position_sec !== sec) {
          player.position_sec = sec;
        }
      }
    };

    const tickRaf = () => {
      if (stopped || audioEngineBackend !== 'native') {
        rafId = 0;
        return;
      }
      if (typeof document !== 'undefined' && document.hidden) {
        rafId = 0;
        return;
      }
      if (visualTransition.active && visualTransition.phase === 'Mixing' && nativeTransDurationSec > 0.1 && player.is_playing && nativeClockPlaying) {
        const transElapsed = Math.max(0, (performance.now() - nativeTransAnchorPerfMs) / 1000);
        const nextP = Math.max(
          visualTransition.progress,
          Math.min(1, nativeTransAnchorProgress + transElapsed / nativeTransDurationSec),
        );
        if (Math.abs(nextP - visualTransition.progress) >= 0.015 || (visualTransition.progress < 0.5 && nextP >= 0.5)) {
          visualTransition.progress = nextP;
        }
        if (!nativeMidpointClockApplied && nextP >= 0.5) {
          nativeMidpointClockApplied = true;
          const activePlan = hybridPlanSlots.executingPlan?.plan ?? pendingHybridPlan;
          const cueFallback = Math.max(0, activePlan?.inStartSourceSec ?? 0);
          nativeClockAnchorPosSec = cueFallback + nextP * nativeTransDurationSec;
          nativeClockAnchorPerfMs = performance.now();
        }
        updateNativePositionSec();
        rafId = requestAnimationFrame(tickRaf);
      } else {
        rafId = 0;
      }
    };

    const syncLocalTickers = () => {
      const hidden = typeof document !== 'undefined' && document.hidden;
      const playing = Boolean(player.is_playing);
      const transActive = Boolean(visualTransition.active && visualTransition.phase === 'Mixing');
      if (!hidden && transActive && playing) {
        if (!rafId) rafId = requestAnimationFrame(tickRaf);
      } else if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
      if (!hidden && playing && !transActive) {
        if (!secTimer) {
          secTimer = setInterval(updateNativePositionSec, 250);
        }
      } else if (secTimer) {
        clearInterval(secTimer);
        secTimer = null;
      }
    };

    const computeNextPollMs = (): number | null => {
      const hidden = typeof document !== 'undefined' && document.hidden;
      const isTransitioning = lastDiagTransitionActive || Boolean(visualTransition.active);
      if (!player.is_playing && !isTransitioning) {
        return hidden ? null : 1500;
      }
      if (isTransitioning || lastDiagRemainingSec <= 25) {
        return 250;
      }
      return hidden ? 900 : 600;
    };

    const schedulePoll = (immediate = false) => {
      const seq = ++pollSeq;
      if (pollTimer !== null) {
        clearTimeout(pollTimer);
        pollTimer = null;
      }
      if (stopped) return;
      if (immediate) {
        void syncFromRustClock().finally(() => {
          if (stopped || seq !== pollSeq) return;
          syncLocalTickers();
          const nextMs = computeNextPollMs();
          if (nextMs !== null) {
            pollTimer = setTimeout(() => {
              if (!stopped && seq === pollSeq) schedulePoll(true);
            }, nextMs);
          }
        });
        return;
      }
      const nextMs = computeNextPollMs();
      if (nextMs !== null) {
        pollTimer = setTimeout(() => {
          if (!stopped && seq === pollSeq) schedulePoll(true);
        }, nextMs);
      }
    };

    wakeNativeClockPoll = () => {
      syncLocalTickers();
      schedulePoll(true);
    };

    const syncHiddenClass = () => {
      if (typeof document !== 'undefined') {
        document.documentElement.classList.toggle('flowly-hidden', document.hidden);
      }
    };
    const onVisibilityChange = () => {
      syncHiddenClass();
      syncLocalTickers();
      if (typeof document !== 'undefined' && !document.hidden && !stopped && audioEngineBackend === 'native') {
        schedulePoll(true);
      }
    };
    syncHiddenClass();
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', onVisibilityChange);
    }

    untrack(() => {
      syncLocalTickers();
      schedulePoll(true);
    });

    return () => {
      stopped = true;
      wakeNativeClockPoll = null;
      if (pollTimer !== null) clearTimeout(pollTimer);
      if (secTimer !== null) clearInterval(secTimer);
      if (rafId) cancelAnimationFrame(rafId);
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', onVisibilityChange);
      }
    };
  });

  $effect(() => {
    void player.is_playing;
    void visualTransition.active;
    void visualTransition.phase;
    void player.current_track?.id;
    untrack(() => {
      wakeNativeClockPoll?.();
    });
  });

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onModeChange = (ev: Event) => {
      const nextMode = (ev as CustomEvent<AutoMixPlannerMode>).detail === 'hybrid' ? 'hybrid' : 'legacy';
      automixPlannerMode = nextMode;
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'mode_change');
      pendingHybridPlan = null;
      hybridPlanInFlightKey = '';
      lastPlannedSignature = '';
      clearHybridTriggerTimer('mode_change');
      hybridDiag = {
        ...hybridDiag,
        plannerMode: nextMode,
        requestedPlanner: nextMode,
        executedPlanner: nextMode,
        planStatus: 'idle',
        fallbackReason: null,
      };
      syncHybridDiagWindow();
      if (nextMode === 'hybrid' && player.current_track) {
        const nextTr = resolveUpcomingTrackForPlan();
        if (nextTr) {
          scheduleHybridPlanForPair(player.current_track, nextTr, true);
        }
      }
    };
    window.addEventListener('flowly:automix-mode-changed', onModeChange);

    const onTimelineChange = (ev: Event) => {
      const nextTm = (ev as CustomEvent<import('./lib/types').AutoMixTimelineMode>).detail ?? 'Intelligent';
      automixTimelineMode = nextTm;
      if (automixPlannerMode === 'hybrid' && player.current_track) {
        const nextTr = resolveUpcomingTrackForPlan();
        if (nextTr) {
          scheduleHybridPlanForPair(player.current_track, nextTr, true);
        }
      }
    };
    window.addEventListener('flowly:automix-timeline-changed', onTimelineChange);
    const onPrerenderToggle = (ev: Event) => {
      hybridPrerenderEnabled = Boolean((ev as CustomEvent<boolean>).detail);
      if (!hybridPrerenderEnabled) {
        clearHybridPrerenderState();
      } else if (automixPlannerMode === 'hybrid' && player.current_track) {
        const nextTr = hybridPreloadedNextTrack ?? resolveUpcomingTrackForPlan();
        if (nextTr) {
          const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
          const posNow = getActiveAudio()?.currentTime ?? player.position_sec;
          maybeStartPrerenderForPair(player.current_track, nextTr, baseXf, posNow);
        }
      }
    };
    window.addEventListener('flowly:hybrid-prerender-changed', onPrerenderToggle);

    const onBackendChange = async (ev: Event) => {
      const nextBackend: AudioEngineBackend =
        (ev as CustomEvent<AudioEngineBackend>).detail === 'native' ? 'native' : 'webaudio';
      if (nextBackend === activeAppliedBackend) return;
      activeAppliedBackend = nextBackend;
      setAudioEngineBackendState(nextBackend);
      nativeLoadSeq += 1;
      if (nextBackend === 'native') {
        stopAndClearWebAudioDecks();
        const applied = await api.setAudioEngineBackend('native').catch(() => 'webaudio' as const);
        if (applied !== 'native') {
          rollbackToWebAudio('set_backend_rejected');
          return;
        }
        const tr = player.current_track;
        const rawUrl = tr?.playbackUrl;
        if (tr && rawUrl) {
          const proxied =
            audioProxyPort > 0 && rawUrl.startsWith('local://')
              ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(rawUrl.slice(8))}`
              : audioProxyPort > 0 && rawUrl.startsWith('http')
                ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${tr.source}&url=${encodeURIComponent(rawUrl)}`
                : rawUrl;
          lastLoadedUrl = proxied;
          const resumeSec = Number(player.position_sec ?? 0);
          const seq = nativeLoadSeq;
          nativeClockTrackId = tr.id;
          nativeClockDeck = 'A';
          nativeClockAnchorPosSec = resumeSec;
          nativeClockAnchorPerfMs = performance.now();
          nativeSeekInFlightCount += 1;
          nativeLastSentPlaying = player.is_playing;
          let loadOk = true;
          await api
            .nativeAudioLoadAndPlay(proxied, player.volume, player.is_playing, NATIVE_LOAD_EPOCH, seq)
            .then((d) => {
              if (d) nativeConfirmedSeekSeq = d.seekSeq;
            })
            .catch(() => {
              loadOk = false;
            });
          if (!loadOk) {
            nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
            rollbackToWebAudio('switch_load_failed');
            return;
          }
          syncNativeEffects(effects);
          syncDeckLoudness('A', tr);
          if (seq === nativeLoadSeq && audioEngineBackend === 'native' && resumeSec > 1) {
            await api
              .nativeAudioSeek(resumeSec)
              .then((d) => {
                if (d) nativeConfirmedSeekSeq = Math.max(nativeConfirmedSeekSeq, d.seekSeq);
              })
              .catch(() => {});
          }
          nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
        }
      } else {
        await api.setAudioEngineBackend('webaudio');
        nativeClockPlaying = false;
        void audioEngine.resume();
        if (player.current_track?.playbackUrl && audioA && audioB) {
          lastLoadedUrl = null;
          resumeSeekArmed = (player.position_sec ?? 0) > 1;
        }
      }
    };
    window.addEventListener('flowly:audio-engine-backend-changed', onBackendChange);
    if (activeAppliedBackend === 'native' && api.isTauri()) {
      void api
        .setAudioEngineBackend('native')
        .then((applied) => {
          if (applied !== 'native') {
            rollbackToWebAudio('startup_backend_rejected');
          }
        })
        .catch(() => {
          rollbackToWebAudio('startup_backend_error');
        });
    }

    let disposed = false;
    let unlistenAnalysis: (() => void) | null = null;
    if (api.isTauri()) {
      void listen<string>('analysis-v2-ready', (ev) => {
        const readyId = ev.payload;
        const curTr = player.current_track;
        const nextTr = resolveUpcomingTrackForPlan();
        if (
          automixPlannerMode === 'hybrid' &&
          curTr &&
          nextTr &&
          (readyId === curTr.id || readyId === nextTr.id)
        ) {
          requestedAnalysisKeys.delete(`A:${curTr.id}`);
          requestedAnalysisKeys.delete(`B:${nextTr.id}`);
          scheduleHybridPlanForPair(curTr, nextTr, true, undefined, 'analysis');
        }
      }).then((fn) => {
        if (disposed) fn();
        else unlistenAnalysis = fn;
      });
    }

    return () => {
      disposed = true;
      window.removeEventListener('flowly:automix-mode-changed', onModeChange);
      window.removeEventListener('flowly:automix-timeline-changed', onTimelineChange);
      window.removeEventListener('flowly:hybrid-prerender-changed', onPrerenderToggle);
      window.removeEventListener('flowly:audio-engine-backend-changed', onBackendChange);
      unlistenAnalysis?.();
    };
  });
  let isNaturalEndTransition = false;
  let switchToken = 0;
  // Переход в процессе (запущен handleNext, результат ещё не применён к декам).
  // Закрывает гонку: onended уходящей деки в окне между применением player=next
  // и переключением activeDeck в эффекте давал повторный handleNext (двойной скип).
  let advanceInFlight = false;
  let preloadedForTrackId: string | null = null;
  let webPreloadInFlightForId = '';
  let audioProxyPort = $state(0);
  let likePulse = $state(0);
  // Живой анализ BPM/тональности: после ~11с прослушивания трека кэш получает
  // измеренные features, и beatmatch/гармоника работают на реальных значениях
  const liveAnalyzer = new LiveAudioAnalyzer();
  let audioBeatEnergy = $state(0);
  let lyricsOffsetMs = $state(0);

  function getActiveAudio(): HTMLAudioElement | undefined {
    return activeDeck === 'A' ? audioA : audioB;
  }
  let showToolsMenu = $state(false);
  let showTbVolume = $state(false);
  let focusMode = $state(false);
  let showCommandPalette = $state(false);
  let sleepTimerSec = $state<number | null>(null);
  let sleepOnTrackEnd = $state(false);
  let sleepIntervalId: ReturnType<typeof setInterval> | null = null;
  let sleepBaseVolume: number | null = null;
  let playbackSpeed = $state(1.0);
  let pitchAuto = $state(true);
  let pitchSemitones = $state(0);

  const VIBE_STORAGE_KEY = 'flowly_vibe_v1';
  const savedVibe = (() => {
    try {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(VIBE_STORAGE_KEY) : null;
      if (raw) return JSON.parse(raw) as { mode?: VibePreset; slowRate?: number; fastRate?: number };
    } catch {
      // ignore
    }
    return {};
  })();
  let vibeMode = $state<VibePreset>(savedVibe.mode ?? 'off');
  let vibeSlowRate = $state<number>(savedVibe.slowRate ?? 0.85);
  let vibeFastRate = $state<number>(savedVibe.fastRate ?? 1.2);

  function pickAutoVibeKind(tr: Track | null): 'slowed' | 'nightcore' {
    if (!tr) return 'slowed';
    const text = `${tr.genre ?? ''} ${tr.title ?? ''}`.toLowerCase();
    const fastWords = [
      'electronic', 'dance', 'pop', 'hyperpop', 'eurodance', 'dnb', 'drum',
      'edm', 'trance', 'techno', 'house', 'anime', 'nightcore', 'club', 'hardstyle', 'electro',
    ];
    const slowWords = [
      'rap', 'hip', 'trap', 'r&b', 'rnb', 'soul', 'lofi', 'lo-fi', 'ambient',
      'chill', 'indie', 'sad', 'acoustic', 'jazz', 'cloud', 'phonk', 'рок', 'рэп',
    ];
    if (fastWords.some((w) => text.includes(w))) return 'nightcore';
    if (slowWords.some((w) => text.includes(w))) return 'slowed';
    return tr.duration > 0 && tr.duration < 155 ? 'nightcore' : 'slowed';
  }

  const resolvedVibe = $derived.by(() => {
    if (vibeMode === 'off') {
      return { mode: 'off' as VibePreset, effective: 'off' as const, rate: 1.0, reverb: 0 };
    }
    const effective: 'slowed' | 'nightcore' =
      vibeMode === 'auto' ? pickAutoVibeKind(player.current_track) : vibeMode;
    if (effective === 'slowed') {
      return { mode: vibeMode, effective, rate: vibeSlowRate, reverb: 0.28 };
    }
    return { mode: vibeMode, effective, rate: vibeFastRate, reverb: 0 };
  });

  function updateVibe(nextMode: VibePreset, nextRate?: number) {
    vibeMode = nextMode;
    if (typeof nextRate === 'number' && Number.isFinite(nextRate)) {
      const targetKind =
        nextMode === 'slowed'
          ? 'slowed'
          : nextMode === 'nightcore'
            ? 'nightcore'
            : nextMode === 'auto'
              ? pickAutoVibeKind(player.current_track)
              : null;
      if (targetKind === 'slowed') {
        vibeSlowRate = Math.max(0.72, Math.min(0.95, nextRate));
      } else if (targetKind === 'nightcore') {
        vibeFastRate = Math.max(1.06, Math.min(1.38, nextRate));
      }
    }
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(
        VIBE_STORAGE_KEY,
        JSON.stringify({ mode: vibeMode, slowRate: vibeSlowRate, fastRate: vibeFastRate }),
      );
    }
  }

  $effect(() => {
    const v = resolvedVibe;
    playbackSpeed = v.rate;
    pitchAuto = v.effective === 'off';
    pitchSemitones = v.effective === 'off' ? 0 : Math.round(12 * Math.log2(v.rate));
    audioEngine.setVibeTransform(v.rate, v.effective === 'off', v.reverb);
  });
  let abLoop = $state<{ a: number | null; b: number | null }>({ a: null, b: null });
  let defaultSoundSnapshot: { effects: AudioEffectsConfig; speed: number; pitchAuto: boolean; pitchSemitones: number } | null = null;
  let trackRemembered = $state(false);
  const TRACK_SOUND_KEY = 'flowly_track_sound_v1';

  interface SavedTrackSound {
    effects: AudioEffectsConfig;
    speed: number;
    pitchAuto: boolean;
    pitchSemitones: number;
  }

  function loadTrackSoundMap(): Record<string, SavedTrackSound> {
    try {
      if (typeof localStorage === 'undefined') return {};
      const raw = localStorage.getItem(TRACK_SOUND_KEY);
      return raw ? (JSON.parse(raw) as Record<string, SavedTrackSound>) : {};
    } catch {
      return {};
    }
  }

  function applySpeedPitch(speed: number, auto: boolean, semitones: number) {
    playbackSpeed = Math.max(0.5, Math.min(2.0, speed));
    pitchAuto = auto;
    pitchSemitones = Math.max(-12, Math.min(12, semitones));
    audioEngine.setPlaybackSpeedAndPitch(playbackSpeed, pitchAuto, pitchSemitones);
  }

  function toggleRememberCurrentTrack() {
    const tr = player.current_track;
    if (!tr) return;
    const map = loadTrackSoundMap();
    if (map[tr.id]) {
      delete map[tr.id];
      trackRemembered = false;
    } else {
      map[tr.id] = {
        effects: JSON.parse(JSON.stringify(effects)) as AudioEffectsConfig,
        speed: playbackSpeed,
        pitchAuto,
        pitchSemitones,
      };
      trackRemembered = true;
    }
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(TRACK_SOUND_KEY, JSON.stringify(map));
      }
    } catch {}
  }

  function toggleAbLoopPoint(point: 'a' | 'b') {
    const cur = getActiveAudio();
    const pos = cur && Number.isFinite(cur.currentTime) ? cur.currentTime : player.position_sec;
    if (point === 'a') {
      if (abLoop.a !== null) {
        abLoop = { a: null, b: null };
      } else {
        abLoop = { a: pos, b: abLoop.b !== null && abLoop.b > pos + 0.3 ? abLoop.b : null };
      }
    } else {
      if (abLoop.b !== null) {
        abLoop = { ...abLoop, b: null };
      } else {
        const startA = abLoop.a ?? 0;
        if (pos > startA + 0.3) {
          abLoop = { a: startA, b: pos };
        }
      }
    }
  }

  function clearSleepTimer(restoreVolume = true) {
    if (sleepIntervalId !== null) {
      clearInterval(sleepIntervalId);
      sleepIntervalId = null;
    }
    if (restoreVolume && sleepBaseVolume !== null) {
      void handleVolumeVal(sleepBaseVolume);
    }
    sleepBaseVolume = null;
    sleepTimerSec = null;
    sleepOnTrackEnd = false;
  }

  function formatSleepRemaining(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m}:${String(s).padStart(2, '0')}`;
  }

  function setSleepTimer(minutes: number | 'track-end' | null) {
    showToolsMenu = false;
    clearSleepTimer(true);
    if (minutes === null) return;
    if (minutes === 'track-end') {
      sleepOnTrackEnd = true;
      return;
    }
    sleepTimerSec = minutes * 60;
    sleepBaseVolume = player.volume;
    sleepIntervalId = setInterval(() => {
      if (sleepTimerSec === null) return;
      if (sleepTimerSec <= 1) {
        const restoreVol = sleepBaseVolume ?? player.volume;
        clearSleepTimer(false);
        if (player.is_playing) {
          void handleToggle().finally(() => {
            void handleVolumeVal(restoreVol);
          });
        } else {
          void handleVolumeVal(restoreVol);
        }
        return;
      }
      sleepTimerSec -= 1;
      if (sleepTimerSec <= 5 && sleepBaseVolume !== null) {
        const scaled = Math.max(0, Math.round((sleepBaseVolume * sleepTimerSec) / 5));
        void handleVolumeVal(scaled);
      }
    }, 1000);
  }
  let likedTracks = $state<Track[]>([]);
  let recentTracks = $state<Track[]>([]);
  let localTracks = $state<Track[]>([]);
  const searchLocalLibrary = $derived([...likedTracks, ...recentTracks, ...localTracks]);
  let settingsInitialTab = $state<'services' | 'appearance' | 'sound' | 'network' | 'integrations' | 'account' | 'general' | 'about'>('services');

  let friendsActivityList = $state<FriendActivityItem[]>([]);
  let friendsPrivacy = $state<FriendsPrivacySettings>({ shareNowPlaying: false, shareLastTrack: false });
  const friendsActivityMgr = new FriendsActivityManager({
    supabaseUrl: sb.SUPABASE_URL,
    supabaseAnonKey: sb.SUPABASE_ANON_KEY,
    realtimeWsUrl: sb.getSupabaseRealtimeWsUrl(),
    fallbackFetchFriends: sb.fetchFriendships,
    clearLegacyNowPlaying: async (s) => {
      await sb.updateProfileSocial(s, { now_playing: null, now_playing_at: null });
    },
    onFriendsChange: (list) => {
      friendsActivityList = list;
    },
    onPrivacyChange: (next) => {
      friendsPrivacy = next;
    },
  });
  friendsPrivacy = friendsActivityMgr.getPrivacy();

  let profileInitialTab = $state<'overview' | 'friends' | 'top'>('overview');
  let profileInitialFriendId = $state<string | null>(null);

  function openFriendsTab() {
    profileInitialTab = 'friends';
    profileInitialFriendId = null;
    goTab('profile');
  }

  function openFriendProfile(userId: string) {
    profileInitialTab = 'friends';
    profileInitialFriendId = userId;
    goTab('profile');
  }

  function playFriendTrack(item: FriendActivityItem) {
    if (!item.trackId || !item.title || !item.artist) return;
    const src = (item.source || 'yandex') as Track['source'];
    if (src === 'local' || !enabledSources.includes(src)) return;
    const status = sources.find((s) => s.source === src);
    if (src === 'yandex' && status && !status.auth?.connected) {
      settingsInitialTab = 'account';
      goTab('settings');
      return;
    }
    const track: Track = {
      id: item.trackId,
      title: item.title,
      artist: item.artist,
      album: '',
      duration: 0,
      source: src,
      artwork: item.artwork || '',
      genre: null,
      releaseYear: null,
      playbackUrl: null,
      externalUrl: '',
      audioQuality: null,
      rating: null,
      accentColor: '#ffb1a3',
      explicit: false,
    };
    void handlePlayTrack(track, [track], `Слушает ${item.username}`);
  }

  let lastActivityTrackId = '';
  let lastActivityPlaying = false;
  $effect(() => {
    const tr = player.current_track;
    const playing = Boolean(player.is_playing && tr);
    const tid = tr?.id ?? '';
    if (tid === lastActivityTrackId && playing === lastActivityPlaying) return;
    const reason =
      !tr
        ? 'stop'
        : tid !== lastActivityTrackId
          ? isNaturalEndTransition
            ? 'automix_handoff'
            : 'track_change'
          : playing
            ? 'resume'
            : 'pause';
    lastActivityTrackId = tid;
    lastActivityPlaying = playing;
    void friendsActivityMgr.notifyPlaybackEvent({
      reason,
      track: tr,
      isPlaying: playing,
    });
  });

  $effect(() => {
    void friendsActivityMgr.setSession(sbSession);
  });
  let availableUpdateVersion = $state<string | null>(null);
  let availableUpdateNotes = $state<string>('');
  let availableUpdateDate = $state<string | null>(null);
  let updateChangelogLang = $state<ChangelogLang>(detectDefaultUiLang());
  const parsedUpdateNotes = $derived(
    parseChangelogForLang(
      availableUpdateNotes,
      updateChangelogLang,
      updateChangelogLang === 'en'
        ? ['Stability, performance improvements, and bug fixes.']
        : ['Улучшения стабильности, производительности и исправления ошибок.']
    )
  );
  let showUpdateModal = $state(false);
  let showWhatsNewModal = $state(false);
  let whatsNewVersion = $state('0.1.10');
  let whatsNewNotes = $state('');
  let whatsNewDate = $state<string | null>(null);
  let installingOta = $state(false);
  let updateDownloadPct = $state<number | null>(null);
  let updateInstallError = $state('');

  async function installTopbarUpdate() {
    if (installingOta) return;
    installingOta = true;
    updateInstallError = '';
    updateDownloadPct = null;
    let unlistenProgress: (() => void) | null = null;
    try {
      const { relaunch } = await import('@tauri-apps/plugin-process');
      const { listen } = await import('@tauri-apps/api/event');
      const beta = api.isBetaUpdatesEnabled(sbProfile?.is_beta);
      try {
        localStorage.setItem(
          'flowly_pending_changelog',
          JSON.stringify({
            version: availableUpdateVersion,
            notes: availableUpdateNotes.trim(),
            date: availableUpdateDate ?? null,
          })
        );
      } catch {
        // ignore
      }
      updateDownloadPct = 0;
      unlistenProgress = await listen<number>('ota-progress', (ev) => {
        updateDownloadPct = ev.payload;
      });
      const installed = await api.installOtaUpdate(beta);
      if (installed) {
        updateDownloadPct = 100;
        await relaunch();
      } else {
        installingOta = false;
        showUpdateModal = false;
      }
    } catch (e) {
      updateInstallError = String(e);
      installingOta = false;
    } finally {
      unlistenProgress?.();
    }
  }
  let isOffline = $state(typeof navigator !== 'undefined' ? !navigator.onLine : false);
  let likedIds = $state<Set<string>>(new Set());
  let activeArtist = $state<string | null>(null);
  let activeAlbumTarget = $state<{ artist: string; albumTitle: string } | null>(null);
  let sbSession = $state<SupabaseSession | null>(null);
  let sbProfile = $state<FlowlyProfile | null>(sb.getCachedProfile());
  let showAccountModal = $state(false);
  let cloudStatsState = $state<CloudListeningStats | null>(null);
  let cloudSyncStatus = $state<CloudSyncStatus>('idle');
  let cloudPendingCount = $state(0);
  let cloudPendingSeconds = $state(0);
  let cloudPendingDaySeconds = $state(0);
  let cloudPendingWeekSeconds = $state(0);
  let cloudPendingMonthSeconds = $state(0);
  const flowlyDeviceId = getOrCreateDeviceId();
  let activeCloudSync: CloudStatsSync | null = null;

  function refreshCloudSyncReactive() {
    if (!activeCloudSync) {
      cloudStatsState = null;
      cloudSyncStatus = 'idle';
      cloudPendingCount = 0;
      cloudPendingSeconds = 0;
      cloudPendingDaySeconds = 0;
      cloudPendingWeekSeconds = 0;
      cloudPendingMonthSeconds = 0;
      return;
    }
    const tz = -new Date().getTimezoneOffset();
    const b = activeCloudSync.getPendingBreakdown(tz);
    cloudStatsState = activeCloudSync.getCachedStats();
    cloudSyncStatus = activeCloudSync.getStatus();
    cloudPendingCount = activeCloudSync.getPendingCount();
    cloudPendingSeconds = b.totalPending;
    cloudPendingDaySeconds = b.dayPending;
    cloudPendingWeekSeconds = b.weekPending;
    cloudPendingMonthSeconds = b.monthPending;
  }

  const listeningTracker = new ListeningTracker({
    deviceId: flowlyDeviceId,
    onSegmentReady: (ev) => {
      activeCloudSync?.enqueue(ev);
    },
    onLocalRecordReady: (tr, creditedSec) => {
      api.recordListen(tr, creditedSec).catch(() => {});
    },
  });

  $effect(() => {
    const uid = sbSession?.user?.id ?? '';
    if (!uid) {
      activeCloudSync = null;
      refreshCloudSyncReactive();
      return;
    }
    const sync = new CloudStatsSync({
      userId: uid,
      deviceId: flowlyDeviceId,
      transport: sb.createSupabaseStatsTransport(() => sbSession),
      onStateChange: refreshCloudSyncReactive,
    });
    activeCloudSync = sync;
    refreshCloudSyncReactive();

    // Safe one-time legacy migration preserving existing 238h+ baseline
    // Snapshot legacy baseline once before new Phase 5.2 plays can be added to RecapStore
    void (async () => {
      try {
        const snapKey = `flowly_legacy_snapshot_v1:${uid}`;
        let legacySec = 0;
        let legacyPlays = 0;
        const savedSnap = typeof localStorage !== 'undefined' ? localStorage.getItem(snapKey) : null;
        if (savedSnap) {
          const parsed = JSON.parse(savedSnap);
          legacySec = Number(parsed?.legacySec ?? 0) || 0;
          legacyPlays = Number(parsed?.legacyPlays ?? 0) || 0;
        } else {
          const [recap, liked] = await Promise.all([
            api.getListeningRecap('all').catch(() => null),
            api.getLibrarySection('likedSongs', null).catch(() => []),
          ]);
          const col = computeCollectionStats(liked);
          legacySec = (recap?.totalSec ?? 0) + col.collectionMinutes * 60;
          legacyPlays = (recap?.totalPlays ?? 0) + col.likedCount;
          if (typeof localStorage !== 'undefined') {
            localStorage.setItem(snapKey, JSON.stringify({ legacySec, legacyPlays }));
          }
        }
        await sync.ensureLegacyMigration(legacySec, legacyPlays);
        await sync.flushNow();
        await sync.refreshStats(-new Date().getTimezoneOffset());
      } catch {
        // Non-blocking
      }
    })();

    // Batch flush every 5 minutes (no per-second polling)
    const batchTimer = setInterval(() => {
      void sync.flushNow();
    }, 5 * 60 * 1000);

    const onOnline = () => {
      void sync.flushNow({ force: true });
    };
    const onBeforeUnload = () => {
      listeningTracker.flush();
      void sync.flushNow({ force: true });
    };
    window.addEventListener('online', onOnline);
    window.addEventListener('beforeunload', onBeforeUnload);

    return () => {
      clearInterval(batchTimer);
      window.removeEventListener('online', onOnline);
      window.removeEventListener('beforeunload', onBeforeUnload);
    };
  });
  let railExpanded = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_rail_expanded') === '1'
  );
  function toggleRail() {
    railExpanded = !railExpanded;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_rail_expanded', railExpanded ? '1' : '0');
    }
  }
  let showOnboarding = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_onboarding_done') !== '1'
  );
  let mixConfig = $state<MixConfig>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_mix_config') : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          const preset = normalizeMixPreset(parsed?.preset ?? 'auto');
          const curve = parsed?.curve === 's-curve' || parsed?.curve === 'linear' || parsed?.curve === 'equal-power' ? parsed.curve : 'equal-power';
          const durationSec = typeof parsed?.durationSec === 'number' ? Math.max(1, Math.min(12, parsed.durationSec)) : 6;
          return { enabled: parsed?.enabled !== false, preset, curve, durationSec };
        }
      } catch {
        // ignore
      }
      return { enabled: true, preset: 'auto', curve: 'equal-power', durationSec: 6 };
    })()
  );

  let lastTrackForMix: Track | null = null;
  let deckCleanupTimers: Record<'A' | 'B', ReturnType<typeof setTimeout> | null> = { A: null, B: null };
  let deckFadeInCleanups: Record<'A' | 'B', (() => void) | null> = { A: null, B: null };

  function clearDeckTimers(deck: 'A' | 'B') {
    if (deckCleanupTimers[deck]) {
      clearTimeout(deckCleanupTimers[deck]!);
      deckCleanupTimers[deck] = null;
    }
    if (deckFadeInCleanups[deck]) {
      deckFadeInCleanups[deck]!();
      deckFadeInCleanups[deck] = null;
    }
  }

  function setMusicDucking(ducked: boolean, factor = 0.26) {
    const targetVol = (ducked ? factor : 1.0) * toAudioVolume(player.volume);
    const cur = getActiveAudio();
    if (cur) cur.volume = Math.max(0, Math.min(1, targetVol));
  }

  function toAudioVolume(pct: number): number {
    const norm = Math.max(0, Math.min(1, pct / 100));
    return Math.pow(norm, 2.0);
  }

  function normalizeMixPreset(p: string): 'auto' | 'fade' {
    return p === 'auto' ? 'auto' : 'fade'; // два режима; прочее мигрирует в Кроссфейд
  }

  function updateMixConfig(next: MixConfig) {
    const normalized = { ...next, preset: normalizeMixPreset(next.preset) };
    mixConfig = normalized;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_mix_config', JSON.stringify(next));
    }
    if (!normalized.enabled) {
      clearHybridTriggerTimer('mode_change');
      clearHybridPrerenderState();
      hybridPlanSlots = {
        ...cancelPendingTransition(hybridPlanSlots, 'mode_change'),
        executingPlan: null,
        planPhase: 'idle',
      };
      pendingHybridPlan = null;
      if (audioEngineBackend === 'native') {
        const wasActive =
          nativeTransitionPhase === 'Scheduled' ||
          nativeTransitionPhase === 'Mixing' ||
          Boolean(nativeArmedFromTrackId);
        clearNativeArmedTransition();
        if (wasActive) {
          void api.nativeAudioCancelTransition();
        }
      }
      resetVisualTransition();
    }
  }

  let activeDjPreset = $state<MixPreset>('auto');

  let waveActive = $state(false);
  // Откуда запустили текущее воспроизведение: тренды/поиск/плейлист/артист…
  // Явные запуски перезаписывают, волна/комната перекрываются в метке
  let playSource = $state<string | null>(null);
  // Одноразовый флаг: сик на восстановленную позицию разрешён только для
  // ПЕРВОЙ загрузки деки после старта приложения (рестарт сессии).
  // Без него переход applyStatePreservingPosition (копирует позицию старого
  // трека в новый state) заставлял новый трек стартовать с хвоста старого
  let resumeSeekArmed = false;
  let waveTracks = $state<Track[]>([]);
  let waveConfig = $state<WaveConfig>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_wave_config') : null;
        if (raw) return JSON.parse(raw);
      } catch {
        // ignore
      }
      return { sourceFilter: null, mood: 'mix' };
    })()
  );

  function updateWaveConfig(next: WaveConfig) {
    waveConfig = next;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_wave_config', JSON.stringify(next));
    }
  }

  let effectsSaveTimer: ReturnType<typeof setTimeout> | null = null;

  const DEVICE_EQ_KEY = 'flowly_device_eq_profiles';

  function getCurrentOutputDeviceKey(): string {
    if (typeof localStorage === 'undefined') return 'default';
    return localStorage.getItem('flowly_audio_output_id') || 'default';
  }

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onDevChanged = (ev: Event) => {
      const nextDev = (ev as CustomEvent<string>).detail || 'default';
      refreshActiveAutoEqForDevice(nextDev);
      try {
        const raw = localStorage.getItem(DEVICE_EQ_KEY);
        const map = raw ? (JSON.parse(raw) as Record<string, { preset: string; bands: number[]; eq_enabled: boolean }>) : {};
        const saved = map[nextDev];
        if (saved) {
          void saveEffects({
            ...effects,
            preset: saved.preset,
            bands: saved.bands,
            eq_enabled: saved.eq_enabled,
          });
        } else {
          audioEngine.applyEffects(effects);
          syncNativeEffects(effects);
        }
      } catch {
        // ignore
      }
    };
    window.addEventListener('flowly:output-device-changed', onDevChanged);
    return () => window.removeEventListener('flowly:output-device-changed', onDevChanged);
  });

  async function saveEffects(next: AudioEffectsConfig) {
    if (typeof localStorage !== 'undefined') {
      try {
        const dev = getCurrentOutputDeviceKey();
        const raw = localStorage.getItem(DEVICE_EQ_KEY);
        const map = raw ? (JSON.parse(raw) as Record<string, { preset: string; bands: number[]; eq_enabled: boolean }>) : {};
        map[dev] = { preset: next.preset, bands: next.bands, eq_enabled: next.eq_enabled };
        localStorage.setItem(DEVICE_EQ_KEY, JSON.stringify(map));
        localStorage.setItem('flowly_effects', JSON.stringify(next));
      } catch {
        // ignore storage errors
      }
    }
    effects = next;
    audioEngine.applyEffects(next);
    syncNativeEffects(next);
    if (effectsSaveTimer) clearTimeout(effectsSaveTimer);
    effectsSaveTimer = setTimeout(async () => {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('flowly_effects', JSON.stringify(next));
      }
      try {
        await api.updateAudioEffects(next);
      } catch {
        // ignore transient ipc errors during rapid drag
      }
    }, 150);
  }

  // Авто: выбирает эффект и длительность перехода по темпу и тональности
  // (вся палитра: Beatmatch / Rise / Muffle; момент — старт на бите уходящего)
  $effect(() => {
    // Хост рассылает состояние при локальных изменениях (трек/пауза);
    // позиция уезжает heartbeat-пульсом раз в RESEND_MS
    const trackId = player.current_track?.id;
    const isPlaying = player.is_playing;
    void trackId;
    void isPlaying;
    jam.schedulePush();
  });

  // Авто-планировщик переходов: логика вынесена в src/lib/transitionPlanner.ts

  function effectiveCrossfadeSec(nextTrack?: Track | null): number {
    if (!mixConfig.enabled) return 0;
    const base = Math.max(1, Math.min(12, mixConfig.durationSec));
    if (mixConfig.preset === 'auto' && player.current_track && nextTrack) {
      // Бросок здесь убивал $effect загрузки дек (тишина после автоперехода):
      // любой сбой гармонического расчёта откатывает к базовому кроссфейду
      try {
        return getHarmonicCrossfadeSec(player.current_track, nextTrack, base, true);
      } catch (e) {
        console.error('[xf] ошибка гармонического кроссфейда:', e);
        return base;
      }
    }
    return base;
  }
  let layoutStyle = $state<LayoutStyle>(
    (() => {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_layout_style') : null;
      if (raw === 'studio-split') return 'tv-mode';
      if (raw === 'wave-dock' || raw === 'editorial') return 'modern-analog';
      return (raw as LayoutStyle | null) || 'modern-analog';
    })()
  );
  const BG_MODES: BackgroundMode[] = ['ambient', 'vibe', 'graphite', 'dynamic-lyrics'];
  let bgMode = $state<BackgroundMode>(
    (() => {
      const raw = typeof localStorage !== 'undefined' ? (localStorage.getItem('ma_bg_mode') as BackgroundMode | null) : null;
      return raw && BG_MODES.includes(raw) ? raw : 'ambient';
    })()
  );
  // Полный (нередуцированный) фон — только на вкладке плеера; на остальных — дымка
  let bgFullView = $derived(activeTab === 'details' && !activeArtist);
  let activeCssThemeId = $state<string>(
    (typeof localStorage !== 'undefined' && localStorage.getItem('flowly_css_theme_id')) || 'default'
  );
  let customThemeCss = $state<string>(
    (typeof localStorage !== 'undefined' && localStorage.getItem('flowly_custom_css')) || ''
  );

  function applyCssTheme(id: string, css: string) {
    activeCssThemeId = id;
    customThemeCss = css;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_css_theme_id', id);
      localStorage.setItem('flowly_custom_css', css);
    }
  }

  $effect(() => {
    if (typeof document === 'undefined') return;
    const savedScale = Number(localStorage.getItem('flowly_ui_scale') || '1');
    if (Number.isFinite(savedScale) && savedScale >= 0.8 && savedScale <= 1.3) {
      document.documentElement.style.zoom = String(savedScale);
    }
    if (localStorage.getItem('flowly_ui_font')) {
      localStorage.removeItem('flowly_ui_font');
    }
    document.documentElement.style.removeProperty('--ui-font');
    let styleEl = document.getElementById('flowly-custom-theme') as HTMLStyleElement | null;
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.id = 'flowly-custom-theme';
      document.head.appendChild(styleEl);
    }
    styleEl.textContent = customThemeCss;
  });

  const layoutOptions: { id: LayoutStyle; label: string; desc: string }[] = [
    { id: 'modern-analog', label: 'Студия', desc: 'Чистая 3-колоночная сцена без лишних панелей' },
    { id: 'tv-mode', label: 'Кинозал', desc: 'Широкоформатный режим для монитора и ТВ' },
  ];

  function selectLayoutStyle(style: LayoutStyle) {
    layoutStyle = style;
    showToolsMenu = false;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_layout_style', style);
    }
  }
  let palette = $state<CoverPalette>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_last_palette') : null;
        if (raw) {
          const parsed = JSON.parse(raw);
          if (parsed?.primary && parsed?.secondary && parsed?.tertiary) {
            return {
              primary: parsed.primary,
              secondary: parsed.secondary,
              tertiary: parsed.tertiary,
              quaternary: parsed.quaternary ?? '#ec4899',
              quinary: parsed.quinary ?? '#10b981',
            };
          }
        }
      } catch {
        // ignore
      }
      return {
        primary: '#ff3b5c',
        secondary: '#6366f1',
        tertiary: '#0ea5e9',
        quaternary: '#ec4899',
        quinary: '#10b981',
      };
    })()
  );

  const DEFAULT_CUSTOM_BG: CustomBgConfig = {
    blurPx: 0,
    dimPct: 45,
    motion: true,
    detailsOnly: false,
    accentFromBg: false,
  };

  let customBgPath = $state<string | null>(null);
  let customBgVer = $state(0);
  let customBgConfig = $state<CustomBgConfig>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_custom_bg_cfg') : null;
        if (raw) return { ...DEFAULT_CUSTOM_BG, ...(JSON.parse(raw) as Partial<CustomBgConfig>) };
      } catch {
        // ignore
      }
      return { ...DEFAULT_CUSTOM_BG };
    })()
  );

  const customBgUrl = $derived(
    customBgPath && audioProxyPort > 0
      ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(customBgPath)}&v=${customBgVer}`
      : null
  );

  let customBgAccent = $state<string | null>(null);
  $effect(() => {
    const url = bgMode === 'custom-image' && customBgConfig.accentFromBg ? customBgUrl : null;
    if (!url) {
      customBgAccent = null;
      return;
    }
    let cancelled = false;
    void extractCoverAccent(url).then((hex) => {
      if (!cancelled) customBgAccent = hex;
    });
    return () => {
      cancelled = true;
    };
  });

  function updateCustomBgConfig(next: CustomBgConfig) {
    customBgConfig = next;
    try {
      localStorage.setItem('flowly_custom_bg_cfg', JSON.stringify(next));
    } catch {
      // ignore
    }
  }

  async function handlePickCustomBg() {
    const p = await api.pickCustomBackground();
    if (p) {
      customBgPath = p;
      customBgVer += 1;
      selectBgMode('custom-image');
    }
  }

  async function handleDropCustomBg(file: File) {
    const buf = new Uint8Array(await file.arrayBuffer());
    const ext = file.name.split('.').pop() || 'png';
    const p = await api.saveCustomBackgroundBytes(ext, Array.from(buf));
    if (p) {
      customBgPath = p;
      customBgVer += 1;
      selectBgMode('custom-image');
    }
  }

  async function handleClearCustomBg() {
    await api.clearCustomBackground();
    customBgPath = null;
    customBgVer += 1;
    if (bgMode === 'custom-image') selectBgMode('ambient');
  }

  const bgOptions: { id: BackgroundMode; label: string; desc: string }[] = [
    { id: 'vibe', label: 'Живой Вайб', desc: 'Пятно волны и мягкая обложка на фоне' },
    { id: 'ambient', label: 'Ambient Light', desc: 'Мягкое свечение из цветов обложки' },
    { id: 'dynamic-lyrics', label: 'Живая типографика', desc: 'Крупный текст песни на фоне' },
    { id: 'graphite', label: 'Чистый графит', desc: 'Минимализм без лишних эффектов' },
    { id: 'custom-image', label: 'Свой фон', desc: 'Твоя картинка или GIF' },
  ];

  function selectBgMode(mode: BackgroundMode) {
    const prevBg = bgMode;
    bgMode = mode;
    if (mode === 'dynamic-lyrics') {
      focusMode = true;
    } else if (prevBg === 'dynamic-lyrics') {
      focusMode = false;
    }
    showToolsMenu = false;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('ma_bg_mode', mode);
    }
  }

  let ecoMode = $state(false);
  let ramSaverEnabled = $state<boolean>(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_ram_saver') === 'true'
  );

  function updateRamSaver(next: boolean) {
    ramSaverEnabled = next;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_ram_saver', next ? 'true' : 'false');
    }
  }
  let currentActivityLabel = $state('');
  let activityConfig = $state<ActivityConfig>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_activity_config') : null;
        if (raw) return JSON.parse(raw);
      } catch {
        // ignore
      }
      return {
        enabled: false,
        codingPlaylistId: '',
        codingEqPreset: 'Lo-Fi',
        codingEco: true,
        gamingEqPreset: 'Gaming',
        gamingEco: true,
        videoAutoPause: true,
        videoAutoResume: true,
        customGames: '',
      };
    })()
  );

  function updateActivityConfig(next: ActivityConfig) {
    activityConfig = next;
    if (!next.enabled) {
      ecoMode = false;
    }
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_activity_config', JSON.stringify(next));
    }
  }

  const EQ_PRESET_BANDS: Record<string, number[]> = {
    Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    'Bass Boost': [7.5, 6.5, 5.0, 2.5, 0.5, 0, 0.5, 1.5, 2.0, 2.0],
    Electronic: [5.5, 4.5, 2.0, 0, -1.5, 1.5, 3.0, 4.5, 5.5, 6.0],
    'Lo-Fi': [4.0, 3.5, 2.0, 1.0, 0.5, -1.0, -2.5, -4.0, -5.5, -6.5],
    Gaming: [2.5, 3.0, 0.5, -2.0, -1.5, 1.0, 3.5, 4.5, 3.0, 1.5],
    'Late Night': [3.0, 2.0, 0.5, -1.0, -1.0, 0, 1.0, 1.5, 0.5, -1.0],
  };

  let activeActCategory: ActivityCategory = 'other';
  let pendingActCategory: ActivityCategory = 'other';
  let pendingActCount = 0;
  let pausedByDetector = false;
  let savedEqBeforeActivity: AudioEffectsConfig | null = null;

  async function applyActivityCategory(cat: ActivityCategory) {
    const prev = activeActCategory;
    activeActCategory = cat;

    // Умная пауза и авто-возобновление при просмотре видео
    if (cat === 'video' && activityConfig.videoAutoPause) {
      if (player.is_playing) {
        pausedByDetector = true;
        applyStatePreservingPosition(await api.togglePlayback());
      }
    } else if (prev === 'video' && cat !== 'video' && activityConfig.videoAutoResume && pausedByDetector) {
      pausedByDetector = false;
      if (!player.is_playing) {
        applyStatePreservingPosition(await api.togglePlayback());
      }
    }

    // Eco-режим GPU
    const wantEco =
      (cat === 'coding' && activityConfig.codingEco) ||
      (cat === 'gaming' && activityConfig.gamingEco);
    ecoMode = wantEco;

    // Эквалайзер пресеты
    const targetPreset =
      cat === 'gaming'
        ? activityConfig.gamingEqPreset
        : cat === 'coding'
          ? activityConfig.codingEqPreset
          : '';
    if (targetPreset && EQ_PRESET_BANDS[targetPreset]) {
      if (!savedEqBeforeActivity) {
        savedEqBeforeActivity = { ...effects, bands: [...effects.bands] };
      }
      await saveEffects({
        ...effects,
        eq_enabled: true,
        preset: targetPreset,
        bands: [...EQ_PRESET_BANDS[targetPreset]],
      });
    } else if (savedEqBeforeActivity && cat !== 'coding' && cat !== 'gaming') {
      const restore = savedEqBeforeActivity;
      savedEqBeforeActivity = null;
      await saveEffects(restore);
    }

    // Плейлист для кодинга
    if (cat === 'coding' && activityConfig.codingPlaylistId) {
      const pl = playlists.find((p) => p.id === activityConfig.codingPlaylistId);
      if (pl && pl.tracks.length > 0) {
        const curInPl = player.current_track && pl.tracks.some((t) => t.id === player.current_track?.id);
        if (!curInPl) {
          await handlePlayTrack(pl.tracks[0], pl.tracks);
        }
      }
    }
  }



  // Unified dynamic palette is driven by effectivePalette / extractCoverPalette

  const effectivePalette = $derived(
    visualTransition.active && visualTransition.toPalette
      ? lerpCoverPalette(palette, visualTransition.toPalette, visualTransition.progress)
      : palette
  );

  const rawAccentColor = $derived(
    bgMode === 'custom-image' && customBgConfig.accentFromBg && customBgAccent
      ? customBgAccent
      : effectivePalette.primary || player.current_track?.accentColor || '#ffb1a3'
  );
  const accentColor = $derived(normalizeAccentHex(rawAccentColor));
  const onAccentColor = $derived(getOnAccentColor(accentColor));
  const accentTextColor = $derived(getAccentTextColor(accentColor));
  let shellPalette = $state(untrack(() => palette));
  let shellAccent = $state('#ffb1a3');
  let shellOnAccent = $state('#181316');
  let shellAccentText = $state('#ffd2c9');
  let lastRootAccent = '';
  let lastRootAccentUpdateAt = 0;
  $effect(() => {
    if (typeof document === 'undefined') return;
    const nextAccent = accentColor;
    const nextOn = onAccentColor;
    const nextText = accentTextColor;
    const nextPal = effectivePalette;
    if (nextAccent === lastRootAccent && !visualTransition.active) return;
    const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
    // During active visual transitions, throttle :root & .shell CSS var updates to ~12fps to avoid 60fps full-DOM style recalcs
    if (visualTransition.active && visualTransition.progress > 0.02 && visualTransition.progress < 0.98 && now - lastRootAccentUpdateAt < 80) {
      return;
    }
    lastRootAccent = nextAccent;
    lastRootAccentUpdateAt = now;
    shellPalette = nextPal;
    shellAccent = nextAccent;
    shellOnAccent = nextOn;
    shellAccentText = nextText;
    const rootStyle = document.documentElement.style;
    rootStyle.setProperty('--accent', nextAccent);
    rootStyle.setProperty('--on-accent', nextOn);
    rootStyle.setProperty('--accent-text', nextText);
  });
  const authStatuses = $derived(sources.map((s) => s.auth));
  const anyEnabledServiceConnected = $derived(
    sources.some((s) => enabledSources.includes(s.source) && s.auth.connected),
  );
  const localPlaylists = $derived(playlists.filter((p) => p.isLocal));
  const showCompactTbPlayer = $derived(
    (activeTab !== 'details' || !!activeArtist || (bgMode === 'dynamic-lyrics' && focusMode && !activeArtist)) &&
      !!player.current_track
  );

  let cloudHydrating = false;
  let cloudSyncTimer: ReturnType<typeof setTimeout> | null = null;

  function buildCloudSettingsPayload(): sb.CloudAccountSettings {
    return {
      layoutStyle,
      bgMode,
      activeCssThemeId,
      customThemeCss,
      ramSaverEnabled,
      effects,
      mixConfig,
      activityConfig,
      waveConfig,
      enabledSources,
    };
  }

  async function applyCloudSettings(data: sb.CloudAccountSettings | null) {
    if (!data) return;
    cloudHydrating = true;
    try {
      if (data.layoutStyle) selectLayoutStyle(data.layoutStyle as LayoutStyle);
      if (data.bgMode) selectBgMode(data.bgMode as BackgroundMode);
      if (typeof data.customThemeCss === 'string') {
        applyCssTheme(data.activeCssThemeId || 'default', data.customThemeCss);
      }
      if (typeof data.ramSaverEnabled === 'boolean') {
        updateRamSaver(data.ramSaverEnabled);
      }
      if (data.effects && typeof data.effects === 'object') {
        await saveEffects(data.effects as AudioEffectsConfig);
      }
      if (data.mixConfig && typeof data.mixConfig === 'object') {
        updateMixConfig(data.mixConfig as MixConfig);
      }
      if (data.activityConfig && typeof data.activityConfig === 'object') {
        updateActivityConfig(data.activityConfig as ActivityConfig);
      }
      if (data.waveConfig && typeof data.waveConfig === 'object') {
        updateWaveConfig(data.waveConfig as WaveConfig);
      }
      if (Array.isArray(data.enabledSources) && data.enabledSources.length > 0) {
        updateEnabledSources(data.enabledSources as import('./lib/types').SourceKind[]);
      }
    } finally {
      setTimeout(() => {
        cloudHydrating = false;
      }, 500);
    }
  }

  $effect(() => {
    const sess = sbSession;
    void layoutStyle;
    void bgMode;
    void activeCssThemeId;
    void customThemeCss;
    void ramSaverEnabled;
    void effects;
    void mixConfig;
    void activityConfig;
    void waveConfig;
    void enabledSources;

    if (!sess || cloudHydrating) return;
    if (cloudSyncTimer) clearTimeout(cloudSyncTimer);
    cloudSyncTimer = setTimeout(() => {
      sb.saveCloudSettings(sess, buildCloudSettingsPayload()).catch(() => {});
    }, 2000);
  });

  $effect(() => {
    const tr = player.current_track;
    const playing = player.is_playing;
    if (!tr) {
      api.updateSmtcState({
        title: '',
        artist: '',
        album: '',
        coverUrl: null,
        durationSec: 0,
        playing: false,
        positionSec: 0,
      });
      if (typeof navigator !== 'undefined' && 'mediaSession' in navigator) {
        try {
          navigator.mediaSession.metadata = null;
          navigator.mediaSession.playbackState = 'none';
        } catch {
          // ignore
        }
      }
      return;
    }
    const formattedTitle = formatTrackTitle(tr);
    const posSec = untrack(() => player.position_sec || 0);
    api.updateSmtcState({
      title: formattedTitle,
      artist: tr.artist,
      album: tr.album || 'Flowly',
      coverUrl: tr.artwork?.startsWith('http') ? tr.artwork : null,
      durationSec: tr.duration || 0,
      playing,
      positionSec: posSec,
    });
    if (typeof navigator !== 'undefined' && 'mediaSession' in navigator) {
      try {
        navigator.mediaSession.metadata = new MediaMetadata({
          title: formattedTitle,
          artist: tr.artist,
          album: tr.album || 'Flowly',
          artwork: tr.artwork ? [{ src: tr.artwork, sizes: '512x512', type: 'image/jpeg' }] : [],
        });
        navigator.mediaSession.playbackState = playing ? 'playing' : 'paused';
      } catch {
        // ignore
      }
    }
  });

  let mountDisposed = false;
  let unlistenWebRemote: (() => void) | null = null;
  let mountStallWatchdog: ReturnType<typeof setInterval> | null = null;
  let mountAnalyzeTimer: ReturnType<typeof setInterval> | null = null;
  let mountActTimer: ReturnType<typeof setInterval> | null = null;
  let mountJwtTimer: ReturnType<typeof setInterval> | null = null;
  let mountOnVisibilityChange: (() => void) | null = null;
  let mountOnOnline: (() => void) | null = null;
  let mountOnOffline: (() => void) | null = null;
  let mountOnCollectionPalette: ((e: Event) => void) | null = null;

  onDestroy(() => {
    mountDisposed = true;
    unlistenWebRemote?.();
    unlistenWebRemote = null;
    if (mountStallWatchdog) clearInterval(mountStallWatchdog);
    if (mountAnalyzeTimer) clearInterval(mountAnalyzeTimer);
    if (mountActTimer) clearInterval(mountActTimer);
    if (mountJwtTimer) clearInterval(mountJwtTimer);
    if (mountOnVisibilityChange) document.removeEventListener('visibilitychange', mountOnVisibilityChange);
    if (mountOnOnline) window.removeEventListener('online', mountOnOnline);
    if (mountOnOffline) window.removeEventListener('offline', mountOnOffline);
    if (mountOnCollectionPalette) window.removeEventListener('flowly:collection-palette', mountOnCollectionPalette);
    friendsActivityMgr.dispose();
  });

  onMount(async () => {
    mountOnCollectionPalette = (e: Event) => {
      const detail = (e as CustomEvent<{ source?: string; color?: string | null; color2?: string | null; color3?: string | null }>).detail;
      if (detail?.color) {
        collectionAmbient = detail.color;
        collectionAmbient2 = detail.color2 ?? null;
        collectionAmbient3 = detail.color3 ?? null;
        collectionAmbientSource = detail.source ?? null;
      } else if (!detail?.source || collectionAmbientSource === detail.source) {
        collectionAmbient = null;
        collectionAmbient2 = null;
        collectionAmbient3 = null;
        collectionAmbientSource = null;
      }
    };
    window.addEventListener('flowly:collection-palette', mountOnCollectionPalette);
    if (api.isTauri()) {
      getCurrentWindow().show().catch(() => {});
      void listen<{ cmd: string; val: number }>('web-remote-cmd', ({ payload }) => {
        if (!payload) return;
        const { cmd, val } = payload;
        if (cmd === 'toggle') void handleToggle();
        else if (cmd === 'next') void handleNext(true);
        else if (cmd === 'prev') void handlePrev();
        else if (cmd === 'seek') void handleSeekVal(val);
        else if (cmd === 'volume') void handleVolumeVal(val);
        else if (cmd === 'like' && player.current_track) void handleToggleLike(player.current_track);
        else if (cmd === 'wave') void handleStartWave(null);
        else if (cmd === 'playIndex') {
          const t = player.queue[Math.floor(val)];
          if (t) void handlePlayTrack(t, player.queue, 'С телефона');
        }
      }).then((fn) => {
        if (mountDisposed) fn();
        else unlistenWebRemote = fn;
      });
    }

    // Сторож дек: «играющий» плеер без продвижения позиции — зависшая загрузка
    // (умерший поток прокси, протухший подписанный URL). Восстанавливаем деку.
    const stallWatchdog = setInterval(() => {
      if (audioEngineBackend === 'native') {
        stallWatchLastTime = -1;
        stallWatchFrozenTicks = 0;
        stallPausedTicks = 0;
        return;
      }
      const cur = getActiveAudio();
      const tr = player.current_track;
      if (!cur || !tr?.playbackUrl || !player.is_playing || advanceInFlight) {
        stallWatchLastTime = -1;
        stallWatchFrozenTicks = 0;
        stallPausedTicks = 0;
        return;
      }
      // Дыра 3: AudioContext suspended — элемент «играет», звука нет
      void audioEngine.resume();

      // Дыра 1: UI «играет», а дека на паузе (play() отклонён, загрузка умерла) —
      // по замороженной позиции такое не поймать, она и так стоит
      if (cur.paused) {
        stallPausedTicks += 1;
        if (stallPausedTicks >= 2) {
          stallPausedTicks = 0;
          void handleDeckStall(activeDeck, 'deck-paused-while-playing');
        }
        stallWatchLastTime = -1;
        return;
      }
      stallPausedTicks = 0;

      const t = cur.currentTime;
      if (stallWatchLastTime >= 0 && Math.abs(t - stallWatchLastTime) < 0.04) {
        stallWatchFrozenTicks += 1;
        const buffering = cur.readyState < 3;
        const limit = buffering ? 8 : 3;
        if (stallWatchFrozenTicks >= limit) {
          stallWatchFrozenTicks = 0;
          void handleDeckStall(activeDeck, buffering ? 'stalled-buffering' : 'frozen-position');
        }
      } else {
        stallWatchFrozenTicks = 0;
      }
      stallWatchLastTime = t;
    }, 1500);

    // Живой анализ BPM/тональности из FFT тракта + автосон AudioContext на паузе
    let pausedTicks = 0;
    const analyzeTimer = setInterval(() => {
      const tr = player.current_track;
      if (!tr || !player.is_playing || advanceInFlight) {
        if (audioBeatEnergy > 0.01) audioBeatEnergy = audioBeatEnergy * 0.65;
        else if (audioBeatEnergy !== 0) audioBeatEnergy = 0;
        if (!player.is_playing && !advanceInFlight && !audioEngine.hasActiveExtraAudio()) {
          pausedTicks += 1;
          if (pausedTicks === 10) void audioEngine.suspend();
        } else {
          pausedTicks = 0;
        }
        return;
      }
      pausedTicks = 0;
      if (audioEngineBackend === 'native') {
        if (audioBeatEnergy !== 0) audioBeatEnergy = 0;
        return;
      }
      const needVisualBeat = !document.hidden && !ecoMode && !ramSaverEnabled && bgMode !== 'graphite';
      if (!needVisualBeat && ramSaverEnabled) return;

      const freq = audioEngine.getFrequencyData();
      const rate = audioEngine.sampleRateHz;
      if (freq && rate) {
        if (needVisualBeat) {
          const bins = Math.min(8, freq.length);
          if (bins > 0) {
            let sum = 0;
            for (let i = 0; i < bins; i++) sum += freq[i];
            const raw = sum / (bins * 255);
            audioBeatEnergy = audioBeatEnergy * 0.45 + raw * 0.55;
          }
        } else if (audioBeatEnergy !== 0) {
          audioBeatEnergy = 0;
        }
        if (!ramSaverEnabled) {
          try {
            liveAnalyzer.feed(tr, freq, rate);
          } catch {
            // анализ не критичен для воспроизведения
          }
        }
      }
    }, 200);

    const hideSplash = () => {
      const splash = typeof document !== 'undefined' ? document.getElementById('flowly-splash') : null;
      if (splash && !splash.classList.contains('hide')) {
        splash.classList.add('hide');
        setTimeout(() => splash.remove(), 420);
      }
    };
    const splashGuard = setTimeout(hideSplash, 8000);

    try {
      const results = await Promise.allSettled([
        api.getPlayerState(),
        api.getSourcesStatus(),
        api.getAudioEffects(),
        api.getAudioProxyPort(),
        api.getLikedIds(),
        api.getWaveState(),
      ]);
      const [stR, srcR, eqR, portR, likesR, waveR] = results;
      if (stR.status === 'fulfilled') {
        player = stR.value;
        resumeSeekArmed = behavior.resumeSession && player.position_sec > 3;
        if (audioEngineBackend === 'native' && api.isTauri()) {
          void api.nativeAudioSetVolume(stR.value.volume);
        }
      } else {
        console.error('getPlayerState failed:', stR.reason);
      }
      if (srcR.status === 'fulfilled') {
        sources = srcR.value;
        const avail = new Set(srcR.value.map((s) => s.source));
        const filtered = enabledSources.filter((s) => avail.has(s));
        if (filtered.length > 0 && filtered.length !== enabledSources.length) {
          enabledSources = filtered;
        }
      } else {
        console.error('getSourcesStatus failed:', srcR.reason);
        setTimeout(() => {
          void api.getSourcesStatus().then((s) => { if (s?.length) sources = s; }).catch(() => {});
        }, 1200);
      }
      if (eqR.status === 'fulfilled') {
        effects = eqR.value;
        refreshActiveAutoEqForDevice(getCurrentOutputDeviceKey());
        audioEngine.applyEffects(eqR.value);
        syncNativeEffects(eqR.value);
        if (typeof localStorage !== 'undefined') {
          localStorage.setItem('flowly_effects', JSON.stringify(eqR.value));
        }
      }
      if (portR.status === 'fulfilled') {
        audioProxyPort = portR.value;
      }
      if (likesR.status === 'fulfilled') {
        likedIds = new Set<string>(likesR.value);
      }
      if (waveR.status === 'fulfilled' && stR.status === 'fulfilled') {
        const waveState = waveR.value;
        if (waveState[0] && stR.value.current_track && behavior.resumeSession) {
          waveActive = true;
          waveTracks = stR.value.queue;
          if (waveState[1] !== waveConfig.sourceFilter) {
            updateWaveConfig({ ...waveConfig, sourceFilter: waveState[1] });
          }
        }
      }
      void api.getCustomBackground().then((p) => {
        if (p) customBgPath = p;
      });
    } catch (e) {
      console.error('Ошибка инициализации:', e);
    } finally {
      clearTimeout(splashGuard);
      hideSplash();
    }

    api.setTrackCacheEnabled(true);
    // База цензуры нужна всегда: плашка «с цензурой» должна показываться и при выключенном обходе
    void ensureCensorList();

    // Восстановление сессии после перезапуска (как в yandex-music-client):
    // трек и позиция уже подтянуты из Rust — решаем, запускать ли автоматически
    setTimeout(() => {
      if (!behavior.resumeSession) {
        void api.clearRestoredSession().then((next) => {
          player = next;
          waveActive = false;
        });
        return;
      }
      if (behavior.resumeAutoplay && player.current_track && !player.is_playing) {
        void handleToggle();
      }
    }, 2000);

    if (api.isTauri()) {
      void listen('media:toggle', () => {
        handleToggle();
      });
      void listen('media:play', () => {
        if (!player.is_playing) handleToggle();
      });
      void listen('media:pause', () => {
        if (player.is_playing) handleToggle();
      });
      void listen('media:next', () => {
        handleNext(true);
      });
      void listen('media:prev', () => {
        handlePrev();
      });
    }
    if (typeof navigator !== 'undefined' && 'mediaSession' in navigator) {
      try {
        navigator.mediaSession.setActionHandler('play', () => { if (!player.is_playing) handleToggle(); });
        navigator.mediaSession.setActionHandler('pause', () => { if (player.is_playing) handleToggle(); });
        navigator.mediaSession.setActionHandler('nexttrack', () => { handleNext(true); });
        navigator.mediaSession.setActionHandler('previoustrack', () => { handlePrev(); });
      } catch {
        // ignore
      }
    }

    sb.restoreSession()
      .then(async ({ session, profile }) => {
        sbSession = session;
        sbProfile = profile;
        if (session) {
          const cloud = await sb.loadCloudSettings(session).catch(() => null);
          await applyCloudSettings(cloud);
        }
      })
      .catch(() => {});



    api.scanLocalTracks().then((t) => {
      localTracks = t;
    }).catch(() => {});

    // Восстановление выбранного устройства вывода звука
    try {
      const savedSink = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_audio_output_id') : null;
      if (savedSink && savedSink !== 'default') {
        void audioEngine.setOutputDevice(savedSink);
      }
    } catch {
      // ignore
    }

    // Проверка, обновилось ли приложение с прошлого запуска
    (async () => {
      try {
        const { getVersion } = await import('@tauri-apps/api/app');
        const currentVersion = await getVersion().catch(() => '0.1.1');
        whatsNewVersion = currentVersion;

        if (typeof localStorage !== 'undefined') {
          const lastSeen = localStorage.getItem('flowly_last_seen_version');
          const pendingRaw = localStorage.getItem('flowly_pending_changelog');

          if (pendingRaw) {
            try {
              const parsed = JSON.parse(pendingRaw);
              if (parsed && parsed.version === currentVersion) {
                whatsNewNotes = parsed.notes ?? '';
                whatsNewDate = parsed.date ?? null;
              }
            } catch {
              // ignore
            }
            localStorage.removeItem('flowly_pending_changelog');
          }

          if (lastSeen && lastSeen !== currentVersion) {
            if (!whatsNewNotes) {
              try {
                const resp = await fetch(
                  `https://api.github.com/repos/whoisquickyyy/flowly/releases/tags/v${currentVersion}`,
                );
                if (resp.ok) {
                  const rel = await resp.json();
                  if (typeof rel?.body === 'string') whatsNewNotes = rel.body.trim();
                  if (typeof rel?.published_at === 'string') whatsNewDate = rel.published_at;
                }
              } catch {
                // ignore offline
              }
            }
            showWhatsNewModal = true;
          }

          localStorage.setItem('flowly_last_seen_version', currentVersion);
        }
      } catch {
        // ignore non-tauri
      }
    })();

    const otaTimer = setTimeout(async () => {
      try {
        const beta = api.isBetaUpdatesEnabled(sbProfile?.is_beta);
        const upd = await api.checkOtaUpdate(beta);
        if (upd) {
          availableUpdateVersion = upd.version;
          availableUpdateNotes = upd.body?.trim() ?? '';
          availableUpdateDate = upd.date ?? null;
          showUpdateModal = true;
        }
      } catch {
        // ignore offline / non-tauri
      }
    }, 2000);
    void otaTimer;

    mountStallWatchdog = stallWatchdog;
    mountAnalyzeTimer = analyzeTimer;

    const syncAuthAndSocialOnWake = async () => {
      if (!sbSession) return;
      const fresh = await sb.ensureFreshSession(sbSession);
      if (fresh !== sbSession) {
        sbSession = fresh;
      }
      if (fresh) {
        await friendsActivityMgr.handleNetworkOrWake();
      }
    };
    mountOnOnline = () => {
      isOffline = false;
      void syncAuthAndSocialOnWake();
    };
    mountOnOffline = () => {
      isOffline = true;
    };
    window.addEventListener('online', mountOnOnline);
    window.addEventListener('offline', mountOnOffline);
    mountOnVisibilityChange = () => {
      if (!document.hidden) {
        void syncAuthAndSocialOnWake();
      }
    };
    document.addEventListener('visibilitychange', mountOnVisibilityChange);
    mountJwtTimer = setInterval(() => {
      if (sbSession) {
        void sb.ensureFreshSession(sbSession).then((fresh) => {
          if (fresh !== sbSession) sbSession = fresh;
        });
      }
    }, 60_000);

    // Детектор активности (опрос раз в 2 сек с debounce 2 тика = ~4 сек)
    mountActTimer = setInterval(async () => {
      if (!activityConfig.enabled || (typeof document !== 'undefined' && document.hidden)) return;
      try {
        const customList = activityConfig.customGames
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean);
        const info = await api.getActiveWindowInfo(customList);
        currentActivityLabel = info.appName ? `${info.appName} (${info.category})` : info.category;
        if (info.category === 'flowly') return;
        if (info.category === pendingActCategory) {
          pendingActCount += 1;
        } else {
          pendingActCategory = info.category;
          pendingActCount = 1;
        }
        if (pendingActCount >= 2 && info.category !== activeActCategory) {
          await applyActivityCategory(info.category);
        }
      } catch {
        // ignore
      }
    }, 2000);

    // Загружаем сетевую медиатеку в фоне независимо друг от друга
    void api.getAllPlaylists().then((pls) => {
      playlists = pls;
    }).catch(() => {});

    void api.getLibrarySection('likedSongs', null).then((liked) => {
      likedTracks = liked;
      if (liked.length > 0) {
        const merged = new Set<string>(likedIds);
        for (const t of liked) merged.add(t.id);
        likedIds = merged;
        if (
          !waveActive &&
          player.playback_context?.kind === 'likedTracks' &&
          liked.length > player.queue.length
        ) {
          const gen = player.queue_generation;
          void api
            .appendQueueTracks(liked, gen)
            .then((updated) => {
              if (gen === undefined || updated.queue_generation === gen) {
                applyStatePreservingPosition(updated);
              }
            })
            .catch(() => {});
        }
      }
      api
        .getLoudnessCacheMap()
        .then((map) => {
          for (const [k, lufs] of Object.entries(map)) {
            if (typeof lufs === 'number' && Number.isFinite(lufs)) {
              loudnessMemoryCache.set(k, lufs);
            }
          }
          syncDeckLoudness(activeDeck, player.current_track);
        })
        .catch(() => {});
    }).catch(() => {});

    void api.getLibrarySection('recentlyPlayed', null).then((recent) => {
      recentTracks = recent;
    }).catch(() => {});
  });

  function calcGainLinearFromLufs(
    integratedLufs: number,
    targetLufs: number,
    truePeakLinear = 0,
  ): number {
    let gainDb = Math.max(-15, Math.min(6, targetLufs - integratedLufs));
    if (Number.isFinite(truePeakLinear) && truePeakLinear > 1e-6) {
      const peakDb = 20 * Math.log10(truePeakLinear);
      const maxSafeDb = -2.0 - peakDb;
      if (gainDb > maxSafeDb) {
        gainDb = Math.max(-15, Math.min(6, maxSafeDb));
      }
    }
    return Math.max(0.18, Math.min(2.0, Math.pow(10, gainDb / 20)));
  }

  let loudnessSeqByDeck: Record<'A' | 'B', number> = { A: 0, B: 0 };
  const COLD_CACHE_PROVISIONAL_GAIN = 0.53;
  function syncDeckLoudness(deck: 'A' | 'B', tr: Track | null | undefined) {
    const seq = ++loudnessSeqByDeck[deck];
    const normOn = effects.normalize_volume;
    const targetLufs = effects.loudness_target_lufs ?? -14;
    if (
      audioEngineBackend === 'native' &&
      (nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing')
    ) {
      // Never mutate normalization gain mid-transition (Rust also locks deck norm)
      return;
    }
    if (!tr || !normOn) {
      audioEngine.setDeckNormalization(deck, null);
      if (audioEngineBackend === 'native') void api.nativeAudioSetNormalization(deck, 1.0);
      return;
    }
    const effTr = withEffectiveAudio(tr);
    const isReplacedAudio = effTr !== tr;
    const trackKey =
      isReplacedAudio && effTr.playbackUrl
        ? `${effTr.source}:${effTr.id}:${effTr.playbackUrl.slice(-16)}`
        : `${effTr.source}:${effTr.id}`;
    // Strict UNCUT/UGC isolation: never fall back to original track's LUFS when replacement audio is active
    const memLufs =
      loudnessMemoryCache.get(trackKey) ??
      (!isReplacedAudio ? loudnessMemoryCache.get(`${tr.source}:${tr.id}`) : undefined);
    if (typeof memLufs === 'number' && Number.isFinite(memLufs)) {
      const memTp =
        loudnessTruePeakCache.get(trackKey) ??
        (!isReplacedAudio ? loudnessTruePeakCache.get(`${tr.source}:${tr.id}`) : undefined) ??
        0;
      const g = calcGainLinearFromLufs(memLufs, targetLufs, memTp);
      audioEngine.setDeckNormalization(deck, trackKey, g);
      if (audioEngineBackend === 'native') void api.nativeAudioSetNormalization(deck, g);
      return;
    }
    // Cold-cache provisional gain (-5.5 dB) to avoid loud spike before first PCM
    audioEngine.setDeckNormalization(deck, trackKey, COLD_CACHE_PROVISIONAL_GAIN);
    if (audioEngineBackend === 'native') {
      void api.nativeAudioSetNormalization(deck, COLD_CACHE_PROVISIONAL_GAIN);
    }
    api
      .getCachedTrackLoudness(effTr, targetLufs)
      .then((cached) => {
        if (seq !== loudnessSeqByDeck[deck] || !effects.normalize_volume) return null;
        if (cached) {
          loudnessMemoryCache.set(trackKey, cached.integrated_lufs);
          if (cached.true_peak > 0) loudnessTruePeakCache.set(trackKey, cached.true_peak);
          const deckEl = deck === 'A' ? audioA : audioB;
          const atStart = !deckEl || deckEl.paused || deckEl.currentTime < 0.08;
          audioEngine.applyDeckNormalizationGain(deck, trackKey, cached.gain_linear, atStart);
          if (
            audioEngineBackend === 'native' &&
            nativeTransitionPhase !== 'Scheduled' &&
            nativeTransitionPhase !== 'Mixing'
          ) {
            void api.nativeAudioSetNormalization(deck, cached.gain_linear);
          }
          return null;
        }
        return api.analyzeTrackLoudness(effTr, targetLufs);
      })
      .then((analyzed) => {
        if (seq !== loudnessSeqByDeck[deck] || !effects.normalize_volume || !analyzed) return;
        loudnessMemoryCache.set(trackKey, analyzed.integrated_lufs);
        if (analyzed.true_peak > 0) loudnessTruePeakCache.set(trackKey, analyzed.true_peak);
        if (
          audioEngineBackend === 'native' &&
          (nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing')
        ) {
          return;
        }
        // Limit mid-play cold-cache correction relative to provisional gain (±3.5 dB, slewed smoothly over ~2s in Rust)
        const minSafe = COLD_CACHE_PROVISIONAL_GAIN * 0.668;
        const maxSafe = COLD_CACHE_PROVISIONAL_GAIN * 1.496;
        const webDeckEl = deck === 'A' ? audioA : audioB;
        const pos = audioEngineBackend === 'native' ? nativeClockAnchorPosSec : (webDeckEl?.currentTime ?? 0);
        const targetGain =
          deck === (audioEngineBackend === 'native' ? nativeActiveDeck : activeDeck) && pos > 0.35
            ? Math.max(minSafe, Math.min(maxSafe, analyzed.gain_linear))
            : analyzed.gain_linear;
        audioEngine.applyDeckNormalizationGain(deck, trackKey, targetGain, false);
        if (audioEngineBackend === 'native') void api.nativeAudioSetNormalization(deck, targetGain);
      })
      .catch(() => {});
  }

  $effect(() => {
    void effects.normalize_volume;
    void effects.loudness_target_lufs;
    syncDeckLoudness(audioEngineBackend === 'native' ? nativeActiveDeck : activeDeck, player.current_track);
  });
  $effect(() => {
    const tr = player.current_track;
    const fallback = tr?.accentColor ?? '#ffb1a3';
    if (!tr?.artwork) {
      palette = {
        primary: fallback,
        secondary: '#a855f7',
        tertiary: '#3b82f6',
        quaternary: '#ec4899',
        quinary: '#10b981',
      };
      return;
    }
    const cached = prefetchedPalettes.get(tr.id);
    if (cached) {
      palette = cached;
      return;
    }
    let cancelled = false;
    extractCoverPalette(tr.artwork, fallback, audioProxyPort).then((res) => {
      if (prefetchedPalettes.has(tr.id)) prefetchedPalettes.delete(tr.id);
      while (prefetchedPalettes.size >= MAX_PREFETCHED_PALETTES) {
        const oldest = prefetchedPalettes.keys().next().value;
        if (oldest !== undefined) prefetchedPalettes.delete(oldest);
        else break;
      }
      prefetchedPalettes.set(tr.id, res);
      if (!cancelled) {
        palette = res;
        if (typeof localStorage !== 'undefined') {
          localStorage.setItem('flowly_last_palette', JSON.stringify(res));
        }
      }
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    if (!audioA || !audioB) return;
    audioEngine.initDecks(audioA, audioB);
    audioEngine.applyEffects(effects);
  });

  // ── Обход цензуры: свой звук (override) > база FckCensorData > как есть ──
  function censorSourceFor(
    tr: { id: string; source: string } | null | undefined,
  ): string | null {
    if (!tr || tr.source !== 'yandex') return null;
    const custom = overrideUrl(tr.id);
    if (custom) return custom;
    if (!behavior.censorBypass || prefersOriginal(tr.id)) return null;
    return censorUrl(tr.id);
  }

  function withEffectiveAudio(tr: Track): Track {
    const rep = censorSourceFor(tr);
    if (!rep) return tr;
    return {
      ...tr,
      source: rep.startsWith('local://') ? 'local' : tr.source,
      playbackUrl: rep,
    };
  }

  // Горячая подмена звука играющей деки (цензура вкл/выкл на лету):
  // меняем src с сохранением позиции и продолжаем играть с того же места
  function hotSwapCensor(active: HTMLAudioElement, url: string, resume: boolean) {
    const pos = active.currentTime;
    const onMeta = () => {
      active.removeEventListener('loadedmetadata', onMeta);
      try {
        active.currentTime = pos;
      } catch {
        // поток ещё не готов к сикам — играем с начала
      }
      if (resume) {
        void active.play().catch(() => {});
      }
    };
    active.addEventListener('loadedmetadata', onMeta);
    active.src = url;
    active.load();
  }

  $effect(() => {
    if (!audioA || !audioB) return;
    const tr = player.current_track;
    // Реакция на дозагрузку списка цензуры (пересоздать URL, если трек ещё не в деке)
    void censorVersion.n;
    const replacement = censorSourceFor(tr);
    // Подмена применяется при ЗАГРУЗКЕ трека или если горячий свап уже активен
    // (censorSwapActive нереактивный — не триггерит этот же эффект)
    const useReplacement =
      Boolean(replacement) && (lastLoadedTrackId !== tr?.id || censorSwapActive);
    const rawUrl = useReplacement && replacement ? replacement : (tr?.playbackUrl ?? null);
    const srcKind = tr?.source ?? 'yandex';
    const url =
      rawUrl && audioProxyPort > 0 && rawUrl.startsWith('local://')
        ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(rawUrl.slice(8))}`
        : rawUrl && audioProxyPort > 0 && rawUrl.startsWith('http')
          ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${srcKind}&url=${encodeURIComponent(rawUrl)}`
          : rawUrl;

    // Тот же трек уже в деке — но статус цензуры изменился (включили обход / догрузилась
    // база / выключили обход). Меняем звук на месте, позицию не теряем.
    // Условия и запись — через нереактивный censorSwapActive, чтобы эффект не зацикливался
    const activeNow = getActiveAudio();
    if (tr && lastLoadedTrackId === tr.id && activeNow && audioProxyPort > 0) {
      const toProxy = (u: string) =>
        u.startsWith('http')
          ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${tr.source}&url=${encodeURIComponent(u)}`
          : u;
      // Замена появилась (включили обход / догрузилась база) — играем без цензуры
      if (replacement && !censorSwapActive) {
        const swapUrl = toProxy(replacement);
        censorAvailableNow = true;
        if (swapUrl !== lastLoadedUrl) {
          hotSwapCensor(activeNow, swapUrl, !activeNow.paused);
          lastLoadedUrl = swapUrl;
          censorSwapActive = true;
          void api.analyzeTrackV2(withEffectiveAudio(tr), 'current').catch(() => {});
        }
        censorReplacedNow = censorSwapActive;
        return;
      }
      // Замена исчезла (выключили обход / выбрали «оригинал») — возвращаем оригинал
      if (!replacement && censorSwapActive && tr.playbackUrl) {
        const swapUrl = toProxy(tr.playbackUrl);
        if (swapUrl !== lastLoadedUrl) {
          hotSwapCensor(activeNow, swapUrl, !activeNow.paused);
          lastLoadedUrl = swapUrl;
          censorSwapActive = false;
          void api.analyzeTrackV2(tr, 'current').catch(() => {});
        }
        censorReplacedNow = false;
        return;
      }
    }

    if (url !== lastLoadedUrl || (player.current_track?.id ?? null) !== lastLoadedTrackId) {
      const prevDeck = getActiveAudio();
      const naturalEnd = isNaturalEndTransition;
      isNaturalEndTransition = false;

      const isAuto = mixConfig.preset === 'auto';
      const baseXf = Math.max(1, Math.min(12, mixConfig.durationSec));
      // Авто: переход чуть длиннее — time-stretch beatmatch требует запаса
      let xfTargetSec = naturalEnd ? (isAuto ? baseXf + 2 : baseXf) : 0;
      const canCrossfade = Boolean(lastLoadedUrl) && Boolean(url) && mixConfig.enabled && xfTargetSec > 0;

      const outgoingTrackForMix = lastTrackForMix;
      lastTrackForMix = player.current_track ?? null;
      lastLoadedUrl = url;
      lastLoadedTrackId = player.current_track?.id ?? null;
      censorSwapActive = useReplacement;
      censorReplacedNow = useReplacement;
      censorAvailableNow = player.current_track ? isCensored(player.current_track.id) : false;
      crossfadeTriggeredForId = null;
      abLoop = { a: null, b: null };
      if (player.current_track?.id) {
        const savedMap = loadTrackSoundMap();
        const savedForTrack = savedMap[player.current_track.id];
        if (savedForTrack) {
          if (!defaultSoundSnapshot) {
            defaultSoundSnapshot = {
              effects: JSON.parse(JSON.stringify(effects)) as AudioEffectsConfig,
              speed: playbackSpeed,
              pitchAuto,
              pitchSemitones,
            };
          }
          trackRemembered = true;
          void saveEffects(savedForTrack.effects);
          applySpeedPitch(savedForTrack.speed, savedForTrack.pitchAuto, savedForTrack.pitchSemitones);
        } else {
          trackRemembered = false;
          if (defaultSoundSnapshot) {
            const snap = defaultSoundSnapshot;
            defaultSoundSnapshot = null;
            void saveEffects(snap.effects);
            applySpeedPitch(snap.speed, snap.pitchAuto, snap.pitchSemitones);
          }
        }
      } else {
        trackRemembered = false;
      }      stallAttempts = {};

      if (
        url &&
        player.current_track?.id &&
        ((mixConfig.enabled && mixConfig.preset === 'auto') || player.order_mode === 'smartMix')
      ) {
        const curTr = player.current_track;
        const analyzeGen = switchToken;
        setTimeout(() => {
          if (switchToken !== analyzeGen || player.current_track?.id !== curTr.id) return;
          void api
            .analyzeTrackV2(withEffectiveAudio(curTr), 'current')
            .then((snap) => {
              if (snap) {
                injectV2AnalysisSnapshot(snap);
                const nextTr = resolveUpcomingTrackForPlan();
                if (automixPlannerMode === 'hybrid' && nextTr && player.current_track?.id === curTr.id) {
                  scheduleHybridPlanForPair(curTr, nextTr, true, undefined, 'analysis');
                }
              } else {
                void analyzeTrackAudio(curTr.id, url);
              }
            })
            .catch(() => {
              void analyzeTrackAudio(curTr.id, url);
            });
        }, 2000);
      }

      if (url && player.is_playing && !(jamRoom.connected && !jamRoom.isHost) && player.repeat !== 'one') {
        const preloadTrackId = player.current_track?.id ?? '';
        const preloadGen = switchToken;
        if (preloadTrackId && preloadedForTrackId !== preloadTrackId) {
          setTimeout(() => {
            if (switchToken !== preloadGen || preloadedForTrackId === preloadTrackId) return;
            if (!player.is_playing || player.current_track?.id !== preloadTrackId) return;
            const preloadStartMs = performance.now();
            void api.preloadNextTrack().then((nextTr) => {
              if (!nextTr || player.current_track?.id !== preloadTrackId) return;
              preloadArtworkUrl(nextTr.artwork);
              hybridPreloadedNextTrack = nextTr;
              if (automixPlannerMode === 'hybrid' && mixConfig.enabled) {
                scheduleHybridPlanForPair(player.current_track, nextTr, true, undefined, 'preload');
              }
              if (preloadedForTrackId === preloadTrackId) return;
              const nextReplacement = censorSourceFor(nextTr);
              const nextRaw = nextReplacement ?? nextTr.playbackUrl;
              if (!nextRaw) return;
              const nextProxy =
                audioProxyPort > 0 && nextRaw.startsWith('local://')
                  ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(nextRaw.slice(8))}`
                  : audioProxyPort > 0 && nextRaw.startsWith('http')
                    ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${nextTr.source}&url=${encodeURIComponent(nextRaw)}`
                    : nextRaw;
              if (audioEngineBackend === 'native') {
                if (nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing') {
                  // Never preload onto the standby deck while a crossfade is active;
                  // syncFromRustClock safety-net will preload as soon as phase == Completed.
                  return;
                }
                preloadedForTrackId = preloadTrackId;
                void api.protectNextQueueEntry();
                const cueSec =
                  pendingHybridPlan?.toTrackId === nextTr.id &&
                  Number.isFinite(pendingHybridPlan.inStartSourceSec) &&
                  pendingHybridPlan.inStartSourceSec > 0.4
                    ? pendingHybridPlan.inStartSourceSec
                    : 0;
                const preloadSeq = nativeLoadSeq;
                void api.nativeAudioPreload(nextProxy, cueSec, NATIVE_LOAD_EPOCH, preloadSeq).then((ok) => {
                  if (ok && preloadSeq === nativeLoadSeq && player.current_track?.id === preloadTrackId) {
                    nativePreloadedForTrackId = preloadTrackId;
                    syncDeckLoudness(nativeActiveDeck === 'A' ? 'B' : 'A', nextTr);
                    skipTelemetry.deckReadyMs = Math.round(performance.now() - preloadStartMs);
                    hybridDiag = { ...hybridDiag, preloadReady: true };
                    syncHybridDiagWindow();
                  }
                });
                return;
              }
              const inactive = activeDeck === 'A' ? audioB : audioA;
              if (!inactive || !inactive.paused) return;
              preloadedForTrackId = preloadTrackId;
              void api.protectNextQueueEntry();
              if (inactive.src !== nextProxy) {
                inactive.preload = 'auto';
                inactive.src = nextProxy;
                inactive.addEventListener(
                  'canplay',
                  () => {
                    skipTelemetry.deckReadyMs = Math.round(performance.now() - preloadStartMs);
                    hybridDiag = { ...hybridDiag, preloadReady: true };
                    syncHybridDiagWindow();
                    void api.recordAutomixDiagnosticEvent({
                      timestampMs: Date.now(),
                      eventKind: 'preload_done',
                      transitionId: activeScheduledTransitionId || null,
                      fromTrackId: player.current_track?.id ?? null,
                      fromTitle: player.current_track?.title ?? null,
                      fromArtist: player.current_track?.artist ?? null,
                      toTrackId: nextTr.id,
                      toTitle: nextTr.title,
                      toArtist: nextTr.artist,
                      fromBpm: hybridDiag.fromBpm,
                      toBpm: hybridDiag.toBpm,
                      fromCamelot: hybridDiag.fromCamelot,
                      toCamelot: hybridDiag.toCamelot,
                      confidence: hybridDiag.confidence,
                      readinessA: hybridDiag.analysisReadinessA,
                      readinessB: hybridDiag.analysisReadinessB,
                      requestedPlanner: automixPlannerMode,
                      plannedStrategy: hybridDiag.strategy,
                      executedStrategy: null,
                      plannedDspPreset: hybridDiag.activeEffect,
                      actualDspPreset: null,
                      inStartSec: hybridDiag.inStartSec,
                      outStartSec: hybridDiag.outStartSec,
                      durationSec: hybridDiag.plannedDurationSec,
                      stretchRatio: hybridDiag.tempoStretchRatio,
                      plannedStartSec: hybridDiag.plannedTriggerSec,
                      actualStartSec: null,
                      timingErrorMs: null,
                      fallbackReason: hybridDiag.fallbackReason,
                      cancelReason: null,
                      replanReason: null,
                      analysisRequests: hybridDiag.analysisRequestsCount,
                      cacheHits: null,
                      cacheMisses: null,
                      dedupHits: hybridDiag.dedupHitsCount,
                    });
                  },
                  { once: true },
                );
              }
            }).catch(() => {});
          }, 1500);
        }
      }

      const isManualSkipHandoff =
        !naturalEnd &&
        pendingManualSkipAt > 0 &&
        mixConfig.enabled &&
        Boolean(lastLoadedUrl) &&
        Boolean(url) &&
        Boolean(prevDeck && !prevDeck.paused);

      if (url) {
        if (audioEngineBackend === 'native') {
          stopAndClearWebAudioDecks();
          lastLoadedUrl = url;
          lastLoadedTrackId = player.current_track?.id ?? null;
          const seq = ++nativeLoadSeq;
          const trackId = player.current_track?.id ?? '';
          const wasScheduledRecipe =
            naturalEnd &&
            nativeScheduledTransitionTrackId === trackId;
          nativeScheduledTransitionTrackId = '';
          nativeScheduledFromTrackId = '';
          nativePreloadedForTrackId = '';
          nativePreloadInFlightForId = '';
          if (wasScheduledRecipe && outgoingTrackForMix && player.current_track) {
            const preservedIncomingPos =
              visualTransition.active && visualTransition.toTrack?.id === trackId && visualTransition.progress >= 0.5
                ? nativeClockAnchorPosSec +
                  (nativeClockPlaying ? Math.max(0, (performance.now() - nativeClockAnchorPerfMs) / 1000) : 0)
                : null;
            resetVisualTransition();
            const nextDeck: 'A' | 'B' = nativeActiveDeck === 'A' ? 'B' : 'A';
            nativeActiveDeck = nextDeck;
            const consumedExec = consumeExecutingTransition(
              hybridPlanSlots,
              outgoingTrackForMix.id,
              player.current_track.id,
            );
            hybridPlanSlots = consumedExec.nextState;
            pendingHybridPlan = hybridPlanSlots.pendingPlan;
            const hp = consumedExec.executing?.plan ?? null;
            const cueSec = hp && Number.isFinite(hp.inStartSourceSec) ? Math.max(0, hp.inStartSourceSec) : 0;
            nativeEofAdvanceTrackId = '';
            nativeClockTrackId = trackId;
            nativeClockDeck = nextDeck;
            nativeClockAnchorPosSec =
              preservedIncomingPos !== null
                ? Math.max(cueSec, preservedIncomingPos)
                : cueSec;
            nativeClockAnchorPerfMs = performance.now();
            nativeClockPlaying = player.is_playing;
            nativeLastSentPlaying = player.is_playing;
            syncDeckLoudness(nextDeck, player.current_track);
            if (hp) {
              const completedTid = consumedExec.executing?.transitionId || nativeLastAdvancedTransitionId || 0;
              const dedupKey = `${outgoingTrackForMix.id}::${player.current_track.id}::${completedTid}`;
              hybridDiag = {
                ...hybridDiag,
                plannerMode: 'hybrid',
                requestedPlanner: 'hybrid',
                executedPlanner: isMusicalHybridStrategy(hp.strategy) ? 'hybrid' : 'smooth_fade_fallback',
                analysisReadinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                analysisReadinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                planStatus: isMusicalHybridStrategy(hp.strategy) ? 'ready' : 'fallback',
                planningTimeUs: hp.planningTimeUs,
                strategy: hp.strategy,
                fromBpm: hp.fromBpm,
                toBpm: hp.toBpm,
                fromCamelot: hp.fromCamelot,
                toCamelot: hp.toCamelot,
                confidence: hp.confidence,
                inStartSec: cueSec,
                outStartSec: hp.outStartSourceSec,
                plannedDurationSec: hp.durationSec,
                activeEffect: hp.requestedRecipe?.recipeName ?? hp.executedRecipe ?? hp.strategy,
                tempoStretchRatio: hp.targetTempoRatio,
                fallbackReason: hp.fallbackReason,
                preloadReady: false,
                completedTransitions: hybridDiag.completedTransitions + 1,
              };
              pushTransitionHistory({
                strategy: hp.strategy,
                executedPlanner: isMusicalHybridStrategy(hp.strategy) ? 'hybrid' : 'smooth_fade_fallback',
                requestedRecipe: hp.requestedRecipe?.recipeName ?? null,
                executedRecipe: hp.executedRecipe ?? hp.requestedRecipe?.recipeName ?? null,
                requestedLoop: hp.requestedLoop ?? hp.requestedRecipe?.loopMode ?? 'None',
                executedLoop: hp.executedLoop ?? hp.requestedRecipe?.loopMode ?? 'None',
                readinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                readinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                planningTimeUs: hp.planningTimeUs,
                timingErrorMs: hybridDiag.timingErrorMs,
                fallbackReason: hp.fallbackReason,
                timestampMs: Date.now(),
              });
              if (!(completedTid > 0 && nativeRecordedCompletedKeys.has(dedupKey))) {
                if (completedTid > 0) nativeRecordedCompletedKeys.add(dedupKey);
                void api.recordAutomixDiagnosticEvent({
                  timestampMs: Date.now(),
                  eventKind: 'transition_completed',
                  transitionId: completedTid || null,
                  fromTrackId: outgoingTrackForMix.id,
                  fromTitle: outgoingTrackForMix.title,
                  fromArtist: outgoingTrackForMix.artist,
                  toTrackId: player.current_track.id,
                  toTitle: player.current_track.title,
                  toArtist: player.current_track.artist,
                  fromBpm: hp.fromBpm,
                  toBpm: hp.toBpm,
                  fromCamelot: hp.fromCamelot,
                  toCamelot: hp.toCamelot,
                  confidence: hp.confidence,
                  readinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                  readinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                  requestedPlanner: automixPlannerMode,
                  plannedStrategy: hp.strategy,
                  executedStrategy: hp.strategy,
                  plannedDspPreset: hp.requestedRecipe?.recipeName ?? hp.strategy,
                  actualDspPreset: hp.executedRecipe ?? hp.requestedRecipe?.recipeName ?? hp.strategy,
                  inStartSec: cueSec,
                  outStartSec: hp.outStartSourceSec,
                  durationSec: hp.durationSec,
                  stretchRatio: hp.targetTempoRatio,
                  plannedStartSec: hybridDiag.plannedStartSec,
                  actualStartSec: hybridDiag.actualStartSec,
                  timingErrorMs:
                    hybridDiag.plannedStartSec !== null && hybridDiag.actualStartSec !== null
                      ? computeTimingErrorMs(hybridDiag.plannedStartSec, hybridDiag.actualStartSec)
                      : hybridDiag.timingErrorMs,
                  fallbackReason: hp.fallbackReason,
                  cancelReason: null,
                  replanReason: null,
                  analysisRequests: hybridDiag.analysisRequestsCount,
                  cacheHits: null,
                  cacheMisses: null,
                  dedupHits: hybridDiag.dedupHitsCount,
                });
              }
              console.info(
                `[automix-native] ${hp.strategy} req=${hp.requestedRecipe?.recipeName ?? '—'} exec=${hp.executedRecipe ?? '—'} loop=${hp.requestedLoop ?? 'None'}→${hp.executedLoop ?? 'None'} fallback=${hp.fallbackReason ?? 'none'}`
              );
              syncHybridDiagWindow();
            } else {
              const completedTid = nativeLastAdvancedTransitionId || 0;
              const dedupKey = `${outgoingTrackForMix.id}::${player.current_track.id}::${completedTid}`;
              if (!(completedTid > 0 && nativeRecordedCompletedKeys.has(dedupKey))) {
                if (completedTid > 0) nativeRecordedCompletedKeys.add(dedupKey);
                void api.recordAutomixDiagnosticEvent({
                  timestampMs: Date.now(),
                  eventKind: 'transition_completed',
                  transitionId: completedTid || null,
                  fromTrackId: outgoingTrackForMix.id,
                  fromTitle: outgoingTrackForMix.title,
                  fromArtist: outgoingTrackForMix.artist,
                  toTrackId: player.current_track.id,
                  toTitle: player.current_track.title,
                  toArtist: player.current_track.artist,
                  fromBpm: hybridDiag.fromBpm,
                  toBpm: hybridDiag.toBpm,
                  fromCamelot: hybridDiag.fromCamelot,
                  toCamelot: hybridDiag.toCamelot,
                  confidence: hybridDiag.confidence,
                  readinessA: hybridDiag.analysisReadinessA,
                  readinessB: hybridDiag.analysisReadinessB,
                  requestedPlanner: automixPlannerMode,
                  plannedStrategy: hybridDiag.strategy,
                  executedStrategy: hybridDiag.activeEffect ?? hybridDiag.strategy,
                  plannedDspPreset: hybridDiag.activeEffect,
                  actualDspPreset: hybridDiag.activeEffect,
                  inStartSec: hybridDiag.inStartSec,
                  outStartSec: hybridDiag.outStartSec,
                  durationSec: hybridDiag.plannedDurationSec,
                  stretchRatio: hybridDiag.tempoStretchRatio,
                  plannedStartSec: hybridDiag.plannedStartSec,
                  actualStartSec: hybridDiag.actualStartSec,
                  timingErrorMs:
                    hybridDiag.plannedStartSec !== null && hybridDiag.actualStartSec !== null
                      ? computeTimingErrorMs(hybridDiag.plannedStartSec, hybridDiag.actualStartSec)
                      : hybridDiag.timingErrorMs,
                  fallbackReason: hybridDiag.fallbackReason,
                  cancelReason: null,
                  replanReason: null,
                  analysisRequests: hybridDiag.analysisRequestsCount,
                  cacheHits: null,
                  cacheMisses: null,
                  dedupHits: hybridDiag.dedupHitsCount,
                });
              }
            }
            const nextAfter = resolveUpcomingTrackForPlan();
            if (automixPlannerMode === 'hybrid' && mixConfig.enabled && nextAfter) {
              scheduleHybridPlanForPair(player.current_track, nextAfter, false, cueSec);
            }
            return;
          }
          const resumeAt = resumeSeekArmed ? Number(player.position_sec ?? 0) : 0;
          resumeSeekArmed = false;
          const isNativeManualSkip =
            !naturalEnd &&
            pendingManualSkipAt > 0 &&
            mixConfig.enabled &&
            Boolean(lastLoadedUrl) &&
            Boolean(url) &&
            nativeClockPlaying &&
            player.is_playing &&
            resumeAt <= 3;
          pendingManualSkipAt = 0;
          const targetDeck: 'A' | 'B' = isNativeManualSkip
            ? (nativeActiveDeck === 'A' ? 'B' : 'A')
            : 'A';
          nativeActiveDeck = targetDeck;
          nativeTransitionPhase = 'Idle';
          nativeEofAdvanceTrackId = '';
          nativeClockTrackId = trackId;
          nativeClockDeck = targetDeck;
          nativeClockAnchorPosSec = resumeAt > 3 ? resumeAt : 0;
          nativeClockAnchorPerfMs = performance.now();
          nativeClockPlaying = player.is_playing;
          nativeLastSentPlaying = player.is_playing;
          nativeSeekInFlightCount += 1;
          syncNativeEffects(effects);
          syncDeckLoudness(targetDeck, player.current_track);
          const loadPromise = isNativeManualSkip
            ? api.nativeAudioManualSkipLoad(url, player.volume, 'filter-cut', NATIVE_LOAD_EPOCH, seq)
            : api.nativeAudioLoadAndPlay(url, player.volume, player.is_playing, NATIVE_LOAD_EPOCH, seq);
          void loadPromise
            .then((d) => {
              if (d) nativeConfirmedSeekSeq = d.seekSeq;
              if (seq !== nativeLoadSeq || audioEngineBackend !== 'native') return;
              syncNativeEffects(effects);
              syncDeckLoudness(targetDeck, player.current_track);
              if (resumeAt > 3) {
                return api.nativeAudioSeek(resumeAt).then((sd) => {
                  if (sd) nativeConfirmedSeekSeq = Math.max(nativeConfirmedSeekSeq, sd.seekSeq);
                });
              }
            })
            .catch(() => {
              if (seq === nativeLoadSeq && audioEngineBackend === 'native') {
                void api.nativeAudioStop();
                nativeClockTrackId = '';
                nativeClockPlaying = false;
                rollbackToWebAudio('track_load_failed');
              }
            })
            .finally(() => {
              nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
            });
          return;
        }
        const targetDeck: 'A' | 'B' =
          (canCrossfade || isManualSkipHandoff) && prevDeck && !prevDeck.paused
            ? (activeDeck === 'A' ? 'B' : 'A')
            : activeDeck;
        const outgoingDeck: 'A' | 'B' = targetDeck === 'A' ? 'B' : 'A';
        clearDeckTimers(targetDeck);
        activeDeck = targetDeck;
        syncDeckLoudness(targetDeck, player.current_track);
        const incoming = targetDeck === 'A' ? audioA : audioB;
        const outgoing = targetDeck === 'A' ? audioB : audioA;

        const wasPreloaded = incoming.src === url;
        if (pendingManualSkipAt > 0) {
          skipTelemetry.preloadTotal += 1;
          if (wasPreloaded && incoming.readyState >= 2) {
            skipTelemetry.preloadHits += 1;
          }
          skipTelemetry.preloadHitRate =
            skipTelemetry.preloadTotal > 0
              ? Math.round((skipTelemetry.preloadHits / skipTelemetry.preloadTotal) * 100) / 100
              : 0;
          const srcSetAt = performance.now();
          if (wasPreloaded && incoming.readyState >= 2) {
            skipTelemetry.timeToFirstByteMs = 0;
          } else {
            incoming.addEventListener(
              'loadeddata',
              () => {
                skipTelemetry.timeToFirstByteMs = Math.round(performance.now() - srcSetAt);
              },
              { once: true },
            );
          }
          incoming.addEventListener(
            'playing',
            () => {
              if (pendingManualSkipAt > 0) {
                const nowMs = performance.now();
                skipTelemetry.skipToAudioMs = Math.round(nowMs - pendingManualSkipAt);
                skipTelemetry.silenceGapMs =
                  pendingDuckAt > 0 ? Math.round(nowMs - pendingDuckAt) : 0;
                pendingManualSkipAt = 0;
                pendingDuckAt = 0;
                (window as unknown as Record<string, unknown>).__flowlySkipMetrics = {
                  ...skipTelemetry,
                };
              }
            },
            { once: true },
          );
        }
        if (!wasPreloaded) {
          incoming.src = url;
          // Восстановление позиции после перезапуска (player.position_sec ≠ 0 только
          // после рестарта или сика) — как restoreSession в yandex-music-client
          if (resumeSeekArmed) {
            resumeSeekArmed = false;
            const resumeAt = Number(player.position_sec ?? 0);
            if (resumeAt > 3) {
              const onMeta = () => {
                incoming.removeEventListener('loadedmetadata', onMeta);
                try {
                  incoming.currentTime = resumeAt;
                } catch {
                  // поток ещё не готов к сикам
                }
              };
              incoming.addEventListener('loadedmetadata', onMeta);
            }
          }
        }
        console.info(
          `[load] дека ${targetDeck} ← "${player.current_track?.title}" (preload=${wasPreloaded}, кроссфейд=${canCrossfade}, xf=${xfTargetSec.toFixed(1)}с)`
        );
        incoming.volume = toAudioVolume(player.volume);
        if (outgoing) outgoing.volume = toAudioVolume(player.volume);

        let cleanupSec = 0;
        if (canCrossfade && prevDeck && !prevDeck.paused) {
          cleanupSec = xfTargetSec;
          let chosenPreset: MixPreset = mixConfig.preset;
          let chosenCurve: CrossfadeCurve = mixConfig.curve;
          let beatDelaySec = 0;
          let activeFxPlan: TransitionFxPlan | null = null;
          let activeTransitionId = 0;

          if (isAuto && outgoingTrackForMix && player.current_track) {
            const consumedExec = consumeExecutingTransition(
              hybridPlanSlots,
              outgoingTrackForMix.id,
              player.current_track.id,
            );
            hybridPlanSlots = consumedExec.nextState;
            pendingHybridPlan = hybridPlanSlots.pendingPlan;
            const execSlot = consumedExec.executing;
            const hp = automixPlannerMode === 'hybrid' && execSlot ? execSlot.plan : null;
            const resolvedTransitionId =
              (execSlot && execSlot.transitionId > 0 ? execSlot.transitionId : 0) ||
              activePairPlanId ||
              activeScheduledTransitionId ||
              ++hybridTransitionSeq;
            clearHybridTriggerTimer();

            if (automixPlannerMode === 'hybrid') {
              if (hp) {
                const exec = mapHybridPlanToExecution(hp, baseXf, player.current_track.duration || 180);
                chosenPreset = exec.preset;
                chosenCurve = exec.curve;
                xfTargetSec = exec.sec;
                cleanupSec = exec.sec;
                activeFxPlan = exec.fxPlan;
                activeTransitionId = resolvedTransitionId;
                if (exec.incomingCueSec > 0.4) {
                  const seekCue = () => {
                    try {
                      if (incoming.currentTime < exec.incomingCueSec) {
                        incoming.currentTime = exec.incomingCueSec;
                      }
                    } catch {
                      // ignore
                    }
                  };
                  if (incoming.readyState >= 1) seekCue();
                  else incoming.addEventListener('loadedmetadata', seekCue, { once: true });
                }
                if (exec.beatmatch) {
                  const beatSec = 60 / Math.max(60, exec.bpmOut);
                  const pos = prevDeck ? prevDeck.currentTime : 0;
                  beatDelaySec = Math.max(0, Math.min(beatSec, beatSec - (pos % beatSec)));
                  xfTargetSec += beatDelaySec;
                  cleanupSec = xfTargetSec;
                  const stretch = Math.max(1, xfTargetSec - beatDelaySec);
                  const applyBeat = () =>
                    audioEngine.beatmatchTransition(incoming, exec.bpmOut, exec.bpmIn, stretch);
                  if (beatDelaySec > 0) setTimeout(applyBeat, beatDelaySec * 1000);
                  else applyBeat();
                } else {
                  audioEngine.cancelBeatmatch(incoming);
                }
                hybridDiag = {
                  ...hybridDiag,
                  plannerMode: 'hybrid',
                  requestedPlanner: 'hybrid',
                  executedPlanner: isMusicalHybridStrategy(hp.strategy) ? 'hybrid' : 'smooth_fade_fallback',
                  analysisReadinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                  analysisReadinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                  planStatus: isMusicalHybridStrategy(hp.strategy) ? 'ready' : 'fallback',
                  planningTimeUs: hp.planningTimeUs,
                  strategy: hp.strategy,
                  fromBpm: hp.fromBpm,
                  toBpm: hp.toBpm,
                  fromCamelot: hp.fromCamelot,
                  toCamelot: hp.toCamelot,
                  confidence: hp.confidence,
                  inStartSec: exec.incomingCueSec,
                  outStartSec: hp.outStartSourceSec,
                  plannedDurationSec: xfTargetSec,
                  activeEffect: chosenPreset,
                  mixingActive: xfTargetSec > 0.1,
                  mixingStartedCtxSec: xfTargetSec > 0.1 ? audioEngine.getClockTime() + beatDelaySec : null,
                  mixingDurationSec: xfTargetSec > 0.1 ? xfTargetSec : null,
                  tempoStretchRatio: exec.targetTempoRatio,
                  fallbackReason: exec.fallbackReason,
                  completedTransitions: hybridDiag.completedTransitions + 1,
                };
                if (mixingEndTimer) clearTimeout(mixingEndTimer);
                if (xfTargetSec > 0.1) {
                  mixingEndTimer = setTimeout(() => {
                    hybridDiag = { ...hybridDiag, mixingActive: false, mixingDurationSec: null };
                    syncHybridDiagWindow();
                  }, Math.round((xfTargetSec + beatDelaySec) * 1000));
                }
                pushTransitionHistory({
                  strategy: hp.strategy,
                  executedPlanner: isMusicalHybridStrategy(hp.strategy) ? 'hybrid' : 'smooth_fade_fallback',
                  requestedRecipe: hp.requestedRecipe?.recipeName ?? null,
                  executedRecipe: hp.executedRecipe ?? null,
                  requestedLoop: hp.requestedLoop ?? hp.requestedRecipe?.loopMode ?? 'None',
                  executedLoop: hp.executedLoop ?? 'None (webaudio no-loop fallback)',
                  readinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                  readinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                  planningTimeUs: hp.planningTimeUs,
                  timingErrorMs: hybridDiag.timingErrorMs,
                  fallbackReason: exec.fallbackReason,
                  timestampMs: Date.now(),
                });
                void api.recordAutomixDiagnosticEvent({
                  timestampMs: Date.now(),
                  eventKind: 'transition_executed',
                  transitionId: resolvedTransitionId,
                  fromTrackId: outgoingTrackForMix?.id ?? null,
                  fromTitle: outgoingTrackForMix?.title ?? null,
                  fromArtist: outgoingTrackForMix?.artist ?? null,
                  toTrackId: player.current_track?.id ?? null,
                  toTitle: player.current_track?.title ?? null,
                  toArtist: player.current_track?.artist ?? null,
                  fromBpm: hp.fromBpm,
                  toBpm: hp.toBpm,
                  fromCamelot: hp.fromCamelot,
                  toCamelot: hp.toCamelot,
                  confidence: hp.confidence,
                  readinessA: hp.fromAnalysisReady ? 'ready' : 'missing',
                  readinessB: hp.toAnalysisReady ? 'ready' : 'missing',
                  requestedPlanner: 'hybrid',
                  plannedStrategy: hp.strategy,
                  executedStrategy: isMusicalHybridStrategy(hp.strategy) ? hp.strategy : 'SmoothFade',
                  plannedDspPreset: exec.preset,
                  actualDspPreset: chosenPreset,
                  inStartSec: exec.incomingCueSec,
                  outStartSec: hp.outStartSourceSec,
                  durationSec: xfTargetSec,
                  stretchRatio: exec.targetTempoRatio,
                  plannedStartSec: execSlot?.plannedStartSec ?? hybridDiag.plannedStartSec,
                  actualStartSec: execSlot?.actualStartSec ?? hybridDiag.actualStartSec,
                  timingErrorMs: execSlot?.timingErrorMs ?? hybridDiag.timingErrorMs,
                  fallbackReason: exec.fallbackReason,
                  cancelReason: null,
                  replanReason: null,
                  analysisRequests: hybridDiag.analysisRequestsCount,
                  cacheHits: null,
                  cacheMisses: null,
                  dedupHits: hybridDiag.dedupHitsCount,
                });
                syncHybridDiagWindow();
                activePairPlanId = 0;
              } else {
                // Hybrid requested, but plan was not ready -> honest SmoothFade without fake BPM/Camelot
                chosenPreset = 'fade';
                chosenCurve = 's-curve';
                xfTargetSec = baseXf;
                cleanupSec = baseXf;
                audioEngine.cancelBeatmatch(incoming);
                hybridDiag = {
                  ...hybridDiag,
                  plannerMode: 'hybrid',
                  requestedPlanner: 'hybrid',
                  executedPlanner: 'smooth_fade_fallback',
                  planStatus: 'fallback',
                  strategy: 'SmoothFade',
                  fromBpm: null,
                  toBpm: null,
                  fromCamelot: null,
                  toCamelot: null,
                  confidence: 0,
                  tempoStretchRatio: 1.0,
                  fallbackReason: hybridDiag.fallbackReason ?? 'Hybrid plan not ready before transition',
                  completedTransitions: hybridDiag.completedTransitions + 1,
                };
                void api.recordAutomixDiagnosticEvent({
                  timestampMs: Date.now(),
                  eventKind: 'transition_executed',
                  transitionId: resolvedTransitionId,
                  fromTrackId: outgoingTrackForMix?.id ?? null,
                  fromTitle: outgoingTrackForMix?.title ?? null,
                  fromArtist: outgoingTrackForMix?.artist ?? null,
                  toTrackId: player.current_track?.id ?? null,
                  toTitle: player.current_track?.title ?? null,
                  toArtist: player.current_track?.artist ?? null,
                  fromBpm: null,
                  toBpm: null,
                  fromCamelot: null,
                  toCamelot: null,
                  confidence: 0,
                  readinessA: hybridDiag.analysisReadinessA,
                  readinessB: hybridDiag.analysisReadinessB,
                  requestedPlanner: 'hybrid',
                  plannedStrategy: hybridDiag.strategy,
                  executedStrategy: 'SmoothFade',
                  plannedDspPreset: 'fade',
                  actualDspPreset: chosenPreset,
                  inStartSec: 0,
                  outStartSec: null,
                  durationSec: xfTargetSec,
                  stretchRatio: 1.0,
                  plannedStartSec: hybridDiag.plannedStartSec,
                  actualStartSec: hybridDiag.actualStartSec,
                  timingErrorMs:
                    hybridDiag.plannedStartSec !== null && hybridDiag.actualStartSec !== null
                      ? computeTimingErrorMs(hybridDiag.plannedStartSec, hybridDiag.actualStartSec)
                      : hybridDiag.timingErrorMs,
                  fallbackReason: hybridDiag.fallbackReason ?? 'Hybrid plan not ready before transition',
                  cancelReason: null,
                  replanReason: null,
                  analysisRequests: hybridDiag.analysisRequestsCount,
                  cacheHits: null,
                  cacheMisses: null,
                  dedupHits: hybridDiag.dedupHitsCount,
                });
                syncHybridDiagWindow();
                activePairPlanId = 0;
              }
            } else {
              // Legacy AutoMix (по умолчанию): учёт spoken/live, BPM, вокала и Camelot
              const plan = planAutoTransition(outgoingTrackForMix, player.current_track, baseXf);
              void api
                .shadowCompareTransition(outgoingTrackForMix, player.current_track, baseXf)
                .catch(() => {});
              chosenPreset = plan.preset;
              chosenCurve = plan.curve;
              xfTargetSec = plan.sec;
              cleanupSec = plan.sec;
              if (plan.incomingCueSec > 0.4) {
                const seekCue = () => {
                  try {
                    if (incoming.currentTime < plan.incomingCueSec) {
                      incoming.currentTime = plan.incomingCueSec;
                    }
                  } catch {
                    // ignore
                  }
                };
                if (incoming.readyState >= 1) seekCue();
                else incoming.addEventListener('loadedmetadata', seekCue, { once: true });
              }
              if (plan.beatmatch) {
                const beatSec = 60 / Math.max(60, plan.bpmOut);
                const pos = prevDeck ? prevDeck.currentTime : 0;
                beatDelaySec = Math.max(0, Math.min(beatSec, beatSec - (pos % beatSec)));
                xfTargetSec += beatDelaySec;
                cleanupSec = xfTargetSec;
                const stretch = Math.max(1, xfTargetSec - beatDelaySec);
                const applyBeat = () => audioEngine.beatmatchTransition(incoming, plan.bpmOut, plan.bpmIn, stretch);
                if (beatDelaySec > 0) setTimeout(applyBeat, beatDelaySec * 1000);
                else applyBeat();
              } else {
                audioEngine.cancelBeatmatch(incoming);
              }
              hybridDiag = {
                ...hybridDiag,
                plannerMode: 'legacy',
                requestedPlanner: 'legacy',
                executedPlanner: 'legacy',
                planStatus: 'ready',
                strategy: `Legacy(${plan.preset})`,
                fromBpm: plan.bpmOut || null,
                toBpm: plan.bpmIn || null,
                inStartSec: plan.incomingCueSec,
                plannedDurationSec: xfTargetSec,
                activeEffect: chosenPreset,
                mixingActive: xfTargetSec > 0.1,
                mixingStartedCtxSec: xfTargetSec > 0.1 ? audioEngine.getClockTime() + beatDelaySec : null,
                mixingDurationSec: xfTargetSec > 0.1 ? xfTargetSec : null,
                fallbackReason: null,
                completedTransitions: hybridDiag.completedTransitions + 1,
              };
              if (mixingEndTimer) clearTimeout(mixingEndTimer);
              if (xfTargetSec > 0.1) {
                mixingEndTimer = setTimeout(() => {
                  hybridDiag = { ...hybridDiag, mixingActive: false, mixingDurationSec: null };
                  syncHybridDiagWindow();
                }, Math.round((xfTargetSec + beatDelaySec) * 1000));
              }
              pushTransitionHistory({
                strategy: `Legacy(${plan.preset})`,
                executedPlanner: 'legacy',
                readinessA: hybridDiag.analysisReadinessA,
                readinessB: hybridDiag.analysisReadinessB,
                planningTimeUs: null,
                timingErrorMs: hybridDiag.timingErrorMs,
                fallbackReason: null,
                timestampMs: Date.now(),
              });
              void api.recordAutomixDiagnosticEvent({
                timestampMs: Date.now(),
                eventKind: 'transition_executed',
                transitionId: activePairPlanId || ++hybridTransitionSeq,
                fromTrackId: outgoingTrackForMix?.id ?? null,
                fromTitle: outgoingTrackForMix?.title ?? null,
                fromArtist: outgoingTrackForMix?.artist ?? null,
                toTrackId: player.current_track?.id ?? null,
                toTitle: player.current_track?.title ?? null,
                toArtist: player.current_track?.artist ?? null,
                fromBpm: plan.bpmOut || null,
                toBpm: plan.bpmIn || null,
                fromCamelot: null,
                toCamelot: null,
                confidence: null,
                readinessA: hybridDiag.analysisReadinessA,
                readinessB: hybridDiag.analysisReadinessB,
                requestedPlanner: 'legacy',
                plannedStrategy: `Legacy(${plan.preset})`,
                executedStrategy: `Legacy(${plan.preset})`,
                plannedDspPreset: plan.preset,
                actualDspPreset: chosenPreset,
                inStartSec: plan.incomingCueSec,
                outStartSec: null,
                durationSec: xfTargetSec,
                stretchRatio: 1.0,
                plannedStartSec: hybridDiag.plannedStartSec,
                actualStartSec: hybridDiag.actualStartSec,
                timingErrorMs: hybridDiag.timingErrorMs,
                fallbackReason: null,
                cancelReason: null,
                replanReason: null,
                analysisRequests: hybridDiag.analysisRequestsCount,
                cacheHits: null,
                cacheMisses: null,
                dedupHits: hybridDiag.dedupHitsCount,
              });
              syncHybridDiagWindow();
            }
          } else {
            audioEngine.cancelBeatmatch(incoming);
          }

          activeDjPreset = chosenPreset;
          if (activeFxPlan) {
            const timedFxPlan = withFxPlanTiming(
              activeFxPlan,
              xfTargetSec,
              beatDelaySec,
              activeTransitionId,
            );
            audioEngine.executeFxPlan(targetDeck, timedFxPlan);
          } else {
            audioEngine.crossfadeTo(targetDeck, xfTargetSec, chosenPreset, chosenCurve, beatDelaySec);
          }
        } else if (isManualSkipHandoff) {
          const wasArmed = activeScheduledTransitionId > 0 || hybridTriggerTimer !== null;
          if (hybridPlanSlots.pendingPlan || hybridPlanSlots.executingPlan) {
            hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'skip');
            pendingHybridPlan = null;
            if (wasArmed) {
              hybridDiag = {
                ...hybridDiag,
                cancelledTransitions: hybridDiag.cancelledTransitions + 1,
                lastCancelReason: 'manual_skip',
              };
              syncHybridDiagWindow();
              void api.recordAutomixDiagnosticEvent({
                timestampMs: Date.now(),
                eventKind: 'transition_cancelled',
                transitionId: activeScheduledTransitionId || null,
                fromTrackId: outgoingTrackForMix?.id ?? null,
                fromTitle: outgoingTrackForMix?.title ?? null,
                fromArtist: outgoingTrackForMix?.artist ?? null,
                toTrackId: player.current_track?.id ?? null,
                toTitle: player.current_track?.title ?? null,
                toArtist: player.current_track?.artist ?? null,
                fromBpm: hybridDiag.fromBpm,
                toBpm: hybridDiag.toBpm,
                fromCamelot: hybridDiag.fromCamelot,
                toCamelot: hybridDiag.toCamelot,
                confidence: hybridDiag.confidence,
                readinessA: hybridDiag.analysisReadinessA,
                readinessB: hybridDiag.analysisReadinessB,
                requestedPlanner: automixPlannerMode,
                plannedStrategy: hybridDiag.strategy,
                executedStrategy: null,
                actualDspPreset: mixConfig.preset,
                inStartSec: null,
                outStartSec: null,
                durationSec: null,
                stretchRatio: null,
                plannedStartSec: hybridDiag.plannedStartSec,
                actualStartSec: null,
                timingErrorMs: null,
                fallbackReason: null,
                cancelReason: 'manual_skip',
                replanReason: null,
                analysisRequests: null,
                cacheHits: null,
                cacheMisses: null,
                dedupHits: null,
              });
              activePairPlanId = 0;
            }
          }
          activeDjPreset = mixConfig.preset;
          audioEngine.cancelBeatmatch(incoming);
          audioEngine.holdManualSkipIncoming(targetDeck);
          const skipGen = switchToken;
          let handoffDone = false;
          const runHandoff = () => {
            if (handoffDone) return;
            handoffDone = true;
            if (skipGen !== switchToken || activeDeck !== targetDeck) {
              audioEngine.restoreDeck(targetDeck);
              audioEngine.restoreDeck(outgoingDeck);
              return;
            }
            const handoffSec = audioEngine.handoffManualSkip(targetDeck, mixConfig.preset, outgoing);
            if (outgoing && !outgoing.paused) {
              clearDeckTimers(outgoingDeck);
              deckCleanupTimers[outgoingDeck] = setTimeout(() => {
                deckCleanupTimers[outgoingDeck] = null;
                if (activeDeck === targetDeck && !outgoing.paused) {
                  outgoing.pause();
                  outgoing.removeAttribute('src');
                }
              }, (handoffSec + 0.08) * 1000);
            }
          };
          const onSkipError = () => {
            if (handoffDone) return;
            handoffDone = true;
            if (skipGen !== switchToken || activeDeck !== targetDeck) return;
            audioEngine.restoreDeck(targetDeck);
            audioEngine.restoreDeck(outgoingDeck);
          };
          incoming.addEventListener('playing', runHandoff, { once: true });
          incoming.addEventListener('error', onSkipError, { once: true });
          cleanupSec = -1; // управляемая очистка после handoffManualSkip
        } else {
          activeDjPreset = mixConfig.preset;
          audioEngine.cancelBeatmatch(incoming);
          audioEngine.crossfadeTo(targetDeck, 0, mixConfig.preset, mixConfig.curve);
        }

        const loadToken = switchToken;
        const expectedUrl = url;
        if (player.is_playing) {
          void audioEngine.resume();
          incoming.play().catch((e) => {
            console.warn('[play] отказ деки', targetDeck, '— ждём canplay:', e);
            incoming.addEventListener(
              'canplay',
              () => {
                if (
                  loadToken === switchToken &&
                  player.is_playing &&
                  activeDeck === targetDeck &&
                  incoming.paused &&
                  incoming.src === expectedUrl
                ) {
                  void audioEngine.resume();
                  void incoming.play().catch(() => {});
                }
              },
              { once: true },
            );
          });
        }

        if (cleanupSec === 0 && outgoing) {
          clearDeckTimers(outgoingDeck);
          outgoing.pause();
          outgoing.removeAttribute('src');
        } else if (cleanupSec > 0 && outgoing) {
          clearDeckTimers(outgoingDeck);
          deckCleanupTimers[outgoingDeck] = setTimeout(() => {
            deckCleanupTimers[outgoingDeck] = null;
            if (activeDeck === targetDeck && !outgoing.paused) {
              outgoing.pause();
              outgoing.removeAttribute('src');
            }
          }, (cleanupSec + 0.15) * 1000);
        }

        if (
          player.is_playing &&
          automixPlannerMode === 'hybrid' &&
          mixConfig.enabled &&
          player.repeat !== 'one' &&
          player.current_track
        ) {
          const upcomingTr = resolveUpcomingTrackForPlan();
          if (upcomingTr && upcomingTr.id !== player.current_track.id) {
            const postHandoffPos = incoming && incoming.src === url ? incoming.currentTime : (player.position_sec ?? 0);
            scheduleHybridPlanForPair(player.current_track, upcomingTr, false, postHandoffPos);
          }
        }
      } else {
        if (audioEngineBackend === 'native') {
          nativeClockTrackId = '';
          nativeClockPlaying = false;
          void api.nativeAudioStop();
        }
        clearDeckTimers('A');
        clearDeckTimers('B');
        audioA.pause();
        audioA.removeAttribute('src');
        audioB.pause();
        audioB.removeAttribute('src');
      }
    } else if (url) {
      if (audioEngineBackend === 'native') {
        nativeClockPlaying = player.is_playing;
        nativeClockAnchorPerfMs = performance.now();
        sendNativePlaying(player.is_playing);
        return;
      }
      const cur = getActiveAudio();
      if (!cur) return;
      cur.volume = toAudioVolume(player.volume);
      if (player.is_playing && cur.paused) {
        void audioEngine.resume();
        cur.play().catch(() => {
          cur.addEventListener(
            'canplay',
            () => {
              if (player.is_playing && cur.paused) {
                void audioEngine.resume();
                void cur.play().catch(() => {});
              }
            },
            { once: true },
          );
        });
      } else if (!player.is_playing && !cur.paused) {
        cur.pause();
      }
    }
  });

  function applyStatePreservingPosition(next: PlayerState) {
    const prevCur = player.current_track;
    const hasActiveAudio =
      audioEngineBackend === 'native'
        ? Boolean(prevCur?.id && next.current_track?.id === prevCur.id)
        : Boolean(player.current_track?.playbackUrl && getActiveAudio());
    const prevNextId = (() => {
      if (!prevCur) return null;
      const idx = player.queue.findIndex((t) => t.id === prevCur.id);
      return idx >= 0 && idx + 1 < player.queue.length ? player.queue[idx + 1]?.id ?? null : null;
    })();

    const patchedCurrent =
      next.current_track &&
      prevCur &&
      next.current_track.id === prevCur.id &&
      !next.current_track.playbackUrl &&
      prevCur.playbackUrl
        ? { ...next.current_track, playbackUrl: prevCur.playbackUrl }
        : next.current_track;

    const merged = hasActiveAudio
      ? { ...next, current_track: patchedCurrent, position_sec: player.position_sec }
      : { ...next, current_track: patchedCurrent };

    const nextNextId = (() => {
      if (!patchedCurrent) return null;
      const idx = merged.queue.findIndex((t) => t.id === patchedCurrent.id);
      return idx >= 0 && idx + 1 < merged.queue.length ? merged.queue[idx + 1]?.id ?? null : null;
    })();

    const modeChanged =
      next.repeat !== player.repeat || next.order_mode !== player.order_mode || next.shuffle !== player.shuffle;
    // Cancel stale preload/armed transition when upcoming track or playback mode changes
    if (modeChanged || (prevNextId && nextNextId !== prevNextId) || (next.repeat === 'one' && (nativeArmedToTrackId || hybridPreloadedNextTrack))) {
      preloadedForTrackId = null;
      hybridPreloadedNextTrack = null;
      nativePreloadedForTrackId = '';
      nativePreloadInFlightForId = '';
      clearHybridTriggerTimer('mode_change');
      clearHybridPrerenderState();
      hybridPlanSlots = {
        ...cancelPendingTransition(hybridPlanSlots, 'mode_change'),
        executingPlan: null,
        planPhase: 'idle',
      };
      pendingHybridPlan = null;
      if (audioEngineBackend === 'native') {
        const wasArmed =
          nativeTransitionPhase === 'Scheduled' ||
          nativeTransitionPhase === 'Mixing' ||
          Boolean(nativeArmedFromTrackId);
        clearNativeArmedTransition();
        if (wasArmed) {
          void api.nativeAudioCancelTransition();
        }
      }
      resetVisualTransition();
      const inactive = activeDeck === 'A' ? audioB : audioA;
      if (inactive && inactive.paused && inactive.src) {
        inactive.removeAttribute('src');
        inactive.load();
      }
    }

    player = merged;
  }

  async function handlePlayTrack(
    track: Track,
    queue?: Track[],
    source?: string,
    orderMode?: import('./lib/types').PlaybackOrderMode,
  ) {
    if (jamRoom.connected) {
      if (!jamRoom.isHost) {
        jam.room.statusText = 'В Jam-комнате треками управляет хост';
        return;
      }
    if (jamRoom.connected && !jamRoom.isHost) return;
      jam.playTrack(track);
      return;
    }
    if (source !== undefined) playSource = source;
    if (seekSaveTimer) {
      clearTimeout(seekSaveTimer);
      seekSaveTimer = null;
    }
    const token = ++switchToken;
    advanceInFlight = false;
    if (audioEngineBackend === 'native') {
      clearNativeArmedTransition();
      void api.nativeAudioCancelTransition();
    } else resetVisualTransition();
    await audioEngine.resume();
    crossfadeTriggeredForId = null;
    if (queue !== undefined) {
      waveActive = false;
    }
    try {
      const next = await api.playTrack(track, queue, undefined, orderMode);
      if (token !== switchToken) return;
      player = next;
    } catch (e) {
      audioEngine.restoreDeck(activeDeck);
      console.error('Ошибка запуска трека:', e);
    }
  }

  function handleCreateRoomJam(
    name: string,
    transport: 'ws' | 'mashiro' | 'lan',
    serverAddr: string,
    invite: string,
    lanPort: number,
    tracks: Track[]
  ) {
    void jam.createRoom(name, transport, serverAddr, invite, lanPort, tracks);
  }

  function handleJoinRoomJam(
    target: string,
    name: string,
    transport: 'ws' | 'mashiro' | 'lan',
    invite: string,
    lanPort: number,
    tracks: Track[]
  ) {
    jam.joinRoom(target, name, transport, invite, lanPort, tracks);
  }

  async function handleStartWave(sourceFilter: import('./lib/types').SourceKind | null, seeds?: string[]) {
    clearNativeArmedTransition();
    const token = ++switchToken;
    await audioEngine.resume();
    const effectiveFilter =
      sourceFilter ?? (enabledSources.length === 1 ? enabledSources[0] : null);
    try {
      const nextState = await api.startMyWave(effectiveFilter, seeds);
      if (token !== switchToken) return;
      player = nextState;
      waveActive = true;
      playSource = null;
      waveTracks = nextState.queue.filter((t) => enabledSources.includes(t.source));
      if (nextState.current_track?.source === 'yandex') {
        void api.rotorTrackStarted(nextState.current_track);
      }
      // Если стартовый батч короткий (≤5 треков), заранее подкачиваем следующий батч
      if (nextState.queue.length <= 5) {
        void api
          .topUpWave()
          .then((st) => {
            if (st.current_track?.id === nextState.current_track?.id && st.queue.length > player.queue.length) {
              player = st;
              waveTracks = st.queue.filter((t) => enabledSources.includes(t.source));
            }
          })
          .catch(() => {});
      }
      void api.getRotorDiagnostics().then((d) => {
        if (d) (window as unknown as Record<string, unknown>).__flowlyRotorDiagnostics = d;
      });
    } catch (e) {
      console.error('Ошибка запуска волны:', e);
    }
  }

  async function handleResetWave() {
    clearNativeArmedTransition();
    const token = ++switchToken;
    await audioEngine.resume();
    waveActive = false;
    waveTracks = [];
    playSource = null;
    const effectiveFilter = enabledSources.length === 1 ? enabledSources[0] : null;
    try {
      const next = await api.resetWaveToLibrary(effectiveFilter);
      if (token !== switchToken) return;
      player = next;
    } catch (e) {
      console.error('Ошибка сброса волны:', e);
    }
  }

  async function handleDislikeTrack(track: Track) {
    // dislike_track в Rust сам фиксирует событие дизлайка и ставит его в rotor_deferred,
    // чтобы не дублировать запись в WaveRecorder.
    clearNativeArmedTransition();
    const token = ++switchToken;
    const nextLiked = new Set(likedIds);
    nextLiked.delete(track.id);
    likedIds = nextLiked;
    likedTracks = likedTracks.filter((t) => t.id !== track.id);
    waveTracks = waveTracks.filter((t) => t.id !== track.id);
    try {
      const next = await api.dislikeTrack(track);
      if (token !== switchToken) return;
      player = next;
      if (waveActive) {
        waveTracks = next.queue.filter((t) => enabledSources.includes(t.source));
      }
    } catch (e) {
      console.error('Ошибка дизлайка:', e);
    }
  }

  let toggleInFlight = false;
  async function handleToggle() {
    if (jamRoom.connected) {
      if (!jamRoom.isHost) {
        jam.room.statusText = 'Паузой в Jam-комнате управляет хост';
        return;
      }
      void jam.togglePlay();
      return;
    }
    if (toggleInFlight) return;
    toggleInFlight = true;
    try {
      if (audioEngineBackend === 'native') {
        const next = await api.togglePlayback();
        applyStatePreservingPosition(next);
        nativeClockPlaying = next.is_playing;
        nativeClockAnchorPerfMs = performance.now();
        sendNativePlaying(next.is_playing);
      } else {
        void audioEngine.resume();
        applyStatePreservingPosition(await api.togglePlayback());
      }
    } finally {
      toggleInFlight = false;
    }
  }

  let pendingManualSkipAt = 0;
  let pendingDuckAt = 0;
  const skipTelemetry = {
    skipToAudioMs: 0,
    urlResolveMs: 0,
    timeToFirstByteMs: 0,
    deckReadyMs: 0,
    preloadHits: 0,
    preloadTotal: 0,
    preloadHitRate: 0,
    silenceGapMs: 0,
  };

  function isFreshSnapshot(next: PlayerState): boolean {
    const curGen = player.queue_generation ?? 0;
    const nextGen = next.queue_generation ?? 0;
    if (nextGen < curGen) return false;
    if (nextGen === curGen && (next.queue_revision ?? 0) < (player.queue_revision ?? 0)) {
      return false;
    }
    return true;
  }

  let pendingSkipIntent = $state(false);

  async function handleNext(manual = false) {
    if (jamRoom.connected) {
      if (jamRoom.isHost && jamRoom.queue.length > 0) {
        jam.advanceNext();
      } else if (!jamRoom.isHost) {
        jam.skip();
      }
      return;
    }
    if (waveActive && player.current_track && player.is_playing) {
      const cur = getActiveAudio();
      const share = cur && cur.duration > 0 ? cur.currentTime / cur.duration : 0;
      const positive = isNaturalEndTransition || share >= 0.7;
      const reason = isNaturalEndTransition
        ? mixConfig.enabled
          ? 'AutoMix'
          : 'trackFinished'
        : manual
          ? 'skip'
          : 'trackFinished';
      const actualListenedSec =
        recapSession.trackId === player.current_track.id
          ? Math.round(recapSession.listenedSec * 10) / 10
          : 0;
      // Не блокируем ручной или авто-скип ожиданием HTTP /plays
      void api.reportWaveFeedback(
        player.current_track,
        positive,
        actualListenedSec,
        reason,
      );
    }
    if (seekSaveTimer) {
      clearTimeout(seekSaveTimer);
      seekSaveTimer = null;
    }
    if (manual) {
      pendingManualSkipAt = performance.now();
      pendingDuckAt = 0;
      pendingSkipIntent = true;
      clearHybridTriggerTimer('skip');
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'skip');
      if (audioEngineBackend === 'native') {
        const wasTransitionActive =
          nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing';
        clearNativeArmedTransition();
        if (wasTransitionActive) {
          void api.nativeAudioCancelTransition();
        }
      } else {
        resetVisualTransition();
      }
    }
    const token = ++switchToken;
    advanceInFlight = true;
    try {
      const prevLen = player.queue.length;
      const ipcStart = performance.now();
      let next = await api.nextTrack(manual);
      if (manual) {
        skipTelemetry.urlResolveMs = Math.round(performance.now() - ipcStart);
      }
      if (token !== switchToken) {
        console.info(`[advance] результат ${token} отброшен — пришёл более новый запрос`);
        return;
      }
      let resolvedNext = next;
      const maxAutoRetries = !manual && waveActive ? 2 : 0;
      for (let retry = 0; retry <= maxAutoRetries; retry++) {
        if (waveActive && !resolvedNext.is_playing && (!manual || pendingSkipIntent)) {
          try {
            const topped = await api.topUpWave();
            if (token !== switchToken) return;
            const curIdx = topped.queue.findIndex((t) => t.id === topped.current_track?.id);
            if (curIdx >= 0 && curIdx + 1 < topped.queue.length && (!manual || pendingSkipIntent)) {
              resolvedNext = await api.nextTrack(manual);
              if (token !== switchToken) return;
            }
          } catch {
            // bounded retry below
          }
        }
        if (resolvedNext.is_playing || retry === maxAutoRetries) break;
        await new Promise((r) => setTimeout(r, 400 * (retry + 1)));
        if (token !== switchToken) return;
        try {
          resolvedNext = await api.nextTrack(manual);
          if (token !== switchToken) return;
        } catch (retryErr) {
          if (retry === maxAutoRetries - 1) throw retryErr;
        }
      }
      pendingSkipIntent = false;
      if (!isFreshSnapshot(resolvedNext)) {
        advanceInFlight = false;
        return;
      }
      console.info(
        `[advance] применён: "${resolvedNext.current_track?.title}" (manual=${manual}, pos=${resolvedNext.position_sec}s)`
      );
      player = resolvedNext;
      // Сброс строго после player=next (в той же синхронной секции): эффект
      // переключения дек отработает раньше, чем сможет прийти внешнее событие
      advanceInFlight = false;
      if (!waveActive && player.repeat === 'off' && resolvedNext.queue.length > prevLen) {
        waveActive = true;
      }
      if (waveActive) {
        waveTracks = resolvedNext.queue;
        // trackStarted в rotor-сессию — сервер знает, что играет
        if (resolvedNext.current_track?.source === 'yandex') {
          void api.rotorTrackStarted(resolvedNext.current_track);
        }
        // Заранее подкачиваем волну в фоне, когда остаётся ≤4 треков
        const currIdx = resolvedNext.queue.findIndex((t) => t.id === resolvedNext.current_track?.id);
        const remaining = currIdx >= 0 ? resolvedNext.queue.length - currIdx - 1 : 0;
        if (remaining <= 4) {
          void api
            .topUpWave()
            .then((st) => {
              if (
                isFreshSnapshot(st) &&
                st.current_track?.id === resolvedNext.current_track?.id &&
                (st.queue.length !== resolvedNext.queue.length ||
                  st.queue[st.queue.length - 1]?.id !== resolvedNext.queue[resolvedNext.queue.length - 1]?.id)
              ) {
                player = st;
                waveTracks = st.queue;
              }
            })
            .catch(() => {});
        }
      }
    } catch (e) {
      if (!manual && waveActive && token === switchToken) {
        for (let retry = 0; retry < 2; retry++) {
          await new Promise((r) => setTimeout(r, 450 * (retry + 1)));
          if (token !== switchToken) return;
          try {
            const recovered = await api.nextTrack(false);
            if (token !== switchToken) return;
            if (recovered.is_playing && isFreshSnapshot(recovered)) {
              player = recovered;
              advanceInFlight = false;
              if (waveActive) {
                waveTracks = recovered.queue;
                if (recovered.current_track?.source === 'yandex') {
                  void api.rotorTrackStarted(recovered.current_track);
                }
              }
              return;
            }
          } catch {
            // continue bounded retries
          }
        }
      }
      if (token === switchToken) {
        advanceInFlight = false;
        audioEngine.restoreDeck(activeDeck);
      }
      console.error('Ошибка переключения вперёд:', e);
    }
  }

  // --- Режим совместного прослушивания (Jam Room / WebSocket Relay) ---
  const jam = createJamStore({
    getPlayer: () => player,
    setPlayer: (next) => (player = next),
    applyStatePreservingPosition,
    getActiveAudio: () => getActiveAudio() ?? null,
    getSources: () => sources,
    getUsername: () => sbProfile?.username,
    setPlaySource: (src) => (playSource = src),
    setWaveActive: (v) => (waveActive = v),
    isAdvanceInFlight: () => advanceInFlight,
  });
  const jamRoom = $derived(jam.room);

  // Подпись «откуда играет» на главной: комната > явный источник (тренды/поиск/плейлист…) > волна > коллекция
  const npSourceLabel = $derived(
    jamRoom.connected
      ? 'Из комнаты'
      : (playSource ?? (waveActive ? 'Из волны' : 'Из коллекции')),
  );

  $effect(() => {
    // Локдаун: в комнате разрешены только главная, Jam-комната, эквалайзер, профиль и настройки
    if (jamRoom.connected) {
      if (activeArtist) {
        activeArtist = null;
      }
      if (!['details', 'room', 'equalizer', 'settings'].includes(activeTab)) {
        activeTab = 'details';
      }
    }
  });

  async function cyclePlaybackMode() {
    if (waveActive) {
      applyStatePreservingPosition(await api.cycleRepeat());
      return;
    }
    if (!player.shuffle && player.repeat === 'off') {
      applyStatePreservingPosition(await api.cycleRepeat());
    } else if (!player.shuffle && player.repeat === 'all') {
      applyStatePreservingPosition(await api.cycleRepeat());
    } else if (!player.shuffle && player.repeat === 'one') {
      await api.cycleRepeat();
      applyStatePreservingPosition(await api.setPlaybackOrderMode('shuffle'));
    } else if (player.order_mode === 'shuffle' || (player.shuffle && player.order_mode !== 'smartMix')) {
      applyStatePreservingPosition(await api.setPlaybackOrderMode('smartMix'));
    } else {
      let st = await api.setPlaybackOrderMode('original');
      while (st.repeat !== 'off') {
        st = await api.cycleRepeat();
      }
      applyStatePreservingPosition(st);
    }
  }

  const playbackModeInfo = $derived.by(() => {
    if (player.order_mode === 'smartMix') {
      return { icon: 'smart-mix', label: 'Smart Mix (умный порядок)', active: true };
    }
    if (player.shuffle || player.order_mode === 'shuffle') {
      return { icon: 'shuffle-bold', label: 'Шафл (Shuffle)', active: true };
    }
    if (player.repeat === 'one') return { icon: 'repeat-one-bold', label: 'Повтор 1 (Repeat One)', active: true };
    if (player.repeat === 'all') return { icon: 'repeat-bold', label: 'Повтор (Repeat All)', active: true };
    return { icon: 'repeat-linear', label: 'По порядку (Sequential)', active: false };
  });

  let lastPrevClickAt = 0;

  async function restartCurrentTrackFromPrev() {
    const token = switchToken;
    const trackId = player.current_track?.id ?? '';
    pendingManualSkipAt = 0;
    pendingDuckAt = 0;
    if (audioEngineBackend === 'native') {
      const wasTransitionActive =
        nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing';
      clearNativeArmedTransition();
      clearHybridTriggerTimer('seek');
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'seek');
      if (wasTransitionActive) {
        void api.nativeAudioCancelTransition();
      }
      nativeClockAnchorPosSec = 0;
      nativeClockAnchorPerfMs = performance.now();
      player.position_sec = 0;
      nativeSeekInFlightCount += 1;
      try {
        const d = await api.nativeAudioSeek(0);
        if (token !== switchToken || (player.current_track?.id ?? '') !== trackId) return;
        if (d) {
          nativeConfirmedSeekSeq = Math.max(nativeConfirmedSeekSeq, d.seekSeq);
          nativeClockAnchorPosSec = Number.isFinite(d.positionSec) ? Math.max(0, d.positionSec) : 0;
          nativeClockAnchorPerfMs = performance.now();
        }
      } finally {
        nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
      }
      if (token !== switchToken || (player.current_track?.id ?? '') !== trackId) return;
      void api.seekTo(0);
    } else {
      resetVisualTransition();
      clearHybridTriggerTimer('seek');
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'seek');
      const cur = getActiveAudio();
      if (cur) cur.currentTime = 0;
      player.position_sec = 0;
      void api.seekTo(0);
    }
  }

  async function handlePrev() {
    if (jamRoom.connected && !jamRoom.isHost) {
      jamRoom.statusText = 'В Jam-комнате переключением управляет хост';
      return;
    }
    if (!player.current_track) return;

    const nowMs = performance.now();
    const hasPreviousTrack = waveActive || player.queue.length > 1;
    const action = decidePrevAction({
      positionSec: player.position_sec,
      lastPrevPressAtMs: lastPrevClickAt,
      nowMs,
      hasPreviousTrack,
    });

    if (action === 'restart') {
      lastPrevClickAt = nowMs;
      await restartCurrentTrackFromPrev();
      return;
    }

    lastPrevClickAt = 0;
    const prevTrackId = player.current_track.id;
    // Ручное «Назад»: синхронизированный handoff при готовности входящей деки без преждевременного приглушения
    pendingManualSkipAt = nowMs;
    pendingDuckAt = 0;
    if (audioEngineBackend === 'native') {
      const wasTransitionActive =
        nativeTransitionPhase === 'Scheduled' || nativeTransitionPhase === 'Mixing';
      clearNativeArmedTransition();
      clearHybridTriggerTimer('skip');
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'skip');
      if (wasTransitionActive) {
        void api.nativeAudioCancelTransition();
      }
    } else {
      resetVisualTransition();
      clearHybridTriggerTimer('skip');
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'skip');
    }
    if (seekSaveTimer) {
      clearTimeout(seekSaveTimer);
      seekSaveTimer = null;
    }
    advanceInFlight = false;
    const token = ++switchToken;
    try {
      const next = await api.prevTrack();
      if (token !== switchToken) {
        return;
      }
      if (!isFreshSnapshot(next)) return;
      if (next.current_track?.id === prevTrackId) {
        pendingManualSkipAt = 0;
        await restartCurrentTrackFromPrev();
        return;
      }
      player = next;
    } catch (e) {
      pendingManualSkipAt = 0;
      pendingDuckAt = 0;
      if (token === switchToken) {
        audioEngine.restoreDeck(activeDeck);
      }
      console.error('Ошибка переключения назад:', e);
    }
  }

  // --- Восстановление зависшей деки ---
  let stallWatchLastTime = -1;
  let stallWatchFrozenTicks = 0;
  let stallPausedTicks = 0;
  let stallAttempts: Record<string, number> = {};

  async function handleDeckStall(deck: 'A' | 'B', reason: string) {
    if (audioEngineBackend === 'native') return;
    const cur = deck === 'A' ? audioA : audioB;
    const tr = player.current_track;
    if (!cur || !player.is_playing || !tr?.playbackUrl) return;
    // Ошибка/зависание на ФОНОВОЙ деке (пре-лоад следующего трека, уборка после
    // кроссфейда) — не трогаем: перехват activeDeck давал двойное воспроизведение
    // и скачки позиции. Тихо глушим фоновую деку и продолжаем играть.
    if (deck !== activeDeck) {
      console.warn(`[deck ${deck}] фоновой деке стало плохо (${reason}) — глушу, активная дека не тронута`);
      try {
        cur.pause();
        cur.removeAttribute('src');
      } catch {
        // ignore
      }
      return;
    }
    const attempts = stallAttempts[tr.id] ?? 0;
    if (isOffline && attempts >= 1) {
      stallAttempts[tr.id] = attempts + 1;
      const nextLocal = player.queue.find((q) => q.id !== tr.id && q.source === 'local');
      if (nextLocal) {
        const stallToken = ++switchToken;
        const nextSnap = await api.playTrack(nextLocal, player.queue);
        if (stallToken === switchToken) player = nextSnap;
      } else {
        try {
          player = await api.togglePlayback();
        } catch {
          // ignore
        }
      }
      return;
    }
    if (attempts >= 2) {
      stallAttempts[tr.id] = attempts + 1;
      // Пробуем автоматически подхватить этот же трек с другого источника
      const altSource = tr.source === 'yandex' ? 'soundcloud' : 'yandex';
      const altConnected = sources.some((s) => s.source === altSource && s.auth.connected);
      if (altConnected && tr.source !== 'local') {
        try {
          const res = await api.searchGrouped(`${tr.artist} ${tr.title}`, altSource);
          const alt = res.flatMap((g) => g.tracks).find((c) => c.source === altSource && c.id !== tr.id);
          if (alt) {
            console.info(`[deck ${deck}] авто-фолбэк "${tr.title}" на ${altSource}`);
            const altToken = ++switchToken;
            const nextSnap = await api.playTrack(alt, player.queue);
            if (altToken === switchToken) player = nextSnap;
            return;
          }
        } catch {
          // fallback failed -> advance to next track
        }
      }
      console.error(`[deck ${deck}] зависание трека "${tr.title}" не устранилось, переключаюсь`);
      void handleNext();
      return;
    }
    stallAttempts[tr.id] = attempts + 1;

    const err = cur.error;
    console.error(
      `[deck ${deck}] восстановление (${reason}, попытка ${attempts + 1}):`,
      'error=', err && `${err.code} ${err.message}`,
      '| networkState=', cur.networkState,
      '| readyState=', cur.readyState
    );

    try {
      // Подмена цензуры сохраняется и при восстановлении деки: без неё стал-рестарт
      // вернул бы цензурную версию посреди прослушивания
      const replacement = censorSourceFor(tr);
      let rawUrl = replacement ?? tr.playbackUrl;
      if (!replacement) {
        try {
          const fresh = await api.revalidatePlaybackUrl(tr);
          if (fresh) rawUrl = fresh;
        } catch (e) {
          console.error('[deck] пере-резолв не удался, пробуем прежний URL:', e);
        }
      }

      const proxy =
        audioProxyPort > 0 && rawUrl.startsWith('local://')
          ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(rawUrl.slice(8))}`
          : audioProxyPort > 0 && rawUrl.startsWith('http')
            ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${tr.source}&url=${encodeURIComponent(rawUrl)}`
            : rawUrl;
      const sep = proxy.includes('?') ? '&' : '?';
      const bustUrl = `${proxy}${sep}_r=${Date.now()}`;

      stallWatchLastTime = -1;
      stallWatchFrozenTicks = 0;
      clearDeckTimers(deck);
      activeDeck = deck;
      cur.src = bustUrl;
      cur.volume = toAudioVolume(player.volume);
      audioEngine.resume();
      audioEngine.crossfadeTo(deck, 0, mixConfig.preset, mixConfig.curve);
      // Зависший play() (сборка HLS не отвечает) не должен вечно ждать:
      // гоним его с таймаутом, попытки идут дальше, потом — переход
      await Promise.race([
        cur.play(),
        new Promise((_, reject) =>
          setTimeout(() => reject(new Error('play() таймаут 12с — источник не отвечает')), 12000),
        ),
      ]);
      console.info(`[deck ${deck}] воспроизведение восстановлено`);
    } catch (e) {
      console.error(`[deck ${deck}] восстановление не помогло:`, e);
    }
  }

  async function handleTrackEnded(deck: 'A' | 'B') {
    if (audioEngineBackend === 'native') return;
    if (deck !== activeDeck) return;
    if (sleepOnTrackEnd) {
      clearSleepTimer(true);
      if (player.is_playing) {
        await handleToggle();
      }
      return;
    }
    const cur = getActiveAudio();
    if (player.repeat === 'one' && cur) {
      recapSession = {
        trackId: player.current_track?.id ?? null,
        lastTickMs: Date.now(),
        listenedSec: 0,
        recorded: false,
      };
      cur.currentTime = 0;
      player.position_sec = 0;
      cur.play().catch(() => {});
      return;
    }
    // Переход уже выполняется (кроссфейд-триггер/кнопка) — гасим stale-событие.
    // В отличие от старого guard по crossfadeTriggeredForId, после НЕУДАВШЕГОСЯ
    // перехода ended-ретраит handleNext вместо залипания в тишине до конца трека.
    if (advanceInFlight) return;
    isNaturalEndTransition = true;
    if (automixPlannerMode === 'hybrid' && mixConfig.enabled && player.current_track) {
      const nextTr = resolveUpcomingTrackForPlan();
      const actSec = cur?.currentTime ?? 0;
      const lockRes = lockExecutingTransition(hybridPlanSlots, {
        fromTrackId: player.current_track.id,
        toTrackId: nextTr?.id ?? null,
        fromDeck: activeDeck,
        toDeck: activeDeck === 'A' ? 'B' : 'A',
        queueGeneration: player.queue_revision ?? 0,
        fallbackTransitionId: activePairPlanId || activeScheduledTransitionId || ++hybridTransitionSeq,
        plannedStartSec: hybridDiag.plannedStartSec,
        actualStartSec: Math.round(actSec * 1000) / 1000,
        timingErrorMs: hybridDiag.timingErrorMs,
      });
      hybridPlanSlots = lockRes.nextState;
      pendingHybridPlan = hybridPlanSlots.pendingPlan;
    }
    console.info(
      `[advance] трек закончился (ended) → next: "${player.current_track?.title}" pos=${player.position_sec}s / dur=${player.current_track?.duration}s`
    );
    await handleNext();
  }

  let recapSession = {
    trackId: null as string | null,
    lastTickMs: 0,
    listenedSec: 0,
    recorded: false,
  };

  function handleDeckTimeUpdate(deck: 'A' | 'B', el: HTMLAudioElement) {
    if (audioEngineBackend === 'native') return;
    if (deck !== activeDeck || Number.isNaN(el.currentTime)) return;
    if (abLoop.a !== null && abLoop.b !== null && abLoop.b > abLoop.a + 0.3 && el.currentTime >= abLoop.b) {
      el.currentTime = abLoop.a;
    }
    const nextSec = Math.floor(el.currentTime);
    if (player.position_sec !== nextSec) {
      player.position_sec = nextSec;
    }

    // Трекинг фактического времени прослушивания и локальных прослушиваний
    const curTrack = player.current_track;
    listeningTracker.update({
      track: curTrack,
      positionSec: el.currentTime,
      isPlaying: Boolean(curTrack && player.is_playing && !el.paused),
      nowMs: Date.now(),
    });
    if (curTrack && player.is_playing && !el.paused) {
      const now = Date.now();
      if (recapSession.trackId !== curTrack.id) {
        recapSession = { trackId: curTrack.id, lastTickMs: now, listenedSec: 0, recorded: false };
      } else {
        const dt = Math.min(2, Math.max(0, (now - recapSession.lastTickMs) / 1000));
        recapSession.lastTickMs = now;
        recapSession.listenedSec += dt;
      }
    }

    // Предзагрузка следующего трека в свободную деку за 14 секунд до конца
    const trackId = player.current_track?.id ?? null;
    if (
      !(jamRoom.connected && !jamRoom.isHost) &&
      player.is_playing &&
      player.repeat !== 'one' &&
      trackId &&
      !webPreloadInFlightForId &&
      preloadedForTrackId !== trackId &&
      Number.isFinite(el.duration) &&
      el.duration > 18 &&
      el.duration - el.currentTime <= 14
    ) {
      webPreloadInFlightForId = trackId;
      api
        .preloadNextTrack()
        .then((nextTr) => {
          if (!nextTr || player.current_track?.id !== trackId) return;
          hybridPreloadedNextTrack = nextTr;
          if (automixPlannerMode === 'hybrid' && mixConfig.enabled) {
            scheduleHybridPlanForPair(player.current_track, nextTr, false);
          }
          const nextReplacement = censorSourceFor(nextTr);
          const nextRaw = nextReplacement ?? nextTr.playbackUrl;
          if (!nextRaw) return;
          const inactive = activeDeck === 'A' ? audioB : audioA;
          if (!inactive || !inactive.paused) return;
          preloadedForTrackId = trackId;
          void api.protectNextQueueEntry();
          const nextProxy =
            audioProxyPort > 0 && nextRaw.startsWith('local://')
              ? `http://127.0.0.1:${audioProxyPort}/local?path=${encodeURIComponent(nextRaw.slice(8))}`
              : audioProxyPort > 0 && nextRaw.startsWith('http')
                ? `http://127.0.0.1:${audioProxyPort}/proxy?source=${nextTr.source}&url=${encodeURIComponent(nextRaw)}`
                : nextRaw;
          inactive.preload = 'auto';
          inactive.src = nextProxy;
          hybridPreloadedNextTrack = nextTr;
          hybridDiag = { ...hybridDiag, preloadReady: true };
          syncHybridDiagWindow();
          if (player.current_track && (mixConfig.enabled || player.order_mode === 'smartMix')) {
            void api.analyzeTrackV2(withEffectiveAudio(player.current_track), 'current').catch(() => {});
          }
          inactive.addEventListener(
            'canplaythrough',
            () => {
              if (automixPlannerMode === 'hybrid' && player.current_track?.id === trackId && hybridDiag.analysisReadinessB !== 'ready') {
                void api.analyzeTrackV2(withEffectiveAudio(nextTr), 'next').then((snap) => {
                  if (snap) injectV2AnalysisSnapshot(snap);
                }).catch(() => {});
              }
            },
            { once: true },
          );
          if (automixPlannerMode === 'hybrid' && mixConfig.enabled && player.current_track?.id === trackId) {
            scheduleHybridPlanForPair(player.current_track, nextTr);
          }
          const inactiveDeck: 'A' | 'B' = activeDeck === 'A' ? 'B' : 'A';
          const effNext = withEffectiveAudio(nextTr);
          const isNextReplaced = effNext !== nextTr;
          const nextKey =
            isNextReplaced && effNext.playbackUrl
              ? `${effNext.source}:${effNext.id}:${effNext.playbackUrl.slice(-16)}`
              : `${effNext.source}:${effNext.id}`;
          const targetLufs = effects.loudness_target_lufs ?? -14;
          const cachedNextLufs =
            loudnessMemoryCache.get(nextKey) ??
            (!isNextReplaced ? loudnessMemoryCache.get(`${nextTr.source}:${nextTr.id}`) : undefined);
          if (!effects.normalize_volume) {
            audioEngine.setDeckNormalization(inactiveDeck, null);
          } else if (typeof cachedNextLufs === 'number' && Number.isFinite(cachedNextLufs)) {
            const tp =
              loudnessTruePeakCache.get(nextKey) ??
              (!isNextReplaced ? loudnessTruePeakCache.get(`${nextTr.source}:${nextTr.id}`) : undefined) ??
              0;
            audioEngine.setDeckNormalization(inactiveDeck, nextKey, calcGainLinearFromLufs(cachedNextLufs, targetLufs, tp));
          } else {
            audioEngine.setDeckNormalization(inactiveDeck, nextKey, COLD_CACHE_PROVISIONAL_GAIN);
            api
              .analyzeTrackLoudness(effNext, targetLufs)
              .then((res) => {
                loudnessMemoryCache.set(nextKey, res.integrated_lufs);
                if (res.true_peak > 0) loudnessTruePeakCache.set(nextKey, res.true_peak);
                if (effects.normalize_volume) {
                  audioEngine.applyDeckNormalizationGain(inactiveDeck, nextKey, res.gain_linear, true);
                }
              })
              .catch(() => {});
          }
        })
        .catch(() => {})
        .finally(() => {
          if (webPreloadInFlightForId === trackId) webPreloadInFlightForId = '';
        });
      // Мульти-прогрев: собираем HLS следующих 2-3 треков цепочки в кэш,
      // чтобы переходы не ждали загрузки сегментов
      void api.warmUpNextTracks(3);
    }

    // Cancel stale scheduled trigger on pause or queue_revision change
    if (!player.is_playing) {
      hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'pause');
      clearHybridTriggerTimer('pause');
    } else if (
      (activeScheduledTransitionId > 0 && activePlannedQueueRev !== (player.queue_revision ?? 0)) ||
      (hybridPlanSlots.pendingPlan && hybridPlanSlots.pendingQueueGeneration !== (player.queue_revision ?? 0))
    ) {
      const curRev = player.queue_revision ?? 0;
      const nextAfterRev = resolveUpcomingTrackForPlan();
      if (
        hybridPlanSlots.pendingPlan &&
        nextAfterRev &&
        nextAfterRev.id === hybridPlanSlots.pendingPlan.toTrackId
      ) {
        hybridPlanSlots = { ...hybridPlanSlots, pendingQueueGeneration: curRev };
        activePlannedQueueRev = curRev;
      } else {
        hybridPlanSlots = cancelPendingTransition(hybridPlanSlots, 'queue_change', curRev);
        pendingHybridPlan = hybridPlanSlots.pendingPlan;
        clearHybridTriggerTimer('queue_change');
        if (automixPlannerMode === 'hybrid' && mixConfig.enabled && player.current_track && nextAfterRev) {
          scheduleHybridPlanForPair(player.current_track, nextAfterRev, true);
        }
      }
    }

    // Auto-Mix / Crossfade за N секунд до конца трека (или по Hybrid outStartSourceSec + AudioContext clock)
    const xf = effectiveCrossfadeSec() + (mixConfig.preset === 'auto' ? 2.5 : 0);
    const expectedDur = player.current_track?.duration ?? 0;
    const hasMatchingPlan =
      automixPlannerMode === 'hybrid' &&
      pendingHybridPlan &&
      pendingHybridPlan.fromTrackId === trackId &&
      Number.isFinite(el.duration) &&
      hybridPlanSlots.lockedPlannedTriggerSec !== null;

    const plannedStartAt =
      activeScheduledTransitionId > 0
        ? activePlannedSourceSec
        : hasMatchingPlan && hybridPlanSlots.lockedPlannedTriggerSec !== null
          ? hybridPlanSlots.lockedPlannedTriggerSec
          : Number.isFinite(el.duration)
            ? Math.max(0, el.duration - xf)
            : 0;

    const roundedPlanned = Math.round(plannedStartAt * 100) / 100;
    if (
      !seekReplanPending &&
      Number.isFinite(el.duration) &&
      el.duration > 4 &&
      (hybridDiag.plannedTriggerSec === null || Math.abs(hybridDiag.plannedTriggerSec - roundedPlanned) >= 0.05)
    ) {
      hybridDiag = {
        ...hybridDiag,
        plannedTriggerSec: roundedPlanned,
        plannedDurationSec: hasMatchingPlan
          ? (hybridDiag.plannedDurationSec ?? Math.round(xf * 100) / 100)
          : Math.round(xf * 100) / 100,
        transitionId: activeScheduledTransitionId || hybridTransitionSeq,
      };
      syncHybridDiagWindow();
    }

    const shouldTriggerAutoMix =
      hasMatchingPlan
        ? el.currentTime >= plannedStartAt
        : el.duration - el.currentTime <= xf;

    const fireAutoMixTrigger = (expectedTransitionId?: number) => {
      if (
        !mixConfig.enabled ||
        crossfadeTriggeredForId === trackId ||
        !player.is_playing ||
        player.current_track?.id !== trackId
      ) {
        return;
      }
      if (expectedTransitionId && expectedTransitionId !== activeScheduledTransitionId) {
        return;
      }
      const ctxNow = audioEngine.getClockTime();
      const actSec = el.currentTime;
      const errMs =
        expectedTransitionId && activePlannedCtxSec > 0
          ? computeTimingErrorMs(activePlannedCtxSec, ctxNow)
          : computeTimingErrorMs(plannedStartAt, actSec);
      clearHybridTriggerTimer();
      crossfadeTriggeredForId = trackId;
      isNaturalEndTransition = true;
      const roundedActual = Math.round(actSec * 1000) / 1000;
      const roundedPlannedStart = Math.round(plannedStartAt * 1000) / 1000;
      const nextTrForLock = resolveUpcomingTrackForPlan();
      const lockRes = lockExecutingTransition(hybridPlanSlots, {
        fromTrackId: trackId,
        toTrackId: nextTrForLock?.id ?? null,
        fromDeck: activeDeck,
        toDeck: activeDeck === 'A' ? 'B' : 'A',
        queueGeneration: player.queue_revision ?? 0,
        fallbackTransitionId: activePairPlanId || expectedTransitionId || ++hybridTransitionSeq,
        plannedStartSec: roundedPlannedStart,
        actualStartSec: roundedActual,
        timingErrorMs: errMs,
      });
      hybridPlanSlots = lockRes.nextState;
      pendingHybridPlan = hybridPlanSlots.pendingPlan;
      hybridDiag = {
        ...hybridDiag,
        plannedStartSec: roundedPlannedStart,
        actualStartSec: roundedActual,
        timingErrorMs: errMs,
      };
      syncHybridDiagWindow();
      console.info(
        `[advance] кроссфейд-триггер (${automixPlannerMode}) → next: "${player.current_track?.title}" pos=${Math.round(actSec)}/${Math.round(el.duration)}s (осталось ${(el.duration - actSec).toFixed(1)}s, err=${errMs}ms)`
      );
      handleNext();
    };

    if (
      xf > 0 &&
      !(jamRoom.connected && !jamRoom.isHost) &&
      player.is_playing &&
      player.repeat !== 'one' &&
      trackId &&
      crossfadeTriggeredForId !== trackId &&
      Number.isFinite(el.duration) &&
      el.duration >= Math.max(xf + 4, expectedDur * 0.5)
    ) {
      if (shouldTriggerAutoMix) {
        fireAutoMixTrigger();
      } else if (!hybridTriggerTimer && plannedStartAt > el.currentTime && plannedStartAt - el.currentTime <= 4.0) {
        const delaySec = computeAudioClockDelaySec(plannedStartAt, el.currentTime, el.playbackRate || 1);
        const tid = ++hybridTransitionSeq;
        activeScheduledTransitionId = tid;
        activePlannedSourceSec = plannedStartAt;
        activePlannedCtxSec = audioEngine.getClockTime() + delaySec;
        activePlannedQueueRev = player.queue_revision ?? 0;
        hybridTriggerTimer = setTimeout(() => {
          hybridTriggerTimer = null;
          fireAutoMixTrigger(tid);
        }, Math.max(0, Math.round(delaySec * 1000)));
      }
    }
  }

  let seekSaveTimer: ReturnType<typeof setTimeout> | null = null;

  async function handleSeekVal(val: number) {
    const incomingDisplayed = Boolean(
      visualTransition.active && visualTransition.toTrack && visualTransition.progress >= 0.5,
    );
    const wasArmed =
      activeScheduledTransitionId > 0 ||
      hybridTriggerTimer !== null ||
      Boolean(hybridPlanSlots.executingPlan) ||
      Boolean(nativeArmedFromTrackId);
    clearHybridTriggerTimer();

    // Если отображается входящий трек (вторая половина AutoMix-перехода), завершаем переход и перематываем его без отката UI
    if (incomingDisplayed && visualTransition.toTrack) {
      const toTr = visualTransition.toTrack;
      const fromTr = player.current_track;
      clearNativeArmedTransition();
      clearHybridPrerenderState();
      if (fromTr) {
        const consumedExec = consumeExecutingTransition(hybridPlanSlots, fromTr.id, toTr.id);
        hybridPlanSlots = consumedExec.nextState;
      } else {
        hybridPlanSlots = { ...hybridPlanSlots, executingPlan: null, pendingPlan: null, planPhase: 'idle' };
      }
      pendingHybridPlan = hybridPlanSlots.pendingPlan;
      seekReplanPending = false;
      nativeScheduledTransitionTrackId = toTr.id;
      nativeScheduledFromTrackId = '';
      nativePreloadedForTrackId = '';
      nativePreloadInFlightForId = '';
      nativeEofAdvanceTrackId = '';
      const nextDeck: 'A' | 'B' = nativeActiveDeck === 'A' ? 'B' : 'A';
      if (audioEngineBackend === 'native') {
        nativeActiveDeck = nextDeck;
        nativeClockDeck = nextDeck;
        nativeClockTrackId = toTr.id;
        nativeClockAnchorPosSec = Math.max(0, val);
        nativeClockAnchorPerfMs = performance.now();
      }
      // Сначала переключаем current_track на входящий трек, затем сбрасываем visualTransition — ноль отката метаданных/обложки/waveform
      player = {
        ...player,
        current_track: toTr,
        position_sec: Math.max(0, val),
        is_playing: true,
      };
      resetVisualTransition();

      if (audioEngineBackend === 'native') {
        const reqId = ++nativeSeekRequestId;
        if (nativeSeekDebounceTimer) {
          clearTimeout(nativeSeekDebounceTimer);
          nativeSeekDebounceTimer = null;
          nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
        }
        nativeSeekInFlightCount += 1;
        void api
          .nativeAudioCompleteTransitionAndSeek(val)
          .then((d) => {
            if (d) {
              nativeConfirmedSeekSeq = Math.max(nativeConfirmedSeekSeq, d.seekSeq);
              if (reqId === nativeSeekRequestId) {
                nativeClockAnchorPosSec = Number.isFinite(d.positionSec) ? Math.max(0, d.positionSec) : val;
                nativeClockAnchorPerfMs = performance.now();
              }
            }
          })
          .finally(() => {
            nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
          });
      }
      if (seekSaveTimer) clearTimeout(seekSaveTimer);
      seekSaveTimer = setTimeout(async () => {
        try {
          isNaturalEndTransition = true;
          const synced = await api.nextTrack(false);
          if (synced.current_track?.id === toTr.id) {
            player = {
              ...synced,
              position_sec: Math.max(0, val),
            };
            if (waveActive) {
              waveTracks = synced.queue;
              if (synced.current_track?.source === 'yandex') {
                void api.rotorTrackStarted(synced.current_track);
              }
            }
            const nextPos = await api.seekTo(val);
            if (audioEngineBackend !== 'native') {
              player.position_sec = nextPos;
            }
          }
        } catch {
          // ignore transient ipc errors
        }
      }, 60);
      return;
    }

    const curTr = player.current_track;
    const curPlan = hybridPlanSlots.pendingPlan;
    const curXf = effectiveCrossfadeSec() + (mixConfig.preset === 'auto' ? 2.5 : 0);
    const curLockedStart =
      curPlan && curTr && curPlan.fromTrackId === curTr.id
        ? hybridPlanSlots.lockedPlannedTriggerSec
        : null;
    const seekingIntoOrPastTrigger =
      Boolean(hybridPlanSlots.executingPlan) ||
      !curPlan ||
      curLockedStart === null ||
      val >= curLockedStart - 1.5;

    if ((curPlan && seekingIntoOrPastTrigger) || hybridPlanSlots.executingPlan || visualTransition.active) {
      seekReplanPending = true;
      console.debug('[automix-timeline]', {
        planId: hybridPlanSlots.pendingTransitionId,
        generation: hybridPlanSlots.pendingQueueGeneration,
        fromTrackId: curTr?.id,
        toTrackId: curPlan?.toTrackId,
        seekVal: val,
        lockedStart: curLockedStart,
        reason: 'seek-into-or-past-trigger',
      });
      hybridPlanSlots = {
        ...cancelPendingTransition(hybridPlanSlots, 'seek'),
        executingPlan: null,
        planPhase: 'idle',
      };
      pendingHybridPlan = null;
      if (wasArmed) {
        hybridDiag = {
          ...hybridDiag,
          cancelledTransitions: hybridDiag.cancelledTransitions + 1,
          lastCancelReason: 'seek',
        };
        syncHybridDiagWindow();
      }
    }
    if (audioEngineBackend === 'native') {
      if (seekingIntoOrPastTrigger || visualTransition.active || nativeArmedFromTrackId) {
        clearNativeArmedTransition();
        void api.nativeAudioCancelTransition();
        resetVisualTransition();
      }
      if (!readyPrerenderForPair || val >= readyPrerenderForPair.res.outStartSec - 1.0) {
        clearHybridPrerenderState();
      }
      if (curTr && val < (curLockedStart ?? Number.POSITIVE_INFINITY) - 1.5) {
        if (nativeScheduledFromTrackId === curTr.id) nativeScheduledFromTrackId = '';
        if (crossfadeTriggeredForId === curTr.id) crossfadeTriggeredForId = null;
      }
      nativeClockAnchorPosSec = val;
      nativeClockAnchorPerfMs = performance.now();
      player.position_sec = Math.max(0, val);
      const reqId = ++nativeSeekRequestId;
      if (nativeSeekDebounceTimer) {
        clearTimeout(nativeSeekDebounceTimer);
        nativeSeekDebounceTimer = null;
        nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
      }
      nativeSeekInFlightCount += 1;
      nativeSeekDebounceTimer = setTimeout(() => {
        nativeSeekDebounceTimer = null;
        if (audioEngineBackend !== 'native') {
          nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
          return;
        }
        void api
          .nativeAudioSeek(val)
          .then((d) => {
            if (d) {
              nativeConfirmedSeekSeq = Math.max(nativeConfirmedSeekSeq, d.seekSeq);
              if (reqId === nativeSeekRequestId && !nativeSeekDebounceTimer) {
                nativeClockAnchorPosSec = Number.isFinite(d.positionSec) ? Math.max(0, d.positionSec) : val;
                nativeClockAnchorPerfMs = performance.now();
                if (automixPlannerMode === 'hybrid' && mixConfig.enabled && player.current_track) {
                  const nextTr = hybridPreloadedNextTrack ?? resolveUpcomingTrackForPlan();
                  if (nextTr && (!hybridPlanSlots.pendingPlan || seekingIntoOrPastTrigger)) {
                    scheduleHybridPlanForPair(
                      player.current_track,
                      nextTr,
                      seekingIntoOrPastTrigger,
                      nativeClockAnchorPosSec,
                      'seek-replan',
                    );
                  } else {
                    seekReplanPending = false;
                  }
                } else {
                  seekReplanPending = false;
                }
              }
            } else {
              seekReplanPending = false;
            }
          })
          .catch(() => {
            seekReplanPending = false;
          })
          .finally(() => {
            nativeSeekInFlightCount = Math.max(0, nativeSeekInFlightCount - 1);
          });
      }, 60);
    } else {
      const cur = getActiveAudio();
      if (cur && player.current_track?.playbackUrl) {
        cur.currentTime = val;
      }
      const sec = Math.max(0, Math.floor(val));
      if (player.position_sec !== sec) {
        player.position_sec = sec;
      }
      if (automixPlannerMode === 'hybrid' && mixConfig.enabled && player.current_track && seekingIntoOrPastTrigger) {
        const nextTr = hybridPreloadedNextTrack ?? resolveUpcomingTrackForPlan();
        if (nextTr) {
          scheduleHybridPlanForPair(player.current_track, nextTr, true, val, 'seek-replan');
        } else {
          seekReplanPending = false;
        }
      } else {
        seekReplanPending = false;
      }
    }
    if (seekSaveTimer) clearTimeout(seekSaveTimer);
    seekSaveTimer = setTimeout(async () => {
      try {
        const nextPos = await api.seekTo(val);
        if (audioEngineBackend !== 'native') {
          player.position_sec = nextPos;
        }
        if (jamRoom.connected && jamRoom.isHost) {
          jam.pushState(false);
        }
      } catch {
        // ignore transient ipc errors during rapid drag
      }
    }, 120);
  }

  let volumeSaveTimer: ReturnType<typeof setTimeout> | null = null;

  function handleVolumeVal(val: number) {
    const clamped = Math.max(0, Math.min(100, Math.round(val)));
    const audioVol = toAudioVolume(clamped);
    player.volume = clamped;
    if (audioEngineBackend === 'native') {
      void api.nativeAudioSetVolume(clamped);
    } else {
      if (audioA) audioA.volume = audioVol;
      if (audioB) audioB.volume = audioVol;
      audioEngine.resume();
    }

    if (volumeSaveTimer) clearTimeout(volumeSaveTimer);
    volumeSaveTimer = setTimeout(() => {
      api.setVolume(clamped).catch(() => {});
    }, 100);
  }

  async function handleVolume(e: Event) {
    const val = Number((e.target as HTMLInputElement).value);
    await handleVolumeVal(val);
  }

  async function handleCreatePlaylist(title: string) {
    playlists = await api.createLocalPlaylist(title, null);
  }

  async function handleAddToPlaylist(playlistId: string, track: Track) {
    playlists = await api.addTrackToPlaylist(playlistId, track);
  }

  async function handleRemoveFromPlaylist(playlistId: string, trackId: string) {
    playlists = await api.removeTrackFromPlaylist(playlistId, trackId);
  }

  const likeSeqByTrack = new Map<string, number>();

  async function handleToggleLike(track: Track) {
    const nextLiked = !likedIds.has(track.id);
    const seq = (likeSeqByTrack.get(track.id) ?? 0) + 1;
    likeSeqByTrack.set(track.id, seq);
    const nextSet = new Set(likedIds);
    if (nextLiked) {
      nextSet.add(track.id);
      if (player.current_track?.id === track.id) likePulse += 1;
      if (!likedTracks.some((t) => t.id === track.id)) {
        likedTracks = [track, ...likedTracks];
      }
    } else {
      nextSet.delete(track.id);
      likedTracks = likedTracks.filter((t) => t.id !== track.id);
    }
    likedIds = nextSet;
    try {
      const ids = await api.toggleLikeTrack(track, nextLiked);
      if (likeSeqByTrack.get(track.id) !== seq) return;
      const updated = new Set(ids);
      for (const t of likedTracks) updated.add(t.id);
      if (!nextLiked) updated.delete(track.id);
      likedIds = updated;
    } catch {
      // keep optimistic state
    }
  }

  let mainAreaEl: HTMLElement | undefined = $state();
  const tabScrolls: Record<string, number> = {};

  function saveCurrentScroll() {
    if (!mainAreaEl) return;
    const key = activeArtist ? `artist:${activeArtist}` : activeTab;
    tabScrolls[key] = mainAreaEl.scrollTop;
  }

  function restoreScroll(key: string) {
    requestAnimationFrame(() => {
      if (mainAreaEl) {
        mainAreaEl.scrollTop = tabScrolls[key] ?? 0;
      }
    });
  }

  const TAB_ORDER: TabId[] = ['details', 'library', 'playlists', 'trends', 'search', 'equalizer', 'profile', 'settings'];

  $effect(() => {
    if (activeTab === 'snippets' || activeTab === 'recap' || activeTab === 'room') {
      activeTab = 'details';
    }
  });

  // AI-проверка текущего трека (для бейджа в плеере) + автодизлайк и скип ИИ-треков
  const aiSkippedIds = new Set<string>();
  $effect(() => {
    // Режим экономии: глобальная заморозка CSS-анимаций (GPU/CPU)
    document.documentElement.classList.toggle('power-save', ramSaverEnabled);
    if (!behavior.aiLabels && !behavior.aiAutoSkip) return;
    const tr = player.current_track;
    if (!tr || tr.source !== 'yandex') return;
    ensureAiTracks([tr.id]);
    if (
      behavior.aiAutoSkip &&
      isAiTrack(tr.id) &&
      player.is_playing &&
      !aiSkippedIds.has(tr.id) &&
      !(jamRoom.connected && !jamRoom.isHost)
    ) {
      aiSkippedIds.add(tr.id);
      void api.dislikeTrack(tr);
      void handleNext(true);
    }
  });

  // Направление анимации перехода вкладок (для .tab-enter в app.css)
  function setTabDirection(dir: 1 | -1) {
    document.documentElement.style.setProperty('--tab-dir', String(dir));
  }

  function pushNavSnapshot() {
    navBackStack = [
      ...navBackStack.slice(-19),
      {
        activeTab,
        activeArtist,
        activeAlbumTarget,
        activePlaylistId,
        scrollTop: mainAreaEl?.scrollTop ?? 0,
      },
    ];
  }

  function handleNavBack() {
    setTabDirection(-1);
    saveCurrentScroll();
    const prev = navBackStack.pop();
    if (prev) {
      activeTab = prev.activeTab;
      activeArtist = prev.activeArtist;
      activeAlbumTarget = prev.activeAlbumTarget;
      activePlaylistId = prev.activePlaylistId;
      requestAnimationFrame(() => {
        if (mainAreaEl) mainAreaEl.scrollTop = prev.scrollTop;
      });
      return;
    }
    activeArtist = null;
    activeAlbumTarget = null;
    restoreScroll(activeTab);
  }

  function goTab(tab: TabId) {
    const from = TAB_ORDER.indexOf(activeTab);
    const to = TAB_ORDER.indexOf(tab);
    setTabDirection(to >= from ? 1 : -1);
    saveCurrentScroll();
    navBackStack = [];
    activeArtist = null;
    activeAlbumTarget = null;
    activeTab = tab;
    restoreScroll(tab);
    if (tab === 'playlists' && playlists.length === 0) {
      api.getAllPlaylists().then((pls) => {
        if (pls.length > 0) playlists = pls;
      }).catch(() => {});
    }
  }

  function handleOpenArtist(artist: string) {
    if (activeArtist === artist && !activeAlbumTarget) return;
    pushNavSnapshot();
    activeAlbumTarget = null;
    setTabDirection(1);
    saveCurrentScroll();
    activeArtist = artist;
    restoreScroll(`artist:${artist}`);
  }

  function handleOpenAlbum(artist: string, albumTitle: string) {
    const cleanArtist = artist.trim();
    const cleanAlbum = albumTitle.trim();
    if (!cleanArtist || !cleanAlbum) return;
    pushNavSnapshot();
    activeAlbumTarget = { artist: cleanArtist, albumTitle: cleanAlbum };
    setTabDirection(1);
    saveCurrentScroll();
    activeArtist = cleanArtist;
    restoreScroll(`artist:${cleanArtist}`);
  }

  function handleOpenPlaylist(playlistId: string) {
    pushNavSnapshot();
    setTabDirection(1);
    saveCurrentScroll();
    activeArtist = null;
    activeAlbumTarget = null;
    activePlaylistId = playlistId;
    activeTab = 'playlists';
    if (playlists.length === 0) {
      api.getAllPlaylists().then((pls) => {
        if (pls.length > 0) playlists = pls;
      }).catch(() => {});
    }
    restoreScroll('playlists');
  }

  function handleOpenTrack(track?: Track) {
    if (track && player.current_track?.id !== track.id) {
      void handlePlayTrack(track);
    }
    activeAlbumTarget = null;
    goTab('details');
  }

  async function handlePlayNext(track: Track) {
    const curr = player.current_track;
    const filtered = player.queue.filter((t) => t.id !== track.id);
    if (!curr) {
      await handlePlayTrack(track, [track, ...filtered], 'Из очереди');
      return;
    }
    const idx = filtered.findIndex((t) => t.id === curr.id);
    const nextQueue = [...filtered];
    nextQueue.splice(idx >= 0 ? idx + 1 : 0, 0, track);
    try {
      applyStatePreservingPosition(await api.updateQueue(nextQueue));
    } catch {
      player = { ...player, queue: nextQueue };
    }
  }

  async function handleReorderQueue(nextUpNext: Track[]) {
    const curr = player.current_track;
    if (!curr) return;
    const upIds = new Set(nextUpNext.map((t) => t.id));
    const head: Track[] = [];
    for (const t of player.queue) {
      if (t.id === curr.id) {
        head.push(t);
        break;
      }
      if (!upIds.has(t.id)) head.push(t);
    }
    const nextQueue = [...head, ...nextUpNext];
    try {
      applyStatePreservingPosition(await api.updateQueue(nextQueue));
    } catch {
      player = { ...player, queue: nextQueue };
    }
  }

  async function handleRemoveFromQueue(trackId: string) {
    const nextQueue = player.queue.filter((t) => t.id !== trackId);
    try {
      applyStatePreservingPosition(await api.updateQueue(nextQueue));
    } catch {
      player = { ...player, queue: nextQueue };
    }
  }

  let miniLyricsLines = $state<{ timeMs: number | null; text: string }[]>([]);
  let miniLyricsForId = '';
  $effect(() => {
    const tr = miniMode ? player.current_track : null;
    if (!tr) {
      miniLyricsLines = [];
      miniLyricsForId = '';
      return;
    }
    if (miniLyricsForId === tr.id) return;
    miniLyricsForId = tr.id;
    miniLyricsLines = [];
    let cancelled = false;
    void api.getTrackLyrics(tr).then((res) => {
      if (cancelled || miniLyricsForId !== tr.id || !res?.synced) return;
      miniLyricsLines = res.lines ?? [];
    }).catch(() => {});
    return () => {
      cancelled = true;
    };
  });

  const miniLyricLine = $derived.by(() => {
    if (!miniMode || miniLyricsLines.length === 0) return '';
    const ms = player.position_sec * 1000;
    let current = '';
    for (let i = 0; i < miniLyricsLines.length; i++) {
      const tm = miniLyricsLines[i].timeMs; if (tm !== null && tm <= ms) current = miniLyricsLines[i].text;
      else break;
    }
    return current;
  });

  let miniMode = $state(false);
  let prevWinWasMax = false;
  let prevWinWidth = 1280;
  let prevWinHeight = 840;

  async function toggleMiniMode() {
    if (!api.isTauri()) {
      miniMode = !miniMode;
      return;
    }
    const win = getCurrentWindow();
    if (!miniMode) {
      try {
        prevWinWasMax = await win.isMaximized();
        if (prevWinWasMax) {
          await win.unmaximize();
        } else {
          const sz = await win.innerSize();
          const sf = await win.scaleFactor();
          prevWinWidth = Math.max(1060, Math.round(sz.width / sf));
          prevWinHeight = Math.max(740, Math.round(sz.height / sf));
        }
        await win.setMinSize(new LogicalSize(340, 114));
        await win.setSize(new LogicalSize(400, 124));
        await win.setAlwaysOnTop(true);
      } catch (e) {
        console.warn('[mini-player] enter failed:', e);
      }
      miniMode = true;
    } else {
      miniMode = false;
      try {
        await win.setAlwaysOnTop(false);
        await win.setMinSize(new LogicalSize(1060, 740));
        await win.setSize(new LogicalSize(prevWinWidth, prevWinHeight));
        if (prevWinWasMax) {
          await win.maximize();
        }
      } catch (e) {
        console.warn('[mini-player] exit failed:', e);
      }
    }
  }

  let lastNonZeroVolume = 75;

  function handleKeydown(e: KeyboardEvent) {
    const isDev = Boolean((import.meta as unknown as { env?: { DEV?: boolean } }).env?.DEV);
    if (!isDev) {
      const k = e.key.toLowerCase();
      const mod = e.ctrlKey || e.metaKey;
      if (
        e.key === 'F5' ||
        e.key === 'F12' ||
        (mod && (k === 'r' || k === 'p' || k === 's')) ||
        (mod && e.shiftKey && (k === 'i' || k === 'j' || k === 'c' || k === 'r'))
      ) {
        e.preventDefault();
        return;
      }
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      showCommandPalette = !showCommandPalette;
      return;
    }
    if (e.key === 'Escape' && focusMode && !activeArtist && activeTab === 'details' && !showCommandPalette && !showUpdateModal) {
      e.preventDefault();
      focusMode = false;
      return;
    }
    const el = e.target as HTMLElement | null;
    const tag = el?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el?.isContentEditable) return;
    if (!behavior.hotkeysEnabled) return;
    const hk = behavior.hotkeys;
    if (e.code === hk.togglePlay) {
      e.preventDefault();
      handleToggle();
    } else if (e.code === 'ArrowRight' && e.shiftKey) {
      e.preventDefault();
      void handleNext(true);
    } else if (e.code === 'ArrowLeft' && e.shiftKey) {
      e.preventDefault();
      void handlePrev();
    } else if (e.code === 'ArrowRight' && player.current_track) {
      e.preventDefault();
      const cur = getActiveAudio()?.currentTime ?? player.position_sec;
      const dur = player.current_track.duration || 0;
      void handleSeekVal(dur > 0 ? Math.min(dur, cur + 5) : cur + 5);
    } else if (e.code === 'ArrowLeft' && player.current_track) {
      e.preventDefault();
      const cur = getActiveAudio()?.currentTime ?? player.position_sec;
      void handleSeekVal(Math.max(0, cur - 5));
    } else if (e.code === hk.nextTrack && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      void handleNext(true);
    } else if (e.code === hk.prevTrack && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      void handlePrev();
    } else if (e.code === hk.toggleLike && !e.ctrlKey && !e.metaKey && player.current_track) {
      e.preventDefault();
      void handleToggleLike(player.current_track);
    } else if (e.code === hk.toggleMute && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      if (player.volume > 0) {
        lastNonZeroVolume = player.volume;
        handleVolumeVal(0);
      } else {
        handleVolumeVal(lastNonZeroVolume || 75);
      }
    } else if (e.code === hk.miniPlayer && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      void toggleMiniMode();
    } else if (e.code === 'BracketLeft' && bgMode === 'dynamic-lyrics') {
      lyricsOffsetMs = Math.max(-5000, lyricsOffsetMs - 200);
    } else if (e.code === 'BracketRight' && bgMode === 'dynamic-lyrics') {
      lyricsOffsetMs = Math.min(5000, lyricsOffsetMs + 200);
    }
  }

  function formatTime(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<audio
  bind:this={audioA}
  crossorigin="anonymous"
  ontimeupdate={() => audioA && handleDeckTimeUpdate('A', audioA)}
  onended={() => handleTrackEnded('A')}
  onerror={() => handleDeckStall('A', 'element-error')}
></audio>
<audio
  bind:this={audioB}
  crossorigin="anonymous"
  ontimeupdate={() => audioB && handleDeckTimeUpdate('B', audioB)}
  onended={() => handleTrackEnded('B')}
  onerror={() => handleDeckStall('B', 'element-error')}
></audio>

<div
  class="shell"
  class:list-tab={!bgFullView}
  style="--accent: {shellAccent}; --on-accent: {shellOnAccent}; --accent-text: {shellAccentText}; --tb-ambient: {collectionAmbient ?? shellAccent}; --tb-ambient-2: {collectionAmbient2 ?? shellPalette.secondary}; --tb-ambient-3: {collectionAmbient3 ?? shellPalette.tertiary}; --ambient-1: {shellPalette.primary}; --ambient-2: {shellPalette.secondary}; --ambient-3: {shellPalette.tertiary}; --ambient-4: {shellPalette.quaternary}; --ambient-5: {shellPalette.quinary}"
>
  {#if bgMode === 'custom-image' && customBgUrl && (!customBgConfig.detailsOnly || bgFullView)}
    <div class="bg-layer bg-custom-wrap">
      <img
        class="bg-custom-img"
        class:motion={customBgConfig.motion && !ecoMode && !ramSaverEnabled}
        src={customBgUrl}
        alt=""
        style={`filter: blur(${ramSaverEnabled ? Math.min(8, customBgConfig.blurPx) : customBgConfig.blurPx}px);`}
      />
      <div class="bg-custom-dim" style={`opacity: ${customBgConfig.dimPct / 100};`}></div>
    </div>
  {:else if bgMode === 'vibe' && bgFullView && !ecoMode && !ramSaverEnabled}
    <!-- Вайб живёт только на вкладке плеера: на остальных вкладках при нём —
         чистый графит. В режимах экономии тоже не рендерится -->
    {#if player.current_track?.artwork}
      <div class="bg-layer bg-vibe-wrap">
        <img
          class="bg-vibe-img"
          src={player.current_track.artwork}
          alt=""
          style={visualTransition.active && visualTransition.toTrack?.artwork
            ? `opacity: ${(0.64 * Math.max(0, 1 - visualTransition.progress)).toFixed(3)}; will-change: opacity;`
            : ''}
        />
        {#if visualTransition.active && visualTransition.toTrack?.artwork}
          <img
            class="bg-vibe-img"
            src={visualTransition.toTrack.artwork}
            alt=""
            style={`opacity: ${(0.64 * Math.max(0, Math.min(1, visualTransition.progress))).toFixed(3)}; will-change: opacity;`}
          />
        {/if}
        <div class="bg-vibe-scrim"></div>
      </div>
    {/if}
    <VibeBackground
      color={effectivePalette.primary}
      playing={player.is_playing}
      likePulse={likePulse}
    />
  {:else if bgMode === 'ambient'}
    <div class="bg-layer bg-ambient" class:playing={player.is_playing}></div>
    <div class="bg-layer bg-ambient-orb" class:playing={player.is_playing}></div>
  {:else if bgMode === 'dynamic-lyrics' && (!bgFullView || !focusMode)}
    <!-- На вкладках-списках и в обычном 3-колоночном Silk (где открыт LyricsPanel)
         «Живая типографика» не дублирует текст поверх интерфейса, а работает в фокус-режиме -->
    <div class="bg-layer bg-ambient" class:playing={player.is_playing}></div>
    <div class="bg-layer bg-ambient-orb" class:playing={player.is_playing}></div>
  {:else if bgMode !== 'graphite' && !ecoMode && !ramSaverEnabled}
    <ReactiveBackground
      mode={bgMode}
      track={player.current_track}
      palette={effectivePalette}
      isPlaying={player.is_playing}
      positionSec={player.position_sec}
      proxyPort={audioProxyPort}
      beatEnergy={audioBeatEnergy}
      syncOffsetMs={lyricsOffsetMs}
      posterMode={bgMode === 'dynamic-lyrics' && focusMode && !activeArtist && activeTab === 'details'}
    />
  {/if}


  {#if !bgFullView && collectionAmbient}
    <div class="bg-layer bg-collection-atmo" aria-hidden="true"></div>
  {/if}

  <!-- Верхняя панель -->
  <header class="topbar" class:jam-lock={jamRoom.connected} class:mini-hidden={miniMode} data-tauri-drag-region>
    <div class="topbar-left" data-tauri-drag-region>
      <div class="brand" data-tauri-drag-region>
        <FlowlyLogo size={20} />
        <span class="brand-name">Flowly</span>
        {#if availableUpdateVersion}
          <button
            type="button"
            class="ota-pill"
            onclick={() => (showUpdateModal = true)}
            title="Посмотреть список изменений и установить обновление"
          >
            {installingOta ? 'Обновление...' : `Обновить до v${availableUpdateVersion}`}
          </button>
        {/if}
      </div>

      {#if showCompactTbPlayer && player.current_track}
        {@const tbTrack = visualTransition.active && visualTransition.toTrack && visualTransition.progress >= 0.5 ? visualTransition.toTrack : player.current_track}
        {@const tbDur = tbTrack.duration || 1}
        {@const tbPct = Math.max(0, Math.min(100, (player.position_sec / tbDur) * 100))}
        <div class="tb-mini-player" role="region" aria-label="Компактный плеер">
          <button
            type="button"
            class="tb-mini-track"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => {
              activeArtist = null;
              goTab('details');
            }}
            title="Перейти на экран «Сейчас играет»"
          >
            {#if tbTrack.artwork}
              <img class="tb-mini-art" src={tbTrack.artwork} alt={tbTrack.title} decoding="async" />
            {:else}
              <span class="tb-mini-art tb-mini-art-empty"><Disc3 size={14} /></span>
            {/if}
            <span class="tb-mini-title">{formatTrackTitle(tbTrack)}</span>
          </button>

          <div class="tb-mini-controls">
            <button type="button" class="tb-c-btn" onmousedown={(e) => e.preventDefault()} onclick={handlePrev} aria-label="Предыдущий трек" title="Назад">
              <SkipBack size={13} fill="currentColor" />
            </button>
            <button type="button" class="tb-play-btn" onmousedown={(e) => e.preventDefault()} onclick={handleToggle} aria-label={player.is_playing ? 'Пауза' : 'Воспроизвести'}>
              {#if player.is_playing}
                <Pause size={14} fill="currentColor" />
              {:else}
                <Play size={14} fill="currentColor" />
              {/if}
            </button>
            <button type="button" class="tb-c-btn" onmousedown={(e) => e.preventDefault()} onclick={() => handleNext(true)} aria-label="Следующий трек" title="Вперёд">
              <SkipForward size={13} fill="currentColor" />
            </button>
            <div class="tb-vol-wrap">
              <button
                type="button"
                class="tb-c-btn"
                class:active={showTbVolume}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => (showTbVolume = !showTbVolume)}
                aria-label="Громкость"
                title="Громкость ({player.volume}%)"
              >
                {#if player.volume === 0}
                  <VolumeX size={13} />
                {:else}
                  <Volume2 size={13} />
                {/if}
              </button>
              {#if showTbVolume}
                <div class="tb-vol-popover">
                  <RadixSlider
                    value={player.volume}
                    min={0}
                    max={100}
                    step={1}
                    ariaLabel="Громкость"
                    onValueChange={handleVolumeVal}
                  />
                  <span class="tb-vol-pct">{player.volume}%</span>
                </div>
              {/if}
            </div>
          </div>

          <button
            type="button"
            class="tb-mini-progress"
            aria-label="Прогресс воспроизведения"
            title="Нажмите для перемотки"
            onmousedown={(e) => e.preventDefault()}
            onclick={(e) => {
              const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
              const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
              handleSeekVal(Math.round(ratio * tbDur));
            }}
          >
            <span class="tb-mini-progress-fill" style={`width: ${tbPct}%`}></span>
          </button>
        </div>
      {/if}
    </div>

    {#if !jamRoom.connected}
      <button
        type="button"
        class="top-search"
        onclick={() => (showCommandPalette = true)}
        aria-label="Быстрый поиск (Ctrl+K)"
      >
        <Search size={14} />
        <span class="top-search-text" class:has-query={activeTab === 'search' && quickSearch.trim().length > 0}>
          {activeTab === 'search' && quickSearch.trim() ? quickSearch.trim() : 'Что хочешь послушать?'}
        </span>
        <kbd class="search-kbd">Ctrl K</kbd>
      </button>
    {/if}

    <div class="topbar-right">
      <div class="win-controls">
      <button
        type="button"
        class="win-btn"
        class:active={focusMode && !activeArtist && activeTab === 'details'}
        onclick={() => {
          if (activeArtist || activeTab !== 'details') {
            goTab('details');
            focusMode = true;
          } else {
            focusMode = !focusMode;
          }
        }}
        title={focusMode ? 'Показать боковые панели' : 'Чистый экран (скрыть панели)'}
        aria-label="Чистый экран плеера"
      >
        <Eye size={13} />
      </button>
      <div class="bg-picker-wrap">
        <button
          type="button"
          class="win-btn sleep-btn"
          class:has-badge={sleepTimerSec !== null || sleepOnTrackEnd}
          class:active={showToolsMenu || sleepTimerSec !== null || sleepOnTrackEnd || ramSaverEnabled}
          onclick={() => (showToolsMenu = !showToolsMenu)}
          title="Вид, фон и таймер сна"
          aria-label="Вид и инструменты"
        >
          <SlidersHorizontal size={13} />
          {#if sleepTimerSec !== null}
            <span class="sleep-badge">{Math.ceil(sleepTimerSec / 60)}м</span>
          {:else if sleepOnTrackEnd}
            <span class="sleep-badge">1т</span>
          {/if}
        </button>
        {#if showToolsMenu}
          <div class="bg-popover tools-popover">
            <div class="tools-section">
              <div class="bg-pop-title"><Palette size={11} /><span>Фон плеера</span></div>
              <div class="tools-grid-2">
                {#each bgOptions as opt (opt.id)}
                  <button
                    type="button"
                    class="tool-chip"
                    class:active={bgMode === opt.id}
                    onclick={() => selectBgMode(opt.id)}
                    title={opt.desc}
                  >
                    <span
                      class="bg-swatch swatch-{opt.id}"
                      style={opt.id === 'custom-image' && customBgUrl ? `background-image: url('${customBgUrl}'); background-size: cover; background-position: center;` : undefined}
                    >
                      {#if opt.id === 'dynamic-lyrics'}
                        <span class="swatch-aa">Aa</span>
                      {:else if opt.id === 'custom-image' && !customBgUrl}
                        <Image size={10} />
                      {/if}
                    </span>
                    <span class="tool-chip-label">{opt.label}</span>
                  </button>
                {/each}
              </div>
            </div>
            <div class="tools-section">
              <div class="bg-pop-title"><LayoutGrid size={11} /><span>Макет</span></div>
              <div class="tools-seg-2">
                {#each layoutOptions as opt (opt.id)}
                  <button
                    type="button"
                    class="seg-btn"
                    class:active={layoutStyle === opt.id}
                    onclick={() => selectLayoutStyle(opt.id)}
                  >
                    {opt.label}
                  </button>
                {/each}
              </div>
            </div>
            <div class="tools-section">
              <div class="bg-pop-title"><Moon size={11} /><span>Таймер сна</span></div>
              <div class="tools-seg-5">
                <button type="button" class="seg-btn" class:active={sleepTimerSec === null && !sleepOnTrackEnd} onclick={() => setSleepTimer(null)}>Выкл</button>
                <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec <= 15 * 60 && sleepTimerSec > 0} onclick={() => setSleepTimer(15)}>15м</button>
                <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec > 15 * 60 && sleepTimerSec <= 30 * 60} onclick={() => setSleepTimer(30)}>30м</button>
                <button type="button" class="seg-btn" class:active={sleepTimerSec !== null && sleepTimerSec > 30 * 60} onclick={() => setSleepTimer(60)}>60м</button>
                <button type="button" class="seg-btn" class:active={sleepOnTrackEnd} onclick={() => setSleepTimer('track-end')}>1т</button>
              </div>
            </div>
            <button
              type="button"
              class="ram-row-btn"
              class:active={ramSaverEnabled}
              onclick={() => updateRamSaver(!ramSaverEnabled)}
            >
              <span class="ram-ico"><CircuitBoard size={14} /></span>
              <span class="ram-row-meta">
                <span class="bg-opt-name">Экономия ОЗУ</span>
                <span class="bg-opt-desc">Отключает тяжёлые эффекты</span>
              </span>
              <span class="ram-pill" class:on={ramSaverEnabled}>{ramSaverEnabled ? 'Вкл' : 'Выкл'}</span>
            </button>
          </div>
        {/if}
      </div>
      <button
        type="button"
        class="win-btn"
        class:active={miniMode}
        onclick={toggleMiniMode}
        title="Мини-плеер поверх всех окон"
        aria-label="Мини-плеер"
      >
        <PictureInPicture2 size={13} />
      </button>
      <button class="win-btn" onclick={() => api.isTauri() && getCurrentWindow().minimize()} aria-label="Свернуть">
        <Minus size={14} />
      </button>
      <button class="win-btn" onclick={() => api.isTauri() && getCurrentWindow().toggleMaximize()} aria-label="Развернуть">
        <Square size={11} />
      </button>
      <button class="win-btn close" onclick={() => api.isTauri() && getCurrentWindow().close()} aria-label="Закрыть">
        <X size={14} />
      </button>
    </div>
    </div>
  </header>

  <!-- Тело: основная область + плавающий Silk Dock -->
  <div class="body-frame" class:mini-hidden={miniMode}>
    <main class="main-area" class:dock-pad={(activeTab !== 'details' && activeTab !== 'playlists') || !!activeArtist || !!activeAlbumTarget} bind:this={mainAreaEl}>
      {#if sources.length > 0 && !anyEnabledServiceConnected && activeTab !== 'settings'}
        <div class="global-unauth-banner">
          <div class="global-unauth-copy">
            <strong>Вы не авторизованы</strong>
            <span>Подключите Яндекс Музыку, чтобы слушать треки, искать музыку и запускать «Мою волну».</span>
</div>
          <button
            type="button"
            class="global-unauth-btn"
            onclick={() => {
              settingsInitialTab = 'services';
              goTab('settings');
            }}
          >
            Войти в сервис
          </button>
</div>
      {/if}

      {#if activeArtist}
        <ArtistView
          artistName={activeArtist}
          initialAlbum={activeAlbumTarget?.artist === activeArtist ? activeAlbumTarget.albumTitle : null}
          currentTrackId={player.current_track?.id ?? null}
          isPlaying={player.is_playing}
          {likedIds}
          {enabledSources}
          {localPlaylists}
          {audioProxyPort}
          onBack={handleNavBack}
          onPlayTrack={handlePlayTrack}
          onToggleLike={handleToggleLike}
          onOpenArtist={handleOpenArtist}
          onPlayNext={handlePlayNext}
          onAddToPlaylist={handleAddToPlaylist}
          onStartWave={(seed) => void handleStartWave(null, [seed])}
        />
      {/if}

      {#if !jamRoom.connected && !activeArtist && activeTab === 'library'}
        <LibraryView
          currentTrackId={player.current_track?.id ?? null}
          isPlaying={player.is_playing}
          {localPlaylists}
          {likedIds}
          {enabledSources}
          {authStatuses}
          {audioProxyPort}
          onPlayTrack={handlePlayTrack}
          onAddToPlaylist={handleAddToPlaylist}
          onToggleLike={handleToggleLike}
          onOpenArtist={handleOpenArtist}
          onOpenAlbum={handleOpenAlbum}
          onOpenTrack={handleOpenTrack}
          onPlayNext={handlePlayNext}
          onOpenAuth={() => {
            settingsInitialTab = 'services';
            goTab('settings');
          }}
        />
      {/if}

      {#if !jamRoom.connected && !activeArtist && activeTab === 'search'}
        <SearchView
          initialQuery={quickSearch}
          initialTypeFilter={searchTypeFilter}
          initialSourceFilter={searchSourceFilter}
          active={!activeArtist && activeTab === 'search'}
          currentTrackId={player.current_track?.id ?? null}
          isPlaying={player.is_playing}
          {enabledSources}
          {authStatuses}
          {likedIds}
          localLibrary={searchLocalLibrary}
          playlists={playlists.filter((p) => !p.source || enabledSources.includes(p.source))}
          {localPlaylists}
          onStateChange={(st) => {
            quickSearch = st.query;
            searchTypeFilter = st.typeFilter;
            searchSourceFilter = st.sourceFilter;
          }}
          onPlayTrack={handlePlayTrack}
          onPlayNext={handlePlayNext}
          onAddToPlaylist={handleAddToPlaylist}
          onToggleLike={handleToggleLike}
          onOpenArtist={handleOpenArtist}
          onOpenAlbum={handleOpenAlbum}
          onOpenPlaylist={handleOpenPlaylist}
          onOpenTrack={handleOpenTrack}
          onOpenAuth={() => {
            settingsInitialTab = 'services';
            goTab('settings');
          }}
        />
      {/if}

      {#if !activeArtist && activeTab === 'details'}
        <DetailsView
          track={player.current_track}
          queue={player.queue}
          shuffleOrder={player.shuffle_order ?? []}
          {waveActive}
          jamActive={jamRoom.connected}
          sourceLabel={npSourceLabel}
          censorReplaced={censorReplacedNow}
          censorAvailable={censorAvailableNow}
          {waveTracks}
          {waveConfig}
          {enabledSources}
          mix={mixConfig}
          {activeDjPreset}
          transitionActive={visualTransition.active}
          transitionProgress={visualTransition.progress}
          transitionIncomingTrack={visualTransition.toTrack}
          {likedTracks}
          {recentTracks}
          {localPlaylists}
          totalPlaylistsCount={playlists.length}
          {likedIds}
          {layoutStyle}
          {focusMode}
          kineticPoster={bgMode === 'dynamic-lyrics' && focusMode}
          isPlaying={player.is_playing}
          positionSec={player.position_sec}
          volume={player.volume}
          shuffle={player.shuffle}
          orderMode={player.order_mode ?? (player.shuffle ? 'shuffle' : 'original')}
          repeat={player.repeat}
          {effects}
          vibeMode={vibeMode}
          vibeEffective={resolvedVibe.effective}
          vibeRate={resolvedVibe.rate}
          {authStatuses}
          onVibeChange={updateVibe}
          onTogglePlay={handleToggle}
          onPrev={handlePrev}
          onNext={() => handleNext(true)}
          onSeek={handleSeekVal}
          onVolumeChange={handleVolumeVal}
          onToggleShuffle={async () => applyStatePreservingPosition(await api.toggleShuffle())}
          onCycleRepeat={async () => applyStatePreservingPosition(await api.cycleRepeat())}
          onCyclePlaybackMode={cyclePlaybackMode}
          onPlayTrack={handlePlayTrack}
          onStartWave={handleStartWave}
          onResetWave={handleResetWave}
          onWaveConfigChange={updateWaveConfig}
          onToggleLike={handleToggleLike}
          onDislikeTrack={handleDislikeTrack}
          onOpenArtist={handleOpenArtist}
          onOpenAlbum={handleOpenAlbum}
          onAddToPlaylist={handleAddToPlaylist}
          onPlayNext={handlePlayNext}
          onReorderQueue={handleReorderQueue}
          onRemoveFromQueue={handleRemoveFromQueue}
          onToggleEq={() => saveEffects({ ...effects, eq_enabled: !effects.eq_enabled })}
          onToggleNormalize={() => saveEffects({ ...effects, normalize_volume: !effects.normalize_volume })}
          onToggleSpatial={() => saveEffects({ ...effects, spatial_audio: !effects.spatial_audio })}
          onToggleMix={() => updateMixConfig({ ...mixConfig, enabled: !mixConfig.enabled })}
          onOpenEqTab={() => goTab('equalizer')}
          onGoSettings={() => goTab('settings')}
          {audioProxyPort}
          onDuckMainAudio={(duck) => setMusicDucking(duck, 0.15)}
          {sleepTimerSec}
          {sleepOnTrackEnd}
          onSetSleepTimer={setSleepTimer}
          {ramSaverEnabled}
          onOpenLibrary={() => goTab('library')}
          {friendsActivityList}
          friendsSignedIn={Boolean(sbSession)}
          onPlayFriendTrack={playFriendTrack}
          onOpenFriendProfile={openFriendProfile}
          onOpenFriendsTab={openFriendsTab}
          onOpenPlaylists={() => goTab('playlists')}
          playlists={playlists.filter((p) => !p.source || enabledSources.includes(p.source))}
          onOpenPlaylist={handleOpenPlaylist}
        />
      {:else if !activeArtist && activeTab === 'playlists'}
        <PlaylistsView
          playlists={playlists.filter((p) => !p.source || enabledSources.includes(p.source))}
          {localPlaylists}
          initialPlaylistId={activePlaylistId}
          onSelectPlaylist={(id) => (activePlaylistId = id)}
          currentTrackId={player.current_track?.id ?? null}
          isPlaying={player.is_playing}
          {likedIds}
          {audioProxyPort}
          onCreatePlaylist={handleCreatePlaylist}
          onPlayTrack={handlePlayTrack}
          onPlayNext={handlePlayNext}
          onAddToPlaylist={handleAddToPlaylist}
          onRemoveTrack={handleRemoveFromPlaylist}
          onToggleLike={handleToggleLike}
          onOpenArtist={handleOpenArtist}
          onOpenAlbum={handleOpenAlbum}
          onOpenTrack={handleOpenTrack}
        />
      {:else if !activeArtist && activeTab === 'equalizer'}
        <div class="eq-wrap tab-enter">
          {#await import('./lib/components/EqualizerPanel.svelte') then { default: EqualizerPanel }}
            <EqualizerPanel
              {effects}
              mix={mixConfig}
              isPlaying={player.is_playing}
              {accentColor}
              powerSave={ramSaverEnabled}
              vibeMode={vibeMode}
              vibeEffective={resolvedVibe.effective}
              vibeRate={resolvedVibe.rate}
              onChange={saveEffects}
              onMixChange={updateMixConfig}
              onVibeChange={updateVibe}
            />
          {/await}
</div>
      {:else if !activeArtist && activeTab === 'profile'}
        {#await import('./lib/components/ProfileView.svelte') then { default: ProfileView }}
          <ProfileView
            session={sbSession}
            profile={sbProfile}
            {playlists}
            currentTrack={player.current_track}
            {friendsActivityList}
            onFriendsMutated={() => { void friendsActivityMgr.refreshFriends(); }}
            cloudStats={cloudStatsState}
            {cloudSyncStatus}
            {cloudPendingCount}
            {cloudPendingSeconds}
            {cloudPendingDaySeconds}
            {cloudPendingWeekSeconds}
            {cloudPendingMonthSeconds}
            onSyncStatsNow={() => {
              listeningTracker.flush();
              if (activeCloudSync) {
                void activeCloudSync.flushNow({ force: true }).then(() =>
                  activeCloudSync?.refreshStats(-new Date().getTimezoneOffset()),
                );
              }
            }}
            onPlayTrack={handlePlayTrack}
            onAuthChange={async (s, p) => {
              sbSession = s;
              sbProfile = p;
              if (s) {
                const cloud = await sb.loadCloudSettings(s).catch(() => null);
                await applyCloudSettings(cloud);
              }
            }}
            onSyncCloudSettings={async () => {
              if (sbSession) {
                await sb.saveCloudSettings(sbSession, buildCloudSettingsPayload());
              }
            }}
            onOpenSettings={() => goTab('settings')}
            onOpenTrack={handleOpenTrack}
            initialTab={profileInitialTab}
            initialFriendId={profileInitialFriendId}
            {friendsPrivacy}
            onFriendsPrivacyChange={async (next) => {
              await friendsActivityMgr.updatePrivacy(next);
            }}
          />
        {/await}
      {:else if !activeArtist && activeTab === 'settings'}
        {#await import('./lib/components/SettingsView.svelte') then { default: SettingsView }}
          <SettingsView
            {sources}
            {enabledSources}
            onEnabledSourcesChange={updateEnabledSources}
            onSourcesChanged={(next) => {
              sources = next;
            }}
            onOpenGuide={() => (showOnboarding = true)}
            onOpenWhatsNew={() => (showWhatsNewModal = true)}
            onOpenProfile={() => goTab('profile')}

            {activityConfig}
            onActivityConfigChange={updateActivityConfig}
            {playlists}
            {currentActivityLabel}
            {activeCssThemeId}
            {customThemeCss}
            onApplyCssTheme={applyCssTheme}
            {ramSaverEnabled}
            onRamSaverChange={updateRamSaver}
            initialTab={settingsInitialTab}
            {effects}
            onEffectsChange={saveEffects}
            mix={mixConfig}
            onMixChange={updateMixConfig}
            onBackupImported={() => { api.getAllPlaylists().then((pls) => (playlists = pls)).catch(() => {}); }}
            {customBgUrl}
            {customBgConfig}
            onPickCustomBg={handlePickCustomBg}
            onDropCustomBg={handleDropCustomBg}
            onClearCustomBg={handleClearCustomBg}
            onCustomBgConfigChange={updateCustomBgConfig}
            onUseCustomBgMode={() => selectBgMode('custom-image')}
            {sbSession}
            {sbProfile}
            {friendsPrivacy}
            onFriendsPrivacyChange={async (next) => {
              await friendsActivityMgr.updatePrivacy(next);
            }}
            currentTrack={player.current_track}
            onPlayTrack={handlePlayTrack}
            onAuthChange={async (s, p) => {
              sbSession = s;
              sbProfile = p;
              if (s) {
                const cloud = await sb.loadCloudSettings(s).catch(() => null);
                await applyCloudSettings(cloud);
              }
            }}
            onSyncCloudSettings={async () => {
              if (sbSession) {
                await sb.saveCloudSettings(sbSession, buildCloudSettingsPayload());
              }
            }}
          />
        {/await}
      {/if}

      {#if !jamRoom.connected && !activeArtist && activeTab === 'trends'}
        {#await import('./lib/components/TrendsView.svelte') then { default: TrendsView }}
          <TrendsView
            currentTrackId={player.current_track?.id ?? null}
            isPlaying={player.is_playing}
            {likedIds}
            {localPlaylists}
            onPlayTrack={handlePlayTrack}
            onPlayNext={handlePlayNext}
            onAddToPlaylist={handleAddToPlaylist}
            onOpenArtist={handleOpenArtist}
            onOpenAlbum={handleOpenAlbum}
            onToggleLike={handleToggleLike}
            onStartStation={(seed) => void handleStartWave(null, [seed])}
          />
        {/await}
      {/if}
    </main>
</div>

  <AccountModal
    open={showAccountModal}
    session={sbSession}
    profile={sbProfile}
    {playlists}
    currentTrack={player.current_track}
    onPlayTrack={handlePlayTrack}
    onClose={() => (showAccountModal = false)}
    onAuthChange={async (s, p) => {
      sbSession = s;
      sbProfile = p;
      if (s) {
        const cloud = await sb.loadCloudSettings(s).catch(() => null);
        await applyCloudSettings(cloud);
      }
    }}
    onSyncCloudSettings={async () => {
      if (sbSession) {
        await sb.saveCloudSettings(sbSession, buildCloudSettingsPayload());
      }
    }}
  />

  {#if showOnboarding}
    {#await import('./lib/components/OnboardingModal.svelte') then { default: OnboardingModal }}
      <OnboardingModal
        open={showOnboarding}
        onClose={() => (showOnboarding = false)}
        onGoSettings={() => goTab('settings')}
      />
    {/await}
  {/if}

  {#if showWhatsNewModal}
    {#await import('./lib/components/WhatsNewModal.svelte') then { default: WhatsNewModal }}
      <WhatsNewModal
        open={showWhatsNewModal}
        version={whatsNewVersion}
        notes={whatsNewNotes}
        date={whatsNewDate}
        onClose={() => (showWhatsNewModal = false)}
      />
    {/await}
  {/if}

  <RadixDialog
    open={showUpdateModal && Boolean(availableUpdateVersion)}
    onOpenChange={(v) => {
      if (!v && !installingOta) showUpdateModal = false;
    }}
    maxWidth="500px"
  >
    <div class="update-modal">
    <div class="update-head">
      <div class="update-head-left">
        <div class="update-icon-badge">
          <Sparkles size={18} />
</div>
        <div>
          <div class="update-kicker">
            {updateChangelogLang === 'en' ? 'Flowly update available' : 'Доступно обновление Flowly'}
          </div>
          <h3>{updateChangelogLang === 'en' ? `Version v${availableUpdateVersion}` : `Версия v${availableUpdateVersion}`}</h3>
          {#if availableUpdateDate}
            <span class="update-date">
              {new Date(availableUpdateDate).toLocaleDateString(
                updateChangelogLang === 'en' ? 'en-US' : 'ru-RU',
                {
                  day: 'numeric',
                  month: 'long',
                  year: 'numeric',
                }
              )}
            </span>
          {/if}
</div>
</div>
      <button
        type="button"
        class="about-close update-close-btn"
        disabled={installingOta}
        onclick={() => (showUpdateModal = false)}
        aria-label={updateChangelogLang === 'en' ? 'Close' : 'Закрыть'}
      >
        <X size={16} />
      </button>
</div>

    <div class="update-changelog-box">
      <div class="update-changelog-head">
        <div class="update-changelog-title">
          {updateChangelogLang === 'en' ? 'Release Notes' : 'Список изменений'}
        </div>
        <div class="update-lang-switch" role="group" aria-label="Changelog language">
          <button
            type="button"
            class:active={updateChangelogLang === 'ru'}
            onclick={() => (updateChangelogLang = 'ru')}
          >
            RU
          </button>
          <button
            type="button"
            class:active={updateChangelogLang === 'en'}
            onclick={() => (updateChangelogLang = 'en')}
          >
            EN
          </button>
        </div>
      </div>
      <div class="update-changelog-list">
        <ChangelogContent parsed={parsedUpdateNotes} lang={updateChangelogLang} bulletStyle="dot" />
      </div>
      {#if availableUpdateVersion}
        <div class="update-gh-row">
          <button
            type="button"
            class="update-gh-link"
            onclick={() =>
              api.openExternalUrl(
                `https://github.com/whoisquickyyy/flowly/releases/tag/v${String(availableUpdateVersion).replace(/^v/i, '')}`
              )}
          >
            <span>{updateChangelogLang === 'en' ? 'View full release on GitHub' : 'Подробнее на GitHub'}</span>
            <ExternalLink size={12} />
          </button>
        </div>
      {/if}
</div>

    {#if installingOta}
      <div class="update-progress-wrap">
        <div class="update-progress-row">
          <span>Загрузка и установка обновления...</span>
          <span>{updateDownloadPct !== null ? `${updateDownloadPct}%` : '...'}</span>
</div>
        <div class="update-progress-track">
          <div
            class="update-progress-fill"
            class:indeterminate={updateDownloadPct === null}
            style={updateDownloadPct !== null ? `width: ${updateDownloadPct}%` : ''}
          ></div>
</div>
</div>
    {/if}

    {#if updateInstallError}
      <div class="update-err">{updateInstallError}</div>
    {/if}

    <div class="update-actions">
      <button
        type="button"
        class="update-later-btn"
        disabled={installingOta}
        onclick={() => (showUpdateModal = false)}
      >
        Позже
      </button>
      <button
        type="button"
        class="update-now-btn"
        disabled={installingOta}
        onclick={installTopbarUpdate}
      >
        {#if installingOta}
          <RefreshCw size={14} class="spin" />
          <span>Установка...</span>
        {:else}
          <Download size={14} />
          <span>Обновить и перезапустить</span>
        {/if}
      </button>
</div>
</div>
  </RadixDialog>
      </div>

  <SilkFloatingDock
    {activeTab}
    {activeArtist}
    jamConnected={jamRoom.connected}
    profile={sbProfile}
    hidden={miniMode || (focusMode && !activeArtist && activeTab === 'details')}
    onSelectTab={(tab: DockTab) => {
      if (tab === 'settings' && settingsInitialTab === 'account') {
        settingsInitialTab = 'services';
      }
      goTab(tab);
    }}
  />

  <CommandPalette
    open={showCommandPalette}
    {likedTracks}
    {playlists}
    {enabledSources}
    sleepActive={sleepTimerSec !== null || sleepOnTrackEnd}
    {ramSaverEnabled}
    onClose={() => (showCommandPalette = false)}
    onGoTab={(t) => goTab(t)}
    onPlayTrack={handlePlayTrack}
    onStartWave={() => void handleStartWave(null)}
    onToggleMiniMode={() => void toggleMiniMode()}
    onSetSleepTimer={(m) => setSleepTimer(m)}
    onToggleRamSaver={() => updateRamSaver(!ramSaverEnabled)}
    onOpenArtist={(artist) => handleOpenArtist(artist)}
    onOpenAlbum={(artist, album) => handleOpenAlbum(artist, album)}
    onOpenPlaylist={(plId) => handleOpenPlaylist(plId)}
    onSearchQuery={(q) => {
      quickSearch = q;
      goTab('search');
    }}
  />

  {#if miniMode}
    {@const mTrack = player.current_track}
    {@const mDur = mTrack?.duration || 1}
    {@const mPct = Math.max(0, Math.min(100, (player.position_sec / mDur) * 100))}
    {@const mLiked = mTrack ? likedIds.has(mTrack.id) : false}
    <div
      class="mini-player-shell"
      data-tauri-drag-region
      role="presentation"
      onmousedown={(e) => {
        if (e.button === 0 && api.isTauri() && !(e.target as HTMLElement)?.closest('button, a, input')) {
          void getCurrentWindow().startDragging();
        }
      }}
    >
      <div class="mini-art-wrap" data-tauri-drag-region>
        {#if mTrack?.artwork}
          <img class="mini-art" src={mTrack.artwork} alt={mTrack.title} />
        {:else}
          <div class="mini-art mini-art-empty"><Disc3 size={22} /></div>
        {/if}
      </div>
      <div class="mini-info" data-tauri-drag-region>
        <div class="mini-title">{mTrack ? formatTrackTitle(mTrack) : 'Ничего не играет'}</div>
        <div class="mini-artist">{mTrack?.artist || 'Flowly'}</div>
        {#if miniLyricLine}
          <div class="mini-lyric">{miniLyricLine}</div>
        {/if}
      </div>
      <div class="mini-actions">
        {#if mTrack}
          <button
            type="button"
            class="mini-btn"
            class:liked={mLiked}
            onclick={() => handleToggleLike(mTrack)}
            aria-label="Лайк"
          >
            <Heart size={13} fill={mLiked ? 'currentColor' : 'none'} />
          </button>
        {/if}
        <button type="button" class="mini-btn" onclick={() => handlePrev()} aria-label="Назад">
          <SkipBack size={14} fill="currentColor" />
        </button>
        <button type="button" class="mini-play-btn" onclick={() => handleToggle()} aria-label="Пауза / Плей">
          {#if player.is_playing}
            <Pause size={15} fill="currentColor" />
          {:else}
            <Play size={15} fill="currentColor" />
          {/if}
        </button>
        <button type="button" class="mini-btn" onclick={() => handleNext(true)} aria-label="Вперёд">
          <SkipForward size={14} fill="currentColor" />
        </button>
        <button type="button" class="mini-btn" onclick={toggleMiniMode} title="Развернуть" aria-label="Развернуть">
          <Maximize2 size={13} />
        </button>
      </div>
      <button
        type="button"
        class="mini-progress"
        aria-label="Прогресс воспроизведения"
        title="Нажмите для перемотки"
        onmousedown={(e) => e.preventDefault()}
        onclick={(e) => {
          const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
          const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
          handleSeekVal(Math.round(ratio * mDur));
        }}
      >
        <i style={`width: ${mPct}%`}></i>
      </button>
    </div>
  {/if}

<style>
  .mini-hidden {
    display: none !important;
  }

  .mini-player-shell {
    position: fixed;
    inset: 0;
    z-index: 9999;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px 16px;
    background:
      radial-gradient(circle at 12% 20%, color-mix(in srgb, var(--accent) 13%, transparent), transparent 60%),
      var(--glass-bg-strong);
    border: 1px solid var(--glass-border);
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur-heavy);
    backdrop-filter: var(--glass-blur-heavy);
    -webkit-app-region: drag;
    user-select: none;
  }

  .mini-art-wrap {
    flex-shrink: 0;
  }

  .mini-art {
    width: 56px;
    height: 56px;
    border-radius: var(--radius-sm);
    object-fit: cover;
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.45);
  }

  .mini-art-empty {
    display: grid;
    place-items: center;
    background: var(--glass-pill-bg);
    color: var(--text-muted);
  }

  .mini-info {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mini-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mini-artist {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mini-lyric {
    font-size: 10.5px;
    color: var(--accent-text, var(--accent));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    opacity: 0.92;
  }

  .mini-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    -webkit-app-region: no-drag;
  }

  .mini-btn,
  .mini-play-btn {
    border: none;
    border-radius: 999px;
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: transform var(--dur-silk-fast) var(--silk-ease), background-color var(--dur-silk-fast) var(--silk-ease), color var(--dur-silk-fast) var(--silk-ease);
  }

  .mini-btn {
    width: 28px;
    height: 28px;
    background: transparent;
    color: var(--text-secondary);
  }

  .mini-btn:hover {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .mini-btn.liked {
    color: var(--accent-text, var(--accent));
  }

  .mini-play-btn {
    width: 32px;
    height: 32px;
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .mini-play-btn:hover {
    transform: scale(1.06);
  }

  .mini-progress {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 4px;
    border: none;
    padding: 0;
    cursor: pointer;
    -webkit-app-region: no-drag;
    background: rgba(255, 240, 236, 0.1);
  }

  .mini-progress i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.25s linear;
  }
  .shell {
    position: relative;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-graphite);
    overflow: hidden;
  }

  .bg-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    z-index: 0;
    transition: opacity 0.8s ease, background 0.9s ease;
  }

  /* На вкладках-списках палитровые слои притушаются, чтобы не спорить с контентом;
     свой фон пользователя (bg-custom-wrap) управляется собственным ползунком затемнения */
  .shell.list-tab :global(.bg-layer:not(.bg-custom-wrap)) {
    opacity: 0.5;
  }

  .bg-custom-wrap {
    overflow: hidden;
  }

  .bg-custom-img {
    position: absolute;
    inset: -28px;
    width: calc(100% + 56px);
    height: calc(100% + 56px);
    object-fit: cover;
    transform: scale(1);
    transition: filter 0.2s ease;
    will-change: transform;
  }

  .bg-custom-img.motion {
    animation: custom-bg-ken 24s ease-in-out infinite alternate;
  }

  @keyframes custom-bg-ken {
    from {
      transform: scale(1);
    }
    to {
      transform: scale(1.06);
    }
  }

  .bg-custom-dim {
    position: absolute;
    inset: 0;
    background: #07080d;
  }

  .bg-ambient {
    inset: -60px;
    background:
      radial-gradient(circle 480px at 50% 42%, color-mix(in srgb, var(--ambient-1) 66%, transparent) 0%, color-mix(in srgb, var(--ambient-1) 24%, transparent) 52%, transparent 82%),
      radial-gradient(ellipse 620px 480px at 26% 28%, color-mix(in srgb, var(--ambient-2) 54%, transparent) 0%, transparent 78%),
      radial-gradient(ellipse 580px 520px at 74% 64%, color-mix(in srgb, var(--ambient-3) 50%, transparent) 0%, transparent 80%),
      radial-gradient(ellipse 540px 440px at 78% 24%, color-mix(in srgb, var(--ambient-4) 44%, transparent) 0%, transparent 76%),
      radial-gradient(ellipse 520px 460px at 22% 76%, color-mix(in srgb, var(--ambient-5) 42%, transparent) 0%, transparent 78%),
      radial-gradient(circle at 50% 48%, rgba(6, 6, 9, 0) 32%, rgba(6, 6, 9, 0.82) 100%);
    opacity: 0.94;
  }

  .bg-ambient.playing {
    opacity: 1;
    animation: ambient-drift-a 11s ease-in-out infinite alternate;
  }

  .bg-ambient-orb {
    inset: -80px;
    background:
      radial-gradient(circle 380px at 64% 32%, color-mix(in srgb, var(--ambient-2) 48%, transparent) 0%, transparent 76%),
      radial-gradient(circle 360px at 34% 68%, color-mix(in srgb, var(--ambient-4) 44%, transparent) 0%, transparent 76%),
      radial-gradient(circle 320px at 76% 72%, color-mix(in srgb, var(--ambient-5) 40%, transparent) 0%, transparent 78%),
      radial-gradient(circle 340px at 28% 32%, color-mix(in srgb, var(--ambient-1) 42%, transparent) 0%, transparent 76%);
    opacity: 0.45;
  }

  .bg-ambient-orb.playing {
    opacity: 0.62;
    animation: ambient-drift-b 15s ease-in-out infinite alternate;
  }

  @keyframes ambient-drift-a {
    0% {
      transform: translate3d(-1.5%, -1%, 0) scale(0.98) rotate(-2deg);
    }
    50% {
      transform: translate3d(2%, 1.5%, 0) scale(1.08) rotate(2.5deg);
    }
    100% {
      transform: translate3d(-0.5%, 2%, 0) scale(1.03) rotate(-1deg);
    }
  }

  @keyframes ambient-drift-b {
    0% {
      transform: translate3d(3%, -2%, 0) scale(0.95) rotate(3deg);
    }
    50% {
      transform: translate3d(-3%, 2.5%, 0) scale(1.12) rotate(-4deg);
    }
    100% {
      transform: translate3d(1.5%, 3%, 0) scale(1.02) rotate(2deg);
    }
  }



  .bg-vibe-wrap {
    overflow: hidden;
    background: var(--bg-graphite, #0d0b0c);
  }

  .bg-vibe-img {
    position: absolute;
    inset: -40px;
    width: calc(100% + 80px);
    height: calc(100% + 80px);
    object-fit: cover;
    filter: blur(30px) saturate(1.22) brightness(0.62);
    opacity: 0.78;
    transform: scale(1.06);
  }

  .bg-vibe-scrim {
    position: absolute;
    inset: 0;
    background: radial-gradient(
      ellipse 85% 80% at 50% 42%,
      rgba(13, 11, 12, 0.12) 0%,
      rgba(13, 11, 12, 0.42) 65%,
      rgba(13, 11, 12, 0.68) 100%
    );
  }

  @media (prefers-reduced-motion: reduce) {
    .bg-ambient.playing,
    .bg-ambient-orb.playing,
    .bg-custom-img.motion {
      animation: none;
    }
  }

  .bg-picker-wrap {
    position: relative;
  }

  @keyframes popover-in {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .bg-popover {
    position: absolute;
    top: 34px;
    right: 0;
    width: 240px;
    padding: 10px;
    border-radius: 14px;
    background: var(--glass-bg-strong);
    backdrop-filter: var(--glass-blur-heavy);
    -webkit-backdrop-filter: var(--glass-blur-heavy);
    border: 1px solid var(--glass-border);
    box-shadow: 0 20px 48px rgba(0, 0, 0, 0.68), var(--glass-highlight);
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 50;
    transform-origin: top right;
    animation: popover-in 160ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .bg-pop-title {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    padding: 4px 8px;
  }

  .topbar {
    position: relative;
    z-index: 20;
    flex-shrink: 0;
    height: clamp(50px, 5.4vh, 56px);
    padding: 0 14px 0 18px;
    border-bottom: none;
    background: linear-gradient(180deg, rgba(13, 11, 12, 0.42) 0%, rgba(13, 11, 12, 0.12) 72%, transparent 100%);
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 12px;
    transition: background-color var(--dur-silk-base) var(--silk-ease);
  }

  .shell.list-tab .topbar {
    background: linear-gradient(180deg, rgba(13, 11, 12, 0.34) 0%, rgba(13, 11, 12, 0.08) 72%, transparent 100%);
  }

  .bg-collection-atmo {
    position: absolute;
    inset: 0 0 auto 0;
    height: 490px;
    pointer-events: none;
    z-index: 0;
    background:
      radial-gradient(ellipse 68% 76% at 24% 16%, color-mix(in srgb, var(--tb-ambient, var(--accent)) 36%, transparent), transparent 72%),
      radial-gradient(ellipse 56% 68% at 64% 12%, color-mix(in srgb, var(--tb-ambient-2, var(--ambient-2)) 24%, transparent), transparent 70%),
      radial-gradient(ellipse 52% 60% at 88% 30%, color-mix(in srgb, var(--tb-ambient-3, var(--ambient-3)) 16%, transparent), transparent 72%);
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.98) 0%, rgba(0, 0, 0, 0) 100%);
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.98) 0%, rgba(0, 0, 0, 0) 100%);
  }

  /* В Jam-комнате поиск скрыт — окно контролов прижимается к правому краю */
  .topbar.jam-lock {
    grid-template-columns: 1fr auto;
  }

  .topbar-left {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    font-family: var(--font-display, var(--ui-font));
    font-size: clamp(14px, 1.05vw, 15.5px);
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .brand-name {
    color: var(--text-primary);
  }

  .ota-pill {
    margin-left: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .top-search {
    justify-self: center;
    width: 100%;
    max-width: clamp(300px, 26vw, 400px);
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 12px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--accent) 4%, rgba(255, 245, 242, 0.036));
    border: 1px solid color-mix(in srgb, var(--accent) 10%, rgba(255, 240, 236, 0.05));
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
    transition: border-color var(--dur-silk-fast) var(--silk-ease), background-color var(--dur-silk-fast) var(--silk-ease);
  }

  .top-search:hover,
  :global(html[data-input-modality='keyboard']) .top-search:focus-visible {
    background: color-mix(in srgb, var(--accent) 8%, rgba(255, 245, 242, 0.055));
    border-color: color-mix(in srgb, var(--accent) 32%, transparent);
  }

  .top-search-text {
    flex: 1;
    min-width: 0;
    font-size: clamp(12.5px, 0.92vw, 14px);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .top-search-text.has-query {
    color: var(--text-primary);
  }

  .search-kbd {
    flex-shrink: 0;
    font-family: inherit;
    font-size: 10px;
    font-weight: 600;
    color: var(--text-muted);
    background: rgba(255, 245, 242, 0.045);
    border: 1px solid rgba(255, 240, 236, 0.065);
    border-radius: 6px;
    padding: 1px 6px;
    pointer-events: none;
  }

  .tools-popover {
    width: 318px;
    padding: 14px;
    gap: 12px;
  }

  .tools-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .tools-popover .bg-pop-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
  }

  .tools-grid-2 {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 6px;
  }

  .tool-chip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.07);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    text-align: left;
    min-width: 0;
    cursor: pointer;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease, transform 100ms ease;
  }

  .tool-chip-label {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .bg-swatch {
    width: 26px;
    height: 19px;
    border-radius: 5px;
    flex-shrink: 0;
    border: 1px solid rgba(255, 255, 255, 0.16);
    display: grid;
    place-items: center;
    overflow: hidden;
    position: relative;
  }

  .bg-swatch.swatch-vibe {
    background:
      radial-gradient(circle at 50% 50%, color-mix(in srgb, var(--accent) 85%, #fff) 0%, color-mix(in srgb, var(--ambient-2) 55%, transparent) 48%, rgba(12, 13, 20, 0.95) 85%);
  }

  .bg-swatch.swatch-ambient {
    background:
      radial-gradient(circle at 28% 30%, color-mix(in srgb, var(--ambient-1) 72%, transparent), transparent 65%),
      radial-gradient(circle at 75% 70%, color-mix(in srgb, var(--ambient-2) 70%, transparent), transparent 65%),
      #0c0d14;
  }

  .bg-swatch.swatch-dynamic-lyrics {
    background: linear-gradient(135deg, #16161d, #0a0a0f);
  }

  .swatch-aa {
    font-size: 9.5px;
    font-weight: 900;
    letter-spacing: -0.04em;
    color: #f4f1ea;
    line-height: 1;
  }

  .bg-swatch.swatch-graphite {
    background: linear-gradient(135deg, #22242c, #0d0e12);
  }

  .bg-swatch.swatch-custom-image {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
  }

  .tool-chip:hover {
    background: rgba(255, 255, 255, 0.075);
    color: var(--text-primary);
  }

  .tool-chip:active,
  .seg-btn:active {
    transform: scale(0.96);
  }

  .tool-chip.active {
    background: color-mix(in srgb, var(--accent) 14%, rgba(255, 255, 255, 0.06));
    border-color: color-mix(in srgb, var(--accent) 60%, rgba(255, 255, 255, 0.2));
    color: var(--text-primary);
  }

  .tools-seg-2,
  .tools-seg-5 {
    display: grid;
    gap: 3px;
    padding: 3px;
    border-radius: 9px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid rgba(255, 255, 255, 0.06);
  }

  .tools-seg-2 {
    grid-template-columns: repeat(2, 1fr);
  }

  .tools-seg-5 {
    grid-template-columns: repeat(5, 1fr);
  }

  .seg-btn {
    padding: 5px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease, transform 100ms ease;
  }

  .seg-btn:hover {
    color: var(--text-primary);
  }

  .seg-btn.active {
    background: rgba(255, 255, 255, 0.11);
    color: var(--text-primary);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
  }

  .ram-row-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.06);
    background: rgba(255, 255, 255, 0.025);
    text-align: left;
    cursor: pointer;
    transition: background-color 140ms ease, border-color 140ms ease;
  }

  .ram-row-btn:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .ram-ico {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .ram-row-btn.active .ram-ico {
    background: color-mix(in srgb, var(--accent) 20%, transparent);
    color: var(--text-primary);
  }

  .ram-row-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .ram-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-muted);
  }

  .ram-pill.on {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    color: var(--text-primary);
  }

  .win-btn.sleep-btn.active {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.09);
  }

  .win-btn.sleep-btn {
    position: relative;
    width: clamp(28px, 2.1vw, 32px);
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
  }

  .win-btn.sleep-btn.has-badge {
    width: auto;
    min-width: clamp(28px, 2.1vw, 32px);
    padding: 0 7px;
  }

  .sleep-badge {
    font-size: 10px;
    font-weight: 700;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  .topbar-right {
    justify-self: end;
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .win-controls {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .win-btn {
    width: clamp(28px, 2.1vw, 32px);
    height: clamp(26px, 2vw, 30px);
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .win-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .win-btn.close:hover {
    background: #e11d48;
    color: white;
  }

  .body-frame {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .main-area {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }

  .main-area.dock-pad {
    padding-bottom: 104px;
  }

  .global-unauth-banner {
    margin: 14px 28px 0;
    padding: 12px 16px;
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--accent, #6366f1) 12%, var(--bg-surface));
    border: 1px solid color-mix(in srgb, var(--accent, #6366f1) 34%, transparent);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }

  .global-unauth-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .global-unauth-copy strong {
    font-size: 13.5px;
    color: var(--text-primary);
  }

  .global-unauth-btn {
    flex-shrink: 0;
    padding: 8px 16px;
    border-radius: var(--radius-sm);
    border: none;
    background: var(--accent, #6366f1);
    color: var(--on-accent, #ffffff);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .global-unauth-btn:hover {
    filter: brightness(1.08);
  }

  .tab-keep {
    display: contents;
  }

  .tab-keep.tab-hidden {
    display: none;
  }

  .eq-wrap {
    padding: 20px 28px;
  }

  .tb-mini-player {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    width: clamp(236px, 21vw, 286px);
    padding: 0 8px 2px 5px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 10%, rgba(255, 240, 236, 0.05));
    background: color-mix(in srgb, var(--accent) 4%, rgba(255, 245, 242, 0.036));
    overflow: visible;
    flex-shrink: 0;
    transition: border-color var(--dur-silk-fast) var(--silk-ease), background-color var(--dur-silk-fast) var(--silk-ease);
  }

  .tb-mini-track {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text-primary);
    padding: 0;
    border-radius: 7px;
    cursor: pointer;
    text-align: left;
    outline: none;
  }

  .tb-mini-track:focus,
  .tb-c-btn:focus,
  .tb-play-btn:focus,
  .tb-mini-progress:focus {
    outline: none;
  }

  .tb-mini-art {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    object-fit: cover;
    flex-shrink: 0;
    display: grid;
    place-items: center;
    background: rgba(255, 245, 242, 0.06);
    transition: opacity 180ms var(--silk-ease, ease);
  }

  .tb-mini-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
    transition: opacity 180ms var(--silk-ease, ease), color 180ms var(--silk-ease, ease);
  }

  .tb-mini-controls {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .tb-c-btn {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms var(--silk-ease, ease), color 140ms var(--silk-ease, ease);
  }

  .tb-c-btn:hover,
  .tb-c-btn.active {
    background: rgba(255, 245, 242, 0.08);
    color: var(--text-primary);
  }

  .tb-play-btn {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    display: grid;
    place-items: center;
    cursor: pointer;
    outline: none;
    transition: background-color 140ms var(--silk-ease, ease), transform 140ms var(--silk-ease, ease), filter 140ms var(--silk-ease, ease);
  }

  .tb-play-btn:hover {
    background: rgba(255, 245, 242, 0.08);
    filter: brightness(1.1);
  }

  .tb-vol-wrap {
    position: relative;
  }

  .tb-vol-popover {
    position: absolute;
    top: calc(100% + 10px);
    right: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--glass-border);
    background: var(--glass-bg-strong);
    -webkit-backdrop-filter: var(--glass-blur-heavy);
    backdrop-filter: var(--glass-blur-heavy);
    box-shadow: var(--glass-highlight), 0 14px 36px rgba(0, 0, 0, 0.55);
    width: 148px;
    animation: popover-in var(--dur-silk-fast) var(--silk-ease);
  }

  .tb-vol-popover :global(.rx-slider-root) {
    flex: 1;
  }

  .tb-vol-pct {
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    min-width: 26px;
    text-align: right;
  }

  .tb-mini-progress {
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 0;
    height: 2px;
    border: none;
    padding: 0;
    background: rgba(255, 245, 242, 0.1);
    border-radius: 999px;
    overflow: hidden;
    cursor: pointer;
    outline: none;
  }

  .tb-mini-progress-fill {
    display: block;
    height: 100%;
    background: var(--accent-text, var(--accent));
    border-radius: 999px;
    transition: width 150ms linear;
  }

  .about-close {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: none;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .about-close:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
  }

  .update-modal {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .update-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .update-head-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .update-icon-badge {
    width: 40px;
    height: 40px;
    border-radius: var(--radius-md);
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 240, 236, 0.04));
    border: 1px solid color-mix(in srgb, var(--accent) 34%, transparent);
    color: var(--accent-text, var(--accent));
    flex-shrink: 0;
  }

  .update-kicker {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--accent-text, var(--accent));
  }

  .update-head h3 {
    margin: 2px 0 0;
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .update-date {
    display: inline-block;
    margin-top: 2px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .update-changelog-box {
    padding: 14px 16px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: 270px;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .update-changelog-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .update-changelog-title {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .update-lang-switch {
    display: inline-flex;
    padding: 2px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .update-lang-switch button {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 700;
    padding: 3px 8px;
    border-radius: 6px;
    cursor: pointer;
    transition: background-color 0.15s ease, color 0.15s ease;
  }

  .update-lang-switch button.active {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .update-changelog-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .update-gh-row {
    display: flex;
    justify-content: flex-end;
    padding-top: 6px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .update-gh-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 6px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .update-gh-link:hover {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .update-close-btn {
    border-radius: 8px;
    padding: 6px;
    transition: background-color 0.15s ease, color 0.15s ease;
  }

  .update-close-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .update-progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .update-progress-row {
    display: flex;
    justify-content: space-between;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .update-progress-track {
    height: 6px;
    border-radius: 999px;
    background: rgba(255, 240, 236, 0.08);
    overflow: hidden;
  }

  .update-progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
    transition: width var(--dur-silk-base) var(--silk-ease);
  }

  .update-progress-fill.indeterminate {
    width: 45%;
    animation: update-slide 1.1s ease-in-out infinite alternate;
  }

  @keyframes update-slide {
    from {
      transform: translateX(-15%);
    }
    to {
      transform: translateX(135%);
    }
  }

  .update-err {
    padding: 9px 12px;
    border-radius: 9px;
    background: rgba(244, 63, 94, 0.14);
    border: 1px solid rgba(244, 63, 94, 0.35);
    color: #fda4af;
    font-size: 12px;
    line-height: 1.4;
  }

  .update-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 2px;
  }

  .update-later-btn,
  .update-now-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), filter var(--dur-silk-fast) var(--silk-ease);
  }

  .update-later-btn {
    background: var(--glass-pill-bg);
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .update-later-btn:hover:not(:disabled) {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .update-now-btn {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .update-now-btn:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .update-later-btn:disabled,
  .update-now-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  :global(html.flowly-hidden) *,
  :global(html.flowly-hidden) *::before,
  :global(html.flowly-hidden) *::after {
    animation-play-state: paused !important;
  }
</style>
