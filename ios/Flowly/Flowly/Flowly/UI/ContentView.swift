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

        var qaId: String {
            switch self {
            case .home: return "home"
            case .trends: return "trends"
            case .search: return "search"
            case .library: return "library"
            }
        }
    }

    enum ActiveSheet: String, Identifiable {
        case connect, login, eq, settings
        var id: String { rawValue }
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var coordinator = PerformanceCoordinator.shared
    @State private var selectedTab: FlowlyTab = .home
    @State private var activeSheet: ActiveSheet?
    @State private var showFullPlayer = false
    @State private var fullPlayerDismissProgress: CGFloat = 0
    @State private var showProfileDrawer = false
    @Namespace private var playerTransition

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
        let effectiveStyle = coordinator.effectiveVisualStyle
        ZStack {
            Group {
                if #available(iOS 26.0, *), effectiveStyle == .glass {
                    nativeTabRoot
                } else {
                    legacyTabRoot
                }
            }
            .environment(\.atmosphereAnimationsPaused, showFullPlayer)
            .allowsHitTesting(!showFullPlayer)
            .accessibilityHidden(showFullPlayer)

            if showFullPlayer {
                FullPlayerView(
                    playerNamespace: playerTransition,
                    onDismiss: {
                        withAnimation(reduceMotion ? .easeOut(duration: 0.2) : .spring(response: 0.34, dampingFraction: 0.88)) {
                            fullPlayerDismissProgress = 0
                            showFullPlayer = false
                        }
                    }
                )
                .transition(
                    reduceMotion
                        ? .opacity
                        : .asymmetric(
                            insertion: .move(edge: .bottom).combined(with: .opacity),
                            removal: .move(edge: .bottom).combined(with: .opacity)
                        )
                )
                .zIndex(1000)
            }
        }
        .environment(\.flowlyVisualStyle, effectiveStyle)
        .sheet(item: $activeSheet) { sheet in
            switch sheet {
            case .connect:
                ConnectDevicesSheet()
                    .presentationDetents([.medium, .large])
                    .flowlySheetBackground()
            case .login:
                YandexLoginSheet()
                    .presentationDetents([.medium, .large])
                    .flowlySheetBackground()
            case .eq:
                EqualizerSheet()
                    .flowlySheetBackground()
            case .settings:
                SettingsView()
                    .flowlySheetBackground()
            }
        }
        .task(id: playerStore.isAuthorized) {
            if playerStore.isAuthorized {
                async let trends: Void = playerStore.loadTrends()
                async let library: Void = playerStore.loadLibrary()
                _ = await (trends, library)
            }
        }
        #if DEBUG
        .task(id: playerStore.isInitialRestoreReady) {
            if playerStore.isInitialRestoreReady {
                FlowlyQAHarness.shared.handleLaunchArgumentsIfNeeded(
                    playerStore: playerStore,
                    audioEngine: audioEngine,
                    onSwitchTab: { tabId in
                        if let tab = FlowlyTab.allCases.first(where: { $0.qaId == tabId }) {
                            selectedTab = tab
                        }
                    },
                    onToggleFullPlayer: { show in
                        showFullPlayer = show
                    }
                )
            }
        }
        #endif
    }

    @available(iOS 26.0, *)
    private var nativeTabRoot: some View {
        ZStack(alignment: .leading) {
            TabView(selection: $selectedTab) {
                Tab(FlowlyTab.home.title, systemImage: FlowlyTab.home.icon, value: FlowlyTab.home) {
                    HomeView(
                        showConnectSheet: showConnectBinding,
                        showLoginSheet: showLoginBinding,
                        showEQ: showEQBinding,
                        showSettings: showSettingsBinding,
                        showProfileDrawer: $showProfileDrawer,
                        onOpenLibrary: {
                            withAnimation(AtmosphereMotion.snappy) {
                                selectedTab = .library
                            }
                        }
                    )
                }

                Tab(FlowlyTab.trends.title, systemImage: FlowlyTab.trends.icon, value: FlowlyTab.trends) {
                    TrendsView()
                }

                Tab(FlowlyTab.library.title, systemImage: FlowlyTab.library.icon, value: FlowlyTab.library) {
                    LibraryView(showLoginSheet: showLoginBinding)
                }

                Tab(FlowlyTab.search.title, systemImage: FlowlyTab.search.icon, value: FlowlyTab.search, role: .search) {
                    SearchView()
                }
            }
            .tint(playerStore.effectiveAccentColor)
            .tabViewBottomAccessory {
                MiniPlayerBar(
                    showConnectSheet: showConnectBinding,
                    showFullPlayer: $showFullPlayer,
                    playerNamespace: playerTransition,
                    isNativeBottomAccessory: true
                )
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
    }

    private var legacyTabRoot: some View {
        ZStack(alignment: .bottom) {
            tabContent
                .frame(maxWidth: .infinity, maxHeight: .infinity)

            VStack(spacing: 6) {
                MiniPlayerBar(
                    showConnectSheet: showConnectBinding,
                    showFullPlayer: $showFullPlayer,
                    playerNamespace: playerTransition,
                    isNativeBottomAccessory: false
                )
                FlowlyTabBar(selectedTab: $selectedTab, accent: playerStore.effectiveAccentColor)
            }
            .padding(.horizontal, 14)
            .padding(.bottom, -4)
            .background(alignment: .bottom) {
                let bg = AtmospherePalette.oledBlack
                LinearGradient(
                    colors: [
                        .clear,
                        bg.opacity(0.72),
                        bg.opacity(0.98)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 164)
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
                showProfileDrawer: $showProfileDrawer,
                onOpenLibrary: {
                    withAnimation(AtmosphereMotion.snappy) {
                        selectedTab = .library
                    }
                }
            )
            .environment(\.atmosphereAnimationsPaused, showFullPlayer)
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
    @Environment(PlayerStore.self) private var playerStore
    @Binding var selectedTab: ContentView.FlowlyTab
    let accent: Color
    @Namespace private var tabNamespace

    private let mainTabs: [ContentView.FlowlyTab] = [.home, .trends, .library]

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
                ForEach(mainTabs, id: \.self) { tab in
                    let isSelected = (selectedTab == tab)
                    Button {
                        if selectedTab != tab {
                            Haptics.light()
                            withAnimation(AtmosphereMotion.snappy) {
                                selectedTab = tab
                            }
                        }
                    } label: {
                        VStack(spacing: 2) {
                            Image(systemName: tab.icon)
                                .font(.system(size: playerStore.showTabLabels ? 17 : 20, weight: isSelected ? .semibold : .regular))
                                .symbolEffect(.bounce, value: isSelected)
                            if playerStore.showTabLabels {
                                Text(tab.title)
                                    .font(.system(size: 10, weight: isSelected ? .semibold : .medium))
                                    .lineLimit(1)
                            }
                        }
                        .foregroundStyle(isSelected ? accent : AtmospherePalette.primaryText.opacity(0.65))
                        .frame(maxWidth: .infinity)
                        .frame(height: 46)
                        .background {
                            if isSelected {
                                Capsule()
                                    .fill(.white.opacity(0.09))
                                    .matchedGeometryEffect(id: "activeTabPill", in: tabNamespace)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tab.title)
                    .accessibilityIdentifier("tab_\(tab.qaId)")
                }
            }
            .padding(4)
            .flowlyGlass(in: Capsule(), interactive: false)

            let isSearchSelected = (selectedTab == .search)
            Button {
                Haptics.light()
                withAnimation(AtmosphereMotion.snappy) {
                    selectedTab = .search
                }
            } label: {
                Image(systemName: ContentView.FlowlyTab.search.icon)
                    .font(.system(size: 20, weight: isSearchSelected ? .semibold : .regular))
                    .foregroundStyle(isSearchSelected ? accent : AtmospherePalette.primaryText.opacity(0.78))
                    .frame(width: 54, height: 54)
                    .background {
                        if isSearchSelected {
                            Circle()
                                .fill(.white.opacity(0.09))
                        }
                    }
                    .flowlyGlass(in: Circle(), interactive: false)
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .contentShape(Circle())
            .accessibilityLabel(ContentView.FlowlyTab.search.title)
            .accessibilityIdentifier("tab_search")
        }
    }
}

// MARK: - Taurus / Spotify Style Home

// MARK: - Editorial Liquid Glass Home

private struct HomeScrollOffsetKey: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = nextValue()
    }
}

private struct HomeScrollOffsetModifier: ViewModifier {
    @Binding var scrollOffset: CGFloat

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .onScrollGeometryChange(for: CGFloat.self) { geo in
                    let raw = -(geo.contentOffset.y + geo.contentInsets.top)
                    let clamped = min(max(0, -raw), 280)
                    // Quantize to 4pt steps and stop invalidating below 280pt
                    return -(clamped / 4.0).rounded() * 4.0
                } action: { _, newValue in
                    if scrollOffset != newValue {
                        scrollOffset = newValue
                    }
                }
        } else {
            content
                .coordinateSpace(name: "homeScroll")
                .onPreferenceChange(HomeScrollOffsetKey.self) { value in
                    let clamped = min(max(0, -value), 280)
                    let quantized = -(clamped / 4.0).rounded() * 4.0
                    if scrollOffset != quantized {
                        scrollOffset = quantized
                    }
                }
        }
    }
}

/// Isolates scrollOffset state from HomeView's scrollContent so scrolling never invalidates track/artist lists.
private struct HomeScrollBackdropHost<Content: View>: View {
    let mode: AtmosphereMode
    let intensity: AtmosphereIntensity
    let timeOfDay: AtmosphereTimeOfDay
    let coverPalette: [Color]
    let accent: Color
    let artworkSource: AtmosphereArtworkSource
    let artistPhotoURL: URL?
    let visualStyle: EffectiveVisualStyle
    let reduceMotion: Bool
    let oledEnabled: Bool
    let grainEnabled: Bool
    let content: Content

    @State private var scrollOffset: CGFloat = 0

    init(
        mode: AtmosphereMode,
        intensity: AtmosphereIntensity,
        timeOfDay: AtmosphereTimeOfDay,
        coverPalette: [Color],
        accent: Color,
        artworkSource: AtmosphereArtworkSource,
        artistPhotoURL: URL?,
        visualStyle: EffectiveVisualStyle,
        reduceMotion: Bool,
        oledEnabled: Bool,
        grainEnabled: Bool,
        @ViewBuilder content: () -> Content
    ) {
        self.mode = mode
        self.intensity = intensity
        self.timeOfDay = timeOfDay
        self.coverPalette = coverPalette
        self.accent = accent
        self.artworkSource = artworkSource
        self.artistPhotoURL = artistPhotoURL
        self.visualStyle = visualStyle
        self.reduceMotion = reduceMotion
        self.oledEnabled = oledEnabled
        self.grainEnabled = grainEnabled
        self.content = content()
    }

    private var scrollAttenuation: Double {
        let scrolled = max(0, -scrollOffset)
        return max(0.0, min(1.0, 1.0 - (scrolled / 260.0)))
    }

    private var statusBarScrimOpacity: Double {
        let scrolled = max(0, -scrollOffset)
        return min(0.92, 0.20 + (scrolled / 120.0) * 0.72)
    }

    var body: some View {
        ZStack(alignment: .top) {
            AtmosphereBackground(
                mode: mode,
                intensity: intensity,
                timeOfDay: timeOfDay,
                coverPalette: coverPalette,
                accent: accent,
                artworkSource: artworkSource,
                oledEnabled: oledEnabled,
                grainEnabled: grainEnabled,
                showWaves: true,
                scrollAttenuation: scrollAttenuation
            )

            if let artistPhotoURL {
                let isEco = PerformanceCoordinator.shared.profile == .eco
                let baseOpacity: Double = isEco ? 0.52 : (visualStyle == .classic ? 0.66 : 0.78)
                let dynamicOpacity = baseOpacity * (0.15 + 0.85 * scrollAttenuation)
                HStack(spacing: 0) {
                    Spacer(minLength: 0)
                    FramedArtistImage(
                        url: artistPhotoURL,
                        width: 310,
                        height: 410,
                        targetSize: CGSize(width: 380, height: 420)
                    )
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .clear, location: 0.0),
                                .init(color: .black.opacity(0.32), location: 0.28),
                                .init(color: .black, location: 0.68)
                            ],
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                    }
                    .mask {
                        LinearGradient(
                            stops: [
                                .init(color: .black.opacity(0.65), location: 0.0),
                                .init(color: .black, location: 0.14),
                                .init(color: .black.opacity(0.85), location: 0.50),
                                .init(color: .clear, location: 1.0)
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    }
                    .opacity(dynamicOpacity)
                }
                .frame(maxWidth: .infinity, alignment: .topTrailing)
                .ignoresSafeArea(edges: .top)
                .allowsHitTesting(false)
                .id(artistPhotoURL)
                .transition(reduceMotion ? .identity : .opacity)
            }

            content
                .modifier(HomeScrollOffsetModifier(scrollOffset: $scrollOffset))

            LinearGradient(
                colors: [
                    AtmospherePalette.oledBlack.opacity(statusBarScrimOpacity),
                    AtmospherePalette.oledBlack.opacity(statusBarScrimOpacity * 0.45),
                    .clear
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .frame(height: 76)
            .ignoresSafeArea(edges: .top)
            .allowsHitTesting(false)
        }
    }
}

private struct HomeView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyConnectService.self) private var connectService
    @Binding var showConnectSheet: Bool
    @Binding var showLoginSheet: Bool
    @Binding var showEQ: Bool
    @Binding var showSettings: Bool
    @Binding var showProfileDrawer: Bool
    var onOpenLibrary: () -> Void

    @State private var selectedArtistNav: String?
    @State private var showLikedDetail = false
    @State private var toastMessage: String?
    @State private var toastTask: Task<Void, Never>?
    @State private var artistPhotoURL: URL?
    @State private var artistPhotoCache: [String: URL] = [:]
    @State private var artistPhotoMissing: Set<String> = []
    @State private var artistPhotoTask: Task<Void, Never>?
    @State private var artistPhotoGeneration: UInt64 = 0
    @State private var activeBackdropArtistKey: String = ""
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    #if DEBUG || FLOWLY_INTERNAL_HUD
    @State private var showPerformanceLab = false
    #endif

    private let moods: [(title: String, seed: String?, icon: String)] = [
        ("Любое", nil, "sparkles"),
        ("Бодрое", "mood:energetic", "bolt.fill"),
        ("Спокойное", "mood:calm", "moon.stars.fill"),
        ("Весёлое", "mood:happy", "sun.max.fill"),
        ("Грустное", "mood:sad", "cloud.rain.fill"),
        ("Для работы", "activity:work", "laptopcomputer")
    ]

    private var currentTimeOfDay: AtmosphereTimeOfDay {
        playerStore.atmosphereMode == .manual
            ? playerStore.atmosphereManualTime
            : AtmosphereTimeOfDay.current()
    }

    private var currentPrimaryArtist: String? {
        guard let raw = playerStore.currentTrack?.artist else { return nil }
        let primary = raw.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) } ?? raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return primary.isEmpty ? nil : primary
    }

    private func updateArtistBackdrop(for artistName: String?) {
        let key = artistName?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        guard key != activeBackdropArtistKey else { return }
        activeBackdropArtistKey = key
        artistPhotoTask?.cancel()
        artistPhotoGeneration &+= 1
        let gen = artistPhotoGeneration

        let applyURL: (URL?) -> Void = { url in
            if reduceMotion {
                artistPhotoURL = url
            } else {
                withAnimation(.easeInOut(duration: 0.35)) {
                    artistPhotoURL = url
                }
            }
        }

        guard let primary = artistName, !key.isEmpty, !artistPhotoMissing.contains(key) else {
            applyURL(nil)
            return
        }
        if let cached = artistPhotoCache[key] {
            applyURL(cached)
            return
        }
        artistPhotoTask = Task {
            let info = await playerStore.loadArtistInfo(name: primary)
            guard !Task.isCancelled,
                  artistPhotoGeneration == gen,
                  activeBackdropArtistKey == key else { return }
            if let urlStr = info?.artworkUrl?.trimmingCharacters(in: .whitespacesAndNewlines),
               urlStr.hasPrefix("http"),
               let url = URL(string: urlStr) {
                if artistPhotoCache.count >= 40, let oldest = artistPhotoCache.keys.first {
                    artistPhotoCache.removeValue(forKey: oldest)
                }
                artistPhotoCache[key] = url
                applyURL(url)
            } else {
                artistPhotoMissing.insert(key)
                applyURL(nil)
            }
        }
    }

    private var heroArtworkSource: AtmosphereArtworkSource {
        if let current = playerStore.currentArtwork {
            return .uiImage(current)
        }
        if let urlStr = playerStore.history.first?.artworkUrl ?? playerStore.likedTracks.first?.artworkUrl,
           let url = URL(string: urlStr) {
            return .url(url)
        }
        return .none
    }

    private var headphonesTracks: [FfiTrack] {
        var seen = Set<String>()
        var combined: [FfiTrack] = []
        for track in playerStore.history + playerStore.queue + playerStore.likedTracks {
            if seen.insert(track.id).inserted {
                combined.append(track)
            }
            if combined.count >= 6 { break }
        }
        return combined
    }

    private var favoriteArtists: [(name: String, artworkUrl: String)] {
        playerStore.historyBasedArtists(limit: 10)
    }

    private var onRepeatItems: [(track: FfiTrack, count: Int)] {
        playerStore.onRepeatTracks(limit: 8)
    }

    private var forgottenItems: [FfiTrack] {
        playerStore.forgottenLikedTracks(limit: 6)
    }

    var body: some View {
        NavigationStack {
            ZStack(alignment: .top) {
                HomeScrollBackdropHost(
                    mode: playerStore.atmosphereMode,
                    intensity: playerStore.atmosphereIntensity,
                    timeOfDay: currentTimeOfDay,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor,
                    artworkSource: heroArtworkSource,
                    artistPhotoURL: artistPhotoURL,
                    visualStyle: PerformanceCoordinator.shared.effectiveVisualStyle,
                    reduceMotion: reduceMotion,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled
                ) {
                    scrollContent
                }

                // Floating Liquid Glass action toast
                if let toastMessage {
                    HStack(spacing: 8) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(playerStore.effectiveAccentColor)
                        Text(toastMessage)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .flowlyGlass(in: Capsule(), interactive: false)
                    .overlay {
                        Capsule().stroke(AtmospherePalette.highlightBorder, lineWidth: 0.75)
                    }
                    .shadow(color: .black.opacity(0.35), radius: 14, y: 6)
                    .padding(.top, 10)
                    .transition(.move(edge: .top).combined(with: .opacity))
                    .zIndex(10)
                }
            }
            .navigationDestination(item: $selectedArtistNav) { artistName in
                ArtistDetailView(artistName: artistName)
            }
            .navigationDestination(isPresented: $showLikedDetail) {
                LikedTracksDetailView()
            }
            .toolbar(.hidden, for: .navigationBar)
            .task(id: currentPrimaryArtist) {
                updateArtistBackdrop(for: currentPrimaryArtist)
            }
            .onAppear {
                playerStore.loadLazyReleasesIfNeeded()
            }
            #if DEBUG || FLOWLY_INTERNAL_HUD
            .sheet(isPresented: $showPerformanceLab) {
                PerformanceLabView()
            }
            #endif
        }
    }

    private var scrollContent: some View {
        ScrollView(showsIndicators: false) {
            LazyVStack(alignment: .leading, spacing: AtmosphereSpacing.sectionGap) {
                headerBar
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.top, 2)
                    .background {
                        GeometryReader { geo in
                            Color.clear
                                .preference(
                                    key: HomeScrollOffsetKey.self,
                                    value: geo.frame(in: .named("homeScroll")).minY
                                )
                        }
                    }

                EditorialHeading(
                    eyebrow: currentTimeOfDay.greeting,
                    title: (playerStore.isAuthorized ? playerStore.accountName : nil) ?? (playerStore.authState == .restoringSession ? "…" : "Слушатель")
                )
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                .padding(.top, -10)

                // Dynamic Atmosphere Playback Hero
                AtmospherePlaybackHero(
                    moods: moods,
                    showLoginSheet: $showLoginSheet,
                    onOpenLiked: { showLikedDetail = true },
                    onOpenLibrary: onOpenLibrary,
                    onOpenArtist: { selectedArtistNav = $0 }
                )

                if let err = playerStore.errorMessage {
                    Text(err)
                        .font(AtmosphereTypography.caption)
                        .foregroundStyle(AtmospherePalette.primaryAccent)
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                }

                // Твоя медиатека — large square artwork carousel
                if playerStore.isAuthorized || !playerStore.playlists.isEmpty {
                    mediaLibraryCarousel
                }

                // На репите — most played tracks (hidden if < 3 repeated tracks)
                if !onRepeatItems.isEmpty {
                    onRepeatSection(items: onRepeatItems)
                }

                // Снова в твоих наушниках — compact borderless TrackRows
                if !headphonesTracks.isEmpty {
                    headphonesSection
                }

                // Твой вайб — personal mood/activity stations
                if playerStore.isAuthorized {
                    yourVibeSection
                }

                // Новое от твоих артистов — lazy cached fresh releases
                if !playerStore.recentArtistReleases.isEmpty {
                    newFromArtistsSection(releases: playerStore.recentArtistReleases)
                }

                // Давно не слушал — forgotten liked tracks
                if !forgottenItems.isEmpty {
                    forgottenSection(tracks: forgottenItems)
                }

                // Editorial Chart Cards
                if !playerStore.chartTracks.isEmpty {
                    ChartEditorialSection(
                        tracks: Array(playerStore.chartTracks.prefix(12)),
                        onNavigateArtist: { selectedArtistNav = $0 },
                        onToast: showToast
                    )
                }

                // Твои артисты — listening history based circular row
                if !favoriteArtists.isEmpty {
                    FavoriteArtistsSection(title: "Твои артисты", artists: favoriteArtists)
                }

                // Restrained editorial footer
                VStack(spacing: 6) {
                    FlowlyWordmark(fontSize: 18, dotColor: playerStore.effectiveAccentColor)
                    Text("Music is a feeling.")
                        .font(.system(size: 13, weight: .regular, design: .serif).italic())
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .frame(maxWidth: .infinity)
                .padding(.top, 14)
                .padding(.bottom, 8)
            }
            .padding(.bottom, homeBottomClearance)
        }
    }

    private var homeBottomClearance: CGFloat {
        if #available(iOS 26.0, *) {
            return 24
        }
        return AtmosphereSpacing.dockClearance
    }

    private func showToast(_ message: String) {
        toastTask?.cancel()
        withAnimation(AtmosphereMotion.snappy) {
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
        HStack(spacing: 10) {
            FlowlyWordmark(fontSize: 22, dotColor: playerStore.effectiveAccentColor)
            #if DEBUG || FLOWLY_INTERNAL_HUD
                .contentShape(Rectangle())
                .onLongPressGesture(minimumDuration: 0.7, maximumDistance: 12) {
                    guard !showPerformanceLab else { return }
                    Haptics.light()
                    showPerformanceLab = true
                }
            #endif

            Spacer()

            if !playerStore.authState.isRestoringOrCached {
                Button("Войти") {
                    Haptics.light()
                    showLoginSheet = true
                }
                .font(AtmosphereTypography.pill)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(playerStore.effectiveAccentColor, in: Capsule())
                .foregroundStyle(.white)
            } else {
                Menu {
                    Button {
                        Haptics.light()
                        showConnectSheet = true
                    } label: {
                        Label(
                            connectService.connectedDeviceName.map { "Connect: \($0)" } ?? "Устройства и Connect",
                            systemImage: connectService.connectedDeviceName != nil ? "hifispeaker.2.fill" : "antenna.radiowaves.left.and.right"
                        )
                    }

                    Button {
                        Haptics.light()
                        showEQ = true
                    } label: {
                        Label("Эквалайзер", systemImage: "slider.vertical.3")
                    }
                } label: {
                    ZStack(alignment: .topTrailing) {
                        Image(systemName: connectService.connectedDeviceName != nil ? "hifispeaker.2.fill" : "slider.horizontal.3")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(connectService.connectedDeviceName != nil ? Color.flowlySpotifyGreen : AtmospherePalette.primaryText)
                            .frame(width: 36, height: 36)
                            .flowlyGlass(in: Circle(), interactive: true)
                            .overlay {
                                Circle().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                            }
                            .contentShape(Circle())
                        if connectService.connectedDeviceName != nil {
                            Circle()
                                .fill(Color.flowlySpotifyGreen)
                                .frame(width: 7, height: 7)
                                .offset(x: 1, y: -1)
                        }
                    }
                }
                .accessibilityLabel(connectService.connectedDeviceName != nil ? "Быстрые действия (Connect активен)" : "Быстрые действия")
            }

            Button {
                Haptics.light()
                withAnimation(AtmosphereMotion.snappy) {
                    showProfileDrawer = true
                }
            } label: {
                FlowlyAvatarView(size: 36)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Открыть профиль и меню")
        }
    }

    private var mediaLibraryCarousel: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(
                title: "Твоя медиатека",
                trailingTitle: "Все",
                onTrailingTap: onOpenLibrary
            )
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ArtworkCard(
                        title: "Любимые",
                        subtitle: playerStore.likedTracks.isEmpty ? "Треки" : "\(playerStore.displayedLikedCount) треков",
                        size: 136
                    ) {
                        Haptics.light()
                        if !playerStore.authState.isRestoringOrCached {
                            showLoginSheet = true
                        } else {
                            showLikedDetail = true
                        }
                    } artwork: {
                        ZStack {
                            LinearGradient(
                                colors: [
                                    playerStore.effectiveAccentColor.opacity(0.9),
                                    Color(red: 0.42, green: 0.06, blue: 0.14),
                                    AtmospherePalette.void
                                ],
                                startPoint: .topLeading,
                                endPoint: .bottomTrailing
                            )
                            Image(systemName: audioEngine.isPlaying && playerStore.currentContextName == "Любимые треки" ? "waveform" : "heart.fill")
                                .font(.system(size: 32, weight: .semibold))
                                .foregroundStyle(.white)
                        }
                    }
                    .contextMenu {
                        if let first = playerStore.likedTracks.first {
                            Button {
                                Task { await playerStore.playLikedTracks(startingAt: first, shuffled: false) }
                            } label: {
                                Label("Слушать по порядку", systemImage: "play.fill")
                            }
                            Button {
                                Task { await playerStore.playLikedTracks(shuffled: true) }
                            } label: {
                                Label("Перемешать любимые", systemImage: "shuffle")
                            }
                        }
                    }

                    ForEach(playerStore.playlists.prefix(8), id: \.id) { playlist in
                        ArtworkCard(
                            title: playlist.title,
                            subtitle: "\(playlist.tracks.count) треков",
                            size: 136
                        ) {
                            Haptics.medium()
                            if let first = playlist.tracks.first {
                                Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
                            }
                        } artwork: {
                            PlaylistArtworkView(playlist: playlist, size: 136, cornerRadius: AtmosphereSpacing.radiusMd)
                        }
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    private func onRepeatSection(items: [(track: FfiTrack, count: Int)]) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "На репите")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(items, id: \.track.id) { item in
                        Button {
                            Haptics.light()
                            Task {
                                await playerStore.playTrack(
                                    item.track,
                                    queueContext: items.map(\.track),
                                    contextName: "На репите"
                                )
                            }
                        } label: {
                            VStack(alignment: .leading, spacing: 8) {
                                ZStack(alignment: .topTrailing) {
                                    CachedAsyncImage(url: URL(string: item.track.artworkUrl), targetSize: CGSize(width: 136, height: 136)) {
                                        Color.white.opacity(0.08)
                                    }
                                    .frame(width: 136, height: 136)
                                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))

                                    Text("×\(item.count)")
                                        .font(.system(size: 11, weight: .bold))
                                        .foregroundStyle(.white)
                                        .padding(.horizontal, 7)
                                        .padding(.vertical, 3)
                                        .background(.black.opacity(0.65), in: Capsule())
                                        .padding(8)
                                }
                                Text(item.track.title)
                                    .font(AtmosphereTypography.ui(size: 13, weight: .semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                Text(item.track.artist)
                                    .font(AtmosphereTypography.caption)
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .lineLimit(1)
                            }
                            .frame(width: 136, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    private var yourVibeSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "Твой вайб")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 12) {
                    ForEach(moods, id: \.title) { mood in
                        let selected = playerStore.playbackContext.isWave && playerStore.selectedWaveSeed == mood.seed
                        Button {
                            Haptics.medium()
                            Task { await playerStore.startWave(seed: mood.seed) }
                        } label: {
                            VStack(alignment: .leading, spacing: 8) {
                                Image(systemName: mood.icon)
                                    .font(.system(size: 16, weight: .semibold))
                                    .foregroundStyle(selected ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText)
                                Spacer(minLength: 0)
                                Text(mood.title)
                                    .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                            }
                            .padding(14)
                            .frame(width: 142, height: 86, alignment: .leading)
                            .background(
                                LinearGradient(
                                    colors: [
                                        (selected ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText).opacity(selected ? 0.22 : 0.08),
                                        Color.white.opacity(0.03)
                                    ],
                                    startPoint: .topLeading,
                                    endPoint: .bottomTrailing
                                ),
                                in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                            )
                            .overlay {
                                RoundedRectangle(cornerRadius: 16, style: .continuous)
                                    .stroke(
                                        selected ? playerStore.effectiveAccentColor.opacity(0.65) : AtmospherePalette.subtleBorder,
                                        lineWidth: 0.75
                                    )
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
            }
        }
    }

    private func newFromArtistsSection(releases: [PlayerStore.HomeArtistReleaseItem]) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "Новое от твоих артистов")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(releases) { release in
                        NavigationLink {
                            ArtistDetailView(artistName: release.artistName)
                        } label: {
                            VStack(alignment: .leading, spacing: 8) {
                                CachedAsyncImage(url: URL(string: release.artworkUrl), targetSize: CGSize(width: 140, height: 140)) {
                                    Color.white.opacity(0.08)
                                }
                                .frame(width: 140, height: 140)
                                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))

                                Text(release.title)
                                    .font(AtmosphereTypography.ui(size: 13, weight: .semibold))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(1)
                                Text("\(release.artistName) · \(FlowlyFormatters.year(release.year))")
                                    .font(AtmosphereTypography.caption)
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

    private func forgottenSection(tracks: [FfiTrack]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "Давно не слушал")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            LazyVStack(spacing: 4) {
                ForEach(tracks, id: \.id) { track in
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
                                    queueContext: tracks,
                                    contextName: "Давно не слушал"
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

    private var headphonesSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "Снова в твоих наушниках")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            VStack(spacing: 4) {
                ForEach(headphonesTracks, id: \.id) { track in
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
                                    queueContext: headphonesTracks,
                                    contextName: "Снова в твоих наушниках"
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
                if let waveErr = playerStore.waveErrorMessage {
                    Text(waveErr)
                        .font(AtmosphereTypography.caption)
                        .foregroundStyle(AtmospherePalette.primaryAccent)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)
        }
    }
}

// MARK: - Atmosphere Playback Hero

private struct AtmospherePlaybackHero: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let moods: [(title: String, seed: String?, icon: String)]
    @Binding var showLoginSheet: Bool
    var onOpenLiked: () -> Void
    var onOpenLibrary: () -> Void
    var onOpenArtist: (String) -> Void

    private var hasTrack: Bool {
        playerStore.currentTrack != nil
    }

    private var isWaveContext: Bool {
        !hasTrack || playerStore.playbackContext.isWave
    }

    private var isWavePlaying: Bool {
        audioEngine.isPlaying
            && hasTrack
            && playerStore.playbackContext.isWave
            && playerStore.isWaveConfirmedActive
    }

    private var contextSourceLabel: String {
        guard hasTrack else { return "УМНЫЙ ПОТОК" }
        switch playerStore.playbackContext {
        case .wave:
            return isWavePlaying ? "В ЭФИРЕ • ROTOR" : "УМНЫЙ ПОТОК"
        case .likedTracks:
            return "КОЛЛЕКЦИЯ"
        case .playlist:
            return "ПЛЕЙЛИСТ"
        case .album:
            return "АЛЬБОМ"
        case .artist:
            return "АРТИСТ"
        case .search:
            return "ПОИСК"
        case .chart:
            return "ЧАРТ"
        case .custom:
            return audioEngine.isPlaying ? "СЕЙЧАС ИГРАЕТ" : "ОЧЕРЕДЬ"
        }
    }

    private var heroTitleText: String {
        if let track = playerStore.currentTrack {
            return track.title
        }
        return "Моя волна"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    Image(systemName: isWavePlaying ? "waveform" : (isWaveContext ? "sparkle" : "music.note"))
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(isWavePlaying ? Color.flowlySpotifyGreen : playerStore.effectiveAccentColor)
                    Text(contextSourceLabel)
                        .font(AtmosphereTypography.eyebrow)
                        .tracking(1.4)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }

                Text(heroTitleText)
                    .font(AtmosphereTypography.heroTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(2)

                if let track = playerStore.currentTrack {
                    Text("\(track.artist) · \(playerStore.playbackContext.displayTitle)")
                        .font(AtmosphereTypography.body)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                } else {
                    Text("Музыка, которая подстраивается под тебя")
                        .font(AtmosphereTypography.body)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                }

                if let waveErr = playerStore.waveErrorMessage {
                    Text(waveErr)
                        .font(AtmosphereTypography.caption)
                        .foregroundStyle(AtmospherePalette.primaryAccent)
                }
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            // Primary action bar
            HStack(spacing: 10) {
                if isWaveContext {
                    Button {
                        Haptics.medium()
                        if !playerStore.authState.isRestoringOrCached {
                            showLoginSheet = true
                        } else if playerStore.playbackContext.isWave, playerStore.isWaveConfirmedActive, hasTrack {
                            playerStore.togglePlayPause()
                        } else {
                            Task { await playerStore.startWave(seed: playerStore.selectedWaveSeed) }
                        }
                    } label: {
                        HStack(spacing: 8) {
                            if playerStore.isLoadingWave {
                                ProgressView()
                                    .tint(.black)
                                    .scaleEffect(0.85)
                            } else {
                                Image(systemName: isWavePlaying ? "pause.fill" : (playerStore.waveErrorMessage != nil ? "arrow.clockwise" : "play.fill"))
                                    .font(.system(size: 13, weight: .bold))
                            }
                            Text(isWavePlaying ? "Пауза" : (playerStore.waveErrorMessage != nil ? "Повторить" : "Слушать"))
                                .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                        }
                        .foregroundStyle(.black)
                        .padding(.horizontal, 22)
                        .padding(.vertical, 11)
                        .background(AtmospherePalette.primaryText, in: Capsule())
                        .shadow(color: .black.opacity(0.35), radius: 16, y: 6)
                    }
                    .buttonStyle(.plain)
                } else {
                    // Play/Pause current collection/queue
                    Button {
                        Haptics.medium()
                        playerStore.togglePlayPause()
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: audioEngine.isPlaying ? "pause.fill" : "play.fill")
                                .font(.system(size: 13, weight: .bold))
                            Text(audioEngine.isPlaying ? "Пауза" : "Слушать")
                                .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                        }
                        .foregroundStyle(.black)
                        .padding(.horizontal, 20)
                        .padding(.vertical, 11)
                        .background(AtmospherePalette.primaryText, in: Capsule())
                        .shadow(color: .black.opacity(0.35), radius: 16, y: 6)
                    }
                    .buttonStyle(.plain)

                    // Dedicated accessible button to launch My Wave
                    Button {
                        Haptics.medium()
                        if !playerStore.authState.isRestoringOrCached {
                            showLoginSheet = true
                        } else {
                            Task { await playerStore.startWave(seed: playerStore.selectedWaveSeed) }
                        }
                    } label: {
                        HStack(spacing: 6) {
                            if playerStore.isLoadingWave {
                                ProgressView()
                                    .tint(.white)
                                    .scaleEffect(0.8)
                            } else {
                                Image(systemName: "waveform")
                                    .font(.system(size: 12, weight: .semibold))
                                    .foregroundStyle(playerStore.effectiveAccentColor)
                            }
                            Text(playerStore.waveErrorMessage != nil ? "Повторить Волну" : "Моя волна")
                                .font(AtmosphereTypography.ui(size: 13, weight: .semibold))
                        }
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 11)
                        .background(.white.opacity(0.10), in: Capsule())
                        .overlay {
                            Capsule().stroke(playerStore.effectiveAccentColor.opacity(0.45), lineWidth: 0.75)
                        }
                    }
                    .buttonStyle(.plain)

                    let orderMode = playerStore.effectivePlaybackOrderMode
                    let repeatText = playerStore.repeatMode == .one ? "Повтор 1" : (playerStore.repeatMode == .all ? "Повтор" : "Выкл")
                    Menu {
                        Section("Порядок: \(orderMode.title)") {
                            Button {
                                Haptics.light()
                                playerStore.setPlaybackOrderMode(.smartMix)
                            } label: {
                                Label(
                                    "Smart Mix",
                                    systemImage: orderMode == .smartMix ? "checkmark" : "wand.and.stars"
                                )
                            }
                            Button {
                                Haptics.light()
                                playerStore.setPlaybackOrderMode(.shuffle)
                            } label: {
                                Label(
                                    "Перемешивание",
                                    systemImage: orderMode == .shuffle ? "checkmark" : "shuffle"
                                )
                            }
                            Button {
                                Haptics.light()
                                playerStore.setPlaybackOrderMode(.original)
                            } label: {
                                Label(
                                    "По порядку",
                                    systemImage: orderMode == .original ? "checkmark" : "list.number"
                                )
                            }
                        }

                        Section {
                            Button {
                                Haptics.light()
                                playerStore.cycleRepeatMode()
                            } label: {
                                Label(
                                    "Повтор: \(repeatText)",
                                    systemImage: playerStore.repeatMode == .one ? "repeat.1" : "repeat"
                                )
                            }

                            Button {
                                Haptics.light()
                                openCurrentSource()
                            } label: {
                                Label("К источнику", systemImage: "arrow.up.right")
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(
                                (orderMode != .original || playerStore.repeatMode != .off)
                                    ? playerStore.effectiveAccentColor
                                    : AtmospherePalette.primaryText
                            )
                            .frame(width: 38, height: 38)
                            .flowlyGlass(in: Circle(), interactive: true)
                            .overlay {
                                Circle().stroke(
                                    (orderMode != .original || playerStore.repeatMode != .off)
                                        ? playerStore.effectiveAccentColor.opacity(0.45)
                                        : AtmospherePalette.subtleBorder,
                                    lineWidth: 0.6
                                )
                            }
                            .contentShape(Circle())
                    }
                    .accessibilityLabel("Управление очередью")
                }

                Spacer()
            }
            .padding(.horizontal, AtmosphereSpacing.pageMargin)

            // Secondary row: Moods for Wave only (collections use the Hero context menu)
            if isWaveContext {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(moods, id: \.title) { mood in
                            let selected = playerStore.selectedWaveSeed == mood.seed
                            Button {
                                Haptics.light()
                                if !playerStore.authState.isRestoringOrCached {
                                    showLoginSheet = true
                                } else {
                                    Task { await playerStore.startWave(seed: mood.seed) }
                                }
                            } label: {
                                Label(mood.title, systemImage: mood.icon)
                                    .font(AtmosphereTypography.pill)
                                    .padding(.horizontal, 13)
                                    .padding(.vertical, 8)
                                    .background {
                                        if selected {
                                            Capsule()
                                                .fill(playerStore.effectiveAccentColor.opacity(0.32))
                                        } else {
                                            Capsule()
                                                .fill(.white.opacity(0.08))
                                        }
                                    }
                                    .overlay {
                                        Capsule()
                                            .stroke(
                                                selected ? playerStore.effectiveAccentColor.opacity(0.75) : .white.opacity(0.16),
                                                lineWidth: 0.75
                                            )
                                    }
                                    .foregroundStyle(selected ? AtmospherePalette.primaryText : AtmospherePalette.primaryText.opacity(0.84))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                }
            }
        }
        .padding(.vertical, 4)
    }

    private func openCurrentSource() {
        switch playerStore.playbackContext {
        case .likedTracks:
            onOpenLiked()
        case .artist(let name):
            onOpenArtist(name)
        case .playlist, .album, .custom:
            onOpenLibrary()
        case .search, .chart, .wave:
            onOpenLibrary()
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
            .flowlySurface(in: RoundedRectangle(cornerRadius: 12, style: .continuous))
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
            .flowlySurface(in: RoundedRectangle(cornerRadius: 12, style: .continuous))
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
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "Топ чарта")
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 14) {
                    ForEach(Array(tracks.enumerated()), id: \.element.id) { index, track in
                        let primaryArtist = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
                        let isLiked = playerStore.isLiked(track.id)

                        Button {
                            Task { await playerStore.playTrack(track, queueContext: tracks, contextName: PlayerStore.PlaybackContext.chart.displayTitle) }
                        } label: {
                            ZStack(alignment: .bottomLeading) {
                                CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 164, height: 204)) {
                                    FlowlyTokens.surfaceLow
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
                                        .flowlySurface(in: Capsule())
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
    var title: String = "Твои артисты"
    let artists: [(name: String, artworkUrl: String)]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: title)
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 16) {
                    ForEach(artists, id: \.name) { artist in
                        NavigationLink {
                            ArtistDetailView(artistName: artist.name)
                        } label: {
                            VStack(spacing: 8) {
                                CachedAsyncImage(url: URL(string: artist.artworkUrl), targetSize: CGSize(width: 78, height: 78)) {
                                    FlowlyTokens.surfaceLow
                                        .overlay { Image(systemName: "person.fill").foregroundStyle(.secondary) }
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
                            .flowlySurface(in: Circle())
                            .overlay { Circle().stroke(.white.opacity(0.16), lineWidth: 0.6) }
                    }

                    Button {
                        Haptics.light()
                        Task { await playerStore.playShuffled(tracks: queueContext, contextName: "Любимые треки") }
                    } label: {
                        Image(systemName: "shuffle")
                            .font(.caption.bold())
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .flowlySurface(in: Circle())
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
                                CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 148, height: 148)) {
                                    FlowlyTokens.surfaceLow
                                        .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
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
    let playerNamespace: Namespace.ID
    var isNativeBottomAccessory: Bool = false

    var body: some View {
        let content = VStack(spacing: 0) {
            HStack(spacing: 10) {
                Group {
                    if let artwork = playerStore.currentArtwork {
                        Image(uiImage: artwork)
                            .resizable()
                            .scaledToFill()
                    } else if let artUrl = playerStore.currentTrack?.artworkUrl, let url = URL(string: artUrl) {
                        CachedAsyncImage(url: url, targetSize: CGSize(width: 36, height: 36)) {
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(.white.opacity(0.08))
                                .overlay {
                                    Image(systemName: "music.note")
                                        .font(.caption2)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                        }
                    } else {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(.white.opacity(0.08))
                            .overlay {
                                Image(systemName: "music.note")
                                    .font(.caption2)
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                            }
                    }
                }
                .frame(width: 36, height: 36)
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

                Group {
                    if let track = playerStore.currentTrack {
                        Text("\(track.title) · ")
                            .font(AtmosphereTypography.ui(size: 13.5, weight: .semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                        + Text(track.artist)
                            .font(AtmosphereTypography.ui(size: 13.5, weight: .regular))
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    } else {
                        Text("Flowly · ")
                            .font(AtmosphereTypography.ui(size: 13.5, weight: .semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                        + Text("Яндекс Музыка")
                            .font(AtmosphereTypography.ui(size: 13.5, weight: .regular))
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                }
                .lineLimit(1)

                Spacer(minLength: 4)

                Button {
                    Haptics.light()
                    showConnectSheet = true
                } label: {
                    Image(systemName: "headphones")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(
                            connectService.connectedDeviceName != nil || playerStore.eqEnabled
                                ? playerStore.effectiveAccentColor
                                : AtmospherePalette.primaryText.opacity(0.75)
                        )
                        .frame(width: 32, height: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if playerStore.currentTrack != nil {
                    Button {
                        Task { await playerStore.toggleLikeCurrent() }
                    } label: {
                        Image(systemName: playerStore.isCurrentLiked ? "heart.fill" : "heart")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(playerStore.isCurrentLiked ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText.opacity(0.75))
                            .frame(width: 32, height: 32)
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
                            .scaleEffect(0.8)
                            .frame(width: 32, height: 32)
                    } else {
                        Image(systemName: audioEngine.isPlaying ? "pause.fill" : "play.fill")
                            .font(.system(size: 16, weight: .bold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .frame(width: 32, height: 32)
                            .contentShape(Rectangle())
                    }
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 11)
            .padding(.vertical, 7)

            if playerStore.miniPlayerProgressBar {
                MiniPlayerProgressTrack(accent: playerStore.effectiveAccentColor)
            }
        }

        Group {
            if isNativeBottomAccessory {
                content
            } else {
                content
                    .flowlyGlass(in: RoundedRectangle(cornerRadius: 20, style: .continuous), interactive: false)
                    .shadow(color: .black.opacity(0.32), radius: 10, y: 4)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            Haptics.light()
            withAnimation(.spring(response: 0.38, dampingFraction: 0.88)) {
                showFullPlayer = true
            }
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
    @Environment(AudioEngineManager.self) private var audioEngine
    let accent: Color

    var body: some View {
        let progress = audioEngine.progress
        let ratio = progress.durationSec > 0
            ? min(max(progress.currentTimeSec / progress.durationSec, 0), 1)
            : 0

        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(.white.opacity(0.12))
                Capsule()
                    .fill(accent.opacity(0.9))
                    .frame(width: geo.size.width * ratio)
            }
        }
        .frame(height: 2)
        .padding(.horizontal, 14)
        .padding(.bottom, 2)
    }
}

struct YandexLoginSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var tokenInput = ""
    @State private var showManualToken = false
    @State private var copiedCode = false

    var body: some View {
        NavigationStack {
            ZStack {
                AtmospherePalette.oledBlack.ignoresSafeArea()

                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 24) {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("ПОДКЛЮЧЕНИЕ СЕРВИСА")
                                .font(AtmosphereTypography.eyebrow)
                                .tracking(1.4)
                                .foregroundStyle(playerStore.brandAccentColor)

                            Text("Яндекс Музыка")
                                .font(AtmosphereTypography.pageTitle)
                                .foregroundStyle(AtmospherePalette.primaryText)

                            Text("Подтвердите вход по коду устройства на странице ya.ru/device. Токен сохраняется локально в Keychain.")
                                .font(AtmosphereTypography.body)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }

                        if playerStore.isAuthorized {
                            HStack(spacing: 12) {
                                Image(systemName: "checkmark.circle.fill")
                                    .font(.title2)
                                    .foregroundStyle(Color.flowlySpotifyGreen)
                                Text("Подключено: \(playerStore.accountName ?? "Аккаунт ЯМ")")
                                    .font(AtmosphereTypography.bodyMedium)
                                    .foregroundStyle(AtmospherePalette.primaryText)
                            }
                            .padding(.vertical, 8)
                        } else if let auth = playerStore.deviceAuth {
                            VStack(alignment: .leading, spacing: 16) {
                                Text("КОД АВТОРИЗАЦИИ")
                                    .font(AtmosphereTypography.eyebrow)
                                    .tracking(1.2)
                                    .foregroundStyle(AtmospherePalette.secondaryText)

                                HStack {
                                    Text(auth.userCode)
                                        .font(.system(size: 36, weight: .bold, design: .monospaced))
                                        .tracking(3)
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                        .textSelection(.enabled)

                                    Spacer()

                                    Button {
                                        Haptics.light()
                                        UIPasteboard.general.string = auth.userCode
                                        copiedCode = true
                                    } label: {
                                        Image(systemName: copiedCode ? "checkmark" : "doc.on.doc")
                                            .font(.system(size: 15, weight: .semibold))
                                            .foregroundStyle(copiedCode ? Color.flowlySpotifyGreen : AtmospherePalette.primaryText)
                                            .frame(width: 40, height: 40)
                                            .background(.white.opacity(0.08), in: Circle())
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel("Скопировать код")
                                }
                                .padding(.vertical, 6)

                                Button {
                                    Haptics.medium()
                                    UIPasteboard.general.string = auth.userCode
                                    copiedCode = true
                                    if let url = URL(string: auth.verificationUrl) {
                                        openURL(url)
                                    }
                                } label: {
                                    Label("Скопировать и открыть ya.ru/device", systemImage: "safari")
                                        .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                                        .foregroundStyle(.black)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 14)
                                        .background(AtmospherePalette.primaryText, in: Capsule())
                                }
                                .buttonStyle(.plain)

                                if playerStore.isPollingAuth {
                                    HStack(spacing: 10) {
                                        ProgressView()
                                            .tint(playerStore.effectiveAccentColor)
                                        Text("Ожидаем подтверждения входа…")
                                            .font(AtmosphereTypography.metadata)
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                    }
                                }
                            }
                        } else {
                            Button {
                                Haptics.medium()
                                Task { await playerStore.startDeviceAuth() }
                            } label: {
                                Text("Получить код для входа")
                                    .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                                    .foregroundStyle(.white)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 14)
                                    .background(playerStore.brandAccentColor, in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }

                        Divider().overlay(.white.opacity(0.08))

                        // Secondary manual OAuth token option
                        VStack(alignment: .leading, spacing: 12) {
                            Button {
                                withAnimation(AtmosphereMotion.snappy) {
                                    showManualToken.toggle()
                                }
                            } label: {
                                HStack {
                                    Text("Ввести OAuth-токен вручную")
                                        .font(AtmosphereTypography.bodyMedium)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                    Spacer()
                                    Image(systemName: showManualToken ? "chevron.up" : "chevron.down")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(AtmospherePalette.mutedText)
                                }
                            }
                            .buttonStyle(.plain)

                            if showManualToken {
                                SecureField("", text: $tokenInput, prompt: Text("OAuth-токен").foregroundStyle(AtmospherePalette.mutedText))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .padding(.horizontal, 14)
                                    .padding(.vertical, 12)
                                    .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
                                    .overlay {
                                        RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                                            .stroke(.white.opacity(0.12), lineWidth: 0.5)
                                    }

                                Button {
                                    Haptics.medium()
                                    Task {
                                        await playerStore.verifyAndSignIn(
                                            token: tokenInput.trimmingCharacters(in: .whitespacesAndNewlines)
                                        )
                                        if playerStore.isAuthorized {
                                            dismiss()
                                        }
                                    }
                                } label: {
                                    Text("Войти по токену")
                                        .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                                        .foregroundStyle(.black)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 12)
                                        .background(AtmospherePalette.primaryText, in: Capsule())
                                }
                                .disabled(tokenInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                                .opacity(tokenInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.45 : 1.0)
                            }
                        }

                        if let err = playerStore.errorMessage {
                            Text(err)
                                .font(AtmosphereTypography.caption)
                                .foregroundStyle(playerStore.brandAccentColor)
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.top, 12)
                    .padding(.bottom, 32)
                }
                .scrollDismissesKeyboard(.interactively)
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Закрыть") {
                        playerStore.cancelDeviceAuth()
                        dismiss()
                    }
                    .foregroundStyle(AtmospherePalette.secondaryText)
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
        .preferredColorScheme(.dark)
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
            .scrollContentBackground(.hidden)
            .background(AtmospherePalette.oledBlack.ignoresSafeArea())
            .navigationTitle("Устройства")
            .navigationBarTitleDisplayMode(.inline)
        }
        .preferredColorScheme(.dark)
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
