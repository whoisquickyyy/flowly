import SwiftUI

// MARK: - Reusable Avatar with Role Ring

struct FlowlyAvatarView: View {
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(PlayerStore.self) private var playerStore
    let size: CGFloat
    var showRing: Bool = true

    private var initial: String {
        if let name = flowlyAccount.profile?.username, !name.isEmpty {
            return String(name.prefix(1).uppercased())
        }
        if let ymName = playerStore.accountName, !ymName.isEmpty {
            return String(ymName.prefix(1).uppercased())
        }
        return "F"
    }

    var body: some View {
        ZStack {
            if let url = flowlyAccount.avatarUrl {
                AsyncImage(url: url) { phase in
                    if let img = phase.image {
                        img.resizable().scaledToFill()
                    } else {
                        fallbackCircle
                    }
                }
            } else {
                fallbackCircle
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .overlay {
            if showRing {
                Circle()
                    .stroke(
                        LinearGradient(
                            colors: flowlyAccount.roleRingColors,
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        ),
                        lineWidth: size > 50 ? 2.5 : 1.5
                    )
            }
        }
    }

    private var fallbackCircle: some View {
        Circle()
            .fill(
                LinearGradient(
                    colors: [playerStore.effectiveAccentColor, Color.purple.opacity(0.85)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
            )
            .overlay {
                Text(initial)
                    .font(.system(size: size * 0.42, weight: .bold))
                    .foregroundStyle(.white)
            }
    }
}

// MARK: - Flowly Sidebar 2.0

struct ProfileDrawerView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(FlowlyConnectService.self) private var connectService
    @Environment(\.flowlyVisualStyle) private var visualStyle

    @Binding var isPresented: Bool
    @Binding var showSettings: Bool
    @Binding var showLoginSheet: Bool

    @State private var coordinator = PerformanceCoordinator.shared
    @State private var showProfile = false
    @State private var showStats = false
    @State private var showRecent = false
    @State private var showLiked = false
    @State private var showDownloads = false
    @State private var showConnect = false
    @State private var showFlowlyAuth = false
    @State private var showEQ = false
    @State private var selectedFriend: FlowlyFriendEntry?
    @State private var dragX: CGFloat = 0

    private var filteredFriends: [FlowlyFriendEntry] {
        let selfId = flowlyAccount.profile?.id
        return flowlyAccount.friends.filter { entry in
            guard let selfId, !selfId.isEmpty else { return true }
            return entry.profile.id != selfId
        }
    }

    var body: some View {
        GeometryReader { geo in
            let drawerWidth = min(geo.size.width * 0.84, 336)

            ZStack(alignment: .leading) {
                Color.black.opacity(visualStyle == .classic ? 0.68 : 0.56)
                    .ignoresSafeArea()
                    .onTapGesture {
                        closeDrawer()
                    }

                VStack(alignment: .leading, spacing: 0) {
                    ScrollView(showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 22) {
                            profileHeaderCard

                            sidebarSection("Моя музыка") {
                                sidebarRow(
                                    icon: "clock.arrow.circlepath",
                                    title: "Недавние",
                                    trailing: playerStore.history.isEmpty ? nil : "\(playerStore.history.count)"
                                ) {
                                    showRecent = true
                                }
                                hairlineDivider
                                sidebarRow(
                                    icon: "heart",
                                    title: "Любимые треки",
                                    trailing: playerStore.displayedLikedCount > 0 ? "\(playerStore.displayedLikedCount)" : nil
                                ) {
                                    showLiked = true
                                }
                                hairlineDivider
                                sidebarRow(
                                    icon: "arrow.down.circle",
                                    title: "Загрузки",
                                    trailing: playerStore.offlineTrackPaths.isEmpty
                                        ? "0"
                                        : "\(playerStore.offlineTrackPaths.count) · \(playerStore.getOfflineDownloadsMb()) МБ"
                                ) {
                                    showDownloads = true
                                }
                                hairlineDivider
                                sidebarRow(
                                    icon: "chart.line.uptrend.xyaxis",
                                    title: "Статистика прослушивания",
                                    trailing: nil
                                ) {
                                    showStats = true
                                }
                            }

                            sidebarSection("Быстрые настройки") {
                                VStack(alignment: .leading, spacing: 10) {
                                    HStack(spacing: 12) {
                                        Image(systemName: "sparkles.rectangle.stack")
                                            .font(.system(size: 15, weight: .medium))
                                            .foregroundStyle(playerStore.brandAccentColor)
                                            .frame(width: 24)
                                        Text("Оформление")
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(AtmospherePalette.primaryText)
                                        Spacer()
                                        Text(coordinator.effectiveVisualStyle == .classic ? "Classic" : "Glass")
                                            .font(.caption2.weight(.semibold))
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                    }

                                    HStack(spacing: 6) {
                                        ForEach(FlowlyVisualMode.allCases) { mode in
                                            let isSelected = coordinator.visualMode == mode
                                            Button {
                                                Haptics.light()
                                                coordinator.visualMode = mode
                                            } label: {
                                                Text(shortModeLabel(mode))
                                                    .font(.caption.weight(isSelected ? .semibold : .medium))
                                                    .foregroundStyle(isSelected ? .white : AtmospherePalette.secondaryText)
                                                    .frame(maxWidth: .infinity)
                                                    .padding(.vertical, 7)
                                                    .background(
                                                        isSelected
                                                            ? playerStore.brandAccentColor.opacity(0.28)
                                                            : Color.white.opacity(0.05),
                                                        in: Capsule()
                                                    )
                                                    .overlay {
                                                        Capsule().stroke(
                                                            isSelected ? playerStore.brandAccentColor.opacity(0.6) : Color.white.opacity(0.09),
                                                            lineWidth: 0.6
                                                        )
                                                    }
                                            }
                                            .buttonStyle(.plain)
                                        }
                                    }
                                }
                                .padding(.vertical, 10)

                                hairlineDivider

                                sidebarRow(
                                    icon: "slider.vertical.3",
                                    title: "Эквалайзер и DSP",
                                    trailing: playerStore.eqEnabled ? "Вкл" : "Выкл"
                                ) {
                                    showEQ = true
                                }

                                hairlineDivider

                                Toggle(isOn: Binding(
                                    get: { playerStore.censorBypassEnabled },
                                    set: { _ in
                                        Haptics.light()
                                        playerStore.toggleCensorBypass()
                                    }
                                )) {
                                    HStack(spacing: 12) {
                                        Image(systemName: "checkmark.shield")
                                            .font(.system(size: 15, weight: .medium))
                                            .foregroundStyle(playerStore.censorBypassEnabled ? playerStore.brandAccentColor : AtmospherePalette.secondaryText)
                                            .frame(width: 24)
                                        Text("Flowly Uncut")
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(AtmospherePalette.primaryText)
                                    }
                                }
                                .tint(playerStore.brandAccentColor)
                                .padding(.vertical, 8)
                            }

                            sidebarSection("Flowly Connect") {
                                sidebarRow(
                                    icon: connectService.connectedDeviceName != nil ? "hifispeaker.2.fill" : "speaker.wave.2",
                                    title: connectService.connectedDeviceName ?? audioEngine.currentOutputDeviceName,
                                    trailing: connectService.connectedDeviceName != nil ? "Подключено" : "Устройства"
                                ) {
                                    showConnect = true
                                }

                                if !filteredFriends.isEmpty {
                                    hairlineDivider
                                    VStack(alignment: .leading, spacing: 10) {
                                        Text("Друзья и активность")
                                            .font(.caption.weight(.medium))
                                            .foregroundStyle(AtmospherePalette.secondaryText)

                                        ScrollView(.horizontal, showsIndicators: false) {
                                            HStack(spacing: 14) {
                                                ForEach(filteredFriends) { entry in
                                                    Button {
                                                        selectedFriend = entry
                                                    } label: {
                                                        VStack(spacing: 6) {
                                                            ZStack(alignment: .bottomTrailing) {
                                                                AsyncImage(url: URL(string: entry.profile.avatarUrl)) { phase in
                                                                    if let img = phase.image {
                                                                        img.resizable().scaledToFill()
                                                                    } else {
                                                                        Circle()
                                                                            .fill(Color.white.opacity(0.08))
                                                                            .overlay {
                                                                                Text(String(entry.profile.username.prefix(1).uppercased()))
                                                                                    .font(.subheadline.bold())
                                                                                    .foregroundStyle(.white)
                                                                            }
                                                                    }
                                                                }
                                                                .frame(width: 46, height: 46)
                                                                .clipShape(Circle())

                                                                if let np = entry.profile.nowPlaying {
                                                                    miniArtworkBadge(np.artwork)
                                                                }
                                                            }
                                                            Text(entry.profile.username)
                                                                .font(.caption2.weight(.medium))
                                                                .foregroundStyle(AtmospherePalette.primaryText.opacity(0.85))
                                                                .lineLimit(1)
                                                        }
                                                        .frame(width: 58)
                                                    }
                                                    .buttonStyle(.plain)
                                                }
                                            }
                                        }
                                    }
                                    .padding(.vertical, 8)
                                }
                            }

                            VStack(spacing: 0) {
                                sidebarRow(icon: "gearshape", title: "Настройки", trailing: nil) {
                                    closeDrawer()
                                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
                                        showSettings = true
                                    }
                                }
                            }

                            // Branded Atmosphere Footer
                            VStack(alignment: .leading, spacing: 3) {
                                HStack(spacing: 0) {
                                    Text("flowly")
                                        .font(.system(size: 18, weight: .bold))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text(".")
                                        .font(.system(size: 18, weight: .bold))
                                        .foregroundStyle(playerStore.brandAccentColor)
                                }
                                Text("Music is a feeling.")
                                    .font(AtmosphereTypography.editorialSerif(size: 14, weight: .regular, italic: true))
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                            }
                            .padding(.top, 4)
                            .padding(.bottom, 12)
                        }
                        .padding(.horizontal, 18)
                        .padding(.top, 16)
                        .padding(.bottom, 36)
                    }
                }
                .frame(width: drawerWidth)
                .frame(maxHeight: .infinity)
                .background {
                    ZStack(alignment: .topLeading) {
                        AtmospherePalette.oledBlack
                        if visualStyle == .glass {
                            RadialGradient(
                                colors: [
                                    playerStore.brandAccentColor.opacity(0.14),
                                    Color.clear
                                ],
                                center: .topLeading,
                                startRadius: 10,
                                endRadius: 280
                            )
                        }
                    }
                    .ignoresSafeArea()
                }
                .overlay(alignment: .trailing) {
                    Rectangle()
                        .fill(Color.white.opacity(0.09))
                        .frame(width: 0.6)
                        .ignoresSafeArea()
                }
                .offset(x: min(0, dragX))
                .gesture(
                    DragGesture(minimumDistance: 16)
                        .onChanged { value in
                            if value.translation.width < 0 {
                                dragX = value.translation.width
                            }
                        }
                        .onEnded { value in
                            if value.translation.width < -80 {
                                closeDrawer()
                            } else {
                                withAnimation(.spring(response: 0.28, dampingFraction: 0.85)) {
                                    dragX = 0
                                }
                            }
                        }
                )
            }
        }
        .sheet(isPresented: $showProfile) {
            ProfileDetailView(showSettings: $showSettings, showFlowlyAuth: $showFlowlyAuth)
        }
        .sheet(isPresented: $showStats) {
            ListeningStatsView()
        }
        .sheet(isPresented: $showRecent) {
            RecentHistoryView()
        }
        .sheet(isPresented: $showLiked) {
            NavigationStack {
                LikedTracksDetailView()
            }
        }
        .sheet(isPresented: $showDownloads) {
            SidebarDownloadsSheet()
        }
        .sheet(isPresented: $showConnect) {
            ConnectDevicesSheet()
                .presentationDetents([.medium, .large])
        }
        .sheet(isPresented: $showFlowlyAuth) {
            FlowlyAuthSheet()
        }
        .sheet(isPresented: $showEQ) {
            EqualizerSheet()
        }
        .sheet(item: $selectedFriend) { entry in
            FriendDetailSheet(entry: entry)
                .presentationDetents([.medium])
        }
    }

    @ViewBuilder
    private var profileHeaderCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button {
                Haptics.light()
                showProfile = true
            } label: {
                HStack(spacing: 12) {
                    FlowlyAvatarView(size: 48)
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 6) {
                            Text(flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : (playerStore.accountName ?? "Гость Flowly"))
                                .font(AtmosphereTypography.editorialSerif(size: 20, weight: .regular, italic: true))
                                .foregroundStyle(AtmospherePalette.primaryText)
                                .lineLimit(1)

                            if let badge = flowlyAccount.roleBadge {
                                Text(badge.label)
                                    .font(.caption2.weight(.bold))
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 2)
                                    .background(badge.color.opacity(0.2), in: Capsule())
                                    .foregroundStyle(badge.color)
                            }
                        }

                        if let tag = flowlyAccount.profile?.tag, !tag.isEmpty {
                            Text("@\(tag)")
                                .font(.caption)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                                .lineLimit(1)
                        } else {
                            Text("Открыть профиль")
                                .font(.caption)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(AtmospherePalette.secondaryText)
                }
                .padding(.vertical, 6)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if !flowlyAccount.isSignedIn {
                Button {
                    Haptics.light()
                    showFlowlyAuth = true
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "person.badge.plus")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(playerStore.brandAccentColor)
                        Text("Войти в Flowly ID")
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(AtmospherePalette.primaryText)
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                    .padding(.vertical, 8)
                    .padding(.horizontal, 12)
                    .background(AtmospherePalette.surface.opacity(0.8), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(Color.white.opacity(0.09), lineWidth: 0.6)
                    }
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func sidebarSection<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(AtmosphereTypography.editorialSerif(size: 18, weight: .regular, italic: true))
                .foregroundStyle(AtmospherePalette.primaryText)

            VStack(spacing: 0) {
                content()
            }
        }
    }

    private var hairlineDivider: some View {
        Rectangle()
            .fill(Color.white.opacity(0.09))
            .frame(height: 0.5)
    }

    private func shortModeLabel(_ mode: FlowlyVisualMode) -> String {
        switch mode {
        case .adaptive: return "Adaptive"
        case .glass: return "Glass"
        case .classic: return "Classic"
        }
    }

    private func closeDrawer() {
        withAnimation(.spring(response: 0.28, dampingFraction: 0.88)) {
            isPresented = false
        }
    }

    private func sidebarRow(icon: String, title: String, trailing: String?, action: @escaping () -> Void) -> some View {
        Button {
            Haptics.light()
            action()
        } label: {
            HStack(spacing: 12) {
                Image(systemName: icon)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(AtmospherePalette.primaryText.opacity(0.82))
                    .frame(width: 24)
                Text(title)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .lineLimit(1)
                Spacer()
                if let trailing {
                    Text(trailing)
                        .font(.caption)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .lineLimit(1)
                }
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(AtmospherePalette.secondaryText.opacity(0.7))
            }
            .padding(.vertical, 11)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func miniArtworkBadge(_ urlStr: String) -> some View {
        AsyncImage(url: URL(string: urlStr)) { phase in
            if let img = phase.image {
                img.resizable().scaledToFill()
            } else {
                Color.black
            }
        }
        .frame(width: 18, height: 18)
        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 4, style: .continuous)
                .stroke(.black, lineWidth: 1.5)
        }
    }
}

private struct SidebarDownloadsSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    private var downloadedTracks: [FfiTrack] {
        let offlineIds = Set(playerStore.offlineTrackPaths.keys)
        var seen = Set<String>()
        return (playerStore.likedTracks + playerStore.history).filter { track in
            offlineIds.contains(track.id) && seen.insert(track.id).inserted
        }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack {
                        Text("Загружено треков")
                            .foregroundStyle(AtmospherePalette.primaryText)
                        Spacer()
                        Text("\(playerStore.offlineTrackPaths.count) · \(playerStore.getOfflineDownloadsMb()) МБ")
                            .foregroundStyle(AtmospherePalette.secondaryText)
                    }
                    .listRowBackground(AtmospherePalette.surface)
                }

                if downloadedTracks.isEmpty {
                    Section {
                        Text("Загруженные офлайн-треки появятся здесь.")
                            .font(.subheadline)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .listRowBackground(AtmospherePalette.surface)
                    }
                } else {
                    Section("Офлайн-треки") {
                        ForEach(downloadedTracks, id: \.id) { track in
                            Button {
                                Task {
                                    await playerStore.playTrack(track, queueContext: downloadedTracks, contextName: "Загрузки")
                                }
                            } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(track.title)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                        .lineLimit(1)
                                    Text(track.artist)
                                        .font(.caption)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                        .lineLimit(1)
                                }
                            }
                            .listRowBackground(AtmospherePalette.surface)
                        }
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(AtmospherePalette.oledBlack)
            .navigationTitle("Загрузки")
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
}

// MARK: - Profile Screen (Screenshot 3)

struct ProfileDetailView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(\.dismiss) private var dismiss

    @Binding var showSettings: Bool
    @Binding var showFlowlyAuth: Bool
    @State private var showEditProfile = false

    private var recentArtists: [(name: String, artworkUrl: String)] {
        var seen = Set<String>()
        var result: [(String, String)] = []
        for track in playerStore.history + playerStore.likedTracks {
            let primary = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
            guard !primary.isEmpty, seen.insert(primary.lowercased()).inserted else { continue }
            result.append((primary, track.artworkUrl))
            if result.count >= 8 { break }
        }
        return result
    }

    var body: some View {
        NavigationStack {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 24) {
                    // Profile Header
                    VStack(alignment: .leading, spacing: 16) {
                        HStack(spacing: 16) {
                            FlowlyAvatarView(size: 88)

                            VStack(alignment: .leading, spacing: 6) {
                                Text(flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : (playerStore.accountName ?? "Гость Flowly"))
                                    .font(AtmosphereTypography.editorialSerif(size: 28, weight: .regular, italic: true))
                                    .foregroundStyle(AtmospherePalette.primaryText)
                                    .lineLimit(2)
                                    .minimumScaleFactor(0.76)

                                HStack(spacing: 8) {
                                    if let tag = flowlyAccount.profile?.tag {
                                        Text("#\(tag)")
                                            .font(.caption.weight(.semibold))
                                            .foregroundStyle(.white.opacity(0.65))
                                    }
                                    if let badge = flowlyAccount.roleBadge {
                                        Text(badge.label)
                                            .font(.caption2.weight(.bold))
                                            .padding(.horizontal, 8)
                                            .padding(.vertical, 3)
                                            .background(badge.color.opacity(0.22), in: Capsule())
                                            .foregroundStyle(badge.color)
                                    }
                                }

                                if let status = flowlyAccount.profile?.customStatus, !status.isEmpty {
                                    Text(status)
                                        .font(.caption)
                                        .foregroundStyle(.white.opacity(0.75))
                                } else {
                                    Text("\(playerStore.playlists.count) плейлистов · \(playerStore.displayedLikedCount) любимых")
                                        .font(.caption)
                                        .foregroundStyle(.white.opacity(0.65))
                                }
                            }
                            Spacer()
                        }

                        // Action Buttons
                        HStack(spacing: 12) {
                            Button {
                                if flowlyAccount.isSignedIn {
                                    showEditProfile = true
                                } else {
                                    showFlowlyAuth = true
                                }
                            } label: {
                                Text(flowlyAccount.isSignedIn ? "Изменить" : "Войти в Flowly")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 18)
                                    .padding(.vertical, 8)
                                    .flowlyGlass(in: Capsule())
                            }

                            Button {
                                dismiss()
                                DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
                                    showSettings = true
                                }
                            } label: {
                                Image(systemName: "gearshape")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .frame(width: 40, height: 40)
                                    .flowlyGlass(in: Circle(), interactive: true)
                            }
                            .accessibilityLabel("Настройки")

                            Spacer()
                        }
                        .flowlyGlassContainer(spacing: 12)
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .padding(.top, 16)

                    // Playlists
                    if !playerStore.playlists.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            SectionHeader(title: "Плейлисты")

                            VStack(spacing: 8) {
                                ForEach(playerStore.playlists, id: \.id) { playlist in
                                    Button {
                                        if let first = playlist.tracks.first {
                                            Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
                                            dismiss()
                                        }
                                    } label: {
                                        HStack(spacing: 12) {
                                            PlaylistArtworkView(playlist: playlist, size: 52, cornerRadius: AtmosphereSpacing.radiusSm)
                                            VStack(alignment: .leading, spacing: 3) {
                                                Text(playlist.title)
                                                    .font(AtmosphereTypography.bodyMedium)
                                                    .foregroundStyle(AtmospherePalette.primaryText)
                                                    .lineLimit(1)
                                                Text("\(playlist.tracks.count.formatted()) треков · \(flowlyAccount.displayUsername)")
                                                    .font(AtmosphereTypography.metadata)
                                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                                    .lineLimit(1)
                                            }
                                            Spacer()
                                            Image(systemName: "play.fill")
                                                .font(.caption)
                                                .foregroundStyle(AtmospherePalette.mutedText)
                                        }
                                        .padding(.vertical, 4)
                                        .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                        .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    }

                    // Recent Artists
                    if !recentArtists.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            SectionHeader(title: "Недавние исполнители")

                            VStack(spacing: 10) {
                                ForEach(recentArtists, id: \.name) { artist in
                                    NavigationLink {
                                        ArtistDetailView(artistName: artist.name)
                                    } label: {
                                        HStack(spacing: 12) {
                                            AsyncImage(url: URL(string: artist.artworkUrl)) { phase in
                                                if let img = phase.image {
                                                    img.resizable().scaledToFill()
                                                } else {
                                                    Color.white.opacity(0.1)
                                                }
                                            }
                                            .frame(width: 52, height: 52)
                                            .clipShape(Circle())

                                            Text(artist.name)
                                                .font(.subheadline.weight(.semibold))
                                                .foregroundStyle(.white)

                                            Spacer()

                                            Image(systemName: "chevron.right")
                                                .font(.caption.bold())
                                                .foregroundStyle(.white.opacity(0.4))
                                        }
                                        .padding(6)
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                        .padding(.horizontal, FlowlyTokens.pageMargin)
                    }
                }
                .padding(.bottom, 32)
            }
            .background {
                AtmosphereBackground(
                    mode: .auto,
                    intensity: .medium,
                    coverPalette: flowlyAccount.roleRingColors,
                    accent: playerStore.brandAccentColor,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )
            }
            .navigationTitle("Профиль")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
            .sheet(isPresented: $showEditProfile) {
                EditFlowlyProfileSheet()
            }
        }
    }
}

// MARK: - Edit Profile, Stats, Recent, Auth, Plan, Friend Sheets

private struct EditFlowlyProfileSheet: View {
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(\.dismiss) private var dismiss

    @State private var username = ""
    @State private var avatarUrl = ""
    @State private var customStatus = ""

    var body: some View {
        NavigationStack {
            Form {
                Section("Профиль Flowly") {
                    TextField("Имя пользователя", text: $username)
                    TextField("URL аватарки", text: $avatarUrl)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                    TextField("Статус", text: $customStatus)
                }
            }
            .navigationTitle("Изменить профиль")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Отмена") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Сохранить") {
                        Task {
                            await flowlyAccount.updateProfile(username: username, avatarUrl: avatarUrl, customStatus: customStatus)
                            dismiss()
                        }
                    }
                    .disabled(username.trimmingCharacters(in: .whitespaces).isEmpty || flowlyAccount.isLoading)
                }
            }
            .onAppear {
                username = flowlyAccount.profile?.username ?? ""
                avatarUrl = flowlyAccount.profile?.avatarUrl ?? ""
                customStatus = flowlyAccount.profile?.customStatus ?? ""
            }
        }
    }
}

struct FlowlyAuthSheet: View {
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    @State private var isSignUp = false
    @State private var email = ""
    @State private var password = ""
    @State private var username = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Режим", selection: $isSignUp) {
                        Text("Вход").tag(false)
                        Text("Регистрация").tag(true)
                    }
                    .pickerStyle(.segmented)
                }

                Section("Аккаунт Flowly") {
                    if isSignUp {
                        TextField("Никнейм", text: $username)
                    }
                    TextField("Email", text: $email)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                    SecureField("Пароль", text: $password)
                }

                if let err = flowlyAccount.errorMessage {
                    Section {
                        Text(err).foregroundStyle(.red)
                    }
                }

                Section {
                    Button {
                        Task {
                            if isSignUp {
                                await flowlyAccount.signUp(email: email, password: password, username: username)
                            } else {
                                await flowlyAccount.signIn(email: email, password: password)
                            }
                            if flowlyAccount.isSignedIn {
                                dismiss()
                            }
                        }
                    } label: {
                        HStack {
                            Spacer()
                            if flowlyAccount.isLoading {
                                ProgressView()
                            } else {
                                Text(isSignUp ? "Создать аккаунт" : "Войти")
                                    .bold()
                            }
                            Spacer()
                        }
                    }
                    .tint(playerStore.effectiveAccentColor)
                    .disabled(email.isEmpty || password.count < 6 || flowlyAccount.isLoading)
                }
            }
            .navigationTitle("Flowly ID")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Закрыть") { dismiss() }
                }
            }
        }
    }
}

struct ListeningStatsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(\.dismiss) private var dismiss

    private var listeningMinutes: Int {
        max(flowlyAccount.profile?.totalMinutes ?? 0, playerStore.localListeningMinutes)
    }

    private var hasListeningStats: Bool {
        listeningMinutes > 0 || !playerStore.history.isEmpty
    }

    private struct ArtistStatEntry: Identifiable {
        let id: String
        let rank: Int
        let name: String
        let share: Double
        let label: String
        let artworkUrl: String
    }

    private func isUnknownArtist(_ raw: String) -> Bool {
        let norm = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return norm.isEmpty || norm == "unknown artist" || norm == "unknown" || norm == "неизвестный исполнитель"
    }

    /// Real artist breakdown derived from Flowly account topArtists or actual listening history.
    private var topArtistEntries: [ArtistStatEntry] {
        let pool = playerStore.history + playerStore.likedTracks
        if let topArtists = flowlyAccount.profile?.topArtists {
            let valid = topArtists.filter { !isUnknownArtist($0) }
            if !valid.isEmpty {
                let total = max(valid.count, 1)
                return valid.enumerated().map { idx, name in
                    let art = pool.first(where: { $0.artist.localizedCaseInsensitiveContains(name) })?.artworkUrl ?? ""
                    let share = max(0.25, Double(total - idx) / Double(total))
                    return ArtistStatEntry(
                        id: name,
                        rank: idx + 1,
                        name: name,
                        share: share,
                        label: "Топ \(idx + 1) · Flowly ID",
                        artworkUrl: art
                    )
                }
            }
        }

        var counts: [String: (count: Int, art: String)] = [:]
        for track in playerStore.history {
            let primary = track.artist.split(separator: ",").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? track.artist
            guard !isUnknownArtist(primary) else { continue }
            let existing = counts[primary] ?? (0, track.artworkUrl)
            counts[primary] = (existing.count + 1, existing.art.isEmpty ? track.artworkUrl : existing.art)
        }
        let sorted = counts.sorted { $0.value.count > $1.value.count }.prefix(5)
        let maxCount = max(sorted.first?.value.count ?? 1, 1)
        return sorted.enumerated().map { idx, item in
            ArtistStatEntry(
                id: item.key,
                rank: idx + 1,
                name: item.key,
                share: Double(item.value.count) / Double(maxCount),
                label: "\(item.value.count.formatted()) треков",
                artworkUrl: item.value.art
            )
        }
    }

    var body: some View {
        NavigationStack {
            ZStack {
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: .medium,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.brandAccentColor,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )

                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 26) {
                        Text("Статистика")
                            .font(AtmosphereTypography.pageTitle)
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .padding(.top, 4)

                        // Section 1: Actual Listening
                        VStack(alignment: .leading, spacing: 10) {
                            Text("ПРОСЛУШИВАНИЕ")
                                .font(AtmosphereTypography.eyebrow)
                                .tracking(1.4)
                                .foregroundStyle(AtmospherePalette.secondaryText)

                            if hasListeningStats {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(listeningMinutes.formatted())
                                        .font(AtmosphereTypography.statDisplay)
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                        .monospacedDigit()
                                    Text("минут музыки · \(playerStore.history.count.formatted()) треков в истории")
                                        .font(AtmosphereTypography.body)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            } else {
                                VStack(alignment: .leading, spacing: 6) {
                                    Text("Пока нет прослушиваний")
                                        .font(AtmosphereTypography.editorialSerif(size: 22))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text("Включи любой трек или «Мою волну», чтобы здесь появилась реальная статистика.")
                                        .font(AtmosphereTypography.body)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                                .padding(.vertical, 6)
                            }
                        }

                        Divider().overlay(.white.opacity(0.08))

                        // Section 2: Library Overview (strictly separated from listening history)
                        VStack(alignment: .leading, spacing: 12) {
                            Text("МЕДИАТЕКА")
                                .font(AtmosphereTypography.eyebrow)
                                .tracking(1.4)
                                .foregroundStyle(AtmospherePalette.secondaryText)

                            HStack(spacing: 24) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(playerStore.displayedLikedCount.formatted())
                                        .font(AtmosphereTypography.editorialSerif(size: 26))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text("любимых")
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(playerStore.playlists.count.formatted())
                                        .font(AtmosphereTypography.editorialSerif(size: 26))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text("плейлистов")
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(playerStore.offlineTrackPaths.count.formatted())
                                        .font(AtmosphereTypography.editorialSerif(size: 26))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text("оффлайн")
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                            }
                        }

                        if !topArtistEntries.isEmpty {
                            Divider().overlay(.white.opacity(0.08))

                            VStack(alignment: .leading, spacing: 14) {
                                SectionHeader(title: "Топ артисты")

                                VStack(spacing: 14) {
                                    ForEach(topArtistEntries) { entry in
                                        VStack(spacing: 6) {
                                            HStack(spacing: 12) {
                                                Text("\(entry.rank)")
                                                    .font(.subheadline.weight(.semibold).monospacedDigit())
                                                    .foregroundStyle(entry.rank == 1 ? playerStore.brandAccentColor : AtmospherePalette.mutedText)
                                                    .frame(width: 18, alignment: .leading)

                                                CachedAsyncImage(url: URL(string: entry.artworkUrl), targetSize: CGSize(width: 42, height: 42)) {
                                                    AtmospherePalette.surface
                                                        .overlay {
                                                            Image(systemName: "person.fill")
                                                                .font(.caption)
                                                                .foregroundStyle(AtmospherePalette.mutedText)
                                                        }
                                                }
                                                .frame(width: 42, height: 42)
                                                .clipShape(Circle())

                                                VStack(alignment: .leading, spacing: 2) {
                                                    Text(entry.name)
                                                        .font(AtmosphereTypography.bodyMedium)
                                                        .foregroundStyle(AtmospherePalette.primaryText)
                                                        .lineLimit(1)
                                                    Text(entry.label)
                                                        .font(AtmosphereTypography.metadata)
                                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                                        .lineLimit(1)
                                                }

                                                Spacer()
                                            }

                                            GeometryReader { geo in
                                                ZStack(alignment: .leading) {
                                                    Capsule().fill(.white.opacity(0.07))
                                                    Capsule()
                                                        .fill(entry.rank == 1 ? playerStore.brandAccentColor : AtmospherePalette.primaryText.opacity(0.45))
                                                        .frame(width: max(8, geo.size.width * entry.share))
                                                }
                                            }
                                            .frame(height: 3)
                                            .padding(.leading, 30)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.bottom, 36)
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                        .foregroundStyle(AtmospherePalette.primaryText)
                }
            }
        }
        .preferredColorScheme(.dark)
    }
}

private struct RecentHistoryView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if playerStore.history.isEmpty {
                    ContentUnavailableView(
                        "История пуста",
                        systemImage: "clock",
                        description: Text("Прослушанные в этой сессии треки появятся здесь")
                    )
                } else {
                    ScrollView(showsIndicators: false) {
                        VStack(spacing: 6) {
                            ForEach(Array(playerStore.history.reversed().enumerated()), id: \.offset) { _, track in
                                SwipeableTrackRow(
                                    track: track,
                                    queueContext: playerStore.history.reversed(),
                                    onNavigateArtist: { _ in },
                                    onToast: { _ in }
                                )
                            }
                        }
                        .padding(.horizontal, FlowlyTokens.pageMargin)
                        .padding(.vertical, 12)
                    }
                }
            }
            .navigationTitle("Недавние")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
        }
    }
}

private struct PlanStatusSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(\.dismiss) private var dismiss
    @Binding var showFlowlyAuth: Bool
    @Binding var showLoginSheet: Bool

    var body: some View {
        NavigationStack {
            List {
                Section("Flowly ID") {
                    HStack {
                        Text("Статус")
                        Spacer()
                        Text(flowlyAccount.roleBadge?.label ?? (flowlyAccount.isSignedIn ? "Слушатель" : "Не выполнен вход"))
                            .foregroundStyle(flowlyAccount.roleBadge?.color ?? .secondary)
                    }
                    if !flowlyAccount.isSignedIn {
                        Button("Войти в Flowly") {
                            dismiss()
                            showFlowlyAuth = true
                        }
                    }
                }

                Section("Яндекс Музыка") {
                    HStack {
                        Text("Аккаунт")
                        Spacer()
                        Text(playerStore.isAuthorized ? (playerStore.accountName ?? "Подключён") : "Не подключён")
                            .foregroundStyle(.secondary)
                    }
                    if !playerStore.isAuthorized {
                        Button("Подключить Яндекс Музыку") {
                            dismiss()
                            showLoginSheet = true
                        }
                    }
                }
            }
            .navigationTitle("Мой план")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
        }
    }
}

private struct FriendDetailSheet: View {
    let entry: FlowlyFriendEntry
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                AsyncImage(url: URL(string: entry.profile.avatarUrl)) { phase in
                    if let img = phase.image {
                        img.resizable().scaledToFill()
                    } else {
                        Circle().fill(.white.opacity(0.1))
                    }
                }
                .frame(width: 84, height: 84)
                .clipShape(Circle())

                Text("\(entry.profile.username)#\(entry.profile.tag)")
                    .font(.title3.bold())
                    .foregroundStyle(.white)

                if let np = entry.profile.nowPlaying {
                    HStack(spacing: 12) {
                        AsyncImage(url: URL(string: np.artwork)) { phase in
                            if let img = phase.image {
                                img.resizable().scaledToFill()
                            } else {
                                Color.white.opacity(0.1)
                            }
                        }
                        .frame(width: 48, height: 48)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Сейчас слушает")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Text(np.title)
                                .font(.subheadline.bold())
                            Text(np.artist)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                    }
                    .padding(12)
                    .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 14))
                    .padding(.horizontal, 20)
                } else {
                    Text("Сейчас ничего не играет")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }

                Spacer()
            }
            .padding(.top, 24)
            .navigationTitle("Друг")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Закрыть") { dismiss() }
                }
            }
        }
    }
}
