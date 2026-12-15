# Phase 12C.2 — Intelligent Musical Transitions & Stability: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Подтверждённые первопричины и исправления

1. **FullPlayer Bottom Bleed-Through & Artwork Edge Artifact (`ContentView.swift`, `FullPlayerView.swift`):**
   - **Причина просвечивания:** `nativeTabRoot` / `legacyTabRoot` продолжали рендериться в `ZStack` под `FullPlayerView` (в iOS 26 UIKit `tabViewBottomAccessory` Liquid Glass просвечивал через нижнюю кромку). Исправлено через отслеживание `fullPlayerDismissProgress`: в покое (`<= 0.001`) нижележащий root скрыт (`.opacity(0)` + `.allowsHitTesting(false)`), а при начале свайпа вниз плавно появляется без чёрных заглушек.
   - **Причина артефакта у верхней границы обложки:** в `artworkCard` удалён скрытый `.opacity(0.0)` `previousArtwork`, контейнер переведён на `Color.clear.aspectRatio(1, contentMode: .fit).overlay { ... }`, а `.shadow(...)` перенесена внутрь до 440×440 кругового `RadialGradient` ореола.
2. **AutoMix Readiness Pipeline (`PlayerStore.swift`, `AudioEngineManager.swift`):**
   - **Причина `167.6 -> unknown` и задержки `5892 мс`:**
     1) В `preloadNextTrack()` для уже закешированных на диске треков (`existingPath != nil`) срабатывал ранний `continue`, из-за чего `TrackAnalyzer` не запускался заранее. Теперь для `offset == 0` проверяется `TrackAnalyzer.shared.cached(id)`, при отсутствии анализа запускается фоновый анализ, а по завершении пересчитывается `TransitionPlan` и `transitionPrepLeadSec`.
     2) `prepareAndScheduleAutoMixV2()` вызывал `resolveTrackForTransition`, который синхронно ждал полный `TrackAnalyzer` (до 5.8 с), срывая дедлайн. Теперь `AutoMixPrep` берёт путь из `offline` / `resolvedPathCache` / `activePreloadTasks` и использует готовый кеш `AudioAnalysisV2` (`analyzeSynchronously: false`).
   - Введены явные флаги готовности `AutoMixReadinessSnapshot` (`audioReady`, `deckReady`, `analysisReady`, `transitionPlanReady`, `mixReady`).
   - `prepareInactiveDeck(url:)` перенесён в фоновый `Task.detached(priority: .utility)` для снижения задержек `MainActor`.
3. **Intelligent Musical Transition Planner (`crates/flowly-core/src/transition_planner/`):**
   - Добавлена оценка нескольких кандидатов выхода (`select_musical_exit_end`) и входа (`select_musical_entry_start`) по фразам, `energy_curve`, `head_vocal`/`tail_vocal` proxy и `downbeats_sec`: ранний выход за 10–30 с до конца при затянутом тихом аутро и ненулевой вход после тихого интро, с защитой высокоэнергетических припевов (`energy >= 0.72`) и вокальных вступлений.
   - Выбор длительности `4 / 8 / 16` тактов при надёжной ритмической сетке и добавление полей `skipped_outro_sec`, `skipped_intro_sec` в `TransitionPlan`.
4. **Musical Execution & Transition History (`AudioEngineManager.swift`, `PerformanceCoordinator.swift`, `PerformanceLabView.swift`):**
   - Для `PhraseMix` добавлен плавный high-pass вход (`260 Hz → 40 Hz` на первых 40% перекрытия) поверх `CenterBassSwap` и `TimePitch`; `BeatBlend`, `BassSwap`, `EnergyMatch`, `SmoothFade`, `Gapless` и `Manual` исполняются с индивидуальными кривыми.
   - Исправлено смешивание данных разных переходов (`actualStartSourceSec = 332.28` при `Cancelled`): каждый переход получает уникальный `transitionId: UUID`, при старте сбрасываются все поля предыдущего перехода, а по завершении/отмене/fallback записывается неизменяемый `TransitionHistoryEntry` (до 20 записей) + распределение стратегий (`strategyDistribution`).
5. **Future AI DJ Architecture (`docs/plans/FLOWLY_AI_DJ_PLAN.md`):**
   - Описаны режимы `Smart Mix`, `AI Mix Lite (2 stems)` и `AI DJ (4 stems)`, локальный Core ML + контракты Rust Core, кеш, fallback и план физического бенчмарка на `iPhone 12` (без загрузки моделей и без ML runtime).

---

## 2. Результаты тестов и сборки

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **`66/66` пройдены** (`1.39s`), включая 3 новых теста:
  - `early_musical_exit_and_nonzero_entry_skip_quiet_outer_phrases`
  - `protects_high_energy_chorus_and_vocal_intro`
  - `replan_after_analysis_ready_upgrades_from_smooth_fade`
- **`FlowlyCore.xcframework` (`aarch64-apple-ios`, `-j 2`):** пересобран за **33 с**.
- **`./scripts/dev-ios.sh -j 2`:** Xcode **`BUILD SUCCEEDED` за 30 с**, установка на `iPhone 812` **10 с**, запуск **1 с** (итого **42 с**).

---

## 3. Ограничения

- Качество музыкального сведения (`Phrase Mix` / `Beat Blend` / `Bass Swap`), работа `Manual` переходов из `TransitionEditorView` и отсутствие визуальных артефактов на `FullPlayerView` требуют подтверждения на физическом `iPhone 812`.
- `tail_vocal` / `head_vocal` являются частотными proxy (300–3400 Гц), а не полноценным распознаванием вокала (stem separation вынесено в будущий `FLOWLY_AI_DJ_PLAN.md`).
