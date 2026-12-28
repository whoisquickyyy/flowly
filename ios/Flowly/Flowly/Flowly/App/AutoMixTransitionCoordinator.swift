import Foundation

/// Unified lifecycle phase for AutoMix / Crossfade transitions.
/// Owned by `AutoMixTransitionCoordinator` so `PlayerStore` and `AudioEngineManager`
/// never race on `onPrepareAutoMixTransition` vs `onApproachingEnd`.
enum AutoMixLifecyclePhase: String, Equatable {
    case idle
    case preparing
    case ready
    case scheduled
    case mixing
    case completed
    case fallback
    case cancelled
}

enum ApproachingEndAction: Equatable {
    case waitForActivePreparation
    case triggerFallback(reason: String)
    case ignore
}

/// Pure, deterministic coordinator for AutoMix transition preparation, readiness,
/// execution, completion, and cancellation, guarded by `trackLoadGeneration` + `transitionId`.
final class AutoMixTransitionCoordinator {
    private(set) var phase: AutoMixLifecyclePhase = .idle
    private(set) var activeTransitionId: UUID?
    private(set) var activeTrackLoadGeneration: Int = 0
    private(set) var fromTrackId: String?
    private(set) var toTrackId: String?
    private(set) var prepDeadlineSec: Double = 6.0
    private(set) var prepStartedAt: CFAbsoluteTime = 0

    // Diagnostics
    private(set) var lastCancelReason: String?
    private(set) var lastPrepWaitMs: Double = 0
    private(set) var duplicateLoadPreventedCount: Int = 0
    private(set) var staleCallbackIgnoredCount: Int = 0

    @discardableResult
    func beginPreparation(
        transitionId: UUID,
        trackLoadGeneration: Int,
        fromTrackId: String,
        toTrackId: String,
        deadlineSec: Double
    ) -> Bool {
        if phase == .preparing || phase == .ready || phase == .scheduled || phase == .mixing {
            if activeTrackLoadGeneration == trackLoadGeneration && self.fromTrackId == fromTrackId && self.toTrackId == toTrackId {
                duplicateLoadPreventedCount += 1
                return false
            }
        }
        self.activeTransitionId = transitionId
        self.activeTrackLoadGeneration = trackLoadGeneration
        self.fromTrackId = fromTrackId
        self.toTrackId = toTrackId
        self.prepDeadlineSec = max(1.0, deadlineSec)
        self.prepStartedAt = CFAbsoluteTimeGetCurrent()
        self.lastCancelReason = nil
        self.phase = .preparing
        return true
    }

    func isValid(transitionId: UUID, trackLoadGeneration: Int) -> Bool {
        guard activeTransitionId == transitionId,
              activeTrackLoadGeneration == trackLoadGeneration,
              phase != .cancelled,
              phase != .completed else {
            staleCallbackIgnoredCount += 1
            return false
        }
        return true
    }

    @discardableResult
    func markReady(transitionId: UUID, trackLoadGeneration: Int, waitMs: Double) -> Bool {
        guard isValid(transitionId: transitionId, trackLoadGeneration: trackLoadGeneration),
              phase == .preparing else {
            return false
        }
        lastPrepWaitMs = waitMs
        phase = .ready
        return true
    }

    @discardableResult
    func markScheduled(transitionId: UUID, trackLoadGeneration: Int) -> Bool {
        guard isValid(transitionId: transitionId, trackLoadGeneration: trackLoadGeneration),
              phase == .preparing || phase == .ready else {
            return false
        }
        phase = .scheduled
        return true
    }

    @discardableResult
    func markMixing(transitionId: UUID, trackLoadGeneration: Int) -> Bool {
        guard isValid(transitionId: transitionId, trackLoadGeneration: trackLoadGeneration),
              phase == .scheduled || phase == .ready else {
            return false
        }
        phase = .mixing
        return true
    }

    @discardableResult
    func markCompleted(transitionId: UUID, trackLoadGeneration: Int) -> Bool {
        guard isValid(transitionId: transitionId, trackLoadGeneration: trackLoadGeneration),
              phase == .mixing || phase == .scheduled else {
            return false
        }
        phase = .completed
        return true
    }

    @discardableResult
    func markFallback(transitionId: UUID, trackLoadGeneration: Int, reason: String) -> Bool {
        guard isValid(transitionId: transitionId, trackLoadGeneration: trackLoadGeneration) else {
            return false
        }
        lastCancelReason = reason
        phase = .fallback
        return true
    }

    func resetForTrackSwitch(newTrackLoadGeneration: Int, reason: String) {
        if phase == .preparing || phase == .ready || phase == .scheduled || phase == .mixing {
            lastCancelReason = reason
            phase = .cancelled
        } else {
            phase = .idle
        }
        activeTransitionId = nil
        activeTrackLoadGeneration = newTrackLoadGeneration
        fromTrackId = nil
        toTrackId = nil
    }

    func handleApproachingEnd(
        trackLoadGeneration: Int,
        fromTrackId: String?,
        autoMixV2Enabled: Bool,
        elapsedSincePrepStartSec: Double? = nil
    ) -> ApproachingEndAction {
        if !autoMixV2Enabled {
            if phase == .fallback || phase == .completed || phase == .mixing {
                return .ignore
            }
            phase = .fallback
            lastCancelReason = "automix_v2_disabled"
            return .triggerFallback(reason: "automix_v2_disabled")
        }

        // Ignore stale or already-in-progress/completed/fallback transitions
        if phase == .ready || phase == .scheduled || phase == .mixing || phase == .completed {
            return .ignore
        }
        if phase == .fallback {
            return .ignore
        }

        if phase == .preparing,
           activeTrackLoadGeneration == trackLoadGeneration,
           self.fromTrackId == fromTrackId {
            let elapsed = elapsedSincePrepStartSec ?? max(0, CFAbsoluteTimeGetCurrent() - prepStartedAt)
            if elapsed < prepDeadlineSec {
                duplicateLoadPreventedCount += 1
                return .waitForActivePreparation
            }
            phase = .fallback
            lastCancelReason = "prep_deadline_exceeded"
            return .triggerFallback(reason: "prep_deadline_exceeded")
        }

        // Idle or cancelled without an active preparation -> single fallback
        phase = .fallback
        lastCancelReason = "not_scheduled_at_approaching_end"
        return .triggerFallback(reason: "not_scheduled_at_approaching_end")
    }

    /// Immediate fallback crossfade (`livePos + 0.08`) is ONLY safe when playback has
    /// actually reached the planned transition window or is within `crossfadeLeadSec` of track end.
    static func shouldAllowImmediateRecovery(
        livePos: Double,
        fromDur: Double,
        plannedOutStartSec: Double,
        crossfadeLeadSec: Double
    ) -> Bool {
        guard livePos.isFinite, fromDur.isFinite, fromDur > 0 else { return false }
        let remaining = max(0.0, fromDur - livePos)
        let leadWindow = max(crossfadeLeadSec, 2.0)
        if remaining <= leadWindow {
            return true
        }
        if plannedOutStartSec.isFinite && plannedOutStartSec > 0 {
            return livePos >= (plannedOutStartSec - 1.5)
        }
        return false
    }

    /// Normal seeks before the planned transition point preserve the existing valid cue points
    /// (even if `.scheduled` — execution re-arms at `transitionPrepLeadSec` without replanning cues).
    /// Full replanning is only needed when seeking past the cue, during active `.mixing`, or when next track changed.
    static func shouldReplanAfterSeek(
        seekToSec: Double,
        existingCueOutStartSec: Double?,
        existingIncomingTrackId: String?,
        nextTrackId: String?,
        isCurrentlyMixing: Bool
    ) -> Bool {
        if isCurrentlyMixing {
            return true
        }
        guard let existingOut = existingCueOutStartSec,
              let existingNext = existingIncomingTrackId,
              let nextTrackId,
              existingNext == nextTrackId,
              existingOut.isFinite,
              existingOut > 0 else {
            return true
        }
        return seekToSec >= (existingOut - 1.5)
    }
}
