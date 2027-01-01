// Вставьте сюда данные вашего проекта Supabase (Settings -> API)
export const SUPABASE_URL = 'https://vgdypuwsofnunubthwhr.supabase.co';
export const SUPABASE_ANON_KEY = 'sb_publishable_bfpURwyVAqTujQvn2X7kyg_y0QlPxGC';

export type UserRole = 'creator' | 'admin' | 'vip' | 'beta' | 'listener';

export const ROLE_BADGES: Record<
  UserRole,
  { label: string; color: string; bg: string; tooltip: string } | null
> = {
  creator: { label: 'Создатель', color: '#fbbf24', bg: 'rgba(251, 191, 36, 0.18)', tooltip: 'Создатель Flowly' },
  admin: { label: 'Админ', color: '#f43f5e', bg: 'rgba(244, 63, 94, 0.18)', tooltip: 'Администратор Flowly' },
  vip: { label: 'VIP', color: '#2dd4bf', bg: 'rgba(45, 212, 191, 0.18)', tooltip: 'Поддержал развитие проекта' },
  beta: { label: 'Тестер', color: '#60a5fa', bg: 'rgba(96, 165, 250, 0.18)', tooltip: 'Участник раннего тестирования Flowly' },
  listener: null,
};

export function getRoleBadges(
  role?: UserRole | null,
  isBeta?: boolean,
): Array<{ label: string; color: string; bg: string; tooltip: string }> {
  const badges: Array<{ label: string; color: string; bg: string; tooltip: string }> = [];
  if (role && role !== 'listener' && ROLE_BADGES[role]) {
    badges.push(ROLE_BADGES[role]);
  }
  if (isBeta && role !== 'beta' && ROLE_BADGES.beta) {
    badges.push(ROLE_BADGES.beta);
  }
  return badges;
}

export function getRoleVisual(role?: UserRole | null, isBeta?: boolean): {
  banner: string;
  ring: string;
  glow: string;
} {
  if (role === 'creator') {
    return {
      banner: 'linear-gradient(135deg, rgba(251, 191, 36, 0.34), rgba(245, 158, 11, 0.12) 55%, rgba(18, 18, 24, 0.9))',
      ring: 'linear-gradient(135deg, #fbbf24, #f59e0b)',
      glow: '0 0 14px rgba(251, 191, 36, 0.32)',
    };
  }
  if (role === 'admin') {
    return {
      banner: 'linear-gradient(135deg, rgba(244, 63, 94, 0.34), rgba(225, 29, 72, 0.12) 55%, rgba(18, 18, 24, 0.9))',
      ring: 'linear-gradient(135deg, #f43f5e, #fb7185)',
      glow: '0 0 14px rgba(244, 63, 94, 0.3)',
    };
  }
  if (role === 'vip' && isBeta) {
    return {
      banner: 'linear-gradient(135deg, rgba(45, 212, 191, 0.32), rgba(96, 165, 250, 0.24) 55%, rgba(18, 18, 24, 0.9))',
      ring: 'linear-gradient(135deg, #2dd4bf, #60a5fa)',
      glow: '0 0 14px rgba(45, 212, 191, 0.3)',
    };
  }
  if (role === 'vip') {
    return {
      banner: 'linear-gradient(135deg, rgba(45, 212, 191, 0.34), rgba(20, 184, 166, 0.12) 55%, rgba(18, 18, 24, 0.9))',
      ring: 'linear-gradient(135deg, #2dd4bf, #14b8a6)',
      glow: '0 0 14px rgba(45, 212, 191, 0.28)',
    };
  }
  if (role === 'beta' || isBeta) {
    return {
      banner: 'linear-gradient(135deg, rgba(96, 165, 250, 0.34), rgba(59, 130, 246, 0.12) 55%, rgba(18, 18, 24, 0.9))',
      ring: 'linear-gradient(135deg, #60a5fa, #3b82f6)',
      glow: '0 0 14px rgba(96, 165, 250, 0.28)',
    };
  }
  return {
    banner: 'linear-gradient(135deg, rgba(255, 255, 255, 0.09), rgba(255, 255, 255, 0.02) 60%, rgba(18, 18, 24, 0.9))',
    ring: 'rgba(255, 255, 255, 0.16)',
    glow: 'none',
  };
}

export interface PublicTrackSnapshot {
  id: string;
  title: string;
  artist: string;
  artwork: string;
  duration: number;
  source: string;
  external_url?: string;
}

export interface PinnedPlaylistSnapshot {
  id: string;
  title: string;
  cover?: string;
  totalCount?: number;
  tracks: PublicTrackSnapshot[];
}

export interface FlowlyProfile {
  id: string;
  username: string;
  tag: string;
  avatar_url: string;
  role?: UserRole;
  is_beta?: boolean;
  total_minutes?: number;
  top_artists?: string[];
  now_playing?: PublicTrackSnapshot | null;
  now_playing_at?: string | null;
  pinned_track?: PublicTrackSnapshot | null;
  pinned_playlists?: PinnedPlaylistSnapshot[];
  custom_banner?: string | null;
  custom_color?: string | null;
  custom_status?: string | null;
}

export interface FriendshipEntry {
  friendshipId: string;
  status: 'pending' | 'accepted';
  direction: 'incoming' | 'outgoing' | 'accepted';
  profile: FlowlyProfile;
}

export function getSupabaseRealtimeWsUrl(): string {
  const wsBase = SUPABASE_URL.replace(/^https:\/\//i, 'wss://').replace(/^http:\/\//i, 'ws://');
  return `${wsBase}/realtime/v1/websocket?apikey=${encodeURIComponent(SUPABASE_ANON_KEY)}&vsn=1.0.0`;
}

export interface SupabaseSession {
  access_token: string;
  refresh_token: string;
  expires_at: number;
  user: {
    id: string;
    email?: string;
  };
}

const SESSION_KEY = 'flowly_sb_session';
const PROFILE_KEY = 'flowly_sb_profile';

export function isSupabaseConfigured(): boolean {
  return Boolean(SUPABASE_URL.trim() && SUPABASE_ANON_KEY.trim());
}

function baseHeaders(accessToken?: string): Record<string, string> {
  const headers: Record<string, string> = {
    apikey: SUPABASE_ANON_KEY,
    'Content-Type': 'application/json',
  };
  if (accessToken) {
    headers.Authorization = `Bearer ${accessToken}`;
  }
  return headers;
}

interface SupabaseHttpResponse {
  ok: boolean;
  status: number;
  json: () => Promise<any>;
  text: () => Promise<string>;
}

async function supabaseFetch(
  url: string,
  init: RequestInit = {},
  timeoutMs = 10000,
): Promise<SupabaseHttpResponse> {
  if (!url.startsWith(`${SUPABASE_URL}/`)) {
    throw new Error('Недопустимый URL запроса.');
  }
  const method = (init.method ?? 'GET').toUpperCase();
  const headers: Record<string, string> = {};
  if (init.headers && typeof init.headers === 'object' && !Array.isArray(init.headers)) {
    for (const [k, v] of Object.entries(init.headers as Record<string, string>)) {
      if (v !== undefined) headers[k] = String(v);
    }
  }
  const bodyStr = typeof init.body === 'string' ? init.body : undefined;

  let lastErr: unknown = null;
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const signal =
        init.signal ??
        (typeof AbortSignal !== 'undefined' && typeof AbortSignal.timeout === 'function'
          ? AbortSignal.timeout(timeoutMs)
          : undefined);
      return await fetch(url, { ...init, signal });
    } catch (err) {
      lastErr = err;
      if (attempt === 0) {
        await new Promise((r) => setTimeout(r, 250));
      }
    }
  }

  // Fallback через Rust HTTP-клиент (http1_only + no_proxy + DoH), если WebView2 заблокирован/сброшен Zapret
  if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const res = await invoke<{ status: number; body: string }>('supabase_http_proxy', {
        url,
        method,
        headers,
        body: bodyStr ?? null,
      });
      return {
        ok: res.status >= 200 && res.status < 300,
        status: res.status,
        json: async () => JSON.parse(res.body || 'null'),
        text: async () => res.body ?? '',
      };
    } catch (proxyErr) {
      lastErr = proxyErr;
    }
  }

  const msg = lastErr instanceof Error ? lastErr.message : String(lastErr ?? '');
  if (/abort|timeout/i.test(msg)) {
    throw new Error('Таймаут подключения к серверу авторизации. Проверьте сеть или Zapret.');
  }
  throw new Error('Сетевая ошибка при подключении к серверу авторизации (DNS/TLS).');
}

function randomTag(): string {
  return Math.floor(1000 + Math.random() * 9000).toString();
}

function saveSession(session: SupabaseSession | null, profile: FlowlyProfile | null) {
  if (typeof localStorage === 'undefined') return;
  if (session) {
    localStorage.setItem(SESSION_KEY, JSON.stringify(session));
  } else {
    localStorage.removeItem(SESSION_KEY);
  }
  if (profile) {
    localStorage.setItem(PROFILE_KEY, JSON.stringify(profile));
  } else {
    localStorage.removeItem(PROFILE_KEY);
  }
}

export function getCachedProfile(): FlowlyProfile | null {
  if (typeof localStorage === 'undefined') return null;
  try {
    const raw = localStorage.getItem(PROFILE_KEY);
    return raw ? (JSON.parse(raw) as FlowlyProfile) : null;
  } catch {
    return null;
  }
}

export function signInAsGuest(username: string): FlowlyProfile {
  const cleanName = username.trim() || 'Слушатель';
  const id =
    typeof crypto !== 'undefined' && crypto.randomUUID
      ? `guest-${crypto.randomUUID()}`
      : `guest-${Date.now()}`;
  const profile: FlowlyProfile = {
    id,
    username: cleanName,
    tag: randomTag(),
    avatar_url: '',
  };
  saveSession(null, profile);
  return profile;
}

export async function fetchProfile(userId: string, accessToken: string): Promise<FlowlyProfile | null> {
  if (!isSupabaseConfigured()) return null;
  try {
    const resp = await supabaseFetch(
      `${SUPABASE_URL}/rest/v1/profiles?id=eq.${encodeURIComponent(userId)}&select=*`,
      { headers: baseHeaders(accessToken) },
      8000,
    );
    if (!resp.ok) return null;
    const rows = (await resp.json()) as FlowlyProfile[];
    return rows[0] ?? null;
  } catch {
    return null;
  }
}

export interface HallOfFameEntry {
  name: string;
  role: string;
}

function formatHallRole(role?: UserRole | null, isBeta?: boolean): string {
  if (role === 'creator') return 'Создатель';
  if (role === 'admin') return 'Админ';
  if (role === 'vip' && isBeta) return 'VIP · Тестер';
  if (role === 'vip') return 'VIP';
  if (role === 'beta' || isBeta) return 'Тестер';
  return 'Участник';
}

export async function fetchHallOfFame(): Promise<HallOfFameEntry[]> {
  if (!isSupabaseConfigured()) return [];
  try {
    let resp = await fetch(
      `${SUPABASE_URL}/rest/v1/profiles?or=(is_beta.eq.true,role.in.(creator,admin,beta))&select=username,role,is_beta&limit=60`,
      { headers: baseHeaders() },
    );
    if (!resp.ok) {
      resp = await fetch(
        `${SUPABASE_URL}/rest/v1/profiles?role=in.(creator,admin,beta)&select=username,role&limit=60`,
        { headers: baseHeaders() },
      );
    }
    if (!resp.ok) return [];
    const rows = (await resp.json()) as Array<{ username?: string; role?: UserRole; is_beta?: boolean }>;
    return rows
      .filter((r) => Boolean(r.username?.trim()))
      .map((r) => ({
        name: r.username!.trim(),
        role: formatHallRole(r.role, r.is_beta),
      }));
  } catch {
    return [];
  }
}

export async function signUp(
  email: string,
  password: string,
  username: string
): Promise<{ session: SupabaseSession | null; profile: FlowlyProfile | null; needsEmailConfirm: boolean }> {
  if (!isSupabaseConfigured()) {
    throw new Error('Supabase ещё не настроен (не указаны URL и anon key).');
  }
  const cleanName = username.trim() || 'Слушатель';
  const tag = randomTag();
  const resp = await supabaseFetch(`${SUPABASE_URL}/auth/v1/signup`, {
    method: 'POST',
    headers: baseHeaders(),
    body: JSON.stringify({
      email: email.trim(),
      password,
      data: { username: cleanName, tag },
    }),
  });
  const data = await resp.json();
  if (!resp.ok) {
    const rawMsg = String(data.error_description || data.msg || data.message || 'Ошибка регистрации');
    if (resp.status === 429 || /rate.?limit/i.test(rawMsg)) {
      throw new Error('Лимит регистраций по email временно исчерпан. Используйте «Быстрый вход без email» ниже!');
    }
    throw new Error(rawMsg);
  }

  if (!data.access_token || !data.user?.id) {
    return { session: null, profile: null, needsEmailConfirm: true };
  }

  const session: SupabaseSession = {
    access_token: data.access_token,
    refresh_token: data.refresh_token,
    expires_at: Math.floor(Date.now() / 1000) + Number(data.expires_in || 3600),
    user: { id: data.user.id, email: data.user.email },
  };

  // Создаём/обновляем запись в таблице profiles
  const profile: FlowlyProfile = {
    id: data.user.id,
    username: cleanName,
    tag,
    avatar_url: '',
  };
  await fetch(`${SUPABASE_URL}/rest/v1/profiles`, {
    method: 'POST',
    headers: {
      ...baseHeaders(session.access_token),
      Prefer: 'resolution=merge-duplicates',
    },
    body: JSON.stringify(profile),
  }).catch(() => {});

  const fetched = (await fetchProfile(data.user.id, session.access_token)) ?? profile;
  saveSession(session, fetched);
  return { session, profile: fetched, needsEmailConfirm: false };
}

export async function signIn(
  email: string,
  password: string
): Promise<{ session: SupabaseSession; profile: FlowlyProfile }> {
  if (!isSupabaseConfigured()) {
    throw new Error('Supabase ещё не настроен (не указаны URL и anon key).');
  }
  const resp = await supabaseFetch(`${SUPABASE_URL}/auth/v1/token?grant_type=password`, {
    method: 'POST',
    headers: baseHeaders(),
    body: JSON.stringify({ email: email.trim(), password }),
  });
  const data = await resp.json();
  if (!resp.ok) {
    throw new Error(data.error_description || data.msg || data.message || 'Неверный email или пароль');
  }

  const session: SupabaseSession = {
    access_token: data.access_token,
    refresh_token: data.refresh_token,
    expires_at: Math.floor(Date.now() / 1000) + Number(data.expires_in || 3600),
    user: { id: data.user.id, email: data.user.email },
  };

  let profile = await fetchProfile(data.user.id, session.access_token);
  if (!profile) {
    const meta = data.user?.user_metadata ?? {};
    profile = {
      id: data.user.id,
      username: meta.username || email.split('@')[0] || 'Слушатель',
      tag: meta.tag || randomTag(),
      avatar_url: meta.avatar_url || '',
    };
    await fetch(`${SUPABASE_URL}/rest/v1/profiles`, {
      method: 'POST',
      headers: {
        ...baseHeaders(session.access_token),
        Prefer: 'resolution=merge-duplicates',
      },
      body: JSON.stringify(profile),
    }).catch(() => {});
  }

  saveSession(session, profile);
  return { session, profile };
}

export async function restoreSession(): Promise<{
  session: SupabaseSession | null;
  profile: FlowlyProfile | null;
}> {
  if (!isSupabaseConfigured() || typeof localStorage === 'undefined') {
    return { session: null, profile: null };
  }
  try {
    const raw = localStorage.getItem(SESSION_KEY);
    if (!raw) return { session: null, profile: null };
    let session = JSON.parse(raw) as SupabaseSession;
    const now = Math.floor(Date.now() / 1000);

    if (session.expires_at - 60 <= now && session.refresh_token) {
      try {
        const resp = await supabaseFetch(
          `${SUPABASE_URL}/auth/v1/token?grant_type=refresh_token`,
          {
            method: 'POST',
            headers: baseHeaders(),
            body: JSON.stringify({ refresh_token: session.refresh_token }),
          },
          8000,
        );
        if (!resp.ok) {
          if (resp.status === 400 || resp.status === 401) {
            saveSession(null, null);
            return { session: null, profile: null };
          }
          return { session, profile: getCachedProfile() };
        }
        const data = await resp.json();
        session = {
          access_token: data.access_token,
          refresh_token: data.refresh_token,
          expires_at: Math.floor(Date.now() / 1000) + Number(data.expires_in || 3600),
          user: { id: data.user.id, email: data.user.email },
        };
      } catch {
        // Сетевая ошибка / таймаут (напр. при Zapret или оффлайне) — не сбрасываем сохранённую сессию
        return { session, profile: getCachedProfile() };
      }
    }

    const profile = (await fetchProfile(session.user.id, session.access_token)) ?? getCachedProfile();
    saveSession(session, profile);
    return { session, profile };
  } catch {
    return { session: null, profile: null };
  }
}

export async function ensureFreshSession(session: SupabaseSession): Promise<SupabaseSession | null> {
  if (!isSupabaseConfigured()) return session;
  const now = Math.floor(Date.now() / 1000);
  if (session.expires_at - 120 > now || !session.refresh_token) {
    return session;
  }
  try {
    const resp = await supabaseFetch(
      `${SUPABASE_URL}/auth/v1/token?grant_type=refresh_token`,
      {
        method: 'POST',
        headers: baseHeaders(),
        body: JSON.stringify({ refresh_token: session.refresh_token }),
      },
      8000,
    );
    if (!resp.ok) {
      if (resp.status === 400 || resp.status === 401) {
        saveSession(null, null);
        return null;
      }
      return session;
    }
    const data = await resp.json();
    const refreshed: SupabaseSession = {
      access_token: data.access_token,
      refresh_token: data.refresh_token,
      expires_at: Math.floor(Date.now() / 1000) + Number(data.expires_in || 3600),
      user: { id: data.user.id, email: data.user.email },
    };
    saveSession(refreshed, getCachedProfile());
    return refreshed;
  } catch {
    return session;
  }
}

export async function updateProfile(
  session: SupabaseSession,
  patch: Partial<
    Pick<FlowlyProfile, 'username' | 'avatar_url' | 'custom_banner' | 'custom_color' | 'custom_status'>
  >
): Promise<FlowlyProfile> {
  if (!isSupabaseConfigured()) {
    throw new Error('Supabase ещё не настроен.');
  }
  const sendPatch = async (bodyObj: Record<string, unknown>) =>
    fetch(`${SUPABASE_URL}/rest/v1/profiles?id=eq.${encodeURIComponent(session.user.id)}`, {
      method: 'PATCH',
      headers: {
        ...baseHeaders(session.access_token),
        Prefer: 'return=representation',
      },
      body: JSON.stringify(bodyObj),
    });

  let resp = await sendPatch(patch as Record<string, unknown>);
  // Если колонки VIP-кастомизации ещё не добавлены в Supabase — повторяем с базовыми полями.
  if (!resp.ok && resp.status === 400 && ('custom_banner' in patch || 'custom_color' in patch || 'custom_status' in patch)) {
    const fallback: Record<string, unknown> = {};
    if (patch.username !== undefined) fallback.username = patch.username;
    if (patch.avatar_url !== undefined) fallback.avatar_url = patch.avatar_url;
    resp = await sendPatch(fallback);
  }
  if (!resp.ok) {
    throw new Error('Не удалось обновить профиль');
  }
  const rows = (await resp.json()) as FlowlyProfile[];
  const updated = rows[0];
  if (updated) {
    saveSession(session, updated);
    return updated;
  }
  throw new Error('Профиль не найден');
}

export function signOut() {
  saveSession(null, null);
}

export interface CloudAccountSettings {
  layoutStyle?: string;
  bgMode?: string;
  activeCssThemeId?: string;
  customThemeCss?: string;
  ramSaverEnabled?: boolean;
  effects?: unknown;
  mixConfig?: unknown;
  radioConfig?: unknown;
  activityConfig?: unknown;
  waveConfig?: unknown;
  enabledSources?: string[];
  dynamicThemeEnabled?: boolean;
  weatherCity?: string;
  updatedAt?: number;
}

export async function saveCloudSettings(
  session: SupabaseSession,
  settings: CloudAccountSettings
): Promise<void> {
  if (!isSupabaseConfigured()) return;
  const resp = await fetch(`${SUPABASE_URL}/auth/v1/user`, {
    method: 'PUT',
    headers: baseHeaders(session.access_token),
    body: JSON.stringify({
      data: {
        flowly_settings: { ...settings, updatedAt: Date.now() },
      },
    }),
  });
  if (!resp.ok) {
    throw new Error('Не удалось сохранить настройки в аккаунт');
  }
}

export async function loadCloudSettings(
  session: SupabaseSession
): Promise<CloudAccountSettings | null> {
  if (!isSupabaseConfigured()) return null;
  const resp = await fetch(`${SUPABASE_URL}/auth/v1/user`, {
    headers: baseHeaders(session.access_token),
  });
  if (!resp.ok) return null;
  const data = await resp.json();
  const meta = data?.user_metadata ?? data?.user?.user_metadata;
  return (meta?.flowly_settings as CloudAccountSettings | undefined) ?? null;
}

export async function updateProfileSocial(
  session: SupabaseSession,
  patch: Partial<
    Pick<
      FlowlyProfile,
      'total_minutes' | 'top_artists' | 'now_playing' | 'now_playing_at' | 'pinned_track' | 'pinned_playlists'
    >
  >,
): Promise<FlowlyProfile | null> {
  if (!isSupabaseConfigured()) return null;
  try {
    const resp = await fetch(
      `${SUPABASE_URL}/rest/v1/profiles?id=eq.${encodeURIComponent(session.user.id)}`,
      {
        method: 'PATCH',
        headers: {
          ...baseHeaders(session.access_token),
          Prefer: 'return=representation',
        },
        body: JSON.stringify(patch),
      },
    );
    if (!resp.ok) return null;
    const rows = (await resp.json()) as FlowlyProfile[];
    const updated = rows[0] ?? null;
    if (updated) saveSession(session, updated);
    return updated;
  } catch {
    return null;
  }
}

export async function searchProfiles(query: string, accessToken: string): Promise<FlowlyProfile[]> {
  if (!isSupabaseConfigured()) return [];
  const raw = query.trim();
  if (!raw) return [];
  const [namePart, tagPart] = raw.split('#');
  const cleanName = namePart.trim();
  const cleanTag = (tagPart ?? '').trim();

  const params = new URLSearchParams({ select: '*', limit: '10' });
  if (cleanName && cleanTag) {
    params.set('username', `ilike.*${cleanName}*`);
    params.set('tag', `eq.${cleanTag}`);
  } else if (cleanName) {
    params.set('username', `ilike.*${cleanName}*`);
  } else {
    return [];
  }

  try {
    const resp = await fetch(`${SUPABASE_URL}/rest/v1/profiles?${params.toString()}`, {
      headers: baseHeaders(accessToken),
    });
    if (!resp.ok) return [];
    return (await resp.json()) as FlowlyProfile[];
  } catch {
    return [];
  }
}

export async function fetchFriendships(
  userId: string,
  accessToken: string,
): Promise<FriendshipEntry[]> {
  if (!isSupabaseConfigured()) return [];
  const resp = await supabaseFetch(
    `${SUPABASE_URL}/rest/v1/friendships?or=(user_id.eq.${encodeURIComponent(userId)},friend_id.eq.${encodeURIComponent(userId)})&select=id,user_id,friend_id,status`,
    { headers: baseHeaders(accessToken) },
    8000,
  );
  if (!resp.ok) {
    throw new Error(`HTTP ${resp.status}`);
  }
  const rows = (await resp.json()) as Array<{
    id: string;
    user_id: string;
    friend_id: string;
    status: 'pending' | 'accepted';
  }>;
  if (!rows.length) return [];

  const otherIds = Array.from(
    new Set(rows.map((r) => (r.user_id === userId ? r.friend_id : r.user_id))),
  );
  const profResp = await supabaseFetch(
    `${SUPABASE_URL}/rest/v1/profiles?id=in.(${otherIds.map((id) => encodeURIComponent(id)).join(',')})&select=*`,
    { headers: baseHeaders(accessToken) },
    8000,
  );
  if (!profResp.ok) {
    throw new Error(`HTTP ${profResp.status}`);
  }
  const profiles = (await profResp.json()) as FlowlyProfile[];
  const byId = new Map(profiles.map((p) => [p.id, p]));

  const out: FriendshipEntry[] = [];
  for (const r of rows) {
    const otherId = r.user_id === userId ? r.friend_id : r.user_id;
    const prof = byId.get(otherId);
    if (!prof) continue;
    const direction =
      r.status === 'accepted'
        ? 'accepted'
        : r.user_id === userId
          ? 'outgoing'
          : 'incoming';
    out.push({
      friendshipId: r.id,
      status: r.status,
      direction,
      profile: prof,
    });
  }
  return out;
}

export async function sendFriendRequest(
  userId: string,
  friendId: string,
  accessToken: string,
): Promise<void> {
  if (!isSupabaseConfigured()) throw new Error('Supabase не настроен');
  const resp = await fetch(`${SUPABASE_URL}/rest/v1/friendships`, {
    method: 'POST',
    headers: baseHeaders(accessToken),
    body: JSON.stringify({ user_id: userId, friend_id: friendId, status: 'pending' }),
  });
  if (!resp.ok) {
    const errText = await resp.text().catch(() => '');
    if (resp.status === 409 || errText.includes('23505')) {
      throw new Error('Заявка уже отправлена или вы уже в друзьях');
    }
    if (resp.status === 404 || errText.includes('friendships')) {
      throw new Error('Таблица friendships не найдена в Supabase — выполните SQL-миграцию');
    }
    throw new Error(`Ошибка Supabase (${resp.status}): ${errText || 'не удалось отправить заявку'}`);
  }
}

export async function acceptFriendRequest(friendshipId: string, accessToken: string): Promise<void> {
  const resp = await fetch(
    `${SUPABASE_URL}/rest/v1/friendships?id=eq.${encodeURIComponent(friendshipId)}`,
    {
      method: 'PATCH',
      headers: baseHeaders(accessToken),
      body: JSON.stringify({ status: 'accepted' }),
    },
  );
  if (!resp.ok) throw new Error('Не удалось принять заявку');
}

export async function removeFriendship(friendshipId: string, accessToken: string): Promise<void> {
  const resp = await fetch(
    `${SUPABASE_URL}/rest/v1/friendships?id=eq.${encodeURIComponent(friendshipId)}`,
    {
      method: 'DELETE',
      headers: baseHeaders(accessToken),
    },
  );
  if (!resp.ok) throw new Error('Не удалось удалить из друзей');
}

export function computeTasteMatch(a?: string[], b?: string[]): number | null {
  if (!a?.length || !b?.length) return null;
  const setA = new Set(a.map((x) => x.trim().toLowerCase()).filter(Boolean));
  const setB = new Set(b.map((x) => x.trim().toLowerCase()).filter(Boolean));
  if (!setA.size || !setB.size) return null;
  let shared = 0;
  for (const item of setA) {
    if (setB.has(item)) shared++;
  }
  const union = new Set([...setA, ...setB]).size;
  return union ? Math.round((shared / union) * 100) : 0;
}

export async function ingestListeningEventsRpc(
  session: SupabaseSession,
  deviceId: string,
  events: import('./listeningTracker').QueuedListenEvent[],
): Promise<{
  inserted_count: number;
  added_seconds: number;
  actual_seconds: number;
  legacy_migrated_seconds: number;
  total_seconds: number;
  total_minutes: number;
  total_plays: number;
} | null> {
  if (!session?.access_token) return null;
  try {
    const resp = await fetch(`${SUPABASE_URL}/rest/v1/rpc/ingest_listening_events`, {
      method: 'POST',
      headers: baseHeaders(session.access_token),
      body: JSON.stringify({ p_device_id: deviceId, p_events: events }),
    });
    if (!resp.ok) return null;
    return await resp.json();
  } catch {
    return null;
  }
}

export async function migrateLegacyListeningStatsRpc(
  session: SupabaseSession,
  migrationId: string,
  deviceId: string,
  legacySeconds: number,
  legacyPlays: number,
): Promise<{
  already_migrated: boolean;
  actual_seconds: number;
  legacy_migrated_seconds: number;
  total_seconds: number;
  total_minutes: number;
} | null> {
  if (!session?.access_token) return null;
  try {
    const resp = await fetch(`${SUPABASE_URL}/rest/v1/rpc/migrate_legacy_listening_stats`, {
      method: 'POST',
      headers: baseHeaders(session.access_token),
      body: JSON.stringify({
        p_migration_id: migrationId,
        p_device_id: deviceId,
        p_legacy_seconds: legacySeconds,
        p_legacy_plays: legacyPlays,
      }),
    });
    if (!resp.ok) return null;
    return await resp.json();
  } catch {
    return null;
  }
}

export async function fetchMyCloudListeningStatsRpc(
  session: SupabaseSession,
  tzOffsetMin: number,
): Promise<import('./cloudStatsSync').CloudListeningStats | null> {
  if (!session?.access_token) return null;
  try {
    const resp = await fetch(`${SUPABASE_URL}/rest/v1/rpc/get_my_listening_stats`, {
      method: 'POST',
      headers: baseHeaders(session.access_token),
      body: JSON.stringify({ p_tz_offset_min: tzOffsetMin }),
    });
    if (!resp.ok) return null;
    return await resp.json();
  } catch {
    return null;
  }
}

export function createSupabaseStatsTransport(
  getSession: () => SupabaseSession | null,
): import('./cloudStatsSync').CloudStatsTransport {
  return {
    ingestEvents: (deviceId, events) => {
      const s = getSession();
      if (!s) return Promise.resolve(null);
      return ingestListeningEventsRpc(s, deviceId, events);
    },
    migrateLegacy: (migrationId, deviceId, legacySeconds, legacyPlays) => {
      const s = getSession();
      if (!s) return Promise.resolve(null);
      return migrateLegacyListeningStatsRpc(s, migrationId, deviceId, legacySeconds, legacyPlays);
    },
    fetchStats: (tzOffsetMin) => {
      const s = getSession();
      if (!s) return Promise.resolve(null);
      return fetchMyCloudListeningStatsRpc(s, tzOffsetMin);
    },
  };
}
