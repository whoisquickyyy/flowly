# Документация Flowly

Навигация по технической документации, архитектурным решениям, планам развития и отчётам этапов.

> Все новые отчёты этапов сохраняются в [`docs/reports/`](reports/).

## Основное
- [Мастер-Roadmap](../ROADMAP.md) — общий план развития iOS, Shared Rust Core, Desktop и будущих платформ.

## Архитектура и политики ([`docs/architecture/`](architecture/))
- [Cloud Architecture Plan](architecture/FLOWLY_CLOUD_ARCHITECTURE_PLAN.md) — серверлесс / low-cost архитектура Flowly Cloud, Relay и синхронизации.
- [Device Testing Policy](architecture/FLOWLY_DEVICE_TESTING_POLICY.md) — правила сборки, установки и тестирования на физическом iPhone.

## Технические планы ([`docs/plans/`](plans/))
- [Desktop Migration Plan](plans/FLOWLY_DESKTOP_MIGRATION_PLAN.md) — реестр улучшений Rust Core/iOS и поэтапный план модернизации Desktop.
- [iOS Backend V2 Plan](plans/FLOWLY_IOS_BACKEND_V2_PLAN.md) — план стабилизации iOS-бэкенда, кешей и сетевого слоя.
- [Wave Engine V2 Plan](plans/FLOWLY_WAVE_ENGINE_V2_PLAN.md) — архитектура Rotor Session Engine 2.0 и критерии персонализации.
- [Lyrics Engine V2 Plan](plans/LYRICS_ENGINE_V2_PLAN.md) — архитектура мультипровайдерного движка текстов песен.
- [AutoMix V2 Plan](plans/FLOWLY_AUTOMIX_V2_PLAN.md) — архитектура анализа треков, beat-grid и DJ-переходов.
- [Atmosphere Motion V2 Plan](plans/FLOWLY_ATMOSPHERE_MOTION_V2_PLAN.md) — дизайн-направление и технический аудит анимированных обложек.
- [Startup Performance Plan](plans/FLOWLY_STARTUP_PERFORMANCE_PLAN.md) — архитектура Instant Launch и снапшотов.
- [iPhone 12 Performance Plan](plans/FLOWLY_IPHONE12_PERFORMANCE_PLAN.md) — целевые метрики и оптимизация под 4 GB RAM / 60 Hz.

## Аудиты ([`docs/audits/`](audits/))
- [Yandex Music API Audit](audits/FLOWLY_YANDEX_API_AUDIT.md) — аудит эндпоинтов, заголовков, лимитов и качества аудио.

## Отчёты этапов ([`docs/reports/`](reports/))
- [Lyrics Engine V2 Final Report](reports/LYRICS_ENGINE_V2_FINAL_REPORT.md)
- [Phase 11A — Audio Engine Foundation](reports/FLOWLY_PHASE_11A_FINAL_REPORT.md)
- [Phase 11A.1 — Liquid Glass & Navigation Hotfix](reports/FLOWLY_PHASE_11A_1_FINAL_REPORT.md)
- [Phase 11B — Instant Launch, Security & Backend](reports/FLOWLY_PHASE_11B_FINAL_REPORT.md)
- [Phase 11C — Rust Core Reliability & Networking](reports/FLOWLY_PHASE_11C_FINAL_REPORT.md)
- [Phase 11D — Performance, HUD & Polish](reports/FLOWLY_PHASE_11D_FINAL_REPORT.md)
- [Phase 11D.1 — Functional Recovery](reports/FLOWLY_PHASE_11D_1_FINAL_REPORT.md)
- [Phase 11D.2 — Final Foundation Stabilization](reports/FLOWLY_PHASE_11D_2_FINAL_REPORT.md)
- [Phase 13A — Yandex Provider 2.0](reports/FLOWLY_PHASE_13A_FINAL_REPORT.md)
- [Phase 13B — Rotor Session Engine 2.0](reports/FLOWLY_PHASE_13B_FINAL_REPORT.md)
- [Phase 13C — Wave Intelligence & Personalization](reports/FLOWLY_PHASE_13C_FINAL_REPORT.md)
- [Phase 13D — Wave UX & Seamless Continuation](reports/FLOWLY_PHASE_13D_FINAL_REPORT.md)
- [Phase 13D.1 — Wave Feedback & CPU Hotfix](reports/FLOWLY_PHASE_13D_1_FINAL_REPORT.md)
- [Phase 13D.2 — Atmosphere Final Polish & Classic Mode](reports/FLOWLY_PHASE_13D_2_FINAL_REPORT.md)
