import Foundation
import AVFoundation
import Accelerate

struct TrackAudioAnalysis: Codable, Sendable {
    let trackId: String
    let bpm: Double
    let headCueSec: Double
    let headVocal: Double
    let tailVocal: Double
    let headPeaks: [Float]
    let tailPeaks: [Float]
}

actor TrackAnalyzer {
    static let shared = TrackAnalyzer()

    private var cache: [String: TrackAudioAnalysis] = [:]
    private var inFlight: [String: Task<TrackAudioAnalysis?, Never>] = [:]

    func cached(_ trackId: String) -> TrackAudioAnalysis? {
        cache[trackId]
    }

    func isAnalyzing(_ trackId: String) -> Bool {
        inFlight[trackId] != nil
    }

    func analyze(trackId: String, fileURL: URL) async -> TrackAudioAnalysis? {
        if let hit = cache[trackId] {
            return hit
        }
        if let existing = inFlight[trackId] {
            return await existing.value
        }

        let task = Task.detached(priority: .utility) { () -> TrackAudioAnalysis? in
            guard !Task.isCancelled else { return nil }
            await MainActor.run { PerformanceCoordinator.shared.beginTrackedTask() }
            defer { Task { @MainActor in PerformanceCoordinator.shared.endTrackedTask() } }
            return Self.runAnalysis(trackId: trackId, url: fileURL)
        }
        inFlight[trackId] = task
        let result = await task.value
        inFlight[trackId] = nil

        if let result {
            if cache.count > 200, let firstKey = cache.keys.first {
                cache.removeValue(forKey: firstKey)
            }
            cache[trackId] = result
        }
        return result
    }

    private static func runAnalysis(trackId: String, url: URL) -> TrackAudioAnalysis? {
        guard !Task.isCancelled,
              let file = try? AVAudioFile(forReading: url) else { return nil }
        let format = file.processingFormat
        let sampleRate = format.sampleRate
        let totalFrames = file.length
        guard sampleRate > 0, totalFrames > AVAudioFramePosition(sampleRate * 8) else { return nil }

        let windowSec = 24.0
        let windowFrames = AVAudioFrameCount(min(AVAudioFramePosition(sampleRate * windowSec), totalFrames))

        // 1. Read head segment
        file.framePosition = 0
        guard let headBuf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: windowFrames),
              (try? file.read(into: headBuf, frameCount: windowFrames)) != nil else {
            return nil
        }

        let headMono = extractMono(headBuf)
        guard !Task.isCancelled else { return nil }
        let headCueSec = estimateHeadCueSec(mono: headMono, sampleRate: sampleRate)
        let bpm = estimateBpm(mono: headMono, sampleRate: sampleRate)
        guard !Task.isCancelled else { return nil }
        let headVocal = estimateVocalRatio(mono: headMono, sampleRate: sampleRate)
        let headPeaks = extractWaveformPeaks(mono: headMono, bins: 80)

        // 2. Read tail segment
        guard !Task.isCancelled else { return nil }
        let tailStart = max(totalFrames - AVAudioFramePosition(windowFrames), 0)
        file.framePosition = tailStart
        var tailVocal = 0.4
        var tailPeaks = [Float](repeating: 0.35, count: 80)
        if let tailBuf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: windowFrames),
           (try? file.read(into: tailBuf, frameCount: windowFrames)) != nil {
            let tailMono = extractMono(tailBuf)
            tailVocal = estimateVocalRatio(mono: tailMono, sampleRate: sampleRate)
            tailPeaks = extractWaveformPeaks(mono: tailMono, bins: 80)
        }

        return TrackAudioAnalysis(
            trackId: trackId,
            bpm: bpm,
            headCueSec: headCueSec,
            headVocal: headVocal,
            tailVocal: tailVocal,
            headPeaks: headPeaks,
            tailPeaks: tailPeaks
        )
    }

    private static func extractWaveformPeaks(mono: [Float], bins: Int) -> [Float] {
        guard !mono.isEmpty, bins > 0 else { return [Float](repeating: 0.3, count: bins) }
        let chunk = max(mono.count / bins, 1)
        var peaks: [Float] = []
        peaks.reserveCapacity(bins)
        var maxPeak: Float = 0.001
        for i in 0..<bins {
            let start = i * chunk
            if start >= mono.count {
                peaks.append(0.1)
                continue
            }
            let end = min(start + chunk, mono.count)
            var rms: Float = 0
            mono.withUnsafeBufferPointer { ptr in
                if let base = ptr.baseAddress {
                    vDSP_rmsqv(base + start, 1, &rms, vDSP_Length(end - start))
                }
            }
            if rms > maxPeak { maxPeak = rms }
            peaks.append(rms)
        }
        return peaks.map { min(max($0 / maxPeak, 0.08), 1.0) }
    }

    private static func extractMono(_ buffer: AVAudioPCMBuffer) -> [Float] {
        let count = Int(buffer.frameLength)
        guard count > 0, let channels = buffer.floatChannelData else { return [] }
        let chCount = Int(buffer.format.channelCount)
        if chCount == 1 {
            return Array(UnsafeBufferPointer(start: channels[0], count: count))
        }
        var mono = [Float](repeating: 0, count: count)
        vDSP_vadd(channels[0], 1, channels[1], 1, &mono, 1, vDSP_Length(count))
        var half: Float = 0.5
        vDSP_vsmul(mono, 1, &half, &mono, 1, vDSP_Length(count))
        return mono
    }

    private static func estimateHeadCueSec(mono: [Float], sampleRate: Double) -> Double {
        let hop = max(Int(sampleRate * 0.05), 256)
        let threshold: Float = 0.022 // ~ -33 dBFS
        let maxSkip = Int(sampleRate * 8.0)
        var idx = 0
        while idx + hop < min(mono.count, maxSkip) {
            var rms: Float = 0
            mono.withUnsafeBufferPointer { ptr in
                if let base = ptr.baseAddress {
                    vDSP_rmsqv(base.advanced(by: idx), 1, &rms, vDSP_Length(hop))
                }
            }
            if rms >= threshold {
                return max(Double(idx) / sampleRate - 0.1, 0)
            }
            idx += hop
        }
        return 0
    }

    private static func estimateBpm(mono: [Float], sampleRate: Double) -> Double {
        let hop = max(Int(sampleRate * 0.01), 256) // 10 ms frames
        let frameCount = mono.count / hop
        guard frameCount > 200 else { return 120 }

        var energies = [Float](repeating: 0, count: frameCount)
        mono.withUnsafeBufferPointer { ptr in
            guard let base = ptr.baseAddress else { return }
            for i in 0..<frameCount {
                var rms: Float = 0
                vDSP_rmsqv(base.advanced(by: i * hop), 1, &rms, vDSP_Length(hop))
                energies[i] = rms
            }
        }

        // Onset flux (positive energy delta)
        var flux = [Float](repeating: 0, count: frameCount)
        for i in 1..<frameCount {
            flux[i] = max(energies[i] - energies[i - 1], 0)
        }

        let framesPerSec = sampleRate / Double(hop)
        let minLag = max(Int(framesPerSec * 60.0 / 175.0), 1)
        let maxLag = min(Int(framesPerSec * 60.0 / 70.0), frameCount / 2)
        guard minLag < maxLag else { return 120 }

        var bestLag = minLag
        var bestScore: Float = -1

        for lag in minLag...maxLag {
            var score: Float = 0
            let len = vDSP_Length(frameCount - lag)
            flux.withUnsafeBufferPointer { ptr in
                guard let base = ptr.baseAddress else { return }
                vDSP_dotpr(base, 1, base.advanced(by: lag), 1, &score, len)
            }
            if score > bestScore {
                bestScore = score
                bestLag = lag
            }
        }

        var bpm = 60.0 * framesPerSec / Double(bestLag)
        while bpm < 75 { bpm *= 2 }
        while bpm > 170 { bpm /= 2 }
        return (bpm * 10).rounded() / 10
    }

    private static func estimateVocalRatio(mono: [Float], sampleRate: Double) -> Double {
        guard mono.count > 2048 else { return 0.3 }
        // Simple 1-pole high-pass (~300 Hz) and low-pass (~3400 Hz) energy ratio
        let rcHigh = 1.0 / (2.0 * .pi * 300.0)
        let dt = 1.0 / sampleRate
        let alphaHigh = Float(rcHigh / (rcHigh + dt))
        let rcLow = 1.0 / (2.0 * .pi * 3400.0)
        let alphaLow = Float(dt / (rcLow + dt))

        var prevIn: Float = 0
        var prevHp: Float = 0
        var prevLp: Float = 0
        var totalSq: Double = 0
        var vocalSq: Double = 0

        let step = 4
        var i = 0
        while i < mono.count {
            let x = mono[i]
            let hp = alphaHigh * (prevHp + x - prevIn)
            let bp = prevLp + alphaLow * (hp - prevLp)
            prevIn = x
            prevHp = hp
            prevLp = bp
            totalSq += Double(x * x)
            vocalSq += Double(bp * bp)
            i += step
        }

        guard totalSq > 1e-6 else { return 0.1 }
        return min(max(vocalSq / totalSq, 0), 1)
    }
}
