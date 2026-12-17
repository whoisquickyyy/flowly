# Flowly iOS — Progressive Streaming Plan (Phase 14A+)

**Status:** Phase 14A (Rust Core Foundation) in progress; iOS playback path & Phase 13E DSP untouched.  
**Reference:** Portable `flowly-audio` design (`7a435ce`, note: Desktop branch not on `origin`, adapted directly onto `crates/flowly-core` `symphonia` + `AudioCacheV2` + `reqwest`).

---

## 1. Problem Statement
Currently `FlowlyCore.resolve_and_cache_track_detailed` downloads 100% of a cold audio file into `AudioCacheV2` (`stream_response_to_cache`) before `AVAudioFile(forReading:)` can open it and start `AVAudioPlayerNode`. On large Lossless FLAC files (25–50 MB), full download dominates Time-to-First-Audio.

## 2. Architecture (Phase 14A → 14B)
1. **Phase 14A — Rust Core Progressive Engine (`crates/flowly-core/src/progressive_stream.rs`):**
   - **HTTP Progressive Source:** Streams `reqwest::Response::chunk()` into `ProgressiveByteSource` (`symphonia::core::io::MediaSource`).
   - **Parallel Cache Tee (`AudioCacheV2::begin_stream_write`):** Writes original bytes to `.tmp` in parallel; calls `commit()` atomically on EOF (preserving `account_scope`, `quality`, UNCUT `cleanId`, UGC, and triggering `AnalysisV2`), and `abort()` on cancellation/error/generation mismatch (zero `.tmp` leaks).
   - **Incremental Symphonia Decoder:** Probes & decodes MP3/FLAC/M4A/OGG/WAV incrementally into interleaved `f32` frames.
   - **Bounded PCM Ring Buffer:** Fixed-cap circular buffer (~4s stereo f32, ~1.4 MB) with producer backpressure and explicit `StreamState` (`Buffering`, `Ready`, `UnderrunRecovering`, `Eof`, `NetworkError`, `Cancelled`).
   - **Generation Guards & Backpressure:** Every producer/decoder step checks `generation`; encoded byte buffer is also bounded (1 MB) so slow playback never grows RAM.
2. **Phase 14B — `AVAudioEngine` + Portable Per-Deck DSP Integration (Future Phase):**
   - **Zero per-sample UniFFI overhead:** `AVAudioSourceNode` render callback pulls `N` frames (e.g. 512–1024 frames) per render cycle via C-ABI / lock-free `try_read_pcm_block` pointer, never crossing UniFFI per sample.
   - **Per-deck Portable DSP Hook:** `PortableDeckDspHook` processes interleaved blocks in-place inside Rust (sharing curves from `transition_planner::offline_render`), allowing gradual replacement of platform DSP without duplicating musical logic.
   - **Preserve Phase 13E:** Existing `AVAudioFile` + Dual-Deck `AVAudioEngine` path remains active for cached/offline/preloaded tracks and AutoMix 2.0 until Phase 14B verification passes.

## 3. Acceptance Criteria
- **Phase 14A:** Throttled HTTP source yields decoded PCM frames well before full MP3/FLAC download completes; bounded memory under backpressure; clean recovery from temporary buffer underrun; distinct `Buffering` / `EOF` / `NetworkError` / `Cancelled` states; zero `.tmp` leaks.
- **Phase 14B (Future):** Cold FLAC/MP3 Time-to-First-Audio < 700 ms on `iPhone 812` with seamless AutoMix & `AnalysisV2`.
