#if DEBUG
import Foundation
import Observation
import UIKit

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
    @ObservationIgnored private var qaLogs: [String] = []
    @ObservationIgnored private var ramStartMb: Double = 0
    @ObservationIgnored private var ramPeakMb: Double = 0

    private struct QASnapshot {
        let crossfadeSec: Double
        let autoMixTimelineMode: PlayerStore.FlowlyAutoMixTimelineMode
        let useAutoMixV2Execution: Bool
        let repeatMode: PlayerStore.RepeatMode
        let queue: [FfiTrack]
        let currentTrack: FfiTrack?
        let currentQueueIndex: Int?
    }
    @ObservationIgnored private var savedSnapshot: QASnapshot?
    @ObservationIgnored private var savedIdleTimerDisabled: Bool = false

    private static var reportURL: URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        return docs.appendingPathComponent("qa_report.json")
    }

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
        qaLogs = []
        progressFraction = 0
        statusMessage = "Starting \(suite.rawValue)..."
        lastSummaryJSON = nil
        ramStartMb = PerformanceCoordinator.shared.latestRamMb
        ramPeakMb = ramStartMb
        savedIdleTimerDisabled = UIApplication.shared.isIdleTimerDisabled
        UIApplication.shared.isIdleTimerDisabled = true
        playerStore.isQASessionActive = true
        savedSnapshot = QASnapshot(
            crossfadeSec: playerStore.crossfadeSec,
            autoMixTimelineMode: playerStore.autoMixTimelineMode,
            useAutoMixV2Execution: playerStore.useAutoMixV2Execution,
            repeatMode: playerStore.repeatMode,
            queue: playerStore.queue,
            currentTrack: playerStore.currentTrack,
            currentQueueIndex: playerStore.currentQueueIndex
        )
        if !PerformanceCoordinator.shared.isDiagnosticSessionActive {
            PerformanceCoordinator.shared.startDiagnosticSession(title: "QA-\(suite.rawValue)")
        }
        writeReport(status: "RUNNING", suite: suite.rawValue, elapsedSec: 0)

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
                if !Task.isCancelled {
                    await executeUIStress(onSwitchTab: onSwitchTab, onToggleFullPlayer: onToggleFullPlayer)
                }
                if !Task.isCancelled {
                    await executePlaybackStress(playerStore: playerStore, audioEngine: audioEngine)
                }
                if !Task.isCancelled {
                    await executeAutoMix30(playerStore: playerStore, audioEngine: audioEngine)
                }
            }

            let elapsedSec = Date().timeIntervalSince(start)
            stopInvariantMonitor()
            if PerformanceCoordinator.shared.isDiagnosticSessionActive {
                PerformanceCoordinator.shared.stopDiagnosticSession()
            }
            restoreSnapshot(playerStore: playerStore)
            playerStore.isQASessionActive = false
            UIApplication.shared.isIdleTimerDisabled = savedIdleTimerDisabled

            if Task.isCancelled {
                statusMessage = "Cancelled"
                isRunning = false
                return
            }

            let p0Count = violations.filter { $0.severity == .p0 }.count
            let p1Count = violations.filter { $0.severity == .p1 }.count
            let finalStatus = (p0Count == 0 && p1Count == 0) ? "PASS" : "FAIL"
            writeReport(status: finalStatus, suite: suite.rawValue, elapsedSec: elapsedSec)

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
        stopInvariantMonitor()
        statusMessage = "Cancelling..."
    }

    private func restoreSnapshot(playerStore: PlayerStore) {
        guard let snap = savedSnapshot else { return }
        savedSnapshot = nil
        playerStore.crossfadeSec = snap.crossfadeSec
        playerStore.autoMixTimelineMode = snap.autoMixTimelineMode
        playerStore.useAutoMixV2Execution = snap.useAutoMixV2Execution
        while playerStore.repeatMode != snap.repeatMode {
            playerStore.cycleRepeatMode()
        }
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
                let np = playerStore.nowPlaying.qaNowPlayingState
                let curRam = PerformanceCoordinator.shared.latestRamMb
                if curRam > self.ramPeakMb { self.ramPeakMb = curRam }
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
                    underrunDelta: UInt64(delta),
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

    private func ensureSeedQueue(playerStore: PlayerStore, audioEngine: AudioEngineManager) async -> Bool {
        // Wait briefly for library hydration on cold launch if likedTracks is still empty
        for _ in 0..<10 {
            if playerStore.likedTracks.count >= 10 || playerStore.queue.count >= 10 { break }
            try? await Task.sleep(nanoseconds: 500_000_000)
        }
        let pool = playerStore.likedTracks.count >= 10 ? playerStore.likedTracks : playerStore.queue
        let seedQueue = Array(pool.prefix(40))
        guard let first = seedQueue.first ?? playerStore.currentTrack else {
            log("WARN", "No tracks in queue (\(playerStore.queue.count)) or likedTracks (\(playerStore.likedTracks.count))")
            return false
        }
        log("SEED", "Playing \(first.title) from index 0 with queue=\(seedQueue.count) liked=\(playerStore.likedTracks.count)")
        await playerStore.playTrack(first, queueContext: seedQueue.isEmpty ? nil : seedQueue, contextName: "QA Harness")
        try? await Task.sleep(nanoseconds: 2_500_000_000)
        return playerStore.currentTrack != nil
    }

    private func recordViolation(_ code: String, severity: QAInvariantSeverity, message: String) {
        let v = QAInvariantViolation(code: code, severity: severity, message: message)
        if !violations.contains(v) {
            violations.append(v)
            log("VIOLATION", "[\(v.severity.rawValue)] \(v.code): \(v.message)")
        }
    }

    private func verifyAudioTimeAdvances(audioEngine: AudioEngineManager, label: String) async {
        guard audioEngine.isPlaying else { return }
        let t0 = audioEngine.currentTimeSec
        try? await Task.sleep(nanoseconds: 1_100_000_000)
        let t1 = audioEngine.currentTimeSec
        if audioEngine.isPlaying && !audioEngine.isBufferingSeek && (t1 - t0) < 0.25 {
            recordViolation(
                "audio_time_stuck_\(label)",
                severity: .p0,
                message: "Playback time stuck during \(label): t0=\(String(format: "%.2f", t0))s, t1=\(String(format: "%.2f", t1))s"
            )
        }
    }

    private func executeSmoke(
        playerStore: PlayerStore,
        audioEngine: AudioEngineManager,
        onSwitchTab: ((String) -> Void)?,
        onToggleFullPlayer: ((Bool) -> Void)?
    ) async {
        statusMessage = "Smoke: UI & Playback"
        guard await ensureSeedQueue(playerStore: playerStore, audioEngine: audioEngine) else { return }

        await verifyAudioTimeAdvances(audioEngine: audioEngine, label: "smoke_initial")

        if audioEngine.isPlaying {
            playerStore.togglePlayPause()
            try? await Task.sleep(nanoseconds: 700_000_000)
            if audioEngine.isPlaying {
                recordViolation("pause_failed", severity: .p0, message: "togglePlayPause() did not pause playback")
            }
            playerStore.togglePlayPause()
            try? await Task.sleep(nanoseconds: 700_000_000)
            if !audioEngine.isPlaying {
                recordViolation("resume_failed", severity: .p0, message: "togglePlayPause() did not resume playback")
            }
            await verifyAudioTimeAdvances(audioEngine: audioEngine, label: "smoke_after_resume")
        }
        if audioEngine.durationSec > 20 {
            let target = audioEngine.durationSec * 0.35
            playerStore.seek(to: target)
            try? await Task.sleep(nanoseconds: 1_000_000_000)
            if !audioEngine.isBufferingSeek && abs(audioEngine.currentTimeSec - target) > 3.5 {
                recordViolation(
                    "seek_position_mismatch",
                    severity: .p1,
                    message: "Seek target=\(String(format: "%.1f", target))s, actual=\(String(format: "%.1f", audioEngine.currentTimeSec))s"
                )
            }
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
        guard await ensureSeedQueue(playerStore: playerStore, audioEngine: audioEngine) else { return }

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
        guard await ensureSeedQueue(playerStore: playerStore, audioEngine: audioEngine) else { return }
        let modes: [PlayerStore.FlowlyAutoMixTimelineMode] = [.classic, .intelligent, .djMix]
        var executedCount = 0
        let suiteStart = Date()

        let savedRepeatMode = playerStore.repeatMode
        while playerStore.repeatMode != .all {
            playerStore.cycleRepeatMode()
        }
        let savedCrossfade = playerStore.crossfadeSec
        if playerStore.crossfadeSec <= 0 {
            playerStore.crossfadeSec = 4.0
        }
        playerStore.useAutoMixV2Execution = true

        for i in 1...30 {
            if Task.isCancelled { break }
            let mode = modes[(i - 1) % modes.count]
            if playerStore.autoMixTimelineMode != mode {
                playerStore.autoMixTimelineMode = mode
            }
            statusMessage = "AutoMix \(i)/30 (\(mode.rawValue))"
            progressFraction = Double(i) / 30.0

            let beforeTrackId = playerStore.currentTrack?.id
            let beforeHistoryCount = PerformanceCoordinator.shared.transitionHistory.count

            // Wait briefly for track duration & shadow transition cue to settle
            for _ in 0..<6 {
                if audioEngine.durationSec > 10 && playerStore.activeTransitionCue != nil { break }
                try? await Task.sleep(nanoseconds: 400_000_000)
            }

            let dur = audioEngine.durationSec
            if dur > 25 {
                let cueOut = playerStore.activeTransitionCue?.outStartSourceSec ?? max(0, dur - 6.0)
                let seekPos = max(0, min(cueOut - 16.0, dur - 18.0))
                log("AUTOMIX_SEEK", "\(i)/30 dur=\(Int(dur))s cueOut=\(Int(cueOut))s seek=\(Int(seekPos))s playing=\(audioEngine.isPlaying) q=\(playerStore.queue.count)")
                playerStore.seek(to: seekPos)

                // Poll up to 24s for real AutoMix transition & handoff completion
                for _ in 0..<48 {
                    if Task.isCancelled { break }
                    try? await Task.sleep(nanoseconds: 500_000_000)
                    let switched = (playerStore.currentTrack?.id != beforeTrackId)
                    let mixing = audioEngine.qaAudioState.isAutoMixMixing
                    if switched && !mixing {
                        break
                    }
                }
            } else {
                log("AUTOMIX_SKIP", "\(i)/30 dur=\(Int(dur))s playing=\(audioEngine.isPlaying) err=\(playerStore.errorMessage ?? "none")")
                await playerStore.playNext(finished: true, useCrossfade: true, skipRotorFeedback: true)
                try? await Task.sleep(nanoseconds: 2_000_000_000)
            }

            let switched = (playerStore.currentTrack?.id != beforeTrackId)
            let historyGrew = (PerformanceCoordinator.shared.transitionHistory.count > beforeHistoryCount)
            if switched || historyGrew {
                executedCount += 1
            } else {
                log("AUTOMIX_STALL", "\(i)/30 pos=\(Int(audioEngine.currentTimeSec))/\(Int(audioEngine.durationSec))s playing=\(audioEngine.isPlaying) bufSeek=\(audioEngine.isBufferingSeek) tState=\(audioEngine.transitionState) qIdx=\(playerStore.currentQueueIndex ?? -1) err=\(playerStore.errorMessage ?? "none")")
            }
            log("AUTOMIX", "\(i)/30 mode=\(mode.rawValue) switched=\(switched) hist=\(PerformanceCoordinator.shared.transitionHistory.count)")
            writeReport(status: "RUNNING", suite: activeSuiteName ?? "automix_30", elapsedSec: Date().timeIntervalSince(suiteStart))
        }

        playerStore.crossfadeSec = savedCrossfade
        while playerStore.repeatMode != savedRepeatMode {
            playerStore.cycleRepeatMode()
        }

        if !Task.isCancelled && executedCount < 25 {
            recordViolation(
                "automix_low_execution_rate",
                severity: .p1,
                message: "Only \(executedCount)/30 AutoMix transitions advanced track/history"
            )
        }
    }

    private func writeReport(status: String, suite: String, elapsedSec: Double) {
        let p0Count = violations.filter { $0.severity == .p0 }.count
        let p1Count = violations.filter { $0.severity == .p1 }.count
        let perf = PerformanceCoordinator.shared
        let ttfaValues = perf.launchHistory.map(\.tapToStartMs).sorted()
        let ttfaMedian = ttfaValues.isEmpty ? 0 : ttfaValues[ttfaValues.count / 2]
        let ttfbValues = perf.launchHistory.map(\.ttfbMs).filter { $0 > 0 }.sorted()
        let ttfbMedian = ttfbValues.isEmpty ? 0 : ttfbValues[ttfbValues.count / 2]
        let violationDicts: [[String: String]] = violations.map {
            ["code": $0.code, "severity": $0.severity.rawValue, "message": $0.message]
        }
        let summary: [String: Any] = [
            "suite": suite,
            "status": status,
            "durationSec": round(elapsedSec * 100) / 100,
            "p0Violations": p0Count,
            "p1Violations": p1Count,
            "totalViolations": violations.count,
            "violations": violationDicts,
            "ramStartMb": round(ramStartMb * 10) / 10,
            "ramEndMb": round(perf.latestRamMb * 10) / 10,
            "ramPeakMb": round(ramPeakMb * 10) / 10,
            "cpuPct": round(perf.latestCpuPct * 10) / 10,
            "ttfaMedianMs": round(ttfaMedian * 10) / 10,
            "ttfbMedianMs": round(ttfbMedian * 10) / 10,
            "underruns": Int(perf.progressiveStreamDiagnostics.underrunCount),
            "stalls": perf.playbackStallDiagnostics.stallCount,
            "hitches": perf.currentHitchCount,
            "transitionsRecorded": perf.transitionHistory.count,
            "launchesRecorded": perf.launchHistory.count,
            "perfEvents": perf.events.suffix(25).map { "[\($0.category)] \($0.message)" },
            "logs": Array(qaLogs.suffix(80))
        ]
        if let data = try? JSONSerialization.data(withJSONObject: summary, options: [.prettyPrinted, .sortedKeys]) {
            try? data.write(to: Self.reportURL, options: .atomic)
            if status != "RUNNING", let json = String(data: data, encoding: .utf8) {
                lastSummaryJSON = json
                log("SUMMARY", json)
            }
        }
    }

    private func log(_ tag: String, _ message: String) {
        let line = "[FLOWLY-QA] [\(tag)] \(message)"
        qaLogs.append(line)
        print(line)
    }
}
#endif
