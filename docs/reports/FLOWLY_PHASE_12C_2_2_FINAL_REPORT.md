# Phase 12C.2.2 — Tempo Reliability, Queue Source & Timeline Integrity: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  
**Свободное место на Mac:** `9.8Gi` на `/`

---

## 1. Аудит и исправленные первопричины

1. **AutoMix Tempo Stability (7/7 `Smooth Fade` в `flowly_perf_report 7.txt`):**
   - **Причина:** `estimate_tempo_stability` (`crates/flowly-core/src/audio_analyzer/dsp.rs`) оценивал худшее отклонение (`max_dev`) по трём окнам, включая тихие вступления и синкопированные суб-гармоники, а `build_transition_plan` (`transition_planner/planner.rs`) проверял только глобальную `tempo_stability >= 0.65`.
   - **Исправление:** Фильтрация тихих окон (`< 22%` медианной энергии), проверка поддержки глобального пульса (`1x`/`2x`/`0.5x`), p75-агрегация и добавление локальной стабильности зон перехода (`head_tempo_stability`, `tail_tempo_stability`) + `downbeat_confidence`. `TransitionPlanner` и `Smart Queue` проверяют локальную стабильность зоны перехода (`>= 0.65`), не ослабляя пороги.

2. **P0 — Collection Source & 150-ID Snapshot Cap (`flowly_perf_report 8.txt`):**
   - **Причина:** На Instant Launch `isAuthorized` уже `true` (`.cachedAwaitingValidation`), поэтому `.task(id: playerStore.isAuthorized)` в `ContentView` срабатывал до `verifyAndSignIn` и не перезапускал `loadLibrary()` после авторизации; `HomeSnapshotCache` хранил только 150 `likedTracks`.
   - **Исправление:** Добавлены `fetch_liked_track_ids()` и `fetch_tracks_by_ids()` в Rust Core (`yandex.rs`, `lib.rs`); `orderedLikedTrackIds` сохраняется в `HomeSnapshotCache`; `verifyAndSignIn` запускает `loadLibrary()` при неполном кеше; `playLikedTracks` и `playShuffled` строят очередь по всей коллекции с ленивой гидрацией метаданных ближайших 24 треков.

3. **P0 — Playback Queue History & Navigation Integrity:**
   - **Причина:** `playPrevious()` удалял последний трек из `history` и вызывал `playTrack()`, который снова дописывал текущий трек в `history`; `evaluateSmartQueueIfNeeded()` пересортировывал уже пройденные позиции.
   - **Исправление:** Внедрена единая **Playback Timeline** (`crates/flowly-core/src/smart_queue/timeline.rs`, `PlayerStore.swift`) с уникальными `queueEntryIds`, `currentQueueIndex` и `committedFrontierIndex`. `Previous`/`Next` перемещают указатель без разрушения истории и без отправки лишних Rotor feedback.

4. **P0 — Smart Queue Regeneration (Sparkles) & State Contradiction:**
   - **Причина:** Верхняя кнопка Sparkles вызывала `appendSimilarToQueue()` вместо генерации по коллекции, а `smartQueueDiagnostics.state` сохранял устаревшее `"Disabled (Shuffle)"` при восстановлении `.smartMix`.
   - **Исправление:** Разделены нижний переключатель `PlaybackOrderMode` и верхняя кнопка Sparkles (`regenerateSmartQueue()`), которая строит новую Smart Queue из всей текущей коллекции даже после очистки очереди; `updateShuffleDiagnostics()` синхронизирует оба блока диагностики.

5. **P1 — Adaptive Audio Analysis (Thermal/Eco), Start Timing & Performance:**
   - `AnalysisCache` (`cache.rs`) повысил схему до v3 с безопасным fallback-чтением `audio_analysis_v2/` в Thermal/Eco (сохранение кешированных LUFS и BPM/Key без тяжёлого пересчёта); при восстановлении `Thermal/Eco -> Normal` возобновляется анализ текущего и следующего трека.
   - `TransitionPlanner` разделяет `"Audio analysis not ready"` и `"Low BPM or beat grid reliability"`, добавлены поля диагностики (глобальная/локальная стабильность, confidence, `half_double_interpretation`, `failed_condition_detail`, `rejected_strategies`).
   - `TrackAnalyzer.swift`: 1 воркер для устройств `<= 4.5 GB` RAM, размер чанка увеличен с `16 384` до `65 536` фреймов.
   - `AudioEngineManager.swift`: при устаревшем `outgoingRenderTime.hostTime` (> `50 ms`) `targetHostTime` привязывается к актуальному `mach_absolute_time()`.
   - `PerformanceLabView.swift`: добавлен `buildIdentifier` (`1.0 (1) • Phase 12C.2.2`).

---

## 2. Результаты тестов и сборки

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **`94/94` пройдены** (`2.07s`), включая:
  - 3 новых интеграционных PCM → `AudioAnalyzerV2` → `TransitionPlanner` теста (steady/syncopated trap, quiet intro + phrase pause + half/double, varying tempo);
  - регрессионный тест `regression_3163_collection_with_150_partial_snapshot`;
  - 9 регрессионных тестов `PlaybackTimeline` (включая `clear_queue_then_sparkles_regenerates_non_empty_smart_queue`).
- **`./scripts/dev-ios.sh -j 2`:**
  - Rust Core + `FlowlyCore.xcframework`: **31 с**
  - Xcode (`** BUILD SUCCEEDED **`): **39 с**
  - Установка на `iPhone 812` по Wi-Fi: **5 с**
  - Итого: **1m 16s** (приложение запущено на устройстве).

---

## 3. Критерии физического тестирования на iPhone 812

1. **Collection Source:** в Performance Lab `Available Track IDs` совпадает с полной коллекцией (~3168), `Partial Snapshot Used = No`.
2. **AutoMix Tempo Stability:** на совместимых треках с устойчивым локальным ритмом выбираются `BeatBlend` / `PhraseMix` / `BassSwap` вместо массового `Smooth Fade`.
3. **Timeline Navigation:** `A → B → C → Prev → Prev → Next → Next` возвращает `C` во всех режимах (`Original`, `Shuffle`, `Smart Mix`).
4. **Clear Queue → Sparkles:** очистка очереди корзиной и нажатие Sparkles генерируют новую непустую Smart Queue из всей коллекции.
5. **Thermal/Eco & Timing:** при переходе в Eco/Thermal кешированная громкость/анализ продолжают работать, при восстановлении в Normal анализ возобновляется; `Start Timing Error` без выбросов `-584 ms`.
