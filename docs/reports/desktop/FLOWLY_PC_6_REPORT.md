# Phase PC 6 — Smart Mix & PlaybackTimeline

> Статус: **Реализовано и проверено автотестами**, ожидает ручной приёмки пользователя.
> Базовый checkpoint: `v0.1.21` (`c763f86`). Релизные артефакты не изменялись, версия не повышалась.

---

## 1. Архитектура

Rust (`PlayerState` + `PlaybackTimeline` в `AppState`) выступает единственным авторитетным источником порядка воспроизведения для всех не-волновых контекстов (любимые треки, плейлисты, альбомы, исполнители, поиск, локальная медиатека, SoundCloud):

- **`flowly-core/src/models.rs`**:
  - Добавлен `PlaybackOrderMode` (`Original`, `Shuffle`, `SmartMix`).
  - В `PlayerState` добавлено поле `order_mode` с обратной синхронизацией `shuffle: bool` (`order_mode != Original`).
- **`flowly-core/src/smart_queue/timeline.rs`**:
  - Переиспользованы `PlaybackTimeline`, `TimelineOrderMode`, `TimelineRepeatMode`, `apply_smart_queue_reorder`, `set_order_mode`, `previous`, `next`, `restore_for_account`.
  - Добавлены `jump_to_track_id`, `append_paginated_tracks` (через `merge_paginated_into_shuffled_tail`), `remove_track_id`.
- **`src-tauri/src/smart_timeline.rs` и `src-tauri/src/commands.rs`**:
  - `sync_player_from_timeline`: O(N) синхронизация `player.queue`, `shuffle_order`, `queue_entry_ids`, `current_queue_entry_id`, `queue_generation`, `queue_revision`.
  - Команды `set_playback_order_mode`, `append_queue_tracks`, `get_smart_queue_diagnostics`, а также интеграция в `play_track_inner`, `next_track`, `prev_track`, `toggle_shuffle`, `cycle_repeat`, `update_queue`, `dislike_track`.
- **`src-tauri/src/auth/mod.rs` и `src-tauri/src/player.rs`**:
  - Сохранение `order_mode` и `timeline_state` в `SecretStore` с проверкой `restore_for_account(&account_key)` и безопасной миграцией старых vault (`shuffle: Some(true)` → `Shuffle`).

---

## 2. Алгоритм Smart Mix и Music Index

- **Переиспользовано ядро `flowly_core::smart_queue::plan_smart_queue`** с окном до 16 кандидатов и `lookahead_depth = 3` (оценка 2–3 переходов вперёд).
- **Учитываемые признаки (только реальные данные из `AnalysisCoordinator` / Music Index)**:
  - BPM и half/double-time (`tempo_beat_grid`).
  - Тональность и Camelot Wheel (`harmonic`).
  - Энергия (`energy`), beat grid / фразы (`entry_exit`), вокал и структура (`structure_vocal`), `tempo_stability` и `analysis_confidence`.
  - Штрафы за недавних артистов и недавно проигранные треки, сохранение ручного `Play Next` (`is_manual_pinned`).
- **Честный fallback**: при отсутствии `AudioAnalysisV2` для текущего трека или кандидатов `plan_smart_queue` не генерирует выдуманных BPM/Camelot, сохраняет доступность всей коллекции и фиксирует `fallbackReason` в диагностике.
- **Смена режима без остановки воспроизведения**: `set_playback_order_mode` перестраивает только незафиксированный хвост `(current_index.max(committed_frontier) + 1)..`, не прерывая текущий трек.

---

## 3. UI и локализация (без редизайна)

- Кнопка режима воспроизведения в [App.svelte](file:///c:/Projects/music-zcode/src/App.svelte) и [DetailsView.svelte](file:///c:/Projects/music-zcode/src/lib/components/DetailsView.svelte) расширена до трёх режимов порядка (`Original` → `Repeat All` → `Repeat One` → `Shuffle` → `Smart Mix` → `Original`) с иконкой `Sparkles`, tooltip и двуязычными подписями RU/EN.
- Правая панель «Далее» отображает фактический порядок Rust без клиентской пересортировки.
- В настройках разработчика ([SettingsView.svelte](file:///c:/Projects/music-zcode/src/lib/components/SettingsView.svelte)) добавлена компактная диагностика Smart Mix (`orderMode`, `contextKey`, `queueRevision`, размер коллекции/очереди, покрытие Music Index %, число кандидатов, `planningTimeUs`, `predictedStrategy`, `selectionReason`, `bpmCompatScore / harmonicCompatScore`).

---

## 4. Защита существующих функций

- **Моя волна (Rotor 2.0)**: `PlaybackContext::is_wave()` полностью изолирован; `Shuffle` и `SmartMix` принудительно не вмешиваются в рекомендации и порядок Rotor, исправления PC 5.4.3 (`/plays`, `refill_wave_if_needed`, `dislike`, `WaveRecorder`) не затронуты.
- **Together**: порядок воспроизведения по-прежнему задаёт хост; гости не генерируют независимые очереди (`!(jamRoom.connected && !jamRoom.isHost)`).
- **AutoMix**: DSP-граф Web Audio, кривые громкости, Muffle/Rise, Bass Swap, лимитер и нормализация не изменялись (перенос в PC 7).

---

## 5. Измерения производительности (`benchmark_timeline_and_smart_queue_scaling`)

Замер планирования `PlaybackTimeline` + `plan_smart_queue` (окно 16, `lookahead_depth = 3`) без O(n²):

| Размер коллекции | Общее время (`total_us`) | Время `plan_smart_queue` (`plan_us`) |
|---:|---:|---:|
| 100 | 1816 µs | 1236 µs |
| 500 | 926 µs | 541 µs |
| 1000 | 1501 µs | 893 µs |
| 3168 | 2221 µs | 938 µs |
| 10000 | 2897 µs | 659 µs |

---

## 6. Автоматические тесты и сборка

- `cargo test --manifest-path crates/flowly-core/Cargo.toml`: **101 passed, 0 failed** (включая 25 тестов `smart_queue`).
- `cargo test --manifest-path src-tauri/Cargo.toml`: **26 passed, 0 failed, 1 ignored** (включая `long_running_wave_200_transitions_no_stall_or_rewind`, `benchmark_timeline_and_smart_queue_scaling`, `mode_switch_preserves_current_track_and_rebuilds_only_future_tail`, `partial_collection_append_does_not_overwrite_played_prefix`, `missing_analysis_uses_honest_fallback_without_dropping_tracks`).
- `npm run check` (`svelte-check`): **0 errors** (24 warnings).
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная dev-сборка.

### Ручная приёмка (выполняется пользователем)

- Переключение трёх режимов (`По порядку` / `Шафл` / `Smart Mix`) без прерывания текущего трека.
- Проверка в плейлисте/любимых треках, при `Next`/`Previous`/`Repeat`, при `Моя волна` и в `Together`.
