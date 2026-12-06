// Синхронизация Jam-комнаты: порт логики Together из yandex-music-client
// (host-authoritative state + ready-gating + drift correction).
// Транспорт наш — Supabase Realtime / Relay, протокол сообщений их.

import type { Track } from './types';

export const DRIFT_LIMIT = 1.2; // сек: расхождение позиции, при котором гость делает seek
export const HEARTBEAT_MS = 1000; // тик синхронизации
export const RESEND_MS = 5000; // полный пуш состояния раз в 5 секунд
export const PUSH_DEBOUNCE = 80; // дебаунс пушей при локальных изменениях
export const QUEUE_LIMIT = 120;
export const SYNC_BUDGET = 40 * 1024; // байт: потолок payload с очередью

/** Полное состояние хоста: трек + позиция + очередь (или лёгкий пульс без неё) */
export interface JamStatePayload {
  kind: 'state';
  trackId: string | null;
  positionMs: number;
  paused: boolean;
  updatedAt: number;
  title: string | null;
  track: Track | null;
  queue: Track[];
  index: number;
}

/** Гость сообщает хосту, готов ли его плеер к воспроизведению */
export interface JamReadyPayload {
  kind: 'ready';
  trackId: string | null;
  ready: boolean;
}

/** Заметка в чат */
export interface JamNotePayload {
  kind: 'note';
  text: string;
}

/** Обновление музыкального вкуса участника */
export interface JamTastePayload {
  kind: 'taste';
  tasteLabel: string;
  trackCount: number;
  tracks: Track[];
}

/** Голос участника за пропуск текущего трека */
export interface JamSkipVotePayload {
  kind: 'skip_vote';
}

/** Быстрая реакция на текущий трек */
export interface JamReactPayload {
  kind: 'react';
  emoji: string;
}

export type JamSyncPayload =
  | JamStatePayload
  | JamReadyPayload
  | JamNotePayload
  | JamTastePayload
  | JamSkipVotePayload
  | JamReactPayload;

export interface JamPlayerSnapshot {
  currentTrack: Track | null;
  queue: Track[];
  positionSec: number;
  isPlaying: boolean;
}

/** NTP-калибровка смещения часов относительно релея (порт логики clock.rs из ym-sync) */
export class ClockSampler {
  private samples: { rttMs: number; offsetMs: number }[] = [];
  private readonly maxSamples = 16;

  push(c0: number, s: number, c1: number): void {
    const rttMs = Math.max(0, c1 - c0);
    const offsetMs = s - (c0 + Math.floor(rttMs / 2));
    if (this.samples.length >= this.maxSamples) {
      this.samples.shift();
    }
    this.samples.push({ rttMs, offsetMs });
  }

  reset(): void {
    this.samples = [];
  }

  /** Смещение в мс, которое нужно прибавить к Date.now(), чтобы получить время релея */
  offsetMs(): number {
    if (this.samples.length === 0) return 0;
    const byRtt = [...this.samples].sort((a, b) => a.rttMs - b.rttMs);
    const fast = byRtt.slice(0, Math.max(1, Math.floor(byRtt.length / 2)));
    const offsets = fast.map((x) => x.offsetMs).sort((a, b) => a - b);
    return offsets[Math.floor(offsets.length / 2)];
  }
}

/** Собрать состояние хоста: с очередью (полный пуш) или лёгкий пульс без неё */
export function buildState(
  host: JamPlayerSnapshot,
  withQueue = true,
  clockOffsetMs = 0,
): JamStatePayload {
  const trackId = host.currentTrack?.id ?? null;
  const queueTracks = host.queue;
  const index = trackId ? queueTracks.findIndex((t) => t.id === trackId) : -1;

  const base: JamStatePayload = {
    kind: 'state',
    trackId,
    positionMs: Math.round(host.positionSec * 1000),
    paused: !host.isPlaying,
    updatedAt: Math.round(Date.now() + clockOffsetMs),
    title: host.currentTrack?.title ?? null,
    track: host.currentTrack,
    queue: [],
    index: Math.max(0, index),
  };

  if (!withQueue) return base;

  // Бюджет payload: обрезаем очередь вокруг текущего трека, пока не влезает
  let list = queueTracks.slice(0, QUEUE_LIMIT);
  let idx = Math.max(0, index);
  let payload: JamStatePayload = { ...base, queue: list, index: idx };

  let guard = 0;
  while (JSON.stringify(payload).length > SYNC_BUDGET && guard < 40) {
    guard += 1;
    if (list.length > idx + 6) {
      list = list.slice(0, list.length - 8); // режем хвост
    } else if (idx > 6) {
      list = list.slice(8); // режем начало
      idx = Math.max(0, idx - 8);
    } else {
      break;
    }
    payload = { ...base, queue: list, index: idx };
  }

  return payload;
}

/** Ожидаемая позиция гостя: позиция хоста + лаг с момента отправки (с учётом смещения часов) */
export function expectedPosition(payload: JamStatePayload, clockOffsetMs = 0): number {
  const nowServer = Date.now() + clockOffsetMs;
  const lag = payload.paused ? 0 : Math.max(0, nowServer - payload.updatedAt) / 1000;
  return payload.positionMs / 1000 + lag;
}

/** Найти стартовый индекс в очереди хоста: сначала по точному trackId, затем по index */
export function findStartIndex(queue: Track[], index: number, trackId: string | null): number {
  if (trackId) {
    const at = queue.findIndex((t) => t.id === trackId);
    if (at >= 0) return at;
  }
  if (index >= 0 && index < queue.length) return index;
  return 0;
}
