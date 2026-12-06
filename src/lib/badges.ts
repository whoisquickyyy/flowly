import type { ListeningRecap, Track } from './types';

export interface CollectionStats {
  likedCount: number;
  yandexCount: number;
  uniqueArtists: number;
  genresCount: number;
  collectionMinutes: number;
}

export function computeCollectionStats(tracks: Track[]): CollectionStats {
  const artists = new Set<string>();
  const genres = new Set<string>();
  let totalSec = 0;
  let yandexCount = 0;
  for (const t of tracks) {
    if (t.source === 'yandex') yandexCount += 1;
    const primary = t.artist.split(/[,&]/)[0]?.trim().toLowerCase();
    if (primary) artists.add(primary);
    const g = t.genre?.trim().toLowerCase();
    if (g) genres.add(g);
    totalSec += t.duration > 0 ? t.duration : 180;
  }
  return {
    likedCount: tracks.length,
    yandexCount,
    uniqueArtists: artists.size,
    genresCount: genres.size,
    collectionMinutes: Math.round(totalSec / 60),
  };
}

export interface MusicRank {
  id: string;
  title: string;
  minMinutes: number;
  color: string;
  glow: string;
  gradient: [string, string];
  shape: 'disc' | 'wave' | 'bolt' | 'moon' | 'crown' | 'star';
}

export interface AchievementBadge {
  id: string;
  title: string;
  description: string;
  color: string;
  gradient: [string, string];
  icon: 'wave' | 'moon' | 'sun' | 'flame' | 'compass' | 'layers' | 'radio' | 'headphones';
  unlocked: boolean;
}

export const MUSIC_RANKS: MusicRank[] = [
  {
    id: 'listener',
    title: 'Слушатель',
    minMinutes: 0,
    color: '#94a3b8',
    glow: 'rgba(148, 163, 184, 0.3)',
    gradient: ['#64748b', '#94a3b8'],
    shape: 'disc',
  },
  {
    id: 'meloman',
    title: 'Меломан',
    minMinutes: 60,
    color: '#38bdf8',
    glow: 'rgba(56, 189, 248, 0.4)',
    gradient: ['#0284c7', '#38bdf8'],
    shape: 'wave',
  },
  {
    id: 'beathunter',
    title: 'Охотник за битами',
    minMinutes: 300,
    color: '#10b981',
    glow: 'rgba(16, 185, 129, 0.42)',
    gradient: ['#059669', '#34d399'],
    shape: 'bolt',
  },
  {
    id: 'night-resident',
    title: 'Ночной резидент',
    minMinutes: 900,
    color: '#a855f7',
    glow: 'rgba(168, 85, 247, 0.45)',
    gradient: ['#7e22ce', '#c084fc'],
    shape: 'moon',
  },
  {
    id: 'vibe-keeper',
    title: 'Хранитель вайба',
    minMinutes: 2400,
    color: '#f59e0b',
    glow: 'rgba(245, 158, 11, 0.48)',
    gradient: ['#d97706', '#fbbf24'],
    shape: 'crown',
  },
  {
    id: 'ether-legend',
    title: 'Легенда эфира',
    minMinutes: 6000,
    color: '#ff3b5c',
    glow: 'rgba(255, 59, 92, 0.55)',
    gradient: ['#e11d48', '#fb7185'],
    shape: 'star',
  },
];

export interface RankProgress {
  current: MusicRank;
  next: MusicRank | null;
  totalMinutes: number;
  progressPct: number;
  minutesToNext: number;
}

export function getRankProgress(
  recap: ListeningRecap | null,
  collection?: CollectionStats | null,
): RankProgress {
  const totalMinutes =
    (recap ? Math.floor(recap.totalSec / 60) : 0) + (collection?.collectionMinutes ?? 0);
  let currentIdx = 0;
  for (let i = 0; i < MUSIC_RANKS.length; i++) {
    if (totalMinutes >= MUSIC_RANKS[i].minMinutes) {
      currentIdx = i;
    }
  }
  const current = MUSIC_RANKS[currentIdx];
  const next = MUSIC_RANKS[currentIdx + 1] ?? null;
  if (!next) {
    return {
      current,
      next: null,
      totalMinutes,
      progressPct: 100,
      minutesToNext: 0,
    };
  }
  const span = Math.max(1, next.minMinutes - current.minMinutes);
  const done = Math.max(0, totalMinutes - current.minMinutes);
  return {
    current,
    next,
    totalMinutes,
    progressPct: Math.min(100, Math.round((done / span) * 100)),
    minutesToNext: Math.max(0, next.minMinutes - totalMinutes),
  };
}

const JAM_USED_KEY = 'flowly_badge_jam_used';
const EQUIPPED_BADGE_KEY = 'flowly_equipped_badge';

export function markJamUsedForBadge(): void {
  if (typeof localStorage !== 'undefined') {
    localStorage.setItem(JAM_USED_KEY, '1');
  }
}

export function getEquippedBadgeId(): string | null {
  if (typeof localStorage === 'undefined') return null;
  return localStorage.getItem(EQUIPPED_BADGE_KEY);
}

export function setEquippedBadgeId(id: string | null): void {
  if (typeof localStorage === 'undefined') return;
  if (id) localStorage.setItem(EQUIPPED_BADGE_KEY, id);
  else localStorage.removeItem(EQUIPPED_BADGE_KEY);
}

export function computeAchievements(
  recap: ListeningRecap | null,
  collection?: CollectionStats | null,
): AchievementBadge[] {
  const totalPlays = (recap?.totalPlays ?? 0) + (collection?.likedCount ?? 0);
  const totalMinutes =
    (recap ? Math.floor(recap.totalSec / 60) : 0) + (collection?.collectionMinutes ?? 0);
  const uniqueArtists = Math.max(recap?.uniqueArtists ?? 0, collection?.uniqueArtists ?? 0);
  const genresCount = Math.max(recap?.genres.length ?? 0, collection?.genresCount ?? 0);
  const streak = recap?.streakDays ?? 0;
  const peak = recap?.peakHour ?? null;
  const jamUsed = typeof localStorage !== 'undefined' && localStorage.getItem(JAM_USED_KEY) === '1';

  return [
    {
      id: 'first-wave',
      title: 'Первая волна',
      description: 'Послушать 10 треков в Flowly',
      color: '#38bdf8',
      gradient: ['#0284c7', '#38bdf8'],
      icon: 'wave',
      unlocked: totalPlays >= 10,
    },
    {
      id: 'night-owl',
      title: 'Ночной диджей',
      description: 'Пик прослушиваний с 00:00 до 05:00',
      color: '#a855f7',
      gradient: ['#6d28d9', '#a855f7'],
      icon: 'moon',
      unlocked: peak !== null && peak >= 0 && peak <= 5 && totalPlays >= 5,
    },
    {
      id: 'early-bird',
      title: 'Утренний саундчек',
      description: 'Пик прослушиваний с 06:00 до 10:00',
      color: '#f59e0b',
      gradient: ['#d97706', '#fbbf24'],
      icon: 'sun',
      unlocked: peak !== null && peak >= 6 && peak <= 10 && totalPlays >= 5,
    },
    {
      id: 'streak-7',
      title: 'Огненная серия',
      description: 'Слушать музыку 7 дней подряд',
      color: '#f97316',
      gradient: ['#ea580c', '#fb923c'],
      icon: 'flame',
      unlocked: streak >= 7,
    },
    {
      id: 'explorer',
      title: 'Исследователь',
      description: 'Открыть 50+ разных артистов',
      color: '#10b981',
      gradient: ['#059669', '#34d399'],
      icon: 'compass',
      unlocked: uniqueArtists >= 50,
    },
    {
      id: 'genre-master',
      title: 'Мультижанр',
      description: '5+ разных жанров в статистике',
      color: '#ec4899',
      gradient: ['#be185d', '#f472b6'],
      icon: 'layers',
      unlocked: genresCount >= 5,
    },
    {
      id: 'jam-host',
      title: 'Душа комнаты',
      description: 'Побывать в Jam-комнате с друзьями',
      color: '#6366f1',
      gradient: ['#4338ca', '#818cf8'],
      icon: 'radio',
      unlocked: jamUsed,
    },
    {
      id: 'audiophile',
      title: 'Марафонец',
      description: 'Накопить 20+ часов прослушивания',
      color: '#ff3b5c',
      gradient: ['#be123c', '#ff3b5c'],
      icon: 'headphones',
      unlocked: totalMinutes >= 1200,
    },
  ];
}
