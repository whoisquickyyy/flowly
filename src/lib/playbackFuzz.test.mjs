import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInitialHybridPlanSlotState,
  setPendingHybridPlan,
  lockExecutingTransition,
  consumeExecutingTransition,
  cancelPendingTransition,
} from './hybridTransitionAdapter.ts';

function makeRng(seed) {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return state / 0x100000000;
  };
}

function makePlan(fromId, toId) {
  return {
    fromTrackId: fromId,
    toTrackId: toId,
    strategy: 'EnergyMatch',
    fallbackStrategy: 'SmoothFade',
    fallbackReason: null,
    outStartSourceSec: 170,
    outEndSourceSec: 178,
    inStartSourceSec: 10,
    durationSec: 8,
    fromBpm: 120,
    toBpm: 122,
    tempoRatio: 1.0,
    beatMatched: true,
    confidence: 0.9,
  };
}

test('seeded fuzz: hybridTransitionAdapter state machine preserves invariants over 200 random ops', () => {
  const seed = 20230203;
  const rand = makeRng(seed);
  let state = createInitialHybridPlanSlotState();
  const trackIds = ['t1', 't2', 't3', 't4'];
  let curIdx = 0;
  const trace = [];

  for (let step = 0; step < 200; step++) {
    const op = Math.floor(rand() * 5);
    const fromId = trackIds[curIdx % trackIds.length];
    const toId = trackIds[(curIdx + 1) % trackIds.length];
    trace.push(`step=${step}:op=${op}:from=${fromId}:to=${toId}:phase=${state.planPhase}`);

    if (op === 0) {
      state = setPendingHybridPlan(state, makePlan(fromId, toId), step + 1, 1);
    } else if (op === 1) {
      state = lockExecutingTransition(state, {
        fromTrackId: fromId,
        toTrackId: toId,
        fromDeck: 'A',
        toDeck: 'B',
        queueGeneration: 1,
        fallbackTransitionId: step + 1,
        plannedStartSec: 170,
        actualStartSec: 170,
        timingErrorMs: 0,
      }).nextState;
    } else if (op === 2) {
      const res = consumeExecutingTransition(state, fromId, toId);
      state = res.nextState;
      curIdx = (curIdx + 1) % trackIds.length;
    } else if (op === 3) {
      state = cancelPendingTransition(state, 'pause');
    } else {
      state = {
        ...cancelPendingTransition(state, 'skip'),
        executingPlan: null,
        planPhase: 'idle',
      };
      curIdx = (curIdx + 1) % trackIds.length;
    }

    assert.ok(
      ['idle', 'preliminary', 'confirmed', 'executing'].includes(state.planPhase),
      `Invalid planPhase at seed=${seed}, step=${step}: ${trace.slice(-5).join(' -> ')}`,
    );
    if (state.pendingPlan) {
      assert.ok(Number.isFinite(state.pendingPlan.durationSec));
    }
  }
});
