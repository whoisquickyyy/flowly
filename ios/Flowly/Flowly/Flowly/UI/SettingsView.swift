import SwiftUI

struct SettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(FlowlyConnectService.self) private var connectService
    @Environment(\.dismiss) private var dismiss

    @State private var showConnectSheet = false
    @State private var showStatsSheet = false
    @State private var searchText = ""

    private var qualitySummary: String {
        switch playerStore.audioQuality {
        case 0: return "Lossless FLAC"
        case 2: return "192 kbps"
        default: return "320 kbps"
        }
    }

    private var backdropSummary: String {
        playerStore.videoshotsEnabled ? "Atmosphere Motion" : "Atmosphere"
    }

    private var displayedMinutes: Int {
        max(flowlyAccount.profile?.totalMinutes ?? 0, playerStore.localListeningMinutes)
    }

    private var appVersionLabel: String {
        let ver = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
        let build = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"
        return "\(ver) (\(build))"
    }

    private func matchesSearch(_ keywords: String...) -> Bool {
        let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return true }
        return keywords.contains { $0.lowercased().contains(q) }
    }

    var body: some View {
        NavigationStack {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 24) {
                    // 1. Аккаунт (компактная карточка с реальными данными)
                    if matchesSearch("Аккаунт", "Flowly ID", "Яндекс Музыка", flowlyAccount.displayUsername, playerStore.accountName ?? "") {
                        settingsSection("Аккаунт") {
                            NavigationLink {
                                AccountSettingsView()
                            } label: {
                                HStack(spacing: 14) {
                                    Circle()
                                        .fill(playerStore.brandAccentColor.opacity(0.22))
                                        .frame(width: 44, height: 44)
                                        .overlay {
                                            Image(systemName: "person.fill")
                                                .font(.system(size: 18, weight: .medium))
                                                .foregroundStyle(playerStore.brandAccentColor)
                                        }

                                    VStack(alignment: .leading, spacing: 3) {
                                        Text(flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : "Flowly ID")
                                            .font(AtmosphereTypography.ui(size: 16, weight: .semibold))
                                            .foregroundStyle(AtmospherePalette.primaryText)
                                        Text(playerStore.isAuthorized ? "Яндекс Музыка: \(playerStore.accountName ?? "подключено")" : "Яндекс Музыка не подключена")
                                            .font(AtmosphereTypography.metadata)
                                            .foregroundStyle(AtmospherePalette.secondaryText)
                                            .lineLimit(1)
                                    }

                                    Spacer(minLength: 6)

                                    Image(systemName: "chevron.right")
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(AtmospherePalette.mutedText)
                                }
                                .padding(.vertical, 12)
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    // 2. Воспроизведение: качество, AutoMix, DSP
                    if matchesSearch("Воспроизведение", "Качество", "FLAC", "320", "192", "AutoMix", "Smart Mix", "Очередь", "DSP", "Эквалайзер", "EQ", "Экономия трафика", "Нормализация", "громкость", "LUFS") {
                        settingsSection("Воспроизведение") {
                            NavigationLink {
                                PlaybackSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "waveform.path.ecg",
                                    title: "Качество, AutoMix и DSP",
                                    subtitle: "\(qualitySummary) • \(playerStore.smartAutoMixEnabled ? "AutoMix" : "Обычное") • \(playerStore.eqEnabled ? playerStore.activeEqPresetName : "EQ выкл")"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            Toggle(isOn: Binding(
                                get: { playerStore.audioQuality == 2 },
                                set: { saveData in
                                    Haptics.light()
                                    playerStore.audioQuality = saveData ? 2 : 1
                                }
                            )) {
                                AtmosphereToggleLabel(
                                    icon: "chart.bar.fill",
                                    title: "Экономия трафика",
                                    subtitle: playerStore.audioQuality == 2 ? "192 kbps для новых треков" : "Выкл"
                                )
                            }
                            .tint(playerStore.brandAccentColor)
                            .padding(.vertical, 10)
                        }
                    }

                    // 3. Персонализация: Atmosphere, плеер, Motion, Lyrics, таб-бар, Haptics
                    if matchesSearch("Персонализация", "Atmosphere", "плеер", "Motion", "Видеошоты", "Lyrics", "Тексты", "таб-бар", "Haptics", "вибрации", "OLED") {
                        settingsSection("Персонализация") {
                            NavigationLink {
                                PlayerAppearanceSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "play.rectangle.fill",
                                    title: "Atmosphere, плеер и Motion",
                                    subtitle: "\(backdropSummary) • \(playerStore.videoshotsEnabled ? "Видеошоты вкл" : "Видеошоты выкл")"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            NavigationLink {
                                LyricsLookSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "quote.bubble.fill",
                                    title: "Тексты песен (Lyrics)",
                                    subtitle: "\(Int(playerStore.lyricsFontSize))pt • \(playerStore.lyricsGlowEnabled ? "Свечение вкл" : "Без свечения")"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            NavigationLink {
                                NavigationAndHapticsSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "square.grid.2x2.fill",
                                    title: "Оформление, таб-бар и Haptics",
                                    subtitle: "\(playerStore.oledModeEnabled ? "OLED" : "Стекло") • \(playerStore.showTabLabels ? "С подписями" : "Иконки") • Haptics \(playerStore.hapticsEnabled ? "вкл" : "выкл")"
                                )
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    // 4. Музыка и библиотека: Волна, загрузки, хранилище, статистика
                    if matchesSearch("Музыка", "библиотека", "Волна", "загрузки", "хранилище", "кеш", "статистика", "любимых") {
                        settingsSection("Музыка и библиотека") {
                            Button {
                                Haptics.light()
                                showStatsSheet = true
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "chart.line.uptrend.xyaxis",
                                    title: "Статистика прослушивания",
                                    subtitle: "\(displayedMinutes) мин • \(playerStore.displayedLikedCount) любимых"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            NavigationLink {
                                StorageSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "internaldrive.fill",
                                    title: "Загрузки и хранилище",
                                    subtitle: "Кеш \(playerStore.getAudioCacheMb()) МБ • Офлайн \(playerStore.getOfflineDownloadsMb()) МБ"
                                )
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    // 5. Приложение: приватность, Flowly Uncut, Connect, производительность
                    if matchesSearch("Приложение", "приватность", "Uncut", "цензуры", "Connect", "Устройства", "производительность", "AI") {
                        settingsSection("Приложение") {
                            Toggle(isOn: Binding(
                                get: { playerStore.censorBypassEnabled },
                                set: { _ in
                                    Haptics.light()
                                    playerStore.toggleCensorBypass()
                                }
                            )) {
                                AtmosphereToggleLabel(
                                    icon: "checkmark.shield.fill",
                                    title: "Flowly Uncut (обход цензуры)",
                                    subtitle: playerStore.censorBypassEnabled ? "Поиск оригинальных версий вкл" : "Выкл"
                                )
                            }
                            .tint(playerStore.brandAccentColor)
                            .padding(.vertical, 10)

                            AtmosphereHairline()

                            Toggle(isOn: Binding(
                                get: { flowlyAccount.privateMode },
                                set: { v in
                                    Haptics.light()
                                    flowlyAccount.privateMode = v
                                }
                            )) {
                                AtmosphereToggleLabel(
                                    icon: "eye.slash.fill",
                                    title: "Приватный режим",
                                    subtitle: flowlyAccount.privateMode ? "Скрыто от друзей" : "Выкл"
                                )
                            }
                            .tint(playerStore.brandAccentColor)
                            .padding(.vertical, 10)

                            AtmosphereHairline()

                            NavigationLink {
                                ContentPrivacySettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "hand.raised.fill",
                                    title: "Контент, AI-метки и приватность",
                                    subtitle: playerStore.aiTagsEnabled ? "AI-метки вкл" : "AI-метки выкл"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            Button {
                                Haptics.light()
                                showConnectSheet = true
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "antenna.radiowaves.left.and.right",
                                    title: "Flowly Connect",
                                    subtitle: connectService.connectedDeviceName ?? "Локальное воспроизведение"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            HStack(spacing: 12) {
                                Image(systemName: "gauge.with.dots.needle.33percent")
                                    .font(.system(size: 15, weight: .medium))
                                    .foregroundStyle(AtmospherePalette.secondaryText)
                                    .frame(width: 24, height: 24)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text("Режим производительности")
                                        .font(AtmosphereTypography.ui(size: 15, weight: .medium))
                                        .foregroundStyle(AtmospherePalette.primaryText)
                                    Text("Профиль: \(PerformanceCoordinator.shared.profile.rawValue) • \(PerformanceCoordinator.thermalLabel(for: PerformanceCoordinator.shared.thermalState))")
                                        .font(AtmosphereTypography.metadata)
                                        .foregroundStyle(AtmospherePalette.secondaryText)
                                }
                                Spacer()
                            }
                            .padding(.vertical, 10)
                        }
                    }

                    // 6. О Flowly: версия, GitHub, лицензии, скрытый Performance Lab
                    if matchesSearch("О Flowly", "версия", "GitHub", "лицензии", "Performance Lab") {
                        settingsSection("О Flowly") {
                            NavigationLink {
                                AboutSettingsView()
                            } label: {
                                AtmosphereSettingsRow(
                                    icon: "sparkles",
                                    title: "О приложении и лицензии",
                                    subtitle: "Версия \(appVersionLabel) • Atmosphere"
                                )
                            }
                            .buttonStyle(.plain)

                            AtmosphereHairline()

                            if let repoURL = URL(string: "https://github.com/whoisquickyyy/flowly") {
                                Link(destination: repoURL) {
                                    AtmosphereSettingsRow(
                                        icon: "arrow.up.right.square",
                                        title: "GitHub проекта",
                                        subtitle: "github.com/whoisquickyyy/flowly"
                                    )
                                }
                            }
                        }
                    }

                    // Брендовый footer
                    VStack(spacing: 4) {
                        HStack(spacing: 0) {
                            Text("flowly")
                                .font(AtmosphereTypography.ui(size: 18, weight: .bold))
                                .foregroundStyle(AtmospherePalette.primaryText)
                            Text(".")
                                .font(AtmosphereTypography.ui(size: 18, weight: .bold))
                                .foregroundStyle(playerStore.brandAccentColor)
                        }
                        Text("Music is a feeling.")
                            .font(AtmosphereTypography.editorialSerif(size: 13, italic: true))
                            .foregroundStyle(AtmospherePalette.mutedText)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.top, 8)
                    .padding(.bottom, 28)
                }
                .padding(.top, 8)
            }
            .background(AtmospherePalette.oledBlack.ignoresSafeArea())
            .navigationTitle("Настройки")
            .navigationBarTitleDisplayMode(.large)
            .searchable(text: $searchText, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Поиск по настройкам")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                        .tint(AtmospherePalette.primaryText)
                }
            }
            .sheet(isPresented: $showConnectSheet) {
                ConnectDevicesSheet()
                    .presentationDetents([.medium, .large])
            }
            .sheet(isPresented: $showStatsSheet) {
                ListeningStatsView()
            }
        }
        .preferredColorScheme(.dark)
    }

    @ViewBuilder
    private func settingsSection<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(AtmosphereTypography.editorialSerif(size: 19, weight: .regular))
                .foregroundStyle(AtmospherePalette.primaryText)
                .padding(.bottom, 2)

            VStack(spacing: 0) {
                content()
            }
        }
        .padding(.horizontal, AtmosphereSpacing.pageMargin)
    }
}

private struct AtmosphereHairline: View {
    var body: some View {
        Rectangle()
            .fill(Color.white.opacity(0.08))
            .frame(height: 0.5)
            .padding(.leading, 36)
    }
}

private struct AtmosphereSettingsRow: View {
    let icon: String
    let title: String
    let subtitle: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: icon)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(AtmospherePalette.secondaryText)
                .frame(width: 24, height: 24)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(AtmosphereTypography.ui(size: 15, weight: .medium))
                    .foregroundStyle(AtmospherePalette.primaryText)
                Text(subtitle)
                    .font(AtmosphereTypography.metadata)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }

            Spacer(minLength: 6)

            Image(systemName: "chevron.right")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(AtmospherePalette.mutedText)
        }
        .padding(.vertical, 11)
        .contentShape(Rectangle())
    }
}

private struct AtmosphereToggleLabel: View {
    let icon: String
    let title: String
    let subtitle: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: icon)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(AtmospherePalette.secondaryText)
                .frame(width: 24, height: 24)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(AtmosphereTypography.ui(size: 15, weight: .medium))
                    .foregroundStyle(AtmospherePalette.primaryText)
                Text(subtitle)
                    .font(AtmosphereTypography.metadata)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }
        }
    }
}

// MARK: - Vitrine Card & Row Components (ModSettings.x style)

private struct VitrineSettingsGroup<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            content
        }
        .background(AtmospherePalette.surface.opacity(0.65), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                .stroke(.white.opacity(0.08), lineWidth: 0.5)
        }
        .padding(.horizontal, AtmosphereSpacing.pageMargin)
    }
}

private struct VitrineRowDivider: View {
    var body: some View {
        Rectangle()
            .fill(.white.opacity(0.07))
            .frame(height: 0.5)
            .padding(.leading, 50)
    }
}

private struct VitrineSettingsRow: View {
    let icon: String
    let tileColor: Color
    let title: String
    let subtitle: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: icon)
                .font(.system(size: 16, weight: .medium))
                .foregroundStyle(AtmospherePalette.primaryText.opacity(0.82))
                .frame(width: 24, height: 24)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(AtmosphereTypography.ui(size: 14, weight: .medium))
                    .foregroundStyle(AtmospherePalette.primaryText)
                Text(subtitle)
                    .font(AtmosphereTypography.metadata)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }

            Spacer(minLength: 6)

            Image(systemName: "chevron.right")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(AtmospherePalette.mutedText)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .frame(minHeight: 50)
        .contentShape(Rectangle())
    }
}

private struct SettingsQuickCard: View {
    let icon: String
    let title: String
    let subtitle: String
    let isActive: Bool
    let accent: Color
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 18, weight: .medium))
                    .foregroundStyle(isActive ? accent : AtmospherePalette.primaryText.opacity(0.85))

                Text(title)
                    .font(AtmosphereTypography.caption)
                    .foregroundStyle(AtmospherePalette.primaryText)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)

                Text(subtitle)
                    .font(.caption2)
                    .foregroundStyle(isActive ? accent : AtmospherePalette.secondaryText)
            }
            .frame(maxWidth: .infinity)
            .frame(height: 92)
            .padding(.horizontal, 6)
            .background(AtmospherePalette.surface.opacity(0.65), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusMd, style: .continuous)
                    .stroke(isActive ? accent.opacity(0.6) : .white.opacity(0.08), lineWidth: isActive ? 1.0 : 0.5)
            }
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Vitrine Player Settings (PlayerSettings.m style with Live Showcase)

private struct PlayerAppearanceSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore

    var body: some View {
        @Bindable var store = playerStore

        ScrollView(showsIndicators: false) {
            VStack(alignment: .leading, spacing: 18) {
                // Live Atmosphere Showcase
                VitrinePlayerShowcase(
                    track: playerStore.currentTrack,
                    artwork: playerStore.currentArtwork,
                    palette: playerStore.coverPalette,
                    videoshotsEnabled: playerStore.videoshotsEnabled,
                    oledEnabled: playerStore.oledModeEnabled,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    accent: playerStore.effectiveAccentColor
                )
                .padding(.horizontal, FlowlyTokens.pageMargin)
                .padding(.top, 8)

                // Toggles: Atmosphere Motion & Player
                VitrineSettingsGroup {
                    Toggle("Atmosphere Motion (видеообложки)", isOn: $store.videoshotsEnabled)
                        .tint(playerStore.effectiveAccentColor)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)

                    if playerStore.videoshotsEnabled {
                        VitrineRowDivider()

                        HStack {
                            Text("Источник видеообложек")
                                .font(.subheadline)
                                .foregroundStyle(.white)
                            Spacer()
                            Picker("Источник видеообложек", selection: $store.videoshotSourceOrder) {
                                Text("Яндекс → Apple").tag("ym_apple")
                                Text("Apple → Яндекс").tag("apple_ym")
                                Text("Только Яндекс").tag("ym_only")
                                Text("Только Apple").tag("apple_only")
                            }
                            .tint(playerStore.effectiveAccentColor)
                        }
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                    }

                    VitrineRowDivider()

                    Toggle("Follow the Cover (акцент от обложки)", isOn: $store.followCoverAccentEnabled)
                        .tint(playerStore.effectiveAccentColor)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)

                    VitrineRowDivider()

                    Toggle("Плёночное зерно", isOn: $store.atmosphereGrainEnabled)
                        .tint(playerStore.effectiveAccentColor)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)

                    VitrineRowDivider()

                    Toggle("Полоса прогресса в мини-плеере", isOn: $store.miniPlayerProgressBar)
                        .tint(playerStore.effectiveAccentColor)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)
                }
            }
            .padding(.bottom, 32)
        }
        .background {
            AtmosphereBackground(
                mode: playerStore.atmosphereMode,
                intensity: .low,
                coverPalette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor,
                oledEnabled: playerStore.oledModeEnabled,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: false
            )
        }
        .navigationTitle("Плеер и мини-плеер")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct VitrinePlayerShowcase: View {
    let track: FfiTrack?
    let artwork: UIImage?
    let palette: [Color]
    let videoshotsEnabled: Bool
    let oledEnabled: Bool
    let grainEnabled: Bool
    let accent: Color

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .cover,
                intensity: .high,
                coverPalette: palette,
                accent: accent,
                artworkSource: artwork.map { .uiImage($0) } ?? .none,
                oledEnabled: oledEnabled,
                grainEnabled: grainEnabled,
                showWaves: true
            )

            VStack(spacing: 12) {
                HStack(spacing: 14) {
                    Group {
                        if let artwork {
                            Image(uiImage: artwork)
                                .resizable()
                                .aspectRatio(contentMode: .fill)
                        } else {
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(.white.opacity(0.14))
                                .overlay {
                                    Image(systemName: "music.note")
                                        .font(.title2)
                                        .foregroundStyle(.white.opacity(0.6))
                                }
                        }
                    }
                    .frame(width: 76, height: 76)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .shadow(color: .black.opacity(0.35), radius: 12, y: 6)

                    VStack(alignment: .leading, spacing: 4) {
                        Text(track?.title ?? "Flowly Atmosphere")
                            .font(AtmosphereTypography.editorialSerif(size: 18, weight: .regular, italic: false))
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .lineLimit(1)
                        Text(track?.artist ?? "Единая сцена плеера")
                            .font(.subheadline)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)

                        HStack(spacing: 6) {
                            Image(systemName: videoshotsEnabled ? "play.rectangle.fill" : "sparkles")
                                .font(.caption2)
                            Text(videoshotsEnabled ? "ATMOSPHERE MOTION" : "ATMOSPHERE ARTWORK")
                                .font(.caption2.weight(.bold))
                        }
                        .foregroundStyle(accent)
                        .padding(.top, 2)
                    }

                    Spacer()
                }

                // Progress preview
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(.white.opacity(0.20))
                        Capsule()
                            .fill(.white)
                            .frame(width: geo.size.width * 0.42)
                    }
                }
                .frame(height: 4)

                HStack(spacing: 28) {
                    Image(systemName: "backward.fill")
                        .font(.body)
                        .foregroundStyle(.white.opacity(0.8))
                    Image(systemName: "pause.circle.fill")
                        .font(.system(size: 34))
                        .foregroundStyle(.white)
                    Image(systemName: "forward.fill")
                        .font(.body)
                        .foregroundStyle(.white.opacity(0.8))
                }
            }
            .padding(18)
        }
        .frame(height: 188)
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 26, style: .continuous)
                .stroke(.white.opacity(0.16), lineWidth: 0.8)
        }
        .shadow(color: .black.opacity(0.4), radius: 18, y: 10)
    }
}

// MARK: - Vitrine Lyrics Look Settings (LyricsLookSettings.m style with Live Preview)

private struct LyricsLookSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore

    private let presets: [(name: String, size: Double, dim: Double, glow: Bool, lift: Double)] = [
        ("Vitrine", 24, 0.30, true, 2.5),
        ("Big Stage", 28, 0.22, true, 3.8),
        ("Minimal", 22, 0.42, false, 0.0),
        ("Soft Glow", 25, 0.25, true, 1.8)
    ]

    var body: some View {
        @Bindable var store = playerStore

        ScrollView(showsIndicators: false) {
            VStack(alignment: .leading, spacing: 18) {
                // Live Lyrics Preview Card (220pt, 26pt radius)
                VitrineLyricsPreviewCard(
                    fontSize: playerStore.lyricsFontSize,
                    dimOpacity: playerStore.lyricsDimOpacity,
                    glowEnabled: playerStore.lyricsGlowEnabled,
                    waveLift: playerStore.lyricsWaveLift,
                    palette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor
                )
                .padding(.horizontal, FlowlyTokens.pageMargin)
                .padding(.top, 8)

                // Glass Preset Chips
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(presets, id: \.name) { preset in
                            Button {
                                Haptics.light()
                                withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                                    store.lyricsFontSize = preset.size
                                    store.lyricsDimOpacity = preset.dim
                                    store.lyricsGlowEnabled = preset.glow
                                    store.lyricsWaveLift = preset.lift
                                }
                            } label: {
                                Text(preset.name)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 14)
                                    .padding(.vertical, 8)
                                    .flowlySurface(in: Capsule())
                                    .overlay {
                                        Capsule().stroke(.white.opacity(0.16), lineWidth: 0.6)
                                    }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                }

                // Sliders & Glow Toggle
                VitrineSettingsGroup {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text("Размер шрифта")
                                .font(.subheadline.weight(.medium))
                            Spacer()
                            Text("\(Int(playerStore.lyricsFontSize)) pt")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.white.opacity(0.6))
                        }
                        Slider(value: $store.lyricsFontSize, in: 18...30, step: 1)
                            .tint(playerStore.effectiveAccentColor)
                    }
                    .padding(14)

                    VitrineRowDivider()

                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text("Прозрачность неактивных строк")
                                .font(.subheadline.weight(.medium))
                            Spacer()
                            Text("\(Int(playerStore.lyricsDimOpacity * 100))%")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.white.opacity(0.6))
                        }
                        Slider(value: $store.lyricsDimOpacity, in: 0.15...0.60, step: 0.05)
                            .tint(playerStore.effectiveAccentColor)
                    }
                    .padding(14)

                    VitrineRowDivider()

                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text("Волна / подъём слов")
                                .font(.subheadline.weight(.medium))
                            Spacer()
                            Text(playerStore.lyricsWaveLift == 0 ? "Выкл" : String(format: "%.1f pt", playerStore.lyricsWaveLift))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.white.opacity(0.6))
                        }
                        Slider(value: $store.lyricsWaveLift, in: 0...5, step: 0.5)
                            .tint(playerStore.effectiveAccentColor)
                    }
                    .padding(14)

                    VitrineRowDivider()

                    Toggle("Свечение активных слов (Glow)", isOn: $store.lyricsGlowEnabled)
                        .tint(playerStore.effectiveAccentColor)
                        .padding(14)
                }
            }
            .padding(.bottom, 32)
        }
        .background {
            AtmosphereBackground(
                mode: playerStore.atmosphereMode,
                intensity: .low,
                coverPalette: playerStore.coverPalette,
                accent: playerStore.brandAccentColor,
                oledEnabled: true,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: false
            )
        }
        .navigationTitle("Тексты песен")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct VitrineLyricsPreviewCard: View {
    let fontSize: Double
    let dimOpacity: Double
    let glowEnabled: Bool
    let waveLift: Double
    let palette: [Color]
    let accent: Color

    var body: some View {
        ZStack(alignment: .leading) {
            LinearGradient(
                colors: palette.isEmpty ? [accent.opacity(0.5), .black] : [palette[0].opacity(0.7), .black.opacity(0.92)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )

            VStack(alignment: .leading, spacing: 14) {
                Text("Музыка играет прямо сейчас")
                    .font(.system(size: fontSize, weight: .bold))
                    .foregroundStyle(.white.opacity(min(dimOpacity + 0.12, 0.8)))

                HStack(spacing: 6) {
                    Text("Живое")
                        .foregroundStyle(.white)
                        .shadow(color: glowEnabled ? .white.opacity(0.45) : .clear, radius: glowEnabled ? 7 : 0)
                        .offset(y: -CGFloat(waveLift))
                    Text("свечение")
                        .foregroundStyle(.white)
                        .shadow(color: glowEnabled ? .white.opacity(0.55) : .clear, radius: glowEnabled ? 8 : 0)
                        .offset(y: -CGFloat(waveLift * 0.7))
                    Text("строк")
                        .foregroundStyle(.white.opacity(dimOpacity))
                }
                .font(.system(size: fontSize, weight: .bold))

                Text("И плавный подъём слов")
                    .font(.system(size: fontSize, weight: .bold))
                    .foregroundStyle(.white.opacity(dimOpacity))
            }
            .padding(20)
        }
        .frame(height: 220)
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 26, style: .continuous)
                .stroke(.white.opacity(0.16), lineWidth: 0.8)
        }
        .shadow(color: .black.opacity(0.4), radius: 18, y: 10)
    }
}

// MARK: - Navigation & Haptics

private struct NavigationAndHapticsSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore

    var body: some View {
        @Bindable var store = playerStore

        Form {
            Section("Атмосфера") {
                Picker("Режим атмосферы", selection: $store.atmosphereMode) {
                    ForEach(AtmosphereMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .tint(playerStore.brandAccentColor)

                if playerStore.atmosphereMode == .manual {
                    Picker("Время суток", selection: $store.atmosphereManualTime) {
                        ForEach(AtmosphereTimeOfDay.allCases) { tod in
                            Text(tod.title).tag(tod)
                        }
                    }
                    .tint(playerStore.brandAccentColor)
                }

                Picker("Интенсивность", selection: $store.atmosphereIntensity) {
                    ForEach(AtmosphereIntensity.allCases) { level in
                        Text(level.title).tag(level)
                    }
                }
                .tint(playerStore.brandAccentColor)

                Toggle("Плёночное зерно", isOn: $store.atmosphereGrainEnabled)
                    .tint(playerStore.brandAccentColor)
            }

            Section {
                @Bindable var perf = PerformanceCoordinator.shared
                Picker("Визуальный режим", selection: $perf.visualMode) {
                    ForEach(FlowlyVisualMode.allCases) { mode in
                        Text(mode.shortTitle).tag(mode)
                    }
                }
                .tint(playerStore.brandAccentColor)

                Toggle("OLED-режим (чистый #000000)", isOn: $store.oledModeEnabled)
                    .tint(playerStore.brandAccentColor)
            } header: {
                Text("Оформление")
            } footer: {
                let perf = PerformanceCoordinator.shared
                let rec = perf.isClassicRecommendedDevice ? " (рекомендовано Classic для этого устройства)" : ""
                Text("Сейчас активно: \(perf.effectiveVisualStyle.rawValue)\(rec). Classic заменяет кастомный Glass, blur и волны на матовые поверхности; системный хром iOS TabView управляется системой.")
            }

            Section("Таб-бар") {
                Toggle("Показывать подписи под иконками", isOn: $store.showTabLabels)
                    .tint(playerStore.brandAccentColor)
            }

            Section("Тактильный отклик") {
                Toggle("Вибрации (Haptics)", isOn: $store.hapticsEnabled)
                    .tint(playerStore.brandAccentColor)
            }
        }
        .scrollContentBackground(.hidden)
        .background(AtmospherePalette.oledBlack.ignoresSafeArea())
        .navigationTitle("Оформление и вибрации")
    }
}

// MARK: - Sub-Tabs

private struct AccountSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @State private var showFlowlyAuth = false
    @State private var showYandexLogin = false

    var body: some View {
        Form {
            Section("Аккаунт Flowly (Supabase)") {
                if flowlyAccount.isSignedIn {
                    HStack(spacing: 12) {
                        FlowlyAvatarView(size: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(flowlyAccount.displayUsername)
                                .font(.headline)
                            if let tag = flowlyAccount.profile?.tag {
                                Text("#\(tag)")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        Button("Выйти", role: .destructive) {
                            flowlyAccount.signOut()
                        }
                    }
                } else {
                    Button("Войти или создать аккаунт Flowly") {
                        showFlowlyAuth = true
                    }
                }
            }

            Section("Аккаунт Яндекс Музыки") {
                if playerStore.isAuthorized {
                    HStack {
                        Label(playerStore.accountName ?? "Подключён", systemImage: "music.note")
                        Spacer()
                        Button("Выйти", role: .destructive) {
                            playerStore.signOut()
                        }
                    }
                } else {
                    Button("Войти в Яндекс Музыку") {
                        showYandexLogin = true
                    }
                }
            }
        }
        .navigationTitle("Аккаунт")
        .sheet(isPresented: $showFlowlyAuth) {
            FlowlyAuthSheet()
        }
        .sheet(isPresented: $showYandexLogin) {
            YandexLoginSheet()
        }
    }
}

private struct ContentPrivacySettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount

    var body: some View {
        @Bindable var store = playerStore
        @Bindable var account = flowlyAccount

        Form {
            Section("Фильтры и теги") {
                Toggle("Обход цензуры (fckcensordata)", isOn: $store.censorBypassEnabled)
                    .tint(playerStore.effectiveAccentColor)

                Toggle("AI-метки треков (slopless)", isOn: $store.aiTagsEnabled)
                    .tint(playerStore.effectiveAccentColor)
            }

            Section("Приватность") {
                Toggle("Приватный режим (не писать в историю)", isOn: $account.privateMode)
                    .tint(playerStore.effectiveAccentColor)
            }
        }
        .navigationTitle("Контент и приватность")
    }
}

private struct PlaybackSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @State private var showEQ = false

    var body: some View {
        @Bindable var store = playerStore

        Form {
            Section {
                Picker("Качество потока", selection: $store.audioQuality) {
                    Text("Lossless (FLAC)").tag(UInt8(0))
                    Text("Высокое (320 kbps)").tag(UInt8(1))
                    Text("Экономия (192 kbps)").tag(UInt8(2))
                }
            } header: {
                Text("Качество звука")
            } footer: {
                Text("FLAC применяется к новым загрузкам при наличии lossless у провайдера; ранее закешированные треки сохраняют свой фактический формат (AAC/MP3).")
            }

            Section("Обработка и сведение") {
                Button {
                    showEQ = true
                } label: {
                    HStack {
                        Label("Эквалайзер и AutoEQ", systemImage: "slider.vertical.3")
                        Spacer()
                        Text(playerStore.eqEnabled ? playerStore.activeEqPresetName : "Выкл")
                            .foregroundStyle(.secondary)
                    }
                }

                Toggle("Умный DJ AutoMix (BPM + Bass Swap)", isOn: $store.smartAutoMixEnabled)
                    .tint(playerStore.effectiveAccentColor)

                Picker("Режим AutoMix", selection: $store.autoMixTimelineMode) {
                    ForEach(PlayerStore.FlowlyAutoMixTimelineMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.segmented)

                Text(store.autoMixTimelineMode.subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Picker("Порядок очереди AutoMix", selection: Binding(
                    get: { store.playbackOrderMode },
                    set: { store.setPlaybackOrderMode($0) }
                )) {
                    ForEach(PlaybackOrderMode.allCases) { mode in
                        Text(mode.settingsTitle).tag(mode)
                    }
                }
                .pickerStyle(.navigationLink)

                Text(store.playbackOrderMode == .smartMix
                     ? "Smart Mix: музыкально совместимая очередь с интеллектуальным подбором следующего трека."
                     : (store.playbackOrderMode == .shuffle
                        ? "Перемешать: равномерная случайная последовательность всей коллекции."
                        : "Оригинальный порядок: сведение без изменения последовательности композиций."))
                    .font(.caption)
                    .foregroundStyle(.secondary)

                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Длительность сведения")
                        Spacer()
                        Text(playerStore.crossfadeSec == 0 ? "Выкл" : "\(Int(playerStore.crossfadeSec)) сек")
                            .foregroundStyle(.secondary)
                    }
                    Slider(value: $store.crossfadeSec, in: 0...8, step: 1)
                        .tint(playerStore.effectiveAccentColor)
                }
            }

            Section {
                Toggle("Нормализация громкости", isOn: $store.loudnessNormalizationEnabled)
                    .tint(playerStore.effectiveAccentColor)

                if store.loudnessNormalizationEnabled {
                    Picker("Уровень громкости", selection: $store.loudnessNormalizationMode) {
                        ForEach(LoudnessNormalizationMode.allCases) { mode in
                            Text("\(mode.title) (\(Int(mode.targetLufs)) LUFS)").tag(mode)
                        }
                    }
                    .pickerStyle(.navigationLink)
                }
            } header: {
                Text("Нормализация громкости")
            } footer: {
                Text("Выравнивание громкости по стандарту EBU R128 (BS.1770) с сохранением динамики и запаса по пиковому уровню.")
            }
        }
        .navigationTitle("Аудио и Эффекты")
        .sheet(isPresented: $showEQ) {
            EqualizerSheet()
        }
    }
}

private struct StorageSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @State private var cacheMb: UInt64 = 0
    @State private var offlineMb: UInt64 = 0
    @State private var motionMb: UInt64 = 0

    private func refreshSizes() {
        cacheMb = playerStore.getAudioCacheMb()
        offlineMb = playerStore.getOfflineDownloadsMb()
        motionMb = playerStore.getLockMotionCacheMb()
    }

    var body: some View {
        Form {
            Section("Потоковый кеш аудио") {
                HStack {
                    Text("Временный кеш треков")
                    Spacer()
                    Text("\(cacheMb) МБ")
                        .foregroundStyle(.secondary)
                }

                Button("Очистить временный кеш", role: .destructive) {
                    playerStore.clearAudioCache()
                    refreshSizes()
                }
            }

            Section("Офлайн-музыка") {
                HStack {
                    Text("Скачано треков: \(playerStore.offlineTrackPaths.count)")
                    Spacer()
                    Text("\(offlineMb) МБ")
                        .foregroundStyle(.secondary)
                }

                Button("Удалить все офлайн-треки", role: .destructive) {
                    playerStore.clearOfflineDownloads()
                    refreshSizes()
                }
            }

            Section("Клипы экрана блокировки (iOS 26+)") {
                HStack {
                    Text("Кеш видеошотов и 3:4 обложек")
                    Spacer()
                    Text("\(motionMb) МБ")
                        .foregroundStyle(.secondary)
                }

                Button("Очистить кеш клипов", role: .destructive) {
                    playerStore.clearLockMotionCache()
                    refreshSizes()
                }
            }

            Section("Поиск") {
                Button("Очистить историю поиска", role: .destructive) {
                    UserDefaults.standard.removeObject(forKey: "flowly_recent_searches")
                }
            }
        }
        .navigationTitle("Хранилище и кеш")
        .onAppear {
            refreshSizes()
        }
    }
}

private struct AboutSettingsView: View {
    #if DEBUG || FLOWLY_INTERNAL_HUD
    @State private var versionTapCount = 0
    @State private var showPerformanceLab = false
    #endif

    var body: some View {
        Form {
            Section("Flowly iOS") {
                LabeledContent("Версия", value: "2.0 Liquid Glass + Vitrine")
                #if DEBUG || FLOWLY_INTERNAL_HUD
                    .contentShape(Rectangle())
                    .onTapGesture {
                        versionTapCount += 1
                        if versionTapCount >= 7 {
                            versionTapCount = 0
                            showPerformanceLab = true
                        }
                    }
                #endif
                LabeledContent("Аудио-движок", value: "AVAudioEngine + FFmpeg/Rust")
                LabeledContent("Аккаунт", value: "Flowly ID (Supabase)")
            }
        }
        .navigationTitle("О приложении")
        #if DEBUG || FLOWLY_INTERNAL_HUD
        .sheet(isPresented: $showPerformanceLab) {
            PerformanceLabView()
        }
        #endif
    }
}
