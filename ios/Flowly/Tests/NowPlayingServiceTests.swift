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
        print("NowPlayingServiceTests: 4/4 passed")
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
}
