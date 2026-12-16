import test from 'node:test';
import assert from 'node:assert/strict';
import {
  ALLPASS_NEUTRAL_FREQ_HZ,
  buildLocalTransitionFxPlan,
  sampleVolumeCurve,
  withFxPlanTiming,
} from './transitionFxPlan.ts';
import { mapHybridPlanToExecution } from './hybridTransitionAdapter.ts';

test('Legacy FX presets produce exact WebAudio-compatible filter lanes and gain curves', () => {
  const rise = buildLocalTransitionFxPlan('rise', 'equal-power', 6, 0.25, 101);
  assert.equal(rise.schemaVersion, 1);
  assert.equal(rise.preset, 'rise');
  assert.equal(rise.volumeCurve, 'equal-power');
  assert.equal(rise.isInstantCut, false);
  assert.equal(rise.gain.steps, 32);
  assert.equal(rise.gain.inCurve.length, 32);
  assert.equal(rise.gain.outCurve.length, 32);
  assert.equal(rise.gain.holdDuringDelay, true);
  assert.equal(rise.incomingFilter.filterType, 'lowpass');
  assert.equal(rise.incomingFilter.q, 1.1);
  assert.deepEqual(rise.incomingFilter.keyframes, [
    { atNow: false, offsetRatio: 0, freqHz: 350, ramp: 'set' },
    { atNow: false, offsetRatio: 1, freqHz: ALLPASS_NEUTRAL_FREQ_HZ, ramp: 'exponential' },
  ]);
  assert.equal(rise.outgoingFilter.filterType, 'highpass');
  assert.equal(rise.outgoingFilter.q, null);
  assert.deepEqual(rise.outgoingFilter.keyframes, [
    { atNow: true, offsetRatio: 0, freqHz: 60, ramp: 'set' },
    { atNow: false, offsetRatio: 0, freqHz: 60, ramp: 'set' },
    { atNow: false, offsetRatio: 1, freqHz: 1400, ramp: 'exponential' },
  ]);
  assert.equal(rise.lifecycle.transitionId, 101);
  assert.equal(rise.lifecycle.preStartResetToAllpass, true);
  assert.equal(rise.lifecycle.cancelPreviousAutomation, true);

  const bassCut = buildLocalTransitionFxPlan('bass-cut', 's-curve', 4, 0, 102);
  assert.equal(bassCut.outgoingFilter.keyframes.length, 4);
  assert.equal(bassCut.outgoingFilter.keyframes[2].offsetRatio, 0.25);
  assert.equal(bassCut.outgoingFilter.keyframes[3].offsetRatio, 0.6);

  const [inMid, outMid] = sampleVolumeCurve('linear', 0.5);
  assert.equal(inMid, 0.5);
  assert.equal(outMid, 0.5);
});

test('withFxPlanTiming updates beat delay and transitionId without mutating source plan', () => {
  const base = buildLocalTransitionFxPlan('muffle', 's-curve', 6, 0, 0);
  const timed = withFxPlanTiming(base, 6.4, 0.4, 77);
  assert.equal(base.delaySec, 0);
  assert.equal(base.lifecycle.transitionId, 0);
  assert.equal(timed.durationSec, 6.4);
  assert.equal(timed.delaySec, 0.4);
  assert.equal(timed.gain.holdDuringDelay, true);
  assert.equal(timed.lifecycle.transitionId, 77);

  const instant = withFxPlanTiming(base, 0.05, 0.5, 88);
  assert.equal(instant.isInstantCut, true);
  assert.equal(instant.delaySec, 0);
  assert.deepEqual(instant.gain.inCurve, [1]);
  assert.deepEqual(instant.gain.outCurve, [0]);
  assert.equal(instant.incomingFilter.filterType, 'allpass');
});

test('mapHybridPlanToExecution prefers attached fxPlan from Rust Core', () => {
  const fxPlan = buildLocalTransitionFxPlan('bass-swap', 'equal-power', 8, 0, 55);
  const exec = mapHybridPlanToExecution(
    {
      fromTrackId: 'ym:1',
      toTrackId: 'ym:2',
      strategy: 'BeatBlend',
      fallbackStrategy: 'SmoothFade',
      fallbackReason: null,
      outStartSourceSec: 120,
      outEndSourceSec: 128,
      inStartSourceSec: 2,
      durationSec: 8,
      fromBpm: 126,
      toBpm: 126,
      targetTempoRatio: 1.0,
      preservePitch: true,
      halfDoubleMatched: false,
      keyCompatibility: 'HarmonicMatch',
      fromCamelot: '8A',
      toCamelot: '8A',
      energyDelta: 0.02,
      volumeProfile: 'Overlap',
      eqMode: 'CenterBassSwap',
      filterMode: 'LowPass',
      bassSwapMidpointRatio: 0.5,
      confidence: 0.9,
      fromBpmConfidence: 0.95,
      toBpmConfidence: 0.95,
      fromAnalysisReady: true,
      toAnalysisReady: true,
      reasons: ['BeatBlend'],
      planningTimeUs: 19,
      fxPlan,
    },
    6,
    180,
  );
  assert.equal(exec.preset, 'bass-swap');
  assert.equal(exec.curve, 'equal-power');
  assert.equal(exec.fxPlan?.lifecycle.transitionId, 55);
});
