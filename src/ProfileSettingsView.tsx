import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconArrowLeft, IconLayers, IconWaveform } from "./Icons";
import basaltLogoAnimated from "./assets/logo_animated.svg";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassDialog as GlassDialog,
  ObsidianGlassDialogClose as GlassDialogClose,
  ObsidianGlassDialogContent as GlassDialogContent,
  ObsidianGlassDialogDescription as GlassDialogDescription,
  ObsidianGlassDialogFooter as GlassDialogFooter,
  ObsidianGlassDialogTitle as GlassDialogTitle,
  ObsidianGlassInput,
  ObsidianGlassSelect,
  ObsidianGlassSlider,
  ObsidianGlassSwitch,
  ObsidianGlassTabs,
  useWebGlGlassEnabled,
} from "@/components/liquid-glass/ObsidianGlass";
import type { GlassMode } from "@/components/liquid-glass/LiquidGlassSurface";
import type { EdgeAuraMode } from "@/components/EdgeBeatAura";
import { normalizeTrackTransitionStyle, type TrackTransitionStyle } from "./ArtworkTransitionCanvas";
import {
  LYRICS_STYLE_OPTIONS,
  OBSIDIAN_SETTINGS_EVENT,
  normalizeLyricsStyle,
  type LyricsStyle,
} from "./lyricsStyle";

export type StreamingQualityValue = "low" | "normal" | "high" | "lossless" | "hi_res";
export type DownloadQualityValue = "standard" | "high" | "lossless" | "hi_res";

export type ObsidianSettings = {
  // Playback
  automixEnabled: boolean;
  dynamicAnalysis: boolean;
  automixPerformance: "balanced" | "high_accuracy" | "low_power";
  crossfadeMs: number;
  crossfadeStyle: string;
  skipSilence: boolean;
  spatialEnabled: boolean;
  outputPrecision: "auto" | "float32" | "pcm24" | "pcm16";
  // Audio Quality
  wifiQuality: StreamingQualityValue;
  cellularQuality: StreamingQualityValue;
  dolbyAtmos: boolean;
  bitPerfect: boolean;
  focusQuality: boolean;
  losslessWarningAccepted: boolean;
  // Native Lossless
  nativeLosslessQuality: "auto" | "flac_16" | "flac_24";
  // Downloads
  downloadQuality: DownloadQualityValue;
  downloadWifiOnly: boolean;
  downloadLocation: string;
  // Appearance
  glassMode: GlassMode;
  canvasEnabled: boolean;
  canvasOverCellular: boolean;
  canvasInLyrics: boolean;
  prioritizeVideoCanvas: boolean;
  reducedEffects: boolean;
  syncedLyrics: boolean;
  prioritizeSyllableSync: boolean;
  blurUnfocusedLyrics: boolean;
  lyricsSources: string[];
  translationLanguage: string;
  lyricsStyle: LyricsStyle;
  linearProgressBar: boolean;
  liveBackground: boolean;
  edgeAuraMode: EdgeAuraMode;
  immersivePlayerMode: boolean;
  musicChangeTransition: TrackTransitionStyle;
};

export const DEFAULT_SETTINGS: ObsidianSettings = {
  automixEnabled: true,
  dynamicAnalysis: true,
  automixPerformance: "balanced",
  crossfadeMs: 6000,
  crossfadeStyle: "equal_power",
  skipSilence: false,
  spatialEnabled: false,
  outputPrecision: "float32",
  wifiQuality: "hi_res",
  cellularQuality: "high",
  dolbyAtmos: false,
  bitPerfect: false,
  focusQuality: true,
  losslessWarningAccepted: false,
  nativeLosslessQuality: "auto",
  downloadQuality: "lossless",
  downloadWifiOnly: false,
  downloadLocation: "",
  glassMode: "liquid_glass",
  canvasEnabled: true,
  canvasOverCellular: false,
  canvasInLyrics: true,
  prioritizeVideoCanvas: true,
  reducedEffects: false,
  syncedLyrics: true,
  prioritizeSyllableSync: true,
  blurUnfocusedLyrics: true,
  lyricsSources: [
    "lrc.red",
    "BiniLyrics",
    "BetterLyrics",
    "BetterLyrics Portato",
    "PaxSenix",
    "PaxSenix: Spotify",
    "PaxSenix: Musixmatch",
    "LyricsPlus",
    "Unison",
    "YouTube captions",
    "YouTube Music",
    "KuGou",
    "LRCLIB",
    "Musixmatch",
    "Genius",
  ],
  translationLanguage: "Off",
  lyricsStyle: "dynamic",
  linearProgressBar: false,
  liveBackground: true,
  edgeAuraMode: "subtle",
  immersivePlayerMode: true,
  musicChangeTransition: "sketch",
};

const STORAGE_KEY = "obsidian.settings.v1";

const ALL_LYRICS_SOURCES = [
  "lrc.red",
  "BiniLyrics",
  "BetterLyrics",
  "BetterLyrics Portato",
  "PaxSenix",
  "PaxSenix: Spotify",
  "PaxSenix: Musixmatch",
  "LyricsPlus",
  "Unison",
  "YouTube captions",
  "YouTube Music",
  "KuGou",
  "LRCLIB",
  "Musixmatch",
  "Genius",
];

const LYRICS_SOURCE_MAP: Record<string, string[]> = {
  "lrc.red": ["LRC_RED"],
  "LRC.red": ["LRC_RED"],
  BiniLyrics: ["BINI_LYRICS"],
  BetterLyrics: ["BETTER_LYRICS"],
  "BetterLyrics Portato": ["BETTER_LYRICS_PORTATO"],
  Portato: ["BETTER_LYRICS_PORTATO"],
  PaxSenix: ["PAXSENIX"],
  "PaxSenix: Spotify": ["PAXSENIX_SPOTIFY"],
  "PaxSenix: Musixmatch": ["PAXSENIX_MUSIXMATCH"],
  LyricsPlus: ["LYRICS_PLUS"],
  Unison: ["UNISON"],
  "YouTube captions": ["YOUTUBE_TRANSCRIPT"],
  "YouTube Music": ["YOUTUBE_MUSIC"],
  YouTube: ["YOUTUBE_TRANSCRIPT", "YOUTUBE_MUSIC"],
  KuGou: ["KUGOU"],
  LRCLIB: ["LRCLIB"],
  LRCLib: ["LRCLIB"],
  Musixmatch: ["MUSIXMATCH"],
  Genius: ["GENIUS"],
};

const STREAMING_QUALITY_LABELS: Record<StreamingQualityValue, string> = {
  low: "Low (64 kbps)",
  normal: "Normal (128 kbps)",
  high: "High (256 kbps)",
  lossless: "Lossless (FLAC 16-bit)",
  hi_res: "Hi-Res (FLAC 24-bit)",
};

const DOWNLOAD_QUALITY_LABELS: Record<DownloadQualityValue, string> = {
  standard: "Standard (~128 kbps)",
  high: "High (256 kbps)",
  lossless: "Lossless (FLAC 16-bit)",
  hi_res: "Hi-Res (FLAC 24-bit)",
};

export type BackendAppSettingsPayload = {
  streamingQuality: string;
  downloadQuality: string;
  nativeLosslessQuality: string;
  downloadLocation: string | null;
  automixEnabled: boolean;
  dynamicAnalysis: boolean;
  automixPerformance: string;
  crossfadeMs: number;
  crossfadeStyle: string;
  skipSilence: boolean;
  spatialEnabled: boolean;
  dolbyAtmos: boolean;
  bitPerfect: boolean;
  outputPrecision: string;
  uiJson: Record<string, unknown> | null;
};

export type BackendAppSettingsResponse = {
  settings: BackendAppSettingsPayload;
  effectiveDownloadDir: string;
  defaultDownloadDir: string;
};

function normalizeSavedLyricsSources(saved: unknown): string[] {
  if (!Array.isArray(saved)) return DEFAULT_SETTINGS.lyricsSources;
  const legacyRename: Record<string, string[]> = {
    "LRC.red": ["lrc.red"],
    Portato: ["BetterLyrics Portato"],
    LRCLib: ["LRCLIB"],
    YouTube: ["YouTube captions", "YouTube Music"],
  };
  const out: string[] = [];
  for (const item of saved) {
    if (typeof item !== "string") continue;
    const mapped = legacyRename[item] ?? [item];
    for (const label of mapped) {
      if (ALL_LYRICS_SOURCES.includes(label) && !out.includes(label)) {
        out.push(label);
      }
    }
  }
  return out.length > 0 ? out : DEFAULT_SETTINGS.lyricsSources;
}

function normalizeStreamingQuality(raw: unknown): StreamingQualityValue {
  if (raw === "low" || raw === "normal" || raw === "high" || raw === "lossless" || raw === "hi_res") {
    return raw;
  }
  return DEFAULT_SETTINGS.wifiQuality;
}

function normalizeDownloadQuality(raw: unknown): DownloadQualityValue {
  if (raw === "standard" || raw === "high" || raw === "lossless" || raw === "hi_res") {
    return raw;
  }
  return DEFAULT_SETTINGS.downloadQuality;
}

function normalizeObsidianSettings(parsed: Record<string, unknown> | null | undefined): ObsidianSettings {
  const merged = { ...DEFAULT_SETTINGS, ...(parsed ?? {}) };
  return {
    ...merged,
    wifiQuality: normalizeStreamingQuality(merged.wifiQuality),
    cellularQuality: normalizeStreamingQuality(merged.cellularQuality),
    downloadQuality: normalizeDownloadQuality(merged.downloadQuality),
    crossfadeMs:
      typeof merged.crossfadeMs === "number" && Number.isFinite(merged.crossfadeMs)
        ? Math.min(30000, Math.max(0, Math.round(merged.crossfadeMs)))
        : DEFAULT_SETTINGS.crossfadeMs,
    crossfadeStyle:
      typeof merged.crossfadeStyle === "string" && merged.crossfadeStyle.length > 0
        ? merged.crossfadeStyle
        : DEFAULT_SETTINGS.crossfadeStyle,
    lyricsSources: normalizeSavedLyricsSources(merged.lyricsSources),
    lyricsStyle: normalizeLyricsStyle(merged.lyricsStyle),
    musicChangeTransition: normalizeTrackTransitionStyle(merged.musicChangeTransition),
    edgeAuraMode:
      merged.edgeAuraMode === "off" ||
      merged.edgeAuraMode === "subtle" ||
      merged.edgeAuraMode === "vivid" ||
      merged.edgeAuraMode === "extreme"
        ? merged.edgeAuraMode
        : "subtle",
    glassMode:
      merged.glassMode === "frosted" || merged.glassMode === "pure_oled"
        ? merged.glassMode
        : "liquid_glass",
  };
}

export function resolveLyricsSourcePreferences(settings?: ObsidianSettings): {
  sources: string[];
  order: string[];
} {
  const active = (settings ?? loadObsidianSettings()).lyricsSources;
  const resolved: string[] = [];
  for (const label of active) {
    const mapped = LYRICS_SOURCE_MAP[label];
    if (mapped) {
      for (const code of mapped) {
        if (!resolved.includes(code)) resolved.push(code);
      }
    }
  }
  return { sources: resolved, order: resolved };
}

export function loadObsidianSettings(): ObsidianSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    return normalizeObsidianSettings(JSON.parse(raw) as Record<string, unknown>);
  } catch {
    return DEFAULT_SETTINGS;
  }
}

function toBackendPayload(settings: ObsidianSettings): BackendAppSettingsPayload {
  return {
    streamingQuality: settings.wifiQuality,
    downloadQuality: settings.downloadQuality,
    nativeLosslessQuality: settings.nativeLosslessQuality,
    downloadLocation: settings.downloadLocation.trim() ? settings.downloadLocation.trim() : null,
    automixEnabled: settings.automixEnabled,
    dynamicAnalysis: settings.dynamicAnalysis,
    automixPerformance: settings.automixPerformance,
    crossfadeMs: settings.crossfadeMs,
    crossfadeStyle: settings.crossfadeStyle,
    skipSilence: settings.skipSilence,
    spatialEnabled: settings.spatialEnabled,
    dolbyAtmos: settings.dolbyAtmos,
    bitPerfect: settings.bitPerfect,
    outputPrecision: settings.outputPrecision,
    uiJson: {
      glassMode: settings.glassMode,
      canvasEnabled: settings.canvasEnabled,
      canvasInLyrics: settings.canvasInLyrics,
      prioritizeVideoCanvas: settings.prioritizeVideoCanvas,
      reducedEffects: settings.reducedEffects,
      syncedLyrics: settings.syncedLyrics,
      prioritizeSyllableSync: settings.prioritizeSyllableSync,
      blurUnfocusedLyrics: settings.blurUnfocusedLyrics,
      lyricsSources: settings.lyricsSources,
      translationLanguage: settings.translationLanguage,
      lyricsStyle: settings.lyricsStyle,
      linearProgressBar: settings.linearProgressBar,
      liveBackground: settings.liveBackground,
      edgeAuraMode: settings.edgeAuraMode,
      immersivePlayerMode: settings.immersivePlayerMode,
      musicChangeTransition: settings.musicChangeTransition,
      losslessWarningAccepted: settings.losslessWarningAccepted,
    },
  };
}

export async function persistObsidianSettings(
  next: ObsidianSettings,
): Promise<BackendAppSettingsResponse | null> {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    window.dispatchEvent(new Event(OBSIDIAN_SETTINGS_EVENT));
  } catch {
    // ignore storage quota errors
  }
  try {
    return await invoke<BackendAppSettingsResponse>("save_app_settings", {
      settings: toBackendPayload(next),
    });
  } catch {
    return null;
  }
}

export async function hydrateObsidianSettingsFromBackend(): Promise<{
  settings: ObsidianSettings;
  effectiveDownloadDir: string;
  defaultDownloadDir: string;
} | null> {
  try {
    const res = await invoke<BackendAppSettingsResponse>("get_app_settings");
    const local = loadObsidianSettings();
    const ui = (res.settings.uiJson ?? {}) as Record<string, unknown>;
    const hasBackendUi = res.settings.uiJson !== null && Object.keys(ui).length > 0;
    const merged = normalizeObsidianSettings({
      ...local,
      ...(hasBackendUi ? ui : {}),
      wifiQuality: res.settings.streamingQuality,
      downloadQuality: res.settings.downloadQuality,
      nativeLosslessQuality: res.settings.nativeLosslessQuality,
      downloadLocation: res.settings.downloadLocation ?? "",
      automixEnabled: res.settings.automixEnabled,
      dynamicAnalysis: res.settings.dynamicAnalysis,
      automixPerformance: res.settings.automixPerformance,
      crossfadeMs: res.settings.crossfadeMs,
      crossfadeStyle: res.settings.crossfadeStyle,
      skipSilence: res.settings.skipSilence,
      spatialEnabled: res.settings.spatialEnabled,
      dolbyAtmos: res.settings.dolbyAtmos,
      bitPerfect: res.settings.bitPerfect,
      outputPrecision: res.settings.outputPrecision,
    });
    if (!hasBackendUi) {
      // First launch after persistence upgrade: seed backend app_settings.json from localStorage.
      void persistObsidianSettings(merged);
    } else {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(merged));
        window.dispatchEvent(new Event(OBSIDIAN_SETTINGS_EVENT));
      } catch {
        // ignore
      }
    }
    return {
      settings: merged,
      effectiveDownloadDir: res.effectiveDownloadDir,
      defaultDownloadDir: res.defaultDownloadDir,
    };
  } catch {
    return null;
  }
}

type Props = {
  spatialEnabled: boolean;
  onToggleSpatial: (enabled: boolean) => void;
  canvasEnabled: boolean;
  onToggleCanvas: (enabled: boolean) => void;
  glassMode: GlassMode;
  onGlassModeChange: (mode: GlassMode) => void;
  reducedEffects?: boolean;
  onReducedEffectsChange?: (enabled: boolean) => void;
  liveBackground?: boolean;
  onLiveBackgroundChange?: (enabled: boolean) => void;
  edgeAuraMode: EdgeAuraMode;
  onEdgeAuraModeChange: (mode: EdgeAuraMode) => void;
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

type AudioPolicySnapshot = {
  activeEndpointName: string;
  routeKind: string;
  outputMode: string;
  allowFloatOutput: boolean;
  recommendedEncoding: string;
  outputExact: boolean;
  outputExactDetail: string;
  hardwareBitPerfect: boolean;
  hardwareBitPerfectDetail: string;
  dolbyAtmosDecoderAvailable: boolean;
  bluetoothCodecHint?: string | null;
  dspFormat: string;
};

type AudioOutputDevice = {
  name: string;
  isDefault: boolean;
  minSampleRate: number;
  maxSampleRate: number;
  channels: number;
  supportsExclusive: boolean;
  routeKind: string;
};

type SpatialCapabilities = {
  windowsSpatialAvailable: boolean;
  dolbyAtmosAvailable: boolean;
  dtsHeadphoneXAvailable: boolean;
  windowsSonicAvailable: boolean;
  activeEndpointName: string;
  maxDynamicObjects: number;
};

type FlacCacheStatsLite = {
  entryCount: number;
  totalBytes: number;
  budgetBytes: number;
};

function SectionSurface({
  glassMode,
  children,
}: {
  glassMode: GlassMode;
  hero?: boolean;
  children: ReactNode;
}) {
  const webgl = useWebGlGlassEnabled();
  if (webgl) {
    return (
      <ObsidianGlassCard className="ps-real-glass-card w-full rounded-[28px] p-1">
        <div className="ps-real-glass-inner">{children}</div>
      </ObsidianGlassCard>
    );
  }
  return <div className={`ps-card ps-card-${glassMode} obs-mode-${glassMode}`}>{children}</div>;
}

function ToggleRow({
  title,
  subtitle,
  checked,
  onChange,
  indent = false,
  badge,
}: {
  glassMode?: GlassMode;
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
      <ObsidianGlassSwitch checked={checked} onChange={onChange} label={title} />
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
  glassMode?: GlassMode;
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
      <div className="ps-real-select">
        <ObsidianGlassSelect
          ariaLabel={title}
          value={value}
          options={options}
          onChange={(next) => onChange(next as T)}
          className="!w-52 !gap-0"
        />
      </div>
    </div>
  );
}

function ActionRow({
  title,
  subtitle,
  actionLabel = "Open",
  onClick,
  icon,
  indent = false,
  statusText,
  statusTone,
}: {
  glassMode?: GlassMode;
  title: string;
  subtitle?: string;
  actionLabel?: string;
  onClick: () => void;
  icon?: ReactNode;
  indent?: boolean;
  statusText?: string;
  statusTone?: "ok" | "warn" | "muted";
}) {
  return (
    <div className={`ps-row${indent ? " indent" : ""}`}>
      {icon && <span className="ps-row-icon">{icon}</span>}
      <div className="ps-row-text">
        <div className="ps-row-title-line">
          <strong>{title}</strong>
          {statusText && (
            <span className={`ps-status-pill ps-status-${statusTone ?? "muted"}`}>
              {statusText}
            </span>
          )}
        </div>
        {subtitle && <small>{subtitle}</small>}
      </div>
      <ObsidianGlassButton size="sm" onClick={onClick} className="!text-[12px]">
        {actionLabel} →
      </ObsidianGlassButton>
    </div>
  );
}

function CategoryRow({
  title,
  subtitle,
  statusText,
  statusTone,
  onClick,
}: {
  title: string;
  subtitle?: string;
  statusText?: string;
  statusTone?: "ok" | "warn" | "muted";
  onClick: () => void;
}) {
  return (
    <button type="button" className="ps-category-row" onClick={onClick}>
      <div className="ps-category-copy">
        <span className="ps-category-title">{title}</span>
        {subtitle && <span className="ps-category-sub">{subtitle}</span>}
      </div>
      <span className="ps-category-right">
        {statusText && (
          <span className={`ps-status-pill ps-status-${statusTone ?? "muted"}`}>
            {statusText}
          </span>
        )}
        <span className="ps-category-chevron" aria-hidden="true">›</span>
      </span>
    </button>
  );
}

type UpdateCheckStatus = "update_available" | "up_to_date" | "ahead_of_release" | "no_releases";

type UpdateCheckSnapshot = {
  currentVersion: string;
  latestVersion: string;
  releaseName: string;
  releaseNotes: string;
  releaseUrl: string;
  publishedAt: string;
  updateAvailable: boolean;
  status?: UpdateCheckStatus;
};

const GITHUB_BASE_URL = ["https://github", "com"].join(".");
const GITHUB_PROFILE_URL = `${GITHUB_BASE_URL}/purval26`;
const GITHUB_REPO_URL = "https://github.com/purval26/basalt-music";
const GITHUB_ISSUES_URL = `${GITHUB_REPO_URL}/issues/new/choose`;
const GITHUB_RELEASES_URL = `${GITHUB_REPO_URL}/releases`;
const UPSTREAM_REPO_URL = "https://github.com/Varun7009/Obsidian-Music";

type BridgeStatusLite = {
  spotifySpDcSet: boolean;
  spotifyTokenReady: boolean;
  monochromeSessionReady: boolean;
  youtubeLoggedIn: boolean;
  youtubeNeedsRelogin: boolean;
  youtubeAccountName: string | null;
  youtubeAccountEmail: string | null;
  youtubeAccountAvatarUrl: string | null;
};

const settingsSessionCache: {
  authStatus: BridgeStatusLite | null;
  updateResult: UpdateCheckSnapshot | null;
  effectiveDownloadDir: string;
  defaultDownloadDir: string;
} = {
  authStatus: null,
  updateResult: null,
  effectiveDownloadDir: "",
  defaultDownloadDir: "",
};

export function ProfileSettingsView({
  spatialEnabled,
  onToggleSpatial,
  canvasEnabled,
  onToggleCanvas,
  glassMode,
  onGlassModeChange,
  reducedEffects: reducedEffectsProp,
  onReducedEffectsChange,
  liveBackground: liveBackgroundProp,
  onLiveBackgroundChange,
  edgeAuraMode,
  onEdgeAuraModeChange,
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
  const webglEnabled = useWebGlGlassEnabled();
  const effectiveReducedEffects = reducedEffectsProp ?? settings.reducedEffects;
  const effectiveLiveBackground = liveBackgroundProp ?? settings.liveBackground;
  const [activeSubPage, setActiveSubPage] = useState<
    null | "playback" | "audio_quality" | "native_lossless" | "downloads" | "appearance" | "about"
  >(null);

  const [policyStatus, setPolicyStatus] = useState<AudioPolicySnapshot | null>(null);
  const [outputDevices, setOutputDevices] = useState<AudioOutputDevice[]>([]);
  const [spatialCaps, setSpatialCaps] = useState<SpatialCapabilities | null>(null);
  const [liveNerdText, setLiveNerdText] = useState<string | null>(null);
  const [flacCacheStats, setFlacCacheStats] = useState<FlacCacheStatsLite | null>(null);
  const [effectiveDownloadDir, setEffectiveDownloadDir] = useState<string>(() => settingsSessionCache.effectiveDownloadDir);
  const [defaultDownloadDir, setDefaultDownloadDir] = useState<string>(() => settingsSessionCache.defaultDownloadDir);
  const [downloadPathDraft, setDownloadPathDraft] = useState<string>(() => settings.downloadLocation || settingsSessionCache.effectiveDownloadDir);
  const [downloadPathSaving, setDownloadPathSaving] = useState(false);

  const [pendingLosslessTier, setPendingLosslessTier] = useState<null | "lossless" | "hi_res">(null);
  const [translationLanguages, setTranslationLanguages] = useState<
    Array<{ code: string; fallbackName: string }>
  >([]);

  const [openModal, setOpenModal] = useState<
    | null
    | "lyrics_sources"
    | "translation_language"
    | "spotify_canvas"
    | "monochrome_verify"
    | "audio_pipeline"
    | "diagnostics"
    | "update"
  >(null);

  type DiagnosticsSnapshot = {
    appVersion: string;
    os: string;
    dataDir: string;
    opusSupported: boolean;
    providersEnabled: string[];
    playlistCount: number;
    historyCount: number;
    downloadCount: number;
    outputSampleRate: number;
    outputChannels: number;
    eventCount?: number;
    hasCrashReport?: boolean;
    formattedReport: string;
  };

  type ExportedLogResult = {
    fileName: string;
    path: string;
    displayLocation: string;
    eventCount: number;
  };

  type SharedLogResult = ExportedLogResult & {
    formattedReport: string;
    revealedInFolder: boolean;
  };

  const [diagnosticsReport, setDiagnosticsReport] = useState<DiagnosticsSnapshot | null>(null);
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);
  const [logActionBusy, setLogActionBusy] = useState<null | "export" | "share" | "clear">(null);
  const [updateResult, setUpdateResult] = useState<UpdateCheckSnapshot | null>(() => settingsSessionCache.updateResult);
  const [updateLoading, setUpdateLoading] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [monochromeChallengeError, setMonochromeChallengeError] = useState<string | null>(null);
  const [monochromeChallengeInteractive, setMonochromeChallengeInteractive] = useState(false);
  const [monochromeRetryKey, setMonochromeRetryKey] = useState(0);
  const [translationQuery, setTranslationQuery] = useState("");
  const [statusNote, setStatusNote] = useState<string | null>(null);

  const [authStatus, setAuthStatus] = useState<BridgeStatusLite | null>(() => settingsSessionCache.authStatus);
  const [authBusy, setAuthBusy] = useState<
    null | "youtube" | "youtube_refresh" | "youtube_signout" | "monochrome" | "spotify"
  >(null);
  const [spDcInput, setSpDcInput] = useState("");
  const importInputRef = useRef<HTMLInputElement | null>(null);

  const showToast = (msg: string) => {
    setStatusNote(msg);
    window.setTimeout(() => setStatusNote((prev) => (prev === msg ? null : prev)), 3000);
  };

  const openExternalLink = (url: string) => {
    void invoke("open_external_url", { url }).catch((err) => {
      showToast(`Could not open link: ${String(err)}`);
    });
  };

  const refreshAuthStatus = () => {
    void invoke<BridgeStatusLite>("get_auth_bridge_status")
      .then((next) => {
        settingsSessionCache.authStatus = next;
        setAuthStatus(next);
      })
      .catch(() => {});
  };

  const refreshFlacCache = () => {
    void invoke<FlacCacheStatsLite>("get_flac_cache_stats")
      .then(setFlacCacheStats)
      .catch(() => {});
  };

  const refreshAudioPipeline = () => {
    void invoke<AudioPolicySnapshot>("get_audio_output_policy_status")
      .then(setPolicyStatus)
      .catch(() => {});
    void invoke<AudioOutputDevice[]>("get_audio_output_devices")
      .then(setOutputDevices)
      .catch(() => {});
    void invoke<SpatialCapabilities>("get_spatial_sound_capabilities")
      .then(setSpatialCaps)
      .catch(() => {});
    void invoke<{
      qualityBadge: string;
      codec?: string | null;
      sampleRateHz?: number | null;
      bitDepth?: number | null;
      sourceName?: string | null;
    }>("get_nerd_stats")
      .then((n) => {
        const parts = [n.qualityBadge];
        if (n.codec) parts.push(n.codec.toUpperCase());
        if (n.sampleRateHz) parts.push(`${(n.sampleRateHz / 1000).toFixed(1)} kHz`);
        if (n.bitDepth) parts.push(`${n.bitDepth}-bit`);
        if (n.sourceName) parts.push(n.sourceName);
        setLiveNerdText(parts.join(" · "));
      })
      .catch(() => {});
  };

  // Hydrate persisted settings & download dir from Rust backend on mount
  useEffect(() => {
    void hydrateObsidianSettingsFromBackend().then((res) => {
      if (!res) return;
      settingsSessionCache.effectiveDownloadDir = res.effectiveDownloadDir;
      settingsSessionCache.defaultDownloadDir = res.defaultDownloadDir;
      setSettings(res.settings);
      setEffectiveDownloadDir(res.effectiveDownloadDir);
      setDefaultDownloadDir(res.defaultDownloadDir);
      setDownloadPathDraft(res.settings.downloadLocation || res.effectiveDownloadDir);
    });
    // Quiet background update check for the hub's IMPORTANT banner
    if (!settingsSessionCache.updateResult) {
      void invoke<UpdateCheckSnapshot>("check_github_update")
        .then((next) => {
          settingsSessionCache.updateResult = next;
          setUpdateResult(next);
        })
        .catch(() => {});
    }
  }, []);

  useEffect(() => {
    const stage = document.querySelector(".main-stage");
    if (stage) stage.scrollTop = 0;
  }, [activeSubPage]);

  useEffect(() => {
    refreshAuthStatus();
    if (activeSubPage === "downloads") {
      refreshFlacCache();
    }
    if (activeSubPage === "audio_quality" || activeSubPage === "playback" || openModal === "audio_pipeline") {
      refreshAudioPipeline();
      const timer = window.setInterval(refreshAudioPipeline, 2500);
      return () => window.clearInterval(timer);
    }
  }, [activeSubPage, openModal]);

  useEffect(() => {
    if (activeSubPage !== "appearance" || translationLanguages.length > 0) return;
    void invoke<Array<{ code: string; fallbackName: string }>>("get_translation_languages")
      .then((langs) => {
        if (Array.isArray(langs) && langs.length > 0) setTranslationLanguages(langs);
      })
      .catch(() => {});
  }, [activeSubPage, translationLanguages.length]);

  const runDiagnosticsCheck = () => {
    setDiagnosticsLoading(true);
    setDiagnosticsError(null);
    void invoke<DiagnosticsSnapshot>("get_diagnostics_report")
      .then(setDiagnosticsReport)
      .catch((err) => setDiagnosticsError(String(err)))
      .finally(() => setDiagnosticsLoading(false));
  };

  const handleDownloadAppLogs = () => {
    if (logActionBusy) return;
    setLogActionBusy("export");
    void invoke<ExportedLogResult>("export_diagnostics_to_downloads")
      .then((res) => {
        showToast(`Saved to ${res.displayLocation} (${res.eventCount} events)`);
      })
      .catch((err) => {
        showToast(`Failed to export logs: ${String(err)}`);
      })
      .finally(() => setLogActionBusy(null));
  };

  const handleShareAppLogs = () => {
    if (logActionBusy) return;
    setLogActionBusy("share");
    void invoke<SharedLogResult>("share_diagnostics_log")
      .then(async (res) => {
        try {
          await navigator.clipboard.writeText(res.formattedReport);
        } catch {
          // Clipboard may be unavailable if window loses focus to Explorer
        }
        showToast(
          res.revealedInFolder
            ? `Saved ${res.displayLocation}, copied to clipboard & opened folder`
            : `Saved ${res.displayLocation} & copied to clipboard`,
        );
      })
      .catch((err) => {
        showToast(`Failed to share logs: ${String(err)}`);
      })
      .finally(() => setLogActionBusy(null));
  };

  const handleClearAppLogs = () => {
    if (logActionBusy) return;
    setLogActionBusy("clear");
    void invoke("clear_diagnostic_logs")
      .then(() => {
        showToast("Session diagnostic logs cleared");
        runDiagnosticsCheck();
      })
      .catch((err) => {
        showToast(`Failed to clear logs: ${String(err)}`);
      })
      .finally(() => setLogActionBusy(null));
  };

  const runUpdateCheck = () => {
    setUpdateLoading(true);
    setUpdateError(null);
    void invoke<UpdateCheckSnapshot>("check_github_update")
      .then((next) => {
        settingsSessionCache.updateResult = next;
        setUpdateResult(next);
      })
      .catch((err) => setUpdateError(String(err)))
      .finally(() => setUpdateLoading(false));
  };

  useEffect(() => {
    if (openModal === "diagnostics") runDiagnosticsCheck();
    if (openModal === "update") runUpdateCheck();
  }, [openModal]);

  // Listen for https://monochrome.st/challenge postMessage events inside the embedded iframe
  useEffect(() => {
    if (openModal !== "monochrome_verify") return;
    setMonochromeChallengeError(null);
    setMonochromeChallengeInteractive(false);
    const timeoutId = window.setTimeout(() => {
      setMonochromeChallengeError((prev) => prev ?? "Verification timed out. Try Retry or External Window.");
    }, 15000);

    const onMessage = (e: MessageEvent) => {
      if (e.origin !== "https://monochrome.st") return;
      const data = e.data as { type?: string; state?: string; token?: unknown } | null;
      if (!data || data.type !== "monochrome-challenge") return;
      if (data.state === "interactive") {
        window.clearTimeout(timeoutId);
        setMonochromeChallengeInteractive(true);
      } else if (data.state === "done" && data.token) {
        window.clearTimeout(timeoutId);
        const token = String(data.token);
        setAuthBusy("monochrome");
        setMonochromeChallengeError(null);
        void invoke<BridgeStatusLite>("exchange_monochrome_token", { token })
          .then((next) => {
            setAuthStatus(next);
            showToast("Native Lossless session verified");
            setOpenModal(null);
          })
          .catch((err) => setMonochromeChallengeError(String(err)))
          .finally(() => setAuthBusy(null));
      } else if (data.state === "error") {
        window.clearTimeout(timeoutId);
        setMonochromeChallengeError("Verification failed, please try again.");
      }
    };

    window.addEventListener("message", onMessage);
    return () => {
      window.clearTimeout(timeoutId);
      window.removeEventListener("message", onMessage);
    };
  }, [openModal, monochromeRetryKey]);

  const subPageTitles: Record<Exclude<typeof activeSubPage, null>, string> = {
    playback: "Playback",
    audio_quality: "Audio Quality",
    native_lossless: "Native Lossless",
    downloads: "Downloads",
    appearance: "Appearance",
    about: "About Us",
  };

  const commitSettings = (updater: (prev: ObsidianSettings) => ObsidianSettings) => {
    setSettings((prev) => {
      const next = updater(prev);
      void persistObsidianSettings(next).then((res) => {
        if (res) {
          setEffectiveDownloadDir(res.effectiveDownloadDir);
          setDefaultDownloadDir(res.defaultDownloadDir);
        }
      });
      return next;
    });
  };

  const update = <K extends keyof ObsidianSettings>(key: K, value: ObsidianSettings[K]) => {
    commitSettings((prev) => ({ ...prev, [key]: value }));
  };

  const applyStreamingQuality = (tier: StreamingQualityValue, markWarningAccepted = false) => {
    commitSettings((prev) => ({
      ...prev,
      wifiQuality: tier,
      losslessWarningAccepted: markWarningAccepted ? true : prev.losslessWarningAccepted,
    }));
    showToast(`Streaming quality set to ${STREAMING_QUALITY_LABELS[tier]}`);
  };

  const handleStreamingQualityChange = (tier: StreamingQualityValue) => {
    if ((tier === "lossless" || tier === "hi_res") && !settings.losslessWarningAccepted) {
      setPendingLosslessTier(tier);
      return;
    }
    applyStreamingQuality(tier);
  };

  const toggleLyricsSource = (src: string) => {
    commitSettings((prev) => {
      const exists = prev.lyricsSources.includes(src);
      const next = exists
        ? prev.lyricsSources.filter((s) => s !== src)
        : [...prev.lyricsSources, src];
      return { ...prev, lyricsSources: next.length > 0 ? next : [src] };
    });
  };

  const moveLyricsSource = (src: string, delta: -1 | 1) => {
    commitSettings((prev) => {
      const idx = prev.lyricsSources.indexOf(src);
      if (idx === -1) return prev;
      const target = idx + delta;
      if (target < 0 || target >= prev.lyricsSources.length) return prev;
      const next = [...prev.lyricsSources];
      const [item] = next.splice(idx, 1);
      next.splice(target, 0, item);
      return { ...prev, lyricsSources: next };
    });
  };

  const handleSaveDownloadFolder = () => {
    const trimmed = downloadPathDraft.trim();
    const nextVal = trimmed === defaultDownloadDir ? "" : trimmed;
    setDownloadPathSaving(true);
    const nextSettings = { ...settings, downloadLocation: nextVal };
    setSettings(nextSettings);
    void persistObsidianSettings(nextSettings)
      .then((res) => {
        if (res) {
          setEffectiveDownloadDir(res.effectiveDownloadDir);
          setDefaultDownloadDir(res.defaultDownloadDir);
          setDownloadPathDraft(res.effectiveDownloadDir);
          showToast("Download folder updated");
        } else {
          showToast("Could not validate download folder");
        }
      })
      .finally(() => setDownloadPathSaving(false));
  };

  const handleResetDownloadFolder = () => {
    setDownloadPathSaving(true);
    const nextSettings = { ...settings, downloadLocation: "" };
    setSettings(nextSettings);
    void persistObsidianSettings(nextSettings)
      .then((res) => {
        if (res) {
          setEffectiveDownloadDir(res.effectiveDownloadDir);
          setDefaultDownloadDir(res.defaultDownloadDir);
          setDownloadPathDraft(res.effectiveDownloadDir);
          showToast("Reset to default download folder");
        }
      })
      .finally(() => setDownloadPathSaving(false));
  };

  const livePolicySummary = policyStatus
    ? `${policyStatus.outputMode === "wasapiExclusive" ? "WASAPI Exclusive" : "WASAPI Shared"} · ${policyStatus.activeEndpointName} · ${policyStatus.dspFormat}`
    : audioSummary;

  const spatialSubtitle = spatialCaps
    ? spatialCaps.dolbyAtmosAvailable
      ? `Dolby Atmos detected on ${spatialCaps.activeEndpointName}`
      : spatialCaps.dtsHeadphoneXAvailable
        ? `DTS Headphone:X detected on ${spatialCaps.activeEndpointName}`
        : spatialCaps.windowsSonicAvailable
          ? `Windows Sonic active on ${spatialCaps.activeEndpointName}`
          : `Prefer Atmos / spatial mixes when available (${spatialCaps.activeEndpointName})`
    : "Prefer Dolby Atmos / spatial mixes when available from providers";

  const monochromeVerified = Boolean(authStatus?.monochromeSessionReady);
  const flacCacheMb = flacCacheStats ? (flacCacheStats.totalBytes / (1024 * 1024)).toFixed(1) : "0.0";
  const flacBudgetMb = flacCacheStats ? Math.round(flacCacheStats.budgetBytes / (1024 * 1024)) : 1024;

  const resolvedUpdateStatus: UpdateCheckStatus | null = updateResult
    ? (updateResult.status ?? (updateResult.updateAvailable ? "update_available" : "up_to_date"))
    : null;

  const updateRowSummary: {
    subtitle: string;
    statusText?: string;
    statusTone?: "ok" | "warn" | "muted";
  } = updateLoading
    ? {
        subtitle: "Checking GitHub Releases…",
        statusText: "Checking",
        statusTone: "muted",
      }
    : updateError
      ? {
          subtitle: "Couldn't check for updates · click to retry",
          statusText: "Error",
          statusTone: "warn",
        }
      : resolvedUpdateStatus === "update_available" && updateResult
        ? {
            subtitle: `Update available (v${updateResult.latestVersion})`,
            statusText: "New",
            statusTone: "ok",
          }
        : resolvedUpdateStatus === "up_to_date" && updateResult
          ? {
              subtitle: `Already up to date (v${updateResult.currentVersion})`,
              statusText: "Up to date",
              statusTone: "ok",
            }
          : resolvedUpdateStatus === "ahead_of_release" && updateResult
            ? {
                subtitle: `Running newer build v${updateResult.currentVersion} (latest release v${updateResult.latestVersion})`,
                statusText: "Dev build",
                statusTone: "muted",
              }
            : resolvedUpdateStatus === "no_releases" && updateResult
              ? {
                  subtitle: `Already up to date (v${updateResult.currentVersion}) · no GitHub releases yet`,
                  statusText: "Up to date",
                  statusTone: "muted",
                }
              : {
                  subtitle: "Check for the latest Basalt Music releases",
                };

  return (
    <div className={`profile-view${webglEnabled ? " ps-webgl-backdrop" : ""}`}>
      {webglEnabled && (
        <div className="ps-ambient-mesh" aria-hidden="true">
          <span className="ps-orb ps-orb-a" />
          <span className="ps-orb ps-orb-b" />
          <span className="ps-orb ps-orb-c" />
        </div>
      )}

      <div className="ps-content-layer">
        <div className="stage-header">
          <div>
            {activeSubPage ? (
              <div className="mb-2">
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => setActiveSubPage(null)}
                >
                  <IconArrowLeft size={14} /> Back
                </ObsidianGlassButton>
              </div>
            ) : (
              <div className="eyebrow">BASALT MUSIC · WINDOWS</div>
            )}
            <h1>{activeSubPage ? subPageTitles[activeSubPage] : "Profile & Settings"}</h1>
          </div>
          {statusNote && <span className="ps-status-toast">{statusNote}</span>}
        </div>

        <div key={activeSubPage ?? "root"} className="obs-subpage-stage">
        {/* ═══════════════════ ROOT SETTINGS HUB ═══════════════════ */}
        {activeSubPage === null && (
          <>
            {/* ACCOUNT CARD (mirrors reference ProfileScreen.kt) */}
            <section className="ps-section">
              <SectionSurface glassMode={glassMode}>
                <div className="ps-account-card">
                  <div className="ps-account-avatar">
                    {authStatus?.youtubeLoggedIn && authStatus.youtubeAccountAvatarUrl ? (
                      <img
                        src={authStatus.youtubeAccountAvatarUrl}
                        alt={authStatus.youtubeAccountName || "YouTube profile"}
                        referrerPolicy="no-referrer"
                      />
                    ) : (
                      <span>
                        {authStatus?.youtubeLoggedIn && authStatus.youtubeAccountName
                          ? authStatus.youtubeAccountName.trim()[0]?.toUpperCase() || "Y"
                          : "YT"}
                      </span>
                    )}
                  </div>
                  <div className="ps-account-copy">
                    <strong>
                      {authStatus?.youtubeLoggedIn && authStatus.youtubeAccountName
                        ? authStatus.youtubeAccountName
                        : "Sign in with YouTube"}
                    </strong>
                    {authStatus?.youtubeLoggedIn ? (
                      authStatus.youtubeNeedsRelogin ? (
                        <small className="ps-account-warn">Session expired — sign in again</small>
                      ) : (
                        <small>
                          {authStatus.youtubeAccountEmail || "Connected · syncing library & recommendations"}
                        </small>
                      )
                    ) : (
                      <small>Sync your music library, playlists & personalized feed</small>
                    )}
                  </div>
                  <div className="ps-account-actions">
                    {authStatus?.youtubeLoggedIn ? (
                      <>
                        <ObsidianGlassButton
                          size="sm"
                          disabled={authBusy !== null}
                          onClick={() => {
                            setAuthBusy("youtube_refresh");
                            void invoke<BridgeStatusLite>("refresh_youtube_account")
                              .then((next) => {
                                setAuthStatus(next);
                                showToast("YouTube account refreshed");
                              })
                              .catch((err) => showToast(String(err)))
                              .finally(() => setAuthBusy(null));
                          }}
                        >
                          {authBusy === "youtube_refresh" ? "Refreshing…" : "Refresh"}
                        </ObsidianGlassButton>
                        <ObsidianGlassButton
                          size="sm"
                          disabled={authBusy !== null}
                          className="!text-red-400"
                          onClick={() => {
                            setAuthBusy("youtube_signout");
                            void invoke<BridgeStatusLite>("sign_out_youtube_music")
                              .then((next) => {
                                setAuthStatus(next);
                                showToast("Signed out of YouTube Music");
                              })
                              .catch((err) => showToast(String(err)))
                              .finally(() => setAuthBusy(null));
                          }}
                        >
                          {authBusy === "youtube_signout" ? "Signing out…" : "Sign Out"}
                        </ObsidianGlassButton>
                      </>
                    ) : (
                      <ObsidianGlassButton
                        size="sm"
                        disabled={authBusy !== null}
                        onClick={() => {
                          setAuthBusy("youtube");
                          void invoke<BridgeStatusLite>("login_youtube_music")
                            .then((next) => {
                              setAuthStatus(next);
                              showToast(
                                next.youtubeAccountName
                                  ? `Signed in as ${next.youtubeAccountName}`
                                  : "YouTube Music connected",
                              );
                            })
                            .catch((err) => showToast(String(err)))
                            .finally(() => setAuthBusy(null));
                        }}
                      >
                        {authBusy === "youtube" ? "Waiting for login…" : "Sign In"}
                      </ObsidianGlassButton>
                    )}
                  </div>
                </div>
              </SectionSurface>
            </section>

            {/* IMPORTANT: UPDATE AVAILABLE BANNER (shown only when an upstream update is available) */}
            {updateResult?.updateAvailable && (
              <section className="ps-section">
                <div className="ps-section-title">IMPORTANT</div>
                <SectionSurface glassMode={glassMode}>
                  <ActionRow
                    glassMode={glassMode}
                    title="Update Available"
                    subtitle={`Basalt Music v${updateResult.latestVersion} is ready · click to see what's new`}
                    actionLabel="View"
                    onClick={() => setOpenModal("update")}
                  />
                </SectionSurface>
              </section>
            )}

            {/* SETTINGS CATEGORY HUB */}
            <section className="ps-section">
              <SectionSurface glassMode={glassMode}>
                <CategoryRow
                  title="Playback"
                  subtitle={
                    settings.automixEnabled
                      ? `AutoMix on · ${Math.round(crossfadeMs / 1000)}s transition`
                      : "Gapless Float32 DSP engine"
                  }
                  onClick={() => setActiveSubPage("playback")}
                />
                <CategoryRow
                  title="Audio Quality"
                  subtitle={STREAMING_QUALITY_LABELS[settings.wifiQuality]}
                  statusText={settings.bitPerfect ? "WASAPI Exclusive" : undefined}
                  statusTone="ok"
                  onClick={() => setActiveSubPage("audio_quality")}
                />
                <CategoryRow
                  title="Native Lossless"
                  subtitle={`Focus: ${
                    settings.nativeLosslessQuality === "flac_24"
                      ? "FLAC 24-bit"
                      : settings.nativeLosslessQuality === "flac_16"
                        ? "FLAC 16-bit"
                        : "Auto (Best)"
                  }`}
                  statusText={monochromeVerified ? "Verified" : "Unverified"}
                  statusTone={monochromeVerified ? "ok" : "warn"}
                  onClick={() => setActiveSubPage("native_lossless")}
                />
                <CategoryRow
                  title="Downloads"
                  subtitle={DOWNLOAD_QUALITY_LABELS[settings.downloadQuality]}
                  onClick={() => setActiveSubPage("downloads")}
                />
                <CategoryRow
                  title="Appearance"
                  subtitle={
                    glassMode === "liquid_glass"
                      ? "Liquid Glass"
                      : glassMode === "frosted"
                        ? "Frosted Glass"
                        : "Pure OLED"
                  }
                  onClick={() => setActiveSubPage("appearance")}
                />
              </SectionSurface>
            </section>

            {/* YOUR DATA */}
            <section className="ps-section">
              <div className="ps-section-title">YOUR DATA</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Export Data (JSON)"
                  subtitle="Backup playlists, listening history, and app settings to JSON"
                  actionLabel="Export"
                  onClick={() => {
                    onExportBackup();
                    showToast("Backup exported to JSON");
                  }}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Import Data (JSON)"
                  subtitle="Restore playlists, history, and settings from a JSON backup"
                  actionLabel="Import"
                  onClick={() => importInputRef.current?.click()}
                />
                <input
                  ref={importInputRef}
                  type="file"
                  accept="application/json,.json"
                  style={{ display: "none" }}
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) {
                      onImportBackup(f);
                      showToast(`Restoring ${f.name}…`);
                    }
                    e.target.value = "";
                  }}
                />
              </SectionSurface>
            </section>

            {/* MORE */}
            <section className="ps-section">
              <div className="ps-section-title">MORE</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Check for Updates"
                  subtitle={updateRowSummary.subtitle}
                  statusText={updateRowSummary.statusText}
                  statusTone={updateRowSummary.statusTone}
                  actionLabel={updateLoading ? "Checking…" : "Check"}
                  onClick={() => setOpenModal("update")}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="About Us"
                  subtitle="v0.1.2 · App details, contributors, and diagnostics"
                  actionLabel="Open"
                  onClick={() => setActiveSubPage("about")}
                />
              </SectionSurface>
            </section>
          </>
        )}

        {/* ═══════════════════ 1. PLAYBACK SUB-PAGE ═══════════════════ */}
        {activeSubPage === "playback" && (
          <section className="ps-section">
            <SectionSurface glassMode={glassMode}>
              <ToggleRow
                glassMode={glassMode}
                title="AutoMix"
                badge="BETA"
                subtitle="Seamless beat-matched crossfades between compatible tracks"
                checked={settings.automixEnabled}
                onChange={(v) => update("automixEnabled", v)}
              />

              {settings.automixEnabled && (
                <>
                  <ToggleRow
                    glassMode={glassMode}
                    indent
                    title="Dynamic Analysis"
                    subtitle="Analyze BPM, key, and energy envelope to time transitions"
                    checked={settings.dynamicAnalysis}
                    onChange={(v) => update("dynamicAnalysis", v)}
                  />
                  <div className="ps-row indent">
                    <div className="ps-row-text">
                      <strong>Crossfade Style</strong>
                      <small>Transition curve applied by the dual-deck Rust mixer</small>
                    </div>
                    <div className="ps-real-select">
                      <ObsidianGlassSelect
                        ariaLabel="Crossfade Style"
                        value={crossfadeStyle}
                        options={[
                          { value: "equal_power", label: "Smooth (Equal Power)" },
                          { value: "dj_bass_swap", label: "DJ Bass Swap" },
                          { value: "instant", label: "Instant Cut" },
                        ]}
                        onChange={(next) => {
                          onCrossfadeStyleChange(next);
                          update("crossfadeStyle", next);
                        }}
                        className="!w-52 !gap-0"
                      />
                    </div>
                  </div>

                  {!settings.dynamicAnalysis && (
                    <div className="ps-row indent">
                      <div className="ps-row-text">
                        <strong>Fallback Transition Time</strong>
                        <small>{Math.round(crossfadeMs / 1000)}s manual crossfade duration</small>
                      </div>
                      <div className="ps-slider-wrap">
                        <ObsidianGlassSlider
                          label="Fallback Transition Time"
                          showValue={false}
                          min={5}
                          max={30}
                          step={1}
                          color="#aea69b"
                          value={Math.max(5, Math.min(30, Math.round(crossfadeMs / 1000)))}
                          onChange={(val) => {
                            const ms = Math.round(val) * 1000;
                            onCrossfadeMsChange(ms);
                            update("crossfadeMs", ms);
                          }}
                        />
                      </div>
                    </div>
                  )}
                </>
              )}

              <SelectRow
                glassMode={glassMode}
                title="AutoMix Performance"
                subtitle="CPU budget for offline BPM & beatgrid DSP analysis"
                value={settings.automixPerformance}
                options={[
                  { value: "balanced", label: "Balanced" },
                  { value: "high_accuracy", label: "High Accuracy" },
                  { value: "low_power", label: "Low Power" },
                ]}
                onChange={(v) => update("automixPerformance", v)}
              />

              <ToggleRow
                glassMode={glassMode}
                title="Skip Silence"
                subtitle="Trim leading and trailing silence below -50 dBFS (bypassed in Bit-Perfect)"
                checked={settings.skipSilence}
                onChange={(v) => update("skipSilence", v)}
              />

              <ToggleRow
                glassMode={glassMode}
                title="Spatial Audio"
                subtitle="Enable Jadoo spatial crossfeed & virtual surround stage"
                checked={spatialEnabled}
                onChange={(v) => {
                  onToggleSpatial(v);
                  update("spatialEnabled", v);
                }}
              />

              <SelectRow
                glassMode={glassMode}
                title="Output Precision"
                subtitle="Target PCM bit depth for WASAPI audio output"
                value={settings.outputPrecision}
                options={[
                  { value: "auto", label: "Auto" },
                  { value: "float32", label: "32-bit Float" },
                  { value: "pcm24", label: "24-bit PCM" },
                  { value: "pcm16", label: "16-bit PCM" },
                ]}
                onChange={(v) => update("outputPrecision", v)}
              />

              <ActionRow
                glassMode={glassMode}
                icon={<IconWaveform width={16} height={16} />}
                title="Audio Pipeline"
                subtitle={livePolicySummary}
                actionLabel="Inspect"
                onClick={() => setOpenModal("audio_pipeline")}
              />

              <ActionRow
                glassMode={glassMode}
                title="Equalizer"
                subtitle="16-band parametric EQ, Jadoo psychoacoustic DSP & presets"
                actionLabel="Open"
                onClick={onOpenEqualizer}
              />
            </SectionSurface>
          </section>
        )}

        {/* ═══════════════════ 2. AUDIO QUALITY SUB-PAGE ═══════════════════ */}
        {activeSubPage === "audio_quality" && (
          <section className="ps-section">
            <SectionSurface glassMode={glassMode}>
              <ActionRow
                glassMode={glassMode}
                icon={<IconLayers width={16} height={16} />}
                title="Sources"
                subtitle="YouTube Music, Monochrome Lossless, JioSaavn, WebDAV, SMB & Addons"
                actionLabel="Configure"
                onClick={onOpenSources}
              />
              <SelectRow
                glassMode={glassMode}
                title="Streaming Quality"
                badge="In use"
                subtitle={liveNerdText ?? "Active desktop network streaming tier"}
                value={settings.wifiQuality}
                options={[
                  { value: "low", label: "Low (64 kbps)" },
                  { value: "normal", label: "Normal (128 kbps)" },
                  { value: "high", label: "High (256 kbps)" },
                  { value: "lossless", label: "Lossless (FLAC 16-bit)" },
                  { value: "hi_res", label: "Hi-Res (FLAC 24-bit)" },
                ]}
                onChange={handleStreamingQualityChange}
              />
              <ToggleRow
                glassMode={glassMode}
                title="Dolby Atmos"
                subtitle={spatialSubtitle}
                checked={settings.dolbyAtmos}
                onChange={(v) => update("dolbyAtmos", v)}
              />
              <ToggleRow
                glassMode={glassMode}
                title="Bit-Perfect (WASAPI Exclusive)"
                subtitle={
                  policyStatus
                    ? `${policyStatus.hardwareBitPerfectDetail} (${policyStatus.activeEndpointName})`
                    : "Bypass Windows mixer and DSP for direct hardware output"
                }
                checked={settings.bitPerfect}
                onChange={(v) => update("bitPerfect", v)}
              />
            </SectionSurface>
          </section>
        )}

        {/* ═══════════════════ 3. NATIVE LOSSLESS SUB-PAGE ═══════════════════ */}
        {activeSubPage === "native_lossless" && (
          <section className="ps-section">
            <SectionSurface glassMode={glassMode}>
              <SelectRow
                glassMode={glassMode}
                title="Focus Quality"
                subtitle="Preferred Monochrome lossless stream target"
                value={settings.nativeLosslessQuality}
                options={[
                  { value: "auto", label: "Auto (Best Available)" },
                  { value: "flac_16", label: "FLAC 16-bit (CD)" },
                  { value: "flac_24", label: "FLAC 24-bit (Hi-Res)" },
                ]}
                onChange={(v) => update("nativeLosslessQuality", v)}
              />
              <ActionRow
                glassMode={glassMode}
                title="Native Lossless Session"
                subtitle={
                  monochromeVerified
                    ? "Active Monochrome session verified and persisted"
                    : "Complete quick verification to unlock native FLAC streaming"
                }
                statusText={monochromeVerified ? "Verified" : "Unverified"}
                statusTone={monochromeVerified ? "ok" : "warn"}
                actionLabel={monochromeVerified ? "Re-verify" : "Verify"}
                onClick={() => {
                  setMonochromeChallengeError(null);
                  setOpenModal("monochrome_verify");
                }}
              />
            </SectionSurface>
          </section>
        )}

        {/* ═══════════════════ 4. DOWNLOADS SUB-PAGE ═══════════════════ */}
        {activeSubPage === "downloads" && (
          <>
            <section className="ps-section">
              <SectionSurface glassMode={glassMode}>
                <SelectRow
                  glassMode={glassMode}
                  title="Download Quality"
                  subtitle="Target audio format when saving tracks offline"
                  value={settings.downloadQuality}
                  options={[
                    { value: "standard", label: "Standard (~128 kbps)" },
                    { value: "high", label: "High (256 kbps)" },
                    { value: "lossless", label: "Lossless (FLAC 16-bit)" },
                    { value: "hi_res", label: "Hi-Res (FLAC 24-bit)" },
                  ]}
                  onChange={(v) => {
                    update("downloadQuality", v);
                    showToast(`Download quality set to ${DOWNLOAD_QUALITY_LABELS[v]}`);
                  }}
                />
                <div className="ps-row ps-row-stack">
                  <div className="ps-row-text">
                    <strong>Download Location</strong>
                    <small>
                      {settings.downloadLocation.trim()
                        ? `Custom folder · ${effectiveDownloadDir || settings.downloadLocation}`
                        : `Default folder · ${effectiveDownloadDir || defaultDownloadDir || "%LOCALAPPDATA%\\BasaltMusic\\downloads"}`}
                    </small>
                  </div>
                  <div className="ps-path-editor">
                    <ObsidianGlassInput
                      value={downloadPathDraft}
                      onChange={(e) => setDownloadPathDraft(e.target.value)}
                      placeholder={defaultDownloadDir || "C:\\Users\\...\\BasaltMusic\\downloads"}
                      spellCheck={false}
                      className="flex-1"
                    />
                    <ObsidianGlassButton
                      size="sm"
                      disabled={downloadPathSaving}
                      onClick={handleSaveDownloadFolder}
                    >
                      {downloadPathSaving ? "Saving…" : "Save"}
                    </ObsidianGlassButton>
                    {settings.downloadLocation.trim() !== "" && (
                      <ObsidianGlassButton
                        size="sm"
                        disabled={downloadPathSaving}
                        onClick={handleResetDownloadFolder}
                      >
                        Reset
                      </ObsidianGlassButton>
                    )}
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => {
                        void invoke<string>("open_downloads_folder")
                          .then((dir) => showToast(`Opened ${dir}`))
                          .catch((err) => showToast(String(err)));
                      }}
                    >
                      Open Folder
                    </ObsidianGlassButton>
                  </div>
                </div>
              </SectionSurface>
            </section>

            <section className="ps-section">
              <div className="ps-section-title">OFFLINE FLAC CACHE</div>
              <SectionSurface glassMode={glassMode}>
                <div className="ps-row">
                  <div className="ps-row-text">
                    <strong>Transcoded FLAC Cache</strong>
                    <small>
                      {flacCacheStats
                        ? `${flacCacheStats.entryCount} cached tracks · ${flacCacheMb} MB / ${flacBudgetMb} MB budget`
                        : "Checking cache usage…"}
                    </small>
                  </div>
                  <div className="flex items-center gap-2">
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => {
                        void invoke<number>("trim_flac_cache")
                          .then((removed) => {
                            refreshFlacCache();
                            showToast(removed > 0 ? `Trimmed ${removed} cached files` : "Cache already within budget");
                          })
                          .catch((err) => showToast(String(err)));
                      }}
                    >
                      Trim
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => {
                        void invoke<number>("clear_flac_cache")
                          .then((removed) => {
                            refreshFlacCache();
                            showToast(`Cleared ${removed} cached FLAC files`);
                          })
                          .catch((err) => showToast(String(err)));
                      }}
                    >
                      Clear Cache
                    </ObsidianGlassButton>
                  </div>
                </div>
              </SectionSurface>
            </section>
          </>
        )}

        {/* ═══════════════════ 5. APPEARANCE SUB-PAGE ═══════════════════ */}
        {activeSubPage === "appearance" && (
          <section className="ps-section">
            <SectionSurface glassMode={glassMode}>
              <div className="ps-row">
                <div className="ps-row-text">
                  <strong>Surface Theme</strong>
                  <small>Switch between Liquid Glass refraction and pure OLED monochrome</small>
                </div>
                <div className="ps-theme-tabs">
                  <ObsidianGlassTabs<GlassMode>
                    aria-label="Surface Theme"
                    size="sm"
                    value={glassMode}
                    options={[
                      { value: "liquid_glass", label: "Liquid Glass" },
                      { value: "frosted", label: "Frosted" },
                      { value: "pure_oled", label: "Pure OLED" },
                    ]}
                    onValueChange={(next) => {
                      onGlassModeChange(next);
                      update("glassMode", next);
                    }}
                  />
                </div>
              </div>

              <ToggleRow
                glassMode={glassMode}
                title="Animated cover art"
                subtitle="Display looping video canvas on the Now Playing screen"
                checked={canvasEnabled}
                onChange={(v) => {
                  onToggleCanvas(v);
                  update("canvasEnabled", v);
                }}
              />
              {canvasEnabled && (
                <>
                  <ToggleRow
                    glassMode={glassMode}
                    indent
                    title="Canvas in Lyrics"
                    subtitle="Keep subtle animated backdrop visible behind synced lyrics"
                    checked={settings.canvasInLyrics}
                    onChange={(v) => update("canvasInLyrics", v)}
                  />
                  <ActionRow
                    glassMode={glassMode}
                    indent
                    title="Set up Spotify Canvas"
                    subtitle={
                      authStatus?.spotifySpDcSet
                        ? authStatus.spotifyTokenReady
                          ? "Connected · Spotify Canvas token active"
                          : "Cookie saved · refreshing token automatically"
                        : "Paste your Spotify sp_dc cookie to enable looping Canvas videos"
                    }
                    statusText={authStatus?.spotifySpDcSet ? "Connected" : undefined}
                    statusTone="ok"
                    actionLabel={authStatus?.spotifySpDcSet ? "Update" : "Set up"}
                    onClick={() => setOpenModal("spotify_canvas")}
                  />
                  {authStatus?.spotifySpDcSet && (
                    <ToggleRow
                      glassMode={glassMode}
                      indent
                      title="Prioritize Video Canvas"
                      subtitle="Prefer Spotify Canvas loops over static album artwork"
                      checked={settings.prioritizeVideoCanvas}
                      onChange={(v) => update("prioritizeVideoCanvas", v)}
                    />
                  )}
                </>
              )}

              <ToggleRow
                glassMode={glassMode}
                title="Reduced glass & effects"
                subtitle={
                  effectiveReducedEffects
                    ? "Lightweight CSS glass only · live WebGL refraction, heavy blur & auras off (low RAM/GPU)"
                    : "Full WebGL refraction, live glass haze, auras & 3D transitions active"
                }
                checked={effectiveReducedEffects}
                onChange={(v) => {
                  update("reducedEffects", v);
                  onReducedEffectsChange?.(v);
                }}
              />

              <ToggleRow
                glassMode={glassMode}
                title="Synced lyrics"
                subtitle="Highlight live time-synced lyrics during playback"
                checked={settings.syncedLyrics}
                onChange={(v) => update("syncedLyrics", v)}
              />
              {settings.syncedLyrics && (
                <>
                  <ToggleRow
                    glassMode={glassMode}
                    indent
                    title="Prioritize syllable sync"
                    subtitle="Prefer word-by-word karaoke timing over line-level LRC"
                    checked={settings.prioritizeSyllableSync}
                    onChange={(v) => update("prioritizeSyllableSync", v)}
                  />
                  <ToggleRow
                    glassMode={glassMode}
                    indent
                    title="Blur unfocused lyrics"
                    subtitle="Softly blur inactive lines to keep focus on the active vocal"
                    checked={settings.blurUnfocusedLyrics}
                    onChange={(v) => update("blurUnfocusedLyrics", v)}
                  />
                  <ActionRow
                    glassMode={glassMode}
                    indent
                    title="Lyrics sources"
                    subtitle={`${settings.lyricsSources.length} active providers · priority order`}
                    actionLabel="Configure"
                    onClick={() => setOpenModal("lyrics_sources")}
                  />
                  <ActionRow
                    glassMode={glassMode}
                    indent
                    title="Translation language"
                    subtitle={
                      !settings.translationLanguage || settings.translationLanguage === "Off"
                        ? "App language (disabled)"
                        : (translationLanguages.find(
                            (l) =>
                              l.code.toLowerCase() === settings.translationLanguage.toLowerCase(),
                          )?.fallbackName ?? settings.translationLanguage)
                    }
                    actionLabel="Choose"
                    onClick={() => {
                      setTranslationQuery("");
                      setOpenModal("translation_language");
                    }}
                  />
                </>
              )}

              <SelectRow
                glassMode={glassMode}
                title="Lyrics Style"
                subtitle="Visual renderer for live synced lyrics"
                value={settings.lyricsStyle}
                options={LYRICS_STYLE_OPTIONS.map((opt) => ({
                  value: opt.value,
                  label: opt.label,
                }))}
                onChange={(v) => update("lyricsStyle", normalizeLyricsStyle(v))}
              />
              <ToggleRow
                glassMode={glassMode}
                title="Linear Progress Bar"
                subtitle="Use a minimal hairline scrub bar instead of thick pill"
                checked={settings.linearProgressBar}
                onChange={(v) => update("linearProgressBar", v)}
              />
              <ToggleRow
                glassMode={glassMode}
                title="Live Background"
                subtitle="Dynamic artwork-tinted aura behind player surfaces"
                checked={effectiveLiveBackground}
                onChange={(v) => {
                  update("liveBackground", v);
                  onLiveBackgroundChange?.(v);
                }}
              />
              <SelectRow
                glassMode={glassMode}
                title="Edge Aura"
                subtitle="Beat-reactive rising edge wisps synced to artwork colors"
                value={edgeAuraMode}
                options={[
                  { value: "off", label: "Off" },
                  { value: "subtle", label: "Subtle" },
                  { value: "vivid", label: "Vivid" },
                  { value: "extreme", label: "Extreme" },
                ]}
                onChange={(v) => {
                  const next = (
                    v === "off" || v === "vivid" || v === "extreme" ? v : "subtle"
                  ) as EdgeAuraMode;
                  update("edgeAuraMode", next);
                  onEdgeAuraModeChange(next);
                }}
              />
              <ToggleRow
                glassMode={glassMode}
                title="Immersive Player Mode"
                subtitle="Full-bleed artwork & lyric sheet when expanded"
                checked={settings.immersivePlayerMode}
                onChange={(v) => update("immersivePlayerMode", v)}
              />
              <SelectRow
                glassMode={glassMode}
                title="Music Change Transition"
                subtitle="Artwork transition style synced to track changes"
                value={settings.musicChangeTransition}
                options={[
                  { value: "shatter", label: "3D Shatter Wave (New)" },
                  { value: "sketch", label: "Sketch Wave" },
                  { value: "classic", label: "Classic Fade & Slide (Older)" },
                ]}
                onChange={(v) => update("musicChangeTransition", v)}
              />
            </SectionSurface>
          </section>
        )}

        {/* ═══════════════════ 6. ABOUT US SUB-PAGE (mirrors AboutScreen.kt) ═══════════════════ */}
        {activeSubPage === "about" && (
          <>
            <section className="ps-section">
              <SectionSurface glassMode={glassMode}>
                <div className="ps-about-hero">
                  <div className="ps-about-icon" aria-hidden="true">
                    <img src={basaltLogoAnimated} alt="" width={34} height={34} draggable={false} />
                  </div>
                  <div>
                    <h2 className="ps-about-name">Basalt Music</h2>
                    <p className="ps-about-ver">
                      Version 0.1.2 · Windows Native (Rust Float32 DSP + Tauri v2)
                    </p>
                  </div>
                </div>
              </SectionSurface>
            </section>

            <section className="ps-section">
              <div className="ps-section-title">DEVELOPER</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Purval (@purval26)"
                  subtitle="Developer & maintainer of Basalt Music on GitHub"
                  actionLabel="GitHub"
                  onClick={() => openExternalLink(GITHUB_PROFILE_URL)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Basalt Music Repository"
                  subtitle="Native Windows Rust audio engine, WASAPI Exclusive, JadOO DSP & Liquid Glass UI"
                  actionLabel="Repo"
                  onClick={() => openExternalLink(GITHUB_REPO_URL)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Varun7009"
                  subtitle="Upstream Android player creator on GitHub"
                  actionLabel="Upstream"
                  onClick={() => openExternalLink(UPSTREAM_REPO_URL)}
                />
              </SectionSurface>
            </section>

            <section className="ps-section">
              <div className="ps-section-title">PROJECT</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Star on GitHub"
                  subtitle="Support Basalt Music development on GitHub"
                  actionLabel="Open"
                  onClick={() => openExternalLink(GITHUB_REPO_URL)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Report an Issue / Request Feature"
                  subtitle="Open a bug report or feature request on GitHub Issues"
                  actionLabel="Issues"
                  onClick={() => openExternalLink(GITHUB_ISSUES_URL)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Download App Logs"
                  subtitle="Export full diagnostic report & session logs straight to your Downloads folder"
                  actionLabel={logActionBusy === "export" ? "Saving…" : "Download"}
                  onClick={handleDownloadAppLogs}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Share App Logs"
                  subtitle="Save report to Downloads, copy to clipboard, and reveal the file in Explorer"
                  actionLabel={logActionBusy === "share" ? "Preparing…" : "Share"}
                  onClick={handleShareAppLogs}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Inspect Live Diagnostics"
                  subtitle="Preview audio engine, DSP, provider status, crash dumps, and live event timeline"
                  actionLabel="Inspect"
                  onClick={() => setOpenModal("diagnostics")}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Check for Updates"
                  subtitle={updateRowSummary.subtitle}
                  statusText={updateRowSummary.statusText}
                  statusTone={updateRowSummary.statusTone}
                  actionLabel={updateLoading ? "Checking…" : "Check"}
                  onClick={() => setOpenModal("update")}
                />
              </SectionSurface>
            </section>
          </>
        )}
        </div>
      </div>

      {/* ═══════════════════ ONE-TIME FLAC LOSSLESS WARNING DIALOG (MusicQualityWarningCopy.kt) ═══════════════════ */}
      <GlassDialog
        open={pendingLosslessTier !== null}
        onOpenChange={(next) => !next && setPendingLosslessTier(null)}
      >
        <GlassDialogContent className="max-w-md">
          {pendingLosslessTier && (() => {
            const is24 = pendingLosslessTier === "hi_res";
            const depthLabel = is24 ? "24 Bits" : "16 Bits";
            const perSongMb = is24 ? 38 : 25;
            const per30Mb = perSongMb * 30;
            return (
              <>
                <GlassDialogTitle>Lossless FLAC {depthLabel} — Before You Continue</GlassDialogTitle>
                <GlassDialogDescription>
                  Review storage and source details before switching to local FLAC transcoding.
                </GlassDialogDescription>
                <div className="mt-3 flex flex-col gap-2 text-sm text-neutral-300">
                  <p>
                    <strong>Storage:</strong> about {perSongMb} MB per song, roughly {per30Mb} MB for 30
                    songs. Cached tracks can be cleared anytime in Downloads settings.
                  </p>
                  <p>
                    <strong>Network:</strong> streams the source audio over your network (~3–6 MB per song
                    for YouTube sources, or native FLAC when Monochrome Lossless is verified).
                  </p>
                  <p className="text-neutral-400">
                    {is24
                      ? "Note: YouTube audio is stored lossy, so 24-bit means the file is encoded and saved at 24-bit depth unless served by a native Hi-Res source."
                      : "Note: non-FLAC streams are transcoded to 16-bit FLAC locally for consistent DSP playback."}
                  </p>
                </div>
                <GlassDialogFooter>
                  <ObsidianGlassButton
                    size="sm"
                    onClick={() => setPendingLosslessTier(null)}
                  >
                    Cancel
                  </ObsidianGlassButton>
                  <ObsidianGlassButton
                    size="sm"
                    onClick={() => {
                      const tier = pendingLosslessTier;
                      setPendingLosslessTier(null);
                      applyStreamingQuality(tier, true);
                    }}
                  >
                    Got it — Use {depthLabel}
                  </ObsidianGlassButton>
                </GlassDialogFooter>
              </>
            );
          })()}
        </GlassDialogContent>
      </GlassDialog>

      {/* ═══════════════════ SETTINGS MODALS ═══════════════════ */}
      <GlassDialog open={openModal !== null} onOpenChange={(next) => !next && setOpenModal(null)}>
        <GlassDialogContent className="max-w-md">
          <GlassDialogTitle>
            {openModal === "lyrics_sources"
              ? "Lyrics Sources"
              : openModal === "translation_language"
                ? "Translation language"
                : openModal === "spotify_canvas"
                  ? "Spotify Canvas"
                  : openModal === "monochrome_verify"
                    ? "Verify Native Lossless"
                    : openModal === "audio_pipeline"
                      ? "Windows Audio Pipeline"
                      : openModal === "diagnostics"
                        ? "System Diagnostics"
                        : "Check Update"}
          </GlassDialogTitle>
          <GlassDialogDescription>
            {openModal === "lyrics_sources"
              ? "Choose active providers queried for synced lyrics."
              : openModal === "translation_language"
                ? "Search and pick the language lyrics translate into."
                : openModal === "spotify_canvas"
                  ? "Paste your Spotify sp_dc cookie to enable looping Canvas video artwork. Regular playback does not need this."
                  : openModal === "monochrome_verify"
                    ? "Complete the quick check below to activate your Native Lossless session."
                    : openModal === "audio_pipeline"
                      ? "Live WASAPI endpoint, bit-perfect status, and detected Windows output devices."
                      : openModal === "diagnostics"
                        ? "Live engine, provider, auth, and storage snapshot."
                        : "Basalt Music v0.1.2 (Tauri v2 + Rust Float32 engine)."}
          </GlassDialogDescription>

          {openModal === "audio_pipeline" && (
            <div className="mt-3 flex flex-col gap-3">
              <div className="obs-update-card">
                <div className="obs-update-row">
                  <span>Active Endpoint</span>
                  <strong>{policyStatus?.activeEndpointName || "Default Windows Output"}</strong>
                </div>
                <div className="obs-update-row">
                  <span>Output Mode</span>
                  <strong>
                    {policyStatus?.outputMode === "wasapiExclusive" ? "WASAPI Exclusive" : "WASAPI Shared"}
                  </strong>
                </div>
                <div className="obs-update-row">
                  <span>Hardware Bit-Perfect</span>
                  <strong>{policyStatus?.hardwareBitPerfect ? "Active" : "Inactive"}</strong>
                </div>
                <div className="obs-update-row">
                  <span>DSP Format</span>
                  <strong>{policyStatus?.dspFormat || "32-bit Float"}</strong>
                </div>
                {liveNerdText && (
                  <div className="obs-update-row">
                    <span>Current Stream</span>
                    <strong>{liveNerdText}</strong>
                  </div>
                )}
              </div>

              {outputDevices.length > 0 && (
                <div className="ps-device-list">
                  <div className="ps-section-title" style={{ marginBottom: 6 }}>
                    DETECTED WINDOWS DEVICES ({outputDevices.length})
                  </div>
                  {outputDevices.map((dev) => (
                    <div key={dev.name} className="ps-device-item">
                      <div>
                        <strong>
                          {dev.name} {dev.isDefault ? "• Default" : ""}
                        </strong>
                        <small>
                          {(dev.minSampleRate / 1000).toFixed(1)}–{(dev.maxSampleRate / 1000).toFixed(1)} kHz ·{" "}
                          {dev.channels}ch · {dev.routeKind}
                        </small>
                      </div>
                      {dev.supportsExclusive && <span className="ps-status-pill ps-status-ok">Exclusive</span>}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {openModal === "monochrome_verify" && (
            <div className="mt-3 flex flex-col gap-3">
              {monochromeChallengeError && (
                <p style={{ color: "#ef4444", fontSize: 12, margin: 0 }}>
                  {monochromeChallengeError}
                </p>
              )}
              <div
                style={{
                  position: "relative",
                  width: "100%",
                  height: 120,
                  borderRadius: 12,
                  overflow: "hidden",
                  background: "#000000",
                  border: "1px solid rgba(255, 255, 255, 0.1)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                }}
              >
                <iframe
                  key={monochromeRetryKey}
                  src="https://monochrome.st/challenge"
                  title="Monochrome Check"
                  style={{ border: 0, width: "100%", height: 110, background: "transparent" }}
                />
                {!monochromeChallengeInteractive && !monochromeChallengeError && authBusy !== "monochrome" && (
                  <div
                    style={{
                      position: "absolute",
                      inset: 0,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                      background: "rgba(0, 0, 0, 0.72)",
                      fontSize: 13,
                      color: "rgba(255, 255, 255, 0.8)",
                      pointerEvents: "none",
                    }}
                  >
                    Loading verification check…
                  </div>
                )}
              </div>
              <div className="flex items-center gap-2">
                <ObsidianGlassButton
                  size="sm"
                  disabled={authBusy === "monochrome"}
                  onClick={() => setMonochromeRetryKey((k) => k + 1)}
                >
                  Retry
                </ObsidianGlassButton>
                <ObsidianGlassButton
                  size="sm"
                  disabled={authBusy === "monochrome"}
                  onClick={() => {
                    if (authBusy !== null) return;
                    setAuthBusy("monochrome");
                    setMonochromeChallengeError(null);
                    void invoke<BridgeStatusLite>("solve_monochrome_turnstile", { interactive: true })
                      .then((next) => {
                        setAuthStatus(next);
                        showToast("Native Lossless session verified");
                        setOpenModal(null);
                      })
                      .catch((err) => setMonochromeChallengeError(String(err)))
                      .finally(() => setAuthBusy(null));
                  }}
                >
                  {authBusy === "monochrome" ? "Verifying…" : "Open External Window"}
                </ObsidianGlassButton>
              </div>
            </div>
          )}

          {openModal === "spotify_canvas" && (
            <div className="mt-3 flex flex-col gap-3">
              <ObsidianGlassInput
                type="password"
                value={spDcInput}
                onChange={(e) => setSpDcInput(e.target.value)}
                placeholder="Paste Spotify sp_dc cookie"
                spellCheck={false}
              />
              <div className="flex items-center gap-2">
                <ObsidianGlassButton
                  size="sm"
                  disabled={authBusy !== null || !spDcInput.trim()}
                  onClick={() => {
                    if (authBusy !== null || !spDcInput.trim()) return;
                    setAuthBusy("spotify");
                    const cookie = spDcInput.trim();
                    void invoke("set_spotify_sp_dc", { spDc: cookie })
                      .then(() => invoke("harvest_spotify_token"))
                      .then(() => {
                        setSpDcInput("");
                        refreshAuthStatus();
                        showToast("Spotify Canvas connected");
                        setOpenModal(null);
                      })
                      .catch((err) => showToast(String(err)))
                      .finally(() => setAuthBusy(null));
                  }}
                >
                  {authBusy === "spotify" ? "Connecting…" : "Save & Connect"}
                </ObsidianGlassButton>
              </div>
            </div>
          )}

          {openModal === "lyrics_sources" && (
            <div className="mt-3 flex flex-col gap-1 max-h-[340px] overflow-y-auto pr-1">
              {[
                ...settings.lyricsSources.filter((s) => ALL_LYRICS_SOURCES.includes(s)),
                ...ALL_LYRICS_SOURCES.filter((s) => !settings.lyricsSources.includes(s)),
              ].map((src) => {
                const enabledIdx = settings.lyricsSources.indexOf(src);
                const isEnabled = enabledIdx !== -1;
                return (
                  <div key={src} className="flex items-center gap-1">
                    <div className="flex-1">
                      <ToggleRow
                        glassMode={glassMode}
                        title={src}
                        subtitle={isEnabled ? `Priority #${enabledIdx + 1}` : "Disabled"}
                        checked={isEnabled}
                        onChange={() => toggleLyricsSource(src)}
                      />
                    </div>
                    {isEnabled && (
                      <div className="flex items-center gap-1 pr-1">
                        <ObsidianGlassButton
                          size="sm"
                          className="px-2"
                          disabled={enabledIdx === 0}
                          aria-label={`Move ${src} up`}
                          onClick={() => moveLyricsSource(src, -1)}
                        >
                          ↑
                        </ObsidianGlassButton>
                        <ObsidianGlassButton
                          size="sm"
                          className="px-2"
                          disabled={enabledIdx === settings.lyricsSources.length - 1}
                          aria-label={`Move ${src} down`}
                          onClick={() => moveLyricsSource(src, 1)}
                        >
                          ↓
                        </ObsidianGlassButton>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {openModal === "translation_language" && (() => {
            const fallbackList = [
              { code: "en", fallbackName: "English" },
              { code: "hi", fallbackName: "Hindi" },
              { code: "es", fallbackName: "Spanish" },
              { code: "ja", fallbackName: "Japanese" },
              { code: "ko", fallbackName: "Korean" },
              { code: "fr", fallbackName: "French" },
              { code: "de", fallbackName: "German" },
            ];
            const pool = translationLanguages.length > 0 ? translationLanguages : fallbackList;
            const needle = translationQuery.trim().toLowerCase();
            const showDefault = !needle || "app language".includes(needle);
            const filtered = needle
              ? pool.filter(
                  (l) =>
                    l.fallbackName.toLowerCase().includes(needle) ||
                    l.code.toLowerCase().includes(needle),
                )
              : pool;
            const current = (settings.translationLanguage || "").trim().toLowerCase();
            const isDefaultSelected = !current || current === "off";

            return (
              <div className="mt-3 flex flex-col gap-3">
                <div className="tl-search-wrap">
                  <svg
                    className="tl-search-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    aria-hidden="true"
                  >
                    <circle cx="11" cy="11" r="7" />
                    <path d="m20 20-3.5-3.5" />
                  </svg>
                  <ObsidianGlassInput
                    value={translationQuery}
                    onChange={(e) => setTranslationQuery(e.target.value)}
                    placeholder="Search languages"
                    className="tl-search-input"
                  />
                </div>
                <div className="tl-list" role="listbox" aria-label="Translation languages">
                  {showDefault && (
                    <button
                      type="button"
                      role="option"
                      aria-selected={isDefaultSelected}
                      className={`tl-row${isDefaultSelected ? " is-selected" : ""}`}
                      onClick={() => {
                        update("translationLanguage", "Off");
                        setOpenModal(null);
                      }}
                    >
                      <span>App language</span>
                      {isDefaultSelected && (
                        <svg
                          className="tl-check"
                          viewBox="0 0 24 24"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="2.5"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          aria-hidden="true"
                        >
                          <path d="M20 6 9 17l-5-5" />
                        </svg>
                      )}
                    </button>
                  )}
                  {filtered.map((lang) => {
                    const selected =
                      !isDefaultSelected &&
                      (current === lang.code.toLowerCase() ||
                        current === lang.fallbackName.toLowerCase());
                    return (
                      <button
                        key={lang.code}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        className={`tl-row${selected ? " is-selected" : ""}`}
                        onClick={() => {
                          update("translationLanguage", lang.code);
                          setOpenModal(null);
                        }}
                      >
                        <span>{lang.fallbackName}</span>
                        {selected && (
                          <svg
                            className="tl-check"
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="2.5"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            aria-hidden="true"
                          >
                            <path d="M20 6 9 17l-5-5" />
                          </svg>
                        )}
                      </button>
                    );
                  })}
                  {!showDefault && filtered.length === 0 && (
                    <div className="tl-empty">No matching languages</div>
                  )}
                </div>
              </div>
            );
          })()}

          {openModal === "diagnostics" && (
            <div className="mt-3 flex flex-col gap-3">
              {diagnosticsLoading && (
                <p className="text-sm text-neutral-300">Collecting live diagnostics…</p>
              )}
              {diagnosticsError && (
                <p className="text-sm text-red-400">{diagnosticsError}</p>
              )}
              {diagnosticsReport && (
                <>
                  <div className="flex flex-wrap items-center gap-2 text-xs text-neutral-400">
                    <span>{diagnosticsReport.eventCount ?? 0} session events captured</span>
                    <span>·</span>
                    <span>
                      {diagnosticsReport.hasCrashReport
                        ? "Crash dump attached"
                        : "No uncaught crashes"}
                    </span>
                  </div>
                  <pre className="obs-diag-pre">{diagnosticsReport.formattedReport}</pre>
                  <div className="flex flex-wrap items-center gap-2">
                    <ObsidianGlassButton
                      size="sm"
                      disabled={logActionBusy !== null}
                      onClick={handleDownloadAppLogs}
                    >
                      {logActionBusy === "export" ? "Saving…" : "Save to Downloads"}
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      size="sm"
                      disabled={logActionBusy !== null}
                      onClick={handleShareAppLogs}
                    >
                      {logActionBusy === "share" ? "Preparing…" : "Share / Reveal File"}
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => {
                        void navigator.clipboard
                          .writeText(diagnosticsReport.formattedReport)
                          .then(() => showToast("Diagnostics copied to clipboard"));
                      }}
                    >
                      Copy Report
                    </ObsidianGlassButton>
                    <ObsidianGlassButton size="sm" onClick={runDiagnosticsCheck}>
                      Refresh
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      size="sm"
                      disabled={logActionBusy !== null}
                      onClick={handleClearAppLogs}
                    >
                      Clear Logs
                    </ObsidianGlassButton>
                  </div>
                </>
              )}
            </div>
          )}

          {openModal === "update" && (
            <div className="mt-3 flex flex-col gap-3">
              {updateLoading && (
                <div className="obs-update-card">
                  <div className="obs-update-row">
                    <span>Status</span>
                    <span className="ps-status-pill ps-status-muted">Checking…</span>
                  </div>
                  <p className="text-sm text-neutral-300 m-0">
                    Checking GitHub Releases for the latest Basalt Music version…
                  </p>
                </div>
              )}
              {!updateLoading && updateError && (
                <div className="obs-update-card">
                  <div className="obs-update-row">
                    <span>Status</span>
                    <span className="ps-status-pill ps-status-warn">Check Failed</span>
                  </div>
                  <p className="text-sm text-red-400 m-0">{updateError}</p>
                  <div className="flex flex-wrap items-center gap-2">
                    <ObsidianGlassButton size="sm" onClick={runUpdateCheck}>
                      Retry Check
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => openExternalLink(GITHUB_RELEASES_URL)}
                    >
                      Open Releases on GitHub ↗
                    </ObsidianGlassButton>
                  </div>
                </div>
              )}
              {!updateLoading && !updateError && updateResult && (
                <div className="obs-update-card">
                  <div className="obs-update-row">
                    <span>Status</span>
                    <span
                      className={`ps-status-pill ${
                        resolvedUpdateStatus === "update_available"
                          ? "ps-status-ok"
                          : resolvedUpdateStatus === "up_to_date"
                            ? "ps-status-ok"
                            : "ps-status-muted"
                      }`}
                    >
                      {resolvedUpdateStatus === "update_available"
                        ? "Update Available"
                        : resolvedUpdateStatus === "up_to_date"
                          ? "Already Up to Date"
                          : resolvedUpdateStatus === "ahead_of_release"
                            ? "Dev Build"
                            : "Already Up to Date"}
                    </span>
                  </div>
                  <div className="obs-update-row">
                    <span>Installed Version</span>
                    <strong>v{updateResult.currentVersion}</strong>
                  </div>
                  <div className="obs-update-row">
                    <span>Latest Release</span>
                    <strong>
                      {resolvedUpdateStatus === "no_releases"
                        ? "No releases published yet"
                        : `v${updateResult.latestVersion}`}
                    </strong>
                  </div>
                  {updateResult.publishedAt && (
                    <div className="obs-update-row">
                      <span>Published</span>
                      <strong>{updateResult.publishedAt.slice(0, 10)}</strong>
                    </div>
                  )}
                  <p className="text-xs text-neutral-300 m-0">
                    {resolvedUpdateStatus === "update_available"
                      ? `Basalt Music v${updateResult.latestVersion} (${updateResult.releaseName}) is available to download.`
                      : resolvedUpdateStatus === "up_to_date"
                        ? `You're already running the latest version of Basalt Music (v${updateResult.currentVersion}).`
                        : resolvedUpdateStatus === "ahead_of_release"
                          ? `You're running v${updateResult.currentVersion}, which is newer than the latest published release (v${updateResult.latestVersion}).`
                          : `You're running Basalt Music v${updateResult.currentVersion}. No GitHub releases are published yet — future releases will appear here automatically.`}
                  </p>
                  {updateResult.releaseNotes && (
                    <pre className="obs-diag-pre">{updateResult.releaseNotes}</pre>
                  )}
                  <div className="flex flex-wrap items-center gap-2">
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => openExternalLink(updateResult.releaseUrl || GITHUB_RELEASES_URL)}
                    >
                      {resolvedUpdateStatus === "update_available"
                        ? "Download Release on GitHub ↗"
                        : resolvedUpdateStatus === "no_releases"
                          ? "Open Releases Page ↗"
                          : "View Release on GitHub ↗"}
                    </ObsidianGlassButton>
                    <ObsidianGlassButton size="sm" onClick={runUpdateCheck}>
                      Re-check
                    </ObsidianGlassButton>
                  </div>
                </div>
              )}
            </div>
          )}

          <GlassDialogFooter>
            <GlassDialogClose variant="solid">Done</GlassDialogClose>
          </GlassDialogFooter>
        </GlassDialogContent>
      </GlassDialog>
    </div>
  );
}
