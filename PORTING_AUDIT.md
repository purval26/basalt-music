# Obsidian Desktop Deep Porting Audit

**Audit basis:** current `obsidian-desktop` working tree, including the queue/radio integration described below; Markdown references `../ARCHITECTURE_REPORT.md`, `../PORTING_LEDGER.md`, and `HANDOFF.md`. Focused Rust tests/checks and the frontend build passed; the UI has not been exercised interactively here. `DONE` means implemented in this desktop tree, not full Android parity or verification on every OS.

## Markdown reviewed first

| Document | Role and audit notes |
| --- | --- |
| [`HANDOFF.md`](HANDOFF.md) | Updated handoff through M10c, including queue/radio integration, search coverage, and remaining playback resume work. |
| [`../ARCHITECTURE_REPORT.md`](../ARCHITECTURE_REPORT.md) | Android behavior specification: provider waterfall, DSP, crossfade, DB, lyrics, UI, and Android-to-Windows constraints. Used as the parity target, not as proof of desktop implementation. |
| [`../PORTING_LEDGER.md`](../PORTING_LEDGER.md) | 328-file Android source ledger. Its Android coverage counts are useful inventory, but its desktop bug list is partly stale: code inspection shows several listed issues fixed and some still open. |
| `../reference-android/README.md` | Confirms Android app scope, GPL-3.0, and Android-specific build assumptions. |
| `../reference-android/SECURITY.md` | Android security policy only; does not define desktop credential storage. |
| `../reference-android/THIRD_PARTY_LICENSES.md` | Android dependency/license inventory; desktop dependencies and notices still need their own release review. |
| `../reference-android/CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `MAINTAINERS.md` | Repository contribution/community documents; no desktop implementation requirements found. |

## Overall status

| Slice | Status | Portability | What is present / what remains |
| --- | --- | --- | --- |
| M1 shell and lifecycle | **DONE, Windows-focused** | Tauri UI portable; tray/window behavior host-dependent | Dark shell, dynamically recreated single main window, tray actions, single-instance plugin, dev logs. Verify tray and lifecycle on each supported OS; current media controls are Windows-only. |
| M2 local audio | **DONE, needs broader device verification** | Rust audio core mostly portable; CPAL devices/format selection host-dependent | Symphonia decode, seek, resampling, SPSC output, playback clock and IPC. No decode work should run in CPAL callback. |
| M3 DSP and dual deck | **PARTIAL** | DSP math portable; realtime behavior/device dependent | EQ, spatial, transition filters, loudness, local/remote dual deck and controls exist. User-reported crackling remains unconfirmed after the last ring-full fix; no clean listening verification is recorded here. Some Android DSP behavior/constants differ (details below). |
| M4 provider waterfall | **PARTIAL** | Protocol logic portable; service endpoints/anti-bot behavior unstable | Addon, Monochrome, JioSaavn, YouTube search/resolve/probes exist. Provider availability is not guaranteed; remote stream support is format-limited and Android parity is incomplete. |
| M5 database/library/downloads | **PARTIAL** | SQLite and core Rust portable; default paths are OS-specific | Nine-table schema, repo CRUD, downloads, history, tabs, and persisted queue snapshots. Startup now reopens the saved current queue entry and applies its saved position after duration metadata is available; runtime coverage and migrations remain open. |
| M6 parity fixes | **PARTIAL** | Mixed | Metadata/auth/provider/download fixes are present, but minimal UI, incomplete security/session handling, and missing Android product subsystems remain. |
| M7 queue/radio | **BUILD VERIFIED, runtime verification pending** | Queue and recommendation logic portable; playback integration depends on providers/audio | Runtime `QueueManager` and queue IPC are wired to App.tsx. Tauri starts radio, ranks provider search results with `RecommendationProfile`, and refills when fewer than two upcoming entries remain. Dedicated recommendation APIs remain open. |
| M8 automix | **PARTIAL** | Policy/planning portable; audio timing needs runtime verification | Analysis models, transition policy and planner exist. M8b adds SQLite-backed analysis cache and Tauri get/set IPC. The app has no analysis producer or cached production pairs yet, so automatic transition scheduling cannot be triggered from real data. |
| M9 lyrics | **IMPLEMENTED, provider behavior service-dependent** | Parsers/UI portable; remote providers unstable | Unified parsers/models, provider repository and IPC, plus React lyrics view, clock and seeking are present. |
| M10 search | **IMPLEMENTED, entity browsing partial** | Search logic portable; YouTube Music endpoints remain service-dependent | M10a ranking/dedup and YouTube metadata; M10b stale guards, 12-entry LRU, suggestions, spell correction/top match and history removal; M10c six filters and continuation pagination. Album/artist/playlist items render but do not open yet. |

## Desktop source tree, file by file / slice by slice

### Workspace and app shell

| Files | Status | Portability and findings |
| --- | --- | --- |
| `Cargo.toml`, `Cargo.lock` | **DONE** | Cargo workspace is portable in structure. Dev-only optimization overrides target audio DSP crates. Lockfile makes dependency versions reproducible; native build prerequisites still vary by OS. |
| `package.json`, `package-lock.json`, `tsconfig.json`, `vite.config.ts`, `index.html` | **DONE** | Standard React/Vite/TypeScript web layer; portable to Tauri WebViews. `npm run build` is the frontend build path. |
| `src-tauri/Cargo.toml`, `build.rs`, `main.rs` | **DONE, Windows-specific features** | Tauri app entry and crate links are portable. `smtc-tokio` is gated to Windows; audio device and tray behavior require platform checks. |
| `src-tauri/tauri.conf.json`, `capabilities/default.json`, `icons/*`, `icon.png` | **PARTIAL** | App config and capability exist, but CSP is `null` and release hardening is incomplete. Current bundle config points at a PNG; executable installer outputs and icon coverage were not checked in this audit. |
| `src-tauri/src/lib.rs` | **PARTIAL, central integration point** | IPC, provider state, audio engine, library/download commands, tray lifecycle, logging, Windows SMTC, queue navigation and radio continuation are connected. Startup reopens the saved current entry and restores position once duration metadata is available; failures are logged and the queue remains restored. |
| `src/App.tsx`, `src/main.tsx`, `src/styles.css` | **PARTIAL product UI** | Search/playback/DSP/provider/library/history/downloads/lyrics and live queue controls are connected. Queue supports navigation, shuffle/repeat, jump, reorder, removal, add and play-next. Full glass UI and remaining search UX are open. |

### Audio crate (`crates/obsidian-audio`)

| Files | Status | Portability and findings |
| --- | --- | --- |
| `Cargo.toml`, `src/lib.rs`, `src/processor.rs` | **DONE** | Exposes decoder, engine, DSP, state, download, and processor interfaces. `cpal` is cross-platform, but actual device backend/output formats are host-specific. No Symphonia Opus decoder feature is configured. |
| `src/decoder.rs` | **DONE for configured formats** | Local and buffered/progressive remote Symphonia decode, metadata, seek, and cleanup. Opus/WebM audio is unsupported with current features; user reports focused on AAC remote YouTube. |
| `src/download.rs` | **PARTIAL** | Shared bounded/progressive HTTP downloader, cancellation/progress and temp-file cleanup. HTTP range quirks are handled with retries/fallback, but URL/provider-specific behavior and content validation remain operational risks. |
| `src/engine.rs` | **PARTIAL / highest playback risk** | Worker-driven decode/resample/mix, SPSC ring, volume/seek, active and standby decks, crossfade controls, and generation-tagged stale queue rejection are present. The callback path is intentionally small and lock-free. Current ring-full logic avoids advancing a sample twice. Crackling was reported for all styles; latest fix has no user-confirmed listening result, so clean playback is **not established**. |
| `src/mixer.rs` | **PARTIAL parity** | Gapless/equal-power/headroom and duration bounds exist. The desktop helper returns `1.0` when combined gains are at or below one, matching the expected no-boost guard; confirm against the Kotlin helper in a fixture-level parity pass. |
| `src/state.rs` | **DONE, approximate clock** | Atomic playback state and callback-frame-based position with short extrapolation. Portable logic; timing accuracy depends on callback cadence and the output device. |
| `src/dsp/mod.rs` | **PARTIAL** | Lock-free/seqlock-style atomic EQ parameter snapshots and DSP chain wiring. Verify memory-ordering and single-writer assumptions under concurrent UI changes; API debug assertion explicitly assumes no concurrent writers. |
| `src/dsp/eq.rs` | **PARTIAL parity** | 16 RBJ-style sections, eight filter types, parameter clamps, finite checks, coefficient ramps. Shelf formula/default values differ from the Android reference according to the existing ledger; coefficient interpolation deserves stability testing at extremes. |
| `src/dsp/spatial.rs` | **PARTIAL** | M/S width and delayed crossfeed exist. Channel handling is limited to stereo behavior; multichannel output parity is not demonstrated. |
| `src/dsp/transition.rs` | **PARTIAL / audible behavior unverified** | SVF filters, glide and echo are implemented. Formula/routing differs from Android in documented areas (filter progression/echo details); current transition styles have not been re-listened after crackle fix. `ECHO_RIDE` exists despite Android-side disabling noted in the ledger. |
| `src/dsp/loudness.rs` | **PARTIAL** | Gain/trim glide and peak catcher exist, including neutral fast path. Track normalization metadata is not currently wired into an actual gain source, so normalization is not a complete product feature. |
| `src/tests.rs` | **PARTIAL coverage** | Decoder initialization, seek, SPSC handoff, and DSP unit cases exist. Presence of tests is not a pass claim; no tests/build were run for this audit. |

### Provider crate (`crates/obsidian-providers`)

| Files | Status | Portability and findings |
| --- | --- | --- |
| `Cargo.toml`, `src/lib.rs` | **PARTIAL** | Models, async provider trait, monotonic tier resolver, grace/cooldown constants, 2.5-second health probe, shared pooled client with read timeout, and breaker are present. Provider network data is fixture/live-service dependent. Breaker behavior is more complete than ledger warning claims; it has half-open state, resets epoch on success, and is shared through Tauri state. |
| `src/providers/mod.rs` | **DONE** | Module exports only; portable. |
| `src/providers/jiosaavn.rs` | **PARTIAL** | Search/details, DES decryption, 320 rewrite and bitrate/failure policy exist. Depends on service response shape, crypto crate and live endpoint; no guarantee of service stability. |
| `src/providers/monochrome.rs` | **PARTIAL** | Search parser and direct binary `/listen` probing are present (the ledger claim that it parses JSON is stale for this current file). Session refresh accepts a token and exposes Tauri IPC, but the actual interactive WebView2 challenge acquisition/secure session lifecycle is not implemented. Probe timeout is 5 seconds here, not the architecture document’s 2.5 seconds. |
| `src/providers/youtube.rs` | **PARTIAL / external-service fragile** | Search, rotating InnerTube clients including VISIONOS, AAC decipher fallback, headers and deep-range checks exist. It filters decipher formats to MP4 AAC; Opus is not decoded. No complete Android PoToken/WebView bridge or extractor parity. These endpoints can change or refuse requests. |
| `src/providers/addon.rs` | **PARTIAL** | REST/OpenSubsonic/Jellyfin-style detection, auth, URL/redirect helpers and magic-byte classification exist. Remote addon auth/redirect security and unusual server behavior need targeted review. |

### Database crate (`crates/obsidian-db`)

| Files | Status | Portability and findings |
| --- | --- | --- |
| `Cargo.toml`, `src/lib.rs` | **PARTIAL** | Bundled SQLite, exported repository/checkpoint, queue, normalizer and recommendation APIs. SQLite is portable. |
| `src/db.rs` | **PARTIAL** | Default path is Windows `%LOCALAPPDATA%`; non-Windows falls back to `$HOME/.local/share`, then temp. Directory strategy is portable but not fully platform-native on macOS. Mutexed single connection serializes DB access. |
| `src/schema.rs` | **PARTIAL** | Nine-table version-15 schema, WAL, foreign keys, and liked-songs seed. It unconditionally creates missing tables then stamps version 15; there is no migration path for a previously installed older schema. |
| `src/repo.rs` | **PARTIAL** | CRUD for playlists, playlist tracks, downloads, history and search history. Transactional playlist add and protected special playlist deletion are present. Need migration/integration and edge-case tests before parity is claimed. |
| `src/checkpoint.rs` | **PARTIAL** | Atomic JSON checkpoint/progress, Android-shaped fields, legacy selectedRow deserialization and validation helpers. Tauri restores queue state and now attempts to reopen the current entry and seek to its saved position. Runtime/network failure behavior still needs verification. |
| `src/queue.rs`, `src/queue_manager.rs` | **IMPLEMENTED, runtime verification pending** | Queue context/session, deterministic shuffle, playback order, repeat/navigation, manual insertion, reorder/remove/jump, radio feedback and recommendation append support. |
| `src/recommendation.rs`, `src/normalizer.rs` | **IMPLEMENTED** | Track normalization and recommendation profile/ranking logic are available and the profile is wired into Tauri radio startup/refill. |

## Portability map

- **Portable Rust logic:** queue identity/shuffle helpers, SQLite repository logic, provider parsers/models, DSP equations, track metadata handling, most decoder and resolver code.
- **Portable with OS backend differences:** Tauri shell/window/tray, CPAL audio output, filesystem locations, installer/icon packaging. Test each OS and audio backend rather than inferring portability from compilation.
- **Windows-only today:** Windows System Media Transport Controls (`smtc-tokio`) and its global media key/session integration. It is behind `cfg(windows)`; other OS media-session support is absent.
- **Not portable as product behavior:** provider endpoints and anti-bot checks rely on external services, account/session state and network access. They may fail even when the desktop binary is portable.
- **Not implemented:** Opus decode; full Android PoToken/session WebView bridge; Spotify metadata/Canvas; persisted current-track resume; automix analysis cache/automatic scheduling; album/artist/playlist browse actions and richer typeahead entity previews; full glass UI/shaders; cross-platform media controls.

## Current integration work

Search integration modifies `crates/obsidian-providers/src/lib.rs`, `crates/obsidian-providers/src/providers/youtube.rs`, `crates/obsidian-db/src/repo.rs`, `src-tauri/src/lib.rs`, `src/App.tsx`, and `src/styles.css`. The UI now has cache/stale guards, suggestions, filters, top match, history removal and page loading. The API uses continuation tokens and Android filter params; `cargo test -p obsidian-providers` (27 passed), `cargo test -p obsidian-db` (30 passed), `cargo check -p obsidian-desktop`, and `npm run build` passed. Interactive runtime checks remain:

- Queue integration changes are in `crates/obsidian-db/src/queue_manager.rs`, `src-tauri/src/lib.rs`, `src/App.tsx`, and `src/styles.css`.
- The queue UI supports collection playback, navigation, repeat/shuffle, jump, reorder, remove, add and play-next. Tauri radio startup/refill uses `RecommendationProfile` and provider search results.

## Exact next steps

1. Exercise search suggestions, cache hits, stale response ordering, all category filters, pagination deduplication and provider failure behavior in the running app. `cargo fmt --check` currently reports formatting differences across workspace files.
2. **Verify playback resume from checkpoint at startup:** exercise local and remote entries, missing files, provider failures, and positions near track end.
3. **Finish playback defect verification:** test the two user-provided remote MP3 streams through queue, preload and every fade mode; record ring underruns and compare against local-file fades. The reported “all crackles” issue stays open until listening confirms it is fixed.
4. **Close concrete parity bugs:** wire loudness normalization data; decide and fixture-test Android EQ shelf/default formulas; confirm spatial multichannel behavior; reconcile `ECHO_RIDE` and filter curves with Android; make session challenge acquisition a real, secure WebView flow if Monochrome auth remains in scope.
5. **Harden persistence/network release behavior:** add numbered schema migrations and migration fixtures; validate remote download content before persistence; audit provider redirect/auth handling and token storage; define CSP and package/install behavior.
6. Continue analysis-backed automix and add browse actions for album/artist/playlist search results if needed.

