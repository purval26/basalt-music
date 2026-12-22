import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassDialog,
  ObsidianGlassDialogClose,
  ObsidianGlassDialogContent,
  ObsidianGlassDialogDescription,
  ObsidianGlassDialogFooter,
  ObsidianGlassDialogTitle,
  ObsidianGlassDialogTrigger,
} from "@/components/liquid-glass/ObsidianGlass";

export type ClaimedStreamFormat = {
  codec: string | null;
  kbps: number | null;
  sampleRateHz: number | null;
  channels: number | null;
  bitDepth: number | null;
  isLossless: boolean;
  isDolbyAtmos: boolean;
};

export type NerdStatsSnapshot = {
  mediaId?: string | null;
  sourceName: string | null;
  mimeType: string | null;
  container: string | null;
  codec: string | null;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  channels: number | null;
  bitDepth: number | null;
  pcmDataRateKbps: number | null;
  decoderName: string | null;
  qualityBadge: string;
  isLossless: boolean;
  isHiRes: boolean;
  isDolbyAtmos: boolean;
  racingLossless?: boolean;
  claimed?: ClaimedStreamFormat | null;
  playbackLabel: string;
};

type AudioOutputPolicyStatus = {
  activeEndpointName: string;
  routeKind: "speaker" | "wired" | "usb" | "bluetooth" | "hdmi" | "other";
  outputMode: string;
  allowFloatOutput: boolean;
  recommendedEncoding: string;
  outputExact: boolean;
  outputExactDetail: string;
  hardwareBitPerfect: boolean;
  hardwareBitPerfectDetail: string;
  dolbyAtmosDecoderAvailable: boolean;
  bluetoothCodecHint: string | null;
  dspFormat: string;
};

type JadooDspSettings = {
  surroundMode: string;
  loudnessContourEnabled: boolean;
  analogBassEnabled: boolean;
  dbfbMode: string;
  hdrMode: string;
  sbcEnabled: boolean;
  mbcEnabled: boolean;
};

type StreamInfoPopoverProps = {
  qualityLabel: string;
  providerBadge: string | null;
  trackKey: string | null | undefined;
  isLocalTrack: boolean;
  isBuffering: boolean;
};

function formatSampleRate(hz: number | null | undefined): string {
  if (!hz || hz <= 0) return "44.1 kHz";
  const khz = hz / 1000;
  return Number.isInteger(khz) ? `${khz} kHz` : `${khz.toFixed(1)} kHz`;
}

function formatChannels(ch: number | null | undefined): string {
  switch (ch) {
    case 1:
      return "Mono (1.0 ch)";
    case 2:
      return "Stereo (2.0 ch)";
    case 6:
      return "5.1 Surround (6.0 ch)";
    default:
      return ch && ch > 0 ? `${ch} Channels` : "Stereo (2.0 ch)";
  }
}

function formatCodec(stats: NerdStatsSnapshot | null, isLossless: boolean): string {
  if (stats?.codec && stats.codec.trim()) return stats.codec.toUpperCase();
  if (stats?.claimed?.codec && stats.claimed.codec.trim()) {
    return stats.claimed.codec.toUpperCase();
  }
  const mime = stats?.mimeType?.toLowerCase() ?? "";
  if (mime.includes("flac")) return "FLAC";
  if (mime.includes("alac")) return "ALAC";
  if (mime.includes("opus")) return "OPUS";
  if (mime.includes("mp4a") || mime.includes("aac")) return "AAC";
  if (mime.includes("eac3") || mime.includes("ec-3")) return "E-AC-3 JOC";
  if (mime.includes("mpeg") || mime.includes("mp3")) return "MP3";
  if (mime.includes("wav") || mime.includes("pcm")) return "PCM";
  return isLossless ? "FLAC" : "OPUS";
}

function formatOutputRoute(policy: AudioOutputPolicyStatus | null): string {
  if (!policy || !policy.activeEndpointName) return "Default Audio Output";
  const name = policy.activeEndpointName;
  switch (policy.routeKind) {
    case "bluetooth": {
      const codec = policy.bluetoothCodecHint ? ` · ${policy.bluetoothCodecHint}` : "";
      return `Bluetooth (${name}${codec})`;
    }
    case "usb":
      return `USB DAC (${name})`;
    case "wired":
      return `Wired (${name})`;
    case "hdmi":
      return `HDMI (${name})`;
    case "speaker":
      return name || "Internal Stereo Speakers";
    default:
      return name;
  }
}

/**
 * Exact port of reference-android `NerdStats.kt` + `PlaybackQualityLabel.kt`
 * tier classification, racingLossless upgrading suffix, and badge priority.
 */
function resolvePlaybackQuality(
  stats: NerdStatsSnapshot | null,
  providerBadge: string | null,
  fallbackLabel: string,
) {
  const mime = stats?.mimeType?.toLowerCase() ?? "";
  const codec = stats?.codec?.toLowerCase() ?? "";
  const badgeStr = providerBadge ?? "";
  const badgeKbpsMatch = badgeStr.match(/(\d+)\s*kbps/i);
  const parsedBadgeKbps = badgeKbpsMatch ? Number(badgeKbpsMatch[1]) : 0;
  const isRacing = Boolean(stats?.racingLossless);

  const isDolbyAtmos =
    Boolean(stats?.isDolbyAtmos) ||
    Boolean(stats?.claimed?.isDolbyAtmos) ||
    mime.includes("eac3-joc") ||
    mime.includes("eac3") ||
    mime.includes("ac4") ||
    mime.includes("true-hd") ||
    codec.includes("ec-3") ||
    codec.includes("eac3") ||
    /atmos/i.test(badgeStr);

  const isLossless =
    !isDolbyAtmos &&
    (Boolean(stats?.isLossless) ||
      Boolean(stats?.claimed?.isLossless) ||
      mime.includes("flac") ||
      mime.includes("alac") ||
      mime.includes("wav") ||
      mime.includes("pcm") ||
      codec.includes("flac") ||
      codec.includes("alac") ||
      codec.includes("pcm") ||
      /lossless|hi-res|flac/i.test(badgeStr));

  const resolvedBitDepth = stats?.bitDepth ?? stats?.claimed?.bitDepth ?? null;
  const sampleRateHz =
    stats?.sampleRateHz ?? stats?.claimed?.sampleRateHz ?? (isLossless ? 44_100 : 48_000);

  const isHiRes =
    Boolean(stats?.isHiRes) ||
    (isLossless && ((resolvedBitDepth ?? 0) > 16 || sampleRateHz > 48_000));

  const bitrateKbps =
    stats?.bitrateKbps && stats.bitrateKbps > 0
      ? stats.bitrateKbps
      : stats?.claimed?.kbps && stats.claimed.kbps > 0
      ? stats.claimed.kbps
      : parsedBadgeKbps;

  const isHiQuality = !isLossless && !isDolbyAtmos && bitrateKbps >= 256;
  const isMediumQuality =
    !isLossless && !isDolbyAtmos && bitrateKbps >= 96 && bitrateKbps <= 255;

  // Exact priority order from PlaybackQualityLabel.kt:84-156
  let label: string;
  if (isDolbyAtmos) {
    label = "Dolby Atmos";
  } else if (isHiRes) {
    label = "Hi-Res Lossless";
  } else if (isLossless) {
    label = isRacing ? "Lossless • Upgrading" : "Lossless";
  } else if (isRacing) {
    label = isHiQuality ? "High Quality • Upgrading" : "Upgrading Quality";
  } else if (isHiQuality) {
    label = "High Quality";
  } else if (isMediumQuality) {
    label = "Standard";
  } else if (stats?.qualityBadge && stats.qualityBadge !== "Idle") {
    label = stats.qualityBadge === "Medium Quality" ? "Standard" : stats.qualityBadge;
  } else if (/high/i.test(badgeStr)) {
    label = "High Quality";
  } else if (/medium/i.test(badgeStr)) {
    label = "Medium Quality";
  } else if (/low|data\s*saver/i.test(badgeStr)) {
    label = "Data Saver";
  } else {
    label = fallbackLabel || "Standard";
  }

  const tierTitle = isHiRes
    ? "HI-RES LOSSLESS"
    : isLossless
    ? "LOSSLESS AUDIO"
    : isDolbyAtmos
    ? "DOLBY ATMOS"
    : isHiQuality
    ? "HIGH QUALITY"
    : "STANDARD QUALITY";

  const hasSweepGlow = isDolbyAtmos || isHiRes || isLossless;

  return {
    isDolbyAtmos,
    isLossless,
    isHiRes,
    isHiQuality,
    isRacing,
    resolvedBitDepth,
    sampleRateHz,
    bitrateKbps,
    label,
    tierTitle,
    hasSweepGlow,
  };
}

/**
 * Exact vector path from reference-android `res/drawable/ic_lossless.xml` (scaled +25%).
 */
function LosslessIcon({ className = "" }: { className?: string }) {
  return (
    <svg
      className={className}
      width="20"
      height="12"
      viewBox="0 0 15 9"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M8.184,0.35C9.944,0.35 10.703,3.296 11.338,5.238C11.673,3.842 11.497,3.542 11.857,3.542C11.99,3.542 12.126,3.633 12.126,3.798C12.126,3.809 12.123,3.839 12.117,3.883L12.091,4.058C12.02,4.522 11.845,5.494 11.654,6.144C13.198,10.191 14.345,4.861 14.474,3.772C14.493,3.615 14.612,3.542 14.731,3.542C14.891,3.542 15.022,3.662 14.997,3.843C14.72,5.605 14.295,8.35 12.547,8.35C11.582,8.35 11.04,7.595 10.611,6.73C9.54,4.626 9.047,1.093 7.997,1.093C7.66,1.093 7.411,1.444 7.394,1.444C7.362,1.444 7.337,1.301 7.023,0.909C7.322,0.567 7.734,0.35 8.184,0.35ZM2.458,0.354C5.211,0.354 5.456,7.618 7.014,7.618C7.197,7.618 7.394,7.507 7.61,7.256C7.729,7.458 7.851,7.638 7.978,7.796C7.667,8.151 7.28,8.35 6.795,8.35C5.054,8.349 4.306,5.434 3.663,3.466C3.511,4.097 3.432,4.669 3.402,4.925C3.382,5.088 3.263,5.163 3.143,5.163C3.009,5.163 2.874,5.071 2.874,4.908L2.874,4.908L2.877,4.87C2.966,4.223 3.146,3.243 3.347,2.56C3.079,1.858 2.745,1.091 2.252,1.091C1.257,1.091 0.687,3.591 0.527,4.925C0.508,5.088 0.388,5.163 0.268,5.163C0.135,5.163 0,5.071 0,4.908C0,4.896 0.001,4.883 0.002,4.87C0.283,2.836 0.808,0.354 2.458,0.354ZM5.315,0.35C5.809,0.35 6.339,0.608 6.797,1.211C6.822,1.241 7.078,1.639 7.159,1.777C8.277,3.802 8.818,7.627 9.881,7.627C10.065,7.627 10.264,7.513 10.484,7.256C10.604,7.458 10.726,7.638 10.852,7.796C10.542,8.15 10.155,8.35 9.67,8.35C6.933,8.349 6.636,1.09 5.128,1.09C4.788,1.09 4.536,1.444 4.519,1.444C4.487,1.444 4.462,1.301 4.148,0.909C4.455,0.558 4.87,0.35 5.315,0.35Z" />
    </svg>
  );
}

/**
 * Exact vector path from reference-android `res/drawable/ic_dolby.xml` (scaled +25%).
 */
function DolbyAtmosIcon({ className = "" }: { className?: string }) {
  return (
    <svg
      className={className}
      width="18.5"
      height="12.5"
      viewBox="0 0 18.338 12.388"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M0,0h2.736c2.839,0 5.214,2.767 5.214,6.194s-2.374,6.194 -5.214,6.194H0V0z M15.602,0h2.736v12.388h-2.736c-2.839,0 -5.214,-2.767 -5.214,-6.194s2.375,-6.194 5.214,-6.194z" />
    </svg>
  );
}

/**
 * Matches Material `Icons.Rounded.GraphicEq` used for High Quality in `PlaybackQualityLabel.kt` (scaled +25%).
 */
function GraphicEqIcon({ className = "" }: { className?: string }) {
  return (
    <svg
      className={className}
      width="15"
      height="15"
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <rect x="7" y="10" width="2" height="4" rx="1" />
      <rect x="11" y="6" width="2" height="12" rx="1" />
      <rect x="3" y="12" width="2" height="2" rx="1" />
      <rect x="15" y="9" width="2" height="6" rx="1" />
      <rect x="19" y="11" width="2" height="2" rx="1" />
    </svg>
  );
}

function QualityBadgeIcon({
  isDolbyAtmos,
  isLossless,
  isHiRes,
  isHiQuality,
}: {
  isDolbyAtmos: boolean;
  isLossless: boolean;
  isHiRes: boolean;
  isHiQuality: boolean;
}) {
  if (isDolbyAtmos) {
    return (
      <span className="np-quality-icon np-quality-icon-dolby" aria-hidden="true">
        <DolbyAtmosIcon className="np-quality-icon-blur" />
        <DolbyAtmosIcon className="np-quality-icon-core" />
      </span>
    );
  }
  if (isHiRes || isLossless) {
    return (
      <span className="np-quality-icon np-quality-icon-lossless" aria-hidden="true">
        <LosslessIcon className="np-quality-icon-blur" />
        <LosslessIcon className="np-quality-icon-core" />
      </span>
    );
  }
  if (isHiQuality) {
    return (
      <span className="np-quality-icon np-quality-icon-eq" aria-hidden="true">
        <GraphicEqIcon className="np-quality-icon-core" />
      </span>
    );
  }
  return null;
}

function PipelineRow({
  label,
  value,
  highlight = false,
}: {
  label: string;
  value: string;
  highlight?: boolean;
}) {
  return (
    <div className="np-pipeline-row">
      <span className="np-pipeline-label">{label}</span>
      <span className={`np-pipeline-value${highlight ? " is-highlight" : ""}`}>{value}</span>
    </div>
  );
}

export function StreamInfoPopover({
  qualityLabel,
  providerBadge,
  trackKey,
  isLocalTrack,
  isBuffering,
}: StreamInfoPopoverProps) {
  const [open, setOpen] = useState(false);
  const [stats, setStats] = useState<NerdStatsSnapshot | null>(null);
  const [outputPolicy, setOutputPolicy] = useState<AudioOutputPolicyStatus | null>(null);
  const [dsp, setDsp] = useState<JadooDspSettings | null>(null);

  useEffect(() => {
    let active = true;
    const loadStats = () => {
      void invoke<NerdStatsSnapshot>("get_nerd_stats")
        .then((next) => {
          if (active) setStats(next);
        })
        .catch(() => {});
    };
    const loadPipelineDetails = () => {
      if (!open) return;
      void invoke<AudioOutputPolicyStatus>("get_audio_output_policy_status")
        .then((next) => {
          if (active) setOutputPolicy(next);
        })
        .catch(() => {});
      void invoke<JadooDspSettings>("get_jadoo_dsp_settings")
        .then((next) => {
          if (active) setDsp(next);
        })
        .catch(() => {});
    };
    loadStats();
    loadPipelineDetails();
    const retryTimer = window.setTimeout(loadStats, 600);
    const intervalMs = open ? 1500 : 4000;
    const poll = window.setInterval(() => {
      loadStats();
      loadPipelineDetails();
    }, intervalMs);
    return () => {
      active = false;
      window.clearTimeout(retryTimer);
      window.clearInterval(poll);
    };
  }, [open, trackKey, providerBadge]);

  const quality = resolvePlaybackQuality(stats, providerBadge, qualityLabel);

  const rawSource =
    stats?.sourceName || (isLocalTrack ? "Local File" : providerBadge || "YouTube Music");
  const sourceName = isLocalTrack
    ? "Downloaded Local File"
    : quality.isRacing
    ? `${rawSource} (Upgrading...)`
    : isBuffering
    ? `${rawSource} (Buffering…)`
    : rawSource;

  const codec = formatCodec(stats, quality.isLossless);
  const bitDepth = quality.isDolbyAtmos
    ? "Object-Based Spatial Audio"
    : quality.isHiRes
    ? `${quality.resolvedBitDepth ?? 24}-bit (Studio Master)`
    : quality.isLossless
    ? `${quality.resolvedBitDepth ?? 16}-bit (CD Quality)`
    : "Lossy (Compressed Stream)";
  const sampleRate = formatSampleRate(quality.sampleRateHz);
  const channelCount = stats?.channels ?? stats?.claimed?.channels ?? 2;
  const measuredKbps = quality.bitrateKbps > 0 ? quality.bitrateKbps : null;
  const bitrate = quality.isHiRes
    ? measuredKbps
      ? `${measuredKbps} kbps (VBR FLAC)`
      : `~${Math.round(
          ((quality.sampleRateHz * (quality.resolvedBitDepth ?? 24) * channelCount) / 1000) / 2,
        )} kbps (VBR Studio FLAC)`
    : quality.isLossless
    ? measuredKbps
      ? `${measuredKbps} kbps (Lossless)`
      : "~920 kbps (VBR Lossless)"
    : measuredKbps
    ? `${measuredKbps} kbps`
    : "160 kbps (VBR)";

  const decoderLabel =
    stats?.decoderName && stats.decoderName.trim()
      ? stats.decoderName
      : quality.isLossless
      ? "Symphonia FLAC Decoder"
      : "Symphonia Audio Decoder";

  const hasDspActive = Boolean(
    dsp &&
      (dsp.loudnessContourEnabled ||
        dsp.sbcEnabled ||
        dsp.mbcEnabled ||
        dsp.analogBassEnabled ||
        (dsp.dbfbMode && dsp.dbfbMode.toLowerCase() !== "off") ||
        (dsp.hdrMode && dsp.hdrMode.toLowerCase() !== "pure")),
  );
  const spatialActive = Boolean(dsp && dsp.surroundMode && dsp.surroundMode.toLowerCase() !== "off");
  const isBitExact = Boolean(
    quality.isLossless &&
      outputPolicy?.outputExact &&
      !hasDspActive &&
      !spatialActive,
  );

  const internalPrecision =
    outputPolicy?.dspFormat === "Bit-Exact Bypass"
      ? "Direct Native PCM (Zero-Copy)"
      : "32-bit Float PCM (IEEE 754)";
  const mixerMode = outputPolicy?.hardwareBitPerfect
    ? `WASAPI Exclusive (${outputPolicy.hardwareBitPerfectDetail || "Bit-Perfect"})`
    : outputPolicy?.outputExact
    ? "Bit-Exact PCM (Windows Shared Mixer)"
    : "Windows Audio Engine (Shared Mode)";

  const signalVerdict = outputPolicy?.hardwareBitPerfect && isBitExact
    ? "● Hardware Bit-Perfect Passthrough"
    : isBitExact
    ? "● Bit-Exact PCM Passthrough"
    : quality.isLossless && hasDspActive
    ? "JadOO 32-bit Lossless Studio Chain"
    : quality.isLossless
    ? "● Lossless Audio Output"
    : hasDspActive
    ? "JadOO DSP Enhanced Audio"
    : "Standard Windows Audio Output";

  const triggerLabel = isBuffering ? "Buffering…" : quality.label;

  return (
    <ObsidianGlassDialog open={open} onOpenChange={setOpen}>
      <ObsidianGlassDialogTrigger asChild>
        <button
          type="button"
          className={`np-quality-trigger${isBuffering ? " is-buffering" : ""}${
            quality.hasSweepGlow && !isBuffering ? " is-lossless-glow" : ""
          }`}
          aria-label={`Audio pipeline info: ${triggerLabel}`}
          title="Inspect audio stream pipeline"
        >
          {!isBuffering && (
            <QualityBadgeIcon
              isDolbyAtmos={quality.isDolbyAtmos}
              isLossless={quality.isLossless}
              isHiRes={quality.isHiRes}
              isHiQuality={quality.isHiQuality}
            />
          )}
          <span>{triggerLabel}</span>
        </button>
      </ObsidianGlassDialogTrigger>

      <ObsidianGlassDialogContent dim={0.35} className="np-pipeline-dialog">
        <div className="np-pipeline-header">
          <ObsidianGlassDialogTitle className="np-pipeline-title">
            Audio Pipeline
          </ObsidianGlassDialogTitle>
          <span
            className={`np-pipeline-tier${
              quality.isHiRes || quality.isLossless || quality.isDolbyAtmos ? " is-lossless" : ""
            }`}
          >
            {quality.tierTitle}
          </span>
        </div>
        <ObsidianGlassDialogDescription className="np-pipeline-desc">
          Live stream metadata, DSP &amp; Windows output telemetry
        </ObsidianGlassDialogDescription>

        <div className="np-pipeline-sections">
          <section className="np-pipeline-section">
            <h3>Source &amp; Stream Metadata</h3>
            <PipelineRow label="Provider Source" value={sourceName} />
            <PipelineRow label="Codec Format" value={codec} />
            <PipelineRow label="Bit Depth" value={bitDepth} />
            <PipelineRow label="Sample Rate" value={sampleRate} />
            <PipelineRow label="Container Bitrate" value={bitrate} />
            <PipelineRow label="Channel Layout" value={formatChannels(channelCount)} />
          </section>

          <section className="np-pipeline-section">
            <h3>Decoder Engine</h3>
            <PipelineRow label="Decoder Engine" value={decoderLabel} />
            <PipelineRow label="Native Sample Rate" value={sampleRate} />
            <PipelineRow label="Internal Precision" value={internalPrecision} />
            <PipelineRow
              label="Processing Pipeline"
              value={hasDspActive ? "JadOO Studio DSP Engine" : "Direct Zero-Copy Passthrough"}
            />
          </section>

          <section className="np-pipeline-section">
            <h3>JadOO DSP &amp; Effects Chain</h3>
            <PipelineRow
              label="Master DSP"
              value={hasDspActive ? "Active (Studio Dynamics)" : "Bypassed (Direct)"}
            />
            <PipelineRow
              label="Dynamic Bass (DBFB)"
              value={
                dsp?.dbfbMode && dsp.dbfbMode.toLowerCase() !== "off"
                  ? `${dsp.dbfbMode} (Dual MBC)`
                  : "Disabled"
              }
            />
            <PipelineRow
              label="Analog Bass / Pultec"
              value={dsp?.analogBassEnabled ? "Active (Tube Drive & Warmth)" : "Disabled"}
            />
            <PipelineRow
              label="Spatial Audio"
              value={spatialActive ? `Enabled (${dsp?.surroundMode})` : "Disabled (Stereo)"}
            />
            <PipelineRow
              label="Loudness Contour"
              value={dsp?.loudnessContourEnabled ? "ISO 226 Active" : "Disabled"}
            />
            <PipelineRow
              label="DSP Bit-Exactness"
              value={isBitExact ? "Bit-Exact (Unaltered PCM)" : "Enhanced (32-bit Float DSP)"}
            />
          </section>

          <section className="np-pipeline-section">
            <h3>Audio Output Sink</h3>
            <PipelineRow label="Output Route" value={formatOutputRoute(outputPolicy)} />
            <PipelineRow
              label="Sink Precision"
              value={outputPolicy?.outputExactDetail || outputPolicy?.recommendedEncoding || "32-bit Float"}
            />
            <PipelineRow label="Mixer Mode" value={mixerMode} />
            <PipelineRow label="Sink Sample Rate" value={sampleRate} />
            <PipelineRow
              label="Signal Verdict"
              value={signalVerdict}
              highlight={isBitExact || quality.isLossless || quality.isHiRes}
            />
          </section>
        </div>

        <ObsidianGlassDialogFooter>
          <ObsidianGlassDialogClose variant="quiet">Done</ObsidianGlassDialogClose>
        </ObsidianGlassDialogFooter>
      </ObsidianGlassDialogContent>
    </ObsidianGlassDialog>
  );
}
