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

const LAUNCH_PATHS = [
  'home_recommendations',
  'continue_listening',
  'my_wave',
  'liked_tracks',
  'playlist_or_album',
  'search',
  'queue',
  'friend_profile',
];

for (const pathName of LAUNCH_PATHS) {
  test(`arbitrary track launch from ${pathName} stops previous audio on failure or missing URL`, async () => {
    let nativePlayingTrackId = 'prev-track';
    let nativeStopped = false;
    let uiTrackId = 'prev-track';

    async function launchFromPath(track, urlResult) {
      if (!urlResult) {
        // play_track rejects or !url branch stops native audio so previous track cannot keep playing
        nativeStopped = true;
        nativePlayingTrackId = null;
        return { ok: false };
      }
      // native_audio_load_and_play stops previous deck before async HTTP open
      nativePlayingTrackId = null;
      uiTrackId = track.id;
      await new Promise((r) => setTimeout(r, 10));
      nativePlayingTrackId = track.id;
      return { ok: true };
    }

    const failRes = await launchFromPath({ id: `${pathName}-broken`, source: 'yandex' }, null);
    assert.equal(failRes.ok, false);
    assert.equal(nativeStopped, true);
    assert.equal(nativePlayingTrackId, null);
    assert.equal(uiTrackId, 'prev-track');

    const okRes = await launchFromPath({ id: `${pathName}-ok`, source: 'soundcloud' }, 'http://127.0.0.1/proxy');
    assert.equal(okRes.ok, true);
    assert.equal(uiTrackId, `${pathName}-ok`);
    assert.equal(nativePlayingTrackId, `${pathName}-ok`);
  });
}

test('epoch-aware native load watermark survives WebView reload and source switching', () => {
  let watermark = { epoch: 0, seq: 0 };
  function claim(epoch, seq) {
    if (epoch > watermark.epoch || (epoch === watermark.epoch && seq > watermark.seq)) {
      watermark = { epoch, seq };
    }
    return { epoch, seq };
  }
  function isCurrent(tok) {
    return tok.epoch > watermark.epoch || (tok.epoch === watermark.epoch && tok.seq >= watermark.seq);
  }

  const beforeReload = claim(1000, 42);
  assert.equal(isCurrent(beforeReload), true);

  // WebView reloads: seq resets to 1, but epoch increases
  const afterReload = claim(2000, 1);
  assert.equal(isCurrent(afterReload), true);
  assert.equal(isCurrent(beforeReload), false);
});
