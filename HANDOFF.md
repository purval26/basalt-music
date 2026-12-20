# Obsidian Desktop Handoff

## Architecture and decisions

- Tauri v2 desktop app: React + TypeScript + Vite frontend, Rust backend.
- Cargo workspace contains `src-tauri` plus `obsidian-audio`, `obsidian-providers`, and `obsidian-db`.
- Audio uses a CPAL output callback fed by a 49,152-sample SPSC ring. The decode worker handles Symphonia decoding, continuous `rubato::SincFixedIn` resampling (`process` / `process_partial`), stereo-linked `LoudnessProcessor` limiting, Float32 DSP, and whole-frame dual-deck mixing.
- `[profile.dev.package.*]` compiles `obsidian-audio` at `opt-level = 2` and `rubato`/`realfft`/`rustfft`/`symphonia*` at `opt-level = 3` so crossfades run cleanly in real time during `tauri dev`.
- All bounded-range remote downloads (active/standby prefetch and offline downloads) share `obsidian_audio::download::download_remote_bounded_with`, which shrinks range windows on `403` with `150 ms` backoff, supports cancellation, and falls back once to a plain `GET` without `Range`.
- Providers share a single pooled `reqwest::Client` (`obsidian_providers::shared_http_client()`), and audio blocking requests share `obsidian_audio::shared_blocking_client()`.
- SQLite persistence (`obsidian-db`) uses bundled `rusqlite` at `%LOCALAPPDATA%\ObsidianMusic\obsidian.db` (schema v15, 9 tables, WAL, `foreign_keys = ON`, `'Liked Songs'` auto-seed) plus atomic `playback-queue-v1.json` checkpointing (`NamedTempFile::persist`).

## Completed

- **M1**: OLED dark frameless Tauri shell, tray lifecycle, single-instance guard, dev event logging.
- **M2**: Local audio decoding, seeking, resampling, playback clock, Windows SMTC controls.
- **M3**: Float32 DSP chain (`eq`, `spatial`, `transition`, stereo-linked `loudness`), dual-deck crossfade mixer.
- **M4**: Provider waterfall (`Addon`, `Monochrome`, `JioSaavn`, `YouTube` with `VISIONOS` direct + `innertube-rs` decipher + mid/tail deep probes), bounded range prefetch, and zero-underrun crossfade verification (`tauri dev`).
- **M5**: `obsidian-db` 9-table v15 schema, CRUD repo, atomic queue checkpoint, offline download worker with `"download-progress"` events, offline-first `resolve_and_play`, automatic play history, minimal Library/History/Downloads tabs.
- **M6**:
  - Aligned `Monochrome` search parsing with `reference-android/.../MonochromeSource.kt` (`tracks` / `data.items` / `items`, numeric or string IDs, primary artist, `albumTitle` / `album.title`, `playable`, ms/s duration normalization).
  - Fixed `AddonProvider` URL encoding across `rest`/`subsonic`/`jellyfin`, configurable `AddonAuth` (`Basic` / `Bearer` / `Subsonic` token+salt or user+password including `stream.view`), and dynamic container magic-byte MIME/codec/quality detection.
  - Added HTML entity decoding for `JioSaavn` metadata and shared pooled HTTP clients across providers and downloaders.
  - Consolidated bounded-range downloader into `crates/obsidian-audio/src/download.rs` with `cancel_download`, in-flight duplicate guard, and thumbnail persistence (`localArtworkPath`).
  - Preserved real downloaded format/tier metadata on offline-first hits, real track sources on playlist playback (`PlaylistTrackView`), and real title/artist/album/artwork on Windows SMTC.
  - Exposed `delete_playlist`, `remove_from_playlist`, `add_search_history`, and `get_search_history` IPC commands and wired them into the minimal UI.

## Not implemented yet

- Full `QueueManager` (next/prev, shuffle, repeat, reordering) — currently `resolve_and_play`/`play_file` still write the active track into the saved checkpoint.
- Automatic Radio / `RecommendationEngine` and beat/key-aware `Automix` (`TrackAnalyzer`, `AnalysisStore`, `AutomixPlanner`).
- Opus codec decoding (Symphonia 0.5.5 does not decode Opus; YouTube uses AAC `itag=140`).
- Synced Lyrics (16 providers, TTML/eLRC/QRC/KRC parsers, `AnchorClock`), Spotify metadata/Canvas, Home shelves, WebView2 bridges (Turnstile/PoToken/`sp_dc`).
- Full Obsidian glass UI, spring physics, WGSL shaders, strict release CSP, and real app icons.

## Relevant paths

- `Cargo.toml` — workspace members and dev audio `opt-level` overrides.
- `crates/obsidian-audio/src/download.rs` — shared bounded-range downloader with cancellation and progress callback.
- `crates/obsidian-audio/src/engine.rs` — playback worker, SPSC whole-frame ring, dual-deck crossfade, dev diagnostics.
- `crates/obsidian-audio/src/dsp/` — `eq`, `loudness` (stereo-linked, precomputed coeffs), `spatial`, `transition`.
- `crates/obsidian-providers/src/lib.rs` — shared HTTP client, `AddonAuth`, waterfall resolver.
- `crates/obsidian-providers/src/providers/` — `addon.rs`, `jiosaavn.rs`, `monochrome.rs`, `youtube.rs`.
- `crates/obsidian-db/src/` — `schema.rs`, `db.rs`, `repo.rs`, `checkpoint.rs`.
- `src-tauri/src/lib.rs` — Tauri IPC, offline-first playback, download manager, SMTC, queue checkpointing.
- `src/App.tsx`, `src/styles.css` — minimal search, DSP, Library, History, and Downloads test UI.

## Next milestone (M7)

- Port `QueueManager` (next/prev, shuffle, repeat, queue editing synced to `playback-queue-v1.json`).
- Port `RecommendationEngine` (Radio) separately from manual Queue/Fade.
- Port `TrackAnalyzer`, `AnalysisStore`, and `AutomixPlanner` for beat/key-aligned transitions.
- Evaluate Opus decoding support (`audiopus` or `ffmpeg` sidecar) for YouTube ~171 kbps Opus and addon Opus streams.
