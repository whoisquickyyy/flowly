# Итоговый отчёт по Phase 11A.1 — Liquid Glass, Navigation & Lock Screen Artwork Hotfix

**Дата:** 2026-12-15  
**Платформа:** Flowly iOS (`ios/Flowly/Flowly/Flowly/`, SwiftUI / Swift only)  
**Git-коммит (`ios/Flowly/Flowly`):** `53f840f` (`fix(ios): native Liquid Glass TabView, FullPlayer cover and Lock Screen artwork sync (Phase 11A.1)`)  
**Статус:** Исправления реализованы, собраны и установлены на `iPhone 812`; интерактивные жесты и экран блокировки требуют ручной проверки на устройстве.

---

## 1. Liquid Glass, нативная навигация и презентация `FullPlayerView`

### 1.1. Деформация Liquid Glass и двойные контуры
- **Причина:** В `ContentView.swift` (`MiniPlayerBar` L1510-1515, `FlowlyTabBar` L232-257) и `FullPlayerView.swift` (L69-72, L168-171) применялся модификатор `.flowlyGlass(..., interactive: true)` вместе с дополнительным `.overlay { ...stroke(.white.opacity(0.11)) }`. На iOS 26 `.interactive()` вызывает растяжение/деформацию всей поверхности при касании или свайпе, а `.stroke`-оверлей дублировал системную границу Liquid Glass.
- **Исправление:** Убраны дублирующие `.stroke`-оверлеи на стеклянных поверхностях. В `MiniPlayerBar` внутри нативного `.tabViewBottomAccessory` полностью убран вложенный `.flowlyGlass(...)` (так как система сама оборачивает accessory в Liquid Glass); в fallback-версии `FlowlyTabBar` и `MiniPlayerBar` отключён `.interactive()` на контейнерных капсулах.

### 1.2. Нативный интерактивный Tab Bar (iOS 26+)
- **Причина:** Кастомный `FlowlyTabBar` на `Button` не поддерживал системный жест непрерывного перетаскивания пальца между вкладками.
- **Исправление (`ContentView.swift`):** На `iOS 26.0+` внедрён нативный `TabView(selection: $selectedTab)` с вкладками `Tab(..., value: .home)`, `.trends`, `.library`, отдельным системным поиском `Tab(..., value: .search, role: .search)`, брендовым акцентом `.tint(playerStore.brandAccentColor)` и `.tabViewBottomAccessory` для `MiniPlayerBar`. Для `iOS < 26` сохранён `legacyTabRoot` (системная плавающая капсула с перетаскиванием iOS 26 недоступна на старых версиях ОС без приватных API).

### 1.3. Артефакты презентации `FullPlayerView`
- **Причина:** `FullPlayerView` рендерился внутри `ZStack` с `.transition(.move(edge: .bottom).combined(with: .opacity))`, из-за чего в процессе анимации и интерактивного свайпа вниз сквозь полупрозрачный плеер просвечивали таб-бар и кнопка поиска.
- **Исправление (`ContentView.swift`, `FullPlayerView.swift`):** Презентация `FullPlayerView` переведена на нативный `.fullScreenCover(isPresented: $showFullPlayer)`, а в фон `FullPlayerView` добавлена непрозрачная базовая подложка `AtmospherePalette.oledBlack.ignoresSafeArea()`. Нижняя навигация полностью скрывается системой и не просвечивает ни при открытии, ни при интерактивном закрытии.
- **Системное ограничение:** При использовании `.fullScreenCover` не выполняется `matchedGeometryEffect` перелёт маленькой обложки из `MiniPlayerBar` в `FullPlayerView` (так как это разные иерархии `UIViewController`); вместо этого используется плавная модальная презентация без визуальных артефактов.

---

## 2. Синхронизация Lock Screen Artwork и Atmosphere Motion 2.0

### 2.1. Старая обложка с метаданными нового трека (подтверждённый баг)
- **Причина:** В `PlayerStore.playTrack` свойство `currentArtwork` не очищалось при переключении трека, а `nowPlaying.update(...)` и `nowPlaying.updateAnimatedArtwork(...)` вызывались сразу до завершения `loadArtwork(for:)`. В результате в `MPNowPlayingInfoCenter` публиковались название/артист нового трека со старым `UIImage` (а клип старой обложки даже кешировался под именем нового `trackId`). Отсутствовали токены поколения загрузки и сброс `MPMediaItemPropertyArtwork`.
- **Исправление (`PlayerStore.swift`, `NowPlayingService.swift`):**
  - Введены `artworkGeneration`, `artworkTask` и `videoshotTask` в `PlayerStore`, а также `activeGeneration` и `resetForTrackSwitch(trackId:generation:)` в `NowPlayingService`.
  - При переключении трека `currentArtwork` немедленно сбрасывается в `nil`, старые задачи загрузки отменяются, а `MPNowPlayingInfoCenter` очищает `MPMediaItemPropertyArtwork` и animated artwork ключи.
  - Асинхронные ответы `loadArtwork` и `loadVideoshot` применяются только при совпадении `artworkGeneration == generation && currentTrack?.id == track.id`.

### 2.2. Atmosphere Motion 2.0 и энергоэффективность
- **Улучшения (`NowPlayingService.swift`):**
  - Рендер full-cover клипа повышен с 15 fps (`540×720`, 30 кадров) до **30 fps, 90 кадров (3.0с)** в разрешении `720×960` (3:4) / `720×720` (1:1) с бесшовным косинусным циклом масштабирования (`1.0 + 0.024 * (0.5 - 0.5 * cos(2πt))`), aspect-fill без чёрных рамок и битрейтом `2_500_000`.
  - Добавлена проверка `ProcessInfo.processInfo.isLowPowerModeEnabled` и `thermalState` (`.serious` / `.critical`) — при энергосбережении/нагреве видео-рендер пропускается, используется статическая обложка.
  - Внедрено LRU-ограничение дискового кеша `flowly_lock_motion` до **150 MB** (`pruneMotionCacheIfNeeded`).

---

## 3. Сборка, файлы и верификация

- **Изменённые файлы:** `ContentView.swift`, `FullPlayerView.swift`, `NowPlayingService.swift`, `PlayerStore.swift`.
- **Сборка и установка (`./scripts/dev-ios.sh -j 2`, без `--force-rust`):** `** BUILD SUCCEEDED **` за 22 сек, установлено за 9 сек, запущено на `iPhone 812`.
- **Непроверенные автоматически сценарии (требуют ручной проверки на iPhone 812):**
  - Непрерывный свайп пальцем по нативному Liquid Glass `TabView` и отдельной кнопке поиска.
  - Отсутствие деформации мини-плеера и просвечивания при открытии/закрытии `FullPlayerView`.
  - Быстрые скипы треков, переход animated ↔ static artwork на экране блокировки, Low Power Mode, AutoMix-переходы.
