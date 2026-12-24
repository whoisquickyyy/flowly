import SwiftUI
import AVFoundation

@main
struct FlowlyApp: App {
    @State private var audioEngine: AudioEngineManager
    @State private var playerStore: PlayerStore
    @State private var connectService = FlowlyConnectService()
    @State private var flowlyAccount = FlowlyAccountService()
    @AppStorage("flowly_onboarding_done") private var onboardingDone = false
    @State private var showSplash = true
    @Environment(\.scenePhase) private var scenePhase

    init() {
        let launchSignpost = StartupTelemetry.beginInterval("AppLaunchToFirstHomeRender")
        let engine = AudioEngineManager()
        _audioEngine = State(initialValue: engine)
        _playerStore = State(initialValue: PlayerStore(audioEngine: engine, launchSignpost: launchSignpost))
    }

    var body: some Scene {
        WindowGroup {
            ZStack {
                if showSplash {
                    LaunchSplashView()
                        .transition(.opacity)
                        .zIndex(2)
                } else if !onboardingDone && !playerStore.authState.isRestoringOrCached && !flowlyAccount.isSignedIn {
                    OnboardingAuthView {
                        withAnimation(.easeInOut(duration: 0.35)) {
                            onboardingDone = true
                        }
                    }
                    .transition(.opacity)
                    .zIndex(1)
                } else {
                    ContentView()
                        .transition(.opacity)
                        .onAppear {
                            playerStore.markFirstHomeRendered()
                        }
                }
            }
            .environment(audioEngine)
            .environment(playerStore)
            .environment(connectService)
            .environment(flowlyAccount)
            .preferredColorScheme(.dark)
            .task(id: playerStore.isInitialRestoreReady) {
                if playerStore.isInitialRestoreReady {
                    if showSplash {
                        withAnimation(.easeOut(duration: 0.2)) {
                            showSplash = false
                        }
                    }
                    try? await Task.sleep(nanoseconds: 400_000_000)
                    connectService.startBrowsing()
                }
            }
            .onAppear {
                configureAudioSession()
            }
            .onChange(of: scenePhase) { _, newPhase in
                PerformanceCoordinator.shared.updateScenePhase(newPhase == .active)
                if newPhase == .active {
                    connectService.resyncIfNeeded()
                    playerStore.handleScenePhaseDidBecomeActive()
                } else if newPhase == .background {
                    playerStore.saveStateNow()
                    playerStore.handleScenePhaseDidEnterBackground()
                } else if newPhase == .inactive {
                    playerStore.saveStateNow()
                }
            }
        }
    }

    private func configureAudioSession() {
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.playback, mode: .default, options: [])
            try session.setActive(true)
        } catch {
            print("AVAudioSession setup error: \(error)")
        }
    }
}
