import React, { useEffect, useMemo, useRef, useState } from "react";
import { IconHome, IconLibrary, IconPlayerPause, IconPlayerPlay, IconSearch, IconUser } from "../Icons";
import { TrackArt } from "../TrackArt";
import { followGlass, GlassLayer, type GlassOptics } from "./liquid-glass/glass-layer";
import { ObsidianGlassTabs, useWebGlGlassEnabled } from "./liquid-glass/ObsidianGlass";
import { ObsidianSkipIcon } from "./ObsidianSkipIcon";
import { PulseLoader } from "./PulseLoader";

export type NavId = "home" | "search" | "library" | "profile" | "audio" | "sources" | "playlist";

export interface DockNavItem {
  id: "home" | "search" | "library" | "profile";
  title: string;
  Icon: React.ComponentType<{ size?: number; className?: string; strokeWidth?: number }>;
}

const NAV_ITEMS: DockNavItem[] = [
  { id: "home", title: "Home", Icon: IconHome },
  { id: "search", title: "Search", Icon: IconSearch },
  { id: "library", title: "Library", Icon: IconLibrary },
  { id: "profile", title: "Profile", Icon: IconUser },
];

const MINI_PLAYER_RING_STEPS = 240;
const DOCK_GAP_PX = 10;
const CIRCLE_SIZE_PX = 58;

// Exact GlassMenu / GlassPopup surface optics (glass-popup.tsx SURFACE_CARD)
const DOCK_LIQUID_GLASS_OPTICS: GlassOptics = {
  bendMode: "radial",
  refraction: 1,
  bendDepth: 0.7,
  bendCurve: 12,
  dispersion: 0,
  magnify: 0,
  light: 0,
  cursorLight: false,
  frostMix: 0.89,
  frostEdge: 1.15,
  saturation: 1.5,
  borderColor: "#000000",
  borderAlpha: 0.08,
  borderWidth: 0.3,
  shadow: 1,
  dark: {
    tint: 0.6,
    tintColor: "#000000",
    borderColor: "#ffffff",
    borderAlpha: 0.79,
  },
};

function quantizeRingStep(positionMs: number, durationMs: number): number {
  if (durationMs <= 0 || positionMs <= 0) return 0;
  const clamped = Math.min(positionMs, durationMs);
  return Math.max(0, Math.min(MINI_PLAYER_RING_STEPS, Math.floor((clamped * MINI_PLAYER_RING_STEPS) / durationMs)));
}

export interface BottomNavigationDockProps {
  activeNav: NavId;
  onSelectNav: (id: "home" | "search" | "library" | "profile") => void;
  hasTrack: boolean;
  isPlaying: boolean;
  isBuffering?: boolean;
  title: string;
  artworkUrl?: string;
  videoId?: string;
  canvasUrl?: string | null;
  canvasEnabled?: boolean;
  positionMs: number;
  durationMs: number;
  onPlayPause: () => void;
  onNext: () => void;
  onVolumeDelta?: (delta: number) => void;
  onExpandFullPlayer: () => void;
  isMusicExpanded: boolean;
  onMusicExpandedChange: (expanded: boolean) => void;
}

export function BottomNavigationDock({
  activeNav,
  onSelectNav,
  hasTrack,
  isPlaying,
  isBuffering = false,
  title,
  artworkUrl,
  videoId,
  canvasUrl,
  canvasEnabled = false,
  positionMs,
  durationMs,
  onPlayPause,
  onNext,
  onVolumeDelta,
  onExpandFullPlayer,
  isMusicExpanded,
  onMusicExpandedChange,
}: BottomNavigationDockProps) {
  const isLiquidGlass = useWebGlGlassEnabled();

  const dockRowRef = useRef<HTMLDivElement | null>(null);
  const [dockWidth, setDockWidth] = useState(552);
  const [nextPulse, setNextPulse] = useState(0);

  useEffect(() => {
    const el = dockRowRef.current;
    if (!el) return;
    const update = () => {
      const w = el.getBoundingClientRect().width;
      if (w > 0) setDockWidth(w);
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const effectiveRoute: "home" | "search" | "library" | "profile" = useMemo(() => {
    if (activeNav === "audio" || activeNav === "sources") return "profile";
    if (activeNav === "playlist") return "library";
    return activeNav;
  }, [activeNav]);

  const isSecondaryScreen = (activeNav === "audio" || activeNav === "sources") && hasTrack;

  const navState: "NO_TRACK" | "SECONDARY_SCREEN" | "TABS_EXPANDED" | "PLAYER_EXPANDED" = !hasTrack
    ? "NO_TRACK"
    : isSecondaryScreen
      ? "SECONDARY_SCREEN"
      : isMusicExpanded
        ? "PLAYER_EXPANDED"
        : "TABS_EXPANDED";

  const selectedIndex = Math.max(
    0,
    NAV_ITEMS.findIndex((item) => item.id === effectiveRoute)
  );

  // Explicit pixel widths so CSS transitions smoothly morph like Compose animateDp()
  const expandedWidth = Math.max(CIRCLE_SIZE_PX, dockWidth - DOCK_GAP_PX - CIRCLE_SIZE_PX);
  const currentGap = navState === "NO_TRACK" || navState === "SECONDARY_SCREEN" ? 0 : DOCK_GAP_PX;
  const tabsWidth =
    navState === "NO_TRACK"
      ? dockWidth
      : navState === "SECONDARY_SCREEN"
        ? 0
        : navState === "PLAYER_EXPANDED"
          ? CIRCLE_SIZE_PX
          : expandedWidth;
  const playerWidth =
    navState === "NO_TRACK"
      ? 0
      : navState === "SECONDARY_SCREEN"
        ? dockWidth
        : navState === "PLAYER_EXPANDED"
          ? expandedWidth
          : CIRCLE_SIZE_PX;

  // Quantized ring progress (240 steps, exact Android constant)
  const ringStep = quantizeRingStep(positionMs, durationMs);
  const ringFraction = ringStep / MINI_PLAYER_RING_STEPS;
  const ringRadius = 24.5;
  const ringCircumference = 2 * Math.PI * ringRadius;
  const ringDashOffset = ringCircumference * (1 - ringFraction);

  const activeItem = NAV_ITEMS[selectedIndex] ?? NAV_ITEMS[0];
  const otherItems = NAV_ITEMS.filter((item) => item.id !== activeItem.id);

  const tabsIsCircle = navState === "PLAYER_EXPANDED";
  const playerIsExpanded = navState === "PLAYER_EXPANDED" || navState === "SECONDARY_SCREEN";
  const showTabLabels = navState === "NO_TRACK";

  useEffect(() => {
    if (!isLiquidGlass || !dockRowRef.current) return;
    followGlass(dockRowRef.current);
  }, [isLiquidGlass, navState]);

  const dockTabOptions = useMemo(
    () =>
      NAV_ITEMS.map(({ id, title: label, Icon }) => ({
        value: id,
        icon: <Icon size={22} strokeWidth={id === effectiveRoute ? 2.15 : 1.75} />,
        label: showTabLabels ? label : "",
        "aria-label": label,
      })),
    [effectiveRoute, showTabLabels]
  );

  return (
    <div className="obsidian-nav-dock-wrap" role="region" aria-label="Navigation and mini player dock">
      <div
        ref={dockRowRef}
        className="obsidian-nav-dock"
        style={{ gap: `${currentGap}px` }}
      >
        {/* ── TABS PILL / CIRCLE ── */}
        <div
          data-glass-host={isLiquidGlass && tabsWidth > 0 ? "" : undefined}
          className={`dock-capsule dock-tabs-capsule rounded-full${tabsIsCircle ? " is-circle" : " is-expanded"}${isLiquidGlass ? " is-webgl-glass" : ""}`}
          style={{
            width: `${tabsWidth}px`,
            opacity: tabsWidth === 0 ? 0 : 1,
            pointerEvents: tabsWidth === 0 ? "none" : "auto",
          }}
          aria-label="Primary navigation"
          aria-hidden={tabsWidth === 0}
        >
          {isLiquidGlass && tabsWidth > 0 && (
            <GlassLayer
              material="clear"
              tint={0.6}
              blur={10.25}
              live
              swell={false}
              except=".obsidian-nav-dock-wrap, .edge-beat-aura"
              optics={DOCK_LIQUID_GLASS_OPTICS}
            />
          )}
          {/* Expanded tabs bar using ObsidianGlassTabs directly */}
          <div
            className={`dock-tabs-expanded${tabsIsCircle ? " is-hidden" : ""}`}
            aria-hidden={tabsIsCircle}
          >
            <ObsidianGlassTabs<"home" | "search" | "library" | "profile">
              aria-label="Primary navigation"
              size="lg"
              value={effectiveRoute}
              options={dockTabOptions}
              onValueChange={onSelectNav}
              className="dock-obsidian-tabs"
            />
          </div>

          {/* Collapsed Tabs Circle (click to expand tabs back!) */}
          <button
            type="button"
            className={`dock-tabs-circle-btn${tabsIsCircle ? " is-visible" : ""}`}
            aria-label={`Expand navigation (${activeItem.title})`}
            title="Expand navigation tabs"
            onClick={(e) => {
              e.stopPropagation();
              onMusicExpandedChange(false);
            }}
          >
            {otherItems.map((item, index) => {
              const offsetPx = (index - 0.5) * 6;
              const Icon = item.Icon;
              return (
                <span
                  key={item.id}
                  className="dock-fan-icon"
                  aria-hidden="true"
                  style={{
                    transform: `translate(${offsetPx}px, ${offsetPx}px)`,
                  }}
                >
                  <Icon size={16} />
                </span>
              );
            })}
            <span className="dock-fan-active-icon">
              <activeItem.Icon size={24} strokeWidth={2.15} />
            </span>
          </button>
        </div>

        {/* ── PLAYER CIRCLE / PILL ── */}
        <div
          data-dock-player-pill="true"
          data-glass-host={isLiquidGlass && playerWidth > 0 ? "" : undefined}
          className={`dock-capsule dock-player-capsule rounded-full${playerIsExpanded ? " is-expanded" : " is-circle"}${isLiquidGlass ? " is-webgl-glass" : ""}`}
          style={{
            width: `${playerWidth}px`,
            opacity: playerWidth === 0 ? 0 : 1,
            pointerEvents: playerWidth === 0 ? "none" : "auto",
          }}
          role="button"
          tabIndex={playerWidth > 0 ? 0 : -1}
          aria-hidden={playerWidth === 0}
          aria-label={playerIsExpanded ? "Open full-screen Now Playing" : "Expand mini player"}
          title={
            playerIsExpanded
              ? `${title || "Now Playing"} (scroll to adjust volume)`
              : "Expand mini player"
          }
          onWheel={(e) => {
            if (!playerIsExpanded || !onVolumeDelta) return;
            if (Math.abs(e.deltaY) > 0) {
              e.preventDefault();
              onVolumeDelta(e.deltaY < 0 ? 0.05 : -0.05);
            }
          }}
          onClick={() => {
            if (playerWidth === 0) return;
            if (playerIsExpanded) {
              onExpandFullPlayer();
            } else {
              onMusicExpandedChange(true);
            }
          }}
          onKeyDown={(e) => {
            if (playerWidth === 0) return;
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              if (playerIsExpanded) onExpandFullPlayer();
              else onMusicExpandedChange(true);
            }
          }}
        >
          {isLiquidGlass && playerWidth > 0 && (
            <GlassLayer
              material="clear"
              tint={0.6}
              blur={10.25}
              live
              swell={false}
              except=".obsidian-nav-dock-wrap, .edge-beat-aura"
              optics={DOCK_LIQUID_GLASS_OPTICS}
            />
          )}
          <div className="dock-player-clip">
          {/* Circular Progress Ring (shown only when collapsed into 58px circle) */}
          {!playerIsExpanded && (
            <svg
              className="dock-progress-ring"
              width="58"
              height="58"
              viewBox="0 0 58 58"
              aria-hidden="true"
            >
              <circle
                cx="29"
                cy="29"
                r={ringRadius}
                fill="none"
                stroke="rgba(255,255,255,0.20)"
                strokeWidth="3"
              />
              {ringFraction > 0 && (
                <circle
                  cx="29"
                  cy="29"
                  r={ringRadius}
                  fill="none"
                  stroke="#F0EBE1"
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeDasharray={ringCircumference}
                  strokeDashoffset={ringDashOffset}
                  transform="rotate(-90 29 29)"
                />
              )}
            </svg>
          )}

          {/* Shared 44×44 Circular Artwork */}
          <div className={`dock-circle-art${playerIsExpanded ? " is-expanded" : ""}`}>
            {canvasEnabled && canvasUrl ? (
              <video className="dock-circle-art-media" src={canvasUrl} autoPlay loop muted playsInline />
            ) : (
              <TrackArt
                src={artworkUrl}
                videoId={videoId}
                title={title || "Basalt Music"}
                className="dock-circle-art-media"
                placeholderClassName="dock-circle-art-placeholder"
                enableRichTransition
              />
            )}
            {isBuffering && !playerIsExpanded && <span className="dock-art-spinner" aria-hidden="true" />}
          </div>

          {/* Expanded Player Title & Controls (matches BottomNavigationBar.kt) */}
          <div className={`dock-player-expanded-content${playerIsExpanded ? " is-visible" : ""}`}>
            <div className="dock-player-text">
              <span className="dock-player-title">{title || "Now Playing"}</span>
            </div>
            <div className="dock-player-actions">
              <button
                type="button"
                className={`dock-circle-play-btn${isBuffering ? " is-buffering" : ""}`}
                aria-label={isBuffering ? "Buffering" : isPlaying ? "Pause" : "Play"}
                title={isBuffering ? "Buffering…" : isPlaying ? "Pause (Space)" : "Play (Space)"}
                aria-busy={isBuffering || undefined}
                onClick={(e) => {
                  e.stopPropagation();
                  onPlayPause();
                }}
              >
                <span className="dock-play-stack" aria-hidden="true">
                  <span className={`dock-play-icon${isBuffering ? " is-hidden" : ""}`}>
                    <span key={isPlaying ? "pause" : "play"} className="np-play-glyph-morph">
                      {isPlaying ? <IconPlayerPause size={24} /> : <IconPlayerPlay size={24} />}
                    </span>
                  </span>
                  <span className={`dock-play-loader${isBuffering ? " is-visible" : ""}`}>
                    <PulseLoader size={22} color="#0b0c0e" />
                  </span>
                </span>
              </button>
              <button
                type="button"
                className="dock-circle-next-btn"
                aria-label="Next track"
                title="Next track"
                onClick={(e) => {
                  e.stopPropagation();
                  setNextPulse((n) => n + 1);
                  onNext();
                }}
              >
                <ObsidianSkipIcon direction="next" size={23} pulseKey={nextPulse} />
              </button>
            </div>
          </div>
          </div>
        </div>
      </div>
    </div>
  );
}
