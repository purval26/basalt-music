# Remaining Work Summary

> **Current Android Reference Baseline:** [Obsidian-Music](https://github.com/Varun7009/Obsidian-Music) **`v3.5.3`** (`versionCode 17`) at commit **`106237b`** (`106237b385ac4cdcf29b426a9713c85503236e9a`, 2026-12-18).

This document tracks what still needs to be completed, verified, or hardened for **Obsidian Music Desktop** to reach full release readiness and parity with the Android reference app.

## 1. Release Hardening & Packaging

- **Content Security Policy (CSP):** Replace `"csp": null` in `src-tauri/tauri.conf.json` with a strict production policy covering local assets, WebView2 artwork/stream origins, and shader execution.
- **OS Integration & Installers:** Add audio file-type associations (`.flac`, `.mp3`, `.m4a`, `.ogg`, `.wav`), custom URI scheme handling, and installer signing for `.msi` / `-setup.exe` distributions.
- **Repository Legal & Community Files:** Add `THIRD_PARTY_LICENSES.md` (covering Rust crates, npm packages, and FFmpeg/codec notices), `SECURITY.md`, and `CONTRIBUTING.md`.

## 2. Runtime Audio & Playback Verification

- **End-to-End Listening QA:** Perform interactive listening checks across all DJ crossfade / automix modes (`DjBlend`, `DjFilter`, `Custom`), BPM tempo matching, lossless hotswaps, and WASAPI Exclusive device switches on multiple audio endpoints.
- **Startup Resume Edge Cases:** Verify queue checkpoint restoration when local files are moved/missing, remote stream URLs expire, or saved positions sit near track boundaries.
- **DSP Parity Polish:** Fixture-test EQ shelf curves against the Android reference and validate spatial processing behavior on non-stereo/multichannel output devices.

## 3. Database & Recommendations

- **Incremental SQLite Migrations:** Add numbered schema migration paths in `crates/obsidian-db/src/schema.rs` so future updates upgrade existing user databases cleanly.
- **Dedicated Radio Recommendations:** Expand beyond search-ranked radio candidates with persisted listening affinity signals and dedicated recommendation endpoints.

## 4. Provider, Lyrics & Visual Parity

- **Spotify Metadata & Canvas:** Add Spotify Canvas loop playback and expanded metadata enrichment where supported.
- **Provider & Lyrics Maintenance:** Monitor external streaming/anti-bot changes (YouTube BotGuard/InnerTube, Monochrome Turnstile, JioSaavn) and harden fallback coverage across the 12 lyrics providers.
- **Shader & Glass Polish:** Continue aligning remaining WebGL shaders and transition effects with the Android AGSL visual effects.

## 5. Cross-Platform Support (macOS & Linux)

- **Media Session Controls:** Add macOS Now Playing (`MPNowPlayingInfoCenter`) and Linux MPRIS (`D-Bus`) integrations alongside the existing Windows SMTC bridge (`smtc-tokio`).
- **Audio & Packaging QA:** Verify CoreAudio (macOS) and PipeWire/ALSA (Linux) output paths, native app-data directories, and platform-specific Tauri bundle targets (`.dmg`, `.AppImage`, `.deb`).
