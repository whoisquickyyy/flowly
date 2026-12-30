import type { Track } from './types';

function normalizeForCompare(s: string): string {
  return s
    .toLowerCase()
    .replace(/[\s\-_[\]().,!?:;'"«»]+/g, ' ')
    .trim();
}

export function getTrackVersion(
  track: Pick<Track, 'title' | 'version'> | null | undefined,
): string | null {
  if (!track) return null;
  const rawVer = typeof track.version === 'string' ? track.version.trim() : '';
  if (!rawVer) return null;
  const titleNorm = normalizeForCompare(track.title || '');
  const verNorm = normalizeForCompare(rawVer);
  if (!verNorm) return null;
  if (titleNorm.includes(verNorm)) return null;
  return rawVer;
}

export function formatTrackTitle(
  track: Pick<Track, 'title' | 'version'> | null | undefined,
): string {
  if (!track) return '';
  const base = (track.title || '').trim();
  const ver = getTrackVersion(track);
  if (!ver) return base;
  return base ? `${base} (${ver})` : ver;
}

export function splitTrackTitle(
  track: Pick<Track, 'title' | 'version'> | null | undefined,
): { title: string; version: string | null } {
  if (!track) return { title: '', version: null };
  return {
    title: (track.title || '').trim(),
    version: getTrackVersion(track),
  };
}
