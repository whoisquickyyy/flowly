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

struct CachedAsyncImage<Placeholder: View>: View {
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
            guard let url, let key = cacheKey else { return }
            if ImageMemoryCache.shared.image(for: key) != nil { return }
            let scale = UIScreen.main.scale
            let pxSize = CGSize(width: targetSize.width * scale, height: targetSize.height * scale)
            let img: UIImage? = await Task.detached(priority: .utility) {
                guard let (data, _) = try? await URLSession.shared.data(from: url),
                      let raw = UIImage(data: data) else { return nil }
                if let thumb = await raw.byPreparingThumbnail(ofSize: pxSize) {
                    return thumb
                }
                return raw
            }.value
            if let img {
                ImageMemoryCache.shared.insert(img, for: key)
                loadedImage = img
            }
        }
    }
}
