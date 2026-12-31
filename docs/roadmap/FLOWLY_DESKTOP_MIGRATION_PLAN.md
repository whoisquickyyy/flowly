# FLOWLY DESKTOP MIGRATION PLAN

> Текущий статус: **PC 0 – PC 6 приняты, PC 7 (AutoMix Hybrid) реализован** на ветке `main`; на ветке **`desktop-silk`** завершён редизайн **Flowly 2.0 Silk** (Phases 4.1–4.4, Audio Regression `ManualSkip`, Phase 5, см. [CURRENT_STATE.md](file:///c:/Projects/music-zcode/CURRENT_STATE.md)). По умолчанию активен **Legacy AutoMix**.
> Репозиторий: `whoisquickyyy/flowly` (`c:\Projects\music-zcode`).

## Статус этапов миграции

| Этап | Название | Статус | Ключевые коммиты / отчёт |
|---|---|---|---|
| **PC 0** | Desktop Migration Audit | Завершён | `FLOWLY_DESKTOP_MIGRATION_PLAN.md` |
| **PC 1** | Shared Core Foundation (`flowly-core`) | Принят | `fe0916f`, [FLOWLY_PC_1_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_1_REPORT.md) |
| **PC 2** | Yandex API Reliability, Pagination & AudioCacheV2 | Принят (12/12) | `6233329`, `5b236d2`, [FLOWLY_PC_2_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_2_REPORT.md) |
| **PC 3** | Rotor Session Engine 2.0 & PlaybackContext | Принят | `f7197cd`, [FLOWLY_PC_3_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_3_REPORT.md) |
| **PC 4** | Lyrics Engine V2 | Принят | [FLOWLY_PC_4_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_4_REPORT.md) |
| **PC 5** | AudioAnalysis V2 & Music Index | Завершён | [FLOWLY_PC_5_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_5_REPORT.md) |
| **PC 5.1 – 5.4.3** | AutoMix DSP fix, Dev Launch, Wave Session Recorder, Rotor `/plays` & Queue Continuation | Принят (104 трека) | `28dd704`, `5d8fdff`, `84cc28e`, `c5839a6`, `e965bb2`, `9c10d80`, [FLOWLY_PC_5_4_3_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_5_4_3_REPORT.md) |
| **PC 6** | Smart Mix & Timeline Engine | Принят | [FLOWLY_PC_6_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_6_REPORT.md) |
| **PC 7** | AutoMix Hybrid (TransitionPlan + Web Audio DSP) | Реализован (ожидает приёмки) | [FLOWLY_PC_7_REPORT.md](file:///c:/Projects/music-zcode/docs/reports/desktop/FLOWLY_PC_7_REPORT.md) |
| **PC 8** | UI Polish: UNCUT 4-State, Atmosphere Transition & Performance Lab | Ожидает | — |

## Cross-Platform Core Sync (`crates/flowly-core` на `main` для iOS и Android)

Исправления и улучшения общего `flowly-core`, накопленные на `main` при реализации PC 1 – PC 5.4.3 и подлежащие обратной синхронизации в `ios-dev` и будущий Android:
- `fe0916f`: подключение `flowly-core` без обязательной генерации UniFFI и без зависимостей от Tauri/Windows.
- `6233329`, `5b236d2`: `StreamCacheWriter`, ref-counted `protected_explicit` для одновременного HTTP-стриминга и записи кеша.
- `f7197cd`: `PlaybackContext`, `queue_generation`, lock-free отправка play report.
- `28dd704`, `5d8fdff`: экспорт/восстановление `wave_recent_history`, снимок диагностики Rotor, HTTP-статусы feedback и `raw_tracks`.
- `84cc28e`, `c5839a6`, `e965bb2`: RFC3339 UTC миллисекунды (`YYYY-MM-DDThh:mm:ss.SSSZ`) в теле `/plays`, в `?clientNow=` и Rotor feedback, жизненный цикл `playId`, `trackLengthSeconds`, `queueRevision` и `queueEntryId`.

---

## 1. Repository State

- **Текущая ветка:** `main` (синхронизирована с `origin/main`).
- **Локальные изменения на `main`:** модифицирован только `src-tauri/Cargo.lock` (unstaged); чистый рабочий код без незакоммиченных правок.
- **Выполнен безопасный `git fetch origin`:** подтянута ветка `origin/ios-dev` и тег `beta`.
- **Общий базовый коммит (`git merge-base main origin/ios-dev`):** `a1311caf425bb6633dd57f805ebcdca55a09c8ad` (`chore: release v0.1.20`).
- **Степень расхождения (`git rev-list --left-right --count main...origin/ios-dev`):** `0  73` — ветка `main` находится на общем базовом коммите, `origin/ios-dev` опережает `main` на 73 коммита.
- **Разница по директориям Desktop (`git diff --stat main..origin/ios-dev -- src-tauri src`):** пусто — `src-tauri/` и `src/` на `origin/ios-dev` полностью идентичны `main`. Все наработки iOS сосредоточены в `crates/flowly-core/`, `ios/` и `docs/`.

---

## 2. Desktop Architecture Audit (`main`)

| Подсистема | Фактическое состояние на `main` | Ключевые файлы |
|---|---|---|
| **Rust Core** | Монолит внутри `src-tauri/src/`, не выделен в переиспользуемый крейт. Зависит от `tauri`, `windows`, `souvlaki`, `discord-rich-presence`, `webview2-com`. | `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src-tauri/src/player.rs`, `src-tauri/src/models.rs` |
| **Tauri IPC** | ~100+ команд в `commands.rs` + подмодули `together::commands`, `together::server_embed`, `together::relay::commands`. Управление состоянием через `AppState` (`Arc<RwLock<...>>`). | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` |
| **Svelte Frontend** | Svelte 5 + Vite 8 + TypeScript + `bits-ui`. UI-компоненты и локальные движки в `src/lib/` (playback, queue/UI glue, AutoMix planner, analyzer, Camelot, lyrics word-sync, Jam/Together). | `src/App.svelte`, `src/lib/api.ts`, `src/lib/types.ts`, `src/lib/components/*.svelte` |
| **Аудиодвижок** | Web Audio API в WebView (`AudioContext` + dual `HTMLAudioElement` `elA`/`elB`, `MediaElementAudioSourceNode`, `GainNode`, `BiquadFilterNode` 10-band EQ, `DynamicsCompressorNode`, `AnalyserNode`, 8D/reverb/speed/pitch). Потоки идут через локальный HTTP-прокси `proxy_server.rs` (`127.0.0.1:<port>`). | `src/lib/audioEngine.ts`, `src-tauri/src/proxy_server.rs` |
| **Yandex Music API** | Прямой провайдер `YandexMusicProvider` в `src-tauri/src/providers/yandex.rs` (1666 строк): auth, device auth, landing, liked, playlists, album, artist, search, quality, DoH/proxy (`network/`). Без `auth_epoch`, `Retry-After` backoff и `RESOLVE_URL_TTL_SECS`. | `src-tauri/src/providers/yandex.rs`, `src-tauri/src/network/` |
| **Rotor / Моя волна** | Базовая реализация в `yandex.rs` (`rotor_session`, `rotor_prev`, `rotor_track_event`, `rotor_report_play`, `fetch_wave_tracks_excluding`) + `wave_active`, `wave_weights` в `AppState`. Без атомарного snapshot/commit, без `wave_generation` и очереди отложенного feedback. | `src-tauri/src/providers/yandex.rs`, `src-tauri/src/commands.rs` |
| **Очередь воспроизведения** | `PlayerState.queue`, `shuffle_bag`, `play_history`, `forward_history` в `AppState` (`player.rs`, `commands.rs`). Нет типизированного `PlaybackContext`, нет `queueGeneration` / `authGeneration`, нет `Smart Mix` движка в Rust. | `src-tauri/src/player.rs`, `src-tauri/src/commands.rs` |
| **AutoMix** | Реализован во фронтенде: `transitionPlanner.ts` (`planAutoTransition`, `isSpokenOrLive`, `beatQuantizedSeconds`), `trackAnalyzer.ts` (Web Audio onset BPM + vocal energy в `localStorage`), `camelot.ts` (`pickSmartNextTrack`, `LiveAudioAnalyzer`). Анализ и планирование привязаны к браузеру и `localStorage`. | `src/lib/transitionPlanner.ts`, `src/lib/trackAnalyzer.ts`, `src/lib/camelot.ts`, `src/lib/audioEngine.ts` |
| **Тексты песен** | `src-tauri/src/lyrics.rs` (363 строки) + фронтенд `src/lib/lyricsWordSync.ts` (парсинг TTML и word-sync). Нет единого `LyricsEngine` v2 с многоуровневым кешем, `CanonicalTrackIdentity`, `LyricsFetchToken` и оффсетами в Rust. | `src-tauri/src/lyrics.rs`, `src/lib/lyricsWordSync.ts`, `src/lib/components/LyricsPanel.svelte` |
| **Кеширование и offline** | `TrackCache` (`src-tauri/src/track_cache.rs`, 209 строк) + `LoudnessCache` (`src-tauri/src/loudness.rs`, EBU R128 через `ebur128` + `symphonia`). Кеш треков без стриминговой записи `AudioCacheV2`, защиты активного пути и `account_scope`. | `src-tauri/src/track_cache.rs`, `src-tauri/src/loudness.rs` |
| **Комнаты совместного прослушивания** | Полноценный стек Together: `src-tauri/src/together/` (host, guest, state, wire, relay client/crypto/keys/embed server) + `src/lib/jamRoom.ts`, `jamStore.svelte.ts`, `jamSync.ts`, `jamTransport.ts`, `RoomView.svelte`. | `src-tauri/src/together/`, `src/lib/jam*.ts` |
| **Настройки и системные интеграции** | Windows SMTC (`media_controls.rs` / `souvlaki`), Windows Taskbar Controls (`taskbar_controls.rs`), Tray + WebView2 suspend (`lib.rs`), Discord RPC (`discord_rpc.rs`), Web Remote (`web_remote.rs`), SoundCloud (`providers/soundcloud.rs`), Local Library (`local_library.rs`), Ynison (`ynison.rs`), YouTube Clip (`youtube_clip.rs`), Snippets (`samples.rs`), Recap (`recap.rs`), Backup (`commands.rs`), OTA (`tauri-plugin-updater`), `SecretStore` (`auth/mod.rs`). | `src-tauri/src/*.rs`, `src/lib/components/SettingsView.svelte` |

---

## 3. iOS Migration Audit (`origin/ios-dev`)

Проверка выполнена по фактическому коду в `crates/flowly-core/src/` и `ios/Flowly/Flowly/Flowly/`, без опоры на тексты roadmap.

### Категория 1: Готовые к прямому переносу (реализованы в `crates/flowly-core` без привязки к Apple/UI)

1. **Yandex API reliability** (`crates/flowly-core/src/providers/yandex.rs`, `providers/mod.rs`, `track_cache.rs`):
   - `ProviderError::RateLimited { retry_after_secs }`, `check_response`, HTTP-обработка 429/5xx.
   - `RESOLVE_URL_TTL_SECS` (300с) с изоляцией по качеству и `auth_epoch`, `invalidate_resolved_url`, `account_scope()`.
   - Персистентный `device_id` (`load_or_create_device_id`), `set_device_os`, выбор качества (`select_best_mp3_info`, 320 kbps).
   - `AudioCacheV2` (`track_cache.rs`): атомарная запись через `.tmp`, защита активного пути (`mark_active_path`, `protect_path`), `stream_response_to_cache`, `clear_account_scope`, `cleanup_abandoned_tmp`, per-key `tokio::sync::Mutex`.
2. **Rotor Session API и feedback** (`crates/flowly-core/src/providers/yandex.rs`):
   - Полная Rotor Session Engine 2.0: `RotorSessionInfo`, `RotorBatch`, `RotorFeedbackEvent`, `RotorBatchDiagnostics`, `RotorFetchSnapshot`, `RotorFetchOutcome`.
   - Lock-free схема `prepare_rotor_fetch` → `execute_rotor_fetch` → `commit_rotor_fetch`.
   - Буферизация отложенного feedback (`MAX_ROTOR_DEFERRED = 50`), `queue_rotor_feedback`, `report_play_with_context`, `finalize_rotor_batch`, `set_track_dislike_with_context`, `wave_generation()`.
3. **Загрузка больших плейлистов** (`crates/flowly-core/src/providers/yandex.rs`):
   - `fetch_liked_track_ids`, `fetch_tracks_by_ids` (батчевая догрузка), `fetch_playlists_with_completeness` (полная пагинация и контроль полноты).
4. **Поиск и пагинация** (`crates/flowly-core/src/providers/yandex.rs`):
   - `search_page(query, page)` для постраничной загрузки результатов.
5. **Lyrics V2** (`crates/flowly-core/src/lyrics_v2/`):
   - Полный движок `LyricsEngine`: `CanonicalTrackIdentity`, `LyricsFetchOptions`, `LyricsFetchToken` (отмена гонок), `LyricsResultState`, `LyricsSyncType`, `LyricsCacheStore` (дисковый кеш + user offset), провайдеры (`YandexLyricsProvider`, `LrclibProvider`, `BetterLyricsProvider`, `BiniLyricsProvider`, `KugouProvider`, `LrcRedProvider`, `LyricsPlusProvider`), парсеры (`parsers.rs`), тесты (`tests.rs`).
6. **AudioAnalysis и музыкальный индекс** (`crates/flowly-core/src/audio_analyzer/`):
   - `AudioAnalyzerEngine`, `AudioAnalyzerSession` (streaming `push_planar_f32` / `push_interleaved_f32`), `AnalysisCache` на диске (`AudioAnalysisV2`), `AnalysisReliability`, `TrackPhraseSegment`, BPM, beat grid, downbeats, Camelot key, EBU R128 loudness, vocal energy.
7. **AutoMix TransitionPlan** (`crates/flowly-core/src/transition_planner/`):
   - `build_transition_plan(TransitionPlanRequest) -> TransitionPlan`, `evaluate_camelot_compatibility`, `compute_settings_fingerprint`, `eval_volume_curve`, `eval_bass_swap_gains`, `render_offline_transition` (офлайн-тестирование кривых).
8. **Smart Mix (алгоритмическое ядро и очередь)** (`crates/flowly-core/src/smart_queue/`):
   - `plan_smart_queue` (`compatibility.rs`, `queue_engine.rs`), `SplitMix64` детерминированный `fisher_yates_shuffle`, `merge_paginated_into_shuffled_tail`, `resolve_collection_queue_ids`, `PlaybackTimeline` (`timeline.rs` с `TimelineOrderMode`, `TimelineRepeatMode`, `regenerate_smart_queue_from_collection`, `restore_for_account`).

### Категория 2: Требующие адаптации Rust Core (часть логики на Swift в `ios/`, нужно поднять в `flowly-core` или адаптировать под Desktop IPC)

1. **Typed PlaybackContext** (`PlayerStore.swift` → отсутствует в `flowly-core` и `src-tauri`):
   - На iOS `enum PlaybackContext: Equatable` живёт в Swift (`PlayerStore.swift`) и изолирует Wave/Playlist/Album/Artist/Liked/Search, предотвращая смешение контекстов и блокируя Smart Mix для Wave (`effectivePlaybackOrderMode`).
   - Для Desktop необходимо формализовать `PlaybackContext` в `flowly-core` / `models.rs` и прокинуть через Tauri IPC в Svelte.
2. **Queue generation и auth generation** (`PlayerStore.swift` + частично `auth_epoch` в `yandex.rs`):
   - `auth_epoch` уже есть в `yandex.rs`, но `queueGeneration` и `shadowQueueGeneration` (защита от устаревших async-ответов при быстром переключении треков/контекстов) реализованы только в `PlayerStore.swift`.
   - Нужна явная поддержка `queue_generation` в `PlayerState` / `PlaybackTimeline` в Rust Core и проверка поколений в Tauri-командах.
3. **BPM, beat grid, Camelot, loudness (интеграция с Desktop)**:
   - В `flowly-core` алгоритмы готовы (`audio_analyzer`, `ebur128`, `symphonia`), но на Desktop анализ сейчас раздвоен: громкость в `src-tauri/src/loudness.rs`, а BPM/vocal/Camelot — в JS (`trackAnalyzer.ts` + `camelot.ts` + `localStorage`).
   - Нужно перевести Desktop на `flowly-core::audio_analyzer` (декодирование через `symphonia` в Rust, единый дисковый кеш `AnalysisCache`), сохранив совместимость с `LoudnessCache` или мигрировав его.
4. **UNCUT (серверная/провайдерная часть и 4-state модель)**:
   - На Desktop уже есть `censor.svelte.ts` + `censorOverrides.ts`. На iOS добавлена строгая 4-состоятельная модель `UncutPlaybackStatus` (`unknownOriginal`, `confirmedUncut`, `censoredBySetting`, `uncutUnavailable`) и интеграция с кешем (`isClean`).
   - Статусную модель и политику кеширования нужно вынести в общие модели/IPC, сохранив существующую Desktop-базу обхода цензуры.

### Категория 3: Требующие реализации в Desktop frontend (Svelte + Web Audio API)

1. **AutoMix Live (исполнение на Desktop)**:
   - На iOS `AudioEngineManager.swift` использует `AVAudioEngine`, `AVAudioTime`, `AVAudioUnitTimePitch`, sample-accurate scheduling, dual-deck gain/EQ/varispeed.
   - На Desktop аудиодвижок — `Web Audio API` (`src/lib/audioEngine.ts`) с `HTMLAudioElement`. Прямой перенос `AVAudioTime` невозможен: требуется адаптация `audioEngine.ts` под `TransitionPlan` из Rust Core (точные `AudioContext.currentTime` кривые `linearRampToValueAtTime` / `setValueCurveAtTime`, bass-swap через `BiquadFilterNode`, incoming cue seek до старта фейда, отмена запланированного перехода при ручном skip/seek, telemetry в IPC).
2. **Smart Mix UI и 3-режимный порядок воспроизведения**:
   - В `App.svelte` / плеере Desktop нужно поддержать 3 режима (`Original`, `Shuffle`, `Smart Mix`), UI-индикацию совместимости переходов, обновление хвоста очереди при пагинации без сброса текущего трека.
3. **Lyrics V2 UI**:
   - Адаптация `LyricsPanel.svelte` под `LyricsDocument` из Rust Core (karaoke word-sync, инструментальные паузы, статус результата, пользовательский offset `set_user_offset_ms`).
4. **Atmosphere Transition** (`FullPlayerView.swift` в `06eb85c`):
   - На iOS реализовано визуальное сопровождение перехода: кроссфейд обложек (`previousArtwork` → `currentArtwork`), маркеры cue/перехода на seekbar, реакция фона на `transitionState == .mixing`. На Desktop это делается в Svelte-компонентах (`ReactiveBackground.svelte`, `VibeBackground.svelte`, `ProgressBarMD3.svelte`).
5. **UNCUT UI (4-state бейдж и поповер)**:
   - Отображение 4 состояний `UncutPlaybackStatus` рядом с качеством звука в плеере Desktop.
6. **Performance Lab (Desktop-версия)**:
   - На iOS `PerformanceLabView.swift` + `PerformanceCoordinator.swift` отображают системный профиль, тайминги старта, диагностику AudioEngine, Wave (Rotor 2.0), Transition Intelligence (Shadow 12B), AutoMix 2.0 Execution, Transition History, Smart Queue, Smart Preload, Loudness, Cache.
   - Для Desktop это отдельная диагностическая панель/модалка в Svelte (вызов по горячей клавише или из Settings), читающая телеметрию из Rust Core и `audioEngine.ts`.

### Категория 4: Специфичные для iOS и не требующие переноса

- SwiftUI / UIKit views и жесты (`FullPlayerView.swift` iOS-специфичные swipe-жесты, Liquid Glass TabView, `ProfileDrawerView`, `OnboardingView`).
- `AVAudioEngine` / `AVAudioSession` / `AVAudioTime` / `NowPlayingService.swift` (`MPNowPlayingInfoCenter`, `MPRemoteCommandCenter`) — на Desktop это `Web Audio API` + `media_controls.rs` (`souvlaki` SMTC) + `taskbar_controls.rs`.
- `KeychainHelper.swift` (iOS Keychain) — на Desktop уже используется `SecretStore` + `keyring`.
- `Haptics.swift` (UIKit `UIImpactFeedbackGenerator`).
- `PerformanceCoordinator.swift` в части iOS-термалов/памяти iPhone 12 (4GB RAM) и `OSSignposter` / `MetricKit` / `Atmosphere Classic Mode` для слабых мобильных GPU.
- `HomeSnapshotCache.swift` в iOS-реализации (iCloud backup exclusion и т.д.).

---

## 4. Shared Core Strategy (Desktop + iOS + Android)

### Цель
Выделить `crates/flowly-core` в единый **platform-agnostic Rust Core** workspace-крейт, используемый:
1. **Desktop (`src-tauri`)** — напрямую как Rust dependency (`flowly-core = { path = "../crates/flowly-core" }`), через Tauri IPC в Svelte.
2. **iOS (`ios/Flowly`)** — через существующий `uniffi` слой (`flowly_core.swift`).
3. **Android (будущий)** — через тот же `uniffi` (Kotlin bindings) без дублирования бизнес-логики.

### Целевая структура Cargo Workspace

```text
flowly/
├── Cargo.toml                  # Workspace: members = ["crates/flowly-core", "src-tauri", ...]
├── crates/
│   └── flowly-core/            # Общая бизнес-логика (без tauri, windows, UI, AudioContext/AVAudioEngine)
│       ├── Cargo.toml          # feature flags: default / uniffi (опционально)
│       └── src/
│           ├── providers/      # Yandex (reliability, Rotor 2.0, pagination), SoundCloud (перенос позже)
│           ├── audio_analyzer/ # BPM, beat grid, Camelot, EBU R128, vocal, AnalysisCache
│           ├── transition_planner/ # TransitionPlan, curves, bass swap, offline render
│           ├── smart_queue/    # PlaybackContext, PlaybackTimeline, Smart Mix, Fisher-Yates
│           ├── lyrics_v2/      # Multi-provider LyricsEngine, parsers, cache, offsets
│           ├── track_cache.rs  # AudioCacheV2 (atomic, streaming, account_scope, LRU)
│           ├── network/        # DoH, proxy config, retry/backoff
│           ├── models.rs       # Track, Playlist, PlaybackContext, UncutStatus
│           └── ffi.rs          # UniFFI wrapper (за #[cfg(feature = "uniffi")])
├── src-tauri/                  # Desktop-адаптер (Tauri IPC, WebView2, SMTC, Tray, Discord, Together, WebRemote)
├── src/                        # Svelte 5 Desktop UI + Web Audio Engine
└── ios/                        # SwiftUI + AVAudioEngine + UniFFI
```

### Границы ответственности

| Слой | Общий `flowly-core` | Desktop (`src-tauri` + `src`) | iOS / Android |
|---|---|---|---|
| **Провайдеры и сеть** | Yandex API, Rotor 2.0, Retry/429, URL TTL, DoH/Proxy | Прокси-сервер `proxy_server.rs` для `<audio>`, SoundCloud, Local Library | Нативные URLSession/UniFFI вызовы |
| **Очередь и контекст** | `PlaybackContext`, `PlaybackTimeline`, `Smart Mix`, `Shuffle`, `queue_generation` | Tauri IPC обёртки вокруг `PlaybackTimeline`, сохранение в `SecretStore` | `PlayerStore` обёртки через UniFFI |
| **Анализ и планирование** | `AudioAnalyzerEngine`, `TransitionPlannerEngine`, `Loudness` | Передача PCM/файла из кеша в `AudioAnalyzerEngine`, передача `TransitionPlan` в JS | `TrackAnalyzer` (AVAudioFile → `push_planar_f32`) |
| **Исполнение аудио** | Только математика кривых и параметры (`TransitionPlan`, `gain`, `cue`) | `Web Audio API` (`audioEngine.ts`): dual `<audio>`, `GainNode`, `BiquadFilterNode` | `AVAudioEngine` / Android `ExoPlayer` / Oboe |
| **Тексты и кеш** | `LyricsEngine` v2, `AudioCacheV2` | Стриминг в `proxy_server.rs` с чтением из `AudioCacheV2`, `LyricsPanel.svelte` | `AudioEngineManager` + `LyricsView.swift` |
| **Системные интеграции** | Отсутствуют | Windows SMTC, Taskbar, Tray, WebView2 suspend, Discord RPC, Together, Web Remote, OTA | iOS `MPNowPlayingInfoCenter`, Keychain, Haptics |

### Совместимость
- **UniFFI (iOS/Android):** Все существующие `uniffi::Record` / `uniffi::Object` / `FlowlyError` в `crates/flowly-core` сохраняют текущие сигнатуры; новые поля добавляются только через backward-compatible структуры или отдельные методы. Вынесение `uniffi` под feature-флаг (или сохранение `rlib`) позволяет `src-tauri` линковаться без конфликтов с `tauri`.
- **Desktop IPC (Tauri):** Существующие имена Tauri-команд (`play_track`, `next_track`, `prev_track`, `start_station`, `get_track_lyrics` и т.д.) сохраняются на переходных этапах, меняясь внутри на вызовы `flowly-core` и постепенно расширяясь новыми полями (`PlaybackContext`, `queue_generation`, `TransitionPlan`).

---

## 5. Migration Roadmap (последовательные этапы)

### Критически важные функции Desktop, которые НЕЛЬЗЯ потерять
1. **Together / Комнаты совместного прослушивания** (`src-tauri/src/together/`, `jam*.ts`, `RoomView.svelte`, `relay/`).
2. **SoundCloud провайдер и OAuth** (`src-tauri/src/providers/soundcloud.rs`, мульти-источник в одном плеере).
3. **Локальная библиотека** (`local_library.rs`, сканирование папок, метаданные `lofty`).
4. **Windows-интеграции**: SMTC (`media_controls.rs`), Taskbar Thumbnail Controls (`taskbar_controls.rs`), Tray + WebView2 suspend (`lib.rs`), Autostart.
5. **Discord Rich Presence** (`discord_rpc.rs`) и **Web Remote** (`web_remote.rs`).
6. **DoH + Per-source Proxy** (`network/doh.rs`, `network/proxy.rs`) и локальный `proxy_server.rs`.
7. **Ynison sync** (`ynison.rs`), **YouTube Clips** (`youtube_clip.rs`), **Snippets** (`samples.rs`), **Recap / Wrapped** (`recap.rs`, `WrappedStoryModal.svelte`).
8. **AutoEQ, 10-band EQ, 8D, Vibe Reverb, Speed/Pitch** в `audioEngine.ts`.
9. **Backup Export/Import** (`export_backup`, `import_backup`), **Custom Background**, **OTA Updater** (`tauri-plugin-updater`).

---

### Этап PC 1 — Workspace & `flowly-core` Foundation (без изменения поведения)
- **Цель:** Перенести `crates/flowly-core` на `main` в единый Cargo workspace, не ломая сборку `src-tauri` и UniFFI.
- **Файлы и модули:** корневой `Cargo.toml` (новый), `crates/flowly-core/Cargo.toml`, `src-tauri/Cargo.toml`.
- **Зависимости:** нет.
- **Риски:** конфликт версий зависимостей (`reqwest` features: `rustls-tls-native-roots` в `src-tauri` vs `rustls-tls-webpki-roots` в `flowly-core`; `tokio` features).
- **Критерии приёмки:** `cargo check --workspace` и существующая сборка Desktop проходят без регрессий; `flowly-core` компилируется как `rlib` для `src-tauri`.
- **Тесты:** `cargo test -p flowly-core` (все существующие юнит-тесты в `flowly-core` зелёные).

### Этап PC 2 — Yandex API Reliability, Pagination & AudioCacheV2
- **Цель:** Перевести Desktop Yandex-провайдер и кеш треков на `flowly-core::providers::yandex` и `AudioCacheV2`.
- **Файлы и модули:** `src-tauri/src/providers/yandex.rs` (замена/делегирование в `flowly-core`), `src-tauri/src/track_cache.rs`, `src-tauri/src/proxy_server.rs`, `src-tauri/src/commands.rs` (`search_grouped`, `get_all_playlists`, `get_library_section`).
- **Зависимости:** PC 1.
- **Риски:** совместимость пути кеша существующих пользователей Desktop (чтобы не потерять уже закешированные треки); корректный стриминг через `proxy_server.rs` без блокировки файла при чтении/записи.
- **Критерии приёмки:** работают 429/5xx retry с `Retry-After`, TTL 300с на URL с `auth_epoch`, полная загрузка больших плейлистов/лайков, постраничный поиск, атомарная запись в `AudioCacheV2` с защитой активного трека.
- **Тесты:** интеграционные/мок-тесты `yandex.rs` (429 retry, pagination, URL TTL), тест чтения активного кешируемого трека через `proxy_server`.

### Этап PC 3 — Rotor Session Engine 2.0 & PlaybackContext / Generations
- **Цель:** Заменить legacy Wave-логику на `flowly-core` Rotor 2.0, внедрить типизированный `PlaybackContext`, `queue_generation` и `auth_generation`.
- **Файлы и модули:** `src-tauri/src/player.rs`, `src-tauri/src/commands.rs` (`start_my_wave`, `start_station`, `top_up_wave`, `next_track`, `report_wave_feedback`, `rotor_track_started`, `dislike_track`), `src/lib/types.ts`, `src/lib/api.ts`, `src/App.svelte`.
- **Зависимости:** PC 2.
- **Риски:** поломка восстановления последней сессии при старте (`AppState::new`), рассинхронизация очереди с `Together` (комнаты совместного прослушивания должны продолжать работать поверх новой очереди).
- **Критерии приёмки:** Моя волна не смешивает контексты, отбрасывает устаревшие async-ответы по `queue_generation`, корректно отправляет deferred feedback и dislike.
- **Тесты:** unit-тесты `PlaybackContext` и `queue_generation` в Rust; проверка сценариев смены волны/плейлиста/аккаунта.

### Этап PC 4 — Lyrics Engine V2
- **Цель:** Заменить `src-tauri/src/lyrics.rs` и разрозненный поиск текстов на `flowly-core::lyrics_v2::LyricsEngine`, подключить в `LyricsPanel.svelte`.
- **Файлы и модули:** `src-tauri/src/lyrics.rs` (удаление/переход на `flowly-core`), `src-tauri/src/commands.rs` (`get_track_lyrics`, `set_lyrics_offset` новый), `src/lib/components/LyricsPanel.svelte`, `src/lib/lyricsWordSync.ts`.
- **Зависимости:** PC 1, PC 2.
- **Риски:** потеря поддержки локальных LRC/встроенных тегов или специфических настроек `network_lyrics_settings` на Desktop.
- **Критерии приёмки:** единый кеш текстов, поддержка `LyricsFetchToken` (нет «прыгающих» текстов при быстром переключении треков), word-sync и сохранение пользовательского оффсета на трек.
- **Тесты:** `cargo test -p flowly-core lyrics_v2` + проверка UI на треках без текста / с word-sync / с instrumental.

### Этап PC 5 — AudioAnalysis V2 (BPM, Beat Grid, Camelot, Loudness) & Music Index
- **Цель:** Перенести анализ треков с браузерного JS (`trackAnalyzer.ts` + `localStorage`) и отдельного `loudness.rs` на `flowly-core::audio_analyzer` (`symphonia` + `ebur128` + дисковый `AnalysisCache`).
- **Файлы и модули:** `src-tauri/src/loudness.rs` (унификация с `AudioAnalyzerEngine`), `src-tauri/src/commands.rs`, `src/lib/trackAnalyzer.ts`, `src/lib/camelot.ts` (переход на данные из Rust IPC).
- **Зависимости:** PC 2 (`AudioCacheV2`).
- **Риски:** высокая нагрузка на CPU при одновременном анализе нескольких треков (нужен лимит concurrency, как в `TrackAnalyzer.swift` на iOS); миграция старого `loudness_cache`.
- **Критерии приёмки:** Rust Core считает BPM, beat grid, downbeats, Camelot, EBU R128 loudness и vocal energy из кешированных/локальных файлов и сохраняет в `AnalysisCache`.
- **Тесты:** `cargo test -p flowly-core audio_analyzer` + проверка анализа локального FLAC/MP3 и потокового трека из кеша.

### Этап PC 6 — Smart Mix & Timeline Engine
- **Цель:** Подключить `flowly-core::smart_queue` (`PlaybackTimeline`, `plan_smart_queue`, `fisher_yates_shuffle`, пагинационное слияние хвоста очереди).
- **Файлы и модули:** `src-tauri/src/player.rs`, `src-tauri/src/commands.rs` (`toggle_shuffle`, `update_queue`, новая команда `set_playback_order_mode`), `src/App.svelte`, `src/lib/types.ts`.
- **Зависимости:** PC 3, PC 5.
- **Риски:** конфликт с существующим `shuffle_bag` и порядком треков в `Together` (хост должен рассылать уже упорядоченную очередь).
- **Критерии приёмки:** 3 режима порядка (`Original`, `Shuffle`, `Smart Mix`), Smart Mix автоматически отключается для Wave (`PlaybackContext::is_wave`), догрузка больших плейлистов не перемешивает уже проигранную историю.
- **Тесты:** `cargo test -p flowly-core smart_queue` + сценарии переключения режимов и догрузки страниц.

### Этап PC 7 — AutoMix TransitionPlan + Web Audio Live Execution
- **Цель:** Заменить `src/lib/transitionPlanner.ts` на `flowly-core::transition_planner::build_transition_plan` и адаптировать `src/lib/audioEngine.ts` под точное исполнение `TransitionPlan`.
- **Файлы и модули:** `src-tauri/src/commands.rs` (команда `plan_transition`), `src/lib/transitionPlanner.ts`, `src/lib/audioEngine.ts`, `src/App.svelte`.
- **Зависимости:** PC 5, PC 6.
- **Риски:** ограничения `HTMLAudioElement` в WebView2 (задержка `play()`/`currentTime` seek при `incomingCueSec`, рассинхрон beatmatch). Требуется предварительный прогрев `elB` и fallback на мягкий `fade` при неготовности деки.
- **Критерии приёмки:** планировщик в Rust Core вычисляет стратегию, кривую громкости, bass-swap и cue; `audioEngine.ts` исполняет переход без клиппинга и корректно отменяет его при ручном skip/seek.
- **Тесты:** `cargo test -p flowly-core transition_planner` + ручное/автоматизированное тестирование переходов (short/spoken, vocal clash, beatmatch, manual cancel).

### Этап PC 8 — UI Polish: UNCUT 4-State, Atmosphere Transition & Performance Lab
- **Цель:** Перенести UX-улучшения во фронтенд Desktop без навязывания мобильных паттернов.
- **Файлы и модули:** `src/lib/censor.svelte.ts`, `src/lib/components/ProgressBarMD3.svelte`, `src/lib/components/ReactiveBackground.svelte`, новый `src/lib/components/PerformanceLabModal.svelte`, `src/lib/components/SettingsView.svelte`.
- **Зависимости:** PC 3, PC 7.
- **Риски:** перегрузка GPU в WebView2 при сложных анимациях перехода (нужен учёт `tray suspend` и настройки упрощённой графики).
- **Критерии приёмки:** отображается 4-state бейдж `UncutPlaybackStatus`, маркер cue/перехода на прогресс-баре и кроссфейд обложки/фона, доступна панель `Performance Lab` с диагностикой Rotor 2.0, AudioAnalysis, TransitionPlan, Smart Queue и Cache (и экспортом JSON без секретов).
- **Тесты:** `npm run check` (`svelte-check`), `npm run build`, визуальная проверка UI и экспорта диагностики.

---

## Готовность к следующему шагу

Этапы **PC 0 – PC 5.4.3** завершены и подтверждены пользовательской приёмкой (`v0.1.21`, Wave Regression Baseline: 104 трека, 103 уникальных, 102 исполнителя, 47 батчей, 201 feedback, 0 ошибок). Этап **PC 6 (Smart Mix & PlaybackTimeline)** реализован и ожидает ручной приёмки пользователя перед стартом **PC 7**.
