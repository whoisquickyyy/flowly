# Сводная дорожная карта Flowly (`FLOWLY_MASTER_ROADMAP.md`)

**Дата:** 2026-12-15  
**Приоритет:** Исключительно Flowly iOS (Desktop 2.0 и Android 1.0 планируются отдельно после стабилизации iOS).  
**Машина разработки:** Apple M1, 8 GB RAM, 256 GB SSD (**7.8 GiB свободно** на момент аудита). Ограничение: `-j 2`, без симуляторных таргетов.

---

## 1. Завершённые фазы (01–11A.1)

- **Phases 01–08:** Дизайн-система Flowly Atmosphere (New York Serif + SF Pro, OLED-палитра, Atmosphere Artwork/Motion), аудит стабильности и производительности.
- **Phase 9 (9A, 9B-1…9B-5):** **Lyrics Engine 2.0** (`5510564`, `5308d52`, `6093a08`, `157b2c6`) — 17/17 Rust-тестов пройдены, интегрировано на iOS (`fetchLyricsV2`, реальное пословное караоке, ручной оффсет, прогрессивный апгрейд).
- **Phase 10:** Глубокий статический аудит iOS и Rust Core (`FLOWLY_IOS_BACKEND_V2_PLAN.md`).
- **Phase 11A:** Стабилизация аудио-часов (44.1/48 кГц), dual-deck жизненного цикла, `.dataPlayedBack`, `AVAudioEngineConfigurationChange`, прерываний и `NowPlayingService` (`3b6fa0c`).
- **Phase 11A.1:** Хотфиксы нативного iOS 26 `TabView` (`role: .search`, `.tabViewBottomAccessory`), очистки Liquid Glass, `.fullScreenCover` для `FullPlayerView`, синхронизации обложек экрана блокировки и Atmosphere Motion 2.0 (`53f840f`).
- **Phase 11B:** Instant Launch, `AuthSessionState`, версионированный `HomeSnapshotStore` по стабильному `uid`, `KeychainHelper` (`ThisDeviceOnly`) + single-flight Supabase JWT refresh, 100 МБ LRU дисковый кеш обложек, относительные офлайн-пути с `isExcludedFromBackup`, `searchGeneration`, `FlowlyConnectService`, `OSSignposter` (`8f05f27`, `b7ef3db`, `fe41b90`, `94bbb15`, `bda2807` — принято на физическом iPhone 12).
- **Phase 11C:** Надёжность Rust Core и сети: снятие `RwLock` с сетевых `.await`, общий `reqwest::Client` с ретраями `429`/`5xx`, `AudioCacheV2` (потоковая запись, 16-байт заголовок, 1024 МБ LRU, защита активных файлов, дедупликация), TTL `resolve_cache` + ретрай `403`/`410`, фикс `liked_cache`, `quality == 1` (320 kbps), синхронизация `lyrics_token`, изоляция аккаунтов (`a811388`, `1e3ff10`, `d22dbf9` — 27/27 Rust-тестов, собрано и установлено на `iPhone 812`).
- **Phase 13A (выполнена на уровне кода и сборки, на верификации):** `ProviderError::RateLimited` / `InvalidResponse`, уважение `Retry-After > 5s`, постоянный `ym_device_id.txt` и `os=iOS`, снятие лимитов в `fetch_playlists_with_completeness` (`CollectionLoadResult`, `Semaphore(6)`, батчи по 100 треков), `search_page`, типизированные модели `RotorSessionInfo`/`RotorBatch`/`RotorFeedbackEvent`, централизация `PlaybackContext` (`"Чарт"`, `"Поиск"`). `31/31` Rust-тестов пройдено, `FlowlyCore.xcframework` пересобран и установлен на `iPhone 812`.
- **Phase 11D / 11D.1 / 11D.2 (на верификации):** `PerformanceCoordinator`, zero-alloc audio tap, `Flowly Performance Lab 2.0`, типизированный `PlaybackContext` и разделение Wave/Shuffle/Repeat/AutoMix, удаление фолбэка Rotor в `yandex.rs` (`28/28` Rust-тестов, XCFramework пересобран), `LikedTracksDetailView`, единый конечный автомат жестов `FullPlayerView`, компактный sheet `Flowly Uncut`. Ожидает финальной проверки на iPhone 12 перед переходом к **Phase 13A**.

---

## 2. Критические дефекты, которые нельзя откладывать

Следующие подтверждённые баги следует закрыть в **Phase 11B / 11C**, не дожидаясь поздних фаз:
1. **Безопасность токенов и офлайн-путей (Phase 11B, Swift-only):**
   - `SupabaseAuthSession` в открытом `UserDefaults` (`FlowlyAccountService.swift:83, 151-173`) → перенести в `KeychainHelper` + `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
   - Абсолютные пути песочницы в `offlineTrackPaths` (`PlayerStore.swift:136-138, 1071-1109`) → хранить относительные имена файлов.
   - `NSLocalNetworkUsageDescription` в `Info.plist` + жизненный цикл `FlowlyConnectService`.
2. **Мгновенный старт < 1s target без мигания гостя (Phase 11B + 11C):**
   - Оптимистичный Auth + локальный кеш Home/Library/Charts + дисковый кеш обложек (`CachedAsyncImage`).
3. **Кеш аудио, утечка RAM и блокировка `RwLock` в Rust (Phase 11C, 1 сборка XCFramework):**
   - `std::fs::read` всего 30–80 МБ FLAC при каждом cache hit (`lib.rs:898`) → читать 16 байт.
   - Неатомарная запись без лимита в `ios_audio/` (`lib.rs:882-959`) → атомарная `.tmp` запись + LRU-лимит + in-flight дедупликация.
   - `RwLock<YandexMusicProvider>` через сетевые `.await` (`lib.rs:559, 567`), `resolve_cache` без TTL (`yandex.rs:48`), `liked_cache` баг (`yandex.rs:344-421`), `quality == 1` выбирает 192 kbps вместо 320 kbps (`yandex.rs:1666-1671`), `verify_yandex_token` не обновляет `lyrics_token` (`lib.rs:510-516`).

---

## 3. План дальнейших фаз

| Фаза | Цель и объём | Зависимости | Приоритет | Риск регрессий | Ресурсы (диск/сборка) | Портативность |
| :--- | :--- | :--- | :---: | :---: | :--- | :--- |
| **Phase 11B** | Безопасность (`Keychain`, Supabase refresh), относительные пути офлайна, оптимистичный старт + кеш Home/обложек, `searchGeneration`, `signOut`, `FlowlyConnectService`, `OSSignposter` | 11A.1 | **P0** | Низкий–Средний | Swift-only (`-j 2`, без Rust/XCFramework, ~50 MB) | iOS |
| **Phase 11C** | Фиксы `lib.rs` / `yandex.rs` / `track_cache.rs`: 16-байт `detect_audio_ext`, атомарный `ios_audio` с LRU-лимитом, снятие `RwLock` с `.await`, `resolve_cache` TTL, `liked_cache`, `quality == 1` (320), `lyrics_token`, общий `reqwest::Client`, account isolation | 11B | **P0** | Средний | **1 сборка** `aarch64-apple-ios` + XCFramework (`-j 2`, нужно ≥ 8.5–9 GB) | Shared Rust Core |
| **Phase 11D** | Профилирование в Instruments (Time Profiler, Allocations, Leaks, `OSSignposter`), фикс учёта минут прослушивания, точечная декомпозиция `PlayerStore`, доводка авторизации/pairing Flowly Connect 2.0 | 11C | **P1** | Низкий | Без пересборки Rust | iOS |
| **Phase 13A** | **Yandex Provider 2.0 (приоритет до AutoMix 2.0):** постоянный `device_id`, статус Plus, backoff для `429`/`5xx`, снятие лимита 25 плейлистов, `/search/suggest`; расширенные данные артистов (избранное, локализованный счётчик слушателей, дискография, последние релизы, похожие артисты) | 11C | **P0/P1** | Средний | 1 сборка XCFramework (`-j 2`) | Shared Rust Core |
| **Phase 13B–13C** | **Wave Engine 2.0 (приоритет до AutoMix 2.0):** контексты `wave` vs `editorial`, сохранение `rotor_session`, `trackStarted`, `exclude_ids` + `history`, `rotor/session/clone`, волна по артисту и треку (`/tracks/{id}/similar`), персонализированные секции главной («Продолжить слушать», «Открытие новой музыки») без фиктивных данных | 13A | **P0** | Средний | Rust + тонкая обвязка Swift | Shared Rust Core |
| **Phase 13D** | **Wave UX & Seamless Continuation:** нативная кнопка дизлайка в Wave, коалесцированное пополнение без голодания очереди, латентности в Wave Diagnostics, изоляция смены настроения «Спокойное» | 13C | **P1** | Низкий | Swift-only (`-j 2`) | iOS + Core |
| **Phase 13D.1–13D.2** | **Wave Feedback / CPU Hotfix & Atmosphere Final Polish + Classic Mode:** фикс доставки Rotor feedback, Settings 2.0, Flowly Audio Identity + Song DNA, матовый Classic таб-бар/мини-плеер/поверхности, Flowly Sidebar 2.0, полировка FullPlayer | 13D | **P1** | Низкий | Swift-only (`-j 2`, собрано и установлено на `iPhone 812`) | iOS UI |
| **Phase 12A** | **Audio Analyzer 2.0 (выполнена, на верификации):** потоковый анализатор в Rust Core (`audio_analyzer` + `ebur128`), нормированный BPM + half/double + stability, beat grid + downbeats, Krumhansl-Schmuckler Key/Camelot, LUFS/LRA, multi-LOD waveform, версионированный дисковый кеш `v2`, `AVAudioFile` буферный стрим на iOS, интеграция в `SongDNAView` (`47/47` Rust-тестов, собрано и установлено на `iPhone 812`) | 11A, 13D | **P1** | Низкий | `aarch64-apple-ios` + Swift (`-j 2`) | Shared Rust Core + iOS |
| **Phase 12B** | **Transition Intelligence (выполнена, на верификации):** переносимый `TransitionPlannerEngine` в Rust Core (`BeatBlend`, `PhraseMix`, `BassSwap`, `EnergyMatch`, `SmoothFade`, `Gapless`, `Manual`), совместимость BPM/half-double/Camelot/LUFS/headroom, `sample_peak_db` с совместимостью кеша, Shadow Mode в `PlayerStore` + диагностика в `PerformanceLabView` (`60/60` Rust-тестов, собрано и установлено на `iPhone 812`) | 12A | **P1** | Низкий–Средний | `aarch64-apple-ios` + Swift (`-j 2`) | Shared Rust Core |
| **Phase 12C.2.1** | **Smart Queue & Mix Compatibility Engine (выполнена):** переносимые `compatibility.rs` (`0..100`, 5 весов, confidence) и `queue_engine.rs` (окно `4–16`, lookahead 2 перехода, анти-голодание, защита `Play Next`/Album/Rotor) в Rust Core, выбор «Оригинальный порядок» / «Smart Mix» в `SettingsView` и `FullPlayerView`/`TaurusQueueSheet`, диагностика `Smart Queue (12C.2.1)` в `PerformanceLabView` | 12C.2 | **P1** | Низкий–Средний | `aarch64-apple-ios` + Swift (`-j 2`) | Shared Rust Core + iOS |
| **Phase 12C.2.2** | **Tempo Reliability, Full Collection Queue & Timeline Integrity (выполнена):** разделение глобальной и локальной стабильности темпа в `AudioAnalyzerV2` и `TransitionPlanner`, fallback-чтение кеша v2 в Thermal/Eco, полный индекс коллекции (без обрезки до 150 UI-снимка), единая `PlaybackTimeline` (`Previous`/`Next`), принудительная генерация Smart Queue (Sparkles), фикс `Start Timing Error` (`94/94` Rust-тестов) | 12C.2.1 | **P0** | Низкий | `aarch64-apple-ios` + Swift (`-j 2`) | Shared Rust Core + iOS |
| **Phase 12C.2.3** | **Atmosphere Transition & Smart Mix Refinement (скомпилирована):** cross-dissolve обложек синхронно с AutoMix, маркер начала и зона микса + обратный отсчёт на `FlowlyDynamicSeekbar`, приоритизация кешированных кандидатов в Smart Mix, восстановление preload по `NWPathMonitor`, согласование `deckReady` и `hasPreloadedDeck` | 12C.2.2 | **P1** | Низкий | Swift (`-j 2`) | iOS UI + PlayerStore |
| **Phase 12C.2.4** | **AutoMix Live:** живая верификация и полировка реальных переходов AutoMix 2.0 на устройстве | 12C.2.3 | **P1** | Низкий | `aarch64-apple-ios` + Swift (`-j 2`) | iOS + Core |
| **Phase 12C.2.5** | **Flowly Playlist Mix & Smart Reorder (план):** кнопка **Mix** в плейлисте (визуальная перестройка всего списка без скрытого перемешивания при воспроизведении), отображение реальных BPM и Camelot Key, строки переходов с типом/длительностью и переходом в `TransitionEditor`, сохранение пользовательских переходов, закреплённых пар и дубликатов; оптимизация всего плейлиста в Shared Rust Core (BPM, half/double, тональность, энергия, локальная стабильность, `TransitionPlan`) без массового скачивания FLAC, с процентом покрытия кеша; раздельное хранение оригинального и Mix-порядка по каждому плейлисту без автоизменения на сервере ЯМ; поддержка Classic, Glass и Adaptive | 12C.2.4 | **P1** | Средний | `aarch64-apple-ios` + Swift (`-j 2`) | Shared Rust Core + iOS |
| **Phase 12D** | **Mix Studio:** beat-grid редактор в `TransitionEditorView`, snap-to-beat, превью переходов | 12C | **P2** | Средний | SwiftUI-only | iOS UI |
| **Phase 14** | **Offline 2.0:** выделенный менеджер загрузок (ограниченная параллельность, прогресс, `Application Support` с `ExcludedFromBackup`), метаданные и тексты офлайн | 11C | **P1** | Средний | Swift + Rust Core | Частично Core |
| **Phase 15** | **Release Candidate:** сквозное регрессионное тестирование, энергопотребление, финальный IPA | 11–14 | **P0** | Низкий | Финальный IPA (~1–2 GB временно) | iOS |
| **Phase 16+** | **Flowly Cloud ($0/мес):** Jam Relay (self-hostable), SoundCloud 2.0, Sync; затем **Desktop 2.0** и **Android 1.0** на базе стабилизированного `flowly-core` | 15 | **P3** | Низкий | Отдельная машина / окружение | Кросс-платформа |

---

## 4. Единые требования к ресурсам и верификации

- Перед каждой фазой, требующей пересборки `FlowlyCore.xcframework` (**11C**, **13A**, **13B–C**, **14**), проверять свободное место на `/` (держать ≥ 8.5 GB, при < 8 GB остановиться).
- Все Rust-изменения сопровождать детерминированными `cargo test -p flowly-core` без зависимости от живых API.
- Не дублировать работу: например, оптимизацию `RwLock` и `ios_audio` делать целиком в **11C**, а не растягивать на 13A/14.
