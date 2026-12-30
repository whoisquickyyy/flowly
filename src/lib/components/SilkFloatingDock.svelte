<script lang="ts">
  import { tick } from 'svelte';
  import {
    Disc3,
    Flame,
    Library,
    ListMusic,
    BarChart3,
    Radio,
    User,
    Settings,
  } from 'lucide-svelte';

  export type DockTab =
    | 'details'
    | 'trends'
    | 'library'
    | 'playlists'
    | 'recap'
    | 'room'
    | 'settings'
    | 'account';

  interface Props {
    activeTab: string;
    activeArtist: string | null;
    settingsInitialTab: string;
    jamConnected: boolean;
    profile: { username: string; tag?: string; avatar_url?: string | null } | null;
    hidden?: boolean;
    onSelectTab: (tab: DockTab) => void;
  }

  let {
    activeTab,
    activeArtist,
    settingsInitialTab,
    jamConnected,
    profile,
    hidden = false,
    onSelectTab,
  }: Props = $props();

  interface DockItem {
    id: DockTab;
    label: string;
    dividerBefore?: boolean;
  }

  const items = $derived.by((): DockItem[] => {
    const list: DockItem[] = [{ id: 'details', label: 'Сейчас играет' }];
    if (!jamConnected) {
      list.push(
        { id: 'library', label: 'Библиотека' },
        { id: 'playlists', label: 'Плейлисты' },
        { id: 'trends', label: 'Тренды' },
        { id: 'recap', label: 'Итоги', dividerBefore: true }
      );
    }
    list.push({ id: 'room', label: 'Jam-комната' });
    list.push(
      {
        id: 'account',
        label: profile ? profile.username : 'Профиль',
        dividerBefore: true,
      },
      { id: 'settings', label: 'Настройки' }
    );
    return list;
  });

  const resolvedActive = $derived.by((): DockTab | null => {
    if (activeArtist) return null;
    if (activeTab === 'settings') {
      return settingsInitialTab === 'account' ? 'account' : 'settings';
    }
    if (
      activeTab === 'details' ||
      activeTab === 'trends' ||
      activeTab === 'library' ||
      activeTab === 'playlists' ||
      activeTab === 'recap' ||
      activeTab === 'room'
    ) {
      return activeTab;
    }
    return null;
  });

  let dockEl: HTMLElement | undefined = $state();
  let btnEls = $state<Record<string, HTMLButtonElement | null>>({});
  let pillLeft = $state(0);
  let pillWidth = $state(0);
  let pillVisible = $state(false);

  async function syncIndicator() {
    await tick();
    if (!resolvedActive || !dockEl) {
      pillVisible = false;
      return;
    }
    const btn = btnEls[resolvedActive];
    if (!btn) {
      pillVisible = false;
      return;
    }
    pillLeft = btn.offsetLeft;
    pillWidth = btn.offsetWidth;
    pillVisible = true;
  }

  $effect(() => {
    void resolvedActive;
    void items.length;
    void hidden;
    if (hidden) return;
    void syncIndicator();
    if (typeof window === 'undefined') return;
    const onResize = () => void syncIndicator();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    const activeEl = document.activeElement as HTMLElement | null;
    const ids = items.map((i) => i.id);
    const curIdx = ids.findIndex((id) => btnEls[id] === activeEl);
    if (curIdx === -1) return;
    e.preventDefault();
    const nextIdx =
      e.key === 'ArrowRight' ? (curIdx + 1) % ids.length : (curIdx - 1 + ids.length) % ids.length;
    const nextBtn = btnEls[ids[nextIdx]];
    nextBtn?.focus();
  }
</script>

{#if !hidden}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <nav
    class="silk-dock"
    bind:this={dockEl}
    aria-label="Основная навигация"
    onkeydown={handleKeyDown}
  >
    {#if pillVisible}
      <span
        class="dock-active-pill"
        style={`transform: translateX(${pillLeft}px); width: ${pillWidth}px;`}
        aria-hidden="true"
      ></span>
    {/if}

    {#each items as item (item.id)}
      {#if item.dividerBefore}
        <span class="dock-sep" aria-hidden="true"></span>
      {/if}
      {@const isActive = resolvedActive === item.id}
      <button
        type="button"
        class="dock-btn"
        class:active={isActive}
        bind:this={btnEls[item.id]}
        data-tip={item.label}
        aria-label={item.label}
        aria-current={isActive ? 'page' : undefined}
        onclick={() => onSelectTab(item.id)}
      >
        <span class="dock-ico">
          {#if item.id === 'details'}
            <Disc3 size={18} />
          {:else if item.id === 'trends'}
            <Flame size={18} />
          {:else if item.id === 'library'}
            <Library size={18} />
          {:else if item.id === 'playlists'}
            <ListMusic size={18} />
          {:else if item.id === 'recap'}
            <BarChart3 size={18} />
          {:else if item.id === 'room'}
            <Radio size={18} />
            {#if jamConnected}
              <span class="dock-live-dot"></span>
            {/if}
          {:else if item.id === 'account'}
            {#if profile?.avatar_url}
              <img class="dock-avatar" src={profile.avatar_url} alt={profile.username} />
            {:else if profile}
              <span class="dock-initial">{profile.username.slice(0, 1).toUpperCase()}</span>
            {:else}
              <User size={18} />
            {/if}
          {:else}
            <Settings size={18} />
          {/if}
        </span>
      </button>
    {/each}
  </nav>
{/if}

<style>
  .silk-dock {
    position: fixed;
    left: 50%;
    bottom: 18px;
    transform: translateX(-50%);
    z-index: 45;
    height: 58px;
    padding: 0 10px;
    border-radius: 20px;
    background: rgba(20, 16, 18, 0.88);
    border: 1px solid var(--border-subtle);
    box-shadow:
      0 16px 42px rgba(0, 0, 0, 0.56),
      inset 0 1px 0 rgba(255, 245, 242, 0.08);
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .dock-active-pill {
    position: absolute;
    left: 0;
    top: 7px;
    height: 44px;
    border-radius: 14px;
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 245, 242, 0.03));
    border: 1px solid color-mix(in srgb, var(--accent) 32%, transparent);
    pointer-events: none;
    transition:
      transform var(--dur-silk-base, 240ms) var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)),
      width var(--dur-silk-base, 240ms) var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1)),
      background-color var(--dur-silk-base, 240ms) ease,
      border-color var(--dur-silk-base, 240ms) ease;
  }

  .dock-sep {
    width: 1px;
    height: 24px;
    margin: 0 4px;
    background: var(--border-subtle);
    flex-shrink: 0;
  }

  .dock-btn {
    position: relative;
    z-index: 1;
    width: 44px;
    height: 44px;
    border-radius: 14px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: color var(--dur-silk-fast, 145ms) ease, transform var(--dur-silk-fast, 145ms) var(--ease-silk, cubic-bezier(0.22, 1, 0.36, 1));
  }

  .dock-btn:hover {
    color: var(--text-primary);
    transform: translateY(-2px);
  }

  .dock-btn.active {
    color: var(--accent-text, var(--accent));
  }

  .dock-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .dock-ico {
    position: relative;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
  }

  .dock-avatar {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    object-fit: cover;
    border: 1px solid var(--border-strong);
  }

  .dock-initial {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--accent) 22%, var(--bg-elevated));
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 700;
    display: grid;
    place-items: center;
  }

  .dock-live-dot {
    position: absolute;
    top: -1px;
    right: -1px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #34d399;
    box-shadow: 0 0 6px #34d399;
  }

  .dock-btn[data-tip]:hover::after {
    content: attr(data-tip);
    position: absolute;
    bottom: calc(100% + 12px);
    left: 50%;
    transform: translateX(-50%);
    padding: 5px 10px;
    border-radius: 8px;
    background: rgba(20, 16, 18, 0.94);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.45);
  }
</style>
