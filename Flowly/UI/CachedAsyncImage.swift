import CryptoKit
import SwiftUI
import UIKit

final class ImageMemoryCache: @unchecked Sendable {
    static let shared = ImageMemoryCache()
    private let cache = NSCache<NSString, UIImage>()

    private init() {
        cache.countLimit = 220
        cache.totalCostLimit = 40 * 1024 * 1024
    }

    func image(for key: String) -> UIImage? {
        cache.object(forKey: key as NSString)
    }

    func insert(_ image: UIImage, for key: String) {
        let cost: Int
        if let cg = image.cgImage {
            cost = cg.bytesPerRow * cg.height
        } else {
            let scale = max(image.scale, 1.0)
            cost = Int(image.size.width * scale * image.size.height * scale * 4)
        }
        cache.setObject(image, forKey: key as NSString, cost: cost)
    }

    func removeAll() {
        cache.removeAllObjects()
    }
}

/// Persistent bounded (100 MB) LRU disk cache for artwork, isolated from MainActor.
actor ImageDiskCache {
    static let shared = ImageDiskCache()

    static let maxDiskBytes: UInt64 = 100 * 1024 * 1024
    private static let trimTargetBytes: UInt64 = 80 * 1024 * 1024

    private let baseDirectory: URL
    private var lastEvictionCheck: Date = .distantPast

    private init() {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = caches.appendingPathComponent("flowly_artwork", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.baseDirectory = dir
    }

    private func fileURL(for key: String, accountScope: String?) -> URL {
        let digest = SHA256.hash(data: Data(key.utf8))
        let hex = digest.prefix(16).map { String(format: "%02x", $0) }.joined()
        if let scope = accountScope, !scope.isEmpty {
            let scopeDir = baseDirectory.appendingPathComponent("acct_\(scope)", isDirectory: true)
            try? FileManager.default.createDirectory(at: scopeDir, withIntermediateDirectories: true)
            return scopeDir.appendingPathComponent("\(hex).img")
        }
        return baseDirectory.appendingPathComponent("\(hex).img")
    }

    func loadData(for key: String, accountScope: String?) -> Data? {
        let url = fileURL(for: key, accountScope: accountScope)
        guard let data = try? Data(contentsOf: url) else { return nil }
        // Touch modification date for LRU ordering.
        try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: url.path)
        return data
    }

    func storeData(_ data: Data, for key: String, accountScope: String?) {
        let url = fileURL(for: key, accountScope: accountScope)
        try? data.write(to: url, options: .atomic)
        evictIfNeeded()
    }

    func clearAccountScope(_ accountScope: String) {
        guard !accountScope.isEmpty else { return }
        let scopeDir = baseDirectory.appendingPathComponent("acct_\(accountScope)", isDirectory: true)
        try? FileManager.default.removeItem(at: scopeDir)
    }

    func totalBytes() -> UInt64 {
        let fm = FileManager.default
        guard let enumerator = fm.enumerator(
            at: baseDirectory,
            includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey],
            options: [.skipsHiddenFiles]
        ) else { return 0 }
        var total: UInt64 = 0
        for case let fileURL as URL in enumerator {
            guard let values = try? fileURL.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
                  values.isRegularFile == true else { continue }
            total += UInt64(values.fileSize ?? 0)
        }
        return total
    }

    private func evictIfNeeded() {
        let now = Date()
        guard now.timeIntervalSince(lastEvictionCheck) > 30 else { return }
        lastEvictionCheck = now

        let fm = FileManager.default
        guard let enumerator = fm.enumerator(
            at: baseDirectory,
            includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey, .contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else { return }

        var entries: [(url: URL, size: UInt64, modified: Date)] = []
        var totalSize: UInt64 = 0

        for case let fileURL as URL in enumerator {
            guard let values = try? fileURL.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey, .contentModificationDateKey]),
                  values.isRegularFile == true else { continue }
            let size = UInt64(values.fileSize ?? 0)
            let modified = values.contentModificationDate ?? .distantPast
            entries.append((fileURL, size, modified))
            totalSize += size
        }

        guard totalSize > Self.maxDiskBytes else { return }
        entries.sort { $0.modified < $1.modified }
        for entry in entries {
            guard totalSize > Self.trimTargetBytes else { break }
            try? fm.removeItem(at: entry.url)
            totalSize = totalSize >= entry.size ? (totalSize - entry.size) : 0
        }
    }
}

/// Coalesces concurrent network fetches and disk lookups for the same URL + target size.
private actor ImageFetchCoalescer {
    static let shared = ImageFetchCoalescer()
    private var inFlight: [String: Task<UIImage?, Never>] = [:]

    func fetch(url: URL, key: String, pxSize: CGSize, accountScope: String?) async -> UIImage? {
        if let cached = ImageMemoryCache.shared.image(for: key) {
            return cached
        }
        if let existing = inFlight[key] {
            return await existing.value
        }

        let task = Task.detached(priority: .utility) { () -> UIImage? in
            if let diskData = await ImageDiskCache.shared.loadData(for: key, accountScope: accountScope),
               !Task.isCancelled,
               let diskRaw = UIImage(data: diskData) {
                if let thumb = await diskRaw.byPreparingThumbnail(ofSize: pxSize) {
                    return thumb
                }
                return diskRaw
            }

            let signpost = StartupTelemetry.beginInterval("ArtworkLoading")
            defer { StartupTelemetry.endInterval("ArtworkLoading", signpost) }

            guard let (data, resp) = try? await URLSession.shared.data(from: url),
                  !Task.isCancelled else {
                return nil
            }
            if let http = resp as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
                return nil
            }
            guard let raw = UIImage(data: data) else {
                return nil
            }

            await ImageDiskCache.shared.storeData(data, for: key, accountScope: accountScope)

            if let thumb = await raw.byPreparingThumbnail(ofSize: pxSize) {
                return thumb
            }
            return raw
        }

        inFlight[key] = task
        let result = await task.value
        inFlight[key] = nil

        if let result {
            ImageMemoryCache.shared.insert(result, for: key)
        }
        return result
    }
}

struct CachedAsyncImage<Placeholder: View>: View {
    @Environment(\.displayScale) private var displayScale
    let url: URL?
    var targetSize: CGSize = CGSize(width: 120, height: 120)
    var accountScope: String? = nil
    @ViewBuilder var placeholder: () -> Placeholder

    @State private var loadedImage: UIImage?

    private var cacheKey: String? {
        guard let url else { return nil }
        let scopePrefix = accountScope.map { "\($0)|" } ?? ""
        return "\(scopePrefix)\(url.absoluteString)#\(Int(targetSize.width))x\(Int(targetSize.height))"
    }

    var body: some View {
        let cached = cacheKey.flatMap { ImageMemoryCache.shared.image(for: $0) }
        Group {
            if let img = cached ?? loadedImage {
                Image(uiImage: img)
                    .resizable()
                    .scaledToFill()
            } else {
                placeholder()
            }
        }
        .task(id: cacheKey) {
            loadedImage = nil
            guard let url, let key = cacheKey else { return }
            if ImageMemoryCache.shared.image(for: key) != nil { return }
            let scale = max(displayScale, 2.0)
            let pxSize = CGSize(width: targetSize.width * scale, height: targetSize.height * scale)
            let img = await ImageFetchCoalescer.shared.fetch(url: url, key: key, pxSize: pxSize, accountScope: accountScope)
            guard !Task.isCancelled else { return }
            loadedImage = img
        }
    }
}
