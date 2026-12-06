// AutoEQ (jaakkopasanen/AutoEq): поиск по 4000+ профилей наушников и IEM
// и загрузка 10-полосной компенсации (FixedBandEQ.txt -> Preamp + 10 полос).

export interface AutoEqEntry {
  name: string;
  source: string;
  path: string;
}

const INDEX_CACHE_KEY = 'flowly_autoeq_index_v1';
const INDEX_TTL_MS = 7 * 24 * 60 * 60 * 1000;
const AUTOEQ_RAW_BASE =
  'https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results';

let memIndex: AutoEqEntry[] | null = null;
let indexPromise: Promise<AutoEqEntry[]> | null = null;

function parseIndexMd(md: string): AutoEqEntry[] {
  const out: AutoEqEntry[] = [];
  // Формат строк в results/INDEX.md: - [Model Name](./oratory1990/over-ear/Model%20Name)
  const re = /^\s*-\s+\[([^\]]+)\]\(\.\/([^)]+)\)/gm;
  let m: RegExpExecArray | null;
  while ((m = re.exec(md)) !== null) {
    const name = m[1].trim();
    const relPath = m[2].trim();
    const firstSeg = relPath.split('/')[0] || 'AutoEq';
    if (name && relPath) {
      out.push({ name, source: firstSeg, path: relPath });
    }
  }
  return out;
}

export async function loadAutoEqIndex(): Promise<AutoEqEntry[]> {
  if (memIndex && memIndex.length > 0) return memIndex;
  if (indexPromise) return indexPromise;

  indexPromise = (async () => {
    try {
      if (typeof localStorage !== 'undefined') {
        const raw = localStorage.getItem(INDEX_CACHE_KEY);
        if (raw) {
          const parsed = JSON.parse(raw) as { ts: number; items: AutoEqEntry[] };
          if (
            parsed?.items?.length > 100 &&
            Date.now() - (parsed.ts || 0) < INDEX_TTL_MS
          ) {
            memIndex = parsed.items;
            return memIndex;
          }
        }
      }
    } catch {
      // ignore cache read error
    }

    const res = await fetch(`${AUTOEQ_RAW_BASE}/INDEX.md`);
    if (!res.ok) throw new Error(`AutoEQ INDEX HTTP ${res.status}`);
    const md = await res.text();
    const items = parseIndexMd(md);
    if (items.length === 0) throw new Error('Пустой индекс AutoEQ');
    memIndex = items;
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(
          INDEX_CACHE_KEY,
          JSON.stringify({ ts: Date.now(), items }),
        );
      }
    } catch {
      // ignore quota
    }
    return items;
  })();

  try {
    return await indexPromise;
  } finally {
    indexPromise = null;
  }
}

export function searchAutoEq(
  index: AutoEqEntry[],
  query: string,
  limit = 24,
): AutoEqEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const tokens = q.split(/\s+/).filter(Boolean);
  const scored: { entry: AutoEqEntry; score: number }[] = [];

  for (const entry of index) {
    const low = entry.name.toLowerCase();
    if (!tokens.every((t) => low.includes(t))) continue;
    let score = 0;
    if (low === q) score += 100;
    else if (low.startsWith(q)) score += 60;
    if (entry.source === 'oratory1990') score += 20;
    else if (entry.source === 'crinacle') score += 15;
    score -= entry.name.length * 0.1;
    scored.push({ entry, score });
  }

  scored.sort((a, b) => b.score - a.score);
  return scored.slice(0, limit).map((s) => s.entry);
}

export interface AutoEqProfile {
  name: string;
  preampDb: number;
  bands: number[];
}

const ACTIVE_AUTOEQ_KEY = 'flowly_active_autoeq_v1';
const SAVED_AUTOEQ_KEY = 'flowly_saved_autoeq_v1';
const DEVICE_AUTOEQ_KEY = 'flowly_device_autoeq_v1';
let memActiveAutoEq: AutoEqProfile | null | undefined = undefined;
let memActiveDevId: string | null = null;

function currentOutputDevId(): string {
  if (typeof localStorage === 'undefined') return 'default';
  return localStorage.getItem('flowly_audio_output_id') || 'default';
}

export function getSavedAutoEqList(): AutoEqProfile[] {
  try {
    if (typeof localStorage !== 'undefined') {
      const raw = localStorage.getItem(SAVED_AUTOEQ_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as AutoEqProfile[];
        if (Array.isArray(parsed)) {
          return parsed.filter((p) => p && typeof p.name === 'string' && Array.isArray(p.bands));
        }
      }
    }
  } catch {
    // ignore
  }
  return [];
}

function writeSavedAutoEqList(list: AutoEqProfile[]): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(SAVED_AUTOEQ_KEY, JSON.stringify(list.slice(0, 20)));
    }
  } catch {
    // ignore
  }
}

export function saveAutoEqToList(profile: AutoEqProfile): AutoEqProfile[] {
  const existing = getSavedAutoEqList().filter((p) => p.name !== profile.name);
  const next = [profile, ...existing].slice(0, 20);
  writeSavedAutoEqList(next);
  return next;
}

export function removeSavedAutoEq(name: string): AutoEqProfile[] {
  const next = getSavedAutoEqList().filter((p) => p.name !== name);
  writeSavedAutoEqList(next);
  return next;
}

export function getActiveAutoEq(deviceId?: string): AutoEqProfile | null {
  const dev = deviceId || currentOutputDevId();
  if (memActiveAutoEq !== undefined && memActiveDevId === dev) return memActiveAutoEq;
  try {
    if (typeof localStorage !== 'undefined') {
      const devRaw = localStorage.getItem(DEVICE_AUTOEQ_KEY);
      if (devRaw) {
        const map = JSON.parse(devRaw) as Record<string, AutoEqProfile | null>;
        if (Object.prototype.hasOwnProperty.call(map, dev)) {
          const devProf = map[dev];
          if (devProf && typeof devProf.name === 'string' && Array.isArray(devProf.bands)) {
            memActiveAutoEq = devProf;
            memActiveDevId = dev;
            return memActiveAutoEq;
          }
          memActiveAutoEq = null;
          memActiveDevId = dev;
          return null;
        }
      }
      const raw = localStorage.getItem(ACTIVE_AUTOEQ_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as AutoEqProfile;
        if (parsed && typeof parsed.name === 'string' && Array.isArray(parsed.bands)) {
          memActiveAutoEq = parsed;
          memActiveDevId = dev;
          saveAutoEqToList(parsed);
          return memActiveAutoEq;
        }
      }
    }
  } catch {
    // ignore
  }
  memActiveAutoEq = null;
  memActiveDevId = dev;
  return null;
}

export function setActiveAutoEq(profile: AutoEqProfile | null, deviceId?: string): void {
  const dev = deviceId || currentOutputDevId();
  memActiveAutoEq = profile;
  memActiveDevId = dev;
  try {
    if (typeof localStorage !== 'undefined') {
      const devRaw = localStorage.getItem(DEVICE_AUTOEQ_KEY);
      const map = devRaw ? (JSON.parse(devRaw) as Record<string, AutoEqProfile | null>) : {};
      map[dev] = profile;
      localStorage.setItem(DEVICE_AUTOEQ_KEY, JSON.stringify(map));

      if (profile) {
        localStorage.setItem(ACTIVE_AUTOEQ_KEY, JSON.stringify(profile));
        saveAutoEqToList(profile);
      } else {
        localStorage.removeItem(ACTIVE_AUTOEQ_KEY);
      }
    }
  } catch {
    // ignore
  }
}

export function refreshActiveAutoEqForDevice(deviceId?: string): AutoEqProfile | null {
  memActiveAutoEq = undefined;
  memActiveDevId = null;
  return getActiveAutoEq(deviceId);
}

const TARGET_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

export async function fetchAutoEqProfile(entry: AutoEqEntry): Promise<AutoEqProfile> {
  const fileName = encodeURIComponent(`${entry.name} FixedBandEQ.txt`);
  const url = `${AUTOEQ_RAW_BASE}/${entry.path}/${fileName}`;
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`Не удалось загрузить профиль (${res.status})`);
  }
  const txt = await res.text();
  let preampDb = 0;
  const bands = new Array(10).fill(0);

  for (const line of txt.split(/\r?\n/)) {
    const pm = line.match(/^Preamp:\s*(-?\d+(?:\.\d+)?)\s*dB/i);
    if (pm) {
      preampDb = Math.max(-15, Math.min(12, parseFloat(pm[1])));
      continue;
    }
    const fm = line.match(/Fc\s+(\d+(?:\.\d+)?)\s*Hz\s+Gain\s+(-?\d+(?:\.\d+)?)\s*dB/i);
    if (fm) {
      const hz = parseFloat(fm[1]);
      const gain = Math.max(-12, Math.min(12, parseFloat(fm[2])));
      let bestIdx = 0;
      let bestDist = Infinity;
      for (let i = 0; i < TARGET_FREQS.length; i++) {
        const d = Math.abs(Math.log2(hz / TARGET_FREQS[i]));
        if (d < bestDist) {
          bestDist = d;
          bestIdx = i;
        }
      }
      bands[bestIdx] = Math.round(gain * 10) / 10;
    }
  }

  return {
    name: entry.name,
    preampDb: Math.round(preampDb * 10) / 10,
    bands,
  };
}
