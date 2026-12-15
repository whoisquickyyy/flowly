import SwiftUI

struct TrendsView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore

    enum TrendsTab: String, CaseIterable, Identifiable {
        case chart = "Чарт"
        case releases = "Новинки"
        case waves = "Волны"

        var id: String { rawValue }
    }

    @State private var selectedSubTab: TrendsTab = .chart
    @State private var newReleases: [FfiTrack] = []
    @State private var isLoadingReleases = false
    @State private var selectedArtistNav: String?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var scrollOffset: CGFloat = 0

    private let waveSeeds: [(title: String, subtitle: String, seed: String?, icon: String, colors: [Color])] = [
        ("Моя волна", "Под твой вкус", nil, "waveform", [Color.flowlyAccent, Color.purple]),
        ("Фонк", "Тёмный бит и дрифт", "genre:phonk", "bolt.fill", [Color(red: 0.55, green: 0.14, blue: 0.85), Color(red: 0.22, green: 0.08, blue: 0.42)]),
        ("Хип-хоп", "Свежий рэп и трэп", "genre:rap", "mic.fill", [Color(red: 0.90, green: 0.25, blue: 0.18), Color(red: 0.45, green: 0.08, blue: 0.12)]),
        ("Электроника", "Хаус, техно, брейкс", "genre:electronics", "waveform.path.ecg", [Color(red: 0.05, green: 0.58, blue: 0.65), Color(red: 0.06, green: 0.22, blue: 0.35)]),
        ("Рок", "Гитары и альтернатива", "genre:rock", "guitars.fill", [Color(red: 0.72, green: 0.12, blue: 0.28), Color(red: 0.28, green: 0.05, blue: 0.14)]),
        ("Бодрое", "Заряд энергии", "mood:energetic", "flame.fill", [Color(red: 0.92, green: 0.46, blue: 0.12), Color(red: 0.48, green: 0.18, blue: 0.06)]),
        ("Спокойное", "Вечерний чилл", "mood:calm", "moon.stars.fill", [Color(red: 0.18, green: 0.36, blue: 0.68), Color(red: 0.08, green: 0.14, blue: 0.32)]),
        ("Для работы", "Фокус без лишнего", "activity:work", "laptopcomputer", [Color(red: 0.14, green: 0.52, blue: 0.44), Color(red: 0.06, green: 0.22, blue: 0.22)])
    ]

    private var isPlayingTrends: Bool {
        audioEngine.isPlaying && playerStore.playbackContext == .chart
    }

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 20) {
                        Text("Тренды")
                            .font(AtmosphereTypography.pageTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            .padding(.top, 4)
                            .atmosphereScrollAnchor()

                        // Trends Sub-Tabs
                        HStack(spacing: 8) {
                            ForEach(TrendsTab.allCases) { tab in
                                let active = selectedSubTab == tab
                                Button {
                                    Haptics.light()
                                    withAnimation(AtmosphereMotion.snappy) {
                                        selectedSubTab = tab
                                    }
                                } label: {
                                    Text(tab.rawValue)
                                        .font(AtmosphereTypography.pill)
                                        .padding(.horizontal, 16)
                                        .padding(.vertical, 8)
                                        .background {
                                            if active {
                                                Capsule().fill(AtmospherePalette.primaryText)
                                            } else {
                                                Capsule().fill(.white.opacity(0.08))
                                            }
                                        }
                                        .overlay {
                                            if !active {
                                                Capsule().stroke(.white.opacity(0.14), lineWidth: 0.6)
                                            }
                                        }
                                        .foregroundStyle(active ? .black : AtmospherePalette.primaryText.opacity(0.86))
                                }
                                .buttonStyle(.plain)
                            }
                            Spacer()
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        switch selectedSubTab {
                        case .chart:
                            chartTabContent
                        case .releases:
                            releasesTabContent
                        case .waves:
                            wavesTabContent
                        }
                    }
                    .padding(.bottom, AtmosphereSpacing.dockClearance)
                }
                .atmosphereScrollTracking($scrollOffset)
                .refreshable {
                    await playerStore.loadTrends()
                    if selectedSubTab == .releases {
                        await loadNewReleases(force: true)
                    }
                }

                if let toastMessage {
                    HStack(spacing: 8) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(playerStore.effectiveAccentColor)
                        Text(toastMessage)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .background(.ultraThinMaterial, in: Capsule())
                    .overlay {
                        Capsule().stroke(.white.opacity(0.22), lineWidth: 0.75)
                    }
                    .shadow(color: .black.opacity(0.35), radius: 14, y: 6)
                    .padding(.top, 10)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .zIndex(10)
                }
            }
            .background {
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: .medium,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false,
                    scrollAttenuation: AtmosphereScrollMath.attenuation(for: scrollOffset)
                )
            }
            .navigationDestination(item: $selectedArtistNav) { artistName in
                ArtistDetailView(artistName: artistName)
            }
            .toolbar(.hidden, for: .navigationBar)
            .task(id: playerStore.isAuthorized) {
                if playerStore.chartTracks.isEmpty {
                    await playerStore.loadTrends()
                }
            }
            .task(id: selectedSubTab) {
                if selectedSubTab == .releases && newReleases.isEmpty {
                    await loadNewReleases(force: false)
                }
            }
        }
    }

    // MARK: - Chart Tab

    @ViewBuilder
    private var chartTabContent: some View {
        if playerStore.isLoadingTrends && playerStore.chartTracks.isEmpty {
            ProgressView("Загружаем чарт…")
                .tint(playerStore.effectiveAccentColor)
                .foregroundStyle(.white.opacity(0.75))
                .frame(maxWidth: .infinity)
                .padding(.top, 60)
        } else if playerStore.chartTracks.isEmpty {
            ContentUnavailableView(
                "Чарт пуст",
                systemImage: "flame",
                description: Text("Войди в Яндекс Музыку или потяни вниз для обновления")
            )
            .padding(.top, 40)
        } else {
            chartHeroCard
                .padding(.horizontal, FlowlyTokens.pageMargin)

            VStack(alignment: .leading, spacing: 10) {
                SectionHeader(title: "Топ чарта")
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                LazyVStack(spacing: 4) {
                    ForEach(Array(playerStore.chartTracks.enumerated()), id: \.offset) { idx, track in
                        HStack(spacing: 10) {
                            Text("\(idx + 1)")
                                .font(.subheadline.weight(.bold).monospacedDigit())
                                .foregroundStyle(idx < 3 ? playerStore.effectiveAccentColor : AtmospherePalette.mutedText)
                                .frame(width: 24, alignment: .center)

                            TrackRow(
                                track: track,
                                isCurrent: playerStore.currentTrack?.id == track.id,
                                isPlaying: audioEngine.isPlaying,
                                isLiked: playerStore.likedTrackIds.contains(track.id),
                                accent: playerStore.effectiveAccentColor,
                                onTap: {
                                    Task {
                                        await playerStore.playTrack(
                                            track,
                                            queueContext: playerStore.chartTracks,
                                            contextName: PlayerStore.PlaybackContext.chart.displayTitle
                                        )
                                    }
                                },
                                onToggleLike: {
                                    Task { await playerStore.toggleLike(track: track) }
                                },
                                onQueueNext: {
                                    playerStore.playNextInQueue(track)
                                    showToast("Сыграет следующим")
                                },
                                onNavigateArtist: {
                                    selectedArtistNav = track.artist
                                }
                            )
                        }
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    // MARK: - New Releases Tab

    @ViewBuilder
    private var releasesTabContent: some View {
        if isLoadingReleases && newReleases.isEmpty {
            ProgressView("Загружаем новинки…")
                .tint(playerStore.effectiveAccentColor)
                .foregroundStyle(.white.opacity(0.75))
                .frame(maxWidth: .infinity)
                .padding(.top, 60)
        } else if newReleases.isEmpty {
            ContentUnavailableView(
                "Новинки не найдены",
                systemImage: "sparkles",
                description: Text("Потяни вниз для обновления")
            )
            .padding(.top, 40)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                SectionHeader(title: "Свежие релизы")
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                LazyVStack(spacing: 4) {
                    ForEach(Array(newReleases.enumerated()), id: \.offset) { _, track in
                        TrackRow(
                            track: track,
                            isCurrent: playerStore.currentTrack?.id == track.id,
                            isPlaying: audioEngine.isPlaying,
                            isLiked: playerStore.likedTrackIds.contains(track.id),
                            accent: playerStore.effectiveAccentColor,
                            onTap: {
                                Task {
                                    await playerStore.playTrack(
                                        track,
                                        queueContext: newReleases,
                                        contextName: "Новинки"
                                    )
                                }
                            },
                            onToggleLike: {
                                Task { await playerStore.toggleLike(track: track) }
                            },
                            onQueueNext: {
                                playerStore.playNextInQueue(track)
                                showToast("Сыграет следующим")
                            },
                            onNavigateArtist: {
                                selectedArtistNav = track.artist
                            }
                        )
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    // MARK: - Waves Tab

    private var wavesTabContent: some View {
        let columns = [
            GridItem(.flexible(), spacing: 12),
            GridItem(.flexible(), spacing: 12)
        ]

        return VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "Волны по жанрам и настроению")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            LazyVGrid(columns: columns, spacing: 12) {
                ForEach(waveSeeds, id: \.title) { wave in
                    let isSelected = playerStore.currentContextName == "Моя волна" && playerStore.selectedWaveSeed == wave.seed
                    let accentTone = wave.colors.first ?? playerStore.effectiveAccentColor
                    Button {
                        Haptics.medium()
                        Task { await playerStore.startWave(seed: wave.seed) }
                        showToast("Волна: \(wave.title)")
                    } label: {
                        VStack(alignment: .leading, spacing: 12) {
                            HStack {
                                Image(systemName: wave.icon)
                                    .font(.system(size: 16, weight: .semibold))
                                    .foregroundStyle(isSelected ? .white : accentTone)
                                    .frame(width: 36, height: 36)
                                    .background(accentTone.opacity(0.18), in: Circle())
                                Spacer()
                                if isSelected && audioEngine.isPlaying {
                                    Image(systemName: "waveform")
                                        .font(.caption.bold())
                                        .foregroundStyle(playerStore.effectiveAccentColor)
                                }
                            }

                            VStack(alignment: .leading, spacing: 3) {
                                Text(wave.title)
                                    .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                Text(wave.subtitle)
                                    .font(AtmosphereTypography.metadata)
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .lineLimit(1)
                            }
                        }
                        .padding(14)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background {
                            ZStack(alignment: .topLeading) {
                                AtmospherePalette.surface.opacity(0.85)
                                RadialGradient(
                                    colors: [accentTone.opacity(isSelected ? 0.34 : 0.18), .clear],
                                    center: .topLeading,
                                    startRadius: 4,
                                    endRadius: 130
                                )
                            }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                                .stroke(isSelected ? accentTone.opacity(0.75) : AtmospherePalette.subtleBorder, lineWidth: isSelected ? 1.0 : 0.6)
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
        }
    }

    private var chartHeroCard: some View {
        let topTrack = playerStore.chartTracks.first

        return VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 16) {
                CachedAsyncImage(url: URL(string: topTrack?.artworkUrl ?? ""), targetSize: CGSize(width: 96, height: 96)) {
                    AtmospherePalette.surface
                        .overlay { Image(systemName: "flame.fill").foregroundStyle(AtmospherePalette.secondaryText) }
                }
                .frame(width: 96, height: 96)
                .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                }
                .shadow(color: .black.opacity(0.45), radius: 16, y: 8)

                VStack(alignment: .leading, spacing: 4) {
                    Text("#1 СЕЙЧАС В ТОПЕ")
                        .font(AtmosphereTypography.eyebrow)
                        .tracking(1.2)
                        .foregroundStyle(playerStore.effectiveAccentColor)

                    Text(topTrack?.title ?? "Чарт Яндекс Музыки")
                        .font(AtmosphereTypography.editorialSerif(size: 23, weight: .regular, italic: false))
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)

                    Text(topTrack?.artist ?? "\(playerStore.chartTracks.count) треков")
                        .font(AtmosphereTypography.body)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                }

                Spacer()
            }

            HStack(spacing: 10) {
                Button {
                    Haptics.medium()
                    if playerStore.playbackContext == .chart, playerStore.currentTrack != nil {
                        playerStore.togglePlayPause()
                    } else if let first = playerStore.chartTracks.first {
                        Task { await playerStore.playTrack(first, queueContext: playerStore.chartTracks, contextName: PlayerStore.PlaybackContext.chart.displayTitle) }
                    }
                } label: {
                    Label(isPlayingTrends ? "Пауза" : "Слушать", systemImage: isPlayingTrends ? "pause.fill" : "play.fill")
                        .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .foregroundStyle(.black)
                        .padding(.horizontal, 22)
                        .padding(.vertical, 10)
                        .background(AtmospherePalette.primaryText, in: Capsule())
                }
                .buttonStyle(.plain)

                Button {
                    Haptics.medium()
                    let shuffled = playerStore.chartTracks.shuffled()
                    if let pick = shuffled.first {
                        Task { await playerStore.playTrack(pick, queueContext: shuffled, contextName: PlayerStore.PlaybackContext.chart.displayTitle) }
                    }
                } label: {
                    Label("Перемешать", systemImage: "shuffle")
                        .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .padding(.horizontal, 18)
                        .padding(.vertical, 10)
                        .background(.white.opacity(0.08), in: Capsule())
                        .overlay {
                            Capsule().stroke(.white.opacity(0.16), lineWidth: 0.6)
                        }
                }
                .buttonStyle(.plain)

                Spacer()
            }
        }
        .padding(.vertical, 6)
    }

    private func loadNewReleases(force: Bool) async {
        if isLoadingReleases { return }
        if !force && !newReleases.isEmpty { return }
        isLoadingReleases = true
        defer { isLoadingReleases = false }

        // Fetch fresh hits via search + top chart artists
        await playerStore.search(query: "новинки 2026")
        if !playerStore.searchResults.isEmpty {
            newReleases = playerStore.searchResults
        } else {
            newReleases = Array(playerStore.chartTracks.reversed().prefix(20))
        }
    }

    private func showToast(_ message: String) {
        toastTask?.cancel()
        withAnimation(.spring(response: 0.32, dampingFraction: 0.85)) {
            toastMessage = message
        }
        toastTask = Task {
            try? await Task.sleep(for: .seconds(1.8))
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.25)) {
                toastMessage = nil
            }
        }
    }
}

struct TrackRowView: View {
    @Environment(PlayerStore.self) private var playerStore
    let track: FfiTrack
    var rank: Int? = nil

    var body: some View {
        HStack(spacing: 12) {
            if let rank {
                Text("\(rank)")
                    .font(.subheadline.weight(.bold).monospacedDigit())
                    .foregroundStyle(rank <= 3 ? Color.flowlyAccent : .secondary)
                    .frame(width: 26, alignment: .center)
            }

            CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 48, height: 48)) {
                Color.white.opacity(0.08)
                    .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
            }
            .frame(width: 48, height: 48)
            .clipShape(RoundedRectangle(cornerRadius: 8))

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(track.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(
                            track.id == playerStore.currentTrack?.id ? Color.flowlyAccent : .primary
                        )
                        .lineLimit(1)

                    if playerStore.aiTrackIds.contains(track.id) {
                        Text("AI")
                            .font(.caption2.bold())
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(.orange.opacity(0.22), in: Capsule())
                            .foregroundStyle(.orange)
                    }
                }
                Text(track.artist)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer()

            if track.id == playerStore.currentTrack?.id {
                Image(systemName: "waveform")
                    .foregroundStyle(Color.flowlyAccent)
            }
        }
        .contentShape(Rectangle())
    }
}
