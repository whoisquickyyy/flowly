import SwiftUI

private struct TransitionPair: Identifiable {
    let id: String
    let contextId: String
    let from: FfiTrack
    let to: FfiTrack
}

struct LibraryView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Binding var showLoginSheet: Bool

    enum LibraryFilter: String, CaseIterable, Identifiable {
        case all = "Все"
        case playlists = "Плейлисты"
        case tracks = "Треки"
        case offline = "Офлайн"
        var id: String { rawValue }
    }

    @State private var selectedFilter: LibraryFilter = .all
    @State private var showSearchField = false
    @State private var filterText = ""
    @State private var offlineOnlyFilter = false
    @State private var selectedArtistNav: String?
    @State private var editingTransition: TransitionPair?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var scrollOffset: CGFloat = 0

    private var filteredLikedTracks: [FfiTrack] {
        var list = playerStore.likedTracks
        if offlineOnlyFilter {
            list = list.filter { playerStore.isDownloadedOffline($0.id) }
        }
        let q = filterText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return list }
        return list.filter {
            $0.title.localizedCaseInsensitiveContains(q) ||
            $0.artist.localizedCaseInsensitiveContains(q)
        }
    }

    private var isPlayingLiked: Bool {
        audioEngine.isPlaying && playerStore.currentContextName == "Любимые треки"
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
                            VStack(alignment: .leading, spacing: AtmosphereSpacing.sectionGap) {
                                HStack {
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
                                }
                                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                                .padding(.top, 4)
                                .atmosphereScrollAnchor()

                                // Compact filter pills
                                ScrollView(.horizontal, showsIndicators: false) {
                                    HStack(spacing: 8) {
                                        ForEach(LibraryFilter.allCases) { filter in
                                            let active = selectedFilter == filter
                                            Button {
                                                Haptics.light()
                                                withAnimation(AtmosphereMotion.snappy) {
                                                    selectedFilter = filter
                                                    offlineOnlyFilter = (filter == .offline)
                                                }
                                            } label: {
                                                Text(filter.rawValue)
                                                    .font(AtmosphereTypography.pill)
                                                    .padding(.horizontal, 14)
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
                                    }
                                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                                }
                                .padding(.top, -12)

                                if showSearchField {
                                    searchFilterBar
                                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                                        .transition(.opacity.combined(with: .move(edge: .top)))
                                }

                                // 2-Column Artwork Grid (Любимые + Playlists) matching Atmosphere reference
                                if selectedFilter == .all || selectedFilter == .playlists {
                                    playlistsGrid
                                }

                                // Track List (Любимые / Офлайн)
                                if selectedFilter != .playlists {
                                    likedTracksSection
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
            .toolbar(.hidden, for: .navigationBar)
            .task(id: playerStore.isAuthorized) {
                if playerStore.isAuthorized && (playerStore.likedTracks.isEmpty || playerStore.isLibraryPartialFromCache) {
                    await playerStore.loadLibrary()
                }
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
                    likedCollageThumb

                    VStack(alignment: .leading, spacing: 4) {
                        Text("КОЛЛЕКЦИЯ")
                            .font(.caption2.weight(.bold))
                            .tracking(0.8)
                            .foregroundStyle(.white.opacity(0.65))

                        Text("Любимые треки")
                            .font(.title2.bold())
                            .foregroundStyle(.white)

                        Text("\(playerStore.displayedLikedCount) треков")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.72))
                    }

                    Spacer()

                    Image(systemName: "chevron.right")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.white.opacity(0.5))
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
                    Color(red: 0.34, green: 0.22, blue: 0.80).opacity(0.55),
                    playerStore.effectiveAccentColor.opacity(0.28),
                    Color(red: 0.10, green: 0.12, blue: 0.20).opacity(0.85)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .flowlySurface(in: RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous))
        }
        .clipShape(RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous)
                .stroke(.white.opacity(0.2), lineWidth: 0.8)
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
                Text(offlineOnlyFilter ? "Офлайн-треки" : "Любимые треки")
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
                            if let first = playlist.tracks.first {
                                Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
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

                        let mixOn = TransitionStore.shared.isMixEnabled(contextId: playlist.title)
                        Button {
                            Haptics.light()
                            withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                                TransitionStore.shared.toggleMix(contextId: playlist.title)
                            }
                        } label: {
                            Image(systemName: "slider.horizontal.2.square.on.square")
                                .font(.subheadline.bold())
                                .foregroundStyle(mixOn ? .black : .white)
                                .frame(width: 42, height: 42)
                                .background(mixOn ? Color.flowlySpotifyGreen : .white.opacity(0.14), in: Circle())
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

                    let mixOn = TransitionStore.shared.isMixEnabled(contextId: playlist.title)
                    LazyVStack(spacing: 6) {
                        ForEach(Array(playlist.tracks.enumerated()), id: \.offset) { idx, track in
                            SwipeableTrackRow(
                                track: track,
                                queueContext: playlist.tracks,
                                contextName: playlist.title,
                                onNavigateArtist: { selectedArtistNav = $0 },
                                onToast: showToast
                            )
                            .flowlyTrackSwipeActions(track: track, playerStore: playerStore, onToast: showToast)

                            if mixOn && idx + 1 < playlist.tracks.count {
                                let nextTrack = playlist.tracks[idx + 1]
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
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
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
