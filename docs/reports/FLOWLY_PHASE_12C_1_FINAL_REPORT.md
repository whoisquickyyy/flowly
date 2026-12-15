# Phase 12C.1 — Финальный отчёт: Scheduling, CPU, Smart Preload 2.0 и Loudness Normalization

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Фактические изменения

1. **Early Hardware Scheduling (`AudioEngineManager.swift`, `PlayerStore.swift`):**
   - Выделен отдельный ранний триггер `onPrepareAutoMixTransition` с `transitionPrepLeadSec`, рассчитываемым от `plan.outStartSourceSec` (`(fromDur - plan.outStartSourceSec) + 3.5 с`), чтобы подготовка и `AVAudioTime`-планирование выполнялись за ~3.5 с до начала перехода (устранена причина `Insufficient lead time for hardware schedule`).
   - В `AutoMixExecutionDiagnosticsSnapshot` разделены `startTimingErrorMs` (отклонение старта от `plannedStartSourceSec`) и `beatAlignmentErrorMs` (расстояние до ближайшей доли `outgoingBeatGridSec` только для beat-aligned стратегий), добавлен `plannedLeadTimeSec`.
2. **CPU Optimization (`TrackAnalyzer.swift`, `PerformanceCoordinator.swift`):**
   - На iPhone 12 / A14 (`isClassicRecommendedDevice`) и в `Eco`/`Thermal`/`Low Power Mode` параллельность `TrackAnalyzer` ограничена до **`1` воркера** (вместо 2).
   - Фоновый не-приоритетный анализ откладывается при `isAutoMixCriticalWindow == true` и делает уступку `2 мс` каждые 8 чанков.
   - Добавлена телеметрия именованных фоновых задач (`TrackedTaskRecord`: `TrackAnalyzer`, `Preload`, `AutoMixPrep`, причина запуска, длительность в мс, статус и причина отмены).
3. **Flowly Mix Indicator без скачков (`FullPlayerView.swift`):**
   - Для `proStatusRow` зафиксирована высота `22 pt` с плавной прозрачностью (`.opacity(hasAnyBadge ? 1 : 0)`), что исключает вертикальные сдвиги элементов при появлении бейджа `AutoMix`.
4. **Smart Preload 2.0 (`PlayerStore.swift`, `AudioEngineManager.swift`):**
   - Per-track `activePreloadTasks: [String: Task<String?, Never>]`: при скипах сохраняются актуальные загрузки в окне `[idx+1 ... idx+depth]` (без обрыва незавершённых скачиваний), а `playTrack` ожидает уже идущую загрузку (singleflight).
   - Адаптивная глубина (`adaptivePreloadDepth`): `3` в `Normal`, `4` в `Frequent Skip` (≥ 3 скипов за 60 с при ≥ 2 ГБ свободного места), `1` в `Eco`/`Thermal`/`LPM`.
   - Пред-открытие заголовка следующего трека (`prepareInactiveDeck(url:)`) без декодирования всего файла в RAM; при `isFrequentSkipMode` откладываются фоновый `TrackAnalyzer` и `Videoshot`, а для Wave при остатке `<= 4` вызывается `ensureWavePrefetchIfNeeded`.
5. **Loudness Normalization (`PlayerStore.swift`, `AudioEngineManager.swift`, `SettingsView.swift`):**
   - EBU R128 нормализация по уже закешированному `AudioAnalysisV2` (`integratedLufs`, `samplePeakDb` с запасом `-1.0 dBFS`), безопасный fallback (`1.0`) при отсутствии кеша без задержки старта и без скачков громкости при позднем анализе.
   - Устранено двойное усиление при `AutoMix`: `initialOutVol` берётся из `outgoingMixer.outputVolume` напрямую, `incomingMixer` получает `incomingGainLinear` (или `1.0` при выключенной нормализации) и сохраняет его после перехода и при `seek`.
   - В `SettingsView` («Аудио и Эффекты») добавлены тумблер **«Нормализация громкости»** и выбор уровня: **Тихий (`-19 LUFS`)**, **Обычный (`-14 LUFS`, по умолчанию)**, **Громкий (`-11 LUFS`)**.
6. **Performance Lab Diagnostics (`PerformanceLabView.swift`, `PerformanceCoordinator.swift`):**
   - Добавлены секции **`Smart Preload 2.0`** и **`Loudness Normalization`**, а также `recentTrackedTasks` в JSON-экспорте.

---

## 2. Результаты проверок и сборки

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** `63/63` пройдены (Rust Core в Phase 12C.1 не изменялся и не пересобирался).
- **Сборка и установка (`./scripts/dev-ios.sh -j 2`):**
  - Свободное место на `/` перед сборкой: `10 GiB`.
  - Rust Core: пропущен (кеш).
  - Xcode incremental build: **`BUILD SUCCEEDED` за 37 с**.
  - Установка на `iPhone 812` по Wi-Fi: **7 с**, запуск: **1 с** (итого **46 с**).

---

## 3. Ограничения

- Фактические значения `Start Timing Error`, `Beat Alignment Error`, `Skip-to-Audio` на последовательных скипах, пиковый CPU и срабатывание `Beat Blend` / `Phrase Mix` требуют подтверждения в живой сессии на `iPhone 812`.
- Встроенные аудио-ассеты без закешированного `AudioAnalysisV2` при первом проигрывании стартуют с безопасным fallback `0.0 dB` (без задержки старта) и нормализуются начиная со следующего проигрывания или перехода AutoMix после завершения фонового анализа.

---

## 4. Критерии физической проверки на iPhone 812

1. **AutoMix Scheduling:** проиграть несколько совместимых треков с готовым анализом → в `Performance Lab → AutoMix 2.0 Execution` статус проходит `Scheduled → Mixing → Completed` (без `Insufficient lead time`), `Planned Lead Time` ~`3–4 с`, подтверждается исполнение `Beat Blend` / `Phrase Mix`, интерфейс `FullPlayerView` не прыгает при появлении бейджа `AutoMix`.
2. **CPU Spikes:** в 3–4-минутной диагностической сессии `Performance Lab` пиковый CPU не уходит в постоянные ~195% за счёт 1 воркера `TrackAnalyzer` и пауз в фоне.
3. **Smart Preload 2.0:** выполнить 10–15 последовательных скипов на середине трека (интервал 5–20 с) → в `Performance Lab → Smart Preload 2.0` растут `Prepared Deck Hit` и `Cache Hit`, `Skip-to-Audio` для подготовленной деки минимален, повторные загрузки кешированных треков отсутствуют.
4. **Loudness Normalization:** проверить в **Настройки → Аудио и Эффекты** переключение `Вкл/Выкл` и режимов `-19 / -14 / -11 LUFS`; в `Performance Lab → Loudness Normalization` отображаются `Applied`, `Integrated / Target LUFS`, `Applied Gain dB` и `Peak Headroom` без двойного усиления при `AutoMix`.
