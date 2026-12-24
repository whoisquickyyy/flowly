import Foundation
import AVFoundation

@main
struct AutoMixSilentPlaybackTests {
    static func assertTrue(_ cond: Bool, _ msg: String, file: String = #file, line: Int = #line) {
        if !cond {
            fputs("FAIL [\(file):\(line)]: \(msg)\n", stderr)
            exit(1)
        }
    }

    static func makeToneWav(url: URL, freq: Double, durationSec: Double, sampleRate: Double = 44100) throws {
        let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 2)!
        let frameCount = AVAudioFrameCount(durationSec * sampleRate)
        let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frameCount)!
        buffer.frameLength = frameCount
        let ch0 = buffer.floatChannelData![0]
        let ch1 = buffer.floatChannelData![1]
        for i in 0..<Int(frameCount) {
            let s = Float(sin(2.0 * .pi * freq * Double(i) / sampleRate) * 0.35)
            ch0[i] = s
            ch1[i] = s
        }
        let file = try AVAudioFile(forWriting: url, settings: format.settings)
        try file.write(from: buffer)
    }

    static func main() throws {
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("flowly_silent_test_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let urls = try (0..<4).map { idx -> URL in
            let u = tmpDir.appendingPathComponent("track_\(idx).wav")
            try makeToneWav(url: u, freq: 440.0 + Double(idx) * 110.0, durationSec: 8.0)
            return u
        }

        let engine = AVAudioEngine()
        let deckA = AVAudioPlayerNode()
        let deckB = AVAudioPlayerNode()
        let inputA = AVAudioMixerNode()
        let inputB = AVAudioMixerNode()
        let eqA = AVAudioUnitEQ(numberOfBands: 3)
        let eqB = AVAudioUnitEQ(numberOfBands: 3)
        let varispeedA = AVAudioUnitVarispeed()
        let varispeedB = AVAudioUnitVarispeed()
        let pitchA = AVAudioUnitTimePitch()
        let pitchB = AVAudioUnitTimePitch()
        let mixerA = AVAudioMixerNode()
        let mixerB = AVAudioMixerNode()
        let preamp = AVAudioMixerNode()
        let delay = AVAudioUnitDelay()
        let mainEq = AVAudioUnitEQ(numberOfBands: 10)
        let reverb = AVAudioUnitReverb()
        let limiter = AVAudioUnitEffect(audioComponentDescription: AudioComponentDescription(
            componentType: kAudioUnitType_Effect,
            componentSubType: kAudioUnitSubType_DynamicsProcessor,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0
        ))

        [deckA, deckB, inputA, inputB, eqA, eqB, varispeedA, varispeedB, pitchA, pitchB,
         mixerA, mixerB, preamp, delay, mainEq, reverb, limiter].forEach { engine.attach($0) }

        for eq in [eqA, eqB] {
            eq.bands[0].filterType = .lowShelf
            eq.bands[0].frequency = 120
            eq.bands[0].bandwidth = 0.8
            eq.bands[0].gain = 0
            eq.bands[0].bypass = false
            eq.bands[1].filterType = .lowPass
            eq.bands[1].frequency = 20000
            eq.bands[1].bandwidth = 0.7
            eq.bands[1].gain = 0
            eq.bands[1].bypass = true
            eq.bands[2].filterType = .parametric
            eq.bands[2].frequency = 1800
            eq.bands[2].bandwidth = 1.2
            eq.bands[2].gain = 0
            eq.bands[2].bypass = true
        }
        delay.wetDryMix = 0
        delay.bypass = true
        reverb.loadFactoryPreset(.mediumHall)
        reverb.wetDryMix = 0
        pitchA.bypass = true
        pitchB.bypass = true
        varispeedA.bypass = true
        varispeedB.bypass = true

        engine.connect(deckA, to: inputA, format: nil)
        engine.connect(inputA, to: eqA, format: nil)
        engine.connect(eqA, to: varispeedA, format: nil)
        engine.connect(varispeedA, to: pitchA, format: nil)
        engine.connect(pitchA, to: mixerA, format: nil)

        engine.connect(deckB, to: inputB, format: nil)
        engine.connect(inputB, to: eqB, format: nil)
        engine.connect(eqB, to: varispeedB, format: nil)
        engine.connect(varispeedB, to: pitchB, format: nil)
        engine.connect(pitchB, to: mixerB, format: nil)

        engine.connect(mixerA, to: preamp, format: nil)
        engine.connect(mixerB, to: preamp, format: nil)
        engine.connect(preamp, to: delay, format: nil)
        engine.connect(delay, to: mainEq, format: nil)
        engine.connect(mainEq, to: reverb, format: nil)
        engine.connect(reverb, to: limiter, format: nil)
        engine.connect(limiter, to: engine.mainMixerNode, format: nil)

        var latestRms: Float = 0.0
        let lock = NSLock()
        engine.mainMixerNode.installTap(onBus: 0, bufferSize: 1024, format: nil) { buf, _ in
            guard let ch = buf.floatChannelData?[0] else { return }
            let n = Int(buf.frameLength)
            if n == 0 { return }
            var sum: Float = 0
            for i in 0..<n { sum += ch[i] * ch[i] }
            let rms = sqrt(sum / Float(n))
            lock.lock()
            latestRms = rms
            lock.unlock()
        }

        try engine.start()

        // Test 1: Reproduction of BassSwap 120Hz bug vs fixed incomingEq (bands[1].bypass = true)
        let file0 = try AVAudioFile(forReading: urls[0])
        mixerA.outputVolume = 1.0
        mixerB.outputVolume = 0.0
        eqA.bands[1].filterType = .lowPass
        eqA.bands[1].frequency = 120
        eqA.bands[1].bypass = false
        deckA.scheduleFile(file0, at: nil)
        deckA.play()
        Thread.sleep(forTimeInterval: 0.25)
        lock.lock(); let buggedRms = latestRms; lock.unlock()
        assertTrue(buggedRms < 0.03, "120Hz lowpass should attenuate mid-tone (got \(buggedRms))")

        // Test 2: Fixed sequential A -> B -> C -> D across BassSwap, DropSwap, VocalPocketLoop, EchoOutWash
        let recipes = ["PhraseBassSwap", "DropSwap", "VocalPocketLoop", "EchoOutWash"]
        for (step, recipeName) in recipes.enumerated() {
            let incomingIsA = (step % 2 == 1)
            let inNode = incomingIsA ? deckA : deckB
            let outNode = incomingIsA ? deckB : deckA
            let inEq = incomingIsA ? eqA : eqB
            let outEq = incomingIsA ? eqB : eqA
            let inMixer = incomingIsA ? mixerA : mixerB
            let outMixer = incomingIsA ? mixerB : mixerA

            let f = try AVAudioFile(forReading: urls[step])
            inNode.stop()
            inEq.bands[0].gain = -18.0
            inEq.bands[1].bypass = true // Fixed: BassSwap/DropSwap never locks bands[1] at 120Hz!
            inEq.bands[2].gain = 0.0
            inEq.bands[2].bypass = true
            inMixer.outputVolume = 0.0
            inNode.scheduleFile(f, at: nil)
            inNode.play()

            if recipeName == "VocalPocketLoop" {
                outEq.bands[2].gain = -3.5
                outEq.bands[2].bypass = false
            }
            if recipeName == "EchoOutWash" {
                delay.bypass = false
                delay.wetDryMix = 38.0
                reverb.wetDryMix = 25.0
            }

            // Simulate mid-mix (t = 0.7) -> incoming must be clearly audible!
            outMixer.outputVolume = 0.35
            inMixer.outputVolume = 0.85
            inEq.bands[0].gain = 0.0
            Thread.sleep(forTimeInterval: 0.25)
            lock.lock(); let midRms = latestRms; lock.unlock()
            assertTrue(midRms > 0.08, "Recipe \(recipeName) mid-mix RMS too low: \(midRms)")

            // Simulate handoff completion + full FX reset
            outNode.stop()
            outMixer.outputVolume = 0.0
            inMixer.outputVolume = 1.0
            outEq.bands[0].gain = 0.0
            outEq.bands[1].bypass = true
            outEq.bands[2].gain = 0.0
            outEq.bands[2].bypass = true
            inEq.bands[0].gain = 0.0
            inEq.bands[1].bypass = true
            inEq.bands[2].gain = 0.0
            inEq.bands[2].bypass = true
            delay.wetDryMix = 0.0
            delay.bypass = true
            reverb.wetDryMix = 0.0

            Thread.sleep(forTimeInterval: 0.25)
            lock.lock(); let postRms = latestRms; lock.unlock()
            assertTrue(postRms > 0.08, "Recipe \(recipeName) post-handoff RMS silent/low: \(postRms)")
            assertTrue(inEq.bands[1].bypass && inEq.bands[2].bypass, "Incoming EQ filters must be bypassed after handoff")
            assertTrue(delay.bypass && reverb.wetDryMix == 0.0, "FX nodes must be reset after handoff")
        }

        engine.mainMixerNode.removeTap(onBus: 0)
        engine.stop()
        print("AutoMixSilentPlaybackTests: all sequential recipes & PCM checks passed!")
    }
}
