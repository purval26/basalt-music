import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { IconHome, IconLibrary, IconNext, IconPause, IconPlay, IconSearch, IconUser } from "../Icons";
import { TrackArt } from "../TrackArt";
import { GlassLayer, type GlassOptics } from "./liquid-glass/glass-layer";
import { useGlassMode } from "./liquid-glass/ObsidianGlass";

const DOCK_GLASS_OPTICS: GlassOptics = {
  bendMode: "radial",
  borderColor: "#ffffff",
  borderAlpha: 0.28,
  borderWidth: 0.95,
  outlineColor: "#000000",
  outlineAlpha: 0.22,
  outlineWidth: 0.2,
  frostMix: 1,
  frostEdge: 1,
  saturation: 1.5,
  refraction: 1,
  bendDepth: 0.72,
  bendCurve: 11,
  dispersion: 0,
  magnify: 0,
  light: 0.25,
  cursorLight: true,
  shadow: 0,
  dark: {
    tintColor: "#0c0c10",
    tint: 0.56,
    borderColor: "#ffffff",
    borderAlpha: 0.34,
    outlineColor: "#000000",
    outlineAlpha: 0.22,
  },
};

export type NavId = "home" | "search" | "library" | "profile" | "audio" | "sources";

export interface DockNavItem {
  id: "home" | "search" | "library" | "profile";
  title: string;
  Icon: React.ComponentType<{ size?: number; className?: string }>;
}

const NAV_ITEMS: DockNavItem[] = [
  { id: "home", title: "Home", Icon: IconHome },
  { id: "search", title: "Search", Icon: IconSearch },
  { id: "library", title: "Library", Icon: IconLibrary },
  { id: "profile", title: "Profile", Icon: IconUser },
];

const MINI_PLAYER_RING_STEPS = 240;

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
  onExpandFullPlayer,
  isMusicExpanded,
  onMusicExpandedChange,
}: BottomNavigationDockProps) {
  const glassMode = useGlassMode();
  const isLiquidGlass = glassMode === "liquid_glass";

  const effectiveRoute: "home" | "search" | "library" | "profile" = useMemo(() => {
    if (activeNav === "audio" || activeNav === "sources") return "profile";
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

  // Liquid Selection Pill physics state
  const pillRef = useRef<HTMLDivElement | null>(null);
  const [pillPos, setPillPos] = useState(selectedIndex);
  const [isDragging, setIsDragging] = useState(false);
  const [liquidPresence, setLiquidPresence] = useState(0);
  const [stretch, setStretch] = useState(0);

  const dragStateRef = useRef<{
    active: boolean;
    pointerId: number;
    startX: number;
    startIndex: number;
    hasDragged: boolean;
    lastX: number;
    lastT: number;
    velocityX: number;
  } | null>(null);

  const animRef = useRef<number | null>(null);
  const posRef = useRef(selectedIndex);
  const velRef = useRef(0);
  const targetRef = useRef(selectedIndex);
  const presenceRef = useRef(0);

  const stopAnim = useCallback(() => {
    if (animRef.current !== null) {
      cancelAnimationFrame(animRef.current);
      animRef.current = null;
    }
  }, []);

  const animatePillTo = useCallback(
    (target: number, initialVel = 0) => {
      stopAnim();
      targetRef.current = target;
      velRef.current = initialVel;
      presenceRef.current = Math.max(presenceRef.current, 0.85);
      let lastTime = performance.now();

      const step = (now: number) => {
        const dt = Math.min(0.04, Math.max(0.001, (now - lastTime) / 1000));
        lastTime = now;

        const stiffness = 260;
        const damping = 22;
        const x = posRef.current - targetRef.current;
        const acc = -stiffness * x - damping * velRef.current;
        velRef.current += acc * dt;
        posRef.current += velRef.current * dt;

        // Smooth decay for liquid presence & stretch
        presenceRef.current = Math.max(0, presenceRef.current - dt * 2.8);
        const dynamicStretch = Math.max(-0.18, Math.min(0.18, velRef.current * 0.028));

        setPillPos(posRef.current);
        setLiquidPresence(presenceRef.current);
        setStretch(Math.abs(dynamicStretch));

        const settled = Math.abs(x) < 0.003 && Math.abs(velRef.current) < 0.01 && presenceRef.current < 0.01;
        if (settled) {
          posRef.current = targetRef.current;
          velRef.current = 0;
          presenceRef.current = 0;
          setPillPos(targetRef.current);
          setLiquidPresence(0);
          setStretch(0);
          animRef.current = null;
          return;
        }
        animRef.current = requestAnimationFrame(step);
      };

      animRef.current = requestAnimationFrame(step);
    },
    [stopAnim]
  );

  useEffect(() => {
    if (!isDragging && Math.abs(targetRef.current - selectedIndex) > 0.01) {
      animatePillTo(selectedIndex);
    }
  }, [selectedIndex, isDragging, animatePillTo]);

  useEffect(() => stopAnim, [stopAnim]);

  const handleTabsPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (navState === "PLAYER_EXPANDED") return;
    const el = pillRef.current;
    if (!el) return;
    el.setPointerCapture(e.pointerId);
    stopAnim();
    dragStateRef.current = {
      active: true,
      pointerId: e.pointerId,
      startX: e.clientX,
      startIndex: posRef.current,
      hasDragged: false,
      lastX: e.clientX,
      lastT: performance.now(),
      velocityX: 0,
    };
  };

  const handleTabsPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragStateRef.current;
    const el = pillRef.current;
    if (!drag || !drag.active || drag.pointerId !== e.pointerId || !el) return;

    const rect = el.getBoundingClientRect();
    const tabWidth = Math.max(1, rect.width / NAV_ITEMS.length);
    const totalDeltaX = e.clientX - drag.startX;

    if (!drag.hasDragged && Math.abs(totalDeltaX) > 6) {
      drag.hasDragged = true;
      setIsDragging(true);
      presenceRef.current = 1;
      setLiquidPresence(1);
    }

    if (drag.hasDragged) {
      const now = performance.now();
      const dt = Math.max(1, now - drag.lastT) / 1000;
      drag.velocityX = (e.clientX - drag.lastX) / dt;
      drag.lastX = e.clientX;
      drag.lastT = now;

      const maxIndex = NAV_ITEMS.length - 1;
      const raw = drag.startIndex + totalDeltaX / tabWidth;
      const clamped =
        raw < 0
          ? Math.max(-0.35, raw * 0.25)
          : raw > maxIndex
            ? maxIndex + Math.min(0.35, (raw - maxIndex) * 0.25)
            : raw;

      posRef.current = clamped;
      setPillPos(clamped);
      const s = Math.max(0, Math.min(0.16, Math.abs(drag.velocityX / tabWidth) * 0.025));
      setStretch(s);
    }
  };

  const handleTabsPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragStateRef.current;
    const el = pillRef.current;
    if (!drag || drag.pointerId !== e.pointerId || !el) return;
    if (el.hasPointerCapture(e.pointerId)) {
      el.releasePointerCapture(e.pointerId);
    }
    dragStateRef.current = null;

    const rect = el.getBoundingClientRect();
    const tabWidth = Math.max(1, rect.width / NAV_ITEMS.length);

    if (!drag.hasDragged) {
      const relX = e.clientX - rect.left;
      const tapIndex = Math.max(0, Math.min(NAV_ITEMS.length - 1, Math.floor(relX / tabWidth)));
      if (tapIndex !== selectedIndex) {
        onSelectNav(NAV_ITEMS[tapIndex].id);
      }
      animatePillTo(tapIndex);
    } else {
      setIsDragging(false);
      const maxIndex = NAV_ITEMS.length - 1;
      const cur = posRef.current;
      const velTabs = drag.velocityX / tabWidth;
      const target =
        drag.velocityX > 600
          ? Math.min(maxIndex, Math.floor(cur) + 1)
          : drag.velocityX < -600
            ? Math.max(0, Math.floor(cur))
            : Math.max(0, Math.min(maxIndex, Math.round(cur)));
      if (target !== selectedIndex) {
        onSelectNav(NAV_ITEMS[target].id);
      }
      animatePillTo(target, velTabs * 0.35);
    }
  };

  // Quantized ring progress (240 steps, exact Android constant)
  const ringStep = quantizeRingStep(positionMs, durationMs);
  const ringFraction = ringStep / MINI_PLAYER_RING_STEPS;
  const ringRadius = 24.5;
  const ringCircumference = 2 * Math.PI * ringRadius;
  const ringDashOffset = ringCircumference * (1 - ringFraction);

  const activeItem = NAV_ITEMS[selectedIndex] ?? NAV_ITEMS[0];
  const otherItems = NAV_ITEMS.filter((item) => item.id !== activeItem.id);

  const showTabs = navState !== "SECONDARY_SCREEN";
  const showPlayer = navState !== "NO_TRACK";
  const tabsIsCircle = navState === "PLAYER_EXPANDED";
  const playerIsExpanded = navState === "PLAYER_EXPANDED" || navState === "SECONDARY_SCREEN";
  const showTabLabels = navState === "NO_TRACK";

  return (
    <div className="obsidian-nav-dock-wrap" role="region" aria-label="Navigation and mini player dock">
      <div
        className={`obsidian-nav-dock${navState === "NO_TRACK" || navState === "SECONDARY_SCREEN" ? " single-capsule" : ""}`}
      >
        {/* ── TABS PILL / CIRCLE ── */}
        {showTabs && (
          <div
            data-glass-host={isLiquidGlass ? "" : undefined}
            className={`dock-capsule dock-tabs-capsule rounded-full${tabsIsCircle ? " is-circle" : " is-expanded"}${isLiquidGlass ? " is-webgl-glass" : ""}`}
            aria-label="Primary navigation"
          >
            {isLiquidGlass && (
              <GlassLayer
                material="clear"
                tint={0.56}
                blur={3}
                live={false}
                swell={false}
                optics={DOCK_GLASS_OPTICS}
              />
            )}
            {/* Expanded tabs mode */}
            <div
              ref={pillRef}
              className={`dock-tabs-expanded${tabsIsCircle ? " is-hidden" : ""}`}
              onPointerDown={handleTabsPointerDown}
              onPointerMove={handleTabsPointerMove}
              onPointerUp={handleTabsPointerUp}
              onPointerCancel={handleTabsPointerUp}
            >
              {/* LiquidSelectionPill */}
              <div
                className="dock-liquid-pill"
                aria-hidden="true"
                style={{
                  width: `${100 / NAV_ITEMS.length}%`,
                  transform: `translate3d(${pillPos * 100}%, 0, 0) scale(${(1 + 0.08 * liquidPresence) * (1 + stretch)}, ${(1 + 0.08 * liquidPresence) * (1 - stretch * 0.65)})`,
                  background: `linear-gradient(180deg, rgba(255,255,255,${(0.13 + 0.07 * liquidPresence).toFixed(3)}) 0%, rgba(255,255,255,${(0.08 + 0.04 * liquidPresence).toFixed(3)}) 100%)`,
                  borderColor: liquidPresence > 0.02 ? `rgba(255,255,255,${(0.24 * liquidPresence).toFixed(3)})` : "transparent",
                  boxShadow: liquidPresence > 0.01 ? `0 4px 14px rgba(0,0,0,${(0.4 * liquidPresence).toFixed(3)})` : "none",
                }}
              />

              {NAV_ITEMS.map((item, idx) => {
                const dist = Math.abs(pillPos - idx);
                const progress = Math.max(0, Math.min(1, 1 - dist));
                const Icon = item.Icon;
                const isActive = idx === selectedIndex;

                return (
                  <button
                    key={item.id}
                    type="button"
                    className={`dock-tab-btn${isActive ? " active" : ""}`}
                    aria-label={item.title}
                    aria-current={isActive ? "page" : undefined}
                    title={item.title}
                    onClick={(e) => {
                      // Prevent double-fire when pointer handlers already handled it
                      e.preventDefault();
                    }}
                  >
                    <span
                      className="dock-tab-inner"
                      style={{
                        transform: `scale(${1 + 0.1 * progress})`,
                      }}
                    >
                      <span
                        className="dock-tab-icon-wrap"
                        style={{
                          color: progress > 0.5 ? "#FFFFFF" : "#8A8A93",
                        }}
                      >
                        <Icon size={22} />
                      </span>
                      {showTabLabels && (
                        <span
                          className="dock-tab-label"
                          style={{
                            opacity: Math.max(0, (progress - 0.35) / 0.65),
                            maxWidth: progress > 0.1 ? 64 : 0,
                          }}
                        >
                          {item.title}
                        </span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>

            {/* Collapsed Tabs Circle (fan of 3 dimmed background icons + active icon on top) */}
            <button
              type="button"
              className={`dock-tabs-circle-btn${tabsIsCircle ? " is-visible" : ""}`}
              aria-label={`Expand navigation (${activeItem.title})`}
              title="Expand navigation tabs"
              onClick={() => onMusicExpandedChange(false)}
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
                <activeItem.Icon size={24} />
              </span>
            </button>
          </div>
        )}

        {/* ── PLAYER CIRCLE / PILL ── */}
        {showPlayer && (
          <div
            data-glass-host={isLiquidGlass ? "" : undefined}
            className={`dock-capsule dock-player-capsule rounded-full${playerIsExpanded ? " is-expanded" : " is-circle"}${isLiquidGlass ? " is-webgl-glass" : ""}`}
            role="button"
            tabIndex={0}
            aria-label={playerIsExpanded ? "Open full-screen Now Playing" : "Expand mini player"}
            title={playerIsExpanded ? "Open full-screen Now Playing" : "Expand mini player"}
            onClick={() => {
              if (playerIsExpanded) {
                onExpandFullPlayer();
              } else {
                onMusicExpandedChange(true);
              }
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                if (playerIsExpanded) onExpandFullPlayer();
                else onMusicExpandedChange(true);
              }
            }}
          >
            {isLiquidGlass && (
              <GlassLayer
                material="clear"
                tint={0.56}
                blur={3}
                live={false}
                swell={false}
                optics={DOCK_GLASS_OPTICS}
              />
            )}
            {/* Circular Progress Ring (shown when collapsed into 58px circle) */}
            <svg
              className={`dock-progress-ring${playerIsExpanded ? " is-hidden" : ""}`}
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
                stroke="rgba(255,255,255,0.16)"
                strokeWidth="3"
              />
              {ringFraction > 0 && (
                <circle
                  cx="29"
                  cy="29"
                  r={ringRadius}
                  fill="none"
                  stroke="#FFFFFF"
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeDasharray={ringCircumference}
                  strokeDashoffset={ringDashOffset}
                  transform="rotate(-90 29 29)"
                />
              )}
            </svg>

            {/* Shared 44×44 Circular Artwork */}
            <div className={`dock-circle-art${playerIsExpanded ? " is-expanded" : ""}`}>
              {canvasEnabled && canvasUrl ? (
                <video className="dock-circle-art-media" src={canvasUrl} autoPlay loop muted playsInline />
              ) : (
                <TrackArt
                  src={artworkUrl}
                  videoId={videoId}
                  title={title || "Obsidian"}
                  className="dock-circle-art-media"
                  placeholderClassName="dock-circle-art-placeholder"
                />
              )}
              {isBuffering && <span className="dock-art-spinner" aria-hidden="true" />}
            </div>

            {/* Expanded Player Title & Controls */}
            <div className={`dock-player-expanded-content${playerIsExpanded ? " is-visible" : ""}`}>
              <span className="dock-player-title">{title || "Now Playing"}</span>
              <div className="dock-player-actions">
                <button
                  type="button"
                  className="dock-circle-play-btn"
                  aria-label={isPlaying ? "Pause" : "Play"}
                  title={isPlaying ? "Pause (Space)" : "Play (Space)"}
                  onClick={(e) => {
                    e.stopPropagation();
                    onPlayPause();
                  }}
                >
                  {isPlaying ? <IconPause size={22} /> : <IconPlay size={22} />}
                </button>
                <button
                  type="button"
                  className="dock-circle-next-btn"
                  aria-label="Next track"
                  title="Next track"
                  onClick={(e) => {
                    e.stopPropagation();
                    onNext();
                  }}
                >
                  <IconNext size={22} />
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
