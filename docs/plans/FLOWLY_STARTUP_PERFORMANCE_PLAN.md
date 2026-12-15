# План мгновенного запуска и оптимизации старта (`FLOWLY_STARTUP_PERFORMANCE_PLAN.md`)

**Дата:** 2026-12-15  
**Проблема пользователя:** 10–15 секунд от запуска приложения до появления авторизованного профиля Яндекс Музыки, медиатеки и обложек; временное отображение гостевого интерфейса после сплэша.  
**Целевой ориентир (Target, не измеренный результат):** Отображение кешированного главного экрана авторизованного пользователя **менее чем за 1 секунду** без показа гостевого экрана.

---

## 1. Трассировка текущей последовательности запуска (Подтверждённые причины)

### 1.1. Почему мигает гостевой интерфейс
1. `PlayerStore.swift:19-20`: `isAuthorized` инициализируется как `false`, `accountName = nil`.
2. `PlayerStore.swift:261, 1542-1573`: `restoreState()` синхронно читает только `flowly_player_state.json` (очередь, историю, `currentTrack`, настройки EQ), но **не сохраняет и не восстанавливает** `isAuthorized`, `accountName`, `likedTracks`, `playlists` и `chartTracks`.
3. `FlowlyApp.swift:11, 27-38, 45-50`: Сплэш скрывается по фиксированному таймеру **1.25 сек**. Сразу после этого, если `verifyAndSignIn` ещё не завершился, `HomeView` (`ContentView.swift:504-507, 525, 572-581`) рендерит **гостевой интерфейс**: приветствие `"Слушатель"`, скрытую карусель «Твоя медиатека» и кнопку `"Войти"`.
4. `PlayerStore.swift:341-354`: `isAuthorized = true` выставляется **только после** завершения блокирующего FFI-вызова `core.verifyYandexToken(token:)` (`lib.rs:510-516` → `GET /account/status` в `yandex.rs:153-180`).

### 1.2. Почему старт занимает 10–15 секунд
1. **Последовательная цепочка после авторизации (`ContentView.swift:105-110`):**
   ```swift
   .task(id: playerStore.isAuthorized) {
       if playerStore.isAuthorized {
           await playerStore.loadTrends()   // Ждём весь чарт
           await playerStore.loadLibrary()  // И только потом стартуем медиатеку!
       }
   }
   ```
2. **Последовательные запросы внутри `fetch_chart_tracks` (`lib.rs:582-647`):** сначала `ym.fetch_landing_skeleton()`, затем `ym.yandex_get(&uri)`.
3. **Ложный параллелизм и блокировка `RwLock` в `loadLibrary()`:**
   - `PlayerStore.swift:1013-1014` запускает `async let liked` и `async let pls`.
   - Но в `crates/flowly-core/src/lib.rs:559, 567` **оба** метода берут эксклюзивный **`self.yandex.write().await`** на всё время сетевых запросов! `fetch_playlists` (`yandex.rs:1028-1080+`) делает запрос списка + до 25 параллельных запросов плейлистов + батч-запросы `/tracks`, удерживая write-лок и полностью сериализуя `fetch_liked_tracks` и все остальные вызовы.
4. **Последовательная цепочка в `FlowlyAccountService` (`FlowlyAccountService.swift:263-279`):** до 4 последовательных HTTP-запросов к Supabase (refresh JWT → `fetchProfile` → `fetchFriends` → `profiles?id=in.(...)`).
5. **Отсутствие дискового кеша обложек (`CachedAsyncImage.swift:17-46`):** при холодном старте все обложки загружаются заново (только `NSCache` в памяти).
6. **`FlowlyCore::new` (`lib.rs:409-450`):** локальная инициализация (Tokio `Runtime`, `TrackCache`, `YandexMusicProvider`, `LyricsEngine` + `shared_doh()`), сетевых запросов не делает, но `warmCensorCache()` (`PlayerStore.swift:280-282`) сразу запускает фоновый HTTP-запрос.

---

## 2. Целевая Local-First архитектура запуска

1. **Оптимистичная авторизация (Optimistic Auth Snapshot):**
   - Сохранять лёгкий мета-снимок (`accountName`, `uid`, `hasYandexToken`) в `UserDefaults` / `AppSupport` при наличии токена в `KeychainHelper`.
   - В `PlayerStore.init()` при наличии токена в Keychain и снимка сразу выставлять `isAuthorized = true` и `accountName` (без ожидания сети). Фоновая проверка `verifyYandexToken` лишь обновляет статус или переводит в неавторизованное состояние **только при явном 401**, а не при временной ошибке сети (поддержка offline-старта!).
2. **Персистентный локальный снимок Home / Library (Stale-While-Revalidate):**
   - Сохранять JSON-снимок последних `playlists` (обложки/названия/количество треков), `likedTracks` (или первые 100 + `likedTrackIds`) и `chartTracks` с привязкой к **хешу/UID аккаунта** (`account_isolation`).
   - При старте восстанавливать его синхронно (или в течение < 50 мс) до показа `ContentView`, чтобы главный экран сразу отображал профиль, «Твою медиатеку», «Снова в твоих наушниках» и чарт.
3. **Дисковый кеш обложек (`CachedAsyncImage` + `URLCache`):**
   - Настроить ограниченный дисковый `URLCache` / файловый кеш обложек (например, 100 MB) и корректный расчёт `cost` в `NSCache` через `cgImage.bytesPerRow * height`.
4. **Параллелизация и снятие `RwLock` в Rust (Phase 11C):**
   - В `ContentView` запускать `loadTrends()` и `loadLibrary()` параллельно (`async let`), а в `lib.rs` снять `RwLock` с сетевых `.await`, чтобы `liked`, `playlists`, `chart` и `resolve_and_cache_track` выполнялись по-настоящему параллельно с переиспользованием HTTP-пула `reqwest::Client`.

---

## 3. План инструментирования и замеров (Phase 11B / 11C)

Для объективного замера (вместо предположений) добавить `OSSignposter` (`os_signpost`) точки:
- `AppLaunchToFirstHomeRender`: от `FlowlyApp.init` до первого рендера `HomeView` с непустой медиатекой/профилем.
- `CoreInitDuration`: время `FlowlyCore(dataDir:cacheDir:)`.
- `YandexAuthVerifyDuration`: время `verifyYandexToken`.
- `LibraryAndTrendsSyncDuration`: время фонового обновления (`loadTrends` + `loadLibrary`).
- Замерять через **Instruments → Time Profiler / Points of Interest** на подключённом `iPhone 812` в Release/Debug профилях при тёплом и холодном старте, а также в **Airplane Mode** (офлайн-старт).
