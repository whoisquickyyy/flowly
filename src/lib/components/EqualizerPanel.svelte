<script lang="ts">
  import { Sliders, RotateCcw, Sparkles, Waves, Volume2, Disc, Plus, Trash2, Download, Upload, Copy, Check, Headphones, Search, Gauge } from 'lucide-svelte';
  import {
    loadAutoEqIndex,
    searchAutoEq,
    fetchAutoEqProfile,
    getActiveAutoEq,
    setActiveAutoEq,
    getSavedAutoEqList,
    removeSavedAutoEq,
    refreshActiveAutoEqForDevice,
    type AutoEqEntry,
    type AutoEqProfile,
  } from '../autoeq';
  import SpectrumVisualizer from './SpectrumVisualizer.svelte';
  import RadixSlider from './ui/RadixSlider.svelte';
  import RadixSwitch from './ui/RadixSwitch.svelte';
  import RadixSelect from './ui/RadixSelect.svelte';
  import { detectDefaultUiLang } from '../changelogParser';
  import type {
    AudioEffectsConfig,
    AutoMixTimelineMode,
    CrossfadeCurve,
    MixConfig,
    MixPreset,
    VibePreset,
  } from '../types';

  interface Props {
    effects: AudioEffectsConfig;
    mix: MixConfig;
    isPlaying: boolean;
    accentColor: string;
    powerSave?: boolean;
    vibeMode?: VibePreset;
    vibeEffective?: 'off' | 'slowed' | 'nightcore';
    vibeRate?: number;
    onChange: (next: AudioEffectsConfig) => Promise<void>;
    onMixChange: (next: MixConfig) => void;
    onVibeChange?: (mode: VibePreset, rate?: number) => void;
  }

  let {
    effects,
    mix,
    isPlaying,
    accentColor,
    powerSave = false,
    vibeMode = 'off',
    vibeEffective = 'off',
    vibeRate = 1,
    onChange,
    onMixChange,
    onVibeChange = () => {},
  }: Props = $props();

  const mixModes: { id: MixPreset; label: string; desc: string }[] = [
    {
      id: 'auto',
      label: 'Авто',
      desc: 'Сам выбирает момент (старт на бите) и эффект: Beatmatch / Rise / Muffle — по темпу и тональности',
    },
    { id: 'fade', label: 'Кроссфейд', desc: 'Ручной режим: ваша кривая и длительность, без авто-эффектов' },
  ];

  const curveOptions: { value: CrossfadeCurve; label: string }[] = [
    { value: 'equal-power', label: 'Плавный (Equal Power)' },
    { value: 's-curve', label: 'Естественный (S-Curve)' },
    { value: 'linear', label: 'Резкий (Linear)' },
  ];

  const isEn = detectDefaultUiLang() === 'en';
  const tr = (ru: string, en: string) => (isEn ? en : ru);
  const isDevBuild = Boolean((import.meta as unknown as { env?: { DEV?: boolean } }).env?.DEV);

  let automixTimelineMode = $state<AutoMixTimelineMode>(
    typeof localStorage !== 'undefined' &&
      (localStorage.getItem('flowly_automix_timeline_mode') === 'Classic' ||
        localStorage.getItem('flowly_automix_timeline_mode') === 'DjMix')
      ? (localStorage.getItem('flowly_automix_timeline_mode') as AutoMixTimelineMode)
      : 'Intelligent'
  );
  let automixIndicatorEnabled = $state<boolean>(
    typeof localStorage !== 'undefined'
      ? localStorage.getItem('flowly_automix_indicator') !== null
        ? localStorage.getItem('flowly_automix_indicator') === '1'
        : isDevBuild
      : isDevBuild
  );

  function setAutomixTimelineMode(mode: AutoMixTimelineMode) {
    automixTimelineMode = mode;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_automix_timeline_mode', mode);
    }
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('flowly:automix-timeline-changed', { detail: mode }));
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

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onTm = (ev: Event) => {
      const m = (ev as CustomEvent<AutoMixTimelineMode>).detail;
      if (m === 'Classic' || m === 'Intelligent' || m === 'DjMix') automixTimelineMode = m;
    };
    const onInd = (ev: Event) => {
      automixIndicatorEnabled = Boolean((ev as CustomEvent<boolean>).detail);
    };
    window.addEventListener('flowly:automix-timeline-changed', onTm);
    window.addEventListener('flowly:automix-indicator-changed', onInd);
    return () => {
      window.removeEventListener('flowly:automix-timeline-changed', onTm);
      window.removeEventListener('flowly:automix-indicator-changed', onInd);
    };
  });

  const bandFreqs = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
  const bandLabels = ['32', '64', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];

  const builtInPresets: Record<string, number[]> = {
    Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    'Bass Boost': [7.5, 6.5, 5.0, 2.5, 0.5, 0, 0.5, 1.5, 2.0, 2.0],
    'Bass Destroyer': [12, 12, 10, 7, 3, 0, -2, -4, -4, -5],
    'Treble Boost': [0, 0, 0, 0, 0, 0, 2, 4, 5, 6],
    Electronic: [5.5, 4.5, 2.0, 0, -1.5, 1.5, 3.0, 4.5, 5.5, 6.0],
    'Lo-Fi': [4.0, 3.5, 2.0, 1.0, 0.5, -1.0, -2.5, -4.0, -5.5, -6.5],
    Vocal: [-2.0, -1.5, -0.5, 2.0, 4.5, 5.5, 4.5, 2.5, 0.5, -1.0],
    Rock: [5.0, 3.5, 1.5, -1.0, -1.5, 0.5, 3.0, 4.5, 5.0, 4.5],
    Classical: [0, 0, 0, 0, 0, 0, -2, -3, -3, -4],
    Loudness: [5, 4, 1, 0, -1, 0, -1, 0, 3, 4],
    'V-Shape': [5, 3, 1, -1, -3, -3, -1, 1, 3, 5],
    Gaming: [2.5, 3.0, 0.5, -2.0, -1.5, 1.0, 3.5, 4.5, 3.0, 1.5],
    'Late Night': [3.0, 2.0, 0.5, -1.0, -1.0, 0, 1.0, 1.5, 0.5, -1.0],
  };

  let transferMode = $state<'import' | 'export' | null>(null);
  let transferText = $state('');
  let transferMsg = $state('');
  let copiedApo = $state(false);
  let draggingBand = $state<number | null>(null);
  let curveSvgEl = $state<SVGSVGElement | undefined>(undefined);

  // AutoEQ (4000+ профилей наушников и IEM)
  let autoEqQuery = $state('');
  let autoEqIndex = $state<AutoEqEntry[]>([]);
  let autoEqLoadingIndex = $state(false);
  let autoEqApplying = $state<string | null>(null);
  let autoEqStatus = $state('');
  let activeAutoEq = $state<AutoEqProfile | null>(getActiveAutoEq());
  let savedAutoEqs = $state<AutoEqProfile[]>(getSavedAutoEqList());

  $effect(() => {
    if (typeof window === 'undefined') return;
    const onDev = (ev: Event) => {
      const devId = (ev as CustomEvent<string>).detail || 'default';
      activeAutoEq = refreshActiveAutoEqForDevice(devId);
    };
    window.addEventListener('flowly:output-device-changed', onDev);
    return () => window.removeEventListener('flowly:output-device-changed', onDev);
  });
  const autoEqResults = $derived(
    autoEqQuery.trim().length >= 2 && autoEqIndex.length > 0
      ? searchAutoEq(autoEqIndex, autoEqQuery, 12)
      : [],
  );

  async function ensureAutoEqIndex() {
    if (autoEqIndex.length > 0 || autoEqLoadingIndex) return;
    autoEqLoadingIndex = true;
    autoEqStatus = '';
    try {
      autoEqIndex = await loadAutoEqIndex();
    } catch (e) {
      autoEqStatus = e instanceof Error ? e.message : 'Не удалось загрузить базу AutoEQ';
    } finally {
      autoEqLoadingIndex = false;
    }
  }

  async function applyAutoEq(entry: AutoEqEntry) {
    autoEqApplying = entry.path;
    autoEqStatus = '';
    try {
      const prof = await fetchAutoEqProfile(entry);
      setActiveAutoEq(prof);
      activeAutoEq = prof;
      savedAutoEqs = getSavedAutoEqList();
      await onChange({
        ...effects,
        eq_enabled: true,
      });
      autoEqStatus = `Калибровка ${prof.name} (${entry.source}) активна — любой пресет теперь накладывается поверх`;
      autoEqQuery = '';
    } catch (e) {
      autoEqStatus = e instanceof Error ? e.message : 'Ошибка загрузки профиля';
    } finally {
      autoEqApplying = null;
    }
  }

  async function selectSavedAutoEq(prof: AutoEqProfile) {
    setActiveAutoEq(prof);
    activeAutoEq = prof;
    autoEqStatus = '';
    await onChange({
      ...effects,
      eq_enabled: true,
    });
  }

  async function deleteSavedAutoEq(name: string) {
    savedAutoEqs = removeSavedAutoEq(name);
    if (activeAutoEq?.name === name) {
      await clearAutoEq();
    }
  }

  async function clearAutoEq() {
    setActiveAutoEq(null);
    activeAutoEq = null;
    autoEqStatus = '';
    await onChange({ ...effects });
  }

  function exportApoText(): string {
    const preamp = (effects.preamp_db ?? 0).toFixed(1);
    const lines = [`Preamp: ${preamp} dB`];
    effects.bands.forEach((db, i) => {
      lines.push(`Filter ${i + 1}: ON PK Fc ${bandFreqs[i]} Hz Gain ${db.toFixed(1)} dB Q 1.41`);
    });
    return lines.join('\n');
  }

  function openExport() {
    if (transferMode === 'export') {
      transferMode = null;
      return;
    }
    transferText = exportApoText();
    transferMsg = '';
    transferMode = 'export';
  }

  function openImport() {
    if (transferMode === 'import') {
      transferMode = null;
      return;
    }
    transferText = '';
    transferMsg = '';
    transferMode = 'import';
  }

  async function copyExport() {
    try {
      await navigator.clipboard.writeText(transferText);
      copiedApo = true;
      setTimeout(() => (copiedApo = false), 1500);
    } catch {
      // ignore
    }
  }

  function applyImportedApo() {
    const raw = transferText.trim();
    if (!raw) return;
    const nextBands = [...effects.bands];
    let nextPreamp = effects.preamp_db ?? 0;
    let matched = 0;

    const preampMatch = raw.match(/Preamp:\s*(-?\d+(?:\.\d+)?)\s*dB/i);
    if (preampMatch) {
      nextPreamp = Math.max(-24, Math.min(6, Math.round(Number(preampMatch[1]) * 2) / 2));
    }

    // Equalizer APO Filter lines: Filter N: ON PK Fc 1000 Hz Gain 3.5 dB ...
    const filterRe = /Fc\s+(\d+(?:\.\d+)?)\s*Hz.*?Gain\s+(-?\d+(?:\.\d+)?)\s*dB/gi;
    let m: RegExpExecArray | null;
    while ((m = filterRe.exec(raw)) !== null) {
      const freq = Number(m[1]);
      const gain = Math.max(-12, Math.min(12, Math.round(Number(m[2]) * 2) / 2));
      let bestIdx = 0;
      let bestDiff = Infinity;
      bandFreqs.forEach((bf, idx) => {
        const d = Math.abs(Math.log2(freq / bf));
        if (d < bestDiff) {
          bestDiff = d;
          bestIdx = idx;
        }
      });
      nextBands[bestIdx] = gain;
      matched++;
    }

    // GraphicEQ fallback: GraphicEQ: 32 -2; 64 1.5; ...
    if (matched === 0) {
      const pairRe = /(\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g;
      while ((m = pairRe.exec(raw)) !== null) {
        const freq = Number(m[1]);
        const gain = Math.max(-12, Math.min(12, Math.round(Number(m[2]) * 2) / 2));
        let bestIdx = 0;
        let bestDiff = Infinity;
        bandFreqs.forEach((bf, idx) => {
          const d = Math.abs(Math.log2(freq / bf));
          if (d < bestDiff) {
            bestDiff = d;
            bestIdx = idx;
          }
        });
        nextBands[bestIdx] = gain;
        matched++;
      }
    }

    if (matched === 0 && !preampMatch) {
      transferMsg = 'Не удалось распознать формат Equalizer APO или GraphicEQ.';
      return;
    }

    update({ bands: nextBands, preamp_db: nextPreamp, preset: 'Custom', eq_enabled: true });
    transferMode = null;
    transferMsg = '';
  }

  function updateBandFromSvgPointer(e: PointerEvent, bandIdx: number) {
    if (!curveSvgEl || !effects.eq_enabled) return;
    const rect = curveSvgEl.getBoundingClientRect();
    const relY = Math.max(12, Math.min(rect.height - 12, e.clientY - rect.top));
    const norm = (relY - 12) / Math.max(1, rect.height - 24);
    const db = Math.max(-12, Math.min(12, Math.round((12 - norm * 24) * 2) / 2));
    setBand(bandIdx, db);
  }

  let customPresets = $state<Record<string, number[]>>(
    (() => {
      try {
        const raw = typeof localStorage !== 'undefined' ? localStorage.getItem('flowly_custom_eq_presets') : null;
        return raw ? JSON.parse(raw) : {};
      } catch {
        return {};
      }
    })()
  );
  let newPresetName = $state('');

  const allPresets = $derived({ ...builtInPresets, ...customPresets });

  function saveCustomPresets(next: Record<string, number[]>) {
    customPresets = next;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('flowly_custom_eq_presets', JSON.stringify(next));
    }
  }

  function handleSavePreset() {
    const name = newPresetName.trim();
    if (!name || builtInPresets[name]) return;
    saveCustomPresets({ ...customPresets, [name]: [...effects.bands] });
    newPresetName = '';
    update({ preset: name, eq_enabled: true });
  }

  function handleDeletePreset(name: string) {
    const copy = { ...customPresets };
    delete copy[name];
    saveCustomPresets(copy);
    if (effects.preset === name) {
      update({ preset: 'Custom' });
    }
  }

  function update(patch: Partial<AudioEffectsConfig>) {
    onChange({ ...effects, ...patch });
  }

  function setBand(idx: number, val: number) {
    const nextBands = [...effects.bands];
    nextBands[idx] = val;
    update({ bands: nextBands, preset: 'Custom' });
  }

  function applyPreset(name: string) {
    const curve = allPresets[name];
    if (!curve) return;
    update({ preset: name, bands: [...curve], eq_enabled: true });
  }

  const svgPoints = $derived.by(() => {
    const w = 600;
    const h = 140;
    const step = w / 9;
    return effects.bands.map((db, i) => {
      const x = i * step;
      const norm = (12 - db) / 24;
      const y = 12 + norm * (h - 24);
      return [x, y] as const;
    });
  });

  const svgPath = $derived.by(() => {
    return svgPoints
      .map(([x, y], i) => {
        if (i === 0) return `M ${x} ${y}`;
        const [px, py] = svgPoints[i - 1];
        const cx = (px + x) / 2;
        return `C ${cx} ${py}, ${cx} ${y}, ${x} ${y}`;
      })
      .join(' ');
  });

  const svgAreaPath = $derived(`${svgPath} L 600 140 L 0 140 Z`);
</script>

<section class="eq-page">
  <div class="top-row">
    <div class="title-block">
      <div class="eq-icon">
        <Sliders size={20} />
      </div>
      <div>
        <h2>Эквалайзер и DSP-обработка</h2>
        <p>10-полосный параметрический фильтр, плавный кроссфейд и расширение стереосцены</p>
      </div>
    </div>

    <div class="top-actions">
      <button type="button" class="reset-btn" class:active-apo={transferMode === 'import'} onclick={openImport}>
        <Upload size={13} />
        <span>Импорт APO</span>
      </button>
      <button type="button" class="reset-btn" class:active-apo={transferMode === 'export'} onclick={openExport}>
        <Download size={13} />
        <span>Экспорт APO</span>
      </button>
      <button
        class="toggle-pill"
        class:active={effects.eq_enabled}
        onclick={() => update({ eq_enabled: !effects.eq_enabled })}
      >
        <span>{effects.eq_enabled ? 'EQ Включён' : 'EQ Выключен'}</span>
      </button>

      <button class="reset-btn" onclick={() => update({ preset: 'Flat', bands: [...builtInPresets.Flat], preamp_db: 0, eq_enabled: true })}>
        <RotateCcw size={14} />
        <span>Сброс</span>
      </button>
    </div>
  </div>

  <!-- Живой спектр -->
  <div class="spectrum-card">
    <div class="spectrum-head">
      <span>Живой спектр (FFT)</span>
      <span class="preset-badge">{effects.preset}</span>
    </div>
    {#if powerSave}
      <div class="spectrum-power-save">Спектр отключён в режиме экономии</div>
    {:else}
      <SpectrumVisualizer
        {isPlaying}
        {accentColor}
        bands={effects.bands}
        eqEnabled={effects.eq_enabled}
        height={64}
      />
    {/if}
  </div>

  <!-- AutoEQ (4000+ профилей наушников) -->
  <div class="autoeq-card">
    <div class="autoeq-head">
      <div class="autoeq-title">
        <Headphones size={15} />
        <span>AutoEQ — калибровка под ваши наушники</span>
      </div>
      {#if autoEqIndex.length > 0}
        <span class="autoeq-count">{autoEqIndex.length} профилей</span>
      {/if}
    </div>
    <div class="autoeq-search-row">
      <Search size={14} />
      <input
        type="text"
        bind:value={autoEqQuery}
        onfocus={ensureAutoEqIndex}
        placeholder="Модель наушников или IEM (AirPods Pro 2, WH-1000XM5, HD 600...)"
      />
      {#if autoEqLoadingIndex}
        <span class="autoeq-busy">Загрузка базы...</span>
      {/if}
    </div>
    {#if autoEqResults.length > 0}
      <div class="autoeq-results">
        {#each autoEqResults as item (`${item.path}-${item.name}`)}
          <button
            type="button"
            class="autoeq-item"
            disabled={autoEqApplying !== null}
            onclick={() => applyAutoEq(item)}
          >
            <span class="autoeq-item-name">{item.name}</span>
            <span class="autoeq-item-src">
              {autoEqApplying === item.path ? 'Загрузка...' : item.source}
            </span>
          </button>
        {/each}
      </div>
    {/if}
    {#if savedAutoEqs.length > 0}
      <div class="autoeq-saved-row">
        <button
          type="button"
          class="autoeq-saved-chip"
          class:active={activeAutoEq === null}
          onclick={clearAutoEq}
          title="Без калибровки (колонки / обычный звук)"
        >
          <span>Без калибровки</span>
        </button>
        {#each savedAutoEqs as prof (prof.name)}
          <div class="autoeq-saved-pill" class:active={activeAutoEq?.name === prof.name}>
            <button
              type="button"
              class="autoeq-saved-btn"
              onclick={() => selectSavedAutoEq(prof)}
              title={`Переключиться на ${prof.name} (Preamp ${prof.preampDb} dB)`}
            >
              <span>{prof.name}</span>
            </button>
            <button
              type="button"
              class="autoeq-saved-del"
              onclick={() => deleteSavedAutoEq(prof.name)}
              title="Удалить из сохранённых"
              aria-label={`Удалить ${prof.name}`}
            >
              ×
            </button>
          </div>
        {/each}
      </div>
    {/if}
    {#if activeAutoEq}
      <div class="autoeq-active">
        <span class="autoeq-active-text">
          Активно: <strong>{activeAutoEq.name}</strong> (Preamp {activeAutoEq.preampDb} dB) — пресеты ниже работают поверх
        </span>
        <button type="button" class="autoeq-clear" onclick={clearAutoEq}>Убрать</button>
      </div>
    {/if}
    {#if autoEqStatus}
      <div class="autoeq-status">{autoEqStatus}</div>
    {/if}
  </div>

  <!-- Пресеты -->
  <div class="presets-bar">
    {#each Object.keys(allPresets) as name (name)}
      <div class="preset-item">
        <button
          class="preset-chip"
          class:active={effects.preset === name}
          onclick={() => applyPreset(name)}
        >
          {name}
        </button>
        {#if customPresets[name]}
          <button
            type="button"
            class="preset-del"
            onclick={() => handleDeletePreset(name)}
            title="Удалить пресет"
            aria-label="Удалить пресет"
          >
            <Trash2 size={11} />
          </button>
        {/if}
      </div>
    {/each}

    <form
      class="save-preset-form"
      onsubmit={(e) => {
        e.preventDefault();
        handleSavePreset();
      }}
    >
      <input
        type="text"
        bind:value={newPresetName}
        placeholder="Новый пресет..."
        maxlength="24"
      />
      <button type="submit" class="save-preset-btn" title="Сохранить текущие настройки">
        <Plus size={13} />
        <span>Сохранить</span>
      </button>
    </form>
  </div>

  <!-- Импорт / Экспорт Equalizer APO -->
  {#if transferMode}
    <div class="apo-card">
      <div class="apo-head">
        <span>{transferMode === 'export' ? 'Экспорт в формат Equalizer APO' : 'Импорт Equalizer APO / GraphicEQ'}</span>
        {#if transferMode === 'export'}
          <button type="button" class="reset-btn" onclick={copyExport}>
            {#if copiedApo}<Check size={13} /><span>Скопировано</span>{:else}<Copy size={13} /><span>Копировать</span>{/if}
          </button>
        {:else}
          <button type="button" class="save-preset-btn" onclick={applyImportedApo}>Применить</button>
        {/if}
      </div>
      <textarea
        class="apo-area"
        rows="4"
        readonly={transferMode === 'export'}
        bind:value={transferText}
        placeholder="Вставьте строки Equalizer APO (Preamp / Filter ...) или GraphicEQ..."
      ></textarea>
      {#if transferMsg}<div class="apo-err">{transferMsg}</div>{/if}
    </div>
  {/if}

  <!-- 10-полосный эквалайзер + Preamp + интерактивная кривая -->
  <div class="eq-board-wrap" class:disabled={!effects.eq_enabled}>
    <div class="preamp-col">
      <span class="db-val">{(effects.preamp_db ?? 0) > 0 ? `+${(effects.preamp_db ?? 0).toFixed(1)}` : (effects.preamp_db ?? 0).toFixed(1)}</span>
      <div class="v-slider-wrap">
        <RadixSlider
          value={effects.preamp_db ?? 0}
          min={-24}
          max={6}
          step={0.5}
          orientation="vertical"
          disabled={!effects.eq_enabled}
          ariaLabel="Preamp"
          onValueChange={(v) => update({ preamp_db: v })}
        />
      </div>
      <span class="freq-lbl">PRE</span>
    </div>

    <div class="eq-board">
      <div
        class="curve-wrap"
        role="presentation"
        onpointermove={(e) => {
          if (draggingBand !== null) updateBandFromSvgPointer(e, draggingBand);
        }}
        onpointerup={() => (draggingBand = null)}
        onpointerleave={() => (draggingBand = null)}
      >
        <svg
          bind:this={curveSvgEl}
          class="curve-svg"
          viewBox="0 0 600 140"
          preserveAspectRatio="none"
          role="presentation"
        >
          <defs>
            <linearGradient id="eqAreaGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color={accentColor} stop-opacity="0.24" />
              <stop offset="100%" stop-color={accentColor} stop-opacity="0.0" />
            </linearGradient>
          </defs>
          <line x1="0" y1="70" x2="600" y2="70" stroke="rgba(255,240,236,0.1)" stroke-dasharray="4 4" vector-effect="non-scaling-stroke" />
          <path d={svgAreaPath} fill="url(#eqAreaGrad)" />
          <path d={svgPath} fill="none" stroke={accentColor} stroke-width="2.2" opacity="0.92" vector-effect="non-scaling-stroke" />
        </svg>

        {#each svgPoints as [cx, cy], idx (idx)}
          <button
            type="button"
            class="curve-dot-btn"
            class:dragging={draggingBand === idx}
            style={`left: ${(cx / 600) * 100}%; top: ${(cy / 140) * 100}%; --dot-accent: ${accentColor}`}
            role="slider"
            aria-label={`Кривая ${bandLabels[idx]} Гц`}
            aria-valuemin={-12}
            aria-valuemax={12}
            aria-valuenow={effects.bands[idx]}
            onpointerdown={(e) => {
              e.stopPropagation();
              draggingBand = idx;
              (e.currentTarget as Element).setPointerCapture(e.pointerId);
              updateBandFromSvgPointer(e, idx);
            }}
          ></button>
        {/each}
      </div>

      <div class="sliders-grid">
        {#each effects.bands as val, idx (idx)}
          <div class="band-col">
            <span class="db-val">{val > 0 ? `+${val.toFixed(1)}` : val.toFixed(1)}</span>
            <div class="v-slider-wrap">
              <RadixSlider
                value={val}
                min={-12}
                max={12}
                step={0.5}
                orientation="vertical"
                disabled={!effects.eq_enabled}
                ariaLabel={`Полоса ${bandLabels[idx]}`}
                onValueChange={(v) => setBand(idx, v)}
              />
            </div>
            <span class="freq-lbl">{bandLabels[idx]}</span>
          </div>
        {/each}
      </div>
    </div>
  </div>

  <!-- Инструмент Mix (Auto-Mix / Ручной) -->
  <div class="mix-card">
    <div class="mix-head">
      <div class="mix-title-block">
        <div class="feat-title">
          <Disc size={16} />
          <span>Mix & Auto-Mix переходы</span>
        </div>
        <span class="mix-subtitle">Авто-DJ сам выбирает момент и эффект перехода; Кроссфейд — ручной режим с вашей кривой</span>
      </div>
      <div class="mix-switch-wrap">
        <span class="mix-state-lbl">{mix.enabled ? 'Вкл' : 'Выкл'}</span>
        <RadixSwitch
          checked={mix.enabled}
          ariaLabel="Включить Mix & Auto-Mix"
          onCheckedChange={(v) => onMixChange({ ...mix, enabled: v })}
        />
      </div>
    </div>

    {#if mix.enabled}
      <div class="mix-presets-row">
        {#each mixModes as mp (mp.id)}
          <button
            type="button"
            class="mix-preset-btn"
            class:active={mix.preset === mp.id}
            onclick={() => onMixChange({ ...mix, preset: mp.id })}
          >
            <span class="mp-name">{mp.label}</span>
            <span class="mp-desc">{mp.desc}</span>
          </button>
        {/each}
      </div>

      <div class="mix-setting-row">
        <div class="mix-setting-info">
          <span class="rg-lbl">Кривая кроссфейда</span>
          <span class="mix-setting-hint">{mix.preset === 'auto' ? 'Подбирается алгоритмом вместе с эффектом' : 'Характер затухания и нарастания громкости'}</span>
        </div>
        <div style="min-width: 220px;" class:mix-disabled={mix.preset === 'auto'}>
          <RadixSelect
            value={mix.curve}
            options={curveOptions}
            disabled={mix.preset === 'auto'}
            onValueChange={(v) => onMixChange({ ...mix, curve: v as CrossfadeCurve })}
          />
        </div>
      </div>

      <div class="mix-slider" class:mix-disabled={mix.preset === 'auto'}>
        <span>{mix.preset === 'auto' ? 'Базовая длительность (алгоритм подстроит):' : 'Длительность перехода:'} <b>{mix.durationSec} сек</b></span>
        <RadixSlider
          value={mix.durationSec}
          min={1}
          max={12}
          step={1}
          disabled={mix.preset === 'auto'}
          ariaLabel="Длительность перехода"
          onValueChange={(v) => onMixChange({ ...mix, durationSec: v })}
        />
      </div>

      <div class="mix-setting-row">
        <div class="mix-setting-info">
          <span class="rg-lbl">{tr('Стиль AutoMix', 'AutoMix Style')}</span>
          <span class="mix-setting-hint">{tr('Алгоритм подбора точек входа/выхода и эффектов', 'Transition timing and FX selection strategy')}</span>
        </div>
        <div class="eq-seg-group" role="radiogroup" aria-label={tr('Стиль AutoMix', 'AutoMix Style')}>
          {#each ['Classic', 'Intelligent', 'DjMix'] as const as tm}
            <button
              type="button"
              class="eq-seg-btn"
              class:active={automixTimelineMode === tm}
              onclick={() => setAutomixTimelineMode(tm)}
            >
              {tm === 'DjMix' ? 'DJ Mix' : tm}
            </button>
          {/each}
        </div>
      </div>

      <div class="mix-setting-row">
        <div class="mix-setting-info">
          <span class="rg-lbl">{tr('Индикатор AutoMix в плеере', 'AutoMix Player Indicator')}</span>
          <span class="mix-setting-hint">{tr('Показывать метку будущего перехода на полосе прогресса', 'Show upcoming transition marker on the progress bar')}</span>
        </div>
        <RadixSwitch
          checked={automixIndicatorEnabled}
          ariaLabel={tr('Индикатор AutoMix в плеере', 'AutoMix Player Indicator')}
          onCheckedChange={toggleAutomixIndicator}
        />
      </div>
    {/if}

      </div>

  <!-- Дополнительные фишки -->
  <div class="features-grid">
    <div class="feat-card">
      <div class="feat-top">
        <div class="feat-title">
          <Waves size={16} />
          <span>Bass Boost</span>
        </div>
        <span class="feat-val">{effects.bass_boost}%</span>
      </div>
      <RadixSlider
        value={effects.bass_boost}
        min={0}
        max={100}
        step={5}
        ariaLabel="Bass Boost"
        onValueChange={(v) => update({ bass_boost: v })}
      />
      <p>Усиление суббаса (до 80 Гц) без искажения вокала.</p>
    </div>

    <button
      class="feat-card toggleable"
      class:on={effects.normalize_volume}
      onclick={() => update({ normalize_volume: !effects.normalize_volume })}
    >
      <div class="feat-top">
        <div class="feat-title">
          <Volume2 size={16} />
          <span>Выравнивание громкости (EBU R128)</span>
        </div>
        <span class="switch-dot">{effects.normalize_volume ? 'ВКЛ' : 'ВЫКЛ'}</span>
      </div>
      <p>Единая громкость для Яндекс Музыки и локальных файлов ({effects.loudness_target_lufs ?? -14} LUFS).</p>
    </button>

    <button
      class="feat-card toggleable"
      class:on={effects.spatial_audio}
      onclick={() => update({ spatial_audio: !effects.spatial_audio })}
    >
      <div class="feat-top">
        <div class="feat-title">
          <Sparkles size={16} />
          <span>8D / Spatial-сцена</span>
        </div>
        <span class="switch-dot">{effects.spatial_audio ? 'ВКЛ' : 'ВЫКЛ'}</span>
      </div>
      <p>Лёгкое расширение стереобазы и объёмный 8D-эффект для наушников.</p>
    </button>

    <div class="feat-card">
      <div class="feat-top">
        <div class="feat-title">
          <Gauge size={16} />
          <span>Nightcore / Slowed+Reverb</span>
        </div>
        <span class="feat-val">
          {vibeEffective === 'off' ? 'Обычный' : `${vibeRate.toFixed(2).replace(/\.?0+$/, '')}X`}
        </span>
      </div>
      <div class="vibe-seg-row">
        {#each [
          { id: 'off', lbl: 'Обычный' },
          { id: 'slowed', lbl: 'Slowed' },
          { id: 'nightcore', lbl: 'Nightcore' },
          { id: 'auto', lbl: 'Авто' },
        ] as opt (opt.id)}
          <button
            type="button"
            class="vibe-seg-btn"
            class:on={vibeMode === opt.id}
            onclick={() => onVibeChange(opt.id as VibePreset)}
          >
            {opt.lbl}
          </button>
        {/each}
      </div>
      {#if vibeEffective !== 'off'}
        {@const isSlow = vibeEffective === 'slowed'}
        {@const semi = Math.round(12 * Math.log2(vibeRate) * 10) / 10}
        <RadixSlider
          value={vibeRate}
          min={isSlow ? 0.72 : 1.06}
          max={isSlow ? 0.95 : 1.38}
          step={0.01}
          ariaLabel="Интенсивность Nightcore / Slowed"
          onValueChange={(v) => onVibeChange(vibeMode, v)}
        />
        <p>
          {vibeMode === 'auto' ? `Авто → ${isSlow ? 'Slowed + Reverb' : 'Nightcore'}` : (isSlow ? 'Slowed + Reverb' : 'Nightcore')} · тон {semi > 0 ? `+${semi}` : semi} ст.
        </p>
      {:else}
        <p>Режим «Авто» сам выбирает Nightcore или Slowed+Reverb под жанр и темп трека.</p>
      {/if}
    </div>
  </div>
</section>

<style>
  .eq-page {
    display: flex;
    flex-direction: column;
    gap: 16px;
    max-width: 1120px;
    margin: 0 auto;
    padding-bottom: 104px;
    min-width: 0;
    overflow-x: hidden;
  }

  .eq-page :is(button, input, textarea):focus:not(:focus-visible) {
    outline: none;
  }

  .eq-page :is(button, input, textarea):focus-visible {
    outline: 2px solid color-mix(in srgb, var(--accent) 65%, transparent);
    outline-offset: 2px;
  }

  .top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .title-block {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .eq-icon {
    width: 42px;
    height: 42px;
    border-radius: var(--radius-md);
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--accent) 16%, rgba(255, 240, 236, 0.04));
    color: var(--accent-text, var(--accent));
    border: 1px solid color-mix(in srgb, var(--accent) 34%, transparent);
  }

  .title-block h2 {
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .title-block p {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 3px;
  }

  .top-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toggle-pill,
  .reset-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid var(--border-subtle);
    background: var(--glass-pill-bg);
    color: var(--text-secondary);
    transition: background-color var(--dur-silk-fast) var(--silk-ease), border-color var(--dur-silk-fast) var(--silk-ease), color var(--dur-silk-fast) var(--silk-ease);
  }

  .toggle-pill.active {
    background: var(--accent);
    color: var(--on-accent, #151214);
    border-color: transparent;
  }

  .reset-btn:hover,
  .toggle-pill:not(.active):hover {
    color: var(--text-primary);
    background: var(--glass-pill-hover);
    border-color: var(--border-strong);
  }

  .spectrum-card {
    padding: 14px 16px;
    border-radius: var(--radius-md);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .spectrum-power-save {
    height: 64px;
    display: grid;
    place-items: center;
    border-radius: var(--radius-sm);
    background: rgba(255, 240, 236, 0.03);
    border: 1px dashed var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
  }

  .spectrum-head {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  .preset-badge {
    color: var(--accent-text, var(--accent));
  }

  .presets-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .preset-item {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .preset-del {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
  }

  .preset-del:hover {
    color: #fb7185;
    background: rgba(244, 63, 94, 0.14);
  }

  .save-preset-form {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .save-preset-form input {
    width: 130px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11px;
  }

  .save-preset-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .save-preset-btn:hover {
    border-color: var(--accent);
  }

  .preset-chip {
    padding: 6px 12px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    border: 1px solid var(--border-subtle);
    background: var(--glass-pill-bg);
    box-shadow: var(--glass-highlight);
    color: var(--text-secondary);
    cursor: pointer;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), border-color var(--dur-silk-fast) var(--silk-ease), color var(--dur-silk-fast) var(--silk-ease);
  }

  .preset-chip:hover {
    color: var(--text-primary);
    background: var(--glass-pill-hover);
  }

  .preset-chip.active {
    background: color-mix(in srgb, var(--accent) 20%, rgba(255, 240, 236, 0.04));
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    color: var(--text-primary);
  }

  .eq-board {
    position: relative;
    padding: 18px 16px;
    border-radius: var(--radius-lg);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--glass-highlight);
    transition: opacity var(--dur-silk-base) var(--silk-ease);
  }

  .curve-wrap {
    position: relative;
    width: 100%;
    height: 112px;
    margin-bottom: 10px;
    cursor: crosshair;
    touch-action: none;
  }

  .curve-svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }

  .curve-dot-btn {
    position: absolute;
    width: 11px;
    height: 11px;
    border-radius: 999px;
    padding: 0;
    background: #fff;
    border: 2.2px solid var(--dot-accent, var(--accent));
    transform: translate(-50%, -50%);
    cursor: grab;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.45);
    transition: transform 100ms ease, width 100ms ease, height 100ms ease;
    z-index: 2;
  }

  .curve-dot-btn:hover,
  .curve-dot-btn.dragging {
    width: 14px;
    height: 14px;
    cursor: grabbing;
  }

  .eq-board-wrap {
    display: grid;
    grid-template-columns: 56px 1fr;
    gap: 12px;
    align-items: stretch;
  }

  .eq-board-wrap.disabled {
    opacity: 0.45;
    pointer-events: none;
  }

  .preamp-col {
    padding: 18px 8px;
    border-radius: var(--radius-lg);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .apo-card {
    padding: 14px 16px;
    border-radius: var(--radius-md);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .apo-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .apo-area {
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-primary);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11.5px;
    resize: vertical;
    outline: none;
  }

  .apo-err {
    font-size: 11.5px;
    color: #f87171;
  }

  .reset-btn.active-apo {
    border-color: var(--accent);
    color: var(--text-primary);
  }

  .sliders-grid {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: repeat(10, 1fr);
    gap: 6px;
  }

  .band-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .db-val {
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
  }

  .v-slider-wrap {
    position: relative;
    width: 100%;
    height: 136px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mix-card {
    padding: 16px 18px;
    border-radius: var(--radius-lg);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .mix-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .mix-title-block {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mix-subtitle {
    font-size: 11px;
    color: var(--text-muted);
  }

  .mix-switch-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mix-state-lbl {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

    .mix-setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .mix-setting-info {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .mix-setting-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .rg-lbl {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .eq-seg-group {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px;
    border-radius: 999px;
    background: rgba(255, 240, 236, 0.04);
    border: 1px solid var(--border-subtle);
  }

  .eq-seg-btn {
    padding: 5px 12px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), color var(--dur-silk-fast) var(--silk-ease);
  }

  .eq-seg-btn:hover:not(.active) {
    color: var(--text-primary);
    background: var(--glass-pill-bg);
  }

  .eq-seg-btn.active {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .mix-presets-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(145px, 1fr));
    gap: 8px;
  }

  .mix-preset-btn {
    padding: 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: rgba(255, 240, 236, 0.02);
    text-align: left;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 2px;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), border-color var(--dur-silk-fast) var(--silk-ease);
  }

  .mix-preset-btn:hover:not(.active) {
    background: rgba(255, 240, 236, 0.045);
    border-color: var(--border-strong);
  }

  .mix-preset-btn.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 14%, rgba(255, 240, 236, 0.03));
  }

  .mp-name {
    font-size: 12px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .mp-desc {
    font-size: 10px;
    color: var(--text-secondary);
  }

  .mix-disabled {
    opacity: 0.45;
  }

  .mix-slider {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .freq-lbl {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .features-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px;
  }

  .feat-card {
    padding: 14px 16px;
    border-radius: var(--radius-md);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
    text-align: left;
    color: inherit;
  }

  .feat-card.toggleable {
    cursor: pointer;
    transition: border-color var(--dur-silk-fast) var(--silk-ease), background-color var(--dur-silk-fast) var(--silk-ease);
  }

  .feat-card.toggleable:hover:not(.on) {
    background: rgba(255, 240, 236, 0.045);
    border-color: var(--border-strong);
  }

  .feat-card.toggleable.on {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 11%, rgba(255, 240, 236, 0.03));
  }

  .feat-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .feat-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    font-weight: 600;
  }

  .feat-val {
    font-size: 12px;
    font-weight: 700;
    color: var(--accent-text, var(--accent));
  }

  .switch-dot {
    font-size: 10px;
    font-weight: 700;
    padding: 3px 8px;
    border-radius: 999px;
    background: var(--glass-pill-bg);
    color: var(--text-secondary);
  }

  .feat-card.toggleable.on .switch-dot {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .vibe-seg-row {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 4px;
    padding: 3px;
    border-radius: var(--radius-sm);
    background: var(--bg-graphite);
    border: 1px solid var(--border-subtle);
  }

  .vibe-seg-btn {
    padding: 5px 4px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color var(--dur-silk-fast) var(--silk-ease), color var(--dur-silk-fast) var(--silk-ease);
  }

  .vibe-seg-btn.on {
    background: var(--accent);
    color: var(--on-accent, #151214);
  }

  .feat-card p {
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-muted);
  }

  .autoeq-card {
    padding: 14px 16px;
    border-radius: var(--radius-md);
    background: rgba(255, 240, 236, 0.025);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--glass-highlight);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .autoeq-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .autoeq-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    font-weight: 700;
    color: var(--text-primary);
  }

  .autoeq-count {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .autoeq-search-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-graphite);
    color: var(--text-muted);
  }

  .autoeq-search-row input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .autoeq-busy {
    font-size: 10.5px;
    color: var(--accent-text, var(--accent));
    white-space: nowrap;
  }

  .autoeq-results {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 190px;
    overflow-y: auto;
  }

  .autoeq-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 9px;
    border: 1px solid transparent;
    background: var(--glass-pill-bg);
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .autoeq-item:hover {
    background: var(--glass-pill-hover);
    border-color: var(--glass-border);
  }

  .autoeq-item-name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .autoeq-item-src {
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .autoeq-saved-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }

  .autoeq-saved-chip,
  .autoeq-saved-pill {
    display: inline-flex;
    align-items: center;
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: var(--glass-pill-bg);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .autoeq-saved-chip {
    padding: 4px 10px;
    cursor: pointer;
  }

  .autoeq-saved-chip:hover,
  .autoeq-saved-pill:hover {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .autoeq-saved-chip.active,
  .autoeq-saved-pill.active {
    background: color-mix(in srgb, var(--accent) 18%, rgba(255, 240, 236, 0.05));
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    color: var(--text-primary);
  }

  .autoeq-saved-btn {
    padding: 4px 6px 4px 10px;
    border: none;
    background: transparent;
    color: inherit;
    font-size: inherit;
    font-weight: inherit;
    cursor: pointer;
    max-width: 190px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .autoeq-saved-del {
    padding: 3px 8px 4px 2px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 13px;
    line-height: 1;
    cursor: pointer;
  }

  .autoeq-saved-del:hover {
    color: var(--text-primary);
  }

  .autoeq-active {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--accent) 14%, rgba(255, 240, 236, 0.04));
    border: 1px solid color-mix(in srgb, var(--accent) 32%, transparent);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .autoeq-active-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .autoeq-clear {
    flex-shrink: 0;
    padding: 3px 9px;
    border-radius: 7px;
    border: 1px solid var(--glass-border);
    background: var(--glass-pill-bg);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease;
  }

  .autoeq-clear:hover {
    background: var(--glass-pill-hover);
    color: var(--text-primary);
  }

  .autoeq-status {
    font-size: 11px;
    color: var(--accent-text, var(--accent));
  }
</style>
