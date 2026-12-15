# Итоговый отчёт по Phase 11A — Audio Engine Foundation & Reliability

**Дата:** 2026-12-15  
**Платформа:** Flowly iOS (`ios/Flowly/Flowly/Flowly/`, Swift-only, без пересборки Rust Core / XCFramework)  
**Git-коммит (`ios/Flowly/Flowly`):** `3b6fa0c` (`fix(ios-audio): stabilize clock, dual-deck lifecycle, session recovery and NowPlaying (Phase 11A)`)  
**Статус:** Все исправления реализованы, собраны и установлены на физический `iPhone 812`; интерактивные сценарии на устройстве требуют ручной проверки по чек-листу.

---

## 1. Подтверждённые причины и реализованные исправления

### 1.1. Аудио-часы и конвертация Sample Rate
- **Причина дефекта:** В `AudioEngineManager.swift:505-543` (`liveCurrentTimeSec` и `updatePlaybackPosition`) позиция `playerTime.sampleTime` измеряется в частоте рендер-графа `playerTime.sampleRate` (обычно 48 000 Гц на iPhone и AirPods), но складывалась со `startFrame` и делилась на `file.processingFormat.sampleRate` (обычно 44 100 Гц для MP3/AAC). Это вызывало ускорение расчётного времени на ~8.8% (~16 секунд на 3-минутном треке) и преждевременный запуск AutoMix/crossfade.
- **Исправление (`AudioEngineManager.swift`):** Переведено на независимый расчёт секунд для каждого домена:
  `startSec = Double(startFrame) / file.processingFormat.sampleRate` + `renderedSec = Double(playerTime.sampleTime) / playerTime.sampleRate` с проверкой `> 0`.
- **Интеграция с Lyrics Engine V2:** `LyricsView.swift` использует `audioEngine.progress.currentTimeSec` и `audioEngine.liveCurrentTimeSec()`, поэтому исправление аудио-часов напрямую устранило дрейф строчной и пословной синхронизации на 48 кГц устройствах.

### 1.2. Жизненный цикл Dual-Deck и надёжность Crossfade
- **Причины дефектов:**
  - При `playLocalFile` без кроссфейда (`shouldCrossfade == false`) или при `seek(to:)` во время активного кроссфейда исходящая дека не останавливалась и продолжала играть до конца файла поверх нового трека.
  - Завершение кроссфейда (`t >= 1.0`) сбрасывало `isCrossfading = false` асинхронно через `Task { @MainActor }`.
  - В `applyVitrineDSP` при `isCrossfading == true` узлы `AVAudioUnitTimePitch` (`pitchA`/`pitchB`) принудительно снимались с bypass даже при `pitchCents == 0`.
- **Исправления (`AudioEngineManager.swift`):**
  - Введён `transitionGeneration` (в дополнение к `playbackGeneration`) для отсечения устаревших таймеров и колбэков переходов.
  - При `!shouldCrossfade` в `playLocalFile` и в `seek(to:)` неактивная дека принудительно останавливается, её микшер обнуляется, а переходный EQ (`deckEqA/B`) сбрасывается.
  - Завершение кроссфейда сбрасывает `isCrossfading = false` и `crossfadeTimer = nil` синхронно на MainActor.
  - В `applyVitrineDSP` `pitchA/B.bypass = !usePitch` выставляется единообразно независимо от `isCrossfading` (пользовательские настройки EQ/DSP сохраняются).

### 1.3. Audio Session, прерывания, Bluetooth и восстановление графа
- **Причины дефектов:**
  - Отсутствовал наблюдатель `.AVAudioEngineConfigurationChange` — при смене Bluetooth-профиля (HFP звонок → A2DP) или частоты граф останавливался без восстановления.
  - Обработчик `interruptionNotification` при `.ended` + `.shouldResume` запускал воспроизведение даже если трек был поставлен на паузу до прерывания.
  - `togglePlayPause()` не вызывал `AVAudioSession.sharedInstance().setActive(true)` перед `engine.start()`.
  - `routeChangeNotification` не ставил воспроизведение на паузу при `.oldDeviceUnavailable` (отключение наушников).
- **Исправления (`AudioEngineManager.swift`):**
  - Добавлен наблюдатель `.AVAudioEngineConfigurationChange` (`handleEngineConfigurationChange`) с защитой `isRecoveringConfiguration` (исключает дублирующее восстановление), переустановкой visualizer tap и восстановлением текущей позиции без продвижения очереди.
  - Добавлен флаг `wasPlayingBeforeInterruption`: автовозобновление срабатывает только если трек действительно играл до прерывания.
  - В `togglePlayPause()` добавлена активация `AVAudioSession` с обработкой ошибок `do/catch`.
  - При `routeChangeReason == .oldDeviceUnavailable` воспроизведение ставится на паузу.

### 1.4. Семантика завершения трека, таймеры и Gapless Foundation
- **Исправления (`AudioEngineManager.swift`):**
  - `node.scheduleSegment(...)` переведён на `completionCallbackType: .dataPlayedBack` с проверкой `!isRecoveringConfiguration && playbackGeneration == gen && isPlaying` — устранена ранняя обрезка последних 0.2–1.0 сек трека.
  - `positionTimer` и `crossfadeTimer` переведены в `RunLoop.main` с режимом `.common` (прокрутка списков больше не замораживает анимацию кроссфейда и обновление прогресса).

### 1.5. Now Playing и Real-time Audio Safety
- **Исправления (`NowPlayingService.swift`, `PlayerStore.swift`):**
  - В `NowPlayingService.update(...)` добавлен параметр `playbackRate: Float = 1.0` (передаётся `audioEngine.basePlaybackRate`).
  - Рендер full-cover клипа (`renderFullCoverClipAsync`) вынесен из кооперативного пула Swift на выделенную серийную очередь `motionRenderQueue` через `requestMediaDataWhenReady(on:)` (удалены `Thread.sleep` и `DispatchSemaphore.wait`), переиспользуется `sharedCIContext`.
  - В `configureHandlers` перед `addTarget` вызывается `removeTarget(nil)`.
  - В `AudioEngineManager.swift` гонка записи `lastVisualizerUpdate` с audio tap-потока устранена через `OSAllocatedUnfairLock<CFTimeInterval>`.

---

## 2. Изменённые файлы и результаты сборки

- `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift`
- `ios/Flowly/Flowly/Flowly/Audio/NowPlayingService.swift`
- `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift`
- Документ архитектуры: `FLOWLY_AUTOMIX_V2_PLAN.md`

**Сборка и установка (`./scripts/dev-ios.sh -j 2`, без `--force-rust`):**
- Rust Core: пропущен (использован существующий кеш).
- `xcodebuild` (`Debug`, `arm64`, `-jobs 2`): `** BUILD SUCCEEDED **` за 25 сек.
- Установка и запуск на физическом `iPhone 812` (`iPhone 12`, bundle `app.caracal657.orangutan8607`): установлено за 9 сек, запущено за 1 сек.

---

## 3. Разделение верификации и оставшиеся ограничения

- **Подтверждено статическим анализом и компиляцией:** корректность типов и сборки Swift, устранение всех выявленных в Phase 10 аудио-дефектов на уровне кода.
- **Требует ручной проверки на физическом устройстве (не тестировалось автоматически):**
  - Входящий звонок / Siri во время паузы и во время воспроизведения.
  - Переключение AirPods HFP ↔ A2DP и отключение проводных/BT-наушников.
  - Скип и перемотка в середине 4-секундного кроссфейда.
  - Точность скраббера Lock Screen при `speedRate != 1.0`.
- **Оставшиеся ограничения до Phase 12 (AutoMix 2.0):**
  - Истинный sample-accurate gapless (`AVAudioTime` pre-scheduling на неактивной деке) и 3-полосный EQ crossover пока не реализованы (описаны в `FLOWLY_AUTOMIX_V2_PLAN.md`).
  - Неконфигурированный `kAudioUnitSubType_DynamicsProcessor` в мастер-цепочке остаётся со стандартными порогами до настройки DSP/AutoMix 2.0.
