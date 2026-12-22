/**
 * 1:1 port of reference-android's morphing mathematics calculations:
 * - features/player/PlayerMorphState.kt
 * - features/player/PlayerScreen.kt (lyricsAnimProgressState + lyrics coupling)
 */

export type MiniPlayerEntryMode = "CIRCLE" | "PILL_WITH_TABS" | "PILL_FULL_WIDTH";

export type MorphRect = {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
};

export type MorphedContainerGeometry = {
  left: number;
  top: number;
  width: number;
  height: number;
  cornerRadiusPx: number;
};

export type CubicBezier = {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
};

/** Exact CubicBezierEasing(0.24f, 0.86f, 0.28f, 1.0f) from PlayerMorphState.kt:46 */
export const FLUID_MORPH_CURVE: CubicBezier = {
  x1: 0.24,
  y1: 0.86,
  x2: 0.28,
  y2: 1.0,
};

/** Exact CubicBezierEasing(0.30f, 0.92f, 0.42f, 1.0f) from PlayerMorphState.kt:47 */
export const PULLBACK_MORPH_CURVE: CubicBezier = {
  x1: 0.30,
  y1: 0.92,
  x2: 0.42,
  y2: 1.0,
};

/** FastOutSlowInEasing = CubicBezier(0.4, 0.0, 0.2, 1.0) */
export const FAST_OUT_SLOW_IN: CubicBezier = {
  x1: 0.4,
  y1: 0.0,
  x2: 0.2,
  y2: 1.0,
};

/**
 * Evaluates a CSS/Compose CubicBezier(x1, y1, x2, y2) at input fraction x ∈ [0, 1]
 * using Newton-Raphson with bisection fallback (matching Compose CubicBezierEasing).
 */
export function evaluateCubicBezier(curve: CubicBezier, fraction: number): number {
  if (fraction <= 0) return 0;
  if (fraction >= 1) return 1;

  const sampleX = (t: number) =>
    ((1 - 3 * curve.x2 + 3 * curve.x1) * t + (3 * curve.x2 - 6 * curve.x1)) * t * t +
    3 * curve.x1 * t;
  const sampleY = (t: number) =>
    ((1 - 3 * curve.y2 + 3 * curve.y1) * t + (3 * curve.y2 - 6 * curve.y1)) * t * t +
    3 * curve.y1 * t;
  const sampleSlopeX = (t: number) =>
    3 * (1 - 3 * curve.x2 + 3 * curve.x1) * t * t +
    2 * (3 * curve.x2 - 6 * curve.x1) * t +
    3 * curve.x1;

  let t = fraction;
  for (let i = 0; i < 6; i += 1) {
    const err = sampleX(t) - fraction;
    if (Math.abs(err) < 1e-6) return sampleY(t);
    const slope = sampleSlopeX(t);
    if (Math.abs(slope) < 1e-6) break;
    t -= err / slope;
  }

  let lo = 0;
  let hi = 1;
  t = fraction;
  for (let i = 0; i < 16; i += 1) {
    const x = sampleX(t);
    if (Math.abs(x - fraction) < 1e-6) break;
    if (x < fraction) lo = t;
    else hi = t;
    t = 0.5 * (lo + hi);
  }
  return sampleY(t);
}

export function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}

export function lerpFloat(start: number, stop: number, fraction: number): number {
  return start + (stop - start) * fraction;
}

/** Exact phaseProgress from PlayerMorphState.kt:52 */
export function phaseProgress(progress: number, start: number, end: number): number {
  if (end <= start) return progress >= end ? 1 : 0;
  return clamp01((progress - start) / (end - start));
}

/** Smooth continuous atmospheric dimming over [0.02..0.78]. PlayerMorphState.kt:58 */
export function computeMorphBackdropDimAlpha(progress: number): number {
  const p = evaluateCubicBezier(FLUID_MORPH_CURVE, phaseProgress(progress, 0.02, 0.78));
  return Math.max(0, Math.min(0.56, p * 0.56));
}

/** Bell-shaped luminous intensity peaking mid-flight (0 at rest/settled). PlayerMorphState.kt:64 */
export function computeMorphOpticalGlowAlpha(progress: number): number {
  const p = clamp01(progress);
  return clamp01(Math.sin(Math.PI * p));
}

/**
 * Curved parabolic optical flight arc for artwork morphing. PlayerMorphState.kt:73
 */
export function computeMorphArtworkOffset(
  startX: number,
  startY: number,
  targetX: number,
  targetY: number,
  progress: number,
  isCircleEntry: boolean,
  arcDipPx: number,
): { x: number; y: number } {
  const p = clamp01(progress);
  const axisP = evaluateCubicBezier(FLUID_MORPH_CURVE, p);
  const bell = clamp01(Math.sin(Math.PI * axisP));
  const bowX = isCircleEntry ? -arcDipPx * 0.14 * bell : arcDipPx * 0.18 * bell;
  const bowY = -arcDipPx * 0.16 * bell;
  return {
    x: lerpFloat(startX, targetX, axisP) + bowX,
    y: lerpFloat(startY, targetY, axisP) + bowY,
  };
}

/** Frosted dock glass alpha across [0..0.48..0.78]. PlayerMorphState.kt:107 */
export function computeDockGlassAlpha(progress: number): number {
  const enter = phaseProgress(progress, 0, 0.06);
  const exit = 1 - phaseProgress(progress, 0.48, 0.78);
  return clamp01(enter * exit);
}

/** Crossfades morphed controls into PlayerScreen controls over [0.84..0.96]. PlayerMorphState.kt:142 */
export function computeMorphControlsHandoff(progress: number): number {
  return phaseProgress(progress, 0.84, 0.96);
}

/** Dissolves overlay controls deck over [0.91..0.97]. PlayerMorphState.kt:149 */
export function computeMorphControlsDeckFadeOut(progress: number): number {
  return clamp01(1 - phaseProgress(progress, 0.91, 0.97));
}

export function isMeasuredRectValidForScreen(
  rect: MorphRect | null,
  screenWidthPx: number,
  screenHeightPx: number,
): rect is MorphRect {
  if (!rect) return false;
  return (
    rect.width > 4 &&
    rect.height > 4 &&
    rect.left >= -4 &&
    rect.top >= -4 &&
    rect.right <= screenWidthPx + 4 &&
    rect.bottom <= screenHeightPx + 4
  );
}

/** Exact resolveMorphStartRect from PlayerMorphState.kt:114 */
export function resolveMorphStartRect(
  measured: MorphRect | null,
  mode: MiniPlayerEntryMode,
  screenWidthPx: number,
  screenHeightPx: number,
  collapsedTopPx: number,
  horizontalMarginPx: number,
  circleSizePx: number,
  spacingPx: number,
): MorphRect {
  if (isMeasuredRectValidForScreen(measured, screenWidthPx, screenHeightPx)) {
    if (mode === "CIRCLE" && measured.width > measured.height * 1.15) {
      const left = Math.max(0, measured.right - measured.height);
      return {
        left,
        top: measured.top,
        right: measured.right,
        bottom: measured.bottom,
        width: measured.right - left,
        height: measured.bottom - measured.top,
      };
    }
    return measured;
  }
  const totalBarWidth = Math.max(circleSizePx, screenWidthPx - 2 * horizontalMarginPx);
  const pillWidth = Math.max(circleSizePx, totalBarWidth - spacingPx - circleSizePx);
  const circleLeft = screenWidthPx - horizontalMarginPx - circleSizePx;
  const pillLeft = horizontalMarginPx + circleSizePx + spacingPx;
  if (mode === "PILL_FULL_WIDTH") {
    return {
      left: horizontalMarginPx,
      top: collapsedTopPx,
      right: horizontalMarginPx + totalBarWidth,
      bottom: collapsedTopPx + circleSizePx,
      width: totalBarWidth,
      height: circleSizePx,
    };
  }
  const f = mode === "CIRCLE" ? 0 : 1;
  const left = lerpFloat(circleLeft, pillLeft, f);
  const width = lerpFloat(circleSizePx, pillWidth, f);
  return {
    left,
    top: collapsedTopPx,
    right: left + width,
    bottom: collapsedTopPx + circleSizePx,
    width,
    height: circleSizePx,
  };
}

/**
 * Exact computeMorphedContainerGeometry from PlayerMorphState.kt:188
 * Computes container bounds & corner radius directly from dock rect → full viewport.
 */
export function computeMorphedContainerGeometry(
  startRect: MorphRect,
  entryMode: MiniPlayerEntryMode,
  screenWidthPx: number,
  screenHeightPx: number,
  progress: number,
): MorphedContainerGeometry {
  const p = clamp01(progress);
  const startRadius = startRect.height * 0.5;

  if (entryMode === "CIRCLE") {
    const axisP = evaluateCubicBezier(FLUID_MORPH_CURVE, p);
    const left = lerpFloat(startRect.left, 0, axisP);
    const top = lerpFloat(startRect.top, 0, axisP);
    const right = lerpFloat(startRect.right, screenWidthPx, axisP);
    const bottom = lerpFloat(startRect.bottom, screenHeightPx, axisP);
    const radiusFactor = clamp01(Math.pow(1 - phaseProgress(p, 0.56, 1.0), 1.25));
    const cornerRadiusPx = lerpFloat(0, startRadius, radiusFactor);
    return {
      left,
      top,
      width: Math.max(1, right - left),
      height: Math.max(1, bottom - top),
      cornerRadiusPx,
    };
  }

  // Horizontal capsule glides cleanly to screen width while height unfolds fluidly upward
  const easedX = evaluateCubicBezier(FLUID_MORPH_CURVE, phaseProgress(p, 0, 0.82));
  const easedY = evaluateCubicBezier(FLUID_MORPH_CURVE, p);
  const left = lerpFloat(startRect.left, 0, easedX);
  const top = lerpFloat(startRect.top, 0, easedY);
  const right = lerpFloat(startRect.right, screenWidthPx, easedX);
  const bottom = lerpFloat(startRect.bottom, screenHeightPx, easedY);
  const radiusFactor = clamp01(Math.pow(1 - phaseProgress(p, 0.25, 0.92), 1.25));
  const cornerRadiusPx = lerpFloat(0, startRadius, radiusFactor);
  return {
    left,
    top,
    width: Math.max(1, right - left),
    height: Math.max(1, bottom - top),
    cornerRadiusPx,
  };
}

/** Exact computeWeightedDragProgress from PlayerMorphState.kt:241 */
export function computeWeightedDragProgress(
  startProgress: number,
  dragDeltaPx: number,
  dragTravelPx: number,
): number {
  const safeTravel = Math.max(180, dragTravelPx);
  const linearTarget = clamp01(startProgress + -dragDeltaPx / safeTravel);
  const move = linearTarget - startProgress;
  const absMove = Math.abs(move);
  if (absMove < 1e-4) return startProgress;
  const maxSpan = move > 0 ? 1 - startProgress : startProgress;
  if (maxSpan <= 1e-4) return linearTarget;
  const u = clamp01(absMove / maxSpan);
  const weightedU = u * (0.68 + 0.32 * u);
  return clamp01(startProgress + Math.sign(move) * maxSpan * weightedU);
}

/** Exact shouldExpandOnRelease from PlayerMorphState.kt:259 */
export function shouldExpandOnRelease(
  progress: number,
  velocityY: number,
  startedExpanded: Boolean,
): boolean {
  if (velocityY < -850) return true;
  if (velocityY > 850) return false;
  return startedExpanded ? progress > 0.68 : progress > 0.32;
}

/** Exact computeMorphSettleDurationMs from PlayerMorphState.kt:269 */
export function computeMorphSettleDurationMs(
  startProgress: number,
  targetProgress: number,
  velocityY = 0,
): number {
  const remaining = clamp01(Math.abs(targetProgress - startProgress));
  if (remaining < 0.005) return 0;
  const speedBoost = Math.max(0, Math.min(0.28, Math.abs(velocityY) / 4800));
  return Math.max(220, Math.min(420, Math.round(400 * remaining * (1 - speedBoost))));
}

/**
 * Exact PlayerScreen.kt:1316-1324 coupling:
 * Dismiss lyrics inside the shrinking pill before it narrows so Lyrics never bleed into the mini-player Pill.
 */
export function computeCoupledLyricsProgress(
  rawLyricsProgress: number,
  expansionProgress: number,
): number {
  return clamp01(rawLyricsProgress * phaseProgress(expansionProgress, 0.78, 0.96));
}

/**
 * Critically/slightly-underdamped spring integrator matching Compose `spring(dampingRatio, stiffness)`.
 * Used for `lyricsAnimProgressState`:
 * - Standard DynamicLyrics: dampingRatio = 0.98, stiffness = 600
 * - Collapsing to dock: tween(100ms, FastOutSlowInEasing)
 */
export function stepSpring(
  value: number,
  velocity: number,
  target: number,
  dampingRatio: number,
  stiffness: number,
  dtSec: number,
): { value: number; velocity: number; settled: boolean } {
  const dt = Math.min(0.032, Math.max(0.001, dtSec));
  const damping = 2 * dampingRatio * Math.sqrt(stiffness);
  const displacement = value - target;
  const accel = -stiffness * displacement - damping * velocity;
  const nextVel = velocity + accel * dt;
  const nextVal = value + nextVel * dt;
  const settled = Math.abs(nextVal - target) < 0.001 && Math.abs(nextVel) < 0.005;
  return {
    value: settled ? target : nextVal,
    velocity: settled ? 0 : nextVel,
    settled,
  };
}
