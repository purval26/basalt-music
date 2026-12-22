import { useEffect, useRef, useState, type CSSProperties } from "react";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import { LyricsPanel, type LyricsTrack } from "./LyricsPanel";
import { DynamicBackground } from "./DynamicBackground";
import {
  IconChevronDown,
  IconClose,
  IconDownload,
  IconHeart,
  IconMoon,
  IconMoreVertical,
  IconMusicNote,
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
import {
  GlassMenu,
  GlassMenuCheckboxItem,
  GlassMenuContent,
  GlassMenuGroup,
  GlassMenuItem,
  GlassMenuLabel,
  GlassMenuSeparator,
  GlassMenuSub,
  GlassMenuSubContent,
  GlassMenuSubTrigger,
  GlassMenuTrigger,
} from "@/components/liquid-glass/glass-menu";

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
  onUpgradeQuality?: () => void;
  onOriginalAudio?: () => void;
  onDownloadTrack?: () => void;
};

const SLEEP_PRESETS = [
  { label: "5 minutes", ms: 5 * 60 * 1000 },
  { label: "15 minutes", ms: 15 * 60 * 1000 },
  { label: "30 minutes", ms: 30 * 60 * 1000 },
  { label: "45 minutes", ms: 45 * 60 * 1000 },
  { label: "1 hour", ms: 60 * 60 * 1000 },
] as const;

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
  onUpgradeQuality,
  onOriginalAudio,
  onDownloadTrack,
}: Props) {
  const [sideTab, setSideTab] = useState<"lyrics" | "queue">("lyrics");
  const [sideOpen, setSideOpen] = useState(true);
  const [sideMounted, setSideMounted] = useState(true);
  const [sideClosing, setSideClosing] = useState(false);
  const sideTimerRef = useRef<number | null>(null);
  const [showExtraControls, setShowExtraControls] = useState(false);

  // Morphing open/close state from the bottom navigation dock mini-player capsule
  const [mounted, setMounted] = useState(open);
  const [sheetPhase, setSheetPhase] = useState<"entering" | "open" | "closing">(
    open ? "open" : "entering",
  );
  const [morphVars, setMorphVars] = useState<CSSProperties>({});
  const sheetTimerRef = useRef<number | null>(null);

  const measureDockMorph = (): CSSProperties => {
    const pill = document.querySelector("[data-dock-player-pill]") as HTMLElement | null;
    const vw = window.innerWidth || 1280;
    const vh = window.innerHeight || 800;
    if (!pill) {
      return {
        "--morph-tx": "0px",
        "--morph-ty": `${Math.round(vh * 0.42)}px`,
        "--morph-sx": "0.35",
        "--morph-sy": "0.12",
        "--morph-r": "48px",
      } as CSSProperties;
    }
    const rect = pill.getBoundingClientRect();
    const pillCx = rect.left + rect.width / 2;
    const pillCy = rect.top + rect.height / 2;
    const tx = pillCx - vw / 2;
    const ty = pillCy - vh / 2;
    const sx = Math.max(0.18, Math.min(0.85, rect.width / Math.max(1, vw)));
    const sy = Math.max(0.08, Math.min(0.5, rect.height / Math.max(1, vh)));
    return {
      "--morph-tx": `${tx.toFixed(1)}px`,
      "--morph-ty": `${ty.toFixed(1)}px`,
      "--morph-sx": sx.toFixed(3),
      "--morph-sy": sy.toFixed(3),
      "--morph-r": "56px",
    } as CSSProperties;
  };

  useEffect(() => {
    if (sheetTimerRef.current) {
      window.clearTimeout(sheetTimerRef.current);
      sheetTimerRef.current = null;
    }
    if (open) {
      setMorphVars(measureDockMorph());
      setMounted(true);
      setSheetPhase("entering");
      const raf1 = window.requestAnimationFrame(() => {
        const raf2 = window.requestAnimationFrame(() => {
          setSheetPhase("open");
        });
        sheetTimerRef.current = raf2 as unknown as number;
      });
      return () => {
        window.cancelAnimationFrame(raf1);
      };
    } else if (mounted) {
      setMorphVars(measureDockMorph());
      setSheetPhase("closing");
      sheetTimerRef.current = window.setTimeout(() => {
        setMounted(false);
        sheetTimerRef.current = null;
      }, 380);
    }
  }, [open]);

  useEffect(() => {
    return () => {
      if (sheetTimerRef.current) window.clearTimeout(sheetTimerRef.current);
      if (sideTimerRef.current) window.clearTimeout(sideTimerRef.current);
    };
  }, []);

  const openSidePanel = (target: "lyrics" | "queue") => {
    if (sideTimerRef.current) {
      window.clearTimeout(sideTimerRef.current);
      sideTimerRef.current = null;
    }
    setSideTab(target);
    setSideMounted(true);
    setSideClosing(false);
    // Let DOM mount before flipping open so CSS transition plays smoothly
    window.requestAnimationFrame(() => {
      setSideOpen(true);
    });
  };

  const closeSidePanel = () => {
    if (sideTimerRef.current) {
      window.clearTimeout(sideTimerRef.current);
    }
    setSideClosing(true);
    setSideOpen(false);
    sideTimerRef.current = window.setTimeout(() => {
      setSideMounted(false);
      setSideClosing(false);
      sideTimerRef.current = null;
    }, 380);
  };

  // Sleep Timer state matching PlayerMenuSheetDialog in PlayerScreen.kt
  const [sleepEndAt, setSleepEndAt] = useState<number | null>(null);
  const [sleepEndOfTrack, setSleepEndOfTrack] = useState(false);
  const [sleepRemainingMs, setSleepRemainingMs] = useState(0);
  const [alertMessage, setAlertMessage] = useState<string | null>(null);
  const alertTimerRef = useRef<number | null>(null);
  const trackKey = track?.videoId || track?.title || null;
  const prevTrackIdRef = useRef<string | null>(trackKey);

  const showAlert = (msg: string) => {
    setAlertMessage(msg);
    if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
    alertTimerRef.current = window.setTimeout(() => setAlertMessage(null), 2400);
  };

  useEffect(() => {
    return () => {
      if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
    };
  }, []);

  // Countdown for duration-based Sleep Timer
  useEffect(() => {
    if (!sleepEndAt) {
      setSleepRemainingMs(0);
      return;
    }
    const tick = () => {
      const left = Math.max(0, sleepEndAt - Date.now());
      setSleepRemainingMs(left);
      if (left <= 0) {
        setSleepEndAt(null);
        setSleepEndOfTrack(false);
        if (state === "playing") onPlayPause();
        showAlert("Sleep timer paused playback");
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [sleepEndAt, state, onPlayPause]);

  // Trigger Sleep Timer at end of track
  useEffect(() => {
    if (sleepEndOfTrack && prevTrackIdRef.current && trackKey && prevTrackIdRef.current !== trackKey) {
      setSleepEndOfTrack(false);
      setSleepEndAt(null);
      if (state === "playing") onPlayPause();
      showAlert("Stopped at end of track");
    }
    prevTrackIdRef.current = trackKey;
  }, [trackKey, sleepEndOfTrack, state, onPlayPause]);

  if (!mounted) return null;

  const sleepTimerActive = Boolean(sleepEndAt) || sleepEndOfTrack;
  const activeEntry = queueEntries[activeQueueIndex];
  const isLocalTrack = activeEntry?.sourceKind === "local";
  const isLossless = Boolean(providerBadge && /lossless|hi-res|flac|atmos/i.test(providerBadge));
  const upgradeSubtitle = isLocalTrack
    ? "Not available for local files"
    : isLossless
    ? `Playing ${providerBadge} · Retry higher`
    : "Retry lossless / Hi-Res audio";
  const originalSubtitle = isLocalTrack
    ? "Already using local audio"
    : providerBadge?.toLowerCase().includes("youtube")
    ? "Playing original YouTube audio"
    : "Switch to real audio without upgrade";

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
      closeSidePanel();
    } else {
      openSidePanel(target);
    }
  };

  const startSleepTimer = (ms: number, label: string) => {
    setSleepEndOfTrack(false);
    setSleepEndAt(Date.now() + ms);
    showAlert(`Sleep timer set for ${label}`);
  };

  const startSleepEndOfTrack = () => {
    setSleepEndAt(null);
    setSleepEndOfTrack(true);
    showAlert("Will stop at end of track");
  };

  const cancelSleepTimer = () => {
    setSleepEndAt(null);
    setSleepEndOfTrack(false);
    setSleepRemainingMs(0);
    showAlert("Sleep timer canceled");
  };

  return (
    <div
      className={`np-sheet np-sheet--${sheetPhase}`}
      style={morphVars}
      role="dialog"
      aria-modal="true"
      aria-label="Now Playing"
    >
      {/* Dynamic colored fluid-warp gradient background (FluidWarpBackground.kt / DynamicBackgroundRenderer.kt) */}
      <div className="np-sheet-backdrop" aria-hidden="true">
        {canvasEnabled && canvasUrl ? (
          <video className="np-backdrop-media" src={canvasUrl} autoPlay loop muted playsInline />
        ) : (
          <DynamicBackground
            artworkUrl={backdropUrl}
            playing={state === "playing"}
            variant="fullscreen"
          />
        )}
        <div className="np-backdrop-scrim" />
      </div>

      {/* Transient pill alert matching PlayerAlertBanner in PlayerScreen.kt */}
      {alertMessage && (
        <div className="np-alert-banner" role="status">
          {alertMessage}
        </div>
      )}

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
              onClick={() => showAlert("Connect Liked Songs in Library")}
              title="Like"
              aria-label="Like"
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

          {/* Left-aligned title + artist + real liquid-glass morphing GlassMenu (⋮) */}
          <div className="np-hero-meta-row">
            <div className="np-hero-info">
              <h1 title={track?.title || "Nothing Playing"}>{track?.title || "Nothing Playing"}</h1>
              <p title={track?.artist || "Select a track to begin listening"}>
                {track?.artist || "Select a track to begin listening"}
              </p>
            </div>

            <div className="np-more-anchor">
              <GlassMenu>
                <GlassMenuTrigger
                  aria-label="Options"
                  title="Track options"
                  className="w-11 h-11 px-0 np-more-glass-trigger"
                >
                  <IconMoreVertical size={20} />
                </GlassMenuTrigger>
                <GlassMenuContent
                  side="top"
                  align="end"
                  sideOffset={10}
                  className="np-glass-menu-content"
                >
                  <GlassMenuGroup>
                    <GlassMenuLabel>Options</GlassMenuLabel>

                    {sleepTimerActive ? (
                      <GlassMenuItem destructive onSelect={cancelSleepTimer}>
                        <IconClose size={16} />
                        <span className="np-menu-item-text">
                          <span>Cancel Sleep Timer</span>
                          <small>
                            {sleepEndOfTrack
                              ? "Stopping at end of track"
                              : `${formatTime(sleepRemainingMs)} remaining`}
                          </small>
                        </span>
                      </GlassMenuItem>
                    ) : (
                      <GlassMenuSub>
                        <GlassMenuSubTrigger>
                          <IconMoon size={16} />
                          <span>Sleep Timer</span>
                        </GlassMenuSubTrigger>
                        <GlassMenuSubContent sideOffset={12} className="np-glass-menu-content">
                          {SLEEP_PRESETS.map((preset) => (
                            <GlassMenuItem
                              key={preset.label}
                              onSelect={() => startSleepTimer(preset.ms, preset.label)}
                            >
                              {preset.label}
                            </GlassMenuItem>
                          ))}
                          <GlassMenuSeparator />
                          <GlassMenuItem onSelect={startSleepEndOfTrack}>
                            Stop at end of track
                          </GlassMenuItem>
                        </GlassMenuSubContent>
                      </GlassMenuSub>
                    )}

                    <GlassMenuItem
                      disabled={!track}
                      onSelect={() => {
                        if (onDownloadTrack) {
                          onDownloadTrack();
                        } else {
                          showAlert(`Download queued: ${track?.title || "Track"}`);
                        }
                      }}
                    >
                      <IconDownload size={16} />
                      <span>Download to Folder</span>
                    </GlassMenuItem>

                    <GlassMenuItem
                      disabled={!track || isLocalTrack}
                      onSelect={() => {
                        if (onUpgradeQuality) {
                          onUpgradeQuality();
                        } else {
                          showAlert("Audio upgrade requested");
                        }
                      }}
                    >
                      <IconSparkle size={16} />
                      <span className="np-menu-item-text">
                        <span>Upgrade Quality</span>
                        <small>{upgradeSubtitle}</small>
                      </span>
                    </GlassMenuItem>

                    <GlassMenuItem
                      disabled={!track || isLocalTrack}
                      onSelect={() => {
                        if (onOriginalAudio) {
                          onOriginalAudio();
                        } else {
                          showAlert("Switched to original audio");
                        }
                      }}
                    >
                      <IconMusicNote size={16} />
                      <span className="np-menu-item-text">
                        <span>Original Audio</span>
                        <small>{originalSubtitle}</small>
                      </span>
                    </GlassMenuItem>
                  </GlassMenuGroup>

                  <GlassMenuSeparator />

                  <GlassMenuCheckboxItem
                    value="canvas"
                    checked={canvasEnabled}
                    onCheckedChange={() => onToggleCanvas()}
                  >
                    <IconSparkle size={16} />
                    <span>Spotify Canvas</span>
                  </GlassMenuCheckboxItem>

                  <GlassMenuItem
                    onSelect={() => {
                      onClose();
                      onOpenSources();
                    }}
                  >
                    <IconSliders size={16} />
                    <span>Sources &amp; Sync</span>
                  </GlassMenuItem>
                </GlassMenuContent>
              </GlassMenu>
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

        {sideMounted && (
          <ObsidianGlassCard
            className={`np-sheet-right${sideClosing ? " is-closing" : " is-open"}`}
            tint={0.58}
            blur={16}
          >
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
                onClick={closeSidePanel}
                title="Collapse panel"
                aria-label="Collapse panel"
                className="np-side-close-btn"
              >
                <IconClose size={15} />
              </ObsidianGlassButton>
            </div>

            <div className="np-side-content" key={sideTab}>
              <div className="np-tab-morph">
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
            </div>
          </ObsidianGlassCard>
        )}
      </div>
    </div>
  );
}
