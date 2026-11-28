// Обход цензуры Яндекс Музыки через базу FckCensorData:
// карта «ID цензурной версии → прямой URL звука без цензуры».
// Порт из yandex-music-client (desktop/src/lib/censor.ts).

import * as api from './api';

const LIST_URL =
  'https://raw.githubusercontent.com/Hazzz895/FckCensorData/refs/heads/main/list.json';
const CACHE_KEY = 'flowly.censor.map';
const TTL = 1000 * 60 * 60 * 24;

let map: Record<string, string> = {};
let loaded = false;
let loading: Promise<void> | null = null;

// Реактивный счётчик версий карты: эффекты плеера читают его, чтобы подмена
// применялась, как только список догрузится (в т.ч. после cache-miss)
export const censorVersion = $state({ n: 0 });

// База хранит голые числовые ID Яндекса; у нас треки — «ym:14027490». Отдаём число.
function key(id: string): string {
  const s = String(id ?? '');
  const m = /^ym:(\d+)$/.exec(s) ?? /^(\d+)$/.exec(s);
  return m ? m[1] : s;
}

function loadCache(): Record<string, string> | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as {
      at: number;
      map: Record<string, string>;
    };
    if (!parsed || typeof parsed.map !== 'object' || !parsed.map) return null;
    if (Date.now() - (parsed.at || 0) > TTL) return null;
    return parsed.map;
  } catch {
    return null;
  }
}

function persist(): void {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify({ at: Date.now(), map }));
  } catch {
    // ignore
  }
}

function extractTracks(data: unknown): Record<string, string> | null {
  const tracks =
    data && typeof data === 'object'
      ? ((data as { tracks?: Record<string, unknown> }).tracks ?? data)
      : {};
  if (!tracks || typeof tracks !== 'object') return null;
  const next: Record<string, string> = {};
  let count = 0;
  for (const [id, url] of Object.entries(tracks as Record<string, unknown>)) {
    if (typeof url === 'string' && url) {
      next[key(String(id))] = url;
      count += 1;
    }
  }
  return count > 0 ? next : null;
}

let failGen = 0;

export async function ensureCensorList(): Promise<void> {
  if (loaded) return;
  const cached = loadCache();
  if (cached) {
    map = cached;
    loaded = true;
    censorVersion.n += 1;
    return;
  }
  if (loading) return loading;
  const myGen = ++failGen;
  loading = (async () => {
    let next: Record<string, string> | null = null;
    // 1) обычный fetch из вебвью
    try {
      const r = await fetch(LIST_URL);
      if (r.ok) next = extractTracks(await r.json());
    } catch {
      // DNS/сеть вебвью могут быть блокированы (ERR_NAME_NOT_RESOLVED) — Rust ниже
    }
    // 2) резерв: та же база через reqwest на стороне Rust (свой DNS, без CORS)
    if (!next) {
      try {
        const tracks = await api.censorFetchList();
        next = extractTracks({ tracks });
      } catch {
        // оба пути недоступны
      }
    }
    if (next) {
      map = next;
      persist();
      censorVersion.n += 1;
    } else {
      // сеть могла ожить — разрешаем повтор через минуту
      setTimeout(() => {
        if (failGen === myGen) loaded = false;
      }, 60_000);
    }
    loaded = true;
    loading = null;
  })();
  return loading;
}

export function isCensored(id: string | null | undefined): boolean {
  if (!id) return false;
  return Boolean(map[key(String(id))]);
}

export function censorUrl(id: string | null | undefined): string | null {
  if (!id) return null;
  return map[key(String(id))] ?? null;
}

// Приоритет «оригинала» для конкретного трека (пользователь предпочитает цензурную версию)
const PREFER_KEY = 'flowly.censor.prefer';

type Preference = 'clean' | 'original';

function readPrefer(): Record<string, Preference> {
  try {
    const raw = localStorage.getItem(PREFER_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, Preference>;
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

let prefer: Record<string, Preference> = readPrefer();

function persistPrefer(): boolean {
  try {
    localStorage.setItem(PREFER_KEY, JSON.stringify(prefer));
    return true;
  } catch {
    return false;
  }
}

export function prefersOriginal(id: string | null | undefined): boolean {
  if (!id) return false;
  return prefer[key(String(id))] === 'original';
}

export function setPrefersOriginal(
  id: string | null | undefined,
  value: boolean,
): boolean {
  if (!id) return false;
  const k = key(String(id));
  if (value) prefer[k] = 'original';
  else delete prefer[k];
  return persistPrefer();
}
