<script lang="ts">
  import { tick } from 'svelte';
  import {
    ListPlus,
    Image as ImageIcon,
    GitBranch,
    Share2,
    Check,
    ExternalLink,
    Music2,
    Plus,
  } from 'lucide-svelte';
  import type { Playlist, Track } from '../types';
  import { formatTrackTitle } from '../trackTitle';

  interface Props {
    open: boolean;
    track: Track;
    anchorEl?: HTMLElement | null;
    localPlaylists?: Playlist[];
    copied?: boolean;
    shareCardStatus?: string;
    hasCensorOverride?: boolean;
    onClose: () => void;
    onPlayNext?: (track: Track) => void;
    onShareCard?: () => void;
    onOpenSamples?: () => void;
    onCopyLink?: () => void;
    onOpenExternal?: () => void;
    onToggleCensorOverride?: () => void;
    onAddToPlaylist?: (playlistId: string, track: Track) => void;
  }

  let {
    open,
    track,
    anchorEl = null,
    localPlaylists = [],
    copied = false,
    shareCardStatus = '',
    hasCensorOverride = false,
    onClose,
    onPlayNext,
    onShareCard,
    onOpenSamples,
    onCopyLink,
    onOpenExternal,
    onToggleCensorOverride,
    onAddToPlaylist,
  }: Props = $props();

  let menuEl: HTMLDivElement | undefined = $state();
  let posStyle = $state('');

  function portal(node: HTMLElement) {
    if (typeof document !== 'undefined' && node.parentElement !== document.body) {
      document.body.appendChild(node);
    }
    return {
      destroy() {
        node.remove();
      },
    };
  }

  async function updatePosition() {
    await tick();
    if (!menuEl || !anchorEl || typeof window === 'undefined') return;
    const anchor = anchorEl.getBoundingClientRect();
    const menu = menuEl.getBoundingClientRect();
    const pad = 12;
    const gap = 10;
    let left = anchor.right - menu.width;
    let top = anchor.top - menu.height - gap;
    let originY: 'top' | 'bottom' = 'bottom';
    if (left < pad) left = pad;
    if (left + menu.width > window.innerWidth - pad) {
      left = Math.max(pad, window.innerWidth - menu.width - pad);
    }
    if (top < pad) {
      top = Math.min(window.innerHeight - menu.height - pad, anchor.bottom + gap);
      originY = 'top';
    }
    const anchorCenterX = anchor.left + anchor.width / 2;
    const originPxX = Math.max(12, Math.min(menu.width - 12, anchorCenterX - left));
    posStyle = `position: fixed; left: ${Math.round(left)}px; top: ${Math.round(top)}px; transform-origin: ${Math.round(originPxX)}px ${originY};`;
  }

  $effect(() => {
    if (!open) return;
    void updatePosition();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (menuEl?.contains(target) || anchorEl?.contains(target)) return;
      onClose();
    };
    const onViewportChange = () => void updatePosition();
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('resize', onViewportChange);
    window.addEventListener('scroll', onViewportChange, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('resize', onViewportChange);
      window.removeEventListener('scroll', onViewportChange, true);
    };
  });
</script>

{#if open}
  <div
    class="silk-ctx-menu"
    use:portal
    bind:this={menuEl}
    style={posStyle}
    role="menu"
    aria-label={`Действия для ${track.title}`}
  >
    <div class="ctx-header">
      {#if track.artwork}
        <img class="ctx-art" src={track.artwork} alt={track.title} />
      {:else}
        <span class="ctx-art ctx-art-empty"><Music2 size={14} /></span>
      {/if}
      <div class="ctx-meta">
        <div class="ctx-title">{formatTrackTitle(track)}</div>
        <div class="ctx-artist">{track.artist}</div>
      </div>
    </div>

    <div class="ctx-sep"></div>

    <div class="ctx-group">
      {#if onPlayNext}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            onPlayNext(track);
            onClose();
          }}
        >
          <ListPlus size={14} />
          <span>Играть следующим</span>
        </button>
      {/if}
      {#if onShareCard}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => onShareCard()}
        >
          <ImageIcon size={14} />
          <span>{shareCardStatus || 'Карточка трека (PNG)'}</span>
        </button>
      {/if}
      {#if onOpenSamples}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => onOpenSamples()}
        >
          <GitBranch size={14} />
          <span>Сэмплы (WhoSampled)</span>
        </button>
      {/if}
    </div>

    <div class="ctx-sep"></div>

    <div class="ctx-group">
      {#if onCopyLink}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            onCopyLink();
            onClose();
          }}
        >
          {#if copied}
            <Check size={14} />
            <span>Ссылка скопирована</span>
          {:else}
            <Share2 size={14} />
            <span>Поделиться ссылкой</span>
          {/if}
        </button>
      {/if}
      {#if onOpenExternal}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            onOpenExternal();
            onClose();
          }}
        >
          <ExternalLink size={14} />
          <span>Открыть в источнике</span>
        </button>
      {/if}
      {#if track.source === 'yandex' && onToggleCensorOverride}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => onToggleCensorOverride()}
        >
          <Music2 size={14} />
          <span>{hasCensorOverride ? 'Изменить свой звук' : 'Звук без цензуры…'}</span>
        </button>
      {/if}
    </div>

    {#if localPlaylists.length > 0 && onAddToPlaylist}
      <div class="ctx-sep"></div>
      <div class="ctx-group">
        <div class="ctx-group-label">В плейлист</div>
        {#each localPlaylists as pl (pl.id)}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            onclick={() => {
              onAddToPlaylist(pl.id, track);
              onClose();
            }}
          >
            <Plus size={14} />
            <span>{pl.title}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .silk-ctx-menu {
    z-index: 160;
    width: 248px;
    max-height: min(420px, calc(100vh - 32px));
    overflow-y: auto;
    padding: 6px;
    border-radius: 16px;
    background: rgba(20, 16, 18, 0.94);
    border: 1px solid var(--border-strong);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.56);
    display: flex;
    flex-direction: column;
    gap: 4px;
    animation: silkCtxIn var(--dur-silk-fast, 145ms) var(--ease-silk-out, cubic-bezier(0.16, 1, 0.3, 1)) both;
  }

  @keyframes silkCtxIn {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .ctx-header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
  }

  .ctx-art {
    width: 34px;
    height: 34px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .ctx-art-empty {
    display: grid;
    place-items: center;
    background: var(--bg-elevated);
    color: var(--text-muted);
  }

  .ctx-meta {
    min-width: 0;
    flex: 1;
  }

  .ctx-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ctx-artist {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ctx-sep {
    height: 1px;
    margin: 2px 6px;
    background: var(--border-subtle);
  }

  .ctx-group {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .ctx-group-label {
    padding: 4px 10px 2px;
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .ctx-item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 10px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease;
  }

  .ctx-item:hover {
    background: color-mix(in srgb, var(--accent) 14%, rgba(255, 245, 242, 0.04));
    color: var(--accent-text, var(--accent));
  }

  @media (prefers-reduced-motion: reduce) {
    .silk-ctx-menu {
      animation: none;
    }
  }
</style>
