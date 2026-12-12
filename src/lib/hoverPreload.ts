import * as api from './api';
import { behavior } from './behavior.svelte';
import type { Track } from './types';

const warmedIds = new Set<string>();
let hoverTimer: ReturnType<typeof setTimeout> | null = null;
let inFlightId: string | null = null;
let cachedPort: number | null = null;

async function resolveProxyPort(explicitPort: number): Promise<number> {
  if (explicitPort > 0) return explicitPort;
  if (cachedPort && cachedPort > 0) return cachedPort;
  try {
    const p = await api.getAudioProxyPort();
    if (p > 0) cachedPort = p;
    return p;
  } catch {
    return 0;
  }
}

/** Планирует предзагрузку трека при задержке курсора (280 мс) */
export function scheduleHoverPreload(track: Track | null | undefined, proxyPort = 0) {
  cancelHoverPreload();
  if (!behavior.hoverPreload || !track || track.source === 'local') return;
  if (warmedIds.has(track.id) || inFlightId === track.id) return;

  hoverTimer = setTimeout(() => {
    hoverTimer = null;
    void warmTrack(track, proxyPort);
  }, 280);
}

/** Отменяет отложенную предзагрузку при уводе курсора */
export function cancelHoverPreload() {
  if (hoverTimer) {
    clearTimeout(hoverTimer);
    hoverTimer = null;
  }
}

async function warmTrack(track: Track, explicitPort: number) {
  if (!behavior.hoverPreload || warmedIds.has(track.id)) return;
  inFlightId = track.id;
  try {
    const [url, proxyPort] = await Promise.all([
      track.playbackUrl ? Promise.resolve(track.playbackUrl) : api.revalidatePlaybackUrl(track).catch(() => null),
      resolveProxyPort(explicitPort),
    ]);
    if (!url || !url.startsWith('http')) return;
    if (proxyPort > 0) {
      const proxied = `http://127.0.0.1:${proxyPort}/proxy?source=${track.source}&url=${encodeURIComponent(url)}`;
      await fetch(proxied, {
        headers: { Range: 'bytes=0-131071' },
      }).catch(() => {});
    }
    if (warmedIds.size >= 60) {
      const first = warmedIds.values().next().value;
      if (first) warmedIds.delete(first);
    }
    warmedIds.add(track.id);
  } finally {
    if (inFlightId === track.id) inFlightId = null;
  }
}
