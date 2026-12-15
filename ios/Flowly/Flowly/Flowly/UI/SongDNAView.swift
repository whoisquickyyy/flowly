import SwiftUI

struct SongDNAView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var analysis: TrackAudioAnalysis?
    @State private var isAnalyzing = false
    @State private var showArtist = false

    private enum AnalysisState {
        case notStarted
        case running
        case completed
        case unavailable

        var label: String {
            switch self {
            case .notStarted: return "Не начат"
            case .running: return "Выполняется"
            case .completed: return "Завершён"
            case .unavailable: return "Недоступен"
            }
        }
    }

    private var track: FfiTrack? {
        playerStore.currentTrack
    }

    private var analysisState: AnalysisState {
        guard audioEngine.hasLoadedAudio else { return .unavailable }
        if analysis != nil { return .completed }
        if isAnalyzing { return .running }
        return .notStarted
    }

    private var bpmValue: Int? {
        if let bpm = analysis?.bpm ?? playerStore.currentBpm {
            return Int(bpm.rounded())
        }
        return nil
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
                        dnaSection("Параметры трека") {
                            dnaRow("Анализ аудио", value: analysisState.label)
                            if let bpmValue {
                                dnaHairline()
                                dnaRow("Темп (BPM)", value: "\(bpmValue)")
                            }
                            if let analysis {
                                dnaHairline()
                                dnaRow("Точка входа", value: String(format: "%.1f с", analysis.headCueSec))
                                dnaHairline()
                                dnaRow("Вокал (начало / финал)", value: "\(Int((analysis.headVocal * 100).rounded()))% / \(Int((analysis.tailVocal * 100).rounded()))%")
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

                        Text("Расширенный спектральный и гармонический анализ появится в Phase 12A.")
                            .font(AtmosphereTypography.metadata)
                            .foregroundStyle(AtmospherePalette.mutedText)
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
}
