import test from 'node:test';
import assert from 'node:assert/strict';
import { ListeningTracker } from './listeningTracker.ts';
import { CloudStatsSync } from './cloudStatsSync.ts';

function makeStorage() {
  const map = new Map();
  return {
    getItem: (k) => map.get(k) ?? null,
    setItem: (k, v) => {
      map.set(k, v);
    },
  };
}

function makeTrack(id, duration = 180) {
  return {
    id,
    title: `Track ${id}`,
    artist: 'Artist',
    album: 'Album',
    duration,
    source: 'yandex',
    artwork: null,
    explicit: false,
  };
}

test('ListeningTracker excludes pause, buffering, seek jumps and avoids AutoMix double-counting', () => {
  const segments = [];
  const localRecords = [];
  const tracker = new ListeningTracker({
    deviceId: 'dev-1',
    onSegmentReady: (ev) => segments.push(ev),
    onLocalRecordReady: (tr, sec) => localRecords.push({ id: tr.id, sec }),
  });

  const t1 = makeTrack('t1', 200);
  const t2 = makeTrack('t2', 200);

  // Start t1 at 0s
  tracker.update({ track: t1, positionSec: 0, isPlaying: true, nowMs: 1000 });
  // Normal 1s ticks up to 10s
  for (let s = 1; s <= 10; s++) {
    tracker.update({ track: t1, positionSec: s, isPlaying: true, nowMs: 1000 + s * 1000 });
  }
  assert.equal(tracker.currentSegmentSeconds, 10);

  // Pause for 5s -> flushes accumulated 10s immediately on playing -> paused transition
  tracker.update({ track: t1, positionSec: 10, isPlaying: false, nowMs: 16000 });
  tracker.update({ track: t1, positionSec: 10, isPlaying: false, nowMs: 20000 });
  assert.equal(segments.length, 1);
  assert.equal(segments[0].listened_seconds, 10);
  assert.equal(tracker.currentSegmentSeconds, 0);

  // Resume & buffering stall (delta === 0 while playing) -> must not accumulate
  tracker.update({ track: t1, positionSec: 10, isPlaying: true, nowMs: 21000 });
  assert.equal(tracker.currentSegmentSeconds, 0);

  // 1s normal play
  tracker.update({ track: t1, positionSec: 11, isPlaying: true, nowMs: 22000 });
  assert.equal(tracker.currentSegmentSeconds, 1);

  // Seek forward to 90s (delta = 79 > 2.5s) -> must not credit 79s
  tracker.update({ track: t1, positionSec: 90, isPlaying: true, nowMs: 23000 });
  assert.equal(tracker.currentSegmentSeconds, 1);

  // Seek backward (Previous restart to 0s, delta < 0) -> must not credit
  tracker.update({ track: t1, positionSec: 0, isPlaying: true, nowMs: 24000 });
  assert.equal(tracker.currentSegmentSeconds, 1);

  // AutoMix / Next switch to t2 -> flushes t1's remaining 1s once, starts t2 cleanly
  tracker.update({ track: t2, positionSec: 0, isPlaying: true, nowMs: 25000 });
  assert.equal(segments.length, 2);
  assert.equal(segments[1].track_id, 't1');
  assert.equal(segments[1].listened_seconds, 1);
  assert.equal(tracker.currentSegmentSeconds, 0);
});

test('CloudStatsSync persists offline queue across restarts and handles retries/idempotency', async () => {
  const storage = makeStorage();
  const seenIds = new Set();
  let serverSeconds = 0;
  let shouldFail = true;

  const transport = {
    ingestEvents: async (_deviceId, events) => {
      if (shouldFail) return null;
      let added = 0;
      let inserted = 0;
      for (const e of events) {
        if (!seenIds.has(e.client_event_id)) {
          seenIds.add(e.client_event_id);
          added += e.listened_seconds;
          inserted += 1;
        }
      }
      serverSeconds += added;
      return {
        inserted_count: inserted,
        added_seconds: added,
        total_seconds: serverSeconds,
        total_minutes: Math.floor(serverSeconds / 60),
        total_plays: seenIds.size,
      };
    },
    migrateLegacy: async () => null,
    fetchStats: async () => null,
  };

  const sync1 = new CloudStatsSync({
    userId: 'user-1',
    deviceId: 'dev-a',
    transport,
    storage,
  });

  sync1.enqueue({
    client_event_id: 'dev-a:1000:1',
    track_id: 't1',
    track_title: 'T1',
    artist_name: 'A1',
    source: 'yandex',
    listened_seconds: 120,
    played_at: '2026-12-31T12:00:00.000Z',
  });
  // Duplicate enqueue must be ignored
  sync1.enqueue({
    client_event_id: 'dev-a:1000:1',
    track_id: 't1',
    track_title: 'T1',
    artist_name: 'A1',
    source: 'yandex',
    listened_seconds: 120,
    played_at: '2026-12-31T12:00:00.000Z',
  });
  assert.equal(sync1.getPendingCount(), 1);

  // Offline / server error -> stays in queue, sets backoff
  const ok1 = await sync1.flushNow({ nowMs: 1000 });
  assert.equal(ok1, false);
  assert.equal(sync1.getPendingCount(), 1);
  // Respects backoff if called 5s later without force
  const okBackoff = await sync1.flushNow({ nowMs: 6000 });
  assert.equal(okBackoff, false);

  // Simulate app restart with same storage
  const sync2 = new CloudStatsSync({
    userId: 'user-1',
    deviceId: 'dev-a',
    transport,
    storage,
  });
  assert.equal(sync2.getPendingCount(), 1);
  assert.equal(sync2.getPendingSeconds(), 120);

  // Network recovers
  shouldFail = false;
  const ok2 = await sync2.flushNow({ force: true, nowMs: 50000 });
  assert.equal(ok2, true);
  assert.equal(sync2.getPendingCount(), 0);
  assert.equal(serverSeconds, 120);
});

test('CloudStatsSync performs safe one-time legacy migration (238h+ preserved, no double-counting)', async () => {
  const storage = makeStorage();
  let migrateCalls = 0;
  let serverTotalSeconds = 0;
  let migratedId = null;

  const transport = {
    ingestEvents: async () => null,
    migrateLegacy: async (migrationId, _deviceId, legacySeconds) => {
      migrateCalls += 1;
      if (migratedId !== null) {
        return {
          already_migrated: true,
          total_seconds: serverTotalSeconds,
          total_minutes: Math.floor(serverTotalSeconds / 60),
          legacy_migrated_seconds: legacySeconds,
        };
      }
      migratedId = migrationId;
      serverTotalSeconds = Math.max(serverTotalSeconds, legacySeconds);
      return {
        already_migrated: false,
        total_seconds: serverTotalSeconds,
        total_minutes: Math.floor(serverTotalSeconds / 60),
        legacy_migrated_seconds: legacySeconds,
      };
    },
    fetchStats: async () => null,
  };

  const sync = new CloudStatsSync({
    userId: 'user-238h',
    deviceId: 'dev-desktop',
    transport,
    storage,
  });

  // 238h 32m = 14312 min = 858,720 sec
  await sync.ensureLegacyMigration(858720, 3500);
  assert.equal(migrateCalls, 1);
  assert.equal(serverTotalSeconds, 858720);
  assert.equal(sync.getMigrationState()?.completed, true);
  assert.ok(storage.getItem('flowly_legacy_stats_backup_v1:user-238h'));

  // Repeated migration call must be a no-op locally AND idempotent on server
  await sync.ensureLegacyMigration(858720, 3500);
  assert.equal(migrateCalls, 1);
  assert.equal(serverTotalSeconds, 858720);
});
