import Foundation
import SwiftUI

enum TransitionPreset: String, Codable, CaseIterable, Identifiable {
    case auto = "Auto"
    case fade = "Fade"
    case rise = "Rise"
    case blend = "Blend"
    case bassSwap = "Bass Swap"
    case bassCut = "Bass Cut"
    case filterCut = "Filter Cut"
    case muffle = "Muffle"
    case vinylBrake = "Vinyl Brake"
    case tapeWhoosh = "Tape Whoosh"
    case cleanWhip = "Clean Whip"
    case echoTail = "Echo Tail"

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
    var fromEntryId: String?
    var toEntryId: String?
    var bars: Int
    var durationOverrideSec: Double?
    var outShiftSec: Double
    var inShiftSec: Double
    var preset: TransitionPreset
    var volumeCurve: TransitionVolumeCurve
    var eqMode: TransitionEqMode
    var effectMode: TransitionEffectMode
    var bpmMode: TransitionBpmMode?
    var isManualOverride: Bool?
    /// Reserved hook for future Neural Stem Mixing without breaking persisted Codable rules.
    var stemMixMode: String?

    var effectiveBpmMode: TransitionBpmMode {
        bpmMode ?? .auto
    }

    static func makeId(
        contextId: String,
        from: String,
        to: String,
        fromEntryId: String? = nil,
        toEntryId: String? = nil
    ) -> String {
        if let f = fromEntryId, !f.isEmpty, let t = toEntryId, !t.isEmpty {
            return "\(contextId):entry:\(f)->\(t)"
        }
        return "\(contextId):\(from)->\(to)"
    }

    func durationSec(bpm: Double) -> Double {
        if let durationOverrideSec {
            return min(max(durationOverrideSec, 1.5), 16.0)
        }
        let safeBpm = min(max(bpm, 60), 190)
        let sec = Double(bars) * 4.0 * (60.0 / safeBpm)
        return min(max(sec, 1.5), 16.0)
    }

    static func defaultRule(
        contextId: String,
        from: String,
        to: String,
        fromEntryId: String? = nil,
        toEntryId: String? = nil
    ) -> TransitionRule {
        TransitionRule(
            id: makeId(
                contextId: contextId,
                from: from,
                to: to,
                fromEntryId: fromEntryId,
                toEntryId: toEntryId
            ),
            contextId: contextId,
            fromTrackId: from,
            toTrackId: to,
            fromEntryId: fromEntryId,
            toEntryId: toEntryId,
            bars: 4,
            durationOverrideSec: nil,
            outShiftSec: 0,
            inShiftSec: 0,
            preset: .auto,
            volumeCurve: .smooth,
            eqMode: .centerBassSwap,
            effectMode: .none,
            bpmMode: .auto,
            isManualOverride: false,
            stemMixMode: nil
        )
    }

    static func computeBeatmatchRatio(fromBpm: Double, toBpm: Double) -> Float {
        guard fromBpm > 30, toBpm > 30 else { return 1.0 }
        var ratio = fromBpm / toBpm
        if ratio < 0.65 { ratio *= 2.0 }
        if ratio > 1.45 { ratio *= 0.5 }
        return Float(min(max(ratio, 0.92), 1.08))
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
        case .bassSwap:
            volumeCurve = .overlap
            eqMode = .centerBassSwap
            effectMode = .none
        case .bassCut:
            volumeCurve = .smooth
            eqMode = .earlyBassSwap
            effectMode = .highPass
        case .filterCut:
            volumeCurve = .fade
            eqMode = .lateBassSwap
            effectMode = .lowPass
        case .muffle:
            volumeCurve = .smooth
            eqMode = .none
            effectMode = .lowPass
        case .vinylBrake:
            volumeCurve = .fade
            eqMode = .none
            effectMode = .lowPass
        case .tapeWhoosh:
            volumeCurve = .fade
            eqMode = .none
            effectMode = .highPass
        case .cleanWhip:
            volumeCurve = .fade
            eqMode = .none
            effectMode = .none
        case .echoTail:
            volumeCurve = .fade
            eqMode = .none
            effectMode = .lowPass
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

    func rule(
        contextId: String,
        from: String,
        to: String,
        fromEntryId: String? = nil,
        toEntryId: String? = nil
    ) -> TransitionRule? {
        if let fromEntryId, let toEntryId {
            let entryKey = TransitionRule.makeId(
                contextId: contextId,
                from: from,
                to: to,
                fromEntryId: fromEntryId,
                toEntryId: toEntryId
            )
            if let hit = rules[entryKey] {
                return hit
            }
        }
        return rules[TransitionRule.makeId(contextId: contextId, from: from, to: to)]
    }

    func save(_ rule: TransitionRule) {
        rules[rule.id] = rule
        if let data = try? JSONEncoder().encode(rules) {
            UserDefaults.standard.set(data, forKey: rulesKey)
        }
    }

    func remove(
        contextId: String,
        from: String,
        to: String,
        fromEntryId: String? = nil,
        toEntryId: String? = nil
    ) {
        if let fromEntryId, let toEntryId {
            rules.removeValue(
                forKey: TransitionRule.makeId(
                    contextId: contextId,
                    from: from,
                    to: to,
                    fromEntryId: fromEntryId,
                    toEntryId: toEntryId
                )
            )
        }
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

    func savedMixEntryOrder(playlistId: String) -> [String]? {
        UserDefaults.standard.stringArray(forKey: "flowly_playlist_mix_order_\(playlistId)")
    }

    func saveMixEntryOrder(_ entryIds: [String], playlistId: String) {
        UserDefaults.standard.set(entryIds, forKey: "flowly_playlist_mix_order_\(playlistId)")
    }

    func clearMixEntryOrder(playlistId: String) {
        UserDefaults.standard.removeObject(forKey: "flowly_playlist_mix_order_\(playlistId)")
    }
}
