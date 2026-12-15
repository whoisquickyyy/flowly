import SwiftUI
import AVKit

extension Color {
    static let flowlyAccent = Color(red: 0.98, green: 0.176, blue: 0.282) // #FA2D48
    static let flowlySpotifyGreen = Color(red: 0.114, green: 0.725, blue: 0.329) // #1DB954
}

struct ContentView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyConnectService.self) private var connectService

    enum FlowlyTab: CaseIterable {
        case home, trends, search, library

        var title: String {
            switch self {
            case .home: return "Главная"
            case .trends: return "Тренды"
            case .search: return "Поиск"
            case .library: return "Медиатека"
            }
        }

        var icon: String {
            switch self {
            case .home: return "house.fill"
            case .trends: return "flame.fill"
            case .search: return "magnifyingglass"
            case .library: return "books.vertical.fill"
            }
        }
    }

    enum ActiveSheet: String, Identifiable {
        case connect, login, eq, settings
        var id: String { rawValue }
    }

    @State private var selectedTab: FlowlyTab = .home
    @State private var activeSheet: ActiveSheet?
    @State private var showFullPlayer = false
    @State private var showProfileDrawer = false

    private var showConnectBinding: Binding<Bool> {
        Binding(
            get: { activeSheet == .connect },
            set: { activeSheet = $0 ? .connect : nil }
        )
    }

    private var showLoginBinding: Binding<Bool> {
        Binding(
            get: { activeSheet == .login },
            set: { activeSheet = $0 ? .login : nil }
        )
    }

    private var showEQBinding: Binding<Bool> {
        Binding(
            get: { activeSheet == .eq },
            set: { activeSheet = $0 ? .eq : nil }
        )
    }

    private var showSettingsBinding: Binding<Bool> {
        Binding(
            get: { activeSheet == .settings },
            set: { activeSheet = $0 ? .settings : nil }
        )
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            tabContent
                .frame(maxWidth: .infinity, maxHeight: .infinity)

            VStack(spacing: 8) {
                MiniPlayerBar(showConnectSheet: showConnectBinding, showFullPlayer: $showFullPlayer)
                FlowlyTabBar(selectedTab: $selectedTab, accent: playerStore.effectiveAccentColor)
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 4)
            .background(alignment: .bottom) {
                LinearGradient(
                    colors: [
                        .clear,
                        FlowlyTokens.background.opacity(0.68),
                        FlowlyTokens.background.opacity(0.94)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 165)
                .ignoresSafeArea(edges: .bottom)
                .allowsHitTesting(false)
            }

            if showProfileDrawer {
                ProfileDrawerView(
                    isPresented: $showProfileDrawer,
                    showSettings: showSettingsBinding,
                    showLoginSheet: showLoginBinding
                )
                .transition(.asymmetric(
                    insertion: .move(edge: .leading).combined(with: .opacity),
                    removal: .move(edge: .leading).combined(with: .opacity)
                ))
                .zIndex(999)
            }
        }
        .fullScreenCover(isPresented: $showFullPlayer) {
            FullPlayerView()
        }
        .sheet(item: $activeSheet) { sheet in
            switch sheet {
            case .connect:
                ConnectDevicesSheet()
                    .presentationDetents([.medium, .large])
            case .login:
                YandexLoginSheet()
                    .presentationDetents([.medium, .large])
            case .eq:
                EqualizerSheet()
            case .settings:
                SettingsView()
            }
        }
        .task(id: playerStore.isAuthorized) {
            if playerStore.isAuthorized {
                await playerStore.loadTrends()
                await playerStore.loadLibrary()
            }
        }
    }

    @ViewBuilder
    private var tabContent: some View {
        switch selectedTab {
        case .home:
            HomeView(
                showConnectSheet: showConnectBinding,
                showLoginSheet: showLoginBinding,
                showEQ: showEQBinding,
                showSettings: showSettingsBinding,
                showProfileDrawer: $showProfileDrawer
            )
        case .trends:
            TrendsView()
        case .search:
            SearchView()
        case .library:
            LibraryView(showLoginSheet: showLoginBinding)
        }
    }
}

private struct FlowlyTabBar: View {
    @Binding var selectedTab: ContentView.FlowlyTab
    let accent: Color
    @Namespace private var tabNamespace

    private let mainTabs: [ContentView.FlowlyTab] = [.home, .trends, .library]

    var body: some View {
        HStack(spacing: 10) {
            HStack(spacing: 4) {
                ForEach(mainTabs, id: \.self) { tab in
                    let isSelected = (selectedTab == tab)
                    Button {
                        if selectedTab != tab {
                            Haptics.light()
                            withAnimation(.spring(response: 0.34, dampingFraction: 0.78)) {
                                selectedTab = tab
                            }
                        }
                    } label: {
                        Image(systemName: tab.icon)
                            .font(.system(size: 19, weight: isSelected ? .semibold : .regular))
                            .foregroundStyle(isSelected ? accent : .white.opacity(0.68))
                            .symbolEffect(.bounce, value: isSelected)
                            .frame(maxWidth: .infinity)
                            .frame(height: 44)
                            .background {
                                if isSelected {
                                    Capsule()
                                        .fill(.white.opacity(0.14))
                                        .matchedGeometryEffect(id: "activeTabPill", in: tabNamespace)
                                }
                            }
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tab.title)
                }
            }
            .padding(4)
            .flowlyGlass(in: Capsule(), interactive: true)

            let isSearchSelected = (selectedTab == .search)
            Button {
                Haptics.light()
                withAnimation(.spring(response: 0.28, dampingFraction: 0.8)) {
                    selectedTab = .search
                }
            } label: {
                Image(systemName: ContentView.FlowlyTab.search.icon)
                    .font(.system(size: 19, weight: isSearchSelected ? .semibold : .regular))
                    .foregroundStyle(isSearchSelected ? accent : .white.opacity(0.75))
                    .frame(width: 52, height: 52)
                    .background {
                        if isSearchSelected {
                            Circle()
                                .fill(.white.opacity(0.14))
                        }
                    }
                    .flowlyGlass(in: Circle(), interactive: true)
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .contentShape(Circle())
            .accessibilityLabel(ContentView.FlowlyTab.search.title)
        }
    }
}

// MARK: - Taurus / Spotify Style Home

// MARK: - Editorial Liquid Glass Home

private struct HomeView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyConnectService.self) private var connectService
    @Binding var showConnectSheet: Bool
    @Binding var showLoginSheet: Bool
    @Binding var showEQ: Bool
    @Binding var showSettings: Bool
    @Binding var showProfileDrawer: Bool

    @State private var selectedArtistNav: String?
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?

    private let moods: [(title: String, seed: String?, icon: String)] = [
        ("Любое", nil, "sparkles"),
        ("Бодрое", "mood:energetic", "bolt.fill"),
        ("Спокойное", "mood:calm", "moon.stars.fill"),
        ("Весёлое", "mood:happy", "sun.max.fill"),
        ("Грустное", "mood:sad", "cloud.rain.fill"),
        ("Для работы", "activity:work", "laptopcomputer")
    ]

    private var greetingTitle: String {
        let hour = Calendar.current.component(.hour, from: Date())
        switch hour {
        case 5..<12: return "Доброе утро"
        case 12..<18: return "Добрый день"
        case 18..<23: return "Добрый вечер"
        default: return "Доброй ночи"
        }
    }

    private var quickStartTracks: [FfiTrack] {
        var seen = Set<String>()
        var combined: [FfiTrack] = []
        for track in playerStore.queue + playerStore.likedTracks + playerStore.chartTracks {
            if seen.insert(track.id).inserted {
                combined.append(track)
            }
            if combined.count >= 12 { break }
        }
        return combined
    }

    private var favoriteArtists: [(name: String, artworkUrl: String)] {
        var seen = Set<String>()
        var result: [(String, String)] = []
        for track in playerStore.likedTracks + playerStore.queue {
            let primary = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
            guard !primary.isEmpty, seen.insert(primary.lowercased()).inserted else { continue }
            result.append((primary, track.artworkUrl))
            if result.count >= 10 { break }
        }
        return result
    }

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 26) {
                        headerBar
                            .padding(.horizontal, FlowlyTokens.pageMargin)
                            .padding(.top, 8)

                        // Hero Card: Моя волна + Moods inside
                        WaveHeroCard(
                            moods: moods,
                            showLoginSheet: $showLoginSheet
                        )
                        .padding(.horizontal, FlowlyTokens.pageMargin)

                        if let err = playerStore.errorMessage {
                            Text(err)
                                .font(.caption)
                                .foregroundStyle(.red.opacity(0.9))
                                .padding(.horizontal, FlowlyTokens.pageMargin)
                        }

                        // 2-Column Quick Access with real 2x2 playlist collages
                        if playerStore.isAuthorized || !playerStore.playlists.isEmpty {
                            quickGrid
                                .padding(.horizontal, FlowlyTokens.pageMargin)
                        }

                        // Apple Music style 4-row paged columns with Spotify-style swipe actions
                        if !quickStartTracks.isEmpty {
                            QuickStartPagedSection(
                                title: "Быстрый старт",
                                tracks: quickStartTracks,
                                onNavigateArtist: { selectedArtistNav = $0 },
                                onToast: showToast
                            )
                        }

                        // Editorial Chart Cards
                        if !playerStore.chartTracks.isEmpty {
                            ChartEditorialSection(
                                tracks: Array(playerStore.chartTracks.prefix(12)),
                                onNavigateArtist: { selectedArtistNav = $0 },
                                onToast: showToast
                            )
                        }

                        // Favorite Artists circular row
                        if !favoriteArtists.isEmpty {
                            FavoriteArtistsSection(artists: favoriteArtists)
                        }

                        // Liked Tracks carousel
                        if !playerStore.likedTracks.isEmpty {
                            TrackCarouselSection(
                                title: "Избранное",
                                subtitle: "Любимый трек",
                                tracks: Array(playerStore.likedTracks.prefix(15)),
                                queueContext: playerStore.likedTracks,
                                onNavigateArtist: { selectedArtistNav = $0 },
                                onToast: showToast
                            )
                        }
                    }
                    .padding(.bottom, FlowlyTokens.dockClearance)
                }

                // Floating Liquid Glass action toast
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
            .toolbar(.hidden, for: .navigationBar)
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

    private var headerBar: some View {
        HStack(spacing: 12) {
            Button {
                Haptics.light()
                withAnimation(.spring(response: 0.3, dampingFraction: 0.88)) {
                    showProfileDrawer = true
                }
            } label: {
                FlowlyAvatarView(size: 40)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Открыть профиль и меню")

            VStack(alignment: .leading, spacing: 2) {
                Text(greetingTitle)
                    .font(.system(size: 24, weight: .bold))
                    .foregroundStyle(.white)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                if let name = playerStore.accountName, playerStore.isAuthorized {
                    Text(name)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.white.opacity(0.6))
                        .lineLimit(1)
                }
            }

            Spacer()

            if !playerStore.isAuthorized {
                Button("Войти") {
                    showLoginSheet = true
                }
                .font(.subheadline.weight(.semibold))
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(playerStore.effectiveAccentColor, in: Capsule())
                .foregroundStyle(.white)
            } else {
                Button {
                    showConnectSheet = true
                } label: {
                    Image(systemName: connectService.connectedDeviceName != nil ? "hifispeaker.2.fill" : "antenna.radiowaves.left.and.right")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(connectService.connectedDeviceName != nil ? Color.flowlySpotifyGreen : .white.opacity(0.88))
                        .frame(width: 40, height: 40)
                        .background(.ultraThinMaterial, in: Circle())
                        .overlay { Circle().stroke(.white.opacity(0.16), lineWidth: 0.6) }
                }
                .accessibilityLabel("Подключить устройство")

                Button {
                    showEQ = true
                } label: {
                    Image(systemName: "slider.vertical.3")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white.opacity(0.88))
                        .frame(width: 40, height: 40)
                        .background(.ultraThinMaterial, in: Circle())
                        .overlay { Circle().stroke(.white.opacity(0.16), lineWidth: 0.6) }
                }
                .accessibilityLabel("Эквалайзер")
            }
        }
    }

    private var quickGrid: some View {
        let columns = [
            GridItem(.flexible(), spacing: 10),
            GridItem(.flexible(), spacing: 10)
        ]

        return LazyVGrid(columns: columns, spacing: 10) {
            QuickTileButton(
                title: "Любимые",
                subtitle: playerStore.likedTracks.isEmpty ? nil : "\(playerStore.likedTracks.count) треков",
                icon: "heart.fill",
                gradient: [Color(red: 0.34, green: 0.22, blue: 0.80), Color(red: 0.60, green: 0.45, blue: 0.90)],
                isPlaying: audioEngine.isPlaying && playerStore.currentContextName == "Любимые треки"
            ) {
                Haptics.medium()
                if playerStore.currentContextName == "Любимые треки", playerStore.currentTrack != nil {
                    playerStore.togglePlayPause()
                } else if let first = playerStore.likedTracks.first {
                    Task { await playerStore.playTrack(first, queueContext: playerStore.likedTracks, contextName: "Любимые треки") }
                } else if !playerStore.isAuthorized {
                    showLoginSheet = true
                }
            }
            .contextMenu {
                if let first = playerStore.likedTracks.first {
                    Button {
                        Task { await playerStore.playTrack(first, queueContext: playerStore.likedTracks, contextName: "Любимые треки") }
                    } label: {
                        Label("Слушать по порядку", systemImage: "play.fill")
                    }
                    Button {
                        let shuffled = playerStore.likedTracks.shuffled()
                        if let pick = shuffled.first {
                            Task { await playerStore.playTrack(pick, queueContext: shuffled, contextName: "Любимые треки") }
                        }
                    } label: {
                        Label("Перемешать любимые", systemImage: "shuffle")
                    }
                }
            }

            ForEach(playerStore.playlists.prefix(5), id: \.id) { playlist in
                QuickPlaylistTile(
                    playlist: playlist,
                    isPlaying: audioEngine.isPlaying && playerStore.currentContextName == playlist.title
                ) {
                    if let first = playlist.tracks.first {
                        Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
                    }
                }
            }
        }
    }
}

struct HomeDynamicBackdrop: View {
    let palette: [Color]
    let accent: Color

    var body: some View {
        let c1 = palette.first ?? accent
        let c2 = palette.count > 1 ? palette[1] : Color(red: 0.14, green: 0.10, blue: 0.26)
        ZStack {
            FlowlyTokens.background
            RadialGradient(
                colors: [c1.opacity(0.42), c2.opacity(0.20), .clear],
                center: .topLeading,
                startRadius: 20,
                endRadius: 420
            )
            RadialGradient(
                colors: [accent.opacity(0.22), .clear],
                center: .topTrailing,
                startRadius: 10,
                endRadius: 340
            )
        }
        .ignoresSafeArea()
        .animation(.easeInOut(duration: 0.7), value: c1)
        .animation(.easeInOut(duration: 0.7), value: accent)
    }
}

private struct WaveHeroCard: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let moods: [(title: String, seed: String?, icon: String)]
    @Binding var showLoginSheet: Bool

    private var isWaveActive: Bool {
        audioEngine.isPlaying && playerStore.currentTrack != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .center, spacing: 14) {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(isWaveActive ? Color.flowlySpotifyGreen : playerStore.effectiveAccentColor)
                            .frame(width: 7, height: 7)
                        Text(isWaveActive ? "В ЭФИРЕ" : "УМНЫЙ ПОТОК")
                            .font(.caption2.weight(.bold))
                            .tracking(0.8)
                            .foregroundStyle(.white.opacity(0.75))
                    }

                    Text("Моя волна")
                        .font(.system(size: 26, weight: .bold))
                        .foregroundStyle(.white)

                    if let track = playerStore.currentTrack {
                        Text("\(track.title) · \(track.artist)")
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(.white.opacity(0.78))
                            .lineLimit(1)
                    } else {
                        Text("Бесконечная музыка под твоё настроение")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.72))
                            .lineLimit(1)
                    }
                }

                Spacer()

                Button {
                    Haptics.medium()
                    if !playerStore.isAuthorized {
                        showLoginSheet = true
                    } else if playerStore.currentTrack != nil {
                        playerStore.togglePlayPause()
                    } else {
                        Task { await playerStore.startWave(seed: playerStore.selectedWaveSeed) }
                    }
                } label: {
                    ZStack {
                        Circle()
                            .fill(.white)
                            .frame(width: 52, height: 52)
                            .shadow(color: .black.opacity(0.28), radius: 10, y: 4)
                        if playerStore.isLoadingWave {
                            ProgressView().tint(.black)
                        } else {
                            Image(systemName: isWaveActive ? "pause.fill" : "play.fill")
                                .font(.title3.bold())
                                .foregroundStyle(.black)
                                .offset(x: isWaveActive ? 0 : 1.5)
                        }
                    }
                }
                .buttonStyle(.plain)
            }

            // Embedded mood pills
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(moods, id: \.title) { mood in
                        let selected = playerStore.selectedWaveSeed == mood.seed
                        Button {
                            Haptics.light()
                            if !playerStore.isAuthorized {
                                showLoginSheet = true
                            } else {
                                Task { await playerStore.startWave(seed: mood.seed) }
                            }
                        } label: {
                            Label(mood.title, systemImage: mood.icon)
                                .font(.caption.weight(.semibold))
                                .padding(.horizontal, 12)
                                .padding(.vertical, 7)
                                .background(
                                    selected ? .white : .white.opacity(0.12),
                                    in: Capsule()
                                )
                                .foregroundStyle(selected ? .black : .white)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .padding(18)
        .background {
            LinearGradient(
                colors: [
                    playerStore.effectiveAccentColor.opacity(0.45),
                    (playerStore.coverPalette.first ?? Color.purple).opacity(0.32),
                    Color(red: 0.12, green: 0.14, blue: 0.24).opacity(0.88)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .background(.ultraThinMaterial)
        }
        .clipShape(RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous)
                .stroke(
                    LinearGradient(
                        colors: [.white.opacity(0.32), .white.opacity(0.06)],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    ),
                    lineWidth: 0.8
                )
        }
    }
}

struct PlaylistArtworkView: View {
    let playlist: FfiPlaylist
    let size: CGFloat
    let cornerRadius: CGFloat

    private var collageUrls: [URL] {
        var seen = Set<String>()
        var urls: [URL] = []
        for track in playlist.tracks {
            let trimmed = track.artworkUrl.trimmingCharacters(in: .whitespacesAndNewlines)
            guard trimmed.hasPrefix("http"),
                  seen.insert(trimmed).inserted,
                  let url = URL(string: trimmed) else { continue }
            urls.append(url)
            if urls.count == 4 { break }
        }
        return urls
    }

    var body: some View {
        Group {
            if let coverStr = playlist.artworkUrl, !coverStr.isEmpty, let url = URL(string: coverStr) {
                CachedAsyncImage(url: url, targetSize: CGSize(width: size, height: size)) {
                    collageOrFallback
                }
            } else {
                collageOrFallback
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
    }

    @ViewBuilder
    private var collageOrFallback: some View {
        let urls = collageUrls
        if urls.count >= 4 {
            VStack(spacing: 1) {
                HStack(spacing: 1) {
                    collageCell(urls[0])
                    collageCell(urls[1])
                }
                HStack(spacing: 1) {
                    collageCell(urls[2])
                    collageCell(urls[3])
                }
            }
        } else if let first = urls.first {
            AsyncImage(url: first) { phase in
                if let img = phase.image {
                    img.resizable().scaledToFill()
                } else {
                    fallbackTile
                }
            }
        } else {
            fallbackTile
        }
    }

    private func collageCell(_ url: URL) -> some View {
        CachedAsyncImage(url: url, targetSize: CGSize(width: size / 2, height: size / 2)) {
            Color.white.opacity(0.08)
        }
        .frame(width: (size - 1) / 2, height: (size - 1) / 2)
        .clipped()
    }

    private var fallbackTile: some View {
        LinearGradient(
            colors: [Color.white.opacity(0.14), Color.white.opacity(0.05)],
            startPoint: .topLeading,
            endPoint: .bottomTrailing
        )
        .overlay {
            Image(systemName: "music.note.list")
                .font(.caption.bold())
                .foregroundStyle(.white.opacity(0.55))
        }
    }
}

private struct QuickTileButton: View {
    let title: String
    let subtitle: String?
    let icon: String
    let gradient: [Color]
    let isPlaying: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(LinearGradient(colors: gradient, startPoint: .topLeading, endPoint: .bottomTrailing))
                    .frame(width: 48, height: 48)
                    .overlay {
                        Image(systemName: icon)
                            .font(.subheadline.bold())
                            .foregroundStyle(.white)
                    }

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.caption.weight(.bold))
                        .foregroundStyle(.white)
                        .lineLimit(1)
                    if let subtitle {
                        Text(subtitle)
                            .font(.caption2)
                            .foregroundStyle(.white.opacity(0.6))
                            .lineLimit(1)
                    }
                }

                Spacer(minLength: 4)

                if isPlaying {
                    Image(systemName: "waveform")
                        .font(.caption2)
                        .foregroundStyle(Color.flowlyAccent)
                        .padding(.trailing, 8)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .stroke(.white.opacity(0.12), lineWidth: 0.6)
            }
        }
        .buttonStyle(.plain)
    }
}

private struct QuickPlaylistTile: View {
    let playlist: FfiPlaylist
    let isPlaying: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                PlaylistArtworkView(playlist: playlist, size: 48, cornerRadius: 8)

                VStack(alignment: .leading, spacing: 2) {
                    Text(playlist.title)
                        .font(.caption.weight(.bold))
                        .foregroundStyle(.white)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }

                Spacer(minLength: 4)

                if isPlaying {
                    Image(systemName: "waveform")
                        .font(.caption2)
                        .foregroundStyle(Color.flowlyAccent)
                        .padding(.trailing, 8)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .stroke(.white.opacity(0.12), lineWidth: 0.6)
            }
        }
        .buttonStyle(.plain)
    }
}

private struct QuickStartPagedSection: View {
    @Environment(PlayerStore.self) private var playerStore
    let title: String
    let tracks: [FfiTrack]
    let onNavigateArtist: (String) -> Void
    let onToast: (String) -> Void

    private var pages: [[FfiTrack]] {
        stride(from: 0, to: tracks.count, by: 4).map { idx in
            Array(tracks[idx..<min(idx + 4, tracks.count)])
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(title)
                    .font(.title3.bold())
                    .foregroundStyle(.white)
                Spacer()
            }
            .padding(.horizontal, FlowlyTokens.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(Array(pages.enumerated()), id: \.offset) { _, pageTracks in
                        VStack(spacing: 6) {
                            ForEach(pageTracks, id: \.id) { track in
                                SwipeableTrackRow(
                                    track: track,
                                    queueContext: tracks,
                                    onNavigateArtist: onNavigateArtist,
                                    onToast: onToast
                                )
                            }
                        }
                        .containerRelativeFrame(.horizontal) { width, _ in
                            max(width - FlowlyTokens.pageMargin * 2, 260)
                        }
                    }
                }
                .scrollTargetLayout()
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
            .scrollTargetBehavior(.viewAligned)
        }
    }
}

struct SwipeableTrackRow: View {
    @Environment(PlayerStore.self) private var playerStore
    let track: FfiTrack
    let queueContext: [FfiTrack]
    var contextName: String? = nil
    let onNavigateArtist: (String) -> Void
    let onToast: (String) -> Void

    @State private var dragOffset: CGFloat = 0
    @State private var didTriggerHaptic = false

    private let triggerThreshold: CGFloat = 62

    private var primaryArtist: String {
        track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
    }

    private var isLiked: Bool {
        playerStore.isLiked(track.id)
    }

    var body: some View {
        HStack(spacing: 12) {
            CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 50, height: 50)) {
                FlowlyTokens.surfaceLow
                    .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
            }
            .frame(width: 50, height: 50)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            VStack(alignment: .leading, spacing: 3) {
                Text(track.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(track.id == playerStore.currentTrack?.id ? playerStore.effectiveAccentColor : .white)
                    .lineLimit(1)
                Text(track.artist)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.6))
                    .lineLimit(1)
            }

            Spacer()

            Button {
                let willLike = !isLiked
                Task { await playerStore.toggleLike(track: track) }
                onToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
            } label: {
                Image(systemName: isLiked ? "heart.fill" : "heart")
                    .font(.subheadline)
                    .foregroundStyle(isLiked ? playerStore.effectiveAccentColor : .white.opacity(0.45))
                    .frame(width: 32, height: 32)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Menu {
                trackMenuItems
            } label: {
                Image(systemName: "ellipsis")
                    .font(.subheadline)
                    .foregroundStyle(.white.opacity(0.55))
                    .frame(width: 32, height: 32)
                    .contentShape(Rectangle())
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(track.id == playerStore.currentTrack?.id ? .white.opacity(0.11) : .white.opacity(0.05))
        )
        .contentShape(Rectangle())
        .onTapGesture {
            Task { await playerStore.playTrack(track, queueContext: queueContext, contextName: contextName) }
        }
        .contextMenu {
            trackMenuItems
        }
    }

    @ViewBuilder
    private var trackMenuItems: some View {
        Button {
            playerStore.playNextInQueue(track)
            onToast("Сыграет следующим")
        } label: {
            Label("Играть далее", systemImage: "text.insert")
        }
        Button {
            playerStore.appendToQueue(track)
            onToast("Добавлено в очередь")
        } label: {
            Label("Добавить в очередь", systemImage: "text.append")
        }
        Button {
            let willLike = !isLiked
            Task { await playerStore.toggleLike(track: track) }
            onToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
        } label: {
            Label(isLiked ? "Убрать из любимых" : "Добавить в любимые", systemImage: isLiked ? "heart.slash" : "heart")
        }
        if !primaryArtist.isEmpty {
            Button {
                onNavigateArtist(primaryArtist)
            } label: {
                Label("Перейти к артисту", systemImage: "person.crop.circle")
            }
        }
    }
}

private struct ChartEditorialSection: View {
    @Environment(PlayerStore.self) private var playerStore
    let tracks: [FfiTrack]
    let onNavigateArtist: (String) -> Void
    let onToast: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Топ чарта")
                .font(.title3.bold())
                .foregroundStyle(.white)
                .padding(.horizontal, FlowlyTokens.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 14) {
                    ForEach(Array(tracks.enumerated()), id: \.element.id) { index, track in
                        let primaryArtist = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
                        let isLiked = playerStore.isLiked(track.id)

                        Button {
                            Task { await playerStore.playTrack(track, queueContext: tracks, contextName: "Чарт ЯМ") }
                        } label: {
                            ZStack(alignment: .bottomLeading) {
                                AsyncImage(url: URL(string: track.artworkUrl)) { phase in
                                    if let img = phase.image {
                                        img.resizable().scaledToFill()
                                    } else {
                                        FlowlyTokens.surfaceLow
                                    }
                                }
                                .frame(width: 164, height: 204)
                                .clipped()
                                .overlay {
                                    LinearGradient(
                                        colors: [.clear, .black.opacity(0.25), .black.opacity(0.86)],
                                        startPoint: .top,
                                        endPoint: .bottom
                                    )
                                }

                                VStack(alignment: .leading, spacing: 4) {
                                    Text("#\(index + 1)")
                                        .font(.caption2.weight(.bold))
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(.ultraThinMaterial, in: Capsule())
                                        .foregroundStyle(.white)
                                    Spacer()
                                    Text(track.title)
                                        .font(.subheadline.bold())
                                        .foregroundStyle(track.id == playerStore.currentTrack?.id ? playerStore.effectiveAccentColor : .white)
                                        .lineLimit(1)
                                    Text(track.artist)
                                        .font(.caption)
                                        .foregroundStyle(.white.opacity(0.72))
                                        .lineLimit(1)
                                }
                                .padding(12)
                            }
                            .frame(width: 164, height: 204)
                            .clipShape(RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous))
                            .overlay {
                                RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous)
                                    .stroke(.white.opacity(0.14), lineWidth: 0.7)
                            }
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button {
                                playerStore.playNextInQueue(track)
                                onToast("Сыграет следующим")
                            } label: {
                                Label("Играть далее", systemImage: "text.insert")
                            }
                            Button {
                                playerStore.appendToQueue(track)
                                onToast("Добавлено в очередь")
                            } label: {
                                Label("Добавить в очередь", systemImage: "text.append")
                            }
                            Button {
                                let willLike = !isLiked
                                Task { await playerStore.toggleLike(track: track) }
                                onToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
                            } label: {
                                Label(isLiked ? "Убрать из любимых" : "Добавить в любимые", systemImage: isLiked ? "heart.slash" : "heart")
                            }
                            if !primaryArtist.isEmpty {
                                Button {
                                    onNavigateArtist(primaryArtist)
                                } label: {
                                    Label("Перейти к артисту", systemImage: "person.crop.circle")
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
        }
    }
}

private struct FavoriteArtistsSection: View {
    let artists: [(name: String, artworkUrl: String)]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Любимые артисты")
                .font(.title3.bold())
                .foregroundStyle(.white)
                .padding(.horizontal, FlowlyTokens.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 16) {
                    ForEach(artists, id: \.name) { artist in
                        NavigationLink {
                            ArtistDetailView(artistName: artist.name)
                        } label: {
                            VStack(spacing: 8) {
                                AsyncImage(url: URL(string: artist.artworkUrl)) { phase in
                                    if let img = phase.image {
                                        img.resizable().scaledToFill()
                                    } else {
                                        FlowlyTokens.surfaceLow
                                            .overlay { Image(systemName: "person.fill").foregroundStyle(.secondary) }
                                    }
                                }
                                .frame(width: 78, height: 78)
                                .clipShape(Circle())
                                .overlay {
                                    Circle().stroke(.white.opacity(0.18), lineWidth: 0.75)
                                }

                                Text(artist.name)
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .lineLimit(1)
                                    .frame(width: 82)
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
        }
    }
}

private struct TrackCarouselSection: View {
    @Environment(PlayerStore.self) private var playerStore
    let title: String
    let subtitle: String
    let tracks: [FfiTrack]
    let queueContext: [FfiTrack]
    let onNavigateArtist: (String) -> Void
    let onToast: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text(title)
                    .font(.title3.bold())
                    .foregroundStyle(.white)

                Spacer()

                if let first = queueContext.first {
                    Button {
                        Haptics.light()
                        Task { await playerStore.playTrack(first, queueContext: queueContext, contextName: "Любимые треки") }
                    } label: {
                        Image(systemName: "play.fill")
                            .font(.caption.bold())
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(.ultraThinMaterial, in: Circle())
                            .overlay { Circle().stroke(.white.opacity(0.16), lineWidth: 0.6) }
                    }

                    Button {
                        Haptics.light()
                        let shuffled = queueContext.shuffled()
                        if let pick = shuffled.first {
                            Task { await playerStore.playTrack(pick, queueContext: shuffled, contextName: "Любимые треки") }
                        }
                    } label: {
                        Image(systemName: "shuffle")
                            .font(.caption.bold())
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(.ultraThinMaterial, in: Circle())
                            .overlay { Circle().stroke(.white.opacity(0.16), lineWidth: 0.6) }
                    }
                }
            }
            .padding(.horizontal, FlowlyTokens.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(tracks, id: \.id) { track in
                        let primaryArtist = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
                        let isLiked = playerStore.isLiked(track.id)

                        Button {
                            Task { await playerStore.playTrack(track, queueContext: queueContext) }
                        } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                AsyncImage(url: URL(string: track.artworkUrl)) { phase in
                                    if let img = phase.image {
                                        img.resizable().scaledToFill()
                                    } else {
                                        FlowlyTokens.surfaceLow
                                            .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
                                    }
                                }
                                .frame(width: 148, height: 148)
                                .clipShape(RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous))
                                .overlay {
                                    RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous)
                                        .stroke(.white.opacity(0.12), lineWidth: 0.6)
                                }

                                Text(subtitle)
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)

                                Text(track.title)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(
                                        track.id == playerStore.currentTrack?.id ? playerStore.effectiveAccentColor : .white
                                    )
                                    .lineLimit(1)

                                Text(track.artist)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            .frame(width: 148, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button {
                                playerStore.playNextInQueue(track)
                                onToast("Сыграет следующим")
                            } label: {
                                Label("Играть далее", systemImage: "text.insert")
                            }
                            Button {
                                playerStore.appendToQueue(track)
                                onToast("Добавлено в очередь")
                            } label: {
                                Label("Добавить в очередь", systemImage: "text.append")
                            }
                            Button {
                                let willLike = !isLiked
                                Task { await playerStore.toggleLike(track: track) }
                                onToast(willLike ? "Добавлено в любимые" : "Удалено из любимых")
                            } label: {
                                Label(isLiked ? "Убрать из любимых" : "Добавить в любимые", systemImage: isLiked ? "heart.slash" : "heart")
                            }
                            if !primaryArtist.isEmpty {
                                Button {
                                    onNavigateArtist(primaryArtist)
                                } label: {
                                    Label("Перейти к артисту", systemImage: "person.crop.circle")
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
            }
        }
    }
}

// MARK: - Taurus / Spotify Style MiniPlayer

private struct MiniPlayerBar: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyConnectService.self) private var connectService
    @Binding var showConnectSheet: Bool
    @Binding var showFullPlayer: Bool

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Group {
                    if let artwork = playerStore.currentArtwork {
                        Image(uiImage: artwork)
                            .resizable()
                            .scaledToFill()
                    } else {
                        Circle()
                            .fill(.white.opacity(0.12))
                            .overlay {
                                Image(systemName: "music.note")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                    }
                }
                .frame(width: 38, height: 38)
                .clipShape(Circle())

                Group {
                    if let track = playerStore.currentTrack {
                        Text("\(track.title) • ")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                        + Text(track.artist)
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.65))
                    } else {
                        Text("Flowly • ")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                        + Text("Яндекс Музыка")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.65))
                    }
                }
                .lineLimit(1)

                Spacer(minLength: 4)

                Button {
                    Haptics.light()
                    showConnectSheet = true
                } label: {
                    Image(systemName: "headphones")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(
                            connectService.connectedDeviceName != nil || playerStore.eqEnabled
                                ? playerStore.effectiveAccentColor
                                : .white.opacity(0.8)
                        )
                        .frame(width: 36, height: 36)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if playerStore.currentTrack != nil {
                    Button {
                        Task { await playerStore.toggleLikeCurrent() }
                    } label: {
                        Image(systemName: playerStore.isCurrentLiked ? "checkmark.circle.fill" : "plus.circle")
                            .font(.title3)
                            .foregroundStyle(playerStore.isCurrentLiked ? playerStore.effectiveAccentColor : .white.opacity(0.85))
                            .frame(width: 36, height: 36)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }

                Button {
                    Haptics.medium()
                    if connectService.connectedDeviceName != nil {
                        connectService.sendCommand(cmd: "toggle")
                    } else {
                        playerStore.togglePlayPause()
                    }
                } label: {
                    if playerStore.isLoadingTrack {
                        ProgressView()
                            .tint(.white)
                            .frame(width: 36, height: 36)
                    } else {
                        Image(systemName: audioEngine.isPlaying ? "pause.fill" : "play.fill")
                            .font(.title3)
                            .foregroundStyle(.white)
                            .frame(width: 36, height: 36)
                            .contentShape(Rectangle())
                    }
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

            MiniPlayerProgressTrack(progress: audioEngine.progress)
        }
        .flowlyGlass(in: RoundedRectangle(cornerRadius: FlowlyTokens.radiusXl, style: .continuous), interactive: true)
        .shadow(color: .black.opacity(0.45), radius: 14, y: 6)
        .contentShape(Rectangle())
        .onTapGesture {
            Haptics.light()
            showFullPlayer = true
        }
        .gesture(
            DragGesture(minimumDistance: 28)
                .onEnded { val in
                    guard abs(val.translation.width) > abs(val.translation.height) else { return }
                    if val.translation.width < -40 {
                        Haptics.light()
                        if connectService.connectedDeviceName != nil {
                            connectService.sendCommand(cmd: "next")
                        } else {
                            Task { await playerStore.playNext(finished: false) }
                        }
                    } else if val.translation.width > 40 {
                        Haptics.light()
                        Task { await playerStore.playPrevious() }
                    }
                }
        )
    }
}

private struct MiniPlayerProgressTrack: View {
    let progress: PlaybackProgress

    var body: some View {
        let ratio = progress.durationSec > 0
            ? min(max(progress.currentTimeSec / progress.durationSec, 0), 1)
            : 0

        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Rectangle()
                    .fill(.white.opacity(0.15))
                Rectangle()
                    .fill(.white.opacity(0.9))
                    .frame(width: geo.size.width * ratio)
            }
        }
        .frame(height: 2)
        .padding(.horizontal, 16)
    }
}

struct YandexLoginSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var tokenInput = ""
    @State private var showManualToken = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Быстрый вход через ya.ru/device") {
                    if let auth = playerStore.deviceAuth {
                        VStack(spacing: 12) {
                            Text("Введи этот код на странице Яндекса:")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)

                            Text(auth.userCode)
                                .font(.system(size: 32, weight: .bold, design: .monospaced))
                                .textSelection(.enabled)

                            Button {
                                UIPasteboard.general.string = auth.userCode
                                if let url = URL(string: auth.verificationUrl) {
                                    openURL(url)
                                }
                            } label: {
                                Label("Скопировать код и открыть ya.ru/device", systemImage: "safari")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(.flowlyAccent)

                            if playerStore.isPollingAuth {
                                HStack(spacing: 8) {
                                    ProgressView()
                                    Text("Ожидаем подтверждения…")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6)
                    } else {
                        Button {
                            Task { await playerStore.startDeviceAuth() }
                        } label: {
                            Label("Получить код для входа", systemImage: "key.fill")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.flowlyAccent)
                    }
                }

                Section {
                    DisclosureGroup("Вставить OAuth-токен вручную", isExpanded: $showManualToken) {
                        SecureField("OAuth-токен", text: $tokenInput)
                        Button("Войти по токену") {
                            Task {
                                await playerStore.verifyAndSignIn(
                                    token: tokenInput.trimmingCharacters(in: .whitespacesAndNewlines)
                                )
                                if playerStore.isAuthorized {
                                    dismiss()
                                }
                            }
                        }
                        .disabled(tokenInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }

                if let err = playerStore.errorMessage {
                    Section {
                        Text(err)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("Яндекс Музыка")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Закрыть") {
                        playerStore.cancelDeviceAuth()
                        dismiss()
                    }
                }
            }
            .onChange(of: playerStore.isAuthorized) { _, authorized in
                if authorized {
                    dismiss()
                }
            }
            .onDisappear {
                playerStore.cancelDeviceAuth()
            }
        }
    }
}

struct ConnectDevicesSheet: View {
    @Environment(FlowlyConnectService.self) private var connectService
    @Environment(AudioEngineManager.self) private var audioEngine

    var body: some View {
        NavigationStack {
            List {
                Section("Текущее устройство") {
                    Button {
                        connectService.connect(to: ConnectDevice(
                            id: "this-iphone",
                            name: "Этот iPhone",
                            endpointDescription: audioEngine.currentOutputDeviceName,
                            isLocal: true,
                            isActive: true
                        ))
                    } label: {
                        HStack {
                            Label {
                                VStack(alignment: .leading) {
                                    Text("Этот iPhone")
                                        .fontWeight(.semibold)
                                    Text("Вывод: \(audioEngine.currentOutputDeviceName)")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            } icon: {
                                Image(systemName: "iphone")
                                    .foregroundStyle(Color.flowlyAccent)
                            }
                            Spacer()
                            if connectService.activeDeviceId == "this-iphone" {
                                Image(systemName: "checkmark")
                                    .foregroundStyle(Color.flowlyAccent)
                            }
                        }
                    }
                }

                Section("Flowly Connect (Wi-Fi)") {
                    if connectService.discoveredDevices.isEmpty {
                        Text("Поиск десктопных устройств Flowly в локальной сети…")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(connectService.discoveredDevices) { device in
                            Button {
                                connectService.connect(to: device)
                            } label: {
                                HStack {
                                    Label(device.name, systemImage: "laptopcomputer")
                                    Spacer()
                                    if connectService.activeDeviceId == device.id {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(Color.flowlyAccent)
                                    }
                                }
                            }
                        }
                    }
                }

                Section("AirPlay и Bluetooth") {
                    HStack {
                        Text("Выбрать аудиовыход")
                        Spacer()
                        AirPlayRoutePicker()
                            .frame(width: 32, height: 32)
                    }
                }
            }
            .navigationTitle("Устройства")
            .navigationBarTitleDisplayMode(.inline)
        }
    }
}

private struct AirPlayRoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.tintColor = UIColor(Color.flowlyAccent)
        return view
    }

    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

#Preview {
    let engine = AudioEngineManager()
    let store = PlayerStore(audioEngine: engine)
    return ContentView()
        .environment(engine)
        .environment(store)
        .environment(FlowlyConnectService())
        .preferredColorScheme(.dark)
}
