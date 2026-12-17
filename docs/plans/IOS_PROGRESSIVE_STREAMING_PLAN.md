# Flowly iOS — Progressive Streaming Plan

**Status:** Planned (implementation NOT started; requires separate task).  
**Baseline:** `ios-dev` after Playback Reliability acceptance (`6/6` on `iPhone 812`), preserving `AVAudioEngineManager` Dual-Deck DSP, AutoMix 2.0, Loudness Normalization, UNCUT, and `AudioCacheV2`.

---

## 1. Problem Statement
Currently `FlowlyCore.resolve_and_cache_track_detailed` downloads 100% of a cold audio file into `AudioCacheV2` (`stream_response_to_cache`) before `AVAudioFile(forReading:)` can open it and start `AVAudioPlayerNode`. On large Lossless FLAC files (25–50 MB) or slower mobile connections, this download duration dominates Time-to-First-Audio even after DNS/HTTP optimizations.

## 2. Architecture Principles
1. **No rewrite of `AudioEngineManager`:** Preserve Deck A/B `AVAudioEngine`, `AVAudioUnitTimePitch`, `AVAudioUnitVarispeed`, `AVAudioUnitEQ`, sample-accurate AutoMix 2.0 scheduling, and `Silent Handoff` watchdog.
2. **Reuse portable Rust Core components (`crates/flowly-core`):**
   - `track_cache::AudioCacheV2` + `StreamCacheWriter` (already ported in `99b7d4a`) for atomic `.tmp` tee-writing, 4 KB format detection (`mp3`, `flac`, `m4a`, `ogg`, `wav`), and ref-counted `protect_path` / `unprotect_path`.
   - `providers::yandex::YandexMusicProvider` (`resolve_playback_url`, `resolve_cache`, `send_prepared_post`).
3. **Dual-path playback:**
   - **Cache hit / Offline / Preloaded:** Instant local `AVAudioFile` path (0 ms network wait).
   - **Cold stream:** Start playback from initial buffered frames/chunks while streaming the remainder to `StreamCacheWriter` in background, then commit atomically to `AudioCacheV2` and trigger `TrackAnalyzer` (`AnalysisV2`) on commit.

## 3. Target Implementation Design (2 Options, Prefer Native Progressive Buffer)
### Option A — Local Loopback HTTP Range Proxy (Zero `AVAudioFile` rewrite, or `AVURLAsset` + `AVAudioPlayerNode` PCM feeder)
- **Preferred for `AVAudioEngine` compatibility:** Rust/Swift `StreamingAudioFeeder` (`symphonia` in `flowly-core`, already in `Cargo.toml`!) or `AudioFileStreamOpen` (`AudioToolbox`) decodes incoming HTTP chunks incrementally into `AVAudioPCMBuffer`s and schedules them directly on `AVAudioPlayerNode` (`scheduleBuffer`), while teeing raw bytes to `AudioCacheV2::begin_stream_write`.
- **Startup threshold:** Buffer ~128–256 KB (or ~1.5s of decoded audio) before calling `playerNode.play()`, targeting **< 400–700 ms** Time-to-First-Audio even on 40 MB FLAC.
- **Seek & AutoMix handoff:**
  - Seek within already-downloaded range uses local `.tmp` / decoded offset; seek beyond downloaded tail uses HTTP `Range: bytes=...` or waits for progressive buffer.
  - Once `StreamCacheWriter::commit()` finishes, `AudioCacheV2` holds the complete file for `TrackAnalyzer` (`AnalysisV2`), `MusicIndex`, and future instant playback.
  - If `AnalysisV2` is not yet cached for a cold stream, AutoMix uses cached/safe fallback until `onTrackCached` triggers background analysis.

## 4. Safety & Constraints
- **Cancellation & Generation Guards:** Abort `StreamCacheWriter` cleanly on rapid track switch / `trackLoadGeneration` change (never committing partial `.tmp` files to `AudioCacheV2`).
- **UNCUT Isolation:** Preserve `effectiveAnalysisKey` and `cleanId` cache keys so progressive streams never mix original and UNCUT versions.
- **Eco / Thermal:** Bound ring buffer memory (< 4 MB per active stream) for 4 GB RAM (`iPhone 12`).

## 5. Acceptance Criteria (Future Phase)
1. Cold FLAC & MP3 Time-to-First-Audio < 700 ms on normal Wi-Fi/LTE.
2. Zero `.tmp` leaks on rapid track switching or network drop.
3. Seamless AutoMix transitions & `AnalysisV2` completion after `StreamCacheWriter::commit()`.
4. `Performance Lab → Network Diagnostics` reports `ttfb`, `initialBufferMs`, and `timeToFirstAudioMs`.
