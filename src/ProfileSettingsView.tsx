import { useEffect, useState, type ReactNode } from "react";
import { IconChevronDown, IconLayers, IconWaveform } from "./Icons";
import type { GlassMode } from "@/components/liquid-glass/LiquidGlassSurface";

export type ObsidianSettings = {
  // Playback
  automixEnabled: boolean;
  dynamicAnalysis: boolean;
  automixPerformance: "balanced" | "high_accuracy" | "low_power";
  skipSilence: boolean;
  outputPrecision: "auto" | "float32" | "pcm24" | "pcm16";
  // Audio Quality
  wifiQuality: "low" | "normal" | "high" | "lossless" | "hi_res";
  cellularQuality: "low" | "normal" | "high" | "lossless" | "hi_res";
  dolbyAtmos: boolean;
  bitPerfect: boolean;
  focusQuality: boolean;
  // Native Lossless
  nativeLosslessQuality: "auto" | "flac_16" | "flac_24";
  // Downloads
  downloadQuality: "high" | "lossless" | "hi_res";
  downloadWifiOnly: boolean;
  downloadLocation: string;
  // Appearance
  glassMode: GlassMode;
  canvasOverCellular: boolean;
  canvasInLyrics: boolean;
  prioritizeVideoCanvas: boolean;
  reducedEffects: boolean;
  syncedLyrics: boolean;
  blurUnfocusedLyrics: boolean;
  lyricsSources: string[];
  translationLanguage: string;
  lyricsStyle: "apple_music" | "classic" | "neon_rain";
  linearProgressBar: boolean;
  liveBackground: boolean;
  immersivePlayerMode: boolean;
  musicChangeTransition: "fade" | "slide" | "scale" | "none";
};

export const DEFAULT_SETTINGS: ObsidianSettings = {
  automixEnabled: true,
  dynamicAnalysis: true,
  automixPerformance: "balanced",
  skipSilence: false,
  outputPrecision: "float32",
  wifiQuality: "hi_res",
  cellularQuality: "high",
  dolbyAtmos: false,
  bitPerfect: false,
  focusQuality: true,
  nativeLosslessQuality: "auto",
  downloadQuality: "lossless",
  downloadWifiOnly: true,
  downloadLocation: "%LOCALAPPDATA%\\ObsidianMusic\\downloads",
  glassMode: "liquid_glass",
  canvasOverCellular: false,
  canvasInLyrics: true,
  prioritizeVideoCanvas: true,
  reducedEffects: false,
  syncedLyrics: true,
  blurUnfocusedLyrics: true,
  lyricsSources: ["LRCLib", "BiniLyrics", "LyricsPlus", "Unison", "PaxSenix", "LRC.red", "YouTube"],
  translationLanguage: "Off",
  lyricsStyle: "apple_music",
  linearProgressBar: false,
  liveBackground: true,
  immersivePlayerMode: true,
  musicChangeTransition: "fade",
};

const STORAGE_KEY = "obsidian.settings.v1";
const ALL_LYRICS_SOURCES = ["LRCLib", "BiniLyrics", "LyricsPlus", "Unison", "PaxSenix", "LRC.red", "YouTube"];

export function loadObsidianSettings(): ObsidianSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    return { ...DEFAULT_SETTINGS, ...JSON.parse(raw) };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

type Props = {
  spatialEnabled: boolean;
  onToggleSpatial: (enabled: boolean) => void;
  canvasEnabled: boolean;
  onToggleCanvas: (enabled: boolean) => void;
  glassMode: GlassMode;
  onGlassModeChange: (mode: GlassMode) => void;
  crossfadeMs: number;
  onCrossfadeMsChange: (ms: number) => void;
  crossfadeStyle: string;
  onCrossfadeStyleChange: (style: string) => void;
  audioSummary: string;
  onOpenEqualizer: () => void;
  onOpenSources: () => void;
  onExportBackup: () => void;
  onImportBackup: (file: File) => void;
};

function ToggleRow({
  title,
  subtitle,
  checked,
  onChange,
  indent = false,
  badge,
}: {
  title: string;
  subtitle?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  indent?: boolean;
  badge?: string;
}) {
  return (
    <div className={`ps-row${indent ? " indent" : ""}`}>
      <div className="ps-row-text">
        <div className="ps-row-title-line">
          <strong>{title}</strong>
          {badge && <span className="ps-badge">{badge}</span>}
        </div>
        {subtitle && <small>{subtitle}</small>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={title}
        className={`ps-switch${checked ? " on" : ""}`}
        onClick={() => onChange(!checked)}
      >
        <span className="ps-switch-thumb" />
      </button>
    </div>
  );
}

function SelectRow<T extends string>({
  title,
  subtitle,
  value,
  options,
  onChange,
  badge,
}: {
  title: string;
  subtitle?: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
  badge?: string;
}) {
  return (
    <div className="ps-row">
      <div className="ps-row-text">
        <div className="ps-row-title-line">
          <strong>{title}</strong>
          {badge && <span className="ps-badge active">{badge}</span>}
        </div>
        {subtitle && <small>{subtitle}</small>}
      </div>
      <select
        className="ps-select"
        aria-label={title}
        value={value}
        onChange={(e) => onChange(e.target.value as T)}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </div>
  );
}

function ActionRow({
  title,
  subtitle,
  actionLabel = "Open",
  onClick,
  icon,
}: {
  title: string;
  subtitle?: string;
  actionLabel?: string;
  onClick: () => void;
  icon?: ReactNode;
}) {
  return (
    <button type="button" className="ps-row ps-row-btn" onClick={onClick}>
      {icon && <span className="ps-row-icon">{icon}</span>}
      <div className="ps-row-text">
        <strong>{title}</strong>
        {subtitle && <small>{subtitle}</small>}
      </div>
      <span className="ps-row-action">{actionLabel} →</span>
    </button>
  );
}

export function ProfileSettingsView({
  spatialEnabled,
  onToggleSpatial,
  canvasEnabled,
  onToggleCanvas,
  glassMode,
  onGlassModeChange,
  crossfadeMs,
  onCrossfadeMsChange,
  crossfadeStyle,
  onCrossfadeStyleChange,
  audioSummary,
  onOpenEqualizer,
  onOpenSources,
  onExportBackup,
  onImportBackup,
}: Props) {
  const [settings, setSettings] = useState<ObsidianSettings>(loadObsidianSettings);
  const [openModal, setOpenModal] = useState<null | "lyrics_sources" | "update" | "about">(null);
  const [statusNote, setStatusNote] = useState<string | null>(null);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore storage quota errors
    }
  }, [settings]);

  const update = <K extends keyof ObsidianSettings>(key: K, value: ObsidianSettings[K]) => {
    setSettings((prev) => ({ ...prev, [key]: value }));
  };

  const toggleLyricsSource = (src: string) => {
    setSettings((prev) => {
      const exists = prev.lyricsSources.includes(src);
      const next = exists
        ? prev.lyricsSources.filter((s) => s !== src)
        : [...prev.lyricsSources, src];
      return { ...prev, lyricsSources: next.length > 0 ? next : [src] };
    });
  };

  return (
    <div className="profile-view">
      <div className="stage-header">
        <div>
          <div className="eyebrow">OBSIDIAN DESKTOP · V0.1.0</div>
          <h1>Profile & Settings</h1>
        </div>
        {statusNote && <span className="ps-status-toast">{statusNote}</span>}
      </div>

      {/* PLAYBACK */}
      <section className="ps-section">
        <div className="ps-section-title">PLAYBACK</div>
        <div className="ps-card">
          <ToggleRow
            title="AutoMix [Beta]"
            subtitle="Beat-matched phrase transitions and crossfading between tracks"
            checked={settings.automixEnabled}
            onChange={(v) => update("automixEnabled", v)}
          />
          {settings.automixEnabled && (
            <>
              <ToggleRow
                indent
                title="Dynamic Analysis"
                subtitle="Analyze BPM, key, energy curves, and vocal windows in background"
                checked={settings.dynamicAnalysis}
                onChange={(v) => update("dynamicAnalysis", v)}
              />
              <div className="ps-row indent">
                <div className="ps-row-text">
                  <strong>Fallback Transition Time</strong>
                  <small>{(crossfadeMs / 1000).toFixed(1)}s crossfade duration</small>
                </div>
                <input
                  className="obsidian-range ps-slider"
                  type="range"
                  min={4000}
                  max={12000}
                  step={500}
                  value={crossfadeMs}
                  onChange={(e) => onCrossfadeMsChange(Number(e.target.value))}
                />
              </div>
              <SelectRow
                title="Transition Style"
                subtitle="Active dual-deck DSP crossfade curve"
                value={crossfadeStyle}
                options={[
                  { value: "gapless", label: "Gapless" },
                  { value: "equal_power", label: "Equal power" },
                  { value: "dj_sweep", label: "DJ sweep" },
                  { value: "dj_bass_handoff", label: "Bass handoff" },
                  { value: "dj_echo_ride", label: "Echo ride" },
                ]}
                onChange={onCrossfadeStyleChange}
              />
            </>
          )}
          <SelectRow
            title="AutoMix Performance"
            subtitle="Trade CPU usage for beat/key analysis precision"
            value={settings.automixPerformance}
            options={[
              { value: "balanced", label: "Balanced" },
              { value: "high_accuracy", label: "High Accuracy" },
              { value: "low_power", label: "Low Power" },
            ]}
            onChange={(v) => update("automixPerformance", v)}
          />
          <ToggleRow
            title="Skip Silence"
            subtitle="Automatically trim silent gaps at track edges"
            checked={settings.skipSilence}
            onChange={(v) => update("skipSilence", v)}
          />
          <ToggleRow
            title="Spatial Audio"
            subtitle="Mid-Side widening & binaural headphone crossfeed"
            checked={spatialEnabled}
            onChange={onToggleSpatial}
          />
          <SelectRow
            title="Output Precision"
            subtitle="Internal audio pipeline bit precision"
            value={settings.outputPrecision}
            options={[
              { value: "auto", label: "Auto" },
              { value: "float32", label: "Float32" },
              { value: "pcm24", label: "24-bit PCM" },
              { value: "pcm16", label: "16-bit PCM" },
            ]}
            onChange={(v) => update("outputPrecision", v)}
          />
          <ActionRow
            title="Audio Pipeline"
            subtitle={audioSummary}
            actionLabel="Inspect"
            onClick={onOpenEqualizer}
            icon={<IconWaveform size={17} />}
          />
          <ActionRow
            title="Equalizer"
            subtitle="16-band parametric EQ, Jadoo DSP, loudness & AutoEQ profiles"
            actionLabel="Open"
            onClick={onOpenEqualizer}
          />
          <ActionRow
            title="Sources"
            subtitle="Monochrome, JioSaavn, YouTube, self-hosted addon & playlist import"
            actionLabel="Manage"
            onClick={onOpenSources}
            icon={<IconLayers size={17} />}
          />
        </div>
      </section>

      {/* AUDIO QUALITY */}
      <section className="ps-section">
        <div className="ps-section-title">AUDIO QUALITY</div>
        <div className="ps-card">
          <SelectRow
            title="On Wi-Fi"
            badge="In use"
            subtitle="Preferred streaming quality on Wi-Fi / Ethernet"
            value={settings.wifiQuality}
            options={[
              { value: "low", label: "Low (96 kbps)" },
              { value: "normal", label: "Normal (160 kbps)" },
              { value: "high", label: "High (320 kbps)" },
              { value: "lossless", label: "Lossless (16-bit FLAC)" },
              { value: "hi_res", label: "Hi-Res Lossless (24-bit)" },
            ]}
            onChange={(v) => update("wifiQuality", v)}
          />
          <SelectRow
            title="On mobile data"
            subtitle="Preferred streaming quality on metered connections"
            value={settings.cellularQuality}
            options={[
              { value: "low", label: "Low (96 kbps)" },
              { value: "normal", label: "Normal (160 kbps)" },
              { value: "high", label: "High (320 kbps)" },
              { value: "lossless", label: "Lossless (16-bit FLAC)" },
              { value: "hi_res", label: "Hi-Res Lossless (24-bit)" },
            ]}
            onChange={(v) => update("cellularQuality", v)}
          />
          <ToggleRow
            title="Dolby Atmos"
            subtitle="Prefer spatial / Atmos streams when device supports it"
            checked={settings.dolbyAtmos}
            onChange={(v) => update("dolbyAtmos", v)}
          />
          <ToggleRow
            title="Bit-Perfect"
            subtitle="Bypass OS mixer resampling via WASAPI Exclusive mode"
            checked={settings.bitPerfect}
            onChange={(v) => update("bitPerfect", v)}
          />
          <ToggleRow
            title="Focus Quality"
            subtitle="Hold highest available source tier when siblings match"
            checked={settings.focusQuality}
            onChange={(v) => update("focusQuality", v)}
          />
        </div>
      </section>

      {/* NATIVE LOSSLESS */}
      <section className="ps-section">
        <div className="ps-section-title">NATIVE LOSSLESS</div>
        <div className="ps-card">
          <ActionRow
            title="Native Lossless Session"
            subtitle="Configure and persist Monochrome lossless session tokens"
            actionLabel="Auth Bridge"
            onClick={onOpenSources}
          />
          <SelectRow
            title="Native Lossless Quality"
            subtitle="Target FLAC depth for native lossless streams"
            value={settings.nativeLosslessQuality}
            options={[
              { value: "auto", label: "Auto (Highest)" },
              { value: "flac_16", label: "FLAC 16-bit / 44.1kHz" },
              { value: "flac_24", label: "FLAC 24-bit Hi-Res" },
            ]}
            onChange={(v) => update("nativeLosslessQuality", v)}
          />
          <ActionRow
            title="Verify Native Lossless"
            subtitle="Open challenge verification in Sources & Auth Bridge"
            actionLabel="Verify"
            onClick={onOpenSources}
          />
        </div>
      </section>

      {/* DOWNLOADS */}
      <section className="ps-section">
        <div className="ps-section-title">DOWNLOADS</div>
        <div className="ps-card">
          <SelectRow
            title="Download Quality"
            subtitle="Audio tier saved for offline playback"
            value={settings.downloadQuality}
            options={[
              { value: "high", label: "High (320 kbps)" },
              { value: "lossless", label: "Lossless (16-bit FLAC)" },
              { value: "hi_res", label: "Hi-Res Lossless (24-bit)" },
            ]}
            onChange={(v) => update("downloadQuality", v)}
          />
          <ToggleRow
            title="Download over Wi-Fi only"
            badge={settings.downloadWifiOnly ? "Blocking" : undefined}
            subtitle="Pause offline downloads when on a metered connection"
            checked={settings.downloadWifiOnly}
            onChange={(v) => update("downloadWifiOnly", v)}
          />
          <div className="ps-row">
            <div className="ps-row-text">
              <strong>Download Location</strong>
              <small>{settings.downloadLocation}</small>
            </div>
            <input
              className="ps-text-input"
              aria-label="Download Location"
              value={settings.downloadLocation}
              onChange={(e) => update("downloadLocation", e.target.value)}
            />
          </div>
        </div>
      </section>

      {/* APPEARANCE */}
      <section className="ps-section">
        <div className="ps-section-title">APPEARANCE</div>
        <div className="ps-card">
          <div className="ps-row ps-material-row">
            <div className="ps-row-text">
              <div className="ps-row-title-line">
                <strong>Surface Material (Fluid UI)</strong>
                <span className="ps-badge active">Live</span>
              </div>
              <small>Switch between refracting Liquid Glass, lightweight Frosted CSS, or flat Pure OLED</small>
            </div>
            <div className="ps-segmented" role="radiogroup" aria-label="Surface Material">
              {(
                [
                  { id: "liquid_glass", label: "Liquid Glass" },
                  { id: "frosted", label: "Frosted" },
                  { id: "pure_oled", label: "Pure OLED" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={glassMode === opt.id}
                  className={`ps-seg-btn${glassMode === opt.id ? " active" : ""}`}
                  onClick={() => {
                    update("glassMode", opt.id);
                    onGlassModeChange(opt.id);
                  }}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>
          <ToggleRow
            title="Animated cover art"
            subtitle="Looping Spotify Canvas video artwork in player & dock"
            checked={canvasEnabled}
            onChange={onToggleCanvas}
          />
          {canvasEnabled && (
            <>
              <ToggleRow
                indent
                title="Stream over cellular"
                subtitle="Allow Canvas video fetching on metered networks"
                checked={settings.canvasOverCellular}
                onChange={(v) => update("canvasOverCellular", v)}
              />
              <ToggleRow
                indent
                title="Canvas in Lyrics"
                subtitle="Render looping Canvas backdrop behind synced lyrics"
                checked={settings.canvasInLyrics}
                onChange={(v) => update("canvasInLyrics", v)}
              />
              <ActionRow
                title="Set up Spotify Canvas"
                subtitle="Paste your sp_dc cookie in Sources → Auth Bridge"
                actionLabel="Configure"
                onClick={onOpenSources}
              />
              <ToggleRow
                indent
                title="Prioritize Video Canvas"
                subtitle="Prefer video loops over static animated artwork"
                checked={settings.prioritizeVideoCanvas}
                onChange={(v) => update("prioritizeVideoCanvas", v)}
              />
            </>
          )}
          <ToggleRow
            title="Reduced effects"
            subtitle="Tone down blur passes and ambient glow for low-power GPUs"
            checked={settings.reducedEffects}
            onChange={(v) => update("reducedEffects", v)}
          />
          <ToggleRow
            title="Synced lyrics"
            subtitle="Enable line- and word-synced lyrics scrolling"
            checked={settings.syncedLyrics}
            onChange={(v) => update("syncedLyrics", v)}
          />
          {settings.syncedLyrics && (
            <>
              <ToggleRow
                indent
                title="Blur unfocused lyrics"
                subtitle="Apply progressive depth blur to inactive lyric lines"
                checked={settings.blurUnfocusedLyrics}
                onChange={(v) => update("blurUnfocusedLyrics", v)}
              />
              <ActionRow
                title="Lyrics sources"
                subtitle={settings.lyricsSources.join(", ")}
                actionLabel="Choose"
                onClick={() => setOpenModal("lyrics_sources")}
              />
              <SelectRow
                title="Translation language"
                subtitle="Show translated subtitle lines when available"
                value={settings.translationLanguage}
                options={[
                  { value: "Off", label: "Off" },
                  { value: "English", label: "English" },
                  { value: "Hindi", label: "Hindi" },
                  { value: "Spanish", label: "Spanish" },
                  { value: "Japanese", label: "Japanese" },
                  { value: "Korean", label: "Korean" },
                  { value: "French", label: "French" },
                  { value: "German", label: "German" },
                ]}
                onChange={(v) => update("translationLanguage", v)}
              />
            </>
          )}
          <SelectRow
            title="Lyrics Style"
            subtitle="Visual renderer for live synced lyrics"
            value={settings.lyricsStyle}
            options={[
              { value: "apple_music", label: "Apple Music" },
              { value: "classic", label: "Classic" },
              { value: "neon_rain", label: "Neon Rain" },
            ]}
            onChange={(v) => update("lyricsStyle", v)}
          />
          <ToggleRow
            title="Linear Progress Bar"
            subtitle="Use a minimal hairline scrub bar instead of thick pill"
            checked={settings.linearProgressBar}
            onChange={(v) => update("linearProgressBar", v)}
          />
          <ToggleRow
            title="Live Background"
            subtitle="Dynamic artwork-tinted aura behind player surfaces"
            checked={settings.liveBackground}
            onChange={(v) => update("liveBackground", v)}
          />
          <ToggleRow
            title="Immersive Player Mode"
            subtitle="Full-bleed artwork & lyric sheet when expanded"
            checked={settings.immersivePlayerMode}
            onChange={(v) => update("immersivePlayerMode", v)}
          />
          <SelectRow
            title="Music Change Transition"
            subtitle="Animation when advancing to the next track"
            value={settings.musicChangeTransition}
            options={[
              { value: "fade", label: "Fade" },
              { value: "slide", label: "Slide" },
              { value: "scale", label: "Scale" },
              { value: "none", label: "None" },
            ]}
            onChange={(v) => update("musicChangeTransition", v)}
          />
        </div>
      </section>

      {/* YOUR DATA */}
      <section className="ps-section">
        <div className="ps-section-title">YOUR DATA</div>
        <div className="ps-card">
          <ActionRow
            title="Export Data (JSON)"
            subtitle="Backup listening history, playlists, and settings to a JSON file"
            actionLabel="Export"
            onClick={() => {
              onExportBackup();
              setStatusNote("Backup JSON exported");
              setTimeout(() => setStatusNote(null), 2500);
            }}
          />
          <label className="ps-row ps-row-btn">
            <div className="ps-row-text">
              <strong>Import Data (JSON)</strong>
              <small>Restore preferences and backup data from a JSON file</small>
            </div>
            <span className="ps-row-action">Import →</span>
            <input
              type="file"
              accept="application/json,.json"
              style={{ display: "none" }}
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) {
                  onImportBackup(file);
                  setStatusNote("Backup imported");
                  setTimeout(() => setStatusNote(null), 2500);
                }
                e.currentTarget.value = "";
              }}
            />
          </label>
        </div>
      </section>

      {/* MORE */}
      <section className="ps-section">
        <div className="ps-section-title">MORE</div>
        <div className="ps-card">
          <ActionRow
            title="Check Update"
            subtitle="Current build: v0.1.0 (Desktop Nightly)"
            actionLabel="Check"
            onClick={() => setOpenModal("update")}
          />
          <ActionRow
            title="About Us"
            subtitle="V0.1.0 • App details, licenses, and contributors"
            actionLabel="View"
            onClick={() => setOpenModal("about")}
          />
        </div>
      </section>

      {/* Inline Dialog Modals */}
      {openModal && (
        <div className="ps-modal-backdrop" onClick={() => setOpenModal(null)}>
          <div className="ps-modal" onClick={(e) => e.stopPropagation()}>
            <div className="ps-modal-head">
              <h3>
                {openModal === "lyrics_sources"
                  ? "Lyrics Sources"
                  : openModal === "update"
                    ? "Check Update"
                    : "About Obsidian Desktop"}
              </h3>
              <button className="inspector-close" onClick={() => setOpenModal(null)}>
                <IconChevronDown size={16} />
              </button>
            </div>
            {openModal === "lyrics_sources" && (
              <div className="ps-modal-body">
                {ALL_LYRICS_SOURCES.map((src) => (
                  <ToggleRow
                    key={src}
                    title={src}
                    checked={settings.lyricsSources.includes(src)}
                    onChange={() => toggleLyricsSource(src)}
                  />
                ))}
              </div>
            )}
            {openModal === "update" && (
              <div className="ps-modal-body">
                <p>You are running <strong>Obsidian Music Desktop v0.1.0</strong> (Tauri v2 + Rust Float32 engine).</p>
                <p style={{ color: "var(--obs-text-muted)" }}>Auto-updater channel integration is queued for the release milestone.</p>
              </div>
            )}
            {openModal === "about" && (
              <div className="ps-modal-body">
                <p><strong>Obsidian Music Desktop</strong> — native Rust & Tauri v2 desktop port of Obsidian-Music.</p>
                <p style={{ color: "var(--obs-text-muted)" }}>
                  Pure OLED black UI, dual-deck Float32 DSP engine, 16-band PEQ, Jadoo psychoacoustic DSP, multi-provider search (Monochrome, JioSaavn, YouTube, self-hosted addons), synced lyrics, offline FLAC cache, and Spotify Canvas.
                </p>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
