import test from 'node:test';
import assert from 'node:assert/strict';
import {
  AUDIO_BACKEND_STORAGE_KEY,
  readStoredPreferredBackend,
  writeStoredPreferredBackend,
} from './audioBackendStorage.ts';

test('preferredBackend persists across 3 restarts and defaults to webaudio', () => {
  const mem = new Map();
  const mockStorage = {
    getItem: (k) => mem.get(k) ?? null,
    setItem: (k, v) => mem.set(k, v),
  };

  assert.equal(readStoredPreferredBackend(mockStorage), 'webaudio');

  writeStoredPreferredBackend('native', mockStorage);
  for (let restart = 1; restart <= 3; restart++) {
    assert.equal(
      readStoredPreferredBackend(mockStorage),
      'native',
      `restart #${restart} must preserve native preferredBackend`,
    );
  }
});
