import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconLayers, IconWaveform } from "./Icons";
import { ObsidianGlassButton, ObsidianGlassInput } from "@/components/liquid-glass/ObsidianGlass";
import { GlassButton } from "@/components/liquid-glass/glass-button";
import { GlassCard } from "@/components/liquid-glass/glass-card";
import {
  GlassDialog,
  GlassDialogClose,
  GlassDialogContent,
  GlassDialogDescription,
  GlassDialogFooter,
  GlassDialogTitle,
} from "@/components/liquid-glass/glass-dialog";
import { GlassSelect } from "@/components/liquid-glass/glass-select";
import { GlassTabs } from "@/components/liquid-glass/glass-tabs";
import { RangeSlider } from "@/components/liquid-glass/controls/RangeSlider";
import { Switch } from "@/components/liquid-glass/controls/Switch";
import type { GlassMode } from "@/components/liquid-glass/LiquidGlassSurface";
import type { EdgeAuraMode } from "@/components/EdgeBeatAura";
import { normalizeTrackTransitionStyle, type TrackTransitionStyle } from "./ArtworkTransitionCanvas";
import {
  LYRICS_STYLE_OPTIONS,
  OBSIDIAN_SETTINGS_EVENT,
  normalizeLyricsStyle,
  type LyricsStyle,
} from "./lyricsStyle";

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
    const parsed = JSON.parse(raw);
    return {
      ...DEFAULT_SETTINGS,
      ...parsed,
      lyricsSources: normalizeSavedLyricsSources(parsed?.lyricsSources),
      lyricsStyle: normalizeLyricsStyle(parsed?.lyricsStyle),
      musicChangeTransition: normalizeTrackTransitionStyle(parsed?.musicChangeTransition),
      edgeAuraMode:
        parsed?.edgeAuraMode === "off" ||
        parsed?.edgeAuraMode === "subtle" ||
        parsed?.edgeAuraMode === "vivid" ||
        parsed?.edgeAuraMode === "extreme"
          ? parsed.edgeAuraMode
          : "subtle",
    };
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

function SectionSurface({
  glassMode,
  children,
}: {
  glassMode: GlassMode;
  hero?: boolean;
  children: ReactNode;
}) {
  if (glassMode === "liquid_glass") {
    return (
      <GlassCard className="ps-real-glass-card w-full rounded-[28px] p-1">
        <div className="ps-real-glass-inner">{children}</div>
      </GlassCard>
    );
  }
  return (
    <div className={`ps-card ps-card-${glassMode}`}>
      {children}
    </div>
  );
}

function ToggleRow({
  glassMode,
  title,
  subtitle,
  checked,
  onChange,
  indent = false,
  badge,
}: {
  glassMode: GlassMode;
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
      {glassMode === "liquid_glass" ? (
        <Switch
          checked={checked}
          onChange={onChange}
          label=""
          theme="dark"
          color="#aea69b"
          size="sm"
        />
      ) : (
        <button
          type="button"
          role="switch"
          aria-checked={checked}
          aria-label={title}
          className={`ps-fallback-switch${checked ? " on" : ""}`}
          onClick={() => onChange(!checked)}
        >
          <span />
        </button>
      )}
    </div>
  );
}

function SelectRow<T extends string>({
  glassMode,
  title,
  subtitle,
  value,
  options,
  onChange,
  badge,
}: {
  glassMode: GlassMode;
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
      {glassMode === "liquid_glass" ? (
        <div className="ps-real-select">
          <GlassSelect
            label=""
            value={value}
            options={options}
            onValueChange={(next) => {
              if (next) onChange(next as T);
            }}
            className="!w-52 !gap-0"
          />
        </div>
      ) : (
        <select
          className="ps-fallback-select"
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
      )}
    </div>
  );
}

function ActionRow({
  glassMode,
  title,
  subtitle,
  actionLabel = "Open",
  onClick,
  icon,
}: {
  glassMode: GlassMode;
  title: string;
  subtitle?: string;
  actionLabel?: string;
  onClick: () => void;
  icon?: ReactNode;
}) {
  return (
    <div className="ps-row">
      {icon && <span className="ps-row-icon">{icon}</span>}
      <div className="ps-row-text">
        <strong>{title}</strong>
        {subtitle && <small>{subtitle}</small>}
      </div>
      {glassMode === "liquid_glass" ? (
        <GlassButton size="sm" onClick={onClick} className="!text-[12px]">
          {actionLabel} →
        </GlassButton>
      ) : (
        <button type="button" className="ps-fallback-btn" onClick={onClick}>
          {actionLabel} →
        </button>
      )}
    </div>
  );
}

export function ProfileSettingsView({
  spatialEnabled,
  onToggleSpatial,
  canvasEnabled,
  onToggleCanvas,
  glassMode,
  onGlassModeChange,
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
  const [activeSubPage, setActiveSubPage] = useState<
    null | "playback" | "audio_quality" | "native_lossless" | "downloads" | "appearance"
  >(null);
  const [livePolicyText, setLivePolicyText] = useState<string | null>(null);
  const [liveNerdText, setLiveNerdText] = useState<string | null>(null);
  const [translationLanguages, setTranslationLanguages] = useState<
    Array<{ code: string; fallbackName: string }>
  >([]);

  useEffect(() => {
    if (activeSubPage !== "appearance" || translationLanguages.length > 0) return;
    void invoke<Array<{ code: string; fallbackName: string }>>("get_translation_languages")
      .then((langs) => {
        if (Array.isArray(langs) && langs.length > 0) setTranslationLanguages(langs);
      })
      .catch(() => {});
  }, [activeSubPage, translationLanguages.length]);

  useEffect(() => {
    if (activeSubPage !== "audio_quality" && activeSubPage !== "playback") return;
    const refresh = () => {
      void invoke<{
        activeEndpointName: string;
        outputMode: string;
        hardwareBitPerfect: boolean;
        dspFormat: string;
      }>("get_audio_output_policy_status")
        .then((p) => {
          const modeLabel = p.outputMode === "wasapi_exclusive" ? "WASAPI Exclusive" : "Shared";
          setLivePolicyText(`${modeLabel} · ${p.activeEndpointName} · ${p.dspFormat}`);
        })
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
    refresh();
    const timer = window.setInterval(refresh, 2000);
    return () => window.clearInterval(timer);
  }, [activeSubPage]);
  const [openModal, setOpenModal] = useState<
    | null
    | "lyrics_sources"
    | "translation_language"
    | "spotify_canvas"
    | "monochrome_verify"
    | "diagnostics"
    | "update"
    | "about"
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
    formattedReport: string;
  };
  type UpdateCheckSnapshot = {
    currentVersion: string;
    latestVersion: string;
    releaseName: string;
    releaseNotes: string;
    releaseUrl: string;
    publishedAt: string;
    updateAvailable: boolean;
  };
  const [diagnosticsReport, setDiagnosticsReport] = useState<DiagnosticsSnapshot | null>(null);
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);
  const [updateResult, setUpdateResult] = useState<UpdateCheckSnapshot | null>(null);
  const [updateLoading, setUpdateLoading] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [monochromeChallengeError, setMonochromeChallengeError] = useState<string | null>(null);
  const [monochromeChallengeInteractive, setMonochromeChallengeInteractive] = useState(false);
  const [monochromeRetryKey, setMonochromeRetryKey] = useState(0);
  const [translationQuery, setTranslationQuery] = useState("");
  const [statusNote, setStatusNote] = useState<string | null>(null);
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
  const [authStatus, setAuthStatus] = useState<BridgeStatusLite | null>(null);
  const [authBusy, setAuthBusy] = useState<
    null | "youtube" | "youtube_refresh" | "youtube_signout" | "monochrome" | "spotify"
  >(null);
  const [spDcInput, setSpDcInput] = useState("");
  const importInputRef = useRef<HTMLInputElement | null>(null);

  const showToast = (msg: string) => {
    setStatusNote(msg);
    window.setTimeout(() => setStatusNote((prev) => (prev === msg ? null : prev)), 3000);
  };

  const refreshAuthStatus = () => {
    void invoke<BridgeStatusLite>("get_auth_bridge_status")
      .then(setAuthStatus)
      .catch(() => {});
  };

  useEffect(() => {
    refreshAuthStatus();
  }, [activeSubPage]);

  const runDiagnosticsCheck = () => {
    setDiagnosticsLoading(true);
    setDiagnosticsError(null);
    void invoke<DiagnosticsSnapshot>("get_diagnostics_report")
      .then(setDiagnosticsReport)
      .catch((err) => setDiagnosticsError(String(err)))
      .finally(() => setDiagnosticsLoading(false));
  };

  const runUpdateCheck = () => {
    setUpdateLoading(true);
    setUpdateError(null);
    void invoke<UpdateCheckSnapshot>("check_github_update")
      .then(setUpdateResult)
      .catch((err) => setUpdateError(String(err)))
      .finally(() => setUpdateLoading(false));
  };

  useEffect(() => {
    if (openModal === "diagnostics") runDiagnosticsCheck();
    if (openModal === "update") runUpdateCheck();
  }, [openModal]);

  // Listen for https://monochrome.st/challenge postMessage events inside the embedded iframe
  // (mirrors Android ProfileScreen.kt:1855-1866).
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
  };

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
      window.dispatchEvent(new Event(OBSIDIAN_SETTINGS_EVENT));
    } catch {
      // ignore storage quota errors
    }
  }, [settings]);

  const update = <K extends keyof ObsidianSettings>(key: K, value: ObsidianSettings[K]) => {
    setSettings((prev) => {
      const next = { ...prev, [key]: value };
      if (
        key === "automixEnabled" ||
        key === "dynamicAnalysis" ||
        key === "skipSilence" ||
        key === "bitPerfect"
      ) {
        void invoke("set_playback_settings", {
          settings: {
            automixEnabled: next.automixEnabled,
            dynamicAnalysis: next.dynamicAnalysis,
            skipSilence: next.skipSilence,
            bitPerfect: next.bitPerfect,
          },
        });
      }
      return next;
    });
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

  const moveLyricsSource = (src: string, delta: -1 | 1) => {
    setSettings((prev) => {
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

  return (
    <div className={`profile-view${glassMode === "liquid_glass" ? " ps-webgl-backdrop" : ""}`}>
      {glassMode === "liquid_glass" && (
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
              <button
                type="button"
                className="subpage-back-btn"
                onClick={() => setActiveSubPage(null)}
              >
                ← Back
              </button>
            ) : (
              <div className="eyebrow">OBSIDIAN DESKTOP · V0.1.0</div>
            )}
            <h1>{activeSubPage ? subPageTitles[activeSubPage] : "Profile & Settings"}</h1>
          </div>
          {statusNote && <span className="ps-status-toast">{statusNote}</span>}
        </div>

        {activeSubPage === null && (
          <>
            {/* ACCOUNT (matches reference ProfileScreen.kt YouTube sign-in UX) */}
            <section className="ps-section">
              <div className="ps-section-title">ACCOUNT</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  icon={
                    authStatus?.youtubeLoggedIn && authStatus.youtubeAccountAvatarUrl ? (
                      <img
                        src={authStatus.youtubeAccountAvatarUrl}
                        alt={authStatus.youtubeAccountName || "YouTube profile"}
                        referrerPolicy="no-referrer"
                        style={{
                          width: 36,
                          height: 36,
                          borderRadius: "50%",
                          objectFit: "cover",
                          display: "block",
                          border: "1px solid rgba(255,255,255,0.14)",
                        }}
                      />
                    ) : authStatus?.youtubeLoggedIn && authStatus.youtubeAccountName ? (
                      <span
                        aria-hidden="true"
                        style={{
                          width: 36,
                          height: 36,
                          borderRadius: "50%",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                          background: "rgba(255,255,255,0.12)",
                          color: "#fff",
                          fontWeight: 600,
                          fontSize: 14,
                        }}
                      >
                        {authStatus.youtubeAccountName.trim()[0]?.toUpperCase() || "Y"}
                      </span>
                    ) : undefined
                  }
                  title={
                    authStatus?.youtubeLoggedIn && authStatus.youtubeAccountName
                      ? authStatus.youtubeAccountName
                      : "YouTube Music"
                  }
                  subtitle={
                    authStatus?.youtubeNeedsRelogin
                      ? "Session expired · Sign in again to restore library & feed"
                      : authStatus?.youtubeLoggedIn
                        ? authStatus.youtubeAccountEmail || "Signed in · Personalized feed & playlists active"
                        : "Sign in with Google to load your YouTube Music library"
                  }
                  actionLabel={
                    authBusy === "youtube"
                      ? "Signing in…"
                      : authStatus?.youtubeNeedsRelogin || authStatus?.youtubeLoggedIn
                        ? "Re-sign in"
                        : "Sign in"
                  }
                  onClick={() => {
                    if (authBusy !== null) return;
                    setAuthBusy("youtube");
                    void invoke("login_youtube_music")
                      .then(() => {
                        refreshAuthStatus();
                        showToast("Signed in to YouTube Music");
                      })
                      .catch((err) => showToast(String(err)))
                      .finally(() => setAuthBusy(null));
                  }}
                />
                {(authStatus?.youtubeLoggedIn || authStatus?.youtubeNeedsRelogin) && (
                  <>
                    <ActionRow
                      glassMode={glassMode}
                      title="Refresh Account"
                      subtitle="Re-check YouTube Music session and sync profile details"
                      actionLabel={authBusy === "youtube_refresh" ? "Refreshing…" : "Refresh"}
                      onClick={() => {
                        if (authBusy !== null) return;
                        setAuthBusy("youtube_refresh");
                        void invoke<BridgeStatusLite>("refresh_youtube_account")
                          .then((next) => {
                            setAuthStatus(next);
                            showToast(
                              next.youtubeNeedsRelogin
                                ? "YouTube session expired — please sign in again"
                                : "YouTube Music profile refreshed"
                            );
                          })
                          .catch((err) => showToast(String(err)))
                          .finally(() => setAuthBusy(null));
                      }}
                    />
                    <ActionRow
                      glassMode={glassMode}
                      title="Sign out of YouTube Music"
                      subtitle="Clear saved YouTube cookie and profile from this device"
                      actionLabel={authBusy === "youtube_signout" ? "Signing out…" : "Sign out"}
                      onClick={() => {
                        if (authBusy !== null) return;
                        setAuthBusy("youtube_signout");
                        void invoke<BridgeStatusLite>("sign_out_youtube_music")
                          .then((next) => {
                            setAuthStatus(next);
                            showToast("Signed out of YouTube Music");
                          })
                          .catch((err) => showToast(String(err)))
                          .finally(() => setAuthBusy(null));
                      }}
                    />
                  </>
                )}
              </SectionSurface>
            </section>

            {/* SETTINGS CATEGORY PAGES (1:1 ProfileScreen.kt order) */}
            <section className="ps-section">
              <SectionSurface glassMode={glassMode}>
                {(
                  [
                    { key: "playback", label: "Playback" },
                    { key: "audio_quality", label: "Audio Quality" },
                    { key: "native_lossless", label: "Native Lossless" },
                    { key: "downloads", label: "Downloads" },
                    { key: "appearance", label: "Appearance" },
                  ] as const
                ).map((cat) => (
                  <button
                    key={cat.key}
                    type="button"
                    className="ps-row ps-row-btn"
                    onClick={() => setActiveSubPage(cat.key)}
                  >
                    <div className="ps-row-text">
                      <strong>{cat.label}</strong>
                    </div>
                    <span className="ps-row-action">›</span>
                  </button>
                ))}
              </SectionSurface>
            </section>

            {/* YOUR DATA */}
            <section className="ps-section">
              <div className="ps-section-title">YOUR DATA</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Export Data (JSON)"
                  subtitle="Backup listening history and feed to a JSON file"
                  actionLabel="Export"
                  onClick={() => {
                    onExportBackup();
                    setStatusNote("Backup JSON exported");
                    setTimeout(() => setStatusNote(null), 2500);
                  }}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Import Data (JSON)"
                  subtitle="Restore history and feed from a JSON backup file"
                  actionLabel="Import"
                  onClick={() => importInputRef.current?.click()}
                />
                <input
                  ref={importInputRef}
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
              </SectionSurface>
            </section>

            {/* MORE */}
            <section className="ps-section">
              <div className="ps-section-title">MORE</div>
              <SectionSurface glassMode={glassMode}>
                <ActionRow
                  glassMode={glassMode}
                  title="Diagnostics & System Report"
                  subtitle="Inspect audio engine, providers, cache, and copy a debug report"
                  actionLabel="Inspect"
                  onClick={() => setOpenModal("diagnostics")}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Check Update"
                  subtitle="Check GitHub releases for the latest version"
                  actionLabel="Check"
                  onClick={() => setOpenModal("update")}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="About Us"
                  subtitle="V0.1.0 • App details, licenses, and contributors"
                  actionLabel="View"
                  onClick={() => setOpenModal("about")}
                />
              </SectionSurface>
            </section>
          </>
        )}

        {/* 1. PLAYBACK SUB-PAGE */}
        {activeSubPage === "playback" && (
        <section className="ps-section">
          <SectionSurface glassMode={glassMode}>
            <ToggleRow
              glassMode={glassMode}
              title="AutoMix [Beta]"
              subtitle="Beat-matched phrase transitions and crossfading between tracks"
              checked={settings.automixEnabled}
              onChange={(v) => update("automixEnabled", v)}
            />
            {settings.automixEnabled && (
              <>
                <ToggleRow
                  glassMode={glassMode}
                  indent
                  title="Dynamic Analysis"
                  subtitle="Analyze BPM, key, energy curves, and vocal windows in background"
                  checked={settings.dynamicAnalysis}
                  onChange={(v) => update("dynamicAnalysis", v)}
                />
                {!settings.dynamicAnalysis && (
                  <>
                    <div className="ps-row indent ps-slider-row">
                      <div className="ps-row-text">
                        <strong>Fallback Transition Time</strong>
                        <small>{(crossfadeMs / 1000).toFixed(1)}s crossfade duration</small>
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
                            color="#ffffff"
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
                    <SelectRow
                      glassMode={glassMode}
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
              </>
            )}
            <SelectRow
              glassMode={glassMode}
              title="AutoMix Performance"
              subtitle="Trade CPU usage for beat/key analysis precision"
              value={settings.automixPerformance}
              options={[
                { value: "balanced", label: "Balanced" },
                { value: "high_accuracy", label: "High Accuracy" },
                { value: "low_power", label: "Low Power" },
              ]}
              onChange={(v) => {
                update("automixPerformance", v);
                void invoke("set_automix_performance_mode", { mode: v }).catch(() => {});
              }}
            />
            <ToggleRow
              glassMode={glassMode}
              title="Skip Silence"
              subtitle="Automatically trim silent gaps at track edges"
              checked={settings.skipSilence}
              onChange={(v) => update("skipSilence", v)}
            />
            <ToggleRow
              glassMode={glassMode}
              title="Spatial Audio"
              subtitle="Mid-Side widening & binaural headphone crossfeed"
              checked={spatialEnabled}
              onChange={onToggleSpatial}
            />
            <SelectRow
              glassMode={glassMode}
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
              glassMode={glassMode}
              title="Audio Pipeline"
              subtitle={liveNerdText || audioSummary}
              actionLabel="Inspect"
              onClick={onOpenEqualizer}
              icon={<IconWaveform size={17} />}
            />
            <ActionRow
              glassMode={glassMode}
              title="Equalizer"
              subtitle="16-band parametric EQ, Jadoo DSP, loudness & AutoEQ profiles"
              actionLabel="Open"
              onClick={onOpenEqualizer}
            />
          </SectionSurface>
        </section>
        )}

        {/* 2. AUDIO QUALITY SUB-PAGE */}
        {activeSubPage === "audio_quality" && (
        <section className="ps-section">
          <SectionSurface glassMode={glassMode}>
            <ActionRow
              glassMode={glassMode}
              title="Sources"
              subtitle="Monochrome, JioSaavn, YouTube, self-hosted addon & playlist import"
              actionLabel="Manage"
              onClick={onOpenSources}
              icon={<IconLayers size={17} />}
            />
            <SelectRow
              glassMode={glassMode}
              title="Streaming Quality"
              subtitle="Preferred streaming quality on network"
              value={settings.wifiQuality}
              options={[
                { value: "low", label: "Low (96 kbps)" },
                { value: "normal", label: "Normal (160 kbps)" },
                { value: "high", label: "High (320 kbps)" },
                { value: "lossless", label: "Lossless (16-bit FLAC)" },
                { value: "hi_res", label: "Hi-Res Lossless (24-bit)" },
              ]}
              onChange={(v) => {
                update("wifiQuality", v);
                void invoke("set_audio_quality", { quality: v }).catch(() => {});
              }}
            />
            <ToggleRow
              glassMode={glassMode}
              title="Dolby Atmos"
              subtitle="Prefer spatial / Atmos streams when device supports it"
              checked={settings.dolbyAtmos}
              onChange={(v) => update("dolbyAtmos", v)}
            />
            <ToggleRow
              glassMode={glassMode}
              title="Bit-Perfect"
              subtitle={
                livePolicyText
                  ? `${livePolicyText}${settings.bitPerfect ? " · DSP Bypassed" : ""}`
                  : "Bypass OS mixer resampling via WASAPI Exclusive mode"
              }
              checked={settings.bitPerfect}
              onChange={(v) => update("bitPerfect", v)}
            />
          </SectionSurface>
        </section>
        )}

        {/* 2b. NATIVE LOSSLESS SUB-PAGE */}
        {activeSubPage === "native_lossless" && (
        <section className="ps-section">
          <SectionSurface glassMode={glassMode}>
            <SelectRow
              glassMode={glassMode}
              title="Focus Quality"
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
              glassMode={glassMode}
              title="Native Lossless Session"
              subtitle={
                authStatus?.monochromeSessionReady
                  ? "Verified · Lossless session active"
                  : "Unverified · Verify to unlock Native Lossless streams"
              }
              actionLabel={
                authBusy === "monochrome"
                  ? "Verifying…"
                  : authStatus?.monochromeSessionReady
                    ? "Re-verify"
                    : "Verify"
              }
              onClick={() => {
                if (authBusy !== null) return;
                setMonochromeChallengeError(null);
                setMonochromeRetryKey((k) => k + 1);
                setOpenModal("monochrome_verify");
              }}
            />
          </SectionSurface>
        </section>
        )}

        {/* 3. DOWNLOADS SUB-PAGE */}
        {activeSubPage === "downloads" && (
        <section className="ps-section">
          <SectionSurface glassMode={glassMode}>
            <SelectRow
              glassMode={glassMode}
              title="Download Quality"
              subtitle="Audio tier saved for offline playback"
              value={settings.downloadQuality}
              options={[
                { value: "high", label: "High (320 kbps)" },
                { value: "lossless", label: "Lossless (16-bit FLAC)" },
                { value: "hi_res", label: "Hi-Res Lossless (24-bit)" },
              ]}
              onChange={(v) => {
                update("downloadQuality", v);
                void invoke("set_download_quality", { quality: v }).catch(() => {});
              }}
            />
            <div className="ps-row">
              <div className="ps-row-text">
                <strong>Download Location</strong>
                <small>{settings.downloadLocation}</small>
              </div>
              <ObsidianGlassInput
                className="w-72"
                size="sm"
                aria-label="Download Location"
                value={settings.downloadLocation}
                onValueChange={(val) => update("downloadLocation", val)}
              />
            </div>
          </SectionSurface>
        </section>
        )}

        {/* 4. APPEARANCE SUB-PAGE */}
        {activeSubPage === "appearance" && (
        <section className="ps-section">
          <SectionSurface glassMode={glassMode} hero>
            <div className="ps-row ps-material-row">
              <div className="ps-row-text">
                <div className="ps-row-title-line">
                  <strong>Surface Material (Fluid UI)</strong>
                  <span className="ps-badge active">WebGL2 Live</span>
                </div>
                <small>Real bilalgursen/liquid-glass WebGL2 refraction shaders vs lightweight CSS or Pure OLED</small>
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
          </SectionSurface>

          <SectionSurface glassMode={glassMode}>
            <ToggleRow
              glassMode={glassMode}
              title="Animated cover art"
              subtitle="Looping Spotify Canvas video artwork in player & dock"
              checked={canvasEnabled}
              onChange={onToggleCanvas}
            />
            {canvasEnabled && (
              <>
                <ToggleRow
                  glassMode={glassMode}
                  indent
                  title="Canvas in Lyrics"
                  subtitle="Render looping Canvas backdrop behind synced lyrics"
                  checked={settings.canvasInLyrics}
                  onChange={(v) => update("canvasInLyrics", v)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Set up Spotify Canvas"
                  subtitle={
                    authStatus?.spotifyTokenReady
                      ? "Connected · Canvas video loops active"
                      : authStatus?.spotifySpDcSet
                        ? "sp_dc saved · Token ready to refresh"
                        : "Add your sp_dc cookie to enable Canvas video loops"
                  }
                  actionLabel={authStatus?.spotifyTokenReady ? "Update" : "Set up"}
                  onClick={() => {
                    setSpDcInput("");
                    setOpenModal("spotify_canvas");
                  }}
                />
                <ToggleRow
                  glassMode={glassMode}
                  indent
                  title="Prioritize Video Canvas"
                  subtitle="Prefer video loops over static animated artwork"
                  checked={settings.prioritizeVideoCanvas}
                  onChange={(v) => update("prioritizeVideoCanvas", v)}
                />
              </>
            )}
            <ToggleRow
              glassMode={glassMode}
              title="Reduced effects"
              subtitle="Tone down blur passes and ambient glow for low-power GPUs"
              checked={settings.reducedEffects}
              onChange={(v) => update("reducedEffects", v)}
            />
            <ToggleRow
              glassMode={glassMode}
              title="Synced lyrics"
              subtitle="Enable line- and word-synced lyrics scrolling"
              checked={settings.syncedLyrics}
              onChange={(v) => update("syncedLyrics", v)}
            />
            {settings.syncedLyrics && (
              <>
                <ToggleRow
                  glassMode={glassMode}
                  indent
                  title="Prioritize word-by-word sync"
                  subtitle="Wait for syllable-synced lyrics before falling back to line-synced"
                  checked={settings.prioritizeSyllableSync}
                  onChange={(v) => update("prioritizeSyllableSync", v)}
                />
                <ToggleRow
                  glassMode={glassMode}
                  indent
                  title="Blur unfocused lyrics"
                  subtitle="Apply progressive depth blur to inactive lyric lines"
                  checked={settings.blurUnfocusedLyrics}
                  onChange={(v) => update("blurUnfocusedLyrics", v)}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Lyrics sources"
                  subtitle={settings.lyricsSources.join(", ")}
                  actionLabel="Choose"
                  onClick={() => setOpenModal("lyrics_sources")}
                />
                <ActionRow
                  glassMode={glassMode}
                  title="Translation language"
                  subtitle={(() => {
                    const current = settings.translationLanguage;
                    if (!current || current === "Off") return "App language";
                    const lower = current.toLowerCase();
                    const match = translationLanguages.find(
                      (l) =>
                        l.code.toLowerCase() === lower ||
                        l.fallbackName.toLowerCase() === lower,
                    );
                    return match ? match.fallbackName : current;
                  })()}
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
              checked={settings.liveBackground}
              onChange={(v) => update("liveBackground", v)}
            />
            <SelectRow
              glassMode={glassMode}
              title="Edge Aura"
              subtitle="Beat-reactive rising edge wisps while playing"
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
      </div>

      {/* Real WebGL2 GlassDialog */}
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
                    : openModal === "diagnostics"
                      ? "System Diagnostics"
                      : openModal === "update"
                        ? "Check Update"
                        : "About Obsidian Desktop"}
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
                    : openModal === "diagnostics"
                      ? "Live engine, provider, auth, and storage snapshot."
                      : openModal === "update"
                        ? "Obsidian Music Desktop v0.1.0 (Tauri v2 + Rust Float32 engine)."
                        : "Native Rust & Tauri v2 desktop port of Obsidian-Music."}
          </GlassDialogDescription>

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
                <GlassButton
                  variant="ghost"
                  disabled={authBusy === "monochrome"}
                  onClick={() => setMonochromeRetryKey((k) => k + 1)}
                >
                  Retry
                </GlassButton>
                <GlassButton
                  variant="solid"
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
                </GlassButton>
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
                <GlassButton
                  variant="solid"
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
                </GlassButton>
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
                  <pre className="obs-diag-pre">{diagnosticsReport.formattedReport}</pre>
                  <div className="flex items-center gap-2">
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
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => {
                        const blob = new Blob([diagnosticsReport.formattedReport], { type: "text/plain" });
                        const url = URL.createObjectURL(blob);
                        const a = document.createElement("a");
                        a.href = url;
                        a.download = `obsidian-diagnostics-${new Date().toISOString().slice(0, 10)}.txt`;
                        a.click();
                        URL.revokeObjectURL(url);
                      }}
                    >
                      Save .txt
                    </ObsidianGlassButton>
                    <ObsidianGlassButton size="sm" onClick={runDiagnosticsCheck}>
                      Refresh
                    </ObsidianGlassButton>
                  </div>
                </>
              )}
            </div>
          )}

          {openModal === "update" && (
            <div className="mt-3 flex flex-col gap-3">
              {updateLoading && (
                <p className="text-sm text-neutral-300">Checking GitHub releases…</p>
              )}
              {updateError && (
                <p className="text-sm text-red-400">{updateError}</p>
              )}
              {updateResult && (
                <div className="obs-update-card">
                  <div className="obs-update-row">
                    <span>Desktop Version</span>
                    <strong>v{updateResult.currentVersion}</strong>
                  </div>
                  <div className="obs-update-row">
                    <span>Latest Upstream Release</span>
                    <strong>v{updateResult.latestVersion} ({updateResult.releaseName})</strong>
                  </div>
                  {updateResult.publishedAt && (
                    <div className="obs-update-row">
                      <span>Published</span>
                      <strong>{updateResult.publishedAt.slice(0, 10)}</strong>
                    </div>
                  )}
                  {updateResult.releaseNotes && (
                    <pre className="obs-diag-pre">{updateResult.releaseNotes}</pre>
                  )}
                  <div className="flex items-center gap-2">
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => window.open(updateResult.releaseUrl, "_blank", "noopener,noreferrer")}
                    >
                      View Release on GitHub ↗
                    </ObsidianGlassButton>
                    <ObsidianGlassButton size="sm" onClick={runUpdateCheck}>
                      Re-check
                    </ObsidianGlassButton>
                  </div>
                </div>
              )}
            </div>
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
