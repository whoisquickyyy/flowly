import test from 'node:test';
import assert from 'node:assert/strict';
import {
  normalizeAccentHex,
  getOnAccentColor,
  getAccentTextColor,
} from './colorExtract.ts';
import {
  resolveSafeHybridStartSec,
  createInitialHybridPlanSlotState,
  setPendingHybridPlan,
  shouldSkipHybridReplan,
} from './hybridTransitionAdapter.ts';
import { formatTrackTitle, splitTrackTitle, getTrackVersion } from './trackTitle.ts';
import { parseArtistTokens } from './artistParse.ts';

test('OKLCH normalizeAccentHex preserves neutral silver/white for monochrome covers and keeps #ffb1a3 fallback', () => {
  assert.equal(normalizeAccentHex('#ffb1a3'), '#ffb1a3');
  for (const hex of ['#808080', '#18181b', '#f4f4f5']) {
    const out = normalizeAccentHex(hex);
    assert.notEqual(out, '#ffb1a3');
    const r = parseInt(out.slice(1, 3), 16);
    const g = parseInt(out.slice(3, 5), 16);
    const b = parseInt(out.slice(5, 7), 16);
    assert.ok(Math.abs(r - g) <= 2 && Math.abs(g - b) <= 2);
  }
});

test('OKLCH normalizeAccentHex preserves hue while clamping extreme chroma/lightness', () => {
  const red = normalizeAccentHex('#ff0000');
  const cyan = normalizeAccentHex('#00ffff');
  assert.notEqual(red, '#ffb1a3');
  assert.notEqual(red, '#ff0000');
  assert.notEqual(cyan, '#ffb1a3');
  assert.notEqual(cyan, '#00ffff');
  assert.equal(getOnAccentColor('#ffb1a3'), '#0b0b0e');
  assert.match(getAccentTextColor('#3b82f6'), /^#[0-9a-f]{6}$/i);
});

test('resolveSafeHybridStartSec stays stable when seeking before planned transition zone', () => {
  const atStart = resolveSafeHybridStartSec(168, 12, 180, 6);
  const afterSeek = resolveSafeHybridStartSec(168, 95, 180, 6);
  assert.equal(atStart.isLatePlan, false);
  assert.equal(afterSeek.isLatePlan, false);
  assert.equal(atStart.plannedStartSec, afterSeek.plannedStartSec);

  const pastZone = resolveSafeHybridStartSec(168, 172, 180, 6);
  assert.equal(pastZone.isLatePlan, true);
});

test('parseArtistTokens splits co-artists and preserves separators and explicit artist IDs', () => {
  assert.deepEqual(parseArtistTokens('Azalym, Квики'), [
    { name: 'Azalym', sep: '' },
    { name: 'Квики', sep: ', ' },
  ]);
  assert.deepEqual(parseArtistTokens('Big Baby Tape & kizaru feat. OG Buda'), [
    { name: 'Big Baby Tape', sep: '' },
    { name: 'kizaru', sep: ' & ' },
    { name: 'OG Buda', sep: ' feat. ' },
  ]);
  assert.deepEqual(
    parseArtistTokens('Azalym, Квики', [
      { id: '101', name: 'Azalym' },
      { id: '202', name: 'Квики' },
    ]),
    [
      { name: 'Azalym', id: '101', sep: '' },
      { name: 'Квики', id: '202', sep: ', ' },
    ]
  );
  assert.deepEqual(parseArtistTokens(''), []);
});

test('AutoMix State Machine locks confirmed plan coordinates and skips redundant replans', () => {
  let slots = createInitialHybridPlanSlotState();
  const basePlan = {
    fromTrackId: 't1',
    toTrackId: 't2',
    fromAnalysisReady: true,
    toAnalysisReady: true,
    outStartSourceSec: 164,
    inStartSourceSec: 4,
    durationSec: 6,
    strategy: 'BeatBlend',
    eqMode: 'BassSwap',
    volumeProfile: 'Smooth',
    confidence: 0.9,
    reasons: ['ok'],
    fallbackReason: null,
    fromBpm: 124,
    toBpm: 124,
    fromCamelot: '8A',
    toCamelot: '8A',
    targetTempoRatio: 1,
    planningTimeUs: 120,
  };
  const sig = 't1::t2::1::intelligent::6::auto';
  slots = setPendingHybridPlan(slots, basePlan, 7, 1, sig, 164);
  assert.equal(slots.planPhase, 'confirmed');
  assert.equal(slots.lockedPlannedTriggerSec, 164);
  assert.equal(shouldSkipHybridReplan(slots, sig, 'analysis'), true);
  assert.equal(shouldSkipHybridReplan(slots, sig, 'preload'), true);
  assert.equal(shouldSkipHybridReplan(slots, sig, 'auto'), true);
  assert.equal(shouldSkipHybridReplan(slots, sig, 'seek-replan'), false);
  assert.equal(shouldSkipHybridReplan(slots, sig, 'mode'), false);
  assert.equal(shouldSkipHybridReplan(slots, 't1::t2::2::intelligent::6::auto', 'auto'), false);
});

test('trackTitle formats provider version cleanly without duplicating existing title version', () => {
  assert.equal(formatTrackTitle({ title: 'Tek It', version: 'Sped Up' }), 'Tek It (Sped Up)');
  assert.equal(formatTrackTitle({ title: 'Tek It (Sped Up)', version: 'Sped Up' }), 'Tek It (Sped Up)');
  assert.equal(formatTrackTitle({ title: 'Tek It', version: '  ' }), 'Tek It');
  assert.deepEqual(splitTrackTitle({ title: 'Tek It', version: 'Slowed + Reverb' }), {
    title: 'Tek It',
    version: 'Slowed + Reverb',
  });
  assert.equal(getTrackVersion({ title: 'Track [Remix]', version: 'Remix' }), null);
});
