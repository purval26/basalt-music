import { useEffect, useRef, useState, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

type TrackInfo = {
  sample_rate: number;
  channels: number;
  bits_per_sample: number;
  duration_ms: number;
};

type PlaybackSnapshot = {
  state: "idle" | "playing" | "paused";
  position_ms: number;
  duration_ms: number;
  track: TrackInfo | null;
  output_sample_rate: number;
  output_channels: number;
  volume: number;
  error: string | null;
};
type Candidate = { id: string; title: string; artist: string; album: string; duration_ms: number; source_kind: "addon" | "monochrome" | "jio_saavn" | "you_tube"; provider_id: string; video_id: string | null };
type ProviderToggles = { enable_jiosaavn: boolean; enable_monochrome: boolean; enable_youtube: boolean; addon_url: string | null; monochrome_session: string | null };
const defaultProviders: ProviderToggles = { enable_jiosaavn: false, enable_monochrome: true, enable_youtube: true, addon_url: null, monochrome_session: null };

function loadProviderToggles(): ProviderToggles {
  try {
    const stored = localStorage.getItem("obsidian.provider-toggles");
    return stored ? { ...defaultProviders, ...JSON.parse(stored), monochrome_session: null } : defaultProviders;
  } catch {
    return defaultProviders;
  }
}

const emptySnapshot: PlaybackSnapshot = {
  state: "idle",
  position_ms: 0,
  duration_ms: 0,
  track: null,
  output_sample_rate: 0,
  output_channels: 0,
  volume: 1,
  error: null,
};

function formatTime(milliseconds: number) {
  const seconds = Math.floor(Math.max(0, milliseconds) / 1_000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

export default function App() {
  const scrollLogTimer = useRef<number | null>(null);
  const [path, setPath] = useState("");
  const [nextPath, setNextPath] = useState("");
  const [crossfadeStyle, setCrossfadeStyle] = useState("equal_power");
  const [crossfadeMs, setCrossfadeMs] = useState(6000);
  const [spatialEnabled, setSpatialEnabled] = useState(false);
  const [eqEnabled, setEqEnabled] = useState(false);
  const [eqGains, setEqGains] = useState([0, 0, 0]);
  const [snapshot, setSnapshot] = useState(emptySnapshot);
  const [seekDraft, setSeekDraft] = useState<number | null>(null);
  const [pendingSeek, setPendingSeek] = useState<{
    positionMs: number;
    previousPositionMs: number;
  } | null>(null);
  const [volume, setVolume] = useState(1);
  const [commandError, setCommandError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Candidate[]>([]);
  const [providerBadge, setProviderBadge] = useState("");
  const [providerToggles, setProviderToggles] = useState<ProviderToggles>(loadProviderToggles);
  const [nextCandidate, setNextCandidate] = useState<Candidate | null>(null);

  useEffect(() => {
    const { monochrome_session: _session, ...persisted } = providerToggles;
    localStorage.setItem("obsidian.provider-toggles", JSON.stringify(persisted));
    void invoke("set_provider_config", { config: providerToggles });
  }, [providerToggles]);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const state = await invoke<PlaybackSnapshot>("get_playback_state");
        if (active) {
          setSnapshot(state);
          setVolume(state.volume);
          setPendingSeek((pending) => {
            if (!pending || state.state === "idle") return null;
            const movingForward = pending.positionMs >= pending.previousPositionMs;
            const reachedTarget = movingForward
              ? state.position_ms >= pending.positionMs - 300
              : state.position_ms <= pending.positionMs + 300;
            return reachedTarget ? null : pending;
          });
        }
      } catch {
        // The controls are only available in the Tauri desktop runtime.
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 250);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, []);

  const runCommand = async (name: string, args?: Record<string, unknown>) => {
    setCommandError(null);
    void invoke("log_dev_event", { event: `command-start:${name}` });
    try {
      await invoke(name, args);
    } catch (error) {
      void invoke("log_dev_event", { event: `command-failed:${name}` });
      setCommandError(String(error));
    }
  };
  const logUi = (event: string) => { void invoke("log_dev_event", { event }); };
  const search = async () => {
    setCommandError(null);
    logUi(`search-submit:query-chars=${query.trim().length}`);
    try {
      await invoke("set_provider_config", { config: providerToggles });
      const found = await invoke<Candidate[]>("search_tracks", { query });
      setResults(found);
      logUi(`search-results:count=${found.length}`);
    } catch (error) { logUi("search-failed"); setCommandError(String(error)); }
  };
  const playCandidate = async (candidate: Candidate) => {
    logUi(`result-selected:source=${candidate.source_kind} title=${candidate.title}`);
    try {
      const stream = await invoke<{ source_kind: string; quality: string; bitrate: number; codec: string }>("resolve_and_play", { candidate });
      setProviderBadge(`${stream.source_kind.replace("_", " ").toUpperCase()} • ${stream.quality.replace(/_/g, " ").toUpperCase()}${stream.bitrate ? ` • ${Math.round(stream.bitrate / 1000)} KBPS` : stream.codec ? ` • ${stream.codec.toUpperCase()}` : ""}`);
      logUi(`remote-play-started:source=${stream.source_kind} quality=${stream.quality}`);
    } catch (error) { logUi("remote-play-failed"); setCommandError(String(error)); }
  };

  const queueRemoteCandidate = async (candidate: Candidate, crossfade: boolean) => {
    setCommandError(null);
    logUi(`${crossfade ? "remote-crossfade" : "remote-queue"}:source=${candidate.source_kind}`);
    try {
      const stream = await invoke<{ source_kind: string; quality: string; bitrate: number; codec: string }>("queue_remote_next", { candidate });
      setNextCandidate(candidate);
      if (crossfade) {
        await invoke("trigger_crossfade", { style: crossfadeStyle, durationMs: crossfadeMs });
        logUi("remote-crossfade-commands-sent");
      }
      setProviderBadge(`${stream.source_kind.replace("_", " ").toUpperCase()} • ${stream.quality.replace(/_/g, " ").toUpperCase()}${stream.bitrate ? ` • ${Math.round(stream.bitrate / 1000)} KBPS` : ""}`);
    } catch (error) {
      logUi(crossfade ? "remote-crossfade-failed" : "remote-queue-failed");
      setCommandError(String(error));
    }
  };

  const play = () => {
    if (path.trim()) void runCommand("play_file", { path: path.trim() });
  };
  const crossfadeNow = async () => {
    setCommandError(null);
    logUi(`crossfade-submit:style=${crossfadeStyle} duration-ms=${crossfadeMs}`);
    try {
      if (!nextCandidate && nextPath.trim()) {
        await invoke("queue_next_file", { path: nextPath.trim() });
      } else if (!nextCandidate) {
        throw new Error("Choose a remote result or enter a local next-track path first.");
      }
      await invoke("trigger_crossfade", { style: crossfadeStyle, durationMs: crossfadeMs });
      logUi("crossfade-commands-sent");
    } catch (error) { logUi("crossfade-command-failed"); setCommandError(String(error)); }
  };
  const shownPosition = seekDraft ?? pendingSeek?.positionMs ?? snapshot.position_ms;
  const maxDuration = snapshot.duration_ms || snapshot.track?.duration_ms || 0;

  const commitSeek = (value?: number) => {
    const positionMs = value ?? seekDraft;
    if (positionMs === null || positionMs === undefined || !snapshot.track) return;
    const boundedPosition = Math.min(Math.max(0, positionMs), maxDuration || positionMs);
    setPendingSeek({
      positionMs: boundedPosition,
      previousPositionMs: pendingSeek?.positionMs ?? snapshot.position_ms,
    });
    setSeekDraft(null);
    void runCommand("seek", { positionMs: Math.round(boundedPosition) });
  };

  const changeVolume = (next: number) => {
    setVolume(next);
    void runCommand("set_volume", { volume: next });
  };

  const setEqBand = (index: number, frequency: number, gain: number) => {
    const band = { filter_type: "peaking", frequency_hz: frequency, gain_db: gain, q: 0.8, enabled: true };
    void runCommand("set_eq_band", { index, band });
  };

  const applyEqPreset = (preset: "bass" | "mid" | "treble") => {
    const values = preset === "bass" ? [5, 0, 0] : preset === "mid" ? [0, 5, 0] : [0, 0, 5];
    setEqGains(values);
    setEqBand(0, 90, values[0]);
    setEqBand(5, 1_000, values[1]);
    setEqBand(11, 8_000, values[2]);
    setEqEnabled(true);
    void runCommand("set_eq_enabled", { enabled: true });
  };

  const seekBy = (deltaMs: number) => {
    const current = pendingSeek?.positionMs ?? snapshot.position_ms;
    commitSeek(Math.min(Math.max(0, current + deltaMs), maxDuration || Number.MAX_SAFE_INTEGER));
  };

  useEffect(() => {
    const handleShortcut = (event: KeyboardEvent) => {
      if (event.repeat || event.altKey || event.ctrlKey || event.metaKey) return;
      const target = event.target as HTMLElement | null;
      if (target instanceof HTMLElement && target.closest("input, textarea, select, button, [contenteditable='true']")) return;

      if (event.code === "Space" || event.key === " " || event.key === "Space" || event.key === "Spacebar") {
        if (!snapshot.track && !path.trim()) return;
        event.preventDefault();
        logUi(`keyboard-shortcut:space state=${snapshot.state}`);
        if (snapshot.state === "playing") void runCommand("pause");
        else if (snapshot.state === "paused") void runCommand("resume");
        else play();
        return;
      }

      switch (event.key) {
        case "ArrowLeft":
          event.preventDefault();
          logUi("keyboard-shortcut:seek-back-5s");
          seekBy(-5_000);
          break;
        case "ArrowRight":
          event.preventDefault();
          logUi("keyboard-shortcut:seek-forward-5s");
          seekBy(5_000);
          break;
        case "ArrowDown":
          event.preventDefault();
          logUi("keyboard-shortcut:volume-down");
          changeVolume(volume - 0.05);
          break;
        case "ArrowUp":
          event.preventDefault();
          logUi("keyboard-shortcut:volume-up");
          changeVolume(volume + 0.05);
          break;
      }
    };

    window.addEventListener("keydown", handleShortcut);
    return () => window.removeEventListener("keydown", handleShortcut);
  }, [snapshot, path, pendingSeek, volume]);

  const releaseWindow = () => { logUi("window-release-to-tray"); void invoke("release_main_window"); };
  const startWindowDrag = (event: MouseEvent<HTMLElement>) => {
    if ((event.target as HTMLElement).closest("button")) return;
    logUi("titlebar-drag-start");
    void getCurrentWindow().startDragging();
  };
  const logContentScroll = () => {
    if (scrollLogTimer.current !== null) return;
    logUi("content-scroll");
    scrollLogTimer.current = window.setTimeout(() => { scrollLogTimer.current = null; }, 1_000);
  };

  return (
    <main className="shell" onScroll={logContentScroll}>
      <header className="titlebar" data-tauri-drag-region onMouseDown={startWindowDrag}>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark" aria-hidden="true">O</span>
          <span>OBSIDIAN</span>
        </div>
        <div className="window-actions">
          <button aria-label="Minimize to tray" title="Minimize to tray" onClick={releaseWindow}>−</button>
          <button aria-label="Maximize or restore" title="Maximize / Restore" onClick={async () => { const window = getCurrentWindow(); const wasMaximized = await window.isMaximized(); void invoke("log_dev_event", { event: wasMaximized ? "window-restore" : "window-maximize" }); await window.toggleMaximize(); }}>□</button>
          <button className="close" aria-label="Close to tray" title="Close to tray" onClick={releaseWindow}>×</button>
        </div>
      </header>

      <section className="player">
        <div className="eyebrow">LOCAL AUDIO · FLOAT32 OUTPUT</div>
        <h1>Obsidian Music</h1>

        <section className="provider-search">
          <label htmlFor="provider-query">Search catalogs</label>
          <div className="path-row"><input id="provider-query" value={query} onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === "Enter") void search(); }} placeholder="Track, artist, or album" /><button className="primary-button" onClick={() => void search()} disabled={!query.trim()}>Search</button></div>
          <div className="provider-toggles">
            {(["enable_monochrome", "enable_jiosaavn", "enable_youtube"] as const).map((key) => <label className="toggle-control" key={key}><input type="checkbox" checked={providerToggles[key]} onChange={e => { const enabled = e.target.checked; void invoke("log_dev_event", { event: `provider-toggle:${key}:${enabled ? "on" : "off"}` }); setProviderToggles(v => ({ ...v, [key]: enabled })); }} />{key === "enable_jiosaavn" ? "JioSaavn" : key === "enable_monochrome" ? "Monochrome" : "YouTube"}<small>{providerToggles[key] ? "ON" : "OFF"}</small></label>)}
          </div>
          <div className="path-row"><input aria-label="Self-hosted addon URL" value={providerToggles.addon_url ?? ""} onChange={e => setProviderToggles(v => ({ ...v, addon_url: e.target.value || null }))} placeholder="Optional self-hosted addon URL" /><button className="secondary-button" onClick={() => void runCommand("set_provider_config", { config: providerToggles })}>Apply providers</button></div>
          {results.length > 0 && <div className="search-results">{results.map((candidate, index) => <div className="search-result-row" key={`${candidate.source_kind}:${candidate.provider_id}:${index}`}><button className="result-play" onClick={() => void playCandidate(candidate)}><span><strong>{candidate.title}</strong><small>{candidate.artist} · {candidate.source_kind.replace("_", " ")}</small></span><span>PLAY →</span></button><button className="result-queue" title={`Queue ${candidate.title} as the next track`} onClick={() => void queueRemoteCandidate(candidate, false)}>QUEUE</button><button className="result-crossfade" title={`Crossfade to ${candidate.title}`} onClick={() => void queueRemoteCandidate(candidate, true)}>FADE</button></div>)}</div>}
        </section>

        <div className="track-picker">
          <label htmlFor="audio-path">Audio file path</label>
          <div className="path-row">
            <input
              id="audio-path"
              value={path}
              onChange={(event) => setPath(event.target.value)}
              onKeyDown={(event) => { if (event.key === "Enter") play(); }}
              placeholder="C:\\Music\\track.flac"
              spellCheck={false}
            />
            <button className="primary-button" onClick={play} disabled={!path.trim()}>Load & Play</button>
          </div>
        </div>

        <div className="track-info">
          <div>
            <span className="info-label">SOURCE</span>
            <strong>{snapshot.track ? `${snapshot.track.sample_rate.toLocaleString()} Hz` : "—"}</strong>
          </div>
          <div>
            <span className="info-label">BIT DEPTH</span>
            <strong>{snapshot.track?.bits_per_sample ? `${snapshot.track.bits_per_sample}-bit` : "—"}</strong>
          </div>
          <div>
            <span className="info-label">CHANNELS</span>
            <strong>{snapshot.track?.channels ?? "—"}</strong>
          </div>
          <div>
            <span className="info-label">OUTPUT</span>
            <strong>{snapshot.output_sample_rate ? `${snapshot.output_sample_rate.toLocaleString()} Hz` : "—"}</strong>
          </div>
        </div>
        {providerBadge && <div className="provider-badge">{providerBadge}</div>}

        <div className="transport">
          <input
            aria-label="Seek position"
            className="seek-slider"
            type="range"
            min={0}
            max={maxDuration || 1}
            step={100}
            value={Math.min(shownPosition, maxDuration || 1)}
            disabled={!snapshot.track}
            onChange={(event) => {
              setPendingSeek(null);
              setSeekDraft(Number(event.currentTarget.value));
            }}
            onPointerUp={(event) => commitSeek(Number(event.currentTarget.value))}
            onPointerCancel={(event) => commitSeek(Number(event.currentTarget.value))}
            onKeyUp={(event) => commitSeek(Number(event.currentTarget.value))}
            onBlur={() => {
              if (seekDraft !== null) commitSeek();
            }}
          />
          <div className="time-readout">
            <span>{formatTime(shownPosition)}</span>
            <span>{formatTime(maxDuration)}</span>
          </div>

          <div className="controls-row">
            <div className="buttons">
              <button className="transport-button play-button" onClick={play} disabled={!path.trim()} aria-label="Play file" title="Load and play file">▶</button>
              {snapshot.state === "playing" ? (
                <button className="transport-button" onClick={() => void runCommand("pause")} aria-label="Pause">Ⅱ</button>
              ) : (
                <button className="transport-button" onClick={() => void runCommand("resume")} aria-label="Resume" disabled={!snapshot.track}>▶</button>
              )}
              <button className="transport-button" onClick={() => void runCommand("stop")} aria-label="Stop" disabled={!snapshot.track}>■</button>
            </div>
            <div className="volume-control">
              <span aria-hidden="true">VOL</span>
              <input
                aria-label="Volume"
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={volume}
                onChange={(event) => changeVolume(Number(event.target.value))}
              />
              <span>{Math.round(volume * 100)}%</span>
            </div>
          </div>
        </div>

        <section className="dsp-panel">
          <div className="next-track">
            <label htmlFor="next-audio-path">Next track</label>
            <div className="path-row">
              <input id="next-audio-path" value={nextPath} onChange={(event) => { setNextPath(event.target.value); if (event.target.value.trim()) setNextCandidate(null); }} placeholder="Local path, or queue a search result below" spellCheck={false} />
              <button className="secondary-button" onClick={() => { setNextCandidate(null); void runCommand("queue_next_file", { path: nextPath.trim() }); }} disabled={!nextPath.trim()}>Queue Next</button>
              <button className="primary-button" onClick={() => void crossfadeNow()} disabled={!nextPath.trim() && !nextCandidate}>Crossfade Now</button>
            </div>
            {nextCandidate && <p className="queued-track">Remote next: {nextCandidate.title} · {nextCandidate.source_kind.replace("_", " ")}</p>}
            <div className="fade-settings">
              <label>Transition
                <select value={crossfadeStyle} onChange={(event) => setCrossfadeStyle(event.target.value)}>
                  <option value="gapless">Gapless</option>
                  <option value="equal_power">Equal power</option>
                  <option value="dj_sweep">DJ sweep</option>
                  <option value="dj_bass_handoff">Bass handoff</option>
                  <option value="dj_echo_ride">Echo ride</option>
                </select>
              </label>
              <label>Fade {crossfadeMs / 1000}s
                <input type="range" min={4000} max={12000} step={500} value={crossfadeMs} onChange={(event) => setCrossfadeMs(Number(event.target.value))} />
              </label>
            </div>
          </div>

          <div className="dsp-controls">
            <label className="toggle-control"><input type="checkbox" checked={spatialEnabled} onChange={(event) => { const enabled = event.target.checked; setSpatialEnabled(enabled); void runCommand("set_spatial_audio", { enabled }); }} /> Spatial Audio</label>
            <label className="toggle-control"><input type="checkbox" checked={eqEnabled} onChange={(event) => { const enabled = event.target.checked; setEqEnabled(enabled); void runCommand("set_eq_enabled", { enabled }); }} /> 16-band EQ</label>
            <div className="eq-presets">
              <button className="secondary-button" onClick={() => applyEqPreset("bass")}>Bass</button>
              <button className="secondary-button" onClick={() => applyEqPreset("mid")}>Mid</button>
              <button className="secondary-button" onClick={() => applyEqPreset("treble")}>Treble</button>
              <button className="secondary-button" onClick={() => { setEqGains([0, 0, 0]); void runCommand("reset_eq"); }}>Reset EQ</button>
            </div>
            <div className="eq-bands">
              {[{ label: "Bass", index: 0, freq: 90 }, { label: "Mid", index: 5, freq: 1_000 }, { label: "Treble", index: 11, freq: 8_000 }].map((band, slot) => (
                <label key={band.label}>{band.label} {eqGains[slot] > 0 ? "+" : ""}{eqGains[slot]} dB
                  <input type="range" min={-15} max={15} step={0.5} value={eqGains[slot]} onChange={(event) => { const gain = Number(event.target.value); setEqGains((values) => values.map((value, i) => i === slot ? gain : value)); setEqBand(band.index, band.freq, gain); }} />
                </label>
              ))}
            </div>
          </div>
        </section>

        <div className="engine-status">
          <span className={`status-dot ${snapshot.state}`} />
          <span>Audio Engine: {snapshot.state[0].toUpperCase() + snapshot.state.slice(1)}</span>
          {snapshot.track && <span className="status-separator">·</span>}
          {snapshot.track && <span>{snapshot.track.channels} ch</span>}
        </div>
        {(commandError || snapshot.error) && <p className="error-message">{commandError || snapshot.error}</p>}
      </section>

      <footer>Space Play/Pause · Arrows seek/volume · Dual-deck DSP test console</footer>
    </main>
  );
}
