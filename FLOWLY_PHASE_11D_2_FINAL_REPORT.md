# Итоговый отчёт: Phase 11D.2 — Final Foundation Stabilization (`FLOWLY_PHASE_11D_2_FINAL_REPORT.md`)

**Дата:** 2026-12-15  
**Статус:** Реализация завершена, **28/28** Rust-тестов пройдены (`cargo test -p flowly-core -j 2`), `FlowlyCore.xcframework` пересобран, приложение собрано (`BUILD SUCCEEDED`, `29s`) и установлено на `iPhone 812`. **Phase 11D / 11D.2 НЕ считаются принятыми до подтверждения пользователем на физическом iPhone 12 (iOS 27).**  
**Коммиты:** `ac77734` (корневой репозиторий) и `88116a5` (`ios/Flowly/Flowly`).

---

## 1. Подтверждённые причины дефектов и что уже существовало

1. **Подмена «Моей волны» медиатекой (`crates/flowly-core/src/providers/yandex.rs:937–1003`):**
   - `fetch_wave_tracks_excluding` проглатывал ошибки `rotor_session_tracks` (`if let Ok(...)`) и при пустом `collected` молча подставлял `self.fetch_liked_tracks()`.
2. **Превращение обычных очередей в Волну и размытие `PlaybackContext` (`PlayerStore.swift`):**
   - Типизированный `PlaybackContext` и `queueGeneration` уже были введены в Phase 11D.1, но в `playNext` ветка `else` при окончании обычного плейлиста/альбома всё ещё вызывала `startWave(...)`, а пустой `currentContextName` мог не иметь нейтрального названия.
3. **Навигация в «Любимые треки» (`LibraryView.swift`, `ContentView.swift`):**
   - Нажатие на карточку «Любимые» на Home и на заголовок `likedHeroCard` в Медиатеке либо сразу запускало музыку, либо не открывало полноценный экран коллекции.
4. **Анализ первого реального Performance Report (переход `Eco → Thermal` после серии быстрых скипов за ~165с):**
   - **Подтверждённая причина нагрузки:** в `PlayerStore.swift` на каждом `playTrack` запускался неотменяемый `Task { TrackAnalyzer.shared.analyze(...) }`, а в `TrackAnalyzer.swift` отсутствовали отмена при скипах и дедупликация параллельных задач — при быстрых скипах десятки задач декодировали `AVAudioFile` и считали `vDSP_dotpr` одновременно.
   - В `AudioEngineManager.swift` real-time tap уже был переведён в Phase 11D на value-type `VisualizerTapSample` под `OSAllocatedUnfairLock` без аллокаций и без `Task { @MainActor }`.

---

## 2. Реализованные изменения

### 2.1. Rotor Integrity (`crates/flowly-core/src/providers/yandex.rs`)
- Удалён скрытый фолбэк в `self.fetch_liked_tracks()`.
- Ошибки `rotor_session_tracks` теперь пробрасываются наверх (`?`), а пустой итог возвращает явную `ProviderError::Api`.
- Добавлена функция `finalize_rotor_batch` (сохраняющая треки, если они реально рекомендованы Rotor, без слепого исключения любимых) и unit-тест `rotor_empty_or_invalid_response_never_falls_back_to_library`.

### 2.2. Playback Context и разделение Wave / Shuffle / Repeat / AutoMix (`PlayerStore.swift`)
- `PlaybackContext` различает персональную «Мою волну», «Волну по артисту» (`artist:`), «Волну по треку» (`track:`), «Любимые треки», плейлисты, альбомы, артистов, поиск, чарт и нейтральную `"Очередь"`.
- В `playNext`:
  - Догрузка `core.waveNext()` выполняется **только** при `playbackContext.isWave` и совпадении `queueGeneration` + `authGeneration`.
  - Обычные плейлисты, альбомы и медиатека при окончании очереди **не превращаются в Волну**: при `repeatMode == .all` переходят на `queue[0]`, при `repeatMode == .off` корректно останавливаются.

### 2.3. Любимые треки — полноценная коллекция (`LibraryView.swift`, `ContentView.swift`)
- Реализован `LikedTracksDetailView`: обложка с сердцем в стиле Atmosphere, «Любимые треки», `playerStore.displayedLikedCount`, кнопки «Слушать» и «Перемешать» (устанавливают `PlaybackContext.likedTracks`), поиск, сортировка («Недавние», «По названию», «По артисту»), кнопка офлайн-загрузки и ленивый `LazyVStack` на `SwipeableTrackRow`.
- Тап по карточке на Home (`ContentView.swift`) и по шапке `likedHeroCard` в Медиатеке (`LibraryView.swift`) открывает `LikedTracksDetailView` без изменения воспроизведения.

### 2.4. Performance Lab 2.0 и `TrackAnalyzer` (`PerformanceCoordinator.swift`, `PerformanceLabView.swift`, `TrackAnalyzer.swift`, `PlayerStore.swift`)
- `TrackAnalyzer`: добавлена дедупликация `inFlight` и проверки `Task.isCancelled` перед тяжёлыми этапами; `PlayerStore` хранит `analysisTask` и отменяет его при смене трека, выходе и в режиме `.eco`/`.thermal` (`shouldDeferHeavyAnalysis`).
- `PerformanceCoordinator`: запись 1 Гц семплов CPU и Memory Footprint в фоне при активной сессии (с автостопом через 60 минут), расчёт `MetricStats` (`count`, `min`, `avg`, `p95`, `max`), начальный/конечный `thermalState`.
- `PerformanceLabView`: поле названия сессии, отображение статистики `min/avg/p95/max`, экспорт TXT + JSON с `playbackContextType` (без пользовательских названий плейлистов, токенов, UID, истории, поиска и подписанных URL).

---

## 3. Тесты, сборка и диск

- **Rust-тесты (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):** **28 passed, 0 failed**.
- **Сборка и установка:**
  - `FlowlyCore.xcframework` пересобран (`23s`).
  - `./scripts/dev-ios.sh -j 2`: **`BUILD SUCCEEDED`** (`29s` Xcode, `3s` установка на `iPhone 812`, `0s` запуск).
- **Свободное место на `/`:** до начала `8.6 GiB` → после `cargo test` `8.5 GiB` → после сборки/установки ~`8.5 GiB`.

---

## 4. Оставшиеся риски и непроверенные сценарии

- Интерактивная проверка на физическом `iPhone 12 (iOS 27)` ещё не проведена (только сборка и установка).
- Определение точной причины нагрева в 165-секундной сессии требует повторного замера в `Flowly Performance Lab 2.0` после исправления отмены `TrackAnalyzer`.

---

## 5. Краткий чек-лист ручной проверки на iPhone 12

1. **«Моя волна»:** запуск с Home и при ошибке сети/авиарежиме → рекомендации Rotor (или явная ошибка без подмены библиотекой).
2. **Плейлисты и «Любимые треки»:** тап по карточке открывает `LikedTracksDetailView` без старта музыки; при окончании очереди плейлист не превращается в Волну.
3. **Жесты и Uncut в `FullPlayerView`:** свайп влево/вправо переключает трек и сразу возвращает обложку в центр; свайп вниз закрывает плеер; тап по `UNCUT` открывает компактный sheet.
4. **Performance Lab 2.0:** запуск сессии с названием → закрытие HUD → 1–2 минуты использования (включая скипы) → возврат в HUD → остановка и экспорт отчёта (проверить `min/avg/p95/max` и отсутствие персональных названий плейлистов).
