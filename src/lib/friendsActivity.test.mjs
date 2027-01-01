import test from 'node:test';
import assert from 'node:assert/strict';
import {
  FriendsActivityManager,
  formatRelativeListenTime,
  sanitizePublicArtwork,
  sortFriendsActivity,
} from './friendsActivity.ts';

function makeStorage() {
  const m = new Map();
  return {
    getItem: (k) => m.get(k) ?? null,
    setItem: (k, v) => m.set(k, v),
  };
}

function makeTrack(overrides = {}) {
  return {
    id: 'tr-1',
    title: 'Midnight',
    artist: 'Artist',
    album: 'Album',
    duration: 180,
    source: 'yandex',
    artwork: 'https://cdn.example.com/art.jpg',
    explicit: false,
    ...overrides,
  };
}

test('FriendsActivityManager defaults to opt-in false and does not broadcast without consent', async () => {
  const calls = [];
  const mgr = new FriendsActivityManager({
    supabaseUrl: 'https://test.supabase.co',
    supabaseAnonKey: 'anon',
    realtimeWsUrl: 'wss://test.supabase.co/realtime/v1/websocket',
    storage: makeStorage(),
    fetchFn: async (url, init) => {
      calls.push({ url: String(url), body: init?.body ? JSON.parse(String(init.body)) : null });
      return new Response(JSON.stringify([]), { status: 200 });
    },
    wsFactory: () => ({
      readyState: 1,
      send() {},
      close() {},
      onopen: null,
      onmessage: null,
      onerror: null,
      onclose: null,
    }),
  });

  assert.deepEqual(mgr.getPrivacy(), { shareNowPlaying: false, shareLastTrack: false });
  await mgr.setSession({
    access_token: 'tok-1',
    refresh_token: 'ref-1',
    expires_at: 9999999999,
    user: { id: 'u1' },
  });
  await mgr.notifyPlaybackEvent({ reason: 'track_change', track: makeTrack(), isPlaying: true });
  assert.equal(
    calls.some((c) => c.url.includes('upsert_friend_activity')),
    false,
  );
  mgr.dispose();
});

test('FriendsActivityManager sanitizes local paths, deduplicates states, and updates via Realtime', async () => {
  const rpcCalls = [];
  let wsInstance = null;
  let latestFriends = [];

  const mgr = new FriendsActivityManager({
    supabaseUrl: 'https://test.supabase.co',
    supabaseAnonKey: 'anon',
    realtimeWsUrl: 'wss://test.supabase.co/realtime/v1/websocket',
    storage: makeStorage(),
    sessionId: 'sess-a',
    onFriendsChange: (list) => {
      latestFriends = list;
    },
    fetchFn: async (url, init) => {
      const u = String(url);
      const body = init?.body ? JSON.parse(String(init.body)) : null;
      rpcCalls.push({ url: u, body });
      if (u.endsWith('get_friends_activity')) {
        return new Response(
          JSON.stringify([
            {
              user_id: 'f1',
              username: 'bob',
              tag: '0002',
              avatar_url: null,
              track_id: 't-old',
              source: 'yandex',
              title: 'Old Song',
              artist: 'Old Artist',
              artwork: null,
              is_playing: false,
              updated_at: '2026-12-31T10:00:00.000Z',
              last_played_at: '2026-12-31T10:00:00.000Z',
            },
          ]),
          { status: 200 },
        );
      }
      return new Response(JSON.stringify({ ok: true }), { status: 200 });
    },
    wsFactory: () => {
      wsInstance = {
        readyState: 1,
        sent: [],
        closed: false,
        send(d) {
          this.sent.push(JSON.parse(d));
        },
        close() {
          this.closed = true;
        },
        onopen: null,
        onmessage: null,
        onerror: null,
        onclose: null,
      };
      return wsInstance;
    },
  });

  await mgr.setSession({
    access_token: 'tok-1',
    refresh_token: 'ref-1',
    expires_at: 9999999999,
    user: { id: 'u1' },
  });
  await mgr.updatePrivacy({ shareNowPlaying: true, shareLastTrack: true });

  // Local track must never leak file path or file:// artwork
  await mgr.notifyPlaybackEvent({
    reason: 'track_change',
    track: makeTrack({
      id: 'C:\\Users\\Secret\\song.mp3',
      source: 'local',
      artwork: 'file:///C:/Users/Secret/cover.jpg',
    }),
    isPlaying: true,
  });

  const upsert = rpcCalls.find((c) => c.url.endsWith('upsert_friend_activity'));
  assert.ok(upsert);
  assert.equal(upsert.body.p_artwork, null);
  assert.ok(upsert.body.p_track_id.startsWith('local:'));

  // Realtime update promotes friend to active playing
  wsInstance.onopen?.({});
  wsInstance.onmessage?.({
    data: JSON.stringify({
      event: 'postgres_changes',
      payload: {
        data: {
          type: 'UPDATE',
          record: {
            user_id: 'f1',
            track_id: 't-new',
            source: 'yandex',
            title: 'Live Song',
            artist: 'Live Artist',
            artwork: 'https://cdn.example.com/live.jpg',
            is_playing: true,
            updated_at: new Date().toISOString(),
            last_played_at: new Date().toISOString(),
          },
        },
      },
    }),
  });

  assert.equal(latestFriends[0].title, 'Live Song');
  assert.equal(latestFriends[0].isPlaying, true);

  // Logout closes Realtime WebSocket and clears friends
  await mgr.setSession(null);
  assert.equal(wsInstance.closed, true);
  assert.equal(latestFriends.length, 0);
  mgr.dispose();
});

test('sortFriendsActivity puts live friends first and formatRelativeListenTime formats cleanly', () => {
  const now = Date.parse('2026-12-31T12:00:00.000Z');
  const sorted = sortFriendsActivity(
    [
      {
        userId: '1',
        username: 'anna',
        tag: '1',
        avatarUrl: null,
        trackId: 'a',
        source: 'yandex',
        title: 'A',
        artist: 'A',
        artwork: null,
        isPlaying: false,
        updatedAt: '2026-12-31T11:55:00.000Z',
        lastPlayedAt: '2026-12-31T11:55:00.000Z',
      },
      {
        userId: '2',
        username: 'boris',
        tag: '2',
        avatarUrl: null,
        trackId: 'b',
        source: 'yandex',
        title: 'B',
        artist: 'B',
        artwork: null,
        isPlaying: true,
        updatedAt: '2026-12-31T11:59:00.000Z',
        lastPlayedAt: '2026-12-31T11:59:00.000Z',
      },
    ],
    now,
  );
  assert.equal(sorted[0].userId, '2');
  assert.equal(formatRelativeListenTime('2026-12-31T11:55:00.000Z', now), '5 мин назад');
  assert.equal(sanitizePublicArtwork('file:///C:/a.png'), null);
  assert.equal(sanitizePublicArtwork('https://example.com/a.png'), 'https://example.com/a.png');
});

test('isFriendOnline detects presence even when track is hidden, and setSession replays startup playback', async () => {
  const mod = await import('./friendsActivity.ts');
  const { FriendsActivityManager, isFriendOnline } = mod;

  assert.equal(
    isFriendOnline({
      isOnline: true,
      isPlaying: false,
      trackId: null,
      updatedAt: null,
    }),
    true,
  );
  assert.equal(
    isFriendOnline({
      isOnline: false,
      isPlaying: false,
      trackId: null,
      updatedAt: null,
    }),
    false,
  );

  const rpcCalls = [];
  const fetchMock = async (url, init) => {
    const name = String(url).split('/rpc/')[1] ?? '';
    const body = init?.body ? JSON.parse(init.body) : {};
    rpcCalls.push({ name, body });
    if (name === 'get_my_friends_privacy') {
      return {
        ok: true,
        status: 200,
        json: async () => ({
          share_now_playing: true,
          share_last_track: true,
          updated_at: '2026-12-31T12:00:00.000Z',
        }),
      };
    }
    if (name === 'get_friends_activity') {
      return { ok: true, status: 200, json: async () => [] };
    }
    return { ok: true, status: 204, json: async () => null };
  };

  const mgr = new FriendsActivityManager({
    supabaseUrl: 'https://example.supabase.co',
    supabaseAnonKey: 'anon',
    fetchFn: fetchMock,
  });

  // Playback started before restoreSession() resolved
  await mgr.notifyPlaybackEvent({
    reason: 'track_change',
    track: { id: 't-startup', source: 'yandex', title: 'Track', artist: 'Artist', duration: 180 },
    isPlaying: true,
  });
  assert.equal(rpcCalls.filter((c) => c.name === 'upsert_friend_activity').length, 0);

  await mgr.setSession({
    access_token: 'tok-1',
    refresh_token: 'ref-1',
    expires_at: Math.floor(Date.now() / 1000) + 3600,
    user: { id: 'u-1' },
  });

  const upserts = rpcCalls.filter((c) => c.name === 'upsert_friend_activity');
  assert.equal(upserts.length, 1);
  assert.equal(upserts[0].body.p_track_id, 't-startup');
  assert.equal(upserts[0].body.p_is_playing, true);
  mgr.dispose();
});
