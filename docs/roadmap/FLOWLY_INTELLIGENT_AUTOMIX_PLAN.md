# Flowly Intelligent AutoMix — Roadmap & Architecture Plan

> Статус: **Утверждённое направление развития** (только документация).
> Связанные документы:
> - [FLOWLY_DESKTOP_MIGRATION_PLAN.md](file:///c:/Projects/music-zcode/docs/roadmap/FLOWLY_DESKTOP_MIGRATION_PLAN.md) — все остальные этапы существующего roadmap сохраняются без изменений.
> - [FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md](file:///c:/Projects/music-zcode/docs/roadmap/FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md) — архитектура будущего нативного Dual Deck движка (CPAL + Symphonia + `signalsmith-stretch`) с опорой на референсы `SoundCloud-Core` / `SoundCloud-Desktop`.
> Текущий приоритет перед началом новых этапов: **завершение и приёмка PC 7.3**.

---

## 1. Референсы и продуктовое направление

- **Apple Music** — бесшовное автоматическое DJ-микширование с учётом музыкальной структуры, фраз и тональности.
- **Spotify** — удобный ручной редактор переходов (ручные точки входа/выхода, длительность, кривые, пользовательские пресеты с приоритетом над авто-планом).
- **Legacy Flowly** — сохранение фирменных звуковых эффектов и характера звучания (`Muffle`, `Rise`, `Vinyl Brake`, `Tape Whoosh`, `Clean Whip`, `Echo Tail`, `Filter Cut`, кривые `sin/cos^1.15`, `Bass Swap`, S-curve tempo recovery, per-deck loudness & master limiter).
- **Native Instruments Traktor** — профессиональные DJ-техники (`Echo Out`, `Filter Sweep`, `Reverb Tail`, `Phrase Cut`, `Beat Loop`, `Loop Roll`, `Flanger`, `Beat Repeat`) как управляемые музыкальные инструменты.

---

## 2. Граница ответственности: Shared Core vs Platform Engines

- **Общий Rust Core (`crates/flowly-core`):**
  - Анализ аудио (`AudioAnalysisV2`, `MusicIndex`): BPM, confidence, tempo stability, beat grid, downbeats, Camelot key, энергия, фразы, вокальные участки, EBU R128 loudness.
  - Планирование (`TransitionPlan` + будущий `TransitionFxPlan`): выбор музыкальной стратегии, cue points (`out_start`, `in_start`), параметров DSP, эффектов, автоматизации и timeline.
- **Платформенные аудиодвижки (Desktop Web Audio → будущий Native Dual Deck Engine, iOS `AVAudioEngine`, Android):**
  - Точное исполнение `TransitionPlan` / `TransitionFxPlan` по аудиочасам платформы (`AudioContext.currentTime` на Desktop сейчас, sample-accurate `AudioClock` в Native Audio Engine, `AVAudioTime` на iOS), отмена устаревшей автоматизации при seek/skip/pause и защита от клиппинга.
  - В будущем Native Audio Engine (см. [FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md](file:///c:/Projects/music-zcode/docs/roadmap/FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md)) DSP-автоматизация (`Bass Swap`, `Filter Sweep`, `Echo Out`, `Reverb Tail`, `Beat Loop`, `signalsmith-stretch` tempo recovery) исполняется прямо в сэмпловом микшере Dual Deck без зависимости от `setTimeout`/`timeupdate` и WebView2.

---

## 3. Музыкальные техники и жёсткие ограничения

### Обязательные техники
- **Phrase mixing** — вход/выход по границам музыкальных фраз и downbeats.
- **Harmonic mixing** — учёт Camelot Wheel (`HarmonicMatch`, `EnergyBoost`, `Compatible`, `Clash` → отказ от длинного гармонического наложения).
- **Bass Swap** — разделение и перекрёстная передача низких частот без гула.
- **Vocal-safe mixing** — защита вокальных участков от одновременного наложения вокала.
- **Half / Double-time** — корректное сопоставление кратных темпов (например, 75 ↔ 150 BPM).
- **Tempo recovery** — плавное возвращение `playbackRate` к `1.0` после завершения перехода с сохранением тональности (`preservesPitch`).
- **Безопасные fallback** — честный `SmoothFade` или `Gapless` при недостатке данных анализа или низкой уверенности.

### Инварианты качества
- **Не форсировать эффекты и beatmatching** для несовместимых треков или при низкой уверенности анализа.
- **Не выдумывать музыкальные данные** (BPM, тональность, beat grid) при отсутствии `AudioAnalysisV2`.
- **Не ухудшать производительность**, CPU/RAM и отзывчивость UI (использование кэша `AudioAnalysisV2`, single-worker декодирование, отсутствие блокировок аудиодвижка).

---

## 4. Последовательность этапов

### PC 7.3 — Analysis Readiness & Reactive Loop Fix *(текущий этап, завершить первым)*
- Стабилизация анализа трека B до старта перехода (`Current > Next > Background`, событие `analysis-v2-ready`, перепланирование без голодания очереди).
- Отсутствие реактивных циклов диагностики и счётчики вызовов/replan/dedup + история последних 20 переходов.
- Подтверждение реального выполнения `BeatBlend`, `PhraseMix`, `BassSwap`, `EnergyMatch` на совместимых парах.

### PC 7.5 — Общий Transition FX Engine (после приёмки PC 6.6)
- Вынесение описательной модели эффектов (`TransitionFxPlan`) в `flowly-core` без привязки к Web Audio / Apple / CPAL API.
- Совместимое отображение всех Legacy-эффектов (`Muffle`, `Rise`, `Vinyl Brake`, `Tape Whoosh`, `Clean Whip`, `Echo Tail`, `Filter Cut`), единый lifecycle автоматизации (generation guards, отмена при seek/skip) и контрактные тесты.
- **WebAudio** сохраняется как рабочий альтернативный движок до полной приёмки Native Audio Engine.

### PC 7.5.1–7.5.5 — Native Audio Engine (Dual Deck, Portable DSP, A/B, Tray 2.0)
- **PC 7.5.1 — Native Audio Prototype:** CPAL output, Symphonia, выбор устройства и stall recovery без WebAudio.
- **PC 7.5.2 — Streaming Dual Deck + AudioClock:** потоковые Deck A / Deck B поверх `AudioCacheV2`, sample-accurate `AudioClock` и unity-bypass `signalsmith-stretch`.
- **PC 7.5.3 — Legacy DSP Migration:** перенос portable DSP (отделённого от платформенного вывода для будущего iOS/Android) в Native Dual Deck с жёсткими realtime-инвариантами (без аллокаций, mutex, I/O и IPC в callback).
- **PC 7.5.4 — Native vs WebAudio A/B:** сравнительное A/B-прослушивание обоих движков на одинаковых парах треков.
- **PC 7.5.5 — Tray Mode 2.0 + Spectrum Pipeline:** спектр только при активной подписке, выгрузка WebView2 в трее и реальные бенчмарки CPU/RAM (до бенчмарков цели считаются предварительными).

### PC 7.6 — Echo Out, Filter Sweep, Reverb Tail, Phrase Cut (на Native DSP)
- Реализация планирования (в Core) и sample-accurate DSP-исполнения (в Native DSP и WebAudio-фолбэке) для `Echo Out`, `Filter Sweep`, `Reverb Tail` и `Phrase Cut` с привязкой к beat grid и фразам.

### PC 7.7 — AutoMix Experience & Musicality (Выполнено в `desktop-native-audio`)
- **7.7A (Visual Transition Synchronization):** Единый transition lifecycle с `transition_progress` (`0.0..=1.0`) и `transition_duration_sec` из Rust `AudioClock`, 60fps UI-интерполяция без покадровых IPC, кроссфейд обложек, интерполяция палитры фона, смена названия/артиста в середине перехода, синхронизация прогресс-бара, обработка pause/seek/cancel/skip.
- **7.7B (Musical Loop Engine):** Phrase- и vocal-aware выбор лупов, `loop_confidence` scoring и fallback при высоком вокале, адаптивная длина `4/8/16` beats, 12-секундный `DeckBeatLoop` с 15ms equal-power wrap и ограниченным числом повторов (`2–3`), zero-crossing привязка границ в `offline_render.rs`, beat-aligned `BassSwap`.
- **7.7C (Hybrid Pre-render Reliability):** Восстановление `scheduleHybridPlanForPair` после `nativeAudioSeek` при сохранении `readyPrerenderForPair` до точки микса.
- **7.7D (Audio Quality Lab):** `inspect_transition_quality_lab` (Force Recipe, Preview/Replay/Export WAV, Loop diagnostics, Peak/RMS/LUFS/clipping, SVG waveform/gain/beatgrid) и 10 тестовых WAV-рендеров разных жанров/BPM/вокала.

### PC 7.8 — Интеллектуальное комбинирование техник и DSP Automation (на Native DSP)
- Комбинирование техник (например, `Phrase Cut` + `Echo Out`, `Bass Swap` + `Filter Sweep`) по музыкальному контексту, энергии и вокалу, с точной кривой автоматизации и защитой от перегрузки.

### PC 7.9 — Реальное A/B-прослушивание и настройка качества
- Инструменты A/B-прослушивания и сравнения Legacy vs Intelligent AutoMix на одинаковых парах треков, тонкая калибровка порогов, кривых и пользовательских предпочтений.

### Cross-Platform Core Sync (iOS & Android)
- Обратная синхронизация накопленных улучшений `flowly-core` (`Rotor 2.0` / `/plays`, `PlaybackTimeline`, `TransitionPlan`, `TransitionFxPlan`) в ветку `ios-dev` и подготовка базы для Android.

### PC 8 — AutoMix Live, Transition Motion 2.0, UNCUT, Performance Lab
- UI-улучшения из [FLOWLY_DESKTOP_MIGRATION_PLAN.md](file:///c:/Projects/music-zcode/docs/roadmap/FLOWLY_DESKTOP_MIGRATION_PLAN.md): `AutoMix Live` (визуализация активного перехода), `Transition Motion 2.0` (маркеры cue и атмосфера перехода), `UNCUT 4-State`, `Performance Lab`.

### PC 9 — Playlist Mix и Mix Studio 2.0
- Сквозное микширование плейлистов, расширенный ручной редактор переходов (в духе Spotify) и сохранение пользовательских микс-профилей поверх `TransitionPlan` / `TransitionFxPlan`.
