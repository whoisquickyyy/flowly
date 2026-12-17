# Flowly Phase 14J — Final Report: FLAC Probe & Handoff Reliability

- **Branch:** `ios-dev` (preserving Phase 14I checkpoint `7f74f8a`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Input Trace Analyzed:** `flowly_perf_full.json`

## 1. Confirmed Findings from `flowly_perf_full.json` & Root Causes

1. **Cold FLAC Probe Delay (`614.7 / 2373.4 / 2738.8 ms` at `TTFB 148–195 ms`):**
   - `ProgressiveByteSource::read` in [progressive_stream.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/progressive_stream.rs) only used HTTP `Range` when `seek_probe_no_wait == true`. When Symphonia's `FlacReader` skipped large embedded metadata blocks (`PICTURE` album art) during initial `probe()`, `Seek::seek` advanced `read_pos` past `downloaded_end`, and `Read::read` blocked in `cvar.wait(g)` waiting for the entire skipped region to download sequentially.
2. **4/5 AutoMix Transitions Cancelled (`Incoming progressive stream not PCM-ready (state=0)`):**
   - [makeProgressiveStream](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift#L454-L495) initialized `stateCodePtr` to `0` (`Buffering`), and while `pausedPtr == 1` (scheduled AutoMix), the `AVAudioSourceNode` render callback returned early before calling `flowly_stream_pull_pcm`. Thus `stateCodePtr` stayed `0` even though Rust `start_progressive_stream` only returns `FfiProgressiveStreamInfo` after `StreamState::Ready | Eof`.
   - Those cancelled transitions triggered `onApproachingEnd` -> `playNext(useCrossfade: true)`, which still carried a stale `progressiveFallbackReason = useCrossfade ? "use_crossfade" : ...` at `PlayerStore.swift:1882`.
3. **Zeroed Handoff/Seek Diagnostics & Stale `buildIdentifier`:**
   - `buildIdentifier` was hardcoded to `"1.0 (1) • Phase 14D"`, `handoffGapMs` was hardcoded `0`, and `AVAudioFile` seeks did not update `HandoffAndSeekDiagnosticsSnapshot`.

## 2. Implemented Fixes
- [progressive_stream.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/progressive_stream.rs): Set `MetadataOptions { limit_metadata_bytes: 64 KB, limit_visual_bytes: 0 }` and enabled `256 KB` HTTP `Range` (`206 Partial Content`) fetching in `ProgressiveByteSource::read` when `read_pos >= downloaded_end + 32 KB` with `accept_ranges` + `recovery` (falling back safely to `cvar.wait` if Range fails).
- [AudioEngineManager.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift): Initialized `stateCodePtr` to `1` (`Ready`), checked only error/cancelled states (`2 / 4 / 5`) before handoff, measured actual `handoffGapMs` from unpause to first rendered progressive frame, and recorded `HandoffAndSeekDiagnosticsSnapshot` for both `AVAudioFile` and progressive seeks.
- [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift), [build.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/build.rs), [lib.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/lib.rs), [PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift): Removed `use_crossfade` fallback labeling and exposed `core_build_id()` (`0.1.0-<git_sha>`) in `buildIdentifier` (`Phase 14J • rust:<coreBuildId>`).

## 3. Verification
- **Rust Unit Tests:** Added `large_metadata_skip_uses_http_range_instead_of_blocking_probe` in [progressive_stream.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/progressive_stream.rs). Ran `cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`: **118 passed, 0 failed** (`2.21s`).
- **Consolidated Rust + iOS Build & Deploy:** With `9.3Gi` free on `/`, `./scripts/dev-ios.sh -j 2` rebuilt `flowly-core` (`41s`), updated UniFFI Swift bindings + `FlowlyCore.xcframework`, built Xcode (`44s`, `** BUILD SUCCEEDED **`), installed (`7s`), and launched on `iPhone 812` (`1m 34s` total).
