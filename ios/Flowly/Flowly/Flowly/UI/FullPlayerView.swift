import SwiftUI

private struct FlowlyVisualStyleKey: EnvironmentKey {
    static let defaultValue: EffectiveVisualStyle = .glass
}

extension EnvironmentValues {
    var flowlyVisualStyle: EffectiveVisualStyle {
        get { self[FlowlyVisualStyleKey.self] }
        set { self[FlowlyVisualStyleKey.self] = newValue }
    }
}

private struct FlowlyGlassModifier<S: Shape>: ViewModifier {
    @Environment(\.flowlyVisualStyle) private var visualStyle
    let shape: S
    let interactive: Bool

    func body(content: Content) -> some View {
        if visualStyle == .classic {
            content
                .background(AtmospherePalette.surface.opacity(0.94), in: shape)
                .overlay {
                    shape.stroke(Color.white.opacity(0.09), lineWidth: 0.5)
                }
        } else if #available(iOS 26.0, *) {
            if interactive {
                content.glassEffect(.regular.interactive(), in: shape)
            } else {
                content.glassEffect(.regular, in: shape)
            }
        } else {
            content.background(.ultraThinMaterial, in: shape)
        }
    }
}

private struct FlowlyGlassContainerModifier: ViewModifier {
    @Environment(\.flowlyVisualStyle) private var visualStyle
    let spacing: CGFloat

    func body(content: Content) -> some View {
        if visualStyle == .classic {
            content
        } else if #available(iOS 26.0, *) {
            GlassEffectContainer(spacing: spacing) { content }
        } else {
            content
        }
    }
}

extension View {
    func flowlyGlass<S: Shape>(in shape: S, interactive: Bool = false) -> some View {
        modifier(FlowlyGlassModifier(shape: shape, interactive: interactive))
    }

    func flowlyGlassContainer(spacing: CGFloat = 10) -> some View {
        modifier(FlowlyGlassContainerModifier(spacing: spacing))
    }

    func flowlySurface<S: Shape>(in shape: S) -> some View {
        modifier(FlowlySurfaceModifier(shape: shape))
    }

    func flowlySheetBackground() -> some View {
        modifier(FlowlySheetBackgroundModifier())
    }
}

private struct FlowlySurfaceModifier<S: Shape>: ViewModifier {
    @Environment(\.flowlyVisualStyle) private var visualStyle
    let shape: S

    func body(content: Content) -> some View {
        if visualStyle == .classic {
            content
                .background(AtmospherePalette.surface.opacity(0.94), in: shape)
        } else {
            content
                .background(.ultraThinMaterial, in: shape)
        }
    }
}

private struct FlowlySheetBackgroundModifier: ViewModifier {
    @Environment(\.flowlyVisualStyle) private var visualStyle

    func body(content: Content) -> some View {
        if visualStyle == .classic {
            content
                .presentationBackground(AtmospherePalette.oledBlack)
        } else {
            content
                .presentationBackground(.ultraThinMaterial)
        }
    }
}

struct FullPlayerView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    var playerNamespace: Namespace.ID? = nil
    var onDismiss: (() -> Void)? = nil
    var onDismissProgress: ((CGFloat) -> Void)? = nil

    @State private var showLyrics = false
    @State private var showQueueSheet = false
    @State private var showEQ = false
    @State private var showConnect = false
    @State private var coverDragX: CGFloat = 0
    @State private var showDoubleTapHeart = false
    @State private var hideChromeForVideo = false
    @State private var showSettings = false
    @State private var showArtistSheet = false
    @State private var selectedArtistToOpen: String?
    @State private var showSongDNA = false
    @State private var showUncutInfo = false
    @State private var showAutoMixLive = false
    @State private var showMoreActionsSheet = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.flowlyVisualStyle) private var visualStyle
    @State private var dismissDragY: CGFloat = 0
    @State private var gesturePhase: PlayerGesturePhase = .idle
    @State private var swipeGeneration: UInt64 = 0
    @GestureState private var isGestureActive: Bool = false
    @State private var isMotionVideoReady = false
    @State private var isAtTopOfScroll: Bool = true
    @State private var showStickyControls: Bool = false
    @State private var cachedArtistInfos: [String: FfiArtistInfo] = [:]
    @State private var cachedPersonalStats: [String: ExtendedArtistStats] = [:]
    @State private var artistInfoTask: Task<Void, Never>?
    @State private var artistInfoGen: UInt64 = 0
    @State private var extendedAppeared = false

    private enum PlayerGesturePhase: Equatable {
        case idle
        case undecided
        case horizontalDragging
        case verticalDismissing
        case committingTransition
        case returningToOrigin
    }

    private enum HorizontalSwipeDirection {
        case next
        case previous
    }

    private func resetGestureState(animated: Bool) {
        swipeGeneration &+= 1
        let shouldAnimate = animated && !reduceMotion
        gesturePhase = .returningToOrigin
        if shouldAnimate {
            withAnimation(AtmosphereMotion.snappy) {
                coverDragX = 0
                dismissDragY = 0
            }
        } else {
            coverDragX = 0
            dismissDragY = 0
        }
        gesturePhase = .idle
    }

    private func commitHorizontalTrackTransition(direction: HorizontalSwipeDirection) {
        swipeGeneration &+= 1
        let mySwipeGen = swipeGeneration
        gesturePhase = .committingTransition
        Haptics.medium()

        // Fire track change independently so visual artwork recovery NEVER waits on network/audio loading.
        Task { @MainActor in
            switch direction {
            case .next:
                await playerStore.playNext(finished: false)
            case .previous:
                await playerStore.playPrevious()
            }
        }

        PerformanceCoordinator.shared.recordEvent(
            category: "Gesture",
            message: "Horizontal swipe committed -> \(direction == .next ? "next" : "previous")"
        )

        if reduceMotion {
            coverDragX = 0
            dismissDragY = 0
            gesturePhase = .idle
            return
        }

        let targetOffset: CGFloat = (direction == .next) ? -320 : 320
        withAnimation(.easeOut(duration: 0.14)) {
            coverDragX = targetOffset
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            guard swipeGeneration == mySwipeGen else { return }
            withAnimation(AtmosphereMotion.snappy) {
                coverDragX = 0
                dismissDragY = 0
            }
            gesturePhase = .idle
        }
    }

    private func closePlayer() {
        if let onDismiss {
            onDismiss()
        } else {
            dismiss()
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            // Top Handle (always supports vertical dismiss)
            Capsule()
                .fill(.white.opacity(0.28))
                .frame(width: 38, height: 4)
                .padding(.top, 6)
                .padding(.bottom, 2)
                .opacity(hideChromeForVideo ? 0 : 1)

            // Top Bar
            HStack {
                Button {
                    Haptics.light()
                    closePlayer()
                } label: {
                    Image(systemName: "chevron.down")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .frame(width: 36, height: 36)
                        .flowlyGlass(in: Circle(), interactive: true)
                }

                Spacer()

                if !showLyrics && showStickyControls, let track = playerStore.currentTrack {
                    stickyPlaybackPill(track: track)
                        .transition(reduceMotion ? .identity : .opacity.combined(with: .move(edge: .top)))
                }

                Spacer()

                if visualStyle == .classic {
                    Button {
                        Haptics.light()
                        showMoreActionsSheet = true
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .frame(width: 36, height: 36)
                            .flowlyGlass(in: Circle(), interactive: true)
                    }
                    .buttonStyle(.plain)
                } else {
                    Menu {
                        Section {
                            if let track = playerStore.currentTrack {
                                Button {
                                    Task { await playerStore.startWave(seed: "track:\(track.id)") }
                                } label: {
                                    Label("Волна по этому треку", systemImage: "waveform")
                                }

                                Button {
                                    Task {
                                        if playerStore.isDownloadedOffline(track.id) {
                                            playerStore.removeOfflineTrack(track.id)
                                        } else {
                                            _ = await playerStore.downloadTrackOffline(track)
                                        }
                                    }
                                } label: {
                                    Label(
                                        playerStore.isDownloadedOffline(track.id) ? "Удалить из оффлайн" : "Скачать оффлайн",
                                        systemImage: playerStore.isDownloadedOffline(track.id) ? "checkmark.circle.fill" : "arrow.down.circle"
                                    )
                                }
                            }

                            let artists = splitArtists(playerStore.currentTrack?.artist ?? "")
                            if artists.count > 1 {
                                Menu {
                                    ForEach(artists, id: \.self) { artist in
                                        Button {
                                            selectedArtistToOpen = artist
                                            showArtistSheet = true
                                        } label: {
                                            Label(artist, systemImage: "person.fill")
                                        }
                                    }
                                } label: {
                                    Label("Перейти к артисту", systemImage: "person.wave.2")
                                }
                            } else {
                                Button {
                                    selectedArtistToOpen = artists.first
                                    showArtistSheet = true
                                } label: {
                                    Label("Перейти к артисту", systemImage: "person.wave.2")
                                }
                            }

                            Button {
                                showSongDNA = true
                            } label: {
                                Label("Song DNA", systemImage: "waveform.path.ecg")
                            }
                        }

                        Section {
                            Button {
                                showEQ = true
                            } label: {
                                Label("Эквалайзер и DSP", systemImage: "slider.vertical.3")
                            }

                            Button {
                                Haptics.light()
                                playerStore.videoshotsEnabled.toggle()
                            } label: {
                                Label(
                                    playerStore.videoshotsEnabled ? "Выключить видеообложки" : "Включить видеообложки",
                                    systemImage: playerStore.videoshotsEnabled ? "play.rectangle.fill" : "play.rectangle"
                                )
                            }

                            Button {
                                showSettings = true
                            } label: {
                                Label("Настройки Flowly", systemImage: "gearshape")
                            }
                        }

                        Section {
                            Button(role: .destructive) {
                                Task { await playerStore.dislikeAndSkipCurrent() }
                            } label: {
                                Label("Не нравится (пропустить)", systemImage: "hand.thumbsdown")
                            }
                            .disabled(playerStore.isProcessingDislike)
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .frame(width: 36, height: 36)
                            .flowlyGlass(in: Circle(), interactive: true)
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 10)
            .padding(.bottom, 8)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 14)
                    .onChanged { val in
                        guard !showLyrics, val.translation.height > 0 else { return }
                        dismissDragY = min(max(val.translation.height, 0), 600)
                    }
                    .onEnded { val in
                        guard !showLyrics else { return }
                        if dismissDragY > 110 || val.predictedEndTranslation.height > 190 {
                            Haptics.light()
                            closePlayer()
                        } else {
                            withAnimation(reduceMotion ? .easeOut(duration: 0.18) : .spring(response: 0.30, dampingFraction: 0.86)) {
                                dismissDragY = 0
                            }
                        }
                    }
            )
            .opacity(hideChromeForVideo ? 0 : 1)
            .allowsHitTesting(!hideChromeForVideo)

            if showLyrics {
                compactHeader
                    .padding(.horizontal, 24)
                    .padding(.bottom, 10)
                LyricsView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                GeometryReader { geo in
                    PlayerVerticalScrollView(
                        resetScrollKey: playerStore.currentTrack?.id ?? "",
                        reduceMotion: reduceMotion,
                        onStickyChanged: { sticky in
                            guard sticky != showStickyControls else { return }
                            if reduceMotion {
                                showStickyControls = sticky
                            } else {
                                withAnimation(.easeOut(duration: 0.18)) {
                                    showStickyControls = sticky
                                }
                            }
                        },
                        onDismissDrag: { dy in
                            dismissDragY = min(max(dy, 0), 600)
                        },
                        onDismissEnded: { shouldDismiss in
                            if shouldDismiss {
                                Haptics.light()
                                closePlayer()
                            } else {
                                withAnimation(reduceMotion ? .easeOut(duration: 0.18) : .spring(response: 0.30, dampingFraction: 0.86)) {
                                    dismissDragY = 0
                                }
                            }
                        }
                    ) {
                        VStack(spacing: 0) {
                            VStack(spacing: 0) {
                                Spacer(minLength: 0)

                                VStack(alignment: .leading, spacing: 0) {
                                    let showingMotionVideo = playerStore.videoshotsEnabled && playerStore.currentVideoshotURL != nil && isMotionVideoReady
                                    ZStack {
                                        if !showingMotionVideo {
                                            artworkCard
                                                .padding(.horizontal, 28)
                                                .offset(x: coverDragX)
                                                .rotationEffect(.degrees(Double(coverDragX) / 28.0))
                                                .opacity(1.0 - min(abs(Double(coverDragX)) / 360.0, 0.45))
                                                .transition(.opacity)
                                        } else {
                                            Color.clear
                                                .aspectRatio(1, contentMode: .fit)
                                                .padding(.horizontal, 28)
                                        }

                                        if showDoubleTapHeart {
                                            Image(systemName: playerStore.isCurrentLiked ? "heart.fill" : "heart.slash.fill")
                                                .font(.system(size: 72, weight: .bold))
                                                .foregroundStyle(.white)
                                                .shadow(color: .black.opacity(0.45), radius: 18)
                                                .transition(.scale(scale: 0.4).combined(with: .opacity))
                                        }
                                    }
                                    .frame(maxWidth: .infinity)
                                    .contentShape(Rectangle())
                                    .gesture(
                                        DragGesture(minimumDistance: 16)
                                            .updating($isGestureActive) { _, state, _ in
                                                state = true
                                            }
                                            .onChanged { val in
                                                guard !showLyrics, gesturePhase != .committingTransition else { return }
                                                let dx = val.translation.width
                                                let dy = val.translation.height
                                                if gesturePhase == .idle || gesturePhase == .returningToOrigin {
                                                    gesturePhase = .undecided
                                                }
                                                if gesturePhase == .undecided {
                                                    guard abs(dx) >= 12 || abs(dy) >= 12 else { return }
                                                    if abs(dx) > abs(dy) * 1.25 {
                                                        gesturePhase = .horizontalDragging
                                                    } else {
                                                        return
                                                    }
                                                }
                                                if gesturePhase == .horizontalDragging {
                                                    coverDragX = min(max(dx * 0.85, -340), 340)
                                                }
                                            }
                                            .onEnded { val in
                                                guard gesturePhase == .horizontalDragging else {
                                                    resetGestureState(animated: true)
                                                    return
                                                }
                                                let dx = val.translation.width
                                                let predDx = val.predictedEndTranslation.width
                                                if dx < -65 || predDx < -140 {
                                                    commitHorizontalTrackTransition(direction: .next)
                                                } else if dx > 65 || predDx > 140 {
                                                    commitHorizontalTrackTransition(direction: .previous)
                                                } else {
                                                    resetGestureState(animated: true)
                                                }
                                            }
                                    )
                                    .onTapGesture(count: 2) {
                                        Haptics.success()
                                        withAnimation(.spring(response: 0.28, dampingFraction: 0.65)) {
                                            showDoubleTapHeart = true
                                        }
                                        Task { await playerStore.toggleLikeCurrent() }
                                        Task {
                                            try? await Task.sleep(for: .milliseconds(750))
                                            withAnimation(.easeOut(duration: 0.25)) {
                                                showDoubleTapHeart = false
                                            }
                                        }
                                    }
                                    .onTapGesture(count: 1) {
                                        guard !showLyrics, playerStore.videoshotsEnabled, playerStore.currentVideoshotURL != nil, isMotionVideoReady else { return }
                                        Haptics.light()
                                        withAnimation(.easeInOut(duration: 0.22)) {
                                            hideChromeForVideo.toggle()
                                        }
                                    }

                                    // Compact centered Audio Quality + confirmed UNCUT row directly under artwork (12 pt)
                                    HStack(spacing: 10) {
                                        if audioEngine.hasLoadedAudio {
                                            Button {
                                                Haptics.light()
                                                showSongDNA = true
                                            } label: {
                                                HStack(spacing: 5) {
                                                    Image(systemName: "waveform")
                                                        .font(.system(size: 11, weight: .semibold))
                                                    Text(playerStore.audioIdentityCategory)
                                                        .font(AtmosphereTypography.ui(size: 12, weight: .medium))
                                                }
                                                .foregroundStyle(AtmospherePalette.secondaryText)
                                                .padding(.horizontal, 10)
                                                .padding(.vertical, 4)
                                                .contentShape(Rectangle())
                                            }
                                            .buttonStyle(.plain)
                                            .accessibilityLabel("Качество звука: \(playerStore.audioIdentityCategory)")
                                            .accessibilityHint("Открыть Song DNA")
                                        }

                                        if playerStore.uncutStatus == .confirmedUncut {
                                            Button {
                                                Haptics.light()
                                                showUncutInfo = true
                                            } label: {
                                                HStack(spacing: 4) {
                                                    Image(systemName: "checkmark.seal.fill")
                                                        .font(.system(size: 10.5, weight: .semibold))
                                                    Text("UNCUT")
                                                        .font(AtmosphereTypography.ui(size: 11.5, weight: .semibold))
                                                }
                                                .foregroundStyle(playerStore.effectiveAccentColor)
                                                .padding(.horizontal, 9)
                                                .padding(.vertical, 3.5)
                                                .background(playerStore.effectiveAccentColor.opacity(0.14), in: Capsule())
                                                .overlay {
                                                    Capsule().stroke(playerStore.effectiveAccentColor.opacity(0.32), lineWidth: 0.5)
                                                }
                                                .contentShape(Rectangle())
                                            }
                                            .buttonStyle(.plain)
                                            .accessibilityLabel("Flowly Uncut")
                                            .accessibilityHint("Открыть объяснение Flowly Uncut")
                                        }
                                    }
                                    .frame(maxWidth: .infinity)
                                    .frame(height: 24)
                                    .padding(.top, 12)
                                    .opacity(hideChromeForVideo ? 0 : 1)
                                    .allowsHitTesting(!hideChromeForVideo)

                                    trackInfoRow
                                        .padding(.horizontal, 24)
                                        .padding(.top, 16)
                                        .opacity(hideChromeForVideo ? 0 : 1)
                                        .allowsHitTesting(!hideChromeForVideo)
                                }

                                Spacer(minLength: 0)

                                PlayerScrubberSection(onTapMixCue: {
                                    Haptics.light()
                                    showAutoMixLive = true
                                })
                                    .padding(.horizontal, 24)
                                    .padding(.top, 14)
                                    .opacity(hideChromeForVideo ? 0 : 1)
                                    .allowsHitTesting(!hideChromeForVideo)

                                transportControls
                                    .padding(.horizontal, 24)
                                    .padding(.top, 16)
                                    .opacity(hideChromeForVideo ? 0 : 1)
                                    .allowsHitTesting(!hideChromeForVideo)

                                proStatusRow
                                    .padding(.horizontal, 24)
                                    .padding(.top, 14)
                                    .opacity(hideChromeForVideo ? 0 : 1)
                                    .allowsHitTesting(!hideChromeForVideo)

                                bottomActionBar
                                    .padding(.horizontal, 36)
                                    .padding(.top, 22)
                                    .padding(.bottom, 14)
                                    .opacity(hideChromeForVideo ? 0 : 1)
                                    .allowsHitTesting(!hideChromeForVideo)
                            }
                            .frame(minHeight: max(540, geo.size.height - 8))
                            .background {
                                if !showLyrics, playerStore.videoshotsEnabled, let videoURL = playerStore.currentVideoshotURL {
                                    VideoshotBackgroundView(
                                        videoURL: videoURL,
                                        isPlaying: audioEngine.isPlaying,
                                        hideScrim: hideChromeForVideo,
                                        onVideoReadyChanged: { ready in
                                            withAnimation(.easeInOut(duration: 0.35)) {
                                                isMotionVideoReady = ready
                                            }
                                        }
                                    )
                                    .mask {
                                        LinearGradient(
                                            stops: [
                                                .init(color: .black, location: 0.0),
                                                .init(color: .black, location: 0.82),
                                                .init(color: .clear, location: 1.0)
                                            ],
                                            startPoint: .top,
                                            endPoint: .bottom
                                        )
                                    }
                                    .ignoresSafeArea(edges: .top)
                                }
                            }

                            if !hideChromeForVideo, let track = playerStore.currentTrack {
                                let artistName = primaryArtistKey(for: track)
                                let artistKey = artistName.lowercased()
                                FullPlayerExtendedSection(
                                    track: track,
                                    artistName: artistName,
                                    artistInfo: cachedArtistInfos[artistKey],
                                    stats: cachedPersonalStats[artistKey],
                                    audioCategory: playerStore.audioIdentityCategory,
                                    audioFormatSummary: audioEngine.activeAudioFormatSummary,
                                    hasLoadedAudio: audioEngine.hasLoadedAudio,
                                    isConfirmedUncut: playerStore.uncutStatus == .confirmedUncut,
                                    accent: playerStore.effectiveAccentColor,
                                    onOpenProfile: {
                                        selectedArtistToOpen = artistName
                                        showArtistSheet = true
                                    },
                                    onPlayPopular: { popTrack, queue in
                                        Task {
                                            await playerStore.playTrack(
                                                popTrack,
                                                queueContext: queue,
                                                contextName: artistName
                                            )
                                        }
                                    }
                                )
                                .equatable()
                                .padding(.horizontal, 20)
                                .padding(.top, 16)
                                .padding(.bottom, max(40, geo.safeAreaInsets.bottom + 24))
                                .onAppear {
                                    extendedAppeared = true
                                    loadExtendedArtistIfNeeded(for: track)
                                }
                            }
                        }
                        .environment(audioEngine)
                        .environment(playerStore)
                        .environment(\.flowlyVisualStyle, visualStyle)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay {
            if hideChromeForVideo {
                Color.clear
                    .contentShape(Rectangle())
                    .onTapGesture {
                        Haptics.light()
                        withAnimation(.easeInOut(duration: 0.22)) {
                            hideChromeForVideo = false
                        }
                    }
            }
        }
        .onChange(of: playerStore.currentTrack?.id) { _, _ in
            hideChromeForVideo = false
            isMotionVideoReady = false
            if extendedAppeared, let t = playerStore.currentTrack {
                loadExtendedArtistIfNeeded(for: t)
            }
        }
        .onChange(of: playerStore.videoshotsEnabled) { _, enabled in
            if !enabled {
                hideChromeForVideo = false
                isMotionVideoReady = false
            }
        }
        .onChange(of: dismissDragY) { _, newY in
            onDismissProgress?(min(max(newY / 320.0, 0), 1.0))
        }
        .onChange(of: showLyrics) { _, isLyrics in
            if isLyrics { hideChromeForVideo = false }
        }
        .background {
            ZStack {
                AtmospherePalette.oledBlack

                // Unified Atmosphere Artwork Layer (calm OLED base behind Extended View)
                AtmosphereBackground(
                    mode: .cover,
                    intensity: showStickyControls ? .low : .high,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor,
                    artworkSource: playerStore.currentArtwork.map { .uiImage($0) } ?? .none,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: !showStickyControls
                )

                if showLyrics {
                    Color.black.opacity(0.36)
                }
            }
            .ignoresSafeArea()
        }
        .offset(y: max(0, dismissDragY))
        .onChange(of: isGestureActive) { _, active in
            if !active && (gesturePhase == .undecided || gesturePhase == .horizontalDragging) {
                resetGestureState(animated: true)
            }
        }
        .onChange(of: playerStore.currentTrack?.id) { _, _ in
            if gesturePhase != .committingTransition {
                resetGestureState(animated: !reduceMotion)
            }
        }
        .onChange(of: playerStore.isLoadingTrack) { _, loading in
            if !loading && gesturePhase == .idle && (coverDragX != 0 || dismissDragY != 0) {
                coverDragX = 0
                dismissDragY = 0
            }
        }
        .preferredColorScheme(.dark)
        .sheet(isPresented: $showQueueSheet) {
            TaurusQueueSheet()
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showEQ) {
            EqualizerSheet()
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showSettings) {
            SettingsView()
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showArtistSheet) {
            if let target = selectedArtistToOpen ?? splitArtists(playerStore.currentTrack?.artist ?? "").first {
                NavigationStack {
                    ArtistDetailView(artistName: target)
                }
                .flowlySheetBackground()
            }
        }
        .sheet(isPresented: $showConnect) {
            ConnectDevicesSheet()
                .presentationDetents([.medium, .large])
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showSongDNA) {
            SongDNAView()
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showUncutInfo) {
            UncutExplanationSheet(
                status: playerStore.uncutStatus,
                accent: playerStore.effectiveAccentColor
            )
            .presentationDetents([.height(290)])
            .presentationDragIndicator(.visible)
            .flowlySheetBackground()
        }
        .sheet(isPresented: $showAutoMixLive) {
            AutoMixLiveSheet()
                .presentationDetents([.height(340), .medium])
                .presentationDragIndicator(.visible)
                .flowlySheetBackground()
        }
        .sheet(isPresented: $showMoreActionsSheet) {
            FullPlayerActionsSheet(
                artists: splitArtists(playerStore.currentTrack?.artist ?? ""),
                onStartWave: {
                    if let track = playerStore.currentTrack {
                        Task { await playerStore.startWave(seed: "track:\(track.id)") }
                    }
                },
                onToggleOffline: {
                    if let track = playerStore.currentTrack {
                        Task {
                            if playerStore.isDownloadedOffline(track.id) {
                                playerStore.removeOfflineTrack(track.id)
                            } else {
                                _ = await playerStore.downloadTrackOffline(track)
                            }
                        }
                    }
                },
                onOpenArtist: { artist in
                    selectedArtistToOpen = artist
                    showArtistSheet = true
                },
                onOpenSongDNA: { showSongDNA = true },
                onOpenEQ: { showEQ = true },
                onToggleVideoshots: { playerStore.videoshotsEnabled.toggle() },
                onOpenSettings: { showSettings = true },
                onDislike: {
                    Task { await playerStore.dislikeAndSkipCurrent() }
                }
            )
            .presentationDetents([.medium])
            .presentationDragIndicator(.visible)
            .flowlySheetBackground()
        }
        .task(id: playerStore.currentTrack?.id) {
            await playerStore.loadLyricsForCurrentTrack()
        }
    }

    private var compactHeader: some View {
        HStack(spacing: 12) {
            Group {
                if let art = playerStore.currentArtwork {
                    Image(uiImage: art).resizable().scaledToFill()
                } else {
                    Color.white.opacity(0.12)
                        .overlay { Image(systemName: "music.note").foregroundStyle(.secondary) }
                }
            }
            .frame(width: 48, height: 48)
            .clipShape(RoundedRectangle(cornerRadius: 10))

            VStack(alignment: .leading, spacing: 2) {
                Text(playerStore.currentTrack?.title ?? "Нет трека")
                    .font(.headline)
                    .lineLimit(1)
                Text(playerStore.currentTrack?.artist ?? "")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer()

            HStack(spacing: 10) {
                Button {
                    Haptics.light()
                    Task { await playerStore.toggleLyricsTranslation() }
                } label: {
                    Group {
                        if playerStore.isTranslatingLyrics {
                            ProgressView().controlSize(.small).tint(.white)
                        } else {
                            Image(systemName: "globe")
                                .font(.subheadline.weight(.semibold))
                        }
                    }
                    .foregroundStyle(playerStore.showLyricsTranslation ? playerStore.effectiveAccentColor : .white)
                    .frame(width: 38, height: 38)
                    .flowlyGlass(in: Circle(), interactive: true)
                }

                Button {
                    withAnimation(.spring(response: 0.35)) { showLyrics = false }
                } label: {
                    Image(systemName: "xmark")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 38, height: 38)
                        .flowlyGlass(in: Circle(), interactive: true)
                }
            }
            .flowlyGlassContainer(spacing: 10)
        }
    }

    @ViewBuilder
    private func stickyPlaybackPill(track: FfiTrack) -> some View {
        HStack(spacing: 10) {
            Group {
                if let art = playerStore.currentArtwork {
                    Image(uiImage: art)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                } else {
                    CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 30, height: 30)) {
                        Color.white.opacity(0.08)
                    }
                }
            }
            .frame(width: 30, height: 30)
            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))

            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .font(AtmosphereTypography.ui(size: 12, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)
                Text(track.artist)
                    .font(AtmosphereTypography.ui(size: 10.5, weight: .regular))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }
            .frame(maxWidth: 130, alignment: .leading)

            Button {
                Haptics.light()
                playerStore.togglePlayPause()
            } label: {
                Image(systemName: audioEngine.isPlaying ? "pause.fill" : "play.fill")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)

            Button {
                Haptics.light()
                Task { await playerStore.playNext() }
            } label: {
                Image(systemName: "forward.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(width: 26, height: 28)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .flowlyGlass(in: Capsule(), interactive: true)
        .overlay {
            Capsule().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
        }
    }

    private func primaryArtistKey(for track: FfiTrack) -> String {
        let first = splitArtists(track.artist).first ?? track.artist
        return first.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func loadExtendedArtistIfNeeded(for track: FfiTrack) {
        let artistName = primaryArtistKey(for: track)
        let key = artistName.lowercased()
        guard !key.isEmpty else { return }

        if cachedPersonalStats[key] == nil {
            let plays = playerStore.artistPlayCounts[key] ?? 0
            let likedSnapshot = playerStore.likedTracks
            let topArtists = playerStore.historyBasedArtists(limit: 50)
            let rankIdx = topArtists.firstIndex { $0.name.caseInsensitiveCompare(artistName) == .orderedSame }
            Task.detached(priority: .utility) {
                let likedCount = likedSnapshot.filter {
                    splitArtists($0.artist).contains { $0.caseInsensitiveCompare(artistName) == .orderedSame }
                }.count
                let stats = ExtendedArtistStats(
                    playsCount: plays,
                    likedCount: likedCount,
                    topRank: rankIdx.map { $0 + 1 }
                )
                await MainActor.run {
                    cachedPersonalStats[key] = stats
                }
            }
        }

        guard cachedArtistInfos[key] == nil else { return }
        artistInfoTask?.cancel()
        artistInfoGen &+= 1
        let gen = artistInfoGen
        artistInfoTask = Task {
            let info = await playerStore.loadArtistInfo(name: artistName)
            guard !Task.isCancelled, artistInfoGen == gen, let info else { return }
            cachedArtistInfos[key] = info
        }
    }

    @ViewBuilder
    private var artworkCard: some View {
        let simplified = (PerformanceCoordinator.shared.effectiveVisualStyle == .classic || PerformanceCoordinator.shared.profile != .normal || reduceMotion)
        let isMixing = audioEngine.transitionState == .mixing
        let artDur: Double = simplified
            ? 0.22
            : (isMixing ? max(0.35, min(audioEngine.activeTransitionDurationSec, 2.5)) : 0.26)

        let baseCard = Color.clear
            .aspectRatio(1, contentMode: .fit)
            .frame(maxWidth: .infinity)
            .overlay {
                ZStack {
                    if let prev = playerStore.previousArtwork, playerStore.currentArtwork == nil || isMixing {
                        Image(uiImage: prev)
                            .resizable()
                            .scaledToFill()
                            .opacity(playerStore.currentArtwork == nil ? 0.92 : 0.0)
                    }
                    if let art = playerStore.currentArtwork {
                        Image(uiImage: art)
                            .resizable()
                            .scaledToFill()
                            .id(playerStore.currentTrack?.id ?? "art")
                            .transition(simplified ? .opacity : .opacity.combined(with: .scale(scale: 0.975)))
                    } else if playerStore.previousArtwork == nil {
                        AtmospherePalette.surface
                            .overlay {
                                Image(systemName: "music.note")
                                    .font(.system(size: 64))
                                    .foregroundStyle(AtmospherePalette.mutedText)
                            }
                    }
                }
                .animation(reduceMotion ? nil : .easeInOut(duration: artDur), value: playerStore.currentTrack?.id)
                .animation(reduceMotion ? nil : .easeInOut(duration: artDur), value: playerStore.currentArtwork != nil)
            }
            .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous)
                    .stroke(.white.opacity(0.12), lineWidth: 0.6)
            }
            .shadow(color: .black.opacity(0.45), radius: 22, y: 12)
            .background {
                // Circular gradient halo strictly smaller than frame so it never clips into a rectangle
                Circle()
                    .fill(
                        RadialGradient(
                            stops: [
                                .init(color: playerStore.effectiveAccentColor.opacity(simplified ? 0.18 : 0.28), location: 0.0),
                                .init(color: (playerStore.coverPalette.first ?? playerStore.effectiveAccentColor).opacity(simplified ? 0.08 : 0.14), location: 0.45),
                                .init(color: .clear, location: 1.0)
                            ],
                            center: .center,
                            startRadius: 20,
                            endRadius: 210
                        )
                    )
                    .frame(width: 440, height: 440)
                    .offset(y: 10)
                    .allowsHitTesting(false)
                    .animation(simplified ? nil : .easeInOut(duration: artDur), value: playerStore.effectiveAccentColor)
            }
            .scaleEffect(audioEngine.isPlaying ? 1.0 : 0.90)
            .animation(.spring(response: 0.45, dampingFraction: 0.76), value: audioEngine.isPlaying)

        baseCard
    }

    private var trackInfoRow: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(playerStore.currentTrack?.title ?? "Нет активного трека")
                    .font(AtmosphereTypography.editorialSerif(size: 25, weight: .regular, italic: false))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)
                    .minimumScaleFactor(0.76)
                    .id("title_\(playerStore.currentTrack?.id ?? "")")
                    .transition(.opacity)

                let artists = splitArtists(playerStore.currentTrack?.artist ?? "")
                if artists.count > 1 {
                    Menu {
                        ForEach(artists, id: \.self) { artist in
                            Button {
                                Haptics.light()
                                selectedArtistToOpen = artist
                                showArtistSheet = true
                            } label: {
                                Label(artist, systemImage: "person.fill")
                            }
                        }
                    } label: {
                        Text(playerStore.currentTrack?.artist ?? "Яндекс Музыка")
                            .font(AtmosphereTypography.ui(size: 16, weight: .regular))
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)
                    }
                } else {
                    Button {
                        if let only = artists.first {
                            Haptics.light()
                            selectedArtistToOpen = only
                            showArtistSheet = true
                        }
                    } label: {
                        Text(playerStore.currentTrack?.artist ?? "Яндекс Музыка")
                            .font(AtmosphereTypography.ui(size: 16, weight: .regular))
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)
                    }
                    .buttonStyle(.plain)
                }
            }
            Spacer()

            if playerStore.playbackContext.isWave {
                Button {
                    Haptics.light()
                    Task { await playerStore.dislikeAndSkipCurrent() }
                } label: {
                    Image(systemName: "hand.thumbsdown")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(AtmospherePalette.primaryText.opacity(playerStore.isProcessingDislike ? 0.35 : 0.78))
                        .frame(width: 38, height: 38)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(playerStore.isProcessingDislike)
                .accessibilityLabel("Не нравится")
            }

            Button {
                Haptics.light()
                Task { await playerStore.toggleLikeCurrent() }
            } label: {
                Image(systemName: playerStore.isCurrentLiked ? "heart.fill" : "heart")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(playerStore.isCurrentLiked ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText.opacity(0.85))
                    .frame(width: 38, height: 38)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    private var transportControls: some View {
        let isWave = playerStore.playbackContext.isWave
        let orderMode = playerStore.effectivePlaybackOrderMode
        let modeTint: Color = isWave
            ? .white.opacity(0.22)
            : (orderMode == .original ? .white.opacity(0.55) : playerStore.effectiveAccentColor)

        return HStack(spacing: 24) {
            Menu {
                ForEach(PlaybackOrderMode.allCases) { mode in
                    Button {
                        Haptics.light()
                        if reduceMotion {
                            playerStore.setPlaybackOrderMode(mode)
                        } else {
                            withAnimation(.easeInOut(duration: 0.2)) {
                                playerStore.setPlaybackOrderMode(mode)
                            }
                        }
                    } label: {
                        Label(
                            mode.title,
                            systemImage: orderMode == mode ? "checkmark" : (mode == .smartMix ? "wand.and.stars" : "shuffle")
                        )
                    }
                }
            } label: {
                ZStack {
                    Image(systemName: "shuffle")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(modeTint)

                    if orderMode == .smartMix && !isWave {
                        Image(systemName: "sparkles")
                            .font(.system(size: 9, weight: .bold))
                            .foregroundStyle(playerStore.effectiveAccentColor)
                            .offset(x: 11, y: -9)
                    }
                }
                .frame(width: 40, height: 40)
                .overlay(alignment: .bottom) {
                    if orderMode == .smartMix && !isWave {
                        Text("Smart Mix")
                            .font(.system(size: 8.5, weight: .semibold))
                            .foregroundStyle(playerStore.effectiveAccentColor)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .offset(y: 7)
                    }
                }
            } primaryAction: {
                Haptics.light()
                if reduceMotion {
                    playerStore.cyclePlaybackOrderMode()
                } else {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        playerStore.cyclePlaybackOrderMode()
                    }
                }
            }
            .disabled(isWave)
            .accessibilityLabel("Режим очереди: \(orderMode.title)")
            .accessibilityHint("Нажмите для переключения режима или удерживайте для выбора")

            Button {
                Haptics.light()
                Task { await playerStore.playPrevious() }
            } label: {
                Image(systemName: "backward.fill")
                    .font(.system(size: 26, weight: .medium))
                    .foregroundStyle(.white.opacity(0.92))
                    .frame(width: 46, height: 46)
            }

            Button {
                Haptics.medium()
                playerStore.togglePlayPause()
            } label: {
                ZStack {
                    Circle()
                        .fill(.white)
                        .frame(width: 64, height: 64)
                        .shadow(color: .black.opacity(0.28), radius: 12, y: 5)
                    if playerStore.isLoadingTrack {
                        ProgressView()
                            .tint(.black)
                    } else {
                        Image(systemName: audioEngine.isPlaying ? "pause.fill" : "play.fill")
                            .font(.system(size: 26, weight: .bold))
                            .foregroundStyle(.black)
                            .offset(x: audioEngine.isPlaying ? 0 : 2)
                            .contentTransition(.symbolEffect(.replace))
                    }
                }
            }

            Button {
                Haptics.light()
                Task { await playerStore.playNext(finished: false) }
            } label: {
                Image(systemName: "forward.fill")
                    .font(.system(size: 26, weight: .medium))
                    .foregroundStyle(.white.opacity(0.92))
                    .frame(width: 46, height: 46)
            }

            Button {
                Haptics.light()
                playerStore.cycleRepeatMode()
            } label: {
                let isWaveRepeatActive = playerStore.playbackContext.isWave
                    ? (playerStore.repeatMode == .one)
                    : (playerStore.repeatMode != .off)
                Image(systemName: playerStore.repeatMode == .one ? "repeat.1" : "repeat")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(isWaveRepeatActive ? playerStore.effectiveAccentColor : .white.opacity(0.55))
                    .frame(width: 40, height: 40)
            }
            .accessibilityLabel("Повтор")
        }
    }

    @ViewBuilder
    private var proStatusRow: some View {
        let hasAnyBadge = audioEngine.isCrossfading || playerStore.eqEnabled || playerStore.isCurrentAiTrack
        HStack(spacing: 8) {
            if audioEngine.isCrossfading {
                ProPill(icon: "waveform.path.ecg", text: "AutoMix", tint: playerStore.effectiveAccentColor)
                    .transition(.opacity)
            }

            if playerStore.eqEnabled {
                Button {
                    showEQ = true
                } label: {
                    ProPill(icon: "headphones", text: playerStore.activeEqPresetName)
                }
                .buttonStyle(.plain)
            }

            if playerStore.isCurrentAiTrack {
                ProPill(icon: "sparkles", text: "AI", tint: .orange)
            }
        }
        .frame(height: 22)
        .opacity(hasAnyBadge ? 1 : 0)
        .allowsHitTesting(hasAnyBadge)
        .animation(.easeInOut(duration: 0.2), value: audioEngine.isCrossfading)
    }

    private var bottomActionBar: some View {
        HStack {
            Button {
                Haptics.light()
                withAnimation(.spring(response: 0.35)) {
                    showLyrics.toggle()
                }
            } label: {
                Image(systemName: showLyrics ? "quote.bubble.fill" : "quote.bubble")
                    .font(.title3)
                    .foregroundStyle(showLyrics ? playerStore.effectiveAccentColor : .white.opacity(0.8))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }

            Spacer()

            Button {
                Haptics.light()
                showConnect = true
            } label: {
                Image(systemName: "hifispeaker.2")
                    .font(.title3)
                    .foregroundStyle(.white.opacity(0.8))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }

            Spacer()

            Button {
                Haptics.light()
                showQueueSheet = true
            } label: {
                Image(systemName: "list.bullet")
                    .font(.title3)
                    .foregroundStyle(.white.opacity(0.8))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
        }
    }
}

private struct PlayerScrubberSection: View {
    var onTapMixCue: (() -> Void)? = nil
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.flowlyVisualStyle) private var visualStyle
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var isDraggingScrubber = false
    @State private var scrubPosition: Double = 0
    @State private var showTotalDuration = false

    private var barHeight: CGFloat {
        isDraggingScrubber ? 13 : 7.5
    }

    var body: some View {
        let progress = audioEngine.progress
        let duration = max(progress.durationSec, 1)
        let displayed = isDraggingScrubber ? scrubPosition : progress.currentTimeSec
        let ratio = min(max(displayed / duration, 0), 1)
        let accent = playerStore.effectiveAccentColor

        VStack(spacing: 2) {
            GeometryReader { geo in
                let width = max(geo.size.width, 1)
                let fillWidth = max(0, width * ratio)

                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(Color.white.opacity(visualStyle == .classic ? 0.16 : 0.20))
                        .frame(height: barHeight)

                    Group {
                        if visualStyle == .classic {
                            Capsule()
                                .fill(accent)
                        } else {
                            Capsule()
                                .fill(
                                    LinearGradient(
                                        colors: [accent.opacity(0.88), accent],
                                        startPoint: .leading,
                                        endPoint: .trailing
                                    )
                                )
                        }
                    }
                    .frame(width: fillWidth, height: barHeight)

                    if let cue = playerStore.activeTransitionCue, duration > 10, cue.outStartSourceSec < duration {
                        let startRatio = min(max(cue.outStartSourceSec / duration, 0), 1)
                        let endRatio = min(max((cue.outStartSourceSec + cue.durationSec) / duration, startRatio), 1)
                        let zoneWidth = max(2, width * (endRatio - startRatio))
                        RoundedRectangle(cornerRadius: barHeight / 2, style: .continuous)
                            .fill(accent.opacity(0.30))
                            .frame(width: zoneWidth, height: barHeight)
                            .offset(x: width * startRatio)

                        Capsule()
                            .fill(Color.white.opacity(0.90))
                            .frame(width: 2.2, height: barHeight + 2)
                            .offset(x: max(0, min(width - 2.2, width * startRatio - 1.1)))
                    }
                }
                .clipShape(Capsule())
                .frame(height: barHeight)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { val in
                            if !isDraggingScrubber {
                                Haptics.light()
                                isDraggingScrubber = true
                            }
                            let clamped = min(max(val.location.x / width, 0), 1)
                            scrubPosition = clamped * duration
                        }
                        .onEnded { _ in
                            let target = scrubPosition
                            isDraggingScrubber = false
                            playerStore.seek(to: target)
                        }
                )
                .animation(reduceMotion ? nil : .spring(response: 0.26, dampingFraction: 0.78), value: isDraggingScrubber)
            }
            .frame(height: 44)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Позиция воспроизведения")
            .accessibilityValue("\(formatTime(displayed)) из \(formatTime(duration))")
            .accessibilityAdjustableAction { direction in
                let step = max(5.0, min(15.0, duration * 0.05))
                switch direction {
                case .increment:
                    playerStore.seek(to: min(duration, progress.currentTimeSec + step))
                case .decrement:
                    playerStore.seek(to: max(0, progress.currentTimeSec - step))
                @unknown default:
                    break
                }
            }

            HStack {
                Text(formatTime(displayed))
                    .foregroundStyle(isDraggingScrubber ? accent : Color.white.opacity(0.65))
                    .fontWeight(isDraggingScrubber ? .semibold : .regular)
                Spacer()
                if let cue = playerStore.activeTransitionCue, duration > 10 {
                    let toCue = cue.outStartSourceSec - displayed
                    if audioEngine.transitionState == .mixing || (toCue <= 0 && displayed <= cue.outStartSourceSec + cue.durationSec) {
                        Button {
                            onTapMixCue?()
                        } label: {
                            Text("MIXING")
                                .font(.system(size: 10, weight: .bold))
                                .foregroundStyle(accent)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(accent.opacity(0.16), in: Capsule())
                        }
                        .buttonStyle(.plain)
                    } else if toCue > 0 && toCue <= 45 {
                        Button {
                            onTapMixCue?()
                        } label: {
                            Text("MIX −\(Int(ceil(toCue)))s")
                                .font(.system(size: 10, weight: .semibold).monospacedDigit())
                                .foregroundStyle(accent.opacity(0.95))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1.5)
                                .background(accent.opacity(0.12), in: Capsule())
                        }
                        .buttonStyle(.plain)
                    } else {
                        Button {
                            onTapMixCue?()
                        } label: {
                            Text(cue.strategy)
                                .font(.system(size: 10, weight: .medium))
                                .foregroundStyle(Color.white.opacity(0.55))
                        }
                        .buttonStyle(.plain)
                    }
                }
                Spacer()
                Text(showTotalDuration ? formatTime(duration) : "-\(formatTime(max(duration - displayed, 0)))")
                    .foregroundStyle(Color.white.opacity(0.65))
                    .onTapGesture {
                        Haptics.light()
                        showTotalDuration.toggle()
                    }
            }
            .font(.caption2.monospacedDigit())
        }
    }

    private func formatTime(_ sec: Double) -> String {
        let total = max(Int(sec.rounded()), 0)
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

private func splitArtists(_ raw: String) -> [String] {
    let separators = [", ", " & ", " feat. ", " ft. ", " x ", " × "]
    var parts = [raw]
    for sep in separators {
        parts = parts.flatMap { $0.components(separatedBy: sep) }
    }
    return parts
        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        .filter { !$0.isEmpty }
}

// MARK: - Taurus Queue Sheet (1-in-1)

private struct TaurusQueueSheet: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @State private var isEditing = false
    @State private var showTimerMenu = false

    var body: some View {
        VStack(spacing: 0) {
            // Header
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Очередь")
                        .font(AtmosphereTypography.editorialSerif(size: 26, weight: .regular, italic: false))
                        .foregroundStyle(AtmospherePalette.primaryText)

                    Text("Играет «\(playerStore.currentContextName)»")
                        .font(AtmosphereTypography.metadata)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                        .truncationMode(.tail)

                    Label(audioEngine.currentOutputDeviceName, systemImage: audioEngine.currentOutputDeviceIcon)
                        .font(AtmosphereTypography.caption)
                        .foregroundStyle(playerStore.effectiveAccentColor)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                HStack(spacing: 8) {
                    if !isEditing && !playerStore.playbackContext.isWave {
                        Button {
                            Haptics.light()
                            Task { await playerStore.regenerateSmartQueue() }
                        } label: {
                            Group {
                                if playerStore.isGeneratingSmartQueue {
                                    ProgressView()
                                        .controlSize(.small)
                                        .tint(.white)
                                } else {
                                    Image(systemName: "sparkles")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(playerStore.playbackOrderMode == .smartMix ? playerStore.effectiveAccentColor : .white.opacity(0.85))
                                }
                            }
                            .frame(width: 34, height: 34)
                            .background(.white.opacity(0.1), in: Circle())
                        }
                        .disabled(playerStore.isGeneratingSmartQueue)
                        .accessibilityLabel("Сгенерировать Smart Queue")
                    }

                    if !isEditing && playerStore.queue.count > 1 {
                        Button {
                            Haptics.light()
                            withAnimation { playerStore.clearQueue() }
                        } label: {
                            Image(systemName: "trash")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white.opacity(0.85))
                                .frame(width: 34, height: 34)
                                .background(.white.opacity(0.1), in: Circle())
                        }
                        .accessibilityLabel("Очистить очередь")
                    }

                    Button {
                        withAnimation { isEditing.toggle() }
                    } label: {
                        Text(isEditing ? "Готово" : "Изменить")
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .foregroundStyle(.white)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 7)
                            .flowlySurface(in: Capsule())
                    }
                    .accessibilityLabel(isEditing ? "Завершить редактирование" : "Изменить очередь")
                }
                .layoutPriority(1)
            }
            .padding(.horizontal, 20)
            .padding(.top, 20)
            .padding(.bottom, 12)

            // Queue List
            List {
                ForEach(Array(playerStore.queue.enumerated()), id: \.element.id) { index, track in
                    let isCurrent = (track.id == playerStore.currentTrack?.id)
                    HStack(spacing: 12) {
                        CachedAsyncImage(url: URL(string: track.artworkUrl), targetSize: CGSize(width: 44, height: 44)) {
                            Color.white.opacity(0.1)
                        }
                        .frame(width: 44, height: 44)
                        .clipShape(RoundedRectangle(cornerRadius: 6))

                        VStack(alignment: .leading, spacing: 2) {
                            Text(track.title)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(isCurrent ? playerStore.effectiveAccentColor : .white)
                                .lineLimit(1)
                            Text(track.artist)
                                .font(.caption)
                                .foregroundStyle(.white.opacity(0.65))
                                .lineLimit(1)
                        }

                        Spacer()

                        if isCurrent {
                            Button {
                                playerStore.togglePlayPause()
                            } label: {
                                Image(systemName: audioEngine.isPlaying ? "pause.circle.fill" : "play.circle.fill")
                                    .font(.title)
                                    .foregroundStyle(.white)
                            }
                            .buttonStyle(.plain)
                        } else if !isEditing {
                            Menu {
                                Button {
                                    Task {
                                        await playerStore.playTrack(
                                            track,
                                            queueContext: playerStore.queue,
                                            contextName: playerStore.currentContextName
                                        )
                                    }
                                } label: {
                                    Label("Играть сейчас", systemImage: "play.fill")
                                }
                                Button(role: .destructive) {
                                    withAnimation {
                                        playerStore.removeFromQueue(at: IndexSet(integer: index))
                                    }
                                } label: {
                                    Label("Удалить из очереди", systemImage: "trash")
                                }
                            } label: {
                                Image(systemName: "ellipsis")
                                    .font(.subheadline)
                                    .foregroundStyle(.white.opacity(0.55))
                                    .frame(width: 30, height: 30)
                                    .contentShape(Rectangle())
                            }
                        }
                    }
                    .contentShape(Rectangle())
                    .onTapGesture {
                        guard !isEditing else { return }
                        Task {
                            await playerStore.playTrack(
                                track,
                                queueContext: playerStore.queue,
                                contextName: playerStore.currentContextName
                            )
                        }
                    }
                    .listRowInsets(EdgeInsets(top: 4, leading: 18, bottom: 4, trailing: 18))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
                .onMove { src, dst in
                    playerStore.moveQueue(from: src, to: dst)
                }
                .onDelete { offsets in
                    playerStore.removeFromQueue(at: offsets)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .environment(\.defaultMinListRowHeight, 52)
            .clipped()
            .environment(\.editMode, .constant(isEditing ? .active : .inactive))

            // Bottom 3 Action Tiles (Порядок/Shuffle/Smart Mix, Повторять, Таймер)
            let orderMode = playerStore.effectivePlaybackOrderMode
            let isWave = playerStore.playbackContext.isWave
            HStack(spacing: 10) {
                Menu {
                    ForEach(PlaybackOrderMode.allCases) { mode in
                        Button {
                            Haptics.light()
                            playerStore.setPlaybackOrderMode(mode)
                        } label: {
                            Label(
                                mode.title,
                                systemImage: orderMode == mode ? "checkmark" : (mode == .smartMix ? "wand.and.stars" : "shuffle")
                            )
                        }
                    }
                } label: {
                    VStack(spacing: 6) {
                        Image(systemName: orderMode == .smartMix ? "wand.and.stars" : "shuffle")
                            .font(.title3)
                        Text(orderMode.title)
                            .font(.caption.weight(.medium))
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                    }
                    .foregroundStyle(isWave ? .white.opacity(0.35) : (orderMode != .original ? playerStore.effectiveAccentColor : .white))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                    .background(
                        orderMode != .original && !isWave
                            ? playerStore.effectiveAccentColor.opacity(0.18)
                            : Color.white.opacity(0.08),
                        in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                    )
                } primaryAction: {
                    Haptics.light()
                    playerStore.cyclePlaybackOrderMode()
                }
                .disabled(isWave)
                .accessibilityLabel("Режим очереди: \(orderMode.title)")

                QueueActionTile(
                    icon: playerStore.repeatMode == .one ? "repeat.1" : "repeat",
                    title: playerStore.repeatMode == .one ? "Один трек" : (playerStore.repeatMode == .all ? "Повтор" : "Повторять"),
                    isActive: playerStore.repeatMode != .off,
                    accent: playerStore.effectiveAccentColor
                ) {
                    playerStore.cycleRepeatMode()
                }

                Menu {
                    Button("15 минут") { playerStore.setSleepTimer(minutes: 15) }
                    Button("30 минут") { playerStore.setSleepTimer(minutes: 30) }
                    Button("45 минут") { playerStore.setSleepTimer(minutes: 45) }
                    Button("60 минут") { playerStore.setSleepTimer(minutes: 60) }
                    if playerStore.sleepTimerEndDate != nil {
                        Button("Выключить таймер", role: .destructive) {
                            playerStore.setSleepTimer(minutes: nil)
                        }
                    }
                } label: {
                    VStack(spacing: 6) {
                        Image(systemName: "timer")
                            .font(.title3)
                        Text(playerStore.sleepTimerEndDate != nil ? "Таймер вкл" : "Таймер")
                            .font(.caption.weight(.medium))
                    }
                    .foregroundStyle(playerStore.sleepTimerEndDate != nil ? playerStore.effectiveAccentColor : .white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                    .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .padding(.bottom, 16)
        }
    }
}

private struct QueueActionTile: View {
    let icon: String
    let title: String
    let isActive: Bool
    var accent: Color = .flowlySpotifyGreen
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.title3)
                Text(title)
                    .font(.caption.weight(.medium))
            }
            .foregroundStyle(isActive ? accent : .white)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
        .buttonStyle(.plain)
    }
}

private struct ProPill: View {
    let icon: String
    let text: String
    var tint: Color = .white.opacity(0.85)

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: icon)
                .font(.caption2)
            Text(text)
                .font(.caption2.weight(.semibold))
        }
        .foregroundStyle(tint)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(.white.opacity(0.12), in: Capsule())
    }
}

private struct InteractiveDismissClipModifier: ViewModifier {
    let cornerRadius: CGFloat

    func body(content: Content) -> some View {
        if cornerRadius > 0.5 {
            content.clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        } else {
            content
        }
    }
}

private struct UncutExplanationSheet: View {
    @Environment(\.dismiss) private var dismiss
    let status: PlayerStore.UncutPlaybackStatus
    let accent: Color

    var body: some View {
        VStack(spacing: 16) {
            VStack(spacing: 8) {
                Image(systemName: "checkmark.seal.fill")
                    .font(.system(size: 30, weight: .semibold))
                    .foregroundStyle(accent)

                Text("Flowly Uncut")
                    .font(AtmosphereTypography.editorialSerif(size: 22, weight: .regular, italic: false))
                    .foregroundStyle(AtmospherePalette.primaryText)

                Text("Без цензуры. Как задумано.")
                    .font(AtmosphereTypography.ui(size: 13, weight: .medium))
                    .foregroundStyle(AtmospherePalette.secondaryText)
            }

            Text(status.explanationRu)
                .font(AtmosphereTypography.ui(size: 14))
                .foregroundStyle(AtmospherePalette.secondaryText)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 8)

            Spacer(minLength: 4)

            Button {
                Haptics.light()
                dismiss()
            } label: {
                Text("Понятно")
                    .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                    .background(accent.opacity(0.26), in: Capsule())
                    .overlay {
                        Capsule().stroke(accent.opacity(0.55), lineWidth: 0.7)
                    }
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 22)
        .padding(.top, 22)
        .padding(.bottom, 16)
        .preferredColorScheme(.dark)
    }
}

private struct FullPlayerActionsSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    let artists: [String]
    let onStartWave: () -> Void
    let onToggleOffline: () -> Void
    let onOpenArtist: (String) -> Void
    let onOpenSongDNA: () -> Void
    let onOpenEQ: () -> Void
    let onToggleVideoshots: () -> Void
    let onOpenSettings: () -> Void
    let onDislike: () -> Void

    var body: some View {
        NavigationStack {
            List {
                if let track = playerStore.currentTrack {
                    Section {
                        actionRow(icon: "waveform", title: "Волна по этому треку") {
                            dismiss()
                            onStartWave()
                        }
                        actionRow(
                            icon: playerStore.isDownloadedOffline(track.id) ? "checkmark.circle.fill" : "arrow.down.circle",
                            title: playerStore.isDownloadedOffline(track.id) ? "Удалить из оффлайн" : "Скачать оффлайн"
                        ) {
                            dismiss()
                            onToggleOffline()
                        }
                        if let firstArtist = artists.first, !firstArtist.isEmpty {
                            actionRow(icon: "person.wave.2", title: "Перейти к артисту (\(firstArtist))") {
                                dismiss()
                                onOpenArtist(firstArtist)
                            }
                        }
                    }
                }

                Section {
                    actionRow(icon: "waveform.path.ecg", title: "Song DNA") {
                        dismiss()
                        onOpenSongDNA()
                    }
                    actionRow(icon: "slider.vertical.3", title: "Эквалайзер и DSP") {
                        dismiss()
                        onOpenEQ()
                    }
                    actionRow(
                        icon: playerStore.videoshotsEnabled ? "play.rectangle.fill" : "play.rectangle",
                        title: playerStore.videoshotsEnabled ? "Выключить видеообложки" : "Включить видеообложки"
                    ) {
                        onToggleVideoshots()
                        dismiss()
                    }
                    actionRow(icon: "gearshape", title: "Настройки Flowly") {
                        dismiss()
                        onOpenSettings()
                    }
                }

                Section {
                    Button(role: .destructive) {
                        dismiss()
                        onDislike()
                    } label: {
                        Label("Не нравится (пропустить)", systemImage: "hand.thumbsdown")
                    }
                    .disabled(playerStore.isProcessingDislike)
                    .listRowBackground(AtmospherePalette.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(AtmospherePalette.oledBlack)
            .navigationTitle(playerStore.currentTrack?.title ?? "Действия")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") {
                        dismiss()
                    }
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func actionRow(icon: String, title: String, action: @escaping () -> Void) -> some View {
        Button {
            Haptics.light()
            action()
        } label: {
            Label(title, systemImage: icon)
                .foregroundStyle(AtmospherePalette.primaryText)
        }
        .listRowBackground(AtmospherePalette.surface)
    }
}

private struct AutoMixLiveSheet: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.flowlyVisualStyle) private var visualStyle

    var body: some View {
        let accent = playerStore.effectiveAccentColor
        let cue = playerStore.activeTransitionCue
        let currentSec = audioEngine.progress.currentTimeSec
        let outTrack = playerStore.currentTrack
        let inTrack = playerStore.nextUpcomingTrack
        let isMixing = audioEngine.transitionState == .mixing
        let mixDur = max(cue?.durationSec ?? audioEngine.activeTransitionDurationSec, 0.1)
        let toStart = max(0, (cue?.outStartSourceSec ?? currentSec) - currentSec)
        let mixProgress: Double = {
            guard let cue else { return isMixing ? 0.5 : 0.0 }
            if currentSec <= cue.outStartSourceSec { return 0.0 }
            return min(max((currentSec - cue.outStartSourceSec) / max(cue.durationSec, 0.1), 0.0), 1.0)
        }()
        let toEnd = isMixing
            ? max(0, (cue.map { ($0.outStartSourceSec + $0.durationSec) - currentSec }) ?? (mixDur * (1.0 - mixProgress)))
            : (toStart + mixDur)

        VStack(alignment: .leading, spacing: 16) {
            HStack {
                HStack(spacing: 6) {
                    Image(systemName: "waveform.path.ecg")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(accent)
                    Text("AutoMix Live")
                        .font(AtmosphereTypography.editorialSerif(size: 20, weight: .regular, italic: false))
                        .foregroundStyle(AtmospherePalette.primaryText)
                }
                Spacer()
                Text(cue?.strategy ?? PerformanceCoordinator.shared.autoMixExecutionDiagnostics.plannedStrategy)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(accent)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(accent.opacity(0.16), in: Capsule())
            }

            HStack(spacing: 12) {
                trackMiniCard(
                    label: "Исходящий",
                    title: outTrack?.title ?? "—",
                    artist: outTrack?.artist ?? "",
                    bpm: cue?.fromBpm,
                    camelot: cue?.fromCamelot,
                    localImage: playerStore.currentArtwork,
                    artworkUrl: outTrack?.artworkUrl
                )

                Image(systemName: "arrow.right")
                    .font(.caption.weight(.bold))
                    .foregroundStyle(accent)

                trackMiniCard(
                    label: "Входящий",
                    title: inTrack?.title ?? "—",
                    artist: inTrack?.artist ?? "",
                    bpm: cue?.toBpm,
                    camelot: cue?.toCamelot,
                    localImage: nil,
                    artworkUrl: inTrack?.artworkUrl
                )
            }

            VStack(alignment: .leading, spacing: 6) {
                GeometryReader { geo in
                    let w = max(geo.size.width, 1)
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(Color.white.opacity(visualStyle == .classic ? 0.14 : 0.18))
                            .frame(height: 6)
                        Capsule()
                            .fill(accent)
                            .frame(width: w * mixProgress, height: 6)
                    }
                }
                .frame(height: 6)

                HStack {
                    if isMixing {
                        Text("Сведение в эфире • \(Int((mixProgress * 100).rounded()))%")
                    } else if cue != nil {
                        Text("До старта: \(Int(ceil(toStart))) с")
                    } else {
                        Text("Ожидание плана перехода")
                    }
                    Spacer()
                    Text("Длительность: \(String(format: "%.1f с", mixDur)) • Конец через \(Int(ceil(toEnd))) с")
                }
                .font(.caption2.monospacedDigit())
                .foregroundStyle(AtmospherePalette.secondaryText)
            }

            if let rawReason = cue?.fallbackReason ?? PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason,
               !rawReason.isEmpty {
                let reason = PlayerStore.localizedFallbackReason(rawReason)
                HStack(spacing: 6) {
                    Image(systemName: "info.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text(reason)
                        .font(.caption2)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(2)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }

            Spacer(minLength: 0)
        }
        .padding(20)
        .preferredColorScheme(.dark)
    }

    private func trackMiniCard(
        label: String,
        title: String,
        artist: String,
        bpm: Double?,
        camelot: String?,
        localImage: UIImage?,
        artworkUrl: String?
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(AtmospherePalette.mutedText)
            HStack(spacing: 8) {
                Group {
                    if let localImage {
                        Image(uiImage: localImage).resizable().scaledToFill()
                    } else {
                        CachedAsyncImage(url: URL(string: artworkUrl ?? ""), targetSize: CGSize(width: 40, height: 40)) {
                            Color.white.opacity(0.1)
                        }
                    }
                }
                .frame(width: 40, height: 40)
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .lineLimit(1)
                    Text(artist)
                        .font(.caption2)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                }
            }
            HStack(spacing: 6) {
                Text(bpm.map { String(format: "%.1f BPM", $0) } ?? "BPM —")
                Text("•")
                Text(camelot ?? "Key —")
            }
            .font(.caption2.monospacedDigit())
            .foregroundStyle(AtmospherePalette.secondaryText)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.white.opacity(visualStyle == .classic ? 0.07 : 0.10), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

private struct ExtendedArtistStats: Equatable {
    let playsCount: Int
    let likedCount: Int
    let topRank: Int?
}

private struct FullPlayerExtendedSection: View, Equatable {
    static func == (lhs: FullPlayerExtendedSection, rhs: FullPlayerExtendedSection) -> Bool {
        lhs.track.id == rhs.track.id
            && lhs.artistName == rhs.artistName
            && lhs.artistInfo?.id == rhs.artistInfo?.id
            && lhs.artistInfo?.artworkUrl == rhs.artistInfo?.artworkUrl
            && lhs.stats == rhs.stats
            && lhs.audioCategory == rhs.audioCategory
            && lhs.audioFormatSummary == rhs.audioFormatSummary
            && lhs.hasLoadedAudio == rhs.hasLoadedAudio
            && lhs.isConfirmedUncut == rhs.isConfirmedUncut
            && lhs.accent == rhs.accent
    }
    let track: FfiTrack
    let artistName: String
    let artistInfo: FfiArtistInfo?
    let stats: ExtendedArtistStats?
    let audioCategory: String
    let audioFormatSummary: String
    let hasLoadedAudio: Bool
    let isConfirmedUncut: Bool
    let accent: Color
    let onOpenProfile: () -> Void
    let onPlayPopular: (FfiTrack, [FfiTrack]) -> Void

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 20) {
            // 1. Об исполнителе (full-bleed photo, no double padding)
            VStack(alignment: .leading, spacing: 12) {
                Text("Об исполнителе")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)

                VStack(alignment: .leading, spacing: 0) {
                    if let urlStr = artistInfo?.artworkUrl, let url = URL(string: urlStr) {
                        FramedArtistImage(
                            url: url,
                            width: nil,
                            height: 210,
                            targetSize: CGSize(width: 400, height: 220)
                        )
                        .frame(maxWidth: .infinity)
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .center, spacing: 10) {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(artistInfo?.name ?? artistName)
                                    .font(AtmosphereTypography.cardTitle)
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                if let listeners = artistInfo?.monthlyListeners {
                                    Text(FlowlyFormatters.listenersCount(listeners))
                                        .font(AtmosphereTypography.caption)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            }
                            Spacer(minLength: 8)
                            Button {
                                Haptics.light()
                                onOpenProfile()
                            } label: {
                                Text("Профиль")
                                    .font(AtmosphereTypography.pill)
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 6)
                                    .background(.white.opacity(0.10), in: Capsule())
                                    .foregroundStyle(AtmospherePalette.primaryText)
                            }
                            .buttonStyle(.plain)
                        }

                        if let genres = artistInfo?.genres, !genres.isEmpty {
                            Text(genres.prefix(4).map(FlowlyFormatters.localizedGenre).joined(separator: " · "))
                                .font(AtmosphereTypography.caption)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                    }
                    .padding(14)
                }
                .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                .flowlySurface(in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                }
            }

            // 2. Твоя история с артистом
            if let stats, (stats.playsCount > 0 || stats.likedCount > 0 || stats.topRank != nil) {
                VStack(alignment: .leading, spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Твоя история с артистом")
                            .font(AtmosphereTypography.sectionTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)
                        Text("По локальной истории Flowly")
                            .font(AtmosphereTypography.caption)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }

                    HStack(spacing: 10) {
                        if stats.playsCount > 0 {
                            statTile(title: "Прослушивания", value: FlowlyFormatters.grouped(stats.playsCount))
                        }
                        if stats.likedCount > 0 {
                            statTile(title: "Любимые", value: FlowlyFormatters.grouped(stats.likedCount))
                        }
                        if let rank = stats.topRank {
                            statTile(title: "Личный топ", value: "#\(rank)")
                        }
                    }
                }
            }

            // 3. Ещё от артиста
            if let info = artistInfo, (!info.popularTracks.isEmpty || !(info.albums + info.singles).isEmpty) {
                VStack(alignment: .leading, spacing: 12) {
                    Text("Ещё от артиста")
                        .font(AtmosphereTypography.sectionTitle)
                        .foregroundStyle(AtmospherePalette.primaryText)

                    if !info.popularTracks.isEmpty {
                        VStack(spacing: 4) {
                            ForEach(Array(info.popularTracks.prefix(4)), id: \.id) { popTrack in
                                Button {
                                    Haptics.light()
                                    onPlayPopular(popTrack, info.popularTracks)
                                } label: {
                                    HStack(spacing: 10) {
                                        CachedAsyncImage(url: URL(string: popTrack.artworkUrl), targetSize: CGSize(width: 44, height: 44)) {
                                            Color.white.opacity(0.08)
                                        }
                                        .frame(width: 44, height: 44)
                                        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                                        VStack(alignment: .leading, spacing: 2) {
                                            Text(popTrack.title)
                                                .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                                                .foregroundStyle(AtmospherePalette.primaryText)
                                                .lineLimit(1)
                                            Text(popTrack.album)
                                                .font(AtmosphereTypography.caption)
                                                .foregroundStyle(AtmospherePalette.secondaryText)
                                                .lineLimit(1)
                                        }
                                        Spacer()
                                        Image(systemName: "play.fill")
                                            .font(.system(size: 12))
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                    }
                                    .padding(.vertical, 5)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(12)
                        .flowlySurface(in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    }

                    let releases = Array((info.albums + info.singles).prefix(8))
                    if !releases.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(spacing: 12) {
                                ForEach(releases, id: \.id) { rel in
                                    Button {
                                        Haptics.light()
                                        onOpenProfile()
                                    } label: {
                                        VStack(alignment: .leading, spacing: 6) {
                                            CachedAsyncImage(url: URL(string: rel.artworkUrl), targetSize: CGSize(width: 116, height: 116)) {
                                                Color.white.opacity(0.08)
                                            }
                                            .frame(width: 116, height: 116)
                                            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                                            Text(rel.title)
                                                .font(AtmosphereTypography.ui(size: 12.5, weight: .semibold))
                                                .foregroundStyle(AtmospherePalette.primaryText)
                                                .lineLimit(1)
                                            if let yr = rel.year {
                                                Text(FlowlyFormatters.year(yr))
                                                    .font(AtmosphereTypography.caption)
                                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                            }
                                        }
                                        .frame(width: 116, alignment: .leading)
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                    }
                }
            }

            // 4. О треке
            VStack(alignment: .leading, spacing: 10) {
                Text("О треке")
                    .font(AtmosphereTypography.sectionTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)

                VStack(spacing: 8) {
                    if !track.album.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        metaRow("Релиз", track.album)
                    }
                    metaRow("Исполнитель", track.artist)
                    if track.durationSec > 0 {
                        let mins = track.durationSec / 60
                        let secs = track.durationSec % 60
                        metaRow("Длительность", String(format: "%d:%02d", mins, secs))
                    }
                    if hasLoadedAudio {
                        metaRow("Качество звука", "\(audioCategory) · \(audioFormatSummary)")
                    }
                    if isConfirmedUncut {
                        metaRow("Версия", "Flowly Uncut (без цензуры)")
                    }
                }
                .padding(14)
                .flowlySurface(in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                }
            }
        }
    }

    private func statTile(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(value)
                .font(AtmosphereTypography.cardTitle)
                .foregroundStyle(accent)
            Text(title)
                .font(AtmosphereTypography.caption)
                .foregroundStyle(AtmospherePalette.secondaryText)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .flowlySurface(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
        }
    }

    private func metaRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label)
                .font(AtmosphereTypography.caption)
                .foregroundStyle(AtmospherePalette.secondaryText)
            Spacer(minLength: 12)
            Text(value)
                .font(AtmosphereTypography.ui(size: 13, weight: .medium))
                .foregroundStyle(AtmospherePalette.primaryText)
                .multilineTextAlignment(.trailing)
        }
    }
}

private struct PlayerVerticalScrollView<Content: View>: UIViewRepresentable {
    let resetScrollKey: String
    let reduceMotion: Bool
    let onStickyChanged: (Bool) -> Void
    let onDismissDrag: (CGFloat) -> Void
    let onDismissEnded: (Bool) -> Void
    @ViewBuilder let content: () -> Content

    func makeCoordinator() -> Coordinator {
        let hc = UIHostingController(rootView: content())
        if #available(iOS 16.0, *) {
            hc.sizingOptions = [.intrinsicContentSize]
        }
        return Coordinator(
            hostController: hc,
            lastResetKey: resetScrollKey,
            onStickyChanged: onStickyChanged,
            onDismissDrag: onDismissDrag,
            onDismissEnded: onDismissEnded
        )
    }

    func makeUIView(context: Context) -> UIScrollView {
        let sv = UIScrollView()
        sv.showsVerticalScrollIndicator = false
        sv.alwaysBounceVertical = true
        sv.contentInsetAdjustmentBehavior = .never
        sv.backgroundColor = .clear
        sv.delegate = context.coordinator
        context.coordinator.scrollView = sv

        let hostView = context.coordinator.hostController.view!
        hostView.backgroundColor = .clear
        hostView.translatesAutoresizingMaskIntoConstraints = false
        sv.addSubview(hostView)

        NSLayoutConstraint.activate([
            hostView.leadingAnchor.constraint(equalTo: sv.contentLayoutGuide.leadingAnchor),
            hostView.trailingAnchor.constraint(equalTo: sv.contentLayoutGuide.trailingAnchor),
            hostView.topAnchor.constraint(equalTo: sv.contentLayoutGuide.topAnchor),
            hostView.bottomAnchor.constraint(equalTo: sv.contentLayoutGuide.bottomAnchor),
            hostView.widthAnchor.constraint(equalTo: sv.frameLayoutGuide.widthAnchor)
        ])

        let dismissPan = UIPanGestureRecognizer(
            target: context.coordinator,
            action: #selector(Coordinator.handleDismissPan(_:))
        )
        dismissPan.delegate = context.coordinator
        dismissPan.cancelsTouchesInView = true
        sv.addGestureRecognizer(dismissPan)
        sv.panGestureRecognizer.require(toFail: dismissPan)
        context.coordinator.dismissPan = dismissPan
        return sv
    }

    func updateUIView(_ uiView: UIScrollView, context: Context) {
        context.coordinator.onStickyChanged = onStickyChanged
        context.coordinator.onDismissDrag = onDismissDrag
        context.coordinator.onDismissEnded = onDismissEnded
        context.coordinator.hostController.rootView = content()
        context.coordinator.hostController.view.invalidateIntrinsicContentSize()
        uiView.setNeedsLayout()

        if context.coordinator.lastResetKey != resetScrollKey {
            context.coordinator.lastResetKey = resetScrollKey
            if context.coordinator.lastSticky {
                context.coordinator.lastSticky = false
                onStickyChanged(false)
            }
            if uiView.contentOffset.y > 1 {
                uiView.setContentOffset(.zero, animated: !reduceMotion)
            }
        }
    }

    final class Coordinator: NSObject, UIScrollViewDelegate, UIGestureRecognizerDelegate {
        let hostController: UIHostingController<Content>
        weak var scrollView: UIScrollView?
        weak var dismissPan: UIPanGestureRecognizer?
        var lastResetKey: String
        var onStickyChanged: (Bool) -> Void
        var onDismissDrag: (CGFloat) -> Void
        var onDismissEnded: (Bool) -> Void
        var lastSticky = false

        init(
            hostController: UIHostingController<Content>,
            lastResetKey: String,
            onStickyChanged: @escaping (Bool) -> Void,
            onDismissDrag: @escaping (CGFloat) -> Void,
            onDismissEnded: @escaping (Bool) -> Void
        ) {
            self.hostController = hostController
            self.lastResetKey = lastResetKey
            self.onStickyChanged = onStickyChanged
            self.onDismissDrag = onDismissDrag
            self.onDismissEnded = onDismissEnded
        }

        func scrollViewDidScroll(_ scrollView: UIScrollView) {
            let sticky = scrollView.contentOffset.y > 540
            if sticky != lastSticky {
                lastSticky = sticky
                onStickyChanged(sticky)
            }
        }

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            guard gestureRecognizer === dismissPan,
                  let pan = gestureRecognizer as? UIPanGestureRecognizer,
                  let sv = scrollView else {
                return true
            }
            guard sv.contentOffset.y <= 1.0 else { return false }
            let vel = pan.velocity(in: sv)
            return vel.y > 0 && vel.y > abs(vel.x) * 1.25
        }

        @objc func handleDismissPan(_ pan: UIPanGestureRecognizer) {
            guard let sv = scrollView else { return }
            let dy = pan.translation(in: sv.window ?? sv).y
            switch pan.state {
            case .began, .changed:
                onDismissDrag(max(0, dy))
            case .ended, .cancelled:
                let velY = pan.velocity(in: sv.window ?? sv).y
                onDismissEnded(dy > 110 || velY > 550)
            default:
                break
            }
        }
    }
}

#Preview {
    let engine = AudioEngineManager()
    let store = PlayerStore(audioEngine: engine)
    return FullPlayerView()
        .environment(engine)
        .environment(store)
        .environment(FlowlyConnectService())
        .preferredColorScheme(.dark)
}
