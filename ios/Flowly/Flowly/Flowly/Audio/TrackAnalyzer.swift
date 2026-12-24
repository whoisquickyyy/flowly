import Foundation
import AVFoundation

enum TrackAnalysisReliability: String, Codable, Sendable {
    case reliable
    case lowConfidence
    case unavailable

    init(ffi: AnalysisReliability) {
        switch ffi {
        case .reliable: self = .reliable
        case .lowConfidence: self = .lowConfidence
        case .unavailable: self = .unavailable
        }
    }

    var russianLabel: String {
        switch self {
        case .reliable: return "Высокая"
        case .lowConfidence: return "Низкая"
        case .unavailable: return "Ненадёжно"
        }
    }
}

struct TrackPhraseInfo: Codable, Sendable, Equatable {
    let startSec: Double
    let endSec: Double
    let energy: Float
    let label: String
    let vocalDensity: Float
    let vocalConfidence: Float
    let confidence: Float
    let repetitionScore: Float
}

struct TrackAudioAnalysis: Codable, Sendable {
    let schemaVersion: UInt32
    let trackId: String
    let durationSec: Double
    let sampleRateHz: UInt32
    let channels: UInt16

    // BPM & Tempo
    let detectedBpm: Double?
    let bpmConfidence: Double
    let bpmReliability: TrackAnalysisReliability
    let tempoStability: Double
    let halfDoubleAmbiguous: Bool

    // Beat Grid & Downbeats
    let beatGridSec: [Double]
    let downbeatsSec: [Double]
    let firstDownbeatSec: Double?
    let beatGridConfidence: Double
    let beatGridReliability: TrackAnalysisReliability

    // Harmonic Key & Camelot
    let keyName: String?
    let camelotKey: String?
    let keyConfidence: Double
    let keyReliability: TrackAnalysisReliability

    // Loudness (EBU R128)
    let integratedLufs: Double?
    let loudnessRangeLu: Double?
    let samplePeakDb: Double?
    let loudnessReliability: TrackAnalysisReliability

    // Multi-LOD Waveform
    let waveformOverview: [Float]
    let waveformDetail: [Float]
    let headPeaks: [Float]
    let tailPeaks: [Float]

    // Energy, Vocal & Structure
    let energyCurve: [Float]
    let averageEnergy: Double
    let headVocal: Double
    let tailVocal: Double
    let phrases: [TrackPhraseInfo]

    // Cue Points
    let headCueSec: Double
    let tailCueSec: Double
    let cueReliability: TrackAnalysisReliability

    // Limitations / Diagnostics
    let limitations: [String]

    /// Legacy compatibility accessor for existing TransitionStore/AutoMix code until Phase 12B.
    var bpm: Double { detectedBpm ?? 120.0 }

    init(ffi: AudioAnalysisV2) {
        self.schemaVersion = ffi.schemaVersion
        self.trackId = ffi.trackId
        self.durationSec = ffi.durationSec
        self.sampleRateHz = ffi.sampleRateHz
        self.channels = ffi.channels
        self.detectedBpm = ffi.bpm
        self.bpmConfidence = ffi.bpmConfidence
        self.bpmReliability = TrackAnalysisReliability(ffi: ffi.bpmReliability)
        self.tempoStability = ffi.tempoStability
        self.halfDoubleAmbiguous = ffi.halfDoubleAmbiguous
        self.beatGridSec = ffi.beatGridSec
        self.downbeatsSec = ffi.downbeatsSec
        self.firstDownbeatSec = ffi.firstDownbeatSec
        self.beatGridConfidence = ffi.beatGridConfidence
        self.beatGridReliability = TrackAnalysisReliability(ffi: ffi.beatGridReliability)
        self.keyName = ffi.keyName
        self.camelotKey = ffi.camelotKey
        self.keyConfidence = ffi.keyConfidence
        self.keyReliability = TrackAnalysisReliability(ffi: ffi.keyReliability)
        self.integratedLufs = ffi.integratedLufs
        self.loudnessRangeLu = ffi.loudnessRangeLu
        self.samplePeakDb = ffi.samplePeakDb
        self.loudnessReliability = TrackAnalysisReliability(ffi: ffi.loudnessReliability)
        self.waveformOverview = ffi.waveformOverview
        self.waveformDetail = ffi.waveformDetail
        self.headPeaks = ffi.headPeaks
        self.tailPeaks = ffi.tailPeaks
        self.energyCurve = ffi.energyCurve
        self.averageEnergy = ffi.averageEnergy
        self.headVocal = ffi.headVocal
        self.tailVocal = ffi.tailVocal
        self.phrases = ffi.phrases.map {
            TrackPhraseInfo(
                startSec: $0.startSec,
                endSec: $0.endSec,
                energy: $0.energy,
                label: $0.label,
                vocalDensity: $0.vocalDensity,
                vocalConfidence: $0.vocalConfidence,
                confidence: $0.confidence,
                repetitionScore: $0.repetitionScore
            )
        }
        self.headCueSec = ffi.headCueSec
        self.tailCueSec = ffi.tailCueSec
        self.cueReliability = TrackAnalysisReliability(ffi: ffi.cueReliability)
        self.limitations = ffi.limitations
    }
}

actor TrackAnalyzer {
    static let shared = TrackAnalyzer()

    private var core: FlowlyCore?
    private var ramCache: [String: TrackAudioAnalysis] = [:]
    private var ramOrder: [String] = []
    private var inFlight: [String: (isPriority: Bool, task: Task<TrackAudioAnalysis?, Never>)] = [:]
    private var activeWorkers = 0
    private var waiters: [(id: UUID, isPriority: Bool, continuation: CheckedContinuation<Void, Never>)] = []

    private let maxRamEntries = 120
    private var indexedTrackIds: Set<String> = {
        let arr = UserDefaults.standard.stringArray(forKey: "flowly_analyzed_track_ids") ?? []
        return Set(arr)
    }()

    func knownAnalyzedTrackIds() -> Set<String> {
        indexedTrackIds
    }

    func warmIndexFromCache(core: FlowlyCore, candidateIds: [String]) -> Set<String> {
        guard indexedTrackIds.count < 24 else { return indexedTrackIds }
        var added = 0
        for id in candidateIds.prefix(150) where !indexedTrackIds.contains(id) {
            if core.getCachedAudioAnalysis(trackId: id) != nil {
                indexedTrackIds.insert(id)
                added += 1
            }
        }
        if added > 0 {
            UserDefaults.standard.set(Array(indexedTrackIds), forKey: "flowly_analyzed_track_ids")
        }
        return indexedTrackIds
    }

    private func recordAnalyzedId(_ trackId: String) {
        if indexedTrackIds.insert(trackId).inserted {
            if indexedTrackIds.count > 4000 {
                let trimmed = Array(indexedTrackIds.prefix(3500))
                indexedTrackIds = Set(trimmed)
            }
            UserDefaults.standard.set(Array(indexedTrackIds), forKey: "flowly_analyzed_track_ids")
        }
    }

    func configure(core: FlowlyCore?) {
        self.core = core
    }

    func cached(_ trackId: String, effectiveKey: String? = nil) -> TrackAudioAnalysis? {
        let storageKey = effectiveKey ?? trackId
        if let hit = ramCache[storageKey] {
            touchRam(storageKey)
            recordAnalyzedId(trackId)
            Task { @MainActor in
                PerformanceCoordinator.shared.analysisV2Diagnostics.cacheHits += 1
            }
            return hit
        }
        if let ffi = core?.getCachedAudioAnalysis(trackId: storageKey) {
            let mapped = TrackAudioAnalysis(ffi: ffi)
            insertRam(mapped, storageKey: storageKey)
            recordAnalyzedId(trackId)
            Task { @MainActor in
                PerformanceCoordinator.shared.analysisV2Diagnostics.cacheHits += 1
            }
            return mapped
        }
        return nil
    }

    func isAnalyzing(_ trackId: String, effectiveKey: String? = nil) -> Bool {
        inFlight[effectiveKey ?? trackId] != nil
    }

    func cancelBackgroundAnalysis(except priorityKey: String? = nil) {
        for (tid, entry) in inFlight where !entry.isPriority && tid != priorityKey {
            entry.task.cancel()
            core?.cancelAudioAnalysis(trackId: tid)
        }
    }

    func analyze(trackId: String, effectiveKey: String? = nil, fileURL: URL, priorityTrack: Bool = false) async -> TrackAudioAnalysis? {
        let storageKey = effectiveKey ?? trackId
        let (shouldDefer, isCritical) = await MainActor.run {
            let p = PerformanceCoordinator.shared
            p.analysisV2Diagnostics.requestedCount += 1
            return (p.shouldDeferHeavyAnalysis, p.isAutoMixCriticalWindow)
        }
        if let hit = cached(trackId, effectiveKey: storageKey) {
            if hit.schemaVersion >= 3 || shouldDefer || isCritical {
                return hit
            }
        }
        if let existing = inFlight[storageKey] {
            return await existing.task.value
        }

        if (shouldDefer || isCritical) && !priorityTrack {
            return nil
        }

        if priorityTrack {
            cancelBackgroundAnalysis(except: storageKey)
        }

        let coreRef = self.core
        let task = Task.detached(priority: priorityTrack ? .userInitiated : .utility) { () -> TrackAudioAnalysis? in
            guard !Task.isCancelled else { return nil }
            await self.acquireWorkerSlot(isPriority: priorityTrack)
            defer { Task { await self.releaseWorkerSlot() } }
            guard !Task.isCancelled, let coreRef else { return nil }

            let trackedId = await MainActor.run {
                PerformanceCoordinator.shared.beginTrackedTask(
                    category: "TrackAnalyzer",
                    reason: priorityTrack ? "current_or_automix" : "preload_next"
                )
            }
            let result = Self.runStreamingAnalysis(core: coreRef, trackId: storageKey, url: fileURL, isPriority: priorityTrack)
            await MainActor.run {
                PerformanceCoordinator.shared.endTrackedTask(
                    trackedId,
                    status: Task.isCancelled ? "cancelled" : (result != nil ? "completed" : "failed"),
                    cancelReason: Task.isCancelled ? "preempted_or_track_changed" : nil
                )
            }
            return result
        }

        inFlight[storageKey] = (priorityTrack, task)
        let pendingNow = inFlight.count
        await MainActor.run {
            PerformanceCoordinator.shared.analysisV2Diagnostics.pendingCount = pendingNow
        }
        let result = await task.value
        inFlight[storageKey] = nil
        let pendingAfter = inFlight.count
        let wasCancelled = task.isCancelled

        if let result {
            insertRam(result, storageKey: storageKey)
            recordAnalyzedId(trackId)
            await MainActor.run {
                PerformanceCoordinator.shared.analysisV2Diagnostics.completedCount += 1
                PerformanceCoordinator.shared.analysisV2Diagnostics.pendingCount = pendingAfter
            }
        } else {
            await MainActor.run {
                PerformanceCoordinator.shared.analysisV2Diagnostics.pendingCount = pendingAfter
                if !wasCancelled {
                    PerformanceCoordinator.shared.analysisV2Diagnostics.failedCount += 1
                    PerformanceCoordinator.shared.analysisV2Diagnostics.lastFailureReason = "analysis_unavailable(\(storageKey))"
                }
            }
        }
        return result
    }

    private func acquireWorkerSlot(isPriority: Bool) async {
        let maxConcurrent = await MainActor.run {
            let perf = PerformanceCoordinator.shared
            if ProcessInfo.processInfo.physicalMemory <= 4_500_000_000
                || perf.isClassicRecommendedDevice
                || perf.profile != .normal
                || perf.isLowPowerMode {
                return 1
            }
            return 2
        }
        if activeWorkers < maxConcurrent {
            activeWorkers += 1
            return
        }
        let waiterId = UUID()
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            if isPriority {
                waiters.insert((waiterId, true, cont), at: 0)
            } else {
                waiters.append((waiterId, false, cont))
            }
        }
        activeWorkers += 1
    }

    private func releaseWorkerSlot() {
        activeWorkers = max(0, activeWorkers - 1)
        if !waiters.isEmpty {
            let next = waiters.removeFirst()
            next.continuation.resume()
        }
    }

    private func touchRam(_ trackId: String) {
        if let idx = ramOrder.firstIndex(of: trackId) {
            ramOrder.remove(at: idx)
        }
        ramOrder.append(trackId)
    }

    private func insertRam(_ analysis: TrackAudioAnalysis, storageKey: String? = nil) {
        let key = storageKey ?? analysis.trackId
        if ramCache[key] == nil {
            while ramOrder.count >= maxRamEntries {
                let oldest = ramOrder.removeFirst()
                ramCache.removeValue(forKey: oldest)
            }
        }
        ramCache[key] = analysis
        touchRam(key)
    }

    /// Streams decoded Float32 PCM in bounded 16,384-frame buffers through AVAudioFile into Rust Core.
    /// Never holds an entire decoded FLAC/AAC file in memory.
    private static func runStreamingAnalysis(
        core: FlowlyCore,
        trackId: String,
        url: URL,
        isPriority: Bool
    ) -> TrackAudioAnalysis? {
        guard !Task.isCancelled,
              let file = try? AVAudioFile(forReading: url) else {
            return nil
        }

        let format = file.processingFormat
        let sampleRate = format.sampleRate
        let channels = UInt16(min(max(format.channelCount, 1), 2))
        let totalFrames = file.length
        guard sampleRate > 0, totalFrames > 0 else { return nil }

        let durationSec = Double(totalFrames) / sampleRate
        let session = core.beginAudioAnalysis(
            trackId: trackId,
            sampleRateHz: UInt32(sampleRate.rounded()),
            channels: channels,
            durationSec: durationSec
        )

        let chunkCapacity: AVAudioFrameCount = 65_536
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: chunkCapacity) else {
            session.cancel()
            return nil
        }

        file.framePosition = 0
        var chunkIndex = 0
        while file.framePosition < totalFrames {
            if Task.isCancelled {
                session.cancel()
                return nil
            }
            buffer.frameLength = 0
            do {
                try file.read(into: buffer, frameCount: chunkCapacity)
            } catch {
                break
            }
            let framesRead = Int(buffer.frameLength)
            if framesRead == 0 { break }

            if let channelData = buffer.floatChannelData {
                let left = Array(UnsafeBufferPointer(start: channelData[0], count: framesRead))
                let right: [Float]? = format.channelCount >= 2
                    ? Array(UnsafeBufferPointer(start: channelData[1], count: framesRead))
                    : nil
                session.pushPlanarF32(left: left, right: right)
            }
            chunkIndex += 1
            if !isPriority && chunkIndex % 4 == 0 {
                Thread.sleep(forTimeInterval: 0.004)
            } else if isPriority && chunkIndex % 8 == 0 {
                Thread.sleep(forTimeInterval: 0.001)
            }
        }

        if Task.isCancelled {
            session.cancel()
            return nil
        }

        guard let ffiResult = session.finish() else {
            return nil
        }
        return TrackAudioAnalysis(ffi: ffiResult)
    }
}
