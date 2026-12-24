import SwiftUI
import UIKit

// MARK: - Atmosphere Artwork Layer

enum AtmosphereArtworkSource: Equatable {
    case uiImage(UIImage)
    case url(URL)
    case asset(String)
    case none

    static func == (lhs: AtmosphereArtworkSource, rhs: AtmosphereArtworkSource) -> Bool {
        switch (lhs, rhs) {
        case let (.uiImage(a), .uiImage(b)):
            return a === b
        case let (.url(a), .url(b)):
            return a == b
        case let (.asset(a), .asset(b)):
            return a == b
        case (.none, .none):
            return true
        default:
            return false
        }
    }
}

/// Reusable artistic image layer that dissolves real artist photos, album covers,
/// or local assets seamlessly into the atmospheric background while preserving natural colors.
struct AtmosphereArtworkLayer: View {
    let source: AtmosphereArtworkSource
    var tintColor: Color = AtmospherePalette.primaryAccent
    var opacity: Double = 0.24
    var saturation: Double = 0.82
    var contrast: Double = 1.10
    var alignment: Alignment = .topTrailing
    var fadeToColor: Color = AtmospherePalette.oledBlack

    var body: some View {
        GeometryReader { geo in
            ZStack {
                contentView(in: geo.size)
                    // Artistic framing & selective blur to dissolve sharp cover text/logos into pure mood
                    .scaleEffect(1.36, anchor: .topTrailing)
                    .offset(x: geo.size.width * 0.08, y: -geo.size.height * 0.04)
                    .blur(radius: 14)
                    .saturation(saturation)
                    .contrast(contrast)
                    .opacity(opacity)
                    .mask {
                        ZStack {
                            // Vertical dissolve into OLED Black
                            LinearGradient(
                                stops: [
                                    .init(color: .white.opacity(0.75), location: 0.0),
                                    .init(color: .white.opacity(0.60), location: 0.24),
                                    .init(color: .clear, location: 0.52)
                                ],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                            // Off-center cinematic spotlight mask
                            RadialGradient(
                                stops: [
                                    .init(color: .white, location: 0.02),
                                    .init(color: .white.opacity(0.55), location: 0.36),
                                    .init(color: .clear, location: 0.82)
                                ],
                                center: radialCenter,
                                startRadius: 6,
                                endRadius: max(geo.size.width, geo.size.height) * 0.50
                            )
                            .blendMode(.multiply)
                        }
                        .compositingGroup()
                    }
                    .overlay {
                        // Deep vignette so edges & bottom stay pure OLED Black
                        LinearGradient(
                            stops: [
                                .init(color: fadeToColor.opacity(0.42), location: 0.0),
                                .init(color: .clear, location: 0.14),
                                .init(color: fadeToColor.opacity(0.68), location: 0.40),
                                .init(color: fadeToColor, location: 0.58)
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped()
        }
        .allowsHitTesting(false)
        .animation(AtmosphereMotion.backdropTransition, value: source)
    }

    private var radialCenter: UnitPoint {
        switch alignment {
        case .topTrailing: return UnitPoint(x: 0.78, y: 0.24)
        case .topLeading: return UnitPoint(x: 0.22, y: 0.24)
        case .top: return UnitPoint(x: 0.50, y: 0.22)
        default: return UnitPoint(x: 0.50, y: 0.42)
        }
    }

    @ViewBuilder
    private func contentView(in size: CGSize) -> some View {
        switch source {
        case .uiImage(let img):
            Image(uiImage: img)
                .resizable()
                .scaledToFill()
                .frame(width: size.width, height: size.height, alignment: alignment)
                .transition(.opacity)
        case .url(let url):
            CachedAsyncImage(url: url, targetSize: CGSize(width: min(size.width, 480), height: min(size.height, 480))) {
                ambientFallback(size: size)
            }
            .frame(width: size.width, height: size.height, alignment: alignment)
            .transition(.opacity)
        case .asset(let name):
            Image(name)
                .resizable()
                .scaledToFill()
                .frame(width: size.width, height: size.height, alignment: alignment)
                .transition(.opacity)
        case .none:
            ambientFallback(size: size)
        }
    }

    private func ambientFallback(size: CGSize) -> some View {
        RadialGradient(
            colors: [
                tintColor.opacity(0.32),
                tintColor.opacity(0.08),
                .clear
            ],
            center: radialCenter,
            startRadius: 12,
            endRadius: max(size.width, size.height) * 0.65
        )
    }
}

// MARK: - Unified Atmosphere Background

private struct AtmospherePausedKey: EnvironmentKey {
    static let defaultValue: Bool = false
}

extension EnvironmentValues {
    var atmosphereAnimationsPaused: Bool {
        get { self[AtmospherePausedKey.self] }
        set { self[AtmospherePausedKey.self] = newValue }
    }
}

struct AtmosphereBackground: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.atmosphereAnimationsPaused) private var envPaused
    @Environment(\.flowlyVisualStyle) private var visualStyle

    var mode: AtmosphereMode = .auto
    var intensity: AtmosphereIntensity = .high
    var timeOfDay: AtmosphereTimeOfDay = .current()
    var coverPalette: [Color] = ArtworkColorExtractor.defaultPalette
    var accent: Color = AtmospherePalette.primaryAccent
    var artworkSource: AtmosphereArtworkSource = .none
    var oledEnabled: Bool = false
    var grainEnabled: Bool = true
    var isVisible: Bool = true
    var showWaves: Bool = true
    /// 1.0 at Hero top -> 0.04 when scrolled into lower sections
    var scrollAttenuation: Double = 1.0

    private var baseColor: Color {
        AtmospherePalette.oledBlack
    }

    private var clampedAttenuation: Double {
        min(max(scrollAttenuation, 0.0), 1.0)
    }

    private var primaryLightColor: Color {
        switch mode {
        case .minimal:
            return baseColor
        case .timeOfDay, .manual:
            return timeOfDay.ambientColors.first ?? accent
        case .cover:
            return coverPalette.first ?? accent
        case .auto:
            // Keep rich accent/time-of-day highlight without muddy brown mixing
            return timeOfDay == .night ? accent : (timeOfDay.ambientColors.first ?? accent)
        }
    }

    private var secondaryLightColor: Color {
        switch mode {
        case .minimal:
            return baseColor
        case .timeOfDay, .manual:
            return timeOfDay.ambientColors.dropFirst().first ?? accent
        case .cover:
            return coverPalette.dropFirst().first ?? accent
        case .auto:
            return coverPalette.first ?? timeOfDay.ambientColors.dropFirst().first ?? accent
        }
    }

    private var isAnimationPaused: Bool {
        reduceMotion
            || envPaused
            || !isVisible
            || scenePhase != .active
            || visualStyle == .classic
            || PerformanceCoordinator.shared.shouldPauseDecorativeAnimations
            || mode == .minimal
            || intensity == .low
            || clampedAttenuation < 0.08
    }

    var body: some View {
        ZStack {
            baseColor

            if mode != .minimal, clampedAttenuation > 0.01 {
                // Layer 1: Local cinematic spotlighting anchored to top & hero
                localCinematicLighting
                    .opacity((reduceTransparency ? intensity.glowOpacity * 0.55 : intensity.glowOpacity * 0.78) * clampedAttenuation)

                // Layer 2: Natural-color artwork dissolving into OLED Black
                if artworkSource != .none, intensity != .low {
                    AtmosphereArtworkLayer(
                        source: artworkSource,
                        tintColor: accent,
                        opacity: intensity.artworkOpacity * 0.62 * clampedAttenuation,
                        alignment: .topTrailing,
                        fadeToColor: baseColor
                    )
                }

                // Layer 3: Expressive organic light waves (disabled in Classic mode)
                if showWaves, visualStyle != .classic, intensity.waveOpacity > 0 {
                    AtmosphereLightWaves(
                        accent: accent,
                        secondary: secondaryLightColor,
                        paused: isAnimationPaused
                    )
                    .opacity(min(intensity.waveOpacity * 1.35, 0.85) * clampedAttenuation)
                }

                // Layer 4: Subtle cached film grain (disabled in Classic mode)
                if grainEnabled, visualStyle != .classic, !reduceTransparency {
                    AtmosphereGrainOverlay()
                        .opacity((intensity == .high ? 0.036 : 0.020) * clampedAttenuation)
                }
            }
        }
        .ignoresSafeArea()
        .animation(AtmosphereMotion.backdropTransition, value: accent)
        .animation(AtmosphereMotion.backdropTransition, value: mode)
    }

    @ViewBuilder
    private var localCinematicLighting: some View {
        let primary = primaryLightColor
        let secondary = secondaryLightColor

        ZStack {
            // Top-left deep crimson/time-of-day glow
            RadialGradient(
                stops: [
                    .init(color: primary.opacity(0.46), location: 0.0),
                    .init(color: primary.opacity(0.16), location: 0.42),
                    .init(color: .clear, location: 0.82)
                ],
                center: UnitPoint(x: 0.14, y: 0.06),
                startRadius: 10,
                endRadius: 310
            )

            // Hero right-side organic light pool behind "Моя волна"
            RadialGradient(
                stops: [
                    .init(color: accent.opacity(0.42), location: 0.0),
                    .init(color: secondary.opacity(0.18), location: 0.44),
                    .init(color: .clear, location: 0.85)
                ],
                center: UnitPoint(x: 0.84, y: 0.25),
                startRadius: 16,
                endRadius: 340
            )

            // Vertical OLED Black floor mask ensuring lower half stays pure #000000
            LinearGradient(
                stops: [
                    .init(color: .clear, location: 0.0),
                    .init(color: baseColor.opacity(0.55), location: 0.46),
                    .init(color: baseColor, location: 0.72)
                ],
                startPoint: .top,
                endPoint: .bottom
            )
        }
    }
}

// MARK: - Volumetric Organic Light Streams (Silk / Smoke Glow)

struct AtmosphereLightWaves: View {
    let accent: Color
    let secondary: Color
    var paused: Bool = false

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / AtmosphereMotion.waveFPS, paused: paused)) { context in
            let t = paused ? 1.2 : context.date.timeIntervalSinceReferenceDate
            ZStack {
                // Broad atmospheric smoke/nebula stream
                Canvas(rendersAsynchronously: true) { ctx, size in
                    drawVolumetricStream(
                        in: &ctx,
                        size: size,
                        phase: t * 0.16,
                        yCenter: size.height * 0.28,
                        amplitude: 34,
                        thickness: 84,
                        color: accent.opacity(0.38)
                    )
                    drawVolumetricStream(
                        in: &ctx,
                        size: size,
                        phase: t * 0.12 + 2.1,
                        yCenter: size.height * 0.33,
                        amplitude: 40,
                        thickness: 62,
                        color: secondary.opacity(0.28)
                    )
                }
                .blur(radius: 26)

                // Mid-layer translucent silk flow
                Canvas(rendersAsynchronously: true) { ctx, size in
                    drawVolumetricStream(
                        in: &ctx,
                        size: size,
                        phase: t * 0.18 + 0.7,
                        yCenter: size.height * 0.30,
                        amplitude: 26,
                        thickness: 34,
                        color: accent.opacity(0.42)
                    )
                    drawVolumetricStream(
                        in: &ctx,
                        size: size,
                        phase: t * 0.14 + 3.4,
                        yCenter: size.height * 0.27,
                        amplitude: 22,
                        thickness: 20,
                        color: Color.white.opacity(0.14)
                    )
                }
                .blur(radius: 13)
                .blendMode(.plusLighter)
            }
            .drawingGroup(opaque: false)
        }
        .allowsHitTesting(false)
    }

    private func drawVolumetricStream(
        in ctx: inout GraphicsContext,
        size: CGSize,
        phase: Double,
        yCenter: CGFloat,
        amplitude: CGFloat,
        thickness: CGFloat,
        color: Color
    ) {
        var path = Path()
        let steps = 24
        let dx = size.width / CGFloat(steps)

        for i in 0...steps {
            let x = CGFloat(i) * dx
            let norm = Double(x / max(size.width, 1))
            // Asymmetric multi-harmonic organic drift (avoids regular sine look)
            let drift1 = sin(norm * .pi * 1.45 + phase) * amplitude
            let drift2 = cos(norm * .pi * 2.35 - phase * 0.65) * (amplitude * 0.45)
            let tilt = CGFloat(norm - 0.5) * -28.0
            let y = yCenter + CGFloat(drift1 + drift2) + tilt
            if i == 0 {
                path.move(to: CGPoint(x: x, y: y))
            } else {
                path.addLine(to: CGPoint(x: x, y: y))
            }
        }

        ctx.stroke(
            path,
            with: .linearGradient(
                Gradient(colors: [.clear, color.opacity(0.55), color, color.opacity(0.45), .clear]),
                startPoint: CGPoint(x: 0, y: yCenter),
                endPoint: CGPoint(x: size.width, y: yCenter)
            ),
            style: StrokeStyle(
                lineWidth: thickness,
                lineCap: .round,
                lineJoin: .round
            )
        )
    }
}

// MARK: - Cached Film Grain Overlay

struct AtmosphereGrainOverlay: View {
    @State private var grainImage: UIImage? = AtmosphereGrainCache.shared.cachedTile

    var body: some View {
        Group {
            if let grainImage {
                Image(uiImage: grainImage)
                    .resizable(resizingMode: .tile)
                    .blendMode(.overlay)
            }
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .task {
            if grainImage == nil {
                let generated = await Task.detached(priority: .utility) {
                    AtmosphereGrainCache.shared.getOrCreateTile()
                }.value
                grainImage = generated
            }
        }
    }
}

private final class AtmosphereGrainCache: @unchecked Sendable {
    static let shared = AtmosphereGrainCache()
    private let lock = NSLock()
    private var tile: UIImage?

    var cachedTile: UIImage? {
        lock.lock()
        defer { lock.unlock() }
        return tile
    }

    func getOrCreateTile() -> UIImage {
        lock.lock()
        if let existing = tile {
            lock.unlock()
            return existing
        }
        lock.unlock()

        let size = 128
        var bytes = [UInt8](repeating: 0, count: size * size * 4)
        var seed: UInt64 = 0x5EED_F107_A730_5991
        for i in stride(from: 0, to: bytes.count, by: 4) {
            seed = seed &* 6364136223846793005 &+ 1442695040888963407
            let v = UInt8((seed >> 56) & 0xFF)
            bytes[i] = v
            bytes[i + 1] = v
            bytes[i + 2] = v
            bytes[i + 3] = 255
        }

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let image: UIImage
        if let ctx = CGContext(
            data: &bytes,
            width: size,
            height: size,
            bitsPerComponent: 8,
            bytesPerRow: size * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ), let cg = ctx.makeImage() {
            image = UIImage(cgImage: cg)
        } else {
            image = UIImage()
        }

        lock.lock()
        tile = image
        lock.unlock()
        return image
    }
}

// MARK: - Helpers

private extension Array {
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}

extension Color {
    func blend(with other: Color, amount: Double) -> Color {
        let clamped = min(max(amount, 0), 1)
        let u1 = UIColor(self)
        let u2 = UIColor(other)
        var r1: CGFloat = 0, g1: CGFloat = 0, b1: CGFloat = 0, a1: CGFloat = 0
        var r2: CGFloat = 0, g2: CGFloat = 0, b2: CGFloat = 0, a2: CGFloat = 0
        u1.getRed(&r1, green: &g1, blue: &b1, alpha: &a1)
        u2.getRed(&r2, green: &g2, blue: &b2, alpha: &a2)
        return Color(
            red: Double(r1 + (r2 - r1) * clamped),
            green: Double(g1 + (g2 - g1) * clamped),
            blue: Double(b1 + (b2 - b1) * clamped),
            opacity: Double(a1 + (a2 - a1) * clamped)
        )
    }
}
