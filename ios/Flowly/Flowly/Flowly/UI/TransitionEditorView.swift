import SwiftUI

struct TransitionEditorView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    let contextId: String
    let fromTrack: FfiTrack
    let toTrack: FfiTrack

    @State private var rule: TransitionRule
    @State private var fromAnalysis: TrackAudioAnalysis?
    @State private var toAnalysis: TrackAudioAnalysis?
    @State private var fromURL: URL?
    @State private var toURL: URL?
    @State private var isLoadingAudio = true
    @State private var isPreviewing = false
    @State private var previewStartDate: Date?
    @State private var previewTotalDuration: Double = 8.0
    @State private var previewTask: Task<Void, Never>?
    @State private var dragStartOutShift: Double?
    @State private var dragStartInShift: Double?
    @State private var resumeTrack: FfiTrack?
    @State private var resumeTimeSec: Double = 0
    @State private var resumeWasPlaying: Bool = false

    init(contextId: String, fromTrack: FfiTrack, toTrack: FfiTrack) {
        self.contextId = contextId
        self.fromTrack = fromTrack
        self.toTrack = toTrack
        let existing = TransitionStore.shared.rule(contextId: contextId, from: fromTrack.id, to: toTrack.id)
        _rule = State(initialValue: existing ?? TransitionRule.defaultRule(contextId: contextId, from: fromTrack.id, to: toTrack.id))
    }

    private var avgBpm: Double {
        let b1 = fromAnalysis?.bpm ?? 124
        let b2 = toAnalysis?.bpm ?? b1
        return (b1 + b2) / 2.0
    }

    private var outCueSec: Double {
        let dur = max(Double(fromTrack.durationSec), 20)
        let fade = rule.durationSec(bpm: avgBpm)
        return max(0, dur - fade + rule.outShiftSec)
    }

    var body: some View {
        NavigationStack {
            ZStack {
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: .low,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.brandAccentColor,
                    oledEnabled: true,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )

                VStack(spacing: 14) {
                    // Track A (Outgoing)
                    trackHeaderRow(
                        track: fromTrack,
                        bpm: fromAnalysis?.bpm,
                        cueLabel: "Выход \(formatSec(outCueSec))",
                        badgeColor: Color.flowlySpotifyGreen
                    )
                    .padding(.horizontal, FlowlyTokens.pageMargin)

                    // Dual Waveform & Automation Curves Editor
                    waveformEditorCard
                        .padding(.horizontal, 14)

                    // Track B (Incoming)
                    trackHeaderRow(
                        track: toTrack,
                        bpm: toAnalysis?.bpm,
                        cueLabel: "Вход \(formatSec(rule.inShiftSec))",
                        badgeColor: playerStore.effectiveAccentColor
                    )
                    .padding(.horizontal, FlowlyTokens.pageMargin)

                    Spacer(minLength: 4)

                    // Bottom Controls: Volume / EQ / Effects
                    HStack(spacing: 10) {
                        controlMenu(
                            label: "Громкость",
                            value: rule.volumeCurve.rawValue,
                            color: Color(red: 0.42, green: 0.72, blue: 0.96)
                        ) {
                            ForEach(TransitionVolumeCurve.allCases) { curve in
                                Button(curve.rawValue) {
                                    rule.volumeCurve = curve
                                    restartPreviewIfActive()
                                }
                            }
                        }

                        controlMenu(
                            label: "EQ",
                            value: rule.eqMode.rawValue,
                            color: Color(red: 0.95, green: 0.78, blue: 0.30)
                        ) {
                            ForEach(TransitionEqMode.allCases) { mode in
                                Button(mode.rawValue) {
                                    rule.eqMode = mode
                                    restartPreviewIfActive()
                                }
                            }
                        }

                        controlMenu(
                            label: "Эффект",
                            value: rule.effectMode.rawValue,
                            color: Color(red: 0.85, green: 0.45, blue: 0.95)
                        ) {
                            ForEach(TransitionEffectMode.allCases) { fx in
                                Button(fx.rawValue) {
                                    rule.effectMode = fx
                                    restartPreviewIfActive()
                                }
                            }
                        }

                        controlMenu(
                            label: "BPM",
                            value: rule.effectiveBpmMode.rawValue,
                            color: Color.flowlySpotifyGreen
                        ) {
                            ForEach(TransitionBpmMode.allCases) { mode in
                                Button(mode.rawValue) {
                                    rule.bpmMode = mode
                                    restartPreviewIfActive()
                                }
                            }
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)

                    // Bottom Presets: Auto, Fade, Rise, Blend
                    HStack(spacing: 8) {
                        ForEach(TransitionPreset.allCases) { preset in
                            let selected = rule.preset == preset
                            Button {
                                Haptics.light()
                                withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                                    rule.applyPreset(preset)
                                }
                                restartPreviewIfActive()
                            } label: {
                                HStack(spacing: 5) {
                                    if preset == .auto {
                                        Image(systemName: "sparkles")
                                            .font(.caption2.bold())
                                    }
                                    Text(preset.rawValue)
                                        .font(.subheadline.weight(.bold))
                                        .lineLimit(1)
                                }
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 12)
                                .background(
                                    selected ? .white : .white.opacity(0.10),
                                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                                )
                                .foregroundStyle(selected ? .black : .white)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .padding(.bottom, 12)
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Отмена") {
                        stopPreview(restorePlayback: true)
                        dismiss()
                    }
                }
                ToolbarItem(placement: .principal) {
                    HStack(spacing: 6) {
                        Text("Переход")
                            .font(.subheadline.bold())
                            .foregroundStyle(.white)
                        Text("MIX")
                            .font(.system(size: 9, weight: .black))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.flowlySpotifyGreen, in: RoundedRectangle(cornerRadius: 4))
                            .foregroundStyle(.black)
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Сохранить") {
                        Haptics.success()
                        stopPreview(restorePlayback: true)
                        TransitionStore.shared.save(rule)
                        dismiss()
                    }
                    .font(.subheadline.bold())
                    .foregroundStyle(Color.flowlySpotifyGreen)
                }
            }
            .task {
                async let resA = playerStore.resolveTrackForTransition(fromTrack)
                async let resB = playerStore.resolveTrackForTransition(toTrack)
                let (a, b) = await (resA, resB)
                fromURL = a?.url
                fromAnalysis = a?.analysis
                toURL = b?.url
                toAnalysis = b?.analysis
                isLoadingAudio = false
            }
            .onDisappear {
                stopPreview(restorePlayback: true)
            }
        }
    }

    // MARK: - Track Header Row

    private func trackHeaderRow(track: FfiTrack, bpm: Double?, cueLabel: String, badgeColor: Color) -> some View {
        HStack(spacing: 12) {
            CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 44, height: 44)) {
                Color.white.opacity(0.1)
            }
            .frame(width: 44, height: 44)
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

            VStack(alignment: .leading, spacing: 2) {
                Text(track.title)
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(.white)
                    .lineLimit(1)
                Text(track.artist)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.62))
                    .lineLimit(1)
            }

            Spacer()

            VStack(alignment: .trailing, spacing: 3) {
                Text("\(Int((bpm ?? 124).rounded())) bpm")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(.white.opacity(0.85))
                HStack(spacing: 5) {
                    Text(cueLabel)
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.white.opacity(0.65))
                    Circle()
                        .fill(badgeColor)
                        .frame(width: 6, height: 6)
                }
            }
        }
    }

    // MARK: - Dual Waveform Editor

    private var waveformEditorCard: some View {
        VStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Color.black.opacity(0.45))
                    .overlay {
                        GeometryReader { geo in
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(.white.opacity(0.06))
                                .frame(width: geo.size.width * 0.56)
                                .overlay {
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .stroke(.white.opacity(0.16), lineWidth: 0.75)
                                }
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                        .padding(.vertical, 6)
                    }
                    .overlay {
                        RoundedRectangle(cornerRadius: 18, style: .continuous)
                            .stroke(.white.opacity(0.12), lineWidth: 0.7)
                    }

                VStack(spacing: 10) {
                    WaveformStrip(
                        peaks: densePeaks(from: fromAnalysis?.tailPeaks),
                        offsetPx: CGFloat(rule.outShiftSec * 10.0),
                        isOutgoing: true,
                        volumeCurve: rule.volumeCurve
                    )
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture()
                            .onChanged { value in
                                if dragStartOutShift == nil { dragStartOutShift = rule.outShiftSec }
                                let base = dragStartOutShift ?? 0
                                let delta = Double(value.translation.width / 10.0)
                                rule.outShiftSec = min(max(base + delta, -20), 15)
                            }
                            .onEnded { _ in
                                dragStartOutShift = nil
                                restartPreviewIfActive()
                            }
                    )

                    WaveformStrip(
                        peaks: densePeaks(from: toAnalysis?.headPeaks),
                        offsetPx: CGFloat(-rule.inShiftSec * 10.0),
                        isOutgoing: false,
                        volumeCurve: rule.volumeCurve
                    )
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture()
                            .onChanged { value in
                                if dragStartInShift == nil { dragStartInShift = rule.inShiftSec }
                                let base = dragStartInShift ?? 0
                                let delta = Double(-value.translation.width / 10.0)
                                rule.inShiftSec = min(max(base + delta, 0), 45)
                            }
                            .onEnded { _ in
                                dragStartInShift = nil
                                restartPreviewIfActive()
                            }
                    )
                }
                .padding(.vertical, 14)
                .padding(.horizontal, 12)

                AutomationCurvesCanvas(
                    volumeCurve: rule.volumeCurve,
                    eqMode: rule.eqMode,
                    effectMode: rule.effectMode
                )
                .allowsHitTesting(false)

                // Isolated 30Hz playhead — does NOT re-render waveforms
                PlayheadOverlay(
                    isPreviewing: isPreviewing,
                    startDate: previewStartDate,
                    totalDuration: previewTotalDuration
                )
                .allowsHitTesting(false)

                // Center Play/Stop Preview Button
                Button {
                    Haptics.medium()
                    if isPreviewing {
                        stopPreview()
                    } else {
                        startPreview()
                    }
                } label: {
                    ZStack {
                        Capsule()
                            .fill(.black.opacity(0.88))
                            .frame(width: 52, height: 36)
                            .overlay {
                                Capsule().stroke(.white.opacity(0.28), lineWidth: 0.8)
                            }
                        if isLoadingAudio {
                            ProgressView().tint(.white).scaleEffect(0.75)
                        } else {
                            Image(systemName: isPreviewing ? "stop.fill" : "play.fill")
                                .font(.caption.bold())
                                .foregroundStyle(.white)
                        }
                    }
                }
                .disabled(isLoadingAudio || fromURL == nil || toURL == nil)
                .accessibilityLabel(isPreviewing ? "Остановить превью" : "Прослушать переход")
            }
            .frame(height: 238)

            // Direct tappable Bars Selector (replaces Menu so taps always work)
            HStack(spacing: 8) {
                ForEach([2, 4, 8, 16], id: \.self) { bars in
                    let selected = rule.bars == bars
                    Button {
                        Haptics.light()
                        rule.bars = bars
                        restartPreviewIfActive()
                    } label: {
                        Text("\(bars) bars")
                            .font(.caption.weight(.bold))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(selected ? .white : .white.opacity(0.10), in: Capsule())
                            .foregroundStyle(selected ? .black : .white)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private func densePeaks(from raw: [Float]?) -> [Float] {
        let src = (raw?.isEmpty == false ? raw! : fallbackPeaks)
        let target = 128
        var out: [Float] = []
        out.reserveCapacity(target)
        for i in 0..<target {
            let pos = Double(i) / Double(max(target - 1, 1)) * Double(max(src.count - 1, 0))
            let idx = min(Int(pos), src.count - 1)
            let next = min(idx + 1, src.count - 1)
            let frac = Float(pos - Double(idx))
            out.append(src[idx] * (1 - frac) + src[next] * frac)
        }
        return out
    }

    private var fallbackPeaks: [Float] {
        (0..<80).map { idx in
            Float(0.25 + 0.55 * abs(sin(Double(idx) * 0.37)))
        }
    }

    private func controlMenu<Content: View>(label: String, value: String, color: Color, @ViewBuilder content: () -> Content) -> some View {
        Menu {
            content()
        } label: {
            VStack(spacing: 3) {
                Text(label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(color)
                HStack(spacing: 3) {
                    Text(value)
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                    Image(systemName: "chevron.down")
                        .font(.system(size: 9, weight: .bold))
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(.white)
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 6)
            .padding(.vertical, 8)
            .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
    }

    // MARK: - Live Preview

    private func restartPreviewIfActive() {
        guard isPreviewing else { return }
        startPreview()
    }

    private func startPreview() {
        guard let fromURL, let toURL else { return }
        if resumeTrack == nil, let current = playerStore.currentTrack {
            resumeTrack = current
            resumeTimeSec = audioEngine.currentTimeSec
            resumeWasPlaying = audioEngine.isPlaying
        }
        previewTask?.cancel()
        audioEngine.stopForTrackSwitch()

        let dur = max(Double(fromTrack.durationSec), 20)
        let fadeDur = rule.durationSec(bpm: avgBpm)
        let preRoll = 3.0
        let postRoll = 2.5
        let outStart = max(0, dur - fadeDur - preRoll + rule.outShiftSec)
        let inStart = max(0, rule.inShiftSec)

        previewTotalDuration = preRoll + fadeDur + postRoll
        previewStartDate = Date()
        isPreviewing = true

        let activeCurve = rule.volumeCurve
        let activeEq = rule.eqMode
        let activeFx = rule.effectMode
        let activeBpmMode = rule.effectiveBpmMode
        let fromBpm = fromAnalysis?.bpm ?? 124
        let toBpm = toAnalysis?.bpm ?? fromBpm
        let tempoRate: Float = activeBpmMode == .off ? 1.0 : TransitionRule.computeBeatmatchRatio(fromBpm: fromBpm, toBpm: toBpm)
        let outRampRate: Float = activeBpmMode == .ramp ? (1.0 + (1.0 / tempoRate - 1.0) * 0.45) : 1.0

        previewTask = Task {
            do {
                try audioEngine.playLocalFile(url: fromURL, startAtSec: outStart)
                try await Task.sleep(for: .seconds(preRoll))
                guard !Task.isCancelled else { return }

                try audioEngine.playLocalFile(
                    url: toURL,
                    startAtSec: inStart,
                    crossfadeSec: fadeDur,
                    bassSwap: activeEq != .none,
                    tempoMatchRate: tempoRate,
                    outgoingRampRate: outRampRate,
                    volumeCurve: activeCurve,
                    eqMode: activeEq,
                    effectMode: activeFx
                )

                try await Task.sleep(for: .seconds(fadeDur + postRoll))
                guard !Task.isCancelled else { return }
                await MainActor.run { stopPreview() }
            } catch {
                await MainActor.run { stopPreview() }
            }
        }
    }

    private func stopPreview(restorePlayback: Bool = false) {
        previewTask?.cancel()
        previewTask = nil
        previewStartDate = nil
        if isPreviewing {
            audioEngine.stopForTrackSwitch()
            isPreviewing = false
        }
        if restorePlayback, let track = resumeTrack {
            let startSec = resumeTimeSec
            let shouldResume = resumeWasPlaying
            resumeTrack = nil
            resumeWasPlaying = false
            if shouldResume {
                Task { @MainActor in
                    await playerStore.playTrack(track, startAtOverride: startSec)
                }
            }
        }
    }

    private func formatSec(_ sec: Double) -> String {
        let total = max(0, Int(sec.rounded()))
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

private struct PlayheadOverlay: View {
    let isPreviewing: Bool
    let startDate: Date?
    let totalDuration: Double

    var body: some View {
        if isPreviewing, let startDate {
            TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { context in
                let elapsed = context.date.timeIntervalSince(startDate)
                let p = min(max(0.14 + (elapsed / max(totalDuration, 1.0)) * 0.72, 0.14), 0.86)
                line(progress: p)
            }
        } else {
            line(progress: 0.5)
        }
    }

    private func line(progress: Double) -> some View {
        Canvas { ctx, size in
            let px = size.width * CGFloat(progress)
            var head = Path()
            head.move(to: CGPoint(x: px, y: 8))
            head.addLine(to: CGPoint(x: px, y: size.height - 8))
            ctx.stroke(head, with: .color(Color.flowlySpotifyGreen), lineWidth: 2)
        }
    }
}

private struct WaveformStrip: View {
    let peaks: [Float]
    let offsetPx: CGFloat
    let isOutgoing: Bool
    let volumeCurve: TransitionVolumeCurve

    var body: some View {
        Canvas { ctx, size in
            let count = max(peaks.count, 1)
            let barW = size.width / CGFloat(count)
            let midY = size.height / 2.0

            for (i, amp) in peaks.enumerated() {
                let x = CGFloat(i) * barW + offsetPx
                if x < -barW || x > size.width + barW { continue }
                let progress = CGFloat(i) / CGFloat(count)

                var envelope: CGFloat = 1.0
                if isOutgoing && progress > 0.25 {
                    let t = (progress - 0.25) / 0.75
                    switch volumeCurve {
                    case .overlap: envelope = t < 0.7 ? 1.0 : max(0.18, 1.0 - (t - 0.7) * 2.7)
                    case .fade: envelope = max(0.15, 1.0 - t * 1.4)
                    case .smooth: envelope = max(0.18, cos(t * .pi / 2.0))
                    }
                } else if !isOutgoing && progress < 0.75 {
                    let t = progress / 0.75
                    switch volumeCurve {
                    case .overlap: envelope = t > 0.3 ? 1.0 : max(0.18, t / 0.3)
                    case .fade: envelope = max(0.15, (t - 0.35) / 0.65)
                    case .smooth: envelope = max(0.18, sin(t * .pi / 2.0))
                    }
                }

                let h = max(3, CGFloat(amp) * envelope * size.height * 0.88)
                let rect = CGRect(x: x + 0.3, y: midY - h / 2.0, width: max(1.2, barW - 0.8), height: h)
                let inOverlap = progress >= 0.22 && progress <= 0.78
                let color: Color = inOverlap ? .white.opacity(0.88) : .white.opacity(0.38)
                ctx.fill(Path(roundedRect: rect, cornerRadius: 1), with: .color(color))
            }
        }
        .frame(height: 86)
        .clipped()
    }
}

private struct AutomationCurvesCanvas: View {
    let volumeCurve: TransitionVolumeCurve
    let eqMode: TransitionEqMode
    let effectMode: TransitionEffectMode

    var body: some View {
        Canvas { ctx, size in
            let midY = size.height / 2.0
            let w = size.width

            var volOut = Path()
            volOut.move(to: CGPoint(x: w * 0.14, y: 24))
            switch volumeCurve {
            case .overlap:
                volOut.addLine(to: CGPoint(x: w * 0.68, y: 24))
                volOut.addLine(to: CGPoint(x: w * 0.86, y: midY - 10))
            case .fade:
                volOut.addLine(to: CGPoint(x: w * 0.34, y: 24))
                volOut.addLine(to: CGPoint(x: w * 0.56, y: midY - 10))
            case .smooth:
                volOut.addLine(to: CGPoint(x: w * 0.30, y: 24))
                volOut.addQuadCurve(to: CGPoint(x: w * 0.80, y: midY - 10), control: CGPoint(x: w.isFinite ? w * 0.58 : 0, y: 26))
            }
            ctx.stroke(volOut, with: .color(Color(red: 0.42, green: 0.72, blue: 0.96).opacity(0.9)), lineWidth: 2)

            if eqMode != .none {
                var eqPath = Path()
                let swapX: CGFloat = eqMode == .earlyBassSwap ? 0.38 : (eqMode == .lateBassSwap ? 0.65 : 0.50)
                eqPath.move(to: CGPoint(x: w * 0.14, y: size.height - 24))
                eqPath.addLine(to: CGPoint(x: w * swapX, y: size.height - 24))
                eqPath.addLine(to: CGPoint(x: w * swapX, y: midY + 14))
                eqPath.addLine(to: CGPoint(x: w * 0.86, y: midY + 14))
                ctx.stroke(eqPath, with: .color(Color(red: 0.95, green: 0.78, blue: 0.30).opacity(0.9)), lineWidth: 1.8)
            }

            if effectMode != .none {
                var fxPath = Path()
                fxPath.move(to: CGPoint(x: w * 0.24, y: midY - 16))
                fxPath.addLine(to: CGPoint(x: w * 0.76, y: 30))
                ctx.stroke(fxPath, with: .color(Color(red: 0.85, green: 0.45, blue: 0.95).opacity(0.9)), lineWidth: 1.8)
            }
        }
    }
}
