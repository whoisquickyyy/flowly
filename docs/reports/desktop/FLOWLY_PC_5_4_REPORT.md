# Phase PC 5.4 — Seamless Wave Continuation

## 1. Диагностика проблемы

- **Симптом**: при исчерпании очереди Моей волны нажатие `Next` переводило плеер в паузу (`is_playing = false`), тогда как в интерфейсе ещё могли отображаться треки.
- **Причины**:
  1. Отсутствовала сериализация (single-flight) в `refill_wave_if_needed`: фоновый `top_up_wave()` и `next_track()` могли одновременно отправлять параллельные `/rotor/session/{sid}/tracks`, что приводило к дублям или отброшенным ответам и возврату `Ok(false)`.
  2. На границе конца очереди (`curr_idx + 1 >= queue.len()`) при коротких батчах Яндекса (1–2 трека) и жёстком `exclude_ids` из `play_history` `refill_wave_if_needed` не делал повторную попытку с ослаблением `play_history`, из-за чего `next_track` останавливал воспроизведение.
  3. В `dislike_track` дизлайк последнего трека Волны сразу ставил паузу без вызова `refill_wave_if_needed`.
  4. На старте короткой Волны (`queue.length <= 5`) фронтенд не запускал упреждающий `topUpWave`, а при `is_playing === false` после `nextTrack` не запрашивал продолжение.
  5. В [DetailsView.svelte](file:///c:/Projects/music-zcode/src/lib/components/DetailsView.svelte) вычисление `upNext` использовало циклическую склейку `[...allowed.slice(idx + 1), ...allowed.slice(0, idx)]` даже в режиме Волны (`waveActive`) и при `repeat !== 'all'`, из-за чего в правой панели «Далее в волне» отображались уже прослушанные треки из начала очереди.

## 2. Реализованные исправления

- **[src/lib/components/DetailsView.svelte](file:///c:/Projects/music-zcode/src/lib/components/DetailsView.svelte)**: для `waveActive || repeat !== 'all'` список `upNext` возвращает строго реальные предстоящие треки `allowed.slice(idx + 1, idx + 16)` без циклического возврата к началу.

- **[src-tauri/src/player.rs](file:///c:/Projects/music-zcode/src-tauri/src/player.rs)**: добавлен `wave_refill_lock: tokio::sync::Mutex<()>` в `AppState`.
- **[src-tauri/src/commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs)**:
  - `refill_wave_if_needed` сериализован через `wave_refill_lock` (дедупликация параллельных запросов батчей).
  - При `at_boundary` (`curr_idx + 1 >= queue.len()`) и пустом/ошибочном первом ответе выполняется 1 повторная попытка продолжения Rotor (ослабляется только `play_history`, при этом `disliked_ids` и текущая очередь сохраняются, без fallback на медиатеку и без зацикливания).
  - `dislike_track` при дизлайке последнего трека Волны вызывает `refill_wave_if_needed` и продолжает воспроизведение с полученного трека.
- **[src/App.svelte](file:///c:/Projects/music-zcode/src/App.svelte)**:
  - В `handleStartWave` при стартовой очереди `<= 5` треков сразу запускается фоновый `topUpWave()`.
  - В `handleNext` упреждающий `topUpWave()` запускается при `remaining <= 4`.
  - Если `nextTrack` вернул `is_playing === false` в Волне, фронтенд однократно запрашивает `topUpWave()` и при появлении новых треков продолжает воспроизведение.
  - Ранний preload следующего трека на неактивную деку и `isManualSkipHandoff` (не глушить текущий трек до готовности нового) сохранены.

## 3. Верификация

- `cargo test --manifest-path src-tauri/Cargo.toml`: **19 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная сборка.
- Зацикливание старой очереди, fallback на медиатеку, AutoMix и EQ не затронуты; к PC 6 не переходим.
