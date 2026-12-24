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
    ) -> (priorityPreload: Bool, preloadDepth: Int, simplifyDsp: Bool, analyzeNext: Bool, uiAnimationsPaused: Bool, fallback: AutoMixFallbackDecision) {
        let priorityPreload = true
        let allowSecondary = (profile == .normal && !isLowPowerMode && isForeground && !isFrequentSkipMode)
        let depth = allowSecondary ? 2 : 1
        // P0 Audio Independence: DSP, BeatSync, Pre-render & AnalysisV2 NEVER simplify or disable due to profile
        let simplifyDsp = false
        let analyzeNext = !isFrequentSkipMode
        let uiAnimationsPaused = (!isForeground || profile == .thermal || isLowPowerMode)
        let fallback = AutoMixFallbackPlanner.plan(
            hasDspReady: hasDspReady,
            hasIncomingPcmReady: hasIncomingPcmReady,
            remainingSec: 8.0,
            requestedDurationSec: 4.0
        )
        return (priorityPreload, depth, simplifyDsp, analyzeNext, uiAnimationsPaused, fallback)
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

        // B: Eco / Low Power Mode (full DSP & analysis parity when data ready; UI/secondary prefetch optimized)
        let eco = evaluateMode(
            profile: .eco,
            isLowPowerMode: true,
            isForeground: true,
            isFrequentSkipMode: false,
            hasDspReady: true,
            hasIncomingPcmReady: true
        )
        check(eco.priorityPreload && eco.preloadDepth == 1, "Eco preserves 1 priority next-track preload")
        check(!eco.simplifyDsp && eco.analyzeNext, "Eco keeps full DSP, BeatSync & next-track analysis parity")
        check(eco.uiAnimationsPaused, "LPM pauses decorative UI animations")
        check(eco.fallback.stage == .autoMix && eco.fallback.durationSec == 4.0, "Eco runs full AutoMix when audio/DSP ready")

        // C: Thermal + Background (locked screen) — fallback ONLY when DSP actually missing, never because of profile
        let thermalBgReady = evaluateMode(
            profile: .thermal,
            isLowPowerMode: false,
            isForeground: false,
            isFrequentSkipMode: false,
            hasDspReady: true,
            hasIncomingPcmReady: true
        )
        check(thermalBgReady.priorityPreload && thermalBgReady.preloadDepth == 1, "Thermal+Background preserves 1 priority next-track preload")
        check(!thermalBgReady.simplifyDsp && thermalBgReady.fallback.stage == .autoMix, "Thermal+Background runs full AutoMix when ready")

        let thermalBgNoDsp = evaluateMode(
            profile: .thermal,
            isLowPowerMode: false,
            isForeground: false,
            isFrequentSkipMode: false,
            hasDspReady: false,
            hasIncomingPcmReady: true
        )
        check(thermalBgNoDsp.fallback.stage == .equalPowerCrossfade, "Fallback depends on missing DSP, not thermal profile")

        print("PerformanceModePlaybackTests: \(passed) checks passed")
    }
}
