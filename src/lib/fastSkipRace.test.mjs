import test from 'node:test';
import assert from 'node:assert/strict';

/**
 * Models the frontend + Rust latest-request-wins contract for rapid Next skips:
 * - Frontend increments `switchToken` synchronously per Next press (no debounce).
 * - Each async IPC/audio load carries its monotonic `token` / `loadSeq`.
 * - Rust `claim_native_load_seq` stores `max(latest, clientSeq)`.
 * - Only completions matching the latest token/seq are allowed to apply UI/audio state.
 */
function createFastSkipCoordinator() {
  let switchToken = 0;
  let nativeLoadSeq = 0;
  let rustLatestLoadSeq = 0;
  let uiTrackId = null;
  let audioTrackId = null;
  const appliedHistory = [];

  async function triggerNext(trackId, resolveDelayMs, audioDelayMs) {
    const token = ++switchToken;
    await new Promise((r) => setTimeout(r, resolveDelayMs));
    if (token !== switchToken) {
      return { acceptedUi: false, acceptedAudio: false };
    }
    uiTrackId = trackId;

    const seq = ++nativeLoadSeq;
    rustLatestLoadSeq = Math.max(rustLatestLoadSeq, seq);
    await new Promise((r) => setTimeout(r, audioDelayMs));
    if (seq !== nativeLoadSeq || seq < rustLatestLoadSeq) {
      return { acceptedUi: true, acceptedAudio: false };
    }
    audioTrackId = trackId;
    appliedHistory.push(trackId);
    return { acceptedUi: true, acceptedAudio: true };
  }

  return {
    triggerNext,
    getState: () => ({ uiTrackId, audioTrackId, appliedHistory: [...appliedHistory] }),
  };
}

for (const count of [2, 3, 5, 10]) {
  test(`fast skip burst of ${count} with reverse-order async completion plays only the last track`, async () => {
    const coord = createFastSkipCoordinator();
    const tasks = [];
    for (let i = 1; i <= count; i++) {
      // Earlier requests take much longer than newer requests (reverse-order completion)
      const resolveDelayMs = (count - i) * 18;
      const audioDelayMs = (count - i) * 22;
      tasks.push(coord.triggerNext(`track-${i}`, resolveDelayMs, audioDelayMs));
    }
    await Promise.all(tasks);

    const state = coord.getState();
    assert.equal(state.uiTrackId, `track-${count}`);
    assert.equal(state.audioTrackId, `track-${count}`);
    assert.deepEqual(state.appliedHistory, [`track-${count}`]);
  });
}

test('out-of-order audio load completion cannot overwrite newer active deck', async () => {
  let rustLatestSeq = 0;
  function rustAccepts(seq) {
    rustLatestSeq = Math.max(rustLatestSeq, seq);
    return seq >= rustLatestSeq;
  }

  // Suppose seq=10 reaches Rust first, then delayed seq=3 arrives later
  assert.equal(rustAccepts(10), true);
  assert.equal(rustAccepts(3), false);
  assert.equal(rustLatestSeq, 10);
});
