import SwiftUI

struct SongDNAView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var analysis: TrackAudioAnalysis?
    @State private var showArtist = false

    private var track: FfiTrack? {
        playerStore.currentTrack
    }

    private var bpmValue: Int? {
        if let bpm = analysis?.bpm ?? playerStore.currentBpm {
            return Int(bpm.rounded())
        }
        return nil
    }

    private var tempoCharacter: String {
        guard let bpm = bpmValue else { return "Анализируется" }
        switch bpm {
        case ..<76: return "Largo · Медленный"
        case 76..<100: return "Andante · Спокойный"
        case 100..<124: return "Moderato · Качёвый"
        case 124..<145: return "Allegro · Танцевальный"
        default: return "Presto · Быстрый"
        }
    }

    var body: some View {
        NavigationStack {
            ScrollView(showsIndicators: false) {
                if let track {
                    VStack(alignment: .leading, spacing: 20) {
                        // Track Hero Header
                        HStack(spacing: 14) {
                            Group {
                                if let art = playerStore.currentArtwork {
                                    Image(uiImage: art)
                                        .resizable()
                                        .scaledToFill()
                                } else {
                                    CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 72, height: 72)) {
                                        Color.white.opacity(0.1)
                                    }
                                }
                            }
                            .frame(width: 72, height: 72)
                            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))

                            VStack(alignment: .leading, spacing: 4) {
                                Text("SONG DNA")
                                    .font(.caption2.weight(.black))
                                    .tracking(1.2)
                                    .foregroundStyle(playerStore.effectiveAccentColor)

                                Text(track.title)
                                    .font(.title3.bold())
                                    .foregroundStyle(.white)
                                    .lineLimit(2)

                                Text(track.artist)
                                    .font(.subheadline)
                                    .foregroundStyle(.white.opacity(0.7))
                                    .lineLimit(1)
                            }
                            Spacer()
                        }
                        .padding(16)
                        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: 18, style: .continuous)
                                .stroke(.white.opacity(0.16), lineWidth: 0.7)
                        }

                        // 2-Column DNA Metrics Grid
                        let columns = [
                            GridItem(.flexible(), spacing: 10),
                            GridItem(.flexible(), spacing: 10)
                        ]

                        LazyVGrid(columns: columns, spacing: 10) {
                            dnaMetricCard(
                                icon: "gauge.with.needle",
                                title: "Темп (BPM)",
                                value: bpmValue.map { "\($0) BPM" } ?? "—",
                                detail: tempoCharacter
                            )

                            dnaMetricCard(
                                icon: "waveform",
                                title: "Качество потока",
                                value: playerStore.activeAudioBadge,
                                detail: "Локальный кэш"
                            )

                            dnaMetricCard(
                                icon: "music.note",
                                title: "Жанр",
                                value: track.genre?.capitalized ?? "Не указан",
                                detail: track.releaseYear.map { "\($0) год" } ?? "Яндекс Музыка"
                            )

                            dnaMetricCard(
                                icon: "clock",
                                title: "Длительность",
                                value: formatDuration(track.durationSec),
                                detail: analysis.map { String(format: "Интро %.1fс", $0.headCueSec) } ?? "Полный трек"
                            )
                        }

                        // Vocal & Energy DNA
                        if let analysis {
                            VStack(alignment: .leading, spacing: 12) {
                                Text("Структура и вокал")
                                    .font(.system(size: 13, weight: .bold))
                                    .foregroundStyle(.white)

                                dnaProgressRow(
                                    label: "Вокал в начале (интро)",
                                    fraction: min(max(analysis.headVocal, 0), 1)
                                )
                                dnaProgressRow(
                                    label: "Вокал в конце (аутро)",
                                    fraction: min(max(analysis.tailVocal, 0), 1)
                                )
                            }
                            .padding(14)
                            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                            .overlay {
                                RoundedRectangle(cornerRadius: 16, style: .continuous)
                                    .stroke(.white.opacity(0.12), lineWidth: 0.6)
                            }
                        }

                        // Album, Flags & Actions
                        VStack(spacing: 10) {
                            if !track.album.isEmpty {
                                HStack {
                                    Label("Альбом", systemImage: "square.stack")
                                        .font(.subheadline)
                                        .foregroundStyle(.white.opacity(0.7))
                                    Spacer()
                                    Text(track.album)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(.white)
                                        .lineLimit(1)
                                }
                            }

                            HStack {
                                Label("Версия трека", systemImage: "checkmark.shield")
                                    .font(.subheadline)
                                    .foregroundStyle(.white.opacity(0.7))
                                Spacer()
                                Text(playerStore.uncutStatus == .confirmedUncut ? "Flowly Uncut (без цензуры)" : playerStore.uncutStatus.titleRu)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(playerStore.uncutStatus == .confirmedUncut ? playerStore.effectiveAccentColor : .white)
                            }

                            if playerStore.isCurrentAiTrack {
                                HStack {
                                    Label("AI-проверка (slopless)", systemImage: "exclamationmark.triangle")
                                        .font(.subheadline)
                                        .foregroundStyle(.orange)
                                    Spacer()
                                    Text("Обнаружен AI")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(.orange)
                                }
                            }

                            Divider().overlay(.white.opacity(0.1))

                            Button {
                                showArtist = true
                            } label: {
                                HStack {
                                    Label("Открыть страницу артиста", systemImage: "person.crop.circle")
                                        .font(.subheadline.weight(.semibold))
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption.bold())
                                }
                                .foregroundStyle(playerStore.effectiveAccentColor)
                            }
                        }
                        .padding(14)
                        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .stroke(.white.opacity(0.12), lineWidth: 0.6)
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .padding(.vertical, 12)
                }
            }
            .background {
                AtmosphereBackground(
                    mode: .cover,
                    intensity: .medium,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )
            }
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
            .task {
                if let id = track?.id {
                    analysis = await TrackAnalyzer.shared.cached(id)
                }
            }
        }
    }

    private func dnaMetricCard(icon: String, title: String, value: String, detail: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.caption.bold())
                    .foregroundStyle(playerStore.effectiveAccentColor)
                Text(title)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.62))
            }
            Text(value)
                .font(.headline.bold())
                .foregroundStyle(.white)
                .lineLimit(1)
            Text(detail)
                .font(.system(size: 11))
                .foregroundStyle(.white.opacity(0.5))
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(.white.opacity(0.12), lineWidth: 0.6)
        }
    }

    private func dnaProgressRow(label: String, fraction: Double) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(label)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.75))
                Spacer()
                Text("\(Int((fraction * 100).rounded()))%")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(.white)
            }
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(.white.opacity(0.12))
                    Capsule()
                        .fill(playerStore.effectiveAccentColor)
                        .frame(width: geo.size.width * CGFloat(fraction))
                }
            }
            .frame(height: 6)
        }
    }

    private func formatDuration(_ sec: UInt32) -> String {
        String(format: "%d:%02d", sec / 60, sec % 60)
    }
}
