# Предварительный аудит инфраструктуры Flowly Cloud (`FLOWLY_CLOUD_ARCHITECTURE_PLAN.md`)

**Дата:** 2026-12-15  
**Статус:** Предварительный архитектурный документ. Инфраструктура не развёртывается, платные сервисы не активируются, текущий объём iOS-разработки не расширяется.  
**Бюджетное ограничение:** Целевой бюджет **$0/мес** (free-tier сервисы, отсутствие обязательной подписки Flowly и рекламы, поддержка self-hosting).

---

## 1. Аудит текущих серверных и облачных компонентов

### 1.1. `relay/` — SoundCloud OAuth & Proxy Worker
- **Файлы:** `relay/soundcloud-oauth-worker.js` (323 строки), `relay/wrangler-sc.toml` (8 строк, привязка KV `SC_SESSIONS` `[REDACTED]`).
- **Реализованные эндпоинты:**
  - `GET /auth/start` (`soundcloud-oauth-worker.js:22-47`): PKCE (`S256`) через KV с TTL 180с, редирект на `https://secure.soundcloud.com/authorize`.
  - `GET /callback` (`50-78`): сохраняет `code` в KV.
  - `GET /session` (`81-178`): поллинг с клиента, обмен `code` + `code_verifier` + `SC_CLIENT_ID`/`SC_CLIENT_SECRET` (`[REDACTED]`) на токены и запрос `/me`.
  - `GET /refresh` (`181-223`): обновление `refresh_token`.
  - `ANY /sc-proxy?url=...` (`226-288`): проксирование API и HLS-аудио SoundCloud (`api.soundcloud.com`, `api-v2.soundcloud.com`, `*.sndcdn.com`, `*.soundcloud.cloud`) с пробросом `Range` и CORS.
- **Проблемы и ограничения:**
  1. Эндпоинты `/refresh` и `/sc-proxy` не имеют аутентификации клиента (открытый прокси для разрешённых доменов SoundCloud).
  2. Free-tier Cloudflare Workers ограничен **100 000 запросов/сутки** и **1 000 KV-записей/сутки** — активное проксирование мелких HLS-сегментов быстро исчерпает дневную квоту.
  3. Доступность доменов `*.workers.dev` из РФ нестабильна без собственного домена/маршрутизации.

### 1.2. `relay/` — Flowly Jam WebSocket Relay
- **Файлы:** `relay/server.mjs` (62 строки, Node.js `ws`), `relay/worker.js` (89 строк, Cloudflare Durable Objects `JamRoom`), `relay/wrangler.toml` (12 строк), `relay/README.md` (`package.json` отсутствует).
- **Протокол (`server.mjs:14-57`, `worker.js:16-68`):**
  - Метаданные-only релей без проксирования аудио; комнаты по `?room=<CODE>`.
  - Выдаёт `peerId` (`welcome`), рассылает `peer_joined` / `peer_left`, встроенный `clock_ping` → `clock_pong` для синхронизации времени, ретрансляция JSON-сообщений с инъекцией `_from`.
- **Ограничения:**
  1. На iOS **не используется** (нет UI и WebSocket-клиента Jam).
  2. `wrangler.toml:12` использует `new_classes = ["JamRoom"]` — классические Durable Objects требуют платного тарифа Workers (на бесплатном тарифе доступны только SQLite-backed DO при определённых ограничениях или нужен бесплатный Node/Deno VPS/PaaS).
  3. Отсутствует аутентификация комнаты, валидация payload и персистентность состояния очереди при отключении последнего участника.

### 1.3. Supabase — Flowly ID, профиль и друзья
- **Файл:** `ios/Flowly/Flowly/Flowly/App/FlowlyAccountService.swift` (строки `80-81`, проект `https://[REDACTED].supabase.co`, ключ `[REDACTED]`).
- **Реализовано:**
  - Auth (`/auth/v1/token`, `/auth/v1/signup`), профиль в `profiles` (`username`, `tag`, `avatar_url`, `role`, `is_beta`, `total_minutes`, `top_artists`, `now_playing`, `custom_color`, `custom_status`), чтение принятых друзей из `friendships` (`FlowlyAccountService.swift:187-355`).
  - Полная необязательность (graceful degradation): без входа приложение работает как «Гость» или с именем из Яндекс Музыки (`ProfileDrawerView.swift:110, 454`), статистика считается локально (`761-767`).
- **Выявленные дефекты/пробелы:**
  - Токены (`access_token`, `refresh_token`) хранятся в открытом `UserDefaults` (`83, 151-173`) вместо Keychain.
  - Нет обновления просроченного JWT перед `updateProfile`/`fetchFriends` (`263-355`).
  - `total_minutes`, `top_artists` и `now_playing` только читаются, но никогда не отправляются с iOS; нет UI управления заявками в друзья.
  - Free-tier Supabase: 500 MB БД, 50k MAU, **пауза проекта после 7 дней неактивности**.

### 1.4. Flowly Connect (LAN)
- **Файл:** `ios/Flowly/Flowly/Flowly/Connect/FlowlyConnectService.swift` (`30-107`).
- **Текущее состояние:** Локальный Bonjour (`_flowly-connect._tcp`) + нешифрованный `NWProtocolWebSocket` поверх TCP (`73-78`), односторонняя отправка команд (`play`, `next`, `toggle`) без чтения входящего состояния (`receiveMessage` отсутствует) и без `NSLocalNetworkUsageDescription` в `Info.plist`.

### 1.5. Подписки, планы и донаты
- В `ios/Flowly/Flowly/Flowly/UI/` **отсутствуют** StoreKit, paywall, платные подписки и реклама.
- `ProfileDrawerView.swift:159-185, 1032-1081` (`PlanStatusSheet`) — чисто информационный экран статуса Flowly ID (`roleBadge`: `Создатель`, `Админ`, `VIP`, `Тестер`, `Слушатель`) и подключения Яндекс Музыки.

---

## 2. Целевая архитектура Flowly Cloud ($0/мес, Local-First)

| Подсистема | Рекомендуемый стек ($0/мес) | Доступность из РФ | Graceful Degradation / Self-Hosting |
| :--- | :--- | :--- | :--- |
| **SoundCloud Provider 2.0** | Прямой клиентский PKCE/API + опциональный Cloudflare Worker только для auth-обмена/метаданных (без тяжелого HLS-прокси, или с user-supplied URL прокси) | Ограничена без прокси/собственного домена | При недоступности SoundCloud — скрытие провайдера без влияния на Яндекс/офлайн. Поддержка self-host `wrangler-sc.toml`. |
| **Flowly Jam 2.0** | Self-hostable `relay/server.mjs` (Docker/Node.js на бесплатном oracle/render/fly-аналоге или у пользователя) + опциональный Cloudflare Workers Free WebSocket/SQLite DO | Высокая на собственном домене / VPS в РФ/Европе | Локальное воспроизведение не зависит от Jam; при обрыве WS клиент играет локально. |
| **Flowly Connect 2.0** | LAN mDNS (`_flowly-connect._tcp`) + HMAC pairing PIN + двусторонний WS (`receiveMessage`) | 100% локально (Wi-Fi) | При отсутствии пиров — автооткат на `this-iphone`. |
| **Cloud Sync & Flowly ID** | Supabase Free Tier (с keep-alive cron или миграцией на self-hosted PocketBase/Supabase) | Обычно доступен (возможен DNS-троттлинг) | **Local-first:** очередь, лайки, оффсеты текстов (`UserLyricsOffsetStore`), статистика и пресеты EQ/AutoMix живут локально и синхронизируются асинхронно при наличии сети. |

---

## 3. Обязательные принципы безопасности и масштабирования

1. Все токены (Supabase JWT, Яндекс OAuth, SoundCloud OAuth) хранятся исключительно в `Keychain` (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`).
2. Любой Worker (`/sc-proxy`, `/refresh`) должен проверять подписанный клиентский токен / HMAC или ограничиваться OAuth-обменом без открытого CDN-ретранслятора.
3. Jam-комнаты должны получать случайный room token / HMAC-подпись хоста для управления очередью.
4. Все облачные функции (друзья, статистика в облаке, Jam, Sync) полностью опциональны — приложение остаётся на 100% функциональным в офлайне и без Flowly ID.
