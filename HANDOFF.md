# Obsidian Desktop Handoff

## Architecture

- Tauri v2 desktop app: React + TypeScript + Vite frontend, Rust backend.
- Cargo workspace includes `src-tauri`, `obsidian-audio`, `obsidian-providers`, `obsidian-db`, and `obsidian-lyrics`.
- Audio uses a CPAL callback fed by an SPSC ring; decode/resampling and dual-deck mixing run on worker threads.
- SQLite uses bundled `rusqlite` and the v16 schema (10 tables, including `analysis_cache`). Queue checkpoint and progress are stored as atomic JSON files.

## Completed slices

- **M1–M6:** Desktop shell, local audio, DSP and dual-deck crossfade, provider waterfall, database/library/downloads, provider and metadata parity fixes.
- **M7a/b:** Queue context/session/checkpoint models and a runtime `QueueManager` with next/previous, shuffle/repeat, queue insertion, reorder/remove/jump, persistence, and Windows SMTC transport routing.
- **M7c:** `TrackNormalizer` and `RecommendationProfile` parity in `obsidian-db`.
- **M7d integration:** Tauri radio startup and continuation use `RecommendationProfile` to rank provider search results. The UI has live queue state, collection playback, add/play-next, jump/reorder/remove, shuffle/repeat, and transport controls. Radio refills when fewer than two upcoming tracks remain. Startup reopens the checkpointed current queue entry and restores saved playback position.
- **M8a:** Automix analysis models, transition policy and planner are present. `ECHO_RIDE` remains disabled.
- **M8b (analysis cache):** Added SQLite-backed per-track `TrackAnalysis` persistence (`analysis_cache`) and Tauri cache/get commands, with validation for ready analysis and matching track IDs.
- **M8c (TrackAnalyzer synthesis & TransitionScheduler):** Ported Android's deterministic `synthesize_analysis` (`TrackAnalyzer.kt` parity) into `obsidian-audio::automix::analysis`, registered `TransitionScheduler`, and spawned `transition_scheduler_loop` in `src-tauri` with SQLite cache-or-synthesize fallback, offline/local-first standby preparation, SMTC/history updates, and post-transition radio refill.
- **M9a–M9c:** Unified lyrics models/parsers, provider repository (8/16 sources) and Tauri IPC, plus React lyrics UI with `AnchorClock`, line lookup, word progress, seek and source selection.
- **M10a:** Query-intent ranking, cross-provider deduplication and richer YouTube search metadata.
- **M10b:** Added stale-response guards, a 12-query LRU result cache, debounced search suggestions, spell correction/top match presentation, and individual search-history removal.
- **M10c:** Added All/Songs/Videos/Albums/Artists/Playlists filters and continuation-token pagination through YouTube Music. Album/artist/playlist result rows are identified and shown; opening those catalog entities is still future work. Other providers contribute to All and Songs results.
- **M11 (Audio & DSP epic):** Implemented real DSP `TrackAnalyzer` (`automix/analyzer.rs`: STFT onset-flux BPM/beat grid, Krumhansl-Schmuckler key, 0.5 s energy/low-energy curves, vocal mask, gated -14 LUFS loudness normalization wired through `DspParameters` -> `LoudnessProcessor`), Android JadOO DSP suite (`dsp/jadoo.rs`: ISO 226:2003 29-freq loudness contour, SBC 15-band curve + HF crest compressor, 4-band MBC, Pultec AnalogBass + tube warmth, `DbfbMode`, `HdrMode`, and `SurroundMode::{Off, Traditional, Front, Wide}`), pure-Rust FLAC probe/verify/encode (`flac.rs`), WASAPI Exclusive output switching + Windows Spatial Sound/Dolby/DTS detection (`wasapi_exclusive.rs`), Opus decoding via `FfmpegPipe` fallback + YouTube Opus unlock (`set_opus_streams_enabled`), and 12 new Tauri IPC commands. Verified with `cargo test --workspace` (108 passed, 0 failed, 0 warnings).
- **M11b (JadOO DSP & Output UI):** Added `src/AudioDspPanel.tsx` wired into `src/App.tsx` and `src/styles.css` exposing Shared/WASAPI Exclusive output switching, default endpoint info, Opus status badge, Dolby Atmos / DTS / Windows Spatial Sound badges, Surround (`Off|Traditional|Front|Wide`), DBFB, HDR, ISO 226:2003 loudness contour sliders, SBC conditioning, 4-band MBC, AnalogBass/Pultec + tube warmth rack, loudness normalization gain slider, and Reset DSP. Verified with `npm run build` (`tsc -b && vite build`, 1.74 s).
- **M12 (WebView2 Auth Bridges):** Added `src-tauri/src/auth_bridge.rs` and `src/AuthBridgePanel.tsx` wired into `src-tauri/src/lib.rs`, `src/App.tsx`, and `src/styles.css` for Spotify `sp_dc` token harvesting (+ client token minting), Monochrome Cloudflare Turnstile verification (rebuilding the active `ProviderState` resolver), and YouTube BotGuard `PoToken` minting (JNN Create probe, 15-min / 64-entry cache, and manual override). All three bridges communicate through intercepted `https://obsidian.auth.local/...` navigations with zero third-party Tauri IPC privileges. Verified with `npm run build` (2.25 s) and `cargo test --workspace` (109 passed, 0 failed, 0 warnings).
- **M12a (Auth Persistence & Live PoToken):** Persisted Spotify `sp_dc`, Monochrome Turnstile session, and manual YouTube `PoToken` atomically to `auth_state.json` with startup restore and live `obsidian_providers::set_youtube_po_token(...)` sync across `youtube.rs`, `auth_bridge.rs`, and `lib.rs`.
- **M12b (FLAC Cache, Download Verification & UI):** Ported Android's `FlacCacheManager.kt` to `crates/obsidian-audio/src/flac_cache.rs` (2 GB / 30-day LRU, 16/24-bit naming, v3 format purge, `flac_probe_format` gate before atomic promote), wired `flac_verify_file` into `.flac` downloads in `src-tauri/src/lib.rs`, added `get_flac_cache_stats` / `trim_flac_cache` / `clear_flac_cache` IPC commands, and exposed cache bar + `Verify FLAC` badges in `src/App.tsx`. Verified: `npm run build` (3.35 s) and `cargo test --workspace` (114 passed, 0 failed, 0 warnings).
- **M12c (Output Policy, Route Classification & Codec Hints):** Ported Android's `AudioRouting.kt`, `AudioOutputPolicy.kt`, `AudioOutputStatus.kt`, and `DeviceCodecs.kt` (Dolby Atmos probe + Windows endpoint Bluetooth codec hint inference) into `crates/obsidian-audio/src/output_policy.rs`, added `route_kind` to `AudioOutputDeviceInfo`, added `get_audio_output_policy_status` IPC command, and wired live route/encoding/bit-perfect chips in `src/AudioDspPanel.tsx`. Verified: `npm run build` (2.62 s) and `cargo test --workspace` (117 passed, 0 failed, 0 warnings).
- **M12d (DSP Profiles, Saved EQ Presets & Backup/PEQ Codecs):** Ported Android's `SavedEqPreset.kt`, `DeviceType.kt` (exact 15-band correction curves, bass/treble extension ranges, crossfeed factors), `PeqBandCodec.kt` (Android-compatible pipe/comma codec with legacy 8-to-16 band padding), `SessionState.kt`, and `BackupCodec.kt` (`formatVersion: 1` JSON) into `crates/obsidian-audio/src/dsp/profiles.rs`, persisted atomically to `dsp_profiles.json` with 6 Tauri IPC commands and the Device Profile / EQ Presets / JSON Backup rack in `src/AudioDspPanel.tsx`. Verified: `npm run build` (1.58 s) and `cargo test --workspace` (120 passed, 0 failed, 0 warnings).
- **M12e (Background TrackAnalyzer):** Added `spawn_background_analysis` in `src-tauri/src/lib.rs` to auto-trigger real DSP `analyze_file` on completed downloads and local `play_file` calls (upgrading `analysis_cache` from synthesized metadata to real STFT BPM/key/vocal/energy/LUFS and applying gated -14 LUFS normalization automatically on local playback). Verified: `cargo test --workspace` (120 passed, 0 failed, 0 warnings).
- **M12f (Sleep Timer):** Added `SleepTimerState` (`AtomicU64` generation + `ends_at_ms`), `get_sleep_timer_status`, and `set_sleep_timer(minutes)` (0 cancels, clamped 1–720 min, auto-pauses `AudioEngine` and emits `sleep-timer-expired`) in `src-tauri/src/lib.rs`, plus live countdown controls (`Off / 15m / 30m / 60m`) in `src/App.tsx`. Verified: `npm run build` (2.84 s) and `cargo test --workspace` (120 passed, 0 failed, 0 warnings).
- **M12g (NerdStats):** Ported Android's `NerdStats.kt` to `crates/obsidian-providers/src/nerd_stats.rs` (quality tier classification, PCM data rate, thread-safe `NerdStatsState`), added `get_nerd_stats` IPC command in `src-tauri/src/lib.rs`, and wired the live telemetry strip in `src/AudioDspPanel.tsx`. Verified: `npm run build` (2.58 s) and `cargo test --workspace` passed (122 tests).
- **M12h (YouTube Login Bridge & Remote Library Diagnostics):** Ported Android's `YouTubeLoginDialog.kt` into `src-tauri/src/auth_bridge.rs` (isolated WebView2 login window + manual `SAPISID` cookie fallback, persisted to `auth_state.json`, exposed in `src/AuthBridgePanel.tsx`) and `RemoteLibraryTester.kt` into `crates/obsidian-providers/src/remote_tester.rs` (WebDAV `PROPFIND Depth: 0`, SMB 445/139 probe, `AddonProvider::detect()`, exposed in `src/SourcesPanel.tsx`). Verified: `npm run build` (951 ms) and `cargo test --workspace` (124 passed, 0 failed; unreachable `207` arm cleaned up).

## Remaining work

- Radio currently uses provider search as its candidate pool; there is no dedicated recommendation endpoint or persisted affinity history.
- Opening album/artist/playlist browse results and adding richer suggestion entity previews remain open.
- remaining 8 lyrics providers, Spotify metadata/Canvas, Home shelves, the full OLED glass UI + WebGL/WGSL shaders, release CSP hardening, and cross-platform media controls remain open.
- External provider endpoints and anti-bot/session behavior can change independently of the desktop code.

## Relevant paths

- `crates/obsidian-audio/src/`: decoder (incl. Opus `FfmpegPipe`), engine (Shared/WASAPI Exclusive), DSP (`eq`, `jadoo`, `loudness`, `spatial`, `transition`), `flac`, `wasapi_exclusive`, downloads, and automix (`analysis`, `analyzer`, `policy`, `planner`).
- `crates/obsidian-providers/src/`: provider models, resolver, ranking and provider implementations.
- `crates/obsidian-db/src/`: schema, repository, checkpoint, queue manager, normalizer and recommendation profile.
- `crates/obsidian-lyrics/src/`: lyrics models, parsers, clock, lookup and providers.
- `src-tauri/src/lib.rs`: Tauri IPC, playback, automix scheduler, queue/radio integration, downloads and Windows SMTC.
- `src/App.tsx`, `src/LyricsPanel.tsx`, `src/styles.css`: search, queue, player, library and lyrics UI.

## Next work

1. Exercise queue/radio UI, startup resume, and automatic `TransitionScheduler` crossfades in the running app.
2. Add browse actions for album/artist/playlist search entities and Home shelves.
3. Port remaining lyrics providers, Spotify Canvas, full OLED glass UI + WebGL/WGSL shaders, and release hardening (CSP, icons, URI handler).
