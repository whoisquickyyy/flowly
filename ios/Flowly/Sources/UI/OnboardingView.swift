import SwiftUI

struct LaunchSplashView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var appear = false
    @State private var pulse = false

    var body: some View {
        ZStack {
            HomeDynamicBackdrop(
                palette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor
            )

            VStack(spacing: 20) {
                ZStack {
                    Circle()
                        .fill(
                            RadialGradient(
                                colors: [
                                    playerStore.effectiveAccentColor.opacity(0.45),
                                    Color.purple.opacity(0.25),
                                    .clear
                                ],
                                center: .center,
                                startRadius: 10,
                                endRadius: 90
                            )
                        )
                        .frame(width: 170, height: 170)
                        .scaleEffect(pulse ? 1.08 : 0.94)

                    RoundedRectangle(cornerRadius: 28, style: .continuous)
                        .fill(.ultraThinMaterial)
                        .frame(width: 96, height: 96)
                        .overlay {
                            RoundedRectangle(cornerRadius: 28, style: .continuous)
                                .stroke(
                                    LinearGradient(
                                        colors: [.white.opacity(0.45), .white.opacity(0.08)],
                                        startPoint: .topLeading,
                                        endPoint: .bottomTrailing
                                    ),
                                    lineWidth: 1
                                )
                        }
                        .overlay {
                            Image(systemName: "waveform")
                                .font(.system(size: 42, weight: .bold))
                                .foregroundStyle(
                                    LinearGradient(
                                        colors: [.white, playerStore.effectiveAccentColor],
                                        startPoint: .topLeading,
                                        endPoint: .bottomTrailing
                                    )
                                )
                        }
                        .shadow(color: playerStore.effectiveAccentColor.opacity(0.35), radius: 22, y: 8)
                }
                .scaleEffect(appear ? 1.0 : 0.82)
                .opacity(appear ? 1.0 : 0.0)

                VStack(spacing: 6) {
                    Text("Flowly")
                        .font(.system(size: 36, weight: .bold))
                        .foregroundStyle(.white)
                    Text("HI-RES MUSIC & SMART WAVE")
                        .font(.caption2.weight(.semibold))
                        .tracking(2.0)
                        .foregroundStyle(.white.opacity(0.55))
                }
                .opacity(appear ? 1.0 : 0.0)
                .offset(y: appear ? 0 : 8)
            }
        }
        .onAppear {
            withAnimation(.spring(response: 0.55, dampingFraction: 0.8)) {
                appear = true
            }
            if !reduceMotion {
                withAnimation(.easeInOut(duration: 1.4).repeatForever(autoreverses: true)) {
                    pulse = true
                }
            }
        }
    }
}

struct OnboardingAuthView: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(FlowlyAccountService.self) private var flowlyAccount

    let onFinish: () -> Void

    @State private var isSignUp = false
    @State private var email = ""
    @State private var password = ""
    @State private var username = ""
    @State private var showYandexLogin = false

    var body: some View {
        ZStack {
            HomeDynamicBackdrop(
                palette: playerStore.coverPalette,
                accent: playerStore.effectiveAccentColor
            )

            ScrollView(showsIndicators: false) {
                VStack(spacing: 24) {
                    // Top Skip + Brand
                    HStack {
                        Spacer()
                        Button("Пропустить") {
                            Haptics.light()
                            onFinish()
                        }
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white.opacity(0.65))
                    }
                    .padding(.top, 8)

                    VStack(spacing: 10) {
                        RoundedRectangle(cornerRadius: 22, style: .continuous)
                            .fill(.ultraThinMaterial)
                            .frame(width: 72, height: 72)
                            .overlay {
                                RoundedRectangle(cornerRadius: 22, style: .continuous)
                                    .stroke(.white.opacity(0.28), lineWidth: 0.8)
                            }
                            .overlay {
                                Image(systemName: "waveform")
                                    .font(.system(size: 32, weight: .bold))
                                    .foregroundStyle(playerStore.effectiveAccentColor)
                            }

                        Text("Добро пожаловать в Flowly")
                            .font(.system(size: 26, weight: .bold))
                            .foregroundStyle(.white)
                            .multilineTextAlignment(.center)

                        Text("Войди в Flowly ID для профиля и друзей, и подключи Яндекс Музыку")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.68))
                            .multilineTextAlignment(.center)
                    }

                    // Step 1: Flowly ID Card (Sign In / Sign Up)
                    VStack(alignment: .leading, spacing: 14) {
                        HStack {
                            Label("Flowly ID", systemImage: "person.crop.circle.fill")
                                .font(.headline.bold())
                                .foregroundStyle(.white)
                            Spacer()
                            if flowlyAccount.isSignedIn {
                                Label("Вошли", systemImage: "checkmark.circle.fill")
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(Color.flowlySpotifyGreen)
                            }
                        }

                        if flowlyAccount.isSignedIn {
                            HStack(spacing: 12) {
                                FlowlyAvatarView(size: 46)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(flowlyAccount.displayUsername)
                                        .font(.subheadline.bold())
                                        .foregroundStyle(.white)
                                    if let tag = flowlyAccount.profile?.tag {
                                        Text("#\(tag)")
                                            .font(.caption)
                                            .foregroundStyle(.white.opacity(0.6))
                                    }
                                }
                                Spacer()
                            }
                        } else {
                            Picker("Режим", selection: $isSignUp) {
                                Text("Вход").tag(false)
                                Text("Регистрация").tag(true)
                            }
                            .pickerStyle(.segmented)

                            VStack(spacing: 10) {
                                if isSignUp {
                                    onboardingField("Никнейм", text: $username)
                                }
                                onboardingField("Email", text: $email, isEmail: true)
                                SecureField("", text: $password, prompt: Text("Пароль (от 6 символов)").foregroundStyle(.white.opacity(0.45)))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 14)
                                    .padding(.vertical, 12)
                                    .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                            }

                            if let err = flowlyAccount.errorMessage {
                                Text(err)
                                    .font(.caption)
                                    .foregroundStyle(.red)
                            }

                            Button {
                                Haptics.medium()
                                Task {
                                    if isSignUp {
                                        await flowlyAccount.signUp(email: email, password: password, username: username)
                                    } else {
                                        await flowlyAccount.signIn(email: email, password: password)
                                    }
                                }
                            } label: {
                                HStack {
                                    Spacer()
                                    if flowlyAccount.isLoading {
                                        ProgressView().tint(.black)
                                    } else {
                                        Text(isSignUp ? "Создать аккаунт Flowly" : "Войти в Flowly")
                                            .font(.subheadline.bold())
                                    }
                                    Spacer()
                                }
                                .padding(.vertical, 13)
                                .background(.white, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                .foregroundStyle(.black)
                            }
                            .disabled(email.isEmpty || password.count < 6 || flowlyAccount.isLoading)
                            .opacity(email.isEmpty || password.count < 6 ? 0.55 : 1.0)
                        }
                    }
                    .padding(18)
                    .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous)
                            .stroke(.white.opacity(0.16), lineWidth: 0.7)
                    }

                    // Step 2: Yandex Music Card
                    VStack(alignment: .leading, spacing: 12) {
                        HStack {
                            Label("Яндекс Музыка", systemImage: "music.note")
                                .font(.headline.bold())
                                .foregroundStyle(.white)
                            Spacer()
                            if playerStore.isAuthorized {
                                Label(playerStore.accountName ?? "Подключено", systemImage: "checkmark.circle.fill")
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(Color.flowlySpotifyGreen)
                            }
                        }

                        if !playerStore.isAuthorized {
                            Button {
                                Haptics.light()
                                showYandexLogin = true
                            } label: {
                                HStack {
                                    Spacer()
                                    Text("Подключить Яндекс Музыку")
                                        .font(.subheadline.bold())
                                    Spacer()
                                }
                                .padding(.vertical, 13)
                                .background(playerStore.effectiveAccentColor, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                .foregroundStyle(.white)
                            }
                        }
                    }
                    .padding(18)
                    .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: FlowlyTokens.radiusLg, style: .continuous)
                            .stroke(.white.opacity(0.16), lineWidth: 0.7)
                    }

                    // Continue CTA
                    Button {
                        Haptics.medium()
                        onFinish()
                    } label: {
                        HStack {
                            Spacer()
                            Text("Начать слушать")
                                .font(.headline.bold())
                            Spacer()
                        }
                        .padding(.vertical, 15)
                        .background(
                            LinearGradient(
                                colors: [playerStore.effectiveAccentColor, Color.purple.opacity(0.85)],
                                startPoint: .leading,
                                endPoint: .trailing
                            ),
                            in: Capsule()
                        )
                        .foregroundStyle(.white)
                        .shadow(color: playerStore.effectiveAccentColor.opacity(0.35), radius: 14, y: 6)
                    }
                    .padding(.top, 4)
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
                .padding(.bottom, 32)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .sheet(isPresented: $showYandexLogin) {
            YandexLoginSheet()
                .presentationDetents([.medium, .large])
        }
    }

    private func onboardingField(_ placeholder: String, text: Binding<String>, isEmail: Bool = false) -> some View {
        TextField("", text: text, prompt: Text(placeholder).foregroundStyle(.white.opacity(0.45)))
            .foregroundStyle(.white)
            .keyboardType(isEmail ? .emailAddress : .default)
            .textInputAutocapitalization(isEmail ? .never : .words)
            .autocorrectionDisabled()
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}
