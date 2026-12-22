import { useEffect, useState, type ReactNode } from "react";
import {
  IconArrowLeft,
  IconChevronRight,
  IconDownload,
  IconGauge,
  IconInfo,
  IconLayers,
  IconLogOut,
  IconSliders,
  IconSmartphone,
  IconSparkle,
  IconSpatial,
  IconUpload,
  IconUserFilled,
  IconVolumeOff,
  IconWaveform,
} from "./Icons";
import {
  GlassDialog,
  GlassDialogClose,
  GlassDialogContent,
  GlassDialogDescription,
  GlassDialogFooter,
  GlassDialogTitle,
} from "@/components/liquid-glass/glass-dialog";
import { GlassTabs } from "@/components/liquid-glass/glass-tabs";
import { RangeSlider } from "@/components/liquid-glass/controls/RangeSlider";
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

type SettingsPage = "hub" | "playback" | "audio_quality" | "downloads" | "appearance";

type PickerConfig = {
  title: string;
  description?: string;
  value: string;
  options: Array<{ value: string; label: string }>;
  onSelect: (value: string) => void;
};

const AUTOMIX_PERF_OPTIONS = [
  { value: "balanced", label: "Performance" },
  { value: "high_accuracy", label: "High Accuracy" },
  { value: "low_power", label: "Low Power" },
] as const;

const OUTPUT_PRECISION_OPTIONS = [
  { value: "auto", label: "Auto" },
  { value: "float32", label: "32-bit float" },
  { value: "pcm24", label: "24-bit PCM" },
  { value: "pcm16", label: "16-bit PCM" },
] as const;

const TRANSITION_STYLE_OPTIONS = [
  { value: "gapless", label: "Gapless" },
  { value: "equal_power", label: "Equal power" },
  { value: "dj_sweep", label: "DJ sweep" },
  { value: "dj_bass_handoff", label: "Bass handoff" },
  { value: "dj_echo_ride", label: "Echo ride" },
] as const;

const QUALITY_OPTIONS = [
  { value: "low", label: "Low (96 kbps)" },
  { value: "normal", label: "Normal (160 kbps)" },
  { value: "high", label: "High (320 kbps)" },
  { value: "lossless", label: "Lossless (16-bit)" },
  { value: "hi_res", label: "Hi-Res (24-bit)" },
] as const;

const DOWNLOAD_QUALITY_OPTIONS = [
  { value: "high", label: "High (320 kbps)" },
  { value: "lossless", label: "Lossless (16-bit)" },
  { value: "hi_res", label: "Hi-Res (24-bit)" },
] as const;

const NATIVE_LOSSLESS_OPTIONS = [
  { value: "auto", label: "Auto (Highest)" },
  { value: "flac_16", label: "FLAC 16-bit" },
  { value: "flac_24", label: "FLAC 24-bit" },
] as const;

const LYRICS_STYLE_OPTIONS = [
  { value: "apple_music", label: "Apple Music" },
  { value: "classic", label: "Classic" },
  { value: "neon_rain", label: "Neon Rain" },
] as const;

const TRANSLATION_OPTIONS = [
  { value: "Off", label: "Off" },
  { value: "English", label: "English" },
  { value: "Hindi", label: "Hindi" },
  { value: "Spanish", label: "Spanish" },
  { value: "Japanese", label: "Japanese" },
  { value: "Korean", label: "Korean" },
  { value: "French", label: "French" },
  { value: "German", label: "German" },
] as const;

const MUSIC_TRANSITION_OPTIONS = [
  { value: "fade", label: "Fade" },
  { value: "slide", label: "Slide" },
  { value: "scale", label: "Scale" },
  { value: "none", label: "None" },
] as const;

function labelOf(options: ReadonlyArray<{ value: string; label: string }>, value: string): string {
  return options.find((o) => o.value === value)?.label ?? value;
}

function PillSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`obs-pill-switch${checked ? " on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span className="obs-pill-switch-thumb" />
    </button>
  );
}

function SettingsIconBadge({ children }: { children: ReactNode }) {
  return <span className="obs-set-icon-badge">{children}</span>;
}

function HubNavRow({
  title,
  onClick,
}: {
  title: string;
  onClick: () => void;
}) {
  return (
    <button type="button" className="obs-set-hub-row" onClick={onClick}>
      <span className="obs-set-hub-label">{title}</span>
      <IconChevronRight size={19} className="obs-set-chevron" />
    </button>
  );
}

function ToggleRow({
  icon,
  title,
  subtitle,
  checked,
  onChange,
  indent = false,
}: {
  icon?: ReactNode;
  title: string;
  subtitle?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  indent?: boolean;
}) {
  return (
    <div className={`obs-set-row${indent ? " is-indent" : ""}`}>
      {icon ? <SettingsIconBadge>{icon}</SettingsIconBadge> : indent ? <span className="obs-set-indent-spacer" /> : null}
      <div className="obs-set-row-text">
        <span className="obs-set-row-title">{title}</span>
        {subtitle && <span className="obs-set-row-sub">{subtitle}</span>}
      </div>
      <PillSwitch checked={checked} onChange={onChange} label={title} />
    </div>
  );
}

function ValueRow({
  icon,
  title,
  subtitle,
  valueLabel,
  onClick,
  indent = false,
}: {
  icon?: ReactNode;
  title: string;
  subtitle?: string;
  valueLabel?: string;
  onClick: () => void;
  indent?: boolean;
}) {
  return (
    <button type="button" className={`obs-set-row is-clickable${indent ? " is-indent" : ""}`} onClick={onClick}>
      {icon ? <SettingsIconBadge>{icon}</SettingsIconBadge> : indent ? <span className="obs-set-indent-spacer" /> : null}
      <div className="obs-set-row-text">
        <span className="obs-set-row-title">{title}</span>
        {subtitle && <span className="obs-set-row-sub">{subtitle}</span>}
      </div>
      <span className="obs-set-row-right">
        {valueLabel && <span className="obs-set-row-value">{valueLabel}</span>}
        <IconChevronRight size={18} className="obs-set-chevron" />
      </span>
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
  const [activePage, setActivePage] = useState<SettingsPage>("hub");
  const [openModal, setOpenModal] = useState<null | "lyrics_sources" | "update" | "about">(null);
  const [picker, setPicker] = useState<PickerConfig | null>(null);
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

  const showToast = (msg: string) => {
    setStatusNote(msg);
    setTimeout(() => setStatusNote(null), 2500);
  };

  const renderHub = () => (
    <div className="obs-set-page">
      <div className="obs-set-header">
        <h1 className="obs-set-hub-title">Settings</h1>
        {statusNote && <span className="ps-status-toast">{statusNote}</span>}
      </div>

      <div className="obs-set-profile-card">
        <div className="obs-set-avatar" aria-hidden="true">
          <IconUserFilled size={28} />
        </div>
        <div className="obs-set-profile-meta">
          <strong>rntxpurval</strong>
          <span>@rntxpurval</span>
        </div>
        <button
          type="button"
          className="obs-set-logout-btn"
          aria-label="Manage account sources"
          title="Manage account & sources"
          onClick={onOpenSources}
        >
          <IconLogOut size={21} />
        </button>
      </div>

      <nav className="obs-set-nav-list" aria-label="Settings sections">
        <HubNavRow title="Playback" onClick={() => setActivePage("playback")} />
        <HubNavRow title="Audio Quality" onClick={() => setActivePage("audio_quality")} />
        <HubNavRow title="Downloads" onClick={() => setActivePage("downloads")} />
        <HubNavRow title="Appearance" onClick={() => setActivePage("appearance")} />
      </nav>

      <div className="obs-set-group">
        <div className="obs-set-group-label">YOUR DATA</div>
        <ValueRow
          icon={<IconDownload size={19} />}
          title="Export Data (JSON)"
          subtitle="Backup listening history and feed to a JSON file"
          onClick={() => {
            onExportBackup();
            showToast("Backup JSON exported");
          }}
        />
        <label className="obs-set-row is-clickable">
          <SettingsIconBadge>
            <IconUpload size={19} />
          </SettingsIconBadge>
          <div className="obs-set-row-text">
            <span className="obs-set-row-title">Import Data (JSON)</span>
            <span className="obs-set-row-sub">Restore history and feed from a JSON backup file</span>
          </div>
          <IconChevronRight size={18} className="obs-set-chevron" />
          <input
            type="file"
            accept="application/json,.json"
            style={{ display: "none" }}
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (file) {
                onImportBackup(file);
                showToast("Backup imported");
              }
              e.currentTarget.value = "";
            }}
          />
        </label>
      </div>

      <div className="obs-set-group">
        <div className="obs-set-group-label">MORE</div>
        <ValueRow
          icon={<IconSmartphone size={19} />}
          title="Check Update"
          subtitle="Check for the latest features & updates"
          onClick={() => setOpenModal("update")}
        />
        <ValueRow
          icon={<IconInfo size={19} />}
          title="About Us"
          subtitle="V0.1.0 • App details, licenses, and contributors"
          onClick={() => setOpenModal("about")}
        />
      </div>
    </div>
  );

  const renderSubHeader = (title: string) => (
    <div className="obs-set-sub-header">
      <button
        type="button"
        className="obs-set-back-btn"
        aria-label="Back to Settings"
        onClick={() => setActivePage("hub")}
      >
        <IconArrowLeft size={23} />
      </button>
      <h1 className="obs-set-sub-title">{title}</h1>
      {statusNote && <span className="ps-status-toast">{statusNote}</span>}
    </div>
  );

  const renderPlayback = () => (
    <div className="obs-set-page">
      {renderSubHeader("Playback")}
      <div className="obs-set-flat-list">
        <ToggleRow
          icon={<IconSparkle size={19} />}
          title="AutoMix [Beta]"
          checked={settings.automixEnabled}
          onChange={(v) => update("automixEnabled", v)}
        />
        {settings.automixEnabled && (
          <ToggleRow
            indent
            title="Dynamic Analysis"
            checked={settings.dynamicAnalysis}
            onChange={(v) => update("dynamicAnalysis", v)}
          />
        )}
        <ValueRow
          icon={<IconSliders size={19} />}
          title="AutoMix Performance"
          valueLabel={labelOf(AUTOMIX_PERF_OPTIONS, settings.automixPerformance)}
          onClick={() =>
            setPicker({
              title: "AutoMix Performance",
              description: "Trade CPU usage for beat and key analysis precision.",
              value: settings.automixPerformance,
              options: [...AUTOMIX_PERF_OPTIONS],
              onSelect: (v) => update("automixPerformance", v as ObsidianSettings["automixPerformance"]),
            })
          }
        />
        <ToggleRow
          icon={<IconVolumeOff size={19} />}
          title="Skip Silence"
          checked={settings.skipSilence}
          onChange={(v) => update("skipSilence", v)}
        />
        <ToggleRow
          icon={<IconSpatial size={19} />}
          title="Spatial Audio"
          checked={spatialEnabled}
          onChange={onToggleSpatial}
        />
        <ValueRow
          icon={<IconGauge size={19} />}
          title="Output Precision"
          valueLabel={labelOf(OUTPUT_PRECISION_OPTIONS, settings.outputPrecision)}
          onClick={() =>
            setPicker({
              title: "Output Precision",
              description: "Internal audio pipeline bit precision.",
              value: settings.outputPrecision,
              options: [...OUTPUT_PRECISION_OPTIONS],
              onSelect: (v) => update("outputPrecision", v as ObsidianSettings["outputPrecision"]),
            })
          }
        />
        <ValueRow
          icon={<IconWaveform size={19} />}
          title="Audio Pipeline"
          subtitle={audioSummary}
          onClick={onOpenEqualizer}
        />
        <ValueRow
          icon={<IconSliders size={19} />}
          title="Equalizer"
          onClick={onOpenEqualizer}
        />

        {settings.automixEnabled && (
          <>
            <div className="obs-set-divider" />
            <div className="obs-set-row">
              <SettingsIconBadge>
                <IconSliders size={19} />
              </SettingsIconBadge>
              <div className="obs-set-row-text">
                <span className="obs-set-row-title">Fallback Transition Time</span>
                <span className="obs-set-row-sub">{(crossfadeMs / 1000).toFixed(1)}s crossfade duration</span>
              </div>
              <div className="ps-real-slider">
                {glassMode === "liquid_glass" ? (
                  <RangeSlider
                    value={crossfadeMs / 1000}
                    min={4}
                    max={12}
                    step={0.5}
                    label="Crossfade (s)"
                    theme="dark"
                    size="sm"
                    onChange={(sec) => onCrossfadeMsChange(Math.round(sec * 1000))}
                  />
                ) : (
                  <input
                    type="range"
                    aria-label="Fallback Transition Time"
                    min={4000}
                    max={12000}
                    step={500}
                    value={crossfadeMs}
                    onChange={(e) => onCrossfadeMsChange(Number(e.target.value))}
                  />
                )}
              </div>
            </div>
            <ValueRow
              icon={<IconWaveform size={19} />}
              title="Transition Style"
              valueLabel={labelOf(TRANSITION_STYLE_OPTIONS, crossfadeStyle)}
              onClick={() =>
                setPicker({
                  title: "Transition Style",
                  description: "Active dual-deck DSP crossfade curve.",
                  value: crossfadeStyle,
                  options: [...TRANSITION_STYLE_OPTIONS],
                  onSelect: onCrossfadeStyleChange,
                })
              }
            />
          </>
        )}

        <ValueRow
          icon={<IconLayers size={19} />}
          title="Sources"
          subtitle="Monochrome, JioSaavn, YouTube, self-hosted addon"
          onClick={onOpenSources}
        />
      </div>
    </div>
  );

  const renderAudioQuality = () => (
    <div className="obs-set-page">
      {renderSubHeader("Audio Quality")}
      <div className="obs-set-flat-list">
        <ValueRow
          icon={<IconWaveform size={19} />}
          title="On Wi-Fi"
          valueLabel={labelOf(QUALITY_OPTIONS, settings.wifiQuality)}
          onClick={() =>
            setPicker({
              title: "Wi-Fi Streaming Quality",
              value: settings.wifiQuality,
              options: [...QUALITY_OPTIONS],
              onSelect: (v) => update("wifiQuality", v as ObsidianSettings["wifiQuality"]),
            })
          }
        />
        <ValueRow
          icon={<IconSmartphone size={19} />}
          title="On mobile data"
          valueLabel={labelOf(QUALITY_OPTIONS, settings.cellularQuality)}
          onClick={() =>
            setPicker({
              title: "Mobile Data Quality",
              value: settings.cellularQuality,
              options: [...QUALITY_OPTIONS],
              onSelect: (v) => update("cellularQuality", v as ObsidianSettings["cellularQuality"]),
            })
          }
        />
        <ToggleRow
          icon={<IconSpatial size={19} />}
          title="Dolby Atmos"
          subtitle="Prefer spatial / Atmos streams when supported"
          checked={settings.dolbyAtmos}
          onChange={(v) => update("dolbyAtmos", v)}
        />
        <ToggleRow
          icon={<IconGauge size={19} />}
          title="Bit-Perfect"
          subtitle="Bypass OS mixer resampling via WASAPI Exclusive"
          checked={settings.bitPerfect}
          onChange={(v) => update("bitPerfect", v)}
        />
        <ToggleRow
          icon={<IconSparkle size={19} />}
          title="Focus Quality"
          subtitle="Hold highest available source tier"
          checked={settings.focusQuality}
          onChange={(v) => update("focusQuality", v)}
        />

        <div className="obs-set-group-label obs-set-inline-label">NATIVE LOSSLESS</div>
        <ValueRow
          icon={<IconLayers size={19} />}
          title="Native Lossless Session"
          subtitle="Configure Monochrome lossless tokens"
          onClick={onOpenSources}
        />
        <ValueRow
          icon={<IconGauge size={19} />}
          title="Native Lossless Quality"
          valueLabel={labelOf(NATIVE_LOSSLESS_OPTIONS, settings.nativeLosslessQuality)}
          onClick={() =>
            setPicker({
              title: "Native Lossless Quality",
              value: settings.nativeLosslessQuality,
              options: [...NATIVE_LOSSLESS_OPTIONS],
              onSelect: (v) => update("nativeLosslessQuality", v as ObsidianSettings["nativeLosslessQuality"]),
            })
          }
        />
      </div>
    </div>
  );

  const renderDownloads = () => (
    <div className="obs-set-page">
      {renderSubHeader("Downloads")}
      <div className="obs-set-flat-list">
        <ValueRow
          icon={<IconDownload size={19} />}
          title="Download Quality"
          valueLabel={labelOf(DOWNLOAD_QUALITY_OPTIONS, settings.downloadQuality)}
          onClick={() =>
            setPicker({
              title: "Download Quality",
              value: settings.downloadQuality,
              options: [...DOWNLOAD_QUALITY_OPTIONS],
              onSelect: (v) => update("downloadQuality", v as ObsidianSettings["downloadQuality"]),
            })
          }
        />
        <ToggleRow
          icon={<IconSmartphone size={19} />}
          title="Download over Wi-Fi only"
          subtitle={settings.downloadWifiOnly ? "Blocking metered downloads" : "Allow metered downloads"}
          checked={settings.downloadWifiOnly}
          onChange={(v) => update("downloadWifiOnly", v)}
        />
        <div className="obs-set-row">
          <SettingsIconBadge>
            <IconLayers size={19} />
          </SettingsIconBadge>
          <div className="obs-set-row-text">
            <span className="obs-set-row-title">Download Location</span>
            <span className="obs-set-row-sub">{settings.downloadLocation}</span>
          </div>
          <input
            className="ps-text-input"
            aria-label="Download Location"
            value={settings.downloadLocation}
            onChange={(e) => update("downloadLocation", e.target.value)}
          />
        </div>
      </div>
    </div>
  );

  const renderAppearance = () => (
    <div className="obs-set-page">
      {renderSubHeader("Appearance")}
      <div className="obs-set-flat-list">
        <div className="obs-set-row obs-set-material-row">
          <div className="obs-set-row-text">
            <span className="obs-set-row-title">Surface Material</span>
            <span className="obs-set-row-sub">WebGL2 Liquid Glass shaders, Frosted CSS, or Pure OLED</span>
          </div>
          {glassMode === "liquid_glass" ? (
            <GlassTabs<GlassMode>
              aria-label="Surface Material"
              size="sm"
              value={glassMode}
              options={[
                { value: "liquid_glass", label: "Liquid Glass" },
                { value: "frosted", label: "Frosted" },
                { value: "pure_oled", label: "Pure OLED" },
              ]}
              onValueChange={(mode) => {
                update("glassMode", mode);
                onGlassModeChange(mode);
              }}
            />
          ) : (
            <div className="ps-fallback-tabs" role="radiogroup" aria-label="Surface Material">
              {(["liquid_glass", "frosted", "pure_oled"] as const).map((m) => (
                <button
                  key={m}
                  type="button"
                  className={glassMode === m ? "active" : ""}
                  onClick={() => {
                    update("glassMode", m);
                    onGlassModeChange(m);
                  }}
                >
                  {m === "liquid_glass" ? "Liquid Glass" : m === "frosted" ? "Frosted" : "Pure OLED"}
                </button>
              ))}
            </div>
          )}
        </div>

        <ToggleRow
          icon={<IconSparkle size={19} />}
          title="Animated cover art"
          checked={canvasEnabled}
          onChange={onToggleCanvas}
        />
        {canvasEnabled && (
          <>
            <ToggleRow
              indent
              title="Stream over cellular"
              checked={settings.canvasOverCellular}
              onChange={(v) => update("canvasOverCellular", v)}
            />
            <ToggleRow
              indent
              title="Canvas in Lyrics"
              checked={settings.canvasInLyrics}
              onChange={(v) => update("canvasInLyrics", v)}
            />
            <ToggleRow
              indent
              title="Prioritize Video Canvas"
              checked={settings.prioritizeVideoCanvas}
              onChange={(v) => update("prioritizeVideoCanvas", v)}
            />
          </>
        )}
        <ToggleRow
          icon={<IconGauge size={19} />}
          title="Reduced effects"
          checked={settings.reducedEffects}
          onChange={(v) => update("reducedEffects", v)}
        />
        <ToggleRow
          icon={<IconWaveform size={19} />}
          title="Synced lyrics"
          checked={settings.syncedLyrics}
          onChange={(v) => update("syncedLyrics", v)}
        />
        {settings.syncedLyrics && (
          <>
            <ToggleRow
              indent
              title="Blur unfocused lyrics"
              checked={settings.blurUnfocusedLyrics}
              onChange={(v) => update("blurUnfocusedLyrics", v)}
            />
            <ValueRow
              indent
              title="Lyrics sources"
              valueLabel={`${settings.lyricsSources.length} active`}
              onClick={() => setOpenModal("lyrics_sources")}
            />
            <ValueRow
              indent
              title="Translation language"
              valueLabel={settings.translationLanguage}
              onClick={() =>
                setPicker({
                  title: "Translation Language",
                  value: settings.translationLanguage,
                  options: [...TRANSLATION_OPTIONS],
                  onSelect: (v) => update("translationLanguage", v),
                })
              }
            />
          </>
        )}
        <ValueRow
          icon={<IconSliders size={19} />}
          title="Lyrics Style"
          valueLabel={labelOf(LYRICS_STYLE_OPTIONS, settings.lyricsStyle)}
          onClick={() =>
            setPicker({
              title: "Lyrics Style",
              value: settings.lyricsStyle,
              options: [...LYRICS_STYLE_OPTIONS],
              onSelect: (v) => update("lyricsStyle", v as ObsidianSettings["lyricsStyle"]),
            })
          }
        />
        <ToggleRow
          icon={<IconSliders size={19} />}
          title="Linear Progress Bar"
          checked={settings.linearProgressBar}
          onChange={(v) => update("linearProgressBar", v)}
        />
        <ToggleRow
          icon={<IconSparkle size={19} />}
          title="Live Background"
          checked={settings.liveBackground}
          onChange={(v) => update("liveBackground", v)}
        />
        <ToggleRow
          icon={<IconSpatial size={19} />}
          title="Immersive Player Mode"
          checked={settings.immersivePlayerMode}
          onChange={(v) => update("immersivePlayerMode", v)}
        />
        <ValueRow
          icon={<IconLayers size={19} />}
          title="Music Change Transition"
          valueLabel={labelOf(MUSIC_TRANSITION_OPTIONS, settings.musicChangeTransition)}
          onClick={() =>
            setPicker({
              title: "Music Change Transition",
              value: settings.musicChangeTransition,
              options: [...MUSIC_TRANSITION_OPTIONS],
              onSelect: (v) => update("musicChangeTransition", v as ObsidianSettings["musicChangeTransition"]),
            })
          }
        />
      </div>
    </div>
  );

  return (
    <div className="profile-view obs-set-root">
      {activePage === "hub" && renderHub()}
      {activePage === "playback" && renderPlayback()}
      {activePage === "audio_quality" && renderAudioQuality()}
      {activePage === "downloads" && renderDownloads()}
      {activePage === "appearance" && renderAppearance()}

      {/* Option Picker GlassDialog */}
      <GlassDialog open={picker !== null} onOpenChange={(next) => !next && setPicker(null)}>
        <GlassDialogContent className="max-w-sm">
          <GlassDialogTitle>{picker?.title ?? ""}</GlassDialogTitle>
          {picker?.description && (
            <GlassDialogDescription>{picker.description}</GlassDialogDescription>
          )}
          <div className="obs-set-picker-list">
            {picker?.options.map((opt) => (
              <button
                key={opt.value}
                type="button"
                className={`obs-set-picker-opt${picker.value === opt.value ? " active" : ""}`}
                onClick={() => {
                  picker.onSelect(opt.value);
                  setPicker(null);
                }}
              >
                <span>{opt.label}</span>
                {picker.value === opt.value && <span className="obs-set-picker-dot" />}
              </button>
            ))}
          </div>
          <GlassDialogFooter>
            <GlassDialogClose variant="solid">Cancel</GlassDialogClose>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>

      {/* Info / Lyrics Sources GlassDialog */}
      <GlassDialog open={openModal !== null} onOpenChange={(next) => !next && setOpenModal(null)}>
        <GlassDialogContent className="max-w-md">
          <GlassDialogTitle>
            {openModal === "lyrics_sources"
              ? "Lyrics Sources"
              : openModal === "update"
                ? "Check Update"
                : "About Obsidian Desktop"}
          </GlassDialogTitle>
          <GlassDialogDescription>
            {openModal === "lyrics_sources"
              ? "Choose active providers queried for synced lyrics."
              : openModal === "update"
                ? "Obsidian Music Desktop v0.1.0 (Tauri v2 + Rust Float32 engine)."
                : "Native Rust & Tauri v2 desktop port of Obsidian-Music."}
          </GlassDialogDescription>

          {openModal === "lyrics_sources" && (
            <div className="mt-3 flex flex-col gap-1">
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
            <p className="mt-2 text-sm text-neutral-300">
              Auto-updater channel integration is queued for the release milestone.
            </p>
          )}

          {openModal === "about" && (
            <p className="mt-2 text-sm text-neutral-300">
              Pure OLED black UI, dual-deck Float32 DSP engine, 16-band PEQ, Jadoo psychoacoustic DSP, multi-provider search (Monochrome, JioSaavn, YouTube, self-hosted addons), synced lyrics, offline FLAC cache, and Spotify Canvas.
            </p>
          )}

          <GlassDialogFooter>
            <GlassDialogClose variant="solid">Done</GlassDialogClose>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>
    </div>
  );
}
