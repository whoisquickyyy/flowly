# Phase 12C.2.3 — Atmosphere Transition & Smart Mix Refinement: Отчёт

**Дата:** 2026-12-16  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  
**Свободное место на `/`:** `9.6Gi`

---

## 1. Реализованные функции

- **Atmosphere Transition (`FullPlayerView.swift`, `PlayerStore.swift`):**
  - Cross-dissolve исходящей (`previousArtwork`) и входящей (`currentArtwork`) обложек (максимум 2 изображения из существующего кеша, без покадровых обновлений `PlayerStore`), синхронизированный с `activeTransitionDurationSec` для AutoMix и `260 ms` для ручного Skip.
  - Плавная смена заголовка/исполнителя и интерполяция `effectiveAccentColor`; облегчённый режим прозрачности для `Classic` / `Eco` / `Thermal` / `Reduce Motion`.
- **AutoMix Cue Marker (`FullPlayerView.swift`, `PlayerStore.swift`):**
  - На `FlowlyDynamicSeekbar` отображаются маркер начала перехода (`outStartSourceSec`), полупрозрачная зона длительности микса (`durationSec`) и обратный отсчёт `MIX −XXs` / `MIXING` по реальному `TransitionPlan` с обновлением при перепланировании и сбросом при отмене/seek.
- **Smart Mix Refinement (`TrackAnalyzer.swift`, `PlayerStore.swift`):**
  - Накопление локального индекса проанализированных треков (`flowly_analyzed_track_ids`) при обычном прослушивании.
  - Приоритизация кешированных кандидатов по всей коллекции в `evaluateSmartQueueIfNeeded()` и `regenerateSmartQueue()` без массового скачивания медиатеки и без увеличения DSP-воркеров на A14.
- **Reliability (`PlayerStore.swift`, `AudioEngineManager.swift`):**
  - `NWPathMonitor` для автоматического восстановления `preloadNextTrack()` и догрузки частичной библиотеки при возврате/смене сети.
  - Синхронизация `autoMixReadiness.deckReady` с `hasInactiveDeckFile`.
- **Roadmap (`docs/ROADMAP.md`):**
  - Добавлен этап **Phase 12C.2.5 — Flowly Playlist Mix & Smart Reorder** (после **12C.2.4 AutoMix Live**).

---

## 2. Тесты и сборка

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **`94/94` пройдены** (`2.02s`).
- **Xcode (`xcodebuild ... -sdk iphoneos -jobs 2 ARCHS=arm64`):** **`** BUILD SUCCEEDED **`** за **34 с**.
- **`./scripts/dev-ios.sh -j 2`:** остановлен на этапе детекта устройства — `iPhone 812 (iPhone 12)` сейчас заблокирован/недоступен по Wi-Fi и USB (`Paired iPhone(s) found, but currently unavailable`).

---

## 3. Известные ограничения

- Установка и запуск текущей сборки 12C.2.3 на **iPhone 812** требуют разблокировать устройство (или подключить по USB) и повторить `./scripts/dev-ios.sh -j 2`.
- Эффективность приоритизации проанализированных кандидатов в Smart Mix растёт постепенно по мере накопления `flowly_analyzed_track_ids` в ходе обычного прослушивания.
