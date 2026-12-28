import Foundation

/// Pure-Swift runtime invariant evaluator shared between the debug-only QA harness
/// and standalone unit tests (`QAHarnessInvariantTests`).
enum QAInvariantSeverity: String, Codable, Sendable {
    case p0 = "P0"
    case p1 = "P1"
    case p2 = "P2"
}

struct QAInvariantViolation: Codable, Equatable, Sendable {
    let code: String
    let severity: QAInvariantSeverity
    let message: String
}

struct QARuntimeSnapshot: Sendable {
    var isPlaying: Bool
    var isBufferingSeek: Bool
    var isAutoMixMixing: Bool
    var engineRunning: Bool
    var activeMixerVolume: Float
    var activeEqBypassed: Bool
    var activeEqLowPassHz: Float
    var currentTrackId: String?
    var nowPlayingTrackId: String?
    var nowPlayingIsPlaying: Bool
    var timeSinceTrackSwitchSec: Double
    var mainActorStallMs: Double
    var underrunDelta: UInt64
    var isColdStream: Bool

    init(
        isPlaying: Bool = false,
        isBufferingSeek: Bool = false,
        isAutoMixMixing: Bool = false,
        engineRunning: Bool = true,
        activeMixerVolume: Float = 1.0,
        activeEqBypassed: Bool = true,
        activeEqLowPassHz: Float = 20_000,
        currentTrackId: String? = nil,
        nowPlayingTrackId: String? = nil,
        nowPlayingIsPlaying: Bool = false,
        timeSinceTrackSwitchSec: Double = 1.0,
        mainActorStallMs: Double = 0.0,
        underrunDelta: UInt64 = 0,
        isColdStream: Bool = false
    ) {
        self.isPlaying = isPlaying
        self.isBufferingSeek = isBufferingSeek
        self.isAutoMixMixing = isAutoMixMixing
        self.engineRunning = engineRunning
        self.activeMixerVolume = activeMixerVolume
        self.activeEqBypassed = activeEqBypassed
        self.activeEqLowPassHz = activeEqLowPassHz
        self.currentTrackId = currentTrackId
        self.nowPlayingTrackId = nowPlayingTrackId
        self.nowPlayingIsPlaying = nowPlayingIsPlaying
        self.timeSinceTrackSwitchSec = timeSinceTrackSwitchSec
        self.mainActorStallMs = mainActorStallMs
        self.underrunDelta = underrunDelta
        self.isColdStream = isColdStream
    }
}

enum QAInvariantChecker {
    static func evaluateRuntime(_ s: QARuntimeSnapshot) -> [QAInvariantViolation] {
        var violations: [QAInvariantViolation] = []

        if s.isPlaying && !s.isBufferingSeek && !s.isAutoMixMixing {
            if !s.engineRunning {
                violations.append(QAInvariantViolation(
                    code: "engine_stopped_while_playing",
                    severity: .p0,
                    message: "AVAudioEngine is stopped while isPlaying == true"
                ))
            }
            if s.activeMixerVolume < 0.05 {
                violations.append(QAInvariantViolation(
                    code: "silent_active_mixer",
                    severity: .p0,
                    message: "Active deck mixer volume is \(s.activeMixerVolume) (< 0.05) while playing"
                ))
            }
            if !s.activeEqBypassed && s.activeEqLowPassHz < 12_000 {
                violations.append(QAInvariantViolation(
                    code: "eq_lowpass_locked",
                    severity: .p0,
                    message: "Active deck EQ low-pass stuck at \(s.activeEqLowPassHz) Hz while playing"
                ))
            }
        }

        if let trackId = s.currentTrackId, s.timeSinceTrackSwitchSec >= 0.6 {
            if s.nowPlayingTrackId != trackId {
                violations.append(QAInvariantViolation(
                    code: "now_playing_track_desync",
                    severity: .p1,
                    message: "NowPlaying track (\(s.nowPlayingTrackId ?? "nil")) != currentTrack (\(trackId))"
                ))
            }
            if s.nowPlayingIsPlaying != s.isPlaying {
                violations.append(QAInvariantViolation(
                    code: "now_playing_state_desync",
                    severity: .p1,
                    message: "NowPlaying isPlaying (\(s.nowPlayingIsPlaying)) != Player isPlaying (\(s.isPlaying))"
                ))
            }
        }

        if s.mainActorStallMs > 250.0 {
            violations.append(QAInvariantViolation(
                code: "main_actor_stall",
                severity: .p1,
                message: "MainActor stall \(Int(s.mainActorStallMs))ms exceeded 250ms budget"
            ))
        }

        let maxAllowedUnderruns: UInt64 = s.isColdStream ? 1 : 0
        if s.underrunDelta > maxAllowedUnderruns {
            violations.append(QAInvariantViolation(
                code: "audio_underrun_spike",
                severity: .p1,
                message: "Underrun delta \(s.underrunDelta) exceeded allowed \(maxAllowedUnderruns)"
            ))
        }

        return violations
    }

    static func evaluateAutoMixTransition(
        triggerTimeSec: Double,
        minListenSec: Double,
        trackDurationSec: Double,
        userSkipped: Bool,
        handoffGapMs: Double
    ) -> [QAInvariantViolation] {
        var violations: [QAInvariantViolation] = []
        if !userSkipped && trackDurationSec >= 30.0 && triggerTimeSec + 0.5 < minListenSec {
            violations.append(QAInvariantViolation(
                code: "automix_premature_exit",
                severity: .p0,
                message: "AutoMix triggered at \(String(format: "%.1f", triggerTimeSec))s before minListen \(String(format: "%.1f", minListenSec))s"
            ))
        }
        if handoffGapMs > 120.0 {
            violations.append(QAInvariantViolation(
                code: "automix_handoff_gap",
                severity: .p1,
                message: "AutoMix handoff gap \(String(format: "%.1f", handoffGapMs))ms > 120ms"
            ))
        }
        return violations
    }
}
