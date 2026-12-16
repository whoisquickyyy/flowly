# FLOWLY PC 1 REPORT — Shared Core Foundation & Repository Cleanup

> Ветка: `main`
> Исходный коммит `origin/ios-dev`: `06eb85ca938b2cf2f378a5383343aaea4a482861` (`Phase 12C.2.3: Atmosphere Transition, Cue Marker, Smart Mix refinement & 12C.2.5 roadmap`)
> Дата: 2026-12-16

---

## 1. Исходный SHA `origin/ios-dev` и безопасность репозитория

- Зафиксирован SHA `origin/ios-dev`: `06eb85ca938b2cf2f378a5383343aaea4a482861`.
- Ветка `ios-dev` и директория `ios/` не переносились и не изменялись.
- Локальное изменение `src-tauri/Cargo.lock` на `main` (обновление версии пакета `aura-music` `0.1.19` → `0.1.20-beta.1`) было предварительно проверено через `git diff` и сохранено при обновлении lockfile.
- Извлечена только директория `crates/flowly-core/` из зафиксированного коммита.

---

## 2. Перенесённые модули (`crates/flowly-core`)

- `crates/flowly-core/Cargo.toml`, `crates/flowly-core/Cargo.lock`
- `crates/flowly-core/src/lib.rs` (UniFFI scaffolding и публичные модули)
- `crates/flowly-core/src/bin/uniffi-bindgen.rs`
- `crates/flowly-core/src/models.rs`
- `crates/flowly-core/src/ai.rs`
- `crates/flowly-core/src/providers/` (`mod.rs`, `yandex.rs` — Rotor 2.0, 429/5xx retry, URL TTL, pagination, device_id)
- `crates/flowly-core/src/network/` (`mod.rs`, `doh.rs`, `proxy.rs`)
- `crates/flowly-core/src/track_cache.rs` (`AudioCacheV2`)
- `crates/flowly-core/src/lyrics.rs` и `crates/flowly-core/src/lyrics_v2/` (`engine.rs`, `cache.rs`, `matching.rs`, `models.rs`, `parsers.rs`, `provider.rs`, `providers_impl.rs`, `tests.rs`)
- `crates/flowly-core/src/audio_analyzer/` (`mod.rs`, `models.rs`, `dsp.rs`, `cache.rs`)
- `crates/flowly-core/src/transition_planner/` (`mod.rs`, `models.rs`, `planner.rs`, `offline_render.rs`)
- `crates/flowly-core/src/smart_queue/` (`mod.rs`, `models.rs`, `compatibility.rs`, `queue_engine.rs`, `shuffle.rs`, `timeline.rs`)

---

## 3. Изменения зависимостей и структура сборки

- В `src-tauri/Cargo.toml` добавлена локальная path-зависимость:
  `flowly-core = { path = "../crates/flowly-core" }`.
- В `src-tauri/src/lib.rs` добавлен неинвазивный `#[allow(unused_imports)] use flowly_core as _;` для подтверждения линковки крейта без замены существующей логики Desktop.
- **Почему не создан корневой Cargo workspace:**
  - `.github/workflows/release.yml` использует `swatinem/rust-cache@v2` с `workspaces: src-tauri` и `tauri-action`.
  - `scripts/build-ios-core.sh` на `ios-dev` ожидает артефакт в `crates/flowly-core/target/aarch64-apple-ios/release/libflowly_core.a`.
  - Использование прямой path-зависимости (`flowly-core = { path = "../crates/flowly-core" }`) полностью сохраняет существующие сценарии сборки Desktop и iOS без конфликтов `target/` и `Cargo.lock`.
- Совместимость `reqwest` (0.12), `tokio` (1.x), `rustls`, `symphonia` (0.5), `ebur128` (0.1) проверена компиляцией обоих крейтов; зависимости от `tauri`, `windows` и `webview2-com` в `flowly-core` отсутствуют.

---

## 4. Совместимость UniFFI

- `crates/flowly-core/Cargo.toml`, `crates/flowly-core/Cargo.lock` и `crates/flowly-core/src/lib.rs` оставлены без изменений — существующий UniFFI API полностью сохранён.
- Desktop использует `flowly-core` как обычный Rust `rlib` без запуска `uniffi-bindgen` и без генерации Swift/Kotlin биндингов.

---

## 5. Результаты проверок

| Проверка | Команда | Результат |
|---|---|---|
| `flowly-core` check | `cargo check --manifest-path crates/flowly-core/Cargo.toml` | Успешно (0 ошибок; 2 предупреждения о неиспользуемых зависимостях `symphonia` и `tokio-tungstenite` в манифесте) |
| `flowly-core` unit tests | `cargo test --manifest-path crates/flowly-core/Cargo.toml` | **94 passed; 0 failed; 0 ignored** |
| `src-tauri` check | `cargo check --manifest-path src-tauri/Cargo.toml` | Успешно (0 ошибок) |
| `src-tauri` unit tests | `cargo test --manifest-path src-tauri/Cargo.toml` | **6 passed; 0 failed; 0 ignored** |
| Frontend typecheck | `npm run check` (`svelte-check`) | **0 errors**, 24 предупреждения в 5 файлах (существовавшие до PC 1) |
| Dev-сборка Desktop | `npm run tauri dev` | Vite готов за 886 мс (`http://localhost:1420/`), `aura-music.exe` скомпилирован за 11.26 с и запущен; создание WebView2 вернуло `HRESULT 0x800700AA` («Требуемый ресурс занят»), так как в системе уже запущен установленный экземпляр `C:\Users\Квики\AppData\Local\Flowly\aura-music.exe` (PID 20648), удерживающий lock пользовательской директории WebView2 |

---

## 6. Организация репозитория и документации (Phase PC 1.1)

### Новая структура документации

```text
docs/
├── README.md                                  # Индекс документации и правила размещения
├── icon.png                                   # Используется в README.md
├── screenshots/                               # Используется в README.md
├── roadmap/
│   └── FLOWLY_DESKTOP_MIGRATION_PLAN.md       # Перенесён из корня (Phase PC 0)
└── reports/
    └── desktop/
        └── FLOWLY_PC_1_REPORT.md              # Отчёт Phase PC 1 + PC 1.1
```

### Перемещённые / созданные / обновлённые файлы

- Перемещён: `FLOWLY_DESKTOP_MIGRATION_PLAN.md` → `docs/roadmap/FLOWLY_DESKTOP_MIGRATION_PLAN.md`.
- Созданы: `docs/README.md`, `docs/reports/desktop/FLOWLY_PC_1_REPORT.md`.
- Обновлён `.gitignore`: добавлен `crates/flowly-core/target/`.
- Ссылки в `README.md` (`docs/icon.png`, `docs/screenshots/*.png`) проверены и сохранены в рабочем состоянии.
- Структура `src/` и `src-tauri/` не изменялась.

### Потенциально устаревшие / сомнительные файлы (не удалялись)

- `readme-assets/` (`dj-mix-banner.jpg`, `hero-poster.jpg`, `poster-ru.png`, `screen-eq.png`, `screen-player.png`, `screen-themes.png`, `themes-atmosphere.jpg`) — не используются в текущем `README.md`, оставлены до явного подтверждения удаления.
- `.video_agent/`, `.wrangler/`, `.impeccable/`, `.zcode/`, `.codex/`, `.agents/` — метаданные/артефакты локальных инструментов, уже исключены через `.gitignore`.

---

## 7. Известные ограничения

- В `Phase PC 1` существующие модули Desktop (`src-tauri/src/providers/yandex.rs`, `lyrics.rs`, `loudness.rs`, `track_cache.rs`, `player.rs`, JS `transitionPlanner.ts` / `trackAnalyzer.ts`) ещё не переключены на `flowly-core` — это запланировано на `PC 2`–`PC 7`.
- На одной машине с уже запущенным установленным Flowly (`aura-music.exe`) `tauri dev` использует тот же профиль WebView2; для интерактивного dev-запуска установленный экземпляр нужно предварительно закрыть.

---

## 8. Стратегия синхронизации `flowly-core` между `main` и `ios-dev`

1. **Единый источник изменений Core:** любые доработки `crates/flowly-core` выполняются атомарными коммитами, затрагивающими только `crates/flowly-core/**`, чтобы их можно было переносить между `main` и `ios-dev` через `git cherry-pick`.
2. **Платформенная чистота:** в `crates/flowly-core` запрещены зависимости от `tauri`, `windows`, `webview2-com`, UIKit/SwiftUI и Web Audio API.
3. **Совместимость UniFFI:** публичные `#[derive(uniffi::Record)]`, `#[uniffi::export]` и `FlowlyError` не ломаются без одновременной регенерации `flowly_core.swift` на `ios-dev`.
4. **Проверка обеих сторон:** перед переносом изменений Core между ветками обязателен прогон `cargo test --manifest-path crates/flowly-core/Cargo.toml`.

---

Ожидаю подтверждения для старта **Phase PC 2 (Yandex API Reliability, Pagination & AudioCacheV2)**.
