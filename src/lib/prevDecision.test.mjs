import test from 'node:test';
import assert from 'node:assert/strict';
import { decidePrevAction } from './prevDecision.ts';

test('restarts current track when position > 3s', () => {
  assert.equal(
    decidePrevAction({
      positionSec: 12.4,
      lastPrevPressAtMs: 0,
      nowMs: 5000,
      hasPreviousTrack: true,
    }),
    'restart',
  );
});

test('switches to previous track when position <= 3s', () => {
  assert.equal(
    decidePrevAction({
      positionSec: 3,
      lastPrevPressAtMs: 0,
      nowMs: 5000,
      hasPreviousTrack: true,
    }),
    'previous',
  );
  assert.equal(
    decidePrevAction({
      positionSec: 0.4,
      lastPrevPressAtMs: 0,
      nowMs: 5000,
      hasPreviousTrack: true,
    }),
    'previous',
  );
});

test('fast double-press goes to previous track even when position > 3s', () => {
  const first = decidePrevAction({
    positionSec: 45,
    lastPrevPressAtMs: 0,
    nowMs: 10000,
    hasPreviousTrack: true,
  });
  assert.equal(first, 'restart');

  const second = decidePrevAction({
    positionSec: 45,
    lastPrevPressAtMs: 10000,
    nowMs: 10650,
    hasPreviousTrack: true,
  });
  assert.equal(second, 'previous');
});

test('restarts current track when no previous track is available', () => {
  assert.equal(
    decidePrevAction({
      positionSec: 1,
      lastPrevPressAtMs: 10000,
      nowMs: 10400,
      hasPreviousTrack: false,
    }),
    'restart',
  );
});
