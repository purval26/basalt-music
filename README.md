<div align="center">
  <img src="src/assets/logo_animated.webp" alt="Basalt Music Logo" width="120" />

  # Basalt Music

  <p align="center">
    <strong>A native desktop music player powered by Rust, Tauri v2, React 19, and a custom real-time audio DSP engine.</strong>
  </p>

  <p align="center">
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPLv3-blue.svg?style=for-the-badge" alt="GNU GPL v3.0" /></a>
  </p>

  <p align="center">
    <code>Windows</code> · <code>Tauri v2</code> · <code>Rust 2021</code> · <code>React 19</code> · <code>TypeScript</code>
  </p>

  [**Screenshots**](#screenshots) · [**Installation**](#installation) · [**Features**](#features) · [**Progress**](#progress) · [**Tech Stack**](#tech-stack) · [**Architecture**](#architecture) · [**Building**](#building-from-source) · [**Contributing**](#contributing) · [**Credits**](#credits) · [**Disclaimer**](#disclaimer) · [**License**](#license)
</div>

> [!IMPORTANT]
> Basalt Music is a standalone open-source desktop client and local audio player. It has no affiliation with, sponsorship from, or endorsement by YouTube, Google, Spotify, or any external streaming service.

> [!NOTE]
> **v0.1.1 Beta & Exam Break:** I'm stepping away briefly for university exams, so issue replies and new releases may be slower than usual until exams wrap up. Bug reports, DAC/WASAPI feedback, and feature suggestions are still welcome in GitHub Issues — active development and a full launch demo will resume right after.

---

**Basalt Music** brings the Obsidian Music listening experience to the desktop with a lightweight Tauri v2 shell, a multi-crate Rust backend for lossless decoding and real-time audio processing, and a liquid-glass React interface designed for smooth playback, synced lyrics, and seamless transitions.

## <a id="screenshots"></a>Screenshots

<p align="center">
  <img src="docs/screenshots/shot-home.png" alt="Home &amp; Liquid Glass Dock" width="100%" />
  <br />
  <sub><b>Home &amp; Liquid Glass Dock</b></sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/shot-lyrics.png" alt="Now Playing &amp; Syllable-Synced Lyrics" width="100%" />
      <br />
      <sub><b>Now Playing &amp; Syllable-Synced Lyrics</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/shot-pipeline.png" alt="Hi-Res Audio Pipeline (96 kHz / 32-bit Float PCM)" width="100%" />
      <br />
      <sub><b>Hi-Res Audio Pipeline (96 kHz / 32-bit Float PCM)</b></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/shot-browse.png" alt="Search &amp; Browse Categories" width="100%" />
      <br />
      <sub><b>Search &amp; Browse Categories</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/shot-dsp.png" alt="Equalizer &amp; JadOO DSP" width="100%" />
      <br />
      <sub><b>Equalizer &amp; JadOO DSP</b></sub>
    </td>
  </tr>
</table>

## <a id="features"></a>Features

- **Liquid Glass Desktop UI:** Built with React 19, TypeScript, Tailwind CSS v4, and `@ui-sdk` liquid-glass surfaces, paired with artwork-adaptive backgrounds, WebGL wave shaders, and fluid sheet transitions.
- **Native Rust Audio Engine:** Low-latency playback via `cpal` and Windows WASAPI, decoding FLAC, ALAC, AAC, MP3, Ogg/Vorbis, and WAV natively through `symphonia` with `rubato` resampling and ring-buffered streaming.
- **Automix, DJ Crossfade & Lossless Hotswap:** Real-time beat- and bar-aligned DJ filter/blend transitions, BPM tempo matching with smooth post-mix easing, progressive chunk prewarming, and phase-aligned lossless stream upgrades.
- **Synced Lyrics & Visualizers:** Multi-provider line- and word-level synced lyrics (`obsidian-lyrics`) with palette-matched rendering, translation display, and output-synced real-time FFT beat metering (`realfft`).
- **OS Media & Tray Integration:** Native Windows System Media Transport Controls (`smtc-tokio`) for hardware media keys and system overlays, system tray controls, and single-instance window management.
- **Search, Library & Local Storage:** Unified multi-source search (`obsidian-providers`), local folder scanning, playlist and track imports, and an embedded SQLite library (`obsidian-db` via bundled `rusqlite`).

## <a id="progress"></a>Porting Progress

> **Current Android Reference Baseline:** [Obsidian-Music](https://github.com/Varun7009/Obsidian-Music) **`v3.5.3`** (`versionCode 17`) at commit **`106237b`** (`106237b385ac4cdcf29b426a9713c85503236e9a`, 2026-12-18).

| Area | Status | Summary |
| --- | --- | --- |
| Desktop Shell & Build | Complete (Windows) | Tauri v2 shell, tray, single-instance, Windows SMTC, hidden-window FFmpeg, zero-warning release build |
| Audio Engine & JadOO DSP | Complete | WASAPI Shared/Exclusive, Symphonia + Opus decode, 16-band PEQ, JadOO suite, FLAC verify/cache, FFT beat meter |
| Automix, Crossfade & Hotswap | Complete | Beat/bar-snapped DJ curves, BPM tempo match, DSP `TrackAnalyzer`, progressive chunk prewarm & lossless hotswap |
| Providers & Auth Bridges | Complete | YouTube Music (+ PoToken/login), Monochrome (+ Turnstile), JioSaavn, Addon/WebDAV/SMB, Spotify `sp_dc` |
| Synced Lyrics & Translation | Complete | 12 lyrics providers, LRC/TTML word-level sync, `AnchorClock`, translations & themed renderers |
| Library, Queue & SQLite DB | Complete | Bundled SQLite library, playlists, downloads, local scan, queue checkpoint/resume, radio refill, sleep timer |
| Liquid Glass UI & Screens | In Progress | Home, Search, Entity Detail, Library, Now Playing, Lyrics, DSP & Settings ported; visual/shader polish ongoing |
| Release Hardening & Packaging | Remaining | Production CSP, file associations, installer signing & community/third-party docs |
| macOS & Linux Support | Remaining | MPRIS / macOS media controls, CoreAudio / PipeWire QA & non-Windows bundle targets |

See [**Remaining Work Summary (REMAINING.md)**](REMAINING.md) for the full breakdown of open items.

## <a id="tech-stack"></a>Tech Stack

- **Desktop Shell:** Tauri v2 (`tauri`, `tauri-plugin-single-instance`), Windows SMTC (`smtc-tokio`)
- **Frontend:** React 19, TypeScript 5.6, Vite 6, Tailwind CSS v4, `@ui-sdk/react` (Liquid Glass)
- **Audio & DSP:** Rust (`cpal`, `symphonia`, `rubato`, `realfft`, `ringbuf`, Windows Audio APIs)
- **Networking & Providers:** `reqwest` (`rustls-tls`), `tokio`, `innertube-rs`, `quick-xml`
- **Database:** Embedded SQLite via `rusqlite` (`bundled`)

## <a id="architecture"></a>Workspace Architecture

The repository is organized as a Cargo workspace paired with a Vite/React frontend:

- `src/` — React 19 frontend (Home, Search, Library, Now Playing sheet, Lyrics, DSP controls, and Settings)
- `src-tauri/` — Tauri v2 desktop shell, IPC commands, system tray, and OS media session bridge
- `crates/obsidian-audio/` — Audio playback engine, progressive downloader, DSP pipeline, crossfade/automix, and beat analyzer
- `crates/obsidian-providers/` — Search, catalog, and stream resolution providers
- `crates/obsidian-lyrics/` — Synced lyrics fetching, parsing, and timing utilities
- `crates/obsidian-db/` — Local SQLite schema, library persistence, and playlist storage

## <a id="installation"></a>Installation (Windows x64)

### 1. Download & Run the Installer

1. Go to the **Releases** section of the [Basalt Music repository](https://github.com/purval26/basalt-music) and download the latest Windows x64 installer:
   - **`Basalt Music_<version>_x64-setup.exe`** (NSIS installer — recommended)
   - **`Basalt Music_<version>_x64_en-US.msi`** (MSI installer)
2. Run the downloaded installer and follow the setup wizard.
   - **Windows SmartScreen:** Because the binary is currently unsigned, Windows Defender SmartScreen may show *"Windows protected your PC"*. Click **More info → Run anyway** to proceed.
3. Launch **Basalt Music** from the Start Menu or Desktop shortcut.

### 2. Optional: Install FFmpeg (Recommended)

FFmpeg unlocks Opus stream decoding and local FLAC transcoding. Basalt Music auto-detects it from `PATH`, WinGet, `C:\ffmpeg\bin\ffmpeg.exe`, or next to `basalt-music.exe`.

```powershell
winget install Gyan.FFmpeg
```

### 3. Updating

Open **Settings → About → Check for Updates** inside Basalt Music to check GitHub Releases for newer builds, then run the new installer over your existing installation (your playlists, library, and settings in `%APPDATA%\purval.basalt-music\` are preserved).

## <a id="building-from-source"></a>Building from Source

### Prerequisites

- **Node.js:** 20+ (with `npm`)
- **Rust Toolchain:** Stable `rustc` and `cargo` via `rustup`
- **Windows Build Tools:** Visual Studio Build Tools (C++ workload) and Microsoft Edge WebView2 Runtime
- **FFmpeg (Runtime, recommended):** Used for Opus stream decoding and FLAC transcoding. Auto-detected when placed next to `basalt-music.exe`, on `PATH`, installed via WinGet (`%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe`), or at `C:\ffmpeg\bin\ffmpeg.exe`.

### Development

1. Install frontend dependencies:
   ```powershell
   npm install
   ```
2. Launch the desktop app in development mode:
   ```powershell
   npm run tauri dev
   ```

### Production Release Build

Build the optimized frontend bundle, release binary, and native Windows installers (`.msi` / `-setup.exe`):

```powershell
npm run tauri build
```

Release artifacts are written to `target/release/` and `target/release/bundle/`.

### Running Tests

Run the Rust workspace test suite:

```powershell
cargo test --workspace
```

Verify the production frontend build and release-mode Rust compilation:

```powershell
npm run build
cargo check --workspace --release
```

## <a id="contributing"></a>Contributing

Bug reports, performance improvements, and pull requests are welcome. Before opening a PR, make sure `npm run build`, `cargo check --workspace --release`, and `cargo test --workspace` pass cleanly without warnings.

## <a id="credits"></a>Credits

Basalt Music is a native desktop port built against the open-source [Obsidian-Music](https://github.com/Varun7009/Obsidian-Music) Android application (currently tracking up to **`v3.5.3`**, commit `106237b`).

## <a id="disclaimer"></a>Disclaimer & Legal Notice

Basalt Music is an independent, community-built audio player and client interface.

- **No Content Hosting:** This project does not host, distribute, or mirror copyrighted audio or media files. All playback happens locally or through user-initiated requests to external public interfaces.
- **Compliance:** You are solely responsible for ensuring your use of any external metadata or streaming sources complies with local laws and the terms of those services.
- **Copyleft Obligation:** Because this project is distributed under the GNU GPL v3.0, any redistributed binary builds must include or make available the corresponding source code under the same license.

## <a id="license"></a>License

Basalt Music is free and open-source software licensed under the **GNU General Public License v3.0 (GPL-3.0)**. See [LICENSE](LICENSE) for the full text.
