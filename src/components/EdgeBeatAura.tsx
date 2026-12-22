import { useEffect, useRef } from "react";

type RGB = [number, number, number];

const DEFAULT_PALETTE: RGB[] = [
  [255, 79, 216],  // magenta
  [123, 92, 255],  // electric violet
  [45, 226, 230],  // cyan
  [255, 122, 69],  // warm coral
];

interface Plume {
  side: "bottom" | "left" | "right";
  anchor: number;     // 0..1 along the edge
  width: number;      // relative thickness
  height: number;     // relative reach inward
  speed: number;
  phase: number;
  driftAmp: number;
  colorIndex: number;
  weight: number;     // opacity weight
}

function createPlumes(): Plume[] {
  const plumes: Plume[] = [];
  // High-density rising plumes along the BOTTOM edge
  const bottomCount = 18;
  for (let i = 0; i < bottomCount; i++) {
    const t = i / (bottomCount - 1);
    const seed = Math.sin(i * 12.9898 + 4.1414) * 43758.5453;
    const frac = seed - Math.floor(seed);
    const seed2 = Math.sin(i * 78.233 + 1.618) * 19283.4712;
    const frac2 = seed2 - Math.floor(seed2);
    plumes.push({
      side: "bottom",
      anchor: t + (frac - 0.5) * 0.05,
      width: 0.08 + frac2 * 0.09,
      height: 0.16 + frac * 0.17,
      speed: 0.7 + frac2 * 0.85,
      phase: frac * Math.PI * 2,
      driftAmp: 0.018 + frac2 * 0.028,
      colorIndex: i % 4,
      weight: 0.34 + frac * 0.24,
    });
  }

  // Secondary lower-density rising wisps along LEFT and RIGHT edges (stopping well below top)
  const sideCount = 7;
  for (const side of ["left", "right"] as const) {
    for (let i = 0; i < sideCount; i++) {
      // Keep wisps between bottom (1.0) and ~0.34 so the TOP edge stays completely empty
      const t = 0.36 + (i / (sideCount - 1)) * 0.62;
      const seed = Math.sin(i * 39.123 + (side === "left" ? 2.1 : 9.7)) * 28411.91;
      const frac = seed - Math.floor(seed);
      const bottomBias = Math.pow((t - 0.34) / 0.66, 0.85);
      plumes.push({
        side,
        anchor: t,
        width: 0.08 + frac * 0.06,
        height: (0.075 + frac * 0.065) * (0.55 + bottomBias * 0.6),
        speed: 0.85 + frac * 0.8,
        phase: frac * Math.PI * 2 + (side === "right" ? 1.8 : 0),
        driftAmp: 0.025 + frac * 0.022,
        colorIndex: (i + (side === "right" ? 2 : 0)) % 4,
        weight: (0.19 + frac * 0.14) * (0.45 + bottomBias * 0.65),
      });
    }
  }
  return plumes;
}

const PLUMES = createPlumes();

function extractPalette(artworkUrl: string | undefined): Promise<RGB[]> {
  return new Promise((resolve) => {
    if (!artworkUrl) {
      resolve(DEFAULT_PALETTE);
      return;
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      try {
        const size = 14;
        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return resolve(DEFAULT_PALETTE);
        ctx.drawImage(img, 0, 0, size, size);
        const { data } = ctx.getImageData(0, 0, size, size);
        const candidates: Array<{ rgb: RGB; sat: number }> = [];
        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const max = Math.max(r, g, b);
          const min = Math.min(r, g, b);
          const sat = max === 0 ? 0 : (max - min) / max;
          if (max > 45 && sat > 0.2) {
            candidates.push({ rgb: [r, g, b], sat });
          }
        }
        candidates.sort((a, b) => b.sat - a.sat);
        if (candidates.length < 4) {
          resolve(DEFAULT_PALETTE);
          return;
        }
        const boost = ([r, g, b]: RGB): RGB => {
          const max = Math.max(r, g, b, 1);
          const scale = Math.min(1.4, 245 / max);
          return [
            Math.min(255, Math.round(r * scale)),
            Math.min(255, Math.round(g * scale)),
            Math.min(255, Math.round(b * scale)),
          ];
        };
        resolve([
          boost(candidates[0].rgb),
          boost(candidates[Math.floor(candidates.length * 0.33)].rgb),
          boost(candidates[Math.floor(candidates.length * 0.66)].rgb),
          boost(candidates[candidates.length - 1].rgb),
        ]);
      } catch {
        resolve(DEFAULT_PALETTE);
      }
    };
    img.onerror = () => resolve(DEFAULT_PALETTE);
    img.src = artworkUrl;
  });
}

export interface EdgeBeatAuraProps {
  active: boolean;
  isPlaying: boolean;
  artworkUrl?: string;
}

export function EdgeBeatAura({ active, isPlaying, artworkUrl }: EdgeBeatAuraProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const paletteRef = useRef<RGB[]>(DEFAULT_PALETTE);
  const stateRef = useRef({ active, isPlaying });

  useEffect(() => {
    stateRef.current = { active, isPlaying };
  }, [active, isPlaying]);

  useEffect(() => {
    let cancelled = false;
    void extractPalette(artworkUrl).then((colors) => {
      if (!cancelled) {
        paletteRef.current = colors;
      }
    });
    return () => {
      cancelled = true;
    };
  }, [artworkUrl]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const resize = () => {
      // Half resolution keeps plumes velvety smooth and lightweight
      const w = Math.max(320, Math.round(window.innerWidth * 0.5));
      const h = Math.max(200, Math.round(window.innerHeight * 0.5));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
    };
    resize();
    window.addEventListener("resize", resize);

    let raf = 0;
    let level = 0;
    const start = performance.now();

    const drawPlume = (
      cx: number,
      cy: number,
      rx: number,
      ry: number,
      rgb: RGB,
      alpha: number,
    ) => {
      ctx.save();
      ctx.translate(cx, cy);
      ctx.scale(rx, ry);
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
      grad.addColorStop(0, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha.toFixed(3)})`);
      grad.addColorStop(0.38, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${(alpha * 0.55).toFixed(3)})`);
      grad.addColorStop(0.72, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${(alpha * 0.16).toFixed(3)})`);
      grad.addColorStop(1, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, 1, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    };

    const tick = (now: number) => {
      const { active: isActive, isPlaying: playing } = stateRef.current;
      const target = isActive && playing ? 1 : 0;
      level += (target - level) * (target > level ? 0.08 : 0.05);

      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);

      if (level > 0.01) {
        const t = (now - start) / 1000;
        // Multi-harmonic beat + music swell envelope
        const kick = Math.pow(Math.max(0, Math.sin(t * 6.08)), 5);
        const sub = 0.5 + 0.5 * Math.sin(t * 2.15 + 0.5);
        const air = 0.5 + 0.5 * Math.sin(t * 8.4 + 1.4);
        const energy = 0.58 + kick * 0.48 + sub * 0.18 + air * 0.08;
        const colors = paletteRef.current;

        ctx.globalCompositeOperation = "lighter";

        // Base wide luminous bed along the bottom so density is richest at the floor
        const baseColor = colors[0];
        const baseColor2 = colors[2] ?? colors[1];
        drawPlume(w * 0.3, h * 1.03, w * 0.45, h * (0.16 + kick * 0.05), baseColor, 0.24 * level * energy);
        drawPlume(w * 0.72, h * 1.03, w * 0.45, h * (0.16 + kick * 0.05), baseColor2, 0.24 * level * energy);

        for (let i = 0; i < PLUMES.length; i++) {
          const p = PLUMES[i];
          const rgb = colors[p.colorIndex % colors.length];
          const wave = Math.sin(t * p.speed + p.phase);
          const wave2 = Math.cos(t * (p.speed * 0.63) + p.phase * 1.7);
          const rise = 0.5 + 0.5 * Math.sin(t * p.speed * 1.1 + p.phase);

          if (p.side === "bottom") {
            const x = (p.anchor + wave * p.driftAmp) * w;
            const reach = p.height * h * (0.78 + rise * 0.38 + kick * 0.35);
            const y = h + reach * 0.18 - rise * h * 0.04;
            const rx = p.width * w * (0.88 + wave2 * 0.16);
            const ry = reach;
            const alpha = p.weight * level * (0.65 + kick * 0.45 + rise * 0.2);
            drawPlume(x, y, rx, ry, rgb, alpha);
          } else if (p.side === "left") {
            // Curl upward from bottom-left, never touching the top edge
            const y = (p.anchor - rise * 0.09 + wave2 * 0.02) * h;
            const reach = p.height * w * (0.78 + rise * 0.32 + kick * 0.28);
            const x = -reach * 0.22 + wave * w * 0.008;
            const rx = reach;
            const ry = p.width * h * (1.25 + rise * 0.25);
            const alpha = p.weight * level * (0.6 + kick * 0.4 + rise * 0.18);
            drawPlume(x, y, rx, ry, rgb, alpha);
          } else {
            const y = (p.anchor - rise * 0.09 + wave2 * 0.02) * h;
            const reach = p.height * w * (0.78 + rise * 0.32 + kick * 0.28);
            const x = w + reach * 0.22 + wave * w * 0.008;
            const rx = reach;
            const ry = p.width * h * (1.25 + rise * 0.25);
            const alpha = p.weight * level * (0.6 + kick * 0.4 + rise * 0.18);
            drawPlume(x, y, rx, ry, rgb, alpha);
          }
        }
      }

      raf = requestAnimationFrame(tick);
    };

    raf = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
    };
  }, []);

  return (
    <div
      className={`edge-beat-aura${active && isPlaying ? " is-active" : ""}`}
      aria-hidden="true"
    >
      <canvas ref={canvasRef} className="edge-beat-aura-canvas" />
    </div>
  );
}
