import { useState } from "react";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import { LyricsPanel, type LyricsTrack } from "./LyricsPanel";
import {
  IconChevronDown,
  IconFastForward,
  IconHeart,
  IconLyrics,
  IconMoreVert,
  IconPause,
  IconPlay,
  IconQueue,
  IconRepeat,
  IconRewind,
  IconShuffle,
  IconSparkle,
} from "./Icons";
import { ObsidianGlassTabs } from "@/components/liquid-glass/ObsidianGlass";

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
  providerBadge,
  canvasEnabled,
  canvasUrl,
  canvasStatus,
  onToggleCanvas,
  onOpenSources,
  onSeekChange,
  onSeekCommit,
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
  const [sideOpen, setSideOpen] = useState(false);
  const [fullBleed, setFullBleed] = useState(false);
  const [liked, setLiked] = useState(false);

  if (!open) return null;

  const backdropUrl = resolveArtworkUrl(track?.thumbnailUrl, track?.videoId);
  const isPlaying = state === "playing";
  const remainingMs = Math.max(0, durationMs - seekValue);
  const progressPct = durationMs > 0 ? Math.min(100, Math.max(0, (seekValue / durationMs) * 100)) : 0;
  const qualityLabel = providerBadge || "Standard";

  const openPanel = (tab: "lyrics" | "queue") => {
    if (sideOpen && sideTab === tab) {
      setSideOpen(false);
    } else {
      setSideTab(tab);
      setSideOpen(true);
    }
  };

  return (
    <div
      className={`np-sheet${fullBleed ? " is-full-bleed" : ""}${sideOpen ? " with-side" : ""}`}
      role="dialog"
      aria-modal="true"
      aria-label="Now Playing"
    >
      {/* Dynamic Artwork-Matched Ambient Backdrop */}
      <div className="np-sheet-backdrop" aria-hidden="true">
        {canvasEnabled && canvasUrl ? (
          <video
            className={`np-backdrop-media${fullBleed ? " crisp" : ""}`}
            src={canvasUrl}
            autoPlay
            loop
            muted
            playsInline
          />
        ) : backdropUrl ? (
          <img
            className={`np-backdrop-media${fullBleed ? " crisp" : ""}`}
            src={backdropUrl}
            alt=""
            referrerPolicy="no-referrer"
          />
        ) : null}
        <div className={`np-backdrop-scrim${fullBleed ? " full-bleed" : ""}`} />
      </div>

      {/* Top Bar: ↓ | Now Playing | Canvas + ♥ */}
      <div className="np-sheet-topbar">
        <button
          type="button"
          className="np-circle-btn"
          onClick={onClose}
          title="Close Now Playing (Esc)"
          aria-label="Close Now Playing"
        >
          <IconChevronDown size={20} />
        </button>

        <span className="np-topbar-title">Now Playing</span>

        <div className="np-sheet-top-right">
          <button
            type="button"
            className={`np-circle-btn${canvasEnabled && canvasUrl ? " active" : ""}`}
            onClick={onToggleCanvas}
            title={canvasStatus.reason || "Toggle Spotify Canvas"}
            aria-label="Toggle Spotify Canvas"
          >
            <IconSparkle size={16} />
          </button>
          <button
            type="button"
            className={`np-circle-btn${liked ? " liked" : ""}`}
            onClick={() => setLiked((v) => !v)}
            title={liked ? "Remove from liked" : "Like track"}
            aria-label="Like track"
          >
            <IconHeart size={18} filled={liked} />
          </button>
        </div>
      </div>

      {/* Main Layout */}
      <div className="np-sheet-grid">
        <div className="np-sheet-left">
          {/* Framed Square Art (click to toggle Full-Bleed mode!) */}
          {!fullBleed && (
            <button
              type="button"
              className={`np-hero-art-box${isPlaying ? " playing" : ""}`}
              onClick={() => setFullBleed(true)}
              title="Tap to expand full-bleed artwork"
              aria-label="Expand full-bleed artwork"
            >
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
            </button>
          )}
          {fullBleed && (
            <button
              type="button"
              className="np-fullbleed-tap-zone"
              onClick={() => setFullBleed(false)}
              aria-label="Return to framed artwork"
              title="Tap to return to framed artwork"
            />
          )}

          {/* Track Meta Row + Overflow Menu Button */}
          <div className="np-meta-row">
            <div className="np-hero-info">
              <h1 title={track?.title || "Nothing Playing"}>{track?.title || "Nothing Playing"}</h1>
              <p>{track?.artist || "Select a track to begin listening"}</p>
            </div>
            <button
              type="button"
              className={`np-circle-btn sm${sideOpen ? " active" : ""}`}
              onClick={() => setSideOpen((v) => !v)}
              title="Toggle Lyrics & Queue"
              aria-label="Toggle Lyrics & Queue"
            >
              <IconMoreVert size={18} />
            </button>
          </div>

          {canvasStatus.needsAuth && !canvasUrl && (
            <button
              type="button"
              className="np-link-hint"
              onClick={() => {
                onClose();
                onOpenSources();
              }}
            >
              Link Spotify sp_dc in Sources & Sync for looping Canvas
            </button>
          )}

          {/* Clean White Seek Bar + Elapsed / Quality / -Remaining */}
          <div className="np-hero-seek">
            <div className="np-seek-track-wrap">
              <div className="np-seek-fill" style={{ width: `${progressPct}%` }} />
              <input
                aria-label="Seek position"
                className="np-seek-input"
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
            </div>
            <div className="np-hero-times">
              <span>{formatTime(seekValue)}</span>
              <span className="np-quality-inline">{qualityLabel}</span>
              <span>-{formatTime(remainingMs)}</span>
            </div>
          </div>

          {/* Transport Row: Rewind | Big White Play/Pause | FastForward */}
          <div className="np-hero-controls">
            <button
              type="button"
              className="np-transport-skip"
              onClick={onPrev}
              disabled={!queueEntries.length}
              title="Previous"
              aria-label="Previous"
            >
              <IconRewind size={34} />
            </button>
            <button
              type="button"
              className="np-ctrl-play"
              onClick={onPlayPause}
              disabled={!track}
              title={isPlaying ? "Pause" : "Play"}
              aria-label={isPlaying ? "Pause" : "Play"}
            >
              {isPlaying ? <IconPause size={30} /> : <IconPlay size={30} />}
            </button>
            <button
              type="button"
              className="np-transport-skip"
              onClick={onNext}
              disabled={!queueEntries.length}
              title="Next"
              aria-label="Next"
            >
              <IconFastForward size={34} />
            </button>
          </div>

          {/* Bottom 4 Circular Translucent Glass Utility Buttons */}
          <div className="np-utility-row">
            <button
              type="button"
              className={`np-utility-btn${sideOpen && sideTab === "lyrics" ? " active" : ""}`}
              onClick={() => openPanel("lyrics")}
              title="Lyrics"
              aria-label="Lyrics"
            >
              <IconLyrics size={19} />
            </button>
            <button
              type="button"
              className={`np-utility-btn${shuffled ? " active" : ""}`}
              onClick={onToggleShuffle}
              disabled={!queueEntries.length}
              title="Shuffle"
              aria-label="Shuffle"
            >
              <IconShuffle size={19} />
            </button>
            <button
              type="button"
              className={`np-utility-btn${sideOpen && sideTab === "queue" ? " active" : ""}`}
              onClick={() => openPanel("queue")}
              title={`Up Next (${queueEntries.length})`}
              aria-label="Queue"
            >
              <IconQueue size={19} />
            </button>
            <button
              type="button"
              className={`np-utility-btn${repeatMode > 0 ? " active" : ""}`}
              onClick={onToggleRepeat}
              disabled={!queueEntries.length}
              title={`Repeat: ${(["Off", "One", "All"][repeatMode] ?? "Off")}`}
              aria-label="Repeat"
            >
              <IconRepeat size={19} one={repeatMode === 1} />
            </button>
          </div>
        </div>

        {/* Slide-in Glass Lyrics / Up Next Panel */}
        {sideOpen && (
          <div className="np-sheet-right">
            <div className="np-side-tabs" style={{ borderBottom: "none", padding: "6px 4px 2px" }}>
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
                  isPlaying={isPlaying}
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
                      type="button"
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
        )}
      </div>
    </div>
  );
}
