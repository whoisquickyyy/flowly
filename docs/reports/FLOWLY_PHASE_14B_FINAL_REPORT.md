# Flowly — Phase 14B Final Report: Progressive Streaming Playback Integration

- **Branch:** `ios-dev`
- **Phase 14A Baseline SHA:** `3f6ae53`
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## Implemented Changes

1. **Lock-Free SPSC Ring Buffer & C ABI (`crates/flowly-core/src/progressive_stream.rs`, `crates/flowly-core/src/lib.rs`)**
   - Replaced mutex-guarded ring buffer with a lock-free SPSC `Box<[AtomicU32]>` ring (`read_deinterleaved_rt`).
   - Exported `#[no_mangle] pub unsafe extern "C" fn flowly_stream_pull_pcm(...) -> bool` for zero-allocation, zero-lock, zero-UniFFI audio render callbacks.
   - Added UniFFI session lifecycle APIs on `FlowlyCore`: `start_progressive_stream`, `progressive_stream_metrics`, `cancel_progressive_stream`, `release_progressive_stream` (`FfiProgressiveStreamInfo`, `FfiProgressiveStreamMetrics`).

2. **AVAudioEngine Progressive Source (`ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift`)**
   - Added `deckInputMixerA` / `deckInputMixerB` so `AVAudioSourceNode` attaches cleanly alongside `deckA` / `deckB` into the existing per-deck DSP chain (`deckEq -> varispeed -> pitch -> mixer`), preserving Phase 13E DSP, AutoMix, and Loudness Normalization without double application.
   - Implemented `playProgressiveStream(...)` with a strictly lock-free `AVAudioSourceNode` render block calling `flowly_stream_pull_pcm`, zero-filling on pause/underrun, and advancing `renderedFramesPtr` only for actual frames written (`AudioClock` never advances on underrun).
   - Added `detachProgressiveDeck(_:)` (releasing the Rust handle only after `engine.detach(sourceNode)`), pause/resume, EOF detection on main-thread `updatePlaybackPosition()`, `scheduleAutoMixTransition` clock support for streaming outgoing decks, and safe `seek(to:)` (no-op before `cache_committed`, seamless `AVAudioFile` switch once `cachedURL` is committed).

3. **PlayerStore & Diagnostics (`PlayerStore.swift`, `PerformanceCoordinator.swift`, `PerformanceLabView.swift`)**
   - Added persisted `progressiveStreamingEnabled` toggle (default `true`) for cold network streams (`!useCrossfade`), keeping cached/offline/preloaded tracks on `AVAudioFile`.
   - Preserved UNCUT (`cleanId` + fallback), `AudioCacheV2` atomic commit, and `AnalysisV2` (`TrackAnalyzer.shared.analyze` triggered automatically once `cache_committed == true`).
   - Added `ProgressiveStreamDiagnosticsSnapshot` (`playbackPath`, `initialBufferMs`, `actualTtfaMs`, `bufferFillMs`, `underrunCount`, `renderedFrames`, `cacheCompleted`) in `PerformanceCoordinator` and `PerformanceLabView`.

## Verification Results

- **Rust Unit Tests:** `cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib` — **110/110 passed** (including `throttled_http_progressive_decode_and_c_abi_pull_before_eof` and `cancellation_and_network_error_leave_no_tmp_files_and_report_exact_state`).
- **iOS Consolidated Build & Deploy (`./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` (Xcode: 48s, Install: 8s, Launch: 1s).
- **Physical Device Verification:** Pending user testing on `iPhone 812`.

## Remaining Limitations

- **Seeking During Uncommitted Stream:** Seeking while a cold progressive stream is still downloading (`cache_committed == false`) is a safe no-op; once `cache_committed == true`, `seek(to:)` switches seamlessly to `AVAudioFile` at the requested timestamp.
- **Cold-Start Lossless Badge:** Displays `Standard` while streaming until `cache_committed == true`, then inspects the committed file and updates `AudioStreamDetails` / `activeAudioBadge` (e.g., `Lossless` / `Hi-Res Lossless`).
