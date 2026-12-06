<div align="center">

<img src="docs/icon.png" width="110" alt="flowly" />

# flowly

десктоп-плеер: яндекс музыка, soundcloud и локальные файлы в одном приложении

[![версия](https://img.shields.io/badge/версия-0.1.10-fa2d48?style=flat-square)](https://github.com/whoisquickyyy/flowly/releases)
[![статус](https://img.shields.io/badge/статус-бета-orange?style=flat-square)](https://github.com/whoisquickyyy/flowly/releases)
[![платформы](https://img.shields.io/badge/платформы-windows-lightgrey?style=flat-square)](#сборка)

[![tauri](https://img.shields.io/badge/tauri-2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app)
[![svelte](https://img.shields.io/badge/svelte-5-FF3E00?style=flat-square&logo=svelte&logoColor=white)](https://svelte.dev)
[![typescript](https://img.shields.io/badge/typescript-5-3178C6?style=flat-square&logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![rust](https://img.shields.io/badge/rust-stable-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org)

[![последний коммит](https://img.shields.io/github/last-commit/whoisquickyyy/flowly?style=flat-square&label=последний%20коммит)](https://github.com/whoisquickyyy/flowly/commits)
[![релиз](https://img.shields.io/github/v/release/whoisquickyyy/flowly?style=flat-square&label=релиз)](https://github.com/whoisquickyyy/flowly/releases)

</div>

<div align="center">

<table>
<tr>
<td width="50%"><img src="docs/screenshots/main.png" alt="главный экран" /></td>
<td width="50%"><img src="docs/screenshots/trends.png" alt="тренды" /></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/artist.png" alt="страница артиста" /></td>
<td width="50%"><img src="docs/screenshots/artist-tracks.png" alt="треки артиста" /></td>
</tr>
</table>

</div>

приложение общается с сервисами через собственное rust-ядро: интерфейс вызывает
tauri-команды, а звук идёт через локальный прокси с поддержкой диапазонных
запросов. состояние плеера живёт на этой же стороне и переносится между
запусками.

## что внутри

### волна и рекомендации

- бесконечная лента на ротор-протоколе яндекса с обратной связью: лайк, дизлайк
  и скип влияют на дальнейший подбор
- настройки потока приходят с сервера: «под занятие», «по характеру»,
  «под настроение», «по языку»
- локальные подборки поверх основной волны: deep cuts, свежие релизы,
  треки текущего артиста
- фильтр источников — слушать всё сразу или только один сервис

### тренды

- новинки, чарты, плейлисты, подборки и волны жанров — те же блоки, что у
  официального клиента
- блоки догружаются по мере прокрутки, страница не ждёт всего сразу
- карточка запускает альбом или плейлист целиком, имя артиста открывает его страницу

### слушать вместе

хост управляет треком, паузой и позицией — у остальных плеер повторяет его.
два способа связи на выбор:

- **свой сервер в окне** — поднимается одной кнопкой, гости входят по коду из
  шести слов, код копируется из плашки комнаты
- **прямое подключение** — хост открывает порт 7331, гости вводят его адрес
  вида `ip:7331`; работает через radmin vpn, zerotier, tailscale и любые
  туннели с общей подсетью

в обоих вариантах: общий старт после загрузки у всех, микс пересобирается из
вкусов участников, соединение аккуратно рвётся при выходе или удалении комнаты.

### обход цензуры

- трек есть в базе fckcensordata → вместо цензурной версии играет чистая
- подменяется и основной поток, и предзагрузка следующего трека
- переключение во время игры меняет версию на лету, позиция не сбрасывается
- в плеере видна плашка «с цензурой» / «без цензуры»
- для трека вне базы можно задать свой звук — ссылку или файл с диска

### ai-метки

- треки проверяются по базе slopless и помечаются красным «ai»
- метки видны в списках, плеере и на странице артиста
- по желанию такие треки дизлайкаются и пропускаются автоматически

### тексты песен

- три источника на выбор: lrclib, genius, яндекс; «авто» ищет по цепочке
  lrclib → genius
- переключение источника и подпись.origin прямо в панели
- караоке-заливка активной строки и точки в длинных инструментальных паузах
- клик по строке перематывает трек

### звук

- 10-полосный эквалайзер с пресетами
- нормализация громкости и 3d-сцена
- кроссфейд с авто-режимом: момент перехода подбирается по темпу и тональности
  пары треков (camelot), есть и ручной режим с выбором кривой

### прочее

- discord rich presence с обложкой и таймингом
- системный трей, сворачивание вместо закрытия, медиа-клавиши
- вкладка «тренды» живёт отдельной страницей и не грузит остальные

## экономия ресурсов

режим экономии (тумблер в шапке или в настройках) делает следующее:

- замораживает все css-анимации интерфейса
- убирает реактивные фоны, погодный слой и спектр
- выгружает скрытые вкладки и предзагрузку второго трека
- отключает кеш треков на диске

функционал при этом не режется: включил — слушаешь как обычно, просто тише по
ресурсам.

## внешний софт и данные

- [fckcensordata](https://github.com/hazzz895/fckcensordata) — карта цензурных
  треков и чистых версий
- [slopless](https://slopless.art) — оценки «нейросетевости» артистов и треков
- [lrclib](https://lrclib.net) — открытая база текстов
- [genius](https://genius.com) — тексты, недоступные в других источниках

каждый источник опционален: если он недоступен, плеер продолжает работать.

## сборка

### windows

нужны node 22+, rust stable; webview2 в windows 10/11 есть из коробки.

```bash
npm install
npm run tauri dev      # разработка
npm run tauri build    # релиз + установщики
```

### macOS

нужны node 22+, rust stable и xcode command line tools
(`xcode-select --install`).

разработка и обычная сборка:

```bash
npm install
npm run tauri dev      # разработка
npm run tauri build    # .app + .dmg под текущую архитектуру
```

универсальная сборка (apple silicon + intel в одном файле):

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run tauri build -- --target universal-apple-darwin
```

результат: `src-tauri/target/<архитектура>/release/bundle/macos/flowly.app`,
рядом в `bundle/dmg/` — `.dmg` для распространения.

сборка не подписана сертификатом apple developer, поэтому при первом запуске
gatekeeper предупредит: правый клик по flowly.app → «открыть», либо разрешить
в системных настройках → безопасность → «всё равно открыть».

готовые установщики обеих платформ лежат в
[releases](https://github.com/whoisquickyyy/flowly/releases/latest).

## что стоит учитывать

- работа строится на неофициальных интерфейсах яндекса и soundcloud: их не
  документируют, и они могут измениться без предупреждения
- для полного воспроизведения нужна своя подписка — приложение её не заменяет
- базы цензуры и ai-оценок собираются сообществом вручную, покрываются
  популярные треки, но не всё

## спасибо

- [aeviww/yandex-music-client](https://github.com/aeviww/yandex-music-client) —
  протокол «слушать вместе», схема обхода цензуры, ai-метки, источники текстов,
  идея восстановления сессии
- [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) — ротор-сессии
  волны, страница трендов, подход к предзагрузке
- [elytrya/mashiro-together](https://github.com/elytrya/mashiro-together) —
  релей для jam-комнат
- [hazzz895/fckcensordata](https://github.com/hazzz895/fckcensordata) — данные
  обхода цензуры
- [alexeyfv/slopless](https://github.com/alexeyfv/slopless) — база ai-артистов
- [lrclib](https://lrclib.net) — тексты
- [marshalx/yandex-music-api](https://github.com/marshalx/yandex-music-api) —
  документация по апи яндекса
