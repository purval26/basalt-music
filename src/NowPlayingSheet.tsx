import { useState } from "react";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import { LyricsPanel, type LyricsTrack } from "./LyricsPanel";
import {
  IconChevronDown,
  IconLyrics,
  IconNext,
  IconPause,
  IconPlay,
  IconPrev,
  IconQueue,
  IconRepeat,
  IconShuffle,
  IconSparkle,
  IconVolume,
} from "./Icons";
import {
  ObsidianGlassBadge,
  ObsidianGlassButton,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";

type QueueEntryView = {
  entry: string;
  id: string;
  title: string;
  artist: string;
  art?: string;
  durationSeconds?: number;
  manual?: boolean;
  sourceKind?: string;
  providerId?: string;
  videoId?: string | null;
};

type Props = {
  open: boolean;
  onClose: () => void;
  track: LyricsTrack | null;
  state: string;
  positionMs: number;
  durationMs: number;
  seekValue: number;
  volume: number;
  providerBadge: string | null;
  canvasEnabled: boolean;
  canvasUrl: string | null;
  canvasStatus: { needsAuth: boolean; reason: string | null };
  onToggleCanvas: () => void;
  onOpenSources: () => void;
  onSeekChange: (ms: number) => void;
  onSeekCommit: (ms: number) => void;
  onVolumeChange: (v: number) => void;
  onPlayPause: () => void;
  onPrev: () => void;
  onNext: () => void;
  shuffled: boolean;
  repeatMode: number;
  onToggleShuffle: () => void;
  onToggleRepeat: () => void;
  queueEntries: QueueEntryView[];
  activeQueueIndex: number;
  onJumpQueue: (index: number) => void;
  formatTime: (ms: number) => string;
  onDirectSeek: (ms: number) => void;
};

export function NowPlayingSheet({
  open,
  onClose,
  track,
  state,
  positionMs,
  durationMs,
  seekValue,
  volume,
  providerBadge,
  canvasEnabled,
  canvasUrl,
  canvasStatus,
  onToggleCanvas,
  onOpenSources,
  onSeekChange,
  onSeekCommit,
  onVolumeChange,
  onPlayPause,
  onPrev,
  onNext,
  shuffled,
  repeatMode,
  onToggleShuffle,
  onToggleRepeat,
  queueEntries,
  activeQueueIndex,
  onJumpQueue,
  formatTime,
  onDirectSeek,
}: Props) {
  const [sideTab, setSideTab] = useState<"lyrics" | "queue">("lyrics");
  if (!open) return null;

  const backdropUrl = resolveArtworkUrl(track?.thumbnailUrl, track?.videoId);

  return (
    <div className="np-sheet" role="dialog" aria-modal="true" aria-label="Now Playing">
      <div className="np-sheet-backdrop" aria-hidden="true">
        {canvasEnabled && canvasUrl ? (
          <video className="np-backdrop-media" src={canvasUrl} autoPlay loop muted playsInline />
        ) : backdropUrl ? (
          <img className="np-backdrop-media" src={backdropUrl} alt="" referrerPolicy="no-referrer" />
        ) : null}
        <div className="np-backdrop-scrim" />
      </div>

      <div className="np-sheet-topbar">
        <ObsidianGlassButton onClick={onClose} title="Close Now Playing (Esc)">
          <IconChevronDown size={18} />
          <span>Now Playing</span>
        </ObsidianGlassButton>

        <div className="np-sheet-top-right">
          {providerBadge && <ObsidianGlassBadge>{providerBadge}</ObsidianGlassBadge>}
          <ObsidianGlassButton
            variant={canvasEnabled && canvasUrl ? "tinted" : "clear"}
            onClick={onToggleCanvas}
            title={canvasStatus.reason || "Toggle Spotify Canvas"}
          >
            <IconSparkle size={14} />
            <span>{canvasEnabled && canvasUrl ? "Canvas On" : "Canvas"}</span>
          </ObsidianGlassButton>
        </div>
      </div>

      <div className="np-sheet-grid">
        <div className="np-sheet-left">
          <div className={`np-hero-art-box${state === "playing" ? " playing" : ""}${canvasEnabled && canvasUrl ? " is-canvas" : ""}`}>
            {canvasEnabled && canvasUrl ? (
              <video className="np-hero-media" src={canvasUrl} autoPlay loop muted playsInline />
            ) : (
              <TrackArt
                src={track?.thumbnailUrl}
                videoId={track?.videoId}
                title={track?.title || "Obsidian"}
                className="np-hero-media"
                placeholderClassName="np-hero-fallback"
              />
            )}
          </div>

          <div className="np-hero-info">
            <h1 title={track?.title || "Nothing Playing"}>{track?.title || "Nothing Playing"}</h1>
            <p>{track?.artist || "Select a track to begin listening"}</p>
            {canvasStatus.needsAuth && !canvasUrl && (
              <button className="np-link-hint" onClick={() => { onClose(); onOpenSources(); }}>
                Link Spotify sp_dc in Sources & Sync to enable looping Canvas
              </button>
            )}
          </div>

          <div className="np-hero-seek">
            <input
              aria-label="Seek position"
              className="obsidian-range"
              type="range"
              min={0}
              max={durationMs || 1}
              step={100}
              value={Math.min(seekValue, durationMs || 1)}
              disabled={!track}
              onChange={(e) => onSeekChange(Number(e.currentTarget.value))}
              onPointerUp={(e) => onSeekCommit(Number(e.currentTarget.value))}
              onKeyUp={(e) => onSeekCommit(Number(e.currentTarget.value))}
            />
            <div className="np-hero-times">
              <span>{formatTime(seekValue)}</span>
              <span>{formatTime(durationMs)}</span>
            </div>
          </div>

          <div className="np-hero-controls">
            <button
              className={`np-ctrl-btn${shuffled ? " active" : ""}`}
              onClick={onToggleShuffle}
              disabled={!queueEntries.length}
              title="Shuffle"
            >
              <IconShuffle size={19} />
            </button>
            <button className="np-ctrl-btn" onClick={onPrev} disabled={!queueEntries.length} title="Previous">
              <IconPrev size={24} />
            </button>
            <button className="np-ctrl-play" onClick={onPlayPause} disabled={!track} title={state === "playing" ? "Pause" : "Play"}>
              {state === "playing" ? <IconPause size={26} /> : <IconPlay size={26} />}
            </button>
            <button className="np-ctrl-btn" onClick={onNext} disabled={!queueEntries.length} title="Next">
              <IconNext size={24} />
            </button>
            <button
              className={`np-ctrl-btn${repeatMode > 0 ? " active" : ""}`}
              onClick={onToggleRepeat}
              disabled={!queueEntries.length}
              title="Repeat"
            >
              <IconRepeat size={19} one={repeatMode === 1} />
            </button>
          </div>

          <div className="np-hero-volume">
            <IconVolume size={16} muted={volume <= 0.001} />
            <input
              aria-label="Volume"
              className="obsidian-range"
              type="range"
              min={0}
              max={1}
              step={0.01}
              value={volume}
              onChange={(e) => onVolumeChange(Number(e.target.value))}
            />
            <span>{Math.round(volume * 100)}%</span>
          </div>
        </div>

        <div className="np-sheet-right">
          <div className="np-side-tabs" style={{ borderBottom: "none", padding: "12px 14px 4px" }}>
            <ObsidianGlassTabs<"lyrics" | "queue">
              aria-label="Now Playing side panel"
              value={sideTab}
              size="sm"
              options={[
                { value: "lyrics", label: "Lyrics", icon: <IconLyrics size={14} /> },
                { value: "queue", label: `Up Next (${queueEntries.length})`, icon: <IconQueue size={14} /> },
              ]}
              onValueChange={setSideTab}
            />
          </div>

          <div className="np-side-content">
            {sideTab === "lyrics" ? (
              <LyricsPanel
                track={track}
                positionMs={positionMs}
                durationMs={durationMs}
                isPlaying={state === "playing"}
                onSeek={onDirectSeek}
              />
            ) : queueEntries.length === 0 ? (
              <div className="inspector-empty">
                <strong>Queue is empty</strong>
                <p>Tracks added to your queue will appear here.</p>
              </div>
            ) : (
              <div className="np-queue-list">
                {queueEntries.map((entry, idx) => (
                  <button
                    key={entry.entry}
                    className={`np-queue-row${idx === activeQueueIndex ? " active" : ""}`}
                    onClick={() => onJumpQueue(idx)}
                  >
                    <TrackArt
                      src={entry.art}
                      videoId={entry.videoId || entry.providerId || entry.id}
                      source={entry.sourceKind}
                      title={entry.title}
                    />
                    <span className="row-text">
                      <strong>{entry.title}</strong>
                      <small>{entry.artist}</small>
                    </span>
                    <span className="np-queue-dur">
                      {idx === activeQueueIndex ? "PLAYING" : formatTime((entry.durationSeconds ?? 0) * 1000)}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
