import SwiftUI
import UIKit

nonisolated enum ArtworkColorExtractor {
    private final class PaletteBox: NSObject {
        let colors: [Color]
        init(_ colors: [Color]) { self.colors = colors }
    }

    private static let paletteCache: NSCache<NSNumber, PaletteBox> = {
        let cache = NSCache<NSNumber, PaletteBox>()
        cache.countLimit = 48
        return cache
    }()

    static let defaultPalette: [Color] = [
        Color(red: 0.98, green: 0.18, blue: 0.28),
        Color(red: 0.45, green: 0.16, blue: 0.65),
        Color(red: 0.12, green: 0.14, blue: 0.28),
        Color(red: 0.08, green: 0.08, blue: 0.12)
    ]

    static func extractPalette(from image: UIImage?) -> [Color] {
        guard let image, let cgImage = image.cgImage else {
            return defaultPalette
        }
        let key = NSNumber(value: ObjectIdentifier(image).hashValue)
        if let cached = paletteCache.object(forKey: key) {
            return cached.colors
        }

        let size = 12
        var pixels = [UInt8](repeating: 0, count: size * size * 4)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: &pixels,
            width: size,
            height: size,
            bitsPerComponent: 8,
            bytesPerRow: size * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return defaultPalette
        }

        ctx.interpolationQuality = .medium
        ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: size, height: size))

        // Sample 4 quadrants + center for rich multi-tone mesh colors
        let sampleCoords = [(2, 2), (9, 2), (2, 9), (9, 9), (5, 5), (6, 3)]
        var colors: [Color] = []

        for (x, y) in sampleCoords {
            let idx = (y * size + x) * 4
            let r = CGFloat(pixels[idx]) / 255.0
            let g = CGFloat(pixels[idx + 1]) / 255.0
            let b = CGFloat(pixels[idx + 2]) / 255.0

            var hue: CGFloat = 0
            var sat: CGFloat = 0
            var bri: CGFloat = 0
            var alpha: CGFloat = 0
            UIColor(red: r, green: g, blue: b, alpha: 1.0)
                .getHue(&hue, saturation: &sat, brightness: &bri, alpha: &alpha)

            // Keep colors vibrant yet dark enough for crisp white typography.
            // Avoid flat gray/muddy stops on white or monochrome covers by falling back to rich crimson tones.
            if sat < 0.14 {
                let fallbackColor = defaultPalette[colors.count % defaultPalette.count]
                colors.append(fallbackColor)
            } else {
                let tunedSat = min(max(sat * 1.35, 0.38), 0.96)
                let tunedBri = min(max(bri * 0.72, 0.16), 0.58)
                colors.append(Color(hue: hue, saturation: tunedSat, brightness: tunedBri))
            }
        }

        let resolved = colors.isEmpty ? defaultPalette : colors
        paletteCache.setObject(PaletteBox(resolved), forKey: key)
        return resolved
    }

    static func extractAccentColor(from image: UIImage?) -> Color {
        guard let cgImage = image?.cgImage else {
            return Color(red: 0.98, green: 0.176, blue: 0.282)
        }
        let size = 8
        var pixels = [UInt8](repeating: 0, count: size * size * 4)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: &pixels,
            width: size,
            height: size,
            bitsPerComponent: 8,
            bytesPerRow: size * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return Color(red: 0.98, green: 0.176, blue: 0.282)
        }
        ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: size, height: size))

        var bestHue: CGFloat = 0.95
        var bestSat: CGFloat = 0
        var bestScore: CGFloat = -1

        for i in 0..<(size * size) {
            let idx = i * 4
            let r = CGFloat(pixels[idx]) / 255.0
            let g = CGFloat(pixels[idx + 1]) / 255.0
            let b = CGFloat(pixels[idx + 2]) / 255.0
            var h: CGFloat = 0, s: CGFloat = 0, v: CGFloat = 0, a: CGFloat = 0
            UIColor(red: r, green: g, blue: b, alpha: 1.0).getHue(&h, saturation: &s, brightness: &v, alpha: &a)
            let score = s * min(v, 0.9)
            if score > bestScore && v > 0.2 {
                bestScore = score
                bestHue = h
                bestSat = s
            }
        }

        if bestSat < 0.15 {
            return Color(red: 0.98, green: 0.176, blue: 0.282)
        }
        return Color(hue: bestHue, saturation: min(max(bestSat, 0.55), 0.95), brightness: 0.92)
    }
}
