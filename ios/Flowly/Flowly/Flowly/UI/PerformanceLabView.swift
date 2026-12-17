#if DEBUG || FLOWLY_INTERNAL_HUD
import QuartzCore
import SwiftUI
import UIKit

@MainActor
@Observable
final class DisplayCadenceSampler {
    private var displayLink: CADisplayLink?
    private var lastTimestamp: CFTimeInterval = 0
    private var frameCount: Int = 0
    private(set) var estimatedHz: Double?

    func start() {
        guard displayLink == nil else { return }
        lastTimestamp = 0
        frameCount = 0
        let link = CADisplayLink(target: self, selector: #selector(onFrame(_:)))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    func stop() {
        displayLink?.invalidate()
        displayLink = nil
        estimatedHz = nil
    }

    @objc private func onFrame(_ link: CADisplayLink) {
        if lastTimestamp == 0 {
            lastTimestamp = link.timestamp
            return
        }
        frameCount += 1
        let elapsed = link.timestamp - lastTimestamp
        if elapsed >= 0.5 {
            estimatedHz = Double(frameCount) / elapsed
            frameCount = 0
            lastTimestamp = link.timestamp
        }
    }
}

struct DiagnosticExportReport: Codable {
    let generatedAt: String
    let appVersion: String
    let appBuild: String
    let buildIdentifier: String
    let deviceModel: String
    let osVersion: String
    let performanceProfile: String
    let visualMode: String
    let effectiveVisualStyle: String
    let thermalState: String
    let lowPowerMode: Bool
    let reduceMotion: Bool
    let memoryFootprintMB: Double?
    let cpuPercent: Double?
    let estimatedDisplayCadenceHz: Double?
    let startupTimings: StartupTimingsSnapshot
    let audioEngineState: String
    let audioFormat: String
    let activeDeck: String
    let hasPreloadedDeck: Bool
    let playbackContextType: String
    let audioInterruptions: Int
    let audioCacheMB: UInt64
    let offlineDownloadsMB: UInt64
    let lockMotionCacheMB: UInt64
    let artworkCacheMB: Double
    let activeBackgroundTasks: Int
    let waveDiagnostics: WaveDiagnosticsSnapshot
    let shadowTransitionDiagnostics: ShadowTransitionDiagnosticsSnapshot
    let autoMixExecutionDiagnostics: AutoMixExecutionDiagnosticsSnapshot
    let autoMixReadiness: AutoMixReadinessSnapshot
    let transitionHistory: [TransitionHistoryEntry]
    let strategyDistribution: [String: Int]
    let smartPreloadDiagnostics: SmartPreloadDiagnosticsSnapshot
    let smartQueueDiagnostics: SmartQueueDiagnosticsSnapshot
    let shuffleDiagnostics: ShuffleDiagnosticsSnapshot
    let loudnessDiagnostics: LoudnessNormalizationDiagnosticsSnapshot
    let recentTrackedTasks: [TrackedTaskRecord]
    let sessionSummary: DiagnosticSessionSummary?
    let sessionTimeSeries: [DiagnosticSample]
    let recentEvents: [DiagnosticEvent]
}

struct PerformanceLabView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var cadenceSampler = DisplayCadenceSampler()
    @State private var memoryMB: Double?
    @State private var cpuPct: Double?
    @State private var artworkCacheMB: Double = 0
    @State private var audioCacheMB: UInt64 = 0
    @State private var offlineMB: UInt64 = 0
    @State private var motionMB: UInt64 = 0
    @State private var sampleTimer: Timer?
    @State private var exportedFileURL: URL?
    @State private var waveExportedFileURL: URL?
    @State private var waveRecorderSummary: WaveRecorderSummary?
    @State private var sessionNameInput: String = "Flowly Session"

    private var perf: PerformanceCoordinator { PerformanceCoordinator.shared }

    private var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
    }

    private var appBuild: String {
        Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"
    }

    private var deviceMachineId: String {
        var sysinfo = utsname()
        uname(&sysinfo)
        return withUnsafePointer(to: &sysinfo.machine) {
            $0.withMemoryRebound(to: CChar.self, capacity: 1) {
                String(cString: $0)
            }
        }
    }

    private var thermalLabel: String {
        switch perf.thermalState {
        case .nominal: return "Nominal"
        case .fair: return "Fair"
        case .serious: return "Serious"
        case .critical: return "Critical"
        @unknown default: return "Unknown"
        }
    }

    var body: some View {
        NavigationStack {
            List {
                Section("Система и профиль") {
                    row("App", "\(appVersion) (\(appBuild)) • 12C.2.5")
                    row("Device", "\(deviceMachineId) • \(ProcessInfo.processInfo.operatingSystemVersionString)")
                    row("Profile", perf.profile.rawValue)
                    row("Visual Mode", "\(perf.visualMode.shortTitle) -> \(perf.effectiveVisualStyle.rawValue)\(perf.isClassicRecommendedDevice ? " (Rec: Classic)" : "")")
                    row("Thermal State", thermalLabel)
                    row("Low Power Mode", perf.isLowPowerMode ? "Enabled" : "Off")
                    row("Reduce Motion", perf.isReduceMotionEnabled ? "Enabled" : "Off")
                    row("Memory Warnings", "\(perf.memoryWarningCount)")

                    Picker("Debug Profile Override", selection: Binding(
                        get: { perf.simulatedProfileOverride },
                        set: { perf.simulatedProfileOverride = $0 }
                    )) {
                        Text("Auto (System)").tag(PerformanceProfile?.none)
                        ForEach(PerformanceProfile.allCases, id: \.self) { p in
                            Text("Sim: \(p.rawValue)").tag(PerformanceProfile?.some(p))
                        }
                    }
                }

                Section("Процесс и рендер (во время HUD)") {
                    row("Memory Footprint", memoryMB.map { String(format: "%.1f MB", $0) } ?? "Unavailable")
                    row("CPU Usage (est.)", cpuPct.map { String(format: "%.1f%%", $0) } ?? "Unavailable")
                    row(
                        "DisplayLink Cadence (est.)",
                        cadenceSampler.estimatedHz.map { String(format: "%.1f Hz", $0) } ?? "Sampling…"
                    )
                }

                Section("Старт (OSSignposter / ms)") {
                    row("Cached Home Render", formatMs(perf.startupTimings.cachedHomeRenderMs))
                    row("Snapshot Load", formatMs(perf.startupTimings.snapshotLoadMs))
                    row("Rust Core Init", formatMs(perf.startupTimings.coreInitMs))
                    row("YM Auth Validation", formatMs(perf.startupTimings.authValidationMs))
                }

                Section("Аудио-движок") {
                    let st = perf.playbackStallDiagnostics
                    row("State", audioEngine.isPlaying ? "Playing" : "Paused/Idle")
                    row("Format", audioEngine.activeAudioFormatSummary)
                    row("Active Deck", "\(audioEngine.activeDeckLabel) (playing=\(st.activeDeckPlaying ? "1" : "0") eng=\(st.engineRunning ? "1" : "0"))")
                    row("Preloaded Deck", audioEngine.hasInactiveDeckFile ? "Ready" : "Empty")
                    row("Crossfading", audioEngine.isCrossfading ? "Yes" : "No")
                    row("Stalls / Interrupts", "\(st.stallCount) / \(audioEngine.interruptionCount)")
                    if let stallReason = st.lastStallReason, !stallReason.isEmpty {
                        row("Last Stall", stallReason)
                    }
                    row("Audio Underruns", "Unavailable (no public API)")
                }

                Section("Network Diagnostics") {
                    let nd = perf.networkDiagnostics
                    row("Endpoint / Mode", "\(nd.lastEndpointHost) (\(nd.lastTrackMode))")
                    row("Time to First Audio", formatMs(nd.lastTimeToFirstAudioMs))
                    row("URL / TTFB / DL", "\(formatMs(nd.lastUrlResolveMs)) / \(formatMs(nd.lastHttpTtfbMs)) / \(formatMs(nd.lastDownloadMs))")
                    row("UNCUT / AudioPrep", "\(formatMs(nd.lastUncutResolveMs)) / \(formatMs(nd.lastAudioPrepMs))")
                    row("Cache Hit/Miss/Ret", "\(nd.cacheHits) / \(nd.cacheMisses) / \(nd.retriesCount)")
                }

                Section("Progressive Streaming") {
                    let ps = perf.progressiveStreamDiagnostics
                    row("Playback Path", ps.playbackPath)
                    row("TTFA / InitBuf", "\(formatMs(ps.actualTtfaMs)) / \(formatMs(ps.initialBufferMs))")
                    row("Buffer Fill / Underruns", "\(formatMs(ps.bufferFillMs)) / \(ps.underrunCount)")
                    row("Rendered Frames", "\(ps.renderedFrames)")
                    row("Cache Completed", ps.cacheCompleted ? "Yes" : "No")
                }

                Section("AnalysisV2 & MusicIndex") {
                    let av2 = perf.analysisV2Diagnostics
                    let sq = perf.smartQueueDiagnostics
                    row("Req / Pend / Done", "\(av2.requestedCount) / \(av2.pendingCount) / \(av2.completedCount)")
                    row("Fail / Cache Hits", "\(av2.failedCount) / \(av2.cacheHits)")
                    row("MusicIndex Cov", "\(sq.analyzedCandidateCount)/\(sq.candidateCount)")
                    if let fail = av2.lastFailureReason, !fail.isEmpty {
                        row("Last Analysis Err", fail)
                    }
                }

                Section("Wave Diagnostics (Rotor 2.0)") {
                    let wd = perf.waveDiagnostics
                    row("Station", wd.stationType)
                    row("Seeds", wd.activeSeeds.isEmpty ? "default" : wd.activeSeeds.joined(separator: ", "))
                    row("Session", "\(wd.sessionMode) (\(wd.sessionPrefix) / \(wd.batchPrefix))")
                    row("Last Batch", "raw=\(wd.lastRawCount) -> acc=\(wd.lastAcceptedCount)")
                    row("Excluded", "queue=\(wd.lastExcludedQueueCount), hist=\(wd.lastExcludedHistoryCount)\(wd.softHistoryRelaxed ? " (relaxed)" : "")")
                    row("Feedback (/feedback)", "q=\(wd.feedbackQueuedCount) ok=\(wd.feedbackSentCount) fail=\(wd.feedbackFailedCount) status=\(wd.lastFeedbackHttpStatus)")
                    row("Plays (/plays)", "ok=\(wd.playsSentCount) fail=\(wd.playsFailedCount) status=\(wd.lastPlaysHttpStatus)")
                    row("Prefetch / Err", "pref=\(wd.prefetchCount) hit=\(wd.prefetchHitCount) miss=\(wd.prefetchMissCount) starv=\(wd.queueStarvationCount) err=\(wd.retryOrErrorCount)")
                    row(
                        "Latencies (ms)",
                        "rotor=\(formatMs(wd.lastRotorLatencyMs)) url=\(formatMs(wd.lastUrlResolveMs)) prep=\(formatMs(wd.lastAudioPrepMs))"
                    )
                    if let err = wd.lastError, !err.isEmpty {
                        row("Last Error", err)
                    }
                }

                Section("Wave Session Recorder") {
                    let rec = waveRecorderSummary ?? playerStore.waveRecorderSummary()
                    let isRec = rec?.enabled ?? false
                    row("Status", isRec ? "Recording (10 MB cap)" : "Stopped (default off)")
                    if let rec {
                        row("Events / Size", "\(rec.eventCount) (drop=\(rec.droppedEventsCount)) • \(rec.approxBytes / 1024) KB")
                        row("Unique", "\(rec.uniqueTracksCount) tracks • \(rec.uniqueArtistsCount) artists • \(rec.batchesCount) batches")
                        row("HTTP", "/plays \(rec.playsOk)/\(rec.playsFail) • /feedback \(rec.feedbackOk)/\(rec.feedbackFail)")
                    }
                    HStack {
                        Button(isRec ? "Stop Recording" : "Start Recording") {
                            if isRec {
                                playerStore.waveRecorderStop()
                            } else {
                                playerStore.waveRecorderStart()
                            }
                            waveRecorderSummary = playerStore.waveRecorderSummary()
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(isRec ? .orange : AtmospherePalette.primaryAccent)

                        Button("Clear Log") {
                            playerStore.waveRecorderClear()
                            waveExportedFileURL = nil
                            waveRecorderSummary = playerStore.waveRecorderSummary()
                        }
                        .buttonStyle(.bordered)
                    }
                    HStack {
                        Button("Export JSON") {
                            if let json = playerStore.waveRecorderExportJson() {
                                let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_wave_session.json")
                                try? json.write(to: url, atomically: true, encoding: .utf8)
                                waveExportedFileURL = url
                            }
                        }
                        .buttonStyle(.bordered)

                        Button("Export TXT") {
                            if let txt = playerStore.waveRecorderExportTxt() {
                                let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_wave_session.txt")
                                try? txt.write(to: url, atomically: true, encoding: .utf8)
                                waveExportedFileURL = url
                            }
                        }
                        .buttonStyle(.bordered)
                    }
                    if let waveExportedFileURL {
                        ShareLink(item: waveExportedFileURL) {
                            Label("Share Wave Session Log", systemImage: "square.and.arrow.up")
                        }
                    }
                }

                Section("Transition Intelligence (Shadow 12B)") {
                    let st = perf.shadowTransitionDiagnostics
                    row("Strategy", st.strategy)
                    let bpmText = "\(st.fromBpm.map { String(format: "%.1f", $0) } ?? "?") -> \(st.toBpm.map { String(format: "%.1f", $0) } ?? "?") (x\(String(format: "%.4f", st.targetTempoRatio)))"
                    row("BPM / Ratio", bpmText)
                    let camText = "\(st.fromCamelot ?? "?") -> \(st.toCamelot ?? "?")"
                    row("Key Compat", "\(st.keyCompatibility) (\(camText))")
                    row("Out / In (src)", String(format: "%.1f–%.1f s -> %.1f s", st.outStartSourceSec, st.outEndSourceSec, st.inStartSourceSec))
                    let barsText = st.durationBars.map { " (\($0) bars)" } ?? ""
                    row("Duration", String(format: "%.2f s%@", st.durationSec, barsText))
                    row("Confidence", "\(Int((st.confidence * 100).rounded()))% • \(st.planningTimeUs) µs")
                    if let reason = st.fallbackReason, !reason.isEmpty {
                        row("Fallback", reason)
                    }
                }

                Section("AutoMix 2.0 Execution") {
                    let am = perf.autoMixExecutionDiagnostics
                    let rd = perf.autoMixReadiness
                    Toggle("Enable AutoMix 2.0 Execution", isOn: Binding(
                        get: { playerStore.useAutoMixV2Execution },
                        set: { playerStore.useAutoMixV2Execution = $0 }
                    ))
                    row("Readiness (A/D/An/P/M)", "\(rd.audioReady ? "1" : "0")/\(rd.deckReady ? "1" : "0")/\(rd.analysisReady ? "1" : "0")/\(rd.transitionPlanReady ? "1" : "0")/\(rd.mixReady ? "1" : "0")")
                    row("Planned / Executed", "\(am.plannedStrategy) / \(am.executedStrategy) [DSP: \(am.executedDspPreset)]")
                    row("State", am.transitionState)
                    let startText = "\(am.plannedStartSourceSec.map { String(format: "%.2f s", $0) } ?? "—") / \(am.actualStartSourceSec.map { String(format: "%.2f s", $0) } ?? "—")"
                    row("Start (Plan / Actual)", startText)
                    row("Skipped Out / In", String(format: "%.1f s / %.1f s", am.skippedOutroSec, am.skippedIntroSec))
                    row("Planned Lead Time", am.plannedLeadTimeSec.map { String(format: "%.2f s", $0) } ?? "—")
                    row("Start Timing Error", formatMs(am.startTimingErrorMs))
                    row("Beat Alignment Error", am.beatAlignmentErrorMs.map { String(format: "%.1f ms", $0) } ?? "N/A (non-beatmatch)")
                    row("Tempo Ratio / DSP Lat", String(format: "x%.4f / %.1f ms", am.tempoRatio, am.dspLatencyMs))
                    row("Duration / Gains", String(format: "%.2f s / out=%.2f in=%.2f", am.transitionDurationSec, am.outgoingGainLinear, am.incomingGainLinear))
                    row("Measured Peak", am.measuredPeakDbfs.map { String(format: "%.1f dBFS", $0) } ?? "Unavailable (tap off)")
                    row("Prep Latency", formatMs(am.preparationLatencyMs))
                    row("Completed / Cancelled", "\(am.completedCount) / \(am.cancelledCount)")
                    if !perf.strategyDistribution.isEmpty {
                        let distText = perf.strategyDistribution.sorted(by: { $0.key < $1.key }).map { "\($0.key)=\($0.value)" }.joined(separator: ", ")
                        row("Strategy Dist", distText)
                    }
                    if let reason = am.fallbackReason, !reason.isEmpty {
                        row("Fallback Reason", reason)
                    }
                    let stabText = "G:\(am.fromGlobalTempoStability.map { String(format: "%.2f", $0) } ?? "?")/\(am.toGlobalTempoStability.map { String(format: "%.2f", $0) } ?? "?") L:\(am.fromLocalTempoStability.map { String(format: "%.2f", $0) } ?? "?")/\(am.toLocalTempoStability.map { String(format: "%.2f", $0) } ?? "?")"
                    row("Stability (Out/In)", stabText)
                    let confText = "B:\(am.fromBpmConfidence.map { String(format: "%.2f", $0) } ?? "?")/\(am.toBpmConfidence.map { String(format: "%.2f", $0) } ?? "?") G:\(am.fromBeatGridConfidence.map { String(format: "%.2f", $0) } ?? "?")/\(am.toBeatGridConfidence.map { String(format: "%.2f", $0) } ?? "?") D:\(am.fromDownbeatConfidence.map { String(format: "%.2f", $0) } ?? "?")/\(am.toDownbeatConfidence.map { String(format: "%.2f", $0) } ?? "?")"
                    row("Conf (BPM/Grid/DB)", confText)
                    row("Half/Double", am.halfDoubleInterpretation)
                    if let detail = am.failedConditionDetail, !detail.isEmpty {
                        row("Failed Condition", detail)
                    }
                    if !am.rejectedStrategies.isEmpty {
                        row("Rejected", am.rejectedStrategies.joined(separator: "; "))
                    }
                }

                if !perf.transitionHistory.isEmpty {
                    Section("Transition History (Last \(perf.transitionHistory.count))") {
                        ForEach(perf.transitionHistory.prefix(10)) { item in
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(item.executedStrategy) • \(item.state) • \(Int((item.confidence * 100).rounded()))%")
                                    .font(.caption.monospaced())
                                Text(String(format: "dur=%.1fs skip=%.1f/%.1fs ratio=x%.3f err=%@", item.durationSec, item.skippedOutroSec, item.skippedIntroSec, item.tempoRatio, formatMs(item.startTimingErrorMs)))
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }

                Section("Smart Queue (12C.2.1)") {
                    let sq = perf.smartQueueDiagnostics
                    row("Smart Mix / State", "\(sq.smartMixEnabled ? "On" : "Off") / \(sq.state)")
                    row("Candidates (Tot/An/Compat)", "\(sq.candidateCount) / \(sq.analyzedCandidateCount) / \(sq.compatibleCandidateCount)")
                    row("Musical Index / Cov", "\(sq.analyzedIndexCount) (\(String(format: "%.1f%%", sq.musicalIndexCoveragePct)))")
                    row("Musical Mix Share", String(format: "%.0f%%", sq.musicalTransitionSharePct))
                    row("Cache Hit / Miss", "\(sq.analysisCacheHitCount) / \(sq.analysisCacheMissCount)")
                    if sq.missingAnalysisReasons != "—" && !sq.missingAnalysisReasons.isEmpty {
                        row("Missing Analysis", sq.missingAnalysisReasons)
                    }
                    row("Candidate Source", sq.candidateSource)
                    row("Selected Pos", sq.selectedCandidatePos > 0 ? "#\(sq.selectedCandidatePos)" : "—")
                    let scoreText = sq.compatibilityScore.map { String(format: "%.1f", $0) } ?? "—"
                    let origText = sq.originalNextScore.map { String(format: "%.1f", $0) } ?? "—"
                    let confText = sq.compatibilityConfidence.map { "\(Int(($0 * 100).rounded()))%" } ?? "—"
                    row("Score (Sel / Orig / Conf)", "\(scoreText) / \(origText) / \(confText)")
                    row("Tempo / Key / Energy", "\(sq.tempoScore.map { String(format: "%.0f", $0) } ?? "—") / \(sq.harmonicScore.map { String(format: "%.0f", $0) } ?? "—") / \(sq.energyScore.map { String(format: "%.0f", $0) } ?? "—")")
                    row("Strategy (Pred / Exec)", "\(sq.predictedStrategy) / \(sq.executedStrategy)")
                    row("Planning Latency", "\(sq.planningLatencyUs) µs")
                    row("Reason", sq.selectionReason)
                    if let reason = sq.fallbackReason, !reason.isEmpty {
                        row("Fallback Reason", reason)
                    }
                }

                Section("Shuffle Engine") {
                    let sh = perf.shuffleDiagnostics
                    row("Mode / Shuffle State", "\(sh.queueMode) / \(sh.shuffleState)")
                    row("Collection (Loaded / IDs / Total)", "\(sh.loadedTrackCount) / \(sh.availableTrackIdsCount) / \(sh.collectionTotalCount)\(sh.isPartialCollection ? " (Partial)" : "")")
                    row("Queue Source", "\(sh.queueSource) (init=\(sh.initialPlaybackQueueCount), partialSnap=\(sh.partialSnapshotUsed ? "Yes" : "No"))")
                    row("Queue / Played / Rem", "\(sh.shuffledQueueCount) / \(sh.playedCount) / \(sh.remainingCount)")
                    row("Duplicates / Gen", "\(sh.duplicateCount) / \(sh.queueGeneration)")
                }

                Section("Smart Preload 2.0") {
                    let sp = perf.smartPreloadDiagnostics
                    row("Preload Depth / Ready", "\(sp.preloadDepth) / \(sp.readyTracksCount)")
                    row("Cache Hit / Miss", "\(sp.cacheHitCount) / \(sp.cacheMissCount)")
                    row("Prepared Deck Hit / Miss", "\(sp.preparedDeckHitCount) / \(sp.preparedDeckMissCount)")
                    row("Skip-to-Audio", formatMs(sp.lastSkipToAudioMs))
                    row("Download / Audio Prep", "\(formatMs(sp.lastDownloadMs)) / \(formatMs(sp.lastAudioPrepMs))")
                    row("Active Downloads", "\(sp.activeDownloadCount)")
                    row("Frequent Skip Mode", sp.isFrequentSkipMode ? "Active" : "Off")
                    row("Starvation Count", "\(sp.queueStarvationCount + perf.waveDiagnostics.queueStarvationCount)")
                    if let reason = sp.lastWaitReason, !reason.isEmpty {
                        row("Last Wait Reason", reason)
                    }
                }

                Section("Loudness Normalization") {
                    let ln = perf.loudnessDiagnostics
                    row("State", ln.normalizationState)
                    row("Integrated / Target", "\(ln.integratedLufs.map { String(format: "%.1f LUFS", $0) } ?? "—") / \(String(format: "%.0f LUFS", ln.targetLufs))")
                    row("Applied Gain", String(format: "%+.1f dB", ln.appliedGainDb))
                    row("Peak Headroom", ln.peakHeadroomDb.map { String(format: "%.1f dB", $0) } ?? "—")
                    if let reason = ln.fallbackReason, !reason.isEmpty {
                        row("Fallback Reason", reason)
                    }
                }

                Section("Кеши") {
                    row("Audio Cache (LRU 1024 MB)", "\(audioCacheMB) MB")
                    row("Artwork Disk Cache (100 MB)", String(format: "%.1f MB", artworkCacheMB))
                    row("Lock Motion Cache (150 MB)", "\(motionMB) MB")
                    row("Offline Downloads (Permanent)", "\(offlineMB) MB")
                }

                Section("Диагностическая сессия") {
                    TextField("Название сессии", text: $sessionNameInput)
                        .textInputAutocapitalization(.never)
                        .disabled(perf.isDiagnosticSessionActive)

                    HStack {
                        Button(perf.isDiagnosticSessionActive ? "Stop Diagnostic Session" : "Start Diagnostic Session") {
                            if perf.isDiagnosticSessionActive {
                                perf.stopDiagnosticSession()
                            } else {
                                perf.startDiagnosticSession(title: sessionNameInput)
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(perf.isDiagnosticSessionActive ? .orange : AtmospherePalette.primaryAccent)

                        Spacer()

                        Button("Export") {
                            exportedFileURL = buildExportFile()
                        }
                        .buttonStyle(.bordered)
                    }

                    if let summary = perf.currentSessionSummary() {
                        row("Session Duration", String(format: "%.0f s", summary.durationSec))
                        if let mem = summary.memoryStatsMB {
                            row("Mem (min/avg/p95/max)", String(format: "%.1f / %.1f / %.1f / %.1f MB (n=%d)", mem.min, mem.avg, mem.p95, mem.max, mem.count))
                        }
                        if let cpu = summary.cpuStats {
                            row("CPU (min/avg/p95/max)", String(format: "%.1f / %.1f / %.1f / %.1f%% (n=%d)", cpu.min, cpu.avg, cpu.p95, cpu.max, cpu.count))
                        }
                        if let hz = summary.cadenceStatsHz {
                            row("Cadence (min/avg/max)", String(format: "%.1f / %.1f / %.1f Hz", hz.min, hz.avg, hz.max))
                        }
                        row("Hitches (>33.3ms)", "\(summary.hitchCount) • max=\(formatMs(summary.maxUiDelayMs))")
                        row("Active Tasks", "\(perf.activeBackgroundTaskCount)")
                    }

                    if let exportedFileURL {
                        ShareLink(item: exportedFileURL) {
                            Label("Share Diagnostic Report (JSON + Summary)", systemImage: "square.and.arrow.up")
                        }
                    }

                    ForEach(perf.events.suffix(25).reversed()) { ev in
                        VStack(alignment: .leading, spacing: 2) {
                            Text("[\(ev.category)] \(ev.message)")
                                .font(.caption.monospaced())
                            Text(ev.timestamp.formatted(date: .omitted, time: .standard))
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .navigationTitle("Flowly Performance Lab")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
            .onAppear {
                cadenceSampler.start()
                refreshMetrics()
                sampleTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { _ in
                    Task { @MainActor in
                        refreshMetrics()
                    }
                }
            }
            .onDisappear {
                sampleTimer?.invalidate()
                sampleTimer = nil
                cadenceSampler.stop()
            }
        }
        .preferredColorScheme(.dark)
    }

    private func row(_ label: String, _ value: String) -> some View {
        LabeledContent(label) {
            Text(value)
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
        }
    }

    private func formatMs(_ val: Double?) -> String {
        guard let val else { return "Unavailable" }
        return String(format: "%.1f ms", val)
    }

    private func refreshMetrics() {
        memoryMB = PerformanceCoordinator.currentMemoryFootprintMB()
        cpuPct = PerformanceCoordinator.currentProcessCPUPercent()
        audioCacheMB = playerStore.getAudioCacheMb()
        offlineMB = playerStore.getOfflineDownloadsMb()
        motionMB = playerStore.getLockMotionCacheMb()
        Task {
            let artBytes = await ImageDiskCache.shared.totalBytes()
            artworkCacheMB = Double(artBytes) / (1024.0 * 1024.0)
        }
    }

    private func buildExportFile() -> URL? {
        let report = DiagnosticExportReport(
            generatedAt: ISO8601DateFormatter().string(from: Date()),
            appVersion: appVersion,
            appBuild: appBuild,
            buildIdentifier: "\(appVersion) (\(appBuild)) • Phase 12C.2.5",
            deviceModel: deviceMachineId,
            osVersion: ProcessInfo.processInfo.operatingSystemVersionString,
            performanceProfile: perf.profile.rawValue,
            visualMode: perf.visualMode.rawValue,
            effectiveVisualStyle: perf.effectiveVisualStyle.rawValue,
            thermalState: thermalLabel,
            lowPowerMode: perf.isLowPowerMode,
            reduceMotion: perf.isReduceMotionEnabled,
            memoryFootprintMB: memoryMB,
            cpuPercent: cpuPct,
            estimatedDisplayCadenceHz: cadenceSampler.estimatedHz,
            startupTimings: perf.startupTimings,
            audioEngineState: audioEngine.isPlaying ? "Playing" : "Paused/Idle",
            audioFormat: audioEngine.activeAudioFormatSummary,
            activeDeck: audioEngine.activeDeckLabel,
            hasPreloadedDeck: audioEngine.hasInactiveDeckFile,
            playbackContextType: playerStore.playbackContext.redactedType,
            audioInterruptions: audioEngine.interruptionCount,
            audioCacheMB: audioCacheMB,
            offlineDownloadsMB: offlineMB,
            lockMotionCacheMB: motionMB,
            artworkCacheMB: artworkCacheMB,
            activeBackgroundTasks: perf.activeBackgroundTaskCount,
            waveDiagnostics: perf.waveDiagnostics,
            shadowTransitionDiagnostics: perf.shadowTransitionDiagnostics,
            autoMixExecutionDiagnostics: perf.autoMixExecutionDiagnostics,
            autoMixReadiness: perf.autoMixReadiness,
            transitionHistory: perf.transitionHistory,
            strategyDistribution: perf.strategyDistribution,
            smartPreloadDiagnostics: perf.smartPreloadDiagnostics,
            smartQueueDiagnostics: perf.smartQueueDiagnostics,
            shuffleDiagnostics: perf.shuffleDiagnostics,
            loudnessDiagnostics: perf.loudnessDiagnostics,
            recentTrackedTasks: perf.recentTrackedTasks,
            sessionSummary: perf.currentSessionSummary(),
            sessionTimeSeries: perf.sessionTimeSeries,
            recentEvents: Array(perf.events.suffix(100))
        )

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let jsonData = try? encoder.encode(report),
              let jsonText = String(data: jsonData, encoding: .utf8) else {
            return nil
        }

        let summary = """
        Flowly Performance Lab Diagnostic Report
        Generated: \(report.generatedAt)
        App: \(report.appVersion) (\(report.appBuild)) | Device: \(report.deviceModel)
        OS: \(report.osVersion)
        Profile: \(report.performanceProfile) | Thermal: \(report.thermalState) | LPM: \(report.lowPowerMode)
        Memory: \(report.memoryFootprintMB.map { String(format: "%.1f MB", $0) } ?? "N/A") | CPU: \(report.cpuPercent.map { String(format: "%.1f%%", $0) } ?? "N/A")
        Audio: \(report.audioEngineState) | \(report.audioFormat) | \(report.activeDeck) | Interruptions: \(report.audioInterruptions)

        --- JSON ---
        \(jsonText)
        """

        let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_perf_report.txt")
        try? summary.data(using: .utf8)?.write(to: url, options: .atomic)
        return url
    }
}
#endif
