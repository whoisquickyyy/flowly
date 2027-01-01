<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ArrowLeft,
    Check,
    Clock,
    CloudUpload,
    Crop,
    Disc3,
    Eye,
    EyeOff,
    Heart,
    ListMusic,
    LogIn,
    LogOut,
    Music2,
    Pencil,
    Pin,
    Play,
    Save,
    Search,
    Settings,
    Sparkles,
    Trophy,
    Upload,
    User,
    UserPlus,
    Users,
    X,
  } from 'lucide-svelte';
  import RadixSlider from './ui/RadixSlider.svelte';
  import BadgeEmblem from './BadgeEmblem.svelte';
  import * as api from '../api';
  import * as sb from '../supabase';
  import { isFriendLive, isFriendOnline, type FriendActivityItem } from '../friendsActivity';
  import {
    extractCoverPalette,
    getAccentTextColor,
    getOnAccentColor,
    normalizeAccentHex,
    type CoverPalette,
  } from '../colorExtract';
  import {
    computeAchievements,
    computeCollectionStats,
    getEquippedBadgeId,
    getRankProgress,
    setEquippedBadgeId,
    type CollectionStats,
  } from '../badges';
  import type { ListeningRecap, Playlist, Track } from '../types';
  import type {
    CloudListeningStats,
    CloudSyncStatus,
  } from '../cloudStatsSync';
  import type {
    FlowlyProfile,
    FriendshipEntry,
    PinnedPlaylistSnapshot,
    PublicTrackSnapshot,
    SupabaseSession,
  } from '../supabase';

  interface Props {
    session: SupabaseSession | null;
    profile: FlowlyProfile | null;
    playlists?: Playlist[];
    currentTrack?: Track | null;
    cloudStats?: CloudListeningStats | null;
    cloudSyncStatus?: CloudSyncStatus;
    cloudPendingCount?: number;
    cloudPendingSeconds?: number;
    cloudPendingDaySeconds?: number;
    cloudPendingWeekSeconds?: number;
    cloudPendingMonthSeconds?: number;
    onSyncStatsNow?: () => void;
    onPlayTrack?: (track: Track, queue?: Track[], source?: string) => void;
    onAuthChange: (session: SupabaseSession | null, profile: FlowlyProfile | null) => void;
    onSyncCloudSettings?: () => Promise<void> | void;
    onOpenSettings?: () => void;
    onOpenTrack?: (track: Track) => void;
    initialTab?: 'overview' | 'friends' | 'top';
    initialFriendId?: string | null;
    friendsPrivacy?: import('../friendsActivity').FriendsPrivacySettings;
    onFriendsPrivacyChange?: (next: import('../friendsActivity').FriendsPrivacySettings) => Promise<void> | void;
    friendsActivityList?: FriendActivityItem[];
    onFriendsMutated?: () => Promise<void> | void;
  }

  let {
    session,
    profile,
    playlists = [],
    currentTrack = null,
    cloudStats = null,
    cloudSyncStatus = 'idle',
    cloudPendingCount = 0,
    cloudPendingSeconds = 0,
    cloudPendingDaySeconds = 0,
    cloudPendingWeekSeconds = 0,
    cloudPendingMonthSeconds = 0,
    onSyncStatsNow,
    onPlayTrack = () => {},
    onAuthChange,
    onSyncCloudSettings,
    onOpenSettings,
    onOpenTrack,
    initialTab = 'overview',
    initialFriendId = null,
    friendsPrivacy,
    onFriendsPrivacyChange,
    friendsActivityList = [],
    onFriendsMutated,
  }: Props = $props();

  const BANNER_PRESETS = [
    { id: 'role', label: 'По роли', css: '' },
    {
      id: 'aurora',
      label: 'Аврора ✨',
      css: 'linear-gradient(125deg, rgba(45, 212, 191, 0.45), rgba(99, 102, 241, 0.4), rgba(236, 72, 153, 0.38), rgba(18, 18, 24, 0.92))',
    },
    {
      id: 'pulse',
      label: 'Пульс ⚡',
      css: 'linear-gradient(125deg, rgba(251, 191, 36, 0.44), rgba(244, 63, 94, 0.4), rgba(139, 92, 246, 0.36), rgba(18, 18, 24, 0.92))',
    },
    {
      id: 'neon',
      label: 'Неон',
      css: 'linear-gradient(135deg, rgba(45, 212, 191, 0.42), rgba(139, 92, 246, 0.36) 55%, rgba(18, 18, 24, 0.92))',
    },
    {
      id: 'sunset',
      label: 'Закат',
      css: 'linear-gradient(135deg, rgba(251, 113, 133, 0.42), rgba(251, 191, 36, 0.28) 55%, rgba(18, 18, 24, 0.92))',
    },
    {
      id: 'cyber',
      label: 'Кибер',
      css: 'linear-gradient(135deg, rgba(56, 189, 248, 0.42), rgba(236, 72, 153, 0.32) 55%, rgba(18, 18, 24, 0.92))',
    },
    {
      id: 'mono',
      label: 'Монохром',
      css: 'linear-gradient(135deg, rgba(255, 255, 255, 0.18), rgba(255, 255, 255, 0.04) 60%, rgba(14, 14, 18, 0.95))',
    },
  ];

  const COLOR_PRESETS = [
    { id: 'role', label: 'По роли', color: '' },
    { id: 'teal', label: 'Бирюза', color: '#2dd4bf' },
    { id: 'gold', label: 'Золото', color: '#fbbf24' },
    { id: 'rose', label: 'Неон-роза', color: '#fb7185' },
    { id: 'violet', label: 'Фиолет', color: '#a78bfa' },
    { id: 'sky', label: 'Небо', color: '#38bdf8' },
  ];

  const DEFAULT_PROFILE_PALETTE: CoverPalette = {
    primary: '#ff3b5c',
    secondary: '#a855f7',
    tertiary: '#38bdf8',
    quaternary: '#ec4899',
    quinary: '#2dd4bf',
  };

  // Auth & editor state
  let mode = $state<'login' | 'register'>('login');
  let email = $state('');
  let password = $state('');
  let username = $state('');
  let editName = $state('');
  let editAvatar = $state('');
  let busy = $state(false);
  let error = $state('');
  let info = $state('');
  let editing = $state(false);
  let showEmail = $state(false);

  // Customization state
  let customBanner = $state('');
  let customColor = $state('');
  let customStatus = $state('');
  let bannerFileInput: HTMLInputElement | undefined = $state();

  // Tabs & social state
  let profileTab = $state<'overview' | 'friends' | 'top'>('overview');
  let viewingFriend = $state<FlowlyProfile | null>(null);
  let friendships = $state<FriendshipEntry[]>([]);
  let friendsLoading = $state(false);
  let friendQuery = $state('');
  let friendSearchResults = $state<FlowlyProfile[]>([]);
  let friendMsg = $state('');
  let friendMsgErr = $state(false);
  let showPinPicker = $state(false);
  let shareListening = $state(
    typeof localStorage === 'undefined' ? true : localStorage.getItem('flowly_share_listening') !== '0',
  );

  // Avatar cropper state
  let fileInput: HTMLInputElement | undefined = $state();
  let cropSrc = $state<string | null>(null);
  let cropImg: HTMLImageElement | undefined = $state();
  let cropZoom = $state(1.2);
  let cropX = $state(0);
  let cropY = $state(0);
  let dragging = $state(false);
  let dragStart = { x: 0, y: 0, ox: 0, oy: 0 };

  // Stats, rank & achievements state
  let allTimeRecap = $state<ListeningRecap | null>(null);
  let collectionStats = $state<CollectionStats | null>(null);
  let equippedBadgeId = $state<string | null>(getEquippedBadgeId());
  let selectedBadgeId = $state<string | null>(null);

  // Dynamic Silk palette
  let profilePalette = $state<CoverPalette>(DEFAULT_PROFILE_PALETTE);
  let lastPaletteAvatar = '';

  const canCustomizeBanner = $derived(
    profile?.role === 'vip' ||
      profile?.role === 'beta' ||
      profile?.role === 'creator' ||
      profile?.role === 'admin' ||
      Boolean(profile?.is_beta),
  );

  $effect(() => {
    const p = profile;
    if (!p) return;
    untrack(() => {
      editName = p.username;
      editAvatar = p.avatar_url || '';
      if (typeof localStorage !== 'undefined') {
        customBanner = p.custom_banner || localStorage.getItem(`flowly_banner_${p.id}`) || '';
        customColor = p.custom_color || localStorage.getItem(`flowly_color_${p.id}`) || '';
        customStatus = p.custom_status || localStorage.getItem(`flowly_status_${p.id}`) || '';
      }
    });
  });

  $effect(() => {
    const activeAvatar = viewingFriend?.avatar_url || editAvatar || profile?.avatar_url || '';
    if (!activeAvatar) {
      profilePalette = DEFAULT_PROFILE_PALETTE;
      lastPaletteAvatar = '';
      return;
    }
    if (activeAvatar === lastPaletteAvatar) return;
    lastPaletteAvatar = activeAvatar;
    let cancelled = false;
    void extractCoverPalette(activeAvatar, '#ff3b5c', 0).then((res) => {
      if (!cancelled) profilePalette = res;
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    if (session) {
      void refreshFriends();
    }
  });

  $effect(() => {
    if (initialTab) {
      profileTab = initialTab;
    }
  });

  $effect(() => {
    if (!initialFriendId || friendships.length === 0) return;
    const hit = friendships.find((f) => f.direction === 'accepted' && f.profile.id === initialFriendId);
    if (hit) {
      profileTab = 'friends';
      viewingFriend = hit.profile;
    }
  });

  let dayRecap = $state<ListeningRecap | null>(null);
  let weekRecap = $state<ListeningRecap | null>(null);
  let monthRecap = $state<ListeningRecap | null>(null);

  $effect(() => {
    api
      .getListeningRecap('all')
      .then((res) => {
        allTimeRecap = res;
      })
      .catch(() => {});
    api
      .getListeningRecap('day')
      .then((res) => {
        dayRecap = res;
      })
      .catch(() => {});
    api
      .getListeningRecap('week')
      .then((res) => {
        weekRecap = res;
      })
      .catch(() => {});
    api
      .getListeningRecap('month')
      .then((res) => {
        monthRecap = res;
      })
      .catch(() => {});
    api
      .getLibrarySection('likedSongs', null)
      .then((tracks) => {
        collectionStats = computeCollectionStats(tracks);
      })
      .catch(() => {});
  });

  const activeCustomColor = $derived.by(() => {
    if (viewingFriend) {
      const fCanVip =
        viewingFriend.role === 'vip' ||
        viewingFriend.role === 'beta' ||
        viewingFriend.role === 'creator' ||
        viewingFriend.role === 'admin' ||
        Boolean(viewingFriend.is_beta);
      return fCanVip && viewingFriend.custom_color ? viewingFriend.custom_color : '';
    }
    return canCustomizeBanner && customColor ? customColor : '';
  });

  const profileAccent = $derived(
    normalizeAccentHex(activeCustomColor || profilePalette.primary || '#ff3b5c'),
  );
  const profileOnAccent = $derived(getOnAccentColor(profileAccent));
  const profileAccentText = $derived(getAccentTextColor(profileAccent));
  const profileAmb1 = $derived(activeCustomColor || profilePalette.primary || '#ff3b5c');
  const profileAmb2 = $derived(profilePalette.secondary || '#a855f7');

  const roleBadges = $derived(sb.getRoleBadges(profile?.role, profile?.is_beta));
  const roleVisual = $derived(sb.getRoleVisual(profile?.role, profile?.is_beta));
  const effectiveBannerStyle = $derived(
    bannerStyleFor(customBanner, roleVisual.banner, canCustomizeBanner),
  );
  const effectiveRingStyle = $derived(
    ringStyleFor(customColor, roleVisual.ring, roleVisual.glow, canCustomizeBanner),
  );

  const rankProgress = $derived(getRankProgress(allTimeRecap, collectionStats));
  const totalListeningMinutes = $derived(
    Math.max(
      rankProgress.totalMinutes,
      Math.floor(((cloudStats?.total_seconds ?? 0) + cloudPendingSeconds) / 60),
    ),
  );
  const legacyBaselineMinutes = $derived(
    Math.floor((cloudStats?.legacy_migrated_seconds ?? 0) / 60),
  );
  const effectiveRankProgress = $derived.by(() => {
    if (totalListeningMinutes <= rankProgress.totalMinutes) return rankProgress;
    const base = rankProgress;
    const next = base.next;
    const minutesToNext = next ? Math.max(0, next.minMinutes - totalListeningMinutes) : 0;
    const span = next ? Math.max(1, next.minMinutes - base.current.minMinutes) : 1;
    const progressPct = next
      ? Math.min(100, Math.max(0, Math.round(((totalListeningMinutes - base.current.minMinutes) / span) * 100)))
      : 100;
    return {
      ...base,
      totalMinutes: totalListeningMinutes,
      minutesToNext,
      progressPct,
    };
  });
  const periodDayMin = $derived(
    Math.max(
      Math.floor((dayRecap?.totalSec ?? 0) / 60),
      Math.floor(((cloudStats?.day_seconds ?? 0) + cloudPendingDaySeconds) / 60),
    ),
  );
  const periodWeekMin = $derived(
    Math.max(
      Math.floor((weekRecap?.totalSec ?? 0) / 60),
      Math.floor(((cloudStats?.week_seconds ?? 0) + cloudPendingWeekSeconds) / 60),
    ),
  );
  const periodMonthMin = $derived(
    Math.max(
      Math.floor((monthRecap?.totalSec ?? 0) / 60),
      Math.floor(((cloudStats?.month_seconds ?? 0) + cloudPendingMonthSeconds) / 60),
    ),
  );
  const achievements = $derived(computeAchievements(allTimeRecap, collectionStats));
  const unlockedCount = $derived(achievements.filter((a) => a.unlocked).length);
  const equippedBadge = $derived(
    achievements.find((a) => a.id === equippedBadgeId && a.unlocked) ?? null,
  );
  const inspectedBadge = $derived(
    achievements.find((a) => a.id === selectedBadgeId) ??
      equippedBadge ??
      achievements.find((a) => a.unlocked) ??
      achievements[0] ??
      null,
  );

  function setBannerStyle(val: string) {
    customBanner = val;
    if (profile?.id && typeof localStorage !== 'undefined') {
      if (val.trim()) localStorage.setItem(`flowly_banner_${profile.id}`, val.trim());
      else localStorage.removeItem(`flowly_banner_${profile.id}`);
    }
  }

  function setCustomColor(val: string) {
    customColor = val;
    if (profile?.id && typeof localStorage !== 'undefined') {
      if (val.trim()) localStorage.setItem(`flowly_color_${profile.id}`, val.trim());
      else localStorage.removeItem(`flowly_color_${profile.id}`);
    }
  }

  function setCustomStatus(val: string) {
    customStatus = val.slice(0, 48);
    if (profile?.id && typeof localStorage !== 'undefined') {
      if (customStatus.trim()) localStorage.setItem(`flowly_status_${profile.id}`, customStatus.trim());
      else localStorage.removeItem(`flowly_status_${profile.id}`);
    }
  }

  function handleBannerFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => setBannerStyle(String(reader.result));
    reader.readAsDataURL(file);
    input.value = '';
  }

  function bannerStyleFor(val: string | null | undefined, fallback: string, allowed: boolean): string {
    const trimmed = (val ?? '').trim();
    if (!trimmed || !allowed) return `background: ${fallback}`;
    if (trimmed.startsWith('http://') || trimmed.startsWith('https://') || trimmed.startsWith('data:')) {
      return `background-image: linear-gradient(180deg, rgba(12,12,16,0.22), rgba(12,12,16,0.78)), url("${trimmed}"); background-size: cover; background-position: center;`;
    }
    return `background: ${trimmed}`;
  }

  function isAnimatedBanner(val: string | null | undefined): boolean {
    const trimmed = (val ?? '').trim();
    return trimmed === BANNER_PRESETS[1].css || trimmed === BANNER_PRESETS[2].css;
  }

  function ringStyleFor(
    color: string | null | undefined,
    fallbackRing: string,
    fallbackGlow: string,
    allowed: boolean,
  ): string {
    const c = (color ?? '').trim();
    if (!c || !allowed) return `background: ${fallbackRing}; box-shadow: ${fallbackGlow}`;
    return `background: linear-gradient(135deg, ${c}, rgba(255,255,255,0.45)); box-shadow: 0 0 24px ${c}55`;
  }

  function toPublicTrack(t: Track): PublicTrackSnapshot {
    return {
      id: t.id,
      title: t.title,
      artist: t.artist,
      artwork: t.artwork,
      duration: t.duration,
      source: t.source,
      external_url: t.externalUrl,
    };
  }

  function toPlayableTrack(t: PublicTrackSnapshot): Track {
    return {
      id: t.id,
      title: t.title,
      artist: t.artist,
      album: '',
      artwork: t.artwork,
      duration: t.duration,
      source: (t.source as Track['source']) || 'yandex',
      genre: null,
      releaseYear: null,
      playbackUrl: null,
      externalUrl: t.external_url || '',
      audioQuality: null,
      rating: null,
      accentColor: '#ff3b5c',
    };
  }

  function openOrPlayTrack(snap: PublicTrackSnapshot, sourceLabel?: string) {
    const track = toPlayableTrack(snap);
    if (onOpenTrack) {
      onOpenTrack(track);
    } else {
      onPlayTrack(track, [track], sourceLabel);
    }
  }

  function toggleShareListening() {
    shareListening = !shareListening;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_share_listening', shareListening ? '1' : '0');
    }
    if (!shareListening && session) {
      void sb.updateProfileSocial(session, { now_playing: null, now_playing_at: null });
    }
  }

  async function refreshFriends() {
    if (!session) return;
    friendsLoading = true;
    try {
      friendships = await sb.fetchFriendships(session.user.id, session.access_token);
    } catch {
      // Не затираем список при временной сетевой ошибке или 401 до обновления токена
    } finally {
      friendsLoading = false;
    }
  }

  async function handleSearchFriends() {
    if (!session || !friendQuery.trim()) {
      friendSearchResults = [];
      return;
    }
    const found = await sb.searchProfiles(friendQuery, session.access_token);
    friendSearchResults = found.filter((p) => p.id !== session.user.id);
  }

  async function handleSendRequest(target: FlowlyProfile) {
    if (!session) return;
    friendMsg = '';
    friendMsgErr = false;
    try {
      await sb.sendFriendRequest(session.user.id, target.id, session.access_token);
      friendMsg = `Заявка отправлена: ${target.username}#${target.tag}`;
      friendSearchResults = [];
      friendQuery = '';
      await refreshFriends();
      await onFriendsMutated?.();
    } catch (e) {
      friendMsgErr = true;
      friendMsg = e instanceof Error ? e.message : String(e);
    }
  }

  async function handlePinCurrentTrack() {
    if (!session || !profile || !currentTrack) return;
    const nextTrack = toPublicTrack(currentTrack);
    const updated = await sb.updateProfileSocial(session, { pinned_track: nextTrack });
    onAuthChange(session, updated ?? { ...profile, pinned_track: nextTrack });
  }

  async function handleUnpinTrack() {
    if (!session || !profile) return;
    const updated = await sb.updateProfileSocial(session, { pinned_track: null });
    onAuthChange(session, updated ?? { ...profile, pinned_track: null });
  }

  async function handleTogglePinPlaylist(pl: Playlist) {
    if (!session || !profile) return;
    const current = profile.pinned_playlists ?? [];
    const exists = current.some((p) => p.id === pl.id);
    let next: PinnedPlaylistSnapshot[];
    if (exists) {
      next = current.filter((p) => p.id !== pl.id);
    } else {
      const snap: PinnedPlaylistSnapshot = {
        id: pl.id,
        title: pl.title,
        cover: pl.tracks[0]?.artwork || '',
        totalCount: pl.tracks.length,
        tracks: pl.tracks.slice(0, 200).map(toPublicTrack),
      };
      next = current.length >= 3 ? [...current.slice(1), snap] : [...current, snap];
    }
    const updated = await sb.updateProfileSocial(session, { pinned_playlists: next });
    onAuthChange(session, updated ?? { ...profile, pinned_playlists: next });
  }

  function handleFileSelect(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      cropSrc = String(reader.result);
      cropZoom = 1.2;
      cropX = 0;
      cropY = 0;
    };
    reader.readAsDataURL(file);
    input.value = '';
  }

  function onCropPointerDown(e: PointerEvent) {
    dragging = true;
    dragStart = { x: e.clientX, y: e.clientY, ox: cropX, oy: cropY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onCropPointerMove(e: PointerEvent) {
    if (!dragging) return;
    cropX = dragStart.ox + (e.clientX - dragStart.x);
    cropY = dragStart.oy + (e.clientY - dragStart.y);
  }

  function onCropPointerUp() {
    dragging = false;
  }

  function applyCrop() {
    if (!cropImg) return;
    const outSize = 160;
    const viewSize = 200;
    const canvas = document.createElement('canvas');
    canvas.width = outSize;
    canvas.height = outSize;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const nw = cropImg.naturalWidth;
    const nh = cropImg.naturalHeight;
    const baseScale = Math.max(viewSize / nw, viewSize / nh);
    const totalScale = baseScale * cropZoom * (outSize / viewSize);
    const drawW = nw * totalScale;
    const drawH = nh * totalScale;
    const dx = outSize / 2 - drawW / 2 + cropX * (outSize / viewSize);
    const dy = outSize / 2 - drawH / 2 + cropY * (outSize / viewSize);

    ctx.clearRect(0, 0, outSize, outSize);
    ctx.drawImage(cropImg, dx, dy, drawW, drawH);
    editAvatar = canvas.toDataURL('image/webp', 0.85);
    cropSrc = null;
  }

  async function handleLogin() {
    error = '';
    info = '';
    busy = true;
    try {
      const res = await sb.signIn(email, password);
      onAuthChange(res.session, res.profile);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function handleRegister() {
    error = '';
    info = '';
    busy = true;
    try {
      const res = await sb.signUp(email, password, username);
      if (res.needsEmailConfirm) {
        info = 'Проверьте почту для подтверждения регистрации, затем войдите.';
        mode = 'login';
      } else {
        onAuthChange(res.session, res.profile);
      }
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function handleSaveProfile() {
    if (!session) return;
    error = '';
    info = '';
    busy = true;
    try {
      const patch: Parameters<typeof sb.updateProfile>[1] = {
        username: editName.trim() || 'Слушатель',
        avatar_url: editAvatar.trim(),
      };
      if (canCustomizeBanner) {
        patch.custom_banner = customBanner.startsWith('data:') ? null : customBanner.trim() || null;
        patch.custom_color = customColor.trim() || null;
        patch.custom_status = customStatus.trim() || null;
      }
      const updated = await sb.updateProfile(session, patch);
      onAuthChange(session, {
        ...updated,
        custom_banner: updated.custom_banner ?? (customBanner.trim() || null),
        custom_color: updated.custom_color ?? (customColor.trim() || null),
        custom_status: updated.custom_status ?? (customStatus.trim() || null),
      });
      info = 'Профиль обновлён';
      editing = false;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  function handleGuestLogin() {
    const prof = sb.signInAsGuest(username || 'Слушатель');
    onAuthChange(null, prof);
  }

  function handleLogout() {
    sb.signOut();
    viewingFriend = null;
    editing = false;
    onAuthChange(null, null);
  }

  function toggleEquipBadge(id: string, unlocked: boolean) {
    if (!unlocked) return;
    const next = equippedBadgeId === id ? null : id;
    equippedBadgeId = next;
    setEquippedBadgeId(next);
  }
</script>

{#snippet rankAndTrophiesCard()}
  <section class="silk-card rank-card">
    <div class="rank-header">
      <BadgeEmblem
        gradient={rankProgress.current.gradient}
        shape={rankProgress.current.shape}
        size={48}
        title={rankProgress.current.title}
      />
      <div class="rank-meta">
        <div class="rank-title-row">
          <span class="rank-kicker">Звание слушателя</span>
          <strong class="rank-title" style={`color: ${rankProgress.current.color}`}>
            {rankProgress.current.title}
          </strong>
        </div>
        {#if effectiveRankProgress.next}
          <div class="rank-bar">
            <i
              style={`width: ${effectiveRankProgress.progressPct}%; background: linear-gradient(90deg, ${effectiveRankProgress.current.gradient[0]}, ${effectiveRankProgress.current.gradient[1]})`}
            ></i>
          </div>
          <div class="rank-sub">
            {effectiveRankProgress.totalMinutes} мин · до «{effectiveRankProgress.next.title}» ещё {effectiveRankProgress.minutesToNext} мин
            {#if collectionStats && collectionStats.yandexCount > 0}
              · учтено {collectionStats.yandexCount} тр. Яндекса
            {/if}
          </div>
        {:else}
          <div class="rank-sub">{effectiveRankProgress.totalMinutes} мин · максимальное звание!</div>
        {/if}
      </div>
    </div>

    <div class="trophy-shelf">
      <div class="trophy-head">
        <span class="sc-head-sm"><Sparkles size={13} /><span>Достижения ({unlockedCount}/{achievements.length})</span></span>
      </div>
      <div class="trophy-grid">
        {#each achievements as ach (ach.id)}
          <button
            type="button"
            class="trophy-medal"
            class:unlocked={ach.unlocked}
            class:equipped={equippedBadgeId === ach.id}
            class:selected={inspectedBadge?.id === ach.id}
            onclick={() => (selectedBadgeId = ach.id)}
            title={ach.title}
          >
            <BadgeEmblem
              gradient={ach.gradient}
              shape={ach.icon}
              size={38}
              locked={!ach.unlocked}
              title={ach.title}
            />
          </button>
        {/each}
      </div>
      {#if inspectedBadge}
        {@const isEquipped = equippedBadgeId === inspectedBadge.id}
        <div class="trophy-inspector">
          <BadgeEmblem
            gradient={inspectedBadge.gradient}
            shape={inspectedBadge.icon}
            size={48}
            locked={!inspectedBadge.unlocked}
            title={inspectedBadge.title}
          />
          <div class="ti-meta">
            <div class="ti-head">
              <span class="ti-title">{inspectedBadge.title}</span>
              <span class="ti-status" class:open={inspectedBadge.unlocked}>
                {inspectedBadge.unlocked ? 'Открыто' : 'Закрыто'}
              </span>
            </div>
            <div class="ti-desc">{inspectedBadge.description}</div>
            {#if inspectedBadge.unlocked}
              <button
                type="button"
                class="ti-equip-btn"
                class:active={isEquipped}
                onclick={() => toggleEquipBadge(inspectedBadge.id, inspectedBadge.unlocked)}
              >
                {#if isEquipped}
                  <Check size={12} />
                  <span>Закреплён в профиле</span>
                {:else}
                  <Pin size={12} />
                  <span>Закрепить в профиле</span>
                {/if}
              </button>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </section>
{/snippet}

<div
  class="profile-view"
  style="
    --profile-accent: {profileAccent};
    --profile-on-accent: {profileOnAccent};
    --profile-accent-text: {profileAccentText};
    --profile-amb-1: {profileAmb1};
    --profile-amb-2: {profileAmb2};
  "
>
  <div class="profile-atmo" aria-hidden="true"></div>

  <div class="profile-shell">
    {#if !sb.isSupabaseConfigured()}
      <div class="silk-card warn-box">
        Supabase ещё не подключён. Вставьте <code>SUPABASE_URL</code> и{' '}
        <code>SUPABASE_ANON_KEY</code> в <code>src/lib/supabase.ts</code>.
      </div>
    {:else if cropSrc}
      <section class="silk-card crop-card">
        <div class="crop-hint">
          <Crop size={15} />
          <span>Перетащите фото и настройте масштаб</span>
        </div>
        <div
          class="crop-viewport"
          role="presentation"
          onpointerdown={onCropPointerDown}
          onpointermove={onCropPointerMove}
          onpointerup={onCropPointerUp}
        >
          <img
            bind:this={cropImg}
            src={cropSrc}
            alt="Кадрирование"
            draggable="false"
            style={`transform: translate(${cropX}px, ${cropY}px) scale(${cropZoom})`}
          />
        </div>
        <div class="zoom-row">
          <span>Масштаб</span>
          <RadixSlider
            value={cropZoom}
            min={1}
            max={3.5}
            step={0.05}
            ariaLabel="Масштаб фото"
            onValueChange={(v) => (cropZoom = v)}
          />
        </div>
        <div class="editor-actions">
          <button type="button" class="btn-silk-primary" onclick={applyCrop}>
            <Check size={14} />
            <span>Применить кадр</span>
          </button>
          <button type="button" class="btn-silk-ghost" onclick={() => (cropSrc = null)}>
            <span>Отмена</span>
          </button>
        </div>
      </section>
    {:else if session && profile}
      {@const topArtist = allTimeRecap?.topArtists?.[0]?.name ?? '—'}

      {#if viewingFriend}
        {@const fVisual = sb.getRoleVisual(viewingFriend.role, viewingFriend.is_beta)}
        {@const fBadges = sb.getRoleBadges(viewingFriend.role, viewingFriend.is_beta)}
        {@const fCanVip =
          viewingFriend.role === 'vip' ||
          viewingFriend.role === 'beta' ||
          viewingFriend.role === 'creator' ||
          viewingFriend.role === 'admin' ||
          Boolean(viewingFriend.is_beta)}
        {@const fMatch = sb.computeTasteMatch(profile.top_artists, viewingFriend.top_artists)}

        <div class="friend-top-bar">
          <button type="button" class="back-btn" onclick={() => (viewingFriend = null)}>
            <ArrowLeft size={14} />
            <span>Назад к друзьям</span>
          </button>
        </div>

        <header class="silk-hero">
          <div
            class="hero-banner-bg"
            class:animated={fCanVip && isAnimatedBanner(viewingFriend.custom_banner)}
            style={bannerStyleFor(viewingFriend.custom_banner, fVisual.banner, fCanVip)}
          ></div>
          <div class="hero-content">
            <div
              class="hero-avatar-ring"
              style={ringStyleFor(viewingFriend.custom_color, fVisual.ring, fVisual.glow, fCanVip)}
            >
              {#if viewingFriend.avatar_url}
                <img class="hero-avatar" src={viewingFriend.avatar_url} alt={viewingFriend.username} />
              {:else}
                <div class="hero-avatar placeholder">
                  {viewingFriend.username.slice(0, 1).toUpperCase()}
                </div>
              {/if}
            </div>

            <div class="hero-meta">
              <div class="hero-badges-row">
                <span class="hero-eyebrow">Профиль друга</span>
                {#each fBadges as rb (rb.label)}
                  <span
                    class="role-tag"
                    title={rb.tooltip}
                    style={`color: ${rb.color}; background: ${rb.bg}`}
                  >
                    {rb.label}
                  </span>
                {/each}
                {#if fCanVip && viewingFriend.custom_status}
                  <span
                    class="status-pill"
                    style={viewingFriend.custom_color ? `color: ${viewingFriend.custom_color}` : ''}
                  >
                    {viewingFriend.custom_status}
                  </span>
                {/if}
              </div>

              <h1
                class="hero-username"
                style={fCanVip && viewingFriend.custom_color ? `color: ${viewingFriend.custom_color}` : ''}
              >
                {viewingFriend.username}<span class="hero-tag">#{viewingFriend.tag}</span>
              </h1>

              {#if fMatch !== null}
                <div class="hero-subline">Совпадение вкусов: {fMatch}%</div>
              {/if}
            </div>
          </div>
        </header>

        <section class="stats-row">
          <div class="stat-pill">
            <span class="stat-val">
              {Math.floor((viewingFriend.total_minutes ?? 0) / 60)}ч {(viewingFriend.total_minutes ?? 0) % 60}м
            </span>
            <span class="stat-lbl">Прослушано</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val stat-truncate" title={viewingFriend.top_artists?.[0] ?? '—'}>
              {viewingFriend.top_artists?.[0] ?? '—'}
            </span>
            <span class="stat-lbl">Топ-артист</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val">{viewingFriend.pinned_playlists?.length ?? 0}</span>
            <span class="stat-lbl">Плейлистов</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val">{(() => { const fa = friendsActivityList.find((a) => a.userId === viewingFriend!.id); return (fa ? isFriendOnline(fa) : Boolean(viewingFriend!.now_playing)) ? 'Онлайн' : 'Офлайн'; })()}</span>
            <span class="stat-lbl">Статус</span>
          </div>
        </section>

        {#if (friendsActivityList.find((a) => a.userId === viewingFriend!.id)?.trackId && friendsActivityList.find((a) => a.userId === viewingFriend!.id)?.title) || viewingFriend!.now_playing || viewingFriend!.pinned_track}
          {@const friendAct = friendsActivityList.find((a) => a.userId === viewingFriend!.id)}
          {@const showTr = (friendAct && friendAct.trackId && friendAct.title)
            ? {
                id: friendAct.trackId,
                source: (friendAct.source ?? 'yandex') as 'yandex' | 'soundcloud' | 'local',
                title: friendAct.title,
                artist: friendAct.artist ?? '',
                duration: 0,
                artwork: friendAct.artwork ?? '',
              }
            : (viewingFriend!.now_playing ?? viewingFriend!.pinned_track!)}
          <section class="silk-card">
            <div class="sc-head-sm">
              <Music2 size={14} />
              <span>{(friendAct && isFriendLive(friendAct)) || viewingFriend.now_playing ? 'Сейчас слушает' : (friendAct && friendAct.trackId ? 'Последний трек' : 'Трек дня')}</span>
            </div>
            <div class="mini-track-row">
              {#if showTr.artwork}
                <img class="mt-art" src={showTr.artwork} alt={showTr.title} />
              {:else}
                <div class="mt-art mt-art-empty"><Disc3 size={16} /></div>
              {/if}
              <button
                type="button"
                class="mt-meta-btn"
                onclick={() => openOrPlayTrack(showTr, viewingFriend?.username)}
              >
                <span class="mt-title">{showTr.title}</span>
                <span class="mt-artist">{showTr.artist}</span>
              </button>
              <button
                type="button"
                class="btn-play-sm"
                onclick={() => onPlayTrack(toPlayableTrack(showTr), undefined, viewingFriend?.username)}
              >
                <Play size={12} fill="currentColor" />
                <span>Включить</span>
              </button>
            </div>
          </section>
        {/if}

        {#if viewingFriend.pinned_playlists?.length}
          <section class="silk-card">
            <div class="sc-head-sm">
              <ListMusic size={14} />
              <span>Закреплённые плейлисты</span>
            </div>
            <div class="pinned-pl-grid">
              {#each viewingFriend.pinned_playlists as ppl (ppl.id)}
                <div class="pinned-pl-card">
                  {#if ppl.cover}
                    <img class="ppl-card-art" src={ppl.cover} alt={ppl.title} />
                  {:else}
                    <div class="ppl-card-art ppl-art-empty"><ListMusic size={18} /></div>
                  {/if}
                  <div class="ppl-card-info">
                    <div class="ppl-title">{ppl.title}</div>
                    <div class="ppl-sub">{ppl.totalCount ?? ppl.tracks.length} тр.</div>
                  </div>
                  {#if ppl.tracks.length > 0}
                    <button
                      type="button"
                      class="ppl-card-play"
                      title="Воспроизвести"
                      onclick={() => {
                        const queue = ppl.tracks.map(toPlayableTrack);
                        onPlayTrack(queue[0], queue, ppl.title);
                      }}
                    >
                      <Play size={13} fill="currentColor" />
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          </section>
        {/if}
      {:else}
        {@const mergedAccepted = (() => {
          const fromRest = friendships.filter((f) => f.direction === 'accepted');
          const seenIds = new Set(fromRest.map((f) => f.profile.id));
          const extra: FriendshipEntry[] = [];
          for (const act of friendsActivityList) {
            if (!seenIds.has(act.userId)) {
              extra.push({
                friendshipId: `activity-${act.userId}`,
                status: 'accepted',
                direction: 'accepted',
                profile: {
                  id: act.userId,
                  username: act.username,
                  tag: act.tag,
                  avatar_url: act.avatarUrl ?? '',
                },
              });
            }
          }
          return [...fromRest, ...extra];
        })()}
        {@const acceptedFriends = mergedAccepted}
        {@const incomingReqs = friendships.filter((f) => f.direction === 'incoming')}
        {@const outgoingReqs = friendships.filter((f) => f.direction === 'outgoing')}

        <!-- Silk Hero -->
        <header class="silk-hero">
          <div
            class="hero-banner-bg"
            class:animated={canCustomizeBanner && isAnimatedBanner(customBanner)}
            style={effectiveBannerStyle}
          ></div>

          <div class="hero-content">
            <div class="hero-avatar-ring" style={effectiveRingStyle}>
              {#if editAvatar}
                <img class="hero-avatar" src={editAvatar} alt={editName || profile.username} />
              {:else}
                <div class="hero-avatar placeholder">
                  {(editName || profile.username || 'F').slice(0, 1).toUpperCase()}
                </div>
              {/if}
            </div>

            <div class="hero-meta">
              <div class="hero-badges-row">
                <span class="hero-eyebrow">Профиль Flowly</span>
                {#each roleBadges as rb (rb.label)}
                  <span
                    class="role-tag"
                    title={rb.tooltip}
                    style={`color: ${rb.color}; background: ${rb.bg}`}
                  >
                    {rb.label}
                  </span>
                {/each}
                {#if equippedBadge}
                  <span class="equipped-pill" title={`Закреплённый значок: ${equippedBadge.title}`}>
                    <BadgeEmblem
                      gradient={equippedBadge.gradient}
                      shape={equippedBadge.icon}
                      size={16}
                    />
                    <span>{equippedBadge.title}</span>
                  </span>
                {/if}
                {#if canCustomizeBanner && customStatus.trim()}
                  <span class="status-pill" style={customColor ? `color: ${customColor}` : ''}>
                    {customStatus.trim()}
                  </span>
                {/if}
              </div>

              <h1
                class="hero-username"
                style={canCustomizeBanner && customColor ? `color: ${customColor}` : ''}
              >
                {profile.username}<span class="hero-tag">#{profile.tag}</span>
              </h1>

              <div class="hero-email-row">
                <span class="hero-email">{showEmail ? session.user.email : '••••••@••••'}</span>
                <button
                  type="button"
                  class="icon-tiny-btn"
                  onclick={() => (showEmail = !showEmail)}
                  title={showEmail ? 'Скрыть email' : 'Показать email'}
                  aria-label={showEmail ? 'Скрыть email' : 'Показать email'}
                >
                  {#if showEmail}<EyeOff size={13} />{:else}<Eye size={13} />{/if}
                </button>
              </div>

              <div class="hero-actions">
                <button
                  type="button"
                  class="btn-silk-glass"
                  class:active={editing}
                  onclick={() => (editing = !editing)}
                >
                  <Pencil size={13} />
                  <span>{editing ? 'Скрыть редактор' : 'Редактировать профиль'}</span>
                </button>

                {#if onSyncCloudSettings}
                  <button
                    type="button"
                    class="btn-silk-glass"
                    title="Сохранить настройки в облако аккаунта"
                    disabled={busy}
                    onclick={async () => {
                      busy = true;
                      error = '';
                      info = '';
                      try {
                        await onSyncCloudSettings();
                        info = 'Настройки сохранены в облако аккаунта';
                      } catch (e) {
                        error = e instanceof Error ? e.message : String(e);
                      } finally {
                        busy = false;
                      }
                    }}
                  >
                    <CloudUpload size={13} />
                    <span>В облако</span>
                  </button>
                {/if}

                {#if onOpenSettings}
                  <button
                    type="button"
                    class="btn-silk-glass"
                    onclick={onOpenSettings}
                    title="Настройки"
                    aria-label="Настройки"
                  >
                    <Settings size={13} />
                  </button>
                {/if}

                <button
                  type="button"
                  class="btn-silk-glass danger"
                  onclick={handleLogout}
                  title="Выйти из аккаунта"
                  aria-label="Выйти из аккаунта"
                >
                  <LogOut size={13} />
                  <span>Выйти</span>
                </button>
              </div>
            </div>
          </div>
        </header>

        <!-- Real Stats Row -->
        <section class="stats-row">
          <div class="stat-pill">
            <span class="stat-val">
              {Math.floor(totalListeningMinutes / 60)}ч {totalListeningMinutes % 60}м
            </span>
            <span class="stat-lbl">Прослушано</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val">{collectionStats ? collectionStats.likedCount : 0}</span>
            <span class="stat-lbl">В любимых</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val stat-truncate" title={topArtist}>{topArtist}</span>
            <span class="stat-lbl">Топ-артист</span>
          </div>
          <div class="stat-pill">
            <span class="stat-val">{unlockedCount}/{achievements.length}</span>
            <span class="stat-lbl">Достижений</span>
          </div>
        </section>

        {#if error}<div class="msg err">{error}</div>{/if}
        {#if info}<div class="msg ok">{info}</div>{/if}

        <!-- Inline Silk Profile Editor -->
        {#if editing}
          <section class="silk-card editor-card">
            <div class="sc-head-sm">
              <Pencil size={14} />
              <span>Редактирование профиля</span>
            </div>

            <input
              type="file"
              accept="image/*"
              bind:this={fileInput}
              onchange={handleFileSelect}
              hidden
            />

            <div class="editor-grid">
              <label class="field">
                <span>Никнейм (виден в комнатах и друзьям)</span>
                <input type="text" bind:value={editName} placeholder="Ваш никнейм" />
              </label>

              <div class="field">
                <span>Аватарка</span>
                <div class="avatar-row">
                  <button type="button" class="btn-silk-glass" onclick={() => fileInput?.click()}>
                    <Upload size={13} />
                    <span>Загрузить с ПК</span>
                  </button>
                  <input type="url" bind:value={editAvatar} placeholder="или ссылка https://..." />
                </div>
              </div>
            </div>

            <div class="field">
              <span>Баннер и стиль профиля (VIP / Тестер)</span>
              {#if canCustomizeBanner}
                <input
                  type="file"
                  accept="image/*"
                  bind:this={bannerFileInput}
                  onchange={handleBannerFile}
                  hidden
                />
                <div class="presets-row">
                  {#each BANNER_PRESETS as bp (bp.id)}
                    {@const active = bp.id === 'role' ? !customBanner : customBanner === bp.css}
                    <button
                      type="button"
                      class="preset-chip"
                      class:active
                      onclick={() => setBannerStyle(bp.css)}
                    >
                      <span class="bp-swatch" style={`background: ${bp.css || roleVisual.banner}`}></span>
                      <span>{bp.label}</span>
                    </button>
                  {/each}
                </div>

                <div class="avatar-row">
                  <button
                    type="button"
                    class="btn-silk-glass"
                    onclick={() => bannerFileInput?.click()}
                  >
                    <Upload size={13} />
                    <span>Картинка / GIF</span>
                  </button>
                  <input
                    type="url"
                    value={
                      customBanner.startsWith('http') || customBanner.startsWith('data:')
                        ? customBanner
                        : ''
                    }
                    oninput={(e) => setBannerStyle((e.currentTarget as HTMLInputElement).value)}
                    placeholder="или URL картинки баннера..."
                  />
                </div>

                <div class="sub-field">
                  <span class="sub-label">Цвет ника и рамки аватара</span>
                  <div class="presets-row">
                    {#each COLOR_PRESETS as cp (cp.id)}
                      <button
                        type="button"
                        class="preset-chip"
                        class:active={customColor === cp.color}
                        onclick={() => setCustomColor(cp.color)}
                      >
                        <span
                          class="color-dot"
                          style={`background: ${cp.color || roleVisual.ring}`}
                        ></span>
                        <span>{cp.label}</span>
                      </button>
                    {/each}
                    <label class="preset-chip picker-chip" title="Свой цвет">
                      <input
                        type="color"
                        value={customColor || '#2dd4bf'}
                        oninput={(e) => setCustomColor((e.currentTarget as HTMLInputElement).value)}
                      />
                      <span>Свой</span>
                    </label>
                  </div>
                </div>

                <label class="field">
                  <span>Статус в профиле (до 48 символов)</span>
                  <input
                    type="text"
                    maxlength="48"
                    value={customStatus}
                    oninput={(e) => setCustomStatus((e.currentTarget as HTMLInputElement).value)}
                    placeholder="Например: 🎧 в потоке"
                  />
                </label>
              {:else}
                <div class="empty-social">
                  Кастомные баннеры, цвета и статус открываются с ролью VIP или Тестер.
                </div>
              {/if}
            </div>

            <div class="editor-actions">
              <button
                type="button"
                class="btn-silk-primary"
                disabled={busy}
                onclick={handleSaveProfile}
              >
                <Save size={14} />
                <span>{busy ? 'Сохранение...' : 'Сохранить'}</span>
              </button>
              <button type="button" class="btn-silk-ghost" onclick={() => (editing = false)}>
                <span>Отмена</span>
              </button>
            </div>
          </section>
        {/if}

        <!-- Silk Tabs -->
        <div class="silk-tabs" role="tablist" aria-label="Разделы профиля">
          <button
            type="button"
            role="tab"
            aria-selected={profileTab === 'overview'}
            class="silk-tab"
            class:active={profileTab === 'overview'}
            onclick={() => (profileTab = 'overview')}
          >
            <User size={14} />
            <span>Обзор</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={profileTab === 'friends'}
            class="silk-tab"
            class:active={profileTab === 'friends'}
            onclick={() => {
              profileTab = 'friends';
              void refreshFriends();
            }}
          >
            <Users size={14} />
            <span>Друзья{acceptedFriends.length ? ` (${acceptedFriends.length})` : ''}</span>
            {#if incomingReqs.length > 0}
              <span class="req-dot">{incomingReqs.length}</span>
            {/if}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={profileTab === 'top'}
            class="silk-tab"
            class:active={profileTab === 'top'}
            onclick={() => {
              profileTab = 'top';
              void refreshFriends();
            }}
          >
            <Trophy size={14} />
            <span>Топ друзей</span>
          </button>
        </div>

        {#if profileTab === 'overview'}
          <div class="overview-stack">
            <section class="silk-card period-stats-card">
              <div class="sc-head-row">
                <div class="sc-head-sm"><Clock size={14} /><span>Активность прослушивания</span></div>
                <div class="fr-btns">
                  <span class="sync-pill" class:offline={cloudSyncStatus === 'offline' || cloudSyncStatus === 'error'}>
                    {#if cloudSyncStatus === 'syncing'}
                      Синхронизация...
                    {:else if cloudPendingCount > 0}
                      В очереди: {cloudPendingCount}
                    {:else if cloudSyncStatus === 'synced'}
                      Облако синхронизировано
                    {:else if cloudSyncStatus === 'offline'}
                      Офлайн (локально)
                    {:else}
                      Локально
                    {/if}
                  </span>
                  {#if onSyncStatsNow}
                    <button type="button" class="btn-icon-sm" onclick={onSyncStatsNow} title="Синхронизировать статистику" aria-label="Синхронизировать статистику">
                      <CloudUpload size={12} />
                    </button>
                  {/if}
                </div>
              </div>
              <div class="period-grid">
                <div class="period-cell">
                  <span class="period-val">{Math.floor(periodDayMin / 60)}ч {periodDayMin % 60}м</span>
                  <span class="period-lbl">За день</span>
                </div>
                <div class="period-cell">
                  <span class="period-val">{Math.floor(periodWeekMin / 60)}ч {periodWeekMin % 60}м</span>
                  <span class="period-lbl">За неделю</span>
                </div>
                <div class="period-cell">
                  <span class="period-val">{Math.floor(periodMonthMin / 60)}ч {periodMonthMin % 60}м</span>
                  <span class="period-lbl">За месяц</span>
                </div>
                <div class="period-cell">
                  <span class="period-val">{Math.floor(totalListeningMinutes / 60)}ч {totalListeningMinutes % 60}м</span>
                  <span class="period-lbl">
                    За всё время{legacyBaselineMinutes > 0 ? ` (история: ${Math.floor(legacyBaselineMinutes / 60)}ч ${legacyBaselineMinutes % 60}м)` : ''}
                  </span>
                </div>
              </div>
            </section>

            {@render rankAndTrophiesCard()}

            <div class="overview-grid-2">
              <!-- Трек дня -->
              <section class="silk-card">
                <div class="sc-head-row">
                  <div class="sc-head-sm"><Heart size={14} /><span>Трек дня</span></div>
                  <div class="fr-btns">
                    {#if currentTrack}
                      <button type="button" class="btn-play-sm" onclick={handlePinCurrentTrack}>
                        <Pin size={12} />
                        <span>Закрепить</span>
                      </button>
                    {/if}
                    {#if profile.pinned_track}
                      <button
                        type="button"
                        class="btn-icon-sm"
                        onclick={handleUnpinTrack}
                        title="Убрать трек дня"
                        aria-label="Убрать трек дня"
                      >
                        <X size={12} />
                      </button>
                    {/if}
                  </div>
                </div>
                {#if profile.pinned_track}
                  {@const pt = profile.pinned_track}
                  <div class="mini-track-row">
                    {#if pt.artwork}
                      <img class="mt-art" src={pt.artwork} alt={pt.title} />
                    {:else}
                      <div class="mt-art mt-art-empty"><Disc3 size={16} /></div>
                    {/if}
                    <button
                      type="button"
                      class="mt-meta-btn"
                      onclick={() => openOrPlayTrack(pt, 'Трек дня')}
                    >
                      <span class="mt-title">{pt.title}</span>
                      <span class="mt-artist">{pt.artist}</span>
                    </button>
                    <button
                      type="button"
                      class="btn-play-sm"
                      onclick={() => onPlayTrack(toPlayableTrack(pt), undefined, 'Трек дня')}
                      aria-label="Включить трек дня"
                    >
                      <Play size={12} fill="currentColor" />
                    </button>
                  </div>
                {:else}
                  <div class="empty-social">
                    Включи трек и нажми «Закрепить» — его увидят друзья.
                  </div>
                {/if}
              </section>

              <!-- Закреплённые плейлисты -->
              <section class="silk-card">
                <div class="sc-head-row">
                  <div class="sc-head-sm">
                    <ListMusic size={14} />
                    <span>Закреплённые плейлисты ({profile.pinned_playlists?.length ?? 0}/3)</span>
                  </div>
                  {#if playlists.length > 0}
                    <button
                      type="button"
                      class="btn-play-sm"
                      onclick={() => (showPinPicker = !showPinPicker)}
                    >
                      <Pin size={12} />
                      <span>{showPinPicker ? 'Скрыть' : 'Выбрать'}</span>
                    </button>
                  {/if}
                </div>

                {#if showPinPicker && playlists.length > 0}
                  <div class="pin-picker">
                    {#each playlists as pl (pl.id)}
                      {@const pinned = (profile.pinned_playlists ?? []).some((p) => p.id === pl.id)}
                      <button
                        type="button"
                        class="pin-pick-chip"
                        class:active={pinned}
                        onclick={() => handleTogglePinPlaylist(pl)}
                      >
                        <span>{pl.title}</span>
                        {#if pinned}<Check size={11} />{/if}
                      </button>
                    {/each}
                  </div>
                {/if}

                {#if profile.pinned_playlists?.length}
                  <div class="pinned-pl-grid">
                    {#each profile.pinned_playlists as ppl (ppl.id)}
                      <div class="pinned-pl-card">
                        {#if ppl.cover}
                          <img class="ppl-card-art" src={ppl.cover} alt={ppl.title} />
                        {:else}
                          <div class="ppl-card-art ppl-art-empty"><ListMusic size={18} /></div>
                        {/if}
                        <div class="ppl-card-info">
                          <div class="ppl-title">{ppl.title}</div>
                          <div class="ppl-sub">{ppl.totalCount ?? ppl.tracks.length} тр.</div>
                        </div>
                        {#if ppl.tracks.length > 0}
                          <button
                            type="button"
                            class="ppl-card-play"
                            title="Воспроизвести"
                            onclick={() => {
                              const queue = ppl.tracks.map(toPlayableTrack);
                              onPlayTrack(queue[0], queue, ppl.title);
                            }}
                          >
                            <Play size={13} fill="currentColor" />
                          </button>
                        {/if}
                      </div>
                    {/each}
                  </div>
                {:else}
                  <div class="empty-social">
                    Выбери до 3 плейлистов, чтобы друзья могли их слушать в твоём профиле.
                  </div>
                {/if}
              </section>
            </div>
          </div>
        {:else if profileTab === 'friends'}
          <div class="friends-stack">
            <section class="silk-card">
              <div class="privacy-row">
                <span>Показывать друзьям, что я слушаю</span>
                <button
                  type="button"
                  class="pill-toggle"
                  class:on={friendsPrivacy ? friendsPrivacy.shareNowPlaying : shareListening}
                  onclick={() => {
                    if (friendsPrivacy && onFriendsPrivacyChange) {
                      void onFriendsPrivacyChange({
                        ...friendsPrivacy,
                        shareNowPlaying: !friendsPrivacy.shareNowPlaying,
                      });
                    } else {
                      toggleShareListening();
                    }
                  }}
                >
                  {(friendsPrivacy ? friendsPrivacy.shareNowPlaying : shareListening) ? 'Вкл' : 'Выкл'}
                </button>
              </div>
              <div class="friend-search-row">
                <input
                  type="text"
                  bind:value={friendQuery}
                  placeholder="Найти по нику или ник#тег..."
                  onkeydown={(e) => {
                    if (e.key === 'Enter') void handleSearchFriends();
                  }}
                />
                <button type="button" class="btn-silk-primary" onclick={handleSearchFriends}>
                  <Search size={13} />
                  <span>Найти</span>
                </button>
              </div>
              {#if friendMsg}
                <div class={friendMsgErr ? 'msg err' : 'msg ok'}>{friendMsg}</div>
              {/if}
              {#if friendSearchResults.length > 0}
                <div class="search-res-list">
                  {#each friendSearchResults as cand (cand.id)}
                    <div class="friend-row">
                      <span class="fr-name">{cand.username}<span>#{cand.tag}</span></span>
                      <button
                        type="button"
                        class="btn-play-sm"
                        onclick={() => handleSendRequest(cand)}
                      >
                        <UserPlus size={12} />
                        <span>Добавить</span>
                      </button>
                    </div>
                  {/each}
                </div>
              {/if}
            </section>

            {#if incomingReqs.length > 0}
              <section class="silk-card">
                <div class="sc-head-sm"><UserPlus size={14} /><span>Входящие заявки</span></div>
                <div class="friends-list">
                  {#each incomingReqs as req (req.friendshipId)}
                    <div class="friend-row">
                      <span class="fr-name">{req.profile.username}<span>#{req.profile.tag}</span></span>
                      <div class="fr-btns">
                        <button
                          type="button"
                          class="btn-play-sm"
                          onclick={async () => {
                            if (!session) return;
                            await sb.acceptFriendRequest(req.friendshipId, session.access_token);
                            await refreshFriends();
                            await onFriendsMutated?.();
                          }}
                        >
                          <Check size={12} />
                          <span>Принять</span>
                        </button>
                        <button
                          type="button"
                          class="btn-icon-sm"
                          onclick={async () => {
                            if (!session) return;
                            await sb.removeFriendship(req.friendshipId, session.access_token);
                            await refreshFriends();
                            await onFriendsMutated?.();
                          }}
                          title="Отклонить"
                          aria-label="Отклонить заявку"
                        >
                          <X size={12} />
                        </button>
                      </div>
                    </div>
                  {/each}
                </div>
              </section>
            {/if}

            <section class="silk-card">
              <div class="sc-head-sm">
                <Users size={14} />
                <span>Мои друзья</span>
                {#if friendsLoading}<span class="sc-muted">обновление...</span>{/if}
              </div>
              {#if acceptedFriends.length === 0}
                <div class="empty-social">Пока нет друзей. Найди по нику или ник#тег выше.</div>
              {:else}
                <div class="friends-list">
                  {#each acceptedFriends as fr (fr.friendshipId)}
                    {@const fVis = sb.getRoleVisual(fr.profile.role, fr.profile.is_beta)}
                    {@const fMatch = sb.computeTasteMatch(profile.top_artists, fr.profile.top_artists)}
                    {@const frAct = friendsActivityList.find((a) => a.userId === fr.profile.id)}
                    {@const frLive = frAct ? isFriendLive(frAct) : false}
                    {@const frOnline = frAct ? isFriendOnline(frAct) : false}
                    <div class="friend-card-row">
                      <button
                        type="button"
                        class="fr-open-btn"
                        onclick={() => (viewingFriend = fr.profile)}
                      >
                        <div class="fr-avatar-ring" style={`background: ${fVis.ring}`}>
                          {#if fr.profile.avatar_url}
                            <img class="fr-avatar" src={fr.profile.avatar_url} alt={fr.profile.username} />
                          {:else}
                            <div class="fr-avatar fr-ph">
                              {fr.profile.username.slice(0, 1).toUpperCase()}
                            </div>
                          {/if}
                        </div>
                        <div class="fr-info">
                          <div class="fr-name">
                            {fr.profile.username}<span>#{fr.profile.tag}</span>
                            {#if fMatch !== null}
                              <span class="match-pill">{fMatch}% вкус</span>
                            {/if}
                          </div>
                          <div class="fr-sub">
                            {#if frAct && frLive && frAct.title}
                              Слушает: {frAct.title}{frAct.artist ? ` — ${frAct.artist}` : ''}
                            {:else if frOnline}
                              В сети
                            {:else if frAct && frAct.title}
                              Последний трек: {frAct.title}{frAct.artist ? ` — ${frAct.artist}` : ''}
                            {:else if fr.profile.pinned_track}
                              Трек дня: {fr.profile.pinned_track.title}
                            {:else}
                              Не в сети
                            {/if}
                          </div>
                        </div>
                      </button>
                      <div class="fr-btns">
                        {#if (frAct && frAct.trackId && frAct.title) || fr.profile.now_playing}
                          {@const playSnap = (frAct && frAct.trackId && frAct.title)
                            ? {
                                id: frAct.trackId,
                                source: (frAct.source ?? 'yandex') as 'yandex' | 'soundcloud' | 'local',
                                title: frAct.title,
                                artist: frAct.artist ?? '',
                                duration: 0,
                                artwork: frAct.artwork ?? '',
                              }
                            : fr.profile.now_playing!}
                          <button
                            type="button"
                            class="btn-play-sm"
                            title="Включить этот трек"
                            aria-label="Включить трек друга"
                            onclick={() =>
                              onPlayTrack(
                                toPlayableTrack(playSnap),
                                undefined,
                                fr.profile.username,
                              )
                            }
                          >
                            <Play size={12} fill="currentColor" />
                          </button>
                        {/if}
                        {#if !fr.friendshipId.startsWith('activity-')}
                        <button
                          type="button"
                          class="btn-icon-sm"
                          title="Удалить из друзей"
                          aria-label="Удалить из друзей"
                          onclick={async () => {
                            if (!session) return;
                            await sb.removeFriendship(fr.friendshipId, session.access_token);
                            await refreshFriends();
                            await onFriendsMutated?.();
                          }}
                        >
                          <X size={12} />
                        </button>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
              {#if outgoingReqs.length > 0}
                <div class="outgoing-note">Исходящих заявок: {outgoingReqs.length}</div>
              {/if}
            </section>
          </div>
        {:else if profileTab === 'top'}
          {@const topList = [
            {
              ...profile,
              total_minutes: Math.max(profile.total_minutes ?? 0, totalListeningMinutes),
              isMe: true,
            },
            ...acceptedFriends.map((f) => ({ ...f.profile, isMe: false })),
          ].sort((a, b) => (b.total_minutes ?? 0) - (a.total_minutes ?? 0))}
          <section class="silk-card">
            <div class="sc-head-sm">
              <Trophy size={14} />
              <span>Топ друзей по прослушиваниям</span>
            </div>
            <div class="friends-list">
              {#each topList as item, idx (item.id)}
                {@const mins = item.total_minutes ?? 0}
                {@const match = item.isMe
                  ? null
                  : sb.computeTasteMatch(profile.top_artists, item.top_artists)}
                <div class="friend-row" class:me-row={item.isMe}>
                  <div class="fr-left">
                    <span class="top-rank">#{idx + 1}</span>
                    <span class="fr-name">{item.username}{item.isMe ? ' (вы)' : ''}</span>
                    {#if match !== null}
                      <span class="match-pill">{match}%</span>
                    {/if}
                  </div>
                  <span class="top-hours">{Math.floor(mins / 60)}ч {mins % 60}м</span>
                </div>
              {/each}
            </div>
          </section>
        {/if}
      {/if}
    {:else}
      <!-- Silk Auth Card (when session is null) -->
      <div class="auth-layout">
        <section class="silk-card auth-card">
          <div class="auth-head">
            <span class="hero-eyebrow">Аккаунт Flowly</span>
            <h1 class="auth-title">Войдите в свой профиль</h1>
            <p class="auth-sub">
              Синхронизируйте настройки, делитесь треком дня с друзьями и открывайте достижения.
            </p>
          </div>

          <div class="silk-tabs" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'login'}
              class="silk-tab"
              class:active={mode === 'login'}
              onclick={() => (mode = 'login')}
            >
              <LogIn size={13} />
              <span>Вход</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'register'}
              class="silk-tab"
              class:active={mode === 'register'}
              onclick={() => (mode = 'register')}
            >
              <UserPlus size={13} />
              <span>Регистрация</span>
            </button>
          </div>

          {#if mode === 'register'}
            <label class="field">
              <span>Никнейм</span>
              <input type="text" bind:value={username} placeholder="Как тебя будут видеть друзья" />
            </label>
          {/if}

          <label class="field">
            <span>Email</span>
            <input type="email" bind:value={email} placeholder="you@example.com" />
          </label>

          <label class="field">
            <span>Пароль</span>
            <input type="password" bind:value={password} placeholder="Минимум 6 символов" />
          </label>

          {#if error}<div class="msg err">{error}</div>{/if}
          {#if info}<div class="msg ok">{info}</div>{/if}

          <div class="auth-actions">
            <button
              type="button"
              class="btn-silk-primary full"
              disabled={busy}
              onclick={mode === 'login' ? handleLogin : handleRegister}
            >
              <span>{busy ? 'Подождите...' : mode === 'login' ? 'Войти' : 'Создать аккаунт'}</span>
            </button>

            <button
              type="button"
              class="btn-silk-glass full"
              disabled={busy}
              onclick={handleGuestLogin}
            >
              <span>Быстрый вход без email (для Jam-комнат)</span>
            </button>
          </div>
        </section>

        {@render rankAndTrophiesCard()}
      </div>
    {/if}
  </div>
</div>

<style>
  .profile-view {
    position: relative;
    min-height: 100%;
    overflow-x: clip;
  }

  .profile-atmo {
    position: absolute;
    inset: -40px -20px auto -20px;
    height: 440px;
    pointer-events: none;
    z-index: 0;
    background:
      radial-gradient(
        ellipse 66% 72% at 18% 20%,
        color-mix(in srgb, var(--profile-amb-1) 30%, transparent),
        transparent 72%
      ),
      radial-gradient(
        ellipse 54% 66% at 68% 16%,
        color-mix(in srgb, var(--profile-amb-2) 22%, transparent),
        transparent 70%
      );
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0) 100%);
  }

  .profile-shell {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 1120px;
    margin: 0 auto;
    padding: 24px 28px 104px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  /* Silk Hero */
  .silk-hero {
    position: relative;
    border-radius: 24px;
    overflow: hidden;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.09));
    background: rgba(255, 255, 255, 0.03);
    padding: 28px;
  }

  .hero-banner-bg {
    position: absolute;
    inset: 0;
    z-index: 0;
    opacity: 0.9;
  }

  .hero-banner-bg.animated {
    background-size: 200% 200% !important;
    animation: bannerShift 12s ease infinite;
  }

  @keyframes bannerShift {
    0% {
      background-position: 0% 50%;
    }
    50% {
      background-position: 100% 50%;
    }
    100% {
      background-position: 0% 50%;
    }
  }

  .hero-banner-bg::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(12, 12, 16, 0.14) 0%, rgba(12, 12, 16, 0.78) 100%);
  }

  .hero-content {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 24px;
    flex-wrap: wrap;
  }

  .hero-avatar-ring {
    flex-shrink: 0;
    width: 116px;
    height: 116px;
    padding: 4px;
    border-radius: 50%;
    display: grid;
    place-items: center;
  }

  .hero-avatar {
    width: 108px;
    height: 108px;
    border-radius: 50%;
    object-fit: cover;
    display: block;
    background: var(--silk-bg-surface, #141418);
  }

  .hero-avatar.placeholder {
    display: grid;
    place-items: center;
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 36px;
    font-weight: 700;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .hero-meta {
    flex: 1;
    min-width: 240px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .hero-badges-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .hero-eyebrow {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--profile-accent-text);
  }

  .role-tag {
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .equipped-pill,
  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.12);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .hero-username {
    margin: 0;
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: clamp(24px, 3vw, 38px);
    font-weight: 700;
    letter-spacing: -0.025em;
    line-height: 1.08;
    color: var(--silk-text-primary, #f7f4f2);
    word-break: break-word;
  }

  .hero-tag {
    font-weight: 500;
    font-size: 0.58em;
    opacity: 0.55;
    margin-left: 6px;
  }

  .hero-email-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .hero-email,
  .hero-subline {
    font-size: 13px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
  }

  .icon-tiny-btn {
    display: inline-grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: rgba(255, 255, 255, 0.05);
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
    cursor: pointer;
  }

  .icon-tiny-btn:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--silk-text-primary, #fff);
  }

  .hero-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }

  .btn-silk-glass,
  .btn-silk-primary,
  .btn-silk-ghost,
  .back-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    padding: 8px 14px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 160ms ease, border-color 160ms ease, color 160ms ease, transform 120ms ease;
  }

  .btn-silk-glass,
  .back-btn {
    border: 1px solid rgba(255, 240, 236, 0.12);
    background: rgba(255, 245, 242, 0.07);
    color: var(--silk-text-primary, #f7f4f2);
    backdrop-filter: blur(12px);
  }

  .btn-silk-glass:hover:not(:disabled),
  .back-btn:hover {
    background: rgba(255, 245, 242, 0.14);
  }

  .btn-silk-glass.active {
    border-color: color-mix(in srgb, var(--profile-accent) 55%, transparent);
    background: color-mix(in srgb, var(--profile-accent) 20%, transparent);
  }

  .btn-silk-glass.danger:hover:not(:disabled) {
    border-color: rgba(244, 63, 94, 0.45);
    background: rgba(244, 63, 94, 0.18);
    color: #fda4af;
  }

  .btn-silk-primary {
    border: none;
    background: var(--profile-accent);
    color: var(--profile-on-accent);
    font-weight: 600;
  }

  .btn-silk-primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .btn-silk-ghost {
    border: 1px solid rgba(255, 240, 236, 0.1);
    background: transparent;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
  }

  .btn-silk-ghost:hover {
    background: rgba(255, 255, 255, 0.06);
    color: var(--silk-text-primary, #fff);
  }

  .btn-silk-primary.full,
  .btn-silk-glass.full {
    width: 100%;
  }

  .btn-silk-primary:disabled,
  .btn-silk-glass:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  /* Stats row */
  .stats-row {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 12px;
  }

  .stat-pill {
    padding: 14px 16px;
    border-radius: 18px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.035);
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .stat-val {
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 17px;
    font-weight: 700;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .stat-truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .stat-lbl {
    font-size: 12px;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.52));
  }

  /* Silk Cards */
  .silk-card {
    padding: 18px 20px;
    border-radius: 20px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.035);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .warn-box {
    color: #fcd34d;
    font-size: 13px;
  }

  .sc-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .sc-head-sm {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .sc-muted {
    font-weight: 400;
    font-size: 12px;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.5));
  }

  /* Tabs */
  .silk-tabs {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px;
    border-radius: 999px;
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
    background: rgba(255, 245, 242, 0.03);
    align-self: flex-start;
  }

  .silk-tab {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 7px 14px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.68));
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 150ms ease, color 150ms ease;
  }

  .silk-tab:hover {
    color: var(--silk-text-primary, #fff);
  }

  .silk-tab.active {
    background: var(--profile-accent);
    color: var(--profile-on-accent);
    font-weight: 600;
  }

  .req-dot {
    padding: 1px 6px;
    border-radius: 999px;
    background: #fb7185;
    color: #fff;
    font-size: 11px;
    font-weight: 700;
  }

  /* Overview */
  .overview-stack,
  .friends-stack {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .overview-grid-2 {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }

  /* Rank & Achievements */
  .rank-card {
    gap: 18px;
  }

  .rank-header {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  .rank-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .rank-title-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
  }

  .rank-kicker {
    font-size: 11.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.55));
  }

  .rank-title {
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 17px;
  }

  .rank-bar {
    height: 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }

  .rank-bar i {
    display: block;
    height: 100%;
    border-radius: 999px;
    transition: width 300ms ease;
  }

  .rank-sub {
    font-size: 12px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.65));
  }

  .trophy-shelf {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-top: 14px;
    border-top: 1px solid rgba(255, 240, 236, 0.07);
  }

  .trophy-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .trophy-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }

  .trophy-medal {
    width: 52px;
    height: 52px;
    border-radius: 14px;
    border: 1px solid rgba(255, 240, 236, 0.08);
    background: rgba(255, 255, 255, 0.03);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: transform 140ms ease, border-color 140ms ease, background-color 140ms ease;
  }

  .trophy-medal:hover {
    transform: translateY(-2px);
    background: rgba(255, 255, 255, 0.07);
  }

  .trophy-medal.selected {
    border-color: var(--profile-accent);
    background: color-mix(in srgb, var(--profile-accent) 14%, transparent);
  }

  .trophy-medal.equipped {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--profile-accent) 45%, transparent);
  }

  .trophy-inspector {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 240, 236, 0.07);
  }

  .ti-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .ti-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ti-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .ti-status {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    background: rgba(255, 255, 255, 0.07);
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.55));
  }

  .ti-status.open {
    background: color-mix(in srgb, var(--profile-accent) 18%, transparent);
    color: var(--profile-accent-text);
  }

  .ti-desc {
    font-size: 12.5px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.7));
  }

  .ti-equip-btn {
    align-self: flex-start;
    margin-top: 4px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--silk-text-primary, #fff);
    font-size: 12px;
    cursor: pointer;
  }

  .ti-equip-btn.active {
    background: var(--profile-accent);
    border-color: var(--profile-accent);
    color: var(--profile-on-accent);
    font-weight: 600;
  }

  /* Pinned track & playlists */
  .mini-track-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .mt-art {
    width: 48px;
    height: 48px;
    border-radius: 12px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .mt-art-empty {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.06);
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.5));
  }

  .mt-meta-btn {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 2px;
    cursor: pointer;
  }

  .mt-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--silk-text-primary, #f7f4f2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mt-artist {
    font-size: 12.5px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.65));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .btn-play-sm,
  .btn-icon-sm {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.12);
    background: rgba(255, 245, 242, 0.07);
    color: var(--silk-text-primary, #f7f4f2);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-icon-sm {
    padding: 6px;
  }

  .btn-play-sm:hover,
  .btn-icon-sm:hover {
    background: rgba(255, 245, 242, 0.14);
  }

  .pin-picker {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .pin-pick-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.1);
    background: rgba(255, 255, 255, 0.04);
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
    font-size: 12px;
    cursor: pointer;
  }

  .pin-pick-chip.active {
    border-color: var(--profile-accent);
    background: color-mix(in srgb, var(--profile-accent) 18%, transparent);
    color: var(--silk-text-primary, #fff);
  }

  .pinned-pl-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 10px;
  }

  .pinned-pl-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 240, 236, 0.07);
  }

  .ppl-card-art {
    width: 44px;
    height: 44px;
    border-radius: 10px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .ppl-art-empty {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.06);
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.5));
  }

  .ppl-card-info {
    flex: 1;
    min-width: 0;
  }

  .ppl-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-primary, #f7f4f2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ppl-sub {
    font-size: 11.5px;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.55));
  }

  .ppl-card-play {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: none;
    background: var(--profile-accent);
    color: var(--profile-on-accent);
    display: grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .empty-social {
    font-size: 13px;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.55));
  }

  /* Friends & Top */
  .privacy-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13.5px;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .pill-toggle {
    padding: 5px 14px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .pill-toggle.on {
    background: var(--profile-accent);
    border-color: var(--profile-accent);
    color: var(--profile-on-accent);
  }

  .friend-search-row {
    display: flex;
    gap: 8px;
  }

  .friend-search-row input,
  .field input {
    flex: 1;
    min-width: 0;
    padding: 9px 13px;
    border-radius: 12px;
    border: 1px solid rgba(255, 240, 236, 0.12);
    background: rgba(0, 0, 0, 0.25);
    color: var(--silk-text-primary, #f7f4f2);
    font-size: 13.5px;
  }

  .friends-list,
  .search-res-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .friend-row,
  .friend-card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 240, 236, 0.06);
  }

  .friend-row.me-row {
    border-color: color-mix(in srgb, var(--profile-accent) 45%, transparent);
    background: color-mix(in srgb, var(--profile-accent) 10%, transparent);
  }

  .fr-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .fr-open-btn {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
    cursor: pointer;
  }

  .fr-avatar-ring {
    width: 44px;
    height: 44px;
    padding: 2px;
    border-radius: 50%;
    flex-shrink: 0;
    display: grid;
    place-items: center;
  }

  .fr-avatar {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    object-fit: cover;
  }

  .fr-ph {
    display: grid;
    place-items: center;
    background: #18181f;
    color: #fff;
    font-weight: 700;
  }

  .fr-info {
    flex: 1;
    min-width: 0;
  }

  .fr-name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--silk-text-primary, #f7f4f2);
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .fr-name span {
    font-weight: 400;
    opacity: 0.55;
  }

  .fr-sub {
    font-size: 12px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.65));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fr-btns {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .match-pill {
    padding: 2px 7px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--profile-accent) 18%, transparent);
    color: var(--profile-accent-text);
    font-size: 11px;
    font-weight: 600;
    opacity: 1 !important;
  }

  .top-rank {
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 13px;
    font-weight: 700;
    color: var(--profile-accent-text);
    min-width: 28px;
  }

  .top-hours {
    font-size: 13px;
    font-weight: 600;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.78));
  }

  .outgoing-note {
    font-size: 12px;
    color: var(--silk-text-muted, rgba(255, 245, 242, 0.5));
  }

  /* Editor & Cropper */
  .editor-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field > span,
  .sub-label {
    font-size: 12px;
    font-weight: 500;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
  }

  .sub-field {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 6px;
  }

  .avatar-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .presets-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .preset-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 11px;
    border-radius: 999px;
    border: 1px solid rgba(255, 240, 236, 0.1);
    background: rgba(255, 255, 255, 0.04);
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.75));
    font-size: 12px;
    cursor: pointer;
  }

  .preset-chip.active {
    border-color: var(--profile-accent);
    background: color-mix(in srgb, var(--profile-accent) 16%, transparent);
    color: var(--silk-text-primary, #fff);
  }

  .bp-swatch,
  .color-dot {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.25);
  }

  .picker-chip input[type='color'] {
    width: 16px;
    height: 16px;
    border: none;
    padding: 0;
    background: transparent;
    cursor: pointer;
  }

  .editor-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .crop-card {
    max-width: 460px;
    margin: 0 auto;
    align-items: center;
  }

  .crop-hint {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.75));
  }

  .crop-viewport {
    width: 200px;
    height: 200px;
    border-radius: 50%;
    overflow: hidden;
    position: relative;
    border: 2px solid var(--profile-accent);
    background: #0e0e12;
    cursor: grab;
    touch-action: none;
  }

  .crop-viewport img {
    position: absolute;
    top: 50%;
    left: 50%;
    max-width: none;
    transform-origin: center;
    translate: -50% -50%;
    user-select: none;
  }

  .zoom-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 12.5px;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.72));
  }

  /* Auth card */
  .auth-layout {
    display: grid;
    grid-template-columns: minmax(300px, 440px) minmax(0, 1fr);
    gap: 20px;
    align-items: start;
  }

  .auth-head {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .auth-title {
    margin: 0;
    font-family: var(--font-display, 'Unbounded', sans-serif);
    font-size: 22px;
    font-weight: 700;
    color: var(--silk-text-primary, #f7f4f2);
  }

  .auth-sub {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    color: var(--silk-text-secondary, rgba(255, 245, 242, 0.68));
  }

  .auth-actions {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
  }

  .msg {
    padding: 10px 14px;
    border-radius: 12px;
    font-size: 13px;
  }

  .msg.err {
    background: rgba(244, 63, 94, 0.14);
    border: 1px solid rgba(244, 63, 94, 0.35);
    color: #fda4af;
  }

  .msg.ok {
    background: rgba(45, 212, 191, 0.14);
    border: 1px solid rgba(45, 212, 191, 0.35);
    color: #5eead4;
  }

  .friend-top-bar {
    display: flex;
    align-items: center;
  }

  .sync-pill {
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--silk-text-secondary, var(--text-secondary));
    background: rgba(255, 240, 236, 0.05);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.08));
  }

  .sync-pill.offline {
    color: #fca5a5;
    border-color: rgba(248, 113, 113, 0.25);
  }

  .period-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
  }

  .period-cell {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    border-radius: 12px;
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--silk-divider, rgba(255, 240, 236, 0.07));
  }

  .period-val {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: 600;
    color: var(--silk-text-primary, var(--text-primary));
    font-variant-numeric: tabular-nums;
  }

  .period-lbl {
    font-size: 11px;
    color: var(--silk-text-muted, var(--text-muted));
  }

  @media (max-width: 860px) {
    .period-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .stats-row {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .overview-grid-2,
    .editor-grid,
    .auth-layout {
      grid-template-columns: 1fr;
    }
  }
</style>
