import SwiftUI

struct SearchView: View {
    @Environment(PlayerStore.self) private var playerStore

    @State private var query = ""
    @FocusState private var isSearchFocused: Bool
    @State private var recentQueries: [String] = UserDefaults.standard.stringArray(forKey: "flowly_recent_searches") ?? []
    @State private var selectedArtistNav: String?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var scrollOffset: CGFloat = 0

    private let categories: [(title: String, icon: String, colors: [Color], waveSeed: String?, searchQuery: String?)] = [
        ("Фонк", "bolt.fill", [Color(red: 0.55, green: 0.14, blue: 0.85), Color(red: 0.22, green: 0.08, blue: 0.42)], nil, "фонк"),
        ("Хип-хоп", "mic.fill", [Color(red: 0.90, green: 0.25, blue: 0.18), Color(red: 0.45, green: 0.08, blue: 0.12)], nil, "хип-хоп"),
        ("Электроника", "waveform.path.ecg", [Color(red: 0.05, green: 0.58, blue: 0.65), Color(red: 0.06, green: 0.22, blue: 0.35)], nil, "электроника"),
        ("Рок", "guitars.fill", [Color(red: 0.72, green: 0.12, blue: 0.28), Color(red: 0.28, green: 0.05, blue: 0.14)], nil, "рок"),
        ("Бодрое", "flame.fill", [Color(red: 0.92, green: 0.46, blue: 0.12), Color(red: 0.48, green: 0.18, blue: 0.06)], "mood:energetic", nil),
        ("Спокойное", "moon.stars.fill", [Color(red: 0.18, green: 0.36, blue: 0.68), Color(red: 0.08, green: 0.14, blue: 0.32)], "mood:calm", nil),
        ("Для работы", "laptopcomputer", [Color(red: 0.14, green: 0.52, blue: 0.44), Color(red: 0.06, green: 0.22, blue: 0.22)], "activity:work", nil),
        ("Весёлое", "sun.max.fill", [Color(red: 0.86, green: 0.62, blue: 0.10), Color(red: 0.46, green: 0.26, blue: 0.04)], "mood:happy", nil)
    ]

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 22) {
                        headerBar
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            .padding(.top, 4)
                            .atmosphereScrollAnchor()

                        bottomSearchBar
                            .padding(.horizontal, FlowlyTokens.pageMargin)

                        if !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                            searchResultsContent
                        } else if isSearchFocused {
                            focusedHistoryContent
                        } else {
                            browseOverviewContent
                        }
                    }
                    .padding(.bottom, AtmosphereSpacing.dockClearance)
                }
                .atmosphereScrollTracking($scrollOffset)
                .scrollDismissesKeyboard(.interactively)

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
                let isTyping = !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: isTyping ? .low : .medium,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.brandAccentColor,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false,
                    scrollAttenuation: isTyping ? 0.15 : AtmosphereScrollMath.attenuation(for: scrollOffset)
                )
            }
            .navigationDestination(item: $selectedArtistNav) { artistName in
                ArtistDetailView(artistName: artistName)
            }
            .toolbar(.hidden, for: .navigationBar)
            .task(id: query) {
                let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { return }
                try? await Task.sleep(for: .milliseconds(350))
                guard !Task.isCancelled else { return }
                await playerStore.search(query: trimmed)
                saveRecentQuery(trimmed)
            }
        }
    }

    // MARK: - Header

    private var headerBar: some View {
        HStack {
            Text("Поиск")
                .font(AtmosphereTypography.pageTitle)
                .foregroundStyle(AtmospherePalette.primaryText)
            Spacer()
            if playerStore.isSearching {
                ProgressView()
                    .tint(playerStore.brandAccentColor)
            }
        }
    }

    // MARK: - State 1: Browse Overview (unfocused, empty query)

    private var browseOverviewContent: some View {
        VStack(alignment: .leading, spacing: 24) {
            VStack(alignment: .leading, spacing: 14) {
                SectionHeader(title: "Настроения и жанры")
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                let columns = [
                    GridItem(.flexible(), spacing: 12),
                    GridItem(.flexible(), spacing: 12)
                ]

                LazyVGrid(columns: columns, spacing: 12) {
                    ForEach(categories, id: \.title) { cat in
                        let catTint = cat.colors.first ?? playerStore.brandAccentColor
                        Button {
                            Haptics.light()
                            if let seed = cat.waveSeed {
                                Task { await playerStore.startWave(seed: seed) }
                                showToast("Волна: \(cat.title)")
                            } else if let searchQ = cat.searchQuery {
                                query = searchQ
                                isSearchFocused = true
                            }
                        } label: {
                            HStack(spacing: 10) {
                                Image(systemName: cat.icon)
                                    .font(.system(size: 14, weight: .semibold))
                                    .foregroundStyle(catTint)
                                    .frame(width: 34, height: 34)
                                    .background(catTint.opacity(0.16), in: Circle())

                                Text(cat.title)
                                    .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.82)

                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 12)
                            .background {
                                ZStack(alignment: .leading) {
                                    AtmospherePalette.surface.opacity(0.85)
                                    RadialGradient(
                                        colors: [catTint.opacity(0.22), .clear],
                                        center: .leading,
                                        startRadius: 2,
                                        endRadius: 110
                                    )
                                }
                            }
                            .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
                            .overlay {
                                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                                    .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }

            if !playerStore.chartTracks.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: "Сейчас в топе")
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)

                    VStack(spacing: 4) {
                        ForEach(Array(playerStore.chartTracks.prefix(6)), id: \.id) { track in
                            TrackRow(
                                track: track,
                                isCurrent: playerStore.currentTrack?.id == track.id,
                                isPlaying: false,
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
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                }
            }
        }
    }

    // MARK: - State 2: Focused Empty (Recent Searches)

    private var focusedHistoryContent: some View {
        VStack(alignment: .leading, spacing: 16) {
            if !recentQueries.isEmpty {
                HStack {
                    Text("Недавние запросы")
                        .font(.title3.bold())
                        .foregroundStyle(.white)
                    Spacer()
                    Button("Очистить") {
                        Haptics.light()
                        withAnimation {
                            recentQueries = []
                            UserDefaults.standard.removeObject(forKey: "flowly_recent_searches")
                        }
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(playerStore.effectiveAccentColor)
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)

                VStack(spacing: 6) {
                    ForEach(recentQueries, id: \.self) { item in
                        HStack(spacing: 12) {
                            Image(systemName: "clock.arrow.circlepath")
                                .font(.subheadline)
                                .foregroundStyle(.white.opacity(0.55))

                            Text(item)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(.white)
                                .lineLimit(1)

                            Spacer()

                            Button {
                                removeRecentQuery(item)
                            } label: {
                                Image(systemName: "xmark")
                                    .font(.caption.bold())
                                    .foregroundStyle(.white.opacity(0.45))
                                    .frame(width: 28, height: 28)
                            }
                            .buttonStyle(.plain)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .contentShape(Rectangle())
                        .onTapGesture {
                            query = item
                        }
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            } else {
                VStack(spacing: 10) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 34))
                        .foregroundStyle(.white.opacity(0.35))
                    Text("Начни вводить трек или артиста")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.white.opacity(0.6))
                }
                .frame(maxWidth: .infinity)
                .padding(.top, 50)
            }
        }
    }

    // MARK: - State 3: Live Results (Top Result + Swipeable Tracks)

    private var searchResultsContent: some View {
        VStack(alignment: .leading, spacing: 20) {
            if playerStore.isSearching && playerStore.searchResults.isEmpty {
                ProgressView("Ищем треки…")
                    .tint(playerStore.effectiveAccentColor)
                    .foregroundStyle(.white.opacity(0.7))
                    .frame(maxWidth: .infinity)
                    .padding(.top, 60)
            } else if playerStore.searchResults.isEmpty {
                ContentUnavailableView.search(text: query)
                    .padding(.top, 30)
            } else {
                if let top = playerStore.searchResults.first {
                    topResultCard(top)
                        .padding(.horizontal, FlowlyTokens.pageMargin)
                }

                let rest = Array(playerStore.searchResults.dropFirst())
                if !rest.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeader(title: "Треки")
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        VStack(spacing: 4) {
                            ForEach(rest, id: \.id) { track in
                                TrackRow(
                                    track: track,
                                    isCurrent: playerStore.currentTrack?.id == track.id,
                                    isPlaying: false,
                                    isLiked: playerStore.likedTrackIds.contains(track.id),
                                    accent: playerStore.effectiveAccentColor,
                                    onTap: {
                                        Task {
                                            await playerStore.playTrack(
                                                track,
                                                queueContext: playerStore.searchResults,
                                                contextName: PlayerStore.PlaybackContext.search.displayTitle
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
        }
    }

    private func topResultCard(_ track: FfiTrack) -> some View {
        let primaryArtist = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
        let isLiked = playerStore.isLiked(track.id)

        return VStack(alignment: .leading, spacing: 10) {
            Text("Лучший результат")
                .font(.title3.bold())
                .foregroundStyle(.white)

            HStack(spacing: 14) {
                CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 74, height: 74)) {
                    FlowlyTokens.surfaceLow
                        .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
                }
                .frame(width: 74, height: 74)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))

                VStack(alignment: .leading, spacing: 4) {
                    Text(track.title)
                        .font(.headline.bold())
                        .foregroundStyle(track.id == playerStore.currentTrack?.id ? playerStore.effectiveAccentColor : .white)
                        .lineLimit(1)

                    Text(track.artist)
                        .font(.subheadline)
                        .foregroundStyle(.white.opacity(0.7))
                        .lineLimit(1)

                    Text("Трек")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(.white.opacity(0.12), in: Capsule())
                        .foregroundStyle(.white.opacity(0.8))
                        .padding(.top, 2)
                }

                Spacer()

                Button {
                    Haptics.medium()
                    Task {
                        await playerStore.playTrack(
                            track,
                            queueContext: playerStore.searchResults,
                            contextName: PlayerStore.PlaybackContext.search.displayTitle
                        )
                    }
                } label: {
                    Image(systemName: "play.fill")
                        .font(.body.bold())
                        .foregroundStyle(.black)
                        .frame(width: 44, height: 44)
                        .background(.white, in: Circle())
                        .shadow(color: .black.opacity(0.25), radius: 8, y: 4)
                }
                .buttonStyle(.plain)
            }
            .padding(14)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous)
                    .stroke(.white.opacity(0.16), lineWidth: 0.7)
            }
            .contentShape(Rectangle())
            .onTapGesture {
                Task {
                    await playerStore.playTrack(
                        track,
                        queueContext: playerStore.searchResults,
                        contextName: PlayerStore.PlaybackContext.search.displayTitle
                    )
                }
            }
            .contextMenu {
                Button {
                    playerStore.playNextInQueue(track)
                    showToast("Сыграет следующим")
                } label: {
                    Label("Играть далее", systemImage: "text.insert")
                }
                Button {
                    playerStore.appendToQueue(track)
                    showToast("Добавлено в очередь")
                } label: {
                    Label("Добавить в очередь", systemImage: "text.append")
                }
                Button {
                    let willLike = !isLiked
                    Task { await playerStore.toggleLike(track: track) }
                    showToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
                } label: {
                    Label(isLiked ? "Убрать из любимых" : "Добавить в любимые", systemImage: isLiked ? "heart.slash" : "heart")
                }
                if !primaryArtist.isEmpty {
                    Button {
                        selectedArtistNav = primaryArtist
                    } label: {
                        Label("Перейти к артисту", systemImage: "person.crop.circle")
                    }
                }
            }
        }
    }

    // MARK: - Bottom Liquid Glass Search Bar

    private var bottomSearchBar: some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(isSearchFocused ? playerStore.effectiveAccentColor : .white.opacity(0.65))

                TextField("", text: $query, prompt: Text("Треки, артисты, альбомы").foregroundStyle(.white.opacity(0.5)))
                    .focused($isSearchFocused)
                    .foregroundStyle(.white)
                    .tint(playerStore.effectiveAccentColor)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                    .onSubmit {
                        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !trimmed.isEmpty else { return }
                        Task {
                            await playerStore.search(query: trimmed)
                            saveRecentQuery(trimmed)
                        }
                    }

                if !query.isEmpty {
                    Button {
                        query = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.55))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Очистить поиск")
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
            .flowlyGlass(in: Capsule(), interactive: true)

            if isSearchFocused {
                Button("Отмена") {
                    isSearchFocused = false
                }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.white)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .flowlyGlass(in: Capsule(), interactive: true)
                .transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .flowlyGlassContainer(spacing: 10)
    }

    // MARK: - Helpers

    private func saveRecentQuery(_ q: String) {
        var list = recentQueries.filter { $0.caseInsensitiveCompare(q) != .orderedSame }
        list.insert(q, at: 0)
        if list.count > 8 { list = Array(list.prefix(8)) }
        recentQueries = list
        UserDefaults.standard.set(list, forKey: "flowly_recent_searches")
    }

    private func removeRecentQuery(_ q: String) {
        withAnimation {
            recentQueries.removeAll { $0 == q }
            UserDefaults.standard.set(recentQueries, forKey: "flowly_recent_searches")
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
