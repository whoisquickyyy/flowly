import Foundation

@main
struct CollectionSupportTestsRunner {
    struct MockTrack: Sendable, Equatable {
        let id: String
        let title: String
        let artist: String
        let durationSec: Int
    }

    static func main() async {
        var passed = 0
        func check(_ cond: Bool, _ msg: String) {
            if !cond {
                fputs("FAIL: \(msg)\n", stderr)
                exit(1)
            }
            passed += 1
        }

        // 1. Single-track collection & duplicate handling with stable entryId
        do {
            let single = [MockTrack(id: "t1", title: "One", artist: "Artist", durationSec: 180)]
            let entries1 = CollectionTrackEntryBuilder.build(tracks: single, idOf: \.id)
            check(entries1.count == 1 && entries1[0].entryId == "t1#0", "1-track collection builds t1#0")

            let withDupes = [
                MockTrack(id: "t1", title: "Alpha", artist: "A", durationSec: 120),
                MockTrack(id: "t2", title: "Beta", artist: "B", durationSec: 200),
                MockTrack(id: "t1", title: "Alpha", artist: "A", durationSec: 120)
            ]
            let entriesD = CollectionTrackEntryBuilder.build(tracks: withDupes, idOf: \.id)
            check(entriesD.count == 3, "duplicates preserved")
            check(entriesD[0].entryId == "t1#0" && entriesD[2].entryId == "t1#1", "duplicate entryIds distinct")
            check(entriesD[1].entryId == "t2#0", "t2 entryId independent of t1")
        }

        // 2. 100-track collection: pagination decouples UI slice from full queue
        do {
            let tracks100 = (0..<100).map { i in
                MockTrack(id: "t\(i)", title: "Track \(100 - i)", artist: "Artist \(i % 5)", durationSec: 150 + i)
            }
            let entries = CollectionTrackEntryBuilder.build(tracks: tracks100, idOf: \.id)
            let visible = CollectionPaginator.visibleSlice(from: entries, limit: 80)
            check(visible.count == 80, "UI paginates 100 tracks to 80")
            check(tracks100.count == 100, "full queue remains 100 tracks")
            let tailId = visible[75].entryId
            check(
                CollectionPaginator.shouldLoadNextPage(
                    appearingEntryId: tailId,
                    visibleEntries: visible,
                    totalCount: entries.count
                ),
                "sentinel triggers next page near end"
            )
        }

        // 3. 3000+ tracks: off-MainActor search & sort + result cache
        do {
            let tracks3k = (0..<3200).map { i in
                MockTrack(
                    id: "id_\(i)",
                    title: i == 2999 ? "Midnight Special" : "Song \(3200 - i)",
                    artist: "Artist \(i % 20)",
                    durationSec: 120 + (i % 240)
                )
            }
            let entries = CollectionTrackEntryBuilder.build(tracks: tracks3k, idOf: \.id)
            let sorted = await Task.detached(priority: .userInitiated) {
                CollectionFilterEngine.filterAndSortSync(
                    entries: entries,
                    query: "midnight",
                    sort: .title,
                    titleOf: \.title,
                    artistOf: \.artist,
                    durationOf: \.durationSec
                )
            }.value
            check(sorted.count == 1 && sorted[0].track.id == "id_2999", "3000+ search finds Midnight Special")

            let cache = await MainActor.run { CollectionFilterResultCache<MockTrack>(maxEntries: 4) }
            let key = CollectionFilterCacheKey(signature: entries.count, query: "midnight", sort: .title)
            await MainActor.run { cache.set(sorted, for: key) }
            let hit = await MainActor.run { cache.get(key) }
            check(hit?.count == 1, "cache hit returns cached filtered entries")
        }

        // 4. OfflineAvailabilityState deduplicates track IDs
        do {
            let state = OfflineAvailabilityState.compute(
                trackIds: ["t1", "t1", "t2"],
                isDownloaded: { $0 == "t1" }
            )
            check(state == .partial(downloaded: 1, total: 2), "partial offline state deduplicates duplicate track IDs")
        }

        print("CollectionSupportTests: \(passed) checks passed")
    }
}
