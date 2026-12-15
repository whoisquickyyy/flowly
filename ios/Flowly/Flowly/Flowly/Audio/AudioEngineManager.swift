import Foundation
import AVFoundation
import AudioToolbox
import Observation
import os

@Observable
final class PlaybackProgress {
    var currentTimeSec: Double = 0
    var durationSec: Double = 0
}

@Observable
final class AudioVisualizerState {
    var bands: [CGFloat] = [0.12, 0.18, 0.24, 0.20, 0.14, 0.10]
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
            if formatId == kAudioFormatAppleLossless {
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
    private let deckEqA = AVAudioUnitEQ(numberOfBands: 2)
    private let deckEqB = AVAudioUnitEQ(numberOfBands: 2)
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
    private var fileA: AVAudioFile?
    private var fileB: AVAudioFile?
    private var startFrameA: AVAudioFramePosition = 0
    private var startFrameB: AVAudioFramePosition = 0

    private struct VisualizerTapSample: Sendable {
        var lastTimestamp: CFTimeInterval = 0
        var b0: Float = 0.08
        var b1: Float = 0.12
        var b2: Float = 0.15
        var b3: Float = 0.12
        var b4: Float = 0.09
        var b5: Float = 0.06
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
        (activeDeck == .a ? fileA : fileB) != nil
    }
    var activeDeckLabel: String { activeDeck == .a ? "Deck A" : "Deck B" }
    var hasInactiveDeckFile: Bool {
        (activeDeck == .a ? fileB : fileA) != nil
    }
    var activeAudioFormatSummary: String {
        guard let file = (activeDeck == .a ? fileA : fileB) else { return "Idle" }
        let sr = Int(file.processingFormat.sampleRate)
        let ch = file.processingFormat.channelCount
        return "\(sr) Hz • \(ch)ch"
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
    var onApproachingEnd: (() -> Void)?
    var crossfadeLeadSec: Double = 4.0
    var basePlaybackRate: Float = 1.0

    private var playbackGeneration = 0
    private var transitionGeneration = 0
    private var positionTimer: Timer?
    private var crossfadeTimer: Timer?
    private var approachingEndFired = false
    private var wasPlayingBeforeInterruption = false
    private var isRecoveringConfiguration = false

    enum Deck { case a, b }

    private var graphConfigured = false

    init() {
        observeAudioSessionNotifications()
        updateCurrentOutputDevice()
    }

    private func ensureGraphConfigured() {
        guard !graphConfigured else { return }
        graphConfigured = true
        setupGraph()
    }

    private func setupGraph() {
        [deckA, deckB, deckEqA, deckEqB, varispeedA, varispeedB, pitchA, pitchB, mixerA, mixerB, preamp, eq, reverb, limiter].forEach {
            engine.attach($0)
        }

        for deckEq in [deckEqA, deckEqB] {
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

        engine.connect(deckA, to: deckEqA, format: nil)
        engine.connect(deckEqA, to: varispeedA, format: nil)
        engine.connect(varispeedA, to: pitchA, format: nil)
        engine.connect(pitchA, to: mixerA, format: nil)
        engine.connect(deckB, to: deckEqB, format: nil)
        engine.connect(deckEqB, to: varispeedB, format: nil)
        engine.connect(varispeedB, to: pitchB, format: nil)
        engine.connect(pitchB, to: mixerB, format: nil)
        engine.connect(mixerA, to: preamp, format: nil)
        engine.connect(mixerB, to: preamp, format: nil)
        engine.connect(preamp, to: eq, format: nil)
        engine.connect(eq, to: reverb, format: nil)
        engine.connect(reverb, to: limiter, format: nil)
        engine.connect(limiter, to: engine.mainMixerNode, format: nil)

        mixerA.outputVolume = 1.0
        mixerB.outputVolume = 0.0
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
        effectMode: TransitionEffectMode = .none
    ) throws {
        ensureGraphConfigured()
        try? AVAudioSession.sharedInstance().setActive(true)
        if !engine.isRunning {
            try engine.start()
        }

        let file = try AVAudioFile(forReading: url)
        let sampleRate = file.processingFormat.sampleRate
        let totalFrames = file.length
        let startFrame = min(max(AVAudioFramePosition(startAtSec * sampleRate), 0), totalFrames)
        let remainingFrames = AVAudioFrameCount(max(totalFrames - startFrame, 0))

        durationSec = Double(totalFrames) / sampleRate
        activeAudioDetails = AudioStreamDetails.inspect(url: url, file: file, durationSec: durationSec)
        currentTimeSec = startAtSec
        approachingEndFired = false
        wasPlayingBeforeInterruption = false
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        isCrossfading = false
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
            // Ensure any prior outgoing deck from an interrupted crossfade is stopped & silenced
            outgoingNode.stop()
            outgoingMixer.outputVolume = 0.0
            outgoingEq.bands[0].gain = 0.0
            outgoingEq.bands[1].bypass = true
        }

        let node = activeDeck == .a ? deckA : deckB
        let deckEq = activeDeck == .a ? deckEqA : deckEqB
        let incomingPitch = activeDeck == .a ? pitchA : pitchB
        let mixer = activeDeck == .a ? mixerA : mixerB

        node.stop()
        playbackGeneration += 1
        let gen = playbackGeneration

        if activeDeck == .a {
            fileA = file
            startFrameA = startFrame
        } else {
            fileB = file
            startFrameB = startFrame
        }

        let effectiveEqMode: TransitionEqMode = bassSwap ? eqMode : .none
        mixer.outputVolume = shouldCrossfade ? 0.0 : normalizationGain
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

        guard remainingFrames > 0 else { return }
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
                      self.isPlaying else { return }
                self.isPlaying = false
                self.stopPositionTimer()
                self.onTrackFinished?()
            }
        }
        node.play()
        isPlaying = true
        startPositionTimer()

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
                    outFactor = cos(t * .pi / 2.0)
                    inFactor = sin(t * .pi / 2.0)
                }

                outgoingMixer.outputVolume = Float(outFactor) * initialOutVol
                mixer.outputVolume = Float(inFactor) * normalizationGain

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
                    outgoingEq.bands[1].frequency = Float(18000 - t * 17750)
                    deckEq.bands[1].frequency = Float(250 + t * 17750)
                case .highPass:
                    outgoingEq.bands[1].frequency = Float(40 + t * 4460)
                    deckEq.bands[1].frequency = Float(max(40, 4500 - t * 4460))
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

    func markApproachingTransitionStarted() {
        playbackGeneration += 1
        approachingEndFired = true
    }

    func stopForTrackSwitch() {
        playbackGeneration += 1
        transitionGeneration += 1
        wasPlayingBeforeInterruption = false
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        isCrossfading = false
        deckA.stop()
        deckB.stop()
        mixerA.outputVolume = 0.0
        mixerB.outputVolume = 0.0
        deckEqA.bands[0].gain = 0.0
        deckEqB.bands[0].gain = 0.0
        deckEqA.bands[1].bypass = true
        deckEqB.bands[1].bypass = true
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
    }

    func togglePlayPause() {
        let hasFile = (activeDeck == .a ? fileA != nil : fileB != nil)
        guard hasFile else { return }
        ensureGraphConfigured()
        let node = activeDeck == .a ? deckA : deckB
        if isPlaying {
            node.pause()
            isPlaying = false
            wasPlayingBeforeInterruption = false
            stopPositionTimer()
        } else {
            do {
                try AVAudioSession.sharedInstance().setActive(true)
                if !engine.isRunning {
                    try engine.start()
                }
                node.play()
                isPlaying = true
                wasPlayingBeforeInterruption = false
                startPositionTimer()
            } catch {
                isPlaying = false
            }
        }
    }

    func seek(to seconds: Double) {
        let file = activeDeck == .a ? fileA : fileB
        guard let file else { return }
        let sampleRate = file.processingFormat.sampleRate
        guard sampleRate > 0 else { return }
        let clamped = min(max(seconds, 0), durationSec)
        let frame = AVAudioFramePosition(clamped * sampleRate)
        let remaining = AVAudioFrameCount(max(file.length - frame, 0))

        // Cancel any active crossfade and silence the inactive deck so seek never leaves two tracks playing
        transitionGeneration += 1
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        isCrossfading = false
        let inactiveNode = activeDeck == .a ? deckB : deckA
        let inactiveMixer = activeDeck == .a ? mixerB : mixerA
        let inactiveEq = activeDeck == .a ? deckEqB : deckEqA
        inactiveNode.stop()
        inactiveMixer.outputVolume = 0.0
        inactiveEq.bands[0].gain = 0.0
        inactiveEq.bands[1].bypass = true

        let activeMixer = activeDeck == .a ? mixerA : mixerB
        let activeEq = activeDeck == .a ? deckEqA : deckEqB
        if activeMixer.outputVolume < 0.01 { activeMixer.outputVolume = 1.0 }
        activeEq.bands[0].gain = 0.0
        activeEq.bands[1].bypass = true

        let node = activeDeck == .a ? deckA : deckB
        let wasPlaying = isPlaying
        node.stop()
        playbackGeneration += 1
        let gen = playbackGeneration

        if activeDeck == .a { startFrameA = frame } else { startFrameB = frame }
        currentTimeSec = clamped
        if durationSec > crossfadeLeadSec + 8, (durationSec - clamped) > crossfadeLeadSec {
            approachingEndFired = false
        }

        if remaining > 0 {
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
                          self.isPlaying else { return }
                    self.isPlaying = false
                    self.stopPositionTimer()
                    self.onTrackFinished?()
                }
            }
            if wasPlaying {
                node.play()
                startPositionTimer()
            }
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

        if visualizerTapInstalled {
            let sample = visualizerTapLock.withLock { s -> VisualizerTapSample? in
                guard s.dirty else { return nil }
                s.dirty = false
                return s
            }
            if let s = sample {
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

        if isPlaying,
           crossfadeLeadSec > 0.3,
           !approachingEndFired,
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

                tapLock.withLock { state in
                    state.b0 = l0
                    state.b1 = l1
                    state.b2 = l2
                    state.b3 = l3
                    state.b4 = l4
                    state.b5 = l5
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
                        let node = self.activeDeck == .a ? self.deckA : self.deckB
                        node.pause()
                        self.isPlaying = false
                        self.stopPositionTimer()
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
                    let node = self.activeDeck == .a ? self.deckA : self.deckB
                    node.pause()
                    self.isPlaying = false
                    self.wasPlayingBeforeInterruption = false
                    self.stopPositionTimer()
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
        }
        seek(to: resumeSec)
        if shouldResume {
            let node = activeDeck == .a ? deckA : deckB
            node.play()
            isPlaying = true
            startPositionTimer()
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
}
