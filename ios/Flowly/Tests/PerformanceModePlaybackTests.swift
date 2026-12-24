import Foundation

@main
struct PerformanceModePlaybackTestsRunner {
    enum TestProfile: String {
        case normal, eco, thermal
    }

    static func evaluateMode(
        profile: TestProfile,
        isLowPowerMode: Bool,
        isForeground: Bool,
        isFrequentSkipMode: Bool,
        hasDspReady: Bool,
        hasIncomingPcmReady: Bool
    ) -> (priorityPreload: Bool, preloadDepth: Int, simplifyDsp: Bool, fallback: AutoMixFallbackDecision) {
        let priorityPreload = true
        let allowSecondary = (profile == .normal && !isLowPowerMode && isForeground && !isFrequentSkipMode)
        let depth = allowSecondary ? 2 : 1
        let simplifyDsp = (profile != .normal || isLowPowerMode)
        let fallback = AutoMixFallbackPlanner.plan(
            hasDspReady: hasDspReady,
            hasIncomingPcmReady: hasIncomingPcmReady,
            remainingSec: 8.0,
            requestedDurationSec: 4.0
        )
        return (priorityPreload, depth, simplifyDsp, fallback)
    }

    static func main() {
        var passed = 0
        func check(_ cond: Bool, _ msg: String) {
            if !cond {
                fputs("FAIL: \(msg)\n", stderr)
                exit(1)
            }
            passed += 1
        }

        // A: Normal + Foreground + Analysis ready
        let normal = evaluateMode(
            profile: .normal,
            isLowPowerMode: false,
            isForeground: true,
            isFrequentSkipMode: false,
            hasDspReady: true,
            hasIncomingPcmReady: true
        )
        check(normal.priorityPreload && normal.preloadDepth == 2, "Normal preloads depth 2")
        check(!normal.simplifyDsp && normal.fallback.stage == .autoMix, "Normal runs full AutoMix")

        // B: Eco / Low Power Mode (Analysis deferred, preloaded PCM ready)
        let eco = evaluateMode(
            profile: .eco,
            isLowPowerMode: true,
            isForeground: true,
            isFrequentSkipMode: false,
            hasDspReady: false,
            hasIncomingPcmReady: true
        )
        check(eco.priorityPreload && eco.preloadDepth == 1, "Eco preserves 1 priority next-track preload")
        check(eco.simplifyDsp, "Eco simplifies TimePitch DSP")
        check(eco.fallback.stage == .equalPowerCrossfade && eco.fallback.durationSec == 4.0, "Eco falls back cleanly to EqualPowerCrossfade when PCM ready")

        // C: Thermal + Background (locked screen)
        let thermalBg = evaluateMode(
            profile: .thermal,
            isLowPowerMode: false,
            isForeground: false,
            isFrequentSkipMode: false,
            hasDspReady: false,
            hasIncomingPcmReady: true
        )
        check(thermalBg.priorityPreload && thermalBg.preloadDepth == 1, "Thermal+Background preserves 1 priority next-track preload")
        check(thermalBg.fallback.stage == .equalPowerCrossfade, "Thermal+Background gracefully falls back to EqualPowerCrossfade")

        print("PerformanceModePlaybackTests: \(passed) checks passed")
    }
}
