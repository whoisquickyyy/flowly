import SwiftUI
import AVFoundation

struct VideoshotBackgroundView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    let videoURL: URL
    var isPlaying: Bool = true
    var hideScrim: Bool = false
    var onVideoReadyChanged: ((Bool) -> Void)? = nil

    @State private var isReady = false
    @State private var didFail = false

    private var effectiveShouldPlay: Bool {
        isPlaying
            && scenePhase == .active
            && !reduceMotion
            && !ProcessInfo.processInfo.isLowPowerModeEnabled
            && !didFail
    }

    var body: some View {
        ZStack {
            if !didFail && !reduceMotion && !ProcessInfo.processInfo.isLowPowerModeEnabled {
                LoopedVideoPlayer(
                    url: videoURL,
                    isPlaying: effectiveShouldPlay,
                    onReadyChanged: { ready in
                        withAnimation(.easeInOut(duration: 0.45)) {
                            isReady = ready
                        }
                        onVideoReadyChanged?(ready)
                    },
                    onFailed: {
                        withAnimation(.easeInOut(duration: 0.3)) {
                            isReady = false
                            didFail = true
                        }
                        onVideoReadyChanged?(false)
                    }
                )
                .opacity(isReady ? 1 : 0)
                .ignoresSafeArea()
            }

            if isReady && !hideScrim {
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.42), location: 0.0),
                        .init(color: .clear, location: 0.24),
                        .init(color: .black.opacity(0.40), location: 0.58),
                        .init(color: .black.opacity(0.92), location: 1.0)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .ignoresSafeArea()
                .transition(.opacity)
            }
        }
        .onChange(of: videoURL) { _, _ in
            isReady = false
            didFail = false
            onVideoReadyChanged?(false)
        }
        .animation(.easeInOut(duration: 0.22), value: hideScrim)
    }
}

private struct LoopedVideoPlayer: UIViewRepresentable {
    let url: URL
    let isPlaying: Bool
    let onReadyChanged: (Bool) -> Void
    let onFailed: () -> Void

    func makeUIView(context: Context) -> PlayerContainerView {
        let view = PlayerContainerView()
        view.onReadyChanged = onReadyChanged
        view.onFailed = onFailed
        view.configure(url: url, shouldPlay: isPlaying)
        return view
    }

    func updateUIView(_ uiView: PlayerContainerView, context: Context) {
        uiView.onReadyChanged = onReadyChanged
        uiView.onFailed = onFailed
        if uiView.currentURL != url {
            uiView.configure(url: url, shouldPlay: isPlaying)
        } else {
            uiView.setPlaying(isPlaying)
        }
    }

    static func dismantleUIView(_ uiView: PlayerContainerView, coordinator: ()) {
        uiView.tearDown()
    }

    final class PlayerContainerView: UIView {
        private var queuePlayer: AVQueuePlayer?
        private var looper: AVPlayerLooper?
        private let playerLayer = AVPlayerLayer()
        private(set) var currentURL: URL?
        private var shouldPlay = true
        private var foregroundObserver: NSObjectProtocol?
        private var backgroundObserver: NSObjectProtocol?
        private var readyObserver: NSKeyValueObservation?
        private var statusObserver: NSKeyValueObservation?
        var onReadyChanged: ((Bool) -> Void)?
        var onFailed: (() -> Void)?

        override init(frame: CGRect) {
            super.init(frame: frame)
            backgroundColor = .clear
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

            backgroundObserver = NotificationCenter.default.addObserver(
                forName: UIApplication.didEnterBackgroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                self?.queuePlayer?.pause()
            }
        }

        deinit {
            if let obs = foregroundObserver {
                NotificationCenter.default.removeObserver(obs)
            }
            if let obs = backgroundObserver {
                NotificationCenter.default.removeObserver(obs)
            }
            tearDown()
        }

        required init?(coder: NSCoder) {
            fatalError("init(coder:) has not been implemented")
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            playerLayer.frame = bounds
        }

        func tearDown() {
            readyObserver?.invalidate()
            readyObserver = nil
            statusObserver?.invalidate()
            statusObserver = nil
            looper?.disableLooping()
            looper = nil
            queuePlayer?.pause()
            queuePlayer?.removeAllItems()
            queuePlayer = nil
            playerLayer.player = nil
        }

        func configure(url: URL, shouldPlay: Bool) {
            currentURL = url
            self.shouldPlay = shouldPlay
            tearDown()
            onReadyChanged?(false)

            Task.detached(priority: .utility) {
                let asset = AVURLAsset(url: url)
                let item = AVPlayerItem(asset: asset)
                await MainActor.run { [weak self] in
                    guard let self, self.currentURL == url else { return }
                    let player = AVQueuePlayer(playerItem: item)
                    player.isMuted = true
                    player.allowsExternalPlayback = false
                    player.automaticallyWaitsToMinimizeStalling = false
                    player.preventsDisplaySleepDuringVideoPlayback = false
                    player.actionAtItemEnd = .none
                    let looper = AVPlayerLooper(player: player, templateItem: item)

                    self.queuePlayer = player
                    self.looper = looper
                    self.playerLayer.player = player

                    self.readyObserver = self.playerLayer.observe(\.isReadyForDisplay, options: [.initial, .new]) { [weak self] layer, _ in
                        guard let self, self.currentURL == url else { return }
                        if layer.isReadyForDisplay {
                            DispatchQueue.main.async {
                                self.onReadyChanged?(true)
                            }
                        }
                    }

                    self.statusObserver = item.observe(\.status, options: [.new]) { [weak self] item, _ in
                        guard let self, self.currentURL == url else { return }
                        if item.status == .failed {
                            DispatchQueue.main.async {
                                self.tearDown()
                                self.onFailed?()
                            }
                        }
                    }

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

/// Fetches animated album covers from Apple Music catalog (same approach as Vitrine SGMotionCatalog.m).
actor AppleMusicMotionService {
    static let shared = AppleMusicMotionService()

    private let tokenKey = "flowly_am_motion_token"
    private let userAgent = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15"
    private var cache: [String: URL?] = [:]

    func fetchMotionURL(artist: String, album: String) async -> URL? {
        let key = "\(artist.lowercased())|\(album.lowercased())"
        if let cached = cache[key] {
            return cached
        }
        guard !artist.isEmpty else { return nil }
        guard let token = await validToken() else { return nil }

        let queryTerm = album.isEmpty ? artist : "\(artist) \(album)"
        guard var comps = URLComponents(string: "https://amp-api.music.apple.com/v1/catalog/us/search") else {
            return nil
        }
        comps.queryItems = [
            URLQueryItem(name: "term", value: queryTerm),
            URLQueryItem(name: "types", value: "albums"),
            URLQueryItem(name: "limit", value: "5"),
            URLQueryItem(name: "extend", value: "editorialVideo")
        ]
        guard let url = comps.url else { return nil }

        var req = URLRequest(url: url)
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue("https://music.apple.com", forHTTPHeaderField: "Origin")
        req.setValue(userAgent, forHTTPHeaderField: "User-Agent")

        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            return nil
        }
        if http.statusCode == 401 {
            UserDefaults.standard.removeObject(forKey: tokenKey)
            return nil
        }
        guard http.statusCode == 200,
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let results = json["results"] as? [String: Any],
              let albums = results["albums"] as? [String: Any],
              let items = albums["data"] as? [[String: Any]] else {
            cache[key] = nil
            return nil
        }

        let normArtist = normalize(artist)
        for item in items {
            guard let attrs = item["attributes"] as? [String: Any] else { continue }
            let itemArtist = normalize((attrs["artistName"] as? String) ?? "")
            if !normArtist.isEmpty && !itemArtist.isEmpty &&
               !itemArtist.contains(normArtist) && !normArtist.contains(itemArtist) {
                continue
            }
            if let editorial = attrs["editorialVideo"] as? [String: Any] {
                for variant in ["motionTallVideo3x4", "motionDetailTall", "motionSquareVideo1x1", "motionDetailSquare"] {
                    if let obj = editorial[variant] as? [String: Any],
                       let str = obj["video"] as? String,
                       let videoURL = URL(string: str) {
                        cache[key] = videoURL
                        return videoURL
                    }
                }
            }
        }
        cache[key] = nil
        return nil
    }

    private func normalize(_ str: String) -> String {
        str.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
            .lowercased()
            .replacingOccurrences(of: "[^\\p{L}\\p{N}]", with: "", options: .regularExpression)
    }

    private func validToken() async -> String? {
        if let stored = UserDefaults.standard.string(forKey: tokenKey), !isExpired(jwt: stored) {
            return stored
        }
        guard let browseURL = URL(string: "https://music.apple.com/us/browse") else { return nil }
        var req = URLRequest(url: browseURL)
        req.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        guard let (htmlData, _) = try? await URLSession.shared.data(for: req),
              let html = String(data: htmlData, encoding: .utf8),
              let scriptRange = html.range(of: #"/assets/index[^"'\s>]*\.js"#, options: .regularExpression),
              let scriptURL = URL(string: String(html[scriptRange]), relativeTo: browseURL) else {
            return nil
        }

        var jsReq = URLRequest(url: scriptURL)
        jsReq.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        guard let (jsData, _) = try? await URLSession.shared.data(for: jsReq),
              let jsText = String(data: jsData, encoding: .utf8) else {
            return nil
        }

        let pattern = #"eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+"#
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return nil }
        let nsRange = NSRange(jsText.startIndex..., in: jsText)
        for match in regex.matches(in: jsText, range: nsRange) {
            guard let r = Range(match.range, in: jsText) else { continue }
            let token = String(jsText[r])
            if isAppleMusicWebToken(token) && !isExpired(jwt: token) {
                UserDefaults.standard.set(token, forKey: tokenKey)
                return token
            }
        }
        return nil
    }

    private func jwtClaims(_ jwt: String) -> [String: Any]? {
        let parts = jwt.split(separator: ".")
        guard parts.count >= 2 else { return nil }
        var b64 = String(parts[1]).replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while b64.count % 4 != 0 { b64.append("=") }
        guard let data = Data(base64Encoded: b64) else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }

    private func isAppleMusicWebToken(_ jwt: String) -> Bool {
        (jwtClaims(jwt)?["iss"] as? String) == "AMPWebPlay"
    }

    private func isExpired(jwt: String) -> Bool {
        guard let exp = jwtClaims(jwt)?["exp"] as? TimeInterval else { return true }
        return Date().timeIntervalSince1970 >= (exp - 3600)
    }
}
