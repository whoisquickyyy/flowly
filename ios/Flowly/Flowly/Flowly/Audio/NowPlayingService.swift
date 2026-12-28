import Foundation
#if canImport(AVFoundation)
import AVFoundation
#endif
#if canImport(MediaPlayer)
import MediaPlayer
#endif
#if canImport(UIKit)
import UIKit
#endif

struct NowPlayingSnapshot: Equatable {
    let trackId: String
    let generation: UInt64
    let title: String
    let artist: String
    let album: String
    let duration: TimeInterval
    let elapsed: TimeInterval
    let playbackRate: Double
    let isPlaying: Bool
    let hasNewArtwork: Bool
    let clearArtwork: Bool
}

enum RemotePlaybackAction {
    case play
    case pause
    case toggle
}

/// Pure, deterministic state coordinator for System Now Playing.
/// Guarantees atomic track-switch resets and rejects stale async updates from older tracks/generations.
struct NowPlayingStateCoordinator {
    private(set) var activeTrackId: String = ""
    private(set) var activeGeneration: UInt64 = 0
    private(set) var stateRevision: UInt64 = 0
    private(set) var lastIsPlaying: Bool = false

    static func targetPlayingState(for action: RemotePlaybackAction, currentlyPlaying: Bool) -> Bool? {
        switch action {
        case .play:
            return currentlyPlaying ? nil : true
        case .pause:
            return currentlyPlaying ? false : nil
        case .toggle:
            return !currentlyPlaying
        }
    }

    static func sanitizeDuration(_ raw: TimeInterval) -> TimeInterval {
        raw.isFinite && raw > 0 ? raw : 0.0
    }

    static func sanitizeElapsed(_ raw: TimeInterval, duration: TimeInterval) -> TimeInterval {
        guard raw.isFinite else { return 0.0 }
        return min(max(0.0, raw), max(0.0, duration))
    }

    @discardableResult
    mutating func resetForTrackSwitch(
        trackId: String,
        generation: UInt64,
        title: String = "",
        artist: String = "",
        album: String = "",
        duration: TimeInterval = 0,
        elapsed: TimeInterval = 0,
        isPlaying: Bool = false,
        playbackRate: Float = 1.0
    ) -> NowPlayingSnapshot {
        activeTrackId = trackId
        activeGeneration = generation
        stateRevision &+= 1
        lastIsPlaying = isPlaying
        let safeDuration = Self.sanitizeDuration(duration)
        let safeElapsed = Self.sanitizeElapsed(elapsed, duration: safeDuration)
        let safeRate = isPlaying ? (playbackRate.isFinite && playbackRate > 0 ? Double(playbackRate) : 1.0) : 0.0
        return NowPlayingSnapshot(
            trackId: trackId,
            generation: generation,
            title: title,
            artist: artist,
            album: album,
            duration: safeDuration,
            elapsed: safeElapsed,
            playbackRate: safeRate,
            isPlaying: isPlaying,
            hasNewArtwork: false,
            clearArtwork: true
        )
    }

    mutating func applyPlaybackStateChange(
        trackId: String,
        generation: UInt64,
        title: String,
        artist: String,
        album: String,
        duration: TimeInterval,
        elapsed: TimeInterval,
        isPlaying: Bool,
        playbackRate: Float = 1.0
    ) -> NowPlayingSnapshot? {
        guard !trackId.isEmpty else { return nil }
        if !activeTrackId.isEmpty || activeGeneration > 0 {
            guard trackId == activeTrackId, generation >= activeGeneration else {
                return nil
            }
        } else {
            activeTrackId = trackId
        }
        activeGeneration = max(activeGeneration, generation)
        stateRevision &+= 1
        lastIsPlaying = isPlaying
        let safeDuration = Self.sanitizeDuration(duration)
        let safeElapsed = Self.sanitizeElapsed(elapsed, duration: safeDuration)
        let safeRate = isPlaying ? (playbackRate.isFinite && playbackRate > 0 ? Double(playbackRate) : 1.0) : 0.0
        return NowPlayingSnapshot(
            trackId: trackId,
            generation: activeGeneration,
            title: title,
            artist: artist,
            album: album,
            duration: safeDuration,
            elapsed: safeElapsed,
            playbackRate: safeRate,
            isPlaying: isPlaying,
            hasNewArtwork: false,
            clearArtwork: false
        )
    }

    mutating func applyUpdate(
        trackId: String,
        generation: UInt64,
        expectedStateRevision: UInt64? = nil,
        title: String,
        artist: String,
        album: String,
        duration: TimeInterval,
        elapsed: TimeInterval,
        isPlaying: Bool,
        playbackRate: Float = 1.0,
        hasNewArtwork: Bool,
        clearArtwork: Bool
    ) -> NowPlayingSnapshot? {
        guard !trackId.isEmpty else { return nil }
        if let expectedStateRevision, expectedStateRevision != stateRevision {
            return nil
        }
        if !activeTrackId.isEmpty || activeGeneration > 0 {
            guard trackId == activeTrackId, generation >= activeGeneration else {
                return nil
            }
        } else {
            activeTrackId = trackId
        }
        activeGeneration = max(activeGeneration, generation)
        lastIsPlaying = isPlaying
        let safeDuration = Self.sanitizeDuration(duration)
        let safeElapsed = Self.sanitizeElapsed(elapsed, duration: safeDuration)
        let safeRate = isPlaying ? (playbackRate.isFinite && playbackRate > 0 ? Double(playbackRate) : 1.0) : 0.0
        return NowPlayingSnapshot(
            trackId: trackId,
            generation: activeGeneration,
            title: title,
            artist: artist,
            album: album,
            duration: safeDuration,
            elapsed: safeElapsed,
            playbackRate: safeRate,
            isPlaying: isPlaying,
            hasNewArtwork: hasNewArtwork,
            clearArtwork: clearArtwork
        )
    }
}

#if canImport(MediaPlayer) && canImport(UIKit)
final class NowPlayingService {
    private let commandCenter = MPRemoteCommandCenter.shared()
    private var stateCoordinator = NowPlayingStateCoordinator()
    private var activeTrackId: String?
    private var activeGeneration: UInt64 = 0
    private var motionTask: Task<Void, Never>?
    private static let motionRenderQueue = DispatchQueue(label: "dev.flowly.motionRender", qos: .utility)
    private static let sharedCIContext = CIContext(options: [.useSoftwareRenderer: false])

    private lazy var motionCacheDir: URL = {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = base.appendingPathComponent("flowly_lock_motion", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }()

    var currentStateRevision: UInt64 { stateCoordinator.stateRevision }

    private func runOnMainSync(_ work: @escaping @MainActor () -> Void) {
        if Thread.isMainThread {
            MainActor.assumeIsolated { work() }
        } else {
            DispatchQueue.main.sync {
                MainActor.assumeIsolated { work() }
            }
        }
    }

    func configureHandlers(
        onPlay: @escaping @MainActor () -> Void,
        onPause: @escaping @MainActor () -> Void,
        onTogglePlayPause: @escaping @MainActor () -> Void,
        onNext: @escaping () -> Void,
        onPrevious: @escaping () -> Void,
        onSeek: @escaping (TimeInterval) -> Void,
        onLike: @escaping () -> Void
    ) {
        runOnMainSync {
            UIApplication.shared.beginReceivingRemoteControlEvents()
        }
        commandCenter.playCommand.isEnabled = true
        commandCenter.playCommand.removeTarget(nil)
        commandCenter.playCommand.addTarget { [weak self] _ in
            self?.runOnMainSync {
                PerformanceCoordinator.shared.recordEvent(category: "RemoteCmd", message: "playCommand")
                onPlay()
            }
            return .success
        }
        commandCenter.pauseCommand.isEnabled = true
        commandCenter.pauseCommand.removeTarget(nil)
        commandCenter.pauseCommand.addTarget { [weak self] _ in
            self?.runOnMainSync {
                PerformanceCoordinator.shared.recordEvent(category: "RemoteCmd", message: "pauseCommand")
                onPause()
            }
            return .success
        }
        commandCenter.togglePlayPauseCommand.isEnabled = true
        commandCenter.togglePlayPauseCommand.removeTarget(nil)
        commandCenter.togglePlayPauseCommand.addTarget { [weak self] _ in
            self?.runOnMainSync {
                PerformanceCoordinator.shared.recordEvent(category: "RemoteCmd", message: "togglePlayPauseCommand")
                onTogglePlayPause()
            }
            return .success
        }
        commandCenter.nextTrackCommand.isEnabled = true
        commandCenter.nextTrackCommand.removeTarget(nil)
        commandCenter.nextTrackCommand.addTarget { _ in
            onNext()
            return .success
        }
        commandCenter.previousTrackCommand.isEnabled = true
        commandCenter.previousTrackCommand.removeTarget(nil)
        commandCenter.previousTrackCommand.addTarget { _ in
            onPrevious()
            return .success
        }
        commandCenter.changePlaybackPositionCommand.isEnabled = true
        commandCenter.changePlaybackPositionCommand.removeTarget(nil)
        commandCenter.changePlaybackPositionCommand.addTarget { event in
            guard let posEvent = event as? MPChangePlaybackPositionCommandEvent else {
                return .commandFailed
            }
            onSeek(posEvent.positionTime)
            return .success
        }
        commandCenter.likeCommand.isEnabled = true
        commandCenter.likeCommand.isActive = false
        commandCenter.likeCommand.localizedTitle = "Нравится"
        commandCenter.likeCommand.removeTarget(nil)
        commandCenter.likeCommand.addTarget { _ in
            onLike()
            return .success
        }
    }

    func updateLikeStatus(_ isLiked: Bool) {
        commandCenter.likeCommand.isEnabled = true
        commandCenter.likeCommand.isActive = isLiked
        commandCenter.likeCommand.localizedTitle = isLiked ? "Убрать лайк" : "Нравится"
    }

    /// Atomically resets Now Playing on track switch so stale completed duration/elapsed/artwork never persist.
    func resetForTrackSwitch(
        trackId: String,
        generation: UInt64,
        title: String = "",
        artist: String = "",
        album: String = "",
        duration: TimeInterval = 0,
        elapsed: TimeInterval = 0,
        isPlaying: Bool = false,
        playbackRate: Float = 1.0,
        isLiked: Bool? = nil
    ) {
        activeTrackId = trackId
        activeGeneration = generation
        motionTask?.cancel()
        motionTask = nil

        if let isLiked {
            updateLikeStatus(isLiked)
        }

        let snapshot = stateCoordinator.resetForTrackSwitch(
            trackId: trackId,
            generation: generation,
            title: title,
            artist: artist,
            album: album,
            duration: duration,
            elapsed: elapsed,
            isPlaying: isPlaying,
            playbackRate: playbackRate
        )

        if trackId.isEmpty {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            MPNowPlayingInfoCenter.default().playbackState = .stopped
            return
        }

        let info: [String: Any] = [
            MPMediaItemPropertyTitle: snapshot.title,
            MPMediaItemPropertyArtist: snapshot.artist,
            MPMediaItemPropertyAlbumTitle: snapshot.album,
            MPMediaItemPropertyPlaybackDuration: snapshot.duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: snapshot.elapsed,
            MPNowPlayingInfoPropertyPlaybackRate: snapshot.playbackRate,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue
        ]
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = snapshot.isPlaying ? .playing : .paused
    }

    func updatePlaybackState(
        trackId: String,
        generation: UInt64,
        title: String,
        artist: String,
        album: String,
        duration: TimeInterval,
        elapsed: TimeInterval,
        isPlaying: Bool,
        playbackRate: Float = 1.0,
        isLiked: Bool? = nil
    ) {
        guard let snapshot = stateCoordinator.applyPlaybackStateChange(
            trackId: trackId,
            generation: generation,
            title: title,
            artist: artist,
            album: album,
            duration: duration,
            elapsed: elapsed,
            isPlaying: isPlaying,
            playbackRate: playbackRate
        ) else {
            return
        }

        if let isLiked {
            updateLikeStatus(isLiked)
        }

        var info = MPNowPlayingInfoCenter.default().nowPlayingInfo ?? [:]
        info[MPMediaItemPropertyTitle] = snapshot.title
        info[MPMediaItemPropertyArtist] = snapshot.artist
        info[MPMediaItemPropertyAlbumTitle] = snapshot.album
        info[MPMediaItemPropertyPlaybackDuration] = snapshot.duration
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = snapshot.elapsed
        info[MPNowPlayingInfoPropertyPlaybackRate] = snapshot.playbackRate
        info[MPNowPlayingInfoPropertyDefaultPlaybackRate] = 1.0
        info[MPNowPlayingInfoPropertyMediaType] = MPNowPlayingInfoMediaType.audio.rawValue
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = snapshot.isPlaying ? .playing : .paused
    }

    func update(
        trackId: String? = nil,
        generation: UInt64? = nil,
        expectedStateRevision: UInt64? = nil,
        title: String,
        artist: String,
        album: String,
        duration: TimeInterval,
        elapsed: TimeInterval,
        isPlaying: Bool,
        playbackRate: Float = 1.0,
        artwork: UIImage? = nil,
        clearArtwork: Bool = false,
        isLiked: Bool? = nil
    ) {
        let resolvedTrackId = trackId ?? stateCoordinator.activeTrackId
        let resolvedGen = generation ?? stateCoordinator.activeGeneration
        guard let snapshot = stateCoordinator.applyUpdate(
            trackId: resolvedTrackId,
            generation: resolvedGen,
            expectedStateRevision: expectedStateRevision,
            title: title,
            artist: artist,
            album: album,
            duration: duration,
            elapsed: elapsed,
            isPlaying: isPlaying,
            playbackRate: playbackRate,
            hasNewArtwork: artwork != nil,
            clearArtwork: clearArtwork
        ) else {
            return
        }

        if let isLiked {
            updateLikeStatus(isLiked)
        }

        let currentCenterInfo = MPNowPlayingInfoCenter.default().nowPlayingInfo ?? [:]
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: snapshot.title,
            MPMediaItemPropertyArtist: snapshot.artist,
            MPMediaItemPropertyAlbumTitle: snapshot.album,
            MPMediaItemPropertyPlaybackDuration: snapshot.duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: snapshot.elapsed,
            MPNowPlayingInfoPropertyPlaybackRate: snapshot.playbackRate,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue
        ]
        if let artwork {
            info[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: artwork.size) { _ in artwork }
        } else if !clearArtwork, let existing = currentCenterInfo[MPMediaItemPropertyArtwork] {
            info[MPMediaItemPropertyArtwork] = existing
        }

        // Preserve any iOS 26+ animated artwork keys only when not clearing for a new track
        if !clearArtwork, #available(iOS 26.0, *) {
            if let anim34 = currentCenterInfo[MPNowPlayingInfoProperty3x4AnimatedArtwork] {
                info[MPNowPlayingInfoProperty3x4AnimatedArtwork] = anim34
            }
            if let anim11 = currentCenterInfo[MPNowPlayingInfoProperty1x1AnimatedArtwork] {
                info[MPNowPlayingInfoProperty1x1AnimatedArtwork] = anim11
            }
        }

        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = snapshot.isPlaying ? .playing : .paused
    }

    /// iOS 26+ / 27+ Lock Screen full-screen animated artwork (videoshot or 3:4 full-screen cover clip).
    func updateAnimatedArtwork(trackId: String, generation: UInt64, videoshotURL: URL?, coverImage: UIImage?) {
        guard generation >= activeGeneration else { return }
        activeTrackId = trackId
        activeGeneration = generation
        motionTask?.cancel()

        guard #available(iOS 26.0, *) else { return }

        // Respect Low Power Mode and elevated thermal states
        let proc = ProcessInfo.processInfo
        if proc.isLowPowerModeEnabled || proc.thermalState == .serious || proc.thermalState == .critical {
            return
        }

        // Clear stale animated artwork immediately when updating
        if var info = MPNowPlayingInfoCenter.default().nowPlayingInfo {
            info.removeValue(forKey: MPNowPlayingInfoProperty3x4AnimatedArtwork)
            info.removeValue(forKey: MPNowPlayingInfoProperty1x1AnimatedArtwork)
            MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        }

        let supported = MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys
        let wants3x4 = supported.contains(MPNowPlayingInfoProperty3x4AnimatedArtwork)
        let wants1x1 = supported.contains(MPNowPlayingInfoProperty1x1AnimatedArtwork)
        guard wants3x4 || wants1x1 else { return }

        let targetKey = wants3x4 ? MPNowPlayingInfoProperty3x4AnimatedArtwork : MPNowPlayingInfoProperty1x1AnimatedArtwork
        let targetRatio: CGFloat = wants3x4 ? 0.75 : 1.0
        let safeId = trackId.replacingOccurrences(of: "/", with: "_")
        let cacheDir = motionCacheDir

        motionTask = Task.detached(priority: .utility) { [weak self] in
            // Debounce rapid track swipes so we don't encode MP4s for skipped tracks
            try? await Task.sleep(for: .seconds(2.5))
            guard !Task.isCancelled, let self else { return }
            let stillAllowed = await MainActor.run { PerformanceCoordinator.shared.shouldPlayVideoArtwork }
            guard stillAllowed else { return }
            await MainActor.run { PerformanceCoordinator.shared.beginTrackedTask() }
            defer { Task { @MainActor in PerformanceCoordinator.shared.endTrackedTask() } }

            let clipURL: URL?
            var preview: UIImage? = coverImage

            if let videoshotURL {
                let rawURL = cacheDir.appendingPathComponent("raw_\(safeId).mp4")
                let shapedURL = cacheDir.appendingPathComponent("vs_\(safeId)_\(wants3x4 ? "3x4" : "1x1").mp4")

                if !FileManager.default.fileExists(atPath: shapedURL.path) {
                    if !FileManager.default.fileExists(atPath: rawURL.path) {
                        if let (tmp, _) = try? await URLSession.shared.download(from: videoshotURL) {
                            try? FileManager.default.removeItem(at: rawURL)
                            try? FileManager.default.moveItem(at: tmp, to: rawURL)
                        }
                    }
                    if FileManager.default.fileExists(atPath: rawURL.path) {
                        _ = await Self.cropVideo(input: rawURL, output: shapedURL, targetRatio: targetRatio)
                        Self.pruneMotionCacheIfNeeded(in: cacheDir, maxBytes: 150 * 1024 * 1024)
                    }
                }

                if FileManager.default.fileExists(atPath: shapedURL.path) {
                    clipURL = shapedURL
                    if let poster = await Self.firstFrame(of: shapedURL) {
                        preview = poster
                    }
                } else {
                    clipURL = nil
                }
            } else if let coverImage {
                // Full-screen 3:4 cover motion clip when there is no videoshot (Atmosphere Motion 2.0)
                let coverClipURL = cacheDir.appendingPathComponent("cover_v2_\(safeId)_\(wants3x4 ? "3x4" : "1x1").mp4")
                if !FileManager.default.fileExists(atPath: coverClipURL.path) {
                    let size = wants3x4 ? CGSize(width: 720, height: 960) : CGSize(width: 720, height: 720)
                    _ = await Self.renderFullCoverClipAsync(cover: coverImage, to: coverClipURL, size: size)
                    Self.pruneMotionCacheIfNeeded(in: cacheDir, maxBytes: 150 * 1024 * 1024)
                }
                clipURL = FileManager.default.fileExists(atPath: coverClipURL.path) ? coverClipURL : nil
            } else {
                clipURL = nil
            }

            guard !Task.isCancelled, let finalClipURL = clipURL else { return }

            let fallbackPreview = preview
            let animatedArtwork = MPMediaItemAnimatedArtwork(
                artworkID: finalClipURL.lastPathComponent,
                previewImageRequestHandler: { wantedSize, completion in
                    completion(Self.filledImage(fallbackPreview, to: wantedSize))
                },
                videoAssetFileURLRequestHandler: { _, completion in
                    completion(finalClipURL)
                }
            )

            await MainActor.run {
                guard self.activeTrackId == trackId, self.activeGeneration == generation else { return }
                var info = MPNowPlayingInfoCenter.default().nowPlayingInfo ?? [:]
                info[targetKey] = animatedArtwork
                MPNowPlayingInfoCenter.default().nowPlayingInfo = info
            }
        }
    }

    private static func filledImage(_ image: UIImage?, to size: CGSize) -> UIImage? {
        guard let image, size.width > 1, size.height > 1,
              image.size.width > 0, image.size.height > 0 else { return image }
        let rounded = CGSize(width: round(size.width), height: round(size.height))
        let format = UIGraphicsImageRendererFormat.preferred()
        format.scale = 1
        format.opaque = true
        let scale = max(rounded.width / image.size.width, rounded.height / image.size.height)
        let drawn = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        return UIGraphicsImageRenderer(size: rounded, format: format).image { _ in
            image.draw(in: CGRect(
                x: (rounded.width - drawn.width) / 2,
                y: (rounded.height - drawn.height) / 2,
                width: drawn.width,
                height: drawn.height
            ))
        }
    }

    private static func firstFrame(of url: URL) async -> UIImage? {
        let asset = AVURLAsset(url: url)
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        guard let cg = try? await gen.image(at: .zero).image else { return nil }
        return UIImage(cgImage: cg)
    }

    private static func cropVideo(input: URL, output: URL, targetRatio: CGFloat) async -> Bool {
        let asset = AVURLAsset(url: input)
        guard let videoTrack = try? await asset.loadTracks(withMediaType: .video).first else { return false }
        let natural = (try? await videoTrack.load(.naturalSize)) ?? .zero
        let transform = (try? await videoTrack.load(.preferredTransform)) ?? .identity
        let transformed = natural.applying(transform)
        let srcW = abs(transformed.width)
        let srcH = abs(transformed.height)
        guard srcW > 0, srcH > 0 else { return false }

        let srcRatio = srcW / srcH
        if abs(srcRatio - targetRatio) <= 0.03 {
            try? FileManager.default.removeItem(at: output)
            return (try? FileManager.default.copyItem(at: input, to: output)) != nil
        }

        let cropW: CGFloat
        let cropH: CGFloat
        if srcRatio > targetRatio {
            cropH = srcH
            cropW = floor(srcH * targetRatio / 2) * 2
        } else {
            cropW = srcW
            cropH = floor(srcW / targetRatio / 2) * 2
        }
        let originX = (srcW - cropW) / 2
        let originY = (srcH - cropH) / 2

        let composition = AVMutableVideoComposition()
        composition.renderSize = CGSize(width: cropW, height: cropH)
        composition.frameDuration = CMTime(value: 1, timescale: 30)

        let instruction = AVMutableVideoCompositionInstruction()
        let duration = (try? await asset.load(.duration)) ?? CMTime(seconds: 5, preferredTimescale: 600)
        instruction.timeRange = CMTimeRange(start: .zero, duration: duration)

        let layerInst = AVMutableVideoCompositionLayerInstruction(assetTrack: videoTrack)
        let shift = transform.concatenating(CGAffineTransform(translationX: -originX, y: -originY))
        layerInst.setTransform(shift, at: .zero)
        instruction.layerInstructions = [layerInst]
        composition.instructions = [instruction]

        try? FileManager.default.removeItem(at: output)
        guard let exporter = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetHighestQuality) else {
            return false
        }
        exporter.outputURL = output
        exporter.outputFileType = .mp4
        exporter.videoComposition = composition
        await exporter.export()
        return exporter.status == .completed
    }

    /// Renders a smooth 3:4 full-screen cover clip on a dedicated serial queue (never blocking Swift's cooperative pool).
    private static func renderFullCoverClipAsync(cover: UIImage, to output: URL, size: CGSize) async -> Bool {
        await withCheckedContinuation { continuation in
            motionRenderQueue.async {
                try? FileManager.default.removeItem(at: output)
                guard let writer = try? AVAssetWriter(outputURL: output, fileType: .mp4) else {
                    continuation.resume(returning: false)
                    return
                }

                let settings: [String: Any] = [
                    AVVideoCodecKey: AVVideoCodecType.h264,
                    AVVideoWidthKey: Int(size.width),
                    AVVideoHeightKey: Int(size.height),
                    AVVideoCompressionPropertiesKey: [
                        AVVideoAverageBitRateKey: 2_500_000,
                        AVVideoMaxKeyFrameIntervalKey: 30
                    ]
                ]
                let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
                input.expectsMediaDataInRealTime = false
                let attrs: [String: Any] = [
                    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                    kCVPixelBufferWidthKey as String: Int(size.width),
                    kCVPixelBufferHeightKey as String: Int(size.height)
                ]
                let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: attrs)
                guard writer.canAdd(input) else {
                    continuation.resume(returning: false)
                    return
                }
                writer.add(input)
                guard writer.startWriting() else {
                    continuation.resume(returning: false)
                    return
                }
                writer.startSession(atSourceTime: .zero)

                let blurredBg = makeBlurredBackdrop(cover: cover, size: size)
                let totalFrames = 90
                let fps: Int32 = 30
                var frameIdx = 0
                var finished = false

                input.requestMediaDataWhenReady(on: motionRenderQueue) {
                    while input.isReadyForMoreMediaData && frameIdx < totalFrames {
                        let phase = 0.5 - 0.5 * cos(Double(frameIdx) / Double(totalFrames) * .pi * 2.0)
                        let zoom = 1.0 + 0.024 * phase
                        if let pb = makeFrameBuffer(
                            bg: blurredBg,
                            cover: cover,
                            size: size,
                            zoom: zoom,
                            pool: adaptor.pixelBufferPool
                        ) {
                            let pts = CMTime(value: CMTimeValue(frameIdx), timescale: fps)
                            adaptor.append(pb, withPresentationTime: pts)
                        }
                        frameIdx += 1
                    }
                    if frameIdx >= totalFrames && !finished {
                        finished = true
                        input.markAsFinished()
                        writer.finishWriting {
                            continuation.resume(returning: writer.status == .completed)
                        }
                    }
                }
            }
        }
    }

    private static func pruneMotionCacheIfNeeded(in dir: URL, maxBytes: UInt64) {
        let fm = FileManager.default
        guard let urls = try? fm.contentsOfDirectory(
            at: dir,
            includingPropertiesForKeys: [.fileSizeKey, .contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else { return }

        var entries: [(url: URL, size: UInt64, date: Date)] = []
        var total: UInt64 = 0
        for url in urls {
            guard let vals = try? url.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey]),
                  let size = vals.fileSize else { continue }
            let uSize = UInt64(max(size, 0))
            total += uSize
            entries.append((url, uSize, vals.contentModificationDate ?? .distantPast))
        }
        guard total > maxBytes else { return }
        entries.sort { $0.date < $1.date }
        for entry in entries {
            try? fm.removeItem(at: entry.url)
            total = total > entry.size ? total - entry.size : 0
            if total <= maxBytes { break }
        }
    }

    private static func makeBlurredBackdrop(cover: UIImage, size: CGSize) -> UIImage {
        let format = UIGraphicsImageRendererFormat.preferred()
        format.scale = 1
        format.opaque = true
        let base = UIGraphicsImageRenderer(size: size, format: format).image { ctx in
            let scale = max(size.width / max(cover.size.width, 1), size.height / max(cover.size.height, 1))
            let drawn = CGSize(width: cover.size.width * scale, height: cover.size.height * scale)
            cover.draw(in: CGRect(
                x: (size.width - drawn.width) / 2,
                y: (size.height - drawn.height) / 2,
                width: drawn.width,
                height: drawn.height
            ))
            UIColor.black.withAlphaComponent(0.32).setFill()
            ctx.fill(CGRect(origin: .zero, size: size))
        }
        guard let ciImg = CIImage(image: base) else { return base }
        let filter = CIFilter(name: "CIGaussianBlur")
        filter?.setValue(ciImg, forKey: kCIInputImageKey)
        filter?.setValue(28.0, forKey: kCIInputRadiusKey)
        if let out = filter?.outputImage {
            if let cg = sharedCIContext.createCGImage(out, from: ciImg.extent) {
                return UIImage(cgImage: cg)
            }
        }
        return base
    }

    private static func makeFrameBuffer(
        bg: UIImage,
        cover: UIImage,
        size: CGSize,
        zoom: CGFloat,
        pool: CVPixelBufferPool?
    ) -> CVPixelBuffer? {
        var pb: CVPixelBuffer?
        if let pool {
            CVPixelBufferPoolCreatePixelBuffer(nil, pool, &pb)
        } else {
            CVPixelBufferCreate(nil, Int(size.width), Int(size.height), kCVPixelFormatType_32BGRA, nil, &pb)
        }
        guard let pixelBuffer = pb else { return nil }
        CVPixelBufferLockBaseAddress(pixelBuffer, [])
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, []) }

        guard let baseAddr = CVPixelBufferGetBaseAddress(pixelBuffer) else { return nil }
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: baseAddr,
            width: Int(size.width),
            height: Int(size.height),
            bitsPerComponent: 8,
            bytesPerRow: CVPixelBufferGetBytesPerRow(pixelBuffer),
            space: colorSpace,
            bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
        ) else { return nil }

        UIGraphicsPushContext(ctx)
        ctx.translateBy(x: 0, y: size.height)
        ctx.scaleBy(x: 1, y: -1)

        bg.draw(in: CGRect(origin: .zero, size: size))

        // Centered square cover with rounded corners
        let side = size.width * 0.78 * zoom
        let rect = CGRect(
            x: (size.width - side) / 2,
            y: (size.height - side) / 2 - size.height * 0.03,
            width: side,
            height: side
        )
        let path = UIBezierPath(roundedRect: rect, cornerRadius: 22)
        ctx.saveGState()
        path.addClip()
        cover.draw(in: rect)
        ctx.restoreGState()

        UIGraphicsPopContext()
        return pixelBuffer
    }

    #if DEBUG
    var qaNowPlayingState: (trackId: String?, isPlaying: Bool) {
        (stateCoordinator.activeTrackId.isEmpty ? nil : stateCoordinator.activeTrackId, stateCoordinator.lastIsPlaying)
    }
    #endif
}
#endif
