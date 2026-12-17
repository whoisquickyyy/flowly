import SwiftUI

private struct TransitionPair: Identifiable {
    let id: String
    let contextId: String
    let from: FfiTrack
    let to: FfiTrack
}

private enum LibrarySectionKind: String, CaseIterable, Identifiable, Codable {
    case recentlyAdded = "Недавно добавленные"
    case artists = "Твои артисты"
    case playlists = "Плейлисты"
    case albums = "Альбомы"
    var id: String { rawValue }

    var icon: String {
        switch self {
        case .recentlyAdded: return "clock.badge.checkmark"
        case .artists: return "person.2"
        case .playlists: return "square.stack"
        case .albums: return "opticaldisc"
        }
    }
}

private struct LocalCustomPlaylist: Identifiable, Codable, Hashable {
    let id: String
    var title: String
    var trackIds: [String]
}

struct LibraryView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Binding var showLoginSheet: Bool

    @State private var showSearchField = false
    @State private var filterText = ""
    @State private var selectedArtistNav: String?
    @State private var editingTransition: TransitionPair?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var scrollOffset: CGFloat = 0
    @State private var showCustomizeSheet = false
    @State private var showCreatePlaylistSheet = false
    @State private var newPlaylistTitle = ""
    @State private var sectionOrder: [LibrarySectionKind] = LibraryView.loadSectionOrder()
    @State private var hiddenSections: Set<LibrarySectionKind> = LibraryView.loadHiddenSections()
    @State private var customPlaylists: [LocalCustomPlaylist] = LibraryView.loadCustomPlaylists()

    private static let orderKey = "flowly_library_section_order"
    private static let hiddenKey = "flowly_library_section_hidden"
    private static let customPlaylistsKey = "flowly_library_custom_playlists"

    private static func loadSectionOrder() -> [LibrarySectionKind] {
        if let raw = UserDefaults.standard.stringArray(forKey: orderKey) {
            let parsed = raw.compactMap(LibrarySectionKind.init(rawValue:))
            let missing = LibrarySectionKind.allCases.filter { !parsed.contains($0) }
            if !parsed.isEmpty { return parsed + missing }
        }
        return LibrarySectionKind.allCases
    }

    private static func loadHiddenSections() -> Set<LibrarySectionKind> {
        let raw = UserDefaults.standard.stringArray(forKey: hiddenKey) ?? []
        return Set(raw.compactMap(LibrarySectionKind.init(rawValue:)))
    }

    private static func loadCustomPlaylists() -> [LocalCustomPlaylist] {
        guard let data = UserDefaults.standard.data(forKey: customPlaylistsKey),
              let decoded = try? JSONDecoder().decode([LocalCustomPlaylist].self, from: data) else {
            return []
        }
        return decoded
    }

    private func persistSectionSettings() {
        UserDefaults.standard.set(sectionOrder.map(\.rawValue), forKey: Self.orderKey)
        UserDefaults.standard.set(Array(hiddenSections).map(\.rawValue), forKey: Self.hiddenKey)
    }

    private var filteredLikedTracks: [FfiTrack] {
        let list = playerStore.likedTracks
        let q = filterText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return list }
        return list.filter {
            $0.title.localizedCaseInsensitiveContains(q) ||
            $0.artist.localizedCaseInsensitiveContains(q)
        }
    }

    private var offlineTracks: [FfiTrack] {
        var seen = Set<String>()
        var out: [FfiTrack] = []
        for t in playerStore.likedTracks + playerStore.history + playerStore.queue {
            if playerStore.isDownloadedOffline(t.id), seen.insert(t.id).inserted {
                out.append(t)
            }
        }
        return out
    }

    private var isPlayingLiked: Bool {
        audioEngine.isPlaying && playerStore.currentContextName == "Любимые треки"
    }

    private var historyArtists: [(name: String, artworkUrl: String)] {
        playerStore.historyBasedArtists(limit: 12)
    }

    private var allDisplayPlaylists: [FfiPlaylist] {
        let customFfi: [FfiPlaylist] = customPlaylists.map { cp in
            let tracks = playerStore.likedTracks.filter { cp.trackIds.contains($0.id) }
            return FfiPlaylist(id: cp.id, title: cp.title, description: nil, artworkUrl: tracks.first?.artworkUrl, tracks: tracks)
        }
        return customFfi + playerStore.playlists
    }

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                Group {
                    if !playerStore.isAuthorized {
                        ContentUnavailableView {
                            Label("Коллекция", systemImage: "music.note.list")
                        } description: {
                            Text("Войди в Яндекс Музыку, чтобы открыть «Мне нравится» и свои плейлисты")
                        } actions: {
                            Button("Войти") {
                                showLoginSheet = true
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(playerStore.effectiveAccentColor)
                        }
                    } else if playerStore.isLoadingLibrary && playerStore.likedTracks.isEmpty {
                        ProgressView("Загружаем коллекцию…")
                            .tint(playerStore.effectiveAccentColor)
                            .foregroundStyle(.white.opacity(0.75))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        ScrollView(showsIndicators: false) {
                            LazyVStack(alignment: .leading, spacing: AtmosphereSpacing.sectionGap) {
                                headerBar
                                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                                    .padding(.top, 4)
                                    .atmosphereScrollAnchor()

                                if showSearchField {
                                    searchFilterBar
                                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                                        .transition(.opacity.combined(with: .move(edge: .top)))
                                }

                                if showSearchField && !filterText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                    likedTracksSection
                                } else {
                                    // 2. Hero «Всё, что любишь»
                                    likedHeroCard
                                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                                    // 3. Compact cards: История & Офлайн
                                    compactQuickCards
                                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                                    // 4-7. User-ordered editorial sections
                                    ForEach(sectionOrder) { kind in
                                        if !hiddenSections.contains(kind) {
                                            sectionView(for: kind)
                                        }
                                    }
                                }
                            }
                            .padding(.bottom, AtmosphereSpacing.dockClearance)
                        }
                        .atmosphereScrollTracking($scrollOffset)
                        .scrollDismissesKeyboard(.interactively)
                        .flowlySwipeActionsContainer()
                        .refreshable {
                            await playerStore.loadLibrary()
                        }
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
                    .flowlySurface(in: Capsule())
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
            .sheet(item: $editingTransition) { pair in
                TransitionEditorView(contextId: pair.contextId, fromTrack: pair.from, toTrack: pair.to)
            }
            .sheet(isPresented: $showCustomizeSheet) {
                LibraryCustomizeSheet(
                    sectionOrder: $sectionOrder,
                    hiddenSections: $hiddenSections,
                    onSave: persistSectionSettings
                )
                .presentationDetents([.medium])
            }
            .alert("Новый плейлист", isPresented: $showCreatePlaylistSheet) {
                TextField("Название плейлиста", text: $newPlaylistTitle)
                Button("Создать") {
                    let trimmed = newPlaylistTitle.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    let created = LocalCustomPlaylist(
                        id: "local_\(UUID().uuidString)",
                        title: trimmed,
                        trackIds: playerStore.currentTrack.map { [$0.id] } ?? []
                    )
                    customPlaylists.insert(created, at: 0)
                    if let data = try? JSONEncoder().encode(customPlaylists) {
                        UserDefaults.standard.set(data, forKey: Self.customPlaylistsKey)
                    }
                    newPlaylistTitle = ""
                    showToast("Плейлист «\(trimmed)» создан")
                }
                Button("Отмена", role: .cancel) {
                    newPlaylistTitle = ""
                }
            } message: {
                Text("Создаст локальный плейлист в вашей медиатеке")
            }
            .toolbar(.hidden, for: .navigationBar)
            .task(id: playerStore.isAuthorized) {
                if playerStore.isAuthorized && (playerStore.likedTracks.isEmpty || playerStore.isLibraryPartialFromCache) {
                    await playerStore.loadLibrary()
                }
                playerStore.loadLazyReleasesIfNeeded()
            }
        }
    }

    private var headerBar: some View {
        HStack(spacing: 10) {
            Text("Медиатека")
                .font(AtmosphereTypography.pageTitle)
                .foregroundStyle(AtmospherePalette.primaryText)

            Spacer()

            GlassControl(action: {
                withAnimation(AtmosphereMotion.snappy) {
                    showSearchField.toggle()
                    if !showSearchField { filterText = "" }
                }
            }, size: 36) {
                Image(systemName: showSearchField ? "xmark" : "magnifyingglass")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
            }
            .accessibilityLabel("Поиск в медиатеке")

            GlassControl(action: {
                showCreatePlaylistSheet = true
            }, size: 36) {
                Image(systemName: "plus")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
            }
            .accessibilityLabel("Создать плейлист")

            GlassControl(action: {
                showCustomizeSheet = true
            }, size: 36) {
                Image(systemName: "slider.horizontal.3")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
            }
            .accessibilityLabel("Настроить разделы медиатеки")
        }
    }

    private var compactQuickCards: some View {
        HStack(spacing: 12) {
            NavigationLink {
                LibraryHistoryDetailView()
            } label: {
                quickNavCard(
                    title: "История",
                    subtitle: FlowlyFormatters.trackCount(playerStore.history.count),
                    icon: "clock.arrow.circlepath"
                )
            }
            .buttonStyle(.plain)

            NavigationLink {
                LibraryOfflineDetailView()
            } label: {
                quickNavCard(
                    title: "Офлайн",
                    subtitle: FlowlyFormatters.trackCount(offlineTracks.count),
                    icon: "arrow.down.circle.fill"
                )
            }
            .buttonStyle(.plain)
        }
    }

    private func quickNavCard(title: String, subtitle: String, icon: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: icon)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(playerStore.effectiveAccentColor)
                .frame(width: 36, height: 36)
                .background(playerStore.effectiveAccentColor.opacity(0.16), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)
                Text(subtitle)
                    .font(AtmosphereTypography.caption)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }

            Spacer(minLength: 0)

            Image(systemName: "chevron.right")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(AtmospherePalette.secondaryText)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 12)
        .flowlySurface(in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
        }
    }

    @ViewBuilder
    private func sectionView(for kind: LibrarySectionKind) -> some View {
        switch kind {
        case .recentlyAdded:
            if !playerStore.likedTracks.isEmpty {
                recentlyAddedSection
            }
        case .artists:
            if !historyArtists.isEmpty {
                artistsCarouselSection
            }
        case .playlists:
            if !allDisplayPlaylists.isEmpty {
                playlistsCarouselSection
            }
        case .albums:
            EmptyView()
        }
    }

    private var recentlyAddedSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Недавно добавленные")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                NavigationLink {
                    LikedTracksDetailView()
                } label: {
                    Text("Все")
                        .font(AtmosphereTypography.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            LazyVStack(spacing: 4) {
                ForEach(Array(playerStore.likedTracks.prefix(4)), id: \.id) { track in
                    TrackRow(
                        track: track,
                        isCurrent: playerStore.currentTrack?.id == track.id,
                        isPlaying: audioEngine.isPlaying,
                        isLiked: playerStore.likedTrackIds.contains(track.id),
                        accent: playerStore.effectiveAccentColor,
                        onTap: {
                            Task { await playerStore.playLikedTracks(startingAt: track, shuffled: false) }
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

    private var artistsCarouselSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Твои артисты")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                NavigationLink {
                    LibraryArtistsDetailView()
                } label: {
                    Text("Все")
                        .font(AtmosphereTypography.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 16) {
                    ForEach(historyArtists, id: \.name) { artist in
                        NavigationLink {
                            ArtistDetailView(artistName: artist.name)
                        } label: {
                            VStack(spacing: 8) {
                                CachedAsyncImage(url: URL(string: artist.artworkUrl), targetSize: CGSize(width: 82, height: 82)) {
                                    FlowlyTokens.surfaceLow
                                        .overlay { Image(systemName: "person.fill").foregroundStyle(.secondary) }
                                }
                                .frame(width: 82, height: 82)
                                .clipShape(Circle())
                                .overlay {
                                    Circle().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.75)
                                }

                                Text(artist.name)
                                    .font(AtmosphereTypography.caption.weight(.semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                    .frame(width: 86)
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    private var playlistsCarouselSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Плейлисты")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                NavigationLink {
                    LibraryPlaylistsDetailView(playlists: allDisplayPlaylists)
                } label: {
                    Text("Все")
                        .font(AtmosphereTypography.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(allDisplayPlaylists, id: \.id) { playlist in
                        NavigationLink {
                            PlaylistDetailView(playlist: playlist)
                        } label: {
                            VStack(alignment: .leading, spacing: 8) {
                                PlaylistArtworkView(
                                    playlist: playlist,
                                    size: 146,
                                    cornerRadius: AtmosphereSpacing.radiusMd
                                )
                                .overlay {
                                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                                }

                                Text(playlist.title)
                                    .font(AtmosphereTypography.cardTitle)
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                Text("\(playlist.tracks.count) треков")
                                    .font(AtmosphereTypography.metadata)
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .lineLimit(1)
                            }
                            .frame(width: 146, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            if let first = playlist.tracks.first {
                                Button {
                                    Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
                                } label: {
                                    Label("Слушать", systemImage: "play.fill")
                                }
                                Button {
                                    Task { await playerStore.playShuffled(tracks: playlist.tracks, contextName: playlist.title) }
                                } label: {
                                    Label("Перемешать", systemImage: "shuffle")
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    private var albumsCarouselSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Альбомы")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                NavigationLink {
                    LibraryAlbumsDetailView(releases: playerStore.recentArtistReleases)
                } label: {
                    Text("Все")
                        .font(AtmosphereTypography.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(playerStore.recentArtistReleases) { rel in
                        NavigationLink {
                            ArtistDetailView(artistName: rel.artistName)
                        } label: {
                            VStack(alignment: .leading, spacing: 8) {
                                CachedAsyncImage(url: URL(string: rel.artworkUrl), targetSize: CGSize(width: 140, height: 140)) {
                                    Color.white.opacity(0.08)
                                }
                                .frame(width: 140, height: 140)
                                .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                                .overlay {
                                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                                }

                                Text(rel.title)
                                    .font(AtmosphereTypography.cardTitle)
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                Text("\(rel.artistName) · \(rel.year)")
                                    .font(AtmosphereTypography.metadata)
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .lineLimit(1)
                            }
                            .frame(width: 140, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    // MARK: - Liked Hero Card

    private var likedHeroCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            NavigationLink {
                LikedTracksDetailView()
            } label: {
                HStack(spacing: 14) {
                    ZStack {
                        Circle()
                            .fill(playerStore.effectiveAccentColor.opacity(0.16))
                            .frame(width: 52, height: 52)
                        Image(systemName: "heart.fill")
                            .font(.system(size: 22, weight: .semibold))
                            .foregroundStyle(playerStore.effectiveAccentColor)
                    }

                    VStack(alignment: .leading, spacing: 4) {
                        Text("КОЛЛЕКЦИЯ")
                            .font(AtmosphereTypography.eyebrow)
                            .tracking(1.1)
                            .foregroundStyle(AtmospherePalette.secondaryText)

                        Text("Всё, что любишь")
                            .font(AtmosphereTypography.sectionTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)

                        Text(FlowlyFormatters.trackCount(playerStore.displayedLikedCount))
                            .font(AtmosphereTypography.caption)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }

                    Spacer()

                    Image(systemName: "chevron.right")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            HStack(spacing: 10) {
                Button {
                    Haptics.medium()
                    if playerStore.currentContextName == "Любимые треки", playerStore.currentTrack != nil {
                        playerStore.togglePlayPause()
                    } else if let first = playerStore.likedTracks.first {
                        Task { await playerStore.playLikedTracks(startingAt: first, shuffled: false) }
                    }
                } label: {
                    Label(isPlayingLiked ? "Пауза" : "Слушать", systemImage: isPlayingLiked ? "pause.fill" : "play.fill")
                        .font(.subheadline.bold())
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .foregroundStyle(.black)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .background(.white, in: Capsule())
                }
                .buttonStyle(.plain)

                Button {
                    Haptics.medium()
                    Task { await playerStore.playShuffled(tracks: playerStore.likedTracks, contextName: "Любимые треки") }
                } label: {
                    Label("Перемешать", systemImage: "shuffle")
                        .font(.subheadline.bold())
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .foregroundStyle(.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .background(.white.opacity(0.14), in: Capsule())
                        .overlay {
                            Capsule().stroke(.white.opacity(0.2), lineWidth: 0.6)
                        }
                }
                .buttonStyle(.plain)

                Button {
                    Haptics.medium()
                    showToast("Скачиваем любимые треки оффлайн…")
                    Task {
                        await playerStore.downloadTracksOffline(playerStore.likedTracks)
                        showToast("Любимые треки доступны оффлайн")
                    }
                } label: {
                    Group {
                        if playerStore.isDownloadingOffline {
                            ProgressView()
                                .tint(.white)
                        } else {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.title3)
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(width: 44, height: 44)
                    .background(.white.opacity(0.14), in: Circle())
                    .overlay {
                        Circle().stroke(.white.opacity(0.2), lineWidth: 0.6)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Скачать оффлайн")
            }
        }
        .padding(16)
        .background {
            LinearGradient(
                colors: [
                    playerStore.effectiveAccentColor.opacity(0.16),
                    AtmospherePalette.oledBlack.opacity(0.92)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .flowlySurface(in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous))
        }
        .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous)
                .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.7)
        }
    }

    private var likedCollageThumb: some View {
        let urls = Array(playerStore.likedTracks.prefix(4).compactMap { URL(string: $0.artworkUrl) })
        return Group {
            if urls.count >= 4 {
                VStack(spacing: 1) {
                    HStack(spacing: 1) {
                        collageImg(urls[0])
                        collageImg(urls[1])
                    }
                    HStack(spacing: 1) {
                        collageImg(urls[2])
                        collageImg(urls[3])
                    }
                }
            } else {
                LinearGradient(
                    colors: [Color(red: 0.34, green: 0.22, blue: 0.80), Color(red: 0.60, green: 0.45, blue: 0.90)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                .overlay {
                    Image(systemName: "heart.fill")
                        .font(.title2)
                        .foregroundStyle(.white)
                }
            }
        }
        .frame(width: 68, height: 68)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private func collageImg(_ url: URL) -> some View {
        AsyncImage(url: url) { phase in
            if let img = phase.image {
                img.resizable().scaledToFill()
            } else {
                Color.white.opacity(0.1)
            }
        }
        .frame(width: 33.5, height: 33.5)
        .clipped()
    }

    private var searchFilterBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.subheadline)
                .foregroundStyle(AtmospherePalette.secondaryText)

            TextField("", text: $filterText, prompt: Text("Поиск в медиатеке…").foregroundStyle(AtmospherePalette.mutedText))
                .foregroundStyle(AtmospherePalette.primaryText)
                .tint(playerStore.effectiveAccentColor)
                .autocorrectionDisabled()

            if !filterText.isEmpty {
                Button {
                    filterText = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.subheadline)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                .stroke(.white.opacity(0.12), lineWidth: 0.5)
        }
    }

    // MARK: - 2-Column Editorial Artwork Grid

    private var playlistsGrid: some View {
        let columns = [
            GridItem(.flexible(), spacing: 14),
            GridItem(.flexible(), spacing: 14)
        ]

        return LazyVGrid(columns: columns, spacing: 18) {
            // "Любимые" tile
            Button {
                Haptics.medium()
                if playerStore.currentContextName == "Любимые треки", playerStore.currentTrack != nil {
                    playerStore.togglePlayPause()
                } else if let first = playerStore.likedTracks.first {
                    Task { await playerStore.playTrack(first, queueContext: playerStore.likedTracks, contextName: "Любимые треки") }
                }
            } label: {
                VStack(alignment: .leading, spacing: 8) {
                    ZStack {
                        LinearGradient(
                            colors: [
                                playerStore.effectiveAccentColor.opacity(0.92),
                                Color(red: 0.42, green: 0.06, blue: 0.14),
                                AtmospherePalette.oledBlack
                            ],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                        Image(systemName: isPlayingLiked ? "waveform" : "heart.fill")
                            .font(.system(size: 36, weight: .semibold))
                            .foregroundStyle(.white)
                    }
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                            .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                    }
                    .shadow(color: .black.opacity(0.45), radius: 14, y: 8)

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Любимые")
                            .font(AtmosphereTypography.cardTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .lineLimit(1)
                        Text("\(playerStore.displayedLikedCount) треков")
                            .font(AtmosphereTypography.metadata)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            ForEach(playerStore.playlists, id: \.id) { playlist in
                NavigationLink {
                    PlaylistDetailView(playlist: playlist)
                } label: {
                    VStack(alignment: .leading, spacing: 8) {
                        GeometryReader { geo in
                            PlaylistArtworkView(
                                playlist: playlist,
                                size: geo.size.width,
                                cornerRadius: AtmosphereSpacing.radiusMd
                            )
                        }
                        .aspectRatio(1, contentMode: .fit)
                        .overlay {
                            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                                .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                        }
                        .shadow(color: .black.opacity(0.45), radius: 14, y: 8)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(playlist.title)
                                .font(AtmosphereTypography.cardTitle)
                                .foregroundStyle(AtmospherePalette.primaryText)
                                .lineLimit(1)
                            Text("\(playlist.tracks.count) треков")
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                                .lineLimit(1)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, AtmosphereSpacing.pageMargin)
    }

    // MARK: - Liked Tracks Section

    private var likedTracksSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text("Любимые треки")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                Spacer()
                let mixOn = TransitionStore.shared.isMixEnabled(contextId: "Любимые треки")
                Button {
                    Haptics.light()
                    withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                        TransitionStore.shared.toggleMix(contextId: "Любимые треки")
                    }
                } label: {
                    Label("Микс", systemImage: "slider.horizontal.2.square.on.square")
                        .font(.caption.bold())
                        .lineLimit(1)
                        .foregroundStyle(mixOn ? .black : .white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(mixOn ? Color.flowlySpotifyGreen : .white.opacity(0.12), in: Capsule())
                }
                .buttonStyle(.plain)

                Button {
                    Haptics.medium()
                    showToast("Скачиваем любимые треки оффлайн…")
                    Task {
                        await playerStore.downloadTracksOffline(playerStore.likedTracks)
                        showToast("Любимые треки доступны оффлайн")
                    }
                } label: {
                    Group {
                        if playerStore.isDownloadingOffline {
                            ProgressView()
                                .tint(.white)
                        } else {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.title3)
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(width: 44, height: 44)
                    .background(.white.opacity(0.14), in: Circle())
                    .overlay {
                        Circle().stroke(.white.opacity(0.2), lineWidth: 0.6)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Скачать оффлайн")
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            if filteredLikedTracks.isEmpty {
                Text("Ничего не найдено")
                    .font(.subheadline)
                    .foregroundStyle(.white.opacity(0.55))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 28)
            } else {
                let mixOn = TransitionStore.shared.isMixEnabled(contextId: "Любимые треки")
                LazyVStack(spacing: 6) {
                    ForEach(Array(filteredLikedTracks.enumerated()), id: \.element.id) { idx, track in
                        SwipeableTrackRow(
                            track: track,
                            queueContext: filteredLikedTracks,
                            contextName: "Любимые треки",
                            onNavigateArtist: { selectedArtistNav = $0 },
                            onToast: showToast
                        )
                        .flowlyTrackSwipeActions(track: track, playerStore: playerStore, onToast: showToast)

                        if mixOn && idx + 1 < filteredLikedTracks.count {
                            let nextTrack = filteredLikedTracks[idx + 1]
                            MixTransitionPill(
                                contextId: "Любимые треки",
                                fromTrack: track,
                                toTrack: nextTrack,
                                accent: playerStore.effectiveAccentColor
                            ) {
                                editingTransition = TransitionPair(
                                    id: "\(track.id)->\(nextTrack.id)",
                                    contextId: "Любимые треки",
                                    from: track,
                                    to: nextTrack
                                )
                            }
                        }
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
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

private struct LibraryCustomizeSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Binding var sectionOrder: [LibrarySectionKind]
    @Binding var hiddenSections: Set<LibrarySectionKind>
    let onSave: () -> Void

    var body: some View {
        NavigationStack {
            List {
                Section("Порядок и видимость разделов") {
                    ForEach(sectionOrder) { kind in
                        HStack(spacing: 12) {
                            Image(systemName: kind.icon)
                                .foregroundStyle(.secondary)
                            Text(kind.rawValue)
                            Spacer()
                            Toggle("", isOn: Binding(
                                get: { !hiddenSections.contains(kind) },
                                set: { visible in
                                    if visible { hiddenSections.remove(kind) } else { hiddenSections.insert(kind) }
                                    onSave()
                                }
                            ))
                            .labelsHidden()
                        }
                    }
                    .onMove { from, to in
                        sectionOrder.move(fromOffsets: from, toOffset: to)
                        onSave()
                    }
                }
            }
            .environment(\.editMode, .constant(.active))
            .navigationTitle("Разделы")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Готово") { dismiss() }
                }
            }
        }
    }
}

private struct LibraryTrackCollectionDetailView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let title: String
    let tracks: [FfiTrack]

    enum SortKind: String, CaseIterable { case recent = "Недавние", title = "Название", artist = "Артист" }
    @State private var search = ""
    @State private var sort: SortKind = .recent
    @State private var isGrid = false
    @State private var selectedArtist: String?

    private var displayed: [FfiTrack] {
        let q = search.trimmingCharacters(in: .whitespacesAndNewlines)
        var list = q.isEmpty ? tracks : tracks.filter {
            $0.title.localizedCaseInsensitiveContains(q) || $0.artist.localizedCaseInsensitiveContains(q)
        }
        switch sort {
        case .recent: break
        case .title: list.sort { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
        case .artist: list.sort { $0.artist.localizedCaseInsensitiveCompare($1.artist) == .orderedAscending }
        }
        return list
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                HStack(spacing: 10) {
                    TextField("Поиск…", text: $search)
                        .textFieldStyle(.roundedBorder)
                    Menu {
                        ForEach(SortKind.allCases, id: \.self) { s in
                            Button { sort = s } label: {
                                Label(s.rawValue, systemImage: sort == s ? "checkmark" : "arrow.up.arrow.down")
                            }
                        }
                    } label: {
                        Image(systemName: "arrow.up.arrow.down.circle")
                            .font(.title3)
                    }
                    Button { isGrid.toggle() } label: {
                        Image(systemName: isGrid ? "list.bullet" : "square.grid.2x2")
                            .font(.title3)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

                if displayed.isEmpty {
                    ContentUnavailableView("Пусто", systemImage: "music.note", description: Text("Нет треков в этом разделе"))
                        .padding(.top, 40)
                } else if isGrid {
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 16) {
                        ForEach(displayed, id: \.id) { track in
                            Button {
                                Task { await playerStore.playTrack(track, queueContext: displayed, contextName: title) }
                            } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 160, height: 160)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .aspectRatio(1, contentMode: .fit)
                                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                                    Text(track.title).font(AtmosphereTypography.cardTitle).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                    Text(track.artist).font(AtmosphereTypography.caption).foregroundStyle(AtmospherePalette.secondaryText).lineLimit(1)
                                }
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                Button { Task { await playerStore.playTrack(track, queueContext: displayed, contextName: title) } } label: { Label("Слушать", systemImage: "play.fill") }
                                Button { playerStore.playNextInQueue(track) } label: { Label("Играть следующим", systemImage: "text.insert") }
                                Button { selectedArtist = track.artist } label: { Label("К артисту", systemImage: "person") }
                            }
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                } else {
                    LazyVStack(spacing: 4) {
                        ForEach(displayed, id: \.id) { track in
                            TrackRow(
                                track: track,
                                isCurrent: playerStore.currentTrack?.id == track.id,
                                isPlaying: audioEngine.isPlaying,
                                isLiked: playerStore.likedTrackIds.contains(track.id),
                                accent: playerStore.effectiveAccentColor,
                                onTap: { Task { await playerStore.playTrack(track, queueContext: displayed, contextName: title) } },
                                onToggleLike: { Task { await playerStore.toggleLike(track: track) } },
                                onQueueNext: { playerStore.playNextInQueue(track) },
                                onNavigateArtist: { selectedArtist = track.artist }
                            )
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                }
            }
            .padding(.bottom, AtmosphereSpacing.dockClearance)
        }
        .background(AtmospherePalette.oledBlack.ignoresSafeArea())
        .navigationTitle(title)
        .navigationDestination(item: $selectedArtist) { ArtistDetailView(artistName: $0) }
    }
}

private struct LibraryHistoryDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    var body: some View {
        LibraryTrackCollectionDetailView(title: "История", tracks: playerStore.history.reversed())
    }
}

private struct LibraryOfflineDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    var body: some View {
        let offline = (playerStore.likedTracks + playerStore.history).filter { playerStore.isDownloadedOffline($0.id) }
        LibraryTrackCollectionDetailView(title: "Офлайн", tracks: offline)
    }
}

private struct LibraryArtistsDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    @State private var search = ""
    @State private var sortByName = false
    @State private var isGrid = true

    private var displayed: [(name: String, artworkUrl: String)] {
        let base = playerStore.historyBasedArtists(limit: 40)
        let q = search.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = q.isEmpty ? base : base.filter { $0.name.localizedCaseInsensitiveContains(q) }
        return sortByName ? filtered.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending } : filtered
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                HStack(spacing: 10) {
                    TextField("Поиск артиста…", text: $search).textFieldStyle(.roundedBorder)
                    Button { sortByName.toggle() } label: {
                        Image(systemName: sortByName ? "textformat.abc" : "flame")
                            .font(.title3)
                    }
                    Button { isGrid.toggle() } label: {
                        Image(systemName: isGrid ? "list.bullet" : "square.grid.2x2")
                            .font(.title3)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

                if isGrid {
                    LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible()), GridItem(.flexible())], spacing: 18) {
                        ForEach(displayed, id: \.name) { artist in
                            NavigationLink { ArtistDetailView(artistName: artist.name) } label: {
                                VStack(spacing: 8) {
                                    CachedAsyncImage(url: URL(string: artist.artworkUrl), targetSize: CGSize(width: 90, height: 90)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .frame(width: 90, height: 90)
                                    .clipShape(Circle())
                                    Text(artist.name).font(AtmosphereTypography.caption.weight(.semibold)).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(displayed, id: \.name) { artist in
                            NavigationLink { ArtistDetailView(artistName: artist.name) } label: {
                                HStack(spacing: 12) {
                                    CachedAsyncImage(url: URL(string: artist.artworkUrl), targetSize: CGSize(width: 48, height: 48)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .frame(width: 48, height: 48)
                                    .clipShape(Circle())
                                    Text(artist.name).font(AtmosphereTypography.body).foregroundStyle(AtmospherePalette.primaryText)
                                    Spacer()
                                    Image(systemName: "chevron.right").foregroundStyle(AtmospherePalette.secondaryText)
                                }
                                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            .padding(.bottom, AtmosphereSpacing.dockClearance)
        }
        .background(AtmospherePalette.oledBlack.ignoresSafeArea())
        .navigationTitle("Твои артисты")
    }
}

private struct LibraryPlaylistsDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    let playlists: [FfiPlaylist]
    @State private var search = ""
    @State private var sortByTitle = false
    @State private var isGrid = true

    private var displayed: [FfiPlaylist] {
        let q = search.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = q.isEmpty ? playlists : playlists.filter { $0.title.localizedCaseInsensitiveContains(q) }
        return sortByTitle ? filtered.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending } : filtered
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                HStack(spacing: 10) {
                    TextField("Поиск плейлиста…", text: $search).textFieldStyle(.roundedBorder)
                    Button { sortByTitle.toggle() } label: {
                        Image(systemName: sortByTitle ? "textformat.abc" : "arrow.up.arrow.down.circle").font(.title3)
                    }
                    Button { isGrid.toggle() } label: {
                        Image(systemName: isGrid ? "list.bullet" : "square.grid.2x2").font(.title3)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

                if isGrid {
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 18) {
                        ForEach(displayed, id: \.id) { playlist in
                            NavigationLink { PlaylistDetailView(playlist: playlist) } label: {
                                VStack(alignment: .leading, spacing: 8) {
                                    PlaylistArtworkView(playlist: playlist, size: 160, cornerRadius: AtmosphereSpacing.radiusMd)
                                    Text(playlist.title).font(AtmosphereTypography.cardTitle).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                    Text("\(playlist.tracks.count) треков").font(AtmosphereTypography.metadata).foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                if let first = playlist.tracks.first {
                                    Button { Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) } } label: { Label("Слушать", systemImage: "play.fill") }
                                    Button { Task { await playerStore.playShuffled(tracks: playlist.tracks, contextName: playlist.title) } } label: { Label("Перемешать", systemImage: "shuffle") }
                                }
                            }
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(displayed, id: \.id) { playlist in
                            NavigationLink { PlaylistDetailView(playlist: playlist) } label: {
                                HStack(spacing: 12) {
                                    PlaylistArtworkView(playlist: playlist, size: 52, cornerRadius: 10)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(playlist.title).font(AtmosphereTypography.cardTitle).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                        Text("\(playlist.tracks.count) треков").font(AtmosphereTypography.metadata).foregroundStyle(AtmospherePalette.secondaryText)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right").foregroundStyle(AtmospherePalette.secondaryText)
                                }
                                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            .padding(.bottom, AtmosphereSpacing.dockClearance)
        }
        .background(AtmospherePalette.oledBlack.ignoresSafeArea())
        .navigationTitle("Плейлисты")
    }
}

private struct LibraryAlbumsDetailView: View {
    let releases: [PlayerStore.HomeArtistReleaseItem]
    @State private var search = ""
    @State private var isGrid = true

    private var displayed: [PlayerStore.HomeArtistReleaseItem] {
        let q = search.trimmingCharacters(in: .whitespacesAndNewlines)
        return q.isEmpty ? releases : releases.filter {
            $0.title.localizedCaseInsensitiveContains(q) || $0.artistName.localizedCaseInsensitiveContains(q)
        }
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                HStack(spacing: 10) {
                    TextField("Поиск альбома…", text: $search).textFieldStyle(.roundedBorder)
                    Button { isGrid.toggle() } label: {
                        Image(systemName: isGrid ? "list.bullet" : "square.grid.2x2").font(.title3)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

                if isGrid {
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 18) {
                        ForEach(displayed) { rel in
                            NavigationLink { ArtistDetailView(artistName: rel.artistName) } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    CachedAsyncImage(url: URL(string: rel.artworkUrl), targetSize: CGSize(width: 160, height: 160)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .aspectRatio(1, contentMode: .fit)
                                    .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                                    Text(rel.title).font(AtmosphereTypography.cardTitle).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                    Text("\(rel.artistName) · \(rel.year)").font(AtmosphereTypography.metadata).foregroundStyle(AtmospherePalette.secondaryText).lineLimit(1)
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(displayed) { rel in
                            NavigationLink { ArtistDetailView(artistName: rel.artistName) } label: {
                                HStack(spacing: 12) {
                                    CachedAsyncImage(url: URL(string: rel.artworkUrl), targetSize: CGSize(width: 52, height: 52)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .frame(width: 52, height: 52)
                                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(rel.title).font(AtmosphereTypography.cardTitle).foregroundStyle(AtmospherePalette.primaryText).lineLimit(1)
                                        Text("\(rel.artistName) · \(rel.year)").font(AtmosphereTypography.metadata).foregroundStyle(AtmospherePalette.secondaryText).lineLimit(1)
                                    }
                                    Spacer()
                                }
                                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            .padding(.bottom, AtmosphereSpacing.dockClearance)
        }
        .background(AtmospherePalette.oledBlack.ignoresSafeArea())
        .navigationTitle("Альбомы")
    }
}

struct LikedTracksDetailView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @State private var searchText = ""
    @State private var sortOrder: SortOrder = .recent
    @State private var toastMessage: String?

    enum SortOrder: String, CaseIterable, Identifiable {
        case recent = "Недавние"
        case title = "По названию"
        case artist = "По артисту"
        var id: String { rawValue }
    }

    private var displayedTracks: [FfiTrack] {
        var list = playerStore.likedTracks
        let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !q.isEmpty {
            list = list.filter {
                $0.title.lowercased().contains(q) || $0.artist.lowercased().contains(q)
            }
        }
        switch sortOrder {
        case .recent:
            return list
        case .title:
            return list.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
        case .artist:
            return list.sorted { $0.artist.localizedCaseInsensitiveCompare($1.artist) == .orderedAscending }
        }
    }

    var body: some View {
        ZStack(alignment: .top) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(spacing: 16) {
                        ZStack {
                            LinearGradient(
                                colors: [
                                    playerStore.effectiveAccentColor,
                                    Color(red: 0.42, green: 0.06, blue: 0.14),
                                    AtmospherePalette.void
                                ],
                                startPoint: .topLeading,
                                endPoint: .bottomTrailing
                            )
                            Image(systemName: "heart.fill")
                                .font(.system(size: 36, weight: .semibold))
                                .foregroundStyle(.white)
                        }
                        .frame(width: 108, height: 108)
                        .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                        .shadow(color: .black.opacity(0.45), radius: 14, y: 8)

                        VStack(alignment: .leading, spacing: 4) {
                            Text("Любимые треки")
                                .font(AtmosphereTypography.editorialSerif(size: 26, weight: .regular, italic: false))
                                .foregroundStyle(AtmospherePalette.primaryText)
                                .lineLimit(2)
                            Text("\(playerStore.displayedLikedCount) треков")
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                            if playerStore.isLibraryPartialFromCache {
                                Text("Кешированный снимок • обновление в фоне")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.top, 8)

                    HStack(spacing: 10) {
                        Button {
                            Haptics.medium()
                            if searchText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && sortOrder == .recent {
                                Task { await playerStore.playLikedTracks(startingAt: displayedTracks.first, shuffled: false) }
                            } else if let first = displayedTracks.first {
                                Task { await playerStore.playTrack(first, queueContext: displayedTracks, contextName: "Любимые треки") }
                            }
                        } label: {
                            Label("Слушать", systemImage: "play.fill")
                                .font(.subheadline.bold())
                                .lineLimit(1)
                                .minimumScaleFactor(0.85)
                                .foregroundStyle(.black)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 11)
                                .background(.white, in: Capsule())
                        }
                        .buttonStyle(.plain)

                        Button {
                            Haptics.medium()
                            if searchText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                Task { await playerStore.playLikedTracks(shuffled: true) }
                            } else {
                                Task { await playerStore.playShuffled(tracks: displayedTracks, contextName: "Любимые треки") }
                            }
                        } label: {
                            Label("Перемешать", systemImage: "shuffle")
                                .font(.subheadline.bold())
                                .lineLimit(1)
                                .minimumScaleFactor(0.85)
                                .foregroundStyle(.white)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 11)
                                .background(.white.opacity(0.14), in: Capsule())
                        }
                        .buttonStyle(.plain)

                        Button {
                            Haptics.light()
                            Task {
                                await playerStore.downloadTracksOffline(displayedTracks)
                                toastMessage = "Загрузка завершена"
                            }
                        } label: {
                            Image(systemName: playerStore.isDownloadingOffline ? "arrow.down.circle.dotted" : "arrow.down.circle")
                                .font(.system(size: 16, weight: .semibold))
                                .foregroundStyle(.white)
                                .frame(width: 42, height: 42)
                                .background(.white.opacity(0.12), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Скачать любимые треки офлайн")
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                    HStack(spacing: 10) {
                        HStack(spacing: 8) {
                            Image(systemName: "magnifyingglass")
                                .foregroundStyle(.secondary)
                            TextField("Поиск в любимых", text: $searchText)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 9)
                        .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))

                        Menu {
                            ForEach(SortOrder.allCases) { order in
                                Button(order.rawValue) { sortOrder = order }
                            }
                        } label: {
                            Image(systemName: "arrow.up.arrow.down")
                                .font(.system(size: 14, weight: .semibold))
                                .foregroundStyle(.white)
                                .frame(width: 38, height: 38)
                                .background(.white.opacity(0.08), in: Circle())
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                    if displayedTracks.isEmpty {
                        Text(playerStore.likedTracks.isEmpty ? "Нет сохранённых треков" : "Ничего не найдено")
                            .font(AtmosphereTypography.body)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            .padding(.top, 12)
                    } else {
                        LazyVStack(spacing: 2) {
                            ForEach(displayedTracks, id: \.id) { track in
                                SwipeableTrackRow(
                                    track: track,
                                    queueContext: displayedTracks,
                                    contextName: "Любимые треки",
                                    onNavigateArtist: { _ in },
                                    onToast: { toastMessage = $0 }
                                )
                            }
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    }
                }
                .padding(.bottom, AtmosphereSpacing.dockClearance)
            }
            .refreshable {
                await playerStore.loadLibrary()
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
                showWaves: false
            )
        }
        .navigationTitle("Любимые треки")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            if playerStore.isAuthorized && (playerStore.likedTracks.isEmpty || playerStore.isLibraryPartialFromCache) {
                await playerStore.loadLibrary()
            }
        }
    }
}

private struct PlaylistDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    let playlist: FfiPlaylist

    @State private var selectedArtistNav: String?
    @State private var editingTransition: TransitionPair?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var scrollOffset: CGFloat = 0
    @State private var mixResult: PlaylistMixResult?
    @State private var isOptimizingMix = false

    private var mixOn: Bool {
        TransitionStore.shared.isMixEnabled(contextId: playlist.title)
    }

    private var displayedTracks: [FfiTrack] {
        guard mixOn else { return playlist.tracks }
        let entryMap: [String: FfiTrack] = Dictionary(
            uniqueKeysWithValues: playlist.tracks.enumerated().map { ("\($0.offset):\($0.element.id)", $0.element) }
        )
        let savedIds = mixResult?.reorderedEntryIds ?? TransitionStore.shared.savedMixEntryOrder(playlistId: playlist.id)
        guard let savedIds, !savedIds.isEmpty else { return playlist.tracks }
        var out: [FfiTrack] = []
        var used = Set<String>()
        out.reserveCapacity(playlist.tracks.count)
        for eid in savedIds {
            if let t = entryMap[eid], used.insert(eid).inserted {
                out.append(t)
            }
        }
        for (idx, t) in playlist.tracks.enumerated() {
            let eid = "\(idx):\(t.id)"
            if !used.contains(eid) {
                out.append(t)
            }
        }
        return out
    }

    private func runMixOptimization() {
        guard !isOptimizingMix else { return }
        isOptimizingMix = true
        Task {
            let res = await playerStore.optimizePlaylistMix(playlist: playlist)
            await MainActor.run {
                self.isOptimizingMix = false
                if let res {
                    self.mixResult = res
                    TransitionStore.shared.saveMixEntryOrder(res.reorderedEntryIds, playlistId: playlist.id)
                }
            }
        }
    }

    var body: some View {
        ZStack(alignment: .top) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(spacing: 16) {
                        PlaylistArtworkView(playlist: playlist, size: 108, cornerRadius: AtmosphereSpacing.radiusMd)
                            .shadow(color: .black.opacity(0.45), radius: 14, y: 8)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(playlist.title)
                                .font(AtmosphereTypography.editorialSerif(size: 26, weight: .regular, italic: false))
                                .foregroundStyle(AtmospherePalette.primaryText)
                                .lineLimit(2)
                            Text("\(playlist.tracks.count) треков")
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                        Spacer()
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.top, 8)
                    .atmosphereScrollAnchor()

                    HStack(spacing: 10) {
                        Button {
                            let tracksToPlay = displayedTracks
                            if let first = tracksToPlay.first {
                                if mixOn {
                                    playerStore.setPlaybackOrderMode(.original)
                                }
                                Task { await playerStore.playTrack(first, queueContext: tracksToPlay, contextName: playlist.title) }
                            }
                        } label: {
                            Label("Слушать", systemImage: "play.fill")
                                .font(.subheadline.bold())
                                .lineLimit(1)
                                .minimumScaleFactor(0.85)
                                .foregroundStyle(.black)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 11)
                                .background(.white, in: Capsule())
                        }
                        .buttonStyle(.plain)

                        Button {
                            Haptics.medium()
                            Task { await playerStore.playShuffled(tracks: playlist.tracks, contextName: playlist.title) }
                        } label: {
                            Label("Перемешать", systemImage: "shuffle")
                                .font(.subheadline.bold())
                                .lineLimit(1)
                                .minimumScaleFactor(0.85)
                                .foregroundStyle(.white)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 11)
                                .background(.white.opacity(0.14), in: Capsule())
                        }
                        .buttonStyle(.plain)

                        Button {
                            Haptics.light()
                            let turningOn = !mixOn
                            withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                                TransitionStore.shared.toggleMix(contextId: playlist.title)
                            }
                            if turningOn {
                                runMixOptimization()
                            }
                        } label: {
                            Group {
                                if isOptimizingMix {
                                    ProgressView().tint(.black)
                                } else {
                                    Image(systemName: "slider.horizontal.2.square.on.square")
                                        .font(.subheadline.bold())
                                        .foregroundStyle(mixOn ? .black : .white)
                                }
                            }
                            .frame(width: 42, height: 42)
                            .background(mixOn ? playerStore.effectiveAccentColor : .white.opacity(0.14), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Режим Микс")

                        Button {
                            Haptics.medium()
                            Task {
                                await playerStore.downloadTracksOffline(playlist.tracks)
                            }
                        } label: {
                            Group {
                                if playerStore.isDownloadingOffline {
                                    ProgressView()
                                        .tint(.white)
                                } else {
                                    Image(systemName: "arrow.down.circle.fill")
                                        .font(.subheadline.bold())
                                        .foregroundStyle(.white)
                                }
                            }
                            .frame(width: 42, height: 42)
                            .background(.white.opacity(0.14), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Скачать плейлист оффлайн")
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)

                    if mixOn {
                        HStack(spacing: 10) {
                            let analyzed = mixResult?.analyzedCount ?? 0
                            let total = max(Int(mixResult?.totalCount ?? UInt32(playlist.tracks.count)), 1)
                            let pct = Int((Double(analyzed) / Double(total) * 100.0).rounded())
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Mix активен • Проанализировано \(pct)% (\(analyzed)/\(total))")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                if analyzed < total {
                                    Text("Ограниченное покрытие анализа — улучшается при прослушивании")
                                        .font(.caption2)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            }
                            Spacer()
                            Button {
                                Haptics.light()
                                runMixOptimization()
                            } label: {
                                Label("Пересобрать", systemImage: "arrow.trianglehead.2.clockwise")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(playerStore.effectiveAccentColor)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 6)
                                    .background(playerStore.effectiveAccentColor.opacity(0.14), in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                        .padding(.horizontal, FlowlyTokens.pageMargin)
                    }

                    let tracksList = displayedTracks
                    LazyVStack(spacing: 6) {
                        ForEach(Array(tracksList.enumerated()), id: \.offset) { idx, track in
                            trackRowWithMix(idx: idx, track: track, tracksList: tracksList)
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .task(id: mixOn) {
                        if mixOn && mixResult == nil {
                            runMixOptimization()
                        }
                    }
                }
                .padding(.bottom, AtmosphereSpacing.dockClearance)
            }
            .atmosphereScrollTracking($scrollOffset)
            .flowlySwipeActionsContainer()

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
                .flowlySurface(in: Capsule())
                .padding(.top, 10)
                .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .background {
            AtmosphereBackground(
                mode: playerStore.atmosphereMode,
                intensity: .medium,
                coverPalette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor,
                artworkSource: playlist.artworkUrl.flatMap { URL(string: $0) }.map { .url($0) } ?? .none,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: false,
                scrollAttenuation: AtmosphereScrollMath.attenuation(for: scrollOffset)
            )
        }
        .navigationDestination(item: $selectedArtistNav) { artistName in
            ArtistDetailView(artistName: artistName)
        }
        .sheet(item: $editingTransition) { pair in
            TransitionEditorView(contextId: pair.contextId, fromTrack: pair.from, toTrack: pair.to)
        }
        .navigationTitle(playlist.title)
        .navigationBarTitleDisplayMode(.inline)
    }

    @ViewBuilder
    private func trackRowWithMix(idx: Int, track: FfiTrack, tracksList: [FfiTrack]) -> some View {
        SwipeableTrackRow(
            track: track,
            queueContext: tracksList,
            contextName: playlist.title,
            onNavigateArtist: { selectedArtistNav = $0 },
            onToast: showToast
        )
        .flowlyTrackSwipeActions(track: track, playerStore: playerStore, onToast: showToast)

        if mixOn && idx + 1 < tracksList.count {
            let nextTrack = tracksList[idx + 1]
            MixTransitionPill(
                contextId: playlist.title,
                fromTrack: track,
                toTrack: nextTrack,
                accent: playerStore.effectiveAccentColor
            ) {
                editingTransition = TransitionPair(
                    id: "\(track.id)->\(nextTrack.id)",
                    contextId: playlist.title,
                    from: track,
                    to: nextTrack
                )
            }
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

private struct MixTransitionPill: View {
    let contextId: String
    let fromTrack: FfiTrack
    let toTrack: FfiTrack
    let accent: Color
    let onTap: () -> Void

    var body: some View {
        let custom = TransitionStore.shared.rule(contextId: contextId, from: fromTrack.id, to: toTrack.id)
        Button {
            Haptics.light()
            onTap()
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "waveform.path.ecg")
                    .font(.system(size: 10, weight: .bold))
                if let custom {
                    Text("\(custom.preset.rawValue) · \(custom.bars) bars")
                } else {
                    Text("AutoMix · Настроить")
                }
            }
            .font(.caption2.weight(.semibold))
            .foregroundStyle(custom != nil ? .black : .white.opacity(0.75))
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .background(
                custom != nil ? Color.flowlySpotifyGreen : .white.opacity(0.08),
                in: Capsule()
            )
            .overlay {
                Capsule()
                    .stroke(custom != nil ? Color.clear : .white.opacity(0.14), lineWidth: 0.6)
            }
        }
        .buttonStyle(.plain)
        .frame(maxWidth: .infinity, alignment: .center)
        .padding(.vertical, 2)
    }
}

private extension View {
    @ViewBuilder
    func flowlySwipeActionsContainer() -> some View {
        if #available(iOS 27.0, *) {
            self.swipeActionsContainer()
        } else {
            self
        }
    }

    @ViewBuilder
    func flowlyTrackSwipeActions(track: FfiTrack, playerStore: PlayerStore, onToast: @escaping (String) -> Void) -> some View {
        if #available(iOS 27.0, *) {
            let isLiked = playerStore.isLiked(track.id)
            self
                .swipeActions(edge: .leading, allowsFullSwipe: true) {
                    Button {
                        playerStore.playNextInQueue(track)
                        onToast("Сыграет следующим")
                    } label: {
                        Label("Далее", systemImage: "text.insert")
                    }
                    .tint(Color.flowlySpotifyGreen)

                    Button {
                        playerStore.appendToQueue(track)
                        onToast("Добавлено в очередь")
                    } label: {
                        Label("В очередь", systemImage: "text.append")
                    }
                    .tint(.blue)
                }
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    Button {
                        let willLike = !isLiked
                        Task { await playerStore.toggleLike(track: track) }
                        onToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
                    } label: {
                        Label(isLiked ? "Убрать" : "Любимое", systemImage: isLiked ? "heart.slash.fill" : "heart.fill")
                    }
                    .tint(isLiked ? .orange : playerStore.effectiveAccentColor)
                }
        } else {
            self
        }
    }
}
