import type { CrossfadeCurve, HybridTransitionPlan, MixPreset } from './types';

export interface HybridExecutionParams {
  sec: number;
  preset: MixPreset;
  curve: CrossfadeCurve;
  beatmatch: boolean;
  bpmOut: number;
  bpmIn: number;
  incomingCueSec: number;
  targetTempoRatio: number;
  reason: string;
  fallbackReason: string | null;
}

export function mapHybridPlanToExecution(
  plan: HybridTransitionPlan,
  baseCrossfadeSec: number,
  toDurationSec: number,
): HybridExecutionParams {
  const safeBase = Math.max(1, Math.min(12, baseCrossfadeSec));
  const dur =
    Number.isFinite(plan.durationSec) && plan.durationSec >= 0
      ? Math.max(0.2, Math.min(14, plan.durationSec))
      : safeBase;

  let preset: MixPreset = 'fade';
  let curve: CrossfadeCurve = plan.volumeProfile === 'Smooth' ? 's-curve' : 'equal-power';

  switch (plan.strategy) {
    case 'BeatBlend':
      preset = plan.eqMode !== 'None' ? 'bass-swap' : 'muffle';
      curve = 'equal-power';
      break;
    case 'BassSwap':
      preset = 'bass-swap';
      curve = 'equal-power';
      break;
    case 'PhraseMix':
      preset = 'rise';
      curve = 'equal-power';
      break;
    case 'EnergyMatch':
      preset = 'muffle';
      curve = 's-curve';
      break;
    case 'SmoothFade':
    case 'Gapless':
    default:
      preset = 'fade';
      curve = plan.volumeProfile === 'Smooth' ? 's-curve' : 'equal-power';
      break;
  }

  const fromBpm = plan.fromBpm ?? 0;
  const toBpm = plan.toBpm ?? 0;
  const hasValidBpms = fromBpm >= 50 && toBpm >= 50;
  const beatmatchAllowed =
    hasValidBpms &&
    plan.confidence >= 0.45 &&
    (plan.strategy === 'BeatBlend' || plan.strategy === 'BassSwap' || plan.strategy === 'PhraseMix') &&
    Math.abs(plan.targetTempoRatio - 1.0) <= 0.08 &&
    !plan.fallbackReason;

  const maxCue = Math.max(0, toDurationSec - dur - 2);
  const incomingCueSec =
    Number.isFinite(plan.inStartSourceSec) && plan.inStartSourceSec > 0.4
      ? Math.min(plan.inStartSourceSec, maxCue)
      : 0;

  return {
    sec: dur,
    preset,
    curve,
    beatmatch: beatmatchAllowed,
    bpmOut: fromBpm,
    bpmIn: toBpm,
    incomingCueSec,
    targetTempoRatio: beatmatchAllowed ? plan.targetTempoRatio : 1.0,
    reason: plan.reasons[0] ?? `${plan.strategy} (conf ${Math.round(plan.confidence * 100)}%)`,
    fallbackReason: plan.fallbackReason,
  };
}

export function isMusicalHybridStrategy(strategy: string): boolean {
  return (
    strategy === 'BeatBlend' ||
    strategy === 'PhraseMix' ||
    strategy === 'BassSwap' ||
    strategy === 'EnergyMatch'
  );
}

export function resolveSafeHybridStartSec(
  outStartSourceSec: number,
  currentSourceSec: number,
  durationSec: number,
  fallbackXfSec: number,
): { plannedStartSec: number; isLatePlan: boolean } {
  const maxTrigger = Math.max(4, durationSec - 1.5);
  const minWindow = Math.max(4, durationSec - 22);
  if (!Number.isFinite(outStartSourceSec) || outStartSourceSec <= 0) {
    return {
      plannedStartSec: Math.max(currentSourceSec + 0.15, Math.min(maxTrigger, durationSec - fallbackXfSec)),
      isLatePlan: false,
    };
  }
  const candidate = Math.max(minWindow, Math.min(maxTrigger, outStartSourceSec));
  if (candidate <= currentSourceSec) {
    const adjusted = Math.max(
      currentSourceSec + 0.15,
      Math.min(maxTrigger, Math.max(currentSourceSec + 0.15, durationSec - fallbackXfSec)),
    );
    return { plannedStartSec: adjusted, isLatePlan: true };
  }
  return { plannedStartSec: candidate, isLatePlan: false };
}

export function computeAudioClockDelaySec(
  plannedSourceSec: number,
  currentSourceSec: number,
  playbackRate = 1,
): number {
  const rate = Number.isFinite(playbackRate) && playbackRate > 0.2 ? playbackRate : 1;
  return Math.max(0, (plannedSourceSec - currentSourceSec) / rate);
}

export function computeTimingErrorMs(plannedStartSec: number, actualStartSec: number): number {
  if (!Number.isFinite(plannedStartSec) || !Number.isFinite(actualStartSec)) return 0;
  return Math.round((actualStartSec - plannedStartSec) * 1000);
}
