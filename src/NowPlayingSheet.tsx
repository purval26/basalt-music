import { useState } from "react";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import { LyricsPanel, type LyricsTrack } from "./LyricsPanel";
import {
  IconChevronDown,
  IconClose,
  IconHeart,
  IconMoreVertical,
  IconPlayerLyrics,
  IconPlayerNext,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerPrev,
  IconPlayerQueue,
  IconPlayerRepeat,
  IconPlayerShuffle,
  IconPlus,
  IconSliders,
  IconSparkle,
  IconVolume,
} from "./Icons";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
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
  isLiked?: boolean;
  onToggleLike?: () => void;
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
  isLiked = false,
  onToggleLike,
}: Props) {
  const [sideTab, setSideTab] = useState<"lyrics" | "queue">("lyrics");
  const [sideOpen, setSideOpen] = useState(true);
  const [showExtraControls, setShowExtraControls] = useState(false);
  const [showMenu, setShowMenu] = useState(false);

  if (!open) return null;

  const backdropUrl = resolveArtworkUrl(track?.thumbnailUrl, track?.videoId);
  const isYtLetterbox = Boolean(
    backdropUrl && /i\.ytimg\.com\/vi\/[^/]+\/(hqdefault|mqdefault|default)\.jpg/i.test(backdropUrl)
  );
  const safeDuration = Math.max(1, durationMs || 0);
  const progressPct = durationMs > 0 ? Math.min(100, Math.max(0, (seekValue / safeDuration) * 100)) : 0;
  const remainingMs = durationMs > 0 ? Math.max(0, durationMs - seekValue) : 0;
  const qualityLabel = providerBadge || "Standard";

  const handleToggleSide = (target: "lyrics" | "queue") => {
    if (sideOpen && sideTab === target) {
      setSideOpen(false);
    } else {
      setSideTab(target);
      setSideOpen(true);
    }
  };

  return (
    <div className="np-sheet" role="dialog" aria-modal="true" aria-label="Now Playing">
      {/* Dynamic blurred artwork / Canvas backdrop + FrozenPlayerGlass fallback gradient */}
      <div className="np-sheet-backdrop" aria-hidden="true">
        {canvasEnabled && canvasUrl ? (
          <video className="np-backdrop-media" src={canvasUrl} autoPlay loop muted playsInline />
        ) : backdropUrl ? (
          <img className="np-backdrop-media" src={backdropUrl} alt="" referrerPolicy="no-referrer" />
        ) : (
          <div className="np-backdrop-fallback" />
        )}
        <div className="np-backdrop-scrim" />
      </div>

      {/* Top Bar matching PlayerScreen.kt lines 3975-4080 */}
      <div className="np-sheet-topbar">
        <ObsidianGlassButton
          size="md"
          onClick={onClose}
          title="Close Now Playing (Esc)"
          aria-label="Close Now Playing"
          className="np-circle-glass-btn"
        >
          <IconChevronDown size={22} />
        </ObsidianGlassButton>

        <span className="np-topbar-center-title">Now Playing</span>

        <div className="np-sheet-top-right">
          <ObsidianGlassButton
            size="md"
            variant="clear"
            onClick={onToggleCanvas}
            title={canvasStatus.reason || "Toggle Spotify Canvas"}
            className={`np-canvas-pill-btn${canvasEnabled && canvasUrl ? " is-active" : ""}`}
          >
            <IconSparkle size={15} />
            <span>{canvasEnabled && canvasUrl ? "Canvas On" : "Canvas"}</span>
          </ObsidianGlassButton>
          {onToggleLike ? (
            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={onToggleLike}
              title={isLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
              aria-label={isLiked ? "Unlike" : "Like"}
              className={`np-circle-glass-btn${isLiked ? " is-active" : ""}`}
            >
              <IconHeart size={20} filled={isLiked} />
            </ObsidianGlassButton>
          ) : (
            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={() => setShowMenu((v) => !v)}
              title="More options"
              aria-label="More options"
              className="np-circle-glass-btn"
            >
              <IconHeart size={20} />
            </ObsidianGlassButton>
          )}
        </div>
      </div>

      {/* Main Desktop Stage: centered hero when sideOpen=false, 2-column when open */}
      <div className={`np-sheet-grid${sideOpen ? " with-side" : " hero-only"}`}>
        <div className="np-sheet-left">
          <div
            className={`np-hero-art-box${state === "playing" ? " playing" : ""}${
              canvasEnabled && canvasUrl ? " is-canvas" : ""
            }`}
          >
            {canvasEnabled && canvasUrl ? (
              <video className="np-hero-media" src={canvasUrl} autoPlay loop muted playsInline />
            ) : (
              <TrackArt
                src={track?.thumbnailUrl}
                videoId={track?.videoId}
                title={track?.title || "Obsidian"}
                className={`np-hero-media${isYtLetterbox ? " is-yt-crop" : ""}`}
                placeholderClassName="np-hero-fallback"
              />
            )}
          </div>

          {/* Left-aligned title + artist + circular glass More (⋮) button */}
          <div className="np-hero-meta-row">
            <div className="np-hero-info">
              <h1 title={track?.title || "Nothing Playing"}>{track?.title || "Nothing Playing"}</h1>
              <p title={track?.artist || "Select a track to begin listening"}>
                {track?.artist || "Select a track to begin listening"}
              </p>
            </div>
            <div className="np-more-anchor">
              <ObsidianGlassButton
                size="md"
                variant="clear"
                onClick={() => setShowMenu((v) => !v)}
                title="Track options"
                aria-label="Track options"
                className="np-circle-glass-btn np-more-btn"
              >
                <IconMoreVertical size={20} />
              </ObsidianGlassButton>
              {showMenu && (
                <div className="np-more-menu" role="menu">
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      onToggleCanvas();
                      setShowMenu(false);
                    }}
                  >
                    <IconSparkle size={15} />
                    <span>{canvasEnabled && canvasUrl ? "Disable Canvas" : "Enable Canvas"}</span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setShowMenu(false);
                      onClose();
                      onOpenSources();
                    }}
                  >
                    <IconSliders size={15} />
                    <span>Sources &amp; Sync</span>
                  </button>
                </div>
              )}
            </div>
          </div>

          {canvasStatus.needsAuth && !canvasUrl && (
            <button
              className="np-link-hint"
              onClick={() => {
                onClose();
                onOpenSources();
              }}
            >
              Link Spotify sp_dc in Sources &amp; Sync to enable looping Canvas
            </button>
          )}

          {/* PlayerProgressRow matching PlayerScreen.kt lines 6509-6760 */}
          <div className="np-hero-seek">
            <input
              aria-label="Seek position"
              className="np-seek-range"
              type="range"
              min={0}
              max={safeDuration}
              step={100}
              value={Math.min(seekValue, safeDuration)}
              disabled={!track}
              style={{
                background: `linear-gradient(to right, rgba(255,255,255,0.96) ${progressPct}%, rgba(255,255,255,0.18) ${progressPct}%)`,
              }}
              onChange={(e) => onSeekChange(Number(e.currentTarget.value))}
              onPointerUp={(e) => onSeekCommit(Number(e.currentTarget.value))}
              onKeyUp={(e) => onSeekCommit(Number(e.currentTarget.value))}
            />
            <div className="np-hero-times">
              <span>{formatTime(seekValue)}</span>
              <span className="np-quality-text">{qualityLabel}</span>
              <span>{durationMs <= 0 ? "--:--" : `-${formatTime(remainingMs)}`}</span>
            </div>
          </div>

          {/* Primary 3-button transport row matching PlayerScreen.kt & ic_player_*.xml */}
          <div className="np-hero-controls">
            <button
              className="np-ctrl-btn"
              onClick={onPrev}
              disabled={!queueEntries.length}
              title="Previous"
              aria-label="Previous"
            >
              <IconPlayerPrev size={36} />
            </button>
            <button
              className="np-ctrl-play"
              onClick={onPlayPause}
              disabled={!track}
              title={state === "playing" ? "Pause" : "Play"}
              aria-label={state === "playing" ? "Pause" : "Play"}
            >
              {state === "playing" ? <IconPlayerPause size={32} /> : <IconPlayerPlay size={32} />}
            </button>
            <button
              className="np-ctrl-btn"
              onClick={onNext}
              disabled={!queueEntries.length}
              title="Next"
              aria-label="Next"
            >
              <IconPlayerNext size={36} />
            </button>
          </div>

          {/* Bottom 4-icon circular glass action row matching PlayerScreen.kt lines 10870-11260 */}
          <div className="np-action-row">
            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={() => handleToggleSide("lyrics")}
              title="Lyrics"
              aria-label="Lyrics"
              className={`np-action-glass-btn${sideOpen && sideTab === "lyrics" ? " is-active" : ""}`}
            >
              <IconPlayerLyrics size={22} />
            </ObsidianGlassButton>

            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={onToggleCanvas}
              title={canvasStatus.reason || "Toggle Canvas"}
              aria-label="Toggle Canvas"
              className={`np-action-glass-btn${canvasEnabled && canvasUrl ? " is-active" : ""}`}
            >
              <IconPlus size={22} />
            </ObsidianGlassButton>

            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={() => handleToggleSide("queue")}
              title="Up Next Queue"
              aria-label="Up Next Queue"
              className={`np-action-glass-btn${sideOpen && sideTab === "queue" ? " is-active" : ""}`}
            >
              <IconPlayerQueue size={22} />
            </ObsidianGlassButton>

            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={() => setShowExtraControls((v) => !v)}
              title="Shuffle, Repeat & Volume"
              aria-label="Extra controls"
              className={`np-action-glass-btn${
                showExtraControls || shuffled || repeatMode > 0 ? " is-active" : ""
              }`}
            >
              <IconSliders size={20} />
            </ObsidianGlassButton>
          </div>

          {/* Expandable Extra Controls: Shuffle, Repeat, Volume */}
          {showExtraControls && (
            <div className="np-extra-controls-bar">
              <ObsidianGlassButton
                size="sm"
                variant="clear"
                onClick={onToggleShuffle}
                disabled={!queueEntries.length}
                title={shuffled ? "Shuffle On" : "Shuffle Off"}
                aria-label="Shuffle"
                className={`np-extra-pill-btn${shuffled ? " is-active" : ""}`}
              >
                <IconPlayerShuffle size={18} />
              </ObsidianGlassButton>

              <ObsidianGlassButton
                size="sm"
                variant="clear"
                onClick={onToggleRepeat}
                disabled={!queueEntries.length}
                title={repeatMode === 1 ? "Repeat One" : repeatMode === 2 ? "Repeat All" : "Repeat Off"}
                aria-label="Repeat"
                className={`np-extra-pill-btn${repeatMode > 0 ? " is-active" : ""}`}
              >
                <IconPlayerRepeat size={18} one={repeatMode === 1} />
              </ObsidianGlassButton>

              <div className="np-hero-volume">
                <IconVolume size={15} muted={volume <= 0.001} />
                <input
                  aria-label="Volume"
                  className="np-seek-range np-vol-range"
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={volume}
                  style={{
                    background: `linear-gradient(to right, rgba(255,255,255,0.92) ${Math.round(
                      volume * 100
                    )}%, rgba(255,255,255,0.2) ${Math.round(volume * 100)}%)`,
                  }}
                  onChange={(e) => onVolumeChange(Number(e.target.value))}
                />
                <span>{Math.round(volume * 100)}%</span>
              </div>
            </div>
          )}
        </div>

        {sideOpen && (
          <ObsidianGlassCard className="np-sheet-right" tint={0.58} blur={16}>
            <div className="np-side-header">
              <ObsidianGlassTabs<"lyrics" | "queue">
                aria-label="Now Playing side panel"
                value={sideTab}
                size="sm"
                options={[
                  { value: "lyrics", label: "Lyrics", icon: <IconPlayerLyrics size={14} /> },
                  {
                    value: "queue",
                    label: `Up Next (${queueEntries.length})`,
                    icon: <IconPlayerQueue size={14} />,
                  },
                ]}
                onValueChange={setSideTab}
              />
              <ObsidianGlassButton
                size="sm"
                variant="clear"
                onClick={() => setSideOpen(false)}
                title="Collapse panel"
                aria-label="Collapse panel"
                className="np-side-close-btn"
              >
                <IconClose size={15} />
              </ObsidianGlassButton>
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
                        <strong title={entry.title}>{entry.title}</strong>
                        <small title={entry.artist}>{entry.artist}</small>
                      </span>
                      <span className="np-queue-dur">
                        {idx === activeQueueIndex
                          ? "PLAYING"
                          : formatTime((entry.durationSeconds ?? 0) * 1000)}
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </ObsidianGlassCard>
        )}
      </div>
    </div>
  );
}
