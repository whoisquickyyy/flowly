import { getActiveAutoEq } from './autoeq';
import type { AudioEffectsConfig, CrossfadeCurve, MixPreset } from './types';

const EQ_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

class AudioEngine {
  private ctx: AudioContext | null = null;
  private elA: HTMLAudioElement | null = null;
  private elB: HTMLAudioElement | null = null;
  private sourceA: MediaElementAudioSourceNode | null = null;
  private sourceB: MediaElementAudioSourceNode | null = null;
  private deckGainA: GainNode | null = null;
  private deckGainB: GainNode | null = null;
  private normGainA: GainNode | null = null;
  private normGainB: GainNode | null = null;
  private deckFilterA: BiquadFilterNode | null = null;
  private deckFilterB: BiquadFilterNode | null = null;
  private preampGain: GainNode | null = null;
  private filters: BiquadFilterNode[] = [];
  private bassFilter: BiquadFilterNode | null = null;
  private compressor: DynamicsCompressorNode | null = null;
  private limiter: DynamicsCompressorNode | null = null;
  private dryGain: GainNode | null = null;
  private wetGain: GainNode | null = null;
  private pan8dDepth: GainNode | null = null;
  private vibeReverbGain: GainNode | null = null;
  private delayL: DelayNode | null = null;
  private delayR: DelayNode | null = null;
  private analyser: AnalyserNode | null = null;
  private freqBuf: Uint8Array<ArrayBuffer> | null = null;
  private normEnabled = false;
  private deckNormTrackKey: Record<'A' | 'B', string | null> = { A: null, B: null };
  private deckNormGainLinear: Record<'A' | 'B', number> = { A: 1.0, B: 1.0 };
  private playbackSpeed = 1.0;

  getPlaybackSpeed(): number {
    return this.playbackSpeed;
  }
  private pitchAuto = true;
  private pitchSemitones = 0;
  private vibeReverbAmount = 0;
  private initialized = false;
  private pendingSinkId = 'default';
  private beatmatchRaf = new WeakMap<HTMLAudioElement, number>();
  private extraAttached = new WeakSet<HTMLAudioElement>();
  private extraEls = new Set<HTMLAudioElement>();
  private lastEffects: AudioEffectsConfig | null = null;
  private transitionSeq = 0;
  private transitionDiag: Array<{
    transitionId: number;
    kind: 'crossfade' | 'manual-handoff' | 'restore';
    targetDeck: 'A' | 'B';
    preset: string;
    ctxTime: number;
    startTime: number;
    delaySec: number;
    durationSec: number;
    inFilterType: BiquadFilterType;
    inFreqStart: number;
    outFilterType: BiquadFilterType;
    outFreqStart: number;
    inGainStart: number;
    outGainStart: number;
    resetAt: number;
  }> = [];

  getTransitionDiagnostics() {
    return this.transitionDiag.slice();
  }

  private recordTransitionDiag(entry: (typeof this.transitionDiag)[number]) {
    this.transitionDiag.push(entry);
    if (this.transitionDiag.length > 25) {
      this.transitionDiag.shift();
    }
    if (typeof window !== 'undefined') {
      (window as unknown as Record<string, unknown>).__flowlyDspTransitions = this.transitionDiag.slice();
    }
  }

  private cancelDeckAutomation(gain: AudioParam, filter: BiquadFilterNode, now: number) {
    try {
      gain.cancelAndHoldAtTime?.(now);
    } catch {
      // ignore if unsupported
    }
    gain.cancelScheduledValues(0);
    filter.frequency.cancelScheduledValues(0);
    filter.Q.cancelScheduledValues(0);
    filter.gain.cancelScheduledValues(0);
  }

  private resetFilterToAllpass(filter: BiquadFilterNode, now: number) {
    filter.type = 'allpass';
    filter.Q.setValueAtTime(0.707, now);
    filter.frequency.setValueAtTime(18000, now);
    filter.gain.setValueAtTime(0, now);
  }

  hasActiveExtraAudio(): boolean {
    for (const el of this.extraEls) {
      if (!el.isConnected) {
        this.extraEls.delete(el);
        continue;
      }
      if (!el.paused && !el.ended && el.readyState >= 2) {
        return true;
      }
    }
    return false;
  }

  /** Подключает дополнительный <audio> (например, превью Wrapped / Сниппеты) к общему тракту EQ и эффектов */
  attachExtraAudio(el: HTMLAudioElement | undefined | null) {
    if (!el || !this.initialized || !this.ctx || !this.preampGain) return;
    this.extraEls.add(el);
    if (this.extraAttached.has(el)) {
      if (this.ctx.state === 'suspended') void this.ctx.resume().catch(() => {});
      return;
    }
    try {
      const src = this.ctx.createMediaElementSource(el);
      const trim = this.ctx.createGain();
      trim.gain.value = this.normEnabled ? 0.5 : 0.85;
      src.connect(trim);
      trim.connect(this.preampGain);
      this.extraAttached.add(el);
      if (this.ctx.state === 'suspended') void this.ctx.resume().catch(() => {});
    } catch {
      // Fallback: элемент играет напрямую, если уже был привязан к другому контексту
    }
  }

  private setPreservesPitch(el: HTMLAudioElement, enabled: boolean) {
    const anyEl = el as HTMLAudioElement & {
      preservesPitch?: boolean;
      webkitPreservesPitch?: boolean;
      mozPreservesPitch?: boolean;
    };
    if ('preservesPitch' in anyEl) anyEl.preservesPitch = enabled;
    if ('webkitPreservesPitch' in anyEl) anyEl.webkitPreservesPitch = enabled;
    if ('mozPreservesPitch' in anyEl) anyEl.mozPreservesPitch = enabled;
  }

  cancelBeatmatch(el: HTMLAudioElement | undefined | null) {
    if (!el) return;
    const raf = this.beatmatchRaf.get(el);
    if (raf !== undefined) {
      cancelAnimationFrame(raf);
      this.beatmatchRaf.delete(el);
    }
    this.setPreservesPitch(el, this.pitchAuto);
    const targetRate = this.computeEffectiveRate();
    if (Math.abs(el.playbackRate - targetRate) > 0.001) {
      el.playbackRate = targetRate;
    }
  }

  private computeEffectiveRate(): number {
    const base = Math.max(0.5, Math.min(2.0, this.playbackSpeed));
    if (this.pitchAuto || this.pitchSemitones === 0) return base;
    const pitchFactor = Math.pow(2, this.pitchSemitones / 12);
    return Math.max(0.5, Math.min(2.0, base * pitchFactor));
  }

  private applySpeedPitchToElements() {
    const rate = this.computeEffectiveRate();
    for (const el of [this.elA, this.elB]) {
      if (!el) continue;
      this.setPreservesPitch(el, this.pitchAuto);
      if (Math.abs(el.playbackRate - rate) > 0.001) {
        el.playbackRate = rate;
      }
    }
  }

  setPlaybackSpeedAndPitch(speed: number, pitchAuto: boolean, pitchSemitones: number) {
    this.playbackSpeed = Math.max(0.5, Math.min(2.0, speed));
    this.pitchAuto = pitchAuto;
    this.pitchSemitones = Math.max(-12, Math.min(12, pitchSemitones));
    this.applySpeedPitchToElements();
  }

  /**
   * Nightcore / Slowed+Reverb трансформация:
   * - preservesPitch = false связывает скорость и тон как на виниле/плёнке
   * - reverbAmount (0..0.6) подмешивает мягкий стерео-реверб
   */
  setVibeTransform(rate: number, preservesPitch: boolean, reverbAmount: number) {
    this.playbackSpeed = Math.max(0.5, Math.min(1.8, rate));
    this.pitchAuto = preservesPitch;
    this.pitchSemitones = 0;
    this.vibeReverbAmount = Math.max(0, Math.min(0.8, reverbAmount));
    this.applySpeedPitchToElements();
    if (this.vibeReverbGain && this.ctx) {
      this.vibeReverbGain.gain.setTargetAtTime(this.vibeReverbAmount, this.ctx.currentTime, 0.05);
    }
  }

  /**
   * Time-Stretch Beatmatching:
   * Подстраивает темп входящего трека (playbackRate с сохранением тональности)
   * под BPM уходящего трека и плавно возвращает к 1.0 после перехода.
   */
  beatmatchTransition(
    incomingEl: HTMLAudioElement,
    outgoingBpm: number,
    incomingBpm: number,
    crossfadeSec: number
  ) {
    this.cancelBeatmatch(incomingEl);
    if (!outgoingBpm || !incomingBpm || crossfadeSec <= 0.2) return;

    const candidates = [
      outgoingBpm / incomingBpm,
      outgoingBpm / (incomingBpm * 2),
      (outgoingBpm * 2) / incomingBpm,
    ];
    let bestRatio = 1;
    let bestDiff = Infinity;
    for (const r of candidates) {
      const d = Math.abs(1 - r);
      if (d < bestDiff) {
        bestDiff = d;
        bestRatio = r;
      }
    }

    // Применяем таймстретч только в музыкальном диапазоне ±12%, чтобы не портить звук
    if (bestRatio < 0.88 || bestRatio > 1.12 || Math.abs(bestRatio - 1) < 0.008) {
      return;
    }

    this.setPreservesPitch(incomingEl, true);
    incomingEl.playbackRate = bestRatio;

    const holdMs = Math.max(800, crossfadeSec * 600);
    const glideMs = Math.max(1800, crossfadeSec * 700 + 1800);
    const startMs = performance.now();

    const step = (now: number) => {
      const elapsed = now - startMs;
      if (elapsed <= holdMs) {
        incomingEl.playbackRate = bestRatio;
      } else {
        const t = Math.min(1, (elapsed - holdMs) / glideMs);
        // Плавная S-кривая возврата к 1.0
        const eased = t * t * (3 - 2 * t);
        incomingEl.playbackRate = bestRatio + (1 - bestRatio) * eased;
        if (t >= 1) {
          incomingEl.playbackRate = 1;
          this.beatmatchRaf.delete(incomingEl);
          return;
        }
      }
      this.beatmatchRaf.set(incomingEl, requestAnimationFrame(step));
    };

    this.beatmatchRaf.set(incomingEl, requestAnimationFrame(step));
  }

  initDecks(elA: HTMLAudioElement, elB: HTMLAudioElement) {
    this.elA = elA;
    this.elB = elB;
    this.applySpeedPitchToElements();
    if (this.initialized && this.ctx) return;

    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;

    try {
      this.ctx = new AudioCtx();
      if (this.pendingSinkId && this.pendingSinkId !== 'default' && 'setSinkId' in this.ctx) {
        const ctxWithSink = this.ctx as AudioContext & { setSinkId?: (id: string) => Promise<void> };
        void ctxWithSink.setSinkId?.(this.pendingSinkId).catch(() => {});
      }
      if (!elA.crossOrigin) elA.crossOrigin = 'anonymous';
      if (!elB.crossOrigin) elB.crossOrigin = 'anonymous';
      this.sourceA = this.ctx.createMediaElementSource(elA);
      this.sourceB = this.ctx.createMediaElementSource(elB);
      this.normGainA = this.ctx.createGain();
      this.normGainB = this.ctx.createGain();
      this.normGainA.gain.value = this.normEnabled ? this.deckNormGainLinear.A : 1.0;
      this.normGainB.gain.value = this.normEnabled ? this.deckNormGainLinear.B : 1.0;

      this.deckGainA = this.ctx.createGain();
      this.deckGainB = this.ctx.createGain();
      this.deckGainA.gain.value = 1;
      this.deckGainB.gain.value = 0;

      this.deckFilterA = this.ctx.createBiquadFilter();
      this.deckFilterB = this.ctx.createBiquadFilter();
      this.deckFilterA.type = 'allpass';
      this.deckFilterB.type = 'allpass';

      const mixBus = this.ctx.createGain();
      mixBus.gain.value = 1;
      this.sourceA.connect(this.normGainA);
      this.normGainA.connect(this.deckFilterA);
      this.deckFilterA.connect(this.deckGainA);
      this.sourceB.connect(this.normGainB);
      this.normGainB.connect(this.deckFilterB);
      this.deckFilterB.connect(this.deckGainB);
      this.deckGainA.connect(mixBus);
      this.deckGainB.connect(mixBus);

      this.initialized = true;

      // Preamp (-24..+6 dB) before EQ filters
      this.preampGain = this.ctx.createGain();
      this.preampGain.gain.value = 1.0;

      // 10-band EQ
      this.filters = EQ_FREQS.map((freq, idx) => {
        const f = this.ctx!.createBiquadFilter();
        f.frequency.value = freq;
        if (idx === 0) {
          f.type = 'lowshelf';
        } else if (idx === EQ_FREQS.length - 1) {
          f.type = 'highshelf';
        } else {
          f.type = 'peaking';
          f.Q.value = 1.4;
        }
        f.gain.value = 0;
        return f;
      });

      // Dedicated Bass Boost (75 Hz lowshelf)
      this.bassFilter = this.ctx.createBiquadFilter();
      this.bassFilter.type = 'lowshelf';
      this.bassFilter.frequency.value = 75;
      this.bassFilter.gain.value = 0;

      // Bypass compressor (zero intra-track compression)
      this.compressor = this.ctx.createDynamicsCompressor();
      this.compressor.threshold.value = 0;
      this.compressor.knee.value = 0;
      this.compressor.ratio.value = 1;
      this.compressor.attack.value = 0.004;
      this.compressor.release.value = 0.22;

      // Spatial 3D stage (True Mid-Side stereo widening + Binaural early-reflection room)
      this.dryGain = this.ctx.createGain();
      this.dryGain.gain.value = 1.0;

      this.wetGain = this.ctx.createGain();
      this.wetGain.gain.value = 0.0;

      const splitter = this.ctx.createChannelSplitter(2);
      const merger = this.ctx.createChannelMerger(2);

      // Mid = 0.5*L + 0.5*R
      const midL = this.ctx.createGain();
      const midR = this.ctx.createGain();
      midL.gain.value = 0.5;
      midR.gain.value = 0.5;
      const midOut = this.ctx.createGain();
      midOut.gain.value = 0.85;

      // Side = 0.5*L - 0.5*R -> Air shelf -> Boost 1.9x
      const sideL = this.ctx.createGain();
      const sideR = this.ctx.createGain();
      sideL.gain.value = 0.5;
      sideR.gain.value = -0.5;
      const sideAir = this.ctx.createBiquadFilter();
      sideAir.type = 'highshelf';
      sideAir.frequency.value = 5500;
      sideAir.gain.value = 4.0;
      const sideBoost = this.ctx.createGain();
      sideBoost.gain.value = 1.9;
      const sideInvert = this.ctx.createGain();
      sideInvert.gain.value = -1.0;

      // Short decorrelated binaural room impulse (75ms)
      const roomConv = this.ctx.createConvolver();
      const sr = this.ctx.sampleRate;
      const irLen = Math.max(1, Math.floor(sr * 0.075));
      const irBuf = this.ctx.createBuffer(2, irLen, sr);
      const preDelay = Math.floor(sr * 0.004);
      for (let ch = 0; ch < 2; ch++) {
        const chData = irBuf.getChannelData(ch);
        for (let i = preDelay; i < irLen; i++) {
          const t = (i - preDelay) / (irLen - preDelay);
          const env = Math.pow(1 - t, 2.5);
          chData[i] = (Math.random() * 2 - 1) * env * 0.35;
        }
      }
      roomConv.buffer = irBuf;
      const roomFilter = this.ctx.createBiquadFilter();
      roomFilter.type = 'lowpass';
      roomFilter.frequency.value = 5200;
      const roomGain = this.ctx.createGain();
      roomGain.gain.value = 0.28;

      // Output Protective Limiter (anti-clipping for +6..+12 dB loudness boost)
      this.limiter = this.ctx.createDynamicsCompressor();
      this.limiter.threshold.value = -1.0;
      this.limiter.knee.value = 0.0;
      this.limiter.ratio.value = 20.0;
      this.limiter.attack.value = 0.001;
      this.limiter.release.value = 0.05;

      // Analyser for live FFT
      this.analyser = this.ctx.createAnalyser();
      this.analyser.fftSize = 128;
      this.analyser.smoothingTimeConstant = 0.78;
      this.freqBuf = new Uint8Array(new ArrayBuffer(this.analyser.frequencyBinCount));

      // Chain: mixBus -> preampGain -> filters[0..9] -> bassFilter -> compressor
      let node: AudioNode = this.preampGain;
      mixBus.connect(this.preampGain);
      for (const f of this.filters) {
        node.connect(f);
        node = f;
      }
      node.connect(this.bassFilter);
      this.bassFilter.connect(this.compressor);

      // Dry path (transparent bypass when Spatial is OFF)
      this.compressor.connect(this.dryGain);
      this.dryGain.connect(this.limiter);

      // Wet spatial path (M/S widener + binaural early reflections)
      this.compressor.connect(splitter);
      splitter.connect(midL, 0);
      splitter.connect(midR, 1);
      midL.connect(midOut);
      midR.connect(midOut);

      splitter.connect(sideL, 0);
      splitter.connect(sideR, 1);
      sideL.connect(sideAir);
      sideR.connect(sideAir);
      sideAir.connect(sideBoost);

      // L = Mid + Side, R = Mid - Side
      midOut.connect(merger, 0, 0);
      sideBoost.connect(merger, 0, 0);
      midOut.connect(merger, 0, 1);
      sideBoost.connect(sideInvert);
      sideInvert.connect(merger, 0, 1);

      // 8D auto-panning LFO (~8.3 сек на полный круг по ушам)
      const pan8d = this.ctx.createStereoPanner();
      const lfo8d = this.ctx.createOscillator();
      lfo8d.type = 'sine';
      lfo8d.frequency.value = 0.12;
      this.pan8dDepth = this.ctx.createGain();
      this.pan8dDepth.gain.value = 0.0;
      lfo8d.connect(this.pan8dDepth);
      this.pan8dDepth.connect(pan8d.pan);
      lfo8d.start();

      merger.connect(pan8d);
      pan8d.connect(this.wetGain);
      this.compressor.connect(roomConv);
      roomConv.connect(roomFilter);
      roomFilter.connect(roomGain);
      roomGain.connect(this.wetGain);

      this.wetGain.connect(this.limiter);

      // Slowed+Reverb convolver bus (мягкий длинный хвост для Slowed)
      const vibeConv = this.ctx.createConvolver();
      const vibeIrLen = Math.floor(this.ctx.sampleRate * 1.9);
      const vibePre = Math.floor(this.ctx.sampleRate * 0.018);
      const vibeIr = this.ctx.createBuffer(2, vibeIrLen, this.ctx.sampleRate);
      for (let ch = 0; ch < 2; ch++) {
        const d = vibeIr.getChannelData(ch);
        for (let i = vibePre; i < vibeIrLen; i++) {
          const t = (i - vibePre) / (vibeIrLen - vibePre);
          d[i] = (Math.random() * 2 - 1) * Math.pow(1 - t, 2.7) * 0.42;
        }
      }
      vibeConv.buffer = vibeIr;
      const vibeLp = this.ctx.createBiquadFilter();
      vibeLp.type = 'lowpass';
      vibeLp.frequency.value = 3800;
      this.vibeReverbGain = this.ctx.createGain();
      this.vibeReverbGain.gain.value = this.vibeReverbAmount;

      this.compressor.connect(vibeConv);
      vibeConv.connect(vibeLp);
      vibeLp.connect(this.vibeReverbGain);
      this.vibeReverbGain.connect(this.limiter);

      this.limiter.connect(this.analyser);
      this.analyser.connect(this.ctx.destination);
      this.ctx.addEventListener('statechange', () => {
        if (this.ctx?.state === 'running' && this.lastEffects) {
          this.applyEffects(this.lastEffects);
        }
      });
      if (this.lastEffects) {
        this.applyEffects(this.lastEffects);
      }
    } catch (e) {
      console.warn('Web Audio API init failed:', e);
    }
  }

  private clampNormLinear(gainLinear: number): number {
    if (!Number.isFinite(gainLinear) || gainLinear <= 0) return 1.0;
    return Math.max(0.125, Math.min(4.0, gainLinear));
  }

  /**
   * Устанавливает трек и начальный EBU R128 гейн для конкретной деки ('A' или 'B'),
   * не затрагивая другую деку во время кроссфейда.
   */
  setDeckNormalization(deck: 'A' | 'B', trackKey: string | null, initialGainLinear?: number | null) {
    const clamped =
      typeof initialGainLinear === 'number' && Number.isFinite(initialGainLinear)
        ? this.clampNormLinear(initialGainLinear)
        : 1.0;
    if (this.deckNormTrackKey[deck] === trackKey && initialGainLinear === undefined) return;
    this.deckNormTrackKey[deck] = trackKey;
    this.deckNormGainLinear[deck] = clamped;

    const gainNode = deck === 'A' ? this.normGainA : this.normGainB;
    if (!this.ctx || !gainNode) return;
    const now = this.ctx.currentTime;
    const target = this.normEnabled ? clamped : 1.0;
    gainNode.gain.cancelScheduledValues(now);
    gainNode.gain.setValueAtTime(target, now);
  }

  /**
   * Применяет вычисленный EBU R128 гейн для указанной деки.
   * При асинхронном приходе после старта делает плавный 150 мс linearRampToValueAtTime.
   */
  applyDeckNormalizationGain(
    deck: 'A' | 'B',
    trackKey: string,
    gainLinear: number,
    immediate = false
  ) {
    if (this.deckNormTrackKey[deck] !== trackKey) return;
    const clamped = this.clampNormLinear(gainLinear);
    this.deckNormGainLinear[deck] = clamped;

    const gainNode = deck === 'A' ? this.normGainA : this.normGainB;
    if (!this.ctx || !gainNode || !this.normEnabled) return;
    const now = this.ctx.currentTime;
    gainNode.gain.cancelScheduledValues(now);
    if (immediate) {
      gainNode.gain.setValueAtTime(clamped, now);
    } else {
      gainNode.gain.setValueAtTime(gainNode.gain.value, now);
      gainNode.gain.linearRampToValueAtTime(clamped, now + 0.15);
    }
  }

  /**
   * Применяет вычисленный EBU R128 гейн ко всем декам, на которых сейчас загружен trackKey.
   */
  applyNormalizationGain(trackKey: string, gainLinear: number, immediate = false) {
    if (this.deckNormTrackKey.A === trackKey) {
      this.applyDeckNormalizationGain('A', trackKey, gainLinear, immediate);
    }
    if (this.deckNormTrackKey.B === trackKey) {
      this.applyDeckNormalizationGain('B', trackKey, gainLinear, immediate);
    }
  }

  getClockTime(): number {
    return this.ctx ? this.ctx.currentTime : performance.now() / 1000;
  }

  crossfadeTo(
    target: 'A' | 'B',
    durationSec: number,
    preset: MixPreset = 'fade',
    curve: CrossfadeCurve = 'equal-power',
    delaySec = 0
  ) {
    if (!this.ctx || !this.deckGainA || !this.deckGainB || !this.deckFilterA || !this.deckFilterB) return;
    const now = this.ctx.currentTime;
    // Старт автоматизации: now или отложенный старт (бит-снап перехода)
    const start = now + delaySec;
    const transitionId = ++this.transitionSeq;
    const inGain = target === 'A' ? this.deckGainA.gain : this.deckGainB.gain;
    const outGain = target === 'A' ? this.deckGainB.gain : this.deckGainA.gain;
    const inFilter = target === 'A' ? this.deckFilterA : this.deckFilterB;
    const outFilter = target === 'A' ? this.deckFilterB : this.deckFilterA;

    this.cancelDeckAutomation(inGain, inFilter, now);
    this.cancelDeckAutomation(outGain, outFilter, now);
    // Сбрасываем фильтры на 18 кГц в точке now, чтобы при delaySec > 0
    // уходящая дека не оставалась со старым срезом (эффект «под водой»).
    this.resetFilterToAllpass(inFilter, now);
    this.resetFilterToAllpass(outFilter, now);

    if (durationSec <= 0.1) {
      inGain.setValueAtTime(1, now);
      outGain.setValueAtTime(0, now);
      this.recordTransitionDiag({
        transitionId,
        kind: 'crossfade',
        targetDeck: target,
        preset,
        ctxTime: now,
        startTime: now,
        delaySec: 0,
        durationSec: 0,
        inFilterType: inFilter.type,
        inFreqStart: 18000,
        outFilterType: outFilter.type,
        outFreqStart: 18000,
        inGainStart: 1,
        outGainStart: 0,
        resetAt: now,
      });
      return;
    }

    const steps = 32;
    const inCurve = new Float32Array(steps);
    const outCurve = new Float32Array(steps);
    for (let i = 0; i < steps; i++) {
      const t = i / (steps - 1);
      if (curve === 'linear') {
        inCurve[i] = t;
        outCurve[i] = 1 - t;
      } else if (curve === 's-curve') {
        const s = t * t * (3 - 2 * t);
        inCurve[i] = Math.pow(Math.sin(s * Math.PI * 0.5), 1.15);
        outCurve[i] = Math.pow(Math.cos(s * Math.PI * 0.5), 1.15);
      } else {
        inCurve[i] = Math.pow(Math.sin(t * Math.PI * 0.5), 1.15);
        outCurve[i] = Math.pow(Math.cos(t * Math.PI * 0.5), 1.15);
      }
    }
    try {
      if (delaySec > 0) {
        inGain.setValueAtTime(0, now);
        outGain.setValueAtTime(1, now);
      }
      inGain.setValueCurveAtTime(inCurve, start, durationSec);
      outGain.setValueCurveAtTime(outCurve, start, durationSec);
    } catch {
      inGain.cancelScheduledValues(0);
      outGain.cancelScheduledValues(0);
      inGain.setValueAtTime(0.001, now);
      inGain.linearRampToValueAtTime(1, now + durationSec);
      outGain.setValueAtTime(1, now);
      outGain.linearRampToValueAtTime(0, now + durationSec);
    }

    let inFreqStart = 18000;
    let outFreqStart = 18000;

    if (preset === 'rise') {
      inFilter.type = 'lowpass';
      inFilter.Q.setValueAtTime(1.1, now);
      inFilter.frequency.setValueAtTime(350, start);
      inFilter.frequency.exponentialRampToValueAtTime(18000, start + durationSec);
      outFilter.type = 'highpass';
      outFilter.frequency.setValueAtTime(60, now);
      outFilter.frequency.setValueAtTime(60, start);
      outFilter.frequency.exponentialRampToValueAtTime(1400, start + durationSec);
      inFreqStart = 350;
      outFreqStart = 60;
    } else if (preset === 'muffle') {
      // Срез ВЧ уходящего (Low-pass Filter Out из Spotify Mix): уходящий
      // постепенно уходит под lowpass, входящий заезжает чисто
      outFilter.type = 'lowpass';
      outFilter.Q.setValueAtTime(0.9, now);
      outFilter.frequency.setValueAtTime(18000, now);
      outFilter.frequency.setValueAtTime(18000, start);
      outFilter.frequency.exponentialRampToValueAtTime(250, start + durationSec);
      this.resetFilterToAllpass(inFilter, now);
    } else if (preset === 'bass-swap') {
      // Center Bass Swap: до середины у уходящего полный спектр, у входящего
      // только бас (lowpass 120 Гц); после середины бас переезжает
      outFilter.type = 'lowpass';
      outFilter.Q.setValueAtTime(0.9, now);
      outFilter.frequency.setValueAtTime(18000, now);
      outFilter.frequency.setValueAtTime(18000, start + durationSec / 2);
      outFilter.frequency.exponentialRampToValueAtTime(120, start + durationSec);
      inFilter.type = 'lowpass';
      inFilter.Q.setValueAtTime(0.9, now);
      inFilter.frequency.setValueAtTime(120, now);
      inFilter.frequency.setValueAtTime(120, start + durationSec / 2);
      inFilter.frequency.exponentialRampToValueAtTime(18000, start + durationSec);
      inFreqStart = 120;
    } else if (preset === 'bass-cut') {
      // Quick Bass Cut: у уходящего бас умирает рано (25% перехода), входящий
      // открывается во второй половине — короткая басовая пауза перед сбросом
      outFilter.type = 'lowpass';
      outFilter.Q.setValueAtTime(0.9, now);
      outFilter.frequency.setValueAtTime(18000, now);
      outFilter.frequency.setValueAtTime(18000, start);
      outFilter.frequency.exponentialRampToValueAtTime(120, start + durationSec * 0.25);
      outFilter.frequency.setValueAtTime(120, start + durationSec * 0.6);
      inFilter.type = 'lowpass';
      inFilter.Q.setValueAtTime(0.9, now);
      inFilter.frequency.setValueAtTime(120, now);
      inFilter.frequency.setValueAtTime(120, start + durationSec * 0.5);
      inFilter.frequency.exponentialRampToValueAtTime(18000, start + durationSec);
      inFreqStart = 120;
    } else {
      this.resetFilterToAllpass(inFilter, now);
      this.resetFilterToAllpass(outFilter, now);
    }

    this.recordTransitionDiag({
      transitionId,
      kind: 'crossfade',
      targetDeck: target,
      preset,
      ctxTime: now,
      startTime: start,
      delaySec,
      durationSec,
      inFilterType: inFilter.type,
      inFreqStart,
      outFilterType: outFilter.type,
      outFreqStart,
      inGainStart: delaySec > 0 ? 0 : inCurve[0],
      outGainStart: delaySec > 0 ? 1 : outCurve[0],
      resetAt: now,
    });
  }

  /**
   * Мгновенный отклик на клик «Вперёд/Назад/Трек»:
   * мягко приглушает текущую деку на время резолва и буферизации нового трека,
   * чтобы не было ни тишины, ни задержки реакции.
   */
  prepareManualSkipDuck(outgoingDeck: 'A' | 'B', style: string) {
    if (!this.ctx || !this.deckGainA || !this.deckGainB || !this.deckFilterA || !this.deckFilterB) return;
    if (style === 'off') return;
    const now = this.ctx.currentTime;
    const outGain = (outgoingDeck === 'A' ? this.deckGainA : this.deckGainB).gain;
    const outFilter = outgoingDeck === 'A' ? this.deckFilterA : this.deckFilterB;

    const outWasAllpass = outFilter.type === 'allpass';
    this.cancelDeckAutomation(outGain, outFilter, now);

    if (style === 'clean-whip') {
      outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
      outGain.linearRampToValueAtTime(0.28, now + 0.08);
      return;
    }

    const startFreq = outWasAllpass
      ? 16000
      : Math.min(16000, Math.max(400, outFilter.frequency.value || 16000));
    outFilter.type = 'lowpass';
    outFilter.Q.setValueAtTime(0.75, now);
    outFilter.frequency.setValueAtTime(startFreq, now);
    outFilter.frequency.exponentialRampToValueAtTime(2600, now + 0.12);

    outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
    outGain.linearRampToValueAtTime(0.45, now + 0.12);
  }

  restoreDeck(deck: 'A' | 'B') {
    if (!this.ctx || !this.deckGainA || !this.deckGainB || !this.deckFilterA || !this.deckFilterB) return;
    const now = this.ctx.currentTime;
    const g = (deck === 'A' ? this.deckGainA : this.deckGainB).gain;
    const f = deck === 'A' ? this.deckFilterA : this.deckFilterB;
    this.cancelDeckAutomation(g, f, now);
    this.resetFilterToAllpass(f, now);
    g.setTargetAtTime(1, now, 0.06);
    this.recordTransitionDiag({
      transitionId: ++this.transitionSeq,
      kind: 'restore',
      targetDeck: deck,
      preset: 'restore',
      ctxTime: now,
      startTime: now,
      delaySec: 0,
      durationSec: 0.06,
      inFilterType: f.type,
      inFreqStart: 18000,
      outFilterType: f.type,
      outFreqStart: 18000,
      inGainStart: g.value,
      outGainStart: g.value,
      resetAt: now,
    });
  }

  holdManualSkipIncoming(incomingDeck: 'A' | 'B') {
    if (!this.ctx || !this.deckGainA || !this.deckGainB || !this.deckFilterA || !this.deckFilterB) return;
    const now = this.ctx.currentTime;
    const inGain = (incomingDeck === 'A' ? this.deckGainA : this.deckGainB).gain;
    const inFilter = incomingDeck === 'A' ? this.deckFilterA : this.deckFilterB;
    this.cancelDeckAutomation(inGain, inFilter, now);
    this.resetFilterToAllpass(inFilter, now);
    inGain.setValueAtTime(0, now);
  }

  private triggerWhoosh(durationSec = 0.4) {
    if (!this.ctx || !this.analyser) return;
    try {
      const sr = this.ctx.sampleRate;
      const len = Math.max(1, Math.floor(sr * durationSec));
      const buf = this.ctx.createBuffer(1, len, sr);
      const data = buf.getChannelData(0);
      let last = 0;
      for (let i = 0; i < len; i++) {
        const white = Math.random() * 2 - 1;
        last = (last + 0.14 * white) / 1.14;
        data[i] = last * 3.0;
      }

      const src = this.ctx.createBufferSource();
      src.buffer = buf;

      const bp = this.ctx.createBiquadFilter();
      bp.type = 'bandpass';
      bp.Q.value = 1.1;

      const g = this.ctx.createGain();
      const now = this.ctx.currentTime;
      bp.frequency.setValueAtTime(240, now);
      bp.frequency.exponentialRampToValueAtTime(4500, now + durationSec * 0.42);
      bp.frequency.exponentialRampToValueAtTime(650, now + durationSec);

      g.gain.setValueAtTime(0.0001, now);
      g.gain.linearRampToValueAtTime(0.28, now + durationSec * 0.36);
      g.gain.exponentialRampToValueAtTime(0.0001, now + durationSec);

      src.connect(bp);
      bp.connect(g);
      g.connect(this.analyser);
      src.start(now);
      src.stop(now + durationSec + 0.02);
    } catch {
      // ignore
    }
  }

  private triggerVinylBrake(el: HTMLAudioElement | undefined | null, durationSec = 0.26) {
    if (!el) return;
    this.cancelBeatmatch(el);
    this.setPreservesPitch(el, false);
    const startMs = performance.now();
    const durMs = durationSec * 1000;
    const step = (now: number) => {
      const t = Math.min(1, (now - startMs) / durMs);
      const eased = t * t;
      el.playbackRate = Math.max(0.25, 1 - 0.75 * eased);
      if (t >= 1) {
        this.beatmatchRaf.delete(el);
        return;
      }
      this.beatmatchRaf.set(el, requestAnimationFrame(step));
    };
    this.beatmatchRaf.set(el, requestAnimationFrame(step));
  }

  /**
   * Бесшовная передача эстафеты в момент реального старта входящего трека (playing):
   * уходящий трек плавно уходит в 0, входящий чисто открывается без наложения баса и без паузы.
   */
  handoffManualSkip(
    incomingDeck: 'A' | 'B',
    style: string,
    outgoingEl?: HTMLAudioElement | null
  ): number {
    if (!this.ctx || !this.deckGainA || !this.deckGainB || !this.deckFilterA || !this.deckFilterB) {
      return 0;
    }
    if (style === 'off') {
      this.crossfadeTo(incomingDeck, 0, 'fade', 'equal-power');
      return 0;
    }

    const now = this.ctx.currentTime;
    const transitionId = ++this.transitionSeq;
    const inGain = (incomingDeck === 'A' ? this.deckGainA : this.deckGainB).gain;
    const outGain = (incomingDeck === 'A' ? this.deckGainB : this.deckGainA).gain;
    const inFilter = incomingDeck === 'A' ? this.deckFilterA : this.deckFilterB;
    const outFilter = incomingDeck === 'A' ? this.deckFilterB : this.deckFilterA;
    const outWasAllpass = outFilter.type === 'allpass';

    this.cancelDeckAutomation(inGain, inFilter, now);
    this.cancelDeckAutomation(outGain, outFilter, now);
    this.resetFilterToAllpass(inFilter, now);
    if (outWasAllpass) {
      this.resetFilterToAllpass(outFilter, now);
    }

    const outStartFreq = outWasAllpass
      ? 16000
      : Math.min(16000, Math.max(400, outFilter.frequency.value || 16000));
    this.recordTransitionDiag({
      transitionId,
      kind: 'manual-handoff',
      targetDeck: incomingDeck,
      preset: style,
      ctxTime: now,
      startTime: now,
      delaySec: 0,
      durationSec: 0.35,
      inFilterType: inFilter.type,
      inFreqStart: 18000,
      outFilterType: outFilter.type,
      outFreqStart: outStartFreq,
      inGainStart: inGain.value,
      outGainStart: outGain.value,
      resetAt: now,
    });

    if (style === 'vinyl-brake') {
      inFilter.type = 'allpass';
      outFilter.type = 'lowpass';
      outFilter.frequency.setValueAtTime(Math.min(16000, Math.max(400, outFilter.frequency.value || 4000)), now);
      outFilter.frequency.exponentialRampToValueAtTime(240, now + 0.25);
      outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
      outGain.linearRampToValueAtTime(0, now + 0.26);
      this.triggerVinylBrake(outgoingEl, 0.25);

      inGain.setValueAtTime(0, now);
      inGain.setValueAtTime(0, now + 0.08);
      inGain.linearRampToValueAtTime(1, now + 0.22);
      return 0.28;
    }

    if (style === 'tape-whoosh') {
      inFilter.type = 'allpass';
      outFilter.type = 'highpass';
      outFilter.Q.value = 1.2;
      outFilter.frequency.setValueAtTime(80, now);
      outFilter.frequency.exponentialRampToValueAtTime(2200, now + 0.26);
      outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
      outGain.linearRampToValueAtTime(0, now + 0.28);
      this.triggerWhoosh(0.4);

      inGain.setValueAtTime(0, now);
      inGain.setValueAtTime(0, now + 0.12);
      inGain.linearRampToValueAtTime(1, now + 0.3);
      return 0.34;
    }

    if (style === 'clean-whip') {
      inFilter.type = 'allpass';
      outFilter.type = 'allpass';
      outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
      outGain.linearRampToValueAtTime(0, now + 0.07);
      inGain.setValueAtTime(0, now);
      inGain.setValueAtTime(0, now + 0.1);
      inGain.linearRampToValueAtTime(1, now + 0.16);
      return 0.18;
    }

    if (style === 'echo-tail') {
      inFilter.type = 'allpass';
      outFilter.type = 'lowpass';
      outFilter.Q.value = 1.1;
      outFilter.frequency.setValueAtTime(Math.min(16000, Math.max(600, outFilter.frequency.value || 4500)), now);
      outFilter.frequency.exponentialRampToValueAtTime(360, now + 0.38);
      outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
      outGain.linearRampToValueAtTime(0, now + 0.42);

      if (this.wetGain) {
        const baseWet = this.wetGain.gain.value;
        this.wetGain.gain.cancelScheduledValues(now);
        this.wetGain.gain.setValueAtTime(Math.max(baseWet, 0.68), now);
        this.wetGain.gain.linearRampToValueAtTime(baseWet, now + 0.95);
      }

      inGain.setValueAtTime(0, now);
      inGain.setValueAtTime(0, now + 0.18);
      inGain.linearRampToValueAtTime(1, now + 0.4);
      return 0.46;
    }

    // По умолчанию: filter-cut — выраженный резонансный DJ-срез + чистый вход
    inFilter.type = 'highpass';
    inFilter.Q.value = 0.8;
    inFilter.frequency.setValueAtTime(220, now);
    inFilter.frequency.exponentialRampToValueAtTime(22, now + 0.24);

    outFilter.type = 'lowpass';
    outFilter.Q.value = 2.4;
    outFilter.frequency.setValueAtTime(Math.min(16000, Math.max(400, outFilter.frequency.value || 4500)), now);
    outFilter.frequency.exponentialRampToValueAtTime(140, now + 0.36);
    outGain.setValueAtTime(Math.max(outGain.value, 0.001), now);
    outGain.linearRampToValueAtTime(0, now + 0.38);

    inGain.setValueAtTime(0, now);
    inGain.setValueAtTime(0, now + 0.12);
    inGain.linearRampToValueAtTime(1, now + 0.34);
    return 0.42;
  }

  async resume() {
    if (this.ctx && this.ctx.state === 'suspended') {
      try {
        await this.ctx.resume();
        if (this.lastEffects) {
          this.applyEffects(this.lastEffects);
        }
      } catch {
        // ignore
      }
    }
  }

  async suspend() {
    if (this.ctx && this.ctx.state === 'running') {
      try {
        await this.ctx.suspend();
      } catch {
        // ignore
      }
    }
  }

  getEqDiagnostics() {
    const exp = this.lastEffects;
    const autoEq = getActiveAutoEq();
    const expectedBands = exp
      ? EQ_FREQS.map((_, idx) => {
          if (!exp.eq_enabled) return 0;
          const autoBand = autoEq ? (autoEq.bands[idx] ?? 0) : 0;
          return Math.max(-18, Math.min(18, (exp.bands[idx] ?? 0) + autoBand));
        })
      : [];
    const actualBands = this.filters.map((f) => Math.round(f.gain.value * 100) / 100);
    const mismatchCount = expectedBands.reduce(
      (acc, v, i) => (Math.abs((actualBands[i] ?? 0) - v) > 0.05 ? acc + 1 : acc),
      0,
    );
    return {
      initialized: this.initialized,
      ctxState: this.ctx?.state ?? 'uninitialized',
      expectedPreset: exp?.preset ?? null,
      expectedEnabled: exp?.eq_enabled ?? null,
      expectedPreampDb: exp?.preamp_db ?? 0,
      expectedBands,
      actualPreampGain: this.preampGain ? Math.round(this.preampGain.gain.value * 1000) / 1000 : null,
      actualBands,
      mismatchCount,
    };
  }

  applyEffects(effects: AudioEffectsConfig) {
    this.lastEffects = effects;
    if (!this.ctx) return;
    const now = this.ctx.currentTime;
    const immediate = this.ctx.state === 'suspended';

    const autoEq = getActiveAutoEq();
    if (this.preampGain) {
      const autoPreamp = autoEq ? autoEq.preampDb : 0;
      const clampedDb = Math.max(-24, Math.min(6, (effects.preamp_db ?? 0) + autoPreamp));
      const linear = effects.eq_enabled ? Math.pow(10, clampedDb / 20) : 1.0;
      this.preampGain.gain.cancelScheduledValues(0);
      if (immediate) {
        this.preampGain.gain.setValueAtTime(linear, now);
      } else {
        this.preampGain.gain.setTargetAtTime(linear, now, 0.03);
      }
    }

    this.filters.forEach((f, idx) => {
      const autoBand = autoEq ? (autoEq.bands[idx] ?? 0) : 0;
      const rawGain = (effects.bands[idx] ?? 0) + autoBand;
      const targetGain = effects.eq_enabled ? Math.max(-18, Math.min(18, rawGain)) : 0;
      f.gain.cancelScheduledValues(0);
      if (immediate) {
        f.gain.setValueAtTime(targetGain, now);
      } else {
        f.gain.setTargetAtTime(targetGain, now, 0.03);
      }
    });

    if (typeof window !== 'undefined') {
      (window as unknown as Record<string, unknown>).__flowlyEqDiagnostics = this.getEqDiagnostics();
    }

    if (this.bassFilter) {
      const bassDb = (effects.bass_boost / 100) * 10.5;
      this.bassFilter.gain.setTargetAtTime(bassDb, now, 0.03);
    }

    if (this.compressor) {
      // Компрессор оставляем в bypass, чтобы не ломать динамику внутри одного трека
      this.compressor.threshold.setTargetAtTime(0, now, 0.04);
      this.compressor.ratio.setTargetAtTime(1, now, 0.04);
    }
    this.normEnabled = Boolean(effects.normalize_volume);
    if (this.normGainA) {
      const targetA = this.normEnabled ? this.deckNormGainLinear.A : 1.0;
      this.normGainA.gain.setTargetAtTime(targetA, now, 0.03);
    }
    if (this.normGainB) {
      const targetB = this.normEnabled ? this.deckNormGainLinear.B : 1.0;
      this.normGainB.gain.setTargetAtTime(targetB, now, 0.03);
    }

    if (this.wetGain && this.dryGain) {
      if (effects.spatial_audio) {
        this.dryGain.gain.setTargetAtTime(0.0, now, 0.04);
        this.wetGain.gain.setTargetAtTime(1.0, now, 0.04);
        if (this.pan8dDepth) this.pan8dDepth.gain.setTargetAtTime(0.82, now, 0.12);
      } else {
        this.dryGain.gain.setTargetAtTime(1.0, now, 0.04);
        this.wetGain.gain.setTargetAtTime(0.0, now, 0.04);
        if (this.pan8dDepth) this.pan8dDepth.gain.setTargetAtTime(0.0, now, 0.08);
      }
    }
  }

  async setOutputDevice(deviceId: string): Promise<boolean> {
    this.pendingSinkId = deviceId || 'default';
    if (!this.ctx) return true;
    if (!('setSinkId' in this.ctx)) return false;
    const ctxWithSink = this.ctx as AudioContext & { setSinkId: (id: string) => Promise<void> };
    await ctxWithSink.setSinkId(this.pendingSinkId === 'default' ? '' : this.pendingSinkId);
    return true;
  }

  getFrequencyData(): Uint8Array | null {
    if (!this.analyser || !this.freqBuf) return null;
    this.analyser.getByteFrequencyData(this.freqBuf);
    return this.freqBuf;
  }

  get sampleRateHz(): number | null {
    return this.ctx?.sampleRate ?? null;
  }
}

export const audioEngine = new AudioEngine();
