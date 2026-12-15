# Phase 12B — Flowly Transition Intelligence: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Архитектура

Реализован переносимый планировщик переходов в **Shared Rust Core** (`crates/flowly-core/src/transition_planner/`), работающий на iOS в **shadow mode** поверх уже рассчитанных результатов `AudioAnalysisV2`:

- **`models.rs`:** `TransitionStrategy`, `TransitionPlanRequest`, `TransitionPlan` (`schema_version = 1`, `planner_version = 1`), `AutoMixSettingsInput`, `ManualTransitionInput`, `KeyCompatibilityLevel`.
  - Явно разделены `out_start_source_sec` / `out_end_source_sec` / `in_start_source_sec` (source media time) и `out_start_render_sec` + `dsp_latency_compensation_sec` (резерв под компенсацию задержки DSP в Phase 12C).
- **`planner.rs`:** детерминированный расчёт без декодирования и сетевых запросов, с проверкой конечности всех чисел (`sanitize_finite`) и границ времени.
- **`mod.rs`:** `TransitionPlannerEngine` с LRU-кешем (до 200 планов) по `(from, to, analysis_ver, settings_fp, manual_fp, account_epoch, queue_generation)` и явной инвалидацией.
- **Исправление `sample_peak_db`:** в `AudioAnalysisV2` (`audio_analyzer/models.rs`) и `TrackAnalyzer.swift` поле `true_peak_db` переименовано в `sample_peak_db` с сохранением обратной совместимости кеша через `#[serde(alias = "true_peak_db")]`.

---

## 2. Стратегии и правила надёжности

| Стратегия | Условия выбора | Fallback / Ограничения |
| :--- | :--- | :--- |
| **`Manual`** | Задано ручное правило в `TransitionStore` | Высший приоритет поверх AutoMix |
| **`Gapless`** | AutoMix выключен или остаток `< 1.5 с` | Длительность `0.0 с`, без принудительного EQ |
| **`PhraseMix`** | Надёжные BPM/beat grid/tempo stability, фразы и совместимая тональность | Снижается до `SmoothFade`/`EnergyMatch` при низкой достоверности |
| **`BeatBlend`** | Надёжные BPM/beat grid (включая half/double BPM) в пределах `±max_tempo_shift_ratio` | Никогда не применяется при низкой достоверности BPM/сетки или нестабильном темпе |
| **`BassSwap`** | Высокоэнергичные треки или конфликт тональностей (сокращённый ранний бас-свап) | Не использует Camelot как единственный критерий |
| **`EnergyMatch`** | Большая разница темпа или ненадёжный BPM при сопоставимой энергии | `target_tempo_ratio = 1.0` |
| **`SmoothFade`** | Нестабильный темп, короткий трек (`< 12 с`) или fallback по умолчанию | Безопасное затухание без beatmatching |

- **Громкость и headroom:** линейные гейны по `integrated_lufs` и `target_lufs` (`-14 LUFS`) ограничиваются по `sample_peak_db`, чтобы суммарный уровень не уходил в клиппинг (`headroom_db >= 1.5 dB`).
- **Ограничение:** рассчитанный план не является гарантией точного исполнения текущим legacy-исполнителем (shadow mode); точное исполнение с `AVAudioTime` и `TimePitch` перенесено в Phase 12C.

---

## 3. Shadow Mode и Performance Lab

- `PlayerStore.swift` вычисляет план в фоне (`.utility`) только по уже закешированным `AudioAnalysisV2` (без декодирования и докачки) и отменяет устаревшие задачи при смене трека, очереди или аккаунта (`signOut`).
- В `PerformanceLabView.swift` и JSON-отчёте (`PerformanceCoordinator.swift`) добавлена секция **`Transition Intelligence (Shadow 12B)`**: стратегия, BPM и `target_tempo_ratio`, тональная совместимость/Camelot, `out/in` точки в source time, длительность (секунды/такты), `confidence`, причина fallback и время расчёта (`µs`).

---

## 4. Результаты проверок

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **60/60 пройдены** (`0 failed`), включая **13 новых детерминированных тестов** `transition_planner`:
  - совместимые BPM и тональности (`PhraseMix`/`BeatBlend`)
  - half/double tempo (`170` vs `86 BPM`)
  - большая разница темпа (без принудительного beatmatch)
  - нестабильный темп (`tempo_stability < 0.65` → `SmoothFade`)
  - низкая достоверность анализа и отсутствие beat grid
  - короткие треки и недостаточное оставшееся время (`Gapless`/`SmoothFade`)
  - несовместимые тональности (`1A` vs `7A` → `BassSwap`)
  - корректность координат/границ и приоритет ручного перехода (`Manual`)
  - инвалидация устаревшего плана при смене аккаунта/очереди и защита от `NaN`/`Inf`.
- **Сборка и установка (`./scripts/dev-ios.sh -j 2`):** `FlowlyCore.xcframework` (`aarch64-apple-ios`) + `Flowly.app` собраны (`BUILD SUCCEEDED`, 32s), установлены и запущены на `iPhone 812`.
- *Примечание:* примеры реальных планов с физического устройства будут получены в ходе ручного тестирования в `Performance Lab` после проигрывания пары треков с завершённым анализом `AudioAnalysisV2`.
