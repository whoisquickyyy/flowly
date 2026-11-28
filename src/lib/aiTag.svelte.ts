// Проверка треков на ИИ-музыку через slopless.art (порт из yandex-music-client aiTag.ts).
// Track.id у Яндекса в Flowly — «ym:<число>», slopless принимает голое число:
// храним метки по ПОЛНОМУ id (чтобы isAiTrack(track.id) работал), в API шлём число.

import * as api from './api';

const FLUSH_DELAY_MS = 120;
// Ограничение одного flush: UI шлёт только видимые треки, но очередь может быть длинной
const MAX_BATCH = 60;

const trackAi = $state<Record<string, boolean>>({});
const requestedTracks = new Set<string>();
// очередь: полный id (ym:…) → числовой id для API
let trackQueue = new Map<string, string>();
let trackTimer: ReturnType<typeof setTimeout> | null = null;

function numericId(id: string): string | null {
  const m = /^ym:(\d+)$/.exec(id);
  if (m) return m[1];
  if (/^\d+$/.test(id)) return id;
  return null;
}

async function flushTracks() {
  trackTimer = null;
  const entries = [...trackQueue.entries()].slice(0, MAX_BATCH);
  for (const [orig] of entries) trackQueue.delete(orig);
  if (!entries.length) return;
  // В очереди ещё есть — планируем следующий flush
  if (trackQueue.size > 0 && trackTimer === null) {
    trackTimer = setTimeout(() => void flushTracks(), FLUSH_DELAY_MS);
  }
  try {
    const results = await api.aiCheckTracks(entries.map(([, num]) => num));
    // Ответ приходит с голым числовым id — мапим обратно в полный
    const byNum = new Map(entries.map(([orig, num]) => [num, orig]));
    for (const r of results) {
      const orig = byNum.get(r.id);
      if (orig) trackAi[orig] = r.ai;
    }
  } catch {
    // тихо: нет сети/сервера — считаем «не ИИ» (отсутствие в map = false)
  }
}

export function ensureAiTracks(ids: Array<string | null | undefined>): void {
  let scheduled = false;
  for (const id of ids) {
    if (!id || requestedTracks.has(id)) continue;
    const num = numericId(id);
    if (!num) continue; // не яндекс-числовой id (soundcloud/local) — не проверяем
    requestedTracks.add(id);
    trackQueue.set(id, num);
    scheduled = true;
  }
  if (scheduled && trackTimer === null) {
    trackTimer = setTimeout(() => void flushTracks(), FLUSH_DELAY_MS);
  }
}

export function isAiTrack(id: string | null | undefined): boolean {
  return !!id && trackAi[id] === true;
}

// Доля ИИ-треков среди уже проверенных треков артиста (порог 5%, как в slopless)
export function isAiArtistByTracks(tracks: Array<{ id: string }>): boolean {
  const ids = tracks.map((t) => t.id).filter((id) => id in trackAi);
  if (ids.length < 5) return false;
  const aiCount = ids.filter((id) => trackAi[id]).length;
  return aiCount / ids.length >= 0.05;
}

export function resetAiTags(): void {
  for (const k of Object.keys(trackAi)) delete trackAi[k];
  requestedTracks.clear();
  trackQueue.clear();
}
