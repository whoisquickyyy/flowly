<script lang="ts">
  import { onMount } from 'svelte';
  import { CheckCircle2, XCircle, RefreshCw, KeyRound, LogOut, ExternalLink, Shield, Globe, Sparkles, Mic, Download, Upload, Cpu, Search, Palette, Layers, Headphones, Info, User, Ban, Bot, History, X, Trash2, Play, Image as ImageIcon } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import { behavior, updateBehavior } from '../behavior.svelte';
  import FlowlyLogo from './FlowlyLogo.svelte';
  import AccountModal from './AccountModal.svelte';
  import RadixSelect from './ui/RadixSelect.svelte';
  import RadixSwitch from './ui/RadixSwitch.svelte';
  import RadixSlider from './ui/RadixSlider.svelte';
  import * as api from '../api';
  import { audioEngine } from '../audioEngine';
  import type { FlowlyProfile, SupabaseSession } from '../supabase';
  import type {
    ActivityConfig,
    CustomBgConfig,
    MixConfig,
    NetworkLyricsSettings,
    Playlist,
    ProxyConfig,
    ProxyMode,
    RadioHostConfig,
    SourceKind,
    SourceStatus,
  } from '../types';

  type SettingsTabId = 'services' | 'appearance' | 'sound' | 'network' | 'integrations' | 'account' | 'general' | 'about';

  interface Props {
    sources: SourceStatus[];
    enabledSources?: SourceKind[];
    onEnabledSourcesChange?: (next: SourceKind[]) => void;
    onSourcesChanged: (next: SourceStatus[]) => void;
    onOpenGuide?: () => void;
    onOpenWhatsNew?: () => void;
    activityConfig?: ActivityConfig;
    onActivityConfigChange?: (next: ActivityConfig) => void;
    playlists?: Playlist[];
    currentActivityLabel?: string;
    activeCssThemeId?: string;
    customThemeCss?: string;
    onApplyCssTheme?: (id: string, css: string) => void;
    radio?: RadioHostConfig;
    radioStatus?: string;
    onRadioChange?: (next: RadioHostConfig) => void;
    onTestRadio?: () => void;
    ramSaverEnabled?: boolean;
    onRamSaverChange?: (next: boolean) => void;
    initialTab?: SettingsTabId;
    mix?: MixConfig;
    onMixChange?: (next: MixConfig) => void;
    sbSession?: SupabaseSession | null;
    sbProfile?: FlowlyProfile | null;
    onAuthChange?: (session: SupabaseSession | null, profile: FlowlyProfile | null) => void;
    onSyncCloudSettings?: () => Promise<void>;
    onBackupImported?: () => void;
    customBgUrl?: string | null;
    customBgConfig?: CustomBgConfig;
    onPickCustomBg?: () => Promise<void>;
    onDropCustomBg?: (file: File) => Promise<void>;
    onClearCustomBg?: () => Promise<void>;
    onCustomBgConfigChange?: (next: CustomBgConfig) => void;
    onUseCustomBgMode?: () => void;
  }

  let {
    sources,
    enabledSources = ['yandex', 'soundcloud'],
    onEnabledSourcesChange = () => {},
    onSourcesChanged,
    onOpenGuide = () => {},
    onOpenWhatsNew = () => {},
    activityConfig = {
      enabled: false,
      codingPlaylistId: '',
      codingEqPreset: 'Lo-Fi',
      codingEco: true,
      gamingEqPreset: 'Gaming',
      gamingEco: true,
      videoAutoPause: true,
      videoAutoResume: true,
      customGames: '',
    },
    onActivityConfigChange = () => {},
    playlists = [],
    currentActivityLabel = '',
    activeCssThemeId = 'default',
    customThemeCss = '',
    onApplyCssTheme = () => {},
    radio = { enabled: false, engine: 'edge', voice: 'male', frequency: 3, city: '' },
    radioStatus = '',
    onRadioChange = () => {},
    onTestRadio = () => {},
    ramSaverEnabled = false,
    onRamSaverChange = () => {},
    initialTab = 'services',
    mix = { enabled: true, preset: 'auto', curve: 'equal-power', durationSec: 6 },
    onMixChange = () => {},
    sbSession = null,
    sbProfile = null,
    onAuthChange = () => {},
    onSyncCloudSettings,
    onBackupImported = () => {},
    customBgUrl = null,
    customBgConfig = { blurPx: 0, dimPct: 45, motion: true, detailsOnly: false, accentFromBg: false },
    onPickCustomBg = async () => {},
    onDropCustomBg = async () => {},
    onClearCustomBg = async () => {},
    onCustomBgConfigChange = () => {},
    onUseCustomBgMode = () => {},
  }: Props = $props();

  let customBgDragOver = $state(false);
  let customBgBusy = $state(false);

  async function handleCustomBgDrop(e: DragEvent) {
    e.preventDefault();
    customBgDragOver = false;
    const file = e.dataTransfer?.files?.[0];
    if (!file || customBgBusy) return;
    if (!/^image\/(png|jpeg|webp|gif)$/i.test(file.type) && !/\.(png|jpe?g|webp|gif)$/i.test(file.name)) {
      return;
    }
    customBgBusy = true;
    try {
      await onDropCustomBg(file);
    } finally {
      customBgBusy = false;
    }
  }

  let backupBusy = $state(false);
  let backupStatus = $state('');
  let backupInputEl: HTMLInputElement | undefined = $state();
  let recordingHotkey = $state<keyof typeof behavior.hotkeys | null>(null);

  const HOTKEY_ITEMS: { key: keyof typeof behavior.hotkeys; label: string }[] = [
    { key: 'togglePlay', label: 'Пауза / Плей' },
    { key: 'nextTrack', label: 'Следующий трек' },
    { key: 'prevTrack', label: 'Предыдущий трек' },
    { key: 'toggleLike', label: 'Лайк текущего трека' },
    { key: 'toggleMute', label: 'Выключить звук' },
    { key: 'miniPlayer', label: 'Мини-плеер' },
  ];

  function formatHotkeyCode(code: string): string {
    return code.replace(/^Key/, '').replace(/^Digit/, '');
  }

  function handleHotkeyRecord(e: KeyboardEvent) {
    if (!recordingHotkey) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.code === 'Escape') {
      recordingHotkey = null;
      return;
    }
    updateBehavior({
      hotkeys: {
        ...behavior.hotkeys,
        [recordingHotkey]: e.code,
      },
    });
    recordingHotkey = null;
  }

  async function handleExportBackup() {
    if (backupBusy) return;
    backupBusy = true;
    backupStatus = '';
    try {
      const data = await api.exportBackup();
      if (!data) {
        backupStatus = 'Доступно только в десктоп-версии Flowly';
        return;
      }
      const json = JSON.stringify(data, null, 2);
      const blob = new Blob([json], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      const dateStr = new Date().toISOString().slice(0, 10);
      a.href = url;
      a.download = `flowly-backup-${dateStr}.json`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      backupStatus = `Экспортировано: ${data.local_playlists.length} плейлистов, ${data.listening_history.length} прослушиваний`;
    } catch (e) {
      backupStatus = `Ошибка экспорта: ${String(e)}`;
    } finally {
      backupBusy = false;
    }
  }

  async function handleImportBackupFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file || backupBusy) return;
    backupBusy = true;
    backupStatus = '';
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as api.FlowlyBackup;
      if (!parsed || typeof parsed !== 'object' || (!Array.isArray(parsed.local_playlists) && !Array.isArray(parsed.listening_history))) {
        backupStatus = 'Неверный формат файла резервной копии';
        return;
      }
      const res = await api.importBackup({
        version: parsed.version ?? 1,
        exported_at: parsed.exported_at ?? 0,
        local_playlists: parsed.local_playlists ?? [],
        listening_history: parsed.listening_history ?? [],
      });
      onBackupImported();
      backupStatus = `Импортировано: +${res.playlists_added} плейлистов, +${res.history_added} прослушиваний`;
    } catch (err) {
      backupStatus = `Ошибка импорта: ${String(err)}`;
    } finally {
      backupBusy = false;
    }
  }

  let installingPiper = $state(false);
  let piperInstallMsg = $state('');

  let audioOutputs = $state<{ value: string; label: string }[]>([
    { value: 'default', label: 'По умолчанию (системное)' },
  ]);
  let selectedOutputId = $state(
    typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_audio_output_id') || 'default' : 'default'
  );
  let outputFeedback = $state('');

  async function refreshAudioOutputs(requestPermission = false) {
    outputFeedback = '';
    try {
      if (!navigator?.mediaDevices?.enumerateDevices) {
        outputFeedback = 'Список устройств недоступен в текущей среде.';
        return;
      }
      let devices = await navigator.mediaDevices.enumerateDevices();
      let outs = devices.filter((d) => d.kind === 'audiooutput');

      const hasRealDevices = outs.some((d) => d.deviceId && d.deviceId !== 'default' && d.label);
      if (!hasRealDevices && requestPermission && navigator.mediaDevices.getUserMedia) {
        try {
          const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
          stream.getTracks().forEach((t) => t.stop());
          devices = await navigator.mediaDevices.enumerateDevices();
          outs = devices.filter((d) => d.kind === 'audiooutput');
        } catch (err) {
          const msg = String(err);
          if (msg.includes('NotAllowed') || msg.includes('Permission')) {
            outputFeedback = 'Доступ отклонён. Разрешите доступ к аудиоустройствам, чтобы увидеть все выходы.';
          } else if (msg.includes('NotFound')) {
            outputFeedback = 'WebView2 скрывает список устройств без активного микрофона/аудиовхода в системе.';
          }
        }
      }

      const opts: { value: string; label: string }[] = [
        { value: 'default', label: 'По умолчанию (системное)' },
      ];
      let unnamedIdx = 1;
      for (const d of outs) {
        if (!d.deviceId || d.deviceId === 'default') continue;
        const label =
          d.label?.trim() ||
          (d.deviceId === 'communications' ? 'Устройство связи (системное)' : `Устройство вывода ${unnamedIdx++}`);
        opts.push({ value: d.deviceId, label });
      }
      audioOutputs = opts;
    } catch {
      // ignore
    }
  }

  async function handleSelectAudioOutput(id: string) {
    selectedOutputId = id;
    outputFeedback = '';
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('flowly_audio_output_id', id);
      }
      const ok = await audioEngine.setOutputDevice(id);
      if (ok && typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('flowly:output-device-changed', { detail: id }));
      }
      if (!ok) {
        outputFeedback = 'Выбор устройства вывода не поддерживается текущей версией WebView.';
      }
    } catch (e) {
      outputFeedback = `Не удалось переключить устройство: ${String(e)}`;
    }
  }

  onMount(() => {
    void refreshAudioOutputs();
    const md = navigator?.mediaDevices;
    if (!md?.addEventListener) return;
    const onDeviceChange = () => void refreshAudioOutputs();
    md.addEventListener('devicechange', onDeviceChange);
    return () => md.removeEventListener('devicechange', onDeviceChange);
  });

  let updateStatus = $state<'idle' | 'checking' | 'available' | 'latest' | 'installing' | 'error'>('idle');
  let updateVersion = $state('');
  let updateNotes = $state('');
  let updateError = $state('');

  async function checkForOtaUpdate() {
    if (updateStatus === 'checking' || updateStatus === 'installing') return;
    updateStatus = 'checking';
    updateError = '';
    try {
      const { check } = await import('@tauri-apps/plugin-updater');
      const upd = await check();
      if (upd) {
        updateVersion = upd.version;
        updateNotes = upd.body ?? '';
        updateStatus = 'available';
      } else {
        updateStatus = 'latest';
      }
    } catch (e) {
      updateError = String(e);
      updateStatus = 'error';
    }
  }

  async function installOtaUpdate() {
    if (updateStatus === 'installing') return;
    updateStatus = 'installing';
    updateError = '';
    try {
      const { check } = await import('@tauri-apps/plugin-updater');
      const { relaunch } = await import('@tauri-apps/plugin-process');
      const upd = await check();
      if (upd) {
        try {
          localStorage.setItem(
            'flowly_pending_changelog',
            JSON.stringify({
              version: upd.version,
              notes: upd.body?.trim() ?? '',
              date: upd.date ?? null,
            })
          );
        } catch {
          // ignore
        }
        await upd.downloadAndInstall();
        await relaunch();
      } else {
        updateStatus = 'latest';
      }
    } catch (e) {
      updateError = String(e);
      updateStatus = 'error';
    }
  }

  async function handleInstallPiper() {
    if (installingPiper) return;
    installingPiper = true;
    piperInstallMsg = 'Скачивание Piper и русских моделей (~130 МБ)...';
    try {
      piperInstallMsg = await api.installPiperTts();
    } catch (e) {
      piperInstallMsg = String(e);
    } finally {
      installingPiper = false;
    }
  }

  let settingsTab = $state<SettingsTabId>('services');
  $effect(() => {
    settingsTab = initialTab;
  });
  let settingsQuery = $state('');

  const settingsTabs: { id: SettingsTabId; label: string; keywords: string }[] = [
    { id: 'services', label: 'Сервисы', keywords: 'яндекс soundcloud токен вход авторизация прокси' },
    { id: 'appearance', label: 'Оформление', keywords: 'тема css стиль цвета шрифт погода динамическая тема' },
    { id: 'sound', label: 'Звук', keywords: 'кроссфейд микс dj переход радио ведущий голос озвучка' },
    { id: 'network', label: 'Сеть и DoH', keywords: 'doh dns cloudflare google прокси сеть' },
    { id: 'integrations', label: 'Интеграции', keywords: 'активность кодинг игры discord rpc' },
    { id: 'account', label: 'Профиль', keywords: 'аккаунт профиль flowly аватар облако вход' },
    { id: 'general', label: 'Система', keywords: 'закрытие трей озу память обновления ota обучение' },
    { id: 'about', label: 'О программе', keywords: 'о программе версия создатель telegram правовая информация' },
  ];

  const filteredSettingsTabs = $derived.by(() => {
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return settingsTabs;
    return settingsTabs.filter(
      (t) => t.label.toLowerCase().includes(q) || t.keywords.includes(q),
    );
  });

  $effect(() => {
    const q = settingsQuery.trim();
    if (q && filteredSettingsTabs.length > 0 && !filteredSettingsTabs.some((t) => t.id === settingsTab)) {
      settingsTab = filteredSettingsTabs[0].id;
    }
  });

  interface CssThemePreset {
    id: string;
    name: string;
    author: string;
    desc: string;
    swatches: [string, string, string];
    css: string;
  }

  const cssThemeStore: CssThemePreset[] = [
    {
      id: 'default',
      name: 'Default Flowly',
      author: 'Flowly',
      desc: 'Классическая тёмная графика с адаптивным акцентом обложки.',
      swatches: ['#0b0b0e', '#131318', '#ff3b5c'],
      css: '',
    },
    {
      id: 'cyberpunk',
      name: 'Cyberpunk Neon',
      author: 'Flowly Studio',
      desc: 'Неоновый маджента-циан, глубокий фиолетовый графит и кибер-свечение.',
      swatches: ['#090614', '#160d2e', '#ff2a85'],
      css: `:root {
  --bg-graphite: #090614;
  --bg-surface: #120b24;
  --bg-elevated: #1c1236;
  --bg-hover: #271a4a;
  --accent: #ff2a85;
  --border-subtle: rgba(0, 240, 255, 0.16);
  --border-strong: rgba(255, 42, 133, 0.42);
}
.shell {
  box-shadow: inset 0 0 90px rgba(0, 240, 255, 0.06);
}
.t-play, .wave-go, .wave-start-btn {
  box-shadow: 0 0 18px rgba(255, 42, 133, 0.45);
}`,
    },
    {
      id: 'nordic',
      name: 'Nordic Frost',
      author: 'Flowly Studio',
      desc: 'Скандинавский минимализм: холодный сланец, ледяной голубой и мягкий контраст.',
      swatches: ['#121820', '#1b2430', '#5cc8ff'],
      css: `:root {
  --bg-graphite: #121820;
  --bg-surface: #19222e;
  --bg-elevated: #222e3d;
  --bg-hover: #2b3a4d;
  --accent: #5cc8ff;
  --text-primary: #eef4fa;
  --text-secondary: #b7c8da;
  --border-subtle: rgba(168, 213, 255, 0.12);
}`,
    },
    {
      id: 'sakura',
      name: 'Sakura Velvet',
      author: 'Flowly Studio',
      desc: 'Тёплая ночная сакура: бархатный сливовый фон и нежно-розовый акцент.',
      swatches: ['#140d14', '#211521', '#ff7eb6'],
      css: `:root {
  --bg-graphite: #140d14;
  --bg-surface: #1f131f;
  --bg-elevated: #2b1b2b;
  --bg-hover: #382438;
  --accent: #ff7eb6;
  --radius-md: 16px;
  --radius-lg: 20px;
  --border-subtle: rgba(255, 166, 209, 0.14);
}`,
    },
    {
      id: 'matrix',
      name: 'Matrix Terminal',
      author: 'Flowly Studio',
      desc: 'Фосфорный зелёный, чёткие границы и атмосфера ночного терминала.',
      swatches: ['#050a06', '#0b140d', '#22ff66'],
      css: `:root {
  --bg-graphite: #050a06;
  --bg-surface: #0a140d;
  --bg-elevated: #102015;
  --bg-hover: #172e1e;
  --accent: #22ff66;
  --text-primary: #dcffe6;
  --text-secondary: #86c99b;
  --border-subtle: rgba(34, 255, 102, 0.18);
  --radius-sm: 4px;
  --radius-md: 6px;
}`,
    },
    {
      id: 'sunset',
      name: 'Sunset Vinyl',
      author: 'Flowly Studio',
      desc: 'Тёплое янтарное золото, глубокий виниловый уголь и мягкие блики.',
      swatches: ['#120e0b', '#1d1712', '#f59e0b'],
      css: `:root {
  --bg-graphite: #120e0b;
  --bg-surface: #1c1611;
  --bg-elevated: #271f18;
  --bg-hover: #332920;
  --accent: #f59e0b;
  --text-primary: #fbf4ea;
  --text-secondary: #d4c2ad;
  --border-subtle: rgba(245, 158, 11, 0.15);
}`,
    },
  ];

  let cssDraft = $state('');
  let cssCopied = $state(false);
  $effect(() => {
    cssDraft = customThemeCss;
  });

  function insertCssSnippet(snippet: string) {
    cssDraft = cssDraft.trim() ? `${cssDraft.trimEnd()}\n${snippet}` : `:root {\n  ${snippet}\n}`;
  }

  const sourceLabels: { id: SourceKind; label: string }[] = [
    { id: 'yandex', label: 'Яндекс Музыка' },
    { id: 'soundcloud', label: 'SoundCloud' },
  ];

  function toggleEnabledSource(id: SourceKind) {
    const exists = enabledSources.includes(id);
    if (exists) {
      if (enabledSources.length <= 1) return; // хотя бы один должен остаться
      onEnabledSourcesChange(enabledSources.filter((s) => s !== id));
    } else {
      onEnabledSourcesChange([...enabledSources, id]);
    }
  }

  let yandexToken = $state('');
  let scToken = $state('');
  let scClientId = $state('');

  let busy = $state<Record<string, boolean>>({});
  let feedback = $state<Record<string, string>>({});
  let proxyDrafts = $state<Record<string, ProxyConfig>>({});

  let netLyrics = $state<NetworkLyricsSettings>({
    doh_enabled: true,
    doh_provider: 'cloudflare',
    discord_rpc_enabled: true,
    discord_client_id: '',
    close_to_tray: false,
    dynamic_theme_enabled: false,
    weather_city: '',
  });
  let netLyricsFeedback = $state('');
  let dohLatencies = $state<Record<string, { ms?: number; err?: boolean }>>({});
  let checkingAllDoh = $state(false);

  const dohPlainServers: { id: string; name: string; url: string }[] = [
    { id: 'google', name: 'Google', url: 'dns.google/dns-query' },
    { id: 'cloudflare', name: 'Cloudflare', url: 'cloudflare-dns.com/dns-query' },
    { id: 'quad9', name: 'Quad9', url: 'dns.quad9.net/dns-query' },
    { id: 'controld', name: 'Control D', url: 'freedns.controld.com/p0' },
    { id: 'dns4eu', name: 'DNS4EU', url: 'unfiltered.joindns4.eu/dns-query' },
    { id: 'yandex', name: 'Яндекс', url: 'common.dot.dns.yandex.net/dns-query' },
  ];

  const dohGeoServers: { id: string; name: string; url: string }[] = [
    { id: 'xbox', name: 'XBOX', url: 'xbox-dns.ru/dns-query' },
    { id: 'comss', name: 'Comss', url: 'dns.comss.one/dns-query' },
    { id: 'dns-ai', name: 'DNS-AI', url: 'dns.dns-ai.ru/dns-query' },
    { id: 'bezmezhau', name: 'Bezmezhau', url: 'sync.bezmezhau.com/dns-query' },
    { id: 'geohide', name: 'GeoHide', url: 'geohide.cc/dns-query' },
    { id: 'malw', name: 'MALW', url: 'dns.malw.link/dns-query' },
    { id: 'webshift', name: 'WebShift', url: 'd.webshiftvpn.ru/dns-query' },
    { id: 'dagami', name: 'Dagami', url: 'dns.dagami.ru/dns-query' },
    { id: 'magicdns', name: 'MagicDNS', url: 'dns.magicdns.ru/dns-query' },
    { id: 'tamaev', name: 'tamaev-gifts.xyz', url: 'tamaev-gifts.xyz/dns-query' },
    { id: 'zombiez', name: 'zombiez.ru', url: 'dns.zombiez.ru/dns-query' },
    { id: 'wlrus', name: 'wlrus.cfd', url: 'dns.wlrus.cfd/dns-query' },
    { id: 'magicinfo', name: 'magicinfo.art', url: 'api.magicinfo.art/dns-query' },
    { id: 'quicbest', name: 'quic.best', url: 'w.quic.best/dns-query' },
  ];

  async function checkAllDohServers() {
    checkingAllDoh = true;
    const all = [...dohPlainServers, ...dohGeoServers];
    await Promise.all(
      all.map(async (srv) => {
        try {
          const ms = await api.testDohServer(srv.id);
          dohLatencies = { ...dohLatencies, [srv.id]: { ms } };
        } catch {
          dohLatencies = { ...dohLatencies, [srv.id]: { err: true } };
        }
      })
    );
    checkingAllDoh = false;
  }

  onMount(async () => {
    try {
      netLyrics = await api.getNetworkLyricsSettings();
    } catch {
      // ignore
    }
  });

  async function saveNetLyrics(next?: Partial<NetworkLyricsSettings>) {
    if (next) {
      netLyrics = { ...netLyrics, ...next };
    }
    busy.netLyrics = true;
    netLyricsFeedback = '';
    try {
      netLyrics = await api.updateNetworkLyricsSettings(netLyrics);
      netLyricsFeedback = 'Настройки сохранены';
    } catch (e) {
      netLyricsFeedback = String(e);
    } finally {
      busy.netLyrics = false;
    }
  }

  $effect(() => {
    for (const s of sources) {
      if (!proxyDrafts[s.source]) {
        proxyDrafts[s.source] = { ...s.proxy };
      }
    }
  });

  function setProxyMode(source: SourceKind, mode: ProxyMode) {
    const cur = proxyDrafts[source] ?? { mode: 'direct', host: '127.0.0.1', port: 1080 };
    proxyDrafts[source] = {
      ...cur,
      mode,
      host: mode !== 'direct' && !cur.host ? '127.0.0.1' : cur.host,
      port: mode !== 'direct' && !cur.port ? 1080 : cur.port,
    };
  }

  async function saveProxy(source: SourceKind) {
    const cfg = proxyDrafts[source];
    if (!cfg) return;
    busy[`proxy-${source}`] = true;
    try {
      const next = await api.updateSourceProxy(source, cfg);
      onSourcesChanged(next);
      feedback[source] = 'Прокси сохранён';
    } catch (e) {
      feedback[source] = String(e);
    } finally {
      busy[`proxy-${source}`] = false;
    }
  }

  async function testApi(source: SourceKind) {
    busy[`test-${source}`] = true;
    try {
      const updated = await api.testSourceConnection(source);
      onSourcesChanged(sources.map((s) => (s.source === source ? updated : s)));
    } finally {
      busy[`test-${source}`] = false;
    }
  }

  async function handleConnectYandex() {
    busy.yandex = true;
    feedback.yandex = '';
    try {
      const next = await api.connectYandex(yandexToken);
      yandexToken = '';
      onSourcesChanged(next);
      feedback.yandex = 'Аккаунт Яндекс Музыки подключён';
    } catch (e) {
      feedback.yandex = String(e);
    } finally {
      busy.yandex = false;
    }
  }

  let scPollTimer: ReturnType<typeof setInterval> | null = null;
  let scOAuthPending = $state(false);
  let showScManual = $state(false);
  let scOAuthRelay = $state(
    typeof localStorage !== 'undefined'
      ? localStorage.getItem('flowly_sc_oauth_relay') || ''
      : ''
  );

  function stopScPolling() {
    if (scPollTimer) {
      clearInterval(scPollTimer);
      scPollTimer = null;
    }
    scOAuthPending = false;
  }

  $effect(() => () => stopScPolling());

  async function handleStartSoundCloudOAuth() {
    stopScPolling();
    busy.soundcloud = true;
    feedback.soundcloud = '';
    try {
      const cleanRelay = scOAuthRelay.trim();
      if (typeof localStorage !== 'undefined' && cleanRelay) {
        localStorage.setItem('flowly_sc_oauth_relay', cleanRelay);
      }
      await api.startSoundCloudOAuth(cleanRelay || null);
      scOAuthPending = true;
      feedback.soundcloud = 'Открыли SoundCloud в браузере — подтвердите вход...';
      let pollInFlight = false;
      scPollTimer = setInterval(async () => {
        if (pollInFlight) return;
        pollInFlight = true;
        try {
          const res = await api.pollSoundCloudOAuth();
          if (res.status.authenticated) {
            stopScPolling();
            busy.soundcloud = false;
            if (res.sources) onSourcesChanged(res.sources);
            feedback.soundcloud = res.status.accountName
              ? `SoundCloud подключён (${res.status.accountName})`
              : 'SoundCloud подключён';
          } else if (res.status.error) {
            stopScPolling();
            busy.soundcloud = false;
            feedback.soundcloud = res.status.error;
          } else if (!res.status.pending) {
            stopScPolling();
            busy.soundcloud = false;
          }
        } catch (e) {
          stopScPolling();
          busy.soundcloud = false;
          feedback.soundcloud = String(e);
        } finally {
          pollInFlight = false;
        }
      }, 700);
    } catch (e) {
      busy.soundcloud = false;
      feedback.soundcloud = String(e);
    }
  }

  async function handleCancelSoundCloudOAuth() {
    stopScPolling();
    busy.soundcloud = false;
    await api.cancelSoundCloudOAuth().catch(() => {});
    feedback.soundcloud = 'Авторизация отменена';
  }

  async function handleConnectSoundCloud() {
    busy.soundcloud = true;
    feedback.soundcloud = '';
    try {
      const next = await api.connectSoundCloud(scToken || null, scClientId || null);
      scToken = '';
      onSourcesChanged(next);
      feedback.soundcloud = 'SoundCloud подключён';
    } catch (e) {
      feedback.soundcloud = String(e);
    } finally {
      busy.soundcloud = false;
    }
  }

  async function handleDisconnect(source: SourceKind) {
    const next = await api.disconnectSource(source);
    onSourcesChanged(next);
    feedback[source] = 'Аккаунт отключён';
  }
</script>

<section class="settings-shell tab-enter">
  <aside class="settings-sidebar">
    <div class="settings-search-box">
      <Search size={13} />
      <input
        type="text"
        bind:value={settingsQuery}
        placeholder="Поиск по настройкам..."
      />
      {#if settingsQuery.trim()}
        <button
          type="button"
          class="search-clear-btn"
          aria-label="Очистить поиск"
          onclick={() => (settingsQuery = '')}
        >
          <X size={12} />
        </button>
      {/if}
    </div>

    <nav class="settings-nav">
      {#each filteredSettingsTabs as st (st.id)}
        <button
          type="button"
          class="s-nav-btn"
          class:active={settingsTab === st.id}
          onclick={() => (settingsTab = st.id)}
        >
          {#if st.id === 'services'}
            <Layers size={15} />
          {:else if st.id === 'appearance'}
            <Palette size={15} />
          {:else if st.id === 'sound'}
            <Headphones size={15} />
          {:else if st.id === 'network'}
            <Globe size={15} />
          {:else if st.id === 'integrations'}
            <Sparkles size={15} />
          {:else if st.id === 'account'}
            <User size={15} />
          {:else if st.id === 'general'}
            <Cpu size={15} />
          {:else}
            <Info size={15} />
          {/if}
          <span>{st.label}</span>
        </button>
      {/each}
      {#if filteredSettingsTabs.length === 0}
        <div class="s-nav-empty">Ничего не найдено</div>
      {/if}
    </nav>

    <div class="settings-sec-note">
      <Shield size={12} />
      <span>Токены шифруются локально в Rust-хранилище.</span>
    </div>
  </aside>

  <div class="settings-content">
    <div class="settings-content-head">
      <h2>{settingsTabs.find((t) => t.id === settingsTab)?.label ?? 'Настройки'}</h2>
      <p class="settings-content-sub">
        {#if settingsTab === 'services'}
          Подключение площадок, активные источники и синхронизация библиотек.
        {:else if settingsTab === 'appearance'}
          Темы оформления, свой фон окна, динамический акцент и поведение навигации.
        {:else if settingsTab === 'sound'}
          Эквалайзер, кроссфейд, нормализация громкости и параметры вывода звука.
        {:else if settingsTab === 'network'}
          Ускорение соединения, прокси, DNS и диагностика сети.
        {:else if settingsTab === 'integrations'}
          Discord Rich Presence, горячие клавиши и внешние интеграции.
        {:else if settingsTab === 'account'}
          Профиль Flowly, облачная синхронизация и управление сессией.
        {:else if settingsTab === 'general'}
          Запуск, трей, обновления, кэш и системные параметры приложения.
        {:else}
          Версия сборки, лицензии и сведения о приложении.
        {/if}
      </p>
    </div>

  {#if settingsTab === 'services'}
  <!-- Выбор активных источников музыки -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Sparkles size={16} />
        <span class="net-title">Активные источники музыки</span>
      </div>
      <button
        type="button"
        class="btn-sm"
        class:active-pill={enabledSources.length === 2}
        onclick={() => onEnabledSourcesChange(['yandex', 'soundcloud'])}
      >
        Все сервисы
      </button>
    </div>
    <p class="active-src-desc">
      Выберите, какие площадки отображать в Волне, Библиотеке, Поиске и Плейлистах. Можно комбинировать или оставить только один сервис.
    </p>
    <div class="active-src-row">
      {#each sourceLabels as sl (sl.id)}
        {@const on = enabledSources.includes(sl.id)}
        <button
          type="button"
          class="src-toggle-pill"
          class:on
          onclick={() => toggleEnabledSource(sl.id)}
        >
          <SourceBadge source={sl.id} showLabel={false} />
          <span>{sl.label}</span>
          <span class="src-state">{on ? 'ВКЛ' : 'ВЫКЛ'}</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          title="Оставить только {sl.label}"
          onclick={() => onEnabledSourcesChange([sl.id])}
        >
          Только
        </button>
      {/each}
    </div>
  </div>
  {/if}

  {#if settingsTab === 'general'}
  <!-- Режим закрытия окна -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Shield size={16} />
        <span class="net-title">Поведение при закрытии окна</span>
      </div>
      <button type="button" class="btn-sm" onclick={onOpenGuide}>
        <Sparkles size={12} />
        <span>Пройти обучение заново</span>
      </button>
    </div>
    <p class="active-src-desc">
      Выберите, что делать при нажатии на крестик: полностью завершать работу Flowly или сворачивать плеер в системный трей.
    </p>
    <div class="active-src-row">
      <button
        type="button"
        class="src-toggle-pill"
        class:on={!netLyrics.close_to_tray}
        onclick={() => saveNetLyrics({ close_to_tray: false })}
      >
        <span>Закрывать полностью</span>
      </button>
      <button
        type="button"
        class="src-toggle-pill"
        class:on={netLyrics.close_to_tray}
        onclick={() => saveNetLyrics({ close_to_tray: true })}
      >
        <span>Сворачивать в трей</span>
      </button>
    </div>
  </div>

  <!-- Резервная копия -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <History size={16} />
        <span class="net-title">Резервная копия данных</span>
      </div>
    </div>
    <p class="active-src-desc">
      Экспортируйте или восстановите локальные плейлисты и историю прослушиваний в один JSON-файл. При импорте существующие данные сохраняются и дополняются без дубликатов.
    </p>
    <div class="active-src-row">
      <button type="button" class="btn-sm" disabled={backupBusy} onclick={handleExportBackup}>
        <Download size={12} />
        <span>Экспортировать JSON</span>
      </button>
      <button
        type="button"
        class="btn-sm"
        disabled={backupBusy}
        onclick={() => backupInputEl?.click()}
      >
        <Upload size={12} />
        <span>Импортировать JSON</span>
      </button>
      <input
        bind:this={backupInputEl}
        type="file"
        accept=".json,application/json"
        style="display:none"
        onchange={handleImportBackupFile}
      />
    </div>
    {#if backupStatus}
      <p class="active-src-desc" style="margin-top:8px;color:var(--accent)">{backupStatus}</p>
    {/if}
  </div>

  <!-- Горячие клавиши -->
  <div class="service-card" role="group" aria-label="Настройка горячих клавиш" onkeydown={handleHotkeyRecord}>
    <div class="card-top">
      <div class="card-title">
        <Headphones size={16} />
        <span class="net-title">Горячие клавиши</span>
      </div>
      <button
        type="button"
        class="btn-sm"
        onclick={() => {
          recordingHotkey = null;
          updateBehavior({
            hotkeys: {
              togglePlay: 'Space',
              nextTrack: 'KeyN',
              prevTrack: 'KeyP',
              toggleLike: 'KeyL',
              toggleMute: 'KeyM',
              miniPlayer: 'KeyI',
            },
          });
        }}
      >
        <span>Сбросить</span>
      </button>
    </div>
    <p class="active-src-desc">
      Нажмите на кнопку клавиши и выберите новое сочетание (Esc — отмена).
    </p>
    <div class="hotkey-grid">
      {#each HOTKEY_ITEMS as item (item.key)}
        <div class="hotkey-row">
          <span class="hotkey-lbl">{item.label}</span>
          <button
            type="button"
            class="src-toggle-pill"
            class:on={recordingHotkey === item.key}
            onclick={() => (recordingHotkey = recordingHotkey === item.key ? null : item.key)}
          >
            <span>{recordingHotkey === item.key ? 'Нажмите клавишу…' : formatHotkeyCode(behavior.hotkeys[item.key])}</span>
          </button>
        </div>
      {/each}
    </div>
  </div>

  <!-- Обход цензуры (FckCensorData) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Ban size={16} />
        <span class="net-title">Обход цензуры (FckCensorData)</span>
      </div>
      <RadixSwitch
        checked={behavior.censorBypass}
        ariaLabel="Обход цензуры"
        onCheckedChange={(v) => updateBehavior({ censorBypass: v })}
      />
    </div>
    <p class="active-src-desc">
      Цензурные версии треков Яндекса автоматически заменяются на версии без цензуры из базы FckCensorData (обновляется раз в сутки). Работает для воспроизведения и предзагрузки; собственные замены звука имеют приоритет над базой.
    </p>
    <div class="card-top" style="margin-top: 10px">
      <span class="active-src-desc" style="margin: 0">Показывать плашку «без цензуры» / «с цензурой» в плеере</span>
      <RadixSwitch
        checked={behavior.censorBadge}
        ariaLabel="Метка цензуры"
        onCheckedChange={(v) => updateBehavior({ censorBadge: v })}
      />
    </div>
  </div>

  <!-- ИИ-музыка (Slopless) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Bot size={16} />
        <span class="net-title">ИИ-музыка (Slopless)</span>
      </div>
      <RadixSwitch
        checked={behavior.aiLabels}
        ariaLabel="Метки ИИ-музыки"
        onCheckedChange={(v) => updateBehavior({ aiLabels: v })}
      />
    </div>
    <p class="active-src-desc">
      Помечает треки ИИ-артистов красной меткой AI в списках, плеере и на странице артиста (проверка через slopless.art, результаты кэшируются).
    </p>
    <div class="card-top" style="margin-top: 10px">
      <span class="active-src-desc" style="margin: 0">Автоматически дизлайкать и пропускать ИИ-треки</span>
      <RadixSwitch
        checked={behavior.aiAutoSkip}
        ariaLabel="Автоскип ИИ-треков"
        onCheckedChange={(v) => updateBehavior({ aiAutoSkip: v })}
      />
    </div>
  </div>

  <!-- Восстановление после перезапуска -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <History size={16} />
        <span class="net-title">Восстановление после перезапуска</span>
      </div>
    </div>
    <p class="active-src-desc">
      Сохраняет очередь, текущий трек и позицию воспроизведения — после перезапуска Flowly восстанавливает сессию один в один, как в момент закрытия.
    </p>
    <div class="card-top" style="margin-top: 10px">
      <span class="active-src-desc" style="margin: 0">Восстанавливать очередь и трек</span>
      <RadixSwitch
        checked={behavior.resumeSession}
        ariaLabel="Восстанавливать сессию"
        onCheckedChange={(v) => updateBehavior({ resumeSession: v })}
      />
    </div>
    <div class="card-top" style="margin-top: 10px">
      <span class="active-src-desc" style="margin: 0">Автозапуск восстановленного трека</span>
      <RadixSwitch
        checked={behavior.resumeAutoplay}
        ariaLabel="Автозапуск восстановленного трека"
        onCheckedChange={(v) => updateBehavior({ resumeAutoplay: v })}
      />
    </div>
  </div>

  <!-- Режим экономии ОЗУ -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Cpu size={16} />
        <span class="net-title">Режим экономии ОЗУ и ресурсов</span>
      </div>
      <RadixSwitch
        checked={ramSaverEnabled}
        ariaLabel="Режим экономии ОЗУ"
        onCheckedChange={(v) => onRamSaverChange(v)}
      />
    </div>
    <p class="active-src-desc">
      Отключает предзагрузку второго трека в память, немедленно очищает буфер неактивной аудио-деки, выгружает скрытые вкладки (библиотека и поиск монтируются только при открытии) и убирает фоновые анимации и погодные эффекты.
    </p>
  </div>

  <!-- OTA Обновления -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Download size={16} />
        <span class="net-title">Обновления Flowly (OTA)</span>
      </div>
      <div class="card-actions">
        {#if updateStatus === 'available'}
          <button type="button" class="btn-accent" onclick={installOtaUpdate}>
            <Download size={12} />
            <span>Установить v{updateVersion} и перезапустить</span>
          </button>
        {:else}
          <button
            type="button"
            class="btn-sm"
            disabled={updateStatus === 'checking' || updateStatus === 'installing'}
            onclick={checkForOtaUpdate}
          >
            <RefreshCw size={12} class={updateStatus === 'checking' ? 'spin' : ''} />
            <span>
              {updateStatus === 'checking'
                ? 'Проверка...'
                : updateStatus === 'installing'
                  ? 'Установка...'
                  : 'Проверить обновления'}
            </span>
          </button>
        {/if}
      </div>
    </div>
    <p class="active-src-desc">
      Автоматически загружает подписанные обновления из GitHub Releases (`whoisquickyyy/flowly`).
    </p>
    {#if updateStatus === 'latest'}
      <div class="feedback">У вас установлена последняя версия.</div>
    {:else if updateStatus === 'available'}
      <div class="feedback">Доступна новая версия v{updateVersion}{updateNotes ? `: ${updateNotes}` : ''}</div>
    {:else if updateStatus === 'error' && updateError}
      <div class="feedback err">{updateError}</div>
    {/if}
  </div>
  {/if}

  {#if settingsTab === 'integrations'}
  <!-- Детектор активности -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Shield size={16} />
        <span class="net-title">Детектор активности (Умные режимы)</span>
      </div>
      <button
        type="button"
        class="btn-sm"
        class:active-pill={activityConfig.enabled}
        onclick={() => onActivityConfigChange({ ...activityConfig, enabled: !activityConfig.enabled })}
      >
        {activityConfig.enabled ? 'Детектор: Включён' : 'Детектор: Выключен'}
      </button>
    </div>
    <p class="active-src-desc">
      Отслеживает активное окно (с задержкой 4 сек от случайных Alt-Tab): при кодинге включает
      плейлист и экономит GPU, в играх ставит Gaming EQ, а на YouTube/Twitch ставит паузу.
    </p>

    {#if activityConfig.enabled && currentActivityLabel}
      <div class="feedback">Сейчас активно: {currentActivityLabel}</div>
    {/if}

    <div class="act-rules">
      <div class="act-rule-row">
        <span class="act-lbl">Кодинг (VS Code, Cursor, JetBrains):</span>
        <RadixSelect
          value={activityConfig.codingPlaylistId}
          options={[
            { value: '', label: 'Плейлист: не менять' },
            ...playlists.map((pl) => ({ value: pl.id, label: pl.title })),
          ]}
          onValueChange={(v) => onActivityConfigChange({ ...activityConfig, codingPlaylistId: v })}
        />
        <RadixSelect
          value={activityConfig.codingEqPreset}
          options={[
            { value: '', label: 'EQ: не менять' },
            { value: 'Lo-Fi', label: 'EQ: Lo-Fi' },
            { value: 'Flat', label: 'EQ: Flat' },
            { value: 'Late Night', label: 'EQ: Late Night' },
          ]}
          onValueChange={(v) => onActivityConfigChange({ ...activityConfig, codingEqPreset: v })}
        />
        <button
          type="button"
          class="btn-sm"
          class:active-pill={activityConfig.codingEco}
          onclick={() => onActivityConfigChange({ ...activityConfig, codingEco: !activityConfig.codingEco })}
        >
          Eco GPU: {activityConfig.codingEco ? 'Вкл' : 'Выкл'}
        </button>
      </div>

      <div class="act-rule-row">
        <span class="act-lbl">Игры (Steam, Epic, Riot + свои):</span>
        <RadixSelect
          value={activityConfig.gamingEqPreset}
          options={[
            { value: '', label: 'EQ: не менять' },
            { value: 'Gaming', label: 'EQ: Gaming' },
            { value: 'Bass Boost', label: 'EQ: Bass Boost' },
            { value: 'Electronic', label: 'EQ: Electronic' },
          ]}
          onValueChange={(v) => onActivityConfigChange({ ...activityConfig, gamingEqPreset: v })}
        />
        <button
          type="button"
          class="btn-sm"
          class:active-pill={activityConfig.gamingEco}
          onclick={() => onActivityConfigChange({ ...activityConfig, gamingEco: !activityConfig.gamingEco })}
        >
          Eco GPU: {activityConfig.gamingEco ? 'Вкл' : 'Выкл'}
        </button>
      </div>

      <div class="act-rule-row">
        <span class="act-lbl">Свои процессы игр (через запятую):</span>
        <input
          class="act-input"
          type="text"
          value={activityConfig.customGames}
          placeholder="cs2, minecraft, gta5..."
          oninput={(e) =>
            onActivityConfigChange({ ...activityConfig, customGames: (e.target as HTMLInputElement).value })}
        />
      </div>

      <div class="act-rule-row">
        <span class="act-lbl">Видео (YouTube, Twitch, Кинопоиск):</span>
        <button
          type="button"
          class="btn-sm"
          class:active-pill={activityConfig.videoAutoPause}
          onclick={() =>
            onActivityConfigChange({ ...activityConfig, videoAutoPause: !activityConfig.videoAutoPause })}
        >
          Авто-пауза: {activityConfig.videoAutoPause ? 'Вкл' : 'Выкл'}
        </button>
        <button
          type="button"
          class="btn-sm"
          class:active-pill={activityConfig.videoAutoResume}
          onclick={() =>
            onActivityConfigChange({ ...activityConfig, videoAutoResume: !activityConfig.videoAutoResume })}
        >
          Авто-возобновление: {activityConfig.videoAutoResume ? 'Вкл' : 'Выкл'}
        </button>
      </div>
    </div>
  </div>
  {/if}

  {#if settingsTab === 'services'}
  <div class="services-list">
    {#each sources as src (src.source)}
      <div class="service-card">
        <div class="service-top">
          <div class="s-identity">
            <SourceBadge source={src.source} />
            {#if src.auth.connected}
              <span class="badge ok">
                <CheckCircle2 size={12} />
                <span>Подключен{src.auth.account_name ? `: ${src.auth.account_name}` : ''}</span>
              </span>
            {:else}
              <span class="badge off">
                <XCircle size={12} />
                <span>Не подключен</span>
              </span>
            {/if}
          </div>

          <div class="top-btns">
            <button
              class="btn-sm"
              disabled={busy[`test-${src.source}`]}
              onclick={() => testApi(src.source)}
            >
              <RefreshCw size={12} />
              <span>
                {src.is_reachable === true
                  ? `API OK (${src.latency_ms} мс)`
                  : src.is_reachable === false
                  ? 'API недоступен'
                  : 'Проверить API'}
              </span>
            </button>

            {#if src.auth.connected}
              <button class="btn-sm danger" onclick={() => handleDisconnect(src.source)}>
                <LogOut size={12} />
                <span>Отключить</span>
              </button>
            {/if}
          </div>
        </div>

        <!-- Авторизация -->
        <div class="auth-block">
          {#if src.source === 'yandex'}
            <div class="guide-box">
              <strong>Как подключить Яндекс Музыку:</strong>
              <ol>
                <li>Нажмите <b>«Открыть вход Яндекс»</b> — в браузере откроется страница авторизации.</li>
                <li>Войдите в свой аккаунт Яндекса и разрешите доступ.</li>
                <li>Когда страница перенаправит вас, скопируйте <b>всю ссылку из адресной строки</b> (или только <code>access_token</code>) и вставьте ниже.</li>
              </ol>
            </div>
            <div class="auth-row">
              <input
                type="password"
                bind:value={yandexToken}
                placeholder="Вставьте скопированную ссылку или OAuth-токен..."
              />
              <button
                class="btn-sm"
                onclick={() =>
                  api.openExternalUrl(
                    'https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d'
                  )}
              >
                <ExternalLink size={12} />
                <span>Открыть вход Яндекс</span>
              </button>
              <button class="btn-accent" disabled={busy.yandex} onclick={handleConnectYandex}>
                <KeyRound size={13} />
                <span>{busy.yandex ? 'Проверка...' : 'Подключить'}</span>
              </button>
            </div>
          {:else}
            <div class="guide-box">
              <strong>Вход через SoundCloud OAuth:</strong>
              <ol>
                <li>Нажмите <b>Войти через браузер</b> — страница авторизации откроется в системном браузере.</li>
                <li>Сессия и <code>sessionId</code> сохраняются на стороне Rust; в РФ при необходимости настройте прокси ниже.</li>
              </ol>
            </div>
            <div class="auth-row">
              {#if scOAuthPending}
                <button
                  class="btn-accent"
                  disabled={true}
                >
                  <KeyRound size={13} />
                  <span>Ожидаем вход в браузере...</span>
                </button>
                <button
                  class="btn-ghost"
                  onclick={handleCancelSoundCloudOAuth}
                >
                  <span>Отмена</span>
                </button>
              {:else}
                <button
                  class="btn-accent"
                  disabled={busy.soundcloud}
                  onclick={handleStartSoundCloudOAuth}
                >
                  <ExternalLink size={13} />
                  <span>Войти через браузер</span>
                </button>
                <button
                  class="btn-ghost"
                  onclick={() => (showScManual = !showScManual)}
                >
                  <span>{showScManual ? 'Скрыть ручной ввод' : 'Ввести токен вручную'}</span>
                </button>
              {/if}
            </div>
            {#if showScManual}
              <div class="auth-row" style="margin-top: 8px;">
                <input type="password" bind:value={scToken} placeholder="OAuth Token (опционально)" />
                <input type="text" bind:value={scClientId} placeholder="Client ID" />
                <button
                  class="btn-accent"
                  disabled={busy.soundcloud}
                  onclick={handleConnectSoundCloud}
                >
                  <KeyRound size={13} />
                  <span>Подключить</span>
                </button>
              </div>
            {/if}
          {/if}

          {#if feedback[src.source]}
            <div class="feedback">{feedback[src.source]}</div>
          {/if}
          {#if src.last_error}
            <div class="feedback err">{src.last_error}</div>
          {/if}
        </div>

        <!-- Provider Capability System -->
        <div class="caps-row">
          <span class="cap" class:yes={src.auth.capabilities.can_search}>Поиск</span>
          <span class="cap" class:yes={src.auth.capabilities.can_stream_in_app}>Стриминг в плеере</span>
          <span class="cap" class:yes={src.auth.capabilities.can_remote_control}>Remote Control</span>
          <span class="cap" class:yes={src.auth.capabilities.can_read_library}>Библиотека</span>
          <span class="cap" class:yes={src.auth.capabilities.can_read_playlists}>Плейлисты</span>
        </div>
      </div>
    {/each}
  </div>
  {/if}

  {#if settingsTab === 'network'}
  {@const scSource = sources.find((s) => s.source === 'soundcloud')}
  {@const scDraft = proxyDrafts['soundcloud'] ?? scSource?.proxy ?? { mode: 'direct', host: '127.0.0.1', port: 1080 }}
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Shield size={16} />
        <span class="net-title">Прокси для SoundCloud</span>
      </div>
    </div>
    <p class="active-src-desc">
      Раздельное туннелирование (Split-Tunneling): прокси применяется только для SoundCloud, Яндекс Музыка всегда работает напрямую.
    </p>
    <div class="proxy-row">
      <span class="row-lbl">
        <Shield size={13} />
        <span>Режим:</span>
      </span>
      <div class="mode-pills">
        <button class:active={scDraft.mode === 'direct'} onclick={() => setProxyMode('soundcloud', 'direct')}>Direct</button>
        <button class:active={scDraft.mode === 'socks5'} onclick={() => setProxyMode('soundcloud', 'socks5')}>SOCKS5</button>
        <button class:active={scDraft.mode === 'http'} onclick={() => setProxyMode('soundcloud', 'http')}>HTTP</button>
      </div>
      {#if scDraft.mode !== 'direct'}
        <input class="p-host" type="text" bind:value={scDraft.host} placeholder="127.0.0.1" />
        <input class="p-port" type="number" bind:value={scDraft.port} placeholder="1080" />
      {/if}
      <button class="btn-sm" onclick={() => saveProxy('soundcloud')}>Применить прокси</button>
    </div>
    {#if feedback.soundcloud}
      <div class="feedback">{feedback.soundcloud}</div>
    {/if}
  </div>

  <!-- Настройки DoH и Spicy Lyrics -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Globe size={16} />
        <span class="net-title">DNS-over-HTTPS (DoH)</span>
      </div>
      <div class="card-actions">
        <button
          type="button"
          class="btn-sm"
          disabled={checkingAllDoh}
          onclick={checkAllDohServers}
        >
          <RefreshCw size={12} class={checkingAllDoh ? 'spin' : ''} />
          <span>{checkingAllDoh ? 'Проверка...' : 'Проверить все'}</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          class:active-pill={netLyrics.doh_enabled}
          onclick={() => saveNetLyrics({ doh_enabled: !netLyrics.doh_enabled })}
        >
          {netLyrics.doh_enabled ? 'DoH: Включён' : 'DoH: Выключен'}
        </button>
      </div>
    </div>

    <div class="doh-group-lbl">Без подмены (только шифрование)</div>
    <div class="doh-grid">
      {#each dohPlainServers as srv (srv.id)}
        {@const lat = dohLatencies[srv.id]}
        <button
          type="button"
          class="doh-card"
          class:selected={netLyrics.doh_enabled && netLyrics.doh_provider === srv.id}
          onclick={() => saveNetLyrics({ doh_provider: srv.id, doh_enabled: true })}
        >
          <div class="doh-card-top">
            <span class="doh-name">{srv.name}</span>
            {#if lat?.ms !== undefined}
              <span class="doh-ms">{lat.ms} мс</span>
            {:else if lat?.err}
              <span class="doh-err">таймаут</span>
            {/if}
          </div>
          <span class="doh-url">{srv.url}</span>
        </button>
      {/each}
    </div>

    <div class="doh-group-lbl">С обходом геоблокировок</div>
    <div class="doh-grid">
      {#each dohGeoServers as srv (srv.id)}
        {@const lat = dohLatencies[srv.id]}
        <button
          type="button"
          class="doh-card"
          class:selected={netLyrics.doh_enabled && netLyrics.doh_provider === srv.id}
          onclick={() => saveNetLyrics({ doh_provider: srv.id, doh_enabled: true })}
        >
          <div class="doh-card-top">
            <span class="doh-name">{srv.name}</span>
            {#if lat?.ms !== undefined}
              <span class="doh-ms">{lat.ms} мс</span>
            {:else if lat?.err}
              <span class="doh-err">таймаут</span>
            {/if}
          </div>
          <span class="doh-url">{srv.url}</span>
        </button>
      {/each}
    </div>

    <div class="auth-box">
      {#if netLyricsFeedback}
        <div class="feedback">{netLyricsFeedback}</div>
      {/if}
    </div>
  </div>
  {/if}

  {#if settingsTab === 'integrations'}
  <!-- Discord Rich Presence -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Sparkles size={16} />
        <span class="net-title">Discord Rich Presence (RPC)</span>
      </div>
      <RadixSwitch
        checked={netLyrics.discord_rpc_enabled}
        ariaLabel="Discord Rich Presence"
        onCheckedChange={(v) => saveNetLyrics({ discord_rpc_enabled: v })}
      />
    </div>

    <p class="active-src-desc">
      Работает из коробки и показывает в профиле Discord текущий трек, исполнителя, обложку и таймер прослушивания. При желании можно указать свой Application ID.
    </p>

    <div class="auth-box">
      <div class="auth-row">
        <input
          type="text"
          bind:value={netLyrics.discord_client_id}
          placeholder="Свой Application ID (опционально, по умолчанию встроенный Flowly)"
        />
        <button class="btn-accent" disabled={busy.netLyrics} onclick={() => saveNetLyrics()}>
          <KeyRound size={13} />
          <span>Сохранить</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          onclick={() => api.openExternalUrl('https://discord.com/developers/applications')}
        >
          <ExternalLink size={12} />
          <span>Создать App</span>
        </button>
      </div>
    </div>
  </div>
  {/if}

  {#if settingsTab === 'appearance'}
  <div class="themes-section">
    <div class="service-card">
      <div class="card-top">
        <div class="card-title">
          <Sparkles size={16} />
          <span class="net-title">Акцентный цвет по обложке трека</span>
        </div>
        <RadixSwitch
          checked={behavior.adaptiveCoverAccent}
          onCheckedChange={(v) => updateBehavior({ adaptiveCoverAccent: v })}
        />
      </div>
      <p class="active-src-desc">
        Автоматически подстраивает акцентный цвет кнопок, прогресс-бара и индикаторов под обложку играющего трека.
      </p>
    </div>

    <div class="service-card">
      <div class="card-top">
        <div class="card-title">
          <ImageIcon size={16} />
          <span class="net-title">Свой фон приложения</span>
        </div>
        {#if customBgUrl}
          <button type="button" class="btn-sm btn-accent-soft" onclick={onUseCustomBgMode}>
            <span>Включить «Свой фон»</span>
          </button>
        {/if}
      </div>
      <p class="active-src-desc">
        Загрузите картинку или GIF (PNG, JPG, WEBP, GIF) — предпросмотр справа и слева сразу покажет читаемость интерфейса.
      </p>

      <div class="custom-bg-studio">
        <!-- Левая колонка: живое 16:9 превью + Drag & Drop -->
        <div class="custom-bg-preview-col">
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="custom-bg-live-preview"
            class:dragover={customBgDragOver}
            class:has-image={Boolean(customBgUrl)}
            ondragover={(e) => {
              e.preventDefault();
              customBgDragOver = true;
            }}
            ondragleave={() => (customBgDragOver = false)}
            ondrop={handleCustomBgDrop}
          >
            {#if customBgUrl}
              <img
                class="cb-preview-img"
                class:motion={customBgConfig.motion}
                src={customBgUrl}
                alt="Превью своего фона"
                style="filter: blur({Math.round(customBgConfig.blurPx * 0.45)}px) saturate(1.1);"
              />
            {:else}
              <div
                class="cb-preview-fallback"
                class:motion={customBgConfig.motion}
                style="filter: blur({Math.round(customBgConfig.blurPx * 0.45)}px);"
              ></div>
            {/if}

            <div
              class="cb-preview-scrim"
              style="background: rgba(8, 10, 14, {customBgConfig.dimPct / 100});"
            ></div>

            <div class="cb-mini-ui">
              <div class="cb-mini-sidebar">
                <div class="cb-mini-dot"></div>
                <div class="cb-mini-pill active"></div>
                <div class="cb-mini-pill"></div>
                <div class="cb-mini-pill short"></div>
              </div>
              <div class="cb-mini-main">
                <div class="cb-mini-badge">
                  {#if customBgUrl}
                    Превью фона
                  {:else}
                    Перетащите файл сюда
                  {/if}
                </div>
                <div class="cb-mini-player">
                  <div class="cb-mini-cover"></div>
                  <div class="cb-mini-meta">
                    <div class="cb-mini-line title"></div>
                    <div class="cb-mini-line sub"></div>
                    <div class="cb-mini-bar">
                      <div class="cb-mini-bar-fill"></div>
                    </div>
                  </div>
                  <div class="cb-mini-play">
                    <Play size={10} fill="currentColor" />
                  </div>
                </div>
              </div>
            </div>

            {#if customBgDragOver}
              <div class="cb-drop-overlay">
                <Upload size={20} />
                <span>Отпустите, чтобы применить фон</span>
              </div>
            {/if}
          </div>

          <div class="custom-bg-actions">
            <button
              type="button"
              class="btn-sm btn-accent-soft"
              disabled={customBgBusy}
              onclick={async () => {
                customBgBusy = true;
                try {
                  await onPickCustomBg();
                } finally {
                  customBgBusy = false;
                }
              }}
            >
              <Upload size={13} />
              <span>{customBgUrl ? 'Заменить файл' : 'Выбрать картинку / GIF'}</span>
            </button>
            {#if customBgUrl}
              <button
                type="button"
                class="btn-sm btn-danger-ghost"
                onclick={() => void onClearCustomBg()}
              >
                <Trash2 size={13} />
                <span>Удалить</span>
              </button>
            {/if}
          </div>
        </div>

        <!-- Правая колонка: слайдеры Radix + переключатели -->
        <div class="custom-bg-controls-col">
          <div class="cb-slider-block">
            <div class="cb-slider-head">
              <span class="cb-control-title">Затемнение</span>
              <span class="cb-value-pill">{customBgConfig.dimPct}%</span>
            </div>
            <RadixSlider
              value={customBgConfig.dimPct}
              min={15}
              max={90}
              step={1}
              ariaLabel="Затемнение своего фона"
              onValueChange={(v) =>
                onCustomBgConfigChange({
                  ...customBgConfig,
                  dimPct: v,
                })}
            />
          </div>

          <div class="cb-slider-block">
            <div class="cb-slider-head">
              <span class="cb-control-title">Размытие</span>
              <span class="cb-value-pill">{customBgConfig.blurPx} px</span>
            </div>
            <RadixSlider
              value={customBgConfig.blurPx}
              min={0}
              max={24}
              step={1}
              ariaLabel="Размытие своего фона"
              onValueChange={(v) =>
                onCustomBgConfigChange({
                  ...customBgConfig,
                  blurPx: v,
                })}
            />
          </div>

          <div class="cb-toggles-list">
            <div class="cb-toggle-row">
              <div class="cb-toggle-text">
                <span class="cb-control-title">Только на экране плеера</span>
                <span class="cb-control-sub">Скрывать фон в списках и настройках</span>
              </div>
              <RadixSwitch
                checked={customBgConfig.detailsOnly}
                onCheckedChange={(v) => onCustomBgConfigChange({ ...customBgConfig, detailsOnly: v })}
              />
            </div>

            <div class="cb-toggle-row">
              <div class="cb-toggle-text">
                <span class="cb-control-title">Живые обои</span>
                <span class="cb-control-sub">Плавное дыхание и лёгкий зум</span>
              </div>
              <RadixSwitch
                checked={customBgConfig.motion}
                onCheckedChange={(v) => onCustomBgConfigChange({ ...customBgConfig, motion: v })}
              />
            </div>

            <div class="cb-toggle-row">
              <div class="cb-toggle-text">
                <span class="cb-control-title">Акцент интерфейса под фон</span>
                <span class="cb-control-sub">Подбирать цвет кнопок из картинки</span>
              </div>
              <RadixSwitch
                checked={customBgConfig.accentFromBg}
                onCheckedChange={(v) => onCustomBgConfigChange({ ...customBgConfig, accentFromBg: v })}
              />
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="service-card">
      <div class="card-top">
        <div class="card-title">
          <Palette size={16} />
          <span class="net-title">Темы оформления</span>
        </div>
        <span class="theme-count-badge">{cssThemeStore.length} тем</span>
      </div>
      <p class="active-src-desc">
        Выберите готовую тему с предпросмотром или загрузите её в редактор ниже для тонкой настройки под себя.
      </p>

      <div class="theme-store-grid">
        {#each cssThemeStore as theme (theme.id)}
          {@const active = activeCssThemeId === theme.id}
          {@const bg = theme.swatches[0]}
          {@const surface = theme.swatches[1]}
          {@const accent = theme.swatches[2]}
          <div class="theme-card" class:active>
            <button
              type="button"
              class="theme-preview-btn"
              onclick={() => {
                cssDraft = theme.css;
                onApplyCssTheme(theme.id, theme.css);
              }}
              aria-label={`Применить тему ${theme.name}`}
            >
              <div
                class="theme-preview"
                style="--pv-bg: {bg}; --pv-surface: {surface}; --pv-accent: {accent};"
              >
                <div class="pv-sidebar">
                  <span class="pv-dot active"></span>
                  <span class="pv-dot"></span>
                  <span class="pv-dot"></span>
                </div>
                <div class="pv-main">
                  <div class="pv-topbar">
                    <span class="pv-pill"></span>
                    <span class="pv-badge"></span>
                  </div>
                  <div class="pv-wave">
                    <span style="height: 45%"></span>
                    <span style="height: 85%"></span>
                    <span style="height: 60%"></span>
                    <span style="height: 95%"></span>
                    <span style="height: 50%"></span>
                    <span style="height: 75%"></span>
                  </div>
                  <div class="pv-player">
                    <span class="pv-cover"></span>
                    <span class="pv-lines">
                      <i></i>
                      <i class="short"></i>
                    </span>
                    <span class="pv-play"></span>
                  </div>
                </div>
              </div>
            </button>

            <div class="theme-card-top">
              <div class="theme-info">
                <div class="theme-name">{theme.name}</div>
                <div class="theme-author">{theme.author}</div>
              </div>
              {#if active}
                <span class="theme-active-badge">Активна</span>
              {/if}
            </div>
            <div class="theme-desc">{theme.desc}</div>
            <div class="theme-actions">
              <button
                type="button"
                class={active ? 'btn-accent' : 'btn-sm'}
                onclick={() => {
                  cssDraft = theme.css;
                  onApplyCssTheme(theme.id, theme.css);
                }}
              >
                {active ? 'Применена' : 'Применить'}
              </button>
              <button
                type="button"
                class="btn-sm"
                onclick={() => {
                  cssDraft = theme.css;
                }}
              >
                В редактор
              </button>
            </div>
          </div>
        {/each}
      </div>
    </div>

    <!-- Динамическая тема по времени и погоде -->
    <div class="service-card">
      <div class="card-top">
        <div class="card-title">
          <KeyRound size={16} />
          <span class="net-title">Редактор своей CSS-темы</span>
        </div>
        <span class="css-len">{cssDraft.length} симв.</span>
      </div>
      <p class="active-src-desc">
        Пишите любой CSS поверх интерфейса. Основные переменные: <code>--accent</code>, <code>--bg-graphite</code>, <code>--bg-surface</code>, <code>--bg-elevated</code>.
      </p>

      <div class="css-snippets">
        <button type="button" class="btn-sm" onclick={() => insertCssSnippet('--accent: #00e5ff;')}>+ --accent</button>
        <button type="button" class="btn-sm" onclick={() => insertCssSnippet('--bg-graphite: #0a0f18;')}>+ --bg-graphite</button>
        <button type="button" class="btn-sm" onclick={() => insertCssSnippet('--bg-surface: #111827;')}>+ --bg-surface</button>
        <button type="button" class="btn-sm" onclick={() => insertCssSnippet('--radius-md: 16px;')}>+ --radius-md</button>
      </div>

      <textarea
        class="css-editor"
        bind:value={cssDraft}
        spellcheck={false}
        placeholder={`:root {\n  --accent: #a855f7;\n  --bg-graphite: #0c0914;\n  --bg-surface: #151024;\n}\n\n.artwork-img {\n  border-radius: 24px;\n}`}
      ></textarea>

      <div class="css-editor-actions">
        <button
          type="button"
          class="btn-accent"
          onclick={() => onApplyCssTheme('custom', cssDraft)}
        >
          Применить свой CSS
        </button>
        <button
          type="button"
          class="btn-sm"
          onclick={async () => {
            try {
              await navigator.clipboard.writeText(cssDraft);
              cssCopied = true;
              setTimeout(() => (cssCopied = false), 1600);
            } catch {}
          }}
        >
          {cssCopied ? 'Скопировано!' : 'Копировать CSS'}
        </button>
        <button
          type="button"
          class="btn-sm"
          onclick={() => {
            cssDraft = '';
            onApplyCssTheme('default', '');
          }}
        >
          Сбросить к стандартной
        </button>
      </div>
    </div>
  </div>
  {/if}

  {#if settingsTab === 'sound'}
  <!-- Устройство вывода звука -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Headphones size={16} />
        <span class="net-title">Устройство вывода звука</span>
      </div>
      <button type="button" class="btn-sm" onclick={() => refreshAudioOutputs(true)}>
        <RefreshCw size={12} />
        <span>Обновить список</span>
      </button>
    </div>
    <p class="active-src-desc">
      Выберите наушники, колонки или внешнюю звуковую карту, через которую будет воспроизводиться музыка.
    </p>
    <div class="auth-box">
      <RadixSelect
        value={selectedOutputId}
        options={audioOutputs}
        onValueChange={handleSelectAudioOutput}
      />
      {#if outputFeedback}
        <div class="feedback err">{outputFeedback}</div>
      {:else if audioOutputs.length <= 1}
        <div class="feedback">
          Если отображается только «По умолчанию» — нажмите «Обновить список» и разрешите доступ, чтобы WebView показал все ваши наушники и колонки.
        </div>
      {/if}
    </div>
  </div>

  <!-- Плавные переходы и кроссфейд (Web Audio) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Headphones size={16} />
        <span class="net-title">Плавные переходы и Automix</span>
      </div>
      <RadixSwitch
        checked={mix.enabled}
        ariaLabel="Кроссфейд и микс"
        onCheckedChange={(v) => onMixChange({ ...mix, enabled: v })}
      />
    </div>
    <p class="active-src-desc">
      Бесшовный кроссфейд между двумя деками (Equal Power, S-Curve, Linear) или умный Automix с подгонкой темпа и Rise-фильтром.
    </p>

    <div class="radio-grid">
      <div class="radio-group">
        <span class="rg-lbl">Режим перехода</span>
        <div class="mode-pills">
          <button type="button" class:active={mix.preset === 'auto'} onclick={() => onMixChange({ ...mix, preset: 'auto' })}>Auto</button>
          <button type="button" class:active={mix.preset === 'fade'} onclick={() => onMixChange({ ...mix, preset: 'fade' })}>Fade</button>
          <button type="button" class:active={mix.preset === 'rise'} onclick={() => onMixChange({ ...mix, preset: 'rise' })}>Rise</button>
        </div>
      </div>

      <div class="radio-group">
        <span class="rg-lbl">Кривая кроссфейда</span>
        <RadixSelect
          value={mix.curve}
          options={[
            { value: 'equal-power', label: 'Плавный (Equal Power)' },
            { value: 's-curve', label: 'Естественный (S-Curve)' },
            { value: 'linear', label: 'Резкий (Linear)' },
          ]}
          onValueChange={(v) => onMixChange({ ...mix, curve: v as 'equal-power' | 's-curve' | 'linear' })}
        />
      </div>

      <div class="radio-group">
        <span class="rg-lbl">Длительность кроссфейда: {mix.durationSec} сек</span>
        <RadixSlider
          value={mix.durationSec}
          min={1}
          max={12}
          step={1}
          ariaLabel="Длительность кроссфейда"
          onValueChange={(v) => onMixChange({ ...mix, durationSec: v })}
        />
      </div>
    </div>
  </div>

  <!-- Симуляция радио (Виртуальный ведущий) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Mic size={16} />
        <span class="net-title">Симуляция радио (Виртуальный ведущий)</span>
      </div>
      <div class="card-actions">
        {#if radio.engine === 'piper'}
          <button
            type="button"
            class="btn-sm"
            disabled={installingPiper}
            onclick={handleInstallPiper}
          >
            <Download size={12} />
            <span>{installingPiper ? 'Установка...' : 'Установить Piper'}</span>
          </button>
        {/if}
        <button type="button" class="btn-sm" onclick={onTestRadio}>
          Тест голоса
        </button>
        <button
          type="button"
          class="btn-sm"
          class:active-pill={radio.enabled}
          onclick={() => onRadioChange({ ...radio, enabled: !radio.enabled })}
        >
          {radio.enabled ? 'Ведущий: ВКЛ' : 'Ведущий: ВЫКЛ'}
        </button>
      </div>
    </div>

    <p class="active-src-desc">
      Объявляет треки и погоду в эфире, когда трек заканчивается сам (не срабатывает при ручном перелистывании).
    </p>

    <div class="radio-grid">
      <div class="radio-group">
        <span class="rg-lbl">Движок озвучки</span>
        <div class="mode-pills">
          <button type="button" class:active={radio.engine === 'edge'} onclick={() => onRadioChange({ ...radio, engine: 'edge' })}>Edge Neural</button>
          <button type="button" class:active={radio.engine === 'piper'} onclick={() => onRadioChange({ ...radio, engine: 'piper' })}>Piper (локально)</button>
          <button type="button" class:active={radio.engine === 'system'} onclick={() => onRadioChange({ ...radio, engine: 'system' })}>Системный</button>
        </div>
      </div>

      <div class="radio-group">
        <span class="rg-lbl">Голос</span>
        <div class="mode-pills">
          <button type="button" class:active={radio.voice === 'male'} onclick={() => onRadioChange({ ...radio, voice: 'male' })}>Дмитрий</button>
          <button type="button" class:active={radio.voice === 'female'} onclick={() => onRadioChange({ ...radio, voice: 'female' })}>Светлана</button>
        </div>
      </div>

      <div class="radio-group">
        <span class="rg-lbl">Частота выхода</span>
        <div class="mode-pills">
          <button type="button" class:active={radio.frequency === 2} onclick={() => onRadioChange({ ...radio, frequency: 2 })}>Раз в 2</button>
          <button type="button" class:active={radio.frequency === 3} onclick={() => onRadioChange({ ...radio, frequency: 3 })}>Раз в 3</button>
          <button type="button" class:active={radio.frequency === 5} onclick={() => onRadioChange({ ...radio, frequency: 5 })}>Раз в 5</button>
        </div>
      </div>

      <div class="radio-group">
        <span class="rg-lbl">Город (для погоды в эфире)</span>
        <input
          type="text"
          class="radio-city-input"
          value={radio.city}
          placeholder="Например: Москва"
          oninput={(e) => onRadioChange({ ...radio, city: (e.target as HTMLInputElement).value })}
        />
      </div>
    </div>
    {#if piperInstallMsg}
      <div class="feedback">{piperInstallMsg}</div>
    {/if}
    {#if radioStatus}
      <div class="feedback">{radioStatus}</div>
    {/if}
  </div>
  {/if}

  {#if settingsTab === 'account'}
  <AccountModal
    embedded={true}
    open={true}
    session={sbSession}
    profile={sbProfile}
    onClose={() => {}}
    {onAuthChange}
    {onSyncCloudSettings}
  />
  {/if}

  {#if settingsTab === 'about'}
  <div class="service-card about-settings-card">
    <div class="card-top">
      <div class="about-settings-brand">
        <FlowlyLogo size={38} />
        <div>
          <h3>Flowly</h3>
          <span class="about-settings-ver">Версия {__APP_VERSION__} · Desktop Music Client</span>
        </div>
      </div>
      <button type="button" class="btn-sm" onclick={onOpenWhatsNew}>
        <Sparkles size={12} />
        <span>Что нового</span>
      </button>
    </div>

    <p class="active-src-desc">
      Современный мультистриминговый музыкальный плеер, объединяющий Яндекс Музыку, SoundCloud и локальную библиотеку с «Моей волной», Jam-комнатами, 10-полосным эквалайзером и настраиваемыми сценами.
    </p>

    <div class="about-settings-creator">
      <div>
        <span class="about-settings-lbl">Создатель проекта</span>
        <strong>whoisquinckyyy</strong>
      </div>
      <button
        type="button"
        class="btn-accent"
        onclick={() => api.openExternalUrl('https://t.me/whoisquicky')}
      >
        <span>Telegram-канал</span>
        <ExternalLink size={13} />
      </button>
    </div>

    <div class="about-settings-legal">
      <div class="about-settings-legal-head">
        <Shield size={14} />
        <span>Правовая информация и отказ от ответственности</span>
      </div>
      <p>
        Flowly является независимым неофициальным клиентским интерфейсом (wrapper/player) и не связан с ООО «Яндекс» или SoundCloud Global Limited &amp; Co. KG.
      </p>
      <p>
        Приложение не размещает, не хранит на сторонних серверах и не распространяет защищённые авторским правом аудиофайлы. Воспроизведение осуществляется исключительно через авторизованные пользовательские сессии выбранных сервисов или из локальных файлов пользователя.
      </p>
      <p>
        Все товарные знаки, логотипы, обложки и музыкальные произведения принадлежат их законным правообладателям. Предоставляется «как есть» (AS IS) исключительно для личного некоммерческого использования.
      </p>
    </div>
  </div>
  {/if}
  </div>
</section>

<style>
  .hotkey-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 8px 16px;
  }

  .hotkey-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 4px 0;
  }

  .hotkey-lbl {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .custom-bg-studio {
    display: grid;
    grid-template-columns: minmax(250px, 1.05fr) minmax(260px, 1fr);
    gap: 20px;
    align-items: start;
    margin-top: 6px;
  }

  @media (max-width: 780px) {
    .custom-bg-studio {
      grid-template-columns: 1fr;
    }
  }

  .custom-bg-preview-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .custom-bg-live-preview {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: 12px;
    overflow: hidden;
    border: 1px dashed rgba(255, 255, 255, 0.18);
    background: #0b0d12;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06), 0 8px 24px rgba(0, 0, 0, 0.28);
    transition: border-color 0.18s ease, box-shadow 0.18s ease;
  }

  .custom-bg-live-preview.has-image {
    border-style: solid;
    border-color: rgba(255, 255, 255, 0.14);
  }

  .custom-bg-live-preview.dragover {
    border-style: dashed;
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 32%, transparent);
  }

  .cb-preview-img,
  .cb-preview-fallback {
    position: absolute;
    inset: -10px;
    width: calc(100% + 20px);
    height: calc(100% + 20px);
    object-fit: cover;
    transition: filter 0.15s ease;
  }

  .cb-preview-fallback {
    background:
      radial-gradient(circle at 22% 28%, color-mix(in srgb, var(--accent) 52%, transparent), transparent 58%),
      radial-gradient(circle at 78% 72%, rgba(99, 102, 241, 0.4), transparent 56%),
      linear-gradient(135deg, #12151f 0%, #090b10 100%);
  }

  .cb-preview-img.motion,
  .cb-preview-fallback.motion {
    animation: cb-preview-kenburns 12s ease-in-out infinite alternate;
  }

  @keyframes cb-preview-kenburns {
    0% {
      transform: scale(1) translate3d(0, 0, 0);
    }
    100% {
      transform: scale(1.07) translate3d(-1.5%, -1%, 0);
    }
  }

  .cb-preview-scrim {
    position: absolute;
    inset: 0;
    pointer-events: none;
    transition: background-color 0.12s ease;
  }

  .cb-mini-ui {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: 54px 1fr;
    gap: 10px;
    height: 100%;
    padding: 10px;
    pointer-events: none;
  }

  .cb-mini-sidebar {
    background: rgba(12, 14, 20, 0.54);
    backdrop-filter: blur(8px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 8px;
    padding: 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .cb-mini-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--accent);
    margin-bottom: 4px;
    opacity: 0.9;
  }

  .cb-mini-pill {
    height: 6px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.18);
  }

  .cb-mini-pill.active {
    background: color-mix(in srgb, var(--accent) 80%, #fff);
  }

  .cb-mini-pill.short {
    width: 70%;
  }

  .cb-mini-main {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    min-width: 0;
  }

  .cb-mini-badge {
    align-self: flex-end;
    font-size: 10px;
    font-weight: 600;
    color: rgba(255, 255, 255, 0.86);
    background: rgba(12, 14, 20, 0.56);
    border: 1px solid rgba(255, 255, 255, 0.12);
    padding: 3px 8px;
    border-radius: 999px;
    backdrop-filter: blur(6px);
  }

  .cb-mini-player {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 9px;
    border-radius: 9px;
    background: rgba(12, 14, 20, 0.62);
    backdrop-filter: blur(10px);
    border: 1px solid rgba(255, 255, 255, 0.1);
  }

  .cb-mini-cover {
    width: 26px;
    height: 26px;
    border-radius: 5px;
    flex-shrink: 0;
    background: linear-gradient(135deg, var(--accent), rgba(255, 255, 255, 0.25));
  }

  .cb-mini-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .cb-mini-line {
    height: 5px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.84);
  }

  .cb-mini-line.title {
    width: 62%;
  }

  .cb-mini-line.sub {
    width: 40%;
    height: 4px;
    background: rgba(255, 255, 255, 0.42);
  }

  .cb-mini-bar {
    height: 3px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.16);
    overflow: hidden;
    margin-top: 1px;
  }

  .cb-mini-bar-fill {
    width: 58%;
    height: 100%;
    border-radius: 99px;
    background: var(--accent);
  }

  .cb-mini-play {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--accent);
    color: #fff;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .cb-drop-overlay {
    position: absolute;
    inset: 0;
    z-index: 2;
    background: color-mix(in srgb, var(--accent) 22%, rgba(8, 10, 14, 0.78));
    backdrop-filter: blur(4px);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: #fff;
    font-size: 12px;
    font-weight: 600;
  }

  .custom-bg-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .btn-accent-soft {
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, 0.04));
    border-color: color-mix(in srgb, var(--accent) 42%, transparent);
    color: var(--text-primary);
  }

  .btn-accent-soft:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 24%, rgba(255, 255, 255, 0.06));
  }

  .btn-danger-ghost {
    color: #f87171;
    border-color: rgba(248, 113, 113, 0.28);
    background: rgba(248, 113, 113, 0.06);
  }

  .btn-danger-ghost:hover:not(:disabled) {
    background: rgba(248, 113, 113, 0.14);
  }

  .custom-bg-controls-col {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .cb-slider-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid rgba(255, 255, 255, 0.06);
  }

  .cb-slider-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .cb-control-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .cb-control-sub {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 1.3;
  }

  .cb-value-pill {
    font-size: 11.5px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    padding: 2px 8px;
    border-radius: 999px;
  }

  .cb-toggles-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .cb-toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.02);
    border: 1px solid rgba(255, 255, 255, 0.055);
  }

  .cb-toggle-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .settings-shell {
    padding: clamp(20px, 2.2vw, 32px) clamp(24px, 3vw, 44px);
    display: grid;
    grid-template-columns: clamp(220px, 18vw, 260px) minmax(0, clamp(760px, 58vw, 1020px));
    gap: clamp(22px, 2.2vw, 34px);
    align-items: start;
    justify-content: center;
  }

  .settings-sidebar {
    position: sticky;
    top: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .settings-search-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 11px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    transition: border-color 140ms ease, box-shadow 140ms ease;
  }

  .settings-search-box:focus-within {
    border-color: color-mix(in srgb, var(--accent) 48%, transparent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .settings-search-box input {
    width: 100%;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .search-clear-btn {
    border: none;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    width: 18px;
    height: 18px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    padding: 0;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .search-clear-btn:hover {
    background: rgba(255, 255, 255, 0.16);
    color: var(--text-primary);
  }

  .settings-nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .s-nav-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .s-nav-btn:hover {
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-primary);
  }

  .s-nav-btn.active {
    background: color-mix(in srgb, var(--accent) 14%, var(--bg-surface));
    border-color: color-mix(in srgb, var(--accent) 34%, transparent);
    color: var(--text-primary);
  }

  .s-nav-empty {
    padding: 10px 12px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .settings-sec-note {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding: 10px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-muted);
  }

  .settings-content {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .settings-content-head {
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .settings-content-head h2 {
    margin: 0;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .settings-content-sub {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .services-list {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .service-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-top-color: rgba(255, 255, 255, 0.11);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.22);
    border-radius: var(--radius-md);
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .service-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .s-identity {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 999px;
  }

  .badge.ok {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .badge.off {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-muted);
  }

  .top-btns {
    display: flex;
    gap: 8px;
  }

  .auth-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .btn-ghost {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s ease;
  }

  .btn-ghost:hover {
    background: rgba(255, 255, 255, 0.11);
  }

  .guide-box {
    padding: 10px 12px;
    border-radius: var(--radius-sm);
    background: var(--bg-graphite);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .guide-box strong {
    display: block;
    color: var(--text-primary);
    margin-bottom: 4px;
    font-weight: 600;
  }

  .guide-box ol {
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .guide-box code {
    font-family: ui-monospace, monospace;
    font-size: 11px;
    background: var(--bg-elevated);
    padding: 1px 5px;
    border-radius: 4px;
    color: var(--accent);
  }

  .auth-row {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .auth-row input {
    flex: 1;
    min-width: 200px;
    padding: 7px 11px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-primary);
    font-size: 12px;
  }

  .btn-accent {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: var(--radius-sm);
    border: none;
    background: var(--accent);
    color: #111215;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }

  .btn-sm {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 11px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12px;
    cursor: pointer;
  }

  .btn-sm:hover {
    background: var(--bg-hover);
  }

  .btn-sm.danger:hover {
    border-color: rgba(244, 63, 94, 0.5);
    color: #fb7185;
  }

  .proxy-row {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .row-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .mode-pills {
    display: flex;
    gap: 4px;
  }

  .mode-pills button {
    padding: 4px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .mode-pills button.active {
    background: var(--bg-elevated);
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .p-host,
  .p-port {
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-primary);
    font-size: 12px;
  }

  .p-host {
    width: 120px;
  }

  .p-port {
    width: 72px;
  }

  .caps-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .cap {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
  }

  .cap.yes {
    color: #34d399;
    background: rgba(16, 185, 129, 0.08);
    border-color: rgba(16, 185, 129, 0.25);
  }

  .feedback {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .feedback.err {
    color: #fb7185;
  }

  .card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .card-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .net-title {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .btn-sm.active-pill {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--text-primary);
  }

  .doh-group-lbl {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .doh-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }

  .doh-card {
    text-align: left;
    padding: 9px 11px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.025);
    display: flex;
    flex-direction: column;
    gap: 3px;
    cursor: pointer;
    transition: border-color 0.14s ease, background-color 0.14s ease, transform 0.12s ease;
  }

  .doh-card:hover {
    background: rgba(255, 255, 255, 0.05);
    border-color: var(--border-strong);
  }

  .doh-card.selected {
    border-color: var(--text-primary);
    background: rgba(255, 255, 255, 0.08);
    box-shadow: 0 0 18px rgba(255, 255, 255, 0.06);
  }

  .doh-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .doh-name {
    font-size: 12px;
    font-weight: 700;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .doh-url {
    font-size: 10px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .doh-ms {
    font-size: 10px;
    font-weight: 700;
    color: #34d399;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .doh-err {
    font-size: 10px;
    color: #fb7185;
    flex-shrink: 0;
  }

  .active-src-desc {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .act-rules {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .act-rule-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .act-lbl {
    font-size: 12px;
    color: var(--text-secondary);
    min-width: 220px;
  }

  .act-input {
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: rgba(10, 10, 14, 0.7);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .act-input {
    flex: 1;
    min-width: 180px;
  }

  .active-src-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .src-toggle-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.025);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.14s ease;
  }

  .src-toggle-pill.on {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  .src-state {
    font-size: 10px;
    font-weight: 700;
    opacity: 0.8;
  }

  .themes-section {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .theme-store-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 12px;
  }

  .theme-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border-radius: 14px;
    border: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.025);
    transition: border-color 0.16s ease, background 0.16s ease, transform 0.16s ease;
  }

  .theme-card:hover {
    border-color: rgba(255, 255, 255, 0.16);
    transform: translateY(-1px);
  }

  .theme-card.active {
    border-color: color-mix(in srgb, var(--accent) 65%, transparent);
    background: color-mix(in srgb, var(--accent) 11%, rgba(255, 255, 255, 0.02));
  }

  .theme-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .theme-active-badge,
  .theme-count-badge {
    font-size: 10px;
    font-weight: 700;
    padding: 3px 8px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent);
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
  }

  .theme-count-badge {
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    border-color: var(--border-subtle);
  }

  .theme-preview-btn {
    border: none;
    padding: 0;
    background: transparent;
    cursor: pointer;
    border-radius: 10px;
    overflow: hidden;
    display: block;
    width: 100%;
  }

  .theme-preview {
    height: 104px;
    width: 100%;
    border-radius: 10px;
    background: var(--pv-bg, #0b0b0e);
    border: 1px solid rgba(255, 255, 255, 0.1);
    display: grid;
    grid-template-columns: 24px 1fr;
    overflow: hidden;
    position: relative;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
  }

  .pv-sidebar {
    background: color-mix(in srgb, var(--pv-surface, #131318) 92%, #000);
    border-right: 1px solid rgba(255, 255, 255, 0.06);
    padding: 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: center;
  }

  .pv-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.14);
  }

  .pv-dot.active {
    background: var(--pv-accent, #ff3b5c);
    box-shadow: 0 0 8px var(--pv-accent, #ff3b5c);
  }

  .pv-main {
    padding: 8px 9px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 6px;
    background: radial-gradient(circle at 80% 15%, color-mix(in srgb, var(--pv-accent, #ff3b5c) 20%, transparent), transparent 60%);
  }

  .pv-topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .pv-pill {
    width: 56%;
    height: 8px;
    border-radius: 999px;
    background: var(--pv-surface, #1b1b22);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .pv-badge {
    width: 14px;
    height: 8px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--pv-accent, #ff3b5c) 45%, transparent);
  }

  .pv-wave {
    display: flex;
    align-items: flex-end;
    gap: 4px;
    height: 24px;
    padding: 0 2px;
  }

  .pv-wave span {
    flex: 1;
    border-radius: 999px;
    background: linear-gradient(180deg, var(--pv-accent, #ff3b5c), color-mix(in srgb, var(--pv-accent, #ff3b5c) 35%, transparent));
    opacity: 0.85;
  }

  .pv-player {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 7px;
    border-radius: 7px;
    background: var(--pv-surface, #131318);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .pv-cover {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: linear-gradient(135deg, var(--pv-accent, #ff3b5c), rgba(255, 255, 255, 0.18));
    flex-shrink: 0;
  }

  .pv-lines {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .pv-lines i {
    display: block;
    height: 3px;
    width: 72%;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.5);
  }

  .pv-lines i.short {
    width: 44%;
    background: rgba(255, 255, 255, 0.22);
  }

  .pv-play {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--pv-accent, #ff3b5c);
    flex-shrink: 0;
  }

  .about-settings-card {
    gap: 14px;
  }

  .about-settings-brand {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .about-settings-brand h3 {
    margin: 0;
    font-size: 20px;
    color: var(--text-primary);
  }

  .about-settings-ver {
    font-size: 12px;
    color: var(--text-muted);
  }

  .about-settings-creator {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 14px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid var(--border-subtle);
  }

  .about-settings-creator > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .about-settings-lbl {
    font-size: 11px;
    color: var(--text-muted);
  }

  .about-settings-creator strong {
    font-size: 14px;
    color: var(--text-primary);
  }

  .about-settings-legal {
    padding: 12px 14px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid rgba(255, 255, 255, 0.07);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .about-settings-legal-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .about-settings-legal p {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.48;
    color: var(--text-muted);
  }

  .theme-info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    flex: 1;
  }

  .theme-name {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .theme-author {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .theme-desc {
    font-size: 11.5px;
    line-height: 1.38;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .theme-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .css-len {
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .css-snippets {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .css-editor {
    width: 100%;
    min-height: 210px;
    resize: vertical;
    padding: 12px 14px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: rgba(8, 8, 12, 0.82);
    color: var(--text-primary);
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 12px;
    line-height: 1.5;
    outline: none;
  }

  .css-editor:focus {
    border-color: color-mix(in srgb, var(--accent) 60%, transparent);
  }

  .css-editor-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .radio-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px;
  }

  .radio-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .rg-lbl {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .radio-city-input {
    padding: 7px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: rgba(10, 10, 14, 0.7);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }
</style>
