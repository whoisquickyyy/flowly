import Foundation
import AVFoundation
import AudioToolbox
import Observation

@Observable
final class PlaybackProgress {
    var currentTimeSec: Double = 0
    var durationSec: Double = 0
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

    let progress = PlaybackProgress()
    private(set) var isPlaying = false
    private(set) var isCrossfading = false
    var hasLoadedAudio: Bool {
        (activeDeck == .a ? fileA : fileB) != nil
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
    private var positionTimer: Timer?
    private var crossfadeTimer: Timer?
    private var approachingEndFired = false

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
        [deckA, deckB, deckEqA, deckEqB, pitchA, pitchB, mixerA, mixerB, preamp, eq, reverb, limiter].forEach {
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

        reverb.loadFactoryPreset(.mediumHall)
        reverb.wetDryMix = 0

        engine.connect(deckA, to: deckEqA, format: nil)
        engine.connect(deckEqA, to: pitchA, format: nil)
        engine.connect(pitchA, to: mixerA, format: nil)
        engine.connect(deckB, to: deckEqB, format: nil)
        engine.connect(deckEqB, to: pitchB, format: nil)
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
        if !engine.isRunning {
            try engine.start()
        }

        let file = try AVAudioFile(forReading: url)
        let sampleRate = file.processingFormat.sampleRate
        let totalFrames = file.length
        let startFrame = min(max(AVAudioFramePosition(startAtSec * sampleRate), 0), totalFrames)
        let remainingFrames = AVAudioFrameCount(max(totalFrames - startFrame, 0))

        durationSec = Double(totalFrames) / sampleRate
        currentTimeSec = startAtSec
        approachingEndFired = false
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        isCrossfading = false

        let shouldCrossfade = crossfadeSec > 0.3 && isPlaying
        let outgoingDeck = activeDeck
        let outgoingNode = outgoingDeck == .a ? deckA : deckB
        let outgoingEq = outgoingDeck == .a ? deckEqA : deckEqB
        let outgoingPitch = outgoingDeck == .a ? pitchA : pitchB
        let outgoingMixer = outgoingDeck == .a ? mixerA : mixerB

        if shouldCrossfade {
            activeDeck = (outgoingDeck == .a) ? .b : .a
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
        incomingPitch.rate = shouldCrossfade ? min(max(tempoMatchRate * basePlaybackRate, 0.72), 1.32) : basePlaybackRate
        if !shouldCrossfade {
            outgoingPitch.rate = basePlaybackRate
        }

        guard remainingFrames > 0 else { return }
        node.scheduleSegment(file, startingFrame: startFrame, frameCount: remainingFrames, at: nil) { [weak self] in
            Task { @MainActor [weak self] in
                guard let self, self.playbackGeneration == gen, self.isPlaying else { return }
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
            let startRate = incomingPitch.rate
            let targetOutRate = min(max(outgoingRampRate, 0.85), 1.18)
            crossfadeTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 30.0, repeats: true) { [weak self] timer in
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

                // Per-deck beatmatch: hold locked tempo during first 55% of overlap, then smoothly glide to native 1.0
                if abs(startRate - 1.0) > 0.004 {
                    let glide = max((t - 0.55) / 0.45, 0.0)
                    incomingPitch.rate = startRate + Float(glide) * (1.0 - startRate)
                }
                if abs(targetOutRate - 1.0) > 0.004 {
                    outgoingPitch.rate = 1.0 + Float(min(t * 1.4, 1.0)) * (targetOutRate - 1.0)
                }

                if t >= 1.0 {
                    timer.invalidate()
                    outgoingNode.stop()
                    outgoingMixer.outputVolume = 0.0
                    outgoingPitch.rate = 1.0
                    incomingPitch.rate = 1.0
                    outgoingEq.bands[0].gain = 0.0
                    deckEq.bands[0].gain = 0.0
                    outgoingEq.bands[1].bypass = true
                    deckEq.bands[1].bypass = true
                    Task { @MainActor [weak self] in
                        self?.isCrossfading = false
                        self?.crossfadeTimer = nil
                    }
                }
            }
        }
    }

    func markApproachingTransitionStarted() {
        playbackGeneration += 1
        approachingEndFired = true
    }

    func stopForTrackSwitch() {
        playbackGeneration += 1
        crossfadeTimer?.invalidate()
        crossfadeTimer = nil
        isCrossfading = false
        deckA.stop()
        deckB.stop()
        deckEqA.bands[0].gain = 0.0
        deckEqB.bands[0].gain = 0.0
        deckEqA.bands[1].bypass = true
        deckEqB.bands[1].bypass = true
        pitchA.rate = basePlaybackRate
        pitchB.rate = basePlaybackRate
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
            stopPositionTimer()
        } else {
            if !engine.isRunning {
                try? engine.start()
            }
            node.play()
            isPlaying = true
            startPositionTimer()
        }
    }

    func seek(to seconds: Double) {
        let file = activeDeck == .a ? fileA : fileB
        guard let file else { return }
        let sampleRate = file.processingFormat.sampleRate
        let clamped = min(max(seconds, 0), durationSec)
        let frame = AVAudioFramePosition(clamped * sampleRate)
        let remaining = AVAudioFrameCount(max(file.length - frame, 0))

        let node = activeDeck == .a ? deckA : deckB
        let wasPlaying = isPlaying
        node.stop()
        playbackGeneration += 1
        let gen = playbackGeneration

        if activeDeck == .a { startFrameA = frame } else { startFrameB = frame }
        currentTimeSec = clamped

        if remaining > 0 {
            node.scheduleSegment(file, startingFrame: frame, frameCount: remaining, at: nil) { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self, self.playbackGeneration == gen, self.isPlaying else { return }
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
        positionTimer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.updatePlaybackPosition()
            }
        }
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
        if !isCrossfading {
            pitchA.rate = basePlaybackRate
            pitchB.rate = basePlaybackRate
        }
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
              let playerTime = node.playerTime(forNodeTime: nodeTime) else {
            return currentTimeSec
        }
        let sampleRate = file.processingFormat.sampleRate
        let currentFrame = startFrame + playerTime.sampleTime
        return min(max(Double(currentFrame) / sampleRate, 0), durationSec)
    }

    func updatePlaybackPosition() {
        let node = activeDeck == .a ? deckA : deckB
        let file = activeDeck == .a ? fileA : fileB
        let startFrame = activeDeck == .a ? startFrameA : startFrameB

        guard let file,
              let nodeTime = node.lastRenderTime,
              let playerTime = node.playerTime(forNodeTime: nodeTime) else {
            return
        }
        let sampleRate = file.processingFormat.sampleRate
        let currentFrame = startFrame + playerTime.sampleTime
        currentTimeSec = min(max(Double(currentFrame) / sampleRate, 0), durationSec)

        if isPlaying,
           crossfadeLeadSec > 0.3,
           !approachingEndFired,
           durationSec > crossfadeLeadSec + 8,
           (durationSec - currentTimeSec) <= crossfadeLeadSec {
            approachingEndFired = true
            onApproachingEnd?()
        }
    }

    private func observeAudioSessionNotifications() {
        NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            guard let self,
                  let info = notification.userInfo,
                  let typeVal = info[AVAudioSessionInterruptionTypeKey] as? UInt,
                  let type = AVAudioSession.InterruptionType(rawValue: typeVal) else { return }

            if type == .began, self.isPlaying {
                self.togglePlayPause()
            } else if type == .ended,
                      let optsVal = info[AVAudioSessionInterruptionOptionKey] as? UInt,
                      AVAudioSession.InterruptionOptions(rawValue: optsVal).contains(.shouldResume),
                      !self.isPlaying {
                self.togglePlayPause()
            }
        }

        NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.updateCurrentOutputDevice()
        }
    }

    private func updateCurrentOutputDevice() {
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        currentOutputDeviceName = outputs.first?.portName ?? "iPhone"
    }
}
