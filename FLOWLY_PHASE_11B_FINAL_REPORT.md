# Итоговый отчёт: Phase 11B — Instant Launch, Security & iOS Backend Reliability (`FLOWLY_PHASE_11B_FINAL_REPORT.md`)

**Дата:** 2026-12-15  
**Статус:** Исходный код реализован, проведён финальный статический аудит и зафиксированы логические Git-коммиты (`8f05f27`, `b7ef3db`, `fe41b90`, `94bbb15`, `bda2807` в `ios/Flowly/Flowly`). **Сборка `BUILD SUCCEEDED` (29s) и установка на `iPhone 812` выполнены успешно (`./scripts/dev-ios.sh -j 2`).**  
**Ограничения:** Swift-only изменения, без пересборки Rust Core и `FlowlyCore.xcframework`, без симуляторных сборок.

---

## 1. Подтверждённые корневые причины

1. **Безопасность токенов (`FlowlyAccountService.swift`, `KeychainHelper.swift`):**
   - `SupabaseAuthSession` (`access_token`, `refresh_token`, `expires_at`) хранился в открытом `UserDefaults` (`flowly_sb_session_v1`).
   - В `KeychainHelper.save(...)` не задавался `kSecAttrAccessible`, и отсутствовала проверка успешности записи (`OSStatus`).
   - В `FlowlyAccountService` отсутствовал single-flight для refresh JWT и контролируемый retry при `401`.
2. **Медленный старт и мигание гостевого интерфейса (`FlowlyApp.swift`, `PlayerStore.swift`, `ContentView.swift`):**
   - Фиксированная задержка сплэша `Task.sleep(for: .seconds(1.25))` в `FlowlyApp.swift`.
   - Булев `isAuthorized = false` в `PlayerStore.init()` при отсутствии сохранённого снимка профиля, медиатеки и чартов приводил к рендеру гостевого UI (`"Слушатель"`, `"Войти"`, `OnboardingAuthView`) до завершения сетевого `verifyYandexToken`.
   - Последовательная цепочка `await loadTrends(); await loadLibrary()` в `ContentView.swift`.
3. **Отсутствие дискового кеша обложек (`CachedAsyncImage.swift`):**
   - Использовался только `NSCache` в оперативной памяти (40 МБ) с неточным расчётом стоимости по `image.size` вместо реальных байтов `CGImage` (`bytesPerRow * height`).
4. **Хрупкие абсолютные пути офлайна (`PlayerStore.swift`):**
   - `offlineTrackPaths` сохранял полный путь песочницы (`dstURL.path`), который ломается при смене UUID контейнера приложения в iOS.
5. **Гонки поиска и неполная очистка при `signOut` (`PlayerStore.swift`):**
   - `search(query:)` не имел generation-токена и отмены предыдущего запроса.
   - `signOut()` не сбрасывал `likedTrackIds`, `isCurrentLiked`, `searchResults`, `resolvedPathCache`, `aiTrackIds` и не очищал изолированные кеши аккаунта.
6. **Неполная конфигурация Flowly Connect (`Info.plist`, `FlowlyConnectService.swift`):**
   - В `Info.plist` отсутствовал `NSLocalNetworkUsageDescription` (при наличии только `NSBonjourServices` и `INFOPLIST_KEY_*` в проекте).
   - `startBrowsing()` не отменял предыдущий `NWBrowser`, а `NWConnection` не читал входящие сообщения состояния (`receiveMessage`).

---

## 2. Реализованные исправления

### 2.1. Безопасность учётных данных (коммит `8f05f27`)
- **`ios/Flowly/Flowly/Flowly/App/KeychainHelper.swift`:**
  - Добавлены `saveData(key:data:) -> Bool`, `loadData(key:) -> Data?`, логирование ошибок `OSStatus` через `OSLog.Logger` (без логирования секретов).
  - Установлена политика `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (совместима с фоновым воспроизведением, без миграции в резервные копии на другие устройства).
  - Добавлен `ensureDeviceOnlyAccessibility(key:)` для безопасного обновления атрибутов ранее сохранённых ключей (`yandex_oauth_token`, `flowly_sb_session_v1`).
- **`ios/Flowly/Flowly/Flowly/App/FlowlyAccountService.swift`:**
  - Реализована безопасная миграция `flowly_sb_session_v1` из `UserDefaults` в `KeychainHelper`: запись -> проверка чтения и совпадения `Data` -> удаление из `UserDefaults` только после подтверждённого успеха.
  - Реализован single-flight refresh (`refreshTask` + `validAccessToken(forceRefresh:)`) и `authorizedRequest(...)` с единичным контролируемым повтором при `401` (без циклов обновления и гонок ротации refresh-токена).
  - В `fetchProfile`, `updateProfile`, `fetchFriends` использован `URLComponents` с корректным кодированием query-параметров.

### 2.2. Мгновенный старт, кеш снимка и обложек (коммит `b7ef3db`)
- **`ios/Flowly/Flowly/Flowly/App/HomeSnapshotCache.swift`:**
  - Введена модель `AuthSessionState`: `.guest`, `.restoringSession`, `.cachedAwaitingValidation`, `.authenticated`, `.offlineAuthenticated`, `.expiredOrRevoked`.
  - Реализован `HomeSnapshotStore` со схемой `schemaVersion = 1`, изоляцией по `SHA256`-хешу токена (`home_<accountHash>.json` в `Application Support/flowly/snapshots/`), ограничением размеров (`likedTracks` до 150, `likedTrackIds` до 5000, `playlists` до 60, `chartTracks` до 50) и атомарной записью (`.atomic`).
- **`ios/Flowly/Flowly/Flowly/App/StartupTelemetry.swift`:**
  - Добавлены `OSSignposter`-интервалы (`AppLaunchToFirstHomeRender`, `CoreInit`, `CredentialRestoration`, `SnapshotLoading`, `YandexAuthValidation`, `LibrarySync`, `ChartSync`, `ArtworkLoading`).
- **`ios/Flowly/Flowly/Flowly/App/FlowlyApp.swift`:**
  - Удалена фиксированная задержка сплэша `1.25s`; сплэш скрывается по готовности `playerStore.isInitialRestoreReady`.
  - Условие показа онбординга проверяет `!playerStore.authState.isRestoringOrCached`, исключая мигание гостевого UI при восстановлении сессии.
- **`ios/Flowly/Flowly/Flowly/UI/ContentView.swift`:**
  - `loadTrends()` и `loadLibrary()` запускаются конкурентно через `async let`.
  - Гостевые элементы (`"Слушатель"`, кнопка `"Войти"`) скрыты в состоянии `.restoringSession`.
- **`ios/Flowly/Flowly/Flowly/UI/CachedAsyncImage.swift`:**
  - Реализован `ImageDiskCache` (actor, бюджет **100 МБ**, целевой порог LRU-очистки **80 МБ**, атомарная запись, обновление `modificationDate` при чтении, опциональный `accountScope` для приватных ресурсов).
  - Исправлен расчёт стоимости в `ImageMemoryCache` через `cgImage.bytesPerRow * cgImage.height`.
  - Вся дисковая работа и `byPreparingThumbnail(ofSize:)` выполняются вне `MainActor`.

### 2.3. Надёжность офлайна, поиска, жизненного цикла аккаунта и Connect (коммит `fe41b90`)
- **`ios/Flowly/Flowly/Flowly/App/PlayerStore.swift`:**
  - Внедрён `AuthSessionState` и фоновая валидация `verifyAndSignIn(token:isBackgroundValidation:)`: временная сетевая ошибка при валидации переводит в `.offlineAuthenticated` без разлогина; только явный отказ авторизации (`401`/`unauthorized`/`invalid_token`/`revoked`/`expired`) переводит в `.expiredOrRevoked`.
  - Декодирование `flowly_player_state.json` и `HomeLibrarySnapshot` вынесено в `Task.detached(priority: .userInitiated)` в `restoreStartupStateAsync`.
  - Офлайн-пути в `offlineTrackPaths` переведены на относительные имена файлов в `Documents/flowly_offline/` (отдельно от вытесняемого `Caches/flowly/ios_audio`), добавлена обратная миграция `migrateLegacyOfflinePaths()` и проверка `safeOfflineURL(for:)` против path traversal (`..`, `/`, `\`).
  - Добавлены `searchGeneration` и отмена `searchTask` при новом запросе или выходе.
  - Расширен `signOut()` и добавлен `resetAccountScopedState(clearingHash:)` для отмены задач, сброса `likedTracks`/`likedTrackIds`/`playlists`/`searchResults`/`resolvedPathCache`/`aiTrackIds` и очистки изолированных дисковых/памяти кешей.
- **`ios/Flowly/Flowly/Flowly/Info.plist` & `ios/Flowly/Flowly/Flowly/Connect/FlowlyConnectService.swift`:**
  - Добавлен `NSLocalNetworkUsageDescription` в `Info.plist`.
  - В `FlowlyConnectService` добавлена отмена предыдущего `NWBrowser`, обработка `stateUpdateHandler` браузера и соединения, `connectionGeneration`, `disconnect()`, а также цикл приёма и валидации входящего состояния `receiveLoop` (`ConnectRemoteStatePayload`, лимит 32 КБ).
  - **Требования для Flowly Connect 2.0:** требуется взаимная аутентификация/pairing (например, одноразовый PIN или токен сопряжения в TXT/WebSocket handshake) и проверка подлинности отправителя команд перед расширением управления за пределы доверенной локальной сети.

### 2.4. Обновление дорожной карты
- **`FLOWLY_MASTER_ROADMAP.md`:** без перенумерации фаз приоритет **Phase 13A–13D (Yandex Provider 2.0 & Wave Engine 2.0)** поставлен перед **Phase 12A–12D (AutoMix 2.0)**, а требования Phase 11C и 11D синхронизированы с итогами Phase 11B.

### 2.5. Дополнительные исправления по итогам финального статического аудита (коммит `94bbb15`)
- **Стабильный идентификатор аккаунта провайдера (`uid`) при смене OAuth-токена (`HomeSnapshotCache.swift`, `PlayerStore.swift`):**
  - Ранее ключ снимка формировался напрямую из `SHA256(token)`. При перевыпуске или смене OAuth-токена для того же аккаунта Яндекс Музыки ключ менялся, и локальный снимок терялся.
  - Теперь после `verifyYandexToken` сохраняется соответствие `tokenHash -> uid`, а основным ключом изоляции `HomeSnapshotStore` служит стабильный `ym_uid_<uid>`. При подтверждении смены `uid` в фоне инкрементируется `librarySyncGeneration` и очищаются данные прежнего аккаунта; при обновлении токена того же `uid` снимок сохраняется.
- **Корректное разделение частичной кешированной библиотеки и сохранение общего числа лайков (`HomeSnapshotCache.swift`, `PlayerStore.swift`, `LibraryView.swift`, `ContentView.swift`, `SettingsView.swift`, `ProfileDrawerView.swift`):**
  - Версия схемы `HomeLibrarySnapshot` поднята до `2` с полями `totalLikedCount` и `isLikedPartial`.
  - В `PlayerStore` добавлены `totalLikedCount`, `isLibraryPartialFromCache` и вычисляемое свойство `displayedLikedCount` (`max(likedTracks.count, totalLikedCount)`), обновляемое также в `toggleLike`.
  - В `LibraryView.swift` загрузка полной библиотеки теперь запускается и при `isLibraryPartialFromCache == true`, а 6 UI-счётчиков (`LibraryView`, `ContentView`, `SettingsView`, `ProfileDrawerView`) используют `displayedLikedCount`, не обрезая отображаемое число треков до 150.
- **Исключение офлайн-загрузок и снимков из резервного копирования iCloud (`PlayerStore.swift`, `HomeSnapshotCache.swift`):**
  - Для `Documents/flowly_offline/` и `Application Support/flowly/snapshots/` выставляется `URLResourceValues.isExcludedFromBackup = true`.
- **Поведение при отсутствующем или повреждённом снимке (`PlayerStore.swift`):**
  - Если снимок отсутствует/повреждён, `authState` остаётся в `.restoringSession` до ответа `verifyYandexToken` (при этом `isRestoringOrCached == true` продолжает защищать от мигания гостевого экрана).

---

## 3. Архитектура состояний аутентификации и структуры кешей

- **Состояния `AuthSessionState`:**
  - `.guest` — токена нет.
  - `.restoringSession` — токен найден в Keychain, идёт чтение локального снимка (гостевой UI скрыт).
  - `.cachedAwaitingValidation` — снимок/токен загружен, отображается кешированный UI, в фоне идёт `verifyYandexToken`.
  - `.authenticated` — токен подтверждён сервером.
  - `.offlineAuthenticated` — сервер недоступен (временная сетевая ошибка/офлайн), локальная медиатека и офлайн-треки доступны без разлогина.
  - `.expiredOrRevoked` — явный отказ авторизации сервером (`401`/отзыв токена).
- **Структура и лимиты кешей:**
  - `Application Support/flowly/snapshots/home_<sha256>.json` — версионированный (`schemaVersion = 1`) снимок Home/Library, изолированный по хешу аккаунта.
  - `Caches/flowly_artwork/` — дисковый кеш обложек с LRU-лимитом **100 МБ** (trim до 80 МБ).
  - `Caches/flowly_lock_motion/` — без изменений, лимит **150 МБ** (Phase 11A.1).
  - `Documents/flowly_offline/` — постоянные пользовательские офлайн-треки (относительные имена файлов).

---

## 4. Требования к Rust Core для Phase 11C (зафиксировано, не изменено в 11B)

1. Снять `RwLock<YandexMusicProvider>` с сетевых `.await` в `crates/flowly-core/src/lib.rs`, чтобы `loadTrends()`, `loadLibrary()` и `resolve_and_cache_track` не сериализовались.
2. Переиспользовать единый `reqwest::Client` с пулом соединений.
3. Ограничить `ios_audio/` атомарной записью и LRU-лимитом, а `detect_audio_ext` читать первые 16 байт вместо всего FLAC-файла.
4. Добавить TTL для `resolve_cache` (истечение подписанных CDN URL).
5. Исправить логику `liked_cache` в `yandex.rs`.
6. Исправить выбор битрейта при `quality == 1` (320 kbps вместо 192 kbps).
7. Синхронизировать `lyrics_token` в `verify_yandex_token`.
8. Поддержать изоляцию кешей Rust-слоя по идентификатору аккаунта.

---

## 5. Аудит дискового пространства, сборка и чек-лист ручной проверки

- **Дисковое пространство:** до очистки `7.8 GiB` -> после удаления утверждённых кешей (`crates/flowly-core/target/debug`, `crates/flowly-core/target/release`, `~/Library/Caches/ms-playwright`, ~2.4 GiB) и после сборки свободно **10 GiB** на `/`.
- **Статус сборки и установки:** `./scripts/dev-ios.sh -j 2` (без `--force-rust`) завершился со статусом **`BUILD SUCCEEDED`** за **40s** (Xcode build `29s`, установка на `iPhone 812` / UDID `00008101-001A15313E06001E` `9s`, запуск `app.caracal657.orangutan8607` `1s`). В коммите `bda2807` приведены в соответствие поля `FfiPlaylist` (`HomeSnapshotCache.swift`) и тип `searchTask` (`PlayerStore.swift`).
- **Замеры `OSSignposter`:** интерактивные замеры запуска на физическом устройстве выполняются пользователем через Instruments (Points of Interest / Time Profiler) по чек-листу ниже.

### Кандидаты на безопасную очистку (без удаления без подтверждения)

| Путь | Размер | Назначение | Последствия удаления |
| :--- | :---: | :--- | :--- |
| `crates/flowly-core/target/debug` | **1.7 GiB** | Артефакты хостовых macOS-сборок/тестов (`cargo test` / `cargo check`) | **Безопасно для iOS:** не используется в `FlowlyCore.xcframework` и `dev-ios.sh` (iOS использует `target/aarch64-apple-ios`, 423M). При следующем `cargo test` на Mac пересоберётся заново. |
| `~/Library/Caches/ms-playwright` | **586 MiB** | Кеш браузеров Playwright | **Безопасно:** не связан с Flowly/Xcode; скачается повторно только при запуске Playwright. |
| `crates/flowly-core/target/release` | **145 MiB** | Хостовая macOS release-сборка Rust | **Безопасно для iOS:** не используется таргетом `aarch64-apple-ios`. |
| `~/Library/Caches/Thorium` | **142 MiB** | Браузерный кеш Thorium | **Безопасно:** обычный HTTP-кеш браузера. |
| `~/Library/Developer/Xcode/DerivedData/SDKExplicitPrecompiledModules` | **392 MiB** | Предкомпилированные модули Xcode SDK | **Нежелательно удалять до сборки:** ускоряет инкрементальную сборку Swift. |
| `~/Library/Developer/Xcode/DerivedData/Flowly-dev` | **250 MiB** | Инкрементальный кеш сборки Flowly iOS | **Сохранить:** используется `dev-ios.sh` для быстрой инкрементальной сборки. |
| `crates/flowly-core/target/aarch64-apple-ios` | **423 MiB** | Кеш кросс-компиляции Rust под iOS | **Сохранить:** нужен для Phase 11C без полной пересборки зависимостей. |

> **Итог по очистке:** удаление только неиспользуемых на iOS хостовых Rust-артефактов (`crates/flowly-core/target/debug` и `target/release`) и кеша `ms-playwright` освободит **~2.4 GiB** (с **7.8 GiB** до **~10.2 GiB**), чего достаточно для безопасной инкрементальной сборки Phase 11B (`./scripts/dev-ios.sh -j 2`). Для Phase 11C (пересборка `FlowlyCore.xcframework`) желательно освободить ещё ~4–5 GiB (до ≥ 15 GiB).

### Чек-лист ручной проверки после сборки на iPhone 12 (iOS 27)
1. **Холодный старт с кешем:** убедиться, что экран Home появляется без 1.25s задержки, без мигания гостевого экрана (`"Слушатель"` / `"Войти"`) и с реальным количеством любимых треков.
2. **Авиарежим (Offline start):** перезапустить приложение без сети -> статус `.offlineAuthenticated`, сохранение профиля, медиатеки и воспроизведение скачанных офлайн-треков.
3. **Первый вход и выход (`signOut`):** вход -> загрузка данных -> выход -> проверка очистки лайков, плейлистов, кеша поиска и приватного кеша.
4. **Быстрый ввод в поиске:** быстрая смена запроса не должна перезаписывать новый результат устаревшим ответом.
5. **Офлайн-миграция:** ранее скачанные треки продолжают воспроизводиться, а новые сохраняются по относительному имени файла в `Documents/flowly_offline/`.
6. **Кеш обложек:** повторный старт отображает обложки с диска; размер `Caches/flowly_artwork` не превышает 100 МБ.
7. **Supabase миграция:** ранее авторизованный Flowly ID автоматически переносится из `UserDefaults` в Keychain без повторного логина.
8. **Аудио, Lyrics V2, Liquid Glass TabView, Atmosphere Motion:** убедиться в отсутствии регрессий.
