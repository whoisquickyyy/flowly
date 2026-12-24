import Foundation

@main
struct MixStudioTestsRunner {
    static func main() async {
        var passed = 0
        func check(_ cond: Bool, _ msg: String) {
            if !cond {
                fputs("FAIL: \(msg)\n", stderr)
                exit(1)
            }
            passed += 1
        }

        // 1. BPM & Camelot Compatibility + Confidence Gating
        do {
            check(MixCompatibilityAnalyzer.camelotCompatibility(from: "8A", to: "8A") == .harmonicMatch, "same camelot is harmonicMatch")
            check(MixCompatibilityAnalyzer.camelotCompatibility(from: "8A", to: "8B") == .harmonicMatch, "relative major/minor is harmonicMatch")
            check(MixCompatibilityAnalyzer.camelotCompatibility(from: "8A", to: "10A") == .energyBoost, "+2 camelot is energyBoost")
            check(MixCompatibilityAnalyzer.camelotCompatibility(from: "8A", to: "2B") == .clash, "distant camelot is clash")
            check(MixCompatibilityAnalyzer.camelotCompatibility(from: nil, to: "8A") == .unknown, "missing camelot is unknown")

            let lowConfRatio = MixCompatibilityAnalyzer.safeBeatmatchRatio(fromBpm: 120, toBpm: 124, fromConfidence: 0.2, toConfidence: 0.9)
            check(lowConfRatio == 1.0, "low beatGridConfidence disables beatmatch")

            let goodRatio = MixCompatibilityAnalyzer.safeBeatmatchRatio(fromBpm: 124, toBpm: 120, fromConfidence: 0.8, toConfidence: 0.8)
            check(abs(goodRatio - Float(124.0 / 120.0)) < 0.001, "high confidence compatible BPM computes ratio")

            let outOfRange = MixCompatibilityAnalyzer.safeBeatmatchRatio(fromBpm: 140, toBpm: 100, fromConfidence: 0.9, toConfidence: 0.9)
            check(outOfRange == 1.0, "out-of-range BPM (>8%) falls back to 1.0")
        }

        // 2. Snap-to-beat & WaveformBinCache
        do {
            let snapped = MixTimelineMath.snapShiftToNearestBeat(
                proposedShiftSec: 0.08,
                baseCueSec: 180.0,
                beatGridSec: [179.5, 180.0, 180.5]
            )
            check(abs(snapped - 0.0) < 0.001, "snaps cue to nearest beat within 0.25s")

            let bins = await MainActor.run {
                WaveformBinCache.shared.bins(forKey: "t1", source: [0.2, 0.8, 0.4, 0.9], targetCount: 2)
            }
            check(bins == [0.8, 0.9], "downsamples waveform bins by max peak")
            let emptyBins = await MainActor.run {
                WaveformBinCache.shared.bins(forKey: "empty", source: [], targetCount: 32)
            }
            check(emptyBins.isEmpty, "missing waveform returns empty (no fake bars)")
        }

        // 3. Duplicate-safe entryId rules & Reset to AutoMix
        do {
            let id1 = TransitionRule.makeId(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#0", toEntryId: "ym:2#0")
            let id2 = TransitionRule.makeId(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#1", toEntryId: "ym:2#1")
            check(id1 != id2, "duplicate occurrences get distinct entryId rule keys")

            var rule = TransitionRule.defaultRule(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#0", toEntryId: "ym:2#0")
            rule.applyPreset(.bassCut)
            rule.durationOverrideSec = 6.5
            check(rule.durationSec(bpm: 120) == 6.5, "durationOverrideSec overrides bars calculation")

            await MainActor.run {
                TransitionStore.shared.save(rule)
                let loaded = TransitionStore.shared.rule(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#0", toEntryId: "ym:2#0")
                check(loaded?.preset == .bassCut, "saved entryId rule retrieved")
                TransitionStore.shared.remove(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#0", toEntryId: "ym:2#0")
                let afterReset = TransitionStore.shared.rule(contextId: "MyPL", from: "ym:1", to: "ym:2", fromEntryId: "ym:1#0", toEntryId: "ym:2#0")
                check(afterReset == nil, "reset removes saved rule")
            }
        }

        // 4. Graceful Fallback chain: AutoMix -> EqualPowerCrossfade -> Gapless -> BufferingRecovery
        do {
            let d1 = AutoMixFallbackPlanner.plan(hasDspReady: true, hasIncomingPcmReady: true, remainingSec: 12.0, requestedDurationSec: 6.0)
            check(d1.stage == .autoMix && d1.durationSec == 6.0 && d1.fallbackReason == nil, "full ready selects AutoMix")

            let d2 = AutoMixFallbackPlanner.plan(hasDspReady: false, hasIncomingPcmReady: true, remainingSec: 4.0, requestedDurationSec: 8.0)
            check(d2.stage == .equalPowerCrossfade && d2.durationSec == 3.2, "missing DSP with ready PCM selects shortened EqualPowerCrossfade")

            let d3 = AutoMixFallbackPlanner.plan(hasDspReady: true, hasIncomingPcmReady: true, remainingSec: 0.9, requestedDurationSec: 6.0)
            check(d3.stage == .gapless && d3.durationSec == 0, "short remaining time selects Gapless")

            let d4 = AutoMixFallbackPlanner.plan(hasDspReady: true, hasIncomingPcmReady: false, remainingSec: 10.0, requestedDurationSec: 6.0)
            check(d4.stage == .bufferingRecovery && d4.durationSec == 0, "unready PCM selects BufferingRecovery")
        }

        // 5. Phase 18A-C presets: Vinyl Brake, Tape Whoosh, Clean Whip, Echo Tail
        do {
            var r = TransitionRule.defaultRule(contextId: "Mix18", from: "a", to: "b")
            for p in [TransitionPreset.vinylBrake, .tapeWhoosh, .cleanWhip, .echoTail] {
                r.applyPreset(p)
                check(r.preset == p, "applies \(p.rawValue)")
            }
            check(TransitionPreset.allCases.count == 12, "all 12 presets available")
        }

        print("MixStudioTests: \(passed) checks passed")
    }
}
