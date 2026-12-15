# Flowly — Phase 13D.2 Final Report: Atmosphere Final Polish & Classic Mode

**Дата:** 2026-12-15  
**Ветка:** `ios-dev`  
**Целевое устройство:** `iPhone 812` (iPhone 12, A14 Bionic, 4 GB RAM, 60 Hz, iOS 27)  
**Тип сборки:** Swift-only (`./scripts/dev-ios.sh -j 2`), без пересборки Rust Core и `FlowlyCore.xcframework`.

---

## 1. Реализованные изменения

### 1.1 Atmosphere Classic — полноценный облегчённый режим
- **`ContentView.swift`:**
  - `ContentView.body` теперь переключается между `nativeTabRoot` (при `effectiveVisualStyle == .glass` на iOS 26+) и `legacyTabRoot` (при `effectiveVisualStyle == .classic`), передавая `.environment(\.flowlyVisualStyle, effectiveStyle)`.
  - В `legacyTabRoot` используется матовый floating tab bar (`FlowlyTabBar`) и матовый `MiniPlayerBar` без `glassEffect`, `Material` и backdrop blur.
  - Переключение между `Glass` и `Classic` (включая `Adaptive` через `PerformanceCoordinator`) не пересоздаёт `PlayerStore`, очередь, воспроизведение или `selectedTab`.
  - В `legacyTabRoot` `tabContent` переведён на `ZStack` с сохранением состояния вкладок (`NavigationStack`, позиция прокрутки и состояние поиска не сбрасываются при переключении вкладок). Одновременно отображается только одна панель вкладок.
- **`FullPlayerView.swift` & UI surfaces:**
  - Добавлены модификаторы `flowlySurface(in:)` и `flowlySheetBackground()`, которые в режиме `.classic` заменяют `.ultraThinMaterial` на матовый непрозрачный `AtmospherePalette.surface.opacity(0.94)` / `AtmospherePalette.oledBlack`.
  - Заменены оставшиеся кастомные `.ultraThinMaterial` подложки в `ContentView.swift`, `FullPlayerView.swift`, `SearchView.swift`, `TrendsView.swift`, `LyricsView.swift`, `LibraryView.swift`, `EqualizerSheet.swift`.
  - Анимации сохраняют плавность 60 Гц без искусственного ограничения до 30 FPS; в Classic отключены только тяжёлые стеклянные/блюр-проходы и декоративные волны/зерно.

### 1.2 Ограничения системного Liquid Glass (iOS 26/27)
- В режиме `Atmosphere Glass` системные `TabView`, `tabViewBottomAccessory`, системные navigation bars, context menus и system sheets используют нативный системный Liquid Glass, который управляется UIKit/SwiftUI и не отключается публичными API без отказа от нативных системных контейнеров.
- В режиме `Atmosphere Classic` собственные компоненты (включая таб-бар, мини-плеер, кнопки плеера, боковое меню, карточки, тосты и подложку очереди) полностью переведены на матовые непрозрачные поверхности без приватных API Apple.

### 1.3 Flowly Sidebar 2.0 (`ProfileDrawerView.swift`)
- Полностью обновлён дизайн бокового меню в эстетике Flowly Atmosphere / Settings 2.0 (OLED Black, editorial serif заголовки, приглушённый бордовый акцент, тонкие разделители `0.5pt`, минимум карточек и рамок).
- **Профиль:** реальный аватар и имя пользователя, переход в профиль; удалён пункт «Мой план»; бейдж роли (`roleBadge`) отображается только в карточке профиля и только при наличии роли (для обычных пользователей не показывается).
- **Моя музыка:** Недавние, Любимые треки (`LikedTracksDetailView`), Загрузки (`SidebarDownloadsSheet` с количеством и размером офлайн-треков), Статистика прослушивания.
- **Быстрые настройки:** переключатель режима оформления (`Adaptive` / `Glass` / `Classic`), Эквалайзер и DSP (`EqualizerSheet`), `Flowly Uncut` (`playerStore.censorBypassEnabled`). Офлайн-переключатель не добавлялся, так как отдельный режим «Офлайн-режим» пока не реализован на уровне плеера.
- **Flowly Connect:** текущее устройство вывода / подключённое устройство с открытием `ConnectDevicesSheet`; список друзей фильтруется от дублирования собственного профиля (`entry.profile.id != selfId`), без фиктивных статусов «онлайн».
- **Настройки и футер:** переход к Settings 2.0 и фирменный футер `flowly.` / `Music is a feeling.`.
- **Classic-совместимость:** в `.classic` отключён радиальный фоновый градиент, отсутствуют backdrop blur и тяжёлые операции при открытии.

### 1.4 FullPlayer Layout Polish (`FullPlayerView.swift`)
- Устранена причина визуального смещения индикатора качества (`High Quality` / `Lossless` / `Standard` и т.д.): `artworkCard` и кнопка индикатора качества теперь сгруппированы в единый вертикальный контейнер `VStack(spacing: 14)`, центрированный между верхней панелью и `trackInfoRow`.
- Индикатор качества закреплён с фиксированной высотой (`24pt`) и плавной прозрачностью, чтобы исключить скачки layout при загрузке аудио; сохранено разделение действий: Качество → `Song DNA`, Динамик → системный route picker, `UNCUT` → отдельное пояснение.
- Расстояние между названием трека и артистом в `trackInfoRow` сохранено на уровне `4pt`; остаточное смещение и наклон свайпа обложки в idle гарантированно равны `0`.

### 1.5 Performance Lab (`PerformanceLabView.swift`)
- Проверено отображение всех диагностических метрик: выбранный и эффективный визуальные режимы (`Adaptive` / `Glass` / `Classic`), профиль производительности, CPU, память, cadence `CADisplayLink`, UI-hitches (`>33.3ms`), Thermal State и активные фоновые задачи. Заявления о недоказанном FPS отсутствуют.

---

## 2. Изменённые файлы

- `ios/Flowly/Flowly/Flowly/UI/ContentView.swift`
- `ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift`
- `ios/Flowly/Flowly/Flowly/UI/ProfileDrawerView.swift`
- `ios/Flowly/Flowly/Flowly/UI/SearchView.swift`
- `ios/Flowly/Flowly/Flowly/UI/TrendsView.swift`
- `ios/Flowly/Flowly/Flowly/UI/LyricsView.swift`
- `ios/Flowly/Flowly/Flowly/UI/LibraryView.swift`
- `ios/Flowly/Flowly/Flowly/UI/EqualizerSheet.swift`
- `docs/reports/FLOWLY_PHASE_13D_2_FINAL_REPORT.md`
- `docs/ROADMAP.md`
- `docs/README.md`
- `docs/plans/FLOWLY_DESKTOP_MIGRATION_PLAN.md`

---

## 3. Результаты сборки и установки

- Свободное место перед сборкой (`df -h /`): **9.7 GiB** (`>= 8 GiB` соблюдено).
- Команда сборки: `./scripts/dev-ios.sh -j 2`
- Rust Core: пропущен (`Rust Core unchanged — skipping rebuild`).
- Xcode: `** BUILD SUCCEEDED **` за **15s**.
- Установка и запуск на `iPhone 812` (`app.caracal657.orangutan8607`): успешно (`7s` install, `1s` launch).

---

## 4. Чеклист ручной проверки на устройстве (`iPhone 812`)

- [ ] **Atmosphere Classic (Таб-бар и мини-плеер):** в `Настройки → Оформление` или через Sidebar выбрать `Classic` — отображается матовый floating tab bar и матовый мини-плеер без стеклянной рефракции, при этом `Glass` сохраняет нативный `TabView` с `tabViewBottomAccessory`.
- [ ] **Переключение режимов без потери состояния:** при переключении `Glass ↔ Classic ↔ Adaptive` не сбрасывается активный трек, очередь, текущая вкладка и состояние поиска/навигации; не отображаются два таб-бара одновременно.
- [ ] **Flowly Sidebar 2.0:** проверка всех секций (`Профиль` без «Мой план», `Моя музыка` → Недавние / Любимые / Загрузки / Статистика, `Быстрые настройки` → Оформление / EQ / Flowly Uncut, `Flowly Connect` без дубля себя в друзьях, `Настройки`, футер `flowly. / Music is a feeling.`), плавное закрытие тапом вне меню и свайпом влево.
- [ ] **FullPlayer Layout:** индикатор качества (`Lossless` / `High Quality` и др.) расположен по центру прямо под обложкой (`14pt` от обложки), выше `trackInfoRow`, без скачков при смене трека; тап по качеству открывает `Song DNA`, тап по `UNCUT` — пояснение.
- [ ] **Performance Lab:** корректное отображение `Visual Mode` (`selected -> effective`), Thermal State и остальных метрик в реальном времени.
