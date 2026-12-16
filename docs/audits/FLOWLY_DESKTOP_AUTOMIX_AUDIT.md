# Desktop AutoMix — Deep Technical Audit (Read-Only)

> Статус: **Только read-only аудит**. Исходный код, сборки, кеши и ветки не изменялись.
> Ветка: `main` (сравнение с `crates/flowly-core` и `origin/ios-dev`).
> Ограничение: статический анализ исходников не является измерением реального CPU/RAM или субъективного качества звучания; качество звучания без фактического прослушивания отмечено как неподтверждённое.

---

## 1. Architecture

Текущий Desktop AutoMix полностью исполняется во фронтенде (Svelte 5 + Web Audio API) с частичной поддержкой бэкенда Tauri (EBU R128 loudness и предзагрузка URL/кеша).

### Ключевые модули

| Модуль | Файл | Роль |
|---|---|---|
| **Аудиодвижок (DSP + 2 деки)** | `src/lib/audioEngine.ts` | Dual `HTMLAudioElement` (`elA`/`elB`) → `MediaElementAudioSourceNode` → `normGainA/B` → `deckFilterA/B` → `deckGainA/B` → `mixBus` → `preampGain` → 10-band EQ → `bassFilter` → `compressor` (bypass) → `dry/wet` (Spatial 8D) → `limiter` (-1 dB, 20:1) → `analyser` → `destination`. |
| **Планировщик переходов** | `src/lib/transitionPlanner.ts` | `planAutoTransition()` (строки 52–129): отсекает spoken/live/short (`< 45с`), выбирает стратегию (`fade`, `muffle`, `rise`), кривую, длительность по битам (до 16 битов, 4–12 с), `incomingCueSec` и `beatmatch`. |
| **Офлайн-анализатор трека** | `src/lib/trackAnalyzer.ts` | `analyzeTrackAudio()` (строки 170–226): скачивает аудио через `fetch()`, декодирует через `AudioContext.decodeAudioData()`, оценивает BPM, `headCueSec`, `headVocal`, `tailVocal` и кеширует до 260 записей в `localStorage` (`flowly_track_analysis_v1`). |
| **Гармонический индекс и Live-анализ** | `src/lib/camelot.ts` | `getTrackAudioFeatures()` (строки 83–133, эвристика по жанру и хешу `track.id`), `camelotCompatibility()` (141–153), `getHarmonicCrossfadeSec()` (197–210), `LiveAudioAnalyzer` (230–340, FFT-хромограмма + бас-пики за ~110 кадров). |
| **Оркестратор воспроизведения** | `src/App.svelte` | Управление деками `A`/`B` (1768–1870), триггер кроссфейда в `timeupdate` (2443–2462), `syncDeckLoudness()` (1556), ручные переходы `prepareManualSkipDuck` / `handoffManualSkip`. |
| **Tauri Backend (Loudness + Preload)** | `src-tauri/src/loudness.rs`, `commands.rs` | `ebur128` + `symphonia` для EBU R128 loudness (`LoudnessCache` в `loudness_cache.json`), `preload_next_track` / `warm_up_next_tracks` для резолва URL и прогрева HTTP-кеша. |

### Схема жизненного цикла AutoMix

```text
[1. Старт трека на деке A] (App.svelte:1763)
   ├── syncDeckLoudness('A') -> normGainA (EBU R128 из Rust loudness_cache)
   └── фоновый analyzeTrackAudio(id, url) -> fetch + decodeAudioData -> localStorage

[2. Приближение к концу трека] (App.svelte:2443-2462)
   ├── Порог: el.duration - el.currentTime <= effectiveCrossfadeSec() + 2.5 (в режиме auto)
   └── crossfadeTriggeredForId = trackId -> handleNext()

[3. Загрузка входящего трека на деку B] (App.svelte:1768-1850)
   ├── targetDeck = 'B' (противоположная активной, если prevDeck играет)
   ├── planAutoTransition(outgoing, incoming, baseXf) -> TransitionPlan
   ├── Если incomingCueSec > 0.4 -> seek incoming.currentTime = incomingCueSec (App.svelte:1818)
   ├── Если plan.beatmatch -> расчёт beatDelaySec до следующего бита + setTimeout -> beatmatchTransition()
   └── audioEngine.crossfadeTo('B', xfTargetSec, chosenPreset, chosenCurve, beatDelaySec)

[4. Исполнение в Web Audio] (audioEngine.ts:520-624)
   ├── deckGainA/B: setValueCurveAtTime (32 точки, sin/cos ^ 1.15 или S-curve)
   ├── deckFilterA/B: allpass / lowpass (muffle, bass-swap, bass-cut) / highpass+lowpass (rise)
   ├── beatmatchTransition: incoming.playbackRate = ratio (preservesPitch = true), hold -> S-curve к 1.0
   └── Master limiter (-1 dB, ratio 20:1) защищает от клиппинга суммы двух дек
```

---

## 2. Music Analysis

| Возможность | Статус на Desktop | Реальная реализация / Эвристика |
|---|---|---|
| **BPM detection** | **Реальный алгоритм (упрощённый)** | `estimateBpmFromSamples()` (`trackAnalyzer.ts:59-108`): окно 45 с (со смещением 25% для длинных треков), RMS-энергия по окнам 10 мс, положительная производная (onset flux), автокорреляция лагов в диапазоне 65–185 BPM, нормализация в `[72, 175]`. Плюс `LiveAudioAnalyzer` (`camelot.ts:285-324`) по пикам баса (45–160 Гц) за ~4–5 с. |
| **Beat Grid & Downbeat** | **Отсутствует** | В `trackAnalyzer.ts` нет сетки битов и downbeats. В `App.svelte:1832-1834` используется аппроксимация `beatSec = 60 / bpmOut; beatDelaySec = beatSec - (pos % beatSec)` в предположении нулевой фазы на `t = 0`. |
| **Half-time / double-time** | **Частично (эвристика)** | В `transitionPlanner.ts:39` проверяются отношения `1x`, `2x`, `0.5x` (`0.88..1.12`); в `beatmatchTransition` (`audioEngine.ts:162-175`) выбирается ближайший из 3 вариантов. |
| **Тональность и Camelot** | **Гибрид (хеш + live FFT)** | `getTrackAudioFeatures()` (`camelot.ts:83-133`) до анализа генерирует **псевдо-BPM, энергию и Camelot-код из FNV-1a хеша `track.id` и regex по жанру**. Реальный Krumhansl-Schmuckler по 12-pitch хромограмме включается только в `LiveAudioAnalyzer.feed()` (`camelot.ts:293-336`) после 110 кадров реального воспроизведения (~4–5 с). |
| **Energy analysis** | **Частично** | Реальная RMS-энергия считается в `LiveAudioAnalyzer` (`camelot.ts:280-281`), иначе берётся жанрово-хешовая эвристика. В `planAutoTransition()` `energy` не используется. |
| **Phrase detection** | **Отсутствует** | Сегментации фраз (интро/куплет/припев/аутро) нет. |
| **Анализ вокала** | **Эвристика (1-pole BPF)** | `estimateVocalBandRatio()` (`trackAnalyzer.ts:130-168`): 1-pole HPF 300 Гц + LPF 3400 Гц по каждому 2-му отсчёту; отношение RMS полосы 300–3400 Гц к общему RMS на 12-сек окнах в начале (`headCueSec`) и конце (`dur - 14s`). |
| **Вступление и окончание** | **Частично** | Есть `findHeadCueSec()` (`trackAnalyzer.ts:110-127`): порог RMS ≥ 0.025 с шагом 100 мс (первые 16 с). Точка выхода (`tailCueSec`) не вычисляется. |
| **Кеширование анализа** | **localStorage** | `trackAnalyzer.ts:15-53` (`flowly_track_analysis_v1`, лимит 260 треков); `camelot.ts:11-71` (`flowly_audio_features_v1`, лимит 500–600). Отдельный Rust `LoudnessCache` на диске (`loudness_cache.json`). |

---

## 3. Transition Engine & DSP

- **Выбор стратегии (`transitionPlanner.ts:67-128`):**
  1. `spoken-or-short` (подкаст/лайв/длительность `< 45с`) → `fade`, `equal-power`, 1.5–2.5 с, без beatmatch.
  2. `vocalClash` (`tailVocal > 0.52 && headVocal > 0.52`) или `keyClash` (`compat <= 0.35`) → `muffle` (LPF sweep на уходящем 18 кГц → 250 Гц), `equal-power`.
  3. Совместимый темп (`0.88..1.12` с учётом `2x/0.5x`) и гармония → `fade`, `equal-power`, `beatmatch: true`, длительность `beatQuantizedSeconds` (до 16 битов, 4–12 с).
  4. Другой темп при дружелюбной тональности → `rise` (LPF 350→18000 Гц на входящем + HPF 60→1400 Гц на уходящем), `s-curve`.
- **Beatmatching & Time-stretching (`audioEngine.ts:153-208`):**
  - В отличие от простой смены скорости, `setPreservesPitch(incomingEl, true)` сохраняет тональность!
  - `playbackRate = bestRatio` удерживается `holdMs = max(800, crossfadeSec * 600)`, затем по гладкой S-кривой (`t*t*(3-2*t)`) за `glideMs` возвращается к `1.0` через `requestAnimationFrame`.
- **Кривые громкости и Equal-Power (`audioEngine.ts:546-576`):**
  - 32-точечный `Float32Array` передаётся в `AudioParam.setValueCurveAtTime(curve, start, durationSec)`.
  - Причём для `equal-power` и `s-curve` используется показатель степени **`1.15`** (`Math.pow(Math.sin(...), 1.15)` и `cos(..., 1.15)`), что даёт небольшой **dip в середине (~ -0.9 dB)** и предотвращает раздувание громкости в центре кроссфейда!
- **Bass Swap & Фильтры (`audioEngine.ts:578-624`):**
  - Предусмотрены режимы `rise`, `muffle`, `bass-swap` (Center Bass Swap на 50% длительности) и `bass-cut` (ранний срез на 25%). Примечание: `planAutoTransition()` возвращает только `fade`, `muffle` или `rise` — пресеты `bass-swap`/`bass-cut` доступны при ручном/внешнем вызове `crossfadeTo`, но не выбираются автопланировщиком.
- **Ручные переходы (`audioEngine.ts:631-849`):**
  - `prepareManualSkipDuck()` мгновенно приглушает активную деку при клике «Вперёд/Назад», а `handoffManualSkip()` при старте нового трека исполняет стили (`filter-cut`, `vinyl-brake`, `tape-whoosh` с синтезированным шумовым свипом, `clean-whip`, `echo-tail`).
- **Нормализация и Anti-Clipping (`audioEngine.ts:231-255, 346-352`):**
  - Независимые `normGainA`/`normGainB` перед фильтрами и кроссфейдом.
  - На выходе перед `analyser` стоит жёсткий лимитер (`DynamicsCompressorNode`, threshold `-1.0 dB`, knee `0`, ratio `20:1`, attack `1 ms`, release `50 ms`).
- **Точность часов:** `setValueCurveAtTime` и `exponentialRampToValueAtTime` исполняются на sample-accurate `AudioContext.currentTime`, однако старт `incomingEl.play()` и `beatmatchTransition` зависят от JS-таймеров (`setTimeout`, `requestAnimationFrame`) и буферизации `HTMLAudioElement`.

### Почему текущий Desktop AutoMix звучит приятно (гипотезы по коду)
1. **Степень `1.15` на `sin`/`cos` кривой громкости** убирает «бугорок» суммарной мощности в середине кроссфейда.
2. **Мягкий Low-Pass `muffle` при конфликте вокала или тональности** прячет диссонанс, не обрывая музыку.
3. **`preservesPitch = true` + S-curve возврат темпа** избегает «плавающих» артефактов высоты тона при подгонке BPM.
4. **Защитный лимитер `-1 dB` (20:1) + per-deck EBU R128 `normGain`** исключают перегрузку и скачки громкости между тихими и громкими треками.
5. **Отказ от агрессивного beatmatch за пределами ±12%** и перевод длинных/речевых треков в короткий 1.5–2.5 с фейд.

---

## 4. Manual Transition Editor

- На текущем Desktop (`main`) **визуальный Manual Transition Editor отсутствует**.
- В `SettingsView.svelte` (2719–2776) доступны только глобальные настройки: вкл/выкл AutoMix, режим (`Auto`, `Fade`, `Rise`), кривая (`equal-power`, `s-curve`, `linear`) и длительность (1–12 с).
- На iOS (`origin/ios-dev:ios/Flowly/Flowly/Flowly/UI/TransitionEditorView.swift`) уже реализован полноценный редактор: выбор длительности в барах (`bars`), сдвиг точек выхода/входа (`outShiftSec`, `inShiftSec`), waveform, выбор кривой/EQ/фильтра, BPM sync, live-предпрослушивание и сохранение `ManualTransitionInput` в `TransitionRule`.
- **Что важно сохранить при переносе:** глобальный режим `Auto`/`Fade`/`Rise`, кривые `1.15`, ручные skip-эффекты (`prepareManualSkipDuck` / `handoffManualSkip`) и добавить совместимость с `ManualTransitionInput` из Core.

---

## 5. Reliability & Performance (статический анализ)

- **Быстрое переключение / отмена перехода:** `clearDeckTimers(targetDeck)` и `cancelAndHoldAtTime` / `cancelScheduledValues(0)` в `crossfadeTo` отменяют предыдущие кривые; `cancelBeatmatch(incoming)` отменяет RAF. Риск: `setTimeout(applyBeat, beatDelaySec * 1000)` в `App.svelte:1839` не сохраняется в список отменяемых таймеров при немедленном ручном скипе в первые ~0.5 с.
- **Пауза / перемотка:** работают через `HTMLAudioElement`; при ручной перемотке в зону последних `xf` секунд `crossfadeTriggeredForId` сработает один раз.
- **Сетевые ошибки / недоступность трека:** при ошибке `incoming.play()` вешается `canplay` listener (`App.svelte:1860`), но если `canplay` не наступит, outgoing уже зафейжен в 0 (возможна тишина до ручного скипа).
- **Отсутствие анализа / низкая уверенность:** `planAutoTransition` падает на `getTrackAudioFeatures()` (жанровый хеш!), что может дать ложный BPM (и ложный `beatmatch`, хотя лимит ±12% и `preservesPitch` смягчают эффект).
- **CPU / RAM и утечки (`trackAnalyzer.ts:185-215`):**
  - Для **каждого** анализируемого трека `analyzeTrackAudio()` делает отдельный `fetch(streamUrl)` **полного аудиофайла**, загружает весь буфер в RAM (`arrayBuffer()`), создаёт новый `AudioContext` и вызывает `decodeAudioData()` в основном рендер-процессе WebView2 (таймаут 8 с). Для FLAC/длинных треков это существенная нагрузка на память и сеть (дублирует скачивание поверх `<audio>`).

---

## 6. Desktop vs Shared Core vs iOS

| Функция | Desktop (`main`) | Shared Core (`flowly-core`) | iOS (`origin/ios-dev`) | Что лучше сохранить |
|---|---|---|---|---|
| **BPM & Beat Grid** | Onset flux (45с), нет beat grid и downbeats (`trackAnalyzer.ts`) | Полный `AudioAnalyzerEngine` (streaming PCM, BPM, confidence, beat grid, downbeats, stability) | `TrackAnalyzer.swift` (`AVAudioFile` → `push_planar_f32`) | **Shared Core** (`audio_analyzer`) |
| **Key & Camelot** | Хеш ID до проигрывания + live FFT Krumhansl (`camelot.ts`) | Реальный DSP Krumhansl-Schmuckler + `key_confidence` (`audio_analyzer/dsp.rs`) | Через Core + отображение в Song DNA | **Shared Core** (отказаться от хеш-заглушек) |
| **Phrase & Vocal** | Только 1-pole vocal ratio 300–3400 Гц (`headVocal`/`tailVocal`) | `TrackPhraseSegment`, energy curve, `head_cue_sec`, `tail_cue_sec`, `head_vocal`/`tail_vocal` | Через Core | **Shared Core** |
| **Loudness** | EBU R128 в Rust (`loudness.rs`) → `normGainA/B` | EBU R128 + `loudness_range_lu` + `sample_peak_db` внутри `AudioAnalysisV2` | Через Core → dual-gain | **Shared Core** (с миграцией `loudness_cache.json`) |
| **Planning** | `planAutoTransition()` (JS): `fade`/`muffle`/`rise`, `1x/2x/0.5x`, spoken/live filter | `TransitionPlannerEngine`: 7 стратегий, fallback, confidence guards, `ManualTransitionInput`, `offline_render` | `PlayerStore.swift` → `TransitionPlannerEngine` | **Shared Core** + перенести в Core эвристику `spoken/live` из Desktop |
| **Live DSP Execution** | Web Audio API (`audioEngine.ts`): `sin/cos^1.15`, `muffle`/`rise`/`bass-swap`/`bass-cut`, `limiter`, `preservesPitch` + S-curve, `handoffManualSkip` | Только математика кривых и `TransitionPlan` | `AVAudioEngine` + `AVAudioTime` + `AVAudioUnitTimePitch` (`AudioEngineManager.swift`) | **Платформенный DSP**: сохранить Web Audio тракт Desktop (`sin^1.15`, лимитер, manual skip styles) |
| **Manual Editor** | Отсутствует | `ManualTransitionInput` (bars, shifts, curve, EQ, filter, bpm sync) | `TransitionEditorView.swift` | **Core модель + платформенный UI** |

- **В чём Desktop превосходит iOS:** проработанная кривая `sin/cos^1.15` против провала/пика в середине, выразительные фильтры (`muffle`, `rise`) и богатые ручные skip-эффекты (`prepareManualSkipDuck`, `handoffManualSkip`: `vinyl-brake`, `tape-whoosh`, `clean-whip`, `echo-tail`), а также защитный мастер-лимитер `-1 dB` (20:1).
- **В чём Shared Core превосходит Desktop:** настоящий декодер `symphonia` в Rust без лишнего `fetch()` + `AudioContext.decodeAudioData()` в WebView2, реальная beat grid / downbeats / stability / phrase segments / Krumhansl key, строгая система `AnalysisReliability` (никаких хешей ID!), `TransitionPlan` с детерминированным `offline_render` и `ManualTransitionInput`.
- **Что перенести из Desktop в Core / iOS / Android:** эвристику `isSpokenOrLive`, кривую `pow(sin, 1.15)` как опцию `TransitionVolumeProfile`, и `rise`/`muffle` пресеты фильтров.

---

## 7. PC 7 — AutoMix Hybrid (архитектура)

Оптимальный путь — **не заменять** Web Audio движок Desktop, а соединить мозг `flowly-core` с текущим DSP-трактом `audioEngine.ts`:

```text
[flowly-core: AudioAnalyzerEngine]  <-- читает локальный файл или AudioCacheV2 (без лишнего HTTP fetch)
        │  AudioAnalysisV2 (BPM, beat grid, downbeats, Camelot, phrases, EBU R128, vocal)
        ▼
[flowly-core: TransitionPlannerEngine]
        │  TransitionPlan (strategy, out_start, in_start, duration, tempo_ratio, eq_mode, filter_mode, gains)
        ▼
[Tauri IPC: plan_transition / analyze_track]
        ▼
[Desktop Web Audio DSP: src/lib/audioEngine.ts]
        ├── Использует точные кривые sin/cos^1.15, deckFilterA/B, normGainA/B, limiter (-1 dB)
        ├── Использует beatmatchTransition (preservesPitch=true + S-curve) с target_tempo_ratio от Core
        └── Сохраняет prepareManualSkipDuck / handoffManualSkip
```

### Безопасная миграция и A/B сравнение
1. Добавить feature-переключатель `automixEngine: 'legacy' | 'hybrid'` (в настройках или dev-конфиге) для прямого A/B сравнения старого JS-планировщика и нового `Hybrid` на одних и тех же парах треков.
2. По умолчанию при отсутствии анализа в `AnalysisCache` или ошибке предзагрузки — мгновенный fallback на безопасный `smooth fade` (без блокировки перехода).
3. Поддержать `ManualTransitionInput` из Core с сохранением правил в `vault` / отдельном JSON.

---

## 8. Final Assessment

| Критерий | Оценка (из 10) | Обоснование |
|---|---|---|
| **Архитектура** | **6 / 10** | Чёткое разделение на планировщик, анализатор и dual-deck engine, но всё привязано к браузеру и `localStorage`. |
| **Музыкальный анализ** | **4 / 10** | Простой onset BPM + 1-pole vocal ratio работают, но нет beat grid, downbeats и phrase segmentation; при холодном старте используются хеши `track.id` в `camelot.ts`; `trackAnalyzer.ts` качает весь файл в RAM. |
| **Планирование переходов** | **6 / 10** | Хорошая логика отсечения spoken/live, vocal clash и `1x/2x/0.5x` BPM в `transitionPlanner.ts`, но нет учёта стабильности темпа и реальной сетки битов. |
| **DSP** | **8 / 10** | Сильная сторона Desktop: `setValueCurveAtTime` с `sin/cos^1.15`, `preservesPitch=true`, `deckFilterA/B`, `normGainA/B`, мастер-лимитер `-1 dB`, богатые ручные skip-эффекты. *(Качество звучания без прослушивания не подтверждено.)* |
| **Стабильность** | **6 / 10** | Хорошая отмена кривых (`cancelAndHoldAtTime`), но `setTimeout` для `beatmatchTransition` не отменяется при мгновенном скипе, и нет проверки готовности `incoming` перед стартом фейда. |
| **Ручной редактор** | **2 / 10** | На Desktop есть только глобальные настройки в `SettingsView.svelte`; по-трекового редактора переходов нет. |
| **Производительность** | **5 / 10** | Живой DSP лёгкий, но `trackAnalyzer.ts` создаёт отдельный `AudioContext` и качает целый файл повторно через `fetch()` + `decodeAudioData()`. |
| **Расширяемость** | **7 / 10** | `audioEngine.ts` легко принимает любые параметры от внешнего (Rust) планировщика. |
| **Кроссплатформенность** | **3 / 10** | Вся текущая логика Desktop AutoMix написана на TypeScript/Web Audio и не переиспользуется на iOS/Android. |

### Классификация рекомендаций для PC 7

- **MUST KEEP (обязательно сохранить):**
  - `audioEngine.ts`: dual-deck граф, кривая `pow(sin/cos, 1.15)`, `preservesPitch = true` + S-curve возврат в `beatmatchTransition`, мастер-лимитер `-1 dB` (20:1), `normGainA/B`, `prepareManualSkipDuck` / `handoffManualSkip`.
  - `transitionPlanner.ts`: фильтр `isSpokenOrLive` (подкасты, аудиокниги, live, `< 45с`).
- **IMPROVE (улучшить):**
  - Убрать повторное скачивание аудио в `trackAnalyzer.ts` (анализ в Rust из кеша/локальных файлов).
  - Добавить отмену `setTimeout` при быстром скипе во время `beatDelaySec` и проверку готовности `incoming` перед фейдом.
  - Прокинуть `bass-swap` и `bass-cut` из `TransitionPlan` в автовыбор.
- **MIGRATE TO CORE (перенести в общий Core):**
  - Полноценный анализ треков → `flowly_core::audio_analyzer` (BPM, beat grid, downbeats, Krumhansl key, phrases, EBU R128, vocal).
  - Планирование переходов → `flowly_core::transition_planner` (обогатив его фильтром `isSpokenOrLive` и опцией кривой `1.15`).
- **PLATFORM SPECIFIC (оставить платформенным):**
  - Web Audio API граф и исполнение переходов в `src/lib/audioEngine.ts` (Desktop), `AVAudioEngine` (iOS), native DSP (Android).
- **REMOVE AFTER MIGRATION (удалить только после подтверждённой замены):**
  - JS-хеширование фичей `getTrackAudioFeatures()` в `src/lib/camelot.ts`.
  - Браузерный `analyzeTrackAudio()` в `src/lib/trackAnalyzer.ts` и старые ключи `localStorage` (`flowly_track_analysis_v1`, `flowly_audio_features_v1`).
