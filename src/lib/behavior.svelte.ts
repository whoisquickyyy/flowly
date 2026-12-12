// Поведение плеера: обход цензуры, метки цензуры/ИИ, автоскип ИИ.
// Реактивный модуль: компоненты читают напрямую без prop-drilling.
// Ключи localStorage: flowly_behavior.

import { ensureCensorList } from './censor.svelte';
import { resetAiTags } from './aiTag.svelte';

export type LyricsSourceMode = 'auto' | 'lrclib' | 'genius' | 'yandex';

export interface BehaviorSettings {
  // Заменять цензурные версии Яндекса на версии без цензуры из FckCensorData
  censorBypass: boolean;
  // Показывать плашку «без цензуры» / «с цензурой» у текущего трека
  censorBadge: boolean;
  // Метки AI (Slopless) в списках, плеере и на странице артиста
  aiLabels: boolean;
  // Автоматически дизлайкать и пропускать ИИ-треки
  aiAutoSkip: boolean;
  // Восстанавливать очередь, трек и позицию после перезапуска
  resumeSession: boolean;
  // Автоматически запускать восстановленный трек при старте
  resumeAutoplay: boolean;
  // Источник текстов: auto = lrclib → genius; яндекс подключается вручную
  lyricsSource: LyricsSourceMode;
  // Автоматический акцентный цвет интерфейса по обложке текущего трека
  adaptiveCoverAccent: boolean;
  // Предзагружать трек при наведении курсора (280мс задержка)
  hoverPreload: boolean;
  // Включены ли глобальные горячие клавиши плеера
  hotkeysEnabled: boolean;
  // Настраиваемые горячие клавиши (KeyboardEvent.code)
  hotkeys: {
    togglePlay: string;
    nextTrack: string;
    prevTrack: string;
    toggleLike: string;
    toggleMute: string;
    miniPlayer: string;
  };
}

const DEFAULT_HOTKEYS = {
  togglePlay: 'Space',
  nextTrack: 'KeyN',
  prevTrack: 'KeyP',
  toggleLike: 'KeyL',
  toggleMute: 'KeyM',
  miniPlayer: 'KeyI',
};

const DEFAULTS: BehaviorSettings = {
  censorBypass: false,
  censorBadge: true,
  aiLabels: true,
  aiAutoSkip: false,
  resumeSession: true,
  resumeAutoplay: true,
  lyricsSource: 'auto',
  adaptiveCoverAccent: false,
  hoverPreload: true,
  hotkeysEnabled: true,
  hotkeys: { ...DEFAULT_HOTKEYS },
};

const STORAGE_KEY = 'flowly_behavior';

function load(): BehaviorSettings {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(STORAGE_KEY) : null;
    if (!raw) return { ...DEFAULTS, hotkeys: { ...DEFAULT_HOTKEYS } };
    const parsed = JSON.parse(raw) as Partial<BehaviorSettings>;
    return {
      ...DEFAULTS,
      ...parsed,
      hotkeys: { ...DEFAULT_HOTKEYS, ...(parsed.hotkeys ?? {}) },
    };
  } catch {
    return { ...DEFAULTS, hotkeys: { ...DEFAULT_HOTKEYS } };
  }
}

export const behavior = $state<BehaviorSettings>(load());

export function updateBehavior(next: Partial<BehaviorSettings>): void {
  Object.assign(behavior, next);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...behavior }));
  } catch {
    // ignore
  }
  // База цензуры нужна всегда — для плашки «с цензурой», не только для подмены
  void ensureCensorList();
  if (!behavior.aiLabels) {
    resetAiTags();
  }
}
