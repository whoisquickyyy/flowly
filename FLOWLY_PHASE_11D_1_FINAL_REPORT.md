# Итоговый отчёт: Phase 11D.1 — Functional Recovery & Regression Fixes (`FLOWLY_PHASE_11D_1_FINAL_REPORT.md`)

**Дата:** 2026-12-15  
**Статус:** Swift-часть реализована и установлена на `iPhone 812` (`BUILD SUCCEEDED`, коммит `1ca0a46` в `ios/Flowly/Flowly`). **Phase 11D / 11D.1 НЕ считаются принятыми до подтверждения пользователем на физическом iPhone 12 (iOS 27).**  
**Важно:** обнаружена подтверждённая корневая причина на стороне Rust (`crates/flowly-core/src/providers/yandex.rs:937, 987–1001`) — для полного устранения фолбэка «Моей волны» в библиотеку требуется одобрение пересборки `FlowlyCore.xcframework`.

---

## 1. Дефект 1: «Моя волна» воспроизводит треки из медиатеки вместо рекомендаций Rotor

- **Почему предыдущее исправление не помогло:**
  1. Проверка `currentContextName` на Swift-стороне не защищала от догрузки `core.waveNext()` в не-волновые очереди (`PlayerStore.swift:912`) и от нетипизированных переключений контекста.
  2. Главная подтверждённая причина находится в Rust Core — **`crates/flowly-core/src/providers/yandex.rs:937, 987–1001` (`fetch_wave_tracks_excluding`)**:
     - Строка `937`: `if let Ok((batch_id, batch)) = self.rotor_session_tracks(queue).await` **молча проглатывает** любую ошибку Rotor.
     - Строки `987–1001`: если `collected.is_empty()`, провайдер **молча вызывает `self.fetch_liked_tracks()` (библиотеку пользователя!)**, перемешивает её и возвращает как рекомендации «Моей волны».
- **Реализованные Swift-исправления (`PlayerStore.swift`, `ContentView.swift`):**
  - Введён типизированный `PlaybackContext` (`.wave(seed:)`, `.likedTracks`, `.playlist`, `.album`, `.artist`, `.search`, `.chart`, `.custom`) и `queueGeneration`.
  - В `playNext` догрузка `core.waveNext()` выполняется **только** при `playbackContext.isWave` и совпадении `queueGeneration` + `authGeneration`.
  - В `startWave` добавлена дедупликация, атомарное обновление `queueGeneration`/`playbackContext` только при непустом ответе и диагностическое событие `Wave` в `PerformanceCoordinator` (`req`, `src`, `rotorCount`, `accepted`, `dupRejected`, `qGen`, `inRotor`, `fallback=false`).
- **Требуемое Rust-исправление (ожидает одобрения пересборки XCFramework):**
  - **Файл и строки:** `crates/flowly-core/src/providers/yandex.rs:937–1003`.
  - **Суть:** заменить `if let Ok((batch_id, batch)) = self.rotor_session_tracks(queue).await` на возврат ошибки `?` при сбое Rotor и удалить фолбэк в `self.fetch_liked_tracks()` (`L987–1001`), возвращая явную `ProviderError::Api`, если Rotor не вернул треков.
  - **Требования к диску:** свободно **8.6 GiB**; инкрементальная пересборка `aarch64-apple-ios` через `./scripts/dev-ios.sh --force-rust -j 2` задействует существующий кеш (`target/aarch64-apple-ios`, 423 МБ) и требует ~0.3–0.6 GiB пиково (в пределах порога `> 8 GiB`).

---

## 2. Дефект 2: Горизонтальный свайп в `FullPlayerView` застревал и не переключал трек

- **Почему предыдущее исправление сломалось:**
  - В прошлой версии два конкурирующих `DragGesture` (дочерний `.gesture` на обложке и родительский `.simultaneousGesture` на корневом view) делили одно `@State var activeSwipeAxis`. В `onEnded` родительский обработчик успевал сбросить `activeSwipeAxis = nil` раньше дочернего, из-за чего дочерний обработчик видел `wasHorizontal == false` и не завершал переход или оставлял `coverDragX` смещённым.
- **Реализованное решение (`FullPlayerView.swift`):**
  - Две конкурирующие системы жестов заменены **одним единым конечным автоматом** `PlayerGesturePhase` (`.idle`, `.undecided`, `.horizontalDragging`, `.verticalDismissing`, `.committingTransition`, `.returningToOrigin`) на одном `DragGesture(minimumDistance: 20)`.
  - Добавлен `@GestureState private var isGestureActive`: при любой отмене жеста системой SwiftUI сбрасывает `isGestureActive` в `false`, что гарантированно возвращает `coverDragX = 0` и `dismissDragY = 0`.
  - Горизонтальное смещение ограничено `[-340, 340]`, вертикальное — `[0, 600]`. Переключение трека и закрытие плеера взаимно исключены. Сброс состояния также привязан к `.onChange(of: playerStore.currentTrack?.id)` и учитывает `accessibilityReduceMotion`.
  - Логируются только итоговые решения жеста в `PerformanceCoordinator` (`Gesture`), без спама на каждый кадр.

---

## 3. Дефект 3: Некорректное отображение popover Flowly Uncut

- **Причина:** нативный `.popover(...)` с `presentationCompactAdaptation(.popover)` в `proStatusRow` некорректно позиционировался относительно маленькой кнопки `UNCUT`.
- **Реализованное решение (`FullPlayerView.swift`):**
  - `.popover` заменён на компактный нативный `.sheet(isPresented: $showUncutInfo)` (`.presentationDetents([.height(210), .medium])`, `.presentationDragIndicator(.visible)`).
  - Включает заголовок **Flowly Uncut**, иконку `checkmark.seal.fill` в динамическом акценте `effectiveAccentColor`, подзаголовок **«Без цензуры. Как задумано.»**, пояснение `uncutStatus.explanationRu` и кнопку **«Закрыть»**.

---

## 4. Дополнительные исправления по скриншотам с iPhone 12 (Phase 11D.1)

- **Регрессия смещённой обложки при загрузке трека (`FullPlayerView.swift`):**
  - **Причина:** `commitHorizontalTrackTransition` ожидал завершения `await playerStore.playNext(...)` перед сбросом `coverDragX = 0` и `gesturePhase = .idle`, поэтому на всё время сетевой загрузки обложка оставалась сдвинутой за край экрана.
  - **Исправление:** запуск `playerStore.playNext`/`playPrevious` полностью отвязан от визуального восстановления — `coverDragX` возвращается в `0` сразу после 145 мс анимации свайпа (или мгновенно при `Reduce Motion`), а `.onChange(of: playerStore.currentTrack?.id)` всегда сбрасывает жесты.
- **Нижний отступ на Home и редакционный футер (`ContentView.swift`):**
  - **Причина:** на iOS 26+ `TabView` с `.tabViewBottomAccessory` уже добавляет системный нижний inset под мини-плеер и таб-бар, а `.padding(.bottom, AtmosphereSpacing.dockClearance)` (172 pt) дублировал отступ и создавал пустую чёрную зону.
  - **Исправление:** на iOS 26+ используется `homeBottomClearance = 24 pt` (на iOS < 26 сохраняется `dockClearance`), а в конец прокручиваемого `HomeView` добавлен сдержанный футер `flowly.` + `Music is a feeling.`.
- **Инвентаризация `TransitionEditorView` и планы `ArtistDetailView` (Phase 13A / 12D):**
  - Обновлён [FLOWLY_AUTOMIX_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_AUTOMIX_V2_PLAN.md) с разделением контролов редактора на подключённые к аудио-движку, оценочные (`TrackAnalyzer`) и презентационные.
  - Для Phase 13A зафиксированы будущие доработки `ArtistDetailView` (избранное артиста, локализованный счётчик слушателей, дискография, свежие релизы, популярные треки, похожие артисты, станция Rotor по артисту, нативное сворачивание hero).

---

## 5. Performance Lab follow-up

- Добавлены события `Wave` (запрос, счётчики Rotor, `qGen`), `Context` (смена контекста воспроизведения) и `Gesture` (фиксация оси, отмена, коммит).
- **Активация `Eco`:** в `PerformanceCoordinator` профиль `.eco` включается при `ProcessInfo.processInfo.isLowPowerModeEnabled == true` или `thermalState == .fair` (без поллинга, по системному уведомлению `.NSProcessInfoPowerStateDidChange` / `.thermalStateDidChangeNotification`).

---

## 5. Сборка, диск и чек-лист проверки на iPhone 12 (iOS 27)

- **Сборка и установка (`./scripts/dev-ios.sh -j 2`, без `--force-rust`):** **`BUILD SUCCEEDED`** (`29s` Xcode, `2s` установка на `iPhone 812`, `1s` запуск).
- **Свободное место на `/`:** **8.6 GiB**.
- **Чек-лист для пользователя:**
  1. Горизонтальный свайп влево/вправо на обложке → плавно переключает трек и возвращает обложку в 0, не закрывая плеер.
  2. Неполный/диагональный/отменённый свайп → плавно возвращается в центр без залипания.
  3. Вертикальный свайп вниз → закрывает плеер, не переключая трек; скролл текстов и полоса перемотки работают без конфликтов.
  4. Тап по бейджу `UNCUT` → открывается компактный нижний sheet «Flowly Uncut / Без цензуры. Как задумано.» с кнопкой «Закрыть».
  5. «Моя волна» при старте и поверх медиатеки + проверка событий `Wave`/`Gesture` в `Flowly Performance Lab` (если Rotor возвращает ошибку/пустоту, сообщить — потребуется одобрение на фикс `yandex.rs` и пересборку XCFramework).
