# Phase PC 7 — AutoMix Hybrid

> Статус: **Реализовано и проверено автотестами**, ожидает ручной приёмки пользователя.
> По умолчанию активен режим **Legacy** (до пользовательской приёмки). Версия приложения не повышалась.

---

## 1. Архитектура

- **Rust Core (`flowly-core::transition_planner`, `AudioAnalysisV2`, `MusicIndex`):**
  - Единый источник музыкального анализа и планирования переходов (`TransitionPlannerEngine::plan`). Второй независимый Rust-планировщик не создавался.
  - В [analysis_v2.rs](file:///c:/Projects/music-zcode/src-tauri/src/analysis_v2.rs) добавлен `AnalysisCoordinator::plan_hybrid` → `HybridTransitionPlanDto`.
  - В [commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs) и [lib.rs](file:///c:/Projects/music-zcode/src-tauri/src/lib.rs) зарегистрирована Tauri-команда `plan_hybrid_transition`.
- **Web Audio Engine ([hybridTransitionAdapter.ts](file:///c:/Projects/music-zcode/src/lib/hybridTransitionAdapter.ts), [App.svelte](file:///c:/Projects/music-zcode/src/App.svelte), [audioEngine.ts](file:///c:/Projects/music-zcode/src/lib/audioEngine.ts)):**
  - Адаптер `mapHybridPlanToExecution` отображает `TransitionPlan` (`BeatBlend`, `BassSwap`, `PhraseMix`, `EnergyMatch`, `SmoothFade`, `Gapless`) на существующие DSP-пресеты и кривые Web Audio (`muffle`, `bass-swap`, `rise`, `fade`, `equal-power`, `s-curve`, `beatmatchTransition`) без изменения DSP-графа, кривых громкости, нормализации, лимитера, EQ/AutoEQ и pitch preservation.
  - План `pendingHybridPlan` вычисляется асинхронно после preload следующего трека и сбрасывается при seek, ручном скипе, смене трека или смене режима. Ручные переходы (`handoffManualSkip`) сохраняют приоритет.
- **PlaybackTimeline & Rotor:** не изменялись.

---

## 2. Legacy vs Hybrid и A/B-сравнение

| Критерий | Legacy (по умолчанию) | Hybrid (Core TransitionPlan) |
|---|---|---|
| Источник анализа | `trackAnalyzer.ts` / `localStorage` | `AudioAnalysisV2` (`symphonia` + `ebur128` + `MusicIndex`) |
| Планировщик | `planAutoTransition` (TS) | `flowly_core::transition_planner` (Rust) |
| Стратегии | `muffle`, `rise`, `bass-swap`, `fade` | `BeatBlend`, `PhraseMix`, `BassSwap`, `EnergyMatch`, `SmoothFade`, `Gapless` |
| Half/Double-time & Beat Grid | Эвристика BPM | Реальный beat grid, downbeats, stability, confidence |
| Исполнение DSP | Web Audio `crossfadeTo` + `beatmatchTransition` | Тот же Web Audio DSP через `hybridTransitionAdapter.ts` |

### Способ A/B-сравнения

В настройках разработчика ([SettingsView.svelte](file:///c:/Projects/music-zcode/src/lib/components/SettingsView.svelte)):
1. Переключатель **AutoMix Planner: Legacy / Hybrid**.
2. Кнопка **«A/B тест»** запускает оба планировщика (`planAutoTransition` и `plan_hybrid_transition`) на одной и той же паре (текущий + следующий трек) и выводит рядом стратегию, длительность, cue, stretch и BPM.
3. Живая диагностика отображает: режим, стратегию, BPM/Camelot обоих треков, `confidence`, `planned/actual` старт, `timingErrorMs`, `entry/exit` точки, `tempoStretchRatio`, `fallbackReason`, готовность preload и счётчик `completed / cancelled`.

---

## 3. Ограничения и известные рамки

- По умолчанию активен **Legacy**, чтобы не менять привычное звучание до ручной приёмки.
- Если в `MusicIndex` отсутствует `AudioAnalysisV2` для пары треков, Hybrid честно откатывается к `SmoothFade` / Legacy без выдуманных BPM и тональностей.
- Измерение реального `timingErrorMs` на живых парах и субъективная оценка звучания выполняются на этапе ручной приёмки.

---

## 4. Результаты автоматических тестов

- `flowly-core`: **101 passed, 0 failed**.
- `src-tauri`: **29 passed, 0 failed, 1 ignored** (включая новый `hybrid_plan_handles_compatible_incompatible_half_double_and_missing_analysis`, регрессии PC 6 и `long_running_wave_200_transitions_no_stall_or_rewind`).
- `hybridTransitionAdapter.ts` (Node): `HYBRID_ADAPTER_TESTS_PASSED`.
- `npm run check` (`svelte-check`): **0 errors**.
