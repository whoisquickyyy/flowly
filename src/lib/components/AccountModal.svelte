<script lang="ts">
  import { CloudUpload, Crop, Disc3, Eye, EyeOff, Heart, ListMusic, LogIn, LogOut, Music2, Pencil, Pin, Play, Save, Search, Trophy, Upload, User, UserCheck, UserPlus, Users, X, ArrowLeft, Check } from 'lucide-svelte';
  import RadixDialog from './ui/RadixDialog.svelte';
  import RadixSlider from './ui/RadixSlider.svelte';
  import BadgeEmblem from './BadgeEmblem.svelte';
  import * as api from '../api';
  import * as sb from '../supabase';
  import {
    computeAchievements,
    computeCollectionStats,
    getEquippedBadgeId,
    getRankProgress,
    setEquippedBadgeId,
    type CollectionStats,
  } from '../badges';
  import type { ListeningRecap, Playlist, Track } from '../types';
  import type { FlowlyProfile, FriendshipEntry, PinnedPlaylistSnapshot, PublicTrackSnapshot, SupabaseSession } from '../supabase';

  interface Props {
    open: boolean;
    session: SupabaseSession | null;
    profile: FlowlyProfile | null;
    onClose: () => void;
    onAuthChange: (session: SupabaseSession | null, profile: FlowlyProfile | null) => void;
    onSyncCloudSettings?: () => Promise<void>;
    embedded?: boolean;
    playlists?: Playlist[];
    currentTrack?: Track | null;
    onPlayTrack?: (track: Track, queue?: Track[]) => void;
  }

  let {
    open,
    session,
    profile,
    onClose,
    onAuthChange,
    onSyncCloudSettings,
    embedded = false,
    playlists = [],
    currentTrack = null,
    onPlayTrack = () => {},
  }: Props = $props();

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
  let selectedBadgeId = $state<string | null>(null);
  let customBanner = $state('');
  let bannerFileInput: HTMLInputElement | undefined = $state();
  let customColor = $state('');
  let customStatus = $state('');

  const BANNER_PRESETS = [
    { id: 'role', label: 'По роли', css: '' },
    { id: 'aurora', label: 'Аврора ✨', css: 'linear-gradient(125deg, rgba(45, 212, 191, 0.45), rgba(99, 102, 241, 0.4), rgba(236, 72, 153, 0.38), rgba(18, 18, 24, 0.92))' },
    { id: 'pulse', label: 'Пульс ⚡', css: 'linear-gradient(125deg, rgba(251, 191, 36, 0.44), rgba(244, 63, 94, 0.4), rgba(139, 92, 246, 0.36), rgba(18, 18, 24, 0.92))' },
    { id: 'neon', label: 'Неон', css: 'linear-gradient(135deg, rgba(45, 212, 191, 0.42), rgba(139, 92, 246, 0.36) 55%, rgba(18, 18, 24, 0.92))' },
    { id: 'sunset', label: 'Закат', css: 'linear-gradient(135deg, rgba(251, 113, 133, 0.42), rgba(251, 191, 36, 0.28) 55%, rgba(18, 18, 24, 0.92))' },
    { id: 'cyber', label: 'Кибер', css: 'linear-gradient(135deg, rgba(56, 189, 248, 0.42), rgba(236, 72, 153, 0.32) 55%, rgba(18, 18, 24, 0.92))' },
    { id: 'mono', label: 'Монохром', css: 'linear-gradient(135deg, rgba(255, 255, 255, 0.18), rgba(255, 255, 255, 0.04) 60%, rgba(14, 14, 18, 0.95))' },
  ];

  const COLOR_PRESETS = [
    { id: 'role', label: 'По роли', color: '' },
    { id: 'teal', label: 'Бирюза', color: '#2dd4bf' },
    { id: 'gold', label: 'Золото', color: '#fbbf24' },
    { id: 'rose', label: 'Неон-роза', color: '#fb7185' },
    { id: 'violet', label: 'Фиолет', color: '#a78bfa' },
    { id: 'sky', label: 'Небо', color: '#38bdf8' },
  ];

  const canCustomizeBanner = $derived(
    profile?.role === 'vip' ||
      profile?.role === 'beta' ||
      profile?.role === 'creator' ||
      profile?.role === 'admin' ||
      Boolean(profile?.is_beta),
  );

  $effect(() => {
    if (profile?.id && typeof localStorage !== 'undefined') {
      customBanner = profile.custom_banner || localStorage.getItem(`flowly_banner_${profile.id}`) || '';
      customColor = profile.custom_color || localStorage.getItem(`flowly_color_${profile.id}`) || '';
      customStatus = profile.custom_status || localStorage.getItem(`flowly_status_${profile.id}`) || '';
    }
  });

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
  }

  function bannerStyleFor(val: string | null | undefined, fallback: string, allowed: boolean): string {
    const trimmed = (val ?? '').trim();
    if (!trimmed || !allowed) return `background: ${fallback}`;
    if (trimmed.startsWith('http://') || trimmed.startsWith('https://') || trimmed.startsWith('data:')) {
      return `background-image: linear-gradient(180deg, rgba(12,12,16,0.2), rgba(12,12,16,0.72)), url("${trimmed}"); background-size: cover; background-position: center;`;
    }
    return `background: ${trimmed}`;
  }

  function isAnimatedBanner(val: string | null | undefined): boolean {
    const trimmed = (val ?? '').trim();
    return trimmed === BANNER_PRESETS[1].css || trimmed === BANNER_PRESETS[2].css;
  }

  function ringStyleFor(color: string | null | undefined, fallbackRing: string, fallbackGlow: string, allowed: boolean): string {
    const c = (color ?? '').trim();
    if (!c || !allowed) return `background: ${fallbackRing}; box-shadow: ${fallbackGlow}`;
    return `background: linear-gradient(135deg, ${c}, rgba(255,255,255,0.45)); box-shadow: 0 0 18px ${c}55`;
  }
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
    if (!session || !profile) return;
    friendsLoading = true;
    friendships = await sb.fetchFriendships(session.user.id, session.access_token);
    friendsLoading = false;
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

  $effect(() => {
    if ((open || embedded) && session && profile) {
      void refreshFriends();
    }
  });

  // Кадрирование загруженной аватарки
  let fileInput: HTMLInputElement | undefined = $state();
  let cropSrc = $state<string | null>(null);
  let cropImg: HTMLImageElement | undefined = $state();
  let cropZoom = $state(1);
  let cropX = $state(0);
  let cropY = $state(0);
  let dragging = $state(false);
  let dragStart = { x: 0, y: 0, ox: 0, oy: 0 };

  $effect(() => {
    if (profile) {
      editName = profile.username;
      editAvatar = profile.avatar_url || '';
    }
  });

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
      onClose();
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
        onClose();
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
        patch.custom_banner = customBanner.startsWith('data:') ? null : (customBanner.trim() || null);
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
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  function handleGuestLogin() {
    const prof = sb.signInAsGuest(username || 'Слушатель');
    onAuthChange(null, prof);
    onClose();
  }

  function handleLogout() {
    sb.signOut();
    onAuthChange(null, null);
    if (!embedded) onClose();
  }

  const roleBadges = $derived(sb.getRoleBadges(profile?.role, profile?.is_beta));
  const roleVisual = $derived(sb.getRoleVisual(profile?.role, profile?.is_beta));
  const effectiveBannerStyle = $derived(bannerStyleFor(customBanner, roleVisual.banner, canCustomizeBanner));
  const effectiveRingStyle = $derived(ringStyleFor(customColor, roleVisual.ring, roleVisual.glow, canCustomizeBanner));

  let allTimeRecap = $state<ListeningRecap | null>(null);
  let collectionStats = $state<CollectionStats | null>(null);
  let equippedBadgeId = $state<string | null>(getEquippedBadgeId());

  const rankProgress = $derived(getRankProgress(allTimeRecap, collectionStats));
  const achievements = $derived(computeAchievements(allTimeRecap, collectionStats));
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

  $effect(() => {
    if (!open && !embedded) return;
    api
      .getListeningRecap('all')
      .then((res) => {
        allTimeRecap = res;
      })
      .catch(() => {});
    api
      .getLibrarySection('likedSongs', null)
      .then((tracks) => {
        collectionStats = computeCollectionStats(tracks);
      })
      .catch(() => {});
  });

  function toggleEquipBadge(id: string, unlocked: boolean) {
    if (!unlocked) return;
    const next = equippedBadgeId === id ? null : id;
    equippedBadgeId = next;
    setEquippedBadgeId(next);
  }
</script>

{#snippet accountBody()}
      <div class="modal-head">
        <div class="m-title">
          <User size={17} />
          <span>{profile ? 'Профиль Flowly' : 'Аккаунт Flowly'}</span>
        </div>
        {#if !embedded}
          <button type="button" class="close-btn" onclick={onClose} aria-label="Закрыть">
            <X size={16} />
          </button>
        {/if}
      </div>

      {#if !sb.isSupabaseConfigured()}
        <div class="warn-box">
          Supabase ещё не подключён. Вставьте <code>SUPABASE_URL</code> и{' '}
          <code>SUPABASE_ANON_KEY</code> в <code>src/lib/supabase.ts</code>.
        </div>
      {:else if cropSrc}
        <div class="crop-box">
          <div class="crop-hint">
            <Crop size={14} />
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
          <div class="modal-actions">
            <button type="button" class="btn-primary" onclick={applyCrop}>Применить кадр</button>
            <button type="button" class="btn-danger" onclick={() => (cropSrc = null)}>Отмена</button>
          </div>
        </div>
      {:else if session && profile}
        {@const unlockedCount = achievements.filter((a) => a.unlocked).length}
        {@const topArtist = allTimeRecap?.topArtists?.[0]?.name ?? '—'}
        <div class="profile-hero">
          <div class="profile-banner-bg" class:animated={canCustomizeBanner && isAnimatedBanner(customBanner)} style={effectiveBannerStyle}></div>
          <div class="profile-hero-inner">
            <div class="hero-top-row">
              <div class="p-avatar-ring" style={effectiveRingStyle}>
                {#if editAvatar}
                  <img class="p-avatar" src={editAvatar} alt={editName} />
                {:else}
                  <div class="p-avatar placeholder">{(editName || 'F').slice(0, 1).toUpperCase()}</div>
                {/if}
              </div>
              <div class="p-meta">
                <div class="p-name-row">
                  <div class="p-name" style={canCustomizeBanner && customColor ? `color: ${customColor}` : ''}>{profile.username}<span>#{profile.tag}</span></div>
                  {#if equippedBadge}
                    <span class="equipped-pill" title={`Закреплённый значок: ${equippedBadge.title}`}>
                      <BadgeEmblem gradient={equippedBadge.gradient} shape={equippedBadge.icon} size={18} />
                      <span>{equippedBadge.title}</span>
                    </span>
                  {/if}
                  {#each roleBadges as rb}
                    <span
                      class="role-tag"
                      title={rb.tooltip}
                      style={`color: ${rb.color}; background: ${rb.bg}`}
                    >
                      {rb.label}
                    </span>
                  {/each}
                </div>
                <div class="p-email-row">
                  <span class="p-email">{showEmail ? session.user.email : '••••••@••••'}</span>
                  <button
                    type="button"
                    class="email-eye-btn"
                    onclick={() => (showEmail = !showEmail)}
                    title={showEmail ? 'Скрыть email' : 'Показать email'}
                    aria-label={showEmail ? 'Скрыть email' : 'Показать email'}
                  >
                    {#if showEmail}<EyeOff size={12} />{:else}<Eye size={12} />{/if}
                  </button>
                </div>
                {#if canCustomizeBanner && customStatus.trim()}
                  <div class="vip-status-line" style={customColor ? `color: ${customColor}` : ''}>{customStatus.trim()}</div>
                {/if}
              </div>
              <div class="banner-actions">
                {#if onSyncCloudSettings}
                  <button
                    type="button"
                    class="hero-edit-btn"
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
                    <CloudUpload size={12} />
                    <span>В облако</span>
                  </button>
                {/if}
                <button
                  type="button"
                  class="hero-edit-btn"
                  onclick={() => (editing = !editing)}
                  title={editing ? 'Скрыть редактирование' : 'Редактировать профиль'}
                >
                  <Pencil size={12} />
                  <span>{editing ? 'Готово' : 'Изменить'}</span>
                </button>
                <button
                  type="button"
                  class="hero-edit-btn hero-logout-btn"
                  onclick={handleLogout}
                  title="Выйти из аккаунта"
                  aria-label="Выйти из аккаунта"
                >
                  <LogOut size={12} />
                </button>
              </div>
            </div>
          </div>

          <div class="passport-grid">
            <div class="passport-stat">
              <span class="ps-val">{Math.floor(rankProgress.totalMinutes / 60)}ч {rankProgress.totalMinutes % 60}м</span>
              <span class="ps-lbl">Прослушано</span>
            </div>
            <div class="passport-stat">
              <span class="ps-val">{collectionStats ? collectionStats.likedCount : 0}</span>
              <span class="ps-lbl">В любимых</span>
            </div>
            <div class="passport-stat">
              <span class="ps-val ps-truncate" title={topArtist}>{topArtist}</span>
              <span class="ps-lbl">Топ-артист</span>
            </div>
            <div class="passport-stat">
              <span class="ps-val">{unlockedCount}/{achievements.length}</span>
              <span class="ps-lbl">Значков</span>
            </div>
          </div>
        </div>

        {#if editing}
          <input
            type="file"
            accept="image/*"
            bind:this={fileInput}
            onchange={handleFileSelect}
            hidden
          />

          <label class="field">
            <span>Никнейм (виден в комнатах)</span>
            <input type="text" bind:value={editName} placeholder="Ваш никнейм" />
          </label>

          <div class="field">
            <span>Аватарка</span>
            <div class="avatar-row">
              <button type="button" class="btn-upload" onclick={() => fileInput?.click()}>
                <Upload size={14} />
                <span>Загрузить с ПК</span>
              </button>
              <input type="url" bind:value={editAvatar} placeholder="или ссылка https://..." />
            </div>
          </div>

          <div class="field">
            <span>Баннер профиля (VIP / Тестер)</span>
            {#if canCustomizeBanner}
              <input
                type="file"
                accept="image/*"
                bind:this={bannerFileInput}
                onchange={handleBannerFile}
                hidden
              />
              <div class="banner-presets-row">
                {#each BANNER_PRESETS as bp (bp.id)}
                  {@const active = bp.id === 'role' ? !customBanner : customBanner === bp.css}
                  <button
                    type="button"
                    class="banner-preset-chip"
                    class:active
                    onclick={() => setBannerStyle(bp.css)}
                  >
                    <span class="bp-swatch" style={`background: ${bp.css || roleVisual.banner}`}></span>
                    <span>{bp.label}</span>
                  </button>
                {/each}
              </div>
              <div class="avatar-row">
                <button type="button" class="btn-upload" onclick={() => bannerFileInput?.click()}>
                  <Upload size={14} />
                  <span>Картинка / GIF</span>
                </button>
                <input
                  type="url"
                  value={customBanner.startsWith('http') || customBanner.startsWith('data:') ? customBanner : ''}
                  oninput={(e) => setBannerStyle((e.currentTarget as HTMLInputElement).value)}
                  placeholder="или URL картинки баннера..."
                />
              </div>

              <div class="vip-custom-block">
                <span class="vip-sub-label">Цвет ника и рамки аватара</span>
                <div class="vip-color-row">
                  {#each COLOR_PRESETS as cp (cp.id)}
                    <button
                      type="button"
                      class="banner-preset-chip"
                      class:active={customColor === cp.color}
                      onclick={() => setCustomColor(cp.color)}
                    >
                      <span class="vip-color-dot" style={`background: ${cp.color || roleVisual.ring}`}></span>
                      <span>{cp.label}</span>
                    </button>
                  {/each}
                  <label class="banner-preset-chip vip-picker-chip" title="Свой цвет">
                    <input
                      type="color"
                      value={customColor || '#2dd4bf'}
                      oninput={(e) => setCustomColor((e.currentTarget as HTMLInputElement).value)}
                    />
                    <span>Свой</span>
                  </label>
                </div>
              </div>

              <label class="field" style="margin-top: 8px;">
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
              <div class="empty-social">Кастомные баннеры, цвета и статус открываются с ролью VIP или Тестер.</div>
            {/if}
          </div>
        {/if}

        {#if error}<div class="msg err">{error}</div>{/if}
        {#if info}<div class="msg ok">{info}</div>{/if}

        {#if editing}
          <div class="modal-actions">
            <button
              type="button"
              class="btn-primary"
              disabled={busy}
              onclick={async () => {
                await handleSaveProfile();
                if (!error) editing = false;
              }}
            >
              <Save size={14} />
              <span>{busy ? 'Сохранение...' : 'Сохранить'}</span>
            </button>
            <button type="button" class="btn-danger" onclick={() => (editing = false)}>
              <span>Отмена</span>
            </button>
          </div>
        {/if}

        {#if viewingFriend}
          {@const fVisual = sb.getRoleVisual(viewingFriend.role, viewingFriend.is_beta)}
          {@const fBadges = sb.getRoleBadges(viewingFriend.role, viewingFriend.is_beta)}
          {@const fCanVip = viewingFriend.role === 'vip' || viewingFriend.role === 'beta' || viewingFriend.role === 'creator' || viewingFriend.role === 'admin' || Boolean(viewingFriend.is_beta)}
          {@const fMatch = sb.computeTasteMatch(profile.top_artists, viewingFriend.top_artists)}
          <div class="friend-profile-view">
            <button type="button" class="back-friends-btn" onclick={() => (viewingFriend = null)}>
              <ArrowLeft size={13} />
              <span>Назад к друзьям</span>
            </button>

            <div class="profile-hero">
              <div class="profile-banner-bg" class:animated={fCanVip && isAnimatedBanner(viewingFriend.custom_banner)} style={bannerStyleFor(viewingFriend.custom_banner, fVisual.banner, fCanVip)}></div>
              <div class="profile-hero-inner">
                <div class="hero-top-row">
                  <div class="p-avatar-ring" style={ringStyleFor(viewingFriend.custom_color, fVisual.ring, fVisual.glow, fCanVip)}>
                    {#if viewingFriend.avatar_url}
                      <img class="p-avatar" src={viewingFriend.avatar_url} alt={viewingFriend.username} />
                    {:else}
                      <div class="p-avatar placeholder">{viewingFriend.username.slice(0, 1).toUpperCase()}</div>
                    {/if}
                  </div>
                  <div class="p-meta">
                    <div class="p-name-row">
                      <div class="p-name" style={fCanVip && viewingFriend.custom_color ? `color: ${viewingFriend.custom_color}` : ''}>{viewingFriend.username}<span>#{viewingFriend.tag}</span></div>
                      {#each fBadges as rb}
                        <span class="role-tag" title={rb.tooltip} style={`color: ${rb.color}; background: ${rb.bg}`}>{rb.label}</span>
                      {/each}
                    </div>
                    {#if fCanVip && viewingFriend.custom_status}
                      <div class="vip-status-line" style={viewingFriend.custom_color ? `color: ${viewingFriend.custom_color}` : ''}>{viewingFriend.custom_status}</div>
                    {/if}
                    {#if fMatch !== null}
                      <div class="p-email">Совпадение вкусов: {fMatch}%</div>
                    {/if}
                  </div>
                </div>
              </div>
              <div class="passport-grid">
                <div class="passport-stat">
                  <span class="ps-val">{Math.floor((viewingFriend.total_minutes ?? 0) / 60)}ч {(viewingFriend.total_minutes ?? 0) % 60}м</span>
                  <span class="ps-lbl">Прослушано</span>
                </div>
                <div class="passport-stat">
                  <span class="ps-val ps-truncate">{viewingFriend.top_artists?.[0] ?? '—'}</span>
                  <span class="ps-lbl">Топ-артист</span>
                </div>
                <div class="passport-stat">
                  <span class="ps-val">{viewingFriend.pinned_playlists?.length ?? 0}</span>
                  <span class="ps-lbl">Плейлистов</span>
                </div>
                <div class="passport-stat">
                  <span class="ps-val">{viewingFriend.now_playing ? 'Онлайн' : 'Офлайн'}</span>
                  <span class="ps-lbl">Статус</span>
                </div>
              </div>
            </div>

            {#if viewingFriend.now_playing || viewingFriend.pinned_track}
              {@const showTr = viewingFriend.now_playing ?? viewingFriend.pinned_track!}
              <div class="social-card">
                <div class="sc-head-sm">
                  <Music2 size={13} />
                  <span>{viewingFriend.now_playing ? 'Сейчас слушает' : 'Трек дня'}</span>
                </div>
                <div class="mini-track-row">
                  {#if showTr.artwork}
                    <img class="mt-art" src={showTr.artwork} alt={showTr.title} />
                  {:else}
                    <div class="mt-art mt-art-empty"><Disc3 size={16} /></div>
                  {/if}
                  <div class="mt-meta">
                    <div class="mt-title">{showTr.title}</div>
                    <div class="mt-artist">{showTr.artist}</div>
                  </div>
                  <button type="button" class="btn-play-sm" onclick={() => onPlayTrack(toPlayableTrack(showTr))}>
                    <Play size={12} />
                    <span>Включить</span>
                  </button>
                </div>
              </div>
            {/if}

            {#if viewingFriend.pinned_playlists?.length}
              <div class="social-card">
                <div class="sc-head-sm">
                  <ListMusic size={13} />
                  <span>Закреплённые плейлисты</span>
                </div>
                <div class="pinned-pl-list">
                  {#each viewingFriend.pinned_playlists as ppl (ppl.id)}
                    <div class="pinned-pl-row">
                      {#if ppl.cover}
                        <img class="ppl-art" src={ppl.cover} alt={ppl.title} />
                      {:else}
                        <div class="ppl-art ppl-art-empty"><ListMusic size={14} /></div>
                      {/if}
                      <div class="ppl-meta">
                        <div class="ppl-title">{ppl.title}</div>
                        <div class="ppl-sub">{ppl.totalCount ?? ppl.tracks.length} тр.</div>
                      </div>
                      {#if ppl.tracks.length > 0}
                        <button
                          type="button"
                          class="btn-play-sm"
                          onclick={() => {
                            const queue = ppl.tracks.map(toPlayableTrack);
                            onPlayTrack(queue[0], queue);
                          }}
                        >
                          <Play size={12} />
                          <span>Играть</span>
                        </button>
                      {/if}
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        {:else}
          {@const acceptedFriends = friendships.filter((f) => f.direction === 'accepted')}
          {@const incomingReqs = friendships.filter((f) => f.direction === 'incoming')}
          {@const outgoingReqs = friendships.filter((f) => f.direction === 'outgoing')}

          <div class="profile-subtabs" role="tablist">
            <button type="button" class:active={profileTab === 'overview'} onclick={() => (profileTab = 'overview')}>
              <User size={13} />
              <span>Обзор</span>
            </button>
            <button type="button" class:active={profileTab === 'friends'} onclick={() => { profileTab = 'friends'; void refreshFriends(); }}>
              <Users size={13} />
              <span>Друзья{acceptedFriends.length ? ` (${acceptedFriends.length})` : ''}</span>
              {#if incomingReqs.length > 0}
                <span class="req-dot">{incomingReqs.length}</span>
              {/if}
            </button>
            <button type="button" class:active={profileTab === 'top'} onclick={() => { profileTab = 'top'; void refreshFriends(); }}>
              <Trophy size={13} />
              <span>Топ друзей</span>
            </button>
          </div>

          {#if profileTab === 'friends'}
            <div class="social-card">
              <div class="privacy-row">
                <span>Показывать друзьям, что я слушаю</span>
                <button type="button" class="pill-toggle" class:on={shareListening} onclick={toggleShareListening}>
                  {shareListening ? 'Вкл' : 'Выкл'}
                </button>
              </div>
              <div class="friend-search-row">
                <input
                  type="text"
                  bind:value={friendQuery}
                  placeholder="Найти по нику или ник#тег..."
                  onkeydown={(e) => { if (e.key === 'Enter') void handleSearchFriends(); }}
                />
                <button type="button" class="btn-play-sm" onclick={handleSearchFriends}>
                  <Search size={12} />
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
                      <div class="fr-left">
                        <span class="fr-name">{cand.username}<span>#{cand.tag}</span></span>
                      </div>
                      <button type="button" class="btn-play-sm" onclick={() => handleSendRequest(cand)}>
                        <UserPlus size={12} />
                        <span>Добавить</span>
                      </button>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>

            {#if incomingReqs.length > 0}
              <div class="social-card">
                <div class="sc-head-sm"><UserPlus size={13} /><span>Входящие заявки</span></div>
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
                        }}
                        title="Отклонить"
                      >
                        <X size={12} />
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}

            <div class="social-card">
              <div class="sc-head-sm">
                <Users size={13} />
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
                    <div class="friend-card-row">
                      <button type="button" class="fr-open-btn" onclick={() => (viewingFriend = fr.profile)}>
                        <div class="fr-avatar-ring" style={`background: ${fVis.ring}`}>
                          {#if fr.profile.avatar_url}
                            <img class="fr-avatar" src={fr.profile.avatar_url} alt={fr.profile.username} />
                          {:else}
                            <div class="fr-avatar fr-ph">{fr.profile.username.slice(0, 1).toUpperCase()}</div>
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
                            {#if fr.profile.now_playing}
                              Слушает: {fr.profile.now_playing.title} — {fr.profile.now_playing.artist}
                            {:else if fr.profile.pinned_track}
                              Трек дня: {fr.profile.pinned_track.title}
                            {:else}
                              Нажмите, чтобы открыть профиль
                            {/if}
                          </div>
                        </div>
                      </button>
                      <div class="fr-btns">
                        {#if fr.profile.now_playing}
                          <button
                            type="button"
                            class="btn-play-sm"
                            title="Включить этот трек"
                            onclick={() => onPlayTrack(toPlayableTrack(fr.profile.now_playing!))}
                          >
                            <Play size={12} />
                          </button>
                        {/if}
                        <button
                          type="button"
                          class="btn-icon-sm"
                          title="Удалить из друзей"
                          onclick={async () => {
                            if (!session) return;
                            await sb.removeFriendship(fr.friendshipId, session.access_token);
                            await refreshFriends();
                          }}
                        >
                          <X size={12} />
                        </button>
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
              {#if outgoingReqs.length > 0}
                <div class="outgoing-note">Исходящих заявок: {outgoingReqs.length}</div>
              {/if}
            </div>
          {:else if profileTab === 'top'}
            {@const topList = [
              { ...profile, total_minutes: Math.max(profile.total_minutes ?? 0, rankProgress.totalMinutes), isMe: true },
              ...acceptedFriends.map((f) => ({ ...f.profile, isMe: false })),
            ].sort((a, b) => (b.total_minutes ?? 0) - (a.total_minutes ?? 0))}
            <div class="social-card">
              <div class="sc-head-sm"><Trophy size={13} /><span>Топ друзей по прослушиваниям</span></div>
              <div class="friends-list">
                {#each topList as item, idx (item.id)}
                  {@const mins = item.total_minutes ?? 0}
                  {@const match = item.isMe ? null : sb.computeTasteMatch(profile.top_artists, item.top_artists)}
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
            </div>
          {:else}
          <div class="bento-overview">
            <div class="bento-row-2">
              <!-- Звание -->
              <div class="bento-card rank-bento">
                <div class="rank-header">
                  <BadgeEmblem
                    gradient={rankProgress.current.gradient}
                    shape={rankProgress.current.shape}
                    size={40}
                    title={rankProgress.current.title}
                  />
                  <div class="rank-meta">
                    <div class="rank-title-row">
                      <span class="rank-kicker">Звание</span>
                      <strong style={`color: ${rankProgress.current.color}`}>{rankProgress.current.title}</strong>
                    </div>
                    {#if rankProgress.next}
                      <div class="rank-bar">
                        <i
                          style={`width: ${rankProgress.progressPct}%; background: linear-gradient(90deg, ${rankProgress.current.gradient[0]}, ${rankProgress.current.gradient[1]})`}
                        ></i>
                      </div>
                      <div class="rank-sub">
                        {rankProgress.totalMinutes} мин · до «{rankProgress.next.title}» ещё {rankProgress.minutesToNext} мин
                      </div>
                    {:else}
                      <div class="rank-sub">{rankProgress.totalMinutes} мин · максимальное звание!</div>
                    {/if}
                  </div>
                </div>
              </div>

              <!-- Трек дня -->
              <div class="bento-card">
                <div class="sc-head-row">
                  <div class="sc-head-sm"><Heart size={13} /><span>Трек дня</span></div>
                  <div class="fr-btns">
                    {#if currentTrack}
                      <button type="button" class="btn-play-sm" onclick={handlePinCurrentTrack}>
                        <Pin size={12} />
                        <span>Закрепить</span>
                      </button>
                    {/if}
                    {#if profile.pinned_track}
                      <button type="button" class="btn-icon-sm" onclick={handleUnpinTrack} title="Убрать трек дня">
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
                    <div class="mt-meta">
                      <div class="mt-title">{pt.title}</div>
                      <div class="mt-artist">{pt.artist}</div>
                    </div>
                    <button type="button" class="btn-play-sm" onclick={() => onPlayTrack(toPlayableTrack(pt))}>
                      <Play size={12} />
                    </button>
                  </div>
                {:else}
                  <div class="empty-social">Включи трек и нажми «Закрепить» — его увидят друзья.</div>
                {/if}
              </div>
            </div>

            <!-- Закреплённые плейлисты -->
            <div class="bento-card">
              <div class="sc-head-row">
                <div class="sc-head-sm"><ListMusic size={13} /><span>Закреплённые плейлисты ({profile.pinned_playlists?.length ?? 0}/3)</span></div>
                {#if playlists.length > 0}
                  <button type="button" class="btn-play-sm" onclick={() => (showPinPicker = !showPinPicker)}>
                    <Pin size={12} />
                    <span>{showPinPicker ? 'Скрыть' : 'Выбрать'}</span>
                  </button>
                {/if}
              </div>
              {#if showPinPicker && playlists.length > 0}
                <div class="pin-picker">
                  {#each playlists as pl (pl.id)}
                    {@const pinned = (profile.pinned_playlists ?? []).some((p) => p.id === pl.id)}
                    <button type="button" class="pin-pick-chip" class:active={pinned} onclick={() => handleTogglePinPlaylist(pl)}>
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
                            onPlayTrack(queue[0], queue);
                          }}
                        >
                          <Play size={13} />
                        </button>
                      {/if}
                    </div>
                  {/each}
                </div>
              {:else}
                <div class="empty-social">Выбери до 3 плейлистов, чтобы друзья могли их слушать в твоём профиле.</div>
              {/if}
            </div>
          </div>
          {/if}
        {/if}
      {:else}
        <div class="tabs">
          <button type="button" class:active={mode === 'login'} onclick={() => (mode = 'login')}>
            <LogIn size={13} /> Вход
          </button>
          <button type="button" class:active={mode === 'register'} onclick={() => (mode = 'register')}>
            <UserPlus size={13} /> Регистрация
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

        <button
          type="button"
          class="btn-primary full"
          disabled={busy}
          onclick={mode === 'login' ? handleLogin : handleRegister}
        >
          <span>{busy ? 'Подождите...' : mode === 'login' ? 'Войти' : 'Создать аккаунт'}</span>
        </button>

        <button
          type="button"
          class="btn-sm full"
          disabled={busy}
          onclick={handleGuestLogin}
          style="justify-content: center; margin-top: 2px;"
        >
          <span>Быстрый вход без email (для Jam-комнат)</span>
        </button>
      {/if}

{#snippet trophyShelf()}
  <div class="trophy-shelf">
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
              {#if isEquipped}<Check size={12} /><span>Закреплён в профиле</span>{:else}<Pin size={12} /><span>Закрепить в профиле</span>{/if}
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/snippet}

      {#if !session || !profile}
      <!-- Звание и значки пользователя -->
      <div class="ranks-panel">
        <div class="rank-header">
          <BadgeEmblem
            gradient={rankProgress.current.gradient}
            shape={rankProgress.current.shape}
            size={38}
            title={rankProgress.current.title}
          />
          <div class="rank-meta">
            <div class="rank-title-row">
              <span class="rank-kicker">Звание</span>
              <strong style={`color: ${rankProgress.current.color}`}>{rankProgress.current.title}</strong>
            </div>
            {#if rankProgress.next}
              <div class="rank-bar">
                <i
                  style={`width: ${rankProgress.progressPct}%; background: linear-gradient(90deg, ${rankProgress.current.gradient[0]}, ${rankProgress.current.gradient[1]})`}
                ></i>
              </div>
              <div class="rank-sub">
                {rankProgress.totalMinutes} мин · до «{rankProgress.next.title}» ещё {rankProgress.minutesToNext} мин
                {#if collectionStats && collectionStats.yandexCount > 0}
                  · учтено {collectionStats.yandexCount} тр. Яндекса
                {/if}
              </div>
            {:else}
              <div class="rank-sub">{rankProgress.totalMinutes} мин · максимальное звание!</div>
            {/if}
          </div>
        </div>

        {@render trophyShelf()}
      </div>
      {:else if !viewingFriend && profileTab === 'overview'}
      <div class="ranks-panel">
        {@render trophyShelf()}
      </div>
      {/if}
{/snippet}

{#if embedded}
  <div class="account-embedded">
    {@render accountBody()}
  </div>
{:else}
  <RadixDialog {open} onOpenChange={(v) => { if (!v) onClose(); }} maxWidth="440px">
    {@render accountBody()}
  </RadixDialog>
{/if}

<style>
  .account-embedded {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px 18px;
    border-radius: var(--radius-lg);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
  }

  .equipped-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px 2px 4px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: var(--text-primary);
  }

  .ranks-panel {
    margin-top: 6px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .rank-header {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .rank-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .rank-title-row {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .rank-kicker {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-muted);
    font-weight: 700;
  }

  .rank-title-row strong {
    font-size: 14px;
    font-weight: 800;
  }

  .rank-bar {
    height: 5px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }

  .rank-bar i {
    display: block;
    height: 100%;
    border-radius: 999px;
    transition: width 0.3s ease;
  }

  .rank-sub {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .badges-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }

  .badge-tile {
    padding: 8px 6px;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(255, 255, 255, 0.03);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    cursor: default;
    color: var(--text-muted);
    transition: transform 0.14s, border-color 0.15s, background 0.15s;
  }

  .badge-tile.unlocked {
    cursor: pointer;
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.06);
  }

  .badge-tile.unlocked:hover {
    transform: translateY(-2px);
    border-color: rgba(255, 255, 255, 0.24);
  }

  .badge-tile.equipped {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.06));
  }

  .bt-name {
    font-size: 10px;
    font-weight: 600;
    text-align: center;
    line-height: 1.15;
  }

  .modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .m-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 16px;
    font-weight: 800;
    color: var(--text-primary);
  }

  .close-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: none;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .tabs {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    padding: 4px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
  }

  .tabs button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 8px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .tabs button.active {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .field input {
    padding: 9px 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .avatar-row {
    display: flex;
    gap: 8px;
  }

  .avatar-row input {
    flex: 1;
    min-width: 0;
  }

  .btn-upload {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }

  .crop-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
  }

  .crop-hint {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .crop-viewport {
    width: 200px;
    height: 200px;
    border-radius: 50%;
    overflow: hidden;
    border: 2px solid var(--accent);
    background: var(--bg-graphite);
    display: grid;
    place-items: center;
    cursor: grab;
    touch-action: none;
    user-select: none;
  }

  .crop-viewport:active {
    cursor: grabbing;
  }

  .crop-viewport img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
  }

  .zoom-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .zoom-row :global(.rx-slider-root) {
    flex: 1;
  }

  .profile-hero {
    position: relative;
    border-radius: 16px;
    overflow: hidden;
    background: rgba(16, 16, 22, 0.85);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .profile-banner-bg {
    position: absolute;
    inset: 0 0 auto 0;
    height: 150px;
    pointer-events: none;
    -webkit-mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.45) 58%, transparent 100%);
    mask-image: linear-gradient(180deg, rgba(0, 0, 0, 0.95) 0%, rgba(0, 0, 0, 0.45) 58%, transparent 100%);
  }

  .profile-banner-bg::after {
    content: '';
    position: absolute;
    inset: 0;
    background-image: radial-gradient(rgba(255, 255, 255, 0.14) 1px, transparent 1px);
    background-size: 14px 14px;
    opacity: 0.45;
  }

  .profile-banner-bg.animated {
    background-size: 200% 200%;
    animation: vipBannerFlow 9s ease infinite;
  }

  @keyframes vipBannerFlow {
    0%, 100% { background-position: 0% 50%; }
    50% { background-position: 100% 50%; }
  }

  .vip-status-line {
    margin-top: 3px;
    font-size: 12px;
    font-weight: 500;
    color: rgba(255, 255, 255, 0.78);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .vip-custom-block {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .vip-sub-label {
    font-size: 11px;
    color: var(--text-muted);
  }

  .vip-color-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .vip-color-dot {
    width: 11px;
    height: 11px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .vip-picker-chip input[type='color'] {
    width: 14px;
    height: 14px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
  }

  .profile-hero-inner {
    position: relative;
    z-index: 1;
    padding: 18px 16px 14px;
  }

  .hero-top-row {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
  }

  .banner-actions {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    align-self: flex-start;
  }

  .hero-edit-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg-strong);
    backdrop-filter: blur(10px);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .hero-logout-btn {
    padding: 5px 8px;
    color: #fca5a5;
  }

  .p-avatar-ring {
    padding: 2.5px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .p-avatar {
    width: 60px;
    height: 60px;
    border-radius: 50%;
    object-fit: cover;
    display: block;
    border: 2px solid var(--bg-surface);
  }

  .p-avatar.placeholder {
    display: grid;
    place-items: center;
    background: var(--accent);
    color: var(--on-accent, #151214);
    font-weight: 800;
    font-size: 20px;
  }

  .p-meta {
    min-width: 0;
    flex: 1;
  }

  .p-name-row {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .p-name {
    display: inline-flex;
    align-items: baseline;
    font-size: 15.5px;
    font-weight: 700;
    line-height: 1;
  }

  .p-name span {
    color: var(--accent-text, var(--accent));
    font-size: 12px;
    line-height: 1;
    margin-left: 2px;
  }

  .role-tag {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 18px;
    font-size: 10px;
    font-weight: 800;
    line-height: 1;
    padding: 0 7px;
    border-radius: 999px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    transform: translateY(1px);
  }

  .p-email-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }

  .p-email {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .email-eye-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-grid;
    place-items: center;
    padding: 2px;
    cursor: pointer;
  }

  .passport-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 1px;
    background: rgba(255, 255, 255, 0.07);
    border-top: 1px solid rgba(255, 255, 255, 0.07);
  }

  .passport-stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 8px 6px;
    min-width: 0;
    background: rgba(255, 240, 236, 0.03);
  }

  .ps-val {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .ps-truncate {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .profile-subtabs {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.07);
  }

  .profile-subtabs button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 6px 14px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s ease, color 0.15s ease;
  }

  .profile-subtabs button.active {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
  }

  .bento-overview {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .bento-row-2 {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  @media (max-width: 640px) {
    .bento-row-2 {
      grid-template-columns: 1fr;
    }
  }

  .bento-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .pinned-pl-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }

  @media (max-width: 640px) {
    .pinned-pl-grid {
      grid-template-columns: 1fr;
    }
  }

  .pinned-pl-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border-radius: 11px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid rgba(255, 255, 255, 0.07);
    min-width: 0;
  }

  .ppl-card-art {
    width: 42px;
    height: 42px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .ppl-card-info {
    flex: 1;
    min-width: 0;
  }

  .ppl-card-play {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: none;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    display: grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .ppl-card-play:hover {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .req-dot {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 700;
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .social-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .sc-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .sc-head-sm {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .sc-muted,
  .empty-social,
  .outgoing-note {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .mini-track-row,
  .pinned-pl-row,
  .friend-row,
  .friend-card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .mt-art,
  .ppl-art {
    width: 36px;
    height: 36px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .mt-art-empty,
  .ppl-art-empty {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-muted);
  }

  .mt-meta,
  .ppl-meta,
  .fr-info {
    flex: 1;
    min-width: 0;
  }

  .mt-title,
  .ppl-title,
  .fr-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .fr-name span {
    color: var(--text-muted);
    font-size: 11px;
    margin-left: 3px;
  }

  .mt-artist,
  .ppl-sub,
  .fr-sub {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .btn-play-sm {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .btn-icon-sm {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: transparent;
    color: var(--text-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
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
    padding: 4px 9px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .pin-pick-chip.active {
    border-color: var(--accent);
    color: var(--text-primary);
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }

  .pinned-pl-list,
  .friends-list,
  .search-res-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .privacy-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pill-toggle {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .pill-toggle.on {
    border-color: #2dd4bf;
    color: #2dd4bf;
    background: rgba(45, 212, 191, 0.14);
  }

  .friend-search-row {
    display: flex;
    gap: 6px;
  }

  .friend-search-row input {
    flex: 1;
    min-width: 0;
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .fr-open-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
    cursor: pointer;
  }

  .fr-avatar-ring {
    padding: 2px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .fr-avatar {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    object-fit: cover;
    display: block;
  }

  .fr-ph {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    font-weight: 700;
    font-size: 12px;
  }

  .fr-left,
  .fr-btns {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .match-pill {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 700;
    color: #2dd4bf !important;
    background: rgba(45, 212, 191, 0.14);
  }

  .top-rank {
    font-size: 12px;
    font-weight: 800;
    color: var(--accent-text, var(--accent));
    min-width: 24px;
  }

  .top-hours {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .me-row {
    padding: 4px 8px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.05);
  }

  .friend-profile-view {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .back-friends-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
  }

  .banner-presets-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 4px;
  }

  .banner-preset-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .banner-preset-chip.active {
    border-color: var(--accent);
    color: var(--text-primary);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }

  .bp-swatch {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.25);
  }

  .trophy-shelf {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 14px;
    align-items: center;
  }

  @media (max-width: 560px) {
    .trophy-shelf {
      grid-template-columns: 1fr;
    }
  }

  .trophy-grid {
    display: grid;
    grid-template-columns: repeat(4, 48px);
    gap: 8px;
  }

  .trophy-medal {
    width: 48px;
    height: 48px;
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.06);
    background: rgba(255, 255, 255, 0.025);
    display: grid;
    place-items: center;
    cursor: pointer;
    opacity: 0.55;
    transition: transform 0.14s ease, border-color 0.14s ease, opacity 0.14s ease, background 0.14s ease;
  }

  .trophy-medal.unlocked {
    opacity: 1;
    background: rgba(255, 255, 255, 0.045);
  }

  .trophy-medal.selected {
    opacity: 1;
    border-color: rgba(255, 255, 255, 0.28);
    background: rgba(255, 255, 255, 0.09);
    transform: translateY(-1px);
  }

  .trophy-medal.equipped {
    border-color: var(--accent);
    box-shadow: 0 0 12px color-mix(in srgb, var(--accent) 28%, transparent);
  }

  .trophy-inspector {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 14px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 255, 255, 0.07);
    min-width: 0;
  }

  .ti-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .ti-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ti-title {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .ti-status {
    font-size: 10px;
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-muted);
  }

  .ti-status.open {
    color: #2dd4bf;
    background: rgba(45, 212, 191, 0.14);
  }

  .ti-desc {
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .ti-equip-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 2px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .ti-equip-btn.active {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }

  .ps-lbl {
    font-size: 10px;
    color: var(--text-muted);
  }

  .modal-actions {
    width: 100%;
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .btn-cloud {
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }

  .btn-cloud:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.11);
    border-color: rgba(255, 255, 255, 0.24);
  }

  .btn-cloud:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .btn-primary {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 10px 14px;
    border-radius: 10px;
    border: none;
    background: var(--accent);
    color: var(--on-accent, #151214);
    font-size: 13px;
    font-weight: 800;
    cursor: pointer;
  }

  .btn-primary.full {
    width: 100%;
  }

  .btn-danger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 10px 14px;
    border-radius: 10px;
    border: 1px solid rgba(255, 77, 109, 0.35);
    background: rgba(255, 77, 109, 0.12);
    color: #ff6b86;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .msg {
    font-size: 12px;
    padding: 8px 10px;
    border-radius: 8px;
  }

  .msg.err {
    background: rgba(255, 77, 109, 0.14);
    color: #ff859b;
  }

  .msg.ok {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .warn-box {
    font-size: 12.5px;
    line-height: 1.5;
    padding: 12px;
    border-radius: 10px;
    background: rgba(245, 158, 11, 0.12);
    color: #fbbf24;
  }
</style>
