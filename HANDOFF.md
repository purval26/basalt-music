# Obsidian Desktop Handoff

## Architecture

- Tauri v2 desktop app: React + TypeScript + Vite frontend, Rust backend.
- Cargo workspace includes `src-tauri`, `obsidian-audio`, `obsidian-providers`, `obsidian-db`, and `obsidian-lyrics`.
- Audio uses a CPAL callback fed by an SPSC ring; decode/resampling and dual-deck mixing run on worker threads.
- SQLite uses bundled `rusqlite` and the v15 schema. Queue checkpoint and progress are stored as atomic JSON files.

## Completed slices

- **M1–M6:** Desktop shell, local audio, DSP and dual-deck crossfade, provider waterfall, database/library/downloads, provider and metadata parity fixes.
- **M7a/b:** Queue context/session/checkpoint models and a runtime `QueueManager` with next/previous, shuffle/repeat, queue insertion, reorder/remove/jump, persistence, and Windows SMTC transport routing.
- **M7c:** `TrackNormalizer` and `RecommendationProfile` parity in `obsidian-db`.
- **M7d integration:** Tauri radio startup and continuation use `RecommendationProfile` to rank provider search results. The UI has live queue state, collection playback, add/play-next, jump/reorder/remove, shuffle/repeat, and transport controls. Radio refills when fewer than two upcoming tracks remain. Rust and frontend builds pass; interactive runtime verification is still pending.
- **M8a:** Automix analysis models, transition policy and planner are present. `ECHO_RIDE` remains disabled.
- **M8b (analysis cache):** Added SQLite-backed per-track `TrackAnalysis` persistence and Tauri cache/get commands, with validation for ready analysis and matching track IDs. Automatic scheduling still needs an analysis producer and cached pairs; no production analysis data is currently available in the app.
- **M9a–M9c:** Unified lyrics models/parsers, provider repository and Tauri IPC, plus React lyrics UI with `AnchorClock`, line lookup, word progress, seek and source selection.
- **M10a:** Query-intent ranking, cross-provider deduplication and richer YouTube search metadata.
- **M10b:** Added stale-response guards, a 12-query LRU result cache, debounced search suggestions, spell correction/top match presentation, and individual search-history removal.
- **M10c:** Added All/Songs/Videos/Albums/Artists/Playlists filters and continuation-token pagination through YouTube Music. Album/artist/playlist result rows are identified and shown; opening those catalog entities is still future work. Other providers contribute to All and Songs results.

## Remaining work

- Queue checkpoints restore the queue state, but startup does not automatically resolve and resume the current track at its saved position.
- Radio currently uses provider search as its candidate pool. There is no dedicated recommendation endpoint or persisted affinity history.
- Startup now reopens the checkpointed current queue entry and restores its saved position after the decoder reports duration metadata. Provider/network failures leave the restored queue available and are logged.
- Beat/key analysis production and automatic transition scheduling remain open; the cache IPC is ready for analysis providers.
- Opening album/artist/playlist browse results and adding richer suggestion entity previews remain open.
- Opus decode, Spotify metadata/Canvas, Home shelves, the full glass UI, release CSP hardening and cross-platform media controls remain open.
- External provider endpoints and anti-bot/session behavior can change independently of the desktop code.

## Relevant paths

- `crates/obsidian-audio/src/`: decoder, engine, DSP, downloads and automix planner.
- `crates/obsidian-providers/src/`: provider models, resolver, ranking and provider implementations.
- `crates/obsidian-db/src/`: schema, repository, checkpoint, queue manager, normalizer and recommendation profile.
- `crates/obsidian-lyrics/src/`: lyrics models, parsers, clock, lookup and providers.
- `src-tauri/src/lib.rs`: Tauri IPC, playback, queue/radio integration, downloads and Windows SMTC.
- `src/App.tsx`, `src/LyricsPanel.tsx`, `src/styles.css`: search, queue, player, library and lyrics UI.

## Next work

1. Build and exercise the queue/radio UI and verify radio refill, manual insertion, repeat and shuffle in the running app.
2. Exercise startup playback resume with local and remote entries, including missing files, provider failures, and positions near track end.
3. Continue M8b (analysis cache and automatic transition scheduling), then add browse actions for search entities if needed.
4. Keep provider portability, audio-device behavior and release hardening as separate verification tracks.
