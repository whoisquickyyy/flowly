# План модернизации бэкенда и движка Flowly iOS (Phase 10 — Static Audit)

**Дата аудита:** 2026-12-15  
**Область:** Исключительно Flowly iOS (`ios/Flowly/Flowly/Flowly/`) и используемые им модули Rust Core (`crates/flowly-core/src/`) и внешних сервисов. Desktop и Android не затрагиваются.  
**Метод:** Строгий статический анализ кода (без компиляции, пересборки XCFramework и правок исходников).  
**Сохранённые компоненты:** Утверждённый дизайн Flowly Atmosphere и новый **Lyrics Engine 2.0** (`lyrics_v2`).

---

## 1. Карта текущей архитектуры

```text
┌─────────────────────────────────────────────────────────────────────────┐
│                         iOS UI (SwiftUI, Atmosphere)                    │
│  FullPlayerView, LibraryView, SearchView, TrendsView, ProfileDrawerView │
│  LyricsView (V2)  ·  CachedAsyncImage (in-memory NSCache)               │
└───────────────────────────────┬─────────────────────────────────────────┘
                                │ @Observable (@MainActor)
┌───────────────────────────────▼─────────────────────────────────────────┐
│                    PlayerStore (1616 строк — God Object)                │
│  Auth · Wave · Queue · Offline · Lyrics V2 · DSP/EQ · Search · Library  │
└───┬─────────────────┬──────────────────┬──────────────────┬─────────────┘
    │                 │                  │                  │
    ▼                 ▼                  ▼                  ▼
AudioEngineManager  NowPlayingService  FlowlyAccountService FlowlyConnectService
(AVAudioEngine      (MPNowPlaying +    (Supabase REST,      (Bonjour mDNS +
 A/B деки, EQ,       flowly_lock_motion UserDefaults JWT)   raw TCP WebSocket;
 Varispeed/Pitch,    MP4-рендер)                            relay/ НЕ используется)
 Reverb, Limiter)
    │
    │ UniFFI (синхронные FFI-вызовы через Task.detached -> rt.block_on)
    ▼
┌─────────────────────────────────────────────────────────────────────────┐
│                       Rust Core (crates/flowly-core)                    │
│  lib.rs (FlowlyCore, RwLock<YandexMusicProvider>, ios_audio/ bypass)    │
│  providers/yandex.rs (API Я.Музыки, rotor, resolve_cache)               │
│  network/doh.rs (DoH DNS)  ·  ai.rs (fckcensordata, перевод, AI)        │
│  track_cache.rs (не используется на iOS!) · lyrics_v2/ (сохранить)      │
└─────────────────────────────────────────────────────────────────────────┘
```

**Примечание по `relay/`:** Папка `relay/` (`server.mjs`, `worker.js`) реализует **Flowly Jam WebSocket Relay** и в текущем iOS-клиенте **не используется**.

---

## 2. Подтверждённые проблемы и узкие места

Ниже приведены только подтверждённые статическим анализом дефекты (**[Дефект]**) и отдельные узкие места, требующие инструментального замера на устройстве (**[Требует профилирования]**).

### 2.1. Audio Engine (Стриминг, AutoMix, Crossfade, DSP, Прерывания)

1. **[Дефект | Critical] Рассинхронизация sample rate ломает позицию воспроизведения и ранний запуск AutoMix/Crossfade**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift:505-543` (`liveCurrentTimeSec` L516-518, `updatePlaybackPosition` L531-533).
   - **Причина:** `playerTime.sampleTime` считается в частоте графа `playerTime.sampleRate` (обычно 48 000 Гц на iPhone/AirPods), тогда как деление и `startFrame` используют `file.processingFormat.sampleRate` (обычно 44 100 Гц).
   - **Влияние:** Позиция бежит на ~8.8% быстрее реального времени (~16 сек на 3-минутном треке), прогресс-бар и тексты уходят вперёд, а `onApproachingEnd` (AutoMix/crossfade) срабатывает преждевременно.
   - **Решение:** Считать время как `Double(startFrame) / file.processingFormat.sampleRate + Double(playerTime.sampleTime) / playerTime.sampleRate` (с проверкой `playerTime.sampleRate > 0`).
   - **Сложность:** Низкая | **Риск регрессий:** Низкий.

2. **[Дефект | Critical] Отсутствует наблюдатель `AVAudioEngineConfigurationChange`**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift:593-621`.
   - **Причина:** Подписка есть только на `interruptionNotification` и `routeChangeNotification`, но не на `.AVAudioEngineConfigurationChange`.
   - **Влияние:** При смене частоты дискретизации или переключении профиля Bluetooth (звонок HFP → A2DP) `AVAudioEngine` останавливается и звук «умирает» до перезапуска трека.
   - **Решение:** Добавить наблюдатель `.AVAudioEngineConfigurationChange`, переподключать/перезапускать `engine` при `isPlaying`, переустанавливать tap и перепланировать с `liveCurrentTimeSec()`.
   - **Сложность:** Средняя | **Риск регрессий:** Средний.

3. **[Дефект | High] `scheduleSegment` использует `.dataConsumed` вместо `.dataPlayedBack` — обрезка концовок и отсутствие gapless**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift:251-258`, `434-441`.
   - **Причина:** Устаревшая перегрузка `scheduleSegment` срабатывает в момент попадания последнего буфера в граф (до прохождения через `AVAudioUnitTimePitch` с `overlap = 32.0` и `AVAudioUnitReverb`), а вторая дека не предпланируется до `crossfadeLeadSec`.
   - **Влияние:** Обрезаются последние 0.2–1.0 сек трека без кроссфейда; нет истинного gapless-перехода.
   - **Решение:** Перейти на `completionCallbackType: .dataPlayedBack`; для gapless предпланировать следующий трек на неактивной деке.
   - **Сложность:** Низкая (callback) / Средняя (gapless) | **Риск регрессий:** Низкий–Средний.

4. **[Дефект | High] «Осиротевшая» исходящая дека при переключении или перемотке во время кроссфейда**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift:186-206`, `416-447`, `357-360`.
   - **Причина:** При `playLocalFile` без кроссфейда (`shouldCrossfade == false`) или в `seek(to:)` не останавливается неактивная дека и не сбрасываются её `mixer`/`eq`; кроме того, `isCrossfading = false` выставляется асинхронно через `Task { @MainActor }`.
   - **Влияние:** После скипа или перемотки во время кроссфейда два трека звучат одновременно.
   - **Решение:** Останавливать обе деки / неактивную деку и сбрасывать микшер/EQ в `playLocalFile` (при `!shouldCrossfade`) и `seek(to:)`; обновлять `isCrossfading = false` синхронно.
   - **Сложность:** Низкая | **Риск регрессий:** Низкий.

5. **[Дефект | High] Обработчик прерываний не проверяет `wasPlayingBeforeInterruption`, не реактивирует `AVAudioSession` и не ставит паузу при отключении наушников**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift:407-412`, `594-620`.
   - **Причина:** `.ended` с `.shouldResume` запускает звук даже если трек был на паузе; `togglePlayPause` вызывает `try? engine.start()` без `AVAudioSession.sharedInstance().setActive(true)`; в `routeChangeNotification` не обрабатывается `.oldDeviceUnavailable`.
   - **Влияние:** Самопроизвольный старт музыки после звонка/Siri, тихий отказ воспроизведения после прерывания или звук в динамик при отключении наушников.
   - **Решение:** Хранить `wasPlayingBeforeInterruption`, активировать `AVAudioSession` перед `engine.start()`, ставить на паузу при `.oldDeviceUnavailable`.
   - **Сложность:** Низкая | **Риск регрессий:** Низкий.

6. **[Дефект | High] `NowPlayingService` блокирует кооперативный пул Swift (`Thread.sleep` + `Semaphore`) и хардкодит `playbackRate = 1.0`**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/NowPlayingService.swift:86`, `131`, `275-323`, `346`.
   - **Причина:** `Task.detached` вызывает синхронный `renderFullCoverClip` с `Thread.sleep(0.005)`, `DispatchSemaphore.wait()` и созданием нового `CIContext()` на каждый клип; `update(...)` игнорирует `basePlaybackRate`.
   - **Влияние:** Риск голодания пула потоков Swift и рассинхронизация скраббера на экране блокировки при изменении скорости (Nightcore / Slowed+Reverb).
   - **Решение:** Перенести экспорт видео на выделенную серийную `DispatchQueue` с `requestMediaDataWhenReady`, переиспользовать статический `CIContext`, передавать `playbackRate` в `NowPlayingService.update`.
   - **Сложность:** Средняя | **Риск регрессий:** Низкий.

7. **[Дефект | Medium] Таймеры кроссфейда и позиции замирают при скролле; `TimePitch` включается на кроссфейде при `pitchCents == 0`; гонка `lastVisualizerUpdate`**
   - **Где:** `AudioEngineManager.swift:270`, `451` (`Timer.scheduledTimer` в `.default` RunLoop mode); `492-502` (`pitchA/B.bypass = false` при `isCrossfading`); `552-585` (`lastVisualizerUpdate` мутируется из audio-потока без блокировки).
   - **Решение:** Перевести таймеры в `.common` RunLoop mode; ставить `bypass = !usePitch` стабильно; защитить `lastVisualizerUpdate` через `OSAllocatedUnfairLock`.
   - **Сложность:** Низкая | **Риск регрессий:** Низкий.

8. **[Дефект | Medium] `TrackAnalyzer.estimateBpm` завышает BPM (ненормированная автокорреляция) и анализирует только первые 24с интро**
   - **Где:** `ios/Flowly/Flowly/Flowly/Audio/TrackAnalyzer.swift:61`, `147-193`.
   - **Решение:** Нормировать `vDSP_dotpr` на `Float(len)` (вычитая среднее), при низкой энергии интро анализировать окно 30–60с.
   - **Сложность:** Средняя | **Риск регрессий:** Средний (изменятся BPM существующих треков).

9. **[Требует профилирования | Medium–High] Полная буферизация аудио в RAM до старта + неконфигурированный `kAudioUnitSubType_DynamicsProcessor`**
   - **Где:** `crates/flowly-core/src/lib.rs:882-959` (`resp.bytes().await` качает весь FLAC/MP3 в память до старта); `AudioEngineManager.swift:34-40`, `154` (лимитер со стандартным порогом ~ -20 dBFS).
   - **Решение:** Настроить параметры лимитера (`-0.5 dB` PeakLimiter); в перспективе добавить потоковую отдачу чанков для больших FLAC.

---

### 2.2. Networking & Providers

10. **[Дефект | High] `resolve_cache` для стриминг-URL Я.Музыки не имеет TTL / инвалидации по сроку действия**
    - **Где:** `crates/flowly-core/src/providers/yandex.rs:48`, `1625-1627`, `1710-1715`.
    - **Причина:** Подписанные CDN-ссылки (`get-mp3/{sign}/{ts}...`) кешируются бессрочно (сброс только при `len > 64`).
    - **Влияние:** При возврате к треку или паузе после истечения подписи CDN отдаёт `403`/`410`, воспроизведение падает.
    - **Решение:** Хранить `(String, Instant)` с TTL 5–10 минут и сбрасывать ключ при HTTP 403/410.
    - **Сложность:** Низкая | **Риск регрессий:** Низкий.

11. **[Дефект | High] Отсутствует `NSLocalNetworkUsageDescription` и неполный жизненный цикл WebSocket в `FlowlyConnectService`**
    - **Где:** `ios/Flowly/Flowly/Flowly/Info.plist:5-13`; `ios/Flowly/Flowly/Flowly/Connect/FlowlyConnectService.swift:30-107`.
    - **Причина:** В `Info.plist` нет `NSLocalNetworkUsageDescription` (обязателен с iOS 14 для Bonjour); `NWConnection` не запускает цикл чтения `receiveMessage`, `startBrowsing()` не отменяет прошлый `browser`, ошибки отправки глотаются.
    - **Решение:** Добавить описание в `Info.plist`, отменять старый `browser`, добавить `receiveMessage` loop и обработку ошибок.
    - **Сложность:** Средняя | **Риск регрессий:** Низкий.

12. **[Дефект | Medium] `FlowlyAccountService` не обновляет просроченный Supabase JWT перед запросами и глотает ошибки**
    - **Где:** `ios/Flowly/Flowly/Flowly/App/FlowlyAccountService.swift:142-149`, `263-355`.
    - **Причина:** Обновление токена идёт только в `init()`; `updateProfile` и `fetchFriends` не проверяют `expiresAt` и не делают retry на `401`.
    - **Решение:** Вынести общий `authorizedRequest` с проверкой `expiresAt` и 1 ретраем на `401`, собирать URL через `URLComponents`.
    - **Сложность:** Средняя | **Риск регрессий:** Низкий.

13. **[Дефект | Medium] Создание нового `reqwest::Client` на каждый запрос (потеря пула соединений и DoH)**
    - **Где:** `crates/flowly-core/src/ai.rs:28-33`, `58-61`, `78`; `crates/flowly-core/src/lib.rs:751-757`, `909-913`.
    - **Решение:** Использовать общий `OnceLock<reqwest::Client>` с `shared_doh()`.
    - **Сложность:** Низкая | **Риск регрессий:** Низкий.

14. **[Дефект | Low–Medium] `DohResolver::set_doh_config` использует `try_write()` и жёсткие таймауты 1200–1500 мс**
    - **Где:** `crates/flowly-core/src/network/doh.rs:33-41`, `190-196`, `286-290`.
    - **Решение:** Использовать счётчик поколения конфигурации или асинхронную очистку кеша, увеличить таймаут до 2500 мс, чистить просроченные записи.

15. **[Требует профилирования | High] `RwLock<YandexMusicProvider>` удерживается на время сетевых `.await`**
    - **Где:** `crates/flowly-core/src/lib.rs:397`, `518-580`, `738-744`, `882-959`.
    - **Причина:** `fetch_playlists`, `fetch_liked_tracks`, `wave_next` держат `write`-лок во время многосекундных HTTP-запросов, блокируя `resolve_and_cache_track` и `search_tracks`.
    - **Решение:** Клонировать `client`/`token`/`uid` до `.await` и вынести `rotor_*` / `liked_cache` в отдельные мелкие блокировки.

---

### 2.3. Storage (Аудиокеш, Обложки, Офлайн-загрузки)

16. **[Дефект | Critical] `TrackCache` на iOS полностью обходится — `ios_audio/` растёт бесконтрольно**
    - **Где:** `crates/flowly-core/src/lib.rs:399`, `418`, `826-845`, `882-959`; `crates/flowly-core/src/track_cache.rs:8-185`.
    - **Причина:** `resolve_and_cache_track` пишет напрямую в `cache_dir/ios_audio` без лимитов и LRU-вытеснения.
    - **Решение:** Пропустить `ios_audio` через единый менеджер кеша с настраиваемым лимитом в МБ и вытеснением.
    - **Сложность:** Средняя | **Риск регрессий:** Средний.

17. **[Дефект | Critical] `resolve_and_cache_track` читает весь аудиофайл в RAM при каждом cache hit и пишет неатомарно без блокировки по ключу**
    - **Где:** `crates/flowly-core/src/lib.rs:895-906`, `948`.
    - **Причина:** `std::fs::read(&candidate)` грузит 30–80 МБ FLAC в `Vec<u8>` ради проверки первых 12 байт; запись идёт без `.tmp` + `rename` и без дедупликации параллельных загрузок (preload + play).
    - **Решение:** Читать только первые 16 байт (`File::open` + `read_exact`); писать через `.tmp` → `rename`; добавить in-flight дедупликацию по `cache_key`.
    - **Сложность:** Средняя | **Риск регрессий:** Низкий.

18. **[Дефект | High] `TrackCache` вытесняет по `mtime` (FIFO вместо LRU), имеет гонки и синхронный `std::fs` в `async fn`**
    - **Где:** `crates/flowly-core/src/track_cache.rs:116-184`.
    - **Решение:** Обновлять `mtime` при чтении, сериализовать `enforce_limit` через `tokio::sync::Mutex` + `spawn_blocking`.

19. **[Дефект | High] Бесконтрольный рост кеша видеошотов экрана блокировки (`flowly_lock_motion`) и абсолютные пути офлайн-треков**
    - **Где:** `NowPlayingService.swift:11-17`, `137-167` (нет лимита на `flowly_lock_motion`); `PlayerStore.swift:136-138`, `1071-1075`, `1105-1109` (`offlineTrackPaths` сохраняет абсолютный путь песочницы с UUID контейнера, который меняется при обновлении приложения; к тому же `ios_audio` лежит в очищаемом iOS `NSCachesDirectory`).
    - **Решение:** Ввести лимит 100–200 МБ LRU для `flowly_lock_motion`; хранить в `offlineTrackPaths` только относительное имя файла (`"\(safeId).\(ext)"`) с миграцией старых записей.
    - **Сложность:** Низкая | **Риск регрессий:** Низкий.

20. **[Дефект | Medium] `CachedAsyncImage` без дискового кеша и с заниженной оценкой `NSCache` cost; `TrackAnalyzer` без персистентности**
    - **Где:** `CachedAsyncImage.swift:17-20`, `36-46` (`image.size` в поинтах вместо пикселей `cgImage.bytesPerRow * height`); `TrackAnalyzer.swift:18-40` (вытесняет `cache.keys.first` и не сохраняет `TrackAudioAnalysis` на диск).
    - **Решение:** Считать cost в байтах `CGImage`, добавить дисковый кеш обложек (или настроенный `URLCache`) и дисковый кеш `TrackAudioAnalysis`.

---

### 2.4. Discovery, Library & Статистика

21. **[Дефект | High] `fetch_liked_tracks()` никогда не заполняет `liked_cache`, а `fetch_liked_albums()` перезаписывает его**
    - **Где:** `crates/flowly-core/src/providers/yandex.rs:344-421`, `506-508`.
    - **Влияние:** Лайкнутые треки каждый раз заново тянутся по сети или подменяются треками альбомов на 120 сек.
    - **Решение:** Записывать результат в `self.liked_cache` в `fetch_liked_tracks()` и отделить кеш альбомов.

22. **[Дефект | Medium] Баги «Моей волны», поиска, дубликатов очереди и `signOut`**
    - **Где:** `PlayerStore.swift:617-632` (в конце любой очереди вызывает `startWave` и сбрасывает `rotor_session`, при `queue.count - nextIdx <= 2` подмешивает волну даже в альбомы/плейлисты, `history` не исключается из повторов); `PlayerStore.swift:969-985` (поиск без `searchGeneration` — гонка старых запросов); `PlayerStore.swift:353-367` (`signOut` не очищает `likedTrackIds` и `isCurrentLiked`); `yandex.rs:391-417`, `1072`, `1113` (пропуск чанков лайков через `.ok()?`, жёсткий лимит 25 плейлистов / 150 треков).
    - **Решение:** Вызывать `waveNext()` вместо `startWave` только в контексте «Моей волны», исключать `history`, добавить `searchGeneration`, очищать `likedTrackIds` в `signOut`, убрать тихие потери чанков.

23. **[Дефект | Medium] Неточность статистики прослушивания и истории**
    - **Где:** `PlayerStore.swift:414-417` (`history` добавляет трек мгновенно при старте, даже если его скипнули через 2 секунды, и обрезается на 50 записях); `ProfileDrawerView.swift:761-767` (`listeningMinutes` суммирует полную длительность треков из `history`, а `flowlyAccount.profile?.totalMinutes` из iOS не обновляется).
    - **Решение:** Учитывать фактически прослушанные секунды (`waveReportPlay` / `playedSec >= 30`) и накапливать локальную статистику отдельно от обрезанной 50-трековой истории.

---

### 2.5. iOS Architecture & Security

24. **[Дефект | High] Токены Supabase (`access_token`, `refresh_token`) хранятся в открытом `UserDefaults` и `KeychainHelper` без `kSecAttrAccessible`**
    - **Где:** `ios/Flowly/Flowly/Flowly/App/FlowlyAccountService.swift:83`, `151-173`; `ios/Flowly/Flowly/Flowly/App/KeychainHelper.swift:7-18`, `38-45`.
    - **Решение:** Перенести `SupabaseAuthSession` в `KeychainHelper` с миграцией из `UserDefaults`; выставить `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` и логировать ошибки `OSStatus`.
    - **Сложность:** Низкая | **Риск регрессий:** Низкий.

25. **[Дефект | Medium] Нешифрованный WebSocket в `FlowlyConnectService`, риск паники `Mutex::lock().unwrap()` через FFI и God Object `PlayerStore`**
    - **Где:** `FlowlyConnectService.swift:73-78` (plaintext TCP WebSocket без аутентификации); `yandex.rs:94, 146, 1625, 1635, 1710` (`.lock().unwrap()` на `resolve_cache`); `PlayerStore.swift` (1616 строк: единый `@Observable` объект вызывает лишние перерисовки при изменении вспомогательных полей и усложняет сопровождение).
    - **Решение:** Заменить `.lock().unwrap()` на `.unwrap_or_else(|e| e.into_inner())`; постепенно декомпозировать `PlayerStore` (выделить `OfflineDownloadManager`, `LibraryStore`, `DSPSettingsStore`) без поломки UI.

---

## 3. Приоритизированный технический бэклог

| Приоритет | Задача | Файлы | Эффект |
| :--- | :--- | :--- | :--- |
| **P0** | Исправить sample rate в `liveCurrentTimeSec` / `updatePlaybackPosition` | `AudioEngineManager.swift` | Точная позиция и AutoMix |
| **P0** | Добавить `AVAudioEngineConfigurationChange` + исправить прерывания/наушники | `AudioEngineManager.swift` | Нет обрывов звука на BT/звонках |
| **P0** | Останавливать неактивную деку при skip/seek в кроссфейде | `AudioEngineManager.swift` | Исключает наложение 2 треков |
| **P0** | Убрать `std::fs::read` всего FLAC + атомарная запись + in-flight lock + лимит `ios_audio` | `lib.rs`, `track_cache.rs` | Убирает скачки RAM и переполнение SSD |
| **P1** | Перевести `scheduleSegment` на `.dataPlayedBack` и таймеры на `.common` | `AudioEngineManager.swift` | Нет обрезки концовок и фризов скролла |
| **P1** | Перенести `SupabaseAuthSession` в Keychain + `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` | `FlowlyAccountService.swift`, `KeychainHelper.swift` | Безопасность токенов и фоновый запуск |
| **P1** | Хранить относительные пути в `offlineTrackPaths` + лимит `flowly_lock_motion` | `PlayerStore.swift`, `NowPlayingService.swift` | Офлайн-треки не теряются при апдейте |
| **P1** | Добавить TTL для `resolve_cache` и исправить `liked_cache` | `yandex.rs` | Нет 403 на истёкших URL, быстрый лайк-список |
| **P1** | Снять `RwLock<YandexMusicProvider>` с сетевых `.await` + общий `reqwest::Client` | `lib.rs`, `ai.rs` | Убирает фризы старта треков при синке |
| **P1** | Добавить `NSLocalNetworkUsageDescription` + цикл чтения и отмену `browser` | `Info.plist`, `FlowlyConnectService.swift` | Стабильный Bonjour/Connect на iOS |
| **P2** | `NowPlayingService`: убрать `Thread.sleep`/`Semaphore` с кооперативного пула + реальный `playbackRate` | `NowPlayingService.swift` | Стабильный Lock Screen и потоки Swift |
| **P2** | `FlowlyAccountService` refresh JWT + `searchGeneration` + Wave/History фиксы | `FlowlyAccountService.swift`, `PlayerStore.swift` | Поиск без гонок, точная Волна и статистика |
| **P2** | `TrackAnalyzer` BPM-нормировка + дисковый кеш анализа и обложек | `TrackAnalyzer.swift`, `CachedAsyncImage.swift` | Офлайн-обложки и экономия батареи |
| **P3** | Декомпозиция `PlayerStore` (выделение сервисов) и аутентификация Connect | `PlayerStore.swift`, `FlowlyConnectService.swift` | Чистая архитектура |

---

## 4. Карта зависимостей подсистем

```text
KeychainHelper ──▶ FlowlyAccountService (JWT refresh, профиль, статистика)
      │
      ▼
FlowlyCore (UniFFI) ──▶ YandexMusicProvider (resolve_cache TTL, liked_cache, RwLock)
      │                        │
      ├──▶ TrackCache / ios_audio (атомарная запись, лимит ГБ, без full-RAM read)
      │                        │
      ▼                        ▼
PlayerStore (Queue/Wave) ──▶ AudioEngineManager (sampleRate sync, .dataPlayedBack, ConfigChange)
                                    │
                                    ▼
                             NowPlayingService (playbackRate, flowly_lock_motion limit)
```

---

## 5. Предлагаемые улучшения и дорожная карта (Phase 11)

- **Phase 11A — Стабильность Audio Engine и Lock Screen (Swift only, без пересборки Rust):**
  - Фиксы sample-rate расчёта, `.dataPlayedBack`, `AVAudioEngineConfigurationChange`, прерываний, неактивной деки, `.common` RunLoop таймеров, `lastVisualizerUpdate` lock, `NowPlayingService` очереди и `playbackRate`.
  - **Ресурсы:** ~0 MB лишнего диска, быстрая инкрементальная сборка Xcode (~20 сек), пересборка XCFramework **не нужна**.
- **Phase 11B — Безопасность, Offline-пути, Поиск, Волна и Connect (Swift + `Info.plist`, без пересборки Rust):**
  - Миграция токенов Supabase в `KeychainHelper`, `kSecAttrAccessible`, относительные пути `offlineTrackPaths`, лимит `flowly_lock_motion`, `searchGeneration`, `signOut`, авто-рефреш JWT, `NSLocalNetworkUsageDescription` + WebSocket lifecycle.
  - **Ресурсы:** ~0 MB лишнего диска, только инкрементальная сборка Xcode.
- **Phase 11C — Rust Core Networking & Storage (требует 1 пересборки XCFramework):**
  - TTL для `resolve_cache`, фикс `liked_cache`, снятие `RwLock` с сетевых `.await`, общий `reqwest::Client` + `shared_doh()`, потоковое/16-байтное чтение magic bytes, атомарная запись через `.tmp`, in-flight дедупликация и лимит размера кэша `ios_audio`, замена `.lock().unwrap()`.
  - **Ресурсы:** Одна сборка `aarch64-apple-ios` (`-j 2`, без симулятора), займёт ~2 мин CPU и сохранит текущий кеш `target/aarch64-apple-ios`.
- **Phase 11D — Архитектурная полировка и профилирование (Instruments на iPhone):**
  - Фикс BPM-оценки и дисковый кеш `TrackAnalyzer`, дисковый кеш `CachedAsyncImage`, точный учёт прослушанных минут, поэтапная декомпозиция `PlayerStore`.

---

## 6. Стратегия тестирования и отката

1. **Автоматические тесты (Rust):** После Phase 11C прогон `CARGO_BUILD_JOBS=2 cargo test -p flowly-core` с добавлением юнит-тестов на TTL `resolve_cache`, `liked_cache`, 16-байтный `detect_audio_ext`, атомарную запись и LRU-вытеснение `ios_audio`.
2. **Проверки на физическом iPhone 812:** После каждой подфазы 11A/11B/11C — сборка через `./scripts/dev-ios.sh -j 2` (`--force-rust` только в 11C) и проверка: Bluetooth переключения (звонок → музыка), кроссфейд + скип/перемотка, офлайн-режим, прогресс и тексты на 44.1/48 кГц.
3. **Откат (Rollback):** Каждая подфаза 11A–11D фиксируется отдельным Git-коммитом; миграции `KeychainHelper` и `offlineTrackPaths` делаются обратно-совместимыми (чтение старого формата с фолбэком). При проблемах в 11C откат делается `git revert` с пересборкой XCFramework.

---

## 7. Оценка ресурсных требований (Mac M1, 8 GB RAM, 9.5 GiB свободно)

- **Phase 11A / 11B:** Только Swift/Xcode инкрементально (`FLOWLY_BUILD_JOBS=2`, `DerivedData/Flowly-dev`), доп. место на диске ~50–100 МБ, риск превышения 8 GB порога минимален.
- **Phase 11C:** Инкрементальная пересборка Rust `aarch64-apple-ios` + `FlowlyCore.xcframework` (`-j 2`), без симуляторных таргетов; рекомендуется предварительно убедиться, что свободно ≥ 9 GiB.
- **Phase 11D:** Профилирование в Instruments (Time Profiler / Allocations) на подключённом iPhone 812, доп. место не требуется.
