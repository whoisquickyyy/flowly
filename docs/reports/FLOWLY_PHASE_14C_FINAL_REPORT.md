# Flowly — Phase 14C Final Report: Progressive Seek, Network Recovery, Adaptive Buffering & AutoMix Incoming Stream

- **Branch:** `ios-dev`
- **Phase 14B Checkpoint SHA (Accepted Preliminarily):** `890ebba`
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## Implemented Changes

1. **Progressive Seek Before `cache_committed` (`crates/flowly-core/src/progressive_stream.rs`, `track_cache.rs`, `lib.rs`, `AudioEngineManager.swift`, `PlayerStore.swift`)**
   - `StreamCacheWriter` exposes `tmp_path()` so `ProgressiveByteSource` reads already-downloaded bytes `[0..downloaded_end]` directly from disk with near-zero RAM overhead.
   - `ProgressiveByteSource` implements `Read + Seek + MediaSource`, supporting instant seeks inside `[0..downloaded_end]` and HTTP `Range: bytes=<start>-<end>` (`206 Partial Content`) 256 KB window fetches beyond `downloaded_end`, with fail-fast (`seek_probe_no_wait`) when `!accept_ranges`.
   - `ProgressiveStreamSession::seek_to_sec` dispatches `SeekMode::Accurate` to the Symphonia decoder thread, resets the decoder & `BoundedPcmRingBuffer`, and returns `actual_sec`. `AudioEngineManager.seek(to:)` pauses the render callback during seek, syncs `renderedFramesPtr` to `actual_sec`, and never jumps position if `accepted == false`.

2. **Network Recovery & Adaptive Buffering (`crates/flowly-core/src/progressive_stream.rs`, `lib.rs`)**
   - Added `StreamRecoveryProvider` (`YandexStreamRecovery` in `lib.rs`) so transient HTTP chunk errors or premature EOFs retry up to 3 times (`150ms`, `400ms`, `900ms` backoff, interruptible by `cancel_notify`), refreshing expired `403`/`410` URLs and resuming via `Range: bytes=<offset>-` without aborting `StreamCacheWriter`.
   - Adaptive buffering adjusts initial prebuffer (`7350` frames on fast TTFB vs `14700` frames when `ttfb_ms >= 300ms`) and doubles recovery prebuffer up to `max_frames / 2` on underruns.

3. **Early Lossless / Hi-Res Metadata Detection (`progressive_stream.rs`, `lib.rs`, `AudioEngineManager.swift`, `PlayerStore.swift`)**
   - Probed `track.codec_params` (`FLAC`/`ALAC`/`PCM`/`MP3`/`AAC`/`Vorbis`/`Opus`, `bit_depth`, `bitrate_kbps`, `is_lossless`) is populated in `FfiProgressiveStreamInfo` at playback start, enabling immediate `Lossless` / `Hi-Res Lossless` / `High Quality` / `Standard` badge display before download completes.

4. **Progressive Incoming Deck for AutoMix (`AudioEngineManager.swift`, `PlayerStore.swift`)**
   - `scheduleAutoMixTransition` and `prepareAndScheduleAutoMixV2` support an `AVAudioSourceNode` incoming deck (`initiallyPaused: true`, unpaused at handoff) when local preload is not ready, preserving Phase 13E DSP, Loudness Normalization, Silent Handoff protection, and clean `detachProgressiveDeck` on completion or cancel.

## Verification Results

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **112/112 passed**, including:
  - `progressive_stream::tests::progressive_seek_before_eof_via_http_range_and_early_metadata`
  - `progressive_stream::tests::network_drop_recovers_seamlessly_via_http_range_and_commits_cache`
  - `progressive_stream::tests::throttled_http_progressive_decode_and_c_abi_pull_before_eof`
  - `progressive_stream::tests::cancellation_and_network_error_leave_no_tmp_files_and_report_exact_state`
- **Consolidated iOS Build & Deploy (`./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `1m 34s` (`Rust Core: 39s`, `Xcode: 45s`, `Install: 8s`, `Launch: 1s`).
- **Physical Device Verification:** Pending user interactive verification on `iPhone 812` (Performance Lab UI redesign intentionally deferred to Phase 14D).
