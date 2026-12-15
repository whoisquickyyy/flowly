# Flowly Lyrics Engine 2.0 — Final Verification Report (Phase 9B-5)

**Дата:** 2026-12-15  
**Целевая платформа:** iOS (`iPhone 812` / iPhone 12, `aarch64-apple-ios`)  
**Статус:** Интеграция и сборка завершены; требуется ручная интерактивная проверка сценариев на физическом устройстве по чек-листу ниже.

---

## 1. Подтверждение интеграции (Code & Binding Inspection)

| Проверка | Результат | Подтверждение |
| :--- | :---: | :--- |
| iOS использует V2 вместо legacy | Подтверждено | Единственный вызов получения текста в `ios/Flowly/Flowly/Flowly/` — `core.fetchLyricsV2(...)` в `PlayerStore.swift:802`. Legacy `fetchLyrics` в Swift-таргете не вызывается. |
| UniFFI-биндинги и модели | Подтверждено | `ios/Flowly/Flowly/Flowly/flowly_core.swift` содержит `fetchLyricsV2`, `getLyricsUserOffsetMs`, `setLyricsUserOffsetMs`, `FfiLyricsDocument`, `FfiLyricsLineV2`, `FfiLyricsWord`, `LyricsUpgradeListener` (checksum `23053`). |
| Подлинные word-таймкоды в SwiftUI | Подтверждено | `VitrineKaraokeTiming` (генератор фиктивных таймкодов) удалён. `RealWordSyncLineView` в `LyricsView.swift` активируется только при `doc.syncType == .wordSynced && !line.words.isEmpty`. |
| Отмена устаревших запросов и race conditions | Подтверждено | `PlayerStore.loadLyricsForCurrentTrack` отменяет `lyricsTask`, инкрементирует `lyricsGeneration`, проверяет `lyricsGeneration == gen && currentTrack?.id == trackId` перед записью `currentLyricsDocument`, апгрейдов и `translatedLines`. |
| Неблокирующий `MainActor` | Подтверждено | `core.fetchLyricsV2` и `core.setLyricsUserOffsetMs` вызываются внутри `Task.detached`, обновление UI выполняется на `MainActor`. |
| Изоляция перерисовок | Подтверждено | `TimelineView(.animation(...))` размещён только внутри `RealWordSyncLineView` для одной активной пословной строки; `FullPlayerView` и `AtmosphereBackground` не подписываются на высокочастотный тик караоке. |

---

## 2. Результаты автоматизированных тестов (Rust Core)

Команда: `CARGO_BUILD_JOBS=2 cargo test --manifest-path crates/flowly-core/Cargo.toml`  
Результат: **17 passed, 0 failed, 0 ignored** (0.12s).

Проверенные сценарии в детерминированных юнит-тестах (без зависимости от живых внешних API):
- Нормализация и скоринг совпадения треков, пороги длительности (`unified_confidence_scoring_enforces_duration_thresholds`).
- Канонический ключ кеша с учётом источника и опций (`canonical_identity_and_cache_key_incorporate_provider_and_options`).
- Версионированный дисковый кеш и запрет кеширования `TemporaryFailure` (`cache_never_stores_temporary_failure_and_validates_schema_version`, `temporary_failure_state_is_explicit_and_not_cached`).
- Явные состояния `Instrumental` и `NotFound` (`instrumental_state_is_explicit`, `not_found_state_is_explicit_and_cached`).
- Персистентное хранение пользовательского оффсета (`user_offset_store_persists_independently`).
- Дедупликация одновременных запросов и независимость от отмены одного потребителя (`deduplicates_requests_and_cancellation_of_one_consumer_does_not_cancel_another`).
- Прогрессивный апгрейд `LineSynced → WordSynced` (`progressive_upgrade_returns_line_synced_fast_and_upgrades_to_word_synced`).
- Парсеры LRC / Enhanced LRC (кириллица, `[offset:-250]`, мультитаймкоды, инструментальные паузы, битые таймкоды), TTML (`<p>` / `<span>`) и LyricsPlus syllabus JSON.
- Mock HTTP-тесты провайдеров: `LrclibProvider` (instrumental, отбраковка несовпадающего ремикса, `503 -> Temporary`), `KugouProvider` (фильтрация по длительности и Base64 LRC), `YandexLyricsProvider` (приоритет LRC -> fallback на `/supplement`), `LrcRedProvider` (поиск ISRC и TTML).

---

## 3. Сборка и установка на физическое устройство

Команда: `./scripts/dev-ios.sh --force-rust -j 2` (выполнена в Phase 9B-4 без последующих изменений кода):
- **Rust Core (`aarch64-apple-ios`, release):** 1m 47s, без ошибок.
- **Xcode (`Flowly.app`, Debug-iphoneos):** `** BUILD SUCCEEDED **`, 22s.
- **Установка и запуск:** `iPhone 812` (`iPhone 12`, bundle `app.caracal657.orangutan8607`) — `Installed in 9s`, `Launched`.

---

## 4. Чек-лист ручной проверки на iPhone 812

Следующие сценарии требуют живого взаимодействия на экране устройства и не выполнялись автоматически:

- [ ] **Русские и английские треки:** корректное отображение кириллицы/латиницы.
- [ ] **Real word-synced karaoke:** на треках из LRCLIB Enhanced / TTML / LyricsPlus слова подсвечиваются по подлинным таймкодам.
- [ ] **Line-synced и Plain lyrics:** при обычном LRC подсвечивается строка целиком (без фейкового пословного караоке); при обычном тексте строки читаемы без таймкодов.
- [ ] **Instrumental & Missing:** отображаются отдельные состояния «Инструментальная композиция» и «Текст не найден».
- [ ] **Ошибка сети и офлайн-кеш:** при отключении сети ранее открытый трек загружается из дискового кеша, а некешированный показывает «Не удалось загрузить текст» с кнопкой «Повторить».
- [ ] **Быстрое переключение треков / AutoMix / Crossfade:** текст и перевод не «мигают» от предыдущего трека.
- [ ] **Перемотка, пауза, возобновление, tap-to-seek:** активная строка и слово мгновенно синхронизируются с аудиопозицией.
- [ ] **Ручной оффсет (`Синхр.`):** `−0.25с` / `+0.25с` / `Сброс` сдвигает подсветку и сохраняется после перезапуска/повторного открытия трека.
- [ ] **Перевод:** кнопка глобуса переводит строки текущего трека.
- [ ] **Ручной скролл:** при прокрутке пальцем автоскролл не перебивает пользователя и появляется кнопка «К текущей строке».
- [ ] **Reduce Motion / Low Power Mode:** анимации волн и свечения отключаются/упрощаются.

---

## 5. Ресурсы диска, ограничения и известные нюансы

- **Свободное место на `/`:** **9.5 GiB** (58% занято).
- **Ограничения / известные нюансы:**
  1. Legacy `crates/flowly-core/src/lyrics.rs` и `FlowlyCore::fetch_lyrics` намеренно сохранены как rollback-опция.
  2. На текущей машине с 8 GB RAM сборка велась с `-j 2` и только под `aarch64-apple-ios` (Desktop, Android и iOS Simulator не собирались).
  3. Интерактивная проверка на живых провайдерах и UI-сценарии на iPhone 812 остаются на ручную верификацию пользователя (см. раздел 4).

---

## 6. Git-коммиты

**Корневой репозиторий (`flowly`):**
- `5510564` — `feat(core): implement Lyrics Engine 2.0 foundation (Phase 9B-1)`
- `5308d52` — `feat(core): implement Lyrics Engine 2.0 parsers and providers (Phase 9B-2)`
- `6093a08` — `feat(core): expose Lyrics Engine 2.0 via UniFFI (Phase 9B-3)`

**iOS-репозиторий (`ios/Flowly/Flowly`):**
- `157b2c6` — `feat(ios): integrate Lyrics Engine 2.0 in PlayerStore and LyricsView (Phase 9B-4)`
