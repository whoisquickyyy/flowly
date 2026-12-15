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

## 4. Performance Recovery (iPhone 12 / iOS 27)

1. **Прокрутка Home ([`ContentView.swift`](../../ios/Flowly/Flowly/Flowly/UI/ContentView.swift)):**
   - Изолирован `scrollOffset` внутри `HomeScrollBackdropHost` (`let content: Content`) с квантованием шага в `HomeScrollOffsetModifier` (шаг `4 pt`, остановка invalidation ниже `280 pt`). Прокрутка Home больше не вызывает пересчёт `HomeView.body`, `scrollContent`, `headphonesTracks` и `favoriteArtists`.
2. **Открытие/закрытие FullPlayer и горизонтальные свайпы обложки ([`FullPlayerView.swift`](../../ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):**
   - Два дорогостоящих offscreen-прохода `.blur(radius: 44)` + `.blur(radius: 62)` за обложкой заменены на лёгкий `RadialGradient` halo.
   - Удалены конкурирующие неявные `.animation(.easeInOut(duration: 0.65), value: currentTrack?.id / currentArtwork)` с `baseCard`, мешавшие 60 Гц горизонтальному свайпу.
   - Волны `AtmosphereBackground` в `FullPlayerView` автоматически ставятся на паузу при `gesturePhase != .idle`.
3. **Длительная сессия и фоновая запись телеметрии ([`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift), [`PerformanceCoordinator.swift`](../../ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift), [`PerformanceLabView.swift`](../../ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift)):**
   - Ограничен размер `resolvedPathCache` до 120 записей (`cacheResolvedPath`), чтобы словарь не рос бесконечно за 30+ минут прослушивания.
   - В `PerformanceCoordinator` добавлена фоновая запись временных рядов `DiagnosticSample` (CPU, `memoryMB`, `thermalState`, `CADisplayLink` `estimatedHz`, `maxFrameDeltaMs`, `activeTaskCount`, счётчик хитчей `> 33.3 ms`) при закрытом экране Performance Lab с экспортом в JSON-отчёт.

---

## 5. Сценарий физического тестирования (после сборки)

> **Статус сборки:** заблокирована правилом ресурсного лимита (`df -h /`: **`7.5 GiB` свободно < `8 GiB`**). После освобождения места (`>= 8 GiB`) выполнить `./scripts/dev-ios.sh -j 2` и провести проверку на `iPhone 812`:

1. **Холодный старт:** закрыть приложение, запустить заново, открыть Настройки → Performance Lab → **Start Diagnostic Session** («30m-Wave-Test») и закрыть Performance Lab.
2. **30-минутный прогон:**
   - Запустить «Мою волну», затем переключиться на «Спокойное» (`mood:calm`) и прослушать/пролистать 15+ треков, используя кнопку дизлайка в FullPlayer.
   - Каждые 5 минут: плавно прокручивать **Home** вверх-вниз, открывать/закрывать **FullPlayer** 3–5 раз подряд и делать горизонтальные свайпы обложек.
   - Проверить отсутствие пауз в конце батча и корректность `Wave Diagnostics`.
3. **Сбор отчёта:** через 30 минут открыть Performance Lab → **Stop Diagnostic Session** → **Export** и оценить `Cadence (min/avg/max)`, `Hitches (>33.3ms)`, рост `Memory` и `lastRotorLatencyMs` по реальному `flowly_perf_report.txt`.
