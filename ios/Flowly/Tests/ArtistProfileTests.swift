import Foundation

@main
struct ArtistProfileTestsRunner {
    static func main() async {
        var passed = 0
        func check(_ cond: Bool, _ msg: String) {
            if !cond {
                fputs("FAIL: \(msg)\n", stderr)
                exit(1)
            }
            passed += 1
        }

        // 1. ArtistProfileCache: LRU eviction + TTL + in-flight deduplication
        do {
            actor Counter {
                var value = 0
                func inc() { value += 1 }
            }
            var currentNow = Date(timeIntervalSince1970: 1000)
            let cache = await MainActor.run {
                ArtistProfileCache<String>(maxEntries: 2, ttlSeconds: 60, now: { currentNow })
            }

            let counter = Counter()
            let fetcher: @Sendable (String) async -> String? = { name in
                await counter.inc()
                try? await Task.sleep(nanoseconds: 30_000_000)
                return "info:\(name.lowercased())"
            }

            // Concurrent requests for same artist must deduplicate to 1 fetch
            async let r1 = cache.getOrLoad(artistName: "Radiohead") { await fetcher("Radiohead") }
            async let r2 = cache.getOrLoad(artistName: "  radiohead ") { await fetcher("radiohead") }
            let (v1, v2) = await (r1, r2)
            let c1 = await counter.value
            check(v1 == "info:radiohead" && v2 == "info:radiohead", "concurrent calls return same value")
            check(c1 == 1, "concurrent calls deduplicated to 1 fetch (got \(c1))")

            // Cache hit does not refetch
            let v3 = await cache.getOrLoad(artistName: "RADIOHEAD") { await fetcher("RADIOHEAD") }
            let c2 = await counter.value
            check(v3 == "info:radiohead" && c2 == 1, "cache hit avoids fetch")

            // Insert 2 more -> LRU evicts oldest
            _ = await cache.getOrLoad(artistName: "ArtistA") { await fetcher("ArtistA") }
            // Touch radiohead so ArtistA becomes LRU
            _ = await cache.getOrLoad(artistName: "radiohead") { await fetcher("radiohead") }
            _ = await cache.getOrLoad(artistName: "ArtistB") { await fetcher("ArtistB") }
            let c3 = await counter.value
            check(c3 == 3, "two new entries fetched (got \(c3))")

            // Radiohead should still be cached; ArtistA should have been evicted
            _ = await cache.getOrLoad(artistName: "radiohead") { await fetcher("radiohead") }
            let c4 = await counter.value
            check(c4 == 3, "touched LRU entry retained")
            _ = await cache.getOrLoad(artistName: "ArtistA") { await fetcher("ArtistA") }
            let c5 = await counter.value
            check(c5 == 4, "evicted LRU entry refetched")

            // TTL expiration
            currentNow = currentNow.addingTimeInterval(61)
            _ = await cache.getOrLoad(artistName: "ArtistA") { await fetcher("ArtistA") }
            let c6 = await counter.value
            check(c6 == 5, "expired TTL entry refetched")
        }

        // 2. ArtistPersonalStats: shared calculation & explicit estimate
        do {
            let stats = ArtistPersonalStatsCalculator.compute(
                artistName: "Daft Punk",
                playsCount: 14,
                likedArtists: ["Daft Punk, Pharrell", "Radiohead", "Daft Punk"],
                historyEntries: [
                    (artist: "Daft Punk", durationSec: 240),
                    (artist: "Daft Punk, Julian Casablancas", durationSec: 360),
                    (artist: "Other", durationSec: 180)
                ],
                topArtistNames: ["Radiohead", "Daft Punk", "Muse"]
            )
            check(stats.playsCount == 14, "playsCount matches")
            check(stats.likedCount == 2, "likedCount matches")
            check(stats.topRank == 2, "topRank is 1-based")
            check(stats.estimatedListeningSeconds == 600, "estimatedListeningSeconds sums matching history durations")
            check(stats.estimatedListeningMinutes == 10, "estimatedListeningMinutes == 10")
            check(stats.isTimeEstimate == true, "time is explicitly marked as estimate")
        }

        // 3. DiscographyFilter: filtering & available chips
        do {
            struct Rel { let id: String }
            let albums = [Rel(id: "a1")]
            let singles = [Rel(id: "s1"), Rel(id: "s2")]
            let eps: [Rel] = []
            let filters = DiscographyFilter.availableFilters(
                albumsCount: albums.count,
                singlesCount: singles.count,
                epsCount: eps.count
            )
            check(filters == [.all, .albums, .singles], "omits empty EP filter")
        }

        print("ArtistProfileTests: \(passed) checks passed")
    }
}
