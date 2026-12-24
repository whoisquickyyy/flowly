import Foundation

enum MixKeyCompatibility: String, Sendable, Equatable {
    case harmonicMatch = "Гармония"
    case energyBoost = "Energy Boost"
    case compatible = "Совместимо"
    case clash = "Конфликт"
    case unknown = "Нет данных"
}

enum MixCompatibilityAnalyzer {
    static func parseCamelot(_ raw: String?) -> (number: Int, letter: Character)? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        guard trimmed.count >= 2, let last = trimmed.last, last == "A" || last == "B" else {
            return nil
        }
        guard let num = Int(trimmed.dropLast()), (1...12).contains(num) else {
            return nil
        }
        return (num, last)
    }

    static func camelotCompatibility(from: String?, to: String?) -> MixKeyCompatibility {
        guard let a = parseCamelot(from), let b = parseCamelot(to) else {
            return .unknown
        }
        if a.number == b.number && a.letter == b.letter {
            return .harmonicMatch
        }
        if a.number == b.number && a.letter != b.letter {
            return .harmonicMatch
        }
        let diff = (b.number - a.number + 12) % 12
        if a.letter == b.letter && (diff == 1 || diff == 11) {
            return .harmonicMatch
        }
        if a.letter == b.letter && (diff == 2 || diff == 7) {
            return .energyBoost
        }
        if diff == 3 || diff == 9 {
            return .compatible
        }
        return .clash
    }

    static func safeBeatmatchRatio(
        fromBpm: Double?,
        toBpm: Double?,
        fromConfidence: Double,
        toConfidence: Double
    ) -> Float {
        guard fromConfidence >= 0.45, toConfidence >= 0.45,
              let b1 = fromBpm, let b2 = toBpm,
              b1 > 30, b2 > 30 else {
            return 1.0
        }
        var ratio = b1 / b2
        if ratio < 0.65 { ratio *= 2.0 }
        if ratio > 1.45 { ratio *= 0.5 }
        guard ratio >= 0.92 && ratio <= 1.08 else {
            return 1.0
        }
        return Float(ratio)
    }
}

enum MixTimelineMath {
    static func snapShiftToNearestBeat(
        proposedShiftSec: Double,
        baseCueSec: Double,
        beatGridSec: [Double],
        maxSnapDistanceSec: Double = 0.25
    ) -> Double {
        guard !beatGridSec.isEmpty else { return proposedShiftSec }
        let targetSec = baseCueSec + proposedShiftSec
        var bestBeat: Double?
        var bestDist = maxSnapDistanceSec
        for beat in beatGridSec {
            let d = abs(beat - targetSec)
            if d < bestDist {
                bestDist = d
                bestBeat = beat
            }
        }
        if let bestBeat {
            return bestBeat - baseCueSec
        }
        return proposedShiftSec
    }
}

/// Bounded LRU cache for downsampled Mix Studio waveform bins.
@MainActor
final class WaveformBinCache {
    static let shared = WaveformBinCache()

    private let maxEntries: Int
    private var storage: [String: [Float]] = [:]
    private var order: [String] = []

    init(maxEntries: Int = 32) {
        self.maxEntries = max(1, maxEntries)
    }

    func bins(forKey key: String, source: [Float], targetCount: Int) -> [Float] {
        guard !source.isEmpty, targetCount > 0 else { return [] }
        let cacheKey = "\(key)#\(source.count)#\(targetCount)"
        if let hit = storage[cacheKey] {
            order.removeAll { $0 == cacheKey }
            order.append(cacheKey)
            return hit
        }

        let computed: [Float]
        if source.count == targetCount {
            computed = source
        } else {
            var out = [Float](repeating: 0, count: targetCount)
            for i in 0..<targetCount {
                let startIdx = (i * source.count) / targetCount
                let endIdx = max(startIdx + 1, ((i + 1) * source.count) / targetCount)
                var peak: Float = 0
                for j in startIdx..<min(endIdx, source.count) {
                    peak = max(peak, source[j])
                }
                out[i] = min(max(peak, 0), 1)
            }
            computed = out
        }

        if storage[cacheKey] == nil && order.count >= maxEntries, let oldest = order.first {
            order.removeFirst()
            storage.removeValue(forKey: oldest)
        }
        storage[cacheKey] = computed
        order.append(cacheKey)
        return computed
    }

    func clear() {
        storage.removeAll()
        order.removeAll()
    }
}

enum AutoMixFallbackStage: String, Sendable, Equatable {
    case autoMix = "AutoMix"
    case equalPowerCrossfade = "EqualPowerCrossfade"
    case gapless = "Gapless"
    case bufferingRecovery = "BufferingRecovery"
}

struct AutoMixFallbackDecision: Sendable, Equatable {
    let stage: AutoMixFallbackStage
    let durationSec: Double
    let fallbackReason: String?
}

enum AutoMixFallbackPlanner {
    static func plan(
        hasDspReady: Bool,
        hasIncomingPcmReady: Bool,
        remainingSec: Double,
        requestedDurationSec: Double
    ) -> AutoMixFallbackDecision {
        if !hasIncomingPcmReady {
            return AutoMixFallbackDecision(
                stage: .bufferingRecovery,
                durationSec: 0,
                fallbackReason: "Incoming PCM not ready"
            )
        }
        if remainingSec < 1.2 {
            return AutoMixFallbackDecision(
                stage: .gapless,
                durationSec: 0,
                fallbackReason: "Insufficient remaining time"
            )
        }
        if !hasDspReady {
            let clamped = min(requestedDurationSec, max(1.5, remainingSec - 0.8))
            return AutoMixFallbackDecision(
                stage: .equalPowerCrossfade,
                durationSec: max(1.0, clamped),
                fallbackReason: "AnalysisV2/DSP not ready, PCM ready"
            )
        }
        let clamped = min(requestedDurationSec, max(1.5, remainingSec - 0.6))
        return AutoMixFallbackDecision(
            stage: .autoMix,
            durationSec: max(1.0, clamped),
            fallbackReason: nil
        )
    }
}
