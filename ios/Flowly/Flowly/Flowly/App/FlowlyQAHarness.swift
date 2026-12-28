#if DEBUG
import Foundation
import Observation

@MainActor
@Observable
final class FlowlyQAHarness {
    static let shared = FlowlyQAHarness()

    enum QASuite: String, CaseIterable, Identifiable {
        case smoke
        case playbackStress = "playback_stress"
        case autoMix30 = "automix_30"
        case uiStress = "ui_stress"
        case all

        var id: String { rawValue }
    }

    private(set) var isRunning = false
    private(set) var activeSuiteName: String?
    private(set) var statusMessage = "Idle"
    private(set) var progressFraction: Double = 0
    private(set) var violations: [QAInvariantViolation] = []
    private(set) var lastSummaryJSON: String?

    @ObservationIgnored private var monitorTask: Task<Void, Never>?
    @ObservationIgnored private var runnerTask: Task<Void, Never>?
    @ObservationIgnored private var hasHandledLaunchArgs = false
    @ObservationIgnored private var lastTrackIdSeen: String?
    @ObservationIgnored private var lastTrackSwitchDate = Date()

    private init() {}

    func handleLaunchArgumentsIfNeeded(
        playerStore: PlayerStore,
        audioEngine: AudioEngineManager,
        onSwitchTab: ((String) -> Void)? = nil,
        onToggleFullPlayer: ((Bool) -> Void)? = nil
    ) {
        guard !hasHandledLaunchArgs else { return }
        hasHandledLaunchArgs = true

        let args = ProcessInfo.processInfo.arguments
        guard let suiteArg = args.first(where: { $0.hasPrefix("--qa-suite=") }) else { return }
        let rawSuite = String(suiteArg.dropFirst("--qa-suite=".count))
        guard let suite = QASuite(rawValue: rawSuite) else {
            log("ERROR", "Unknown --qa-suite=\(rawSuite)")
            return
        }
        let autoExit = args.contains("--qa-auto-exit")

        runSuite(
            suite,
            playerStore: playerStore,
            audioEngine: audioEngine,
            onSwitchTab: onSwitchTab,
            onToggleFullPlayer: onToggleFullPlayer,
            autoExit: autoExit
        )
    }

    func runSuite(
        _ suite: QASuite,
        playerStore: PlayerStore,
        audioEngine: AudioEngineManager,
        onSwitchTab: ((String) -> Void)? = nil,
        onToggleFullPlayer: ((Bool) -> Void)? = nil,
        autoExit: Bool = false
    ) {
        guard !isRunning else { return }
        isRunning = true
        activeSuiteName = suite.rawValue
        violations = []
        progressFraction = 0
        statusMessage = "Starting \(suite.rawValue)..."
        lastSummaryJSON = nil

        startInvariantMonitor(playerStore: playerStore, audioEngine: audioEngine)

        runnerTask = Task { @MainActor [weak self] in
            guard let self else { return }
            let start = Date()
            log("START", "suite=\(suite.rawValue)")

            switch suite {
            case .smoke:
                await executeSmoke(playerStore: playerStore, audioEngine: audioEngine, onSwitchTab: onSwitchTab, onToggleFullPlayer: onToggleFullPlayer)
            case .playbackStress:
                await executePlaybackStress(playerStore: playerStore, audioEngine: audioEngine)
            case .autoMix30:
                await executeAutoMix30(playerStore: playerStore, audioEngine: audioEngine)
            case .uiStress:
                await executeUIStress(onSwitchTab: onSwitchTab, onToggleFullPlayer: onToggleFullPlayer)
            case .all:
                await executeSmoke(playerStore: playerStore, audioEngine: audioEngine, onSwitchTab: onSwitchTab, onToggleFullPlayer: onToggleFullPlayer)
                await executeUIStress(onSwitchTab: onSwitchTab, onToggleFullPlayer: onToggleFullPlayer)
                await executePlaybackStress(playerStore: playerStore, audioEngine: audioEngine)
                await executeAutoMix30(playerStore: playerStore, audioEngine: audioEngine)
            }

            let elapsedSec = Date().timeIntervalSince(start)
            stopInvariantMonitor()

            let p0Count = violations.filter { $0.severity == .p0 }.count
            let p1Count = violations.filter { $0.severity == .p1 }.count
            let summary: [String: Any] = [
                "suite": suite.rawValue,
                "durationSec": round(elapsedSec * 100) / 100,
                "p0Violations": p0Count,
                "p1Violations": p1Count,
                "totalViolations": violations.count,
                "underruns": Int(PerformanceCoordinator.shared.progressiveStreamDiagnostics.underrunCount),
                "stalls": PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount,
                "hitches": PerformanceCoordinator.shared.sessionHitchCount,
                "status": (p0Count == 0 && p1Count == 0) ? "PASS" : "FAIL"
            ]
            if let data = try? JSONSerialization.data(withJSONObject: summary, options: [.sortedKeys]),
               let json = String(data: data, encoding: .utf8) {
                lastSummaryJSON = json
                log("SUMMARY", json)
            }

            statusMessage = (p0Count == 0 && p1Count == 0)
                ? "PASS (\(suite.rawValue), \(String(format: "%.1fs", elapsedSec)))"
                : "FAIL (P0:\(p0Count) P1:\(p1Count))"
            progressFraction = 1.0
            isRunning = false

            if autoExit {
                try? await Task.sleep(nanoseconds: 400_000_000)
                exit((p0Count == 0 && p1Count == 0) ? 0 : 1)
            }
        }
    }

    func stop() {
        runnerTask?.cancel()
        runnerTask = nil
        stopInvariantMonitor()
        isRunning = false
        statusMessage = "Cancelled"
    }

    // MARK: - Invariant Monitor

    private func startInvariantMonitor(playerStore: PlayerStore, audioEngine: AudioEngineManager) {
        monitorTask?.cancel()
        lastTrackIdSeen = playerStore.currentTrack?.id
        lastTrackSwitchDate = Date()

        monitorTask = Task { @MainActor [weak self] in
            var lastUnderruns = PerformanceCoordinator.shared.progressiveStreamDiagnostics.underrunCount
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 250_000_000)
                guard let self else { break }

                let currentId = playerStore.currentTrack?.id
                if currentId != self.lastTrackIdSeen {
                    self.lastTrackIdSeen = currentId
                    self.lastTrackSwitchDate = Date()
                }

                let audio = audioEngine.qaAudioState
                let np = NowPlayingService.shared.qaNowPlayingState
                let curUnderruns = PerformanceCoordinator.shared.progressiveStreamDiagnostics.underrunCount
                let delta = curUnderruns >= lastUnderruns ? (curUnderruns - lastUnderruns) : 0
                lastUnderruns = curUnderruns

                let snap = QARuntimeSnapshot(
                    isPlaying: audioEngine.isPlaying,
                    isBufferingSeek: audioEngine.isBufferingSeek,
                    isAutoMixMixing: audio.isAutoMixMixing,
                    engineRunning: audio.engineRunning,
                    activeMixerVolume: audio.activeMixerVolume,
                    activeEqBypassed: audio.activeEqBypassed,
                    activeEqLowPassHz: audio.activeEqLowPassHz,
                    currentTrackId: currentId,
                    nowPlayingTrackId: np.trackId,
                    nowPlayingIsPlaying: np.isPlaying,
                    timeSinceTrackSwitchSec: Date().timeIntervalSince(self.lastTrackSwitchDate),
                    mainActorStallMs: 0,
                    underrunDelta: delta,
                    isColdStream: true
                )
                let found = QAInvariantChecker.evaluateRuntime(snap)
                for v in found {
                    if !self.violations.contains(v) {
                        self.violations.append(v)
                        self.log("VIOLATION", "[\(v.severity.rawValue)] \(v.code): \(v.message)")
                    }
                }
            }
        }
    }

    private func stopInvariantMonitor() {
        monitorTask?.cancel()
        monitorTask = nil
    }

    // MARK: - Scenarios

    private func ensureSeedQueue(playerStore: PlayerStore) async -> Bool {
        if playerStore.currentTrack != nil { return true }
        let candidates = playerStore.queue.isEmpty ? playerStore.likedTracks : playerStore.queue
        guard let first = candidates.first else {
            log("WARN", "No tracks in queue or likedTracks; skipping playback actions")
            return false
        }
        await playerStore.playTrack(first, queueContext: Array(candidates.prefix(40)), contextName: "QA Harness")
        try? await Task.sleep(nanoseconds: 1_500_000_000)
        return playerStore.currentTrack != nil
    }

    private func executeSmoke(
        playerStore: PlayerStore,
        audioEngine: AudioEngineManager,
        onSwitchTab: ((String) -> Void)?,
        onToggleFullPlayer: ((Bool) -> Void)?
    ) async {
        statusMessage = "Smoke: UI & Playback"
        guard await ensureSeedQueue(playerStore: playerStore) else { return }

        if audioEngine.isPlaying {
            playerStore.togglePlayPause()
            try? await Task.sleep(nanoseconds: 700_000_000)
            playerStore.togglePlayPause()
            try? await Task.sleep(nanoseconds: 700_000_000)
        }
        if audioEngine.durationSec > 20 {
            playerStore.seek(to: audioEngine.durationSec * 0.35)
            try? await Task.sleep(nanoseconds: 800_000_000)
        }
        onToggleFullPlayer?(true)
        try? await Task.sleep(nanoseconds: 600_000_000)
        onToggleFullPlayer?(false)
        for tab in ["library", "search", "home"] {
            onSwitchTab?(tab)
            try? await Task.sleep(nanoseconds: 350_000_000)
        }
        progressFraction = 0.25
    }

    private func executeUIStress(
        onSwitchTab: ((String) -> Void)?,
        onToggleFullPlayer: ((Bool) -> Void)?
    ) async {
        statusMessage = "UI Stress: Tabs & FullPlayer"
        let tabs = ["home", "library", "search", "home", "library", "search"]
        for (idx, tab) in tabs.enumerated() {
            if Task.isCancelled { return }
            onSwitchTab?(tab)
            try? await Task.sleep(nanoseconds: 250_000_000)
            if idx % 2 == 0 {
                onToggleFullPlayer?(true)
                try? await Task.sleep(nanoseconds: 300_000_000)
                onToggleFullPlayer?(false)
                try? await Task.sleep(nanoseconds: 250_000_000)
            }
        }
        progressFraction = 0.45
    }

    private func executePlaybackStress(playerStore: PlayerStore, audioEngine: AudioEngineManager) async {
        guard await ensureSeedQueue(playerStore: playerStore) else { return }

        // 100 rapid skips
        for i in 1...100 {
            if Task.isCancelled { return }
            statusMessage = "Playback Stress: Skip \(i)/100"
            progressFraction = Double(i) / 170.0
            await playerStore.playNext(finished: false, useCrossfade: false, skipRotorFeedback: true)
            try? await Task.sleep(nanoseconds: 180_000_000)
        }

        // Let last track settle
        try? await Task.sleep(nanoseconds: 1_500_000_000)

        // 50 seeks
        let dur = max(30.0, audioEngine.durationSec)
        for i in 1...50 {
            if Task.isCancelled { return }
            statusMessage = "Playback Stress: Seek \(i)/50"
            let target = (Double(i % 9) + 1.0) * 0.09 * dur
            playerStore.seek(to: target)
            try? await Task.sleep(nanoseconds: 220_000_000)
        }

        // 20 pause/resume cycles
        for i in 1...20 {
            if Task.isCancelled { return }
            statusMessage = "Playback Stress: Pause/Resume \(i)/20"
            playerStore.togglePlayPause()
            try? await Task.sleep(nanoseconds: 220_000_000)
        }
        if !audioEngine.isPlaying {
            playerStore.togglePlayPause()
        }
    }

    private func executeAutoMix30(playerStore: PlayerStore, audioEngine: AudioEngineManager) async {
        guard await ensureSeedQueue(playerStore: playerStore) else { return }
        let modes: [FlowlyAutoMixTimelineMode] = [.classic, .intelligent, .djMix]

        for i in 1...30 {
            if Task.isCancelled { return }
            let mode = modes[(i - 1) % modes.count]
            if playerStore.autoMixTimelineMode != mode {
                playerStore.autoMixTimelineMode = mode
            }
            statusMessage = "AutoMix \(i)/30 (\(mode.rawValue))"
            progressFraction = Double(i) / 30.0

            // Wait for duration to settle, then seek ~12s before end to exercise real AutoMix transition
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            let dur = audioEngine.durationSec
            if dur > 25 {
                playerStore.seek(to: max(0, dur - 12.0))
                try? await Task.sleep(nanoseconds: 8_500_000_000)
            } else {
                await playerStore.playNext(finished: true, useCrossfade: true, skipRotorFeedback: true)
                try? await Task.sleep(nanoseconds: 2_000_000_000)
            }
        }
    }

    private func log(_ tag: String, _ message: String) {
        print("[FLOWLY-QA] [\(tag)] \(message)")
    }
}
#endif
