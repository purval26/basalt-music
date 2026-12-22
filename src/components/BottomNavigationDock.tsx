import React, { useEffect, useMemo, useRef, useState } from "react";
import { IconHome, IconLibrary, IconNext, IconPause, IconPlay, IconSearch, IconUser } from "../Icons";
import { TrackArt } from "../TrackArt";
import { GlassLayer, type GlassOptics } from "./liquid-glass/glass-layer";
import { GlassLens } from "./liquid-glass/glass-lens";
import { useGlassMode } from "./liquid-glass/ObsidianGlass";

export type NavId = "home" | "search" | "library" | "profile" | "audio" | "sources";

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

const DOCK_GLASS_OPTICS: GlassOptics = {
  bendMode: "radial",
  borderColor: "#ffffff",
  borderAlpha: 0.35,
  borderWidth: 0.95,
  outlineColor: "#000000",
  outlineAlpha: 0.22,
  outlineWidth: 0.2,
  frostMix: 1,
  frostEdge: 1,
  saturation: 1.6,
  refraction: 1.1,
  bendDepth: 0.72,
  bendCurve: 11,
  dispersion: 0.04,
  magnify: 0,
  light: 0.25,
  cursorLight: true,
  shadow: 0,
  dark: {
    tintColor: "#141418",
    tint: 0.50,
    borderColor: "#ffffff",
    borderAlpha: 0.38,
    outlineColor: "#000000",
    outlineAlpha: 0.24,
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

  const dockRowRef = useRef<HTMLDivElement | null>(null);
  const playerCapsuleRef = useRef<HTMLDivElement | null>(null);
  const [dockWidth, setDockWidth] = useState(552);
  const [beatPalette, setBeatPalette] = useState<[string, string, string]>([
    "#ff4fd8",
    "#5e7cff",
    "#2de2e6",
  ]);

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

  // Extract a vibrant 3-stop palette from the track artwork (falls back to harmonic colors)
  useEffect(() => {
    if (!artworkUrl) {
      setBeatPalette(["#ff4fd8", "#5e7cff", "#2de2e6"]);
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      try {
        const size = 12;
        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return;
        ctx.drawImage(img, 0, 0, size, size);
        const { data } = ctx.getImageData(0, 0, size, size);
        const buckets: Array<{ r: number; g: number; b: number; sat: number }> = [];
        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const max = Math.max(r, g, b);
          const min = Math.min(r, g, b);
          const sat = max === 0 ? 0 : (max - min) / max;
          if (max > 48 && sat > 0.18) {
            buckets.push({ r, g, b, sat });
          }
        }
        buckets.sort((a, b) => b.sat - a.sat);
        if (buckets.length >= 3) {
          const boost = (c: { r: number; g: number; b: number }) => {
            const max = Math.max(c.r, c.g, c.b, 1);
            const scale = Math.min(1.35, 245 / max);
            return `rgb(${Math.round(c.r * scale)}, ${Math.round(c.g * scale)}, ${Math.round(c.b * scale)})`;
          };
          const c1 = boost(buckets[0]);
          const c2 = boost(buckets[Math.floor(buckets.length / 3)]);
          const c3 = boost(buckets[Math.floor((buckets.length * 2) / 3)]);
          setBeatPalette([c1, c2, c3]);
        }
      } catch {
        // Cross-origin tainted canvas: keep vibrant fallback palette.
      }
    };
    img.src = artworkUrl;
    return () => {
      cancelled = true;
    };
  }, [artworkUrl]);

  // Drive smooth GPU-composited 3-side beat glow via CSS custom properties (no re-renders)
  useEffect(() => {
    const el = playerCapsuleRef.current;
    if (!el || !hasTrack || !isPlaying) {
      if (el) {
        el.style.setProperty("--dock-beat", "0");
      }
      return;
    }
    let raf = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const t = (now - start) / 1000;
      const kick = Math.pow(Math.max(0, Math.sin(t * 6.08)), 6);
      const mid = 0.5 + 0.5 * Math.sin(t * 2.45 + 0.9);
      const shimmer = 0.5 + 0.5 * Math.sin(t * 9.3 + 1.7);
      const beat = Math.min(1, 0.34 + kick * 0.46 + mid * 0.14 + shimmer * 0.06);
      const angle = (t * 48 + kick * 22) % 360;
      el.style.setProperty("--dock-beat", beat.toFixed(3));
      el.style.setProperty("--dock-glow-angle", `${angle.toFixed(1)}deg`);
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [hasTrack, isPlaying]);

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

  // Keep live refraction briefly while capsules are actively morphing width
  const [isMorphing, setIsMorphing] = useState(false);
  const prevStateRef = useRef(navState);
  useEffect(() => {
    if (prevStateRef.current !== navState) {
      prevStateRef.current = navState;
      setIsMorphing(true);
      const t = window.setTimeout(() => setIsMorphing(false), 480);
      return () => window.clearTimeout(t);
    }
  }, [navState]);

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

  return (
    <div className="obsidian-nav-dock-wrap" role="region" aria-label="Navigation and mini player dock">
      <div
        ref={dockRowRef}
        className="obsidian-nav-dock"
        style={{ gap: `${currentGap}px` }}
      >
        {/* ── TABS PILL / CIRCLE (powered by real bilalgursen/liquid-glass GlassLens) ── */}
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
              tint={0.50}
              blur={4}
              live={isMorphing}
              swell={false}
              optics={DOCK_GLASS_OPTICS}
            />
          )}

          {/* Expanded tabs bar: GlassLens sits as FIRST child of relative isolate tablist */}
          <div
            className={`dock-tabs-expanded${tabsIsCircle ? " is-hidden" : ""}`}
            aria-hidden={tabsIsCircle}
          >
            <div
              role="tablist"
              aria-label="Primary navigation"
              aria-orientation="horizontal"
              className="relative isolate flex h-full w-full items-center gap-1 rounded-full"
            >
              <GlassLens
                value={effectiveRoute}
                orientation="horizontal"
                disabled={!isLiquidGlass || tabsIsCircle}
              />

              {NAV_ITEMS.map((item) => {
                const Icon = item.Icon;
                const isActive = item.id === effectiveRoute;

                return (
                  <button
                    key={item.id}
                    type="button"
                    role="tab"
                    aria-selected={isActive}
                    aria-label={item.title}
                    title={item.title}
                    onClick={() => onSelectNav(item.id)}
                    className={`relative inline-flex h-full flex-1 min-w-0 cursor-pointer items-center justify-center rounded-full font-semibold whitespace-nowrap outline-none select-none focus-visible:ring-2 focus-visible:ring-[#3291FF] [&_svg]:shrink-0 ${
                      isActive
                        ? "text-[#F0EBE1] [[data-glass-traveling]_&]:text-neutral-400"
                        : "text-neutral-400 hover:text-white"
                    }`}
                  >
                    {isActive && (
                      <span
                        aria-hidden="true"
                        data-glass-highlight=""
                        className="absolute inset-0 rounded-full bg-white/15 dark:bg-neutral-700/85 [[data-glass-moving]_&]:opacity-0"
                      />
                    )}
                    <span className="relative z-20 inline-flex items-center justify-center gap-1.5">
                      <Icon size={22} strokeWidth={isActive ? 2.15 : 1.75} />
                      {showTabLabels && (
                        <span className="text-[13px] font-bold tracking-tight">
                          {item.title}
                        </span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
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
          ref={playerCapsuleRef}
          data-dock-player-pill="true"
          data-glass-host={isLiquidGlass && playerWidth > 0 ? "" : undefined}
          className={`dock-capsule dock-player-capsule rounded-full${playerIsExpanded ? " is-expanded" : " is-circle"}${isLiquidGlass ? " is-webgl-glass" : ""}${hasTrack && isPlaying ? " is-beat-active" : ""}`}
          style={{
            width: `${playerWidth}px`,
            opacity: playerWidth === 0 ? 0 : 1,
            pointerEvents: playerWidth === 0 ? "none" : "auto",
            ["--dock-c1" as string]: beatPalette[0],
            ["--dock-c2" as string]: beatPalette[1],
            ["--dock-c3" as string]: beatPalette[2],
          }}
          role="button"
          tabIndex={playerWidth > 0 ? 0 : -1}
          aria-hidden={playerWidth === 0}
          aria-label={playerIsExpanded ? "Open full-screen Now Playing" : "Expand mini player"}
          title={playerIsExpanded ? "Open full-screen Now Playing" : "Expand mini player"}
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
          {hasTrack && playerWidth > 0 && (
            <span className="dock-beat-glow" aria-hidden="true" />
          )}
          {isLiquidGlass && playerWidth > 0 && (
            <GlassLayer
              material="clear"
              tint={0.50}
              blur={4}
              live={isMorphing}
              swell={false}
              optics={DOCK_GLASS_OPTICS}
            />
          )}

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
                title={title || "Obsidian"}
                className="dock-circle-art-media"
                placeholderClassName="dock-circle-art-placeholder"
                enableRichTransition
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
      </div>
    </div>
  );
}
