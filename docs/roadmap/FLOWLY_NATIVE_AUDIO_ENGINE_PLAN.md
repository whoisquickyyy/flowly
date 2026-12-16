# Flowly Native Audio Engine — Technical Reference & Architecture Plan

> Статус: **Исследование и планирование** (без реализации, без установки зависимостей и без сборки).
> Технические референсы:
> - `zxcloli666/SoundCloud-Core` (`crates/sc-audio`, `sc-player`, `sc-sound`, `sc-cache`) — **MIT License**
> - `zxcloli666/SoundCloud-Desktop` (`host/src/playback.rs`, `host/src/tray.rs`, `shell/native/src/main_minimize.rs`) — **MIT License**
> Инварианты Flowly: сохраняем **Tauri**, **Svelte**, **`flowly-core`**, **`AudioCacheV2`**, **`PlaybackTimeline`**, **Music Index**, **Rotor 2.0**, **Together/Relay** и все существующие пользовательские функции.

---

## 1. Аудит референсов (`sc-audio`, `sc-player`, `sc-sound`, `sc-cache`, `SoundCloud-Desktop`)

### 1.1. Лицензии компонентов и зависимостей
| Компонент / Crate | Версия в референсе | Лицензия | Совместимость с Flowly |
|---|---:|---|---|
| `SoundCloud-Core` / `SoundCloud-Desktop` | — | MIT | Полностью совместимо |
| `cpal` | 0.17 | Apache-2.0 | Совместимо |
| `rodio` | 0.22.2 | MIT OR Apache-2.0 | Совместимо |
| `symphonia` | 0.5.5 | MPL-2.0 | Совместимо (file-level weak copyleft, уже используется в Flowly) |
| `signalsmith-stretch` | 0.1.3 | MIT | Совместимо (подходит для pitch-preserving tempo sync) |
| `biquad` | 0.5 | MIT OR Apache-2.0 | Совместимо |
| `rustfft` | 6 | MIT OR Apache-2.0 | Совместимо |
| `audiopus` / `ogg` | 0.2.0 / 0.9.2 | Apache-2.0/MIT / BSD-3-Clause | **Не требуется для Flowly** (требует CMake/`libopus` на Windows; наши источники — MP3/AAC/FLAC/Vorbis/WAV через Symphonia) |
| `rubato` | *не используется* | — | В `sc-audio` заменён на собственный sinc-ресемплер (`decode/resample.rs`, `decode/sinc.rs`) |

### 1.2. Ключевые решения референса (файлы и функции)
1. **Независимый аудиопоток, CPAL и управление командами:**
   - `sc-audio/src/engine/mod.rs` (`Engine::start`, `Engine::start_stepping`, `EngineConfig`): аудиодвижок работает в отдельном потоке, общается с внешним миром через `mpsc::Sender<Command>` и `tokio::sync::broadcast::Sender<Event>`.
   - `sc-audio/src/output/mod.rs` (`Command::SwitchDevice`, `Command::Reconnect`, `OutputProbe`, `OutputTick`): переключение аудиоустройств вывода на лету без перезапуска приложения.
2. **Обнаружение зависаний и автоматическое восстановление:**
   - `sc-audio/src/engine/supervisor.rs` (`spawn`, `Engine::supervise`, `Engine::inspect`, `Engine::restore_device`): фоновый супервизор (`TICK = 100ms`, `STALL_THRESHOLD = 2s`, `STALL_COOLDOWN = 10s`) отслеживает прогресс `player.get_pos()` и при потере устройства / stall отправляет `Command::Reconnect` и переинициализирует текущий трек (`reload_current_track()`).
3. **Точные аудиочасы и компенсация буфера при Seek:**
   - `sc-audio/src/clock/mod.rs` (`AudioClock`, `ClockSample`, `OutputFormat`, `BufferRecord`, `AudioClock::reset`, `AudioClock::on_seek`): атомарный `source_pos_bits` + `seek_seq` + `Timeline` с учётом `latency_secs` и `lookahead_secs` звуковой карты. Позиция не скачет назад при seek или смене скорости.
4. **Ресемплинг и Time-Stretch (Signalsmith Stretch):**
   - `sc-audio/src/decode/resample.rs` (`ResampleSource`, `SourceTracker`, `SincTable`): оконный sinc-ресемплер с динамическим изменением скорости (`speed_bits: Arc<AtomicU64>`).
   - `sc-audio/src/pitch/mod.rs` (`PitchSource`, `Shifter` на `signalsmith_stretch::Stretch`): pitch-preserving time-stretch с **unity-bypass** (`is_unity(ratio)` → нулевые затраты CPU при `1.0`) и плавным 40 мс кроссфейдом при включении/выключении.
5. **Lock-free DSP-цепочка и обход неактивных стадий:**
   - `sc-audio/src/effects/chain.rs` (`Chain::frame`, `CONTROL_FRAMES = 32`, `GLIDE_SECS = 0.015`): сглаживание параметров и пересчёт коэффициентов только раз в 32 фрейма; при неактивных эффектах (`active == 0`) — мгновенный bypass.
6. **Спектр только при активной подписке (Zero-waste):**
   - `sc-audio/src/analyser/mod.rs` (`AnalyserBuffer`, `AnalyserSource`, `FFT_SIZE = 1024`, `RING_CAPACITY = 4096`): `enabled: AtomicBool` + `samples.try_lock()` (аудиопоток никогда не ждёт lock и не копирует сэмплы при `enabled == false`).
   - `sc-player/src/spectrum.rs` (`bind`, `run`, `SPECTRUM_STREAM`): FFT вычисляется и отправляется в UI только при `*listeners > 0 && *drawing == true`.
7. **Независимость воспроизведения от WebView и выгрузка WebView в трее:**
   - `SoundCloud-Desktop/host/src/playback.rs` (`register`, `sc_audio::Engine`, `sc_player::bind`): вся логика воспроизведения, очереди и кроссфейда живёт в Rust.
   - `SoundCloud-Desktop/shell/native/src/main_minimize.rs` (`arm_unload_timer`, `unload_webview_with_snapshot`, `host.drop_surface(MAIN_LABEL)`): при сворачивании в трей после задержки WebView выгружается, освобождая ~150–300 МБ RAM, а музыка продолжает играть в Rust; при открытии окна WebView пересоздаётся и синхронизируется с текущим состоянием.

---

## 2. Что адаптируем для Flowly, а что НЕ подходит для Dual Deck и AutoMix

### Подходит для адаптации в Flowly
- **CPAL + Rodio / собственный Dual-Deck Mixer (`sc-audio/output`, `engine/supervisor.rs`):** переключение устройств вывода, защита от stall/device-lost, независимость от WebView2.
- **`AudioClock` (`clock/mod.rs`):** единые sample-accurate аудиочасы для синхронизации Deck A, Deck B, UI-ползунка, текстов песен (Lyrics V2) и триггеров AutoMix.
- **`Signalsmith Stretch` (`pitch/mod.rs`, `is_unity` bypass) + `ResampleSource` (`decode/resample.rs`):** точный `tempo_stretch` и плавный S-curve `tempo recovery` при переходах `BeatBlend` / `PhraseMix` / `BassSwap` без металлических артефактов и с сохранением тональности.
- **`Chain` с `CONTROL_FRAMES = 32` и `AnalyserBuffer` с `try_lock()` + подпиской:** минимальный CPU/RAM overhead в фоне и при свёрнутом окне.
- **Выгрузка WebView в трее (Tauri `WebviewWindow`):** после переноса аудио из `<audio>` / Web Audio API в Rust Native Audio Engine можно безопасно закрывать/пересоздавать WebView2 при сворачивании в трей (не ломая треи, SMTC, Discord RPC, Together/Relay и горячие клавиши).

### НЕ подходит для слепого копирования в Flowly
1. **`sc-audio/src/crossfade.rs` (`crossfade::begin`, 20ms sleep-поток):**
   - В `sc-audio` используется примитивный `std::thread::sleep(20ms)`, который крутит громкость двух `rodio::Player`.
   - **Почему не подходит:** для Flowly Intelligent AutoMix требуется **sample-accurate Dual Deck Mixer** внутри самого аудио-callback: синхронный старт Deck B по `AudioClock`, 3-полосный `Bass Swap`, `Filter Sweep` (LPF/HPF), `Muffle`, `Rise`, `Echo Out`, `Reverb Tail`, `Beat Loop`, единый master limiter и сохранение характера Legacy Flowly кривых (`sin/cos^1.15`).
2. **`sc-audio/src/engine/load.rs` (`input.read().await?`) и `sc-cache`:**
   - `sc-audio` читает байты трека целиком перед сборкой декодера, а `sc-cache` привязан к модели SoundCloud.
   - **Почему не подходит:** в Flowly уже реализован **`AudioCacheV2`** (потоковое кеширование с HTTP Range, защитой активного файла от удаления, изоляцией аккаунтов/качества и совместимостью с Windows file locking). Native Audio Engine должен читать напрямую из завершённых файлов `AudioCacheV2` и прогрессивного потокового буфера (ring buffer поверх HTTP/Range), не дожидаясь полной загрузки трека.
3. **`sc-audio/src/decode/normalization.rs` (`resolve_gain_checked`, 10 окон RMS):**
   - **Почему не подходит:** в `flowly-core` уже работает полноценный **EBU R128 (`AudioAnalysisV2`)** и постоянный **`MusicIndex`**. Сохраняем `AudioAnalysisV2` и `MusicIndex` без замены на эвристику из 10 окон.
4. **`sc-player` / `sc-sound` целиком:**
   - **Почему не подходит:** у Flowly уже есть собственный **`PlaybackTimeline`**, **Smart Mix 2.0**, **Rotor 2.0**, **TransitionPlanner (`flowly-core`)** и **Together/Relay**. Переносим только аудиодвижок (исполнение), оставляя оркестрацию очереди и планирование в `flowly-core`.

---

## 3. Архитектура Flowly Native Audio Engine (Dual Deck)

### 3.1. Жёсткие инварианты и границы слоёв
1. **Разделение Portable DSP и Platform Audio Output:**
   - **Portable DSP (`crates/flowly-core` / `flowly-dsp` без привязки к ОС и I/O):** чистые сэмпловые обработчики (biquad EQ, LPF/HPF, Bass Swap, Gain/Volume кривые `sin/cos^1.15`, Echo/Reverb, Beat Loop, Master Limiter, EBU R128 trim), пригодные для Desktop, iOS (`AVAudioEngine`) и Android (`Oboe`/`AAudio`).
   - **Platform Audio Output (`flowly-audio` на Desktop):** CPAL/Rodio output, выбор/переключение аудиоустройств, `supervisor` (stall recovery), потоковый Symphonia-декодер поверх `AudioCacheV2` и `AudioClock`.
   - **`flowly-core`:** остаётся чистым планировщиком (`AudioAnalysisV2`, `TransitionPlan`, `TransitionFxPlan`, `PlaybackTimeline`).
2. **Инварианты Realtime Audio Callback:**
   - Внутри аудио-callback **запрещены**: heap-аллокации, `Mutex`/`RwLock`, файловый/сетевой I/O, Tauri IPC и любые блокирующие операции.
   - Используются только **bounded ring buffers**, **неблокирующая передача команд** (lock-free SPSC / atomics) и **generation guards** для отбрасывания устаревших команд/буферов при seek, skip и смене режима.
3. **Сосуществование с WebAudio:**
   - **WebAudio** полностью сохраняется как рабочий альтернативный аудиодвижок (переключаемый режим) вплоть до полной пользовательской приёмки Native Audio Engine.

### 3.2. Синхронизированная последовательность этапов (после PC 6.6 и PC 7.5)
- **PC 7.5** *(реализуется сразу после приёмки PC 6.6)* — **Общий `TransitionFxPlan`**: единая описательная модель эффектов в `flowly-core`, совместимость всех Legacy FX (`Muffle`, `Rise`, `Vinyl Brake`, `Tape Whoosh`, `Clean Whip`, `Echo Tail`, `Filter Cut`), lifecycle автоматизации и контрактные тесты.
- **PC 7.5.1 — Native Audio Prototype:** базовый CPAL output, потоковый Symphonia-декодер, переключение устройств, `supervisor` (stall recovery) и воспроизведение одиночного трека без WebAudio.
- **PC 7.5.2 — Streaming Dual Deck + AudioClock:** независимые Deck A / Deck B поверх `AudioCacheV2` (включая прогрессивное чтение и HTTP Range), единые sample-accurate `AudioClock` и unity-bypass `signalsmith-stretch`.
- **PC 7.5.3 — Legacy DSP Migration:** перенос portable DSP (EQ, AutoEQ, EBU R128, Master Limiter, `8D`/Reverb, Legacy FX и кривые `sin/cos^1.15`) в Native Dual Deck с идентичным характером звучания.
- **PC 7.5.4 — Native vs WebAudio A/B:** A/B-переключение и сравнение Native vs WebAudio на одинаковых парах треков, верификация таймингов, seek, preload и отсутствия артефактов.
- **PC 7.5.5 — Tray Mode 2.0 + Spectrum Pipeline:** спектр только при активной подписке (`try_lock()` + `listeners > 0`), опциональная выгрузка WebView2 в трее и бенчмарки CPU/RAM *(предварительные ориентиры: < 2% CPU в фоне, < 60 МБ RAM без WebView — уточняются по итогам замеров)*.
- **PC 7.6–7.8 — Новые DJ FX на Native DSP:** `Echo Out`, `Filter Sweep`, `Reverb Tail`, `Phrase Cut`, `Beat Loop`, `Loop Roll`, `Flanger`, `Beat Repeat` и их интеллектуальное комбинирование по `TransitionFxPlan`.
