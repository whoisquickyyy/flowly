# Phase 12C.2.1 — Smart Queue & Mix Compatibility Engine: Финальный отчёт

**Дата:** 2026-12-15  
**Ветка:** `ios-dev` (`main` не затронута)  
**Устройство:** `iPhone 812` (iPhone 12, A14, 4 GB RAM, iOS 27)  

---

## 1. Реализация

1. **Mix Compatibility Engine (`crates/flowly-core/src/smart_queue/compatibility.rs`):**
   - Платформенно-независимая оценка совместимости пары треков (`0..100`) + `confidence` (`0..1`) по 5 конфигурируемым компонентам:
     - Tempo & Beat Grid (`35%`, включая half/double-time BPM и стабильность)
     - Harmonic Compatibility (`25%`, Camelot Wheel)
     - Energy Compatibility (`20%`, плавное развитие энергии)
     - Entry / Exit Compatibility (`15%`, точки входа/выхода и фразы)
     - Structure & Vocal Proxy (`5%`)
   - Отсутствующие данные оцениваются нейтральным приором (не `0`) с пониженным `confidence`, а `predicted_strategy` согласуется с реальным `TransitionPlan`.
2. **Smart Queue Engine (`crates/flowly-core/src/smart_queue/queue_engine.rs`):**
   - Ограниченное окно кандидатов (`4–16`, `12` в `Normal`, `4` в `Eco`/`Thermal`/`LPM`) с bounded lookahead (2 перехода) только по уже закешированным `AudioAnalysisV2` (без скачивания/декодирования FLAC ради оценки).
   - Анти-голодание (`deferred_count >= 4`), разнообразие артистов, сохранение ручного `Play Next` (`is_manual_pinned`), защита контекстов альбомов и Rotor/Моей волны (`is_protected_context`), сохранение 100% треков без дубликатов и потерь.
3. **Интеграция iOS (`PlayerStore.swift`, `SettingsView.swift`, `FullPlayerView.swift`):**
   - Настройка **«Порядок очереди AutoMix»** («Оригинальный порядок» по умолчанию / «Smart Mix») в `SettingsView` + быстрый переключатель `Smart Mix` в `TaurusQueueSheet` без перегрузки `FullPlayerView`.
   - Работает только с локальной очередью, уважает `moveQueue`, `removeFromQueue`, `playNextInQueue`, `queueGeneration` и отменяет устаревшие задачи при `signOut` или активном запланированном переходе.
4. **Performance Lab & Future AI DJ:**
   - Секция **`Smart Queue (12C.2.1)`** и поля в JSON-экспорте (состояние, `total/analyzed` кандидатов, позиция, score выбранной vs оригинальной пары, tempo/key/energy, `predicted/executed`, latency `µs`, reason/fallback).
   - В [FLOWLY_AI_DJ_PLAN.md](../plans/FLOWLY_AI_DJ_PLAN.md) зарезервированы точки расширения под `stem_available` и `vocal_activity_confidence`.

---

## 2. Результаты тестов и сборки

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **`77/77` пройдены** (`1.42s`), включая **11 новых детерминированных тестов** `smart_queue`:
  - совместимый BPM, half/double-time, Camelot harmonic compatibility, energy progression;
  - отсутствие анализа, низкий confidence, ограниченное окно и целостность очереди (0 потерь/дубликатов);
  - защита от starvation, приоритет ручного `Play Next`, изоляция Rotor/Album и детерминизм с `queue_generation`.
- **`FlowlyCore.xcframework` (`aarch64-apple-ios`, `-j 2`):** пересобран за **33 с**.
- **`./scripts/dev-ios.sh -j 2`:** Xcode **`BUILD SUCCEEDED` за 34 с**, установка на `iPhone 812` **9 с**, запуск **1 с** (итого **47 с**).

---

## 3. Ограничения и оставшиеся вопросы

- Доля реально исполненных `PhraseMix` / `BeatBlend` / `BassSwap` при включённом `Smart Mix` на реальной медиатеке и отсутствие регрессий при длительном прослушивании требуют проверки на `iPhone 812`.
- Высокий `compatibilityScore` отражает расчётную совместимость по анализу и не гарантирует субъективного качества сведения без прослушивания.
