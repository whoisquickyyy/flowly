import * as api from './api';
import { hasCyrillic, transliterateRuToEn } from './fuzzySearch';
import type {
  GroupedSearchResult,
  Playlist,
  SearchAlbumItem,
  SearchArtistItem,
  SearchBestResult,
  SearchPlaylistItem,
  SourceKind,
  Track,
} from './types';

export interface UnifiedSearchResults {
  best: SearchBestResult | null;
  tracks: Track[];
  artists: SearchArtistItem[];
  albums: SearchAlbumItem[];
  playlists: (SearchPlaylistItem & { localPlaylistId?: string })[];
}

const CACHE_LIMIT = 30;
const groupedCache = new Map<string, GroupedSearchResult[]>();

function makeCacheKey(query: string, sourceFilter: SourceKind | null, enabledSources: SourceKind[]): string {
  const effectiveFilter =
    sourceFilter && enabledSources.includes(sourceFilter)
      ? sourceFilter
      : enabledSources.length === 1
        ? enabledSources[0]
        : null;
  return `${effectiveFilter ?? 'all'}::${enabledSources.join(',')}::${query.trim().toLowerCase()}`;
}

export function getCachedGroupedSearch(
  query: string,
  sourceFilter: SourceKind | null,
  enabledSources: SourceKind[],
): GroupedSearchResult[] | null {
  const clean = query.trim();
  if (!clean) return null;
  return groupedCache.get(makeCacheKey(clean, sourceFilter, enabledSources)) ?? null;
}

export async function fetchGroupedSearch(
  query: string,
  sourceFilter: SourceKind | null,
  enabledSources: SourceKind[],
  force = false,
): Promise<GroupedSearchResult[]> {
  const cleanQ = query.trim();
  if (!cleanQ) return [];

  const key = makeCacheKey(cleanQ, sourceFilter, enabledSources);
  if (!force) {
    const cached = groupedCache.get(key);
    if (cached) return cached;
  }

  const effectiveFilter =
    sourceFilter && enabledSources.includes(sourceFilter)
      ? sourceFilter
      : enabledSources.length === 1
        ? enabledSources[0]
        : null;

  const res = await api.searchGrouped(cleanQ, effectiveFilter);
  const filtered = res.filter((g) => enabledSources.includes(g.source));

  if (hasCyrillic(cleanQ)) {
    const enQ = transliterateRuToEn(cleanQ);
    if (enQ && enQ !== cleanQ.toLowerCase()) {
      const enRes = await api.searchGrouped(enQ, effectiveFilter).catch(() => []);
      for (const g of filtered) {
        const matchG = enRes.find((eg) => eg.source === g.source);
        if (!matchG) continue;
        const seenT = new Set(g.tracks.map((t) => t.id));
        for (const t of matchG.tracks) {
          if (!seenT.has(t.id)) {
            g.tracks.push(t);
            seenT.add(t.id);
          }
        }
        if (!g.best && matchG.best) g.best = matchG.best;
        const seenA = new Set((g.artists ?? []).map((a) => a.name.toLowerCase()));
        g.artists = [...(g.artists ?? [])];
        for (const a of matchG.artists ?? []) {
          if (!seenA.has(a.name.toLowerCase())) {
            g.artists.push(a);
            seenA.add(a.name.toLowerCase());
          }
        }
        const seenAlb = new Set((g.albums ?? []).map((a) => `${a.artist.toLowerCase()}|${a.title.toLowerCase()}`));
        g.albums = [...(g.albums ?? [])];
        for (const alb of matchG.albums ?? []) {
          const k = `${alb.artist.toLowerCase()}|${alb.title.toLowerCase()}`;
          if (!seenAlb.has(k)) {
            g.albums.push(alb);
            seenAlb.add(k);
          }
        }
      }
    }
  }

  if (groupedCache.size >= CACHE_LIMIT) {
    const oldest = groupedCache.keys().next().value;
    if (oldest !== undefined) groupedCache.delete(oldest);
  }
  groupedCache.set(key, filtered);
  return filtered;
}

function matchScore(text: string, q: string): number {
  const t = text.trim().toLowerCase();
  if (!t || !q) return 0;
  if (t === q) return 100;
  if (t.startsWith(q)) return 70;
  if (t.includes(q)) return 40;
  return 0;
}

export function buildUnifiedSearchResults(
  groups: GroupedSearchResult[],
  query: string,
  localTracks: Track[],
  playlists: Playlist[],
  localPlaylists: Playlist[],
  enabledSources: SourceKind[],
  sourceFilter: SourceKind | null,
): UnifiedSearchResults {
  const q = query.trim().toLowerCase();
  const activeGroups = sourceFilter ? groups.filter((g) => g.source === sourceFilter) : groups;

  // 1. Tracks: interleave active groups + sort exact/prefix matches higher without losing provider order
  const tracks: Track[] = [];
  const seenTrackIds = new Set<string>();
  const maxLen = activeGroups.reduce((m, g) => Math.max(m, g.tracks.length), 0);
  for (let i = 0; i < maxLen; i++) {
    for (const g of activeGroups) {
      const t = g.tracks[i];
      if (t && !seenTrackIds.has(t.id)) {
        seenTrackIds.add(t.id);
        tracks.push(t);
      }
    }
  }
  for (const lt of localTracks) {
    if (!seenTrackIds.has(lt.id)) {
      seenTrackIds.add(lt.id);
      tracks.push(lt);
    }
  }

  // 2. Independent API Artists first, supplemented from tracks ONLY if needed
  const artists: SearchArtistItem[] = [];
  const seenArtistNames = new Set<string>();
  for (const g of activeGroups) {
    for (const a of g.artists ?? []) {
      const key = a.name.trim().toLowerCase();
      if (key && !seenArtistNames.has(key)) {
        seenArtistNames.add(key);
        artists.push(a);
      }
    }
  }
  for (const t of tracks) {
    const name = t.artist.split(/[,&]/)[0]?.trim() || t.artist;
    const key = name.toLowerCase();
    if (key && !seenArtistNames.has(key) && matchScore(name, q) > 0) {
      seenArtistNames.add(key);
      artists.push({
        id: `tr-art-${key}`,
        name,
        artwork: t.artwork || null,
        available: true,
        source: t.source,
      });
    }
  }
  artists.sort((a, b) => matchScore(b.name, q) - matchScore(a.name, q));

  // 3. Independent API Albums first, supplemented from tracks
  const albums: SearchAlbumItem[] = [];
  const seenAlbumKeys = new Set<string>();
  for (const g of activeGroups) {
    for (const alb of g.albums ?? []) {
      const key = `${alb.artist.trim().toLowerCase()}|${alb.title.trim().toLowerCase()}`;
      if (!seenAlbumKeys.has(key)) {
        seenAlbumKeys.add(key);
        albums.push(alb);
      }
    }
  }
  for (const t of tracks) {
    if (!t.album) continue;
    const artist = t.artist.split(/[,&]/)[0]?.trim() || t.artist;
    const key = `${artist.toLowerCase()}|${t.album.toLowerCase()}`;
    if (!seenAlbumKeys.has(key) && (matchScore(t.album, q) > 0 || matchScore(artist, q) > 0)) {
      seenAlbumKeys.add(key);
      albums.push({
        id: `tr-alb-${key}`,
        title: t.album,
        artist,
        artwork: t.artwork || null,
        year: t.releaseYear ?? null,
        trackCount: null,
        releaseType: null,
        available: true,
        source: t.source,
      });
    }
  }
  albums.sort(
    (a, b) =>
      Math.max(matchScore(b.title, q), matchScore(b.artist, q)) -
      Math.max(matchScore(a.title, q), matchScore(a.artist, q)),
  );

  // 4. Playlists: provider playlists + matching user playlists
  const mergedPlaylists: (SearchPlaylistItem & { localPlaylistId?: string })[] = [];
  const seenPlKeys = new Set<string>();
  for (const pl of [...localPlaylists, ...playlists]) {
    if (!pl.isLocal && pl.source && !enabledSources.includes(pl.source)) continue;
    if (sourceFilter && !pl.isLocal && pl.source !== sourceFilter) continue;
    const hit =
      matchScore(pl.title, q) > 0 ||
      pl.tracks.some((t) => matchScore(t.title, q) > 0 || matchScore(t.artist, q) > 0);
    if (!hit) continue;
    const key = pl.id;
    if (!seenPlKeys.has(key)) {
      seenPlKeys.add(key);
      mergedPlaylists.push({
        id: pl.id,
        localPlaylistId: pl.id,
        title: pl.title,
        owner: pl.isLocal ? 'Локальный плейлист' : null,
        artwork: pl.artwork || pl.tracks[0]?.artwork || null,
        trackCount: pl.tracks.length,
        source: pl.source ?? 'local',
      });
    }
  }
  for (const g of activeGroups) {
    for (const pl of g.playlists ?? []) {
      if (!seenPlKeys.has(pl.id)) {
        seenPlKeys.add(pl.id);
        mergedPlaylists.push(pl);
      }
    }
  }

  // 5. Best Result: provider `best` first, otherwise exact/prefix artist -> exact/prefix album -> top track -> playlist
  let best: SearchBestResult | null = activeGroups.find((g) => g.best)?.best ?? null;
  const exactArtist = artists.find((a) => matchScore(a.name, q) >= 70);
  if (exactArtist && (!best || best.kind !== 'artist')) {
    best = { kind: 'artist', artist: exactArtist, track: null, album: null, playlist: null };
  }
  if (!best) {
    if (artists[0] && matchScore(artists[0].name, q) >= 40) {
      best = { kind: 'artist', artist: artists[0], track: null, album: null, playlist: null };
    } else if (tracks[0]) {
      best = { kind: 'track', track: tracks[0], artist: null, album: null, playlist: null };
    } else if (albums[0]) {
      best = { kind: 'album', album: albums[0], track: null, artist: null, playlist: null };
    } else if (mergedPlaylists[0]) {
      best = { kind: 'playlist', playlist: mergedPlaylists[0], track: null, artist: null, album: null };
    }
  }

  return {
    best,
    tracks,
    artists,
    albums,
    playlists: mergedPlaylists,
  };
}
