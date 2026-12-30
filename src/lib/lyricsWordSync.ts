// Пословный караоке-синк из Inzx:
// lrc.red (TTML) → BiniLyrics (TTML) → BetterLyrics & Portato (TTML) → LyricsPlus (6 зеркал, syllabus)
import type { LyricsLine, LyricsWord, Track } from './types';

export interface WordSyncedResult {
  source: string;
  lines: LyricsLine[];
}

const wordLyricsCache = new Map<string, WordSyncedResult>();

function cleanTitle(raw: string): string {
  return raw
    .replace(/\s*[([【].*?[)\]】]/g, '')
    .replace(/\s+-\s+.*$/, '')
    .trim();
}

function cleanArtist(raw: string): string {
  return raw.split(/,|&|\sfeat\.?\s|\sft\.?\s/i)[0].trim();
}

function normMatch(s: string): string {
  return s
    .toLowerCase()
    .replace(/[([【].*?[)\]】]/g, ' ')
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

async function fetchWithTimeout(url: string, timeoutMs = 5000): Promise<Response | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(url, { signal: controller.signal });
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function parseClockMs(raw: string): number {
  const s = raw.trim();
  if (!s) return 0;
  if (s.endsWith('s') && !s.includes(':')) {
    return Math.round(parseFloat(s.slice(0, -1)) * 1000) || 0;
  }
  const parts = s.split(':').map((p) => parseFloat(p));
  if (parts.some((n) => Number.isNaN(n))) return 0;
  if (parts.length === 3) {
    return Math.round((parts[0] * 3600 + parts[1] * 60 + parts[2]) * 1000);
  }
  if (parts.length === 2) {
    return Math.round((parts[0] * 60 + parts[1]) * 1000);
  }
  return Math.round(parts[0] * 1000);
}

export function parseTtmlLyrics(ttml: string): LyricsLine[] {
  if (typeof DOMParser === 'undefined' || !ttml.includes('<')) return [];
  const doc = new DOMParser().parseFromString(ttml, 'application/xml');
  const pNodes = Array.from(doc.querySelectorAll('p'));
  const lines: LyricsLine[] = [];

  for (const p of pNodes) {
    const beginAttr = p.getAttribute('begin');
    if (!beginAttr) continue;
    const lineMs = parseClockMs(beginAttr);
    const spanNodes = Array.from(p.querySelectorAll('span[begin]'));

    if (spanNodes.length > 0) {
      const words: LyricsWord[] = [];
      let curText = '';
      let curStart = 0;

      const flush = () => {
        if (curText) {
          words.push({ timeMs: curStart, text: curText });
          curText = '';
        }
      };

      const walk = (node: Node) => {
        if (node.nodeType === 3) {
          if (/\s/.test(node.textContent || '')) {
            flush();
          }
          return;
        }
        if (node.nodeType !== 1) return;
        const el = node as Element;
        if (el.tagName.toLowerCase() === 'span' && el.hasAttribute('begin') && !el.querySelector('span[begin]')) {
          const wBegin = el.getAttribute('begin');
          const raw = el.textContent || '';
          if (/^\s/.test(raw)) {
            flush();
          }
          const txt = raw.trim();
          if (wBegin && txt) {
            if (!curText) curStart = parseClockMs(wBegin);
            curText += txt;
          }
          if (/\s$/.test(raw)) {
            flush();
          }
          return;
        }
        for (const child of Array.from(el.childNodes)) {
          walk(child);
        }
      };

      for (const child of Array.from(p.childNodes)) {
        walk(child);
      }
      flush();

      const lineText = words.map((w) => w.text).join(' ').trim();
      if (lineText) {
        lines.push({ timeMs: lineMs, text: lineText, words });
      }
    } else {
      const lineText = (p.textContent || '').replace(/\s+/g, ' ').trim();
      if (lineText) {
        lines.push({ timeMs: lineMs, text: lineText });
      }
    }
  }

  return lines.sort((a, b) => (a.timeMs ?? 0) - (b.timeMs ?? 0));
}

function hasWordTimings(lines: LyricsLine[]): boolean {
  return lines.some((l) => l.words && l.words.length > 0);
}

// 1. lrc.red (Apple Music TTML по ISRC)
async function fetchLrcRed(track: Track, title: string, artist: string): Promise<WordSyncedResult | null> {
  const q = `${title} ${artist}`.trim();
  const res = await fetchWithTimeout(
    `https://lrc.red/search.json?${new URLSearchParams({ q }).toString()}`,
    5500,
  );
  if (!res?.ok) return null;
  const data = (await res.json()) as {
    hits?: Array<{ title?: string; artist?: string; duration?: number; isrc?: string }>;
  };
  const hits = data?.hits ?? [];
  if (hits.length === 0) return null;

  const wantTitle = normMatch(title);
  const wantArtists = new Set(normMatch(artist).split(' ').filter((w) => w.length > 1));
  let best: (typeof hits)[number] | null = null;
  let bestScore = Infinity;

  for (const hit of hits) {
    const hitTitle = normMatch(hit.title || '');
    if (!hitTitle) continue;
    if (hitTitle !== wantTitle && !hitTitle.startsWith(wantTitle) && !wantTitle.startsWith(hitTitle)) {
      continue;
    }
    const hitArtists = new Set(normMatch(hit.artist || '').split(' '));
    let hasArtistOverlap = wantArtists.size === 0;
    for (const a of wantArtists) {
      if (hitArtists.has(a)) {
        hasArtistOverlap = true;
        break;
      }
    }
    if (!hasArtistOverlap) continue;

    let diff = 0;
    if (track.duration > 0 && typeof hit.duration === 'number') {
      diff = Math.abs(hit.duration - track.duration);
      if (diff > 6) continue;
    }
    const score = diff + (hitTitle === wantTitle ? 0 : 3);
    if (score < bestScore) {
      bestScore = score;
      best = hit;
    }
  }

  const isrc = best?.isrc?.trim().toUpperCase();
  if (!isrc || !/^[A-Z]{2}[A-Z0-9]{3}\d{7}$/.test(isrc)) return null;

  const ttmlRes = await fetchWithTimeout(`https://lrc.red/s/${isrc}.ttml`, 5500);
  if (!ttmlRes?.ok) return null;
  const ttml = await ttmlRes.text();
  const lines = parseTtmlLyrics(ttml);
  if (!hasWordTimings(lines)) return null;
  return { source: 'lrc.red · Пословно', lines };
}

// 2. BiniLyrics (TTML)
async function fetchBiniLyrics(track: Track, title: string, artist: string): Promise<WordSyncedResult | null> {
  const params = new URLSearchParams({ track: title, artist });
  if (track.album) params.set('album', track.album);
  if (track.duration > 0) params.set('duration', String(Math.round(track.duration)));

  const res = await fetchWithTimeout(`https://lyrics-api.binimum.org/?${params.toString()}`, 5500);
  if (!res?.ok) return null;
  const data = (await res.json()) as { results?: Array<{ lyricsUrl?: string }> };
  const lyricsUrl = data?.results?.[0]?.lyricsUrl;
  if (!lyricsUrl) return null;

  const ttmlRes = await fetchWithTimeout(lyricsUrl, 5500);
  if (!ttmlRes?.ok) return null;
  const ttml = await ttmlRes.text();
  const lines = parseTtmlLyrics(ttml);
  if (!hasWordTimings(lines)) return null;
  return { source: 'BiniLyrics · Пословно', lines };
}

// 3. BetterLyrics & BetterLyrics Portato (QQ)
async function fetchBetterLyrics(
  track: Track,
  title: string,
  artist: string,
  portato = false,
): Promise<WordSyncedResult | null> {
  const params = new URLSearchParams({ s: title, a: artist });
  if (track.duration > 0) params.set('d', String(Math.round(track.duration)));
  const endpoint = portato
    ? 'https://lyrics-api.boidu.dev/qq/getLyrics'
    : 'https://lyrics-api.boidu.dev/getLyrics';

  const res = await fetchWithTimeout(`${endpoint}?${params.toString()}`, 5000);
  if (!res?.ok) return null;
  const data = (await res.json()) as { ttml?: string };
  if (!data?.ttml) return null;
  const lines = parseTtmlLyrics(data.ttml);
  if (!hasWordTimings(lines)) return null;
  return { source: portato ? 'BetterLyrics QQ · Пословно' : 'BetterLyrics · Пословно', lines };
}

// 4. LyricsPlus (YouLy+ с 6 зеркалами и пословным syllabus)
const LYRICSPLUS_MIRRORS = [
  'https://lyricsplus.prjktla.my.id',
  'https://lyricsplus.atomix.one',
  'https://lyricsplus.binimum.org',
  'https://lyricsplus.prjktla.workers.dev',
  'https://lyricsplus-seven.vercel.app',
  'https://lyrics-plus-backend.vercel.app',
];
let lastGoodLyricsPlusHost: string | null = null;

function mergeLyricsPlusSyllables(
  syllabus: Array<{ text?: string; time?: number; duration?: number }> | undefined,
): LyricsWord[] {
  if (!Array.isArray(syllabus) || syllabus.length === 0) return [];
  const words: LyricsWord[] = [];
  let cur = '';
  let start = 0;

  for (const s of syllabus) {
    const rawText = s.text;
    if (!rawText) continue;
    if (!rawText.trim()) {
      if (cur) {
        words.push({ timeMs: start, text: cur });
        cur = '';
      }
      continue;
    }
    if (typeof s.time !== 'number') continue;
    if (/^\s/.test(rawText) && cur) {
      words.push({ timeMs: start, text: cur });
      cur = '';
    }
    if (!cur) start = s.time;
    cur += rawText.trim();
    if (rawText.endsWith(' ') || rawText.endsWith('\t')) {
      words.push({ timeMs: start, text: cur });
      cur = '';
    }
  }
  if (cur) words.push({ timeMs: start, text: cur });
  return words;
}

async function fetchLyricsPlus(track: Track, title: string, artist: string): Promise<WordSyncedResult | null> {
  const params = new URLSearchParams({ title });
  if (artist) params.set('artist', artist);
  if (track.duration > 0) params.set('duration', String(Math.round(track.duration)));
  if (track.album) params.set('album', track.album);

  const hosts = lastGoodLyricsPlusHost
    ? [lastGoodLyricsPlusHost, ...LYRICSPLUS_MIRRORS.filter((h) => h !== lastGoodLyricsPlusHost)]
    : LYRICSPLUS_MIRRORS;

  for (const host of hosts.slice(0, 3)) {
    const res = await fetchWithTimeout(`${host}/v2/lyrics/get?${params.toString()}`, 4500);
    if (!res?.ok) continue;
    const data = (await res.json()) as {
      lyrics?: Array<{
        time?: number;
        text?: string;
        syllabus?: Array<{ text?: string; time?: number; duration?: number }>;
      }>;
    };
    const list = data?.lyrics;
    if (!Array.isArray(list) || list.length === 0) continue;

    const lines: LyricsLine[] = [];
    for (const item of list) {
      if (typeof item.time !== 'number') continue;
      const words = mergeLyricsPlusSyllables(item.syllabus);
      if (words.length > 0) {
        lines.push({
          timeMs: Math.min(item.time, words[0].timeMs),
          text: words.map((w) => w.text).join(' '),
          words,
        });
      } else if (item.text?.trim()) {
        lines.push({ timeMs: item.time, text: item.text.trim() });
      }
    }
    if (hasWordTimings(lines)) {
      lastGoodLyricsPlusHost = host;
      lines.sort((a, b) => (a.timeMs ?? 0) - (b.timeMs ?? 0));
      return { source: 'LyricsPlus · Пословно', lines };
    }
  }
  return null;
}

export async function fetchWordSyncedLyrics(track: Track): Promise<WordSyncedResult | null> {
  if (!track.title || !track.artist) return null;
  if (wordLyricsCache.has(track.id)) {
    return wordLyricsCache.get(track.id) ?? null;
  }

  const title = cleanTitle(track.title) || track.title;
  const artist = cleanArtist(track.artist) || track.artist;

  try {
    const candidates = await Promise.allSettled([
      fetchLrcRed(track, title, artist),
      fetchBiniLyrics(track, title, artist),
      fetchBetterLyrics(track, title, artist, false),
      fetchBetterLyrics(track, title, artist, true),
      fetchLyricsPlus(track, title, artist),
    ]);

    for (const c of candidates) {
      if (c.status === 'fulfilled' && c.value && c.value.lines.length > 0) {
        if (wordLyricsCache.has(track.id)) wordLyricsCache.delete(track.id);
        while (wordLyricsCache.size >= 60) {
          const oldest = wordLyricsCache.keys().next().value;
          if (oldest !== undefined) wordLyricsCache.delete(oldest);
          else break;
        }
        wordLyricsCache.set(track.id, c.value);
        return c.value;
      }
    }
    return null;
  } catch {
    return null;
  }
}
