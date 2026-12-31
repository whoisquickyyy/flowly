export type SourceKind = 'yandex' | 'soundcloud' | 'local';
export type ProxyMode = 'direct' | 'socks5' | 'http';
export type RepeatMode = 'off' | 'all' | 'one';
export type BackgroundMode =
  | 'ambient'
  | 'vibe'
  | 'graphite'
  | 'dynamic-lyrics'
  | 'custom-image';

export interface CustomBgConfig {
  blurPx: number;
  dimPct: number;
  motion: boolean;
  detailsOnly: boolean;
  accentFromBg: boolean;
}
export type LayoutStyle = 'modern-analog' | 'tv-mode';
export type MixPreset = 'auto' | 'fade' | 'rise' | 'muffle' | 'bass-swap' | 'bass-cut';
export type CrossfadeCurve = 'equal-power' | 's-curve' | 'linear';
export type WaveMood = 'mix' | 'energy' | 'chill' | 'discovery' | 'favorites';

export interface WaveConfig {
  sourceFilter: SourceKind | null;
  mood: WaveMood;
  /** Явно выбранные настройки волны (serializedSeed'ы rotor/wave/settings) */
  seeds?: string[];
}

// Группы настроек «Моей волны» (rotor/wave/settings): Под занятие / По характеру / Под настроение / По языку
export interface WaveSettingOption {
  name: string;
  seed: string;
  image?: string;
}

export interface WaveSettingGroupUI {
  name: string;
  options: WaveSettingOption[];
}

export interface MixConfig {
  enabled: boolean;
  preset: MixPreset;
  curve: CrossfadeCurve;
  durationSec: number;
}
export type LibrarySection =
  | 'allTracks'
  | 'albums'
  | 'artists'
  | 'playlists'
  | 'likedSongs'
  | 'recentlyPlayed'
  | 'localFiles';

export interface ProxyConfig {
  mode: ProxyMode;
  host: string;
  port: number;
  username?: string | null;
  password?: string | null;
}

export interface ProviderCapabilities {
  can_search: boolean;
  can_stream_in_app: boolean;
  can_remote_control: boolean;
  can_seek: boolean;
  can_control_volume: boolean;
  can_read_library: boolean;
  can_read_playlists: boolean;
  auth_method: string;
  playback_note: string;
}

export interface AuthStatus {
  source: SourceKind;
  connected: boolean;
  account_name: string | null;
  capabilities: ProviderCapabilities;
}

export interface SourceStatus {
  source: SourceKind;
  name: string;
  proxy: ProxyConfig;
  is_reachable: boolean | null;
  latency_ms: number | null;
  last_error: string | null;
  auth: AuthStatus;
}

export interface Track {
  id: string;
  title: string;
  artist: string;
  album: string;
  artwork: string;
  duration: number;
  source: SourceKind;
  genre: string | null;
  releaseYear: number | null;
  playbackUrl: string | null;
  externalUrl: string;
  audioQuality: string | null;
  rating: number | null;
  accentColor: string;
  explicit?: boolean;
  version?: string | null;
  disc?: number | null;
}

export interface Playlist {
  id: string;
  title: string;
  description: string | null;
  source: SourceKind | null;
  isLocal: boolean;
  artwork: string | null;
  tracks: Track[];
}

export interface SearchArtistItem {
  id: string;
  name: string;
  artwork: string | null;
  available: boolean;
  source: SourceKind;
}

export interface SearchAlbumItem {
  id: string;
  title: string;
  artist: string;
  artwork: string | null;
  year: number | null;
  trackCount: number | null;
  releaseType: string | null;
  available: boolean;
  source: SourceKind;
}

export interface SearchPlaylistItem {
  id: string;
  title: string;
  owner: string | null;
  artwork: string | null;
  trackCount: number | null;
  source: SourceKind;
}

export interface SearchBestResult {
  kind: string;
  track: Track | null;
  artist: SearchArtistItem | null;
  album: SearchAlbumItem | null;
  playlist: SearchPlaylistItem | null;
}

export interface GroupedSearchResult {
  source: SourceKind;
  sourceName: string;
  tracks: Track[];
  best?: SearchBestResult | null;
  artists?: SearchArtistItem[];
  albums?: SearchAlbumItem[];
  playlists?: SearchPlaylistItem[];
  error: string | null;
}

// ── Вкладка «Тренды» (лендинг Яндекса) ──────────────────────
export interface LandingBlockDef {
  id: string;
  kind: string;
  title: string;
  uri: string | null;
  more: boolean;
  more_target: string | null;
  text: string;
  lines: number;
}

export interface LandingTabDef {
  id: string;
  title: string;
  subtitle: string;
  covers: string[];
  blocks: LandingBlockDef[];
}

export interface LandingSkeleton {
  title: string;
  head: LandingBlockDef[];
  tabs: LandingTabDef[];
  selected: number;
}

export interface LandingCard {
  title: string;
  subtitle: string;
  sub2: string;
  extra: string;
  covers: string[];
  round: boolean;
  explicit: boolean;
  likes: number | null;
  bg: string | null;
  fg: string | null;
  pos: number;
  /** 1 same, 2 up, 3 down, 4 new */
  trend: number;
  target: string;
}

export interface LandingTabData {
  title: string;
  cover: string | null;
  cards: LandingCard[];
}

export interface LandingBlock {
  cards: LandingCard[];
  tabs: LandingTabData[];
  tracks: Track[];
  chart: Array<[number, number]>;
  cover: string | null;
  target: string | null;
}

export type VibePreset = 'off' | 'slowed' | 'nightcore' | 'auto';

export interface AudioEffectsConfig {
  eq_enabled: boolean;
  preset: string;
  bands: number[];
  preamp_db?: number;
  crossfade_sec: number;
  normalize_volume: boolean;
  loudness_target_lufs?: number;
  bass_boost: number;
  spatial_audio: boolean;
}

export interface LoudnessResult {
  track_id: string;
  source: SourceKind;
  integrated_lufs: number;
  true_peak: number;
  gain_db: number;
  gain_linear: number;
}

export type LyricsSyncType = 'none' | 'lineSynced' | 'wordSynced' | 'instrumental';
export type LyricsResultState = 'found' | 'instrumental' | 'notFound' | 'temporaryFailure';

export interface LyricsWord {
  timeMs: number;
  endMs?: number | null;
  text: string;
}

export interface LyricsLine {
  timeMs: number | null;
  endMs?: number | null;
  text: string;
  words?: LyricsWord[];
  isInstrumentalBreak?: boolean;
}

export interface LyricsResponse {
  synced: boolean;
  source: string;
  lines: LyricsLine[];
  syncType?: LyricsSyncType | null;
  state?: LyricsResultState | null;
  confidence?: number | null;
  providerOffsetMs?: number;
  userOffsetMs?: number;
  canonicalKey?: string | null;
}

export interface NetworkLyricsSettings {
  doh_enabled: boolean;
  doh_provider: string;
  discord_rpc_enabled: boolean;
  discord_client_id: string;
  discord_rpc_mode?: 'track' | 'artist' | 'activity';
  discord_rpc_status?: 'app' | 'track' | 'artist';
  discord_rpc_hide_paused?: boolean;
  discord_rpc_show_button?: boolean;
  close_to_tray: boolean;
  dynamic_theme_enabled: boolean;
  weather_city: string;
}

export interface WeatherAtmosphere {
  city: string;
  tempC: number;
  weatherKind: 'clear' | 'cloudy' | 'rain' | 'snow' | 'storm' | 'fog';
  summary: string;
}

export type ActivityCategory = 'flowly' | 'coding' | 'gaming' | 'video' | 'other';

export interface ActivityInfo {
  category: ActivityCategory;
  appName: string;
  title: string;
}

export interface ActivityConfig {
  enabled: boolean;
  codingPlaylistId: string;
  codingEqPreset: string;
  codingEco: boolean;
  gamingEqPreset: string;
  gamingEco: boolean;
  videoAutoPause: boolean;
  videoAutoResume: boolean;
  customGames: string;
}

export interface ArtistRelease {
  id: string;
  title: string;
  artwork: string;
  year: number | null;
  releaseType: string | null;
  releaseDate: string | null;
  trackCount: number | null;
  externalUrl: string;
}

export interface SimilarArtist {
  id: string;
  name: string;
  artwork: string | null;
}

export interface ArtistYandexInfo {
  id: string;
  name: string;
  artwork: string | null;
  monthlyListeners: number | null;
  latestRelease: ArtistRelease | null;
  externalUrl: string;
  similarArtists?: SimilarArtist[];
  albums?: ArtistRelease[];
  singles?: ArtistRelease[];
  popularTracks?: Track[];
  allTracks?: Track[];
  genres?: string[];
}

export type RecapPeriod = 'day' | 'week' | 'month' | 'year' | 'all';

export interface RecapArtistStat {
  name: string;
  plays: number;
  totalSec: number;
  artwork: string;
}

export interface RecapTrackStat {
  track: Track;
  plays: number;
  totalSec: number;
}

export interface RecapGenreStat {
  genre: string;
  plays: number;
  percent: number;
}

export interface RecapSummary {
  badge: string;
  headline: string;
  description: string;
  accentColor: string;
}

export interface RecapDiscovery {
  artist: string;
  track: Track;
}

export interface ListeningRecap {
  period: RecapPeriod;
  totalPlays: number;
  uniqueTracks: number;
  uniqueArtists: number;
  totalSec: number;
  topGenre: string | null;
  genres: RecapGenreStat[];
  topArtists: RecapArtistStat[];
  topTracks: RecapTrackStat[];
  summary: RecapSummary;
  hourlyPlays?: number[];
  peakHour?: number | null;
  streakDays?: number;
  discovery?: RecapDiscovery | null;
}

export interface TrackSample {
  title: string;
  artist: string;
  relation: string;
  mbid: string;
}

export interface TrackSamplesResponse {
  samples: TrackSample[];
  whosampledUrl: string;
}

export type PlaybackContext =
  | { kind: 'neutral' }
  | { kind: 'wavePersonal' }
  | { kind: 'waveArtist'; artist_id: string; artist_name: string }
  | { kind: 'waveTrack'; track_id: string; title: string }
  | { kind: 'waveStation'; tag: string; title: string }
  | { kind: 'likedTracks' }
  | { kind: 'playlist'; id: string; title: string }
  | { kind: 'album'; id: string; title: string }
  | { kind: 'artist'; id: string; name: string }
  | { kind: 'search'; query: string }
  | { kind: 'chart' }
  | { kind: 'localLibrary' }
  | { kind: 'together'; room_id: string }
  | { kind: 'custom'; label: string };

export type PlaybackOrderMode = 'original' | 'shuffle' | 'smartMix';

export interface SmartQueueDiagnostics {
  orderMode: string;
  contextKey: string;
  collectionSize: number;
  queueSize: number;
  musicIndexCoveragePct: number;
  analyzedTracksInQueue: number;
  candidateCount: number;
  analyzedCandidateCount: number;
  selectedTrackId: string | null;
  selectionReason: string;
  bpmCompatScore: number | null;
  harmonicCompatScore: number | null;
  predictedStrategy: string | null;
  fallbackReason: string | null;
  planningTimeUs: number;
  queueRevision: number;
  beforeTop10?: string[];
  afterTop10?: string[];
  changedPositionsCount?: number;
  noReorderReason?: string | null;
}

export interface PlayerState {
  current_track: Track | null;
  is_playing: boolean;
  position_sec: number;
  volume: number;
  shuffle: boolean;
  order_mode?: PlaybackOrderMode;
  repeat: RepeatMode;
  queue: Track[];
  shuffle_order?: string[];
  playback_context?: PlaybackContext;
  queue_generation?: number;
  queue_revision?: number;
  current_queue_entry_id?: string | null;
  queue_entry_ids?: string[];
}

export type ConfidenceTier = 'confirmed' | 'estimated' | 'unknown';

export interface LegacyAnalysisSnapshot {
  trackId: string;
  bpm: number;
  headCueSec: number;
  headVocal: number;
  tailVocal: number;
  integratedLufs: number | null;
  camelotKey: string | null;
  confidenceTier: ConfidenceTier;
}

export interface AnalysisDiagnostics {
  lastDurationMs: number;
  avgDurationMs: number;
  queueDepth: number;
  activeWorkers: number;
  cacheHits: number;
  cacheMisses: number;
  cancelledTasks: number;
  analyzedTracksCount: number;
  peakDecodedBufferBytes: number;
  extraDownloadsCount: number;
}

export interface MusicIndexStats {
  schemaVersion: number;
  indexedTracks: number;
  confirmedTracks: number;
  estimatedTracks: number;
  diagnostics: AnalysisDiagnostics;
}

export type AutoMixPlannerMode = 'legacy' | 'hybrid';
export type AudioEngineBackend = 'webaudio' | 'native';

export interface NativeAudioDiagnostics {
  backend: AudioEngineBackend;
  active: boolean;
  state: string;
  positionSec: number;
  durationSec: number;
  sampleRate: number;
  bufferFillPct: number;
  underrunCount: number;
  callbackCount: number;
  reconnectCount: number;
  deviceLost: boolean;
  deviceName: string | null;
  eof: boolean;
  seekSeq: number;
  processRssMb: number;
  sourceKind: string;
  lastError: string | null;
  executedRecipe?: string;
  executedFxStyle?: string;
  executedLoopMode?: string;
  beatSyncRatio?: number;
  timingErrorMs?: number;
  crossfadeActive?: boolean;
  standbyDeckReady?: boolean;
  transitionId?: number;
  transitionPhase?: 'Idle' | 'Scheduled' | 'Mixing' | 'Completed' | 'Cancelled';
  transitionProgress?: number;
  transitionDurationSec?: number;
  activeDeck?: 'A' | 'B';
  incomingPositionSec?: number;
  incomingDurationSec?: number;
}

export type LegacyFxPreset = 'fade' | 'rise' | 'muffle' | 'bass-swap' | 'bass-cut';
export type FxVolumeCurve = 'equal-power' | 's-curve' | 'linear';
export type FxFilterType = 'allpass' | 'lowpass' | 'highpass';
export type FxRampKind = 'set' | 'exponential' | 'linear';
export type FxExecutionPhase = 'planned' | 'armed' | 'executing' | 'completed' | 'cancelled';

export interface FxFilterKeyframe {
  atNow: boolean;
  offsetRatio: number;
  freqHz: number;
  ramp: FxRampKind;
}

export interface FxFilterLane {
  filterType: FxFilterType;
  q: number | null;
  initialFreqHz: number;
  keyframes: FxFilterKeyframe[];
}

export interface FxGainAutomation {
  curve: FxVolumeCurve;
  steps: number;
  inCurve: number[];
  outCurve: number[];
  holdDuringDelay: boolean;
}

export interface FxTransitionLifecycle {
  transitionId: number;
  phase: FxExecutionPhase;
  preStartResetToAllpass: boolean;
  cancelPreviousAutomation: boolean;
  requiresAudioClock: boolean;
  cancellableOnSeek: boolean;
  cancellableOnSkip: boolean;
  cancellableOnQueueChange: boolean;
  preserveOnPause: boolean;
}

export interface TransitionFxPlan {
  schemaVersion: number;
  preset: LegacyFxPreset;
  volumeCurve: FxVolumeCurve;
  durationSec: number;
  delaySec: number;
  isInstantCut: boolean;
  gain: FxGainAutomation;
  incomingFilter: FxFilterLane;
  outgoingFilter: FxFilterLane;
  lifecycle: FxTransitionLifecycle;
  incomingGainLinear: number;
  outgoingGainLinear: number;
  headroomDb: number;
}

export type AutoMixTimelineMode = 'Classic' | 'Intelligent' | 'DjMix';

export interface TransitionRecipeDto {
  recipeName: string;
  gainProfile: string;
  eqMode: string;
  filterMode: string;
  tempoMode: string;
  loopMode: string;
  loopDurationBeats: number;
  fxStyle: string;
  vocalPocketDb: number;
  echoTailWet: number;
  reverbWashWet: number;
  dropSwapActive: boolean;
  suitabilityScore: number;
  selectionReasons: string[];
}

export interface HybridTransitionPlan {
  fromTrackId: string;
  toTrackId: string;
  strategy: string;
  fallbackStrategy: string;
  fallbackReason: string | null;
  outStartSourceSec: number;
  outEndSourceSec: number;
  inStartSourceSec: number;
  alternativeInCuesSec?: number[];
  durationSec: number;
  fromBpm: number | null;
  toBpm: number | null;
  targetTempoRatio: number;
  preservePitch: boolean;
  halfDoubleMatched: boolean;
  keyCompatibility: string;
  fromCamelot: string | null;
  toCamelot: string | null;
  energyDelta: number | null;
  volumeProfile: string;
  eqMode: string;
  filterMode: string;
  bassSwapMidpointRatio: number;
  confidence: number;
  fromBpmConfidence: number | null;
  toBpmConfidence: number | null;
  fromAnalysisReady: boolean;
  toAnalysisReady: boolean;
  reasons: string[];
  planningTimeUs: number;
  timelineMode?: AutoMixTimelineMode;
  requestedRecipe?: TransitionRecipeDto;
  executedRecipe?: string;
  requestedLoop?: string;
  executedLoop?: string;
  fxPlan?: TransitionFxPlan;
}

export type HybridExecutedPlanner = 'legacy' | 'hybrid' | 'smooth_fade_fallback';
export type AnalysisReadiness = 'ready' | 'missing' | 'analyzing';
export type HybridPlanStatus = 'idle' | 'planning' | 'ready' | 'fallback' | 'error';

export interface TransitionHistoryEntry {
  strategy: string;
  executedPlanner: HybridExecutedPlanner;
  requestedRecipe?: string | null;
  executedRecipe?: string | null;
  requestedLoop?: string | null;
  executedLoop?: string | null;
  readinessA: AnalysisReadiness;
  readinessB: AnalysisReadiness;
  planningTimeUs: number | null;
  timingErrorMs: number | null;
  fallbackReason: string | null;
  timestampMs: number;
}

export interface AutoMixHybridDiagnostics {
  plannerMode: AutoMixPlannerMode;
  requestedPlanner: AutoMixPlannerMode;
  executedPlanner: HybridExecutedPlanner;
  analysisReadinessA: AnalysisReadiness;
  analysisReadinessB: AnalysisReadiness;
  planStatus: HybridPlanStatus;
  planningTimeUs: number | null;
  strategy: string;
  fromBpm: number | null;
  toBpm: number | null;
  fromCamelot: string | null;
  toCamelot: string | null;
  confidence: number | null;
  plannedStartSec: number | null;
  actualStartSec: number | null;
  timingErrorMs: number | null;
  inStartSec: number | null;
  outStartSec: number | null;
  tempoStretchRatio: number | null;
  fallbackReason: string | null;
  preloadReady: boolean;
  completedTransitions: number;
  cancelledTransitions: number;
  transitionId: number;
  plannedTriggerSec: number | null;
  plannedDurationSec: number | null;
  activeEffect: string | null;
  mixingActive: boolean;
  mixingStartedCtxSec: number | null;
  mixingDurationSec: number | null;
  plannerCallsCount: number;
  plannerCallsPerSec: number;
  replanCount: number;
  analysisRequestsCount: number;
  dedupHitsCount: number;
  lastCancelReason: string | null;
  transitionHistory: TransitionHistoryEntry[];
}

export interface ShadowComparisonReport {
  fromTrackId: string;
  toTrackId: string;
  coreStrategy: string;
  coreDurationSec: number;
  coreBpmFrom: number | null;
  coreBpmTo: number | null;
  coreTempoRatio: number;
  coreConfidence: number;
  fallbackReason: string | null;
}

export interface WindowDiversityStats {
  windowSize: number;
  trackCount: number;
  uniqueTracks: number;
  uniqueArtists: number;
  topArtistName: string;
  topArtistCount: number;
  topArtistConcentration: number;
  crossSessionRepeats: number;
  consecutiveArtistRepeats: number;
  previouslySkippedCount: number;
}

export interface RotorDiagnostics {
  waveGeneration: number;
  feedbackSent: number;
  feedbackAccepted: number;
  feedbackFailed: number;
  deferredFeedbackCount: number;
  recentHistorySize: number;
  duplicateTracksCount: number;
  crossSessionRepeats: number;
  uniqueArtistsCount: number;
  maxArtistConcentration: number;
  batchRefreshCount: number;
  rawBatchWindows: WindowDiversityStats[];
  queueWindows: WindowDiversityStats[];
  lastFeedbackError?: string | null;
  playsAccepted?: number;
  playsFailed?: number;
  rotorFeedbackQueued?: number;
  rotorFeedbackSent?: number;
  rotorFeedbackAccepted?: number;
  rotorFeedbackFailed?: number;
  trackStartedOk?: number;
  trackStartedErr?: number;
  skipQueued?: number;
  trackFinishedQueued?: number;
  dislikeQueued?: number;
  httpStatusCounts?: Record<string, number>;
}

export interface TopArtistStat {
  artist: string;
  count: number;
  sharePct: number;
}

export interface WaveSessionSummary {
  recordingEnabled: boolean;
  totalPlayed: number;
  uniqueTracks: number;
  uniqueArtists: number;
  topArtists: TopArtistStat[];
  repeatedTracksCount: number;
  crossSessionRepeatsCount: number;
  previouslySkippedReappearedCount: number;
  feedbackAccepted: number;
  feedbackFailed: number;
  batchRefreshCount: number;
  avgBatchFetchMs: number;
  maxBatchFetchMs: number;
  batchBoundaryPausesCount: number;
  maxBatchBoundaryPauseMs: number;
  rawRotorTracksTotal: number;
  rawRotorUniqueTracks: number;
  rawRotorUniqueArtists: number;
  rawTopArtists: TopArtistStat[];
  filteredOutCount: number;
  storageBytes: number;
}

export interface AutoMixSessionSummary {
  enabled: boolean;
  sessionId: string;
  startedAtMs: number;
  totalEvents: number;
  completedTransitions: number;
  cancelledTransitions: number;
  replanCount: number;
  plannerCalls: number;
  dedupHits: number;
  analysisRequests: number;
  cacheHits: number;
  cacheMisses: number;
  preloadDoneCount: number;
  preloadCancelCount: number;
  avgTimingErrorMs: number | null;
  maxTimingErrorMs: number | null;
  strategyCounts: Record<string, number>;
  dspPresetCounts: Record<string, number>;
  fallbackCounts: Record<string, number>;
  storageBytes: number;
  sessionFile: string;
  analysisRequestedCount?: number;
  analysisPendingCount?: number;
  analysisCompletedCount?: number;
  analysisFailedCount?: number;
  analysisCacheHits?: number;
  analysisLastFailureReason?: string | null;
}

export interface QueueSessionSummary {
  enabled: boolean;
  sessionId: string;
  startedAtMs: number;
  collectionId: string;
  collectionSize: number;
  loadedCount: number;
  totalPlayed: number;
  uniqueTracks: number;
  uniqueArtists: number;
  repeatsCount: number;
  queueRebuildsCount: number;
  paginationAppendsCount: number;
  modeChangesCount: number;
  musicIndexCoveragePct: number;
  unexploredPlayedCount: number;
  unexploredRatioPct: number;
  analyzedCompatibleCount: number;
  analyzedIncompatibleCount: number;
  unknownCompatCount: number;
  analyzedCompatibilityPct: number;
  sessionOverlapWithPreviousPct: number;
  avgHistoryPenalty: number;
  nearTieSelectionsCount: number;
  storageBytes: number;
  sessionFile: string;
  analysisRequestedCount?: number;
  analysisPendingCount?: number;
  analysisCompletedCount?: number;
  analysisFailedCount?: number;
  analysisCacheHits?: number;
  analysisLastFailureReason?: string | null;
}

export interface DiagnosticsOverview {
  automix: AutoMixSessionSummary;
  queue: QueueSessionSummary;
  logsDir: string;
  totalStorageBytes: number;
}
