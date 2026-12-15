import SwiftUI

struct LyricsView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var activeIndex: Int? = nil
    @State private var userScrollUntil: Date = .distantPast
    @State private var showOffsetControls = false

    private var isUserScrolling: Bool {
        Date() < userScrollUntil
    }

    private var isLowPower: Bool {
        ProcessInfo.processInfo.isLowPowerModeEnabled
    }

    var body: some View {
        Group {
            if playerStore.isLoadingLyrics && playerStore.currentLyricsDocument == nil {
                ProgressView("Ищем текст…")
                    .tint(.white)
            } else if let doc = playerStore.currentLyricsDocument {
                switch doc.state {
                case .instrumental:
                    VStack(spacing: 12) {
                        Image(systemName: "waveform.path")
                            .font(.system(size: 34, weight: .light))
                            .foregroundStyle(.white.opacity(0.65))
                        Text("Инструментальная композиция")
                            .font(.headline)
                            .foregroundStyle(.white.opacity(0.85))
                        Text("Источник: \(doc.source)")
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.45))
                    }

                case .temporaryFailure:
                    VStack(spacing: 12) {
                        Image(systemName: "wifi.exclamationmark")
                            .font(.system(size: 32, weight: .light))
                            .foregroundStyle(.white.opacity(0.55))
                        Text("Не удалось загрузить текст")
                            .font(.headline)
                            .foregroundStyle(.white.opacity(0.8))
                        Button {
                            Haptics.light()
                            Task { await playerStore.loadLyricsForCurrentTrack(forceRefresh: true) }
                        } label: {
                            Text("Повторить")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 18)
                                .padding(.vertical, 8)
                                .background(Color.white.opacity(0.14), in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }

                case .notFound:
                    emptyLyricsView(allowRetry: true)

                case .found:
                    if doc.lines.isEmpty {
                        emptyLyricsView(allowRetry: true)
                    } else {
                        lyricsScrollContent(doc: doc)
                    }
                }
            } else {
                emptyLyricsView(allowRetry: false)
            }
        }
    }

    private func emptyLyricsView(allowRetry: Bool) -> some View {
        VStack(spacing: 10) {
            Image(systemName: "quote.bubble")
                .font(.largeTitle)
                .foregroundStyle(.white.opacity(0.4))
            Text("Текст не найден")
                .font(.headline)
                .foregroundStyle(.white.opacity(0.7))
            if allowRetry {
                Button {
                    Haptics.light()
                    Task { await playerStore.loadLyricsForCurrentTrack(forceRefresh: true) }
                } label: {
                    Text("Обновить")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.white.opacity(0.75))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 6)
                        .background(Color.white.opacity(0.10), in: Capsule())
                }
                .buttonStyle(.plain)
                .padding(.top, 4)
            }
        }
    }

    @ViewBuilder
    private func lyricsScrollContent(doc: FfiLyricsDocument) -> some View {
        let totalOffsetMs = Double(doc.providerOffsetMs) + Double(playerStore.lyricsUserOffsetMs)
        let isWordSyncedDoc = doc.syncType == .wordSynced

        ScrollViewReader { proxy in
            ZStack(alignment: .bottom) {
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 22) {
                        ForEach(Array(doc.lines.enumerated()), id: \.offset) { idx, line in
                            let isActive = (idx == activeIndex)
                            let isPast = activeIndex.map { idx < $0 } ?? false
                            let translated = playerStore.showLyricsTranslation && idx < playerStore.translatedLines.count
                                ? playerStore.translatedLines[idx]
                                : nil
                            let isBreak = line.isInstrumentalBreak || line.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty

                            Button {
                                if let ms = line.startMs {
                                    Haptics.light()
                                    userScrollUntil = .distantPast
                                    let targetSec = max(0, (Double(ms) - totalOffsetMs) / 1000.0)
                                    playerStore.seek(to: targetSec)
                                }
                            } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    if isBreak {
                                        VitrineBreakDots(isActive: isActive, reduceMotion: reduceMotion || isLowPower)
                                            .padding(.vertical, 4)
                                    } else if isActive && isWordSyncedDoc && !line.words.isEmpty {
                                        RealWordSyncLineView(
                                            words: line.words,
                                            lineEndMs: line.endMs ?? nextTimestamp(in: doc.lines, after: idx),
                                            totalOffsetMs: totalOffsetMs,
                                            audioEngine: audioEngine,
                                            fontSize: playerStore.lyricsFontSize,
                                            dimOpacity: playerStore.lyricsDimOpacity,
                                            glowEnabled: playerStore.lyricsGlowEnabled && !reduceMotion && !isLowPower,
                                            waveLift: (reduceMotion || isLowPower) ? 0 : playerStore.lyricsWaveLift,
                                            reduceMotion: reduceMotion || isLowPower
                                        )
                                    } else {
                                        Text(line.text)
                                            .font(.system(size: playerStore.lyricsFontSize, weight: .bold))
                                            .foregroundStyle(
                                                isActive
                                                    ? AtmospherePalette.primaryText
                                                    : isPast
                                                        ? AtmospherePalette.primaryText.opacity(max(playerStore.lyricsDimOpacity + 0.16, 0.56))
                                                        : AtmospherePalette.primaryText.opacity(max(playerStore.lyricsDimOpacity, 0.44))
                                            )
                                            .shadow(
                                                color: (isActive && playerStore.lyricsGlowEnabled && !reduceMotion && !isLowPower)
                                                    ? .white.opacity(0.28)
                                                    : .clear,
                                                radius: 8
                                            )
                                            .multilineTextAlignment(.leading)
                                            .frame(maxWidth: .infinity, alignment: .leading)
                                            .animation(reduceMotion ? nil : .easeOut(duration: 0.22), value: isActive)
                                    }

                                    if let translated, !translated.isEmpty, !isBreak {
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

                        // Metadata & manual sync offset footer
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(spacing: 10) {
                                Text("Источник: \(doc.source)")
                                    .font(.caption)
                                    .foregroundStyle(.white.opacity(0.45))

                                if doc.syncType == .lineSynced || doc.syncType == .wordSynced {
                                    Button {
                                        Haptics.light()
                                        withAnimation(.easeInOut(duration: 0.2)) {
                                            showOffsetControls.toggle()
                                        }
                                    } label: {
                                        HStack(spacing: 4) {
                                            Image(systemName: "timer")
                                            if playerStore.lyricsUserOffsetMs != 0 {
                                                Text(formatOffsetSec(playerStore.lyricsUserOffsetMs))
                                            } else {
                                                Text("Синхр.")
                                            }
                                        }
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(playerStore.lyricsUserOffsetMs != 0 ? playerStore.effectiveAccentColor : .white.opacity(0.55))
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 4)
                                        .background(Color.white.opacity(0.08), in: Capsule())
                                    }
                                    .buttonStyle(.plain)
                                }
                            }

                            if showOffsetControls {
                                offsetControlsBar
                            }
                        }
                        .padding(.top, 12)
                    }
                    .padding(.horizontal, 24)
                    .padding(.vertical, 32)
                }
                .simultaneousGesture(
                    DragGesture(minimumDistance: 6)
                        .onChanged { _ in
                            userScrollUntil = Date().addingTimeInterval(3.5)
                        }
                )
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

                if isUserScrolling, let activeIndex {
                    Button {
                        Haptics.light()
                        userScrollUntil = .distantPast
                        withAnimation(reduceMotion ? nil : .spring(response: 0.42, dampingFraction: 0.90)) {
                            proxy.scrollTo(activeIndex, anchor: .center)
                        }
                    } label: {
                        Label("К текущей строке", systemImage: "arrow.down.to.line")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 7)
                            .flowlySurface(in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .padding(.bottom, 10)
                    .transition(.opacity)
                }
            }
            .onChange(of: playerStore.currentTrack?.id) { _, _ in
                activeIndex = nil
                userScrollUntil = .distantPast
                showOffsetControls = false
            }
            .onChange(of: audioEngine.progress.currentTimeSec) { _, newSec in
                guard !playerStore.isLoadingTrack else { return }
                let effective = max(0, newSec * 1000.0 + totalOffsetMs)
                let ms = UInt64(effective)
                let next = activeLineIndex(lines: doc.lines, currentMs: ms)
                if next != activeIndex {
                    activeIndex = next
                    if let next, !isUserScrolling {
                        if reduceMotion || isLowPower {
                            proxy.scrollTo(next, anchor: .center)
                        } else {
                            withAnimation(.spring(response: 0.46, dampingFraction: 0.90)) {
                                proxy.scrollTo(next, anchor: .center)
                            }
                        }
                    }
                }
            }
            .onChange(of: playerStore.lyricsUserOffsetMs) { _, _ in
                let effective = max(0, audioEngine.progress.currentTimeSec * 1000.0 + Double(doc.providerOffsetMs) + Double(playerStore.lyricsUserOffsetMs))
                let next = activeLineIndex(lines: doc.lines, currentMs: UInt64(effective))
                if next != activeIndex {
                    activeIndex = next
                    if let next {
                        proxy.scrollTo(next, anchor: .center)
                    }
                }
            }
            .onAppear {
                let effective = max(0, audioEngine.progress.currentTimeSec * 1000.0 + totalOffsetMs)
                activeIndex = activeLineIndex(lines: doc.lines, currentMs: UInt64(effective))
                if let activeIndex {
                    proxy.scrollTo(activeIndex, anchor: .center)
                }
            }
        }
    }

    private var offsetControlsBar: some View {
        HStack(spacing: 12) {
            Button {
                Haptics.light()
                playerStore.adjustLyricsOffset(deltaMs: -250)
            } label: {
                Text("−0.25с")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.white.opacity(0.12), in: Capsule())
            }
            .buttonStyle(.plain)

            Text(formatOffsetSec(playerStore.lyricsUserOffsetMs))
                .font(.caption.monospacedDigit().weight(.semibold))
                .foregroundStyle(.white.opacity(0.85))
                .frame(minWidth: 54)

            Button {
                Haptics.light()
                playerStore.adjustLyricsOffset(deltaMs: 250)
            } label: {
                Text("+0.25с")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.white.opacity(0.12), in: Capsule())
            }
            .buttonStyle(.plain)

            if playerStore.lyricsUserOffsetMs != 0 {
                Button {
                    Haptics.light()
                    playerStore.resetLyricsOffset()
                } label: {
                    Text("Сброс")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.white.opacity(0.6))
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.vertical, 4)
    }

    private func formatOffsetSec(_ ms: Int32) -> String {
        let sec = Double(ms) / 1000.0
        return String(format: "%+.2fс", sec)
    }

    private func activeLineIndex(lines: [FfiLyricsLineV2], currentMs: UInt64) -> Int? {
        var best: Int?
        var bestTime: UInt64 = 0
        for (idx, line) in lines.enumerated() {
            if let t = line.startMs, t <= currentMs, t >= bestTime {
                bestTime = t
                best = idx
            }
        }
        return best
    }

    private func nextTimestamp(in lines: [FfiLyricsLineV2], after index: Int) -> UInt64? {
        guard let currentT = lines[index].startMs else { return nil }
        return lines[(index + 1)...].first(where: { ($0.startMs ?? 0) > currentT })?.startMs
    }
}

// MARK: - Genuine Word-Synced Karaoke Line View

private struct RealWordSyncLineView: View {
    let words: [FfiLyricsWord]
    let lineEndMs: UInt64?
    let totalOffsetMs: Double
    let audioEngine: AudioEngineManager
    let fontSize: Double
    let dimOpacity: Double
    let glowEnabled: Bool
    let waveLift: Double
    let reduceMotion: Bool

    private struct IndexedWord {
        let index: Int
        let word: FfiLyricsWord
    }

    /// Groups tokens that attach directly (contractions, apostrophes, hyphens, closing/opening punctuation)
    /// so `VitrineWrapLayout` never inserts artificial horizontal spacing inside a word or before punctuation.
    private var wordClusters: [[IndexedWord]] {
        var clusters: [[IndexedWord]] = []
        for (idx, word) in words.enumerated() {
            let item = IndexedWord(index: idx, word: word)
            if let lastCluster = clusters.last,
               let prev = lastCluster.last?.word.text,
               shouldAttachWithoutSpace(prev: prev, current: word.text) {
                clusters[clusters.count - 1].append(item)
            } else {
                clusters.append([item])
            }
        }
        return clusters
    }

    private func shouldAttachWithoutSpace(prev: String, current: String) -> Bool {
        guard let first = current.first, let prevLast = prev.last else { return false }
        let attachToPrevChars: Set<Character> = ["'", "’", "-", "—", ",", ".", "!", "?", ":", ";", ")", "]", "…", "%"]
        let attachToNextChars: Set<Character> = ["-", "(", "[", "«", "“"]
        if attachToPrevChars.contains(first) { return true }
        if attachToNextChars.contains(prevLast) { return true }
        // Contraction tail after apostrophe (e.g. "I'" + "m", "don'" + "t")
        if prevLast == "'" || prevLast == "’" { return true }
        return false
    }

    var body: some View {
        TimelineView(.animation(minimumInterval: reduceMotion ? 0.12 : 1.0 / 30.0, paused: !audioEngine.isPlaying)) { _ in
            let currentMs = max(0, audioEngine.liveCurrentTimeSec() * 1000.0 + totalOffsetMs)
            VitrineWrapLayout(horizontalSpacing: 6, verticalSpacing: 4) {
                ForEach(Array(wordClusters.enumerated()), id: \.offset) { _, cluster in
                    HStack(spacing: 0) {
                        ForEach(cluster, id: \.index) { item in
                            let idx = item.index
                            let word = item.word
                            let wStart = Double(word.startMs)
                            let wEnd: Double = {
                                if let end = word.endMs, end > word.startMs {
                                    return Double(end)
                                }
                                if idx + 1 < words.count {
                                    return Double(max(words[idx + 1].startMs, word.startMs + 120))
                                }
                                if let lineEndMs, lineEndMs > word.startMs {
                                    return Double(lineEndMs)
                                }
                                return wStart + 350
                            }()
                            let span = max(wEnd - wStart, 80)
                            let progress = min(max((currentMs - wStart) / span, 0.0), 1.0)

                            VitrineWordCell(
                                word: word.text,
                                progress: progress,
                                fontSize: fontSize,
                                dimOpacity: dimOpacity,
                                glowEnabled: glowEnabled,
                                waveLift: waveLift
                            )
                        }
                    }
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
        let lift = waveLift > 0 ? CGFloat(-waveLift * sin(progress * .pi * 0.5)) : 0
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
    let reduceMotion: Bool
    @State private var breathe = false

    var body: some View {
        HStack(spacing: 8) {
            ForEach(0..<3, id: \.self) { i in
                Circle()
                    .fill(.white.opacity(isActive ? (breathe && !reduceMotion ? 0.9 : 0.65) : 0.25))
                    .frame(width: 10, height: 10)
                    .scaleEffect(isActive && !reduceMotion ? (breathe ? 1.12 : 0.85) : 0.85)
                    .animation(
                        (isActive && !reduceMotion)
                            ? .easeInOut(duration: 1.1).repeatForever(autoreverses: true).delay(Double(i) * 0.22)
                            : .default,
                        value: breathe
                    )
            }
        }
        .onAppear {
            if isActive && !reduceMotion { breathe = true }
        }
        .onChange(of: isActive) { _, nowActive in
            breathe = nowActive && !reduceMotion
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
