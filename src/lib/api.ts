import { invoke } from '@tauri-apps/api/core';
import type {
  ActivityInfo,
  AudioEffectsConfig,
  LoudnessResult,
  ArtistYandexInfo,
  GroupedSearchResult,
  HybridTransitionPlan,
  LandingBlock,
  LandingSkeleton,
  LegacyAnalysisSnapshot,
  ListeningRecap,
  MusicIndexStats,
  RotorDiagnostics,
  ShadowComparisonReport,
  WaveSessionSummary,
  RecapPeriod,
  TrackSamplesResponse,
  LibrarySection,
  LyricsResponse,
  NetworkLyricsSettings,
  PlaybackContext,
  PlaybackOrderMode,
  PlayerState,
  Playlist,
  ProxyConfig,
  SmartQueueDiagnostics,
  SourceKind,
  SourceStatus,
  Track,
} from './types';

export const isTauri = () =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function getLibrarySection(
  section: LibrarySection,
  sourceFilter: SourceKind | null
): Promise<Track[]> {
  return invoke<Track[]>('get_library_section', { section, sourceFilter });
}

export async function searchGroupedPage(
  query: string,
  page: number,
  sourceFilter: SourceKind | null
): Promise<GroupedSearchResult[]> {
  return invoke<GroupedSearchResult[]>('search_grouped_page', { query, page, sourceFilter });
}

export async function searchGrouped(
  query: string,
  sourceFilter: SourceKind | null
): Promise<GroupedSearchResult[]> {
  return searchGroupedPage(query, 0, sourceFilter);
}

export async function getPlayerState(): Promise<PlayerState> {
  return invoke<PlayerState>('get_player_state');
}

export async function playTrack(
  track: Track,
  queue?: Track[],
  context?: PlaybackContext,
  orderMode?: PlaybackOrderMode,
): Promise<PlayerState> {
  return invoke<PlayerState>('play_track', {
    track,
    queue: queue ?? null,
    context: context ?? null,
    orderMode: orderMode ?? null,
  });
}

export async function startMyWave(
  sourceFilter: SourceKind | null = null,
  seeds?: string[],
): Promise<PlayerState> {
  return invoke<PlayerState>('start_my_wave', { sourceFilter, seeds: seeds ?? null });
}

export async function waveSettingGroups(): Promise<Record<string, unknown> | null> {
  if (!isTauri()) return null;
  return invoke<Record<string, unknown>>('wave_setting_groups').catch((e) => {
    console.warn('[wave] настройки волны не загрузились:', e);
    return null;
  });
}

export async function censorFetchList(): Promise<Record<string, string>> {
  if (!isTauri()) return {};
  return invoke<Record<string, string>>('censor_fetch_list').catch(() => ({}));
}

export async function updateWaveSettings(seeds: string[]): Promise<void> {
  if (!isTauri()) return;
  await invoke('update_wave_settings', { seeds }).catch(() => {});
}

export async function getLikedIds(): Promise<string[]> {
  return invoke<string[]>('get_liked_ids');
}

export async function toggleLikeTrack(track: Track, liked: boolean): Promise<string[]> {
  return invoke<string[]>('toggle_like_track', { track, liked });
}

export async function togglePlayback(): Promise<PlayerState> {
  return invoke<PlayerState>('toggle_playback');
}

export async function nextTrack(manual = false): Promise<PlayerState> {
  return invoke<PlayerState>('next_track', { manual });
}

export async function revalidatePlaybackUrl(track: Track): Promise<string | null> {
  return invoke<string | null>('revalidate_playback_url', { track });
}

export async function warmUpNextTracks(count = 3): Promise<void> {
  return invoke<void>('warm_up_next_tracks', { count }).catch(() => {});
}

export async function topUpWave(): Promise<PlayerState> {
  return invoke<PlayerState>('top_up_wave');
}

export async function relayServerStart(port: number): Promise<{ address: string; port: number }> {
  return invoke('relay_server_start', { port });
}

export async function relayServerStop(): Promise<void> {
  return invoke<void>('relay_server_stop').catch(() => {});
}

export async function relayServerRunning(): Promise<boolean> {
  return invoke<boolean>('relay_server_running').catch(() => false);
}

export async function relayInviteNew(): Promise<string> {
  return invoke<string>('together_relay_invite_new');
}

export async function relayServerLocalIp(): Promise<string | null> {
  return invoke<string | null>('relay_server_local_ip');
}

export type StationKind = 'deep_cuts' | 'fresh_drops' | 'same_artist';

export async function startStation(kind: StationKind): Promise<PlayerState> {
  return invoke<PlayerState>('start_station', { kind });
}

export async function clearRestoredSession(): Promise<PlayerState> {
  return invoke<PlayerState>('clear_restored_session');
}

export async function rotorTrackStarted(track: Track): Promise<void> {
  return invoke<void>('rotor_track_started', { track }).catch(() => {});
}

export async function prevTrack(): Promise<PlayerState> {
  return invoke<PlayerState>('prev_track');
}

export async function seekTo(positionSec: number): Promise<number> {
  return invoke<number>('seek_to', { positionSec });
}

export async function setVolume(volume: number): Promise<void> {
  return invoke<void>('set_volume', { volume });
}

export async function toggleShuffle(): Promise<PlayerState> {
  return invoke<PlayerState>('toggle_shuffle');
}

export async function setPlaybackOrderMode(mode: PlaybackOrderMode): Promise<PlayerState> {
  return invoke<PlayerState>('set_playback_order_mode', { mode });
}

export async function appendQueueTracks(
  tracks: Track[],
  expectedGeneration?: number,
): Promise<PlayerState> {
  return invoke<PlayerState>('append_queue_tracks', {
    tracks,
    expectedGeneration: expectedGeneration ?? null,
  });
}

export async function protectNextQueueEntry(): Promise<void> {
  return invoke<void>('protect_next_queue_entry').catch(() => {});
}

export async function getSmartQueueDiagnostics(): Promise<SmartQueueDiagnostics | null> {
  return invoke<SmartQueueDiagnostics | null>('get_smart_queue_diagnostics');
}

export async function cycleRepeat(): Promise<PlayerState> {
  return invoke<PlayerState>('cycle_repeat');
}

export async function getSourcesStatus(): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('get_sources_status');
}

export async function updateSourceProxy(
  source: SourceKind,
  config: ProxyConfig
): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('update_source_proxy', { source, config });
}

export async function testSourceConnection(source: SourceKind): Promise<SourceStatus> {
  return invoke<SourceStatus>('test_source_connection', { source });
}

export async function connectYandex(token: string): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('connect_yandex', { token });
}

export interface SoundCloudOAuthStatus {
  sessionId: string | null;
  pending: boolean;
  authenticated: boolean;
  accountName: string | null;
  authUrl: string | null;
  error: string | null;
}

export interface SoundCloudPollResult {
  status: SoundCloudOAuthStatus;
  sources: SourceStatus[] | null;
}

export async function connectSoundCloud(
  oauthToken: string | null,
  clientId: string | null
): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('connect_soundcloud', { oauthToken, clientId });
}

export async function startSoundCloudOAuth(
  relayUrl?: string | null
): Promise<SoundCloudOAuthStatus> {
  return invoke<SoundCloudOAuthStatus>('start_soundcloud_oauth', {
    relayUrl: relayUrl ?? null,
  });
}

export async function pollSoundCloudOAuth(): Promise<SoundCloudPollResult> {
  return invoke<SoundCloudPollResult>('poll_soundcloud_oauth');
}

export async function cancelSoundCloudOAuth(): Promise<SoundCloudOAuthStatus> {
  return invoke<SoundCloudOAuthStatus>('cancel_soundcloud_oauth');
}

export async function setSoundCloudProfile(profile: string): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('set_soundcloud_profile', { profile });
}


export async function disconnectSource(source: SourceKind): Promise<SourceStatus[]> {
  return invoke<SourceStatus[]>('disconnect_source', { source });
}

export interface PlaylistCollectionStatus {
  playlists: Playlist[];
  isPartial: boolean;
  loadedCount: number;
  expectedTotal: number | null;
  failedBatches: number;
}

export async function getAllPlaylistsStatus(): Promise<PlaylistCollectionStatus> {
  return invoke<PlaylistCollectionStatus>('get_all_playlists_status');
}

export async function getAllPlaylists(): Promise<Playlist[]> {
  const status = await getAllPlaylistsStatus();
  return status.playlists;
}

export async function createLocalPlaylist(
  title: string,
  description: string | null
): Promise<Playlist[]> {
  return invoke<Playlist[]>('create_local_playlist', { title, description });
}

export async function addTrackToPlaylist(
  playlistId: string,
  track: Track
): Promise<Playlist[]> {
  return invoke<Playlist[]>('add_track_to_playlist', { playlistId, track });
}

export async function removeTrackFromPlaylist(
  playlistId: string,
  trackId: string
): Promise<Playlist[]> {
  return invoke<Playlist[]>('remove_track_from_playlist', { playlistId, trackId });
}

export async function getAudioEffects(): Promise<AudioEffectsConfig> {
  return invoke<AudioEffectsConfig>('get_audio_effects');
}

export async function updateAudioEffects(
  config: AudioEffectsConfig
): Promise<AudioEffectsConfig> {
  return invoke<AudioEffectsConfig>('update_audio_effects', { config });
}

export async function getLoudnessCacheMap(): Promise<Record<string, number>> {
  return invoke<Record<string, number>>('get_loudness_cache_map');
}

export async function getCachedTrackLoudness(
  track: Track,
  targetLufs?: number
): Promise<LoudnessResult | null> {
  return invoke<LoudnessResult | null>('get_cached_track_loudness', {
    track,
    targetLufs: targetLufs ?? null,
  });
}

export async function analyzeTrackLoudness(
  track: Track,
  targetLufs?: number
): Promise<LoudnessResult> {
  return invoke<LoudnessResult>('analyze_track_loudness', {
    track,
    targetLufs: targetLufs ?? null,
  });
}

export async function getDiscordRpcStatus(): Promise<'idle' | 'connected' | 'unavailable'> {
  if (!isTauri()) return 'idle';
  return invoke<'idle' | 'connected' | 'unavailable'>('get_discord_rpc_status');
}

export interface OtaUpdateInfo {
  version: string;
  body: string | null;
  date: string | null;
}

const BETA_UPDATES_KEY = 'flowly_beta_updates';

export function isBetaUpdatesEnabled(isBetaProfile?: boolean): boolean {
  try {
    const raw = localStorage.getItem(BETA_UPDATES_KEY);
    if (raw === '1') return true;
    if (raw === '0') return false;
  } catch {
    // ignore
  }
  return Boolean(isBetaProfile);
}

export function setBetaUpdatesEnabled(enabled: boolean): void {
  try {
    localStorage.setItem(BETA_UPDATES_KEY, enabled ? '1' : '0');
  } catch {
    // ignore
  }
}

export async function checkOtaUpdate(beta: boolean): Promise<OtaUpdateInfo | null> {
  if (!isTauri()) return null;
  return invoke<OtaUpdateInfo | null>('check_ota_update', { beta });
}

export async function installOtaUpdate(beta: boolean): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('install_ota_update', { beta });
}

export async function cacheLikedTracks(): Promise<[number, number]> {
  return invoke<[number, number]>('cache_liked_tracks');
}

export interface WebRemoteStatus {
  enabled: boolean;
  url: string;
  pin: string;
}

export async function getWebRemoteStatus(): Promise<WebRemoteStatus> {
  if (!isTauri()) return { enabled: false, url: '', pin: '' };
  return invoke<WebRemoteStatus>('get_web_remote_status');
}

export async function setWebRemoteEnabled(enabled: boolean): Promise<WebRemoteStatus> {
  return invoke<WebRemoteStatus>('set_web_remote_enabled', { enabled });
}

export async function getNetworkLyricsSettings(): Promise<NetworkLyricsSettings> {
  return invoke<NetworkLyricsSettings>('get_network_lyrics_settings');
}

export async function updateNetworkLyricsSettings(
  settings: NetworkLyricsSettings
): Promise<NetworkLyricsSettings> {
  return invoke<NetworkLyricsSettings>('update_network_lyrics_settings', { settings });
}

export async function testDohServer(provider: string): Promise<number> {
  return invoke<number>('test_doh_server', { provider });
}

export async function getTrackLyrics(
  track: Track,
  mode?: string,
  forceRefresh = false,
): Promise<LyricsResponse> {
  return invoke<LyricsResponse>('get_track_lyrics', {
    track,
    mode: mode ?? null,
    forceRefresh,
  });
}

export async function getLyricsOffset(track: Track): Promise<number> {
  if (!isTauri()) return 0;
  return invoke<number>('get_lyrics_offset', { track });
}

export async function setLyricsOffset(track: Track, offsetMs: number): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('set_lyrics_offset', { track, offsetMs });
}

export async function analyzeTrackV2(
  track: Track,
  priority: 'current' | 'next' | 'background' = 'current',
): Promise<LegacyAnalysisSnapshot | null> {
  if (!isTauri()) return null;
  return invoke<LegacyAnalysisSnapshot | null>('analyze_track_v2', { track, priority });
}

export async function getMusicIndexStats(): Promise<MusicIndexStats | null> {
  if (!isTauri()) return null;
  return invoke<MusicIndexStats>('get_music_index_stats');
}

export async function shadowCompareTransition(
  fromTrack: Track,
  toTrack: Track,
  preferredCrossfadeSec: number,
): Promise<ShadowComparisonReport | null> {
  if (!isTauri()) return null;
  return invoke<ShadowComparisonReport>('shadow_compare_transition', {
    fromTrack,
    toTrack,
    preferredCrossfadeSec,
  });
}

export async function planHybridTransition(
  fromTrack: Track,
  toTrack: Track,
  preferredCrossfadeSec: number,
  fromPositionSec?: number,
  timelineMode?: import('./types').AutoMixTimelineMode,
  audioBackend?: import('./types').AudioEngineBackend,
): Promise<HybridTransitionPlan | null> {
  if (!isTauri()) return null;
  return invoke<HybridTransitionPlan>('plan_hybrid_transition', {
    fromTrack,
    toTrack,
    preferredCrossfadeSec,
    fromPositionSec,
    timelineMode,
    audioBackend,
  });
}

export async function getAudioProxyPort(): Promise<number> {
  if (!isTauri()) return 0;
  return invoke<number>('get_audio_proxy_port');
}

export async function openExternalUrl(url: string): Promise<void> {
  return invoke<void>('open_external_url', { url });
}

export async function resetWaveToLibrary(sourceFilter: SourceKind | null): Promise<PlayerState> {
  return invoke<PlayerState>('reset_wave_to_library', { sourceFilter });
}

export async function getArtistYandexInfo(artistName: string): Promise<ArtistYandexInfo | null> {
  if (!isTauri()) return null;
  return invoke<ArtistYandexInfo | null>('get_artist_yandex_info', { artistName });
}

export async function getArtistPreviewTrack(artistId: string, artistName: string): Promise<Track | null> {
  if (!isTauri()) return null;
  return invoke<Track | null>('get_artist_preview_track', { artistId, artistName });
}

export async function getYandexAlbumTracks(albumId: string): Promise<Track[]> {
  if (!isTauri()) return [];
  return invoke<Track[]>('get_yandex_album_tracks', { albumId });
}

export async function recordListen(track: Track, listenedSec: number): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('record_listen', { track, listenedSec });
}

export async function getListeningRecap(period: RecapPeriod): Promise<ListeningRecap> {
  const tzOffsetMin = new Date().getTimezoneOffset();
  return invoke<ListeningRecap>('get_listening_recap', { period, tzOffsetMin });
}

export async function getTrackSamples(artist: string, title: string): Promise<TrackSamplesResponse> {
  if (!isTauri()) return { samples: [], whosampledUrl: '' };
  return invoke<TrackSamplesResponse>('get_track_samples', { artist, title });
}

export async function preloadNextTrack(): Promise<Track | null> {
  if (!isTauri()) return null;
  return invoke<Track | null>('preload_next_track');
}

export async function getActiveWindowInfo(customGames: string[]): Promise<ActivityInfo> {
  if (!isTauri()) return { category: 'other', appName: '', title: '' };
  return invoke<ActivityInfo>('get_active_window_info', { customGames });
}

export async function dislikeTrack(track: Track): Promise<PlayerState> {
  return invoke<PlayerState>('dislike_track', { track });
}

export async function getLocalFolders(): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('get_local_folders');
}

export async function pickAndAddLocalFolder(): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('pick_and_add_local_folder');
}

export async function removeLocalFolder(path: string): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('remove_local_folder', { path });
}

export async function scanLocalTracks(): Promise<Track[]> {
  if (!isTauri()) return [];
  return invoke<Track[]>('scan_local_tracks');
}

export async function updateSmtcState(params: {
  title: string;
  artist: string;
  album: string;
  coverUrl: string | null;
  durationSec: number;
  playing: boolean;
  positionSec: number;
}): Promise<void> {
  if (!isTauri()) return;
  await invoke('update_smtc_state', params).catch(() => {});
}

export async function setTrackCacheEnabled(enabled: boolean): Promise<void> {
  if (!isTauri()) return;
  await invoke('set_track_cache_enabled', { enabled }).catch(() => {});
}

export interface AiTrackResult {
  id: string;
  ai: boolean;
  score: number | null;
}

let aiCheckWarned = false;

export async function aiCheckTracks(ids: string[]): Promise<AiTrackResult[]> {
  if (!isTauri() || ids.length === 0) return [];
  return invoke<AiTrackResult[]>('ai_check_tracks', { ids }).catch((e) => {
    // Команда появилась в этом билде Rust: если её нет в бинаре — подсказка в консоль
    if (!aiCheckWarned) {
      aiCheckWarned = true;
      console.warn('[ai] проверка ИИ недоступна (нужен перезапуск tauri dev?):', e);
    }
    return [];
  });
}

// ── Вкладка «Тренды» ─────────────────────────────────────────

export async function trendsSkeleton(): Promise<LandingSkeleton | null> {
  if (!isTauri()) return null;
  return invoke<LandingSkeleton>('trends_skeleton').catch((e) => {
    console.warn('[trends] скелет не загрузился:', e);
    return null;
  });
}

export async function trendsBlock(kind: string, uri: string): Promise<LandingBlock | null> {
  if (!isTauri()) return null;
  return invoke<LandingBlock>('trends_block', { kind, uri }).catch((e) => {
    console.warn('[trends] блок не загрузился:', kind, e);
    return null;
  });
}

export async function trendsPlaylistTracks(uid: string, kind: string): Promise<Track[]> {
  if (!isTauri()) return [];
  return invoke<Track[]>('trends_playlist_tracks', { uid, kind }).catch(() => []);
}

export async function reportWaveFeedback(
  track: Track,
  positive: boolean,
  playedSec?: number,
  switchReason?: string,
): Promise<void> {
  if (!isTauri()) return;
  await invoke('report_wave_feedback', {
    track,
    positive,
    playedSec: playedSec ?? null,
    switchReason: switchReason ?? null,
  }).catch(() => {});
}

export async function getWaveState(): Promise<[boolean, SourceKind | null]> {
  if (!isTauri()) return [false, null];
  return invoke<[boolean, SourceKind | null]>('get_wave_state').catch(() => [false, null]);
}

export async function getSnippetFeed(
  sourceFilter: SourceKind | null,
  excludeIds: string[] = [],
): Promise<Track[]> {
  if (!isTauri()) return [];
  return invoke<Track[]>('get_snippet_feed', {
    sourceFilter,
    excludeIds,
  }).catch(() => []);
}

export async function getSnippetPeak(trackId: string, durationSec: number): Promise<number | null> {
  if (!isTauri()) return null;
  return invoke<number | null>('get_snippet_peak', { trackId, durationSec }).catch(() => null);
}

export interface FlowlyBackup {
  version: number;
  exported_at: number;
  local_playlists: Playlist[];
  listening_history: unknown[];
}

export interface ImportBackupResult {
  playlists_added: number;
  history_added: number;
}

export async function exportBackup(): Promise<FlowlyBackup | null> {
  if (!isTauri()) return null;
  return invoke<FlowlyBackup>('export_backup');
}

export async function updateQueue(queue: Track[]): Promise<PlayerState> {
  if (!isTauri()) {
    throw new Error('Not in Tauri');
  }
  return invoke<PlayerState>('update_queue', { queue });
}

export async function importBackup(backup: FlowlyBackup): Promise<ImportBackupResult> {
  if (!isTauri()) return { playlists_added: 0, history_added: 0 };
  return invoke<ImportBackupResult>('import_backup', { backup });
}

export async function getCustomBackground(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('get_custom_background').catch(() => null);
}

export async function pickCustomBackground(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('pick_custom_background');
}

export async function saveCustomBackgroundBytes(ext: string, bytes: number[]): Promise<string> {
  return invoke<string>('save_custom_background_bytes', { ext, bytes });
}

export async function clearCustomBackground(): Promise<void> {
  if (!isTauri()) return;
  await invoke('clear_custom_background');
}

export interface LocalRelayServerInfo {
  address: string;
  port: number;
  upnp_external_ip: string | null;
  upnp_mapped: boolean;
  tunnel_url: string | null;
}

export async function startLocalRelayServer(
  port = 8787,
  useTunnel = true,
): Promise<LocalRelayServerInfo> {
  return invoke<LocalRelayServerInfo>('relay_server_start', {
    port,
    useTunnel,
  });
}

export async function stopLocalRelayServer(): Promise<void> {
  if (!isTauri()) return;
  await invoke('relay_server_stop');
}

export async function getLocalRelayRunning(): Promise<number | null> {
  if (!isTauri()) return null;
  return invoke<number | null>('relay_server_running').catch(() => null);
}

export async function getLocalRelayIp(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('relay_server_local_ip').catch(() => null);
}

export interface YandexDeviceCodeInfo {
  deviceCode: string;
  userCode: string;
  interval: number;
  verificationUrl: string;
}

export interface YandexDevicePollResult {
  done: boolean;
  statuses: SourceStatus[] | null;
}

export async function startYandexDeviceAuth(): Promise<YandexDeviceCodeInfo> {
  return invoke<YandexDeviceCodeInfo>('start_yandex_device_auth');
}

export async function pollYandexDeviceAuth(deviceCode: string): Promise<YandexDevicePollResult> {
  return invoke<YandexDevicePollResult>('poll_yandex_device_auth', { deviceCode });
}

export async function getYandexQuality(): Promise<number> {
  if (!isTauri()) return 0;
  return invoke<number>('get_yandex_quality').catch(() => 0);
}

export async function setYandexQuality(quality: number): Promise<number> {
  return invoke<number>('set_yandex_quality', { quality });
}

export async function syncFromYnison(): Promise<PlayerState> {
  return invoke<PlayerState>('sync_from_ynison');
}

export interface CacheStats {
  audioBytes: number;
  audioFiles: number;
  loudnessBytes: number;
  limitMb: number;
  enabled: boolean;
}

export async function getCacheStats(): Promise<CacheStats> {
  if (!isTauri()) {
    return { audioBytes: 0, audioFiles: 0, loudnessBytes: 0, limitMb: 1024, enabled: true };
  }
  return invoke<CacheStats>('get_cache_stats');
}

export async function setAudioCacheLimit(limitMb: number): Promise<CacheStats> {
  return invoke<CacheStats>('set_audio_cache_limit', { limitMb });
}

export async function clearAudioCache(): Promise<CacheStats> {
  return invoke<CacheStats>('clear_audio_cache');
}

export async function getCacheDir(): Promise<string> {
  if (!isTauri()) return '';
  return invoke<string>('get_cache_dir').catch(() => '');
}

export async function pickCacheDir(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('pick_cache_dir');
}

export async function resetCacheDir(): Promise<string> {
  if (!isTauri()) return '';
  return invoke<string>('reset_cache_dir');
}

export async function getAutostartEnabled(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('get_autostart_enabled').catch(() => false);
}

export async function setAutostartEnabled(enabled: boolean): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('set_autostart_enabled', { enabled });
}

export interface NetCheckItem {
  name: string;
  host: string;
  ok: boolean;
  ms: number | null;
  detail: string;
}

export async function runNetworkDiagnostics(): Promise<NetCheckItem[]> {
  if (!isTauri()) return [];
  return invoke<NetCheckItem[]>('run_network_diagnostics');
}

export interface ClipInfo {
  videoId: string;
  title: string;
  channel: string;
  durationSec: number;
  streamUrl: string;
  youtubeUrl: string;
}

export async function findTrackClip(
  trackId: string,
  artist: string,
  title: string,
  durationSec: number,
  force = false,
): Promise<ClipInfo | null> {
  if (!isTauri()) return null;
  return invoke<ClipInfo | null>('find_track_clip', {
    trackId,
    artist,
    title,
    durationSec,
    force,
  });
}

export async function getRotorDiagnostics(): Promise<RotorDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<RotorDiagnostics>('get_rotor_diagnostics').catch(() => null);
}

export async function getWaveRecorderStatus(): Promise<WaveSessionSummary | null> {
  if (!isTauri()) return null;
  return invoke<WaveSessionSummary>('get_wave_recorder_status').catch(() => null);
}

export async function setWaveRecording(enabled: boolean): Promise<WaveSessionSummary | null> {
  if (!isTauri()) return null;
  return invoke<WaveSessionSummary>('set_wave_recording', { enabled }).catch(() => null);
}

export async function exportWaveReport(format: 'txt' | 'json'): Promise<string> {
  if (!isTauri()) return '';
  return invoke<string>('export_wave_report', { format });
}

export async function clearWaveRecorder(): Promise<WaveSessionSummary | null> {
  if (!isTauri()) return null;
  return invoke<WaveSessionSummary>('clear_wave_recorder').catch(() => null);
}

export async function getDiagnosticsOverview(): Promise<import('./types').DiagnosticsOverview | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').DiagnosticsOverview>('get_diagnostics_overview').catch(() => null);
}

export async function setDiagnosticsEnabled(
  automixEnabled?: boolean,
  queueEnabled?: boolean,
): Promise<import('./types').DiagnosticsOverview | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').DiagnosticsOverview>('set_diagnostics_enabled', {
    automixEnabled: automixEnabled ?? null,
    queueEnabled: queueEnabled ?? null,
  }).catch(() => null);
}

export async function recordAutomixDiagnosticEvent(
  event: Record<string, unknown>,
): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('record_automix_diagnostic_event', { event }).catch(() => {});
}

export async function clearDiagnosticsLogs(): Promise<import('./types').DiagnosticsOverview | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').DiagnosticsOverview>('clear_diagnostics_logs').catch(() => null);
}

export async function openDiagnosticsFolder(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string>('open_diagnostics_folder').catch(() => null);
}

export async function getAudioEngineBackend(): Promise<import('./types').AudioEngineBackend> {
  if (!isTauri()) return 'webaudio';
  const res = await invoke<string>('get_audio_engine_backend').catch(() => 'webaudio');
  return res === 'native' ? 'native' : 'webaudio';
}

export async function setAudioEngineBackend(
  backend: import('./types').AudioEngineBackend,
): Promise<import('./types').AudioEngineBackend> {
  if (!isTauri()) return 'webaudio';
  const res = await invoke<string>('set_audio_engine_backend', { backend }).catch(() => 'webaudio');
  return res === 'native' ? 'native' : 'webaudio';
}

export async function nativeAudioLoadAndPlay(
  url: string,
  volume: number,
  startPlaying: boolean,
  loadEpoch?: number,
  loadSeq?: number,
): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics>('native_audio_load_and_play', {
    url,
    volume,
    startPlaying,
    loadEpoch,
    loadSeq,
  });
}

export async function nativeAudioManualSkipLoad(
  url: string,
  volume: number,
  style: 'filter-cut' | 'vinyl-brake' | 'tape-whoosh' | 'clean-whip' | 'echo-tail' = 'filter-cut',
  loadEpoch?: number,
  loadSeq?: number,
): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics>('native_audio_manual_skip_load', {
    url,
    volume,
    style,
    loadEpoch,
    loadSeq,
  });
}

export async function nativeAudioSetPlaying(
  playing: boolean,
): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics>('native_audio_set_playing', { playing }).catch(() => null);
}

export async function nativeAudioSeek(
  positionSec: number,
): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics>('native_audio_seek', { positionSec }).catch(() => null);
}

export async function nativeAudioSetVolume(volume: number): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('native_audio_set_volume', { volume }).catch(() => {});
}

export async function nativeAudioCancelTransition(): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('native_audio_cancel_transition').catch(() => {});
}

export async function nativeAudioCompleteTransitionAndSeek(
  positionSec: number,
): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics | null>(
    'native_audio_complete_transition_and_seek',
    { positionSec },
  ).catch(() => null);
}

export async function nativeAudioPreload(
  url: string,
  cueSec?: number,
  loadEpoch?: number,
  loadSeq?: number,
): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<void>('native_audio_preload', { url, cueSec, loadEpoch, loadSeq })
    .then(() => true)
    .catch(() => false);
}

export async function nativeAudioScheduleTransition(
  preset: string,
  curve: string,
  delaySec: number,
  durationSec: number,
): Promise<number | null> {
  if (!isTauri()) return null;
  return invoke<number>('native_audio_schedule_transition', {
    preset,
    curve,
    delaySec,
    durationSec,
  }).catch(() => null);
}

export async function nativeAudioScheduleRecipeTransition(
  fromTrack: Track,
  toTrack: Track,
  preferredCrossfadeSec: number,
  fromPositionSec: number | undefined,
  timelineMode: import('./types').AutoMixTimelineMode | undefined,
  delaySec: number,
): Promise<number | null> {
  if (!isTauri()) return null;
  return invoke<number>('native_audio_schedule_recipe_transition', {
    fromTrack,
    toTrack,
    preferredCrossfadeSec,
    fromPositionSec,
    timelineMode,
    delaySec,
  }).catch(() => null);
}

export async function nativeAudioSetEq(
  enabled: boolean,
  preampDb: number,
  bandsDb: number[],
  bassBoostDb: number,
): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('native_audio_set_eq', {
    enabled,
    preampDb,
    bandsDb,
    bassBoostDb,
  }).catch(() => {});
}

export async function nativeAudioSetNormalization(
  deck: 'A' | 'B',
  gainLinear: number,
): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('native_audio_set_normalization', { deck, gainLinear }).catch(() => {});
}

export async function nativeAudioStop(): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('native_audio_stop').catch(() => {});
}

export async function getNativeAudioDiagnostics(): Promise<import('./types').NativeAudioDiagnostics | null> {
  if (!isTauri()) return null;
  return invoke<import('./types').NativeAudioDiagnostics>('get_native_audio_diagnostics').catch(() => null);
}

export interface HybridPrerenderResult {
  wavPath: string;
  cacheKey: string;
  outStartSec: number;
  inResumeSec: number;
  durationSec: number;
  renderTimeMs: number;
  rtf: number;
  cacheBytes: number;
  peakDbfs: number;
  maxStepDelta: number;
  beatLoopApplied: boolean;
  dropSwapApplied: boolean;
  vocalPocketApplied: boolean;
  echoTailApplied: boolean;
  reverbWashApplied: boolean;
  cacheHit: boolean;
}

export interface HybridPrerenderStats {
  entryCount: number;
  totalBytes: number;
  maxEntries: number;
  maxBytes: number;
  generation: number;
  hits: number;
  misses: number;
}

export async function prerenderHybridTransition(
  fromTrack: Track,
  toTrack: Track,
  preferredCrossfadeSec: number,
  fromPositionSec: number | undefined,
  timelineMode: import('./types').AutoMixTimelineMode | undefined,
): Promise<HybridPrerenderResult | null> {
  if (!isTauri()) return null;
  return invoke<HybridPrerenderResult | null>('prerender_hybrid_transition', {
    fromTrack,
    toTrack,
    preferredCrossfadeSec,
    fromPositionSec,
    timelineMode,
  }).catch(() => null);
}

export async function cancelHybridPrerender(): Promise<number> {
  if (!isTauri()) return 0;
  return invoke<number>('cancel_hybrid_prerender').catch(() => 0);
}

export async function getHybridPrerenderStats(): Promise<HybridPrerenderStats | null> {
  if (!isTauri()) return null;
  return invoke<HybridPrerenderStats>('get_hybrid_prerender_stats').catch(() => null);
}

export async function clearHybridPrerenderCache(): Promise<void> {
  if (!isTauri()) return;
  return invoke<void>('clear_hybrid_prerender_cache').catch(() => {});
}

export async function nativeAudioSchedulePrerenderTransition(
  wavPath: string,
  delaySec: number,
  recipeName: string,
): Promise<number | null> {
  if (!isTauri()) return null;
  return invoke<number>('native_audio_schedule_prerender_transition', {
    wavPath,
    delaySec,
    recipeName,
  }).catch(() => null);
}

export interface TransitionQualityLabResult {
  wavPath: string;
  exportedWavPath: string | null;
  recipeName: string;
  fxStyle: string;
  durationSec: number;
  loopStartSec: number;
  loopEndSec: number;
  loopBeats: number;
  repeatCount: number;
  beatgridConfidence: number;
  vocalActivityOut: number;
  vocalActivityIn: number;
  bpmRatio: number;
  confidence: number;
  selectionReason: string;
  peakDbfs: number;
  rmsDbfs: number;
  approxLufs: number;
  clippedSamples: number;
  maxStepDelta: number;
  waveformBins: number[];
  gainOutCurve: number[];
  gainInCurve: number[];
  beatPositionsNorm: number[];
}

export async function inspectTransitionQualityLab(
  fromTrack: Track,
  toTrack: Track,
  preferredCrossfadeSec: number,
  fromPositionSec?: number,
  timelineMode?: import('./types').AutoMixTimelineMode,
  forceRecipe?: string,
  exportWav?: boolean,
): Promise<TransitionQualityLabResult | null> {
  if (!isTauri()) return null;
  return invoke<TransitionQualityLabResult | null>('inspect_transition_quality_lab', {
    fromTrack,
    toTrack,
    preferredCrossfadeSec,
    fromPositionSec: fromPositionSec ?? null,
    timelineMode: timelineMode ?? null,
    forceRecipe: forceRecipe ?? null,
    exportWav: exportWav ?? false,
  }).catch(() => null);
}

