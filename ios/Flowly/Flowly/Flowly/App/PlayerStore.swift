import Foundation
import Observation
import OSLog
import SwiftUI
import UIKit
import AVFAudio
import Network

enum PlaybackOrderMode: String, CaseIterable, Codable, Identifiable {
    case original = "original"
    case shuffle = "shuffle"
    case smartMix = "smart_mix"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .original: return "По порядку"
        case .shuffle: return "Перемешать"
        case .smartMix: return "Smart Mix"
        }
    }

    var settingsTitle: String {
        switch self {
        case .original: return "Оригинальный порядок"
        case .shuffle: return "Перемешать (Shuffle)"
        case .smartMix: return "Smart Mix"
        }
    }
}

enum LoudnessNormalizationMode: String, CaseIterable, Codable, Identifiable {
    case quiet = "quiet"
    case normal = "normal"
    case loud = "loud"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .quiet: return "Тихий"
        case .normal: return "Обычный"
        case .loud: return "Громкий"
        }
    }

    var targetLufs: Double {
        switch self {
        case .quiet: return -19.0
        case .normal: return -14.0
        case .loud: return -11.0
        }
    }
}

@Observable
@MainActor
final class PlayerStore {
    private static let tokenKey = "yandex_oauth_token"

    let audioEngine: AudioEngineManager
    let nowPlaying: NowPlayingService

    private var core: FlowlyCore?
    private var authPollTask: Task<Void, Never>?
    private var preloadTask: Task<Void, Never>?
    private var searchTask: Task<[FfiTrack], Error>?

    private(set) var authState: AuthSessionState = .guest
    var isAuthorized: Bool { authState.isAuthorizedForUI }
    private(set) var isInitialRestoreReady = false
    private(set) var accountName: String?
    private var activeAccountHash: String?
    private var authGeneration: UInt64 = 0
    private var waveGeneration: UInt64 = 0
    private var rustWaveGeneration: UInt64?
    private var isPrefetchingWave = false
    private var wavePrefetchTask: Task<FfiWaveBatch?, Never>?
    private var recentWaveSkipTimestamps: [CFAbsoluteTime] = []
    private(set) var isProcessingDislike = false
    private(set) var totalListeningSeconds: Double = UserDefaults.standard.double(forKey: "flowly_listening_seconds")
    var localListeningMinutes: Int { Int(totalListeningSeconds / 60.0) }
    private var searchGeneration: UInt64 = 0
    private var librarySyncGeneration: UInt64 = 0
    private var launchSignpost: OSSignpostIntervalState?
    private let launchStartTime: CFAbsoluteTime = CFAbsoluteTimeGetCurrent()
    private var firstHomeRendered = false
    private(set) var queue: [FfiTrack] = []
    private(set) var history: [FfiTrack] = []
    private(set) var currentTrack: FfiTrack?
    private(set) var currentArtwork: UIImage?
    private(set) var previousArtwork: UIImage?
    private(set) var isCurrentLiked = false
    private(set) var isLoadingWave = false
    private(set) var isLoadingTrack = false
    private(set) var errorMessage: String?
    private(set) var waveErrorMessage: String?
    private(set) var isWaveConfirmedActive = false

    // Auth
    private(set) var deviceAuth: FfiDeviceAuth?
    private(set) var isPollingAuth = false

    // Lyrics V2
    private(set) var currentLyricsDocument: FfiLyricsDocument?
    private(set) var isLoadingLyrics = false
    private(set) var lyricsUserOffsetMs: Int32 = 0
    private var lyricsGeneration: UInt64 = 0
    private var lyricsTask: Task<Void, Never>?

    // Settings & Preferences (persisted)
    var videoshotsEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_videoshots") as? Bool ?? true {
        didSet { UserDefaults.standard.set(videoshotsEnabled, forKey: "flowly_videoshots") }
    }
    var followCoverAccentEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_follow_cover") as? Bool ?? true {
        didSet { UserDefaults.standard.set(followCoverAccentEnabled, forKey: "flowly_follow_cover") }
    }
    var aiTagsEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_ai_tags") as? Bool ?? true {
        didSet { UserDefaults.standard.set(aiTagsEnabled, forKey: "flowly_ai_tags") }
    }
    var audioQuality: UInt8 = UInt8(UserDefaults.standard.object(forKey: "flowly_quality") as? Int ?? 0) {
        didSet {
            UserDefaults.standard.set(Int(audioQuality), forKey: "flowly_quality")
            let q = audioQuality
            let c = core
            Task.detached(priority: .userInitiated) {
                c?.setAudioQuality(quality: q)
            }
        }
    }
    var preferredBackdropStyle: String = {
        let key = "flowly_backdrop"
        let stored = UserDefaults.standard.string(forKey: key)
        if stored == "black" {
            UserDefaults.standard.set(true, forKey: "flowly_oled_mode")
            UserDefaults.standard.set("atmosphere", forKey: key)
        } else if let stored, stored != "atmosphere" {
            UserDefaults.standard.set("atmosphere", forKey: key)
        }
        return "atmosphere"
    }() {
        didSet { UserDefaults.standard.set(preferredBackdropStyle, forKey: "flowly_backdrop") }
    }
    #if DEBUG
    @ObservationIgnored var isQASessionActive: Bool = false
    #endif
    var crossfadeSec: Double = UserDefaults.standard.object(forKey: "flowly_crossfade") as? Double ?? 4.0 {
        didSet {
            #if DEBUG
            if !isQASessionActive {
                UserDefaults.standard.set(crossfadeSec, forKey: "flowly_crossfade")
            }
            #else
            UserDefaults.standard.set(crossfadeSec, forKey: "flowly_crossfade")
            #endif
            audioEngine.crossfadeLeadSec = crossfadeSec
        }
    }
    var smartAutoMixEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_smart_automix") as? Bool ?? true {
        didSet { UserDefaults.standard.set(smartAutoMixEnabled, forKey: "flowly_smart_automix") }
    }
    enum FlowlyAutoMixTimelineMode: String, CaseIterable, Identifiable {
        case classic
        case intelligent
        case djMix
        var id: String { rawValue }
        var title: String {
            switch self {
            case .classic: return "Classic"
            case .intelligent: return "Intelligent"
            case .djMix: return "DJ Mix"
            }
        }
        var subtitle: String {
            switch self {
            case .classic: return "Практически полное воспроизведение треков без середины."
            case .intelligent: return "Умеренное сокращение вступлений, аутро и повторов."
            case .djMix: return "Свободное DJ-сведение, включая середину композиций."
            }
        }
        var ffiMode: AutoMixTimelineMode {
            switch self {
            case .classic: return .classic
            case .intelligent: return .intelligent
            case .djMix: return .djMix
            }
        }
    }
    var autoMixTimelineMode: FlowlyAutoMixTimelineMode = {
        let raw = UserDefaults.standard.string(forKey: "flowly_automix_timeline_mode") ?? "intelligent"
        return FlowlyAutoMixTimelineMode(rawValue: raw) ?? .intelligent
    }() {
        didSet {
            #if DEBUG
            if !isQASessionActive {
                UserDefaults.standard.set(autoMixTimelineMode.rawValue, forKey: "flowly_automix_timeline_mode")
            }
            #else
            UserDefaults.standard.set(autoMixTimelineMode.rawValue, forKey: "flowly_automix_timeline_mode")
            #endif
            shadowPlanUpgradedKey = nil
            scheduleShadowTransitionPlanIfPossible()
        }
    }
    var progressiveStreamingEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_progressive_streaming") as? Bool ?? true {
        didSet { UserDefaults.standard.set(progressiveStreamingEnabled, forKey: "flowly_progressive_streaming") }
    }
    var loudnessNormalizationEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_loudness_norm_enabled") as? Bool ?? true {
        didSet { UserDefaults.standard.set(loudnessNormalizationEnabled, forKey: "flowly_loudness_norm_enabled") }
    }
    var loudnessNormalizationMode: LoudnessNormalizationMode = LoudnessNormalizationMode(rawValue: UserDefaults.standard.string(forKey: "flowly_loudness_norm_mode") ?? "") ?? .normal {
        didSet { UserDefaults.standard.set(loudnessNormalizationMode.rawValue, forKey: "flowly_loudness_norm_mode") }
    }
    var lyricsFontSize: Double = UserDefaults.standard.object(forKey: "flowly_lyrics_font_size") as? Double ?? 24.0 {
        didSet { UserDefaults.standard.set(lyricsFontSize, forKey: "flowly_lyrics_font_size") }
    }
    var lyricsDimOpacity: Double = UserDefaults.standard.object(forKey: "flowly_lyrics_dim_opacity") as? Double ?? 0.30 {
        didSet { UserDefaults.standard.set(lyricsDimOpacity, forKey: "flowly_lyrics_dim_opacity") }
    }
    var lyricsGlowEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_lyrics_glow") as? Bool ?? true {
        didSet { UserDefaults.standard.set(lyricsGlowEnabled, forKey: "flowly_lyrics_glow") }
    }
    var lyricsWaveLift: Double = UserDefaults.standard.object(forKey: "flowly_lyrics_wave_lift") as? Double ?? 2.5 {
        didSet { UserDefaults.standard.set(lyricsWaveLift, forKey: "flowly_lyrics_wave_lift") }
    }
    var hapticsEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_haptics_enabled") as? Bool ?? true {
        didSet { UserDefaults.standard.set(hapticsEnabled, forKey: "flowly_haptics_enabled") }
    }
    var showTabLabels: Bool = UserDefaults.standard.object(forKey: "flowly_tab_labels") as? Bool ?? false {
        didSet { UserDefaults.standard.set(showTabLabels, forKey: "flowly_tab_labels") }
    }
    var miniPlayerProgressBar: Bool = UserDefaults.standard.object(forKey: "flowly_miniplayer_progress") as? Bool ?? true {
        didSet { UserDefaults.standard.set(miniPlayerProgressBar, forKey: "flowly_miniplayer_progress") }
    }
    var videoshotSourceOrder: String = UserDefaults.standard.string(forKey: "flowly_videoshot_source") ?? "ym_apple" {
        didSet { UserDefaults.standard.set(videoshotSourceOrder, forKey: "flowly_videoshot_source") }
    }
    var oledModeEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_oled_mode") as? Bool ?? false {
        didSet { UserDefaults.standard.set(oledModeEnabled, forKey: "flowly_oled_mode") }
    }
    var atmosphereModeRaw: String = UserDefaults.standard.string(forKey: "flowly_atmosphere_mode") ?? AtmosphereMode.auto.rawValue {
        didSet { UserDefaults.standard.set(atmosphereModeRaw, forKey: "flowly_atmosphere_mode") }
    }
    var atmosphereIntensityRaw: String = UserDefaults.standard.string(forKey: "flowly_atmosphere_intensity") ?? AtmosphereIntensity.high.rawValue {
        didSet { UserDefaults.standard.set(atmosphereIntensityRaw, forKey: "flowly_atmosphere_intensity") }
    }
    var atmosphereGrainEnabled: Bool = UserDefaults.standard.object(forKey: "flowly_atmosphere_grain") as? Bool ?? true {
        didSet { UserDefaults.standard.set(atmosphereGrainEnabled, forKey: "flowly_atmosphere_grain") }
    }
    var atmosphereManualTimeRaw: String = UserDefaults.standard.string(forKey: "flowly_atmosphere_manual_time") ?? AtmosphereTimeOfDay.night.rawValue {
        didSet { UserDefaults.standard.set(atmosphereManualTimeRaw, forKey: "flowly_atmosphere_manual_time") }
    }

    var atmosphereMode: AtmosphereMode {
        get { AtmosphereMode(rawValue: atmosphereModeRaw) ?? .auto }
        set { atmosphereModeRaw = newValue.rawValue }
    }
    var atmosphereIntensity: AtmosphereIntensity {
        get { AtmosphereIntensity(rawValue: atmosphereIntensityRaw) ?? .high }
        set { atmosphereIntensityRaw = newValue.rawValue }
    }
    var atmosphereManualTime: AtmosphereTimeOfDay {
        get { AtmosphereTimeOfDay(rawValue: atmosphereManualTimeRaw) ?? .night }
        set { atmosphereManualTimeRaw = newValue.rawValue }
    }
    var atmosphereTheme: AtmosphereTheme {
        AtmosphereTheme(oledEnabled: oledModeEnabled, accent: effectiveAccentColor)
    }
    // Offline Downloads (persistent in Documents/flowly_offline)
    private(set) var offlineTrackPaths: [String: String] = UserDefaults.standard.dictionary(forKey: "flowly_offline_tracks") as? [String: String] ?? [:] {
        didSet { UserDefaults.standard.set(offlineTrackPaths, forKey: "flowly_offline_tracks") }
    }
    private(set) var isDownloadingOffline = false
    private(set) var offlineDownloadProgress: String?
    private(set) var isAppendingSimilar = false
    private(set) var isGeneratingSmartQueue = false

    struct AutoMixCueInfo: Equatable {
        let outStartSourceSec: Double
        let durationSec: Double
        let strategy: String
        let isScheduled: Bool
        let fromBpm: Double?
        let toBpm: Double?
        let fromCamelot: String?
        let toCamelot: String?
        let fallbackReason: String?
        let incomingTrackId: String
    }
    private(set) var activeTransitionCue: AutoMixCueInfo?
    private var shadowPlanUpgradedKey: String?
    private var trackStartedAtMonotonic: CFTimeInterval = 0
    private var prerenderTask: Task<Void, Never>?
    private var cachedPreRenderedTransition: (key: String, rendered: FfiPreRenderedTransition)?

    func cancelTransitionPreRender() {
        prerenderTask?.cancel()
        prerenderTask = nil
        cachedPreRenderedTransition = nil
        _ = core?.cancelTransitionPrerender()
    }

    var nextUpcomingTrack: FfiTrack? {
        if let cue = activeTransitionCue,
           let match = queue.first(where: { $0.id == cue.incomingTrackId }) {
            return match
        }
        guard let idx = resolvedCurrentQueueIndex, idx + 1 < queue.count else { return nil }
        return queue[idx + 1]
    }
    private var networkMonitor: NWPathMonitor?
    @ObservationIgnored private var networkRouteTracker = NetworkRouteTracker()
    @ObservationIgnored private var networkRouteDebounceTask: Task<Void, Never>?
    @ObservationIgnored private var networkRecoveryGeneration: UInt64 = 0
    @ObservationIgnored private var saveStateTask: Task<Void, Never>?
    @ObservationIgnored private var saveStateGeneration: UInt64 = 0

    func runDnsAbBenchmark() async -> String {
        guard let core else { return "Core not ready" }
        let report = await Task.detached(priority: .userInitiated) {
            core.benchmarkDnsAb()
        }.value
        PerformanceCoordinator.shared.recordEvent(category: "DNS_AB", message: report)
        return report
    }
    private var wasNetworkSatisfied = true
    @ObservationIgnored private var lastNetworkInterfaceKind: String?
    @ObservationIgnored private let autoMixCoordinator = AutoMixTransitionCoordinator()
    @ObservationIgnored private var prewarmedStreams: [String: FfiProgressiveStreamInfo] = [:]
    private var pendingWavePlayIntent = false
    private var userManuallyPausedWave = false

    private(set) var currentBpm: Double?

    // Lyrics Translation
    private(set) var translatedLines: [String] = []
    var showLyricsTranslation = false
    private(set) var isTranslatingLyrics = false

    // Videoshot & Follow the Cover
    private(set) var currentVideoshotURL: URL?
    private(set) var coverAccentColor: Color = Color(red: 0.98, green: 0.176, blue: 0.282)
    private(set) var coverPalette: [Color] = ArtworkColorExtractor.defaultPalette
    var brandAccentColor: Color {
        AtmospherePalette.primaryAccent
    }
    var effectiveAccentColor: Color {
        followCoverAccentEnabled ? coverAccentColor : Color.flowlySpotifyGreen
    }

    enum UncutPlaybackStatus: Equatable {
        case unknownOriginal
        case confirmedUncut
        case censoredBySetting
        case uncutUnavailable

        var titleRu: String {
            switch self {
            case .confirmedUncut: return "Flowly Uncut"
            case .censoredBySetting: return "Версия с цензурой"
            case .uncutUnavailable: return "Uncut недоступен"
            case .unknownOriginal: return "Оригинал"
            }
        }

        var explanationRu: String {
            switch self {
            case .confirmedUncut:
                return "Воспроизводится подтверждённая версия без цензуры вместо изменённой версии в каталоге."
            case .censoredBySetting:
                return "Для трека найдена версия без цензуры, но обход цензуры отключён в настройках."
            case .uncutUnavailable:
                return "Для трека найдена запись обхода цензуры, но источник без цензуры сейчас недоступен — играет оригинал."
            case .unknownOriginal:
                return "Воспроизводится оригинальная версия каталога (статус цензуры неизвестен)."
            }
        }
    }

    // Censor & AI
    var censorBypassEnabled = true {
        didSet {
            if oldValue != censorBypassEnabled {
                resolvedPathCache.removeAll()
                saveState()
            }
        }
    }

    func effectiveAnalysisKey(for trackId: String, isClean: Bool? = nil) -> String {
        let clean = isClean ?? (resolvedPathCache[trackId]?.isClean ?? (currentTrack?.id == trackId && uncutStatus == .confirmedUncut))
        if clean {
            return "\(trackId)#uncut_q\(audioQuality)"
        }
        return audioQuality == 0 ? trackId : "\(trackId)#q\(audioQuality)"
    }
    private(set) var uncutStatus: UncutPlaybackStatus = .unknownOriginal
    var isCurrentCleanReplaced: Bool { uncutStatus == .confirmedUncut }
    private(set) var aiTrackIds: Set<String> = []
    var isCurrentAiTrack: Bool {
        guard aiTagsEnabled, let id = currentTrack?.id else { return false }
        return aiTrackIds.contains(id)
    }

    // Audio / EQ (Pro status)
    var eqEnabled = false {
        didSet {
            syncEQToEngine()
        updateShuffleDiagnostics()
            saveState()
        }
    }
    private(set) var activeEqPresetName = "Flat"
    private(set) var eqBands: [Float] = Array(repeating: 0, count: 10)
    private(set) var activeAudioBadge = "Standard"
    var audioIdentityCategory: String {
        audioEngine.activeAudioDetails?.categoryLabel ?? activeAudioBadge
    }
    private(set) var selectedWaveSeed: String? = nil

    // Vitrine AudioEffects DSP
    var dspMasterEnabled = false {
        didSet { syncEQToEngine() }
    }
    var bassBoostEnabled = false {
        didSet { syncEQToEngine() }
    }
    var bassBoostDb: Float = 8.0 {
        didSet { syncEQToEngine() }
    }
    var reverbEnabled = false {
        didSet { syncEQToEngine() }
    }
    var reverbMix: Float = 35.0 {
        didSet { syncEQToEngine() }
    }
    var reverbPresetIndex: Int = 2 { // 0: Small Room, 1: Medium Hall, 2: Large Hall, 3: Cathedral
        didSet { syncEQToEngine() }
    }
    var speedEnabled = false {
        didSet { syncEQToEngine() }
    }
    var speedRate: Float = 1.0 {
        didSet { syncEQToEngine() }
    }
    var pitchCents: Float = 0.0 {
        didSet { syncEQToEngine() }
    }
    var preampDb: Float = 0.0 {
        didSet { syncEQToEngine() }
    }
    var stereoPan: Float = 0.0 {
        didSet { syncEQToEngine() }
    }
    private(set) var activeDspPresetName: String? = nil

    // Trends, Search, Library
    private(set) var chartTracks: [FfiTrack] = []
    private(set) var isLoadingTrends = false
    private(set) var searchResults: [FfiTrack] = []
    private(set) var isSearching = false
    private(set) var likedTracks: [FfiTrack] = []
    private(set) var orderedLikedTrackIds: [String] = []
    private var likedTracksById: [String: FfiTrack] = [:]
    private(set) var likedTrackIds: Set<String> = []
    private(set) var dislikedTrackIds: Set<String> = []
    private(set) var likedArtistIds: Set<String> = []
    private(set) var likedArtistsSyncError: String? = nil
    private var hasSyncedLikedArtists = false
    private(set) var likedAlbumIds: Set<String> = []
    private(set) var likedPlaylistIds: Set<String> = []
    private(set) var collectionSyncError: String? = nil
    private var hasSyncedLikedAlbums = false
    private var hasSyncedLikedPlaylists = false
    private var offlineDownloadTask: Task<Void, Never>?
    private(set) var offlineDownloadCompletedCount: Int = 0
    private(set) var offlineDownloadTotalCount: Int = 0
    let artistProfileCache = ArtistProfileCache<FfiArtistInfo>(maxEntries: 36, ttlSeconds: 1800)
    private(set) var totalLikedCount: Int = 0
    private(set) var isLibraryPartialFromCache: Bool = false
    var displayedLikedCount: Int {
        let unavailableInLoaded = likedTracks.reduce(0) { $0 + (isTrackAvailable($1) ? 0 : 1) }
        let loadedAvail = max(0, likedTracks.count - unavailableInLoaded)
        let orderedAvail = max(0, orderedLikedTrackIds.count - unavailableInLoaded)
        let totalAvail = max(0, totalLikedCount - unavailableInLoaded)
        return max(loadedAvail, orderedAvail, totalAvail)
    }
    private(set) var sessionUnavailableTrackIds: Set<String> = []

    func isTrackAvailable(_ track: FfiTrack) -> Bool {
        if offlineFilePath(for: track.id) != nil { return true }
        if sessionUnavailableTrackIds.contains(track.id) { return false }
        if track.isAvailable { return true }
        if let core {
            return core.isTrackPlayable(
                track: track,
                censorBypassEnabled: censorBypassEnabled,
                isOffline: false
            )
        }
        return false
    }

    func filterAvailableTracks(_ tracks: [FfiTrack]) -> [FfiTrack] {
        let filtered: [FfiTrack]
        if let core {
            filtered = core.filterAvailableTracks(
                tracks: tracks,
                censorBypassEnabled: censorBypassEnabled,
                offlineIds: Array(offlineTrackPaths.keys)
            )
        } else {
            filtered = tracks.filter { $0.isAvailable || offlineFilePath(for: $0.id) != nil }
        }
        if sessionUnavailableTrackIds.isEmpty {
            return filtered
        }
        return filtered.filter { !sessionUnavailableTrackIds.contains($0.id) || offlineFilePath(for: $0.id) != nil }
    }

    private static func isPermanentTrackUnavailabilityError(_ error: Error) -> Bool {
        let msg = error.localizedDescription.lowercased()
        let transientMarkers = ["timed out", "timeout", "network", "connection", "offline", "dns", "tls", "502", "503", "504", "cancelled", "canceled"]
        if transientMarkers.contains(where: { msg.contains($0) }) {
            return false
        }
        return msg.contains("not-found")
            || msg.contains("no-rights")
            || msg.contains("track_unavailable")
            || msg.contains("unavailable")
            || msg.contains("http 404")
            || msg.contains("http 410")
            || msg.contains("http 451")
    }

    private func pruneUnavailableFromQueue(markTrackId: String? = nil) {
        if let markTrackId {
            sessionUnavailableTrackIds.insert(markTrackId)
        }
        let curId = currentTrack?.id
        if !queue.isEmpty {
            var newQueue: [FfiTrack] = []
            var newEntryIds: [String] = []
            syncQueueEntryIdsIfNeeded()
            for (idx, t) in queue.enumerated() {
                if isTrackAvailable(t) || t.id == curId {
                    newQueue.append(t)
                    if idx < queueEntryIds.count {
                        newEntryIds.append(queueEntryIds[idx])
                    }
                }
            }
            if newQueue.count != queue.count {
                queue = newQueue
                queueEntryIds = newEntryIds
                if let curId, let newIdx = queue.firstIndex(where: { $0.id == curId }) {
                    currentQueueIndex = newIdx
                } else {
                    currentQueueIndex = nil
                }
                shadowQueueGeneration &+= 1
                activeTransitionCue = nil
                shadowPlanUpgradedKey = nil
            }
        }
        if !unshuffledQueue.isEmpty {
            unshuffledQueue = filterAvailableTracks(unshuffledQueue)
        }
    }
    private var metadataHydrationTask: Task<Void, Never>?
    private var lastQueueSource: String = "—"
    private var lastInitialQueueCount: Int = 0
    private var lastPartialSnapshotUsed: Bool = false
    private(set) var queueEntryIds: [String] = []
    private(set) var currentQueueIndex: Int? = nil
    private(set) var committedFrontierIndex: Int = 0

    private var resolvedCurrentQueueIndex: Int? {
        if let idx = currentQueueIndex,
           queue.indices.contains(idx),
           queue[idx].id == currentTrack?.id {
            return idx
        }
        return currentTrack.flatMap { cur in queue.firstIndex(where: { $0.id == cur.id }) }
    }

    private func rebuildQueueEntryIds(matching tracks: [FfiTrack]) {
        queueEntryIds = tracks.map { _ in UUID().uuidString }
    }

    private func syncQueueEntryIdsIfNeeded() {
        if queueEntryIds.count != queue.count {
            rebuildQueueEntryIds(matching: queue)
        }
    }
    private(set) var playlists: [FfiPlaylist] = []
    private(set) var isLoadingLibrary = false

    // Queue & Sleep Timer
    enum RepeatMode: String { case off, all, one }
    var playbackOrderMode: PlaybackOrderMode = {
        if let raw = UserDefaults.standard.string(forKey: "flowly_playback_order_mode"),
           let mode = PlaybackOrderMode(rawValue: raw) {
            return mode
        }
        if UserDefaults.standard.bool(forKey: "flowly_smart_mix_queue") {
            return .smartMix
        }
        return .original
    }() {
        didSet {
            UserDefaults.standard.set(playbackOrderMode.rawValue, forKey: "flowly_playback_order_mode")
            UserDefaults.standard.set(playbackOrderMode == .smartMix, forKey: "flowly_smart_mix_queue")
        }
    }
    var shuffleEnabled: Bool {
        get { playbackOrderMode == .shuffle }
        set { setPlaybackOrderMode(newValue ? .shuffle : (playbackOrderMode == .shuffle ? .original : playbackOrderMode)) }
    }
    var smartMixQueueEnabled: Bool {
        get { playbackOrderMode == .smartMix }
        set { setPlaybackOrderMode(newValue ? .smartMix : (playbackOrderMode == .smartMix ? .original : playbackOrderMode)) }
    }
    var effectivePlaybackOrderMode: PlaybackOrderMode {
        playbackContext.isWave ? .original : playbackOrderMode
    }
    private(set) var repeatMode: RepeatMode = .all
    private(set) var sleepTimerEndDate: Date?
    private var sleepTimerTask: Task<Void, Never>?
    enum PlaybackContext: Equatable {
        case wave(seed: String?)
        case likedTracks
        case playlist(title: String)
        case album(title: String)
        case artist(name: String)
        case search
        case chart
        case custom(String)

        var displayTitle: String {
            switch self {
            case .wave(let seed):
                if let seed, seed.hasPrefix("artist:") { return "Волна по артисту" }
                if let seed, seed.hasPrefix("track:") { return "Волна по треку" }
                return "Моя волна"
            case .likedTracks: return "Любимые треки"
            case .playlist(let title): return title
            case .album(let title): return title
            case .artist(let name): return name
            case .search: return "Поиск"
            case .chart: return "Чарт"
            case .custom(let title): return title.isEmpty ? "Очередь" : title
            }
        }

        var redactedType: String {
            switch self {
            case .wave(let seed):
                if let seed, seed.hasPrefix("artist:") { return "artistWave" }
                if let seed, seed.hasPrefix("track:") { return "trackWave" }
                return "personalWave"
            case .likedTracks: return "likedTracks"
            case .playlist: return "playlist"
            case .album: return "album"
            case .artist: return "artist"
            case .search: return "search"
            case .chart: return "chart"
            case .custom: return "customQueue"
            }
        }

        var isWave: Bool {
            if case .wave = self { return true }
            return false
        }

        var apiContext: (context: String, item: String, isWave: Bool) {
            switch self {
            case .wave(let seed):
                return ("radio", seed ?? "user:onyourwave", true)
            case .likedTracks:
                return ("playlist", "liked", false)
            case .playlist(let title):
                return ("playlist", title, false)
            case .album(let title):
                return ("album", title, false)
            case .artist(let name):
                return ("artist", name, false)
            case .search:
                return ("search", "search", false)
            case .chart:
                return ("chart", "chart", false)
            case .custom(let title):
                return ("various", title.isEmpty ? "queue" : title, false)
            }
        }

        static func from(title: String, seed: String? = nil) -> PlaybackContext {
            let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
            switch trimmed {
            case "Моя волна": return .wave(seed: seed)
            case "Волна по артисту": return .wave(seed: seed ?? "artist:")
            case "Волна по треку": return .wave(seed: seed ?? "track:")
            case "Любимые треки": return .likedTracks
            case "Поиск": return .search
            case "Чарт", "Чарт ЯМ", "Тренды ЯМ", "Тренды": return .chart
            case "": return .custom("Очередь")
            default: return .custom(trimmed)
            }
        }
    }

    private(set) var playbackContext: PlaybackContext = .custom("Очередь")
    var currentContextName: String { playbackContext.displayTitle }
    private var unshuffledQueue: [FfiTrack] = []
    private var trackLoadGeneration = 0
    private var queueGeneration: UInt64 = 0
    private var artworkGeneration: UInt64 = 0
    private var artworkTask: Task<Void, Never>?
    private var videoshotTask: Task<Void, Never>?
    private var analysisTask: Task<Void, Never>?
    private var progressiveObserverTask: Task<Void, Never>?
    struct HomeArtistReleaseItem: Identifiable, Hashable, Codable {
        let id: String
        let title: String
        let artistName: String
        let artworkUrl: String
        let year: UInt16
        let releaseType: String
    }
    private(set) var trackPlayCounts: [String: Int] = [:]
    private(set) var trackLastPlayedAt: [String: TimeInterval] = [:]
    private(set) var artistPlayCounts: [String: Int] = [:]
    private(set) var recentArtistReleases: [HomeArtistReleaseItem] = []
    private(set) var cachedOnRepeatTracks: [(track: FfiTrack, count: Int)] = []
    private(set) var cachedHistoryArtists: [(name: String, artworkUrl: String)] = []
    private(set) var cachedForgottenLikedTracks: [FfiTrack] = []
    private(set) var cachedOfflineTracks: [FfiTrack] = []
    @ObservationIgnored private var derivedStatsGeneration: UInt64 = 0
    @ObservationIgnored private var derivedStatsTask: Task<Void, Never>?
    @ObservationIgnored private var derivedStatsReady = false
    @ObservationIgnored private var loadedStatsAccountKey: String?
    private var releasesFetchTask: Task<Void, Never>?
    var useAutoMixV2Execution: Bool = true
    private var autoMixPrepTask: Task<Void, Never>?
    private var activePreloadTasks: [String: Task<String?, Never>] = [:]
    private var lastBackgroundAt: Date?
    private var recentSkipTimestamps: [CFTimeInterval] = []
    private var shadowPlanTask: Task<Void, Never>?
    private var smartQueueTask: Task<Void, Never>?
    private var shadowQueueGeneration: UInt64 = 0
    private var manualPinnedTrackIds: Set<String> = []
    private var deferredTrackCounts: [String: UInt32] = [:]
    private var resolvedPathCache: [String: (path: String, isClean: Bool)] = [:]

    init(
        audioEngine: AudioEngineManager,
        nowPlaying: NowPlayingService? = nil,
        launchSignpost: OSSignpostIntervalState? = nil
    ) {
        self.audioEngine = audioEngine
        self.nowPlaying = nowPlaying ?? NowPlayingService()
        self.launchSignpost = launchSignpost
        configureRemoteCommands()
        startNetworkMonitor()
        NotificationCenter.default.addObserver(
            forName: Notification.Name("flowlyPerfProfileRecoveredToNormal"),
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let cur = self.currentTrack,
                   let path = self.offlineFilePath(for: cur.id) ?? self.resolvedPathCache[cur.id]?.path {
                    _ = await TrackAnalyzer.shared.analyze(trackId: cur.id, fileURL: URL(fileURLWithPath: path), priorityTrack: true)
                }
                self.preloadNextTrack()
                self.scheduleShadowTransitionPlanIfPossible()
            }
        }
        audioEngine.crossfadeLeadSec = crossfadeSec
        audioEngine.onTrackFinished = { [weak self] in
            Task { @MainActor [weak self] in
                await self?.playNext(finished: true, useCrossfade: false)
            }
        }
        audioEngine.onPlaybackStateChanged = { [weak self] playing in
            self?.syncNowPlayingPlaybackState(isPlaying: playing)
        }
        audioEngine.onReleaseProgressiveStream = { [weak self] streamId in
            let coreRef = self?.core
            Task.detached(priority: .utility) {
                coreRef?.releaseProgressiveStream(streamId: streamId)
            }
        }
        audioEngine.onProgressiveStreamEnded = { [weak self] in
            Task { @MainActor [weak self] in
                await self?.playNext(finished: true, useCrossfade: false)
            }
        }
        audioEngine.onSeekProgressiveStream = { [weak self] streamId, targetSec in
            guard let coreRef = self?.core else {
                return FfiProgressiveSeekResult(accepted: false, actualSec: 0)
            }
            return await Task.detached(priority: .userInitiated) {
                coreRef.seekProgressiveStream(streamId: streamId, targetSec: targetSec)
            }.value
        }
        audioEngine.onProgressiveSeekCompleted = { [weak self] actualSec, _ in
            guard let self, let track = self.currentTrack else { return }
            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.uiPositionSec = actualSec
            self.nowPlaying.update(
                trackId: track.id,
                generation: self.artworkGeneration,
                title: track.title,
                artist: track.artist,
                album: track.album,
                duration: self.audioEngine.durationSec,
                elapsed: actualSec,
                isPlaying: self.audioEngine.isPlaying,
                playbackRate: self.audioEngine.basePlaybackRate,
                artwork: self.currentArtwork,
                isLiked: self.isLiked(track.id)
            )
        }
        audioEngine.onPrepareAutoMixTransition = { [weak self] in
            Task { @MainActor [weak self] in
                guard let self, self.useAutoMixV2Execution else { return }
                await self.prepareAndScheduleAutoMixV2()
            }
        }
        audioEngine.onTransitionCompleted = { [weak self] in
            self?.scheduleShadowTransitionPlanIfPossible()
        }
        audioEngine.onApproachingEnd = { [weak self] in
            Task { @MainActor [weak self] in
                guard let self else { return }
                // Do not cut off the final track early when repeatMode == .off in a finite queue
                if !self.playbackContext.isWave && self.repeatMode == .off,
                   let idx = self.resolvedCurrentQueueIndex,
                   idx + 1 >= self.queue.count {
                    return
                }
                let action = self.autoMixCoordinator.handleApproachingEnd(
                    trackLoadGeneration: self.trackLoadGeneration,
                    fromTrackId: self.currentTrack?.id,
                    autoMixV2Enabled: self.useAutoMixV2Execution
                )
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.duplicateLoadPreventedCount =
                    self.autoMixCoordinator.duplicateLoadPreventedCount
                switch action {
                case .waitForActivePreparation, .ignore:
                    return
                case .triggerFallback(let reason):
                    if !self.useAutoMixV2Execution
                        || self.audioEngine.transitionState == .fallback
                        || self.audioEngine.transitionState == .idle
                        || self.audioEngine.transitionState == .cancelled {
                        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelReason = reason
                        self.audioEngine.markApproachingTransitionStarted()
                        await self.playNext(finished: true, useCrossfade: true)
                    }
                }
            }
        }

        migrateLegacyOfflinePaths()

        let credSignpost = StartupTelemetry.beginInterval("CredentialRestoration")
        let savedToken = KeychainHelper.load(key: Self.tokenKey)
        if let savedToken, !savedToken.isEmpty {
            KeychainHelper.ensureDeviceOnlyAccessibility(key: Self.tokenKey)
            let tokHash = HomeSnapshotStore.tokenHash(for: savedToken)
            let accountKey: String
            if let uid = HomeSnapshotStore.providerUid(forTokenHash: tokHash) {
                accountKey = HomeSnapshotStore.stableAccountKey(uid: uid)
            } else {
                accountKey = "tok_\(tokHash)"
            }
            self.activeAccountHash = accountKey
            HomeSnapshotStore.lastActiveAccountKey = accountKey
            self.authState = .restoringSession
        } else {
            self.authState = .guest
        }
        StartupTelemetry.endInterval("CredentialRestoration", credSignpost)

        Task {
            await restoreStartupStateAsync(accountHash: activeAccountHash)
            await setupCoreAsync(savedToken: savedToken)
        }
    }

    func markFirstHomeRendered() {
        guard !firstHomeRendered else { return }
        firstHomeRendered = true
        PerformanceCoordinator.shared.startupTimings.cachedHomeRenderMs = (CFAbsoluteTimeGetCurrent() - launchStartTime) * 1000.0
        if let launchSignpost {
            StartupTelemetry.endInterval("AppLaunchToFirstHomeRender", launchSignpost)
            self.launchSignpost = nil
        }
        audioEngine.prewarmGraphIfNeeded()
        Task.detached(priority: .utility) { [weak self] in
            try? await Task.sleep(nanoseconds: 600_000_000)
            let c = await MainActor.run { self?.core }
            c?.warmCensorCache()
        }
    }

    private func restoreStartupStateAsync(accountHash: String?) async {
        let snapStart = CFAbsoluteTimeGetCurrent()
        let snapshotSignpost = StartupTelemetry.beginInterval("SnapshotLoading")
        let stateURL = stateFileURL
        let (decodedState, decodedSnapshot) = await Task.detached(priority: .userInitiated) { () -> (PersistedPlayerState?, HomeLibrarySnapshot?) in
            let pState: PersistedPlayerState? = {
                guard let data = try? Data(contentsOf: stateURL) else { return nil }
                return try? JSONDecoder().decode(PersistedPlayerState.self, from: data)
            }()
            let snap: HomeLibrarySnapshot? = accountHash.flatMap { HomeSnapshotStore.load(for: $0) }
            return (pState, snap)
        }.value
        StartupTelemetry.endInterval("SnapshotLoading", snapshotSignpost)
        PerformanceCoordinator.shared.startupTimings.snapshotLoadMs = (CFAbsoluteTimeGetCurrent() - snapStart) * 1000.0

        if let state = decodedState {
            applyPersistedPlayerState(state)
        }

        if let snap = decodedSnapshot, activeAccountHash == snap.accountIdHash {
            if let name = snap.accountName, !name.isEmpty {
                self.accountName = name
            }
            restoreWaveHistoryForAccount(snap.accountIdHash)
            self.likedTracks = snap.likedTracks.map { $0.toFfi() }
            self.likedTracksById = Dictionary(uniqueKeysWithValues: self.likedTracks.map { ($0.id, $0) })
            if let ordered = snap.orderedLikedTrackIds, !ordered.isEmpty {
                self.orderedLikedTrackIds = ordered
            } else {
                self.orderedLikedTrackIds = self.likedTracks.map(\.id)
            }
            self.totalLikedCount = max(snap.totalLikedCount, self.orderedLikedTrackIds.count, self.likedTracks.count)
            self.isLibraryPartialFromCache = snap.isLikedPartial
            self.likedTrackIds = Set(snap.likedTrackIds).union(self.orderedLikedTrackIds)
            self.playlists = snap.playlists.map { $0.toFfi() }
            if self.chartTracks.isEmpty {
                self.chartTracks = snap.chartTracks.map { $0.toFfi() }
            }
            if let current = self.currentTrack {
                self.isCurrentLiked = self.isLiked(current.id)
            }
            if self.authState == .restoringSession {
                self.authState = .cachedAwaitingValidation
            }
        }
        // If snapshot is missing or corrupted, stay in .restoringSession until verifyAndSignIn
        // completes (isRestoringOrCached remains true so guest/onboarding UI never flashes).

        self.isInitialRestoreReady = true
        scheduleDerivedStatsRefresh()
    }

    private func setupCoreAsync(savedToken: String?) async {
        let fm = FileManager.default
        let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let caches = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
        let dataDir = appSupport.appendingPathComponent("flowly", isDirectory: true).path
        let cacheDir = caches.appendingPathComponent("flowly", isDirectory: true).path

        let coreStart = CFAbsoluteTimeGetCurrent()
        let coreSignpost = StartupTelemetry.beginInterval("CoreInit")
        do {
            let instance = try await Task.detached(priority: .userInitiated) {
                try FlowlyCore(dataDir: dataDir, cacheDir: cacheDir)
            }.value
            StartupTelemetry.endInterval("CoreInit", coreSignpost)
            PerformanceCoordinator.shared.startupTimings.coreInitMs = (CFAbsoluteTimeGetCurrent() - coreStart) * 1000.0

            instance.setAudioQuality(quality: audioQuality)
            self.core = instance
            Task { await TrackAnalyzer.shared.configure(core: instance) }
            if firstHomeRendered {
                Task.detached(priority: .utility) {
                    instance.warmCensorCache()
                }
            }

            let tokenToVerify = savedToken ?? KeychainHelper.load(key: Self.tokenKey)
            if let tokenToVerify, !tokenToVerify.isEmpty {
                let cachedName = self.accountName
                await Task.detached(priority: .userInitiated) {
                    instance.setYandexToken(token: tokenToVerify, accountName: cachedName)
                }.value
                await verifyAndSignIn(token: tokenToVerify, isBackgroundValidation: true)
            } else if authState == .restoringSession {
                authState = .guest
            }
        } catch {
            StartupTelemetry.endInterval("CoreInit", coreSignpost)
            self.errorMessage = "Не удалось инициализировать ядро: \(error.localizedDescription)"
            if authState == .restoringSession {
                authState = .offlineAuthenticated
            }
        }
    }

    // MARK: - Auth

    func startDeviceAuth() async {
        guard let core else { return }
        cancelDeviceAuth()
        errorMessage = nil

        do {
            let auth = try await Task.detached {
                try core.startYandexDeviceAuth()
            }.value
            self.deviceAuth = auth
            self.isPollingAuth = true

            authPollTask = Task { [weak self] in
                let interval = max(auth.intervalSec, 2)
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(interval))
                    if Task.isCancelled { break }
                    do {
                        let token = try await Task.detached {
                            try core.pollYandexDeviceAuth(deviceCode: auth.deviceCode)
                        }.value
                        if let token {
                            await self?.verifyAndSignIn(token: token)
                            await MainActor.run {
                                self?.isPollingAuth = false
                                self?.deviceAuth = nil
                            }
                            break
                        }
                    } catch {
                        // Keep polling unless cancelled
                    }
                }
            }
        } catch {
            self.errorMessage = Self.localizedUserError(error)
            self.isPollingAuth = false
        }
    }

    static func localizedUserError(_ error: Error) -> String {
        if let fe = error as? FlowlyError {
            switch fe {
            case .Auth(let msg):
                return msg.isEmpty ? "Требуется повторная авторизация в Яндекс Музыке." : msg
            case .Network:
                return "Не удалось связаться с сервером Яндекс Музыки. Проверьте подключение к интернету и повторите попытку."
            case .NotFound(let msg):
                return msg.isEmpty ? "Трек или ресурс не найден." : msg
            case .Internal(let msg):
                return msg.isEmpty ? "Внутренняя ошибка сервиса." : msg
            }
        }
        return error.localizedDescription
    }

    func cancelDeviceAuth() {
        authPollTask?.cancel()
        authPollTask = nil
        isPollingAuth = false
        deviceAuth = nil
    }

    func verifyAndSignIn(token: String, isBackgroundValidation: Bool = false) async {
        guard let core else { return }
        let gen = authGeneration
        let verifyStart = CFAbsoluteTimeGetCurrent()
        let verifySignpost = StartupTelemetry.beginInterval("YandexAuthValidation")
        defer {
            StartupTelemetry.endInterval("YandexAuthValidation", verifySignpost)
            PerformanceCoordinator.shared.startupTimings.authValidationMs = (CFAbsoluteTimeGetCurrent() - verifyStart) * 1000.0
        }

        do {
            let info = try await Task.detached {
                try core.verifyYandexToken(token: token)
            }.value
            guard self.authGeneration == gen else { return }
            let tokHash = HomeSnapshotStore.tokenHash(for: token)
            HomeSnapshotStore.setProviderUid(info.uid, forTokenHash: tokHash)
            let stableKey = HomeSnapshotStore.stableAccountKey(uid: info.uid)

            if let oldKey = self.activeAccountHash, oldKey != stableKey {
                if oldKey.hasPrefix("tok_") {
                    HomeSnapshotStore.clear(for: oldKey)
                } else {
                    // Account switch detected during validation: isolate & reset old account state.
                    librarySyncGeneration &+= 1
                    resetAccountScopedState(clearingHash: oldKey)
                }
            }
            _ = KeychainHelper.save(key: Self.tokenKey, value: token)
            self.activeAccountHash = stableKey
            HomeSnapshotStore.lastActiveAccountKey = stableKey
            self.accountName = info.accountName
            restoreWaveHistoryForAccount(stableKey)
            self.authState = .authenticated
            self.errorMessage = nil

            // If we switched to an existing stable UID snapshot not yet loaded in memory, load it now.
            if self.likedTracks.isEmpty, let existingSnap = HomeSnapshotStore.load(for: stableKey) {
                self.likedTracks = existingSnap.likedTracks.map { $0.toFfi() }
                self.likedTracksById = Dictionary(uniqueKeysWithValues: self.likedTracks.map { ($0.id, $0) })
                if let ordered = existingSnap.orderedLikedTrackIds, !ordered.isEmpty {
                    self.orderedLikedTrackIds = ordered
                } else {
                    self.orderedLikedTrackIds = self.likedTracks.map(\.id)
                }
                self.totalLikedCount = max(existingSnap.totalLikedCount, self.orderedLikedTrackIds.count, self.likedTracks.count)
                self.isLibraryPartialFromCache = existingSnap.isLikedPartial
                self.likedTrackIds = Set(existingSnap.likedTrackIds).union(self.orderedLikedTrackIds)
                self.playlists = existingSnap.playlists.map { $0.toFfi() }
                if self.chartTracks.isEmpty {
                    self.chartTracks = existingSnap.chartTracks.map { $0.toFfi() }
                }
            } else {
                persistHomeSnapshot()
            }
            if isBackgroundValidation || self.isLibraryPartialFromCache || self.orderedLikedTrackIds.count < self.totalLikedCount {
                Task { await self.loadLibrary() }
            }
        } catch {
            guard self.authGeneration == gen else { return }
            let msg = error.localizedDescription.lowercased()
            let isFlowlyAuth: Bool = {
                if case .Auth = error as? FlowlyError { return true }
                return false
            }()
            let isExplicitAuthRejection = isFlowlyAuth
                || msg.contains("401")
                || msg.contains("unauthorized")
                || msg.contains("invalid_token")
                || msg.contains("revoked")
                || msg.contains("expired")
            if isBackgroundValidation && !isExplicitAuthRejection {
                // Temporary network/offline failure must not log the user out or clear Keychain/Core token.
                self.authState = .offlineAuthenticated
            } else if isExplicitAuthRejection {
                self.authState = .expiredOrRevoked
                self.errorMessage = Self.localizedUserError(error)
            } else {
                self.errorMessage = Self.localizedUserError(error)
            }
        }
    }

    func signOut() {
        authGeneration &+= 1
        searchGeneration &+= 1
        librarySyncGeneration &+= 1
        trackLoadGeneration += 1
        artworkGeneration &+= 1
        lyricsGeneration &+= 1

        searchTask?.cancel()
        searchTask = nil
        preloadTask?.cancel()
        preloadTask = nil
        artworkTask?.cancel()
        artworkTask = nil
        videoshotTask?.cancel()
        videoshotTask = nil
        analysisTask?.cancel()
        autoMixPrepTask?.cancel()
        analysisTask = nil
        shadowPlanTask?.cancel()
        shadowPlanTask = nil
        smartQueueTask?.cancel()
        smartQueueTask = nil
        metadataHydrationTask?.cancel()
        metadataHydrationTask = nil
        manualPinnedTrackIds.removeAll()
        deferredTrackCounts.removeAll()
        PerformanceCoordinator.shared.smartQueueDiagnostics = SmartQueueDiagnosticsSnapshot()
        autoMixPrepTask?.cancel()
        autoMixPrepTask = nil
        for (_, t) in activePreloadTasks { t.cancel() }
        activePreloadTasks.removeAll()
        recentSkipTimestamps.removeAll()
        pendingWavePlayIntent = false
        userManuallyPausedWave = false
        PerformanceCoordinator.shared.isFrequentSkipMode = false
        PerformanceCoordinator.shared.smartPreloadDiagnostics = SmartPreloadDiagnosticsSnapshot()
        audioEngine.clearPreparedDeck()
        audioEngine.cancelScheduledTransition(reason: "Sign out")
        shadowQueueGeneration &+= 1
        PerformanceCoordinator.shared.shadowTransitionDiagnostics = ShadowTransitionDiagnosticsSnapshot()
        core?.clearTransitionPlans()
        cancelTransitionPreRender()
        shadowPlanUpgradedKey = nil
        PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
        lyricsTask?.cancel()
        lyricsTask = nil

        let previousHash = activeAccountHash ?? HomeSnapshotStore.lastActiveAccountKey
        KeychainHelper.delete(key: Self.tokenKey)
        core?.setYandexCredentials(token: nil, accountName: nil, uid: nil)

        resetAccountScopedState(clearingHash: previousHash)
        activeAccountHash = nil
        HomeSnapshotStore.lastActiveAccountKey = nil
        authState = .guest
        accountName = nil
        queue = []
        unshuffledQueue = []
        currentTrack = nil
        uncutStatus = .unknownOriginal
        activeTransitionCue = nil
        shadowPlanUpgradedKey = nil
        trackStartedAtMonotonic = CACurrentMediaTime()
        PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
        currentArtwork = nil
        previousArtwork = nil
        nowPlaying.resetForTrackSwitch(trackId: "", generation: artworkGeneration)
        currentLyricsDocument = nil
        lyricsUserOffsetMs = 0
        errorMessage = nil
        waveErrorMessage = nil
        isWaveConfirmedActive = false
        playbackContext = .custom("Очередь")
    }

    private func resetAccountScopedState(clearingHash hash: String?) {
        likedTracks = []
        orderedLikedTrackIds = []
        likedTracksById = [:]
        likedTrackIds = []
        dislikedTrackIds = []
        likedArtistIds = []
        likedArtistsSyncError = nil
        hasSyncedLikedArtists = false
        likedAlbumIds = []
        likedPlaylistIds = []
        collectionSyncError = nil
        hasSyncedLikedAlbums = false
        hasSyncedLikedPlaylists = false
        offlineDownloadTask?.cancel()
        offlineDownloadTask = nil
        offlineDownloadCompletedCount = 0
        offlineDownloadTotalCount = 0
        artistProfileCache.clear()
        totalLikedCount = 0
        isLibraryPartialFromCache = false
        lastQueueSource = "—"
        lastInitialQueueCount = 0
        lastPartialSnapshotUsed = false
        queueEntryIds = []
        currentQueueIndex = nil
        committedFrontierIndex = 0
        isCurrentLiked = false
        playlists = []
        searchResults = []
        resolvedPathCache.removeAll()
        aiTrackIds.removeAll()
        ImageMemoryCache.shared.removeAll()
        if let hash {
            HomeSnapshotStore.clear(for: hash)
            Task {
                await ImageDiskCache.shared.clearAccountScope(hash)
            }
        }
    }

    private func persistHomeSnapshot() {
        guard let hash = activeAccountHash else { return }
        HomeSnapshotStore.save(
            accountKey: hash,
            accountName: accountName,
            likedTracks: likedTracks,
            totalLikedCount: displayedLikedCount,
            isLikedPartial: isLibraryPartialFromCache,
            likedTrackIds: likedTrackIds,
            orderedLikedTrackIds: orderedLikedTrackIds,
            playlists: playlists,
            chartTracks: chartTracks
        )
    }

    // MARK: - Wave & Playback

    private func recentWaveExcludeIds() -> [String] {
        var seen = Set<String>()
        var ids: [String] = []
        for t in queue {
            if seen.insert(t.id).inserted { ids.append(t.id) }
        }
        if let cur = currentTrack, seen.insert(cur.id).inserted {
            ids.append(cur.id)
        }
        for d in dislikedTrackIds {
            if seen.insert(d).inserted { ids.append(d) }
        }
        return ids
    }

    private func recordWaveBatchDiagnostics(_ batch: FfiWaveBatch, isPrefetch: Bool, stationType: String, latencyMs: Double? = nil) {
        var diag = PerformanceCoordinator.shared.waveDiagnostics
        diag.stationType = stationType
        diag.activeSeeds = batch.diagnostics.usedSeeds
        diag.sessionMode = batch.diagnostics.sessionMode
        diag.sessionPrefix = batch.sessionId.isEmpty ? "-" : String(batch.sessionId.prefix(6))
        diag.batchPrefix = batch.batchId.map { String($0.prefix(6)) } ?? "-"
        diag.lastRawCount = Int(batch.diagnostics.rawCount)
        diag.lastAcceptedCount = Int(batch.diagnostics.acceptedCount)
        diag.lastExcludedQueueCount = Int(batch.diagnostics.excludedQueueCount)
        diag.lastExcludedHistoryCount = Int(batch.diagnostics.excludedHistoryCount)
        diag.filteredDislikedTracks += Int(batch.diagnostics.filteredDislikedCount)
        diag.softHistoryRelaxed = batch.diagnostics.softHistoryRelaxed
        if let latencyMs {
            diag.lastRotorLatencyMs = latencyMs
        }
        if isPrefetch {
            diag.prefetchCount += 1
        }
        diag.feedbackSentCount += Int(batch.diagnostics.deferredSentCount) + (batch.diagnostics.radioStartedSent ? 1 : 0)
        diag.lastError = nil
        PerformanceCoordinator.shared.waveDiagnostics = diag
        persistWaveHistoryForAccount()
        recordWaveEvent(
            kind: "rotor_batch",
            endpoint: "/rotor/tracks",
            httpStatus: 200,
            sessionId: batch.sessionId,
            batchId: batch.batchId,
            generation: batch.generation,
            rawCount: UInt32(batch.diagnostics.rawCount),
            acceptedCount: UInt32(batch.diagnostics.acceptedCount),
            excludedQueueCount: UInt32(batch.diagnostics.excludedQueueCount),
            excludedHistoryCount: UInt32(batch.diagnostics.excludedHistoryCount),
            remainingQueue: UInt32(queue.count),
            details: "mode=\(batch.diagnostics.sessionMode) prefetch=\(isPrefetch) softRelaxed=\(batch.diagnostics.softHistoryRelaxed)"
        )
    }

    private func waveHistoryDefaultsKey(for accountHash: String) -> String {
        "flowly_wave_history_\(accountHash)"
    }

    private func persistWaveHistoryForAccount() {
        guard let core, let accountHash = activeAccountHash, !accountHash.isEmpty else { return }
        let ids = core.exportWaveHistory()
        if !ids.isEmpty {
            UserDefaults.standard.set(ids, forKey: waveHistoryDefaultsKey(for: accountHash))
        }
    }

    private func restoreWaveHistoryForAccount(_ accountHash: String) {
        guard let core, !accountHash.isEmpty else { return }
        if let ids = UserDefaults.standard.stringArray(forKey: waveHistoryDefaultsKey(for: accountHash)), !ids.isEmpty {
            core.restoreWaveHistory(ids: ids)
        }
    }

    private func recordWaveEvent(
        kind: String,
        endpoint: String? = nil,
        httpStatus: UInt16? = nil,
        sessionId: String? = nil,
        batchId: String? = nil,
        generation: UInt64? = nil,
        track: FfiTrack? = nil,
        rawCount: UInt32? = nil,
        acceptedCount: UInt32? = nil,
        excludedQueueCount: UInt32? = nil,
        excludedHistoryCount: UInt32? = nil,
        remainingQueue: UInt32? = nil,
        details: String
    ) {
        guard let core, core.waveRecorderIsRecording() else { return }
        core.waveRecorderRecord(event: WaveRecordedEvent(
            seq: 0,
            tsIso: "",
            kind: kind,
            endpoint: endpoint,
            httpStatus: httpStatus,
            sessionId: sessionId,
            batchId: batchId,
            generation: generation ?? rustWaveGeneration ?? 0,
            trackId: track?.id,
            artist: track?.artist,
            title: track?.title,
            rawCount: rawCount,
            acceptedCount: acceptedCount,
            excludedQueueCount: excludedQueueCount,
            excludedHistoryCount: excludedHistoryCount,
            remainingQueue: remainingQueue ?? UInt32(queue.count),
            details: details
        ))
    }

    func waveRecorderSummary() -> WaveRecorderSummary? {
        core?.waveRecorderSummary()
    }

    func waveRecorderStart() {
        core?.waveRecorderStart()
    }

    func waveRecorderStop() {
        core?.waveRecorderStop()
    }

    func waveRecorderClear() {
        core?.waveRecorderClear()
    }

    func waveRecorderExportJson() -> String? {
        core?.waveRecorderExportJson()
    }

    func waveRecorderExportTxt() -> String? {
        core?.waveRecorderExportTxt()
    }

    private func sendWaveTrackStartedFeedback(core: FlowlyCore, track: FfiTrack) {
        let gen = rustWaveGeneration
        Task.detached(priority: .utility) { [weak self] in
            let res = core.waveTrackStartedDetailed(trackId: track.id)
            await MainActor.run {
                var diag = PerformanceCoordinator.shared.waveDiagnostics
                diag.lastFeedbackHttpStatus = Int(res.feedbackStatus)
                if res.feedbackOk {
                    diag.feedbackSentCount += 1
                } else {
                    diag.feedbackFailedCount += 1
                }
                PerformanceCoordinator.shared.waveDiagnostics = diag
                self?.recordWaveEvent(
                    kind: "track_started",
                    endpoint: "/feedback",
                    httpStatus: res.feedbackStatus > 0 ? res.feedbackStatus : nil,
                    generation: gen,
                    track: track,
                    details: res.feedbackError ?? "trackStarted ok"
                )
            }
        }
    }

    private func adaptiveWavePrefetchThreshold() -> Int {
        let now = CFAbsoluteTimeGetCurrent()
        recentWaveSkipTimestamps.removeAll { now - $0 > 45.0 }
        let fastSkips = recentWaveSkipTimestamps.filter { now - $0 <= 20.0 }.count >= 3
        let highLatency = (PerformanceCoordinator.shared.waveDiagnostics.lastRotorLatencyMs ?? 0) > 1200.0
        if fastSkips || highLatency {
            return 6
        }
        if PerformanceCoordinator.shared.profile != .normal {
            return 3
        }
        return 4
    }

    private func ensureWavePrefetchIfNeeded(nextIdx: Int, upcomingTrackId: String) {
        guard playbackContext.isWave,
              let core,
              !isPrefetchingWave,
              wavePrefetchTask == nil else { return }
        let remaining = queue.count - nextIdx
        guard remaining <= adaptiveWavePrefetchThreshold() else { return }

        isPrefetchingWave = true
        let expectedQGen = queueGeneration
        let expectedAuthGen = authGeneration
        let expectedWaveGen = waveGeneration
        let expectedRustGen = rustWaveGeneration
        let excludeIds = recentWaveExcludeIds()
        let stationType = playbackContext.redactedType
        let startTs = CFAbsoluteTimeGetCurrent()

        wavePrefetchTask = Task { [weak self] () -> FfiWaveBatch? in
            PerformanceCoordinator.shared.beginTrackedTask()
            defer { PerformanceCoordinator.shared.endTrackedTask() }
            let batch = try? await Task.detached(priority: .utility) {
                try core.waveNextBatch(
                    expectedGeneration: expectedRustGen,
                    currentTrackId: upcomingTrackId,
                    excludeIds: excludeIds
                )
            }.value
            let elapsedMs = (CFAbsoluteTimeGetCurrent() - startTs) * 1000.0
            guard let self else { return nil }
            defer {
                self.isPrefetchingWave = false
                self.wavePrefetchTask = nil
            }
            guard self.queueGeneration == expectedQGen,
                  self.authGeneration == expectedAuthGen,
                  self.waveGeneration == expectedWaveGen,
                  self.playbackContext.isWave else { return nil }
            if let batch {
                self.rustWaveGeneration = batch.generation
                self.recordWaveBatchDiagnostics(batch, isPrefetch: true, stationType: stationType, latencyMs: elapsedMs)
                let existing = Set(self.queue.map(\.id))
                var fresh = self.deduplicatedTracks(batch.tracks).filter { !existing.contains($0.id) }
                if fresh.isEmpty {
                    // PC 5.4.3 two-stage recovery: retry with minimal excludeIds, then rawTracks
                    let relaxedExcludes = [self.currentTrack?.id].compactMap { $0 }
                    let retryBatch = try? await Task.detached(priority: .utility) {
                        try core.waveNextBatch(
                            expectedGeneration: batch.generation,
                            currentTrackId: upcomingTrackId,
                            excludeIds: relaxedExcludes
                        )
                    }.value
                    if let retryBatch,
                       self.queueGeneration == expectedQGen,
                       self.authGeneration == expectedAuthGen,
                       self.waveGeneration == expectedWaveGen,
                       self.playbackContext.isWave {
                        self.rustWaveGeneration = retryBatch.generation
                        self.recordWaveBatchDiagnostics(retryBatch, isPrefetch: true, stationType: stationType, latencyMs: elapsedMs)
                        fresh = self.deduplicatedTracks(retryBatch.tracks).filter { !existing.contains($0.id) }
                        if fresh.isEmpty {
                            fresh = self.deduplicatedTracks(retryBatch.rawTracks).filter { !existing.contains($0.id) }
                        }
                    } else {
                        fresh = self.deduplicatedTracks(batch.rawTracks).filter { !existing.contains($0.id) }
                    }
                }
                if !fresh.isEmpty {
                    let wasAtTail = (self.currentTrack.flatMap { cur in self.queue.firstIndex(where: { $0.id == cur.id }) } ?? 0) >= self.queue.count - 2
                    self.queue.append(contentsOf: fresh)
                    self.unshuffledQueue.append(contentsOf: fresh)
                    self.pendingWavePlayIntent = false
                    if wasAtTail {
                        self.preloadNextTrack()
                    }
                    await self.checkAi(tracks: fresh)
                }
                return batch
            } else {
                PerformanceCoordinator.shared.waveDiagnostics.retryOrErrorCount += 1
                PerformanceCoordinator.shared.waveDiagnostics.lastError = "prefetch failed"
                return nil
            }
        }
    }

    func startWave(seed: String? = nil) async {
        guard let core else { return }
        waveGeneration &+= 1
        let myWaveGen = waveGeneration
        let myAuthGen = authGeneration

        let prevContext = playbackContext
        let prevQueue = queue
        let prevUnshuffled = unshuffledQueue
        let prevShuffle = shuffleEnabled
        let prevTrack = currentTrack
        let prevWaveActive = isWaveConfirmedActive
        let prevSeed = selectedWaveSeed
        let excludeIds = recentWaveExcludeIds()
        // Do not bias a newly switched mood (e.g. Energetic -> Calm) with the previous mood's track.
        let currentId = (prevContext.isWave && seed == prevSeed) ? prevTrack?.id : nil

        wavePrefetchTask?.cancel()
        wavePrefetchTask = nil
        selectedWaveSeed = seed
        isLoadingWave = true
        isPrefetchingWave = false
        waveErrorMessage = nil
        defer {
            if self.waveGeneration == myWaveGen {
                isLoadingWave = false
            }
        }

        do {
            let startTs = CFAbsoluteTimeGetCurrent()
            let batch = try await Task.detached {
                let seeds = seed.map { [$0] } ?? []
                return try core.waveStart(seeds: seeds, excludeIds: excludeIds, currentTrackId: currentId)
            }.value
            let rotorMs = (CFAbsoluteTimeGetCurrent() - startTs) * 1000.0
            guard self.waveGeneration == myWaveGen, self.authGeneration == myAuthGen else { return }
            self.rustWaveGeneration = batch.generation
            let uniqueTracks = deduplicatedTracks(batch.tracks)
            guard let first = uniqueTracks.first else {
                selectedWaveSeed = prevSeed
                waveErrorMessage = "Не удалось запустить Мою волну"
                PerformanceCoordinator.shared.recordEvent(
                    category: "Wave",
                    message: "Wave empty (req=wave, rotorCount=\(batch.tracks.count), accepted=0, fallback=false, qGen=\(queueGeneration))"
                )
                return
            }

            await playTrack(first, queueContext: uniqueTracks, contextName: "Моя волна")
            guard self.waveGeneration == myWaveGen, self.authGeneration == myAuthGen else { return }

            if self.currentTrack?.id == first.id && self.audioEngine.hasLoadedAudio {
                self.shuffleEnabled = false
                self.unshuffledQueue = uniqueTracks
                self.isWaveConfirmedActive = true
                self.waveErrorMessage = nil
                self.pendingWavePlayIntent = false
                self.userManuallyPausedWave = false
                self.recordWaveBatchDiagnostics(batch, isPrefetch: false, stationType: self.playbackContext.redactedType, latencyMs: rotorMs)
                self.sendWaveTrackStartedFeedback(core: core, track: first)
                let rejected = batch.tracks.count - uniqueTracks.count
                PerformanceCoordinator.shared.recordEvent(
                    category: "Wave",
                    message: "Wave committed (req=wave, src=rotor, sid=\(batch.sessionId.prefix(6)), rotorCount=\(batch.tracks.count), accepted=\(uniqueTracks.count), dupRejected=\(rejected), qGen=\(queueGeneration), inRotor=true)"
                )
                Task { await checkAi(tracks: uniqueTracks) }
            } else {
                // Roll back so previous track, queue and context stay intact.
                self.playbackContext = prevContext
                self.queue = prevQueue
                self.unshuffledQueue = prevUnshuffled
                self.shuffleEnabled = prevShuffle
                self.currentTrack = prevTrack
                self.isWaveConfirmedActive = prevWaveActive
                self.selectedWaveSeed = prevSeed
                self.waveErrorMessage = "Не удалось запустить Мою волну"
            }
        } catch {
            guard self.waveGeneration == myWaveGen, self.authGeneration == myAuthGen else { return }
            self.selectedWaveSeed = prevSeed
            self.waveErrorMessage = "Не удалось запустить Мою волну"
            PerformanceCoordinator.shared.waveDiagnostics.retryOrErrorCount += 1
            PerformanceCoordinator.shared.waveDiagnostics.lastError = "startWave failed"
            PerformanceCoordinator.shared.recordEvent(
                category: "Wave",
                message: "Wave error (req=wave, fallback=false, qGen=\(queueGeneration))"
            )
        }
    }

    private func continueWave(prevTrack: FfiTrack?, prevPlayed: Double, finished: Bool, skipRotorFeedback: Bool = false) async {
        guard let core else { return }
        let myWaveGen = waveGeneration
        let myAuthGen = authGeneration
        let expectedRustGen = rustWaveGeneration
        let excludeIds = recentWaveExcludeIds()
        PerformanceCoordinator.shared.waveDiagnostics.queueStarvationCount += 1

        if !skipRotorFeedback, let prevTrack {
            if core.waveQueueFeedback(
                kind: finished ? "trackFinished" : "skip",
                trackId: prevTrack.id,
                playedSec: prevPlayed
            ) {
                PerformanceCoordinator.shared.waveDiagnostics.feedbackQueuedCount += 1
            }
        }

        // Coalesce with any in-flight prefetch instead of issuing a duplicate Rotor request.
        if let inflight = wavePrefetchTask {
            isLoadingWave = true
            let preloadedBatch = await inflight.value
            if self.waveGeneration == myWaveGen { isLoadingWave = false }
            guard self.waveGeneration == myWaveGen,
                  self.authGeneration == myAuthGen,
                  self.playbackContext.isWave else { return }
            if preloadedBatch != nil,
               let cur = self.currentTrack,
               let curIdx = self.queue.firstIndex(where: { $0.id == cur.id }),
               curIdx + 1 < self.queue.count {
                PerformanceCoordinator.shared.waveDiagnostics.prefetchHitCount += 1
                self.waveErrorMessage = nil
                await playTrack(self.queue[curIdx + 1], useCrossfade: false)
                return
            }
        }

        PerformanceCoordinator.shared.waveDiagnostics.prefetchMissCount += 1
        isLoadingWave = true
        defer {
            if self.waveGeneration == myWaveGen {
                isLoadingWave = false
            }
        }

        do {
            let startTs = CFAbsoluteTimeGetCurrent()
            let batch = try await Task.detached(priority: .userInitiated) {
                return try core.waveNextBatch(
                    expectedGeneration: expectedRustGen,
                    currentTrackId: prevTrack?.id,
                    excludeIds: excludeIds
                )
            }.value
            let rotorMs = (CFAbsoluteTimeGetCurrent() - startTs) * 1000.0
            guard self.waveGeneration == myWaveGen,
                  self.authGeneration == myAuthGen,
                  self.playbackContext.isWave else { return }
            self.rustWaveGeneration = batch.generation
            self.recordWaveBatchDiagnostics(batch, isPrefetch: false, stationType: self.playbackContext.redactedType, latencyMs: rotorMs)
            let existing = Set(self.queue.map(\.id))
            var fresh = deduplicatedTracks(batch.tracks).filter { !existing.contains($0.id) }
            if fresh.isEmpty {
                // PC 5.4.3 two-stage recovery when batch is all-filtered: retry with minimal excludeIds, then rawTracks
                let relaxedExcludes = [prevTrack?.id].compactMap { $0 }
                let retryBatch = try? await Task.detached(priority: .userInitiated) {
                    try core.waveNextBatch(
                        expectedGeneration: batch.generation,
                        currentTrackId: prevTrack?.id,
                        excludeIds: relaxedExcludes
                    )
                }.value
                if let retryBatch,
                   self.waveGeneration == myWaveGen,
                   self.authGeneration == myAuthGen,
                   self.playbackContext.isWave {
                    self.rustWaveGeneration = retryBatch.generation
                    self.recordWaveBatchDiagnostics(retryBatch, isPrefetch: false, stationType: self.playbackContext.redactedType, latencyMs: rotorMs)
                    fresh = deduplicatedTracks(retryBatch.tracks).filter { !existing.contains($0.id) }
                    if fresh.isEmpty {
                        fresh = deduplicatedTracks(retryBatch.rawTracks).filter { $0.id != prevTrack?.id }
                    }
                } else {
                    fresh = deduplicatedTracks(batch.rawTracks).filter { $0.id != prevTrack?.id }
                }
            }
            guard let nextTrack = fresh.first else {
                if !self.userManuallyPausedWave {
                    self.pendingWavePlayIntent = true
                }
                self.waveErrorMessage = "Не удалось продолжить Мою волну"
                return
            }
            self.pendingWavePlayIntent = false
            self.queue.append(contentsOf: fresh)
            self.unshuffledQueue.append(contentsOf: fresh)
            self.waveErrorMessage = nil
            await playTrack(nextTrack, useCrossfade: false)
            Task { await self.checkAi(tracks: fresh) }
        } catch {
            guard self.waveGeneration == myWaveGen, self.authGeneration == myAuthGen else { return }
            if !self.userManuallyPausedWave {
                self.pendingWavePlayIntent = true
            }
            self.waveErrorMessage = "Не удалось продолжить Мою волну"
            PerformanceCoordinator.shared.waveDiagnostics.retryOrErrorCount += 1
            PerformanceCoordinator.shared.waveDiagnostics.lastError = "continueWave failed"
            self.recordWaveEvent(
                kind: "wave_error",
                endpoint: "/rotor/tracks",
                details: "continueWave failed: \(error.localizedDescription)"
            )
        }
    }

    private func cacheResolvedPath(_ path: String, isClean: Bool, for trackId: String) {
        if resolvedPathCache.count >= 120, let oldest = resolvedPathCache.keys.first {
            resolvedPathCache.removeValue(forKey: oldest)
        }
        resolvedPathCache[trackId] = (path, isClean)
    }

    private func deduplicatedTracks(_ tracks: [FfiTrack]) -> [FfiTrack] {
        var seen = Set<String>()
        return tracks.filter { seen.insert($0.id).inserted }
    }

    private static func fisherYatesShuffle<T>(_ items: inout [T]) {
        guard items.count > 1 else { return }
        var rng = SystemRandomNumberGenerator()
        for i in stride(from: items.count - 1, through: 1, by: -1) {
            let j = Int.random(in: 0...i, using: &rng)
            if i != j {
                items.swapAt(i, j)
            }
        }
    }

    private static func isPlaceholderTrack(_ track: FfiTrack) -> Bool {
        track.artist.isEmpty && track.durationSec == 0 && track.title == "Загрузка..."
    }

    private static func placeholderTrack(id: String) -> FfiTrack {
        FfiTrack(
            id: id,
            title: "Загрузка...",
            artist: "",
            album: "",
            artworkUrl: "",
            durationSec: 0,
            genre: nil,
            releaseYear: nil,
            externalUrl: "",
            accentColor: "#E03A4B",
            isAi: false,
            hasCleanVersion: false,
            backgroundVideoUrl: nil,
            isAvailable: true
        )
    }

    func buildFullLikedTracksQueue() -> (tracks: [FfiTrack], source: String, partialSnapshotUsed: Bool) {
        if orderedLikedTrackIds.count > likedTracks.count {
            var seen = Set<String>()
            var result: [FfiTrack] = []
            result.reserveCapacity(orderedLikedTrackIds.count)
            for id in orderedLikedTrackIds where seen.insert(id).inserted {
                result.append(likedTracksById[id] ?? Self.placeholderTrack(id: id))
            }
            return (result, "Full Collection IDs (Lazy)", false)
        }
        let deduped = deduplicatedTracks(likedTracks)
        let isPartial = isLibraryPartialFromCache && totalLikedCount > deduped.count
        let source = isPartial ? "Partial Snapshot (\(deduped.count))" : "Full Loaded Library"
        return (deduped, source, isPartial)
    }

    private func hydrateUpcomingPlaceholders(aroundIndex startIdx: Int, limit: Int = 24) {
        guard let core, !queue.isEmpty else { return }
        let safeStart = max(0, min(startIdx, queue.count - 1))
        let endIdx = min(queue.count, safeStart + limit)
        let missingIds = queue[safeStart..<endIdx]
            .filter { Self.isPlaceholderTrack($0) }
            .map(\.id)
        guard !missingIds.isEmpty else { return }
        let qGen = queueGeneration
        metadataHydrationTask?.cancel()
        metadataHydrationTask = Task.detached(priority: .utility) { [weak self] in
            guard let resolved = try? core.fetchTracksByIds(trackIds: missingIds),
                  !resolved.isEmpty,
                  !Task.isCancelled else { return }
            let byId = Dictionary(uniqueKeysWithValues: resolved.map { ($0.id, $0) })
            await MainActor.run { [weak self] in
                guard let self, self.queueGeneration == qGen else { return }
                for (id, track) in byId {
                    self.likedTracksById[id] = track
                }
                for i in self.queue.indices {
                    if let updated = byId[self.queue[i].id] {
                        self.queue[i] = updated
                    }
                }
                for i in self.unshuffledQueue.indices {
                    if let updated = byId[self.unshuffledQueue[i].id] {
                        self.unshuffledQueue[i] = updated
                    }
                }
                if let cur = self.currentTrack, Self.isPlaceholderTrack(cur), let updated = byId[cur.id] {
                    self.currentTrack = updated
                    self.artworkGeneration &+= 1
                    let artGen = self.artworkGeneration
                    self.artworkTask?.cancel()
                    self.artworkTask = Task { await self.loadArtwork(for: updated, generation: artGen) }
                }
            }
        }
    }

    func playLikedTracks(startingAt track: FfiTrack? = nil, shuffled: Bool) async {
        if orderedLikedTrackIds.isEmpty, let core {
            if let ids = try? await Task.detached(operation: { try core.fetchLikedTrackIds() }).value, !ids.isEmpty {
                self.orderedLikedTrackIds = ids
                self.totalLikedCount = max(self.totalLikedCount, ids.count)
                self.likedTrackIds.formUnion(ids)
            }
        }
        let built = buildFullLikedTracksQueue()
        guard !built.tracks.isEmpty else { return }
        lastQueueSource = built.source
        lastInitialQueueCount = built.tracks.count
        lastPartialSnapshotUsed = built.partialSnapshotUsed
        if shuffled {
            playbackOrderMode = .shuffle
            var copy = built.tracks
            if let track, let idx = copy.firstIndex(where: { $0.id == track.id }) {
                let chosen = copy.remove(at: idx)
                Self.fisherYatesShuffle(&copy)
                let finalQueue = [chosen] + copy
                await playTrack(chosen, queueContext: finalQueue, contextName: "Любимые треки", preserveUnshuffledQueue: built.tracks)
            } else {
                Self.fisherYatesShuffle(&copy)
                guard let first = copy.first else { return }
                await playTrack(first, queueContext: copy, contextName: "Любимые треки", preserveUnshuffledQueue: built.tracks)
            }
        } else {
            let startTrack = track ?? built.tracks.first!
            await playTrack(startTrack, queueContext: built.tracks, contextName: "Любимые треки", preserveUnshuffledQueue: built.tracks)
        }
    }

    static func localizedFallbackReason(_ reason: String) -> String {
        switch reason {
        case "Tempo difference too large for beatmatching":
            return "Слишком большая разница темпа"
        case "Audio analysis not ready: beatmatching skipped":
            return "Анализ аудио ещё не готов"
        case "Low BPM or beat grid reliability: beatmatching skipped":
            return "Низкая достоверность ритма или сетки"
        case "Unstable tempo detected: safe smooth fade selected":
            return "Нестабильный темп в зоне перехода"
        case "Insufficient remaining time or very short track", "Short track or limited remaining time":
            return "Недостаточно времени до конца трека"
        case "Insufficient lead time for hardware schedule":
            return "Недостаточно запаса времени для планирования"
        default:
            return reason
        }
    }

    private static func computeMusicalTransitionSharePct() -> Double {
        let history = PerformanceCoordinator.shared.transitionHistory
        let completed = history.filter { $0.state == "Completed" }
        guard !completed.isEmpty else { return 0 }
        let musical = completed.filter {
            $0.executedStrategy == "Phrase Mix" || $0.executedStrategy == "Beat Blend" || $0.executedStrategy == "Bass Swap" || $0.executedStrategy == "Manual"
        }.count
        return (Double(musical) / Double(completed.count) * 100.0).rounded()
    }

    func optimizePlaylistMix(playlist: FfiPlaylist) async -> PlaylistMixResult? {
        guard let core, !playlist.tracks.isEmpty else { return nil }
        let contextId = playlist.title
        let settings = AutoMixSettingsInput(
            enabled: crossfadeSec > 0 || smartAutoMixEnabled,
            smartAutomixEnabled: smartAutoMixEnabled,
            preferredCrossfadeSec: max(crossfadeSec, 2.0),
            targetLufs: loudnessNormalizationMode.targetLufs,
            preservePitchTempoSync: true,
            maxTempoShiftRatio: 0.06,
            timelineMode: autoMixTimelineMode.ffiMode
        )
        let tracks = playlist.tracks
        let manualRules = TransitionStore.shared.rules
        return await Task.detached(priority: .userInitiated) {
            var inputs: [PlaylistMixCandidateInput] = []
            inputs.reserveCapacity(tracks.count)
            for (idx, t) in tracks.enumerated() {
                let entryId = "\(idx):\(t.id)"
                let analysis = core.getCachedAudioAnalysis(trackId: t.id)
                let hasManual: Bool = {
                    guard idx > 0 else { return false }
                    let key = TransitionRule.makeId(contextId: contextId, from: tracks[idx - 1].id, to: t.id)
                    return manualRules[key] != nil
                }()
                inputs.append(PlaylistMixCandidateInput(
                    entryId: entryId,
                    trackId: t.id,
                    artist: t.artist,
                    durationSec: analysis?.durationSec ?? Double(t.durationSec),
                    originalIndex: UInt32(idx),
                    analysis: analysis,
                    hasManualTransition: hasManual,
                    isPinnedWithPrev: hasManual
                ))
            }
            return core.planPlaylistMix(tracks: inputs, settings: settings)
        }.value
    }

    func playShuffled(tracks: [FfiTrack], contextName: String) async {
        if contextName == "Любимые треки",
           tracks.count < max(orderedLikedTrackIds.count, likedTracks.count, totalLikedCount) {
            await playLikedTracks(shuffled: true)
            return
        }
        let unique = deduplicatedTracks(tracks)
        guard !unique.isEmpty else { return }
        lastQueueSource = contextName == "Любимые треки"
            ? (isLibraryPartialFromCache && totalLikedCount > unique.count ? "Partial Snapshot (\(unique.count))" : "Full Loaded Library")
            : "Context Array"
        lastInitialQueueCount = unique.count
        lastPartialSnapshotUsed = (contextName == "Любимые треки" && isLibraryPartialFromCache && totalLikedCount > unique.count)
        playbackOrderMode = .shuffle
        var shuffled = unique
        Self.fisherYatesShuffle(&shuffled)
        guard let first = shuffled.first else { return }
        await playTrack(first, queueContext: shuffled, contextName: contextName, preserveUnshuffledQueue: unique)
    }

    func playTrack(
        _ track: FfiTrack,
        queueContext: [FfiTrack]? = nil,
        contextName: String? = nil,
        useCrossfade: Bool = false,
        startAtOverride: Double? = nil,
        preserveUnshuffledQueue: [FfiTrack]? = nil,
        targetQueueIndex: Int? = nil,
        isTimelineNavigation: Bool = false
    ) async {
        guard let core else { return }
        if let contextName {
            let nextCtx = PlaybackContext.from(title: contextName, seed: selectedWaveSeed)
            if nextCtx != self.playbackContext {
                PerformanceCoordinator.shared.recordEvent(
                    category: "Context",
                    message: "Context -> \(nextCtx.redactedType) (qGen=\(queueGeneration))"
                )
            }
            self.playbackContext = nextCtx
            if !nextCtx.isWave {
                self.isWaveConfirmedActive = false
                self.pendingWavePlayIntent = false
                self.userManuallyPausedWave = false
            }
        }
        if let queueContext, !queueContext.isEmpty {
            let filteredContext = filterAvailableTracks(queueContext)
            let effectiveContext = filteredContext.isEmpty ? queueContext : filteredContext
            self.queueGeneration &+= 1
            if let preserveUnshuffledQueue {
                let filteredUnshuffled = filterAvailableTracks(preserveUnshuffledQueue)
                self.unshuffledQueue = filteredUnshuffled.isEmpty ? preserveUnshuffledQueue : filteredUnshuffled
                self.queue = effectiveContext
            } else {
                self.unshuffledQueue = effectiveContext
                if shuffleEnabled {
                    var copy = effectiveContext
                    if let idx = copy.firstIndex(where: { $0.id == track.id }) {
                        let chosen = copy.remove(at: idx)
                        Self.fisherYatesShuffle(&copy)
                        self.queue = [chosen] + copy
                    } else {
                        Self.fisherYatesShuffle(&copy)
                        self.queue = copy
                    }
                } else {
                    self.queue = effectiveContext
                }
            }
            if lastInitialQueueCount == 0 || lastQueueSource == "—" {
                lastInitialQueueCount = self.queue.count
                lastQueueSource = (contextName == "Любимые треки") ? "Context Array" : (contextName ?? "Queue")
                lastPartialSnapshotUsed = (contextName == "Любимые треки" && isLibraryPartialFromCache && totalLikedCount > self.queue.count)
            }
            rebuildQueueEntryIds(matching: self.queue)
            let startIdx = self.queue.firstIndex(where: { $0.id == track.id }) ?? 0
            self.currentQueueIndex = startIdx
            self.committedFrontierIndex = startIdx
        } else if let targetQueueIndex, self.queue.indices.contains(targetQueueIndex) {
            syncQueueEntryIdsIfNeeded()
            self.currentQueueIndex = targetQueueIndex
            if targetQueueIndex > self.committedFrontierIndex {
                self.committedFrontierIndex = targetQueueIndex
            }
        } else if let idx = self.queue.firstIndex(where: { $0.id == track.id }) {
            syncQueueEntryIdsIfNeeded()
            self.currentQueueIndex = idx
            if idx > self.committedFrontierIndex {
                self.committedFrontierIndex = idx
            }
        }
        var activeTrack = track
        if Self.isPlaceholderTrack(activeTrack) {
            let preResolveGen = trackLoadGeneration
            if let resolved = try? await Task.detached(priority: .userInitiated, operation: {
                try core.fetchTracksByIds(trackIds: [activeTrack.id])
            }).value.first {
                guard trackLoadGeneration == preResolveGen else { return }
                activeTrack = resolved
                self.likedTracksById[resolved.id] = resolved
                if let qIdx = self.queue.firstIndex(where: { $0.id == resolved.id }) {
                    self.queue[qIdx] = resolved
                }
                if let uIdx = self.unshuffledQueue.firstIndex(where: { $0.id == resolved.id }) {
                    self.unshuffledQueue[uIdx] = resolved
                }
            }
            guard trackLoadGeneration == preResolveGen else { return }
        }
        if let curIdx = self.resolvedCurrentQueueIndex {
            hydrateUpcomingPlaceholders(aroundIndex: curIdx + 1)
        }
        self.updateShuffleDiagnostics()
        let track = activeTrack
        if !isTimelineNavigation, let prev = currentTrack, prev.id != track.id {
            history.append(prev)
            if history.count > 50 { history.removeFirst() }
        } else if isTimelineNavigation, let curIdx = self.currentQueueIndex, curIdx > 0 {
            let sliceStart = max(0, curIdx - 50)
            history = Array(self.queue[sliceStart..<curIdx])
        }
        recordRealPlay(track)

        let prevTrackId = currentTrack?.id
        trackLoadGeneration += 1
        let myGen = trackLoadGeneration
        autoMixCoordinator.resetForTrackSwitch(newTrackLoadGeneration: myGen, reason: "track_switch")
        artworkTask?.cancel()
        videoshotTask?.cancel()
        analysisTask?.cancel()
        autoMixPrepTask?.cancel()
        for (pid, pStream) in prewarmedStreams where pid != track.id {
            let sid = pStream.streamId
            if sid > 0, let core = self.core {
                Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
            }
            prewarmedStreams.removeValue(forKey: pid)
        }
        artworkGeneration &+= 1
        let myArtGen = artworkGeneration

        currentTrack = track
        activeTransitionCue = nil
        shadowPlanUpgradedKey = nil
        trackStartedAtMonotonic = CACurrentMediaTime()
        PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
        manualPinnedTrackIds.remove(track.id)
        deferredTrackCounts.removeValue(forKey: track.id)
        if prevTrackId != track.id {
            previousArtwork = currentArtwork
        }
        currentArtwork = nil
        currentBpm = nil
        isCurrentLiked = isLiked(track.id)
        uncutStatus = .unknownOriginal
        lyricsTask?.cancel()
        lyricsGeneration &+= 1
        currentLyricsDocument = nil
        lyricsUserOffsetMs = 0
        translatedLines = []
        showLyricsTranslation = false
        currentVideoshotURL = track.backgroundVideoUrl.flatMap(URL.init(string:))
        isLoadingTrack = true
        errorMessage = nil

        nowPlaying.resetForTrackSwitch(
            trackId: track.id,
            generation: myArtGen,
            title: track.title,
            artist: track.artist,
            album: track.album,
            duration: Double(track.durationSec),
            elapsed: max(0, startAtOverride ?? 0),
            isPlaying: false,
            playbackRate: audioEngine.basePlaybackRate,
            isLiked: isCurrentLiked
        )

        if !useCrossfade {
            audioEngine.stopForTrackSwitch()
        }

        // Defer secondary metadata/artwork/videoshot requests until after audio starts (or local path resolves)
        // so they never compete with cold-start audio TTFA.
        let triggerSecondaryMetadata = { [weak self] in
            guard let self, self.trackLoadGeneration == myGen, self.artworkGeneration == myArtGen else { return }
            self.artworkTask = Task { await self.loadArtwork(for: track, generation: myArtGen) }
            Task { await self.checkAi(tracks: [track]) }
            if self.videoshotsEnabled && self.currentVideoshotURL == nil && !PerformanceCoordinator.shared.isFrequentSkipMode {
                self.videoshotTask = Task { await self.loadVideoshot(for: track, generation: myArtGen) }
            }
        }

        do {
            let resolveStartTs = CFAbsoluteTimeGetCurrent()
            var localPath: String?
            var waitReason = "cache_hit"
            var netMode = "cached"
            var netHost = "cache://local"
            var uncutMs: Double = 0
            var urlMs: Double = 0
            var ttfbMs: Double = 0
            var dlMs: Double = 0
            var netRetries: Int = 0
            var netCacheHit = true
            let tapToRustMs = (CFAbsoluteTimeGetCurrent() - resolveStartTs) * 1000.0

            if let offlinePath = offlineFilePath(for: track.id) {
                localPath = offlinePath
                netMode = "offline"
                PerformanceCoordinator.shared.smartPreloadDiagnostics.cacheHitCount += 1
            } else if let cached = resolvedPathCache[track.id] {
                if FileManager.default.fileExists(atPath: cached.path) {
                    localPath = cached.path
                    uncutStatus = cached.isClean ? .confirmedUncut : .unknownOriginal
                    netMode = cached.isClean ? "cached_uncut" : "cached"
                    PerformanceCoordinator.shared.smartPreloadDiagnostics.cacheHitCount += 1
                } else {
                    resolvedPathCache.removeValue(forKey: track.id)
                }
            }
            var progressiveFallbackReason: String? = progressiveStreamingEnabled ? nil : "progressive_disabled"
            let competingSnapshot = "preload=\(activePreloadTasks.count),av2=\(PerformanceCoordinator.shared.analysisV2Diagnostics.pendingCount),vs=\(PerformanceCoordinator.shared.videoShotDiagnostics.activePlayers)"
            if localPath == nil, let inflight = activePreloadTasks[track.id] {
                if progressiveStreamingEnabled {
                    let fastResult: String? = await withTaskGroup(of: String?.self) { group in
                        group.addTask { await inflight.value }
                        group.addTask {
                            try? await Task.sleep(nanoseconds: 35_000_000)
                            return nil
                        }
                        let first = await group.next() ?? nil
                        group.cancelAll()
                        return first
                    }
                    if let preloadedPath = fastResult,
                       FileManager.default.fileExists(atPath: preloadedPath) {
                        waitReason = "in_flight_preload"
                        netMode = "preloaded"
                        localPath = preloadedPath
                        if let cached = resolvedPathCache[track.id] {
                            uncutStatus = cached.isClean ? .confirmedUncut : .unknownOriginal
                        }
                        PerformanceCoordinator.shared.smartPreloadDiagnostics.cacheHitCount += 1
                    } else {
                        // Do NOT cancel in-flight preload if it's still downloading; let it finish into AudioCacheV2
                        // while progressive streaming starts immediately without throwing away downloaded bytes.
                        progressiveFallbackReason = nil
                    }
                } else {
                    waitReason = "in_flight_preload"
                    netMode = "preloaded"
                    if let preloadedPath = await inflight.value,
                       FileManager.default.fileExists(atPath: preloadedPath) {
                        localPath = preloadedPath
                        if let cached = resolvedPathCache[track.id] {
                            uncutStatus = cached.isClean ? .confirmedUncut : .unknownOriginal
                        }
                        PerformanceCoordinator.shared.smartPreloadDiagnostics.cacheHitCount += 1
                    }
                }
            }
            if localPath == nil {
                waitReason = "network_download"
                netMode = "network"
                netCacheHit = false
                PerformanceCoordinator.shared.smartPreloadDiagnostics.cacheMissCount += 1
                // Priority: Current Playback > Next Preload > Background Analysis
                for (pid, pTask) in activePreloadTasks where pid != track.id {
                    pTask.cancel()
                }
                cancelTransitionPreRender()
                Task.detached(priority: .userInitiated) { [tid = track.id] in
                    core.cancelAllPreloadDownloads(exceptTrackId: tid)
                    await TrackAnalyzer.shared.cancelBackgroundAnalysis(except: tid)
                }
                progressiveObserverTask?.cancel()
                progressiveObserverTask = nil

                let uncutT0 = CFAbsoluteTimeGetCurrent()
                let cleanId = await Task.detached(priority: .userInitiated) {
                    core.resolveCleanTrackId(trackId: track.id)
                }.value
                uncutMs = (CFAbsoluteTimeGetCurrent() - uncutT0) * 1000.0
                guard trackLoadGeneration == myGen else { return }

                if progressiveStreamingEnabled {
                    var streamInfo: FfiProgressiveStreamInfo?
                    var streamIsClean = false
                    if let cleanId {
                        if censorBypassEnabled {
                            let cleanCached = await Task.detached(priority: .userInitiated) {
                                core.isTrackCached(trackId: cleanId)
                            }.value
                            let origCached = cleanCached ? false : await Task.detached(priority: .userInitiated) {
                                core.isTrackCached(trackId: track.id)
                            }.value
                            do {
                                let info: FfiProgressiveStreamInfo?
                                if cleanCached || !origCached {
                                    info = try await Task.detached(priority: .userInitiated) {
                                        try core.startProgressiveStream(trackId: cleanId)
                                    }.value
                                } else {
                                    // Original is cached locally; bound UNCUT network probe to 1.5s so unreachable cleanId cannot stall cached playback
                                    info = await withTaskGroup(of: FfiProgressiveStreamInfo?.self) { group in
                                        group.addTask {
                                            try? await Task.detached(priority: .userInitiated) {
                                                try core.startProgressiveStream(trackId: cleanId)
                                            }.value
                                        }
                                        group.addTask {
                                            try? await Task.sleep(nanoseconds: 1_500_000_000)
                                            return nil
                                        }
                                        let first = await group.next() ?? nil
                                        group.cancelAll()
                                        return first
                                    }
                                }
                                if let info {
                                    streamInfo = info
                                    streamIsClean = true
                                    uncutStatus = .confirmedUncut
                                } else {
                                    uncutStatus = .uncutUnavailable
                                }
                            } catch {
                                uncutStatus = .uncutUnavailable
                            }
                        } else {
                            uncutStatus = .censoredBySetting
                        }
                    }
                    guard trackLoadGeneration == myGen else {
                        if let sid = streamInfo?.streamId, sid > 0 {
                            Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
                        }
                        return
                    }
                    if streamInfo == nil, let prewarmed = prewarmedStreams.removeValue(forKey: track.id) {
                        streamInfo = prewarmed
                    }
                    if streamInfo == nil {
                        do {
                            let info = try await Task.detached(priority: .userInitiated) {
                                try core.startProgressiveStream(trackId: track.id)
                            }.value
                            streamInfo = info
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastRetryCount = Int(info.retriesCount)
                        } catch {
                            progressiveFallbackReason = error.localizedDescription
                        }
                    }
                    guard trackLoadGeneration == myGen else {
                        if let sid = streamInfo?.streamId, sid > 0 {
                            Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
                        }
                        return
                    }
                    if let info = streamInfo {
                        if let hitPath = info.cachedPath, info.rawPtr == 0 {
                            localPath = hitPath
                            netMode = streamIsClean ? "cached_uncut" : "cached"
                            netHost = info.endpointHost
                            netCacheHit = true
                            cacheResolvedPath(hitPath, isClean: streamIsClean, for: track.id)
                        } else if info.rawPtr != 0, currentTrack?.id == track.id {
                            let prepStartTs = CFAbsoluteTimeGetCurrent()
                            let sid = info.streamId
                            do {
                                try audioEngine.playProgressiveStream(
                                    streamInfo: info,
                                    durationSec: Double(track.durationSec),
                                    normalizationGain: 1.0,
                                    crossfadeSec: useCrossfade ? crossfadeSec : 0
                                )
                            } catch {
                                Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
                                throw error
                            }
                            let audioPrepElapsedMs = (CFAbsoluteTimeGetCurrent() - prepStartTs) * 1000.0
                            let skipToAudioElapsedMs = (CFAbsoluteTimeGetCurrent() - resolveStartTs) * 1000.0
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.preparedDeckMissCount += 1
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastAudioPrepMs = audioPrepElapsedMs
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastSkipToAudioMs = skipToAudioElapsedMs
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastDownloadMs = 0.0
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastWaitReason = "progressive_stream"

                            var nd = PerformanceCoordinator.shared.networkDiagnostics
                            nd.lastEndpointHost = info.endpointHost
                            nd.lastTrackMode = streamIsClean ? "progressive_uncut" : "progressive_stream"
                            nd.lastTapToRustMs = tapToRustMs
                            nd.lastUncutResolveMs = uncutMs
                            nd.lastUrlResolveMs = info.urlResolveMs
                            nd.lastHttpTtfbMs = info.httpTtfbMs
                            nd.lastDownloadMs = 0
                            nd.lastAudioPrepMs = audioPrepElapsedMs
                            nd.lastTimeToFirstAudioMs = skipToAudioElapsedMs
                            nd.cacheMisses += 1
                            PerformanceCoordinator.shared.networkDiagnostics = nd

                            var ps = ProgressiveStreamDiagnosticsSnapshot()
                            ps.playbackPath = "AVAudioSourceNode (live)"
                            ps.initialBufferMs = info.initialBufferMs
                            ps.actualTtfaMs = skipToAudioElapsedMs
                            ps.bufferFillMs = info.initialBufferMs
                            ps.underrunCount = 0
                            ps.renderedFrames = 0
                            ps.cacheCompleted = false
                            PerformanceCoordinator.shared.progressiveStreamDiagnostics = ps

                            let launchType: String = {
                                if streamIsClean { return "uncut" }
                                if track.id.contains("-") { return "ugc" }
                                return info.isLossless ? "cold_flac" : "cold_mp3"
                            }()
                            let slowReason: String? = {
                                guard skipToAudioElapsedMs > 1200 else { return nil }
                                if info.httpTtfbMs > 600 { return "ttfb_slow" }
                                if info.probeMs > 400 { return "probe_slow" }
                                if info.urlResolveMs > 500 { return "url_resolve_slow" }
                                return "buffer_wait"
                            }()
                            PerformanceCoordinator.shared.recordLaunch(TrackLaunchRecord(
                                id: UUID(),
                                timestamp: Date(),
                                launchType: launchType,
                                playbackPath: "AVAudioSourceNode (live)",
                                cdnHost: info.endpointHost,
                                codec: info.codecName,
                                cacheHit: false,
                                fallbackReason: nil,
                                tapToStartMs: tapToRustMs,
                                urlResolveMs: info.urlResolveMs,
                                ttfbMs: info.httpTtfbMs,
                                probeMs: info.probeMs,
                                firstPcmMs: info.firstPcmMs,
                                bufferReadyMs: info.bufferReadyMs,
                                firstRenderMs: audioPrepElapsedMs,
                                totalTtfaMs: skipToAudioElapsedMs,
                                competingTasks: competingSnapshot,
                                slowReason: slowReason
                            ))

                            if playbackContext.isWave {
                                PerformanceCoordinator.shared.waveDiagnostics.lastUrlResolveMs = info.urlResolveMs + info.httpTtfbMs
                                PerformanceCoordinator.shared.waveDiagnostics.lastAudioPrepMs = audioPrepElapsedMs
                            }
                            if playbackContext.isWave, isWaveConfirmedActive, queueContext == nil {
                                sendWaveTrackStartedFeedback(core: core, track: track)
                            }
                            isLoadingTrack = false
                            activeAudioBadge = audioEngine.activeAudioDetails?.categoryLabel ?? "Standard"
                            nowPlaying.update(
                                trackId: track.id,
                                generation: myArtGen,
                                title: track.title,
                                artist: track.artist,
                                album: track.album,
                                duration: audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(track.durationSec),
                                elapsed: max(0, startAtOverride ?? 0),
                                isPlaying: true,
                                playbackRate: audioEngine.basePlaybackRate,
                                artwork: currentArtwork,
                                clearArtwork: currentArtwork == nil,
                                isLiked: isLiked(track.id)
                            )
                            if videoshotsEnabled, let videoshotURL = currentVideoshotURL {
                                nowPlaying.updateAnimatedArtwork(
                                    trackId: track.id,
                                    generation: myArtGen,
                                    videoshotURL: videoshotURL,
                                    coverImage: currentArtwork
                                )
                            }
                            preloadNextTrack()
                            triggerSecondaryMetadata()
                            saveState()
                            startProgressiveStreamObserver(
                                streamInfo: info,
                                track: track,
                                isClean: streamIsClean,
                                expectedGen: myGen
                            )
                            return
                        }
                    }
                }

                if localPath == nil, let cleanId {
                    if censorBypassEnabled {
                        if let res = try? await Task.detached(priority: .userInitiated, operation: {
                            try core.resolveAndCacheTrackDetailed(trackId: cleanId)
                        }).value {
                            localPath = res.localPath
                            uncutStatus = .confirmedUncut
                            netMode = res.cacheHit ? "cached_uncut" : "uncut"
                            netHost = res.endpointHost
                            urlMs = res.urlResolveMs
                            ttfbMs = res.httpTtfbMs
                            dlMs = res.downloadMs
                            netRetries = Int(res.retries)
                            netCacheHit = res.cacheHit
                            cacheResolvedPath(res.localPath, isClean: true, for: track.id)
                        } else {
                            uncutStatus = .uncutUnavailable
                        }
                    } else {
                        uncutStatus = .censoredBySetting
                    }
                }

                guard trackLoadGeneration == myGen else { return }
                if localPath == nil {
                    let res = try await Task.detached(priority: .userInitiated) {
                        try core.resolveAndCacheTrackDetailed(trackId: track.id)
                    }.value
                    localPath = res.localPath
                    netMode = res.cacheHit ? "cached" : "network"
                    netHost = res.endpointHost
                    urlMs = res.urlResolveMs
                    ttfbMs = res.httpTtfbMs
                    dlMs = res.downloadMs
                    netRetries = Int(res.retries)
                    netCacheHit = res.cacheHit
                    cacheResolvedPath(res.localPath, isClean: false, for: track.id)
                }
            }

            guard trackLoadGeneration == myGen,
                  let resolvedPath = localPath,
                  currentTrack?.id == track.id else {
                if trackLoadGeneration == myGen { isLoadingTrack = false }
                return
            }
            let url = URL(fileURLWithPath: resolvedPath)
            let downloadElapsedMs = (CFAbsoluteTimeGetCurrent() - resolveStartTs) * 1000.0
            if playbackContext.isWave {
                PerformanceCoordinator.shared.waveDiagnostics.lastUrlResolveMs = downloadElapsedMs
            }
            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastDownloadMs = waitReason == "cache_hit" ? 0.0 : downloadElapsedMs
            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastWaitReason = waitReason
            let prepStartTs = CFAbsoluteTimeGetCurrent()

            var startAtSec: Double = startAtOverride ?? 0
            var fadeSec: Double = useCrossfade ? crossfadeSec : 0
            var tempoRate: Float = 1.0
            var outgoingRampRate: Float = 1.0
            var volumeCurve: TransitionVolumeCurve = .smooth
            var eqMode: TransitionEqMode = .centerBassSwap
            var effectMode: TransitionEffectMode = .none

            let curIsClean = (uncutStatus == .confirmedUncut)
            let curEffKey = effectiveAnalysisKey(for: track.id, isClean: curIsClean)
            let prevEffKey = prevTrackId.map { effectiveAnalysisKey(for: $0) }
            if useCrossfade,
               let prevTrackId,
               let customRule = TransitionStore.shared.rule(contextId: currentContextName, from: prevTrackId, to: track.id) {
                let nextAnalysis = await TrackAnalyzer.shared.cached(track.id, effectiveKey: curEffKey)
                guard trackLoadGeneration == myGen else { return }
                let bpm = nextAnalysis?.bpm ?? currentBpm ?? 120
                if currentTrack?.id == track.id {
                    currentBpm = nextAnalysis?.detectedBpm
                }
                fadeSec = customRule.durationSec(bpm: bpm)
                startAtSec = max(0, customRule.inShiftSec)
                volumeCurve = customRule.volumeCurve
                eqMode = customRule.eqMode
                effectMode = customRule.effectMode
                if customRule.effectiveBpmMode != .off,
                   let nextAnalysis,
                   let prevAnalysis = await TrackAnalyzer.shared.cached(prevTrackId, effectiveKey: prevEffKey) {
                    let ratio = TransitionRule.computeBeatmatchRatio(fromBpm: prevAnalysis.bpm, toBpm: nextAnalysis.bpm)
                    tempoRate = ratio
                    if customRule.effectiveBpmMode == .ramp {
                        outgoingRampRate = 1.0 + (1.0 / ratio - 1.0) * 0.45
                    }
                }
            } else if useCrossfade && smartAutoMixEnabled {
                let nextAnalysis = await TrackAnalyzer.shared.cached(track.id, effectiveKey: curEffKey)
                guard trackLoadGeneration == myGen else { return }
                if currentTrack?.id == track.id {
                    currentBpm = nextAnalysis?.detectedBpm
                }
                if let nextAnalysis {
                    startAtSec = nextAnalysis.headCueSec
                    if let prevTrackId,
                       let prevAnalysis = await TrackAnalyzer.shared.cached(prevTrackId, effectiveKey: prevEffKey) {
                        let vocalClash = prevAnalysis.tailVocal + nextAnalysis.headVocal
                        if vocalClash > 0.95 {
                            fadeSec = min(fadeSec, 2.5)
                        } else if vocalClash < 0.45 {
                            fadeSec = max(fadeSec, 5.5)
                        }
                        tempoRate = TransitionRule.computeBeatmatchRatio(fromBpm: prevAnalysis.bpm, toBpm: nextAnalysis.bpm)
                    }
                }
            }

            let normGain = await resolveCachedNormalizationGain(for: track.id, effectiveKey: curEffKey)

            var preopenedFile: AVAudioFile? = nil
            var preopenedDetails: AudioStreamDetails? = nil
            if audioEngine.preparedDeckURL != url {
                let opened = await Task.detached(priority: .userInitiated) { () -> (AVAudioFile, AudioStreamDetails)? in
                    guard let f = try? AVAudioFile(forReading: url), f.processingFormat.sampleRate > 0 else { return nil }
                    let dur = Double(f.length) / f.processingFormat.sampleRate
                    let det = AudioStreamDetails.inspect(url: url, file: f, durationSec: dur)
                    return (f, det)
                }.value
                guard trackLoadGeneration == myGen else { return }
                preopenedFile = opened?.0
                preopenedDetails = opened?.1
            }

            try audioEngine.playLocalFile(
                url: url,
                startAtSec: startAtSec,
                normalizationGain: normGain,
                crossfadeSec: fadeSec,
                bassSwap: smartAutoMixEnabled || effectMode != .none || eqMode != .none,
                tempoMatchRate: tempoRate,
                outgoingRampRate: outgoingRampRate,
                volumeCurve: volumeCurve,
                eqMode: eqMode,
                effectMode: effectMode,
                preopenedFile: preopenedFile,
                preopenedDetails: preopenedDetails
            )
            let audioPrepElapsedMs = (CFAbsoluteTimeGetCurrent() - prepStartTs) * 1000.0
            let skipToAudioElapsedMs = (CFAbsoluteTimeGetCurrent() - resolveStartTs) * 1000.0
            if audioEngine.lastPlayWasPreparedDeckHit {
                PerformanceCoordinator.shared.smartPreloadDiagnostics.preparedDeckHitCount += 1
            } else {
                PerformanceCoordinator.shared.smartPreloadDiagnostics.preparedDeckMissCount += 1
            }
            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastAudioPrepMs = audioPrepElapsedMs
            PerformanceCoordinator.shared.smartPreloadDiagnostics.lastSkipToAudioMs = skipToAudioElapsedMs
            var nd = PerformanceCoordinator.shared.networkDiagnostics
            nd.lastEndpointHost = netHost
            nd.lastTrackMode = netMode
            nd.lastTapToRustMs = tapToRustMs
            nd.lastUncutResolveMs = uncutMs
            nd.lastUrlResolveMs = urlMs
            nd.lastHttpTtfbMs = ttfbMs
            nd.lastDownloadMs = dlMs
            nd.lastAudioPrepMs = audioPrepElapsedMs
            nd.lastTimeToFirstAudioMs = skipToAudioElapsedMs
            nd.retriesCount += netRetries
            if netCacheHit { nd.cacheHits += 1 } else { nd.cacheMisses += 1 }
            PerformanceCoordinator.shared.networkDiagnostics = nd
            var ps = PerformanceCoordinator.shared.progressiveStreamDiagnostics
            ps.playbackPath = "AVAudioFile (\(waitReason))"
            ps.initialBufferMs = 0
            ps.actualTtfaMs = skipToAudioElapsedMs
            ps.bufferFillMs = 0
            ps.underrunCount = 0
            ps.renderedFrames = 0
            ps.cacheCompleted = true
            PerformanceCoordinator.shared.progressiveStreamDiagnostics = ps

            let launchType: String = {
                if waitReason == "in_flight_preload" { return "preloaded" }
                if netCacheHit || waitReason == "cache_hit" || waitReason == "offline" { return "cached" }
                if uncutStatus == .confirmedUncut { return "uncut" }
                if track.id.contains("-") { return "ugc" }
                return audioEngine.activeAudioDetails?.isLossless == true ? "cold_flac" : "cold_mp3"
            }()
            let slowReason: String? = {
                guard skipToAudioElapsedMs > 1200 else { return nil }
                if let progressiveFallbackReason { return "fallback:\(progressiveFallbackReason)" }
                if ttfbMs > 600 { return "ttfb_slow" }
                if dlMs > 700 { return "full_download" }
                return "prep_wait"
            }()
            PerformanceCoordinator.shared.recordLaunch(TrackLaunchRecord(
                id: UUID(),
                timestamp: Date(),
                launchType: launchType,
                playbackPath: "AVAudioFile (\(waitReason))",
                cdnHost: netHost,
                codec: audioEngine.activeAudioDetails?.codec ?? "Audio",
                cacheHit: netCacheHit || waitReason == "cache_hit" || waitReason == "offline",
                fallbackReason: progressiveFallbackReason,
                tapToStartMs: tapToRustMs,
                urlResolveMs: urlMs,
                ttfbMs: ttfbMs,
                probeMs: 0,
                firstPcmMs: 0,
                bufferReadyMs: dlMs,
                firstRenderMs: audioPrepElapsedMs,
                totalTtfaMs: skipToAudioElapsedMs,
                competingTasks: competingSnapshot,
                slowReason: slowReason
            ))
            if playbackContext.isWave {
                PerformanceCoordinator.shared.waveDiagnostics.lastAudioPrepMs = audioPrepElapsedMs
            }
            if playbackContext.isWave, isWaveConfirmedActive, queueContext == nil {
                sendWaveTrackStartedFeedback(core: core, track: track)
            }
            isLoadingTrack = false

            if currentBpm == nil {
                let tid = track.id
                analysisTask?.cancel()
                autoMixPrepTask?.cancel()
                analysisTask = Task { [weak self] in
                    let analysis = await TrackAnalyzer.shared.analyze(trackId: tid, effectiveKey: curEffKey, fileURL: url, priorityTrack: true)
                    guard !Task.isCancelled else { return }
                    if self?.currentTrack?.id == tid {
                        self?.currentBpm = analysis?.detectedBpm
                        self?.scheduleShadowTransitionPlanIfPossible()
                    }
                }
            }

            if let details = audioEngine.activeAudioDetails {
                activeAudioBadge = details.categoryLabel
            } else if resolvedPath.hasSuffix(".flac") {
                activeAudioBadge = "Lossless"
            } else if resolvedPath.hasSuffix(".m4a") {
                activeAudioBadge = "Standard"
            } else {
                activeAudioBadge = "High Quality"
            }

            nowPlaying.update(
                trackId: track.id,
                generation: myArtGen,
                title: track.title,
                artist: track.artist,
                album: track.album,
                duration: audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(track.durationSec),
                elapsed: max(0, startAtOverride ?? 0),
                isPlaying: true,
                playbackRate: audioEngine.basePlaybackRate,
                artwork: currentArtwork,
                clearArtwork: currentArtwork == nil,
                isLiked: isLiked(track.id)
            )
            if videoshotsEnabled, let videoshotURL = currentVideoshotURL {
                nowPlaying.updateAnimatedArtwork(
                    trackId: track.id,
                    generation: myArtGen,
                    videoshotURL: videoshotURL,
                    coverImage: currentArtwork
                )
            }

            preloadNextTrack()
            triggerSecondaryMetadata()
            saveState()
        } catch {
            guard trackLoadGeneration == myGen else { return }
            PerformanceCoordinator.shared.recordEvent(category: "PlayTrackErr", message: "id=\(track.id) err=\(error.localizedDescription)")
            triggerSecondaryMetadata()
            isLoadingTrack = false
            if !Task.isCancelled,
               Self.isPermanentTrackUnavailabilityError(error) {
                pruneUnavailableFromQueue(markTrackId: track.id)
                if let idx = resolvedCurrentQueueIndex, idx + 1 < queue.count {
                    await playNext(finished: false, useCrossfade: false, skipRotorFeedback: true)
                    return
                }
            }
            self.errorMessage = error.localizedDescription
        }
    }

    func playNext(finished: Bool = false, useCrossfade: Bool = false, skipRotorFeedback: Bool = false) async {
        let prevTrack = currentTrack
        let prevPlayed = audioEngine.currentTimeSec
        let prevCtx = playbackContext.apiContext
        PerformanceCoordinator.shared.recordEvent(category: "PlayNext", message: "enter fin=\(finished) xf=\(useCrossfade) cur=\(prevTrack?.id ?? "nil") q=\(queue.count) idx=\(currentQueueIndex ?? -1) rep=\(repeatMode.rawValue)")

        if prevTrack != nil, prevPlayed > 1.0 {
            #if DEBUG
            if !isQASessionActive {
                totalListeningSeconds += min(prevPlayed, 3600.0)
                UserDefaults.standard.set(totalListeningSeconds, forKey: "flowly_listening_seconds")
            }
            #else
            totalListeningSeconds += min(prevPlayed, 3600.0)
            UserDefaults.standard.set(totalListeningSeconds, forKey: "flowly_listening_seconds")
            #endif
        }

        if !finished {
            recordSkipAndUpdateFrequentMode()
        }
        if !finished && prevCtx.isWave {
            recentWaveSkipTimestamps.append(CFAbsoluteTimeGetCurrent())
            if recentWaveSkipTimestamps.count > 12 {
                recentWaveSkipTimestamps.removeFirst(recentWaveSkipTimestamps.count - 12)
            }
        }

        if repeatMode == .one, finished, let currentTrack {
            await playTrack(currentTrack, useCrossfade: useCrossfade, targetQueueIndex: resolvedCurrentQueueIndex, isTimelineNavigation: true)
            reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx, skipRotorQueue: skipRotorFeedback)
            return
        }

        pruneUnavailableFromQueue()
        guard let idx = resolvedCurrentQueueIndex else {
            if playbackContext.isWave {
                await continueWave(prevTrack: prevTrack, prevPlayed: prevPlayed, finished: finished, skipRotorFeedback: skipRotorFeedback)
                reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx, skipRotorQueue: true)
            } else {
                reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx)
            }
            return
        }
        let nextIdx = idx + 1
        if nextIdx < queue.count {
            let upcomingTrack = queue[nextIdx]
            if prevCtx.isWave, !skipRotorFeedback, let prevTrack, let core {
                if core.waveQueueFeedback(
                    kind: finished ? "trackFinished" : "skip",
                    trackId: prevTrack.id,
                    playedSec: prevPlayed
                ) {
                    PerformanceCoordinator.shared.waveDiagnostics.feedbackQueuedCount += 1
                }
            }
            if playbackContext.isWave {
                PerformanceCoordinator.shared.waveDiagnostics.prefetchHitCount += 1
                // Start adaptive replenishment BEFORE awaiting audio download of upcomingTrack.
                ensureWavePrefetchIfNeeded(nextIdx: nextIdx, upcomingTrackId: upcomingTrack.id)
            }
            await playTrack(upcomingTrack, useCrossfade: useCrossfade, targetQueueIndex: nextIdx, isTimelineNavigation: true)
            reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx, skipRotorQueue: prevCtx.isWave || skipRotorFeedback)
        } else if playbackContext.isWave {
            await continueWave(prevTrack: prevTrack, prevPlayed: prevPlayed, finished: finished, skipRotorFeedback: skipRotorFeedback)
            reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx, skipRotorQueue: true)
        } else if repeatMode == .all, let first = queue.first {
            await playTrack(first, useCrossfade: useCrossfade, targetQueueIndex: 0, isTimelineNavigation: true)
            reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx)
        } else {
            if audioEngine.isPlaying {
                audioEngine.togglePlayPause()
            } else {
                syncNowPlayingPlaybackState(isPlaying: false)
            }
            saveState()
            reportPlayInBackground(track: prevTrack, playedSec: prevPlayed, finished: finished, apiContext: prevCtx)
        }
    }

    private func reportPlayInBackground(
        track: FfiTrack?,
        playedSec: Double,
        finished: Bool,
        apiContext: (context: String, item: String, isWave: Bool)? = nil,
        skipRotorQueue: Bool = false
    ) {
        guard let core, let track else { return }
        let ctx = apiContext ?? playbackContext.apiContext
        let sendRotorFeedback = ctx.isWave && !skipRotorQueue
        let trackDurSec = track.durationSec > 0 ? Double(track.durationSec) : nil
        let gen = rustWaveGeneration
        Task.detached(priority: .background) { [weak self] in
            let res = core.reportPlayDetailed(
                trackId: track.id,
                playedSec: playedSec,
                trackDurationSec: trackDurSec,
                finished: finished,
                context: ctx.context,
                contextItem: ctx.item,
                isWave: sendRotorFeedback
            )
            await MainActor.run {
                var diag = PerformanceCoordinator.shared.waveDiagnostics
                diag.lastPlaysHttpStatus = Int(res.playsStatus)
                if res.playsOk {
                    diag.playsSentCount += 1
                } else {
                    diag.playsFailedCount += 1
                }
                PerformanceCoordinator.shared.waveDiagnostics = diag
                self?.recordWaveEvent(
                    kind: finished ? "play_finished" : "play_skip",
                    endpoint: "/plays",
                    httpStatus: res.playsStatus > 0 ? res.playsStatus : nil,
                    generation: gen,
                    track: track,
                    details: res.playsError ?? "played=\(Int(playedSec))s finished=\(finished)"
                )
            }
        }
    }

    func playPrevious() async {
        recordSkipAndUpdateFrequentMode()
        if audioEngine.currentTimeSec > 3 {
            audioEngine.seek(to: 0)
            return
        }
        if let idx = resolvedCurrentQueueIndex, idx > 0 {
            let prevIdx = idx - 1
            let prevTrack = queue[prevIdx]
            await playTrack(prevTrack, targetQueueIndex: prevIdx, isTimelineNavigation: true)
            return
        }
        if !history.isEmpty {
            let prev = history.removeLast()
            await playTrack(prev, isTimelineNavigation: true)
        } else {
            audioEngine.seek(to: 0)
        }
    }

    func setPlaybackActive(_ shouldPlay: Bool) {
        if currentTrack == nil {
            if shouldPlay, isAuthorized, !isLoadingWave {
                Task { await startWave(seed: selectedWaveSeed) }
            }
            return
        }
        if !audioEngine.hasLoadedAudio, let track = currentTrack {
            if shouldPlay {
                let resumeSec = audioEngine.currentTimeSec > 1 ? audioEngine.currentTimeSec : 0
                Task { await playTrack(track, startAtOverride: resumeSec) }
            }
            return
        }
        let action: RemotePlaybackAction = shouldPlay ? .play : .pause
        guard let target = NowPlayingStateCoordinator.targetPlayingState(for: action, currentlyPlaying: audioEngine.isPlaying) else {
            syncNowPlayingPlaybackState(isPlaying: audioEngine.isPlaying)
            return
        }
        audioEngine.setPlaying(target)
        if playbackContext.isWave {
            userManuallyPausedWave = !audioEngine.isPlaying
            if userManuallyPausedWave {
                pendingWavePlayIntent = false
            }
        }
        saveState()
        syncNowPlayingPlaybackState(isPlaying: audioEngine.isPlaying)
    }

    func syncNowPlayingPlaybackState(isPlaying: Bool) {
        guard let track = currentTrack else { return }
        let liveElapsed = audioEngine.liveCurrentTimeSec()
        let dur = audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(track.durationSec)
        nowPlaying.updatePlaybackState(
            trackId: track.id,
            generation: artworkGeneration,
            title: track.title,
            artist: track.artist,
            album: track.album,
            duration: dur,
            elapsed: liveElapsed,
            isPlaying: isPlaying,
            playbackRate: audioEngine.basePlaybackRate,
            isLiked: isLiked(track.id)
        )
    }

    func togglePlayPause() {
        if currentTrack == nil {
            if isAuthorized && !isLoadingWave {
                Task { await startWave(seed: selectedWaveSeed) }
            }
            return
        }
        if !audioEngine.hasLoadedAudio, let track = currentTrack {
            let resumeSec = audioEngine.currentTimeSec > 1 ? audioEngine.currentTimeSec : 0
            Task { await playTrack(track, startAtOverride: resumeSec) }
            return
        }
        audioEngine.togglePlayPause()
        if playbackContext.isWave {
            userManuallyPausedWave = !audioEngine.isPlaying
            if userManuallyPausedWave {
                pendingWavePlayIntent = false
            }
        }
        saveState()
        syncNowPlayingPlaybackState(isPlaying: audioEngine.isPlaying)
    }

    func handleScenePhaseDidEnterBackground() {
        lastBackgroundAt = Date()
        saveState()
    }

    func handleScenePhaseDidBecomeActive() {
        let idleSec = lastBackgroundAt.map { max(0, Date().timeIntervalSince($0)) } ?? 0
        lastBackgroundAt = nil
        guard idleSec >= 60, let core else { return }

        let activeId = currentTrack?.id
        for (pid, pTask) in activePreloadTasks where pid != activeId {
            pTask.cancel()
        }
        Task.detached(priority: .userInitiated) { [weak self] in
            await TrackAnalyzer.shared.cancelBackgroundAnalysis(except: activeId)
            let res = core.prepareNetworkForResume(idleSecs: UInt64(idleSec), networkChanged: false)
            await MainActor.run {
                guard let self else { return }
                var rd = PerformanceCoordinator.shared.resumeDiagnostics
                rd.lastIdleDurationSec = idleSec
                rd.lastReconnectReason = res.reason
                if res.didRefresh {
                    rd.staleConnectionRecoveries += 1
                }
                rd.lastTimeToReadyMs = res.timeToReadyMs
                rd.lastResumeAt = ISO8601DateFormatter().string(from: Date())
                PerformanceCoordinator.shared.resumeDiagnostics = rd
                PerformanceCoordinator.shared.recordEvent(
                    category: "Resume",
                    message: String(format: "idle=%.0fs reason=%@ ready=%.1fms", idleSec, res.reason, res.timeToReadyMs)
                )
                if self.authState == .offlineAuthenticated,
                   let tok = KeychainHelper.load(key: Self.tokenKey),
                   !tok.isEmpty {
                    Task { await self.verifyAndSignIn(token: tok, isBackgroundValidation: true) }
                } else {
                    if self.isAuthorized {
                        Task { await self.syncLikesAndDislikesFromServer(forceFresh: true) }
                    }
                    if self.currentTrack != nil {
                        self.preloadNextTrack()
                    }
                }
            }
        }
    }

    private func startNetworkMonitor() {
        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { [weak self] path in
            let satisfied = path.status == .satisfied
            let interfaceKind: String = if path.usesInterfaceType(.wifi) {
                "wifi"
            } else if path.usesInterfaceType(.cellular) {
                "cellular"
            } else if path.usesInterfaceType(.wiredEthernet) {
                "wired"
            } else {
                "other"
            }
            let interfaceNames = path.availableInterfaces.map { "\($0.name):\($0.type)" }
            let gateways = path.gateways.map(\.debugDescription)
            let signature = NetworkRouteSignature(
                isSatisfied: satisfied,
                interfaceKind: interfaceKind,
                interfaceNames: interfaceNames,
                gateways: gateways,
                isExpensive: path.isExpensive,
                isConstrained: path.isConstrained
            )
            Task { @MainActor [weak self] in
                guard let self else { return }
                let recovered = !self.wasNetworkSatisfied && satisfied
                let interfaceChanged = satisfied
                    && self.lastNetworkInterfaceKind != nil
                    && self.lastNetworkInterfaceKind != interfaceKind
                self.wasNetworkSatisfied = satisfied
                if satisfied {
                    self.lastNetworkInterfaceKind = interfaceKind
                }

                guard self.networkRouteTracker.evaluate(signature) else { return }
                self.networkRouteDebounceTask?.cancel()
                self.networkRecoveryGeneration &+= 1
                let recoveryGen = self.networkRecoveryGeneration

                self.networkRouteDebounceTask = Task { @MainActor [weak self] in
                    // Coalesce rapid VPN handshake / Wi-Fi<->LTE flaps (180ms)
                    try? await Task.sleep(for: .milliseconds(180))
                    guard !Task.isCancelled,
                          let self,
                          self.networkRecoveryGeneration == recoveryGen else { return }

                    let routeReason = interfaceChanged && !recovered
                        ? "interface_\(interfaceKind)"
                        : (recovered ? "network_recovered" : "route_changed_\(interfaceKind)")

                    // Cancel hung non-active preload/analysis tasks without touching active playback, queue, or auth
                    let activeId = self.currentTrack?.id
                    for (pid, pTask) in self.activePreloadTasks where pid != activeId {
                        pTask.cancel()
                    }
                    if let core = self.core {
                        let res = await Task.detached(priority: .userInitiated) {
                            await TrackAnalyzer.shared.cancelBackgroundAnalysis(except: activeId)
                            return core.prepareNetworkForResume(idleSecs: 0, networkChanged: true)
                        }.value
                        guard !Task.isCancelled, self.networkRecoveryGeneration == recoveryGen else { return }
                        var rd = PerformanceCoordinator.shared.resumeDiagnostics
                        rd.lastReconnectReason = routeReason
                        if res.didRefresh {
                            rd.staleConnectionRecoveries += 1
                        }
                        rd.lastTimeToReadyMs = res.timeToReadyMs
                        rd.lastResumeAt = ISO8601DateFormatter().string(from: Date())
                        PerformanceCoordinator.shared.resumeDiagnostics = rd
                        PerformanceCoordinator.shared.recordEvent(
                            category: "NetRoute",
                            message: String(format: "reason=%@ ready=%.1fms ifaces=%d", routeReason, res.timeToReadyMs, signature.interfaceNames.count)
                        )
                    }
                    if self.authState == .offlineAuthenticated,
                       let tok = KeychainHelper.load(key: Self.tokenKey),
                       !tok.isEmpty {
                        Task { await self.verifyAndSignIn(token: tok, isBackgroundValidation: true) }
                    }
                    if self.pendingWavePlayIntent && !self.userManuallyPausedWave && self.playbackContext.isWave && !self.isLoadingWave {
                        self.pendingWavePlayIntent = false
                        Task { await self.continueWave(prevTrack: self.currentTrack, prevPlayed: 0, finished: true, skipRotorFeedback: true) }
                    } else if self.currentTrack != nil {
                        self.preloadNextTrack()
                    }
                    if self.isAuthorized && self.isLibraryPartialFromCache {
                        Task { await self.loadLibrary() }
                    }
                }
            }
        }
        monitor.start(queue: DispatchQueue(label: "flowly.network.monitor", qos: .utility))
        self.networkMonitor = monitor
    }

    func seek(to seconds: Double) {
        let isCurrentlyMixing = (audioEngine.transitionState == .mixing)
        let nextTrackId: String? = {
            guard let cur = currentTrack,
                  let idx = queue.firstIndex(where: { $0.id == cur.id }),
                  idx + 1 < queue.count else { return nil }
            return queue[idx + 1].id
        }()
        let needsReplan = AutoMixTransitionCoordinator.shouldReplanAfterSeek(
            seekToSec: seconds,
            existingCueOutStartSec: activeTransitionCue?.outStartSourceSec,
            existingIncomingTrackId: activeTransitionCue?.incomingTrackId,
            nextTrackId: nextTrackId,
            isCurrentlyMixing: isCurrentlyMixing
        )

        if needsReplan {
            cancelTransitionPreRender()
        }
        audioEngine.seek(to: seconds)
        autoMixCoordinator.resetForTrackSwitch(newTrackLoadGeneration: trackLoadGeneration, reason: "seek")
        if needsReplan {
            let reason = isCurrentlyMixing
                ? "seek_during_active_mixing"
                : (activeTransitionCue == nil ? "no_existing_cue" : "seek_past_cue_or_next_changed")
            PerformanceCoordinator.shared.recordEvent(
                category: "AutoMixPlan",
                message: String(format: "Replan after seek (pos=%.1fs, reason=%@)", seconds, reason)
            )
            activeTransitionCue = nil
            shadowPlanUpgradedKey = nil
            trackStartedAtMonotonic = CACurrentMediaTime()
            PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
            scheduleShadowTransitionPlanIfPossible()
            preloadNextTrack()
        } else {
            preloadNextTrack()
        }
        if let track = currentTrack {
            nowPlaying.update(
                trackId: track.id,
                generation: artworkGeneration,
                title: track.title,
                artist: track.artist,
                album: track.album,
                duration: audioEngine.durationSec,
                elapsed: seconds,
                isPlaying: audioEngine.isPlaying,
                playbackRate: audioEngine.basePlaybackRate,
                artwork: currentArtwork,
                isLiked: isLiked(track.id)
            )
        }
    }

    static func canonicalTrackId(_ id: String) -> String {
        let raw = id.hasPrefix("ym:") ? String(id.dropFirst(3)) : id
        if let colonIdx = raw.firstIndex(of: ":") {
            let left = raw[..<colonIdx]
            let right = raw[raw.index(after: colonIdx)...]
            if !left.isEmpty && !right.isEmpty
                && left.allSatisfy({ $0.isASCII && $0.isNumber })
                && right.allSatisfy({ $0.isASCII && $0.isNumber }) {
                return "ym:\(left)"
            }
        }
        return "ym:\(raw)"
    }

    func isLiked(_ trackId: String) -> Bool {
        likedTrackIds.contains(trackId) || likedTrackIds.contains(Self.canonicalTrackId(trackId))
    }

    func isDisliked(_ trackId: String) -> Bool {
        dislikedTrackIds.contains(trackId) || dislikedTrackIds.contains(Self.canonicalTrackId(trackId))
    }

    func syncLikesAndDislikesFromServer(forceFresh: Bool = false) async {
        guard let core, isAuthorized else { return }
        let myAuthGen = authGeneration
        let likedResult = await Task.detached(priority: .utility) {
            forceFresh ? (try? core.fetchLikedTrackIdsFresh()) : (try? core.fetchLikedTrackIds())
        }.value
        let dislikedResult = await Task.detached(priority: .utility) {
            try? core.fetchDislikedTrackIds()
        }.value
        let cacheAge = await Task.detached(priority: .utility) {
            core.likedCacheAgeSecs()
        }.value

        guard authGeneration == myAuthGen else { return }
        if let ids = likedResult {
            let canonicalSet = Set(ids.map(Self.canonicalTrackId))
            self.orderedLikedTrackIds = ids
            self.likedTrackIds = canonicalSet
            self.totalLikedCount = max(self.likedTracks.count, ids.count)
            if let cur = currentTrack {
                let liked = isLiked(cur.id)
                self.isCurrentLiked = liked
                nowPlaying.updateLikeStatus(liked)
            }
            PerformanceCoordinator.shared.waveDiagnostics.likeStateSource = forceFresh ? "yandex_likes_fresh" : "yandex_likes_cache"
        }
        if let age = cacheAge {
            PerformanceCoordinator.shared.waveDiagnostics.favoritesCacheAgeSec = Int(age)
        }
        if let dIds = dislikedResult {
            let dSet = Set(dIds.map(Self.canonicalTrackId))
            self.dislikedTrackIds = dSet
            if let cur = currentTrack {
                self.queue.removeAll { $0.id != cur.id && dSet.contains(Self.canonicalTrackId($0.id)) }
            }
        }
    }

    func toggleLikeCurrent() async {
        guard let track = currentTrack else { return }
        await toggleLike(track: track)
    }

    func toggleLike(track: FfiTrack) async {
        guard let core else { return }
        Haptics.success()
        let myAuthGen = authGeneration
        let canonId = Self.canonicalTrackId(track.id)
        let nextLiked = !isLiked(track.id)
        if nextLiked {
            likedTrackIds.insert(canonId)
            if !likedTracks.contains(where: { Self.canonicalTrackId($0.id) == canonId }) {
                likedTracks.insert(track, at: 0)
                totalLikedCount = max(likedTracks.count, totalLikedCount + 1)
            }
        } else {
            likedTrackIds.remove(track.id)
            likedTrackIds.remove(canonId)
            likedTracks.removeAll { Self.canonicalTrackId($0.id) == canonId }
            totalLikedCount = max(likedTracks.count, max(0, totalLikedCount - 1))
        }
        if currentTrack?.id == track.id {
            isCurrentLiked = nextLiked
            nowPlaying.updateLikeStatus(nextLiked)
        }
        do {
            try await Task.detached {
                try core.setTrackLike(trackId: track.id, liked: nextLiked)
            }.value
        } catch {
            guard authGeneration == myAuthGen else { return }
            // Rollback on failure
            if !nextLiked {
                likedTrackIds.insert(canonId)
                if !likedTracks.contains(where: { Self.canonicalTrackId($0.id) == canonId }) {
                    likedTracks.insert(track, at: 0)
                }
            } else {
                likedTrackIds.remove(track.id)
                likedTrackIds.remove(canonId)
                likedTracks.removeAll { Self.canonicalTrackId($0.id) == canonId }
            }
            if currentTrack?.id == track.id {
                isCurrentLiked = !nextLiked
                nowPlaying.updateLikeStatus(!nextLiked)
            }
        }
    }

    func undislikeTrack(_ track: FfiTrack) async {
        guard let core else { return }
        let myAuthGen = authGeneration
        let canonId = Self.canonicalTrackId(track.id)
        dislikedTrackIds.remove(track.id)
        dislikedTrackIds.remove(canonId)
        do {
            try await Task.detached {
                try core.removeTrackDislike(trackId: track.id)
            }.value
        } catch {
            guard authGeneration == myAuthGen else { return }
            dislikedTrackIds.insert(canonId)
        }
    }

    func dislikeAndSkipCurrent() async {
        guard !isProcessingDislike, let core, let track = currentTrack else { return }
        isProcessingDislike = true
        defer { isProcessingDislike = false }

        let isWave = playbackContext.isWave
        let played = audioEngine.currentTimeSec
        let canonId = Self.canonicalTrackId(track.id)
        dislikedTrackIds.insert(canonId)
        activePreloadTasks[track.id]?.cancel()
        activePreloadTasks.removeValue(forKey: track.id)
        queue.removeAll { $0.id != track.id && Self.canonicalTrackId($0.id) == canonId }
        if isWave {
            if core.waveQueueFeedback(kind: "dislike", trackId: track.id, playedSec: played) {
                PerformanceCoordinator.shared.waveDiagnostics.feedbackQueuedCount += 1
            }
            recordWaveEvent(kind: "track_dislike", endpoint: "/feedback", track: track, details: "played=\(Int(played))s")
        }
        Task.detached {
            try? core.setTrackDislikeWithContext(trackId: track.id, isWave: isWave)
        }
        await playNext(finished: false, skipRotorFeedback: true)
    }

    func toggleCensorBypass() {
        censorBypassEnabled.toggle()
        if let track = currentTrack {
            let pos = audioEngine.currentTimeSec
            Task {
                await playTrack(track)
                seek(to: pos)
            }
        }
    }

    // MARK: - Lyrics & AI

    func loadLyricsForCurrentTrack(forceRefresh: Bool = false) async {
        lyricsTask?.cancel()
        lyricsGeneration &+= 1
        let gen = lyricsGeneration

        guard let core, let track = currentTrack else {
            currentLyricsDocument = nil
            lyricsUserOffsetMs = 0
            isLoadingLyrics = false
            return
        }

        if !forceRefresh, currentLyricsDocument != nil, lyricsTask == nil {
            // Keep existing document if already loaded for this track unless forced
        }

        isLoadingLyrics = true
        let trackId = track.id
        let listener = SwiftLyricsUpgradeListener { [weak self] upgradedTrackId, document in
            Task { @MainActor [weak self] in
                guard let self else { return }
                guard self.lyricsGeneration == gen, self.currentTrack?.id == upgradedTrackId else { return }
                let oldCount = self.currentLyricsDocument?.lines.count
                self.currentLyricsDocument = document
                self.lyricsUserOffsetMs = document.userOffsetMs
                if let oldCount, oldCount != document.lines.count {
                    self.translatedLines = []
                    self.showLyricsTranslation = false
                }
            }
        }

        let task = Task.detached(priority: .userInitiated) { () -> FfiLyricsDocument in
            let options = FfiLyricsFetchOptions(
                preferWordSync: true,
                allowNetwork: true,
                forceRefresh: forceRefresh,
                providerMode: "auto"
            )
            return core.fetchLyricsV2(track: track, options: options, upgradeListener: listener)
        }

        lyricsTask = Task { [weak self] in
            let doc = await task.value
            guard let self else { return }
            guard !Task.isCancelled, self.lyricsGeneration == gen, self.currentTrack?.id == trackId else { return }
            self.currentLyricsDocument = doc
            self.lyricsUserOffsetMs = doc.userOffsetMs
            self.isLoadingLyrics = false
        }

        await lyricsTask?.value
        if self.lyricsGeneration == gen {
            self.isLoadingLyrics = false
        }
    }

    func adjustLyricsOffset(deltaMs: Int32) {
        let clamped = max(-10_000, min(10_000, lyricsUserOffsetMs + deltaMs))
        lyricsUserOffsetMs = clamped
        guard let core, let track = currentTrack else { return }
        Task.detached(priority: .utility) {
            core.setLyricsUserOffsetMs(track: track, offsetMs: clamped)
        }
    }

    func resetLyricsOffset() {
        lyricsUserOffsetMs = 0
        guard let core, let track = currentTrack else { return }
        Task.detached(priority: .utility) {
            core.setLyricsUserOffsetMs(track: track, offsetMs: 0)
        }
    }

    private func checkAi(tracks: [FfiTrack]) async {
        guard let core, !tracks.isEmpty else { return }
        let ids = tracks.map(\.id)
        let results = await Task.detached(priority: .utility) {
            core.checkAiTracks(ids: ids)
        }.value
        for res in results where res.isAi {
            aiTrackIds.insert(res.id)
        }
    }

    // MARK: - EQ

    func applyEqPreset(name: String, bands: [Float]) {
        activeEqPresetName = name
        eqBands = bands
        eqEnabled = (name != "Flat")
        syncEQToEngine()
        updateShuffleDiagnostics()
        saveState()
    }

    func updateEqBand(index: Int, db: Float) {
        guard index >= 0 && index < 10 else { return }
        eqBands[index] = db
        activeEqPresetName = "Custom"
        if !eqEnabled { eqEnabled = true }
        syncEQToEngine()
        updateShuffleDiagnostics()
        saveState()
    }

    private func syncEQToEngine() {
        var effectiveBands = eqBands
        let eqActive = eqEnabled || (dspMasterEnabled && bassBoostEnabled)
        if dspMasterEnabled && bassBoostEnabled {
            effectiveBands[0] = min(effectiveBands[0] + bassBoostDb, 14)
            effectiveBands[1] = min(effectiveBands[1] + bassBoostDb * 0.75, 14)
            effectiveBands[2] = min(effectiveBands[2] + bassBoostDb * 0.4, 14)
        }
        let effPreamp = dspMasterEnabled ? preampDb : 0
        audioEngine.applyEQ(bandsDb: effectiveBands, preampDb: effPreamp, enabled: eqActive)

        let reverbPreset: AVAudioUnitReverbPreset = {
            switch reverbPresetIndex {
            case 0: return .smallRoom
            case 1: return .mediumHall
            case 3: return .cathedral
            default: return .largeHall
            }
        }()
        audioEngine.applyVitrineDSP(
            reverbMix: (dspMasterEnabled && reverbEnabled) ? reverbMix : 0,
            reverbPreset: reverbPreset,
            speedRate: (dspMasterEnabled && speedEnabled) ? speedRate : 1.0,
            pitchCents: (dspMasterEnabled && speedEnabled) ? pitchCents : 0,
            pan: dspMasterEnabled ? stereoPan : 0
        )
    }

    func applyVitrinePreset(_ name: String) {
        dspMasterEnabled = true
        activeDspPresetName = name
        bassBoostEnabled = false
        reverbEnabled = false
        speedEnabled = false
        speedRate = 1.0
        pitchCents = 0
        preampDb = 0
        stereoPan = 0

        switch name {
        case "Slowed + Reverb":
            speedEnabled = true
            speedRate = 0.86
            pitchCents = 0
            reverbEnabled = true
            reverbMix = 26
            reverbPresetIndex = 1
        case "Nightcore":
            speedEnabled = true
            speedRate = 1.18
            pitchCents = 0
        case "Bass boost":
            bassBoostEnabled = true
            bassBoostDb = 8
        case "Concert hall":
            reverbEnabled = true
            reverbMix = 40
            reverbPresetIndex = 2
        case "Vocal clarity":
            applyEqPreset(name: "Vocal", bands: [-2, -1, 0, 1, 3, 4, 3, 2, 1, 0])
        case "Late night":
            applyEqPreset(name: "Late Night", bands: [-6, -5, -3, -1, 0, 0, 0, 0, -1, -2])
            preampDb = 2.0
        case "Warm analog":
            applyEqPreset(name: "Warm", bands: [3, 2, 1, 0, 0, -1, -1, -2, -2, -3])
        default:
            break
        }
        syncEQToEngine()
        updateShuffleDiagnostics()
    }

    func resetVitrineDSP() {
        dspMasterEnabled = false
        activeDspPresetName = nil
        bassBoostEnabled = false
        reverbEnabled = false
        speedEnabled = false
        speedRate = 1.0
        pitchCents = 0
        preampDb = 0
        stereoPan = 0
        applyEqPreset(name: "Flat", bands: Array(repeating: 0, count: 10))
        syncEQToEngine()
        updateShuffleDiagnostics()
    }

    // MARK: - Trends, Search, Library

    func loadTrends(forceRefresh: Bool = false) async {
        guard let core, (forceRefresh || chartTracks.isEmpty) else { return }
        let signpost = StartupTelemetry.beginInterval("ChartSync")
        isLoadingTrends = true
        defer {
            isLoadingTrends = false
            StartupTelemetry.endInterval("ChartSync", signpost)
        }
        do {
            let tracks = try await Task.detached {
                try core.fetchChartTracks()
            }.value
            chartTracks = tracks
            persistHomeSnapshot()
            Task { await checkAi(tracks: tracks) }
        } catch {
            if chartTracks.isEmpty {
                errorMessage = error.localizedDescription
            }
        }
    }

    func search(query: String) async {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        searchGeneration &+= 1
        let gen = searchGeneration
        searchTask?.cancel()

        guard let core, !trimmed.isEmpty else {
            searchResults = []
            isSearching = false
            return
        }
        isSearching = true
        let task = Task.detached(priority: .userInitiated) { () throws -> [FfiTrack] in
            try core.searchTracks(query: trimmed)
        }
        searchTask = task
        do {
            let tracks = try await task.value
            guard self.searchGeneration == gen, !Task.isCancelled else { return }
            searchResults = filterAvailableTracks(tracks)
            isSearching = false
        } catch {
            guard self.searchGeneration == gen, !Task.isCancelled else { return }
            isSearching = false
            errorMessage = error.localizedDescription
        }
    }

    func loadLibrary() async {
        guard let core, isAuthorized else { return }
        librarySyncGeneration &+= 1
        let syncGen = librarySyncGeneration
        let authGen = authGeneration
        let signpost = StartupTelemetry.beginInterval("LibrarySync")
        isLoadingLibrary = true
        defer {
            if self.librarySyncGeneration == syncGen {
                isLoadingLibrary = false
            }
            StartupTelemetry.endInterval("LibrarySync", signpost)
        }
        let idsTask = Task.detached { try? core.fetchLikedTrackIdsFresh() }
        let dislikedTask = Task.detached { try? core.fetchDislikedTrackIds() }
        let likedTask = Task.detached { try? core.fetchLikedTracks() }
        let plsTask = Task.detached { try? core.fetchPlaylists() }

        if let ids = await idsTask.value {
            guard self.authGeneration == authGen, self.librarySyncGeneration == syncGen else { return }
            self.orderedLikedTrackIds = ids
            self.totalLikedCount = max(self.totalLikedCount, ids.count)
            self.likedTrackIds = Set(ids.map(Self.canonicalTrackId))
            if let cur = currentTrack {
                self.isCurrentLiked = self.isLiked(cur.id)
                self.nowPlaying.updateLikeStatus(self.isCurrentLiked)
            }
            PerformanceCoordinator.shared.waveDiagnostics.likeStateSource = "yandex_likes_fresh"
            self.updateShuffleDiagnostics()
            self.persistHomeSnapshot()
        }
        if let dIds = await dislikedTask.value {
            guard self.authGeneration == authGen, self.librarySyncGeneration == syncGen else { return }
            self.dislikedTrackIds = Set(dIds.map(Self.canonicalTrackId))
        }

        let (fetchedLiked, fetchedPlaylists) = await (likedTask.value, plsTask.value)
        guard self.authGeneration == authGen, self.librarySyncGeneration == syncGen else { return }

        if let likedTracks = fetchedLiked {
            self.likedTracks = likedTracks
            self.likedTracksById = Dictionary(uniqueKeysWithValues: likedTracks.map { ($0.id, $0) })
            scheduleDerivedStatsRefresh()
            if self.orderedLikedTrackIds.isEmpty {
                self.orderedLikedTrackIds = likedTracks.map(\.id)
            }
            self.totalLikedCount = max(likedTracks.count, self.orderedLikedTrackIds.count)
            self.isLibraryPartialFromCache = false
            self.likedTrackIds = Set(likedTracks.map(\.id)).union(self.orderedLikedTrackIds)
            if let current = currentTrack {
                self.isCurrentLiked = self.isLiked(current.id)
            }
            // Replace placeholders and merge newly loaded tracks fairly!
            if playbackContext == .likedTracks, !likedTracks.isEmpty {
                for i in self.queue.indices {
                    if let real = self.likedTracksById[self.queue[i].id] {
                        self.queue[i] = real
                    }
                }
                let existingIds = Set(self.queue.map(\.id))
                let newlyLoaded = deduplicatedTracks(likedTracks).filter { !existingIds.contains($0.id) }
                self.unshuffledQueue = deduplicatedTracks(likedTracks)
                if !newlyLoaded.isEmpty {
                    if shuffleEnabled,
                       let current = currentTrack,
                       let curIdx = self.queue.firstIndex(where: { $0.id == current.id }) {
                        let prefix = Array(self.queue[...curIdx])
                        var tail = Array(self.queue[(curIdx + 1)...])
                        tail.append(contentsOf: newlyLoaded)
                        Self.fisherYatesShuffle(&tail)
                        self.queue = prefix + tail
                    } else if shuffleEnabled {
                        var combined = self.queue + newlyLoaded
                        Self.fisherYatesShuffle(&combined)
                        self.queue = combined
                    } else {
                        self.queue.append(contentsOf: newlyLoaded)
                    }
                    if smartMixQueueEnabled {
                        self.evaluateSmartQueueIfNeeded()
                    }
                    self.preloadNextTrack()
                }
            }
            self.updateShuffleDiagnostics()
            let warmIds = likedTracks.map(\.id)
            Task.detached(priority: .utility) {
                _ = await TrackAnalyzer.shared.warmIndexFromCache(core: core, candidateIds: warmIds)
            }
        }
        if let playlists = fetchedPlaylists {
            self.playlists = playlists
        }
        if fetchedLiked != nil || fetchedPlaylists != nil {
            persistHomeSnapshot()
        }
    }

    func playNextInQueue(_ track: FfiTrack) {
        guard isTrackAvailable(track) else { return }
        Haptics.light()
        if currentTrack == nil {
            Task { await playTrack(track, queueContext: [track]) }
            return
        }
        syncQueueEntryIdsIfNeeded()
        queueGeneration &+= 1
        smartQueueTask?.cancel()
        manualPinnedTrackIds.insert(track.id)
        if let idx = resolvedCurrentQueueIndex {
            let insertPos = min(idx + 1, queue.count)
            queue.insert(track, at: insertPos)
            queueEntryIds.insert(UUID().uuidString, at: insertPos)
            if committedFrontierIndex < insertPos {
                committedFrontierIndex = insertPos
            } else {
                committedFrontierIndex += 1
            }
        } else {
            queue.insert(track, at: 0)
            queueEntryIds.insert(UUID().uuidString, at: 0)
            currentQueueIndex = 0
        }
        preloadNextTrack()
        saveState()
    }

    func appendToQueue(_ track: FfiTrack) {
        guard isTrackAvailable(track) else { return }
        Haptics.light()
        if currentTrack == nil {
            Task { await playTrack(track, queueContext: [track]) }
            return
        }
        syncQueueEntryIdsIfNeeded()
        if !queue.contains(where: { $0.id == track.id }) {
            queue.append(track)
            queueEntryIds.append(UUID().uuidString)
            saveState()
        }
    }

    func moveQueue(from source: IndexSet, to destination: Int) {
        syncQueueEntryIdsIfNeeded()
        queueGeneration &+= 1
        smartQueueTask?.cancel()
        queue.move(fromOffsets: source, toOffset: destination)
        queueEntryIds.move(fromOffsets: source, toOffset: destination)
        if let cur = currentTrack, let newIdx = queue.firstIndex(where: { $0.id == cur.id }) {
            currentQueueIndex = newIdx
        }
        preloadNextTrack()
        updateShuffleDiagnostics()
        saveState()
    }

    func removeFromQueue(at offsets: IndexSet) {
        syncQueueEntryIdsIfNeeded()
        queueGeneration &+= 1
        smartQueueTask?.cancel()
        queue.remove(atOffsets: offsets)
        queueEntryIds.remove(atOffsets: offsets)
        if let cur = currentTrack, let newIdx = queue.firstIndex(where: { $0.id == cur.id }) {
            currentQueueIndex = newIdx
            committedFrontierIndex = min(committedFrontierIndex, max(0, queue.count - 1))
        } else {
            currentQueueIndex = nil
            committedFrontierIndex = 0
        }
        preloadNextTrack()
        updateShuffleDiagnostics()
        saveState()
    }

    func appendSimilarToQueue() async {
        guard let core, let seedTrack = currentTrack ?? queue.last, !isAppendingSimilar else { return }
        isAppendingSimilar = true
        defer { isAppendingSimilar = false }
        let existing = Set(queue.map(\.id))
        if let tracks = try? await Task.detached(priority: .userInitiated, operation: {
            try core.similarTracks(trackId: seedTrack.id)
        }).value {
            let fresh = tracks.filter { !existing.contains($0.id) }.prefix(8)
            if !fresh.isEmpty {
                queue.append(contentsOf: fresh)
                saveState()
                Haptics.success()
            }
        }
    }

    // MARK: - Offline Storage

    private var offlineDirectory: URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        var dir = docs.appendingPathComponent("flowly_offline", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? dir.setResourceValues(values)
        return dir
    }

    /// Validates a relative offline filename and prevents path traversal.
    private func safeOfflineURL(for relativeOrLegacyPath: String) -> (url: URL, relativeName: String)? {
        let fileName: String
        if relativeOrLegacyPath.hasPrefix("/") {
            fileName = URL(fileURLWithPath: relativeOrLegacyPath).lastPathComponent
        } else {
            fileName = relativeOrLegacyPath
        }
        guard !fileName.isEmpty,
              !fileName.contains("/"),
              !fileName.contains("\\"),
              !fileName.contains(".."),
              fileName != "." else {
            return nil
        }
        let baseStd = offlineDirectory.standardizedFileURL
        let candidate = offlineDirectory.appendingPathComponent(fileName, isDirectory: false).standardizedFileURL
        guard candidate.deletingLastPathComponent().path == baseStd.path else {
            return nil
        }
        return (candidate, fileName)
    }

    private func migrateLegacyOfflinePaths() {
        var updated = offlineTrackPaths
        var changed = false
        for (trackId, stored) in offlineTrackPaths {
            guard stored.hasPrefix("/") else { continue }
            if let resolved = safeOfflineURL(for: stored),
               FileManager.default.fileExists(atPath: resolved.url.path) {
                updated[trackId] = resolved.relativeName
                changed = true
            } else if FileManager.default.fileExists(atPath: stored) {
                // Legacy path exists outside expected container; keep until moved/removed.
                continue
            } else {
                updated.removeValue(forKey: trackId)
                changed = true
            }
        }
        if changed {
            offlineTrackPaths = updated
        }
    }

    func offlineFilePath(for trackId: String) -> String? {
        guard let stored = offlineTrackPaths[trackId] else { return nil }
        if let resolved = safeOfflineURL(for: stored),
           FileManager.default.fileExists(atPath: resolved.url.path) {
            if stored != resolved.relativeName {
                offlineTrackPaths[trackId] = resolved.relativeName
            }
            return resolved.url.path
        }
        if stored.hasPrefix("/"), FileManager.default.fileExists(atPath: stored) {
            return stored
        }
        return nil
    }

    func isDownloadedOffline(_ trackId: String) -> Bool {
        offlineFilePath(for: trackId) != nil
    }

    func removeOfflineTrack(_ trackId: String) {
        if let stored = offlineTrackPaths[trackId] {
            if let resolved = safeOfflineURL(for: stored) {
                try? FileManager.default.removeItem(at: resolved.url)
            } else if stored.hasPrefix("/") {
                try? FileManager.default.removeItem(atPath: stored)
            }
        }
        offlineTrackPaths.removeValue(forKey: trackId)
        scheduleDerivedStatsRefresh()
    }

    func downloadTrackOffline(_ track: FfiTrack) async -> Bool {
        if isDownloadedOffline(track.id) { return true }
        guard let core else { return false }
        let targetId: String
        if censorBypassEnabled,
           let clean = await Task.detached(priority: .utility, operation: { core.resolveCleanTrackId(trackId: track.id) }).value {
            targetId = clean
        } else {
            targetId = track.id
        }
        guard let tempPath = try? await Task.detached(priority: .utility, operation: {
            try core.resolveAndCacheTrack(trackId: targetId)
        }).value else { return false }

        let srcURL = URL(fileURLWithPath: tempPath)
        let ext = srcURL.pathExtension.isEmpty ? "mp3" : srcURL.pathExtension
        let safeId = track.id
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "..", with: "_")
            .replacingOccurrences(of: "\\", with: "_")
        let relativeName = "\(safeId).\(ext)"
        guard let resolved = safeOfflineURL(for: relativeName) else { return false }
        try? FileManager.default.removeItem(at: resolved.url)
        do {
            try FileManager.default.copyItem(at: srcURL, to: resolved.url)
            offlineTrackPaths[track.id] = resolved.relativeName
            return true
        } catch {
            return false
        }
    }

    func offlineAvailability(for tracks: [FfiTrack]) -> OfflineAvailabilityState {
        OfflineAvailabilityState.compute(trackIds: tracks.map(\.id)) { isDownloadedOffline($0) }
    }

    func cancelOfflineDownload() {
        offlineDownloadTask?.cancel()
        offlineDownloadTask = nil
        isDownloadingOffline = false
        offlineDownloadProgress = nil
        offlineDownloadCompletedCount = 0
        offlineDownloadTotalCount = 0
    }

    func downloadTracksOffline(_ tracks: [FfiTrack]) async {
        guard !isDownloadingOffline, !tracks.isEmpty else { return }
        isDownloadingOffline = true
        let pending = tracks.filter { !isDownloadedOffline($0.id) }
        if pending.isEmpty {
            isDownloadingOffline = false
            offlineDownloadProgress = nil
            offlineDownloadCompletedCount = 0
            offlineDownloadTotalCount = 0
            Haptics.success()
            return
        }
        offlineDownloadCompletedCount = 0
        offlineDownloadTotalCount = pending.count
        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            var doneCount = 0
            for track in pending {
                if Task.isCancelled { break }
                self.offlineDownloadCompletedCount = doneCount
                self.offlineDownloadProgress = "\(doneCount) / \(pending.count)"
                _ = await self.downloadTrackOffline(track)
                doneCount += 1
            }
            self.offlineDownloadCompletedCount = doneCount
            self.offlineDownloadProgress = nil
            self.offlineDownloadTotalCount = 0
            self.isDownloadingOffline = false
            self.offlineDownloadTask = nil
            if !Task.isCancelled {
                Haptics.success()
            }
        }
        offlineDownloadTask = task
        await task.value
    }

    func clearQueue() {
        queueGeneration &+= 1
        smartQueueTask?.cancel()
        if let currentTrack {
            queue = [currentTrack]
            rebuildQueueEntryIds(matching: queue)
            currentQueueIndex = 0
            committedFrontierIndex = 0
        } else {
            queue = []
            queueEntryIds = []
            currentQueueIndex = nil
            committedFrontierIndex = 0
        }
        updateShuffleDiagnostics()
        saveState()
    }

    /// Принудительная генерация новой Smart Queue по всей текущей коллекции (кнопка Sparkles).
    /// Работает даже если очередь была очищена до текущего трека или пуста; не затрагивает Rotor.
    func regenerateSmartQueue() async {
        guard !playbackContext.isWave, !isGeneratingSmartQueue else { return }
        isGeneratingSmartQueue = true
        defer { isGeneratingSmartQueue = false }

        // 1. Определяем источник кандидатов из текущей коллекции (не из пустой очереди!)
        var sourcePool: [FfiTrack] = []
        var sourceLabel = "Collection"
        if playbackContext == .likedTracks {
            if orderedLikedTrackIds.isEmpty, let core {
                if let ids = try? await Task.detached(operation: { try core.fetchLikedTrackIds() }).value, !ids.isEmpty {
                    self.orderedLikedTrackIds = ids
                    self.totalLikedCount = max(self.totalLikedCount, ids.count)
                    self.likedTrackIds.formUnion(ids)
                }
            }
            let built = buildFullLikedTracksQueue()
            sourcePool = built.tracks
            sourceLabel = built.source
        } else if !unshuffledQueue.isEmpty {
            sourcePool = deduplicatedTracks(unshuffledQueue)
            sourceLabel = "Context Unshuffled (\(sourcePool.count))"
        } else if !orderedLikedTrackIds.isEmpty || !likedTracks.isEmpty {
            let built = buildFullLikedTracksQueue()
            sourcePool = built.tracks
            sourceLabel = built.source
        }

        // Исключаем текущий трек и уже пройденную историю
        let curIdx = resolvedCurrentQueueIndex
        var excludedIds = Set<String>()
        if let cur = currentTrack {
            excludedIds.insert(cur.id)
        }
        if let curIdx, curIdx > 0 {
            for t in queue[..<curIdx] { excludedIds.insert(t.id) }
        }
        for h in history { excludedIds.insert(h.id) }

        var candidatesPool = deduplicatedTracks(sourcePool).filter { !excludedIds.contains($0.id) }
        if candidatesPool.isEmpty, let core, let seed = currentTrack {
            if let similar = try? await Task.detached(priority: .userInitiated, operation: {
                try core.similarTracks(trackId: seed.id)
            }).value {
                candidatesPool = deduplicatedTracks(similar).filter { !excludedIds.contains($0.id) }
                sourceLabel = "Similar Fallback (\(candidatesPool.count))"
            }
        }
        guard !candidatesPool.isEmpty else { return }

        // 2. Перемешиваем кандидатов по всей коллекции и приоритизируем уже проанализированные треки
        Self.fisherYatesShuffle(&candidatesPool)
        let analyzedIds = Set(UserDefaults.standard.stringArray(forKey: "flowly_analyzed_track_ids") ?? [])
        if !analyzedIds.isEmpty {
            let analyzedCands = candidatesPool.filter { analyzedIds.contains($0.id) }
            let unanalyzedCands = candidatesPool.filter { !analyzedIds.contains($0.id) }
            var interleaved: [FfiTrack] = []
            interleaved.reserveCapacity(candidatesPool.count)
            let frontAnalyzed = Array(analyzedCands.prefix(8))
            interleaved.append(contentsOf: frontAnalyzed)
            interleaved.append(contentsOf: unanalyzedCands)
            if analyzedCands.count > 8 {
                interleaved.append(contentsOf: analyzedCands.dropFirst(8))
            }
            candidatesPool = interleaved
        }

        // 3. Оцениваем музыкальную совместимость с текущим треком (без скачивания/анализа всей медиатеки)
        let orderedFuture: [FfiTrack]
        if let core, let cur = currentTrack {
            let sampleLimit = min(candidatesPool.count, 16)
            let sampleSlice = Array(candidatesPool.prefix(sampleLimit))
            let recentArtists = history.suffix(4).map(\.artist)
            let recentIds = history.suffix(6).map(\.id)
            let fromDur = audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(cur.durationSec)
            let settings = AutoMixSettingsInput(
                enabled: crossfadeSec > 0 || smartAutoMixEnabled,
                smartAutomixEnabled: smartAutoMixEnabled,
                preferredCrossfadeSec: max(crossfadeSec, 2.0),
                targetLufs: loudnessNormalizationMode.targetLufs,
                preservePitchTempoSync: true,
                maxTempoShiftRatio: 0.06,
                timelineMode: autoMixTimelineMode.ffiMode
            )
            let qGen = queueGeneration &+ 1
            let epoch = UInt64(authGeneration)

            let decision = await Task.detached(priority: .userInitiated) {
                let curAnalysis = core.getCachedAudioAnalysis(trackId: cur.id)
                let mixInputs: [MixCandidateInput] = sampleSlice.enumerated().map { idx, t in
                    let a = core.getCachedAudioAnalysis(trackId: t.id)
                    return MixCandidateInput(
                        trackId: t.id,
                        artist: t.artist,
                        originalIndex: UInt32(idx),
                        analysis: a,
                        durationSec: a?.durationSec ?? Double(t.durationSec),
                        isManualPinned: false,
                        deferredCount: 0
                    )
                }
                let req = SmartQueueRequest(
                    currentTrackId: cur.id,
                    currentArtist: cur.artist,
                    currentAnalysis: curAnalysis,
                    currentDurationSec: fromDur,
                    candidates: mixInputs,
                    recentArtists: recentArtists,
                    recentTrackIds: recentIds,
                    settings: settings,
                    weights: nil,
                    windowSize: UInt32(sampleLimit),
                    lookaheadDepth: 3,
                    accountEpoch: epoch,
                    queueGeneration: qGen,
                    isProtectedContext: false
                )
                return core.planSmartQueue(req: req)
            }.value

            var byId = Dictionary(uniqueKeysWithValues: candidatesPool.map { ($0.id, $0) })
            var front: [FfiTrack] = []
            for id in decision.reorderedTrackIds {
                if let t = byId.removeValue(forKey: id) {
                    front.append(t)
                }
            }
            for t in candidatesPool where byId[t.id] != nil {
                front.append(t)
            }
            orderedFuture = front

            let sel = decision.selectedScore
            let orig = decision.originalNextScore
            let idxCount = await TrackAnalyzer.shared.knownAnalyzedTrackIds().count
            let hitCount = Int(decision.analyzedCandidateCount)
            let missCount = max(0, Int(decision.candidateCount) - hitCount)
            let missingReason = missCount > 0 ? "Not yet played/preloaded (\(missCount)/\(decision.candidateCount))" : "—"
            let totalCol = max(self.displayedLikedCount, self.queue.count, 1)
            let coveragePct = min(100.0, (Double(idxCount) / Double(totalCol) * 100.0))
            PerformanceCoordinator.shared.smartQueueDiagnostics = SmartQueueDiagnosticsSnapshot(
                smartMixEnabled: true,
                state: decision.fallbackReason != nil ? "Fallback" : "Active",
                candidateCount: Int(decision.candidateCount),
                analyzedCandidateCount: hitCount,
                compatibleCandidateCount: Int(decision.compatibleCandidateCount),
                analyzedIndexCount: idxCount,
                musicalIndexCoveragePct: coveragePct,
                musicalTransitionSharePct: Self.computeMusicalTransitionSharePct(),
                analysisCacheHitCount: hitCount,
                analysisCacheMissCount: missCount,
                missingAnalysisReasons: missingReason,
                selectedCandidatePos: Int(decision.selectedOriginalIndex) + 1,
                compatibilityScore: sel?.totalScore,
                compatibilityConfidence: sel?.confidence,
                tempoScore: sel?.tempoScore,
                harmonicScore: sel?.harmonicScore,
                energyScore: sel?.energyScore,
                originalNextScore: orig?.totalScore,
                predictedStrategy: sel.map { Self.strategyLabel($0.predictedStrategy) } ?? "—",
                executedStrategy: PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedStrategy,
                selectionReason: decision.selectionReason,
                candidateSource: "Sparkles Regen (\(sourceLabel))",
                planningLatencyUs: decision.planningTimeUs,
                fallbackReason: decision.fallbackReason
            )
        } else {
            orderedFuture = candidatesPool
        }

        // 4. Обновляем будущую очередь, сохраняя текущий трек, позицию и историю
        smartQueueTask?.cancel()
        queueGeneration &+= 1
        playbackOrderMode = .smartMix

        if let curIdx, queue.indices.contains(curIdx) {
            let lockedPrefix = Array(queue[...curIdx])
            let lockedPrefixIds = (queueEntryIds.count == queue.count)
                ? Array(queueEntryIds[...curIdx])
                : lockedPrefix.map { _ in UUID().uuidString }
            queue = lockedPrefix + orderedFuture
            queueEntryIds = lockedPrefixIds + orderedFuture.map { _ in UUID().uuidString }
            currentQueueIndex = curIdx
            committedFrontierIndex = curIdx
            hydrateUpcomingPlaceholders(aroundIndex: curIdx + 1)
        } else if let cur = currentTrack {
            queue = [cur] + orderedFuture
            rebuildQueueEntryIds(matching: queue)
            currentQueueIndex = 0
            committedFrontierIndex = 0
            hydrateUpcomingPlaceholders(aroundIndex: 1)
        } else {
            queue = orderedFuture
            rebuildQueueEntryIds(matching: queue)
            currentQueueIndex = nil
            committedFrontierIndex = 0
            hydrateUpcomingPlaceholders(aroundIndex: 0)
        }

        lastQueueSource = "Sparkles Regen (\(sourceLabel))"
        lastInitialQueueCount = queue.count
        preloadNextTrack()
        updateShuffleDiagnostics()
        saveState()
        Haptics.success()
    }

    func reshuffleUpcoming() {
        guard let current = currentTrack,
              let idx = queue.firstIndex(where: { $0.id == current.id }) else {
            queue.shuffle()
            return
        }
        let prefix = Array(queue[...idx])
        var upcoming = Array(queue[(idx + 1)...])
        upcoming.shuffle()
        queue = prefix + upcoming
    }

    func getAudioCacheMb() -> UInt64 {
        core?.audioCacheMb() ?? 0
    }

    func clearAudioCache() {
        core?.clearAudioCache()
    }

    func getOfflineDownloadsMb() -> UInt64 {
        Self.directorySizeMb(offlineDirectory)
    }

    func clearOfflineDownloads() {
        try? FileManager.default.removeItem(at: offlineDirectory)
        offlineTrackPaths.removeAll()
    }

    func getLockMotionCacheMb() -> UInt64 {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = base.appendingPathComponent("flowly_lock_motion", isDirectory: true)
        return Self.directorySizeMb(dir)
    }

    func clearLockMotionCache() {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = base.appendingPathComponent("flowly_lock_motion", isDirectory: true)
        try? FileManager.default.removeItem(at: dir)
    }

    private static func directorySizeMb(_ dir: URL) -> UInt64 {
        guard let enumerator = FileManager.default.enumerator(
            at: dir,
            includingPropertiesForKeys: [.fileSizeKey],
            options: [.skipsHiddenFiles]
        ) else { return 0 }
        var total: UInt64 = 0
        for case let fileURL as URL in enumerator {
            if let size = (try? fileURL.resourceValues(forKeys: [.fileSizeKey]))?.fileSize {
                total += UInt64(max(size, 0))
            }
        }
        return total / (1024 * 1024)
    }

    func cyclePlaybackOrderMode() {
        guard !playbackContext.isWave else { return }
        switch playbackOrderMode {
        case .original: setPlaybackOrderMode(.shuffle)
        case .shuffle: setPlaybackOrderMode(.smartMix)
        case .smartMix: setPlaybackOrderMode(.original)
        }
    }

    func setPlaybackOrderMode(_ mode: PlaybackOrderMode) {
        guard !playbackContext.isWave else { return }
        let prev = playbackOrderMode
        guard prev != mode else { return }
        playbackOrderMode = mode

        switch mode {
        case .original:
            smartQueueTask?.cancel()
            restoreUnshuffledQueueKeepingCurrent()
            PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = false
            PerformanceCoordinator.shared.smartQueueDiagnostics.state = "Disabled"
        case .shuffle:
            smartQueueTask?.cancel()
            queueGeneration &+= 1
            PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = false
            PerformanceCoordinator.shared.smartQueueDiagnostics.state = "Disabled (Shuffle)"
            if unshuffledQueue.isEmpty {
                unshuffledQueue = queue
            }
            syncQueueEntryIdsIfNeeded()
            if let idx = resolvedCurrentQueueIndex {
                let lockedEnd = max(idx, min(committedFrontierIndex, queue.count - 1))
                let prefix = Array(queue[...lockedEnd])
                let prefixIds = Array(queueEntryIds[...lockedEnd])
                let rest = Array(queue[(lockedEnd + 1)...])
                let restIds = Array(queueEntryIds[(lockedEnd + 1)...])
                let paired = Array(zip(rest, restIds))
                var pinned = paired.filter { manualPinnedTrackIds.contains($0.0.id) }
                var unpinned = paired.filter { !manualPinnedTrackIds.contains($0.0.id) }
                Self.fisherYatesShuffle(&unpinned)
                pinned.append(contentsOf: unpinned)
                queue = prefix + pinned.map(\.0)
                queueEntryIds = prefixIds + pinned.map(\.1)
            } else {
                var paired = Array(zip(queue, queueEntryIds))
                Self.fisherYatesShuffle(&paired)
                queue = paired.map(\.0)
                queueEntryIds = paired.map(\.1)
            }
        case .smartMix:
            if unshuffledQueue.isEmpty {
                unshuffledQueue = queue
            }
            // If switching into Smart Mix from Original Order on a large collection,
            // diversify the unplayed tail across the full collection instead of locking onto recent-only tracks.
            if prev == .original,
               let current = currentTrack,
               let idx = queue.firstIndex(where: { $0.id == current.id }),
               idx + 13 < queue.count {
                let prefix = Array(queue[...idx])
                let rest = Array(queue[(idx + 1)...])
                let pinned = rest.filter { manualPinnedTrackIds.contains($0.id) }
                var unpinned = rest.filter { !manualPinnedTrackIds.contains($0.id) }
                Self.fisherYatesShuffle(&unpinned)
                queue = prefix + pinned + unpinned
            }
            evaluateSmartQueueIfNeeded()
        }
        preloadNextTrack()
        updateShuffleDiagnostics()
        saveState()
    }

    func toggleShuffleQueue() {
        guard !playbackContext.isWave else { return }
        setPlaybackOrderMode(playbackOrderMode == .shuffle ? .original : .shuffle)
    }

    private func restoreUnshuffledQueueKeepingCurrent() {
        guard !unshuffledQueue.isEmpty else { return }
        if let current = currentTrack,
           let idx = unshuffledQueue.firstIndex(where: { $0.id == current.id }) {
            queue = Array(unshuffledQueue[idx...]) + Array(unshuffledQueue[..<idx])
        } else {
            queue = unshuffledQueue
        }
    }

    private func updateShuffleDiagnostics() {
        let mode: String = if playbackContext.isWave {
            "Wave"
        } else if shuffleEnabled {
            "Shuffle"
        } else if smartMixQueueEnabled {
            "Smart Mix"
        } else {
            "Original"
        }

        let isLikedCtx = playbackContext == .likedTracks
        let availableIds = isLikedCtx ? max(orderedLikedTrackIds.count, likedTracks.count) : queue.count
        let isPartial = isLikedCtx && isLibraryPartialFromCache && totalLikedCount > availableIds
        let totalCount = isLikedCtx ? max(totalLikedCount, availableIds, queue.count) : queue.count
        let loadedCount = isLikedCtx ? likedTracks.count : queue.count
        let effectivePartialUsed = lastPartialSnapshotUsed || (isLikedCtx && isLibraryPartialFromCache && queue.count < totalCount)

        if !playbackContext.isWave {
            if smartMixQueueEnabled {
                PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = true
                let curState = PerformanceCoordinator.shared.smartQueueDiagnostics.state
                if curState == "Disabled (Shuffle)" || curState == "Disabled" {
                    PerformanceCoordinator.shared.smartQueueDiagnostics.state = queue.count > 2 ? "Ready" : "Idle (Short Queue)"
                }
            } else {
                PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = false
            }
        }

        let curIdx = resolvedCurrentQueueIndex
        let playedCount = curIdx.map { $0 + 1 } ?? 0
        let remainingCount = max(0, queue.count - playedCount)
        let uniqueCount = Set(queue.map(\.id)).count
        let dupCount = max(0, queue.count - uniqueCount)

        PerformanceCoordinator.shared.shuffleDiagnostics = ShuffleDiagnosticsSnapshot(
            shuffleState: shuffleEnabled ? (isPartial ? "Partial" : "Active") : "Off",
            queueMode: mode,
            collectionTotalCount: totalCount,
            availableTrackIdsCount: availableIds,
            initialPlaybackQueueCount: lastInitialQueueCount > 0 ? lastInitialQueueCount : queue.count,
            loadedTrackCount: loadedCount,
            isPartialCollection: isPartial,
            partialSnapshotUsed: effectivePartialUsed,
            queueSource: lastQueueSource != "—" ? lastQueueSource : playbackContext.redactedType,
            shuffledQueueCount: shuffleEnabled ? queue.count : 0,
            playedCount: playedCount,
            remainingCount: remainingCount,
            duplicateCount: dupCount,
            queueGeneration: queueGeneration
        )
    }

    func cycleRepeatMode() {
        if playbackContext.isWave {
            repeatMode = (repeatMode == .one) ? .off : .one
            saveState()
            return
        }
        switch repeatMode {
        case .off: repeatMode = .all
        case .all: repeatMode = .one
        case .one: repeatMode = .off
        }
        saveState()
    }

    func setSleepTimer(minutes: Int?) {
        sleepTimerTask?.cancel()
        sleepTimerTask = nil
        guard let minutes, minutes > 0 else {
            sleepTimerEndDate = nil
            return
        }
        let target = Date().addingTimeInterval(TimeInterval(minutes * 60))
        sleepTimerEndDate = target
        sleepTimerTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(minutes * 60))
            guard !Task.isCancelled else { return }
            await MainActor.run {
                if self?.audioEngine.isPlaying == true {
                    self?.togglePlayPause()
                }
                self?.sleepTimerEndDate = nil
            }
        }
    }

    func toggleLyricsTranslation() async {
        if showLyricsTranslation {
            showLyricsTranslation = false
            return
        }
        guard let core,
              let trackId = currentTrack?.id,
              let lyrics = currentLyricsDocument,
              !lyrics.lines.isEmpty else { return }
        let gen = lyricsGeneration
        if translatedLines.count == lyrics.lines.count {
            showLyricsTranslation = true
            return
        }
        isTranslatingLyrics = true
        defer { isTranslatingLyrics = false }
        let texts = lyrics.lines.map(\.text)
        let translated = await Task.detached(priority: .userInitiated) {
            core.translateLines(lines: texts, targetLang: "ru")
        }.value
        guard lyricsGeneration == gen, currentTrack?.id == trackId else { return }
        if !translated.isEmpty {
            translatedLines = translated
            showLyricsTranslation = true
        }
    }

    private var homeStatsAccountKey: String {
        activeAccountHash ?? "default"
    }

    private func ensureHomeStatsLoaded() {
        let acct = homeStatsAccountKey
        guard loadedStatsAccountKey != acct else { return }
        loadedStatsAccountKey = acct
        let defaults = UserDefaults.standard
        if let rawCounts = defaults.dictionary(forKey: "flowly_track_plays_\(acct)") as? [String: Int] {
            trackPlayCounts = rawCounts
        } else {
            trackPlayCounts = [:]
        }
        if let rawTimes = defaults.dictionary(forKey: "flowly_track_last_\(acct)") as? [String: TimeInterval] {
            trackLastPlayedAt = rawTimes
        } else {
            trackLastPlayedAt = [:]
        }
        if let rawArtists = defaults.dictionary(forKey: "flowly_artist_plays_\(acct)") as? [String: Int] {
            artistPlayCounts = rawArtists
        } else {
            artistPlayCounts = [:]
        }
        if let data = defaults.data(forKey: "flowly_artist_releases_\(acct)"),
           let decoded = try? JSONDecoder().decode([HomeArtistReleaseItem].self, from: data) {
            recentArtistReleases = decoded
        } else {
            recentArtistReleases = []
        }
    }

    func recordRealPlay(_ track: FfiTrack) {
        ensureHomeStatsLoaded()
        let acct = homeStatsAccountKey
        let now = Date().timeIntervalSince1970
        trackPlayCounts[track.id, default: 0] += 1
        trackLastPlayedAt[track.id] = now
        let primary = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) } ?? track.artist
        if !primary.isEmpty {
            artistPlayCounts[primary.lowercased(), default: 0] += 1
        }
        let tc = trackPlayCounts
        let tl = trackLastPlayedAt
        let ac = artistPlayCounts
        Task.detached(priority: .utility) {
            let defaults = UserDefaults.standard
            defaults.set(tc, forKey: "flowly_track_plays_\(acct)")
            defaults.set(tl, forKey: "flowly_track_last_\(acct)")
            defaults.set(ac, forKey: "flowly_artist_plays_\(acct)")
        }
        scheduleDerivedStatsRefresh()
    }

    func scheduleDerivedStatsRefresh() {
        ensureHomeStatsLoaded()
        derivedStatsGeneration &+= 1
        let gen = derivedStatsGeneration
        derivedStatsTask?.cancel()

        let historySnap = history
        let likedSnap = likedTracks
        let queueSnap = queue
        let chartSnap = chartTracks
        let countsSnap = trackPlayCounts
        let lastPlayedSnap = trackLastPlayedAt
        let artistCountsSnap = artistPlayCounts
        let currentId = currentTrack?.id
        let offlineIds = Set(offlineTrackPaths.keys)

        derivedStatsTask = Task.detached(priority: .utility) { [weak self] in
            try? await Task.sleep(for: .milliseconds(60))
            guard !Task.isCancelled else { return }

            var byId: [String: FfiTrack] = [:]
            byId.reserveCapacity(historySnap.count + likedSnap.count)
            for t in historySnap + likedSnap + queueSnap + chartSnap {
                if byId[t.id] == nil { byId[t.id] = t }
            }
            let rankedRepeat = countsSnap.compactMap { (id, count) -> (track: FfiTrack, count: Int, last: TimeInterval)? in
                guard count >= 2, let t = byId[id] else { return nil }
                return (t, count, lastPlayedSnap[id] ?? 0)
            }
            .sorted {
                if $0.count != $1.count { return $0.count > $1.count }
                return $0.last > $1.last
            }
            let onRepeat: [(track: FfiTrack, count: Int)] = rankedRepeat.count >= 3
                ? rankedRepeat.prefix(12).map { ($0.track, $0.count) }
                : []

            guard !Task.isCancelled else { return }

            var scores: [String: (display: String, art: String, score: Int)] = [:]
            for t in historySnap {
                let primary = t.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) } ?? t.artist
                let key = primary.lowercased()
                guard !key.isEmpty else { continue }
                let existing = scores[key]
                scores[key] = (
                    display: existing?.display ?? primary,
                    art: (existing?.art.isEmpty == false ? existing!.art : t.artworkUrl),
                    score: (existing?.score ?? 0) + 2
                )
            }
            if !artistCountsSnap.isEmpty {
                var artistFirstTrack: [String: (display: String, art: String)] = [:]
                for t in likedSnap + queueSnap {
                    let primary = t.artist.split(separator: ",").first.map { String($0).trimmingCharacters(in: .whitespacesAndNewlines) } ?? t.artist
                    let k = primary.lowercased()
                    if !k.isEmpty && artistFirstTrack[k] == nil {
                        artistFirstTrack[k] = (primary, t.artworkUrl)
                    }
                }
                for (key, count) in artistCountsSnap where count > 0 {
                    if let existing = scores[key] {
                        scores[key] = (existing.display, existing.art, existing.score + count * 3)
                    } else if let match = artistFirstTrack[key] {
                        scores[key] = (match.display, match.art, count * 3)
                    }
                }
            }
            let sortedArtists = scores.values.sorted { $0.score > $1.score }
            let historyArtists: [(name: String, artworkUrl: String)] = sortedArtists.count >= 3
                ? sortedArtists.prefix(50).map { ($0.display, $0.art) }
                : []

            guard !Task.isCancelled else { return }

            var forgotten: [FfiTrack] = []
            if likedSnap.count >= 20 {
                var recentIds = Set(historySnap.map(\.id))
                if let currentId { recentIds.insert(currentId) }
                let cutoff = Date().timeIntervalSince1970 - (14 * 24 * 3600)
                let olderSlice = likedSnap.dropFirst(likedSnap.count / 2)
                let candidates = olderSlice.filter { track in
                    if recentIds.contains(track.id) { return false }
                    if let last = lastPlayedSnap[track.id], last > cutoff { return false }
                    return true
                }
                if candidates.count >= 4 {
                    let limit = 8
                    let dayIndex = Calendar.current.ordinality(of: .day, in: .year, for: Date()) ?? 0
                    let strideStep = max(1, candidates.count / limit)
                    let offset = (dayIndex * 3) % candidates.count
                    var seen = Set<String>()
                    for i in 0..<candidates.count {
                        let idx = (offset + i * strideStep) % candidates.count
                        let item = candidates[candidates.index(candidates.startIndex, offsetBy: idx)]
                        if seen.insert(item.id).inserted {
                            forgotten.append(item)
                            if forgotten.count >= limit { break }
                        }
                    }
                }
            }

            var seenOffline = Set<String>()
            var offline: [FfiTrack] = []
            if !offlineIds.isEmpty {
                for t in likedSnap + historySnap + queueSnap {
                    if offlineIds.contains(t.id), seenOffline.insert(t.id).inserted {
                        offline.append(t)
                    }
                }
            }

            guard !Task.isCancelled else { return }
            await MainActor.run { [weak self] in
                guard let self, self.derivedStatsGeneration == gen else { return }
                self.cachedOnRepeatTracks = onRepeat
                self.cachedHistoryArtists = historyArtists
                self.cachedForgottenLikedTracks = forgotten
                self.cachedOfflineTracks = offline
                self.derivedStatsReady = true
            }
        }
    }

    func onRepeatTracks(limit: Int = 8) -> [(track: FfiTrack, count: Int)] {
        Array(cachedOnRepeatTracks.prefix(limit))
    }

    func historyBasedArtists(limit: Int = 10) -> [(name: String, artworkUrl: String)] {
        Array(cachedHistoryArtists.prefix(limit))
    }

    func forgottenLikedTracks(limit: Int = 6) -> [FfiTrack] {
        Array(cachedForgottenLikedTracks.prefix(limit))
    }

    func loadLazyReleasesIfNeeded() {
        ensureHomeStatsLoaded()
        guard isAuthorized, let core, releasesFetchTask == nil else { return }
        let acct = homeStatsAccountKey
        let tsKey = "flowly_artist_releases_ts_\(acct)"
        let lastFetch = UserDefaults.standard.double(forKey: tsKey)
        if !recentArtistReleases.isEmpty && (Date().timeIntervalSince1970 - lastFetch) < 6 * 3600 {
            return
        }
        let topArtists = historyBasedArtists(limit: 3).map(\.name)
        guard !topArtists.isEmpty else { return }
        let currentYear = UInt16(Calendar.current.component(.year, from: Date()))
        let minYear = currentYear > 1 ? currentYear - 1 : currentYear

        releasesFetchTask = Task(priority: .utility) { [weak self] in
            var collected: [HomeArtistReleaseItem] = []
            var seenIds = Set<String>()
            for artistName in topArtists {
                guard !Task.isCancelled else { break }
                if let info = try? await Task.detached(priority: .utility, operation: {
                    try core.fetchArtistInfo(artistName: artistName)
                }).value {
                    for rel in (info.albums + info.singles) {
                        guard let yr = rel.year, yr >= minYear else { continue }
                        guard seenIds.insert(rel.id).inserted else { continue }
                        collected.append(HomeArtistReleaseItem(
                            id: rel.id,
                            title: rel.title,
                            artistName: info.name,
                            artworkUrl: rel.artworkUrl,
                            year: yr,
                            releaseType: rel.releaseType ?? "Релиз"
                        ))
                    }
                }
            }
            collected.sort { $0.year > $1.year }
            let finalItems = Array(collected.prefix(8))
            await MainActor.run { [weak self] in
                guard let self else { return }
                self.releasesFetchTask = nil
                self.recentArtistReleases = finalItems
                UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: tsKey)
                if let data = try? JSONEncoder().encode(finalItems) {
                    UserDefaults.standard.set(data, forKey: "flowly_artist_releases_\(acct)")
                }
            }
        }
    }

    func loadArtistInfo(name: String) async -> FfiArtistInfo? {
        guard let core else { return nil }
        return await artistProfileCache.getOrLoad(artistName: name) {
            try? await Task.detached {
                try core.fetchArtistInfo(artistName: name)
            }.value
        }
    }

    func loadArtistTracks(artistId: String, page: Int = 0, pageSize: Int = 100) async -> [FfiTrack] {
        guard let core else { return [] }
        let p = UInt32(max(0, page))
        let s = UInt32(max(1, min(100, pageSize)))
        return (try? await Task.detached {
            try core.fetchArtistTracks(artistId: artistId, page: p, pageSize: s)
        }.value) ?? []
    }

    func isArtistLiked(artistId: String) -> Bool {
        let raw = artistId.hasPrefix("ym:") ? String(artistId.dropFirst(3)) : artistId
        return likedArtistIds.contains(raw)
    }

    func syncLikedArtists(force: Bool = false) async {
        guard isAuthorized, let core else { return }
        guard force || !hasSyncedLikedArtists else { return }
        if let ids = try? await Task.detached(priority: .utility, operation: {
            try core.fetchLikedArtistIds()
        }).value {
            likedArtistIds = Set(ids)
            hasSyncedLikedArtists = true
            likedArtistsSyncError = nil
        }
    }

    @discardableResult
    func toggleArtistFollow(artistId: String) async -> Bool {
        guard isAuthorized, let core else {
            likedArtistsSyncError = "Войдите в аккаунт Яндекс Музыки для подписки"
            return false
        }
        let raw = artistId.hasPrefix("ym:") ? String(artistId.dropFirst(3)) : artistId
        guard !raw.isEmpty else { return false }
        let targetLiked = !likedArtistIds.contains(raw)
        if targetLiked {
            likedArtistIds.insert(raw)
        } else {
            likedArtistIds.remove(raw)
        }
        likedArtistsSyncError = nil
        do {
            try await Task.detached(priority: .userInitiated) {
                try core.setArtistLike(artistId: raw, liked: targetLiked)
            }.value
            hasSyncedLikedArtists = true
            return true
        } catch {
            // Revert optimistic update on real API failure (never fake local-only follow)
            if targetLiked {
                likedArtistIds.remove(raw)
            } else {
                likedArtistIds.insert(raw)
            }
            likedArtistsSyncError = "Не удалось синхронизировать подписку с Яндексом"
            return false
        }
    }

    func personalStats(forArtistName artistName: String) async -> ArtistPersonalStats {
        let trimmed = artistName.trimmingCharacters(in: .whitespacesAndNewlines)
        let key = trimmed.lowercased()
        let plays = artistPlayCounts[key] ?? 0
        let likedSnapshot = likedTracks.map(\.artist)
        let historySnapshot = history.map { (artist: $0.artist, durationSec: Int($0.durationSec)) }
        let topNames = historyBasedArtists(limit: 50).map(\.name)
        return await Task.detached(priority: .utility) {
            ArtistPersonalStatsCalculator.compute(
                artistName: trimmed,
                playsCount: plays,
                likedArtists: likedSnapshot,
                historyEntries: historySnapshot,
                topArtistNames: topNames
            )
        }.value
    }

    func loadAlbumTracks(albumId: String) async -> [FfiTrack] {
        guard let core else { return [] }
        return (try? await Task.detached {
            try core.fetchAlbumTracks(albumId: albumId)
        }.value) ?? []
    }

    func loadAlbumDetails(albumId: String) async -> FfiAlbumDetails? {
        guard let core else { return nil }
        return try? await Task.detached {
            try core.fetchAlbumDetails(albumId: albumId)
        }.value
    }

    func syncLikedAlbums(force: Bool = false) async {
        guard isAuthorized, let core else { return }
        guard force || !hasSyncedLikedAlbums else { return }
        if let ids = try? await Task.detached(priority: .utility, operation: {
            try core.fetchLikedAlbumIds()
        }).value {
            likedAlbumIds = Set(ids)
            hasSyncedLikedAlbums = true
            collectionSyncError = nil
        }
    }

    @discardableResult
    func toggleAlbumLike(albumId: String) async -> Bool {
        guard isAuthorized, let core else {
            collectionSyncError = "Войдите в аккаунт Яндекс Музыки"
            return false
        }
        let target = !likedAlbumIds.contains(albumId)
        if target { likedAlbumIds.insert(albumId) } else { likedAlbumIds.remove(albumId) }
        collectionSyncError = nil
        do {
            try await Task.detached(priority: .userInitiated) {
                try core.setAlbumLike(albumId: albumId, liked: target)
            }.value
            hasSyncedLikedAlbums = true
            return true
        } catch {
            if target { likedAlbumIds.remove(albumId) } else { likedAlbumIds.insert(albumId) }
            collectionSyncError = "Не удалось сохранить альбом в Яндексе"
            return false
        }
    }

    func syncLikedPlaylists(force: Bool = false) async {
        guard isAuthorized, let core else { return }
        guard force || !hasSyncedLikedPlaylists else { return }
        if let ids = try? await Task.detached(priority: .utility, operation: {
            try core.fetchLikedPlaylistIds()
        }).value {
            likedPlaylistIds = Set(ids)
            hasSyncedLikedPlaylists = true
            collectionSyncError = nil
        }
    }

    @discardableResult
    func togglePlaylistLike(_ playlist: FfiPlaylist) async -> Bool {
        guard isAuthorized, let core,
              let ownerUid = playlist.ownerUid,
              let kind = playlist.kind else {
            collectionSyncError = "Синхронизация доступна только для плейлистов Яндекс Музыки"
            return false
        }
        let target = !likedPlaylistIds.contains(playlist.id)
        if target { likedPlaylistIds.insert(playlist.id) } else { likedPlaylistIds.remove(playlist.id) }
        collectionSyncError = nil
        do {
            try await Task.detached(priority: .userInitiated) {
                try core.setPlaylistLike(ownerUid: ownerUid, kind: kind, liked: target)
            }.value
            hasSyncedLikedPlaylists = true
            return true
        } catch {
            if target { likedPlaylistIds.remove(playlist.id) } else { likedPlaylistIds.insert(playlist.id) }
            collectionSyncError = "Не удалось обновить лайк плейлиста"
            return false
        }
    }

    @discardableResult
    func renamePlaylist(_ playlist: FfiPlaylist, newTitle: String) async -> FfiPlaylist? {
        let trimmed = newTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, isAuthorized, let core, playlist.isOwn, let kind = playlist.kind else {
            collectionSyncError = "Можно переименовывать только свои плейлисты"
            return nil
        }
        let oldTitle = playlist.title
        var updated = playlist
        updated.title = trimmed
        if let idx = playlists.firstIndex(where: { $0.id == playlist.id }) {
            playlists[idx] = updated
        }
        collectionSyncError = nil
        do {
            try await Task.detached(priority: .userInitiated) {
                try core.renameYandexPlaylist(kind: kind, newTitle: trimmed)
            }.value
            return updated
        } catch {
            if let idx = playlists.firstIndex(where: { $0.id == playlist.id }) {
                var reverted = playlists[idx]
                reverted.title = oldTitle
                playlists[idx] = reverted
            }
            collectionSyncError = "Не удалось переименовать плейлист"
            return nil
        }
    }

    func removeTrackFromPlaylist(_ playlist: FfiPlaylist, at index: Int) async -> FfiPlaylist? {
        guard isAuthorized, let core, playlist.isOwn,
              let kind = playlist.kind,
              let revision = playlist.revision,
              playlist.tracks.indices.contains(index) else {
            collectionSyncError = "Редактирование доступно только для ваших плейлистов"
            return nil
        }
        let previous = playlist
        var updated = playlist
        updated.tracks.remove(at: index)
        if let idx = playlists.firstIndex(where: { $0.id == playlist.id }) {
            playlists[idx] = updated
        }
        collectionSyncError = nil
        do {
            let newRev = try await Task.detached(priority: .userInitiated) {
                try core.removeTrackFromYandexPlaylist(
                    kind: kind,
                    revision: revision,
                    fromIndex: UInt32(index),
                    toIndex: UInt32(index + 1)
                )
            }.value
            updated.revision = newRev
            if let idx = playlists.firstIndex(where: { $0.id == playlist.id }) {
                playlists[idx] = updated
            }
            return updated
        } catch {
            // Roll back optimistic removal and refresh authoritative playlists on revision conflict
            if let idx = playlists.firstIndex(where: { $0.id == playlist.id }) {
                playlists[idx] = previous
            }
            collectionSyncError = "Конфликт версии плейлиста или ошибка сети — изменения отменены"
            if let fresh = try? await Task.detached(priority: .utility, operation: {
                try core.fetchPlaylists()
            }).value {
                self.playlists = fresh
                return fresh.first { $0.id == playlist.id }
            }
            return previous
        }
    }

    func resolveTrackForTransition(_ track: FfiTrack, analyzeSynchronously: Bool = true) async -> (url: URL, analysis: TrackAudioAnalysis?)? {
        guard let core else { return nil }
        let targetId: String
        if censorBypassEnabled,
           let clean = await Task.detached(priority: .utility, operation: { core.resolveCleanTrackId(trackId: track.id) }).value {
            targetId = clean
        } else {
            targetId = track.id
        }
        guard let path = try? await Task.detached(priority: .userInitiated, operation: {
            try core.resolveAndCacheTrack(trackId: targetId)
        }).value else { return nil }
        let url = URL(fileURLWithPath: path)
        let effKey = effectiveAnalysisKey(for: track.id)
        let analysis: TrackAudioAnalysis? = analyzeSynchronously
            ? await TrackAnalyzer.shared.analyze(trackId: track.id, effectiveKey: effKey, fileURL: url, priorityTrack: true)
            : await TrackAnalyzer.shared.cached(track.id, effectiveKey: effKey)
        return (url, analysis)
    }

    // MARK: - Helpers

    var coreBuildId: String {
        core?.coreBuildId() ?? "unavailable"
    }

    private func startProgressiveStreamObserver(
        streamInfo: FfiProgressiveStreamInfo,
        track: FfiTrack,
        isClean: Bool,
        expectedGen: Int
    ) {
        guard let core else { return }
        progressiveObserverTask?.cancel()
        let sid = streamInfo.streamId
        let tid = track.id
        let sr = max(Double(streamInfo.sampleRate), 1.0)
        let curEffKey = effectiveAnalysisKey(for: tid, isClean: isClean)
        var lastObservedRetries: UInt64 = 0
        progressiveObserverTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 250_000_000)
                guard !Task.isCancelled else { break }
                let metrics = await Task.detached(priority: .utility) {
                    core.progressiveStreamMetrics(streamId: sid)
                }.value
                guard let self, !Task.isCancelled, self.trackLoadGeneration == expectedGen, self.currentTrack?.id == tid else { break }
                guard let m = metrics else { break }

                if m.retriesCount > lastObservedRetries {
                    let delta = Int(m.retriesCount - lastObservedRetries)
                    lastObservedRetries = m.retriesCount
                    PerformanceCoordinator.shared.networkDiagnostics.retriesCount += delta
                }
                var snap = PerformanceCoordinator.shared.progressiveStreamDiagnostics
                snap.bufferFillMs = Double(m.availableFrames) / sr * 1000.0
                snap.underrunCount = Int(m.underrunCount)
                snap.renderedFrames = self.audioEngine.activeProgressiveRenderedFrames
                snap.cacheCompleted = m.cacheCommitted
                PerformanceCoordinator.shared.progressiveStreamDiagnostics = snap

                if m.cacheCommitted, let committedPath = m.cachedPath {
                    let committedURL = URL(fileURLWithPath: committedPath)
                    self.audioEngine.setProgressiveStreamCachedURL(committedURL, streamId: sid)
                    self.cacheResolvedPath(committedPath, isClean: isClean, for: tid)
                    if let file = try? AVAudioFile(forReading: committedURL) {
                        let fSr = file.processingFormat.sampleRate
                        let fDur = fSr > 0 ? Double(file.length) / fSr : Double(track.durationSec)
                        let details = AudioStreamDetails.inspect(url: committedURL, file: file, durationSec: fDur)
                        self.audioEngine.updateActiveAudioDetails(details)
                        self.activeAudioBadge = details.categoryLabel
                    }
                    let analysis = await TrackAnalyzer.shared.analyze(trackId: tid, effectiveKey: curEffKey, fileURL: committedURL, priorityTrack: true)
                    if !Task.isCancelled && self.currentTrack?.id == tid {
                        self.currentBpm = analysis?.detectedBpm
                        self.scheduleShadowTransitionPlanIfPossible()
                    }
                    break
                }
                if m.stateCode >= 4 {
                    break
                }
            }
        }
    }

    private func recordSkipAndUpdateFrequentMode() {
        let now = CFAbsoluteTimeGetCurrent()
        recentSkipTimestamps.append(now)
        recentSkipTimestamps.removeAll { (now - $0) > 60.0 }
        let frequent = recentSkipTimestamps.count >= 3
        PerformanceCoordinator.shared.isFrequentSkipMode = frequent
        PerformanceCoordinator.shared.smartPreloadDiagnostics.isFrequentSkipMode = frequent
    }

    private func adaptivePreloadDepth() -> Int {
        let perf = PerformanceCoordinator.shared
        // Priority: 1 next track in all modes (Normal/Eco/Thermal/LPM/Background).
        // Secondary preloads (depth 2) only when Normal + foreground + resources free.
        if !perf.shouldAllowSecondaryPrefetch || !activePreloadTasks.isEmpty {
            return 1
        }
        if let attrs = try? FileManager.default.attributesOfFileSystem(forPath: NSHomeDirectory()),
           let freeBytes = attrs[.systemFreeSize] as? NSNumber,
           freeBytes.uint64Value < 2 * 1024 * 1024 * 1024 {
            return 1
        }
        return 2
    }

    private func preloadNextTrack() {
        preloadTask?.cancel()
        pruneUnavailableFromQueue()
        guard PerformanceCoordinator.shared.shouldAllowPrefetch else { return }
        guard let core,
              let currentTrack,
              let idx = queue.firstIndex(where: { $0.id == currentTrack.id }) else { return }

        if smartMixQueueEnabled {
            evaluateSmartQueueIfNeeded()
        } else {
            PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = false
            PerformanceCoordinator.shared.smartQueueDiagnostics.state = "Disabled"
        }

        let depth = adaptivePreloadDepth()
        PerformanceCoordinator.shared.smartPreloadDiagnostics.preloadDepth = depth

        let upcomingIds = (1...depth).compactMap { offset -> String? in
            let i = idx + offset
            return i < queue.count ? queue[i].id : nil
        }
        guard let firstNextId = upcomingIds.first else {
            if playbackContext.isWave {
                ensureWavePrefetchIfNeeded(nextIdx: idx, upcomingTrackId: currentTrack.id)
            }
            return
        }

        if playbackContext.isWave, (queue.count - 1 - idx) <= 4 {
            ensureWavePrefetchIfNeeded(nextIdx: idx + 1, upcomingTrackId: firstNextId)
        }

        // Keep in-flight preload downloads for tracks that are STILL in the upcoming window!
        let upcomingSet = Set(upcomingIds)
        for (tid, task) in activePreloadTasks where !upcomingSet.contains(tid) {
            task.cancel()
            activePreloadTasks.removeValue(forKey: tid)
        }

        shadowQueueGeneration &+= 1
        scheduleShadowTransitionPlanIfPossible()

        // Dynamically set crossfade lead time for the upcoming transition
        if let custom = TransitionStore.shared.rule(contextId: currentContextName, from: currentTrack.id, to: firstNextId) {
            let lead = custom.durationSec(bpm: currentBpm ?? 124) - custom.outShiftSec + 0.35
            audioEngine.crossfadeLeadSec = min(max(lead, 1.5), 16.0)
        } else if smartAutoMixEnabled {
            audioEngine.crossfadeLeadSec = max(crossfadeSec, 4.0)
        } else {
            audioEngine.crossfadeLeadSec = crossfadeSec
        }

        let censorOn = censorBypassEnabled
        let shouldAnalyzeOnPreload = !PerformanceCoordinator.shared.isFrequentSkipMode

        // Update ready count & pre-open immediate next track if already cached
        var readyCount = 0
        for (offset, id) in upcomingIds.enumerated() {
            let existingPath = offlineFilePath(for: id) ?? resolvedPathCache[id].flatMap {
                FileManager.default.fileExists(atPath: $0.path) ? $0.path : nil
            }
            if let existingPath {
                readyCount += 1
                if offset == 0 {
                    PerformanceCoordinator.shared.autoMixReadiness.audioReady = true
                    audioEngine.prepareInactiveDeck(url: URL(fileURLWithPath: existingPath))
                    if shouldAnalyzeOnPreload {
                        let effKey = effectiveAnalysisKey(for: id)
                        Task.detached(priority: .utility) { [weak self] in
                            let cached = await TrackAnalyzer.shared.cached(id, effectiveKey: effKey)
                            if cached == nil {
                                _ = await TrackAnalyzer.shared.analyze(
                                    trackId: id,
                                    effectiveKey: effKey,
                                    fileURL: URL(fileURLWithPath: existingPath)
                                )
                            }
                            await MainActor.run { [weak self] in
                                self?.scheduleShadowTransitionPlanIfPossible()
                                if self?.smartMixQueueEnabled == true {
                                    self?.evaluateSmartQueueIfNeeded()
                                }
                            }
                        }
                    }
                }
                continue
            }

            if activePreloadTasks[id] != nil {
                continue
            }

            let priority: TaskPriority = (offset == 0) ? .userInitiated : .utility
            let dlTask = Task.detached(priority: priority) { [weak self] () -> String? in
                let trackedId = await MainActor.run { () -> UUID in
                    PerformanceCoordinator.shared.smartPreloadDiagnostics.activeDownloadCount += 1
                    return PerformanceCoordinator.shared.beginTrackedTask(category: "Preload", reason: "offset_\(offset)")
                }
                var wasCancelled = false
                defer {
                    Task { @MainActor [weak self] in
                        PerformanceCoordinator.shared.smartPreloadDiagnostics.activeDownloadCount = max(
                            0,
                            PerformanceCoordinator.shared.smartPreloadDiagnostics.activeDownloadCount - 1
                        )
                        PerformanceCoordinator.shared.endTrackedTask(
                            trackedId,
                            status: wasCancelled ? "cancelled" : "completed",
                            cancelReason: wasCancelled ? "left_upcoming_window" : nil
                        )
                        self?.activePreloadTasks.removeValue(forKey: id)
                    }
                }
                if Task.isCancelled {
                    wasCancelled = true
                    return nil
                }

                var chosenPath: String?
                var wasClean = false
                if censorOn, let cleanId = core.resolveCleanTrackId(trackId: id) {
                    if let res = try? core.resolveAndCacheTrackForPreload(trackId: cleanId) {
                        chosenPath = res.localPath
                        wasClean = true
                    }
                }
                if chosenPath == nil, !Task.isCancelled, let res = try? core.resolveAndCacheTrackForPreload(trackId: id) {
                    chosenPath = res.localPath
                }
                if Task.isCancelled {
                    wasCancelled = true
                    return chosenPath
                }

                if let path = chosenPath {
                    await MainActor.run { [weak self] in
                        guard let self else { return }
                        self.cacheResolvedPath(path, isClean: wasClean, for: id)
                        if id == firstNextId {
                            self.audioEngine.prepareInactiveDeck(url: URL(fileURLWithPath: path))
                        }
                        PerformanceCoordinator.shared.smartPreloadDiagnostics.readyTracksCount += 1
                    }
                    if offset == 0 && shouldAnalyzeOnPreload {
                        _ = await TrackAnalyzer.shared.analyze(
                            trackId: id,
                            fileURL: URL(fileURLWithPath: path)
                        )
                        await MainActor.run { [weak self] in
                            self?.scheduleShadowTransitionPlanIfPossible()
                        }
                    }
                }
                return chosenPath
            }
            activePreloadTasks[id] = dlTask
        }
        PerformanceCoordinator.shared.smartPreloadDiagnostics.readyTracksCount = readyCount
    }

    private func prepareAndScheduleAutoMixV2() async {
        autoMixPrepTask?.cancel()
        pruneUnavailableFromQueue()
        guard let core,
              repeatMode != .one,
              let fromTrack = currentTrack,
              let idx = queue.firstIndex(where: { $0.id == fromTrack.id }) else {
            return
        }
        let nextTrack: FfiTrack
        if idx + 1 < queue.count {
            nextTrack = queue[idx + 1]
            if playbackContext.isWave {
                PerformanceCoordinator.shared.waveDiagnostics.prefetchHitCount += 1
                ensureWavePrefetchIfNeeded(nextIdx: idx + 1, upcomingTrackId: nextTrack.id)
            }
        } else if repeatMode == .all, let first = queue.first, first.id != fromTrack.id {
            nextTrack = first
        } else {
            return
        }

        let startGen = trackLoadGeneration
        let fromId = fromTrack.id
        let toId = nextTrack.id
        let ctx = playbackContext.apiContext
        let isWaveCtx = playbackContext.isWave
        let prepTransitionId = UUID()
        let prepDeadlineSec = max(audioEngine.transitionPrepLeadSec - 0.5, 4.0)
        guard autoMixCoordinator.beginPreparation(
            transitionId: prepTransitionId,
            trackLoadGeneration: startGen,
            fromTrackId: fromId,
            toTrackId: toId,
            deadlineSec: prepDeadlineSec
        ) else {
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.duplicateLoadPreventedCount =
                autoMixCoordinator.duplicateLoadPreventedCount
            return
        }
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionId = prepTransitionId
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = "Preparing"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelReason = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.failedConditionDetail = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.rejectedStrategies = []
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromAnalysisReady = false
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toAnalysisReady = false
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.requestedRecipe = "—"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedRecipe = "—"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.recipeReasons = []

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            let prepT0 = CFAbsoluteTimeGetCurrent()
            let prepTaskId = PerformanceCoordinator.shared.beginTrackedTask(category: "AutoMixPrep", reason: "prepare_next_deck")
            var prepStatus = "completed"
            var prepCancelReason: String? = nil
            defer {
                PerformanceCoordinator.shared.endTrackedTask(prepTaskId, status: prepStatus, cancelReason: prepCancelReason)
            }
            var nextURL: URL?
            var nextProgressiveStream: FfiProgressiveStreamInfo?
            if let offlinePath = self.offlineFilePath(for: toId) {
                nextURL = URL(fileURLWithPath: offlinePath)
            } else if let cached = self.resolvedPathCache[toId], FileManager.default.fileExists(atPath: cached.path) {
                nextURL = URL(fileURLWithPath: cached.path)
            } else if let prewarmed = self.prewarmedStreams.removeValue(forKey: toId) {
                if let hitPath = prewarmed.cachedPath, prewarmed.rawPtr == 0 {
                    nextURL = URL(fileURLWithPath: hitPath)
                } else if prewarmed.rawPtr != 0 {
                    nextProgressiveStream = prewarmed
                }
            } else if let inflight = self.activePreloadTasks[toId] {
                // Bounded wait (600 ms) so a large FLAC preload never blocks AutoMix indefinitely;
                // do NOT cancel inflight preload — let it finish into AudioCacheV2 while streaming starts.
                let fastPath: String? = await withTaskGroup(of: String?.self) { group in
                    group.addTask { await inflight.value }
                    group.addTask {
                        try? await Task.sleep(nanoseconds: 600_000_000)
                        return nil
                    }
                    let first = await group.next() ?? nil
                    group.cancelAll()
                    return first
                }
                if let fastPath, FileManager.default.fileExists(atPath: fastPath) {
                    nextURL = URL(fileURLWithPath: fastPath)
                }
            }
            if nextURL == nil && nextProgressiveStream == nil && self.progressiveStreamingEnabled {
                let targetId: String = await Task.detached(priority: .userInitiated) { [censorBypassEnabled = self.censorBypassEnabled] in
                    if censorBypassEnabled, let cid = core.resolveCleanTrackId(trackId: toId) {
                        return cid
                    }
                    return toId
                }.value
                let adaptivePrebufferFrames: UInt32 = self.lastNetworkInterfaceKind == "cellular" ? 16_384 : 12_288
                if let info = try? await Task.detached(priority: .userInitiated, operation: {
                    try core.startProgressiveStreamWithPrebuffer(trackId: targetId, initialPrebufferFrames: adaptivePrebufferFrames)
                }).value {
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.retryCount += Int(info.retriesCount)
                    PerformanceCoordinator.shared.smartPreloadDiagnostics.lastRetryCount = Int(info.retriesCount)
                    if let hitPath = info.cachedPath, info.rawPtr == 0 {
                        nextURL = URL(fileURLWithPath: hitPath)
                    } else if info.rawPtr != 0 {
                        nextProgressiveStream = info
                    }
                }
            }
            let fromDurEarly = self.audioEngine.durationSec > 0 ? self.audioEngine.durationSec : Double(fromTrack.durationSec)
            let remainingEarly = max(0, fromDurEarly - self.audioEngine.liveCurrentTimeSec())
            if nextURL == nil && nextProgressiveStream == nil && remainingEarly > 4.5,
               let resolved = await self.resolveTrackForTransition(nextTrack, analyzeSynchronously: false) {
                nextURL = resolved.url
            }
            guard !Task.isCancelled,
                  self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen),
                  self.trackLoadGeneration == startGen,
                  self.currentTrack?.id == fromId,
                  self.audioEngine.isPlaying else {
                if let sid = nextProgressiveStream?.streamId, sid > 0 {
                    Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
                }
                prepStatus = "cancelled"
                prepCancelReason = "track_changed_or_stopped"
                self.autoMixCoordinator.markFallback(transitionId: prepTransitionId, trackLoadGeneration: startGen, reason: "track_changed_or_stopped")
                self.audioEngine.markAutoMixFallbackFromStore()
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelReason = "track_changed_or_stopped"
                return
            }
            guard nextURL != nil || nextProgressiveStream != nil else {
                prepStatus = "failed"
                prepCancelReason = "incoming_resolution_failed"
                let prepWaitMs = (CFAbsoluteTimeGetCurrent() - prepT0) * 1000.0
                self.autoMixCoordinator.markFallback(transitionId: prepTransitionId, trackLoadGeneration: startGen, reason: "incoming_resolution_failed")
                self.audioEngine.markAutoMixFallbackFromStore()
                PerformanceCoordinator.shared.autoMixReadiness.audioReady = false
                PerformanceCoordinator.shared.autoMixReadiness.mixReady = false
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.prepWaitMs = prepWaitMs
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Incoming track resolution failed"
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelReason = "incoming_resolution_failed"
                PerformanceCoordinator.shared.recordTransitionHistory(TransitionHistoryEntry(
                    id: prepTransitionId,
                    timestamp: ISO8601DateFormatter().string(from: Date()),
                    plannedStrategy: "Fallback",
                    executedStrategy: "Fallback",
                    state: "Fallback",
                    fromAnalysisReady: false,
                    toAnalysisReady: false,
                    fromBpm: nil,
                    toBpm: nil,
                    fromCamelot: nil,
                    toCamelot: nil,
                    confidence: 0.0,
                    plannedStartSourceSec: nil,
                    actualStartSourceSec: nil,
                    durationSec: 0.0,
                    skippedOutroSec: 0.0,
                    skippedIntroSec: 0.0,
                    tempoRatio: 1.0,
                    plannedLeadTimeSec: nil,
                    preparationLatencyMs: prepWaitMs,
                    startTimingErrorMs: nil,
                    beatAlignmentErrorMs: nil,
                    outgoingGainLinear: 1.0,
                    incomingGainLinear: 1.0,
                    fallbackReason: "Incoming track resolution failed",
                    fromGlobalTempoStability: nil,
                    toGlobalTempoStability: nil,
                    fromLocalTempoStability: nil,
                    toLocalTempoStability: nil,
                    fromBpmConfidence: nil,
                    toBpmConfidence: nil,
                    fromBeatGridConfidence: nil,
                    toBeatGridConfidence: nil,
                    fromDownbeatConfidence: nil,
                    toDownbeatConfidence: nil,
                    halfDoubleInterpretation: nil,
                    failedConditionDetail: "incoming_resolution_failed",
                    rejectedStrategies: nil,
                    performanceProfile: PerformanceCoordinator.shared.profile.rawValue,
                    requestedRecipe: nil,
                    executedRecipe: nil,
                    recipeScore: nil,
                    recipeReasons: nil,
                    inStartSourceSec: nil,
                    outEndSourceSec: nil,
                    cancelReason: "incoming_resolution_failed"
                ))
                return
            }
            let prepWaitMs = (CFAbsoluteTimeGetCurrent() - prepT0) * 1000.0
            _ = self.autoMixCoordinator.markReady(transitionId: prepTransitionId, trackLoadGeneration: startGen, waitMs: prepWaitMs)
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.prepWaitMs = prepWaitMs

            let fromEffKey = self.effectiveAnalysisKey(for: fromId)
            let toEffKey = self.effectiveAnalysisKey(for: toId)
            let fromDur = self.audioEngine.durationSec > 0 ? self.audioEngine.durationSec : Double(fromTrack.durationSec)
            let fromPos = self.audioEngine.liveCurrentTimeSec()
            let remainingNow = max(0, fromDur - fromPos)
            let fromCachedLocalPath = self.resolvedPathCache[fromId]?.path ?? self.offlineFilePath(for: fromId)
            let nextLocalUrlForAnalysis = nextURL

            // Resolve AnalysisV2 off MainActor (RAM -> Disk -> optional fast local analysis)
            var fromAnalysisObj = await TrackAnalyzer.shared.cached(fromId, effectiveKey: fromEffKey)
            if fromAnalysisObj == nil, let p = fromCachedLocalPath, remainingNow >= 6.0, FileManager.default.fileExists(atPath: p) {
                fromAnalysisObj = await TrackAnalyzer.shared.analyze(trackId: fromId, effectiveKey: fromEffKey, fileURL: URL(fileURLWithPath: p), priorityTrack: true)
            }
            var toAnalysisObj = await TrackAnalyzer.shared.cached(toId, effectiveKey: toEffKey)
            if toAnalysisObj == nil, let u = nextLocalUrlForAnalysis, remainingNow >= 6.0 {
                toAnalysisObj = await TrackAnalyzer.shared.analyze(trackId: toId, effectiveKey: toEffKey, fileURL: u, priorityTrack: true)
            }
            let fromAnalysis: AudioAnalysisV2? = await Task.detached(priority: .userInitiated) {
                if fromAnalysisObj != nil {
                    return core.getCachedAudioAnalysis(trackId: fromEffKey) ?? core.getCachedAudioAnalysis(trackId: fromId)
                }
                return core.getCachedAudioAnalysis(trackId: fromEffKey)
            }.value
            let toAnalysis: AudioAnalysisV2? = await Task.detached(priority: .userInitiated) {
                if toAnalysisObj != nil {
                    return core.getCachedAudioAnalysis(trackId: toEffKey) ?? core.getCachedAudioAnalysis(trackId: toId)
                }
                return core.getCachedAudioAnalysis(trackId: toEffKey)
            }.value

            guard !Task.isCancelled,
                  self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen),
                  self.trackLoadGeneration == startGen,
                  self.currentTrack?.id == fromId else { return }

            PerformanceCoordinator.shared.autoMixReadiness.audioReady = true
            PerformanceCoordinator.shared.autoMixReadiness.analysisReady = (fromAnalysis != nil && toAnalysis != nil)
            PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = true
            let toDur = toAnalysis?.durationSec ?? Double(nextTrack.durationSec)

            let manualInput = self.buildManualTransitionInput(fromId: fromId, toId: toId)
            let customRule = TransitionStore.shared.rule(contextId: self.currentContextName, from: fromId, to: toId)
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.requestedPreset =
                customRule?.preset.rawValue ?? (self.smartAutoMixEnabled ? "AutoMix" : "EqualPowerCrossfade")
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.incomingBufferMs =
                nextProgressiveStream?.bufferReadyMs ?? 0

            let fallbackDecision = AutoMixFallbackPlanner.plan(
                hasDspReady: (fromAnalysis != nil && toAnalysis != nil),
                hasIncomingPcmReady: (nextURL != nil || nextProgressiveStream != nil),
                remainingSec: remainingNow,
                requestedDurationSec: customRule?.durationSec(bpm: fromAnalysis?.bpm ?? 124) ?? max(self.crossfadeSec, 2.0)
            )
            if let reason = fallbackDecision.fallbackReason {
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = reason
            }

            let settings = AutoMixSettingsInput(
                enabled: self.crossfadeSec > 0 || self.smartAutoMixEnabled,
                smartAutomixEnabled: self.smartAutoMixEnabled,
                preferredCrossfadeSec: max(fallbackDecision.durationSec, 1.5),
                targetLufs: self.loudnessNormalizationMode.targetLufs,
                preservePitchTempoSync: true,
                maxTempoShiftRatio: 0.08,
                timelineMode: self.autoMixTimelineMode.ffiMode
            )

            let req = TransitionPlanRequest(
                fromTrackId: fromId,
                toTrackId: toId,
                fromAnalysis: fromAnalysis,
                toAnalysis: toAnalysis,
                fromDurationSec: fromDur,
                fromPositionSec: fromPos,
                toDurationSec: toDur,
                settings: settings,
                manualOverride: manualInput,
                accountEpoch: UInt64(self.authGeneration),
                queueGeneration: self.shadowQueueGeneration
            )
            var plan = await Task.detached(priority: .userInitiated) {
                core.planTransition(req: req)
            }.value
            if let nextStream = nextProgressiveStream, plan.inStartSourceSec > 1.0 {
                let requestedCue = plan.inStartSourceSec
                if !nextStream.isSeekable {
                    plan.inStartSourceSec = 0.0
                    PerformanceCoordinator.shared.progressiveDjDiagnostics = ProgressiveDjDiagnosticsSnapshot(
                        requestedCueSec: requestedCue,
                        executedCueSec: 0.0,
                        cueAccuracyMs: 0.0,
                        cuePrepareMs: 0.0,
                        downloadedBytes: 0,
                        incomingBufferMs: nextStream.bufferReadyMs,
                        underruns: 0,
                        fallbackReason: "progressive_stream_not_seekable"
                    )
                } else {
                    var candidates = [requestedCue]
                    for alt in plan.alternativeInCuesSec where alt > 1.0 {
                        if !candidates.contains(where: { abs($0 - alt) < 0.5 }) {
                            candidates.append(alt)
                        }
                    }
                    var preparedResult: FfiProgressiveCueResult?
                    var lastErr: String?
                    for cand in candidates {
                        guard self.trackLoadGeneration == startGen,
                              self.currentTrack?.id == fromId,
                              self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen) else {
                            return
                        }
                        let res = await Task.detached(priority: .userInitiated) {
                            core.seekAndPrebufferProgressiveCue(
                                streamId: nextStream.streamId,
                                targetSec: cand,
                                minBufferMs: 400
                            )
                        }.value
                        if res.accepted {
                            preparedResult = res
                            break
                        } else {
                            lastErr = res.fallbackReason
                        }
                    }
                    guard self.trackLoadGeneration == startGen,
                          self.currentTrack?.id == fromId,
                          self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen) else {
                        return
                    }
                    if let res = preparedResult {
                        plan.inStartSourceSec = res.executedCueSec
                        PerformanceCoordinator.shared.progressiveDjDiagnostics = ProgressiveDjDiagnosticsSnapshot(
                            requestedCueSec: requestedCue,
                            executedCueSec: res.executedCueSec,
                            cueAccuracyMs: res.cueAccuracyMs,
                            cuePrepareMs: res.cuePrepareMs,
                            downloadedBytes: res.downloadedBytes,
                            incomingBufferMs: res.bufferReadyMs,
                            underruns: res.underrunCount,
                            fallbackReason: nil
                        )
                    } else {
                        plan.inStartSourceSec = 0.0
                        PerformanceCoordinator.shared.progressiveDjDiagnostics = ProgressiveDjDiagnosticsSnapshot(
                            requestedCueSec: requestedCue,
                            executedCueSec: 0.0,
                            cueAccuracyMs: 0.0,
                            cuePrepareMs: 0.0,
                            downloadedBytes: 0,
                            incomingBufferMs: nextStream.bufferReadyMs,
                            underruns: 0,
                            fallbackReason: lastErr ?? "progressive_cue_seek_failed"
                        )
                    }
                }
            }

            self.activeTransitionCue = AutoMixCueInfo(
                outStartSourceSec: plan.outStartSourceSec,
                durationSec: plan.durationSec,
                strategy: Self.strategyLabel(plan.strategy),
                isScheduled: true,
                fromBpm: plan.fromBpm,
                toBpm: plan.toBpm,
                fromCamelot: plan.fromCamelot,
                toCamelot: plan.toCamelot,
                fallbackReason: plan.fallbackReason,
                incomingTrackId: toId
            )
            let bakedDsp = self.bakeDspCurve(for: plan.fxStyle, steps: 64)
            let onHandoffStart: () -> Void = { [weak self] in
                guard let self,
                      self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen),
                      self.trackLoadGeneration == startGen,
                      self.currentTrack?.id == fromId else { return }

                _ = self.autoMixCoordinator.markMixing(transitionId: prepTransitionId, trackLoadGeneration: startGen)
                _ = self.autoMixCoordinator.markCompleted(transitionId: prepTransitionId, trackLoadGeneration: startGen)
                self.trackLoadGeneration += 1
                let playedSec = max(fromPos, plan.outStartSourceSec)
                if playedSec > 1.0 {
                    #if DEBUG
                    if !self.isQASessionActive {
                        self.totalListeningSeconds += min(playedSec, 3600.0)
                        UserDefaults.standard.set(self.totalListeningSeconds, forKey: "flowly_listening_seconds")
                    }
                    #else
                    self.totalListeningSeconds += min(playedSec, 3600.0)
                    UserDefaults.standard.set(self.totalListeningSeconds, forKey: "flowly_listening_seconds")
                    #endif
                }
                if ctx.isWave {
                    if core.waveQueueFeedback(kind: "trackFinished", trackId: fromId, playedSec: playedSec) {
                        PerformanceCoordinator.shared.waveDiagnostics.feedbackQueuedCount += 1
                    }
                }
                self.reportPlayInBackground(
                    track: fromTrack,
                    playedSec: playedSec,
                    finished: true,
                    apiContext: ctx,
                    skipRotorQueue: ctx.isWave
                )

                if let nextIdx = self.queue.firstIndex(where: { $0.id == toId }) {
                    self.currentQueueIndex = nextIdx
                    if nextIdx > self.committedFrontierIndex {
                        self.committedFrontierIndex = nextIdx
                    }
                    self.history = Array(self.queue[max(0, nextIdx - 50)..<nextIdx])
                }
                self.previousArtwork = self.currentArtwork
                self.currentTrack = nextTrack
                self.recordRealPlay(nextTrack)
                self.uncutStatus = (self.resolvedPathCache[toId]?.isClean == true) ? .confirmedUncut : .unknownOriginal
                self.activeTransitionCue = nil
                self.shadowPlanUpgradedKey = nil
                self.trackStartedAtMonotonic = CACurrentMediaTime()
                PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
                self.manualPinnedTrackIds.remove(toId)
                self.deferredTrackCounts.removeValue(forKey: toId)
                self.currentBpm = toAnalysis?.bpm
                self.isCurrentLiked = self.isLiked(toId)
                if self.loudnessNormalizationEnabled {
                    let gainDb = (20.0 * log10(max(plan.incomingGainLinear, 1e-4)) * 10.0).rounded() / 10.0
                    let headroom = toAnalysis?.samplePeakDb.map { (-($0 + gainDb) * 10.0).rounded() / 10.0 }
                    PerformanceCoordinator.shared.loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot(
                        integratedLufs: toAnalysis?.integratedLufs,
                        targetLufs: self.loudnessNormalizationMode.targetLufs,
                        appliedGainDb: gainDb,
                        peakHeadroomDb: headroom,
                        normalizationState: toAnalysis?.integratedLufs != nil ? "Applied (AutoMix)" : "Fallback",
                        fallbackReason: toAnalysis?.integratedLufs == nil ? "Loudness not cached" : nil
                    )
                } else {
                    PerformanceCoordinator.shared.loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot(
                        integratedLufs: toAnalysis?.integratedLufs,
                        targetLufs: self.loudnessNormalizationMode.targetLufs,
                        appliedGainDb: 0.0,
                        peakHeadroomDb: toAnalysis?.samplePeakDb.map { -$0 },
                        normalizationState: "Disabled",
                        fallbackReason: nil
                    )
                }
                if let details = self.audioEngine.activeAudioDetails {
                    self.activeAudioBadge = details.categoryLabel
                }
                self.artworkTask?.cancel()
                self.artworkGeneration &+= 1
                let artGen = self.artworkGeneration
                let handoffDuration = self.audioEngine.durationSec > 0 ? self.audioEngine.durationSec : Double(nextTrack.durationSec)
                let handoffElapsed = max(self.audioEngine.currentTimeSec, plan.inStartSourceSec)
                self.nowPlaying.resetForTrackSwitch(
                    trackId: toId,
                    generation: artGen,
                    title: nextTrack.title,
                    artist: nextTrack.artist,
                    album: nextTrack.album,
                    duration: handoffDuration,
                    elapsed: handoffElapsed,
                    isPlaying: true,
                    playbackRate: self.audioEngine.basePlaybackRate,
                    isLiked: self.isLiked(toId)
                )
                self.artworkTask = Task { await self.loadArtwork(for: nextTrack, generation: artGen) }
                self.lyricsTask?.cancel()
                self.lyricsGeneration &+= 1
                self.currentLyricsDocument = nil
                self.lyricsUserOffsetMs = 0
                self.translatedLines = []
                self.showLyricsTranslation = false
                self.videoshotTask?.cancel()
                self.currentVideoshotURL = nextTrack.backgroundVideoUrl.flatMap(URL.init(string:))
                if self.videoshotsEnabled && self.currentVideoshotURL == nil {
                    self.videoshotTask = Task { await self.loadVideoshot(for: nextTrack, generation: artGen) }
                }
                self.nowPlaying.update(
                    trackId: toId,
                    generation: artGen,
                    title: nextTrack.title,
                    artist: nextTrack.artist,
                    album: nextTrack.album,
                    duration: handoffDuration,
                    elapsed: handoffElapsed,
                    isPlaying: true,
                    playbackRate: self.audioEngine.basePlaybackRate,
                    artwork: self.currentArtwork,
                    clearArtwork: self.currentArtwork == nil,
                    isLiked: self.isLiked(toId)
                )
                self.saveState()
                self.preloadNextTrack()

                if let nextStream = nextProgressiveStream {
                    self.startProgressiveStreamObserver(
                        streamInfo: nextStream,
                        track: nextTrack,
                        isClean: false,
                        expectedGen: self.trackLoadGeneration
                    )
                }

                if isWaveCtx, self.isWaveConfirmedActive, let toTrack = self.currentTrack {
                    self.sendWaveTrackStartedFeedback(core: core, track: toTrack)
                }
            }

            var scheduled = false
            let pairKey = "\(fromId)->\(toId)"
            let isComplexRecipe = plan.recipe.loopMode != .none
                || plan.recipe.echoTailWet > 0.01
                || plan.recipe.reverbWashWet > 0.01
                || plan.recipe.dropSwapActive
                || plan.recipe.fxStyle == .vinylBrake
                || abs(plan.targetTempoRatio - 1.0) > 0.004
            if PerformanceCoordinator.shared.experimentalPreRenderAutoMixEnabled,
               isComplexRecipe,
               nextProgressiveStream == nil,
               let nextURL,
               let cached = self.cachedPreRenderedTransition,
               cached.key == pairKey,
               abs(cached.rendered.outStartSec - plan.outStartSourceSec) < 0.1 {
                scheduled = self.audioEngine.scheduleHybridPreRenderedTransition(
                    rendered: cached.rendered,
                    toURL: nextURL,
                    plan: plan,
                    applyLoudnessNormalization: self.loudnessNormalizationEnabled,
                    onTransitionStart: onHandoffStart
                )
                if !scheduled {
                    PerformanceCoordinator.shared.preRenderBenchmark.prerenderFallbackCount += 1
                    PerformanceCoordinator.shared.preRenderBenchmark.lastMode = "Fallback (Real-time)"
                }
            } else if PerformanceCoordinator.shared.experimentalPreRenderAutoMixEnabled, isComplexRecipe {
                PerformanceCoordinator.shared.preRenderBenchmark.prerenderFallbackCount += 1
                PerformanceCoordinator.shared.preRenderBenchmark.lastMode = "Fallback (Not ready)"
            }

            if !scheduled {
                scheduled = self.audioEngine.scheduleAutoMixTransition(
                    url: nextURL,
                    incomingStream: nextProgressiveStream,
                    incomingDurationSec: Double(nextTrack.durationSec),
                    plan: plan,
                    bakedFrames: bakedDsp,
                    outgoingBeatGridSec: fromAnalysis?.beatGridSec ?? [],
                    applyLoudnessNormalization: self.loudnessNormalizationEnabled,
                    onTransitionStart: onHandoffStart
                )
            }

            if scheduled {
                _ = self.autoMixCoordinator.markScheduled(transitionId: prepTransitionId, trackLoadGeneration: startGen)
            }

            if !scheduled {
                var recoveredSchedule = false
                if nextProgressiveStream != nil || nextURL != nil {
                    let livePos = self.audioEngine.liveCurrentTimeSec()
                    let rem = fromDur - livePos
                    let allowImmediate = AutoMixTransitionCoordinator.shouldAllowImmediateRecovery(
                        livePos: livePos,
                        fromDur: fromDur,
                        plannedOutStartSec: plan.outStartSourceSec,
                        crossfadeLeadSec: self.audioEngine.crossfadeLeadSec
                    )
                    if rem > 0.25 && allowImmediate {
                        let immediateDur = min(max(self.crossfadeSec, 2.0), max(0.2, rem - 0.12))
                        var immediatePlan = plan
                        immediatePlan.strategy = .smoothFade
                        immediatePlan.outStartSourceSec = livePos + 0.08
                        immediatePlan.durationSec = immediateDur
                        immediatePlan.fallbackReason = plan.fallbackReason ?? "Immediate stream handoff"
                        recoveredSchedule = self.audioEngine.scheduleAutoMixTransition(
                            url: nextURL,
                            incomingStream: nextProgressiveStream,
                            incomingDurationSec: Double(nextTrack.durationSec),
                            plan: immediatePlan,
                            outgoingBeatGridSec: fromAnalysis?.beatGridSec ?? [],
                            applyLoudnessNormalization: self.loudnessNormalizationEnabled
                        ) { [weak self] in
                            guard let self,
                                  self.autoMixCoordinator.isValid(transitionId: prepTransitionId, trackLoadGeneration: startGen),
                                  self.trackLoadGeneration == startGen,
                                  self.currentTrack?.id == fromId else { return }
                            _ = self.autoMixCoordinator.markMixing(transitionId: prepTransitionId, trackLoadGeneration: startGen)
                            _ = self.autoMixCoordinator.markCompleted(transitionId: prepTransitionId, trackLoadGeneration: startGen)
                            self.trackLoadGeneration += 1
                            if let nextIdx = self.queue.firstIndex(where: { $0.id == toId }) {
                                self.currentQueueIndex = nextIdx
                                if nextIdx > self.committedFrontierIndex {
                                    self.committedFrontierIndex = nextIdx
                                }
                                self.history = Array(self.queue[max(0, nextIdx - 50)..<nextIdx])
                            }
                            self.previousArtwork = self.currentArtwork
                            self.currentTrack = nextTrack
                            self.uncutStatus = (self.resolvedPathCache[toId]?.isClean == true) ? .confirmedUncut : .unknownOriginal
                            self.activeTransitionCue = nil
                            self.shadowPlanUpgradedKey = nil
                            self.trackStartedAtMonotonic = CACurrentMediaTime()
                            PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = false
                            self.isCurrentLiked = self.isLiked(toId)
                            self.artworkTask?.cancel()
                            self.artworkGeneration &+= 1
                            let artGen = self.artworkGeneration
                            let recDur = self.audioEngine.durationSec > 0 ? self.audioEngine.durationSec : Double(nextTrack.durationSec)
                            let recElapsed = max(self.audioEngine.currentTimeSec, immediatePlan.inStartSourceSec)
                            self.nowPlaying.resetForTrackSwitch(
                                trackId: toId,
                                generation: artGen,
                                title: nextTrack.title,
                                artist: nextTrack.artist,
                                album: nextTrack.album,
                                duration: recDur,
                                elapsed: recElapsed,
                                isPlaying: true,
                                playbackRate: self.audioEngine.basePlaybackRate,
                                isLiked: self.isCurrentLiked
                            )
                            self.artworkTask = Task { await self.loadArtwork(for: nextTrack, generation: artGen) }
                            self.nowPlaying.update(
                                trackId: toId,
                                generation: artGen,
                                title: nextTrack.title,
                                artist: nextTrack.artist,
                                album: nextTrack.album,
                                duration: recDur,
                                elapsed: recElapsed,
                                isPlaying: true,
                                playbackRate: self.audioEngine.basePlaybackRate,
                                artwork: self.currentArtwork,
                                clearArtwork: self.currentArtwork == nil,
                                isLiked: self.isCurrentLiked
                            )
                            if let nextStream = nextProgressiveStream {
                                self.startProgressiveStreamObserver(
                                    streamInfo: nextStream,
                                    track: nextTrack,
                                    isClean: false,
                                    expectedGen: self.trackLoadGeneration
                                )
                            }
                            self.saveState()
                            self.preloadNextTrack()
                        }
                    }
                }
                if recoveredSchedule {
                    _ = self.autoMixCoordinator.markScheduled(transitionId: prepTransitionId, trackLoadGeneration: startGen)
                }
                if !recoveredSchedule {
                    if let sid = nextProgressiveStream?.streamId, sid > 0 {
                        Task.detached(priority: .utility) { core.releaseProgressiveStream(streamId: sid) }
                    }
                    prepStatus = "fallback"
                    prepCancelReason = PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason ?? "schedule_failed"
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelReason = prepCancelReason
                    _ = self.autoMixCoordinator.markFallback(
                        transitionId: prepTransitionId,
                        trackLoadGeneration: startGen,
                        reason: prepCancelReason ?? "schedule_failed"
                    )
                    // Safe legacy rollback only if we are already inside crossfadeLeadSec; otherwise onApproachingEnd will handle
                    if (fromDur - self.audioEngine.liveCurrentTimeSec()) <= self.audioEngine.crossfadeLeadSec {
                        self.audioEngine.markApproachingTransitionStarted()
                        await self.playNext(finished: true, useCrossfade: true)
                    }
                }
            }
        }
        autoMixPrepTask = task
        await task.value
    }

    private func resolveCachedNormalizationGain(for trackId: String, effectiveKey: String? = nil) async -> Float {
        let targetLufs = loudnessNormalizationMode.targetLufs
        let cached = await TrackAnalyzer.shared.cached(trackId, effectiveKey: effectiveKey)
        guard loudnessNormalizationEnabled else {
            PerformanceCoordinator.shared.loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot(
                integratedLufs: cached?.integratedLufs,
                targetLufs: targetLufs,
                appliedGainDb: 0.0,
                peakHeadroomDb: cached?.samplePeakDb.map { -$0 },
                normalizationState: "Disabled",
                fallbackReason: nil
            )
            return 1.0
        }

        guard let analysis = cached,
              analysis.loudnessReliability != .unavailable,
              let lufs = analysis.integratedLufs,
              lufs.isFinite else {
            PerformanceCoordinator.shared.loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot(
                integratedLufs: nil,
                targetLufs: targetLufs,
                appliedGainDb: 0.0,
                peakHeadroomDb: nil,
                normalizationState: "Fallback",
                fallbackReason: cached == nil ? "Analysis not yet cached" : "Loudness unavailable"
            )
            return 1.0
        }

        var gainDb = min(max(targetLufs - lufs, -15.0), 6.0)
        var headroomDb = 1.0
        if let peakDb = analysis.samplePeakDb, peakDb.isFinite {
            let maxSafeGainDb = (-1.0 - headroomDb) - peakDb
            if gainDb > maxSafeGainDb {
                gainDb = min(max(maxSafeGainDb, -15.0), 6.0)
                headroomDb = max(-1.0 - (peakDb + gainDb), 0.5)
            }
        }
        let roundedDb = (gainDb * 10.0).rounded() / 10.0
        let headroom = analysis.samplePeakDb.map { ((-($0 + roundedDb)) * 10.0).rounded() / 10.0 } ?? headroomDb
        PerformanceCoordinator.shared.loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot(
            integratedLufs: lufs,
            targetLufs: targetLufs,
            appliedGainDb: roundedDb,
            peakHeadroomDb: headroom,
            normalizationState: "Applied",
            fallbackReason: nil
        )
        return Float(min(max(pow(10.0, gainDb / 20.0), 0.18), 2.0))
    }

    func evaluateSmartQueueIfNeeded() {
        smartQueueTask?.cancel()
        PerformanceCoordinator.shared.smartQueueDiagnostics.smartMixEnabled = smartMixQueueEnabled
        guard smartMixQueueEnabled, !shuffleEnabled, let core else {
            PerformanceCoordinator.shared.smartQueueDiagnostics.state = shuffleEnabled ? "Disabled (Shuffle)" : "Disabled"
            return
        }
        let isProtectedAlbum: Bool = {
            if case .album = playbackContext { return true }
            return false
        }()
        if playbackContext.isWave || isProtectedAlbum {
            PerformanceCoordinator.shared.smartQueueDiagnostics.state = "Protected"
            PerformanceCoordinator.shared.smartQueueDiagnostics.candidateSource = "Protected (\(playbackContext.redactedType))"
            PerformanceCoordinator.shared.smartQueueDiagnostics.fallbackReason = playbackContext.isWave ? "Rotor Wave order preserved" : "Album order preserved"
            return
        }
        guard audioEngine.transitionState != .scheduled && audioEngine.transitionState != .mixing else {
            return
        }
        guard let current = currentTrack,
              let idx = resolvedCurrentQueueIndex,
              idx >= committedFrontierIndex,
              idx + 2 < queue.count else {
            return
        }

        let perf = PerformanceCoordinator.shared
        let windowSize: UInt32 = (perf.profile == .normal && !perf.isLowPowerMode) ? 12 : 4
        let lookahead: UInt32 = (perf.profile == .normal && !perf.isLowPowerMode) ? 3 : 1
        let pinned = manualPinnedTrackIds
        let tailTracks = Array(queue[(idx + 1)...])
        let windowCount = min(tailTracks.count, Int(windowSize))
        let isStratified = tailTracks.count > windowCount
        let candidateSourceLabel = isStratified
            ? "Full Collection Stratified (\(tailTracks.count))"
            : "Queue Window (\(tailTracks.count))"

        let analyzedIds = Set(UserDefaults.standard.stringArray(forKey: "flowly_analyzed_track_ids") ?? [])

        // Form a representative candidate pool across the entire remaining collection
        // BEFORE applying the bounded Smart Queue window.
        let representativeTracks: [FfiTrack] = {
            guard isStratified else { return tailTracks }
            var selected: [FfiTrack] = []
            selected.reserveCapacity(windowCount)
            var seenIds = Set<String>()
            // 1. Preserve manually pinned Play Next tracks at front
            for t in tailTracks where pinned.contains(t.id) {
                if selected.count < windowCount, seenIds.insert(t.id).inserted {
                    selected.append(t)
                }
            }
            // 2. Prioritize up to half of window from already-analyzed tracks across the collection
            let analyzedTarget = max(0, (windowCount - selected.count) / 2)
            if analyzedTarget > 0 && !analyzedIds.isEmpty {
                let analyzedPool = tailTracks.filter { analyzedIds.contains($0.id) && !seenIds.contains($0.id) }
                if !analyzedPool.isEmpty {
                    let takeCount = min(analyzedTarget, analyzedPool.count)
                    for step in 0..<takeCount {
                        let start = step * analyzedPool.count / takeCount
                        let end = max(start + 1, (step + 1) * analyzedPool.count / takeCount)
                        let t = analyzedPool[Int.random(in: start..<end)]
                        if seenIds.insert(t.id).inserted {
                            selected.append(t)
                        }
                    }
                }
            }
            // 3. Stratified sampling across the entire remaining collection for discovery
            let remainingSlots = windowCount - selected.count
            if remainingSlots > 0 {
                for stratum in 0..<remainingSlots {
                    let start = stratum * tailTracks.count / remainingSlots
                    let end = max(start + 1, (stratum + 1) * tailTracks.count / remainingSlots)
                    let idxPick = Int.random(in: start..<end)
                    let t = tailTracks[idxPick]
                    if seenIds.insert(t.id).inserted {
                        selected.append(t)
                    }
                }
            }
            // 4. Top up if duplicates occurred
            if selected.count < windowCount {
                for t in tailTracks where seenIds.insert(t.id).inserted {
                    selected.append(t)
                    if selected.count >= windowCount { break }
                }
            }
            return selected
        }()

        let qGen = queueGeneration
        let epoch = UInt64(authGeneration)
        let fromId = current.id
        let fromArtist = current.artist
        let fromDur = audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(current.durationSec)
        let deferred = deferredTrackCounts
        let recentArtists = history.suffix(4).map(\.artist)
        let recentIds = history.suffix(6).map(\.id)
        let settings = AutoMixSettingsInput(
            enabled: crossfadeSec > 0 || smartAutoMixEnabled,
            smartAutomixEnabled: smartAutoMixEnabled,
            preferredCrossfadeSec: max(crossfadeSec, 2.0),
            targetLufs: loudnessNormalizationMode.targetLufs,
            preservePitchTempoSync: true,
            maxTempoShiftRatio: 0.06,
            timelineMode: autoMixTimelineMode.ffiMode
        )

        smartQueueTask = Task.detached(priority: .utility) { [weak self] in
            guard !Task.isCancelled else { return }
            let curAnalysis = core.getCachedAudioAnalysis(trackId: fromId)
            var candidates: [MixCandidateInput] = []
            candidates.reserveCapacity(representativeTracks.count)
            for (i, t) in representativeTracks.enumerated() {
                if Task.isCancelled { return }
                let a = core.getCachedAudioAnalysis(trackId: t.id)
                candidates.append(MixCandidateInput(
                    trackId: t.id,
                    artist: t.artist,
                    originalIndex: UInt32(i),
                    analysis: a,
                    durationSec: a?.durationSec ?? Double(t.durationSec),
                    isManualPinned: pinned.contains(t.id),
                    deferredCount: deferred[t.id] ?? 0
                ))
            }
            let req = SmartQueueRequest(
                currentTrackId: fromId,
                currentArtist: fromArtist,
                currentAnalysis: curAnalysis,
                currentDurationSec: fromDur,
                candidates: candidates,
                recentArtists: recentArtists,
                recentTrackIds: recentIds,
                settings: settings,
                weights: nil,
                windowSize: windowSize,
                lookaheadDepth: lookahead,
                accountEpoch: epoch,
                queueGeneration: qGen,
                isProtectedContext: false
            )
            let decision = core.planSmartQueue(req: req)
            guard !Task.isCancelled else { return }
            let idxCount = await TrackAnalyzer.shared.knownAnalyzedTrackIds().count

            await MainActor.run { [weak self] in
                guard let self,
                      self.smartMixQueueEnabled,
                      self.queueGeneration == qGen,
                      self.currentTrack?.id == fromId,
                      self.audioEngine.transitionState != .scheduled,
                      self.audioEngine.transitionState != .mixing,
                      let curIdx = self.queue.firstIndex(where: { $0.id == fromId }) else { return }

                if let selectedId = decision.selectedTrackId,
                   decision.selectedOriginalIndex > 0,
                   curIdx + 1 < self.queue.count {
                    let currentNextId = self.queue[curIdx + 1].id
                    if currentNextId != selectedId && !self.manualPinnedTrackIds.contains(currentNextId) {
                        self.deferredTrackCounts[currentNextId, default: 0] += 1
                    }
                    self.deferredTrackCounts.removeValue(forKey: selectedId)

                    let tail = Array(self.queue[(curIdx + 1)...])
                    let tailIds = (self.queueEntryIds.count == self.queue.count)
                        ? Array(self.queueEntryIds[(curIdx + 1)...])
                        : tail.map { _ in UUID().uuidString }
                    var map: [String: (FfiTrack, String)] = [:]
                    for (t, eid) in zip(tail, tailIds) {
                        if map[t.id] == nil {
                            map[t.id] = (t, eid)
                        }
                    }
                    var newTail: [FfiTrack] = []
                    var newTailIds: [String] = []
                    newTail.reserveCapacity(tail.count)
                    newTailIds.reserveCapacity(tail.count)
                    for id in decision.reorderedTrackIds {
                        if let pair = map.removeValue(forKey: id) {
                            newTail.append(pair.0)
                            newTailIds.append(pair.1)
                        }
                    }
                    for (t, eid) in zip(tail, tailIds) where map[t.id] != nil {
                        newTail.append(t)
                        newTailIds.append(eid)
                    }
                    if newTail.count == tail.count {
                        self.queue.replaceSubrange((curIdx + 1)..., with: newTail)
                        if self.queueEntryIds.count == self.queue.count {
                            self.queueEntryIds.replaceSubrange((curIdx + 1)..., with: newTailIds)
                        }
                        self.hydrateUpcomingPlaceholders(aroundIndex: curIdx + 1)
                        self.scheduleShadowTransitionPlanIfPossible()
                    }
                }

                let sel = decision.selectedScore
                let orig = decision.originalNextScore
                let hitCount = Int(decision.analyzedCandidateCount)
                let missCount = max(0, Int(decision.candidateCount) - hitCount)
                let missingReason = missCount > 0 ? "Not yet played/preloaded (\(missCount)/\(decision.candidateCount))" : "—"
                let totalCol = max(self.displayedLikedCount, self.queue.count, 1)
                let coveragePct = min(100.0, (Double(idxCount) / Double(totalCol) * 100.0))
                PerformanceCoordinator.shared.smartQueueDiagnostics = SmartQueueDiagnosticsSnapshot(
                    smartMixEnabled: true,
                    state: decision.fallbackReason != nil ? "Fallback" : "Active",
                    candidateCount: Int(decision.candidateCount),
                    analyzedCandidateCount: hitCount,
                    compatibleCandidateCount: Int(decision.compatibleCandidateCount),
                    analyzedIndexCount: idxCount,
                    musicalIndexCoveragePct: coveragePct,
                    musicalTransitionSharePct: Self.computeMusicalTransitionSharePct(),
                    analysisCacheHitCount: hitCount,
                    analysisCacheMissCount: missCount,
                    missingAnalysisReasons: missingReason,
                    selectedCandidatePos: Int(decision.selectedOriginalIndex) + 1,
                    compatibilityScore: sel?.totalScore,
                    compatibilityConfidence: sel?.confidence,
                    tempoScore: sel?.tempoScore,
                    harmonicScore: sel?.harmonicScore,
                    energyScore: sel?.energyScore,
                    originalNextScore: orig?.totalScore,
                    predictedStrategy: sel.map { Self.strategyLabel($0.predictedStrategy) } ?? "—",
                    executedStrategy: PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedStrategy,
                    selectionReason: decision.selectionReason,
                    candidateSource: candidateSourceLabel,
                    planningLatencyUs: decision.planningTimeUs,
                    fallbackReason: decision.fallbackReason
                )
                self.updateShuffleDiagnostics()
            }
        }
    }

    private func buildManualTransitionInput(fromId: String, toId: String) -> ManualTransitionInput? {
        TransitionStore.shared
            .rule(contextId: currentContextName, from: fromId, to: toId)
            .map { rule in
                let vol: TransitionVolumeProfile = switch rule.volumeCurve {
                case .smooth: .smooth
                case .overlap: .overlap
                case .fade: .fade
                }
                let eq: TransitionEqPlanMode = switch rule.eqMode {
                case .centerBassSwap: .centerBassSwap
                case .earlyBassSwap: .earlyBassSwap
                case .lateBassSwap: .lateBassSwap
                case .none: .none
                }
                let flt: TransitionFilterMode = switch rule.effectMode {
                case .none: .none
                case .lowPass: .lowPass
                case .highPass: .highPass
                }
                let style = Self.ffiFxStyle(for: rule.preset)
                return ManualTransitionInput(
                    bars: UInt32(max(rule.bars, 1)),
                    outShiftSec: rule.outShiftSec,
                    inShiftSec: rule.inShiftSec,
                    volumeCurve: vol,
                    eqMode: eq,
                    filterMode: flt,
                    fxStyle: style,
                    bpmSyncEnabled: rule.effectiveBpmMode != .off
                )
            }
    }

    static func ffiFxStyle(for preset: TransitionPreset) -> TransitionFxStyle {
        switch preset {
        case .auto: return .smoothFade
        case .fade: return .smoothFade
        case .rise: return .rise
        case .blend: return .bassSwap
        case .bassSwap: return .bassSwap
        case .bassCut: return .bassCut
        case .filterCut: return .filterCut
        case .muffle: return .muffle
        case .vinylBrake: return .vinylBrake
        case .tapeWhoosh: return .tapeWhoosh
        case .cleanWhip: return .cleanWhip
        case .echoTail: return .echoTail
        }
    }

    static func transitionPreset(for style: TransitionFxStyle) -> TransitionPreset {
        switch style {
        case .smoothFade: return .fade
        case .rise: return .rise
        case .muffle: return .muffle
        case .bassSwap: return .bassSwap
        case .bassCut: return .bassCut
        case .filterCut: return .filterCut
        case .vinylBrake: return .vinylBrake
        case .tapeWhoosh: return .tapeWhoosh
        case .cleanWhip: return .cleanWhip
        case .echoTail: return .echoTail
        }
    }

    func bakeDspCurve(for style: TransitionFxStyle, steps: UInt32 = 64) -> [FfiDspFrame] {
        core?.bakeDspCurve(style: style, steps: steps) ?? []
    }

    func recommendDspPreset(from: TrackAudioAnalysis?, to: TrackAudioAnalysis?) -> TransitionPreset {
        guard let core else { return .auto }
        let f = from.map { core.getCachedAudioAnalysis(trackId: $0.trackId) } ?? nil
        let t = to.map { core.getCachedAudioAnalysis(trackId: $0.trackId) } ?? nil
        let style = core.recommendDspPreset(fromAnalysis: f, toAnalysis: t)
        return Self.transitionPreset(for: style)
    }

    private func scheduleShadowTransitionPlanIfPossible() {
        if audioEngine.transitionState == .mixing || audioEngine.transitionState == .scheduled {
            return
        }
        shadowPlanTask?.cancel()
        guard let core,
              let current = currentTrack,
              let idx = queue.firstIndex(where: { $0.id == current.id }),
              idx + 1 < queue.count else {
            return
        }
        let nextTrack = queue[idx + 1]
        let pairKey = "\(current.id)->\(nextTrack.id)"
        if let existingCue = activeTransitionCue,
           existingCue.incomingTrackId == nextTrack.id,
           shadowPlanUpgradedKey == pairKey {
            return
        }
        let fromId = current.id
        let toId = nextTrack.id
        let fromEffKey = effectiveAnalysisKey(for: fromId)
        let toEffKey = effectiveAnalysisKey(for: toId)
        let fromDur = audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(current.durationSec)
        let fromPos = audioEngine.liveCurrentTimeSec()
        let toDur = Double(nextTrack.durationSec)
        let gen = shadowQueueGeneration
        let epoch = UInt64(authGeneration)
        let startedAt = trackStartedAtMonotonic > 0 ? trackStartedAtMonotonic : CACurrentMediaTime()
        let tPlanStart = CACurrentMediaTime()

        let manualInput = buildManualTransitionInput(fromId: fromId, toId: toId)

        let settings = AutoMixSettingsInput(
            enabled: crossfadeSec > 0 || smartAutoMixEnabled,
            smartAutomixEnabled: smartAutoMixEnabled,
            preferredCrossfadeSec: max(crossfadeSec, 2.0),
            targetLufs: loudnessNormalizationMode.targetLufs,
            preservePitchTempoSync: true,
            maxTempoShiftRatio: 0.06,
            timelineMode: autoMixTimelineMode.ffiMode
        )

        shadowPlanTask = Task.detached(priority: .userInitiated) { [weak self] in
            guard !Task.isCancelled else { return }
            let tAnalysis0 = CACurrentMediaTime()
            let fromAnalysis = core.getCachedAudioAnalysis(trackId: fromEffKey)
            let toAnalysis = core.getCachedAudioAnalysis(trackId: toEffKey)
            let analysisMs = (CACurrentMediaTime() - tAnalysis0) * 1000.0
            guard !Task.isCancelled else { return }

            let req = TransitionPlanRequest(
                fromTrackId: fromId,
                toTrackId: toId,
                fromAnalysis: fromAnalysis,
                toAnalysis: toAnalysis,
                fromDurationSec: fromDur,
                fromPositionSec: fromPos,
                toDurationSec: toDur,
                settings: settings,
                manualOverride: manualInput,
                accountEpoch: epoch,
                queueGeneration: gen
            )
            let tPlanner0 = CACurrentMediaTime()
            let plan = core.planTransition(req: req)
            let plannerMs = (CACurrentMediaTime() - tPlanner0) * 1000.0
            let timeToPlanMs = (CACurrentMediaTime() - tPlanStart) * 1000.0
            guard !Task.isCancelled else { return }

            await MainActor.run { [weak self] in
                guard let self, self.shadowQueueGeneration == gen, self.currentTrack?.id == fromId else { return }
                let hasBothAnalyses = (fromAnalysis != nil && toAnalysis != nil)
                if hasBothAnalyses {
                    self.shadowPlanUpgradedKey = pairKey
                }
                PerformanceCoordinator.shared.autoMixReadiness.analysisReady = hasBothAnalyses
                PerformanceCoordinator.shared.autoMixReadiness.transitionPlanReady = true
                self.activeTransitionCue = AutoMixCueInfo(
                    outStartSourceSec: plan.outStartSourceSec,
                    durationSec: plan.durationSec,
                    strategy: Self.strategyLabel(plan.strategy),
                    isScheduled: self.audioEngine.transitionState == .scheduled || self.audioEngine.transitionState == .mixing,
                    fromBpm: plan.fromBpm,
                    toBpm: plan.toBpm,
                    fromCamelot: plan.fromCamelot,
                    toCamelot: plan.toCamelot,
                    fallbackReason: plan.fallbackReason,
                    incomingTrackId: toId
                )
                let publishMs = (CACurrentMediaTime() - startedAt) * 1000.0
                let isNextCached = self.offlineFilePath(for: toId) != nil || self.resolvedPathCache[toId] != nil
                let minLeadSec: Double = isNextCached ? 8.0 : 15.0
                let idealLead = max((fromDur - plan.outStartSourceSec) + (isNextCached ? 3.5 : 8.0), minLeadSec)
                self.audioEngine.transitionPrepLeadSec = min(idealLead, max(fromDur - 4.0, 8.0))
                PerformanceCoordinator.shared.shadowTransitionDiagnostics = ShadowTransitionDiagnosticsSnapshot(
                    fromTrackId: plan.fromTrackId,
                    toTrackId: plan.toTrackId,
                    strategy: Self.strategyLabel(plan.strategy),
                    fromBpm: plan.fromBpm,
                    toBpm: plan.toBpm,
                    targetTempoRatio: plan.targetTempoRatio,
                    keyCompatibility: Self.keyCompatLabel(plan.keyCompatibility),
                    fromCamelot: plan.fromCamelot,
                    toCamelot: plan.toCamelot,
                    outStartSourceSec: plan.outStartSourceSec,
                    outEndSourceSec: plan.outEndSourceSec,
                    inStartSourceSec: plan.inStartSourceSec,
                    durationSec: plan.durationSec,
                    durationBars: plan.durationBars,
                    confidence: plan.confidence,
                    fallbackReason: plan.fallbackReason,
                    planningTimeUs: plan.planningTimeUs,
                    analysisMs: analysisMs,
                    plannerMs: plannerMs,
                    timeToPlanMs: timeToPlanMs,
                    timelinePublishMs: publishMs,
                    cacheHit: plan.planningTimeUs < 50
                )
                self.maybeStartBackgroundPreRender(fromId: fromId, toId: toId, plan: plan)
            }
        }
    }

    private func maybeStartBackgroundPreRender(fromId: String, toId: String, plan: TransitionPlan) {
        let perf = PerformanceCoordinator.shared
        guard perf.experimentalPreRenderAutoMixEnabled,
              let core else { return }

        let isComplex = plan.recipe.loopMode != .none
            || plan.recipe.echoTailWet > 0.01
            || plan.recipe.reverbWashWet > 0.01
            || plan.recipe.dropSwapActive
            || plan.recipe.fxStyle == .vinylBrake
            || abs(plan.targetTempoRatio - 1.0) > 0.004
        guard isComplex, plan.durationSec > 0.25 else { return }

        let fromPath = offlineFilePath(for: fromId) ?? resolvedPathCache[fromId]?.path
        let toPath = offlineFilePath(for: toId) ?? resolvedPathCache[toId]?.path
        guard let fromPath, let toPath else { return }

        let pairKey = "\(fromId)->\(toId)"
        if cachedPreRenderedTransition?.key == pairKey { return }

        prerenderTask?.cancel()
        let loadGen = trackLoadGeneration
        let renderGen = core.currentPrerenderGeneration()
        prerenderTask = Task.detached(priority: .background) { [weak self] in
            guard !Task.isCancelled else { return }
            let rendered = core.prerenderTransition(
                fromPath: fromPath,
                toPath: toPath,
                plan: plan,
                expectedGeneration: renderGen
            )
            let stats = core.getTransitionPrerenderStats()
            await MainActor.run { [weak self] in
                guard let self,
                      !Task.isCancelled,
                      self.trackLoadGeneration == loadGen,
                      self.currentTrack?.id == fromId else { return }
                PerformanceCoordinator.shared.preRenderBenchmark.cacheBytes = stats.totalBytes
                PerformanceCoordinator.shared.preRenderBenchmark.cacheEntries = stats.entryCount
                if let rendered {
                    self.cachedPreRenderedTransition = (key: pairKey, rendered: rendered)
                    PerformanceCoordinator.shared.preRenderBenchmark.renderTimeMs = rendered.renderTimeMs
                    PerformanceCoordinator.shared.preRenderBenchmark.rtf = rendered.rtf
                    PerformanceCoordinator.shared.preRenderBenchmark.peakDbfs = rendered.peakDbfs
                    PerformanceCoordinator.shared.preRenderBenchmark.maxStepDelta = rendered.maxStepDelta
                }
            }
        }
    }

    private static func strategyLabel(_ s: TransitionStrategy) -> String {
        switch s {
        case .beatBlend: return "Beat Blend"
        case .phraseMix: return "Phrase Mix"
        case .bassSwap: return "Bass Swap"
        case .energyMatch: return "Energy Match"
        case .smoothFade: return "Smooth Fade"
        case .gapless: return "Gapless"
        case .manual: return "Manual"
        }
    }

    private static func keyCompatLabel(_ k: KeyCompatibilityLevel) -> String {
        switch k {
        case .harmonicMatch: return "Harmonic"
        case .energyBoost: return "Energy Boost"
        case .compatible: return "Compatible"
        case .clash: return "Clash"
        case .unknown: return "Unknown"
        }
    }

    private func loadVideoshot(for track: FfiTrack, generation: UInt64) async {
        guard PerformanceCoordinator.shared.shouldPlayVideoArtwork else { return }
        // Music always has priority: defer videoshot fetch until active track loading finishes
        for _ in 0..<8 {
            if !isLoadingTrack && !PerformanceCoordinator.shared.isAutoMixCriticalWindow { break }
            try? await Task.sleep(nanoseconds: 150_000_000)
            if Task.isCancelled || artworkGeneration != generation || currentTrack?.id != track.id { return }
        }
        guard !PerformanceCoordinator.shared.isAutoMixCriticalWindow else { return }
        guard let core, !Task.isCancelled else { return }
        var resolvedURL: URL?

        switch videoshotSourceOrder {
        case "ym_only":
            if let urlStr = await Task.detached(priority: .utility, operation: { core.fetchTrackVideoshot(trackId: track.id) }).value {
                resolvedURL = URL(string: urlStr)
            }
        case "apple_only":
            resolvedURL = await AppleMusicMotionService.shared.fetchMotionURL(artist: track.artist, album: track.album)
        case "apple_ym":
            if let appleURL = await AppleMusicMotionService.shared.fetchMotionURL(artist: track.artist, album: track.album) {
                resolvedURL = appleURL
            } else if let urlStr = await Task.detached(priority: .utility, operation: { core.fetchTrackVideoshot(trackId: track.id) }).value {
                resolvedURL = URL(string: urlStr)
            }
        default: // "ym_apple"
            if let urlStr = await Task.detached(priority: .utility, operation: { core.fetchTrackVideoshot(trackId: track.id) }).value,
               let ymURL = URL(string: urlStr) {
                resolvedURL = ymURL
            } else {
                resolvedURL = await AppleMusicMotionService.shared.fetchMotionURL(artist: track.artist, album: track.album)
            }
        }

        guard !Task.isCancelled,
              artworkGeneration == generation,
              currentTrack?.id == track.id,
              let url = resolvedURL else { return }

        currentVideoshotURL = url
        if videoshotsEnabled {
            nowPlaying.updateAnimatedArtwork(
                trackId: track.id,
                generation: generation,
                videoshotURL: url,
                coverImage: currentArtwork
            )
        }
    }

    private func loadArtwork(for track: FfiTrack, generation: UInt64) async {
        guard let url = URL(string: track.artworkUrl) else {
            guard artworkGeneration == generation, currentTrack?.id == track.id else { return }
            currentArtwork = nil
            coverAccentColor = Color(red: 0.98, green: 0.176, blue: 0.282)
            coverPalette = ArtworkColorExtractor.defaultPalette
            return
        }
        do {
            let (data, _) = try await URLSession.shared.data(from: url)
            guard !Task.isCancelled,
                  artworkGeneration == generation,
                  currentTrack?.id == track.id else { return }
            let decoded: (UIImage, Color, [Color])? = await Task.detached(priority: .userInitiated) {
                guard let raw = UIImage(data: data) else { return nil }
                let prepared = await raw.byPreparingForDisplay() ?? raw
                let accent = ArtworkColorExtractor.extractAccentColor(from: prepared)
                let palette = ArtworkColorExtractor.extractPalette(from: prepared)
                return (prepared, accent, palette)
            }.value
            guard !Task.isCancelled,
                  artworkGeneration == generation,
                  currentTrack?.id == track.id,
                  let (img, accent, palette) = decoded else { return }
            previousArtwork = currentArtwork
            currentArtwork = img
            coverAccentColor = accent
            coverPalette = palette

            nowPlaying.update(
                trackId: track.id,
                generation: generation,
                title: track.title,
                artist: track.artist,
                album: track.album,
                duration: audioEngine.durationSec > 0 ? audioEngine.durationSec : Double(track.durationSec),
                elapsed: audioEngine.currentTimeSec,
                isPlaying: audioEngine.isPlaying,
                playbackRate: audioEngine.basePlaybackRate,
                artwork: img,
                isLiked: isLiked(track.id)
            )
            if !(videoshotsEnabled && currentVideoshotURL != nil) {
                nowPlaying.updateAnimatedArtwork(
                    trackId: track.id,
                    generation: generation,
                    videoshotURL: nil,
                    coverImage: img
                )
            }
        } catch {
            if artworkGeneration == generation, currentTrack?.id == track.id {
                currentArtwork = nil
            }
        }
    }

    private func configureRemoteCommands() {
        nowPlaying.configureHandlers(
            onPlay: { [weak self] in
                self?.setPlaybackActive(true)
            },
            onPause: { [weak self] in
                self?.setPlaybackActive(false)
            },
            onTogglePlayPause: { [weak self] in
                self?.togglePlayPause()
            },
            onNext: { [weak self] in
                Task { @MainActor in await self?.playNext(finished: false) }
            },
            onPrevious: { [weak self] in
                Task { @MainActor in await self?.playPrevious() }
            },
            onSeek: { [weak self] sec in
                Task { @MainActor in self?.seek(to: sec) }
            },
            onLike: { [weak self] in
                Task { @MainActor in await self?.toggleLikeCurrent() }
            }
        )
    }

    // MARK: - Persistence Across Restarts

    private var stateFileURL: URL {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("flowly_player_state.json")
    }

    func saveState() {
        saveStateGeneration &+= 1
        let gen = saveStateGeneration
        saveStateTask?.cancel()
        saveStateTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 450_000_000)
            guard !Task.isCancelled, let self, self.saveStateGeneration == gen else { return }
            self.flushSaveState(expectedGen: gen)
        }
    }

    func saveStateNow() {
        saveStateGeneration &+= 1
        saveStateTask?.cancel()
        flushSaveState(expectedGen: saveStateGeneration)
    }

    private func flushSaveState(expectedGen: UInt64) {
        #if DEBUG
        if isQASessionActive { return }
        #endif
        syncQueueEntryIdsIfNeeded()
        let curIdx = resolvedCurrentQueueIndex ?? 0
        let windowStart = max(0, curIdx - 50)
        let windowEnd = min(queue.count, windowStart + 200)
        let savedQueueSlice = Array(queue[windowStart..<windowEnd])
        let savedEntryIds = Array(queueEntryIds[windowStart..<windowEnd])
        let relativeCurIdx = queue.isEmpty ? nil : max(0, min(curIdx - windowStart, savedQueueSlice.count - 1))
        let relativeFrontier = queue.isEmpty ? 0 : max(0, min(committedFrontierIndex - windowStart, savedQueueSlice.count - 1))
        let accountKey = activeAccountHash
        let curTrack = currentTrack
        let curTime = audioEngine.currentTimeSec
        let histSlice = Array(history.suffix(50))
        let ctxName = currentContextName
        let waveSeed = selectedWaveSeed
        let shuf = shuffleEnabled
        let orderRaw = playbackOrderMode.rawValue
        let repRaw = repeatMode.rawValue
        let eqOn = eqEnabled
        let eqPreset = activeEqPresetName
        let bands = eqBands
        let censor = censorBypassEnabled
        let url = stateFileURL

        Task.detached(priority: .utility) { [weak self] in
            let state = PersistedPlayerState(
                accountKey: accountKey,
                currentTrack: curTrack.map(PersistedTrack.init),
                currentTimeSec: curTime,
                queue: savedQueueSlice.map(PersistedTrack.init),
                queueEntryIds: savedEntryIds,
                currentQueueIndex: relativeCurIdx,
                committedFrontierIndex: relativeFrontier,
                history: histSlice.map(PersistedTrack.init),
                currentContextName: ctxName,
                selectedWaveSeed: waveSeed,
                shuffleEnabled: shuf,
                playbackOrderModeRaw: orderRaw,
                repeatMode: repRaw,
                eqEnabled: eqOn,
                activeEqPresetName: eqPreset,
                eqBands: bands,
                censorBypassEnabled: censor
            )
            let isLatest = await MainActor.run { [weak self] in
                guard let self else { return false }
                return self.saveStateGeneration == expectedGen
            }
            guard isLatest else { return }
            if let data = try? JSONEncoder().encode(state) {
                try? data.write(to: url, options: .atomic)
            }
        }
    }

    private func applyPersistedPlayerState(_ state: PersistedPlayerState) {
        if let savedAcct = state.accountKey, let active = activeAccountHash, savedAcct != active {
            return
        }
        self.queue = state.queue.map { $0.toFfi() }
        if let savedIds = state.queueEntryIds, savedIds.count == self.queue.count {
            self.queueEntryIds = savedIds
        } else {
            rebuildQueueEntryIds(matching: self.queue)
        }
        if let relIdx = state.currentQueueIndex, self.queue.indices.contains(relIdx) {
            self.currentQueueIndex = relIdx
        } else {
            self.currentQueueIndex = state.currentTrack.flatMap { ct in self.queue.firstIndex(where: { $0.id == ct.id }) }
        }
        self.committedFrontierIndex = min(
            max(state.committedFrontierIndex ?? (self.currentQueueIndex ?? 0), self.currentQueueIndex ?? 0),
            max(0, self.queue.count - 1)
        )
        self.unshuffledQueue = self.queue
        self.history = state.history.map { $0.toFfi() }
        self.playbackContext = PlaybackContext.from(title: state.currentContextName, seed: state.selectedWaveSeed)
        self.isWaveConfirmedActive = false
        self.selectedWaveSeed = state.selectedWaveSeed
        if let rawMode = state.playbackOrderModeRaw, let mode = PlaybackOrderMode(rawValue: rawMode) {
            self.playbackOrderMode = mode
        } else {
            self.shuffleEnabled = state.shuffleEnabled
        }
        self.repeatMode = RepeatMode(rawValue: state.repeatMode) ?? .all
        self.censorBypassEnabled = state.censorBypassEnabled
        self.activeEqPresetName = state.activeEqPresetName
        if state.eqBands.count == 10 {
            self.eqBands = state.eqBands
        }
        self.eqEnabled = state.eqEnabled
        syncEQToEngine()
        updateShuffleDiagnostics()

        if let restored = state.currentTrack?.toFfi() {
            self.currentTrack = restored
            self.currentVideoshotURL = restored.backgroundVideoUrl.flatMap(URL.init(string:))
            let dur = Double(restored.durationSec)
            audioEngine.restoreDisplayPosition(currentSec: state.currentTimeSec, durationSec: dur)
            artworkGeneration &+= 1
            let gen = artworkGeneration
            artworkTask = Task {
                await loadArtwork(for: restored, generation: gen)
            }
        }
    }
}

private struct PersistedPlayerState: Codable {
    let accountKey: String?
    let currentTrack: PersistedTrack?
    let currentTimeSec: Double
    let queue: [PersistedTrack]
    let queueEntryIds: [String]?
    let currentQueueIndex: Int?
    let committedFrontierIndex: Int?
    let history: [PersistedTrack]
    let currentContextName: String
    let selectedWaveSeed: String?
    let shuffleEnabled: Bool
    let playbackOrderModeRaw: String?
    let repeatMode: String
    let eqEnabled: Bool
    let activeEqPresetName: String
    let eqBands: [Float]
    let censorBypassEnabled: Bool
}

private final class SwiftLyricsUpgradeListener: LyricsUpgradeListener, @unchecked Sendable {
    private let handler: (String, FfiLyricsDocument) -> Void

    init(handler: @escaping (String, FfiLyricsDocument) -> Void) {
        self.handler = handler
    }

    func onLyricsUpgraded(trackId: String, document: FfiLyricsDocument) {
        handler(trackId, document)
    }
}
