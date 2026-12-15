# Phase 12A — Flowly Audio Analyzer 2.0: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Архитектура Audio Analyzer 2.0

Реализована кросс-платформенная архитектура разделения ответственности между **Shared Rust Core** и **iOS Platform Decoding**:

- **Shared Rust Core (`crates/flowly-core/src/audio_analyzer/`):**
  - `models.rs` — переносимые UniFFI-модели `AudioAnalysisV2` (`schema_version = 2`), `AnalysisReliability` (`Reliable`, `LowConfidence`, `Unavailable`), `TrackPhraseSegment`.
  - `dsp.rs` — потоковый анализатор `StreamingAnalyzerState`: принимает ограниченные чанки PCM (`push_planar_f32` / `push_interleaved_f32`), не удерживая весь декодированный трек в памяти.
  - `cache.rs` — версионированный дисковый кеш `audio_analysis_v2/` (атомарная запись через `.tmp`, LRU-лимит 500 файлов / 32 МБ) + RAM LRU (160 записей).
  - `mod.rs` — `AudioAnalyzerEngine` и `AudioAnalyzerSession` с дедупликацией активных сессий и мгновенной отменой (`AtomicBool`).
- **iOS Platform Layer (`ios/Flowly/Flowly/Flowly/Audio/TrackAnalyzer.swift`):**
  - Потоковое декодирование через `AVAudioFile` буферами по `16 384` сэмплов (~0.37 с при 44.1 кГц, ~128 КБ RAM), без полной загрузки FLAC/AAC в память и без повторного скачивания аудиофайла.
  - Ограниченная параллельность (`2` воркера в `normal`, `1` воркер в `Eco`/`Thermal`/`Low Power Mode`), приоритет текущего трека, отмена фонового анализа при переключении, учёт `PerformanceCoordinator.shouldDeferHeavyAnalysis`.

---

## 2. Реализованные алгоритмы, достоверность и ограничения

| Модуль | Алгоритм | Метрики достоверности | Ограничения (честно отражаются в `limitations`) |
| :--- | :--- | :--- | :--- |
| **BPM & Tempo** | Спектральный поток (512-pt FFT, ~100 Гц) + **нормированная на длину окна автокорреляция** + comb-усиление + параболическая интерполяция + half/double-time разрешение по low-band (≤160 Гц) + оценка стабильности темпа по 3 окнам | `bpm_confidence` (0..1), `bpm_reliability`, `tempo_stability`, `half_double_ambiguous` | Треки < 8 с, тишина (`average_energy < 0.004`) или низкий пик АКФ (`< 0.25`) возвращают `bpm = None` (`Unavailable`). Переменный темп снижает `tempo_stability` и помечается `LowConfidence`. |
| **Beat Grid & Downbeats** | Поиск начальной фазы + локальный DP-трекер долей (±10% окна) + определение первой доли такта (mod-4 фаза по low-band + onset) | `beat_grid_confidence`, `beat_grid_reliability` | Зависит от 4/4 метрики и достоверного BPM; на неметрической/эмбиент-музыке или при `bpm_reliability == Unavailable` сетка пуста (`Unavailable`). |
| **Key & Camelot** | 4096-pt FFT (~2.69 Гц/бин) каждые ~200 мс → 12-bin chromagram → корреляция Пирсона с профилями Krumhansl-Schmuckler (24 тональности) + маппинг на Camelot Wheel | `key_confidence`, `key_reliability` | Атональные, перкуссионные треки или короткие (< 3 с) фрагменты с корреляцией `r < 0.35` возвращают `Unavailable`. |
| **Loudness (EBU R128)** | `ebur128::EbuR128` (`Mode::I \| LRA \| SAMPLE_PEAK \| HISTOGRAM`) | `integrated_lufs`, `loudness_range_lu`, `true_peak_db` (sample peak), `loudness_reliability` | Применяется sample peak вместо oversampled true peak для экономии CPU на iPhone 12. Треки < 3 с или тише `-65 LUFS` возвращают `Unavailable`. |
| **Waveform, Structure & Cues** | Multi-LOD ресемплинг (`overview` 64, `detail` 256, `head_peaks` 80, `tail_peaks` 80), `energy_curve`, вокальный диапазон 300–3400 Гц, сегментация фраз, привязка `head_cue_sec` / `tail_cue_sec` к сетке долей | `cue_reliability` | Сегментация фраз (`intro`/`verse`/`chorus`/`bridge`/`outro`) эвристическая по огибающей энергии (~12 с блоки). |

---

## 3. Интеграция в Song DNA

- `SongDNAView.swift` подключён к реальным данным `AudioAnalysisV2` без запуска тяжёлого анализа при открытии листа.
- Отображаются явные состояния: **«Ожидает анализа»**, **«Анализируется»**, **«Готово»**, **«Недоступно»**.
- Выводятся достоверные BPM (+ confidence), сетка долей и тактов, тональность и Camelot, EBU R128 LUFS/LRA, пиковый уровень, точки входа/выхода, энергия, вокал, реальная мини-волна (`waveformOverview`) и список ограничений анализа. Фиктивные значения не подставляются.

---

## 4. Результаты проверок

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **47/47 пройдены** (`0 failed`), включая **10 новых детерминированных тестов** на синтетических PCM-сигналах:
  - `bpm_and_beat_grid_120_bpm_clicks` (120 BPM + сетка + downbeats)
  - `bpm_92_no_high_bpm_bias` (92 BPM без смещения вверх)
  - `half_double_tempo_disambiguation` (90 vs 180 BPM)
  - `key_detection_c_major_and_a_minor` (`C major / 8B`, `A minor / 8A`)
  - `loudness_ebur128_sine_wave` (LUFS и dBFS на синусе 1 кГц)
  - `silence_returns_unavailable` (тишина → `Unavailable`)
  - `short_track_returns_unavailable` (< 8 с → `Unavailable`)
  - `variable_tempo_low_stability` (смена темпа 95 → 138 BPM → низкая стабильность)
  - `cancellation_discards_result_and_does_not_cache` (отмена сессии)
  - `persistent_versioned_cache_roundtrip` (дисковый кеш `schema_version = 2`)
- **Сборка и установка (`./scripts/dev-ios.sh -j 2`):** `FlowlyCore.xcframework` (`aarch64-apple-ios`) + `Flowly.app` собраны (`BUILD SUCCEEDED`, 38s), установлены и запущены по Wi-Fi на `iPhone 812`.

---

## 5. Критерии физической проверки на iPhone 812

1. Запустить трек → открыть **Song DNA** → убедиться, что статус переходит в **«Готово»** (или **«Анализируется» → «Готово»**), отображаются реальные BPM, тональность/Camelot, LUFS, форма волны и нет фиктивных `120 BPM`.
2. Повторно открыть **Song DNA** для уже проанализированного трека (и после перезапуска приложения) → данные загружаются мгновенно из дискового кеша без повторного анализа.
3. Быстро переключить несколько треков подряд → интерфейс, свайпы, воспроизведение и Lyrics V2 остаются плавными, устаревшие задачи анализа отменяются.
4. Проверить существующий редактор кастомных переходов (`TransitionEditorView`) → формы волны и редактирование переходов работают без регрессий.
