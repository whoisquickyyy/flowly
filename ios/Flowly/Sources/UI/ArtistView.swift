import SwiftUI

struct ArtistDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    let artistName: String

    @State private var info: FfiArtistInfo?
    @State private var isLoading = true

    var body: some View {
        ScrollView(showsIndicators: false) {
            if isLoading {
                ProgressView("Загружаем артиста…")
                    .padding(.top, 80)
            } else if let info {
                VStack(alignment: .leading, spacing: 22) {
                    // Header Banner
                    ZStack(alignment: .bottomLeading) {
                        AsyncImage(url: URL(string: info.artworkUrl ?? "")) { phase in
                            if let img = phase.image {
                                img.resizable().scaledToFill()
                            } else {
                                Color.white.opacity(0.08)
                            }
                        }
                        .frame(height: 260)
                        .frame(maxWidth: .infinity)
                        .clipped()
                        .overlay {
                            LinearGradient(
                                colors: [.clear, .black.opacity(0.4), .black],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        }

                        VStack(alignment: .leading, spacing: 6) {
                            Text(info.name)
                                .font(.system(size: 34, weight: .bold))
                                .foregroundStyle(.white)

                            if let listeners = info.monthlyListeners {
                                Text("\(listeners.formatted()) слушателей в месяц")
                                    .font(.subheadline)
                                    .foregroundStyle(.white.opacity(0.75))
                            }
                        }
                        .padding(20)
                    }

                    if !info.popularTracks.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            Text("Популярное")
                                .font(.title3.bold())
                                .padding(.horizontal, 16)

                            ForEach(info.popularTracks.prefix(8), id: \.id) { track in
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
                                    TrackRowView(track: track)
                                        .padding(.horizontal, 16)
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
                            Text("Похожие артисты")
                                .font(.title3.bold())
                                .padding(.horizontal, 16)

                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 14) {
                                    ForEach(info.similarArtists, id: \.id) { sim in
                                        NavigationLink {
                                            ArtistDetailView(artistName: sim.name)
                                        } label: {
                                            VStack(spacing: 8) {
                                                AsyncImage(url: URL(string: sim.artworkUrl ?? "")) { phase in
                                                    if let img = phase.image {
                                                        img.resizable().scaledToFill()
                                                    } else {
                                                        Color.white.opacity(0.1)
                                                    }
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
                                .padding(.horizontal, 16)
                            }
                        }
                    }
                }
                .padding(.bottom, 100)
            } else {
                ContentUnavailableView("Артист не найден", systemImage: "person.slash")
                    .padding(.top, 80)
            }
        }
        .background(FlowlyTokens.background.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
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
            Text(title)
                .font(.title3.bold())
                .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(releases.prefix(15), id: \.id) { rel in
                        NavigationLink {
                            AlbumDetailView(release: rel)
                        } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                AsyncImage(url: URL(string: rel.artworkUrl)) { phase in
                                    if let img = phase.image {
                                        img.resizable().scaledToFill()
                                    } else {
                                        Color.white.opacity(0.08)
                                    }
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

    var body: some View {
        List {
            Section {
                VStack(spacing: 12) {
                    AsyncImage(url: URL(string: release.artworkUrl)) { phase in
                        if let img = phase.image {
                            img.resizable().scaledToFill()
                        } else {
                            Color.white.opacity(0.1)
                        }
                    }
                    .frame(width: 210, height: 210)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .shadow(color: .black.opacity(0.45), radius: 18, y: 10)

                    Text(release.title)
                        .font(.title2.bold())
                        .multilineTextAlignment(.center)

                    if let year = release.year {
                        Text("\(String(year)) • \(tracks.count) треков")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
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
                                .font(.headline)
                                .padding(.horizontal, 28)
                                .padding(.vertical, 10)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(playerStore.effectiveAccentColor)
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 8)
                .listRowBackground(Color.clear)
            }

            if isLoading {
                ProgressView("Загружаем треки…")
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
            } else {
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
                    .listRowBackground(Color.clear)
                }
            }
        }
        .listStyle(.plain)
        .background(FlowlyTokens.background.ignoresSafeArea())
        .navigationTitle(release.title)
        .navigationBarTitleDisplayMode(.inline)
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
