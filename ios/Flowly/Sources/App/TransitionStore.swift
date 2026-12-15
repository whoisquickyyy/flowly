import Foundation
import SwiftUI

enum TransitionPreset: String, Codable, CaseIterable, Identifiable {
    case auto = "Auto"
    case fade = "Fade"
    case rise = "Rise"
    case blend = "Blend"

    var id: String { rawValue }
}

enum TransitionVolumeCurve: String, Codable, CaseIterable, Identifiable {
    case overlap = "Нахлёст"
    case smooth = "Плавный"
    case fade = "Затухание"

    var id: String { rawValue }
}

enum TransitionEqMode: String, Codable, CaseIterable, Identifiable {
    case centerBassSwap = "Бас-свап"
    case earlyBassSwap = "Ранний бас"
    case lateBassSwap = "Поздний бас"
    case none = "Выкл"

    var id: String { rawValue }
}

enum TransitionEffectMode: String, Codable, CaseIterable, Identifiable {
    case none = "Выкл"
    case lowPass = "Low-pass"
    case highPass = "High-pass"

    var id: String { rawValue }
}

enum TransitionBpmMode: String, Codable, CaseIterable, Identifiable {
    case auto = "Авто BPM"
    case ramp = "Tempo-Ramp"
    case off = "Выкл"

    var id: String { rawValue }
}

struct TransitionRule: Codable, Equatable, Identifiable {
    let id: String
    let contextId: String
    let fromTrackId: String
    let toTrackId: String
    var bars: Int
    var outShiftSec: Double
    var inShiftSec: Double
    var preset: TransitionPreset
    var volumeCurve: TransitionVolumeCurve
    var eqMode: TransitionEqMode
    var effectMode: TransitionEffectMode
    var bpmMode: TransitionBpmMode?

    var effectiveBpmMode: TransitionBpmMode {
        bpmMode ?? .auto
    }

    static func makeId(contextId: String, from: String, to: String) -> String {
        "\(contextId):\(from)->\(to)"
    }

    func durationSec(bpm: Double) -> Double {
        let safeBpm = min(max(bpm, 60), 190)
        let sec = Double(bars) * 4.0 * (60.0 / safeBpm)
        return min(max(sec, 1.5), 16.0)
    }

    static func defaultRule(contextId: String, from: String, to: String) -> TransitionRule {
        TransitionRule(
            id: makeId(contextId: contextId, from: from, to: to),
            contextId: contextId,
            fromTrackId: from,
            toTrackId: to,
            bars: 4,
            outShiftSec: 0,
            inShiftSec: 0,
            preset: .auto,
            volumeCurve: .smooth,
            eqMode: .centerBassSwap,
            effectMode: .none,
            bpmMode: .auto
        )
    }

    static func computeBeatmatchRatio(fromBpm: Double, toBpm: Double) -> Float {
        guard fromBpm > 30, toBpm > 30 else { return 1.0 }
        var ratio = fromBpm / toBpm
        if ratio < 0.65 { ratio *= 2.0 }
        if ratio > 1.45 { ratio *= 0.5 }
        return Float(min(max(ratio, 0.82), 1.22))
    }

    mutating func applyPreset(_ preset: TransitionPreset) {
        self.preset = preset
        switch preset {
        case .auto:
            volumeCurve = .smooth
            eqMode = .centerBassSwap
            effectMode = .none
        case .fade:
            volumeCurve = .fade
            eqMode = .none
            effectMode = .lowPass
        case .rise:
            volumeCurve = .overlap
            eqMode = .earlyBassSwap
            effectMode = .highPass
        case .blend:
            volumeCurve = .overlap
            eqMode = .centerBassSwap
            effectMode = .none
        }
    }
}

@MainActor
@Observable
final class TransitionStore {
    static let shared = TransitionStore()

    private let rulesKey = "flowly_custom_transitions_v1"
    private let mixContextsKey = "flowly_mix_contexts_v1"

    private(set) var rules: [String: TransitionRule] = [:]
    private(set) var mixEnabledContexts: Set<String> = []

    private init() {
        if let data = UserDefaults.standard.data(forKey: rulesKey),
           let decoded = try? JSONDecoder().decode([String: TransitionRule].self, from: data) {
            self.rules = decoded
        }
        if let list = UserDefaults.standard.stringArray(forKey: mixContextsKey) {
            self.mixEnabledContexts = Set(list)
        }
    }

    func rule(contextId: String, from: String, to: String) -> TransitionRule? {
        rules[TransitionRule.makeId(contextId: contextId, from: from, to: to)]
    }

    func save(_ rule: TransitionRule) {
        rules[rule.id] = rule
        if let data = try? JSONEncoder().encode(rules) {
            UserDefaults.standard.set(data, forKey: rulesKey)
        }
    }

    func remove(contextId: String, from: String, to: String) {
        rules.removeValue(forKey: TransitionRule.makeId(contextId: contextId, from: from, to: to))
        if let data = try? JSONEncoder().encode(rules) {
            UserDefaults.standard.set(data, forKey: rulesKey)
        }
    }

    func isMixEnabled(contextId: String) -> Bool {
        mixEnabledContexts.contains(contextId)
    }

    func toggleMix(contextId: String) {
        if mixEnabledContexts.contains(contextId) {
            mixEnabledContexts.remove(contextId)
        } else {
            mixEnabledContexts.insert(contextId)
        }
        UserDefaults.standard.set(Array(mixEnabledContexts), forKey: mixContextsKey)
    }
}
