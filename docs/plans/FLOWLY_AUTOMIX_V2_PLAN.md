# Технический план Flowly AutoMix 2.0 и Mix Studio (`FLOWLY_AUTOMIX_V2_PLAN.md`)

**Дата:** 2026-12-15  
**База:** Стабилизированный dual-deck движок `AudioEngineManager` (Phase 11A, коммит `3b6fa0c`)  
**Цель:** Автоматические переходы уровня Apple Music AutoMix (Phase 12A–12C), затем ручной редактор миксов в духе Spotify Mix (Phase 12D). Реализация опирается на нативные фреймворки (`AVFoundation`, `Accelerate`/`vDSP`) без лишних внешних зависимостей и без предположений о проприетарных алгоритмах Apple/Spotify.

---

## 1. Аудит текущих возможностей AutoMix

| Возможность | Статус | Текущее состояние и ссылки на код |
| :--- | :---: | :--- |
| **Аудио-граф и Dual-Deck** | **Implemented** | `AudioEngineManager.swift:100-158`: независимые `deckA/B` → `deckEqA/B` (2 полосы) → `varispeedA/B` → `pitchA/B` → `mixerA/B` → `preamp` → `eq` (10 полос) → `reverb` → `limiter` → `mainMixerNode`. Исправления Phase 11A устранили рассинхрон sample rate и «осиротевшие» деки. |
| **Точность определения BPM** | **Broken / Partial** | `TrackAnalyzer.swift:61, 147-193`: анализируются только первые 24с (`headMono`), автокорреляция `vDSP_dotpr` не нормирована на длину окна `frameCount - lag`, что смещает оценку к высоким BPM (ближе к 175). |
| **Beat grid и Downbeat** | **Missing** | В `TrackAudioAnalysis` (`TrackAnalyzer.swift:5-13`) нет массива долей/тактов (`beatGridSec`, `downbeatsSec`) и фазы. |
| **Музыкальные фразы** | **Missing** | Нет детекции 8/16/32-тактовых границ фраз. |
| **Гармонический ключ (Key/Camelot)** | **Missing** | Нет анализа хромы / тональности и совместимости по кругу Камелота. |
| **Анализ энергии и вокала** | **Partial** | `TrackAnalyzer.swift:195-226`: `estimateVocalRatio` (однополюсный bandpass 300–3400 Гц, шаг 4). Отдельной метрики энергии (`energyCurve` / LUFS) нет, есть только нормированные пики `headPeaks`/`tailPeaks` (`88-111`). |
| **Детекция Intro и Outro** | **Partial** | `TrackAnalyzer.swift:127-145`: `estimateHeadCueSec` ищет порог `0.022` RMS до 8с. Детекции **Outro (`tailCueSec`)** нет. |
| **Синхронизация темпа (Tempo sync)** | **Partial** | `TransitionStore.swift:91-97` (`computeBeatmatchRatio`, зажато `0.92...1.08`), `AudioEngineManager.swift:231-242, 322-337`: работает через `AVAudioUnitVarispeed` (меняет высоту тона при сдвиге темпа) и управляется 60 Гц UI-таймером. |
| **Pitch-preserving time stretch** | **Missing (в AutoMix)** | `AVAudioUnitTimePitch` (`pitchA/B`, `overlap = 32.0`) подключён в граф (`AudioEngineManager.swift:29-30, 131-134`), но в кроссфейде зафиксирован `rate = 1.0` (`245-248`) и используется только для ручного `pitchCents`. |
| **Sample-accurate планирование** | **Missing** | `scheduleSegment(..., at: nil)` стартует немедленно по опросу 250 мс таймера `positionTimer` (`AudioEngineManager.swift:451, 535-542`), без `AVAudioTime(sampleTime:atRate:)`. |
| **Динамический EQ и Bass Swap** | **Partial** | `deckEqA/B` имеют 2 полосы (`120 Hz` LowShelf + `20 kHz` LPF/HPF) с жёсткими кривыми (`centerBassSwap`, `earlyBassSwap`, `lateBassSwap`, `AudioEngineManager.swift:291-320`). Средних частот для вокального кроссовера нет. |
| **Автоматизация громкости и нормализация** | **Partial** | Кривые `smooth` (cos/sin), `overlap`, `fade` (`AudioEngineManager.swift:276-286`). Параметр `normalizationGain` есть в сигнатуре `playLocalFile` (`163`), но фактически всегда передаётся `1.0` (LUFS-нормализация не подключена). |
| **Limiter и защита от клиппинга** | **Unverified / Partial** | `limiter` (`kAudioUnitSubType_DynamicsProcessor`, `AudioEngineManager.swift:34-40`) подключён с дефолтными параметрами (порог ~ -20 dBFS), не настроен как brickwall-лимитер `-0.5 dB`. |
| **Gapless playback** | **Missing** | Нет предпланирования следующего файла на неактивной деке до завершения текущего трека. |
| **Персистентный кеш анализа** | **Missing** | `TrackAudioAnalysis` (`TrackAnalyzer.swift:5, 18, 34-36`) является `Codable`, но хранится только в RAM (до 200 записей со случайным удалением `cache.keys.first`). |
| **Синхронизация Lyrics V2 в переходах** | **Partial** | `FullPlayerView.swift:410` реагирует на `playerStore.currentTrack?.id`. При кроссфейде `currentTrack` сразу переключается на входящий трек, а `AudioEngineManager` сбрасывает часы на новую деку. |

---

## 2. Портативная архитектура (Core Algorithms vs Platform Audio)

Чтобы переиспользовать логику анализа и планирования на **Desktop** и **Android** в будущем:
- **Портативный слой (Rust Core / кросс-платформенные модели):**
  - Модели `TrackAnalysisV2`, `BeatGrid`, `TransitionPlan`, правила `TransitionStore` (перенос из `UserDefaults` в JSON/SQLite), алгоритмы подбора пар и кривых (`AutoMixPlanner`), расчёт LUFS (в `Cargo.toml` уже подключён `ebur128`, который сейчас помечен как `unused_dependency`!).
- **Платформенный слой iOS (`Accelerate`/`vDSP` + `AVAudioEngine`):**
  - Декодирование PCM через `AVAudioFile` + быстрое вычисление спектра/онсетов на `vDSP` (Metal/Accelerate без новых зависимостей).
  - Выполнение переходов на `AVAudioEngine` (dual-deck `AVAudioTime` scheduling, `AVAudioUnitTimePitch`, 3-band `AVAudioUnitEQ`).

---

## 3. Дорожная карта реализации (Phase 12A–12D)

### Phase 12A — Track Analyzer 2.0 *(Выполнена в коде, на физической верификации)*
- **Реализовано (`crates/flowly-core/src/audio_analyzer/` + `TrackAnalyzer.swift` + `SongDNAView.swift`):**
  - Переносимый движок анализа в Rust Core (`AudioAnalysisV2`, `schema_version = 2`) с потоковым приёмом ограниченных PCM-буферов из `AVAudioFile` (16 384 фрейма) без загрузки целого FLAC в память.
  - Нормированная по длине окна автокорреляция BPM (55–195 BPM) с half/double-time разрешением, оценкой `tempo_stability` и `AnalysisReliability` (`Reliable` / `LowConfidence` / `Unavailable`).
  - Beat grid (`beat_grid_sec`), определение первой доли такта (`downbeats_sec`, `first_downbeat_sec`), тональность + Camelot Key (4096-pt FFT + Krumhansl-Schmuckler), громкость через `ebur128` (`integrated_lufs`, `loudness_range_lu`, `true_peak_db`), multi-LOD waveform, сегменты структуры и точки входа/выхода (`head_cue_sec`, `tail_cue_sec`).
  - Версионированный дисковый кеш `audio_analysis_v2/`, дедупликация задач, приоритет текущего трека, отмена фоновых задач и учёт `PerformanceCoordinator`.
  - Подключено к `SongDNAView` без фиктивных значений; добавлено 10 детерминированных Rust-тестов (всего `47/47` пройдено).
- **Отчёт:** [FLOWLY_PHASE_12A_FINAL_REPORT.md](../reports/FLOWLY_PHASE_12A_FINAL_REPORT.md).

### Phase 12B — Transition Intelligence *(Выполнена в коде, на физической верификации)*
- **Реализовано (`crates/flowly-core/src/transition_planner/` + Shadow Mode в `PlayerStore.swift` и `PerformanceLabView.swift`):**
  - Переносимый `TransitionPlannerEngine` в Rust Core с выбором между `BeatBlend`, `PhraseMix`, `BassSwap`, `EnergyMatch`, `SmoothFade`, `Gapless` и `Manual` (приоритет ручных правил из `TransitionStore`).
  - Расчёт совместимости BPM (с half/double tempo), стабильности темпа, Camelot-тональностей, LUFS-гейна и `headroom_db` с привязкой к реальному `beat_grid_sec`/`downbeats_sec`, без принудительного beatmatching при низкой достоверности.
  - Разделение `source media time` и `render time` (`dsp_latency_compensation_sec`), LRU-кеш с инвалидацией по `account_epoch`/`queue_generation`, исправление `sample_peak_db` с обратной совместимостью кеша `AudioAnalysisV2`.
  - Shadow Mode в `PlayerStore` + компактная диагностика `Transition Intelligence (Shadow 12B)` в `PerformanceLabView`; добавлено 13 детерминированных Rust-тестов (всего `60/60` пройдено).
- **Отчёт:** [FLOWLY_PHASE_12B_FINAL_REPORT.md](../reports/FLOWLY_PHASE_12B_FINAL_REPORT.md).
- *Замечание:* перенос `TransitionStore` из `UserDefaults` и настройка `PeakLimiter` / LUFS-нормализации на исполнителе остаются для Phase 12C.

### Phase 12C — AutoMix 2.0 *(Выполнена в коде, на физической верификации)*
- **Реализовано (`AudioEngineManager.swift` + `PlayerStore.swift` + `PerformanceLabView.swift` + `offline_render.rs`):**
  - Аппаратное предпланирование входящей деки через `AVAudioTime(hostTime:)` с компенсацией `AVAudioUnitTimePitch.latency` и измерением фактической ошибки выравнивания (`beatAlignmentErrorMs`).
  - Pitch-preserving beatmatching через `AVAudioUnitTimePitch.rate` (с плавной S-кривой возврата к `1.0x` и упрощением в Eco/Thermal/LPM), сохранение `Varispeed` для пользовательской скорости, настройка `DynamicsProcessor` (`-2 dB` threshold, `1.5 dB` headroom).
  - Полный жизненный цикл (`Idle → Preparing → Ready → Scheduled → Mixing → Completed / Cancelled / Fallback`), отмена при seek/pause/skip/BT/interruption/logout, приоритет `Manual`, rollback-тумблер в `Performance Lab` и 3 теста offline-рендера (`63/63` Rust-тестов).
- **Отчёт:** [FLOWLY_PHASE_12C_FINAL_REPORT.md](../reports/FLOWLY_PHASE_12C_FINAL_REPORT.md).

### Phase 12D — Mix Studio (ручной режим в духе Spotify Mix)
- **Инвентаризация существующего `TransitionEditorView.swift` + `TransitionStore.swift` (база для Phase 12D):**
  - **Подключено к реальному аудио-движку (`AudioEngineManager`):** выбор пресетов (`Auto` / `Fade` / `Rise` / `Blend`), длительность `2 / 4 / 8 / 16` тактов, кривые громкости (`TransitionVolumeCurve`), режимы EQ / бас-свап (`TransitionEqMode`), эффекты (`TransitionEffectMode`), режим `Auto BPM` (`computeBeatmatchRatio` через `AVAudioUnitVarispeed`), точки входа/выхода (`inShiftSec` / `outShiftSec`), превью и сохранение правил по паре треков.
  - **Использует оценочные данные (`TrackAnalyzer`):** отображаемый BPM (завышен из-за ненормированной автокорреляции первых 24с) и пики формы волны (`headPeaks`/`tailPeaks` без сетки тактов).
  - **Только презентация (пока без DSP-поддержки):** сетка тактов (2/4/8/16 bars строятся равномерно от оценённого BPM без реального `beatGridSec` / downbeat), визуальная кривая без 3-полосного вокального кроссовера и pitch-preserving `TimePitch`.
- **Задачи Phase 12D:**
  - Доработка `TransitionEditorView`: визуализация реального `beatGridSec` на волновых формах, привязка точек входа/выхода к тактам (snap-to-beat), ручные кривые громкости и 3-полосного EQ.
- **Зависимости:** Phase 12C. | **Риск регрессий:** Средний (UI + playback preview).
