# Obsidian Desktop Handoff

## Architecture and decisions

- Tauri v2 desktop app: React + TypeScript + Vite frontend, Rust backend.
- Cargo workspace contains `src-tauri` plus `obsidian-audio`, `obsidian-providers`, and an empty `obsidian-db` crate.
- Audio uses a CPAL output callback fed by an SPSC ring. A decoder worker handles PCM conversion, resampling, DSP, and dual-deck mixing. The callback only drains samples and reads atomics.
- Remote tracks are downloaded to temporary files on background threads before decoder open. This keeps network reads off the active playback worker and avoids blocking the current track. Temporary files are removed when their decoder is dropped.
- YouTube uses InnerTube clients with a decipher fallback for signature and `n` parameters. Stream headers are chosen from the URL's `c` client tag. AAC/MP4 is selected because the current Symphonia version does not decode Opus.
- Provider toggle preferences are stored in frontend `localStorage`; the Rust provider config itself is process-local.

## Completed

- OLED dark, frameless Tauri shell, tray lifecycle, window dragging/maximize, and dev event logging.
- Local audio decoding, seeking, resampling, playback clock, Windows media controls, DSP chain, dual-deck crossfade controls.
- Provider search/resolution for Addon, JioSaavn, Monochrome, and YouTube; remote play and manual remote queue/fade actions.
- Remote play/queue prefetch on background threads, temporary media buffering, client-aligned YouTube headers, bounded deep range probes, and ring-full handling that avoids advancing mix/limiter state for an un-emitted sample.
- Latest check: `cargo test -p obsidian-audio -p obsidian-providers` passed (15 tests). `npm run build` passed before the latest audio-only changes.

## In progress / not implemented

- Remote crossfade audio quality is still under user verification. The user reports crackling with **all** crossfade styles; a shared mixer/ring-buffer retry issue was fixed, but no post-fix listening confirmation is available yet.
- Automatic related-song / Radio queue is not implemented. Current next-track queue is manual: select a result and press **Queue** or **Fade**. The Android reference has a separate Recommendation/Radio path; port that after remote crossfade is stable.
- `obsidian-db` is a scaffold only. No recommendation database or SQLite implementation is present.
- This remains a minimal test UI, not the full Obsidian Music interface.

## Known bugs and gotchas

- Test remote crossfade with **Equal Power** first, then other styles. The frontend remembers the selected style only in React state and can retain the last style for the current run.
- Remote media is fully downloaded before the new decoder is opened. This preserves current playback but delays the next deck and uses temporary disk space. A failed download should leave the current track playing.
- `queue_remote_next` reports that the command was queued before background download and standby decoding finish. The fade request waits until a standby deck is available.
- YouTube signed URLs are client-bound. Preserve the `c`-tag-derived `User-Agent`/Origin/Referer when changing the resolver or downloader. Do not log full signed URLs.
- The original Android implementation's automatic radio/recommendation behavior is distinct from the dual-deck crossfade mixer; do not treat a manual next-track selection as AutoMix.

## Relevant paths

- `Cargo.toml` — workspace members.
- `src-tauri/src/lib.rs` — Tauri IPC, provider state, tray, Windows media integration.
- `src/App.tsx`, `src/styles.css` — minimal controls, provider toggles, remote queue/fade UI.
- `crates/obsidian-audio/src/engine.rs` — playback worker, remote prefetch, SPSC output, dual-deck crossfade.
- `crates/obsidian-audio/src/decoder.rs` — Symphonia local/temp/HTTP-range decode and seek.
- `crates/obsidian-audio/src/dsp/` and `src/mixer.rs` — DSP processors and transition math.
- `crates/obsidian-providers/src/lib.rs` — provider models, waterfall resolver, probes/config.
- `crates/obsidian-providers/src/providers/youtube.rs` — InnerTube search, client headers, decipher fallback, stream probes.
- `../reference-android/app/src/main/java/com/varun/obsidian/core/playback/AutomixPlanner.kt` and `../reference-android/app/src/main/java/com/varun/obsidian/core/data/repository/RecommendationEngine.kt` — Android AutoMix/recommendation references.

## Exact next steps

1. Restart the dev app from the current workspace build and test two remote YouTube tracks through **Queue** then **Fade**, using Equal Power first. Confirm whether crackling remains and whether it occurs only during overlap or after handoff.
2. If it still crackles, add development-only counters for CPAL ring underruns, ring-full backpressure, and pre-limiter peak/limiter reduction; capture one complete crossfade log and fix the shared mixer path indicated by those counters.
3. Add an audio-engine regression test for crossfade output continuity and ring-full retries, then rerun `cargo test -p obsidian-audio -p obsidian-providers` and `npm run build`.
4. Once remote crossfade is clean, port the Android Radio/recommendation flow so a played track can automatically choose, resolve, and preload a related next track. Keep this separate from the manual Queue/Fade controls.
