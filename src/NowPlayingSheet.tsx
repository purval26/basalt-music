import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  FLUID_MORPH_CURVE,
  clamp01,
  computeCoupledLyricsProgress,
  computeMorphArtworkOffset,
  computeMorphBackdropDimAlpha,
  computeMorphControlsDeckFadeOut,
  computeMorphControlsHandoff,
  computeMorphOpticalGlowAlpha,
  computeMorphSettleDurationMs,
  computeMorphedContainerGeometry,
  evaluateCubicBezier,
  lerpFloat,
  phaseProgress,
  resolveMorphStartRect,
  stepSpring,
  type MiniPlayerEntryMode,
  type MorphRect,
} from "./playerMorph";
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
  ObsidianGlassMenu as GlassMenu,
  ObsidianGlassMenuCheckboxItem as GlassMenuCheckboxItem,
  ObsidianGlassMenuContent as GlassMenuContent,
  ObsidianGlassMenuGroup as GlassMenuGroup,
  ObsidianGlassMenuItem as GlassMenuItem,
  ObsidianGlassMenuLabel as GlassMenuLabel,
  ObsidianGlassMenuSeparator as GlassMenuSeparator,
  ObsidianGlassMenuSub as GlassMenuSub,
  ObsidianGlassMenuSubContent as GlassMenuSubContent,
  ObsidianGlassMenuSubTrigger as GlassMenuSubTrigger,
  ObsidianGlassMenuTrigger as GlassMenuTrigger,
  ObsidianGlassSlider,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";
import { RangeSlider } from "@/components/liquid-glass/controls/RangeSlider";
import { PulseLoader } from "@/components/PulseLoader";
import { StreamInfoPopover, type NerdStatsSnapshot } from "./StreamInfoPopover";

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
  onMoveQueueItem?: (fromIndex: number, toIndex: number) => void;
  onRemoveQueueItem?: (index: number) => void;
  formatTime: (ms: number) => string;
  onDirectSeek: (ms: number) => void;
  isLiked?: boolean;
  onToggleLike?: () => void;
  onAddToPlaylist?: () => void;
  onGoToArtist?: () => void;
  onGoToAlbum?: () => void;
  onStartRadio?: () => void;
  onOpenEqualizer?: () => void;
  onUpgradeQuality?: () => void;
  onOriginalAudio?: () => void;
  onDownloadTrack?: () => void;
  streamNotice?: string | null;
  sleepRemainingSec?: number;
  sleepEndOfTrack?: boolean;
  onSetSleepEndOfTrack?: (enabled: boolean) => void;
  isBuffering?: boolean;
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
  onMoveQueueItem,
  onRemoveQueueItem,
  formatTime,
  onDirectSeek,
  isLiked = false,
  onToggleLike,
  onAddToPlaylist,
  onGoToArtist,
  onGoToAlbum,
  onStartRadio,
  onOpenEqualizer,
  onUpgradeQuality,
  onOriginalAudio,
  onDownloadTrack,
  streamNotice,
  sleepRemainingSec,
  sleepEndOfTrack: sleepEndOfTrackProp = false,
  onSetSleepEndOfTrack,
  isBuffering: isBufferingProp,
}: Props) {
  const [sideTab, setSideTab] = useState<"lyrics" | "queue">("lyrics");
  const [sideOpen, setSideOpen] = useState(true);
  const [showExtraControls, setShowExtraControls] = useState(false);
  const [creditsOpen, setCreditsOpen] = useState(false);
  const [creditsStats, setCreditsStats] = useState<NerdStatsSnapshot | null>(null);
  const lastNonZeroVolumeRef = useRef(volume > 0.01 ? volume : 0.85);
  if (volume > 0.01) lastNonZeroVolumeRef.current = volume;

  useEffect(() => {
    if (!creditsOpen) return;
    void invoke<NerdStatsSnapshot>("get_nerd_stats")
      .then(setCreditsStats)
      .catch(() => setCreditsStats(null));
  }, [creditsOpen, track?.videoId]);

  // 1:1 PlayerMorphController + lyricsAnimProgressState driven by requestAnimationFrame (DOM-ref driven to avoid 60fps React re-renders)
  const [mounted, setMounted] = useState(open);
  const [expansionProgress, setExpansionProgress] = useState(open ? 1 : 0);
  const [isCollapsingToDock, setIsCollapsingToDock] = useState(false);
  const [isLyricsVisible, setIsLyricsVisible] = useState(open);

  const expansionRef = useRef(open ? 1 : 0);
  const expansionRafRef = useRef<number | null>(null);
  const lyricsValRef = useRef(open ? 1 : 0);
  const lyricsVelRef = useRef(0);
  const lyricsRafRef = useRef<number | null>(null);
  const sheetGridRef = useRef<HTMLDivElement | null>(null);
  const sidePanelSlotRef = useRef<HTMLDivElement | null>(null);
  const entryModeRef = useRef<MiniPlayerEntryMode>("PILL_WITH_TABS");
  const startRectRef = useRef<MorphRect>({
    left: 0,
    top: 0,
    right: 320,
    bottom: 58,
    width: 320,
    height: 58,
  });

  const sampleStartRect = (): { rect: MorphRect; mode: MiniPlayerEntryMode } => {
    const vw = window.innerWidth || 1280;
    const vh = window.innerHeight || 800;
    const pill = document.querySelector("[data-dock-player-pill]") as HTMLElement | null;
    const domRect = pill?.getBoundingClientRect();
    const measured: MorphRect | null = domRect
      ? {
          left: domRect.left,
          top: domRect.top,
          right: domRect.right,
          bottom: domRect.bottom,
          width: domRect.width,
          height: domRect.height,
        }
      : null;
    const mode: MiniPlayerEntryMode =
      measured && measured.width <= measured.height * 1.15 ? "CIRCLE" : "PILL_WITH_TABS";
    const resolved = resolveMorphStartRect(measured, mode, vw, vh, vh - 86, 20, 58, 10);
    return { rect: resolved, mode };
  };

  const heroArtRef = useRef<HTMLDivElement | null>(null);
  const artFlipRef = useRef<HTMLDivElement | null>(null);
  const controlsFlipRef = useRef<HTMLDivElement | null>(null);
  const prevLyricsVisibleRef = useRef<boolean | null>(null);
  const prevFlipRectsRef = useRef<{ art: DOMRect; controls: DOMRect } | null>(null);
  const heroTitleRef = useRef<HTMLHeadingElement | null>(null);
  const heroPrevRef = useRef<HTMLButtonElement | null>(null);
  const heroPlayRef = useRef<HTMLButtonElement | null>(null);
  const heroNextRef = useRef<HTMLButtonElement | null>(null);
  const seekDraftRef = useRef<number>(seekValue);
  seekDraftRef.current = seekValue;
  const heroTargetRectRef = useRef<MorphRect>({
    left: 160,
    top: 140,
    right: 560,
    bottom: 540,
    width: 400,
    height: 400,
  });
  const heroTitleTargetRef = useRef<{ left: number; top: number; width: number; height: number }>({
    left: 160,
    top: 566,
    width: 340,
    height: 36,
  });
  const heroPrevTargetRef = useRef<{ cx: number; cy: number }>({ cx: 270, cy: 676 });
  const heroPlayTargetRef = useRef<{ cx: number; cy: number }>({ cx: 360, cy: 676 });
  const heroNextTargetRef = useRef<{ cx: number; cy: number }>({ cx: 450, cy: 676 });

  const sampleHeroTargetRect = () => {
    const el = heroArtRef.current;
    if (el) {
      const r = el.getBoundingClientRect();
      if (r.width > 80 && r.height > 80) {
        heroTargetRectRef.current = {
          left: r.left,
          top: r.top,
          right: r.right,
          bottom: r.bottom,
          width: r.width,
          height: r.height,
        };
      }
    }
    const titleEl = heroTitleRef.current;
    if (titleEl) {
      const tr = titleEl.getBoundingClientRect();
      if (tr.width > 20 && tr.height > 10) {
        heroTitleTargetRef.current = { left: tr.left, top: tr.top, width: tr.width, height: tr.height };
      }
    }
    const prevEl = heroPrevRef.current;
    if (prevEl) {
      const pr = prevEl.getBoundingClientRect();
      if (pr.width > 10) heroPrevTargetRef.current = { cx: pr.left + pr.width * 0.5, cy: pr.top + pr.height * 0.5 };
    }
    const playEl = heroPlayRef.current;
    if (playEl) {
      const plr = playEl.getBoundingClientRect();
      if (plr.width > 10) heroPlayTargetRef.current = { cx: plr.left + plr.width * 0.5, cy: plr.top + plr.height * 0.5 };
    }
    const nextEl = heroNextRef.current;
    if (nextEl) {
      const nr = nextEl.getBoundingClientRect();
      if (nr.width > 10) heroNextTargetRef.current = { cx: nr.left + nr.width * 0.5, cy: nr.top + nr.height * 0.5 };
    }
  };

  useEffect(() => {
    if (expansionRafRef.current) {
      window.cancelAnimationFrame(expansionRafRef.current);
      expansionRafRef.current = null;
    }

    const { rect, mode } = sampleStartRect();
    startRectRef.current = rect;
    if (open) {
      if (expansionRef.current < 0.35) entryModeRef.current = mode;
      setMounted(true);
      setIsCollapsingToDock(false);
      // Sample final hero artwork slot after the sheet mounts into the DOM
      window.requestAnimationFrame(() => sampleHeroTargetRect());
    } else if (!mounted) {
      return;
    } else {
      sampleHeroTargetRect();
      setIsCollapsingToDock(true);
    }

    const startVal = expansionRef.current;
    const targetVal = open ? 1 : 0;
    const durationMs = computeMorphSettleDurationMs(startVal, targetVal);
    if (durationMs <= 0) {
      expansionRef.current = targetVal;
      setExpansionProgress(targetVal);
      if (!open) {
        setMounted(false);
        setIsCollapsingToDock(false);
      }
      return;
    }

    const startTime = performance.now();
    const tick = (now: number) => {
      const t = Math.min(1, Math.max(0, (now - startTime) / durationMs));
      const next = lerpFloat(startVal, targetVal, t);
      expansionRef.current = next;
      setExpansionProgress(next);
      if (t < 1) {
        expansionRafRef.current = window.requestAnimationFrame(tick);
      } else {
        expansionRafRef.current = null;
        if (!open) {
          setMounted(false);
          setIsCollapsingToDock(false);
        }
      }
    };
    expansionRafRef.current = window.requestAnimationFrame(tick);

    return () => {
      if (expansionRafRef.current) {
        window.cancelAnimationFrame(expansionRafRef.current);
        expansionRafRef.current = null;
      }
    };
  }, [open]);

  const applyLyricsDomStyles = (rawProgress: number, expProgress: number) => {
    const p = computeCoupledLyricsProgress(rawProgress, expProgress);
    const slotEl = sidePanelSlotRef.current;
    if (slotEl) {
      slotEl.style.opacity = p.toFixed(3);
      slotEl.style.transform = `translate3d(${((1 - p) * 56).toFixed(1)}px, 0, 0) scale(${lerpFloat(0.92, 1, p).toFixed(3)})`;
    }
  };

  // Exact PlayerScreen.kt lyricsAnimProgressState:
  // - Collapsing to dock: tween(100ms, FastOutSlowInEasing)
  // - Standard open/close: spring(dampingRatio = 0.98, stiffness = 600)
  const effectiveLyricsOpen = sideOpen && !isCollapsingToDock && open;
  useEffect(() => {
    if (lyricsRafRef.current) {
      window.cancelAnimationFrame(lyricsRafRef.current);
      lyricsRafRef.current = null;
    }
    const target = effectiveLyricsOpen ? 1 : 0;
    const syncVisibility = (val: number) => {
      const nextVisible = effectiveLyricsOpen || (val > 0.005 && expansionRef.current > 0.78);
      setIsLyricsVisible((prev) => (prev === nextVisible ? prev : nextVisible));
    };

    if (effectiveLyricsOpen) {
      syncVisibility(lyricsValRef.current);
    }

    if (isCollapsingToDock) {
      const startVal = lyricsValRef.current;
      const startTime = performance.now();
      const tick = (now: number) => {
        const t = Math.min(1, (now - startTime) / 100);
        const eased = evaluateCubicBezier({ x1: 0.4, y1: 0.0, x2: 0.2, y2: 1.0 }, t);
        const next = lerpFloat(startVal, target, eased);
        lyricsValRef.current = next;
        lyricsVelRef.current = 0;
        applyLyricsDomStyles(next, expansionRef.current);
        syncVisibility(next);
        if (t < 1) {
          lyricsRafRef.current = window.requestAnimationFrame(tick);
        } else {
          lyricsRafRef.current = null;
        }
      };
      lyricsRafRef.current = window.requestAnimationFrame(tick);
      return;
    }

    let lastNow = performance.now();
    const tick = (now: number) => {
      const dt = (now - lastNow) / 1000;
      lastNow = now;
      const res = stepSpring(lyricsValRef.current, lyricsVelRef.current, target, 0.98, 600, dt);
      lyricsValRef.current = res.value;
      lyricsVelRef.current = res.velocity;
      applyLyricsDomStyles(res.value, expansionRef.current);
      if (res.settled || res.value <= 0.005) {
        syncVisibility(res.value);
      }
      if (!res.settled) {
        lyricsRafRef.current = window.requestAnimationFrame(tick);
      } else {
        lyricsRafRef.current = null;
      }
    };
    lyricsRafRef.current = window.requestAnimationFrame(tick);

    return () => {
      if (lyricsRafRef.current) {
        window.cancelAnimationFrame(lyricsRafRef.current);
        lyricsRafRef.current = null;
      }
    };
  }, [effectiveLyricsOpen, isCollapsingToDock]);

  const openSidePanel = (target: "lyrics" | "queue") => {
    setSideTab(target);
    setSideOpen(true);
  };

  const closeSidePanel = () => {
    setSideOpen(false);
  };

  // Sleep Timer state (backend-persisted duration + App-lifted end-of-track)
  const [sleepEndAt, setSleepEndAt] = useState<number | null>(null);
  const [sleepRemainingMs, setSleepRemainingMs] = useState(0);
  const [alertMessage, setAlertMessage] = useState<string | null>(null);
  const alertTimerRef = useRef<number | null>(null);
  const sleepEndOfTrack = sleepEndOfTrackProp;

  const showAlert = (msg: string) => {
    setAlertMessage(msg);
    if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
    alertTimerRef.current = window.setTimeout(() => setAlertMessage(null), 2400);
  };

  useEffect(() => {
    if (streamNotice) {
      showAlert(streamNotice);
    }
  }, [streamNotice]);

  useEffect(() => {
    return () => {
      if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
    };
  }, []);

  // Keyboard shortcuts while Now Playing is open
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (e.key === "Escape") {
        if (creditsOpen) setCreditsOpen(false);
        else onClose();
      } else if (e.key.toLowerCase() === "l" && !e.ctrlKey && !e.metaKey) {
        e.preventDefault();
        setSideTab("lyrics");
        setSideOpen((prev) => (sideTab === "lyrics" ? !prev : true));
      } else if (e.key.toLowerCase() === "q" && !e.ctrlKey && !e.metaKey) {
        e.preventDefault();
        setSideTab("queue");
        setSideOpen((prev) => (sideTab === "queue" ? !prev : true));
      } else if (e.key.toLowerCase() === "m" && !e.ctrlKey && !e.metaKey) {
        e.preventDefault();
        onVolumeChange(volume > 0.001 ? 0 : lastNonZeroVolumeRef.current);
      } else if (e.key === "ArrowRight" && !e.ctrlKey && !e.metaKey && durationMs > 0) {
        e.preventDefault();
        onDirectSeek(Math.min(durationMs, seekDraftRef.current + 5000));
      } else if (e.key === "ArrowLeft" && !e.ctrlKey && !e.metaKey && durationMs > 0) {
        e.preventDefault();
        onDirectSeek(Math.max(0, seekDraftRef.current - 5000));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, creditsOpen, onClose, sideTab, volume, onVolumeChange, durationMs, onDirectSeek]);

  // Local countdown mirror for immediate UI feedback (Rust backend handles actual pause even when closed)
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
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [sleepEndAt]);

  // Sync coupled side-panel DOM styles whenever expansionProgress or visibility changes
  useLayoutEffect(() => {
    if (!mounted) return;
    applyLyricsDomStyles(lyricsValRef.current, expansionProgress);
  }, [mounted, isLyricsVisible, expansionProgress]);

  // Smooth FLIP transition for Artwork (scale down/up) and Controls (right <-> below artwork)
  useLayoutEffect(() => {
    const artEl = artFlipRef.current;
    const ctrlEl = controlsFlipRef.current;
    if (!mounted || !artEl || !ctrlEl) {
      prevLyricsVisibleRef.current = null;
      prevFlipRectsRef.current = null;
      return;
    }
    const nextArt = artEl.getBoundingClientRect();
    const nextCtrl = ctrlEl.getBoundingClientRect();
    const prevVis = prevLyricsVisibleRef.current;
    const prevRects = prevFlipRectsRef.current;
    prevLyricsVisibleRef.current = isLyricsVisible;

    if (
      prevVis !== null &&
      prevVis !== isLyricsVisible &&
      prevRects &&
      expansionProgress > 0.85 &&
      !isCollapsingToDock &&
      nextArt.width > 40 &&
      nextCtrl.width > 40
    ) {
      const animateFlip = (el: HTMLElement, from: DOMRect, to: DOMRect) => {
        const dx = from.left - to.left;
        const dy = from.top - to.top;
        const sx = from.width / to.width;
        const sy = from.height / to.height;
        el.style.transition = "none";
        el.style.transformOrigin = "top left";
        el.style.transform = `translate3d(${dx.toFixed(1)}px, ${dy.toFixed(1)}px, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
        void el.offsetWidth;
        el.style.transition = "transform 460ms cubic-bezier(0.22, 1, 0.36, 1)";
        el.style.transform = "translate3d(0, 0, 0) scale(1, 1)";
      };
      animateFlip(artEl, prevRects.art, nextArt);
      animateFlip(ctrlEl, prevRects.controls, nextCtrl);
    }

    prevFlipRectsRef.current = { art: nextArt, controls: nextCtrl };
  }, [mounted, isLyricsVisible, expansionProgress, isCollapsingToDock]);

  if (!mounted) return null;

  const effectiveSleepRemainingMs =
    sleepRemainingMs > 0 ? sleepRemainingMs : Math.max(0, (sleepRemainingSec ?? 0) * 1000);
  const sleepTimerActive = effectiveSleepRemainingMs > 0 || sleepEndOfTrack;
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
  const remainingMs = durationMs > 0 ? Math.max(0, durationMs - seekValue) : 0;
  const isBuffering = Boolean(isBufferingProp) || state === "loading" || state === "buffering";
  const qualityLabel = providerBadge || "Standard";

  const handleToggleSide = (target: "lyrics" | "queue") => {
    if (sideOpen && sideTab === target) {
      closeSidePanel();
    } else {
      openSidePanel(target);
    }
  };

  const startSleepTimer = (ms: number, label: string) => {
    onSetSleepEndOfTrack?.(false);
    setSleepEndAt(Date.now() + ms);
    const minutes = Math.max(1, Math.round(ms / 60_000));
    void invoke("set_sleep_timer", { minutes }).catch(() => {});
    showAlert(`Sleep timer set for ${label}`);
  };

  const startSleepEndOfTrack = () => {
    setSleepEndAt(null);
    onSetSleepEndOfTrack?.(true);
    void invoke("set_sleep_timer", { minutes: 0 }).catch(() => {});
    showAlert("Will stop at end of track");
  };

  const cancelSleepTimer = () => {
    setSleepEndAt(null);
    onSetSleepEndOfTrack?.(false);
    setSleepRemainingMs(0);
    void invoke("set_sleep_timer", { minutes: 0 }).catch(() => {});
    showAlert("Sleep timer canceled");
  };

  // Exact PlayerMorphState.kt derived geometry & phase opacities
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 800;
  const containerGeo = computeMorphedContainerGeometry(
    startRectRef.current,
    entryModeRef.current,
    vw,
    vh,
    expansionProgress,
  );
  const backdropDimAlpha = computeMorphBackdropDimAlpha(expansionProgress);
  const opticalGlowAlpha = computeMorphOpticalGlowAlpha(expansionProgress);
  const axisP = evaluateCubicBezier(FLUID_MORPH_CURVE, expansionProgress);
  const controlsHandoff = computeMorphControlsHandoff(expansionProgress);
  const backdropAlpha = evaluateCubicBezier(
    FLUID_MORPH_CURVE,
    phaseProgress(expansionProgress, 0.0, 0.55),
  );
  const lyricsProgress = computeCoupledLyricsProgress(lyricsValRef.current, expansionProgress);

  // Shared-element artwork flight layer (PlayerScreen.kt:11869-11904)
  const isArtFlying = expansionProgress < 0.995;
  const isCircleEntry = entryModeRef.current === "CIRCLE";
  const startMarginX = isCircleEntry ? 7 : 6;
  const startMarginY = 7;
  const startArtSize = 44;
  const targetArt = heroTargetRectRef.current;
  const curvedArtPos = computeMorphArtworkOffset(
    startRectRef.current.left + startMarginX,
    startRectRef.current.top + startMarginY,
    targetArt.left,
    targetArt.top,
    expansionProgress,
    isCircleEntry,
    42,
  );
  const flyingArtW = lerpFloat(startArtSize, targetArt.width, axisP);
  const flyingArtH = lerpFloat(startArtSize, targetArt.height, axisP);
  const flyingArtRadius = lerpFloat(startArtSize * 0.5, 26, axisP);

  // Shared-element title & transport flight layers (UnifiedPlayerOverlay.kt:565-820)
  const isControlsFlying = expansionProgress < 0.97;
  const sr = startRectRef.current;
  const handoffOut = computeMorphControlsDeckFadeOut(expansionProgress);
  const targetTitle = heroTitleTargetRef.current;
  const targetPrev = heroPrevTargetRef.current;
  const targetPlay = heroPlayTargetRef.current;
  const targetNext = heroNextTargetRef.current;

  const titleP = isCircleEntry ? phaseProgress(expansionProgress, 0.2, 0.78) : expansionProgress;
  const titleEased = evaluateCubicBezier(FLUID_MORPH_CURVE, titleP);
  const flyingTitleScale = isCircleEntry
    ? lerpFloat(0.84, 1, titleEased)
    : lerpFloat(14 / 28, 1, titleEased);
  const flyingTitleAlpha = isCircleEntry
    ? phaseProgress(titleP, 0, 0.72) * handoffOut
    : handoffOut;
  const flyingTitleX = isCircleEntry
    ? targetTitle.left
    : lerpFloat(sr.left + 58, targetTitle.left, titleEased);
  const flyingTitleY = isCircleEntry
    ? lerpFloat(targetTitle.top + 26, targetTitle.top, titleEased)
    : lerpFloat(sr.top + sr.height * 0.5 - targetTitle.height * 0.5, targetTitle.top, titleEased);

  const ctrlP = isCircleEntry ? phaseProgress(expansionProgress, 0.16, 0.88) : expansionProgress;
  const ctrlEased = evaluateCubicBezier(FLUID_MORPH_CURVE, ctrlP);
  const bubbleCx = containerGeo.left + containerGeo.width * 0.5;
  const playOriginCy = lerpFloat(containerGeo.top + containerGeo.height * 0.5, targetPlay.cy, 0.36);
  const playArc = Math.sin(Math.PI * clamp01(ctrlP));
  const flyingPlayCx = isCircleEntry
    ? lerpFloat(bubbleCx, targetPlay.cx, ctrlEased)
    : lerpFloat(sr.right - 90, targetPlay.cx, ctrlEased);
  const flyingPlayCy = (isCircleEntry
    ? lerpFloat(playOriginCy, targetPlay.cy, ctrlEased)
    : lerpFloat(sr.top + sr.height * 0.5, targetPlay.cy, ctrlEased)) - playArc * 10;
  const flyingPlayScale = isCircleEntry
    ? lerpFloat(0.38, 1, ctrlEased) + 0.045 * playArc
    : lerpFloat(44 / 72, 1, ctrlEased);
  const flyingPlayAlpha = isCircleEntry
    ? phaseProgress(ctrlP, 0, 0.48) * handoffOut
    : handoffOut;

  const wingP = isCircleEntry ? phaseProgress(expansionProgress, 0.24, 0.94) : expansionProgress;
  const wingEased = evaluateCubicBezier(FLUID_MORPH_CURVE, wingP);
  const wingArc = Math.sin(Math.PI * clamp01(wingP)) * 8;
  const playLiveX = lerpFloat(bubbleCx, targetPlay.cx, ctrlEased);
  const playLiveY = lerpFloat(playOriginCy, targetPlay.cy, ctrlEased);
  const flyingWingScale = isCircleEntry
    ? lerpFloat(0.42, 1, wingEased)
    : lerpFloat(36 / 48, 1, wingEased);
  const flyingWingAlpha = isCircleEntry
    ? phaseProgress(wingP, 0, 0.52) * handoffOut
    : handoffOut;
  const flyingPrevCx = isCircleEntry
    ? lerpFloat(playLiveX - 26, targetPrev.cx, wingEased)
    : lerpFloat(sr.right - 134, targetPrev.cx, wingEased);
  const flyingPrevCy = (isCircleEntry
    ? lerpFloat(playLiveY, targetPrev.cy, wingEased)
    : lerpFloat(sr.top + sr.height * 0.5, targetPrev.cy, wingEased)) - wingArc;
  const flyingNextCx = isCircleEntry
    ? lerpFloat(playLiveX + 26, targetNext.cx, wingEased)
    : lerpFloat(sr.right - 34, targetNext.cx, wingEased);
  const flyingNextCy = (isCircleEntry
    ? lerpFloat(playLiveY, targetNext.cy, wingEased)
    : lerpFloat(sr.top + sr.height * 0.5, targetNext.cy, wingEased)) - wingArc;

  return (
    <>
      {/* Continuous atmospheric dimming matching computeMorphBackdropDimAlpha */}
      <div
        className="np-morph-dim"
        aria-hidden="true"
        style={{
          opacity: backdropDimAlpha,
          pointerEvents: open ? "auto" : "none",
        }}
      />
      <div
        className="np-sheet"
        style={{
          left: `${containerGeo.left.toFixed(1)}px`,
          top: `${containerGeo.top.toFixed(1)}px`,
          width: `${containerGeo.width.toFixed(1)}px`,
          height: `${containerGeo.height.toFixed(1)}px`,
          borderRadius: `${containerGeo.cornerRadiusPx.toFixed(1)}px`,
          boxShadow:
            opticalGlowAlpha > 0.01
              ? `0 0 ${Math.round(32 * opticalGlowAlpha)}px rgba(255, 255, 255, ${(0.22 * opticalGlowAlpha).toFixed(3)}), inset 0 0 0 1px rgba(255, 255, 255, ${(0.38 * opticalGlowAlpha).toFixed(3)})`
              : undefined,
          pointerEvents: expansionProgress > 0.15 ? "auto" : "none",
        }}
        role="dialog"
        aria-modal="true"
        aria-label="Now Playing"
      >
      {/* Keep full-viewport inner layout stationary inside the clipping container */}
      <div
        className="np-sheet-inner"
        style={{
          left: `${(-containerGeo.left).toFixed(1)}px`,
          top: `${(-containerGeo.top).toFixed(1)}px`,
          width: `${vw}px`,
          height: `${vh}px`,
        }}
      >
      {/* Dynamic colored fluid-warp gradient background (FluidWarpBackground.kt / DynamicBackgroundRenderer.kt) */}
      <div className="np-sheet-backdrop" aria-hidden="true" style={{ opacity: backdropAlpha }}>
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
      <div className="np-sheet-topbar" style={{ opacity: controlsHandoff }}>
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
          {onToggleLike ? (
            <ObsidianGlassButton
              size="md"
              variant="clear"
              onClick={() => {
                const title = track?.title || "Track";
                showAlert(
                  isLiked
                    ? `Removed "${title}" from Liked Songs`
                    : `Added "${title}" to Liked Songs`
                );
                onToggleLike();
              }}
              title={isLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
              aria-label={isLiked ? "Unlike" : "Like"}
              className="np-circle-glass-btn"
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

      {/* Main Desktop Stage: artwork left + controls right when closed; stacked left + glass panel right when open */}
      <div
        ref={sheetGridRef}
        className={`np-sheet-grid${isLyricsVisible ? " with-side" : " hero-only"}`}
      >
        <div className="np-sheet-left">
          <div ref={artFlipRef} className="np-hero-art-flip">
            <div
              ref={heroArtRef}
            className={`np-hero-art-box${state === "playing" ? " playing" : ""}${
              canvasEnabled && canvasUrl ? " is-canvas" : ""
            }`}
            style={{ opacity: isArtFlying ? 0 : 1 }}
          >
            {canvasEnabled && canvasUrl ? (
              <video className="np-hero-media" src={canvasUrl} autoPlay loop muted playsInline />
            ) : (
              <TrackArt
                src={track?.thumbnailUrl}
                videoId={track?.videoId}
                title={track?.title || "Obsidian"}
                artist={track?.artist}
                tier="player"
                className={`np-hero-media${isYtLetterbox ? " is-yt-crop" : ""}`}
                placeholderClassName="np-hero-fallback"
                enableRichTransition
              />
            )}
          </div>
          </div>

          <div ref={controlsFlipRef} className="np-hero-controls-stack">
          {/* Left-aligned title + artist + real liquid-glass morphing GlassMenu (⋮) */}
          <div className="np-hero-meta-row">
            <div className="np-hero-info">
              <h1
                ref={heroTitleRef}
                title={track?.title || "Nothing Playing"}
                style={{ opacity: isControlsFlying ? 0 : 1 }}
              >
                {track?.title || "Nothing Playing"}
              </h1>
              {track?.artist && onGoToArtist ? (
                <button
                  type="button"
                  className="np-hero-artist-btn"
                  title={`Go to artist: ${track.artist}`}
                  style={{ opacity: controlsHandoff }}
                  onClick={() => {
                    onClose();
                    onGoToArtist();
                  }}
                >
                  {track.artist}
                </button>
              ) : (
                <p
                  title={track?.artist || "Select a track to begin listening"}
                  style={{ opacity: controlsHandoff }}
                >
                  {track?.artist || "Select a track to begin listening"}
                </p>
              )}
            </div>

            <div className="np-more-anchor" style={{ opacity: controlsHandoff }}>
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
                              : `${formatTime(effectiveSleepRemainingMs)} remaining`}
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

                    <GlassMenuSub>
                      <GlassMenuSubTrigger>
                        <IconSliders size={16} />
                        <span>Audio &amp; Quality</span>
                      </GlassMenuSubTrigger>
                      <GlassMenuSubContent sideOffset={12} className="np-glass-menu-content">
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

                        <GlassMenuSeparator />

                        {onOpenEqualizer && (
                          <GlassMenuItem
                            onSelect={() => {
                              onClose();
                              onOpenEqualizer();
                            }}
                          >
                            <IconSliders size={16} />
                            <span>Equalizer &amp; DSP</span>
                          </GlassMenuItem>
                        )}

                        <GlassMenuItem
                          onSelect={() => {
                            onClose();
                            onOpenSources();
                          }}
                        >
                          <IconSliders size={16} />
                          <span>Sources &amp; Sync</span>
                        </GlassMenuItem>
                      </GlassMenuSubContent>
                    </GlassMenuSub>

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
                  </GlassMenuGroup>

                  <GlassMenuSeparator />

                  {onStartRadio && (
                    <GlassMenuItem
                      disabled={!track}
                      onSelect={() => {
                        onStartRadio();
                        showAlert("Starting track radio…");
                      }}
                    >
                      <IconSparkle size={16} />
                      <span>Start Track Radio</span>
                    </GlassMenuItem>
                  )}

                  {onGoToArtist && (
                    <GlassMenuItem
                      disabled={!track?.artist}
                      onSelect={() => {
                        onClose();
                        onGoToArtist();
                      }}
                    >
                      <IconMusicNote size={16} />
                      <span>Go to Artist</span>
                    </GlassMenuItem>
                  )}

                  {onGoToAlbum && (
                    <GlassMenuItem
                      disabled={!track}
                      onSelect={() => {
                        onClose();
                        onGoToAlbum();
                      }}
                    >
                      <IconMusicNote size={16} />
                      <span>Go to Album</span>
                    </GlassMenuItem>
                  )}

                  <GlassMenuItem
                    disabled={!track}
                    onSelect={() => setCreditsOpen(true)}
                  >
                    <IconMusicNote size={16} />
                    <span>Track Credits</span>
                  </GlassMenuItem>

                  <GlassMenuSeparator />

                  <GlassMenuCheckboxItem
                    value="canvas"
                    checked={canvasEnabled}
                    onCheckedChange={() => onToggleCanvas()}
                  >
                    <IconSparkle size={16} />
                    <span>Spotify Canvas</span>
                  </GlassMenuCheckboxItem>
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

          {/* PlayerProgressRow: real liquid-glass RangeSlider with resting thumb hidden until drag/seek */}
          <div
            className="np-hero-seek"
            style={{
              opacity: controlsHandoff * (track ? 1 : 0.45),
              pointerEvents: track ? "auto" : "none",
            }}
          >
            <RangeSlider
              value={Math.min(seekValue, safeDuration)}
              min={0}
              max={Math.max(1, safeDuration)}
              step={100}
              size="sm"
              label=""
              showValue={false}
              hideRestThumb
              color="#ffffff"
              onChange={(nextVal) => {
                seekDraftRef.current = nextVal;
                onSeekChange(nextVal);
              }}
              onCommit={(finalVal) => onSeekCommit(finalVal)}
            />
            <div className="np-hero-times">
              <span>{seekValue <= 0 && isBuffering ? "--:--" : formatTime(seekValue)}</span>
              <div className="np-quality-slot">
                <StreamInfoPopover
                  qualityLabel={qualityLabel}
                  providerBadge={providerBadge}
                  trackKey={track?.videoId || track?.title}
                  isLocalTrack={isLocalTrack}
                  isBuffering={isBuffering}
                />
              </div>
              <span>{durationMs <= 0 ? "--:--" : `-${formatTime(remainingMs)}`}</span>
            </div>
          </div>

          {/* Primary 3-button transport row matching PlayerScreen.kt & ic_player_*.xml */}
          <div className="np-hero-controls">
            <button
              ref={heroPrevRef}
              className="np-ctrl-btn"
              onClick={onPrev}
              disabled={!queueEntries.length}
              title="Previous"
              aria-label="Previous"
              style={{ opacity: isControlsFlying ? 0 : 1 }}
            >
              <IconPlayerPrev size={36} />
            </button>
            <button
              ref={heroPlayRef}
              className={`np-ctrl-play${isBuffering ? " is-buffering" : ""}`}
              onClick={onPlayPause}
              disabled={!track}
              title={isBuffering ? "Buffering…" : state === "playing" ? "Pause" : "Play"}
              aria-label={isBuffering ? "Buffering" : state === "playing" ? "Pause" : "Play"}
              aria-busy={isBuffering || undefined}
              style={{ opacity: isControlsFlying ? 0 : 1 }}
            >
              <span className="np-ctrl-play-stack" aria-hidden="true">
                <span className={`np-ctrl-play-icon${isBuffering ? " is-hidden" : ""}`}>
                  {state === "playing" ? <IconPlayerPause size={32} /> : <IconPlayerPlay size={32} />}
                </span>
                <span className={`np-ctrl-play-loader${isBuffering ? " is-visible" : ""}`}>
                  <PulseLoader size={30} color="#0b0c0e" />
                </span>
              </span>
            </button>
            <button
              ref={heroNextRef}
              className="np-ctrl-btn"
              onClick={onNext}
              disabled={!queueEntries.length}
              title="Next"
              aria-label="Next"
              style={{ opacity: isControlsFlying ? 0 : 1 }}
            >
              <IconPlayerNext size={36} />
            </button>
          </div>

          {/* Bottom 4-icon circular glass action row matching PlayerScreen.kt lines 10870-11260 */}
          <div className="np-action-row" style={{ opacity: controlsHandoff }}>
            <ObsidianGlassButton
              size="md"
              variant="clear"
              active={sideOpen && sideTab === "lyrics"}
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
              disabled={!track}
              onClick={() => {
                if (onAddToPlaylist) {
                  onAddToPlaylist();
                } else {
                  onToggleCanvas();
                }
              }}
              title={onAddToPlaylist ? "Add to Playlist" : (canvasStatus.reason || "Toggle Canvas")}
              aria-label={onAddToPlaylist ? "Add to Playlist" : "Toggle Canvas"}
              className="np-action-glass-btn"
            >
              <IconPlus size={22} />
            </ObsidianGlassButton>

            <ObsidianGlassButton
              size="md"
              variant="clear"
              active={sideOpen && sideTab === "queue"}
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
              active={showExtraControls}
              onClick={() => setShowExtraControls((v) => !v)}
              title="Shuffle, Repeat & Volume"
              aria-label="Extra controls"
              className={`np-action-glass-btn${showExtraControls ? " is-active" : ""}`}
            >
              <IconSliders size={20} />
            </ObsidianGlassButton>
          </div>

          {/* Expandable Extra Controls: Shuffle, Repeat, Volume (animated morph + real WebGL2 glass) */}
          <div
            className={`np-extra-controls-wrap${showExtraControls ? " is-open" : ""}`}
            aria-hidden={!showExtraControls}
            style={{ opacity: showExtraControls ? controlsHandoff : 0 }}
          >
            <div className="np-extra-controls-inner">
              <ObsidianGlassCard tint={0.04} blur={14} className="np-extra-controls-bar">
                <div className="np-extra-controls-row">
                  <ObsidianGlassButton
                    size="sm"
                    variant="clear"
                    active={shuffled}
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
                    active={repeatMode > 0}
                    onClick={onToggleRepeat}
                    disabled={!queueEntries.length}
                    title={repeatMode === 1 ? "Repeat One" : repeatMode === 2 ? "Repeat All" : "Repeat Off"}
                    aria-label="Repeat"
                    className={`np-extra-pill-btn${repeatMode > 0 ? " is-active" : ""}`}
                  >
                    <IconPlayerRepeat size={18} one={repeatMode === 1} />
                  </ObsidianGlassButton>

                  <div className="np-hero-volume">
                    <button
                      type="button"
                      className="np-vol-mute-btn"
                      title={volume <= 0.001 ? "Unmute (M)" : "Mute (M)"}
                      aria-label={volume <= 0.001 ? "Unmute" : "Mute"}
                      onClick={() => onVolumeChange(volume > 0.001 ? 0 : lastNonZeroVolumeRef.current)}
                    >
                      <IconVolume size={15} muted={volume <= 0.001} />
                    </button>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <ObsidianGlassSlider
                        label=""
                        showValue={false}
                        min={0}
                        max={1}
                        step={0.01}
                        value={volume}
                        onChange={onVolumeChange}
                      />
                    </div>
                    <span>{Math.round(volume * 100)}%</span>
                  </div>
                </div>
              </ObsidianGlassCard>
            </div>
          </div>
          </div>
        </div>

        {isLyricsVisible && (
          <div
            ref={sidePanelSlotRef}
            className="np-sheet-right-slot"
            style={{
              opacity: lyricsProgress,
              transform: `translate3d(${((1 - lyricsProgress) * 56).toFixed(1)}px, 0, 0) scale(${lerpFloat(0.92, 1, lyricsProgress).toFixed(3)})`,
            }}
          >
          <ObsidianGlassCard className="np-sheet-right" tint={0.04} blur={14} live={state === "playing"}>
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
                <div className="np-queue-panel-wrap">
                  <div className="np-queue-toolbar">
                    <span className="np-queue-count">
                      {queueEntries.length} track{queueEntries.length === 1 ? "" : "s"}
                    </span>
                    <div className="np-queue-toolbar-actions">
                      <ObsidianGlassButton
                        size="sm"
                        variant="clear"
                        active={shuffled}
                        onClick={onToggleShuffle}
                        title={shuffled ? "Shuffle On" : "Shuffle Off"}
                        className={`np-queue-mini-btn${shuffled ? " is-active" : ""}`}
                      >
                        <IconPlayerShuffle size={14} />
                        <span>Shuffle</span>
                      </ObsidianGlassButton>
                      <ObsidianGlassButton
                        size="sm"
                        variant="clear"
                        active={repeatMode > 0}
                        onClick={onToggleRepeat}
                        title={repeatMode === 1 ? "Repeat One" : repeatMode === 2 ? "Repeat All" : "Repeat Off"}
                        className={`np-queue-mini-btn${repeatMode > 0 ? " is-active" : ""}`}
                      >
                        <IconPlayerRepeat size={14} one={repeatMode === 1} />
                        <span>{repeatMode === 1 ? "One" : repeatMode === 2 ? "All" : "Off"}</span>
                      </ObsidianGlassButton>
                    </div>
                  </div>
                  <div className="np-queue-list">
                    {queueEntries.map((entry, idx) => (
                      <div
                        key={entry.entry}
                        className={`np-queue-row-wrap${idx === activeQueueIndex ? " active" : ""}`}
                      >
                        <button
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
                            <strong title={entry.title}>{entry.title}</strong>
                            <small title={entry.artist}>{entry.artist}</small>
                          </span>
                          <span className="np-queue-dur">
                            {idx === activeQueueIndex
                              ? "PLAYING"
                              : formatTime((entry.durationSeconds ?? 0) * 1000)}
                          </span>
                        </button>
                        {(onMoveQueueItem || onRemoveQueueItem) && (
                          <div className="np-queue-row-actions">
                            {onMoveQueueItem && (
                              <>
                                <button
                                  type="button"
                                  className="np-queue-act-btn"
                                  title="Move up"
                                  aria-label="Move up"
                                  disabled={idx === 0}
                                  onClick={() => onMoveQueueItem(idx, idx - 1)}
                                >
                                  ↑
                                </button>
                                <button
                                  type="button"
                                  className="np-queue-act-btn"
                                  title="Move down"
                                  aria-label="Move down"
                                  disabled={idx === queueEntries.length - 1}
                                  onClick={() => onMoveQueueItem(idx, idx + 1)}
                                >
                                  ↓
                                </button>
                              </>
                            )}
                            {onRemoveQueueItem && (
                              <button
                                type="button"
                                className="np-queue-act-btn"
                                title="Remove from queue"
                                aria-label="Remove from queue"
                                disabled={idx === activeQueueIndex}
                                onClick={() => onRemoveQueueItem(idx)}
                              >
                                ×
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}
              </div>
            </div>
          </ObsidianGlassCard>
          </div>
        )}
      </div>
      </div>
      {creditsOpen && track && (
        <div
          className="obs-modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Track Credits"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setCreditsOpen(false);
          }}
        >
          <div className="obs-picker-modal obs-credits-modal">
            <div className="obs-picker-header">
              <div>
                <span className="obs-picker-eyebrow">TRACK CREDITS</span>
                <h3>{track.title}</h3>
              </div>
              <button
                type="button"
                className="obs-picker-close"
                onClick={() => setCreditsOpen(false)}
                aria-label="Close"
              >
                ×
              </button>
            </div>
            <div className="obs-picker-track">
              <TrackArt
                src={track.thumbnailUrl}
                videoId={track.videoId}
                title={track.title}
                className="obs-picker-track-art"
              />
              <div className="obs-picker-track-meta">
                <strong>{track.artist || "Unknown Artist"}</strong>
                <small>{track.album || "Single / Unknown Album"}</small>
              </div>
            </div>
            <div className="obs-credits-grid">
              <div className="obs-credits-row">
                <span>Performers</span>
                <strong>{track.artist || "—"}</strong>
              </div>
              <div className="obs-credits-row">
                <span>Album</span>
                <strong>{track.album || "—"}</strong>
              </div>
              <div className="obs-credits-row">
                <span>Duration</span>
                <strong>{durationMs > 0 ? formatTime(durationMs) : "—"}</strong>
              </div>
              <div className="obs-credits-row">
                <span>Source Provider</span>
                <strong>{creditsStats?.sourceName || providerBadge || "—"}</strong>
              </div>
              <div className="obs-credits-row">
                <span>Audio Format</span>
                <strong>
                  {creditsStats
                    ? [
                        creditsStats.codec?.toUpperCase(),
                        creditsStats.sampleRateHz ? `${(creditsStats.sampleRateHz / 1000).toFixed(1)} kHz` : null,
                        creditsStats.bitDepth ? `${creditsStats.bitDepth}-bit` : null,
                        creditsStats.bitrateKbps ? `${creditsStats.bitrateKbps} kbps` : null,
                        creditsStats.channels ? `${creditsStats.channels}ch` : null,
                      ]
                        .filter(Boolean)
                        .join(" · ") || creditsStats.qualityBadge
                    : providerBadge || "—"}
                </strong>
              </div>
              {creditsStats?.decoderName && (
                <div className="obs-credits-row">
                  <span>Decoder</span>
                  <strong>{creditsStats.decoderName}</strong>
                </div>
              )}
              <div className="obs-credits-row">
                <span>Track ID</span>
                <strong className="obs-credits-mono">{track.videoId}</strong>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>

    {/* Shared-element flying artwork morphing along exact parabolic arc (PlayerScreen.kt:11869-11904) */}
    {isArtFlying && (
      <div
        className="np-flying-art"
        aria-hidden="true"
        style={{
          left: `${curvedArtPos.x.toFixed(1)}px`,
          top: `${curvedArtPos.y.toFixed(1)}px`,
          width: `${flyingArtW.toFixed(1)}px`,
          height: `${flyingArtH.toFixed(1)}px`,
          borderRadius: `${flyingArtRadius.toFixed(1)}px`,
          boxShadow: `0 ${Math.round(10 + 18 * axisP)}px ${Math.round(24 + 44 * axisP)}px rgba(0, 0, 0, ${(0.38 + 0.18 * axisP).toFixed(2)})`,
        }}
      >
        {canvasEnabled && canvasUrl ? (
          <video className="np-hero-media" src={canvasUrl} autoPlay loop muted playsInline />
        ) : (
          <TrackArt
            src={track?.thumbnailUrl}
            videoId={track?.videoId}
            title={track?.title || "Obsidian"}
            artist={track?.artist}
            tier="player"
            className={`np-hero-media${isYtLetterbox ? " is-yt-crop" : ""}`}
            placeholderClassName="np-hero-fallback"
          />
        )}
      </div>
    )}
    {isControlsFlying && track && (
      <>
        <div
          className="np-flying-title"
          aria-hidden="true"
          style={{
            width: targetTitle.width,
            opacity: flyingTitleAlpha,
            transform: `translate3d(${flyingTitleX.toFixed(1)}px, ${flyingTitleY.toFixed(1)}px, 0) scale(${flyingTitleScale.toFixed(3)})`,
          }}
        >
          {track.title}
        </div>
        <div
          className="np-flying-ctrl np-ctrl-btn"
          aria-hidden="true"
          style={{
            opacity: flyingWingAlpha,
            transform: `translate3d(${(flyingPrevCx - 24).toFixed(1)}px, ${(flyingPrevCy - 24).toFixed(1)}px, 0) scale(${flyingWingScale.toFixed(3)})`,
          }}
        >
          <IconPlayerPrev size={36} />
        </div>
        <div
          className="np-flying-ctrl np-ctrl-play"
          aria-hidden="true"
          style={{
            opacity: flyingPlayAlpha,
            transform: `translate3d(${(flyingPlayCx - 36).toFixed(1)}px, ${(flyingPlayCy - 36).toFixed(1)}px, 0) scale(${flyingPlayScale.toFixed(3)})`,
          }}
        >
          {state === "playing" ? <IconPlayerPause size={32} /> : <IconPlayerPlay size={32} />}
        </div>
        <div
          className="np-flying-ctrl np-ctrl-btn"
          aria-hidden="true"
          style={{
            opacity: flyingWingAlpha,
            transform: `translate3d(${(flyingNextCx - 24).toFixed(1)}px, ${(flyingNextCy - 24).toFixed(1)}px, 0) scale(${flyingWingScale.toFixed(3)})`,
          }}
        >
          <IconPlayerNext size={36} />
        </div>
      </>
    )}
    </>
  );
}
