import SwiftUI

struct SongDNAView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var analysis: TrackAudioAnalysis?
    @State private var isAnalyzing = false
    @State private var showArtist = false

    private enum AnalysisState {
        case pending
        case analyzing
        case ready
        case unavailable

        var label: String {
            switch self {
            case .pending: return "Ожидает анализа"
            case .analyzing: return "Анализируется"
            case .ready: return "Готово"
            case .unavailable: return "Недоступно"
            }
        }
    }

    private var track: FfiTrack? {
        playerStore.currentTrack
    }

    private var analysisState: AnalysisState {
        guard audioEngine.hasLoadedAudio else { return .unavailable }
        if analysis != nil { return .ready }
        if isAnalyzing { return .analyzing }
        return .pending
    }

    private var reliableBpm: Double? {
        guard let analysis, analysis.bpmReliability != .unavailable else { return nil }
        return analysis.detectedBpm
    }

    private var uncutStatusLabel: String {
        switch playerStore.uncutStatus {
        case .confirmedUncut: return "Без цензуры (Uncut)"
        case .censoredBySetting: return "Цензура по настройке"
        case .uncutUnavailable: return "Оригинал недоступен"
        case .unknownOriginal: return "Оригинал"
        }
    }

    private var streamDetails: AudioStreamDetails? {
        audioEngine.activeAudioDetails
    }

    var body: some View {
        NavigationStack {
            ScrollView(showsIndicators: false) {
                if let track {
                    VStack(alignment: .leading, spacing: 24) {
                        // Compact Atmosphere Track Header
                        HStack(spacing: 14) {
                            Group {
                                if let art = playerStore.currentArtwork {
                                    Image(uiImage: art)
                                        .resizable()
                                        .scaledToFill()
                                } else {
                                    CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 68, height: 68)) {
                                        AtmospherePalette.surface
                                    }
                                }
                            }
                            .frame(width: 68, height: 68)
                            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

                            VStack(alignment: .leading, spacing: 4) {
                                Text(track.title)
                                    .font(AtmosphereTypography.editorialSerif(size: 20, weight: .regular))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(2)

                                Text(track.artist)
                                    .font(AtmosphereTypography.ui(size: 14, weight: .regular))
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .lineLimit(1)

                                if !track.album.isEmpty {
                                    Text(track.album)
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.mutedText)
                                        .lineLimit(1)
                                }
                            }
                            Spacer()
                        }

                        // Technical Audio Stream Section
                        dnaSection("Аудиопоток") {
                            dnaRow("Категория", value: playerStore.audioIdentityCategory, accent: true)
                            if let d = streamDetails {
                                dnaHairline()
                                dnaRow("Кодек", value: d.codec)
                                if d.sampleRateHz > 0 {
                                    dnaHairline()
                                    let khz = Double(d.sampleRateHz) / 1000.0
                                    let srText = khz.truncatingRemainder(dividingBy: 1) == 0 ? "\(Int(khz)) кГц" : String(format: "%.1f кГц", khz)
                                    dnaRow("Частота дискретизации", value: srText)
                                }
                                if let bitDepth = d.bitDepth, d.isLossless {
                                    dnaHairline()
                                    dnaRow("Разрядность", value: "\(bitDepth) бит")
                                }
                                if let bitrate = d.bitrateKbps, !d.isLossless {
                                    dnaHairline()
                                    dnaRow("Битрейт", value: "\(bitrate) kbps")
                                }
                                dnaHairline()
                                dnaRow("Каналы", value: d.channelCount == 2 ? "Стерео (2 ch)" : "\(d.channelCount) ch")
                            }
                        }

                        // Track & Analysis Section
                        dnaSection("Анализ и структура") {
                            dnaRow("Статус анализа", value: analysisState.label, accent: analysisState == .ready)
                            if let analysis {
                                dnaHairline()
                                if let bpm = reliableBpm {
                                    let confPct = Int((analysis.bpmConfidence * 100).rounded())
                                    let bpmText = String(format: "%.1f BPM · %@ (%d%%)", bpm, analysis.bpmReliability.russianLabel, confPct)
                                    dnaRow("Темп (BPM)", value: bpmText)
                                } else {
                                    dnaRow("Темп (BPM)", value: "Недоступно")
                                }

                                dnaHairline()
                                if analysis.beatGridReliability != .unavailable && !analysis.beatGridSec.isEmpty {
                                    dnaRow("Сетка долей", value: "\(analysis.beatGridSec.count) долей · \(analysis.downbeatsSec.count) тактов")
                                } else {
                                    dnaRow("Сетка долей", value: "Недоступно")
                                }

                                dnaHairline()
                                if analysis.keyReliability != .unavailable,
                                   let keyName = analysis.keyName {
                                    let camelot = analysis.camelotKey.map { " (\($0))" } ?? ""
                                    let confPct = Int((analysis.keyConfidence * 100).rounded())
                                    dnaRow("Тональность", value: "\(keyName)\(camelot) · \(confPct)%")
                                } else {
                                    dnaRow("Тональность", value: "Недоступно")
                                }

                                dnaHairline()
                                if analysis.loudnessReliability != .unavailable,
                                   let lufs = analysis.integratedLufs {
                                    let lraText = analysis.loudnessRangeLu.map { String(format: " · LRA %.1f LU", $0) } ?? ""
                                    dnaRow("Громкость (EBU R128)", value: String(format: "%.1f LUFS%@", lufs, lraText))
                                } else {
                                    dnaRow("Громкость (EBU R128)", value: "Недоступно")
                                }

                                if let peak = analysis.samplePeakDb {
                                    dnaHairline()
                                    dnaRow("Пиковый уровень (Sample Peak)", value: String(format: "%.1f dBFS", peak))
                                }

                                if analysis.cueReliability != .unavailable {
                                    dnaHairline()
                                    dnaRow("Точки входа / выхода", value: String(format: "%.1f с / %.1f с", analysis.headCueSec, analysis.tailCueSec))
                                }

                                dnaHairline()
                                dnaRow("Энергия трека", value: "\(Int((analysis.averageEnergy * 100).rounded()))%")

                                dnaHairline()
                                dnaRow("Вокал (начало / финал)", value: "\(Int((analysis.headVocal * 100).rounded()))% / \(Int((analysis.tailVocal * 100).rounded()))%")

                                if !analysis.waveformOverview.isEmpty {
                                    dnaHairline()
                                    VStack(alignment: .leading, spacing: 8) {
                                        Text("Форма волны")
                                            .font(AtmosphereTypography.ui(size: 13, weight: .regular))
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                        dnaWaveformStrip(analysis.waveformOverview)
                                    }
                                    .padding(.vertical, 10)
                                }

                                if !analysis.limitations.isEmpty {
                                    dnaHairline()
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text("Ограничения анализа")
                                            .font(AtmosphereTypography.ui(size: 12, weight: .medium))
                                            .foregroundStyle(AtmospherePalette.mutedText)
                                        ForEach(analysis.limitations, id: \.self) { note in
                                            Text("• \(note)")
                                                .font(AtmosphereTypography.metadata)
                                                .foregroundStyle(AtmospherePalette.mutedText)
                                        }
                                    }
                                    .padding(.vertical, 8)
                                }
                            }
                            dnaHairline()
                            dnaRow("Длительность", value: formatDuration(track.durationSec))
                            if let genre = track.genre, !genre.isEmpty {
                                dnaHairline()
                                dnaRow("Жанр", value: genre.capitalized)
                            }
                            if let year = track.releaseYear {
                                dnaHairline()
                                dnaRow("Год", value: "\(year)")
                            }
                            dnaHairline()
                            dnaRow("Flowly Uncut", value: uncutStatusLabel)
                        }

                        // Artist Action
                        Button {
                            showArtist = true
                        } label: {
                            HStack {
                                Label("Открыть страницу артиста", systemImage: "person.crop.circle")
                                    .font(AtmosphereTypography.ui(size: 14, weight: .medium))
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.system(size: 11, weight: .semibold))
                            }
                            .foregroundStyle(playerStore.effectiveAccentColor)
                            .padding(.vertical, 6)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.vertical, 14)
                }
            }
            .background(AtmospherePalette.oledBlack.ignoresSafeArea())
            .navigationTitle("Song DNA")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Готово") { dismiss() }
                }
            }
            .navigationDestination(isPresented: $showArtist) {
                if let artist = track?.artist.split(separator: ",").first.map({ $0.trimmingCharacters(in: .whitespaces) }) {
                    ArtistDetailView(artistName: artist)
                }
            }
            .task(id: track?.id) {
                // Read cached analysis & in-flight state only; never launch heavy analysis on open.
                guard let id = track?.id else {
                    analysis = nil
                    isAnalyzing = false
                    return
                }
                analysis = await TrackAnalyzer.shared.cached(id)
                isAnalyzing = await TrackAnalyzer.shared.isAnalyzing(id)
                while analysis == nil && isAnalyzing && !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(350))
                    if Task.isCancelled { break }
                    analysis = await TrackAnalyzer.shared.cached(id)
                    isAnalyzing = await TrackAnalyzer.shared.isAnalyzing(id)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    @ViewBuilder
    private func dnaSection<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(AtmosphereTypography.editorialSerif(size: 18, weight: .regular))
                .foregroundStyle(AtmospherePalette.primaryText)
                .padding(.bottom, 2)

            VStack(spacing: 0) {
                content()
            }
        }
    }

    private func dnaRow(_ label: String, value: String, accent: Bool = false) -> some View {
        HStack {
            Text(label)
                .font(AtmosphereTypography.ui(size: 14, weight: .regular))
                .foregroundStyle(AtmospherePalette.secondaryText)
            Spacer()
            Text(value)
                .font(AtmosphereTypography.ui(size: 14, weight: .medium))
                .foregroundStyle(accent ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText)
                .multilineTextAlignment(.trailing)
        }
        .padding(.vertical, 10)
    }

    private func dnaHairline() -> some View {
        Rectangle()
            .fill(Color.white.opacity(0.08))
            .frame(height: 0.5)
    }

    private func formatDuration(_ sec: UInt32) -> String {
        String(format: "%d:%02d", sec / 60, sec % 60)
    }

    private func dnaWaveformStrip(_ samples: [Float]) -> some View {
        HStack(alignment: .center, spacing: 2) {
            ForEach(Array(samples.enumerated()), id: \.offset) { _, value in
                Capsule(style: .continuous)
                    .fill(playerStore.effectiveAccentColor.opacity(0.85))
                    .frame(maxWidth: .infinity)
                    .frame(height: max(3, CGFloat(value) * 28))
            }
        }
        .frame(height: 30)
    }
}
