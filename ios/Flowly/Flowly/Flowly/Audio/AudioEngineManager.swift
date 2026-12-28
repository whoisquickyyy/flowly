import Foundation
import AVFoundation
import AudioToolbox
import Observation
import os

@_silgen_name("flowly_stream_pull_pcm")
private func flowly_stream_pull_pcm(
    _ handlePtr: UInt64,
    _ expectedGen: UInt64,
    _ outLeft: UnsafeMutablePointer<Float>,
    _ outRight: UnsafeMutablePointer<Float>,
    _ frameCount: UInt32,
    _ outFramesWritten: UnsafeMutablePointer<UInt32>,
    _ outState: UnsafeMutablePointer<UInt8>
) -> Bool

@Observable
final class PlaybackProgress {
    var currentTimeSec: Double = 0
    var durationSec: Double = 0
}

@Observable
final class AudioVisualizerState {
    var bands: [CGFloat] = [0.12, 0.18, 0.24, 0.20, 0.14, 0.10]
}

enum AutoMixTransitionState: String, Codable, Sendable {
    case idle = "Idle"
    case preparing = "Preparing"
    case ready = "Ready"
    case scheduled = "Scheduled"
    case mixing = "Mixing"
    case completed = "Completed"
    case cancelled = "Cancelled"
    case fallback = "Fallback"
}

struct AudioStreamDetails: Equatable {
    let codec: String
    let sampleRateHz: Int
    let channelCount: Int
    let bitDepth: Int?
    let bitrateKbps: Int?
    let isLossless: Bool

    var categoryLabel: String {
        if isLossless {
            if sampleRateHz > 48_000 || (bitDepth ?? 16) > 16 {
                return "Hi-Res Lossless"
            }
            return "Lossless"
        }
        if let bitrateKbps {
            if bitrateKbps >= 256 { return "High Quality" }
            if bitrateKbps >= 192 { return "Standard" }
            return "Data Saver"
        }
        return "Standard"
    }

    var technicalSummary: String {
        var parts: [String] = [codec]
        if let bitDepth, isLossless {
            parts.append("\(bitDepth)-bit")
        }
        if sampleRateHz > 0 {
            let khz = Double(sampleRateHz) / 1000.0
            parts.append(khz.truncatingRemainder(dividingBy: 1) == 0 ? "\(Int(khz)) kHz" : String(format: "%.1f kHz", khz))
        }
        if let bitrateKbps, !isLossless {
            parts.append("\(bitrateKbps) kbps")
        }
        return parts.joined(separator: " • ")
    }

    static func inspect(url: URL, file: AVAudioFile, durationSec: Double) -> AudioStreamDetails {
        let ext = url.pathExtension.lowercased()
        let formatId = file.fileFormat.settings[AVFormatIDKey] as? UInt32
        let isLossless: Bool
        let codec: String
        switch ext {
        case "flac":
            codec = "FLAC"
            isLossless = true
        case "alac":
            codec = "ALAC"
            isLossless = true
        case "wav", "aiff":
            codec = ext.uppercased()
            isLossless = true
        case "m4a":
            if formatId == kAudioFormatFLAC {
                codec = "FLAC"
                isLossless = true
            } else if formatId == kAudioFormatAppleLossless {
                codec = "ALAC"
                isLossless = true
            } else {
                codec = "AAC"
                isLossless = false
            }
        case "mp3":
            codec = "MP3"
            isLossless = false
        default:
            codec = ext.isEmpty ? "Audio" : ext.uppercased()
            isLossless = formatId == kAudioFormatFLAC || formatId == kAudioFormatAppleLossless
        }

        let sr = Int(file.fileFormat.sampleRate > 0 ? file.fileFormat.sampleRate : file.processingFormat.sampleRate)
        let ch = Int(file.processingFormat.channelCount)
        let bitDepth = (file.fileFormat.settings[AVLinearPCMBitDepthKey] as? Int)
            .flatMap { $0 > 0 ? $0 : nil }

        var bitrateKbps: Int? = nil
        if !isLossless,
           durationSec > 5.0,
           let attrs = try? FileManager.default.attributesOfItem(atPath: url.path),
           let size = attrs[.size] as? NSNumber {
            let rawKbps = Int((Double(size.int64Value) * 8.0 / durationSec / 1000.0).rounded())
            if rawKbps >= 32 && rawKbps <= 512 {
                // Snap common CBR MP3/AAC bitrates cleanly
                if abs(rawKbps - 320) <= 18 { bitrateKbps = 320 }
                else if abs(rawKbps - 256) <= 16 { bitrateKbps = 256 }
                else if abs(rawKbps - 192) <= 16 { bitrateKbps = 192 }
                else if abs(rawKbps - 128) <= 14 { bitrateKbps = 128 }
                else { bitrateKbps = rawKbps }
            }
        }

        return AudioStreamDetails(
            codec: codec,
            sampleRateHz: sr,
            channelCount: ch,
            bitDepth: bitDepth,
            bitrateKbps: bitrateKbps,
            isLossless: isLossless
        )
    }
}

@MainActor
@Observable
final class AudioEngineManager {
    private let engine = AVAudioEngine()
    private let deckA = AVAudioPlayerNode()
    private let deckB = AVAudioPlayerNode()
    private let deckInputMixerA = AVAudioMixerNode()
    private let deckInputMixerB = AVAudioMixerNode()
    private let deckEqA = AVAudioUnitEQ(numberOfBands: 3)
    private let deckEqB = AVAudioUnitEQ(numberOfBands: 3)
    private let mixerA = AVAudioMixerNode()
    private let mixerB = AVAudioMixerNode()
    private let preamp = AVAudioMixerNode()
    private let eq = AVAudioUnitEQ(numberOfBands: 10)
    private let pitchA = AVAudioUnitTimePitch()
    private let pitchB = AVAudioUnitTimePitch()
    private let varispeedA = AVAudioUnitVarispeed()
    private let varispeedB = AVAudioUnitVarispeed()
    private let reverb = AVAudioUnitReverb()
    private let limiter = AVAudioUnitEffect(audioComponentDescription: AudioComponentDescription(
        componentType: kAudioUnitType_Effect,
        componentSubType: kAudioUnitSubType_DynamicsProcessor,
        componentManufacturer: kAudioUnitManufacturer_Apple,
        componentFlags: 0,
        componentFlagsMask: 0
    ))

    private let eqFrequencies: [Float] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]

    private var activeDeck: Deck = .a
    private var activeTrackNormalizationGain: Float = 1.0
    private var fileA: AVAudioFile?
    private var fileB: AVAudioFile?
    private var startFrameA: AVAudioFramePosition = 0
    private var startFrameB: AVAudioFramePosition = 0

    private final class ProgressiveDeckStream {
        let streamId: UInt64
        let rawPtr: UInt64
        let generation: UInt64
        let sampleRate: Double
        let channels: UInt16
        let sourceNode: AVAudioSourceNode
        let renderedFramesPtr: UnsafeMutablePointer<UInt64>
        let pausedPtr: UnsafeMutablePointer<UInt8>
        let stateCodePtr: UnsafeMutablePointer<UInt8>
        var eofHandled: Bool = false
        var cachedURL: URL?
        var seekBaseSec: Double = 0
        var seekGeneration: UInt64 = 0

        init(
            streamId: UInt64,
            rawPtr: UInt64,
            generation: UInt64,
            sampleRate: Double,
            channels: UInt16,
            sourceNode: AVAudioSourceNode,
            renderedFramesPtr: UnsafeMutablePointer<UInt64>,
            pausedPtr: UnsafeMutablePointer<UInt8>,
            stateCodePtr: UnsafeMutablePointer<UInt8>
        ) {
            self.streamId = streamId
            self.rawPtr = rawPtr
            self.generation = generation
            self.sampleRate = sampleRate
            self.channels = channels
            self.sourceNode = sourceNode
            self.renderedFramesPtr = renderedFramesPtr
            self.pausedPtr = pausedPtr
            self.stateCodePtr = stateCodePtr
        }
    }

    private let transitionDelay = AVAudioUnitDelay()
    private let delayA = AVAudioUnitDelay()
    private let delayB = AVAudioUnitDelay()
    private let whooshPlayer = AVAudioPlayerNode()
    private var whooshBuffer: AVAudioPCMBuffer?
    private var echoTailDecayTask: Task<Void, Never>?
    private var isPreviewSessionActive = false
    private var previewSavedWasPlaying = false
    private var previewCurveTimer: DispatchSourceTimer?
    private let previewDeckA = AVAudioPlayerNode()
    private let previewDeckB = AVAudioPlayerNode()
    private let previewInputMixerA = AVAudioMixerNode()
    private let previewInputMixerB = AVAudioMixerNode()
    private let previewEqA = AVAudioUnitEQ(numberOfBands: 3)
    private let previewEqB = AVAudioUnitEQ(numberOfBands: 3)
    private let previewVarispeedA = AVAudioUnitVarispeed()
    private let previewVarispeedB = AVAudioUnitVarispeed()
    private let previewMixerA = AVAudioMixerNode()
    private let previewMixerB = AVAudioMixerNode()

    private var streamA: ProgressiveDeckStream?
    private var streamB: ProgressiveDeckStream?
    var onReleaseProgressiveStream: ((UInt64) -> Void)?
    var onProgressiveStreamEnded: (() -> Void)?
    var onSeekProgressiveStream: ((UInt64, Double) async -> FfiProgressiveSeekResult)?
    var onProgressiveSeekCompleted: ((Double, Bool) -> Void)?
    private(set) var isBufferingSeek: Bool = false
    private(set) var preparedDeckURL: URL?
    private var preparedDeckFile: AVAudioFile?
    private var preparedDeckDetails: AudioStreamDetails?
    private var preparedDeckTask: Task<Void, Never>?
    private var activeTransitionId: UUID?
    private(set) var lastPlayWasPreparedDeckHit: Bool = false

    private struct VisualizerTapSample: Sendable {
        var lastTimestamp: CFTimeInterval = 0
        var b0: Float = 0.08
        var b1: Float = 0.12
        var b2: Float = 0.15
        var b3: Float = 0.12
        var b4: Float = 0.09
        var b5: Float = 0.06
        var peakLinear: Float = 0.0
        var dirty: Bool = false
    }

    let progress = PlaybackProgress()
    let visualizer = AudioVisualizerState()
    private var visualizerTapInstalled = false
    private let visualizerTapLock = OSAllocatedUnfairLock<VisualizerTapSample>(initialState: VisualizerTapSample())
    private(set) var isPlaying = false
    private(set) var isCrossfading = false
    private(set) var interruptionCount: Int = 0
    private(set) var currentOutputDeviceIcon: String = "speaker.wave.2.fill"
    private(set) var activeAudioDetails: AudioStreamDetails?
    var hasLoadedAudio: Bool {
        activeDeck == .a ? (fileA != nil || streamA != nil) : (fileB != nil || streamB != nil)
    }
    var activeDeckLabel: String { activeDeck == .a ? "Deck A" : "Deck B" }
    var hasInactiveDeckFile: Bool {
        activeDeck == .a ? (fileB != nil || streamB != nil) : (fileA != nil || streamA != nil)
    }
    var activeAudioFormatSummary: String {
        if let file = (activeDeck == .a ? fileA : fileB) {
            let sr = Int(file.processingFormat.sampleRate)
            let ch = file.processingFormat.channelCount
            return "\(sr) Hz • \(ch)ch"
        }
        if let stream = (activeDeck == .a ? streamA : streamB) {
            return "\(Int(stream.sampleRate)) Hz • \(stream.channels)ch (Stream)"
        }
        return "Idle"
    }

    func restoreDisplayPosition(currentSec: Double, durationSec: Double) {
        self.durationSec = max(durationSec, 0)
        self.currentTimeSec = min(max(currentSec, 0), self.durationSec)
    }
    var currentTimeSec: Double {
        get { progress.currentTimeSec }
        set { progress.currentTimeSec = newValue }
    }
    var durationSec: Double {
        get { progress.durationSec }
        set { progress.durationSec = newValue }
    }
    private(set) var currentOutputDeviceName: String = "iPhone"

    var onTrackFinished: (() -> Void)?
    var onPlaybackStateChanged: ((Bool) -> Void)?
    var onApproachingEnd: (() -> Void)?
    var onPrepareAutoMixTransition: (() -> Void)?
    var onTransitionCompleted: (() -> Void)?
    var crossfadeLeadSec: Double = 4.0
    var transitionPrepLeadSec: Double = 12.0
    var basePlaybackRate: Float = 1.0

    private var playbackGeneration = 0
    private var scheduledSegmentGeneration: UInt64 = 0
    private var transitionGeneration = 0
    private var positionTimer: Timer?
    private var crossfadeTimer: Timer?
    private var scheduledTransitionTimer: DispatchSourceTimer?
    private(set) var transitionState: AutoMixTransitionState = .idle
    private(set) var activeTransitionDurationSec: Double = 0
    private var scheduledDeck: Deck?
    private var approachingEndFired = false
    private var prepTransitionFired = false
    private var wasPlayingBeforeInterruption = false
    private var isRecoveringConfiguration = false

    enum Deck { case a, b }

    private var graphConfigured = false

    init() {
        observeAudioSessionNotifications()
        updateCurrentOutputDevice()
    }

    /// Pre-warms the AVAudioEngine graph once on MainActor so first playback avoids AU setup latency.
    func prewarmGraphIfNeeded() {
        ensureGraphConfigured()
    }

    private func ensureGraphConfigured() {
        guard !graphConfigured else { return }
        graphConfigured = true
        setupGraph()
    }

    private func setupGraph() {
        [deckA, deckB, deckInputMixerA, deckInputMixerB, deckEqA, deckEqB, varispeedA, varispeedB, pitchA, pitchB, mixerA, mixerB,
         previewDeckA, previewDeckB, previewInputMixerA, previewInputMixerB, previewEqA, previewEqB, previewVarispeedA, previewVarispeedB, previewMixerA, previewMixerB,
         whooshPlayer, delayA, delayB, preamp, transitionDelay, eq, reverb, limiter].forEach {
            engine.attach($0)
        }

        for d in [transitionDelay, delayA, delayB] {
            d.delayTime = 0.24
            d.feedback = 28.0
            d.lowPassCutoff = 3400.0
            d.wetDryMix = 0.0
            d.bypass = true
        }
        whooshBuffer = Self.buildPreallocatedWhooshBuffer()

        for deckEq in [deckEqA, deckEqB, previewEqA, previewEqB] {
            let band = deckEq.bands[0]
            band.filterType = .lowShelf
            band.frequency = 120
            band.bandwidth = 0.8
            band.gain = 0
            band.bypass = false

            let fx = deckEq.bands[1]
            fx.filterType = .lowPass
            fx.frequency = 20000
            fx.bandwidth = 0.7
            fx.gain = 0
            fx.bypass = true

            let vocalPocket = deckEq.bands[2]
            vocalPocket.filterType = .parametric
            vocalPocket.frequency = 1800
            vocalPocket.bandwidth = 1.2
            vocalPocket.gain = 0
            vocalPocket.bypass = true
        }

        // Configure 10-band parametric EQ (AutoEQ compatible)
        for (idx, freq) in eqFrequencies.enumerated() {
            let band = eq.bands[idx]
            band.filterType = .parametric
            band.frequency = freq
            band.bandwidth = 1.0
            band.gain = 0.0
            band.bypass = false
        }

        pitchA.overlap = 32.0
        pitchB.overlap = 32.0
        pitchA.bypass = true
        pitchB.bypass = true
        varispeedA.bypass = true
        varispeedB.bypass = true

        reverb.loadFactoryPreset(.mediumHall)
        reverb.wetDryMix = 0

        // Transparent soft-ceiling limiter (-2 dB threshold, 1.5 dB headroom) to prevent dual-deck clipping
        AudioUnitSetParameter(limiter.audioUnit, kDynamicsProcessorParam_Threshold, kAudioUnitScope_Global, 0, -2.0, 0)
        AudioUnitSetParameter(limiter.audioUnit, kDynamicsProcessorParam_HeadRoom, kAudioUnitScope_Global, 0, 1.5, 0)
        AudioUnitSetParameter(limiter.audioUnit, kDynamicsProcessorParam_ExpansionRatio, kAudioUnitScope_Global, 0, 1.0, 0)
        AudioUnitSetParameter(limiter.audioUnit, kDynamicsProcessorParam_AttackTime, kAudioUnitScope_Global, 0, 0.002, 0)
        AudioUnitSetParameter(limiter.audioUnit, kDynamicsProcessorParam_ReleaseTime, kAudioUnitScope_Global, 0, 0.08, 0)

        engine.connect(deckA, to: deckInputMixerA, format: nil)
        engine.connect(deckInputMixerA, to: deckEqA, format: nil)
        engine.connect(deckEqA, to: varispeedA, format: nil)
        engine.connect(varispeedA, to: pitchA, format: nil)
        engine.connect(pitchA, to: delayA, format: nil)
        engine.connect(delayA, to: mixerA, format: nil)
        engine.connect(deckB, to: deckInputMixerB, format: nil)
        engine.connect(deckInputMixerB, to: deckEqB, format: nil)
        engine.connect(deckEqB, to: varispeedB, format: nil)
        engine.connect(varispeedB, to: pitchB, format: nil)
        engine.connect(pitchB, to: delayB, format: nil)
        engine.connect(delayB, to: mixerB, format: nil)
        engine.connect(mixerA, to: preamp, format: nil)
        engine.connect(mixerB, to: preamp, format: nil)
        engine.connect(previewDeckA, to: previewInputMixerA, format: nil)
        engine.connect(previewInputMixerA, to: previewEqA, format: nil)
        engine.connect(previewEqA, to: previewVarispeedA, format: nil)
        engine.connect(previewVarispeedA, to: previewMixerA, format: nil)
        engine.connect(previewDeckB, to: previewInputMixerB, format: nil)
        engine.connect(previewInputMixerB, to: previewEqB, format: nil)
        engine.connect(previewEqB, to: previewVarispeedB, format: nil)
        engine.connect(previewVarispeedB, to: previewMixerB, format: nil)
        engine.connect(previewMixerA, to: preamp, format: nil)
        engine.connect(previewMixerB, to: preamp, format: nil)
        if let buf = whooshBuffer {
            engine.connect(whooshPlayer, to: preamp, format: buf.format)
        } else {
            engine.connect(whooshPlayer, to: preamp, format: nil)
        }
        engine.connect(preamp, to: transitionDelay, format: nil)
        engine.connect(transitionDelay, to: eq, format: nil)
        engine.connect(eq, to: reverb, format: nil)
        engine.connect(reverb, to: limiter, format: nil)
        engine.connect(limiter, to: engine.mainMixerNode, format: nil)

        mixerA.outputVolume = 1.0
        mixerB.outputVolume = 0.0
        previewMixerA.outputVolume = 0.0
        previewMixerB.outputVolume = 0.0
    }

    func prepareInactiveDeck(url: URL) {
        guard !isCrossfading, transitionState != .scheduled, transitionState != .mixing else { return }
        if preparedDeckURL == url && preparedDeckFile != nil { return }
        preparedDeckTask?.cancel()
        preparedDeckTask = Task.detached(priority: .userInitiated) { [weak self] in
            guard !Task.isCancelled,
                  let file = try? AVAudioFile(forReading: url),
                  file.processingFormat.sampleRate > 0 else { return }
            let dur = Double(file.length) / file.processingFormat.sampleRate
            let details = AudioStreamDetails.inspect(url: url, file: file, durationSec: dur)
            guard !Task.isCancelled else { return }
            await MainActor.run { [weak self] in
                guard let self, !self.isCrossfading, self.transitionState != .scheduled else { return }
                self.preparedDeckURL = url
                self.preparedDeckFile = file
                self.preparedDeckDetails = details
                PerformanceCoordinator.shared.autoMixReadiness.deckReady = true
            }
        }
    }

    func clearPreparedDeck() {
        preparedDeckTask?.cancel()
        preparedDeckTask = nil
        preparedDeckURL = nil
        preparedDeckFile = nil
        preparedDeckDetails = nil
        PerformanceCoordinator.shared.autoMixReadiness.deckReady = false
    }

    private func detachProgressiveDeck(_ deck: Deck) {
        let stream: ProgressiveDeckStream?
        if deck == .a {
            stream = streamA
            streamA = nil
        } else {
            stream = streamB
            streamB = nil
        }
        guard let stream else { return }
        engine.disconnectNodeOutput(stream.sourceNode)
        engine.detach(stream.sourceNode)
        stream.renderedFramesPtr.deallocate()
        stream.pausedPtr.deallocate()
        stream.stateCodePtr.deallocate()
        onReleaseProgressiveStream?(stream.streamId)
    }

    func setProgressiveStreamCachedURL(_ url: URL, streamId: UInt64) {
        if streamA?.streamId == streamId {
            streamA?.cachedURL = url
        } else if streamB?.streamId == streamId {
            streamB?.cachedURL = url
        }
    }

    func updateActiveAudioDetails(_ details: AudioStreamDetails) {
        activeAudioDetails = details
    }

    var activeProgressiveRenderedFrames: UInt64 {
        if let s = (activeDeck == .a ? streamA : streamB) {
            return s.renderedFramesPtr.pointee
        }
        return 0
    }

    private func makeProgressiveStream(
        streamInfo: FfiProgressiveStreamInfo,
        initiallyPaused: Bool
    ) throws -> (ProgressiveDeckStream, AVAudioFormat) {
        let safeSR = Double(max(streamInfo.sampleRate, 8_000))
        guard let streamFormat = AVAudioFormat(
            commonFormat: .pcmFormatFloat32,
            sampleRate: safeSR,
            channels: 2,
            interleaved: false
        ) else {
            throw NSError(domain: "AudioEngineManager", code: -1, userInfo: [NSLocalizedDescriptionKey: "Invalid stream audio format"])
        }

        let renderedFramesPtr = UnsafeMutablePointer<UInt64>.allocate(capacity: 1)
        renderedFramesPtr.initialize(to: 0)
        let pausedPtr = UnsafeMutablePointer<UInt8>.allocate(capacity: 1)
        pausedPtr.initialize(to: initiallyPaused ? 1 : 0)
        let stateCodePtr = UnsafeMutablePointer<UInt8>.allocate(capacity: 1)
        stateCodePtr.initialize(to: 1) // Rust only returns FfiProgressiveStreamInfo once Ready/Eof

        let rawPtr = streamInfo.rawPtr
        let generation = streamInfo.generation
        let sourceNode = AVAudioSourceNode(format: streamFormat) { _, _, frameCount, audioBufferList -> OSStatus in
            let abl = UnsafeMutableAudioBufferListPointer(audioBufferList)
            guard abl.count >= 2,
                  let leftBuf = abl[0].mData?.assumingMemoryBound(to: Float.self),
                  let rightBuf = abl[1].mData?.assumingMemoryBound(to: Float.self) else {
                return noErr
            }
            let count = Int(frameCount)
            if pausedPtr.pointee != 0 {
                for i in 0..<count {
                    leftBuf[i] = 0
                    rightBuf[i] = 0
                }
                return noErr
            }
            var written: UInt32 = 0
            var stateCode: UInt8 = 0
            let ok = flowly_stream_pull_pcm(
                rawPtr,
                generation,
                leftBuf,
                rightBuf,
                frameCount,
                &written,
                &stateCode
            )
            stateCodePtr.pointee = stateCode
            if ok && written > 0 {
                renderedFramesPtr.pointee &+= UInt64(written)
            }
            let w = Int(written)
            if w < count {
                for i in w..<count {
                    leftBuf[i] = 0
                    rightBuf[i] = 0
                }
            }
            return noErr
        }

        let stream = ProgressiveDeckStream(
            streamId: streamInfo.streamId,
            rawPtr: rawPtr,
            generation: generation,
            sampleRate: safeSR,
            channels: UInt16(streamInfo.channels),
            sourceNode: sourceNode,
            renderedFramesPtr: renderedFramesPtr,
            pausedPtr: pausedPtr,
            stateCodePtr: stateCodePtr
        )
        return (stream, streamFormat)
    }

    private static func streamDetails(from info: FfiProgressiveStreamInfo) -> AudioStreamDetails {
        AudioStreamDetails(
            codec: info.codecName.isEmpty ? "Stream" : info.codecName,
            sampleRateHz: Int(max(info.sampleRate, 44_100)),
            channelCount: Int(max(info.channels, 1)),
            bitDepth: info.bitDepth.map { Int($0) },
            bitrateKbps: info.bitrateKbps.map { Int($0) },
            isLossless: info.isLossless
        )
    }

    func playProgressiveStream(
        streamInfo: FfiProgressiveStreamInfo,
        durationSec: Double,
        normalizationGain: Float = 1.0,
        crossfadeSec: Double = 0,
        volumeCurve: TransitionVolumeCurve = .smooth
    ) throws {
        ensureGraphConfigured()
        if !engine.isRunning {
            try? AVAudioSession.sharedInstance().setActive(true)
            try engine.start()
        }

        let shouldCrossfade = crossfadeSec > 0.3 && isPlaying && (fileA != nil || fileB != nil || streamA != nil || streamB != nil)
        let outgoingDeck = activeDeck
        let incomingDeck: Deck = shouldCrossfade ? (outgoingDeck == .a ? .b : .a) : .a

        clearPreparedDeck()
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        scheduledTransitionTimer?.cancel()
        scheduledTransitionTimer = nil
        scheduledDeck = nil
        isCrossfading = false
        isBufferingSeek = false
        transitionState = .idle
        transitionGeneration += 1
        let transGen = transitionGeneration
        playbackGeneration += 1
        scheduledSegmentGeneration &+= 1

        if shouldCrossfade {
            if incomingDeck == .a {
                deckA.stop()
                detachProgressiveDeck(.a)
                fileA = nil
                mixerA.outputVolume = 0.0
            } else {
                deckB.stop()
                detachProgressiveDeck(.b)
                fileB = nil
                mixerB.outputVolume = 0.0
            }
        } else {
            deckA.stop()
            deckB.stop()
            detachProgressiveDeck(.a)
            detachProgressiveDeck(.b)
            fileA = nil
            fileB = nil
            mixerA.outputVolume = 0.0
            mixerB.outputVolume = 0.0
        }

        activeDeck = incomingDeck
        let (stream, streamFormat) = try makeProgressiveStream(streamInfo: streamInfo, initiallyPaused: false)
        if incomingDeck == .a {
            streamA = stream
        } else {
            streamB = stream
        }

        self.durationSec = max(durationSec, 0)
        self.activeAudioDetails = Self.streamDetails(from: streamInfo)
        self.currentTimeSec = 0
        self.approachingEndFired = false
        self.prepTransitionFired = false
        self.wasPlayingBeforeInterruption = false

        let safeNormGain = min(max(normalizationGain, 0.25), 2.0)
        self.activeTrackNormalizationGain = safeNormGain
        let incomingMixer = incomingDeck == .a ? mixerA : mixerB
        let outgoingMixer = outgoingDeck == .a ? mixerA : mixerB
        let incomingEq = incomingDeck == .a ? deckEqA : deckEqB
        let outgoingEq = outgoingDeck == .a ? deckEqA : deckEqB
        let incomingVarispeed = incomingDeck == .a ? varispeedA : varispeedB
        let outgoingVarispeed = outgoingDeck == .a ? varispeedA : varispeedB
        let outgoingDelay = outgoingDeck == .a ? delayA : delayB
        let incomingDelay = incomingDeck == .a ? delayA : delayB
        incomingDelay.wetDryMix = 0.0
        incomingDelay.bypass = true
        let incomingPitch = incomingDeck == .a ? pitchA : pitchB
        let incomingInputMixer = incomingDeck == .a ? deckInputMixerA : deckInputMixerB
        let outgoingNode = outgoingDeck == .a ? deckA : deckB

        incomingMixer.outputVolume = shouldCrossfade ? 0.0 : safeNormGain
        incomingEq.bands[0].gain = 0.0
        incomingEq.bands[1].bypass = true
        incomingVarispeed.rate = basePlaybackRate
        incomingVarispeed.bypass = abs(basePlaybackRate - 1.0) <= 0.004
        let usePitchForCents = abs(incomingPitch.pitch) > 1.0
        incomingPitch.rate = 1.0
        incomingPitch.bypass = !usePitchForCents

        engine.attach(stream.sourceNode)
        engine.connect(stream.sourceNode, to: incomingInputMixer, format: streamFormat)
        lastPlayWasPreparedDeckHit = false
        isPlaying = true
        startPositionTimer()

        if shouldCrossfade {
            isCrossfading = true
            let startDate = Date()
            let initialOutVol = outgoingMixer.outputVolume
            let timer = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] timer in
                MainActor.assumeIsolated {
                    guard let self, self.transitionGeneration == transGen else {
                        timer.invalidate()
                        return
                    }
                    let elapsed = Date().timeIntervalSince(startDate)
                    let t = min(max(elapsed / crossfadeSec, 0.0), 1.0)
                    let outFactor: Double
                    let inFactor: Double
                    switch volumeCurve {
                    case .overlap:
                        outFactor = t < 0.72 ? 1.0 : max(0.0, (1.0 - t) / 0.28)
                        inFactor = t > 0.25 ? 1.0 : min(1.0, t / 0.25)
                    case .fade:
                        outFactor = max(0.0, 1.0 - t * 1.85)
                        inFactor = max(0.0, (t - 0.45) / 0.55)
                    case .smooth:
                        outFactor = pow(max(0.0, cos(t * .pi / 2.0)), 1.15)
                        inFactor = pow(max(0.0, sin(t * .pi / 2.0)), 1.15)
                    }
                    outgoingMixer.outputVolume = Float(outFactor) * initialOutVol
                    incomingMixer.outputVolume = Float(inFactor) * safeNormGain
                    if t >= 1.0 {
                        timer.invalidate()
                        self.crossfadeTimer = nil
                        outgoingNode.stop()
                        self.detachProgressiveDeck(outgoingDeck)
                        outgoingMixer.outputVolume = 0.0
                        outgoingEq.bands[0].gain = 0.0
                        outgoingEq.bands[1].bypass = true
                        incomingMixer.outputVolume = safeNormGain
                        self.isCrossfading = false
                    }
                }
            }
            RunLoop.main.add(timer, forMode: .common)
            crossfadeTimer = timer
        }
    }

    func playLocalFile(
        url: URL,
        startAtSec: Double = 0,
        normalizationGain: Float = 1.0,
        crossfadeSec: Double = 0,
        bassSwap: Bool = true,
        tempoMatchRate: Float = 1.0,
        outgoingRampRate: Float = 1.0,
        volumeCurve: TransitionVolumeCurve = .smooth,
        eqMode: TransitionEqMode = .centerBassSwap,
        effectMode: TransitionEffectMode = .none,
        preopenedFile: AVAudioFile? = nil,
        preopenedDetails: AudioStreamDetails? = nil,
        startPlaying: Bool = true
    ) throws {
        ensureGraphConfigured()
        if !engine.isRunning {
            try? AVAudioSession.sharedInstance().setActive(true)
            try engine.start()
        }

        let file: AVAudioFile
        let inspectedDetails: AudioStreamDetails
        if preparedDeckURL == url, let preFile = preparedDeckFile, let preDetails = preparedDeckDetails {
            file = preFile
            inspectedDetails = preDetails
            lastPlayWasPreparedDeckHit = true
            clearPreparedDeck()
        } else if let preopenedFile, let preopenedDetails {
            file = preopenedFile
            inspectedDetails = preopenedDetails
            lastPlayWasPreparedDeckHit = false
            clearPreparedDeck()
        } else {
            file = try AVAudioFile(forReading: url)
            let sr = file.processingFormat.sampleRate
            let dur = sr > 0 ? Double(file.length) / sr : 0
            inspectedDetails = AudioStreamDetails.inspect(url: url, file: file, durationSec: dur)
            lastPlayWasPreparedDeckHit = false
            clearPreparedDeck()
        }
        let sampleRate = file.processingFormat.sampleRate
        let totalFrames = file.length
        let startFrame = min(max(AVAudioFramePosition(startAtSec * sampleRate), 0), totalFrames)
        let remainingFrames = AVAudioFrameCount(max(totalFrames - startFrame, 0))

        durationSec = Double(totalFrames) / sampleRate
        activeAudioDetails = inspectedDetails
        currentTimeSec = startAtSec
        approachingEndFired = false
        prepTransitionFired = false
        wasPlayingBeforeInterruption = false
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        scheduledTransitionTimer?.cancel()
        scheduledTransitionTimer = nil
        scheduledDeck = nil
        isCrossfading = false
        transitionState = .idle
        transitionGeneration += 1
        let transGen = transitionGeneration

        let shouldCrossfade = crossfadeSec > 0.3 && isPlaying
        let outgoingDeck = activeDeck
        let outgoingNode = outgoingDeck == .a ? deckA : deckB
        let outgoingEq = outgoingDeck == .a ? deckEqA : deckEqB
        let outgoingPitch = outgoingDeck == .a ? pitchA : pitchB
        let outgoingMixer = outgoingDeck == .a ? mixerA : mixerB

        if shouldCrossfade {
            activeDeck = (outgoingDeck == .a) ? .b : .a
        } else {
            // Ensure any prior inactive deck from an interrupted crossfade is stopped & silenced
            let inactiveDeck: Deck = (activeDeck == .a) ? .b : .a
            let inactiveNode = inactiveDeck == .a ? deckA : deckB
            let inactiveMixer = inactiveDeck == .a ? mixerA : mixerB
            let inactiveEq = inactiveDeck == .a ? deckEqA : deckEqB
            inactiveNode.stop()
            detachProgressiveDeck(inactiveDeck)
            inactiveMixer.outputVolume = 0.0
            inactiveEq.bands[0].gain = 0.0
            inactiveEq.bands[1].bypass = true
        }

        let node = activeDeck == .a ? deckA : deckB
        let deckEq = activeDeck == .a ? deckEqA : deckEqB
        let incomingPitch = activeDeck == .a ? pitchA : pitchB
        let mixer = activeDeck == .a ? mixerA : mixerB

        node.stop()
        detachProgressiveDeck(activeDeck)
        playbackGeneration += 1
        scheduledSegmentGeneration &+= 1
        let gen = playbackGeneration

        if activeDeck == .a {
            fileA = file
            startFrameA = startFrame
        } else {
            fileB = file
            startFrameB = startFrame
        }

        let effectiveEqMode: TransitionEqMode = bassSwap ? eqMode : .none
        let safeNormGain = min(max(normalizationGain, 0.25), 2.0)
        activeTrackNormalizationGain = safeNormGain
        mixer.outputVolume = shouldCrossfade ? 0.0 : safeNormGain
        deckEq.bands[0].gain = (shouldCrossfade && effectiveEqMode != .none) ? -18.0 : 0.0
        deckEq.bands[1].bypass = true
        outgoingEq.bands[1].bypass = true
        if shouldCrossfade && effectMode != .none {
            outgoingEq.bands[1].filterType = (effectMode == .lowPass) ? .lowPass : .highPass
            outgoingEq.bands[1].frequency = (effectMode == .lowPass) ? 20000 : 40
            outgoingEq.bands[1].bypass = false
            deckEq.bands[1].filterType = (effectMode == .lowPass) ? .lowPass : .highPass
            deckEq.bands[1].frequency = (effectMode == .lowPass) ? 500 : 3500
            deckEq.bands[1].bypass = false
        }
        let incomingVarispeed = activeDeck == .a ? varispeedA : varispeedB
        let outgoingVarispeed = outgoingDeck == .a ? varispeedA : varispeedB
        let outgoingDelay = outgoingDeck == .a ? delayA : delayB
        let incomingDelay = activeDeck == .a ? delayA : delayB
        incomingDelay.wetDryMix = 0.0
        incomingDelay.bypass = true
        let matchedTempo = shouldCrossfade ? min(max(tempoMatchRate, 0.92), 1.08) : 1.0
        let inTargetRate = min(max(basePlaybackRate * matchedTempo, 0.68), 1.40)
        incomingVarispeed.rate = inTargetRate
        incomingVarispeed.bypass = abs(inTargetRate - 1.0) <= 0.004
        if !shouldCrossfade {
            outgoingVarispeed.rate = basePlaybackRate
            outgoingVarispeed.bypass = abs(basePlaybackRate - 1.0) <= 0.004
        } else if abs(outgoingRampRate - 1.0) > 0.004 {
            outgoingVarispeed.bypass = false
        }

        let usePitchForCents = abs(incomingPitch.pitch) > 1.0
        incomingPitch.rate = 1.0
        incomingPitch.bypass = !usePitchForCents
        outgoingPitch.rate = 1.0
        outgoingPitch.bypass = !usePitchForCents

        guard remainingFrames > 0 else {
            if startPlaying {
                isPlaying = false
                stopPositionTimer()
                onPlaybackStateChanged?(false)
                onTrackFinished?()
            }
            return
        }
        let deckForSegment = activeDeck
        node.scheduleSegment(
            file,
            startingFrame: startFrame,
            frameCount: remainingFrames,
            at: nil,
            completionCallbackType: .dataPlayedBack
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self,
                      !self.isRecoveringConfiguration,
                      self.playbackGeneration == gen,
                      self.activeDeck == deckForSegment,
                      self.isPlaying else { return }
                self.isPlaying = false
                self.stopPositionTimer()
                self.onPlaybackStateChanged?(false)
                self.onTrackFinished?()
            }
        }
        if startPlaying {
            node.play()
            isPlaying = true
            startPositionTimer()
        } else {
            isPlaying = false
            stopPositionTimer()
        }

        if shouldCrossfade {
            isCrossfading = true
            let startDate = Date()
            let initialOutVol = outgoingMixer.outputVolume
            let startInTempo = matchedTempo
            let targetOutTempo = min(max(outgoingRampRate, 0.92), 1.08)
            let baseRate = basePlaybackRate
            let timer = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] timer in
                MainActor.assumeIsolated {
                    guard let self, self.transitionGeneration == transGen else {
                        timer.invalidate()
                        return
                    }
                    let elapsed = Date().timeIntervalSince(startDate)
                    let t = min(max(elapsed / crossfadeSec, 0.0), 1.0)

                let outFactor: Double
                let inFactor: Double
                switch volumeCurve {
                case .overlap:
                    outFactor = t < 0.72 ? 1.0 : max(0.0, (1.0 - t) / 0.28)
                    inFactor = t > 0.25 ? 1.0 : min(1.0, t / 0.25)
                case .fade:
                    outFactor = max(0.0, 1.0 - t * 1.85)
                    inFactor = max(0.0, (t - 0.45) / 0.55)
                case .smooth:
                    outFactor = pow(max(0.0, cos(t * .pi / 2.0)), 1.15)
                    inFactor = pow(max(0.0, sin(t * .pi / 2.0)), 1.15)
                }

                outgoingMixer.outputVolume = Float(outFactor) * initialOutVol
                mixer.outputVolume = Float(inFactor) * safeNormGain

                switch effectiveEqMode {
                case .centerBassSwap:
                    let outBassPhase = min(t * 2.2, 1.0)
                    let inBassPhase = max((t - 0.35) / 0.65, 0.0)
                    outgoingEq.bands[0].gain = Float(-24.0 * outBassPhase)
                    deckEq.bands[0].gain = Float(-24.0 * (1.0 - inBassPhase))
                case .earlyBassSwap:
                    let outBassPhase = min(t * 3.5, 1.0)
                    let inBassPhase = max((t - 0.12) / 0.50, 0.0)
                    outgoingEq.bands[0].gain = Float(-24.0 * outBassPhase)
                    deckEq.bands[0].gain = Float(-24.0 * min(max(1.0 - inBassPhase, 0.0), 1.0))
                case .lateBassSwap:
                    let outBassPhase = min(max((t - 0.35) / 0.5, 0.0), 1.0)
                    let inBassPhase = max((t - 0.58) / 0.42, 0.0)
                    outgoingEq.bands[0].gain = Float(-24.0 * outBassPhase)
                    deckEq.bands[0].gain = Float(-24.0 * (1.0 - inBassPhase))
                case .none:
                    break
                }

                switch effectMode {
                case .lowPass:
                    outgoingEq.bands[1].frequency = Self.expFreq(from: 18000, to: 250, t: t)
                    deckEq.bands[1].frequency = Self.expFreq(from: 250, to: 18000, t: t)
                case .highPass:
                    outgoingEq.bands[1].frequency = Self.expFreq(from: 60, to: 1400, t: t)
                    deckEq.bands[1].frequency = Self.expFreq(from: 350, to: 18000, t: t)
                case .none:
                    break
                }

                // Per-deck beatmatch via clean Varispeed: hold locked tempo during first 50% of overlap,
                // then glide with smoothstep S-curve back to basePlaybackRate
                if abs(startInTempo - 1.0) > 0.004 {
                    let u = min(max((t - 0.50) / 0.50, 0.0), 1.0)
                    let glide = u * u * (3.0 - 2.0 * u)
                    let currentTempo = startInTempo + Float(glide) * (1.0 - startInTempo)
                    incomingVarispeed.rate = min(max(baseRate * currentTempo, 0.68), 1.40)
                    incomingVarispeed.bypass = abs(incomingVarispeed.rate - 1.0) <= 0.004
                }
                if abs(targetOutTempo - 1.0) > 0.004 {
                    let u = min(t * 1.4, 1.0)
                    let glide = u * u * (3.0 - 2.0 * u)
                    let currentOutTempo = 1.0 + Float(glide) * (targetOutTempo - 1.0)
                    outgoingVarispeed.rate = min(max(baseRate * currentOutTempo, 0.68), 1.40)
                    outgoingVarispeed.bypass = abs(outgoingVarispeed.rate - 1.0) <= 0.004
                }

                if t >= 1.0 {
                    timer.invalidate()
                    outgoingNode.stop()
                    outgoingMixer.outputVolume = 0.0
                    let keepBase = abs(baseRate - 1.0) > 0.004
                    outgoingVarispeed.rate = baseRate
                    incomingVarispeed.rate = baseRate
                    outgoingVarispeed.bypass = !keepBase
                    incomingVarispeed.bypass = !keepBase
                    outgoingPitch.rate = 1.0
                    incomingPitch.rate = 1.0
                    let keepPitch = abs(incomingPitch.pitch) > 1.0
                    outgoingPitch.bypass = !keepPitch
                    incomingPitch.bypass = !keepPitch
                    outgoingEq.bands[0].gain = 0.0
                    deckEq.bands[0].gain = 0.0
                    outgoingEq.bands[1].bypass = true
                    deckEq.bands[1].bypass = true
                    self.isCrossfading = false
                    self.crossfadeTimer = nil
                }
                }
            }
            crossfadeTimer = timer
            RunLoop.main.add(timer, forMode: .common)
        }
    }

    private static func expFreq(from: Double, to: Double, t: Double) -> Float {
        let u = min(max(t, 0.0), 1.0)
        let f0 = max(from, 20.0)
        let f1 = max(to, 20.0)
        return Float(f0 * pow(f1 / f0, u))
    }

    private func resetTransitionFxNodes() {
        echoTailDecayTask?.cancel()
        echoTailDecayTask = nil
        whooshPlayer.stop()
        for d in [transitionDelay, delayA, delayB] {
            d.wetDryMix = 0.0
            d.bypass = true
        }
        if !reverb.bypass && reverb.wetDryMix > 0 {
            reverb.wetDryMix = 0.0
        }
    }

    private static func buildPreallocatedWhooshBuffer() -> AVAudioPCMBuffer? {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 44100, channels: 2) else { return nil }
        let frameCount = AVAudioFrameCount(44100 * 0.40)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frameCount) else { return nil }
        buffer.frameLength = frameCount
        guard let left = buffer.floatChannelData?[0], let right = buffer.floatChannelData?[1] else { return nil }
        var pink: Float = 0
        var bpLow: Float = 0
        var bpBand: Float = 0
        let total = Float(frameCount)
        for i in 0..<Int(frameCount) {
            let t = Float(i) / total
            let white = Float.random(in: -1...1)
            pink = (pink + 0.14 * white) / 1.14
            // Envelope: 0 -> 0.24 peak -> 0
            let env: Float = t < 0.36 ? (t / 0.36) : max(0, 1.0 - (t - 0.36) / 0.64)
            let fc = 240.0 * powf(18.0, t < 0.45 ? t / 0.45 : max(0, 1.0 - (t - 0.45) / 0.55))
            let f = min(0.45, 2.0 * sinf(.pi * fc / 44100.0))
            bpLow += f * bpBand
            let hp = pink - bpLow - 0.85 * bpBand
            bpBand += f * hp
            let sample = bpBand * env * 0.45
            left[i] = sample
            right[i] = sample
        }
        return buffer
    }

    private func triggerPreallocatedWhoosh() {
        guard let whooshBuffer else { return }
        whooshPlayer.stop()
        whooshPlayer.scheduleBuffer(whooshBuffer, at: nil)
        whooshPlayer.play()
    }

    private func scheduleEchoTailDecay(deck: Deck? = nil, initialWetPct: Float) {
        echoTailDecayTask?.cancel()
        let targetDelay: AVAudioUnitDelay = switch deck {
        case .a: delayA
        case .b: delayB
        case .none: transitionDelay
        }
        let targetMixer: AVAudioMixerNode? = switch deck {
        case .a: mixerA
        case .b: mixerB
        case .none: nil
        }
        guard initialWetPct > 0.5 else {
            targetDelay.wetDryMix = 0.0
            targetDelay.bypass = true
            targetMixer?.outputVolume = 0.0
            return
        }
        let startVol = targetMixer?.outputVolume ?? 0.0
        echoTailDecayTask = Task { @MainActor [weak self] in
            let steps = 14
            for i in 1...steps {
                try? await Task.sleep(nanoseconds: 60_000_000)
                guard !Task.isCancelled, let self else { return }
                let rem = 1.0 - Float(i) / Float(steps)
                targetDelay.wetDryMix = initialWetPct * rem * rem
                if let targetMixer {
                    targetMixer.outputVolume = startVol * rem * rem
                }
            }
            guard !Task.isCancelled, let self else { return }
            targetDelay.wetDryMix = 0.0
            targetDelay.bypass = true
            targetMixer?.outputVolume = 0.0
        }
    }

    private func sampleBakedFrame(_ frames: [FfiDspFrame], at t: Double) -> FfiDspFrame? {
        guard !frames.isEmpty else { return nil }
        if frames.count == 1 { return frames[0] }
        let clamped = min(max(t, 0.0), 1.0)
        let idx = min(frames.count - 1, max(0, Int((clamped * Double(frames.count - 1)).rounded())))
        return frames[idx]
    }

    private func resetDeckDsp(_ deck: Deck, targetVolume: Float) {
        let eq = deck == .a ? deckEqA : deckEqB
        let delay = deck == .a ? delayA : delayB
        let pitch = deck == .a ? pitchA : pitchB
        let varispeed = deck == .a ? varispeedA : varispeedB
        let mixer = deck == .a ? mixerA : mixerB
        mixer.outputVolume = targetVolume
        delay.wetDryMix = 0.0
        delay.bypass = true
        eq.bands[0].gain = 0.0
        eq.bands[1].bypass = true
        eq.bands[1].frequency = 18000
        eq.bands[2].gain = 0.0
        eq.bands[2].bypass = true
        pitch.rate = 1.0
        pitch.bypass = abs(pitch.pitch) <= 1.0
        varispeed.rate = basePlaybackRate
        varispeed.bypass = abs(basePlaybackRate - 1.0) <= 0.004
    }

    func cancelScheduledTransition(reason: String? = nil) {
        let wasActive = transitionState == .preparing
            || transitionState == .ready
            || transitionState == .scheduled
            || transitionState == .mixing
            || isCrossfading
        scheduledTransitionTimer?.cancel()
        scheduledTransitionTimer = nil
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        resetTransitionFxNodes()
        transitionGeneration += 1
        scheduledSegmentGeneration &+= 1
        isCrossfading = false

        if let sDeck = scheduledDeck {
            let sNode = sDeck == .a ? deckA : deckB
            sNode.stop()
            detachProgressiveDeck(sDeck)
            resetDeckDsp(sDeck, targetVolume: 0.0)
            scheduledDeck = nil
        }

        if wasActive {
            // Ensure active deck is never left with residual transition EQ/filter/rate
            resetDeckDsp(activeDeck, targetVolume: activeTrackNormalizationGain)
            let inactiveDeck: Deck = (activeDeck == .a) ? .b : .a
            resetDeckDsp(inactiveDeck, targetVolume: 0.0)

            transitionState = .cancelled
            PerformanceCoordinator.shared.isAutoMixCriticalWindow = false
            PerformanceCoordinator.shared.autoMixReadiness.mixReady = false
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.cancelled.rawValue
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.cancelledCount += 1
            if let reason {
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = reason
            }
            commitCurrentTransitionHistory(state: AutoMixTransitionState.cancelled.rawValue)
            activeTransitionId = nil
        }
    }

    func markAutoMixFallbackFromStore() {
        if transitionState == .idle || transitionState == .preparing {
            transitionState = .fallback
        }
    }

    private func commitCurrentTransitionHistory(state: String) {
        let diag = PerformanceCoordinator.shared.autoMixExecutionDiagnostics
        guard let tid = diag.transitionId else { return }
        let entry = TransitionHistoryEntry(
            id: tid,
            timestamp: ISO8601DateFormatter().string(from: Date()),
            plannedStrategy: diag.plannedStrategy,
            executedStrategy: diag.executedStrategy,
            state: state,
            fromAnalysisReady: diag.fromAnalysisReady,
            toAnalysisReady: diag.toAnalysisReady,
            fromBpm: diag.fromBpm,
            toBpm: diag.toBpm,
            fromCamelot: diag.fromCamelot,
            toCamelot: diag.toCamelot,
            confidence: diag.confidence,
            plannedStartSourceSec: diag.plannedStartSourceSec,
            actualStartSourceSec: diag.actualStartSourceSec,
            durationSec: diag.transitionDurationSec,
            skippedOutroSec: diag.skippedOutroSec,
            skippedIntroSec: diag.skippedIntroSec,
            tempoRatio: diag.tempoRatio,
            plannedLeadTimeSec: diag.plannedLeadTimeSec,
            preparationLatencyMs: diag.preparationLatencyMs,
            startTimingErrorMs: diag.startTimingErrorMs,
            beatAlignmentErrorMs: diag.beatAlignmentErrorMs,
            outgoingGainLinear: diag.outgoingGainLinear,
            incomingGainLinear: diag.incomingGainLinear,
            fallbackReason: diag.fallbackReason,
            fromGlobalTempoStability: diag.fromGlobalTempoStability,
            toGlobalTempoStability: diag.toGlobalTempoStability,
            fromLocalTempoStability: diag.fromLocalTempoStability,
            toLocalTempoStability: diag.toLocalTempoStability,
            fromBpmConfidence: diag.fromBpmConfidence,
            toBpmConfidence: diag.toBpmConfidence,
            fromBeatGridConfidence: diag.fromBeatGridConfidence,
            toBeatGridConfidence: diag.toBeatGridConfidence,
            fromDownbeatConfidence: diag.fromDownbeatConfidence,
            toDownbeatConfidence: diag.toDownbeatConfidence,
            halfDoubleInterpretation: diag.halfDoubleInterpretation,
            failedConditionDetail: diag.failedConditionDetail,
            rejectedStrategies: diag.rejectedStrategies,
            performanceProfile: PerformanceCoordinator.shared.profile.rawValue,
            requestedRecipe: diag.requestedRecipe,
            executedRecipe: diag.executedRecipe,
            recipeScore: diag.recipeScore,
            recipeReasons: diag.recipeReasons,
            inStartSourceSec: diag.inStartSourceSec,
            outEndSourceSec: diag.outEndSourceSec,
            cancelReason: diag.cancelReason
        )
        PerformanceCoordinator.shared.recordTransitionHistory(entry)
    }

    /// Sample-accurate hardware-scheduled AutoMix 2.0 execution using AVAudioTime and TimePitch.
    func scheduleAutoMixTransition(
        url: URL?,
        incomingStream: FfiProgressiveStreamInfo? = nil,
        incomingDurationSec: Double = 0,
        plan: TransitionPlan,
        bakedFrames: [FfiDspFrame] = [],
        outgoingBeatGridSec: [Double] = [],
        applyLoudnessNormalization: Bool = true,
        onTransitionStart: @escaping () -> Void
    ) -> Bool {
        ensureGraphConfigured()
        PerformanceCoordinator.shared.isAutoMixCriticalWindow = true
        defer { PerformanceCoordinator.shared.isAutoMixCriticalWindow = false }

        let newTransitionId = UUID()
        cancelScheduledTransition()
        activeTransitionId = newTransitionId

        // Reset ALL per-transition diagnostics immediately for this transitionId
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionId = newTransitionId
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.plannedStrategy = Self.strategyDisplayName(plan.strategy)
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedStrategy = Self.strategyDisplayName(plan.strategy)
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.incomingBufferMs = incomingStream?.bufferReadyMs ?? 0
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromAnalysisReady = plan.fromAnalysisVersion > 0
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toAnalysisReady = plan.toAnalysisVersion > 0
        PerformanceCoordinator.shared.autoMixReadiness.analysisReady = (plan.fromAnalysisVersion > 0 && plan.toAnalysisVersion > 0)
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromBpm = plan.fromBpm
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toBpm = plan.toBpm
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromCamelot = plan.fromCamelot
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toCamelot = plan.toCamelot
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.confidence = plan.confidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.plannedStartSourceSec = plan.outStartSourceSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.inStartSourceSec = plan.inStartSourceSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.outEndSourceSec = plan.outEndSourceSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.actualStartSourceSec = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.startTimingErrorMs = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.beatAlignmentErrorMs = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.measuredPeakDbfs = nil
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.skippedOutroSec = plan.skippedOutroSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.skippedIntroSec = plan.skippedIntroSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = plan.fallbackReason
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromGlobalTempoStability = plan.fromGlobalTempoStability
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toGlobalTempoStability = plan.toGlobalTempoStability
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromLocalTempoStability = plan.fromLocalTempoStability
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toLocalTempoStability = plan.toLocalTempoStability
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromBpmConfidence = plan.fromBpmConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toBpmConfidence = plan.toBpmConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromBeatGridConfidence = plan.fromBeatGridConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toBeatGridConfidence = plan.toBeatGridConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fromDownbeatConfidence = plan.fromDownbeatConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.toDownbeatConfidence = plan.toDownbeatConfidence
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.halfDoubleInterpretation = plan.halfDoubleInterpretation
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.failedConditionDetail = plan.failedConditionDetail
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.rejectedStrategies = plan.rejectedStrategies
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.recipeName = plan.recipe.recipeName
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.requestedRecipe = "\(plan.recipe.recipeName) (\(String(describing: plan.fxStyle)))"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedRecipe = "\(plan.recipe.recipeName) (\(String(describing: plan.fxStyle)))"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.recipeScore = plan.recipe.suitabilityScore
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.recipeReasons = plan.recipe.selectionReasons
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.vocalPocketDb = plan.recipe.vocalPocketDb
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.loopDurationBeats = plan.recipe.loopDurationBeats
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.dropSwapActive = plan.recipe.dropSwapActive

        guard isPlaying else {
            transitionState = .fallback
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Outgoing render clock unavailable"
            commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
            return false
        }
        let outgoingFile = (activeDeck == .a ? fileA : fileB)
        let outgoingStream = (activeDeck == .a ? streamA : streamB)
        var outCurrentSecForClock: Double?
        if let outgoingFile,
           let outgoingRenderTime = (activeDeck == .a ? deckA : deckB).lastRenderTime,
           let outgoingPlayerTime = (activeDeck == .a ? deckA : deckB).playerTime(forNodeTime: outgoingRenderTime),
           outgoingFile.processingFormat.sampleRate > 0,
           outgoingPlayerTime.sampleRate > 0 {
            let outStartFrameRef = activeDeck == .a ? startFrameA : startFrameB
            outCurrentSecForClock = Double(outStartFrameRef + outgoingPlayerTime.sampleTime) / outgoingFile.processingFormat.sampleRate
        } else if let outgoingStream, outgoingStream.sampleRate > 0 {
            outCurrentSecForClock = outgoingStream.seekBaseSec + Double(outgoingStream.renderedFramesPtr.pointee) / outgoingStream.sampleRate
        }
        let handoffModeLabel = "\(outgoingStream != nil ? "Stream" : "File")→\(incomingStream != nil ? "Stream" : "File")"
        guard let outCurrentSec = outCurrentSecForClock else {
            transitionState = .fallback
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Outgoing render clock unavailable"
            commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
            return false
        }

        let prepStart = CACurrentMediaTime()
        transitionState = .preparing
        let transGen = transitionGeneration

        let outgoingDeck = activeDeck
        let incomingDeck: Deck = (outgoingDeck == .a) ? .b : .a
        let outgoingNode = outgoingDeck == .a ? deckA : deckB
        let incomingNode = incomingDeck == .a ? deckA : deckB
        let outgoingEq = outgoingDeck == .a ? deckEqA : deckEqB
        let incomingEq = incomingDeck == .a ? deckEqA : deckEqB
        let outgoingMixer = outgoingDeck == .a ? mixerA : mixerB
        let incomingMixer = incomingDeck == .a ? mixerA : mixerB
        let outgoingPitch = outgoingDeck == .a ? pitchA : pitchB
        let incomingPitch = incomingDeck == .a ? pitchA : pitchB
        let incomingVarispeed = incomingDeck == .a ? varispeedA : varispeedB
        let outgoingVarispeed = outgoingDeck == .a ? varispeedA : varispeedB
        let outgoingDelay = outgoingDeck == .a ? delayA : delayB
        let incomingDelay = incomingDeck == .a ? delayA : delayB
        incomingDelay.wetDryMix = 0.0
        incomingDelay.bypass = true

        var incomingFileOpt: AVAudioFile?
        var inStreamOpt: ProgressiveDeckStream?
        var inStreamFormatOpt: AVAudioFormat?
        var inSR: Double = 44_100
        var inTotalFrames: AVAudioFramePosition = 0
        var inStartFrame: AVAudioFramePosition = 0
        var inRemainingFrames: AVAudioFrameCount = 0

        if let incomingStream {
            if let (stream, fmt) = try? makeProgressiveStream(streamInfo: incomingStream, initiallyPaused: true) {
                inStreamOpt = stream
                inStreamFormatOpt = fmt
                inSR = stream.sampleRate
            } else {
                transitionState = .fallback
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Incoming progressive stream invalid"
                commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
                return false
            }
        } else if let url {
            let loadedFile: AVAudioFile
            if preparedDeckURL == url, let preFile = preparedDeckFile {
                loadedFile = preFile
                clearPreparedDeck()
            } else if let opened = try? AVAudioFile(forReading: url) {
                loadedFile = opened
            } else {
                transitionState = .fallback
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Incoming audio file unreadable"
                commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
                return false
            }
            inSR = loadedFile.processingFormat.sampleRate
            inTotalFrames = loadedFile.length
            guard inSR > 0, inTotalFrames > 0 else {
                transitionState = .fallback
                return false
            }
            inStartFrame = min(max(AVAudioFramePosition(plan.inStartSourceSec * inSR), 0), inTotalFrames)
            inRemainingFrames = AVAudioFrameCount(max(inTotalFrames - inStartFrame, 0))
            guard inRemainingFrames > 0 else {
                transitionState = .fallback
                return false
            }
            incomingFileOpt = loadedFile
        } else {
            transitionState = .fallback
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Incoming source missing"
            commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
            return false
        }

        let rawDeltaSec = plan.outStartSourceSec - outCurrentSec
        if rawDeltaSec < 0.03 {
            transitionState = .fallback
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.fallback.rawValue
            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.fallbackReason = "Insufficient lead time for hardware schedule"
            commitCurrentTransitionHistory(state: AutoMixTransitionState.fallback.rawValue)
            return false
        }

        // Audio DSP & BeatSync are strictly independent of UI Performance Profile (Normal/Eco/Thermal/LPM)
        let usePitchLock = plan.preservePitch && abs(plan.targetTempoRatio - 1.0) > 0.004
        let effectiveRatio = usePitchLock ? Float(min(max(plan.targetTempoRatio, 0.90), 1.10)) : Float(1.0)
        let executedStrategyName: String = Self.strategyDisplayName(plan.strategy)

        incomingNode.stop()
        incomingMixer.outputVolume = 0.0
        incomingVarispeed.rate = basePlaybackRate
        incomingVarispeed.bypass = abs(basePlaybackRate - 1.0) <= 0.004

        if usePitchLock {
            incomingPitch.rate = effectiveRatio
            incomingPitch.bypass = false
        } else {
            incomingPitch.rate = 1.0
            incomingPitch.bypass = abs(incomingPitch.pitch) <= 1.0
        }

        let dspLatencySec = usePitchLock ? min(max(incomingPitch.latency, 0.0), 0.15) : 0.0
        let compensatedDeltaSec = max(0.02, rawDeltaSec - dspLatencySec)
        let hostNow = mach_absolute_time()
        let baseHostTime = outgoingNode.lastRenderTime?.hostTime ?? hostNow
        let rawTargetHostTime = baseHostTime + AVAudioTime.hostTime(forSeconds: compensatedDeltaSec)
        let minSafeHostTime = hostNow + AVAudioTime.hostTime(forSeconds: 0.08)
        let targetHostTime = max(rawTargetHostTime, minSafeHostTime)
        // If lead time is tight (<= 100ms), schedule at: nil so AVAudioPlayerNode never drops the segment on a missed hostTime.
        let useImmediateSchedule = compensatedDeltaSec <= 0.10
        let scheduledAudioTime: AVAudioTime? = useImmediateSchedule ? nil : AVAudioTime(hostTime: targetHostTime)

        let eqMode: TransitionEqMode = switch plan.eqMode {
        case .centerBassSwap: .centerBassSwap
        case .earlyBassSwap: .earlyBassSwap
        case .lateBassSwap: .lateBassSwap
        case .none: .none
        }
        let volCurve: TransitionVolumeCurve = switch plan.volumeProfile {
        case .smooth: .smooth
        case .overlap: .overlap
        case .fade: .fade
        }
        let fxMode: TransitionEffectMode = switch plan.filterMode {
        case .none: .none
        case .lowPass: .lowPass
        case .highPass: .highPass
        }

        let legacyPresetName: String = {
            if plan.durationSec <= 0.15 { return "Gapless" }
            switch plan.fxStyle {
            case .vinylBrake: return "Vinyl Brake"
            case .tapeWhoosh: return "Tape Whoosh"
            case .cleanWhip: return "Clean Whip"
            case .echoTail: return "Echo Tail"
            case .muffle: return "Muffle"
            case .rise: return "Rise"
            case .bassSwap: return "Bass Swap"
            case .bassCut: return "Bass Cut"
            case .filterCut: return "Filter Cut"
            case .smoothFade: return "Smooth Fade"
            }
        }()

        incomingEq.bands[0].gain = (plan.durationSec > 0.2 && eqMode != .none) ? -18.0 : 0.0
        incomingEq.bands[1].bypass = true
        incomingEq.bands[2].gain = 0.0
        incomingEq.bands[2].bypass = true
        if plan.durationSec > 0.2 {
            if fxMode == .highPass || legacyPresetName == "Rise" {
                // Gentle sweepable LP entry (swept open to 20 kHz in mixTimer, never left stuck)
                incomingEq.bands[1].filterType = .lowPass
                incomingEq.bands[1].frequency = 600
                incomingEq.bands[1].bypass = false
            } else if legacyPresetName == "Filter Cut" {
                // Gentle HP entry (swept down to 20 Hz in mixTimer)
                incomingEq.bands[1].filterType = .highPass
                incomingEq.bands[1].frequency = 220
                incomingEq.bands[1].bypass = false
            }
            // Note: BassSwap and BassCut use bands[0] (lowShelf 120 Hz) for bass swap;
            // NEVER lock bands[1] to a 120 Hz lowPass on the incoming track!
        }

        scheduledSegmentGeneration &+= 1
        let segGen = scheduledSegmentGeneration
        incomingNode.stop()
        detachProgressiveDeck(incomingDeck)
        if incomingDeck == .a {
            fileA = incomingFileOpt
            startFrameA = inStartFrame
            streamA = inStreamOpt
        } else {
            fileB = incomingFileOpt
            startFrameB = inStartFrame
            streamB = inStreamOpt
        }

        transitionState = .ready
        if let inStream = inStreamOpt, let inFmt = inStreamFormatOpt {
            let inInputMixer = incomingDeck == .a ? deckInputMixerA : deckInputMixerB
            engine.attach(inStream.sourceNode)
            engine.connect(inStream.sourceNode, to: inInputMixer, format: inFmt)
        } else if let incomingFile = incomingFileOpt {
            incomingNode.scheduleSegment(
                incomingFile,
                startingFrame: inStartFrame,
                frameCount: inRemainingFrames,
                at: scheduledAudioTime,
                completionCallbackType: .dataPlayedBack
            ) { [weak self] _ in
                Task { @MainActor [weak self] in
                    guard let self,
                          !self.isRecoveringConfiguration,
                          self.scheduledSegmentGeneration == segGen,
                          self.activeDeck == incomingDeck,
                          self.isPlaying else { return }
                    self.isPlaying = false
                    self.stopPositionTimer()
                    self.onPlaybackStateChanged?(false)
                    self.onTrackFinished?()
                }
            }
            incomingNode.play()
        }
        scheduledDeck = incomingDeck
        transitionState = .scheduled
        activeTransitionDurationSec = plan.durationSec
        PerformanceCoordinator.shared.autoMixReadiness.deckReady = true

        let prepMs = (CACurrentMediaTime() - prepStart) * 1000.0
        PerformanceCoordinator.shared.autoMixReadiness.mixReady = true
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedStrategy = executedStrategyName
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedDspPreset = legacyPresetName
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedRecipe = "\(plan.recipe.recipeName) (\(legacyPresetName))"
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.scheduled.rawValue
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.plannedLeadTimeSec = (rawDeltaSec * 1000.0).rounded() / 1000.0
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.tempoRatio = Double(effectiveRatio)
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.dspLatencyMs = dspLatencySec * 1000.0
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionDurationSec = plan.durationSec
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.outgoingGainLinear = plan.outgoingGainLinear
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.incomingGainLinear = plan.incomingGainLinear
        PerformanceCoordinator.shared.autoMixExecutionDiagnostics.preparationLatencyMs = prepMs

        let isBeatAlignedStrategy = plan.strategy == .beatBlend || plan.strategy == .phraseMix || plan.strategy == .bassSwap || plan.strategy == .manual

        let timerDeltaSec = useImmediateSchedule
            ? 0.01
            : max(
                0.01,
                AVAudioTime.seconds(forHostTime: targetHostTime) - AVAudioTime.seconds(forHostTime: mach_absolute_time())
            )
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now() + timerDeltaSec, leeway: .milliseconds(2))
        timer.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self,
                      self.transitionGeneration == transGen,
                      self.transitionState == .scheduled else { return }

                // Measure actual source position at transition handoff
                let actualSourceSec: Double? = {
                    if let outFile = outgoingFile,
                       let rt = outgoingNode.lastRenderTime,
                       let pt = outgoingNode.playerTime(forNodeTime: rt),
                       outFile.processingFormat.sampleRate > 0 {
                        let outStartFrameRef = outgoingDeck == .a ? self.startFrameA : self.startFrameB
                        return Double(outStartFrameRef + pt.sampleTime) / outFile.processingFormat.sampleRate
                    }
                    if let outStream = outgoingStream, outStream.sampleRate > 0 {
                        return outStream.seekBaseSec + Double(outStream.renderedFramesPtr.pointee) / outStream.sampleRate
                    }
                    return nil
                }()
                if let actualSourceSec {
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.actualStartSourceSec = actualSourceSec
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.startTimingErrorMs =
                        (actualSourceSec - plan.outStartSourceSec) * 1000.0
                    if isBeatAlignedStrategy && !outgoingBeatGridSec.isEmpty {
                        var nearestDelta = Double.greatestFiniteMagnitude
                        for b in outgoingBeatGridSec {
                            let d = actualSourceSec - b
                            if abs(d) < abs(nearestDelta) {
                                nearestDelta = d
                            }
                        }
                        if nearestDelta.isFinite && abs(nearestDelta) < 2.0 {
                            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.beatAlignmentErrorMs = nearestDelta * 1000.0
                        }
                    }
                }

                if !self.engine.isRunning {
                    try? self.engine.start()
                }
                let handoffT0 = CACurrentMediaTime()
                if let inStream = inStreamOpt {
                    let st = inStream.stateCodePtr.pointee
                    if st == 4 || st == 5 {
                        // Incoming progressive stream errored or was cancelled; NEVER silence outgoing deck prematurely.
                        self.cancelScheduledTransition(reason: "Incoming progressive stream unavailable (state=\(st))")
                        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.lastHandoffMode = "\(handoffModeLabel) (deferred)"
                        return
                    }
                    inStream.seekBaseSec = max(plan.inStartSourceSec, 0.0)
                    inStream.pausedPtr.pointee = 0
                    Task { @MainActor [weak self] in
                        for _ in 0..<24 {
                            try? await Task.sleep(nanoseconds: 15_000_000)
                            guard let self, self.scheduledSegmentGeneration == segGen else { return }
                            if inStream.renderedFramesPtr.pointee > 0 {
                                PerformanceCoordinator.shared.handoffAndSeekDiagnostics.handoffGapMs = (CACurrentMediaTime() - handoffT0) * 1000.0
                                return
                            }
                        }
                        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.handoffGapMs = (CACurrentMediaTime() - handoffT0) * 1000.0
                        PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount += 1
                        PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "progressive_handoff_no_frames"
                    }
                } else if !incomingNode.isPlaying {
                    incomingNode.play()
                }
                PerformanceCoordinator.shared.handoffAndSeekDiagnostics.lastHandoffMode = handoffModeLabel
                if inStreamOpt == nil {
                    let gapMs = (CACurrentMediaTime() - handoffT0) * 1000.0
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.handoffGapMs = gapMs
                    PerformanceCoordinator.shared.preRenderBenchmark.lastMode = "Real-time"
                    PerformanceCoordinator.shared.preRenderBenchmark.realtimeHandoffGapMs = gapMs
                    PerformanceCoordinator.shared.preRenderBenchmark.cpuPct = PerformanceCoordinator.shared.latestCpuPct
                    PerformanceCoordinator.shared.preRenderBenchmark.ramMb = PerformanceCoordinator.shared.latestRamMb
                }
                self.isBufferingSeek = false
                self.playbackGeneration += 1
                self.activeDeck = incomingDeck
                self.scheduledDeck = nil
                if inStreamOpt != nil, let info = incomingStream {
                    self.durationSec = max(incomingDurationSec, 0)
                    self.activeAudioDetails = Self.streamDetails(from: info)
                    self.currentTimeSec = max(plan.inStartSourceSec, 0.0)
                } else if let incomingFile = incomingFileOpt, let url {
                    self.durationSec = Double(inTotalFrames) / inSR
                    self.activeAudioDetails = AudioStreamDetails.inspect(url: url, file: incomingFile, durationSec: self.durationSec)
                    self.currentTimeSec = plan.inStartSourceSec
                }
                self.approachingEndFired = false
                self.prepTransitionFired = false
                self.startPositionTimer()
                let incomingActive = (inStreamOpt != nil) || incomingNode.isPlaying
                PerformanceCoordinator.shared.playbackStallDiagnostics.activeDeckLabel = (incomingDeck == .a) ? "A" : "B"
                PerformanceCoordinator.shared.playbackStallDiagnostics.activeDeckPlaying = incomingActive
                PerformanceCoordinator.shared.playbackStallDiagnostics.engineRunning = self.engine.isRunning
                if !self.engine.isRunning || !incomingActive {
                    PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount += 1
                    PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "handoff_deck_not_playing(engine=\(self.engine.isRunning),deck=\(incomingActive))"
                }
                onTransitionStart()

                // Watchdog: verify incomingNode actually advances sampleTime after handoff (prevents silent handoff)
                if let incomingFile = incomingFileOpt {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
                        guard let self,
                              self.scheduledSegmentGeneration == segGen,
                              self.activeDeck == incomingDeck,
                              self.isPlaying else { return }
                        let renderedFrames: AVAudioFramePosition = {
                            guard let rt = incomingNode.lastRenderTime,
                                  let pt = incomingNode.playerTime(forNodeTime: rt) else { return 0 }
                            return pt.sampleTime
                        }()
                        if renderedFrames <= 0 || !incomingNode.isPlaying || !self.engine.isRunning {
                            if !self.engine.isRunning {
                                try? self.engine.start()
                            }
                            incomingNode.stop()
                            incomingNode.scheduleSegment(
                                incomingFile,
                                startingFrame: inStartFrame,
                                frameCount: inRemainingFrames,
                                at: nil,
                                completionCallbackType: .dataPlayedBack
                            ) { [weak self] _ in
                                Task { @MainActor [weak self] in
                                    guard let self,
                                          !self.isRecoveringConfiguration,
                                          self.scheduledSegmentGeneration == segGen,
                                          self.activeDeck == incomingDeck,
                                          self.isPlaying else { return }
                                    self.isPlaying = false
                                    self.stopPositionTimer()
                                    self.onPlaybackStateChanged?(false)
                                    self.onTrackFinished?()
                                }
                            }
                            incomingNode.play()
                            if self.transitionState != .mixing {
                                incomingMixer.outputVolume = self.activeTrackNormalizationGain
                            }
                            PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount += 1
                            PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "silent_handoff_recovered(frames=\(renderedFrames))"
                        }
                    }
                }

                let inGain: Float = applyLoudnessNormalization
                    ? Float(min(max(plan.incomingGainLinear, 0.25), 1.5))
                    : 1.0
                self.activeTrackNormalizationGain = inGain
                if plan.durationSec <= 0.15 {
                    if incomingActive && self.engine.isRunning {
                        outgoingNode.stop()
                        self.detachProgressiveDeck(outgoingDeck)
                        outgoingMixer.outputVolume = 0.0
                    }
                    incomingMixer.outputVolume = inGain
                    incomingEq.bands[0].gain = 0.0
                    incomingEq.bands[1].bypass = true
                    self.transitionState = .completed
                    self.activeTransitionDurationSec = 0
                    PerformanceCoordinator.shared.autoMixReadiness.mixReady = false
                    PerformanceCoordinator.shared.autoMixReadiness.deckReady = self.hasInactiveDeckFile
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.completed.rawValue
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.completedCount += 1
                    self.commitCurrentTransitionHistory(state: AutoMixTransitionState.completed.rawValue)
                    self.activeTransitionId = nil
                    self.onTransitionCompleted?()
                    return
                }

                self.transitionState = .mixing
                self.isCrossfading = true
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.mixing.rawValue

                if plan.fxStyle == .echoTail || plan.recipe.echoTailWet > 0.01 {
                    let bpm = plan.fromBpm ?? 124.0
                    let divSec = bpm >= 132.0 ? (60.0 / bpm) : (bpm >= 96.0 ? (45.0 / bpm) : (30.0 / bpm))
                    outgoingDelay.delayTime = min(max(divSec, 0.16), 0.48)
                    outgoingDelay.feedback = 28.0
                    outgoingDelay.lowPassCutoff = 3400.0
                    outgoingDelay.wetDryMix = 0.0
                    outgoingDelay.bypass = false
                }
                if plan.recipe.vocalPocketDb < -0.5 {
                    outgoingEq.bands[2].gain = 0.0
                    outgoingEq.bands[2].bypass = false
                }
                if legacyPresetName != "Smooth Fade" && legacyPresetName != "Gapless" {
                    if legacyPresetName == "Muffle" || legacyPresetName == "Bass Swap" || legacyPresetName == "Bass Cut" || legacyPresetName == "Filter Cut" || legacyPresetName == "Vinyl Brake" {
                        outgoingEq.bands[1].filterType = .lowPass
                        outgoingEq.bands[1].frequency = (legacyPresetName == "Filter Cut" || legacyPresetName == "Vinyl Brake") ? 4500 : 18000
                        outgoingEq.bands[1].bypass = false
                    } else if legacyPresetName == "Rise" || legacyPresetName == "Tape Whoosh" || legacyPresetName == "Echo Tail" {
                        outgoingEq.bands[1].filterType = .highPass
                        outgoingEq.bands[1].frequency = legacyPresetName == "Echo Tail" ? 140 : 60
                        outgoingEq.bands[1].bypass = false
                    }
                }

                let mixStartDate = Date()
                let mixDur = plan.durationSec
                // Outgoing mixer already holds its own normalization gain; do NOT multiply again (no double normalization).
                let initialOutVol = outgoingMixer.outputVolume
                var whooshTriggered = false
                let mixTimer = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] tmr in
                    MainActor.assumeIsolated {
                        guard let self, self.transitionGeneration == transGen else {
                            tmr.invalidate()
                            return
                        }
                        let elapsed = Date().timeIntervalSince(mixStartDate)
                        let t = min(max(elapsed / mixDur, 0.0), 1.0)

                        let baked = self.sampleBakedFrame(bakedFrames, at: t)
                        let outFactor: Double
                        let inFactor: Double
                        if let baked {
                            outFactor = Double(baked.outGain)
                            inFactor = Double(baked.inGain)
                        } else {
                            switch volCurve {
                            case .overlap:
                                outFactor = t < 0.72 ? 1.0 : max(0.0, (1.0 - t) / 0.28)
                                inFactor = t > 0.25 ? 1.0 : min(1.0, t / 0.25)
                            case .fade:
                                outFactor = min(max(1.0 - t / 0.72, 0.0), 1.0)
                                inFactor = min(max((t - 0.24) / 0.66, 0.0), 1.0)
                            case .smooth:
                                outFactor = pow(max(0.0, cos(t * .pi / 2.0)), 1.15)
                                inFactor = pow(max(0.0, sin(t * .pi / 2.0)), 1.15)
                            }
                        }

                        outgoingMixer.outputVolume = Float(outFactor) * initialOutVol
                        incomingMixer.outputVolume = Float(inFactor) * inGain

                        // Open any incoming entry filter smoothly so incoming track is never muffled
                        if !incomingEq.bands[1].bypass {
                            if incomingEq.bands[1].filterType == .lowPass {
                                let openRatio = min(max(t / 0.75, 0.0), 1.0)
                                incomingEq.bands[1].frequency = Float(600.0 * pow(20000.0 / 600.0, openRatio))
                                if openRatio >= 1.0 { incomingEq.bands[1].bypass = true }
                            } else if incomingEq.bands[1].filterType == .highPass {
                                let openRatio = min(max(t / 0.75, 0.0), 1.0)
                                incomingEq.bands[1].frequency = Float(220.0 * pow(20.0 / 220.0, openRatio))
                                if openRatio >= 1.0 { incomingEq.bands[1].bypass = true }
                            }
                        }
                        if let baked {
                            outgoingEq.bands[0].gain = baked.outBassDb
                            incomingEq.bands[0].gain = baked.inBassDb
                            outgoingEq.bands[1].filterType = baked.outFilterIsHighpass ? .highPass : .lowPass
                            outgoingEq.bands[1].frequency = baked.outFilterHz
                            outgoingEq.bands[1].bypass = baked.outFilterBypass
                            if plan.fxStyle == .vinylBrake {
                                outgoingVarispeed.bypass = false
                                outgoingVarispeed.rate = max(0.25, baked.outRate * self.basePlaybackRate)
                            }
                            if plan.fxStyle == .echoTail {
                                outgoingDelay.wetDryMix = min(baked.delayWetPct, 34.0)
                            } else if plan.recipe.echoTailWet > 0.01 {
                                outgoingDelay.wetDryMix = Float(min(plan.recipe.echoTailWet, 0.28) * 100.0 * sin(t * .pi))
                            }
                            if plan.recipe.vocalPocketDb < -0.5 {
                                outgoingEq.bands[2].gain = Float(plan.recipe.vocalPocketDb * sin(t * .pi))
                            }
                            if plan.recipe.reverbWashWet > 0.01 && !self.reverb.bypass {
                                self.reverb.wetDryMix = Float(min(18.0, plan.recipe.reverbWashWet * 100.0 * sin(t * .pi)))
                            }
                            if baked.triggerWhoosh && !whooshTriggered {
                                whooshTriggered = true
                                self.triggerPreallocatedWhoosh()
                            }
                        } else {
                            switch eqMode {
                            case .centerBassSwap, .earlyBassSwap, .lateBassSwap:
                                let (center, width): (Double, Double) = switch eqMode {
                                case .centerBassSwap: (0.48, 0.34)
                                case .earlyBassSwap: (0.30, 0.32)
                                case .lateBassSwap: (0.62, 0.32)
                                case .none: (0.48, 0.34)
                                }
                                let p = min(max((t - (center - width * 0.5)) / width, 0.0), 1.0)
                                let ang = p * .pi / 2.0
                                outgoingEq.bands[0].gain = Float(20.0 * log10(max(cos(ang), 0.06)))
                                incomingEq.bands[0].gain = Float(20.0 * log10(max(sin(ang), 0.06)))
                            case .none:
                                break
                            }
                        }

                        if usePitchLock {
                            let u = min(max((t - 0.50) / 0.50, 0.0), 1.0)
                            let glide = u * u * (3.0 - 2.0 * u)
                            let curRate = effectiveRatio + Float(glide) * (1.0 - effectiveRatio)
                            incomingPitch.rate = curRate
                            incomingPitch.bypass = abs(curRate - 1.0) <= 0.002 && abs(incomingPitch.pitch) <= 1.0
                        }

                        if t >= 1.0 {
                            tmr.invalidate()
                            if !self.engine.isRunning {
                                try? self.engine.start()
                            }
                            if inStreamOpt == nil && !incomingNode.isPlaying {
                                incomingNode.play()
                            }
                            let incomingActive = (inStreamOpt != nil) || incomingNode.isPlaying
                            let hasEchoTail = plan.fxStyle == .echoTail || plan.recipe.echoTailWet > 0.01
                            if incomingActive && self.engine.isRunning {
                                outgoingNode.stop()
                                self.detachProgressiveDeck(outgoingDeck)
                                outgoingMixer.outputVolume = hasEchoTail ? 0.28 : 0.0
                            } else {
                                PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount += 1
                                PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "completion_incoming_not_playing(engine=\(self.engine.isRunning),deck=\(incomingActive))"
                            }
                            PerformanceCoordinator.shared.playbackStallDiagnostics.activeDeckPlaying = incomingActive
                            PerformanceCoordinator.shared.playbackStallDiagnostics.engineRunning = self.engine.isRunning
                            outgoingEq.bands[0].gain = 0.0
                            incomingEq.bands[0].gain = 0.0
                            outgoingEq.bands[1].bypass = true
                            incomingEq.bands[1].bypass = true
                            outgoingEq.bands[2].gain = 0.0
                            outgoingEq.bands[2].bypass = true
                            incomingEq.bands[2].gain = 0.0
                            incomingEq.bands[2].bypass = true
                            if plan.recipe.reverbWashWet > 0.01 && !self.reverb.bypass {
                                self.reverb.wetDryMix = 0
                            }
                            outgoingPitch.rate = 1.0
                            incomingPitch.rate = 1.0
                            let keepPitch = abs(incomingPitch.pitch) > 1.0
                            outgoingPitch.bypass = !keepPitch
                            incomingPitch.bypass = !keepPitch
                            outgoingVarispeed.rate = self.basePlaybackRate
                            outgoingVarispeed.bypass = abs(self.basePlaybackRate - 1.0) <= 0.004
                            if hasEchoTail {
                                self.scheduleEchoTailDecay(deck: outgoingDeck, initialWetPct: outgoingDelay.wetDryMix)
                            }
                            self.isCrossfading = false
                            self.crossfadeTimer = nil
                            self.transitionState = .completed
                            self.activeTransitionDurationSec = 0
                            PerformanceCoordinator.shared.autoMixReadiness.mixReady = false
                            PerformanceCoordinator.shared.autoMixReadiness.deckReady = self.hasInactiveDeckFile
                            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.completed.rawValue
                            PerformanceCoordinator.shared.autoMixExecutionDiagnostics.completedCount += 1
                            self.commitCurrentTransitionHistory(state: AutoMixTransitionState.completed.rawValue)
                            self.activeTransitionId = nil
                            self.onTransitionCompleted?()
                        }
                    }
                }
                self.crossfadeTimer = mixTimer
                RunLoop.main.add(mixTimer, forMode: .common)

                // Background-safe backup completion in case RunLoop.main Timer is coalesced while screen is locked
                DispatchQueue.main.asyncAfter(deadline: .now() + mixDur + 0.30) { [weak self] in
                    guard let self,
                          self.transitionGeneration == transGen,
                          self.transitionState == .mixing else { return }
                    self.crossfadeTimer?.invalidate()
                    self.crossfadeTimer = nil
                    if !self.engine.isRunning {
                        try? self.engine.start()
                    }
                    if !incomingNode.isPlaying {
                        incomingNode.play()
                    }
                    incomingMixer.outputVolume = inGain
                    let hasEchoTail = plan.fxStyle == .echoTail || plan.recipe.echoTailWet > 0.01
                    outgoingNode.stop()
                    outgoingMixer.outputVolume = hasEchoTail ? 0.28 : 0.0
                    outgoingEq.bands[0].gain = 0.0
                    incomingEq.bands[0].gain = 0.0
                    outgoingEq.bands[1].bypass = true
                    incomingEq.bands[1].bypass = true
                    outgoingEq.bands[2].gain = 0.0
                    outgoingEq.bands[2].bypass = true
                    incomingEq.bands[2].gain = 0.0
                    incomingEq.bands[2].bypass = true
                    if plan.recipe.reverbWashWet > 0.01 && !self.reverb.bypass {
                        self.reverb.wetDryMix = 0
                    }
                    outgoingPitch.rate = 1.0
                    incomingPitch.rate = 1.0
                    let keepPitch = abs(incomingPitch.pitch) > 1.0
                    outgoingPitch.bypass = !keepPitch
                    incomingPitch.bypass = !keepPitch
                    outgoingVarispeed.rate = self.basePlaybackRate
                    outgoingVarispeed.bypass = abs(self.basePlaybackRate - 1.0) <= 0.004
                    if hasEchoTail {
                        self.scheduleEchoTailDecay(deck: outgoingDeck, initialWetPct: outgoingDelay.wetDryMix)
                    }
                    self.isCrossfading = false
                    self.transitionState = .completed
                    self.activeTransitionDurationSec = 0
                    PerformanceCoordinator.shared.autoMixReadiness.mixReady = false
                    PerformanceCoordinator.shared.autoMixReadiness.deckReady = self.hasInactiveDeckFile
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.completed.rawValue
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.completedCount += 1
                    self.commitCurrentTransitionHistory(state: AutoMixTransitionState.completed.rawValue)
                    self.activeTransitionId = nil
                    self.onTransitionCompleted?()
                }
            }
        }
        scheduledTransitionTimer = timer
        timer.resume()
        return true
    }

    /// Phase 18F: Experimental hybrid handoff `A -> pre-rendered transition WAV -> B` with zero double DSP.
    /// Returns `false` if any precondition fails so caller can fall back immediately to Real-time AutoMix.
    func scheduleHybridPreRenderedTransition(
        rendered: FfiPreRenderedTransition,
        toURL: URL,
        plan: TransitionPlan,
        applyLoudnessNormalization: Bool = true,
        onTransitionStart: @escaping () -> Void
    ) -> Bool {
        ensureGraphConfigured()
        guard isPlaying else { return false }

        let renderedURL = URL(fileURLWithPath: rendered.wavPath)
        guard let renderedFile = try? AVAudioFile(forReading: renderedURL),
              let toFile = try? AVAudioFile(forReading: toURL),
              renderedFile.processingFormat.sampleRate > 0,
              toFile.processingFormat.sampleRate > 0,
              renderedFile.length > 0,
              toFile.length > 0 else {
            return false
        }

        let inSR = toFile.processingFormat.sampleRate
        let inResumeFrame = min(max(AVAudioFramePosition(rendered.inResumeSec * inSR), 0), toFile.length)
        let inRemainingFrames = AVAudioFrameCount(max(toFile.length - inResumeFrame, 0))
        guard inRemainingFrames > 0 else { return false }

        let outgoingDeck = activeDeck
        let outgoingNode = outgoingDeck == .a ? deckA : deckB
        let outgoingStream = outgoingDeck == .a ? streamA : streamB
        let outgoingFile = outgoingDeck == .a ? fileA : fileB
        var outCurrentSecOpt: Double?
        if let outgoingFile,
           let rt = outgoingNode.lastRenderTime,
           let pt = outgoingNode.playerTime(forNodeTime: rt),
           outgoingFile.processingFormat.sampleRate > 0,
           pt.sampleRate > 0 {
            let startF = outgoingDeck == .a ? startFrameA : startFrameB
            outCurrentSecOpt = Double(startF + pt.sampleTime) / outgoingFile.processingFormat.sampleRate
        } else if let outgoingStream, outgoingStream.sampleRate > 0 {
            outCurrentSecOpt = outgoingStream.seekBaseSec + Double(outgoingStream.renderedFramesPtr.pointee) / outgoingStream.sampleRate
        }
        guard let outCurrentSec = outCurrentSecOpt else { return false }

        let rawDeltaSec = rendered.outStartSec - outCurrentSec
        if rawDeltaSec < 0.03 { return false }

        cancelScheduledTransition()
        let newTransitionId = UUID()
        activeTransitionId = newTransitionId
        transitionState = .preparing
        let transGen = transitionGeneration

        let incomingDeck: Deck = (outgoingDeck == .a) ? .b : .a
        let incomingNode = incomingDeck == .a ? deckA : deckB
        let incomingEq = incomingDeck == .a ? deckEqA : deckEqB
        let outgoingMixer = outgoingDeck == .a ? mixerA : mixerB
        let incomingMixer = incomingDeck == .a ? mixerA : mixerB
        let incomingPitch = incomingDeck == .a ? pitchA : pitchB
        let incomingVarispeed = incomingDeck == .a ? varispeedA : varispeedB

        // Zero double DSP: all EQ/FX/gain/tempo are already baked into `renderedFile`
        incomingNode.stop()
        detachProgressiveDeck(incomingDeck)
        incomingMixer.outputVolume = 0.0
        incomingEq.bands[0].gain = 0.0
        incomingEq.bands[1].bypass = true
        incomingEq.bands[2].gain = 0.0
        incomingEq.bands[2].bypass = true
        incomingPitch.rate = 1.0
        incomingPitch.bypass = abs(incomingPitch.pitch) <= 1.0
        incomingVarispeed.rate = basePlaybackRate
        incomingVarispeed.bypass = abs(basePlaybackRate - 1.0) <= 0.004

        let hostNow = mach_absolute_time()
        let baseHostTime = outgoingNode.lastRenderTime?.hostTime ?? hostNow
        let targetHostTime = max(baseHostTime + AVAudioTime.hostTime(forSeconds: rawDeltaSec),
                                 hostNow + AVAudioTime.hostTime(forSeconds: 0.08))
        let useImmediate = rawDeltaSec <= 0.10
        let scheduledAudioTime: AVAudioTime? = useImmediate ? nil : AVAudioTime(hostTime: targetHostTime)

        scheduledSegmentGeneration &+= 1
        let segGen = scheduledSegmentGeneration
        if incomingDeck == .a {
            fileA = toFile
            startFrameA = inResumeFrame - renderedFile.length
            streamA = nil
        } else {
            fileB = toFile
            startFrameB = inResumeFrame - renderedFile.length
            streamB = nil
        }

        let inGain: Float = applyLoudnessNormalization
            ? Float(min(max(plan.incomingGainLinear, 0.25), 1.5))
            : 1.0

        incomingNode.scheduleSegment(
            renderedFile,
            startingFrame: 0,
            frameCount: AVAudioFrameCount(renderedFile.length),
            at: scheduledAudioTime,
            completionCallbackType: .dataPlayedBack
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.scheduledSegmentGeneration == segGen else { return }
                incomingMixer.outputVolume = inGain
            }
        }
        incomingNode.scheduleSegment(
            toFile,
            startingFrame: inResumeFrame,
            frameCount: inRemainingFrames,
            at: nil,
            completionCallbackType: .dataPlayedBack
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self,
                      !self.isRecoveringConfiguration,
                      self.scheduledSegmentGeneration == segGen,
                      self.activeDeck == incomingDeck,
                      self.isPlaying else { return }
                self.isPlaying = false
                self.stopPositionTimer()
                self.onPlaybackStateChanged?(false)
                self.onTrackFinished?()
            }
        }
        incomingNode.play()

        scheduledDeck = incomingDeck
        transitionState = .scheduled
        activeTransitionDurationSec = rendered.durationSec

        let timerDeltaSec = useImmediate
            ? 0.01
            : max(0.01, AVAudioTime.seconds(forHostTime: targetHostTime) - AVAudioTime.seconds(forHostTime: mach_absolute_time()))
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now() + timerDeltaSec, leeway: .milliseconds(2))
        timer.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self,
                      self.transitionGeneration == transGen,
                      self.transitionState == .scheduled else { return }
                let handoffT0 = CACurrentMediaTime()
                if !self.engine.isRunning {
                    try? self.engine.start()
                }
                if !incomingNode.isPlaying {
                    incomingNode.play()
                }
                // Seamless handoff: renderedFile already starts with exact outgoing audio at outStartSec
                outgoingNode.stop()
                self.detachProgressiveDeck(outgoingDeck)
                outgoingMixer.outputVolume = 0.0
                incomingMixer.outputVolume = 1.0
                self.activeTrackNormalizationGain = inGain
                self.playbackGeneration += 1
                self.activeDeck = incomingDeck
                self.scheduledDeck = nil
                self.durationSec = Double(toFile.length) / inSR
                self.activeAudioDetails = AudioStreamDetails.inspect(url: toURL, file: toFile, durationSec: self.durationSec)
                self.currentTimeSec = rendered.inResumeSec - rendered.durationSec
                self.approachingEndFired = false
                self.prepTransitionFired = false
                self.startPositionTimer()

                let gapMs = (CACurrentMediaTime() - handoffT0) * 1000.0
                PerformanceCoordinator.shared.handoffAndSeekDiagnostics.lastHandoffMode = "PreRender(File→WAV→File)"
                PerformanceCoordinator.shared.handoffAndSeekDiagnostics.handoffGapMs = gapMs
                PerformanceCoordinator.shared.preRenderBenchmark.lastMode = "Pre-render"
                PerformanceCoordinator.shared.preRenderBenchmark.renderTimeMs = rendered.renderTimeMs
                PerformanceCoordinator.shared.preRenderBenchmark.rtf = rendered.rtf
                PerformanceCoordinator.shared.preRenderBenchmark.cacheBytes = rendered.cacheBytes
                PerformanceCoordinator.shared.preRenderBenchmark.prerenderHandoffGapMs = gapMs
                PerformanceCoordinator.shared.preRenderBenchmark.prerenderSuccessCount += 1
                PerformanceCoordinator.shared.preRenderBenchmark.peakDbfs = rendered.peakDbfs
                PerformanceCoordinator.shared.preRenderBenchmark.maxStepDelta = rendered.maxStepDelta
                PerformanceCoordinator.shared.preRenderBenchmark.cpuPct = PerformanceCoordinator.shared.latestCpuPct
                PerformanceCoordinator.shared.preRenderBenchmark.ramMb = PerformanceCoordinator.shared.latestRamMb

                self.transitionState = .completed
                self.activeTransitionDurationSec = 0
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.transitionState = AutoMixTransitionState.completed.rawValue
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.executedStrategy = "\(plan.recipe.recipeName) (Pre-render)"
                PerformanceCoordinator.shared.autoMixExecutionDiagnostics.completedCount += 1
                self.commitCurrentTransitionHistory(state: AutoMixTransitionState.completed.rawValue)
                self.activeTransitionId = nil
                onTransitionStart()
                self.onTransitionCompleted?()
            }
        }
        scheduledTransitionTimer = timer
        timer.resume()
        return true
    }

    private static func strategyDisplayName(_ s: TransitionStrategy) -> String {
        switch s {
        case .beatBlend: return "Beat Blend"
        case .phraseMix: return "Phrase Mix"
        case .bassSwap: return "Bass Swap"
        case .energyMatch: return "Energy Match"
        case .smoothFade: return "Smooth Fade"
        case .gapless: return "Gapless"
        case .manual: return "Manual"
        }
    }

    func markApproachingTransitionStarted() {
        playbackGeneration += 1
        scheduledSegmentGeneration &+= 1
        approachingEndFired = true
    }

    func stopForTrackSwitch() {
        cancelScheduledTransition(reason: "Track switched")
        playbackGeneration += 1
        wasPlayingBeforeInterruption = false
        deckA.stop()
        deckB.stop()
        detachProgressiveDeck(.a)
        detachProgressiveDeck(.b)
        fileA = nil
        fileB = nil
        mixerA.outputVolume = 0.0
        mixerB.outputVolume = 0.0
        deckEqA.bands[0].gain = 0.0
        deckEqB.bands[0].gain = 0.0
        deckEqA.bands[1].bypass = true
        deckEqB.bands[1].bypass = true
        deckEqA.bands[2].gain = 0.0
        deckEqB.bands[2].gain = 0.0
        deckEqA.bands[2].bypass = true
        deckEqB.bands[2].bypass = true
        let useVarispeed = abs(basePlaybackRate - 1.0) > 0.005
        varispeedA.rate = basePlaybackRate
        varispeedB.rate = basePlaybackRate
        varispeedA.bypass = !useVarispeed
        varispeedB.bypass = !useVarispeed
        let keepPitch = abs(pitchA.pitch) > 1.0
        pitchA.rate = 1.0
        pitchB.rate = 1.0
        pitchA.bypass = !keepPitch
        pitchB.bypass = !keepPitch
        isPlaying = false
        stopPositionTimer()
        currentTimeSec = 0
        durationSec = 0
        approachingEndFired = false
        prepTransitionFired = false
    }

    func togglePlayPause() {
        setPlaying(!isPlaying)
    }

    func setPlaying(_ shouldPlay: Bool) {
        if let stream = (activeDeck == .a ? streamA : streamB) {
            ensureGraphConfigured()
            if !shouldPlay {
                cancelScheduledTransition(reason: "Paused during transition")
                stream.pausedPtr.pointee = 1
                isPlaying = false
                wasPlayingBeforeInterruption = false
                stopPositionTimer()
                if engine.isRunning {
                    engine.pause()
                }
                onPlaybackStateChanged?(false)
            } else {
                do {
                    try? AVAudioSession.sharedInstance().setActive(true)
                    if !engine.isRunning {
                        try engine.start()
                    }
                    stream.pausedPtr.pointee = 0
                    isPlaying = true
                    wasPlayingBeforeInterruption = false
                    startPositionTimer()
                    onPlaybackStateChanged?(true)
                } catch {
                    PerformanceCoordinator.shared.recordEvent(category: "Audio", message: "Stream resume failed: \(error.localizedDescription)")
                    isPlaying = false
                    onPlaybackStateChanged?(false)
                }
            }
            return
        }
        let hasFile = (activeDeck == .a ? fileA != nil : fileB != nil)
        guard hasFile else { return }
        ensureGraphConfigured()
        let node = activeDeck == .a ? deckA : deckB
        if !shouldPlay {
            cancelScheduledTransition(reason: "Paused during transition")
            node.pause()
            isPlaying = false
            wasPlayingBeforeInterruption = false
            stopPositionTimer()
            if engine.isRunning {
                engine.pause()
            }
            onPlaybackStateChanged?(false)
        } else {
            do {
                try? AVAudioSession.sharedInstance().setActive(true)
                let wasStopped = !engine.isRunning
                if wasStopped {
                    try engine.start()
                }
                // If iOS reclaimed/stopped the engine while paused, re-schedule the file at currentTimeSec
                // so AVAudioPlayerNode never plays an empty schedule.
                if wasStopped && node.lastRenderTime == nil {
                    let resumeAt = currentTimeSec
                    isPlaying = true
                    seek(to: resumeAt)
                } else {
                    node.play()
                    isPlaying = true
                    startPositionTimer()
                }
                wasPlayingBeforeInterruption = false
                if isPlaying {
                    onPlaybackStateChanged?(true)
                }
            } catch {
                PerformanceCoordinator.shared.recordEvent(category: "Audio", message: "File resume failed: \(error.localizedDescription)")
                isPlaying = false
                onPlaybackStateChanged?(false)
            }
        }
    }

    func seek(to seconds: Double) {
        // Cancel any active or scheduled crossfade and silence the inactive deck so seek never leaves two tracks playing
        cancelScheduledTransition(reason: "Seek")

        if activeDeck == .a ? fileA == nil : fileB == nil {
            if let stream = (activeDeck == .a ? streamA : streamB) {
                let clamped = min(max(seconds, 0), durationSec)
                if let cachedURL = stream.cachedURL {
                    let wasPlaying = isPlaying
                    isBufferingSeek = false
                    let norm = activeTrackNormalizationGain
                    try? playLocalFile(url: cachedURL, startAtSec: clamped, normalizationGain: norm, startPlaying: wasPlaying)
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.requestedPositionSec = clamped
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.actualPositionSec = clamped
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.uiPositionSec = clamped
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekAccepted = true
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekFallbackReason = nil
                    onProgressiveSeekCompleted?(clamped, true)
                } else if let seekHandler = onSeekProgressiveStream {
                    let sid = stream.streamId
                    let gen = stream.generation
                    stream.seekGeneration &+= 1
                    let mySeekGen = stream.seekGeneration
                    let wasPlaying = isPlaying
                    let reqStart = CACurrentMediaTime()
                    isBufferingSeek = true
                    stream.pausedPtr.pointee = 1
                    PerformanceCoordinator.shared.handoffAndSeekDiagnostics.requestedPositionSec = clamped
                    Task { @MainActor [weak self] in
                        let res = await seekHandler(sid, clamped)
                        guard let self else { return }
                        let currentStream = (self.activeDeck == .a ? self.streamA : self.streamB)
                        guard let currentStream,
                              currentStream.streamId == sid,
                              currentStream.generation == gen,
                              currentStream.seekGeneration == mySeekGen else {
                            return
                        }
                        self.isBufferingSeek = false
                        let latencyMs = (CACurrentMediaTime() - reqStart) * 1000.0
                        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekLatencyMs = latencyMs
                        if res.accepted {
                            let actual = self.durationSec > 0
                                ? min(max(res.actualSec, 0), self.durationSec)
                                : max(res.actualSec, 0)
                            currentStream.seekBaseSec = actual
                            currentStream.renderedFramesPtr.pointee = 0
                            self.currentTimeSec = actual
                            self.approachingEndFired = false
                            self.prepTransitionFired = false
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.actualPositionSec = actual
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.uiPositionSec = actual
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekAccepted = true
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekFallbackReason = nil
                        } else {
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekAccepted = false
                            PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekFallbackReason = "seek_rejected"
                        }
                        currentStream.pausedPtr.pointee = (self.isPlaying || wasPlaying) && self.isPlaying ? 0 : 1
                        self.onProgressiveSeekCompleted?(self.currentTimeSec, res.accepted)
                    }
                }
            } else {
                // Restored paused track before audio file/stream is loaded: keep currentTimeSec in sync
                // so UI, NowPlaying, and subsequent Play start at the sought position.
                let clamped = durationSec > 0 ? min(max(seconds, 0), durationSec) : max(seconds, 0)
                currentTimeSec = clamped
            }
            return
        }
        isBufferingSeek = false
        let file = activeDeck == .a ? fileA : fileB
        guard let file else { return }
        let sampleRate = file.processingFormat.sampleRate
        guard sampleRate > 0 else { return }
        let clamped = min(max(seconds, 0), durationSec)
        let frame = AVAudioFramePosition(clamped * sampleRate)
        let remaining = AVAudioFrameCount(max(file.length - frame, 0))
        let inactiveNode = activeDeck == .a ? deckB : deckA
        let inactiveMixer = activeDeck == .a ? mixerB : mixerA
        let inactiveEq = activeDeck == .a ? deckEqB : deckEqA
        inactiveNode.stop()
        inactiveMixer.outputVolume = 0.0
        inactiveEq.bands[0].gain = 0.0
        inactiveEq.bands[1].bypass = true
        inactiveEq.bands[2].gain = 0.0
        inactiveEq.bands[2].bypass = true

        let activeMixer = activeDeck == .a ? mixerA : mixerB
        let activeEq = activeDeck == .a ? deckEqA : deckEqB
        if activeMixer.outputVolume < 0.01 { activeMixer.outputVolume = activeTrackNormalizationGain }
        activeEq.bands[0].gain = 0.0
        activeEq.bands[1].bypass = true
        activeEq.bands[2].gain = 0.0
        activeEq.bands[2].bypass = true

        let node = activeDeck == .a ? deckA : deckB
        let wasPlaying = isPlaying
        node.stop()
        playbackGeneration += 1
        let gen = playbackGeneration

        let fileSeekT0 = CACurrentMediaTime()
        if activeDeck == .a { startFrameA = frame } else { startFrameB = frame }
        currentTimeSec = clamped
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.requestedPositionSec = clamped
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.actualPositionSec = clamped
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.uiPositionSec = clamped
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekAccepted = true
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekFallbackReason = nil
        PerformanceCoordinator.shared.handoffAndSeekDiagnostics.seekLatencyMs = (CACurrentMediaTime() - fileSeekT0) * 1000.0
        if transitionState != .mixing {
            approachingEndFired = false
            prepTransitionFired = false
        }

        if remaining > 0 {
            let deckForSegment = activeDeck
            node.scheduleSegment(
                file,
                startingFrame: frame,
                frameCount: remaining,
                at: nil,
                completionCallbackType: .dataPlayedBack
            ) { [weak self] _ in
                Task { @MainActor [weak self] in
                    guard let self,
                          !self.isRecoveringConfiguration,
                          self.playbackGeneration == gen,
                          self.activeDeck == deckForSegment,
                          self.isPlaying else { return }
                    self.isPlaying = false
                    self.stopPositionTimer()
                    self.onPlaybackStateChanged?(false)
                    self.onTrackFinished?()
                }
            }
            if wasPlaying {
                node.play()
                startPositionTimer()
            }
        } else if wasPlaying {
            isPlaying = false
            stopPositionTimer()
            onPlaybackStateChanged?(false)
            onTrackFinished?()
        }
    }

    private func startPositionTimer() {
        positionTimer?.invalidate()
        let timer = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.updatePlaybackPosition()
            }
        }
        positionTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func stopPositionTimer() {
        positionTimer?.invalidate()
        positionTimer = nil
    }

    func applyEQ(bandsDb: [Float], preampDb: Float, enabled: Bool) {
        ensureGraphConfigured()
        eq.bypass = !enabled
        preamp.outputVolume = pow(10, preampDb / 20.0)
        for (idx, gain) in bandsDb.prefix(10).enumerated() {
            eq.bands[idx].gain = gain
        }
    }

    func applyVitrineDSP(
        reverbMix: Float,
        reverbPreset: AVAudioUnitReverbPreset,
        speedRate: Float,
        pitchCents: Float,
        pan: Float
    ) {
        ensureGraphConfigured()
        reverb.loadFactoryPreset(reverbPreset)
        reverb.wetDryMix = min(max(reverbMix, 0), 80)
        preamp.pan = min(max(pan, -1.0), 1.0)
        basePlaybackRate = min(max(speedRate, 0.72), 1.32)
        let useVarispeed = abs(basePlaybackRate - 1.0) > 0.005
        let usePitch = abs(pitchCents) > 1.0

        varispeedA.rate = basePlaybackRate
        varispeedB.rate = basePlaybackRate
        varispeedA.bypass = !useVarispeed
        varispeedB.bypass = !useVarispeed

        pitchA.rate = 1.0
        pitchB.rate = 1.0
        pitchA.bypass = !usePitch
        pitchB.bypass = !usePitch
        pitchA.pitch = pitchCents
        pitchB.pitch = pitchCents
    }

    func liveCurrentTimeSec() -> Double {
        guard isPlaying else { return currentTimeSec }
        if let stream = (activeDeck == .a ? streamA : streamB), stream.sampleRate > 0 {
            if isBufferingSeek { return currentTimeSec }
            let renderedSec = stream.seekBaseSec + Double(stream.renderedFramesPtr.pointee) / stream.sampleRate
            if durationSec > 0 {
                return min(max(renderedSec, 0), durationSec)
            }
            return max(renderedSec, 0)
        }
        let node = activeDeck == .a ? deckA : deckB
        let file = activeDeck == .a ? fileA : fileB
        let startFrame = activeDeck == .a ? startFrameA : startFrameB

        guard let file,
              let nodeTime = node.lastRenderTime,
              let playerTime = node.playerTime(forNodeTime: nodeTime),
              file.processingFormat.sampleRate > 0,
              playerTime.sampleRate > 0 else {
            return currentTimeSec
        }
        let startSec = Double(startFrame) / file.processingFormat.sampleRate
        let renderedSec = Double(playerTime.sampleTime) / playerTime.sampleRate
        return min(max(startSec + renderedSec, 0), durationSec)
    }

    func updatePlaybackPosition() {
        if let stream = (activeDeck == .a ? streamA : streamB), stream.sampleRate > 0 {
            if !isBufferingSeek {
                let renderedSec = stream.seekBaseSec + Double(stream.renderedFramesPtr.pointee) / stream.sampleRate
                currentTimeSec = durationSec > 0 ? min(max(renderedSec, 0), durationSec) : max(renderedSec, 0)
            }
            if stream.stateCodePtr.pointee == 3 && !stream.eofHandled && !isBufferingSeek && !approachingEndFired && !isCrossfading {
                stream.eofHandled = true
                isPlaying = false
                stopPositionTimer()
                onPlaybackStateChanged?(false)
                if let cb = onProgressiveStreamEnded {
                    cb()
                } else {
                    onTrackFinished?()
                }
                return
            }
        } else {
            let node = activeDeck == .a ? deckA : deckB
            let file = activeDeck == .a ? fileA : fileB
            let startFrame = activeDeck == .a ? startFrameA : startFrameB

            guard let file,
                  let nodeTime = node.lastRenderTime,
                  let playerTime = node.playerTime(forNodeTime: nodeTime),
                  file.processingFormat.sampleRate > 0,
                  playerTime.sampleRate > 0 else {
                return
            }
            let startSec = Double(startFrame) / file.processingFormat.sampleRate
            let renderedSec = Double(playerTime.sampleTime) / playerTime.sampleRate
            currentTimeSec = min(max(startSec + renderedSec, 0), durationSec)
        }

        // Post-handoff safety invariant: active deck must never remain muted or filter-locked once transition has completed/settled
        if isPlaying, !isCrossfading,
           transitionState == .completed || transitionState == .idle || transitionState == .cancelled || transitionState == .fallback {
            let activeMixer = activeDeck == .a ? mixerA : mixerB
            let activeEq = activeDeck == .a ? deckEqA : deckEqB
            if activeMixer.outputVolume < 0.01 && activeTrackNormalizationGain >= 0.25 {
                activeMixer.outputVolume = activeTrackNormalizationGain
                PerformanceCoordinator.shared.playbackStallDiagnostics.stallCount += 1
                PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "post_handoff_zero_volume_restored"
            }
            if !activeEq.bands[1].bypass || !activeEq.bands[2].bypass {
                activeEq.bands[1].bypass = true
                activeEq.bands[2].gain = 0.0
                activeEq.bands[2].bypass = true
                PerformanceCoordinator.shared.playbackStallDiagnostics.lastStallReason = "post_handoff_stuck_eq_bypassed"
            }
        }

        if visualizerTapInstalled {
            let sample = visualizerTapLock.withLock { s -> VisualizerTapSample? in
                guard s.dirty else { return nil }
                s.dirty = false
                return s
            }
            if let s = sample {
                if s.peakLinear > 1e-6 && isCrossfading {
                    let db = 20.0 * log10(Double(s.peakLinear))
                    PerformanceCoordinator.shared.autoMixExecutionDiagnostics.measuredPeakDbfs = (db * 10.0).rounded() / 10.0
                }
                let raw: (CGFloat, CGFloat, CGFloat, CGFloat, CGFloat, CGFloat) = (
                    CGFloat(s.b0), CGFloat(s.b1), CGFloat(s.b2),
                    CGFloat(s.b3), CGFloat(s.b4), CGFloat(s.b5)
                )
                visualizer.bands[0] = visualizer.bands[0] * 0.55 + raw.0 * 0.45
                visualizer.bands[1] = visualizer.bands[1] * 0.55 + raw.1 * 0.45
                visualizer.bands[2] = visualizer.bands[2] * 0.55 + raw.2 * 0.45
                visualizer.bands[3] = visualizer.bands[3] * 0.55 + raw.3 * 0.45
                visualizer.bands[4] = visualizer.bands[4] * 0.55 + raw.4 * 0.45
                visualizer.bands[5] = visualizer.bands[5] * 0.55 + raw.5 * 0.45
            }
        }

        guard !isPreviewSessionActive else { return }
        if isPlaying,
           !prepTransitionFired,
           transitionState == .idle || transitionState == .completed || transitionState == .cancelled || transitionState == .fallback,
           durationSec > transitionPrepLeadSec + 6,
           (durationSec - currentTimeSec) <= transitionPrepLeadSec {
            prepTransitionFired = true
            onPrepareAutoMixTransition?()
        }

        if isPlaying,
           crossfadeLeadSec > 0.3,
           !approachingEndFired,
           transitionState != .scheduled && transitionState != .mixing && transitionState != .ready,
           durationSec > crossfadeLeadSec + 8,
           (durationSec - currentTimeSec) <= crossfadeLeadSec {
            approachingEndFired = true
            onApproachingEnd?()
        }
    }

    func setVisualizerActive(_ active: Bool) {
        if active {
            ensureGraphConfigured()
            guard !visualizerTapInstalled else { return }
            let format = engine.mainMixerNode.outputFormat(forBus: 0)
            guard format.sampleRate > 0 else { return }
            visualizerTapInstalled = true
            let tapLock = visualizerTapLock
            engine.mainMixerNode.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
                guard let channelData = buffer.floatChannelData?[0] else { return }
                let now = CACurrentMediaTime()
                let shouldProcess = tapLock.withLock { state -> Bool in
                    guard now - state.lastTimestamp >= 0.038 else { return false }
                    state.lastTimestamp = now
                    return true
                }
                guard shouldProcess else { return }

                let frameCount = Int(buffer.frameLength)
                guard frameCount > 0 else { return }
                let bandCount = 6
                let chunkSize = max(frameCount / bandCount, 1)

                @inline(__always)
                func bandLevel(_ b: Int) -> Float {
                    let start = b * chunkSize
                    let end = min(start + chunkSize, frameCount)
                    var sum: Float = 0
                    var i = start
                    while i < end {
                        let s = channelData[i]
                        sum += s * s
                        i += 2
                    }
                    let count = max((end - start) / 2, 1)
                    let rms = sqrtf(sum / Float(count))
                    return min(max(rms * 3.2, 0.06), 1.0)
                }

                let l0 = bandLevel(0)
                let l1 = bandLevel(1)
                let l2 = bandLevel(2)
                let l3 = bandLevel(3)
                let l4 = bandLevel(4)
                let l5 = bandLevel(5)
                var blockPeak: Float = 0
                var pIdx = 0
                while pIdx < frameCount {
                    let a = fabsf(channelData[pIdx])
                    if a > blockPeak { blockPeak = a }
                    pIdx += 4
                }

                tapLock.withLock { state in
                    state.b0 = l0
                    state.b1 = l1
                    state.b2 = l2
                    state.b3 = l3
                    state.b4 = l4
                    state.b5 = l5
                    state.peakLinear = blockPeak
                    state.dirty = true
                }
            }
        } else if visualizerTapInstalled {
            engine.mainMixerNode.removeTap(onBus: 0)
            visualizerTapInstalled = false
            visualizer.bands = [0.08, 0.12, 0.15, 0.12, 0.09, 0.06]
        }
    }

    private func observeAudioSessionNotifications() {
        NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            MainActor.assumeIsolated {
                guard let self,
                      let info = notification.userInfo,
                      let typeVal = info[AVAudioSessionInterruptionTypeKey] as? UInt,
                      let type = AVAudioSession.InterruptionType(rawValue: typeVal) else { return }

                if type == .began {
                    self.interruptionCount += 1
                    self.wasPlayingBeforeInterruption = self.isPlaying
                    PerformanceCoordinator.shared.recordEvent(
                        category: "Audio",
                        message: "AudioSession interruption #\(self.interruptionCount)"
                    )
                    if self.isPlaying {
                        self.cancelScheduledTransition(reason: "Audio interruption")
                        if let stream = (self.activeDeck == .a ? self.streamA : self.streamB) {
                            stream.pausedPtr.pointee = 1
                        }
                        let node = self.activeDeck == .a ? self.deckA : self.deckB
                        node.pause()
                        self.isPlaying = false
                        self.stopPositionTimer()
                        self.onPlaybackStateChanged?(false)
                    }
                } else if type == .ended {
                    let shouldResume = (info[AVAudioSessionInterruptionOptionKey] as? UInt)
                        .map { AVAudioSession.InterruptionOptions(rawValue: $0).contains(.shouldResume) } ?? false
                    let wasPlaying = self.wasPlayingBeforeInterruption
                    self.wasPlayingBeforeInterruption = false
                    if wasPlaying && shouldResume && !self.isPlaying {
                        self.togglePlayPause()
                    }
                }
            }
        }

        NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.updateCurrentOutputDevice()
                if let info = notification.userInfo,
                   let reasonVal = info[AVAudioSessionRouteChangeReasonKey] as? UInt,
                   let reason = AVAudioSession.RouteChangeReason(rawValue: reasonVal),
                   reason == .oldDeviceUnavailable,
                   self.isPlaying {
                    self.cancelScheduledTransition(reason: "Audio route removed")
                    if let stream = (self.activeDeck == .a ? self.streamA : self.streamB) {
                        stream.pausedPtr.pointee = 1
                    }
                    let node = self.activeDeck == .a ? self.deckA : self.deckB
                    node.pause()
                    self.isPlaying = false
                    self.wasPlayingBeforeInterruption = false
                    self.stopPositionTimer()
                    self.onPlaybackStateChanged?(false)
                }
            }
        }

        NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange,
            object: engine,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.handleEngineConfigurationChange()
            }
        }
    }

    private func handleEngineConfigurationChange() {
        guard graphConfigured, !isRecoveringConfiguration else { return }
        isRecoveringConfiguration = true
        defer { isRecoveringConfiguration = false }

        let resumeSec = liveCurrentTimeSec()
        let shouldResume = isPlaying
        cancelScheduledTransition(reason: "Engine configuration changed")

        if visualizerTapInstalled {
            engine.mainMixerNode.removeTap(onBus: 0)
            visualizerTapInstalled = false
            setVisualizerActive(true)
        }

        guard hasLoadedAudio else { return }

        if shouldResume {
            try? AVAudioSession.sharedInstance().setActive(true)
            if !engine.isRunning {
                try? engine.start()
            }
            guard engine.isRunning else {
                isPlaying = false
                stopPositionTimer()
                onPlaybackStateChanged?(false)
                return
            }
        }
        seek(to: resumeSec)
        if shouldResume {
            if let stream = (activeDeck == .a ? streamA : streamB) {
                if !isBufferingSeek {
                    stream.pausedPtr.pointee = 0
                }
                isPlaying = true
                startPositionTimer()
                onPlaybackStateChanged?(true)
            } else {
                let node = activeDeck == .a ? deckA : deckB
                node.play()
                isPlaying = true
                startPositionTimer()
                onPlaybackStateChanged?(true)
            }
        } else {
            isPlaying = false
            onPlaybackStateChanged?(false)
        }
    }

    private func updateCurrentOutputDevice() {
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        guard let port = outputs.first else {
            currentOutputDeviceName = "Динамик"
            currentOutputDeviceIcon = "speaker.wave.2.fill"
            return
        }
        let lower = port.portName.lowercased()
        currentOutputDeviceName = port.portName
        switch port.portType {
        case .airPlay:
            currentOutputDeviceIcon = "airplayaudio"
        case .carAudio:
            currentOutputDeviceIcon = "car.fill"
        case .bluetoothA2DP, .bluetoothHFP, .bluetoothLE:
            if lower.contains("airpods max") {
                currentOutputDeviceIcon = "airpodsmax"
            } else if lower.contains("airpods pro") {
                currentOutputDeviceIcon = "airpodspro"
            } else if lower.contains("airpods") {
                currentOutputDeviceIcon = "airpods"
            } else {
                currentOutputDeviceIcon = "headphones"
            }
        case .headphones:
            currentOutputDeviceIcon = "headphones"
        default:
            currentOutputDeviceIcon = "speaker.wave.2.fill"
        }
    }

    // MARK: - Isolated Mix Studio Preview (Non-Destructive)

    func beginIsolatedPreviewSession() {
        ensureGraphConfigured()
        guard !isPreviewSessionActive else { return }
        previewSavedWasPlaying = isPlaying
        isPreviewSessionActive = true
        if isPlaying {
            if let stream = (activeDeck == .a ? streamA : streamB) {
                stream.pausedPtr.pointee = 1
            }
            (activeDeck == .a ? deckA : deckB).pause()
            if isCrossfading {
                if let inStream = (activeDeck == .a ? streamB : streamA) {
                    inStream.pausedPtr.pointee = 1
                }
                (activeDeck == .a ? deckB : deckA).pause()
            }
            isPlaying = false
            stopPositionTimer()
        }
    }

    func playIsolatedTransitionPreview(
        fromURL: URL,
        toURL: URL,
        outStartSec: Double,
        inStartSec: Double,
        preRollSec: Double,
        fadeSec: Double,
        postRollSec: Double,
        tempoRate: Float,
        outRampRate: Float,
        volumeCurve: TransitionVolumeCurve,
        eqMode: TransitionEqMode,
        effectMode: TransitionEffectMode,
        fxStyle: TransitionFxStyle = .smoothFade,
        bakedFrames: [FfiDspFrame] = [],
        bpm: Double = 124.0
    ) throws {
        beginIsolatedPreviewSession()
        stopIsolatedPreviewNodesOnly()

        if !engine.isRunning {
            try AVAudioSession.sharedInstance().setActive(true)
            try engine.start()
        }

        let fileOut = try AVAudioFile(forReading: fromURL)
        let fileIn = try AVAudioFile(forReading: toURL)
        let srOut = max(fileOut.processingFormat.sampleRate, 1)
        let srIn = max(fileIn.processingFormat.sampleRate, 1)

        let outDurTotal = preRollSec + fadeSec
        let outFrameStart = AVAudioFramePosition(max(0, outStartSec) * srOut)
        let outMaxFrames = max(0, fileOut.length - outFrameStart)
        let outFrameCount = AVAudioFrameCount(min(Double(outMaxFrames), outDurTotal * srOut))

        let inDurTotal = fadeSec + postRollSec
        let inFrameStart = AVAudioFramePosition(max(0, inStartSec) * srIn)
        let inMaxFrames = max(0, fileIn.length - inFrameStart)
        let inFrameCount = AVAudioFrameCount(min(Double(inMaxFrames), inDurTotal * srIn))

        previewEqA.bands[0].gain = 0
        previewEqA.bands[1].bypass = true
        previewEqB.bands[0].gain = 0
        previewEqB.bands[1].bypass = true
        previewVarispeedA.rate = outRampRate
        previewVarispeedA.bypass = abs(outRampRate - 1.0) <= 0.004
        previewVarispeedB.rate = tempoRate
        previewVarispeedB.bypass = abs(tempoRate - 1.0) <= 0.004
        previewMixerA.outputVolume = 1.0
        previewMixerB.outputVolume = 0.0
        if fxStyle == .echoTail {
            let division: Double = bpm >= 132 ? 60.0 : (bpm >= 96 ? 45.0 : 30.0)
            transitionDelay.delayTime = min(max(division / max(bpm, 60.0), 0.16), 0.48)
            transitionDelay.feedback = 28
            transitionDelay.lowPassCutoff = 3400
            transitionDelay.bypass = false
        }

        if outFrameCount > 0 {
            previewDeckA.scheduleSegment(
                fileOut,
                startingFrame: outFrameStart,
                frameCount: outFrameCount,
                at: nil
            )
            previewDeckA.play()
        }

        let startDate = Date()
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now(), repeating: .milliseconds(33))
        var startedB = false
        var whooshTriggered = false

        timer.setEventHandler { [weak self] in
            guard let self, self.isPreviewSessionActive else { return }
            let elapsed = Date().timeIntervalSince(startDate)
            if elapsed >= preRollSec && !startedB {
                startedB = true
                if inFrameCount > 0 {
                    self.previewDeckB.scheduleSegment(
                        fileIn,
                        startingFrame: inFrameStart,
                        frameCount: inFrameCount,
                        at: nil
                    )
                    self.previewDeckB.play()
                }
            }

            if elapsed >= preRollSec {
                let t = min(max((elapsed - preRollSec) / max(fadeSec, 0.2), 0.0), 1.0)
                if let baked = self.sampleBakedFrame(bakedFrames, at: t) {
                    self.previewMixerA.outputVolume = baked.outGain
                    self.previewMixerB.outputVolume = baked.inGain
                    self.previewEqA.bands[0].gain = baked.outBassDb
                    self.previewEqB.bands[0].gain = baked.inBassDb
                    self.previewEqA.bands[1].filterType = baked.outFilterIsHighpass ? .highPass : .lowPass
                    self.previewEqA.bands[1].frequency = baked.outFilterHz
                    self.previewEqA.bands[1].bypass = baked.outFilterBypass
                    if fxStyle == .vinylBrake {
                        self.previewVarispeedA.bypass = false
                        self.previewVarispeedA.rate = max(0.25, baked.outRate)
                    }
                    if fxStyle == .echoTail {
                        self.transitionDelay.wetDryMix = min(baked.delayWetPct, 34.0)
                    }
                    if baked.triggerWhoosh && !whooshTriggered {
                        whooshTriggered = true
                        self.triggerPreallocatedWhoosh()
                    }
                    return
                }
                let (outVol, inVol): (Float, Float)
                switch volumeCurve {
                case .overlap:
                    outVol = t < 0.72 ? 1.0 : Float(max(0, (1.0 - t) / 0.28))
                    inVol = t > 0.25 ? 1.0 : Float(min(1, t / 0.25))
                case .fade:
                    outVol = Float(max(0, 1.0 - t * 1.85))
                    inVol = Float(max(0, (t - 0.45) / 0.55))
                case .smooth:
                    outVol = Float(cos(t * .pi * 0.5))
                    inVol = Float(sin(t * .pi * 0.5))
                }
                self.previewMixerA.outputVolume = outVol
                self.previewMixerB.outputVolume = inVol

                switch eqMode {
                case .centerBassSwap:
                    self.previewEqA.bands[0].gain = Float(-18.0 * min(1.0, t * 2.2))
                    self.previewEqB.bands[0].gain = Float(-18.0 * (1.0 - min(max((t - 0.35) / 0.65, 0.0), 1.0)))
                case .earlyBassSwap:
                    self.previewEqA.bands[0].gain = Float(-18.0 * min(1.0, t * 3.5))
                    self.previewEqB.bands[0].gain = Float(-18.0 * (1.0 - min(max((t - 0.12) / 0.50, 0.0), 1.0)))
                case .lateBassSwap:
                    self.previewEqA.bands[0].gain = Float(-18.0 * min(max((t - 0.35) / 0.50, 0.0), 1.0))
                    self.previewEqB.bands[0].gain = Float(-18.0 * (1.0 - min(max((t - 0.58) / 0.42, 0.0), 1.0)))
                case .none:
                    self.previewEqA.bands[0].gain = 0
                    self.previewEqB.bands[0].gain = 0
                }

                switch effectMode {
                case .lowPass:
                    self.previewEqA.bands[1].filterType = .lowPass
                    self.previewEqA.bands[1].bypass = false
                    self.previewEqA.bands[1].frequency = Float(20000.0 * pow(0.03, t))
                case .highPass:
                    self.previewEqA.bands[1].filterType = .highPass
                    self.previewEqA.bands[1].bypass = false
                    self.previewEqA.bands[1].frequency = Float(40.0 * pow(75.0, t))
                case .none:
                    self.previewEqA.bands[1].bypass = true
                }
            }
        }
        previewCurveTimer = timer
        timer.resume()
    }

    private func stopIsolatedPreviewNodesOnly() {
        previewCurveTimer?.cancel()
        previewCurveTimer = nil
        previewDeckA.stop()
        previewDeckB.stop()
        previewVarispeedA.rate = 1.0
        previewVarispeedA.bypass = true
        previewVarispeedB.rate = 1.0
        previewVarispeedB.bypass = true
        previewMixerA.outputVolume = 0.0
        previewMixerB.outputVolume = 0.0
        resetTransitionFxNodes()
    }

    func endIsolatedPreviewSession(restorePlayback: Bool) {
        stopIsolatedPreviewNodesOnly()
        guard isPreviewSessionActive else { return }
        isPreviewSessionActive = false
        if restorePlayback && previewSavedWasPlaying {
            if let stream = (activeDeck == .a ? streamA : streamB) {
                stream.pausedPtr.pointee = 0
            } else {
                (activeDeck == .a ? deckA : deckB).play()
            }
            if isCrossfading {
                if let inStream = (activeDeck == .a ? streamB : streamA) {
                    inStream.pausedPtr.pointee = 0
                } else {
                    (activeDeck == .a ? deckB : deckA).play()
                }
            }
            isPlaying = true
            startPositionTimer()
        } else if !previewSavedWasPlaying && engine.isRunning {
            engine.pause()
        }
        previewSavedWasPlaying = false
    }

    #if DEBUG
    struct QAAudioState: Sendable {
        let engineRunning: Bool
        let activeMixerVolume: Float
        let activeEqBypassed: Bool
        let activeEqLowPassHz: Float
        let isAutoMixMixing: Bool
    }

    var qaAudioState: QAAudioState {
        let mixer = activeDeck == .a ? mixerA : mixerB
        let eq = activeDeck == .a ? deckEqA : deckEqB
        let lpFreq = eq.bands.count > 1 ? eq.bands[1].frequency : 20_000
        let lpBypass = eq.bands.count > 1 ? eq.bands[1].bypass : true
        return QAAudioState(
            engineRunning: engine.isRunning,
            activeMixerVolume: mixer.outputVolume,
            activeEqBypassed: eq.bypass || lpBypass,
            activeEqLowPassHz: lpFreq,
            isAutoMixMixing: isCrossfading
        )
    }
    #endif
}
