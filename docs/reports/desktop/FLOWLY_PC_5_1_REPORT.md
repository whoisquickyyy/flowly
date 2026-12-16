# Phase PC 5.1 — AutoMix DSP Underwater Artifact Diagnostics & Fix

## 1. Симптом

При переходах AutoMix примерно на 0.5–1.0 секунду появлялся глухой звук («погружение под воду»), затем нормальное звучание возвращалось, и только после этого начинался сам переход.

## 2. Подтверждённые первопричины

### Первопричина 1 (основная): устаревшая частота `BiquadFilterNode` + окно `delaySec > 0` в `crossfadeTo()`
- В Web Audio API переключение `filter.type = 'allpass'` (в `crossfadeTo`, `restoreDeck`, `holdManualSkipIncoming`) не сбрасывает `filter.frequency.value` и `filter.Q.value`. После предыдущего перехода (`muffle` с `250 Hz`, `bass-swap`/`bass-cut` с `120 Hz`, `filter-cut` с `140 Hz`, `rise` с `350 Hz`) частота среза оставалась на `120–350 Hz`.
- При следующем `crossfadeTo()` с beat-snap задержкой (`delaySec > 0`, `start = now + delaySec`, до ~1 секунды):
  1. `outFilter.type = 'lowpass'` включался мгновенно в `now`.
  2. `outFilter.frequency.setValueAtTime(18000, start)` планировался только в будущем в `start`.
  3. На весь интервал `[now, now + delaySec]` уходящая дека проходила через `lowpass` с **устаревшей частотой `120–350 Hz`** (глухой «подводный» звук).
  4. В момент `t = start` `setValueAtTime(18000, start)` резко возвращал частоту к `18000 Hz` (возвращалось нормальное звучание), после чего начинался сам переход.
- В пресете `rise` дополнительно `inFilter.frequency.setValueAtTime(350, now)` и `outFilter.frequency.setValueAtTime(60, now)` были привязаны к `now` вместо `start`, а `outGain` при `delaySec > 0` не имел якоря `setValueAtTime(1, now)`.
- В `handoffManualSkip()` при `outFilter.type === 'allpass'` чтение `outFilter.frequency.value` также могло подхватить устаревшие `120–350 Hz` и зажать старт среза в `400 Hz`.

### Первопричина 2 (регрессия PC 5 / ручной скип): преждевременный `prepareManualSkipDuck()` до готовности входящей деки
- В `handleNext(true)` (`inactiveReady`) и `handlePrev()` (безусловно) в [App.svelte](file:///c:/Projects/music-zcode/src/App.svelte) вызывался `audioEngine.prepareManualSkipDuck(activeDeck, ...)` **до** ответа `api.nextTrack`/`api.prevTrack` и **до** реального старта входящей деки.
- Если неактивная дека содержала старый preload или буферизовала новый трек, уходящая дека уходила в `lowpass 2600 Hz` на ~0.5–1s до начала handoff.

### Первопричина 3: неполная отмена автоматизации (`cancelScheduledValues(now)`)
- `prepareManualSkipDuck`, `restoreDeck`, `holdManualSkipIncoming` и `handoffManualSkip` вызывали `cancelScheduledValues(now)` вместо `cancelAndHoldAtTime?.(now)` + `cancelScheduledValues(0)` и не очищали `filter.Q` и `filter.gain`.

## 3. Внесённые исправления

### [src/lib/audioEngine.ts](file:///c:/Projects/music-zcode/src/lib/audioEngine.ts)
- Добавлены хелперы `cancelDeckAutomation(gain, filter, now)` (`cancelAndHoldAtTime?.(now)` + `cancelScheduledValues(0)` по `gain`, `frequency`, `Q`, `gain`) и `resetFilterToAllpass(filter, now)` (`type = 'allpass'`, `Q = 0.707`, `frequency = 18000`, `gain = 0` в точке `now`).
- В `crossfadeTo()`:
  - Сброс фильтров на `18000 Hz` выполняется в `now` до планирования любых будущих событий в `start = now + delaySec`.
  - При `delaySec > 0` добавлены якоря `inGain.setValueAtTime(0, now)` и `outGain.setValueAtTime(1, now)`.
  - Для `muffle`, `bass-swap`, `bass-cut`, `rise` добавлены явные якоря частоты в `now` и в `start`, чтобы до `start` не возникал преждевременный `lowpass`.
- В `restoreDeck()`, `holdManualSkipIncoming()`, `handoffManualSkip()`, `prepareManualSkipDuck()` применены `cancelDeckAutomation` и `resetFilterToAllpass` (без чтения устаревшей `frequency.value` от `'allpass'`).
- Добавлена лёгкая диагностика переходов (`getTransitionDiagnostics()` / `window.__flowlyDspTransitions`): `transitionId`, `kind`, `targetDeck`, `preset`, `ctxTime`, `startTime`, `delaySec`, `durationSec`, `inFilterType`, `inFreqStart`, `outFilterType`, `outFreqStart`, `inGainStart`, `outGainStart`, `resetAt`.

### [src/App.svelte](file:///c:/Projects/music-zcode/src/App.svelte)
- Удалён преждевременный вызов `prepareManualSkipDuck` в `handleNext(true)` и `handlePrev()`.
- Ручной `handlePrev()` переведён на общий синхронизированный `isManualSkipHandoff` (пуск `handoffManualSkip` по событию `playing` входящей деки, откат через `restoreDeck` при отмене/ошибке).

## 4. Сохранённые параметры AutoMix
- Кривые громкости (`sin/cos^1.15`, `linear`, `s-curve`), мастер-лимитер, per-deck нормализация EBU R128, `preservesPitch`, S-curve tempo recovery, а также характер работы `muffle`, `rise`, `bass-swap`, `bass-cut` и пресетов ручного скипа сохранены без изменений.

## 5. Верификация

- `npm run check` (`svelte-check`): **0 errors** (24 предупреждения).
- `cargo build --manifest-path src-tauri/Cargo.toml`: успешно за **0.71s**.
- Десктопное окно `Flowly` (`aura-music.exe`) запущено с Vite dev-сервером (`http://localhost:1420`) на `WinSta0\Default` для ручной проверки звучания.
