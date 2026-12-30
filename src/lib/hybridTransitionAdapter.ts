import type { CrossfadeCurve, HybridTransitionPlan, MixPreset, TransitionFxPlan } from './types';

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
  requestedRecipe: string | null;
  executedRecipe: string | null;
  fxPlan: TransitionFxPlan | null;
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

  if (plan.fxPlan) {
    preset = plan.fxPlan.preset;
    curve = plan.fxPlan.volumeCurve;
  } else {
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
    requestedRecipe: plan.requestedRecipe?.recipeName ?? null,
    executedRecipe: plan.executedRecipe ?? null,
    fxPlan: plan.fxPlan ?? null,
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

export interface ExecutingTransitionPlan {
  readonly transitionId: number;
  readonly fromTrackId: string;
  readonly toTrackId: string;
  readonly fromDeck: 'A' | 'B';
  readonly toDeck: 'A' | 'B';
  readonly queueGeneration: number;
  readonly plan: HybridTransitionPlan;
  readonly plannedStartSec: number | null;
  readonly actualStartSec: number | null;
  readonly timingErrorMs: number | null;
}

export type HybridPlanPhase = 'idle' | 'preliminary' | 'confirmed' | 'executing';

export interface HybridPlanSlotState {
  planPhase: HybridPlanPhase;
  pendingPlan: HybridTransitionPlan | null;
  pendingTransitionId: number;
  pendingQueueGeneration: number;
  pendingSignature: string;
  lockedPlannedTriggerSec: number | null;
  executingPlan: ExecutingTransitionPlan | null;
}

export function createInitialHybridPlanSlotState(): HybridPlanSlotState {
  return {
    planPhase: 'idle',
    pendingPlan: null,
    pendingTransitionId: 0,
    pendingQueueGeneration: 0,
    pendingSignature: '',
    lockedPlannedTriggerSec: null,
    executingPlan: null,
  };
}

export function setPendingHybridPlan(
  state: HybridPlanSlotState,
  plan: HybridTransitionPlan,
  transitionId: number,
  queueGeneration: number,
  signature = '',
  lockedPlannedTriggerSec: number | null = null,
): HybridPlanSlotState {
  const confirmed = Boolean(plan.fromAnalysisReady && plan.toAnalysisReady);
  return {
    ...state,
    planPhase: confirmed ? 'confirmed' : 'preliminary',
    pendingPlan: plan,
    pendingTransitionId: transitionId,
    pendingQueueGeneration: queueGeneration,
    pendingSignature: signature,
    lockedPlannedTriggerSec,
  };
}

export function shouldSkipHybridReplan(
  state: HybridPlanSlotState,
  signature: string,
  reason: 'auto' | 'analysis' | 'preload' | 'queue' | 'mode' | 'seek-replan' = 'auto',
): boolean {
  if (!state.pendingPlan || state.pendingSignature !== signature) return false;
  if (reason === 'seek-replan' || reason === 'mode' || reason === 'queue') return false;
  return state.planPhase === 'confirmed';
}

export function lockExecutingTransition(
  state: HybridPlanSlotState,
  params: {
    fromTrackId: string;
    toTrackId?: string | null;
    fromDeck: 'A' | 'B';
    toDeck: 'A' | 'B';
    queueGeneration: number;
    fallbackTransitionId: number;
    plannedStartSec: number | null;
    actualStartSec: number | null;
    timingErrorMs: number | null;
  },
): { nextState: HybridPlanSlotState; locked: ExecutingTransitionPlan | null } {
  const pending = state.pendingPlan;
  if (
    !pending ||
    pending.fromTrackId !== params.fromTrackId ||
    (params.toTrackId && pending.toTrackId !== params.toTrackId)
  ) {
    return { nextState: state, locked: null };
  }
  const locked: ExecutingTransitionPlan = Object.freeze({
    transitionId: state.pendingTransitionId || params.fallbackTransitionId,
    fromTrackId: pending.fromTrackId,
    toTrackId: pending.toTrackId,
    fromDeck: params.fromDeck,
    toDeck: params.toDeck,
    queueGeneration: params.queueGeneration,
    plan: Object.freeze({ ...pending }),
    plannedStartSec: params.plannedStartSec,
    actualStartSec: params.actualStartSec,
    timingErrorMs: params.timingErrorMs,
  });
  return {
    nextState: {
      planPhase: 'executing',
      pendingPlan: null,
      pendingTransitionId: 0,
      pendingQueueGeneration: 0,
      pendingSignature: '',
      lockedPlannedTriggerSec: params.plannedStartSec,
      executingPlan: locked,
    },
    locked,
  };
}

export function consumeExecutingTransition(
  state: HybridPlanSlotState,
  fromTrackId: string,
  toTrackId: string,
): { nextState: HybridPlanSlotState; executing: ExecutingTransitionPlan | null } {
  const exec = state.executingPlan;
  if (exec && exec.fromTrackId === fromTrackId && exec.toTrackId === toTrackId) {
    return {
      nextState: {
        ...state,
        planPhase: state.pendingPlan ? state.planPhase : 'idle',
        executingPlan: null,
        lockedPlannedTriggerSec: state.pendingPlan ? state.lockedPlannedTriggerSec : null,
      },
      executing: exec,
    };
  }
  const pending = state.pendingPlan;
  if (pending && pending.fromTrackId === fromTrackId && pending.toTrackId === toTrackId) {
    const fallbackExec: ExecutingTransitionPlan = Object.freeze({
      transitionId: state.pendingTransitionId || 0,
      fromTrackId: pending.fromTrackId,
      toTrackId: pending.toTrackId,
      fromDeck: 'A',
      toDeck: 'B',
      queueGeneration: state.pendingQueueGeneration,
      plan: Object.freeze({ ...pending }),
      plannedStartSec: null,
      actualStartSec: null,
      timingErrorMs: null,
    });
    return {
      nextState: {
        planPhase: 'idle',
        pendingPlan: null,
        pendingTransitionId: 0,
        pendingQueueGeneration: 0,
        pendingSignature: '',
        lockedPlannedTriggerSec: null,
        executingPlan: null,
      },
      executing: fallbackExec,
    };
  }
  return {
    nextState: exec
      ? {
          ...state,
          planPhase: state.pendingPlan ? state.planPhase : 'idle',
          executingPlan: null,
          lockedPlannedTriggerSec: state.pendingPlan ? state.lockedPlannedTriggerSec : null,
        }
      : state,
    executing: null,
  };
}

export function cancelPendingTransition(
  state: HybridPlanSlotState,
  reason: 'seek' | 'skip' | 'pause' | 'queue_change' | 'mode_change',
  currentQueueGeneration?: number,
): HybridPlanSlotState {
  if (reason === 'pause') {
    return state;
  }
  if (reason === 'queue_change') {
    if (
      state.pendingPlan &&
      typeof currentQueueGeneration === 'number' &&
      state.pendingQueueGeneration !== currentQueueGeneration
    ) {
      return {
        ...state,
        planPhase: state.executingPlan ? 'executing' : 'idle',
        pendingPlan: null,
        pendingTransitionId: 0,
        pendingQueueGeneration: 0,
        pendingSignature: '',
        lockedPlannedTriggerSec: state.executingPlan ? state.executingPlan.plannedStartSec : null,
      };
    }
    return state;
  }
  if (reason === 'seek') {
    return {
      ...state,
      planPhase: state.executingPlan ? 'executing' : 'idle',
      pendingPlan: null,
      pendingTransitionId: 0,
      pendingQueueGeneration: 0,
      pendingSignature: '',
      lockedPlannedTriggerSec: state.executingPlan ? state.executingPlan.plannedStartSec : null,
    };
  }
  return createInitialHybridPlanSlotState();
}

export function shouldAcceptNativeClockSample(params: {
  seekInFlightCount: number;
  confirmedSeekSeq: number;
  activeDeckChanged: boolean;
  diagSeekSeq: number;
}): boolean {
  if (params.seekInFlightCount !== 0) return false;
  return params.activeDeckChanged || params.diagSeekSeq >= params.confirmedSeekSeq;
}
