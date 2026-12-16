# Документация Flowly

Навигация по документации проекта **Flowly** (Desktop + Shared Rust Core).

## Навигация

- [План миграции Desktop (Phase PC 0 — Audit)](roadmap/FLOWLY_DESKTOP_MIGRATION_PLAN.md)
- [Отчёт Phase PC 1 — Shared Core Foundation & Cleanup](reports/desktop/FLOWLY_PC_1_REPORT.md)
- [README проекта](../README.md)
- [История изменений](../CHANGELOG.md)
- [Relay сервер (Together)](../relay/README.md)

## Структура проекта

| Директория / Файл | Назначение |
|---|---|
| `crates/flowly-core/` | Общий платформонезависимый Rust Core (Yandex API, Rotor 2.0, `LyricsEngine` v2, `AudioAnalyzerEngine`, `TransitionPlannerEngine`, `Smart Queue`, `AudioCacheV2`, UniFFI). |
| `src-tauri/` | Desktop-бэкенд на Tauri 2 (IPC-команды, `AppState`, `proxy_server.rs`, SoundCloud, Local Library, Together/Relay, SMTC, Taskbar Controls, Discord RPC, Web Remote, Ynison, OTA). |
| `src/` | Desktop-фронтенд на Svelte 5 + TypeScript + Vite (UI, Web Audio API движок `audioEngine.ts`, Jam-комнаты). |
| `relay/` | Внешний/вспомогательный релей-сервер режима совместного прослушивания Together. |
| `scripts/` | Скрипты автоматизации и релиза (`release.mjs`). |
| `docs/` | Документация, отчёты, планы и медиа-ресурсы `README.md`. |

## Правила размещения новой документации

- `docs/architecture/` — архитектура и технические решения.
- `docs/roadmap/` — дорожные карты и планы миграции.
- `docs/reports/desktop/` — отчёты этапов разработки Desktop.
- `docs/reports/ios/` — отчёты этапов разработки iOS.
- `docs/audits/` — технические аудиты.
- `docs/guides/` — инструкции по сборке и разработке.
- `docs/specifications/` — спецификации функций и подсистем.
- `docs/archive/` — устаревшие документы.

В корне репозитория остаются только базовые файлы (`README.md`, `CHANGELOG.md` и т.п.).
