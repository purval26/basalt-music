import { useEffect, useRef } from "react";
import { createSketchWaveController } from "./sketchWaveShader";

export type TrackTransitionStyle = "shatter" | "sketch" | "classic";

export function normalizeTrackTransitionStyle(raw: unknown): TrackTransitionStyle {
  if (typeof raw !== "string") return "sketch";
  const upper = raw.trim().toUpperCase();
  if (upper === "SHATTER" || upper === "SHATTER_WAVE" || upper === "3D_SHATTER") return "shatter";
  if (
    upper === "CLASSIC" ||
    upper === "NORMAL" ||
    upper === "OLD" ||
    upper === "OLDER" ||
    upper === "FADE" ||
    upper === "SLIDE" ||
    upper === "SCALE" ||
    upper === "NONE"
  ) {
    return "classic";
  }
  return "sketch";
}

// Deterministic Mulberry32 PRNG (ported from ShatterArtworkTransition.kt FastRng)
class FastRng {
  private state: number;
  constructor(seed: number) {
    this.state = seed | 0;
  }
  nextFloat(): number {
    this.state = (this.state + 0x6d2b79f5) | 0;
    let t = this.state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }
  range(min: number, max: number): number {
    return min + (max - min) * this.nextFloat();
  }
  spread(span: number): number {
    return (this.nextFloat() - 0.5) * span;
  }
}

export type ShatterDirection = "RIGHT_TO_LEFT" | "LEFT_TO_RIGHT" | "UP_TO_DOWN";

/** Exact 1:1 port of ShatterWaveMath (ShatterArtworkTransition.kt:36-113) */
export const SHATTER_WAVE_MATH = {
  MIN_DURATION: 0.8,
  MAX_DURATION: 1.2,
  MAX_DELAY_PRIMARY: 0.9,
  MAX_DELAY_CROSS: 0.125,
  STRETCH: 0.145,
  TOTAL_DURATION: 1.2 + 0.9 + 0.125 + 0.145 * 1.2,
  SETTLE_PHASE_FRACTION: 0.96,
  STANDALONE_DURATION_MS: 2850,
  RAPID_DURATION_MS: 1750,
  CAMERA_Z_FACTOR: 0.65,
} as const;

/** Exact 1:1 port of SketchTransitionTimeline (SketchArtworkTransition.kt:68-105) */
export const SKETCH_TRANSITION_TIMELINE = {
  MASTER_DURATION_MS: 2900,
  STAGE1_END_MS: 680,
  STAGE2_END_MS: 1220,
  STAGE3_END_MS: 1980,
  STAGE4_HOLD_END_MS: 2160,
  STAGE1_FRACTION: 680 / 2900,
  STAGE2_FRACTION: 1220 / 2900,
  STAGE3_FRACTION: 1980 / 2900,
  STAGE4_HOLD_FRACTION: 2160 / 2900,
} as const;

export function stageMsFromMixProgress(mixProgress: number): number {
  const p = Math.max(0, Math.min(1, mixProgress));
  const t = SKETCH_TRANSITION_TIMELINE;
  let ms: number;
  if (p < 0.24) ms = (p / 0.24) * t.STAGE1_END_MS;
  else if (p < 0.48) ms = t.STAGE1_END_MS + ((p - 0.24) / 0.24) * (t.STAGE2_END_MS - t.STAGE1_END_MS);
  else if (p < 0.72) ms = t.STAGE2_END_MS + ((p - 0.48) / 0.24) * (t.STAGE3_END_MS - t.STAGE2_END_MS);
  else if (p < 0.77) ms = t.STAGE3_END_MS + ((p - 0.72) / 0.05) * (t.STAGE4_HOLD_END_MS - t.STAGE3_END_MS);
  else ms = t.STAGE4_HOLD_END_MS + ((p - 0.77) / 0.23) * (t.MASTER_DURATION_MS - t.STAGE4_HOLD_END_MS);
  return Math.max(0, Math.min(t.MASTER_DURATION_MS, ms));
}

function mapLinear(x: number, a1: number, a2: number, b1: number, b2: number): number {
  const span = a2 - a1;
  if (Math.abs(span) < 1e-6) return b1;
  return b1 + ((x - a1) * (b2 - b1)) / span;
}

function clamp01(v: number): number {
  return Math.max(0, Math.min(1, v));
}

function baseTriangleDelay(
  cx: number,
  cy: number,
  halfW: number,
  halfH: number,
  direction: ShatterDirection,
  isIncoming: boolean
): number {
  const safeHalfW = Math.max(1e-3, halfW);
  const safeHalfH = Math.max(1e-3, halfH);
  const maxP = SHATTER_WAVE_MATH.MAX_DELAY_PRIMARY;
  const maxC = SHATTER_WAVE_MATH.MAX_DELAY_CROSS;

  let delayPrimary = 0;
  if (direction === "RIGHT_TO_LEFT") {
    delayPrimary = mapLinear(cx, +safeHalfW, -safeHalfW, 0, maxP);
  } else if (direction === "LEFT_TO_RIGHT") {
    delayPrimary = mapLinear(cx, -safeHalfW, +safeHalfW, 0, maxP);
  } else {
    delayPrimary = mapLinear(cy, -safeHalfH, +safeHalfH, 0, maxP);
  }
  delayPrimary = Math.max(0, Math.min(maxP, delayPrimary));

  const crossAbs = direction === "UP_TO_DOWN" ? Math.abs(cx) : Math.abs(cy);
  const crossHalf = direction === "UP_TO_DOWN" ? safeHalfW : safeHalfH;
  const delayCross = Math.max(
    0,
    Math.min(
      maxC,
      isIncoming
        ? mapLinear(crossAbs, 0, crossHalf, 0, maxC)
        : mapLinear(crossAbs, 0, crossHalf, maxC, 0)
    )
  );
  return Math.max(0, delayPrimary + delayCross);
}

function triangleDelay(
  cx: number,
  cy: number,
  halfW: number,
  halfH: number,
  direction: ShatterDirection,
  isIncoming: boolean,
  duration: number,
  jitter01: number
): number {
  return Math.max(
    0,
    baseTriangleDelay(cx, cy, halfW, halfH, direction, isIncoming) +
      clamp01(jitter01) * SHATTER_WAVE_MATH.STRETCH * duration
  );
}

function easeInOutCubic(t: number): number {
  const x = clamp01(t);
  return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) * 0.5;
}

function cubicBezier(p0: number, p1: number, p2: number, p3: number, t: number): number {
  const u = 1 - t;
  return u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
}

function loadCorsImage(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.referrerPolicy = "no-referrer";
    const timer = window.setTimeout(() => resolve(null), 2200);
    img.onload = () => {
      window.clearTimeout(timer);
      resolve(img);
    };
    img.onerror = () => {
      window.clearTimeout(timer);
      resolve(null);
    };
    img.src = url;
  });
}

function drawCoverImage(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement,
  w: number,
  h: number
) {
  const iw = img.naturalWidth || w;
  const ih = img.naturalHeight || h;
  const scale = Math.max(w / iw, h / ih);
  const sw = w / scale;
  const sh = h / scale;
  const sx = (iw - sw) * 0.5;
  const sy = (ih - sh) * 0.5;
  ctx.drawImage(img, sx, sy, sw, sh, 0, 0, w, h);
}

/**
 * Generates an offscreen ColorDodge graphite pencil sketch canvas
 * matching the look of SketchArtworkTransition.kt CINEMATIC_PENCIL_WAVE_AGSL.
 */
function buildGraphiteSketchCanvas(img: HTMLImageElement, w: number, h: number): HTMLCanvasElement | null {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  try {
    drawCoverImage(ctx, img, w, h);
    const src = ctx.getImageData(0, 0, w, h);
    const d = src.data;
    const out = ctx.createImageData(w, h);
    const o = out.data;

    const lum = new Float32Array(w * h);
    for (let i = 0; i < w * h; i++) {
      const p = i * 4;
      lum[i] = (0.299 * d[p] + 0.587 * d[p + 1] + 0.114 * d[p + 2]) / 255;
    }

    for (let y = 0; y < h; y++) {
      const yUp = Math.max(0, y - 2) * w;
      const yDn = Math.min(h - 1, y + 2) * w;
      const row = y * w;
      for (let x = 0; x < w; x++) {
        const idx = row + x;
        const l0 = lum[idx];
        const xL = Math.max(0, x - 2);
        const xR = Math.min(w - 1, x + 2);
        const xL2 = Math.max(0, x - 5);
        const xR2 = Math.min(w - 1, x + 5);
        const yU2 = Math.max(0, y - 5) * w;
        const yD2 = Math.min(h - 1, y + 5) * w;

        const blurWide =
          (l0 +
            lum[row + xL] +
            lum[row + xR] +
            lum[yUp + x] +
            lum[yDn + x] +
            lum[yU2 + xL2] +
            lum[yU2 + xR2] +
            lum[yD2 + xL2] +
            lum[yD2 + xR2]) /
          9;

        const dRaw = Math.min(1.25, Math.max(0, l0 / Math.max(blurWide + 0.03, 0.03))) * 0.96;
        const dodgeTone = Math.min(1, Math.max(0, dRaw * dRaw * (1.28 - 0.28 * dRaw)));

        const gx = lum[row + xR] - lum[row + xL];
        const gy = lum[yDn + x] - lum[yUp + x];
        const edge = Math.hypot(gx, gy);
        const strokeWeight = Math.min(0.94, Math.max(0, (edge - 0.035) * 2.1));

        // 45° / -45° cross-hatching in shadows
        const shadowAmt = l0 < 0.54 ? 1 - l0 / 0.54 : 0;
        const deepShadow = l0 < 0.28 ? 1 - l0 / 0.28 : 0;
        const hatch1 = 0.5 + 0.5 * Math.sin((x + y) * 0.88 + Math.sin(x * 0.055) * 1.15);
        const hatch2 = 0.5 + 0.5 * Math.sin((x - y) * 0.96 + Math.cos(y * 0.055) * 1.15);
        const hatchStroke =
          shadowAmt * (hatch1 < 0.45 ? (0.45 - hatch1) * 0.62 : 0) +
          deepShadow * (hatch2 < 0.48 ? (0.48 - hatch2) * 0.55 : 0);

        const graphite = Math.min(0.95, Math.max(0, 1 - dodgeTone * (1 - strokeWeight) + hatchStroke));
        const val = Math.min(0.98, Math.max(0.04, 1 - graphite));
        const grain = Math.sin(x * 1.37 + y * 0.91) * Math.cos(x * 0.53 - y * 1.61) * 0.02;

        // Warm cold-press paper (#f4f3ee) + dark graphite lead (#171a21)
        const pr = Math.min(1, Math.max(0, 0.958 + grain));
        const pg = Math.min(1, Math.max(0, 0.953 + grain));
        const pb = Math.min(1, Math.max(0, 0.934 + grain));

        const p = idx * 4;
        o[p] = Math.round((0.092 + (pr - 0.092) * val) * 255);
        o[p + 1] = Math.round((0.102 + (pg - 0.102) * val) * 255);
        o[p + 2] = Math.round((0.132 + (pb - 0.132) * val) * 255);
        o[p + 3] = d[p + 3];
      }
    }
    ctx.putImageData(out, 0, 0);
    return canvas;
  } catch {
    return null;
  }
}

interface Shard {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  cx: number;
  cy: number;
  delay: number;
  duration: number;
  ctrl1x: number;
  ctrl1y: number;
  ctrl1z: number;
  ctrl2x: number;
  ctrl2y: number;
  ctrl2z: number;
  endX: number;
  endY: number;
  endZ: number;
  spin: number;
  tiltPhase: number;
}

function buildShards(
  w: number,
  h: number,
  cols: number,
  rows: number,
  seed: number,
  direction: ShatterDirection = "RIGHT_TO_LEFT"
): Shard[] {
  const rng = new FastRng(seed);
  const shards: Shard[] = [];
  const cw = w / cols;
  const ch = h / rows;
  const halfW = w * 0.5;
  const halfH = h * 0.5;

  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const xA = c * cw;
      const yA = r * ch;
      const xB = xA + cw;
      const yB = yA + ch;
      const flip = (r + c) % 2 === 0;
      const tris: Array<[number, number, number, number, number, number]> = flip
        ? [
            [xA, yA, xB, yA, xA, yB],
            [xB, yA, xB, yB, xA, yB],
          ]
        : [
            [xA, yA, xB, yA, xB, yB],
            [xA, yA, xB, yB, xA, yB],
          ];
      for (const [x0, y0, x1, y1, x2, y2] of tris) {
        const cx = (x0 + x1 + x2) / 3;
        const cy = (y0 + y1 + y2) / 3;
        const duration = rng.range(SHATTER_WAVE_MATH.MIN_DURATION, SHATTER_WAVE_MATH.MAX_DURATION);
        const delay = triangleDelay(
          cx - halfW,
          cy - halfH,
          halfW,
          halfH,
          direction,
          false,
          duration,
          rng.nextFloat()
        );
        const dirX =
          direction === "LEFT_TO_RIGHT"
            ? rng.range(0.15, 0.6) * w
            : direction === "UP_TO_DOWN"
              ? (cx / w - 0.5) * w * rng.range(0.25, 0.65)
              : rng.range(-0.6, -0.15) * w;
        const dirY =
          direction === "UP_TO_DOWN"
            ? rng.range(0.2, 0.65) * h
            : (cy / h - 0.5) * h * rng.range(0.25, 0.65) + rng.spread(h * 0.25);
        shards.push({
          x0,
          y0,
          x1,
          y1,
          x2,
          y2,
          cx,
          cy,
          delay,
          duration,
          ctrl1x: dirX * 0.28 + rng.spread(cw * 1.4),
          ctrl1y: dirY * 0.22 + rng.spread(ch * 1.2),
          ctrl1z: rng.range(0.18, 0.48),
          ctrl2x: dirX * 0.78 + rng.spread(cw * 2.1),
          ctrl2y: dirY * 0.8 + rng.spread(ch * 1.8),
          ctrl2z: rng.range(0.22, 0.6),
          endX: dirX * 1.15 + rng.spread(cw * 1.6),
          endY: dirY * 1.15 + rng.spread(ch * 1.8),
          endZ: rng.range(-0.2, 0.35),
          spin: rng.spread(Math.PI * 1.9),
          tiltPhase: rng.range(0, Math.PI * 2),
        });
      }
    }
  }
  return shards;
}

type Props = {
  fromUrl: string;
  toUrl: string;
  style: "shatter" | "sketch";
  direction?: ShatterDirection;
  className?: string;
  onDone: () => void;
};

export function ArtworkTransitionCanvas({
  fromUrl,
  toUrl,
  style,
  direction = "RIGHT_TO_LEFT",
  className = "",
  onDone,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const onDoneRef = useRef(onDone);
  onDoneRef.current = onDone;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) {
      onDoneRef.current();
      return;
    }
    let cancelled = false;
    let rafId = 0;

    const run = async () => {
      const rect = canvas.getBoundingClientRect();
      const cssW = Math.max(40, Math.round(rect.width || 240));
      const cssH = Math.max(40, Math.round(rect.height || 240));
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const isMini = cssW < 96;
      const w = isMini ? Math.round(cssW * dpr) : Math.min(360, Math.round(cssW * dpr));
      const h = isMini ? Math.round(cssH * dpr) : Math.min(360, Math.round(cssH * dpr));
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (!ctx) {
        onDoneRef.current();
        return;
      }

      const [fromImg, toImg] = await Promise.all([
        loadCorsImage(fromUrl),
        loadCorsImage(toUrl),
      ]);
      if (cancelled) return;
      if (!fromImg || !toImg) {
        onDoneRef.current();
        return;
      }

      // Draw static base buffers
      const outCanvas = document.createElement("canvas");
      outCanvas.width = w;
      outCanvas.height = h;
      const outCtx = outCanvas.getContext("2d");
      if (!outCtx) {
        onDoneRef.current();
        return;
      }
      drawCoverImage(outCtx, fromImg, w, h);

      if (style === "shatter") {
        const cols = isMini ? 5 : 10;
        const rows = isMini ? 5 : 10;
        const shards = buildShards(
          w,
          h,
          cols,
          rows,
          fromUrl.length * 997 + toUrl.length * 31,
          direction
        );
        const totalMs = isMini
          ? SHATTER_WAVE_MATH.RAPID_DURATION_MS
          : SHATTER_WAVE_MATH.STANDALONE_DURATION_MS;
        const settleFrac = SHATTER_WAVE_MATH.SETTLE_PHASE_FRACTION;
        const startTime = performance.now();

        const tick = (now: number) => {
          if (cancelled) return;
          const elapsed = now - startTime;
          const rawP = Math.min(1, elapsed / totalMs);
          ctx.clearRect(0, 0, w, h);
          drawCoverImage(ctx, toImg, w, h);

          // Complete all triangle motion by 96% (SETTLE_PHASE_FRACTION)
          const tGlobal = Math.min(1, rawP / settleFrac) * SHATTER_WAVE_MATH.TOTAL_DURATION;
          const settleFade = rawP > settleFrac ? 1 - (rawP - settleFrac) / (1 - settleFrac) : 1;

          if (settleFade > 0.005) {
            for (let i = 0; i < shards.length; i++) {
              const s = shards[i];
              const localT = (tGlobal - s.delay) / s.duration;
              if (localT >= 1) continue;
              if (localT <= 0) {
                ctx.save();
                ctx.globalAlpha = settleFade;
                ctx.beginPath();
                ctx.moveTo(s.x0, s.y0);
                ctx.lineTo(s.x1, s.y1);
                ctx.lineTo(s.x2, s.y2);
                ctx.closePath();
                ctx.clip();
                ctx.drawImage(outCanvas, 0, 0);
                ctx.restore();
                continue;
              }
              const e = easeInOutCubic(localT);
              const dx = cubicBezier(0, s.ctrl1x, s.ctrl2x, s.endX, e);
              const dy = cubicBezier(0, s.ctrl1y, s.ctrl2y, s.endY, e);
              const dz = cubicBezier(0, s.ctrl1z, s.ctrl2z, s.endZ, e);
              const persp = Math.max(0.25, 1 + dz * SHATTER_WAVE_MATH.CAMERA_Z_FACTOR);
              const rot = s.spin * e;
              const alpha = Math.max(0, 1 - Math.pow(e, 1.55)) * settleFade;
              const flipScaleX = Math.cos(e * Math.PI * 1.4 + s.tiltPhase) * 0.35 + 0.65;

              ctx.save();
              ctx.globalAlpha = alpha;
              ctx.translate(s.cx + dx, s.cy + dy);
              ctx.rotate(rot);
              ctx.scale(persp * flipScaleX, persp);
              ctx.translate(-s.cx, -s.cy);
              ctx.beginPath();
              ctx.moveTo(s.x0, s.y0);
              ctx.lineTo(s.x1, s.y1);
              ctx.lineTo(s.x2, s.y2);
              ctx.closePath();
              ctx.clip();
              ctx.drawImage(outCanvas, 0, 0);
              ctx.fillStyle = `rgba(255,255,255,${(Math.sin(e * Math.PI) * 0.28).toFixed(3)})`;
              ctx.fillRect(0, 0, w, h);
              ctx.restore();
            }
          }

          if (rawP < 1) {
            rafId = requestAnimationFrame(tick);
          } else {
            onDoneRef.current();
          }
        };
        rafId = requestAnimationFrame(tick);
        return;
      }

      // SKETCH WAVE (4-stage exact WebGL port of CINEMATIC_PENCIL_WAVE_AGSL, 2D fallback)
      const inCanvas = document.createElement("canvas");
      inCanvas.width = w;
      inCanvas.height = h;
      const inCtx = inCanvas.getContext("2d");
      if (inCtx) drawCoverImage(inCtx, toImg, w, h);

      const glWave = inCtx ? createSketchWaveController(w, h) : null;
      const totalMs = isMini
        ? SHATTER_WAVE_MATH.RAPID_DURATION_MS
        : SKETCH_TRANSITION_TIMELINE.MASTER_DURATION_MS;
      const uDir = direction === "LEFT_TO_RIGHT" ? -1.0 : 1.0;

      if (glWave) {
        const s1 = SKETCH_TRANSITION_TIMELINE.STAGE1_FRACTION;
        const s2 = SKETCH_TRANSITION_TIMELINE.STAGE2_FRACTION;
        const s3 = SKETCH_TRANSITION_TIMELINE.STAGE3_FRACTION;
        const s4 = SKETCH_TRANSITION_TIMELINE.STAGE4_HOLD_FRACTION;
        const startTime = performance.now();

        const tickGl = (now: number) => {
          if (cancelled) {
            glWave.dispose();
            return;
          }
          const rawP = Math.min(1, (now - startTime) / totalMs);
          ctx.clearRect(0, 0, w, h);

          if (rawP < s1) {
            // Stage 1 (0..680ms): uMode = 0 (outgoing vivid -> outgoing pencil sketch via prism wave)
            const p = rawP / s1;
            if (glWave.render(outCanvas, p, 0, uDir, 0.14, 0.55)) {
              ctx.drawImage(glWave.canvas, 0, 0);
            }
          } else if (rawP < s2) {
            // Stage 2 (680..1220ms): uMode = 1 (outgoing sketch wipes out) & uMode = 2 (incoming sketch wipes in)
            const p = (rawP - s1) / (s2 - s1);
            if (glWave.render(outCanvas, p, 1, uDir, 0.14, 0.45)) {
              ctx.drawImage(glWave.canvas, 0, 0);
            }
            if (glWave.render(inCanvas, p, 2, uDir, 0.14, 0.45)) {
              ctx.drawImage(glWave.canvas, 0, 0);
            }
          } else if (rawP < s3) {
            // Stage 3 (1220..1980ms): uMode = 3 (directional-radial watercolor & light bloom -> vivid incoming)
            const p = easeInOutCubic((rawP - s2) / (s3 - s2));
            if (glWave.render(inCanvas, p, 3, uDir, 0.14, 0.45)) {
              ctx.drawImage(glWave.canvas, 0, 0);
            }
          } else if (rawP < s4) {
            // Stage 4 hold (1980..2160ms): crisp vivid incoming cover
            ctx.drawImage(inCanvas, 0, 0);
          } else {
            // Final settle tail (2160..2900ms)
            ctx.drawImage(inCanvas, 0, 0);
          }

          if (rawP < 1) {
            rafId = requestAnimationFrame(tickGl);
          } else {
            glWave.dispose();
            onDoneRef.current();
          }
        };
        rafId = requestAnimationFrame(tickGl);
        return;
      }

      // 2D Canvas fallback when WebGL is unavailable
      const outSketch = buildGraphiteSketchCanvas(fromImg, w, h);
      const inSketch = buildGraphiteSketchCanvas(toImg, w, h);
      if (cancelled || !outSketch || !inSketch) {
        onDoneRef.current();
        return;
      }

      const startTime = performance.now();

      const buildWavePath = (ctx2: CanvasRenderingContext2D, prog: number) => {
        const band = w * 0.14;
        const steps = 18;
        ctx2.beginPath();
        ctx2.moveTo(0, 0);
        for (let i = 0; i <= steps; i++) {
          const v = i / steps;
          const vc = v - 0.5;
          const diag = vc * 0.16;
          const bow = vc * vc * 0.44;
          const silk =
            Math.sin(v * 7.2 + prog * 6.0) * 0.03 +
            Math.sin(v * 17.0 - prog * 8.5) * 0.012;
          const x = (prog * (1.35 + band / w) - (diag + bow + silk)) * w;
          ctx2.lineTo(x, v * h);
        }
        ctx2.lineTo(0, h);
        ctx2.closePath();
      };

      const drawPrismCrest = (ctx2: CanvasRenderingContext2D, prog: number, intensity: number) => {
        if (intensity <= 0.01) return;
        const steps = 18;
        ctx2.save();
        ctx2.beginPath();
        for (let i = 0; i <= steps; i++) {
          const v = i / steps;
          const vc = v - 0.5;
          const diag = vc * 0.16;
          const bow = vc * vc * 0.44;
          const silk =
            Math.sin(v * 7.2 + prog * 6.0) * 0.03 +
            Math.sin(v * 17.0 - prog * 8.5) * 0.012;
          const x = (prog * 1.49 - (diag + bow + silk)) * w;
          if (i === 0) ctx2.moveTo(x, v * h);
          else ctx2.lineTo(x, v * h);
        }
        ctx2.strokeStyle = `rgba(184, 230, 255, ${(intensity * 0.45).toFixed(3)})`;
        ctx2.lineWidth = Math.max(8, w * 0.075);
        ctx2.stroke();
        ctx2.strokeStyle = `rgba(255, 250, 240, ${(intensity * 0.72).toFixed(3)})`;
        ctx2.lineWidth = Math.max(3, w * 0.025);
        ctx2.stroke();
        ctx2.restore();
      };

      const s1 = SKETCH_TRANSITION_TIMELINE.STAGE1_FRACTION;
      const s2 = SKETCH_TRANSITION_TIMELINE.STAGE2_FRACTION;
      const s3 = SKETCH_TRANSITION_TIMELINE.STAGE3_FRACTION;
      const s4 = SKETCH_TRANSITION_TIMELINE.STAGE4_HOLD_FRACTION;

      const tick = (now: number) => {
        if (cancelled) return;
        const elapsed = now - startTime;
        const rawP = Math.min(1, elapsed / totalMs);
        ctx.clearRect(0, 0, w, h);

        if (rawP < s1) {
          // Stage 1 (0..680ms): Outgoing vivid -> outgoing graphite sketch via sculpted prism wave
          const p = rawP / s1;
          ctx.drawImage(outCanvas, 0, 0);
          ctx.save();
          buildWavePath(ctx, p);
          ctx.clip();
          ctx.drawImage(outSketch, 0, 0);
          ctx.restore();
          drawPrismCrest(ctx, p, Math.sin(p * Math.PI));
        } else if (rawP < s2) {
          // Stage 2 (680..1220ms): Outgoing sketch morphs cleanly into incoming sketch
          const p = (rawP - s1) / (s2 - s1);
          ctx.drawImage(outSketch, 0, 0);
          ctx.save();
          buildWavePath(ctx, p);
          ctx.clip();
          ctx.drawImage(inSketch, 0, 0);
          ctx.restore();
          drawPrismCrest(ctx, p, Math.sin(p * Math.PI) * 0.85);
        } else if (rawP < s3) {
          // Stage 3 (1220..1980ms): Directional-radial watercolor color bloom -> vivid incoming cover
          const p = easeInOutCubic((rawP - s2) / (s3 - s2));
          ctx.drawImage(inSketch, 0, 0);
          const originX = w * 0.2;
          const originY = h * 0.46;
          const maxR = Math.hypot(w, h) * 1.05;
          const rad = Math.max(1, maxR * p);
          ctx.save();
          ctx.beginPath();
          ctx.arc(originX, originY, rad, 0, Math.PI * 2);
          ctx.clip();
          ctx.globalAlpha = Math.min(1, 0.28 + p * 0.72);
          drawCoverImage(ctx, toImg, w, h);
          ctx.restore();

          const rimAlpha = Math.pow(Math.sin(p * Math.PI), 3) * 0.22;
          if (rimAlpha > 0.01) {
            ctx.save();
            ctx.beginPath();
            ctx.arc(originX, originY, rad, 0, Math.PI * 2);
            ctx.strokeStyle = `rgba(255, 245, 230, ${rimAlpha.toFixed(3)})`;
            ctx.lineWidth = Math.max(10, w * 0.09);
            ctx.stroke();
            ctx.restore();
          }
        } else if (rawP < s4) {
          // Stage 4 hold (1980..2160ms): Crisp vivid settle frame
          drawCoverImage(ctx, toImg, w, h);
        } else {
          // Final settle tail (2160..2900ms): Seamless crossfade completion
          const p = clamp01((rawP - s4) / (1 - s4));
          drawCoverImage(ctx, toImg, w, h);
          ctx.save();
          ctx.globalAlpha = 1 - p;
          ctx.fillStyle = "rgba(255, 250, 240, 0.04)";
          ctx.fillRect(0, 0, w, h);
          ctx.restore();
        }

        if (rawP < 1) {
          rafId = requestAnimationFrame(tick);
        } else {
          onDoneRef.current();
        }
      };
      rafId = requestAnimationFrame(tick);
    };

    void run();
    return () => {
      cancelled = true;
      if (rafId) cancelAnimationFrame(rafId);
    };
  }, [fromUrl, toUrl, style, direction]);

  return (
    <canvas
      ref={canvasRef}
      className={className ? `obs-transition-canvas ${className}` : "obs-transition-canvas"}
      aria-hidden="true"
    />
  );
}
