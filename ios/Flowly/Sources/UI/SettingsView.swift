import SwiftUI

struct SettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount
    @Environment(FlowlyConnectService.self) private var connectService
    @Environment(\.dismiss) private var dismiss

    @State private var showConnectSheet = false

    private var qualitySummary: String {
        switch playerStore.audioQuality {
        case 0: return "Lossless FLAC"
        case 2: return "Экономия 192 kbps"
        default: return "320 kbps"
        }
    }

    var body: some View {
        NavigationStack {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 20) {
                    // Top 3 Quick-Toggle Glass Cards (Screenshot 4)
                    HStack(spacing: 10) {
                        SettingsQuickCard(
                            icon: "chart.bar.fill",
                            title: "Экономия трафика",
                            subtitle: playerStore.audioQuality == 2 ? "Вкл (192)" : "Выкл",
                            isActive: playerStore.audioQuality == 2,
                            accent: playerStore.effectiveAccentColor
                        ) {
                            Haptics.light()
                            playerStore.audioQuality = (playerStore.audioQuality == 2) ? 1 : 2
                        }

                        SettingsQuickCard(
                            icon: "eye.slash.fill",
                            title: "Приватный режим",
                            subtitle: flowlyAccount.privateMode ? "Вкл" : "Выкл",
                            isActive: flowlyAccount.privateMode,
                            accent: playerStore.effectiveAccentColor
                        ) {
                            Haptics.light()
                            flowlyAccount.privateMode.toggle()
                        }

                        SettingsQuickCard(
                            icon: "checkmark.shield.fill",
                            title: "Обход цензуры",
                            subtitle: playerStore.censorBypassEnabled ? "Вкл" : "Выкл",
                            isActive: playerStore.censorBypassEnabled,
                            accent: playerStore.effectiveAccentColor
                        ) {
                            Haptics.light()
                            playerStore.toggleCensorBypass()
                        }
                    }
                    .padding(.horizontal, FlowlyTokens.pageMargin)
                    .padding(.top, 8)

                    // Grouped Settings Categories
                    VStack(spacing: 4) {
                        NavigationLink {
                            AccountSettingsView()
                        } label: {
                            SettingsCategoryRow(
                                icon: "person.crop.circle",
                                title: "Аккаунт",
                                subtitle: "\(flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : "Flowly ID") • \(playerStore.isAuthorized ? (playerStore.accountName ?? "ЯМ") : "ЯМ не подключён")"
                            )
                        }

                        NavigationLink {
                            AppearanceSettingsView()
                        } label: {
                            SettingsCategoryRow(
                                icon: "sparkles.tv",
                                title: "Контент и внешний вид",
                                subtitle: "\(playerStore.videoshotsEnabled ? "Видеошоты" : "Без видеошотов") • \(playerStore.preferredBackdropStyle == "fill" ? "Фон Fill" : "Fluid Mesh")"
                            )
                        }

                        NavigationLink {
                            PlaybackSettingsView()
                        } label: {
                            SettingsCategoryRow(
                                icon: "speaker.wave.2",
                                title: "Воспроизведение",
                                subtitle: "\(qualitySummary) • \(playerStore.smartAutoMixEnabled ? "AutoMix" : "Обычное")"
                            )
                        }

                        Button {
                            showConnectSheet = true
                        } label: {
                            SettingsCategoryRow(
                                icon: "antenna.radiowaves.left.and.right",
                                title: "Устройства и Connect",
                                subtitle: connectService.connectedDeviceName ?? "Локальное воспроизведение"
                            )
                        }

                        NavigationLink {
                            StorageSettingsView()
                        } label: {
                            SettingsCategoryRow(
                                icon: "internaldrive",
                                title: "Хранилище и кеш",
                                subtitle: "\(playerStore.getAudioCacheMb()) МБ кеша аудио"
                            )
                        }

                        NavigationLink {
                            AboutSettingsView()
                        } label: {
                            SettingsCategoryRow(
                                icon: "info.circle",
                                title: "О приложении",
                                subtitle: "Flowly iOS • Rust Core + AVAudioEngine"
                            )
                        }
                    }
                    .padding(.horizontal, 8)
                }
                .padding(.bottom, 32)
            }
            .background {
                HomeDynamicBackdrop(
                    palette: playerStore.coverPalette,
                    accent: playerStore.effectiveAccentColor
                )
            }
            .navigationTitle("Настройки")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Готово") { dismiss() }
                }
            }
            .sheet(isPresented: $showConnectSheet) {
                ConnectDevicesSheet()
                    .presentationDetents([.medium, .large])
            }
        }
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
            VStack(spacing: 8) {
                Image(systemName: icon)
                    .font(.title3)
                    .foregroundStyle(isActive ? accent : .white)

                Text(title)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)

                Text(subtitle)
                    .font(.caption2)
                    .foregroundStyle(isActive ? accent : .white.opacity(0.55))
            }
            .frame(maxWidth: .infinity)
            .frame(height: 102)
            .padding(.horizontal, 6)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .stroke(isActive ? accent.opacity(0.7) : .white.opacity(0.14), lineWidth: isActive ? 1.2 : 0.6)
            }
        }
        .buttonStyle(.plain)
    }
}

private struct SettingsCategoryRow: View {
    let icon: String
    let title: String
    let subtitle: String

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: icon)
                .font(.title3)
                .foregroundStyle(.white.opacity(0.85))
                .frame(width: 30)

            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.white)
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.58))
                    .lineLimit(1)
            }

            Spacer()

            Image(systemName: "chevron.right")
                .font(.caption.bold())
                .foregroundStyle(.white.opacity(0.35))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .contentShape(Rectangle())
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

private struct AppearanceSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore

    var body: some View {
        @Bindable var store = playerStore

        Form {
            Section("Плеер") {
                Toggle("Видеошоты Яндекс Музыки", isOn: $store.videoshotsEnabled)
                    .tint(playerStore.effectiveAccentColor)

                Toggle("Follow the Cover (акцент от обложки)", isOn: $store.followCoverAccentEnabled)
                    .tint(playerStore.effectiveAccentColor)

                Picker("Фон плеера", selection: $store.preferredBackdropStyle) {
                    Text("Fill (как в Taurus)").tag("fill")
                    Text("Fluid (MeshGradient)").tag("fluid")
                }
            }

            Section("Фильтры и теги") {
                Toggle("Обход цензуры (fckcensordata)", isOn: $store.censorBypassEnabled)
                    .tint(playerStore.effectiveAccentColor)

                Toggle("AI-метки треков (slopless)", isOn: $store.aiTagsEnabled)
                    .tint(playerStore.effectiveAccentColor)
            }
        }
        .navigationTitle("Контент и вид")
    }
}

private struct PlaybackSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @State private var showEQ = false

    var body: some View {
        @Bindable var store = playerStore

        Form {
            Section("Качество звука") {
                Picker("Качество потока", selection: $store.audioQuality) {
                    Text("Lossless (FLAC)").tag(UInt8(0))
                    Text("Высокое (320 kbps)").tag(UInt8(1))
                    Text("Экономия (192 kbps)").tag(UInt8(2))
                }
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
        }
        .navigationTitle("Воспроизведение")
        .sheet(isPresented: $showEQ) {
            EqualizerSheet()
        }
    }
}

private struct StorageSettingsView: View {
    @Environment(PlayerStore.self) private var playerStore
    @State private var cacheMb: UInt64 = 0

    var body: some View {
        Form {
            Section("Аудио") {
                HStack {
                    Text("Кеш треков")
                    Spacer()
                    Text("\(cacheMb) МБ")
                        .foregroundStyle(.secondary)
                }

                Button("Очистить кеш треков", role: .destructive) {
                    playerStore.clearAudioCache()
                    cacheMb = playerStore.getAudioCacheMb()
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
            cacheMb = playerStore.getAudioCacheMb()
        }
    }
}

private struct AboutSettingsView: View {
    var body: some View {
        Form {
            Section("Flowly iOS") {
                LabeledContent("Версия", value: "2.0 Liquid Glass")
                LabeledContent("Аудио-движок", value: "AVAudioEngine + FFmpeg/Rust")
                LabeledContent("Аккаунт", value: "Flowly ID (Supabase)")
            }
        }
        .navigationTitle("О приложении")
    }
}
