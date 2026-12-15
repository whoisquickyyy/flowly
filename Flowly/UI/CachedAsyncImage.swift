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
        let cost = Int(image.size.width * image.size.height * 4)
        cache.setObject(image, forKey: key as NSString, cost: cost)
    }
}

/// Coalesces concurrent network fetches for the same URL + target size to avoid duplicate requests.
private actor ImageFetchCoalescer {
    static let shared = ImageFetchCoalescer()
    private var inFlight: [String: Task<UIImage?, Never>] = [:]

    func fetch(url: URL, key: String, pxSize: CGSize) async -> UIImage? {
        if let cached = ImageMemoryCache.shared.image(for: key) {
            return cached
        }
        if let existing = inFlight[key] {
            return await existing.value
        }

        let task = Task.detached(priority: .utility) { () -> UIImage? in
            guard let (data, _) = try? await URLSession.shared.data(from: url),
                  !Task.isCancelled,
                  let raw = UIImage(data: data) else {
                return nil
            }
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
    @ViewBuilder var placeholder: () -> Placeholder

    @State private var loadedImage: UIImage?

    private var cacheKey: String? {
        guard let url else { return nil }
        return "\(url.absoluteString)#\(Int(targetSize.width))x\(Int(targetSize.height))"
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
            let img = await ImageFetchCoalescer.shared.fetch(url: url, key: key, pxSize: pxSize)
            guard !Task.isCancelled else { return }
            loadedImage = img
        }
    }
}
