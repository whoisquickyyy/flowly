# Flowly — Phase 13D: Wave UX & Seamless Continuation — Final Report

**Статус:** Исходный код SwiftUI/iOS реализован и сохранён в ветке `ios-dev`. **Сборка и установка на `iPhone 812` не выполнялись**, так как свободное место на `/` составляет **`7.5 GiB`** (ниже порога `8 GiB`).

---

## 1. Native Wave Dislike (`FullPlayerView.swift`, `PlayerStore.swift`)

- В [`FullPlayerView.swift`](../../ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift) рядом с кнопкой лайка добавлена кнопка дизлайка (`hand.thumbsdown`), отображаемая **исключительно** при `playerStore.playbackContext.isWave`. Расположение элементов для обычных коллекций не изменено.
- В [`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift) исправлен двойной фидбек в `dislikeAndSkipCurrent()`:
  - Добавлена защита от повторных нажатий `isProcessingDislike` (синхронизирована с кнопкой и пунктом меню «Не нравится (пропустить)»).
  - `dislike` синхронно ставится в `rotor_deferred` через `core.waveQueueFeedback(kind: "dislike", trackId: track.id, playedSec: played)` до переключения трека, а `playNext(finished: false, skipRotorFeedback: true)` не дублирует `skip`.
  - В `setTrackDislikeWithContext(trackId: track.id, isWave: false)` передаётся `isWave: false`, чтобы не отправлять второй немедленный `dislike` мимо `rotor_deferred`.

---

## 2. Seamless Wave Continuation и диагностика задержек

### Подтверждённая причина ожидания в конце батча
1. Прежний `prefetch` запускался только **после** завершения `await playTrack(upcomingTrack)` (последовательно после скачивания/декодирования текущего трека).
2. При быстрых скипах `continueWave()` в конце очереди не переиспользовал уже запущенный `waveNextBatch`, а запускал второй запрос, который блокировался на `wave_fetch_lock` в Rust.
3. При добавлении нового батча в хвост очереди `preloadNextTrack()` не вызывался повторно для подготовки ближайшего следующего трека под AutoMix.

### Реализованные исправления
- **Единый коалесцируемый запрос пополнения (`wavePrefetchTask`):** в один момент времени активен максимум один запрос `waveNextBatch`. Если пользователь доходит до конца очереди, `continueWave` ожидает `wavePrefetchTask` вместо дублирующего сетевого вызова.
- **Адаптивный порог (`adaptiveWavePrefetchThreshold()`):** базовый порог `4` трека (`3` при `profile != .normal`), повышается до `6` при серии быстрых скипов (`>= 3` за 20 с) или высокой задержке Rotor (`> 1200 ms`). Запуск пополнения выполняется **параллельно** до `await playTrack(upcomingTrack)`.
- **Подготовка ближайшего трека без загрузки батчей FLAC:** при добавлении треков в хвост вызывается `preloadNextTrack()` (готовит 1–2 трека, 1 в Eco/Thermal, уважает `shouldAllowPrefetch`). Библиотека и `/similar` не подмешиваются; при ошибке сети сессия и текущая очередь сохраняются.
- **Wave Diagnostics ([`PerformanceCoordinator.swift`](../../ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift), [`PerformanceLabView.swift`](../../ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift)):** добавлены реальные замеры `lastRotorLatencyMs`, `lastUrlResolveMs`, `lastAudioPrepMs`, `prefetchHitCount`, `prefetchMissCount`, `queueStarvationCount`.

---

## 3. Проверка режима «Спокойное» (`mood:calm`)

- Подтверждено по коду `yandex.rs`: `mood:calm` преобразуется в `settingEnergy:calm` и отправляется в `POST /rotor/session/new` как `["user:onyourwave", "settingEnergy:calm"]`.
- **Выявленная причина утечки предыдущего настроения:** в `PlayerStore.startWave` при переключении, например, с «Бодрое» на «Спокойное», старый `prevTrack?.id` передавался как `currentTrackId` в `/rotor/session/new`, а незавершённый `wavePrefetchTask` от предыдущего настроения не отменялся.
- **Исправление:** `startWave` теперь отменяет `wavePrefetchTask` и передаёт `currentTrackId` только при совпадении `seed == prevSeed`; при смене настроения `queue` в `/rotor/session/new` остаётся чистым.
- **Ограничение:** серверная модель ранжирования Яндекса для `settingEnergy:calm` недоступна для инспекции со стороны клиента; наследование неэнергетических настроек аккаунта (`settingLanguage:*`, `settingDiversity:*`) из `rotor/wave/last` при выборе `mood:*` в `yandex.rs` запланировано на следующую сборку Rust Core после освобождения места на диске.

---

## 4. Состояние сборки и следующие шаги

- **Сборка:** заблокирована правилом ресурсного лимита (`df -h /`: **`7.5 GiB` свободно < `8 GiB`**). Ни Rust, ни Xcode не собирались.
- **После освобождения места на SSD (`>= 8 GiB`):** выполнить `./scripts/dev-ios.sh -j 2` (Swift-only, без `--force-rust`) для установки на `iPhone 812` и проверки чек-листа (дизлайк в Волне, бесшовное пополнение в конце батча, латентности в Performance Lab, смена на «Спокойное»).
