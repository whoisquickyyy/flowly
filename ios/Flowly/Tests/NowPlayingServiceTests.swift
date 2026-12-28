import Foundation

@main
struct NowPlayingServiceTests {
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
        testTrackSwitchAtomicallyReplacesCompletedPreviousTrack()
        testStaleAsyncArtworkOrSeekUpdateIsRejected()
        testAutoMixHandoffPublishesExactInStartSourceSecAndPlaybackRate()
        testClampsElapsedAndRejectsNaNValues()
        testPauseSetsZeroPlaybackRateAndResumeRestoresActualRate()
        testStaleAsyncUpdateAfterPauseCannotOverwritePausedState()
        testRemotePlayPauseCommandsAreIdempotentAndToggleWorks()
        testFullPlayPauseResumeCycleWithTrackSwitchAndAutoMix()
        print("NowPlayingServiceTests: 8/8 passed")
    }

    static func testTrackSwitchAtomicallyReplacesCompletedPreviousTrack() {
        var coord = NowPlayingStateCoordinator()
        // Track A finishes (180/180, paused)
        coord.resetForTrackSwitch(
            trackId: "A",
            generation: 1,
            title: "Song A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 0.0,
            isPlaying: true
        )
        let sA = coord.applyUpdate(
            trackId: "A",
            generation: 1,
            title: "Song A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 180.0,
            isPlaying: false,
            playbackRate: 1.0,
            hasNewArtwork: false,
            clearArtwork: false
        )
        assertEqual(sA?.elapsed, 180.0, "Track A ended at 180")

        // Switch to Track B (loading)
        let sB = coord.resetForTrackSwitch(
            trackId: "B",
            generation: 2,
            title: "Song B",
            artist: "Artist B",
            album: "Album B",
            duration: 210.0,
            elapsed: 0.0,
            isPlaying: false
        )
        assertEqual(sB.trackId, "B", "Must switch to Track B")
        assertEqual(sB.title, "Song B", "Title must be Song B")
        assertEqual(sB.duration, 210.0, "Duration must be Track B duration, not stale 180")
        assertEqual(sB.elapsed, 0.0, "Elapsed must reset to 0.0, never keep 180.0")
        assertEqual(sB.playbackRate, 0.0, "Rate is 0 while loading")
        assertTrue(sB.clearArtwork, "Artwork must be cleared on track switch")
    }

    static func testStaleAsyncArtworkOrSeekUpdateIsRejected() {
        var coord = NowPlayingStateCoordinator()
        _ = coord.resetForTrackSwitch(
            trackId: "B",
            generation: 2,
            title: "Song B",
            artist: "Artist B",
            album: "Album B",
            duration: 210.0,
            elapsed: 0.0,
            isPlaying: true
        )

        // Delayed loadArtwork or seek callback from Track A (gen 1) arrives late
        let stale = coord.applyUpdate(
            trackId: "A",
            generation: 1,
            title: "Song A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 180.0,
            isPlaying: false,
            playbackRate: 1.0,
            hasNewArtwork: true,
            clearArtwork: false
        )
        assertTrue(stale == nil, "Stale trackId/generation update MUST be rejected")

        // Same trackId but older generation must also be rejected
        let staleGen = coord.applyUpdate(
            trackId: "B",
            generation: 1,
            title: "Song B",
            artist: "Artist B",
            album: "Album B",
            duration: 210.0,
            elapsed: 5.0,
            isPlaying: true,
            playbackRate: 1.0,
            hasNewArtwork: true,
            clearArtwork: false
        )
        assertTrue(staleGen == nil, "Older generation update MUST be rejected")
    }

    static func testAutoMixHandoffPublishesExactInStartSourceSecAndPlaybackRate() {
        var coord = NowPlayingStateCoordinator()
        _ = coord.resetForTrackSwitch(
            trackId: "B",
            generation: 3,
            title: "Song B",
            artist: "Artist B",
            album: "Album B",
            duration: 240.0,
            elapsed: 32.5,
            isPlaying: true
        )
        let handoff = coord.applyUpdate(
            trackId: "B",
            generation: 3,
            title: "Song B",
            artist: "Artist B",
            album: "Album B",
            duration: 240.0,
            elapsed: 32.5,
            isPlaying: true,
            playbackRate: 1.0,
            hasNewArtwork: false,
            clearArtwork: true
        )
        assertTrue(handoff != nil, "Valid handoff update must succeed")
        assertEqual(handoff?.elapsed, 32.5, "AutoMix handoff must publish inStartSourceSec")
        assertEqual(handoff?.duration, 240.0, "AutoMix handoff must publish incoming duration")
        assertEqual(handoff?.playbackRate, 1.0, "AutoMix handoff must publish active playbackRate")
    }

    static func testClampsElapsedAndRejectsNaNValues() {
        var coord = NowPlayingStateCoordinator()
        let snap = coord.resetForTrackSwitch(
            trackId: "C",
            generation: 4,
            title: "Song C",
            artist: "Artist C",
            album: "Album C",
            duration: .nan,
            elapsed: 250.0,
            isPlaying: true
        )
        assertEqual(snap.duration, 0.0, "NaN duration must sanitize to 0")
        assertEqual(snap.elapsed, 0.0, "Elapsed must clamp to [0, duration]")
    }

    static func testPauseSetsZeroPlaybackRateAndResumeRestoresActualRate() {
        var coord = NowPlayingStateCoordinator()
        _ = coord.resetForTrackSwitch(
            trackId: "T1",
            generation: 1,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 0.0,
            isPlaying: true,
            playbackRate: 1.15
        )
        let paused = coord.applyPlaybackStateChange(
            trackId: "T1",
            generation: 1,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 45.2,
            isPlaying: false,
            playbackRate: 1.15
        )
        assertTrue(paused != nil, "Pause state change must succeed")
        assertEqual(paused?.isPlaying, false, "Paused snapshot must have isPlaying = false")
        assertEqual(paused?.playbackRate, 0.0, "Paused snapshot must have playbackRate = 0.0")
        assertEqual(paused?.elapsed, 45.2, "Paused snapshot must preserve exact elapsed")

        let resumed = coord.applyPlaybackStateChange(
            trackId: "T1",
            generation: 1,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 45.2,
            isPlaying: true,
            playbackRate: 1.15
        )
        assertEqual(resumed?.isPlaying, true, "Resumed snapshot must have isPlaying = true")
        assertEqual(resumed?.playbackRate, Double(Float(1.15)), "Resumed snapshot must restore actual playbackRate")
    }

    static func testStaleAsyncUpdateAfterPauseCannotOverwritePausedState() {
        var coord = NowPlayingStateCoordinator()
        _ = coord.resetForTrackSwitch(
            trackId: "T1",
            generation: 1,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 10.0,
            isPlaying: true
        )
        let revBeforePause = coord.stateRevision
        _ = coord.applyPlaybackStateChange(
            trackId: "T1",
            generation: 1,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 12.0,
            isPlaying: false,
            playbackRate: 1.0
        )

        // Stale async update captured before pause (isPlaying: true, old stateRevision) must be rejected
        let stale = coord.applyUpdate(
            trackId: "T1",
            generation: 1,
            expectedStateRevision: revBeforePause,
            title: "Track 1",
            artist: "Artist 1",
            album: "Album 1",
            duration: 200.0,
            elapsed: 10.0,
            isPlaying: true,
            playbackRate: 1.0,
            hasNewArtwork: true,
            clearArtwork: false
        )
        assertTrue(stale == nil, "Stale async update from before pause MUST be rejected")
        assertEqual(coord.lastIsPlaying, false, "Coordinator must remain paused")
    }

    static func testRemotePlayPauseCommandsAreIdempotentAndToggleWorks() {
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .play, currentlyPlaying: true),
            nil,
            "playCommand when already playing must be a no-op"
        )
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .play, currentlyPlaying: false),
            true,
            "playCommand when paused must resume"
        )
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .pause, currentlyPlaying: false),
            nil,
            "pauseCommand when already paused must be a no-op"
        )
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .pause, currentlyPlaying: true),
            false,
            "pauseCommand when playing must pause"
        )
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .toggle, currentlyPlaying: true),
            false,
            "togglePlayPauseCommand when playing must pause"
        )
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .toggle, currentlyPlaying: false),
            true,
            "togglePlayPauseCommand when paused must resume"
        )
    }

    static func testFullPlayPauseResumeCycleWithTrackSwitchAndAutoMix() {
        var coord = NowPlayingStateCoordinator()
        // 1. Start playing Track A
        _ = coord.resetForTrackSwitch(
            trackId: "A",
            generation: 1,
            title: "Track A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 0.0,
            isPlaying: true
        )
        assertEqual(coord.lastIsPlaying, true, "Track A should start playing")

        // 2. Remote Pause -> must transition to paused with rate 0
        let pauseTarget = NowPlayingStateCoordinator.targetPlayingState(for: .pause, currentlyPlaying: coord.lastIsPlaying)
        assertEqual(pauseTarget, false, "Pause when playing must target false")
        let pausedSnap = coord.applyPlaybackStateChange(
            trackId: "A",
            generation: 1,
            title: "Track A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 42.0,
            isPlaying: false,
            playbackRate: 1.0
        )
        assertEqual(pausedSnap?.isPlaying, false, "Paused")
        assertEqual(pausedSnap?.playbackRate, 0.0, "Paused rate must be 0")

        // 3. Repeated Pause must be no-op
        assertEqual(
            NowPlayingStateCoordinator.targetPlayingState(for: .pause, currentlyPlaying: coord.lastIsPlaying),
            nil,
            "Repeated pause must be no-op"
        )

        // 4. Remote Play -> MUST resume to playing with rate 1.0
        let playTarget = NowPlayingStateCoordinator.targetPlayingState(for: .play, currentlyPlaying: coord.lastIsPlaying)
        assertEqual(playTarget, true, "Play when paused must target true")
        let resumedSnap = coord.applyPlaybackStateChange(
            trackId: "A",
            generation: 1,
            title: "Track A",
            artist: "Artist A",
            album: "Album A",
            duration: 180.0,
            elapsed: 42.0,
            isPlaying: true,
            playbackRate: 1.0
        )
        assertEqual(resumedSnap?.isPlaying, true, "Resumed")
        assertEqual(resumedSnap?.playbackRate, 1.0, "Resumed rate must be 1.0")

        // 5. AutoMix handoff to Track B, then Pause, then Toggle resume
        _ = coord.resetForTrackSwitch(
            trackId: "B",
            generation: 2,
            title: "Track B",
            artist: "Artist B",
            album: "Album B",
            duration: 210.0,
            elapsed: 28.0,
            isPlaying: true
        )
        let pausedB = coord.applyPlaybackStateChange(
            trackId: "B",
            generation: 2,
            title: "Track B",
            artist: "Artist B",
            album: "Album B",
            duration: 210.0,
            elapsed: 35.0,
            isPlaying: false,
            playbackRate: 1.0
        )
        assertEqual(pausedB?.isPlaying, false, "AutoMix Track B paused")
        let toggleTarget = NowPlayingStateCoordinator.targetPlayingState(for: .toggle, currentlyPlaying: coord.lastIsPlaying)
        assertEqual(toggleTarget, true, "Toggle when paused must resume Track B")
    }
}
