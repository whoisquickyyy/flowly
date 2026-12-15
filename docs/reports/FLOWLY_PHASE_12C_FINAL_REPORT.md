# Phase 12C — Flowly AutoMix 2.0: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Исполнение переходов AutoMix 2.0

Подключён `TransitionPlan` из Rust Core к двухдековому `AVAudioEngine` в `AudioEngineManager.swift` и `PlayerStore.swift`:

- **Жизненный цикл (`AutoMixTransitionState`):** `Idle` → `Preparing` → `Ready` → `Scheduled` → `Mixing` → `Completed` (плюс `Cancelled` и `Fallback`).
- **Аппаратное планирование (`AVAudioTime`):**
  - Входящая дека предпланируется через `incomingNode.scheduleSegment(..., at: AVAudioTime(hostTime: targetHostTime))` с компенсацией задержки `AVAudioUnitTimePitch.latency`.
  - В момент фактического старта измеряется `actualStartSourceSec` и `beatAlignmentErrorMs` (`(actualStartSourceSec - plannedStartSourceSec) * 1000`).
- **Beatmatching & Pitch Lock:**
  - `AVAudioUnitTimePitch.rate` (`preservePitch == true`) изменяет темп входящей деки без сдвига высоты тона и плавно возвращается к `1.0` по S-кривой во второй половине перехода.
  - `AVAudioUnitVarispeed` остаётся за пользовательской настройкой скорости `basePlaybackRate`.
  - В режимах `Eco` / `Thermal` / `Low Power Mode` тяжёлый `TimePitch`-beatmatching автоматически упрощается до чистого `Smooth Fade` без снижения качества аудио.
- **Стратегии и DSP:**
  - Реализовано исполнение `Beat Blend`, `Phrase Mix`, `Bass Swap`, `Energy Match`, `Smooth Fade`, `Gapless` и `Manual`.
  - Настроен `limiter` (`kAudioUnitSubType_DynamicsProcessor`: `Threshold = -2.0 dB`, `HeadRoom = 1.5 dB`, `Attack = 2 ms`, `Release = 80 ms`) + гейны `outgoingGainLinear` / `incomingGainLinear`.
  - Сохранена совместимость с `TransitionStore` и `TransitionEditorView` (приоритет `Manual`), а также переключатель rollback к legacy-исполнению в `Performance Lab`.

---

## 2. Безопасность и жизненный цикл

- `seek`, `stopForTrackSwitch`, пауза во время `Scheduled`, смена трека, `AVAudioSession.interruptionNotification`, `.oldDeviceUnavailable` (Bluetooth/наушники), `AVAudioEngineConfigurationChange` и `signOut` вызывают `cancelScheduledTransition(...)`, останавливая и заглушая неактивную деку.
- При ошибке загрузки входящего трека или нехватке времени до конца трека выполняется безопасный `Fallback` без прерывания воспроизведения.
- При старте сведения синхронно обновляются `currentTrack`, `NowPlayingService`, обложка, `Lyrics V2`, счётчик минут прослушивания и `waveTrackStarted` (без дублирования feedback).

---

## 3. Результаты проверок

- **Rust Unit & Offline Render Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **63/63 пройдены** (`0 failed`), включая **3 новых теста offline audio render** (`crates/flowly-core/src/transition_planner/offline_render.rs`):
  - `offline_render_compatible_bpm_no_clipping_or_clicks`: `0` клиппированных сэмплов, пик `<= -0.4 dBFS`, скачок огибающей `< 0.15`.
  - `offline_render_half_double_and_volume_curves`: half/double `170` vs `86 BPM` + проверка тождества equal-power (`cos² + sin² == 1.0`).
  - `offline_render_manual_and_gapless_handoff`: `Gapless` с `0` перекрытия и `0` клиппинга.
- **Сборка и установка (`./scripts/dev-ios.sh -j 2`):** Swift-only сборка (`BUILD SUCCEEDED`, 28s), установка и запуск на `iPhone 812`.

---

## 4. Ограничения

- Автоматический offline-рендер проверяет математику кривых, бас-свапа, темпового ресемплинга и лимитера в Rust; точная задержка `AVAudioUnitTimePitch` и `beatAlignmentErrorMs` на реальных Bluetooth/динамике измеряются на физическом устройстве в `Performance Lab` → `AutoMix 2.0 Execution`.
- Редизайн `TransitionEditorView` с отображением `beatGridSec` остаётся в Phase 12D.

---

## 5. Критерии физической проверки на iPhone 812

1. Включить AutoMix и проиграть пару совместимых треков → в **Performance Lab → AutoMix 2.0 Execution** статус проходит `Scheduled → Mixing → Completed`, `Alignment Error` и `Tempo Ratio` фиксируются без щелчков и клиппинга.
2. Проверить seek, паузу и быстрый скип за 3–5 с до конца трека → запланированный переход отменяется (`Cancelled`), две деки никогда не играют одновременно.
3. Проверить сохранённый кастомный переход из `TransitionEditorView` → срабатывает стратегия `Manual` с заданными точками и кривыми.
4. Проверить отключение Bluetooth-наушников и фоновое воспроизведение → корректная пауза/продолжение без orphan deck.
