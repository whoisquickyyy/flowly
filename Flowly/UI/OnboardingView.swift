import SwiftUI

struct LaunchSplashView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var appear = false

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .timeOfDay,
                intensity: .high,
                timeOfDay: .night,
                accent: playerStore.brandAccentColor,
                oledEnabled: true,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: true
            )

            VStack(spacing: 10) {
                FlowlyWordmark(fontSize: 44, dotColor: playerStore.brandAccentColor)

                Text("Music is a feeling.")
                    .font(AtmosphereTypography.editorialSerif(size: 20, weight: .regular, italic: true))
                    .foregroundStyle(AtmospherePalette.secondaryText)
            }
            .scaleEffect(appear ? 1.0 : 0.94)
            .opacity(appear ? 1.0 : 0.0)
        }
        .onAppear {
            withAnimation(reduceMotion ? .easeOut(duration: 0.2) : AtmosphereMotion.organic) {
                appear = true
            }
        }
    }
}

struct OnboardingAuthView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount

    let onFinish: () -> Void

    private enum OnboardingStep: Int, CaseIterable {
        case welcome = 0
        case flowlyId = 1
        case musicService = 2
        case complete = 3
    }

    @State private var step: OnboardingStep = .welcome
    @State private var isSignUp = false
    @State private var email = ""
    @State private var password = ""
    @State private var username = ""
    @State private var showYandexLogin = false

    var body: some View {
        ZStack {
            AtmosphereBackground(
                mode: .timeOfDay,
                intensity: .high,
                timeOfDay: .night,
                accent: playerStore.brandAccentColor,
                oledEnabled: true,
                grainEnabled: playerStore.atmosphereGrainEnabled,
                showWaves: true
            )

            VStack(spacing: 0) {
                // Minimal Top Bar: Step Indicator & Skip
                HStack {
                    if step != .welcome {
                        Button {
                            Haptics.light()
                            if let prev = OnboardingStep(rawValue: step.rawValue - 1) {
                                withAnimation(AtmosphereMotion.snappy) { step = prev }
                            }
                        } label: {
                            Image(systemName: "chevron.left")
                                .font(.system(size: 15, weight: .semibold))
                                .foregroundStyle(AtmospherePalette.primaryText)
                                .frame(width: 36, height: 36)
                                .flowlyGlass(in: Circle(), interactive: true)
                        }
                        .buttonStyle(.plain)
                    } else {
                        FlowlyWordmark(fontSize: 22, dotColor: playerStore.brandAccentColor)
                    }

                    Spacer()

                    if step != .complete {
                        Button("Пропустить") {
                            Haptics.light()
                            onFinish()
                        }
                        .font(AtmosphereTypography.pill)
                        .foregroundStyle(AtmospherePalette.secondaryText)
                        .padding(.vertical, 6)
                    }
                }
                .padding(.horizontal, AtmosphereSpacing.pageMargin)
                .padding(.top, 10)

                // Step Progress Dots
                HStack(spacing: 6) {
                    ForEach(OnboardingStep.allCases, id: \.rawValue) { item in
                        Capsule()
                            .fill(item == step ? playerStore.brandAccentColor : .white.opacity(0.18))
                            .frame(width: item == step ? 20 : 6, height: 4)
                            .animation(AtmosphereMotion.snappy, value: step)
                    }
                }
                .padding(.top, 14)

                ScrollView(showsIndicators: false) {
                    Group {
                        switch step {
                        case .welcome:
                            welcomeStep
                        case .flowlyId:
                            flowlyIdStep
                        case .musicService:
                            musicServiceStep
                        case .complete:
                            completeStep
                        }
                    }
                    .padding(.horizontal, AtmosphereSpacing.pageMargin)
                    .padding(.top, 36)
                    .padding(.bottom, 40)
                    .transition(.asymmetric(
                        insertion: .move(edge: .trailing).combined(with: .opacity),
                        removal: .move(edge: .leading).combined(with: .opacity)
                    ))
                }
                .scrollDismissesKeyboard(.interactively)
            }
        }
        .sheet(isPresented: $showYandexLogin) {
            YandexLoginSheet()
                .presentationDetents([.medium, .large])
        }
    }

    // MARK: - Step 1: Welcome

    private var welcomeStep: some View {
        VStack(alignment: .leading, spacing: 24) {
            Spacer(minLength: 32)

            VStack(alignment: .leading, spacing: 10) {
                Text("ДОБРО ПОЖАЛОВАТЬ")
                    .font(AtmosphereTypography.eyebrow)
                    .tracking(1.6)
                    .foregroundStyle(playerStore.brandAccentColor)

                FlowlyWordmark(fontSize: 48, dotColor: playerStore.brandAccentColor)

                Text("Music is a feeling.")
                    .font(AtmosphereTypography.editorialSerif(size: 28, weight: .regular, italic: true))
                    .foregroundStyle(AtmospherePalette.primaryText)

                Text("Музыкальное пространство, которое подстраивается под тебя — атмосфера, живые волны, тексты и DSP.")
                    .font(AtmosphereTypography.body)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .padding(.top, 4)
            }

            Spacer(minLength: 40)

            Button {
                Haptics.medium()
                withAnimation(AtmosphereMotion.snappy) {
                    step = .flowlyId
                }
            } label: {
                Text("Начать")
                    .font(AtmosphereTypography.ui(size: 16, weight: .semibold))
                    .foregroundStyle(.black)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 15)
                    .background(AtmospherePalette.primaryText, in: Capsule())
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: - Step 2: Flowly ID

    private var flowlyIdStep: some View {
        VStack(alignment: .leading, spacing: 22) {
            EditorialHeading(
                eyebrow: "ШАГ 1 ИЗ 2",
                title: "Flowly ID",
                titleFont: AtmosphereTypography.pageTitle
            )

            Text("Синхронизация профиля, статистики прослушивания и друзей.")
                .font(AtmosphereTypography.body)
                .foregroundStyle(AtmospherePalette.secondaryText)

            if flowlyAccount.isSignedIn {
                HStack(spacing: 14) {
                    FlowlyAvatarView(size: 52)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(flowlyAccount.displayUsername)
                            .font(AtmosphereTypography.ui(size: 17, weight: .semibold))
                            .foregroundStyle(AtmospherePalette.primaryText)
                        if let tag = flowlyAccount.profile?.tag {
                            Text("#\(tag)")
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                    }
                    Spacer()
                    Image(systemName: "checkmark.circle.fill")
                        .font(.title3)
                        .foregroundStyle(Color.flowlySpotifyGreen)
                }
                .padding(.vertical, 8)
            } else {
                Picker("Режим", selection: $isSignUp) {
                    Text("Вход").tag(false)
                    Text("Регистрация").tag(true)
                }
                .pickerStyle(.segmented)

                VStack(spacing: 12) {
                    if isSignUp {
                        TextField("", text: $username, prompt: Text("Никнейм").foregroundStyle(AtmospherePalette.mutedText))
                            .textContentType(.username)
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .foregroundStyle(AtmospherePalette.primaryText)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 13)
                            .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
                            .overlay {
                                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                                    .stroke(.white.opacity(0.12), lineWidth: 0.5)
                            }
                    }

                    TextField("", text: $email, prompt: Text("Email").foregroundStyle(AtmospherePalette.mutedText))
                        .textContentType(.emailAddress)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 13)
                        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                                .stroke(.white.opacity(0.12), lineWidth: 0.5)
                        }

                    SecureField("", text: $password, prompt: Text("Пароль (от 6 символов)").foregroundStyle(AtmospherePalette.mutedText))
                        .textContentType(isSignUp ? .newPassword : .password)
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 13)
                        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                                .stroke(.white.opacity(0.12), lineWidth: 0.5)
                        }
                }

                if let err = flowlyAccount.errorMessage {
                    Text(err)
                        .font(AtmosphereTypography.caption)
                        .foregroundStyle(playerStore.brandAccentColor)
                }

                Button {
                    Haptics.medium()
                    Task {
                        if isSignUp {
                            await flowlyAccount.signUp(email: email, password: password, username: username)
                        } else {
                            await flowlyAccount.signIn(email: email, password: password)
                        }
                        if flowlyAccount.isSignedIn {
                            withAnimation(AtmosphereMotion.snappy) {
                                step = .musicService
                            }
                        }
                    }
                } label: {
                    HStack {
                        Spacer()
                        if flowlyAccount.isLoading {
                            ProgressView().tint(.black)
                        } else {
                            Text(isSignUp ? "Создать аккаунт Flowly" : "Войти в Flowly")
                                .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                        }
                        Spacer()
                    }
                    .padding(.vertical, 14)
                    .background(AtmospherePalette.primaryText, in: Capsule())
                    .foregroundStyle(.black)
                }
                .disabled(email.isEmpty || password.count < 6 || flowlyAccount.isLoading)
                .opacity(email.isEmpty || password.count < 6 ? 0.45 : 1.0)
            }

            Button {
                Haptics.light()
                withAnimation(AtmosphereMotion.snappy) {
                    step = .musicService
                }
            } label: {
                Text(flowlyAccount.isSignedIn ? "Далее" : "Пропустить этот шаг")
                    .font(AtmosphereTypography.ui(size: 14, weight: .medium))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 10)
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: - Step 3: Music Service

    private var musicServiceStep: some View {
        VStack(alignment: .leading, spacing: 22) {
            EditorialHeading(
                eyebrow: "ШАГ 2 ИЗ 2",
                title: "Музыкальный сервис",
                titleFont: AtmosphereTypography.pageTitle
            )

            Text("Подключи Яндекс Музыку, чтобы открыть Мою волну, любимые треки, плейлисты и тексты.")
                .font(AtmosphereTypography.body)
                .foregroundStyle(AtmospherePalette.secondaryText)

            if playerStore.isAuthorized {
                HStack(spacing: 12) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.title2)
                        .foregroundStyle(Color.flowlySpotifyGreen)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Яндекс Музыка подключена")
                            .font(AtmosphereTypography.bodyMedium)
                            .foregroundStyle(AtmospherePalette.primaryText)
                        if let name = playerStore.accountName {
                            Text(name)
                                .font(AtmosphereTypography.metadata)
                                .foregroundStyle(AtmospherePalette.secondaryText)
                        }
                    }
                    Spacer()
                }
                .padding(.vertical, 8)
            } else {
                Button {
                    Haptics.light()
                    showYandexLogin = true
                } label: {
                    Text("Подключить Яндекс Музыку")
                        .font(AtmosphereTypography.ui(size: 15, weight: .semibold))
                        .foregroundStyle(.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 14)
                        .background(playerStore.brandAccentColor, in: Capsule())
                }
                .buttonStyle(.plain)
            }

            Button {
                Haptics.light()
                withAnimation(AtmosphereMotion.snappy) {
                    step = .complete
                }
            } label: {
                Text(playerStore.isAuthorized ? "Продолжить" : "Пропустить пока")
                    .font(AtmosphereTypography.ui(size: 14, weight: .medium))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 10)
            }
            .buttonStyle(.plain)
        }
        .onChange(of: playerStore.isAuthorized) { _, authorized in
            if authorized {
                withAnimation(AtmosphereMotion.snappy) {
                    step = .complete
                }
            }
        }
    }

    // MARK: - Step 4: Completion

    private var completeStep: some View {
        VStack(alignment: .leading, spacing: 24) {
            Spacer(minLength: 28)

            VStack(alignment: .leading, spacing: 10) {
                Text("ГОТОВО К ПРОСЛУШИВАНИЮ")
                    .font(AtmosphereTypography.eyebrow)
                    .tracking(1.6)
                    .foregroundStyle(playerStore.brandAccentColor)

                Text("Всё настроено")
                    .font(AtmosphereTypography.editorialSerif(size: 36, weight: .regular, italic: true))
                    .foregroundStyle(AtmospherePalette.primaryText)

                Text("Атмосфера будет мягко подстраиваться под время суток, обложки и твоё настроение.")
                    .font(AtmosphereTypography.body)
                    .foregroundStyle(AtmospherePalette.secondaryText)
            }

            VStack(alignment: .leading, spacing: 10) {
                statusRow(
                    title: "Flowly ID",
                    value: flowlyAccount.isSignedIn ? flowlyAccount.displayUsername : "Не подключён",
                    active: flowlyAccount.isSignedIn
                )
                Divider().overlay(.white.opacity(0.08))
                statusRow(
                    title: "Яндекс Музыка",
                    value: playerStore.isAuthorized ? (playerStore.accountName ?? "Подключено") : "Не подключена",
                    active: playerStore.isAuthorized
                )
            }
            .padding(.vertical, 8)

            Spacer(minLength: 28)

            Button {
                Haptics.medium()
                onFinish()
            } label: {
                Text("Начать слушать")
                    .font(AtmosphereTypography.ui(size: 16, weight: .semibold))
                    .foregroundStyle(.black)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 15)
                    .background(AtmospherePalette.primaryText, in: Capsule())
            }
            .buttonStyle(.plain)
        }
    }

    private func statusRow(title: String, value: String, active: Bool) -> some View {
        HStack {
            Text(title)
                .font(AtmosphereTypography.body)
                .foregroundStyle(AtmospherePalette.secondaryText)
            Spacer()
            Text(value)
                .font(AtmosphereTypography.bodyMedium)
                .foregroundStyle(active ? AtmospherePalette.primaryText : AtmospherePalette.mutedText)
        }
    }
}
