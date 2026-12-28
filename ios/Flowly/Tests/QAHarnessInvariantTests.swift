import Foundation

@main
struct QAHarnessInvariantTests {
    static func assertTrue(_ cond: Bool, _ msg: String, file: String = #file, line: Int = #line) {
        if !cond {
            fputs("FAIL [\(file):\(line)]: \(msg)\n", stderr)
            exit(1)
        }
    }

    static func main() {
        var passed = 0

        // 1. Healthy playback produces zero violations
        let healthy = QARuntimeSnapshot(
            isPlaying: true,
            engineRunning: true,
            activeMixerVolume: 0.92,
            activeEqBypassed: false,
            activeEqLowPassHz: 20_000,
            currentTrackId: "ym:101",
            nowPlayingTrackId: "ym:101",
            nowPlayingIsPlaying: true,
            timeSinceTrackSwitchSec: 1.5,
            mainActorStallMs: 12.0,
            underrunDelta: 0
        )
        assertTrue(QAInvariantChecker.evaluateRuntime(healthy).isEmpty, "Healthy snapshot should have 0 violations")
        passed += 1

        // 2. Silent active mixer triggers P0
        var silent = healthy
        silent.activeMixerVolume = 0.0
        let silentViolations = QAInvariantChecker.evaluateRuntime(silent)
        assertTrue(silentViolations.contains { $0.code == "silent_active_mixer" && $0.severity == .p0 }, "Silent mixer must trigger P0")
        passed += 1

        // 3. Locked 120Hz EQ triggers P0
        var lockedEq = healthy
        lockedEq.activeEqLowPassHz = 120.0
        let eqViolations = QAInvariantChecker.evaluateRuntime(lockedEq)
        assertTrue(eqViolations.contains { $0.code == "eq_lowpass_locked" && $0.severity == .p0 }, "120Hz EQ lock must trigger P0")
        passed += 1

        // 4. NowPlaying desync after settle triggers P1
        var desync = healthy
        desync.nowPlayingIsPlaying = false
        let desyncViolations = QAInvariantChecker.evaluateRuntime(desync)
        assertTrue(desyncViolations.contains { $0.code == "now_playing_state_desync" && $0.severity == .p1 }, "NowPlaying desync must trigger P1")
        passed += 1

        // 5. Premature AutoMix triggers P0
        let premature = QAInvariantChecker.evaluateAutoMixTransition(
            triggerTimeSec: 14.0,
            minListenSec: 34.0,
            trackDurationSec: 193.0,
            userSkipped: false,
            handoffGapMs: 8.0
        )
        assertTrue(premature.contains { $0.code == "automix_premature_exit" && $0.severity == .p0 }, "Premature AutoMix must trigger P0")
        passed += 1

        // 6. Valid AutoMix transition passes
        let validMix = QAInvariantChecker.evaluateAutoMixTransition(
            triggerTimeSec: 155.0,
            minListenSec: 65.0,
            trackDurationSec: 193.0,
            userSkipped: false,
            handoffGapMs: 14.0
        )
        assertTrue(validMix.isEmpty, "Valid AutoMix should have 0 violations")
        passed += 1

        print("QAHarnessInvariantTests: \(passed)/\(passed) passed")
    }
}
