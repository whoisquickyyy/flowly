import test from 'node:test';
import assert from 'node:assert/strict';
import { groupLyricsWordSegments } from './lyricsWords.ts';

test('groupLyricsWordSegments joins syllables without inserting spaces and preserves apostrophes/punctuation', () => {
  const groups = groupLyricsWordSegments("Hello world, I'll stay", [
    { timeMs: 1000, endMs: 1200, text: 'Hel' },
    { timeMs: 1200, endMs: 1500, text: 'lo ' },
    { timeMs: 1500, endMs: 1800, text: 'world, ' },
    { timeMs: 1800, endMs: 2000, text: 'I' },
    { timeMs: 2000, endMs: 2200, text: "'ll " },
    { timeMs: 2200, endMs: 2600, text: 'stay' },
  ]);

  assert.equal(groups.length, 4);
  assert.deepEqual(
    groups.map((g) => g.segments.map((s) => s.text).join('')),
    ['Hello', 'world,', "I'll", 'stay'],
  );
  assert.deepEqual(groups[0].segments, [
    { text: 'Hel', wordIdx: 0 },
    { text: 'lo', wordIdx: 1 },
  ]);
  assert.deepEqual(groups[2].segments, [
    { text: 'I', wordIdx: 3 },
    { text: "'ll", wordIdx: 4 },
  ]);
});

test('groupLyricsWordSegments handles Cyrillic syllables and legacy whole-word arrays', () => {
  const ruGroups = groupLyricsWordSegments('Холодная вода', [
    { timeMs: 100, endMs: 300, text: 'Хо' },
    { timeMs: 300, endMs: 500, text: 'лод' },
    { timeMs: 500, endMs: 700, text: 'ная ' },
    { timeMs: 700, endMs: 900, text: 'во' },
    { timeMs: 900, endMs: 1100, text: 'да' },
  ]);
  assert.deepEqual(
    ruGroups.map((g) => g.segments.map((s) => s.text).join('')),
    ['Холодная', 'вода'],
  );

  const legacyGroups = groupLyricsWordSegments('One two three', [
    { timeMs: 100, endMs: 300, text: 'One' },
    { timeMs: 300, endMs: 500, text: 'two' },
    { timeMs: 500, endMs: 700, text: 'three' },
  ]);
  assert.deepEqual(
    legacyGroups.map((g) => g.segments.map((s) => s.text).join('')),
    ['One', 'two', 'three'],
  );
});
