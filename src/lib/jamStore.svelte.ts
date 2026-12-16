import * as api from './api';
import { audioEngine } from './audioEngine';
import { markJamUsedForBadge } from './badges';
import {
  buildBlendedQueue,
  trackMatchKey,
  type BlendedTrack,
  type JamChatMessage,
  type JamMember,
  type JamRoomState,
} from './jamRoom';
import {
  ClockSampler,
  DRIFT_LIMIT,
  HEARTBEAT_MS,
  PUSH_DEBOUNCE,
  RESEND_MS,
  buildState,
  expectedPosition,
  findStartIndex,
  type JamStatePayload,
  type JamSyncPayload,
} from './jamSync';
import {
  lanApi,
  onRelayClosed,
  onRelayJoined,
  onRelayMessage,
  onRelayStatus,
  onTogetherClosed,
  onTogetherJoined,
  onTogetherMessage,
  onTogetherStatus,
  relayApi,
  wsRelay,
  type RelayStatus,
  type TogetherStatus,
} from './jamTransport';
import type { PlayerState, SourceStatus, Track } from './types';

export interface JamReactionToast {
  id: string;
  emoji: string;
  senderName: string;
}

export interface JamStoreDeps {
  getPlayer: () => PlayerState;
  setPlayer: (next: PlayerState) => void;
  applyStatePreservingPosition: (next: PlayerState) => void;
  getActiveAudio: () => HTMLAudioElement | null;
  getSources: () => SourceStatus[];
  getUsername: () => string | undefined;
  setPlaySource: (s: string | null) => void;
  setWaveActive: (v: boolean) => void;
  isAdvanceInFlight: () => boolean;
}

const JAM_SESSION_KEY = 'flowly_jam_session_v1';

interface SavedJamSession {
  isHost: boolean;
  transport: 'ws' | 'mashiro' | 'lan';
  addr: string;
  invite: string;
  name: string;
  lanPort: number;
  updatedAt: number;
}

function saveJamSession(s: SavedJamSession) {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(JAM_SESSION_KEY, JSON.stringify(s));
    }
  } catch {
    // ignore
  }
}

function loadJamSession(): SavedJamSession | null {
  try {
    if (typeof localStorage === 'undefined') return null;
    const raw = localStorage.getItem(JAM_SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as SavedJamSession;
    if (!parsed || typeof parsed.invite !== 'string' || !parsed.name) return null;
    if (Date.now() - (parsed.updatedAt || 0) > 12 * 3600 * 1000) return null;
    return parsed;
  } catch {
    return null;
  }
}

function clearJamSession() {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.removeItem(JAM_SESSION_KEY);
    }
  } catch {
    // ignore
  }
}

export function createJamStore(deps: JamStoreDeps) {
  let room = $state<JamRoomState>({
    roomCode: '',
    myId:
      typeof crypto !== 'undefined' && crypto.randomUUID
        ? crypto.randomUUID()
        : `u-${Date.now()}`,
    isHost: false,
    connected: false,
    isPrivate: false,
    roomTitle: '',
    members: [],
    queue: [],
    currentTrack: null,
    isPlaying: false,
    positionSec: 0,
    skipVotes: [],
    statusText: '',
  });

  let transportKind = $state<'ws' | 'mashiro' | 'lan'>('ws');
  const clockSampler = new ClockSampler();
  let serverAddr = $state('');
  let invite = $state(
    (typeof localStorage !== 'undefined' && localStorage.getItem('flowly_jam_invite')) || '',
  );
  let reactions = $state<JamReactionToast[]>([]);

  let lanPort = 7331;
  let lanTarget = '';
  const memberMap = new Map<string, JamMember>();
  const playedKeys = new Set<string>();
  const waiting = new Map<string, string>();

  let applying = false;
  let expectedClose = false;
  let holding = false;
  let resumeAfterHold = false;
  let lastPushMs = 0;
  let lastReady: boolean | null = null;
  let lastState: JamStatePayload | null = null;
  let syncTimer: ReturnType<typeof setInterval> | null = null;
  let pushTimer: ReturnType<typeof setTimeout> | null = null;
  let refillBusy = false;
  let listenersBound = false;

  function sendMsg(payload: JamSyncPayload | Record<string, unknown>) {
    if (transportKind === 'ws') {
      wsRelay.send(payload as Record<string, unknown>);
    } else if (transportKind === 'mashiro') {
      void relayApi.send(payload).catch(() => {});
    } else {
      void lanApi.send(payload).catch(() => {});
    }
  }

  async function playLocally(track: Track, shouldPlay: boolean, posSec = 0) {
    await audioEngine.resume();
    const jamQueueTracks = room.queue.map((q) => q.track);
    const queueTracks = jamQueueTracks.length > 0 ? jamQueueTracks : deps.getPlayer().queue;
    let targetTrack = track;
    const isSrcConnected = deps
      .getSources()
      .some((s) => s.source === track.source && s.auth.connected);
    if (!isSrcConnected) {
      try {
        const res = await api.searchGrouped(`${track.artist} ${track.title}`, null);
        const alt = res.flatMap((g) => g.tracks)[0];
        if (alt) targetTrack = alt;
      } catch {
        // fallback to original track
      }
    }
    deps.setWaveActive(false);
    const nextPlayer = await api.playTrack(
      targetTrack,
      queueTracks.length > 0 ? queueTracks : [targetTrack],
      { kind: 'together', room_id: room.roomCode || 'room' },
    );
    deps.setPlayer(nextPlayer);
    if (!shouldPlay && nextPlayer.is_playing) {
      deps.applyStatePreservingPosition(await api.togglePlayback());
    }
    if (posSec > 2) {
      const cur = deps.getActiveAudio();
      if (cur) cur.currentTime = posSec;
      const p = deps.getPlayer();
      deps.setPlayer({ ...p, position_sec: Math.floor(posSec) });
    }
  }

  function pushState(withQueue = true) {
    if (!room.isHost || !room.connected) return;
    lastPushMs = Date.now();
    const player = deps.getPlayer();
    sendMsg(
      buildState(
        {
          currentTrack: room.currentTrack,
          queue: room.queue.map((q) => q.track),
          positionSec: deps.getActiveAudio()?.currentTime ?? player.position_sec,
          isPlaying: player.is_playing,
        },
        withQueue,
        clockSampler.offsetMs(),
      ),
    );
  }

  function schedulePush() {
    if (!room.connected || !room.isHost || applying || deps.isAdvanceInFlight()) return;
    if (pushTimer) clearTimeout(pushTimer);
    pushTimer = setTimeout(() => pushState(false), PUSH_DEBOUNCE);
  }

  function setWaiting(memberId: string, nick: string, isWaiting: boolean) {
    if (isWaiting) waiting.set(memberId, nick);
    else waiting.delete(memberId);

    const player = deps.getPlayer();
    if (waiting.size > 0 && !holding) {
      holding = true;
      resumeAfterHold = player.is_playing;
      void (async () => {
        if (deps.getPlayer().is_playing) {
          deps.applyStatePreservingPosition(await api.togglePlayback());
        }
        pushState(false);
      })();
      room.statusText = `Ждём загрузку у ${nick}`;
    } else if (waiting.size === 0 && holding) {
      holding = false;
      void (async () => {
        if (resumeAfterHold && !deps.getPlayer().is_playing) {
          deps.applyStatePreservingPosition(await api.togglePlayback());
        }
        pushState(false);
      })();
      room.statusText = 'Все загрузились, продолжаем';
    }
  }

  function reportReady() {
    if (room.isHost || !room.connected) return;
    const player = deps.getPlayer();
    const targetId = lastState?.trackId ?? null;
    const ready =
      player.current_track?.id === targetId &&
      Boolean(lastState?.paused || player.is_playing);
    if (lastReady === ready) return;
    lastReady = ready;
    sendMsg({ kind: 'ready', trackId: targetId, ready });
  }

  async function receiveState(payload: JamStatePayload) {
    if (applying || !payload.trackId) return;
    lastState = payload;
    applying = true;
    try {
      const target = expectedPosition(payload, clockSampler.offsetMs());
      if (payload.track) {
        room.currentTrack = payload.track;
      }
      room.isPlaying = !payload.paused;
      room.positionSec = target;

      const player = deps.getPlayer();
      if (payload.queue.length > 0) {
        room.queue = payload.queue.map(
          (t) =>
            ({ track: t, reason: 'Из очереди хоста', matchCount: 1, score: 0 }) as BlendedTrack,
        );
      }
      if (player.current_track?.id !== payload.trackId) {
        lastReady = null;
        room.syncStatus = 'catching-up';
        const queueTracks = room.queue.map((q) => q.track);
        const startIdx = findStartIndex(queueTracks, payload.index, payload.trackId);
        const startTrack = payload.track ?? queueTracks[startIdx];
        if (startTrack) {
          room.currentTrack = startTrack;
          await playLocally(startTrack, !payload.paused, target);
        }
      } else {
        if (Math.abs(player.position_sec - target) > DRIFT_LIMIT) {
          const cur = deps.getActiveAudio();
          if (cur) cur.currentTime = target;
          deps.setPlayer({ ...deps.getPlayer(), position_sec: Math.floor(target) });
        }
        if (payload.paused === deps.getPlayer().is_playing) {
          deps.applyStatePreservingPosition(await api.togglePlayback());
        }
      }
      room.isPlaying = deps.getPlayer().is_playing;
      room.syncStatus = 'synced';
    } catch (e) {
      console.error('[jam] не удалось синхронизироваться:', e);
    } finally {
      applying = false;
    }
    reportReady();
  }

  async function refillQueueIfNeeded(force = false) {
    if (!room.connected || !room.isHost || refillBusy) return;
    const curIdx = room.currentTrack
      ? room.queue.findIndex((q) => q.track.id === room.currentTrack?.id)
      : -1;
    const remaining = curIdx >= 0 ? room.queue.length - 1 - curIdx : room.queue.length;
    if (!force && remaining > 8) return;

    refillBusy = true;
    try {
      const existingKeys = new Set(room.queue.map((q) => trackMatchKey(q.track)));
      const excludeKeys = new Set<string>([...existingKeys, ...playedKeys]);

      // 1. Сначала берём ещё не проигранные треки из вкусов участников (честно 50/50)
      let picked: BlendedTrack[] = buildBlendedQueue(room.members, 30, excludeKeys, true);

      // 2. Если треки участников закончились — добираем по разным артистам (макс. 2 трека на артиста)
      if (picked.length < 12) {
        const seeds = new Set<string>();
        for (const m of room.members) {
          const shuffled = [...m.tracks].sort(() => Math.random() - 0.5);
          for (const sample of shuffled.slice(0, 6)) {
            const art = sample?.artist?.split(/[,&]/)[0]?.trim();
            if (art && art.length >= 2) seeds.add(art);
          }
        }
        const seedList = [...seeds].sort(() => Math.random() - 0.5).slice(0, 8);
        const fresh: BlendedTrack[] = [];
        for (const seed of seedList) {
          const grouped = await api.searchGrouped(seed, null).catch(() => []);
          let perSeed = 0;
          const seedLower = seed.toLowerCase();
          for (const g of grouped) {
            for (const tr of g.tracks) {
              if (perSeed >= 2) break;
              const k = trackMatchKey(tr);
              if (excludeKeys.has(k)) continue;
              const titleLower = tr.title.toLowerCase();
              if (/slowed|speed\s*up|bass\s*boost|reverb/i.test(titleLower)) continue;
              if (!tr.artist.toLowerCase().includes(seedLower)) continue;
              excludeKeys.add(k);
              perSeed += 1;
              fresh.push({
                track: tr,
                reason: `Бесконечный Jam · ${seed}`,
                matchCount: 1,
                score: 50 + Math.random() * 20,
              });
            }
            if (perSeed >= 2) break;
          }
        }
        picked = [...picked, ...fresh.sort(() => Math.random() - 0.5)].slice(0, 28);
      }

      if (picked.length > 0) {
        const baseQueue = curIdx > 15 ? room.queue.slice(curIdx - 5) : room.queue;
        room.queue = [...baseQueue, ...picked];
        pushState(true);
      }
    } finally {
      refillBusy = false;
    }
  }

  async function advanceNext() {
    if (room.queue.length === 0) return;
    let curIdx = room.currentTrack
      ? room.queue.findIndex((q) => q.track.id === room.currentTrack?.id)
      : -1;
    if (curIdx + 1 >= room.queue.length) {
      await refillQueueIfNeeded(true);
      curIdx = room.currentTrack
        ? room.queue.findIndex((q) => q.track.id === room.currentTrack?.id)
        : -1;
    }
    const nextItem =
      curIdx >= 0 && curIdx + 1 < room.queue.length
        ? room.queue[curIdx + 1]
        : room.queue[0];
    if (!nextItem) return;
    if (room.currentTrack) playedKeys.add(trackMatchKey(room.currentTrack));
    playedKeys.add(trackMatchKey(nextItem.track));
    if (playedKeys.size > 400) playedKeys.clear();
    room.currentTrack = nextItem.track;
    room.isPlaying = true;
    room.positionSec = 0;
    room.skipVotes = [];
    await playLocally(nextItem.track, true, 0);
    pushState(true);
    void refillQueueIfNeeded();
  }

  function applyTransportStatus(st: {
    connected: boolean;
    isHost: boolean;
    selfId: number;
    room: string;
    host?: number;
    peers: { id: number; nick: string }[];
  }) {
    if (!st.connected) return;
    room.connected = true;
    if (!room.roomCode && transportKind === 'mashiro' && invite) {
      room.roomCode = invite;
    }
    room.isHost = st.isHost;
    room.myId = String(st.selfId);

    const hostId = st.host ?? st.selfId;
    if (st.peers.length > 0) {
      const nextMembers: JamMember[] = [];
      for (const p of st.peers) {
        const id = String(p.id);
        const existing = memberMap.get(id);
        const member: JamMember = {
          id,
          name: p.nick,
          isHost: p.id === hostId,
          tasteLabel: existing?.tasteLabel ?? (p.id === hostId ? 'хост' : 'участник'),
          trackCount: existing?.trackCount ?? 0,
          tracks: existing?.tracks ?? [],
        };
        memberMap.set(id, member);
        nextMembers.push(member);
      }
      room.members = nextMembers;
    } else if (room.members.length === 0) {
      const selfMember = memberMap.get(room.myId);
      if (selfMember) room.members = [selfMember];
    }
  }

  function handleTransportMessage(m: { from: number; nick: string; payload: JamSyncPayload | null }) {
    const raw = m.payload as unknown;
    if (!raw || typeof raw !== 'object') return;
    const payload = (
      'kind' in raw
        ? raw
        : 'payload' in raw && raw.payload && typeof raw.payload === 'object'
          ? raw.payload
          : raw
    ) as JamSyncPayload;
    if (!payload || !('kind' in payload)) return;

    if (payload.kind === 'state') {
      if (!room.isHost) void receiveState(payload);
      return;
    }
    if (payload.kind === 'ready') {
      if (room.isHost) setWaiting(String(m.from), m.nick, !payload.ready);
      return;
    }
    if (payload.kind === 'taste') {
      const senderId = String(m.from);
      const prev = memberMap.get(senderId);
      const updated: JamMember = {
        id: senderId,
        name: prev?.name || m.nick,
        isHost: prev?.isHost ?? false,
        tasteLabel: payload.tasteLabel,
        trackCount: payload.trackCount,
        tracks: payload.tracks ?? [],
      };
      memberMap.set(senderId, updated);
      room.members = room.members.map((mem) => (mem.id === senderId ? updated : mem));
      if (room.isHost && updated.tracks.length > 0) {
        const currentKey = room.currentTrack ? trackMatchKey(room.currentTrack) : null;
        const exclude = currentKey ? new Set([currentKey]) : undefined;
        const blended = buildBlendedQueue([...memberMap.values()], 120, exclude, true);
        if (blended.length > 0) {
          room.queue = room.currentTrack
            ? [{ track: room.currentTrack, reason: 'Сейчас играет', matchCount: 1, score: 999 }, ...blended]
            : blended;
          room.statusText = `Микс обновлён с треками ${updated.name}`;
          pushState(true);
        }
      }
      return;
    }
    if (payload.kind === 'skip_vote') {
      if (!room.isHost) return;
      const voterId = String(m.from);
      if (!room.skipVotes.includes(voterId)) {
        room.skipVotes = [...room.skipVotes, voterId];
      }
      const needed = Math.max(1, Math.ceil(room.members.length / 2));
      if (room.skipVotes.length >= needed) {
        advanceNext();
      } else {
        room.statusText = `Голоса за пропуск: ${room.skipVotes.length}/${needed}`;
      }
      return;
    }
    if (payload.kind === 'react') {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      reactions = [...reactions.slice(-5), { id, emoji: payload.emoji, senderName: m.nick }];
      setTimeout(() => {
        reactions = reactions.filter((r) => r.id !== id);
      }, 2400);
      return;
    }
    if (payload.kind === 'note') {
      if (payload.text.includes('Хост закрыл комнату')) {
        leaveRoom();
        return;
      }
      const msg: JamChatMessage = {
        id: `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
        senderId: String(m.from),
        senderName: m.nick,
        text: payload.text,
        ts: Date.now(),
      };
      room.chat = [...(room.chat ?? []).slice(-49), msg];
    }
  }

  function bindListeners() {
    if (listenersBound) return;
    listenersBound = true;
    void onRelayMessage((m) => handleTransportMessage(m));
    void onTogetherMessage((m) => handleTransportMessage(m));
    void onRelayStatus((st) =>
      applyTransportStatus({
        connected: st.connected,
        isHost: st.selfId !== 0 && st.selfId === st.host,
        selfId: st.selfId,
        room: st.room,
        host: st.host,
        peers: st.peers,
      }),
    );
    void onTogetherStatus((st) =>
      applyTransportStatus({
        connected: st.mode !== 'off',
        isHost: st.mode === 'host',
        selfId: st.selfId,
        room: lanTarget || `:${st.port}`,
        host: 0,
        peers: st.peers,
      }),
    );
    void onRelayJoined(() => {
      if (room.isHost) pushState(true);
    });
    void onTogetherJoined(() => {
      if (room.isHost) pushState(true);
    });
    void onRelayClosed(({ reason }) => {
      room.connected = false;
      if (expectedClose) {
        expectedClose = false;
        return;
      }
      room.statusText = reason?.includes('10053')
        ? 'Связь с релеем прервана (релей остановлен или недоступен)'
        : reason?.includes('10060') || reason?.includes('не ответил')
          ? 'Нет ответа от сервера (таймаут): проверь строку приглашения, интернет/туннель или что у хоста открыт порт'
          : reason || 'Связь с релеем прервана';
    });
    void onTogetherClosed(({ reason }) => {
      room.connected = false;
      if (expectedClose) {
        expectedClose = false;
        return;
      }
      room.statusText = reason?.includes('10053')
        ? 'Связь прервана (хост недоступен)'
        : reason || 'Связь прервана';
    });
  }

  function waitForRelayConnection(timeoutMs = 12000): Promise<RelayStatus> {
    return new Promise((resolve, reject) => {
      let settled = false;
      let unlistenStatus: (() => void) | null = null;
      let unlistenClosed: (() => void) | null = null;

      const cleanup = () => {
        if (unlistenStatus) {
          unlistenStatus();
          unlistenStatus = null;
        }
        if (unlistenClosed) {
          unlistenClosed();
          unlistenClosed = null;
        }
        clearTimeout(timer);
      };

      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        cleanup();
        void relayApi.leave().catch(() => {});
        reject(new Error('Сервер не ответил вовремя'));
      }, timeoutMs);

      void onRelayStatus((st) => {
        if (settled || !st.connected) return;
        settled = true;
        cleanup();
        resolve(st);
      }).then((fn) => {
        if (settled) fn();
        else unlistenStatus = fn;
      });

      void onRelayClosed(({ reason }) => {
        if (settled) return;
        settled = true;
        cleanup();
        reject(new Error(reason || 'Не удалось подключиться к релею'));
      }).then((fn) => {
        if (settled) fn();
        else unlistenClosed = fn;
      });
    });
  }

  async function connect(code: string, isHost: boolean, name: string, tracks: Track[]) {
    markJamUsedForBadge();
    expectedClose = false;
    deps.setPlaySource(null);
    memberMap.clear();
    const hostSample = isHost && tracks.length > 80 ? tracks.slice(0, 80) : tracks;
    const initialMember: JamMember = {
      id: '0',
      name,
      isHost,
      tasteLabel: isHost ? 'хост' : 'участник',
      trackCount: tracks.length,
      tracks: hostSample,
    };
    room = {
      ...room,
      roomCode: code,
      isHost,
      connected: false,
      members: [initialMember],
      queue: isHost
        ? hostSample.map((t) => ({ track: t, reason: 'Очередь хоста', matchCount: 1, score: 0 }))
        : [],
      currentTrack: null,
      isPlaying: false,
      positionSec: 0,
      skipVotes: [],
      chat: [],
      statusText: 'Подключение...',
    };

    if (transportKind === 'ws') {
      clockSampler.reset();
      try {
        const { peerId } = await wsRelay.connect(serverAddr, code, name, {
          onClockSample: (c0, s, c1) => clockSampler.push(c0, s, c1),
          onMessage: (from, nick, rawPayload) => {
            if (rawPayload && typeof rawPayload === 'object' && (rawPayload as { kind?: string }).kind === 'hello') {
              const peerKey = String(from);
              if (!memberMap.has(peerKey)) {
                const newMember: JamMember = {
                  id: peerKey,
                  name: nick || 'Участник',
                  isHost: false,
                  tasteLabel: '',
                  trackCount: 0,
                  tracks: [],
                };
                memberMap.set(peerKey, newMember);
                room.members = [...memberMap.values()];
              }
              if (room.isHost) {
                pushState(true);
              }
              return;
            }
            handleTransportMessage({
              from: from as unknown as number,
              nick,
              payload: rawPayload as JamSyncPayload | null,
            });
          },
          onPeerLeft: (peerId) => {
            memberMap.delete(peerId);
            waiting.delete(peerId);
            room.members = [...memberMap.values()];
          },
          onClosed: () => {
            if (!expectedClose) {
              room.connected = false;
              room.statusText = 'Соединение с релеем потеряно';
            }
          },
        });
        room.myId = peerId;
        room.roomCode = code;
        room.isHost = isHost;
        room.connected = true;
        memberMap.set(peerId, { ...initialMember, id: peerId });
        room.members = [...memberMap.values()];
        room.statusText = isHost ? 'Комната создана (Relay)' : 'Подключено к релею';
      } catch (e) {
        const raw = e instanceof Error ? e.message : String(e);
        room.connected = false;
        room.statusText = `Ошибка подключения к релею: ${raw}`;
        return;
      }
    } else if (transportKind === 'mashiro') {
      const hasSeed = await relayApi.seedExists();
      if (!hasSeed) {
        await relayApi.seedNew(12);
      }
      let status: RelayStatus;
      try {
        const readyPromise = waitForRelayConnection();
        const initial = isHost
          ? await relayApi.create(serverAddr, name, invite || undefined)
          : await relayApi.join(serverAddr, name, invite);
        status = initial.connected ? initial : await readyPromise;
      } catch (e) {
        const raw = e instanceof Error ? e.message : String(e);
        room.connected = false;
        room.statusText = /не удалось подключиться|связь оборвалась|не ответил вовремя/i.test(raw)
          ? 'Не достучались до сервера: проверь строку приглашения и что хост держит комнату открытой'
          : `Ошибка подключения: ${raw}`;
        return;
      }
      memberMap.set(String(status.selfId), { ...initialMember, id: String(status.selfId) });
      applyTransportStatus({
        connected: true,
        isHost: status.selfId !== 0 && status.selfId === status.host,
        selfId: status.selfId,
        room: status.room,
        host: status.host,
        peers: status.peers,
      });
      room.statusText = isHost ? 'Комната создана' : 'Подключено к релею';
    } else {
      let status: TogetherStatus;
      try {
        status = isHost
          ? await lanApi.host(name, lanPort)
          : await lanApi.join(lanTarget || code, name);
      } catch (e) {
        const raw = e instanceof Error ? e.message : String(e);
        room.connected = false;
        room.statusText = `Ошибка подключения: ${raw}`;
        return;
      }
      if (isHost) {
        room.roomCode = status.address ? `${status.address}:${status.port}` : `127.0.0.1:${status.port}`;
      }
      memberMap.set(String(status.selfId), { ...initialMember, id: String(status.selfId) });
      applyTransportStatus({
        connected: true,
        isHost: status.mode === 'host',
        selfId: status.selfId,
        room: lanTarget || `:${status.port}`,
        host: 0,
        peers: status.peers,
      });
      room.statusText = isHost ? 'Комната поднята в локальной сети' : 'Подключено к хосту';
    }

    if (isHost) {
      saveJamSession({
        isHost: true,
        transport: transportKind,
        addr: serverAddr || lanTarget,
        invite: invite || room.roomCode,
        name,
        lanPort,
        updatedAt: Date.now(),
      });
      const queueTracks = room.queue.map((q) => q.track);
      const first = queueTracks[0] ?? null;
      if (first) {
        room.currentTrack = first;
        room.isPlaying = true;
        void playLocally(first, true, 0).then(() => pushState(true));
      } else {
        pushState(false);
      }
    } else {
      saveJamSession({
        isHost: false,
        transport: transportKind,
        addr: serverAddr || lanTarget,
        invite: invite || room.roomCode,
        name,
        lanPort,
        updatedAt: Date.now(),
      });
      if (deps.getPlayer().is_playing) {
        void api.togglePlayback().then(deps.applyStatePreservingPosition).catch(() => {});
      }
      if (tracks.length > 0) {
        sendMsg({
          kind: 'taste',
          tasteLabel: 'участник',
          trackCount: tracks.length,
          tracks: tracks.slice(0, 80),
        });
      }
    }

    if (syncTimer === null) {
      syncTimer = setInterval(() => {
        if (!room.connected) return;
        if (room.isHost) {
          if (Date.now() - lastPushMs > RESEND_MS) pushState(false);
          return;
        }
        reportReady();
      }, HEARTBEAT_MS);
    }
  }

  async function createRoom(
    name: string,
    transport: 'ws' | 'mashiro' | 'lan',
    addr: string,
    nextInvite: string,
    port: number,
    tracks: Track[],
  ) {
    transportKind = transport;
    lanPort = port;
    if (transport === 'lan') {
      serverAddr = '';
      invite = '';
      lanTarget = '';
      void connect('', true, name, tracks);
      return;
    }

    serverAddr = addr;
    if (!nextInvite.trim()) {
      if (transport === 'ws') {
        const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
        nextInvite = Array.from({ length: 6 }, () =>
          chars[Math.floor(Math.random() * chars.length)],
        ).join('');
      } else {
        try {
          nextInvite = await relayApi.invite(true);
        } catch {
          try {
            nextInvite = await api.relayInviteNew();
          } catch {
            nextInvite = Array.from({ length: 4 }, () =>
              ['crisp', 'voyage', 'sample', 'fever', 'mimic', 'rally', 'gentle', 'orbit'][
                Math.floor(Math.random() * 8)
              ],
            ).join(' ');
          }
        }
      }
    }
    invite = nextInvite;
    if (typeof localStorage !== 'undefined') localStorage.setItem('flowly_jam_invite', nextInvite);
    void connect(nextInvite, true, name, tracks);
  }

  function joinRoom(
    target: string,
    name: string,
    transport: 'ws' | 'mashiro' | 'lan',
    nextInvite: string,
    port: number,
    tracks: Track[],
  ) {
    transportKind = transport;
    lanPort = port;
    if (transport === 'lan') {
      serverAddr = '';
      invite = '';
      lanTarget = target;
      void connect(target, false, name, tracks);
      return;
    }
    invite = nextInvite;
    if (typeof localStorage !== 'undefined') localStorage.setItem('flowly_jam_invite', nextInvite);
    lanTarget = '';
    serverAddr = target;
    void connect(invite, false, name, tracks);
  }

  function leaveRoom() {
    expectedClose = true;
    setTimeout(() => (expectedClose = false), 3000);
    clearJamSession();
    if (transportKind === 'ws') {
      wsRelay.disconnect();
      clockSampler.reset();
    } else if (transportKind === 'mashiro') {
      void relayApi.leave().catch(() => {});
    } else {
      void lanApi.leave().catch(() => {});
    }
    invite = '';
    if (typeof localStorage !== 'undefined') localStorage.removeItem('flowly_jam_invite');
    if (syncTimer) {
      clearInterval(syncTimer);
      syncTimer = null;
    }
    waiting.clear();
    holding = false;
    memberMap.clear();
    playedKeys.clear();
    reactions = [];
    room = {
      ...room,
      roomCode: '',
      isHost: false,
      connected: false,
      isPrivate: false,
      roomTitle: '',
      members: [],
      queue: [],
      currentTrack: null,
      isPlaying: false,
      positionSec: 0,
      skipVotes: [],
      chat: [],
      syncStatus: undefined,
      statusText: '',
    };
  }

  function deleteRoom() {
    if (!room.isHost || !room.connected) return;
    sendMsg({ kind: 'note', text: 'Хост закрыл комнату — до встречи!' });
    void (async () => {
      await new Promise((r) => setTimeout(r, 150));
      leaveRoom();
      room.roomCode = '';
      room.statusText = 'Комната закрыта';
    })();
  }

  function rebuildBlend(freshTracks?: Track[]) {
    if (!room.isHost || !room.connected) return;
    const played = new Set(playedKeys);
    const current = room.currentTrack ? trackMatchKey(room.currentTrack) : '';
    if (current) played.add(current);

    if (freshTracks && freshTracks.length > 0) {
      const me = memberMap.get(room.myId);
      if (me) {
        const sample = freshTracks.length > 80 ? freshTracks.slice(0, 80) : freshTracks;
        const updated: JamMember = { ...me, trackCount: freshTracks.length, tracks: sample };
        memberMap.set(room.myId, updated);
        room.members = room.members.map((m) => (m.id === room.myId ? updated : m));
      }
    }

    const blended = buildBlendedQueue([...memberMap.values()], 120, played, true);
    if (blended.length === 0) {
      room.statusText = 'Новых треков в источнике нет — добавьте лайков или смените источник';
      return;
    }

    room.queue = room.currentTrack
      ? [{ track: room.currentTrack, reason: 'Сейчас играет', matchCount: 1, score: 999 }, ...blended]
      : blended;
    room.statusText = `Микс пересобран: ${room.queue.length} треков`;
    pushState(true);
  }

  function updateTaste(tasteLabel: string, tracks: Track[]) {
    const me = memberMap.get(room.myId);
    if (!me) return;
    const updated: JamMember = { ...me, tasteLabel, trackCount: tracks.length, tracks };
    memberMap.set(room.myId, updated);
    room.members = room.members.map((m) => (m.id === room.myId ? updated : m));
    sendMsg({ kind: 'taste', tasteLabel, trackCount: tracks.length, tracks: tracks.slice(0, 80) });
    if (room.isHost) {
      rebuildBlend(tracks);
    }
  }

  function playTrack(track: Track) {
    if (!room.isHost) return;
    room.currentTrack = track;
    room.isPlaying = true;
    room.skipVotes = [];
    void playLocally(track, true, 0).then(() => pushState(true));
    void refillQueueIfNeeded();
  }

  async function togglePlay() {
    if (!room.isHost) return;
    await audioEngine.resume();
    deps.applyStatePreservingPosition(await api.togglePlayback());
    room.isPlaying = deps.getPlayer().is_playing;
    pushState(false);
  }

  function skip() {
    if (room.isHost) {
      advanceNext();
      return;
    }
    if (!room.connected) return;
    if (!room.skipVotes.includes(room.myId)) {
      room.skipVotes = [...room.skipVotes, room.myId];
    }
    sendMsg({ kind: 'skip_vote' });
    room.statusText = 'Голос за пропуск отправлен';
  }

  function sendChat(text: string) {
    const clean = text.trim();
    if (!clean || !room.connected) return;
    const myName = memberMap.get(room.myId)?.name || deps.getUsername() || 'Участник';
    const msg: JamChatMessage = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      senderId: room.myId,
      senderName: myName,
      text: clean,
      ts: Date.now(),
    };
    room.chat = [...(room.chat ?? []).slice(-49), msg];
    sendMsg({ kind: 'note', text: clean });
  }

  function sendReaction(emoji: string) {
    if (!room.connected) return;
    const myName = memberMap.get(room.myId)?.name || deps.getUsername() || 'Участник';
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    reactions = [...reactions.slice(-5), { id, emoji, senderName: myName }];
    setTimeout(() => {
      reactions = reactions.filter((r) => r.id !== id);
    }, 2400);
    sendMsg({ kind: 'react', emoji });
  }

  async function handoff(memberId: string) {
    if (!room.isHost || !room.connected) return;
    if (transportKind !== 'mashiro') {
      room.statusText = 'Передача хоста доступна в режиме релея';
      return;
    }
    const targetId = Number(memberId);
    if (!Number.isFinite(targetId) || targetId <= 0) return;
    try {
      await relayApi.handoff(targetId);
      room.statusText = 'Управление комнатой передано';
    } catch (e) {
      room.statusText = `Не удалось передать хоста: ${e}`;
    }
  }

  async function restoreSession(
    tracks: Track[],
    ensureLocalHostAddr?: () => Promise<string | null>,
  ): Promise<boolean> {
    if (room.connected) return true;
    const saved = loadJamSession();
    if (!saved) return false;

    if (saved.transport === 'mashiro') {
      try {
        const st = await relayApi.status();
        if (st.connected && st.invite === saved.invite) {
          bindListeners();
          transportKind = 'mashiro';
          serverAddr = saved.addr;
          invite = saved.invite;
          const isHostNow = st.selfId !== 0 && st.selfId === st.host;
          memberMap.set(String(st.selfId), {
            id: String(st.selfId),
            name: saved.name,
            isHost: isHostNow,
            tasteLabel: isHostNow ? 'хост' : 'участник',
            trackCount: tracks.length,
            tracks,
          });
          if (isHostNow) {
            room.queue = tracks.map((t) => ({ track: t, reason: 'Очередь хоста', matchCount: 1, score: 0 }));
          }
          applyTransportStatus({
            connected: true,
            isHost: isHostNow,
            selfId: st.selfId,
            room: st.room,
            host: st.host,
            peers: st.peers,
          });
          room.statusText = isHostNow ? 'Комната восстановлена' : 'Подключено к релею';
          if (isHostNow) {
            pushState(true);
          } else if (tracks.length > 0) {
            sendMsg({
              kind: 'taste',
              tasteLabel: 'участник',
              trackCount: tracks.length,
              tracks: tracks.slice(0, 80),
            });
          }
          return true;
        }
      } catch {
        // fall through to full reconnect
      }
    }

    let addr = saved.addr;
    if (saved.isHost && ensureLocalHostAddr) {
      const localAddr = await ensureLocalHostAddr().catch(() => null);
      if (localAddr) addr = localAddr;
    }

    if (saved.isHost) {
      await createRoom(saved.name, saved.transport, addr, saved.invite, saved.lanPort, tracks);
    } else {
      joinRoom(addr, saved.name, saved.transport, saved.invite, saved.lanPort, tracks);
    }
    return true;
  }

  return {
    get room() {
      return room;
    },
    get invite() {
      return invite;
    },
    get serverAddr() {
      return serverAddr;
    },
    get reactions() {
      return reactions;
    },
    bindListeners,
    schedulePush,
    pushState,
    createRoom,
    joinRoom,
    restoreSession,
    leaveRoom,
    deleteRoom,
    updateTaste,
    playTrack,
    togglePlay,
    skip,
    advanceNext,
    rebuildBlend,
    sendChat,
    sendReaction,
    handoff,
  };
}
