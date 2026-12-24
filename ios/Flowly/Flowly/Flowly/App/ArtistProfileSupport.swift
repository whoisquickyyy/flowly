import Foundation

/// Bounded LRU + TTL cache with in-flight request deduplication for artist profiles.
@MainActor
final class ArtistProfileCache<Value: Sendable> {
    private struct Entry {
        let value: Value
        let storedAt: Date
    }

    private let maxEntries: Int
    private let ttlSeconds: TimeInterval
    private let now: () -> Date

    private var entries: [String: Entry] = [:]
    private var lruOrder: [String] = []
    private var inFlight: [String: Task<Value?, Never>] = [:]

    init(
        maxEntries: Int = 36,
        ttlSeconds: TimeInterval = 1800,
        now: @escaping () -> Date = Date.init
    ) {
        self.maxEntries = max(1, maxEntries)
        self.ttlSeconds = max(1, ttlSeconds)
        self.now = now
    }

    private func normalizedKey(_ artistName: String) -> String {
        artistName.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private func touch(_ key: String) {
        lruOrder.removeAll { $0 == key }
        lruOrder.append(key)
    }

    func cached(for artistName: String) -> Value? {
        let key = normalizedKey(artistName)
        guard !key.isEmpty, let entry = entries[key] else { return nil }
        if now().timeIntervalSince(entry.storedAt) >= ttlSeconds {
            entries.removeValue(forKey: key)
            lruOrder.removeAll { $0 == key }
            return nil
        }
        touch(key)
        return entry.value
    }

    func getOrLoad(
        artistName: String,
        loader: @escaping @Sendable () async -> Value?
    ) async -> Value? {
        let key = normalizedKey(artistName)
        guard !key.isEmpty else { return nil }

        if let hit = cached(for: key) {
            return hit
        }

        if let existingTask = inFlight[key] {
            return await existingTask.value
        }

        let task = Task<Value?, Never> {
            await loader()
        }
        inFlight[key] = task
        let result = await task.value
        inFlight.removeValue(forKey: key)

        if let result {
            if entries[key] == nil && lruOrder.count >= maxEntries, let oldest = lruOrder.first {
                lruOrder.removeFirst()
                entries.removeValue(forKey: oldest)
            }
            entries[key] = Entry(value: result, storedAt: now())
            touch(key)
        }
        return result
    }

    func clear() {
        entries.removeAll()
        lruOrder.removeAll()
        for (_, task) in inFlight {
            task.cancel()
        }
        inFlight.removeAll()
    }
}

/// Shared personal listening statistics for an artist across Artist Profile and Extended Player.
struct ArtistPersonalStats: Equatable, Sendable {
    let playsCount: Int
    let likedCount: Int
    let topRank: Int?
    let estimatedListeningSeconds: Int
    let isTimeEstimate: Bool

    var estimatedListeningMinutes: Int {
        estimatedListeningSeconds / 60
    }

    var hasAnyStats: Bool {
        playsCount > 0 || likedCount > 0 || topRank != nil || estimatedListeningSeconds > 0
    }
}

enum ArtistPersonalStatsCalculator {
    static func matchesArtist(_ rawArtists: String, target: String) -> Bool {
        let trimmedTarget = target.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTarget.isEmpty else { return false }
        let parts = rawArtists
            .components(separatedBy: CharacterSet(charactersIn: ",&"))
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        return parts.contains { $0.caseInsensitiveCompare(trimmedTarget) == .orderedSame }
    }

    static func compute(
        artistName: String,
        playsCount: Int,
        likedArtists: [String],
        historyEntries: [(artist: String, durationSec: Int)],
        topArtistNames: [String]
    ) -> ArtistPersonalStats {
        let trimmed = artistName.trimmingCharacters(in: .whitespacesAndNewlines)
        let likedCount = likedArtists.filter { matchesArtist($0, target: trimmed) }.count
        let estimatedSeconds = historyEntries
            .filter { matchesArtist($0.artist, target: trimmed) }
            .reduce(0) { $0 + max(0, $1.durationSec) }
        let rankIdx = topArtistNames.firstIndex {
            $0.caseInsensitiveCompare(trimmed) == .orderedSame
        }
        return ArtistPersonalStats(
            playsCount: playsCount,
            likedCount: likedCount,
            topRank: rankIdx.map { $0 + 1 },
            estimatedListeningSeconds: estimatedSeconds,
            isTimeEstimate: true
        )
    }
}

enum DiscographyFilter: String, CaseIterable, Identifiable, Sendable {
    case all = "Все"
    case albums = "Альбомы"
    case singles = "Синглы"
    case ep = "EP"

    var id: String { rawValue }

    static func availableFilters(
        albumsCount: Int,
        singlesCount: Int,
        epsCount: Int
    ) -> [DiscographyFilter] {
        var result: [DiscographyFilter] = [.all]
        if albumsCount > 0 { result.append(.albums) }
        if singlesCount > 0 { result.append(.singles) }
        if epsCount > 0 { result.append(.ep) }
        return result
    }
}
