import SwiftUI
import AVFoundation

struct VideoshotBackgroundView: View {
    let videoURL: URL
    var isPlaying: Bool = true

    var body: some View {
        ZStack {
            LoopedVideoPlayer(url: videoURL, isPlaying: isPlaying)
                .ignoresSafeArea()

            LinearGradient(
                stops: [
                    .init(color: .black.opacity(0.32), location: 0.0),
                    .init(color: .clear, location: 0.25),
                    .init(color: .black.opacity(0.35), location: 0.62),
                    .init(color: .black.opacity(0.88), location: 1.0)
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .ignoresSafeArea()
        }
    }
}

private struct LoopedVideoPlayer: UIViewRepresentable {
    let url: URL
    let isPlaying: Bool

    func makeUIView(context: Context) -> PlayerContainerView {
        let view = PlayerContainerView()
        view.configure(url: url, shouldPlay: isPlaying)
        return view
    }

    func updateUIView(_ uiView: PlayerContainerView, context: Context) {
        if uiView.currentURL != url {
            uiView.configure(url: url, shouldPlay: isPlaying)
        } else {
            uiView.setPlaying(isPlaying)
        }
    }

    final class PlayerContainerView: UIView {
        private var queuePlayer: AVQueuePlayer?
        private var looper: AVPlayerLooper?
        private let playerLayer = AVPlayerLayer()
        private(set) var currentURL: URL?
        private var shouldPlay = true
        private var foregroundObserver: NSObjectProtocol?

        override init(frame: CGRect) {
            super.init(frame: frame)
            backgroundColor = .black
            playerLayer.videoGravity = .resizeAspectFill
            layer.addSublayer(playerLayer)

            foregroundObserver = NotificationCenter.default.addObserver(
                forName: UIApplication.willEnterForegroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                guard let self, self.shouldPlay else { return }
                self.queuePlayer?.play()
            }
        }

        deinit {
            if let obs = foregroundObserver {
                NotificationCenter.default.removeObserver(obs)
            }
        }

        required init?(coder: NSCoder) {
            fatalError("init(coder:) has not been implemented")
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            playerLayer.frame = bounds
        }

        func configure(url: URL, shouldPlay: Bool) {
            currentURL = url
            self.shouldPlay = shouldPlay
            looper?.disableLooping()
            queuePlayer?.pause()

            Task.detached(priority: .utility) {
                let asset = AVURLAsset(url: url)
                let item = AVPlayerItem(asset: asset)
                await MainActor.run { [weak self] in
                    guard let self, self.currentURL == url else { return }
                    let player = AVQueuePlayer(playerItem: item)
                    player.isMuted = true
                    player.automaticallyWaitsToMinimizeStalling = false
                    player.preventsDisplaySleepDuringVideoPlayback = false
                    player.actionAtItemEnd = .none
                    let looper = AVPlayerLooper(player: player, templateItem: item)

                    self.queuePlayer = player
                    self.looper = looper
                    self.playerLayer.player = player
                    if self.shouldPlay {
                        player.play()
                    }
                }
            }
        }

        func setPlaying(_ playing: Bool) {
            shouldPlay = playing
            if playing {
                if queuePlayer?.rate == 0 {
                    queuePlayer?.play()
                }
            } else {
                queuePlayer?.pause()
            }
        }
    }
}
