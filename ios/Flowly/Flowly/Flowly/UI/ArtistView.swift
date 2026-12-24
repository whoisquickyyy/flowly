import SwiftUI

struct ArtistDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.flowlyVisualStyle) private var visualStyle
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let artistName: String

    @State private var info: FfiArtistInfo?
    @State private var personalStats: ArtistPersonalStats?
    @State private var isLoading = true
    @State private var showAllPopular = false
    @State private var showFullBio = false
    @State private var selectedFilter: DiscographyFilter = .all
    @State private var isShufflingAllTracks = false
    @State private var showHeroTitleInNav = false

    private var isEco: Bool {
        PerformanceCoordinator.shared.profile != .normal
    }

    private var surfaceBg: Color {
        playerStore.oledModeEnabled ? AtmospherePalette.oledBlack : AtmospherePalette.void
    }

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .auto,
                intensity: isEco ? .low : .high,
                accent: playerStore.effectiveAccentColor,
                artworkSource: URL(string: info?.artworkUrl ?? "").map { .url($0) } ?? .none,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: !isEco && playerStore.atmosphereGrainEnabled,
                showWaves: false
            )

            if isLoading {
                VStack(spacing: 12) {
                    ProgressView()
                        .tint(.white)
                        .scaleEffect(1.1)
                    Text("Загружаем артиста…")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.white.opacity(0.65))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let info {
                ScrollView(showsIndicators: false) {
                    LazyVStack(alignment: .leading, spacing: 22) {
                        // 1. Hero + имя + слушатели
                        ArtistHeroHeader(
                            info: info,
                            surfaceBg: surfaceBg,
                            enableParallax: !isEco && !reduceMotion && visualStyle != .classic,
                            onTitleVisibilityChange: { visible in
                                if showHeroTitleInNav != visible {
                                    showHeroTitleInNav = visible
                                }
                            }
                        )

                        // 2. Панель действий
                        ArtistActionBar(
                            info: info,
                            isShufflingAllTracks: $isShufflingAllTracks,
                            onShuffleAllTracks: {
                                Task { await shuffleAllArtistTracks(info: info) }
                            }
                        )
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        .padding(.top, -8)

                        if let syncError = playerStore.likedArtistsSyncError {
                            Text(syncError)
                                .font(AtmosphereTypography.caption)
                                .foregroundStyle(.orange)
                                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        }

                        // 3. Последний релиз
                        if let latest = info.latestRelease {
                            LatestReleaseSection(release: latest)
                        }

                        // 4. Популярные треки
                        if !info.popularTracks.isEmpty {
                            PopularTracksSection(
                                artistName: info.name,
                                tracks: info.popularTracks,
                                showAll: $showAllPopular
                            )
                        }

                        // 5. Твоя история с артистом
                        if let personalStats, personalStats.hasAnyStats {
                            ArtistPersonalHistorySection(stats: personalStats)
                        }

                        // 6. Дискография
                        let totalDiscographyCount = info.albums.count + info.singles.count + info.eps.count
                        if totalDiscographyCount > 0 {
                            DiscographySection(
                                info: info,
                                selectedFilter: $selectedFilter
                            )
                        }

                        // 7. Совместные релизы и участия
                        if !info.appearances.isEmpty {
                            ReleaseCarousel(
                                title: "Совместные релизы и участия",
                                releases: info.appearances
                            )
                        }

                        // 8. Об артисте (биография + жанры)
                        if info.bio != nil || !info.genres.isEmpty {
                            AboutArtistSection(
                                bio: info.bio,
                                genres: info.genres,
                                showFullBio: $showFullBio
                            )
                        }

                        // 9. Похожие артисты
                        if !info.similarArtists.isEmpty {
                            SimilarArtistsSection(artists: info.similarArtists)
                        }
                    }
                    .padding(.bottom, AtmosphereSpacing.dockClearance)
                }
                .coordinateSpace(name: "artistScroll")
                .ignoresSafeArea(edges: .top)
            } else {
                ContentUnavailableView("Артист не найден", systemImage: "person.slash")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(SwipeBackEnabler())
        .navigationBarBackButtonHidden(true)
        .toolbar(.hidden, for: .navigationBar)
        .overlay(alignment: .topLeading) {
            HStack(spacing: 10) {
                Button {
                    Haptics.light()
                    dismiss()
                } label: {
                    Image(systemName: "chevron.left")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(.white)
                        .frame(width: 36, height: 36)
                        .background(.black.opacity(0.42), in: Circle())
                        .overlay {
                            Circle().stroke(.white.opacity(0.16), lineWidth: 0.7)
                        }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Назад")

                if showHeroTitleInNav, let name = info?.name {
                    Text(name)
                        .font(AtmosphereTypography.cardTitle)
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .lineLimit(1)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(.black.opacity(0.55), in: Capsule())
                        .transition(.opacity)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
            .padding(.top, 8)
        }
        .task(id: artistName) {
            isLoading = true
            async let infoTask = playerStore.loadArtistInfo(name: artistName)
            async let statsTask = playerStore.personalStats(forArtistName: artistName)
            async let likesTask: Void = playerStore.syncLikedArtists()
            let (loadedInfo, loadedStats, _) = await (infoTask, statsTask, likesTask)
            info = loadedInfo
            personalStats = loadedStats
            isLoading = false
        }
    }

    private func shuffleAllArtistTracks(info: FfiArtistInfo) async {
        guard !isShufflingAllTracks else { return }
        isShufflingAllTracks = true
        defer { isShufflingAllTracks = false }
        let fetched = await playerStore.loadArtistTracks(artistId: info.id, page: 0, pageSize: 100)
        let pool = fetched.isEmpty ? info.popularTracks : fetched
        guard !pool.isEmpty else { return }
        await playerStore.playShuffled(tracks: pool, contextName: info.name)
    }
}

// MARK: - 1. Hero Header (Lightweight Parallax)

private struct ArtistHeroHeader: View {
    let info: FfiArtistInfo
    let surfaceBg: Color
    let enableParallax: Bool
    let onTitleVisibilityChange: (Bool) -> Void

    private let baseHeight: CGFloat = 356

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            Group {
                if enableParallax {
                    GeometryReader { geo in
                        let minY = geo.frame(in: .named("artistScroll")).minY
                        let stretch = minY > 0 ? minY : 0
                        FramedArtistImage(
                            url: URL(string: info.artworkUrl ?? ""),
                            width: nil,
                            height: baseHeight + stretch,
                            targetSize: CGSize(width: 480, height: 420)
                        )
                        .frame(width: geo.size.width, height: baseHeight + stretch)
                        .offset(y: minY > 0 ? -minY : 0)
                        .onChange(of: minY < -220) { _, passed in
                            onTitleVisibilityChange(passed)
                        }
                    }
                    .frame(height: baseHeight)
                } else {
                    FramedArtistImage(
                        url: URL(string: info.artworkUrl ?? ""),
                        width: nil,
                        height: baseHeight,
                        targetSize: CGSize(width: 440, height: 360)
                    )
                    .frame(maxWidth: .infinity)
                }
            }
            .overlay {
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.35), location: 0.0),
                        .init(color: .clear, location: 0.34),
                        .init(color: surfaceBg.opacity(0.62), location: 0.72),
                        .init(color: surfaceBg.opacity(0.95), location: 0.92),
                        .init(color: surfaceBg, location: 1.0)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }

            VStack(alignment: .leading, spacing: 6) {
                Text(info.name)
                    .font(AtmosphereTypography.editorialSerif(size: 40, weight: .regular, italic: false))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(2)
                    .minimumScaleFactor(0.62)
                    .allowsTightening(true)

                if let listeners = info.monthlyListeners {
                    Text(FlowlyFormatters.listenersCount(listeners))
                        .font(AtmosphereTypography.metadata)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
            .padding(.bottom, 12)
        }
    }
}

// MARK: - 2. Action Bar (Isolated Playback State)

private struct ArtistActionBar: View {
    @Environment(PlayerStore.self) private var playerStore
    let info: FfiArtistInfo
    @Binding var isShufflingAllTracks: Bool
    let onShuffleAllTracks: () -> Void

    var body: some View {
        let isFollowed = playerStore.isArtistLiked(artistId: info.id)

        HStack(spacing: 10) {
            Button {
                Haptics.light()
                Task { await playerStore.toggleArtistFollow(artistId: info.id) }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: isFollowed ? "checkmark" : "plus")
                        .font(.system(size: 13, weight: .semibold))
                    Text(isFollowed ? "Вы подписаны" : "Подписаться")
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                }
                .foregroundStyle(isFollowed ? .black : AtmospherePalette.primaryText)
                .padding(.horizontal, 14)
                .frame(height: 36)
                .fixedSize(horizontal: true, vertical: false)
                .background {
                    if isFollowed {
                        Capsule().fill(AtmospherePalette.primaryText)
                    } else {
                        Capsule().fill(Color.white.opacity(0.08))
                    }
                }
                .overlay {
                    if !isFollowed {
                        Capsule().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.7)
                    }
                }
            }
            .buttonStyle(.plain)

            if let firstId = info.popularTracks.first?.id {
                Button {
                    Haptics.medium()
                    Task { await playerStore.startWave(seed: "track:\(firstId)") }
                } label: {
                    Image(systemName: "waveform")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .frame(width: 36, height: 36)
                        .background(Color.white.opacity(0.08), in: Circle())
                        .overlay {
                            Circle().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.7)
                        }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Волна по артисту")
            }

            if !info.popularTracks.isEmpty {
                Button {
                    Haptics.medium()
                    Task {
                        await playerStore.playShuffled(
                            tracks: info.popularTracks,
                            contextName: info.name
                        )
                    }
                } label: {
                    Image(systemName: "shuffle")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(AtmospherePalette.primaryText.opacity(0.88))
                        .frame(width: 36, height: 36)
                        .background(Color.white.opacity(0.08), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Перемешать")
            }

            Menu {
                if let firstId = info.popularTracks.first?.id {
                    Button {
                        Task { await playerStore.startWave(seed: "track:\(firstId)") }
                    } label: {
                        Label("Запустить волну по артисту", systemImage: "waveform")
                    }
                }

                Button {
                    onShuffleAllTracks()
                } label: {
                    Label(
                        isShufflingAllTracks ? "Загружаем треки…" : "Перемешать все треки",
                        systemImage: "shuffle"
                    )
                }
                .disabled(isShufflingAllTracks)

                if let url = URL(string: info.externalUrl) {
                    ShareLink(item: url) {
                        Label("Поделиться артистом", systemImage: "square.and.arrow.up")
                    }
                }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(width: 36, height: 36)
            }
            .accessibilityLabel("Действия")

            Spacer(minLength: 4)

            if !info.popularTracks.isEmpty {
                ArtistPlayButton(
                    artistName: info.name,
                    popularTracks: info.popularTracks
                )
            }
        }
    }
}

private struct ArtistPlayButton: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let artistName: String
    let popularTracks: [FfiTrack]

    var body: some View {
        let isArtistPlaying = audioEngine.isPlaying && playerStore.currentContextName == artistName
        Button {
            Haptics.medium()
            if isArtistPlaying {
                playerStore.togglePlayPause()
            } else if let first = popularTracks.first {
                Task {
                    await playerStore.playTrack(
                        first,
                        queueContext: popularTracks,
                        contextName: artistName
                    )
                }
            }
        } label: {
            Image(systemName: isArtistPlaying ? "pause.fill" : "play.fill")
                .font(.title2.bold())
                .foregroundStyle(.black)
                .frame(width: 52, height: 52)
                .background(playerStore.effectiveAccentColor, in: Circle())
                .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isArtistPlaying ? "Пауза" : "Слушать")
    }
}

// MARK: - 3. Latest Release

private struct LatestReleaseSection: View {
    let release: FfiArtistRelease

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Последний релиз")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            NavigationLink {
                AlbumDetailView(release: release)
            } label: {
                HStack(spacing: 14) {
                    CachedAsyncImage(
                        url: URL(string: release.artworkUrl),
                        targetSize: CGSize(width: 84, height: 84)
                    ) {
                        AtmospherePalette.surface
                    }
                    .frame(width: 84, height: 84)
                    .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))

                    VStack(alignment: .leading, spacing: 4) {
                        Text(localizedReleaseType(release.releaseType).uppercased())
                            .font(AtmosphereTypography.eyebrow)
                            .foregroundStyle(AtmospherePalette.secondaryText)

                        Text(release.title)
                            .font(AtmosphereTypography.cardTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .lineLimit(2)

                        Text(releaseMetadataLine(release, includeType: false))
                            .font(AtmosphereTypography.metadata)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }

                    Spacer(minLength: 8)

                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.mutedText)
                }
                .padding(12)
                .flowlySurface(in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
            .buttonStyle(.plain)
        }
    }
}

// MARK: - 4. Popular Tracks (Isolated Active Row)

private struct PopularTracksSection: View {
    let artistName: String
    let tracks: [FfiTrack]
    @Binding var showAll: Bool

    var body: some View {
        let visibleCount = showAll ? min(tracks.count, 10) : min(tracks.count, 5)
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                SectionHeader(title: "Популярное")
                Spacer()
                if tracks.count > 5 {
                    Button {
                        withAnimation(AtmosphereMotion.snappy) {
                            showAll.toggle()
                        }
                    } label: {
                        Text(showAll ? "Свернуть" : "Ещё")
                            .font(AtmosphereTypography.pill)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ForEach(Array(tracks.prefix(visibleCount).enumerated()), id: \.element.id) { idx, track in
                ArtistTrackRow(
                    index: idx,
                    track: track,
                    queueContext: tracks,
                    contextName: artistName
                )
            }
        }
    }
}

private struct ArtistTrackRow: View {
    @Environment(PlayerStore.self) private var playerStore
    let index: Int
    let track: FfiTrack
    let queueContext: [FfiTrack]
    let contextName: String

    var body: some View {
        let isCurrent = playerStore.currentTrack?.id == track.id
        Button {
            Haptics.light()
            Task {
                await playerStore.playTrack(
                    track,
                    queueContext: queueContext,
                    contextName: contextName
                )
            }
        } label: {
            HStack(spacing: 12) {
                Text("\(index + 1)")
                    .font(.subheadline.monospacedDigit().weight(.semibold))
                    .foregroundStyle(isCurrent ? playerStore.effectiveAccentColor : AtmospherePalette.secondaryText)
                    .frame(width: 22, alignment: .center)

                TrackRowView(track: track)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
        }
        .buttonStyle(.plain)
    }
}

// MARK: - 5. Personal History Stats

private struct ArtistPersonalHistorySection: View {
    let stats: ArtistPersonalStats

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                SectionHeader(title: "Твоя история с артистом")
                Text("По локальной истории Flowly")
                    .font(AtmosphereTypography.caption)
                    .foregroundStyle(AtmospherePalette.secondaryText)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            LazyVGrid(
                columns: [
                    GridItem(.flexible(), spacing: 10),
                    GridItem(.flexible(), spacing: 10)
                ],
                spacing: 10
            ) {
                if stats.playsCount > 0 {
                    statTile(title: "Прослушивания", value: FlowlyFormatters.grouped(stats.playsCount))
                }
                if stats.estimatedListeningMinutes > 0 {
                    statTile(
                        title: "Время (оценка по истории)",
                        value: "~\(FlowlyFormatters.grouped(stats.estimatedListeningMinutes)) мин"
                    )
                }
                if stats.likedCount > 0 {
                    statTile(title: "Любимые треки", value: FlowlyFormatters.grouped(stats.likedCount))
                }
                if let rank = stats.topRank {
                    statTile(title: "Место в личном топе", value: "#\(rank)")
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
        }
    }

    private func statTile(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(value)
                .font(AtmosphereTypography.editorialSerif(size: 24, weight: .regular, italic: false))
                .foregroundStyle(AtmospherePalette.primaryText)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
            Text(title)
                .font(AtmosphereTypography.caption)
                .foregroundStyle(AtmospherePalette.secondaryText)
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .flowlySurface(in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
        }
    }
}

// MARK: - 6. Discography with Filter Chips & All Releases Navigation

private struct DiscographySection: View {
    @Environment(PlayerStore.self) private var playerStore
    let info: FfiArtistInfo
    @Binding var selectedFilter: DiscographyFilter

    private var availableFilters: [DiscographyFilter] {
        DiscographyFilter.availableFilters(
            albumsCount: info.albums.count,
            singlesCount: info.singles.count,
            epsCount: info.eps.count
        )
    }

    private var filteredReleases: [FfiArtistRelease] {
        switch selectedFilter {
        case .all:
            return (info.albums + info.eps + info.singles).sorted { ($0.year ?? 0) > ($1.year ?? 0) }
        case .albums:
            return info.albums
        case .singles:
            return info.singles
        case .ep:
            return info.eps
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                SectionHeader(title: "Дискография")
                Spacer()
                NavigationLink {
                    AllReleasesView(
                        artistName: info.name,
                        albums: info.albums,
                        singles: info.singles,
                        eps: info.eps,
                        initialFilter: selectedFilter
                    )
                } label: {
                    Text("Все релизы")
                        .font(AtmosphereTypography.pill)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            if availableFilters.count > 1 {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(availableFilters) { filter in
                            let isSelected = selectedFilter == filter
                            Button {
                                Haptics.light()
                                selectedFilter = filter
                            } label: {
                                Text(filter.rawValue)
                                    .font(AtmosphereTypography.pill)
                                    .foregroundStyle(isSelected ? .black : AtmospherePalette.primaryText)
                                    .padding(.horizontal, 14)
                                    .padding(.vertical, 7)
                                    .background {
                                        if isSelected {
                                            Capsule().fill(playerStore.effectiveAccentColor)
                                        } else {
                                            Capsule().fill(Color.white.opacity(0.08))
                                        }
                                    }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                }
            }

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 14) {
                    ForEach(filteredReleases.prefix(16), id: \.id) { rel in
                        ReleaseCard(release: rel)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }
}

struct AllReleasesView: View {
    @Environment(PlayerStore.self) private var playerStore
    let artistName: String
    let albums: [FfiArtistRelease]
    let singles: [FfiArtistRelease]
    let eps: [FfiArtistRelease]
    @State private var selectedFilter: DiscographyFilter

    init(
        artistName: String,
        albums: [FfiArtistRelease],
        singles: [FfiArtistRelease],
        eps: [FfiArtistRelease],
        initialFilter: DiscographyFilter = .all
    ) {
        self.artistName = artistName
        self.albums = albums
        self.singles = singles
        self.eps = eps
        _selectedFilter = State(initialValue: initialFilter)
    }

    private var availableFilters: [DiscographyFilter] {
        DiscographyFilter.availableFilters(
            albumsCount: albums.count,
            singlesCount: singles.count,
            epsCount: eps.count
        )
    }

    private var filteredReleases: [FfiArtistRelease] {
        switch selectedFilter {
        case .all:
            return (albums + eps + singles).sorted { ($0.year ?? 0) > ($1.year ?? 0) }
        case .albums:
            return albums
        case .singles:
            return singles
        case .ep:
            return eps
        }
    }

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .auto,
                intensity: .low,
                accent: playerStore.effectiveAccentColor,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: false,
                showWaves: false
            )

            ScrollView(showsIndicators: false) {
                LazyVStack(alignment: .leading, spacing: 12) {
                    if availableFilters.count > 1 {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 8) {
                                ForEach(availableFilters) { filter in
                                    let isSelected = selectedFilter == filter
                                    Button {
                                        Haptics.light()
                                        selectedFilter = filter
                                    } label: {
                                        Text(filter.rawValue)
                                            .font(AtmosphereTypography.pill)
                                            .foregroundStyle(isSelected ? .black : AtmospherePalette.primaryText)
                                            .padding(.horizontal, 14)
                                            .padding(.vertical, 7)
                                            .background {
                                                if isSelected {
                                                    Capsule().fill(playerStore.effectiveAccentColor)
                                                } else {
                                                    Capsule().fill(Color.white.opacity(0.08))
                                                }
                                            }
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        }
                        .padding(.top, 8)
                    }

                    ForEach(filteredReleases, id: \.id) { rel in
                        NavigationLink {
                            AlbumDetailView(release: rel)
                        } label: {
                            HStack(spacing: 12) {
                                CachedAsyncImage(
                                    url: URL(string: rel.artworkUrl),
                                    targetSize: CGSize(width: 64, height: 64)
                                ) {
                                    AtmospherePalette.surface
                                }
                                .frame(width: 64, height: 64)
                                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

                                VStack(alignment: .leading, spacing: 3) {
                                    Text(rel.title)
                                        .font(AtmosphereTypography.cardTitle)
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                        .lineLimit(1)
                                    Text(releaseMetadataLine(rel))
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(AtmospherePalette.mutedText)
                            }
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            .padding(.vertical, 4)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.bottom, AtmosphereSpacing.dockClearance)
            }
        }
        .navigationTitle("Релизы • \(artistName)")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: - 8. About Artist (Bio & Genres)

private struct AboutArtistSection: View {
    let bio: String?
    let genres: [String]
    @Binding var showFullBio: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Об артисте")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            VStack(alignment: .leading, spacing: 12) {
                if let bio, !bio.isEmpty {
                    Text(bio)
                        .font(AtmosphereTypography.body)
                        .foregroundStyle(AtmospherePalette.primaryText.opacity(0.9))
                        .lineLimit(showFullBio ? nil : 4)

                    if bio.count > 160 {
                        Button {
                            withAnimation(AtmosphereMotion.snappy) {
                                showFullBio.toggle()
                            }
                        } label: {
                            Text(showFullBio ? "Свернуть" : "Читать полностью")
                                .font(AtmosphereTypography.pill)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                        .buttonStyle(.plain)
                    }
                }

                if !genres.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(genres, id: \.self) { genre in
                                Text(FlowlyFormatters.localizedGenre(genre))
                                    .font(AtmosphereTypography.pill)
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 6)
                                    .background(Color.white.opacity(0.08), in: Capsule())
                            }
                        }
                    }
                }
            }
            .padding(14)
            .flowlySurface(in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                    .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
        }
    }
}

// MARK: - 9. Similar Artists

private struct SimilarArtistsSection: View {
    let artists: [FfiSimilarArtist]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Похожие артисты")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(artists, id: \.id) { sim in
                        NavigationLink {
                            ArtistDetailView(artistName: sim.name)
                        } label: {
                            VStack(spacing: 8) {
                                CachedAsyncImage(
                                    url: URL(string: sim.artworkUrl ?? ""),
                                    targetSize: CGSize(width: 96, height: 96)
                                ) {
                                    Color.white.opacity(0.1)
                                }
                                .frame(width: 96, height: 96)
                                .clipShape(Circle())

                                Text(sim.name)
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                            }
                            .frame(width: 96)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }
}

// MARK: - Shared Release Carousel & Card

private struct ReleaseCarousel: View {
    let title: String
    let releases: [FfiArtistRelease]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: title)
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 14) {
                    ForEach(releases.prefix(16), id: \.id) { rel in
                        ReleaseCard(release: rel)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }
}

private struct ReleaseCard: View {
    let release: FfiArtistRelease

    var body: some View {
        NavigationLink {
            AlbumDetailView(release: release)
        } label: {
            VStack(alignment: .leading, spacing: 6) {
                CachedAsyncImage(
                    url: URL(string: release.artworkUrl),
                    targetSize: CGSize(width: 152, height: 152)
                ) {
                    Color.white.opacity(0.08)
                }
                .frame(width: 152, height: 152)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

                Text(release.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)

                Text(releaseMetadataLine(release))
                    .font(.caption)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }
            .frame(width: 152, alignment: .leading)
        }
        .buttonStyle(.plain)
    }
}

private func localizedReleaseType(_ raw: String?) -> String {
    switch raw?.lowercased() {
    case "single": return "Сингл"
    case "ep": return "EP"
    case "compilation": return "Сборник"
    default: return "Альбом"
    }
}

private func releaseMetadataLine(_ release: FfiArtistRelease, includeType: Bool = true) -> String {
    var parts: [String] = []
    if let year = release.year {
        parts.append(String(year))
    }
    if includeType {
        parts.append(localizedReleaseType(release.releaseType))
    }
    if let count = release.trackCount, count > 0 {
        parts.append(FlowlyFormatters.trackCount(Int(count)))
    }
    return parts.joined(separator: " • ")
}

private struct SwipeBackEnabler: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> UIViewController {
        let vc = UIViewController()
        DispatchQueue.main.async {
            if let nav = vc.navigationController {
                nav.interactivePopGestureRecognizer?.isEnabled = true
                nav.interactivePopGestureRecognizer?.delegate = nil
            }
        }
        return vc
    }

    func updateUIViewController(_ uiViewController: UIViewController, context: Context) {
        if let nav = uiViewController.navigationController {
            nav.interactivePopGestureRecognizer?.isEnabled = true
        }
    }
}

// MARK: - Album Detail View 2.0

struct AlbumDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.flowlyVisualStyle) private var visualStyle
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let release: FfiArtistRelease

    @State private var details: FfiAlbumDetails?
    @State private var fallbackTracks: [FfiTrack] = []
    @State private var artistInfo: FfiArtistInfo?
    @State private var isLoading = true
    @State private var showStickyTitle = false

    private var isEco: Bool {
        PerformanceCoordinator.shared.profile != .normal
    }

    private var discs: [[FfiTrack]] {
        if let d = details?.discs, !d.isEmpty {
            return d.map { playerStore.filterAvailableTracks($0) }.filter { !$0.isEmpty }
        }
        let filtered = playerStore.filterAvailableTracks(fallbackTracks)
        return filtered.isEmpty ? [] : [filtered]
    }

    private var allTracks: [FfiTrack] {
        discs.flatMap { $0 }
    }

    private var totalDurationSec: Int {
        allTracks.reduce(0) { $0 + Int($1.durationSec) }
    }

    private var displayTitle: String {
        details?.title ?? release.title
    }

    private var displayArtist: String {
        details?.artistName ?? allTracks.first?.artist ?? ""
    }

    private var displayArtwork: String {
        details?.artworkUrl ?? release.artworkUrl
    }

    private var otherReleases: [FfiArtistRelease] {
        guard let artistInfo else { return [] }
        return (artistInfo.albums + artistInfo.eps + artistInfo.singles)
            .filter { $0.id != release.id }
            .prefix(12)
            .map { $0 }
    }

    var body: some View {
        ZStack(alignment: .top) {
            AtmosphereBackground(
                mode: .cover,
                intensity: isEco ? .low : .medium,
                coverPalette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor,
                artworkSource: URL(string: displayArtwork).map { .url($0) } ?? .none,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: !isEco && playerStore.atmosphereGrainEnabled,
                showWaves: false
            )

            ScrollView(showsIndicators: false) {
                LazyVStack(alignment: .leading, spacing: 20) {
                    CollectionHero(
                        eyebrow: localizedReleaseType(details?.releaseType ?? release.releaseType),
                        title: displayTitle,
                        subtitle: albumSubtitle,
                        accent: playerStore.effectiveAccentColor,
                        oledMode: playerStore.oledModeEnabled
                    ) {
                        CachedAsyncImage(
                            url: URL(string: displayArtwork),
                            targetSize: CGSize(width: 240, height: 240)
                        ) {
                            AtmospherePalette.surface
                        }
                    } metadata: {
                        if !displayArtist.isEmpty {
                            NavigationLink {
                                ArtistDetailView(artistName: displayArtist)
                            } label: {
                                HStack(spacing: 4) {
                                    Text(displayArtist)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(playerStore.effectiveAccentColor)
                                        .lineLimit(1)
                                    Image(systemName: "chevron.right")
                                        .font(.caption2.weight(.bold))
                                        .foregroundStyle(playerStore.effectiveAccentColor.opacity(0.8))
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .background {
                        GeometryReader { geo in
                            Color.clear.onChange(of: geo.frame(in: .named("albumScroll")).minY < -180) { _, passed in
                                if showStickyTitle != passed {
                                    showStickyTitle = passed
                                }
                            }
                        }
                    }

                    CollectionActionBar(
                        contextName: displayTitle,
                        fullTracks: allTracks,
                        isLiked: playerStore.likedAlbumIds.contains(release.id),
                        onToggleLike: {
                            Task { await playerStore.toggleAlbumLike(albumId: release.id) }
                        },
                        offlineState: playerStore.offlineAvailability(for: allTracks),
                        isDownloading: playerStore.isDownloadingOffline,
                        downloadProgressText: playerStore.offlineDownloadProgress,
                        onDownloadOrCancel: {
                            if playerStore.isDownloadingOffline {
                                playerStore.cancelOfflineDownload()
                            } else {
                                Task { await playerStore.downloadTracksOffline(allTracks) }
                            }
                        }
                    ) {
                        EmptyView()
                    } menuContent: {
                        if let first = allTracks.first {
                            Button {
                                Task {
                                    await playerStore.playTrack(
                                        first,
                                        queueContext: allTracks,
                                        contextName: displayTitle
                                    )
                                }
                            } label: {
                                Label("Воспроизвести", systemImage: "play.fill")
                            }
                        }
                        if !displayArtist.isEmpty {
                            NavigationLink {
                                ArtistDetailView(artistName: displayArtist)
                            } label: {
                                Label("Перейти к артисту", systemImage: "person")
                            }
                        }
                        if let ext = details?.externalUrl, let url = URL(string: ext) {
                            ShareLink(item: url) {
                                Label("Поделиться альбомом", systemImage: "square.and.arrow.up")
                            }
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                    if let syncErr = playerStore.collectionSyncError {
                        Text(syncErr)
                            .font(AtmosphereTypography.caption)
                            .foregroundStyle(.orange)
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    }

                    if isLoading {
                        ProgressView("Загружаем треки…")
                            .tint(playerStore.effectiveAccentColor)
                            .frame(maxWidth: .infinity)
                            .padding(.top, 24)
                    } else if allTracks.isEmpty {
                        ContentUnavailableView("Треки недоступны", systemImage: "music.note")
                            .frame(maxWidth: .infinity)
                    } else {
                        ForEach(Array(discs.enumerated()), id: \.offset) { discIdx, discTracks in
                            discSection(discIdx: discIdx, discTracks: discTracks)
                        }
                    }

                    if !otherReleases.isEmpty {
                        ReleaseCarousel(
                            title: "Другие релизы артиста",
                            releases: otherReleases
                        )
                        .padding(.top, 8)
                    }

                    if let editionInfo = formattedEditionInfo {
                        VStack(alignment: .leading, spacing: 6) {
                            SectionHeader(title: "Об издании")
                            Text(editionInfo)
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        .padding(.top, 4)
                    }
                }
                .padding(.bottom, AtmosphereSpacing.dockClearance)
            }
            .coordinateSpace(name: "albumScroll")
            .ignoresSafeArea(edges: .top)

            CollectionNavigationOverlay(
                title: displayTitle,
                showStickyTitle: showStickyTitle
            )
        }
        .background(CollectionSwipeBackEnabler())
        .navigationBarBackButtonHidden(true)
        .toolbar(.hidden, for: .navigationBar)
        .task(id: release.id) {
            isLoading = true
            async let detailsTask = playerStore.loadAlbumDetails(albumId: release.id)
            async let likesTask: Void = playerStore.syncLikedAlbums()
            let (loaded, _) = await (detailsTask, likesTask)
            details = loaded
            if loaded == nil || loaded?.discs.isEmpty == true {
                fallbackTracks = await playerStore.loadAlbumTracks(albumId: release.id)
            }
            isLoading = false
            if !displayArtist.isEmpty {
                artistInfo = await playerStore.loadArtistInfo(name: displayArtist)
            }
        }
    }

    @ViewBuilder
    private func discSection(discIdx: Int, discTracks: [FfiTrack]) -> some View {
        let entries = CollectionTrackEntryBuilder.build(tracks: discTracks, idOf: \.id)
        VStack(alignment: .leading, spacing: 4) {
            if discs.count > 1 {
                Text("ДИСК \(discIdx + 1)")
                    .font(AtmosphereTypography.eyebrow)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .padding(.top, discIdx > 0 ? 10 : 0)
                    .padding(.bottom, 4)
            }

            ForEach(entries) { entry in
                CollectionTrackRow(
                    rank: entry.originalIndex + 1,
                    track: entry.track,
                    showArtwork: false
                ) {
                    Task {
                        await playerStore.playTrack(
                            entry.track,
                            queueContext: allTracks,
                            contextName: displayTitle
                        )
                    }
                }
                .contextMenu {
                    Button {
                        playerStore.playNextInQueue(entry.track)
                    } label: {
                        Label("Играть следующим", systemImage: "text.insert")
                    }
                    Button {
                        Task { await playerStore.toggleLike(track: entry.track) }
                    } label: {
                        Label(
                            playerStore.likedTrackIds.contains(entry.track.id) ? "Убрать лайк" : "Нравится",
                            systemImage: playerStore.likedTrackIds.contains(entry.track.id) ? "heart.slash" : "heart"
                        )
                    }
                }
            }
        }
        .padding(.horizontal, AtmosphereSpacing.pageMargin)
    }

    private var albumSubtitle: String? {
        var parts: [String] = []
        if let dateStr = formattedReleaseDate(details?.releaseDate) {
            parts.append(dateStr)
        } else if let year = details?.year ?? release.year {
            parts.append(String(year))
        }
        if !allTracks.isEmpty {
            parts.append(FlowlyFormatters.trackCount(allTracks.count))
        }
        if totalDurationSec > 0 {
            parts.append(FlowlyFormatters.duration(totalDurationSec))
        }
        return parts.isEmpty ? nil : parts.joined(separator: " • ")
    }

    private var formattedEditionInfo: String? {
        var parts: [String] = []
        if let labels = details?.labels, !labels.isEmpty {
            parts.append(labels.joined(separator: ", "))
        }
        if let genre = details?.genre, !genre.isEmpty {
            parts.append(FlowlyFormatters.localizedGenre(genre))
        }
        if let dateStr = formattedReleaseDate(details?.releaseDate) {
            parts.append(dateStr)
        } else if let year = details?.year ?? release.year {
            parts.append(String(year))
        }
        return parts.isEmpty ? nil : parts.joined(separator: " • ")
    }

    private func formattedReleaseDate(_ raw: String?) -> String? {
        guard let raw, raw.count >= 10 else { return nil }
        let prefix = String(raw.prefix(10))
        let inFmt = DateFormatter()
        inFmt.locale = Locale(identifier: "en_US_POSIX")
        inFmt.dateFormat = "yyyy-MM-dd"
        guard let date = inFmt.date(from: prefix) else { return nil }
        let outFmt = DateFormatter()
        outFmt.locale = Locale(identifier: "ru_RU")
        outFmt.dateStyle = .medium
        outFmt.timeStyle = .none
        return outFmt.string(from: date)
    }
}
