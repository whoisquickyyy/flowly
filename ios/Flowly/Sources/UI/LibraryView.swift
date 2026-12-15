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

    @State private var filterText = ""
    @State private var selectedArtistNav: String?
    @State private var editingTransition: TransitionPair?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?

    private var filteredLikedTracks: [FfiTrack] {
        let q = filterText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return playerStore.likedTracks }
        return playerStore.likedTracks.filter {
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
                            VStack(alignment: .leading, spacing: 24) {
                                Text("Коллекция")
                                    .font(.system(size: 30, weight: .bold))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, FlowlyTokens.pageMargin)
                                    .padding(.top, 8)

                                // Hero Card: Мне нравится
                                likedHeroCard
                                    .padding(.horizontal, FlowlyTokens.pageMargin)

                                // Compact Playlist Carousel with 2x2 collages
                                if !playerStore.playlists.isEmpty {
                                    playlistsCarousel
                                }

                                // Filter + Full Liked Tracks List
                                likedTracksSection
                            }
                            .padding(.bottom, FlowlyTokens.dockClearance)
                        }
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
                HomeDynamicBackdrop(
                    palette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor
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
                if playerStore.isAuthorized && playerStore.likedTracks.isEmpty {
                    await playerStore.loadLibrary()
                }
            }
        }
    }

    // MARK: - Liked Hero Card

    private var likedHeroCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 14) {
                likedCollageThumb

                VStack(alignment: .leading, spacing: 4) {
                    Text("ПЛЕЙЛИСТ")
                        .font(.caption2.weight(.bold))
                        .tracking(0.8)
                        .foregroundStyle(.white.opacity(0.65))

                    Text("Мне нравится")
                        .font(.title2.bold())
                        .foregroundStyle(.white)

                    Text("\(playerStore.likedTracks.count) треков")
                        .font(.subheadline)
                        .foregroundStyle(.white.opacity(0.72))
                }

                Spacer()
            }

            HStack(spacing: 10) {
                Button {
                    Haptics.medium()
                    if playerStore.currentContextName == "Любимые треки", playerStore.currentTrack != nil {
                        playerStore.togglePlayPause()
                    } else if let first = playerStore.likedTracks.first {
                        Task { await playerStore.playTrack(first, queueContext: playerStore.likedTracks, contextName: "Любимые треки") }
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
                    let shuffled = playerStore.likedTracks.shuffled()
                    if let pick = shuffled.first {
                        Task { await playerStore.playTrack(pick, queueContext: shuffled, contextName: "Любимые треки") }
                    }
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
            .background(.ultraThinMaterial)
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

    // MARK: - Playlists Carousel

    private var playlistsCarousel: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Плейлисты")
                .font(.title3.bold())
                .foregroundStyle(.white)
                .padding(.horizontal, FlowlyTokens.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(playerStore.playlists, id: \.id) { playlist in
                        NavigationLink {
                            PlaylistDetailView(playlist: playlist)
                        } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                PlaylistArtworkView(playlist: playlist, size: 136, cornerRadius: 16)
                                    .overlay {
                                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                                            .stroke(.white.opacity(0.14), lineWidth: 0.6)
                                    }

                                Text(playlist.title)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .lineLimit(1)

                                Text("\(playlist.tracks.count) треков")
                                    .font(.caption)
                                    .foregroundStyle(.white.opacity(0.58))
                            }
                            .frame(width: 136, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
        }
    }

    // MARK: - Liked Tracks Section

    private var likedTracksSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text("Треки")
                    .font(.title3.bold())
                    .foregroundStyle(.white)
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
            }
            .padding(.horizontal, FlowlyTokens.pageMargin)

            // Quick inline filter
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.subheadline)
                    .foregroundStyle(.white.opacity(0.55))

                TextField("", text: $filterText, prompt: Text("Поиск в любимых…").foregroundStyle(.white.opacity(0.45)))
                    .foregroundStyle(.white)
                    .tint(playerStore.effectiveAccentColor)
                    .autocorrectionDisabled()

                if !filterText.isEmpty {
                    Button {
                        filterText = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.5))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .padding(.horizontal, FlowlyTokens.pageMargin)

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

private struct PlaylistDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    let playlist: FfiPlaylist

    @State private var selectedArtistNav: String?
    @State private var editingTransition: TransitionPair?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?

    var body: some View {
        ZStack(alignment: .top) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(spacing: 14) {
                        PlaylistArtworkView(playlist: playlist, size: 84, cornerRadius: 14)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(playlist.title)
                                .font(.title2.bold())
                                .foregroundStyle(.white)
                            Text("\(playlist.tracks.count) треков")
                                .font(.subheadline)
                                .foregroundStyle(.white.opacity(0.65))
                        }
                        Spacer()
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .padding(.top, 8)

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
                            let shuffled = playlist.tracks.shuffled()
                            if let pick = shuffled.first {
                                Task { await playerStore.playTrack(pick, queueContext: shuffled, contextName: playlist.title) }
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
                .padding(.bottom, FlowlyTokens.dockClearance)
            }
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
                .background(.ultraThinMaterial, in: Capsule())
                .padding(.top, 10)
                .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .background {
            HomeDynamicBackdrop(
                palette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor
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
