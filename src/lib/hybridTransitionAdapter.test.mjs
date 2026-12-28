import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInitialHybridPlanSlotState,
  setPendingHybridPlan,
  lockExecutingTransition,
  consumeExecutingTransition,
  cancelPendingTransition,
  mapHybridPlanToExecution,
  resolveSafeHybridStartSec,
  shouldAcceptNativeClockSample,
} from './hybridTransitionAdapter.ts';

function makePlan(overrides = {}) {
  return {
    fromTrackId: 'ym:100',
    toTrackId: 'ym:200',
    strategy: 'EnergyMatch',
    fallbackStrategy: 'SmoothFade',
    fallbackReason: 'Tempo difference too large for beatmatching',
    outStartSourceSec: 123,
    outEndSourceSec: 129,
    inStartSourceSec: 0,
    durationSec: 6,
    fromBpm: 125.8,
    toBpm: 141.1,
    targetTempoRatio: 1.0,
    preservePitch: true,
    halfDoubleMatched: false,
    keyCompatibility: 'compatible',
    fromCamelot: '4A',
    toCamelot: '5B',
    energyDelta: 0.1,
    confidence: 0.55,
    fromAnalysisReady: true,
    toAnalysisReady: true,
    planningTimeUs: 24,
    reasons: ['EnergyMatch (muffle)'],
    ...overrides,
  };
}

test('EnergyMatch A->B executingPlan survives currentTrack change and B->C planning', () => {
  let slots = createInitialHybridPlanSlotState();
  const planAB = makePlan({ fromTrackId: 'ym:A', toTrackId: 'ym:B', strategy: 'EnergyMatch' });
  slots = setPendingHybridPlan(slots, planAB, 27, 4);

  const lockRes = lockExecutingTransition(slots, {
    fromTrackId: 'ym:A',
    toTrackId: 'ym:B',
    fromDeck: 'A',
    toDeck: 'B',
    queueGeneration: 4,
    fallbackTransitionId: 28,
    plannedStartSec: 123.0,
    actualStartSec: 123.01,
    timingErrorMs: 10,
  });
  slots = lockRes.nextState;
  assert.ok(lockRes.locked, 'A->B must lock into executingPlan');
  assert.equal(slots.pendingPlan, null, 'pendingPlan cleared when locked');
  assert.equal(slots.executingPlan?.transitionId, 27);
  assert.equal(slots.executingPlan?.fromDeck, 'A');
  assert.equal(slots.executingPlan?.toDeck, 'B');
  assert.equal(slots.executingPlan?.queueGeneration, 4);

  // Now currentTrack changes to B and B->C is planned while A->B is executing
  const planBC = makePlan({
    fromTrackId: 'ym:B',
    toTrackId: 'ym:C',
    strategy: 'Gapless',
    outStartSourceSec: 113,
  });
  slots = setPendingHybridPlan(slots, planBC, 29, 4);

  // Queue generation change cancels pending B->C, but MUST NOT cancel executing A->B
  slots = cancelPendingTransition(slots, 'queue_change', 5);
  assert.equal(slots.pendingPlan, null, 'stale pending B->C cleared on queue_change');
  assert.ok(slots.executingPlan, 'executing A->B must survive B->C planning and queue_change');

  // Consume executing A->B during transition_executed
  const consumed = consumeExecutingTransition(slots, 'ym:A', 'ym:B');
  slots = consumed.nextState;
  assert.ok(consumed.executing, 'executing A->B must be consumed for A->B handoff');
  assert.equal(consumed.executing?.transitionId, 27, 'original transitionId preserved');
  assert.equal(consumed.executing?.plan.strategy, 'EnergyMatch');
  assert.equal(slots.executingPlan, null, 'executingPlan cleared after consumption');

  const execParams = mapHybridPlanToExecution(consumed.executing.plan, 6, 113);
  assert.equal(execParams.preset, 'muffle');
});

test('pause preserves pendingPlan while skip/mode_change clears slots', () => {
  let slots = createInitialHybridPlanSlotState();
  const planAB = makePlan({ fromTrackId: 'ym:A', toTrackId: 'ym:B' });
  slots = setPendingHybridPlan(slots, planAB, 10, 1);

  slots = cancelPendingTransition(slots, 'pause');
  assert.ok(slots.pendingPlan, 'pause must keep pendingPlan for resume');

  slots = cancelPendingTransition(slots, 'skip');
  assert.equal(slots.pendingPlan, null);
  assert.equal(slots.executingPlan, null);
});

test('shouldAcceptNativeClockSample prevents cross-deck seekSeq freeze while blocking stale pre-seek ticks', () => {
  assert.equal(
    shouldAcceptNativeClockSample({
      seekInFlightCount: 0,
      confirmedSeekSeq: 15,
      activeDeckChanged: false,
      diagSeekSeq: 13,
    }),
    false,
    'stale tick on same deck with lower seekSeq must be rejected',
  );
  assert.equal(
    shouldAcceptNativeClockSample({
      seekInFlightCount: 0,
      confirmedSeekSeq: 15,
      activeDeckChanged: true,
      diagSeekSeq: 13,
    }),
    true,
    'Completed/load deck handoff must accept incoming deck seekSeq even if previous deck had more seeks',
  );
  assert.equal(
    shouldAcceptNativeClockSample({
      seekInFlightCount: 1,
      confirmedSeekSeq: 15,
      activeDeckChanged: true,
      diagSeekSeq: 16,
    }),
    false,
    'in-flight seek must still guard clock anchor',
  );
});

test('resolveSafeHybridStartSec schedules Classic/SmoothFade/EnergyMatch cleanly before EOF', () => {
  // Normal play at 30s on 123.75s track with outStartSourceSec=117 (6.75s before end)
  const normal = resolveSafeHybridStartSec(117, 30, 123.75, 8.5);
  assert.equal(normal.plannedStartSec, 117);
  assert.equal(normal.isLatePlan, false);

  // Seek just past outStart (118s) falls back to late plan
  const late = resolveSafeHybridStartSec(117, 118, 123.75, 8.5);
  assert.equal(late.isLatePlan, true);
  assert.ok(late.plannedStartSec >= 118.15);
});
