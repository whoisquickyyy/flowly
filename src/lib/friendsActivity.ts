import type { SourceKind, Track } from './types';
import type { FriendshipEntry, SupabaseSession } from './supabase';

export interface FriendsPrivacySettings {
  shareNowPlaying: boolean;
  shareLastTrack: boolean;
}

export interface FriendActivityItem {
  userId: string;
  username: string;
  tag: string;
  avatarUrl: string | null;
  trackId: string | null;
  source: SourceKind | null;
  title: string | null;
  artist: string | null;
  artwork: string | null;
  isPlaying: boolean;
  isOnline?: boolean;
  updatedAt: string | null;
  lastPlayedAt: string | null;
}

export type PlaybackActivityReason =
  | 'track_change'
  | 'automix_handoff'
  | 'pause'
  | 'resume'
  | 'stop'
  | 'heartbeat';

export interface PlaybackActivityInput {
  reason: PlaybackActivityReason;
  track: Track | null;
  isPlaying: boolean;
}

const PRIVACY_STORAGE_KEY = 'flowly_friends_privacy_v1';
const LIVE_TTL_MS = 180_000;
const HEARTBEAT_INTERVAL_MS = 60_000;
const WS_HEARTBEAT_MS = 25_000;

export function sanitizePublicArtwork(artwork?: string | null): string | null {
  if (!artwork) return null;
  const trimmed = artwork.trim();
  if (/^https?:\/\//i.test(trimmed)) return trimmed.slice(0, 500);
  return null;
}

export function isFriendLive(item: Pick<FriendActivityItem, 'isPlaying' | 'updatedAt' | 'trackId'>, nowMs = Date.now()): boolean {
  if (!item.isPlaying || !item.trackId || !item.updatedAt) return false;
  const ts = Date.parse(item.updatedAt);
  if (!Number.isFinite(ts)) return false;
  return nowMs - ts <= LIVE_TTL_MS;
}

export function isFriendOnline(
  item: Pick<FriendActivityItem, 'isOnline' | 'isPlaying' | 'updatedAt' | 'trackId'>,
  nowMs = Date.now(),
): boolean {
  return Boolean(item.isOnline) || isFriendLive(item, nowMs);
}

export function sortFriendsActivity(items: FriendActivityItem[], nowMs = Date.now()): FriendActivityItem[] {
  return [...items].sort((a, b) => {
    const aLive = isFriendLive(a, nowMs) ? 1 : 0;
    const bLive = isFriendLive(b, nowMs) ? 1 : 0;
    if (aLive !== bLive) return bLive - aLive;
    const aOnline = a.isOnline ? 1 : 0;
    const bOnline = b.isOnline ? 1 : 0;
    if (aOnline !== bOnline) return bOnline - aOnline;
    const aTs = Date.parse(a.lastPlayedAt || a.updatedAt || '') || 0;
    const bTs = Date.parse(b.lastPlayedAt || b.updatedAt || '') || 0;
    if (aTs !== bTs) return bTs - aTs;
    return a.username.localeCompare(b.username, 'ru');
  });
}

export function formatRelativeListenTime(iso: string | null, nowMs = Date.now()): string {
  if (!iso) return 'недавно';
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return 'недавно';
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 60) return 'только что';
  const min = Math.floor(diffSec / 60);
  if (min < 60) return `${min} мин назад`;
  const hrs = Math.floor(min / 60);
  if (hrs < 24) return `${hrs} ч назад`;
  const days = Math.floor(hrs / 24);
  if (days === 1) return 'вчера';
  if (days < 7) return `${days} дн назад`;
  return new Date(ts).toLocaleDateString('ru-RU', { day: 'numeric', month: 'short' });
}

interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

interface WebSocketLike {
  readyState: number;
  send(data: string): void;
  close(): void;
  onopen: ((ev: any) => void) | null;
  onmessage: ((ev: any) => void) | null;
  onerror: ((ev: any) => void) | null;
  onclose: ((ev: any) => void) | null;
}

export interface FriendsActivityManagerOptions {
  supabaseUrl?: string;
  supabaseAnonKey?: string;
  realtimeWsUrl?: string;
  fallbackFetchFriends?: (userId: string, accessToken: string) => Promise<FriendshipEntry[]>;
  clearLegacyNowPlaying?: (session: SupabaseSession) => Promise<void>;
  storage?: StorageLike | null;
  fetchFn?: typeof fetch;
  wsFactory?: (url: string) => WebSocketLike;
  sessionId?: string;
  onFriendsChange?: (friends: FriendActivityItem[]) => void;
  onPrivacyChange?: (privacy: FriendsPrivacySettings) => void;
}

export class FriendsActivityManager {
  private supabaseUrl: string;
  private supabaseAnonKey: string;
  private realtimeWsUrl: string;
  private fallbackFetchFriends?: (userId: string, accessToken: string) => Promise<FriendshipEntry[]>;
  private clearLegacyNowPlaying?: (session: SupabaseSession) => Promise<void>;
  private storage: StorageLike | null;
  private fetchFn: typeof fetch;
  private wsFactory: ((url: string) => WebSocketLike) | null;
  private sessionId: string;
  private onFriendsChange?: (friends: FriendActivityItem[]) => void;
  private onPrivacyChange?: (privacy: FriendsPrivacySettings) => void;

  private session: SupabaseSession | null = null;
  private privacy: FriendsPrivacySettings = { shareNowPlaying: false, shareLastTrack: false };
  private friends: FriendActivityItem[] = [];
  private ws: WebSocketLike | null = null;
  private wsHeartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private wsReconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private activeHeartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private reconnectAttempt = 0;
  private msgRef = 1;
  private joinRef: string | null = null;
  private onlineUserIds = new Set<string>();
  private disposed = false;
  private rpcSupported = true;
  private lastPlayback: { track: Track | null; isPlaying: boolean } = { track: null, isPlaying: false };
  private lastSentKey = '';

  constructor(opts: FriendsActivityManagerOptions = {}) {
    this.supabaseUrl = opts.supabaseUrl ?? '';
    this.supabaseAnonKey = opts.supabaseAnonKey ?? '';
    this.realtimeWsUrl = opts.realtimeWsUrl ?? '';
    this.fallbackFetchFriends = opts.fallbackFetchFriends;
    this.clearLegacyNowPlaying = opts.clearLegacyNowPlaying;
    this.storage = opts.storage ?? (typeof localStorage !== 'undefined' ? localStorage : null);
    this.fetchFn = opts.fetchFn ?? fetch;
    this.wsFactory = opts.wsFactory ?? (typeof WebSocket !== 'undefined' ? (u) => new WebSocket(u) : null);
    this.sessionId = opts.sessionId ?? this.createSessionId();
    this.onFriendsChange = opts.onFriendsChange;
    this.onPrivacyChange = opts.onPrivacyChange;
    this.privacy = this.loadLocalPrivacy();
  }

  private createSessionId(): string {
    try {
      if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
        return `desk-${crypto.randomUUID()}`;
      }
    } catch {}
    return `desk-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
  }

  private loadLocalPrivacy(): FriendsPrivacySettings {
    try {
      const raw = this.storage?.getItem(PRIVACY_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<FriendsPrivacySettings>;
        return {
          shareNowPlaying: Boolean(parsed.shareNowPlaying),
          shareLastTrack: Boolean(parsed.shareLastTrack),
        };
      }
    } catch {}
    return { shareNowPlaying: false, shareLastTrack: false };
  }

  private saveLocalPrivacy(next: FriendsPrivacySettings): void {
    try {
      this.storage?.setItem(PRIVACY_STORAGE_KEY, JSON.stringify(next));
    } catch {}
  }

  getPrivacy(): FriendsPrivacySettings {
    return { ...this.privacy };
  }

  getFriends(): FriendActivityItem[] {
    return this.friends;
  }

  async setSession(session: SupabaseSession | null): Promise<void> {
    const prevUid = this.session?.user?.id ?? null;
    const nextUid = session?.user?.id ?? null;
    const tokenChanged = this.session?.access_token !== session?.access_token;
    this.session = session;

    if (!session || prevUid !== nextUid) {
      this.disconnectRealtime();
      this.stopActiveHeartbeat();
      this.lastSentKey = '';
      this.onlineUserIds.clear();
      if (!session) {
        this.friends = [];
        this.onFriendsChange?.(this.friends);
        return;
      }
    }

    if (prevUid !== nextUid || tokenChanged) {
      await this.syncPrivacyFromServer();
      if (!this.privacy.shareNowPlaying && this.clearLegacyNowPlaying) {
        void this.clearLegacyNowPlaying(session).catch(() => {});
      }
      await this.refreshFriends();
      if (this.ws && this.ws.readyState === 1 && tokenChanged && prevUid === nextUid) {
        this.ws.send(
          JSON.stringify({
            topic: 'realtime:public:friends_activity',
            event: 'access_token',
            payload: { access_token: session.access_token },
            ref: String(this.msgRef++),
          }),
        );
      } else {
        this.connectRealtime();
      }
      // Если воспроизведение началось до завершения restoreSession(), догоняем статус на сервере
      if (this.lastPlayback.track) {
        this.lastSentKey = '';
        await this.notifyPlaybackEvent({
          reason: 'heartbeat',
          track: this.lastPlayback.track,
          isPlaying: this.lastPlayback.isPlaying,
        });
      }
    }
  }

  async updatePrivacy(next: FriendsPrivacySettings): Promise<FriendsPrivacySettings> {
    const normalized: FriendsPrivacySettings = {
      shareNowPlaying: Boolean(next.shareNowPlaying),
      shareLastTrack: Boolean(next.shareLastTrack),
    };
    this.privacy = normalized;
    this.saveLocalPrivacy(normalized);
    this.onPrivacyChange?.(this.getPrivacy());

    if (!normalized.shareNowPlaying && !normalized.shareLastTrack) {
      if (this.ws && this.ws.readyState === 1) {
        try {
          this.ws.send(
            JSON.stringify({
              topic: 'realtime:public:friends_activity',
              event: 'presence',
              payload: { type: 'untrack', event: 'untrack' },
              ref: String(this.msgRef++),
            }),
          );
        } catch {}
      }
    } else if (this.ws && this.ws.readyState === 1 && this.session) {
      try {
        this.ws.send(
          JSON.stringify({
            topic: 'realtime:public:friends_activity',
            event: 'presence',
            payload: {
              type: 'track',
              event: 'track',
              payload: {
                user_id: this.session.user.id,
                online_at: new Date().toISOString(),
              },
            },
            ref: String(this.msgRef++),
          }),
        );
      } catch {}
    }

    if (!normalized.shareNowPlaying) {
      this.stopActiveHeartbeat();
      if (this.session && this.clearLegacyNowPlaying) {
        void this.clearLegacyNowPlaying(this.session).catch(() => {});
      }
    } else if (this.lastPlayback.isPlaying && this.lastPlayback.track) {
      this.startActiveHeartbeat();
    }

    if (this.session && this.rpcSupported) {
      try {
        await this.callRpc('set_friends_privacy_settings', {
          p_share_now_playing: normalized.shareNowPlaying,
          p_share_last_track: normalized.shareLastTrack,
        });
      } catch {
        // Non-fatal: server will be synced on next online session
      }
    }

    if (normalized.shareNowPlaying && this.lastPlayback.track && this.lastPlayback.isPlaying) {
      this.lastSentKey = '';
      void this.notifyPlaybackEvent({
        reason: 'resume',
        track: this.lastPlayback.track,
        isPlaying: true,
      });
    } else if (normalized.shareLastTrack && this.lastPlayback.track && !this.lastPlayback.isPlaying) {
      this.lastSentKey = '';
      void this.notifyPlaybackEvent({
        reason: 'pause',
        track: this.lastPlayback.track,
        isPlaying: false,
      });
    }

    return this.getPrivacy();
  }

  async syncPrivacyFromServer(): Promise<void> {
    if (!this.session || !this.rpcSupported) return;
    try {
      const res = await this.callRpc<{
        share_now_playing?: boolean;
        share_last_track?: boolean;
        updated_at?: string | null;
      }>('get_my_friends_privacy', {});
      if (res && res.updated_at) {
        this.privacy = {
          shareNowPlaying: Boolean(res.share_now_playing),
          shareLastTrack: Boolean(res.share_last_track),
        };
        this.saveLocalPrivacy(this.privacy);
        this.onPrivacyChange?.(this.getPrivacy());
      }
    } catch {
      // Ignore if migration not yet applied
    }
  }

  async refreshFriends(): Promise<FriendActivityItem[]> {
    if (!this.session) {
      this.friends = [];
      this.onFriendsChange?.(this.friends);
      return this.friends;
    }

    if (this.rpcSupported) {
      try {
        const rows = await this.callRpc<
          Array<{
            user_id: string;
            username: string;
            tag: string;
            avatar_url: string | null;
            track_id: string | null;
            source: SourceKind | null;
            title: string | null;
            artist: string | null;
            artwork: string | null;
            is_playing: boolean;
            updated_at: string | null;
            last_played_at: string | null;
          }>
        >('get_friends_activity', {});

        if (Array.isArray(rows)) {
          this.friends = sortFriendsActivity(
            rows.map((r) => ({
              userId: r.user_id,
              username: r.username,
              tag: r.tag,
              avatarUrl: r.avatar_url ?? null,
              trackId: r.track_id ?? null,
              source: r.source ?? null,
              title: r.title ?? null,
              artist: r.artist ?? null,
              artwork: sanitizePublicArtwork(r.artwork),
              isPlaying: Boolean(r.is_playing),
              isOnline: this.onlineUserIds.has(r.user_id),
              updatedAt: r.updated_at ?? null,
              lastPlayedAt: r.last_played_at ?? null,
            })),
          );
          this.onFriendsChange?.(this.friends);
          return this.friends;
        }
      } catch (err) {
        const msg = err instanceof Error ? err.message : '';
        if (msg.includes('404') || msg.includes('PGRST202')) {
          this.rpcSupported = false;
        }
      }
    }

    // Fallback when migration is not yet applied on Supabase
    if (!this.fallbackFetchFriends) return this.friends;
    try {
      const entries = await this.fallbackFetchFriends(this.session.user.id, this.session.access_token);
      const accepted = entries.filter((e) => e.direction === 'accepted');
      this.friends = sortFriendsActivity(
        accepted.map((e) => ({
          userId: e.profile.id,
          username: e.profile.username,
          tag: e.profile.tag,
          avatarUrl: e.profile.avatar_url ?? null,
          trackId: e.profile.now_playing?.id ?? null,
          source: (e.profile.now_playing?.source as SourceKind) ?? null,
          title: e.profile.now_playing?.title ?? null,
          artist: e.profile.now_playing?.artist ?? null,
          artwork: sanitizePublicArtwork(e.profile.now_playing?.artwork),
          isPlaying: false,
          isOnline: this.onlineUserIds.has(e.profile.id),
          updatedAt: e.profile.now_playing_at ?? null,
          lastPlayedAt: e.profile.now_playing_at ?? null,
        })),
      );
      this.onFriendsChange?.(this.friends);
    } catch {
      // Keep last known list on transient network failure
    }
    return this.friends;
  }

  async notifyPlaybackEvent(input: PlaybackActivityInput): Promise<void> {
    this.lastPlayback = { track: input.track, isPlaying: input.isPlaying };

    if (input.isPlaying && input.track && this.privacy.shareNowPlaying) {
      this.startActiveHeartbeat();
    } else {
      this.stopActiveHeartbeat();
    }

    if (!this.session || !this.rpcSupported) return;
    if (!this.privacy.shareNowPlaying && !this.privacy.shareLastTrack) return;

    const effectivePlaying = Boolean(input.isPlaying && input.track && this.privacy.shareNowPlaying);
    const key = `${input.track?.id ?? 'none'}:${effectivePlaying ? 1 : 0}`;
    if (input.reason !== 'heartbeat' && key === this.lastSentKey) return;
    this.lastSentKey = key;

    const track = input.track;
    const safeSource = track?.source ?? null;
    const safeTrackId = track ? (safeSource === 'local' ? `local:${track.title}:${track.artist}` : track.id) : null;

    try {
      await this.callRpc('upsert_friend_activity', {
        p_session_id: this.sessionId,
        p_track_id: safeTrackId,
        p_source: safeSource,
        p_title: track?.title ?? null,
        p_artist: track?.artist ?? null,
        p_artwork: sanitizePublicArtwork(track?.artwork),
        p_is_playing: effectivePlaying,
        p_client_ts: new Date().toISOString(),
      });
    } catch {
      // Do not queue stale statuses or affect audio playback
    }
  }

  private startActiveHeartbeat(): void {
    if (this.activeHeartbeatTimer || this.disposed) return;
    this.activeHeartbeatTimer = setInterval(() => {
      if (!this.lastPlayback.isPlaying || !this.lastPlayback.track || !this.privacy.shareNowPlaying) {
        this.stopActiveHeartbeat();
        return;
      }
      void this.notifyPlaybackEvent({
        reason: 'heartbeat',
        track: this.lastPlayback.track,
        isPlaying: true,
      });
    }, HEARTBEAT_INTERVAL_MS);
  }

  private stopActiveHeartbeat(): void {
    if (this.activeHeartbeatTimer) {
      clearInterval(this.activeHeartbeatTimer);
      this.activeHeartbeatTimer = null;
    }
  }

  private connectRealtime(): void {
    if (this.disposed || !this.session || !this.wsFactory || !this.rpcSupported || !this.realtimeWsUrl) return;
    if (this.ws) return;

    try {
      const ws = this.wsFactory(this.realtimeWsUrl);
      this.ws = ws;

      ws.onopen = () => {
        if (this.ws !== ws || !this.session) return;
        this.reconnectAttempt = 0;
        const ref = String(this.msgRef++);
        this.joinRef = ref;
        ws.send(
          JSON.stringify({
            topic: 'realtime:public:friends_activity',
            event: 'phx_join',
            payload: {
              config: {
                broadcast: { self: false },
                presence: { key: this.session.user.id },
                postgres_changes: [{ event: '*', schema: 'public', table: 'friends_activity' }],
              },
              access_token: this.session.access_token,
            },
            ref,
          }),
        );
        this.startWsHeartbeat();
      };

      ws.onmessage = (ev) => {
        if (this.ws !== ws) return;
        try {
          const msg = JSON.parse(ev.data) as {
            event?: string;
            ref?: string;
            payload?: {
              status?: string;
              joins?: Record<string, unknown>;
              leaves?: Record<string, unknown>;
              data?: {
                type?: string;
                record?: Record<string, unknown>;
                old_record?: Record<string, unknown>;
              };
              [key: string]: unknown;
            };
          };
          if (msg.event === 'postgres_changes' && msg.payload?.data) {
            this.handleRealtimeChange(msg.payload.data);
          } else if (msg.event === 'presence_state' && msg.payload) {
            const nextOnline = new Set<string>();
            for (const key of Object.keys(msg.payload)) {
              if (key) nextOnline.add(key);
            }
            this.onlineUserIds = nextOnline;
            this.applyPresenceToFriends();
          } else if (msg.event === 'presence_diff' && msg.payload) {
            const joins = msg.payload.joins;
            const leaves = msg.payload.leaves;
            if (joins && typeof joins === 'object') {
              for (const key of Object.keys(joins)) {
                if (key) this.onlineUserIds.add(key);
              }
            }
            if (leaves && typeof leaves === 'object') {
              for (const key of Object.keys(leaves)) {
                this.onlineUserIds.delete(key);
              }
            }
            this.applyPresenceToFriends();
          } else if (msg.event === 'phx_reply') {
            if (
              msg.ref &&
              msg.ref === this.joinRef &&
              msg.payload?.status === 'ok' &&
              this.session &&
              (this.privacy.shareNowPlaying || this.privacy.shareLastTrack)
            ) {
              ws.send(
                JSON.stringify({
                  topic: 'realtime:public:friends_activity',
                  event: 'presence',
                  payload: {
                    type: 'track',
                    event: 'track',
                    payload: {
                      user_id: this.session.user.id,
                      online_at: new Date().toISOString(),
                    },
                  },
                  ref: String(this.msgRef++),
                }),
              );
            }
            void this.refreshFriends();
          }
        } catch {}
      };

      ws.onerror = () => {};

      ws.onclose = () => {
        if (this.ws !== ws) return;
        this.ws = null;
        this.stopWsHeartbeat();
        if (!this.disposed && this.session) {
          const delayMs = Math.min(30_000, 2000 * 2 ** Math.min(4, this.reconnectAttempt++));
          this.wsReconnectTimer = setTimeout(() => {
            this.wsReconnectTimer = null;
            this.connectRealtime();
          }, delayMs);
        }
      };
    } catch {}
  }

  private handleRealtimeChange(data: {
    type?: string;
    record?: Record<string, unknown>;
    old_record?: Record<string, unknown>;
  }): void {
    const rec = data.record;
    const uid = (rec?.user_id as string) || (data.old_record?.user_id as string);
    if (!uid || uid === this.session?.user?.id) return;

    const idx = this.friends.findIndex((f) => f.userId === uid);
    if (idx === -1) {
      // Unknown user or newly accepted friend -> refresh cleanly
      void this.refreshFriends();
      return;
    }

    if (data.type === 'DELETE') {
      this.friends = sortFriendsActivity(
        this.friends.map((f, i) =>
          i === idx ? { ...f, trackId: null, title: null, artist: null, artwork: null, isPlaying: false } : f,
        ),
      );
      this.onFriendsChange?.(this.friends);
      return;
    }

    if (!rec) return;
    const updated: FriendActivityItem = {
      ...this.friends[idx],
      trackId: (rec.track_id as string | null) ?? null,
      source: (rec.source as SourceKind | null) ?? null,
      title: (rec.title as string | null) ?? null,
      artist: (rec.artist as string | null) ?? null,
      artwork: sanitizePublicArtwork((rec.artwork as string | null) ?? null),
      isPlaying: Boolean(rec.is_playing),
      isOnline: this.onlineUserIds.has(uid),
      updatedAt: (rec.updated_at as string | null) ?? null,
      lastPlayedAt: (rec.last_played_at as string | null) ?? this.friends[idx].lastPlayedAt,
    };
    const next = [...this.friends];
    next[idx] = updated;
    this.friends = sortFriendsActivity(next);
    this.onFriendsChange?.(this.friends);
  }

  private applyPresenceToFriends(): void {
    if (!this.friends.length) return;
    this.friends = sortFriendsActivity(
      this.friends.map((f) => ({
        ...f,
        isOnline: this.onlineUserIds.has(f.userId),
      })),
    );
    this.onFriendsChange?.(this.friends);
  }

  async handleNetworkOrWake(): Promise<void> {
    if (this.disposed || !this.session) return;
    this.reconnectAttempt = 0;
    if (!this.ws || this.ws.readyState !== 1) {
      this.disconnectRealtime();
      this.connectRealtime();
    }
    await this.refreshFriends();
    if (this.lastPlayback.track && this.lastPlayback.isPlaying) {
      this.lastSentKey = '';
      await this.notifyPlaybackEvent({
        reason: 'heartbeat',
        track: this.lastPlayback.track,
        isPlaying: true,
      });
    }
  }

  private startWsHeartbeat(): void {
    this.stopWsHeartbeat();
    this.wsHeartbeatTimer = setInterval(() => {
      if (!this.ws || this.ws.readyState !== 1) return;
      try {
        this.ws.send(
          JSON.stringify({
            topic: 'phoenix',
            event: 'heartbeat',
            payload: {},
            ref: String(this.msgRef++),
          }),
        );
      } catch {}
    }, WS_HEARTBEAT_MS);
  }

  private stopWsHeartbeat(): void {
    if (this.wsHeartbeatTimer) {
      clearInterval(this.wsHeartbeatTimer);
      this.wsHeartbeatTimer = null;
    }
  }

  private disconnectRealtime(): void {
    if (this.wsReconnectTimer) {
      clearTimeout(this.wsReconnectTimer);
      this.wsReconnectTimer = null;
    }
    this.stopWsHeartbeat();
    if (this.ws) {
      try {
        this.ws.close();
      } catch {}
      this.ws = null;
    }
  }

  private async callRpc<T>(name: string, body: Record<string, unknown>): Promise<T> {
    if (!this.session || !this.supabaseUrl || !this.supabaseAnonKey) throw new Error('Not authenticated');
    const res = await this.fetchFn(`${this.supabaseUrl}/rest/v1/rpc/${name}`, {
      method: 'POST',
      headers: {
        apikey: this.supabaseAnonKey,
        Authorization: `Bearer ${this.session.access_token}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      const txt = await res.text().catch(() => '');
      throw new Error(`RPC ${name} failed (${res.status}): ${txt}`);
    }
    if (res.status === 204) return undefined as T;
    return (await res.json()) as T;
  }

  dispose(): void {
    this.disposed = true;
    this.disconnectRealtime();
    this.stopActiveHeartbeat();
  }
}
