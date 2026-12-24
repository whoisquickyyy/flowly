import SwiftUI

struct TransitionEditorView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    let contextId: String
    let fromTrack: FfiTrack
    let toTrack: FfiTrack
    let fromEntryId: String?
    let toEntryId: String?

    @State private var rule: TransitionRule
    @State private var fromAnalysis: TrackAudioAnalysis?
    @State private var toAnalysis: TrackAudioAnalysis?
    @State private var fromURL: URL?
    @State private var toURL: URL?
    @State private var isLoadingAudio = true
    @State private var isPreviewing = false
    @State private var loopPreview = false
    @State private var zoomLevel: CGFloat = 1.0
    @State private var useSecondsDuration = false
    @State private var snapToBeat = true
    @State private var previewStartDate: Date?
    @State private var previewTotalDuration: Double = 8.0
    @State private var previewTask: Task<Void, Never>?
    @State private var dragStartOutShift: Double?
    @State private var dragStartInShift: Double?

    init(
        contextId: String,
        fromTrack: FfiTrack,
        toTrack: FfiTrack,
        fromEntryId: String? = nil,
        toEntryId: String? = nil
    ) {
        self.contextId = contextId
        self.fromTrack = fromTrack
        self.toTrack = toTrack
        self.fromEntryId = fromEntryId
        self.toEntryId = toEntryId
        let existing = TransitionStore.shared.rule(
            contextId: contextId,
            from: fromTrack.id,
            to: toTrack.id,
            fromEntryId: fromEntryId,
            toEntryId: toEntryId
        )
        let initial = existing ?? TransitionRule.defaultRule(
            contextId: contextId,
            from: fromTrack.id,
            to: toTrack.id,
            fromEntryId: fromEntryId,
            toEntryId: toEntryId
        )
        _rule = State(initialValue: initial)
        _useSecondsDuration = State(initialValue: initial.durationOverrideSec != nil)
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

    private var keyCompatibility: MixKeyCompatibility {
        MixCompatibilityAnalyzer.camelotCompatibility(
            from: fromAnalysis?.camelotKey,
            to: toAnalysis?.camelotKey
        )
    }

    private var effectiveTempoRatio: Float {
        guard rule.effectiveBpmMode != .off else { return 1.0 }
        return MixCompatibilityAnalyzer.safeBeatmatchRatio(
            fromBpm: fromAnalysis?.bpm,
            toBpm: toAnalysis?.bpm,
            fromConfidence: fromAnalysis?.beatGridConfidence ?? 0,
            toConfidence: toAnalysis?.beatGridConfidence ?? 0
        )
    }

    var body: some View {
        NavigationStack {
            ZStack {
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: .low,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor,
                    oledEnabled: true,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )

                ScrollView(showsIndicators: false) {
                    VStack(spacing: 12) {
                        // Deck A (Outgoing)
                        trackHeaderRow(
                            deckLabel: "DECK A",
                            track: fromTrack,
                            analysis: fromAnalysis,
                            cueLabel: "Выход \(formatSec(outCueSec))",
                            badgeColor: Color.flowlySpotifyGreen
                        )
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        // Compatibility & Zoom Bar
                        compatibilityAndZoomBar
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        // Dual Waveform & Beat Grid Editor
                        waveformEditorCard
                            .padding(.horizontal, 14)

                        // Deck B (Incoming)
                        trackHeaderRow(
                            deckLabel: "DECK B",
                            track: toTrack,
                            analysis: toAnalysis,
                            cueLabel: "Вход \(formatSec(rule.inShiftSec))",
                            badgeColor: playerStore.effectiveAccentColor
                        )
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        // Mode (Auto vs Manual) & Duration (Bars vs Seconds)
                        modeAndDurationSection
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        // Fine DSP Controls: Volume / EQ / Effects / BPM
                        HStack(spacing: 8) {
                            controlMenu(
                                label: "Громкость",
                                value: rule.volumeCurve.rawValue,
                                color: Color(red: 0.42, green: 0.72, blue: 0.96)
                            ) {
                                ForEach(TransitionVolumeCurve.allCases) { curve in
                                    Button(curve.rawValue) {
                                        rule.volumeCurve = curve
                                        rule.isManualOverride = true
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
                                        rule.isManualOverride = true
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
                                        rule.isManualOverride = true
                                        restartPreviewIfActive()
                                    }
                                }
                            }

                            controlMenu(
                                label: "Beat Sync",
                                value: rule.effectiveBpmMode.rawValue,
                                color: Color.flowlySpotifyGreen
                            ) {
                                ForEach(TransitionBpmMode.allCases) { mode in
                                    Button(mode.rawValue) {
                                        rule.bpmMode = mode
                                        rule.isManualOverride = true
                                        restartPreviewIfActive()
                                    }
                                }
                            }
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        // All DSP Presets
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 8) {
                                ForEach(TransitionPreset.allCases) { preset in
                                    let selected = rule.preset == preset
                                    Button {
                                        Haptics.light()
                                        withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                                            rule.applyPreset(preset)
                                            rule.isManualOverride = (preset != .auto)
                                        }
                                        restartPreviewIfActive()
                                    } label: {
                                        HStack(spacing: 5) {
                                            if preset == .auto {
                                                Image(systemName: "sparkles")
                                                    .font(.caption2.bold())
                                            }
                                            Text(preset.rawValue)
                                                .font(.caption.weight(.bold))
                                                .lineLimit(1)
                                                .fixedSize(horizontal: true, vertical: false)
                                        }
                                        .padding(.horizontal, 14)
                                        .frame(height: 36)
                                        .background(
                                            selected ? playerStore.effectiveAccentColor : Color.white.opacity(0.09),
                                            in: Capsule()
                                        )
                                        .foregroundStyle(selected ? .black : .white)
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        }

                        // Preview + Loop + Reset to AutoMix
                        HStack(spacing: 10) {
                            Button {
                                Haptics.medium()
                                if isPreviewing {
                                    stopPreview(restorePlayback: true)
                                } else {
                                    startPreview()
                                }
                            } label: {
                                Label(
                                    isPreviewing ? "Стоп" : "Preview",
                                    systemImage: isPreviewing ? "stop.fill" : "play.fill"
                                )
                                .font(.subheadline.weight(.bold))
                                .lineLimit(1)
                                .foregroundStyle(.black)
                                .frame(maxWidth: .infinity)
                                .frame(height: 44)
                                .background(playerStore.effectiveAccentColor, in: Capsule())
                            }
                            .buttonStyle(.plain)
                            .disabled(isLoadingAudio || fromURL == nil || toURL == nil)

                            Button {
                                Haptics.light()
                                loopPreview.toggle()
                            } label: {
                                Label("Loop", systemImage: "repeat")
                                    .font(.subheadline.weight(.semibold))
                                    .lineLimit(1)
                                    .fixedSize(horizontal: true, vertical: false)
                                    .foregroundStyle(loopPreview ? .black : .white)
                                    .padding(.horizontal, 14)
                                    .frame(height: 44)
                                    .background(
                                        loopPreview ? Color.flowlySpotifyGreen : Color.white.opacity(0.10),
                                        in: Capsule()
                                    )
                            }
                            .buttonStyle(.plain)

                            Button {
                                Haptics.light()
                                resetToAutoMix()
                            } label: {
                                Image(systemName: "arrow.counterclockwise")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white.opacity(0.85))
                                    .frame(width: 44, height: 44)
                                    .background(Color.white.opacity(0.10), in: Circle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Сбросить к рекомендациям AutoMix")
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        .padding(.bottom, 16)
                    }
                    .padding(.top, 8)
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
                        Text("Mix Studio")
                            .font(.subheadline.bold())
                            .foregroundStyle(.white)
                        Text("2.0")
                            .font(.system(size: 9, weight: .black))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(playerStore.effectiveAccentColor, in: RoundedRectangle(cornerRadius: 4))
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
                    .foregroundStyle(playerStore.effectiveAccentColor)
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

    // MARK: - Subviews

    private func trackHeaderRow(
        deckLabel: String,
        track: FfiTrack,
        analysis: TrackAudioAnalysis?,
        cueLabel: String,
        badgeColor: Color
    ) -> some View {
        HStack(spacing: 12) {
            CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 44, height: 44)) {
                Color.white.opacity(0.1)
            }
            .frame(width: 44, height: 44)
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(deckLabel)
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(badgeColor)
                    Text(track.title)
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(.white)
                        .lineLimit(1)
                }
                Text(track.artist)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.62))
                    .lineLimit(1)
            }

            Spacer(minLength: 8)

            VStack(alignment: .trailing, spacing: 3) {
                HStack(spacing: 6) {
                    if let camelot = analysis?.camelotKey, !camelot.isEmpty {
                        Text(camelot)
                            .font(.caption2.weight(.bold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.white.opacity(0.10), in: Capsule())
                            .foregroundStyle(.white.opacity(0.85))
                    }
                    if let bpm = analysis?.bpm {
                        Text("\(Int(bpm.rounded())) BPM")
                            .font(.caption.weight(.semibold).monospacedDigit())
                            .foregroundStyle(.white.opacity(0.85))
                    } else {
                        Text("— BPM")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.white.opacity(0.45))
                    }
                }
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

    private var compatibilityAndZoomBar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 6) {
                Circle()
                    .fill(compatibilityColor)
                    .frame(width: 7, height: 7)
                Text(keyCompatibility.rawValue)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.white.opacity(0.85))
                if effectiveTempoRatio != 1.0 {
                    let pct = Int(((effectiveTempoRatio - 1.0) * 100.0).rounded())
                    Text("• Sync \(pct >= 0 ? "+" : "")\(pct)%")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(Color.flowlySpotifyGreen)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(Color.white.opacity(0.07), in: Capsule())

            Spacer()

            Button {
                Haptics.light()
                snapToBeat.toggle()
            } label: {
                Image(systemName: "metronome")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(snapToBeat ? .black : .white.opacity(0.75))
                    .frame(width: 32, height: 28)
                    .background(snapToBeat ? Color.flowlySpotifyGreen : Color.white.opacity(0.08), in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Привязка к сетке битов")

            HStack(spacing: 2) {
                ForEach([CGFloat(1.0), 2.0, 4.0], id: \.self) { z in
                    Button {
                        Haptics.light()
                        zoomLevel = z
                    } label: {
                        Text("\(Int(z))x")
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(zoomLevel == z ? .black : .white.opacity(0.75))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(zoomLevel == z ? Color.white : Color.clear, in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(2)
            .background(Color.white.opacity(0.08), in: Capsule())
        }
    }

    private var compatibilityColor: Color {
        switch keyCompatibility {
        case .harmonicMatch: return .flowlySpotifyGreen
        case .energyBoost: return Color(red: 0.42, green: 0.72, blue: 0.96)
        case .compatible: return .yellow
        case .clash: return .orange
        case .unknown: return .gray
        }
    }

    private var modeAndDurationSection: some View {
        VStack(spacing: 10) {
            HStack(spacing: 10) {
                let isManual = rule.isManualOverride ?? false
                HStack(spacing: 2) {
                    Button {
                        rule.isManualOverride = false
                        rule.applyPreset(.auto)
                        restartPreviewIfActive()
                    } label: {
                        Text("Авто")
                            .font(.caption.weight(.bold))
                            .foregroundStyle(!isManual ? .black : .white.opacity(0.75))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(!isManual ? Color.white : Color.clear, in: Capsule())
                    }
                    .buttonStyle(.plain)

                    Button {
                        rule.isManualOverride = true
                    } label: {
                        Text("Ручной")
                            .font(.caption.weight(.bold))
                            .foregroundStyle(isManual ? .black : .white.opacity(0.75))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(isManual ? Color.white : Color.clear, in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
                .padding(2)
                .background(Color.white.opacity(0.08), in: Capsule())

                Spacer()

                Button {
                    useSecondsDuration.toggle()
                    if useSecondsDuration {
                        rule.durationOverrideSec = rule.durationSec(bpm: avgBpm)
                    } else {
                        rule.durationOverrideSec = nil
                    }
                    restartPreviewIfActive()
                } label: {
                    Text(useSecondsDuration ? "Секунды" : "Такты")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(playerStore.effectiveAccentColor)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(playerStore.effectiveAccentColor.opacity(0.14), in: Capsule())
                }
                .buttonStyle(.plain)
            }

            if useSecondsDuration {
                HStack(spacing: 10) {
                    Text("Длительность: \(String(format: "%.1f", rule.durationSec(bpm: avgBpm))) с")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.white.opacity(0.8))
                    Slider(
                        value: Binding(
                            get: { rule.durationOverrideSec ?? rule.durationSec(bpm: avgBpm) },
                            set: {
                                rule.durationOverrideSec = $0
                                rule.isManualOverride = true
                            }
                        ),
                        in: 1.5...16.0,
                        step: 0.5
                    ) { _ in
                        restartPreviewIfActive()
                    }
                    .tint(playerStore.effectiveAccentColor)
                }
            } else {
                HStack(spacing: 8) {
                    Text("Такты:")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.7))
                    ForEach([2, 4, 8, 16], id: \.self) { b in
                        Button {
                            Haptics.light()
                            rule.bars = b
                            rule.durationOverrideSec = nil
                            rule.isManualOverride = true
                            restartPreviewIfActive()
                        } label: {
                            Text("\(b)")
                                .font(.caption.weight(.bold).monospacedDigit())
                                .foregroundStyle(rule.bars == b ? .black : .white)
                                .frame(maxWidth: .infinity)
                                .frame(height: 32)
                                .background(
                                    rule.bars == b ? Color.white : Color.white.opacity(0.08),
                                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    // MARK: - Dual Waveform & Beat Grid Card

    private var waveformEditorCard: some View {
        let binCount = Int(84 * zoomLevel)
        let outPeaks = WaveformBinCache.shared.bins(
            forKey: "out_\(fromTrack.id)",
            source: fromAnalysis?.tailPeaks ?? [],
            targetCount: binCount
        )
        let inPeaks = WaveformBinCache.shared.bins(
            forKey: "in_\(toTrack.id)",
            source: toAnalysis?.headPeaks ?? [],
            targetCount: binCount
        )

        return ZStack {
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .fill(Color.black.opacity(0.5))
                .overlay {
                    RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .stroke(.white.opacity(0.12), lineWidth: 0.7)
                }

            VStack(spacing: 8) {
                if outPeaks.isEmpty {
                    missingWaveformPlaceholder(label: isLoadingAudio ? "Загрузка анализа Deck A…" : "Анализ Deck A недоступен")
                } else {
                    RealWaveformStrip(
                        peaks: outPeaks,
                        beatGridSec: fromAnalysis?.beatGridSec ?? [],
                        windowDurationSec: max(Double(fromTrack.durationSec) * 0.25, 16.0),
                        windowStartSec: max(0, Double(fromTrack.durationSec) - max(Double(fromTrack.durationSec) * 0.25, 16.0)),
                        offsetPx: CGFloat(rule.outShiftSec * 10.0 * Double(zoomLevel)),
                        isOutgoing: true,
                        volumeCurve: rule.volumeCurve,
                        accent: Color.flowlySpotifyGreen
                    )
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture()
                            .onChanged { value in
                                if dragStartOutShift == nil { dragStartOutShift = rule.outShiftSec }
                                let base = dragStartOutShift ?? 0
                                let raw = base + Double(value.translation.width) / (10.0 * Double(zoomLevel))
                                let clamped = min(max(raw, -20), 15)
                                if snapToBeat, let grid = fromAnalysis?.beatGridSec {
                                    let dur = max(Double(fromTrack.durationSec), 20)
                                    let baseCue = max(0, dur - rule.durationSec(bpm: avgBpm))
                                    rule.outShiftSec = MixTimelineMath.snapShiftToNearestBeat(
                                        proposedShiftSec: clamped,
                                        baseCueSec: baseCue,
                                        beatGridSec: grid
                                    )
                                } else {
                                    rule.outShiftSec = clamped
                                }
                                rule.isManualOverride = true
                            }
                            .onEnded { _ in
                                dragStartOutShift = nil
                                restartPreviewIfActive()
                            }
                    )
                }

                if inPeaks.isEmpty {
                    missingWaveformPlaceholder(label: isLoadingAudio ? "Загрузка анализа Deck B…" : "Анализ Deck B недоступен")
                } else {
                    RealWaveformStrip(
                        peaks: inPeaks,
                        beatGridSec: toAnalysis?.beatGridSec ?? [],
                        windowDurationSec: max(Double(toTrack.durationSec) * 0.25, 16.0),
                        windowStartSec: 0,
                        offsetPx: CGFloat(-rule.inShiftSec * 10.0 * Double(zoomLevel)),
                        isOutgoing: false,
                        volumeCurve: rule.volumeCurve,
                        accent: playerStore.effectiveAccentColor
                    )
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture()
                            .onChanged { value in
                                if dragStartInShift == nil { dragStartInShift = rule.inShiftSec }
                                let base = dragStartInShift ?? 0
                                let raw = base - Double(value.translation.width) / (10.0 * Double(zoomLevel))
                                let clamped = min(max(raw, 0), 25)
                                if snapToBeat, let grid = toAnalysis?.beatGridSec {
                                    rule.inShiftSec = max(
                                        0,
                                        MixTimelineMath.snapShiftToNearestBeat(
                                            proposedShiftSec: clamped,
                                            baseCueSec: 0,
                                            beatGridSec: grid
                                        )
                                    )
                                } else {
                                    rule.inShiftSec = clamped
                                }
                                rule.isManualOverride = true
                            }
                            .onEnded { _ in
                                dragStartInShift = nil
                                restartPreviewIfActive()
                            }
                    )
                }
            }
            .padding(.vertical, 12)
            .padding(.horizontal, 8)
            .overlay {
                AutomationCurvesCanvas(
                    volumeCurve: rule.volumeCurve,
                    eqMode: rule.eqMode,
                    effectMode: rule.effectMode
                )
                .allowsHitTesting(false)
            }
            .overlay {
                PlayheadOverlay(
                    isPreviewing: isPreviewing,
                    startDate: previewStartDate,
                    totalDuration: previewTotalDuration,
                    accent: playerStore.effectiveAccentColor
                )
                .allowsHitTesting(false)
            }
        }
        .frame(height: 204)
    }

    private func missingWaveformPlaceholder(label: String) -> some View {
        HStack {
            Spacer()
            Text(label)
                .font(.caption)
                .foregroundStyle(.white.opacity(0.45))
            Spacer()
        }
        .frame(height: 82)
        .background(Color.white.opacity(0.03), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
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
                        .minimumScaleFactor(0.8)
                    Image(systemName: "chevron.down")
                        .font(.system(size: 9, weight: .bold))
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(.white)
            }
            .frame(maxWidth: .infinity)
            .frame(height: 44)
            .padding(.horizontal, 4)
            .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
    }

    // MARK: - Non-Destructive Preview & Reset

    private func resetToAutoMix() {
        stopPreview(restorePlayback: false)
        TransitionStore.shared.remove(
            contextId: contextId,
            from: fromTrack.id,
            to: toTrack.id,
            fromEntryId: fromEntryId,
            toEntryId: toEntryId
        )
        rule = TransitionRule.defaultRule(
            contextId: contextId,
            from: fromTrack.id,
            to: toTrack.id,
            fromEntryId: fromEntryId,
            toEntryId: toEntryId
        )
        useSecondsDuration = false
    }

    private func restartPreviewIfActive() {
        guard isPreviewing else { return }
        startPreview()
    }

    private func startPreview() {
        guard let fromURL, let toURL else { return }
        previewTask?.cancel()

        let dur = max(Double(fromTrack.durationSec), 20)
        let fadeDur = rule.durationSec(bpm: avgBpm)
        let preRoll = 2.5
        let postRoll = 2.0
        let outStart = max(0, dur - fadeDur - preRoll + rule.outShiftSec)
        let inStart = max(0, rule.inShiftSec)

        previewTotalDuration = preRoll + fadeDur + postRoll
        previewStartDate = Date()
        isPreviewing = true

        let tempoRate = effectiveTempoRatio
        let outRampRate: Float = rule.effectiveBpmMode == .ramp ? (1.0 + (1.0 / tempoRate - 1.0) * 0.45) : 1.0

        previewTask = Task {
            do {
                let style = PlayerStore.ffiFxStyle(for: rule.preset)
                let baked = await MainActor.run {
                    playerStore.bakeDspCurve(for: style, steps: 64)
                }
                try await MainActor.run {
                    try audioEngine.playIsolatedTransitionPreview(
                        fromURL: fromURL,
                        toURL: toURL,
                        outStartSec: outStart,
                        inStartSec: inStart,
                        preRollSec: preRoll,
                        fadeSec: fadeDur,
                        postRollSec: postRoll,
                        tempoRate: tempoRate,
                        outRampRate: outRampRate,
                        volumeCurve: rule.volumeCurve,
                        eqMode: rule.eqMode,
                        effectMode: rule.effectMode,
                        fxStyle: style,
                        bakedFrames: baked,
                        bpm: avgBpm
                    )
                }
                try await Task.sleep(for: .seconds(preRoll + fadeDur + postRoll))
                guard !Task.isCancelled else { return }
                await MainActor.run {
                    if loopPreview {
                        startPreview()
                    } else {
                        stopPreview(restorePlayback: true)
                    }
                }
            } catch {
                await MainActor.run {
                    stopPreview(restorePlayback: true)
                }
            }
        }
    }

    private func stopPreview(restorePlayback: Bool) {
        previewTask?.cancel()
        previewTask = nil
        previewStartDate = nil
        isPreviewing = false
        audioEngine.endIsolatedPreviewSession(restorePlayback: restorePlayback)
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
    let accent: Color

    var body: some View {
        if isPreviewing, let startDate {
            TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { context in
                let elapsed = context.date.timeIntervalSince(startDate)
                let p = min(max(0.10 + (elapsed / max(totalDuration, 1.0)) * 0.80, 0.10), 0.90)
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
            head.move(to: CGPoint(x: px, y: 6))
            head.addLine(to: CGPoint(x: px, y: size.height - 6))
            ctx.stroke(head, with: .color(accent), lineWidth: 2)
        }
    }
}

private struct RealWaveformStrip: View {
    let peaks: [Float]
    let beatGridSec: [Double]
    let windowDurationSec: Double
    let windowStartSec: Double
    let offsetPx: CGFloat
    let isOutgoing: Bool
    let volumeCurve: TransitionVolumeCurve
    let accent: Color

    var body: some View {
        Canvas { ctx, size in
            // Real Beat Grid markers
            if windowDurationSec > 0 && !beatGridSec.isEmpty {
                for beat in beatGridSec {
                    let rel = (beat - windowStartSec) / windowDurationSec
                    guard rel >= 0 && rel <= 1 else { continue }
                    let x = CGFloat(rel) * size.width + offsetPx
                    if x < 0 || x > size.width { continue }
                    var gridLine = Path()
                    gridLine.move(to: CGPoint(x: x, y: 0))
                    gridLine.addLine(to: CGPoint(x: x, y: size.height))
                    ctx.stroke(gridLine, with: .color(.white.opacity(0.10)), lineWidth: 0.7)
                }
            }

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

                let h = max(2.5, CGFloat(amp) * envelope * size.height * 0.86)
                let rect = CGRect(x: x + 0.3, y: midY - h / 2.0, width: max(1.2, barW - 0.8), height: h)
                let inOverlap = progress >= 0.22 && progress <= 0.78
                let color: Color = inOverlap ? accent.opacity(0.9) : .white.opacity(0.35)
                ctx.fill(Path(roundedRect: rect, cornerRadius: 1), with: .color(color))
            }
        }
        .frame(height: 82)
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
