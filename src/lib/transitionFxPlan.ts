import type {
  CrossfadeCurve,
  FxFilterLane,
  FxGainAutomation,
  LegacyFxPreset,
  MixPreset,
  TransitionFxPlan,
} from './types';

export const TRANSITION_FX_PLAN_SCHEMA_VERSION = 1;
export const DEFAULT_FX_CURVE_STEPS = 32;
export const ALLPASS_NEUTRAL_FREQ_HZ = 18_000;
export const INSTANT_CUT_THRESHOLD_SEC = 0.1;

export function normalizeLegacyFxPreset(preset: MixPreset | string): LegacyFxPreset {
  switch (preset) {
    case 'rise':
    case 'muffle':
    case 'bass-swap':
    case 'bass-cut':
      return preset;
    default:
      return 'fade';
  }
}

export function sampleVolumeCurve(curve: CrossfadeCurve, t: number): [number, number] {
  const clamped = Math.max(0, Math.min(1, t));
  if (curve === 'linear') {
    return [clamped, 1 - clamped];
  }
  if (curve === 's-curve') {
    const s = clamped * clamped * (3 - 2 * clamped);
    return [
      Math.pow(Math.sin(s * Math.PI * 0.5), 1.15),
      Math.pow(Math.cos(s * Math.PI * 0.5), 1.15),
    ];
  }
  return [
    Math.pow(Math.sin(clamped * Math.PI * 0.5), 1.15),
    Math.pow(Math.cos(clamped * Math.PI * 0.5), 1.15),
  ];
}

export function buildGainAutomation(
  curve: CrossfadeCurve,
  steps: number,
  delaySec: number,
  isInstantCut: boolean,
): FxGainAutomation {
  if (isInstantCut) {
    return {
      curve,
      steps: 1,
      inCurve: [1],
      outCurve: [0],
      holdDuringDelay: false,
    };
  }
  const safeSteps = Math.max(2, Math.floor(steps));
  const inCurve: number[] = new Array(safeSteps);
  const outCurve: number[] = new Array(safeSteps);
  for (let i = 0; i < safeSteps; i++) {
    const t = i / (safeSteps - 1);
    const [inG, outG] = sampleVolumeCurve(curve, t);
    inCurve[i] = inG;
    outCurve[i] = outG;
  }
  return {
    curve,
    steps: safeSteps,
    inCurve,
    outCurve,
    holdDuringDelay: delaySec > 0,
  };
}

function allpassLane(): FxFilterLane {
  return {
    filterType: 'allpass',
    q: null,
    initialFreqHz: ALLPASS_NEUTRAL_FREQ_HZ,
    keyframes: [],
  };
}

export function buildFilterLanesForPreset(
  preset: LegacyFxPreset,
  isInstantCut: boolean,
): [FxFilterLane, FxFilterLane] {
  if (isInstantCut || preset === 'fade') {
    return [allpassLane(), allpassLane()];
  }
  if (preset === 'rise') {
    return [
      {
        filterType: 'lowpass',
        q: 1.1,
        initialFreqHz: 350,
        keyframes: [
          { atNow: false, offsetRatio: 0, freqHz: 350, ramp: 'set' },
          { atNow: false, offsetRatio: 1, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'exponential' },
        ],
      },
      {
        filterType: 'highpass',
        q: null,
        initialFreqHz: 60,
        keyframes: [
          { atNow: true, offsetRatio: 0, freqHz: 60, ramp: 'set' },
          { atNow: false, offsetRatio: 0, freqHz: 60, ramp: 'set' },
          { atNow: false, offsetRatio: 1, freqHz: 1400, ramp: 'exponential' },
        ],
      },
    ];
  }
  if (preset === 'muffle') {
    return [
      allpassLane(),
      {
        filterType: 'lowpass',
        q: 0.9,
        initialFreqHz: ALLPASS_NEUTRAL_FREQ_HZ,
        keyframes: [
          { atNow: true, offsetRatio: 0, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
          { atNow: false, offsetRatio: 0, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
          { atNow: false, offsetRatio: 1, freqHz: 250, ramp: 'exponential' },
        ],
      },
    ];
  }
  if (preset === 'bass-swap') {
    return [
      {
        filterType: 'lowpass',
        q: 0.9,
        initialFreqHz: 120,
        keyframes: [
          { atNow: true, offsetRatio: 0, freqHz: 120, ramp: 'set' },
          { atNow: false, offsetRatio: 0.5, freqHz: 120, ramp: 'set' },
          { atNow: false, offsetRatio: 1, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'exponential' },
        ],
      },
      {
        filterType: 'lowpass',
        q: 0.9,
        initialFreqHz: ALLPASS_NEUTRAL_FREQ_HZ,
        keyframes: [
          { atNow: true, offsetRatio: 0, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
          { atNow: false, offsetRatio: 0.5, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
          { atNow: false, offsetRatio: 1, freqHz: 120, ramp: 'exponential' },
        ],
      },
    ];
  }
  // bass-cut
  return [
    {
      filterType: 'lowpass',
      q: 0.9,
      initialFreqHz: 120,
      keyframes: [
        { atNow: true, offsetRatio: 0, freqHz: 120, ramp: 'set' },
        { atNow: false, offsetRatio: 0.5, freqHz: 120, ramp: 'set' },
        { atNow: false, offsetRatio: 1, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'exponential' },
      ],
    },
    {
      filterType: 'lowpass',
      q: 0.9,
      initialFreqHz: ALLPASS_NEUTRAL_FREQ_HZ,
      keyframes: [
        { atNow: true, offsetRatio: 0, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
        { atNow: false, offsetRatio: 0, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'set' },
        { atNow: false, offsetRatio: 0.25, freqHz: 120, ramp: 'exponential' },
        { atNow: false, offsetRatio: 0.6, freqHz: 120, ramp: 'set' },
      ],
    },
  ];
}

export function buildLocalTransitionFxPlan(
  preset: MixPreset | string,
  curve: CrossfadeCurve,
  durationSec: number,
  delaySec = 0,
  transitionId = 0,
): TransitionFxPlan {
  const normalizedPreset = normalizeLegacyFxPreset(preset);
  const safeDuration = Number.isFinite(durationSec) && durationSec > 0 ? durationSec : 0;
  const safeDelay = Number.isFinite(delaySec) && delaySec > 0 ? delaySec : 0;
  const isInstantCut = safeDuration <= INSTANT_CUT_THRESHOLD_SEC;
  const effectiveDuration = isInstantCut ? 0 : safeDuration;
  const effectiveDelay = isInstantCut ? 0 : safeDelay;
  const [incomingFilter, outgoingFilter] = buildFilterLanesForPreset(normalizedPreset, isInstantCut);
  const gain = buildGainAutomation(
    curve,
    DEFAULT_FX_CURVE_STEPS,
    effectiveDelay,
    isInstantCut,
  );

  return {
    schemaVersion: TRANSITION_FX_PLAN_SCHEMA_VERSION,
    preset: normalizedPreset,
    volumeCurve: curve,
    durationSec: effectiveDuration,
    delaySec: effectiveDelay,
    isInstantCut,
    gain,
    incomingFilter,
    outgoingFilter,
    lifecycle: {
      transitionId,
      phase: 'planned',
      preStartResetToAllpass: true,
      cancelPreviousAutomation: true,
      requiresAudioClock: !isInstantCut,
      cancellableOnSeek: true,
      cancellableOnSkip: true,
      cancellableOnQueueChange: true,
      preserveOnPause: true,
    },
    incomingGainLinear: 1.0,
    outgoingGainLinear: 1.0,
    headroomDb: 0.0,
  };
}

export function withFxPlanTiming(
  plan: TransitionFxPlan,
  durationSec: number,
  delaySec: number,
  transitionId?: number,
): TransitionFxPlan {
  const safeDuration = Number.isFinite(durationSec) && durationSec > 0 ? durationSec : 0;
  const safeDelay = Number.isFinite(delaySec) && delaySec > 0 ? delaySec : 0;
  const isInstantCut = safeDuration <= INSTANT_CUT_THRESHOLD_SEC;
  const effectiveDelay = isInstantCut ? 0 : safeDelay;
  const [incomingFilter, outgoingFilter] =
    isInstantCut === plan.isInstantCut
      ? [plan.incomingFilter, plan.outgoingFilter]
      : buildFilterLanesForPreset(plan.preset, isInstantCut);

  return {
    ...plan,
    durationSec: isInstantCut ? 0 : safeDuration,
    delaySec: effectiveDelay,
    isInstantCut,
    gain: isInstantCut
      ? buildGainAutomation(plan.volumeCurve, 1, 0, true)
      : {
          ...plan.gain,
          holdDuringDelay: effectiveDelay > 0,
        },
    incomingFilter,
    outgoingFilter,
    lifecycle: {
      ...plan.lifecycle,
      transitionId: transitionId ?? plan.lifecycle.transitionId,
      requiresAudioClock: !isInstantCut,
    },
  };
}
