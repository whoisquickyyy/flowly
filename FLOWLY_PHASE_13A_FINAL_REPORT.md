# Flowly — Phase 13A: Yandex Provider 2.0 — Final Report

**Статус:** Реализация, Rust-тестирование, пересборка `FlowlyCore.xcframework` и установка на физический `iPhone 812` завершены. Готово к интерактивной проверке на устройстве перед переходом к Phase 13B.

---

## 1. Выполненные изменения в Shared Rust Core (`crates/flowly-core`)

### 1.1. Типизированные ошибки и политика `Retry-After`
- [providers/mod.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/mod.rs): добавлены варианты `ProviderError::RateLimited { retry_after_secs: u64 }` и `ProviderError::InvalidResponse(String)`.
- [network/proxy.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/network/proxy.rs): добавлена функция `parse_raw_retry_after_secs`; `send_idempotent_with_retry` теперь возвращает HTTP `429` немедленно без преждевременного повтора, если серверный `Retry-After > 5` сек.
- [providers/yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs): добавлен `YandexMusicProvider::check_response` для явного маппинга `401/403 -> Unauthorized`, `429 -> RateLimited { retry_after_secs }` и прочих non-2xx статусов в `ProviderError::Api`.
- [lib.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/lib.rs): обновлён `From<ProviderError> for FlowlyError` с сохранением обратной совместимости UniFFI.

### 1.2. Стабильная идентификация устройства и заголовки клиента
- [providers/yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs): добавлена функция `load_or_create_device_id(data_dir)` (атомарное чтение/сохранение 32-символьного hex ID в `ym_device_id.txt`), а также поле `device_os` (по умолчанию `"win32"` для совместимости с Desktop, на iOS выставляется `"iOS"` в [lib.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/lib.rs)).
- Заголовки `X-Yandex-Music-Client`, `X-Yandex-Music-Device` и `User-Agent` унифицированы в `fetch_playlists_with_completeness` и `search_page`.

### 1.3. Пагинация, снятие скрытых лимитов и полнота коллекций
- [providers/yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs):
  - Добавлена структура `CollectionLoadResult<T>` (`items`, `is_partial`, `total_expected`) для явного различения полной и частично загруженной коллекции.
  - В `fetch_playlists_with_completeness` (и делегирующем `fetch_playlists` для совместимости) удалены жёсткие лимиты `.take(25)` на плейлисты и `.take(150)` на ID треков: используется `tokio::sync::Semaphore::new(6)`, `send_idempotent_with_retry(2, ...)`, и батчи `POST /tracks` по `100` ID. При сбое догрузки хотя бы одного плейлиста выставляется `is_partial = true`.
  - Добавлен метод `search_page(&self, query: &str, page: u32)` с пагинацией и общим retry/status-маппингом; `MusicProvider::search` делегирует в `search_page(query, 0)`.

### 1.4. Подготовка типизированного Rotor API (для Phase 13B)
- [providers/yandex.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/providers/yandex.rs): добавлены структуры `RotorSessionInfo`, `RotorBatch` и `RotorFeedbackEvent` без запуска полной логики Wave Engine 2.0 (оставлено для Phase 13B).

---

## 2. Фиксация дефектов Волны для Phase 13B–13D
В [FLOWLY_WAVE_ENGINE_V2_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/FLOWLY_WAVE_ENGINE_V2_PLAN.md) добавлен раздел обязательных критериев приёмки Phase 13B–13D:
1. Исключение зацикливания очереди по кругу при достижении конца буфера.
2. Исключение многочисленных повторов между настроениями/характерами.
3. Достаточная и заблаговременная догрузка рекомендаций с корректной передачей `feedbacks`.

---

## 3. Централизация локализации `PlaybackContext` (iOS)
- [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift): `PlaybackContext.from(title:seed:)` централизованно нормализует `"Чарт"`, `"Чарт ЯМ"`, `"Тренды ЯМ"`, `"Тренды"` -> `.chart` (`displayTitle == "Чарт"`), а `"Поиск"` -> `.search` (`displayTitle == "Поиск"`).
- [TrendsView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/TrendsView.swift): убраны строковые `"Тренды ЯМ"`, используется `PlayerStore.PlaybackContext.chart.displayTitle` и `playerStore.playbackContext == .chart`.
- [ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift): секция чарта переведена с `"Чарт ЯМ"` на `PlayerStore.PlaybackContext.chart.displayTitle`.
- [SearchView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/SearchView.swift): добавлен явный `contextName` при запуске из чарта (`PlaybackContext.chart.displayTitle`) и из результатов поиска (`PlaybackContext.search.displayTitle`).

---

## 4. Результаты проверок и сборки

- **Rust unit tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):**
  - `31 passed; 0 failed; 0 ignored` (включая новые тесты `persistent_device_id_and_ios_header`, `retry_after_above_5s_returns_429_immediately_for_rate_limit_error`, `collection_load_result_tracks_partial_state`).
- **Сборка и установка (`./scripts/dev-ios.sh --force-rust -j 2`):**
  - Успешно за 55s (Rust Core: 22s, Xcode: 29s, Install: 3s).
  - Установлено и запущено на `iPhone 812` (`app.caracal657.orangutan8607`).
- **Свободное место на диске (`/`):** `8.3 GiB` до и `8.3 GiB` после сборки.

---

## 5. Чек-лист ручной проверки на физическом iPhone

1. Запустить трек из вкладки **Тренды** (кнопки «Слушать», «Перемешать» и нажатие на трек в чарте) — на главном экране и в плеере контекст отображается как **«Чарт»**, а не «Тренды ЯМ».
2. Запустить трек из блока чарта на **Главной** — контекст отображается как **«Чарт»**, а не «Чарт ЯМ».
3. Найти трек во вкладке **Поиск** и запустить его (и из списка результатов, и из блока «Лучший результат») — контекст отображается как **«Поиск»**, а не «Очередь».
4. Открыть **Медиатеку → Плейлисты** (особенно при наличии > 25 плейлистов или плейлиста > 150 треков) — плейлисты и их треки загружаются без обрезки на 25/150.
5. Перезапустить приложение — сохранённый `device_id` (`ym_device_id.txt`) и авторизация Яндекс Музыки сохраняются стабильно.
