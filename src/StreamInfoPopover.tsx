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

  useEffect(() => {
    if (!open) return;
    let active = true;
    const loadStats = () => {
      void invoke<NerdStatsSnapshot>("get_nerd_stats")
        .then((next) => {
          if (active) setStats(next);
        })
        .catch(() => {});
    };
    loadStats();
    const timer = window.setInterval(loadStats, 1500);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [open, trackKey]);

  const isLossless =
    Boolean(stats?.isLossless) ||
    Boolean(providerBadge && /lossless|hi-res|flac/i.test(providerBadge));
  const resolvedBitDepth = stats?.bitDepth ?? null;
  const sampleRateHz = stats?.sampleRateHz ?? (isLossless ? 44_100 : 48_000);
  const isHiRes =
    Boolean(stats?.isHiRes) ||
    (isLossless && ((resolvedBitDepth ?? 0) > 16 || sampleRateHz > 48_000));
  const isDolbyAtmos =
    Boolean(stats?.isDolbyAtmos) || Boolean(providerBadge && /atmos/i.test(providerBadge));
  const isHighQuality =
    !isLossless &&
    !isDolbyAtmos &&
    ((stats?.bitrateKbps ?? 0) >= 256 || Boolean(providerBadge && /high/i.test(providerBadge)));

  const tierTitle = isHiRes
    ? "HI-RES LOSSLESS"
    : isLossless
    ? "LOSSLESS AUDIO"
    : isDolbyAtmos
    ? "DOLBY ATMOS"
    : isHighQuality
    ? "HIGH QUALITY"
    : "STANDARD QUALITY";

  const rawSource =
    stats?.sourceName || (isLocalTrack ? "Local File" : providerBadge || "YouTube Music");
  const sourceName = isLocalTrack
    ? "Downloaded Local File"
    : isBuffering
    ? `${rawSource} (Buffering…)`
    : rawSource;

  const codec = formatCodec(stats, isLossless);
  const bitDepth = isDolbyAtmos
    ? "Object-Based Spatial Audio"
    : isHiRes
    ? `${resolvedBitDepth ?? 24}-bit (Studio Master)`
    : isLossless
    ? `${resolvedBitDepth ?? 16}-bit (CD Quality)`
    : "Lossy (Compressed Stream)";
  const sampleRate = formatSampleRate(sampleRateHz);
  const channelCount = stats?.channels ?? 2;
  const measuredKbps = stats?.bitrateKbps && stats.bitrateKbps > 0 ? stats.bitrateKbps : null;
  const bitrate = isHiRes
    ? measuredKbps
      ? `${measuredKbps} kbps (VBR FLAC)`
      : `~${Math.round(((sampleRateHz * (resolvedBitDepth ?? 24) * channelCount) / 1000) / 2)} kbps (VBR Studio FLAC)`
    : isLossless
    ? measuredKbps
      ? `${measuredKbps} kbps (Lossless)`
      : "~920 kbps (VBR Lossless)"
    : measuredKbps
    ? `${measuredKbps} kbps`
    : "160 kbps (VBR)";

  const decoderLabel =
    stats?.decoderName && stats.decoderName.trim()
      ? stats.decoderName
      : isLossless
      ? "Symphonia FLAC Decoder"
      : "Symphonia Audio Decoder";

  const signalVerdict = isHiRes
    ? "● Hi-Res Lossless Pipeline"
    : isLossless
    ? "● Lossless PCM Pipeline"
    : isDolbyAtmos
    ? "● Spatial Audio Stream"
    : isHighQuality
    ? "High-Quality Compressed Stream"
    : "Standard Desktop Audio Output";

  const triggerLabel = isBuffering ? "Buffering…" : qualityLabel;

  return (
    <ObsidianGlassDialog open={open} onOpenChange={setOpen}>
      <ObsidianGlassDialogTrigger asChild>
        <button
          type="button"
          className={`np-quality-trigger${isBuffering ? " is-buffering" : ""}`}
          aria-label={`Audio pipeline info: ${triggerLabel}`}
          title="Inspect audio stream pipeline"
        >
          {triggerLabel}
        </button>
      </ObsidianGlassDialogTrigger>

      <ObsidianGlassDialogContent dim={0.35} className="np-pipeline-dialog">
        <div className="np-pipeline-header">
          <ObsidianGlassDialogTitle className="np-pipeline-title">
            Audio Pipeline
          </ObsidianGlassDialogTitle>
          <span
            className={`np-pipeline-tier${
              isHiRes || isLossless || isDolbyAtmos ? " is-lossless" : ""
            }`}
          >
            {tierTitle}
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
              highlight={isLossless || isHiRes}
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
