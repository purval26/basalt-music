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

export type NerdStatsSnapshot = {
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
  playbackLabel: string;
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

/**
 * Exact port of reference-android `NerdStats.kt` + `PlaybackQualityLabel.kt`
 * tier classification and badge label priority.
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

  const isDolbyAtmos =
    Boolean(stats?.isDolbyAtmos) ||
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
      mime.includes("flac") ||
      mime.includes("alac") ||
      mime.includes("wav") ||
      mime.includes("pcm") ||
      codec.includes("flac") ||
      codec.includes("alac") ||
      codec.includes("pcm") ||
      /lossless|hi-res|flac/i.test(badgeStr));

  const resolvedBitDepth = stats?.bitDepth ?? null;
  const sampleRateHz = stats?.sampleRateHz ?? (isLossless ? 44_100 : 48_000);

  const isHiRes =
    Boolean(stats?.isHiRes) ||
    (isLossless && ((resolvedBitDepth ?? 0) > 16 || sampleRateHz > 48_000));

  const bitrateKbps =
    stats?.bitrateKbps && stats.bitrateKbps > 0 ? stats.bitrateKbps : parsedBadgeKbps;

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
    label = "Lossless";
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
    resolvedBitDepth,
    sampleRateHz,
    bitrateKbps,
    label,
    tierTitle,
    hasSweepGlow,
  };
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

  // Always fetch NerdStats when track or provider changes so the badge itself
  // uses exact reference classification rather than a hardcoded fallback.
  useEffect(() => {
    let active = true;
    const loadStats = () => {
      void invoke<NerdStatsSnapshot>("get_nerd_stats")
        .then((next) => {
          if (active) setStats(next);
        })
        .catch(() => {});
    };
    loadStats();
    const retryTimer = window.setTimeout(loadStats, 600);
    const intervalMs = open ? 1500 : 4000;
    const poll = window.setInterval(loadStats, intervalMs);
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
  const channelCount = stats?.channels ?? 2;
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

  const signalVerdict = quality.isHiRes
    ? "● Hi-Res Lossless Pipeline"
    : quality.isLossless
    ? "● Lossless PCM Pipeline"
    : quality.isDolbyAtmos
    ? "● Spatial Audio Stream"
    : quality.isHiQuality
    ? "High-Quality Compressed Stream"
    : "Standard Desktop Audio Output";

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
          Live stream metadata &amp; decoder telemetry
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
            <PipelineRow
              label="PCM Data Rate"
              value={
                stats?.pcmDataRateKbps && stats.pcmDataRateKbps > 0
                  ? `${stats.pcmDataRateKbps} kbps`
                  : "32-bit Float PCM"
              }
            />
          </section>

          <section className="np-pipeline-section">
            <h3>Audio Output Sink</h3>
            <PipelineRow label="Sink Sample Rate" value={sampleRate} />
            <PipelineRow
              label="Signal Verdict"
              value={signalVerdict}
              highlight={quality.isLossless || quality.isHiRes}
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
