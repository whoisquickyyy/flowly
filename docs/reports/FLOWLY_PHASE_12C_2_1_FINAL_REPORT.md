# Phase 12C.2.1 — Smart Queue, Shuffle Engine & Queue Source: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)

---

## 1. Реализованные компоненты

1. **Mix Compatibility Engine (`crates/flowly-core/src/smart_queue/compatibility.rs`):**
   - Оценка совместимости пары треков (`0..100`) + `confidence` (`0..1`) по 5 конфигурируемым компонентам: Tempo & Beat Grid (`35%`, включая half/double-time BPM), Harmonic Compatibility (`25%`, Camelot Wheel), Energy Compatibility (`20%`), Entry/Exit Compatibility (`15%`), Structure & Vocal Proxy (`5%`).
   - Отсутствующие данные оцениваются нейтральным приором с пониженным `confidence`, а `predicted_strategy` согласуется с реальным `TransitionPlan`.

2. **Smart Queue Engine (`crates/flowly-core/src/smart_queue/queue_engine.rs`):**
   - Ограниченное окно кандидатов (`4–16`, `12` в `Normal`, `4` в `Eco`/`Thermal`/`LPM`) с bounded lookahead (2 перехода) только по уже закешированным `AudioAnalysisV2` (без скачивания/декодирования всей медиатеки).
   - Анти-голодание (`deferred_count >= 4`), разнообразие артистов, сохранение ручного `Play Next` (`is_manual_pinned`), защита альбомов и Rotor/Моей волны (`is_protected_context`), 100% сохранение треков без дубликатов и потерь.

3. **Shuffle Engine Reliability (`crates/flowly-core/src/smart_queue/shuffle.rs`, `PlayerStore.swift`):**
   - Равномерное перемешивание по алгоритму **Fisher–Yates** (`SystemRandomNumberGenerator` в Swift, `SplitMix64` с rejection sampling в Rust) без смещения к недавним трекам.
   - Корректное слияние догруженных/пагинированных батчей в несыгранный хвост (`merge_paginated_into_shuffled_tail`) и единая точка входа `playShuffled` во всех 6 UI-кнопках (`LibraryView`, `LikedTracksDetailView`, `PlaylistDetailView`, `ArtistView`, `TrendsView`, `ContentView`).

4. **FullPlayer Controls & Queue Layout Fix (`FullPlayerView.swift`, `ContentView.swift`, `SettingsView.swift`):**
   - Единый трёхрежимный переключатель **`PlaybackOrderMode`** (`Original Order` → `Shuffle` → `Smart Mix`) в `FullPlayerView` (тап циклично переключает режим, долгое нажатие открывает компактное меню; при активном Smart Mix отображается компактная подпись под кнопкой, а в Rotor/Волне кнопка заблокирована).
   - Исправлена вёрстка `TaurusQueueSheet`: заголовок «Очередь» и название Bluetooth-выхода не переносятся и не обрезаются, дублирующие кнопки управления удалены, в нижней части размещена компактная трёхрежимная плитка порядка воспроизведения.

5. **Queue Source Investigation & Full-Collection Fix (`HomeSnapshotCache.swift`, `yandex.rs`, `lib.rs`, `PlayerStore.swift`, `LibraryView.swift`):**
   - **Подтверждённая первопричина:**
     1. `HomeSnapshotCache.swift:193` сохранял только `Array(likedTracks.prefix(150))` (150 последних добавленных треков), а `PlayerStore.swift:567, 712` восстанавливал `likedTracks` из этого частичного снимка.
     2. `LikedTracksDetailView` (`LibraryView.swift:624, 703`), `LibraryView.swift:265` и `ContentView.swift:803, 1690` передавали этот 150-трековый UI-снимок напрямую в `playShuffled` / `playTrack`, пока фоновый `fetch_liked_tracks()` выполнял ~32 HTTP-запроса.
     3. `PersistedPlayerState` (`PlayerStore.swift:3331`) ограничивал восстановленную очередь 60 треками, а при завершении `loadLibrary()` в режиме `.smartMix` новые треки дописывались в конец без пересчёта Smart Mix.
     4. `evaluateSmartQueueIfNeeded()` (`PlayerStore.swift:2947–2948`) брал только `tailTracks.prefix(12)` — при очереди в Original Order или частичном снимке Smart Mix видел только 12 последних добавленных треков.
   - **Исправление:**
     - В Rust (`yandex.rs`, `lib.rs`) добавлены `fetch_liked_track_ids()` (один лёгкий HTTP GET для получения полного упорядоченного списка ID) и `fetch_tracks_by_ids(trackIds:)` (ленивая батч-гидрация метаданных).
     - В `HomeSnapshotCache.swift` сохраняется полный упорядоченный список `orderedLikedTrackIds` (~30 KB для 3163 IDs) без ухудшения Instant Launch.
     - `PlayerStore.playLikedTracks` строит очередь из полного списка ID (с ленивыми placeholder-элементами и фоновой догрузкой метаданных для ближайших 24 треков в очереди).
     - В `evaluateSmartQueueIfNeeded()` при `tailTracks.count > windowSize` формируется стратифицированный репрезентативный пул кандидатов по **всей** оставшейся коллекции до применения ограниченного окна Smart Queue (`4–12`), без скачивания и анализа всей медиатеки.

6. **Playback Queue History & Navigation Integrity (`crates/flowly-core/src/smart_queue/timeline.rs`, `PlayerStore.swift`):**
   - **Подтверждённая первопричина:** `playPrevious()` (`PlayerStore.swift:1740`) удалял последний трек из `history` и вызывал `playTrack(prev)`, который заново добавлял текущий трек обратно в `history`, разрушая историю при повторных нажатиях Previous; при возврате вперёд (`Next`) `evaluateSmartQueueIfNeeded()` мог пересортировать уже пройденные позиции, а поиск индекса через `firstIndex(where: { $0.id == currentTrack.id })` не различал повторяющиеся `track.id`.
   - **Исправление:** Реализована единая **Playback Timeline** с уникальными `queueEntryIds`, `currentQueueIndex` и `committedFrontierIndex` (`0...committedFrontierIndex` защищены от пересчёта Shuffle и Smart Mix). `playPrevious()` сдвигает указатель назад без разрушения будущей истории и без отправки Rotor feedback; `playNext()` возвращает сохранённую композицию; `PersistedPlayerState` сохраняет окно очереди, `queueEntryIds`, `currentQueueIndex`, `committedFrontierIndex`, `playbackOrderMode` и `accountKey` с изоляцией по аккаунтам.

7. **Диагностика в Performance Lab (`PerformanceCoordinator.swift`, `PerformanceLabView.swift`):**
   - Добавлены поля `availableTrackIdsCount`, `initialPlaybackQueueCount`, `queueSource`, `partialSnapshotUsed` в `Shuffle Engine` и `candidateSource` (`analyzedCandidateCount` уже присутствует) в `Smart Queue (12C.2.1)`.

---

## 2. Результаты тестов и сборки

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **`90/90` пройдены** (`1.36s`), включая:
  - `smart_queue::shuffle::tests::regression_3163_collection_with_150_partial_snapshot` (коллекция из 3163 треков + частичный UI snapshot из 150 треков);
  - **8 регрессионных тестов `smart_queue::timeline::tests`:** `A → B → C → Previous → Previous → Next → Next = C` в Original/Shuffle/Smart Mix, многократная навигация назад/вперёд, восстановление после перезапуска с изоляцией аккаунтов, Repeat One/All, Manual Play Next, повторяющиеся `track_id` с уникальными `entry_id`, отмена устаревшего `queue_generation`, отсутствие перегенерации при обычном skip.
- **`./scripts/dev-ios.sh -j 2`:**
  - Rust Core + UniFFI + `FlowlyCore.xcframework`: **31 с**
  - Xcode (`** BUILD SUCCEEDED **`): **42 с**
  - Установка на `iPhone 812`: **8 с**
  - Итого: **1m 21s** (приложение запущено на `iPhone 812`).

---

## 3. Ограничения и критерии проверки на устройстве

- Физическая проверка полного списка ID (3163 трека), ленивой гидрации метаданных при скролле/переключении в Shuffle и Smart Mix, а также диагностических счётчиков `Queue Source` и `Candidate Source` в Performance Lab ожидает подтверждения на `iPhone 812`.
- Высокий `compatibilityScore` отражает расчётную совместимость по анализу и не гарантирует субъективного качества сведения без прослушивания.
