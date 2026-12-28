import Darwin
import Foundation
import Observation
import QuartzCore
import UIKit

enum PerformanceProfile: String, CaseIterable, Codable {
    case normal = "Normal"
    case eco = "Eco"
    case thermal = "Thermal"
}

enum FlowlyVisualMode: String, CaseIterable, Identifiable, Codable {
    case adaptive = "Adaptive"
    case glass = "Atmosphere Glass"
    case classic = "Atmosphere Classic"

    var id: String { rawValue }

    var shortTitle: String {
        switch self {
        case .adaptive: return "Adaptive"
        case .glass: return "Atmosphere Glass"
        case .classic: return "Atmosphere Classic"
        }
    }
}

enum EffectiveVisualStyle: String, Codable {
    case glass = "Glass"
    case classic = "Classic"
}

struct DiagnosticEvent: Identifiable, Codable {
    let id: UUID
    let timestamp: Date
    let category: String
    let message: String

    init(timestamp: Date = Date(), category: String, message: String) {
        self.id = UUID()
        self.timestamp = timestamp
        self.category = category
        self.message = message
    }
}

struct StartupTimingsSnapshot: Codable {
    var cachedHomeRenderMs: Double?
    var coreInitMs: Double?
    var snapshotLoadMs: Double?
    var authValidationMs: Double?
}

struct WaveDiagnosticsSnapshot: Codable {
    var stationType: String = "Idle"
    var activeSeeds: [String] = []
    var sessionMode: String = "-"
    var sessionPrefix: String = "-"
    var batchPrefix: String = "-"
    var lastRawCount: Int = 0
    var lastAcceptedCount: Int = 0
    var lastExcludedQueueCount: Int = 0
    var lastExcludedHistoryCount: Int = 0
    var softHistoryRelaxed: Bool = false
    var prefetchCount: Int = 0
    var prefetchHitCount: Int = 0
    var prefetchMissCount: Int = 0
    var queueStarvationCount: Int = 0
    var lastRotorLatencyMs: Double?
    var lastUrlResolveMs: Double?
    var lastAudioPrepMs: Double?
    var feedbackQueuedCount: Int = 0
    var feedbackSentCount: Int = 0
    var feedbackFailedCount: Int = 0
    var playsSentCount: Int = 0
    var playsFailedCount: Int = 0
    var lastPlaysHttpStatus: Int = 0
    var lastFeedbackHttpStatus: Int = 0
    var retryOrErrorCount: Int = 0
    var filteredDislikedTracks: Int = 0
    var favoritesCacheAgeSec: Int?
    var likeStateSource: String = "server_sync"
    var lastError: String?
}

struct ShadowTransitionDiagnosticsSnapshot: Codable {
    var fromTrackId: String?
    var toTrackId: String?
    var strategy: String = "—"
    var fromBpm: Double?
    var toBpm: Double?
    var targetTempoRatio: Double = 1.0
    var keyCompatibility: String = "Unknown"
    var fromCamelot: String?
    var toCamelot: String?
    var outStartSourceSec: Double = 0
    var outEndSourceSec: Double = 0
    var inStartSourceSec: Double = 0
    var durationSec: Double = 0
    var durationBars: UInt32?
    var confidence: Double = 0
    var fallbackReason: String?
    var planningTimeUs: UInt64 = 0
    var analysisMs: Double = 0
    var plannerMs: Double = 0
    var timeToPlanMs: Double = 0
    var timelinePublishMs: Double = 0
    var cacheHit: Bool = false
}

struct AutoMixReadinessSnapshot: Codable {
    var audioReady: Bool = false
    var deckReady: Bool = false
    var analysisReady: Bool = false
    var transitionPlanReady: Bool = false
    var mixReady: Bool = false
}

struct TransitionHistoryEntry: Codable, Identifiable {
    let id: UUID
    let timestamp: String
    let plannedStrategy: String
    let executedStrategy: String
    let state: String
    let fromAnalysisReady: Bool
    let toAnalysisReady: Bool
    let fromBpm: Double?
    let toBpm: Double?
    let fromCamelot: String?
    let toCamelot: String?
    let confidence: Double
    let plannedStartSourceSec: Double?
    let actualStartSourceSec: Double?
    let durationSec: Double
    let skippedOutroSec: Double
    let skippedIntroSec: Double
    let tempoRatio: Double
    let plannedLeadTimeSec: Double?
    let preparationLatencyMs: Double?
    let startTimingErrorMs: Double?
    let beatAlignmentErrorMs: Double?
    let outgoingGainLinear: Double
    let incomingGainLinear: Double
    let fallbackReason: String?
    let fromGlobalTempoStability: Double?
    let toGlobalTempoStability: Double?
    let fromLocalTempoStability: Double?
    let toLocalTempoStability: Double?
    let fromBpmConfidence: Double?
    let toBpmConfidence: Double?
    let fromBeatGridConfidence: Double?
    let toBeatGridConfidence: Double?
    let fromDownbeatConfidence: Double?
    let toDownbeatConfidence: Double?
    let halfDoubleInterpretation: String?
    let failedConditionDetail: String?
    let rejectedStrategies: [String]?
    let performanceProfile: String
    let requestedRecipe: String?
    let executedRecipe: String?
    let recipeScore: Double?
    let recipeReasons: [String]?
    let inStartSourceSec: Double?
    let outEndSourceSec: Double?
    let cancelReason: String?
}

struct AnalysisV2DiagnosticsSnapshot: Codable {
    var requestedCount: Int = 0
    var pendingCount: Int = 0
    var completedCount: Int = 0
    var failedCount: Int = 0
    var cacheHits: Int = 0
    var lastFailureReason: String?
}

struct PlaybackStallDiagnosticsSnapshot: Codable {
    var stallCount: Int = 0
    var lastStallReason: String?
    var lastStallAt: String?
    var activeDeckLabel: String = "A"
    var activeDeckPlaying: Bool = false
    var inactiveDeckReady: Bool = false
    var preloadInFlight: Bool = false
    var engineRunning: Bool = false
}

struct NetworkDiagnosticsSnapshot: Codable {
    var lastEndpointHost: String = "—"
    var lastTrackMode: String = "—"
    var lastTapToRustMs: Double = 0
    var lastUncutResolveMs: Double = 0
    var lastUrlResolveMs: Double = 0
    var lastHttpTtfbMs: Double = 0
    var lastDownloadMs: Double = 0
    var lastAudioPrepMs: Double = 0
    var lastTimeToFirstAudioMs: Double = 0
    var retriesCount: Int = 0
    var cacheHits: Int = 0
    var cacheMisses: Int = 0
}

struct ProgressiveStreamDiagnosticsSnapshot: Codable {
    var playbackPath: String = "—"
    var initialBufferMs: Double = 0
    var actualTtfaMs: Double = 0
    var bufferFillMs: Double = 0
    var underrunCount: Int = 0
    var renderedFrames: UInt64 = 0
    var cacheCompleted: Bool = false
}

struct ResumeDiagnosticsSnapshot: Codable {
    var lastIdleDurationSec: Double = 0
    var lastReconnectReason: String = "—"
    var staleConnectionRecoveries: Int = 0
    var lastTimeToReadyMs: Double = 0
    var lastResumeAt: String?
}

struct VideoShotDiagnosticsSnapshot: Codable {
    var bufferingCount: Int = 0
    var lastStartupLatencyMs: Double = 0
    var cacheHits: Int = 0
    var cacheMisses: Int = 0
    var activePlayers: Int = 0
    var lastWaitingReason: String = "—"
    var lastRecoveryReason: String = "—"
}

struct TrackLaunchRecord: Identifiable, Codable {
    let id: UUID
    let timestamp: Date
    let launchType: String
    let playbackPath: String
    let cdnHost: String
    let codec: String
    let cacheHit: Bool
    let fallbackReason: String?
    let tapToStartMs: Double
    let urlResolveMs: Double
    let ttfbMs: Double
    let probeMs: Double
    let firstPcmMs: Double
    let bufferReadyMs: Double
    let firstRenderMs: Double
    let totalTtfaMs: Double
    let competingTasks: String
    let slowReason: String?
}

struct HandoffAndSeekDiagnosticsSnapshot: Codable {
    var handoffGapMs: Double = 0
    var lastHandoffMode: String = "—"
    var seekLatencyMs: Double = 0
    var requestedPositionSec: Double = 0
    var actualPositionSec: Double = 0
    var uiPositionSec: Double = 0
    var seekFallbackReason: String?
    var seekAccepted: Bool = true
}

struct AutoMixExecutionDiagnosticsSnapshot: Codable {
    var transitionId: UUID?
    var plannedStrategy: String = "—"
    var executedStrategy: String = "—"
    var requestedPreset: String = "—"
    var executedDspPreset: String = "—"
    var incomingBufferMs: Double = 0
    var transitionState: String = "Idle"
    var fromAnalysisReady: Bool = false
    var toAnalysisReady: Bool = false
    var fromBpm: Double?
    var toBpm: Double?
    var fromCamelot: String?
    var toCamelot: String?
    var confidence: Double = 0
    var plannedStartSourceSec: Double?
    var actualStartSourceSec: Double?
    var inStartSourceSec: Double?
    var outEndSourceSec: Double?
    var startTimingErrorMs: Double?
    var beatAlignmentErrorMs: Double?
    var plannedLeadTimeSec: Double?
    var tempoRatio: Double = 1.0
    var dspLatencyMs: Double = 0
    var transitionDurationSec: Double = 0
    var skippedOutroSec: Double = 0
    var skippedIntroSec: Double = 0
    var outgoingGainLinear: Double = 1.0
    var incomingGainLinear: Double = 1.0
    var measuredPeakDbfs: Double?
    var preparationLatencyMs: Double?
    var fallbackReason: String?
    var fromGlobalTempoStability: Double?
    var toGlobalTempoStability: Double?
    var fromLocalTempoStability: Double?
    var toLocalTempoStability: Double?
    var fromBpmConfidence: Double?
    var toBpmConfidence: Double?
    var fromBeatGridConfidence: Double?
    var toBeatGridConfidence: Double?
    var fromDownbeatConfidence: Double?
    var toDownbeatConfidence: Double?
    var halfDoubleInterpretation: String = "—"
    var failedConditionDetail: String?
    var rejectedStrategies: [String] = []
    var cancelledCount: Int = 0
    var completedCount: Int = 0
    var cancelReason: String?
    var prepWaitMs: Double?
    var retryCount: Int = 0
    var duplicateLoadCount: Int = 0
    var duplicateLoadPreventedCount: Int = 0
    var recipeName: String = "—"
    var requestedRecipe: String = "—"
    var executedRecipe: String = "—"
    var recipeScore: Double = 0
    var recipeReasons: [String] = []
    var vocalPocketDb: Double = 0
    var loopDurationBeats: UInt32 = 0
    var dropSwapActive: Bool = false
}

struct PreRenderBenchmarkSnapshot: Codable {
    var enabled: Bool = false
    var lastMode: String = "Real-time"
    var renderTimeMs: Double = 0
    var rtf: Double = 0
    var cacheBytes: UInt64 = 0
    var cacheEntries: UInt32 = 0
    var prerenderHandoffGapMs: Double = 0
    var realtimeHandoffGapMs: Double = 0
    var prerenderSuccessCount: Int = 0
    var prerenderFallbackCount: Int = 0
    var peakDbfs: Double = -120
    var maxStepDelta: Float = 0
    var cpuPct: Double = 0
    var ramMb: Double = 0
}

struct ProgressiveDjDiagnosticsSnapshot: Codable {
    var requestedCueSec: Double = 0
    var executedCueSec: Double = 0
    var cueAccuracyMs: Double = 0
    var cuePrepareMs: Double = 0
    var downloadedBytes: UInt64 = 0
    var incomingBufferMs: Double = 0
    var underruns: UInt64 = 0
    var fallbackReason: String?
}

struct TrackedTaskRecord: Codable, Identifiable {
    let id: UUID
    let category: String
    let reason: String
    let durationMs: Double
    let status: String
    let cancelReason: String?
}

struct SmartPreloadDiagnosticsSnapshot: Codable {
    var preloadDepth: Int = 2
    var readyTracksCount: Int = 0
    var cacheHitCount: Int = 0
    var cacheMissCount: Int = 0
    var preparedDeckHitCount: Int = 0
    var preparedDeckMissCount: Int = 0
    var lastSkipToAudioMs: Double?
    var lastUrlResolveMs: Double?
    var lastDownloadMs: Double?
    var lastAudioPrepMs: Double?
    var queueStarvationCount: Int = 0
    var activeDownloadCount: Int = 0
    var isFrequentSkipMode: Bool = false
    var lastWaitReason: String?
    var lastRetryCount: Int = 0
    var lastCancelReason: String?
    var duplicateLoadCount: Int = 0
}

struct LoudnessNormalizationDiagnosticsSnapshot: Codable {
    var integratedLufs: Double?
    var targetLufs: Double = -14.0
    var appliedGainDb: Double = 0.0
    var peakHeadroomDb: Double?
    var normalizationState: String = "Idle"
    var fallbackReason: String?
}

struct SmartQueueDiagnosticsSnapshot: Codable {
    var smartMixEnabled: Bool = false
    var state: String = "Disabled"
    var candidateCount: Int = 0
    var analyzedCandidateCount: Int = 0
    var compatibleCandidateCount: Int = 0
    var analyzedIndexCount: Int = 0
    var musicalIndexCoveragePct: Double = 0
    var musicalTransitionSharePct: Double = 0
    var analysisCacheHitCount: Int = 0
    var analysisCacheMissCount: Int = 0
    var missingAnalysisReasons: String = "—"
    var selectedCandidatePos: Int = 0
    var compatibilityScore: Double?
    var compatibilityConfidence: Double?
    var tempoScore: Double?
    var harmonicScore: Double?
    var energyScore: Double?
    var originalNextScore: Double?
    var predictedStrategy: String = "—"
    var executedStrategy: String = "—"
    var selectionReason: String = "—"
    var candidateSource: String = "—"
    var planningLatencyUs: UInt64 = 0
    var fallbackReason: String?
}

struct ShuffleDiagnosticsSnapshot: Codable {
    var shuffleState: String = "Off"
    var queueMode: String = "Original"
    var collectionTotalCount: Int = 0
    var availableTrackIdsCount: Int = 0
    var initialPlaybackQueueCount: Int = 0
    var loadedTrackCount: Int = 0
    var isPartialCollection: Bool = false
    var partialSnapshotUsed: Bool = false
    var queueSource: String = "—"
    var shuffledQueueCount: Int = 0
    var playedCount: Int = 0
    var remainingCount: Int = 0
    var duplicateCount: Int = 0
    var queueGeneration: UInt64 = 0
}

struct MetricStats: Codable {
    let count: Int
    let min: Double
    let avg: Double
    let max: Double
    let p95: Double

    static func compute(_ samples: [Double]) -> MetricStats? {
        guard !samples.isEmpty else { return nil }
        let sorted = samples.sorted()
        let count = sorted.count
        let sum = sorted.reduce(0, +)
        let p95Idx = Swift.min(count - 1, Int(Double(count - 1) * 0.95))
        return MetricStats(
            count: count,
            min: sorted.first ?? 0,
            avg: sum / Double(count),
            max: sorted.last ?? 0,
            p95: sorted[p95Idx]
        )
    }
}

struct DiagnosticSample: Codable {
    let elapsedSec: Double
    let cpuPct: Double?
    let memoryMB: Double?
    let thermalState: String
    let estimatedHz: Double?
    let maxFrameDeltaMs: Double?
    let activeTaskCount: Int
}

struct DiagnosticSessionSummary: Codable {
    let title: String
    let startedAt: String
    let endedAt: String?
    let durationSec: Double
    let initialThermalState: String
    let finalThermalState: String
    let cpuStats: MetricStats?
    let memoryStatsMB: MetricStats?
    let cadenceStatsHz: MetricStats?
    let maxUiDelayMs: Double?
    let hitchCount: Int
}

@MainActor
@Observable
final class PerformanceCoordinator {
    static let shared = PerformanceCoordinator()

    private(set) var profile: PerformanceProfile = .normal
    private(set) var thermalState: ProcessInfo.ThermalState = ProcessInfo.processInfo.thermalState
    private(set) var isLowPowerMode: Bool = ProcessInfo.processInfo.isLowPowerModeEnabled
    private(set) var isReduceMotionEnabled: Bool = UIAccessibility.isReduceMotionEnabled
    private(set) var memoryWarningCount: Int = 0
    private(set) var isForeground: Bool = true
    var visualMode: FlowlyVisualMode = FlowlyVisualMode(rawValue: UserDefaults.standard.string(forKey: "flowly_visual_mode") ?? "") ?? .adaptive {
        didSet {
            UserDefaults.standard.set(visualMode.rawValue, forKey: "flowly_visual_mode")
            recomputeEffectiveVisualStyle()
            recordEvent(category: "UI", message: "Visual mode -> \(visualMode.rawValue) (effective=\(effectiveVisualStyle.rawValue))")
        }
    }
    private(set) var effectiveVisualStyle: EffectiveVisualStyle = .glass
    let isClassicRecommendedDevice: Bool = {
        var sysinfo = utsname()
        uname(&sysinfo)
        let machine = withUnsafePointer(to: &sysinfo.machine) {
            $0.withMemoryRebound(to: CChar.self, capacity: 1) {
                String(cString: $0)
            }
        }
        let lowRam = ProcessInfo.processInfo.physicalMemory <= 4_500_000_000
        // iPhone13,* = iPhone 12 family (A14, 4 GB RAM); iPhone12/11/10 = older generations
        let legacyOrA14 = machine.hasPrefix("iPhone13,")
            || machine.hasPrefix("iPhone12,")
            || machine.hasPrefix("iPhone11,")
            || machine.hasPrefix("iPhone10,")
        return lowRam || legacyOrA14
    }()

    var startupTimings = StartupTimingsSnapshot()
    var waveDiagnostics = WaveDiagnosticsSnapshot()
    var shadowTransitionDiagnostics = ShadowTransitionDiagnosticsSnapshot()
    var autoMixExecutionDiagnostics = AutoMixExecutionDiagnosticsSnapshot()
    var preRenderBenchmark = PreRenderBenchmarkSnapshot()
    var progressiveDjDiagnostics = ProgressiveDjDiagnosticsSnapshot()
    var experimentalPreRenderAutoMixEnabled: Bool {
        get { UserDefaults.standard.bool(forKey: "flowly_experimental_prerender_automix") }
        set {
            UserDefaults.standard.set(newValue, forKey: "flowly_experimental_prerender_automix")
            preRenderBenchmark.enabled = newValue
        }
    }
    var autoMixReadiness = AutoMixReadinessSnapshot()
    var smartPreloadDiagnostics = SmartPreloadDiagnosticsSnapshot()
    var loudnessDiagnostics = LoudnessNormalizationDiagnosticsSnapshot()
    var smartQueueDiagnostics = SmartQueueDiagnosticsSnapshot()
    var analysisV2Diagnostics = AnalysisV2DiagnosticsSnapshot()
    var playbackStallDiagnostics = PlaybackStallDiagnosticsSnapshot()
    var networkDiagnostics = NetworkDiagnosticsSnapshot()
    var progressiveStreamDiagnostics = ProgressiveStreamDiagnosticsSnapshot()
    var resumeDiagnostics = ResumeDiagnosticsSnapshot()
    var videoShotDiagnostics = VideoShotDiagnosticsSnapshot()
    var handoffAndSeekDiagnostics = HandoffAndSeekDiagnosticsSnapshot()
    var shuffleDiagnostics = ShuffleDiagnosticsSnapshot()
    private(set) var transitionHistory: [TransitionHistoryEntry] = []
    private(set) var launchHistory: [TrackLaunchRecord] = []

    func recordLaunch(_ entry: TrackLaunchRecord) {
        launchHistory.insert(entry, at: 0)
        if launchHistory.count > 20 {
            launchHistory.removeLast(launchHistory.count - 20)
        }
    }

    func launchSummaryByType() -> [(type: String, count: Int, medianMs: Double, p95Ms: Double, maxMs: Double)] {
        let grouped = Dictionary(grouping: launchHistory, by: \.launchType)
        return grouped.keys.sorted().compactMap { key in
            guard let items = grouped[key], !items.isEmpty else { return nil }
            let sorted = items.map(\.totalTtfaMs).sorted()
            let n = sorted.count
            let med = sorted[n / 2]
            let p95Idx = min(max(Int(ceil(Double(n) * 0.95)) - 1, 0), n - 1)
            return (type: key, count: n, medianMs: med, p95Ms: sorted[p95Idx], maxMs: sorted[n - 1])
        }
    }

    var strategyDistribution: [String: Int] {
        var counts: [String: Int] = [:]
        for item in transitionHistory where item.state == "Completed" {
            counts[item.executedStrategy, default: 0] += 1
        }
        return counts
    }

    func recordTransitionHistory(_ entry: TransitionHistoryEntry) {
        if transitionHistory.contains(where: { $0.id == entry.id }) { return }
        transitionHistory.insert(entry, at: 0)
        if transitionHistory.count > 30 {
            transitionHistory.removeLast(transitionHistory.count - 30)
        }
    }
    var isAutoMixCriticalWindow: Bool = false
    var isFrequentSkipMode: Bool = false
    private(set) var recentTrackedTasks: [TrackedTaskRecord] = []
    private var activeTaskStarts: [UUID: (category: String, reason: String, startTs: CFTimeInterval)] = [:]

    // Diagnostic session & bounded ring buffer (200 events max, 3600 samples = 60m max)
    private(set) var isDiagnosticSessionActive: Bool = false
    private(set) var diagnosticSessionTitle: String = "Flowly Session"
    private(set) var diagnosticSessionStartedAt: Date?
    private(set) var diagnosticSessionEndedAt: Date?
    private var initialSessionThermal: String = "Nominal"
    private var cpuSamples: [Double] = []
    private var memorySamplesMB: [Double] = []
    var latestCpuPct: Double { cpuSamples.last ?? 0 }
    var latestRamMb: Double { memorySamplesMB.last ?? 0 }
    var currentHitchCount: Int { dlHitchCount }
    private var cadenceSamplesHz: [Double] = []
    private(set) var sessionTimeSeries: [DiagnosticSample] = []
    private var sessionDisplayLink: CADisplayLink?
    private var dlLastWindowTs: CFTimeInterval = 0
    private var dlPrevFrameTs: CFTimeInterval = 0
    private var dlFrameCount: Int = 0
    private var dlWindowMaxDeltaMs: Double = 0
    private var dlLastEstimatedHz: Double?
    private var dlMaxUiDelayMs: Double = 0
    private var dlHitchCount: Int = 0
    private(set) var activeBackgroundTaskCount: Int = 0
    private var sessionSampleTask: Task<Void, Never>?
    private let maxSampleCount = 3600
    private(set) var events: [DiagnosticEvent] = []
    private let maxEventCount = 200

    #if DEBUG
    var simulatedProfileOverride: PerformanceProfile? {
        didSet {
            recomputeProfile(immediate: true)
            if let ov = simulatedProfileOverride {
                recordEvent(category: "Perf", message: "Simulated profile override -> \(ov.rawValue)")
            } else {
                recordEvent(category: "Perf", message: "Simulated profile override cleared")
            }
        }
    }
    #endif

    private var recoveryTask: Task<Void, Never>?
    private var lastMemoryWarningAt: Date = .distantPast
    private let recoveryHysteresisSec: TimeInterval = 15.0

    var shouldPauseDecorativeAnimations: Bool {
        isReduceMotionEnabled || !isForeground || profile == .thermal || isLowPowerMode
    }

    var shouldPlayVideoArtwork: Bool {
        !isReduceMotionEnabled && isForeground && profile == .normal
    }

    var shouldAllowPrefetch: Bool {
        // Priority next-track preload must remain enabled in Eco/Thermal/LPM/Background
        // so playback and AutoMix transitions never stall on cold start.
        true
    }

    var shouldAllowSecondaryPrefetch: Bool {
        profile == .normal && !isLowPowerMode && isForeground && !isFrequentSkipMode
    }

    var shouldDeferHeavyAnalysis: Bool {
        profile != .normal
    }

    private init() {
        observeSystemNotifications()
        recomputeProfile(immediate: true)
        recomputeEffectiveVisualStyle()
    }

    private func observeSystemNotifications() {
        let nc = NotificationCenter.default
        nc.addObserver(
            forName: ProcessInfo.thermalStateDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.thermalState = ProcessInfo.processInfo.thermalState
                self.recomputeProfile(immediate: false)
            }
        }

        nc.addObserver(
            forName: .NSProcessInfoPowerStateDidChange,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.isLowPowerMode = ProcessInfo.processInfo.isLowPowerModeEnabled
                self.recomputeProfile(immediate: false)
            }
        }

        nc.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.memoryWarningCount += 1
                self.lastMemoryWarningAt = Date()
                self.recordEvent(category: "Memory", message: "didReceiveMemoryWarning (#\(self.memoryWarningCount))")
                self.recomputeProfile(immediate: true)
            }
        }

        nc.addObserver(
            forName: UIAccessibility.reduceMotionStatusDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.isReduceMotionEnabled = UIAccessibility.isReduceMotionEnabled
                self?.recomputeEffectiveVisualStyle()
            }
        }
    }

    private func recomputeEffectiveVisualStyle() {
        let target: EffectiveVisualStyle
        switch visualMode {
        case .classic:
            target = .classic
        case .glass:
            target = .glass
        case .adaptive:
            if isClassicRecommendedDevice || profile != .normal || isLowPowerMode || isReduceMotionEnabled {
                target = .classic
            } else {
                target = .glass
            }
        }
        if effectiveVisualStyle != target {
            effectiveVisualStyle = target
        }
    }

    func updateScenePhase(_ active: Bool) {
        isForeground = active
        if !active {
            recoveryTask?.cancel()
            stopSessionDisplayLink()
        } else {
            recomputeProfile(immediate: false)
            if isDiagnosticSessionActive {
                startSessionDisplayLink()
            }
        }
    }

    func beginTrackedTask() {
        activeBackgroundTaskCount += 1
    }

    func endTrackedTask() {
        activeBackgroundTaskCount = max(0, activeBackgroundTaskCount - 1)
    }

    @discardableResult
    func beginTrackedTask(category: String, reason: String) -> UUID {
        activeBackgroundTaskCount += 1
        let id = UUID()
        activeTaskStarts[id] = (category, reason, CFAbsoluteTimeGetCurrent())
        return id
    }

    func endTrackedTask(_ id: UUID, status: String = "completed", cancelReason: String? = nil) {
        activeBackgroundTaskCount = max(0, activeBackgroundTaskCount - 1)
        if let info = activeTaskStarts.removeValue(forKey: id) {
            let durMs = (CFAbsoluteTimeGetCurrent() - info.startTs) * 1000.0
            let rec = TrackedTaskRecord(
                id: id,
                category: info.category,
                reason: info.reason,
                durationMs: (durMs * 10.0).rounded() / 10.0,
                status: status,
                cancelReason: cancelReason
            )
            recentTrackedTasks.append(rec)
            if recentTrackedTasks.count > 40 {
                recentTrackedTasks.removeFirst(recentTrackedTasks.count - 40)
            }
        }
    }

    private func startSessionDisplayLink() {
        guard sessionDisplayLink == nil, isDiagnosticSessionActive, isForeground else { return }
        dlLastWindowTs = 0
        dlPrevFrameTs = 0
        dlFrameCount = 0
        dlWindowMaxDeltaMs = 0
        let link = CADisplayLink(target: self, selector: #selector(onSessionFrame(_:)))
        link.add(to: .main, forMode: .common)
        sessionDisplayLink = link
    }

    private func stopSessionDisplayLink() {
        sessionDisplayLink?.invalidate()
        sessionDisplayLink = nil
    }

    @objc private func onSessionFrame(_ link: CADisplayLink) {
        let ts = link.timestamp
        if dlPrevFrameTs > 0 {
            let deltaMs = (ts - dlPrevFrameTs) * 1000.0
            if deltaMs > dlWindowMaxDeltaMs { dlWindowMaxDeltaMs = deltaMs }
            if deltaMs > dlMaxUiDelayMs { dlMaxUiDelayMs = deltaMs }
            if deltaMs > 33.3 { dlHitchCount += 1 }
        }
        dlPrevFrameTs = ts
        if dlLastWindowTs == 0 {
            dlLastWindowTs = ts
            return
        }
        dlFrameCount += 1
        let elapsed = ts - dlLastWindowTs
        if elapsed >= 0.9 {
            dlLastEstimatedHz = Double(dlFrameCount) / elapsed
            dlFrameCount = 0
            dlLastWindowTs = ts
        }
    }

    private func desiredProfile() -> PerformanceProfile {
        #if DEBUG
        if let simulated = simulatedProfileOverride {
            return simulated
        }
        #endif
        let recentMemoryPressure = Date().timeIntervalSince(lastMemoryWarningAt) < recoveryHysteresisSec
        if thermalState == .serious || thermalState == .critical || recentMemoryPressure {
            return .thermal
        }
        if isLowPowerMode || thermalState == .fair {
            return .eco
        }
        return .normal
    }

    private func recomputeProfile(immediate: Bool) {
        let target = desiredProfile()
        if target == profile {
            recoveryTask?.cancel()
            recoveryTask = nil
            return
        }

        let isDowngrade = rank(target) > rank(profile)
        if immediate || isDowngrade {
            recoveryTask?.cancel()
            recoveryTask = nil
            let prev = profile
            profile = target
            recomputeEffectiveVisualStyle()
            recordEvent(category: "Perf", message: "Profile \(prev.rawValue) -> \(target.rawValue)")
            return
        }

        // Hysteresis before recovering to a higher-workload profile.
        guard recoveryTask == nil else { return }
        let waitSec = recoveryHysteresisSec
        recoveryTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(waitSec))
            guard !Task.isCancelled, let self else { return }
            self.recoveryTask = nil
            let verifiedTarget = self.desiredProfile()
            if self.rank(verifiedTarget) < self.rank(self.profile) {
                let prev = self.profile
                self.profile = verifiedTarget
                self.recomputeEffectiveVisualStyle()
                self.recordEvent(category: "Perf", message: "Recovered \(prev.rawValue) -> \(verifiedTarget.rawValue)")
                if verifiedTarget == .normal {
                    NotificationCenter.default.post(name: Notification.Name("flowlyPerfProfileRecoveredToNormal"), object: nil)
                }
            }
        }
    }

    private func rank(_ p: PerformanceProfile) -> Int {
        switch p {
        case .normal: return 0
        case .eco: return 1
        case .thermal: return 2
        }
    }

    // MARK: - Diagnostic Session & Bounded Buffer

    static func thermalLabel(for state: ProcessInfo.ThermalState) -> String {
        switch state {
        case .nominal: return "Nominal"
        case .fair: return "Fair"
        case .serious: return "Serious"
        case .critical: return "Critical"
        @unknown default: return "Unknown"
        }
    }

    func startDiagnosticSession(title: String = "Flowly Session") {
        stopDiagnosticSession(silent: true)
        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        diagnosticSessionTitle = cleanTitle.isEmpty ? "Flowly Session" : cleanTitle
        isDiagnosticSessionActive = true
        diagnosticSessionStartedAt = Date()
        diagnosticSessionEndedAt = nil
        initialSessionThermal = Self.thermalLabel(for: thermalState)
        cpuSamples.removeAll()
        memorySamplesMB.removeAll()
        cadenceSamplesHz.removeAll()
        sessionTimeSeries.removeAll()
        dlLastEstimatedHz = nil
        dlMaxUiDelayMs = 0
        dlHitchCount = 0
        if isForeground {
            startSessionDisplayLink()
        }
        recordEvent(category: "HUD", message: "Diagnostic session started (profile=\(profile.rawValue), thermal=\(initialSessionThermal))")

        sessionSampleTask = Task { [weak self] in
            // Auto-stop after 60 minutes (3600 samples at 1 Hz) even while Performance Lab is closed.
            for _ in 0..<3600 {
                guard !Task.isCancelled, let self, self.isDiagnosticSessionActive else { break }
                let mem = Self.currentMemoryFootprintMB()
                let cpu = Self.currentProcessCPUPercent()
                if let mem {
                    self.memorySamplesMB.append(mem)
                    if self.memorySamplesMB.count > self.maxSampleCount {
                        self.memorySamplesMB.removeFirst()
                    }
                }
                if let cpu {
                    self.cpuSamples.append(cpu)
                    if self.cpuSamples.count > self.maxSampleCount {
                        self.cpuSamples.removeFirst()
                    }
                }
                let hz = self.dlLastEstimatedHz
                if let hz {
                    self.cadenceSamplesHz.append(hz)
                    if self.cadenceSamplesHz.count > self.maxSampleCount {
                        self.cadenceSamplesHz.removeFirst()
                    }
                }
                let frameDelta = self.dlWindowMaxDeltaMs > 0 ? self.dlWindowMaxDeltaMs : nil
                self.dlWindowMaxDeltaMs = 0
                let elapsed = self.diagnosticSessionStartedAt.map { Date().timeIntervalSince($0) } ?? 0
                self.sessionTimeSeries.append(
                    DiagnosticSample(
                        elapsedSec: (elapsed * 10).rounded() / 10,
                        cpuPct: cpu.map { ($0 * 10).rounded() / 10 },
                        memoryMB: mem.map { ($0 * 10).rounded() / 10 },
                        thermalState: Self.thermalLabel(for: self.thermalState),
                        estimatedHz: hz.map { ($0 * 10).rounded() / 10 },
                        maxFrameDeltaMs: frameDelta.map { ($0 * 10).rounded() / 10 },
                        activeTaskCount: self.activeBackgroundTaskCount
                    )
                )
                if self.sessionTimeSeries.count > self.maxSampleCount {
                    self.sessionTimeSeries.removeFirst()
                }
                try? await Task.sleep(for: .seconds(1))
            }
            if let self, self.isDiagnosticSessionActive {
                self.stopDiagnosticSession()
            }
        }
    }

    func stopDiagnosticSession(silent: Bool = false) {
        sessionSampleTask?.cancel()
        sessionSampleTask = nil
        stopSessionDisplayLink()
        let wasActive = isDiagnosticSessionActive
        isDiagnosticSessionActive = false
        if wasActive {
            diagnosticSessionEndedAt = Date()
            if !silent {
                recordEvent(category: "HUD", message: "Diagnostic session stopped (samples=\(sessionTimeSeries.count), hitches=\(dlHitchCount))")
            }
        }
    }

    func currentSessionSummary() -> DiagnosticSessionSummary? {
        guard let started = diagnosticSessionStartedAt else { return nil }
        let end = diagnosticSessionEndedAt ?? Date()
        let iso = ISO8601DateFormatter()
        return DiagnosticSessionSummary(
            title: diagnosticSessionTitle,
            startedAt: iso.string(from: started),
            endedAt: diagnosticSessionEndedAt.map { iso.string(from: $0) },
            durationSec: max(0, end.timeIntervalSince(started)),
            initialThermalState: initialSessionThermal,
            finalThermalState: Self.thermalLabel(for: thermalState),
            cpuStats: MetricStats.compute(cpuSamples),
            memoryStatsMB: MetricStats.compute(memorySamplesMB),
            cadenceStatsHz: MetricStats.compute(cadenceSamplesHz),
            maxUiDelayMs: dlMaxUiDelayMs > 0 ? dlMaxUiDelayMs : nil,
            hitchCount: dlHitchCount
        )
    }

    func recordEvent(category: String, message: String, onlyWhenSessionActive: Bool = false) {
        if onlyWhenSessionActive && !isDiagnosticSessionActive { return }
        events.append(DiagnosticEvent(category: category, message: message))
        if events.count > maxEventCount {
            events.removeFirst(events.count - maxEventCount)
        }
    }

    func clearEvents() {
        events.removeAll()
    }

    // MARK: - Public API Process Metrics (Sampled on demand, never polled continuously)

    static func currentMemoryFootprintMB() -> Double? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size) / 4
        let kerr: kern_return_t = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard kerr == KERN_SUCCESS else { return nil }
        return Double(info.phys_footprint) / (1024.0 * 1024.0)
    }

    static func currentProcessCPUPercent() -> Double? {
        var threadList: thread_act_array_t?
        var threadCount: mach_msg_type_number_t = 0
        let kr = task_threads(mach_task_self_, &threadList, &threadCount)
        guard kr == KERN_SUCCESS, let list = threadList else { return nil }
        defer {
            let size = vm_size_t(MemoryLayout<thread_t>.stride * Int(threadCount))
            vm_deallocate(mach_task_self_, vm_address_t(bitPattern: list), size)
        }

        var totalPct: Double = 0
        for i in 0..<Int(threadCount) {
            var info = thread_basic_info()
            var infoCount = mach_msg_type_number_t(MemoryLayout<thread_basic_info_data_t>.size / MemoryLayout<integer_t>.size)
            let tkr = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(infoCount)) {
                    thread_info(list[i], thread_flavor_t(THREAD_BASIC_INFO), $0, &infoCount)
                }
            }
            if tkr == KERN_SUCCESS && (info.flags & TH_FLAGS_IDLE) == 0 {
                totalPct += Double(info.cpu_usage) / Double(TH_USAGE_SCALE) * 100.0
            }
        }
        return totalPct
    }
}
