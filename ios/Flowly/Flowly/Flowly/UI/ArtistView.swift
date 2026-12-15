import SwiftUI

struct ArtistDetailView: View {
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(PlayerStore.self) private var playerStore
    let artistName: String

    @State private var info: FfiArtistInfo?
    @State private var isLoading = true
    @State private var scrollOffset: CGFloat = 0

    private var surfaceBg: Color {
        AtmospherePalette.oledBlack
    }

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .auto,
                intensity: .high,
                accent: playerStore.effectiveAccentColor,
                artworkSource: URL(string: info?.artworkUrl ?? "").map { .url($0) } ?? .none,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: false,
                scrollAttenuation: AtmosphereScrollMath.attenuation(for: scrollOffset, fadeDistance: 300)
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
                    VStack(alignment: .leading, spacing: 20) {
                        // Spotify-style Full-Bleed Header Banner
                        ZStack(alignment: .bottomLeading) {
                            AsyncImage(url: URL(string: info.artworkUrl ?? "")) { phase in
                                if let img = phase.image {
                                    img.resizable().scaledToFill()
                                } else {
                                    LinearGradient(
                                        colors: [playerStore.effectiveAccentColor.opacity(0.45), surfaceBg],
                                        startPoint: .top,
                                        endPoint: .bottom
                                    )
                                }
                            }
                            .frame(height: 300)
                            .frame(maxWidth: .infinity)
                            .clipped()
                            .overlay {
                                LinearGradient(
                                    stops: [
                                        .init(color: .black.opacity(0.25), location: 0.0),
                                        .init(color: .clear, location: 0.35),
                                        .init(color: surfaceBg.opacity(0.82), location: 0.78),
                                        .init(color: surfaceBg, location: 1.0)
                                    ],
                                    startPoint: .top,
                                    endPoint: .bottom
                                )
                            }

                            VStack(alignment: .leading, spacing: 6) {
                                Text(info.name)
                                    .font(AtmosphereTypography.editorialSerif(size: 38, weight: .regular, italic: false))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(2)
                                    .minimumScaleFactor(0.75)

                                if let listeners = info.monthlyListeners {
                                    Text("\(listeners.formatted()) слушателей в месяц")
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            }
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                            .padding(.bottom, 12)
                        }

                        // Spotify Action Bar: Wave, Shuffle & Big Green Play
                        if !info.popularTracks.isEmpty {
                            HStack(spacing: 12) {
                                if let firstId = info.popularTracks.first?.id {
                                    Button {
                                        Haptics.medium()
                                        Task { await playerStore.startWave(seed: "track:\(firstId)") }
                                    } label: {
                                        Label("Волна", systemImage: "waveform")
                                            .font(.subheadline.weight(.semibold))
                                            .foregroundStyle(.white)
                                            .padding(.horizontal, 14)
                                            .padding(.vertical, 9)
                                            .background(.white.opacity(0.10), in: Capsule())
                                            .overlay {
                                                Capsule().stroke(.white.opacity(0.18), lineWidth: 0.7)
                                            }
                                    }
                                    .buttonStyle(.plain)
                                }

                                Button {
                                    Haptics.medium()
                                    let shuffled = info.popularTracks.shuffled()
                                    if let pick = shuffled.first {
                                        Task {
                                            await playerStore.playTrack(
                                                pick,
                                                queueContext: shuffled,
                                                contextName: info.name
                                            )
                                        }
                                    }
                                } label: {
                                    Image(systemName: "shuffle")
                                        .font(.title3.weight(.semibold))
                                        .foregroundStyle(.white.opacity(0.85))
                                        .frame(width: 40, height: 40)
                                }
                                .buttonStyle(.plain)

                                Spacer()

                                let isArtistPlaying = audioEngine.isPlaying && playerStore.currentContextName == info.name
                                Button {
                                    Haptics.medium()
                                    if isArtistPlaying {
                                        playerStore.togglePlayPause()
                                    } else if let first = info.popularTracks.first {
                                        Task {
                                            await playerStore.playTrack(
                                                first,
                                                queueContext: info.popularTracks,
                                                contextName: info.name
                                            )
                                        }
                                    }
                                } label: {
                                    Image(systemName: isArtistPlaying ? "pause.fill" : "play.fill")
                                        .font(.title2.bold())
                                        .foregroundStyle(.black)
                                        .frame(width: 52, height: 52)
                                        .background(AtmospherePalette.primaryText, in: Circle())
                                        .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
                                }
                                .buttonStyle(.plain)
                            }
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)
                        }

                        // Popular Tracks
                        if !info.popularTracks.isEmpty {
                            VStack(alignment: .leading, spacing: 10) {
                                SectionHeader(title: "Популярное")
                                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                                ForEach(Array(info.popularTracks.prefix(8).enumerated()), id: \.element.id) { idx, track in
                                    Button {
                                        Haptics.light()
                                        Task {
                                            await playerStore.playTrack(
                                                track,
                                                queueContext: info.popularTracks,
                                                contextName: info.name
                                            )
                                        }
                                    } label: {
                                        HStack(spacing: 12) {
                                            Text("\(idx + 1)")
                                                .font(.subheadline.monospacedDigit().weight(.semibold))
                                                .foregroundStyle(playerStore.currentTrack?.id == track.id ? Color.flowlySpotifyGreen : .white.opacity(0.6))
                                                .frame(width: 20, alignment: .center)

                                            TrackRowView(track: track)
                                        }
                                        .padding(.horizontal, 18)
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }

                        if !info.albums.isEmpty {
                            ReleaseCarousel(title: "Альбомы", releases: info.albums)
                        }

                        if !info.singles.isEmpty {
                            ReleaseCarousel(title: "Синглы", releases: info.singles)
                        }

                        if !info.similarArtists.isEmpty {
                            VStack(alignment: .leading, spacing: 12) {
                                SectionHeader(title: "Похожие артисты")
                                    .padding(.horizontal, AtmosphereSpacing.pageMargin)

                                ScrollView(.horizontal, showsIndicators: false) {
                                    HStack(spacing: 14) {
                                        ForEach(info.similarArtists, id: \.id) { sim in
                                            NavigationLink {
                                                ArtistDetailView(artistName: sim.name)
                                            } label: {
                                                VStack(spacing: 8) {
                                                    CachedAsyncImage(url: URL(string: sim.artworkUrl ?? ""), targetSize: CGSize(width: 96, height: 96)) {
                                                        Color.white.opacity(0.1)
                                                    }
                                                    .frame(width: 96, height: 96)
                                                    .clipShape(Circle())

                                                    Text(sim.name)
                                                        .font(.caption.weight(.semibold))
                                                        .foregroundStyle(.white)
                                                        .lineLimit(1)
                                                }
                                                .frame(width: 96)
                                            }
                                            .buttonStyle(.plain)
                                        }
                                    }
                                    .padding(.horizontal, 18)
                                }
                            }
                        }
                    }
                    .padding(.bottom, 100)
                }
                .atmosphereScrollTracking($scrollOffset)
                .ignoresSafeArea(edges: .top)
            } else {
                ContentUnavailableView("Артист не найден", systemImage: "person.slash")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
        .task(id: artistName) {
            isLoading = true
            info = await playerStore.loadArtistInfo(name: artistName)
            isLoading = false
        }
    }
}

#Preview {
    let engine = AudioEngineManager()
    let store = PlayerStore(audioEngine: engine)
    return NavigationStack {
        ArtistDetailView(artistName: "Radiohead")
    }
    .environment(store)
    .preferredColorScheme(.dark)
}

private struct ReleaseCarousel: View {
    let title: String
    let releases: [FfiArtistRelease]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: title)
                .padding(.horizontal, AtmosphereSpacing.pageMargin)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(releases.prefix(15), id: \.id) { rel in
                        NavigationLink {
                            AlbumDetailView(release: rel)
                        } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                CachedAsyncImage(url: URL(string: rel.artworkUrl), targetSize: CGSize(width: 144, height: 144)) {
                                    Color.white.opacity(0.08)
                                }
                                .frame(width: 144, height: 144)
                                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

                                Text(rel.title)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .lineLimit(1)

                                if let year = rel.year {
                                    Text(String(year))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            .frame(width: 144, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }
}

struct AlbumDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    let release: FfiArtistRelease

    @State private var tracks: [FfiTrack] = []
    @State private var isLoading = true
    @State private var scrollOffset: CGFloat = 0

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .cover,
                intensity: .medium,
                coverPalette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor,
                artworkSource: URL(string: release.artworkUrl).map { .url($0) } ?? .none,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: false,
                scrollAttenuation: AtmosphereScrollMath.attenuation(for: scrollOffset)
            )

            ScrollView(showsIndicators: false) {
                VStack(spacing: 18) {
                    VStack(spacing: 12) {
                        CachedAsyncImage(url: URL(string: release.artworkUrl), targetSize: CGSize(width: 220, height: 220)) {
                            AtmospherePalette.surface
                        }
                        .frame(width: 220, height: 220)
                        .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusLg, style: .continuous)
                                .stroke(.white.opacity(0.12), lineWidth: 0.6)
                        }
                        .shadow(color: .black.opacity(0.55), radius: 24, y: 14)

                        Text(release.title)
                            .font(AtmosphereTypography.editorialSerif(size: 28, weight: .regular, italic: false))
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, AtmosphereSpacing.pageMargin)

                        if let year = release.year {
                            Text("\(String(year)) • \(tracks.count) треков")
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }

                        if let first = tracks.first {
                            Button {
                                Haptics.medium()
                                Task {
                                    await playerStore.playTrack(
                                        first,
                                        queueContext: tracks,
                                        contextName: release.title
                                    )
                                }
                            } label: {
                                Label("Слушать", systemImage: "play.fill")
                                    .font(AtmosphereTypography.ui(size: 14, weight: .semibold))
                                    .foregroundStyle(.black)
                                    .padding(.horizontal, 28)
                                    .padding(.vertical, 11)
                                    .background(AtmospherePalette.primaryText, in: Capsule())
                            }
                            .buttonStyle(.plain)
                            .padding(.top, 4)
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.top, 16)

                    if isLoading {
                        ProgressView("Загружаем треки…")
                            .tint(playerStore.effectiveAccentColor)
                            .padding(.top, 24)
                    } else {
                        LazyVStack(spacing: 4) {
                            ForEach(Array(tracks.enumerated()), id: \.element.id) { idx, track in
                                Button {
                                    Haptics.light()
                                    Task {
                                        await playerStore.playTrack(
                                            track,
                                            queueContext: tracks,
                                            contextName: release.title
                                        )
                                    }
                                } label: {
                                    TrackRowView(track: track, rank: idx + 1)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    }
                }
                .padding(.bottom, AtmosphereSpacing.dockClearance)
            }
            .atmosphereScrollTracking($scrollOffset)
        }
        .navigationTitle(release.title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
        .task(id: release.id) {
            isLoading = true
            tracks = await playerStore.loadAlbumTracks(albumId: release.id)
            isLoading = false
        }
    }
}

#Preview {
    let engine = AudioEngineManager()
    let store = PlayerStore(audioEngine: engine)
    return NavigationStack {
        ArtistDetailView(artistName: "Radiohead")
    }
    .environment(store)
    .preferredColorScheme(.dark)
}
