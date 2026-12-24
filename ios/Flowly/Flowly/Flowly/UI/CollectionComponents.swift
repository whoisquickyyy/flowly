import SwiftUI

/// Shared Hero header for Albums, Playlists, and Liked Tracks.
struct CollectionHero<Artwork: View, Metadata: View>: View {
    let eyebrow: String?
    let title: String
    let subtitle: String?
    let accent: Color
    let oledMode: Bool
    @ViewBuilder let artwork: () -> Artwork
    @ViewBuilder let metadata: () -> Metadata

    init(
        eyebrow: String? = nil,
        title: String,
        subtitle: String? = nil,
        accent: Color,
        oledMode: Bool,
        @ViewBuilder artwork: @escaping () -> Artwork,
        @ViewBuilder metadata: @escaping () -> Metadata = { EmptyView() }
    ) {
        self.eyebrow = eyebrow
        self.title = title
        self.subtitle = subtitle
        self.accent = accent
        self.oledMode = oledMode
        self.artwork = artwork
        self.metadata = metadata
    }

    var body: some View {
        VStack(spacing: 14) {
            artwork()
                .frame(width: 216, height: 216)
                .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous)
                        .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.7)
                }
                .shadow(color: .black.opacity(oledMode ? 0.7 : 0.45), radius: 24, y: 12)

            VStack(spacing: 6) {
                if let eyebrow, !eyebrow.isEmpty {
                    Text(eyebrow.uppercased())
                        .font(AtmosphereTypography.eyebrow)
                        .foregroundStyle(accent.opacity(0.9))
                        .lineLimit(1)
                }

                Text(title)
                    .font(AtmosphereTypography.editorialSerif(size: 30, weight: .regular, italic: false))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .minimumScaleFactor(0.72)
                    .allowsTightening(true)
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(AtmosphereTypography.metadata)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                }

                metadata()
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 52)
    }
}

/// Shared compact single-line action bar with >= 44x44 pt hit targets and isolated Play button.
struct CollectionActionBar<ExtraButtons: View, MenuContent: View>: View {
    @Environment(PlayerStore.self) private var playerStore
    let contextName: String
    let fullTracks: [FfiTrack]
    let isLiked: Bool?
    let onToggleLike: (() -> Void)?
    let offlineState: OfflineAvailabilityState
    let isDownloading: Bool
    let downloadProgressText: String?
    let onDownloadOrCancel: () -> Void
    @ViewBuilder let extraButtons: () -> ExtraButtons
    @ViewBuilder let menuContent: () -> MenuContent

    init(
        contextName: String,
        fullTracks: [FfiTrack],
        isLiked: Bool? = nil,
        onToggleLike: (() -> Void)? = nil,
        offlineState: OfflineAvailabilityState,
        isDownloading: Bool,
        downloadProgressText: String? = nil,
        onDownloadOrCancel: @escaping () -> Void,
        @ViewBuilder extraButtons: @escaping () -> ExtraButtons = { EmptyView() },
        @ViewBuilder menuContent: @escaping () -> MenuContent = { EmptyView() }
    ) {
        self.contextName = contextName
        self.fullTracks = fullTracks
        self.isLiked = isLiked
        self.onToggleLike = onToggleLike
        self.offlineState = offlineState
        self.isDownloading = isDownloading
        self.downloadProgressText = downloadProgressText
        self.onDownloadOrCancel = onDownloadOrCancel
        self.extraButtons = extraButtons
        self.menuContent = menuContent
    }

    var body: some View {
        HStack(spacing: 8) {
            if let isLiked, let onToggleLike {
                Button {
                    Haptics.light()
                    onToggleLike()
                } label: {
                    Image(systemName: isLiked ? "heart.fill" : "heart")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(isLiked ? playerStore.effectiveAccentColor : AtmospherePalette.primaryText)
                        .frame(minWidth: 44, minHeight: 44)
                        .background(Color.white.opacity(0.08), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isLiked ? "Убрать из любимых" : "Добавить в любимые")
            }

            Button {
                Haptics.medium()
                onDownloadOrCancel()
            } label: {
                ZStack {
                    if isDownloading {
                        ProgressView()
                            .tint(playerStore.effectiveAccentColor)
                            .scaleEffect(0.85)
                    } else {
                        switch offlineState {
                        case .all:
                            Image(systemName: "checkmark.circle.fill")
                                .font(.system(size: 18, weight: .semibold))
                                .foregroundStyle(playerStore.effectiveAccentColor)
                        case .partial:
                            Image(systemName: "arrow.down.circle.dotted")
                                .font(.system(size: 18, weight: .semibold))
                                .foregroundStyle(AtmospherePalette.primaryText)
                        case .none, .empty:
                            Image(systemName: "arrow.down.circle")
                                .font(.system(size: 18, weight: .semibold))
                                .foregroundStyle(AtmospherePalette.primaryText)
                        }
                    }
                }
                .frame(minWidth: 44, minHeight: 44)
                .background(Color.white.opacity(0.08), in: Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isDownloading ? "Отменить скачивание" : "Скачать оффлайн")

            if isDownloading, let downloadProgressText {
                Text(downloadProgressText)
                    .font(AtmosphereTypography.caption.monospacedDigit())
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }

            Button {
                Haptics.medium()
                guard !fullTracks.isEmpty else { return }
                Task {
                    await playerStore.playShuffled(tracks: fullTracks, contextName: contextName)
                }
            } label: {
                Image(systemName: "shuffle")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(Color.white.opacity(0.08), in: Circle())
            }
            .buttonStyle(.plain)
            .disabled(fullTracks.isEmpty)
            .accessibilityLabel("Перемешать")

            extraButtons()

            Menu {
                menuContent()
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(minWidth: 44, minHeight: 44)
            }
            .accessibilityLabel("Действия")

            Spacer(minLength: 4)

            CollectionPlayButton(
                contextName: contextName,
                fullTracks: fullTracks
            )
        }
    }
}

struct CollectionPlayButton: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let contextName: String
    let fullTracks: [FfiTrack]

    var body: some View {
        let isPlayingContext = audioEngine.isPlaying && playerStore.currentContextName == contextName
        Button {
            Haptics.medium()
            if isPlayingContext {
                playerStore.togglePlayPause()
            } else if let first = fullTracks.first {
                Task {
                    await playerStore.playTrack(
                        first,
                        queueContext: fullTracks,
                        contextName: contextName
                    )
                }
            }
        } label: {
            Image(systemName: isPlayingContext ? "pause.fill" : "play.fill")
                .font(.title2.bold())
                .foregroundStyle(.black)
                .frame(width: 52, height: 52)
                .background(playerStore.effectiveAccentColor, in: Circle())
                .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
        }
        .buttonStyle(.plain)
        .disabled(fullTracks.isEmpty)
        .accessibilityLabel(isPlayingContext ? "Пауза" : "Слушать")
    }
}

/// Shared track row isolating playback state (`currentTrack?.id`) from parent collection tree.
struct CollectionTrackRow: View {
    @Environment(PlayerStore.self) private var playerStore
    let rank: Int?
    let track: FfiTrack
    let showArtwork: Bool
    let onPlay: () -> Void

    init(
        rank: Int? = nil,
        track: FfiTrack,
        showArtwork: Bool = true,
        onPlay: @escaping () -> Void
    ) {
        self.rank = rank
        self.track = track
        self.showArtwork = showArtwork
        self.onPlay = onPlay
    }

    var body: some View {
        let isCurrent = playerStore.currentTrack?.id == track.id
        let isOffline = playerStore.isDownloadedOffline(track.id)
        let accent = playerStore.effectiveAccentColor

        Button {
            Haptics.light()
            onPlay()
        } label: {
            HStack(spacing: 12) {
                if let rank {
                    Text("\(rank)")
                        .font(.subheadline.monospacedDigit().weight(.semibold))
                        .foregroundStyle(isCurrent ? accent : AtmospherePalette.secondaryText)
                        .frame(width: 26, alignment: .center)
                }

                if showArtwork {
                    CachedAsyncImage(
                        url: URL(string: track.artworkUrl),
                        targetSize: CGSize(width: 48, height: 48)
                    ) {
                        Color.white.opacity(0.08)
                    }
                    .frame(width: 48, height: 48)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                }

                VStack(alignment: .leading, spacing: 2) {
                    Text(track.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(isCurrent ? accent : AtmospherePalette.primaryText)
                        .lineLimit(1)

                    HStack(spacing: 5) {
                        if isOffline {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.caption2)
                                .foregroundStyle(accent)
                        }
                        Text(track.artist)
                            .font(.caption)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)
                    }
                }

                Spacer(minLength: 8)

                if isCurrent {
                    Image(systemName: "waveform")
                        .font(.subheadline)
                        .foregroundStyle(accent)
                } else {
                    Text(FlowlyFormatters.duration(Int(track.durationSec)))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(AtmospherePalette.mutedText)
                }
            }
            .padding(.vertical, 6)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// Shared floating back button + sticky title overlay preserving native interactive pop gesture.
struct CollectionNavigationOverlay: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let showStickyTitle: Bool

    var body: some View {
        HStack(spacing: 10) {
            Button {
                Haptics.light()
                dismiss()
            } label: {
                Image(systemName: "chevron.left")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(.black.opacity(0.45), in: Circle())
                    .overlay {
                        Circle().stroke(.white.opacity(0.16), lineWidth: 0.7)
                    }
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Назад")

            if showStickyTitle {
                Text(title)
                    .font(AtmosphereTypography.cardTitle)
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(.black.opacity(0.6), in: Capsule())
                    .transition(.opacity)
            }
            Spacer()
        }
        .padding(.horizontal, AtmosphereSpacing.pageMargin)
        .padding(.top, 6)
    }
}

struct CollectionSwipeBackEnabler: UIViewControllerRepresentable {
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
