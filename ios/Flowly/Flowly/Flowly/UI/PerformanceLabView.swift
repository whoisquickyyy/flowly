#if DEBUG || FLOWLY_INTERNAL_HUD
import QuartzCore
import SwiftUI
import UIKit

@MainActor
@Observable
final class DisplayCadenceSampler {
    private var displayLink: CADisplayLink?
    private var lastTimestamp: CFTimeInterval = 0
    private var frameCount: Int = 0
    private(set) var estimatedHz: Double?

    func start() {
        guard displayLink == nil else { return }
        lastTimestamp = 0
        frameCount = 0
        let link = CADisplayLink(target: self, selector: #selector(onFrame(_:)))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    func stop() {
        displayLink?.invalidate()
        displayLink = nil
        estimatedHz = nil
    }

    @objc private func onFrame(_ link: CADisplayLink) {
        if lastTimestamp == 0 {
            lastTimestamp = link.timestamp
            return
        }
        frameCount += 1
        let elapsed = link.timestamp - lastTimestamp
        if elapsed >= 0.5 {
            estimatedHz = Double(frameCount) / elapsed
            frameCount = 0
            lastTimestamp = link.timestamp
        }
    }
}

struct DiagnosticExportReport: Codable {
    let generatedAt: String
    let appVersion: String
    let appBuild: String
    let buildIdentifier: String
    let deviceModel: String
    let osVersion: String
    let performanceProfile: String
    let visualMode: String
    let effectiveVisualStyle: String
    let thermalState: String
    let lowPowerMode: Bool
    let reduceMotion: Bool
    let memoryFootprintMB: Double?
    let cpuPercent: Double?
    let estimatedDisplayCadenceHz: Double?
    let startupTimings: StartupTimingsSnapshot
    let audioEngineState: String
    let audioFormat: String
    let activeDeck: String
    let hasPreloadedDeck: Bool
    let playbackContextType: String
    let audioInterruptions: Int
    let audioCacheMB: UInt64
    let offlineDownloadsMB: UInt64
    let lockMotionCacheMB: UInt64
    let artworkCacheMB: Double
    let activeBackgroundTasks: Int
    let networkDiagnostics: NetworkDiagnosticsSnapshot
    let progressiveStreamDiagnostics: ProgressiveStreamDiagnosticsSnapshot
    let resumeDiagnostics: ResumeDiagnosticsSnapshot
    let videoShotDiagnostics: VideoShotDiagnosticsSnapshot
    let analysisV2Diagnostics: AnalysisV2DiagnosticsSnapshot
    let waveDiagnostics: WaveDiagnosticsSnapshot
    let shadowTransitionDiagnostics: ShadowTransitionDiagnosticsSnapshot
    let autoMixExecutionDiagnostics: AutoMixExecutionDiagnosticsSnapshot
    let autoMixReadiness: AutoMixReadinessSnapshot
    let transitionHistory: [TransitionHistoryEntry]
    let strategyDistribution: [String: Int]
    let smartPreloadDiagnostics: SmartPreloadDiagnosticsSnapshot
    let smartQueueDiagnostics: SmartQueueDiagnosticsSnapshot
    let shuffleDiagnostics: ShuffleDiagnosticsSnapshot
    let loudnessDiagnostics: LoudnessNormalizationDiagnosticsSnapshot
    let handoffAndSeekDiagnostics: HandoffAndSeekDiagnosticsSnapshot
    let recentTrackedTasks: [TrackedTaskRecord]
    let launchHistory: [TrackLaunchRecord]
    let sessionSummary: DiagnosticSessionSummary?
    let sessionTimeSeries: [DiagnosticSample]
    let recentEvents: [DiagnosticEvent]
}

private enum PerfLabTab: Int, CaseIterable, Identifiable {
    case overview = 0
    case audio = 1
    case network = 2
    case system = 3

    var id: Int { rawValue }

    var title: String {
        switch self {
        case .overview: return "Обзор"
        case .audio: return "Аудио"
        case .network: return "Сеть"
        case .system: return "Система"
        }
    }

    var icon: String {
        switch self {
        case .overview: return "gauge.with.dots.needle.33percent"
        case .audio: return "waveform"
        case .network: return "network"
        case .system: return "cpu"
        }
    }
}

private struct PerfSparkline: View {
    let values: [Double]
    let tint: Color
    let maxReference: Double?

    var body: some View {
        GeometryReader { geo in
            if values.count >= 2 {
                let lo = 0.0
                let hi = max(maxReference ?? (values.max() ?? 1.0), 1.0)
                let stepX = geo.size.width / CGFloat(max(values.count - 1, 1))
                Path { path in
                    for (idx, val) in values.enumerated() {
                        let norm = min(max((val - lo) / (hi - lo), 0.0), 1.0)
                        let x = CGFloat(idx) * stepX
                        let y = geo.size.height * (1.0 - CGFloat(norm))
                        if idx == 0 {
                            path.move(to: CGPoint(x: x, y: y))
                        } else {
                            path.addLine(to: CGPoint(x: x, y: y))
                        }
                    }
                }
                .stroke(tint, style: StrokeStyle(lineWidth: 1.75, lineCap: .round, lineJoin: .round))
            } else {
                Path { path in
                    let mid = geo.size.height * 0.5
                    path.move(to: CGPoint(x: 0, y: mid))
                    path.addLine(to: CGPoint(x: geo.size.width, y: mid))
                }
                .stroke(tint.opacity(0.25), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
            }
        }
        .frame(height: 24)
    }
}

struct PerformanceLabView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var selectedTab: PerfLabTab = .overview
    @State private var isAdvancedMode: Bool = false

    @State private var cadenceSampler = DisplayCadenceSampler()
    @State private var memoryMB: Double?
    @State private var cpuPct: Double?
    @State private var cpuHistory: [Double] = []
    @State private var ramHistory: [Double] = []
    @State private var artworkCacheMB: Double = 0
    @State private var audioCacheMB: UInt64 = 0
    @State private var offlineMB: UInt64 = 0
    @State private var motionMB: UInt64 = 0
    @State private var sampleTimer: Timer?
    @State private var lastRefreshAt: Date?

    @State private var exportedTxtURL: URL?
    @State private var exportedJsonURL: URL?
    @State private var waveExportedFileURL: URL?
    @State private var waveRecorderSummary: WaveRecorderSummary?
    @State private var sessionNameInput: String = "Flowly Session"

    private let maxHistoryPoints = 60
    private var perf: PerformanceCoordinator { PerformanceCoordinator.shared }
    private var isGlass: Bool { perf.effectiveVisualStyle == .glass }

    private var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
    }

    private var appBuild: String {
        Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"
    }

    private var deviceMachineId: String {
        var sysinfo = utsname()
        uname(&sysinfo)
        return withUnsafePointer(to: &sysinfo.machine) {
            $0.withMemoryRebound(to: CChar.self, capacity: 1) {
                String(cString: $0)
            }
        }
    }

    private var thermalLabelRu: String {
        switch perf.thermalState {
        case .nominal: return "Норма"
        case .fair: return "Тёплый"
        case .serious: return "Нагрев"
        case .critical: return "Перегрев"
        @unknown default: return "Неизвестно"
        }
    }

    @State private var dnsAbResult: String = ""
    @State private var isRunningDnsAb = false

    private var thermalColor: Color {
        switch perf.thermalState {
        case .nominal: return .green
        case .fair: return .yellow
        case .serious: return .orange
        case .critical: return .red
        @unknown default: return .secondary
        }
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                headerControls
                ScrollView {
                    LazyVStack(spacing: 14) {
                        switch selectedTab {
                        case .overview:
                            overviewTab
                        case .audio:
                            audioTab
                        case .network:
                            networkTab
                        case .system:
                            systemTab
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                }
            }
            .background(AtmospherePalette.oledBlack.ignoresSafeArea())
            .navigationTitle("Performance Lab 2.0")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Text(isAdvancedMode ? "Расшир." : "Базовый")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.primaryAccent)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(AtmospherePalette.primaryAccent.opacity(0.16), in: Capsule())
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                        .foregroundStyle(AtmospherePalette.primaryText)
                }
            }
            .onAppear {
                cadenceSampler.start()
                refreshMetrics()
                sampleTimer?.invalidate()
                sampleTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { _ in
                    Task { @MainActor in
                        refreshMetrics()
                    }
                }
            }
            .onDisappear {
                sampleTimer?.invalidate()
                sampleTimer = nil
                cadenceSampler.stop()
            }
        }
        .preferredColorScheme(.dark)
    }

    // MARK: - Top Controls

    private var headerControls: some View {
        VStack(spacing: 10) {
            Picker("Раздел", selection: $selectedTab) {
                ForEach(PerfLabTab.allCases) { tab in
                    Label(tab.title, systemImage: tab.icon).tag(tab)
                }
            }
            .pickerStyle(.segmented)

            HStack(spacing: 10) {
                Picker("Режим", selection: $isAdvancedMode) {
                    Text("Базовый").tag(false)
                    Text("Расширенный").tag(true)
                }
                .pickerStyle(.segmented)

                if let lastRefreshAt {
                    Text(lastRefreshAt.formatted(date: .omitted, time: .standard))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(AtmospherePalette.mutedText)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 10)
        .background(AtmospherePalette.oledBlack)
    }

    // MARK: - Tab 1: Обзор

    private var overviewTab: some View {
        Group {
            let ps = perf.progressiveStreamDiagnostics
            let nd = perf.networkDiagnostics
            let effectiveTtfa = ps.actualTtfaMs > 0 ? ps.actualTtfaMs : nd.lastTimeToFirstAudioMs
            let totalUnderruns = ps.underrunCount + perf.playbackStallDiagnostics.stallCount

            card {
                HStack(spacing: 12) {
                    Circle()
                        .fill(audioEngine.isPlaying ? Color.green : Color.secondary)
                        .frame(width: 10, height: 10)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(audioEngine.isPlaying ? "Воспроизведение активно" : "Пауза / Ожидание")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                        Text("\(playerStore.playbackContext.displayTitle) • \(perf.profile.rawValue) • \(perf.effectiveVisualStyle.rawValue)")
                            .font(.caption)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                    Spacer()
                    Text(thermalLabelRu)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(thermalColor)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(thermalColor.opacity(0.15), in: Capsule())
                }
            }

            LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                kpiCard(
                    title: "CPU",
                    value: cpuPct.map { String(format: "%.1f%%", $0) } ?? "—",
                    hint: "Нагрузка процесса (1 Гц)",
                    accent: (cpuPct ?? 0) > 85 ? .orange : AtmospherePalette.primaryAccent,
                    sparkValues: cpuHistory,
                    sparkMax: 100
                )
                kpiCard(
                    title: "RAM",
                    value: memoryMB.map { String(format: "%.0f МБ", $0) } ?? "—",
                    hint: "Потребление памяти",
                    accent: .cyan,
                    sparkValues: ramHistory,
                    sparkMax: nil
                )
                kpiCard(
                    title: "TTFA",
                    value: effectiveTtfa > 0 ? formatMs(effectiveTtfa) : "—",
                    hint: "Время до первого звука",
                    accent: effectiveTtfa > 900 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "Underruns",
                    value: "\(totalUnderruns)",
                    hint: "Сбои буфера / паузы",
                    accent: totalUnderruns > 0 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
            }

            card(title: "Состояние подсистем") {
                statusRow(
                    "Аудио-движок",
                    value: audioEngine.activeAudioFormatSummary,
                    ok: perf.playbackStallDiagnostics.engineRunning || !audioEngine.isPlaying
                )
                statusRow(
                    "AutoMix 2.0",
                    value: "\(perf.autoMixExecutionDiagnostics.executedStrategy) • \(perf.autoMixExecutionDiagnostics.transitionState)",
                    ok: perf.autoMixExecutionDiagnostics.transitionState != AutoMixTransitionState.fallback.rawValue
                )
                statusRow(
                    "Стриминг и сеть",
                    value: ps.playbackPath == "—" ? nd.lastEndpointHost : ps.playbackPath,
                    ok: ps.underrunCount == 0
                )
                statusRow(
                    "Моя волна (Rotor)",
                    value: "\(perf.waveDiagnostics.sessionMode) • ok=\(perf.waveDiagnostics.feedbackSentCount)",
                    ok: perf.waveDiagnostics.lastError == nil
                )
            }

            sessionRecorderCard

            if isAdvancedMode {
                eventTimelineCard
            }
        }
    }

    // MARK: - Tab 2: Аудио

    private var audioTab: some View {
        Group {
            let ps = perf.progressiveStreamDiagnostics
            let am = perf.autoMixExecutionDiagnostics
            let pr = perf.preRenderBenchmark
            let rd = perf.autoMixReadiness
            let av2 = perf.analysisV2Diagnostics
            let ln = perf.loudnessDiagnostics
            let hs = perf.handoffAndSeekDiagnostics
            let curSec = audioEngine.liveCurrentTimeSec()

            VStack(alignment: .leading, spacing: 8) {
                Text("Experimental: Pre-render AutoMix (A/B)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Toggle("Pre-render сложных переходов", isOn: Binding(
                    get: { perf.experimentalPreRenderAutoMixEnabled },
                    set: { perf.experimentalPreRenderAutoMixEnabled = $0 }
                ))
                .font(.caption.weight(.medium))
                .tint(AtmospherePalette.primaryAccent)
                metricRow("Рецепт (Req → Exec)", "\(am.requestedRecipe) → \(am.executedRecipe)", hint: pr.lastMode)
                metricRow("Render / RTF", pr.renderTimeMs > 0 ? String(format: "%.1f ms • RTF %.3fx", pr.renderTimeMs, pr.rtf) : "—", hint: nil)
                metricRow("Handoff RT vs PR", String(format: "%.2f ms vs %.2f ms", pr.realtimeHandoffGapMs, pr.prerenderHandoffGapMs), hint: nil)
                metricRow("Кеш / Успех / Fallback", String(format: "%.1f MB (%d) • %d / %d", Double(pr.cacheBytes) / 1_048_576.0, pr.cacheEntries, pr.prerenderSuccessCount, pr.prerenderFallbackCount), hint: nil)
                metricRow("Timeline Plan (18F.1)", String(format: "plan %.1f ms • pub %.0f ms • hit=%@", perf.shadowTransitionDiagnostics.timeToPlanMs, perf.shadowTransitionDiagnostics.timelinePublishMs, perf.shadowTransitionDiagnostics.cacheHit ? "yes" : "no"), hint: String(format: "analysis %.1f ms • planner %.1f ms", perf.shadowTransitionDiagnostics.analysisMs, perf.shadowTransitionDiagnostics.plannerMs))
                let pdj = perf.progressiveDjDiagnostics
                metricRow("Progressive DJ Cue (18F.3)", String(format: "%.1f→%.1f s • %.0f ms", pdj.requestedCueSec, pdj.executedCueSec, pdj.cuePrepareMs), hint: String(format: "acc %.0f ms • buf %.0f ms • %@ KB%@", pdj.cueAccuracyMs, pdj.incomingBufferMs, String(pdj.downloadedBytes / 1024), pdj.fallbackReason.map { " • fb=\($0)" } ?? ""))
            }
            .padding(14)
            .background(Color.white.opacity(0.05), in: RoundedRectangle(cornerRadius: 16))

            LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                kpiCard(
                    title: "Качество",
                    value: playerStore.activeAudioBadge,
                    hint: audioEngine.activeAudioFormatSummary,
                    accent: AtmospherePalette.primaryAccent,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "PCM-буфер",
                    value: ps.bufferFillMs > 0 ? formatMs(ps.bufferFillMs) : "—",
                    hint: "Underruns: \(ps.underrunCount)",
                    accent: ps.underrunCount > 0 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "AudioClock",
                    value: String(format: "%.1f / %.1f с", curSec, audioEngine.durationSec),
                    hint: "Дека \(audioEngine.activeDeckLabel)",
                    accent: .cyan,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "AnalysisV2",
                    value: "\(av2.completedCount)/\(av2.requestedCount)",
                    hint: "Кэш: \(av2.cacheHits) • Ошибки: \(av2.failedCount)",
                    accent: av2.failedCount > 0 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
            }

            card(title: "Движок и Деки (Deck A/B)") {
                metricRow("Состояние", audioEngine.isPlaying ? "Играет" : "Пауза / Idle", hint: "Статус активного узла")
                metricRow("Активная дека", audioEngine.activeDeckLabel, hint: "Вторая: \(audioEngine.hasInactiveDeckFile ? "Готова" : "Пусто")")
                metricRow("Кроссфейд", audioEngine.isCrossfading ? "Идёт" : "Нет", hint: "Прерывания: \(audioEngine.interruptionCount)")
                metricRow("Громкость (LUFS)", "\(ln.normalizationState) (\(String(format: "%+.1f дБ", ln.appliedGainDb)))", hint: ln.integratedLufs.map { String(format: "Интегральная: %.1f LUFS", $0) } ?? "Ожидание анализа")
                metricRow("Handoff Mode", "\(hs.lastHandoffMode) (\(formatMs(hs.handoffGapMs)))", hint: "Переход между деками")
                metricRow(
                    "Progressive Seek",
                    hs.seekLatencyMs > 0 ? "\(formatMs(hs.seekLatencyMs)) • \(hs.seekAccepted ? "OK" : "Fallback")" : "—",
                    hint: hs.seekLatencyMs > 0
                        ? String(format: "Req %.1fs → Act %.1fs / UI %.1fs", hs.requestedPositionSec, hs.actualPositionSec, hs.uiPositionSec)
                        : "Перемотка не выполнялась"
                )
                if let seekErr = hs.seekFallbackReason, !seekErr.isEmpty {
                    metricRow("Seek Fallback", seekErr, hint: nil)
                }
                if let stall = perf.playbackStallDiagnostics.lastStallReason, !stall.isEmpty {
                    metricRow("Последний stall", stall, hint: nil)
                }
            }

            card(title: "AutoMix 2.0 и Фактический DSP") {
                Toggle("Включить AutoMix 2.0", isOn: Binding(
                    get: { playerStore.useAutoMixV2Execution },
                    set: { playerStore.useAutoMixV2Execution = $0 }
                ))
                .tint(AtmospherePalette.primaryAccent)
                .font(.subheadline)

                metricRow("План / Факт", "\(am.plannedStrategy) / \(am.executedStrategy)", hint: "Выбранная и выполненная стратегия")
                metricRow("Фактический DSP", am.executedDspPreset, hint: "Реально применённый пресет эффектов")
                metricRow("Состояние перехода", am.transitionState, hint: "Готовность: A\(rd.audioReady ? 1 : 0)/D\(rd.deckReady ? 1 : 0)/An\(rd.analysisReady ? 1 : 0)/P\(rd.transitionPlanReady ? 1 : 0)/M\(rd.mixReady ? 1 : 0)")
                metricRow("Завершено / Отменено", "\(am.completedCount) / \(am.cancelledCount)", hint: nil)

                if isAdvancedMode {
                    DisclosureGroup("Детали планирования и синхронизации") {
                        VStack(spacing: 8) {
                            let st = perf.shadowTransitionDiagnostics
                            metricRow("Shadow 12B", "\(st.strategy) (\(Int((st.confidence * 100).rounded()))%)", hint: "\(st.planningTimeUs) мкс")
                            metricRow("BPM / Ratio", "\(st.fromBpm.map { String(format: "%.1f", $0) } ?? "?") → \(st.toBpm.map { String(format: "%.1f", $0) } ?? "?")", hint: String(format: "x%.4f", am.tempoRatio))
                            metricRow("Start Error / Beat Err", "\(formatMs(am.startTimingErrorMs)) / \(am.beatAlignmentErrorMs.map { String(format: "%.1f ms", $0) } ?? "—")", hint: nil)
                            metricRow("Prep Latency", formatMs(am.preparationLatencyMs), hint: nil)
                            if let reason = am.fallbackReason, !reason.isEmpty {
                                metricRow("Fallback", reason, hint: nil)
                            }
                            if !perf.transitionHistory.isEmpty {
                                ForEach(perf.transitionHistory.prefix(5)) { item in
                                    HStack {
                                        Text("\(item.executedStrategy) • \(item.state)")
                                            .font(.caption.monospaced())
                                            .foregroundStyle(AtmospherePalette.primaryText)
                                        Spacer()
                                        Text(String(format: "%.1fs • %@", item.durationSec, formatMs(item.startTimingErrorMs)))
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                    }
                                }
                            }
                        }
                        .padding(.top, 6)
                    }
                    .font(.caption.weight(.medium))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                }
            }

            if isAdvancedMode {
                card(title: "Smart Queue и Shuffle") {
                    let sq = perf.smartQueueDiagnostics
                    let sh = perf.shuffleDiagnostics
                    metricRow("Smart Mix", "\(sq.smartMixEnabled ? "Вкл" : "Выкл") • \(sq.state)", hint: "Кандидаты: \(sq.analyzedCandidateCount)/\(sq.candidateCount)")
                    metricRow("MusicIndex", "\(sq.analyzedIndexCount) (\(String(format: "%.1f%%", sq.musicalIndexCoveragePct)))", hint: "Музыкальных миксов: \(String(format: "%.0f%%", sq.musicalTransitionSharePct))")
                    metricRow("Режим / Очередь", "\(sh.queueMode) • \(sh.shuffleState)", hint: "Коллекция: \(sh.loadedTrackCount)/\(sh.collectionTotalCount)")
                }
            }
        }
    }

    // MARK: - Tab 3: Сеть

    private var networkTab: some View {
        Group {
            let nd = perf.networkDiagnostics
            let ps = perf.progressiveStreamDiagnostics

            HStack {
                Button {
                    guard !isRunningDnsAb else { return }
                    isRunningDnsAb = true
                    Task {
                        dnsAbResult = await playerStore.runDnsAbBenchmark()
                        isRunningDnsAb = false
                    }
                } label: {
                    Label(isRunningDnsAb ? "Замер DNS A/B..." : "DNS A/B тест (System vs DoH)", systemImage: "network")
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .tint(AtmospherePalette.primaryAccent)
                .disabled(isRunningDnsAb)
                Spacer()
            }
            if !dnsAbResult.isEmpty {
                Text(dnsAbResult)
                    .font(.caption2.monospaced())
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
            }

            LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                kpiCard(
                    title: "TTFB",
                    value: nd.lastHttpTtfbMs > 0 ? formatMs(nd.lastHttpTtfbMs) : "—",
                    hint: "Первый байт ответа HTTP",
                    accent: nd.lastHttpTtfbMs > 350 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "Загрузка",
                    value: nd.lastDownloadMs > 0 ? formatMs(nd.lastDownloadMs) : "—",
                    hint: nd.lastEndpointHost,
                    accent: .cyan,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "TTFA",
                    value: (ps.actualTtfaMs > 0 ? ps.actualTtfaMs : nd.lastTimeToFirstAudioMs) > 0
                        ? formatMs(ps.actualTtfaMs > 0 ? ps.actualTtfaMs : nd.lastTimeToFirstAudioMs)
                        : "—",
                    hint: "Старт воспроизведения",
                    accent: AtmospherePalette.primaryAccent,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "Recovery",
                    value: "\(nd.retriesCount)",
                    hint: "Повторные HTTP-попытки",
                    accent: nd.retriesCount > 0 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
            }

            card(title: "Progressive Streaming") {
                metricRow("Путь воспроизведения", ps.playbackPath, hint: "Живой поток vs локальный файл")
                metricRow("Initial Buffer", ps.initialBufferMs > 0 ? formatMs(ps.initialBufferMs) : "—", hint: "Начальная предбуферизация")
                metricRow("Заполнение буфера", ps.bufferFillMs > 0 ? formatMs(ps.bufferFillMs) : "—", hint: "Отрисовано кадров: \(ps.renderedFrames)")
                metricRow("Underruns", "\(ps.underrunCount)", hint: "Пустые буферы на рендере")
                metricRow("Cache Committed", ps.cacheCompleted ? "Да" : "Нет", hint: "Атомарная фиксация в AudioCacheV2")
            }

            card(title: "Этапы сети (DNS / TLS / URL / AudioCacheV2)") {
                metricRow("Хост и режим", "\(nd.lastEndpointHost) (\(nd.lastTrackMode))", hint: "DNS/TLS входят в TTFB (Rust HTTP/1.1 pool)")
                metricRow("URL Resolve / UNCUT", "\(formatMs(nd.lastUrlResolveMs)) / \(formatMs(nd.lastUncutResolveMs))", hint: nil)
                metricRow("AudioPrep", formatMs(nd.lastAudioPrepMs), hint: "Подготовка декодера / AVAudioEngine")
                metricRow("AudioCacheV2 Hit / Miss", "\(nd.cacheHits) / \(nd.cacheMisses)", hint: "Всего на диске: \(audioCacheMB) МБ")
                metricRow("Кэш обложек / Видео / Офлайн", String(format: "%.1f / %llu / %llu МБ", artworkCacheMB, motionMB, offlineMB), hint: nil)
            }

            card(title: "Восстановление после фона (Resume)") {
                let rd = perf.resumeDiagnostics
                metricRow("Причина / Восстановлений", "\(rd.lastReconnectReason) (\(rd.staleConnectionRecoveries))", hint: "Сброс устаревших пулов и DNS без повторного входа")
                metricRow("Простой (Idle)", rd.lastIdleDurationSec > 0 ? String(format: "%.0f с", rd.lastIdleDurationSec) : "—", hint: nil)
                metricRow("Time-to-Ready", rd.lastTimeToReadyMs > 0 ? formatMs(rd.lastTimeToReadyMs) : "—", hint: rd.lastResumeAt)
            }

            card(title: "Video Shots") {
                let vs = perf.videoShotDiagnostics
                metricRow("Буферизация / Плееры", "\(vs.bufferingCount) / active=\(vs.activePlayers)", hint: "waiting: \(vs.lastWaitingReason)")
                metricRow("Старт / Кэш Hit:Miss", "\(vs.lastStartupLatencyMs > 0 ? formatMs(vs.lastStartupLatencyMs) : "—") / \(vs.cacheHits):\(vs.cacheMisses)", hint: "recovery: \(vs.lastRecoveryReason)")
            }

            if !perf.launchHistory.isEmpty {
                card(title: "История запусков (последние \(perf.launchHistory.count))") {
                    let summaries = perf.launchSummaryByType()
                    ForEach(summaries, id: \.type) { s in
                        metricRow(
                            "\(s.type) (n=\(s.count))",
                            "med \(formatMs(s.medianMs)) • p95 \(formatMs(s.p95Ms))",
                            hint: "max \(formatMs(s.maxMs))"
                        )
                    }
                    if isAdvancedMode {
                        DisclosureGroup("Разбивка по последним 20 трекам") {
                            VStack(alignment: .leading, spacing: 6) {
                                ForEach(perf.launchHistory) { rec in
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text("\(rec.launchType) • \(rec.codec) • \(formatMs(rec.totalTtfaMs))\(rec.slowReason.map { " [\($0)]" } ?? "")")
                                            .font(.caption.monospaced())
                                            .foregroundStyle(rec.totalTtfaMs > 1200 ? Color.orange : AtmospherePalette.primaryText)
                                        Text(String(format: "url=%.0f ttfb=%.0f probe=%.0f pcm=%.0f buf=%.0f rnd=%.0f • %@", rec.urlResolveMs, rec.ttfbMs, rec.probeMs, rec.firstPcmMs, rec.bufferReadyMs, rec.firstRenderMs, rec.competingTasks))
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                    }
                                }
                            }
                            .padding(.top, 4)
                        }
                        .font(.caption.weight(.medium))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                }
            }

            if isAdvancedMode {
                card(title: "Моя волна (Rotor 2.0) и Wave Recorder") {
                    let wd = perf.waveDiagnostics
                    metricRow("Станция / Сессия", "\(wd.stationType) (\(wd.sessionMode))", hint: "batch: \(wd.lastRawCount) -> \(wd.lastAcceptedCount)")
                    metricRow("/feedback", "q=\(wd.feedbackQueuedCount) ok=\(wd.feedbackSentCount) fail=\(wd.feedbackFailedCount)", hint: "HTTP \(wd.lastFeedbackHttpStatus)")
                    metricRow("/plays", "ok=\(wd.playsSentCount) fail=\(wd.playsFailedCount)", hint: "HTTP \(wd.lastPlaysHttpStatus)")
                    metricRow("Disliked / Likes Src", "filtered=\(wd.filteredDislikedTracks) • \(wd.likeStateSource)", hint: wd.favoritesCacheAgeSec.map { "fav cache age: \($0)s" } ?? nil)
                    metricRow("Latencies", "rotor=\(formatMs(wd.lastRotorLatencyMs)) url=\(formatMs(wd.lastUrlResolveMs))", hint: nil)

                    let rec = waveRecorderSummary ?? playerStore.waveRecorderSummary()
                    let isRec = rec?.enabled ?? false
                    HStack(spacing: 10) {
                        Button(isRec ? "Стоп Wave Log" : "Запись Wave Log") {
                            if isRec { playerStore.waveRecorderStop() } else { playerStore.waveRecorderStart() }
                            waveRecorderSummary = playerStore.waveRecorderSummary()
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(isRec ? .orange : AtmospherePalette.primaryAccent)

                        Button("JSON") {
                            if let json = playerStore.waveRecorderExportJson() {
                                let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_wave_session.json")
                                try? json.write(to: url, atomically: true, encoding: .utf8)
                                waveExportedFileURL = url
                            }
                        }
                        .buttonStyle(.bordered)

                        Button("TXT") {
                            if let txt = playerStore.waveRecorderExportTxt() {
                                let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_wave_session.txt")
                                try? txt.write(to: url, atomically: true, encoding: .utf8)
                                waveExportedFileURL = url
                            }
                        }
                        .buttonStyle(.bordered)
                    }
                    if let waveExportedFileURL {
                        ShareLink(item: waveExportedFileURL) {
                            Label("Поделиться Wave-логом", systemImage: "square.and.arrow.up")
                        }
                        .font(.caption)
                    }
                }
            }
        }
    }

    // MARK: - Tab 4: Система

    private var systemTab: some View {
        Group {
            let summary = perf.currentSessionSummary()

            LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                kpiCard(
                    title: "CPU",
                    value: cpuPct.map { String(format: "%.1f%%", $0) } ?? "—",
                    hint: "Средний по процессу",
                    accent: (cpuPct ?? 0) > 85 ? .orange : AtmospherePalette.primaryAccent,
                    sparkValues: cpuHistory,
                    sparkMax: 100
                )
                kpiCard(
                    title: "RAM",
                    value: memoryMB.map { String(format: "%.1f МБ", $0) } ?? "—",
                    hint: "Предупреждений: \(perf.memoryWarningCount)",
                    accent: .cyan,
                    sparkValues: ramHistory,
                    sparkMax: nil
                )
                kpiCard(
                    title: "FPS (Cadence)",
                    value: cadenceSampler.estimatedHz.map { String(format: "%.0f Гц", $0) } ?? "Замер…",
                    hint: "DisplayLink в HUD",
                    accent: .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
                kpiCard(
                    title: "Hitches",
                    value: summary.map { "\($0.hitchCount)" } ?? "—",
                    hint: summary.map { "max: \(formatMs($0.maxUiDelayMs))" } ?? "Запустите сессию",
                    accent: (summary?.hitchCount ?? 0) > 10 ? .orange : .green,
                    sparkValues: nil,
                    sparkMax: nil
                )
            }

            card(title: "Тепло, Энергия и Оформление") {
                metricRow("Thermal State", thermalLabelRu, hint: "Системный уровень нагрева")
                metricRow("Режим Eco / Профиль", perf.profile.rawValue, hint: "Автоматическая адаптация нагрузок")
                metricRow("Энергосбережение (iOS)", perf.isLowPowerMode ? "Включено" : "Выключено", hint: "Low Power Mode")
                metricRow("Оформление", "\(perf.visualMode.shortTitle) → \(perf.effectiveVisualStyle.rawValue)", hint: perf.isClassicRecommendedDevice ? "Рекомендован Classic" : "Поддерживается Glass")
                metricRow("Reduce Motion", perf.isReduceMotionEnabled ? "Включено" : "Выключено", hint: nil)
                metricRow("Устройство / ОС", "\(deviceMachineId) • \(appVersion) (\(appBuild))", hint: ProcessInfo.processInfo.operatingSystemVersionString)
            }

            card(title: "Время старта (OSSignposter)") {
                metricRow("Cached Home Render", formatMs(perf.startupTimings.cachedHomeRenderMs), hint: "Первый кадр Home")
                metricRow("Snapshot Load", formatMs(perf.startupTimings.snapshotLoadMs), hint: "Чтение локального снимка")
                metricRow("Rust Core Init", formatMs(perf.startupTimings.coreInitMs), hint: "Инициализация ядра")
                metricRow("YM Auth Validation", formatMs(perf.startupTimings.authValidationMs), hint: "Проверка токена")
            }

            if isAdvancedMode {
                card(title: "Отладка профиля и Фоновые задачи") {
                    metricRow("Активные задачи", "\(perf.activeBackgroundTaskCount)", hint: "Трекинг PerformanceCoordinator")
                    Picker("Debug Profile Override", selection: Binding(
                        get: { perf.simulatedProfileOverride },
                        set: { perf.simulatedProfileOverride = $0 }
                    )) {
                        Text("Авто (Система)").tag(PerformanceProfile?.none)
                        ForEach(PerformanceProfile.allCases, id: \.self) { p in
                            Text("Sim: \(p.rawValue)").tag(PerformanceProfile?.some(p))
                        }
                    }
                    .font(.caption)
                }
            }

            #if DEBUG
            qaAutomationCard
            #endif
        }
    }

    #if DEBUG
    private var qaAutomationCard: some View {
        let qa = FlowlyQAHarness.shared
        return card(title: "QA Automation (Debug)") {
            metricRow("Статус", qa.statusMessage, hint: nil)
            if qa.isRunning {
                ProgressView(value: qa.progressFraction)
                    .tint(AtmospherePalette.primaryAccent)
            }
            HStack(spacing: 8) {
                Button("Smoke") {
                    qa.runSuite(.smoke, playerStore: playerStore, audioEngine: audioEngine)
                }
                .buttonStyle(.borderedProminent)
                .disabled(qa.isRunning)

                Button("Stress 100") {
                    qa.runSuite(.playbackStress, playerStore: playerStore, audioEngine: audioEngine)
                }
                .buttonStyle(.bordered)
                .disabled(qa.isRunning)

                Button("AutoMix 30") {
                    qa.runSuite(.autoMix30, playerStore: playerStore, audioEngine: audioEngine)
                }
                .buttonStyle(.bordered)
                .disabled(qa.isRunning)

                if qa.isRunning {
                    Button("Stop") {
                        qa.stop()
                    }
                    .buttonStyle(.bordered)
                    .tint(.red)
                }
            }
            .font(.caption2)

            if !qa.violations.isEmpty {
                ForEach(Array(qa.violations.prefix(5).enumerated()), id: \.offset) { _, v in
                    Text("[\(v.severity.rawValue)] \(v.code): \(v.message)")
                        .font(.caption2)
                        .foregroundStyle(v.severity == .p0 ? .red : .orange)
                }
            }
        }
    }
    #endif

    // MARK: - Session Recorder & Event Timeline

    private var sessionRecorderCard: some View {
        card(title: "Запись диагностической сессии и экспорт") {
            TextField("Название сессии", text: $sessionNameInput)
                .textInputAutocapitalization(.never)
                .padding(8)
                .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
                .disabled(perf.isDiagnosticSessionActive)
                .font(.caption)

            HStack(spacing: 10) {
                Button(perf.isDiagnosticSessionActive ? "Остановить запись" : "Начать запись") {
                    if perf.isDiagnosticSessionActive {
                        perf.stopDiagnosticSession()
                    } else {
                        perf.startDiagnosticSession(title: sessionNameInput)
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(perf.isDiagnosticSessionActive ? .orange : AtmospherePalette.primaryAccent)
                .font(.caption.weight(.semibold))

                Spacer()

                Button("Краткий TXT") {
                    exportedTxtURL = buildTxtExportFile()
                }
                .buttonStyle(.bordered)
                .font(.caption)

                Button("Полный JSON") {
                    exportedJsonURL = buildJsonExportFile()
                }
                .buttonStyle(.bordered)
                .font(.caption)
            }

            if let summary = perf.currentSessionSummary() {
                metricRow("Длительность", String(format: "%.0f с", summary.durationSec), hint: "Фоновая запись активна только во время сессии")
                if let mem = summary.memoryStatsMB {
                    metricRow("RAM (avg / p95 / max)", String(format: "%.0f / %.0f / %.0f МБ", mem.avg, mem.p95, mem.max), hint: nil)
                }
                if let cpu = summary.cpuStats {
                    metricRow("CPU (avg / p95 / max)", String(format: "%.1f / %.1f / %.1f%%", cpu.avg, cpu.p95, cpu.max), hint: nil)
                }
            }

            if exportedTxtURL != nil || exportedJsonURL != nil {
                HStack(spacing: 12) {
                    if let exportedTxtURL {
                        ShareLink(item: exportedTxtURL) {
                            Label("Поделиться TXT", systemImage: "doc.text")
                        }
                        .font(.caption)
                    }
                    if let exportedJsonURL {
                        ShareLink(item: exportedJsonURL) {
                            Label("Поделиться JSON", systemImage: "curlybraces")
                        }
                        .font(.caption)
                    }
                }
            }
        }
    }

    private var eventTimelineCard: some View {
        card(title: "Event Timeline (последние \(min(perf.events.count, 30)))") {
            if perf.events.isEmpty {
                Text("Событий пока нет")
                    .font(.caption)
                    .foregroundStyle(AtmospherePalette.mutedText)
            } else {
                ForEach(perf.events.suffix(30).reversed()) { ev in
                    HStack(alignment: .top, spacing: 8) {
                        Text(ev.timestamp.formatted(date: .omitted, time: .standard))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(AtmospherePalette.mutedText)
                        Text("[\(ev.category)] \(ev.message)")
                            .font(.caption.monospaced())
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.vertical, 2)
                }
            }
        }
    }

    // MARK: - Reusable Cards & Rows

    private func card<Content: View>(title: String? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if let title {
                Text(title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
            }
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            if isGlass {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(.ultraThinMaterial)
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.11), lineWidth: 0.75)
                    )
            } else {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(AtmospherePalette.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.06), lineWidth: 0.75)
                    )
            }
        }
    }

    private func kpiCard(
        title: String,
        value: String,
        hint: String,
        accent: Color,
        sparkValues: [Double]?,
        sparkMax: Double?
    ) -> some View {
        card {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(AtmospherePalette.secondaryText)
            Text(value)
                .font(.title3.weight(.bold).monospacedDigit())
                .foregroundStyle(AtmospherePalette.primaryText)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
            if let sparkValues {
                PerfSparkline(values: sparkValues, tint: accent, maxReference: sparkMax)
            }
            Text(hint)
                .font(.caption2)
                .foregroundStyle(AtmospherePalette.mutedText)
                .lineLimit(1)
        }
    }

    private func statusRow(_ label: String, value: String, ok: Bool) -> some View {
        HStack(spacing: 8) {
            Circle()
                .fill(ok ? Color.green : Color.orange)
                .frame(width: 7, height: 7)
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(AtmospherePalette.primaryText)
            Spacer()
            Text(value)
                .font(.caption.monospaced())
                .foregroundStyle(AtmospherePalette.secondaryText)
                .lineLimit(1)
        }
    }

    private func metricRow(_ label: String, _ value: String, hint: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(label)
                    .font(.caption)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                Text(value)
                    .font(.caption.monospaced())
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .multilineTextAlignment(.trailing)
            }
            if let hint, !hint.isEmpty {
                Text(hint)
                    .font(.caption2)
                    .foregroundStyle(AtmospherePalette.mutedText)
            }
        }
    }

    private func formatMs(_ val: Double?) -> String {
        guard let val else { return "—" }
        return String(format: "%.1f ms", val)
    }

    // MARK: - 1 Hz Metrics Refresh (Bounded History)

    private func refreshMetrics() {
        let mem = PerformanceCoordinator.currentMemoryFootprintMB()
        let cpu = PerformanceCoordinator.currentProcessCPUPercent()
        memoryMB = mem
        cpuPct = cpu
        if let cpu {
            cpuHistory.append(cpu)
            if cpuHistory.count > maxHistoryPoints {
                cpuHistory.removeFirst(cpuHistory.count - maxHistoryPoints)
            }
        }
        if let mem {
            ramHistory.append(mem)
            if ramHistory.count > maxHistoryPoints {
                ramHistory.removeFirst(ramHistory.count - maxHistoryPoints)
            }
        }
        audioCacheMB = playerStore.getAudioCacheMb()
        offlineMB = playerStore.getOfflineDownloadsMb()
        motionMB = playerStore.getLockMotionCacheMb()
        let liveFrames = audioEngine.activeProgressiveRenderedFrames
        if liveFrames > 0 {
            perf.progressiveStreamDiagnostics.renderedFrames = liveFrames
        }
        lastRefreshAt = Date()
        Task {
            let artBytes = await ImageDiskCache.shared.totalBytes()
            artworkCacheMB = Double(artBytes) / (1024.0 * 1024.0)
        }
    }

    // MARK: - Export (Brief TXT & Full JSON)

    private func buildReportModel() -> DiagnosticExportReport {
        DiagnosticExportReport(
            generatedAt: ISO8601DateFormatter().string(from: Date()),
            appVersion: appVersion,
            appBuild: appBuild,
            buildIdentifier: "\(appVersion) (\(appBuild)) • Phase 18F.3 • rust:\(playerStore.coreBuildId)",
            deviceModel: deviceMachineId,
            osVersion: ProcessInfo.processInfo.operatingSystemVersionString,
            performanceProfile: perf.profile.rawValue,
            visualMode: perf.visualMode.rawValue,
            effectiveVisualStyle: perf.effectiveVisualStyle.rawValue,
            thermalState: thermalLabelRu,
            lowPowerMode: perf.isLowPowerMode,
            reduceMotion: perf.isReduceMotionEnabled,
            memoryFootprintMB: memoryMB,
            cpuPercent: cpuPct,
            estimatedDisplayCadenceHz: cadenceSampler.estimatedHz,
            startupTimings: perf.startupTimings,
            audioEngineState: audioEngine.isPlaying ? "Playing" : "Paused/Idle",
            audioFormat: audioEngine.activeAudioFormatSummary,
            activeDeck: audioEngine.activeDeckLabel,
            hasPreloadedDeck: audioEngine.hasInactiveDeckFile,
            playbackContextType: playerStore.playbackContext.redactedType,
            audioInterruptions: audioEngine.interruptionCount,
            audioCacheMB: audioCacheMB,
            offlineDownloadsMB: offlineMB,
            lockMotionCacheMB: motionMB,
            artworkCacheMB: artworkCacheMB,
            activeBackgroundTasks: perf.activeBackgroundTaskCount,
            networkDiagnostics: perf.networkDiagnostics,
            progressiveStreamDiagnostics: perf.progressiveStreamDiagnostics,
            resumeDiagnostics: perf.resumeDiagnostics,
            videoShotDiagnostics: perf.videoShotDiagnostics,
            analysisV2Diagnostics: perf.analysisV2Diagnostics,
            waveDiagnostics: perf.waveDiagnostics,
            shadowTransitionDiagnostics: perf.shadowTransitionDiagnostics,
            autoMixExecutionDiagnostics: perf.autoMixExecutionDiagnostics,
            autoMixReadiness: perf.autoMixReadiness,
            transitionHistory: perf.transitionHistory,
            strategyDistribution: perf.strategyDistribution,
            smartPreloadDiagnostics: perf.smartPreloadDiagnostics,
            smartQueueDiagnostics: perf.smartQueueDiagnostics,
            shuffleDiagnostics: perf.shuffleDiagnostics,
            loudnessDiagnostics: perf.loudnessDiagnostics,
            handoffAndSeekDiagnostics: perf.handoffAndSeekDiagnostics,
            recentTrackedTasks: perf.recentTrackedTasks,
            launchHistory: perf.launchHistory,
            sessionSummary: perf.currentSessionSummary(),
            sessionTimeSeries: perf.sessionTimeSeries,
            recentEvents: Array(perf.events.suffix(100))
        )
    }

    private func buildTxtExportFile() -> URL? {
        let r = buildReportModel()
        let ps = r.progressiveStreamDiagnostics
        let nd = r.networkDiagnostics
        let hs = r.handoffAndSeekDiagnostics
        let summary = """
        Flowly Performance Lab 2.0 — Краткий отчёт
        Generated: \(r.generatedAt)
        App: \(r.buildIdentifier) | Device: \(r.deviceModel)
        Profile: \(r.performanceProfile) (\(r.effectiveVisualStyle)) | Thermal: \(r.thermalState) | LPM: \(r.lowPowerMode)
        CPU: \(r.cpuPercent.map { String(format: "%.1f%%", $0) } ?? "N/A") | RAM: \(r.memoryFootprintMB.map { String(format: "%.1f MB", $0) } ?? "N/A") | FPS: \(r.estimatedDisplayCadenceHz.map { String(format: "%.1f Hz", $0) } ?? "N/A")
        Audio: \(r.audioEngineState) | \(r.audioFormat) | Deck \(r.activeDeck) | Interruptions: \(r.audioInterruptions)
        AutoMix: \(r.autoMixExecutionDiagnostics.executedStrategy) [DSP: \(r.autoMixExecutionDiagnostics.executedDspPreset)] | State: \(r.autoMixExecutionDiagnostics.transitionState) | Handoff: \(hs.lastHandoffMode) (\(String(format: "%.1f ms", hs.handoffGapMs)))
        Seek: \(hs.seekAccepted ? "OK" : "Fallback") (\(String(format: "%.1f ms", hs.seekLatencyMs))) req=\(String(format: "%.1fs", hs.requestedPositionSec)) act=\(String(format: "%.1fs", hs.actualPositionSec)) ui=\(String(format: "%.1fs", hs.uiPositionSec))\(hs.seekFallbackReason.map { " [\($0)]" } ?? "")
        Stream: \(ps.playbackPath) | TTFA: \(String(format: "%.1f ms", ps.actualTtfaMs > 0 ? ps.actualTtfaMs : nd.lastTimeToFirstAudioMs)) | Buffer: \(String(format: "%.1f ms", ps.bufferFillMs)) | Underruns: \(ps.underrunCount) | Retries: \(nd.retriesCount)
        Network: \(nd.lastEndpointHost) | TTFB: \(String(format: "%.1f ms", nd.lastHttpTtfbMs)) | Cache Hit/Miss: \(nd.cacheHits)/\(nd.cacheMisses)
        """
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_perf_summary.txt")
        try? summary.data(using: .utf8)?.write(to: url, options: .atomic)
        return url
    }

    private func buildJsonExportFile() -> URL? {
        let report = buildReportModel()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let jsonData = try? encoder.encode(report) else {
            return nil
        }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_perf_full.json")
        try? jsonData.write(to: url, options: .atomic)
        return url
    }
}
#endif
