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
            TrackPhraseInfo(startSec: $0.startSec, endSec: $0.endSec, energy: $0.energy, label: $0.label)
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

    func cached(_ trackId: String) -> TrackAudioAnalysis? {
        if let hit = ramCache[trackId] {
            touchRam(trackId)
            recordAnalyzedId(trackId)
            return hit
        }
        if let ffi = core?.getCachedAudioAnalysis(trackId: trackId) {
            let mapped = TrackAudioAnalysis(ffi: ffi)
            insertRam(mapped)
            recordAnalyzedId(trackId)
            return mapped
        }
        return nil
    }

    func isAnalyzing(_ trackId: String) -> Bool {
        inFlight[trackId] != nil
    }

    func cancelBackgroundAnalysis(except priorityTrackId: String? = nil) {
        for (tid, entry) in inFlight where !entry.isPriority && tid != priorityTrackId {
            entry.task.cancel()
            core?.cancelAudioAnalysis(trackId: tid)
        }
    }

    func analyze(trackId: String, fileURL: URL, priorityTrack: Bool = false) async -> TrackAudioAnalysis? {
        let (shouldDefer, isCritical) = await MainActor.run {
            let p = PerformanceCoordinator.shared
            return (p.shouldDeferHeavyAnalysis, p.isAutoMixCriticalWindow)
        }
        if let hit = cached(trackId) {
            if hit.schemaVersion >= 3 || shouldDefer || isCritical {
                return hit
            }
        }
        if let existing = inFlight[trackId] {
            return await existing.task.value
        }

        if (shouldDefer || isCritical) && !priorityTrack {
            return nil
        }

        if priorityTrack {
            cancelBackgroundAnalysis(except: trackId)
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
            let result = Self.runStreamingAnalysis(core: coreRef, trackId: trackId, url: fileURL, isPriority: priorityTrack)
            await MainActor.run {
                PerformanceCoordinator.shared.endTrackedTask(
                    trackedId,
                    status: Task.isCancelled ? "cancelled" : (result != nil ? "completed" : "failed"),
                    cancelReason: Task.isCancelled ? "preempted_or_track_changed" : nil
                )
            }
            return result
        }

        inFlight[trackId] = (priorityTrack, task)
        let result = await task.value
        inFlight[trackId] = nil

        if let result {
            insertRam(result)
            recordAnalyzedId(trackId)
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

    private func insertRam(_ analysis: TrackAudioAnalysis) {
        if ramCache[analysis.trackId] == nil {
            while ramOrder.count >= maxRamEntries {
                let oldest = ramOrder.removeFirst()
                ramCache.removeValue(forKey: oldest)
            }
        }
        ramCache[analysis.trackId] = analysis
        touchRam(analysis.trackId)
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
            if !isPriority && chunkIndex % 8 == 0 {
                Thread.sleep(forTimeInterval: 0.002)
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
