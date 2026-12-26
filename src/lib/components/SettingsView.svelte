<script lang="ts">
  import { onMount } from 'svelte';
  import QRCode from 'qrcode';
  import { CheckCircle2, XCircle, RefreshCw, KeyRound, LogOut, ExternalLink, Shield, Globe, Sparkles, Download, Upload, Cpu, Search, Palette, Layers, Headphones, Info, User, Ban, Bot, History, X, Trash2, Play, Image as ImageIcon, MessageCircle, Heart, Crown, Bug, Copy, Check } from 'lucide-svelte';
  import SourceBadge from './SourceBadge.svelte';
  import { behavior, updateBehavior } from '../behavior.svelte';
  import FlowlyLogo from './FlowlyLogo.svelte';
  import AccountModal from './AccountModal.svelte';
  import RadixSelect from './ui/RadixSelect.svelte';
  import RadixSwitch from './ui/RadixSwitch.svelte';
  import RadixSlider from './ui/RadixSlider.svelte';
  import * as api from '../api';
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { audioEngine } from '../audioEngine';
  import {
    getAudioEngineBackend,
    getPreferredAudioEngineBackend,
    setPreferredAudioEngineBackend,
  } from '../audioBackend.svelte';
  import { fetchHallOfFame, type FlowlyProfile, type HallOfFameEntry, type SupabaseSession } from '../supabase';
  import { planAutoTransition } from '../transitionPlanner';
  import type {
    ActivityConfig,
    AudioEffectsConfig,
    AudioEngineBackend,
    AutoMixHybridDiagnostics,
    AutoMixPlannerMode,
    CustomBgConfig,
    HybridTransitionPlan,
    MixConfig,
    NativeAudioDiagnostics,
    NetworkLyricsSettings,
    Playlist,
    ProxyConfig,
    ProxyMode,
    SmartQueueDiagnostics,
    SourceKind,
    SourceStatus,
    Track,
    WaveSessionSummary,
  } from '../types';

  type SettingsTabId = 'general' | 'appearance' | 'sound' | 'account' | 'services' | 'advanced' | 'about';
  type LegacyInitialTab = SettingsTabId | 'network' | 'integrations';
  type AdvancedSubTab = 'network' | 'integrations' | 'data';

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
    ramSaverEnabled?: boolean;
    onRamSaverChange?: (next: boolean) => void;
    initialTab?: LegacyInitialTab;
    effects?: AudioEffectsConfig;
    onEffectsChange?: (next: AudioEffectsConfig) => Promise<void> | void;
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
    currentTrack?: Track | null;
    onPlayTrack?: (track: Track, queue?: Track[]) => void;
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
    ramSaverEnabled = false,
    onRamSaverChange = () => {},
    initialTab = 'services',
    effects = {
      eq_enabled: true,
      preset: 'Flat',
      bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      crossfade_sec: 4,
      normalize_volume: true,
      loudness_target_lufs: -14,
      bass_boost: 0,
      spatial_audio: false,
    },
    onEffectsChange = () => {},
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
    currentTrack = null,
    onPlayTrack = () => {},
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

  let waveSummary = $state<WaveSessionSummary | null>(null);
  let smartQueueDiag = $state<SmartQueueDiagnostics | null>(null);
  let diagOverview = $state<import('../types').DiagnosticsOverview | null>(null);
  const isDevBuild = Boolean((import.meta as unknown as { env?: { DEV?: boolean } }).env?.DEV);
  let automixIndicatorEnabled = $state<boolean>(
    typeof localStorage !== 'undefined'
      ? localStorage.getItem('flowly_automix_indicator') !== null
        ? localStorage.getItem('flowly_automix_indicator') === '1'
        : isDevBuild
      : isDevBuild
  );
  let debugHudEnabled = $state<boolean>(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_debug_hud_enabled') === '1'
  );
  function toggleDebugHud(next: boolean) {
    debugHudEnabled = next;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_debug_hud_enabled', next ? '1' : '0');
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:debug-hud-changed', { detail: next }));
    }
  }
  function toggleAutomixIndicator(next: boolean) {
    automixIndicatorEnabled = next;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_automix_indicator', next ? '1' : '0');
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:automix-indicator-changed', { detail: next }));
    }
  }
  let automixPlannerMode = $state<AutoMixPlannerMode>(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_automix_planner_mode') === 'hybrid'
      ? 'hybrid'
      : 'legacy'
  );
  const audioEngineBackend = $derived(getAudioEngineBackend());
  const preferredAudioBackend = $derived(getPreferredAudioEngineBackend());
  let nativeAudioDiag = $state<NativeAudioDiagnostics | null>(null);
  let hybridDiag = $state<AutoMixHybridDiagnostics | null>(
    typeof window !== 'undefined'
      ? ((window as unknown as Record<string, unknown>).__flowlyHybridDiag as AutoMixHybridDiagnostics | null) ?? null
      : null
  );
  let abBusy = $state(false);
  let abResult = $state<{
    pairLabel: string;
    legacySummary: string;
    hybridSummary: string;
    hybridPlan: HybridTransitionPlan;
  } | null>(null);
  let abError = $state('');
  let waveRecBusy = $state(false);
  let waveRecStatus = $state('');

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onDiag = (ev: Event) => {
      hybridDiag = (ev as CustomEvent<AutoMixHybridDiagnostics>).detail;
    };
    window.addEventListener('flowly:hybrid-diag-updated', onDiag);
    return () => window.removeEventListener('flowly:hybrid-diag-updated', onDiag);
  });

  let automixTimelineMode = $state<import('../types').AutoMixTimelineMode>(
    typeof localStorage !== 'undefined' &&
      (localStorage.getItem('flowly_automix_timeline_mode') === 'Classic' ||
        localStorage.getItem('flowly_automix_timeline_mode') === 'DjMix')
      ? (localStorage.getItem('flowly_automix_timeline_mode') as import('../types').AutoMixTimelineMode)
      : 'Intelligent'
  );

  function setAutomixTimelineMode(mode: import('../types').AutoMixTimelineMode) {
    automixTimelineMode = mode;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_automix_timeline_mode', mode);
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:automix-timeline-changed', { detail: mode }));
    }
  }

  function setAutomixPlannerMode(mode: AutoMixPlannerMode) {
    automixPlannerMode = mode;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_automix_planner_mode', mode);
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:automix-mode-changed', { detail: mode }));
    }
  }

  let hybridPrerenderEnabled = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('flowly_hybrid_prerender_enabled') === '1'
  );
  let prerenderStats = $state<api.HybridPrerenderStats | null>(null);
  let labBusy = $state(false);
  let labForceRecipe = $state('Auto');
  let labResult = $state<api.TransitionQualityLabResult | null>(null);
  let labError = $state('');
  let labAudioEl: HTMLAudioElement | null = null;

  async function runQualityLab(exportWav = false) {
    if (labBusy) return;
    labBusy = true;
    labError = '';
    try {
      const ps = await api.getPlayerState();
      const cur = ps.current_track;
      const idx = cur ? ps.queue.findIndex((t) => t.id === cur.id) : -1;
      const next = idx >= 0 && idx + 1 < ps.queue.length ? ps.queue[idx + 1] : null;
      if (!cur || !next) {
        labError = 'Нужны текущий и следующий трек в очереди.';
        return;
      }
      const res = await api.inspectTransitionQualityLab(
        cur,
        next,
        mix.durationSec || 6,
        ps.position_sec,
        automixTimelineMode,
        labForceRecipe,
        exportWav,
      );
      if (!res) {
        labError = 'Не удалось отрендерить переход (дождитесь кеша обоих треков).';
        return;
      }
      labResult = res;
      if (labAudioEl) {
        labAudioEl.src = convertFileSrc(res.wavPath);
        labAudioEl.currentTime = 0;
        void labAudioEl.play().catch(() => {});
      }
    } catch (e) {
      labError = String(e);
    } finally {
      labBusy = false;
    }
  }

  function replayQualityLab() {
    if (!labResult || !labAudioEl) return;
    labAudioEl.currentTime = 0;
    void labAudioEl.play().catch(() => {});
  }

  function toggleHybridPrerender() {
    hybridPrerenderEnabled = !hybridPrerenderEnabled;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_hybrid_prerender_enabled', hybridPrerenderEnabled ? '1' : '0');
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:hybrid-prerender-changed', { detail: hybridPrerenderEnabled }));
    }
    void api.getHybridPrerenderStats().then((s) => {
      if (s) prerenderStats = s;
    });
  }

  async function refreshNativeAudioDiag() {
    nativeAudioDiag = await api.getNativeAudioDiagnostics();
  }

  $effect(() => {
    if (!debugHudEnabled || audioEngineBackend !== 'native') {
      nativeAudioDiag = null;
      return;
    }
    void refreshNativeAudioDiag();
    const timer = setInterval(() => {
      void refreshNativeAudioDiag();
    }, 1000);
    return () => clearInterval(timer);
  });

  function setAudioEngineBackend(backend: AudioEngineBackend) {
    if (backend === getPreferredAudioEngineBackend() && backend === getAudioEngineBackend()) return;
    setPreferredAudioEngineBackend(backend);
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:audio-engine-backend-changed', { detail: backend }));
    }
  }

  async function runAutomixAbCompare() {
    if (abBusy) return;
    abBusy = true;
    abError = '';
    try {
      const ps = await api.getPlayerState();
      const cur = ps.current_track;
      const idx = cur ? ps.queue.findIndex((t) => t.id === cur.id) : -1;
      const next = idx >= 0 && idx + 1 < ps.queue.length ? ps.queue[idx + 1] : ps.queue[0] ?? null;
      if (!cur || !next || cur.id === next.id) {
        abError = 'Нужны минимум 2 трека в очереди (текущий и следующий)';
        return;
      }
      const baseXf = Math.max(1, Math.min(12, mix.durationSec));
      const leg = planAutoTransition(cur, next, baseXf);
      const hyb = await api.planHybridTransition(cur, next, baseXf, ps.position_sec);
      if (!hyb) {
        abError = 'Hybrid planner недоступен вне Tauri';
        return;
      }
      abResult = {
        pairLabel: `${cur.artist} — ${cur.title} → ${next.artist} — ${next.title}`,
        legacySummary: `${leg.preset}/${leg.curve}, ${leg.sec.toFixed(1)}с, cue=${leg.incomingCueSec.toFixed(1)}с, beatmatch=${leg.beatmatch} (${Math.round(leg.bpmOut)}→${Math.round(leg.bpmIn)})`,
        hybridSummary: `${hyb.strategy} (conf ${Math.round(hyb.confidence * 100)}%), ${hyb.durationSec.toFixed(1)}с, cue=${hyb.inStartSourceSec.toFixed(1)}с, stretch=${hyb.targetTempoRatio.toFixed(3)}, BPM=${hyb.fromBpm?.toFixed(1) ?? '—'}→${hyb.toBpm?.toFixed(1) ?? '—'}`,
        hybridPlan: hyb,
      };
    } catch (e) {
      abError = String(e);
    } finally {
      abBusy = false;
    }
  }

  async function refreshWaveRecorder() {
    waveSummary = await api.getWaveRecorderStatus();
    smartQueueDiag = await api.getSmartQueueDiagnostics();
    diagOverview = await api.getDiagnosticsOverview();
  }

  async function handleToggleWaveRecording() {
    if (waveRecBusy) return;
    waveRecBusy = true;
    waveRecStatus = '';
    try {
      const next = !(waveSummary?.recordingEnabled ?? false);
      waveSummary = await api.setWaveRecording(next);
    } finally {
      waveRecBusy = false;
    }
  }

  async function handleExportWaveReport(format: 'txt' | 'json') {
    if (waveRecBusy) return;
    waveRecBusy = true;
    waveRecStatus = '';
    try {
      const content = await api.exportWaveReport(format);
      if (!content) {
        waveRecStatus = 'Нет данных для экспорта';
        return;
      }
      const mime = format === 'json' ? 'application/json' : 'text/plain;charset=utf-8';
      const blob = new Blob([content], { type: mime });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      const dateStr = new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-');
      a.href = url;
      a.download = `flowly-wave-report-${dateStr}.${format}`;
      a.click();
      URL.revokeObjectURL(url);
      waveRecStatus = `Экспортировано (${format.toUpperCase()})`;
    } catch (e) {
      waveRecStatus = `Ошибка экспорта: ${String(e)}`;
    } finally {
      waveRecBusy = false;
    }
  }

  async function handleClearWaveRecorder() {
    if (waveRecBusy) return;
    waveRecBusy = true;
    waveRecStatus = '';
    try {
      waveSummary = await api.clearWaveRecorder();
      waveRecStatus = 'История очищена';
    } finally {
      waveRecBusy = false;
    }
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
    void refreshWaveRecorder();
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
  let betaUpdatesEnabled = $state(api.isBetaUpdatesEnabled(sbProfile?.is_beta));

  $effect(() => {
    betaUpdatesEnabled = api.isBetaUpdatesEnabled(sbProfile?.is_beta);
  });

  function toggleBetaUpdates(val: boolean) {
    betaUpdatesEnabled = val;
    api.setBetaUpdatesEnabled(val);
    updateStatus = 'idle';
    updateError = '';
  }

  async function checkForOtaUpdate() {
    if (updateStatus === 'checking' || updateStatus === 'installing') return;
    updateStatus = 'checking';
    updateError = '';
    try {
      const upd = await api.checkOtaUpdate(betaUpdatesEnabled);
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
      const { relaunch } = await import('@tauri-apps/plugin-process');
      const upd = await api.checkOtaUpdate(betaUpdatesEnabled);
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
        const installed = await api.installOtaUpdate(betaUpdatesEnabled);
        if (installed) {
          await relaunch();
        } else {
          updateStatus = 'latest';
        }
      } else {
        updateStatus = 'latest';
      }
    } catch (e) {
      updateError = String(e);
      updateStatus = 'error';
    }
  }

  let settingsTab = $state<SettingsTabId>('general');
  let advancedTab = $state<AdvancedSubTab>('network');
  $effect(() => {
    if (initialTab === 'network') {
      settingsTab = 'advanced';
      advancedTab = 'network';
    } else if (initialTab === 'integrations') {
      settingsTab = 'advanced';
      advancedTab = 'integrations';
    } else {
      settingsTab = initialTab;
    }
  });
  let settingsQuery = $state('');

  const settingsTabs: { id: SettingsTabId; label: string; keywords: string; rare?: boolean }[] = [
    { id: 'general', label: 'Общие', keywords: 'закрытие трей озу память автозапуск windows сессия восстановление горячие клавиши шорткаты' },
    { id: 'appearance', label: 'Оформление', keywords: 'тема css стиль цвета масштаб шрифт погода динамическая тема фон обложка макет' },
    { id: 'sound', label: 'Звук', keywords: 'flac качество ynison устройство вывод наушники нормализация lufs кроссфейд automix микс dj переход' },
    { id: 'account', label: 'Профиль', keywords: 'аккаунт профиль flowly друзья вход авторизация достижения' },
    { id: 'services', label: 'Подключения', keywords: 'яндекс токен сервисы площадки подключения музыка' },
    { id: 'advanced', label: 'Дополнительно', keywords: 'сеть doh dns диагностика discord rpc obs пульт телефон remote qr оверлей виджет стрим цензура fckcensordata ии slopless интеграции кэш лимит папка резервная копия бэкап json', rare: true },
    { id: 'about', label: 'О программе', keywords: 'о программе версия создатель telegram обновления ota помощь справка ошибки лог', rare: true },
  ];

  const filteredSettingsTabs = $derived.by(() => {
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return settingsTabs;
    return settingsTabs.filter(
      (t) => t.label.toLowerCase().includes(q) || t.keywords.includes(q),
    );
  });

  const SETTINGS_SEARCH_INDEX: { title: string; path: string; tab: SettingsTabId; sub?: AdvancedSubTab; kw: string }[] = [
    { title: 'Закрытие окна и трей', path: 'Общие', tab: 'general', kw: 'закрытие крестик трей сворачивать' },
    { title: 'Автозапуск с Windows', path: 'Общие', tab: 'general', kw: 'автозапуск windows старт система' },
    { title: 'Режим экономии ОЗУ', path: 'Общие', tab: 'general', kw: 'озу память ресурсы экономия' },
    { title: 'Восстановление сессии', path: 'Общие', tab: 'general', kw: 'перезапуск сессия очередь автозапуск' },
    { title: 'Горячие клавиши', path: 'Общие', tab: 'general', kw: 'горячие клавиши шорткаты бинды' },
    { title: 'Масштаб и шрифт интерфейса', path: 'Оформление', tab: 'appearance', kw: 'масштаб zoom размер шрифт inter manrope jetbrains' },
    { title: 'Акцентный цвет по обложке', path: 'Оформление', tab: 'appearance', kw: 'цвет акцент обложка адаптивный' },
    { title: 'Свой фон приложения', path: 'Оформление', tab: 'appearance', kw: 'фон обои картинка gif размытие' },
    { title: 'Макет и темы CSS', path: 'Оформление', tab: 'appearance', kw: 'макет студия кинозал тема css стиль' },
    { title: 'Качество звука и Ynison', path: 'Звук', tab: 'sound', kw: 'flac качество 320 192 ynison синхронизация' },
    { title: 'Устройство вывода звука', path: 'Звук', tab: 'sound', kw: 'устройство вывод наушники колонки звук' },
    { title: 'Нормализация (EBU R128)', path: 'Звук', tab: 'sound', kw: 'баланс громкость lufs нормализация' },
    { title: 'Кроссфейд и Automix', path: 'Звук', tab: 'sound', kw: 'кроссфейд automix микс переход' },
    { title: 'Профиль Flowly и друзья', path: 'Профиль', tab: 'account', kw: 'аккаунт профиль друзья вход авторизация' },
    { title: 'Подключение Яндекс Музыки', path: 'Подключения', tab: 'services', kw: 'яндекс вход токен площадки сервисы подключения' },
    { title: 'DNS-over-HTTPS и диагностика', path: 'Дополнительно · Сеть', tab: 'advanced', sub: 'network', kw: 'сеть doh dns диагностика пинг серверы' },
    { title: 'Discord Rich Presence', path: 'Дополнительно · Интеграции', tab: 'advanced', sub: 'integrations', kw: 'discord rpc статус профиль кнопка' },
    { title: 'OBS-виджет для стримов', path: 'Дополнительно · Интеграции', tab: 'advanced', sub: 'integrations', kw: 'obs оверлей виджет стрим браузер' },
    { title: 'Пульт с телефона (Web Remote)', path: 'Дополнительно · Интеграции', tab: 'advanced', sub: 'integrations', kw: 'пульт телефон remote qr wi-fi управление' },
    { title: 'Обход цензуры (FckCensorData)', path: 'Дополнительно · Интеграции', tab: 'advanced', sub: 'integrations', kw: 'цензура fckcensordata мат оригинал' },
    { title: 'ИИ-музыка (Slopless)', path: 'Дополнительно · Интеграции', tab: 'advanced', sub: 'integrations', kw: 'ии ai slopless автопропуск' },
    { title: 'Кэш и офлайн-лайки', path: 'Дополнительно · Данные', tab: 'advanced', sub: 'data', kw: 'кэш очистка лайки офлайн скачать предзагрузка наведение hover' },
    { title: 'Лимиты и папка кэша', path: 'Дополнительно · Данные', tab: 'advanced', sub: 'data', kw: 'лимит папка хранилище диск' },
    { title: 'Резервная копия JSON', path: 'Дополнительно · Данные', tab: 'advanced', sub: 'data', kw: 'бэкап экспорт импорт json плейлисты' },
    { title: 'Обновления и помощь', path: 'О программе', tab: 'about', kw: 'версия обновления ota логи справка telegram' },
    { title: 'Поддержать Flowly и VIP', path: 'О программе', tab: 'about', kw: 'поддержать донат бусти boosty donationalerts vip подписка' },
    { title: 'Зал славы и баг-репорт', path: 'О программе', tab: 'about', kw: 'зал славы тестеры благодарности баг репорт ошибка логи диагностика' },
  ];

  // TODO: вставьте свои прямые ссылки на Boosty и DonationAlerts
  const SUPPORT_LINKS = {
    boosty: 'https://boosty.to/',
    donationAlerts: 'https://www.donationalerts.com/',
    issues: 'https://github.com/whoisquickyyy/flowly/issues/new',
  };

  // Базовый список (на случай оффлайна); дополняется автоматически из Supabase
  const HALL_OF_FAME_FALLBACK: HallOfFameEntry[] = [
    { name: 'whoisquinckyyy', role: 'Создатель' },
    { name: 'karacurse', role: 'VIP · Тестер' },
    { name: 'igrokkostej', role: 'VIP · Тестер' },
    { name: '#признакиапатии', role: 'VIP · Тестер' },
  ];

  let hallOfFame = $state<HallOfFameEntry[]>(HALL_OF_FAME_FALLBACK);

  $effect(() => {
    if (settingsTab !== 'about') return;
    void fetchHallOfFame().then((remote) => {
      if (!remote.length) return;
      const byName = new Map<string, HallOfFameEntry>();
      for (const item of HALL_OF_FAME_FALLBACK) byName.set(item.name.toLowerCase(), item);
      for (const item of remote) byName.set(item.name.toLowerCase(), item);
      hallOfFame = Array.from(byName.values());
    });
  });

  const isSupporterVip = $derived(
    sbProfile?.role === 'vip' || sbProfile?.role === 'creator' || sbProfile?.role === 'admin',
  );

  let bugReportCopied = $state(false);

  async function copyBugReport() {
    const srcSummary = sources
      .map((s) => `${s.source}:${s.auth?.connected ? 'on' : 'off'}(${s.proxy?.mode ?? 'direct'})`)
      .join(', ');
    const report = [
      `Flowly v${__APP_VERSION__}`,
      `Platform: ${typeof navigator !== 'undefined' ? navigator.platform : 'unknown'}`,
      `Sources: ${srcSummary || 'none'}`,
      `Active: ${enabledSources.join(', ') || 'none'}`,
      `Role: ${sbProfile?.role ?? 'guest'}`,
      '',
      'Описание проблемы:',
      '1. Что делали:',
      '2. Что произошло:',
    ].join('\n');
    try {
      await navigator.clipboard.writeText(report);
      bugReportCopied = true;
      setTimeout(() => (bugReportCopied = false), 2000);
    } catch {
      // ignore clipboard errors
    }
  }

  const searchMatches = $derived.by(() => {
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return [];
    return SETTINGS_SEARCH_INDEX.filter(
      (item) => item.title.toLowerCase().includes(q) || item.kw.includes(q),
    );
  });

  function jumpToSetting(item: (typeof SETTINGS_SEARCH_INDEX)[number]) {
    settingsTab = item.tab;
    if (item.sub) advancedTab = item.sub;
    settingsQuery = '';
  }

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
  let scProfileInput = $state('');

  let busy = $state<Record<string, boolean>>({});
  let feedback = $state<Record<string, string>>({});
  let proxyDrafts = $state<Record<string, ProxyConfig>>({});

  let netLyrics = $state<NetworkLyricsSettings>({
    doh_enabled: true,
    doh_provider: 'cloudflare',
    discord_rpc_enabled: true,
    discord_client_id: '',
    discord_rpc_mode: 'track',
    discord_rpc_status: 'app',
    discord_rpc_hide_paused: true,
    discord_rpc_show_button: true,
    close_to_tray: false,
    dynamic_theme_enabled: false,
    weather_city: '',
  });
  let discordConnStatus = $state<'idle' | 'connected' | 'unavailable'>('idle');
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

  async function checkAllDohServers() {
    checkingAllDoh = true;
    const all = dohPlainServers;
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
      discordConnStatus = await api.getDiscordRpcStatus();
      obsPort = await api.getAudioProxyPort();
      webRemote = await api.getWebRemoteStatus();
      if (webRemote.enabled && webRemote.url) {
        webRemoteQr = await QRCode.toDataURL(webRemote.url, { width: 168, margin: 1 });
      }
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
      discordConnStatus = await api.getDiscordRpcStatus();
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

  let ymDeviceCode = $state<string | null>(null);
  let ymUserCode = $state<string | null>(null);
  let ymPollTimer: ReturnType<typeof setInterval> | null = null;
  let ymQuality = $state<number>(0);
  let ynisonBusy = $state(false);
  let ynisonStatus = $state('');

  let cacheStats = $state<api.CacheStats>({
    audioBytes: 0,
    audioFiles: 0,
    loudnessBytes: 0,
    limitMb: 1024,
    enabled: true,
  });
  const CACHE_LIMIT_STEPS = [0, 250, 500, 1024, 2048, 4096, 999999];
  const cacheStepIdx = $derived.by(() => {
    const idx = CACHE_LIMIT_STEPS.findIndex((v) => v >= cacheStats.limitMb);
    return idx >= 0 ? idx : CACHE_LIMIT_STEPS.length - 1;
  });

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function formatLimitMb(mb: number): string {
    if (mb === 0) return 'Выкл';
    if (mb >= 999999) return 'Без лимита';
    if (mb >= 1024) return `${(mb / 1024).toFixed(mb % 1024 === 0 ? 0 : 1)} GB`;
    return `${mb} MB`;
  }

  async function refreshCacheStats() {
    cacheStats = await api.getCacheStats();
  }

  async function handleClearAudioCache() {
    cacheStats = await api.clearAudioCache();
  }

  async function handleCacheLimitStep(step: number) {
    const mb = CACHE_LIMIT_STEPS[Math.max(0, Math.min(CACHE_LIMIT_STEPS.length - 1, step))];
    cacheStats = await api.setAudioCacheLimit(mb);
  }

  let autostartEnabled = $state(false);
  let cacheDirPath = $state('');
  let cacheDirHint = $state('');
  let netCheckItems = $state<api.NetCheckItem[]>([]);
  let netChecking = $state(false);
  let uiScale = $state<number>(
    typeof localStorage !== 'undefined' ? Number(localStorage.getItem('flowly_ui_scale') || '1') || 1 : 1,
  );
  const UI_FONTS = [
    { id: 'inter', label: 'Inter (по умолчанию)', css: "'Inter', 'Segoe UI', system-ui, sans-serif" },
    { id: 'manrope', label: 'Manrope', css: "'Manrope', 'Segoe UI', system-ui, sans-serif" },
    { id: 'ibm', label: 'IBM Plex Sans', css: "'IBM Plex Sans', 'Segoe UI', system-ui, sans-serif" },
    { id: 'roboto', label: 'Roboto', css: "'Roboto', 'Segoe UI', system-ui, sans-serif" },
    { id: 'segoe', label: 'Segoe UI (Системный)', css: "'Segoe UI', system-ui, sans-serif" },
    { id: 'mono', label: 'JetBrains Mono', css: "'JetBrains Mono', Consolas, monospace" },
  ];
  let uiFontCss = $state<string>(
    (typeof localStorage !== 'undefined' && localStorage.getItem('flowly_ui_font')) || UI_FONTS[0].css,
  );

  function applyUiScale(val: number) {
    uiScale = val;
    if (typeof localStorage !== 'undefined') localStorage.setItem('flowly_ui_scale', String(val));
    if (typeof document !== 'undefined') document.documentElement.style.zoom = String(val);
  }

  function applyUiFont(css: string) {
    uiFontCss = css;
    if (typeof localStorage !== 'undefined') localStorage.setItem('flowly_ui_font', css);
    if (typeof document !== 'undefined') document.documentElement.style.setProperty('--ui-font', css);
  }

  let webRemote = $state<api.WebRemoteStatus>({ enabled: false, url: '', pin: '' });
  let webRemoteQr = $state('');
  let webRemoteBusy = $state(false);
  let webRemoteCopied = $state(false);

  async function toggleWebRemote(next: boolean) {
    webRemoteBusy = true;
    try {
      webRemote = await api.setWebRemoteEnabled(next);
      if (webRemote.enabled && webRemote.url) {
        webRemoteQr = await QRCode.toDataURL(webRemote.url, { width: 168, margin: 1 });
      } else {
        webRemoteQr = '';
      }
    } catch {
      // ignore
    } finally {
      webRemoteBusy = false;
    }
  }

  async function copyWebRemoteUrl() {
    if (!webRemote.url) return;
    try {
      await navigator.clipboard.writeText(webRemote.url);
      webRemoteCopied = true;
      setTimeout(() => (webRemoteCopied = false), 1800);
    } catch {
      // ignore
    }
  }

  let obsPort = $state(0);
  let obsTheme = $state<'dark' | 'glass' | 'minimal'>(
    (typeof localStorage !== 'undefined' && (localStorage.getItem('flowly_obs_theme') as 'dark' | 'glass' | 'minimal')) || 'dark',
  );
  let obsCopied = $state(false);
  const obsOverlayUrl = $derived(obsPort > 0 ? `http://127.0.0.1:${obsPort}/obs?theme=${obsTheme}` : '');

  function setObsTheme(t: 'dark' | 'glass' | 'minimal') {
    obsTheme = t;
    if (typeof localStorage !== 'undefined') localStorage.setItem('flowly_obs_theme', t);
  }

  async function copyObsUrl() {
    if (!obsOverlayUrl) return;
    try {
      await navigator.clipboard.writeText(obsOverlayUrl);
      obsCopied = true;
      setTimeout(() => (obsCopied = false), 1800);
    } catch {
      // ignore
    }
  }

  let cachingLikes = $state(false);
  let cacheLikesMsg = $state('');

  async function handleCacheLikedTracks() {
    if (cachingLikes) return;
    cachingLikes = true;
    cacheLikesMsg = 'Скачиваем лайки в кэш...';
    try {
      const [added, total] = await api.cacheLikedTracks();
      await refreshCacheStats();
      cacheLikesMsg = added > 0
        ? `Закэшировано ${added} новых треков (всего лайков: ${total})`
        : `Все доступные лайки уже в кэше (${total})`;
    } catch (e) {
      cacheLikesMsg = String(e);
    } finally {
      cachingLikes = false;
    }
  }

  async function toggleAutostart(next: boolean) {
    try {
      autostartEnabled = await api.setAutostartEnabled(next);
    } catch {
      // ignore
    }
  }

  async function handlePickCacheDir() {
    const picked = await api.pickCacheDir();
    if (picked) {
      cacheDirPath = `${picked}\\track_cache`;
      cacheDirHint = 'Путь сохранён. Перезапустите Flowly, чтобы использовать новую папку.';
    }
  }

  async function handleResetCacheDir() {
    cacheDirPath = await api.resetCacheDir();
    cacheDirHint = 'Сброшено на папку по умолчанию. Перезапустите Flowly.';
  }

  async function handleRunNetCheck() {
    netChecking = true;
    try {
      netCheckItems = await api.runNetworkDiagnostics();
    } finally {
      netChecking = false;
    }
  }

  $effect(() => {
    void api.getYandexQuality().then((q) => {
      ymQuality = q;
    });
    void refreshCacheStats();
    void api.getAutostartEnabled().then((v) => {
      autostartEnabled = v;
    });
    void api.getCacheDir().then((d) => {
      cacheDirPath = d;
    });
    return () => {
      if (ymPollTimer) clearInterval(ymPollTimer);
    };
  });

  async function handleStartYandexDeviceAuth() {
    busy.yandex = true;
    feedback.yandex = '';
    if (ymPollTimer) {
      clearInterval(ymPollTimer);
      ymPollTimer = null;
    }
    try {
      const info = await api.startYandexDeviceAuth();
      ymDeviceCode = info.deviceCode;
      ymUserCode = info.userCode;
      void api.openExternalUrl(info.verificationUrl);
      ymPollTimer = setInterval(async () => {
        if (!ymDeviceCode) return;
        try {
          const res = await api.pollYandexDeviceAuth(ymDeviceCode);
          if (res.done && res.statuses) {
            if (ymPollTimer) clearInterval(ymPollTimer);
            ymPollTimer = null;
            ymDeviceCode = null;
            ymUserCode = null;
            onSourcesChanged(res.statuses);
            feedback.yandex = 'Аккаунт Яндекс Музыки подключён по коду!';
          }
        } catch (e) {
          if (ymPollTimer) clearInterval(ymPollTimer);
          ymPollTimer = null;
          ymDeviceCode = null;
          ymUserCode = null;
          feedback.yandex = String(e);
        }
      }, Math.max(2500, (info.interval || 5) * 1000));
    } catch (e) {
      feedback.yandex = String(e);
    } finally {
      busy.yandex = false;
    }
  }

  async function handleQualityChange(q: number) {
    ymQuality = q;
    try {
      ymQuality = await api.setYandexQuality(q);
    } catch {
      // ignore
    }
  }

  async function handleSyncYnison() {
    ynisonBusy = true;
    ynisonStatus = '';
    try {
      await api.syncFromYnison();
      ynisonStatus = 'Трек подхвачен с другого устройства!';
    } catch (e) {
      ynisonStatus = String(e);
    } finally {
      ynisonBusy = false;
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

    {#if searchMatches.length > 0}
      <div class="search-results-list" role="listbox" aria-label="Результаты поиска по настройкам">
        {#each searchMatches as item (item.title)}
          <button
            type="button"
            class="search-result-btn"
            onclick={() => jumpToSetting(item)}
          >
            <span class="sr-title">{item.title}</span>
            <span class="sr-path">{item.path}</span>
          </button>
        {/each}
      </div>
    {/if}

    <nav class="settings-nav">
      {#each filteredSettingsTabs as st, idx (st.id)}
        {#if st.rare && idx > 0 && !filteredSettingsTabs[idx - 1]?.rare}
          <div class="s-nav-gap" aria-hidden="true"></div>
        {/if}
        <button
          type="button"
          class="s-nav-btn"
          class:active={settingsTab === st.id}
          onclick={() => (settingsTab = st.id)}
        >
          {#if st.id === 'general'}
            <Globe size={15} />
          {:else if st.id === 'appearance'}
            <Sparkles size={15} />
          {:else if st.id === 'sound'}
            <Headphones size={15} />
          {:else if st.id === 'account'}
            <User size={15} />
          {:else if st.id === 'services'}
            <KeyRound size={15} />
          {:else if st.id === 'advanced'}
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
      <div class="settings-head-icon" aria-hidden="true">
        {#if settingsTab === 'general'}
          <Globe size={19} />
        {:else if settingsTab === 'appearance'}
          <Sparkles size={19} />
        {:else if settingsTab === 'sound'}
          <Headphones size={19} />
        {:else if settingsTab === 'account'}
          <User size={19} />
        {:else if settingsTab === 'services'}
          <KeyRound size={19} />
        {:else if settingsTab === 'advanced'}
          <Cpu size={19} />
        {:else}
          <Info size={19} />
        {/if}
      </div>
      <div>
        <h2>{settingsTabs.find((t) => t.id === settingsTab)?.label ?? 'Настройки'}</h2>
        <p class="settings-content-sub">
          {#if settingsTab === 'general'}
            Закрытие окна, автозапуск, горячие клавиши и экономия ОЗУ.
          {:else if settingsTab === 'appearance'}
            Масштаб, шрифт, темы оформления, фон окна и CSS.
          {:else if settingsTab === 'sound'}
            Качество звука (FLAC), Ynison, кроссфейд и озвучка треков.
          {:else if settingsTab === 'account'}
            Профиль Flowly, друзья, значки и закреплённые плейлисты.
          {:else if settingsTab === 'services'}
            Подключение Яндекс Музыки и активные источники.
          {:else if settingsTab === 'advanced'}
            Сеть (DoH), интеграции (Discord RPC, игры) и хранилище данных.
          {:else}
            Версия, обновления, диагностика и сведения о приложении.
          {/if}
        </p>
      </div>
    </div>

    {#if settingsTab === 'advanced'}
      <div class="adv-subtabs" role="tablist" aria-label="Дополнительные настройки">
        <button
          type="button"
          role="tab"
          aria-selected={advancedTab === 'network'}
          class="adv-subtab"
          class:active={advancedTab === 'network'}
          onclick={() => (advancedTab = 'network')}
        >
          <Globe size={14} />
          <span>Сеть</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={advancedTab === 'integrations'}
          class="adv-subtab"
          class:active={advancedTab === 'integrations'}
          onclick={() => (advancedTab = 'integrations')}
        >
          <Sparkles size={14} />
          <span>Интеграции</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={advancedTab === 'data'}
          class="adv-subtab"
          class:active={advancedTab === 'data'}
          onclick={() => (advancedTab = 'data')}
        >
          <History size={14} />
          <span>Данные</span>
        </button>
      </div>
    {/if}

  {#if settingsTab === 'services'}
  {#if sources.length > 1}
  <!-- Выбор активных источников музыки -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Sparkles size={16} />
        <span class="net-title">Активные источники музыки</span>
      </div>
      {#if sources.length > 1}
        <button
          type="button"
          class="btn-sm"
          class:active-pill={enabledSources.length === 2}
          onclick={() => onEnabledSourcesChange(['yandex', 'soundcloud'])}
        >
          Все сервисы
        </button>
      {/if}
    </div>
    <p class="active-src-desc">
      Выберите, какие площадки отображать в Волне, Библиотеке, Поиске и Плейлистах. Можно комбинировать или оставить только один сервис.
    </p>
    <div class="active-src-row">
      {#each sourceLabels.filter((sl) => sources.length === 0 || sources.some((s) => s.source === sl.id)) as sl (sl.id)}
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
  {/if}

  {#if settingsTab === 'general'}
  <!-- Поведение при закрытии окна и автозапуск -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Shield size={15} /></span>
        <div>
          <div class="net-title">Система и запуск</div>
          <div class="sc-sub-desc">Закрытие окна, автозапуск и режим работы</div>
        </div>
      </div>
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">При нажатии на крестик</div>
          <div class="sc-row-desc">Полностью завершать работу Flowly или сворачивать в трей</div>
        </div>
        <div class="sc-seg" role="radiogroup" aria-label="Поведение при закрытии окна">
          <button
            type="button"
            class="sc-seg-item"
            data-active={!netLyrics.close_to_tray ? 'true' : 'false'}
            onclick={() => saveNetLyrics({ close_to_tray: false })}
          >
            Закрывать
          </button>
          <button
            type="button"
            class="sc-seg-item"
            data-active={netLyrics.close_to_tray ? 'true' : 'false'}
            onclick={() => saveNetLyrics({ close_to_tray: true })}
          >
            В трей
          </button>
        </div>
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Запускать вместе с Windows</div>
          <div class="sc-row-desc">Автоматически запускать Flowly при входе в систему</div>
        </div>
        <RadixSwitch
          checked={autostartEnabled}
          ariaLabel="Запускать вместе с Windows"
          onCheckedChange={toggleAutostart}
        />
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Режим экономии ОЗУ и ресурсов</div>
          <div class="sc-row-desc">Отключает предзагрузку второго трека, выгружает скрытые вкладки и убирает фоновые анимации</div>
        </div>
        <RadixSwitch
          checked={ramSaverEnabled}
          ariaLabel="Режим экономии ОЗУ"
          onCheckedChange={(v) => onRamSaverChange(v)}
        />
      </div>
    </div>
  </div>

  <!-- Восстановление после перезапуска -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><History size={15} /></span>
        <div>
          <div class="net-title">Восстановление после перезапуска</div>
          <div class="sc-sub-desc">Сохраняет очередь, трек и позицию воспроизведения</div>
        </div>
      </div>
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Восстанавливать очередь и трек</div>
          <div class="sc-row-desc">Возвращает сессию в том виде, в каком она была при закрытии</div>
        </div>
        <RadixSwitch
          checked={behavior.resumeSession}
          ariaLabel="Восстанавливать сессию"
          onCheckedChange={(v) => updateBehavior({ resumeSession: v })}
        />
      </div>
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Автозапуск восстановленного трека</div>
          <div class="sc-row-desc">Сразу продолжить воспроизведение после открытия приложения</div>
        </div>
        <RadixSwitch
          checked={behavior.resumeAutoplay}
          ariaLabel="Автозапуск восстановленного трека"
          onCheckedChange={(v) => updateBehavior({ resumeAutoplay: v })}
        />
      </div>
    </div>
  </div>

  <!-- Горячие клавиши -->
  <div class="service-card sc-card" role="group" aria-label="Настройка горячих клавиш" onkeydown={handleHotkeyRecord}>
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Headphones size={15} /></span>
        <div>
          <div class="net-title">Горячие клавиши</div>
          <div class="sc-sub-desc">Нажмите на кнопку клавиши и выберите новое сочетание (Esc — отмена)</div>
        </div>
      </div>
      <div class="card-actions">
        {#if behavior.hotkeysEnabled}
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
        {/if}
        <RadixSwitch
          checked={behavior.hotkeysEnabled}
          ariaLabel="Включить горячие клавиши"
          onCheckedChange={(v) => {
            recordingHotkey = null;
            updateBehavior({ hotkeysEnabled: v });
          }}
        />
      </div>
    </div>
    {#if behavior.hotkeysEnabled}
      <div class="sc-card-body">
        {#each HOTKEY_ITEMS as item (item.key)}
          <div class="sc-row">
            <div class="sc-row-info">
              <div class="sc-row-title">{item.label}</div>
            </div>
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
    {/if}
  </div>
  <!-- Диагностика Моей волны (PC 5.2.1) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Bug size={16} />
        <span class="net-title">Запись диагностики Моей волны</span>
      </div>
      <div style="display: flex; gap: 6px; flex-wrap: wrap;">
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={handleToggleWaveRecording}
        >
          <span>{waveSummary?.recordingEnabled ? 'Остановить запись' : 'Начать запись Волны'}</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={() => handleExportWaveReport('txt')}
        >
          <Download size={12} />
          <span>TXT</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={() => handleExportWaveReport('json')}
        >
          <Download size={12} />
          <span>JSON</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={handleClearWaveRecorder}
        >
          <Trash2 size={12} />
          <span>Очистить</span>
        </button>
      </div>
    </div>
    <p class="active-src-desc">
      Локально записывает рекомендации Rotor и воспроизведение Волны (до 10 МБ, сохраняется между перезапусками).
      {#if waveRecStatus} · {waveRecStatus}{/if}
    </p>
    {#if waveSummary}
      <div class="cache-rows">
        <div class="cache-row">
          <div class="cache-row-left">
            <span class="cache-dot" style="background: {waveSummary.recordingEnabled ? '#34d399' : '#94a3b8'}"></span>
            <span>Статус: {waveSummary.recordingEnabled ? 'Запись активна' : 'Остановлена'}</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              Треков: {waveSummary.totalPlayed} · Уник.: {waveSummary.uniqueTracks} · Артистов: {waveSummary.uniqueArtists}
            </span>
          </div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left">
            <span>Повторы / между сессиями / ранее скипнутые</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              {waveSummary.repeatedTracksCount} / {waveSummary.crossSessionRepeatsCount} / {waveSummary.previouslySkippedReappearedCount}
            </span>
          </div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left">
            <span>Feedback (ok / err) · Батчи (ср. мс)</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              {waveSummary.feedbackAccepted} / {waveSummary.feedbackFailed} · {waveSummary.batchRefreshCount} ({waveSummary.avgBatchFetchMs} мс)
            </span>
          </div>
        </div>
        {#if waveSummary.topArtists.length > 0}
          <div class="cache-row">
            <div class="cache-row-left">
              <span>Топ артистов</span>
            </div>
            <div class="cache-row-right">
              <span class="cache-size">
                {waveSummary.topArtists.slice(0, 3).map((a) => `${a.artist} (${a.count})`).join(', ')}
              </span>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    {#if smartQueueDiag}
      <div class="cache-breakdown" style="margin-top: 10px;">
        <div class="cache-row">
          <div class="cache-row-left"><span>Smart Mix / Timeline ({smartQueueDiag.orderMode})</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.contextKey} · rev {smartQueueDiag.queueRevision}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Коллекция / Очередь / Покрытие</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.collectionSize} / {smartQueueDiag.queueSize} · {smartQueueDiag.musicIndexCoveragePct}% ({smartQueueDiag.analyzedTracksInQueue})</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Кандидаты · Время · Прогноз перехода</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.analyzedCandidateCount}/{smartQueueDiag.candidateCount} · {smartQueueDiag.planningTimeUs} µs · {smartQueueDiag.predictedStrategy ?? smartQueueDiag.fallbackReason ?? '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Выбор · Изменено поз. · BPM/Camelot</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.selectionReason} · Δ{smartQueueDiag.changedPositionsCount ?? 0} · {smartQueueDiag.bpmCompatScore?.toFixed(2) ?? '—'} / {smartQueueDiag.harmonicCompatScore?.toFixed(2) ?? '—'}</span></div>
        </div>
        {#if smartQueueDiag.noReorderReason}
          <div class="cache-row">
            <div class="cache-row-left"><span>Причина сохранения порядка</span></div>
            <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.noReorderReason}</span></div>
          </div>
        {/if}
        {#if smartQueueDiag.beforeTop10?.length}
          <div class="cache-row">
            <div class="cache-row-left"><span>До → После (топ-10)</span></div>
            <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.beforeTop10.slice(0, 4).join(', ')} → {(smartQueueDiag.afterTop10 ?? []).slice(0, 4).join(', ')}</span></div>
          </div>
        {/if}
      </div>
    {/if}

    <div class="cache-breakdown" style="margin-top: 10px;">
      <div class="cache-row">
        <div class="cache-row-left"><span>Индикатор AutoMix (плеер)</span></div>
        <div class="cache-row-right">
          <button
            type="button"
            class="btn-sm"
            style={automixIndicatorEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => toggleAutomixIndicator(!automixIndicatorEnabled)}
          >
            {automixIndicatorEnabled ? 'Вкл' : 'Выкл'}
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>Показывать Debug HUD</span></div>
        <div class="cache-row-right">
          <button
            type="button"
            class="btn-sm"
            style={debugHudEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => toggleDebugHud(!debugHudEnabled)}
          >
            {debugHudEnabled ? 'Вкл' : 'Выкл'}
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>Audio Engine (Experimental)</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={audioEngineBackend === 'webaudio' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAudioEngineBackend('webaudio')}
          >
            WebAudio
          </button>
          <button
            type="button"
            class="btn-sm"
            style={audioEngineBackend === 'native' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAudioEngineBackend('native')}
          >
            Native Rust
          </button>
        </div>
      </div>
      {#if debugHudEnabled && audioEngineBackend === 'native' && nativeAudioDiag}
        <div class="cache-row">
          <div class="cache-row-left"><span>Native Audio · State / Device</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.state} · {nativeAudioDiag.sampleRate || '—'} Hz · {nativeAudioDiag.deviceName ?? 'Default'}{nativeAudioDiag.deviceLost ? ' (lost)' : ''}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Buffer / Underruns / Source / RSS</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.bufferFillPct}% · underruns={nativeAudioDiag.underrunCount} · {nativeAudioDiag.sourceKind} · RSS={nativeAudioDiag.processRssMb} MB{nativeAudioDiag.lastError ? ` · err=${nativeAudioDiag.lastError}` : ''}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Native DSP (Executed) · BeatSync · Timing</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.executedRecipe ?? 'none'} ({nativeAudioDiag.executedFxStyle ?? '—'}) · loop={nativeAudioDiag.executedLoopMode ?? 'None'} · sync={(nativeAudioDiag.beatSyncRatio ?? 1).toFixed(3)} · err={(nativeAudioDiag.timingErrorMs ?? 0).toFixed(1)} ms</span></div>
        </div>
      {/if}
      <div class="cache-row">
        <div class="cache-row-left"><span>AutoMix Timeline Mode</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          {#each ['Classic', 'Intelligent', 'DjMix'] as const as tm}
            <button
              type="button"
              class="btn-sm"
              style={automixTimelineMode === tm ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
              onclick={() => setAutomixTimelineMode(tm)}
            >
              {tm === 'DjMix' ? 'DJ Mix' : tm}
            </button>
          {/each}
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>AutoMix Planner (PC 7)</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={automixPlannerMode === 'legacy' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAutomixPlannerMode('legacy')}
          >
            Legacy
          </button>
          <button
            type="button"
            class="btn-sm"
            style={automixPlannerMode === 'hybrid' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAutomixPlannerMode('hybrid')}
          >
            Hybrid
          </button>
          <button type="button" class="btn-sm" disabled={abBusy} onclick={runAutomixAbCompare}>
            <span>{abBusy ? '...' : 'A/B тест'}</span>
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left">
          <span>Hybrid Pre-render (Эксперимент)</span>
          {#if prerenderStats}
            <span class="cache-size" style="display:block;font-size:11px;opacity:0.75;">
              {prerenderStats.entryCount}/{prerenderStats.maxEntries} · {(prerenderStats.totalBytes / (1024 * 1024)).toFixed(1)}/{(prerenderStats.maxBytes / (1024 * 1024)).toFixed(0)} MB · hits={prerenderStats.hits}/{prerenderStats.misses}
            </span>
          {/if}
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={hybridPrerenderEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={toggleHybridPrerender}
          >
            {hybridPrerenderEnabled ? 'ВКЛ' : 'ВЫКЛ'}
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={() => void api.clearHybridPrerenderCache().then(() => api.getHybridPrerenderStats().then((s) => (prerenderStats = s)))}
          >
            Очистить
          </button>
        </div>
      </div>
      {#if debugHudEnabled && hybridDiag}
        <div class="cache-row">
          <div class="cache-row-left"><span>Requested / Executed · Status</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.requestedPlanner} → {hybridDiag.executedPlanner} · {hybridDiag.planStatus} ({hybridDiag.planningTimeUs ?? '—'} µs)</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Readiness A / B · Strategy · Conf</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.analysisReadinessA}/{hybridDiag.analysisReadinessB} · {hybridDiag.strategy} · {hybridDiag.confidence !== null ? `${Math.round(hybridDiag.confidence * 100)}%` : '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>BPM · Camelot · Stretch</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.fromBpm?.toFixed(1) ?? '—'}→{hybridDiag.toBpm?.toFixed(1) ?? '—'} · {hybridDiag.fromCamelot ?? '—'}→{hybridDiag.toCamelot ?? '—'} · {hybridDiag.tempoStretchRatio?.toFixed(3) ?? '1.000'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Старт (plan/act) · Error · Entry/Exit</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.plannedStartSec?.toFixed(2) ?? '—'}/{hybridDiag.actualStartSec?.toFixed(2) ?? '—'}s · {hybridDiag.timingErrorMs ?? '—'} ms · in={hybridDiag.inStartSec?.toFixed(1) ?? '—'}s out={hybridDiag.outStartSec?.toFixed(1) ?? '—'}s</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Preload · Done/Cancel · Fallback</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.preloadReady ? 'ready' : 'idle'} · {hybridDiag.completedTransitions}/{hybridDiag.cancelledTransitions} · {hybridDiag.fallbackReason ?? '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Calls/s · Replan · Analysis · Dedup</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.plannerCallsPerSec}/s ({hybridDiag.plannerCallsCount}) · {hybridDiag.replanCount} · {hybridDiag.analysisRequestsCount} · {hybridDiag.dedupHitsCount}{hybridDiag.lastCancelReason ? ` (${hybridDiag.lastCancelReason})` : ''}</span></div>
        </div>
        {#if hybridDiag.transitionHistory?.length}
          <div class="cache-row">
            <div class="cache-row-left"><span>Последние {hybridDiag.transitionHistory.length} переходов</span></div>
            <div class="cache-row-right"><span class="cache-size">{hybridDiag.transitionHistory.slice(0, 4).map((h) => `${h.strategy}(${h.executedPlanner})`).join(', ')}</span></div>
          </div>
        {/if}
      {/if}
      <div class="cache-row" style="margin-top:8px; flex-wrap:wrap; gap:8px;">
        <div class="cache-row-left">
          <span>Audio Quality Lab</span>
          <span class="setting-hint">Force Recipe, Preview/Replay, Export WAV, Loop &amp; LUFS</span>
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;">
          <select class="btn-sm" bind:value={labForceRecipe} aria-label="Force Recipe">
            <option value="Auto">Auto</option>
            <option value="SmoothFade">SmoothFade</option>
            <option value="HarmonicBlend">HarmonicBlend</option>
            <option value="PhraseBassSwap">PhraseBassSwap</option>
            <option value="VocalPocketLoop">VocalPocketLoop</option>
            <option value="DropSwap">DropSwap</option>
            <option value="EchoOutWash">EchoOutWash</option>
          </select>
          <button type="button" class="btn-sm" disabled={labBusy} onclick={() => void runQualityLab(false)}>
            {labBusy ? 'Рендер...' : 'Preview'}
          </button>
          <button type="button" class="btn-sm" disabled={!labResult} onclick={replayQualityLab}>
            Replay
          </button>
          <button type="button" class="btn-sm" disabled={labBusy} onclick={() => void runQualityLab(true)}>
            Export WAV
          </button>
        </div>
      </div>
      <audio bind:this={labAudioEl} style="display:none;"></audio>
      {#if labError}
        <div class="feedback err" style="margin-top:4px;">{labError}</div>
      {/if}
      {#if labResult}
        <div class="cache-row">
          <div class="cache-row-left"><span>Recipe · Conf · Reason</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.recipeName} ({labResult.fxStyle}) · {Math.round(labResult.confidence * 100)}% · {labResult.selectionReason}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Loop (start/end · len · repeats)</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.loopBeats > 0 ? `${labResult.loopStartSec.toFixed(2)}–${labResult.loopEndSec.toFixed(2)}s · ${labResult.loopBeats} beats · ×${labResult.repeatCount}` : 'None (no loop)'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Beatgrid · Vocal (out/in) · BPM Ratio</span></div>
          <div class="cache-row-right"><span class="cache-size">{Math.round(labResult.beatgridConfidence * 100)}% · {labResult.vocalActivityOut.toFixed(2)}/{labResult.vocalActivityIn.toFixed(2)} · {labResult.bpmRatio.toFixed(3)}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Peak · RMS · LUFS · Clip · StepΔ</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.peakDbfs.toFixed(2)} dBFS · {labResult.rmsDbfs.toFixed(2)} dBFS · {labResult.approxLufs.toFixed(1)} LUFS · clip={labResult.clippedSamples} · Δ={labResult.maxStepDelta.toFixed(4)}</span></div>
        </div>
        {#if labResult.exportedWavPath}
          <div class="cache-row">
            <div class="cache-row-left"><span>Exported WAV</span></div>
            <div class="cache-row-right"><span class="cache-size">{labResult.exportedWavPath}</span></div>
          </div>
        {/if}
        <svg viewBox="0 0 320 64" style="width:100%;height:64px;background:rgba(255,255,255,0.03);border-radius:8px;margin-top:4px;">
          {#each labResult.beatPositionsNorm as bx}
            <line x1={bx * 320} y1="0" x2={bx * 320} y2="64" stroke="rgba(255,255,255,0.12)" stroke-width="1" />
          {/each}
          {#each labResult.waveformBins as bin, idx}
            {@const bh = Math.max(2, bin * 54)}
            <rect x={idx * 5 + 1} y={(64 - bh) / 2} width="3" height={bh} rx="1" fill="rgba(255,255,255,0.38)" />
          {/each}
          {#if labResult.gainOutCurve.length > 1}
            <polyline
              fill="none"
              stroke="#ff6b81"
              stroke-width="1.5"
              points={labResult?.gainOutCurve.map((g, i) => `${(i / ((labResult?.gainOutCurve.length ?? 2) - 1)) * 320},${60 - g * 52}`).join(' ') ?? ''}
            />
            <polyline
              fill="none"
              stroke="#38bdf8"
              stroke-width="1.5"
              points={labResult?.gainInCurve.map((g, i) => `${(i / ((labResult?.gainInCurve.length ?? 2) - 1)) * 320},${60 - g * 52}`).join(' ') ?? ''}
            />
          {/if}
        </svg>
      {/if}
      {#if abError}
        <div class="feedback err" style="margin-top:6px;">{abError}</div>
      {/if}
      {#if abResult}
        <div class="cache-row">
          <div class="cache-row-left"><span>Пара A/B</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.pairLabel}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Legacy</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.legacySummary}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Hybrid (Core)</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.hybridSummary}</span></div>
        </div>
      {/if}
      <div class="cache-row" style="margin-top:8px;">
        <div class="cache-row-left">
          <span>Логи AutoMix / Queue (JSON, до 30 МБ)</span>
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;flex-wrap:wrap;">
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.setDiagnosticsEnabled(
                !(diagOverview?.automix.enabled ?? true),
                undefined,
              );
            }}
          >
            <span>AutoMix: {diagOverview?.automix.enabled ?? true ? 'ВКЛ' : 'ВЫКЛ'}</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.setDiagnosticsEnabled(
                undefined,
                !(diagOverview?.queue.enabled ?? true),
              );
            }}
          >
            <span>Queue: {diagOverview?.queue.enabled ?? true ? 'ВКЛ' : 'ВЫКЛ'}</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={() => void api.openDiagnosticsFolder()}
          >
            <span>Открыть папку логов</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.clearDiagnosticsLogs();
            }}
          >
            <span>Очистить логи</span>
          </button>
        </div>
      </div>
      {#if diagOverview}
        <div class="cache-row">
          <div class="cache-row-left"><span>AutoMix Recorder</span></div>
          <div class="cache-row-right"><span class="cache-size">Событий: {diagOverview.automix.totalEvents} · Переходы: {diagOverview.automix.completedTransitions}/{diagOverview.automix.cancelledTransitions} · Replans: {diagOverview.automix.replanCount} · Preload: {diagOverview.automix.preloadDoneCount}/{diagOverview.automix.preloadCancelCount} · AvgErr: {diagOverview.automix.avgTimingErrorMs ?? '—'} ms</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Queue Recorder</span></div>
          <div class="cache-row-right"><span class="cache-size">Треков: {diagOverview.queue.totalPlayed} (уник. {diagOverview.queue.uniqueTracks}) · Покрытие: {diagOverview.queue.musicIndexCoveragePct}% · Unexplored: {diagOverview.queue.unexploredRatioPct}% · Overlap: {diagOverview.queue.sessionOverlapWithPreviousPct}% · Compat: {diagOverview.queue.analyzedCompatibilityPct}% (ok={diagOverview.queue.analyzedCompatibleCount}/bad={diagOverview.queue.analyzedIncompatibleCount}/unk={diagOverview.queue.unknownCompatCount})</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Analysis V2 (req/pend/done/fail/hit)</span></div>
          <div class="cache-row-right"><span class="cache-size">{diagOverview.queue.analysisRequestedCount ?? 0} / {diagOverview.queue.analysisPendingCount ?? 0} / {diagOverview.queue.analysisCompletedCount ?? 0} / {diagOverview.queue.analysisFailedCount ?? 0} / {diagOverview.queue.analysisCacheHits ?? 0}{diagOverview.queue.analysisLastFailureReason ? ` · ${diagOverview.queue.analysisLastFailureReason}` : ''}</span></div>
        </div>
      {/if}
    </div>
  </div>
  {/if}

  {#if settingsTab === 'advanced' && advancedTab === 'integrations'}
  <!-- Обход цензуры (FckCensorData) -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Ban size={15} /></span>
        <div>
          <div class="net-title">Обход цензуры (FckCensorData)</div>
          <div class="sc-sub-desc">Автозамена цензурных треков Яндекса на версии без цензуры (обновление раз в сутки)</div>
        </div>
      </div>
      <RadixSwitch
        checked={behavior.censorBypass}
        ariaLabel="Обход цензуры"
        onCheckedChange={(v) => updateBehavior({ censorBypass: v })}
      />
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Метка в плеере</div>
          <div class="sc-row-desc">Показывать плашку «без цензуры» / «с цензурой»</div>
        </div>
        <RadixSwitch
          checked={behavior.censorBadge}
          ariaLabel="Метка цензуры"
          onCheckedChange={(v) => updateBehavior({ censorBadge: v })}
        />
      </div>
    </div>
  </div>

  <!-- ИИ-музыка (Slopless) -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Bot size={15} /></span>
        <div>
          <div class="net-title">ИИ-музыка (Slopless)</div>
          <div class="sc-sub-desc">Помечает ИИ-артистов красной меткой AI (slopless.art)</div>
        </div>
      </div>
      <RadixSwitch
        checked={behavior.aiLabels}
        ariaLabel="Метки ИИ-музыки"
        onCheckedChange={(v) => updateBehavior({ aiLabels: v })}
      />
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Автопропуск ИИ-треков</div>
          <div class="sc-row-desc">Автоматически дизлайкать и пропускать треки ИИ-артистов</div>
        </div>
        <RadixSwitch
          checked={behavior.aiAutoSkip}
          ariaLabel="Автоскип ИИ-треков"
          onCheckedChange={(v) => updateBehavior({ aiAutoSkip: v })}
        />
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
            <div class="auth-row" style="margin-bottom: 10px;">
              <button
                type="button"
                class="btn-accent"
                disabled={busy.yandex}
                onclick={handleStartYandexDeviceAuth}
              >
                <KeyRound size={13} />
                <span>{ymUserCode ? `Код: ${ymUserCode} (ожидание...)` : 'Войти по коду (ya.ru/device)'}</span>
              </button>
              {#if ymUserCode}
                <button
                  type="button"
                  class="btn-sm"
                  onclick={() => api.openExternalUrl('https://ya.ru/device')}
                >
                  <ExternalLink size={12} />
                  <span>Открыть ya.ru/device</span>
                </button>
              {/if}
            </div>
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
            {#if src.auth.connected}
              <div class="auth-row" style="margin-top: 8px;">
                <input
                  type="text"
                  bind:value={scProfileInput}
                  placeholder="Профиль для лайков (напр. whoisquickyyy или ссылка)"
                />
                <button
                  type="button"
                  class="btn-sm"
                  disabled={busy.soundcloud || !scProfileInput.trim()}
                  onclick={async () => {
                    busy.soundcloud = true;
                    feedback.soundcloud = '';
                    try {
                      const next = await api.setSoundCloudProfile(scProfileInput.trim());
                      onSourcesChanged(next);
                      feedback.soundcloud = 'Профиль сохранён! Нажмите ↻ в Библиотеке, чтобы загрузить лайки.';
                    } catch (e) {
                      feedback.soundcloud = e instanceof Error ? e.message : String(e);
                    } finally {
                      busy.soundcloud = false;
                    }
                  }}
                >
                  <span>Сохранить профиль</span>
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

  {#if settingsTab === 'advanced' && advancedTab === 'network'}
  <!-- Настройки DoH и Spicy Lyrics -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Globe size={15} /></span>
        <div>
          <div class="net-title">DNS-over-HTTPS (DoH)</div>
          <div class="sc-sub-desc">Шифрование DNS-запросов для стабильной работы серверов</div>
        </div>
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
        <RadixSwitch
          checked={netLyrics.doh_enabled}
          ariaLabel="DNS-over-HTTPS"
          onCheckedChange={(v) => saveNetLyrics({ doh_enabled: v })}
        />
      </div>
    </div>
    <div class="sc-card-body" class:doh-body-off={!netLyrics.doh_enabled}>
      <div class="sc-row sc-row-stacked">
        <div class="sc-row-info">
          <div class="sc-row-title">Без подмены</div>
          <div class="sc-row-desc">Только шифрование DNS-запросов</div>
        </div>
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
      </div>

      {#if netLyricsFeedback}
        <div class="sc-row sc-row-compact">
          <span class="sc-row-desc" style="color: var(--accent)">{netLyricsFeedback}</span>
        </div>
      {/if}
    </div>
  </div>

  <!-- Диагностика сети -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Globe size={16} />
        <span class="net-title">Диагностика сети</span>
      </div>
      <button type="button" class="btn-sm" disabled={netChecking} onclick={handleRunNetCheck}>
        <RefreshCw size={12} class={netChecking ? 'spin' : ''} />
        <span>{netChecking ? 'Проверка...' : 'Проверить соединение'}</span>
      </button>
    </div>
    <p class="active-src-desc">
      Проверяет доступность серверов Яндекс Музыки, CDN обложек и DoH-резолверов с текущими настройками.
    </p>
    {#if netCheckItems.length > 0}
      <div class="cache-rows">
        {#each netCheckItems as item (item.host)}
          <div class="cache-row">
            <div class="cache-row-left">
              <span class="cache-dot" style="background: {item.ok ? '#34d399' : '#fb7185'}"></span>
              <span>{item.name}</span>
            </div>
            <div class="cache-row-right">
              <span class="cache-size">{item.ms !== null ? `${item.ms} мс · ` : ''}{item.detail}</span>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
  <!-- Диагностика Моей волны (PC 5.2.1) -->
  <div class="service-card">
    <div class="card-top">
      <div class="card-title">
        <Bug size={16} />
        <span class="net-title">Запись диагностики Моей волны</span>
      </div>
      <div style="display: flex; gap: 6px; flex-wrap: wrap;">
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={handleToggleWaveRecording}
        >
          <span>{waveSummary?.recordingEnabled ? 'Остановить запись' : 'Начать запись Волны'}</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={() => handleExportWaveReport('txt')}
        >
          <Download size={12} />
          <span>TXT</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={() => handleExportWaveReport('json')}
        >
          <Download size={12} />
          <span>JSON</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={waveRecBusy}
          onclick={handleClearWaveRecorder}
        >
          <Trash2 size={12} />
          <span>Очистить</span>
        </button>
      </div>
    </div>
    <p class="active-src-desc">
      Локально записывает рекомендации Rotor и воспроизведение Волны (до 10 МБ, сохраняется между перезапусками).
      {#if waveRecStatus} · {waveRecStatus}{/if}
    </p>
    {#if waveSummary}
      <div class="cache-rows">
        <div class="cache-row">
          <div class="cache-row-left">
            <span class="cache-dot" style="background: {waveSummary.recordingEnabled ? '#34d399' : '#94a3b8'}"></span>
            <span>Статус: {waveSummary.recordingEnabled ? 'Запись активна' : 'Остановлена'}</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              Треков: {waveSummary.totalPlayed} · Уник.: {waveSummary.uniqueTracks} · Артистов: {waveSummary.uniqueArtists}
            </span>
          </div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left">
            <span>Повторы / между сессиями / ранее скипнутые</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              {waveSummary.repeatedTracksCount} / {waveSummary.crossSessionRepeatsCount} / {waveSummary.previouslySkippedReappearedCount}
            </span>
          </div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left">
            <span>Feedback (ok / err) · Батчи (ср. мс)</span>
          </div>
          <div class="cache-row-right">
            <span class="cache-size">
              {waveSummary.feedbackAccepted} / {waveSummary.feedbackFailed} · {waveSummary.batchRefreshCount} ({waveSummary.avgBatchFetchMs} мс)
            </span>
          </div>
        </div>
        {#if waveSummary.topArtists.length > 0}
          <div class="cache-row">
            <div class="cache-row-left">
              <span>Топ артистов</span>
            </div>
            <div class="cache-row-right">
              <span class="cache-size">
                {waveSummary.topArtists.slice(0, 3).map((a) => `${a.artist} (${a.count})`).join(', ')}
              </span>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    {#if smartQueueDiag}
      <div class="cache-breakdown" style="margin-top: 10px;">
        <div class="cache-row">
          <div class="cache-row-left"><span>Smart Mix / Timeline ({smartQueueDiag.orderMode})</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.contextKey} · rev {smartQueueDiag.queueRevision}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Коллекция / Очередь / Покрытие</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.collectionSize} / {smartQueueDiag.queueSize} · {smartQueueDiag.musicIndexCoveragePct}% ({smartQueueDiag.analyzedTracksInQueue})</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Кандидаты · Время · Прогноз перехода</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.analyzedCandidateCount}/{smartQueueDiag.candidateCount} · {smartQueueDiag.planningTimeUs} µs · {smartQueueDiag.predictedStrategy ?? smartQueueDiag.fallbackReason ?? '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Выбор · Изменено поз. · BPM/Camelot</span></div>
          <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.selectionReason} · Δ{smartQueueDiag.changedPositionsCount ?? 0} · {smartQueueDiag.bpmCompatScore?.toFixed(2) ?? '—'} / {smartQueueDiag.harmonicCompatScore?.toFixed(2) ?? '—'}</span></div>
        </div>
        {#if smartQueueDiag.noReorderReason}
          <div class="cache-row">
            <div class="cache-row-left"><span>Причина сохранения порядка</span></div>
            <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.noReorderReason}</span></div>
          </div>
        {/if}
        {#if smartQueueDiag.beforeTop10?.length}
          <div class="cache-row">
            <div class="cache-row-left"><span>До → После (топ-10)</span></div>
            <div class="cache-row-right"><span class="cache-size">{smartQueueDiag.beforeTop10.slice(0, 4).join(', ')} → {(smartQueueDiag.afterTop10 ?? []).slice(0, 4).join(', ')}</span></div>
          </div>
        {/if}
      </div>
    {/if}

    <div class="cache-breakdown" style="margin-top: 10px;">
      <div class="cache-row">
        <div class="cache-row-left"><span>Индикатор AutoMix (плеер)</span></div>
        <div class="cache-row-right">
          <button
            type="button"
            class="btn-sm"
            style={automixIndicatorEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => toggleAutomixIndicator(!automixIndicatorEnabled)}
          >
            {automixIndicatorEnabled ? 'Вкл' : 'Выкл'}
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>Показывать Debug HUD</span></div>
        <div class="cache-row-right">
          <button
            type="button"
            class="btn-sm"
            style={debugHudEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => toggleDebugHud(!debugHudEnabled)}
          >
            {debugHudEnabled ? 'Вкл' : 'Выкл'}
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>Audio Engine (Experimental)</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={audioEngineBackend === 'webaudio' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAudioEngineBackend('webaudio')}
          >
            WebAudio
          </button>
          <button
            type="button"
            class="btn-sm"
            style={audioEngineBackend === 'native' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAudioEngineBackend('native')}
          >
            Native Rust
          </button>
        </div>
      </div>
      {#if debugHudEnabled && audioEngineBackend === 'native' && nativeAudioDiag}
        <div class="cache-row">
          <div class="cache-row-left"><span>Native Audio · State / Device</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.state} · {nativeAudioDiag.sampleRate || '—'} Hz · {nativeAudioDiag.deviceName ?? 'Default'}{nativeAudioDiag.deviceLost ? ' (lost)' : ''}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Buffer / Underruns / Source / RSS</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.bufferFillPct}% · underruns={nativeAudioDiag.underrunCount} · {nativeAudioDiag.sourceKind} · RSS={nativeAudioDiag.processRssMb} MB{nativeAudioDiag.lastError ? ` · err=${nativeAudioDiag.lastError}` : ''}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Native DSP (Executed) · BeatSync · Timing</span></div>
          <div class="cache-row-right"><span class="cache-size">{nativeAudioDiag.executedRecipe ?? 'none'} ({nativeAudioDiag.executedFxStyle ?? '—'}) · loop={nativeAudioDiag.executedLoopMode ?? 'None'} · sync={(nativeAudioDiag.beatSyncRatio ?? 1).toFixed(3)} · err={(nativeAudioDiag.timingErrorMs ?? 0).toFixed(1)} ms</span></div>
        </div>
      {/if}
      <div class="cache-row">
        <div class="cache-row-left"><span>AutoMix Timeline Mode</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          {#each ['Classic', 'Intelligent', 'DjMix'] as const as tm}
            <button
              type="button"
              class="btn-sm"
              style={automixTimelineMode === tm ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
              onclick={() => setAutomixTimelineMode(tm)}
            >
              {tm === 'DjMix' ? 'DJ Mix' : tm}
            </button>
          {/each}
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left"><span>AutoMix Planner (PC 7)</span></div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={automixPlannerMode === 'legacy' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAutomixPlannerMode('legacy')}
          >
            Legacy
          </button>
          <button
            type="button"
            class="btn-sm"
            style={automixPlannerMode === 'hybrid' ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={() => setAutomixPlannerMode('hybrid')}
          >
            Hybrid
          </button>
          <button type="button" class="btn-sm" disabled={abBusy} onclick={runAutomixAbCompare}>
            <span>{abBusy ? '...' : 'A/B тест'}</span>
          </button>
        </div>
      </div>
      <div class="cache-row">
        <div class="cache-row-left">
          <span>Hybrid Pre-render (Эксперимент)</span>
          {#if prerenderStats}
            <span class="cache-size" style="display:block;font-size:11px;opacity:0.75;">
              {prerenderStats.entryCount}/{prerenderStats.maxEntries} · {(prerenderStats.totalBytes / (1024 * 1024)).toFixed(1)}/{(prerenderStats.maxBytes / (1024 * 1024)).toFixed(0)} MB · hits={prerenderStats.hits}/{prerenderStats.misses}
            </span>
          {/if}
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;align-items:center;">
          <button
            type="button"
            class="btn-sm"
            style={hybridPrerenderEnabled ? 'border-color: var(--accent); color: var(--accent-text, var(--accent));' : ''}
            onclick={toggleHybridPrerender}
          >
            {hybridPrerenderEnabled ? 'ВКЛ' : 'ВЫКЛ'}
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={() => void api.clearHybridPrerenderCache().then(() => api.getHybridPrerenderStats().then((s) => (prerenderStats = s)))}
          >
            Очистить
          </button>
        </div>
      </div>
      {#if debugHudEnabled && hybridDiag}
        <div class="cache-row">
          <div class="cache-row-left"><span>Requested / Executed · Status</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.requestedPlanner} → {hybridDiag.executedPlanner} · {hybridDiag.planStatus} ({hybridDiag.planningTimeUs ?? '—'} µs)</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Readiness A / B · Strategy · Conf</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.analysisReadinessA}/{hybridDiag.analysisReadinessB} · {hybridDiag.strategy} · {hybridDiag.confidence !== null ? `${Math.round(hybridDiag.confidence * 100)}%` : '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>BPM · Camelot · Stretch</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.fromBpm?.toFixed(1) ?? '—'}→{hybridDiag.toBpm?.toFixed(1) ?? '—'} · {hybridDiag.fromCamelot ?? '—'}→{hybridDiag.toCamelot ?? '—'} · {hybridDiag.tempoStretchRatio?.toFixed(3) ?? '1.000'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Старт (plan/act) · Error · Entry/Exit</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.plannedStartSec?.toFixed(2) ?? '—'}/{hybridDiag.actualStartSec?.toFixed(2) ?? '—'}s · {hybridDiag.timingErrorMs ?? '—'} ms · in={hybridDiag.inStartSec?.toFixed(1) ?? '—'}s out={hybridDiag.outStartSec?.toFixed(1) ?? '—'}s</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Preload · Done/Cancel · Fallback</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.preloadReady ? 'ready' : 'idle'} · {hybridDiag.completedTransitions}/{hybridDiag.cancelledTransitions} · {hybridDiag.fallbackReason ?? '—'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Calls/s · Replan · Analysis · Dedup</span></div>
          <div class="cache-row-right"><span class="cache-size">{hybridDiag.plannerCallsPerSec}/s ({hybridDiag.plannerCallsCount}) · {hybridDiag.replanCount} · {hybridDiag.analysisRequestsCount} · {hybridDiag.dedupHitsCount}{hybridDiag.lastCancelReason ? ` (${hybridDiag.lastCancelReason})` : ''}</span></div>
        </div>
        {#if hybridDiag.transitionHistory?.length}
          <div class="cache-row">
            <div class="cache-row-left"><span>Последние {hybridDiag.transitionHistory.length} переходов</span></div>
            <div class="cache-row-right"><span class="cache-size">{hybridDiag.transitionHistory.slice(0, 4).map((h) => `${h.strategy}(${h.executedPlanner})`).join(', ')}</span></div>
          </div>
        {/if}
      {/if}
      <div class="cache-row" style="margin-top:8px; flex-wrap:wrap; gap:8px;">
        <div class="cache-row-left">
          <span>Audio Quality Lab</span>
          <span class="setting-hint">Force Recipe, Preview/Replay, Export WAV, Loop &amp; LUFS</span>
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;">
          <select class="btn-sm" bind:value={labForceRecipe} aria-label="Force Recipe">
            <option value="Auto">Auto</option>
            <option value="SmoothFade">SmoothFade</option>
            <option value="HarmonicBlend">HarmonicBlend</option>
            <option value="PhraseBassSwap">PhraseBassSwap</option>
            <option value="VocalPocketLoop">VocalPocketLoop</option>
            <option value="DropSwap">DropSwap</option>
            <option value="EchoOutWash">EchoOutWash</option>
          </select>
          <button type="button" class="btn-sm" disabled={labBusy} onclick={() => void runQualityLab(false)}>
            {labBusy ? 'Рендер...' : 'Preview'}
          </button>
          <button type="button" class="btn-sm" disabled={!labResult} onclick={replayQualityLab}>
            Replay
          </button>
          <button type="button" class="btn-sm" disabled={labBusy} onclick={() => void runQualityLab(true)}>
            Export WAV
          </button>
        </div>
      </div>
      <audio bind:this={labAudioEl} style="display:none;"></audio>
      {#if labError}
        <div class="feedback err" style="margin-top:4px;">{labError}</div>
      {/if}
      {#if labResult}
        <div class="cache-row">
          <div class="cache-row-left"><span>Recipe · Conf · Reason</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.recipeName} ({labResult.fxStyle}) · {Math.round(labResult.confidence * 100)}% · {labResult.selectionReason}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Loop (start/end · len · repeats)</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.loopBeats > 0 ? `${labResult.loopStartSec.toFixed(2)}–${labResult.loopEndSec.toFixed(2)}s · ${labResult.loopBeats} beats · ×${labResult.repeatCount}` : 'None (no loop)'}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Beatgrid · Vocal (out/in) · BPM Ratio</span></div>
          <div class="cache-row-right"><span class="cache-size">{Math.round(labResult.beatgridConfidence * 100)}% · {labResult.vocalActivityOut.toFixed(2)}/{labResult.vocalActivityIn.toFixed(2)} · {labResult.bpmRatio.toFixed(3)}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Peak · RMS · LUFS · Clip · StepΔ</span></div>
          <div class="cache-row-right"><span class="cache-size">{labResult.peakDbfs.toFixed(2)} dBFS · {labResult.rmsDbfs.toFixed(2)} dBFS · {labResult.approxLufs.toFixed(1)} LUFS · clip={labResult.clippedSamples} · Δ={labResult.maxStepDelta.toFixed(4)}</span></div>
        </div>
        {#if labResult.exportedWavPath}
          <div class="cache-row">
            <div class="cache-row-left"><span>Exported WAV</span></div>
            <div class="cache-row-right"><span class="cache-size">{labResult.exportedWavPath}</span></div>
          </div>
        {/if}
        <svg viewBox="0 0 320 64" style="width:100%;height:64px;background:rgba(255,255,255,0.03);border-radius:8px;margin-top:4px;">
          {#each labResult.beatPositionsNorm as bx}
            <line x1={bx * 320} y1="0" x2={bx * 320} y2="64" stroke="rgba(255,255,255,0.12)" stroke-width="1" />
          {/each}
          {#each labResult.waveformBins as bin, idx}
            {@const bh = Math.max(2, bin * 54)}
            <rect x={idx * 5 + 1} y={(64 - bh) / 2} width="3" height={bh} rx="1" fill="rgba(255,255,255,0.38)" />
          {/each}
          {#if labResult.gainOutCurve.length > 1}
            <polyline
              fill="none"
              stroke="#ff6b81"
              stroke-width="1.5"
              points={labResult?.gainOutCurve.map((g, i) => `${(i / ((labResult?.gainOutCurve.length ?? 2) - 1)) * 320},${60 - g * 52}`).join(' ') ?? ''}
            />
            <polyline
              fill="none"
              stroke="#38bdf8"
              stroke-width="1.5"
              points={labResult?.gainInCurve.map((g, i) => `${(i / ((labResult?.gainInCurve.length ?? 2) - 1)) * 320},${60 - g * 52}`).join(' ') ?? ''}
            />
          {/if}
        </svg>
      {/if}
      {#if abError}
        <div class="feedback err" style="margin-top:6px;">{abError}</div>
      {/if}
      {#if abResult}
        <div class="cache-row">
          <div class="cache-row-left"><span>Пара A/B</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.pairLabel}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Legacy</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.legacySummary}</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Hybrid (Core)</span></div>
          <div class="cache-row-right"><span class="cache-size">{abResult.hybridSummary}</span></div>
        </div>
      {/if}
      <div class="cache-row" style="margin-top:8px;">
        <div class="cache-row-left">
          <span>Логи AutoMix / Queue (JSON, до 30 МБ)</span>
        </div>
        <div class="cache-row-right" style="display:flex;gap:6px;flex-wrap:wrap;">
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.setDiagnosticsEnabled(
                !(diagOverview?.automix.enabled ?? true),
                undefined,
              );
            }}
          >
            <span>AutoMix: {diagOverview?.automix.enabled ?? true ? 'ВКЛ' : 'ВЫКЛ'}</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.setDiagnosticsEnabled(
                undefined,
                !(diagOverview?.queue.enabled ?? true),
              );
            }}
          >
            <span>Queue: {diagOverview?.queue.enabled ?? true ? 'ВКЛ' : 'ВЫКЛ'}</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={() => void api.openDiagnosticsFolder()}
          >
            <span>Открыть папку логов</span>
          </button>
          <button
            type="button"
            class="btn-sm"
            onclick={async () => {
              diagOverview = await api.clearDiagnosticsLogs();
            }}
          >
            <span>Очистить логи</span>
          </button>
        </div>
      </div>
      {#if diagOverview}
        <div class="cache-row">
          <div class="cache-row-left"><span>AutoMix Recorder</span></div>
          <div class="cache-row-right"><span class="cache-size">Событий: {diagOverview.automix.totalEvents} · Переходы: {diagOverview.automix.completedTransitions}/{diagOverview.automix.cancelledTransitions} · Replans: {diagOverview.automix.replanCount} · Preload: {diagOverview.automix.preloadDoneCount}/{diagOverview.automix.preloadCancelCount} · AvgErr: {diagOverview.automix.avgTimingErrorMs ?? '—'} ms</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Queue Recorder</span></div>
          <div class="cache-row-right"><span class="cache-size">Треков: {diagOverview.queue.totalPlayed} (уник. {diagOverview.queue.uniqueTracks}) · Покрытие: {diagOverview.queue.musicIndexCoveragePct}% · Unexplored: {diagOverview.queue.unexploredRatioPct}% · Overlap: {diagOverview.queue.sessionOverlapWithPreviousPct}% · Compat: {diagOverview.queue.analyzedCompatibilityPct}% (ok={diagOverview.queue.analyzedCompatibleCount}/bad={diagOverview.queue.analyzedIncompatibleCount}/unk={diagOverview.queue.unknownCompatCount})</span></div>
        </div>
        <div class="cache-row">
          <div class="cache-row-left"><span>Analysis V2 (req/pend/done/fail/hit)</span></div>
          <div class="cache-row-right"><span class="cache-size">{diagOverview.queue.analysisRequestedCount ?? 0} / {diagOverview.queue.analysisPendingCount ?? 0} / {diagOverview.queue.analysisCompletedCount ?? 0} / {diagOverview.queue.analysisFailedCount ?? 0} / {diagOverview.queue.analysisCacheHits ?? 0}{diagOverview.queue.analysisLastFailureReason ? ` · ${diagOverview.queue.analysisLastFailureReason}` : ''}</span></div>
        </div>
      {/if}
    </div>
  </div>
  {/if}

  {#if settingsTab === 'advanced' && advancedTab === 'integrations'}
  <!-- Discord Rich Presence (в стиле SoundCloud Desktop) -->
  {@const dcMode = netLyrics.discord_rpc_mode ?? 'track'}
  {@const dcStatus = dcMode === 'activity' ? 'app' : (dcMode === 'artist' && netLyrics.discord_rpc_status === 'track' ? 'artist' : (netLyrics.discord_rpc_status ?? 'app'))}
  {@const dcHidePaused = netLyrics.discord_rpc_hide_paused ?? true}
  {@const dcShowButton = netLyrics.discord_rpc_show_button ?? true}
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><MessageCircle size={15} /></span>
        <div>
          <div class="net-title">Discord Rich Presence</div>
          <div class="sc-sub-desc">Показывать текущий трек, обложку и таймер в профиле Discord</div>
        </div>
      </div>
      <RadixSwitch
        checked={netLyrics.discord_rpc_enabled}
        ariaLabel="Discord Rich Presence"
        onCheckedChange={(v) => saveNetLyrics({ discord_rpc_enabled: v })}
      />
    </div>

    {#if netLyrics.discord_rpc_enabled}
      <div class="sc-card-body">
        <div class="sc-row sc-row-compact">
          <div class="sc-conn-row">
            {#if discordConnStatus === 'idle'}
              <span class="sc-row-desc">Требуется запущенный клиент Discord на этом ПК</span>
            {:else}
              <span
                class="sc-status-dot"
                style="background: {discordConnStatus === 'connected' ? '#23a55a' : '#fbbf24'}"
              ></span>
              <span class="sc-conn-text">
                {discordConnStatus === 'connected'
                  ? 'Подключено к Discord'
                  : 'Discord не найден — откройте приложение Discord'}
              </span>
            {/if}
          </div>
        </div>

        <div class="sc-row">
          <div class="sc-row-info">
            <div class="sc-row-title">Формат отображения</div>
          </div>
          <div class="sc-seg" role="radiogroup" aria-label="Формат отображения Discord">
            {#each [{ id: 'track', label: 'Трек' }, { id: 'artist', label: 'Исполнитель' }, { id: 'activity', label: 'Активность' }] as m (m.id)}
              <button
                type="button"
                class="sc-seg-item"
                data-active={dcMode === m.id ? 'true' : 'false'}
                onclick={() => saveNetLyrics({ discord_rpc_mode: m.id as 'track' | 'artist' | 'activity' })}
              >
                {m.label}
              </button>
            {/each}
          </div>
        </div>

        <div class="sc-row sc-row-stacked">
          <div class="sc-row-info">
            <div class="sc-row-title">Статус в профиле</div>
            {#if dcMode === 'activity'}
              <div class="sc-row-desc">В режиме «Активность» отображается название приложения</div>
            {/if}
          </div>
          <div class="sc-stack-content">
            {#if dcMode !== 'activity'}
              <div class="sc-seg sc-seg-full" role="radiogroup" aria-label="Статус в профиле Discord">
                {#each (dcMode === 'track' ? [{ id: 'app', label: 'Приложение' }, { id: 'track', label: 'Трек' }, { id: 'artist', label: 'Исполнитель' }] : [{ id: 'app', label: 'Приложение' }, { id: 'artist', label: 'Исполнитель' }]) as s (s.id)}
                  <button
                    type="button"
                    class="sc-seg-item"
                    data-active={dcStatus === s.id ? 'true' : 'false'}
                    onclick={() => saveNetLyrics({ discord_rpc_status: s.id as 'app' | 'track' | 'artist' })}
                  >
                    {s.label}
                  </button>
                {/each}
              </div>
            {/if}
            <div class="sc-well">
              <span class="sc-well-dot"></span>
              <span class="sc-well-text">
                Слушает
                <strong>
                  {dcStatus === 'app'
                    ? 'Flowly'
                    : dcStatus === 'track'
                      ? 'Название трека'
                      : 'Исполнитель'}
                </strong>
              </span>
            </div>
          </div>
        </div>

        <div class="sc-row">
          <div class="sc-row-info">
            <div class="sc-row-title">Скрывать на паузе</div>
            <div class="sc-row-desc">Очищать статус в Discord, когда воспроизведение приостановлено</div>
          </div>
          <RadixSwitch
            checked={dcHidePaused}
            ariaLabel="Скрывать на паузе"
            onCheckedChange={(v) => saveNetLyrics({ discord_rpc_hide_paused: v })}
          />
        </div>

        <div class="sc-row">
          <div class="sc-row-info">
            <div class="sc-row-title">Кнопка «Слушать»</div>
            <div class="sc-row-desc">Добавлять ссылку на открытый трек в карточку профиля</div>
          </div>
          <RadixSwitch
            checked={dcShowButton}
            ariaLabel="Кнопка Слушать"
            onCheckedChange={(v) => saveNetLyrics({ discord_rpc_show_button: v })}
          />
        </div>

        <div class="sc-row sc-row-stacked">
          <div class="sc-row-info">
            <div class="sc-row-title">Свой Application ID (опционально)</div>
            <div class="sc-row-desc">По умолчанию используется встроенный ID Flowly</div>
          </div>
          <div class="auth-row">
            <input
              type="text"
              bind:value={netLyrics.discord_client_id}
              placeholder="Свой Application ID..."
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
  </div>

  <!-- OBS Оверлей для стримов -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Play size={15} /></span>
        <div>
          <div class="net-title">OBS-виджет «Сейчас играет»</div>
          <div class="sc-sub-desc">Локальный Browser Source для OBS Studio / Streamlabs без сторонних сервисов</div>
        </div>
      </div>
      {#if obsOverlayUrl}
        <button type="button" class="btn-sm" onclick={() => api.openExternalUrl(obsOverlayUrl)}>
          <ExternalLink size={12} />
          <span>Открыть</span>
        </button>
      {/if}
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Тема оверлея</div>
          <div class="sc-row-desc">Внешний вид карточки в сцене OBS</div>
        </div>
        <div class="sc-seg" role="radiogroup" aria-label="Тема OBS-виджета">
          <button type="button" class="sc-seg-item" data-active={obsTheme === 'dark' ? 'true' : 'false'} onclick={() => setObsTheme('dark')}>Тёмный</button>
          <button type="button" class="sc-seg-item" data-active={obsTheme === 'glass' ? 'true' : 'false'} onclick={() => setObsTheme('glass')}>Стекло</button>
          <button type="button" class="sc-seg-item" data-active={obsTheme === 'minimal' ? 'true' : 'false'} onclick={() => setObsTheme('minimal')}>Минимал</button>
        </div>
      </div>
      <div class="sc-row sc-row-stacked">
        <div class="sc-row-info">
          <div class="sc-row-title">Ссылка для Browser Source (440×100)</div>
          <div class="sc-row-desc">Вставьте этот URL в источник «Браузер» в OBS Studio</div>
        </div>
        <div class="auth-row">
          <input type="text" readonly value={obsOverlayUrl || 'Запускается локальный сервер...'} />
          <button type="button" class="btn-accent" disabled={!obsOverlayUrl} onclick={copyObsUrl}>
            <span>{obsCopied ? 'Скопировано' : 'Копировать'}</span>
          </button>
        </div>
      </div>
    </div>
  </div>

  <!-- Пульт с телефона (Web Remote) -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Globe size={15} /></span>
        <div>
          <div class="net-title">Пульт с телефона (Web Remote)</div>
          <div class="sc-sub-desc">Управление треками, громкостью и волной с телефона в одной Wi-Fi сети</div>
        </div>
      </div>
      <RadixSwitch
        checked={webRemote.enabled}
        disabled={webRemoteBusy}
        ariaLabel="Пульт с телефона"
        onCheckedChange={toggleWebRemote}
      />
    </div>
    {#if webRemote.enabled && webRemote.url}
      <div class="sc-card-body">
        <div class="sc-row">
          <div class="sc-row-info">
            <div class="sc-row-title">Отсканируйте QR-код камерой телефона</div>
            <div class="sc-row-desc">Защищено PIN-кодом: <strong>{webRemote.pin}</strong></div>
            <div class="auth-row" style="margin-top: 8px;">
              <input type="text" readonly value={webRemote.url} />
              <button type="button" class="btn-accent" onclick={copyWebRemoteUrl}>
                <span>{webRemoteCopied ? 'Скопировано' : 'Копировать'}</span>
              </button>
            </div>
          </div>
          {#if webRemoteQr}
            <img
              src={webRemoteQr}
              alt="QR-код пульта"
              style="width: 112px; height: 112px; border-radius: 10px; background: #fff; padding: 4px; flex-shrink: 0;"
            />
          {/if}
        </div>
      </div>
    {/if}
  </div>
  {/if}

  {#if settingsTab === 'appearance'}
  <div class="themes-section">
    <!-- Масштаб и шрифт интерфейса -->
    <div class="service-card sc-card">
      <div class="sc-card-head">
        <div class="about-card-head">
          <span class="sc-icon-box"><Palette size={15} /></span>
          <div>
            <div class="net-title">Шрифт и масштаб интерфейса</div>
            <div class="sc-sub-desc">Настройте размер элементов и гарнитуру текста</div>
          </div>
        </div>
        <span class="cache-total-pill">{Math.round(uiScale * 100)}%</span>
      </div>
      <div class="sc-card-body">
        <div class="sc-row sc-row-stacked">
          <div class="sc-row-info">
            <div class="sc-row-title">Масштаб интерфейса</div>
          </div>
          <div class="sc-seg sc-seg-full" role="radiogroup" aria-label="Масштаб интерфейса">
            {#each [0.85, 0.9, 0.95, 1, 1.05, 1.1, 1.15, 1.25] as s (s)}
              <button
                type="button"
                class="sc-seg-item"
                data-active={Math.abs(uiScale - s) < 0.01 ? 'true' : 'false'}
                onclick={() => applyUiScale(s)}
              >
                {Math.round(s * 100)}%
              </button>
            {/each}
          </div>
        </div>

        <div class="sc-row sc-row-stacked">
          <div class="sc-row-info">
            <div class="sc-row-title">Шрифт интерфейса</div>
          </div>
          <div class="sc-seg sc-seg-wrap" role="radiogroup" aria-label="Шрифт интерфейса">
            {#each UI_FONTS as f (f.id)}
              <button
                type="button"
                class="sc-seg-item"
                data-active={uiFontCss === f.css ? 'true' : 'false'}
                style="font-family: {f.css}"
                onclick={() => applyUiFont(f.css)}
              >
                {f.label}
              </button>
            {/each}
          </div>
        </div>
      </div>
    </div>

    <div class="service-card sc-card">
      <div class="sc-card-head">
        <div class="about-card-head">
          <span class="sc-icon-box"><Sparkles size={15} /></span>
          <div>
            <div class="net-title">Акцентный цвет по обложке трека</div>
            <div class="sc-sub-desc">Автоматически подстраивает акцентный цвет кнопок, прогресс-бара и индикаторов под обложку играющего трека</div>
          </div>
        </div>
        <RadixSwitch
          checked={behavior.adaptiveCoverAccent}
          onCheckedChange={(v) => updateBehavior({ adaptiveCoverAccent: v })}
        />
      </div>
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
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Headphones size={15} /></span>
        <div>
          <div class="net-title">Качество потока и Ynison</div>
          <div class="sc-sub-desc">Lossless FLAC через get-file-info (при отсутствии берётся MP3 320) и синхронизация устройств</div>
        </div>
      </div>
    </div>
    <div class="sc-card-body">
      <div class="sc-row sc-row-stacked">
        <div class="sc-row-info">
          <div class="sc-row-title">Качество аудио (Яндекс Музыка)</div>
        </div>
        <div class="sc-seg sc-seg-full" role="radiogroup" aria-label="Качество аудио">
          <button
            type="button"
            class="sc-seg-item"
            data-active={ymQuality === 0 ? 'true' : 'false'}
            onclick={() => handleQualityChange(0)}
          >
            FLAC / Превосходное
          </button>
          <button
            type="button"
            class="sc-seg-item"
            data-active={ymQuality === 1 ? 'true' : 'false'}
            onclick={() => handleQualityChange(1)}
          >
            Оптимальное (192)
          </button>
          <button
            type="button"
            class="sc-seg-item"
            data-active={ymQuality === 2 ? 'true' : 'false'}
            onclick={() => handleQualityChange(2)}
          >
            Экономичное
          </button>
        </div>
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Синхронизация через Ynison</div>
          <div class="sc-row-desc">{ynisonStatus || 'Подхватить текущий трек и очередь с телефона или браузера'}</div>
        </div>
        <button type="button" class="btn-sm" disabled={ynisonBusy} onclick={handleSyncYnison}>
          <RefreshCw size={12} class={ynisonBusy ? 'spin' : ''} />
          <span>{ynisonBusy ? 'Подключение...' : 'Подхватить трек'}</span>
        </button>
      </div>
    </div>
  </div>
  <!-- Устройство вывода звука -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Headphones size={15} /></span>
        <div>
          <div class="net-title">Устройство вывода звука</div>
          <div class="sc-sub-desc">Наушники, колонки или внешняя звуковая карта для воспроизведения</div>
        </div>
      </div>
      <button type="button" class="btn-sm" onclick={() => refreshAudioOutputs(true)}>
        <RefreshCw size={12} />
        <span>Обновить</span>
      </button>
    </div>
    <div class="sc-card-body">
      <div class="sc-row sc-row-stacked">
        <RadixSelect
          value={selectedOutputId}
          options={audioOutputs}
          onValueChange={handleSelectAudioOutput}
        />
        {#if outputFeedback}
          <div class="feedback err">{outputFeedback}</div>
        {:else if audioOutputs.length <= 1}
        <div class="feedback">
          Если отображается только «По умолчанию» — нажмите «Обновить» и разрешите доступ, чтобы WebView показал все ваши наушники и колонки.
        </div>
      {/if}
      </div>
    </div>
  </div>

  <!-- Выравнивание громкости (EBU R128) -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Headphones size={15} /></span>
        <div>
          <div class="net-title">Выравнивание громкости (EBU R128)</div>
          <div class="sc-sub-desc">Сквозная нормализация громкости между Яндекс Музыкой и локальными файлами</div>
        </div>
      </div>
      <RadixSwitch
        checked={effects.normalize_volume}
        ariaLabel="Выравнивание громкости (EBU R128)"
        onCheckedChange={(v) => onEffectsChange({ ...effects, normalize_volume: v })}
      />
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Целевой уровень громкости</div>
        </div>
        <div class="sc-seg" role="radiogroup" aria-label="Целевой уровень громкости">
          <button
            type="button"
            class="sc-seg-item"
            data-active={(effects.loudness_target_lufs ?? -14) === -18 ? 'true' : 'false'}
            disabled={!effects.normalize_volume}
            onclick={() => onEffectsChange({ ...effects, loudness_target_lufs: -18 })}
          >
            Тихо (-18)
          </button>
          <button
            type="button"
            class="sc-seg-item"
            data-active={(effects.loudness_target_lufs ?? -14) === -14 ? 'true' : 'false'}
            disabled={!effects.normalize_volume}
            onclick={() => onEffectsChange({ ...effects, loudness_target_lufs: -14 })}
          >
            Стандарт (-14)
          </button>
          <button
            type="button"
            class="sc-seg-item"
            data-active={(effects.loudness_target_lufs ?? -14) === -11 ? 'true' : 'false'}
            disabled={!effects.normalize_volume}
            onclick={() => onEffectsChange({ ...effects, loudness_target_lufs: -11 })}
          >
            Громко (-11)
          </button>
        </div>
      </div>
    </div>
  </div>

  <!-- Плавные переходы и кроссфейд (Web Audio) -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Headphones size={15} /></span>
        <div>
          <div class="net-title">Плавные переходы и Automix</div>
          <div class="sc-sub-desc">Бесшовный кроссфейд между двумя деками или умный Automix с подгонкой темпа</div>
        </div>
      </div>
      <RadixSwitch
        checked={mix.enabled}
        ariaLabel="Кроссфейд и микс"
        onCheckedChange={(v) => onMixChange({ ...mix, enabled: v })}
      />
    </div>
    <div class="sc-card-body">
      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Режим перехода</div>
        </div>
        <div class="sc-seg" role="radiogroup" aria-label="Режим перехода">
          <button type="button" class="sc-seg-item" data-active={mix.preset === 'auto' ? 'true' : 'false'} onclick={() => onMixChange({ ...mix, preset: 'auto' })}>Auto</button>
          <button type="button" class="sc-seg-item" data-active={mix.preset === 'fade' ? 'true' : 'false'} onclick={() => onMixChange({ ...mix, preset: 'fade' })}>Fade</button>
          <button type="button" class="sc-seg-item" data-active={mix.preset === 'rise' ? 'true' : 'false'} onclick={() => onMixChange({ ...mix, preset: 'rise' })}>Rise</button>
        </div>
      </div>
      <div class="sc-row" class:sc-row-disabled={!mix.enabled || mix.preset === 'auto'}>
        <div class="sc-row-info">
          <div class="sc-row-title">Кривая кроссфейда</div>
          {#if mix.preset === 'auto'}
            <div class="sc-row-desc">В режиме Auto подбирается автоматически</div>
          {/if}
        </div>
        <div style="min-width: 210px;">
          <RadixSelect
            value={mix.curve}
            disabled={!mix.enabled || mix.preset === 'auto'}
            options={[
              { value: 'equal-power', label: 'Плавный (Equal Power)' },
              { value: 's-curve', label: 'Естественный (S-Curve)' },
              { value: 'linear', label: 'Резкий (Linear)' },
            ]}
            onValueChange={(v) => onMixChange({ ...mix, curve: v as 'equal-power' | 's-curve' | 'linear' })}
          />
        </div>
      </div>
      <div class="sc-row sc-row-stacked" class:sc-row-disabled={!mix.enabled || mix.preset === 'auto'}>
        <div class="sc-row-info" style="display:flex;justify-content:space-between;align-items:center;">
          <div class="sc-row-title">Длительность кроссфейда</div>
          <span class="cache-total-pill">{mix.preset === 'auto' ? 'Auto' : `${mix.durationSec} сек`}</span>
        </div>
        <RadixSlider
          value={mix.durationSec}
          min={1}
          max={12}
          step={1}
          disabled={!mix.enabled || mix.preset === 'auto'}
          ariaLabel="Длительность кроссфейда"
          onValueChange={(v) => onMixChange({ ...mix, durationSec: v })}
        />
      </div>
    </div>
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
    {playlists}
    {currentTrack}
    {onPlayTrack}
  />
  {/if}

  {#if settingsTab === 'advanced' && advancedTab === 'data'}
  {@const totalCacheBytes = cacheStats.audioBytes + cacheStats.loudnessBytes}
  {@const limitBytes = cacheStats.limitMb > 0 && cacheStats.limitMb < 999999 ? cacheStats.limitMb * 1024 * 1024 : 0}
  {@const fillPct = limitBytes > 0 ? Math.min(100, Math.round((cacheStats.audioBytes / limitBytes) * 100)) : (cacheStats.audioBytes > 0 ? 18 : 0)}
  <!-- Кэш -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Layers size={15} /></span>
        <div>
          <div class="net-title">Кэш</div>
          <div class="sc-sub-desc">Локальное хранилище треков и анализа громкости</div>
        </div>
      </div>
      <span class="cache-total-pill">Всего: {formatBytes(totalCacheBytes)}</span>
    </div>

    <div class="sc-card-body">
      <div style="padding: 10px 0 6px;">
        <div class="cache-bar-track" aria-hidden="true">
          <div class="cache-bar-fill" style="width: {fillPct}%"></div>
        </div>
      </div>

      <div class="sc-row sc-row-compact">
        <div class="cache-row-left">
          <span class="cache-dot audio"></span>
          <span>Аудио ({cacheStats.audioFiles} тр.)</span>
        </div>
        <div class="cache-row-right">
          <span class="cache-size">{formatBytes(cacheStats.audioBytes)}</span>
          <button
            type="button"
            class="cache-trash-btn"
            disabled={cacheStats.audioBytes === 0}
            onclick={handleClearAudioCache}
            title="Очистить аудиокэш"
            aria-label="Очистить аудиокэш"
          >
            <Trash2 size={14} />
          </button>
        </div>
      </div>

      <div class="sc-row sc-row-compact">
        <div class="cache-row-left">
          <span class="cache-dot meta"></span>
          <span>Анализ громкости (LUFS)</span>
        </div>
        <div class="cache-row-right">
          <span class="cache-size">{formatBytes(cacheStats.loudnessBytes)}</span>
        </div>
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Закэшировать лайки</div>
          <div class="sc-row-desc">
            {cacheLikesMsg || 'Скачивает лайкнутые треки в локальный кэш для мгновенного запуска и офлайна'}
          </div>
        </div>
        <button type="button" class="btn-sm" disabled={cachingLikes} onclick={handleCacheLikedTracks}>
          <Download size={12} class={cachingLikes ? 'spin' : ''} />
          <span>{cachingLikes ? 'Загрузка...' : 'Скачать'}</span>
        </button>
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Предзагрузка при наведении</div>
          <div class="sc-row-desc">
            Прогревать ссылку и начало трека, когда курсор задерживается на нём, чтобы он включался сразу
          </div>
        </div>
        <RadixSwitch
          checked={behavior.hoverPreload}
          ariaLabel="Предзагрузка при наведении"
          onCheckedChange={(v) => updateBehavior({ hoverPreload: v })}
        />
      </div>
    </div>
  </div>

  <!-- Лимиты кэша и папка хранения -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><Cpu size={15} /></span>
        <div>
          <div class="net-title">Лимиты и расположение кэша</div>
          <div class="sc-sub-desc">LRU-очистка при превышении лимита и папка хранения треков</div>
        </div>
      </div>
      <span class="cache-total-pill">{formatLimitMb(cacheStats.limitMb)}</span>
    </div>
    <div class="sc-card-body">
      <div class="sc-row sc-row-stacked">
        <div class="sc-row-info">
          <div class="sc-row-title">Лимит аудиокэша</div>
          <div class="sc-row-desc">Первыми удаляются треки, которые вы дольше всего не слушали</div>
        </div>
        <div class="cache-slider-wrap">
          <input
            type="range"
            min="0"
            max={CACHE_LIMIT_STEPS.length - 1}
            step="1"
            value={cacheStepIdx}
            aria-label="Лимит аудиокэша"
            oninput={(e) => handleCacheLimitStep(Number((e.target as HTMLInputElement).value))}
          />
          <div class="cache-slider-labels">
            <span>Выкл</span>
            <span>1 GB</span>
            <span>Без лимита</span>
          </div>
        </div>
      </div>

      <div class="sc-row">
        <div class="sc-row-info">
          <div class="sc-row-title">Папка хранения кэша</div>
          <div class="sc-row-desc"><code>{cacheDirPath || '...'}</code></div>
        </div>
        <div class="card-actions">
          <button type="button" class="btn-sm" onclick={handlePickCacheDir}>
            <span>Выбрать папку</span>
          </button>
          <button type="button" class="btn-sm" onclick={handleResetCacheDir}>
            <span>По умолчанию</span>
          </button>
        </div>
      </div>
      {#if cacheDirHint}
        <div class="feedback" style="margin-bottom: 10px;">{cacheDirHint}</div>
      {/if}
    </div>
  </div>

  <!-- Резервная копия -->
  <div class="service-card sc-card">
    <div class="sc-card-head">
      <div class="about-card-head">
        <span class="sc-icon-box"><History size={15} /></span>
        <div>
          <div class="net-title">Резервная копия данных</div>
          <div class="sc-sub-desc">Экспорт и импорт локальных плейлистов и истории в JSON-файл</div>
        </div>
      </div>
      <div class="card-actions">
        <button type="button" class="btn-sm" disabled={backupBusy} onclick={handleExportBackup}>
          <Download size={12} />
          <span>Экспорт</span>
        </button>
        <button
          type="button"
          class="btn-sm"
          disabled={backupBusy}
          onclick={() => backupInputEl?.click()}
        >
          <Upload size={12} />
          <span>Импорт</span>
        </button>
        <input
          bind:this={backupInputEl}
          type="file"
          accept=".json,application/json"
          style="display:none"
          onchange={handleImportBackupFile}
        />
      </div>
    </div>
    {#if backupStatus}
      <div class="sc-card-body">
        <div class="sc-row sc-row-compact">
          <span class="sc-row-desc" style="color:var(--accent)">{backupStatus}</span>
        </div>
      </div>
    {/if}
  </div>
  {/if}

  {#if settingsTab === 'about'}
  <!-- Обновления -->
  <div class="service-card">
    <div class="card-top">
      <div class="about-card-head">
        <span class="sc-icon-box"><RefreshCw size={15} /></span>
        <div>
          <div class="net-title">Обновления</div>
          <div class="sc-sub-desc">Ваша версия и способ обновления</div>
        </div>
      </div>
      <button type="button" class="btn-sm" disabled={updateStatus === 'checking'} onclick={checkForOtaUpdate}>
        <RefreshCw size={12} class={updateStatus === 'checking' ? 'spin' : ''} />
        <span>{updateStatus === 'checking' ? 'Проверка...' : 'Проверить обновления'}</span>
      </button>
    </div>

    <div class="about-ver-row">
      <div>
        <div class="sc-sub-desc">Flowly Desktop</div>
        <div class="about-ver-num">v{__APP_VERSION__}</div>
      </div>
      <div class="about-ver-right">
        <span class="cache-total-pill">{betaUpdatesEnabled ? 'Beta' : 'Desktop'}</span>
        <span class="sc-sub-desc">Автор: whoisquinckyyy</span>
      </div>
    </div>

    <div class="sc-row" style="margin-top: 10px;">
      <div class="sc-row-info">
        <div class="sc-row-title">Бета-обновления</div>
        <div class="sc-row-desc">Получать ранние сборки с новыми функциями до стабильного релиза</div>
      </div>
      <RadixSwitch
        checked={betaUpdatesEnabled}
        ariaLabel="Бета-обновления"
        onCheckedChange={toggleBetaUpdates}
      />
    </div>

    {#if updateStatus === 'latest'}
      <div class="about-status-ok">✓ У вас последняя версия</div>
    {:else if updateStatus === 'available' || updateStatus === 'installing'}
      <div class="feedback" style="display:flex;align-items:center;justify-content:space-between;gap:10px;">
        <span>Доступна новая версия v{updateVersion}{updateNotes ? `: ${updateNotes}` : ''}</span>
        <button type="button" class="btn-sm" disabled={updateStatus === 'installing'} onclick={installOtaUpdate}>
          <Download size={12} />
          <span>{updateStatus === 'installing' ? 'Установка...' : 'Установить'}</span>
        </button>
      </div>
    {:else if updateStatus === 'error' && updateError}
      <div class="feedback err">{updateError}</div>
    {/if}
  </div>

  <!-- Помощь -->
  <div class="service-card">
    <div class="card-top">
      <div class="about-card-head">
        <span class="sc-icon-box"><Info size={15} /></span>
        <div>
          <div class="net-title">Помощь</div>
          <div class="sc-sub-desc">Возможности, диагностика сети и ссылки</div>
        </div>
      </div>
    </div>

    <div class="sc-help-list">
      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Что нового</div>
          <div class="sc-sub-desc">Список изменений и новых функций текущей версии</div>
        </div>
        <button type="button" class="btn-sm" onclick={onOpenWhatsNew}>
          <Sparkles size={12} />
          <span>Открыть</span>
        </button>
      </div>

      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Проверка сети</div>
          <div class="sc-sub-desc">Покажет пинг до серверов Яндекс Музыки и DoH</div>
        </div>
        <button
          type="button"
          class="btn-sm"
          onclick={() => {
            settingsTab = 'advanced';
            advancedTab = 'network';
            void handleRunNetCheck();
          }}
        >
          <Globe size={12} />
          <span>Открыть</span>
        </button>
      </div>

      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Обучение приложению</div>
          <div class="sc-sub-desc">Краткий гид по интерфейсу и основным фичам Flowly</div>
        </div>
        <button type="button" class="btn-sm" onclick={onOpenGuide}>
          <Info size={12} />
          <span>Открыть</span>
        </button>
      </div>

      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Telegram-канал</div>
          <div class="sc-sub-desc">Новости приложения, обновления и посты о разработке</div>
        </div>
        <button type="button" class="btn-sm" onclick={() => api.openExternalUrl('https://t.me/whoisquicky')}>
          <ExternalLink size={12} />
          <span>Перейти</span>
        </button>
      </div>

      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Сообщить об ошибке</div>
          <div class="sc-sub-desc">Скопирует версию и статус источников без токенов для баг-репорта</div>
        </div>
        <div class="bug-report-actions">
          <button type="button" class="btn-sm" onclick={copyBugReport}>
            {#if bugReportCopied}
              <Check size={12} />
              <span>Скопировано</span>
            {:else}
              <Copy size={12} />
              <span>Отчёт</span>
            {/if}
          </button>
          <button type="button" class="btn-sm" onclick={() => api.openExternalUrl(SUPPORT_LINKS.issues)}>
            <Bug size={12} />
            <span>GitHub</span>
          </button>
        </div>
      </div>
    </div>
  </div>

  <!-- Поддержка разработки и VIP -->
  <div class="service-card">
    <div class="support-card-head">
      <div class="support-title-wrap">
        <Heart size={15} />
        <span>Поддержать разработку и VIP</span>
      </div>
      {#if isSupporterVip}
        <span class="support-vip-pill">
          <Crown size={12} />
          <span>VIP активен</span>
        </span>
      {/if}
    </div>
    <p class="sc-sub-desc support-lead">
      Весь базовый функционал Flowly бесплатный. Подписка на Boosty или разовый донат помогают оплачивать серверы и ускоряют выход обновлений.
    </p>
    <ul class="support-perks">
      <li>Значок <strong>VIP</strong> в профиле и комнатах «Слушать вместе»</li>
      <li>Ранний доступ к новым фичам и приоритетная поддержка</li>
      <li>Облачная синхронизация настроек и плейлистов в аккаунте Flowly</li>
    </ul>
    <div class="sc-help-list">
      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">Boosty (подписка с VIP-бонусами)</div>
          <div class="sc-sub-desc">Ежемесячная поддержка и доступ к VIP-возможностям</div>
        </div>
        <button type="button" class="btn-sm" onclick={() => api.openExternalUrl(SUPPORT_LINKS.boosty)}>
          <ExternalLink size={12} />
          <span>Открыть</span>
        </button>
      </div>
      <div class="sc-help-row">
        <div>
          <div class="sc-help-title">DonationAlerts (разовый донат)</div>
          <div class="sc-sub-desc">Поддержать проект любой суммой без подписки</div>
        </div>
        <button type="button" class="btn-sm" onclick={() => api.openExternalUrl(SUPPORT_LINKS.donationAlerts)}>
          <ExternalLink size={12} />
          <span>Перейти</span>
        </button>
      </div>
    </div>
  </div>

  <!-- Зал славы -->
  <div class="service-card">
    <div class="support-card-head">
      <div class="support-title-wrap">
        <Crown size={15} />
        <span>Зал славы</span>
      </div>
      <span class="sc-sub-desc">Тестеры и саппортеры</span>
    </div>
    <div class="hall-list">
      {#each hallOfFame as person}
        <div class="hall-chip">
          <span class="hall-name">{person.name}</span>
          <span class="hall-role">{person.role}</span>
        </div>
      {/each}
    </div>
  </div>

  <!-- Правовая информация -->
  <div class="service-card">
    <div class="about-settings-legal">
      <div class="about-settings-legal-head">
        <Shield size={14} />
        <span>Правовая информация и отказ от ответственности</span>
      </div>
      <p>
        Flowly является независимым неофициальным клиентским интерфейсом (wrapper/player) и не связан с ООО «Яндекс».
      </p>
      <p>
        Приложение не размещает и не распространяет защищённые авторским правом аудиофайлы. Воспроизведение осуществляется исключительно через авторизованные сессии или из локальных файлов пользователя.
      </p>
    </div>
  </div>
  {/if}
  </div>
</section>

<style>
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
    color: var(--on-accent, #ffffff);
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
    color: var(--accent-text, var(--accent));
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
    background: rgba(255, 255, 255, 0.08);
    border-color: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
  }

  .s-nav-btn.active :global(svg) {
    color: var(--accent);
  }

  .settings-content-head {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 4px;
  }

  .settings-head-icon {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.045);
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: var(--accent);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .about-card-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .sc-icon-box {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .sc-sub-desc {
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .about-ver-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 0;
  }

  .about-ver-num {
    font-size: 20px;
    font-weight: 800;
    color: var(--text-primary);
    letter-spacing: -0.02em;
    margin-top: 2px;
  }

  .about-ver-right {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }

  .about-status-ok {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent);
  }

  .sc-help-list {
    display: flex;
    flex-direction: column;
  }

  .sc-help-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.055);
  }

  .sc-help-row:first-child {
    padding-top: 4px;
  }

  .sc-help-row:last-child {
    border-bottom: none;
    padding-bottom: 2px;
  }

  .sc-help-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .s-nav-empty {
    padding: 10px 12px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .cache-total-pill {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
  }

  .cache-bar-track {
    height: 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }

  .cache-bar-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
    transition: width 220ms ease;
  }

  .cache-rows {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cache-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 2px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .cache-row:last-child {
    border-bottom: none;
  }

  .cache-row-left {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }

  .cache-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }

  .cache-dot.audio {
    background: var(--accent);
  }

  .cache-dot.meta {
    background: color-mix(in srgb, var(--accent) 45%, #fff);
  }

  .cache-row-right {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }

  .cache-size {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .cache-trash-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 4px;
    border-radius: 6px;
    display: grid;
    place-items: center;
  }

  .cache-trash-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
    color: #fb7185;
  }

  .cache-trash-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .cache-slider-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .cache-slider-wrap input[type='range'] {
    width: 100%;
    cursor: pointer;
  }

  .cache-slider-labels {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-muted);
  }

  .s-nav-gap {
    height: 1px;
    margin: 6px 8px;
    background: var(--border-subtle);
  }

  .adv-subtabs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.07);
    margin-bottom: 12px;
    width: fit-content;
  }

  .adv-subtab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border: none;
    border-radius: 9px;
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .adv-subtab:hover:not(.active) {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .adv-subtab.active {
    background: rgba(255, 255, 255, 0.11);
    color: var(--text-primary);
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

  .sc-card,
  .service-card {
    animation: cardIn 210ms cubic-bezier(0.22, 1, 0.36, 1);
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
    background: rgba(255, 255, 255, 0.024);
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-radius: 16px;
    padding: 18px 20px;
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
    color: var(--accent-text, var(--accent));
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

  .doh-body-off {
    opacity: 0.48;
    transition: opacity 0.18s ease;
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
    border-color: color-mix(in srgb, var(--accent) 65%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.03));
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
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: var(--glass-pill-bg);
    box-shadow: var(--glass-highlight);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.14s ease;
  }

  .src-toggle-pill.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent, #ffffff);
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
    color: var(--accent-text, var(--accent));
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

  /* SoundCloud-Desktop Card / Row / Segmented Primitives */
  .search-results-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(255, 255, 255, 0.03);
    max-height: 220px;
    overflow-y: auto;
    animation: fadeDown 160ms ease-out;
  }

  .search-result-btn {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    width: 100%;
    padding: 7px 9px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background-color 0.14s;
  }

  .search-result-btn:hover {
    background: rgba(255, 255, 255, 0.07);
  }

  .sr-title {
    font-size: 12px;
    font-weight: 600;
  }

  .sr-path {
    font-size: 10.5px;
    color: var(--text-muted);
  }
  .sc-card {
    padding: 0 !important;
    gap: 0 !important;
  }

  .sc-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 60px;
    padding: 12px 16px;
  }

  .sc-card-body {
    border-top: 1px solid rgba(255, 255, 255, 0.065);
    padding: 2px 16px;
  }

  .sc-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 54px;
    padding: 11px 0;
  }

  .sc-row + .sc-row {
    border-top: 1px solid rgba(255, 255, 255, 0.065);
  }

  .sc-row-compact {
    min-height: 42px;
    padding: 8px 0;
  }

  .sc-row-stacked {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }

  .sc-row-disabled {
    opacity: 0.42;
    pointer-events: none;
  }

  .sc-row-info {
    min-width: 0;
    flex: 1;
  }

  .sc-row-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .sc-row-desc {
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.38;
    color: var(--text-muted);
  }

  .sc-stack-content {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sc-seg {
    display: inline-grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: 2px;
    padding: 2px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.05);
    flex-shrink: 0;
  }

  .sc-seg-full {
    width: 100%;
  }

  .sc-seg-wrap {
    display: flex;
    flex-wrap: wrap;
    width: 100%;
  }

  .sc-seg-item {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 28px;
    padding: 0 12px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: color 0.15s, background-color 0.15s;
  }

  .sc-seg-item:hover {
    color: var(--text-primary);
  }

  .sc-seg-item[data-active='true'] {
    background: rgba(255, 255, 255, 0.13);
    color: var(--text-primary);
  }

  .sc-well {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.045);
  }

  .sc-well-dot,
  .sc-status-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #23a55a;
    flex-shrink: 0;
  }

  .sc-well-text {
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .sc-well-text strong {
    font-weight: 600;
    color: var(--text-primary);
  }

  .sc-conn-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .sc-conn-text {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .support-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
  }

  .support-title-wrap {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .support-vip-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: #2dd4bf;
    background: rgba(45, 212, 191, 0.16);
    border: 1px solid rgba(45, 212, 191, 0.35);
  }

  .support-lead {
    margin: 0 0 8px;
    line-height: 1.45;
  }

  .support-perks {
    margin: 0 0 12px;
    padding-left: 18px;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .bug-report-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .hall-list {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }

  .hall-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-elevated, rgba(255, 255, 255, 0.05));
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.08));
    font-size: 12px;
  }

  .hall-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .hall-role {
    font-size: 11px;
    color: var(--text-muted);
  }
</style>
