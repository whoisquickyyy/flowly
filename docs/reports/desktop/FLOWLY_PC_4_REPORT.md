# FLOWLY PC 4 REPORT — Lyrics Engine V2

> Ветка: `main`
> Дата: 2026-12-16

---

## 1. Диагностика аккаунта Flowly (Supabase) в dev-версии

- **`app_data_dir` (`%APPDATA%\com.flowly.music`), `app identifier` (`com.flowly.music`) и `aura_vault.json` не изменялись** — все токены Яндекс Музыки, настройки и история прослушивания полностью сохранены.
- Сессия собственного аккаунта Flowly (`Supabase`, `src/lib/supabase.ts`: `SESSION_KEY`, `PROFILE_KEY`) хранится в **WebView2 `localStorage`**, а не в `aura_vault.json`.
- В PC 3.1 для dev-сборки был намеренно изолирован профиль WebView2 (`%LOCALAPPDATA%\com.flowly.music\EBWebView-dev`), чтобы dev-версия не конфликтовала по lock-файлу с установленным клиентом (`EBWebView`). Поскольку `EBWebView-dev` является чистым профилем, его `localStorage` пуст — авторизация Flowly в нём отсутствует, тогда как исходный профиль `EBWebView` и все данные пользователя не затронуты.

---

## 2. Интеграция общего `LyricsEngine` V2 (`flowly-core`)

- **`src-tauri/src/lyrics.rs`**:
  - Переведён на `flowly_core::lyrics_v2::LyricsEngine` с подключением всех 7 провайдеров Core: `YandexLyricsProvider`, `LrclibProvider`, `KugouProvider`, `LrcRedProvider`, `BiniLyricsProvider`, `LyricsPlusProvider`, `BetterLyricsProvider::apple()`, `BetterLyricsProvider::qq()`.
  - Используются `CanonicalTrackIdentity`, `LyricsDocument`, `LyricsFetchOptions`, `LyricsResultState`, `LyricsSyncType`, `LyricsCacheStore` (`lyrics_v2_cache/`), `UserLyricsOffsetStore` и `LyricsFetchToken`.
  - Сохранена поддержка локальных `.lrc`-файлов и встроенных тегов аудиофайлов (`lofty::ItemKey::Lyrics`) через `try_load_local_lyrics`.
  - Адаптер `document_to_response` сохраняет совместимость контракта `LyricsResponse` и добавляет V2-поля (`syncType`, `state`, `confidence`, `providerOffsetMs`, `userOffsetMs`, `canonicalKey`), при этом **никогда** не подставляет пословные тайминги для `LineSynced`.
- **`src-tauri/src/player.rs` и `src-tauri/src/commands.rs`**:
  - В `AppState` добавлены `lyrics_token`, `lyrics_engine` и `active_lyrics_fetch` (generation + `LyricsFetchToken`).
  - `get_track_lyrics` отменяет предыдущий `LyricsFetchToken` при смене трека и отбрасывает устаревшие ответы по поколению запроса.
  - Добавлены команды `get_lyrics_offset` и `set_lyrics_offset` (зарегистрированы в `src-tauri/src/lib.rs`).
  - `lyrics_token` синхронизируется при `connect_yandex`, `poll_yandex_device_auth` и `disconnect_source`.

---

## 3. Фронтенд и синхронизация (`LyricsPanel.svelte`)

- **`src/lib/types.ts`, `src/lib/api.ts`, `src/lib/audioEngine.ts`**:
  - Добавлены типы `LyricsSyncType`, `LyricsResultState`, поля `endMs`, `isInstrumentalBreak`, `providerOffsetMs`, `userOffsetMs`, методы `getLyricsOffset`, `setLyricsOffset` и `audioEngine.getPlaybackSpeed()`.
- **`src/lib/components/LyricsPanel.svelte`**:
  - Убраны дублирующие запросы (`fetchWordSyncedLyrics` + повторный `getTrackLyrics`); используется единый вызов `api.getTrackLyrics(current, 'auto')`.
  - В `smoothMs` учитываются `providerOffsetMs + userOffsetMs` и текущая скорость воспроизведения (`audioEngine.getPlaybackSpeed()`).
  - Пословное заполнение (`calcWordFill`) применяется **только** при `lyrics.syncType === 'wordSynced'`; для `lineSynced` используется построчная подсветка без фейковых пословных таймингов.
  - Поддержано состояние `lyrics.state === 'instrumental'`; дизайн и стили не изменялись.

---

## 4. Результаты проверок

| Проверка | Команда | Результат |
|---|---|---|
| `flowly-core` `lyrics_v2` tests | `cargo test --manifest-path crates/flowly-core/Cargo.toml lyrics_v2` | **16 passed; 0 failed** |
| `src-tauri` unit tests | `cargo test --manifest-path src-tauri/Cargo.toml` | **12 passed; 0 failed** (включая `loads_sidecar_lrc_for_local_track` и `document_to_response_never_fakes_word_sync_for_line_synced`) |
| Frontend typecheck | `npm run check` (`svelte-check`) | **0 errors**, 24 pre-existing warnings |
| Свободное место на `C:` | `Get-PSDrive -Name C` | **43,84 ГБ** свободно |
| Инкрементальная dev-сборка и запуск | `cargo build` + `Vite` + `rudex_pc:desktop_windows` | Сборка успешна, окно `Flowly` физически отображается на `WinSta0\Default` |

---

Ожидаю подтверждения для старта **Phase PC 5 (AudioAnalysis V2 & Music Index)**.
