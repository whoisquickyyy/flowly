import Foundation

enum CollectionSortKind: String, CaseIterable, Identifiable, Sendable {
    case defaultOrder = "По умолчанию"
    case title = "Название"
    case artist = "Артист"
    case durationDesc = "Длительность"

    var id: String { rawValue }
}

struct CollectionTrackEntry<Track: Sendable>: Identifiable, Sendable {
    let entryId: String
    let originalIndex: Int
    let track: Track

    var id: String { entryId }
}

enum CollectionTrackEntryBuilder {
    /// Builds stable, duplicate-safe entry IDs (`<trackId>#<occurrence>`) independent of other rows' positions.
    static func build<Track>(
        tracks: [Track],
        idOf: (Track) -> String
    ) -> [CollectionTrackEntry<Track>] {
        var counts: [String: Int] = [:]
        counts.reserveCapacity(tracks.count)
        return tracks.enumerated().map { idx, track in
            let tid = idOf(track)
            let occ = counts[tid, default: 0]
            counts[tid] = occ + 1
            return CollectionTrackEntry(
                entryId: "\(tid)#\(occ)",
                originalIndex: idx,
                track: track
            )
        }
    }
}

struct CollectionFilterCacheKey: Hashable, Sendable {
    let signature: Int
    let query: String
    let sort: CollectionSortKind
}

/// Bounded cache for off-MainActor search & sort results on large collections.
@MainActor
final class CollectionFilterResultCache<Track: Sendable> {
    private let maxEntries: Int
    private var storage: [CollectionFilterCacheKey: [CollectionTrackEntry<Track>]] = [:]
    private var order: [CollectionFilterCacheKey] = []

    init(maxEntries: Int = 24) {
        self.maxEntries = max(1, maxEntries)
    }

    func get(_ key: CollectionFilterCacheKey) -> [CollectionTrackEntry<Track>]? {
        guard let hit = storage[key] else { return nil }
        order.removeAll { $0 == key }
        order.append(key)
        return hit
    }

    func set(_ value: [CollectionTrackEntry<Track>], for key: CollectionFilterCacheKey) {
        if storage[key] == nil && order.count >= maxEntries, let oldest = order.first {
            order.removeFirst()
            storage.removeValue(forKey: oldest)
        }
        storage[key] = value
        order.removeAll { $0 == key }
        order.append(key)
    }

    func clear() {
        storage.removeAll()
        order.removeAll()
    }
}

enum CollectionFilterEngine {
    static func filterAndSortSync<Track>(
        entries: [CollectionTrackEntry<Track>],
        query: String,
        sort: CollectionSortKind,
        titleOf: (Track) -> String,
        artistOf: (Track) -> String,
        durationOf: (Track) -> Int
    ) -> [CollectionTrackEntry<Track>] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        var list: [CollectionTrackEntry<Track>]
        if q.isEmpty {
            list = entries
        } else {
            list = entries.filter { entry in
                titleOf(entry.track).localizedCaseInsensitiveContains(q)
                    || artistOf(entry.track).localizedCaseInsensitiveContains(q)
            }
        }
        switch sort {
        case .defaultOrder:
            break
        case .title:
            list.sort {
                let cmp = titleOf($0.track).localizedCaseInsensitiveCompare(titleOf($1.track))
                if cmp == .orderedSame { return $0.originalIndex < $1.originalIndex }
                return cmp == .orderedAscending
            }
        case .artist:
            list.sort {
                let cmp = artistOf($0.track).localizedCaseInsensitiveCompare(artistOf($1.track))
                if cmp == .orderedSame { return $0.originalIndex < $1.originalIndex }
                return cmp == .orderedAscending
            }
        case .durationDesc:
            list.sort {
                let d0 = durationOf($0.track)
                let d1 = durationOf($1.track)
                if d0 == d1 { return $0.originalIndex < $1.originalIndex }
                return d0 > d1
            }
        }
        return list
    }
}

enum CollectionPaginator {
    static let defaultPageSize = 80

    static func visibleSlice<T>(from entries: [T], limit: Int) -> [T] {
        guard limit > 0 else { return [] }
        if entries.count <= limit { return entries }
        return Array(entries.prefix(limit))
    }

    static func shouldLoadNextPage<Track>(
        appearingEntryId: String,
        visibleEntries: [CollectionTrackEntry<Track>],
        totalCount: Int
    ) -> Bool {
        guard visibleEntries.count < totalCount, !visibleEntries.isEmpty else { return false }
        let thresholdIndex = max(0, visibleEntries.count - 12)
        return visibleEntries[thresholdIndex...].contains { $0.entryId == appearingEntryId }
    }
}

enum OfflineAvailabilityState: Equatable, Sendable {
    case empty
    case none(total: Int)
    case partial(downloaded: Int, total: Int)
    case all(total: Int)

    static func compute(trackIds: [String], isDownloaded: (String) -> Bool) -> OfflineAvailabilityState {
        var seen = Set<String>()
        var uniqueIds: [String] = []
        uniqueIds.reserveCapacity(trackIds.count)
        for id in trackIds where seen.insert(id).inserted {
            uniqueIds.append(id)
        }
        let total = uniqueIds.count
        guard total > 0 else { return .empty }
        let downloaded = uniqueIds.filter(isDownloaded).count
        if downloaded == 0 { return .none(total: total) }
        if downloaded >= total { return .all(total: total) }
        return .partial(downloaded: downloaded, total: total)
    }
}
