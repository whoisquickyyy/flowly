import SwiftUI

extension View {
    @ViewBuilder
    func flowlyGlass<S: Shape>(in shape: S, interactive: Bool = false) -> some View {
        if #available(iOS 26.0, *) {
            if interactive {
                self.glassEffect(.regular.interactive(), in: shape)
            } else {
                self.glassEffect(.regular, in: shape)
            }
        } else {
            self.background(.ultraThinMaterial, in: shape)
        }
    }

    @ViewBuilder
    func flowlyGlassContainer(spacing: CGFloat = 10) -> some View {
        if #available(iOS 26.0, *) {
            GlassEffectContainer(spacing: spacing) { self }
        } else {
            self
        }
    }
}

struct FullPlayerView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var showLyrics = false
    @State private var showQueueSheet = false
    @State private var showEQ = false
    @State private var showConnect = false
    @State private var showSettings = false
    @State private var showArtistSheet = false
    @State private var showSongDNA = false
    @State private var dismissDragY: CGFloat = 0

    var body: some View {
        VStack(spacing: 0) {
            // Top Bar
            HStack {
                Button {
                    dismiss()
                } label: {
                    Image(systemName: "chevron.down")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 40, height: 40)
                        .flowlyGlass(in: Circle(), interactive: true)
                }

                Spacer()

                Capsule()
                    .fill(.white.opacity(0.35))
                    .frame(width: 38, height: 5)

                Spacer()

                Menu {
                    Button {
                        showEQ = true
                    } label: {
                        Label("Эквалайзер и AutoEQ", systemImage: "slider.vertical.3")
                    }
                    Button {
                        playerStore.preferredBackdropStyle = (playerStore.preferredBackdropStyle == "fill") ? "fluid" : "fill"
                    } label: {
                        Label(
                            playerStore.preferredBackdropStyle == "fill" ? "Фон: Fill (как в Taurus)" : "Фон: Fluid (Mesh)",
                            systemImage: "sparkles.rectangle.stack"
                        )
                    }
                    Button {
                        showSettings = true
                    } label: {
                        Label("Настройки Flowly", systemImage: "gearshape")
                    }
                    Button {
                        playerStore.toggleCensorBypass()
                    } label: {
                        Label(
                            playerStore.censorBypassEnabled ? "Обход цензуры: Вкл" : "Обход цензуры: Выкл",
                            systemImage: "checkmark.shield"
                        )
                    }
                    Button(role: .destructive) {
                        Task { await playerStore.dislikeAndSkipCurrent() }
                    } label: {
                        Label("Не нравится (пропустить)", systemImage: "hand.thumbsdown")
                    }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 40, height: 40)
                        .flowlyGlass(in: Circle(), interactive: true)
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 10)
            .padding(.bottom, 8)

            if showLyrics {
                compactHeader
                    .padding(.horizontal, 24)
                    .padding(.bottom, 10)
                LyricsView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Color.clear
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .contentShape(Rectangle())
                    .overlay {
                        if playerStore.preferredBackdropStyle == "fluid" && !(playerStore.videoshotsEnabled && playerStore.currentVideoshotURL != nil) {
                            artworkCard
                                .padding(.horizontal, 28)
                        }
                    }
                    .gesture(
                        DragGesture(minimumDistance: 36)
                            .onEnded { val in
                                guard abs(val.translation.width) > abs(val.translation.height) else { return }
                                if val.translation.width < -50 {
                                    Haptics.medium()
                                    Task { await playerStore.playNext(finished: false) }
                                } else if val.translation.width > 50 {
                                    Haptics.medium()
                                    Task { await playerStore.playPrevious() }
                                }
                            }
                    )
                trackInfoRow
                    .padding(.horizontal, 24)
            }

            PlayerScrubberSection(progress: audioEngine.progress)
                .padding(.horizontal, 24)
                .padding(.top, 14)

            transportControls
                .padding(.horizontal, 24)
                .padding(.top, 16)

            proStatusRow
                .padding(.horizontal, 24)
                .padding(.top, 14)

            bottomActionBar
                .padding(.horizontal, 36)
                .padding(.top, 16)
                .padding(.bottom, 22)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            if !showLyrics, playerStore.videoshotsEnabled, let videoURL = playerStore.currentVideoshotURL {
                VideoshotBackgroundView(videoURL: videoURL, isPlaying: audioEngine.isPlaying)
            } else if playerStore.preferredBackdropStyle == "fill" {
                TaurusFillBackdrop(artwork: playerStore.currentArtwork, blurredForLyrics: showLyrics)
            } else {
                AnimatedMeshBackdrop(artwork: playerStore.currentArtwork)
            }
        }
        .offset(y: max(0, dismissDragY))
        .simultaneousGesture(
            DragGesture(minimumDistance: 24)
                .onChanged { val in
                    guard !showLyrics,
                          val.translation.height > 0,
                          val.translation.height > abs(val.translation.width) * 1.25 else { return }
                    dismissDragY = val.translation.height
                }
                .onEnded { val in
                    guard !showLyrics else {
                        dismissDragY = 0
                        return
                    }
                    if dismissDragY > 110 || val.predictedEndTranslation.height > 190 {
                        Haptics.light()
                        dismiss()
                    } else {
                        withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                            dismissDragY = 0
                        }
                    }
                }
        )
        .preferredColorScheme(.dark)
        .sheet(isPresented: $showQueueSheet) {
            TaurusQueueSheet()
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .presentationBackground(.ultraThinMaterial)
        }
        .sheet(isPresented: $showEQ) {
            EqualizerSheet()
        }
        .sheet(isPresented: $showSettings) {
            SettingsView()
        }
        .sheet(isPresented: $showArtistSheet) {
            if let artist = playerStore.currentTrack?.artist {
                NavigationStack {
                    ArtistDetailView(artistName: artist)
                }
            }
        }
        .sheet(isPresented: $showConnect) {
            ConnectDevicesSheet()
                .presentationDetents([.medium, .large])
        }
        .sheet(isPresented: $showSongDNA) {
            SongDNAView()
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

    private var artworkCard: some View {
        ZStack {
            if let prev = playerStore.previousArtwork {
                Image(uiImage: prev)
                    .resizable()
                    .scaledToFill()
                    .opacity(0.0)
            }
            if let art = playerStore.currentArtwork {
                Image(uiImage: art)
                    .resizable()
                    .scaledToFill()
                    .id(playerStore.currentTrack?.id ?? "art")
                    .transition(.opacity.combined(with: .scale(scale: 0.96)))
            } else {
                RoundedRectangle(cornerRadius: 20)
                    .fill(.ultraThinMaterial)
                    .overlay {
                        Image(systemName: "music.note")
                            .font(.system(size: 64))
                            .foregroundStyle(.white.opacity(0.4))
                    }
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .frame(maxWidth: .infinity)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .shadow(color: .black.opacity(0.45), radius: 28, y: 14)
        .scaleEffect(audioEngine.isPlaying ? 1.0 : 0.88)
        .animation(.spring(response: 0.45, dampingFraction: 0.72), value: audioEngine.isPlaying)
        .animation(.easeInOut(duration: 0.72), value: playerStore.currentTrack?.id)
        .animation(.easeInOut(duration: 0.72), value: playerStore.currentArtwork)
    }

    private var trackInfoRow: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(playerStore.currentTrack?.title ?? "Нет активного трека")
                    .font(.title2.bold())
                    .lineLimit(1)

                Button {
                    if playerStore.currentTrack != nil {
                        Haptics.light()
                        showArtistSheet = true
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(playerStore.currentTrack?.artist ?? "Яндекс Музыка")
                        if playerStore.currentTrack != nil {
                            Image(systemName: "chevron.right")
                                .font(.caption2.weight(.semibold))
                        }
                    }
                    .font(.body)
                    .foregroundStyle(.white.opacity(0.75))
                    .lineLimit(1)
                }
                .buttonStyle(.plain)
            }
            Spacer()

            Button {
                Task { await playerStore.toggleLikeCurrent() }
            } label: {
                Image(systemName: playerStore.isCurrentLiked ? "checkmark.circle.fill" : "plus.circle")
                    .font(.title2)
                    .foregroundStyle(playerStore.isCurrentLiked ? playerStore.effectiveAccentColor : .white.opacity(0.9))
            }
        }
    }

    private var transportControls: some View {
        HStack(spacing: 24) {
            Button {
                Haptics.light()
                playerStore.toggleShuffleQueue()
            } label: {
                Image(systemName: "shuffle")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(playerStore.shuffleEnabled ? playerStore.effectiveAccentColor : .white.opacity(0.55))
                    .frame(width: 40, height: 40)
            }
            .accessibilityLabel("Перемешать")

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
                Image(systemName: playerStore.repeatMode == .one ? "repeat.1" : "repeat")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(playerStore.repeatMode != .off ? playerStore.effectiveAccentColor : .white.opacity(0.55))
                    .frame(width: 40, height: 40)
            }
            .accessibilityLabel("Повтор")
        }
    }

    private var proStatusRow: some View {
        HStack(spacing: 8) {
            ProPill(icon: "waveform", text: playerStore.activeAudioBadge, tint: FlowlyTokens.teal)

            if audioEngine.isCrossfading {
                ProPill(icon: "waveform.path.ecg", text: "AutoMix", tint: playerStore.effectiveAccentColor)
            } else if playerStore.smartAutoMixEnabled, let bpm = playerStore.currentBpm {
                ProPill(icon: "gauge.with.needle", text: "\(Int(bpm.rounded())) BPM")
            }

            if playerStore.eqEnabled {
                Button {
                    showEQ = true
                } label: {
                    ProPill(icon: "headphones", text: playerStore.activeEqPresetName)
                }
            }

            if playerStore.isCurrentCleanReplaced {
                ProPill(icon: "checkmark.shield.fill", text: "Clean", tint: .green)
            }

            if playerStore.isCurrentAiTrack {
                ProPill(icon: "sparkles", text: "AI", tint: .orange)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            Haptics.light()
            showSongDNA = true
        }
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
    @Environment(PlayerStore.self) private var playerStore
    let progress: PlaybackProgress

    @State private var isDraggingScrubber = false
    @State private var scrubPosition: Double = 0
    @State private var showTotalDuration = false

    var body: some View {
        let duration = max(progress.durationSec, 1)
        let displayed = isDraggingScrubber ? scrubPosition : progress.currentTimeSec
        let ratio = min(max(displayed / duration, 0), 1)

        VStack(spacing: 8) {
            GeometryReader { geo in
                let width = max(geo.size.width, 1)
                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(.white.opacity(0.22))
                        .frame(height: isDraggingScrubber ? 8 : 5)

                    Capsule()
                        .fill(isDraggingScrubber ? playerStore.effectiveAccentColor : .white.opacity(0.92))
                        .frame(width: width * ratio, height: isDraggingScrubber ? 8 : 5)
                }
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
                            isDraggingScrubber = false
                            playerStore.seek(to: scrubPosition)
                        }
                )
                .animation(.spring(response: 0.25, dampingFraction: 0.8), value: isDraggingScrubber)
            }
            .frame(height: 24)

            HStack {
                Text(formatTime(displayed))
                Spacer()
                Text(showTotalDuration ? formatTime(duration) : "-\(formatTime(max(duration - displayed, 0)))")
                    .onTapGesture {
                        Haptics.light()
                        showTotalDuration.toggle()
                    }
            }
            .font(.caption2.monospacedDigit())
            .foregroundStyle(.white.opacity(0.65))
        }
    }

    private func formatTime(_ sec: Double) -> String {
        let total = max(Int(sec.rounded()), 0)
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

// MARK: - Taurus "Fill" Cover Backdrop

private struct TaurusFillBackdrop: View {
    let artwork: UIImage?
    var blurredForLyrics: Bool = false
    @State private var lowerTint: Color = Color(white: 0.08)

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .top) {
                lowerTint

                if let artwork {
                    // Full-bleed artwork at top fading into progressive blur & lower-edge tint
                    Image(uiImage: artwork)
                        .resizable()
                        .scaledToFill()
                        .frame(width: geo.size.width, height: geo.size.height * 0.68)
                        .clipped()
                        .blur(radius: blurredForLyrics ? 40 : 0)
                        .overlay {
                            if !blurredForLyrics {
                                Image(uiImage: artwork)
                                    .resizable()
                                    .scaledToFill()
                                    .frame(width: geo.size.width, height: geo.size.height * 0.68)
                                    .clipped()
                                    .blur(radius: 26)
                                    .mask(
                                        LinearGradient(
                                            colors: [.clear, .clear, .black.opacity(0.85), .black],
                                            startPoint: .top,
                                            endPoint: .bottom
                                        )
                                    )
                            }
                        }
                        .mask(
                            LinearGradient(
                                stops: [
                                    .init(color: .black, location: 0.0),
                                    .init(color: .black, location: 0.55),
                                    .init(color: .clear, location: 1.0)
                                ],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )
                }

                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.25), location: 0.0),
                        .init(color: .clear, location: 0.25),
                        .init(color: lowerTint.opacity(0.85), location: 0.58),
                        .init(color: Color.black.opacity(0.92), location: 1.0)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
        }
        .ignoresSafeArea()
        .task(id: artwork) {
            let palette = await Task.detached(priority: .userInitiated) {
                ArtworkColorExtractor.extractPalette(from: artwork)
            }.value
            withAnimation(.easeInOut(duration: 0.45)) {
                lowerTint = palette.dropFirst(2).first ?? palette.first ?? Color(white: 0.08)
            }
        }
    }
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
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Очередь")
                        .font(.title2.bold())
                        .foregroundStyle(.white)

                    Text("Играет «\(playerStore.currentContextName)»")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.7))
                        .lineLimit(1)

                    Label(audioEngine.currentOutputDeviceName, systemImage: "headphones")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(playerStore.effectiveAccentColor)
                }

                Spacer()

                HStack(spacing: 8) {
                    if !isEditing && playerStore.queue.count > 2 {
                        Button {
                            Haptics.light()
                            withAnimation { playerStore.reshuffleUpcoming() }
                        } label: {
                            Image(systemName: "shuffle")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white.opacity(0.88))
                                .frame(width: 34, height: 34)
                                .background(.white.opacity(0.1), in: Circle())
                        }
                        .accessibilityLabel("Перемешать снова")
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
                            .flowlyGlass(in: Capsule())
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 20)
            .padding(.bottom, 12)

            // Queue List
            List {
                ForEach(Array(playerStore.queue.enumerated()), id: \.offset) { index, track in
                    let isCurrent = (track.id == playerStore.currentTrack?.id)
                    HStack(spacing: 12) {
                        AsyncImage(url: URL(string: track.artworkUrl)) { phase in
                            if let img = phase.image {
                                img.resizable().scaledToFill()
                            } else {
                                Color.white.opacity(0.1)
                            }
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
            .contentMargins(.vertical, 6, for: .scrollContent)
            .clipped()
            .environment(\.editMode, .constant(isEditing ? .active : .inactive))

            // Bottom 3 Action Tiles (Перемешать, Повторять, Таймер)
            HStack(spacing: 10) {
                QueueActionTile(
                    icon: "shuffle",
                    title: "Перемешать",
                    isActive: playerStore.shuffleEnabled,
                    accent: playerStore.effectiveAccentColor
                ) {
                    playerStore.toggleShuffleQueue()
                }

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

#Preview {
    let engine = AudioEngineManager()
    let store = PlayerStore(audioEngine: engine)
    return FullPlayerView()
        .environment(engine)
        .environment(store)
        .environment(FlowlyConnectService())
        .preferredColorScheme(.dark)
}
