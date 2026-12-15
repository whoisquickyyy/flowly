<p align="center"><img src="docs/assets/banner.svg" alt="Flowly — Music is a feeling" width="100%"></p>

<p align="center"> <a href="README.md">Русский</a> · <b>English</b></p>

## Music is a feeling.

Flowly is a free music client with a shared Rust core and platform-specific interfaces. We are building a personal listening experience, smooth transitions and an expressive Atmosphere design.

## Features

| | |
|---|---|
| **My Wave** | Personalized Yandex Music recommendations; integration is being refined. |
| **AutoMix** | Smooth transitions and mix customization. |
| **Live Lyrics** | Line and word synchronization when data is available. |
| **Lossless** | FLAC when available from the provider. |
| **Atmosphere** | Dark colors, expressive artwork and motion. |
| **Offline** | Local playback of available downloads. |

Features vary by platform.

## Platforms

| Platform | Technology | Status |
|---|---|---|
| Desktop | Tauri · Svelte · Rust | Existing client; modernization planned |
| iOS | SwiftUI · AVAudioEngine · Rust | Active development |
| Android | Kotlin · Jetpack Compose · Rust | Planned |

## Download

[GitHub releases](https://github.com/whoisquickyyy/flowly/releases) · [iOS branch](https://github.com/whoisquickyyy/flowly/tree/ios-dev) · [Documentation](docs/README.md) · [Roadmap](docs/ROADMAP.md)

Build availability varies by platform. iOS requires an appropriate signing and installation method.

## Architecture

```text
Desktop (Tauri / Svelte)   iOS (SwiftUI)   Android (planned)
             \                 |                 /
                    Shared Rust Core
```

The shared core handles music service integration, networking, recommendations, lyrics and caching. Interfaces and audio engines are adapted to each platform.

## Roadmap

- [x] Initial Desktop client
- [x] iOS Atmosphere and Lyrics Engine V2
- [ ] Wave personalization verification and improvements
- [ ] AutoMix V2 and Mix Studio
- [ ] Desktop modernization
- [ ] Android
- [ ] Next-generation cloud sync, Jam and Connect

## Feedback

[Report a bug or suggest an idea](https://github.com/whoisquickyyy/flowly/issues). Include your platform, version and reproduction steps. Never publish tokens or personal data.

Flowly is an independent project, not an official Yandex client. Music access depends on provider terms and availability.

<p align="center"><b>flowly.</b> — Music is a feeling.</p>
