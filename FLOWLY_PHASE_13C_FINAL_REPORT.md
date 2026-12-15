# Flowly — Phase 13C: Wave Intelligence & Personalization — Final Report

**Статус:** Реализация, Rust-тестирование (`37 passed`), пересборка `FlowlyCore.xcframework`, добавление `Wave Diagnostics` в Performance Lab и установка на `iPhone 812` завершены. Готово к сравнительному ручному тестированию перед следующим этапом.

---

## 1. Подтверждённые различия протокола и причины нерелевантных рекомендаций

*Ограничение проверки: живой сетевой трафик официального веб-клиента Яндекс Музыки не перехватывался; сравнение выполнено на основе подтверждённых контрактов Rotor API в `yandex.rs` и `FLOWLY_YANDEX_API_AUDIT.md`.*

1. **Подмена персонализированной выдачи Rotor неперсонализированным `/tracks/{id}/similar`:**
   - В `execute_rotor_fetch` при остатке `< 4` треков после локальной фильтрации происходил добор через `/tracks/{id}/similar`. Этот endpoint не учитывает вкусовой профиль пользователя, язык и характер/настроение и подмешивал случайные старые/иноязычные треки в очередь Волны. **Исправлено:** инъекция `/tracks/{id}/similar` из Rotor полностью удалена; в Волну попадают только треки от Rotor в исходном серверном порядке.
2. **Ошибочный маппинг настроений `mood:energetic` / `mood:calm`:**
   - `mood:energetic` и `mood:calm` преобразовывались в `settingMood:energetic` / `settingMood:calm` вместо `settingEnergy:energetic` / `settingEnergy:calm` (в то время как `happy`/`sad` используют `settingMood:`). **Исправлено:** добавлен `YandexMusicProvider::resolve_wave_seed`. При фолбэке `/rotor/session/new` также сохраняются настройки аккаунта из `rotor/wave/last`.
3. **Агрессивная фильтрация по 200-трековой истории:**
   - История в `MAX_WAVE_HISTORY = 200` + `history.suffix(60)` из `PlayerStore` вырезала релевантные треки Rotor. **Исправлено:** разделена строгая дедупликация текущей очереди (`exclude_ids` = только активная очередь и текущий трек) и мягкое ограничение недавних повторов (`MAX_WAVE_HISTORY = 30`), которое автоматически ослабляется (`soft_history_relaxed = true`), если после фильтрации остаётся `< 3` треков, без потери серверного порядка.
4. **Загрязнение `/rotor/session/new` посторонним `queue`:**
   - При запуске Волны после альбома/чарта/поиска в `/rotor/session/new` передавался `queue: [нерелевантный_трек]`. **Исправлено:** `startWave` передаёт `currentTrackId` только если предыдущий контекст уже был Волной.
5. **Разнобой заголовков и порядок `feedback`:**
   - `/rotor/wave/last`, `/plays` и `wave_track_started` использовали разные `X-Yandex-Music-Client` (`YandexMusicAndroid/...` / `YandexMusicDesktop/5.0`) без `X-Yandex-Music-Device`. Унифицировано под `DESKTOP_CLIENT` (`YandexMusicDesktopAppWindows/5.126.1`) + `device_header()`.
   - Ошибка `/rotor/wave/last` больше не кешируется навсегда как пустые настройки.
   - `PlayerStore.playNext` теперь синхронно ставит `waveQueueFeedback` (`trackFinished`/`skip`) при каждом переключении трека в Волне до запроса следующего батча (а не только при пороге prefetch), учитывая `audioEngine.currentTimeSec` на момент перехода/AutoMix.

---

## 2. Wave Diagnostics в Performance Lab

В [PerformanceCoordinator.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift) и [PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift) добавлена секция **Wave Diagnostics (Rotor 2.0)** без токенов, UID и персональных данных:
- Тип станции и активные `used_seeds`.
- Режим сессии (`new` / `continued` / `cloned`) и префиксы ID сессии/батча.
- Размер исходного батча (`raw`) vs принято (`accepted`), число исключённых по очереди и мягкой истории (`softHistoryRelaxed`).
- Счётчики `feedback` (`queued` / `sent` / `failed`), `prefetch` и ошибок.

---

## 3. Тестирование и сборка

- **Rust unit tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):**
  - `37 passed; 0 failed; 0 ignored` (включая новые тесты `rotor_mood_seed_mapping_uses_energy_and_mood_prefixes` и `rotor_soft_history_relaxes_and_preserves_server_order_without_similar_injection`).
- **Сборка и установка (`./scripts/dev-ios.sh --force-rust -j 2`):**
  - `** BUILD SUCCEEDED **` за `1m 02s` (Rust Core: `23s`, Xcode: `29s`, Install: `9s`).
  - Установлено и запущено на `iPhone 812` (`app.caracal657.orangutan8607`).
- **Свободное место на диске (`/`):** `8.5 GiB` до и после сборки.

---

## 4. Сравнительный ручной тест (Flowly vs официальный сайт Яндекс Музыки)

На одном и том же аккаунте и одинаковых настройках («Моя волна» без фильтра и затем «Бодрое»):
1. Прослушать/пролистать **30–50 рекомендаций** на официальном сайте и **30–50 рекомендаций** во Flowly (с несколькими быстрыми скипами на 5-й секунде и 3–5 лайками/полными прослушиваниями).
2. Открыть **Настройки → Performance Lab → Wave Diagnostics (Rotor 2.0)** и проверить:
   - `Station` / `Seeds` соответствуют выбранному режиму (`user:onyourwave`, `settingEnergy:energetic` и т.д.).
   - `Last Batch` показывает `raw ≈ accepted` без искусственной обрезки и срабатывания ошибок.
   - `Feedback` показывает растущие `q` и `ok` при `fail=0`.
3. Оценить субъективную релевантность (жанры, языки, эпоха), отсутствие навязчивых повторов и адаптацию после скипов/смены настроения (не требуя побитового совпадения порядка треков с сайтом).
