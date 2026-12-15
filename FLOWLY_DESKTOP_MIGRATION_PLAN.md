# Flowly — План миграции и модернизации Desktop-версии (`FLOWLY_DESKTOP_MIGRATION_PLAN.md`)

**Дата создания:** 2026-12-15  
**Статус:** Документация актуальна на момент завершения **Phase 13C** (`bab5be1` в root, `7ae8ca8` в `ios/Flowly/Flowly`).  
**Правило сопровождения:** Кратко обновлять этот документ после каждого следующего этапа разработки.

---

## 1. Реестр реализованных улучшений iOS и Shared Rust Core

| Область | Реализованные компоненты и улучшения | Классификация переносимости | Ссылки (код, отчёты, коммиты) |
| :--- | :--- | :--- | :--- |
| **Lyrics Engine 2.0** | `LyricsEngine`, `LyricsDocument`, провайдеры (`YandexLyricsProvider`, `LrclibProvider`, `KugouProvider`, `LrcRedProvider`, `BiniLyricsProvider`, `LyricsPlusProvider`, `BetterLyricsProvider`), дедупликация запросов, прогрессивный upgrade (`line -> word`), `UserOffsetStore`, кэш с версией схемы | **Напрямую переиспользуемо** (через `flowly-core`) | [crates/flowly-core/src/lyrics_v2/](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/lyrics_v2), [LYRICS_ENGINE_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/LYRICS_ENGINE_V2_PLAN.md), [LYRICS_ENGINE_V2_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/LYRICS_ENGINE_V2_FINAL_REPORT.md), коммиты `5510564`, `5308d52`, `6093a08` |
| **Networking & Retry** | Общий `reqwest::Client`, `send_idempotent_with_retry`, парсинг `Retry-After` (`parse_raw_retry_after_secs`), маппинг `401/403 -> Unauthorized`, `429 -> RateLimited { retry_after_secs }` | **Напрямую переиспользуемо** (через `flowly-core`) | [proxy.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/network/proxy.rs), [providers/mod.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/mod.rs), коммиты `a811388`, `c68829a` |
| **Yandex Provider 2.0** | `load_or_create_device_id`, `set_device_os`, `check_response`, `CollectionLoadResult<T>` без обрезки `.take(25)`/`.take(150)`, семафор `Semaphore::new(6)`, `search_page`, `resolve_cache` с TTL, `liked_cache` с `auth_epoch`, `quality == 1` (320 kbps), `fetch_similar_tracks` | **Напрямую переиспользуемо** (через `flowly-core`; на Desktop выставлять `set_device_os("win32")` / `macOS` / `linux`) | [yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs), [FLOWLY_YANDEX_API_AUDIT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_YANDEX_API_AUDIT.md), [FLOWLY_PHASE_11C_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_11C_FINAL_REPORT.md), [FLOWLY_PHASE_13A_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_13A_FINAL_REPORT.md), коммиты `1e3ff10`, `c68829a` |
| **Wave / Rotor Engine 2.0** | Неблокирующий конвейер `prepare_rotor_fetch` -> `execute_rotor_fetch` -> `commit_rotor_fetch`, `wave_fetch_lock`, `wave_generation`, `RotorBatchDiagnostics`, `resolve_wave_seed` (`settingEnergy:` vs `settingMood:`), мягкая история `MAX_WAVE_HISTORY = 30` с релаксацией, удаление `/tracks/{id}/similar` из Волны, сохранение сессии при `Network`/`429`/`401`, `queue_rotor_feedback`, `report_play_with_context`, `set_track_dislike_with_context` | **Напрямую переиспользуемо** (через `flowly-core`) + **Требует адаптации** в Svelte/Tauri-очереди | [yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs), [lib.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/lib.rs), [FLOWLY_WAVE_ENGINE_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_WAVE_ENGINE_V2_PLAN.md), [FLOWLY_PHASE_13B_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_13B_FINAL_REPORT.md), [FLOWLY_PHASE_13C_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_13C_FINAL_REPORT.md), коммиты `ac77734`, `b2db9a8`, `f900812`, `bab5be1` |
| **AudioCacheV2 (LRU)** | Атомарная запись, 16-байтная детекция формата (`detect_audio_ext`), изоляция по `account_scope`, LRU-вытеснение | **Напрямую переиспользуемо** (через `flowly-core`, опционально для Desktop-кэша) | [track_cache.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/track_cache.rs), коммит `a811388` |
| **PlaybackContext** | Типизированная модель источника воспроизведения (`wave`, `likedTracks`, `playlist`, `album`, `artist`, `search`, `chart`, `custom`), централизованная локализация названий («Чарт», «Поиск», «Моя волна»), изоляция Rotor от обычных коллекций | **Требует адаптации** (перенос модели в TypeScript/Svelte store и Tauri-команды) | [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift), коммиты `88116a5`, `1ca0a46`, `bb6527a` |
| **Flowly Uncut** | 4-состояния статуса цензуры (подтверждённый Uncut / цензурированный / неизвестный оригинал / недоступен), без ложного показа бейджа | **Требует адаптации** (UI-компонент и popover/tooltip в Svelte) | [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift), коммиты `e423059`, `1ca0a46` |
| **Atmosphere Design System** | OLED Black палитра, editorial serif + системный sans-serif, многослойное локальное освещение, органические световые потоки, деликатное зерно, scroll-aware затухание, адаптивные акценты обложки | **Требует адаптации** (CSS/WebGL/Canvas токены и Svelte-компоненты под окна Desktop, hover/focus, ресайз) | [FLOWLY_PHASE_11A_1_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_11A_1_FINAL_REPORT.md), [FLOWLY_PHASE_11D_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_11D_FINAL_REPORT.md) |
| **Instant Launch** | Local-first старт, явная state-машина авторизации, версионированные атомарные снапшоты Home/Library с изоляцией аккаунта, stale-while-revalidate | **Требует адаптации** (файловый снапшот в `app_data_dir` + старт Svelte store до сетевой валидации) | [FLOWLY_STARTUP_PERFORMANCE_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_STARTUP_PERFORMANCE_PLAN.md), [FLOWLY_PHASE_11B_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_11B_FINAL_REPORT.md) |
| **Performance Lab & Wave Diagnostics** | `WaveDiagnosticsSnapshot` (станция, `used_seeds`, режим сессии, `raw -> accepted`, причины исключений, `feedback`, `prefetch`, ошибки без секретов), экспорт отчёта | **Требует адаптации** (диагностическая панель в Settings/DevTools Desktop) | [PerformanceCoordinator.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift), [PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift), коммиты `c41f2f3`, `7ae8ca8` |
| **iOS-специфичные компоненты** | `AVAudioEngine` dual-deck, `AVAudioSession`, `MPNowPlayingInfoCenter` + Lock Screen Motion, SwiftUI Liquid Glass `TabView`, `Keychain`, iOS `Dev`/`IPA` скрипты | **Специфично для iOS** (не переносить напрямую; на Desktop свои аналоги: WebAudio / Rodio / Symphonia, OS media controls, `keyring`) | [FLOWLY_PHASE_11A_FINAL_REPORT.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_PHASE_11A_FINAL_REPORT.md), [FLOWLY_ATMOSPHERE_MOTION_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_ATMOSPHERE_MOTION_V2_PLAN.md) |
| **Будущий AutoMix V2** | Планируемый `TrackAnalyzer 2.0`, `AutoMixPlanner` (beat-grid, LUFS, dynamic EQ, bass-swap, limiter) | **Требует адаптации** (контракты анализа и правил переходов переносимы; DSP-граф реализуется отдельно под Desktop-аудио) | [FLOWLY_AUTOMIX_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_AUTOMIX_V2_PLAN.md) |

---

## 2. Интеграция с `flowly-core` и устаревшие Desktop-вызовы

В настоящее время [src-tauri/Cargo.toml](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/Cargo.toml) **не подключён** к `crates/flowly-core` и содержит дублирующие локальные реализации.

### 2.1. Подключение зависимостей и структур `flowly-core`
1. Добавить в [src-tauri/Cargo.toml](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/Cargo.toml):
   ```toml
   flowly-core = { path = "../crates/flowly-core" }
   ```
2. Точки интеграции в Tauri (`src-tauri/src/`):
   - **`YandexMusicProvider`** (с настройкой `set_device_os("win32" | "macOS" | "linux")` и `load_or_create_device_id(&app_data_dir)`).
   - **`LyricsEngine`** (`crates/flowly-core/src/lyrics_v2/engine.rs`): единый движок текстов с `LyricsDocument`, `LyricsFetchOptions`, `UserOffsetStore`.
   - **Новые структуры и методы Rotor 2.0** (`yandex.rs`, `lib.rs`):
     - `RotorFetchSnapshot`, `RotorFetchOutcome`, `RotorBatch`, `RotorSessionInfo`, `RotorBatchDiagnostics`.
     - `prepare_rotor_fetch`, `execute_rotor_fetch`, `commit_rotor_fetch`, `resolve_wave_seed`, `queue_rotor_feedback`, `prepare_track_started_request`, `report_play_with_context`, `set_track_dislike_with_context`, `fetch_similar_tracks`.
     - `CollectionLoadResult<T>`, `search_page`, `check_response`, `ProviderError::RateLimited` / `InvalidResponse`.

### 2.2. Устаревшие Desktop-вызовы, подлежащие замене
1. **[src-tauri/src/lyrics.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/src/lyrics.rs)** и вызов `fetch_lyrics` в [src-tauri/src/commands.rs#L2386](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/src/commands.rs#L2386) -> заменить на `flowly_core::lyrics_v2::LyricsEngine` (с поддержкой прогрессивного word-sync и offset).
2. **[src-tauri/src/providers/yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/src/providers/yandex.rs)** (дублирующий провайдер) -> удалить/заменить на реэкспорт `flowly_core::providers::yandex::YandexMusicProvider`.
   - В частности, устаревший `fetch_wave_tracks_excluding` (`src-tauri/src/providers/yandex.rs:728-785`) с инъекцией `/tracks/{id}/similar`, `YandexMusicAndroid/24023621` в `/rotor/wave/last` и `/plays` (L508, L714) и жёсткие лимиты плейлистов.
3. **[src-tauri/src/commands.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/src-tauri/src/commands.rs)**:
   - `set_wave_tuned_seeds` (L711, L1735) -> использовать `wave_start`-конвейер (`prepare_rotor_fetch` -> `execute_rotor_fetch` -> `commit_rotor_fetch`) без сброса сессии при догрузке.
   - `rotor_report_play` (L2676) -> заменить на `report_play_with_context(..., context, context_item, is_wave)` + синхронный `queue_rotor_feedback` и `trackStarted`.
   - `set_track_dislike` (L1665) -> заменить на `set_track_dislike_with_context(&track.id, is_wave)`.

---

## 3. Последовательный план миграции Desktop и критерии приёмки

### Этап D1 — Подключение `crates/flowly-core` и Yandex Provider 2.0
- **Объём:** Подключить `flowly-core` в `src-tauri/Cargo.toml`, заменить дубли `models.rs`, `network/`, `providers/yandex.rs` на `flowly-core`, выставить `load_or_create_device_id` и `set_device_os` под ОС Desktop.
- **Приёмка:** Сборка `cargo check` без дублей моделей; плейлисты > 25 и > 150 треков загружаются полностью (`CollectionLoadResult`); `429 Retry-After` и `401` маппятся типизированно.

### Этап D2 — Миграция Lyrics Engine 2.0
- **Объём:** Перевести `commands.rs` (`fetch_lyrics`) на `LyricsEngine` V2; обновить Svelte-плеер текстов под `LyricsDocument` (`word` / `line` / `plain`, `instrumental`, `user_offset_ms`, прогрессивное обновление).
- **Приёмка:** Работают word-sync караоке, ручной offset, отмена устаревших запросов при быстром переключении треков и отсутствие ложного кэширования сетевых сбоев.

### Этап D3 — Wave Engine 2.0, `PlaybackContext` и изоляция контекстов
- **Объём:** Внедрить `PlaybackContext` в Svelte/Tauri store (`wave`, `chart`, `search`, `playlist`, `album`, `artist`, `likedTracks`), перенести логику `wave_start` / `wave_next_batch` (prefetch при `<= 4` треках, без зацикливания буфера), `queue_rotor_feedback`, `trackStarted`, `report_play_with_context` и `fetch_similar_tracks`.
- **Приёмка:** Обычные альбомы/чарт/поиск не отправляют `radioSessionId` и не загрязняют Rotor; Волна не подменяется медиатекой или `/tracks/{id}/similar`; смена настроения отменяет устаревшие батчи и сохраняет релевантность.

### Этап D4 — Instant Launch, Flowly Uncut и Performance / Wave Diagnostics
- **Объём:** Внедрить версионированные атомарные снапшоты Home/Library, явную state-машину сессии, 4-состояния Flowly Uncut и панель **Wave Diagnostics** в настройках/DevTools Desktop.
- **Приёмка:** Мгновенный рендер кэшированного интерфейса до сетевой валидации; диагностика Волны показывает `raw -> accepted`, `seeds` и статус `feedback` без токенов/UID.

### Этап D5 — Atmosphere Design System & AutoMix V2
- **Объём:** Адаптировать токены Atmosphere (OLED Black, editorial serif, световые потоки, scroll-aware затухание) для Svelte UI и перенести правила/планировщик `AutoMix V2` поверх Desktop-аудиодвижка после завершения `Phase 12A–12C` на iOS.
- **Приёмка:** Визуальное единство Desktop и iOS; стабильный crossfade/beatmatch без клиппинга и регрессий производительности.

---

## 4. Связанные документы и политика сохранности в Git
- Дорожная карта и этапы: [FLOWLY_MASTER_ROADMAP.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_MASTER_ROADMAP.md), [FLOWLY_IOS_BACKEND_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_IOS_BACKEND_V2_PLAN.md), [FLOWLY_CLOUD_ARCHITECTURE_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_CLOUD_ARCHITECTURE_PLAN.md).
- Запрещено коммитить токены, сертификаты (`.p12`, `.cer`), provisioning profiles (`.mobileprovision`), локальные кэши (`target/`, `DerivedData/`, `ios_audio/`) и файлы секретов.
