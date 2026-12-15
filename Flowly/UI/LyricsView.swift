import SwiftUI

struct LyricsView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @State private var activeIndex: Int? = nil

    var body: some View {
        Group {
            if playerStore.isLoadingLyrics {
                ProgressView("Ищем текст…")
                    .tint(.white)
            } else if let lyrics = playerStore.currentLyrics, !lyrics.lines.isEmpty {
                ScrollViewReader { proxy in
                    ScrollView(showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 22) {
                            ForEach(Array(lyrics.lines.enumerated()), id: \.offset) { idx, line in
                                let isActive = (idx == activeIndex)
                                let isPast = activeIndex.map { idx < $0 } ?? false
                                let translated = playerStore.showLyricsTranslation && idx < playerStore.translatedLines.count
                                    ? playerStore.translatedLines[idx]
                                    : nil

                                Button {
                                    if let ms = line.timeMs {
                                        Haptics.light()
                                        playerStore.seek(to: Double(ms) / 1000.0)
                                    }
                                } label: {
                                    VStack(alignment: .leading, spacing: 6) {
                                        if line.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                            VitrineBreakDots(isActive: isActive)
                                                .padding(.vertical, 4)
                                        } else if isActive {
                                            VitrineKaraokeLineView(
                                                text: line.text,
                                                startMs: line.timeMs,
                                                nextStartMs: nextTimestamp(in: lyrics.lines, after: idx),
                                                audioEngine: audioEngine,
                                                fontSize: playerStore.lyricsFontSize,
                                                dimOpacity: playerStore.lyricsDimOpacity,
                                                glowEnabled: playerStore.lyricsGlowEnabled,
                                                waveLift: playerStore.lyricsWaveLift
                                            )
                                        } else {
                                            Text(line.text)
                                                .font(.system(size: playerStore.lyricsFontSize, weight: .bold))
                                                .foregroundStyle(
                                                    isPast
                                                        ? AtmospherePalette.primaryText.opacity(max(playerStore.lyricsDimOpacity + 0.16, 0.56))
                                                        : AtmospherePalette.primaryText.opacity(max(playerStore.lyricsDimOpacity, 0.44))
                                                )
                                                .multilineTextAlignment(.leading)
                                                .frame(maxWidth: .infinity, alignment: .leading)
                                        }

                                        if let translated, !translated.isEmpty,
                                           !line.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                            Text(translated)
                                                .font(.subheadline.weight(.medium))
                                                .foregroundStyle(isActive ? .white.opacity(0.88) : .white.opacity(0.45))
                                                .multilineTextAlignment(.leading)
                                        }
                                    }
                                }
                                .buttonStyle(.plain)
                                .id(idx)
                            }

                            Text("Источник: \(lyrics.source)")
                                .font(.caption)
                                .foregroundStyle(.white.opacity(0.45))
                                .padding(.top, 12)
                        }
                        .padding(.horizontal, 24)
                        .padding(.vertical, 32)
                    }
                    .mask(
                        LinearGradient(
                            stops: [
                                .init(color: .clear, location: 0.0),
                                .init(color: .black, location: 0.10),
                                .init(color: .black, location: 0.88),
                                .init(color: .clear, location: 1.0)
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
                    .onChange(of: playerStore.currentTrack?.id) { _, _ in
                        activeIndex = nil
                    }
                    .onChange(of: audioEngine.progress.currentTimeSec) { _, newSec in
                        guard !playerStore.isLoadingTrack else { return }
                        let ms = UInt64(max(newSec * 1000, 0))
                        let next = activeLineIndex(lines: lyrics.lines, currentMs: ms)
                        if next != activeIndex {
                            activeIndex = next
                            if let next {
                                withAnimation(.spring(response: 0.46, dampingFraction: 0.90)) {
                                    proxy.scrollTo(next, anchor: .center)
                                }
                            }
                        }
                    }
                    .onAppear {
                        let ms = UInt64(max(audioEngine.progress.currentTimeSec * 1000, 0))
                        activeIndex = activeLineIndex(lines: lyrics.lines, currentMs: ms)
                        if let activeIndex {
                            proxy.scrollTo(activeIndex, anchor: .center)
                        }
                    }
                }
            } else {
                VStack(spacing: 10) {
                    Image(systemName: "quote.bubble")
                        .font(.largeTitle)
                        .foregroundStyle(.white.opacity(0.4))
                    Text("Текст не найден")
                        .font(.headline)
                        .foregroundStyle(.white.opacity(0.7))
                }
            }
        }
    }

    private func activeLineIndex(lines: [FfiLyricsLine], currentMs: UInt64) -> Int? {
        var best: Int?
        var bestTime: UInt64 = 0
        for (idx, line) in lines.enumerated() {
            if let t = line.timeMs, t <= currentMs, t >= bestTime {
                bestTime = t
                best = idx
            }
        }
        return best
    }

    private func nextTimestamp(in lines: [FfiLyricsLine], after index: Int) -> UInt64? {
        guard let currentT = lines[index].timeMs else { return nil }
        return lines[(index + 1)...].first(where: { ($0.timeMs ?? 0) > currentT })?.timeMs
    }
}

// MARK: - Vitrine Karaoke Timing & Word-by-Word View

private struct VitrineTimedWord: Identifiable {
    let id: Int
    let text: String
    let startMs: Double
    let endMs: Double
}

private enum VitrineKaraokeTiming {
    // Exact constants from Vitrine (KaraokeTiming.m)
    static let lineBaseMs: Double = 350
    static let msPerLetter: Double = 75
    static let minGapShare: Double = 0.6
    static let maxStretch: Double = 1.8
    static let wordWeight: Double = 2

    static func splitWords(text: String, startMs: UInt64?, nextStartMs: UInt64?) -> [VitrineTimedWord] {
        let rawWords = text.split(whereSeparator: { $0.isWhitespace }).map(String.init)
        guard !rawWords.isEmpty else { return [] }

        let start = startMs.map(Double.init) ?? 0
        let totalLetters = rawWords.reduce(0) { $0 + $1.count }
        let estimated = lineBaseMs + Double(totalLetters) * msPerLetter

        let gap: Double
        if let next = nextStartMs.map(Double.init), next > start {
            gap = next - start
        } else {
            gap = estimated
        }

        let sungDuration = min(gap, max(gap * minGapShare, min(estimated * maxStretch, gap)))
        let weights = rawWords.map { Double($0.count) + wordWeight }
        let totalWeight = max(weights.reduce(0, +), 1)

        var cursor = start
        return rawWords.enumerated().map { idx, word in
            let share = (weights[idx] / totalWeight) * sungDuration
            let wStart = cursor
            let wEnd = cursor + max(share, 120)
            cursor = wEnd
            return VitrineTimedWord(id: idx, text: word, startMs: wStart, endMs: wEnd)
        }
    }
}

private struct VitrineKaraokeLineView: View {
    let text: String
    let startMs: UInt64?
    let nextStartMs: UInt64?
    let audioEngine: AudioEngineManager
    let fontSize: Double
    let dimOpacity: Double
    let glowEnabled: Bool
    let waveLift: Double

    private var timedWords: [VitrineTimedWord] {
        VitrineKaraokeTiming.splitWords(text: text, startMs: startMs, nextStartMs: nextStartMs)
    }

    var body: some View {
        let words = timedWords
        TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: !audioEngine.isPlaying)) { _ in
            let currentMs = audioEngine.liveCurrentTimeSec() * 1000.0
            VitrineWrapLayout(horizontalSpacing: 7, verticalSpacing: 4) {
                ForEach(words) { item in
                    let p: Double = {
                        guard startMs != nil else { return 1.0 }
                        let span = max(item.endMs - item.startMs, 80)
                        return min(max((currentMs - item.startMs) / span, 0.0), 1.0)
                    }()

                    VitrineWordCell(
                        word: item.text,
                        progress: p,
                        fontSize: fontSize,
                        dimOpacity: dimOpacity,
                        glowEnabled: glowEnabled,
                        waveLift: waveLift
                    )
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct VitrineWordCell: View {
    let word: String
    let progress: Double
    let fontSize: Double
    let dimOpacity: Double
    let glowEnabled: Bool
    let waveLift: Double

    var body: some View {
        let lift = CGFloat(-waveLift * sin(progress * .pi * 0.5))
        let isGlowing = glowEnabled && progress > 0.05 && progress < 0.98

        Text(word)
            .font(.system(size: fontSize, weight: .bold))
            .foregroundStyle(wordFillStyle)
            .shadow(color: isGlowing ? .white.opacity(0.45) : .clear, radius: isGlowing ? 7 : 0)
            .offset(y: lift)
    }

    private var wordFillStyle: AnyShapeStyle {
        if progress <= 0.001 {
            return AnyShapeStyle(Color.white.opacity(dimOpacity))
        }
        if progress >= 0.999 {
            return AnyShapeStyle(Color.white)
        }
        let feather = 0.12
        let stop0 = max(0, progress * (1.0 + feather) - feather)
        let stop1 = min(1, stop0 + feather)
        return AnyShapeStyle(
            LinearGradient(
                stops: [
                    .init(color: .white, location: stop0),
                    .init(color: .white.opacity(dimOpacity), location: stop1)
                ],
                startPoint: .leading,
                endPoint: .trailing
            )
        )
    }
}

private struct VitrineBreakDots: View {
    let isActive: Bool
    @State private var breathe = false

    var body: some View {
        HStack(spacing: 8) {
            ForEach(0..<3, id: \.self) { i in
                Circle()
                    .fill(.white.opacity(isActive ? (breathe ? 0.9 : 0.45) : 0.25))
                    .frame(width: 10, height: 10)
                    .scaleEffect(isActive ? (breathe ? 1.12 : 0.85) : 0.85)
                    .animation(
                        isActive
                            ? .easeInOut(duration: 1.1).repeatForever(autoreverses: true).delay(Double(i) * 0.22)
                            : .default,
                        value: breathe
                    )
            }
        }
        .onAppear {
            if isActive { breathe = true }
        }
        .onChange(of: isActive) { _, nowActive in
            breathe = nowActive
        }
    }
}

private struct VitrineWrapLayout: Layout {
    var horizontalSpacing: CGFloat = 6
    var verticalSpacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > maxWidth {
                x = 0
                y += rowHeight + verticalSpacing
                rowHeight = 0
            }
            x += size.width + horizontalSpacing
            rowHeight = max(rowHeight, size.height)
        }
        return CGSize(width: maxWidth.isFinite ? maxWidth : x, height: y + rowHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        var y = bounds.minY
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX {
                x = bounds.minX
                y += rowHeight + verticalSpacing
                rowHeight = 0
            }
            subview.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + horizontalSpacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
