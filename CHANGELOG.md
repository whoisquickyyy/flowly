# Flowly Desktop — Release Notes

## v0.2.0

### Русский
- **Flowly 2.0 Silk UI**: новый дизайн-язык Silk с типографикой `Unbounded` + `Expressway`, динамическими OKLCH-палитрами обложек, центрированным `SilkFloatingDock`, интегрированной верхней панелью и единой политикой фокуса (`data-input-modality`).
- **Друзья и облачная статистика**: секция «Друзья» на главном экране (Supabase Realtime + TTL + приватность «Показывать друзьям, что я слушаю» / «Показывать последний прослушанный трек»), самостоятельная страница профиля и облачная синхронизация статистики прослушивания (миграции подготовлены в `supabase/migrations/`).
- **Коллекции, Тренды и Настройки**: обновлённые страницы Плейлистов, Альбомов, Исполнителей, Библиотеки, Трендов («Для вас» / чарты), Настроек и Performance Lab.
- **Native Rust Audio Engine**: перенос основного аудиодвижка на нативный Rust (CPAL + Symphonia + `rubato`) с бесшовной работой в трее, 10-полосным эквалайзером, плавным `FilterCut`-переходом при ручном переключении и сохранением WebAudio как резервного режима.
- **AutoMix 2.0 & DSP**: добавлены режимы `Classic`, `Intelligent` и `DJ Mix`, `TransitionRecipe` с непрерывным `BeatSync` / `TempoRampBack` и `VinylBrake`, синхронизированный визуальный переход (обложка, палитра, прогресс) и расширенная диагностика.
- **Normalization V2 & AnalysisV2 v5**: сквозное выравнивание по EBU R128 (`-14 LUFS`) с защитой `true peak`, откалиброванный анализ плотности вокала (lazy-миграция v4 → v5 без блокировки старта) и строгая изоляция UNCUT/UGC-версий.
- **Производительность и ОЗУ**: адаптивный опрос часов/IPC, ленивое монтирование тяжёлых вкладок с кэшированием данных, пагинация списков и очереди, оптимизация WebGL/CSS GPU-слоёв и лёгкий режим ожидания в трее.
- **Обновления (OTA) и стабильность**: исправлена логика CI-сборки, убрана двойная проверка обновлений перед установкой, добавлены таймауты и понятные сообщения об ошибках OTA.

### English
- **Native Rust Audio Engine**: native Rust playback pipeline (CPAL + Symphonia + `rubato`) with tray continuity, 10-band EQ, and preserved WebAudio fallback.
- **AutoMix 2.0 & DSP**: `Classic`, `Intelligent`, and `DJ Mix` modes, `TransitionRecipe` with continuous `BeatSync` / `TempoRampBack` and `VinylBrake`, synchronized visual crossfades, and transition diagnostics.
- **Normalization V2 & AnalysisV2 v5**: unified EBU R128 (`-14 LUFS`) normalization with true-peak ceiling protection, calibrated vocal density analysis (non-blocking lazy v4 → v5 migration), and strict UNCUT/UGC isolation.
- **Performance & Memory**: adaptive IPC/clock polling, lazy heavy-tab mounting with in-memory section caches, queue/library pagination, GPU/blur compositor optimizations, and low-footprint tray state.
- **Updater & CI**: hardened GitHub Actions release pipeline, removed redundant pre-install OTA check, and added explicit network timeouts and clear OTA error reporting.

---

# Список обновлений и фиксов Flowly (v0.1.x)

## Новые возможности
- **Клипы с YouTube (`yt-dlp`)**:
  - Переключатель **«Обложка ↔ Клип»** прямо на постере с плавным `crossfade` и морфингом в `16:9`.
  - Полноэкранный режим **«Кинотеатр»** с автоскрытием панели управления по неактивности, синхронизацией времени и скорости (`vibeRate`) со звуком из `audioEngine`.
  - Живой `ambient`-фон из самого видео и автоматическое растворение чёрных полей для `4:3` клипов.
  - Автоматическая загрузка `yt-dlp` в папку данных приложения и локальное кэширование найденных клипов.
- **Web Remote**: встроенный локальный веб-пульт для управления плеером с телефона в одной сети Wi-Fi с генерацией QR-кода в настройках.
- **OBS-оверлей**: встроенные маршруты `/obs` и `/obs/state` для вывода текущего трека на стрим.
- **Плейлисты и медиатека**:
  - Поддержка папок для плейлистов (`Папка / Название`) и переключатель вида сайдбара (сетка / список).
  - Колонка «Альбом» и липкий заголовок при прокрутке списка треков.
  - Пакетное кэширование любимых треков.
- **Аудио и интерфейс**:
  - Настоящий **8D-эффект** с круговым LFO-панорамированием.
  - Переключатель отключения глобальных горячих клавиш.
  - Читаемые русские названия жанров, новый логотип Flowly, чередующееся приветствие и контекстный баннер в плеере.

## Исправления
- **Настройки «Моей волны»**: исправлена ошибка извлечения `result` при запросах с `X-Yandex-Music-Without-Invocation-Info: 1`, добавлен автоповтор при сбое сети.
- **Сниппеты**: исправлена ранняя остановка воспроизведения, снят auto-suspend `AudioContext`, громкость и эквалайзер синхронизированы с основным плеером.
- **Настройки и интеграции**: FckCensorData и Slopless перенесены в `Дополнительно → Интеграции`, обновлены настройки Discord RPC, убраны дублирующие карточки обновлений и упоминания сторонних платформ в интерфейсе.
- **Шрифты и анимации**: исправлены веса шрифтов, добавлены плавные переходы и убраны артефакты краёв в режиме «Кинотеатр».
