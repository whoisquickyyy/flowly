import SwiftUI

struct AnimatedMeshBackdrop: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let artwork: UIImage?
    var animate: Bool = true
    @State private var palette: [Color] = ArtworkColorExtractor.defaultPalette

    var body: some View {
        Group {
            if #available(iOS 18.0, *) {
                if animate && !reduceMotion {
                    MeshTimelineView(palette: palette)
                } else {
                    StaticMeshView(palette: palette)
                }
            } else {
                FallbackBackdropView(artwork: artwork, palette: palette)
            }
        }
        .ignoresSafeArea()
        .task(id: artwork) {
            let extracted = await Task.detached(priority: .userInitiated) {
                ArtworkColorExtractor.extractPalette(from: artwork)
            }.value
            withAnimation(.easeInOut(duration: 0.9)) {
                palette = extracted
            }
        }
    }
}

@available(iOS 18.0, *)
private struct StaticMeshView: View {
    let palette: [Color]

    var body: some View {
        let c0 = palette[safe: 0] ?? .black
        let c1 = palette[safe: 1] ?? c0
        let c2 = palette[safe: 2] ?? c1
        let c3 = palette[safe: 3] ?? c0
        let c4 = palette[safe: 4] ?? c2
        let c5 = palette[safe: 5] ?? c1

        MeshGradient(
            width: 3,
            height: 3,
            points: [
                [0.0, 0.0], [0.5, 0.0], [1.0, 0.0],
                [0.0, 0.5], [0.5, 0.5], [1.0, 0.5],
                [0.0, 1.0], [0.5, 1.0], [1.0, 1.0]
            ],
            colors: [
                c0, c1, c2,
                c3, c4, c5,
                c2.opacity(0.7), c3.opacity(0.6), c0.opacity(0.7)
            ]
        )
        .overlay(Color.black.opacity(0.28))
    }
}

@available(iOS 18.0, *)
private struct MeshTimelineView: View {
    let palette: [Color]

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 15.0)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            let c0 = palette[safe: 0] ?? .black
            let c1 = palette[safe: 1] ?? c0
            let c2 = palette[safe: 2] ?? c1
            let c3 = palette[safe: 3] ?? c0
            let c4 = palette[safe: 4] ?? c2
            let c5 = palette[safe: 5] ?? c1

            // Only move inner control point; keep all border points pinned to 0.0 / 1.0
            let cx = Float(0.5 + 0.22 * sin(t * 0.45))
            let cy = Float(0.5 + 0.20 * cos(t * 0.37))

            MeshGradient(
                width: 3,
                height: 3,
                points: [
                    [0.0, 0.0], [0.5, 0.0], [1.0, 0.0],
                    [0.0, 0.5], [cx, cy],   [1.0, 0.5],
                    [0.0, 1.0], [0.5, 1.0], [1.0, 1.0]
                ],
                colors: [
                    c0, c1, c2,
                    c3, c4, c5,
                    c2.opacity(0.75), c3.opacity(0.65), c1.opacity(0.75)
                ]
            )
            .overlay {
                LinearGradient(
                    colors: [.black.opacity(0.18), .black.opacity(0.45)],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
        }
    }
}

private struct FallbackBackdropView: View {
    let artwork: UIImage?
    let palette: [Color]

    var body: some View {
        GeometryReader { geo in
            ZStack {
                Color.black
                LinearGradient(
                    colors: [palette.first ?? Color.flowlyAccent, palette.dropFirst().first ?? .black, .black],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                if let artwork {
                    Image(uiImage: artwork)
                        .resizable()
                        .scaledToFill()
                        .frame(width: geo.size.width, height: geo.size.height)
                        .blur(radius: 70)
                        .scaleEffect(1.3)
                        .opacity(0.4)
                }
            }
            .clipped()
        }
    }
}

private extension Array {
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
