import Foundation

@main
struct AutoMixTransitionCoordinatorTests {
    static func assertTrue(_ cond: Bool, _ msg: String, file: String = #file, line: Int = #line) {
        if !cond {
            fputs("FAIL [\(file):\(line)]: \(msg)\n", stderr)
            exit(1)
        }
    }

    static func assertEqual<T: Equatable>(_ a: T, _ b: T, _ msg: String, file: String = #file, line: Int = #line) {
        if a != b {
            fputs("FAIL [\(file):\(line)]: \(msg) (got \(a), expected \(b))\n", stderr)
            exit(1)
        }
    }
    static func main() {
        testApproachingEndDoesNotCancelOrDuplicateWhilePreparing()
        testStaleGenerationAndTransitionIdCallbacksAreIgnored()
        testDeadlineExpirationTransitionsToSingleFallback()
        testUnifiedLifecycleHappyPathAndCancelReason()
        testPreparationFailureFarFromEndDoesNotTriggerImmediateEarlyCrossfade()
        testSeekBeforePlannedTransitionPreservesExistingPlan()
        print("AutoMixTransitionCoordinatorTests: 6/6 passed")
    }

    // 1. Regression test for the exact race:
    //    prepareAndScheduleAutoMixV2 starts (.preparing) while AudioEngineManager
    //    is still .idle, then onApproachingEnd fires before async load finishes.
    static func testApproachingEndDoesNotCancelOrDuplicateWhilePreparing() {
        let coord = AutoMixTransitionCoordinator()
        let tid = UUID()

        let started = coord.beginPreparation(
            transitionId: tid,
            trackLoadGeneration: 10,
            fromTrackId: "trackA",
            toTrackId: "trackB",
            deadlineSec: 5.0
        )
        assertTrue(started, "Preparation should start from idle")
        assertEqual(coord.phase, .preparing, "Phase should be .preparing")

        // onApproachingEnd fires while preparation is still in flight
        let actionWhilePreparing = coord.handleApproachingEnd(
            trackLoadGeneration: 10,
            fromTrackId: "trackA",
            autoMixV2Enabled: true,
            elapsedSincePrepStartSec: 1.5
        )
        assertEqual(actionWhilePreparing, .waitForActivePreparation, "Must NOT trigger playNext or cancel while preparing within deadline")
        assertEqual(coord.phase, .preparing, "Phase must remain .preparing")
        assertEqual(coord.duplicateLoadPreventedCount, 1, "Duplicate load prevention counter should increment")
    }

    // 2. Stale async callbacks from an older trackLoadGeneration or transitionId must be ignored.
    static func testStaleGenerationAndTransitionIdCallbacksAreIgnored() {
        let coord = AutoMixTransitionCoordinator()
        let tid1 = UUID()
        let tid2 = UUID()

        assertTrue(coord.beginPreparation(transitionId: tid1, trackLoadGeneration: 1, fromTrackId: "A", toTrackId: "B", deadlineSec: 5.0), "Start tid1")
        coord.resetForTrackSwitch(newTrackLoadGeneration: 2, reason: "manual_skip")
        assertEqual(coord.phase, .cancelled, "Should be cancelled on track switch")
        assertEqual(coord.lastCancelReason, "manual_skip", "Cancel reason should be recorded")

        // Stale completion from tid1 / gen 1
        let acceptedStaleGen = coord.markReady(transitionId: tid1, trackLoadGeneration: 1, waitMs: 250.0)
        assertTrue(!acceptedStaleGen, "Stale generation callback must be rejected")

        // New prep tid2 / gen 2
        assertTrue(coord.beginPreparation(transitionId: tid2, trackLoadGeneration: 2, fromTrackId: "C", toTrackId: "D", deadlineSec: 5.0), "Start tid2")
        let acceptedStaleTid = coord.markScheduled(transitionId: tid1, trackLoadGeneration: 2)
        assertTrue(!acceptedStaleTid, "Stale transitionId callback must be rejected")
        assertEqual(coord.phase, .preparing, "Active tid2 must remain .preparing")
    }

    // 3. Bounded wait: if incoming deck is still not ready past deadline, trigger fallback ONCE.
    static func testDeadlineExpirationTransitionsToSingleFallback() {
        let coord = AutoMixTransitionCoordinator()
        let tid = UUID()

        assertTrue(coord.beginPreparation(transitionId: tid, trackLoadGeneration: 5, fromTrackId: "A", toTrackId: "B", deadlineSec: 4.0), "Start prep")
        let actionAfterDeadline = coord.handleApproachingEnd(
            trackLoadGeneration: 5,
            fromTrackId: "A",
            autoMixV2Enabled: true,
            elapsedSincePrepStartSec: 4.5
        )
        assertEqual(actionAfterDeadline, .triggerFallback(reason: "prep_deadline_exceeded"), "Should fallback once after deadline")
        assertEqual(coord.phase, .fallback, "Phase should move to .fallback")

        // Second approachingEnd call must NOT trigger fallback twice
        let secondAction = coord.handleApproachingEnd(
            trackLoadGeneration: 5,
            fromTrackId: "A",
            autoMixV2Enabled: true,
            elapsedSincePrepStartSec: 4.8
        )
        assertEqual(secondAction, .ignore, "Must not trigger fallback twice")
    }

    // 4. Unified lifecycle: preparing -> ready -> scheduled -> mixing -> completed
    static func testUnifiedLifecycleHappyPathAndCancelReason() {
        let coord = AutoMixTransitionCoordinator()
        let tid = UUID()

        assertTrue(coord.beginPreparation(transitionId: tid, trackLoadGeneration: 7, fromTrackId: "A", toTrackId: "B", deadlineSec: 6.0), "begin")
        assertTrue(coord.markReady(transitionId: tid, trackLoadGeneration: 7, waitMs: 120.0), "ready")
        assertEqual(coord.phase, .ready, "ready")
        assertTrue(coord.markScheduled(transitionId: tid, trackLoadGeneration: 7), "scheduled")
        assertEqual(coord.phase, .scheduled, "scheduled")
        assertTrue(coord.markMixing(transitionId: tid, trackLoadGeneration: 7), "mixing")
        assertEqual(coord.phase, .mixing, "mixing")
        assertTrue(coord.markCompleted(transitionId: tid, trackLoadGeneration: 7), "completed")
        assertEqual(coord.phase, .completed, "completed")
        assertEqual(coord.lastPrepWaitMs, 120.0, "prepWaitMs recorded")
    }

    // 5. Regression: failing to schedule AutoMix early in track (e.g. prep triggered far from end)
    //    must NEVER trigger an immediate crossfade at livePos + 0.08s.
    static func testPreparationFailureFarFromEndDoesNotTriggerImmediateEarlyCrossfade() {
        assertTrue(
            !AutoMixTransitionCoordinator.shouldAllowImmediateRecovery(
                livePos: 8.0,
                fromDur: 200.0,
                plannedOutStartSec: 120.0,
                crossfadeLeadSec: 10.0
            ),
            "Must NOT allow immediate crossfade at 8s into a 200s track"
        )
        assertTrue(
            AutoMixTransitionCoordinator.shouldAllowImmediateRecovery(
                livePos: 119.5,
                fromDur: 200.0,
                plannedOutStartSec: 120.0,
                crossfadeLeadSec: 10.0
            ),
            "Should allow immediate recovery when actually at plannedOutStartSec"
        )
        assertTrue(
            AutoMixTransitionCoordinator.shouldAllowImmediateRecovery(
                livePos: 193.0,
                fromDur: 200.0,
                plannedOutStartSec: 195.0,
                crossfadeLeadSec: 10.0
            ),
            "Should allow immediate recovery when within crossfadeLeadSec of track end"
        )
    }

    // 6. Seek before planned transition point must preserve existing valid plan;
    //    seek past it or during active transition must replan.
    static func testSeekBeforePlannedTransitionPreservesExistingPlan() {
        assertTrue(
            !AutoMixTransitionCoordinator.shouldReplanAfterSeek(
                seekToSec: 45.0,
                existingCueOutStartSec: 145.0,
                existingIncomingTrackId: "B",
                nextTrackId: "B",
                isCurrentlyMixing: false
            ),
            "Seek to 45s with planned/scheduled transition at 145s MUST preserve existing cue"
        )
        assertTrue(
            AutoMixTransitionCoordinator.shouldReplanAfterSeek(
                seekToSec: 150.0,
                existingCueOutStartSec: 145.0,
                existingIncomingTrackId: "B",
                nextTrackId: "B",
                isCurrentlyMixing: false
            ),
            "Seek past 145s MUST replan"
        )
        assertTrue(
            AutoMixTransitionCoordinator.shouldReplanAfterSeek(
                seekToSec: 30.0,
                existingCueOutStartSec: 145.0,
                existingIncomingTrackId: "B",
                nextTrackId: "B",
                isCurrentlyMixing: true
            ),
            "Seek during active .mixing transition MUST replan"
        )
        assertTrue(
            AutoMixTransitionCoordinator.shouldReplanAfterSeek(
                seekToSec: 30.0,
                existingCueOutStartSec: 145.0,
                existingIncomingTrackId: "B",
                nextTrackId: "C",
                isCurrentlyMixing: false
            ),
            "Seek when next track changed MUST replan"
        )
    }
}
