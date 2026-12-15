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

// MARK: - Left Slide-In Profile Drawer (Screenshot 2)

struct ProfileDrawerView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount

    @Binding var isPresented: Bool
    @Binding var showSettings: Bool
    @Binding var showLoginSheet: Bool

    @State private var showProfile = false
    @State private var showStats = false
    @State private var showRecent = false
    @State private var showFlowlyAuth = false
    @State private var showPlanSheet = false
    @State private var selectedFriend: FlowlyFriendEntry?
    @State private var dragX: CGFloat = 0

    var body: some View {
        GeometryReader { geo in
            let drawerWidth = min(geo.size.width * 0.84, 340)

            ZStack(alignment: .leading) {
                Color.black.opacity(0.55)
                    .ignoresSafeArea()
                    .onTapGesture {
                        closeDrawer()
                    }

                VStack(alignment: .leading, spacing: 0) {
                    ScrollView(showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 20) {
                            // Top Profile Card
                            Button {
                                Haptics.light()
                                showProfile = true
                            } label: {
                                HStack(spacing: 14) {
                                    FlowlyAvatarView(size: 52)
                                    VStack(alignment: .leading, spacing: 3) {
                                        Text(flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : (playerStore.accountName ?? "Гость Flowly"))
                                            .font(.title3.bold())
                                            .foregroundStyle(.white)
                                            .lineLimit(1)
                                        Text("Мой профиль")
                                            .font(.caption.weight(.medium))
                                            .foregroundStyle(.white.opacity(0.62))
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption.bold())
                                        .foregroundStyle(.white.opacity(0.45))
                                }
                                .padding(14)
                                .background(.white.opacity(0.07), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                                .overlay {
                                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                                        .stroke(.white.opacity(0.12), lineWidth: 0.6)
                                }
                            }
                            .buttonStyle(.plain)

                            if !flowlyAccount.isSignedIn {
                                Button {
                                    Haptics.light()
                                    showFlowlyAuth = true
                                } label: {
                                    HStack(spacing: 12) {
                                        Image(systemName: "person.badge.plus")
                                            .font(.body.weight(.semibold))
                                            .foregroundStyle(playerStore.effectiveAccentColor)
                                            .frame(width: 36, height: 36)
                                            .background(.white.opacity(0.08), in: Circle())
                                        VStack(alignment: .leading, spacing: 2) {
                                            Text("Войти в аккаунт Flowly")
                                                .font(.subheadline.weight(.semibold))
                                                .foregroundStyle(.white)
                                            Text("Аватар, профиль, друзья и статистика")
                                                .font(.caption)
                                                .foregroundStyle(.white.opacity(0.55))
                                        }
                                        Spacer()
                                    }
                                    .padding(12)
                                    .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                }
                                .buttonStyle(.plain)
                            }

                            // Plan / Status Row
                            Button {
                                Haptics.light()
                                showPlanSheet = true
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: "sparkles")
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(flowlyAccount.roleBadge?.color ?? playerStore.effectiveAccentColor)
                                        .frame(width: 28)

                                    Text("Мой план")
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(.white)

                                    Spacer()

                                    Text(flowlyAccount.roleBadge?.label ?? (playerStore.isAuthorized ? "Яндекс Музыка" : "Гость"))
                                        .font(.caption.weight(.semibold))
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 5)
                                        .background(.white.opacity(0.14), in: Capsule())
                                        .foregroundStyle(.white)
                                }
                                .padding(.vertical, 6)
                            }
                            .buttonStyle(.plain)

                            // Menu Items
                            VStack(spacing: 6) {
                                drawerRow(icon: "chart.line.uptrend.xyaxis", title: "Статистика прослушивания") {
                                    showStats = true
                                }
                                drawerRow(icon: "clock.arrow.circlepath", title: "Недавние") {
                                    showRecent = true
                                }
                                drawerRow(icon: "gearshape", title: "Настройки и конфиденциальность") {
                                    closeDrawer()
                                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
                                        showSettings = true
                                    }
                                }
                            }

                            Divider().overlay(.white.opacity(0.12))

                            // Friends / Activity Strip
                            VStack(alignment: .leading, spacing: 12) {
                                Text("Друзья и активность")
                                    .font(.subheadline.weight(.bold))
                                    .foregroundStyle(.white)

                                ScrollView(.horizontal, showsIndicators: false) {
                                    HStack(spacing: 14) {
                                        // Self
                                        Button {
                                            showProfile = true
                                        } label: {
                                            VStack(spacing: 6) {
                                                ZStack(alignment: .bottomTrailing) {
                                                    FlowlyAvatarView(size: 54)
                                                    if let track = playerStore.currentTrack {
                                                        miniArtworkBadge(track.artworkUrl)
                                                    }
                                                }
                                                Text(flowlyAccount.privateMode ? "Приватно" : "Вы")
                                                    .font(.caption2.weight(.semibold))
                                                    .foregroundStyle(.white)
                                                    .lineLimit(1)
                                            }
                                            .frame(width: 62)
                                        }
                                        .buttonStyle(.plain)

                                        ForEach(flowlyAccount.friends) { entry in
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
                                                                    .fill(.white.opacity(0.12))
                                                                    .overlay {
                                                                        Text(String(entry.profile.username.prefix(1).uppercased()))
                                                                            .font(.headline.bold())
                                                                            .foregroundStyle(.white)
                                                                    }
                                                            }
                                                        }
                                                        .frame(width: 54, height: 54)
                                                        .clipShape(Circle())

                                                        if let np = entry.profile.nowPlaying {
                                                            miniArtworkBadge(np.artwork)
                                                        }
                                                    }
                                                    Text(entry.profile.username)
                                                        .font(.caption2.weight(.medium))
                                                        .foregroundStyle(.white.opacity(0.85))
                                                        .lineLimit(1)
                                                }
                                                .frame(width: 62)
                                            }
                                            .buttonStyle(.plain)
                                        }
                                    }
                                }
                            }
                        }
                        .padding(.horizontal, 18)
                        .padding(.top, 18)
                        .padding(.bottom, 40)
                    }
                }
                .frame(width: drawerWidth)
                .frame(maxHeight: .infinity)
                .background {
                    LinearGradient(
                        colors: [Color(red: 0.10, green: 0.11, blue: 0.15), FlowlyTokens.background],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                    .ignoresSafeArea()
                }
                .overlay(alignment: .trailing) {
                    Rectangle()
                        .fill(.white.opacity(0.08))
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
        .sheet(isPresented: $showFlowlyAuth) {
            FlowlyAuthSheet()
        }
        .sheet(isPresented: $showPlanSheet) {
            PlanStatusSheet(showFlowlyAuth: $showFlowlyAuth, showLoginSheet: $showLoginSheet)
                .presentationDetents([.medium])
        }
        .sheet(item: $selectedFriend) { entry in
            FriendDetailSheet(entry: entry)
                .presentationDetents([.medium])
        }
    }

    private func closeDrawer() {
        withAnimation(.spring(response: 0.28, dampingFraction: 0.88)) {
            isPresented = false
        }
    }

    private func drawerRow(icon: String, title: String, action: @escaping () -> Void) -> some View {
        Button {
            Haptics.light()
            action()
        } label: {
            HStack(spacing: 14) {
                Image(systemName: icon)
                    .font(.body)
                    .foregroundStyle(.white.opacity(0.85))
                    .frame(width: 28)
                Text(title)
                    .font(.body.weight(.medium))
                    .foregroundStyle(.white)
                Spacer()
            }
            .padding(.vertical, 10)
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
        .frame(width: 20, height: 20)
        .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 5, style: .continuous)
                .stroke(.black, lineWidth: 1.5)
        }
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
                                    .font(.title2.bold())
                                    .foregroundStyle(.white)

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
                                    Text("\(playerStore.playlists.count) плейлистов · \(playerStore.likedTracks.count) любимых")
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
                            Text("Плейлисты")
                                .font(.title3.bold())
                                .foregroundStyle(.white)

                            VStack(spacing: 10) {
                                ForEach(playerStore.playlists, id: \.id) { playlist in
                                    Button {
                                        if let first = playlist.tracks.first {
                                            Task { await playerStore.playTrack(first, queueContext: playlist.tracks, contextName: playlist.title) }
                                            dismiss()
                                        }
                                    } label: {
                                        HStack(spacing: 12) {
                                            PlaylistArtworkView(playlist: playlist, size: 54, cornerRadius: 10)
                                            VStack(alignment: .leading, spacing: 3) {
                                                Text(playlist.title)
                                                    .font(.subheadline.weight(.semibold))
                                                    .foregroundStyle(.white)
                                                    .lineLimit(1)
                                                Text("\(playlist.tracks.count) треков · \(flowlyAccount.displayUsername)")
                                                    .font(.caption)
                                                    .foregroundStyle(.white.opacity(0.6))
                                            }
                                            Spacer()
                                            Image(systemName: "play.fill")
                                                .font(.caption)
                                                .foregroundStyle(.white.opacity(0.5))
                                        }
                                        .padding(8)
                                        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                        .padding(.horizontal, FlowlyTokens.pageMargin)
                    }

                    // Recent Artists
                    if !recentArtists.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Недавние исполнители")
                                .font(.title3.bold())
                                .foregroundStyle(.white)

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
                HomeDynamicBackdrop(
                    palette: flowlyAccount.roleRingColors,
                    accent: playerStore.effectiveAccentColor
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

private struct ListeningStatsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section("Сводка") {
                    HStack {
                        Label("Минут прослушано", systemImage: "headphones")
                        Spacer()
                        Text("\(flowlyAccount.profile?.totalMinutes ?? (playerStore.history.count * 3)) мин")
                            .foregroundStyle(.secondary)
                    }
                    HStack {
                        Label("Любимых треков", systemImage: "heart.fill")
                        Spacer()
                        Text("\(playerStore.likedTracks.count)")
                            .foregroundStyle(.secondary)
                    }
                    HStack {
                        Label("Плейлистов", systemImage: "music.note.list")
                        Spacer()
                        Text("\(playerStore.playlists.count)")
                            .foregroundStyle(.secondary)
                    }
                }

                if let topArtists = flowlyAccount.profile?.topArtists, !topArtists.isEmpty {
                    Section("Топ артисты (Flowly)") {
                        ForEach(topArtists, id: \.self) { artist in
                            Text(artist)
                        }
                    }
                }
            }
            .navigationTitle("Статистика")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
        }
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
