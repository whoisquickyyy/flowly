<script lang="ts">
  import { ExternalLink, Sparkles, X } from 'lucide-svelte';
  import RadixDialog from './ui/RadixDialog.svelte';
  import FlowlyLogo from './FlowlyLogo.svelte';
  import ChangelogContent from './ChangelogContent.svelte';
  import {
    detectDefaultUiLang,
    parseChangelogForLang,
    type ChangelogLang,
  } from '../changelogParser';
  import * as api from '../api';

  interface Props {
    open: boolean;
    version: string;
    notes?: string;
    date?: string | null;
    onClose: () => void;
  }

  let { open, version, notes = '', date = null, onClose }: Props = $props();
  let lang = $state<ChangelogLang>(detectDefaultUiLang());

  const DEFAULT_NOTES_RU = [
    'Редизайн профиля: бесшовный баннер, значки и роли, Зал славы, друзья, «Что слушает друг», совпадение вкусов и закреплённые плейлисты',
    'Полная VIP-кастомизация профиля: анимированные баннеры («Аврора», «Пульс»), цвет ника и рамки аватара, кастомный статус',
    'Бета-канал обновлений: переключатель «Бета-обновления» в настройках и быстрая доставка сборок',
    'Под капотом: авто-восстановление аудиопотока при обрыве сети, полное кэширование Range-запросов, офлайн-фоллбэк и спящий режим WebView2 в трее на паузе',
    'Раздел «Подключения» вынесен в отдельную вкладку настроек, исправлены кнопка воспроизведения и концентрические радиусы обложки',
  ];

  const DEFAULT_NOTES_EN = [
    'Profile redesign: seamless banner, badges and roles, Hall of Fame, friends, "What a friend is listening to", taste match, and pinned playlists',
    'Full VIP profile customization: animated banners ("Aurora", "Pulse"), nickname color, avatar frames, and custom status',
    'Beta update channel: toggle "Beta updates" in settings for early builds',
    'Under the hood: automatic audio stream recovery on network drops, full Range-request caching, offline fallback, and WebView2 tray suspend when paused',
    'Connections moved to a dedicated settings tab; fixed playback button and concentric artwork radii',
  ];

  const parsedChangelog = $derived(
    parseChangelogForLang(notes, lang, lang === 'en' ? DEFAULT_NOTES_EN : DEFAULT_NOTES_RU)
  );

  const githubReleaseUrl = $derived(
    `https://github.com/whoisquickyyy/flowly/releases/tag/v${version.replace(/^v/i, '')}`
  );

  const formattedDate = $derived.by(() => {
    if (!date) return '';
    const d = new Date(date);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleDateString(lang === 'en' ? 'en-US' : 'ru-RU', {
      day: 'numeric',
      month: 'long',
      year: 'numeric',
    });
  });
</script>

<RadixDialog {open} onOpenChange={(v) => { if (!v) onClose(); }} maxWidth="540px">
  <div class="wn-top">
    <span class="wn-pill">
      <Sparkles size={12} />
      <span>{lang === 'en' ? `Updated to v${version}` : `Обновлено до v${version}`}</span>
    </span>
    <button type="button" class="wn-close" onclick={onClose} aria-label={lang === 'en' ? 'Close' : 'Закрыть'}>
      <span>{lang === 'en' ? 'Close' : 'Закрыть'}</span>
      <X size={14} />
    </button>
  </div>

  <div class="wn-stage">
    <div class="wn-hero">
      <div class="wn-logo-wrap">
        <FlowlyLogo size={36} />
      </div>
      <div class="wn-hero-text">
        <h2>{lang === 'en' ? `What's New in Flowly v${version}` : `Что нового в Flowly v${version}`}</h2>
        <p>
          {#if formattedDate}
            {lang === 'en'
              ? `Released ${formattedDate} · Thanks for staying with us!`
              : `Релиз от ${formattedDate} · Спасибо, что остаётесь с нами!`}
          {:else}
            {lang === 'en'
              ? 'App updated successfully · Thanks for staying with us!'
              : 'Приложение успешно обновлено · Спасибо, что остаётесь с нами!'}
          {/if}
        </p>
      </div>
    </div>
  </div>

  <div class="wn-list-box">
    <div class="wn-list-head">
      <div class="wn-list-title">{lang === 'en' ? 'Release Notes' : 'Список изменений'}</div>
      <div class="wn-lang-switch" role="group" aria-label="Changelog language">
        <button
          type="button"
          class:active={lang === 'ru'}
          onclick={() => (lang = 'ru')}
        >
          RU
        </button>
        <button
          type="button"
          class:active={lang === 'en'}
          onclick={() => (lang = 'en')}
        >
          EN
        </button>
      </div>
    </div>
    <div class="wn-list">
      <ChangelogContent parsed={parsedChangelog} {lang} bulletStyle="check" />
    </div>
    <div class="wn-gh-row">
      <button
        type="button"
        class="wn-gh-link"
        onclick={() => api.openExternalUrl(githubReleaseUrl)}
      >
        <span>{lang === 'en' ? 'View full release on GitHub' : 'Подробнее на GitHub'}</span>
        <ExternalLink size={12} />
      </button>
    </div>
  </div>

  <div class="wn-footer">
    <button
      type="button"
      class="wn-btn ghost"
      onclick={() => api.openExternalUrl('https://t.me/whoisquicky')}
    >
      <span>Telegram-канал</span>
      <ExternalLink size={13} />
    </button>
    <button type="button" class="wn-btn primary" onclick={onClose}>
      <span>Погнали слушать</span>
    </button>
  </div>
</RadixDialog>

<style>
  .wn-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .wn-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 700;
    padding: 4px 10px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .wn-close {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
    transition: background-color 0.15s ease, color 0.15s ease;
  }

  .wn-close:hover {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
  }

  .wn-close:focus-visible,
  .wn-btn:focus-visible,
  .wn-lang-switch button:focus-visible,
  .wn-gh-link:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .wn-stage {
    padding: 16px;
    border-radius: var(--radius-md);
    background:
      radial-gradient(circle at 85% 20%, color-mix(in srgb, var(--accent) 20%, transparent), transparent 55%),
      rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
  }

  .wn-hero {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .wn-logo-wrap {
    width: 52px;
    height: 52px;
    border-radius: var(--radius-md);
    display: grid;
    place-items: center;
    background: var(--glass-pill-bg);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .wn-hero-text h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .wn-hero-text p {
    margin: 4px 0 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .wn-list-box {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
    max-height: 280px;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .wn-list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .wn-list-title {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .wn-lang-switch {
    display: inline-flex;
    padding: 2px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .wn-lang-switch button {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 700;
    padding: 3px 8px;
    border-radius: 6px;
    cursor: pointer;
    transition: background-color 0.15s ease, color 0.15s ease;
  }

  .wn-lang-switch button.active {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    color: var(--accent-text, var(--accent));
  }

  .wn-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .wn-gh-row {
    display: flex;
    justify-content: flex-end;
    padding-top: 6px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .wn-gh-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 6px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .wn-gh-link:hover {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .wn-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-top: 2px;
  }

  .wn-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), filter var(--dur-silk-fast) var(--silk-ease);
  }

  .wn-btn.ghost {
    background: var(--glass-pill-bg);
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .wn-btn.ghost:hover {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .wn-btn.primary {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .wn-btn.primary:hover {
    filter: brightness(1.08);
  }
</style>
